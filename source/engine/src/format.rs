//! The .fka file: one photo or video, with a checksum of the original.
//! Version 3: magic, size, kind, 8 numbers, stream sizes, SHA-256 of the original, SHA-256 of all this, streams.
//! Kinds: a plain ARW photo (here), a JPEG photo (jpeg.rs), large blocks (blocks.rs), other camera photos (photo.rs),
//! video that is already packed (bits.rs), video whose frames we know (video.rs), and picture files (picture.rs).
//! Version 4 is the same with repair data at the end (repair.rs).
//! Versions 1 (up to v0.5, 8 strips) and 2 (v0.6, 16 strips) can still be opened.
use crate::{blocks, bytes, camera, photo, picture, coder::*, fast, jpeg, pixels, pool::{parallel, work}, sha256::sha256, watch};
use std::panic::{catch_unwind, AssertUnwindSafe};

const MAGIC: &[u8; 8] = b"ARWPACK3";
const CHECK: &str = "The check failed, so nothing was saved.";
const STRIPS: usize = 16;
const MAX_FILE: u64 = 2 << 30; // for everything that is done in memory

pub struct Raw {
    pub offset: usize,
    pub width: usize,
    pub height: usize,
}

fn num(d: &[u8], at: usize, n: usize) -> Option<u64> {
    let b = d.get(at..at.checked_add(n)?)?;
    Some(b.iter().rev().fold(0, |v, &x| v << 8 | x as u64))
}

/// The value of a tag in the TIFF directory at `dir` (the first value if there are several).
fn tag(d: &[u8], dir: usize, wanted: u64) -> Option<u64> {
    for k in 0..num(d, dir, 2)? as usize {
        let e = dir + 2 + k * 12;
        if num(d, e, 2)? == wanted {
            let size = match num(d, e + 2, 2)? { 3 => 2, 4 | 13 => 4, _ => return None };
            let count = num(d, e + 4, 4)? as usize;
            let at = if count.checked_mul(size)? <= 4 { e + 8 } else { num(d, e + 8, 4)? as usize };
            return num(d, at, size);
        }
    }
    None
}

/// Finds uncompressed Sony pixels, or explains why the file can't be packed.
pub fn find(d: &[u8]) -> Result<Raw, String> {
    if d.len() < 16 || &d[..4] != b"II*\0" {
        return Err("This kind of photo has no prediction view.".into());
    }
    let unsupported = "This kind of photo has no prediction view.";
    let look = || {
        let sub = tag(d, num(d, 4, 4)? as usize, 330)? as usize;
        Some((tag(d, sub, 259)?, tag(d, sub, 262)?, tag(d, sub, 256)? as usize, tag(d, sub, 257)? as usize,
              tag(d, sub, 273)? as usize, tag(d, sub, 279)? as usize))
    };
    let (kind, photo, width, height, offset, bytes) = look().ok_or(unsupported)?;
    if kind != 1 || photo != 32803 || width < 16 || height < 16 || width % 2 != 0 || width > 65535 || height > 65535
        || bytes != width * height * 2 || offset + bytes > d.len() || offset % 2 != 0 {
        return Err(unsupported.into());
    }
    Ok(Raw { offset, width, height })
}

fn strip_rows(height: usize, strips: usize) -> usize {
    ((height + strips - 1) / strips + 1) & !1
}

/// How the camera was held: the EXIF orientation, 1 to 8.
fn turn(d: &[u8]) -> u32 {
    num(d, 4, 4).and_then(|dir| tag(d, dir as usize, 274)).filter(|t| (1..=8).contains(t)).unwrap_or(1) as u32
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Arw = 0, Jpeg = 1, Blocks = 2, Camera = 3, Bits = 4, Video = 5, Picture = 6, /** JPEG with the strongest method (v1.6) */ Finest = 7, /** Camera photos that v1.6 learned */ Later = 8, /** Pictures with Deflate made by zlib-ng (v1.6) */ Fresh = 9, /** Blocks with the model for any kind of bytes (v1.6) */ Mixed = 10, /** A whole folder (v1.6): archive.rs */ Archive = 11, /** Camera photos packed by the graphics card (v1.12): waves.rs */ Waves = 12 }

impl Kind {
    /// Files of any size, that are never in memory as a whole.
    pub fn large(self) -> bool { matches!(self, Kind::Blocks | Kind::Bits | Kind::Video | Kind::Mixed | Kind::Archive) }
    /// Photos with a preview that is found without unpacking the pixels.
    pub fn has_preview(self) -> bool { matches!(self, Kind::Arw) || self.is_camera() }
    /// All kinds that photo.rs makes.
    pub fn is_camera(self) -> bool { matches!(self, Kind::Camera | Kind::Later | Kind::Waves) }
}

fn header(kind: Kind, size: u64, a: [usize; 8], streams: &[Vec<u8>], hash: &[u8; 32]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&size.to_le_bytes());
    for v in [kind as usize].into_iter().chain(a).chain([streams.len()]).chain(streams.iter().map(|s| s.len())) {
        out.extend_from_slice(&(v as u32).to_le_bytes());
    }
    out.extend_from_slice(hash);
    let check = sha256(&out);
    out.extend_from_slice(&check);
    out
}

/// The size of the blocks. The pieces of a video say their own size: 1 for the methods of v0.9, 2 for those that came later, 3 for H.264 and H.265, 4 for their faster method (v1.4), 5 for ProRes RAW (v1.5), 6 for H.265 with slices in parts (v1.6), 7 for ProRes and R3D packed for a graphics card (v1.15).
fn known_note(kind: Kind, note: usize) -> bool { match kind { Kind::Bits => note == blocks::BITS_BLOCK, Kind::Mixed => note == blocks::MIXED_BLOCK, Kind::Archive => note == crate::archive::NOTE, Kind::Video => (1..=7).contains(&note), _ => note == blocks::BLOCK } }

/// The header of a file that is written block by block (blocks.rs). It always has the same size.
pub fn blocks_header(kind: Kind, note: usize, size: u64, hash: &[u8; 32]) -> Vec<u8> {
    header(kind, size, [note, 0, 0, 0, 0, 0, 0, 0], &[], hash)
}

/// Marks a file of version 3 as one with repair data at its end. False for other versions.
pub fn set_protected(z: &mut [u8]) -> bool {
    let Some(count) = num(z, 52, 4).filter(|&n| n <= 64 && z.starts_with(MAGIC)) else { return false };
    let at = 56 + 4 * count as usize;
    if z.len() < at + 64 || sha256(&z[..at + 32])[..] != z[at + 32..at + 64] { return false }
    z[7] = b'4';
    let check = sha256(&z[..at + 32]);
    z[at + 32..at + 64].copy_from_slice(&check);
    true
}

/// The other way: the header of a file whose repair data is taken off.
pub fn set_bare(z: &mut [u8]) {
    let at = 56 + 4 * num(z, 52, 4).unwrap_or(0) as usize;
    if z[7] != b'4' || z.len() < at + 64 { return }
    z[7] = b'3';
    let check = sha256(&z[..at + 32]);
    z[at + 32..at + 64].copy_from_slice(&check);
}

/// Is this a photo with pixels that we may be able to predict?
pub fn is_known(d: &[u8]) -> bool { find(d).is_ok() || !camera::find(d).is_empty() }

/// Packs a camera or JPEG photo, and proves that it can be restored.
pub fn pack(t: &Tables, d: &[u8]) -> Result<Vec<u8>, String> {
    if d.starts_with(&[0xFF, 0xD8]) {
        if d.len() as u64 > MAX_FILE { return Err("This photo is too large.".into()) }
        let best = crate::jpeg::SMALLEST.load(std::sync::atomic::Ordering::Relaxed);
        let (z, hash) = std::thread::scope(|s| {
            let hash = s.spawn(|| sha256(d));
            (jpeg::pack_shown(t, d, watch::claim(), best), hash.join().unwrap())
        });
        let z = [z?];
        let mut out = header(if best { Kind::Finest } else { Kind::Jpeg }, d.len() as u64, [0; 8], &z, &hash);
        out.extend_from_slice(&z[0]);
        return Ok(out);
    }
    shown(|show| pack_with(t, d, show))
}

/// Packs a picture file, such as PNG or TIFF. None if we don't understand it, or if another method is better.
pub fn pack_picture(t: &Tables, d: &[u8]) -> Option<Vec<u8>> {
    if d.len() as u64 > MAX_FILE { return None }
    let (streams, new) = catch_unwind(AssertUnwindSafe(|| picture::pack(t, d))).ok().flatten()?;
    let mut out = header(if new { Kind::Fresh } else { Kind::Picture }, d.len() as u64, [0; 8], &streams, &work(|| sha256(d)));
    streams.iter().for_each(|s| out.extend_from_slice(s));
    head(&out, out.len() as u64).ok()?;
    Some(out)
}

/// Encodes with `f`, then decodes the result and compares. The same function does both, so it is given twice.
pub(crate) fn sure<T: Clone + PartialEq + Default>(data: &mut [T], code: impl FnOnce(&mut Encoder, &mut [T]), back: impl FnOnce(&mut Decoder, &mut [T])) -> Option<Vec<u8>> {
    let mut e = Encoder::new();
    code(&mut e, data);
    let z = e.finish();
    if crate::pool::trusted() { return Some(z) }
    let mut again = vec![T::default(); data.len()];
    back(&mut Decoder::new(&z), &mut again);
    (again == data).then_some(z)
}

/// Does this with a RAW photo, and gives the window a recording if it waits for one.
pub fn shown(f: impl FnOnce(Option<&mut Vec<u8>>) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    let (claim, mut seen) = (watch::claim(), Vec::new());
    let r = f(claim.is_some().then_some(&mut seen));
    if let (Some(c), true, false) = (claim, r.is_ok(), seen.is_empty()) { c.save(&seen) }
    r
}

/// Packs a camera photo. With `show`, a recording of the predictions for the window is put there.
pub fn pack_with(t: &Tables, d: &[u8], show: Option<&mut Vec<u8>>) -> Result<Vec<u8>, String> { pack_by(t, d, show, crate::gpu::USE.load(std::sync::atomic::Ordering::Relaxed)) }
/// `card`: the method for graphics cards may be used.
pub fn pack_by(t: &Tables, d: &[u8], mut show: Option<&mut Vec<u8>>, card: bool) -> Result<Vec<u8>, String> {
    let (begun, on) = (std::time::Instant::now(), show.is_some());
    if d.len() as u64 > MAX_FILE { return Err("This photo is too large.".into()) }
    let raw = find(d);
    // Sony keeps its preview before the pixels. Others, such as Hasselblad, have it elsewhere: photo.rs finds it.
    let sony = raw.as_ref().is_ok_and(|r| largest(d).is_some_and(|p| p.end <= r.offset) || photo::previews(d, &[(r.offset, r.width * r.height * 2)]).is_empty());
    if !sony || card {
        let done = std::thread::scope(|s| {
            let hash = s.spawn(|| sha256(d));
            let z = catch_unwind(AssertUnwindSafe(|| photo::pack(t, d, show.as_deref_mut(), sony, card))).ok().flatten();
            z.map(|(a, s, kind)| (a, s, kind, hash.join().unwrap()))
        });
        let mut clock = std::time::Instant::now();
        if let Some((a, streams, kind, hash)) = done {
            let mut out = header(kind, d.len() as u64, a, &streams, &hash);
            streams.iter().for_each(|s| out.extend_from_slice(s));
            head(&out, out.len() as u64).map_err(|_| CHECK)?;
            crate::gpu::time("photo: hash and put together", &mut clock);
            return Ok(out);
        }
    }
    let raw = raw?;
    let end = raw.offset + raw.width * raw.height * 2;
    let pixels = &d[raw.offset..end];
    let (rows, width) = (strip_rows(raw.height, STRIPS), raw.width);
    let parts = || pixels.chunks(rows * width * 2);
    let value = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    // Some values never occur: number only those that do.
    let found = parallel(parts().map(|p| move || {
        let mut used = vec![false; 65536];
        p.chunks_exact(2).for_each(|b| used[value(b) as usize] = true);
        used
    }).collect());
    let (mut table, mut rank, mut values) = (vec![0u8; 8192], vec![0u16; 65536], Vec::new());
    for i in 0..65536 {
        if found.iter().any(|f| f[i]) {
            table[i >> 3] |= 1 << (i & 7);
            rank[i] = values.len() as u16;
            values.push(i as u16);
        }
    }
    let max = values.len() as i32 - 1;
    // The largest preview is a JPEG picture, which has its own method.
    let mut side = [&table[..], &d[..raw.offset], &d[end..]].concat();
    let (at, size) = largest(d).filter(|p| p.end <= raw.offset).map_or((0, 0), |p| (p.start, p.len()));
    let (rank, values) = (&rank, &values);
    let (side, small, strips, hash) = std::thread::scope(|s| {
        let hash = s.spawn(|| sha256(d));
        let small = s.spawn(move || if size > 0 { jpeg::pack(t, &d[at..at + size]).ok() } else { None });
        let strips = parallel(parts().map(|p| move || {
            let mut px: Vec<u16> = p.chunks_exact(2).map(|b| rank[value(b) as usize]).collect();
            let mut w = on.then(|| watch::Strip::new(begun, width, px.len() / width, watch::Sensor::BAYER));
            let z = sure(&mut px, |e, px| fast::code(e, px, width, max, w.as_mut()), |c, px| fast::code(c, px, width, max, None));
            // The numbers must also lead back to the real values.
            let same = px.iter().zip(p.chunks_exact(2)).all(|(&v, b)| values.get(v as usize) == Some(&value(b)));
            (z.filter(|_| same), w)
        }).collect());
        let small = small.join().unwrap();
        if small.is_some() { side.drain(8192 + at..8192 + at + size); }
        let side = work(|| bytes::sure(t, &side));
        (side, small, strips, hash.join().unwrap())
    });
    let (strips, seen): (Vec<_>, Vec<_>) = strips.into_iter().unzip();
    if let Some(s) = show { *s = watch::finish(seen.into_iter().flatten().collect(), rows, turn(d), values, pixels.len()) }
    let size = if small.is_some() { size } else { 0 };
    let mut streams = vec![side.ok_or(CHECK)?, small.unwrap_or_default()];
    for s in strips { streams.push(s.ok_or(CHECK)?) }
    let mut out = header(Kind::Arw, d.len() as u64, [raw.offset, raw.width, raw.height, values.len(), at, size, 0, 0], &streams, &hash);
    streams.iter().for_each(|s| out.extend_from_slice(s));
    head(&out, out.len() as u64).map_err(|_| CHECK)?;
    Ok(out)
}

struct Head {
    kind: Kind,
    size: u64,
    raw: Raw,
    values: usize,                          // how many different ones; 0 in old files
    small: (usize, usize),                  // place and size of the preview that has its own stream
    side: std::ops::Range<usize>,
    preview: std::ops::Range<usize>,        // that stream
    aside: (usize, usize),                  // or a preview that is among the other bytes
    rows: usize,                            // of a strip
    strips: Vec<std::ops::Range<usize>>,    // for a JPEG photo: everything
    hash: [u8; 32],
    old: bool,
    start: usize,                           // bytes of the header
}

/// `total` is the size of the whole file; `z` may be only its beginning.
fn head(z: &[u8], total: u64) -> Result<Head, String> {
    let bad = "This file is damaged.";
    if z.len() < 8 || z[..7] != MAGIC[..7] { return Err("This is not a .fka file.".into()) }
    let (old, places) = match z[7] {
        b'1' => (true, 5),
        b'2' => (true, 5),
        b'3' | b'4' => (false, 10),
        _ => return Err("This file needs a newer version of Fotarka.".into()),
    };
    let get = |at, n| num(z, at, n).ok_or(bad);
    let size = get(8, 8)?;
    let v: Vec<usize> = (0..places).map(|k| get(16 + 4 * k, 4).map(|x| x as usize)).collect::<Result<_, _>>()?;
    let count = v[places - 1];
    let sizes = 16 + 4 * places;
    let at = sizes + 4 * count;
    if count > 64 || z.len() < at + 64 || sha256(&z[..at + 32])[..] != z[at + 32..at + 64] { return Err(bad.into()) }
    let mut from = at + 64;
    let mut take = |n: usize| { let r = from..from + n; from += n; r };
    let first = if old { Some(take(v[3])) } else { None };
    let mut streams: Vec<_> = (0..count).map(|k| get(sizes + 4 * k, 4).map(|n| take(n as usize))).collect::<Result<_, _>>()?;
    if let Some(f) = first { streams.insert(0, f) }
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&z[at..at + 32]);
    let kind = if old { Kind::Arw } else { match v[0] { 0 => Kind::Arw, 1 => Kind::Jpeg, 2 => Kind::Blocks, 3 => Kind::Camera, 4 => Kind::Bits, 5 => Kind::Video, 6 => Kind::Picture, 7 => Kind::Finest, 8 => Kind::Later, 9 => Kind::Fresh, 10 => Kind::Mixed, 11 => Kind::Archive, 12 => Kind::Waves, _ => return Err("This file needs a newer version of Fotarka.".into()) } };
    let end = from as u64 + if z[7] == b'4' && !kind.large() { crate::repair::extra(from as u64) } else { 0 };
    if !kind.large() && (end != total || size > MAX_FILE) { return Err("This file is incomplete or damaged.".into()) }
    let mut h = Head { kind, size, raw: Raw { offset: 0, width: 0, height: 0 }, values: 0, small: (0, 0), side: 0..0, preview: 0..0, aside: (0, 0), rows: 0, strips: Vec::new(), hash, old, start: at + 64 };
    match kind {
        Kind::Camera | Kind::Later | Kind::Waves => {
            if count < 5 || v[2] == 0 && v[1] > 0 { return Err(bad.into()) }
            (h.small, h.preview, h.strips) = ((v[1], v[2]), streams[1].clone(), streams);
            h.aside = (v[4], v[5]);
            h.values = v[3]; // here: how the camera was held
        }
        Kind::Blocks | Kind::Bits | Kind::Video | Kind::Mixed | Kind::Archive => if !known_note(kind, v[1]) || count != 0 { return Err("This file needs a newer version of Fotarka.".into()) },
        Kind::Picture | Kind::Fresh => if count == 2 { h.strips = streams } else { return Err(bad.into()) },
        Kind::Jpeg | Kind::Finest => if count == 1 { h.strips = streams } else { return Err(bad.into()) },
        Kind::Arw => {
            let a = if old { &v[..3] } else { &v[1..] };
            let (offset, width, height) = (a[0], a[1], a[2]);
            if width == 0 || height == 0 || width > 65535 || height > 65535 || (offset + width * height * 2) as u64 > size { return Err(bad.into()) }
            h.rows = strip_rows(height, if z[7] == b'1' { 8 } else { STRIPS });
            let extra = if old { 1 } else { 2 };
            if streams.len() != extra + height.div_ceil(h.rows) { return Err(bad.into()) }
            h.strips = streams.split_off(extra);
            h.side = streams[0].clone();
            if !old {
                (h.values, h.small, h.preview) = (a[3], (a[4], a[5]), streams[1].clone());
                if h.values == 0 || h.values > 65536 || a[4] + a[5] > offset { return Err(bad.into()) }
            }
            h.raw = Raw { offset, width, height };
        }
    }
    Ok(h)
}

/// What the first 400 bytes of a file of `total` bytes tell about it.
pub struct Info {
    pub kind: Kind,
    pub size: u64,          // of the original
    pub hash: [u8; 32],
    pub quick: usize,       // the preview is never larger than this
    pub small: usize,       // bytes of the .fka that are enough for the preview
    pub start: usize,       // bytes of the header
    pub preview: bool,      // is there a quick preview?
    pub repair: bool,       // is there repair data at the end?
}

pub fn info(z: &[u8], total: u64) -> Result<Info, String> {
    let h = head(z, total)?;
    let all = !h.kind.has_preview();
    let other = h.kind.is_camera() && h.small.1 == 0 && h.aside.1 > 0;
    let small = if all { total.min(MAX_FILE) as usize } else if other { h.strips[h.strips.len().min(photo::FIRST) - 1].end } else { h.side.end.max(h.preview.end) };
    Ok(Info { kind: h.kind, size: h.size, hash: h.hash, quick: if all { h.size as usize } else if h.kind.is_camera() { h.small.1.max(h.aside.1) + 64 } else { (h.size as usize).saturating_sub(h.raw.width * h.raw.height * 2) + 64 }, small, start: h.start,
              preview: h.kind == Kind::Arw || h.kind.is_camera() && (h.small.1 > 0 || other), repair: z[7] == b'4' })
}

/// Everything but the pixels: the table of used values, then the camera data with the previews.
fn side(t: &Tables, z: &[u8], h: &Head) -> Result<Vec<u8>, String> {
    let (at, size) = h.small;
    let mut side = vec![0u8; 8192 + h.size as usize - h.raw.width * h.raw.height * 2 - size];
    let small = std::thread::scope(|s| {
        let small = (size > 0).then(|| s.spawn(|| jpeg::unpack(t, &z[h.preview.clone()], size)));
        work(|| bytes::code(&mut Decoder::new(&z[h.side.clone()]), t, &mut side));
        small.map(|s| s.join().unwrap_or(Err(String::new()))).transpose()
    })?;
    if let Some(p) = small { side.splice(8192 + at..8192 + at, p); }
    Ok(side)
}

pub fn unpack(t: &Tables, z: &[u8]) -> Result<Vec<u8>, String> {
    // (JPEG and pictures ask for themselves.)
    if !info(z, z.len() as u64).is_ok_and(|i| i.kind.has_preview()) { return unpack_with(t, z, None) }
    shown(|show| unpack_with(t, z, show))
}

pub fn unpack_with(t: &Tables, z: &[u8], show: Option<&mut Vec<u8>>) -> Result<Vec<u8>, String> {
    let r = unpack_by(t, z, show, false);
    // Was it the graphics card? The processor has the last word.
    if r.is_err() && crate::gpu::USE.load(std::sync::atomic::Ordering::Relaxed) && head(z, z.len() as u64).is_ok_and(|h| h.kind == Kind::Waves) { return unpack_by(t, z, None, true) }
    r
}

fn unpack_by(t: &Tables, z: &[u8], show: Option<&mut Vec<u8>>, sure: bool) -> Result<Vec<u8>, String> {
    let h = head(z, z.len() as u64)?;
    // Work that was stopped looks the same from here as a damaged file.
    let damaged = || if crate::pool::stopped() { crate::pool::STOPPED } else { "This file is damaged: the photo can't be restored exactly." }.to_string();
    let out = catch_unwind(AssertUnwindSafe(|| match h.kind {
        Kind::Arw => photo(t, z, &h, show),
        Kind::Jpeg | Kind::Finest => jpeg::unpack_shown(t, &z[h.strips[0].clone()], h.size as usize, watch::claim(), h.kind == Kind::Finest),
        Kind::Picture | Kind::Fresh => picture::unpack(t, &z[h.strips[0].clone()], &z[h.strips[1].clone()], h.size as usize).ok_or(String::new()),
        Kind::Camera | Kind::Later | Kind::Waves => photo::unpack(t, z, &h.strips, h.size as usize, show, h.kind == Kind::Waves, sure),
        Kind::Archive => Err(String::new()),
        Kind::Blocks | Kind::Bits | Kind::Video | Kind::Mixed => {
            if h.size > MAX_FILE { return Err(String::new()) }
            let mut out = Vec::with_capacity(h.size as usize);
            blocks::unpack(t, h.kind, &mut &z[h.start..], h.size, &mut out, &|_| true).map(|_| out)
        }
    })).map_err(|_| damaged())?.map_err(|_| damaged())?;
    if out.len() as u64 != h.size || work(|| sha256(&out)) != h.hash { return Err(damaged()) }
    Ok(out)
}

fn photo(t: &Tables, z: &[u8], h: &Head, show: Option<&mut Vec<u8>>) -> Result<Vec<u8>, String> {
    let (begun, on) = (std::time::Instant::now(), show.is_some());
    let mut px = vec![0u16; h.raw.width * h.raw.height];
    let mut pixels = |max: i32| parallel(px.chunks_mut(h.rows * h.raw.width).zip(&h.strips).map(|(p, r)| {
        let (z, width) = (&z[r.clone()], h.raw.width);
        move || {
            let mut w = on.then(|| watch::Strip::new(begun, width, p.len() / width, watch::Sensor::BAYER));
            let mut d = Decoder::new(z);
            if h.old { pixels::code(&mut d, t, p, width, max, w.as_mut()) } else { fast::code(&mut d, p, width, max, w.as_mut()) }
            w
        }
    }).collect());
    let table = |side: &[u8]| -> Vec<u16> { (0..65536usize).filter(|i| side[i >> 3] >> (i & 7) & 1 == 1).map(|i| i as u16).collect() };
    let (side, seen) = if h.old {
        // The number of used values is needed first, so the side data is decoded before the pixels.
        let side = side(t, z, h)?;
        let n = table(&side).len();
        if n == 0 { return Err(String::new()) }
        (side, pixels(n as i32 - 1))
    } else {
        std::thread::scope(|s| {
            let a = s.spawn(|| side(t, z, h));
            let seen = pixels(h.values as i32 - 1);
            Ok::<_, String>((a.join().unwrap_or(Err(String::new()))?, seen))
        })?
    };
    let values = table(&side);
    if values.is_empty() || side.len() < 8192 + h.raw.offset { return Err(String::new()) }
    if let Some(s) = show { *s = watch::finish(seen.into_iter().flatten().collect(), h.rows, turn(&side[8192..]), &values, px.len() * 2) }
    let mut out = vec![0u8; h.size as usize];
    let (a, rest) = out.split_at_mut(h.raw.offset);
    let (b, c) = rest.split_at_mut(px.len() * 2);
    a.copy_from_slice(&side[8192..8192 + a.len()]);
    c.copy_from_slice(side.get(8192 + a.len()..).filter(|s| s.len() == c.len()).ok_or("")?);
    let part = h.rows * h.raw.width;
    let values = &values;
    parallel(b.chunks_mut(part * 2).zip(px.chunks(part)).map(|(b, p)| move || {
        for (b, &p) in b.chunks_exact_mut(2).zip(p) { b.copy_from_slice(&values[(p as usize).min(values.len() - 1)].to_le_bytes()) }
    }).collect());
    Ok(out)
}

/// Where the largest JPEG preview of an uncompressed photo is.
fn largest(data: &[u8]) -> Option<std::ops::Range<usize>> {
    let mut best = 0..0;
    let mut dir = num(data, 4, 4)? as usize;
    for _ in 0..8 {
        if let (Some(a), Some(n)) = (tag(data, dir, 513), tag(data, dir, 514)) {
            let r = a as usize..(a + n) as usize;
            if data.get(r.clone()).is_some_and(|p| p.starts_with(&[0xFF, 0xD8])) && r.len() > best.len() { best = r }
        }
        if let Some(r) = strip_preview(data, dir) { if data.get(r.clone()).is_some_and(|p| p.starts_with(&[0xFF, 0xD8])) && r.len() > best.len() { best = r } }
        dir = match num(data, dir, 2).and_then(|n| num(data, dir + 2 + n as usize * 12, 4)) { Some(n) if n != 0 => n as usize, _ => break };
    }
    (!best.is_empty()).then_some(best)
}

/// The place of a picture that is stored as one JPEG, as Hasselblad does it. (Pixels in lossless JPEG are no pictures.)
fn strip_preview(d: &[u8], dir: usize) -> Option<std::ops::Range<usize>> {
    if !matches!(tag(d, dir, 259)?, 6 | 7) || tag(d, dir, 262)? == 32803 || num(d, dir, 2)? > 1000 { return None }
    let one = |wanted| (0..num(d, dir, 2)? as usize).map(|k| dir + 2 + k * 12).find(|&e| num(d, e, 2) == Some(wanted)).filter(|&e| num(d, e + 4, 4) == Some(1)).and_then(|_| tag(d, dir, wanted));
    let (at, size) = (one(273)? as usize, one(279)? as usize);
    Some(at..at.checked_add(size)?)
}

/// A JPEG picture of a photo: the camera's preview for ARW (its pixels are not unpacked), or the photo itself.
/// `d` may stop after `Info::small` bytes of a file of `total` bytes.
pub fn preview(t: &Tables, d: &[u8], total: u64) -> Result<Vec<u8>, String> {
    let data = if d.starts_with(&MAGIC[..7]) {
        let h = head(d, total)?;
        if !h.kind.has_preview() { return unpack(t, d) }
        if h.kind.is_camera() {
            if h.small.1 == 0 {
                if h.aside.1 == 0 { return Err("This photo has no preview.".into()) }
                let j = catch_unwind(AssertUnwindSafe(|| photo::aside(t, d, &h.strips, h.aside))).ok().flatten().filter(|j| j.starts_with(&[0xFF, 0xD8])).ok_or("This file is damaged.")?;
                return Ok(turned(&j, h.values as u8));
            }
            let z = d.get(h.preview.clone()).ok_or("This file is incomplete or damaged.")?;
            let j = catch_unwind(AssertUnwindSafe(|| jpeg::unpack(t, z, h.small.1))).unwrap_or(Err(String::new())).map_err(|_| "This file is damaged.")?;
            return Ok(turned(&j, h.values as u8));
        }
        if d.len() < h.side.end.max(h.preview.end) { return Err("This file is incomplete or damaged.".into()) }
        let mut side = catch_unwind(AssertUnwindSafe(|| side(t, d, &h))).unwrap_or(Err(String::new())).map_err(|_| "This file is damaged.")?;
        let rest = side.split_off(8192);
        // Everything but the pixels. A preview behind them is nearer to the beginning here.
        let (offset, pixels) = (h.raw.offset, h.raw.width * h.raw.height * 2);
        let behind = num(&rest, 4, 4).and_then(|dir| strip_preview(&rest, dir as usize)).filter(|r| r.start >= offset + pixels).map(|r| r.start - pixels..r.end - pixels);
        if let Some(j) = behind.and_then(|r| rest.get(r)).filter(|j| j.starts_with(&[0xFF, 0xD8])) { return Ok(turned(j, turn(&rest) as u8)) }
        rest
    } else {
        // Pictures of other kinds are shown as they are.
        if find(d).is_err() && (is_known(d) || d.starts_with(b"FUJIFILMCCD-RAW ") || d.get(4..11) == Some(b"ftypcrx")) {
            let j = photo::previews(d, &[]).into_iter().next().ok_or("This photo has no preview.")?;
            return Ok(turned(&d[j.0..j.0 + j.1], camera::turn(d) as u8));
        }
        let raw = (d.starts_with(b"II*\0") || d.starts_with(b"MM\0*")) && (find(d).is_ok() || largest(d).is_some());
        if !raw { return Ok(d.to_vec()) }
        d.to_vec()
    };
    let best = &data[largest(&data).ok_or("This photo has no preview.")?];
    Ok(turned(best, turn(&data) as u8))
}

/// If a preview does not say how the camera was held, add that as a small EXIF block.
fn turned(best: &[u8], turn: u8) -> Vec<u8> {
    if turn == 0 || best.get(2..4) == Some(&[0xFF, 0xE1]) && best.get(6..10) == Some(b"Exif") { return best.to_vec() }
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 34];
    out.extend_from_slice(b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0");
    out.extend_from_slice(&[turn, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&best[2..]);
    out
}
