//! Canon CR3 (v1.6). The pixels are in four planes, each packed line by line with run lengths and Golomb codes. RAW has them
//! as they are; C-RAW has wavelet numbers. Both are undone here, and can be written again in exactly the same way.
//! The description of the format comes from LibRaw (Alexey Danilchenko and Alex Tutubalin, LGPL 2.1 / CDDL).
use crate::{camera::{num, How, Plan}, watch, coder::*, jmodel::{hash, level, Net, Sets}, pool::parallel};

/// Reads or writes the codes: `v` is what to write; what was read (or written) comes back.
trait Codes {
    fn code(&mut self, k: i32, v: u32) -> Option<u32>;
    fn short(&mut self, k: i32, v: u32) -> Option<u32>;
    fn bit(&mut self, v: bool) -> Option<bool>;
    fn bits(&mut self, n: u32, v: u32) -> Option<u32>;
    const READS: bool;
}

struct In<'a> { d: &'a [u8], at: usize, bits: u64, n: u32 }

impl In<'_> {
    #[inline(always)]
    fn fill(&mut self) {
        while self.n <= 56 { self.bits |= (self.d.get(self.at).copied().unwrap_or(0) as u64) << (56 - self.n); self.at += 1; self.n += 8 }
    }
    #[inline(always)]
    fn zeros(&mut self) -> Option<u32> {
        self.fill();
        let z = self.bits.leading_zeros();
        if z >= self.n { return None } // no code has so many
        self.bits = self.bits << z << 1;
        self.n -= z + 1;
        Some(z)
    }
}

impl Codes for In<'_> {
    const READS: bool = true;
    #[inline(always)]
    fn code(&mut self, k: i32, _: u32) -> Option<u32> {
        let z = self.zeros()?;
        if z >= 41 { return if z == 41 { self.bits(21, 0) } else { None } }
        Some(if k > 0 { z << k | self.bits(k as u32, 0)? } else { z })
    }
    fn short(&mut self, k: i32, _: u32) -> Option<u32> {
        let z = self.zeros()?;
        if z >= 23 { return if z == 23 { self.bits(8, 0) } else { None } }
        Some(if k > 0 { z << k | self.bits(k as u32, 0)? } else { z })
    }
    #[inline(always)]
    fn bit(&mut self, _: bool) -> Option<bool> { self.bits(1, 0).map(|b| b == 1) }
    #[inline(always)]
    fn bits(&mut self, n: u32, _: u32) -> Option<u32> {
        if n == 0 { return Some(0) }
        if self.n < n { self.fill() }
        if self.at > self.d.len() + 16 { return None }
        let v = (self.bits >> (64 - n)) as u32;
        self.bits <<= n;
        self.n -= n;
        Some(v)
    }
}

struct To { v: Vec<u8>, bits: u64, n: u32 }

impl Codes for To {
    const READS: bool = false;
    #[inline(always)]
    fn code(&mut self, k: i32, v: u32) -> Option<u32> {
        let z = v >> k;
        if z >= 41 { self.bits(32, 0); self.bits(10, 1); return self.bits(21, v) }
        if z >= 31 { self.bits(z - 10, 0); self.bits(11, 1); } else { self.bits(z + 1, 1); }
        if k > 0 { self.bits(k as u32, v); }
        Some(v)
    }
    fn short(&mut self, k: i32, v: u32) -> Option<u32> {
        let z = v >> k;
        if z >= 23 { self.bits(24, 1); return self.bits(8, v) }
        self.bits(z + 1, 1);
        if k > 0 { self.bits(k as u32, v); }
        Some(v)
    }
    #[inline(always)]
    fn bit(&mut self, v: bool) -> Option<bool> { self.bits(1, v as u32).map(|_| v) }
    #[inline(always)]
    fn bits(&mut self, n: u32, v: u32) -> Option<u32> {
        if n == 0 { return Some(0) }
        let v = if n < 32 { v & ((1 << n) - 1) } else { v };
        self.bits = self.bits << n | v as u64;
        self.n += n;
        while self.n >= 8 { self.n -= 8; self.v.push((self.bits >> self.n) as u8) }
        Some(v)
    }
}

const J: [u32; 32] = [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13, 14, 15];

#[inline(always)]
fn next_k(k: i32, b: i32, most: i32) -> i32 {
    let n = k - (b < (1 << k >> 1)) as i32 + ((b >> k) > 2) as i32 + ((b >> k) > 5) as i32;
    if most == 0 || n < most { n } else { most }
}
#[inline(always)]
fn signed(b: u32) -> i32 { -((b & 1) as i32) ^ (b >> 1) as i32 }
#[inline(always)]
fn folded(v: i32) -> u32 { ((v << 1) ^ (v >> 31)) as u32 }
#[inline(always)]
fn median(left: i32, up: i32, both: i32) -> i32 {
    let delta = up - both;
    [left + delta, left + delta, left, up][((((both < left) ^ (delta < 0)) as usize) << 1) + ((left < up) ^ (delta < 0)) as usize]
}

struct Line { w: usize, s: usize, k: i32, mask: i32, shift: u32, partial: bool, ks: Vec<i32> }

impl Line {
    /// How many numbers are the same as the one before. `most` are left in the line; `n` when writing.
    fn run<C: Codes>(&mut self, c: &mut C, most: usize, n: usize) -> Option<usize> {
        if !c.bit(n > 0)? { return Some(0) }
        let mut m = 1;
        while c.bit(m + (1 << J[self.s]) <= n || n == most)? {
            m += 1 << J[self.s];
            if m > most { return Some(most) }
            if self.s < 31 { self.s += 1 }
            if m == most { return Some(m) }
        }
        if m < most {
            m += c.bits(J[self.s], (n.wrapping_sub(m)) as u32)? as usize;
            if self.s > 0 { self.s -= 1 }
        }
        (m <= most).then_some(m)
    }
    /// A line: up and now have one more number at each end, as Canon does. False if it is not possible.
    fn line<C: Codes>(&mut self, c: &mut C, first: bool, up: &mut [i32], now: &mut [i32]) -> Option<()> {
        let w = self.w;
        let same = |now: &[i32], x: usize| now[x..=w].iter().take_while(|&&v| v == now[x - 1]).count();
        if !self.partial {
            now[0] = 0;
            up[0] = 0;
            let mut x = 1;
            while x < w {
                let mut plus = 0;
                if if first { now[x - 1] == 0 } else { up[x + 1] | up[x] | now[x - 1] == 0 } {
                    let n = self.run(c, w + 1 - x, if C::READS { 0 } else { same(now, x) })?;
                    now[x..x + n].fill(0);
                    self.ks[x..x + n].fill(0);
                    x += n;
                    if x > w { break }
                    plus = 1;
                }
                let b = c.code(self.k, folded(now[x]).wrapping_sub(plus))?;
                now[x] = signed(b + plus);
                if first || x == w { self.k = next_k(self.k, b as i32, 15) } else {
                    self.k = next_k(self.k, b as i32, 0);
                    if self.ks[x + 1] - self.k <= 1 { self.k = self.k.min(15) } else { self.k += 1 }
                }
                self.ks[x] = self.k;
                x += 1;
            }
            if x == w {
                let b = c.code(self.k, folded(now[x]))?;
                now[x] = signed(b);
                self.k = next_k(self.k, b as i32, 15);
                self.ks[x] = self.k;
            }
            return Some(());
        }
        let (mask, shift) = (self.mask, self.shift);
        let near = |a: i32, b: i32| (a - b).abs() <= mask;
        let open = |v: i32| if mask == 0 { v } else { mask * 2 * v + (v >> 31) };
        let close = |d: i32| if mask == 0 { d } else if d < 0 { (d + 1) / (2 * mask) } else { d / (2 * mask) };
        now[0] = if first { 0 } else { up[1] };
        if mask > 0 && !first { up[0] = up[1] }
        let (mut x, mut reached) = (1, false);
        while x <= w {
            let last = x == w;
            let mut whole = true;
            // Is this a place where a run may begin?
            let flat = !last && if first { near(now[x - 1], 0) } else if mask == 0 { now[x - 1] == up[x] && now[x - 1] == up[x + 1] } else if !near(up[x + 1], up[x]) { reached = true; false } else if reached || !near(up[x - 1], now[x - 1]) { reached = false; false } else { true };
            let after = flat;
            if flat {
                let n = self.run(c, w + 1 - x, if C::READS { 0 } else { same(now, x) })?;
                let v = now[x - 1];
                now[x..x + n].fill(v);
                x += n;
                if x > w { break }
                whole = false;
            }
            let guess = if first { if whole { now[x - 1] } else { 0 } } else if whole { median(now[x - 1], up[x], up[x - 1]) } else { up[x] };
            let b = c.code(self.k, folded(close(now[x].wrapping_sub(guess))))?;
            now[x] = guess.wrapping_add(open(signed(b)));
            let mut b = b as i32;
            if !first && x < w {
                let d = up[x + 1] - up[x];
                let d = if mask == 0 { d } else if d > 0 { (d + mask - 1) >> shift } else { -((mask - d) >> shift) };
                b = (b + 2 * d.abs()) >> 1;
            }
            self.k = next_k(self.k, b, 15);
            x += 1;
            if after && mask > 0 && !first && x <= w { reached = !near(up[x], up[x - 1]) }
        }
        now[w + 1] = now[w].wrapping_add(1);
        Some(())
    }
}

/// One band: where its codes are, its size, and how it is packed.
#[derive(Clone, Debug)]
pub struct Band { at: usize, size: usize, w: usize, h: usize, partial: bool, mask: i32, qp: bool, tile: (usize, usize), plane: usize, kind: usize }

/// The numbers of a band; one more code for every row in some; how many bytes were used.
fn read_band(d: &[u8], b: &Band) -> Option<(Vec<i32>, Vec<u8>, usize)> {
    let mut c = In { d: d.get(b.at..b.at + b.size)?, at: 0, bits: 0, n: 0 };
    let mut out = Vec::with_capacity(b.w * b.h);
    let mut qp = Vec::new();
    lines(&mut c, b, &mut qp, |y, _| { let _ = y; true }, |now| out.extend_from_slice(now))?;
    let used = (c.at * 8).checked_sub(c.n as usize)?.div_ceil(8);
    (used <= b.size).then_some((out, qp, used))
}

fn write_band(b: &Band, v: &[i32], qp: &[u8]) -> Option<Vec<u8>> {
    let mut c = To { v: Vec::with_capacity(b.size + 16), bits: 0, n: 0 };
    let mut qp = qp.to_vec();
    lines(&mut c, b, &mut qp, |y, now| { now.copy_from_slice(&v[y * b.w..][..b.w]); true }, |_| {})?;
    if c.n > 0 { let k = 8 - c.n; c.bits(k, 0); }
    Some(c.v)
}

fn lines<C: Codes>(c: &mut C, b: &Band, qp: &mut Vec<u8>, get: impl Fn(usize, &mut [i32]) -> bool, mut put: impl FnMut(&[i32])) -> Option<()> {
    let mut l = Line { w: b.w, s: 0, k: 0, mask: b.mask, shift: if b.mask > 1 { 32 - b.mask.leading_zeros() } else { 1 }, partial: b.partial, ks: vec![0; b.w + 2] };
    let (mut up, mut now) = (vec![0i32; b.w + 2], vec![0i32; b.w + 2]);
    let mut qk = 0;
    for y in 0..b.h {
        if b.qp {
            let v = c.short(qk, if C::READS { 0 } else { *qp.get(y)? as u32 })?;
            if C::READS { qp.push(u8::try_from(v).ok()?) }
            qk = next_k(qk, v as i32, 0);
            if qk > 7 { return None }
        }
        get(y, &mut now[1..=b.w]);
        l.line(c, y == 0, &mut up, &mut now)?;
        put(&now[1..=b.w]);
        std::mem::swap(&mut up, &mut now);
        now[b.w + 1] = 0;
        if !b.partial { up[b.w + 1] = 0 }
    }
    Some(())
}

/// How many more numbers a band has when there are tiles beside it.
const MORE: [u8; 144] = [1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0,
    1, 1, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0, 1, 2, 2, 1, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0, 1, 2, 2, 1, 0, 0, 1, 1, 1, 1, 0, 0,
    1, 1, 1, 1, 1, 1, 1, 0, 1, 0, 1, 0, 1, 2, 2, 2, 2, 1, 1, 1, 1, 2, 2, 1, 1, 1, 1, 2, 2, 1, 1, 0, 1, 1, 1, 1, 1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1];

struct Shape { tw: usize, th: usize, planes: usize, bits: usize, layout: usize, levels: usize, head: usize, w: usize, h: usize }

fn shape(p: &Plan) -> Shape { Shape { tw: p.a[0], th: p.a[1], planes: p.a[2] & 255, bits: p.a[2] >> 8 & 255, layout: p.a[2] >> 16 & 255, levels: p.a[3], head: p.a[4], w: p.a[5], h: p.a[6] } }

/// Reads the headers at the start of the packed data.
fn bands(d: &[u8], s: &Shape, total: usize) -> Option<Vec<Band>> {
    let get = |at, n| num(d, at, n, false);
    let (cols, rows) = (s.w.div_ceil(s.tw), s.h.div_ceil(s.th));
    if cols * rows > 64 || s.planes > 4 || s.levels > 3 { return None }
    let (mut at, mut tile_from) = (0, s.head);
    let mut out = Vec::new();
    for t in 0..cols * rows {
        let (n, size) = (get(at + 2, 2)?, get(at + 4, 4)?);
        if !matches!(get(at, 2)?, 0xFF01 | 0xFF11) || n != 8 && n != 16 { return None }
        let extra = if n == 16 { get(at + 12, 4)? + get(at + 16, 2)? } else { 0 };
        at += n + 4;
        let (cx, cy) = (t % cols, t / cols);
        let tw = if cx + 1 < cols { s.tw } else { s.w - s.tw * (cols - 1) };
        let th = if cy + 1 < rows { s.th } else { s.h - s.th * (rows - 1) };
        let (right, left, below, above) = (cx + 1 < cols, cx > 0, cy + 1 < rows, cy > 0);
        // The size of every band, from the largest down.
        let mut sizes = vec![(0, 0); 3 * s.levels + 1];
        let (mut w, mut h) = (tw, th);
        let more = |v: usize, k: usize| MORE[48 * (s.levels.max(1) - 1) + 6 * (v & 7) + k] as usize;
        for l in 0..s.levels {
            let (ow, oh) = (w & 1, h & 1);
            w = (w + ow) / 2;
            h = (h + oh) / 2;
            let (w0, w1) = (if right { more(tw, 2 * l) } else { 0 } + left as usize, if right { more(tw, 2 * l + 1) } else { 0 });
            let (h0, h1) = (if below { more(th, 2 * l) } else { 0 } + above as usize, if below { more(th, 2 * l + 1) } else { 0 });
            let k = 3 * (s.levels - l);
            sizes[k] = (w + w0 - ow, h + h0 - oh);
            sizes[k - 1] = (w + w1, h + h0 - oh);
            sizes[k - 2] = (w + w0 - ow, h + h1);
        }
        sizes[0] = if s.levels > 0 { (w + if right { more(tw, 2 * s.levels - 1) } else { 0 }, h + if below { more(th, 2 * s.levels - 1) } else { 0 }) } else { (tw, th) };
        let mut from = tile_from + extra;
        for plane in 0..s.planes {
            let size = get(at + 4, 4)?;
            if !matches!(get(at, 2)?, 0xFF02 | 0xFF12) || get(at + 2, 2)? != 8 { return None }
            let flags = get(at + 8, 1)?;
            let mask = match flags >> 1 & 3 { 0 => 0, n => 1 << (n - 1) };
            at += 12;
            let mut band_from = from;
            for (k, &(w, h)) in sizes.iter().enumerate() {
                let (mark, n, all) = (get(at, 2)?, get(at + 2, 2)?, get(at + 4, 4)?);
                let (less, partial) = match (mark, n) {
                    (0xFF03, 8) => { let v = get(at + 8, 4)?; (v & 0x7FFFF, v & 0x8000000 != 0) }
                    (0xFF13, 16) => (get(at + 16, 2)?, false),
                    _ => return None,
                };
                at += n + 4;
                let size = all.checked_sub(less)?;
                if size > 0 {
                    if w == 0 || h == 0 || band_from.checked_add(size)? > total { return None }
                    let first = flags & 8 != 0 && k == 0;
                    out.push(Band { at: band_from, size, w, h, partial: first, mask: if first { mask } else { 0 }, qp: s.levels > 0 && partial && extra == 0, tile: (cx * s.tw, cy * s.th), plane, kind: k });
                }
                band_from += all;
            }
            from += size;
        }
        tile_from += size;
    }
    let mut sorted: Vec<_> = out.iter().map(|b| (b.at, b.size)).collect();
    sorted.sort();
    (at <= s.head && !out.is_empty() && sorted[0].0 >= s.head && sorted.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0)).then_some(out)
}

pub fn find(d: &[u8], out: &mut Vec<Plan>) {
    fn boxes(d: &[u8], from: usize, to: usize, f: &mut dyn FnMut(&[u8], usize, usize)) {
        let mut at = from;
        while at + 8 <= to {
            let (Some(n), Some(kind)) = (num(d, at, 4, false), d.get(at + 4..at + 8)) else { return };
            let (head, n) = if n == 1 { match num(d, at + 8, 8, false) { Some(n) => (16, n), None => return } } else { (8, if n == 0 { to - at } else { n }) };
            if n < head || at.checked_add(n).is_none_or(|e| e > to) { return }
            f(kind, at + head, at + n);
            at += n;
        }
    }
    let mut tracks = Vec::new();
    boxes(d, 0, d.len(), &mut |k, a, b| if k == b"moov" { boxes(d, a, b, &mut |k, a, b| if k == b"trak" { tracks.push((a, b)) }) });
    for (a, b) in tracks {
        let (mut place, mut size, mut about) = (None, None, None);
        let mut deep = vec![(a, b)];
        while let Some((a, b)) = deep.pop() {
            boxes(d, a, b, &mut |k, a, b| match k {
                b"mdia" | b"minf" | b"stbl" => deep.push((a, b)),
                b"co64" => place = num(d, a + 8, 8, false),
                b"stco" => place = num(d, a + 8, 4, false),
                b"stsz" => size = match num(d, a + 4, 4, false) { Some(0) => num(d, a + 12, 4, false), n => n },
                b"stsd" => about = d[a..b].windows(4).position(|w| w == b"CMP1").map(|k| a + k + 4),
                _ => {}
            });
        }
        let (Some(at), Some(size), Some(c)) = (place, size, about) else { continue };
        let get = |at, n| num(d, c + at, n, false).unwrap_or(0);
        let (planes, bits, layout, kind, levels) = (get(25, 1) >> 4, get(24, 1), get(25, 1) & 15, get(26, 1) >> 4, get(26, 1) & 15);
        let half = if planes == 4 { 1 } else { 0 };
        let (w, h, tw, th, head) = (get(8, 4) >> half, get(12, 4) >> half, get(16, 4) >> half, get(20, 4) >> half, get(28, 4));
        if planes != 4 || !(9..=16).contains(&bits) || layout > 3 || levels > 3 || w < 32 || h < 32 || w > 32767 || h > 32767 || tw < 22 || th < 22 || head > 1 << 20 || at.checked_add(size).is_none_or(|e| e > d.len()) || head >= size { continue }
        if levels == 0 && kind != 0 { continue }
        out.push(Plan { how: if levels == 0 { How::Canon } else { How::Wavelet }, width: 2 * w, height: 2 * h, period: 2, a: [tw, th, planes | bits << 8 | layout << 16, levels, head, w, h, 0], areas: vec![(at, size)] });
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.areas[0].1));
}

/// What is not in the bands: headers, unused bytes. The bands must be in the order of the file.
struct Rest { gaps: Vec<(usize, usize)> }
fn rest(list: &[(usize, usize)], size: usize) -> Rest {
    let mut l = list.to_vec();
    l.sort();
    let (mut at, mut gaps) = (0, Vec::new());
    for (a, n) in l { if a > at { gaps.push((at, a - at)) } at = a + n }
    if size > at { gaps.push((at, size - at)) }
    Rest { gaps }
}

/// All numbers of all bands, the extra codes, and all other bytes (the headers first).
fn read_all(d: &[u8], p: &Plan) -> Option<(Vec<Band>, Vec<Vec<i32>>, Vec<u8>)> {
    let d = &d[p.areas[0].0..][..p.areas[0].1];
    let s = shape(p);
    let list = bands(d.get(..s.head)?, &s, d.len())?;
    let all = parallel(list.iter().map(|b| move || read_band(d, b)).collect()).into_iter().collect::<Option<Vec<_>>>()?;
    let mut left = d[..s.head].to_vec();
    let mut used = Vec::new();
    let mut numbers = Vec::new();
    for (b, (v, qp, n)) in list.iter().zip(all) {
        // The packed size and the extra codes come after the headers.
        left.extend_from_slice(&(n as u32).to_le_bytes());
        left.extend_from_slice(&qp);
        used.push((b.at, n));
        numbers.push(v);
    }
    used.push((0, s.head));
    for g in rest(&used, d.len()).gaps { left.extend_from_slice(&d[g.0..g.0 + g.1]) }
    Some((list, numbers, left))
}

fn write_all(p: &Plan, numbers: &[Vec<i32>], left: &[u8]) -> Option<Vec<u8>> {
    let s = shape(p);
    let size = p.areas.first()?.1;
    let head = left.get(..s.head)?;
    let list = bands(head, &s, size)?;
    let mut at = s.head;
    let mut jobs = Vec::new();
    let mut used = vec![(0, s.head)];
    if numbers.len() != list.len() { return None }
    for (b, v) in list.iter().zip(numbers) {
        let n = num(left, at, 4, true)?;
        let qp = left.get(at + 4..at + 4 + if b.qp { b.h } else { 0 })?;
        at += 4 + qp.len();
        if v.len() != b.w * b.h || n > b.size { return None }
        used.push((b.at, n));
        jobs.push(move || write_band(b, v, qp).filter(|z| z.len() == n));
    }
    let done = parallel(jobs).into_iter().collect::<Option<Vec<_>>>()?;
    let mut out = vec![0u8; size];
    out[..s.head].copy_from_slice(head);
    for (b, z) in list.iter().zip(&done) { out.get_mut(b.at..b.at + z.len())?.copy_from_slice(z) }
    for g in rest(&used, size).gaps { out[g.0..g.0 + g.1].copy_from_slice(left.get(at..at + g.1)?); at += g.1 }
    (at == left.len()).then_some(out)
}

/// The places of the four planes in the picture.
fn corner(layout: usize, plane: usize) -> (usize, usize) { let k = [[0, 1, 2, 3], [1, 0, 3, 2], [2, 3, 0, 1], [3, 2, 1, 0]][layout & 3][plane & 3]; (k & 1, k >> 1) }

/// RAW: the numbers are pixels.
pub fn read(d: &[u8], p: &Plan, px: &mut [u16]) -> Option<Vec<u8>> {
    let (list, numbers, left) = read_all(d, p)?;
    let s = shape(p);
    if list.iter().map(|b| b.w * b.h).sum::<usize>() != px.len() { return None }
    for (b, v) in list.iter().zip(&numbers) {
        let (cx, cy) = corner(s.layout, b.plane);
        for (y, row) in v.chunks(b.w).enumerate() {
            let at = ((b.tile.1 + y) * 2 + cy) * p.width + b.tile.0 * 2 + cx;
            for (x, &v) in row.iter().enumerate() { px[at + 2 * x] = u16::try_from(v + (1 << (s.bits - 1))).ok()? }
        }
    }
    Some(left)
}

pub fn write(p: &Plan, px: &[u16], left: &[u8]) -> Option<Vec<u8>> {
    let s = shape(p);
    let list = bands(left.get(..s.head)?, &s, p.areas.first()?.1)?;
    let mut numbers = Vec::new();
    for b in &list {
        let (cx, cy) = corner(s.layout, b.plane);
        let mut v = Vec::with_capacity(b.w * b.h);
        for y in 0..b.h {
            let at = ((b.tile.1 + y) * 2 + cy) * p.width + b.tile.0 * 2 + cx;
            for x in 0..b.w { v.push(*px.get(at + 2 * x)? as i32 - (1 << (s.bits - 1))) }
        }
        numbers.push(v);
    }
    write_all(p, &numbers, left)
}

// ---- C-RAW: the wavelet numbers

const SLICES: usize = 16;

/// A part of every band: some of its rows.
fn slice(b: &Band, k: usize) -> (usize, usize) { (b.h * k / SLICES, b.h * (k + 1) / SLICES) }

/// Codes one slice of all bands in place.
fn code<C: Coder>(c: &mut C, t: &Tables, list: &[Band], v: &mut [Vec<i32>], k: usize, layout: usize) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("lzcnt") && std::env::var_os("FOTARKA_NO_AVX2").is_none() {
        // SAFETY: the processor has these. The steps are the same either way.
        return unsafe { quick(c, t, list, v, k, layout) };
    }
    model(c, t, list, v, k, layout)
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
unsafe fn quick<C: Coder>(c: &mut C, t: &Tables, list: &[Band], v: &mut [Vec<i32>], k: usize, layout: usize) { model(c, t, list, v, k, layout) }

#[inline(always)]
fn model<C: Coder>(c: &mut C, t: &Tables, list: &[Band], v: &mut [Vec<i32>], k: usize, layout: usize) {
    let mut net = Net::new(t, 13, 16 * 16, 16 * 16, 16 * 16, 64, crate::jmodel::RATE);
    let mut signs = Net::new(t, 10, 64, 64, 64, 64, crate::jmodel::RATE);
    // The window shows the smallest picture: every number of a larger one is beside a point of it.
    let (show, levels) = (watch::on(), list.iter().map(|b| b.kind.div_ceil(3)).max().unwrap_or(0));
    let mut paid = if show { c.bits() } else { 0.0 };
    // The same band of another plane, the band below it, and the other two of its level.
    let find = |b: &Band, plane: usize, kind: usize| list.iter().position(|o| o.tile == b.tile && o.plane == plane && o.kind == kind);
    for (i, b) in list.iter().enumerate() {
        crate::pool::hold();
        let (from, to) = slice(b, k);
        let (rest, now) = v.split_at_mut(i);
        let now = &mut now[0];
        let w = b.w;
        let rows = to - from;
        let other = |plane: Option<usize>, kind: Option<usize>| plane.zip(kind).and_then(|(p, k)| find(b, p, k)).filter(|&o| o < i).map(|o| (&rest[o][..], list[o].w, slice(&list[o], k)));
        let place_of = |o: Option<(&[i32], usize, (usize, usize))>, x: usize, y: usize| -> i32 {
            // (y counts in the whole band)
            match o { Some((v, w, (a, z))) if x < w && y >= a && y < z => v[(y - a) * w + x], _ => 0 }
        };
        let first = b.kind == 0;
        let dir = if first { 0 } else { (b.kind - 1) % 3 + 1 };
        let lev = b.kind.div_ceil(3);
        let mates = [other(b.plane.checked_sub(1), Some(b.kind)), other(b.plane.checked_sub(2), Some(b.kind)), other(b.plane.checked_sub(3), Some(b.kind))];
        let below = other(Some(b.plane), b.kind.checked_sub(3).filter(|&k| k > 0));
        let beside = [other(Some(b.plane), if dir > 1 { Some(b.kind - 1) } else { None }), other(Some(b.plane), if dir > 2 { Some(b.kind - 2) } else { None })];
        let plane = (b.plane > 0) as i32 + (b.plane == 2) as i32;
        let id = (b.kind as i32) * 4 + plane;
        let mut usual = 64i32; // mean size * 16
        let (finer, left, top) = (lev.max(1) - 1, b.tile.0 >> levels, slice(list.iter().find(|o| o.tile == b.tile && o.plane == b.plane && o.kind == 0).unwrap_or(b), k).0);
        let (cx, cy) = corner(layout, b.plane);
        for y in 0..rows {
            for x in 0..w {
                let at = |dx: isize, dy: usize| -> i32 { let q = x as isize + dx; if q < 0 || q >= w as isize || dy > y { 0 } else { now[(y - dy) * w + q as usize] } };
                let (l, u, lu, ru, ll, uu) = (at(-1, 0), at(0, 1), at(-1, 1), at(1, 1), at(-2, 0), at(0, 2));
                let guess = if first { if y == 0 { l } else if x == 0 { u } else { median(l, u, lu) } } else { 0 };
                let (al, au, alu, aru, all, auu) = if first { ((l - guess).abs(), (u - guess).abs(), (lu - guess).abs(), (ru - u).abs(), (ll - l).abs(), (uu - u).abs()) } else { (l.abs(), u.abs(), lu.abs(), ru.abs(), ll.abs(), uu.abs()) };
                let m = [place_of(mates[0], x, y + from), place_of(mates[1], x, y + from), place_of(mates[2], x, y + from)];
                let (ma, mb, mc) = (m[0].abs(), m[1].abs(), m[2].abs());
                let deep = place_of(below, x / 2, (y + from) / 2).abs();
                let (s1, s2) = (place_of(beside[0], x, y + from).abs(), place_of(beside[1], x, y + from).abs());
                let near = 2 * (al + au) + alu + aru;
                let wide = near + all + auu + usual / 16;
                let mate = ma + mb + mc;
                let side = 2 * (s1 + s2) + deep;
                let all_ = 2 * near + all + auu + 2 * mate + side;
                let h = [hash([1, id, fine(near)]), hash([2, id, level(al), level(au), level(alu + aru)]), hash([3, id, fine(wide)]), hash([4, id, fine(mate), level(near)]), hash([5, id, level(ma), level(mb), level(mc)]), hash([6, id, fine(all_)]), hash([7, id, level(deep), level(s1), level(s2)]),
                    hash([8, id, fine(side), level(near)]), hash([9, id, fine(usual), level(near)]), hash([10, dir as i32, lev as i32, fine(all_), level(mate)]), hash([11, id, al.min(12), au.min(12)]), hash([12, id, level(all), level(auu), level(near)]), hash([13, id, fine(usual), level(mate + side)]),
                    hash([14, id, level(aru), level(au + auu), level(ma)]), hash([15, id, fine(all_ + usual / 4), level(al)]), hash([16, id])];
                let p = net.place(h);
                let set = (b.kind.min(9) * 3 + plane as usize).min(15);
                let s = Sets { a: set * 16 + level(near).min(15) as usize, b: level(usual / 8).min(15) as usize * 16 + level(mate).min(15) as usize, d: (dir * 4 + lev) * 16 + level(side).min(15) as usize & 255, s: fine(all_).min(63) as usize };
                let i = y * w + x;
                let real = now[i].wrapping_sub(guess);
                let n = net.number(c, t, &p, s, real.unsigned_abs(), (0.0, level(near).min(15) as usize, (b.kind & 15) * 4 + plane as usize));
                let n = n.min(1 << 22) as i32;
                let mut value = n;
                if n > 0 {
                    let g = |v: i32| v.signum();
                    let h = [hash([1, id, g(l), g(u)]), hash([2, id, g(m[0]), g(m[1])]), hash([3, id, g(m[0]), g(m[1]), g(m[2]), n.min(3)]), hash([4, id, g(l), n.min(3)]), hash([5, id, g(u), n.min(3)]), hash([6, id, l.clamp(-5, 5), u.clamp(-5, 5)]), hash([7, id, m[0].clamp(-9, 9)]), hash([8, id, m[1].clamp(-9, 9)]),
                        hash([9, id, m[2].clamp(-9, 9)]), hash([10, id, g(lu), g(ru), g(u)]), hash([11, id, g(ll), g(l)]), hash([12, id, g(uu), g(u)]), hash([13, id, g(m[0]), g(l), g(u)]), hash([14, id, g(m[2]), g(l), g(u)]), hash([15, id, g(l), g(u), g(lu)]), hash([16, id])];
                    let p = signs.place(h);
                    let set = b.kind.min(9) * 4 + plane as usize;
                    if signs.bit(c, t, &p, Sets { a: set, b: n.min(9) as usize, d: (level(ma).min(7) * 8 + level(mc).min(7)) as usize, s: 0 }, 0, real < 0) { value = -n }
                }
                usual += (n.min(4000) * 256 - usual * 16) / 256;
                now[i] = guess.wrapping_add(value);
                if show {
                    let bits = c.bits() - paid;
                    paid = c.bits();
                    let (px, py) = (left + (x >> finer), ((y + from) >> finer).saturating_sub(top));
                    watch::spend(px, py, 1, 1, bits);
                    if first {
                        let share = if cx == cy { 1.0 } else { 0.5 };
                        watch::light_of(px, py, cx + cy, share, now[i] as f32, guess as f32);
                        if b.plane == 1 && watch::wants_cell(px, py) { watch::look(px * 16, py * 16, guess as f32, now[i] as f32, bits, &[(0, -1), (1, 0), (1, -1)], &if guess == l { [1.0, 0.0, 0.0] } else if guess == u { [0.0, 1.0, 0.0] } else { [1.0, 1.0, -1.0] }, &[l as f32, u as f32, lu as f32]) }
                    }
                }
            }
            if show && first { watch::row(y, y + 1) }
        }
    }
}
#[inline(always)]
fn fine(v: i32) -> i32 { crate::jmodel::fine(v) }

/// Some rows of the smallest picture. None if there are tiles below each other.
fn sheet(list: &[Band], k: usize, begun: std::time::Instant) -> Option<watch::Sheet> {
    if list.iter().any(|b| b.tile.1 > 0) { return None }
    let levels = list.iter().map(|b| b.kind.div_ceil(3)).max()?;
    let (w, rows) = list.iter().filter(|b| b.kind == 0).map(|b| { let (a, z) = slice(b, k); ((b.tile.0 >> levels) + b.w, z - a) }).max()?;
    (levels > 0 && rows > 0).then(|| watch::Sheet::new(watch::WAVELET, begun, 16, w * 16, rows * 16))
}
/// How the window shows it.
pub fn how(turn: u32, was: usize) -> watch::How { watch::How { raw: true, gain: 6.0, turn, was, ..Default::default() } }

/// The streams, and all bytes that they don't explain. None if the exact bytes would not come back.
pub fn pack(t: &Tables, d: &[u8], p: &Plan, show: Option<&watch::Sheets>) -> Option<(Vec<Vec<u8>>, Vec<u8>)> {
    let (begun, layout) = (std::time::Instant::now(), shape(p).layout);
    let (list, numbers, left) = read_all(d, p)?;
    if write_all(p, &numbers, &left)? != d[p.areas[0].0..][..p.areas[0].1] || numbers.iter().flatten().any(|v| v.abs() > 1 << 21) { return None }
    let (list, numbers) = (&list, &numbers);
    let streams = parallel((0..SLICES).map(|k| move || {
        let mut own: Vec<Vec<i32>> = list.iter().zip(numbers).map(|(b, v)| { let (a, z) = slice(b, k); v[a * b.w..z * b.w].to_vec() }).collect();
        let mut e = Encoder::new();
        match show.zip(sheet(list, k, begun)) { Some((s, new)) => s.run(k, new, || code(&mut e, t, list, &mut own, k, layout)), None => code(&mut e, t, list, &mut own, k, layout) }
        let z = e.finish();
        let mut again: Vec<Vec<i32>> = own.iter().map(|v| vec![0; v.len()]).collect();
        code(&mut Decoder::new(&z), t, list, &mut again, k, layout);
        list.iter().zip(numbers).zip(&again).all(|((b, v), x)| { let (a, z) = slice(b, k); v[a * b.w..z * b.w] == x[..] }).then_some(z)
    }).collect()).into_iter().collect::<Option<Vec<_>>>()?;
    Some((streams, left))
}

/// The numbers from the streams. Then `finish` writes the bytes.
pub fn unpack(t: &Tables, streams: &[&[u8]], p: &Plan, left: &[u8], show: Option<&watch::Sheets>) -> Option<Vec<u8>> {
    let (begun, s) = (std::time::Instant::now(), shape(p));
    let layout = s.layout;
    if streams.len() != SLICES { return None }
    let list = &bands(left.get(..s.head)?, &s, p.areas.first()?.1)?;
    if list.iter().map(|b| b.w * b.h).sum::<usize>() > p.width * p.height * 2 { return None }
    let parts = parallel(streams.iter().enumerate().map(|(k, z)| move || {
        let mut own: Vec<Vec<i32>> = list.iter().map(|b| { let (a, z) = slice(b, k); vec![0; (z - a) * b.w] }).collect();
        match show.zip(sheet(list, k, begun)) { Some((s, new)) => s.run(k, new, || code(&mut Decoder::new(z), t, list, &mut own, k, layout)), None => code(&mut Decoder::new(z), t, list, &mut own, k, layout) }
        own
    }).collect());
    let mut all: Vec<Vec<i32>> = list.iter().map(|b| Vec::with_capacity(b.w * b.h)).collect();
    for part in parts { for (a, v) in all.iter_mut().zip(part) { a.extend_from_slice(&v) } }
    write_all(p, &all, left)
}

/// A CR3 file for tests.
#[cfg(test)]
pub fn made(px: &[u16], w: usize, h: usize, levels: usize, tiles: usize) -> Vec<u8> {
    let (pw, ph) = (w / 2, h / 2);
    let tw = pw.div_ceil(tiles);
    let head = tiles * (12 + 4 * (12 + (3 * levels + 1) * 12));
    let p = Plan { how: How::Canon, width: w, height: h, period: 2, a: [tw, ph, 4 | 14 << 8, levels, head, pw, ph, 0], areas: vec![(0, 0)] };
    // First with guessed sizes, to learn the sizes of the bands; then with the real ones.
    let build = |sizes: &[usize]| {
        let mut o = Vec::new();
        let per = 3 * levels + 1;
        for t in 0..tiles {
            let part = |k: usize| &sizes[t * 4 * per + k * per..][..per];
            o.extend([0xFF, 1, 0, 8]); o.extend(((0..4).map(|k| part(k).iter().sum::<usize>()).sum::<usize>() as u32).to_be_bytes()); o.extend([0, t as u8, 0, 0]);
            for k in 0..4 {
                o.extend([0xFF, 2, 0, 8]); o.extend((part(k).iter().sum::<usize>() as u32).to_be_bytes()); o.extend([(k as u8) << 4 | 8, 0, 0, 0]);
                for (b, n) in part(k).iter().enumerate() { o.extend([0xFF, 3, 0, 8]); o.extend((*n as u32).to_be_bytes()); o.extend(((b as u32) << 28 | if b == 0 { 0x8000000 } else { 0 } | 4 << 19).to_be_bytes()) }
            }
        }
        o
    };
    let mut sizes = vec![16; tiles * 4 * (3 * levels + 1)];
    let list = bands(&build(&sizes), &shape(&p), usize::MAX).unwrap();
    let mut data = Vec::new();
    for (i, b) in list.iter().enumerate() {
        let (cx, cy) = corner(0, b.plane);
        let v: Vec<i32> = (0..b.w * b.h).map(|k| {
            let (x, y) = (k % b.w, k / b.w);
            let at = |x: usize, y: usize| { let s = 1usize << (levels - b.kind.saturating_sub(1) / 3).min(levels); px[((y * s).min(ph - 1) * 2 + cy) * w + ((b.tile.0 + x * s).min(pw - 1)) * 2 + cx] as i32 - 8192 };
            if b.kind == 0 { at(x, y) } else { (at(x + 1, y) - at(x, y)) / 40 }
        }).collect();
        let z = write_band(b, &v, &vec![2; b.h]).unwrap();
        sizes[i] = z.len();
        data.extend(z);
    }
    let mut track = build(&sizes);
    assert_eq!(track.len(), head);
    track.extend(data);
    let part = |kind: &[u8; 4], d: &[u8]| [&(d.len() as u32 + 8).to_be_bytes()[..], kind, d].concat();
    let ftyp = part(b"ftyp", b"crx \0\0\0\x01crx isom");
    let mut c = vec![0u8; 36];
    c[4] = 1;
    for (at, v) in [(8, w), (12, h), (16, tw * 2), (20, h), (28, head)] { c[at..at + 4].copy_from_slice(&(v as u32).to_be_bytes()) }
    (c[24], c[25], c[26]) = (14, 4 << 4, levels as u8);
    let moov = |at: usize| {
        let place = [&[0u8; 4][..], &1u32.to_be_bytes(), &(at as u64).to_be_bytes()].concat();
        let size = [&[0u8; 4][..], &(track.len() as u32).to_be_bytes(), &1u32.to_be_bytes()].concat();
        let stbl = [part(b"stsd", &[&[0u8; 60][..], &part(b"CMP1", &c)].concat()), part(b"stsz", &size), part(b"co64", &place)].concat();
        part(b"moov", &part(b"trak", &part(b"mdia", &part(b"minf", &part(b"stbl", &stbl)))))
    };
    let at = ftyp.len() + moov(0).len() + 8;
    [ftyp, moov(at), part(b"mdat", &track)].concat()
}
