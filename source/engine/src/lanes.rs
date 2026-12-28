//! Eight numbers at once. The AVX2 version and the plain one give the same results to the last bit.
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

/// # Safety
/// `load` and `store` need 8 valid numbers; the AVX2 version needs a processor with AVX2 and FMA.
pub trait Lanes: Copy {
    unsafe fn load(p: *const f32) -> Self;
    unsafe fn store(self, p: *mut f32);
    unsafe fn all(x: f32) -> Self;
    unsafe fn plus(self, o: Self) -> Self;
    unsafe fn minus(self, o: Self) -> Self;
    unsafe fn times(self, o: Self) -> Self;
    /// self * a + b, rounded once
    unsafe fn times_plus(self, a: Self, b: Self) -> Self;
    /// b - self * a, rounded once
    unsafe fn times_from(self, a: Self, b: Self) -> Self;
    unsafe fn within_0_1(self) -> Self;
    /// Zeros instead of the first k numbers.
    unsafe fn without(self, k: usize) -> Self;
    unsafe fn sum(self) -> f32;
    unsafe fn count_up_to(self, x: Self) -> u32;
}

#[derive(Clone, Copy)]
pub struct Plain([f32; 8]);

impl Plain {
    #[inline(always)]
    fn each(f: impl Fn(usize) -> f32) -> Self {
        Plain(std::array::from_fn(f))
    }
}

impl Lanes for Plain {
    #[inline(always)]
    unsafe fn load(p: *const f32) -> Self { Plain(p.cast::<[f32; 8]>().read_unaligned()) }
    #[inline(always)]
    unsafe fn store(self, p: *mut f32) { p.cast::<[f32; 8]>().write_unaligned(self.0) }
    #[inline(always)]
    unsafe fn all(x: f32) -> Self { Plain([x; 8]) }
    #[inline(always)]
    unsafe fn plus(self, o: Self) -> Self { Self::each(|k| self.0[k] + o.0[k]) }
    #[inline(always)]
    unsafe fn minus(self, o: Self) -> Self { Self::each(|k| self.0[k] - o.0[k]) }
    #[inline(always)]
    unsafe fn times(self, o: Self) -> Self { Self::each(|k| self.0[k] * o.0[k]) }
    #[inline(always)]
    unsafe fn times_plus(self, a: Self, b: Self) -> Self { Self::each(|k| self.0[k].mul_add(a.0[k], b.0[k])) }
    #[inline(always)]
    unsafe fn times_from(self, a: Self, b: Self) -> Self { Self::each(|k| (-self.0[k]).mul_add(a.0[k], b.0[k])) }
    #[inline(always)]
    unsafe fn within_0_1(self) -> Self { Self::each(|k| if self.0[k] > 0.0 { if self.0[k] < 1.0 { self.0[k] } else { 1.0 } } else { 0.0 }) }
    #[inline(always)]
    unsafe fn without(self, n: usize) -> Self { Self::each(|k| if k < n { 0.0 } else { self.0[k] }) }
    #[inline(always)]
    unsafe fn sum(self) -> f32 {
        let p = self.0;
        ((p[0] + p[4]) + (p[2] + p[6])) + ((p[1] + p[5]) + (p[3] + p[7]))
    }
    #[inline(always)]
    unsafe fn count_up_to(self, x: Self) -> u32 { (0..8).map(|k| (self.0[k] <= x.0[k]) as u32).sum() }
}

#[cfg(target_arch = "x86_64")]
#[derive(Clone, Copy)]
pub struct Avx(__m256);

#[cfg(target_arch = "x86_64")]
impl Lanes for Avx {
    #[inline(always)]
    unsafe fn load(p: *const f32) -> Self { Avx(_mm256_loadu_ps(p)) }
    #[inline(always)]
    unsafe fn store(self, p: *mut f32) { _mm256_storeu_ps(p, self.0) }
    #[inline(always)]
    unsafe fn all(x: f32) -> Self { Avx(_mm256_set1_ps(x)) }
    #[inline(always)]
    unsafe fn plus(self, o: Self) -> Self { Avx(_mm256_add_ps(self.0, o.0)) }
    #[inline(always)]
    unsafe fn minus(self, o: Self) -> Self { Avx(_mm256_sub_ps(self.0, o.0)) }
    #[inline(always)]
    unsafe fn times(self, o: Self) -> Self { Avx(_mm256_mul_ps(self.0, o.0)) }
    #[inline(always)]
    unsafe fn times_plus(self, a: Self, b: Self) -> Self { Avx(_mm256_fmadd_ps(self.0, a.0, b.0)) }
    #[inline(always)]
    unsafe fn times_from(self, a: Self, b: Self) -> Self { Avx(_mm256_fnmadd_ps(self.0, a.0, b.0)) }
    #[inline(always)]
    unsafe fn within_0_1(self) -> Self { Avx(_mm256_min_ps(_mm256_max_ps(self.0, _mm256_setzero_ps()), _mm256_set1_ps(1.0))) }
    #[inline(always)]
    unsafe fn without(self, n: usize) -> Self {
        let keep = _mm256_cmpgt_epi32(_mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7), _mm256_set1_epi32(n as i32 - 1));
        Avx(_mm256_and_ps(self.0, _mm256_castsi256_ps(keep)))
    }
    #[inline(always)]
    unsafe fn sum(self) -> f32 {
        let q = _mm_add_ps(_mm256_castps256_ps128(self.0), _mm256_extractf128_ps(self.0, 1));
        let q = _mm_add_ps(q, _mm_movehl_ps(q, q));
        _mm_cvtss_f32(_mm_add_ss(q, _mm_shuffle_ps(q, q, 1)))
    }
    #[inline(always)]
    unsafe fn count_up_to(self, x: Self) -> u32 { (_mm256_movemask_ps(_mm256_cmp_ps::<_CMP_LE_OQ>(self.0, x.0)) as u32).count_ones() }
}
