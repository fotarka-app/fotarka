//! Videos and all other files: large blocks, each made smaller by LZMS, the strongest method that is part of Windows. (Elsewhere: lzms.rs.)
//! Video that is already packed (R3D) has its own method, in smaller blocks: bits.rs.
//! Works from disk to disk, so that the size of a file doesn't matter.
use crate::{any, bits, video, watch, coder::Tables, format::Kind, pool::{ahead, begin, first, limit, stopped, STOPPED}, sha256::Sha256};
use std::collections::VecDeque;
#[cfg(windows)]
use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom, Write};

pub const BLOCK: usize = 32 << 20;
pub const BITS_BLOCK: usize = 8 << 20;
pub const MIXED_BLOCK: usize = 2 << 20;
/// The model for any kind of bytes needs a second for a megabyte. Larger files get it with "Smallest files".
const MIXED_MOST: u64 = 64 << 20;
const STORED: u32 = 1 << 31;
#[cfg(windows)]
const LZMS: u32 = 5 | 1 << 29; // without a frame of its own
pub const NO_GAIN: &str = "It can't be made smaller.";
/// The start of the message for videos that have no method of their own.
pub const NO_METHOD: &str = "This kind of video";
fn no_method(codec: &[u8; 4]) -> String {
    let name = String::from_utf8_lossy(codec).trim().to_string();
    let name = if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric()) { format!(" ({name})") } else { String::new() };
    format!("{NO_METHOD}{name} is not supported yet, so it can't be made smaller.")
}
pub(crate) const DAMAGED: &str = "This file is incomplete or damaged.";

#[cfg(windows)]
#[link(name = "cabinet", kind = "raw-dylib")]
extern "system" {
    fn CreateCompressor(kind: u32, memory: *const c_void, handle: *mut isize) -> i32;
    fn SetCompressorInformation(handle: isize, what: i32, value: *const u32, size: usize) -> i32;
    fn Compress(handle: isize, from: *const u8, size: usize, to: *mut u8, room: usize, used: *mut usize) -> i32;
    fn CloseCompressor(handle: isize) -> i32;
    fn CreateDecompressor(kind: u32, memory: *const c_void, handle: *mut isize) -> i32;
    fn Decompress(handle: isize, from: *const u8, size: usize, to: *mut u8, room: usize, used: *mut usize) -> i32;
    fn CloseDecompressor(handle: isize) -> i32;
}

/// None if it doesn't get smaller.
#[cfg(not(windows))]
pub fn squeeze(d: &[u8]) -> Option<Vec<u8>> { crate::lzms::pack(d).filter(|z| z.len() + z.len() / 64 < d.len()) }
#[cfg(not(windows))]
pub(crate) fn expand(z: &[u8], size: usize) -> Option<Vec<u8>> { crate::lzms::unpack(z, size) }

/// None if it doesn't get smaller.
#[cfg(windows)]
pub fn squeeze(d: &[u8]) -> Option<Vec<u8>> {
    let (mut h, mut n) = (0isize, 0usize);
    let mut out = vec![0u8; d.len()];
    // SAFETY: all sizes are those of our own buffers.
    unsafe {
        if CreateCompressor(LZMS, std::ptr::null(), &mut h) == 0 { return None }
        let size = BLOCK as u32;
        SetCompressorInformation(h, 1, &size, 4);
        let ok = Compress(h, d.as_ptr(), d.len(), out.as_mut_ptr(), out.len(), &mut n) != 0;
        CloseCompressor(h);
        if !ok || n + n / 64 >= d.len() { return None }
    }
    out.truncate(n);
    out.shrink_to_fit();
    Some(out)
}

#[cfg(windows)]
pub(crate) fn expand(z: &[u8], size: usize) -> Option<Vec<u8>> {
    let (mut h, mut n) = (0isize, 0usize);
    let mut out = vec![0u8; size];
    // SAFETY: all sizes are those of our own buffers.
    unsafe {
        if CreateDecompressor(LZMS, std::ptr::null(), &mut h) == 0 { return None }
        let ok = Decompress(h, z.as_ptr(), z.len(), out.as_mut_ptr(), size, &mut n) != 0;
        CloseDecompressor(h);
        (ok && n == size).then_some(out)
    }
}

/// One block with the method of this kind of file.
fn smaller(t: &Tables, kind: Kind, d: &[u8]) -> Option<Vec<u8>> {
    match kind {
        Kind::Bits => bits::pack(t, d),
        // The first byte says which one was better here.
        Kind::Mixed => [(0u8, any::pack(t, d)), (1, squeeze(d))].into_iter().filter_map(|(k, z)| z.map(|mut z| { z.insert(0, k); z })).min_by_key(|z| z.len()).filter(|z| z.len() < d.len()),
        _ => squeeze(d),
    }
}

fn larger(t: &Tables, kind: Kind, z: &[u8], size: usize) -> Option<Vec<u8>> {
    match kind {
        Kind::Bits => Some(bits::unpack(t, z, size)),
        Kind::Mixed => match z.split_first()? { (0, z) => any::unpack(t, z, size), (1, z) => expand(z, size), _ => None },
        _ => expand(z, size),
    }
}

/// The same, for the window if it waits for a recording.
fn smaller_shown(t: &Tables, kind: Kind, d: &[u8]) -> Option<Vec<u8>> {
    let Some(c) = watch::claim() else { return smaller(t, kind, d) };
    let begun = std::time::Instant::now();
    let (z, seen) = watch::bytes(d.len(), || smaller(t, kind, d));
    if !stopped() { give(c, kind, d, z.as_deref(), seen, begun.elapsed().as_secs_f32()) }
    z
}
fn larger_shown(t: &Tables, kind: Kind, z: &[u8], size: usize) -> Option<Vec<u8>> {
    let Some(c) = watch::claim() else { return larger(t, kind, z, size) };
    let begun = std::time::Instant::now();
    let (d, seen) = watch::bytes(size, || larger(t, kind, z, size));
    if let (Some(d), false) = (&d, stopped()) { give(c, kind, d, Some(z), seen, begun.elapsed().as_secs_f32()) }
    d
}
fn give(c: watch::Claim, kind: Kind, d: &[u8], z: Option<&[u8]>, seen: watch::Bytes, seconds: f32) {
    let n = z.map_or(d.len(), |z| z.len());
    match kind {
        Kind::Bits => c.bytes(seen, d, "bits", n, ""),
        Kind::Mixed if z.is_none_or(|z| z[0] == 0) => c.bytes(seen, d, "any", n, ""),
        _ => c.bytes(watch::repeats(d, n, seconds), d, "repeats", n, ""),
    }
}
/// A part of a video that Windows' method packed, or none.
pub fn show_repeats(d: &[u8], packed: usize, seconds: f32) { if let Some(c) = watch::claim() { c.bytes(watch::repeats(d, packed, seconds), d, "repeats", packed, "") } }

/// Only for the window: a part from the middle of the file, with this method. With none, it shows how little there is to find, and says why.
pub fn sample(t: &Tables, from: &mut (impl Read + Seek), size: u64, kind: Option<Kind>, why: &str) -> std::io::Result<()> {
    let n = size.min(match kind { Some(Kind::Mixed) => 1 << 20, Some(Kind::Bits) => 2 << 20, Some(_) => 8 << 20, None => 1 << 19 });
    let at = (size - n) / 2;
    from.seek(SeekFrom::Start(at))?;
    let d = full(from, n as usize)?;
    if d.is_empty() { return Ok(()) }
    let Some(k) = kind else {
        let (z, seen) = watch::bytes(d.len(), || { let mut e = crate::coder::Encoder::new(); any::code(&mut e, t, &mut d.clone(), any::form(&d)); e.finish() });
        if let Some(c) = watch::claim() { c.bytes(seen, &d, if why.is_empty() { "any" } else { "none" }, z.len(), why) }
        return Ok(());
    };
    smaller_shown(t, k, &d);
    Ok(())
}

fn block(kind: Kind) -> usize { match kind { Kind::Bits => BITS_BLOCK, Kind::Mixed => MIXED_BLOCK, _ => BLOCK } }

/// The free memory of this computer. (FOTARKA_FREE: for the tests.)
pub fn free() -> u64 {
    if let Some(n) = std::env::var("FOTARKA_FREE").ok().and_then(|v| v.parse().ok()) { return n }
    crate::system::memory().unwrap_or(4 << 30)
}

/// Blocks in progress: enough for all threads, but never more than half of the free memory.
pub(crate) fn window(block: usize) -> usize {
    (limit() + 2).min((free() / 2 / (16 * block as u64)) as usize).max(2)
}

pub(crate) fn full(from: &mut impl Read, size: usize) -> std::io::Result<Vec<u8>> {
    let mut d = vec![0u8; size];
    from.read_exact(&mut d).map(|_| d)
}

/// Compresses a few samples: most videos can't be made smaller, and this shows it in a moment. It also finds the best method.
fn best(t: &Tables, from: &mut (impl Read + Seek), size: u64, repeats: bool) -> std::io::Result<Option<Kind>> {
    let kind = plain(t, from, size, repeats)?;
    if stopped() || size > MIXED_MOST && !(video::SMALLEST.load(std::sync::atomic::Ordering::Relaxed) && kind.is_some()) { return Ok(kind) }
    // Would the slower model be better? Four samples, or all of a small file.
    const PART: u64 = 1 << 19;
    let mut parts = Vec::new();
    if size <= 2 * PART { parts.push(full(from, size as usize)?) } else { for k in 0..4 { from.seek(SeekFrom::Start((size - PART) / 4 * k + (size - PART) / 8))?; parts.push(full(from, PART as usize)?) } }
    from.seek(SeekFrom::Start(0))?;
    let old = kind.unwrap_or(Kind::Blocks);
    let left = crate::pool::parallel(parts.iter().flat_map(|p| [Kind::Mixed, old].map(|k| move || smaller(t, k, p).map_or(p.len(), |z| z.len()) as u64)).collect());
    let (all, new, was) = (parts.iter().map(|p| p.len() as u64).sum::<u64>(), left.iter().step_by(2).sum::<u64>(), left.iter().skip(1).step_by(2).sum::<u64>());
    let (enough, useless) = (new * 1000 < all * 965, was * 100 >= all * 96);
    // It is several times slower, so for more than a few megabytes it must be clearly better.
    let gain = if size > 8 << 20 { 94 } else { 99 };
    if !enough || !useless && new * 100 >= was * gain || size > 8 << 20 && new * 100 >= all * 94 { return Ok(kind) }
    if size > MIXED_BLOCK as u64 && old == Kind::Blocks {
        // Repeats further apart than a block of the model: does LZMS gain more from them?
        let mut whole = Vec::new();
        let mut rest = size.min(if watch::once() { 4 << 20 } else { 8 * BLOCK as u64 }); // (for the window, a first look is enough)
        let seen = rest;
        while rest > 0 { let n = rest.min(BLOCK as u64); whole.push(full(from, n as usize)?); rest -= n }
        from.seek(SeekFrom::Start(0))?;
        let lzms: usize = crate::pool::parallel(whole.iter().map(|p| move || squeeze(p).map_or(p.len(), |z| z.len())).collect()).iter().sum();
        if (lzms as u128) * (all as u128) <= new as u128 * seen as u128 { return Ok(kind) }
    }
    Ok(Some(Kind::Mixed))
}

/// The same for the quicker methods.
fn plain(t: &Tables, from: &mut (impl Read + Seek), size: u64, repeats: bool) -> std::io::Result<Option<Kind>> {
    const PART: u64 = 1 << 20;
    if size < 4 * PART { return Ok(Some(Kind::Blocks)) }
    let mut parts = Vec::new();
    for k in 0..8 {
        from.seek(SeekFrom::Start((size - PART) / 8 * k + (size - PART) / 16))?;
        parts.push(full(from, PART as usize)?);
    }
    from.seek(SeekFrom::Start(0))?;
    let left = crate::pool::parallel(parts.iter().flat_map(|p| [Kind::Blocks, Kind::Bits].map(|k| move || smaller(t, k, p).map_or(p.len(), |z| z.len()))).collect());
    let (a, b) = (left.iter().step_by(2).sum::<usize>() as u64, left.iter().skip(1).step_by(2).sum::<usize>() as u64);
    // The second method is slower, so it must be clearly better.
    let (n, kind) = if (a - a.min(b)) * 100 > 8 * PART * 3 { (b, Kind::Bits) } else { (a, Kind::Blocks) };
    if n * 100 < 8 * PART * 97 { return Ok(Some(kind)) }
    // Large pictures may repeat, but further apart than a sample is long.
    const LONG: u64 = 16 << 20;
    if !repeats || size < 3 * LONG { return Ok(None) }
    let mut parts = Vec::new();
    for k in 1..3 {
        from.seek(SeekFrom::Start((size - LONG) / 3 * k))?;
        parts.push(full(from, LONG as usize)?);
    }
    from.seek(SeekFrom::Start(0))?;
    let left: usize = crate::pool::parallel(parts.iter().map(|p| move || squeeze(p).map_or(p.len(), |z| z.len())).collect()).iter().sum();
    Ok((left as u64 * 100 < 2 * LONG * 97).then_some(Kind::Blocks))
}

/// All blocks made by the model for any kind of bytes, if that is smaller than `size`. Only tried when the quick method comes near to that.
pub fn better(t: &Tables, d: &[u8], size: usize) -> Option<Vec<u8>> {
    // Three small samples first: for photos the answer is no, and it should cost nothing.
    let part = 100_000;
    if d.len() > 8 * part {
        let left: usize = (1..4).map(|k| { let at = (d.len() - part) / 4 * k; squeeze(&d[at..at + part]).map_or(part, |z| z.len()) }).sum();
        if left as u64 * d.len() as u64 * 10 > 14 * 3 * part as u64 * size as u64 { return None }
    }
    if d.len() > 8 << 20 || !squeeze(d).is_some_and(|z| z.len() < size + size / 50) { return None }
    let all = crate::pool::parallel(d.chunks(MIXED_BLOCK).map(|p| move || {
        if stopped() { return None }
        let (stored, z) = match smaller_shown(t, Kind::Mixed, p) { Some(z) => (0, z), None => (STORED, p.to_vec()) };
        (stored > 0 || larger(t, Kind::Mixed, &z, p.len()).as_deref() == Some(p)).then(|| [&(z.len() as u32 | stored).to_le_bytes()[..], &z].concat())
    }).collect()).into_iter().collect::<Option<Vec<_>>>()?.concat();
    (all.len() < size - size / 100).then_some(all)
}

/// Writes all blocks and returns the checksum of the original, the bytes written, the kind and a note for the header. `step` hears how far it is and may stop it.
pub fn pack(t: &Tables, from: &mut (impl Read + Seek), size: u64, to: &mut impl Write, step: &dyn Fn(u64) -> bool) -> Result<([u8; 32], u64, Kind, usize), String> {
    let (cant_read, cant_write) = (|e: std::io::Error| format!("Can't read this file: {e}"), |e: std::io::Error| format!("Can't write: {e}"));
    let index = video::index(from, size);
    if let Some(i) = index.as_ref().filter(|i| video::fits(i, from)) {
        if size > 4 << 20 {
            let (hash, n, note) = video::pack(t, i, from, size, to, step)?;
            return Ok((hash, n, Kind::Video, note));
        }
        let mut z = Vec::new();
        let made = video::pack(t, i, from, size, &mut z, step);
        if stopped() { return Err(STOPPED.into()) }
        from.seek(SeekFrom::Start(0)).map_err(cant_read)?;
        let d = full(from, size as usize).map_err(cant_read)?;
        let other = better(t, &d, if made.is_ok() { z.len() } else { d.len() });
        if stopped() { return Err(STOPPED.into()) }
        let (hash, n, kind, note) = match other {
            Some(o) => { z = o; (crate::sha256::sha256(&d), z.len() as u64, Kind::Mixed, MIXED_BLOCK) }
            None => { let (hash, n, note) = made?; (hash, n, Kind::Video, note) }
        };
        to.write_all(&z).map_err(cant_write)?;
        return Ok((hash, n, kind, note));
    }
    from.seek(SeekFrom::Start(0)).map_err(cant_read)?;
    let unknown = index.as_ref().map(|i| no_method(&i.codec));
    let kind = best(t, from, size, index.is_some_and(|i| !i.tight())).map_err(cant_read)?;
    if stopped() { return Err(STOPPED.into()) }
    if watch::once() {
        let why = unknown.clone().filter(|_| kind.is_none()).unwrap_or(if kind.is_none() { NO_GAIN.into() } else { String::new() });
        sample(t, from, size, kind, &why).map_err(cant_read)?;
        return Err(why);
    }
    let name = &watch::name();
    if kind.is_none() && watch::wanted() { sample(t, from, size, None, unknown.as_deref().unwrap_or(NO_GAIN)).map_err(cant_read)? }
    let Some(kind) = kind else { return Err(unknown.unwrap_or(NO_GAIN.into())) };
    let (mut hash, mut written) = (Sha256::new(), 0u64);
    std::thread::scope(|s| {
        let mut busy = VecDeque::new();
        let (mut left, mut done) = (size, 0u64);
        let most = window(block(kind));
        while left > 0 || !busy.is_empty() {
            if left > 0 && busy.len() < most {
                let d = full(from, left.min(block(kind) as u64) as usize).map_err(cant_read)?;
                left -= d.len() as u64;
                hash.update(&d);
                busy.push_back(begin(s, d.len(), 2, move || {
                    if stopped() { return Err(()) }
                    watch::set_name(name);
                    let Some(z) = smaller_shown(t, kind, &d) else { return Ok((d.len(), true, d)) };
                    if !crate::pool::trusted() && larger(t, kind, &z, d.len()).as_ref() != Some(&d) { return Err(()) }
                    Ok((d.len(), false, z))
                }));
                continue;
            }
            let (n, stored, z) = first(&mut busy, done, step).unwrap_or(Err(())).map_err(|_| if stopped() { STOPPED } else { "The check failed, so nothing was saved." })?;
            to.write_all(&(z.len() as u32 | if stored { STORED } else { 0 }).to_le_bytes()).and_then(|_| to.write_all(&z)).map_err(cant_write)?;
            written += 4 + z.len() as u64;
            done += n as u64;
            crate::pool::set_made(done, written);
            if !step(done + ahead(&busy)) { return Err(STOPPED.to_string()) }
        }
        Ok(())
    })?;
    if let Some(e) = unknown.filter(|_| written * 100 >= size * 97) { return Err(e) }
    Ok((hash.finish(), written, kind, block(kind)))
}

/// Restores the blocks after the header. The caller compares the checksum that is returned.
pub fn unpack(t: &Tables, kind: Kind, from: &mut impl Read, size: u64, to: &mut impl Write, step: &dyn Fn(u64) -> bool) -> Result<[u8; 32], String> {
    if kind == Kind::Video { return video::unpack(t, from, size, to, step) }
    let (mut hash, name) = (Sha256::new(), &watch::name());
    std::thread::scope(|s| {
        let mut busy = VecDeque::new();
        let (mut left, mut done) = (size, 0u64);
        let most = window(block(kind));
        while left > 0 || !busy.is_empty() {
            if left > 0 && busy.len() < most {
                let n = left.min(block(kind) as u64) as usize;
                let head = full(from, 4).map_err(|_| DAMAGED)?;
                let head = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
                let (stored, bytes) = (head & STORED != 0, (head & !STORED) as usize);
                if bytes > n || (stored && bytes != n) { return Err(DAMAGED.to_string()) }
                let z = full(from, bytes).map_err(|_| DAMAGED)?;
                left -= n as u64;
                busy.push_back(begin(s, n, 1, move || { watch::set_name(name); if stopped() { None } else if stored { Some(z) } else { larger_shown(t, kind, &z, n) } }));
                continue;
            }
            let d = first(&mut busy, done, step).flatten().ok_or(if stopped() { STOPPED } else { DAMAGED })?;
            hash.update(&d);
            to.write_all(&d).map_err(|e| format!("Can't write: {e}"))?;
            done += d.len() as u64;
            if !step(done + ahead(&busy)) { return Err(STOPPED.to_string()) }
        }
        Ok(())
    })?;
    Ok(hash.finish())
}
