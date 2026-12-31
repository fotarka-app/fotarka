//! Pixel model for graphics cards. The pixels are coded in 64 passes, from coarse to fine; all pixels of a pass are
//! independent of each other, so that thousands of them are coded at once. Every pixel is predicted from the 32 nearest
//! known ones, with weights that were made for this photo. Only whole numbers are used, so that every graphics card and
//! every processor gets the same results. This is the version for processors; gpu.rs has the one for graphics cards.
use crate::{coder::*, pool::parallel};

pub const TAPS: usize = 32;
pub const NEAR: usize = 10; // known errors that tell how large the next one may be
pub const SETS: usize = 16;
pub const BLOCK: usize = 32; // all pixels of such a block use the same set of weights
pub const WEIGHTS: usize = TAPS + 2;
pub const PARTS: usize = NEAR + 5;
pub const CELLS: usize = 64 * 24;
pub const SIZES: usize = 64;
pub const CONTEXTS: usize = 3 * SIZES * 4;
pub const SYMBOLS: usize = 128;
pub const PASSES: usize = 64;
pub const ONE: u32 = 1 << 14; // the chances of all symbols together
const TOP: usize = 32;
/// Smaller pictures have their own methods.
pub const LEAST: usize = 256;
/// With fewer pixels than this, what is learned from the photo takes too much room, and there is little time to win.
const WORTH: usize = 4_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    pub step: usize, // this pass has every `step`th pixel of every `step`th row
    pub oy: usize,
    pub ox: usize,
    pub taps: Vec<(i32, i32)>, // the known pixels around, the nearest first: rows and columns
    pub own: [usize; 4],       // which of them have the same colour (or four times the first)
    pub class: usize,
}

impl Pass {
    pub fn rows(&self, h: usize) -> usize { (h - self.oy).div_ceil(self.step) }
    pub fn columns(&self, w: usize) -> usize { (w - self.ox).div_ceil(self.step) }
}

/// The order of the pixels of a Bayer sensor. `swap`: green is in the upper left corner.
pub fn passes(swap: bool) -> Vec<Pass> {
    let colours = if swap { [(0, 0), (1, 1), (0, 1), (1, 0)] } else { [(0, 1), (1, 0), (0, 0), (1, 1)] };
    let mut all: Vec<Pass> = Vec::new();
    let mut add = |step: usize, oy: usize, ox: usize| {
        // A pixel is known when it belongs to a pass that came before. All of them lie on a grid of half the step.
        let (half, reach) = ((step / 2).max(2) as i32, 6 * (step as i32 / 2).max(2));
        let mut found = Vec::new();
        for dy in -reach..=reach { for dx in -reach..=reach {
            if (dy.rem_euclid(half) > 1 && dy.rem_euclid(half) < half - 1) || (dx.rem_euclid(half) > 1 && dx.rem_euclid(half) < half - 1) { continue }
            let (y, x) = ((oy as i32 + dy).rem_euclid(1024) as usize, (ox as i32 + dx).rem_euclid(1024) as usize);
            if all.iter().any(|q| y % q.step == q.oy && x % q.step == q.ox) {
                let same = dy & 1 == 0 && dx & 1 == 0;
                found.push(((dy * dy + dx * dx) * if same { 2 } else { 5 }, dy, dx));
            }
        } }
        found.sort();
        let mut taps: Vec<_> = found.into_iter().take(TAPS).map(|f| (f.1, f.2)).collect();
        if let Some(&t) = taps.first() { taps.resize(TAPS, t) }
        let mut own = [0; 4];
        let same: Vec<usize> = (0..taps.len()).filter(|&k| taps[k].0 & 1 == 0 && taps[k].1 & 1 == 0).take(4).collect();
        if same.len() == 4 { own.copy_from_slice(&same) }
        all.push(Pass { step, oy, ox, taps, own, class: match step { 4 => 0, 8 => 1, _ => 2 } });
    };
    for c in colours { add(2 * TOP, c.0, c.1) }
    let mut s = TOP;
    while s > 1 {
        for c in colours { for o in [(s / 2, s / 2), (0, s / 2), (s / 2, 0)] { add(2 * s, 2 * o.0 + c.0, 2 * o.1 + c.1) } }
        s /= 2;
    }
    all
}

/// Everything that was learned from the picture.
#[derive(Clone, PartialEq)]
pub struct Model {
    pub width: usize,
    pub height: usize,
    pub max: u32,             // the largest pixel
    pub swap: bool,
    pub lanes: usize,         // independent streams
    pub mean: u32,
    pub groups: Vec<u8>,      // the set of weights of every block
    pub weights: Vec<i32>,    // for every pass and set
    pub scale: Vec<i32>,      // for every pass: how large the error is likely to be
    pub mend: Vec<i32>,       // for every pass: a correction of that
    pub chances: Vec<u32>,    // for every context: of each symbol, out of ONE
}

pub fn lanes(pixels: usize) -> usize { (pixels / 4096).next_power_of_two().clamp(256, 32768) }

/// 64 lanes work side by side in a part of the pass of their own: so many pixels has every part.
pub const TEAM: usize = 64;
#[inline(always)]
pub fn part(pixels: usize, lanes: usize) -> usize { pixels.div_ceil(lanes) * TEAM }

/// 32 times the logarithm, more or less.
#[inline(always)]
pub fn log32(v: u32) -> i32 {
    let v = v.max(1);
    let m = 31 - v.leading_zeros();
    (m << 5 | if m >= 5 { v >> (m - 5) & 31 } else { v << (5 - m) & 31 }) as i32
}

#[inline(always)]
pub fn root(v: u32) -> u32 {
    let mut r = (v as f32).sqrt() as u32;
    if r * r > v { r -= 1 }
    if (r + 1) * (r + 1) <= v { r += 1 }
    r
}

/// Errors are kept in this many 16ths of a step, so that they fit in 16 bits.
pub fn coarse(max: u32) -> u32 { (36 - max.leading_zeros()).saturating_sub(16) }

/// The lower bits that are stored as they are.
#[inline(always)]
pub fn low(size: usize) -> u32 { (size.saturating_sub(16) >> 2) as u32 }

struct Place { mu: i32, ruff: [i32; 2] }

/// Where a pixel is in the memory: row by row, or in 16 planes that have every fourth pixel of every fourth row each.
/// Then those of the finest passes are next to each other. The planes have all pixels with their highest bit changed.
#[derive(Clone, Copy)]
struct Layout { planes: bool, width: usize, size: usize }

impl Layout {
    fn rows(m: &Model) -> Self { Layout { planes: false, width: m.width, size: 0 } }
    fn planes(m: &Model) -> Self { let w = m.width.div_ceil(4); Layout { planes: true, width: w, size: w * m.height.div_ceil(4) + 48 } }
    /// So many numbers have all planes.
    fn whole(&self) -> usize { self.size * 16 + 64 }
    #[inline(always)]
    fn place(&self, y: usize, x: usize) -> usize { if self.planes { ((y & 3) * 4 + (x & 3)) * self.size + (y >> 2) * self.width + (x >> 2) } else { y * self.width + x } }
}

/// The weights of a pass as `many` needs them: for every set the pairs of weights, their sum, and the last two.
struct Sets(Vec<[[i32; 4]; TAPS / 2 + 3]>);
impl Sets {
    fn new(m: &Model, k: usize) -> Self {
        Sets((0..SETS).map(|g| {
            let w = &m.weights[(k * SETS + g) * WEIGHTS..][..WEIGHTS];
            std::array::from_fn(|k| [match k.checked_sub(TAPS / 2) {
                None => w[2 * k] & 0xFFFF | w[2 * k + 1] << 16,
                Some(0) => w[..TAPS].iter().fold(0i32, |s, w| s.wrapping_add(*w)),
                Some(1) => w[TAPS],
                _ => w[TAPS + 1] << 8,
            }; 4])
        }).collect())
    }
}

/// Memory for the planes. It is kept for the next photo, because new memory takes time.
static SPARE: std::sync::Mutex<Vec<Vec<u16>>> = std::sync::Mutex::new(Vec::new());
pub struct Room(Vec<u16>);
impl Room {
    fn new(n: usize) -> Self {
        let old = { let mut s = SPARE.lock().unwrap_or_else(|e| e.into_inner()); s.iter().position(|v| v.len() == n).map(|k| s.swap_remove(k)) };
        Room(old.unwrap_or_else(|| vec![0; n]))
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        let mut s = SPARE.lock().unwrap_or_else(|e| e.into_inner());
        if s.len() >= 6 { s.remove(0); }
        s.push(std::mem::take(&mut self.0));
    }
}

/// One place, with everything that is known around it.
struct View<'a> { m: &'a Model, p: &'a Pass, k: usize, at: Layout, flip: i32, away: [isize; TAPS], steps: [i32; TAPS], inner: (i32, i32, i32, i32), coarse: u32, least: u32 }

impl<'a> View<'a> {
    fn new(m: &'a Model, p: &'a Pass, k: usize, at: Layout) -> Self {
        let mut away = [0; TAPS];
        let far = (2 * TOP * 16).max(p.oy); // (any place that is far enough from the edges)
        let here = at.place(far + p.oy, far + p.ox) as isize;
        let mut b = (0, 0, 0, 0);
        for (a, t) in away.iter_mut().zip(&p.taps) {
            *a = at.place((far + p.oy).wrapping_add_signed(t.0 as isize), (far + p.ox).wrapping_add_signed(t.1 as isize)) as isize - here;
            b = (b.0.max(-t.0), b.1.max(t.0), b.2.max(-t.1), b.3.max(t.1));
        }
        if p.taps.is_empty() { b.0 = i32::MAX } // the first pixels know nothing
        let c = coarse(m.max);
        View { m, p, k, at, flip: if at.planes { 1 << 15 } else { 0 }, away, steps: away.map(|a| a as i32), inner: (b.0, m.height as i32 - b.1, b.2, m.width as i32 - b.3), coarse: c, least: (13107 >> c).max(1) }
    }
    #[inline(always)]
    fn inside(&self, y: usize, x: usize) -> bool { let (y, x, b) = (y as i32, x as i32, self.inner); y >= b.0 && y < b.1 && x >= b.2 && x < b.3 }
    /// The numbers around a place; those outside of the picture are like the nearest one inside.
    #[inline(always)]
    unsafe fn around<const N: usize>(&self, a: *const u16, y: usize, x: usize, none: i32, flip: i32) -> [i32; N] {
        let here = a.add(self.at.place(y, x));
        if self.inside(y, x) { return std::array::from_fn(|k| *here.offset(*self.away.get_unchecked(k)) as i32 ^ flip) }
        let mut v = [-1; N];
        for k in 0..N.min(self.p.taps.len()) {
            let (yy, xx) = (y as i32 + self.p.taps[k].0, x as i32 + self.p.taps[k].1);
            if yy >= 0 && yy < self.m.height as i32 && xx >= 0 && xx < self.m.width as i32 { v[k] = *here.offset(self.away[k]) as i32 ^ flip }
        }
        let first = v.iter().copied().find(|&v| v >= 0).unwrap_or(none);
        v.map(|v| if v < 0 { first } else { v })
    }
    #[inline(always)]
    fn differences(&self, v: &mut [i32; TAPS]) -> i32 {
        let o = &self.p.own;
        let b = (v[o[0]] + v[o[1]] + v[o[2]] + v[o[3]] + 2) >> 2;
        for v in v { *v -= b }
        b
    }
    #[inline(always)]
    fn weights(&self, y: usize, x: usize) -> &'a [i32; WEIGHTS] {
        let g = self.m.groups[y / BLOCK * self.m.width.div_ceil(BLOCK) + x / BLOCK] as usize & (SETS - 1);
        self.m.weights[(self.k * SETS + g) * WEIGHTS..][..WEIGHTS].try_into().unwrap()
    }
    /// The prediction in 16ths, and how much the pixels differ here.
    /// # Safety
    /// The place must be in the picture, and `px` have all of its pixels.
    #[inline(always)]
    unsafe fn predict(&self, px: *const u16, y: usize, x: usize) -> Place {
        let mut d: [i32; TAPS] = self.around(px, y, x, self.m.mean as i32, self.flip);
        let b = self.differences(&mut d);
        let w = self.weights(y, x);
        let mut sum = (w[TAPS].wrapping_mul(b) >> 6).wrapping_add(w[TAPS + 1] << 8);
        for k in 0..TAPS { sum = sum.wrapping_add(d[k].wrapping_mul(w[k])) }
        let near: i32 = d[..4].iter().map(|d| d.abs()).sum();
        let far: i32 = d[4..12].iter().map(|d| d.abs()).sum();
        Place { mu: (b << 4).wrapping_add(sum.wrapping_add(128) >> 8).clamp(0, (self.m.max << 4) as i32), ruff: [near >> 2, far >> 3] }
    }
    /// The prediction and the size of its error: `predict` and `size` in one, eight numbers at once.
    /// # Safety
    /// As `predict`, for a processor with AVX2. The place must be `inside`, and not in the last row that is.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    #[inline]
    unsafe fn both(&self, px: *const u16, err: *const u16, y: usize, x: usize) -> (i32, usize) {
        use std::arch::x86_64::*;
        let i = self.at.place(y, x);
        let (here, near) = (px.add(i), err.add(i));
        let own = |k: usize| *here.offset(*self.away.get_unchecked(self.p.own[k])) as i32 ^ self.flip;
        let b = (own(0) + own(1) + own(2) + own(3) + 2) >> 2;
        let (w, low, base) = (self.weights(y, x).as_ptr(), _mm256_set1_epi32(0xFFFF), _mm256_set1_epi32(b));
        let steps = |k: usize| _mm256_loadu_si256(self.steps.as_ptr().add(k).cast());
        let d: [__m256i; TAPS / 8] = std::array::from_fn(|k| _mm256_sub_epi32(_mm256_xor_si256(_mm256_and_si256(_mm256_i32gather_epi32::<2>(here.cast(), steps(8 * k)), low), _mm256_set1_epi32(self.flip)), base));
        let mut sum = _mm256_setzero_si256();
        for (k, d) in d.iter().enumerate() { sum = _mm256_add_epi32(sum, _mm256_mullo_epi32(*d, _mm256_loadu_si256(w.add(8 * k).cast()))) }
        let add = |v: __m128i| { let v = _mm_add_epi32(v, _mm_unpackhi_epi64(v, v)); _mm_cvtsi128_si32(_mm_add_epi32(v, _mm_shuffle_epi32::<1>(v))) };
        let all = |v: __m256i| add(_mm_add_epi32(_mm256_castsi256_si128(v), _mm256_extracti128_si256::<1>(v)));
        let sum = all(sum).wrapping_add((*w.add(TAPS)).wrapping_mul(b) >> 6).wrapping_add(*w.add(TAPS + 1) << 8);
        let mu = (b << 4).wrapping_add(sum.wrapping_add(128) >> 8).clamp(0, (self.m.max << 4) as i32);
        let (r0, r1) = (_mm256_abs_epi32(d[0]), _mm256_abs_epi32(d[1]));
        let ruff = add(_mm256_castsi256_si128(r0)) >> 2;
        let far = add(_mm_add_epi32(_mm256_extracti128_si256::<1>(r0), _mm256_castsi256_si128(r1))) >> 3;
        let e = _mm256_and_si256(_mm256_i32gather_epi32::<2>(near.cast(), steps(0)), low);
        let (e8, e9) = (*near.offset(self.away[8]) as i32, *near.offset(self.away[9]) as i32);
        let s = self.m.scale.get_unchecked(self.k * PARTS..).as_ptr();
        let m = |v: i32, k: usize| v.wrapping_mul(*s.add(k));
        let sum = all(_mm256_mullo_epi32(e, _mm256_loadu_si256(s.cast()))).wrapping_add(m(e8, 8)).wrapping_add(m(e9, 9)).wrapping_add(m(ruff, NEAR)).wrapping_add(m(far, NEAR + 1))
            .wrapping_add(m(root(mu as u32) as i32, NEAR + 2)).wrapping_add(m(mu >> 6, NEAR + 3)).wrapping_add(*s.add(NEAR + 4));
        (mu, self.sized((sum.max(0) as u32).max(self.least), (all(e) + e8 + e9) as u32))
    }
    /// The same for 16 pixels of one of the finest passes. `s` is their distance in the planes. Every four of them are in
    /// one block: `sets` has the weights of each, as `Sets` keeps them. Without `FULL` there are no sizes.
    /// # Safety
    /// As `both`; the last of the 16 must be inside as well.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    #[inline]
    unsafe fn many<const S: usize, const FULL: bool>(&self, here: *const u16, near: *const u16, sets: [*const [i32; 4]; 4], mus: *mut i32, sizes: *mut i32) {
        use std::arch::x86_64::*;
        let all = |v: i32| _mm256_set1_epi32(v);
        let (zero, flip) = (_mm256_setzero_si256(), _mm256_set1_epi16(i16::MIN));
        // 16 numbers. With S = 2 they are in the order 0-3 8-11 4-7 12-15.
        let load = |a: *const u16, k: usize| {
            let p: *const __m256i = a.offset(*self.away.get_unchecked(k)).cast();
            if S == 1 { return _mm256_loadu_si256(p) }
            let low = all(0xFFFF);
            _mm256_packus_epi32(_mm256_and_si256(_mm256_loadu_si256(p), low), _mm256_and_si256(_mm256_loadu_si256(p.add(1)), low))
        };
        let wide = |v: __m256i| (_mm256_unpacklo_epi16(v, zero), _mm256_unpackhi_epi16(v, zero));
        let two = |a: (__m256i, __m256i), b: (__m256i, __m256i)| (_mm256_add_epi32(a.0, b.0), _mm256_add_epi32(a.1, b.1));
        let row = |k: usize| {
            let get = |a: usize, b: usize| _mm256_inserti128_si256::<1>(_mm256_castsi128_si256(_mm_loadu_si128(sets[a].add(k).cast())), _mm_loadu_si128(sets[b].add(k).cast()));
            if S == 1 { (get(0, 2), get(1, 3)) } else { (get(0, 1), get(2, 3)) }
        };
        let o = &self.p.own;
        let own = |k: usize| wide(_mm256_xor_si256(load(here, o[k]), flip));
        let b = two(two(own(0), own(1)), two(own(2), own(3)));
        let b = (_mm256_srli_epi32::<2>(_mm256_add_epi32(b.0, all(2))), _mm256_srli_epi32::<2>(_mm256_add_epi32(b.1, all(2))));
        let base = _mm256_xor_si256(_mm256_packus_epi32(b.0, b.1), flip);
        let (mut r0, mut r1, mut sum) = ((zero, zero), (zero, zero), (zero, zero));
        for k in 0..TAPS / 2 {
            let (p, q, w) = (load(here, 2 * k), load(here, 2 * k + 1), row(k));
            sum = two(sum, (_mm256_madd_epi16(_mm256_unpacklo_epi16(p, q), w.0), _mm256_madd_epi16(_mm256_unpackhi_epi16(p, q), w.1)));
            if FULL && k < 6 {
                let d = |v: __m256i| wide(_mm256_sub_epi16(_mm256_max_epi16(v, base), _mm256_min_epi16(v, base)));
                let d = two(d(p), d(q));
                if k < 2 { r0 = two(r0, d) } else { r1 = two(r1, d) }
            }
        }
        // The pixels were taken without their base, and 32768 too low.
        let (w, f, g) = (row(TAPS / 2), row(TAPS / 2 + 1), row(TAPS / 2 + 2));
        let end = |b: __m256i, sum: __m256i, w: __m256i, f: __m256i, g: __m256i| {
            let sum = _mm256_add_epi32(sum, _mm256_mullo_epi32(_mm256_sub_epi32(all(1 << 15), b), w));
            let sum = _mm256_add_epi32(sum, _mm256_add_epi32(_mm256_srai_epi32::<6>(_mm256_mullo_epi32(b, f)), g));
            let mu = _mm256_add_epi32(_mm256_slli_epi32::<4>(b), _mm256_srai_epi32::<8>(_mm256_add_epi32(sum, all(128))));
            _mm256_min_epi32(_mm256_max_epi32(mu, zero), all((self.m.max << 4) as i32))
        };
        let mu = (end(b.0, sum.0, w.0, f.0, g.0), end(b.1, sum.1, w.1, f.1, g.1));
        let store = |to: *mut i32, v: (__m256i, __m256i)| {
            let v = if S == 1 { (_mm256_permute2x128_si256::<0x20>(v.0, v.1), _mm256_permute2x128_si256::<0x31>(v.0, v.1)) } else { v };
            _mm256_storeu_si256(to.cast(), v.0);
            _mm256_storeu_si256(to.add(8).cast(), v.1);
        };
        store(mus, mu);
        if !FULL { return }
        let s = self.m.scale.get_unchecked(self.k * PARTS..).as_ptr();
        let (mut sum, mut errors) = ((all(*s.add(NEAR + 4)), all(*s.add(NEAR + 4))), (zero, zero));
        for k in 0..NEAR {
            let (e, by) = (wide(load(near, k)), all(*s.add(k)));
            errors = two(errors, e);
            sum = two(sum, (_mm256_mullo_epi32(e.0, by), _mm256_mullo_epi32(e.1, by)));
        }
        let size = |mu: __m256i, r0: __m256i, r1: __m256i, mut sum: __m256i, errors: __m256i| {
            // The root, exactly: at first with a small error, then put right.
            let r = _mm256_cvttps_epi32(_mm256_sqrt_ps(_mm256_cvtepi32_ps(mu)));
            let r = _mm256_add_epi32(r, _mm256_cmpgt_epi32(_mm256_mullo_epi32(r, r), mu)); // 1 less if the square is too large
            let up = _mm256_add_epi32(r, all(1));
            let r = _mm256_add_epi32(up, _mm256_cmpgt_epi32(_mm256_mullo_epi32(up, up), mu));
            for (k, v) in [_mm256_srai_epi32::<2>(r0), _mm256_srai_epi32::<3>(r1), r, _mm256_srai_epi32::<6>(mu)].into_iter().enumerate() { sum = _mm256_add_epi32(sum, _mm256_mullo_epi32(v, all(*s.add(NEAR + k)))) }
            // `log32`, from the bits of a real number. Large ones lose their lowest bits first, so that nothing is rounded.
            let log = |v: __m256i| {
                let large = _mm256_cmpgt_epi32(v, all(0xFFFFFF));
                let v = _mm256_blendv_epi8(v, _mm256_srli_epi32::<8>(v), large);
                let l = _mm256_sub_epi32(_mm256_srli_epi32::<18>(_mm256_castps_si256(_mm256_cvtepi32_ps(v))), all(127 << 5));
                _mm256_add_epi32(l, _mm256_and_si256(large, all(8 << 5)))
            };
            let size = _mm256_max_epi32(sum, all(self.least as i32));
            let (a, c) = (log(size), log(_mm256_add_epi32(_mm256_mullo_epi32(errors, all(410)), all(self.least as i32))));
            let clamp = |v: __m256i, top: i32| _mm256_min_epi32(_mm256_max_epi32(v, zero), all(top));
            let cell = _mm256_add_epi32(_mm256_mullo_epi32(clamp(_mm256_srai_epi32::<4>(a), 63), all(24)), clamp(_mm256_add_epi32(_mm256_srai_epi32::<3>(_mm256_sub_epi32(c, a)), all(12)), 23));
            let mend = _mm256_i32gather_epi32::<4>(self.m.mend.get_unchecked(self.k * CELLS..).as_ptr(), cell);
            clamp(_mm256_sub_epi32(_mm256_srai_epi32::<3>(_mm256_add_epi32(_mm256_add_epi32(a, mend), all(4))), all((16 - self.coarse as i32) * 4 - 10)), SIZES as i32 - 1)
        };
        store(sizes, (size(mu.0, r0.0, r1.0, sum.0, errors.0), size(mu.1, r0.1, r1.1, sum.1, errors.1)));
    }
    #[inline(always)]
    fn error(&self, v: u16, mu: i32) -> u16 { (((v as i32) << 4).abs_diff(mu) >> self.coarse).min(65535) as u16 }
    #[inline(always)]
    fn parts(&self, e: &[i32; NEAR], p: &Place) -> [i32; PARTS] {
        let mut f = [0; PARTS];
        f[..NEAR].copy_from_slice(e);
        f[NEAR..].copy_from_slice(&[p.ruff[0], p.ruff[1], root(p.mu as u32) as i32, p.mu >> 6, 1]);
        f
    }
    /// How large the error is likely to be: 4096 times that, and the cell of its correction.
    #[inline(always)]
    fn likely(&self, f: &[i32; PARTS]) -> (u32, usize) {
        let s = &self.m.scale[self.k * PARTS..][..PARTS];
        let (mut sum, mut all) = (0i32, 0u32);
        for k in 0..PARTS { sum = sum.wrapping_add(f[k].wrapping_mul(s[k])) }
        for k in 0..NEAR { all += f[k] as u32 }
        let size = (sum.max(0) as u32).max(self.least);
        (size, self.cell(size, all))
    }
    #[inline(always)]
    fn cell(&self, size: u32, all: u32) -> usize {
        let (a, b) = (log32(size), log32(all * 410 + self.least));
        ((a >> 4).clamp(0, 63) * 24 + (((b - a) >> 3) + 12).clamp(0, 23)) as usize
    }
    #[inline(always)]
    fn sized(&self, size: u32, all: u32) -> usize {
        let l = log32(size) + self.m.mend[self.k * CELLS + self.cell(size, all)];
        (((l + 4) >> 3) - ((16 - self.coarse as i32) * 4 - 10)).clamp(0, SIZES as i32 - 1) as usize
    }
    /// Which size of errors to expect, in steps of a quarter of an octave.
    #[inline(always)]
    fn size(&self, f: &[i32; PARTS]) -> usize {
        self.sized(self.likely(f).0, f[..NEAR].iter().map(|&e| e as u32).sum())
    }
    #[inline(always)]
    fn context(&self, size: usize, mu: i32) -> usize { (self.p.class * SIZES + size) * 4 + (mu >> (2 + low(size)) & 3) as usize }
    /// The number of symbol 0, which is only for values that are far away.
    #[inline(always)]
    fn zero(size: usize, mu: i32) -> i32 { (mu >> (4 + low(size))) - SYMBOLS as i32 / 2 }
}

/// The same work for all parts of 0..n, on all threads. `f` gets the first and the last number of its part.
fn split<T: Send>(n: usize, f: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
    let parts = (crate::pool::limit().max(1) * 2).min(n.max(1));
    let f = &f;
    parallel((0..parts).map(|k| move || f(n * k / parts, n * (k + 1) / parts)).collect())
}

#[derive(Clone, Copy)]
struct Shared<T>(*mut T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}
impl<T> Shared<T> { fn get(&self) -> *mut T { self.0 } }

/// Solves a x = b. `a` is symmetric, and only its lower half is used.
pub fn solve(a: &mut [f64], b: &mut [f64]) {
    let n = b.len();
    let mean = (0..n).map(|i| a[i * n + i]).sum::<f64>() / n as f64;
    for i in 0..n { a[i * n + i] += mean * 1e-5 + 1e-9 }
    for i in 0..n { for j in 0..=i {
        let mut s = a[i * n + j];
        for k in 0..j { s -= a[i * n + k] * a[j * n + k] }
        a[i * n + j] = if i == j { s.max(1e-12).sqrt() } else { s / a[j * n + j] };
    } }
    for i in 0..n { for k in 0..i { b[i] -= a[i * n + k] * b[k] } b[i] /= a[i * n + i] }
    for i in (0..n).rev() { for k in i + 1..n { b[i] -= a[k * n + i] * b[k] } b[i] /= a[i * n + i] }
}

/// `solve` for four problems of the same size at once, with exactly the same results.
pub fn solve_four(a: &mut [[f64; 4]], b: &mut [[f64; 4]]) {
    #[cfg(target_arch = "x86_64")]
    if crate::mix::quick() {
        #[target_feature(enable = "avx2")]
        unsafe fn quick(a: &mut [[f64; 4]], b: &mut [[f64; 4]]) { four(a, b) }
        // SAFETY: the processor was just checked.
        return unsafe { quick(a, b) };
    }
    four(a, b)
}
#[inline(always)]
fn four(a: &mut [[f64; 4]], b: &mut [[f64; 4]]) {
    let n = b.len();
    let less = |s: &mut [f64; 4], x: &[f64; 4], y: &[f64; 4]| for l in 0..4 { s[l] -= x[l] * y[l] };
    let part = |s: &mut [f64; 4], x: &[f64; 4]| for l in 0..4 { s[l] /= x[l] };
    let mut mean = [0f64; 4];
    for i in 0..n { for l in 0..4 { mean[l] += a[i * n + i][l] } }
    for i in 0..n { for l in 0..4 { a[i * n + i][l] += mean[l] / n as f64 * 1e-5 + 1e-9 } }
    for i in 0..n { for j in 0..=i {
        let mut s = a[i * n + j];
        for (x, y) in a[i * n..][..j].iter().zip(&a[j * n..][..j]) { less(&mut s, x, y) }
        if i == j { for l in 0..4 { s[l] = s[l].max(1e-12).sqrt() } } else { part(&mut s, &a[j * n + j]) }
        a[i * n + j] = s;
    } }
    for i in 0..n { let mut s = b[i]; for k in 0..i { less(&mut s, &a[i * n + k], &b[k]) } part(&mut s, &a[i * n + i]); b[i] = s }
    for i in (0..n).rev() { let mut s = b[i]; for k in i + 1..n { less(&mut s, &a[k * n + i], &b[k]) } part(&mut s, &a[i * n + i]); b[i] = s }
}

/// Whole numbers for the weights that were found.
pub fn whole_weights(x: &[f64]) -> Vec<i32> {
    let r = |v: f64| if v.is_finite() { v.round().clamp(-32767.0, 32767.0) as i32 } else { 0 };
    x.iter().enumerate().map(|(k, &x)| r(match k { TAPS => x * 16384.0, k if k > TAPS => x * 32.0, _ => x * 4096.0 })).collect()
}
pub fn whole_scale(x: &[f64]) -> Vec<i32> { x.iter().map(|&x| if x.is_finite() { (x * 4096.0).round().clamp(-1e8, 1e8) as i32 } else { 0 }).collect() }

/// Chances out of ONE for these counts. Symbol 0 always has one.
pub fn chances(count: &[u32]) -> Vec<u32> {
    let all: u64 = count.iter().map(|&c| c as u64).sum::<u64>() + 1;
    let mut f: Vec<u32> = count.iter().enumerate().map(|(k, &c)| if c == 0 && k > 0 { 0 } else { ((c as u64 * ONE as u64 / all) as u32).max(1) }).collect();
    let sum: u32 = f.iter().sum();
    let big = (0..f.len()).max_by_key(|&k| f[k]).unwrap();
    // The rest goes to the most frequent one.
    f[big] = (f[big] + ONE).saturating_sub(sum).max(1);
    while f.iter().sum::<u32>() > ONE { let k = (0..f.len()).max_by_key(|&k| f[k]).unwrap(); f[k] -= 1 }
    if f[big] == ONE { f[big] -= 1; f[(big == 0) as usize] += 1 }
    f
}

/// The first sets of weights: blocks that are equally rough begin together.
pub fn first_groups(rough: &[f32]) -> Vec<u8> {
    let mut o: Vec<usize> = (0..rough.len()).collect();
    o.sort_by(|&a, &b| rough[a].total_cmp(&rough[b]).then(a.cmp(&b)));
    let mut g = vec![0u8; rough.len()];
    o.iter().enumerate().for_each(|(i, &b)| g[b] = (i * SETS / rough.len()) as u8);
    g
}

pub const ROUNDS: usize = 3;
/// Learning looks at no more than this many pixels of every pass.
/// Pixels of every pass that are looked at to learn from.
pub fn look(pixels: usize) -> usize { (pixels / 192).clamp(1 << 16, 1 << 18) }
/// Dark places are not more important than others just because their noise is small.
pub fn floor(max: u32) -> u32 { max / 16 + 4 }

/// What the weights are learned from: differences to the mean around, that mean, and a constant.
unsafe fn features(v: &View, px: *const u16, y: usize, x: usize) -> ([f32; WEIGHTS], f32, f32) {
    let mut d: [i32; TAPS] = v.around(px, y, x, v.m.mean as i32, 0);
    let b = v.differences(&mut d);
    let mut f = [0f32; WEIGHTS];
    for k in 0..TAPS { f[k] = d[k] as f32 }
    (f[TAPS], f[TAPS + 1]) = (b as f32 / 16.0, 2.0);
    let rough = f[..8].iter().map(|v| v.abs()).sum::<f32>() / 8.0;
    (f, *px.add(y * v.m.width + x) as f32 - b as f32, 1.0 / (rough * rough + b as f32 * 0.3 + floor(v.m.max) as f32))
}

/// Learns everything but the chances from the picture.
pub fn learn(px: &[u16], width: usize, height: usize, max: u32, swap: bool) -> Model {
    let (bw, bh) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
    let all = passes(swap);
    let mean = (px.iter().step_by(97).map(|&v| v as u64).sum::<u64>() / px.len().div_ceil(97) as u64) as u32;
    let mut m = Model { width, height, max, swap, lanes: lanes(px.len()), mean, groups: Vec::new(), weights: vec![0; PASSES * SETS * WEIGHTS], scale: vec![0; PASSES * PARTS], mend: vec![0; PASSES * CELLS], chances: Vec::new() };
    let rough: Vec<f32> = split(bh, |a, b| (a..b).flat_map(|r| (0..bw).map(move |c| {
        let (mut d, mut s, mut n) = (0u32, 0u32, 1u32);
        for y in r * BLOCK..((r + 1) * BLOCK).min(height - 2) { for x in c * BLOCK..((c + 1) * BLOCK).min(width - 2) {
            let v = px[y * width + x];
            d += v.abs_diff(px[y * width + x + 2]) as u32 + v.abs_diff(px[(y + 2) * width + x]) as u32;
            s += v as u32; n += 1;
        } }
        d as f32 / n as f32 / (s as f32 / n as f32 + 1.0).sqrt()
    })).collect::<Vec<_>>()).concat();
    m.groups = first_groups(&rough);
    let p = px.as_ptr() as usize;
    for round in 0..ROUNDS {
        let mut cost = vec![0f32; bw * bh * SETS];
        for (k, pass) in all.iter().enumerate() {
            if pass.taps.is_empty() { continue }
            const N: usize = WEIGHTS;
            let v = View::new(&m, pass, k, Layout::rows(&m));
            let rows = pass.rows(height);
            let skip = (rows * pass.columns(width)).div_ceil(look(px.len()));
            let sums = split(rows, |a, b| {
                let mut s = vec![0f64; SETS * N * (N + 1)];
                let mut part = vec![0f32; SETS * N * (N + 1)];
                for r in a..b {
                    if r % skip != 0 { continue }
                    let y = pass.oy + r * pass.step;
                    for x in (pass.ox..width).step_by(pass.step) {
                        // SAFETY: y and x are in the picture.
                        let (f, goal, much) = unsafe { features(&v, p as *const u16, y, x) };
                        let g = m.groups[y / BLOCK * bw + x / BLOCK] as usize * N * (N + 1);
                        for i in 0..N {
                            let q = f[i] * much;
                            for (d, f) in part[g + i * N..][..=i].iter_mut().zip(&f) { *d += q * f }
                            part[g + N * N + i] += q * goal;
                        }
                    }
                    s.iter_mut().zip(&mut part).for_each(|(s, p)| { *s += *p as f64; *p = 0.0 });
                }
                s
            });
            for g in 0..SETS {
                let mut t = vec![0f64; N * (N + 1)];
                for s in &sums { t.iter_mut().zip(&s[g * N * (N + 1)..]).for_each(|(t, s)| *t += s) }
                let (a, b) = t.split_at_mut(N * N);
                solve(a, b);
                m.weights[(k * SETS + g) * N..][..N].copy_from_slice(&whole_weights(b));
            }
            // Which set is best for every block? The last pass of every colour tells.
            if round + 1 == ROUNDS || k < PASSES - 12 || k % 3 != 0 { continue }
            let v = View::new(&m, pass, k, Layout::rows(&m));
            let w: Vec<f32> = m.weights[k * SETS * N..][..SETS * N].iter().enumerate().map(|(i, &w)| w as f32 / [4096.0, 16384.0, 32.0][(i % N).saturating_sub(TAPS - 1)]).collect();
            let c = split(bh, |a, b| {
                let mut c = vec![0f32; (b - a) * bw * SETS];
                for y in (pass.oy + (a * BLOCK).saturating_sub(pass.oy).div_ceil(pass.step) * pass.step..(b * BLOCK).min(height)).step_by(pass.step) { for x in (pass.ox..width).step_by(pass.step) {
                    let (f, goal, _) = unsafe { features(&v, p as *const u16, y, x) };
                    let c = &mut c[((y / BLOCK - a) * bw + x / BLOCK) * SETS..][..SETS];
                    for (c, w) in c.iter_mut().zip(w.chunks_exact(N)) { *c += ((goal - f.iter().zip(w).map(|(f, w)| f * w).sum::<f32>()).abs() + 1.0).log2() }
                } }
                c
            }).concat();
            cost.iter_mut().zip(c).for_each(|(a, b)| *a += b);
        }
        if round + 1 < ROUNDS { for (g, c) in m.groups.iter_mut().zip(cost.chunks_exact(SETS)) { *g = (0..SETS).min_by(|&a, &b| c[a].total_cmp(&c[b])).unwrap() as u8 } }
    }
    let err = errors(px, &m, &all);
    let e = err.as_ptr() as usize;
    for (k, pass) in all.iter().enumerate() {
        const N: usize = PARTS;
        let rows = pass.rows(height);
        let skip = (rows * pass.columns(width)).div_ceil(look(px.len()) / 4);
        let mut s = vec![0f64; N];
        s[0] = 0.5; s[1] = 0.5; s[N - 1] = 1.0;
        for _ in 0..3 {
            let v = View::new(&m, pass, k, Layout::rows(&m));
            let now: [f32; N] = std::array::from_fn(|k| s[k] as f32);
            let sums = split(rows, |a, b| {
                let mut t = vec![0f64; N * (N + 1)];
                for r in a..b { if r % skip == 0 { let y = pass.oy + r * pass.step; for x in (pass.ox..width).step_by(pass.step) {
                    let f = unsafe { v.parts(&v.around(e as *const u16, y, x, 16, 0), &v.predict(p as *const u16, y, x)) }.map(|f| f as f32);
                    let size = f.iter().zip(&now).map(|(a, b)| a * b).sum::<f32>().max(0.5);
                    let goal = (err[y * width + x] as f32).min(size * 8.0);
                    for i in 0..N { let q = f[i] / (size * size); for j in 0..=i { t[i * N + j] += (q * f[j]) as f64 } t[N * N + i] += (q * goal) as f64 }
                } } }
                t
            });
            let mut t = vec![0f64; N * (N + 1)];
            for s in &sums { t.iter_mut().zip(s).for_each(|(t, s)| *t += s) }
            let (a, b) = t.split_at_mut(N * N);
            solve(a, b);
            s.copy_from_slice(b);
        }
        m.scale[k * N..][..N].copy_from_slice(&whole_scale(&s));
        let v = View::new(&m, pass, k, Layout::rows(&m));
        let sums = split(rows, |a, b| {
            let mut t = vec![(0u64, 0u32); CELLS];
            for r in a..b { if r % skip == 0 { let y = pass.oy + r * pass.step; for x in (pass.ox..width).step_by(pass.step) {
                let f = unsafe { v.parts(&v.around(e as *const u16, y, x, 16, 0), &v.predict(p as *const u16, y, x)) };
                let (size, cell) = v.likely(&f);
                t[cell].0 += ratio(err[y * width + x], size) as u64; t[cell].1 += 1;
            } } }
            t
        });
        for c in 0..CELLS { let (a, n) = sums.iter().fold((0, 0), |s, t| (s.0 + t[c].0, s.1 + t[c].1)); m.mend[k * CELLS + c] = mended(a, n) }
    }
    m
}

/// How much larger the error is than expected, in 256ths, up to 8 times.
#[inline(always)]
pub fn ratio(e: u16, size: u32) -> u32 { let s = (size >> 4).max(1); if e as u32 >= 65535 { 2048 } else { (((e as u32) << 16) / s).min(2048) } }
/// The correction for errors with this sum of ratios.
pub fn mended(sum: u64, n: u32) -> i32 { ((((sum as f64 / 256.0 + 20.0) / (n as f64 + 20.0)).log2() * 32.0).round() as i32).clamp(-127, 127) }

/// The error of every pixel.
fn errors(px: &[u16], m: &Model, all: &[Pass]) -> Vec<u16> {
    let mut err = vec![0u16; px.len()];
    let (p, e) = (px.as_ptr() as usize, Shared(err.as_mut_ptr()));
    for (k, pass) in all.iter().enumerate() {
        let v = View::new(m, pass, k, Layout::rows(m));
        split(pass.rows(m.height), |a, b| for r in a..b { let y = pass.oy + r * pass.step; for x in (pass.ox..m.width).step_by(pass.step) {
            // SAFETY: every place is in the picture, and belongs to one thread.
            unsafe { let i = y * m.width + x; *e.get().add(i) = v.error(px[i], v.predict(p as *const u16, y, x).mu) }
        } });
    }
    err
}

/// Counts the symbols and sets the chances, then codes all pixels. Returns the streams: where every lane ends (in
/// words), its last state, and the words of all lanes.
pub fn encode(px: &[u16], m: &mut Model) -> (Vec<u32>, Vec<u32>, Vec<u16>) {
    let all = passes(m.swap);
    let err = errors(px, m, &all);
    let (p, e) = (px.as_ptr() as usize, err.as_ptr() as usize);
    // For every pixel: the context, the symbol, and the bits that are left.
    let mut notes = vec![0u32; px.len()];
    let n = Shared(notes.as_mut_ptr());
    let mut count = vec![0u32; CONTEXTS * SYMBOLS];
    for (k, pass) in all.iter().enumerate() {
        let v = View::new(m, pass, k, Layout::rows(m));
        for c in split(pass.rows(m.height), |a, b| {
            let mut count = vec![0u32; CONTEXTS * SYMBOLS];
            for r in a..b { let y = pass.oy + r * pass.step; for x in (pass.ox..m.width).step_by(pass.step) {
                // SAFETY: as above.
                unsafe {
                    let at = v.predict(p as *const u16, y, x);
                    let size = v.size(&v.parts(&v.around(e as *const u16, y, x, 16, 0), &at));
                    let i = y * m.width + x;
                    let s = (px[i] as i32 >> low(size)) - View::zero(size, at.mu);
                    let note = v.context(size, at.mu) * SYMBOLS + if s > 0 && s < SYMBOLS as i32 { s as usize } else { 0 };
                    count[note] += 1;
                    *n.get().add(i) = note as u32;
                }
            } }
            count
        }) { count.iter_mut().zip(c).for_each(|(a, b)| *a += b) }
    }
    m.chances = count.chunks(SYMBOLS).flat_map(chances).collect();
    let from = starts(&m.chances);
    let lanes = m.lanes;
    let out = split(lanes, |a, b| (a..b).map(|lane| {
        let (mut words, mut x) = (Vec::new(), 1u32 << 16);
        for pass in all.iter().rev() {
            let (n, c) = (pass.rows(m.height) * pass.columns(m.width), pass.columns(m.width));
            let (from_, part) = (lane / TEAM * part(n, lanes) + lane % TEAM, part(n, lanes));
            let end = n.min((lane / TEAM + 1) * part);
            if from_ >= end { continue }
            let mut j = from_ + (end - 1 - from_) / TEAM * TEAM;
            loop {
                let i = (pass.oy + j / c * pass.step) * m.width + pass.ox + j % c * pass.step;
                let note = notes[i] as usize;
                let bits = if note % SYMBOLS == 0 { 16 } else { low(note / SYMBOLS / 4 % SIZES) };
                if bits > 0 {
                    if x >> (32 - bits) > 0 { words.push(x as u16); x >>= 16 }
                    x = x << bits | px[i] as u32 & ((1 << bits) - 1);
                }
                let f = m.chances[note];
                if x >= f << 18 { words.push(x as u16); x >>= 16 }
                x = x / f * ONE + from[note] + x % f;
                if j == from_ { break }
                j -= TEAM;
            }
        }
        words.reverse();
        (x, words)
    }).collect::<Vec<_>>()).concat();
    let mut end = 0;
    (out.iter().map(|o| { end += o.1.len() as u32; end }).collect(), out.iter().map(|o| o.0).collect(), out.iter().flat_map(|o| o.1.iter().copied()).collect())
}

/// The sum of all chances before each one.
pub fn starts(chances: &[u32]) -> Vec<u32> {
    chances.chunks(SYMBOLS).flat_map(|c| { let mut s = 0; c.iter().map(move |&f| { s += f; s - f }).collect::<Vec<_>>() }).collect()
}

/// For every context and every 128th of ONE: the symbol to begin the search with.
pub fn guides(from: &[u32]) -> Vec<u8> {
    from.chunks(SYMBOLS).flat_map(|c| { let mut k = 0; (0..128).map(move |g| { while k + 1 < SYMBOLS && c[k + 1] <= g * 128 { k += 1 } k as u8 }).collect::<Vec<_>>() }).collect()
}

/// One pass, for restoring or checking. `last`: the last column where `many` can begin (none if it is less than 0).
struct Work<'a> { v: View<'a>, sets: Sets, n: usize, c: usize, last: isize }

/// What is expected at 64 places, and what is there if that is known. `many` can write a little more at both ends.
struct Spots { at: [usize; TEAM + 32], mu: [i32; TEAM + 32], size: [i32; TEAM + 32], value: [i32; TEAM + 32], error: [i32; TEAM + 32] }
impl Spots { fn new() -> Self { Spots { at: [0; TEAM + 32], mu: [0; TEAM + 32], size: [0; TEAM + 32], value: [0; TEAM + 32], error: [0; TEAM + 32] } } }
/// The first of the 64.
const HERE: usize = 16;

struct Job<'a> { all: Vec<Work<'a>>, lanes: usize, from: Vec<u32>, both: Vec<u32>, guide: Vec<u8>, chances: &'a [u32], words: Vec<u16>, px: Shared<u16>, err: Shared<u16> }

/// The state of 64 lanes, and where their next word is.
#[derive(Clone)]
struct Team { x: [u32; TEAM], next: [u32; TEAM] }

const DECODE: bool = false;
const CHECK: bool = true;

impl<'a> Job<'a> {
    fn new(m: &'a Model, ends: &[u32], states: &[u32], words: &[u16], px: Shared<u16>, err: Shared<u16>, all: &'a [Pass]) -> Option<(Self, Vec<Team>)> {
        let lanes = m.lanes;
        if ends.len() != lanes || states.len() != lanes || ends.windows(2).any(|e| e[0] > e[1]) || ends[lanes - 1] as usize != words.len() { return None }
        let from = starts(&m.chances);
        let all = all.iter().enumerate().map(|(k, p)| {
            let (v, c) = (View::new(m, p, k, Layout::planes(m)), p.columns(m.width));
            let end = (v.inner.3 as isize - p.ox as isize + p.step as isize - 1).div_euclid(p.step as isize).min(c as isize); // the columns that are inside
            Work { v, sets: Sets::new(m, k), n: p.rows(m.height) * c, c, last: (end - 16) & !3 }
        }).collect();
        let mut w = Vec::with_capacity(words.len() + 2);
        w.extend_from_slice(words);
        w.extend_from_slice(&[0, 0]); // for damaged files
        let start = |k: usize| if k == 0 { 0 } else { ends[k - 1] };
        let teams = (0..lanes / TEAM).map(|t| Team { x: std::array::from_fn(|k| states[t * TEAM + k]), next: std::array::from_fn(|k| start(t * TEAM + k)) }).collect();
        Some((Job { all, lanes, guide: guides(&from), both: from.iter().zip(&m.chances).map(|(f, c)| f | c << 16).collect(), from, chances: &m.chances, words: w, px, err }, teams))
    }

    /// Restores the pixels of a pass that belong to some teams, or checks that they would be restored.
    fn go<const CHECK: bool>(&self, pass: usize, first: usize, now: &mut [Team]) -> bool {
        #[cfg(target_arch = "x86_64")]
        if crate::mix::quick() {
            #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
            unsafe fn quick<const CHECK: bool>(j: &Job, pass: usize, first: usize, now: &mut [Team]) -> bool { j.run::<true, CHECK>(pass, first, now) }
            // SAFETY: the processor was just checked.
            return unsafe { quick::<CHECK>(self, pass, first, now) };
        }
        self.run::<false, CHECK>(pass, first, now)
    }

    #[inline(always)]
    fn run<const AVX: bool, const CHECK: bool>(&self, pass: usize, first: usize, now: &mut [Team]) -> bool {
        let w = &self.all[pass];
        let (v, part, mut good, mut spots) = (&w.v, part(w.n, self.lanes), true, Spots::new());
        for (k, now) in now.iter_mut().enumerate() { let from = (first + k) * part; for base in (from..w.n.min(from + part)).step_by(TEAM) {
            let count = TEAM.min(w.n - base);
            // SAFETY: every place is in the picture, is written by one thread, and everything around it was done in the passes before.
            unsafe { self.places::<AVX, true, CHECK>(w, base, count, &mut spots) }
            #[cfg(target_arch = "x86_64")]
            if AVX && CHECK && count == TEAM { good &= unsafe { self.compare(v, now, &spots) }; continue }
            for k in 0..count {
                let (x, next) = (&mut now.x[k], &mut now.next[k]);
                // (Without a jump: whether a word is needed can't be foreseen.)
                let mut take = |x: &mut u32| {
                    let (word, need) = (self.words[(*next as usize).min(self.words.len() - 1)] as u32, *x < 1 << 16);
                    *x = std::hint::select_unpredictable(need, *x << 16 | word, *x);
                    *next = next.wrapping_add(need as u32);
                };
                let (i, mu, size) = (spots.at[HERE + k], spots.mu[HERE + k], spots.size[HERE + k] as usize);
                // SAFETY: as above.
                unsafe {
                    let ctx = v.context(size, mu);
                    let t = *x & (ONE - 1);
                    let f = &self.from[ctx * SYMBOLS..][..SYMBOLS];
                    let mut s = self.guide[ctx * 128 + (t as usize >> 7)] as usize;
                    #[cfg(target_arch = "x86_64")]
                    if AVX && s + 9 <= SYMBOLS {
                        use std::arch::x86_64::*;
                        let more = _mm256_cmpgt_epi32(_mm256_set1_epi32(t as i32 + 1), _mm256_loadu_si256(f.as_ptr().add(s + 1).cast()));
                        s += (_mm256_movemask_ps(_mm256_castsi256_ps(more)) as u32).count_ones() as usize;
                    }
                    while s + 1 < SYMBOLS && f[s + 1] <= t { s += 1 }
                    *x = self.chances[ctx * SYMBOLS + s].wrapping_mul(*x >> 14).wrapping_add(t).wrapping_sub(f[s]);
                    take(x);
                    let bits = if s == 0 { 16 } else { low(size) };
                    let rest = *x & ((1 << bits) - 1);
                    *x >>= bits;
                    take(x);
                    let value = if s == 0 { rest } else { ((s as i32 + View::zero(size, mu)) << bits) as u32 | rest } as u16;
                    if CHECK { good &= *self.px.get().add(i) == value ^ v.flip as u16 && *self.err.get().add(i) == v.error(value, mu); continue }
                    *self.px.get().add(i) = value ^ v.flip as u16;
                    *self.err.get().add(i) = v.error(value, mu);
                }
            }
        } }
        good
    }

    /// 16 numbers of the planes that belong to one of the finest passes.
    /// # Safety
    /// For a processor with AVX2. All of them must be in the planes, and there must be room for them.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    #[inline]
    unsafe fn sixteen<const S: usize>(from: *const u16, flip: i32, to: *mut i32) {
        use std::arch::x86_64::*;
        let flip = _mm256_set1_epi32(flip);
        for k in 0..2 {
            let v = if S == 1 { _mm256_cvtepu16_epi32(_mm_loadu_si128(from.add(8 * k).cast())) } else { _mm256_and_si256(_mm256_loadu_si256(from.add(16 * k).cast()), _mm256_set1_epi32(0xFFFF)) };
            _mm256_storeu_si256(to.add(8 * k).cast(), _mm256_xor_si256(v, flip));
        }
    }

    /// What is expected at the next pixels of a pass, up to 64. `KNOWN`: also what is there.
    #[inline(always)]
    unsafe fn places<const AVX: bool, const FULL: bool, const KNOWN: bool>(&self, w: &Work, base: usize, count: usize, to: &mut Spots) {
        let (v, c, step) = (&w.v, w.c, w.v.p.step);
        let (px, err) = (self.px.get() as *const u16, self.err.get() as *const u16);
        let (mut row, mut col, mut k) = (base / c, base % c, 0);
        while k < count {
            let (yy, xx) = (v.p.oy + row * step, v.p.ox + col * step);
            let i = v.at.place(yy, xx);
            #[cfg(target_arch = "x86_64")]
            if AVX && v.inside(yy, xx) {
                // 16 at once have to begin at every fourth column, and end inside. If that is a little earlier than here,
                // some are done twice, with the same result; at the end some are done that nobody asked for.
                let first = (col & !3).min(w.last.max(0) as usize);
                let (twice, x) = (col - first, v.p.ox + first * step);
                if step <= 8 && w.last >= 0 && twice < 16 && v.inside(yy, x) {
                    let groups = v.m.groups.as_ptr().add(yy / BLOCK * v.m.width.div_ceil(BLOCK));
                    let sets = std::array::from_fn(|n| w.sets.0[*groups.add((x + 4 * n * step) / BLOCK) as usize & (SETS - 1)].as_ptr());
                    let (i, k0) = (i - twice * (step / 4), HERE + k - twice);
                    let (mu, size) = (to.mu.as_mut_ptr().add(k0), to.size.as_mut_ptr().add(k0));
                    if step == 4 { v.many::<1, FULL>(px.add(i), err.add(i), sets, mu, size) } else { v.many::<2, FULL>(px.add(i), err.add(i), sets, mu, size) }
                    if KNOWN {
                        let (value, error) = (to.value.as_mut_ptr().add(k0), to.error.as_mut_ptr().add(k0));
                        if step == 4 { Self::sixteen::<1>(px.add(i), v.flip, value); Self::sixteen::<1>(err.add(i), 0, error) } else { Self::sixteen::<2>(px.add(i), v.flip, value); Self::sixteen::<2>(err.add(i), 0, error) }
                    }
                    for n in 0..16 { to.at[k0 + n] = i + n * (step / 4) }
                    (k, col) = (k + 16 - twice, col + 16 - twice);
                } else {
                    let (mu, size) = v.both(px, err, yy, xx);
                    (to.at[HERE + k], to.mu[HERE + k], to.size[HERE + k]) = (i, mu, size as i32);
                    if KNOWN { (to.value[HERE + k], to.error[HERE + k]) = (*px.add(i) as i32 ^ v.flip, *err.add(i) as i32) }
                    (k, col) = (k + 1, col + 1);
                }
                if col == c { (row, col) = (row + 1, 0) }
                continue;
            }
            let place = v.predict(px, yy, xx);
            (to.at[HERE + k], to.mu[HERE + k]) = (i, place.mu);
            if FULL { to.size[HERE + k] = v.size(&v.parts(&v.around(err, yy, xx, 16, 0), &place)) as i32 }
            if KNOWN { (to.value[HERE + k], to.error[HERE + k]) = (*px.add(i) as i32 ^ v.flip, *err.add(i) as i32) }
            (k, col) = (k + 1, col + 1);
            if col == c { (row, col) = (row + 1, 0) }
        }
    }

    /// Would these 64 pixels be restored? The pixels are known, so nothing has to be searched.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    #[inline]
    unsafe fn compare(&self, v: &View, now: &mut Team, spots: &Spots) -> bool {
        use std::arch::x86_64::*;
        let (all, zero) = (|v: i32| _mm256_set1_epi32(v), _mm256_setzero_si256());
        let coarse = _mm_cvtsi32_si128(v.coarse as i32);
        let last = all(self.words.len() as i32 - 2);
        let mut bad = zero;
        for k in (0..TEAM).step_by(8) {
            let get = |a: *const i32| _mm256_loadu_si256(a.add(k).cast());
            let spot = |a: &[i32; TEAM + 32]| get(a.as_ptr().add(HERE));
            let (mu, size, value) = (spot(&spots.mu), spot(&spots.size), spot(&spots.value));
            let error = _mm256_srl_epi32(_mm256_abs_epi32(_mm256_sub_epi32(_mm256_slli_epi32::<4>(value), mu)), coarse);
            bad = _mm256_or_si256(bad, _mm256_xor_si256(_mm256_min_epi32(error, all(0xFFFF)), spot(&spots.error)));
            let (mut x, mut next) = (get(now.x.as_ptr().cast()), get(now.next.as_ptr().cast()));
            let mut take = |x: __m256i| {
                let need = _mm256_cmpeq_epi32(_mm256_srli_epi32::<16>(x), zero);
                let word = _mm256_and_si256(_mm256_i32gather_epi32::<2>(self.words.as_ptr().cast(), _mm256_min_epu32(next, last)), all(0xFFFF));
                next = _mm256_sub_epi32(next, need);
                _mm256_blendv_epi8(x, _mm256_or_si256(_mm256_slli_epi32::<16>(x), word), need)
            };
            let low = _mm256_srai_epi32::<2>(_mm256_max_epi32(_mm256_sub_epi32(size, all(16)), zero));
            let part = _mm256_and_si256(_mm256_srav_epi32(mu, _mm256_add_epi32(low, all(2))), all(3));
            let ctx = _mm256_add_epi32(_mm256_slli_epi32::<2>(_mm256_add_epi32(size, all((v.p.class * SIZES) as i32))), part);
            let s = _mm256_sub_epi32(_mm256_srav_epi32(value, low), _mm256_sub_epi32(_mm256_srav_epi32(mu, _mm256_add_epi32(low, all(4))), all(SYMBOLS as i32 / 2)));
            let usual = _mm256_and_si256(_mm256_cmpgt_epi32(s, zero), _mm256_cmpgt_epi32(all(SYMBOLS as i32), s));
            let (s, bits) = (_mm256_and_si256(s, usual), _mm256_blendv_epi8(all(16), low, usual));
            let e = _mm256_i32gather_epi32::<4>(self.both.as_ptr().cast(), _mm256_add_epi32(_mm256_slli_epi32::<7>(ctx), s));
            let (f, c) = (_mm256_and_si256(e, all(0xFFFF)), _mm256_srli_epi32::<16>(e));
            let d = _mm256_sub_epi32(_mm256_and_si256(x, all(ONE as i32 - 1)), f);
            bad = _mm256_or_si256(bad, _mm256_or_si256(_mm256_cmpgt_epi32(zero, d), _mm256_cmpeq_epi32(_mm256_cmpgt_epi32(c, d), zero)));
            x = take(_mm256_add_epi32(_mm256_mullo_epi32(c, _mm256_srli_epi32::<14>(x)), d));
            let mask = _mm256_sub_epi32(_mm256_sllv_epi32(all(1), bits), all(1));
            bad = _mm256_or_si256(bad, _mm256_and_si256(_mm256_xor_si256(x, value), mask));
            x = take(_mm256_srlv_epi32(x, bits));
            _mm256_storeu_si256(now.x.as_mut_ptr().add(k).cast(), x);
            _mm256_storeu_si256(now.next.as_mut_ptr().add(k).cast(), next);
        }
        _mm256_testz_si256(bad, bad) == 1
    }

    /// The errors of all pixels in some rows, for a check: the pixels are known.
    fn errors(&self, rows: std::ops::Range<usize>) {
        #[cfg(target_arch = "x86_64")]
        if crate::mix::quick() {
            #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
            unsafe fn quick(j: &Job, rows: std::ops::Range<usize>) { j.errors_::<true>(rows) }
            // SAFETY: the processor was just checked.
            return unsafe { quick(self, rows) };
        }
        self.errors_::<false>(rows)
    }
    #[inline(always)]
    fn errors_<const AVX: bool>(&self, rows: std::ops::Range<usize>) {
        for w in &self.all {
            let (p, v) = (w.v.p, &w.v);
            let mut spots = Spots::new();
            let row = |y: usize| y.saturating_sub(p.oy).div_ceil(p.step);
            for base in (row(rows.start) * w.c..row(rows.end) * w.c).step_by(TEAM) {
                let count = TEAM.min(row(rows.end) * w.c - base);
                // SAFETY: every place is in the picture, and written by one thread.
                unsafe {
                    self.places::<AVX, false, false>(w, base, count, &mut spots);
                    for k in HERE..HERE + count { *self.err.get().add(spots.at[k]) = v.error(*self.px.get().add(spots.at[k]) ^ v.flip as u16, spots.mu[k]) }
                }
            }
        }
    }
}

/// Between rows and planes.
fn arrange(at: Layout, width: usize, rows: &mut [u16], planes: Shared<u16>, back: bool, flip: u16, alone: bool) {
    let height = rows.len() / width;
    let jobs = rows.chunks_mut(width * height.div_ceil(64).max(4)).enumerate().map(|(k, part)| move || for (y, r) in part.chunks_mut(width).enumerate() {
        let y = k * height.div_ceil(64).max(4) + y;
        // SAFETY: every row has places of its own in the planes.
        unsafe {
            let p: [*mut u16; 4] = std::array::from_fn(|x| planes.get().add(at.place(y, x)));
            for (c, r) in r.chunks_mut(4).enumerate() { for (r, p) in r.iter_mut().zip(p) { if back { *r = *p.add(c) ^ flip } else { *p.add(c) = *r ^ flip } } }
        }
    });
    if alone { jobs.for_each(|mut j| j()) } else { parallel(jobs.collect()); }
}

/// Restores the pixels. None if the streams don't fit; damaged streams give wrong pixels, but nothing worse.
pub fn decode(m: &Model, ends: &[u32], states: &[u32], words: &[u16]) -> Option<Vec<u16>> {
    let at = Layout::planes(m);
    let (mut px, mut err) = (Room::new(at.whole()), Room::new(at.whole()));
    let (p, e, all) = (Shared(px.0.as_mut_ptr()), Shared(err.0.as_mut_ptr()), passes(m.swap));
    let (job, mut now) = Job::new(m, ends, states, words, p, e, &all)?;
    let teams = now.len();
    // Small parts: enough for all threads, but none that is hardly worth it.
    let sizes: Vec<_> = job.all.iter().map(|w| teams.div_ceil((w.n / 8192).clamp(1, crate::pool::limit().max(1) * 4))).collect();
    let now = Shared(now.as_mut_ptr());
    crate::pool::rounds(&sizes.iter().map(|s| teams.div_ceil(*s)).collect::<Vec<_>>(), |k, part| {
        let first = part * sizes[k];
        // SAFETY: every team belongs to one part of the pass, and to no other thread.
        job.go::<DECODE>(k, first, unsafe { std::slice::from_raw_parts_mut(now.get().add(first), sizes[k].min(teams - first)) });
    });
    let mut out = vec![0u16; m.width * m.height];
    arrange(at, m.width, &mut out, p, true, 1 << 15, false);
    Some(out)
}

/// The errors of all pixels, row by row, as `check` wants them. The card waits for this: no other thread helps, because
/// those have enough to do.
pub fn errors_in_planes(m: &Model, err: &mut [u16]) -> Room {
    let at = Layout::planes(m);
    let mut room = Room::new(at.whole());
    arrange(at, m.width, err, Shared(room.0.as_mut_ptr()), false, 0, true);
    room
}

/// Would `decode` restore exactly these pixels? Because they are known, there is no need to wait for one pass after the
/// other, and nothing has to be searched: this takes much less time.
/// `err` are the errors that somebody found already, see `errors_in_planes`. They are not trusted: they are compared with
/// those that belong to the predictions here, which need nothing but the pixels.
pub fn check(m: &Model, ends: &[u32], states: &[u32], words: &[u16], px: &mut [u16], err: Option<Room>) -> bool {
    if px.len() != m.width * m.height { return false }
    let at = Layout::planes(m);
    if err.as_ref().is_some_and(|e| e.0.len() != at.whole()) { return false }
    let (known, mut planes, mut err) = (err.is_some(), Room::new(at.whole()), err.unwrap_or_else(|| Room::new(at.whole())));
    let (p, e, all) = (Shared(planes.0.as_mut_ptr()), Shared(err.0.as_mut_ptr()), passes(m.swap));
    arrange(at, m.width, px, p, false, 1 << 15, false);
    let Some((job, mut now)) = Job::new(m, ends, states, words, p, e, &all) else { return false };
    let (job, height) = (&job, m.height);
    let n = height.div_ceil(crate::pool::limit().max(1) * 4).next_multiple_of(4);
    if !known { parallel((0..height).step_by(n).map(|y| move || job.errors(y..height.min(y + n))).collect()); }
    let n = now.len().div_ceil(crate::pool::limit().max(1) * 4);
    parallel(now.chunks_mut(n).enumerate().map(|(k, now)| move || {
        let mut good = true;
        for pass in 0..PASSES { good &= job.go::<CHECK>(pass, k * n, now) }
        // Every lane must have used up all of its words, and end as the packing began.
        good && now.iter().enumerate().all(|(t, team)| (0..TEAM).all(|l| team.x[l] == 1 << 16 && team.next[l] == ends[(k * n + t) * TEAM + l]))
    }).collect()).into_iter().all(|g| g)
}

/// Bytes of the parts of the model, before they are packed.
fn sizes(blocks: usize) -> [usize; 5] { [blocks, PASSES * SETS * WEIGHTS * 2, PASSES * PARTS * 4, PASSES * CELLS, CONTEXTS * SYMBOLS * 2] }

/// The parts of the model as bytes. The high and the low halves of numbers are apart: that is easier to pack.
fn parts(m: &Model) -> [Vec<u8>; 5] {
    let put = |v: &[u32], n: usize| -> Vec<u8> { (0..n).rev().flat_map(|k| v.iter().map(move |v| (v >> (8 * k)) as u8)).collect() };
    let signed = |v: &[i32]| v.iter().map(|&v| v as u32).collect::<Vec<_>>();
    [m.groups.clone(), put(&signed(&m.weights), 2), put(&signed(&m.scale), 4), put(&signed(&m.mend), 1), put(&m.chances, 2)]
}

fn write_model(t: &Tables, m: &Model) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [m.max, m.swap as u32, m.lanes as u32, m.mean] { out.extend_from_slice(&v.to_le_bytes()) }
    let packed = parallel(parts(m).into_iter().map(|p| move || { let mut e = Encoder::new(); crate::bytes::code_like(&mut e, t, &mut p.clone(), &p); e.finish() }).collect());
    packed.iter().for_each(|p| out.extend_from_slice(&(p.len() as u32).to_le_bytes()));
    packed.iter().for_each(|p| out.extend_from_slice(p));
    out
}

/// `like`: what will probably come out, if that is known. It only makes it quicker.
fn read_model(t: &Tables, z: &[u8], width: usize, height: usize, like: Option<&Model>) -> Option<Model> {
    let like = like.map(parts);
    let n: Vec<u32> = z.get(..36)?.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let (max, lanes) = (n[0], n[2] as usize);
    if max > 65535 || n[1] > 1 || lanes != self::lanes(width * height) || n[3] > max { return None }
    let mut at = 36usize;
    let mut jobs = Vec::new();
    for (k, (&z_size, size)) in n[4..].iter().zip(sizes(width.div_ceil(BLOCK) * height.div_ceil(BLOCK))).enumerate() {
        let part = z.get(at..at.checked_add(z_size as usize)?)?;
        at += z_size as usize;
        let like = like.as_ref().map(|l| &l[k][..]);
        jobs.push(move || {
            let (mut p, mut c) = (vec![0u8; size], Decoder::new(part));
            match like { Some(l) => crate::bytes::code_like(&mut c, t, &mut p, l), None => crate::bytes::code(&mut c, t, &mut p) }
            p
        });
    }
    let parts = parallel(jobs);
    let get = |p: &[u8], n: usize| -> Vec<u32> { let k = p.len() / n; (0..k).map(|i| (0..n).fold(0, |v, b| v << 8 | p[b * k + i] as u32)).collect() };
    let m = Model { width, height, max, swap: n[1] == 1, lanes, mean: n[3], groups: parts[0].clone(), weights: get(&parts[1], 2).into_iter().map(|v| v as i16 as i32).collect(),
        scale: get(&parts[2], 4).into_iter().map(|v| v as i32).collect(), mend: get(&parts[3], 1).into_iter().map(|v| v as i8 as i32).collect(), chances: get(&parts[4], 2) };
    (m.groups.iter().all(|&g| (g as usize) < SETS) && m.chances.chunks_exact(SYMBOLS).all(|c| c[0] > 0 && c.iter().sum::<u32>() == ONE)).then_some(m)
}

/// What the window needs to show how the pixels were predicted.
pub struct Shown { m: Model, seconds: f32, device: String }
impl Shown {
    /// `px`: the pixels again. `values`: what the numbers stand for, if they aren't the pixels themselves.
    pub fn show(&self, px: &[u16], turn: u32, values: &[u16], was: usize) -> Vec<u8> {
        let (m, all) = (&self.m, passes(self.m.swap));
        let err = errors(px, m, &all);
        let (p, e) = (px.as_ptr() as usize, err.as_ptr() as usize);
        let views: Vec<View> = all.iter().enumerate().map(|(k, pass)| View::new(m, pass, k, Layout::rows(m))).collect();
        let mut seen = crate::watch::Passes::new(m.width, m.height);
        seen.each(m.height, |to, rows| for (v, pass) in views.iter().zip(&all) {
            // Of each pass, about 16 places in a row.
            let every = (m.width / 16 / pass.step).max(1);
            let round = 6 - pass.step.trailing_zeros().clamp(2, 6); // of 5, from coarse to fine
            for y in (rows.start.saturating_sub(pass.oy).div_ceil(pass.step) * pass.step + pass.oy..rows.end).step_by(pass.step) { for x in (pass.ox..m.width).step_by(pass.step) {
                // SAFETY: every place is in the picture.
                let (at, size) = unsafe { let at = v.predict(p as *const u16, y, x); let size = v.size(&v.parts(&v.around(e as *const u16, y, x, 16, 0), &at)); (at, size) };
                let real = px[y * m.width + x];
                let s = (real as i32 >> low(size)) - View::zero(size, at.mu);
                let s = if s > 0 && s < SYMBOLS as i32 { s as usize } else { 0 };
                let bits = (ONE as f32 / m.chances[v.context(size, at.mu) * SYMBOLS + s].max(1) as f32).log2() + if s == 0 { 16.0 } else { low(size) as f32 };
                let guess = at.mu as f32 / 16.0;
                to.pixel(x, y, guess, real as f32, bits);
                if pass.step > 32 || x / pass.step % every != every / 2 || y / pass.step % every != x / pass.step / every % every || pass.taps.is_empty() { continue }
                // SAFETY: as above.
                let near: [i32; TAPS] = unsafe { v.around(p as *const u16, y, x, m.mean as i32, 0) };
                let w = v.weights(y, x);
                let mut count: Vec<f32> = w[..TAPS].iter().map(|w| *w as f32 / 4096.0).collect();
                let rest = (1.0 - count.iter().sum::<f32>() + w[TAPS] as f32 / 262_144.0) / 4.0;
                for k in pass.own { count[k] += rest }
                to.look(round, x, y, guess, 2f32.powf((size as f32 - 16.0) / 4.0), real as f32, bits, pass.taps.iter().map(|t| (-t.0 as i8, t.1 as i8)).collect(), count, near.iter().map(|v| *v as f32).collect());
            } }
        });
        seen.finish(self.seconds, self.device.clone(), turn, values, was)
    }
}

/// How many streams `pack` makes.
pub const STREAMS: usize = 3;

/// Packs the pixels of a Bayer sensor with the graphics card. The processor restores them, before anything is saved:
/// a card that makes mistakes can't do any harm. None if there is no card, or if anything went wrong.
pub fn pack(t: &Tables, px: &mut [u16], width: usize, height: usize, max: u32) -> Option<(Vec<Vec<u8>>, Shown)> {
    if width < LEAST || height < LEAST || px.len() != width * height || px.len() < WORTH || max == 0 { return None }
    // Which two of the four colours are the green ones? Those that are most alike.
    let (mut a, mut b) = (0u64, 0u64);
    for y in (0..height - 1).step_by(46) { for x in (0..width - 1).step_by(14) {
        let i = y * width + x;
        a += px[i + 1].abs_diff(px[i + width]) as u64;
        b += px[i].abs_diff(px[i + width + 1]) as u64;
    } }
    let (m, ends, states, words, err, seconds, place) = crate::gpu::with(0, px.len(), |g| {
        let begun = std::time::Instant::now();
        let (m, ends, states, words) = g.encode(px, width, height, max, b < a)?;
        let seconds = begun.elapsed().as_secs_f32();
        let err = g.errors(&m)?;
        Some((m, ends, states, words, err, seconds, g.place))
    })?;
    let mut clock = std::time::Instant::now();
    let (same, model) = std::thread::scope(|s| {
        let model = s.spawn(|| Some(write_model(t, &m)).filter(|z| read_model(t, z, width, height, Some(&m)).is_some_and(|again| again == m)));
        let same = check(&m, &ends, &states, &words, px, Some(err));
        (same, model.join().ok().flatten())
    });
    crate::gpu::time("check by the processor", &mut clock);
    let model = model.filter(|_| same)?;
    let mut table: Vec<u8> = states.iter().flat_map(|s| s.to_le_bytes()).collect();
    for k in 0..ends.len() { table.extend_from_slice(&u16::try_from(ends[k] - if k > 0 { ends[k - 1] } else { 0 }).ok()?.to_le_bytes()) }
    let words = bytes_of(&words);
    crate::gpu::time("model and streams", &mut clock);
    Some((vec![model, table, words], Shown { m, seconds, device: crate::gpu::name(place) }))
}

/// The pixels, with the graphics card if it may be used, or else with the processor. `sure`: only with the processor.
pub fn unpack(t: &Tables, z: &[&[u8]], width: usize, height: usize, sure: bool) -> Option<(Vec<u16>, Shown)> {
    if width < LEAST || height < LEAST || width.checked_mul(height)? > 1 << 30 || z.len() != STREAMS { return None }
    let m = read_model(t, z[0], width, height, None)?;
    let (states, sizes) = z[1].split_at_checked(4 * m.lanes)?;
    if sizes.len() != 2 * m.lanes || z[2].len() % 2 != 0 { return None }
    let states: Vec<u32> = states.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let mut end = 0u32;
    let ends: Vec<u32> = sizes.chunks_exact(2).map(|b| { end += u16::from_le_bytes([b[0], b[1]]) as u32; end }).collect();
    let mut words = vec![0u16; z[2].len() / 2];
    let n = 1 << 20;
    parallel(words.chunks_mut(n).zip(z[2].chunks(2 * n)).map(|(w, z)| move || w.iter_mut().zip(z.chunks_exact(2)).for_each(|(w, b)| *w = u16::from_le_bytes([b[0], b[1]]))).collect());
    if !sure { if let Some(px) = crate::gpu::with_ready(width * height, |g| { let begun = std::time::Instant::now(); g.decode(&m, &ends, &states, &words).map(|px| (px, begun.elapsed().as_secs_f32(), g.place)) }) { return Some((px.0, Shown { m, seconds: px.1, device: crate::gpu::name(px.2) })) } }
    let begun = std::time::Instant::now();
    decode(&m, &ends, &states, &words).map(|px| (px, Shown { m, seconds: begun.elapsed().as_secs_f32(), device: String::new() }))
}

fn bytes_of(words: &[u16]) -> Vec<u8> {
    if let Some(b) = crate::camera::plain(words) { return b.to_vec() }
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A picture as from a sensor: soft, with noise, a few hard edges and a dark corner.
    fn made(w: usize, h: usize, max: u32) -> Vec<u16> {
        let mut r = 1u32;
        (0..w * h).map(|i| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            let (x, y) = (i % w, i / w);
            let v = if x * 4 > w * 3 && y * 4 > h * 3 { 3.0 } else { 300.0 + (x * 5 + y * 3) as f64 + (x & 1) as f64 * 200.0 + if x % 50 < 3 { 900.0 } else { 0.0 } };
            ((v + v.sqrt() * ((r >> 16) as f64 / 65536.0 - 0.5) * 4.0).max(0.0) * max as f64 / 6000.0).min(max as f64) as u16
        }).collect()
    }
    const SIZES: [(usize, usize, u32); 6] = [(256, 256, 4095), (257, 301, 65535), (1000, 262, 1), (262, 1003, 16383), (641, 514, 40000), (300, 300, 0xFFF0)];
    #[test]
    fn processor_alone() {
        for (k, (w, h, max)) in SIZES.into_iter().enumerate() {
            let mut px = made(w, h, max);
            let mut m = learn(&px, w, h, max, k % 2 == 1);
            let (ends, states, mut words) = encode(&px, &mut m);
            assert!(decode(&m, &ends, &states, &words).unwrap() == px, "{w} {h}");
            assert!(check(&m, &ends, &states, &words, &mut px, None));
            let mut err = errors(&px, &m, &passes(m.swap));
            assert!(check(&m, &ends, &states, &words, &mut px, Some(errors_in_planes(&m, &mut err))));
            for i in [0, w * 100 + 77, w * h - 1] {
                err[i] ^= 1;
                assert!(!check(&m, &ends, &states, &words, &mut px, Some(errors_in_planes(&m, &mut err))));
                err[i] ^= 1;
            }
            let t = Tables::new();
            for like in [None, Some(&m)] { assert!(read_model(&t, &write_model(&t, &m), w, h, like).unwrap() == m) }
            let old = px[w * h / 2];
            px[w * h / 2] ^= 1;
            assert!(!check(&m, &ends, &states, &words, &mut px, None));
            px[w * h / 2] = old;
            let n = words.len() / 3;
            words[n] ^= 1 << (k * 2);
            assert!(!check(&m, &ends, &states, &words, &mut px, None));
            assert!(decode(&m, &ends, &states, &words).unwrap() != px);
        }
    }
    #[test]
    fn four_at_once() {
        let mut r = 1u32;
        let mut next = || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as f64 / 65536.0 - 90.0 };
        for n in [1, 2, WEIGHTS] {
            let rows: Vec<Vec<f64>> = (0..4).map(|l| (0..if l == 3 { 0 } else { n * 2 } * n).map(|_| next()).collect()).collect(); // the last one is empty
            let mut one: Vec<(Vec<f64>, Vec<f64>)> = rows.iter().map(|v| {
                let at = |i: usize, j: usize| v.chunks(n).map(|r| r[i] * r[j]).sum::<f64>();
                ((0..n * n).map(|k| at(k / n, k % n)).collect(), (0..n).map(|k| v.chunks(n).map(|r| r[k] * r[0] * 0.3 + r[k]).sum()).collect())
            }).collect();
            let mut a: Vec<[f64; 4]> = (0..n * n).map(|k| std::array::from_fn(|l| one[l].0[k])).collect();
            let mut b: Vec<[f64; 4]> = (0..n).map(|k| std::array::from_fn(|l| one[l].1[k])).collect();
            solve_four(&mut a, &mut b);
            one.iter_mut().for_each(|(a, b)| solve(a, b));
            assert!((0..n).all(|k| (0..4).all(|l| b[k][l].to_bits() == one[l].1[k].to_bits())), "{n}");
        }
    }
    #[test]
    fn card_and_processor() {
        let Some(mut g) = crate::gpu::Gpu::first() else { return println!("no graphics card") };
        for (k, (w, h, max)) in SIZES.into_iter().enumerate() {
            let px = made(w, h, max);
            let (m, ends, states, words) = g.encode(&px, w, h, max, k % 2 == 1).unwrap();
            assert!(check(&m, &ends, &states, &words, &mut px.clone(), Some(g.errors(&m).unwrap())));
            let mut again = m.clone();
            again.chances.clear();
            assert!(encode(&px, &mut again) == (ends.clone(), states.clone(), words.clone()) && again == m, "{w} {h}");
            assert!(g.decode(&m, &ends, &states, &words).unwrap() == px && decode(&m, &ends, &states, &words).unwrap() == px);
        }
    }
    #[test]
    fn damage() {
        let t = Tables::new();
        let (w, h) = (400, 300);
        let mut px = made(w, h, 16383);
        let mut m = learn(&px, w, h, 16383, false);
        let (ends, states, words) = encode(&px, &mut m);
        let mut table: Vec<u8> = states.iter().flat_map(|s| s.to_le_bytes()).collect();
        for k in 0..ends.len() { table.extend_from_slice(&((ends[k] - if k > 0 { ends[k - 1] } else { 0 }) as u16).to_le_bytes()) }
        let z = [write_model(&t, &m), table, bytes_of(&words)];
        let get = |z: &[Vec<u8>; 3]| unpack(&t, &[&z[0], &z[1], &z[2]], w, h, true);
        assert!(get(&z).unwrap().0 == px);
        assert!(check(&m, &ends, &states, &words, &mut px, None));
        let mut r = 5u32;
        let mut next = |n: usize| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as usize % n };
        for k in 0..240 {
            let mut z = z.clone();
            let s = &mut z[k % 3];
            let n = s.len();
            match k % 4 { 0 => s.truncate(next(n)), 1 => { let i = next(n); s[i] ^= 1 << next(8) } 2 => { let i = next(n); s[i..(i + 40).min(n)].fill(255) } _ => { let i = next(n.min(40)); s[i] = next(256) as u8 } }
            let _ = get(&z); // wrong pixels or none, but never anything worse
        }
    }
}
