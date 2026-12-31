//! Apple ProRes: undoes the last step of the format (its own number codes) and predicts the same numbers from their
//! neighbours and the frame before. The frames are rebuilt to the last bit.
use crate::{tides, watch, coder::*, mix::*};

pub type Block = [i16; 64]; // rows of 8

const SCAN: [usize; 64] = [0, 1, 8, 9, 2, 3, 10, 11, 16, 17, 24, 25, 18, 19, 26, 27, 4, 5, 12, 20, 13, 6, 7, 14, 21, 28, 29, 22, 15, 23, 30, 31, 32, 33, 40, 48, 41, 34, 35, 42,
    49, 56, 57, 50, 43, 36, 37, 44, 51, 58, 59, 52, 45, 38, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];
const FIRST: u32 = 0xB8;
const DC: [u32; 7] = [0x04, 0x28, 0x28, 0x4D, 0x4D, 0x70, 0x70];
const RUN: [u32; 16] = [0x06, 0x06, 0x05, 0x05, 0x04, 0x29, 0x29, 0x29, 0x29, 0x28, 0x28, 0x28, 0x28, 0x28, 0x28, 0x4C];
const LEVEL: [u32; 10] = [0x04, 0x0A, 0x05, 0x06, 0x04, 0x28, 0x28, 0x28, 0x28, 0x4C];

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
        let (switch, rice, exp) = (book & 3, book >> 5, book >> 2 & 7);
        let v = self.peek();
        let q = v.leading_zeros();
        if q > switch {
            let n = exp + 2 * q - switch;
            if n > 48 { return None }
            self.at += n as usize;
            Some(((v >> (64 - n)) as u32).wrapping_sub(1 << exp).wrapping_add((switch + 1) << rice))
        } else {
            self.at += (q + 1 + rice) as usize;
            Some(q << rice | if rice > 0 { (v << (q + 1) >> (64 - rice)) as u32 } else { 0 })
        }
    }
}

struct Out<'a> { o: &'a mut Vec<u8>, bits: u64, n: u32 }

impl Out<'_> {
    #[inline(always)]
    fn put(&mut self, v: u32, n: u32) {
        self.bits = self.bits << n | v as u64;
        self.n += n;
        if self.n >= 32 { self.n -= 32; self.o.extend_from_slice(&((self.bits >> self.n) as u32).to_be_bytes()) }
    }
    #[inline(always)]
    fn code(&mut self, book: u32, v: u32) {
        let (switch, rice, exp) = (book & 3, book >> 5, book >> 2 & 7);
        let limit = (switch + 1) << rice;
        if v < limit { return self.put(1 << rice | v & ((1 << rice) - 1), (v >> rice) + 1 + rice) }
        let v = v - limit + (1 << exp);
        let l = 32 - v.leading_zeros();
        self.put(0, l - exp + switch);
        self.put(v, l);
    }
    fn end(mut self) {
        while self.n >= 8 { self.n -= 8; self.o.push((self.bits >> self.n) as u8) }
        if self.n > 0 { self.o.push((self.bits << (8 - self.n)) as u8) }
    }
}

/// The numbers of one plane of a slice.
fn read_plane(d: &[u8], o: &mut [Block]) -> Option<()> {
    let n = o.len();
    if d.is_empty() { return None }
    let mut b = In { d, at: 0 };
    let end = d.len() * 8;
    let mut c = b.code(FIRST)?;
    let mut p = (c >> 1) as i32 ^ -((c & 1) as i32);
    o[0][0] = i16::try_from(p).ok()?;
    c = 5;
    let mut s = 0;
    for o in &mut o[1..] {
        c = b.code(DC[c.min(6) as usize])?;
        if c > 0 { s ^= -((c & 1) as i32) } else { s = 0 }
        p = p.wrapping_add(((c.wrapping_add(1) >> 1) as i32 ^ s) - s);
        o[0] = i16::try_from(p).ok()?;
    }
    let (mut run, mut level, mut pos) = (4u32, 2u32, n - 1);
    loop {
        if b.at > end { return None }
        let left = end - b.at;
        if left == 0 || left < 32 && b.peek() >> 32 == 0 { return Some(()) }
        run = b.code(RUN[run.min(15) as usize])?;
        pos += run as usize + 1;
        if pos >= 64 * n { return None }
        level = b.code(LEVEL[level.min(9) as usize])?.checked_add(1)?;
        let minus = b.peek() >> 63 == 1;
        b.at += 1;
        let v = i16::try_from(level).ok()?;
        o[pos % n][SCAN[pos / n]] = if minus { -v } else { v };
    }
}

fn write_plane(b: &[Block], o: &mut Vec<u8>) {
    let mut w = Out { o, bits: 0, n: 0 };
    let mut p = b[0][0] as i32;
    w.code(FIRST, (p << 1 ^ p >> 31) as u32);
    let (mut c, mut s) = (5u32, false);
    for b in &b[1..] {
        let d = b[0] as i32 - p;
        p = b[0] as i32;
        let book = DC[c.min(6) as usize];
        c = if d == 0 { s = false; 0 } else { let minus = d < 0; let c = 2 * d.unsigned_abs() - (minus != s) as u32; s = minus; c };
        w.code(book, c);
    }
    let (mut run, mut level, mut zeros) = (4u32, 2u32, 0u32);
    for k in &SCAN[1..] {
        for b in b {
            let v = b[*k];
            if v == 0 { zeros += 1; continue }
            w.code(RUN[run.min(15) as usize], zeros);
            run = zeros;
            zeros = 0;
            let old = level;
            level = v.unsigned_abs() as u32;
            w.code(LEVEL[old.min(9) as usize], level - 1);
            w.put((v < 0) as u32, 1);
        }
    }
    w.end();
}

/// What the headers of a frame say.
struct Layout { across: usize, down: usize, full: bool, alpha: bool, table: usize, slices: Vec<(usize, usize, usize)> } // column, row, macroblocks

fn layout(d: &[u8]) -> Option<Layout> {
    let two = |a: usize| Some((*d.get(a)? as usize) << 8 | *d.get(a + 1)? as usize);
    if d.get(4..8)? != b"icpf" || two(8)? < 20 { return None }
    let (w, h, kind) = (two(16)?, two(18)?, *d.get(20)?);
    if w == 0 || h == 0 || w > 8192 || h > 8192 || kind >> 2 & 3 != 0 || kind >> 6 < 2 { return None } // interlaced video is left to other methods
    let pic = 8 + two(8)?;
    let (count, size) = (two(pic + 5)?, *d.get(pic + 7)? >> 4);
    let table = pic + (*d.get(pic)? >> 3) as usize;
    let (across, down) = (w.div_ceil(16), h.div_ceil(16));
    if size > 3 || table < pic + 8 { return None }
    let mut slices = Vec::new();
    for y in 0..down {
        let (mut x, mut n) = (0, 1usize << size);
        while x < across {
            while across - x < n { n >>= 1 }
            slices.push((x, y, n));
            x += n;
        }
    }
    (slices.len() == count).then_some(Layout { across, down, full: kind >> 6 == 3, alpha: d.get(25)? & 15 != 0, table, slices })
}

impl Layout {
    fn wide(&self, plane: usize) -> usize { self.across * if plane == 0 || self.full { 2 } else { 1 } }
    fn per(&self, plane: usize) -> usize { if plane == 0 || self.full { 4 } else { 2 } }
    /// The place of block i of a slice in its plane.
    fn place(&self, plane: usize, s: (usize, usize, usize), i: usize) -> usize {
        let per = self.per(plane);
        let (m, j) = (i / per, i % per);
        let (x, y) = if per == 2 { (0, j) } else if plane == 0 { (j & 1, j >> 1) } else { (j >> 1, j & 1) };
        (s.1 * 2 + y) * self.wide(plane) + (s.0 + m) * per / 2 + x
    }
}

pub struct Frame { planes: [Vec<Block>; 3], quality: Vec<u8> }

/// Reads a frame. `side` gets all bytes that are not numbers, and `notes` how many of them.
/// `sure`: writes every slice again, to see if that gives the same. Without it, somebody else must compare the whole frame.
pub fn read(d: &[u8], side: &mut Vec<u8>, notes: &mut Vec<u32>, sure: bool) -> Option<Frame> {
    let l = layout(d)?;
    let start = l.table + 2 * l.slices.len();
    side.extend_from_slice(d.get(..l.table)?);
    let mut f = Frame { planes: std::array::from_fn(|k| vec![[0; 64]; l.wide(k) * l.down * 2]), quality: vec![0; l.slices.len()] };
    let mut at = start;
    notes.push(l.table as u32);
    let place = notes.len();
    notes.push(0);
    let mut odd = Vec::new();
    let mut again = Vec::new();
    for (k, &s) in l.slices.iter().enumerate() {
        let size = (*d.get(l.table + 2 * k)? as usize) << 8 | *d.get(l.table + 2 * k + 1)? as usize;
        let b = d.get(at..at + size)?;
        at += size;
        let done = (|| {
            let two = |a: usize| Some((*b.get(a)? as usize) << 8 | *b.get(a + 1)? as usize);
            let head = (*b.first()? >> 3) as usize;
            if b[0] & 7 != 0 || head != 6 && head != 8 || l.alpha && head != 8 { return None }
            let (y, u) = (two(2)?, two(4)?);
            let v = if head == 8 { two(6)? } else { size.checked_sub(6 + y + u)? };
            let mut from = head;
            let mut blocks = Vec::new();
            for (p, n) in [y, u, v].into_iter().enumerate() {
                let mut o = vec![[0; 64]; s.2 * l.per(p)];
                read_plane(b.get(from..from + n)?, &mut o)?;
                if sure {
                    again.clear();
                    write_plane(&o, &mut again);
                    if again != b[from..from + n] { return None }
                }
                from += n;
                blocks.push(o);
            }
            if from != size && !l.alpha { return None }
            Some((blocks, from, head))
        })();
        match done {
            Some((blocks, from, head)) => {
                for (p, o) in blocks.into_iter().enumerate() { for (i, o) in o.into_iter().enumerate() { f.planes[p][l.place(p, s, i)] = o } }
                f.quality[k] = b[1];
                if notes[place] == 0 { notes[place] = head as u32 }
                if notes[place] != head as u32 { return None }
                if l.alpha { notes.push((size - from) as u32); side.extend_from_slice(&b[from..]) }
            }
            None => {
                odd.push(k as u32);
                if l.alpha { notes.push(size as u32) } else { side.extend_from_slice(&(size as u16).to_le_bytes()) }
                side.extend_from_slice(b);
            }
        }
    }
    side.extend_from_slice(&d[at..]);
    notes.push(odd.len() as u32);
    notes.extend(odd);
    notes.push((d.len() - at) as u32);
    Some(f)
}

/// How tides.rs keeps the frames of this kind. None if they are too small for it.
pub fn tides(p: &Plan) -> Option<tides::Layout> {
    tides::Layout::new(tides::Shape { side: 8, wide: (0..3).map(|k| p.l.wide(k)).collect(), high: p.l.down * 2 }, &SCAN.map(|k| ((k % 8) as u8, (k / 8) as u8)))
}

/// Gives the blocks a frame of tides.rs, or takes them back from there.
fn swap(t: &tides::Layout, f: &mut Frame, o: &mut tides::Frame, back: bool) {
    for (p, blocks) in f.planes.iter_mut().enumerate() {
        let (w, s) = (t.shape.wide[p], t.stride[p]);
        for (b, block) in blocks.iter_mut().enumerate() {
            let (x, y) = (b % w, b / w);
            let at = t.place(p, y, (x + y) & 1) + x / 2;
            let mean = &mut o.mean[t.mean[p] + b];
            let v = &mut o.v[at..at + 63 * s + 1];
            if back { block[0] = *mean as i16; for j in 1..64 { block[SCAN[j]] = v[j * s] } } else { *mean = block[0] as i32; for j in 1..64 { v[j * s] = block[SCAN[j]] } }
        }
    }
}

/// The quality of every block, from that of the slices.
pub fn spread(p: &Plan, t: &tides::Layout, quality: &[u8], o: &mut tides::Frame) {
    let l = &p.l;
    for (s, q) in l.slices.iter().zip(quality) {
        for k in 0..3 {
            let n = l.wide(k) / l.across;
            for y in s.1 * 2..s.1 * 2 + 2 { o.quality[t.mean[k] + y * l.wide(k) + s.0 * n..][..s.2 * n].fill(*q) }
        }
    }
}
pub fn slices(p: &Plan) -> usize { p.l.slices.len() }

/// A frame for tides.rs. `side` gets the quality of the slices.
pub fn to_tides(p: &Plan, t: &tides::Layout, mut f: Frame, side: &mut Vec<u8>) -> tides::Frame {
    let mut o = t.empty();
    swap(t, &mut f, &mut o, false);
    spread(p, t, &f.quality, &mut o);
    side.extend_from_slice(&f.quality);
    t.all_edges(&mut o);
    o
}
pub fn from_tides(p: &Plan, t: &tides::Layout, o: &mut tides::Frame, quality: &[u8]) -> Frame {
    let mut f = empty(p);
    f.quality.copy_from_slice(quality);
    swap(t, &mut f, o, true);
    f
}

/// What is needed to put a frame together: its headers, the bytes after the numbers (alpha), and the slices that are kept as they are.
pub struct Plan { l: Layout, head: usize, sizes: Vec<u32>, odd: Vec<u32>, tail: usize }

pub fn plan<'a>(side: &[u8], notes: &mut impl Iterator<Item = &'a u32>) -> Option<(usize, Plan)> {
    let table = *notes.next()? as usize;
    let head = *notes.next()? as usize;
    let l = layout(side.get(..table)?)?;
    if l.table != table { return None }
    let count = if l.alpha { l.slices.len() } else { 0 };
    let sizes: Vec<u32> = notes.by_ref().take(count).copied().collect();
    let n = *notes.next()? as usize;
    if n > l.slices.len() || sizes.len() != count { return None }
    let odd: Vec<u32> = notes.by_ref().take(n).copied().collect();
    let tail = *notes.next()? as usize;
    (odd.len() == n).then_some((table, Plan { l, head, sizes, odd, tail }))
}

/// Puts a frame together again. Returns the bytes of `side` that were used.
pub fn write(p: &Plan, f: &Frame, side: &[u8], out: &mut Vec<u8>) -> Option<usize> {
    let l = &p.l;
    out.extend_from_slice(side.get(..l.table)?);
    let mut used = l.table;
    let table = out.len();
    out.resize(table + 2 * l.slices.len(), 0);
    let mut blocks = Vec::new();
    let mut odd = p.odd.iter().peekable();
    let mut sizes = p.sizes.iter();
    for (k, &s) in l.slices.iter().enumerate() {
        let from = out.len();
        let extra = if l.alpha { *sizes.next()? as usize } else { 0 };
        if odd.peek() == Some(&&(k as u32)) {
            odd.next();
            let n = if l.alpha { extra } else { let b = side.get(used..used + 2)?; b[0] as usize | (b[1] as usize) << 8 };
            if !l.alpha { used += 2 }
            out.extend_from_slice(side.get(used..used + n)?);
            used += n;
        } else {
            out.extend_from_slice(&[(p.head << 3) as u8, f.quality[k], 0, 0, 0, 0]);
            if p.head == 8 { out.extend_from_slice(&[0, 0]) }
            for c in 0..3 {
                blocks.clear();
                blocks.extend((0..s.2 * l.per(c)).map(|i| f.planes[c][l.place(c, s, i)]));
                let a = out.len();
                write_plane(&blocks, out);
                let n = u16::try_from(out.len() - a).ok()?.to_be_bytes();
                if c < 2 || p.head == 8 { out[from + 2 + 2 * c..from + 4 + 2 * c].copy_from_slice(&n) }
            }
            if l.alpha { out.extend_from_slice(side.get(used..used + extra)?); used += extra }
        }
        let n = u16::try_from(out.len() - from).ok()?.to_be_bytes();
        out[table + 2 * k..table + 2 * k + 2].copy_from_slice(&n);
    }
    out.extend_from_slice(side.get(used..used + p.tail)?);
    Some(used + p.tail)
}

/// How many bytes of `side` will `write` use?
pub fn used(p: &Plan, side: &[u8]) -> Option<usize> {
    let mut used = p.l.table;
    if p.l.alpha { used += p.sizes.iter().map(|n| *n as usize).sum::<usize>() } else { for _ in &p.odd { let b = side.get(used..used + 2)?; used += 2 + (b[0] as usize | (b[1] as usize) << 8) } }
    Some(used + p.tail)
}

impl Plan {
    /// For the window: how many blocks wide and high.
    pub fn area(&self) -> (usize, usize) { (self.l.across * 2, self.l.down * 2) }
}

pub fn empty(p: &Plan) -> Frame { Frame { planes: std::array::from_fn(|k| vec![[0; 64]; p.l.wide(k) * p.l.down * 2]), quality: vec![0; p.l.slices.len()] } }

pub struct Model { m: [Mix<5>; 2], q: Vec<Prob>, before: Option<Frame>, counts: Vec<u8>, old_counts: Vec<u8> }

impl Model {
    pub fn new() -> Self { Model { m: std::array::from_fn(|_| Mix::new(512)), q: vec![NEW; 512], before: None, counts: Vec::new(), old_counts: Vec::new() } }

    pub fn code<C: Coder>(&mut self, c: &mut C, t: &Tables, mut f: Frame, p: &Plan) {
        let l = &p.l;
        let before = self.before.take().filter(|b| (0..3).all(|k| b.planes[k].len() == f.planes[k].len()) && b.quality.len() == f.quality.len());
        // The quality of the slices.
        let mut map = vec![0u8; l.across * l.down];
        let mut last = 0;
        for (k, s) in l.slices.iter().enumerate() {
            let q = f.quality[k];
            let mut bit = |slot: &mut Prob, b: bool| { let b = c.bit(b, (slot.p as u32).clamp(64, 65472)); slot.update(b, 60); b };
            let v = if bit(&mut self.q[0], q == last) { last } else {
                let mut n = 1;
                for k in (0..8).rev() { n = n * 2 | bit(&mut self.q[n], q >> k & 1 == 1) as usize }
                n as u8
            };
            f.quality[k] = v;
            last = v;
            map[s.1 * l.across + s.0..][..s.2].fill(v);
        }
        let mut first = 0;
        std::mem::swap(&mut self.counts, &mut self.old_counts);
        self.counts.clear();
        for k in 0..3 {
            let wide = l.wide(k);
            let m = &mut self.m[(k > 0) as usize];
            let n = f.planes[k].len();
            let old_counts = self.old_counts.get(first..first + n).filter(|_| before.is_some());
            plane(m, c, t, &mut f.planes[k], before.as_ref().map(|b| &b.planes[k][..]), old_counts.unwrap_or(&[]), &mut self.counts, wide, wide / l.across, &map, k as i32);
            first += n;
        }
        self.before = Some(f);
    }
    /// The frame that was coded last.
    pub fn last(&self) -> Option<&Frame> { self.before.as_ref() }
}

#[inline(always)]
fn size(v: i32) -> i32 { 32 - v.unsigned_abs().leading_zeros() as i32 }
#[inline(always)]
fn class(v: i32) -> i32 { if v < 5 { v } else { 3 + size(v) } }

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn plane<C: Coder>(m: &mut Mix<5>, c: &mut C, t: &Tables, p: &mut [Block], before: Option<&[Block]>, old_counts: &[u8], counts: &mut Vec<u8>, wide: usize, step: usize, map: &[u8], id: i32) {
    const NONE: Block = [0; 64];
    let base = counts.len();
    let mut still = vec![false; p.len()];
    let show = watch::on();
    let (part, spread) = (id as usize, if step == 1 { 2 } else { 1 });
    let mut paid = if show { c.bits() } else { 0.0 };
    let id = (id == 2) as i32;
    for i in 0..p.len() {
        let (x, y) = (i % wide, i / wide);
        let (rest, now) = p.split_at_mut(i);
        let b = &mut now[0];
        let up = if y > 0 { &rest[i - wide] } else { &NONE };
        let left = if x > 0 { &rest[i - 1] } else { &NONE };
        let corner = if x > 0 && y > 0 { rest[i - wide - 1][0] } else { 0 } as i32;
        let old = before.map_or(&NONE, |b| &b[i]);
        let (na, nl) = (if y > 0 { counts[base + i - wide] } else { 0 } as i32, if x > 0 { counts[base + i - 1] } else { 0 } as i32);
        let no = old_counts.get(i).copied().unwrap_or(0) as i32;
        let quality = map[(y / 2) * (wide / step) + x / step] as i32;
        if before.is_some() {
            let s = (x > 0 && still[i - 1]) as i32 + (y > 0 && still[i - wide]) as i32 * 2 + (x + 1 < wide && y > 0 && still[i - wide + 1]) as i32 * 4;
            let at = m.place([hash([1, s]), hash([2, s, no / 4]), hash([3, no, id]), hash([4, s, x as i32 / 4]), hash([5, s, quality])]);
            if m.bit(c, t, 0, &at, 0, b == old) {
                *b = *old;
                still[i] = true;
                if show {
                    let (v, bits) = ((old[0] as i32 * quality.max(1)) as f32, c.bits() - paid);
                    paid = c.bits();
                    watch::block(x * spread, y, spread, 1, part, v, v, bits);
                    if part == 0 && x + 1 == wide { watch::row(y, y + 1) }
                }
                counts.push(no as u8);
                continue;
            }
        }
        let light = |v: i32| (v * quality.max(1)) as f32;
        // The mean brightness.
        let (a, l, o) = (up[0] as i32, left[0] as i32, old[0] as i32);
        let plain = if y == 0 { l } else if x == 0 { a } else if corner >= a.max(l) { a.min(l) } else if corner <= a.min(l) { a.max(l) } else { a + l - corner };
        let rough = (a - corner).abs() + (l - corner).abs();
        let (moved, guess) = if let Some(b) = before {
            let r = if x > 0 { l - b[i - 1][0] as i32 } else { 0 };
            let u = if y > 0 { a - b[i - wide][0] as i32 } else { 0 };
            let moved = r.abs() + u.abs();
            (moved, if moved < rough { o + (r + u) / 2 } else { plain })
        } else { (999, plain) };
        let e = b[0] as i32 - guess;
        let at = m.place([hash([10, size(rough)]), hash([11, size(moved)]), hash([12, size(rough), size(moved)]), hash([13, quality, id]), hash([14, size(o - plain), size(rough)])]);
        let v = m.number(c, t, 1, &at, e.unsigned_abs());
        let mut e = v as i32;
        if v > 0 {
            let at = m.place([hash([15, (o - guess).signum()]), hash([16, (plain - guess).signum()]), 17, hash([18, (a - guess).signum(), (l - guess).signum()]), 19]);
            if m.bit(c, t, 2, &at, 0, b[0] as i32 - guess < 0) { e = -e }
        }
        let mean = (guess + e) as i16;
        // How many other numbers are not zero.
        let count = b[1..].iter().filter(|v| **v != 0).count() as i32;
        let around = if x == 0 { na * 2 } else if y == 0 { nl * 2 } else { na + nl };
        let hashes = [hash([20, around / 3]), hash([21, no, id]), hash([22, around / 8, no / 3]), hash([23, na / 3, nl / 3]), hash([24, quality, around / 6])];
        let at = m.place(hashes);
        let mut n = 1usize;
        for k in (2..6).rev() { n = n * 2 | m.bit(c, t, 3, &at, n, count >> k & 1 == 1) as usize }
        let at = m.place(hashes.map(|h| h ^ (n as u32).wrapping_mul(0x2545F491)));
        let mut low = 1usize;
        for k in (0..2).rev() { low = low * 2 | m.bit(c, t, 4, &at, low, count >> k & 1 == 1) as usize }
        let count = ((n & 15) << 2 | low & 3) as i32;
        counts.push(count as u8);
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
            let near = big(up, k) + big(left, k);
            let then = big(old, k);
            let mut inner = 0;
            if kx < 7 { inner += big(b, k + 1) * 2 }
            if ky < 7 { inner += big(b, k + 8) * 2 }
            if kx < 7 && ky < 7 { inner += big(b, k + 9) }
            let dense = rest * 8 / j as i32;
            let place = k as i32;
            let (cn, ct, ci) = (class(near), class(then), class(inner));
            let at = m.place([hash([30, place, cn, ci]), hash([31, place, ct, ci]), hash([32, place, dense, class(sum / 4)]), hash([33, place, ct, dense, cn]), hash([34, place, quality, rest.min(12)])]);
            let v = if rest == j as i32 { // no zero can come any more
                m.number(c, t, 8 + j * 4 + 1, &at, (source[k] as i32).unsigned_abs().wrapping_sub(1)).wrapping_add(1)
            } else { m.number(c, t, 8 + j * 4 + (then > 0) as usize * 2, &at, (source[k] as i32).unsigned_abs()) } as i32;
            if v == 0 { continue }
            rest -= 1;
            sum += v;
            let o = old[k] as i32;
            let minus = if ky == 0 || kx == 0 || o != 0 {
                let edge = if ky == 0 { left[k].signum() } else if kx == 0 { up[k].signum() } else { 0 } as i32;
                let at = m.place([hash([40, place, o.clamp(-3, 3)]), hash([41, place, edge]), hash([42, place, o.signum(), edge]), hash([43, o.clamp(-9, 9), v.min(9)]), 44]);
                m.bit(c, t, 5 + (o != 0) as usize, &at, 0, source[k] < 0)
            } else { c.uniform((source[k] < 0) as u32, 2) == 1 };
            b[k] = if minus { -v } else { v } as i16;
        }
        if show {
            let bits = c.bits() - paid;
            paid = c.bits();
            watch::block(x * spread, y, spread, 1, part, light(mean as i32), light(guess), bits);
            if part == 0 {
                if x + 1 == wide { watch::row(y, y + 1) }
                let then = before.is_some() && moved < rough;
                if watch::wants_cell(x, y) { watch::look(x * 8, y * 8, light(guess), light(mean as i32), bits, &[(0, -1), (1, 0), (1, -1), (0, 0)], &if then { [0.0, 0.0, 0.0, 1.0] } else { [1.0, 1.0, -1.0, 0.0] }, &[light(l), light(a), light(corner), light(o)]) }
            }
        }
    }
}

/// A frame for the tests, with made-up numbers. `deep`: 4:4:4 with some bytes of alpha.
#[cfg(test)]
pub fn sample(w: usize, h: usize, seed: u32, deep: bool) -> Vec<u8> {
    let mut d = vec![0u8; 8 + 20 + 8];
    d[4..8].copy_from_slice(b"icpf");
    let mut two = |at: usize, v: usize| d[at..at + 2].copy_from_slice(&(v as u16).to_be_bytes());
    let (across, down) = (w.div_ceil(16), h.div_ceil(16));
    let slices: usize = (0..down).map(|_| (across / 4) + (across % 4).count_ones() as usize).sum();
    two(8, 20);
    two(16, w);
    two(18, h);
    two(28 + 5, slices);
    d[20] = if deep { 0xC0 } else { 0x80 };
    d[25] = deep as u8;
    d[28] = 8 << 3;
    d[28 + 7] = 2 << 4;
    let extra = if deep { 11 } else { 0 };
    let mut notes = vec![36u32, 8];
    if deep { notes.extend(vec![extra as u32; slices]) }
    notes.extend([0, 3]);
    let (_, p) = plan(&d, &mut notes.iter()).unwrap();
    d.extend(vec![0x5A; extra * slices + 3]);
    let mut f = empty(&p);
    let (mut r, mut same) = (seed.wrapping_mul(977) + 1, 5u32);
    let mut next = |fixed: bool, n: u32| { let r = if fixed { &mut same } else { &mut r }; *r = r.wrapping_mul(1664525).wrapping_add(1013904223); (*r >> 8) % n };
    for (k, q) in f.quality.iter_mut().enumerate() { *q = 4 + (k % 3) as u8 + (seed == 2) as u8 }
    for b in f.planes.iter_mut().flatten() {
        b[0] = next(true, 4000) as i16 - 2000 + next(false, 9) as i16;
        for j in 1..64 { let n = 2 + 90 / j as u32; b[j] = (next(true, n) as i16 - (n / 2) as i16) * (1 + (next(true, 200) == 0) as i16 * 90) * (next(false, 9) > 0) as i16 }
    }
    let mut out = Vec::new();
    write(&p, &f, &d, &mut out).unwrap();
    out
}
