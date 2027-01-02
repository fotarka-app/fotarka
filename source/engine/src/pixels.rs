//! Pixel model: local least squares over neighbours of all colours, then adaptive coding of the error.
use crate::coder::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;
use crate::watch::{influence, Strip, NEAR, PLACES};

const M: usize = 6; // margin left and right
const TOP: usize = 4;
const N: usize = 24;

/// Least squares with exponential forgetting.
pub(crate) struct Ols {
    a: [[f32; N]; N],
    b: [f32; N],
    pub(crate) w: [f32; N],
    decay: f32,
    every: u32,
    n: u32,
}

impl Ols {
    pub(crate) fn new(decay: f32, every: u32) -> Self {
        Ols { a: [[0.0; N]; N], b: [0.0; N], w: [0.0; N], decay, every, n: 0 }
    }
    #[inline(always)]
    pub(crate) fn predict(&self, x: &[f32; N]) -> f32 {
        let mut p = [0f32; 8];
        for k in 0..8 {
            p[k] = x[k] * self.w[k] + x[k + 8] * self.w[k + 8] + x[k + 16] * self.w[k + 16];
        }
        (p[0] + p[4]) + (p[1] + p[5]) + ((p[2] + p[6]) + (p[3] + p[7]))
    }
    #[inline(always)]
    pub(crate) fn update<const AVX: bool>(&mut self, x: &[f32; N], y: f32, weight: f32) {
        let mut v = [0f32; N];
        for i in 0..N {
            v[i] = x[i] * weight;
        }
        #[cfg(target_arch = "x86_64")]
        if AVX {
            // SAFETY: only called when the processor has AVX2; all places are inside the arrays.
            unsafe { self.learn_avx(x, &v, y * weight) };
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: every ARM processor with 64 bits has these instructions; all places are inside the arrays.
        unsafe { self.learn_arm(x, &v, y * weight) };
        if !AVX && cfg!(not(target_arch = "aarch64")) {
            // Only half of the symmetric matrix is needed: a[j][i] with i >= j, in blocks of 8.
            for j in 0..N {
                for i in j & !7..N {
                    self.a[j][i] = self.a[j][i] * self.decay + v[i] * x[j];
                }
            }
            let v = y * weight;
            for j in 0..N {
                self.b[j] = self.b[j] * self.decay + v * x[j];
            }
        }
        self.n += 1;
        if self.n % self.every == 0 {
            self.solve::<AVX>();
        }
    }
    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    unsafe fn learn_avx(&mut self, x: &[f32; N], v: &[f32; N], yw: f32) {
        let d = _mm256_set1_ps(self.decay);
        let (v0, v1, v2) = (_mm256_loadu_ps(v.as_ptr()), _mm256_loadu_ps(v.as_ptr().add(8)), _mm256_loadu_ps(v.as_ptr().add(16)));
        let step = |p: *mut f32, v: __m256, c: __m256| _mm256_storeu_ps(p, _mm256_add_ps(_mm256_mul_ps(_mm256_loadu_ps(p), d), _mm256_mul_ps(v, c)));
        for j in 0..N {
            let (p, c) = (self.a[j].as_mut_ptr(), _mm256_set1_ps(x[j]));
            if j < 8 { step(p, v0, c) }
            if j < 16 { step(p.add(8), v1, c) }
            step(p.add(16), v2, c);
        }
        let c = _mm256_set1_ps(yw);
        for b in 0..3 {
            step(self.b.as_mut_ptr().add(b * 8), _mm256_loadu_ps(x.as_ptr().add(b * 8)), c);
        }
    }
    /// Column j of the triangle, minus what the columns before it explain.
    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    unsafe fn column_avx(&self, l: &[[f32; N]; N], j: usize) -> [f32; N] {
        let mut c = [0f32; N];
        let a = self.a[j].as_ptr();
        let (mut c0, mut c1, mut c2) = (_mm256_loadu_ps(a), _mm256_loadu_ps(a.add(8)), _mm256_loadu_ps(a.add(16)));
        let less = |c: __m256, l: *const f32, f: __m256| _mm256_sub_ps(c, _mm256_mul_ps(_mm256_loadu_ps(l), f));
        for k in 0..j {
            let (p, f) = (l[k].as_ptr(), _mm256_set1_ps(l[k][j]));
            if j < 8 { c0 = less(c0, p, f) }
            if j < 16 { c1 = less(c1, p.add(8), f) }
            c2 = less(c2, p.add(16), f);
        }
        _mm256_storeu_ps(c.as_mut_ptr(), c0);
        _mm256_storeu_ps(c.as_mut_ptr().add(8), c1);
        _mm256_storeu_ps(c.as_mut_ptr().add(16), c2);
        c
    }
    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    unsafe fn learn_arm(&mut self, x: &[f32; N], v: &[f32; N], yw: f32) {
        use std::arch::aarch64::*;
        unsafe {
            let d = self.decay;
            let v: [float32x4_t; N / 4] = std::array::from_fn(|b| vld1q_f32(v.as_ptr().add(b * 4)));
            for j in 0..N {
                let (p, c) = (self.a[j].as_mut_ptr(), x[j]);
                for b in j / 4..N / 4 {
                    let p = p.add(b * 4);
                    vst1q_f32(p, vaddq_f32(vmulq_n_f32(vld1q_f32(p), d), vmulq_n_f32(v[b], c)));
                }
            }
            for b in 0..N / 4 {
                let p = self.b.as_mut_ptr().add(b * 4);
                vst1q_f32(p, vaddq_f32(vmulq_n_f32(vld1q_f32(p), d), vmulq_n_f32(vld1q_f32(x.as_ptr().add(b * 4)), yw)));
            }
        }
    }
    /// As `column_avx`, for a column in the block B of four.
    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    unsafe fn column_arm<const B: usize>(&self, l: &[[f32; N]; N], j: usize) -> [f32; N] {
        use std::arch::aarch64::*;
        unsafe {
            let mut c: [float32x4_t; N / 4] = std::array::from_fn(|b| vld1q_f32(self.a[j].as_ptr().add(b * 4)));
            for k in 0..j {
                let (p, f) = (l[k].as_ptr(), l[k][j]);
                for b in B..N / 4 { c[b] = vsubq_f32(c[b], vmulq_n_f32(vld1q_f32(p.add(b * 4)), f)) }
            }
            let mut o = [0f32; N];
            for b in 0..N / 4 { vst1q_f32(o.as_mut_ptr().add(b * 4), c[b]) }
            o
        }
    }
    /// The best weights (Cholesky). Every number is calculated in the same order as in the first version of the format,
    /// so that the results are the same to the last bit; the order of the loops only suits the processor better.
    #[inline(always)]
    fn solve<const AVX: bool>(&mut self) {
        let mut l = [[0f32; N]; N]; // l[k][i]: column k, row i
        let mut inv = [0f32; N];
        let mut trace = 0f32;
        for i in 0..N {
            trace += self.a[i][i];
        }
        let ridge = trace * 0.0002 + 0.001;
        for j in 0..N {
            let mut c = self.a[j];
            #[cfg(target_arch = "x86_64")]
            if AVX { c = unsafe { self.column_avx(&l, j) } }
            #[cfg(target_arch = "aarch64")]
            // SAFETY: as in `update`.
            unsafe {
                c = match j / 4 {
                    0 => self.column_arm::<0>(&l, j), 1 => self.column_arm::<1>(&l, j), 2 => self.column_arm::<2>(&l, j),
                    3 => self.column_arm::<3>(&l, j), 4 => self.column_arm::<4>(&l, j), _ => self.column_arm::<5>(&l, j),
                }
            }
            if !AVX && cfg!(not(target_arch = "aarch64")) {
                for k in 0..j {
                    for i in j..N {
                        c[i] -= l[k][i] * l[k][j];
                    }
                }
            }
            let s = c[j] + ridge;
            if !(s > 1e-9) {
                return;
            }
            inv[j] = 1.0 / s.sqrt();
            for i in 0..N {
                c[i] *= inv[j];
            }
            c[j] = s * inv[j];
            l[j] = c;
        }
        let mut z = self.b;
        for k in 0..N {
            z[k] *= inv[k];
            let f = z[k];
            for i in k + 1..N {
                z[i] -= l[k][i] * f;
            }
        }
        for i in (0..N).rev() {
            let mut s = z[i];
            for k in i + 1..N {
                s -= l[i][k] * z[k];
            }
            z[i] = s * inv[i];
        }
        self.w = z;
    }
}

/// log2 in steps of 1/8, from the bits of the number.
#[inline(always)]
pub(crate) fn log8(x: f32) -> i32 {
    ((x.max(0.06).to_bits() >> 20) as i32) - (127 << 3)
}

// Thresholds of 32 classes of the scaled error (mean absolute error = 1), about equally likely near the middle.
const LEAVES: usize = 32;
pub(crate) fn thresholds() -> [f32; LEAVES + 1] {
    let mut t = [0f32; LEAVES + 1];
    // normal distribution, integrated with plain arithmetic
    let (mut z, mut p, step) = (0f64, 0.5f64, 1.0 / 4096.0);
    let mut density = 0.3989422804014327f64;
    for i in 1..LEAVES / 2 {
        let goal = 0.5 + i as f64 / LEAVES as f64;
        while p < goal {
            p += density * step;
            density *= 1.0 - (z + step / 2.0) * step;
            z += step;
        }
        t[LEAVES / 2 + i] = (z * 1.2533) as f32;
        t[LEAVES / 2 - i] = -(z * 1.2533) as f32;
    }
    t
}

/// Codes a strip of `rows` rows in place; `max` is the largest possible value.
#[inline(always)]
fn strip<C: Coder, const WATCH: bool, const AVX: bool>(c: &mut C, t: &Tables, px: &mut [u16], width: usize, max: i32, mut watch: Option<&mut Strip>) {
    let rows = px.len() / width;
    let stride = width + 2 * M;
    let start = (max as f32 * 0.03).min(512.0);
    let mut v = vec![start; stride * (rows + TOP)];
    let mut err = vec![start / 16.0; stride * (rows + TOP)]; // absolute errors
    let th = thresholds();
    let mut slow: Vec<Ols> = (0..4).map(|_| Ols::new(0.9999, 32)).collect();
    let mut fast: Vec<Ols> = (0..4).map(|_| Ols::new(0.995, 16)).collect();
    let mut e_slow = vec![1f32; stride * 4 * 2];
    let mut e_fast = e_slow.clone();
    let mut noise = vec![[start / 16.0, 1.0f32]; 4 * 256];
    let mut scale = vec![[0f32; 2]; 2 * 128 * 128];
    let mut pa = vec![NEW; 4 * 128 * LEAVES];
    let mut pb = vec![NEW; 32 * 8 * LEAVES];
    let mut pc = vec![NEW; 17 * 17 * LEAVES];
    let mut pd = vec![NEW; 4 * 64 * LEAVES];
    let mut weights = vec![[0.3f32; 4]; LEAVES];
    let mut tail = vec![NEW; 2 * 40];
    let shift = (32 - (max as u32).leading_zeros()).saturating_sub(8);
    for y in 0..rows {
        let r0 = (y + TOP) * stride;
        for k in 0..M {
            v[r0 + k] = v[r0 - 2 * stride + M + (k & 1)];
            err[r0 + k] = err[r0 - 2 * stride + M + (k & 1)];
        }
        let (er, eu) = ((y & 7) * stride, ((y + 6) & 7) * stride); // this row and two rows up
        for x in 0..width {
            let i = r0 + M + x;
            let g = (y & 1) * 2 + (x & 1);
            let at = |dy: usize, dx: isize| v[(i - dy * stride).wrapping_add_signed(dx)];
            let (w2, w4, n2, n2w, n2e, n4) = (at(0, -2), at(0, -4), at(2, 0), at(2, -2), at(2, 2), at(4, 0));
            let base = (w2 + n2) * 0.5;
            let (b1, b2, b3, b4) = (at(0, -1), at(0, -3), at(2, -1), at(2, 1));
            let bm = (b1 + b2 + b3 + b4) * 0.25;
            let (c1, c2, c3, c4) = (at(1, 0), at(1, -2), at(1, 2), at(3, 0));
            let cm = (c1 + c2 + c3 + c4) * 0.25;
            let (d1, d2, d3, d4) = (at(1, -1), at(1, 1), at(3, -1), at(3, 1));
            let dm = (d1 + d2 + d3 + d4) * 0.25;
            let f = [w2 - base, w4 - base, n2w - base, n2e - base, n4 - base, at(2, 4) - base, at(2, -4) - base, b1 - bm,
                     b3 - bm, b4 - bm, c1 - cm, c3 - cm, c4 - cm, d1 - dm, d2 - dm, d3 - dm, at(4, -2) - base, at(4, 2) - base,
                     at(0, -6) - base, at(1, -4) - cm, at(1, 4) - cm, at(1, -3) - dm, at(1, 3) - dm, b2 - bm];
            let (ps, pf) = (base + slow[g].predict(&f), base + fast[g].predict(&f));
            let j = M + x;
            let near = |e: &[f32]| e[er + j - 2] + e[eu + j] + 0.7 * (e[eu + j - 2] + e[eu + j + 2]) + 0.5 * e[er + j - 4];
            let (qs, qf) = (near(&e_slow), near(&e_fast));
            let (ws, wf) = (qf * qf + 0.01, qs * qs + 0.01);
            let mu = ((ps * ws + pf * wf) / (ws + wf)).max(0.0).min(max as f32);

            // How large is the error likely to be here?
            let ae = |dy: usize, dx: isize| err[(i - dy * stride).wrapping_add_signed(dx)];
            let same = (ae(0, -2) + ae(2, 0)) * 2.0 + ae(2, -2) + ae(2, 2) + ae(0, -4) + ae(4, 0);
            let other = ae(0, -1) + ae(1, 0) + ae(1, -1) + ae(1, 1);
            let local = same * 0.0875 + other * 0.075;
            let level = g * 256 + ((mu as usize) >> shift).min(255);
            let expected = noise[level][0];
            let (la, lb) = ((log8(local) + 34).clamp(0, 127) as usize, (log8(expected) + 34).clamp(0, 127) as usize);
            let cell = (g == 1 || g == 2) as usize * 16384 + la * 128 + lb;
            let [sum, n] = scale[cell];
            let s = ((sum + 4.0 * (0.5 * local + 0.5 * expected)) / (n + 4.0)).max(0.15);

            // Which of the 32 classes does the value fall in?
            let sq = (log8(s) + 24).clamp(0, 127) as usize;
            let diff = (((ps - pf) / s * 6.0) as i32).clamp(-8, 8) + 8;
            let lean = (((n2e - mu) / s * 2.0) as i32).clamp(-8, 8) + 8;
            let conf = ((log8(local / expected.max(0.1)) + 16) / 2).clamp(0, 15) as usize;
            let ca = (g * 128 + sq) * LEAVES;
            let cb = ((lean as usize) * 8 + (((qs + qf) / s) as usize).min(7)) * LEAVES;
            let cc = (diff as usize * 17 + (((b1 - bm) / s * 2.0) as i32 + 8).clamp(0, 16) as usize) * LEAVES;
            let cd = (g * 64 + conf * 4 + (((mu - mu.floor()) * 4.0) as usize).min(3)) * LEAVES;
            let value = px[y * width + x] as i32;
            let before = if WATCH { c.bits() } else { 0.0 };
            let (mut lo, mut hi) = (0i32, max + 1); // the value is in lo..hi
            let mut node = 1usize;
            let (mut a, mut b) = (0usize, LEAVES);
            while b - a > 1 {
                let m = (a + b) / 2;
                let cut = (mu + th[m] * s + 0.5).floor() as i32;
                let right = if cut <= lo {
                    true
                } else if cut >= hi {
                    false
                } else {
                    let r = mixed(c, t, value >= cut, [&mut pa[ca + node], &mut pb[cb + node], &mut pc[cc + node], &mut pd[cd + node]],
                                  &mut weights[node], 0.0015, 1000);
                    if r { lo = cut } else { hi = cut }
                    r
                };
                node = node * 2 + right as usize;
                if right { a = m } else { b = m }
            }
            let value = if hi - lo == 1 {
                lo
            } else if a == 0 || b == LEAVES {
                // Outermost classes: distance from the edge, with adaptive exponent.
                let up = b == LEAVES;
                let unit = ((s * 0.25) as i32).max(1);
                let far = if up { value - lo } else { hi - 1 - value };
                let room = hi - 1 - lo;
                let mut e = 0;
                let mut from = 0i32;
                while from + (unit << e.min(16)) <= room {
                    let size = unit << e.min(16);
                    let slot = &mut tail[up as usize * 40 + (e as usize).min(39)];
                    let p = (slot.p as u32).clamp(200, 65336);
                    let more = c.bit(far >= from + size, p);
                    slot.update(more, 250);
                    if !more {
                        break;
                    }
                    from += size;
                    e += (e > 0 || from >= 4 * unit) as i32;
                }
                let size = (unit << e.min(16)).min(room - from + 1);
                let d = from + c.uniform((far - from) as u32, size as u32) as i32;
                if up { lo + d } else { hi - 1 - d }
            } else {
                lo + c.uniform((value - lo) as u32, (hi - lo) as u32) as i32
            };

            // Learn from the true value.
            px[y * width + x] = value as u16;
            let val = value as f32;
            if WATCH {
                if let Some(w) = watch.as_deref_mut() {
                    let bits = c.bits() - before;
                    w.pixel(x, y, mu, val);
                    w.cost(x, y, bits);
                    if w.wants(x, y) {
                        let mut mix = [0f32; N];
                        for k in 0..N { mix[k] = (slow[g].w[k] * ws + fast[g].w[k] * wf) / (ws + wf) }
                        let mut near = [0f32; NEAR];
                        for k in 0..NEAR { near[k] = at(PLACES[k].0 as usize, PLACES[k].1 as isize) }
                        w.look(x, y, mu, s, val, bits, &PLACES, &influence(&mix), &near);
                    }
                }
            }
            v[i] = val;
            let e = (val - mu).abs();
            err[i] = e;
            e_slow[er + j] = (val - ps).abs();
            e_fast[er + j] = (val - pf).abs();
            let q = &mut noise[level];
            q[1] = (q[1] + 1.0).min(400.0);
            q[0] += (e - q[0]) / q[1];
            let q = &mut scale[cell];
            if q[1] > 2000.0 {
                q[0] *= 0.5;
                q[1] *= 0.5;
            }
            q[0] += e;
            q[1] += 1.0;
            let weight = 1.0 / (s * s + 0.5);
            slow[g].update::<AVX>(&f, val - base, weight);
            fast[g].update::<AVX>(&f, val - base, weight);
        }
        for k in 0..M {
            v[r0 + M + width + k] = v[r0 + M + width - 2 + (k & 1)];
            err[r0 + M + width + k] = err[r0 + M + width - 2 + (k & 1)];
            e_slow[er + M + width + k] = e_slow[er + M + width - 2 + (k & 1)];
            e_fast[er + M + width + k] = e_fast[er + M + width - 2 + (k & 1)];
        }
        if WATCH { if let Some(w) = watch.as_deref_mut() { w.row_done(y) } }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn strip_avx2<C: Coder, const WATCH: bool>(c: &mut C, t: &Tables, px: &mut [u16], width: usize, max: i32, watch: Option<&mut Strip>) {
    strip::<C, WATCH, true>(c, t, px, width, max, watch)
}

/// The results are the same with and without AVX2: no fused or reordered arithmetic is used.
pub fn code<C: Coder>(c: &mut C, t: &Tables, px: &mut [u16], width: usize, max: i32, watch: Option<&mut Strip>) {
    let on = watch.is_some();
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && std::env::var_os("FOTARKA_NO_AVX2").is_none() {
        return unsafe { if on { strip_avx2::<C, true>(c, t, px, width, max, watch) } else { strip_avx2::<C, false>(c, t, px, width, max, watch) } };
    }
    if on { strip::<C, true, false>(c, t, px, width, max, watch) } else { strip::<C, false, false>(c, t, px, width, max, watch) }
}
