//! Pixel model of format 3. Like the first one (pixels.rs) it predicts every pixel with local least squares, but it
//! learns from 32 pixels at once and codes a value in one step, with a learned distribution instead of yes/no questions.
use crate::coder::*;
use crate::lanes::*;
use crate::watch::{influence, influence_around, Strip, AROUND, NEAR, PLACES};

const M: usize = 6; // margin left and right
const TOP: usize = 6;
const N: usize = 24; // weights
const Q: usize = N / 8;
const B: usize = 32; // pixels of one colour that are learned at once
const K: usize = 32; // parts of the distribution

/// Least squares: a[j][i] is only used for i >= j, in blocks of 8.
#[repr(C, align(32))]
#[derive(Clone)]
struct System {
    a: [[f32; N]; N],
    b: [f32; N],
    w: [f32; N],
}

#[repr(C, align(32))]
#[derive(Clone)]
struct Batch {
    x: [[f32; N]; B],
    v: [[f32; N]; B], // x, weighted
    y: [f32; B],
    n: usize,
    rounds: u32,
}

/// Adds a batch to both systems and lets them forget a little.
#[inline(always)]
unsafe fn learn<V: Lanes>(b: &Batch, slow: &mut System, fast: &mut System, keep: [f32; 2]) {
    let (ds, df) = (V::all(keep[0]), V::all(keep[1]));
    let add = |s: *mut f32, f: *mut f32, p: V| {
        V::load(s).times_plus(ds, p).store(s);
        V::load(f).times_plus(df, p).store(f);
    };
    for j in (0..N).step_by(4) {
        for q in j / 8..Q {
            let mut p = [V::all(0.0); 4];
            for n in 0..B {
                let (v, x) = (V::load(b.v[n].as_ptr().add(q * 8)), b.x[n].as_ptr().add(j));
                p[0] = v.times_plus(V::all(*x), p[0]);
                p[1] = v.times_plus(V::all(*x.add(1)), p[1]);
                p[2] = v.times_plus(V::all(*x.add(2)), p[2]);
                p[3] = v.times_plus(V::all(*x.add(3)), p[3]);
            }
            for k in 0..4 {
                add(slow.a[j + k].as_mut_ptr().add(q * 8), fast.a[j + k].as_mut_ptr().add(q * 8), p[k]);
            }
        }
    }
    for q in 0..Q {
        let mut p = V::all(0.0);
        for n in 0..B {
            p = V::load(b.v[n].as_ptr().add(q * 8)).times_plus(V::all(b.y[n]), p);
        }
        add(slow.b.as_mut_ptr().add(q * 8), fast.b.as_mut_ptr().add(q * 8), p);
    }
}

fn ridge(s: &System) -> f32 {
    let mut trace = 0f32;
    for i in 0..N {
        trace += s.a[i][i];
    }
    trace * 0.0002 + 0.001
}

/// The best weights, by elimination.
#[inline(always)]
unsafe fn solve<V: Lanes>(s: &mut System) {
    let ridge = ridge(s);
    let (mut a, mut z, mut inv) = (s.a.clone(), s.b, [0f32; N]);
    let (m, zp) = (a.as_mut_ptr() as *mut f32, z.as_mut_ptr());
    for j in 0..N {
        let p = m.add(j * N);
        let d = *p.add(j) + ridge;
        if !(d > 1e-9) {
            return;
        }
        inv[j] = 1.0 / d;
        let i = V::all(inv[j]);
        let l = [V::load(p).times(i), V::load(p.add(8)).times(i), V::load(p.add(16)).times(i)];
        for k in j + 1..N {
            let (f, r) = (V::all(*p.add(k)), m.add(k * N));
            for q in k / 8..Q {
                l[q].times_from(f, V::load(r.add(q * 8))).store(r.add(q * 8));
            }
        }
        let f = V::all(*zp.add(j));
        for q in (j + 1) / 8..Q {
            let part = if q == (j + 1) / 8 { l[q].without((j + 1) % 8) } else { l[q] };
            part.times_from(f, V::load(zp.add(q * 8))).store(zp.add(q * 8));
        }
        for q in 0..Q {
            l[q].store(p.add(q * 8));
        }
    }
    for i in (0..N).rev() {
        let (p, q) = (m.add(i * N), i / 8);
        let mut t = V::load(p.add(q * 8)).without(i % 8 + 1).times(V::load(zp.add(q * 8)));
        for q in q + 1..Q {
            t = V::load(p.add(q * 8)).times_plus(V::load(zp.add(q * 8)), t);
        }
        *zp.add(i) = *zp.add(i) * inv[i] - t.sum();
    }
    s.w = z;
}

#[inline(always)]
unsafe fn matrix<V: Lanes>(a: &[[f32; N]; N], x: &[f32; N]) -> [f32; N] {
    let mut o = [V::all(0.0); Q];
    let (mut r, mut low) = ([0f32; N], [0f32; N]);
    for j in 0..N {
        let (p, f, q0) = (a[j].as_ptr(), V::all(x[j]), j / 8);
        let first = V::load(p.add(q0 * 8)).without(j % 8);
        o[q0] = first.times_plus(f, o[q0]);
        let mut t = first.times(V::load(x.as_ptr().add(q0 * 8)));
        for q in q0 + 1..Q {
            let v = V::load(p.add(q * 8));
            o[q] = v.times_plus(f, o[q]);
            t = v.times_plus(V::load(x.as_ptr().add(q * 8)), t);
        }
        low[j] = t.sum() - a[j][j] * x[j];
    }
    for q in 0..Q {
        o[q].plus(V::load(low.as_ptr().add(q * 8))).store(r.as_mut_ptr().add(q * 8));
    }
    r
}

/// Improves the weights with two conjugate gradient steps: enough when they were good before.
#[inline(always)]
unsafe fn improve<V: Lanes>(s: &mut System) {
    let ridge = ridge(s);
    let q = matrix::<V>(&s.a, &s.w);
    let (mut r, mut inv, mut p, mut z) = ([0f32; N], [0f32; N], [0f32; N], [0f32; N]);
    for i in 0..N {
        r[i] = s.b[i] - q[i] - ridge * s.w[i];
        inv[i] = 1.0 / (s.a[i][i] + ridge);
        p[i] = r[i] * inv[i];
    }
    let mut rz = dot::<V>(&r, &p);
    for _ in 0..2 {
        let mut q = matrix::<V>(&s.a, &p);
        for i in 0..N {
            q[i] += ridge * p[i];
        }
        let d = dot::<V>(&p, &q);
        if !(d > 1e-20) {
            return;
        }
        let step = rz / d;
        for i in 0..N {
            s.w[i] += step * p[i];
            r[i] -= step * q[i];
            z[i] = r[i] * inv[i];
        }
        let next = dot::<V>(&r, &z);
        let turn = next / rz.max(1e-30);
        rz = next;
        for i in 0..N {
            p[i] = z[i] + turn * p[i];
        }
    }
}

#[inline(always)]
unsafe fn dot<V: Lanes>(x: &[f32; N], w: &[f32; N]) -> f32 {
    let (x, w) = (x.as_ptr(), w.as_ptr());
    let p = V::load(x).times(V::load(w));
    let p = V::load(x.add(8)).times_plus(V::load(w.add(8)), p);
    V::load(x.add(16)).times_plus(V::load(w.add(16)), p).sum()
}

/// log2 in steps of 1/8, from the bits of the number.
#[inline(always)]
fn log8(x: f32) -> i32 {
    ((x.max(0.06).to_bits() >> 20) as i32) - (127 << 3)
}

/// How likely a value is below each of 33 places, which are close together in the middle.
#[repr(C, align(32))]
#[derive(Clone, Copy)]
struct Shape {
    below: [f32; K + 8],
    n: usize,
}

const BEND: f32 = 0.3; // place = z / (1 + BEND |z|), where z = error / expected error
const PER: f32 = K as f32 / 2.0 * BEND;
const SLOWEST: usize = 3000;

/// Something like a normal distribution, with plain arithmetic so that every computer starts with the same numbers.
fn first_shape() -> Shape {
    let mut below = [1f32; K + 8];
    below[0] = 0.0;
    for k in 1..K {
        let u = (k as f64 - 16.0) / PER as f64;
        let z = u / (1.0 - BEND as f64 * u.abs()) * 1.35;
        let mut e = 1.0 + z.abs() / 1024.0 * (1.0 + z.abs() / 2048.0);
        for _ in 0..10 {
            e *= e;
        }
        below[k] = (if z < 0.0 { 1.0 / (1.0 + e) } else { e / (1.0 + e) }) as f32;
    }
    Shape { below, n: 0 }
}

/// What the numbers are: pixels of a Bayer sensor, of a Fujifilm X-Trans sensor, or Sony's compressed numbers.
const BAYER: u8 = 0;
const XTRANS: u8 = 1;
const SONY: u8 = 2;
/// Panasonic's lossy numbers: most are differences to the pixel before, in steps of 1, 2, 4... See `Steps`.
const STEPS: u8 = 3;

/// How Panasonic packs its pixels: in groups that begin with one full number for both colours of the row; then come
/// differences, and every three of them share a step size. `px` has the numbers of the file; the step size (2 bits) is
/// above the number of every third pixel.
#[derive(Clone, Copy)]
pub struct Steps { group: usize, old: bool, full: i32, last: [i32; 2], begun: [bool; 2], size: usize }

impl Steps {
    /// Version 4 (12 bits, 14 pixels), or version 6 with 12 bits (14 pixels) or 14 bits (11 pixels).
    pub fn new(version: usize, bits: usize) -> Self {
        Steps { group: if bits == 14 { 11 } else { 14 }, old: version == 4, full: if bits == 14 { 1 << 14 } else { 1 << 12 }, last: [0; 2], begun: [false; 2], size: 0 }
    }
    fn shift(&self) -> i32 { if self.size == 3 { 4 } else { self.size as i32 } }
    #[inline(always)]
    fn start(&mut self, x: usize) -> usize {
        let p = x % self.group;
        if p == 0 { self.last = [0; 2]; self.begun = [false; 2]; self.size = 0 }
        p
    }
    /// The value of number 0, the step, and how many numbers there are.
    #[inline(always)]
    fn grid(&self, p: usize) -> (i32, i32, i32) {
        let c = p & 1;
        let s = self.shift();
        if !self.begun[c] { return if self.old { (0, 1, self.full) } else { (-15, 1, self.full) } }
        if self.old {
            let mut from = self.last[c] - (0x80 << s);
            if from < 0 || s == 4 { from &= (1 << s) - 1 }
            (from, 1 << s, 256)
        } else {
            let half = (self.full >> 5) << s;
            ((if half < self.full >> 1 && self.last[c] > half { self.last[c] - half } else { 0 }) - 15, 1 << s, self.full >> 4)
        }
    }
    /// The value of a number, which is then known for the next ones.
    #[inline(always)]
    fn take(&mut self, p: usize, q: i32) -> i32 {
        let c = p & 1;
        let (from, step, _) = self.grid(p);
        let mut v = from + q * step;
        if self.old {
            if self.begun[c] { if q == 0 { v = self.last[c] } } else { self.begun[c] = q >> 4 > 0; if !self.begun[c] && p <= 11 { v = self.last[c] } }
            self.last[c] = v;
        } else {
            if self.begun[c] { self.last[c] = v + 15 } else if q > 0 { self.begun[c] = true; self.last[c] = q } else { v = self.last[c] - 15 }
        }
        v.max(0)
    }
    /// The pixels of a row.
    pub fn row(mut self, px: &mut [u16]) {
        for (x, v) in px.iter_mut().enumerate() {
            let p = self.start(x);
            if p % 3 == 2 { self.size = (*v >> 14) as usize }
            *v = self.take(p, (*v & if p % 3 == 2 { 0x3FFF } else { 0xFFFF }) as i32) as u16;
        }
    }
}

/// Sony's lossy format: 16 pixels of a colour share their largest and smallest value. All others are 0 to 127 steps
/// above the smallest. In the pixels, 128 stands for the largest and 129 for the smallest.
pub const LARGEST: u16 = 128;
pub const SMALLEST: u16 = 129;

/// Codes numbers that are mostly small.
struct Small { size: Vec<Prob>, rest: Vec<Prob>, last: [usize; 2] }

impl Small {
    fn new() -> Self { Small { size: vec![NEW; 2 * 14 * 16], rest: vec![NEW; 2 * 16 * 8], last: [4; 2] } }
    fn bit<C: Coder>(c: &mut C, p: &mut Prob, bit: bool) -> bool {
        let b = c.bit(bit, (p.p as u32).clamp(64, 65472));
        p.update(b, 250);
        b
    }
    fn code<C: Coder>(&mut self, c: &mut C, kind: usize, v: i32) -> i32 {
        let size = (32 - v.unsigned_abs().leading_zeros()) as usize;
        let at = (kind * 14 + self.last[kind]) * 16;
        let mut n = 0;
        while n < 13 && Self::bit(c, &mut self.size[at + n], size > n) { n += 1 }
        self.last[kind] = (self.last[kind] + n + 1) / 2;
        if n == 0 { return 0 }
        let minus = c.uniform((v < 0) as u32, 2) == 1;
        let mut a = 1u32;
        for k in (0..n - 1).rev() {
            let b = v.unsigned_abs() >> k & 1;
            a = a << 1 | if k + 2 == n { Self::bit(c, &mut self.rest[(kind * 16 + n) * 8], b == 1) as u32 } else { c.uniform(b, 2) };
        }
        if minus { -(a as i32) } else { a as i32 }
    }
}

/// Codes a strip of rows in place; `max` is the largest possible value.
///
/// # Safety
/// `V` must suit the processor. All unchecked places are limited where they are calculated, also for damaged files.
#[inline(always)]
unsafe fn strip<C: Coder, V: Lanes, const WATCH: bool, const MODE: u8>(c: &mut C, px: &mut [u16], heads: &mut [[u16; 2]], width: usize, max: i32, mut watch: Option<&mut Strip>, mut steps_: Steps) {
    let rows = px.len() / width;
    let stride = width + 2 * M;
    let start = (max as f32 * 0.03).min(512.0);
    let mut v = vec![start; stride * (rows + TOP)];
    let mut err = vec![start / 16.0; stride * (rows + TOP)]; // absolute errors
    let empty = System { a: [[0.0; N]; N], b: [0.0; N], w: [0.0; N] };
    let phases = if MODE == XTRANS { 36 } else { 4 };
    let mut slow = vec![empty.clone(); phases];
    let mut fast = vec![empty; phases];
    let mut batches = vec![Batch { x: [[0.0; N]; B], v: [[0.0; N]; B], y: [0.0; B], n: 0, rounds: 0 }; phases];
    let mut keep = [1f32; 2];
    for _ in 0..B {
        keep[0] *= 0.9999;
        keep[1] *= 0.995;
    }
    let mut both = vec![[1f32; 2]; stride * 8]; // errors of the two predictions, 8 rows
    let mut noise = vec![[start / 16.0, 1.0f32]; phases * 256];
    let mut scale = vec![[0f32; 2]; 2 * 128 * 128];
    let mut shapes_a = vec![first_shape(); phases * 128];
    let mut shapes_b = vec![first_shape(); 17 * 8 * 4];
    let mut white = vec![NEW; 7 * 8];
    let shift = (32 - (max as u32).leading_zeros()).saturating_sub(8);
    let rate: Vec<f32> = (0..=SLOWEST).map(|n| 1.0 / (n as f32 + 1.6).min(SLOWEST as f32)).collect();
    let part: Vec<f32> = (0..=400).map(|n| 1.0 / (n as f32).max(1.0)).collect();
    let mut steps = [0f32; K];
    for k in 0..K {
        steps[k] = k as f32;
    }
    let brightest = max as f32;
    let mut small = Small::new();
    let mut flags = vec![NEW; 2 * 16 * 16];
    let (mut sizes, mut odds, mut size_before) = (vec![NEW; 4 * 64 * 4], [NEW; 16], 0usize);
    let mut open = [0u32; 2]; // Sony: which of the two are still to come, for both colours of a row
    let mut group = [[0i32; 3]; 2];
    for y in 0..rows {
        let r0 = (y + TOP) * stride;
        for k in 0..M {
            v[r0 + k] = v[r0 - 2 * stride + M + (k & 1)];
            err[r0 + k] = err[r0 - 2 * stride + M + (k & 1)];
        }
        let (er, eu) = ((y & 7) * stride, ((y + 6) & 7) * stride); // this row and two rows up
        for x in 0..width {
            let i = r0 + M + x;
            let g = if MODE == XTRANS { y % 6 * 6 + x % 6 } else { (y & 1) * 2 + (x & 1) };
            let here = v.as_ptr().add(i);
            let at = |dy: usize, dx: isize| *here.offset(dx - (dy * stride) as isize);
            let (w2, w4, n2, n2w, n2e, n4) = (at(0, -2), at(0, -4), at(2, 0), at(2, -2), at(2, 2), at(4, 0));
            let base = (w2 + n2) * 0.5;
            let (b1, b2, b3, b4) = (at(0, -1), at(0, -3), at(2, -1), at(2, 1));
            let bm = (b1 + b2 + b3 + b4) * 0.25;
            let (c1, c2, c3, c4) = (at(1, 0), at(1, -2), at(1, 2), at(3, 0));
            let cm = (c1 + c2 + c3 + c4) * 0.25;
            let (d1, d2, d3, d4) = (at(1, -1), at(1, 1), at(3, -1), at(3, 1));
            let dm = (d1 + d2 + d3 + d4) * 0.25;
            let f = if MODE == XTRANS {
                // The colours repeat every 6 pixels, so every place has its own weights for all near pixels.
                let b = (at(0, -6) + at(6, 0)) * 0.5;
                [b1 - b, w2 - b, b2 - b, at(1, -3) - b, c2 - b, d1 - b, c1 - b, d2 - b, c3 - b, at(1, 3) - b, n2w - b, b3 - b, n2 - b, b4 - b, n2e - b,
                 d3 - b, c4 - b, d4 - b, at(0, -6) - b, at(6, -2) - b, at(6, 2) - b, at(4, 0) - b, w4 - b, b * 0.25]
            } else { [w2 - base, w4 - base, n2w - base, n2e - base, n4 - base, at(2, 4) - base, at(2, -4) - base, b1 - bm,
                     b3 - bm, b4 - bm, c1 - cm, c3 - cm, c4 - cm, d1 - dm, d2 - dm, d3 - dm, at(4, -2) - base, at(4, 2) - base,
                     at(0, -6) - base, at(1, -4) - cm, at(1, 4) - cm, at(1, -3) - dm, at(1, 3) - dm, b2 - bm] };
            let base = if MODE == XTRANS { (at(0, -6) + at(6, 0)) * 0.5 } else { base };
            let (ps, pf) = (base + dot::<V>(&f, &slow.get_unchecked(g).w), base + dot::<V>(&f, &fast.get_unchecked(g).w));
            let j = M + x;
            let past = both.as_ptr();
            let near = |k: usize| {
                let e = |p: usize| (*past.add(p))[k];
                e(er + j - 2) + e(eu + j) + 0.7 * (e(eu + j - 2) + e(eu + j + 2)) + 0.5 * e(er + j - 4)
            };
            let (qs, qf) = (near(0), near(1));
            let (ws, wf) = (qf * qf + 0.01, qs * qs + 0.01);
            let mu = ((ps * ws + pf * wf) / (ws + wf)).max(0.0).min(brightest);

            // How large is the error likely to be here?
            let there = err.as_ptr().add(i);
            let ae = |dy: usize, dx: isize| *there.offset(dx - (dy * stride) as isize);
            let same = (ae(0, -2) + ae(2, 0)) * 2.0 + ae(2, -2) + ae(2, 2) + ae(0, -4) + ae(4, 0);
            let other = ae(0, -1) + ae(1, 0) + ae(1, -1) + ae(1, 1);
            let local = same * 0.0875 + other * 0.075;
            let level = g * 256 + ((mu as usize) >> shift).min(255);
            let expected = noise.get_unchecked(level)[0];
            let (la, lb) = ((log8(local) + 34).clamp(0, 127) as usize, (log8(expected) + 34).clamp(0, 127) as usize);
            let cell = (MODE != XTRANS && (g == 1 || g == 2)) as usize * 16384 + la * 128 + lb;
            let [sum, n] = *scale.get_unchecked(cell);
            let s = ((sum + 2.0 * (local + expected)) / (n + 4.0)).max(0.15);
            let is = 1.0 / s;

            // The distribution is the average of two learned ones.
            let sq = (log8(s) + 24).clamp(0, 127) as usize;
            let lean = ((((n2e - mu) * is * 2.0) as i32).clamp(-8, 8) + 8) as usize;
            let rough = (((qs + qf) * is) as usize).min(7);
            let sa: *mut Shape = shapes_a.get_unchecked_mut(g * 128 + sq);
            let sb: *mut Shape = shapes_b.get_unchecked_mut((lean * 8 + rough) * 4 + (((mu - mu.floor()) * 4.0) as usize).min(3));
            let (mu0, mut grid, mut raw, mut p) = (mu, (0, 1, 0), 0, 0);
            let (mut mu, mut s, mut is) = (mu, s, is);
            if MODE == STEPS {
                p = steps_.start(x);
                raw = *px.get_unchecked(y * width + x) as i32;
                if p % 3 == 2 {
                    // Large differences need large steps.
                    let far = ((log8((mu - steps_.last[p & 1] as f32).abs() + s) >> 1) + 8).clamp(0, 63) as usize;
                    let at = (size_before * 64 + far) * 4;
                    let high = Small::bit(c, &mut sizes[at], raw >> 15 & 1 == 1) as usize;
                    let low = Small::bit(c, &mut sizes[at + 1 + high], raw >> 14 & 1 == 1) as usize;
                    steps_.size = high * 2 + low;
                    size_before = steps_.size;
                    raw &= 0x3FFF;
                }
                grid = steps_.grid(p);
                let unit = grid.1 as f32;
                (mu, s, is) = ((mu - grid.0 as f32) / unit, s / unit, is * unit);
            }
            let place = |q: i32| {
                let z = (q as f32 - 0.5 - mu) * is;
                z / BEND.mul_add(z.abs(), 1.0) * PER + 16.0
            };
            let mut value = if MODE == STEPS { raw } else { *px.get_unchecked(y * width + x) as i32 };
            let before = if WATCH { c.bits() } else { 0.0 };
            let (mut top, mut full) = (max + 1, false);
            let mut span = (0.0f32, 0.0f32); // the values that the coded number stands for
            if MODE == SONY {
                if x & 31 == 0 {
                    for k in 0..2 {
                        let i = y * width / 16 + x / 16 + k;
                        let old = |i: usize| heads.get(i).map_or([0; 2], |h| [h[0] as i32, h[1] as i32]);
                        let (a, l) = (if y > 1 { old(i - width / 8) } else { [0; 2] }, if x > 0 { old(i - 2) } else { [0; 2] });
                        let near = if y > 1 && x > 0 { [(a[0] + l[0]) / 2, (a[1] + l[1]) / 2] } else if x > 0 { l } else { a };
                        let h = heads.get_unchecked_mut(i);
                        let hi = (near[0] + small.code(c, 0, h[0] as i32 - near[0])).clamp(0, 2047);
                        let guess = (hi - (near[0] - near[1])).clamp(0, hi);
                        let lo = (guess + small.code(c, 1, h[1] as i32 - guess)).clamp(0, hi);
                        *h = [hi as u16, lo as u16];
                        group[k] = [hi, lo, sony_shift(hi - lo) as i32];
                    }
                    open = [3; 2];
                }
                let [hi, lo, shift] = group[x & 1];
                let left = 15 - (x & 31) / 2;
                let unit = (1 << shift) as f32;
                let (code, mut found) = (value, 0);
                for (k, v) in [(0, hi), (1, lo)] {
                    if found > 0 || open[x & 1] >> k & 1 == 0 { continue }
                    // The last pixels must be the ones that are still missing.
                    let missing = open[x & 1].count_ones() as usize;
                    let far = ((mu - v as f32) * is * if k == 0 { -1.0 } else { 1.0 } * 2.0 + 4.0).max(0.0).min(15.0) as usize;
                    let yes = code == (LARGEST as i32 + k);
                    let yes = if left + 1 == missing && (missing == 1 || k == 1) { true } else {
                        Small::bit(c, flags.get_unchecked_mut((k as usize * 16 + left) * 16 + far), yes)
                    };
                    if yes {
                        found = LARGEST as i32 + k;
                        open[x & 1] &= !(1 << k);
                    }
                }
                if found > 0 {
                    *px.get_unchecked_mut(y * width + x) = found as u16;
                    value = if found == LARGEST as i32 { hi } else { lo };
                } else {
                    const ONE: f32 = 16777216.0;
                    let line = |s: *const Shape, k: usize, t: f32| {
                        let p = (*s).below.as_ptr().add(k);
                        (*p.add(1) - *p).mul_add(t, *p)
                    };
                    let edge = |q: i32| lo as f32 + (q as f32 - 0.5) * unit;
                    let whole = |q: i32| {
                        let z = (edge(q) - mu) * is;
                        z / BEND.mul_add(z.abs(), 1.0) * PER + 16.0
                    };
                    let chance = |q: i32| { let p = whole(q).max(0.0).min(31.999); let k = p as usize; let t = p - k as f32; (line(sa, k, t) + line(sb, k, t)) * 0.5 };
                    // Only 0 to 127 are possible, so their chances fill everything.
                    let (first, last) = (chance(0), chance(128));
                    let wide = ONE / (last - first).max(1e-6);
                    let below = |q: i32| if q <= 0 { 0 } else if q >= 128 { ONE as u32 + 128 * 8 } else { ((chance(q) - first) * wide).max(0.0).min(ONE) as u32 + q as u32 * 8 };
                    let total = ONE as u32 + 128 * 8;
                    let mut q = code.min(127);
                    if C::DECODES {
                        let t = c.target(total);
                        let (mut a, mut b) = (0, 128);
                        while b - a > 1 { let m = (a + b) / 2; if below(m) <= t { a = m } else { b = m } }
                        q = a;
                    }
                    let from = below(q);
                    c.interval(from, below(q + 1) - from, total);
                    *px.get_unchecked_mut(y * width + x) = q as u16;
                    value = lo + (q << shift);
                    span = (whole(q), whole(q + 1));
                }
                full = true;
            } else if MODE == STEPS {
                let c1_ = steps_.begun[p & 1];
                top = grid.2;
                // Number 0 can mean that nothing changes, and small first numbers are special.
                let odd = if steps_.old { value == 0 } else { !c1_ && value < 16 };
                if (steps_.old || !c1_) && Small::bit(c, &mut odds[(steps_.old && c1_) as usize * 8 + (mu0 < 4.0 + 2.0 * s * grid.1 as f32) as usize], odd) {
                    value = if steps_.old { 0 } else { c.uniform(value as u32, 16) as i32 };
                    full = true;
                } else {
                    // Completely white parts.
                    let q = (max - grid.0) / grid.1;
                    if mu0 + 4.0 * s * grid.1 as f32 + 1.0 > brightest && grid.0 + q * grid.1 == max && q < top && q > 0 {
                        let n = [w2, n2, n2w, n2e, b1, c1].iter().filter(|&&v| v == brightest).count();
                        let slot = white.get_unchecked_mut(n * 8 + (((brightest - mu0) / (s * grid.1 as f32) * 2.0).max(0.0) as usize).min(7));
                        full = c.bit(value == q, (slot.p as u32).clamp(16, 65520));
                        slot.update(full, 400);
                        if full { value = q }
                    }
                }
            } else if mu + 4.0 * s + 1.0 > brightest {
                // Completely white parts: the sensor can't show more, so many pixels have exactly this value.
                let n = [w2, n2, n2w, n2e, b1, c1].iter().filter(|&&v| v == brightest).count();
                let slot = white.get_unchecked_mut(n * 8 + (((brightest - mu) * is * 2.0) as usize).min(7));
                full = c.bit(value == max, (slot.p as u32).clamp(16, 65520));
                slot.update(full, 400);
                top = max;
            }
            if MODE == SONY || MODE == STEPS && full {} else if full {
                value = max;
            } else {
                // Every value from lo to hi gets a share of `total`; all others are together at the ends.
                const ONE: f32 = 16777216.0;
                const END: u32 = 256;
                let (mid, reach) = (mu as i32, (s * 14.0) as i32 + 40);
                let (lo, hi) = ((mid - reach).max(0).min(top - 1), (mid + reach).min(top).max(1));
                let line = |s: *const Shape, k: usize, t: f32| {
                    let p = (*s).below.as_ptr().add(k);
                    (*p.add(1) - *p).mul_add(t, *p)
                };
                let below = |q: i32| -> u32 {
                    if q <= 0 {
                        return END;
                    }
                    let extra = (q - lo) as u32 * 2 + END;
                    if q >= top {
                        return ONE as u32 + extra;
                    }
                    let p = place(q).max(0.0).min(31.999);
                    let k = p as usize;
                    let t = p - k as f32;
                    ((line(sa, k, t) + line(sb, k, t)) * 0.5 * ONE) as u32 + extra
                };
                let total = ONE as u32 + (hi - lo) as u32 * 2 + 2 * END;
                let (mut from, mut to) = (0u32, 0u32);
                if C::DECODES {
                    // Find the part by comparison, then the value on the line in this part, then the exact neighbour.
                    let t = c.target(total);
                    let want = t.saturating_sub(END) as f32 / ONE;
                    let mut k = 0;
                    for q in 0..K / 8 {
                        let (a, b) = (V::load((*sa).below.as_ptr().add(q * 8 + 1)), V::load((*sb).below.as_ptr().add(q * 8 + 1)));
                        k += a.plus(b).times(V::all(0.5)).count_up_to(V::all(want));
                    }
                    let k = (k as usize).min(K - 1);
                    let (a, b) = (line(sa, k, 0.0) + line(sb, k, 0.0), line(sa, k, 1.0) + line(sb, k, 1.0));
                    let u = (k as f32 + (want * 2.0 - a) / (b - a).max(1e-9) - 16.0) / PER;
                    let z = u / (1.0 - BEND * u.abs()).max(0.01);
                    value = ((mu + z * s + 0.5).floor().max(-1e6).min(1e6) as i32).clamp(lo - 1, hi);
                    loop {
                        if value >= lo {
                            from = below(value);
                            if from > t {
                                value -= 1;
                                continue;
                            }
                        }
                        if value >= hi {
                            break;
                        }
                        to = below(value + 1);
                        if to > t {
                            break;
                        }
                        value += 1;
                    }
                } else if value >= lo && value < hi {
                    (from, to) = (below(value), below(value + 1));
                }
                if value >= hi {
                    let from = below(hi);
                    c.interval(from, total - from, total);
                    value = hi + c.uniform((value - hi) as u32, (top - hi).max(1) as u32) as i32;
                } else if value < lo {
                    c.interval(0, below(lo), total);
                    value = c.uniform(value as u32, lo.max(1) as u32) as i32;
                } else {
                    c.interval(from, to - from, total);
                }
            }

            // Learn from the true value.
            if MODE == STEPS {
                // (Learn the shapes from the number, everything else from the pixel.)
                if !full && value > 0 && value < top - 1 {
                    let (p0, p1) = (place(value), place(value + 1));
                    let (from, slope) = (V::all(p0), V::all(1.0 / (p1 - p0).max(0.02)));
                    for d in [sa, sb] {
                        let r = V::all(*rate.get_unchecked((*d).n));
                        (*d).n = ((*d).n + 1).min(SLOWEST);
                        for q in 0..K / 8 {
                            let p = (*d).below.as_mut_ptr().add(q * 8);
                            let old = V::load(p);
                            let goal = V::load(steps.as_ptr().add(q * 8)).minus(from).times(slope).within_0_1();
                            goal.minus(old).times_plus(r, old).store(p);
                        }
                        (*d).below[0] = 0.0;
                    }
                }
                *px.get_unchecked_mut(y * width + x) = value as u16 | if p % 3 == 2 { (steps_.size as u16) << 14 } else { 0 };
                value = steps_.take(p, value);
            } else if MODE != SONY { *px.get_unchecked_mut(y * width + x) = value as u16 }
            let (mu, s) = if MODE == STEPS { (mu0, s * grid.1 as f32) } else { (mu, s) };
            let val = value as f32;
            if WATCH {
                if let Some(w) = watch.as_deref_mut() {
                    let bits = c.bits() - before;
                    w.pixel(x, y, mu, val);
                    w.cost(x, y, bits);
                    if w.wants(x, y) {
                        let mut mix = [0f32; N];
                        for k in 0..N { mix[k] = (slow[g].w[k] * ws + fast[g].w[k] * wf) / (ws + wf) }
                        let of = |p: &(i8, i8)| at(p.0 as usize, p.1 as isize);
                        if MODE == XTRANS { w.look(x, y, mu, s, val, bits, &AROUND, &influence_around(&mix), &AROUND.each_ref().map(of)) }
                        else { let near: [f32; NEAR] = PLACES.each_ref().map(of); w.look(x, y, mu, s, val, bits, &PLACES, &influence(&mix), &near) }
                    }
                }
            }
            if MODE != STEPS && if MODE == SONY { span.1 > span.0 } else { value > 0 && value < max } {
                // Move both distributions towards this value.
                let (p0, p1) = if MODE == SONY { span } else { (place(value), place(value + 1)) };
                let (from, slope) = (V::all(p0), V::all(1.0 / (p1 - p0).max(0.02)));
                for d in [sa, sb] {
                    let r = V::all(*rate.get_unchecked((*d).n));
                    (*d).n = ((*d).n + 1).min(SLOWEST);
                    for q in 0..K / 8 {
                        let p = (*d).below.as_mut_ptr().add(q * 8);
                        let old = V::load(p);
                        let goal = V::load(steps.as_ptr().add(q * 8)).minus(from).times(slope).within_0_1();
                        goal.minus(old).times_plus(r, old).store(p);
                    }
                    (*d).below[0] = 0.0;
                }
            }
            *v.get_unchecked_mut(i) = val;
            let e = (val - mu).abs();
            *err.get_unchecked_mut(i) = e;
            *both.get_unchecked_mut(er + j) = [(val - ps).abs(), (val - pf).abs()];
            let q = noise.get_unchecked_mut(level);
            q[1] = (q[1] + 1.0).min(400.0);
            q[0] += (e - q[0]) * *part.get_unchecked(q[1] as usize);
            let q = scale.get_unchecked_mut(cell);
            if q[1] > 2000.0 {
                q[0] *= 0.5;
                q[1] *= 0.5;
            }
            q[0] += e;
            q[1] += 1.0;
            let weight = V::all(1.0 / (s * s + 0.5));
            let b = batches.get_unchecked_mut(g);
            let n = b.n;
            b.x[n] = f;
            for q in 0..Q {
                V::load(f.as_ptr().add(q * 8)).times(weight).store(b.v[n].as_mut_ptr().add(q * 8));
            }
            b.y[n] = val - base;
            b.n += 1;
            if b.n == B {
                b.n = 0;
                b.rounds += 1;
                learn::<V>(b, &mut slow[g], &mut fast[g], keep);
                improve::<V>(&mut fast[g]);
                if b.rounds % 4 == 0 || b.rounds < 8 {
                    solve::<V>(&mut slow[g]);
                }
            }
        }
        for k in 0..M {
            v[r0 + M + width + k] = v[r0 + M + width - 2 + (k & 1)];
            err[r0 + M + width + k] = err[r0 + M + width - 2 + (k & 1)];
            both[er + M + width + k] = both[er + M + width - 2 + (k & 1)];
        }
        if WATCH { if let Some(w) = watch.as_deref_mut() { w.row_done(y) } }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn strip_avx2<C: Coder, const WATCH: bool, const MODE: u8>(c: &mut C, px: &mut [u16], heads: &mut [[u16; 2]], width: usize, max: i32, watch: Option<&mut Strip>, steps: Steps) {
    strip::<C, Avx, WATCH, MODE>(c, px, heads, width, max, watch, steps)
}

fn run<C: Coder, const WATCH: bool, const MODE: u8>(c: &mut C, px: &mut [u16], heads: &mut [[u16; 2]], width: usize, max: i32, watch: Option<&mut Strip>, steps: Steps) {
    // SAFETY: the AVX2 version is only used when the processor has it.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && std::env::var_os("FOTARKA_NO_AVX2").is_none() {
            return strip_avx2::<C, WATCH, MODE>(c, px, heads, width, max, watch, steps);
        }
        strip::<C, Plain, WATCH, MODE>(c, px, heads, width, max, watch, steps)
    }
}

pub fn code<C: Coder>(c: &mut C, px: &mut [u16], width: usize, max: i32, watch: Option<&mut Strip>) {
    if watch.is_some() { run::<C, true, BAYER>(c, px, &mut [], width, max, watch, NOT) } else { run::<C, false, BAYER>(c, px, &mut [], width, max, None, NOT) }
}

/// The same for the colours of a Fujifilm X-Trans sensor. Strips must begin at a multiple of 6 rows.
pub fn code_xtrans<C: Coder>(c: &mut C, px: &mut [u16], width: usize, max: i32, watch: Option<&mut Strip>) {
    if watch.is_some() { run::<C, true, XTRANS>(c, px, &mut [], width, max, watch, NOT) } else { run::<C, false, XTRANS>(c, px, &mut [], width, max, None, NOT) }
}

/// Sony's lossy numbers. `heads` has the largest and the smallest value of every 16 pixels; `width` is a multiple of 32.
pub fn code_sony<C: Coder>(c: &mut C, px: &mut [u16], heads: &mut [[u16; 2]], width: usize, watch: Option<&mut Strip>) {
    assert!(width % 32 == 0 && heads.len() == px.len() / 16);
    if watch.is_some() { run::<C, true, SONY>(c, px, heads, width, 2047, watch, NOT) } else { run::<C, false, SONY>(c, px, heads, width, 2047, None, NOT) }
}

const NOT: Steps = Steps { group: 1, old: true, full: 0, last: [0; 2], begun: [false; 2], size: 0 };

/// Panasonic's numbers; `max` is the largest pixel. The width is a multiple of the group.
pub fn code_steps<C: Coder>(c: &mut C, px: &mut [u16], width: usize, max: i32, steps: Steps, watch: Option<&mut Strip>) {
    if watch.is_some() { run::<C, true, STEPS>(c, px, &mut [], width, max, watch, steps) } else { run::<C, false, STEPS>(c, px, &mut [], width, max, None, steps) }
}

/// How many bits Sony leaves out for this difference between the largest and the smallest value.
pub fn sony_shift(range: i32) -> u32 {
    let mut s = 0;
    while s < 4 && 128 << s <= range { s += 1 }
    s
}
