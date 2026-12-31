//! Camera photos of many makers: finds the pixels, undoes the way the camera stored them, and can store them again in
//! exactly that way. Anything unusual gives None, and the file is treated in another way.
use crate::{crx, fuji, more, pool::parallel, fast::{LARGEST, SMALLEST}, jpeg::{codes, quick_table, Bits}};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How { Ljpeg = 0, Nikon = 1, Packed = 2, Plain = 3, Sony = 4,
    // Since v1.6:
    Panasonic = 5, Steps = 6, Pentax = 7, Olympus = 8, Canon = 9, Wavelet = 10, Fuji = 11 }

impl How {
    /// Files with these need v1.6.
    pub fn new(self) -> bool { self as usize > 4 }
    pub fn from(v: usize) -> Option<How> { use How::*; [Ljpeg, Nikon, Packed, Plain, Sony, Panasonic, Steps, Pentax, Olympus, Canon, Wavelet, Fuji].into_iter().find(|&h| h as usize == v) }
}

/// How the pixels are stored. All of this is saved in the file, so that restoring needs nothing else.
#[derive(Clone, PartialEq, Debug)]
pub struct Plan {
    pub how: How,
    pub width: usize,
    pub height: usize,
    pub period: usize,               // of the colour filter: 2, or 6 for X-Trans
    pub a: [usize; 8],               // depends on `how`
    pub areas: Vec<(usize, usize)>,  // place and size in the file
}

pub(crate) fn num(d: &[u8], at: usize, n: usize, little: bool) -> Option<usize> {
    let b = d.get(at..at.checked_add(n)?)?;
    Some(if little { b.iter().rev().fold(0, |v, &x| v << 8 | x as usize) } else { b.iter().fold(0, |v, &x| v << 8 | x as usize) })
}

/// The values of a tag in a TIFF directory.
pub(crate) fn tag(d: &[u8], dir: usize, wanted: usize, little: bool) -> Option<Vec<usize>> {
    for k in 0..num(d, dir, 2, little)?.min(1000) {
        let e = dir + 2 + 12 * k;
        if num(d, e, 2, little)? == wanted {
            let size = match num(d, e + 2, 2, little)? { 1 | 7 => 1, 3 => 2, 4 | 13 => 4, _ => return None };
            let count = num(d, e + 4, 4, little)?;
            if count > 100_000 { return None }
            let at = if count * size <= 4 { e + 8 } else { num(d, e + 8, 4, little)? };
            return (0..count).map(|k| num(d, at + k * size, size, little)).collect();
        }
    }
    None
}

pub(crate) fn directories(d: &[u8], little: bool) -> Vec<usize> {
    let (mut list, mut out): (Vec<usize>, Vec<usize>) = (num(d, 4, 4, little).into_iter().collect(), Vec::new());
    while let Some(a) = list.pop() {
        if a == 0 || out.contains(&a) || out.len() > 40 { continue }
        let Some(n) = num(d, a, 2, little) else { continue };
        out.push(a);
        list.extend(tag(d, a, 330, little).into_iter().flatten().take(20));
        list.extend(num(d, a + 2 + 12 * n, 4, little));
    }
    out
}

const NIKON: [[u8; 32]; 6] = [
    [0, 1, 5, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 5, 4, 3, 6, 2, 7, 1, 0, 8, 9, 11, 10, 12, 0, 0, 0],
    [0, 1, 5, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 0x39, 0x5a, 0x38, 0x27, 0x16, 5, 4, 3, 2, 1, 0, 11, 12, 12, 0, 0],
    [0, 1, 4, 2, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 4, 6, 3, 7, 2, 8, 1, 9, 0, 10, 11, 12, 0, 0, 0],
    [0, 1, 4, 3, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 5, 6, 4, 7, 8, 3, 9, 2, 1, 0, 10, 11, 12, 13, 14, 0],
    [0, 1, 5, 1, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 8, 0x5c, 0x4b, 0x3a, 0x29, 7, 6, 5, 4, 3, 2, 1, 0, 13, 14, 0],
    [0, 1, 4, 2, 2, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 7, 6, 8, 5, 9, 4, 10, 3, 11, 12, 2, 0, 1, 13, 14, 0],
];

pub(crate) fn nikon_tree(k: usize) -> ([u8; 17], Vec<u8>) {
    let t = &NIKON[k];
    let mut n = [0u8; 17];
    n[1..].copy_from_slice(&t[..16]);
    let all: usize = n.iter().map(|&x| x as usize).sum();
    (n, t[16..16 + all].to_vec())
}

/// The name of the camera, from the first bytes of a photo; empty if it doesn't say.
pub fn name(d: &[u8]) -> String {
    let clean = |b: &[u8]| String::from_utf8_lossy(b).chars().take_while(|c| *c != '\0').filter(|c| !c.is_control()).collect::<String>().trim().to_string();
    if d.starts_with(b"FUJIFILMCCD-RAW ") { return clean(d.get(28..60).unwrap_or(&[])) }
    let d = if d.starts_with(&[0xFF, 0xD8]) { match d.windows(6).position(|w| w == b"Exif\0\0") { Some(k) => &d[k + 6..], None => return String::new() } } else { d };
    let little = d.starts_with(b"II");
    if !little && !d.starts_with(b"MM") { return String::new() }
    let text = |wanted| {
        let dir = num(d, 4, 4, little)?;
        (0..num(d, dir, 2, little)?.min(500)).find_map(|k| {
            let e = dir + 2 + 12 * k;
            if num(d, e, 2, little)? != wanted || num(d, e + 2, 2, little)? != 2 { return None }
            let n = num(d, e + 4, 4, little)?.min(100);
            d.get(if n <= 4 { e + 8 } else { num(d, e + 8, 4, little)? }..).map(|b| clean(&b[..n.min(b.len())]))
        })
    };
    let (maker, model) = (text(271).unwrap_or_default(), text(272).unwrap_or_default());
    let first = maker.split(' ').next().unwrap_or("").to_lowercase();
    if model.is_empty() || model.to_lowercase().starts_with(&first) { model } else { format!("{} {model}", maker.split(' ').next().unwrap()) }
}

/// How the camera was held (1 to 8), or 0 if the photo doesn't say it in the usual place.
pub fn turn(d: &[u8]) -> usize {
    let little = d.starts_with(b"II");
    if !little && !d.starts_with(b"MM") { return 0 }
    num(d, 4, 4, little).and_then(|a| tag(d, a, 274, little)).and_then(|v| v.first().copied()).filter(|t| (1..=8).contains(t)).unwrap_or(0)
}

/// Where Nikon keeps the first values of its prediction.
fn nikon_start(d: &[u8], dirs: &[usize], little: bool) -> Option<[usize; 4]> {
    let exif = dirs.iter().find_map(|&a| tag(d, a, 34665, little))?[0];
    for k in 0..num(d, exif, 2, little)? {
        let e = exif + 2 + 12 * k;
        if num(d, e, 2, little)? != 37500 { continue }
        let m = num(d, e + 8, 4, little)? + 10;
        let l = num(d, m, 2, true)? == 0x4949;
        let dir = m + num(d, m + 4, 4, l)?;
        for k in 0..num(d, dir, 2, l)? {
            let e = dir + 2 + 12 * k;
            if num(d, e, 2, l)? == 0x96 {
                let at = m + num(d, e + 8, 4, l)? + 2;
                let mut v = [0; 4];
                for k in 0..4 { v[k] = num(d, at + 2 * k, 2, l)? }
                return Some(v);
            }
        }
    }
    None
}

/// The colours of a Fujifilm X-Trans sensor, for the window: 6 x 6 of them.
pub fn xtrans(d: &[u8], gone: usize) -> Option<[u8; 36]> {
    if !d.starts_with(b"FUJIFILMCCD-RAW ") { return None }
    let mut at = num(d, 92, 4, false)?.checked_sub(gone)?;
    let count = num(d, at, 4, false)?.min(500);
    at += 4;
    for _ in 0..count {
        let (tag, n) = (num(d, at, 2, false)?, num(d, at + 2, 2, false)?);
        if tag == 0x131 && n == 36 { let c = d.get(at + 4..at + 40)?; return Some(std::array::from_fn(|k| c[35 - k] & 3)) }
        at += 4 + n;
    }
    None
}

pub fn find(d: &[u8]) -> Vec<Plan> {
    let mut out = Vec::new();
    if d.starts_with(b"FUJIFILMCCD-RAW ") {
        let mut look = || {
            let (at, len) = (num(d, 100, 4, false)?, num(d, 104, 4, false)?);
            let little = num(d, at, 2, true)? == 0x4949;
            let dir = at + num(d, at + 4, 4, little)?;
            let sub = tag(d, dir, 0xF000, little)?[0] + at;
            let get = |t| tag(d, sub, t, little).map(|v| v[0]);
            let (width, height, start) = (get(0xF001)?, get(0xF002)?, at + get(0xF007)?);
            let bytes = (at + len).checked_sub(start)?;
            if let Some(p) = fuji::find(d, start, bytes, width, height) { out.push(p) }
            (bytes == width * height * 2 && start + bytes <= d.len()).then_some((width, height, start))
        };
        if let Some((width, height, start)) = look() {
            for period in [6, 2] { out.push(Plan { how: How::Plain, width, height, period, a: [0; 8], areas: vec![(start, width * height * 2)] }) }
        }
        return out;
    }
    if d.get(4..11) == Some(b"ftypcrx") { crx::find(d, &mut out); return out }
    let little = match d.get(..4) { Some(b"II*\0") | Some(b"IIRO") | Some(b"IIRS") | Some(b"IIU\0") => true, Some(b"MM\0*") => false, _ => return out };
    let dirs = directories(d, little);
    more::find(d, little, &dirs, &mut out);
    for &a in &dirs {
        let get = |t| tag(d, a, t, little);
        let one = |t| get(t).and_then(|v| v.first().copied());
        let Some(kind) = one(259) else { continue };
        let cr2 = kind == 6 && get(50752).is_some_and(|v| v.len() == 3) && d.get(8..10) == Some(b"CR");
        if !cr2 && one(262) != Some(32803) { continue }
        let tiles = get(324).is_some();
        let (Some(at), Some(len)) = (if tiles { get(324) } else { get(273) }, if tiles { get(325) } else { get(279) }) else { continue };
        if at.len() != len.len() || at.is_empty() { continue }
        let areas: Vec<_> = at.into_iter().zip(len).collect();
        let mut sorted = areas.clone();
        sorted.sort();
        if sorted.windows(2).any(|w| w[0].0 + w[0].1 > w[1].0) || areas.iter().any(|a| a.1 == 0 || a.0.checked_add(a.1).is_none_or(|e| e > d.len())) { continue }
        let (width, height, bits) = (one(256).unwrap_or(0), one(257).unwrap_or(0), one(258).unwrap_or(16));
        let mut add = |how, width: usize, height: usize, a, areas: &Vec<_>| if width >= 16 && width % 2 == 0 && height >= 16 && width < 65536 && height < 65536 { out.push(Plan { how, width, height, period: 2, a, areas: areas.clone() }) };
        if cr2 {
            let Some((w, h, c)) = ljpeg_size(&d[areas[0].0..]) else { continue };
            let s = get(50752).unwrap();
            let (n, first, last) = if s[0] == 0 { (0, w * c, w * c) } else { (s[0], s[1], s[2]) };
            if n * first + last != w * c || areas.len() != 1 || c > 2 && s[0] > 0 && first % 2 > 0 { continue }
            add(How::Ljpeg, w * c, h, [w * c, h, 0, n, first, last, 0, 0], &areas);
        } else if kind == 7 {
            let (tw, th) = if tiles { (one(322).unwrap_or(0), one(323).unwrap_or(0)) } else { (width, one(278).unwrap_or(height).min(height)) };
            if tw == 0 || th == 0 || width.div_ceil(tw) * height.div_ceil(th) != areas.len() { continue }
            let Some((w, h, c)) = ljpeg_size(&d[areas[0].0..]) else { continue };
            if w * h * c != tw * th { continue }
            let square = (c == 4 && w * 2 == tw && h * 2 == th) as usize;
            add(How::Ljpeg, width.div_ceil(tw) * tw, height.div_ceil(th) * th, [tw, th, square, 0, 0, 0, 0, 0], &areas);
        } else if kind == 32767 && areas.len() == 1 && areas[0].1 == width * height && width % 32 == 0 {
            add(How::Sony, width, height, [0; 8], &areas);
        } else if areas.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0) && (kind == 1 || kind == 34713) {
            let all: usize = areas.iter().map(|a| a.1).sum();
            let areas = vec![(areas[0].0, all)];
            if height == 0 || width == 0 { continue }
            let (all, areas) = if all % height < 64 { (all - all % height, vec![(areas[0].0, all - all % height)]) } else { (all, areas) };
            // Two bytes for every pixel, also if the camera says that only 12 or 14 of the 16 bits are used (Sony A7 III).
            let whole = (9..=16).contains(&bits) && all == width * height * 2;
            if all % height == 0 && (whole || all / height * 8 >= width * bits && all / height * 8 < width * bits + 1024) {
                let row = all / height;
                if whole { add(How::Plain, width, height, [!little as usize, 0, 0, 0, 0, 0, 0, 0], &areas) }
                if !whole && (9..16).contains(&bits) {
                    let best = (0..4).min_by_key(|&order| {
                        let mut sum = 0u64;
                        for y in [height / 4, height / 2, height * 3 / 4] {
                            let r = areas[0].0 + y * row;
                            let mut px = vec![0u16; width];
                            unpack_row(&d[r..r + row], bits, order, &mut px);
                            sum += px.windows(3).map(|w| w[0].abs_diff(w[2]) as u64).sum::<u64>();
                        }
                        sum
                    }).unwrap();
                    add(How::Packed, width, height, [bits, best, row, 0, 0, 0, 0, 0], &areas);
                }
            } else if kind == 34713 {
                if let Some(v) = nikon_start(d, &dirs, little) {
                    for tree in if bits == 14 { [5, 3] } else { [2, 0] } { add(How::Nikon, width, height, [tree, v[0], v[1], v[2], v[3], 0, 0, 0], &areas) }
                }
            }
        }
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.areas.iter().map(|a| a.1).sum::<usize>()));
    out
}

// ---- pixels packed without gaps

/// Orders: 0 from the highest bit, 1 from the lowest bit, 2 and 3 like 0 in little-endian words of 32 or 16 bits.
fn unpack_row(d: &[u8], bits: usize, order: usize, px: &mut [u16]) {
    let flip = [0, 0, 3, 1][order];
    let (mut v, mut n, mut at) = (0u64, 0, 0);
    let mask = (1u64 << bits) - 1;
    for p in px {
        while n < bits {
            let b = d.get(at ^ flip).copied().unwrap_or(0) as u64;
            at += 1;
            v = if order == 1 { v | b << n } else { v << 8 | b };
            n += 8;
        }
        n -= bits;
        *p = if order == 1 { let p = v & mask; v >>= bits; p } else { v >> n & mask } as u16;
    }
}

/// Numbers as they are in a file, if that is how the memory has them.
pub fn plain(px: &[u16]) -> Option<&[u8]> {
    // SAFETY: a number is two bytes.
    if cfg!(target_endian = "little") { Some(unsafe { std::slice::from_raw_parts(px.as_ptr().cast(), px.len() * 2) }) } else { None }
}

fn pack_row(px: &[u16], bits: usize, order: usize, d: &mut [u8]) {
    let flip = [0, 0, 3, 1][order];
    let (mut v, mut n, mut at) = (0u64, 0, 0);
    let mut put = |b: u8| { if let Some(d) = d.get_mut(at ^ flip) { *d = b } at += 1 };
    for &p in px {
        if order == 1 { v |= (p as u64) << n } else { v = v << bits | p as u64 }
        n += bits;
        while n >= 8 {
            n -= 8;
            if order == 1 { put(v as u8); v >>= 8 } else { put((v >> n) as u8) }
        }
    }
    if n > 0 { put(if order == 1 { v as u8 } else { (v << (8 - n)) as u8 }) }
}

// ---- lossless JPEG

struct Frame { w: usize, h: usize, c: usize, bits: u32, predictor: u8, tables: Vec<([u8; 17], Vec<u8>)>, scan: usize }

fn frame(d: &[u8]) -> Option<Frame> {
    let two = |at| num(d, at, 2, false);
    if two(0)? != 0xFFD8 { return None }
    let (mut at, mut t, mut size) = (2, vec![None; 4], None);
    loop {
        let kind = two(at)?;
        let n = two(at + 2)?;
        let s = d.get(at + 4..at + 2 + n)?;
        at += 2 + n;
        match kind {
            0xFFC4 => {
                let mut s = s;
                while s.len() >= 17 {
                    let mut c = [0u8; 17];
                    c[1..].copy_from_slice(&s[1..17]);
                    let n: usize = c.iter().map(|&x| x as usize).sum();
                    *t.get_mut(s[0] as usize)? = Some((c, s.get(17..17 + n)?.to_vec()));
                    s = &s[17 + n..];
                }
            }
            0xFFC3 => {
                let c = *s.get(5)? as usize;
                if !(1..=4).contains(&c) || s.len() != 6 + 3 * c || (0..c).any(|k| s[7 + 3 * k] != 0x11) { return None }
                size = Some((num(s, 3, 2, false)?, num(s, 1, 2, false)?, c, s[0] as u32));
            }
            0xFFDA => {
                let (w, h, c, bits) = size?;
                if s.len() != 4 + 2 * c || s[0] as usize != c || s[2 + 2 * c] != 0 || s[3 + 2 * c] != 0 || !(1..=7).contains(&s[1 + 2 * c]) || !(2..=16).contains(&bits) { return None }
                let tables = (0..c).map(|k| t.get((s[2 + 2 * k] >> 4) as usize)?.clone()).collect::<Option<Vec<_>>>()?;
                return Some(Frame { w, h, c, bits, predictor: s[1 + 2 * c], tables, scan: at });
            }
            0xFFDD => return None,
            0xFFE0..=0xFFEF | 0xFFFE | 0xFFDB => {}
            _ => return None,
        }
    }
}

fn ljpeg_size(d: &[u8]) -> Option<(usize, usize, usize)> { frame(d).map(|f| (f.w, f.h, f.c)) }

#[inline(always)]
fn guess(f: &Frame, v: &[u16], i: usize, x: usize, y: usize) -> i32 {
    let row = f.w * f.c;
    let at = |k: usize| v[k] as i32;
    if y == 0 { return if x == 0 { 1 << (f.bits - 1) } else { at(i - f.c) } }
    if x == 0 { return at(i - row) }
    let (a, b, c) = (at(i - f.c), at(i - row), at(i - row - f.c));
    match f.predictor { 1 => a, 2 => b, 3 => c, 4 => a + b - c, 5 => a + ((b - c) >> 1), 6 => b + ((a - c) >> 1), _ => (a + b) >> 1 }
}

/// The numbers of a tile in the order of the file, and the place after the last code.
fn read_tile(d: &[u8], f: &Frame) -> Option<(Vec<u16>, usize)> {
    let quick: Vec<Vec<u16>> = f.tables.iter().map(quick_table).collect::<Result<_, _>>().ok()?;
    let mut v = vec![0u16; f.w * f.h * f.c];
    let mut b = Bits { d, at: f.scan, bits: 0, n: 0 };
    let mut i = 0;
    for y in 0..f.h {
        for x in 0..f.w {
            for q in &quick {
                let s = b.symbol(q).ok()? as u32;
                let diff = match s { 0 => 0, 1..=15 => { if b.n < s { b.fill() } b.number(s).ok()? } 16 => 32768, _ => return None };
                v[i] = (guess(f, &v, i, x, y) + diff) as u16;
                i += 1;
            }
        }
    }
    b.end(&mut Some(true)).ok()?;
    Some((v, b.at))
}

struct Out { v: Vec<u8>, bits: u64, n: u32, stuff: bool }

impl Out {
    #[inline(always)]
    fn put(&mut self, v: u32, size: u32) {
        self.bits = self.bits << size | v as u64;
        self.n += size;
        while self.n >= 8 {
            self.n -= 8;
            let b = (self.bits >> self.n) as u8;
            self.v.push(b);
            if self.stuff && b == 0xFF { self.v.push(0) }
        }
    }
    /// A difference: its length with a Huffman code, then its bits.
    #[inline(always)]
    fn number(&mut self, codes: &[(u32, u32); 256], diff: i32) {
        let s = 32 - diff.unsigned_abs().leading_zeros();
        let c = codes[s as usize];
        self.put(c.0, c.1);
        if s < 16 && s > 0 { self.put((if diff < 0 { diff - 1 } else { diff }) as u32 & ((1 << s) - 1), s) }
    }
}

fn write_tile(f: &Frame, v: &[u16]) -> Vec<u8> {
    let codes: Vec<_> = f.tables.iter().map(codes).collect();
    let mut o = Out { v: Vec::with_capacity(v.len() * 2), bits: 0, n: 0, stuff: true };
    let mut i = 0;
    for y in 0..f.h {
        for x in 0..f.w {
            for c in &codes {
                let d = (v[i] as i32 - guess(f, v, i, x, y)) as i16 as i32;
                o.number(c, d); // -32768 has 16 bits and no more follow
                i += 1;
            }
        }
    }
    let k = (8 - o.n % 8) % 8;
    o.put((1 << k) - 1, k);
    o.v
}

/// The place in the picture of number i of tile k.
#[inline(always)]
fn place(p: &Plan, k: usize, i: usize) -> usize {
    let [tw, th, square, slices, first, last, ..] = p.a;
    if slices > 0 {
        let part = first * th;
        let s = (i / part).min(slices);
        let (r, w) = (i - s * part, if s < slices { first } else { last });
        return r / w * p.width + s * first + r % w;
    }
    let across = p.width / tw;
    let (x, y) = if square == 1 {
        let (m, q) = (i / 4, i % 4);
        (m % (tw / 2) * 2 + q % 2, m / (tw / 2) * 2 + q / 2)
    } else { (i % tw, i / tw) };
    (k / across * th + y) * p.width + k % across * tw + x
}

// ----

/// The Huffman tree, and the values before the first two rows.
fn tree(p: &Plan) -> (([u8; 17], Vec<u8>), [i32; 4]) {
    if p.how == How::Pentax { return (more::pentax_tree(p.a), [0; 4]) }
    (nikon_tree(p.a[0]), [p.a[1] as i32, p.a[2] as i32, p.a[3] as i32, p.a[4] as i32])
}

/// The pixels, and the few bytes that they don't explain.
pub fn read(d: &[u8], p: &Plan) -> Option<(Vec<u16>, Vec<u8>)> {
    let mut px = vec![0u16; p.width * p.height];
    let mut left = Vec::new();
    match p.how {
        How::Plain => {
            let b = &d[p.areas[0].0..][..p.areas[0].1];
            let big = p.a[0] == 1;
            parallel(px.chunks_mut(1 << 21).zip(b.chunks(1 << 22)).map(|(p, b)| move || {
                // SAFETY: every two bytes are a number.
                match unsafe { p.align_to_mut::<u8>() } {
                    ([], to, []) if cfg!(target_endian = "little") && to.len() == b.len() => to.copy_from_slice(b),
                    _ => for (p, b) in p.iter_mut().zip(b.chunks_exact(2)) { *p = u16::from_le_bytes([b[0], b[1]]) }
                }
                if big { p.iter_mut().for_each(|p| *p = p.swap_bytes()) }
            }).collect());
        }
        How::Sony => return None, // see read_sony
        How::Panasonic | How::Steps | How::Olympus => left = more::read(d, p, &mut px)?,
        How::Canon => left = crx::read(d, p, &mut px)?,
        How::Fuji => left = fuji::read(d, p, &mut px)?,
        How::Wavelet => return None, // see crx.rs
        How::Packed => {
            let [bits, order, row, ..] = p.a;
            let b = &d[p.areas[0].0..][..p.areas[0].1];
            let used = p.width * bits / 8 / 4 * 4;
            let rows = p.height.div_ceil(32).max(16);
            let rest = parallel(px.chunks_mut(rows * p.width).zip(b.chunks(rows * row)).map(|(px, b)| move || {
                let (mut again, mut rest) = (vec![0u8; row], Vec::new());
                for (px, b) in px.chunks_mut(p.width).zip(b.chunks(row)) {
                    unpack_row(b, bits, order, px);
                    again.fill(0);
                    pack_row(px, bits, order, &mut again);
                    rest.extend(b[used..].iter().zip(&again[used..]).map(|(a, b)| a ^ b)); // only where there are no pixels
                }
                rest
            }).collect()).concat();
            if rest.iter().any(|&x| x != 0) { left = rest }
        }
        How::Ljpeg => {
            let tiles = parallel(p.areas.iter().map(|&(at, len)| move || {
                let d = &d[at..at + len];
                let f = frame(d)?;
                if f.w * f.h * f.c != p.a[0] * p.a[1] { return None }
                let (v, end) = read_tile(d, &f)?;
                (write_tile(&f, &v) == d[f.scan..end]).then_some((v, f.scan, end))
            }).collect());
            for (k, t) in tiles.into_iter().enumerate() {
                let (v, scan, end) = t?;
                let d = &d[p.areas[k].0..][..p.areas[k].1];
                for n in [scan, d.len() - end] { left.extend_from_slice(&(n as u32).to_le_bytes()) }
                left.extend_from_slice(&d[..scan]);
                left.extend_from_slice(&d[end..]);
                for (i, &v) in v.iter().enumerate() { px[place(p, k, i)] = v }
            }
        }
        How::Nikon | How::Pentax => {
            let d = &d[p.areas[0].0..][..p.areas[0].1];
            let (t, mut up) = tree(p);
            let quick = quick_table(&t).ok()?;
            let (mut bits, mut n, mut at) = (0u64, 0u32, 0);
            for y in 0..p.height {
                let mut last = [0i32; 2];
                for x in 0..p.width {
                    while n <= 48 { bits = bits << 8 | d.get(at).copied().unwrap_or(0) as u64; at += 1; n += 8 }
                    let e = quick[(bits >> (n - 16)) as usize & 0xFFFF];
                    if e == 0 { return None }
                    n -= (e & 31) as u32;
                    let s = (e >> 5) as u32;
                    let mut diff = 0;
                    if s > 0 {
                        n -= s;
                        diff = (bits >> n) as i32 & ((1 << s) - 1);
                        if diff >> (s - 1) == 0 { diff -= (1 << s) - 1 }
                    }
                    let u = (y & 1) * 2 + x;
                    if x < 2 { up[u] += diff; last[x] = up[u] } else { last[x & 1] += diff }
                    px[y * p.width + x] = u16::try_from(last[x & 1]).ok()?;
                }
            }
            let used = (at * 8).checked_sub(n as usize)? / 8; // whole bytes
            left.extend_from_slice(d.get(used..)?);
        }
    }
    Some((px, left))
}

/// The bytes of all areas, one after the other.
pub fn write(p: &Plan, px: &[u16], left: &[u8]) -> Option<Vec<u8>> {
    let size: usize = p.areas.iter().map(|a| a.1).sum();
    write_out(p, px, left).ok().filter(|out| out.len() == size)
}

fn write_out(p: &Plan, px: &[u16], left: &[u8]) -> Result<Vec<u8>, usize> {
    let make = || {
    let size = p.areas.iter().map(|a| a.1).sum();
    let mut out = Vec::with_capacity(size);
    match p.how {
        How::Plain => {
            let big = p.a[0] == 1;
            if let (false, Some(b)) = (big, plain(px)) { return Some(b.to_vec()) }
            out = vec![0u8; px.len() * 2];
            parallel(out.chunks_mut(1 << 22).zip(px.chunks(1 << 21)).map(|(o, p)| move || for (o, &v) in o.chunks_exact_mut(2).zip(p) { o.copy_from_slice(&if big { v.swap_bytes() } else { v }.to_le_bytes()) }).collect());
        }
        How::Sony => return None,
        How::Panasonic | How::Steps | How::Olympus => out = more::write(p, px, left)?,
        How::Canon => out = crx::write(p, px, left)?,
        How::Fuji => out = fuji::write(p, px, left)?,
        How::Wavelet => return None,
        How::Packed => {
            let [bits, order, row, ..] = p.a;
            out.resize(size, 0);
            let rows = p.height.div_ceil(32).max(16);
            parallel(px.chunks(rows * p.width).zip(out.chunks_mut(rows * row)).map(|(px, b)| move || for (px, b) in px.chunks(p.width).zip(b.chunks_mut(row)) { pack_row(px, bits, order, b) }).collect());
            let used = p.width * bits / 8 / 4 * 4;
            if !left.is_empty() {
                for (o, l) in out.chunks_mut(row).zip(left.chunks(row - used)) { o[used..].iter_mut().zip(l).for_each(|(o, l)| *o ^= l) }
            }
        }
        How::Ljpeg => {
            let mut at = 0;
            let mut parts = Vec::new();
            for _ in &p.areas {
                let (a, b) = (num(left, at, 4, true)?, num(left, at + 4, 4, true)?);
                parts.push((left.get(at + 8..at + 8 + a)?, left.get(at + 8 + a..at + 8 + a + b)?));
                at += 8 + a + b;
            }
            let tiles = parallel(parts.into_iter().enumerate().map(|(k, (head, tail))| move || {
                let f = frame(head)?;
                if f.w * f.h * f.c != p.a[0] * p.a[1] { return None }
                let v: Vec<u16> = (0..f.w * f.h * f.c).map(|i| px[place(p, k, i)]).collect();
                Some([head, &write_tile(&f, &v), tail].concat())
            }).collect());
            for t in tiles { out.extend_from_slice(&t?) }
        }
        How::Nikon | How::Pentax => {
            let (t, mut up) = tree(p);
            let codes = codes(&t);
            let mut o = Out { v: out, bits: 0, n: 0, stuff: false };
            for y in 0..p.height {
                let mut last = [0i32; 2];
                for x in 0..p.width {
                    let v = px[y * p.width + x] as i32;
                    let u = (y & 1) * 2 + x;
                    let before = if x < 2 { up[u] } else { last[x & 1] };
                    if x < 2 { up[u] = v }
                    last[x & 1] = v;
                    o.number(&codes, v - before);
                }
            }
            out = o.v;
            out.extend_from_slice(left);
        }
    }
    Some(out)
    };
    make().ok_or(0)
}

/// Sony's lossy numbers: 16 bytes for 16 pixels of one colour. Returns them, and the largest and smallest of every 16.
pub fn read_sony(d: &[u8], p: &Plan) -> Option<(Vec<u16>, Vec<[u16; 2]>)> {
    let d = &d[p.areas[0].0..][..p.areas[0].1];
    let mut px = vec![0u16; p.width * p.height];
    let mut heads = vec![[0; 2]; px.len() / 16];
    for (k, (b, h)) in d.chunks_exact(16).zip(&mut heads).enumerate() {
        let mut v = u128::from_le_bytes(b.try_into().ok()?);
        let mut take = |n: u32| { let x = (v & ((1 << n) - 1)) as u16; v >>= n; x };
        *h = [take(11), take(11)];
        let (most, least) = (take(4) as usize, take(4) as usize);
        if h[0] < h[1] || most == least { return None }
        let at = k / 2 * 32 + (k & 1);
        for i in 0..16 { px[at + 2 * i] = if i == most { LARGEST } else if i == least { SMALLEST } else { take(7) } }
    }
    Some((px, heads))
}

pub fn write_sony(px: &[u16], heads: &[[u16; 2]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len());
    for (k, h) in heads.iter().enumerate() {
        let (mut v, mut n) = (0u128, 0);
        let mut put = |x: u16, bits: u32| { v |= (x as u128) << n; n += bits };
        let at = k / 2 * 32 + (k & 1);
        let find = |x: u16| (0..16).find(|i| px[at + 2 * i] == x).unwrap_or(0) as u16;
        put(h[0], 11);
        put(h[1], 11);
        put(find(LARGEST), 4);
        put(find(SMALLEST), 4);
        for i in 0..16 { if px[at + 2 * i] < 128 { put(px[at + 2 * i], 7) } }
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// For tests: the bytes, or their size if the plan has another one.
#[cfg(test)]
pub fn write_any(p: &Plan, px: &[u16], left: &[u8]) -> Result<Vec<u8>, usize> { write_out(p, px, left).and_then(|d| if d.len() == p.areas[0].1 { Ok(d) } else { Err(d.len()) }) }
