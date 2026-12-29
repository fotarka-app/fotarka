//! Fujifilm's lossless compression (v1.6): reads the pixels, and writes exactly the same bytes again.
//! The photo is in upright strips of 768 pixels. The description comes from RawSpeed and LibRaw (LGPL 2.1).
use crate::{camera::{num, How, Plan}, pool::parallel};

const STRIP: usize = 768;
/// First row of each colour in the memory, and where the rows of six lines go.
const FIRST: [usize; 3] = [0, 5, 13];
const ORDER: [(usize, usize); 6] = [(2, 7), (8, 15), (3, 9), (10, 16), (4, 11), (12, 17)];
const XTRANS: [[usize; 6]; 6] = [[1, 1, 0, 1, 1, 2], [1, 1, 2, 1, 1, 0], [2, 0, 1, 0, 2, 1], [1, 1, 2, 1, 1, 0], [1, 1, 0, 1, 1, 2], [0, 2, 1, 2, 0, 1]];
const NONE: u32 = u32::MAX;

struct Bits<'a> { d: &'a [u8], at: usize, out: Vec<u8>, bits: u64, n: u32 }

impl Bits<'_> {
    #[inline(always)]
    fn fill(&mut self) { while self.n <= 56 { self.bits |= (self.d.get(self.at).copied().unwrap_or(0) as u64) << (56 - self.n); self.at += 1; self.n += 8 } }
    #[inline(always)]
    fn put(&mut self, v: u32, k: u32) { self.bits = self.bits << k | v as u64; self.n += k; while self.n >= 8 { self.n -= 8; self.out.push((self.bits >> self.n) as u8) } }
}

struct Head { xtrans: bool, bits: u32, width: usize, height: usize, strips: usize }

fn head(d: &[u8]) -> Option<Head> {
    let get = |at, n| num(d, at, n, false);
    let (kind, bits, height, round, width, strip, strips, lines) = (get(3, 1)?, get(4, 1)?, get(5, 2)?, get(7, 2)?, get(9, 2)?, get(11, 2)?, get(13, 1)?, get(14, 2)?);
    let good = get(0, 3)? == 0x495301 && (kind == 0 || kind == 16) && (bits == 14 || bits == 16) && strip == STRIP && height % 6 == 0 && height / 6 == lines && lines > 0
        && width % 24 == 0 && width > 0 && strips > 0 && strips == width.div_ceil(STRIP) && round == strips * STRIP;
    good.then_some(Head { xtrans: kind == 16, bits: bits as u32, width, height, strips })
}
fn heads_end(h: &Head) -> usize { 16 + (4 * h.strips).next_multiple_of(16) }

pub fn find(d: &[u8], start: usize, bytes: usize, width: usize, height: usize) -> Option<Plan> {
    let h = head(d.get(start..start.checked_add(bytes)?)?)?;
    (h.width == width && h.height == height).then_some(Plan { how: How::Fuji, width, height, period: if h.xtrans { 6 } else { 2 }, a: [0; 8], areas: vec![(start, bytes)] })
}

/// For every place in the memory of six lines: which pixel it is.
fn places(xtrans: bool, line: usize) -> Vec<u32> {
    let mut map = vec![NONE; 18 * line];
    for y in 0..6 { for x in 0..STRIP {
        let (c, k) = if xtrans { (XTRANS[y][x % 6], ((x * 2 / 3) & !1 | (x % 3) & 1) + (x % 3 >> 1)) } else { ([[0, 1], [1, 2]][y & 1][x & 1], x >> 1) };
        map[(FIRST[c] + 2 + if c == 1 { y } else { y >> 1 }) * line + k + 1] = (y * STRIP + x) as u32;
    } }
    map
}

#[inline(always)]
fn level(v: i32) -> i32 { let a = v.abs(); (if a >= 0x114 { 4 } else if a >= 0x43 { 3 } else if a >= 0x12 { 2 } else { (a > 0) as i32 }) * v.signum() }

/// Goes through a strip. When reading, `px` gets the pixels; when writing it has them. Its rows are STRIP numbers.
fn strip<const READ: bool>(b: &mut Bits, xtrans: bool, bits: u32, px: &mut [u16]) -> Option<()> {
    let width = if xtrans { STRIP * 2 / 3 } else { STRIP / 2 };
    let line = width + 2;
    let map = places(xtrans, line);
    let most = if bits == 14 { 41 } else { 47 };
    let total = 1i32 << bits;
    let mut m = vec![0i32; 18 * line];
    let mut grads = [[[(1i32 << (bits - 6), 1i32); 41]; 2]; 3];
    for block in px.chunks_exact_mut(6 * STRIP) {
        for (row, lines) in ORDER.iter().enumerate() {
            let lines = [lines.0 * line + 1, lines.1 * line + 1];
            for i in 0..width / 2 + 4 {
                for odd in 0..2 {
                    let col = if odd == 1 { if i < 4 { continue } i - 4 } else { if i >= width / 2 { continue } i };
                    for &now in &lines {
                        let at = now + 2 * col + odd;
                        let up = at - line;
                        let (guess, grad) = if odd == 0 {
                            let (rb, rc, rd, rf) = (m[up], m[up - 1], m[up + 1], m[up - line]);
                            let (c, f, d) = ((rc - rb).abs(), (rf - rb).abs(), (rd - rb).abs());
                            let two = if c > f.max(d) { rf + rd } else if d > c.max(f) { rf + rc } else { rd + rc };
                            ((2 * rb + two) >> 2, 9 * level(rb - rf) + level(rc - rb))
                        } else {
                            let (ra, rb, rc, rd, rg) = (m[at - 1], m[up], m[up - 1], m[up + 1], m[at + 1]);
                            let sum = ra + rg;
                            (if rb < rc.min(rd) || rb > rc.max(rd) { (sum + 2 * rb) >> 2 } else { sum >> 1 }, 9 * level(rb - rc) + level(rc - ra))
                        };
                        let place = map[at];
                        if place == NONE { m[at] = guess; continue }
                        let g = &mut grads[row % 3][odd][grad.unsigned_abs() as usize];
                        let k = { let k = (g.1.leading_zeros() as i32 - g.0.leading_zeros() as i32).max(0); (k + ((g.1 << k) < g.0) as i32).min(15) as u32 };
                        let code = if READ {
                            b.fill();
                            let z = b.bits.leading_zeros();
                            if z > most { return None }
                            b.bits = b.bits << z << 1;
                            b.n -= z + 1;
                            let (k, plus) = if z < most { (k, (z << k) as i32) } else { (bits, 1) };
                            b.fill();
                            let low = if k > 0 { (b.bits >> (64 - k)) as i32 } else { 0 };
                            b.bits <<= k;
                            b.n -= k;
                            low + plus
                        } else {
                            let d = if grad < 0 { guess - px_at(block, place) } else { px_at(block, place) - guess };
                            let d = if d < -total / 2 { d + total } else if d >= total / 2 { d - total } else { d };
                            let code = if d < 0 { -2 * d - 1 } else { 2 * d };
                            let z = (code >> k) as u32;
                            if z < most { b.put(0, z); b.put(1, 1); b.put(code as u32 & ((1 << k) - 1), k) } else { b.put(0, most); b.put(1, 1); b.put((code - 1) as u32, bits) }
                            code
                        };
                        if code >= total { return None }
                        let d = if code & 1 == 1 { -1 - code / 2 } else { code / 2 };
                        g.0 += d.abs();
                        if g.1 == 0x40 { g.0 >>= 1; g.1 >>= 1 }
                        g.1 += 1;
                        let v = if grad < 0 { guess - d } else { guess + d };
                        let v = if v < 0 { v + total } else if v >= total { v - total } else { v };
                        m[at] = v;
                        if READ { block[place as usize] = v as u16 }
                    }
                }
            }
            // Both ends of the rows get their neighbours from the row above.
            for now in lines {
                let c = (now / line >= FIRST[1]) as usize + (now / line >= FIRST[2]) as usize;
                for y in FIRST[c] + 2..[5, 13, 18][c] { m[y * line] = m[(y - 1) * line + 1]; m[y * line + line - 1] = m[(y - 1) * line + line - 2] }
            }
        }
        for c in 0..3 {
            let (from, n) = (FIRST[c] * line, [5, 8, 5][c]);
            m.copy_within(from + (n - 2) * line..from + n * line, from);
            m[from + 3 * line - 1] = m[from + 2 * line - 2];
        }
    }
    Some(())
}
#[inline(always)]
fn px_at(b: &[u16], at: u32) -> i32 { b[at as usize] as i32 }

/// `left`: the headers, then for every strip what lies beside the picture, how many bytes were used, and the bytes after them.
pub fn read(d: &[u8], p: &Plan, px: &mut [u16]) -> Option<Vec<u8>> {
    let d = &d[p.areas[0].0..][..p.areas[0].1];
    let h = head(d)?;
    let (h, mut at) = (&h, heads_end(&h));
    let mut left = d.get(..at)?.to_vec();
    let mut jobs = Vec::new();
    for k in 0..h.strips {
        let n = num(d, 16 + 4 * k, 4, false)?;
        let part = d.get(at..at.checked_add(n)?)?;
        at += n;
        jobs.push(move || {
            let mut b = Bits { d: part, at: 0, out: Vec::new(), bits: 0, n: 0 };
            let mut v = vec![0u16; STRIP * h.height];
            strip::<true>(&mut b, h.xtrans, h.bits, &mut v)?;
            let used = (b.at * 8 - b.n as usize).div_ceil(8);
            (used <= part.len()).then_some((v, used, part))
        });
    }
    let done = parallel(jobs).into_iter().collect::<Option<Vec<_>>>()?;
    for (k, (v, used, part)) in done.iter().enumerate() {
        let w = STRIP.min(h.width - k * STRIP);
        for (y, row) in v.chunks_exact(STRIP).enumerate() { px[y * h.width + k * STRIP..][..w].copy_from_slice(&row[..w]) }
        // Beside the picture: mostly the same numbers again and again.
        for x in w..STRIP { let mut last = 0u16; for row in v.chunks_exact(STRIP) { left.extend_from_slice(&row[x].wrapping_sub(last).to_le_bytes()); last = row[x] } }
        left.extend_from_slice(&(*used as u32).to_le_bytes());
        left.extend_from_slice(&part[*used..]);
    }
    left.extend_from_slice(&d[at..]);
    Some(left)
}

pub fn write(p: &Plan, px: &[u16], left: &[u8]) -> Option<Vec<u8>> {
    let h = head(left)?;
    if h.width != p.width || h.height != p.height || px.len() != h.width * h.height { return None }
    let (h, mut at) = (&h, heads_end(&h));
    let mut out = left.get(..at)?.to_vec();
    let mut jobs = Vec::new();
    for k in 0..h.strips {
        let size = num(left, 16 + 4 * k, 4, false)?;
        let w = STRIP.min(h.width - k * STRIP);
        let beside = left.get(at..at + (STRIP - w) * h.height * 2)?;
        at += beside.len();
        let used = num(left, at, 4, true)?;
        let after = left.get(at + 4..at + 4 + size.checked_sub(used)?)?;
        at += 4 + after.len();
        jobs.push(move || {
            let mut v = vec![0u16; STRIP * h.height];
            for y in 0..h.height { v[y * STRIP..][..w].copy_from_slice(&px[y * h.width + k * STRIP..][..w]) }
            for (x, col) in beside.chunks_exact(2 * h.height).enumerate() { let mut last = 0u16; for (y, b) in col.chunks_exact(2).enumerate() { last = last.wrapping_add(u16::from_le_bytes([b[0], b[1]])); v[y * STRIP + w + x] = last } }
            let mut b = Bits { d: &[], at: 0, out: Vec::with_capacity(size), bits: 0, n: 0 };
            strip::<false>(&mut b, h.xtrans, h.bits, &mut v)?;
            if b.n > 0 { let k = 8 - b.n; b.put(0, k) }
            if b.out.len() != used { return None }
            b.out.extend_from_slice(after);
            Some(b.out)
        });
    }
    for part in parallel(jobs) { out.extend_from_slice(&part?) }
    out.extend_from_slice(left.get(at..)?);
    Some(out)
}

/// A RAF file for tests.
#[cfg(test)]
pub fn made(px: &[u16], w: usize, h: usize, xtrans: bool, bits: usize) -> Vec<u8> {
    let strips = w.div_ceil(STRIP);
    let mut z = vec![0x49, 0x53, 1, if xtrans { 16 } else { 0 }, bits as u8];
    for v in [h, strips * STRIP, w, STRIP] { z.extend((v as u16).to_be_bytes()) }
    z.push(strips as u8);
    z.extend((h as u16 / 6).to_be_bytes());
    let head = z.clone();
    z.resize(16 + (4 * strips).next_multiple_of(16), 0);
    let mut parts = Vec::new();
    for k in 0..strips {
        let mut v = vec![7u16; STRIP * h];
        let n = STRIP.min(w - k * STRIP);
        for y in 0..h { v[y * STRIP..][..n].copy_from_slice(&px[y * w + k * STRIP..][..n]) }
        let mut b = Bits { d: &[], at: 0, out: Vec::new(), bits: 0, n: 0 };
        strip::<false>(&mut b, xtrans, bits as u32, &mut v).unwrap();
        let k8 = (8 - b.n) % 8;
        b.put(0, k8);
        b.out.resize(b.out.len().next_multiple_of(16), 0);
        z[head.len() + 4 * k..][..4].copy_from_slice(&(b.out.len() as u32).to_be_bytes());
        parts.extend(b.out);
    }
    z.extend(parts);
    let mut d = b"FUJIFILMCCD-RAW 0201FF000000TEST".to_vec();
    d.resize(200, 0);
    let mut t = b"II*\0\x08\0\0\0\x01\0".to_vec();
    let entry = |t: u16, v: u32| [&t.to_le_bytes()[..], &4u16.to_le_bytes(), &1u32.to_le_bytes(), &v.to_le_bytes()].concat();
    t.extend(entry(0xF000, 26)); t.extend([0; 4]); t.extend([4, 0]);
    let start = 26 + 2 + 48 + 4;
    for (a, v) in [(0xF001, w), (0xF002, h), (0xF007, start), (0xF008, z.len())] { t.extend(entry(a, v as u32)) }
    t.extend([0; 4]);
    t.extend(z);
    d[100..104].copy_from_slice(&200u32.to_be_bytes());
    d[104..108].copy_from_slice(&(t.len() as u32).to_be_bytes());
    d.extend(t);
    d
}
