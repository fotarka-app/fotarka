//! What is likely in H.264 video.
use crate::{coder::*, mix::hash, net::Net};

pub const SCAN4: [[u8; 16]; 2] = [[0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15], [0, 4, 1, 8, 12, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15]];
const SCAN8: [[u8; 64]; 2] = [
    [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63],
    [0, 8, 16, 1, 9, 24, 32, 17, 2, 25, 40, 48, 56, 33, 10, 3, 18, 41, 49, 57, 26, 11, 4, 19, 34, 42, 50, 58, 27, 12, 5, 20, 35, 43, 51, 59, 28, 13, 6, 21, 36, 44, 52, 60, 29, 14, 22, 37, 45, 53, 61, 30, 7, 15, 38, 46, 54, 62, 23, 31, 39, 47, 55, 63]];

pub const H_SKIP: usize = 0; pub const H_END: usize = 2; pub const H_TYPE: usize = 3; pub const H_T8: usize = 6; pub const H_MODE: usize = 8; pub const H_CMODE: usize = 10; pub const H_SUB: usize = 11;
pub const H_REF: usize = 13; pub const H_MV: usize = 15; pub const H_CBP: usize = 17; pub const H_CCBP: usize = 18; pub const H_QP: usize = 19;

// the same for H.265
pub const X_END: usize = 24; pub const X_SAO: usize = 25; pub const X_SPLIT: usize = 32; pub const X_BYPASS: usize = 33; pub const X_SKIP: usize = 34; pub const X_PRED: usize = 35; pub const X_PART: usize = 36; pub const X_PCM: usize = 38; pub const X_PREV: usize = 39; pub const X_MPM: usize = 40; pub const X_REM: usize = 41;
pub const X_CMODE: usize = 42; pub const X_MERGE: usize = 43; pub const X_MERGEF: usize = 44; pub const X_IDC: usize = 45; pub const X_REF: usize = 46; pub const X_MVP: usize = 48; pub const X_ROOT: usize = 49; pub const X_TSPLIT: usize = 50; pub const X_CBFC: usize = 51; pub const X_CBF: usize = 53; pub const X_TSKIP: usize = 54; pub const X_MV: usize = 56; const SETS: usize = 60;

/// Few steps for any number from 0 up.
#[inline(always)]
pub fn level(v: u32) -> i32 { const T: [u8; 32] = [0, 1, 2, 3, 4, 4, 5, 5, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8, 8, 8, 9, 9, 9, 9, 9, 9, 9, 10, 10, 10, 10, 10]; if v < 32 { T[v as usize] as i32 } else { 21 - v.min(1 << 20).leading_zeros() as i32 / 1 + 16 } }

#[derive(Clone, Copy)]
pub struct Info { pub qp: i32, pub kind: u8, pub bkind: u8, pub what: u8, pub field: u8, pub cbp: u8, pub near: u8, pub mode: u8, pub cat: u8, pub n: u8, pub count: [u8; 4], pub other: bool, pub waskind: u8 }
/// Sizes of the same numbers in the block to the left, above, in the picture before, and in the other colour.
pub struct Near { pub l: [u8; 64], pub t: [u8; 64], pub p: [u8; 64], pub o: [u8; 64] }

/// About a block of H.265: its size and kind, and what is known of the blocks around it.
pub struct Wide { pub log: u32, pub c: usize, pub scan: usize, pub mode: u8, pub hide: bool, pub kind: u8, pub slice: u8, pub qp: i32, pub skip: bool, pub a: u8, pub b: u8, pub o: u8, pub sa: bool, pub sb: bool, pub so: bool }
/// Sizes of all numbers of this picture and the one before, each at its place.
pub struct Planes<'a> { pub mine: &'a mut [u8], pub other: &'a [u8], pub old: &'a [u8], pub at: usize, pub w: usize }

pub trait Model {
    /// All values are equally likely.
    fn even(&mut self, v: u32, bits: u32) -> u32;
    fn tree(&mut self, set: usize, bits: u32, c: [i32; 4], v: u32) -> u32;
    fn shift(&mut self, set: usize, c: [i32; 6], first: i32, v: i32) -> i32;
    fn wide(&mut self, i: &Wide, p: Planes, l: &mut [i32; 1024]);
    const REAL: bool;
    /// The space used so far, for the window.
    fn bits(&self) -> f64 { 0.0 }
    fn flag(&mut self, set: usize, c: [i32; 4], v: bool) -> bool;
    fn number(&mut self, set: usize, c: [i32; 4], v: u32) -> u32;
    fn vector(&mut self, set: usize, to: [i32; 5], e: [i32; 4], v: i32) -> i32;
    fn mode(&mut self, set: usize, c: [i32; 6], v: u32) -> u32;
    fn on(&mut self, i: &Info, n: &Near, c: usize, v: bool) -> bool;
    fn block(&mut self, i: &Info, n: &Near, l: &mut [i32; 64]);
    fn plain(&mut self, d: &mut [u8]);
}
pub struct Nothing;
impl Model for Nothing {
    const REAL: bool = false;
    fn even(&mut self, v: u32, _: u32) -> u32 { v }
    fn tree(&mut self, _: usize, _: u32, _: [i32; 4], v: u32) -> u32 { v }
    fn shift(&mut self, _: usize, _: [i32; 6], _: i32, v: i32) -> i32 { v }
    fn wide(&mut self, _: &Wide, _: Planes, _: &mut [i32; 1024]) {}
    fn flag(&mut self, _: usize, _: [i32; 4], v: bool) -> bool { v }
    fn number(&mut self, _: usize, _: [i32; 4], v: u32) -> u32 { v }
    fn vector(&mut self, _: usize, _: [i32; 5], _: [i32; 4], v: i32) -> i32 { v }
    fn mode(&mut self, _: usize, _: [i32; 6], v: u32) -> u32 { v }
    fn on(&mut self, _: &Info, _: &Near, _: usize, v: bool) -> bool { v }
    fn block(&mut self, _: &Info, _: &Near, _: &mut [i32; 64]) {}
    fn plain(&mut self, _: &mut [u8]) {}
}

/// `G`: eights of predictions for the numbers of the pictures. 2 is the method of v0.13 to v1.3 (now "smallest"), 1 is faster.
pub struct Real<C: Coder, const AVX: bool, const G: usize> { pub c: C, t: Tables, head: Net<1>, on: Net<1>, last: Net<G>, size: Net<G>, tiny: Net<1>, text: Net<1> }
impl<C: Coder, const AVX: bool, const G: usize> Real<C, AVX, G> {
    pub fn new(c: C) -> Self { Real { c, t: Tables::new(), head: Net::new(SETS, SETS, 14, 0.004, 250), on: Net::new(8, 64, 12, 0.003, 400), last: Net::new(16, 64, 14, 0.003, 400), size: Net::new(512, 1024, 14, 0.002, 1000), tiny: Net::new(16, 64, 12, 0.003, 400), text: Net::new(2, 2, 10, 0.006, 120) } }
    #[inline(always)]
    fn head(&self, s: usize, c: [i32; 4]) -> [[u32; 8]; 1] {
        self.head.place([[hash([s as i32]), hash([s as i32, c[0], 1]), hash([s as i32, c[1], 2]), hash([s as i32, c[2], 3]), hash([s as i32, c[3], 4]), hash([s as i32, c[0], c[1], 5]), hash([s as i32, c[2], c[1], 6]), hash([s as i32, c[0], c[3], 7])]])
    }
}
/// The last number of a block in the order of its groups.
fn last(i: &Wide, l: &[i32; 1024]) -> ((u8, u8), u8) {
    let order = &crate::hevc::ORDER4[i.scan];
    for g in crate::hevc::groups(i.log, i.scan).iter().rev() { for k in order.iter().rev() { if l[crate::hevc::at(*g, *k)] != 0 { return (*g, *k) } } }
    ((0, 0), 0)
}
/// The first `G` of the two eights. The compiler leaves out the work for the other.
#[inline(always)]
fn some<const G: usize>(h: [[u32; 8]; 2]) -> [[u32; 8]; G] { std::array::from_fn(|g| h[g]) }
impl<C: Coder, const AVX: bool, const G: usize> Model for Real<C, AVX, G> {
    const REAL: bool = true;
    fn bits(&self) -> f64 { self.c.bits() }
    fn even(&mut self, v: u32, bits: u32) -> u32 { self.c.uniform(v, 1 << bits) }
    #[inline(never)]
    fn tree(&mut self, set: usize, bits: u32, c: [i32; 4], v: u32) -> u32 {
        let mut x = 1u32;
        for k in (0..bits).rev() {
            let q = x as i32 * 128;
            let p = self.head(set, [c[0] + (q << 8), c[1] + q, c[2] + q, c[3] + q]);
            x = x << 1 | self.head.bit::<C, AVX>(&mut self.c, &self.t, set, set, &p, k as usize, v >> k & 1 > 0) as u32;
        }
        x - (1 << bits)
    }
    #[inline(never)]
    fn shift(&mut self, set: usize, c: [i32; 6], first: i32, v: i32) -> i32 {
        let s = 80 + set as i32;
        let f = if set == 1 { level(first.unsigned_abs()) + 1 } else { 0 };
        let w = X_MV + set;
        let p = self.head.place([[hash([s, f]), hash([s, c[0], 1]), hash([s, c[1], 2]), hash([s, c[2], f, 3]), hash([s, c[3], f, 4]), hash([s, c[0], f, 5]), hash([s, c[1], c[2], 6]), hash([s, c[4], c[5], 7])]]);
        let a = self.head.number::<C, AVX>(&mut self.c, &self.t, w, w, &p, v.unsigned_abs()) as i32;
        let r = if a == 0 { 0 } else {
            let p = self.head.place([[hash([s, 20]), hash([s, c[4].signum(), c[5].signum(), 21]), hash([s, first.signum(), 22]), hash([s, c[5].clamp(-9, 9), 23]), hash([s, c[4].clamp(-9, 9), 24]), hash([s, first.signum(), c[4].signum(), 25]), hash([s, c[2], c[5].signum(), 26]), hash([s, a.min(9), c[5].signum(), 27])]]);
            if self.head.bit::<C, AVX>(&mut self.c, &self.t, w, w, &p, 15, v < 0) { -a } else { a }
        };
        r
    }
    #[inline(never)]
    fn wide(&mut self, i: &Wide, p: Planes, l: &mut [i32; 1024]) {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: AVX is only true after a check of the processor.
        if AVX { return unsafe { self.wide_quick(i, p, l) } }
        self.wide_any(i, p, l)
    }
    #[inline(never)]
    fn flag(&mut self, set: usize, c: [i32; 4], v: bool) -> bool { let p = self.head(set, c); self.head.bit::<C, AVX>(&mut self.c, &self.t, set, set, &p, 0, v) }
    #[inline(never)]
    fn number(&mut self, set: usize, c: [i32; 4], v: u32) -> u32 { let p = self.head(set, c); self.head.number::<C, AVX>(&mut self.c, &self.t, set, set, &p, v) }
    #[inline(never)]
    fn mode(&mut self, set: usize, c: [i32; 6], v: u32) -> u32 {
        let s = 90 + set as i32;
        let [l, t, o, x, q, at] = c;
        let p = self.head.place([[hash([s, q]), hash([s, l, t, 1]), hash([s, l, t, x, 2]), hash([s, o, q, 3]), hash([s, l, t, o, 4]), hash([s, l, at, 5]), hash([s, t, at, 6]), hash([s, l, t, x, o, 7])]]);
        self.head.number::<C, AVX>(&mut self.c, &self.t, H_MODE + set, H_MODE + set, &p, v)
    }
    /// A difference that is likely to end at one of the places in `to`: the motion of a part, or a change of quality.
    #[inline(never)]
    fn vector(&mut self, set: usize, to: [i32; 5], e: [i32; 4], v: i32) -> i32 {
        let s = [60, 61, 62][set];
        let w = H_MV + if set == 2 { 4 } else { set };
        let f = |x: i32| if x.abs() < 24 { x } else { x.signum() * (20 + level(x.unsigned_abs())) };
        let [a, b, c, d, g] = to.map(f);
        let p = self.head.place([[hash([s, e[0]]), hash([s, a, b, 1]), hash([s, c, b, e[1], 2]), hash([s, d, e[1], 3]), hash([s, g, e[2], 4]), hash([s, a, b, c, 5]), hash([s, e[1], e[2], e[3], 6]), hash([s, a.signum(), b.signum(), c.signum(), d.signum(), g.signum(), e[0], 7])]]);
        let mut r = 0;
        if self.head.bit::<C, AVX>(&mut self.c, &self.t, w, w, &p, 0, v != 0) {
            let neg = self.head.bit::<C, AVX>(&mut self.c, &self.t, w, w, &p, 1, v < 0);
            let z = if neg { -1 } else { 1 };
            let [a, b, c, d, g] = [a * z, b * z, c * z, d * z, g * z];
            let s = s + 10;
            let p = self.head.place([[hash([s, e[0]]), hash([s, a, b, 1]), hash([s, c, e[1], 2]), hash([s, d, e[1], 3]), hash([s, g, e[2], 4]), hash([s, a.max(b).max(c), e[1], 5]), hash([s, e[1], e[2], e[3], 6]), hash([s, a.max(0), b.max(0), c.max(0), d.max(0), 7])]]);
            let m = v.unsigned_abs();
            let mut k = 0;
            while k < 13 && self.head.bit::<C, AVX>(&mut self.c, &self.t, w, w, &p, 2 + k as usize, m >> (k + 1) > 0) { k += 1 }
            let mut x = 1u32;
            let s = s + 10;
            for j in (0..k).rev() {
                let y = m >> j & 1;
                x = x << 1 | if k - j > 4 { self.c.uniform(y, 2) } else {
                    let q = (k * 64 + x) as i32;
                    let same = |t: i32| if t > 0 && (32 - (t as u32).leading_zeros()) > j && t as u32 >> (j + 1) == x { 1 + (t >> j & 1) } else { 0 };
                    let to = to.map(|t| same(t * z));
                    let p = self.head.place([[hash([s, q]), hash([s, q, to[0], to[1], 1]), hash([s, q, to[2], to[0], 2]), hash([s, q, to[3], 3]), hash([s, q, to[4], 4]), hash([s, to[0], to[1], to[2], to[3], to[4], 5]), hash([s, q, e[1], 6]), hash([s, q, e[2], e[0], 7])]]);
                    self.head.bit::<C, AVX>(&mut self.c, &self.t, w, w, &p, 15, y > 0) as u32
                };
            }
            r = x as i32 * z;
        }
        r
    }
    #[inline(never)]
    fn on(&mut self, i: &Info, n: &Near, c: usize, v: bool) -> bool {
        let m = i.n as usize;
        let sum = |x: &[u8; 64]| x[..m.min(16)].iter().map(|v| *v as u32).sum::<u32>();
        let count = |x: &[u8; 64]| x[..m.min(16)].iter().filter(|v| **v > 0).count() as i32;
        let (l, t, p, o) = (sum(&n.l), sum(&n.t), sum(&n.p), sum(&n.o));
        let k = i.cat as i32 * 8 + i.kind as i32;
        let h = self.on.place([[hash([k, c as i32, i.near as i32]), hash([k, count(&n.l), count(&n.t), 1]), hash([k, level(p), c as i32, 2]), hash([k, level(l + t), level(p), 3]), hash([k, i.qp, c as i32, 4]),
            hash([k, level(o), level(l + t), 5]), hash([k, i.cbp as i32, i.mode as i32, 6]), hash([k, level(l), level(t), level(p), 7])]]);
        self.on.bit::<C, AVX>(&mut self.c, &self.t, i.cat as usize, i.kind as usize * 4 + c, &h, 0, v)
    }
    #[inline(never)]
    fn block(&mut self, i: &Info, near: &Near, l: &mut [i32; 64]) {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: AVX is only true after a check of the processor.
        if AVX { return unsafe { self.block_quick(i, near, l) } }
        self.block_any(i, near, l)
    }
    fn plain(&mut self, d: &mut [u8]) { for b in d { *b = self.c.uniform(*b as u32, 256) as u8 } }
}

impl<C: Coder, const AVX: bool, const G: usize> Real<C, AVX, G> {
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    unsafe fn wide_quick(&mut self, i: &Wide, p: Planes, l: &mut [i32; 1024]) { self.wide_any(i, p, l) }
    #[inline(always)]
    fn wide_any(&mut self, i: &Wide, p: Planes, l: &mut [i32; 1024]) {
        let n = 1usize << i.log;
        let cc = (i.c > 0) as usize;
        let kind = i.log as i32 * 8 + cc as i32 * 4 + i.kind as i32 + 256 * i.scan as i32 + 1024 * i.skip as i32;
        let k0 = kind * 4 + i.slice as i32;
        let get = |d: &[u8], ok: bool, back: usize, o: usize| if ok { d[p.at + o - back] as u32 } else { 0 };
        // the last number: its column and row
        let (mut x, mut y) = (0, 0);
        if !C::DECODES { let (g, k) = last(i, l); let o = crate::hevc::at(g, k); (x, y) = (o & 31, o >> 5) }
        let sizes = [i.a as i32 * 32 + i.b as i32, i.o as i32];
        let mut at = [0usize; 2];
        { for part in 0..2 {
            let v = [x, y][part];
            let class = if v < 2 { v as u32 } else { 32 - (v as u32).leading_zeros() }; // 0, 1, 2-3, 4-7, 8-15, 16-31
            let q = part as i32 * 40 + if part > 0 { at[0] as i32 + 1 } else { 0 };
            let qs = part as i32 * 8 + if part > 0 { 32 - (at[0] as u32).leading_zeros() as i32 } else { 0 };
            let h = self.last.place(some([[hash([k0, q]), hash([k0, q, sizes[0], 1]), hash([k0, qs, sizes[1], 2]), hash([k0, qs, i.mode as i32, 3]), hash([k0, q, i.qp, 4]), hash([k0, qs, i.a as i32, i.o as i32, 5]), hash([k0, qs, i.b as i32, i.o as i32, 6]), hash([k0, qs, sizes[0], sizes[1], 7])],
                [hash([k0, q, i.mode as i32 / 3, 8]), hash([k0, qs, i.qp, i.o as i32, 9]), hash([kind, qs, 10]), hash([i.log as i32, q, 11]), hash([k0, qs, (i.a + i.b) as i32, 12]), hash([k0, q, i.o as i32, 13]), hash([k0, qs, i.a as i32, i.mode as i32, 14]), hash([k0, qs, i.b as i32, i.mode as i32, 15])]]));
            let most = i.log;
            let mut c = 0;
            while c < most && self.last.bit::<C, AVX>(&mut self.c, &self.t, part * 2 + cc, i.log as usize * 4 + i.kind as usize, &h, c as usize, class > c) { c += 1 }
            let mut r = if c > 0 { 1 } else { 0 };
            for b in (0..c.saturating_sub(1)).rev() {
                let q = (c * 64 + r) as i32 * 2 + part as i32;
                let h = self.tiny.place([[hash([k0, q]), hash([k0, q, sizes[0], 1]), hash([k0, q, sizes[1], 2]), hash([k0, q, i.mode as i32, 3]), hash([k0, q, at[0] as i32, 4]), hash([kind, q, i.qp, 5]), hash([q, 6]), hash([k0, q, i.a as i32, 7])]]);
                r = r << 1 | self.tiny.bit::<C, AVX>(&mut self.c, &self.t, cc, i.log as usize, &h, b as usize, v as u32 >> b & 1 > 0) as u32;
            }
            at[part] = r as usize;
        } };
        (x, y) = (at[0], at[1]);
        let gs = crate::hevc::groups(i.log, i.scan);
        let order = &crate::hevc::ORDER4[i.scan];
        let lg = gs.iter().position(|g| (g.0 as usize, g.1 as usize) == (x >> 2, y >> 2)).unwrap_or(0);
        let lk = order.iter().position(|k| *k as usize == (y & 3) * 4 + (x & 3)).unwrap_or(0);
        let mut a = [0u8; 36 * 36]; // sizes of the numbers known so far
        let (mut total, mut seen, mut prev) = (0u32, 0i32, 0u32);
        let ld = lg as i32 * 16 + lk as i32;
        for g in (0..=lg).rev() {
            let (gx, gy) = (gs[g].0 as usize * 4, gs[g].1 as usize * 4);
            let mut infer = false;
            if g < lg && g > 0 {
                let sum = |d: &[u8], ok: bool, back: usize| if ok { let mut s = 0; for j in 0..4 { for q in 0..4 { s += d[p.at + (gy + j) * p.w + gx + q - back] as u32 } } s } else { 0 };
                let (sl, st, sp) = (sum(p.mine, i.sa, n), sum(p.mine, i.sb, n * p.w), sum(p.old, i.so, 0));
                let so = if i.c == 2 { let mut s = 0; for j in 0..4 { for q in 0..4 { s += p.other[p.at + (gy + j) * p.w + gx + q] as u32 } } s } else { 0 };
                let r: u32 = (0..4).map(|j| a[(gy + j) * 36 + gx + 4] as u32 + a[(gy + 4) * 36 + gx + j] as u32).sum();
                let gp = kind * 64 + g as i32;
                let h = self.on.place([[hash([gp, level(r)]), hash([gp, level(sl), level(st), 1]), hash([gp, level(sp), level(r), 2]), hash([gp, sizes[0], 3]), hash([gp, level(so), level(r), 4]), hash([gp, i.qp, level(r), 5]), hash([gp, ld, 6]), hash([gp, i.mode as i32, level(total), 7])]]);
                let some = (0..16).any(|k| l[crate::hevc::at(gs[g], order[k])] != 0);
                if !self.on.bit::<C, AVX>(&mut self.c, &self.t, 6 + cc, i.log as usize, &h, 0, some) { continue }
                infer = true;
            }
            let end = if g == lg { lk + 1 } else { 16 };
            let (mut top, mut low, mut count) = (0, 0, 0);
            let mut places = [0usize; 16];
            for k in (0..end).rev() {
                let o = crate::hevc::at(gs[g], order[k]);
                let (x, y) = (o & 31, o >> 5);
                let e = y * 36 + x;
                let (r, d, dx, rr, dd) = (a[e + 1] as u32, a[e + 36] as u32, a[e + 37] as u32, a[e + 2] as u32, a[e + 72] as u32);
                let q = y * p.w + x;
                let (nl, nt, np) = (get(p.mine, i.sa, n, q), get(p.mine, i.sb, n * p.w, q), get(p.old, i.so, 0, q));
                let no = if i.c == 2 { p.other[p.at + q] as u32 } else { 0 };
                let around = |d: &[u8], ok: bool, back: usize| if ok { let b = p.at + q - back; 2 * d[b] as u32 + if x + 1 < n { d[b + 1] as u32 } else { 0 } + if y + 1 < n { d[b + p.w] as u32 } else { 0 } + if x > 0 { d[b - 1] as u32 } else { 0 } + if y > 0 { d[b - p.w] as u32 } else { 0 } } else { 0 };
                let (wl, wt, wp) = (around(p.mine, i.sa, n), around(p.mine, i.sb, n * p.w), around(p.old, i.so, 0));
                let wide = 2 * (r + d) + dx + rr + dd;
                let first = g == lg && k == lk;
                let place = if n <= 8 { (y * 8 + x) as i32 } else { let m = (x + y) as i32; 64 + m.min(24) + if x < 2 { 32 } else { 0 } + if y < 2 { 64 } else { 0 } };
                let kp = (kind * 256 + place) * 2 + first as i32;
                let h = self.size.place(some([[hash([kp, level(wide), i.slice as i32]), hash([kp, sizes[0], 1]), hash([kp, level(wp), level(r + d), 2]), hash([kp, level(wl + wt + wp), level(wide), 3]), hash([kp, i.qp, level(wide), 4]), hash([kp, ld, seen.min(12), 5]),
                        hash([kind, first as i32, r.min(15) as i32, d.min(15) as i32, dx.min(7) as i32, 6]), hash([kp, i.mode as i32, level(total), 7])],
                    [hash([kp, nl.min(9) as i32, nt.min(9) as i32, 8]), hash([kp, np.min(9) as i32, level(wp), 9]), hash([kp, sizes[1], level(total), 10]), hash([kp, sizes[1], sizes[0] / 32, 11]), hash([kp, level(no), level(wide), 12]), hash([kp, prev.min(6) as i32, count, level(wide), 13]), hash([kp, i.o as i32, level(wide), 14]), hash([kp, level(wl + wt), level(wide), 15])]]));
                let must = first || k == 0 && infer && count == 0;
                let set = (i.log as usize - 2) * 2 + cc;
                let set = set * 32 + if n == 4 { y * 4 + x } else { (x + y).min(31) };
                let set2 = (cc * 11 + level(wide).min(10) as usize) * 11 + level(wl + wt + wp).min(10) as usize;
                let v = l[o].unsigned_abs();
                let mut m = must as u32;
                if !must { m = self.size.bit::<C, AVX>(&mut self.c, &self.t, set, set2, &h, 0, v > 0) as u32 }
                if m > 0 {
                    {
                        while m < 14 && self.size.bit::<C, AVX>(&mut self.c, &self.t, set, set2, &h, m as usize, v > m) { m += 1 }
                        if m == 14 {
                            let x = v.wrapping_sub(14);
                            let mut e = 0;
                            while e < 20 && self.c.bit(x.wrapping_add(1) >> (e + 1) > 0, 30000) { e += 1 }
                            m = 13 + (1 << e) + self.c.uniform(x.wrapping_add(1).wrapping_sub(1 << e) & ((1 << e) - 1), 1 << e);
                        }
                    };
                    if count == 0 { top = k }
                    low = k;
                    places[count as usize] = o;
                    count += 1;
                    seen += 1;
                }
                if C::DECODES { l[o] = m as i32 }
                total += m;
                prev = m;
                a[e] = m.min(200) as u8;
                p.mine[p.at + q] = m.min(255) as u8;
            }
            let hidden = i.hide && top - low > 3;
            { for &o in &places[..count as usize - hidden as usize] { if self.c.bit(l[o] < 0, 32768) { if C::DECODES { l[o] = -l[o] } } } };
        }
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
    unsafe fn block_quick(&mut self, i: &Info, near: &Near, l: &mut [i32; 64]) { self.block_any(i, near, l) }
    #[inline(always)]
    fn block_any(&mut self, i: &Info, near: &Near, l: &mut [i32; 64]) {
        let n = i.n as usize;
        let cat = i.cat as usize;
        let big = n == 64;
        let sum = |x: &[u8; 64]| x[..n].iter().map(|v| *v as u32).sum::<u32>();
        let end = |x: &[u8; 64]| x[..n].iter().rposition(|v| *v > 0).map_or(0, |k| k as i32 + 1);
        let (sl, st, sp, so) = (sum(&near.l), sum(&near.t), sum(&near.p), sum(&near.o));
        let (el, et, ep, eo) = (end(&near.l), end(&near.t), end(&near.p), end(&near.o));
        let k0 = cat as i32 * 8 + i.kind as i32;
        let shape = (k0 * 4 + i.bkind as i32) * 64 + i.qp;
        // where the last number is
        let real = l[..n].iter().rposition(|v| *v != 0).unwrap_or(0);
        let e = if big { 4 } else { 1 };
        let mut last = 0usize;
        {
            for part in 0..if big { 2 } else { 1 } {
                let g = part as i32 * 100 + last as i32;
                let h = self.last.place(some([[hash([k0, g]), hash([k0, g, el / e, et / e, 1]), hash([k0, g, ep, i.bkind as i32, 2]), hash([k0, g, (el + et) / e, ep / e, 3]), hash([shape, g, 4]),
                    hash([k0, g, level(sl + st), level(sp), 5]), hash([k0, g, i.mode as i32, eo, 6]), hash([k0, g, level(sl), level(st), level(sp), 7])], [hash([k0, g, near.l[0].min(6) as i32, near.t[0].min(6) as i32, 8]), hash([k0, g, near.p[0].min(6) as i32, near.p[1].min(4) as i32, near.p[2].min(4) as i32, 9]), hash([k0, g, i.cbp as i32, 10]), hash([k0, g, near.l[1].min(4) as i32, near.t[2].min(4) as i32, near.t[1].min(4) as i32, near.l[2].min(4) as i32, 11]), hash([k0, g, i.what as i32, i.qp, 12]), hash([k0, g, i.waskind as i32, ep / e, 13]), hash([k0, g, level(so), eo / e, 14]), hash([k0, g, level(sl + st + sp + so), i.near as i32, 15])]]));
                let (bits, v) = if big { (3, if part == 0 { real >> 3 } else { real & 7 }) } else if n > 8 { (4, real) } else if n > 4 { (3, real) } else { (2, real) };
                let mut node = 1;
                for b in (0..bits).rev() { node = node * 2 + self.last.bit::<C, AVX>(&mut self.c, &self.t, cat * 2 + part, i.kind as usize * 4 + i.bkind as usize, &h, node, v >> b & 1 > 0) as usize }
                last = last * 8 + node - (1 << bits);
            }
        };
        let last = last.min(n - 1);
        // the numbers, from the finest detail to the coarsest
        let w = if big { 8 } else { 4 };
        let scan: &[u8] = if big { &SCAN8[i.field as usize] } else { &SCAN4[i.field as usize] };
        let plus = (n == 15) as usize;
        let mut a = [0u8; 10 * 11];
        let flat = cat == 3;
        let (mut seen, mut total, mut prev) = (0i32, 0u32, 0u32);
        for k in (0..=last).rev() {
            let at = if flat { k } else { let s = scan[k + plus] as usize; s / w * 10 + s % w };
            let (r, d) = if flat { (a[at + 1] as u32, a[at + 2] as u32) } else { (a[at + 1] as u32, a[at + 10] as u32) };
            let (x, rr, dd) = if flat { (0, 0, 0) } else { (a[at + 11] as u32, a[at + 2] as u32, a[at + 20] as u32) };
            let near1 = |x: &[u8; 64]| { let v = x[k] as u32 * 2; let b = if k > 0 { x[k - 1] as u32 } else { 0 }; let c = if k + 1 < n { x[k + 1] as u32 } else { 0 }; v + b + c };
            let (nl, nt, np, no) = (near1(&near.l), near1(&near.t), near1(&near.p), near1(&near.o));
            let local = r + d;
            let wide = 2 * local + x + rr + dd;
            let kp = k0 * 64 + k as i32;
            let first = (k == last) as i32;
            let kf = kp * 2 + first;
            let h = self.size.place(some([[hash([kf, level(wide), i.bkind as i32]), hash([kf, level(nl), level(nt), 1]), hash([kf, level(np), level(local), 2]), hash([kf, level(nl + nt + np), level(wide), 3]),
                hash([kf, i.qp, level(wide + nl + nt + np), 4]), hash([kf, last as i32, seen.min(12), 5]), hash([k0, first, r.min(15) as i32, d.min(15) as i32, x.min(7) as i32, (k as i32).min(3), 6]),
                hash([kf, i.mode as i32, level(total), level(no), prev.min(6) as i32, 7])], [hash([kf, near.l[k].min(12) as i32, near.t[k].min(12) as i32, 8]), hash([kf, near.p[k].min(12) as i32, level(np - 2 * near.p[k] as u32), 9]), hash([kf, level(sl + st), level(total), 10]), hash([kf, level(sp), level(total), 11]), hash([kf, near.p[k].min(3) as i32, near.l[k].min(3) as i32, near.t[k].min(3) as i32, level(wide).min(6), 12]), hash([kf, level(nl + nt), level(np), level(local), 13]), hash([kf, i.cbp as i32, seen.min(6), 14]), hash([kf, i.what as i32, level(wide), 15])]]));
            let set = cat * 64 + k; let set2 = (cat * 11 + level(wide).min(10) as usize) * 11 + level(nl + nt + np).min(10) as usize;
            let v = l[k].unsigned_abs();
            let mut m = first as u32;
            if first == 0 { m = self.size.bit::<C, AVX>(&mut self.c, &self.t, set, set2, &h, 0, v > 0) as u32 }
            if m > 0 {
                {
                    while m < 14 && self.size.bit::<C, AVX>(&mut self.c, &self.t, set, set2, &h, m as usize, v > m) { m += 1 }
                    if m == 14 {
                        let x = v.wrapping_sub(14);
                        let mut e = 0;
                        while e < 20 && self.c.bit(x.wrapping_add(1) >> (e + 1) > 0, 30000) { e += 1 }
                        m = 13 + (1 << e) + self.c.uniform(x.wrapping_add(1).wrapping_sub(1 << e) & ((1 << e) - 1), 1 << e);
                    }
                };
                { l[k] = if self.c.bit(l[k] < 0, 32768) { -(m as i32) } else { m as i32 } };
                seen += 1;
            } else { l[k] = 0 }
            total += m;
            prev = m;
            a[at] = m.min(200) as u8;
        }
        if C::DECODES { l[last + 1..n].fill(0) }
    }
    /// Headers and other small things, byte after byte. `old` is the last one of its kind.
    pub fn bytes(&mut self, d: &mut [u8], old: &[u8], kind: i32) {
        for k in 0..d.len() {
            let b = |n: usize| if k >= n { d[k - n] as i32 } else { -1 };
            let was = old.get(k).map_or(-1, |v| *v as i32);
            let next = old.get(k + 1).map_or(-1, |v| *v as i32);
            let (p1, p2) = (b(1), b(2));
            let same = (p1 == old.get(k.wrapping_sub(1)).map_or(-1, |v| *v as i32)) as i32;
            let at = k.min(255) as i32;
            let mut x = 1u32;
            for j in 0..8 {
                let q = kind * 512 + if j < 4 { 0 } else { x as i32 };
                let h = [[hash([q]), hash([q, at, was, 1]), hash([q, was, same, 2]), hash([q, p1, 3]), hash([q, p1, p2, 4]), hash([q, at, 5]), hash([q, was, next, p1, 6]), hash([q, at, was, p1, 7])]];
                let p = self.text.place(h);
                let node = if j < 4 { x } else { (x & ((1 << (j - 4)) - 1)) + (1 << (j - 4)) };
                x = x << 1 | self.text.bit::<C, AVX>(&mut self.c, &self.t, (j > 3) as usize, 0, &p, node as usize, d[k] >> (7 - j) & 1 > 0) as u32;
            }
            d[k] = x as u8;
        }
    }
    /// A plain number: how long it is, then its bits.
    pub fn count(&mut self, v: usize, set: i32) -> usize {
        let v = v as u32;
        let mut n = self.bytes_one(32 - v.leading_zeros(), 500 + set).min(32);
        let mut r = 0u32;
        while n > 0 { let k = n.min(16); n -= k; r = ((r as u64) << k) as u32 | self.c.uniform(v >> n & ((1 << k) - 1), 1 << k) }
        r as usize
    }
    fn bytes_one(&mut self, v: u32, kind: i32) -> u32 { let mut d = [v as u8]; self.bytes(&mut d, &[], kind); d[0] as u32 }
}
