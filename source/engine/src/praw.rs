//! Apple ProRes RAW: like ProRes, but with the light of the sensor itself. Every frame has four pictures (red, two times green,
//! blue), whose numbers are predicted from their neighbours, the frame before, and the pictures that are done already.
//! The layout and the number codes are as in the ProRes RAW decoder of FFmpeg (LGPL 2.1 or later), by Paul B Mahol and Lynne.
use crate::{watch, coder::*, mix::*, prores::Block};

const SCAN: [usize; 64] = [0, 8, 1, 9, 16, 24, 17, 25, 2, 10, 3, 11, 18, 26, 19, 27, 32, 40, 33, 34, 41, 48, 56, 49, 42, 35, 43, 50, 57, 58, 51, 59,
    4, 12, 5, 6, 13, 20, 28, 21, 14, 7, 15, 22, 29, 36, 44, 37, 30, 23, 31, 38, 45, 52, 60, 53, 46, 39, 47, 54, 61, 62, 55, 63];
// The number codes: how many zeros change the kind of code, and the bits that follow in both kinds.
const FIRST: u32 = 0x2BC;
const SECOND: u32 = 0x064;
const DC: [u32; 13] = [0x010, 0x021, 0x032, 0x033, 0x033, 0x033, 0x044, 0x044, 0x044, 0x044, 0x044, 0x044, 0x076];
const ZEROS: [u32; 28] = [0x200, 0x100, 0x000, 0x000, 0x211, 0x211, 0x111, 0x111, 0x011, 0x011, 0x021, 0x021, 0x222, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022, 0x022,
    0x032, 0x032, 0x044];
const OTHERS: [u32; 15] = [0x100, 0x111, 0x222, 0x222, 0x122, 0x122, 0x433, 0x433, 0x233, 0x233, 0x233, 0x233, 0x233, 0x233, 0x033];
const START: (u32, u32, u32) = (0x031, 0x000, 0x042); // for a value, a run of zeros, and a run of others
/// In a tile, the pictures come in this order. The others follow each other as in the sensor: red, green, green, blue.
const ORDER: [usize; 4] = [2, 1, 3, 0];

fn value_code(v: u32) -> u32 {
    match v { 0 => 0x000, 1 => 0x211, 2..=3 => 0x111, 4..=6 => 0x222, 7..=9 => 0x122, 10..=17 => 0x233, 18..=19 => 0x133, 20..=41 => 0x244, 42..=93 => 0x355, _ => 0x166 }
}
fn dc_code(n: usize, before: u32) -> u32 { if n & 15 == 1 { SECOND } else { DC[(before.div_ceil(2) as usize).min(12)] } }

struct In<'a> { d: &'a [u8], at: usize }

impl In<'_> {
    #[inline(always)]
    fn peek(&self) -> u64 {
        let i = self.at >> 3;
        let v = match self.d.get(i..i + 8) {
            Some(b) => u64::from_be_bytes(b.try_into().unwrap()),
            None => (0..8).fold(0, |v, k| v << 8 | self.d.get(i + k).copied().unwrap_or(0) as u64),
        };
        v << (self.at & 7)
    }
    #[inline(always)]
    fn code(&mut self, book: u32) -> Option<u32> {
        let (switch, exp, rice) = (book >> 8, book >> 4 & 15, book & 15);
        let v = self.peek();
        let q = v.leading_zeros();
        if q > switch {
            let n = exp + 2 * q - switch;
            if n > 32 { return None }
            self.at += n as usize;
            Some(((v >> (64 - n)) as u32).wrapping_sub(1 << exp).wrapping_add((switch + 1) << rice))
        } else {
            self.at += (q + 1 + rice) as usize;
            Some(q << rice | if rice > 0 { (v << (q + 1) >> (64 - rice)) as u32 } else { 0 })
        }
    }
    fn value(&mut self, book: &mut u32) -> Option<(u32, i16)> {
        let v = self.code(*book)?;
        *book = value_code(v);
        let minus = self.peek() >> 63 == 1;
        self.at += 1;
        let n = i16::try_from(v.checked_add(1)?).ok()?;
        Some((v, if minus { -n } else { n }))
    }
}

struct Out<'a> { o: &'a mut Vec<u8>, bits: u64, n: u32 }

impl Out<'_> {
    #[inline(always)]
    fn put(&mut self, v: u32, n: u32) {
        self.bits = self.bits << n | v as u64;
        self.n += n;
        while self.n >= 8 { self.n -= 8; self.o.push((self.bits >> self.n) as u8) }
    }
    #[inline(always)]
    fn code(&mut self, book: u32, v: u32) {
        let (switch, exp, rice) = (book >> 8, book >> 4 & 15, book & 15);
        let limit = (switch + 1) << rice;
        if v < limit { return self.put(1 << rice | v & ((1 << rice) - 1), (v >> rice) + 1 + rice) }
        let v = v - limit + (1 << exp);
        let l = 32 - v.leading_zeros();
        self.put(0, l - exp + switch);
        self.put(v, l);
    }
    fn value(&mut self, book: &mut u32, v: i16) -> usize {
        let n = v.unsigned_abs() as u32 - 1;
        self.code(*book, n);
        *book = value_code(n);
        self.put((v < 0) as u32, 1);
        n as usize
    }
    fn end(self) { if self.n > 0 { self.o.push((self.bits << (8 - self.n)) as u8) } }
}

/// The numbers of one picture in a tile. What comes out may be wrong for a damaged tile: the caller writes it again and compares.
fn read_part(d: &[u8], o: &mut [Block]) -> Option<()> {
    let (n, mut b) = (o.len(), In { d, at: 0 });
    let mut c = b.code(FIRST)?;
    let mut p = (c >> 1) as i32 ^ -((c & 1) as i32);
    o[0][0] = i16::try_from(p).ok()?;
    let mut s = 0;
    for (k, o) in o.iter_mut().enumerate().skip(1) {
        c = b.code(dc_code(k, c))?;
        s ^= (c & 1) as i32;
        let d = (-s ^ c.div_ceil(2) as i32) + s;
        s = (d < 0) as i32;
        p = p.wrapping_add(d);
        o[0] = i16::try_from(p).ok()?;
    }
    let (all, end, (mut value, mut zeros, mut others)) = (64 * n, 8 * d.len(), START);
    let mut at = n;
    while at < all && b.at < end {
        for _ in 0..b.code(others)? {
            o[at % n][SCAN[at / n]] = b.value(&mut value)?.1;
            at += 1;
            if at == all { return Some(()) }
        }
        if b.at >= end || b.peek() == 0 { break }
        let run = b.code(zeros)?;
        zeros = ZEROS[run.min(27) as usize];
        at += run as usize + 1;
        if at >= all { return None }
        let (v, signed) = b.value(&mut value)?;
        others = OTHERS[v.min(14) as usize];
        o[at % n][SCAN[at / n]] = signed;
        at += 1;
    }
    Some(())
}

fn write_part(b: &[Block], o: &mut Vec<u8>) {
    let n = b.len();
    let mut w = Out { o, bits: 0, n: 0 };
    let mut p = b[0][0] as i32;
    w.code(FIRST, (p << 1 ^ p >> 31) as u32);
    let (mut c, mut s) = (0, false);
    for (k, b) in b.iter().enumerate().skip(1) {
        let d = b[0] as i32 - p;
        p = b[0] as i32;
        let book = dc_code(k, c);
        c = if d == 0 { s = false; 0 } else { let minus = d < 0; let c = 2 * d.unsigned_abs() - (minus != s) as u32; s = minus; c };
        w.code(book, c);
    }
    let all = 64 * n;
    let get = |at: usize| b[at % n][SCAN[at / n]];
    let last = (n..all).rev().find(|k| get(*k) != 0).map_or(n, |k| k + 1);
    let (mut value, mut zeros, mut others) = START;
    let mut at = n;
    while at < all {
        let from = at;
        while at < last && get(at) != 0 { at += 1 }
        w.code(others, (at - from) as u32);
        for k in from..at { w.value(&mut value, get(k)); }
        if at == last { break }
        let from = at;
        while get(at) == 0 { at += 1 }
        let run = at - from - 1;
        w.code(zeros, run as u32);
        zeros = ZEROS[run.min(27)];
        others = OTHERS[w.value(&mut value, get(at)).min(14)];
        at += 1;
    }
    w.end();
}

/// What the header of a frame says.
pub struct Layout { across: usize, down: usize, table: usize, tiles: Vec<(usize, usize, usize)> } // column, row, blocks

fn layout(d: &[u8]) -> Option<Layout> {
    let two = |a: usize| Some((*d.get(a)? as usize) << 8 | *d.get(a + 1)? as usize);
    if d.get(4..8)? != b"prrf" || two(8)? < 72 { return None }
    let (w, h, align, table) = (two(16)?, two(18)?, two(78)? >> 1 & 7, 8 + two(8)?);
    if w == 0 || h == 0 || w > 16384 || h > 16384 || align > 4 { return None }
    let (across, down) = (w.div_ceil(16), h.div_ceil(16));
    let mut tiles = Vec::new();
    for y in 0..down {
        let (mut x, mut n) = (0, 1 << align);
        while x < across {
            while across - x < n { n >>= 1 }
            tiles.push((x, y, n));
            x += n;
        }
    }
    Some(Layout { across, down, table, tiles })
}

pub struct Frame { planes: [Vec<Block>; 4], scales: Vec<u8> }

/// Reads a frame. `side` gets all bytes that are not numbers, and `notes` how many of them.
pub fn read(d: &[u8], side: &mut Vec<u8>, notes: &mut Vec<u32>) -> Option<Frame> {
    let l = layout(d)?;
    let mut f = empty_of(&l);
    let mut at = l.table + 2 * l.tiles.len();
    if at > d.len() { return None }
    side.extend_from_slice(&d[..l.table]);
    let (mut odd, mut again) = (Vec::new(), Vec::new());
    for (k, &(x, y, n)) in l.tiles.iter().enumerate() {
        let two = |b: &[u8], a: usize| (b[a] as usize) << 8 | b[a + 1] as usize;
        let size = two(d, l.table + 2 * k);
        let b = d.get(at..at + size)?;
        at += size;
        let done = (|| {
            if size < 8 || b[0] != 64 { return None }
            let sizes = [two(b, 2), two(b, 4), two(b, 6)];
            let last = (size - 8).checked_sub(sizes.iter().sum())?;
            let mut from = 8;
            let mut o = [[[0; 64]; 16]; 4];
            for (c, z) in ORDER.into_iter().zip([sizes[0], sizes[1], sizes[2], last]) {
                let part = &b[from..from + z];
                from += z;
                read_part(part, &mut o[c][..n])?;
                again.clear();
                write_part(&o[c][..n], &mut again);
                if again != part { return None }
            }
            Some(o)
        })();
        match done {
            Some(o) => {
                for (p, o) in f.planes.iter_mut().zip(&o) { p[y * l.across + x..][..n].copy_from_slice(&o[..n]) }
                f.scales[k] = b[1];
            }
            None => {
                odd.push(k as u32);
                side.extend_from_slice(&(size as u16).to_le_bytes());
                side.extend_from_slice(b);
            }
        }
    }
    side.extend_from_slice(&d[at..]);
    notes.extend([l.table as u32, odd.len() as u32]);
    notes.extend(odd);
    notes.push((d.len() - at) as u32);
    Some(f)
}

/// What is needed to put a frame together: its header, and the tiles that are kept as they are.
pub struct Plan { l: Layout, odd: Vec<u32>, tail: usize }

pub fn plan<'a>(side: &[u8], notes: &mut impl Iterator<Item = &'a u32>) -> Option<Plan> {
    let table = *notes.next()? as usize;
    let l = layout(side.get(..table)?)?;
    let n = *notes.next()? as usize;
    if l.table != table || n > l.tiles.len() { return None }
    let odd: Vec<u32> = notes.by_ref().take(n).copied().collect();
    let tail = *notes.next()? as usize;
    (odd.len() == n).then_some(Plan { l, odd, tail })
}

/// Puts a frame together again. Returns the bytes of `side` that were used.
pub fn write(p: &Plan, f: &Frame, side: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    let l = &p.l;
    out.extend_from_slice(side.get(..l.table)?);
    let (mut used, table) = (l.table, out.len());
    out.resize(table + 2 * l.tiles.len(), 0);
    let mut odd = p.odd.iter().peekable();
    for (k, &(x, y, n)) in l.tiles.iter().enumerate() {
        let from = out.len();
        if odd.next_if_eq(&&(k as u32)).is_some() {
            let b = side.get(used..used + 2)?;
            let n = b[0] as usize | (b[1] as usize) << 8;
            out.extend_from_slice(side.get(used + 2..used + 2 + n)?);
            used += 2 + n;
        } else {
            out.extend_from_slice(&[64, f.scales[k], 0, 0, 0, 0, 0, 0]);
            for (j, c) in ORDER.into_iter().enumerate() {
                let a = out.len();
                write_part(&f.planes[c][y * l.across + x..][..n], out);
                let n = u16::try_from(out.len() - a).ok()?.to_be_bytes();
                if j < 3 { out[from + 2 + 2 * j..from + 4 + 2 * j].copy_from_slice(&n) }
            }
        }
        let n = u16::try_from(out.len() - from).ok()?.to_be_bytes();
        out[table + 2 * k..table + 2 * k + 2].copy_from_slice(&n);
    }
    out.extend_from_slice(side.get(used..used + p.tail)?);
    Some(used + p.tail)
}

impl Plan {
    /// For the window: how many blocks wide and high.
    pub fn area(&self) -> (usize, usize) { (self.l.across, self.l.down) }
}

fn empty_of(l: &Layout) -> Frame { Frame { planes: std::array::from_fn(|_| vec![[0; 64]; l.across * l.down]), scales: vec![0; l.tiles.len()] } }
pub fn empty(p: &Plan) -> Frame { empty_of(&p.l) }

const BITS: u32 = 16;

/// What is known of a picture that was coded: how many numbers of each block are not zero, and how far the guess of its mean was off.
#[derive(Default)]
struct Done { counts: Vec<u8>, misses: Vec<i16> }

pub struct Model { m: [Mix8; 3], q: Vec<Prob>, before: Option<(Frame, Vec<u8>)>, done: [Done; 4], quick: bool }

impl Model {
    pub fn new() -> Self { Model { m: std::array::from_fn(|_| Mix8::new(264, BITS, 0.004, 255)), q: vec![NEW; 512], before: None, done: Default::default(), quick: quick() } }

    pub fn code<C: Coder>(&mut self, c: &mut C, t: &Tables, mut f: Frame, p: &Plan) {
        let l = &p.l;
        let before = self.before.take().filter(|b| b.1.len() == l.across * l.down && b.0.scales.len() == f.scales.len());
        // How coarse the numbers of every tile are.
        let mut map = vec![0u8; l.across * l.down];
        let mut last = 0;
        for (scale, &(x, y, n)) in f.scales.iter_mut().zip(&l.tiles) {
            let mut bit = |slot: &mut Prob, b: bool| { let b = c.bit(b, (slot.p as u32).clamp(64, 65472)); slot.update(b, 60); b };
            if !bit(&mut self.q[0], *scale == last) {
                let mut n = 1;
                for k in (0..8).rev() { n = n * 2 | bit(&mut self.q[n], *scale >> k & 1 == 1) as usize }
                last = n as u8;
            }
            *scale = last;
            map[y * l.across + x..][..n].fill(last);
        }
        let olds = std::mem::take(&mut self.done);
        // Both greens first: the others learn most from them.
        for (step, k) in [1, 2, 0, 3].into_iter().enumerate() {
            let [red, green, other, blue] = &mut f.planes;
            let (now, mates): (_, [&[Block]; 2]) = match step { 0 => (green, [&[], &[]]), 1 => (other, [green, &[]]), 2 => (red, [green, other]), _ => (blue, [other, green]) };
            let near = match step { 0 => None, 1 | 2 => Some(1), _ => Some(2) };
            let around = Around { wide: l.across, step, map: &map, mates, mate: near.map(|n| &self.done[n]),
                old: before.as_ref().map(|b| (&b.0.planes[k][..], &olds[k], &b.1[..])) };
            let m = &mut self.m[step.min(2)];
            #[cfg(target_arch = "x86_64")]
            // SAFETY: only after a check of the processor.
            let new = if self.quick { unsafe { quick_plane(m, c, t, now, &around) } } else { plane::<C, false>(m, c, t, now, &around) };
            #[cfg(not(target_arch = "x86_64"))]
            let new = plane::<C, false>(m, c, t, now, &around);
            self.done[k] = new;
        }
        self.before = Some((f, map));
    }
    /// The frame that was coded last.
    pub fn last(&self) -> Option<&Frame> { self.before.as_ref().map(|b| &b.0) }
}

struct Around<'a> { wide: usize, step: usize, map: &'a [u8], mates: [&'a [Block]; 2], mate: Option<&'a Done>, old: Option<(&'a [Block], &'a Done, &'a [u8])> }

#[inline(always)]
fn size(v: i32) -> i32 { 32 - v.unsigned_abs().leading_zeros() as i32 }
#[inline(always)]
fn class(v: i32) -> i32 { if v < 5 { v } else { 3 + size(v) } }
#[inline(always)]
fn fine(v: i32) -> i32 { if v < 8 { v } else { let n = size(v); n * 4 + (v >> (n - 3) & 3) - 8 } }
/// A number from a tile that is coarser or finer.
#[inline(always)]
fn scaled(v: i16, from: u8, to: u8) -> i32 {
    if from == to || from == 0 || to == 0 { return v as i32 }
    let n = v as i32 * from as i32;
    (n + if n < 0 { -(to as i32) / 2 } else { to as i32 / 2 }) / to as i32
}

/// For processors that do eight steps at once.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
unsafe fn quick_plane<C: Coder>(m: &mut Mix8, c: &mut C, t: &Tables, p: &mut [Block], w: &Around) -> Done { plane::<C, true>(m, c, t, p, w) }

#[inline(always)]
fn plane<C: Coder, const AVX: bool>(m: &mut Mix8, c: &mut C, t: &Tables, p: &mut [Block], w: &Around) -> Done {
    const NONE: Block = [0; 64];
    let Around { wide, step, map, .. } = *w;
    let mut done = Done { counts: Vec::with_capacity(p.len()), misses: Vec::with_capacity(p.len()) };
    let show = watch::on();
    let mut paid = if show { c.bits() } else { 0.0 };
    let id = (step == 3) as i32;
    for i in 0..p.len() {
        let (x, y) = (i % wide, i / wide);
        let (rest, now) = p.split_at_mut(i);
        let (b, q) = (&mut now[0], map[i]);
        let (up, uq) = if y > 0 { (&rest[i - wide], map[i - wide]) } else { (&NONE, q) };
        let (left, lq) = if x > 0 { (&rest[i - 1], map[i - 1]) } else { (&NONE, q) };
        let corner = if x > 0 && y > 0 { scaled(rest[i - wide - 1][0], map[i - wide - 1], q) } else { 0 };
        let (old, oq) = w.old.map_or((&NONE, q), |o| (&o.0[i], o.2[i]));
        let mate = w.mates[0].get(i).unwrap_or(&NONE);
        let second = w.mates[1].get(i).unwrap_or(&NONE);
        let (na, nl) = (if y > 0 { done.counts[i - wide] } else { 0 } as i32, if x > 0 { done.counts[i - 1] } else { 0 } as i32);
        let no = w.old.map_or(0, |o| o.1.counts[i]) as i32;
        let (nm, em) = w.mate.map_or((0, 0), |d| (d.counts[i] as i32, d.misses[i] as i32));
        let quality = q as i32;
        // The mean brightness.
        let (a, l, o) = (scaled(up[0], uq, q), scaled(left[0], lq, q), scaled(old[0], oq, q));
        let plain = if y == 0 { l } else if x == 0 { a } else if corner >= a.max(l) { a.min(l) } else if corner <= a.min(l) { a.max(l) } else { a + l - corner };
        let rough = (a - corner).abs() + (l - corner).abs();
        let (moved, mut guess) = if let Some((b, _, map)) = w.old {
            let r = if x > 0 { l - scaled(b[i - 1][0], map[i - 1], q) } else { 0 };
            let u = if y > 0 { a - scaled(b[i - wide][0], map[i - wide], q) } else { 0 };
            let moved = r.abs() + u.abs();
            (moved, if moved < rough { o + (r + u) / 2 } else { plain })
        } else { (999, plain) };
        guess += em / 2;
        let e = b[0] as i32 - guess;
        let at = m.place([hash([10, size(rough)]), hash([11, size(moved)]), hash([12, size(rough), size(moved)]), hash([13, quality, id]), hash([14, size(o - plain), size(rough)]), hash([15, size(em), size(rough.min(moved))]), hash([16, size(em), id]), hash([17, x as i32 / 8, y as i32 / 8])]);
        let v = m.number::<C, AVX>(c, t, 1, &at, e.unsigned_abs());
        let mut e = v as i32;
        if v > 0 {
            let s = em.signum() * size(em);
            let at = m.place([hash([20, (o - guess).signum()]), hash([21, (plain - guess).signum()]), 17, hash([22, (a - guess).signum(), (l - guess).signum()]), 19, hash([23, s]), hash([24, s, size(e)]), hash([25, (o - guess).signum(), (plain - guess).signum(), em.signum()])]);
            if m.bit::<C, AVX>(c, t, 2, &at, 0, b[0] as i32 - guess < 0) { e = -e }
        }
        let mean = (guess + e) as i16;
        done.misses.push((mean as i32 - guess + em / 2).clamp(-9999, 9999) as i16);
        // How many other numbers are not zero.
        let count = b[1..].iter().filter(|v| **v != 0).count() as i32;
        let around = if x == 0 { na * 2 } else if y == 0 { nl * 2 } else { na + nl };
        let hashes = [hash([30, around / 3]), hash([31, no, id]), hash([32, around / 8, no / 3]), hash([33, na / 3, nl / 3]), hash([34, quality, around / 6]), hash([35, nm, id]), hash([36, nm / 2, (around + no) / 6]), hash([37, no / 2, around / 4])];
        let at = m.place(hashes);
        let mut n = 1usize;
        for k in (2..6).rev() { n = n * 2 | m.bit::<C, AVX>(c, t, 3, &at, n, count >> k & 1 == 1) as usize }
        let at = m.place(hashes.map(|h| h ^ (n as u32).wrapping_mul(0x2545F491)));
        let mut low = 1usize;
        for k in (0..2).rev() { low = low * 2 | m.bit::<C, AVX>(c, t, 4, &at, low, count >> k & 1 == 1) as usize }
        let count = ((n & 15) << 2 | low & 3) as i32;
        done.counts.push(count as u8);
        // From the finest detail to the coarsest.
        let source = *b;
        *b = NONE;
        b[0] = mean;
        let (mut rest, mut sum) = (count, 0);
        for j in (1..64).rev() {
            if rest == 0 { break }
            let k = SCAN[j];
            let (kx, ky) = (k & 7, k >> 3);
            let big = |b: &Block, k: usize| (b[k] as i32).abs();
            let near = scaled(up[k], uq, q).abs() + scaled(left[k], lq, q).abs();
            let was = scaled(old[k], oq, q);
            let then = was.abs();
            let mut inner = 0;
            if kx < 7 { inner += big(b, k + 1) * 2 }
            if ky < 7 { inner += big(b, k + 8) * 2 }
            if kx < 7 && ky < 7 { inner += big(b, k + 9) }
            let dense = rest * 8 / j as i32;
            let place = k as i32;
            let other = big(mate, k) * 2 + big(second, k);
            let (cn, ct, ci, cm) = (class(near), class(then), class(inner), class(other));
            let at = m.place([hash([40, place, cn, ci]), hash([41, place, ct, ci]), hash([42, place, dense, class(sum / 4)]), hash([43, place, ct, dense, cn]), hash([44, fine(near + then + other / 2 + inner / 2), dense]),
                hash([45, place, cm, ci]), hash([46, place, cm, dense, (cn + ct) / 2]), hash([47, place, fine(2 * near + 2 * then + other * 4 / 3 + inner * 2 / 5)])]);
            let v = if rest == j as i32 { // no zero can come any more
                m.number::<C, AVX>(c, t, 8 + j * 4 + 1, &at, (source[k] as i32).unsigned_abs().wrapping_sub(1)).wrapping_add(1)
            } else { m.number::<C, AVX>(c, t, 8 + j * 4 + (near + then + other + inner > 6) as usize * 2, &at, (source[k] as i32).unsigned_abs()) } as i32;
            if v == 0 { continue }
            rest -= 1;
            sum += v;
            let (g, h) = (mate[k] as i32, second[k] as i32);
            let minus = if ky == 0 || kx == 0 || was != 0 || g != 0 || h != 0 {
                let edge = if ky == 0 { left[k].signum() } else if kx == 0 { up[k].signum() } else { 0 } as i32;
                let at = m.place([hash([50, place, was.clamp(-3, 3)]), hash([51, place, edge]), hash([52, place, was.signum(), edge]), hash([53, was.clamp(-9, 9), v.min(9)]), hash([54, g.clamp(-9, 9), h.clamp(-9, 9)]),
                    hash([55, place, g.clamp(-3, 3), h.clamp(-3, 3)]), hash([56, g.clamp(-5, 5), was.clamp(-2, 2), v.min(5)]), hash([57, place, g.signum(), h.signum(), was.signum()])]);
                m.bit::<C, AVX>(c, t, 5 + (was != 0) as usize, &at, 0, source[k] < 0)
            } else { c.uniform((source[k] < 0) as u32, 2) == 1 };
            b[k] = if minus { -v } else { v } as i16;
        }
        if show {
            let light = |v: i32| (v * quality.max(1)) as f32;
            let bits = c.bits() - paid;
            paid = c.bits();
            // The picture shows the first green; the others only add the space that they need.
            if step > 0 { watch::block(x, y, 1, 1, 1, 0.0, 0.0, bits) } else {
                watch::block(x, y, 1, 1, 0, light(mean as i32), light(guess), bits);
                if x + 1 == wide { watch::row(y, y + 1) }
                let then = moved < rough;
                if watch::wants_cell(x, y) { watch::look(x * 8, y * 8, light(guess), light(mean as i32), bits, &[(0, -1), (1, 0), (1, -1), (0, 0)], &if then { [0.0, 0.0, 0.0, 1.0] } else { [1.0, 1.0, -1.0, 0.0] }, &[light(l), light(a), light(corner), light(o)]) }
            }
        }
    }
    done
}
