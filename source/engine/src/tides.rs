//! The numbers of video frames (R3D, ProRes), for graphics cards and for eight or sixteen steps at once. Since v1.15.
//! A frame has up to four planes of blocks, each with 64 or 256 numbers. Half of the blocks of a plane, as on a chessboard,
//! are coded first; the others know all four neighbours. Blocks of the same half never need each other. The size of every
//! number is predicted from 17 known ones, with weights that were made for this group of frames, and coded with fixed tables.
//! Only whole numbers are used, so that every card and every processor gets the same results. The averages of the blocks go
//! before everything else, one after the other (`Mean`).
use crate::coder::*;

/// So many blocks next to each other, of the same half, share one stream of words.
pub const TEAM: usize = 16;
/// What a number is predicted from. All but the last are sizes, in quarters.
pub const TAPS: usize = 18;
const INSIDE: usize = 7;
/// What its sign is predicted from.
pub const SIGNS: usize = 5;
pub const LEVELS: usize = 96;
pub const CONTEXTS: usize = LEVELS * 2 * 4;
/// 0 to 7, then `BITS` more bits of a larger number, and in the end anything.
pub const SYMBOLS: usize = 16;
pub const BITS: [u32; SYMBOLS] = [0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 4, 5, 7, 9, 12, 16];
pub const FROM: [u32; SYMBOLS] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 20, 36, 68, 196, 708, 0];
pub const TRUST: usize = 40;
/// The chances of all symbols together.
pub const ONE: u32 = 1 << 12;
const PAD: usize = 16;
const TOP: i32 = 2047;

/// How a frame is made up: numbers on each side of a block, blocks across in every plane, and rows of blocks.
#[derive(Clone, PartialEq, Debug)]
pub struct Shape { pub side: usize, pub wide: Vec<usize>, pub high: usize }

/// In which order the numbers of a block are coded, from the slowest changes to the fastest, and which are around each.
pub struct Order { pub taps: Vec<[u16; INSIDE]>, pub four: Vec<[u16; 4]>, pub zone: Vec<u8> }

/// Where everything is in the memory: for every plane, row and half of the blocks, and for every number of a block, the
/// numbers of all blocks are next to each other. Number 0 stands for "none" and is always 0: the averages are elsewhere.
pub struct Layout { pub shape: Shape, pub order: Order, pub n: usize, pub at: Vec<usize>, pub stride: Vec<usize>, pub mean: Vec<usize>, pub whole: usize, pub blocks: usize, pub sides: Vec<usize>, pub side: usize }

/// `miss`: how far the predictions of the averages were off.
#[derive(Clone)]
pub struct Frame { pub v: Vec<i16>, pub mean: Vec<i32>, pub quality: Vec<u8>, pub miss: Vec<i32> }

impl Layout {
    /// `places`: x and y of every number of a block, in the order of coding.
    pub fn new(shape: Shape, places: &[(u8, u8)]) -> Option<Layout> {
        let (n, side) = (shape.side * shape.side, shape.side as i32);
        if places.len() != n || shape.high < 2 || shape.high > 4096 || shape.wide.is_empty() || shape.wide.len() > 4 || shape.wide.iter().any(|w| !(2..=4096).contains(w)) { return None }
        let mut index = vec![0u16; n];
        for (j, p) in places.iter().enumerate() { index[p.1 as usize * side as usize + p.0 as usize] = j as u16 }
        let find = |x: i32, y: i32| if x < 0 || y < 0 || x >= side || y >= side { 0 } else { index[(y * side + x) as usize] };
        let (mut taps, mut four, mut zone) = (Vec::new(), Vec::new(), Vec::new());
        for (j, &(x, y)) in places.iter().enumerate() {
            let (x, y) = (x as i32, y as i32);
            taps.push([(-1, 0), (0, -1), (-1, -1), (-2, 0), (0, -2), (1, -1), (-1, 1)].map(|(a, b)| Some(find(x + a, y + b)).filter(|&k| (k as usize) < j).unwrap_or(0)));
            four.push([(1, 0), (0, 1), (-1, 0), (0, -1)].map(|(a, b)| match find(x + a, y + b) { 0 => j as u16, k => k }));
            zone.push(if side == 16 { (j.max(1).ilog2() / 2).min(3) } else { j as u32 / 16 } as u8);
        }
        let (mut at, mut stride, mut mean, mut sides, mut whole, mut blocks, mut all) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), 0, 0, 0);
        for &w in &shape.wide {
            let s = w.div_ceil(2).next_multiple_of(TEAM) + 2 * PAD;
            at.push(whole); mean.push(blocks); sides.push(all); stride.push(s);
            whole += shape.high * 2 * n * s;
            blocks += w * shape.high;
            all += shape.high * 2 * s;
        }
        Some(Layout { order: Order { taps, four, zone }, n, at, stride, mean, whole, blocks, sides, side: all, shape })
    }
    pub fn planes(&self) -> usize { self.shape.wide.len() }
    /// Where number 0 of block 0 of this half of a row is.
    #[inline(always)]
    pub fn place(&self, p: usize, y: usize, half: usize) -> usize { self.at[p] + (y * 2 + half) * self.n * self.stride[p] + PAD }
    /// The same for what belongs to whole blocks (`Around`).
    #[inline(always)]
    pub fn block(&self, p: usize, y: usize, half: usize) -> usize { self.sides[p] + (y * 2 + half) * self.stride[p] + PAD }
    /// How many blocks this half of a row has.
    #[inline(always)]
    pub fn count(&self, p: usize, y: usize, half: usize) -> usize { (self.shape.wide[p] + 1 - ((half + y) & 1)) / 2 }
    /// Planes that show the same places as this one, and come before it.
    pub fn mates(&self, p: usize) -> usize { let w = &self.shape.wide; if p == 0 || w[p - 1] != w[p] { 0 } else if p == 1 || w[p - 2] != w[p] { 1 } else { 2 } }
    pub fn empty(&self) -> Frame { Frame { v: vec![0; self.whole], mean: vec![0; self.blocks], quality: vec![0; self.blocks], miss: vec![0; self.blocks] } }
    /// Independent streams of a frame. Each has some rows of all planes.
    pub fn streams(&self) -> usize { (self.shape.wide.iter().sum::<usize>() * self.shape.high * self.n / 196_608).clamp(1, self.shape.high) }
    pub fn rows(&self, stream: usize) -> std::ops::Range<usize> { let s = self.streams(); self.shape.high * stream / s..self.shape.high * (stream + 1) / s }
    /// The blocks beyond both ends of a half row are like those inside.
    fn edges(&self, v: *mut i16, p: usize, y: usize, half: usize) {
        let (first, count, s) = (self.place(p, y, half), self.count(p, y, half), self.stride[p]);
        for j in 1..self.n {
            // SAFETY: there are PAD places before the first block, and more than one after the last.
            unsafe { let a = v.add(first + j * s); *a.sub(1) = *a; *a.add(count) = *a.add(count - 1) }
        }
    }
    pub fn all_edges(&self, f: &mut Frame) { let v = f.v.as_mut_ptr(); for p in 0..self.planes() { for y in 0..self.shape.high { for half in 0..2 { self.edges(v, p, y, half) } } } }
}

/// What is known of whole blocks before their numbers: how much coarser the blocks around were stored (in 16384ths), and what the averages say.
pub struct Around { pub old: Vec<u16>, pub near: [Vec<u16>; 4], pub busy: Vec<i16>, pub across: Vec<i16>, pub down: Vec<i16> }

impl Around {
    pub fn new(l: &Layout, f: &Frame, old: Option<&Frame>) -> Around {
        let u = || vec![1u16 << 14; l.side];
        let mut a = Around { old: u(), near: [u(), u(), u(), u()], busy: vec![0; l.side], across: vec![0; l.side], down: vec![0; l.side] };
        let ratio = |from: u8, to: u8| if from == to || from == 0 || to == 0 { 1 << 14 } else { (((from as u32) << 14) / to as u32).min(65535) as u16 };
        for p in 0..l.planes() {
            let (w, h, m) = (l.shape.wide[p], l.shape.high, l.mean[p]);
            let (q, d) = (&f.quality[m..][..w * h], &f.mean[m..][..w * h]);
            for y in 0..h { for half in 0..2 { let to = l.block(p, y, half); for i in 0..l.count(p, y, half) {
                let x = 2 * i + ((half + y) & 1);
                let b = y * w + x;
                let near = [if x > 0 { b - 1 } else { b + 1 }, if x + 1 < w { b + 1 } else { b - 1 }, if y > 0 { b - w } else { b + w }, if y + 1 < h { b + w } else { b - w }];
                let r = near.map(|n| ratio(q[n], q[b]));
                for k in 0..4 { a.near[k][to + i] = r[k] }
                if let Some(o) = old { a.old[to + i] = ratio(o.quality[m + b], q[b]) }
                let (e, g) = (d[near[0]].wrapping_sub(d[near[1]]), d[near[2]].wrapping_sub(d[near[3]]));
                a.busy[to + i] = ((e.unsigned_abs() as u64 + g.unsigned_abs() as u64) * r[0] as u64 >> 16).min(4 * TOP as u64) as i16;
                let fit = |v: i32, r: u16| ((v as i64 * r as i64) >> 15).clamp(-4 * TOP as i64, 4 * TOP as i64) as i16;
                a.across[to + i] = fit(e, r[0]);
                a.down[to + i] = fit(g, r[2]);
            } } }
        }
        a
    }
}

/// Everything that was learned from a group of frames.
#[derive(Clone, PartialEq, Debug)]
pub struct Model {
    pub weights: Vec<[i16; TAPS]>,  // for every plane, half, without or with a frame before, and place in the block
    pub signs: Vec<[i16; SIGNS]>,   // the same, but not for the halves
    pub guess: Vec<bool>,           // for every plane, without or with a frame before: is it worth it to predict signs?
    pub chances: Vec<u16>,          // for every context: of each symbol, out of ONE
    pub trust: [u16; TRUST],        // how often a predicted sign is right
    pub mean: Vec<Mean>,            // for every plane, without or with a frame before
    pub mean_chances: Vec<u16>,     // as `chances`, for the averages
}

impl Model {
    pub fn empty(l: &Layout) -> Model {
        let p = l.planes();
        Model { weights: vec![[0; TAPS]; p * 4 * l.n], signs: vec![[0; SIGNS]; p * 2 * l.n], guess: vec![false; p * 2], chances: vec![0; CONTEXTS * SYMBOLS], trust: [(ONE / 2) as u16; TRUST], mean: vec![Mean::default(); p * 2], mean_chances: vec![0; MEANS * SYMBOLS] }
    }
}

/// The logarithm of a number with 12 bits after the point, in steps of 1/8 (20), 1/4 (21) or 1/2 (22): a straight line between the powers of two.
#[inline(always)]
pub fn log(e: i32, shift: u32) -> i32 { ((e.clamp(1, (1 << 24) - 1) as f32).to_bits() >> shift) as i32 - ((127 << 23) >> shift) }
#[inline(always)]
pub fn level(e: i32) -> usize { (log(e, 20) - 56).clamp(0, LEVELS as i32 - 1) as usize }
#[inline(always)]
pub fn trust(sum: i32, m: u32, e: i32) -> usize { (log(sum.wrapping_abs(), 22) + log(m.min(TOP as u32) as i32 * 4096, 22) - 2 * log(e, 22) + 26).clamp(0, TRUST as i32 - 1) as usize }

#[inline(always)]
pub fn symbol(m: u32) -> usize { if m < 8 { m as usize } else if m < 68 { 8 + (m >= 12) as usize + (m >= 20) as usize + (m >= 36) as usize } else { 12 + (m >= 196) as usize + (m >= 708) as usize + (m >= 4804) as usize } }

/// 16 blocks, with everything around them.
struct Spot<'a> { l: &'a Layout, s: usize, here: *mut i16, near: Option<[*const i16; 4]>, old: Option<[*const i16; 5]>, mate: Option<*const i16>, second: Option<*const i16>, a: &'a Around, block: usize, key: usize, sign: usize, colour: usize }

/// The numbers that the size of 16 others is predicted from, then those for the signs.
type Known = ([[i16; TEAM]; TAPS], [[i16; TEAM]; SIGNS]);

impl<'a> Spot<'a> {
    /// # Safety
    /// `v` and `old` must have all numbers of a frame.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    unsafe fn new(l: &'a Layout, a: &'a Around, v: *mut i16, old: Option<*const i16>, p: usize, y: usize, half: usize, i: usize) -> Spot<'a> {
        let here = l.place(p, y, half) + i;
        let o = (half + y) & 1;
        let (up, low) = (if y > 0 { y - 1 } else { 1 }, if y + 1 < l.shape.high { y + 1 } else { y - 1 });
        let side = l.place(p, y, 1 - half) + i;
        let around = [side + o - 1, side + o, l.place(p, up, 1 - half) + i, l.place(p, low, 1 - half) + i];
        let mates = l.mates(p);
        let before = |k: usize| v.add(l.place(p - k, y, half) + i) as *const i16;
        Spot { l, s: l.stride[p], here: v.add(here), near: (half == 1).then(|| around.map(|k| v.add(k) as *const i16)), old: old.map(|b| [b.add(here), b.add(around[0]), b.add(around[1]), b.add(around[2]), b.add(around[3])]),
            mate: (mates > 0).then(|| before(1)), second: (mates > 1).then(|| before(2)), a, block: l.block(p, y, half) + i,
            key: ((p * 2 + half) * 2 + old.is_some() as usize) * l.n, sign: (p * 2 + old.is_some() as usize) * l.n, colour: (p > 0) as usize }
    }
    #[inline(always)]
    unsafe fn known(&self, j: usize) -> Known {
        let (mut f, mut g) = ([[0i16; TEAM]; TAPS], [[0i16; TEAM]; SIGNS]);
        let s = self.s;
        let size = |a: *const i16, j: usize, i: usize| (*a.add(j * s + i)).unsigned_abs().min(TOP as u16) as i32;
        let by = |v: i32, r: u16| ((v as u32 * r as u32) >> 16) as i32;
        let (t, r) = (&self.l.order.taps[j], &self.l.order.four[j]);
        let all = |a: *const i16, i: usize| r.iter().map(|&k| size(a, k as usize, i)).sum::<i32>();
        let clip = |v: i16| (v as i32).clamp(-TOP, TOP) * 4;
        for i in 0..TEAM {
            for k in 0..INSIDE { f[k][i] = (size(self.here, t[k] as usize, i) * 4) as i16 }
            if let Some(o) = &self.old {
                let q = self.a.old[self.block + i];
                f[7][i] = by(size(o[0], j, i) << 4, q).min(4 * TOP) as i16;
                f[8][i] = by(all(o[0], i) << 2, q).min(4 * TOP) as i16;
                f[9][i] = by((size(o[1], j, i) + size(o[2], j, i) + size(o[3], j, i) + size(o[4], j, i)) << 2, q).min(4 * TOP) as i16;
                g[0][i] = f[7][i] * (*o[0].add(j * s + i)).signum();
            }
            if let Some(m) = self.mate { f[10][i] = (size(m, j, i) * 4) as i16; f[11][i] = all(m, i) as i16; g[1][i] = clip(*m.add(j * s + i)) as i16 }
            if let Some(m) = self.second { f[12][i] = (size(m, j, i) * 4) as i16; f[13][i] = all(m, i) as i16; g[2][i] = clip(*m.add(j * s + i)) as i16 }
            if let Some(n) = &self.near {
                let of = |k: usize| by(size(n[k], j, i) << 3, self.a.near[k][self.block + i]);
                f[14][i] = (of(0) + of(1)).min(4 * TOP) as i16;
                f[15][i] = (of(2) + of(3)).min(4 * TOP) as i16;
            }
            f[16][i] = self.a.busy[self.block + i];
            f[17][i] = 1;
            g[3][i] = self.a.across[self.block + i];
            g[4][i] = self.a.down[self.block + i];
        }
        (f, g)
    }
    /// How large 16 numbers are likely to be, and which signs they are likely to have.
    #[inline(always)]
    unsafe fn expect<const AVX: bool>(&self, m: &Model, j: usize, signs: bool) -> ([i32; TEAM], [i32; TEAM]) {
        let (w, z) = (m.weights.get_unchecked(self.key + j), m.signs.get_unchecked(self.sign + j));
        #[cfg(target_arch = "x86_64")]
        if AVX {
            let (a, b) = self.expect_quick(w, z, j, signs);
            return (std::mem::transmute::<[std::arch::x86_64::__m256i; 2], [i32; TEAM]>(a), std::mem::transmute::<[std::arch::x86_64::__m256i; 2], [i32; TEAM]>(b));
        }
        let (f, g) = self.known(j);
        (std::array::from_fn(|i| (0..TAPS).fold(0i32, |s, k| s.wrapping_add(f[k][i] as i32 * w[k] as i32)) >> 2),
         if signs { std::array::from_fn(|i| (0..SIGNS).fold(0i32, |s, k| s.wrapping_add(g[k][i] as i32 * z[k] as i32)) >> 2) } else { [0; TEAM] })
    }
    /// `known`, 16 at once. Without `signs` the second part stays 0.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    #[inline]
    unsafe fn known_quick(&self, j: usize, signs: bool) -> ([std::arch::x86_64::__m256i; TAPS], [std::arch::x86_64::__m256i; SIGNS + 1]) {
        use std::arch::x86_64::*;
        let (s, top) = (self.s, _mm256_set1_epi16(TOP as i16));
        let get = |a: *const i16, j: usize| _mm256_loadu_si256(a.add(j * s).cast());
        // (The lowest number there is stays below 0 when its sign is removed, but is very large without a sign.)
        let size = |a: *const i16, j: usize| _mm256_min_epu16(_mm256_abs_epi16(get(a, j)), top);
        let (t, r) = (self.l.order.taps.get_unchecked(j), self.l.order.four.get_unchecked(j));
        let all = |a: *const i16| _mm256_add_epi16(_mm256_add_epi16(size(a, r[0] as usize), size(a, r[1] as usize)), _mm256_add_epi16(size(a, r[2] as usize), size(a, r[3] as usize)));
        let near = |v: &Vec<u16>| _mm256_loadu_si256(v.as_ptr().add(self.block).cast());
        let of = |v: &Vec<i16>| _mm256_loadu_si256(v.as_ptr().add(self.block).cast());
        let (most, zero) = (_mm256_set1_epi16(4 * TOP as i16), _mm256_setzero_si256());
        let four = |v: __m256i| _mm256_slli_epi16::<2>(v);
        let (mut f, mut g) = ([zero; TAPS], [zero; SIGNS + 1]);
        for k in 0..INSIDE { f[k] = four(size(self.here, t[k] as usize)) }
        if let Some(o) = &self.old {
            let q = near(&self.a.old);
            let by = |v: __m256i| _mm256_min_epu16(_mm256_mulhi_epu16(v, q), most);
            f[7] = by(_mm256_slli_epi16::<4>(size(o[0], j)));
            f[8] = by(four(all(o[0])));
            f[9] = by(four(_mm256_add_epi16(_mm256_add_epi16(size(o[1], j), size(o[2], j)), _mm256_add_epi16(size(o[3], j), size(o[4], j)))));
            if signs { g[0] = _mm256_sign_epi16(f[7], get(o[0], j)) }
        }
        let clip = |v: __m256i| four(_mm256_max_epi16(_mm256_min_epi16(v, top), _mm256_sub_epi16(zero, top)));
        if let Some(m) = self.mate { f[10] = four(size(m, j)); f[11] = all(m); if signs { g[1] = clip(get(m, j)) } }
        if let Some(m) = self.second { f[12] = four(size(m, j)); f[13] = all(m); if signs { g[2] = clip(get(m, j)) } }
        if let Some(n) = &self.near {
            let of = |k: usize| _mm256_mulhi_epu16(_mm256_slli_epi16::<3>(size(n[k], j)), near(&self.a.near[k]));
            f[14] = _mm256_min_epu16(_mm256_add_epi16(of(0), of(1)), most);
            f[15] = _mm256_min_epu16(_mm256_add_epi16(of(2), of(3)), most);
        }
        f[16] = of(&self.a.busy);
        f[17] = _mm256_set1_epi16(1);
        if signs { g[3] = of(&self.a.across); g[4] = of(&self.a.down) }
        (f, g)
    }
    /// `expect`, 16 at once.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    #[inline]
    unsafe fn expect_quick(&self, w: &[i16; TAPS], z: &[i16; SIGNS], j: usize, signs: bool) -> ([std::arch::x86_64::__m256i; 2], [std::arch::x86_64::__m256i; 2]) {
        use std::arch::x86_64::*;
        let (f, g) = self.known_quick(j, signs);
        let zero = _mm256_setzero_si256();
        let sum = |v: &[__m256i], w: &[i16]| {
            let (mut a, mut b) = (zero, zero);
            let mut k = 0;
            while k + 1 < w.len() {
                let w = _mm256_set1_epi32(w[k] as u16 as i32 | (w[k + 1] as i32) << 16);
                a = _mm256_add_epi32(a, _mm256_madd_epi16(_mm256_unpacklo_epi16(v[k], v[k + 1]), w));
                b = _mm256_add_epi32(b, _mm256_madd_epi16(_mm256_unpackhi_epi16(v[k], v[k + 1]), w));
                k += 2;
            }
            let (a, b) = (_mm256_srai_epi32::<2>(a), _mm256_srai_epi32::<2>(b));
            [_mm256_permute2x128_si256::<0x20>(a, b), _mm256_permute2x128_si256::<0x31>(a, b)]
        };
        (sum(&f, w), if signs { sum(&g, &[z[0], z[1], z[2], z[3], z[4], 0]) } else { [zero; 2] })
    }
    #[inline(always)]
    fn context(&self, e: i32, j: usize) -> usize { (level(e) * 2 + self.colour) * 4 + self.l.order.zone[j] as usize }
}

/// 16 blocks of a stream, one group after the other.
pub fn teams(l: &Layout, rows: std::ops::Range<usize>) -> impl DoubleEndedIterator<Item = (usize, usize, usize, usize)> + '_ {
    (0..l.planes()).flat_map(move |p| { let rows = rows.clone(); (0..2).flat_map(move |half| rows.clone().flat_map(move |y| (0..l.count(p, y, half)).step_by(TEAM).map(move |i| (p, half, y, i)))) })
}

/// Does `f` for a part of all groups of 16 blocks, spread over the whole frame.
fn some(l: &Layout, frames: &[Frame], look: usize, mut f: impl FnMut(usize, usize, usize, usize, usize)) {
    for p in 0..l.planes() { for half in 0..2 { for old in [false, true] {
        let list: Vec<usize> = (0..frames.len()).filter(|k| (*k > 0) == old).collect();
        let row = l.count(p, 0, half).div_ceil(TEAM);
        let all = list.len() * l.shape.high * row;
        if all == 0 { continue }
        let step = (all / (look / TEAM).max(1)).max(1);
        // (An even step could always hit the same column.)
        let step = if step > 1 { step | 1 } else { 1 };
        for t in (step / 2..all).step_by(step) {
            let (y, i) = (t / row % l.shape.high, t % row * TEAM);
            if i < l.count(p, y, half) { f(list[t / row / l.shape.high], p, half, y, i) }
        }
    } } }
}

pub const PAIRS: usize = TAPS * (TAPS + 1) / 2 + TAPS;
pub const SIGN_PAIRS: usize = SIGNS * (SIGNS + 1) / 2 + SIGNS;
/// Sums for the least squares, for every key.
pub struct Sums { pub sizes: Vec<[f32; PAIRS]>, pub signs: Vec<[f32; SIGN_PAIRS]> }
/// Weights are stored in steps of 1/256.
const COARSE: f64 = 16.0;

pub fn solved(l: &Layout, s: &Sums, m: &mut Model) {
    fn one<const N: usize>(s: &[f32], to: &mut [i16; N]) {
        let (mut a, mut b) = (vec![0f64; N * N], vec![0f64; N]);
        for i in 0..N { for j in 0..=i { a[i * N + j] = s[i * (i + 1) / 2 + j] as f64 } b[i] = s[N * (N + 1) / 2 + i] as f64 }
        for i in 0..N { a[i * N + i] = a[i * N + i] * 1.002 + 0.02 }
        crate::waves::solve(&mut a, &mut b);
        for (t, b) in to.iter_mut().zip(&b) { *t = if b.is_finite() { ((b * 4096.0 / COARSE).round() * COARSE).clamp(-32752.0, 32752.0) as i16 } else { 0 } }
    }
    for (k, w) in m.weights.iter_mut().enumerate() { if k % l.n > 0 { one(&s.sizes[k], w) } }
    for (k, w) in m.signs.iter_mut().enumerate() { if k % l.n > 0 { one(&s.signs[k], w) } }
}

/// How many numbers of every kind are looked at to learn the weights.
pub const LOOK: usize = 4096;
pub const ROUNDS: usize = 3;

#[inline(always)]
fn sums(l: &Layout, frames: &[Frame], around: &[Around], m: &Model) -> Sums {
    let mut s = Sums { sizes: vec![[0.0; PAIRS]; m.weights.len()], signs: vec![[0.0; SIGN_PAIRS]; m.signs.len()] };
    some(l, frames, LOOK, |k, p, half, y, i| {
        let old = (k > 0).then(|| frames[k - 1].v.as_ptr());
        // SAFETY: nothing is written, and the frames have all numbers.
        let spot = unsafe { Spot::new(l, &around[k], frames[k].v.as_ptr() as *mut i16, old, p, y, half, i) };
        let live = (l.count(p, y, half) - i).min(TEAM);
        for j in 1..l.n {
            let (f, g) = unsafe { spot.known(j) };
            let w = &m.weights[spot.key + j];
            let v: [i16; TEAM] = std::array::from_fn(|i| unsafe { *spot.here.add(j * spot.s + i) });
            let (mut x, mut z) = ([[0f32; TEAM]; TAPS + 1], [[0f32; TEAM]; SIGNS + 1]);
            for i in 0..live {
                let e = (0..TAPS).map(|k| f[k][i] as f32 * w[k] as f32).sum::<f32>().max(0.0) / 16384.0;
                let by = 1.0 / (e + 0.05);
                let size = v[i].unsigned_abs() as f32;
                for k in 0..TAPS { x[k][i] = f[k][i] as f32 * 0.25 * by }
                x[TAPS][i] = size.min(e * 12.0 + 4.0) * by;
                if v[i] != 0 { for k in 0..SIGNS { z[k][i] = g[k][i] as f32 * 0.25 * by } z[SIGNS][i] = v[i] as f32 * by }
            }
            let dot = |a: &[f32; TEAM], b: &[f32; TEAM]| { let mut s = [0f32; 8]; for i in 0..8 { s[i] = a[i] * b[i] + a[i + 8] * b[i + 8] } s.iter().sum::<f32>() };
            let (to, mut k) = (&mut s.sizes[spot.key + j], 0);
            for a in 0..=TAPS { for b in 0..(a + 1).min(TAPS) { to[k] += dot(&x[a], &x[b]); k += 1 } }
            let (to, mut k) = (&mut s.signs[spot.sign + j], 0);
            for a in 0..=SIGNS { for b in 0..(a + 1).min(SIGNS) { to[k] += dot(&z[a], &z[b]); k += 1 } }
        }
    });
    s
}

/// `sums` for groups of 16 blocks (those at the end of a row are left out).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
#[inline]
unsafe fn sums_quick(l: &Layout, frames: &[Frame], around: &[Around], m: &Model) -> Sums {
    use std::arch::x86_64::*;
    if (0..l.planes()).any(|p| l.shape.wide[p] < 2 * TEAM) { return sums(l, frames, around, m) }
    let all = |v: f32| _mm256_set1_ps(v);
    let zero = _mm256_setzero_ps();
    // For every key: eight sums side by side.
    let (mut sizes, mut signs) = (vec![zero; m.weights.len() * PAIRS], vec![zero; m.signs.len() * SIGN_PAIRS]);
    some(l, frames, LOOK, |k, p, half, y, i| {
        if l.count(p, y, half) - i < TEAM { return }
        let old = (k > 0).then(|| frames[k - 1].v.as_ptr());
        let spot = Spot::new(l, &around[k], frames[k].v.as_ptr() as *mut i16, old, p, y, half, i);
        for j in 1..l.n {
            let (f, g) = spot.known_quick(j, true);
            let w = &m.weights[spot.key + j];
            let v = _mm256_loadu_si256(spot.here.add(j * spot.s).cast());
            let size = _mm256_abs_epi16(v);
            let half = |v: __m256i, h: usize| if h == 0 { _mm256_castsi256_si128(v) } else { _mm256_extracti128_si256::<1>(v) };
            for h in 0..2 {
                let real = |v: __m256i| _mm256_cvtepi32_ps(_mm256_cvtepi16_epi32(half(v, h)));
                let (mut x, mut z) = ([zero; TAPS + 1], [zero; SIGNS + 1]);
                let mut e = zero;
                for k in 0..TAPS { x[k] = real(f[k]); e = _mm256_add_ps(e, _mm256_mul_ps(x[k], all(w[k] as f32))) }
                e = _mm256_mul_ps(_mm256_max_ps(e, zero), all(1.0 / 16384.0));
                let by = _mm256_div_ps(all(1.0), _mm256_add_ps(e, all(0.05)));
                let quarter = _mm256_mul_ps(by, all(0.25));
                for x in &mut x[..TAPS] { *x = _mm256_mul_ps(*x, quarter) }
                let size = _mm256_cvtepi32_ps(_mm256_cvtepu16_epi32(half(size, h)));
                x[TAPS] = _mm256_mul_ps(_mm256_min_ps(size, _mm256_add_ps(_mm256_mul_ps(e, all(12.0)), all(4.0))), by);
                let to = &mut sizes[(spot.key + j) * PAIRS..][..PAIRS];
                let mut k = 0;
                for a in 0..=TAPS { for b in 0..(a + 1).min(TAPS) { *to.get_unchecked_mut(k) = _mm256_add_ps(*to.get_unchecked(k), _mm256_mul_ps(*x.get_unchecked(a), *x.get_unchecked(b))); k += 1 } }
                let some = _mm256_cmp_ps::<_CMP_NEQ_OQ>(size, zero);
                for k in 0..SIGNS { z[k] = _mm256_and_ps(_mm256_mul_ps(real(g[k]), quarter), some) }
                z[SIGNS] = _mm256_mul_ps(real(v), by);
                let to = &mut signs[(spot.sign + j) * SIGN_PAIRS..][..SIGN_PAIRS];
                let mut k = 0;
                for a in 0..=SIGNS { for b in 0..(a + 1).min(SIGNS) { *to.get_unchecked_mut(k) = _mm256_add_ps(*to.get_unchecked(k), _mm256_mul_ps(*z.get_unchecked(a), *z.get_unchecked(b))); k += 1 } }
            }
        }
    });
    let one = |v: &__m256| std::mem::transmute::<__m256, [f32; 8]>(*v).iter().sum::<f32>();
    Sums { sizes: sizes.chunks(PAIRS).map(|c| std::array::from_fn(|k| one(&c[k]))).collect(), signs: signs.chunks(SIGN_PAIRS).map(|c| std::array::from_fn(|k| one(&c[k]))).collect() }
}

/// How often every symbol comes in every context, and how often the predicted signs are right.
pub struct Counts { pub symbols: Vec<u32>, pub trust: Vec<[[u32; 2]; TRUST]> }

#[inline(always)]
fn counts<const AVX: bool>(l: &Layout, frames: &[Frame], around: &[Around], m: &Model) -> Counts {
    let mut c = Counts { symbols: vec![0; CONTEXTS * SYMBOLS], trust: vec![[[0; 2]; TRUST]; l.planes() * 2] };
    some(l, frames, LOOK * 2, |k, p, half, y, i| {
        let old = (k > 0).then(|| frames[k - 1].v.as_ptr());
        // SAFETY: as above.
        let spot = unsafe { Spot::new(l, &around[k], frames[k].v.as_ptr() as *mut i16, old, p, y, half, i) };
        let live = (l.count(p, y, half) - i).min(TEAM);
        for j in 1..l.n {
            let (e, z) = unsafe { spot.expect::<AVX>(m, j, true) };
            for i in 0..live {
                let v = unsafe { *spot.here.add(j * spot.s + i) };
                let size = v.unsigned_abs() as u32;
                c.symbols[spot.context(e[i], j) * SYMBOLS + symbol(size)] += 1;
                if v != 0 { c.trust[spot.sign / l.n][trust(z[i], size, e[i])][((z[i] < 0) == (v < 0)) as usize] += 1 }
            }
        }
    });
    c
}

/// Chances out of ONE. Whatever hardly ever comes has none: it is written as the last symbol, which always has one.
fn chances(count: &[f64; SYMBOLS]) -> [u16; SYMBOLS] {
    let all: f64 = count.iter().sum();
    if all == 0.0 { return [(ONE as usize / SYMBOLS) as u16; SYMBOLS] }
    let mut f = count.map(|c| (c / all * ONE as f64).round() as i32);
    let lost: f64 = (0..SYMBOLS).filter(|&k| f[k] == 0).map(|k| count[k]).sum();
    f[SYMBOLS - 1] = f[SYMBOLS - 1].max((lost / all * ONE as f64).round() as i32).max(1);
    loop {
        let more = ONE as i32 - f.iter().sum::<i32>();
        if more == 0 { break }
        let big = (0..SYMBOLS).max_by_key(|&k| f[k]).unwrap();
        f[big] += more.max(1 - f[big]);
    }
    f.map(|f| f as u16)
}

pub fn tables(l: &Layout, c: &Counts, m: &mut Model) {
    for k in 0..CONTEXTS {
        // The contexts for a little less and a little more are much alike.
        let near = [Some(k), k.checked_sub(8), Some(k + 8).filter(|k| *k < CONTEXTS)];
        let mut n = [0f64; SYMBOLS];
        for (i, k) in near.iter().enumerate() { if let Some(k) = k { for (n, c) in n.iter_mut().zip(&c.symbols[k * SYMBOLS..]) { *n += *c as f64 * [1.0, 0.05, 0.05][i] } } }
        m.chances[k * SYMBOLS..][..SYMBOLS].copy_from_slice(&chances(&n));
    }
    let cost = |n: [u32; 2]| { let (a, b) = (n[0] as f64, n[1] as f64); let all = a + b; [a, b].iter().filter(|v| **v > 0.0).map(|v| v * (all / v).log2()).sum::<f64>() };
    let mut sum = [[0u32; 2]; TRUST];
    for (k, (g, t)) in m.guess.iter_mut().zip(&c.trust).enumerate() {
        let all = t.iter().map(|t| (t[0] + t[1]) as f64).sum::<f64>();
        *g = all - t.iter().map(|t| cost(*t)).sum::<f64>() > all * 0.004;
        if *g { for (s, t) in sum.iter_mut().zip(t) { s[0] += t[0]; s[1] += t[1] } } else { m.signs[k * l.n..][..l.n].fill([0; SIGNS]) }
    }
    // (In steps of 8.)
    for (t, s) in m.trust.iter_mut().zip(&sum) { *t = ((s[1] as f64 + 2.0) / ((s[0] + s[1]) as f64 + 4.0) * ONE as f64 / 8.0).round().clamp(1.0, ONE as f64 / 8.0 - 1.0) as u16 * 8 }
}

/// Learns everything from a group of frames.
#[cfg(test)]
pub fn learn(l: &Layout, frames: &mut [Frame], around: &[Around]) -> Model {
    let mut m = begin(l, frames);
    for _ in 0..ROUNDS { let s = quick_sums(l, frames, around, &m); solved(l, &s, &mut m) }
    let c = quick_counts(l, frames, around, &m);
    tables(l, &c, &mut m);
    m
}
/// Before anything is known, all numbers around count the same.
pub fn begin(l: &Layout, frames: &mut [Frame]) -> Model {
    let mut m = Model::empty(l);
    m.weights.iter_mut().enumerate().for_each(|(k, w)| if k % l.n > 0 { *w = [288; TAPS] });
    learn_means(l, frames, &mut m);
    m
}

macro_rules! quick { ($(#[$a:meta])* $v:vis fn $name:ident($($p:ident: $t:ty),*) -> $r:ty = $plain:expr, $avx:expr) => {
    $(#[$a])* $v fn $name($($p: $t),*) -> $r {
        #[cfg(target_arch = "x86_64")]
        if crate::mix::quick() {
            #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt,popcnt")]
            unsafe fn quick($($p: $t),*) -> $r { $avx($($p),*) }
            // SAFETY: the processor was just checked.
            return unsafe { quick($($p),*) };
        }
        $plain($($p),*)
    }
} }
quick! { fn quick_sums(l: &Layout, frames: &[Frame], around: &[Around], m: &Model) -> Sums = sums, sums_quick }
quick! { fn quick_counts(l: &Layout, frames: &[Frame], around: &[Around], m: &Model) -> Counts = counts::<false>, counts::<true> }

/// Writes 16-bit words from the last to the first, as the coding goes.
struct Out { x: [u32; TEAM], words: Vec<u16>, room: Vec<u16> }
impl Out {
    fn new() -> Self { Out { x: [1 << 16; TEAM], words: Vec::new(), room: Vec::new() } }
    #[inline(always)]
    fn code(&mut self, i: usize, from: u32, chance: u32) {
        let mut x = self.x[i];
        if x as u64 >= (chance as u64) << 20 { self.words.push(x as u16); x >>= 16 }
        self.x[i] = (x / chance << 12) + x % chance + from;
    }
    #[inline(always)]
    fn plain(&mut self, i: usize, v: u32, bits: u32) {
        let mut x = self.x[i];
        if x >> (32 - bits) > 0 { self.words.push(x as u16); x >>= 16 }
        self.x[i] = x << bits | v;
    }
}

/// The tables in the form that coding needs: chance, and the sum of those before.
pub fn both(chances: &[u16]) -> Vec<u32> { chances.chunks(SYMBOLS).flat_map(|c| { let mut s = 0; c.iter().map(move |&f| { s += f as u32; f as u32 | (s - f as u32) << 16 }).collect::<Vec<_>>() }).collect() }

/// The states and words of a stream.
pub type Stream = ([u32; TEAM], Vec<u16>);

#[inline(always)]
fn stream<const AVX: bool>(l: &Layout, m: &Model, table: &[u32], f: &Frame, old: Option<&Frame>, around: &Around, k: usize) -> Stream {
    let mut out = Out::new();
    let mut notes = vec![(0u32, 0u32); l.n * TEAM];
    #[cfg(target_arch = "x86_64")]
    let mut quick = if AVX { vec![Note::default(); l.n] } else { Vec::new() };
    for (p, half, y, i) in teams(l, l.rows(k)).rev() {
        // SAFETY: nothing is written, and the frames have all numbers.
        let spot = unsafe { Spot::new(l, around, f.v.as_ptr() as *mut i16, old.map(|o| o.v.as_ptr()), p, y, half, i) };
        let (guess, live) = (m.guess[spot.sign / l.n], (l.count(p, y, half) - i).min(TEAM));
        #[cfg(target_arch = "x86_64")]
        // SAFETY: AVX is only true for processors that have it.
        if AVX && live == TEAM { unsafe { write_quick(&spot, m, table, &mut out, &mut quick) }; continue }
        for j in 1..l.n {
            let (e, z) = unsafe { spot.expect::<AVX>(m, j, guess) };
            for i in 0..live {
                let v = unsafe { *spot.here.add(j * spot.s + i) };
                let size = v.unsigned_abs() as u32;
                let t = if guess && v != 0 { m.trust[trust(z[i], size, e[i])] as u32 } else { ONE / 2 };
                // The table entry and the size; the chance of the sign that it has, and where that begins.
                notes[j * TEAM + i] = ((spot.context(e[i], j) * SYMBOLS) as u32 | size << 16, if (z[i] < 0) == (v < 0) { t } else { (ONE - t) | t << 16 });
            }
        }
        for j in (1..l.n).rev() {
            let n = &notes[j * TEAM..][..live];
            for (i, n) in n.iter().enumerate().rev() { if n.0 >> 16 > 0 { out.code(i, n.1 >> 16, n.1 & 0xFFFF) } }
            let entry = |n: u32| { let (c, s) = ((n & 0xFFFF) as usize, symbol(n >> 16)); if table[c + s] & 0xFFFF == 0 { (c + SYMBOLS - 1, SYMBOLS - 1) } else { (c + s, s) } };
            // (Also small ones can be written as "anything".)
            for (i, n) in n.iter().enumerate().rev() { let (_, s) = entry(n.0); if BITS[s] > 0 { out.plain(i, (n.0 >> 16) - FROM[s], BITS[s]) } }
            for (i, n) in n.iter().enumerate().rev() { let t = table[entry(n.0).0]; out.code(i, t >> 16, t & 0xFFFF) }
        }
    }
    out.words.reverse();
    (out.x, out.words)
}
/// 16 numbers that are ready to be coded: their entries of the table and those of their signs, and which of them have more bits.
#[cfg(target_arch = "x86_64")]
#[derive(Clone, Copy, Default)]
struct Note { size: [u32; TEAM], sign: [u32; TEAM], bits: [(u16, u8); TEAM], more: bool }

/// 1 / chance, a little more: then the whole part of the product is right for all states.
#[cfg(target_arch = "x86_64")]
static SHARE: [f64; ONE as usize + 1] = { let mut t = [0.0; ONE as usize + 1]; let mut k = 1; while k < t.len() { t[k] = 1.0 / k as f64 * (1.0 + 1.0 / (1u64 << 50) as f64); k += 1 } t };
/// The places of the ones of a number at the end of eight.
#[cfg(target_arch = "x86_64")]
static LAST: [[u32; 8]; 256] = {
    let mut t = [[0; 8]; 256];
    let mut m = 0usize;
    while m < 256 { let (mut i, mut n) = (0, 8 - m.count_ones() as usize); while i < 8 { if m >> i & 1 == 1 { t[m][n] = i; n += 1 } i += 1 } m += 1 }
    t
};

/// What `stream` does for 16 whole blocks, with the same results.
/// # Safety
/// For a processor with AVX2; otherwise as `Spot::new`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt,popcnt")]
#[inline]
unsafe fn write_quick(spot: &Spot, m: &Model, table: &[u32], out: &mut Out, notes: &mut [Note]) {
    use std::arch::x86_64::*;
    let l = spot.l;
    let guess = m.guess[spot.sign / l.n];
    let all = |v: i32| _mm256_set1_epi32(v);
    let zero = _mm256_setzero_si256();
    let bits = |e: __m256i| _mm256_castps_si256(_mm256_cvtepi32_ps(_mm256_min_epi32(_mm256_max_epi32(e, _mm256_set1_epi32(1)), _mm256_set1_epi32((1 << 24) - 1))));
    let clamp = |v: __m256i, top: i32| _mm256_min_epi32(_mm256_max_epi32(v, _mm256_setzero_si256()), _mm256_set1_epi32(top));
    let trust: [i32; TRUST] = std::array::from_fn(|k| m.trust[k] as i32);
    for j in 1..l.n {
        let (e, z) = spot.expect_quick(m.weights.get_unchecked(spot.key + j), m.signs.get_unchecked(spot.sign + j), j, guess);
        let n = notes.get_unchecked_mut(j);
        let v = _mm256_loadu_si256(spot.here.add(j * spot.s).cast());
        let base = all(((spot.colour * 4 + *l.order.zone.get_unchecked(j) as usize) * SYMBOLS) as i32);
        let mut c = [0u32; TEAM];
        let mut large = 0;
        for h in 0..2 {
            let v = _mm256_cvtepi16_epi32(if h == 0 { _mm256_castsi256_si128(v) } else { _mm256_extracti128_si256::<1>(v) });
            let size = _mm256_abs_epi32(v);
            let level = clamp(_mm256_sub_epi32(_mm256_srli_epi32::<20>(bits(e[h])), all((127 << 3) + 56)), LEVELS as i32 - 1);
            let at = _mm256_add_epi32(_mm256_slli_epi32::<7>(level), base);
            _mm256_storeu_si256(c.as_mut_ptr().add(8 * h).cast(), at);
            large |= _mm256_movemask_epi8(_mm256_cmpgt_epi32(size, all(7)));
            _mm256_storeu_si256(n.size.as_mut_ptr().add(8 * h).cast(), size);
            let p = if guess {
                let log = |v: __m256i| _mm256_srli_epi32::<22>(bits(v));
                let sum = _mm256_add_epi32(log(_mm256_abs_epi32(z[h])), log(_mm256_slli_epi32::<12>(_mm256_min_epi32(size, all(TOP)))));
                let k = clamp(_mm256_add_epi32(_mm256_sub_epi32(sum, _mm256_slli_epi32::<1>(log(e[h]))), all(26)), TRUST as i32 - 1);
                _mm256_i32gather_epi32::<4>(trust.as_ptr(), k)
            } else { all(ONE as i32 / 2) };
            let miss = _mm256_xor_si256(_mm256_cmpgt_epi32(zero, v), _mm256_cmpgt_epi32(zero, z[h]));
            let no = _mm256_or_si256(_mm256_sub_epi32(all(ONE as i32), p), _mm256_slli_epi32::<16>(p));
            let sign = _mm256_andnot_si256(_mm256_cmpeq_epi32(size, zero), _mm256_blendv_epi8(p, no, miss));
            _mm256_storeu_si256(n.sign.as_mut_ptr().add(8 * h).cast(), sign);
        }
        // (What is too rare for a chance of its own is written as the last symbol.)
        n.more = large != 0;
        if !n.more { for i in 0..TEAM { let t = *table.get_unchecked((c[i] + n.size[i]) as usize); if t & 0xFFFF == 0 { n.more = true } } }
        if n.more {
            for i in 0..TEAM {
                let (size, mut s) = (n.size[i], symbol(n.size[i]));
                if table[c[i] as usize + s] & 0xFFFF == 0 { s = SYMBOLS - 1 }
                n.bits[i] = ((size - FROM[s]) as u16, BITS[s] as u8);
                n.size[i] = table[c[i] as usize + s];
            }
        } else { for i in 0..TEAM { n.size[i] = *table.get_unchecked((c[i] + n.size[i]) as usize) } }
    }
    // Two words for every number are enough, and two more for a large one.
    let mut x = [_mm256_loadu_si256(out.x.as_ptr().cast()), _mm256_loadu_si256(out.x.as_ptr().add(8).cast())];
    let most = l.n * TEAM * 4 + 16;
    // Words are written from the end of this to its start.
    out.room.resize(most, 0);
    let words = out.room.as_mut_ptr();
    let mut at = most;
    #[inline(always)]
    unsafe fn code(x: &mut __m256i, t: *const u32, words: *mut u16, at: &mut usize) {
        let t = _mm256_loadu_si256(t.cast());
        let c = _mm256_and_si256(t, _mm256_set1_epi32(0xFFFF));
        let v = *x;
        // (A chance of 0 stands for nothing to code.)
        let none = _mm256_cmpeq_epi32(c, _mm256_setzero_si256());
        let full = _mm256_andnot_si256(none, _mm256_xor_si256(_mm256_cmpgt_epi32(c, _mm256_srli_epi32::<20>(v)), _mm256_set1_epi32(-1)));
        let k = _mm256_movemask_ps(_mm256_castsi256_ps(full)) as usize;
        let low = _mm256_permutevar8x32_epi32(_mm256_and_si256(v, _mm256_set1_epi32(0xFFFF)), _mm256_loadu_si256(LAST[k].as_ptr().cast()));
        _mm_storeu_si128(words.add(*at - 8).cast(), _mm_packus_epi32(_mm256_castsi256_si128(low), _mm256_extracti128_si256::<1>(low)));
        *at -= k.count_ones() as usize;
        let v = _mm256_blendv_epi8(v, _mm256_srli_epi32::<16>(v), full);
        let c8: [u32; 8] = std::mem::transmute(c);
        let share = |k: usize| _mm256_set_pd(*SHARE.get_unchecked(c8[k + 3] as usize), *SHARE.get_unchecked(c8[k + 2] as usize), *SHARE.get_unchecked(c8[k + 1] as usize), *SHARE.get_unchecked(c8[k] as usize));
        let part = |v: __m128i, s: __m256d| _mm256_cvttpd_epi32(_mm256_mul_pd(_mm256_add_pd(_mm256_cvtepi32_pd(_mm_xor_si128(v, _mm_set1_epi32(i32::MIN))), _mm256_set1_pd(2147483648.0)), s));
        let q = _mm256_set_m128i(part(_mm256_extracti128_si256::<1>(v), share(4)), part(_mm256_castsi256_si128(v), share(0)));
        let new = _mm256_add_epi32(_mm256_add_epi32(v, _mm256_srli_epi32::<16>(t)), _mm256_mullo_epi32(q, _mm256_sub_epi32(_mm256_set1_epi32(ONE as i32), c)));
        *x = _mm256_blendv_epi8(new, v, none);
    }
    for n in notes[1..l.n].iter().rev() {
        code(&mut x[1], n.sign.as_ptr().add(8), words, &mut at);
        code(&mut x[0], n.sign.as_ptr(), words, &mut at);
        if n.more {
            let mut y = std::mem::transmute::<[__m256i; 2], [u32; TEAM]>(x);
            for i in (0..TEAM).rev() {
                let (v, b) = (n.bits[i].0 as u32, n.bits[i].1 as u32);
                if b == 0 { continue }
                if y[i] >> (32 - b) > 0 { at -= 1; *words.add(at) = y[i] as u16; y[i] >>= 16 }
                y[i] = y[i] << b | v;
            }
            x = std::mem::transmute::<[u32; TEAM], [__m256i; 2]>(y);
        }
        code(&mut x[1], n.size.as_ptr().add(8), words, &mut at);
        code(&mut x[0], n.size.as_ptr(), words, &mut at);
    }
    _mm256_storeu_si256(out.x.as_mut_ptr().cast(), x[0]);
    _mm256_storeu_si256(out.x.as_mut_ptr().add(8).cast(), x[1]);
    out.words.extend(out.room[at..].iter().rev());
}
quick! { fn quick_stream(l: &Layout, m: &Model, table: &[u32], f: &Frame, old: Option<&Frame>, around: &Around, k: usize) -> Stream = stream::<false>, stream::<true> }

/// All streams of a frame, on this thread.
pub fn streams(l: &Layout, m: &Model, f: &Frame, old: Option<&Frame>, around: &Around) -> Vec<Stream> {
    let table = both(&m.chances);
    (0..l.streams()).map(|k| quick_stream(l, m, &table, f, old, around, k)).collect()
}

/// The averages and the streams of a frame.
pub fn write(l: &Layout, m: &Model, f: &Frame, old: Option<&Frame>, streams: &[Stream], out: &mut Vec<u8>) {
    let means = write_means(l, m, f, old);
    let number = |v: u32, out: &mut Vec<u8>| out.extend_from_slice(&v.to_le_bytes());
    number(means.1.len() as u32, out);
    for s in streams { number(s.1.len() as u32, out) }
    number(means.0, out);
    for s in streams { s.0.iter().for_each(|x| number(*x, out)) }
    for w in std::iter::once(&means.1).chain(streams.iter().map(|s| &s.1)) { out.extend(w.iter().flat_map(|w| w.to_le_bytes())) }
}

/// Reading: for every context where each symbol starts, and ONE. One comparison finds the symbol, and what is needed of it is next to it.
struct Reading { rows: Vec<Row> }
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Row([u16; 32]);
impl Reading {
    fn new(chances: &[u16]) -> Self {
        Reading { rows: both(chances).chunks(SYMBOLS).map(|c| Row(std::array::from_fn(|k| if k < SYMBOLS { (c[k] >> 16) as u16 } else { ONE as u16 }))).collect() }
    }
}

struct In<'a> { x: [u32; TEAM], w: &'a [u16], at: usize }
/// So many words can be read before somebody looks if there are any.
const SPARE: usize = 64;

impl In<'_> {
    #[inline(always)]
    fn next(&mut self, x: u32) -> u32 { if x < 1 << 16 { self.at += 1; x << 16 | self.w[self.at - 1] as u32 } else { x } }
}

/// Reads the numbers of 16 blocks (or fewer, at the end of a row).
/// # Safety
/// As `Spot::new`; the table must be for all contexts.
#[inline(always)]
unsafe fn read_team<const AVX: bool>(spot: &Spot, m: &Model, t: &Reading, r: &mut In, live: usize) -> Option<()> {
    let l = spot.l;
    let guess = m.guess[spot.sign / l.n];
    for j in 1..l.n {
        if r.at + SPARE > r.w.len() { return None }
        let (e, z) = spot.expect::<AVX>(m, j, guess);
        let mut size = [0u32; TEAM];
        let mut sym = [0usize; TEAM];
        for i in 0..live {
            let (c, x) = (spot.context(e[i], j), r.x[i]);
            let slot = x & (ONE - 1);
            let row = &t.rows[c].0;
            let s = row[1..SYMBOLS].iter().filter(|&&e| e as u32 <= slot).count();
            let (from, to) = (row[s] as u32, row[s + 1] as u32);
            r.x[i] = r.next(to.wrapping_sub(from).wrapping_mul(x >> 12).wrapping_add(slot).wrapping_sub(from));
            sym[i] = s;
        }
        for i in 0..live {
            let b = BITS[sym[i]];
            size[i] = FROM[sym[i]];
            if b > 0 { let x = r.x[i]; size[i] += x & ((1 << b) - 1); r.x[i] = r.next(x >> b) }
        }
        for i in 0..live {
            let mut v = 0;
            if size[i] > 0 {
                let p = if guess { m.trust[trust(z[i], size[i], e[i])] as u32 } else { ONE / 2 };
                let (x, slot) = (r.x[i], r.x[i] & (ONE - 1));
                let hit = slot < p;
                r.x[i] = r.next(if hit { p * (x >> 12) + slot } else { (ONE - p) * (x >> 12) + slot - p });
                v = if hit == (z[i] < 0) { (size[i] as i16).wrapping_neg() } else { size[i] as i16 };
            }
            *spot.here.add(j * spot.s + i) = v;
        }
    }
    Some(())
}

#[inline(always)]
fn read_streams<const AVX: bool>(l: &Layout, m: &Model, f: &mut Frame, old: Option<&Frame>, around: &Around, r: &mut [In]) -> Option<()> {
    let t = Reading::new(&m.chances);
    let v = f.v.as_mut_ptr();
    let which: Vec<usize> = (0..l.streams()).flat_map(|k| l.rows(k).map(move |_| k)).collect();
    for p in 0..l.planes() { for half in 0..2 { for y in 0..l.shape.high {
        let count = l.count(p, y, half);
        for i in (0..count).step_by(TEAM) {
            // SAFETY: the frames have all numbers, and only the blocks of this half are written, which are not read by others of it.
            unsafe {
                let spot = Spot::new(l, around, v, old.map(|o| o.v.as_ptr()), p, y, half, i);
                let live = (count - i).min(TEAM);
                #[cfg(target_arch = "x86_64")]
                if AVX && live == TEAM { read_quick(&spot, m, &t, &mut r[which[y]])?; continue }
                read_team::<AVX>(&spot, m, &t, &mut r[which[y]], live)?;
            }
        }
        l.edges(v, p, y, half);
    } } }
    Some(())
}
fn read_streams_plain(l: &Layout, m: &Model, f: &mut Frame, old: Option<&Frame>, around: &Around, r: &mut [In]) -> Option<()> { read_streams::<false>(l, m, f, old, around, r) }
quick! { fn quick_read(l: &Layout, m: &Model, f: &mut Frame, old: Option<&Frame>, around: &Around, r: &mut [In]) -> Option<()> = read_streams_plain, read_streams::<true> }

/// Restores a frame whose `quality` is known. All else in it must be 0. Returns how many bytes it was.
pub fn read(l: &Layout, m: &Model, d: &[u8], f: &mut Frame, old: Option<&Frame>) -> Option<usize> { read_with(l, m, d, f, old, quick_read) }
type Streams = fn(&Layout, &Model, &mut Frame, Option<&Frame>, &Around, &mut [In]) -> Option<()>;
fn read_with(l: &Layout, m: &Model, d: &[u8], f: &mut Frame, old: Option<&Frame>, streams: Streams) -> Option<usize> {
    let s = l.streams();
    let number = |k: usize| Some(u32::from_le_bytes(d.get(4 * k..4 * k + 4)?.try_into().ok()?));
    let sizes: Vec<usize> = (0..=s).map(|k| number(k).map(|n| n as usize)).collect::<Option<_>>()?;
    let mut at = 4 * (s + 2 + s * TEAM);
    let all = sizes.iter().try_fold(0usize, |a, n| a.checked_add(*n))?;
    let bytes = d.get(at..at.checked_add(all.checked_mul(2)?)?)?;
    let mut words = vec![0u16; all + (s + 1) * SPARE];
    let (mut from, mut starts) = (0, Vec::new());
    for n in &sizes {
        for (w, b) in words[from..from + n].iter_mut().zip(bytes[at - 4 * (s + 2 + s * TEAM)..].chunks_exact(2)) { *w = u16::from_le_bytes([b[0], b[1]]) }
        starts.push(from..from + n + SPARE);
        from += n + SPARE;
        at += 2 * n;
    }
    read_means(l, m, f, old, number(s + 1)?, &words[starts[0].clone()])?;
    let around = Around::new(l, f, old);
    let mut r: Vec<In> = (0..s).map(|k| Some(In { x: { let mut x = [0; TEAM]; for (i, x) in x.iter_mut().enumerate() { *x = number(s + 2 + k * TEAM + i)? } x }, w: &words[starts[k + 1].clone()], at: 0 })).collect::<Option<_>>()?;
    streams(l, m, f, old, &around, &mut r)?;
    // Every stream must have used up its words, and end as the packing began.
    r.iter().zip(&sizes[1..]).all(|(r, n)| r.at == *n && r.x == [1 << 16; TEAM]).then_some(at)
}

#[cfg(target_arch = "x86_64")]
static SPREAD: [[u32; 8]; 256] = {
    let mut t = [[0; 8]; 256];
    let mut m = 0;
    while m < 256 { let (mut i, mut n) = (0, 0); while i < 8 { t[m][i] = n; if m >> i & 1 == 1 { n += 1 } i += 1 } m += 1 }
    t
};

/// `read_team` for 16 whole blocks, with the same results.
/// # Safety
/// As `read_team`, for a processor with AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt,popcnt")]
#[inline]
unsafe fn read_quick(spot: &Spot, m: &Model, t: &Reading, r: &mut In) -> Option<()> {
    use std::arch::x86_64::*;
    let l = spot.l;
    let guess = m.guess[spot.sign / l.n];
    let all = |v: i32| _mm256_set1_epi32(v);
    let (zero, one, slots) = (_mm256_setzero_si256(), all(-1), all(ONE as i32 - 1));
    let trust: [i32; TRUST] = std::array::from_fn(|k| m.trust[k] as i32);
    let mut x = [_mm256_loadu_si256(r.x.as_ptr().cast()), _mm256_loadu_si256(r.x.as_ptr().add(8).cast())];
    let (words, mut at) = (r.w.as_ptr(), r.at);
    // The next word for those that are too small.
    let more = |x: __m256i, who: __m256i, at: &mut usize| {
        let low = _mm256_and_si256(_mm256_cmpeq_epi32(_mm256_min_epu32(x, _mm256_set1_epi32(0xFFFF)), x), who);
        let k = _mm256_movemask_ps(_mm256_castsi256_ps(low)) as usize;
        let w = _mm256_permutevar8x32_epi32(_mm256_cvtepu16_epi32(_mm_loadu_si128(words.add(*at).cast())), _mm256_loadu_si256(SPREAD[k].as_ptr().cast()));
        *at += k.count_ones() as usize;
        _mm256_blendv_epi8(x, _mm256_or_si256(_mm256_slli_epi32::<16>(x), w), low)
    };
    let bits = |e: __m256i| _mm256_castps_si256(_mm256_cvtepi32_ps(_mm256_min_epi32(_mm256_max_epi32(e, _mm256_set1_epi32(1)), _mm256_set1_epi32((1 << 24) - 1))));
    let clamp = |v: __m256i, top: i32| _mm256_min_epi32(_mm256_max_epi32(v, _mm256_setzero_si256()), _mm256_set1_epi32(top));
    for j in 1..l.n {
        if at + SPARE > r.w.len() { return None }
        let (e, z) = spot.expect_quick(m.weights.get_unchecked(spot.key + j), m.signs.get_unchecked(spot.sign + j), j, guess);
        let base = all((spot.colour * 4 + *l.order.zone.get_unchecked(j) as usize) as i32);
        let (mut c, mut q) = ([0u32; TEAM], [0u32; TEAM]);
        for h in 0..2 {
            let level = clamp(_mm256_sub_epi32(_mm256_srli_epi32::<20>(bits(e[h])), all((127 << 3) + 56)), LEVELS as i32 - 1);
            _mm256_storeu_si256(c.as_mut_ptr().add(8 * h).cast(), _mm256_add_epi32(_mm256_slli_epi32::<3>(level), base));
            _mm256_storeu_si256(q.as_mut_ptr().add(8 * h).cast(), _mm256_and_si256(x[h], slots));
        }
        // Where the symbol starts and where the next one does, and which one it is.
        let find = |i: usize| -> (i32, i32) {
            let row = t.rows.as_ptr().add(c[i] as usize).cast::<u16>();
            // (All but the last start later than this number: the last always counts as larger.)
            let more = _mm256_cmpgt_epi16(_mm256_loadu_si256(row.add(1).cast()), _mm256_set1_epi16(q[i] as i16));
            let k = (_mm256_movemask_epi8(more) as u32).trailing_zeros() / 2;
            (row.add(k as usize).cast::<i32>().read_unaligned(), k as i32)
        };
        let mut size = [zero; 2];
        for h in 0..2 {
            let four = |i: usize| {
                let (a, b, c, d) = (find(i), find(i + 1), find(i + 2), find(i + 3));
                (_mm_insert_epi32::<3>(_mm_insert_epi32::<2>(_mm_insert_epi32::<1>(_mm_cvtsi32_si128(a.0), b.0), c.0), d.0), a.1 | b.1 << 8 | c.1 << 16 | d.1 << 24)
            };
            let (a, b) = (four(8 * h), four(8 * h + 4));
            let pair = _mm256_set_m128i(b.0, a.0);
            size[h] = _mm256_cvtepu8_epi32(_mm_insert_epi32::<1>(_mm_cvtsi32_si128(a.1), b.1));
            let from = _mm256_and_si256(pair, all(0xFFFF));
            let slot = _mm256_and_si256(x[h], slots);
            let v = _mm256_mullo_epi32(_mm256_sub_epi32(_mm256_srli_epi32::<16>(pair), from), _mm256_srli_epi32::<12>(x[h]));
            x[h] = more(_mm256_sub_epi32(_mm256_add_epi32(v, slot), from), one, &mut at);
        }
        if _mm256_testz_si256(_mm256_or_si256(size[0], size[1]), all(8)) == 0 {
            // Large numbers have more bits. They are rare.
            let mut y = std::mem::transmute::<[__m256i; 2], [u32; TEAM]>(x);
            let mut s = std::mem::transmute::<[__m256i; 2], [u32; TEAM]>(size);
            for i in 0..TEAM {
                let n = BITS[s[i] as usize & 15];
                let from = FROM[s[i] as usize & 15];
                if n > 0 {
                    s[i] = from + (y[i] & ((1 << n) - 1));
                    y[i] >>= n;
                    if y[i] < 1 << 16 { y[i] = y[i] << 16 | *words.add(at) as u32; at += 1 }
                }
            }
            x = std::mem::transmute::<[u32; TEAM], [__m256i; 2]>(y);
            size = std::mem::transmute::<[u32; TEAM], [__m256i; 2]>(s);
        }
        let mut v = [zero; 2];
        for h in 0..2 {
            let some = _mm256_cmpgt_epi32(size[h], zero);
            if _mm256_testz_si256(some, some) == 1 { continue }
            let p = if guess {
                let log = |v: __m256i| _mm256_srli_epi32::<22>(bits(v));
                let sum = _mm256_add_epi32(log(_mm256_abs_epi32(z[h])), log(_mm256_slli_epi32::<12>(_mm256_min_epi32(size[h], all(TOP)))));
                // (254 is taken off every logarithm, and that of `e` comes twice: they cancel out.)
                let k = clamp(_mm256_add_epi32(_mm256_sub_epi32(sum, _mm256_slli_epi32::<1>(log(e[h]))), all(26)), TRUST as i32 - 1);
                _mm256_i32gather_epi32::<4>(trust.as_ptr(), k)
            } else { all(ONE as i32 / 2) };
            let (slot, high) = (_mm256_and_si256(x[h], slots), _mm256_srli_epi32::<12>(x[h]));
            let hit = _mm256_cmpgt_epi32(p, slot);
            let yes = _mm256_add_epi32(_mm256_mullo_epi32(p, high), slot);
            let no = _mm256_sub_epi32(_mm256_add_epi32(_mm256_mullo_epi32(_mm256_sub_epi32(all(ONE as i32), p), high), slot), p);
            x[h] = more(_mm256_blendv_epi8(x[h], _mm256_blendv_epi8(no, yes, hit), some), some, &mut at);
            let minus = _mm256_cmpeq_epi32(hit, _mm256_cmpgt_epi32(zero, z[h]));
            v[h] = _mm256_sub_epi32(_mm256_xor_si256(size[h], minus), minus);
        }
        _mm256_storeu_si256(spot.here.add(j * spot.s).cast(), _mm256_permute4x64_epi64::<0xD8>(_mm256_packs_epi32(v[0], v[1])));
    }
    _mm256_storeu_si256(r.x.as_mut_ptr().cast(), x[0]);
    _mm256_storeu_si256(r.x.as_mut_ptr().add(8).cast(), x[1]);
    r.at = at;
    Some(())
}

/// How the averages of a plane are predicted: from those around and from the frame before, then how far off that may be.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Mean { value: [i32; VALUES], size: [i32; MISSES] }
const VALUES: usize = 16;
const MISSES: usize = 10;
const MEANS: usize = 128;

struct Means<'a> { l: &'a Layout, p: usize, mean: *const i32, miss: *const i32, quality: &'a [u8], old: Option<&'a Frame> }

impl Means<'_> {
    /// What is known, all but the last as differences to the average of the block on the left; and that.
    #[inline(always)]
    unsafe fn known(&self, x: usize, y: usize) -> ([i32; VALUES], i32) {
        let (w, h, m) = (self.l.shape.wide[self.p], self.l.shape.high, self.l.mean[self.p]);
        let b = y * w + x;
        let q = self.quality[m + b];
        let scaled = |v: i32, from: u8| if from == q || from == 0 || q == 0 { v as i64 } else { (v as i64 * from as i64 + (q >> 1) as i64).div_euclid(q as i64) };
        let left = if x > 0 { b - 1 } else if y > 0 { b - w } else { usize::MAX };
        let up = if y > 0 { b - w } else { left };
        let at = |m: usize, b: usize| if b == usize::MAX { 0 } else { scaled(*self.mean.add(m + b), self.quality[m + b]) };
        let base = at(m, left);
        let mut g = [0i32; VALUES];
        let short = |v: i64| v.clamp(-(1 << 20), 1 << 20) as i32;
        g[0] = short(at(m, up) - base);
        g[1] = short(at(m, if x > 0 && y > 0 { b - w - 1 } else { up }) - base);
        g[2] = short(at(m, if y > 0 && x + 1 < w { b - w + 1 } else { up }) - base);
        g[3] = short(at(m, if x > 1 { b - 2 } else { left }) - base);
        g[4] = short(at(m, if y > 1 { b - 2 * w } else { up }) - base);
        g[5] = 1;
        let (right, down) = (if x + 1 < w { b + 1 } else { b }, if y + 1 < h { b + w } else { b });
        if let Some(o) = self.old {
            let at = |b: usize| scaled(o.mean[m + b], o.quality[m + b]);
            let here = at(b);
            let of = |b: usize| if b == usize::MAX { here } else { at(b) };
            g[6] = short(here - of(left)); g[7] = short(here - of(up)); g[8] = short(here - at(right)); g[9] = short(here - at(down)); g[10] = short(here - base);
        }
        let mates = self.l.mates(self.p);
        if mates > 0 {
            let m = self.l.mean[self.p - 1];
            let here = at(m, b);
            let of = |b: usize| if b == usize::MAX { here } else { at(m, b) };
            g[11] = short(here - of(left)); g[12] = short(here - of(up)); g[13] = short(here - at(m, right));
        }
        if mates > 1 {
            let m = self.l.mean[self.p - 2];
            let here = at(m, b);
            let of = |b: usize| if b == usize::MAX { here } else { at(m, b) };
            g[14] = short(here - of(left)); g[15] = short(here - of(up));
        }
        (g, base as i32)
    }
    #[inline(always)]
    unsafe fn guess(&self, m: &Mean, x: usize, y: usize) -> i32 {
        let (g, base) = self.known(x, y);
        base.wrapping_add((g.iter().zip(&m.value).map(|(a, b)| *a as i64 * *b as i64).sum::<i64>() + 2048 >> 12) as i32)
    }
    /// The misses around.
    #[inline(always)]
    unsafe fn misses(&self, x: usize, y: usize) -> [i32; MISSES] {
        let (w, m) = (self.l.shape.wide[self.p], self.l.mean[self.p]);
        let b = y * w + x;
        let at = |b: usize| (*self.miss.add(m + b)).unsigned_abs().min(1 << 14) as i32;
        let left = if x > 0 { at(b - 1) } else if y > 0 { at(b - w) } else { 64 };
        let up = if y > 0 { at(b - w) } else { left };
        let mates = self.l.mates(self.p);
        let mate = |k: usize| (*self.miss.add(self.l.mean[self.p - k] + b)).unsigned_abs().min(1 << 14) as i32;
        [left, up, if x > 0 && y > 0 { at(b - w - 1) } else { up }, if y > 0 && x + 1 < w { at(b - w + 1) } else { up }, if x > 1 { at(b - 2) } else { left }, if y > 1 { at(b - 2 * w) } else { up }, 1,
            self.old.map_or(0, |o| o.miss[m + b].unsigned_abs().min(1 << 14) as i32), if mates > 0 { mate(1) } else { 0 }, if mates > 1 { mate(2) } else { 0 }]
    }
    #[inline(always)]
    fn context(&self, m: &Mean, h: &[i32; MISSES]) -> usize {
        let e = h.iter().zip(&m.size).map(|(a, b)| *a as i64 * *b as i64).sum::<i64>().clamp(1, (1 << 24) - 1) as i32;
        (log(e, 21) - 28).clamp(0, MEANS as i32 / 2 - 1) as usize * 2 + (self.p > 0) as usize
    }
}

fn learn_means(l: &Layout, frames: &mut [Frame], m: &mut Model) {
    fn solve<const N: usize>(a: &[[f64; N]; N], b: &[f64; N]) -> [i32; N] {
        let (mut a, mut b) = (a.concat(), b.to_vec());
        for i in 0..N { a[i * N + i] = a[i * N + i] * 1.0001 + 1e-3 }
        crate::waves::solve(&mut a, &mut b);
        std::array::from_fn(|i| if b[i].is_finite() { ((b[i] * 256.0).round() * 16.0).clamp(-65536.0, 65536.0) as i32 } else { 0 })
    }
    fn add<const N: usize>(a: &mut ([[f64; N]; N], [f64; N]), g: &[i32; N], goal: f64, by: f64) {
        for i in 0..N { let q = g[i] as f64 * by; for j in 0..=i { a.0[i][j] += q * g[j] as f64 } a.1[i] += q * goal }
    }
    for p in 0..l.planes() { for old in [false, true] {
        let list: Vec<usize> = (0..frames.len()).filter(|k| (*k > 0) == old).collect();
        let (w, h) = (l.shape.wide[p], l.shape.high);
        let step = (list.len() * w * h / 60_000).max(1) | 1;
        let which = |k: usize| (k * 7 % step..w * h).step_by(step);
        let mut sum = ([[0f64; VALUES]; VALUES], [0f64; VALUES]);
        for &k in &list {
            let f = &frames[k];
            let s = Means { l, p, mean: f.mean.as_ptr(), miss: f.miss.as_ptr(), quality: &f.quality, old: old.then(|| &frames[k - 1]) };
            for b in which(k) {
                // SAFETY: all averages are there.
                let (g, base) = unsafe { s.known(b % w, b / w) };
                let busy = (g[0].abs() + g[1].abs() + g[2].abs() + g[3].abs() + g[7].abs()) as f64 / 5.0 + 1.0;
                add(&mut sum, &g, f.mean[l.mean[p] + b].wrapping_sub(base) as f64, 1.0 / (busy * busy));
            }
        }
        m.mean[p * 2 + old as usize].value = solve(&sum.0, &sum.1);
    } }
    for k in 0..frames.len() { for p in 0..l.planes() {
        let (w, h) = (l.shape.wide[p], l.shape.high);
        let miss: Vec<i32> = {
            let f = &frames[k];
            let s = Means { l, p, mean: f.mean.as_ptr(), miss: f.miss.as_ptr(), quality: &f.quality, old: (k > 0).then(|| &frames[k - 1]) };
            (0..w * h).map(|b| f.mean[l.mean[p] + b].wrapping_sub(unsafe { s.guess(&m.mean[p * 2 + (k > 0) as usize], b % w, b / w) })).collect()
        };
        frames[k].miss[l.mean[p]..][..w * h].copy_from_slice(&miss);
    } }
    let mut count = vec![[0f64; SYMBOLS]; MEANS];
    for p in 0..l.planes() { for old in [false, true] {
        let key = p * 2 + old as usize;
        m.mean[key].size = [600, 600, 600, 600, 200, 200, 2048, if old { 600 } else { 0 }, 0, 0];
        for round in 0..3 {
            let mut sum = ([[0f64; MISSES]; MISSES], [0f64; MISSES]);
            for (k, f) in frames.iter().enumerate() {
                if (k > 0) != old { continue }
                let s = Means { l, p, mean: f.mean.as_ptr(), miss: f.miss.as_ptr(), quality: &f.quality, old: old.then(|| &frames[k - 1]) };
                let w = l.shape.wide[p];
                for b in 0..w * l.shape.high {
                    // SAFETY: as above.
                    let h = unsafe { s.misses(b % w, b / w) };
                    let e = f.miss[l.mean[p] + b].unsigned_abs();
                    if round == 2 { count[s.context(&m.mean[key], &h)][symbol(e)] += 1.0; continue }
                    let likely = (h.iter().zip(&m.mean[key].size).map(|(a, b)| *a as f64 * *b as f64).sum::<f64>() / 4096.0).max(0.25);
                    add(&mut sum, &h, (e as f64).min(likely * 10.0), 1.0 / (likely * likely));
                }
            }
            if round < 2 { m.mean[key].size = solve(&sum.0, &sum.1) }
        }
    } }
    for (c, to) in count.iter().zip(m.mean_chances.chunks_mut(SYMBOLS)) { to.copy_from_slice(&chances(c)) }
}

/// The averages of a frame, and their stream.
fn write_means(l: &Layout, m: &Model, f: &Frame, old: Option<&Frame>) -> (u32, Vec<u16>) {
    let table = both(&m.mean_chances);
    let mut out = Out::new();
    for p in (0..l.planes()).rev() {
        let s = Means { l, p, mean: f.mean.as_ptr(), miss: f.miss.as_ptr(), quality: &f.quality, old };
        let (w, key) = (l.shape.wide[p], &m.mean[p * 2 + old.is_some() as usize]);
        for b in (0..w * l.shape.high).rev() {
            let e = f.miss[l.mean[p] + b];
            // SAFETY: all averages are there.
            let c = s.context(key, &unsafe { s.misses(b % w, b / w) }) * SYMBOLS;
            let size = e.unsigned_abs();
            let mut k = symbol(size);
            if table[c + k] & 0xFFFF == 0 { k = SYMBOLS - 1 }
            if size > 0 { out.plain(0, (e < 0) as u32, 1) }
            if k == SYMBOLS - 1 { out.plain(0, size >> 16, 16); out.plain(0, size & 0xFFFF, 16) } else if BITS[k] > 0 { out.plain(0, size - FROM[k], BITS[k]) }
            out.code(0, table[c + k] >> 16, table[c + k] & 0xFFFF);
        }
    }
    out.words.reverse();
    (out.x[0], out.words)
}

fn read_means(l: &Layout, m: &Model, f: &mut Frame, old: Option<&Frame>, state: u32, words: &[u16]) -> Option<()> {
    let table = both(&m.mean_chances);
    let mut r = In { x: [0; TEAM], w: words, at: 0 };
    let (mean, miss) = (f.mean.as_mut_ptr(), f.miss.as_mut_ptr());
    let mut x = state;
    for p in 0..l.planes() {
        let s = Means { l, p, mean, miss, quality: &f.quality, old };
        let (w, key) = (l.shape.wide[p], &m.mean[p * 2 + old.is_some() as usize]);
        for yy in 0..l.shape.high { for xx in 0..w {
            if r.at + SPARE > words.len() { return None }
            // SAFETY: only what is known already is read, and what is written is in the frame.
            unsafe {
                let c = s.context(key, &s.misses(xx, yy)) * SYMBOLS;
                let slot = x & (ONE - 1);
                let mut k = 0;
                while k + 1 < SYMBOLS && table[c + k + 1] >> 16 <= slot { k += 1 }
                let t = table[c + k];
                x = r.next((t & 0xFFFF).wrapping_mul(x >> 12).wrapping_add(slot).wrapping_sub(t >> 16));
                let mut plain = |bits: u32| { let v = x & ((1 << bits) - 1); x = r.next(x >> bits); v };
                let size = if k == SYMBOLS - 1 { plain(16) | plain(16) << 16 } else if BITS[k] > 0 { FROM[k] + plain(BITS[k]) } else { k as u32 };
                let e = if size > 0 && plain(1) == 1 { (size as i32).wrapping_neg() } else { size as i32 };
                let i = l.mean[p] + yy * w + xx;
                *miss.add(i) = e;
                *mean.add(i) = s.guess(key, xx, yy).wrapping_add(e);
            }
        } }
    }
    (r.at + SPARE == words.len() && x == 1 << 16).then_some(())
}

/// Learns from all frames and writes the model, then every frame. None if `stop` says so. (It gets the number of frames, once for each.)
/// Also says which card did it, if one did.
pub fn pack(l: &Layout, frames: &mut [Frame], stop: &dyn Fn(usize) -> bool) -> Option<(Vec<u8>, Option<usize>)> {
    let mut clock = std::time::Instant::now();
    let around: Vec<Around> = (0..frames.len()).map(|k| Around::new(l, &frames[k], k.checked_sub(1).map(|k| &frames[k]))).collect();
    crate::gpu::time("around", &mut clock);
    let mut m = begin(l, frames);
    crate::gpu::time("averages", &mut clock);
    if stop(usize::MAX) { return None }
    let (all, start) = (&*frames, &m);
    // The card does all this at once. Whatever it gives is checked by the processor in the end.
    let done = crate::pool::away(|| crate::gpu::with(2, l.whole * frames.len(), |g| { let mut m = start.clone(); g.tides(l, all, &around, &mut m).map(|s| (m, s, g.place)) }));
    crate::gpu::time("card", &mut clock);
    let card = done.as_ref().map(|d| d.2);
    let streams = match done {
        Some((model, s, _)) => { m = model; Some(s) }
        None => {
            for _ in 0..ROUNDS { if stop(usize::MAX) { return None } let s = quick_sums(l, frames, &around, &m); solved(l, &s, &mut m) }
            crate::gpu::time("weights", &mut clock);
            let c = quick_counts(l, frames, &around, &m);
            tables(l, &c, &mut m);
            crate::gpu::time("tables", &mut clock);
            None
        }
    };
    let model = write_model(l, &m, [true, frames.len() > 1]);
    let mut out = (model.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&model);
    for k in 0..frames.len() {
        if stop(frames.len()) { return None }
        let old = k.checked_sub(1).map(|k| &frames[k]);
        let own;
        let s = if let Some(s) = &streams { &s[k] } else { own = self::streams(l, &m, &frames[k], old, &around[k]); &own };
        write(l, &m, &frames[k], old, s, &mut out);
    }
    crate::gpu::time("streams", &mut clock);
    Some((out, card))
}

/// Reads frames one after the other.
pub struct Reader { pub l: Layout, m: Model, last: Option<Frame> }
impl Reader {
    /// The reader of this group. It is made for the first frame.
    pub fn of<'a>(r: &'a mut Option<Reader>, l: impl FnOnce() -> Option<Layout>, z: &mut &[u8], frames: u32) -> Option<&'a mut Reader> {
        let l = l()?;
        if r.is_none() {
            let n = u32::from_le_bytes(z.get(..4)?.try_into().ok()?) as usize;
            let m = read_model(&l, z.get(4..n.checked_add(4)?)?, [true, frames > 1])?;
            *z = &z[4 + n..];
            *r = Some(Reader { l, m, last: None });
            return r.as_mut();
        }
        r.as_mut().filter(|r| r.l.shape == l.shape)
    }
    /// A copy of the last frame, if somebody wants to see it later.
    pub fn before(&self, wanted: bool) -> Option<Frame> { self.last.clone().filter(|_| wanted) }
    pub fn now(&mut self) -> Option<(&Layout, &mut Frame)> { Some((&self.l, self.last.as_mut()?)) }
    /// How the last frame was predicted, for the window. `old`: the one before it.
    pub fn show(&self, old: Option<&Frame>, to: &crate::watch::Claim, kind: u32, cell: usize) {
        use crate::watch;
        let Some(f) = &self.last else { return };
        let (l, begun) = (&self.l, std::time::Instant::now());
        let around = &Around::new(l, f, old);
        let rows = l.shape.high.div_ceil(crate::pool::limit().max(1) * 2);
        crate::pool::parallel((0..l.shape.high.div_ceil(rows)).map(|k| move || {
            let part = k * rows..((k + 1) * rows).min(l.shape.high);
            to.run(k, watch::Sheet::new(kind, begun, cell, l.shape.wide[0] * cell, part.len() * cell), || self.show_rows(f, old, around, part));
        }).collect());
    }
    fn show_rows(&self, f: &Frame, old: Option<&Frame>, around: &Around, rows: std::ops::Range<usize>) {
        #[cfg(target_arch = "x86_64")]
        if crate::mix::quick() {
            #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
            unsafe fn quick(r: &Reader, f: &Frame, old: Option<&Frame>, around: &Around, rows: std::ops::Range<usize>) { r.show_rows_::<true>(f, old, around, rows) }
            // SAFETY: the processor was just checked.
            return unsafe { quick(self, f, old, around, rows) };
        }
        self.show_rows_::<false>(f, old, around, rows)
    }
    #[inline(always)]
    fn show_rows_<const AVX: bool>(&self, f: &Frame, old: Option<&Frame>, around: &Around, rows: std::ops::Range<usize>) {
        use crate::watch;
        let (l, m) = (&self.l, &self.m);
        let need = |c: u16| (ONE as f32 / c.max(1) as f32).log2();
        let costs: Vec<f32> = m.chances.iter().map(|c| need(*c)).collect();
        for p in 0..l.planes() {
            let (w, spread, key) = (l.shape.wide[p], l.shape.wide[0] / l.shape.wide[p], &m.mean[p * 2 + old.is_some() as usize]);
            let s = Means { l, p, mean: f.mean.as_ptr(), miss: f.miss.as_ptr(), quality: &f.quality, old };
            for y in rows.clone() {
                let mut bits = vec![0f32; w];
                for half in 0..2 { for i in (0..l.count(p, y, half)).step_by(TEAM) {
                    // SAFETY: all numbers are there, and nothing is written.
                    let spot = unsafe { Spot::new(l, around, f.v.as_ptr() as *mut i16, old.map(|o| o.v.as_ptr()), p, y, half, i) };
                    let signs = m.guess[p * 2 + old.is_some() as usize];
                    for j in 1..l.n {
                        let (e, z) = unsafe { spot.expect::<AVX>(m, j, signs) };
                        for t in 0..(l.count(p, y, half) - i).min(TEAM) {
                            let v = unsafe { *spot.here.add(j * spot.s + t) };
                            let size = v.unsigned_abs() as u32;
                            let k = symbol(size);
                            let sign = if v == 0 { 0.0 } else if signs { let right = m.trust[trust(z[t], size, e[t])]; need(if (z[t] < 0) == (v < 0) { right } else { ONE as u16 - right }) } else { 1.0 };
                            bits[2 * (i + t) + ((half + y) & 1)] += costs[spot.context(e[t], j) * SYMBOLS + k] + BITS[k] as f32 + sign;
                        }
                    }
                } }
                for x in 0..w {
                    let b = l.mean[p] + y * w + x;
                    let (q, miss) = (f.quality[b].max(1) as f32, f.miss[b]);
                    // SAFETY: all averages are there.
                    let (c, (g, base)) = unsafe { (s.context(key, &s.misses(x, y)) * SYMBOLS, s.known(x, y)) };
                    let k = symbol(miss.unsigned_abs());
                    let bits = bits[x] + need(m.mean_chances[c + k]) + BITS[k] as f32 + (miss != 0) as u32 as f32;
                    let (real, guess) = (f.mean[b] as f32 * q, f.mean[b].wrapping_sub(miss) as f32 * q);
                    let yy = y - rows.start;
                    if p < 3 { watch::block(x * spread, yy, spread, 1, p, real, guess, bits as f64) } else { watch::spend(x * spread, yy, spread, 1, bits as f64) }
                    if p == 0 && watch::wants_cell(x, yy) {
                        let v = |k: usize| key.value[k] as f32 / 4096.0;
                        let then = v(6) + v(7) + v(8) + v(9) + v(10);
                        let left = 1.0 - (0..5).map(v).sum::<f32>() - v(10);
                        let at = |k: usize| (g[k] + base) as f32 * q;
                        let mut known = vec![((0, -1), left, base as f32 * q), ((1, 0), v(0), at(0)), ((1, -1), v(1), at(1)), ((1, 1), v(2), at(2)), ((0, -2), v(3), at(3)), ((2, 0), v(4), at(4))];
                        if old.is_some() { known.push(((0, 0), then, at(10))) }
                        let cell = if l.shape.side == 16 { 16 } else { 8 };
                        let list = |f: fn(&((i8, i8), f32, f32)) -> f32| known.iter().map(f).collect::<Vec<f32>>();
                        watch::look(x * cell, yy * cell, guess, real, bits as f64, &known.iter().map(|k| k.0).collect::<Vec<_>>(), &list(|k| k.1), &list(|k| k.2));
                    }
                }
            }
        }
    }
    /// The next frame. `new` has its quality.
    pub fn next(&mut self, mut new: Frame, z: &mut &[u8]) -> Option<()> {
        let n = read(&self.l, &self.m, z, &mut new, self.last.as_ref())?;
        *z = &z[n..];
        self.last = Some(new);
        Some(())
    }
}

/// The model in few bytes.
pub fn write_model(l: &Layout, m: &Model, old: [bool; 2]) -> Vec<u8> { let mut c = Encoder::new(); code_model(l, &mut c, &mut m.clone(), old); c.finish() }
/// None if it is damaged. `old`: are there frames without and with one before?
pub fn read_model(l: &Layout, z: &[u8], old: [bool; 2]) -> Option<Model> {
    let mut m = Model::empty(l);
    code_model(l, &mut Decoder::new(z), &mut m, old);
    (m.chances.chunks(SYMBOLS).chain(m.mean_chances.chunks(SYMBOLS)).all(|c| c.iter().map(|v| *v as u32).sum::<u32>() == ONE && c[SYMBOLS - 1] > 0) && m.trust.iter().all(|t| (1..ONE as u16).contains(t))).then_some(m)
}

fn code_model<C: Coder>(l: &Layout, c: &mut C, m: &mut Model, old: [bool; 2]) {
    let t = &crate::coder::Tables::new();
    let mut mix = crate::mix::Mix::<3>::sized(4, 12);
    let hash = crate::mix::hash::<3>;
    let mut number = |c: &mut C, set: usize, a: i32, b: i32, v: i32| -> i32 {
        let at = mix.place([hash([1 + set as i32 * 8, a, 0]), hash([2 + set as i32 * 8, a, b]), hash([3 + set as i32 * 8, b, 0])]);
        let u = mix.number(c, t, set, &at, (v << 1 ^ v >> 31) as u32);
        (u >> 1) as i32 ^ -((u & 1) as i32)
    };
    for key in 0..l.planes() * 4 {
        if !old[key & 1] { continue }
        let (mut last, mut size) = ([0i32; TAPS], [3i32; TAPS]);
        for w in &mut m.weights[key * l.n + 1..(key + 1) * l.n] { for k in 0..TAPS {
            // A weight is often like that of the number before it.
            let d = number(c, 0, k as i32, 32 - size[k].leading_zeros() as i32, (w[k] / COARSE as i16) as i32 - last[k]);
            last[k] += d;
            size[k] = (size[k] * 3 + d.abs() * 4) / 4;
            last[k] = last[k].clamp(-2047, 2047);
            w[k] = (last[k] * COARSE as i32) as i16;
        } }
    }
    for key in 0..l.planes() * 2 {
        if !old[key & 1] { continue }
        m.guess[key] = number(c, 1, 50, 0, m.guess[key] as i32) != 0;
        if !m.guess[key] { m.signs[key * l.n..(key + 1) * l.n].fill([0; SIGNS]); continue }
        let (mut last, mut size) = ([0i32; SIGNS], [3i32; SIGNS]);
        for w in &mut m.signs[key * l.n + 1..(key + 1) * l.n] { for k in 0..SIGNS {
            let d = number(c, 1, k as i32, 32 - size[k].leading_zeros() as i32, (w[k] / COARSE as i16) as i32 - last[k]);
            last[k] = (last[k] + d).clamp(-2047, 2047);
            size[k] = (size[k] * 3 + d.abs() * 4) / 4;
            w[k] = (last[k] * COARSE as i32) as i16;
        } }
    }
    let mut before = ONE as i32 / 2;
    for t in &mut m.trust { let v = number(c, 1, 60, 0, (*t as i32 - before) / 8); before = (before + v * 8).clamp(8, ONE as i32 - 8); *t = before as u16 }
    for (key, w) in m.mean.iter_mut().enumerate() {
        if !old[key & 1] { continue }
        for (k, v) in w.value.iter_mut().chain(&mut w.size).enumerate() { *v = number(c, 2, k as i32, 0, *v / 16).wrapping_mul(16) }
    }
    for (step, list) in [(8, &mut m.chances), (2, &mut m.mean_chances)] {
        for k in 0..list.len() / SYMBOLS {
            let near: [i32; SYMBOLS] = std::array::from_fn(|s| if k >= step { list[(k - step) * SYMBOLS + s] as i32 } else { 0 });
            let row = &mut list[k * SYMBOLS..][..SYMBOLS];
            // The last chance follows from all others.
            let same = number(c, 3, 100, 0, (row.iter().zip(&near).all(|(a, b)| *a as i32 == *b)) as i32) != 0;
            if same { for (r, n) in row.iter_mut().zip(&near) { *r = *n as u16 } continue }
            let mut left = ONE as i32;
            for s in 0..SYMBOLS - 1 {
                let v = (near[s] + number(c, 3, s as i32, 32 - near[s].leading_zeros() as i32, row[s] as i32 - near[s])).clamp(0, left);
                row[s] = v as u16;
                left -= v;
            }
            row[SYMBOLS - 1] = left as u16;
        }
    }
}

/// Frames for the tests, as from a camera: many small numbers, a few large ones, much like the frame before.
pub fn sample(l: &Layout, n: usize) -> Vec<Frame> {
    let mut r = 7u32;
    let mut next = move |n: u32| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) % n };
    let mut all: Vec<Frame> = Vec::new();
    for t in 0..n {
        let mut f = l.empty();
        for p in 0..l.planes() { for y in 0..l.shape.high { for half in 0..2 { for i in 0..l.count(p, y, half) {
            let b = l.mean[p] + y * l.shape.wide[p] + 2 * i + ((half + y) & 1);
            f.quality[b] = if y % 7 == 3 { 9 } else { 6 + (t == 2) as u8 };
            f.mean[b] = (i * 9 + y * 5) as i32 + next(30) as i32 - if y == 5 { 70_000 } else { 0 };
            let busy = 1 + (i + y) as u32 % 9;
            for j in 1..l.n {
                let at = l.place(p, y, half) + j * l.stride[p] + i;
                let old = all.last().map_or(0, |o: &Frame| o.v[at]);
                let v = match next(4000) { 0 => 30000, 1 => -32768, 2 => 5000 + next(9000) as i32, 3 => -(next(900) as i32), _ => next(2 + busy * 40 / (j as u32 + 3)) as i32 };
                f.v[at] = if t > 0 && next(3) > 0 { old } else if next(2) == 0 { v as i16 } else { (-v).min(32767) as i16 };
            }
        } } } }
        l.all_edges(&mut f);
        all.push(f);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    fn diagonal(side: usize) -> Vec<(u8, u8)> { let mut z: Vec<(u8, u8)> = (0..side * side).map(|k| ((k % side) as u8, (k / side) as u8)).collect(); z.sort_by_key(|p| p.0 as usize + p.1 as usize); z }
    fn shapes() -> Vec<Layout> {
        [(8, vec![34, 34, 34], 5), (8, vec![66, 33, 33], 9), (16, vec![40, 40, 40, 40], 3), (8, vec![2, 2, 2], 2), (16, vec![64], 2)].into_iter().map(|(side, wide, high)| Layout::new(Shape { side, wide, high }, &diagonal(side)).unwrap()).collect()
    }
    #[test]
    fn frames_come_back() {
        for l in shapes() {
            let mut frames = sample(&l, 3);
            let around: Vec<Around> = (0..3).map(|k| Around::new(&l, &frames[k], k.checked_sub(1).map(|k| &frames[k]))).collect();
            let m = learn(&l, &mut frames, &around);
            let z = write_model(&l, &m, [true; 2]);
            let back = read_model(&l, &z, [true; 2]).unwrap();
            assert!(back.weights == m.weights, "weights");
            assert!(back.signs == m.signs && back.guess == m.guess && back.trust == m.trust, "signs");
            assert!(back.mean == m.mean && back.mean_chances == m.mean_chances, "averages");
            assert!(back == m);
            let table = both(&m.chances);
            let mut out = Vec::new();
            let mut ends = Vec::new();
            for k in 0..3usize {
                let old = k.checked_sub(1).map(|k| &frames[k]);
                let s = streams(&l, &m, &frames[k], old, &around[k]);
                let plain: Vec<Stream> = (0..l.streams()).map(|s| stream::<false>(&l, &m, &table, &frames[k], old, &around[k], s)).collect();
                assert!(s == plain);
                write(&l, &m, &frames[k], old, &s, &mut out);
                ends.push(out.len());
            }
            let (mut at, mut before): (usize, Option<Frame>) = (0, None);
            for k in 0..3usize {
                let mut f = Frame { quality: frames[k].quality.clone(), ..l.empty() };
                let mut plain = f.clone();
                assert!(read_with(&l, &m, &out[at..], &mut plain, before.as_ref(), read_streams_plain).is_some() && plain.v == frames[k].v);
                at += read(&l, &m, &out[at..], &mut f, before.as_ref()).unwrap();
                assert!(at == ends[k] && f.v == frames[k].v && f.mean == frames[k].mean && f.miss == frames[k].miss);
                before = Some(f);
            }
            // Damage gives an error or other numbers, and never anything worse.
            let mut r = 5u32;
            let mut next = |n: usize| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as usize % n };
            for k in 0..100 {
                let mut d = out[..ends[0]].to_vec();
                let i = next(if k % 3 == 0 { 200.min(d.len()) } else { d.len() });
                if k % 7 == 0 { d.truncate(i) } else { d[i] ^= 1 << next(8) }
                let mut f = Frame { quality: frames[0].quality.clone(), ..l.empty() };
                if d != out[..ends[0]] { assert!(read(&l, &m, &d, &mut f, None).is_none() || f.v != frames[0].v || f.mean != frames[0].mean) }
                let mut z = z.clone();
                let i = next(z.len());
                z[i] ^= 1 << next(8);
                if let Some(m) = read_model(&l, &z, [true; 2]) { let mut f = Frame { quality: frames[0].quality.clone(), ..l.empty() }; let _ = read(&l, &m, &out, &mut f, None); }
            }
        }
    }
}
