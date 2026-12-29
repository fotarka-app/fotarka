//! Picture files: PNG, GIF, TIFF, BMP, TGA, PNM, DPX, EXR and FITS. Finds the pixels, undoes the compression of the file (Deflate or
//! LZW) so that it can be done again exactly, and gives the pixels to the models in raster.rs. Whatever is unusual stays as it
//! is or gives None, and then the file is treated in another way.
use crate::{any, watch, blocks::{expand, squeeze}, bytes, camera, coder::*, deflate::{self, Way}, lzw, pool::{parallel, stopped, work}, raster::{self, Shape}, video::{get, put}};

const PLAIN: u32 = 0;
const PNG: u32 = 1;    // Deflate, in chunks with checksums
const ZLIB: u32 = 2;
const LZW: u32 = 3;
const GIF: u32 = 4;    // LZW, in blocks of 255 bytes

const NONE: u32 = 0;
const FILTERS: u32 = 1; // of PNG, one for every row
const STEPS: u32 = 2;   // of TIFF: differences between neighbours
const SIGNED: u32 = 4;  // of FITS: numbers from -32768 (v1.6)
const HALVES: u32 = 3;  // of EXR: differences between bytes, and first all lower halves

/// Pictures of one kind, and how they are stored. All of this is saved, so that restoring needs nothing else.
#[derive(Clone, PartialEq, Debug, Default)]
struct Plan {
    wrap: u32,
    before: u32,                  // what was done to the bytes before they were compressed
    width: usize,
    channels: usize,
    bits: usize,                  // 8, 16, or 10 for three numbers in 32 bits
    big: bool,                    // the higher byte comes first
    apart: bool,                  // every row has all numbers of one colour first
    lead: usize,                  // bytes before every row
    row: usize,                   // bytes of a row, with everything
    areas: Vec<[usize; 3]>,       // place and size in the file, and size of the content
}

fn num(d: &[u8], at: usize, n: usize, little: bool) -> Option<usize> { camera::num(d, at, n, little) }

fn find(d: &[u8]) -> Vec<Plan> {
    let one = |p: Option<Plan>| p.into_iter().collect();
    match d.get(..4) {
        Some(b"\x89PNG") => one(png(d)),
        Some(b"GIF8") => gif(d).unwrap_or_default(),
        Some(b"II*\0") | Some(b"MM\0*") => tiff(d),
        Some(b"SDPX") | Some(b"XPDS") => one(dpx(d)),
        Some(b"v/1\x01") => one(exr(d)),
        Some(b"SIMP") => one(fits(d)),
        Some([b'B', b'M', ..]) => one(bmp(d)),
        Some([b'P', b'5' | b'6', ..]) => one(pnm(d)),
        Some(_) => one(tga(d)),
        None => Vec::new(),
    }
}

fn png(d: &[u8]) -> Option<Plan> {
    if d.get(12..16)? != b"IHDR" { return None }
    let (width, height, bits, color) = (num(d, 16, 4, false)?, num(d, 20, 4, false)?, d[24] as usize, *d.get(25)?);
    if d.get(26..29)? != [0, 0, 0] || width == 0 || height == 0 || width > 1 << 20 || height > 1 << 20 { return None }
    let channels = match color { 0 | 3 => 1, 2 => 3, 4 => 2, 6 => 4, _ => return None };
    let row = 1 + (width * channels * bits).div_ceil(8);
    let mut at = 8;
    while d.get(at + 4..at + 8)? != b"IDAT" { at += 12 + num(d, at, 4, false)? }
    let from = at;
    while d.get(at + 4..at + 8) == Some(b"IDAT") { at += 12 + num(d, at, 4, false)? }
    let (width, bits) = if bits < 8 { (row - 1, 8) } else { (width, bits) };
    (at <= d.len()).then(|| Plan { wrap: PNG, before: FILTERS, width, channels, bits, big: true, lead: 1, row, areas: vec![[from, at - from, row * height]], ..Default::default() })
}

fn gif(d: &[u8]) -> Option<Vec<Plan>> {
    let colors = |f: u8| if f & 128 > 0 { 3 << ((f & 7) + 1) } else { 0 };
    let mut at = 13 + colors(*d.get(10)?);
    let mut all: Vec<Plan> = Vec::new();
    loop {
        let skip = |mut at: usize| -> Option<usize> { loop { let n = *d.get(at)? as usize; at += 1 + n; if n == 0 { return Some(at) } } };
        match *d.get(at)? {
            0x21 => at = skip(at + 2)?,
            0x2C => {
                let (width, height) = (num(d, at + 5, 2, true)?, num(d, at + 7, 2, true)?);
                at += 10 + colors(*d.get(at + 9)?);
                let end = skip(at + 1)?;
                if width == 0 || height == 0 { return None }
                let bits = *d.get(at)? as usize;
                if !(2..=8).contains(&bits) { return None }
                let area = [at, end - at, width * height];
                match all.iter_mut().find(|p| p.width == width) { Some(p) => p.areas.push(area), None => all.push(Plan { wrap: GIF, width, channels: 1, bits: 8, row: width, areas: vec![area], ..Default::default() }) }
                at = end;
            }
            _ => break,
        }
    }
    Some(all)
}

fn tiff(d: &[u8]) -> Vec<Plan> {
    let little = d[0] == b'I';
    let mut all: Vec<Plan> = Vec::new();
    for a in camera::directories(d, little) {
        let look = || -> Option<Plan> {
            let get = |t| camera::tag(d, a, t, little);
            let one = |t, other: usize| get(t).and_then(|v| v.first().copied()).unwrap_or(other);
            let (width, height, kind, color) = (one(256, 0), one(257, 0), one(259, 1), one(262, 0));
            if width == 0 || height == 0 || width > 1 << 20 || height > 1 << 20 || color == 32803 || one(266, 1) != 1 { return None }
            let bits = get(258).unwrap_or(vec![1]);
            if bits.iter().any(|b| *b != bits[0]) { return None }
            let (bits, samples, apart) = (bits[0], one(277, 1), one(284, 1) == 2);
            if ![1, 2, 4, 8, 16].contains(&bits) || samples == 0 || samples > 64 { return None }
            let channels = if apart { 1 } else { samples };
            let (w, h, at, len) = if get(324).is_some() { (one(322, 0), one(323, 0), get(324)?, get(325)?) } else { (width, one(278, height).min(height), get(273)?, get(279)?) };
            if w == 0 || h == 0 || at.len() != len.len() { return None }
            let row = (w * channels * bits).div_ceil(8);
            let tiles = get(324).is_some();
            let down = height.div_ceil(h);
            let across = if tiles { width.div_ceil(w) } else { 1 };
            if at.len() != down * across * if apart { samples } else { 1 } { return None }
            let wrap = match kind { 1 => PLAIN, 5 => LZW, 8 | 32946 => ZLIB, _ => return None };
            let before = match one(317, 1) { 1 => NONE, 2 if bits >= 8 => STEPS, _ => return None };
            let areas: Vec<_> = at.iter().zip(&len).enumerate().map(|(k, (&at, &len))| [at, len, row * if tiles { h } else { h.min(height - k % down * h) }]).collect();
            if wrap == PLAIN && areas.iter().any(|a| a[1] != a[2]) { return None }
            let (w, bits) = if bits < 8 { (row, 8) } else { (w, bits) };
            let (width, channels) = if channels > 4 || bits < 8 { (w * channels, 1) } else { (w, channels) };
            if before == STEPS && channels != samples && !apart { return None }
            Some(Plan { wrap, before: if wrap == PLAIN { NONE } else { before }, width, channels, bits, big: !little, row, areas, ..Default::default() })
        };
        if let Some(p) = look() { all.push(p) }
    }
    all
}

fn bmp(d: &[u8]) -> Option<Plan> {
    let (at, width, height, bits, kind) = (num(d, 10, 4, true)?, num(d, 18, 4, true)?, num(d, 22, 4, true)? as i32, num(d, 28, 2, true)?, num(d, 30, 4, true)?);
    let height = height.unsigned_abs() as usize;
    if num(d, 14, 4, true)? < 40 || !(kind == 0 || kind == 3 && bits == 32) || width == 0 || height == 0 || width > 1 << 20 || height > 1 << 20 { return None }
    let row = (width * bits).div_ceil(32) * 4;
    let (width, channels) = match bits { 24 => (width, 3), 32 => (width, 4), 8 => (width, 1), 1 | 4 | 16 => (row, 1), _ => return None };
    Some(Plan { width, channels, bits: 8, row, areas: vec![[at, row * height, row * height]], ..Default::default() })
}

fn tga(d: &[u8]) -> Option<Plan> {
    let (width, height, bits) = (num(d, 12, 2, true)?, num(d, 14, 2, true)?, d[16] as usize);
    if d[1] != 0 || !matches!((d[2], bits), (2, 24 | 32) | (3, 8)) || width == 0 || height == 0 || *d.get(17)? & 0xC0 > 0 { return None }
    let (at, row) = (18 + d[0] as usize, width * bits / 8);
    let left = d.len().checked_sub(at + row * height)?;
    if left > 0 && !d.ends_with(b"TRUEVISION-XFILE.\0") { return None }
    Some(Plan { width, channels: bits / 8, bits: 8, row, areas: vec![[at, row * height, row * height]], ..Default::default() })
}

fn pnm(d: &[u8]) -> Option<Plan> {
    let (mut at, mut v) = (2, [0usize; 3]);
    for n in &mut v {
        while d.get(at)?.is_ascii_whitespace() || d[at] == b'#' { if d[at] == b'#' { while *d.get(at)? != b'\n' { at += 1 } } else { at += 1 } }
        while d.get(at)?.is_ascii_digit() { *n = *n * 10 + (d[at] - b'0') as usize; at += 1; if *n > 1 << 20 { return None } }
    }
    let [width, height, max] = v;
    let (channels, bits) = (if d[1] == b'6' { 3 } else { 1 }, if max > 255 { 16 } else { 8 });
    let row = width * channels * bits / 8;
    if row == 0 || height == 0 || max > 65535 { return None }
    // There may be several pictures, one after the other: only the first is treated here.
    Some(Plan { width, channels, bits, big: true, row, areas: vec![[at + 1, row * height, row * height]], ..Default::default() })
}

fn dpx(d: &[u8]) -> Option<Plan> {
    let little = d[0] == b'X';
    let (at, width, height, kind, bits, how) = (num(d, 4, 4, little)?, num(d, 772, 4, little)?, num(d, 776, 4, little)?, *d.get(800)?, *d.get(803)? as usize, num(d, 804, 2, little)?);
    let channels = match kind { 50 => 3, 51 | 52 => 4, 1..=6 => 1, _ => return None };
    if width == 0 || height == 0 || width > 1 << 20 || height > 1 << 20 || num(d, 770, 2, little)? != 1 { return None }
    let row = match bits { 8 => width * channels, 10 if how == 1 && width * channels % 3 == 0 => width * channels / 3 * 4, 12 if how == 1 => width * channels * 2, 16 => width * channels * 2, _ => return None };
    let row = row.div_ceil(4) * 4;
    Some(Plan { width, channels, bits: if bits == 12 { 16 } else { bits }, big: !little, row, areas: vec![[at, row * height, row * height]], ..Default::default() })
}

/// Pictures of telescopes, without compression. A cube has several of them, one after the other.
fn fits(d: &[u8]) -> Option<Plan> {
    let (mut bits, mut size, mut at) = (0i32, [1usize; 4], 0);
    loop {
        let card = d.get(at..at + 80)?;
        at += 80;
        let value = || std::str::from_utf8(&card[10..]).ok()?.split('/').next()?.trim().parse::<i32>().ok();
        match &card[..8] {
            b"BITPIX  " => bits = value()?,
            b"NAXIS   " => if !(2..=4).contains(&value()?) { return None },
            b"END     " => break,
            c if c.starts_with(b"NAXIS") && c[6] == b' ' => *size.get_mut((c[5] as usize).checked_sub(b'1' as usize)?)? = usize::try_from(value()?).ok()?,
            _ => {}
        }
    }
    let at = at.div_ceil(2880) * 2880;
    let [width, height, a, b] = size;
    if !matches!(bits, 8 | 16) || width == 0 || height == 0 || width > 1 << 20 || height > 1 << 20 { return None }
    let row = width * bits as usize / 8;
    let all = row.checked_mul(height)?.checked_mul(a)?.checked_mul(b)?;
    if all == 0 || at + all > d.len() { return None }
    Some(Plan { before: if bits == 16 { SIGNED } else { NONE }, width, channels: 1, bits: bits as usize, big: true, row, areas: vec![[at, all, all]], ..Default::default() })
}

fn exr(d: &[u8]) -> Option<Plan> {
    if num(d, 4, 4, true)? != 2 { return None } // tiles, several parts and so on
    let text = |at: usize| -> Option<(&[u8], usize)> { let n = d.get(at..)?.iter().take(256).position(|b| *b == 0)?; Some((&d[at..at + n], at + n + 1)) };
    let (mut at, mut channels, mut kind, mut size) = (8, 0, None, None);
    loop {
        let (name, a) = text(at)?;
        if name.is_empty() { at = a; break }
        let (_, a) = text(a)?;
        let n = num(d, a, 4, true)?;
        let v = d.get(a + 4..a.checked_add(4 + n)?)?;
        match name {
            b"channels" => {
                let mut b = a + 4;
                loop {
                    let (name, e) = text(b)?;
                    if name.is_empty() { break }
                    if num(d, e, 4, true)? != 1 || num(d, e + 8, 4, true)? != 1 || num(d, e + 12, 4, true)? != 1 { return None } // only 16-bit numbers
                    channels += 1;
                    b = e + 16;
                }
            }
            b"compression" => kind = v.first().copied(),
            b"dataWindow" => { let g = |k| num(v, k, 4, true).map(|v| v as u32 as i32 as i64); size = Some(((g(8)? - g(0)? + 1) as usize, (g(12)? - g(4)? + 1) as usize)) }
            _ => {}
        }
        at = a + 4 + n;
    }
    let ((width, height), lines) = (size?, match kind? { 0 | 2 => 1, 3 => 16, _ => return None });
    if channels == 0 || width == 0 || height == 0 || width > 1 << 20 || height > 1 << 20 || channels > 1000 { return None }
    let row = width * channels * 2;
    let blocks = height.div_ceil(lines);
    let mut areas = Vec::new();
    at += 8 * blocks;
    for k in 0..blocks {
        let n = num(d, at + 4, 4, true)?;
        let all = row * lines.min(height - k * lines);
        if n > all || kind == Some(0) && n != all { return None }
        areas.push([at + 8, n, all]);
        at += 8 + n;
    }
    let (width, channels, apart) = if channels > 4 { (width * channels, 1, false) } else { (width, channels, true) };
    let packed = kind != Some(0);
    Some(Plan { wrap: if packed { ZLIB } else { PLAIN }, before: if packed { HALVES } else { NONE }, width, channels, bits: 16, apart, row, areas, ..Default::default() })
}

const CRC: [u32; 256] = {
    let (mut t, mut k) = ([0u32; 256], 0);
    while k < 256 { let (mut c, mut n) = (k as u32, 0); while n < 8 { c = if c & 1 > 0 { 0xEDB88320 ^ c >> 1 } else { c >> 1 }; n += 1 } t[k] = c; k += 1 }
    t
};
fn crc(d: &[u8]) -> u32 { !d.iter().fold(!0u32, |c, &b| CRC[(c as u8 ^ b) as usize] ^ c >> 8) }

/// Undoes the compression of one area. Returns the content, some numbers and the notes on the compression.
fn open(p: &Plan, a: &[usize; 3], d: &[u8], way: &mut Option<Way>) -> Option<(Vec<u8>, Vec<u32>, Vec<u8>)> {
    let (z, all) = (&d[a[0]..a[0] + a[1]], a[2]);
    let mut n = Vec::new();
    let mut zlib = |z: &[u8], n: &mut Vec<u32>| -> Option<(Vec<u8>, Vec<u8>)> {
        let window = 1usize << (8 + (z.first()? >> 4).min(7));
        let body = z.get(2..)?;
        let (raw, used) = deflate::inflate(body, all)?;
        if raw.len() != all || body.get(used..used + 4)? != deflate::adler(&raw).to_be_bytes() { return None }
        let body = &body[..used];
        let w = *way.get_or_insert_with(|| deflate::settle(&raw, body, window, p.row));
        let mut e = Encoder::new();
        if deflate::code(&mut e, &raw, body, w, window, None)? != body { return None }
        let tail = &z[2 + used + 4..];
        n.extend([z[0] as u32, z[1] as u32, w.level as u32 | (w.filtered as u32) << 4 | (w.wide as u32) << 5 | (w.ng as u32) << 6, tail.len() as u32]);
        if w.ng > 0 { n.push(w.feed) }
        n.extend(tail.iter().map(|b| *b as u32));
        if tail.len() > 64 { return None }
        Some((raw, e.finish()))
    };
    match p.wrap {
        PLAIN => Some((z.to_vec(), n, Vec::new())),
        PNG => {
            let (mut all, mut at, mut sizes) = (Vec::with_capacity(z.len()), 0, Vec::new());
            while at < z.len() {
                let k = num(z, at, 4, false)?;
                let c = z.get(at + 4..at + 8 + k)?;
                if num(z, at + 8 + k, 4, false)? as u32 != crc(c) { return None }
                all.extend_from_slice(&c[4..]);
                sizes.push(k as u32);
                at += 12 + k;
            }
            // Mostly they all have the same size, except the last.
            let same = sizes[..sizes.len() - 1].iter().all(|s| *s == sizes[0]);
            n.extend([sizes.len() as u32, same as u32]);
            if same { n.extend([sizes[0], *sizes.last()?]) } else { n.extend(&sizes) }
            let (raw, notes) = zlib(&all, &mut n)?;
            Some((raw, n, notes))
        }
        ZLIB => {
            if z.len() == all { n.push(256); return Some((z.to_vec(), n, Vec::new())) } // EXR: this part was not packed
            let (raw, notes) = zlib(z, &mut n)?;
            Some((raw, n, notes))
        }
        _ => {
            let (kind, z) = if p.wrap == LZW { (lzw::Kind { bits: 8, high: true }, z.to_vec()) } else {
                let mut all = Vec::with_capacity(z.len());
                let mut at = 1;
                loop {
                    let k = z[at] as usize;
                    if k == 0 { break }
                    if k < 255 && z[at + 1 + k] != 0 { return None }
                    all.extend_from_slice(&z[at + 1..at + 1 + k]);
                    at += 1 + k;
                }
                (lzw::Kind { bits: z[0] as u32, high: false }, all)
            };
            let (raw, starts, used) = lzw::unpack(&z, kind, all)?;
            if raw.len() != all || lzw::pack(&raw, kind, &starts)? != z[..used] || z.len() - used > 64 { return None }
            n.extend([kind.bits, (z.len() - used) as u32]);
            n.extend(z[used..].iter().map(|b| *b as u32));
            n.push(starts.len() as u32);
            let mut before = 0;
            for s in starts { n.push((s.wrapping_sub(before) as i32 as u32) << 1 ^ ((s.wrapping_sub(before) as i32) >> 31) as u32); before = s }
            Some((raw, n, Vec::new()))
        }
    }
}

/// The opposite.
fn close(p: &Plan, raw: &[u8], n: &mut std::slice::Iter<u32>, notes: &[u8]) -> Option<Vec<u8>> {
    let zlib = |a: u32, n: &mut std::slice::Iter<u32>| -> Option<Vec<u8>> {
        let (b, w, tail) = (*n.next()?, *n.next()?, *n.next()? as usize);
        let way = Way { level: (w & 15) as u8, filtered: w & 16 > 0, wide: w & 32 > 0, ng: (w >> 6 & 7) as u8, feed: if w >> 6 > 0 { *n.next()? } else { 0 } };
        if way.level > 9 || w > 511 || way.ng > 0 && !(3..7).contains(&way.level) || tail > 64 { return None }
        let mut z = vec![a as u8, b as u8];
        z.extend(deflate::code(&mut Decoder::new(notes), raw, &[], way, 1 << (8 + (a as u8 >> 4).min(7)), None)?);
        z.extend(deflate::adler(raw).to_be_bytes());
        for _ in 0..tail { z.push(*n.next()? as u8) }
        Some(z)
    };
    match p.wrap {
        PLAIN => Some(raw.to_vec()),
        PNG => {
            let (count, same) = (*n.next()? as usize, *n.next()? == 1);
            if count > 1 << 24 || count == 0 { return None }
            let sizes = if same { let (a, b) = (*n.next()?, *n.next()?); let mut v = vec![a; count]; v[count - 1] = b; v } else { (0..count).map(|_| n.next().copied()).collect::<Option<Vec<_>>>()? };
            let a = *n.next()?;
            let z = zlib(a, n)?;
            let (mut out, mut at) = (Vec::with_capacity(z.len() + 12 * count), 0);
            for k in sizes {
                out.extend_from_slice(&k.to_be_bytes());
                let from = out.len();
                out.extend_from_slice(b"IDAT");
                out.extend_from_slice(z.get(at..at + k as usize)?);
                at += k as usize;
                let c = crc(&out[from..]);
                out.extend_from_slice(&c.to_be_bytes());
            }
            Some(out)
        }
        ZLIB => { let a = *n.next()?; if a == 256 { Some(raw.to_vec()) } else { zlib(a, n) } }
        _ => {
            let (bits, tail) = (*n.next()?, *n.next()? as usize);
            if !(2..=8).contains(&bits) || tail > 64 { return None }
            let tail: Vec<u8> = n.by_ref().take(tail).map(|b| *b as u8).collect();
            let count = *n.next()? as usize;
            let mut before = 0u32;
            let starts: Vec<u32> = n.by_ref().take(count).map(|v| { before = before.wrapping_add(v >> 1 ^ (v & 1).wrapping_neg()); before }).collect();
            if starts.iter().map(|s| *s as usize).sum::<usize>() > raw.len() { return None }
            let mut z = lzw::pack(raw, lzw::Kind { bits, high: p.wrap == LZW }, &starts)?;
            z.extend(tail);
            if p.wrap == LZW { return Some(z) }
            let mut out = vec![bits as u8];
            for part in z.chunks(255) { out.push(part.len() as u8); out.extend_from_slice(part) }
            out.push(0);
            Some(out)
        }
    }
}

/// From the bytes of an area to plain rows, or back.
fn undo(p: &Plan, d: &mut [u8]) -> Option<()> {
    match p.before {
        FILTERS => {
            let step = p.channels * p.bits / 8;
            for y in 0..d.len() / p.row {
                let (a, b) = d.split_at_mut(y * p.row);
                let (up, now) = (if y > 0 { &a[(y - 1) * p.row + 1..] } else { &[][..] }, &mut b[..p.row]);
                let (kind, now) = now.split_first_mut()?;
                match *kind {
                    0 => {}
                    1 => for k in step..now.len() { now[k] = now[k].wrapping_add(now[k - step]) },
                    2 => if y > 0 { for (v, u) in now.iter_mut().zip(up) { *v = v.wrapping_add(*u) } },
                    3 | 4 => for k in 0..now.len() {
                        let (a, b, c) = around(now, up, k, step);
                        now[k] = now[k].wrapping_add(if *kind == 3 { ((a as u32 + b as u32) / 2) as u8 } else { paeth(a, b, c) });
                    },
                    _ => return None,
                }
            }
        }
        STEPS => for row in d.chunks_mut(p.row) {
            if p.bits == 8 { for k in p.channels..row.len() { row[k] = row[k].wrapping_add(row[k - p.channels]) } }
            else { for k in (p.channels * 2..row.len()).step_by(2) { let v = two(row, k, p.big).wrapping_add(two(row, k - p.channels * 2, p.big)); set(row, k, v, p.big) } }
        },
        SIGNED => for v in d.iter_mut().step_by(2) { *v ^= 128 },
        HALVES => {
            for k in 1..d.len() { d[k] = d[k - 1].wrapping_add(d[k]).wrapping_sub(128) }
            let (a, b) = d.split_at(d.len().div_ceil(2));
            let all: Vec<u8> = (0..d.len()).map(|k| if k % 2 == 0 { a[k / 2] } else { b[k / 2] }).collect();
            d.copy_from_slice(&all);
        }
        _ => {}
    }
    Some(())
}

fn redo(p: &Plan, d: &mut [u8]) -> Option<()> {
    match p.before {
        FILTERS => {
            let step = p.channels * p.bits / 8;
            for y in (0..d.len() / p.row).rev() {
                let (a, b) = d.split_at_mut(y * p.row);
                let (up, now) = (if y > 0 { &a[(y - 1) * p.row + 1..] } else { &[][..] }, &mut b[..p.row]);
                let (kind, now) = now.split_first_mut()?;
                match *kind {
                    0 => {}
                    1 => for k in (step..now.len()).rev() { now[k] = now[k].wrapping_sub(now[k - step]) },
                    2 => if y > 0 { for (v, u) in now.iter_mut().zip(up) { *v = v.wrapping_sub(*u) } },
                    3 | 4 => for k in (0..now.len()).rev() {
                        let (a, b, c) = around(now, up, k, step);
                        now[k] = now[k].wrapping_sub(if *kind == 3 { ((a as u32 + b as u32) / 2) as u8 } else { paeth(a, b, c) });
                    },
                    _ => return None,
                }
            }
        }
        STEPS => for row in d.chunks_mut(p.row) {
            if p.bits == 8 { for k in (p.channels..row.len()).rev() { row[k] = row[k].wrapping_sub(row[k - p.channels]) } }
            else { for k in (p.channels * 2..row.len()).step_by(2).collect::<Vec<_>>().into_iter().rev() { let v = two(row, k, p.big).wrapping_sub(two(row, k - p.channels * 2, p.big)); set(row, k, v, p.big) } }
        },
        SIGNED => for v in d.iter_mut().step_by(2) { *v ^= 128 },
        HALVES => {
            let half = d.len().div_ceil(2);
            let mut all = vec![0u8; d.len()];
            for (k, &v) in d.iter().enumerate() { all[if k % 2 == 0 { k / 2 } else { half + k / 2 }] = v }
            for k in (1..all.len()).rev() { all[k] = all[k].wrapping_sub(all[k - 1]).wrapping_add(128) }
            d.copy_from_slice(&all);
        }
        _ => {}
    }
    Some(())
}

#[inline(always)]
fn around(now: &[u8], up: &[u8], k: usize, step: usize) -> (u8, u8, u8) {
    let b = up.get(k).copied().unwrap_or(0);
    if k >= step { (now[k - step], b, up.get(k - step).copied().unwrap_or(0)) } else { (0, b, 0) }
}
#[inline(always)]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (x, y, z) = (a as i32, b as i32, c as i32);
    let (p, q, r) = ((y - z).abs(), (x - z).abs(), (x + y - 2 * z).abs());
    if p <= q && p <= r { a } else if q <= r { b } else { c }
}
#[inline(always)]
fn two(d: &[u8], k: usize, big: bool) -> u16 { if big { u16::from_be_bytes([d[k], d[k + 1]]) } else { u16::from_le_bytes([d[k], d[k + 1]]) } }
#[inline(always)]
fn set(d: &mut [u8], k: usize, v: u16, big: bool) { d[k..k + 2].copy_from_slice(&if big { v.to_be_bytes() } else { v.to_le_bytes() }) }

impl Plan {
    fn numbers(&self) -> usize { self.width * self.channels }
    fn used(&self) -> usize { match self.bits { 8 => self.numbers(), 10 => self.numbers() / 3 * 4, _ => self.numbers() * 2 } }
    /// The place of number k of a row.
    #[inline(always)]
    fn place(&self, k: usize) -> usize { if self.apart { k % self.channels * self.width + k / self.channels } else { k } }
    fn read_row(&self, row: &[u8], px: &mut [u16]) {
        let d = &row[self.lead..];
        match self.bits {
            8 => for (k, p) in px.iter_mut().enumerate() { *p = d[self.place(k)] as u16 },
            10 => for (p, b) in px.chunks_mut(3).zip(d.chunks(4)) { let v = if self.big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }; for k in 0..3 { p[k] = (v >> (22 - 10 * k) & 1023) as u16 } },
            _ => for (k, p) in px.iter_mut().enumerate() { *p = two(d, 2 * self.place(k), self.big) },
        }
    }
    fn write_row(&self, row: &mut [u8], px: &[u16]) {
        let d = &mut row[self.lead..];
        match self.bits {
            8 => for (k, p) in px.iter().enumerate() { d[self.place(k)] = *p as u8 },
            10 => for (p, b) in px.chunks(3).zip(d.chunks_mut(4)) { let v = (p[0] as u32) << 22 | (p[1] as u32 & 1023) << 12 | (p[2] as u32 & 1023) << 2; b.copy_from_slice(&if self.big { v.to_be_bytes() } else { v.to_le_bytes() }) },
            _ => for (k, p) in px.iter().enumerate() { set(d, 2 * self.place(k), *p, self.big) },
        }
    }
    fn good(&self) -> bool {
        self.width > 0 && self.channels > 0 && self.channels <= 4 && [8, 10, 16].contains(&self.bits) && self.numbers() < 1 << 28 && self.lead <= 1 && self.lead + self.used() <= self.row
            && self.row < 1 << 28 && self.areas.iter().all(|a| a[2] % self.row == 0) && (self.bits != 10 || self.numbers() % 3 == 0) && (self.before != FILTERS || self.lead == 1)
            && (self.before != STEPS || self.lead == 0)
    }
    fn save(&self, n: &mut Vec<u32>) {
        n.extend([self.wrap | self.before << 4 | (self.big as u32) << 8 | (self.apart as u32) << 9, self.width as u32, self.channels as u32, self.bits as u32, self.lead as u32, self.row as u32, self.areas.len() as u32]);
        let mut at = 0;
        for a in &self.areas { n.extend([(a[0] as u32).wrapping_sub(at), a[1] as u32, (a[2] / self.row) as u32]); at = (a[0] + a[1]) as u32 }
    }
    fn load(n: &mut std::slice::Iter<u32>) -> Option<Plan> {
        let mut get = || n.next().map(|v| *v as usize);
        let k = get()?;
        let mut p = Plan { wrap: k as u32 & 15, before: k as u32 >> 4 & 15, big: k >> 8 & 1 > 0, apart: k >> 9 & 1 > 0, width: get()?, channels: get()?, bits: get()?, lead: get()?, row: get()?, areas: Vec::new() };
        let (count, mut at) = (get()?, 0u32);
        for _ in 0..count { let (a, b, c) = (get()?, get()?, get()?); let from = at.wrapping_add(a as u32); p.areas.push([from as usize, b, c.checked_mul(p.row)?]); at = from.wrapping_add(b as u32) }
        p.good().then_some(p)
    }
}

/// Rows of each part that a thread works on.
fn band(p: &Plan, rows: usize) -> usize { rows.div_ceil((p.numbers() * rows / 1_000_000).clamp(1, 16)).max(1) }

/// Number the values that occur, if there may be fewer than 65536.
fn ranks(px: &mut [u16], side: &mut Vec<u8>) -> i32 {
    let mut used = vec![false; 65536];
    px.iter().for_each(|p| used[*p as usize] = true);
    let mut rank = vec![0u16; 65536];
    let (mut n, mut table) = (0, vec![0u8; 8192]);
    for k in 0..65536 { if used[k] { rank[k] = n as u16; n += 1; table[k >> 3] |= 1 << (k & 7) } }
    px.iter_mut().for_each(|p| *p = rank[*p as usize]);
    side.extend_from_slice(&table);
    n - 1
}

fn is_plain(all: &[Plan]) -> bool { all.iter().all(|p| p.wrap == PLAIN) }

/// Codes pixels: model and the streams. The whole file is restored and compared at the end, so nothing is proven here.
fn sheet(p: &Plan, begun: std::time::Instant, rows: usize) -> watch::Sheet { watch::Sheet::new(watch::PICTURE, begun, (p.width / 1000).max(1), p.width, rows) }
/// Most kinds keep red first, a few blue.
fn colours(d: &[u8], p: &Plan) -> watch::How { watch::How { swap: p.channels > 2 && (d.starts_with(b"BM") || d.starts_with(&[0x76, 0x2F, 0x31, 1]) || tga(d).is_some()), gain: 4.0, turn: if upside_down(d) { 4 } else { 1 }, ..Default::default() } }
/// Some BMP and TGA files start with the row at the bottom.
fn upside_down(d: &[u8]) -> bool { if d.starts_with(b"BM") { num(d, 22, 4, true).is_some_and(|h| (h as i32) > 0) } else { d.len() > 18 && d[17] & 0x20 == 0 && tga(d).is_some() } }

fn model(t: &Tables, p: &Plan, px: &mut [u16], max: i32, show: &Option<watch::Claim>) -> Option<(u8, Vec<Vec<u8>>)> {
    let begun = std::time::Instant::now();
    let s = Shape { width: p.width, channels: p.channels, max };
    let model = work(|| raster::choose(t, px, s));
    let rows = band(p, px.len() / p.numbers());
    // Bands of rows that don't fill the cells would not fit together.
    let rows = if rows * p.numbers() < px.len() { rows } else { px.len() / p.numbers() };
    let streams = parallel(px.chunks_mut(rows * p.numbers()).enumerate().map(|(k, x)| move || {
        if stopped() { return None }
        let mut e = Encoder::new();
        match show { Some(c) => c.run(k, sheet(p, begun, x.len() / p.numbers()), || raster::code(&mut e, t, x, s, model)), None => raster::code(&mut e, t, x, s, model) }
        Some(e.finish())
    }).collect());
    Some((model, streams.into_iter().collect::<Option<_>>()?))
}

/// All streams of a picture file: first the notes and what isn't pixels, then the rest.
/// Also says whether only v1.6 and later can open it.
pub fn pack(t: &Tables, d: &[u8]) -> Option<(Vec<Vec<u8>>, bool)> {
    let mut new = false;
    let mut plans: Vec<Plan> = work(|| find(d)).into_iter().filter(|p| p.good() && !p.areas.is_empty() && p.areas.iter().all(|a| a[1] > 0 && a[0].checked_add(a[1]).is_some_and(|e| e <= d.len()))).collect();
    // Every byte may only belong to one of them.
    let clash = |all: &[Plan]| { let mut v: Vec<_> = all.iter().flat_map(|p| p.areas.iter().map(|a| (a[0], a[0] + a[1]))).collect(); v.sort(); v.windows(2).any(|w| w[0].1 > w[1].0) };
    if clash(&plans) { plans.truncate(1); if clash(&plans) { return None } }
    let (mut notes, mut extra, mut pieces, mut done): (Vec<u32>, Vec<u8>, Vec<Vec<u8>>, Vec<Plan>) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for p in plans {
        // The first area shows how the others were made.
        let mut way = None;
        let first = work(|| open(&p, &p.areas[0], d, &mut way));
        let Some(first) = first else { continue };
        let ng = way.is_some_and(|w| w.ng > 0);
        let rest = parallel(p.areas[1..].iter().map(|a| { let (p, mut way) = (&p, way); move || if stopped() { None } else { open(p, a, d, &mut way) } }).collect());
        let Some(mut parts) = std::iter::once(Some(first)).chain(rest).collect::<Option<Vec<_>>>() else { continue };
        let ready = parallel(parts.iter_mut().map(|a| { let p = &p; move || { let real = a.0.clone(); undo(p, &mut a.0)?; let mut again = a.0.clone(); redo(p, &mut again)?; (again == real).then_some(()) } }).collect());
        if ready.iter().any(|r| r.is_none()) { continue }
        let rows: usize = parts.iter().map(|a| a.0.len() / p.row).sum();
        let mut px = vec![0u16; rows * p.numbers()];
        let mut own = Vec::new(); // bytes that are no pixels, such as the filters of PNG
        work(|| for (row, px) in parts.iter().flat_map(|a| a.0.chunks(p.row)).zip(px.chunks_mut(p.numbers())) {
            p.read_row(row, px);
            own.extend_from_slice(&row[..p.lead]);
            own.extend_from_slice(&row[p.lead + p.used()..]);
        });
        if p.bits == 10 {
            // The two bits that are not used must be zero.
            let mut again = vec![0u8; p.row];
            let same = parts.iter().flat_map(|a| a.0.chunks(p.row)).zip(px.chunks(p.numbers())).all(|(row, px)| { again.copy_from_slice(row); again[p.lead..p.lead + p.used()].fill(0); p.write_row(&mut again, px); again == row });
            if !same { continue }
        }
        let max = if p.bits == 8 { 255 } else { work(|| ranks(&mut px, &mut own)) };
        let show = if p.width >= 48 && px.len() / p.numbers() >= 32 { watch::claim() } else { None };
        let (model, streams) = model(t, &p, &mut px, max, &show)?;
        if let Some(s) = show { s.show(colours(d, &p)) }
        p.save(&mut notes);
        notes.extend([model as u32, max as u32, streams.len() as u32]);
        for a in &parts { notes.push(a.1.len() as u32); notes.extend(&a.1) }
        pieces.extend(parts.into_iter().map(|a| a.2).filter(|_| p.wrap == PNG || p.wrap == ZLIB));
        pieces.extend(streams);
        extra.extend(own);
        new |= ng || p.before == SIGNED;
        done.push(p);
    }
    if done.is_empty() || stopped() { return None }
    // A drawing without compression may repeat in ways that only LZMS finds.
    if is_plain(&done) && d.len() <= crate::blocks::BLOCK {
        let own: usize = pieces.iter().map(|p| p.len()).sum();
        if own * 4 < d.len() && work(|| squeeze(d)).is_some_and(|z| z.len() < own) { return None }
    }
    let mut areas: Vec<_> = done.iter().flat_map(|p| &p.areas).collect();
    areas.sort();
    let mut at = 0;
    for a in areas { extra.extend_from_slice(&d[at..a[0]]); at = a[0] + a[1] }
    extra.extend_from_slice(&d[at..]);
    let mut text = Vec::new();
    put(&mut text, done.len() as u32);
    notes.iter().for_each(|v| put(&mut text, *v));
    let mut head = (text.len() as u32).to_le_bytes().to_vec();
    head.extend_from_slice(&(extra.len() as u32).to_le_bytes());
    text.extend_from_slice(&extra);
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| work(|| squeeze(&text).filter(|z| expand(z, text.len()).as_ref() == Some(&text))));
        let b = if text.len() < 4 << 20 { let mut x = text.clone(); work(|| crate::format::sure(&mut x, |e, d| bytes::code(e, t, d), |c, d| bytes::code(c, t, d))) } else { None };
        (a.join().ok().flatten(), b)
    });
    let (how, z) = [(1u8, a), (2, b)].into_iter().filter_map(|(k, z)| z.map(|z| (k, z))).min_by_key(|z| z.1.len()).filter(|z| z.1.len() < text.len()).unwrap_or((0, text.clone()));
    // The strongest model came with v1.6: others can't open it, so it must be worth it for the whole file.
    let whole = z.len() + pieces.iter().map(|p| p.len()).sum::<usize>();
    // Even half the size of so little would not be.
    let c = if z.len() * 100 > whole && text.len() < 4 << 20 { work(|| any::pack(t, &text)) } else { None };
    let (how, z) = match c.filter(|c| (whole - z.len() + c.len()) * 200 < whole * 199) { Some(c) => { new = true; (3, c) } None => (how, z) };
    head.push(how);
    head.extend(z);
    let mut data = (pieces.len() as u32).to_le_bytes().to_vec();
    pieces.iter().for_each(|p| data.extend_from_slice(&(p.len() as u32).to_le_bytes()));
    pieces.iter().for_each(|p| data.extend_from_slice(p));
    let out = vec![head, data];
    (unpack(t, &out[0], &out[1], d.len())? == d).then_some((out, new))
}

pub fn unpack(t: &Tables, head: &[u8], data: &[u8], size: usize) -> Option<Vec<u8>> {
    let word = |d: &[u8], at: usize| num(d, at, 4, true);
    let (texts, extras, how) = (word(head, 0)?, word(head, 4)?, *head.get(8)?);
    if extras > size + size / 2 + (1 << 20) || texts > size + (1 << 20) { return None }
    let all = texts + extras;
    let text = match how {
        0 => head[9..].to_vec(),
        1 => work(|| expand(&head[9..], all))?,
        2 => { let mut v = vec![0; all]; work(|| bytes::code(&mut Decoder::new(&head[9..]), t, &mut v)); v }
        3 => work(|| any::unpack(t, &head[9..], all))?,
        _ => return None,
    };
    if text.len() != all { return None }
    let (mut text, mut extra) = text.split_at(texts);
    let mut notes = Vec::new();
    while !text.is_empty() { notes.push(get(&mut text)?) }
    let mut n = notes.iter();
    let count = word(data, 0)?;
    let mut at = 4 + 4 * count;
    let mut pieces = Vec::new();
    for k in 0..count { let l = word(data, 4 + 4 * k)?; pieces.push(data.get(at..at.checked_add(l)?)?); at += l }
    let mut pieces = pieces.into_iter();
    let mut made: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for _ in 0..*n.next()? {
        let p = Plan::load(&mut n)?;
        let (model, max, streams) = (*n.next()? as u8, *n.next()? as i32, *n.next()? as usize);
        let rows: usize = p.areas.iter().map(|a| a[2] / p.row).sum();
        let all: usize = p.areas.iter().map(|a| a[2]).sum();
        total = total.checked_add(all)?;
        if total > 6 << 30 || rows == 0 || model > 1 || !(0..=65535).contains(&max) || model == 1 && max > 255 { return None }
        let own: Vec<Vec<u32>> = p.areas.iter().map(|_| { let k = *n.next()? as usize; let v: Vec<u32> = n.by_ref().take(k).copied().collect(); (v.len() == k).then_some(v) }).collect::<Option<_>>()?;
        let wraps: Vec<&[u8]> = p.areas.iter().map(|_| if p.wrap == PNG || p.wrap == ZLIB { pieces.next() } else { Some(&[][..]) }).collect::<Option<_>>()?;
        let mut px = vec![0u16; rows * p.numbers()];
        let s = Shape { width: p.width, channels: p.channels, max };
        let part = band(&p, rows) * p.numbers();
        if px.len().div_ceil(part) != streams { return None }
        let zs: Vec<_> = pieces.by_ref().take(streams).collect();
        if zs.len() != streams { return None }
        let show = if p.width >= 48 && rows >= 32 { watch::claim() } else { None };
        let (seen, begun, plan) = (&show, std::time::Instant::now(), &p);
        parallel(px.chunks_mut(part).zip(zs).enumerate().map(|(k, (x, z))| move || if !stopped() {
            match seen { Some(c) => c.run(k, sheet(plan, begun, x.len() / plan.numbers()), || raster::code(&mut Decoder::new(z), t, x, s, model)), None => raster::code(&mut Decoder::new(z), t, x, s, model) }
        }).collect());
        if let Some(s) = show { let start = rows * (p.row - p.used()) + if p.bits != 8 { 8192 } else { 0 }; s.show(colours(extra.get(start..).unwrap_or(&[]), &p)) }
        let more = p.row - p.used();
        let (mut other, rest) = extra.split_at_checked(rows * more)?;
        extra = rest;
        if p.bits != 8 {
            let (table, rest) = extra.split_at_checked(8192)?;
            extra = rest;
            let list: Vec<u16> = (0..65536usize).filter(|k| table[k >> 3] >> (k & 7) & 1 > 0).map(|k| k as u16).collect();
            if list.is_empty() { return None }
            work(|| px.iter_mut().for_each(|v| *v = list[(*v as usize).min(list.len() - 1)]));
        }
        let mut jobs = Vec::new();
        let mut from = 0;
        for ((a, own), wrap) in p.areas.iter().zip(&own).zip(wraps) {
            let rows = a[2] / p.row;
            let (x, e) = (&px[from..from + rows * p.numbers()], other.get(..rows * more)?);
            other = &other[rows * more..];
            from += x.len();
            let p = &p;
            jobs.push(move || {
                if stopped() { return None }
                let mut d = vec![0u8; a[2]];
                for (k, (row, x)) in d.chunks_mut(p.row).zip(x.chunks(p.numbers())).enumerate() {
                    let e = &e[k * more..(k + 1) * more];
                    row[..p.lead].copy_from_slice(&e[..p.lead]);
                    row[p.lead + p.used()..].copy_from_slice(&e[p.lead..]);
                    p.write_row(row, x);
                }
                redo(p, &mut d)?;
                close(p, &d, &mut own.iter(), wrap).filter(|z| z.len() == a[1]).map(|z| (a[0], z))
            });
        }
        for z in parallel(jobs) { made.push(z?) }
    }
    made.sort_by_key(|m| m.0);
    let mut out = Vec::with_capacity(size);
    for (at, z) in made {
        let k = at.checked_sub(out.len())?;
        let (a, rest) = extra.split_at_checked(k)?;
        extra = rest;
        out.extend_from_slice(a);
        out.extend_from_slice(&z);
        if out.len() > size { return None }
    }
    out.extend_from_slice(extra);
    (out.len() == size).then_some(out)
}
