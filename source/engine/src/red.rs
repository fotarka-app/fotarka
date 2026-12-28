//! Frames of RED cameras, the kind of KOMODO and V-RAPTOR: blocks of 16 x 16 values with code tables in every frame.
//! Reads the values, predicts them from their neighbours and from the frame before, and writes the same frame again.
//! Worked out from real files; frames that are different in any way are left to the other methods.
use crate::{watch, coder::*, mix::*};

const HEAD: usize = 0x1260;   // everything before the first tile
const PLACE: usize = 0x1010;  // size of the picture
const CODES: usize = 0x121C;  // three code tables
const VALUES: usize = 2048;   // of a part: 8 averages, then 2040 others
const MOST: usize = 40_000;   // tiles

type Lut = Vec<(u8, u8)>;

/// The tables of a frame: for reading, and for writing.
struct Codes { read: [Lut; 3], write: [Vec<(u32, u32)>; 3] }

impl Codes {
    fn new(d: &[u8]) -> Option<Codes> {
        let (mut at, mut read, mut write) = (CODES, [vec![], vec![], vec![]], [vec![], vec![], vec![]]);
        for (k, n) in [7, 18, 9].into_iter().enumerate() {
            let mut lut = vec![(255u8, 1u8); 1024];
            for i in 0..n {
                let c = u16::from_be_bytes([*d.get(at)?, *d.get(at + 1)?]) as usize;
                at += 2;
                let (bits, code) = (c >> 12, c & 4095);
                if !(1..=10).contains(&bits) || code >> bits != 0 { return None }
                for e in &mut lut[code << (10 - bits)..(code + 1) << (10 - bits)] {
                    if e.0 != 255 { return None }
                    *e = (i as u8, bits as u8);
                }
                write[k].push((code as u32, bits as u32));
            }
            read[k] = lut;
        }
        Some(Codes { read, write })
    }
}

struct Bits<'a> { d: &'a [u8], at: usize, end: usize, bits: u64, n: u32 }

impl Bits<'_> {
    /// At least 32 bits are ready after this.
    #[inline(always)]
    fn fill(&mut self) {
        while self.n <= 56 {
            self.bits |= (self.d.get(self.at).copied().unwrap_or(0) as u64) << (56 - self.n);
            self.at += 1;
            self.n += 8;
        }
    }
    #[inline(always)]
    fn used(&self) -> usize { self.at * 8 - self.n as usize }
    #[inline(always)]
    fn get(&mut self, k: u32) -> u32 {
        if k == 0 { return 0 }
        let v = (self.bits >> (64 - k)) as u32;
        self.bits <<= k;
        self.n -= k;
        v
    }
    #[inline(always)]
    fn symbol(&mut self, lut: &Lut) -> usize {
        let (a, n) = lut[(self.bits >> 54) as usize];
        self.bits <<= n;
        self.n -= n as u32;
        a as usize
    }
    /// Zeros before a one, at most 15.
    #[inline(always)]
    fn zeros(&mut self) -> Option<u32> {
        let g = self.bits.leading_zeros();
        if g > 15 { return None }
        self.get(g + 1);
        Some(g)
    }
}

struct Out<'a> { v: &'a mut Vec<u8>, bits: u64, n: u32, all: usize }

impl Out<'_> {
    #[inline(always)]
    fn put(&mut self, v: u32, size: u32) {
        self.bits = self.bits << size | v as u64;
        self.n += size;
        self.all += size as usize;
        while self.n >= 8 { self.n -= 8; self.v.push((self.bits >> self.n) as u8) }
    }
    /// `g` zeros, a one, then `k` bits of `v`.
    #[inline(always)]
    fn far(&mut self, g: u32, v: u32, k: u32) { self.put(1, g + 1); self.put(v & ((1 << k) - 1), k) }
}

/// Reads one part. Returns how many values it has, and whether a run of zeros was announced at the end.
fn read_part(d: &[u8], bits: usize, codes: &Codes, v: &mut [i16; VALUES]) -> Option<(usize, bool)> {
    let mut b = Bits { d, at: 0, end: bits, bits: 0, n: 0 };
    let [first, sizes, runs] = &codes.read;
    for x in 0..8 {
        b.fill();
        let a = b.symbol(first);
        if a > 6 { return None }
        let g = b.zeros()?;
        b.fill();
        let m = match a {
            6 => { if g > 5 { return None } 512 + (((1 << g) - 1) << 7) + b.get(7 + g) }
            _ => { if g > 3 { return None } let k = a.max(1) as u32 + 1; (if a == 0 { 0 } else { 4 << k }) + (g << k) + b.get(k) }
        } as i16;
        v[x] = if m != 0 && b.get(1) == 1 { -m } else { m };
    }
    let (mut at, mut run) = (8, false);
    fn far(b: &mut Bits, class: usize) -> Option<u32> {
        let g = b.zeros()?;
        b.fill();
        if class == 8 { if g > 8 { return None } Some(64 + (((1 << g) - 1) << 4) + b.get(4 + g)) } else { if g > 3 { return None } let k = class as u32 - 4; Some((4 << k) + (g << k) + b.get(k)) }
    }
    while b.used() < b.end {
        b.fill();
        let a = b.symbol(if run { runs } else { sizes });
        if a == 255 || at >= VALUES { return None }
        if run {
            at += 1 + if a < 4 { a } else { far(&mut b, a)? as usize };
            run = false;
        } else {
            let c = a % 9;
            let m = 1 + if c < 4 { c as u32 } else { far(&mut b, c)? } as i16;
            v[at] = if b.get(1) == 1 { -m } else { m };
            at += 1;
            run = a >= 9;
        }
    }
    (b.used() == b.end && at <= VALUES).then_some((at, run))
}

/// Writes one part, and returns its size in bits.
fn write_part(v: &[i16; VALUES], count: usize, run: bool, codes: &Codes, out: &mut Vec<u8>) -> usize {
    let mut o = Out { v: out, bits: 0, n: 0, all: 0 };
    let [first, sizes, runs] = &codes.write;
    for &x in &v[..8] {
        let m = x.unsigned_abs() as u32;
        if m < 32 {
            let a = (m >= 16) as usize;
            o.put(first[a].0, first[a].1);
            o.far(m >> 2 & 3, m, 2);
        } else if m < 512 {
            let k = 29 - m.leading_zeros();
            o.put(first[k as usize - 1].0, first[k as usize - 1].1);
            o.far(m >> k & 3, m, k);
        } else {
            let r = m - 512 + 128;
            let g = 24 - r.leading_zeros();
            o.put(first[6].0, first[6].1);
            o.far(g, r, 7 + g);
        }
        if m != 0 { o.put((x < 0) as u32, 1) }
    }
    #[inline(always)]
    fn coded(o: &mut Out, table: &[(u32, u32)], add: usize, m: u32) {
        if m < 4 { let c = table[m as usize + add]; return o.put(c.0, c.1) }
        if m < 64 {
            let k = 29 - m.leading_zeros();
            let c = table[4 + k as usize + add];
            o.put(c.0, c.1);
            return o.far(m >> k & 3, m, k);
        }
        let r = m - 64 + 16;
        let g = 27 - r.leading_zeros();
        let c = table[8 + add];
        o.put(c.0, c.1);
        o.far(g, r, 4 + g);
    }
    let mut at = 8;
    while at < count {
        if v[at] == 0 {
            let from = at;
            while at < count && v[at] == 0 { at += 1 }
            coded(&mut o, runs, 0, (at - from - 1) as u32);
        } else {
            let zero = if at + 1 < count { v[at + 1] == 0 } else { run };
            coded(&mut o, sizes, if zero { 9 } else { 0 }, v[at].unsigned_abs() as u32 - 1);
            o.put((v[at] < 0) as u32, 1);
            at += 1;
        }
    }
    let all = o.all;
    let k = (8 - o.n % 8) % 8;
    o.put(0, k);
    all
}

/// The numbers of a frame, part by part and in the order of the file: number k of all 8 blocks, then number k + 1.
/// `around` has the sizes of the values, smoothed with those of the neighbours in their block.
pub struct Frame { across: usize, quality: Vec<u8>, known: Vec<bool>, v: Vec<[i16; VALUES]>, around: Vec<[u16; VALUES]> }

/// The size of the picture in tiles: across, and all.
fn shape(d: &[u8]) -> Option<(usize, usize)> {
    let h = d.get(PLACE..HEAD)?;
    let two = |k: usize| (h[k] as usize) << 8 | h[k + 1] as usize;
    if h[0] != 1 || h[1] != 3 || two(6) != VALUES || two(10) != 0 { return None }
    let (width, height, tiles) = (two(2), two(4), two(8));
    let across = width / 128;
    (across > 0 && width % 128 == 0 && tiles == across * height.div_ceil(16) && tiles <= MOST).then_some((across, tiles))
}

fn number(d: &[u8], at: usize, n: usize) -> Option<usize> { Some(d.get(at..at + n)?.iter().fold(0, |v, &b| v << 8 | b as usize)) }

/// Is this the start of a packet, and how long is it?
pub fn packet(d: &[u8]) -> Option<(usize, bool)> {
    let n = number(d, 0, 4)?;
    (d.get(4..6)? == b"RD" && n >= 8).then_some((n, d.get(4..8)? == b"RDI\x01"))
}

/// Reads a frame, and adds to `side` what the values don't explain. None if anything is unusual.
pub fn read(d: &[u8], side: &mut Vec<u8>) -> Option<Frame> {
    let (across, tiles) = shape(d)?;
    let codes = Codes::new(d)?;
    let mut f = Frame { across, quality: Vec::with_capacity(tiles), known: Vec::with_capacity(tiles * 4), v: vec![[0; VALUES]; tiles * 4], around: Vec::new() };
    let (mut at, mut ends, mut plain, mut again) = (HEAD, Vec::with_capacity(tiles * 8), Vec::new(), Vec::new());
    let mut v = [0i16; VALUES];
    let mut odd = 0;
    for tile in 0..tiles {
        f.quality.push(*d.get(at)?);
        let lengths: [usize; 4] = [number(d, at + 1, 2)?, number(d, at + 3, 2)?, number(d, at + 5, 2)?, number(d, at + 7, 2)?];
        at += 9;
        for (part, bits) in lengths.into_iter().enumerate() {
            let b = d.get(at..at + bits.div_ceil(8))?;
            at += b.len();
            v.fill(0);
            again.clear();
            let end = read_part(b, bits, &codes, &mut v).filter(|e| write_part(&v, e.0, e.1, &codes, &mut again) == bits && again == b);
            f.known.push(end.is_some());
            let note = match end { Some((n, run)) => n << 1 | run as usize, None => { odd += 1; plain.extend_from_slice(&(bits as u16).to_le_bytes()); plain.extend_from_slice(b); 0 } };
            ends.push(note as u16);
            if end.is_some() { f.v[tile * 4 + part] = v }
        }
    }
    if odd > tiles { return None } // not what we think it is
    side.extend_from_slice(&d[..HEAD]);
    side.extend_from_slice(&f.quality);
    side.extend(ends.iter().map(|e| *e as u8));
    side.extend(ends.iter().map(|e| (e >> 8) as u8));
    side.extend_from_slice(&plain);
    Some(f).inspect(|_| side.extend_from_slice(&d[at..]))
}

impl Frame {
    /// For the window: how many averages wide and high.
    pub fn area(&self) -> (usize, usize) { (self.across * 8, self.quality.len() / self.across.max(1)) }
}

/// An empty frame for the model to fill, from what `read` left in `side`.
pub fn empty(side: &[u8]) -> Option<Frame> {
    let (across, tiles) = shape(side)?;
    let quality = side.get(HEAD..HEAD + tiles)?.to_vec();
    let (a, b) = (side.get(HEAD + tiles..HEAD + tiles * 5)?, side.get(HEAD + tiles * 5..HEAD + tiles * 9)?);
    Some(Frame { across, quality, known: a.iter().zip(b).map(|(a, b)| *a > 0 || *b > 0).collect(), v: vec![[0; VALUES]; tiles * 4], around: Vec::new() })
}

/// Writes the frame of `size` bytes. Returns how much of `side` was used.
pub fn write(f: &Frame, side: &[u8], size: usize, out: &mut Vec<u8>) -> Option<usize> {
    let tiles = f.quality.len();
    let codes = Codes::new(side)?;
    let end = out.len() + size;
    let mut used = HEAD + tiles * 9;
    out.extend_from_slice(side.get(..HEAD)?);
    for tile in 0..tiles {
        out.push(f.quality[tile]);
        let head = out.len();
        out.extend_from_slice(&[0; 8]);
        for part in 0..4 {
            let p = tile * 4 + part;
            let bits = if f.known[p] {
                let e = side[HEAD + tiles + p] as usize | (side[HEAD + tiles * 5 + p] as usize) << 8;
                if e >> 1 > VALUES || e >> 1 < 8 { return None }
                write_part(&f.v[p], e >> 1, e & 1 == 1, &codes, out)
            } else {
                let b = side.get(used..used + 2)?;
                let bits = u16::from_le_bytes([b[0], b[1]]) as usize;
                out.extend_from_slice(side.get(used + 2..used + 2 + bits.div_ceil(8))?);
                used += 2 + bits.div_ceil(8);
                bits
            };
            if out.len() > end { return None }
            out[head + 2 * part..head + 2 * part + 2].copy_from_slice(&(bits as u16).to_be_bytes());
        }
    }
    let rest = end.checked_sub(out.len())?;
    out.extend_from_slice(side.get(used..used + rest)?);
    Some(used + rest)
}

/// Where the 256 values of a block are: x, y.
const ORDER: [(u8, u8); 256] = {
    let (mut z, mut n, mut d) = ([(0, 0); 256], 0, 0);
    while d < 31 {
        let mut i = 0;
        while i <= d {
            let j = d - i;
            if i < 16 && j < 16 { z[n] = if d % 2 == 1 { (j, i) } else { (i, j) }; n += 1 }
            i += 1;
        }
        d += 1;
    }
    z
};
const INVERSE: [[u8; 16]; 16] = {
    let (mut v, mut k) = ([[0; 16]; 16], 0);
    while k < 256 { v[ORDER[k].1 as usize][ORDER[k].0 as usize] = k as u8; k += 1 }
    v
};

/// For every place: its four neighbours in a block that is complete, and the ones before it in its own block with their weights.
struct Near { four: [u8; 4], own: [(u8, f32); 11] }

fn near() -> Vec<Near> {
    let around: [(i32, i32, f32); 11] = [(1, 0, 2.), (0, 1, 2.), (1, 1, 1.5), (2, 0, 1.), (0, 2, 1.), (2, 1, 0.7), (1, 2, 0.7), (-1, 1, 1.5), (1, -1, 1.5), (-1, 2, 0.8), (2, -1, 0.8)];
    (0..256usize).map(|j| {
        let (x, y) = (ORDER[j].0 as i32, ORDER[j].1 as i32);
        let at = |x: i32, y: i32| if (0..16).contains(&x) && (0..16).contains(&y) && x + y > 0 { Some(INVERSE[y as usize][x as usize]) } else { None };
        let four = [at(x + 1, y), at(x, y + 1), at(x - 1, y), at(x, y - 1)].map(|p| p.unwrap_or(j as u8));
        let found: Vec<(u8, f32)> = around.iter().filter_map(|&(dx, dy, w)| at(x - dx, y - dy).filter(|&p| (p as usize) < j).map(|p| (p, w))).collect();
        let sum: f32 = found.iter().map(|f| f.1).sum();
        let mut own = [(0u8, 0f32); 11];
        for (o, f) in own.iter_mut().zip(&found) { *o = (f.0, f.1 / sum) }
        Near { four, own }
    }).collect()
}

/// A rough logarithm: four steps for every doubling.
#[inline(always)]
fn level(v: f32) -> i32 { ((v + 0.03).to_bits() >> 21) as i32 - 488 }

pub struct Model { sizes: Mix8, signs: Mix8, firsts: Mix8, near: Vec<Near>, last: Option<Frame> }

impl Model {
    pub fn new() -> Self { Model { sizes: Mix8::new(1024, 14, 0.002, 1000), signs: Mix8::new(4, 12, 0.002, 255), firsts: Mix8::new(3, 12, 0.002, 255), near: near(), last: None } }
    pub fn last(&self) -> Option<&Frame> { self.last.as_ref() }

    /// Codes all values of a frame, and keeps it for the next one.
    pub fn code<C: Coder>(&mut self, c: &mut C, t: &Tables, mut f: Frame) {
        #[cfg(target_arch = "x86_64")]
        if quick() {
            #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
            unsafe fn fast<C: Coder>(m: &mut Model, c: &mut C, t: &Tables, f: &mut Frame, old: Option<&Frame>) { m.all::<C, true>(c, t, f, old) }
            let old = self.last.take().filter(|o| o.across == f.across && o.v.len() == f.v.len());
            // SAFETY: the processor was just checked.
            unsafe { fast(self, c, t, &mut f, old.as_ref()) };
            self.last = Some(f);
            return;
        }
        let old = self.last.take().filter(|o| o.across == f.across && o.v.len() == f.v.len());
        self.all::<C, false>(c, t, &mut f, old.as_ref());
        self.last = Some(f);
    }

    #[inline(always)]
    fn all<C: Coder, const AVX: bool>(&mut self, c: &mut C, t: &Tables, f: &mut Frame, old: Option<&Frame>) {
        let tiles = f.quality.len();
        f.around = vec![[0; VALUES]; tiles * 4];
        for tile in 0..tiles {
            for part in 0..4 { if f.known[tile * 4 + part] { self.part::<C, AVX>(c, t, f, old, tile, part) } }
        }
    }

    #[inline(always)]
    fn part<C: Coder, const AVX: bool>(&mut self, c: &mut C, t: &Tables, f: &mut Frame, old: Option<&Frame>, tile: usize, part: usize) {
        let here = tile * 4 + part;
        let q = f.quality[tile] as f32;
        let across = f.across;
        // Everything before this part is finished.
        let (done, rest) = f.v.split_at_mut(here);
        let own = &mut rest[0];
        let sums = &f.around;
        let scale = |q0: u8| q0 as f32 / q * (1.0 / 6.0);
        const NONE: &[i16; VALUES] = &[0; VALUES];
        const NO: &[u16; VALUES] = &[0; VALUES];
        let (left, left_sum, left_scale) = if tile % across > 0 { (&done[here - 4], &sums[here - 4], scale(f.quality[tile - 1])) } else { (NONE, NO, 0.0) };
        let (up, up_sum, up_scale) = if tile >= across { (&done[here - across * 4], &sums[here - across * 4], scale(f.quality[tile - across])) } else { (NONE, NO, 0.0) };
        let (before, before_sum, before_scale) = match old { Some(o) => (&o.v[here], &o.around[here], scale(o.quality[tile])), None => (NONE, NO, 0.0) };
        let show = watch::on();
        let paid = if show { c.bits() } else { 0.0 };
        // The averages.
        let mut last = 0i32;
        let mut guesses = [0i32; 8];
        for b in 0..8 {
            let (u, o) = (up[b] as i32, before[b] as i32);
            let first = (b == 0) as i32;
            let base = if b > 0 { 0 } else if old.is_some() { o } else { u };
            guesses[b] = base;
            let lv = |v: i32| level(v.abs() as f32);
            let p = self.firsts.place([hash([1, first, part as i32]), hash([2, lv(o), first]), hash([3, lv(u), first]), hash([4, lv(last), b as i32]), hash([5, (u - o).abs().min(20), first]), hash([6, lv(o), lv(u), first]), 7, 8]);
            let e = own[b] as i32 - base;
            let m = self.firsts.number::<C, AVX>(c, t, 0, &p, e.unsigned_abs()) as i32;
            let mut e = if C::DECODES { m } else { e };
            if m != 0 {
                let p = self.firsts.place([hash([11, o.signum(), first]), hash([12, u.signum()]), hash([13, o.signum(), u.signum(), last.signum()]), hash([14, o.clamp(-5, 5)]), hash([15, u.clamp(-5, 5)]), 16, hash([17, b as i32]), 18]);
                if self.firsts.bit::<C, AVX>(c, t, 1, &p, 0, e < 0) { e = -m }
            }
            own[b] = (base + e) as i16;
            last = own[b] as i32;
        }
        let (cc, comp) = ((part > 0) as i32, part as i32);
        let qi = (f.quality[tile] as i32) << 2 | comp;
        let mut others = [0f32; VALUES];
        for k in 1..=part { for (o, a) in others.iter_mut().zip(&sums[here - k]) { *o += *a as f32 } }
        let share = if part > 0 { 1.0 / 6.0 / part as f32 } else { 0.0 };
        let other_weight = [0.0, 0.3, 0.8, 0.8][part];
        let before_weight = if old.is_some() { 1.2 } else { 0.0 };
        let all = 1.0 / (2.5 + before_weight + other_weight);
        let mut sizes = [0f32; VALUES];
        type Eight<T> = [T; 8];
        fn eight<T: Copy>(v: &[T; VALUES], j: usize) -> &Eight<T> { v[j * 8..j * 8 + 8].try_into().unwrap() }
        for j in 1..256usize {
            let n = &self.near[j];
            let (x, y) = ORDER[j];
            let ji = j as i32;
            let mut inside = [0f32; 8];
            for (p, w) in n.own { let s = eight(&sizes, p as usize); for b in 0..8 { inside[b] += s[b] * w } }
            if j == 1 { inside = [1.0; 8] }
            let scaled = |v: &[u16; VALUES], by: f32| { let v = eight(v, j); let mut o = [0f32; 8]; for b in 0..8 { o[b] = v[b] as f32 * by } o };
            let (ups, olds, oth) = (scaled(up_sum, up_scale), scaled(before_sum, before_scale), { let v = eight(&others, j); let mut o = [0f32; 8]; for b in 0..8 { o[b] = v[b] * share } o });
            let (levels, oths, news) = {
                let (mut a, mut o, mut n) = ([0i32; 8], [0i32; 8], [0i32; 8]);
                for b in 0..8 { a[b] = level(inside[b]); o[b] = level(oth[b]); n[b] = level(if old.is_some() { olds[b] } else { ups[b] }) }
                (a, o, n)
            };
            let up_level = { let mut a = [0i32; 8]; for b in 0..8 { a[b] = level(ups[b]) } a };
            let mut base = [0f32; 8];
            for b in 0..8 { base[b] = inside[b] * 1.3 + ups[b] * 0.6 + olds[b] * before_weight + oth[b] * other_weight }
            let (mut h3, mut h4) = ([0u32; 8], [0u32; 8]);
            for b in 0..8 { h3[b] = hash([3, levels[b] << 16 | news[b] << 4 | cc]); h4[b] = hash([4, oths[b] << 16 | levels[b] >> 1 << 4 | comp]) }
            let h6 = hash([6, ji, qi]);
            let mut l = if tile % across > 0 { left_sum[j * 8 + 7] as f32 * left_scale } else { inside[0] };
            for b in 0..8 {
                let k = j * 8 + b;
                let e = (base[b] + l * 0.6) * all;
                let ov = before[k] as i32;
                let le = level(e);
                let p = self.sizes.place([hash([1, (e * 24.0).min(200.0) as i32]), hash([2, ji << 8 | (le >> 1) << 1 | cc]), h3[b], h4[b], hash([5, level(l) >> 1 << 20 | up_level[b] << 8 | levels[b] >> 1]), h6, hash([7, ov.abs().min(15) << 8 | le]), hash([8, own[k - 8].unsigned_abs().min(9) as i32, if b > 0 { own[k - 1].unsigned_abs().min(9) as i32 } else { 10 }, up[k].unsigned_abs().min(9) as i32])]);
                let v = own[k] as i32;
                let m = self.sizes.number::<C, AVX>(c, t, j * 4 + part, &p, v.unsigned_abs()) as i32;
                l = m as f32;
                sizes[k] = l;
                if m == 0 { continue }
                // Beyond the slowest changes a sign can't be predicted.
                if ji > 80 && ov.abs() < 3 { let minus = c.uniform((v < 0) as u32, 2) == 1; if C::DECODES { own[k] = if minus { -m } else { m } as i16 } continue }
                let ls = if b > 0 { own[k - 1] } else { left[k + 7] }.signum() as i32;
                let us = up[k].signum() as i32;
                let c0 = if part > 0 { done[here - part][k] as i32 } else { 0 };
                let c1 = if part > 1 { done[here - 1][k] as i32 } else { 0 };
                let p = self.signs.place([hash([1, ov.clamp(-12, 12), m.min(12)]), hash([2, ji.min(20), ls * 3 + us, (x.min(1) * 2 + y.min(1)) as i32]), hash([3, c0.clamp(-6, 6), comp, m.min(6)]), hash([4, c1.clamp(-6, 6), comp, m.min(6)]),
                                         hash([5, ov.signum(), ji, cc]), hash([6, ov.signum(), c0.signum() * 3 + c1.signum(), comp]), hash([7, ov.clamp(-4, 4), c0.clamp(-3, 3)]), 8]);
                let minus = self.signs.bit::<C, AVX>(c, t, (c0 != 0) as usize + 2 * (ov != 0) as usize, &p, 0, v < 0);
                if C::DECODES { own[k] = if minus { -m } else { m } as i16 }
            }
        }
        if show {
            // Every average is the difference from the one before it. All eight are next to each other. The first part is the brightness.
            let (tx, ty, bits) = (tile % across, tile / across, (c.bits() - paid) / 8.0);
            let mut v = 0i32;
            for b in 0..8 {
                let g = v + if b == 0 { guesses[0] } else { up[b] as i32 };
                v += own[b] as i32;
                if part < 3 { watch::block(tx * 8 + b, ty, 1, 1, part, v as f32 * q, g as f32 * q, bits) }
            }
            if part == 0 && tx + 1 == across { watch::row(ty, ty + 1) }
            if part == 0 && watch::wants_part(tx * 8, ty, 8) {
                let (real, then) = (own[0] as f32 * q / 64.0, guesses[0] as f32 * q / 64.0);
                let (l, u) = (left[..8].iter().map(|v| *v as f32).sum::<f32>() * q / 64.0, up[0] as f32 * q / 64.0);
                watch::look(tx * 128, ty * 16, then, real, bits * 8.0, &[(0, -1), (1, 0), (0, 0)], &if old.is_some() { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] }, &[l, u, then]);
            }
        }
        // For the parts, tiles and frames that follow.
        let mut size = [0u16; VALUES];
        for (s, v) in size.iter_mut().zip(own.iter()) { *s = v.unsigned_abs().min(9000) }
        let to = &mut f.around[here];
        for j in 1..256 {
            let [a, b, c, d] = self.near[j].four.map(|p| eight(&size, p as usize));
            let (me, to) = (eight(&size, j), &mut to[j * 8..j * 8 + 8]);
            for k in 0..8 { to[k] = me[k] * 2 + a[k] + b[k] + c[k] + d[k] }
        }
    }
}
