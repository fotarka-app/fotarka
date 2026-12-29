//! More makers' ways to store pixels (v1.6): Panasonic, Pentax, Olympus. As in camera.rs, everything that is read here can be
//! written again in exactly the same way; what the pixels don't explain is kept as it is.
//! The descriptions of these formats come from rawspeed and LibRaw (both LGPL 2.1).
use crate::{camera::{num, tag, How, Plan}, fast::Steps, pool::parallel};

const BLOCK: usize = 0x4000;

/// Panasonic turns every 16384 bytes by 8184 bytes.
const TURN: usize = 0x1FF8;

pub fn find(d: &[u8], little: bool, dirs: &[usize], out: &mut Vec<Plan>) {
    if d.starts_with(b"IIU\0") {
        if let Some(p) = num(d, 4, 4, true).and_then(|a| panasonic(d, a)) { out.push(p) }
        return;
    }
    for &a in dirs {
        let one = |t| tag(d, a, t, little).and_then(|v| v.first().copied());
        let (Some(at), Some(size), Some(width), Some(height)) = (one(273), one(279), one(256), one(257)) else { continue };
        if width < 64 || height < 64 || width % 2 > 0 || width > 20000 || height > 20000 || size == 0 || at.checked_add(size).is_none_or(|e| e > d.len()) { continue }
        let mut add = |how, a| out.push(Plan { how, width, height, period: 2, a, areas: vec![(at, size)] });
        if one(259) == Some(65535) {
            if let Some(t) = pentax_find(d, little, dirs) { add(How::Pentax, t) }
        } else if d[2] == b'R' && size < width * height * 3 / 2 && height % 2 == 0 && size > 7 { add(How::Olympus, [0; 8]) }
    }
}

// ---- Panasonic

fn panasonic(d: &[u8], dir: usize) -> Option<Plan> {
    let one = |t| tag(d, dir, t, true).and_then(|v| v.first().copied());
    let (width, height) = (one(2)?, one(3)?);
    if !(64..20000).contains(&width) || !(64..20000).contains(&height) || height % 2 > 0 { return None }
    let plan = |how, a, at: usize, size: usize| (at.checked_add(size)? <= d.len()).then_some(Plan { how, width, height, period: 2, a, areas: vec![(at, size)] });
    let bits = one(10).unwrap_or(12);
    let whole = |per: usize| if width % per == 0 { Some(width / per * height * 16) } else { None };
    let Some(at) = one(0x118) else {
        let at = one(273)?;
        if d.len().checked_sub(at)? >= width * height * 3 / 2 { return None }
        return plan(How::Steps, [4, 12, 0, 0, 0, 0, 0, 0], at, whole(14)?);
    };
    let blocks = |n: usize| n.div_ceil(BLOCK) * BLOCK;
    match one(45)? {
        4 => plan(How::Steps, [4, 12, TURN, 0, 0, 0, 0, 0], at, blocks(whole(14)?)),
        5 if bits == 12 || bits == 14 => plan(How::Panasonic, [bits, TURN, 0, 0, 0, 0, 0, 0], at, blocks(whole(128 / bits)?)),
        6 if bits == 12 || bits == 14 => plan(How::Steps, [6, bits, 0, 0, 0, 0, 0, 0], at, whole(if bits == 14 { 11 } else { 14 })?),
        7 if bits == 14 => plan(How::Panasonic, [14, 0, 0, 0, 0, 0, 0, 0], at, whole(9)?),
        _ => None,
    }
}

/// The numbers of a packet of 16 bytes, from its highest bit; the bits after them.
fn open_steps(b: u128, version: usize, bits: usize, px: &mut [u16]) {
    let mut n = 128;
    let mut take = |k: u32| { n -= k; (b >> n) as u16 & ((1 << k) - 1) };
    let mut begun = [false; 2];
    let mut size = 0;
    for p in 0..px.len() {
        if p % 3 == 2 { size = take(2) }
        let c = p & 1;
        px[p] = if version == 6 { if p < 2 { take(bits as u32) } else { take(bits as u32 - 4) } }
            else if begun[c] { take(8) }
            else { let v = take(8); begun[c] = v > 0; if v > 0 || p > 11 { v << 4 | take(4) } else { 0 } };
        if p % 3 == 2 { px[p] |= size << 14 }
    }
}
fn close_steps(px: &[u16], version: usize, bits: usize) -> u128 {
    let (mut b, mut n) = (0u128, 128u32);
    let mut put = |v: u16, k: u32| { n = n.saturating_sub(k); b |= ((v & ((1 << k) - 1)) as u128) << n };
    let mut begun = [false; 2];
    for (p, &v) in px.iter().enumerate() {
        let mut v = v;
        if p % 3 == 2 { put(v >> 14, 2); v &= 0x3FFF }
        let c = p & 1;
        if version == 6 { if p < 2 { put(v, bits as u32) } else { put(v, bits as u32 - 4) } }
        else if begun[c] { put(v, 8) }
        else { begun[c] = v > 15; put(v >> 4, 8); if v > 15 || p > 11 { put(v & 15, 4) } }
    }
    b
}

fn group(p: &Plan) -> usize { if p.how == How::Steps { if p.a[1] == 14 { 11 } else { 14 } } else { 128 / p.a[0] } }

fn open_plain(b: u128, bits: usize, px: &mut [u16]) { for (k, v) in px.iter_mut().enumerate() { *v = (b >> (k * bits)) as u16 & ((1u32 << bits) - 1) as u16 } }
fn close_plain(px: &[u16], bits: usize) -> u128 { px.iter().enumerate().fold(0, |b, (k, &v)| b | (v as u128) << (k * bits)) }

/// How the numbers of this photo turn into pixels.
pub fn steps(p: &Plan) -> Steps { Steps::new(p.a[0], p.a[1]) }

fn read_packets(d: &[u8], p: &Plan, px: &mut [u16]) -> Vec<u8> {
    let steps = p.how == How::Steps;
    let turn = if steps { p.a[2] } else { p.a[1] };
    let n = group(p);
    // Every block has whole packets. Packets that would not come back exactly are kept: their number and 16 bytes.
    let per = BLOCK / 16 * n;
    let used = px.len() / n * 16;
    let parts = parallel(px.chunks_mut(per).zip(d.chunks(BLOCK)).enumerate().map(|(k, (px, b))| move || {
        let mut b = b.to_vec();
        if turn > 0 { b.rotate_left(turn) }
        let mut odd = Vec::new();
        for (i, (px, b)) in px.chunks_mut(n).zip(b.chunks(16)).enumerate() {
            let v = u128::from_le_bytes(b.try_into().unwrap());
            let again = if steps { open_steps(v, p.a[0], p.a[1], px); close_steps(px, p.a[0], p.a[1]) } else { open_plain(v, p.a[0], px); close_plain(px, p.a[0]) };
            if again != v { odd.extend_from_slice(&((k * BLOCK / 16 + i) as u32).to_le_bytes()); odd.extend_from_slice(b) }
        }
        (odd, b)
    }).collect());
    let mut left = Vec::new();
    // What comes after the last pixel in the last block.
    if let Some((_, b)) = parts.last() { left.extend_from_slice(&b[used - (parts.len() - 1) * BLOCK..]) }
    for (odd, _) in parts { left.extend_from_slice(&odd) }
    left
}

fn write_packets(p: &Plan, px: &[u16], left: &[u8]) -> Option<Vec<u8>> {
    let steps = p.how == How::Steps;
    let turn = if steps { p.a[2] } else { p.a[1] };
    let n = group(p);
    let size = p.areas.first()?.1;
    let used = px.len() / n * 16;
    if px.len() % n > 0 || used > size || size - used > BLOCK { return None }
    let mut out = vec![0u8; size];
    let (rest, odd) = left.split_at_checked(size - used)?;
    out[used..].copy_from_slice(rest);
    parallel(out[..used].chunks_mut(BLOCK).zip(px.chunks(BLOCK / 16 * n)).map(|(o, px)| move || {
        for (o, px) in o.chunks_mut(16).zip(px.chunks(n)) { o.copy_from_slice(&(if steps { close_steps(px, p.a[0], p.a[1]) } else { close_plain(px, p.a[0]) }).to_le_bytes()) }
    }).collect());
    for o in odd.chunks(20) {
        let at = num(o, 0, 4, true)? * 16;
        out.get_mut(at..at + 16)?.copy_from_slice(o.get(4..)?);
    }
    if turn > 0 { for b in out.chunks_mut(BLOCK) { if b.len() < BLOCK { return None } b.rotate_right(turn) } }
    Some(out)
}

// ---- Pentax: like Nikon, but the photo has its own Huffman tree

fn pentax_find(d: &[u8], little: bool, dirs: &[usize]) -> Option<[usize; 8]> {
    let pack = |t: &([u8; 17], Vec<u8>)| {
        let mut a = [0; 8];
        for n in 1..16 { a[n / 8] |= (t.0[n] as usize) << (4 * (n % 8)) }
        for (k, &v) in t.1.iter().enumerate() { a[2 + k / 8] |= (v as usize) << (4 * (k % 8)) }
        a
    };
    let look = || {
        let exif = dirs.iter().find_map(|&a| tag(d, a, 34665, little))?[0];
        let find = |dir: usize, wanted: usize, little: bool| (0..num(d, dir, 2, little)?.min(1000)).find_map(|k| { let e = dir + 2 + 12 * k; (num(d, e, 2, little)? == wanted).then(|| num(d, e + 8, 4, little)).flatten() });
        let m = find(exif, 37500, little)?;
        let (start, base) = if d.get(m..m + 4)? == b"AOC\0" { (m + 4, 0) } else if d.get(m..m + 7)? == b"PENTAX " { (m + 8, m) } else { return None };
        let l = d.get(start..start + 2)? == b"II";
        let at = find(start + 2, 0x220, l)? + base;
        let depth = num(d, at, 2, l)? + 12;
        if depth > 15 { return None }
        let mut list = Vec::new();
        for k in 0..depth {
            let n = num(d, at + 14 + 2 * depth + k, 1, l)?;
            if n == 0 || n > 12 { return None }
            list.push((num(d, at + 14 + 2 * k, 2, l)? & 0xFFF) >> (12 - n) << (12 - n) | n << 16 | k << 24);
        }
        // Codes in rising order.
        let mut t = ([0u8; 17], Vec::new());
        list.sort_by_key(|v| (v & 0xFFFF, v >> 24));
        for v in list { t.0[v >> 16 & 255] += 1; t.1.push((v >> 24) as u8) }
        t.0.iter().all(|&n| n < 16).then_some(t)
    };
    let usual = ([0, 0, 2, 3, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0], vec![3, 4, 2, 5, 1, 6, 0, 7, 8, 9, 10, 11, 12]);
    Some(pack(&look().unwrap_or(usual)))
}

pub fn pentax_tree(a: [usize; 8]) -> ([u8; 17], Vec<u8>) {
    let mut n = [0u8; 17];
    for k in 1..16 { n[k] = (a[k / 8] >> (4 * (k % 8)) & 15) as u8 }
    let all: usize = n.iter().map(|&x| x as usize).sum();
    (n, (0..all.min(16)).map(|k| (a[2 + k / 8] >> (4 * (k % 8)) & 15) as u8).chain(std::iter::repeat(0)).take(all).collect())
}

// ---- Olympus: every number's length depends on the numbers before it

struct Carry([i32; 3]);

impl Carry {
    #[inline(always)]
    fn low(&self) -> u32 {
        let less = if self.0[2] < 3 { 2 } else { 0 };
        (16 - (self.0[0] as u16).leading_zeros() as i32 - less).max(2 + less) as u32
    }
    /// The difference that this code means (without its two lowest bits).
    #[inline(always)]
    fn next(&mut self, code: i32, minus: bool) -> i32 {
        self.0[0] = code;
        let diff = (if minus { !code } else { code }) + self.0[1];
        self.0[1] = (diff * 3 + self.0[1]) >> 5;
        self.0[2] = if code > 16 { 0 } else { self.0[2] + 1 };
        diff
    }
}

#[inline(always)]
fn olympus_guess(px: &[u16], w: usize, x: usize, y: usize) -> i32 {
    let i = y * w + x;
    if y < 2 { return if x < 2 { 0 } else { px[i - 2] as i32 } }
    let up = px[i - 2 * w] as i32;
    if x < 2 { return up }
    let (left, both) = (px[i - 2] as i32, px[i - 2 * w - 2] as i32);
    let (a, b) = (left - both, up - both);
    if (a < 0) != (b < 0) && a != 0 && b != 0 {
        if a.abs() > 32 || b.abs() > 32 { left + b } else { (left + up) >> 1 }
    } else if a.abs() > b.abs() { left } else { up }
}

fn read_olympus(d: &[u8], w: usize, px: &mut [u16]) -> Option<Vec<u8>> {
    let (mut bits, mut n, mut at) = (0u64, 0u32, 7usize);
    for y in 0..px.len() / w {
        let mut carry = [Carry([0; 3]), Carry([0; 3])];
        for x in 0..w {
            while n <= 48 { bits = bits << 8 | d.get(at).copied().unwrap_or(0) as u64; at += 1; n += 8 }
            let mut take = |k: u32| { n -= k; (bits >> n) as i32 & ((1 << k) - 1) };
            let c = &mut carry[x & 1];
            let low = c.low();
            let minus = take(1) == 1;
            let two = take(2);
            let zeros = 12 - (32 - (take(12)).leading_zeros());
            let high = if zeros < 12 { n += 11 - zeros; zeros as i32 } else { let k = 15u32.checked_sub(low)?; n -= k + 1; (bits >> (n + 1)) as i32 & ((1 << k) - 1) };
            n -= low;
            let code = high << low | (bits >> n) as i32 & ((1 << low) - 1);
            px[y * w + x] = (olympus_guess(px, w, x, y) + (c.next(code, minus) * 4 | two)) as u16;
        }
    }
    // The first 7 bytes, and all that was not used.
    let used = (at * 8).checked_sub(n as usize)?.div_ceil(8);
    Some([d.get(..7)?, d.get(used..)?].concat())
}

fn write_olympus(p: &Plan, px: &[u16], left: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(p.areas.first()?.1);
    out.extend_from_slice(left.get(..7)?);
    let w = p.width;
    let (mut bits, mut n) = (0u64, 0u32);
    for y in 0..p.height {
        let mut carry = [Carry([0; 3]), Carry([0; 3])];
        for x in 0..w {
            let all = (px[y * w + x] as i32 - olympus_guess(px, w, x, y)) as i16 as i32;
            let c = &mut carry[x & 1];
            let low = c.low();
            let e = (all >> 2) - c.0[1];
            let code = if e < 0 { !e } else { e };
            let high = (code >> low) as u32;
            if high >= 1 << (15u32.checked_sub(low)?) && high >= 12 { return None }
            c.next(code, e < 0);
            let mut put = |v: u32, k: u32| { bits = bits << k | v as u64; n += k; while n >= 8 { n -= 8; out.push((bits >> n) as u8) } };
            put((e < 0) as u32, 1);
            put(all as u32 & 3, 2);
            if high < 12 { put(1, high + 1) } else { put(0, 12); put(high << 1 | 1, 16 - low) }
            put(code as u32 & ((1 << low) - 1), low);
        }
    }
    if n > 0 { out.push((bits << (8 - n)) as u8) }
    out.extend_from_slice(&left[7..]);
    Some(out)
}

pub fn read(d: &[u8], p: &Plan, px: &mut [u16]) -> Option<Vec<u8>> {
    let d = &d[p.areas[0].0..][..p.areas[0].1];
    match p.how { How::Olympus => read_olympus(d, p.width, px), _ => Some(read_packets(d, p, px)) }
}
pub fn write(p: &Plan, px: &[u16], left: &[u8]) -> Option<Vec<u8>> {
    match p.how { How::Olympus => write_olympus(p, px, left), _ => write_packets(p, px, left) }
}
