//! The strongest method for JPEG photos ("Smallest files"): sixteen contexts for every decision, and forecasts that are learned
//! from the photo itself (least squares): what a number is, going by the blocks beside and above it, and how large it may be.
//! Only plain arithmetic is used, so every computer gets the same numbers.
use crate::{coder::*, watch};

pub type Block = [i16; 64];
pub const ZIGZAG: [usize; 64] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56,
    57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];

const N: usize = 16; // contexts
pub(crate) const RATE: f32 = 0.003;
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Line([u32; 16]); // 22 bits of chance, 10 bits: how often it was used

const M: usize = 2 * N;
pub struct Net { slots: Vec<Line>, bits: u32, a: Vec<[f32; M]>, b: Vec<[f32; M]>, d: Vec<[f32; M]>, last: Vec<[u32; 33]>, lower: [Vec<Prob>; 4], lw: Vec<[f32; 4]>, top: Vec<[f32; 4]>, rate: f32, avx: bool }
pub(crate) type Place = [u32; N];
#[derive(Clone, Copy)]
pub(crate) struct Sets { pub a: usize, pub b: usize, pub d: usize, pub s: usize }

#[inline(always)]
pub(crate) fn hash<const K: usize>(v: [i32; K]) -> u32 {
    let mut h = K as u32;
    for x in v { h = (h ^ x as u32).wrapping_mul(0x9E3779B1); h ^= h >> 15 }
    h
}
const LN2: f32 = std::f32::consts::LN_2 / (1 << 23) as f32;

impl Net {
    pub(crate) fn new(t: &Tables, bits: u32, a: usize, b: usize, d: usize, s: usize, rate: f32) -> Self {
        let first: [u32; 33] = std::array::from_fn(|k| { let x = (k as f32 - 16.0) / 2.0; (t.squash(x) * 65535.0 * 65536.0) as u32 });
        let w: [f32; M] = std::array::from_fn(|k| if k < N { 0.12 } else { 0.0 });
        Net { slots: vec![Line([1 << 31; 16]); N << bits], bits, a: vec![w; a * 16], b: vec![w; b * 16], d: vec![w; d * 16], last: vec![first; s * 16], lower: [2048, 32768, 4096, 1024].map(|n| vec![NEW; n]), lw: vec![[0.3; 4]; 64], top: vec![[1.0 / 3.0; 4]; s * 16], rate, avx: crate::mix::quick() }
    }
    #[inline(always)]
    pub(crate) fn place(&self, h: [u32; N]) -> Place {
        let mut p = [0; N];
        for k in 0..N { p[k] = (k as u32) << self.bits | h[k].wrapping_mul(0x85EBCA6B) >> (32 - self.bits) }
        #[cfg(target_arch = "x86_64")]
        // SAFETY: only a hint for the processor, and the places are inside.
        for k in p { unsafe { std::arch::x86_64::_mm_prefetch::<3>(self.slots.as_ptr().add(k as usize).cast()) } }
        #[cfg(target_arch = "aarch64")]
        for k in p { crate::mix::soon(self.slots.as_ptr().wrapping_add(k as usize)) }
        p
    }
    #[inline(always)]
    pub(crate) fn bit<C: Coder>(&mut self, c: &mut C, t: &Tables, p: &Place, s: Sets, node: usize, bit: bool) -> bool {
        let node = node & 15;
        #[cfg(target_arch = "x86_64")]
        // SAFETY: `avx` is only true after a check of the processor.
        if self.avx { return unsafe { self.wide(c, t, p, s, node, bit) } }
        let (mut v, mut q, mut x) = ([0u32; N], [0f32; N], [0f32; M]);
        // SAFETY: `place` made these numbers: table number and `bits` bits.
        for k in 0..N { v[k] = unsafe { self.slots.get_unchecked(p[k] as usize).0[node] } }
        for k in 0..N {
            q[k] = (v[k] >> 10) as i32 as f32 + 0.5;
            let r = 4194304.0 - q[k];
            let n = (v[k] & 1023) as i32 as f32;
            let sure = (n + 0.4) / (n + 1.6);
            x[k] = (q[k].to_bits() as i32 - r.to_bits() as i32) as f32 * LN2 * sure;
            x[k + N] = (q[k] - 2097152.0) * (1.0 / 1048576.0) * sure;
        }
        let (wa, wb, wd) = (&self.a[s.a * 16 + node], &self.b[s.b * 16 + node], &self.d[s.d * 16 + node]);
        let (mut da, mut db, mut dd) = ([0f32; 8], [0f32; 8], [0f32; 8]);
        for r in 0..M / 8 { for k in 0..8 { let i = r * 8 + k; da[k] += x[i] * wa[i]; db[k] += x[i] * wb[i]; dd[k] += x[i] * wd[i] } }
        let sum = |d: [f32; 8]| ((d[0] + d[4]) + (d[2] + d[6])) + ((d[1] + d[5]) + (d[3] + d[7]));
        let (sa, sb, sd) = (sum(da), sum(db), sum(dd));
        let (pa, pb, pd) = (t.squash(sa), t.squash(sb), t.squash(sd));
        let (bit, goal) = self.last(c, t, s, node, bit, [sa, sb, sd]);
        let (ea, eb, ed) = ((goal - pa) * self.rate, (goal - pb) * self.rate, (goal - pd) * self.rate);
        let (wa, wb, wd) = (&mut self.a[s.a * 16 + node], &mut self.b[s.b * 16 + node], &mut self.d[s.d * 16 + node]);
        for k in 0..M { wa[k] += ea * x[k]; wb[k] += eb * x[k]; wd[k] += ed * x[k] }
        let to = if bit { 4193000.0 } else { 1300.0 };
        let mut o = [0u32; N];
        for k in 0..N {
            let m = v[k] & 1023;
            let q = q[k] + (to - q[k]) / (m as i32 as f32 + 1.5);
            o[k] = (q as i32 as u32) << 10 | (m + 1).min(255);
        }
        for k in 0..N { unsafe { self.slots.get_unchecked_mut(p[k] as usize).0[node] = o[k] } }
        bit
    }
    /// Exactly the same steps, eight at once.
    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    unsafe fn wide<C: Coder>(&mut self, c: &mut C, t: &Tables, p: &Place, s: Sets, node: usize, bit: bool) -> bool {
        use std::arch::x86_64::*;
        let slots = self.slots.as_mut_ptr().cast::<u32>();
        let at: [*mut u32; N] = std::array::from_fn(|k| slots.add(p[k] as usize * 16 + node));
        let one = |v: f32| _mm256_set1_ps(v);
        let load = |k: usize| _mm256_setr_epi32(*at[k] as i32, *at[k + 1] as i32, *at[k + 2] as i32, *at[k + 3] as i32, *at[k + 4] as i32, *at[k + 5] as i32, *at[k + 6] as i32, *at[k + 7] as i32);
        let v = [load(0), load(8)];
        let q = v.map(|v| _mm256_add_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<10>(v)), one(0.5)));
        let m = v.map(|v| _mm256_and_si256(v, _mm256_set1_epi32(1023)));
        let n = m.map(|m| _mm256_cvtepi32_ps(m));
        let mut x = [_mm256_setzero_ps(); 4];
        for k in 0..2 {
            let sure = _mm256_div_ps(_mm256_add_ps(n[k], one(0.4)), _mm256_add_ps(n[k], one(1.6)));
            let r = _mm256_sub_ps(one(4194304.0), q[k]);
            x[k] = _mm256_mul_ps(_mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_sub_epi32(_mm256_castps_si256(q[k]), _mm256_castps_si256(r))), one(LN2)), sure);
            x[k + 2] = _mm256_mul_ps(_mm256_mul_ps(_mm256_sub_ps(q[k], one(2097152.0)), one(1.0 / 1048576.0)), sure);
        }
        let w = [self.a[s.a * 16 + node].as_mut_ptr(), self.b[s.b * 16 + node].as_mut_ptr(), self.d[s.d * 16 + node].as_mut_ptr()];
        let mut ws = [[_mm256_setzero_ps(); 4]; 3];
        let mut dots = [0f32; 3];
        for i in 0..3 {
            let mut d = _mm256_setzero_ps();
            for r in 0..4 { ws[i][r] = _mm256_loadu_ps(w[i].add(r * 8)); d = _mm256_add_ps(d, _mm256_mul_ps(x[r], ws[i][r])) }
            let d = _mm_add_ps(_mm256_castps256_ps128(d), _mm256_extractf128_ps::<1>(d));
            let d = _mm_add_ps(d, _mm_movehl_ps(d, d));
            dots[i] = _mm_cvtss_f32(_mm_add_ss(d, _mm_shuffle_ps::<1>(d, d)));
        }
        let [sa, sb, sd] = dots;
        let chances = [t.squash(sa), t.squash(sb), t.squash(sd)];
        let (bit, goal) = self.last(c, t, s, node, bit, [sa, sb, sd]);
        for i in 0..3 {
            let e = one((goal - chances[i]) * self.rate);
            for r in 0..4 { _mm256_storeu_ps(w[i].add(r * 8), _mm256_add_ps(ws[i][r], _mm256_mul_ps(e, x[r]))) }
        }
        let to = one(if bit { 4193000.0 } else { 1300.0 });
        for k in 0..2 {
            let q = _mm256_add_ps(q[k], _mm256_div_ps(_mm256_sub_ps(to, q[k]), _mm256_add_ps(n[k], one(1.5))));
            let m = _mm256_min_epi32(_mm256_add_epi32(m[k], _mm256_set1_epi32(1)), _mm256_set1_epi32(255));
            let o = _mm256_or_si256(_mm256_slli_epi32::<10>(_mm256_cvttps_epi32(q)), m);
            let mut out = [0u32; 8];
            _mm256_storeu_si256(out.as_mut_ptr().cast(), o);
            for i in 0..8 { *at[k * 8 + i] = out[i] }
        }
        bit
    }
    /// Mixes the three results, and corrects what the mix is usually wrong by.
    #[inline(always)]
    fn last<C: Coder>(&mut self, c: &mut C, t: &Tables, s: Sets, node: usize, bit: bool, [sa, sb, sd]: [f32; 3]) -> (bool, f32) {
        let tw = &mut self.top[s.s * 16 + node];
        let (sa, sb, sd) = (sa.max(-11.9).min(11.9), sb.max(-11.9).min(11.9), sd.max(-11.9).min(11.9));
        let raw = sa * tw[0] + sb * tw[1] + sd * tw[2];
        let pm = t.squash(raw);
        let mid = raw.max(-7.99).min(7.99);
        let f = (mid + 8.0) * 2.0;
        let i = f as usize;
        let e = f - i as f32;
        let l = &mut self.last[s.s * 16 + node];
        let near = l[i] as f32 * (1.0 - e) + l[i + 1] as f32 * e;
        let mixed = pm * 0.5 + near * (0.5 / 4294967296.0);
        let bit = c.bit(bit, ((mixed * 65536.0) as u32).clamp(16, 65536 - 16));
        let j = i + (e > 0.5) as usize;
        if bit { l[j] += (u32::MAX - l[j]) >> 7 } else { l[j] -= l[j] >> 7 }
        let goal = bit as u32 as f32;
        let et = (goal - pm) * 0.0005;
        tw[0] += et * sa; tw[1] += et * sb; tw[2] += et * sd;
        (bit, goal)
    }
    /// 0, 1, 2 ... step by step, then the lower bits. `hope`: about how large it may be, how sure that is, the place.
    #[inline(always)]
    pub(crate) fn number<C: Coder>(&mut self, c: &mut C, t: &Tables, p: &Place, s: Sets, v: u32, hope: (f32, usize, usize)) -> u32 {
        let class = if v < 9 { v } else { 40 - (v - 8).leading_zeros() };
        let mut n = 0;
        while n < 22 && if n < 16 { self.bit(c, t, p, s, n as usize, class > n) } else { c.bit(class > n, 32768) } { n += 1 }
        if n < 9 { return n }
        let e = n - 9;
        let rest = v.wrapping_sub(8 + (1 << e)) & ((1 << e) - 1);
        let mut low = 0;
        for k in (0..e).rev() {
            let len = 1u32 << (k + 1);
            let from = 8 + (1 << e) + (low << (k + 1));
            let at = (((hope.0 - from as f32) * 12.0 / len as f32) as i32).clamp(-9, 20).wrapping_add(9) as usize & 31;
            let (d, e) = ((e as usize).min(12), (e - 1 - k).min(3) as usize);
            let place = d * 4 + e;
            let [a, b, g, h] = &mut self.lower;
            let slots = [&mut a[place * 32 + at], &mut b[(place * 32 + at) * 16 + hope.1.min(15)], &mut g[place * 64 + hope.2], &mut h[(place * 16 + (low as usize & 7) + 8 * (e > 2) as usize) & 1023]];
            low = low << 1 | mixed(c, t, rest >> k & 1 == 1, slots, &mut self.lw[place], 0.004, 400) as u32;
        }
        8 + (1 << e) + low
    }
}

const F: usize = 32;
/// Learns how a number follows from others (least squares, recent blocks count more).
#[repr(align(64))]
struct Rule { a: [[f32; F]; F], b: [f32; F], w: [f32; F], e: f32 }
impl Rule {
    fn new() -> Self { let mut a = [[0.0; F]; F]; for k in 0..F { a[k][k] = 1e-3 } Rule { a, b: [0.0; F], w: [0.0; F], e: 0.0 } }
    #[inline(always)]
    fn guess(&self, x: &[f32; F]) -> f32 {
        let mut d = [0f32; 8];
        for r in 0..F / 8 { for k in 0..8 { d[k] += x[r * 8 + k] * self.w[r * 8 + k] } }
        ((d[0] + d[4]) + (d[2] + d[6])) + ((d[1] + d[5]) + (d[3] + d[7]))
    }
    #[inline(always)]
    fn learn(&mut self, x: &[f32; F], y: f32, g: f32) {
        for i in 0..F { let f = x[i]; for k in 0..(i / 8 + 1) * 8 { self.a[i][k] += f * x[k] } }
        for k in 0..F { self.b[k] += y * x[k] }
        self.e += ((y - g) * (y - g) - self.e) * 0.02;
    }
    #[inline(always)]
    fn fade(&mut self, f: f32) { for i in 0..F { for k in 0..(i / 8 + 1) * 8 { self.a[i][k] *= f } self.b[i] *= f } }
    #[inline(always)]
    fn solve(&mut self) {
        let ridge = 0.00003;
        let mut l = [[0f32; F]; F];
        let mut mean = 0f32;
        for k in 0..F { mean += self.a[k][k] }
        let add = mean / F as f32 * ridge + 1e-3;
        // Cholesky, row by row.
        for i in 0..F {
            for j in 0..=i {
                let mut d = [0f32; 8];
                for r in 0..j.div_ceil(8) { for k in 0..8 { d[k] += l[i][r * 8 + k] * l[j][r * 8 + k] } }
                let s = self.a[i][j] - (((d[0] + d[4]) + (d[2] + d[6])) + ((d[1] + d[5]) + (d[3] + d[7])));
                if i == j { let s = s + add + self.a[i][i] * ridge; if !(s > 1e-9) { return } l[i][i] = s.sqrt() } else { l[i][j] = s / l[j][j] }
            }
        }
        let mut y = [0f32; F];
        for i in 0..F { let mut s = self.b[i]; for k in 0..i { s -= l[i][k] * y[k] } y[i] = s / l[i][i] }
        let mut w = [0f32; F];
        for i in (0..F).rev() { let mut s = y[i]; for k in i + 1..F { s -= l[k][i] * w[k] } w[i] = s / l[i][i] }
        self.w = w;
    }
}

#[inline(always)]
fn size(v: i32) -> i32 { 32 - v.unsigned_abs().leading_zeros() as i32 }
/// 0 to 7, then four steps for every doubling.
#[inline(always)]
pub(crate) fn fine(v: i32) -> i32 { if v < 8 { v } else { let n = size(v); n * 4 + (v >> (n - 3) & 3) - 8 } }
#[inline(always)]
pub(crate) fn level(v: i32) -> i32 { if v < 4 { v } else { let n = size(v); n * 2 + (v >> (n - 2) & 1) - 2 } }

pub struct Part<'a> { pub wide: usize, pub h: usize, pub v: usize, pub quant: [i32; 64], pub blocks: &'a mut [Block] }

const NONE: Block = [0; 64];

#[derive(Clone, Copy, Default)]
struct Seen { count: u8, miss: i16, low: [i16; 8], right: [i16; 8], low2: [i16; 8], right2: [i16; 8] }

pub fn code<C: Coder>(c: &mut C, t: &Tables, parts: &mut [Part]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("lzcnt") && std::env::var_os("FOTARKA_NO_AVX2").is_none() {
        // SAFETY: the processor has these. The steps are the same either way.
        return unsafe { quick(c, t, parts) };
    }
    model(c, t, parts)
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
unsafe fn quick<C: Coder>(c: &mut C, t: &Tables, parts: &mut [Part]) { model(c, t, parts) }

const COS: [f64; 9] = [1.0, 0.98078528040323044913, 0.92387953251128675613, 0.83146961230254523708, 0.70710678118654752440, 0.55557023301960222474, 0.38268343236508977173, 0.19509032201612826785, 0.0];
/// WAVES[u][x]
const WAVES: [[f32; 8]; 8] = {
    let mut t = [[0.0; 8]; 8];
    let mut u = 0;
    while u < 8 { let mut x = 0; while x < 8 {
        let k = (2 * x + 1) * u % 32;
        let a = if k <= 16 { k } else { 32 - k };
        t[u][x] = if u == 0 { COS[4] as f32 } else if a <= 8 { COS[a] as f32 } else { -COS[16 - a] as f32 };
        x += 1;
    } u += 1 }
    t
};

#[inline(always)]
fn model<C: Coder>(c: &mut C, t: &Tables, parts: &mut [Part]) {
    let mut counts: Vec<Vec<Seen>> = Vec::new();
    let mut nets: Vec<(Net, Net)> = Vec::new();
    let show = watch::on();
    let (most_h, most_v) = (parts.iter().map(|p| p.h).max().unwrap_or(1), parts.iter().map(|p| p.v).max().unwrap_or(1));
    let colours = parts.len();
    for part in 0..parts.len() {
        let group = (part > 0) as usize;
        if nets.len() <= group { nets.push((Net::new(t, 14, 64 * 2, 1024, 1024, 64, RATE), Net::new(t, 12, 64, 64, 512, 64, RATE))) }
        let (net, signs) = &mut nets[group];
        let (before, rest) = parts.split_at_mut(part);
        let p = &mut rest[0];
        let (wide, q) = (p.wide, std::array::from_fn::<f32, 64, _>(|k| p.quant[k] as f32));
        let cr = (part > 1) as i32;
        let mut seen = vec![Seen::default(); p.blocks.len()];
        let mut power = std::array::from_fn::<f32, 64, _>(|k| q[k] * q[k] * if k == 0 { 40.0 } else { 4.0 / (1 + (k & 7) + (k >> 3)) as f32 }); // mean square of every number
        let mut noise = [[q[1] * q[1]; 8]; 2];
        let mut usual = [0i32; 64]; // mean size * 256
        let mut slack = 0i32;
        let (mut dcs, mut dn) = (Rule::new(), 0u32);
        let mut way: Vec<Rule> = (0..64).map(|_| Rule::new()).collect();
        let mut much: Vec<Rule> = (0..64).map(|_| Rule::new()).collect();
        let soft: [f32; 2048] = std::array::from_fn(|v| if v < 4 { v as f32 } else { fine(v as i32) as f32 * 0.5 + 2.0 });
        let soft = |v: i32| soft[v.unsigned_abs().min(2047) as usize];
        let (mut fresh, mut seen_n) = ([0u32; 64], [0u32; 64]);
        let mut sx = [[0f32; F]; 64];
        let mut mx = [[0f32; F]; 64];
        let mut gs = [(0f32, 0f32); 64];
        for i in 0..p.blocks.len() {
            let (x, y) = (i % wide, i / wide);
            if x == 0 { crate::pool::hold() }
            let before_ = if show { c.bits() } else { 0.0 };
            let (rest, now) = p.blocks.split_at_mut(i);
            let b = &mut now[0];
            let up = if y > 0 { &rest[i - wide] } else { &NONE };
            let left = if x > 0 { &rest[i - 1] } else { &NONE };
            let corner = if x > 0 && y > 0 { &rest[i - wide - 1] } else { &NONE };
            let side = if y > 0 && x + 1 < wide { &rest[i - wide + 1] } else { &NONE };
            let up2 = if y > 1 { &rest[i - 2 * wide] } else { up };
            let left2 = if x > 1 { &rest[i - 2] } else { left };
            let (su, sl) = (if y > 0 { seen[i - wide] } else { Seen::default() }, if x > 0 { seen[i - 1] } else { Seen::default() });
            // The same place in the parts that are done.
            let (mut mate, mut light) = (&NONE, 0i32);
            if part > 0 {
                let l = &before[0];
                let (fx, fy) = (l.h / p.h.max(1), l.v / p.v.max(1));
                let mut n = 0;
                for a in 0..fy.max(1) { for d in 0..fx.max(1) { if let Some(s) = counts[0].get((y * fy + a) * l.wide + x * fx + d) { light += s.count as i32; n += 1 } } }
                light /= n.max(1);
                if part > 1 { if let Some(m) = before[1].blocks.get(i) { mate = m } }
            }
            // How many numbers are not zero.
            let count = b[1..].iter().filter(|v| **v != 0).count() as i32;
            let (na, nl) = (su.count as i32, sl.count as i32);
            let nc = if x > 0 && y > 0 { seen[i - wide - 1].count as i32 } else { 0 };
            let ns = if y > 0 && x + 1 < wide { seen[i - wide + 1].count as i32 } else { na };
            let n2 = (if y > 1 { seen[i - 2 * wide].count as i32 } else { na }, if x > 1 { seen[i - 2].count as i32 } else { nl });
            let around = if x == 0 { 2 * na } else if y == 0 { 2 * nl } else { na + nl };
            let nm = if part > 1 { counts[1].get(i).map_or(0, |s| s.count as i32) } else { 0 };
            let h = [hash([2, na, nl]), hash([4, nl, nc]), hash([6, light, nm]), hash([7, nm, around / 4]),
                hash([8, (around * 2 + nc + ns + n2.0 + n2.1) / 4]), hash([9, na.max(nl), na.min(nl) / 4]), hash([12, around / 4, (nc + ns) / 4, (n2.0 + n2.1) / 8]), hash([13, slack / 64]),
                hash([14, slack / 128, around / 3]), hash([16, (na + nl + nc - 9) / 3, ns / 3]), hash([101, na]), hash([103, nc, nl]),
                hash([104, ns, n2.0]), hash([106, light, around / 4]), hash([107, nm, na, nl]), hash([108])];
            let at = signs.place(h);
            let s = Sets { a: 0, b: 0, d: (level(na).min(15) * 16 + level(nl).min(15)) as usize, s: 0 };
            let mut n = 1usize;
            for k in (3..6).rev() { n = n * 2 | signs.bit(c, t, &at, s, n, count >> k & 1 == 1) as usize }
            let at = signs.place(h.map(|h| h ^ (n as u32).wrapping_mul(0x2545F491)));
            let s = Sets { a: n, b: n, d: 256 + n * 16 + level(around / 2).min(15) as usize, s: n };
            let mut low = 1usize;
            for k in (0..3).rev() { low = low * 2 | signs.bit(c, t, &at, s, low, count >> k & 1 == 1) as usize }
            let count = ((n & 7) << 3 | low & 7) as i32;
            slack += (count * 64 - slack) / 8;

            // What the edges of the blocks beside and above say: for every row of numbers, what its waves add up to at the border.
            let mut goal = [[0f32; 8]; 2];
            let mut open = [[0f32; 8]; 2]; // how much the unknown numbers still vary
            for v in 0..8 {
                let (mut a, mut d, mut e, mut f) = (0f32, 0f32, 0f32, 0f32);
                for u in 0..8 {
                    let (h, w) = (v * 8 + u, u * 8 + v);
                    let one = if u & 1 == 1 { -1.0 } else { 1.0 };
                    if h > 0 { a += left[h] as f32 * q[h] * one }
                    if w > 0 { d += up[w] as f32 * q[w] * one }
                    e += power[h];
                    f += power[w];
                }
                (goal[0][v], goal[1][v], open[0][v], open[1][v]) = (a, d, e, f);
            }
            let source = *b;
            *b = NONE;
            let (mut rest, mut sum) = (count, 0i32);
            let mut touched = 0u64;
            let mut hist = 0u32;
            for j in (1..64usize).rev() {
                if rest == 0 { break }
                let k = ZIGZAG[j];
                touched |= 1 << k;
                let (u, v) = (k & 7, k >> 3);
                let abs = |b: &Block, k: usize| (b[k] as i32).abs();
                let own = power[k];
                // The forecast: both borders, as far as they can be trusted.
                let (rh, rv) = (open[0][v] - own + noise[0][v], open[1][u] - own + noise[1][u]);
                let (th, tv) = (if x > 0 { 1.0 / rh } else { 0.0 }, if y > 0 { 1.0 / rv } else { 0.0 });
                let all = 1.0 / (1.0 / own + th + tv);
                let guess = (goal[0][v] * th + goal[1][u] * tv) * all / q[k];
                let (gh, gv) = (goal[0][v] * own * th / (1.0 + own * th) / q[k], goal[1][u] * own * tv / (1.0 + own * tv) / q[k]);
                let (guess, simple) = {
                    let f = &mut sx[k];
                    for a in 0..8 { let (h, w) = (v * 8 + a, a * 8 + u);
                        f[a] = left[h] as f32 * q[h]; f[8 + a] = up[w] as f32 * q[w];
                        f[16 + a] = if a > u { b[h] as f32 * q[h] } else { 0.0 }; f[24 + a] = if a > v { b[w] as f32 * q[w] } else { 0.0 } }
                    let e = guess * q[k];
                    if u == 0 { f[16] = 0.0 } f[16] = e;
                    let g = way[k].guess(f); gs[k].0 = g;
                    (g / q[k], guess)
                };
                let g = ((guess.abs() * 8.0).min(4000.0)) as i32;
                let (hh, hv) = ((gh.abs() * 4.0).min(4000.0) as i32, (gv.abs() * 4.0).min(4000.0) as i32);
                let wide_ = ((all.sqrt() / q[k]) * 8.0).min(4000.0) as i32;
                let (au, al, ac, as_) = (abs(up, k), abs(left, k), abs(corner, k), abs(side, k));
                let near = 2 * (au + al) + ac + as_;
                let (i1, i2, i3) = (if u < 7 { abs(b, k + 1) } else { 0 }, if v < 7 { abs(b, k + 8) } else { 0 }, if u < 7 && v < 7 { abs(b, k + 9) } else { 0 });
                let i4 = if u < 6 { abs(b, k + 2) } else { 0 } + if v < 6 { abs(b, k + 16) } else { 0 };
                let inner = 2 * (i1 + i2) + i3 + i4;
                let dense = rest * 16 / j as i32;
                let place = (k as i32) << 1 | cr;
                let m = abs(mate, k);
                let us = usual[k] / 16;
                let likely = {
                    let f = &mut mx[k];
                    *f = [soft(au), soft(al), soft(ac), soft(as_), soft(abs(up2, k)), soft(abs(left2, k)), soft(i1), soft(i2), soft(i3), if u < 6 { soft(abs(b, k + 2)) } else { 0.0 }, if v < 6 { soft(abs(b, k + 16)) } else { 0.0 },
                        if u < 7 { soft(abs(up, k + 1)) } else { 0.0 }, if u < 7 { soft(abs(left, k + 1)) } else { 0.0 }, if v < 7 { soft(abs(up, k + 8)) } else { 0.0 }, if v < 7 { soft(abs(left, k + 8)) } else { 0.0 },
                        if u > 0 { soft(abs(up, k - 1)) } else { 0.0 }, if u > 0 { soft(abs(left, k - 1)) } else { 0.0 }, if v > 0 { soft(abs(up, k - 8)) } else { 0.0 }, if v > 0 { soft(abs(left, k - 8)) } else { 0.0 },
                        rest as f32 / j as f32 * 4.0, rest as f32 * 0.1, soft(sum), guess.abs().min(20.0), simple.abs().min(20.0), soft(m), light as f32 * 0.1, 1.0, us as f32 / 16.0, count as f32 * 0.1, (na + nl) as f32 * 0.05,
                        if rest as f32 / j as f32 > 0.7 { 1.0 } else { 0.0 }, if u > 0 && v < 7 { soft(abs(b, k + 7)) } else { 0.0 }];
                    let g = much[k].guess(f); gs[k].1 = g; (g.max(0.0) * 16.0).min(4000.0) as i32
                };
                let h = [hash([21, place, rest, level(inner)]), hash([23, place, fine(g), dense]), hash([25, place, dense, fine(likely) / 2]), hash([26, place, level(i1), level(i2), level(i3), level(i4)]),
                hash([27, place, fine(likely)]), hash([28, fine(likely), dense, cr]), hash([31, place, level(sum), rest]), hash([32, place, fine(g), level(near)]),
                hash([33, place, fine(wide_), level(inner)]), if part == 0 { hash([35, place, fine(us), dense]) } else { hash([35, place, light, m]) }, hash([121, place]), hash([123, place, hist as i32]),
                hash([124, place, fine(likely) / 3, (guess * 2.0).max(-40.0).min(40.0) as i32]), hash([126, place, rest, fine(likely) / 3]), hash([127, place, level(sum), fine(likely) / 3]), hash([128, place, au, al, i1.min(9), i2.min(9)])];
                let at = net.place(h);
                let s = Sets { d: ((level(au + al).min(15) * 8 + level(i1 + i2).min(7)) * 8 + level(wide_).min(7)) as usize, a: j + 64 * (rest == j as i32) as usize, b: (dense.min(15) as usize) * 64 + (fine(likely).min(31) as usize) * 2 + (g > 6) as usize, s: (fine(likely) as usize).min(63) };
                let real = (source[k] as i32).unsigned_abs();
                let hope = (guess.abs(), level((way[k].e.max(0.0).sqrt() / q[k] * 2.0).min(2000.0) as i32) as usize, k);
                let n = if rest == j as i32 { net.number(c, t, &at, s, real.wrapping_sub(1), hope).wrapping_add(1) } else { net.number(c, t, &at, s, real, hope) } as i32;
                usual[k] += ((n.min(255) << 8) - usual[k]) >> 4;
                if n > 0 {
                    rest -= 1;
                    sum += n;
                    let sg = |v: i16| v.signum() as i32;
                    let way = if guess < 0.0 { -1 } else { 1 };
                    let (wh, wv) = (if gh < 0.0 { -1 } else { 1 } * level(hh), if gv < 0.0 { -1 } else { 1 } * level(hv));
                    let (sh, sv) = (fine((gh.abs() * 8.0).min(4000.0) as i32) * if gh < 0.0 { -1 } else { 1 }, fine((gv.abs() * 8.0).min(4000.0) as i32) * if gv < 0.0 { -1 } else { 1 });
                    let ms = (mate[k] as i32).clamp(-9, 9);
                    let h = [hash([41, wh, wv]), hash([43, way * fine(g), n.min(9)]), hash([45, place, ms]), hash([46, ms, way * level(g)]),
                hash([47, place, sg(if u < 7 { b[k + 1] } else { 0 }), sg(if v < 7 { b[k + 8] } else { 0 }), sg(if u < 7 && v < 7 { b[k + 9] } else { 0 })]), hash([48, place, sg(if u < 6 { b[k + 2] } else { 0 }), sg(if v < 6 { b[k + 16] } else { 0 }), way * level(g)]), hash([51, place, sv]), hash([52, sh, n.min(5)]),
                hash([53, sv, n.min(5)]), hash([55, place, n.min(3), way * level(g)]), hash([141, place, up[k] as i32, left[k] as i32]), hash([143, place, hist as i32]),
                hash([144, place, n.min(30), way * level(g)]), hash([146, (guess * 4.0).max(-80.0).min(80.0) as i32, (simple * 2.0).max(-40.0).min(40.0) as i32]), hash([147, place, up[k] as i32, n.min(9)]), hash([148, place, left[k] as i32, n.min(9)])];
                    let at = signs.place(h);
                    let s = Sets { d: 400 + fine(wide_).min(63) as usize, a: 16 + level(g).min(15) as usize, b: 16 + n.min(8) as usize, s: 16 };
                    let minus = signs.bit(c, t, &at, s, 0, source[k] < 0);
                    b[k] = if minus { -n } else { n } as i16;
                }
                hist = hist << 8 | b[k] as u8 as u32;
                let f = b[k] as f32 * q[k];
                goal[0][v] -= f;
                goal[1][u] -= f;
                open[0][v] -= own;
                open[1][u] -= own;
            }
            // How well did that work?
            if count > 0 { if x > 0 { for v in 1..8 { let e = goal[0][v]; noise[0][v] += (e * e - noise[0][v]) * 0.03 } }
            if y > 0 { for v in 1..8 { let e = goal[1][v]; noise[1][v] += (e * e - noise[1][v]) * 0.03 } }
            for k in 1..64 { let f = b[k] as f32 * q[k]; power[k] += (f * f + q[k] * q[k] * 0.01 - power[k]) * 0.02 } }

            // Learn from what was coded.
            for j in 1..64 { let k = ZIGZAG[j]; if touched >> k & 1 == 1 { way[k].learn(&sx[k], b[k] as f32 * q[k], gs[k].0); much[k].learn(&mx[k], soft(b[k] as i32), gs[k].1); fresh[k] += 1;
                if fresh[k] >= 256 || (seen_n[k] < 8 && fresh[k] >= 8 << seen_n[k].min(3)) { fresh[k] = 0; seen_n[k] += 1; way[k].solve(); much[k].solve(); way[k].fade(0.99); much[k].fade(0.99) } } }
            // Brightness: continue the slopes of the neighbours.
            let mut half = [[0f32; 8]; 8];
            for v in 0..8 { for u in 0..8 {
                let k = v * 8 + u;
                if k == 0 || b[k] == 0 { continue }
                let f = b[k] as f32 * q[k];
                for x in 0..8 { half[v][x] += f * WAVES[u][x] }
            } }
            let mut px = [0i32; 64]; // brightness * 8, without the mean
            for y in 0..8 {
                let mut s = [0f32; 8];
                for v in 0..8 { let f = WAVES[v][y]; for x in 0..8 { s[x] += half[v][x] * f } }
                for x in 0..8 { px[y * 8 + x] = (s[x] * 2.0) as i32 }
            }
            let mut guesses = [0i32; 16];
            let q0f = p.quant[0] as f32;
            let mut n = 0;
            let ends = |a: i16, b: i16, c: i32, d: i32| { let (a, b) = (a as i32, b as i32); b + (b - a) / 2 - c + (d - c) / 2 };
            if y > 0 { for k in 0..8 { guesses[n] = ends(su.low2[k], su.low[k], px[k], px[8 + k]); n += 1 } }
            if x > 0 { for k in 0..8 { guesses[n] = ends(sl.right2[k], sl.right[k], px[8 * k], px[8 * k + 1]); n += 1 } }
            let q0 = p.quant[0].max(1);
            let (mu, ml) = if y > 0 && x > 0 { (guesses[..8].iter().sum::<i32>() / 8, guesses[8..].iter().sum::<i32>() / 8) } else { let m = guesses[..n].iter().sum::<i32>() / n.max(1) as i32; (m, m) };
            let edges = guesses;
            let g = &mut guesses[..n];
            g.sort_unstable();
            let (mean, spread) = if n == 0 { (0, 0) } else { (g[n / 4..n - n / 4].iter().sum::<i32>() / (n - n / 4 * 2) as i32, g[n - 1 - n / 8] - g[n / 8]) };
            let simple = mean.clamp(-20000, 20000);
            let dcx: [f32; F] = {
                let base = simple as f32;
                let dc = |b: &Block| b[0] as f32 * p.quant[0] as f32 - base;
                let mut f = [0f32; F];
                if y > 0 && x > 0 { f[..16].copy_from_slice(&edges.map(|v| v as f32 - base)); (f[16], f[17], f[18]) = (dc(up), dc(left), dc(corner)); f[19] = if x + 1 < wide { dc(side) } else { f[16] }; (f[20], f[21]) = (dc(up2), dc(left2));
                    (f[22], f[23]) = (su.miss as f32 * q0f, sl.miss as f32 * q0f); f[24] = (mu - simple) as f32; f[25] = (ml - simple) as f32;
                    (f[26], f[27], f[28]) = (if part > 1 { counts[1].get(i).map_or(0, |s| s.miss) as f32 * before[1].quant[0] as f32 } else { 0.0 }, b[1] as f32 * q[1], b[8] as f32 * q[8]); }
                f
            };
            let dg = dcs.guess(&dcx).max(-4000.0).min(4000.0);
            let exact = (simple + dg as i32).clamp(-20000, 20000);
            let guess = exact.div_euclid(q0).clamp(-2047, 2047);
            let part_ = (exact.rem_euclid(q0) * 8 / q0) as i32;
            let (em, el) = (su.miss as i32, sl.miss as i32);
            let miss = (em.abs() + el.abs()) * if x == 0 || y == 0 { 2 } else { 1 };
            let sp = spread / q0;
            let apart = (mu - ml) / q0;
            let me = if part > 1 { counts[1].get(i).map_or(0, |s| s.miss as i32) } else if part == 1 { 0 } else { 0 };
            let e = b0(&source) - guess;
            let h = [hash([61, level(miss)]), hash([63, level(sp), count / 4]), hash([65, level(apart.abs()), level(sp)]), hash([66, count, level(miss)]),
                hash([67, level(me.abs()), level(sp)]), hash([68, level(me.abs()), cr]), hash([71, light / 2, level(sp)]), hash([72, fine(sp), level(apart.abs()), level(miss)]),
                hash([73, fine(miss)]), hash([75, part_, level(sp)]), hash([161]), hash([163, (dg as i32 / q0).clamp(-20, 20)]),
                hash([164, level(sp), part_ / 2, level(miss)]), hash([166, level(em.abs()), level(sp)]), hash([167, level(el.abs()), level(sp)]), hash([168, level(up[1].unsigned_abs() as i32 + left[8].unsigned_abs() as i32), level(sp)])];
            let at = signs.place(h);
            let s = Sets { d: 480, a: 40 + level(sp).min(15) as usize, b: 40 + level(miss).min(15) as usize, s: 40 };
            let n = signs.number(c, t, &at, s, e.unsigned_abs(), (0.0, level(sp) as usize, 0)) as i32;
            let mut e2 = n;
            if n > 0 {
                let w = |v: i32| v.clamp(-3, 3);
                let h = [hash([81, part_, n.min(5)]), hash([83, w(me), cr]), hash([85, w((mu - exact) / q0), w((ml - exact) / q0)]), hash([86, w(em)]),
                hash([87, w(el)]), hash([88, w(me * 2 / 3), part_]), hash([91, w(em + el), n.min(3)]), hash([92, me.clamp(-20, 20)]),
                hash([93, w(mu / q0 - guess), n.min(3)]), hash([95]), hash([181, (dg * 4.0) as i32 / q0]), hash([183, w(em), w(el), w(me)]),
                hash([184, part_, w(em + el)]), hash([186, b[1].clamp(-9, 9) as i32]), hash([187, b[8].clamp(-9, 9) as i32]), hash([188, b[1].signum() as i32, b[8].signum() as i32, part_ / 2])];
                let at = signs.place(h);
                if signs.bit(c, t, &at, Sets { a: 60, b: 60, d: 490, s: 60 }, 0, e < 0) { e2 = -n }
            }
            b[0] = (guess + e2) as i16;
            let base = b[0] as i32 * p.quant[0];
            if show {
                let light = |v: i32| (v * p.quant[0]) as f32 / 8.0 + if part == 0 || colours != 3 { 128.0 } else { 0.0 };
                let (used, sx, sy) = (c.bits() - before_, most_h / p.h, most_v / p.v);
                if part < 3 { watch::block(x * sx, y * sy, sx, sy, part, light(b[0] as i32), light(guess), used) }
                if part == 0 {
                    watch::row(y * sy, (y + 1) * sy);
                    if watch::wants_cell(x * sx, y * sy) { let both = (x > 0) as u8 + (y > 0) as u8; let w = 1.0 / both.max(1) as f32; watch::look(x * sx * 8, y * sy * 8, light(guess), light(b[0] as i32), used, &[(0, -1), (1, 0)], &[(x > 0) as u8 as f32 * w, (y > 0) as u8 as f32 * w], &[light(left[0] as i32), light(up[0] as i32)]) }
                }
            }
            if x > 0 && y > 0 { dcs.learn(&dcx, (base - simple) as f32, dg); dn += 1; if dn == 256 || dn < 256 && dn % 32 == 0 { dcs.solve(); if dn == 256 { dcs.fade(0.98); dn = 0; } } }
            let mut s = Seen { count: count as u8, miss: e2.clamp(-2000, 2000) as i16, ..Default::default() };
            let fit = |v: i32| v.clamp(-32000, 32000) as i16;
            for k in 0..8 { (s.low2[k], s.low[k], s.right2[k], s.right[k]) = (fit(px[48 + k] + base), fit(px[56 + k] + base), fit(px[8 * k + 6] + base), fit(px[8 * k + 7] + base)) }
            seen[i] = s;
        }
        counts.push(seen);
    }
}
#[inline(always)]
fn b0(b: &Block) -> i32 { b[0] as i32 }
