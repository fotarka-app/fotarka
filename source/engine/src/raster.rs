//! Pictures with one to four colours in every pixel, 8 or 16 bits each: photos, drawings, screenshots, frames of video.
//! There are two models. Photos are predicted like RAW photos, from the pixels around and the other colours; drawings by
//! what followed the last time when the pixels around were the same.
use crate::{watch, coder::*, mix::*, pixels::{log8, thresholds, Ols}};

pub const PHOTO: u8 = 0;
pub const DRAWING: u8 = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape { pub width: usize, pub channels: usize, pub max: i32 }

const M: usize = 3;  // pixels left and right
const TOP: usize = 2;
const LEAVES: usize = 32;

/// Codes some rows in place.
pub fn code<C: Coder>(c: &mut C, t: &Tables, px: &mut [u16], s: Shape, model: u8) {
    #[cfg(target_arch = "x86_64")]
    if quick() {
        #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
        unsafe fn fast<C: Coder>(c: &mut C, t: &Tables, px: &mut [u16], s: Shape, model: u8) { both::<C, true>(c, t, px, s, model) }
        // SAFETY: the processor was just checked.
        return unsafe { fast(c, t, px, s, model) };
    }
    both::<C, false>(c, t, px, s, model)
}

#[inline(always)]
fn both<C: Coder, const AVX: bool>(c: &mut C, t: &Tables, px: &mut [u16], s: Shape, model: u8) {
    if model == PHOTO { photo::<C, AVX>(c, t, px, s) } else { drawing::<C, AVX>(c, t, px, s) }
}

/// Which model is better here? Tries both on a few rows.
pub fn choose(t: &Tables, px: &[u16], s: Shape) -> u8 {
    if s.max > 255 { return PHOTO }
    let row = s.width * s.channels;
    let rows = px.len() / row;
    let part = (120_000 / row).max(8);
    let mut some = Vec::new();
    if rows <= 3 * part { some.extend_from_slice(px) } else { for k in 0..3 { let at = (rows - part) / 2 * k; some.extend_from_slice(&px[at * row..(at + part) * row]) } }
    let mut size = |model| { let mut e = Encoder::new(); code(&mut e, t, &mut some, s, model); e.finish().len() };
    if size(DRAWING) < size(PHOTO) { DRAWING } else { PHOTO }
}

/// Whole pixels that repeat all pixels around them.
struct Same { p: Vec<Prob>, before: usize }

impl Same {
    fn new() -> Self { Same { p: vec![NEW; 256], before: 0 } }
    #[inline(always)]
    fn ask<C: Coder>(&mut self, c: &mut C, above: bool, v: bool) -> bool {
        let p = &mut self.p[self.before << 1 | above as usize];
        let v = c.bit(v, (p.p as u32).clamp(6, 65530));
        p.update(v, 500);
        self.before = self.before << 1 & 127 | v as usize;
        v
    }
}

#[inline(always)]
fn photo<C: Coder, const AVX: bool>(c: &mut C, t: &Tables, px: &mut [u16], s: Shape) {
    let (width, ch, max) = (s.width, s.channels, s.max);
    let rows = px.len() / (width * ch);
    let stride = (width + 2 * M) * ch;
    let mut v = vec![0f32; stride * (rows + TOP)];
    let first = (max as f32 * 0.02).clamp(1.0, 400.0);
    let mut err = vec![first; stride * 2];
    let (mut e_slow, mut e_fast) = (err.clone(), err.clone());
    let th = thresholds();
    let mut slow: Vec<Ols> = (0..ch).map(|_| Ols::new(0.9998, 32)).collect();
    let mut fast: Vec<Ols> = (0..ch).map(|_| Ols::new(0.99, 16)).collect();
    let mut scale = vec![[0f32; 2]; 4 * 64 * 64];
    let mut mix = Mix8::new(64, 13, 0.0015, 1000);
    let mut tail = vec![NEW; 2 * 40];
    let mut same = Same::new();
    let mut were_same = vec![false; width + 1];
    let order: [usize; 4] = if ch >= 3 { [1, 0, 2, 3] } else { [0, 1, 2, 3] };
    let shift = (32 - (max as u32).leading_zeros()).saturating_sub(7);
    let show = watch::on();
    let light = if show { watch::light(max) } else { 0.0 };
    for y in 0..rows {
        crate::pool::hold();
        let r0 = (y + TOP) * stride;
        for k in 0..M * ch { v[r0 + k] = v[r0 - stride + M * ch + k % ch] }
        let (er, eu) = ((y & 1) * stride, (!y & 1) * stride);
        for x in 0..width {
            let i0 = r0 + (M + x) * ch;
            let j0 = (M + x) * ch;
            let at = y * width * ch + x * ch;
            if y > 0 && (0..ch).all(|k| { let i = i0 + k; let w = v[i - ch]; w == v[i - stride] && w == v[i - stride - ch] && w == v[i - stride + ch] }) {
                let equal = !C::DECODES && (0..ch).all(|k| px[at + k] as f32 == v[i0 + k - ch]);
                let equal = same.ask(c, were_same[x], equal);
                were_same[x] = equal;
                if equal {
                    if show { for k in 0..ch { let v = v[i0 + k - ch] * light; watch::pixel(x, y, k, v, v, 0.0) } }
                    for k in 0..ch {
                        v[i0 + k] = v[i0 + k - ch];
                        px[at + k] = v[i0 + k] as u16;
                        for e in [&mut err, &mut e_slow, &mut e_fast] { e[er + j0 + k] = e[er + j0 + k - ch] * 0.5 }
                    }
                    continue;
                }
            } else { were_same[x] = false }
            let mut last = 0f32; // how wrong the prediction of the colour before was, and in which direction
            for n in 0..ch {
                let k = order[n];
                let i = i0 + k;
                let g = |dy: usize, dx: isize| v[(i - dy * stride).wrapping_add_signed(dx * ch as isize)];
                let (w, u, nw, ne, ww, uu) = (g(0, -1), g(1, 0), g(1, -1), g(1, 1), g(0, -2), g(2, 0));
                let base = (w + u) * 0.5;
                let mut f = [0f32; 24];
                f[..9].copy_from_slice(&[w - base, nw - base, ne - base, ww - base, uu - base, g(2, 1) - base, g(1, 2) - base, g(1, -2) - base, g(2, -1) - base]);
                for m in 0..n.min(3) {
                    let q = i0 + order[m];
                    let (a, b, h) = (v[q - ch], v[q - stride], &mut f[9 + 5 * m..14 + 5 * m]);
                    let base = (a + b) * 0.5;
                    h[0] = v[q] - base;
                    h[1] = a - base;
                    h[2] = v[q - stride - ch] - base;
                    h[3] = v[q - stride + ch] - base;
                    h[4] = v[q - 2 * ch] - base;
                }
                let (ps, pf) = (base + slow[k].predict(&f), base + fast[k].predict(&f));
                let j = j0 + k;
                let near = |e: &[f32]| (e[er + j - ch] + e[eu + j]) * 1.0 + (e[eu + j - ch] + e[eu + j + ch]) * 0.5;
                let (qs, qf) = (near(&e_slow), near(&e_fast));
                let (ws, wf) = (qf * qf + 0.01, qs * qs + 0.01);
                let mu = ((ps * ws + pf * wf) / (ws + wf)).max(0.0).min(max as f32);
                let local = near(&err) * (1.0 / 3.0);
                let other = if n > 0 { let q = j0 + order[n - 1]; (err[er + q] * 2.0 + err[er + q - ch] + err[eu + q]) * 0.25 } else { local };
                let (la, lb) = (((log8(local) + 34) >> 1).clamp(0, 63) as usize, ((log8(other) + 34) >> 1).clamp(0, 63) as usize);
                let cell = (n.min(3) * 64 + la) * 64 + lb;
                let [sum, many] = scale[cell];
                let size = ((sum + 4.0 * local) / (many + 4.0)).max(0.08);
                let sq = (log8(size) + 34).clamp(0, 191);
                let part = 1.0 / size;
                let q = |d: f32, by: f32, most: i32| ((d * part * by) as i32).clamp(-most, most) + most;
                let ki = k as i32;
                let below = ((mu - mu.floor()) * 8.0) as i32;
                let h = [hash([1, ki, sq]), hash([2, q(ne - mu, 2.0, 8), q(ps - pf, 4.0, 8)]), hash([3, q(w - mu, 2.0, 8), q(u - mu, 2.0, 8)]), hash([4, below, sq >> 1, ki]), hash([5, la as i32, lb as i32]),
                         hash([6, q(last, 2.0, 10), sq >> 3, ki]), hash([7, (mu as i32) >> shift, ki]), hash([8, q(nw - mu, 1.5, 6), q(uu - mu, 1.5, 6), q(ww - mu, 1.5, 6)])];
                let (p, p2) = (mix.place(h), mix.place(h.map(|h| h ^ 0x5BD1E995)));
                let value = px[at + k] as i32;
                let before = if show { c.bits() } else { 0.0 };
                let (mut lo, mut hi, mut node, mut a, mut b) = (0i32, max + 1, 1usize, 0usize, LEAVES);
                while b - a > 1 {
                    let m = (a + b) / 2;
                    let cut = (mu + th[m] * size + 0.5).floor() as i32;
                    let right = if cut <= lo { true } else if cut >= hi { false } else {
                        let set = n.min(3) * 2 + (node >> 4);
                        let r = mix.bit::<C, AVX>(c, t, set, if node < 16 { &p } else { &p2 }, node, value >= cut);
                        if r { lo = cut } else { hi = cut }
                        r
                    };
                    node = node * 2 + right as usize;
                    if right { a = m } else { b = m }
                }
                let value = if hi - lo == 1 { lo } else if a == 0 || b == LEAVES {
                    // Far away: the distance from the edge, in steps that become larger.
                    let up = b == LEAVES;
                    let unit = ((size * 0.25) as i32).max(1);
                    let far = if up { value - lo } else { hi - 1 - value };
                    let room = hi - 1 - lo;
                    let (mut e, mut from) = (0, 0i32);
                    while from + (unit << e.min(16)) <= room {
                        let step = unit << e.min(16);
                        let slot = &mut tail[up as usize * 40 + (e as usize).min(39)];
                        let more = c.bit(far >= from + step, (slot.p as u32).clamp(200, 65336));
                        slot.update(more, 250);
                        if !more { break }
                        from += step;
                        e += (e > 0 || from >= 4 * unit) as i32;
                    }
                    let step = (unit << e.min(16)).min(room - from + 1);
                    let d = from + c.uniform((far - from) as u32, step as u32) as i32;
                    if up { lo + d } else { hi - 1 - d }
                } else { lo + c.uniform((value - lo) as u32, (hi - lo) as u32) as i32 };
                px[at + k] = value as u16;
                let real = value as f32;
                v[i] = real;
                last = real - mu;
                if show {
                    let bits = c.bits() - before;
                    watch::pixel(x, y, k, real * light, mu * light, bits);
                    if n == 0 && watch::wants(x, y) {
                        // left, above and so on, with the part that is taken from the mean of the first two
                        let w_ = f[0] + base;
                        let mut w: [f32; 10] = std::array::from_fn(|q| if q < 9 { (slow[k].w[q] * ws + fast[k].w[q] * wf) / (ws + wf) } else { 0.0 });
                        let rest = 0.5 * (1.0 - w.iter().sum::<f32>());
                        w[0] += rest;
                        let up = rest;
                        let around: [f32; 9] = [w_, u, f[1] + base, f[2] + base, f[3] + base, f[4] + base, f[5] + base, f[6] + base, f[7] + base];
                        watch::look(x, y, mu, real, bits, &[(0, -1), (1, 0), (1, -1), (1, 1), (0, -2), (2, 0), (2, 1), (1, 2), (1, -2)], &[w[0], up, w[1], w[2], w[3], w[4], w[5], w[6], w[7]], &around);
                    }
                }
                let e = last.abs();
                err[er + j] = e;
                e_slow[er + j] = (real - ps).abs();
                e_fast[er + j] = (real - pf).abs();
                let q = &mut scale[cell];
                if q[1] > 1000.0 { q[0] *= 0.5; q[1] *= 0.5 }
                q[0] += e;
                q[1] += 1.0;
                let weight = 1.0 / (size * size + 0.3);
                slow[k].update::<AVX>(&f, real - base, weight);
                fast[k].update::<AVX>(&f, real - base, weight);
            }
        }
        if show { watch::pixels_done(y) }
        for k in 0..M * ch {
            v[r0 + (M + width) * ch + k] = v[r0 + (M + width - 1) * ch + k % ch];
            for e in [&mut err, &mut e_slow, &mut e_fast] { e[er + (M + width) * ch + k] = e[er + (M + width - 1) * ch + k % ch] }
        }
    }
}

#[inline(always)]
fn drawing<C: Coder, const AVX: bool>(c: &mut C, t: &Tables, px: &mut [u16], s: Shape) {
    let (width, ch) = (s.width, s.channels);
    let rows = px.len() / (width * ch);
    let stride = (width + 2 * M) * ch;
    let mut v = vec![0u8; stride * (rows + TOP)];
    let bits = (usize::BITS - px.len().leading_zeros()).clamp(10, 17);
    let mut mix = Mix8::new(256, bits, 0.003, 255);
    let mut same = Same::new();
    let mut were_same = vec![false; width + 1];
    // Where the last pixels were seen before.
    let mut seen = vec![0u32; 1 << 16];
    let (mut from, mut long) = (0usize, 0usize);
    let show = watch::on();
    for y in 0..rows {
        crate::pool::hold();
        let r0 = (y + TOP) * stride;
        for k in 0..M * ch { v[r0 + k] = v[r0 - stride + M * ch + k % ch] }
        for x in 0..width {
            let i0 = r0 + (M + x) * ch;
            let at = y * width * ch + x * ch;
            let (w, u, nw, ne) = (word(&v, i0 - ch, ch), word(&v, i0 - stride, ch), word(&v, i0 - stride - ch, ch), word(&v, i0 - stride + ch, ch));
            let mut done = false;
            if y > 0 && w == u && w == nw && w == ne {
                done = same.ask(c, were_same[x], !C::DECODES && (0..ch).all(|k| px[at + k] == v[i0 + k - ch] as u16));
                if done { for k in 0..ch { v[i0 + k] = v[i0 + k - ch]; px[at + k] = v[i0 + k] as u16; if show { watch::pixel(x, y, k, v[i0 + k] as f32, v[i0 + k] as f32, 0.0) } } }
            }
            were_same[x] = done;
            if !done {
                let ww = word(&v, i0 - 2 * ch, ch);
                let uu = word(&v, i0 - 2 * stride, ch);
                let mut cur = 0i32;
                for k in 0..ch {
                    let i = i0 + k;
                    let (a, b, d) = (v[i - ch] as i32, v[i - stride] as i32, v[i - stride - ch] as i32);
                    let smooth = (a + b - d).clamp(a.min(b), a.max(b));
                    let (pa, pb) = if k > 0 { let q = v[i - 1] as i32; ((a + q - v[i - 1 - ch] as i32).clamp(0, 255), (b + q - v[i - 1 - stride] as i32).clamp(0, 255)) } else { (a, b) };
                    let ki = k as i32;
                    let hint = if long > 0 { v[from + k] as i32 } else { 256 };
                    let l = long.min(15) as i32;
                    let h = [hash([1, w, u, cur, ki]), hash([2, w, u, nw, ne, cur, ki]), hash([3, u, cur, ki]), hash([4, smooth, pa, ki]), hash([5, pa, pb, ki]), hash([6, w, ww, cur, ki]), hash([7, hint, l, ki]), hash([8, u, ne, uu, cur, ki])];
                    let value = px[at + k] as usize;
                    let set = (k.min(3) * 16 + l as usize) * 2 + (w == u) as usize;
                    let p = mix.place(h);
                    let before = if show { c.bits() } else { 0.0 };
                    let mut node = 1;
                    for bit in (4..8).rev() { node = node * 2 | mix.bit::<C, AVX>(c, t, set, &p, node, value >> bit & 1 == 1) as usize }
                    let high = node & 15;
                    let p = mix.place(h.map(|h| (h ^ (high as u32 + 1)).wrapping_mul(0x9E3779B1)));
                    node = 1;
                    for bit in (0..4).rev() { node = node * 2 | mix.bit::<C, AVX>(c, t, set + 128, &p, node, value >> bit & 1 == 1) as usize }
                    let value = high << 4 | node & 15;
                    px[at + k] = value as u16;
                    v[i] = value as u8;
                    cur = cur << 8 | value as i32;
                    if show {
                        let (guess, bits) = (if long > 0 { hint } else { smooth }, c.bits() - before);
                        watch::pixel(x, y, k, value as f32, guess as f32, bits);
                        if k == 0 && watch::wants(x, y) { watch::look(x, y, guess as f32, value as f32, bits, &[(0, -1), (1, 0), (1, -1)], &[1.0, 1.0, -1.0], &[a as f32, b as f32, d as f32]) }
                    }
                    if long > 0 && hint != value as i32 { long = 0 }
                }
            }
            // The next pixel of the place that was the same up to here.
            let now = word(&v, i0, ch);
            let key = (hash([now, w, word(&v, i0 - 2 * ch, ch)]) >> 16) as usize;
            if long > 0 && v[from..from + ch] == v[i0..i0 + ch] { long += 1; from += ch } else {
                long = 0;
                let q = seen[key] as usize;
                if q > 0 { long = (1..=4).take_while(|n| q >= n * ch + ch && v[q + ch - n * ch..q + 2 * ch - n * ch] == v[i0 + ch - n * ch..i0 + 2 * ch - n * ch]).count(); from = q + ch }
            }
            seen[key] = i0 as u32;
        }
        for k in 0..M * ch { v[r0 + (M + width) * ch + k] = v[r0 + (M + width - 1) * ch + k % ch] }
        if show { watch::pixels_done(y) }
        // The search goes on in the next row.
        long = 0;
    }
}

/// A whole pixel in one number.
#[inline(always)]
fn word(v: &[u8], i: usize, ch: usize) -> i32 { let mut a = 0u32; for k in 0..ch.min(4) { a = a << 8 | v[i + k] as u32 } a as i32 }
