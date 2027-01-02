//! Predicts single yes/no decisions from several contexts at once. Used for video (hap.rs, prores.rs, red.rs) and pictures (raster.rs).
use crate::coder::*;

const BITS: u32 = 20;

/// Every context leads to 16 neighbouring chances, so that one look at the memory is enough for a whole number.
pub struct Mix<const N: usize> { slots: Vec<Prob>, weights: Vec<[f32; N]>, bits: u32 }

/// Where the chances of these contexts are.
pub type Place<const N: usize> = [u32; N];

#[inline(always)]
pub fn hash<const K: usize>(v: [i32; K]) -> u32 {
    let mut h = K as u32;
    for x in v { h = (h ^ x as u32).wrapping_mul(0x9E3779B1); h ^= h >> 15 }
    h
}

impl<const N: usize> Mix<N> {
    pub fn new(sets: usize) -> Self { Self::sized(sets, BITS) }
    /// With room for 1 << `bits` chances per context.
    pub fn sized(sets: usize, bits: u32) -> Self { Mix { slots: vec![NEW; N << bits], weights: vec![[if N > 5 { 0.25 } else { 0.3 }; N]; sets * 16], bits } }
    #[inline(always)]
    pub fn place(&self, hashes: [u32; N]) -> Place<N> {
        let mut p = [0; N];
        for k in 0..N { p[k] = (k as u32) << self.bits | hashes[k].wrapping_mul(0x85EBCA6B) >> (36 - self.bits) << 4 }
        #[cfg(target_arch = "x86_64")]
        // SAFETY: only a hint for the processor.
        for k in p { unsafe { std::arch::x86_64::_mm_prefetch::<3>(self.slots.as_ptr().add(k as usize).cast()) } }
        #[cfg(target_arch = "aarch64")]
        for k in p { soon(self.slots.as_ptr().wrapping_add(k as usize)) }
        p
    }
    /// `node` is below 16, and `set` below the number given to `new`.
    #[inline(always)]
    pub fn bit<C: Coder>(&mut self, c: &mut C, t: &Tables, set: usize, p: &Place<N>, node: usize, bit: bool) -> bool {
        debug_assert!(node < 16);
        let s = self.slots.as_mut_ptr();
        // SAFETY: `place` keeps every context in its own part of the table, and node is below 16.
        let slots: [&mut Prob; N] = std::array::from_fn(|k| unsafe { &mut *s.add((p[k] as usize & !15) + (node & 15)) });
        mixed(c, t, bit, slots, &mut self.weights[set * 16 + (node & 15)], 0.002, 255)
    }
    /// A number from 0 up: how large it is step by step, then its lower bits.
    #[inline(always)]
    pub fn number<C: Coder>(&mut self, c: &mut C, t: &Tables, set: usize, p: &Place<N>, v: u32) -> u32 {
        let class = if v < 6 { v } else { 37 - (v - 5).leading_zeros() };
        let mut n = 0;
        while n < 21 && if n < 15 { self.bit(c, t, set, p, n as usize, class > n) } else { c.bit(class > n, 32768) } { n += 1 }
        if n < 6 { return n }
        let e = n - 6;
        let rest = v.wrapping_sub(5 + (1 << e));
        let mut r = 0;
        for k in (0..e).rev() { r = r << 1 | c.uniform(rest >> k & 1, 2) }
        5 + (1 << e) + r
    }
}

/// The same idea with eight contexts, made for processors that do eight steps at once. Others get the same results, slower.
pub struct Mix8 { slots: Vec<Line>, weights: Vec<[f32; 8]>, bits: u32, rate: f32, limit: u32 }

/// 16 chances: 16 bits of probability, and how often it was used in the upper half.
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Line([u32; 16]);

pub type Lines = [u32; 8];

const STRETCH: f32 = std::f32::consts::LN_2 / (1 << 23) as f32;

#[cfg(target_arch = "x86_64")]
pub fn quick() -> bool { is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi1") && is_x86_feature_detected!("bmi2") && is_x86_feature_detected!("lzcnt") && std::env::var_os("FOTARKA_NO_AVX2").is_none() }
#[cfg(not(target_arch = "x86_64"))]
pub fn quick() -> bool { false }

/// A hint for the processor: this is needed soon.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(crate) fn soon<T>(p: *const T) {
    // SAFETY: it reads nothing, and any address is allowed.
    unsafe { std::arch::asm!("prfm pldl1keep, [{}]", in(reg) p, options(nostack, preserves_flags, readonly)) }
}
/// Four numbers from different places, and back. One by one: that is quicker than a detour through the memory.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(crate) unsafe fn gather(at: &[*mut u32; 8], k: usize) -> std::arch::aarch64::uint32x4_t {
    use std::arch::aarch64::*;
    unsafe { vld1q_lane_u32::<3>(at[k + 3], vld1q_lane_u32::<2>(at[k + 2], vld1q_lane_u32::<1>(at[k + 1], vld1q_dup_u32(at[k])))) }
}
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(crate) unsafe fn scatter(at: &[*mut u32; 8], k: usize, v: std::arch::aarch64::uint32x4_t) {
    use std::arch::aarch64::*;
    unsafe { vst1q_lane_u32::<0>(at[k], v); vst1q_lane_u32::<1>(at[k + 1], v); vst1q_lane_u32::<2>(at[k + 2], v); vst1q_lane_u32::<3>(at[k + 3], v) }
}
/// The sum of eight numbers, in the same order as everywhere.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(crate) unsafe fn total(a: std::arch::aarch64::float32x4_t, b: std::arch::aarch64::float32x4_t) -> f32 {
    use std::arch::aarch64::*;
    unsafe { let d = vaddq_f32(a, b); vpadds_f32(vadd_f32(vget_low_f32(d), vget_high_f32(d))) }
}

impl Mix8 {
    /// With 16 << `bits` chances for every context.
    pub fn new(sets: usize, bits: u32, rate: f32, limit: u32) -> Self { Mix8 { slots: vec![Line([32768; 16]); 8 << bits], weights: vec![[0.22; 8]; sets * 16], bits, rate, limit } }
    #[inline(always)]
    pub fn place(&self, hashes: [u32; 8]) -> Lines {
        let mut p = [0; 8];
        for k in 0..8 { p[k] = (k as u32) << self.bits | hashes[k].wrapping_mul(0x85EBCA6B) >> (32 - self.bits) }
        #[cfg(target_arch = "x86_64")]
        // SAFETY: only a hint for the processor.
        for k in p { unsafe { std::arch::x86_64::_mm_prefetch::<3>(self.slots.as_ptr().add(k as usize).cast()) } }
        #[cfg(target_arch = "aarch64")]
        for k in p { soon(self.slots.as_ptr().wrapping_add(k as usize)) }
        p
    }
    #[inline(always)]
    pub fn bit<C: Coder, const AVX: bool>(&mut self, c: &mut C, t: &Tables, set: usize, p: &Lines, node: usize, bit: bool) -> bool {
        let w = &mut self.weights[set * 16 + (node & 15)];
        #[cfg(target_arch = "x86_64")]
        if AVX {
            use std::arch::x86_64::*;
            // SAFETY: AVX is only true after a check of the processor, and `place` keeps to the size of the table.
            unsafe {
                let s = self.slots.as_mut_ptr().cast::<u32>();
                let at: [*mut u32; 8] = std::array::from_fn(|k| s.add(p[k] as usize * 16 + (node & 15)));
                let v = _mm256_setr_epi32(*at[0] as i32, *at[1] as i32, *at[2] as i32, *at[3] as i32, *at[4] as i32, *at[5] as i32, *at[6] as i32, *at[7] as i32);
                let q = _mm256_cvtepi32_ps(_mm256_and_si256(v, _mm256_set1_epi32(0xFFFF)));
                let r = _mm256_sub_ps(_mm256_set1_ps(65536.0), q);
                let x = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_sub_epi32(_mm256_castps_si256(q), _mm256_castps_si256(r))), _mm256_set1_ps(STRETCH));
                let weights = _mm256_loadu_ps(w.as_ptr());
                let d = _mm256_mul_ps(x, weights);
                let d = _mm_add_ps(_mm256_castps256_ps128(d), _mm256_extractf128_ps::<1>(d));
                let d = _mm_add_ps(d, _mm_movehl_ps(d, d));
                let chance = t.squash(_mm_cvtss_f32(_mm_add_ss(d, _mm_shuffle_ps::<1>(d, d))));
                let bit = c.bit(bit, ((chance * 65536.0) as u32).clamp(24, 65536 - 24));
                let e = (bit as u32 as f32 - chance) * self.rate;
                _mm256_storeu_ps(w.as_mut_ptr(), _mm256_add_ps(weights, _mm256_mul_ps(_mm256_set1_ps(e), x)));
                let n = _mm256_srli_epi32::<16>(v);
                let step = _mm256_div_ps(_mm256_sub_ps(_mm256_set1_ps(if bit { 65500.0 } else { 36.0 }), q), _mm256_add_ps(_mm256_cvtepi32_ps(n), _mm256_set1_ps(1.5)));
                let q = _mm256_cvttps_epi32(_mm256_add_ps(q, step));
                let n = _mm256_min_epi32(_mm256_add_epi32(n, _mm256_set1_epi32(1)), _mm256_set1_epi32(self.limit as i32));
                let mut o = [0u32; 8];
                _mm256_storeu_si256(o.as_mut_ptr().cast(), _mm256_or_si256(_mm256_slli_epi32::<16>(n), q));
                for k in 0..8 { *at[k] = o[k] }
                return bit;
            }
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: every ARM processor with 64 bits has these instructions, and `place` keeps to the size of the table.
        unsafe {
            use std::arch::aarch64::*;
            let s = self.slots.as_mut_ptr().cast::<u32>();
            let at: [*mut u32; 8] = std::array::from_fn(|k| s.add(p[k] as usize * 16 + (node & 15)));
            let w = w.as_mut_ptr();
            let (v, wide) = ([gather(&at, 0), gather(&at, 4)], [vld1q_f32(w), vld1q_f32(w.add(4))]);
            let q = v.map(|v| vcvtq_f32_u32(vandq_u32(v, vdupq_n_u32(0xFFFF))));
            let x = q.map(|q| vmulq_n_f32(vcvtq_f32_s32(vsubq_s32(vreinterpretq_s32_f32(q), vreinterpretq_s32_f32(vsubq_f32(vdupq_n_f32(65536.0), q)))), STRETCH));
            let chance = t.squash(total(vmulq_f32(x[0], wide[0]), vmulq_f32(x[1], wide[1])));
            let bit = c.bit(bit, ((chance * 65536.0) as u32).clamp(24, 65536 - 24));
            let e = (bit as u32 as f32 - chance) * self.rate;
            for h in 0..2 {
                vst1q_f32(w.add(h * 4), vaddq_f32(wide[h], vmulq_n_f32(x[h], e)));
                let n = vshrq_n_u32::<16>(v[h]);
                let step = vdivq_f32(vsubq_f32(vdupq_n_f32(if bit { 65500.0 } else { 36.0 }), q[h]), vaddq_f32(vcvtq_f32_u32(n), vdupq_n_f32(1.5)));
                let n = vminq_u32(vaddq_u32(n, vdupq_n_u32(1)), vdupq_n_u32(self.limit));
                scatter(&at, h * 4, vorrq_u32(vshlq_n_u32::<16>(n), vcvtq_u32_f32(vaddq_f32(q[h], step))));
            }
            return bit;
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
        let (mut q, mut x) = ([0f32; 8], [0f32; 8]);
        for k in 0..8 {
            q[k] = (self.slots[p[k] as usize].0[node & 15] & 0xFFFF) as f32;
            x[k] = (q[k].to_bits() as i32 - (65536.0 - q[k]).to_bits() as i32) as f32 * STRETCH;
        }
        let d: [f32; 8] = std::array::from_fn(|k| x[k] * w[k]);
        let chance = t.squash(((d[0] + d[4]) + (d[2] + d[6])) + ((d[1] + d[5]) + (d[3] + d[7])));
        let bit = c.bit(bit, ((chance * 65536.0) as u32).clamp(24, 65536 - 24));
        let e = (bit as u32 as f32 - chance) * self.rate;
        for k in 0..8 {
            w[k] += e * x[k];
            let s = &mut self.slots[p[k] as usize].0[node & 15];
            let n = *s >> 16;
            let v = q[k] + (if bit { 65500.0 } else { 36.0 } - q[k]) / (n as f32 + 1.5);
            *s = (n + 1).min(self.limit) << 16 | v as u32;
        }
        bit
        }
    }
    /// A number from 0 up: how large it is step by step, then its lower bits.
    #[inline(always)]
    pub fn number<C: Coder, const AVX: bool>(&mut self, c: &mut C, t: &Tables, set: usize, p: &Lines, v: u32) -> u32 {
        let class = if v < 8 { v } else { 39 - (v - 7).leading_zeros() };
        let mut n = 0;
        while n < 24 && if n < 15 { self.bit::<C, AVX>(c, t, set, p, n as usize, class > n) } else { c.bit(class > n, 32768) } { n += 1 }
        if n < 8 { return n }
        let e = n - 8;
        let rest = v.wrapping_sub(7 + (1 << e));
        7 + (1 << e) + c.uniform(rest & ((1 << e) - 1), 1 << e)
    }
}
