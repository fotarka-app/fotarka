//! Combines eight predictions of a yes/no decision. Each counts by its value and by how sure it is, with two sets of weights and a last correction.
use crate::coder::*;
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Line([u32; 16]);
pub type Lines<const G: usize> = [[u32; 8]; G];
const STRETCH: f32 = std::f32::consts::LN_2 / (1 << 23) as f32;
#[derive(Clone, Copy)]
#[repr(align(32))]
struct W<const G: usize>([[f32; 16]; G]);
pub struct Net<const G: usize> { slots: Vec<Line>, w1: Vec<W<G>>, w2: Vec<W<G>>, fix: Vec<[f32; 24]>, bits: u32, rate: f32, limit: u32 }
impl<const G: usize> Net<G> {
    pub fn new(sets: usize, sets2: usize, bits: u32, rate: f32, limit: u32) -> Self {
        let w = |v: f32| W([std::array::from_fn(|k| if k < 8 { v / G as f32 } else { 0.0 }); G]);
        Net { slots: vec![Line([2097152 << 10; 16]); 8 * G << bits], w1: vec![w(0.15); sets * 16], w2: vec![w(0.15); sets2 * 16], fix: vec![std::array::from_fn(|k| (k as f32 - 11.5) * 0.7); sets * 16], bits, rate, limit }
    }
    #[inline(always)]
    pub fn place(&self, h: [[u32; 8]; G]) -> Lines<G> {
        let mut p = [[0; 8]; G];
        for g in 0..G { for k in 0..8 { p[g][k] = ((g * 8 + k) as u32) << self.bits | h[g][k].wrapping_mul(0x85EBCA6B) >> (32 - self.bits) } }
        #[cfg(target_arch = "x86_64")]
        // SAFETY: only a hint for the processor.
        for k in p.iter().flatten() { unsafe { std::arch::x86_64::_mm_prefetch::<3>(self.slots.as_ptr().add(*k as usize).cast()) } }
        #[cfg(target_arch = "aarch64")]
        for k in p.iter().flatten() { crate::mix::soon(self.slots.as_ptr().wrapping_add(*k as usize)) }
        p
    }
    /// `node` is below 16; `set` and `set2` are below the numbers given to `new`.
    #[inline(always)]
    pub fn bit<C: Coder, const AVX: bool>(&mut self, c: &mut C, t: &Tables, set: usize, set2: usize, p: &Lines<G>, node: usize, bit: bool) -> bool {
        assert!(set * 16 < self.w1.len() && set2 * 16 < self.w2.len());
        #[cfg(target_arch = "x86_64")]
        // SAFETY: AVX is only true after a check of the processor, `place` keeps to the size of the table, and the sets were checked.
        if AVX { return unsafe { self.quick(c, t, set, set2, p, node, bit) } }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: every ARM processor with 64 bits has these instructions; the rest as above.
        return unsafe { self.arm(c, t, set, set2, p, node, bit) };
        #[cfg(not(target_arch = "aarch64"))]
        self.plain(c, t, set, set2, p, node, bit)
    }
    #[cfg(target_arch = "aarch64")]
    #[allow(clippy::too_many_arguments)]
    unsafe fn arm<C: Coder>(&mut self, c: &mut C, t: &Tables, set: usize, set2: usize, p: &Lines<G>, node: usize, bit: bool) -> bool {
        use crate::mix::{gather, scatter, total};
        use std::arch::aarch64::*;
        let node = node & 15;
        unsafe {
            let w1 = self.w1.as_mut_ptr().add(set * 16 + node).cast::<f32>();
            let w2 = self.w2.as_mut_ptr().add(set2 * 16 + node).cast::<f32>();
            let s = self.slots.as_mut_ptr().cast::<u32>();
            let (z, one) = (vdupq_n_f32(0.0), vdupq_n_f32(1.0));
            let at: [[*mut u32; 8]; G] = std::array::from_fn(|g| std::array::from_fn(|k| s.add(p[g][k] as usize * 16 + node)));
            let (mut qs, mut ns, mut xs, mut ys) = ([[z; 2]; G], [[vdupq_n_u32(0); 2]; G], [[z; 2]; G], [[z; 2]; G]);
            let mut sum = [z; 2];
            for g in 0..G { for h in 0..2 {
                let v = gather(&at[g], h * 4);
                let q = vmulq_n_f32(vcvtq_f32_u32(vshrq_n_u32::<10>(v)), 1.0 / 4194304.0);
                let q = vminq_f32(vmaxq_f32(q, vdupq_n_f32(0.0002)), vdupq_n_f32(0.9998));
                let n = vandq_u32(v, vdupq_n_u32(1023));
                let x = vmulq_n_f32(vcvtq_f32_s32(vsubq_s32(vreinterpretq_s32_f32(q), vreinterpretq_s32_f32(vsubq_f32(one, q)))), STRETCH);
                let y = vdivq_f32(x, vaddq_f32(vcvtq_f32_u32(n), vdupq_n_f32(1.5)));
                let (a, b) = (16 * g + 4 * h, 16 * g + 8 + 4 * h);
                sum[h] = vaddq_f32(sum[h], vaddq_f32(vmulq_f32(x, vaddq_f32(vld1q_f32(w1.add(a)), vld1q_f32(w2.add(a)))), vmulq_f32(y, vaddq_f32(vld1q_f32(w1.add(b)), vld1q_f32(w2.add(b))))));
                (qs[g][h], ns[g][h], xs[g][h], ys[g][h]) = (q, n, x, y);
            } }
            let dot = total(sum[0], sum[1]).clamp(-7.9, 7.9);
            let (bit, e) = Self::last(self.fix.get_unchecked_mut(set * 16 + node), c, t, dot, bit);
            let (e, goal) = (e * self.rate, vdupq_n_f32(if bit { 1.0 } else { 0.0 }));
            for g in 0..G { for h in 0..2 {
                let (ux, uy) = (vmulq_n_f32(xs[g][h], e), vmulq_n_f32(ys[g][h], e));
                let (a, b) = (16 * g + 4 * h, 16 * g + 8 + 4 * h);
                for (w, u) in [(w1.add(a), ux), (w1.add(b), uy), (w2.add(a), ux), (w2.add(b), uy)] { vst1q_f32(w, vaddq_f32(vld1q_f32(w), u)) }
                let (q, n) = (qs[g][h], ns[g][h]);
                let q = vaddq_f32(q, vdivq_f32(vsubq_f32(goal, q), vaddq_f32(vcvtq_f32_u32(n), vdupq_n_f32(1.6))));
                let n = vminq_u32(vaddq_u32(n, vdupq_n_u32(1)), vdupq_n_u32(self.limit));
                scatter(&at[g], h * 4, vorrq_u32(vshlq_n_u32::<10>(vcvtq_u32_f32(vmulq_n_f32(q, 4194304.0))), n));
            } }
            bit
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn plain<C: Coder>(&mut self, c: &mut C, t: &Tables, set: usize, set2: usize, p: &Lines<G>, node: usize, bit: bool) -> bool {
        let node = node & 15;
        let (w1, w2) = (&mut self.w1[set * 16 + node].0, &mut self.w2[set2 * 16 + node].0);
        let (mut q, mut n, mut x, mut y, mut sum) = ([[0f32; 8]; G], [[0u32; 8]; G], [[0f32; 8]; G], [[0f32; 8]; G], [0f32; 8]);
        for g in 0..G { for k in 0..8 {
            let v = self.slots[p[g][k] as usize].0[node];
            let z = ((v >> 10) as f32 * (1.0 / 4194304.0)).max(0.0002).min(0.9998);
            q[g][k] = z;
            n[g][k] = v & 1023;
            x[g][k] = (z.to_bits() as i32).wrapping_sub((1.0 - z).to_bits() as i32) as f32 * STRETCH;
            y[g][k] = x[g][k] / (n[g][k] as f32 + 1.5);
            sum[k] += x[g][k] * (w1[g][k] + w2[g][k]) + y[g][k] * (w1[g][k + 8] + w2[g][k + 8]);
        } }
        let dot = (((sum[0] + sum[4]) + (sum[2] + sum[6])) + ((sum[1] + sum[5]) + (sum[3] + sum[7]))).clamp(-7.9, 7.9);
        let (bit, e) = Self::last(&mut self.fix[set * 16 + node], c, t, dot, bit);
        let e = e * self.rate;
        for g in 0..G { for k in 0..8 {
            let (ux, uy) = (e * x[g][k], e * y[g][k]);
            w1[g][k] += ux; w1[g][k + 8] += uy; w2[g][k] += ux; w2[g][k + 8] += uy;
            let z = q[g][k] + (if bit { 1.0 } else { 0.0 } - q[g][k]) / (n[g][k] as f32 + 1.6);
            self.slots[p[g][k] as usize].0[node] = ((z * 4194304.0) as i32 as u32) << 10 | (n[g][k] + 1).min(self.limit);
        } }
        bit
    }
    /// A last correction, then the bit itself. Returns it with the error of the prediction.
    #[inline(always)]
    fn last<C: Coder>(fix: &mut [f32; 24], c: &mut C, t: &Tables, dot: f32, bit: bool) -> (bool, f32) {
        let chance = t.squash(dot);
        let g = dot / 0.7 + 11.5;
        let gi = (g as usize).min(22);
        let gf = g - gi as f32;
        let end = t.squash((dot + fix[gi] * (1.0 - gf) + fix[gi + 1] * gf) * 0.5);
        let bit = c.bit(bit, ((end * 65536.0) as u32).clamp(16, 65536 - 16));
        let e = (bit as u32 as f32 - end) * 0.02;
        fix[gi] += e * (1.0 - gf);
        fix[gi + 1] += e * gf;
        (bit, bit as u32 as f32 - chance)
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    unsafe fn quick<C: Coder>(&mut self, c: &mut C, t: &Tables, set: usize, set2: usize, p: &Lines<G>, node: usize, bit: bool) -> bool {
        use std::arch::x86_64::*;
        let node = node & 15;
        unsafe {
            let w1 = self.w1.as_mut_ptr().add(set * 16 + node).cast::<f32>();
            let w2 = self.w2.as_mut_ptr().add(set2 * 16 + node).cast::<f32>();
            let s = self.slots.as_mut_ptr().cast::<u32>();
            let (z, one) = (_mm256_setzero_ps(), _mm256_set1_ps(1.0));
            let (mut qs, mut ns, mut xs, mut ys) = ([z; G], [_mm256_setzero_si256(); G], [z; G], [z; G]);
            let mut sum = z;
            for g in 0..G {
                let at = &p[g];
                let v = {
                    // Eight plain reads: the instruction that gathers them is slower, above all on Intel since 2023.
                    let f = |k: usize| *s.add(*at.get_unchecked(k) as usize * 16 + node) as i32;
                    _mm256_setr_epi32(f(0), f(1), f(2), f(3), f(4), f(5), f(6), f(7))
                };
                let q = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<10>(v)), _mm256_set1_ps(1.0 / 4194304.0)); // chance
                let q = _mm256_min_ps(_mm256_max_ps(q, _mm256_set1_ps(0.0002)), _mm256_set1_ps(0.9998));
                let n = _mm256_and_si256(v, _mm256_set1_epi32(1023));
                let r = _mm256_sub_ps(one, q);
                let x = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_sub_epi32(_mm256_castps_si256(q), _mm256_castps_si256(r))), _mm256_set1_ps(STRETCH));
                let y = _mm256_div_ps(x, _mm256_add_ps(_mm256_cvtepi32_ps(n), _mm256_set1_ps(1.5)));
                sum = _mm256_add_ps(sum, _mm256_add_ps(_mm256_mul_ps(x, _mm256_add_ps(_mm256_load_ps(w1.add(16 * g)), _mm256_load_ps(w2.add(16 * g)))), _mm256_mul_ps(y, _mm256_add_ps(_mm256_load_ps(w1.add(16 * g + 8)), _mm256_load_ps(w2.add(16 * g + 8))))));
                (qs[g], ns[g], xs[g], ys[g]) = (q, n, x, y);
            }
            let d = _mm_add_ps(_mm256_castps256_ps128(sum), _mm256_extractf128_ps::<1>(sum));
            let d = _mm_add_ps(d, _mm_movehl_ps(d, d));
            let dot = _mm_cvtss_f32(_mm_add_ss(d, _mm_shuffle_ps::<1>(d, d))).clamp(-7.9, 7.9);
            let (bit, e) = Self::last(self.fix.get_unchecked_mut(set * 16 + node), c, t, dot, bit);
            let er = _mm256_set1_ps(e * self.rate);
            let goal = _mm256_set1_ps(if bit { 1.0 } else { 0.0 });
            for g in 0..G {
                let (ux, uy) = (_mm256_mul_ps(er, xs[g]), _mm256_mul_ps(er, ys[g]));
                for (w, u) in [(w1.add(16 * g), ux), (w1.add(16 * g + 8), uy), (w2.add(16 * g), ux), (w2.add(16 * g + 8), uy)] { _mm256_store_ps(w, _mm256_add_ps(_mm256_load_ps(w), u)) }
                let (q, n) = (qs[g], ns[g]);
                let q = _mm256_add_ps(q, _mm256_div_ps(_mm256_sub_ps(goal, q), _mm256_add_ps(_mm256_cvtepi32_ps(n), _mm256_set1_ps(1.6))));
                let n = _mm256_min_epi32(_mm256_add_epi32(n, _mm256_set1_epi32(1)), _mm256_set1_epi32(self.limit as i32));
                let mut o = [0u32; 8];
                _mm256_storeu_si256(o.as_mut_ptr().cast(), _mm256_or_si256(_mm256_slli_epi32::<10>(_mm256_cvttps_epi32(_mm256_mul_ps(q, _mm256_set1_ps(4194304.0)))), n));
                for k in 0..8 { *s.add(p[g][k] as usize * 16 + node) = o[k] }
            }
            bit
        }
    }
    #[inline(always)]
    pub fn number<C: Coder, const AVX: bool>(&mut self, c: &mut C, t: &Tables, set: usize, set2: usize, p: &Lines<G>, v: u32) -> u32 {
        let class = if v < 8 { v } else { 39 - (v - 7).leading_zeros() };
        let mut n = 0;
        while n < 24 && if n < 15 { self.bit::<C, AVX>(c, t, set, set2, p, n as usize, class > n) } else { c.bit(class > n, 32768) } { n += 1 }
        if n < 8 { return n }
        let e = n - 8;
        let rest = v.wrapping_sub(7 + (1 << e));
        7 + (1 << e) + c.uniform(rest & ((1 << e) - 1), 1 << e)
    }
}

#[test]
fn both_ways_are_the_same() {
    let t = Tables::new();
    let run = |quick: bool| {
        let (mut c, mut n, mut r) = (Encoder::new(), Net::<2>::new(3, 5, 8, 0.004, 300), 1u32);
        for k in 0..300_000usize {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            let h: [[u32; 8]; 2] = std::array::from_fn(|g| std::array::from_fn(|j| (r >> 20) % (j as u32 * 7 + 2) + g as u32 * 99));
            let p = n.place(h);
            let bit = (r >> 20) % 7 < 3 || k % 5 == 0;
            if quick { n.bit::<_, true>(&mut c, &t, k % 3, k % 5, &p, k & 15, bit) } else { n.plain(&mut c, &t, k % 3, k % 5, &p, k & 15, bit) };
        }
        c.finish()
    };
    if crate::mix::quick() || cfg!(target_arch = "aarch64") { assert!(run(true) == run(false)) }
}
