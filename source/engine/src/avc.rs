//! H.264 video: takes the entropy coding apart, codes what it says with a better model, and builds the same bytes again.
#![allow(unused_must_use)] // the macro reads or writes, and only one of them needs the value
use crate::{watch, avctab::*, vmodel::*, vlctab::*};

/// Whole numbers in the simple codes of the standard. Reading ignores the value, writing returns it.
pub trait Plain {
    fn bits(&mut self, n: u32, v: u32) -> u32;
    fn num(&mut self, v: u32) -> u32;
    fn signed(&mut self, v: i32) -> i32 { let k = self.num(if v > 0 { 2 * v as u32 - 1 } else { v.unsigned_abs().wrapping_mul(2) }); if k & 1 == 1 { (k / 2 + 1) as i32 } else { -((k / 2) as i32) } }
}
pub struct Bits<'a> { pub d: &'a [u8], pub at: usize }
impl Bits<'_> {
    /// The next 32 bits.
    #[inline(always)]
    fn look(&self) -> u32 {
        let k = self.at >> 3;
        let v = match self.d.get(k..k + 8) { Some(b) => u64::from_be_bytes(b.try_into().unwrap()), None => (0..8).fold(0, |v, j| v << 8 | self.d.get(k + j).copied().unwrap_or(0) as u64) };
        (v << (self.at & 7) >> 32) as u32
    }
    pub fn u(&mut self, n: u32) -> u32 { Plain::bits(self, n, 0) }
    pub fn ue(&mut self) -> u32 { Plain::num(self, 0) }
    pub fn se(&mut self) -> i32 { Plain::signed(self, 0) }
    pub fn over(&self) -> bool { self.at > self.d.len() * 8 }
}

impl Plain for Bits<'_> {
    #[inline(always)]
    fn bits(&mut self, n: u32, _: u32) -> u32 { if n == 0 { return 0 } let v = self.look() >> (32 - n); self.at += n as usize; v }
    #[inline(always)]
    fn num(&mut self, _: u32) -> u32 { let z = self.look().leading_zeros(); self.at += z as usize; if z >= 32 { return u32::MAX } let v = Plain::bits(self, z + 1, 0); v - 1 }
}
#[derive(Default)]
pub struct Pen { pub out: Vec<u8>, hold: u64, n: u32 }
impl Plain for Pen {
    #[inline(always)]
    fn bits(&mut self, n: u32, v: u32) -> u32 { self.hold = self.hold << n | v as u64; self.n += n; while self.n >= 8 { self.n -= 8; self.out.push((self.hold >> self.n) as u8) } v }
    #[inline(always)]
    fn num(&mut self, v: u32) -> u32 { let w = v + 1; let k = 32 - w.leading_zeros(); self.bits(k - 1, 0); self.bits(k, w); v }
}

#[derive(Clone, Debug)]
pub struct Sps { pub id: u32, chroma: u32, separate: bool, depth: [u32; 2], frame_bits: u32, poc: u32, poc_bits: u32, delta_zero: bool, pub w: usize, pub h: usize, frames_only: bool, mbaff: bool, infer8: bool }
#[derive(Clone, Debug)]
pub struct Pps { pub id: u32, sps: u32, cabac: bool, bottom: bool, groups: u32, refs: [u32; 2], wp: bool, wb: u32, qp: i32, deblock: bool, redundant: bool, t8: bool }

fn lists(b: &mut Bits, n: usize) { for k in 0..n { if b.u(1) == 1 { let (mut l, mut x) = (8, 8); for _ in 0..if k < 6 { 16 } else { 64 } { if x != 0 { x = (l + b.se() + 256) & 255 } if x != 0 { l = x } } } } }

pub fn sps(d: &[u8]) -> Option<Sps> {
    let mut b = Bits { d, at: 8 };
    let p = b.u(8); b.u(16);
    let id = b.ue();
    let (mut chroma, mut separate, mut depth) = (1, false, [0, 0]);
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&p) {
        chroma = b.ue();
        if chroma == 3 { separate = b.u(1) == 1 }
        depth = [b.ue(), b.ue()];
        b.u(1);
        if b.u(1) == 1 { lists(&mut b, if chroma == 3 { 12 } else { 8 }) }
    }
    let frame_bits = b.ue().wrapping_add(4);
    let poc = b.ue();
    let (mut poc_bits, mut delta_zero) = (0, false);
    if poc == 0 { poc_bits = b.ue().wrapping_add(4) } else if poc == 1 { delta_zero = b.u(1) == 1; b.se(); b.se(); for _ in 0..b.ue().min(255) { b.se(); } }
    b.ue(); b.u(1);
    let (w, h) = (b.ue().min(4096) as usize + 1, b.ue().min(4096) as usize + 1);
    let frames_only = b.u(1) == 1;
    let mbaff = !frames_only && b.u(1) == 1;
    let infer8 = b.u(1) == 1;
    if b.over() || chroma > 3 || depth[0] > 6 || depth[1] > 6 || frame_bits > 16 || poc_bits > 16 || w * h > 1 << 18 { return None }
    Some(Sps { id, chroma, separate, depth, frame_bits, poc, poc_bits, delta_zero, w, h: h * if frames_only { 1 } else { 2 }, frames_only, mbaff, infer8 })
}
pub fn pps(d: &[u8]) -> Option<Pps> {
    let end = d.len() * 8 - d.last()?.trailing_zeros() as usize - 1;
    let mut b = Bits { d, at: 8 };
    let (id, sid) = (b.ue(), b.ue());
    let (cabac, bottom, groups) = (b.u(1) == 1, b.u(1) == 1, b.ue().wrapping_add(1));
    if groups > 1 { return Some(Pps { id, sps: sid, cabac, bottom, groups, refs: [1; 2], wp: false, wb: 0, qp: 26, deblock: false, redundant: false, t8: false }) }
    let refs = [b.ue().wrapping_add(1), b.ue().wrapping_add(1)];
    let (wp, wb, qp) = (b.u(1) == 1, b.u(2), 26i32.wrapping_add(b.se()));
    b.se(); b.se();
    let (deblock, _, redundant) = (b.u(1) == 1, b.u(1), b.u(1) == 1);
    let t8 = b.at < end && b.u(1) == 1;
    (!b.over() && refs[0] <= 32 && refs[1] <= 32).then_some(Pps { id, sps: sid, cabac, bottom, groups, refs, wp, wb, qp, deblock, redundant, t8 })
}

#[derive(Clone, Debug)]
pub struct Slice { pub first: usize, pub kind: u32, pub field: bool, pub parity: bool, idc: usize, qp: i32, refs: [u32; 2], pub w: usize, pub h: usize, chroma: u32, t8: bool, infer8: bool, pub cabac: bool, pub head: usize, offset: i32 }

/// Reads the header of a slice. The rest starts at bit `head`.
pub fn header(d: &[u8], ss: &[Sps], ps: &[Pps]) -> Option<Slice> {
    let (nal, idc) = (d[0] & 31, d[0] >> 5 & 3);
    let mut b = Bits { d, at: 8 };
    let first = b.ue() as usize;
    let kind = b.ue() % 5;
    let id = b.ue();
    let p = ps.iter().rev().find(|p| p.id == id)?;
    let s = ss.iter().rev().find(|s| s.id == p.sps)?;
    if s.separate || s.chroma == 3 || p.groups > 1 || kind > 2 { return None }
    b.u(s.frame_bits);
    let field = !s.frames_only && b.u(1) == 1;
    let parity = field && b.u(1) == 1;
    if s.mbaff && !field { return None }
    if nal == 5 { b.ue(); }
    if s.poc == 0 { b.u(s.poc_bits); if p.bottom && !field { b.se(); } }
    if s.poc == 1 && !s.delta_zero { b.se(); if p.bottom && !field { b.se(); } }
    if p.redundant { b.ue(); }
    if kind == 1 { b.u(1); }
    let mut refs = p.refs;
    if kind < 2 && b.u(1) == 1 { refs[0] = b.ue().min(99) + 1; if kind == 1 { refs[1] = b.ue().min(99) + 1 } }
    for _ in 0..[1, 2, 0][kind as usize] { if b.u(1) == 1 { for _ in 0..70 { let o = b.ue(); if o >= 3 { break } b.ue(); } } }
    if refs[0] > 32 || refs[1] > 32 { return None }
    if p.wp && kind == 0 || p.wb == 1 && kind == 1 {
        b.ue();
        if s.chroma > 0 { b.ue(); }
        for l in 0..=kind as usize { for _ in 0..refs[l] { if b.u(1) == 1 { b.se(); b.se(); } if s.chroma > 0 && b.u(1) == 1 { for _ in 0..4 { b.se(); } } } }
    }
    if idc > 0 {
        if nal == 5 { b.u(2); } else if b.u(1) == 1 { for _ in 0..70 { let o = b.ue(); if o == 0 { break } b.ue(); if o == 3 { b.ue(); } } }
    }
    let init = if p.cabac && kind != 2 { b.ue().wrapping_add(1) } else { 0 };
    let qp = p.qp.wrapping_add(b.se());
    if p.deblock { if b.ue() != 1 { b.se(); b.se(); } }
    if init > 3 || b.over() || first >= s.w * s.h || !(-40..=51).contains(&qp) { return None }
    if p.cabac { b.at = (b.at + 7) & !7 }
    Some(Slice { first, kind, field, parity, idc: init as usize, qp, refs, w: s.w, h: if field { s.h / 2 } else { s.h }, chroma: s.chroma, t8: p.t8, infer8: s.infer8, cabac: p.cabac, head: b.at, offset: 6 * s.depth[0] as i32 })
}

// ---------------------------------------------------------------- the entropy coder of the standard
pub trait Port {
    const READS: bool;
    fn bin(&mut self, ctx: usize, b: bool) -> bool;
    fn half(&mut self, b: bool) -> bool;
    fn stop(&mut self, b: bool) -> bool;
}
fn start(idc: usize, qp: i32) -> [u8; 1024] {
    std::array::from_fn(|k| { let [m, n] = START[idc][k]; let p = ((m as i32 * qp.clamp(0, 51) >> 4) + n as i32).clamp(1, 126); if p <= 63 { (63 - p) as u8 * 2 } else { (p - 64) as u8 * 2 + 1 } })
}
pub struct Reader<'a> { pub d: &'a [u8], at: usize, low: u64, bits: i32, range: u32, pub state: [u8; 1024] }
impl<'a> Reader<'a> {
    pub fn new(d: &'a [u8], at: usize, s: &Slice) -> Self { Self::with(d, at, start(s.idc, s.qp)) }
    pub fn with(d: &'a [u8], at: usize, state: [u8; 1024]) -> Self { let mut r = Reader { d, at, low: 0, bits: -9, range: 510, state }; r.fill(); r }
    pub fn over(&self) -> bool { self.at > self.d.len() + 8 }
    pub fn restart(&mut self, at: usize) { self.at = at; self.low = 0; self.bits = -9; self.range = 510; self.fill() }
    #[inline(always)]
    fn fill(&mut self) {
        while self.bits < 16 {
            let w = match self.d.get(self.at..self.at + 4) { Some(b) => u32::from_be_bytes(b.try_into().unwrap()), None => (0..4).fold(0, |v, k| v << 8 | self.d.get(self.at + k).copied().unwrap_or(0) as u32) };
            self.low = self.low << 32 | w as u64;
            self.at += 4;
            self.bits += 32;
        }
    }
    /// Bytes used up, after a stop.
    pub fn place(&self) -> usize { (self.at * 8 - self.bits as usize).div_ceil(8) }
}
impl Port for Reader<'_> {
    const READS: bool = true;
    #[inline(always)]
    fn bin(&mut self, ctx: usize, _: bool) -> bool {
        let s = self.state[ctx];
        let low = LOW[(s >> 1) as usize & 63][(self.range >> 6 & 3) as usize] as u32;
        self.range -= low;
        let line = (self.range as u64) << self.bits;
        let bit;
        if self.low < line {
            bit = s & 1;
            if s < 124 { self.state[ctx] = s + 2 }
        } else {
            self.low -= line;
            self.range = low;
            bit = 1 - (s & 1);
            self.state[ctx] = DOWN[(s >> 1) as usize & 63] * 2 | if s < 2 { bit } else { s & 1 };
        }
        let n = self.range.leading_zeros() as i32 - 23;
        self.range <<= n;
        self.bits -= n;
        self.fill();
        bit == 1
    }
    #[inline(always)]
    fn half(&mut self, _: bool) -> bool {
        self.bits -= 1;
        let line = (self.range as u64) << self.bits;
        let b = self.low >= line;
        if b { self.low -= line }
        self.fill();
        b
    }
    fn stop(&mut self, _: bool) -> bool {
        self.range -= 2;
        if self.low >= (self.range as u64) << self.bits { return true }
        if self.range < 256 { self.range <<= 1; self.bits -= 1; self.fill() }
        false
    }
}
pub struct Writer { pub out: Vec<u8>, low: u64, range: u32, queue: i32, full: u32, pub state: [u8; 1024] }
impl Writer {
    pub fn new(s: &Slice) -> Self { Self::with(start(s.idc, s.qp)) }
    pub fn with(state: [u8; 1024]) -> Self { Writer { out: Vec::new(), low: 0, range: 510, queue: -9, full: 0, state } }
    #[inline(always)]
    fn put(&mut self) {
        if self.queue >= 0 {
            let o = (self.low >> (self.queue + 10)) as u32;
            self.low &= (0x400 << self.queue) - 1;
            self.queue -= 8;
            if o & 255 == 255 { self.full += 1 } else {
                let up = o >> 8;
                if let Some(l) = self.out.last_mut() { *l = l.wrapping_add(up as u8) }
                for _ in 0..self.full { self.out.push((up as u8).wrapping_sub(1)) }
                self.full = 0;
                self.out.push(o as u8);
            }
        }
    }
    fn close(&mut self) {
        self.low += self.range as u64;
        self.low = (self.low | 1) << 7; self.queue += 7; self.put();
        self.low <<= 3; self.queue += 3; self.put();
        if self.queue > -8 { let n = -self.queue; self.low <<= n; self.queue = 0; self.put() }
        for _ in 0..self.full { self.out.push(255) }
        (self.full, self.low, self.queue, self.range) = (0, 0, -9, 510);
    }
}
impl Port for Writer {
    const READS: bool = false;
    #[inline(always)]
    fn bin(&mut self, ctx: usize, b: bool) -> bool {
        let s = self.state[ctx];
        let low = LOW[(s >> 1) as usize & 63][(self.range >> 6 & 3) as usize] as u32;
        self.range -= low;
        if (s & 1 == 1) == b { if s < 124 { self.state[ctx] = s + 2 } } else {
            self.low += self.range as u64;
            self.range = low;
            self.state[ctx] = DOWN[(s >> 1) as usize & 63] * 2 | if s < 2 { b as u8 } else { s & 1 };
        }
        let n = self.range.leading_zeros() as i32 - 23;
        self.range <<= n;
        self.low <<= n;
        self.queue += n;
        self.put();
        b
    }
    #[inline(always)]
    fn half(&mut self, b: bool) -> bool { self.low <<= 1; if b { self.low += self.range as u64 } self.queue += 1; self.put(); b }
    fn stop(&mut self, b: bool) -> bool {
        self.range -= 2;
        if b { self.close() } else if self.range < 256 { self.range <<= 1; self.low <<= 1; self.queue += 1; self.put() }
        b
    }
}

// ---------------------------------------------------------------- what a macroblock says, as bins
fn intra_type<P: Port>(p: &mut P, v: u32, base: usize, first: usize, own: bool) -> u32 {
    if !p.bin(base + first, v != 0) { return 0 }
    if p.stop(v == 25) { return 25 }
    let (b, i) = (if own { base + 2 } else { base }, own as usize);
    let v = v.wrapping_sub(1);
    let mut r = 1 + 12 * p.bin(b + 1, v >= 12) as u32;
    let c = v / 4 % 3;
    if p.bin(b + 2, c > 0) { r += 4 + 4 * p.bin(b + 2 + i, c > 1) as u32 }
    r += 2 * p.bin(b + 3 + i, v & 2 > 0) as u32;
    r + p.bin(b + 3 + 2 * i, v & 1 > 0) as u32
}
fn p_type<P: Port>(p: &mut P, v: u32) -> u32 {
    if p.bin(14, v >= 5) { return 5 + intra_type(p, v.wrapping_sub(5), 17, 0, false) }
    if p.bin(15, v == 1 || v == 2) { 2 - p.bin(17, v == 1) as u32 } else { 3 * p.bin(16, v == 3) as u32 }
}
fn b_type<P: Port>(p: &mut P, v: u32, ctx: usize) -> u32 {
    if !p.bin(27 + ctx, v > 0) { return 0 }
    if !p.bin(30, v > 2) { return 1 + p.bin(32, v == 2) as u32 }
    let code = match v { 0..=2 => 0, 3..=10 => v - 3, 11 => 14, 22 => 15, 23.. => 13, _ => (v + 4) >> 1 };
    let mut r = 0;
    for k in 0..4 { r = r << 1 | p.bin(if k == 0 { 31 } else { 32 }, code >> (3 - k) & 1 > 0) as u32 }
    match r { 0..=7 => r + 3, 13 => 23 + intra_type(p, v.wrapping_sub(23), 32, 0, false), 14 => 11, 15 => 22, _ => (r << 1 | p.bin(32, (v + 4) & 1 > 0) as u32) - 4 }
}
fn sub_p<P: Port>(p: &mut P, v: u32) -> u32 { if p.bin(21, v == 0) { 0 } else if !p.bin(22, v > 1) { 1 } else if p.bin(23, v == 2) { 2 } else { 3 } }
fn sub_b<P: Port>(p: &mut P, v: u32) -> u32 {
    if !p.bin(36, v > 0) { return 0 }
    if !p.bin(37, v > 2) { return 1 + p.bin(39, v == 2) as u32 }
    let mut r = 3;
    if p.bin(38, v > 6) { if p.bin(39, v > 10) { return 11 + p.bin(39, v == 12) as u32 } r = 7 }
    let w = v.wrapping_sub(r);
    r += 2 * p.bin(39, w & 2 > 0) as u32;
    r + p.bin(39, w & 1 > 0) as u32
}
fn reference<P: Port>(p: &mut P, v: u32, mut ctx: usize) -> u32 { let mut r = 0; while r < 33 && p.bin(54 + ctx, v > r) { r += 1; ctx = (ctx >> 2) + 4 } r }
fn motion<P: Port>(p: &mut P, v: i32, base: usize, sum: u32) -> i32 {
    let a = v.unsigned_abs();
    if !p.bin(base + (sum > 2) as usize + (sum > 32) as usize, a > 0) { return 0 }
    let (mut r, mut c) = (1, base + 3);
    while r < 9 && p.bin(c, a > r) { if r < 4 { c += 1 } r += 1 }
    if r >= 9 { r += golomb(p, a.wrapping_sub(9), 3) }
    if p.half(v < 0) { -(r as i32) } else { r as i32 }
}
#[inline(always)]
pub fn golomb<P: Port>(p: &mut P, mut v: u32, mut k: u32) -> u32 {
    let mut r = 0u32;
    while k < 26 && p.half(v >= 1 << k) { r += 1 << k; v = v.wrapping_sub(1 << k); k += 1 }
    while k > 0 { k -= 1; r += (p.half(v >> k & 1 > 0) as u32) << k }
    r
}
fn delta<P: Port>(p: &mut P, v: i32, last: bool) -> i32 {
    let m = if v > 0 { 2 * v as u32 - 1 } else { (-2 * v) as u32 };
    let (mut r, mut c) = (0, last as usize);
    while r < 200 && p.bin(60 + c, m > r) { r += 1; c = 2 + (c >> 1) }
    if r & 1 == 1 { (r / 2 + 1) as i32 } else { -((r / 2) as i32) }
}
const SIG: [[usize; 6]; 2] = [[105, 120, 134, 149, 152, 402], [277, 292, 306, 321, 324, 436]];
const LST: [[usize; 6]; 2] = [[166, 181, 195, 210, 213, 417], [338, 353, 367, 382, 385, 451]];
const ABS: [usize; 6] = [227, 237, 247, 257, 266, 426];
/// The numbers of one block that is not empty, in the order of their frequency.
fn block<P: Port>(p: &mut P, cat: usize, n: usize, field: usize, l: &mut [i32; 64]) {
    let end = 63 - l[..n].iter().rev().position(|v| *v != 0).map_or(63, |z| 64 - n + z);
    let (sb, lb) = (SIG[field][cat], LST[field][cat]);
    let (mut list, mut m, mut i) = ([0u8; 64], 0, 0);
    let half = if n == 8 { 2 } else { 1 };
    while i < n - 1 {
        let (a, b) = match cat { 3 => ((i / half).min(2), (i / half).min(2)), 5 => (PLACE[field][i] as usize, LAST[i] as usize), _ => (i, i) };
        if p.bin(sb + a, l[i] != 0) { list[m] = i as u8; m += 1; if p.bin(lb + b, i == end) { break } } else { l[i] = 0 }
        i += 1;
    }
    if i == n - 1 { list[m] = i as u8; m += 1 } else { l[i + 1..n].fill(0) }
    let (mut one, mut more) = (0, 0);
    let top = 4 - (cat == 3) as usize;
    for k in (0..m).rev() {
        let i = list[k] as usize;
        let a = l[i].unsigned_abs();
        let mut r = 1;
        if p.bin(ABS[cat] + if more > 0 { 0 } else { (1 + one).min(4) }, a > 1) {
            let c = ABS[cat] + 5 + more.min(top);
            r = 2;
            while r < 15 && p.bin(c, a > r) { r += 1 }
            if r == 15 { r += golomb(p, a.wrapping_sub(15), 0) }
            more += 1;
        } else { one += 1 }
        l[i] = if p.half(l[i] < 0) { -(r as i32) } else { r as i32 };
    }
}

// ---------------------------------------------------------------- pictures
pub const I4: u8 = 1; pub const I8: u8 = 2; pub const I16: u8 = 3; pub const PCM: u8 = 4; pub const INTER: u8 = 5; pub const SKIP: u8 = 6; pub const DIRECT: u8 = 7;
#[derive(Clone, Copy, Default)]
pub struct Mb { pub kind: u8, pub cbp: u8, pub t8: bool, pub cmode: u8, pub qp: i8, pub what: u8, pub cbf: u64, pub tc: [u8; 32], pub mvd: [[[u8; 2]; 16]; 2], pub refs: [[i8; 4]; 2], pub modes: [u8; 16], pub mv: [[[i16; 2]; 16]; 2], pub real: [[i8; 4]; 2] }
fn was_sum(m: &Mb, l: usize, o: usize, c: usize) -> u32 { m.mvd[l][o][c] as u32 }
impl Mb { #[inline(always)] fn mb_moves(&self) -> bool { self.kind >= INTER }
    fn intra(&self) -> bool { (I4..=PCM).contains(&self.kind) } }
pub const ROOM: usize = 512; // numbers per macroblock: 16 luma blocks, then 8 of each colour
#[derive(Default)]
pub struct Pic { pub mbs: Vec<Mb>, pub lv: Vec<u8> }
/// The picture in progress, and the two before it.
#[derive(Default)]
pub struct Pics { pub p: [Pic; 3], shape: (usize, usize) }
impl Pics {
    pub fn next(&mut self, s: &Slice) {
        if s.first > 0 && self.shape == (s.w, s.h) { return }
        self.p.rotate_right(1);
        let n = s.w * s.h;
        if self.shape != (s.w, s.h) { self.shape = (s.w, s.h); for p in &mut self.p { *p = Pic { mbs: vec![Mb::default(); n], lv: vec![0; n * ROOM] } } }
        self.p[0].mbs.fill(Mb::default());
    }
}
/// Position of the k-th 4x4 block, as y * 4 + x.
const BLOCK: [usize; 16] = [0, 1, 4, 5, 2, 3, 6, 7, 8, 9, 12, 13, 10, 11, 14, 15];
/// Uses of the lists in B macroblocks 1..=21: 1 first list, 2 second, 3 both.
const USES: [[u8; 2]; 9] = [[1, 1], [2, 2], [1, 2], [2, 1], [1, 3], [2, 3], [3, 1], [3, 2], [3, 3]];
const SUBS: [(u8, u8); 13] = [(0, 0), (1, 0), (2, 0), (3, 0), (1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (3, 2), (1, 3), (2, 3), (3, 3)];

pub struct Walk<'a, M: Model, const READ: bool, const WRITE: bool> { pub r: Reader<'a>, pub w: Writer, pub b: Bits<'a>, pub p: Pen, pub m: &'a mut M, pub s: &'a Slice, pub pics: &'a mut Pics }

macro_rules! el {
    ($s:ident, $v:ident, $m:expr, |$p:ident| $f:expr, |$b:ident| $g:expr) => {{
        #[allow(unused_assignments, unused_mut, unused_must_use)]
        let mut $v = Default::default();
        if false { $v = $m; }
        if READ { if $s.s.cabac { let $p = &mut $s.r; $v = $f; } else { let $b = &mut $s.b; $v = $g; } }
        $v = $m;
        if WRITE { if $s.s.cabac { let $p = &mut $s.w; $f; } else { let $b = &mut $s.p; $g; } }
        $v
    }};
}

impl<M: Model, const READ: bool, const WRITE: bool> Walk<'_, M, READ, WRITE> {
    /// Goes through the whole slice. For reading: where it ended.
    pub fn run(&mut self) -> Option<usize> {
        let s = self.s;
        let (w, total) = (s.w, s.w * s.h);
        let (mut at, mut qp, mut dqp) = (s.first, s.qp, false);
        let (mut run, mut runs) = (-1i64, 0u32);
        // the last bit that is set ends the slice
        let stop = if READ && !s.cabac { let d = self.b.d; let k = d.iter().rposition(|b| *b > 0)?; k * 8 + 7 - d[k].trailing_zeros() as usize } else { 0 };
        loop {
            if at >= total { return None }
            let left = at % w > 0 && at > s.first;
            let up = at >= s.first + w;
            let a = if left { self.pics.p[0].mbs[at - 1] } else { Mb::default() };
            let b = if up { self.pics.p[0].mbs[at - w] } else { Mb::default() };
            let old = self.pics.p[if s.field { 2 } else { 1 }].mbs[at];
            let mut mb = Mb { qp: qp as i8, ..Mb::default() };
            self.pics.p[0].lv[at * ROOM..(at + 1) * ROOM].fill(0);
            let paid = if M::REAL && watch::on() { self.m.bits() } else { 0.0 };
            let isb = s.kind == 1;
            let mut skipped = false;
            if s.kind < 2 {
                let ctx = (left && a.kind != SKIP) as usize + (up && b.kind != SKIP) as usize + if isb { 24 } else { 11 };
                if !s.cabac {
                    if READ {
                        if run < 0 { run = Plain::num(&mut self.b, 0) as i64; if run > (total - at) as i64 { return None } }
                        skipped = run > 0;
                        run -= 1;
                    }
                    skipped = self.m.flag(H_SKIP + isb as usize, [a.kind as i32 * 16 + b.kind as i32, old.kind as i32, (a.cbp > 0) as i32 * 2 + (b.cbp > 0) as i32, old.cbp as i32], skipped);
                    if WRITE { if skipped { runs += 1 } else { self.p.num(runs); runs = 0 } }
                } else { skipped = el!(self, v, self.m.flag(H_SKIP + isb as usize, [a.kind as i32 * 16 + b.kind as i32, old.kind as i32, (a.cbp > 0) as i32 * 2 + (b.cbp > 0) as i32, old.cbp as i32], v), |p| p.bin(ctx, v), |b| { let _ = b; v }); }
            }
            if skipped {
                mb.kind = SKIP;
                mb.refs = [[if isb { -2 } else { 0 }; 4]; 2];
                self.guess(at, &mut mb, isb);
                dqp = false;
            } else {
                let near = [a.what as i32 * 64 + b.what as i32, old.what as i32, a.cbp as i32 * 64 + b.cbp as i32, a.kind as i32 * 16 + b.kind as i32];
                let what: u32 = if s.kind == 2 {
                    let c = (left && !matches!(a.kind, I4 | I8)) as usize + (up && !matches!(b.kind, I4 | I8)) as usize;
                    el!(self, v, self.m.number(H_TYPE, near, v), |p| intra_type(p, v, 3, c, true), |b| b.num(v)) + 32
                } else if !isb {
                    let v = el!(self, v, self.m.number(H_TYPE + 1, near, v), |p| p_type(p, v), |b| b.num(v));
                    if v >= 5 { v + 27 } else { v }
                } else {
                    let c = (left && !matches!(a.kind, SKIP | DIRECT)) as usize + (up && !matches!(b.kind, SKIP | DIRECT)) as usize;
                    let v = el!(self, v, self.m.number(H_TYPE + 2, near, v), |p| b_type(p, v, c), |b| b.num(v));
                    if v >= 23 { v + 9 } else { v }
                };
                mb.what = what as u8;
                if what > 57 { return None }
                if what == 57 {
                    // plain numbers without compression
                    let n = 256 + [0, 128, 256][s.chroma as usize];
                    if s.offset > 0 { return None }
                    let mut raw = vec![0u8; n];
                    if !s.cabac {
                        if READ { let at = self.b.at.div_ceil(8); raw.copy_from_slice(self.b.d.get(at..at + n)?); self.b.at = (at + n) * 8 }
                        self.m.plain(&mut raw);
                        if WRITE { if self.p.n > 0 { let n = 8 - self.p.n; self.p.bits(n, 0); } self.p.out.extend_from_slice(&raw) }
                        mb.tc = [16; 32];
                    } else {
                    if READ { let at = self.r.place(); raw.copy_from_slice(self.r.d.get(at..at + n)?); self.r.restart(at + n) }
                    self.m.plain(&mut raw);
                    if WRITE { self.w.out.extend_from_slice(&raw) } }
                    (mb.kind, mb.cbp, mb.cbf) = (PCM, 0x2F, u64::MAX);
                    dqp = false;
                } else {
                    self.macroblock(at, &a, &b, left, up, &old, &mut mb, what, &mut qp, &mut dqp)?;
                }
            }
            self.pics.p[0].mbs[at] = mb;
            if M::REAL && watch::on() { self.show(at, paid) }
            if READ && self.r.at > self.r.d.len() + 8 { return None }
            if !s.cabac {
                if READ && self.b.at > stop { return None }
                let end = self.m.flag(H_END, [(at + 1 == total) as i32, 0, 0, 0], READ && run <= 0 && self.b.at >= stop);
                at += 1;
                if end { if WRITE { if runs > 0 { self.p.num(runs); } self.p.bits(1, 1); if self.p.n > 0 { let n = 8 - self.p.n; self.p.bits(n, 0); } } return Some(stop / 8 + 1) }
                continue;
            }
            let end = el!(self, v, self.m.flag(H_END, [(at + 1 == total) as i32, 0, 0, 0], v), |p| p.stop(v), |b| { let _ = b; v });
            at += 1;
            if end { return Some(if READ { self.r.place() } else { 0 }) }
        }
    }

    /// For the window: how much detail the parts of a macroblock have and how they move, and what the ones around let expect.
    #[inline(never)]
    fn show(&self, at: usize, paid: f64) {
        let (s, w) = (self.s, self.s.w);
        let (x, y) = (at % w, at / w);
        let (now, old) = (&self.pics.p[0], &self.pics.p[if s.field { 2 } else { 1 }]);
        let light = |p: &Pic, m: usize, o: usize| { let n: u32 = p.lv[m * ROOM + o * 16..m * ROOM + o * 16 + 16].iter().map(|v| *v as u32).sum(); ((1 + n) as f32).log2() * 32.0 };
        let mb = &now.mbs[at];
        let moves = |m: &Mb, o: usize| if m.mb_moves() { let l = (m.real[0][(o >> 3) * 2 + (o >> 1 & 1)] < 0) as usize; [m.mv[l][o][0] as f32, m.mv[l][o][1] as f32] } else { [0.0; 2] };
        let bits = (self.m.bits() - paid) / 16.0;
        let l = (mb.real[0][0] < 0) as usize;
        let go = if mb.mb_moves() { self.around(at, mb, l, mb.real[l][0], 0, 4, 0, 0).1 } else { [0; 2] };
        for o in 0..16 {
            let k = BLOCK.iter().position(|b| *b == o).unwrap_or(0);
            let (real, then) = (light(now, at, k), light(old, at, k));
            let left = if x > 0 && at > s.first { light(now, at - 1, k) } else { then };
            let up = if at >= s.first + w { light(now, at - w, k) } else { then };
            let guess = if s.kind == 2 { (left + up) * 0.5 } else { (left + up + then * 2.0) * 0.25 };
            let v = moves(mb, o);
            watch::cell(x * 4 + (o & 3), y * 4 + (o >> 2), watch::tint(real, v[0], v[1]), watch::tint(guess, go[0] as f32, go[1] as f32), [real, guess], bits);
            if o == 0 && watch::wants_part(x * 4, y * 4, 4) { watch::look(x * 16, y * 16, guess, real, bits * 16.0, &[(0, -1), (1, 0), (0, 0)], &if s.kind == 2 { [0.5, 0.5, 0.0] } else { [0.25, 0.25, 0.5] }, &[left, up, then]) }
        }
        if x + 1 == w { watch::row(y * 4, y * 4 + 4) }
    }

    /// The motion of the parts around this one (left, above, right above), and what the standard expects from them.
    fn around(&self, at: usize, mb: &Mb, l: usize, r: i8, o: usize, sw: usize, shape: u32, part: usize) -> ([[i16; 2]; 5], [i16; 2]) {
        let s = self.s;
        let (x, y, w) = (o & 3, o >> 2, s.w);
        let mbs = &self.pics.p[0].mbs;
        let get = |m: &Mb, o: usize| { let r = m.real[l][(o >> 3) * 2 + (o >> 1 & 1)]; if m.mb_moves() && r >= 0 { (r, m.mv[l][o]) } else { (-1, [0; 2]) } };
        let (col, up) = (at % w, at >= s.first + w);
        let a = if x > 0 { get(mb, o - 1) } else if col > 0 && at > s.first { get(&mbs[at - 1], o + 3) } else { (-2, [0; 2]) };
        let b = if y > 0 { get(mb, o - 4) } else if up { get(&mbs[at - w], o + 12) } else { (-2, [0; 2]) };
        const ORDER: [u8; 16] = [0, 1, 4, 5, 2, 3, 6, 7, 8, 9, 12, 13, 10, 11, 14, 15];
        let mut c = if y > 0 { if x + sw < 4 && ORDER[o - 4 + sw] < ORDER[o] { get(mb, o - 4 + sw) } else { (-2, [0; 2]) } }
            else if x + sw < 4 { if up { get(&mbs[at - w], 12 + x + sw) } else { (-2, [0; 2]) } }
            else if col + 1 < w && at + 1 >= s.first + w { get(&mbs[at - w + 1], 12) } else { (-2, [0; 2]) };
        if c.0 == -2 {
            c = if x > 0 && y > 0 { get(mb, o - 5) } else if y > 0 { if col > 0 && at > s.first { get(&mbs[at - 1], o - 1) } else { c } } else if x > 0 { if up { get(&mbs[at - w], 11 + x) } else { c } }
                else if col > 0 && at > s.first + w { get(&mbs[at - w - 1], 15) } else { c };
        }
        let near = [a.1, b.1, c.1, [0; 2], [0; 2]];
        if shape == 1 { if part == 0 && b.0 == r { return (near, b.1) } if part == 2 && a.0 == r { return (near, a.1) } }
        if shape == 2 { if part == 0 && a.0 == r { return (near, a.1) } if part == 1 && c.0 == r { return (near, c.1) } }
        if b.0 == -2 && c.0 == -2 { return (near, a.1) }
        let same = [a, b, c].iter().filter(|n| n.0 == r).count();
        if same == 1 { return (near, [a, b, c].iter().find(|n| n.0 == r).unwrap().1) }
        let mid = |k: usize| { let (a, b, c) = (a.1[k], b.1[k], c.1[k]); a.max(b).min(a.min(b).max(c)) };
        (near, [mid(0), mid(1)])
    }
    /// Motion that is not written: skipped and direct macroblocks. Close to the standard, which is enough for predictions.
    fn guess(&self, at: usize, mb: &mut Mb, isb: bool) {
        let s = self.s;
        let w = s.w;
        let mbs = &self.pics.p[0].mbs;
        let (l, u) = (at % w > 0 && at > s.first, at >= s.first + w);
        if !isb {
            mb.real = [[0; 4], [-1; 4]];
            if !l || !u { return }
            let (a, b) = (&mbs[at - 1], &mbs[at - w]);
            if a.real[0][1] == 0 && a.mb_moves() && a.mv[0][3] == [0; 2] || b.real[0][2] == 0 && b.mb_moves() && b.mv[0][12] == [0; 2] { return }
            let g = self.around(at, mb, 0, 0, 0, 4, 0, 0).1;
            mb.mv[0] = [g; 16];
            return;
        }
        let ur = if at % w + 1 < w && at + 1 >= s.first + w { Some((at - w + 1, 2)) } else if l && at > s.first + w { Some((at - w - 1, 3)) } else { None };
        for k in 0..2 {
            let get = |m: usize, q: usize| if mbs[m].mb_moves() { mbs[m].real[k][q] } else { -1 };
            let r = [l.then(|| get(at - 1, 1)), u.then(|| get(at - w, 2)), ur.map(|p| get(p.0, p.1))].into_iter().flatten().filter(|r| *r >= 0).min().unwrap_or(-1);
            mb.real[k] = [r; 4];
            if r >= 0 { let g = self.around(at, mb, k, r, 0, 4, 0, 0).1; mb.mv[k] = [g; 16] }
        }
        if mb.real[0][0] < 0 && mb.real[1][0] < 0 { mb.real = [[0; 4]; 2] }
    }

    fn macroblock(&mut self, at: usize, a: &Mb, b: &Mb, left: bool, up: bool, old: &Mb, mb: &mut Mb, what: u32, qp: &mut i32, dqp: &mut bool) -> Option<()> {
        let s = self.s;
        let isb = s.kind == 1;
        let t8ctx = 399 + a.t8 as usize + b.t8 as usize;
        let mut may8 = s.t8;
        if what >= 32 {
            mb.kind = if what == 32 { I4 } else { I16 };
            if what == 32 {
                if s.t8 { mb.t8 = el!(self, v, self.m.flag(H_T8, [a.t8 as i32 * 2 + b.t8 as i32, old.t8 as i32, a.kind as i32 * 16 + b.kind as i32, 0], v), |p| p.bin(t8ctx, v), |b| b.bits(1, v as u32) > 0); if mb.t8 { mb.kind = I8 } }
                let step = if mb.t8 { 4 } else { 1 };
                for k in (0..16).step_by(step) {
                    let o = BLOCK[k];
                    let l = if o & 3 > 0 { mb.modes[o - 1] } else { a.modes[o + 3] };
                    let t = if o > 3 { mb.modes[o - 4] } else { b.modes[o + 12] };
                    // 0: as expected, otherwise 1 + the rest
                    let (l, t) = (if l == 0 { if o & 3 > 0 || left { 3 } else { 0 } } else { l } as i32, if t == 0 { if o > 3 || up { 3 } else { 0 } } else { t } as i32);
                    let q = if l == 0 || t == 0 { 2 } else { l.min(t) - 1 } as u32;
                    let x = if o > 3 && o & 3 > 0 { mb.modes[o - 5] } else if o & 3 > 0 { b.modes[o + 11] } else if o > 3 { a.modes[o - 1] } else { 0 } as i32;
                    let v: u32 = el!(self, v, self.m.mode(mb.t8 as usize, [l, t, old.modes[o] as i32, x, q as i32, o as i32], v), |p| if p.bin(68, v == 0) { 0 } else { let w = v.wrapping_sub(1); 1 + p.bin(69, w & 1 > 0) as u32 + 2 * p.bin(69, w & 2 > 0) as u32 + 4 * p.bin(69, w & 4 > 0) as u32 }, |b| if b.bits(1, (v == 0) as u32) > 0 { 0 } else { 1 + b.bits(3, v.wrapping_sub(1)) });
                    let v = if v == 0 { q } else if v <= q { v - 1 } else { v } as u8 + 1;
                    mb.modes[o] = v;
                    if mb.t8 { mb.modes[o + 1] = v; mb.modes[o + 4] = v; mb.modes[o + 5] = v }
                }
            }
            may8 = false;
            if s.chroma > 0 {
                let c = 64 + (a.cmode > 0) as usize + (b.cmode > 0) as usize;
                let v: u32 = el!(self, v, self.m.number(H_CMODE, [a.cmode as i32 * 4 + b.cmode as i32, old.cmode as i32, mb.modes[0] as i32 + mb.kind as i32 * 16, mb.modes[15] as i32], v), |p| if !p.bin(c, v > 0) { 0 } else if !p.bin(67, v > 1) { 1 } else { 2 + p.bin(67, v > 2) as u32 }, |b| b.num(v));
                mb.cmode = v as u8;
            }
        } else if isb && what == 0 {
            mb.kind = DIRECT;
            mb.refs = [[-2; 4]; 2];
            self.guess(at, mb, true);
            may8 &= s.infer8;
        } else {
            mb.kind = INTER;
            // Which parts there are: for every 8x8 block the lists it uses, and how it is divided.
            let mut parts = [(0u8, 0u8); 4];
            let mut shape = 0; // 0 whole, 1 two halves above each other, 2 side by side, 3 four
            if if isb { what == 22 } else { what > 2 } {
                shape = 3;
                for k in 0..4 {
                    let v: u32 = el!(self, v, self.m.number(H_SUB + isb as usize, [if k > 0 { parts[k - 1].0 as i32 * 4 + parts[k - 1].1 as i32 } else { -1 }, a.what as i32, b.what as i32, old.what as i32], v), |p| if isb { sub_b(p, v) } else { sub_p(p, v) }, |b| b.num(v));
                    if v > if isb { 12 } else { 3 } { return None }
                    parts[k] = if isb { SUBS[v.min(12) as usize] } else { (1, v as u8) };
                    if parts[k].1 > 0 || parts[k].0 == 0 && !s.infer8 { may8 = false }
                }
            } else if !isb {
                shape = what;
                parts = [(1, 0); 4];
            } else if what < 4 { parts = [(what as u8, 0); 4] } else {
                shape = 1 + (what - 4) % 2;
                let u = USES[(what as usize - 4) / 2];
                for k in 0..4 { parts[k].0 = u[if shape == 1 { k / 2 } else { k % 2 }] }
            }
            let firsts: &[usize] = [&[0][..], &[0, 2], &[0, 1], &[0, 1, 2, 3]][shape as usize];
            for l in 0..2 {
                mb.refs[l] = std::array::from_fn(|k| if parts[k].0 == 0 { -2 } else if parts[k].0 >> l & 1 == 0 { -1 } else { 0 });
                if l == 1 && !isb { mb.refs[1] = [-1; 4]; break }
                if s.refs[l] < 2 || !isb && what == 4 { continue }
                for &k in firsts {
                    if parts[k].0 >> l & 1 == 0 { continue }
                    let ra = if k & 1 > 0 { mb.refs[l][k - 1] } else if left { a.refs[l][k + 1] } else { 0 };
                    let rb = if k > 1 { mb.refs[l][k - 2] } else if up { b.refs[l][k + 2] } else { 0 };
                    let v: u32 = el!(self, v, self.m.number(H_REF + l, [ra as i32 * 64 + rb as i32, old.refs[l][k] as i32, ra as i32, rb as i32], v), |p| reference(p, v, (ra > 0) as usize + 2 * (rb > 0) as usize), |b| if s.refs[l] == 2 { 1 - b.bits(1, 1 - (v & 1)) } else { b.num(v) });
                    if v > 31 { return None }
                    for j in 0..4 { if j == k || shape == 0 || shape == 1 && j / 2 == k / 2 || shape == 2 && j % 2 == k % 2 { mb.refs[l][j] = v as i8 } }
                }
            }
            mb.real = mb.refs;
            if mb.refs[0].contains(&-2) { self.guess(at, mb, true); for l in 0..2 { for k in 0..4 { if mb.refs[l][k] != -2 { mb.real[l][k] = mb.refs[l][k]; for j in [0, 1, 4, 5] { mb.mv[l][(k >> 1) * 8 + (k & 1) * 2 + j] = [0; 2] } } } } }
            for l in 0..=isb as usize {
                for &k in firsts {
                    if parts[k].0 >> l & 1 == 0 { continue }
                    let (w8, h8) = [(4, 4), (4, 2), (2, 4), (2, 2)][shape as usize];
                    let (sw, sh) = [(w8, h8), (2, 1), (1, 2), (1, 1)][if shape == 3 { parts[k].1 as usize } else { 0 }];
                    let o = (k >> 1) * 8 + (k & 1) * 2;
                    for y in (0..h8).step_by(sh) { for x in (0..w8).step_by(sw) {
                        let o = o + y * 4 + x;
                        let ma = if o & 3 > 0 { mb.mvd[l][o - 1] } else { a.mvd[l][o + 3] };
                        let mt = if o > 3 { mb.mvd[l][o - 4] } else { b.mvd[l][o + 12] };
                        let (mut near, guess) = self.around(at, mb, l, mb.refs[l][k], o, sw, shape, k);
                        let one = old.real[l][k];
                        near[3] = if one >= 0 { old.mv[l][o] } else if old.real[1 - l][k] >= 0 { let m = old.mv[1 - l][o]; [-m[0], -m[1]] } else { guess };
                        near[4] = if l == 1 && parts[k].0 == 3 { let m = mb.mv[0][o]; [-m[0], -m[1]] } else if o & 3 > 0 && k & 1 > 0 { mb.mv[l][o - 1] } else if o > 3 { mb.mv[l][o - 4] } else { guess };
                        let mut d = [0i32; 2];
                        for c in 0..2 {
                            let sum = ma[c] as u32 + mt[c] as u32;
                            let to: [i32; 5] = std::array::from_fn(|k| near[k][c] as i32 - guess[c] as i32);
                            let extra = [level(sum) * 32 + shape as i32 * 4 + c as i32 * 2 + isb as i32, if c == 1 { (near.iter().take(4).position(|n| n[0] as i32 - guess[0] as i32 == d[0]).map_or(9, |p| p as i32)) * 32 + d[0].abs().min(15) } else { -1 }, mb.refs[l][k] as i32 * 16 + (sw * 4 + sh) as i32, level(was_sum(old, l, o, c))];
                            d[c] = el!(self, v, self.m.vector(c, to, extra, v), |p| motion(p, v, [40, 47][c], sum), |b| b.signed(v));
                        }
                        let real = [guess[0].wrapping_add(d[0] as i16), guess[1].wrapping_add(d[1] as i16)];
                        for j in 0..sh { for i in 0..sw { mb.mv[l][o + j * 4 + i] = real } }
                        let q = [d[0].unsigned_abs().min(127) as u8, d[1].unsigned_abs().min(127) as u8];
                        for j in 0..sh { for i in 0..sw { mb.mvd[l][o + j * 4 + i] = q } }
                    } }
                }
            }
        }
        if mb.kind == I16 { mb.cbp = (((what - 33) / 4 % 3) << 4) as u8 | if what >= 45 { 15 } else { 0 } } else {
            let mut cbp = 0u32;
            let inter = !mb.intra() as usize;
            let given = if READ && !s.cabac { let k = Plain::num(&mut self.b, 0) as usize; if s.chroma > 0 { *CBP[inter].get(k)? } else { *CBP_GREY[inter].get(k)? } } else { 0 } as u32;
            for k in 0..4 {
                let l = if k & 1 > 0 { cbp >> (k - 1) & 1 == 0 } else { left && a.cbp >> (k + 1) & 1 == 0 };
                let t = if k > 1 { cbp >> (k - 2) & 1 == 0 } else { up && b.cbp >> (k + 2) & 1 == 0 };
                let ctx = 73 + l as usize + 2 * t as usize;
                let o = (k >> 1) * 8 + (k & 1) * 2;
                let bits = |m: &Mb, p: [usize; 2]| (m.cbf >> p[0] & 1) as i32 + (m.cbf >> p[1] & 1) as i32;
                let na = if k & 1 > 0 { 3 } else { bits(a, [o + 3, o + 7]) };
                let nb = if k > 1 { 3 } else { bits(b, [o + 12, o + 13]) };
                let was = bits(old, [o, o + 1]) + bits(old, [o + 4, o + 5]);
                let base = k as i32 + 4 * (cbp as i32 & 15) + 64 * mb.kind as i32;
                let near = [base * 4 + l as i32 + 2 * t as i32, base * 16 + na * 4 + nb, base * 256 + was * 32 + (old.cbp & 15) as i32, base * 64 + *qp];
                cbp |= (el!(self, v, self.m.flag(H_CBP, near, v), |p| p.bin(ctx, v), |b| { let _ = b; given >> k & 1 > 0 }) as u32) << k;
            }
            if s.chroma > 0 {
                let (l, t) = (a.cbp >> 4, b.cbp >> 4);
                let c = 77 + (l > 0) as usize + 2 * (t > 0) as usize;
                let d = 81 + (l == 2) as usize + 2 * (t == 2) as usize;
                let near = [(l * 4 + t) as i32 * 16 + cbp as i32, (old.cbp >> 4) as i32 * 16 + (l * 4 + t) as i32, mb.kind as i32 * 64 + *qp, (old.cbp >> 4) as i32 * 16 + cbp as i32];
                cbp |= el!(self, v, self.m.number(H_CCBP, near, v), |p| if !p.bin(c, v > 0) { 0 } else { 1 + p.bin(d, v > 1) as u32 }, |b| { let _ = b; given >> 4 }) << 4;
            }
            if WRITE && !s.cabac { let t: &[u8] = if s.chroma > 0 { &CBP[inter] } else { &CBP_GREY[inter] }; self.p.num(t.iter().position(|c| *c as u32 == cbp)? as u32); }
            mb.cbp = cbp as u8;
            if may8 && cbp & 15 > 0 { mb.t8 = el!(self, v, self.m.flag(H_T8 + 1, [a.t8 as i32 * 2 + b.t8 as i32, old.t8 as i32 * 64 + cbp as i32, a.kind as i32 * 16 + b.kind as i32, what as i32], v), |p| p.bin(t8ctx, v), |b| b.bits(1, v as u32) > 0) }
        }
        if mb.cbp == 0 && mb.kind != I16 { *dqp = false; return Some(()) }
        let last = *dqp;
        let (qa, qb) = (if left { a.qp as i32 - *qp } else { 0 }, if up { b.qp as i32 - *qp } else { 0 });
        let v: i32 = el!(self, v, self.m.vector(2, [qa, qb, old.qp as i32 - *qp, 0, 0], [last as i32, mb.kind as i32 * 64 + mb.cbp as i32, qa + qb, at as i32 & 0], v), |p| delta(p, v, last), |b| b.signed(v));
        *dqp = v != 0;
        let range = 52 + s.offset;
        *qp = (*qp + v + 2 * range + s.offset).rem_euclid(range) - s.offset;
        mb.qp = *qp as i8;
        self.blocks(at, a, b, left, up, old, mb)
    }

    fn blocks(&mut self, at: usize, a: &Mb, b: &Mb, left: bool, up: bool, old: &Mb, mb: &mut Mb) -> Option<()> {
        let s = self.s;
        let field = s.field as usize;
        let intra = mb.intra();
        let before = if s.field { 2 } else { 1 };
        // One block: its kind, how many numbers, its bit in cbf, those of its neighbours, and where its numbers are kept.
        let mut l = [0i32; 64];
        let fa = if left { a.cbf } else if intra { u64::MAX } else { 0 };
        let fb = if up { b.cbf } else if intra { u64::MAX } else { 0 };
        const DC: u32 = 32;
        const FLAG: [usize; 6] = [85, 89, 93, 97, 101, 0];
        let [now, p1, p2] = &mut self.pics.p;
        let past = if before == 2 { &p2.lv } else { &p1.lv };
        let (done, rest) = now.lv.split_at_mut(at * ROOM);
        let mine = &mut rest[..ROOM];
        let empty = [0u8; ROOM];
        let la = if left { &done[(at - 1) * ROOM..] } else { &empty[..] };
        let lb = if up { &done[(at - s.w) * ROOM..(at - s.w + 1) * ROOM] } else { &empty[..] };
        let was = &past[at * ROOM..(at + 1) * ROOM];
        let info = Info { qp: mb.qp as i32, kind: mb.kind, bkind: s.kind as u8, what: mb.what, field: field as u8, cbp: mb.cbp, near: (left as u8) + 2 * up as u8, mode: 0, cat: 0, n: 0, count: [0; 4], other: false, waskind: old.kind };
        macro_rules! code {
            ($cat:expr, $n:expr, $f:expr, $fa:expr, $fb:expr, $slot:expr, $sa:expr, $sb:expr, $other:expr, $mode:expr, $tc:expr) => {{
                let (cat, n) = ($cat, $n);
                // $slot: k -> place of number k; $sa, $sb: (numbers of the macroblock, place)
                let slot = $slot;
                let mut near = Near { l: [0; 64], t: [0; 64], p: [0; 64], o: [0; 64] };
                let info = Info { cat: cat as u8, n: n as u8, mode: $mode, other: $other, ..info };
                if M::REAL {
                    let (na, oa) = $sa; let (nb, ob) = $sb;
                    let (na, nb): (&[u8], &[u8]) = (if na { &mine[..] } else { &la[..ROOM] }, if nb { &mine[..] } else { &lb[..] });
                    for k in 0..n {
                        let i: usize = slot(k);
                        near.l[k] = na[(i as isize + oa) as usize & (ROOM - 1)];
                        near.t[k] = nb[(i as isize + ob) as usize & (ROOM - 1)];
                        near.p[k] = was[i];
                        if $other { near.o[k] = mine[i - 128] }
                    }
                }
                // how many numbers the neighbours have; -1 and -2 for the averages of the colours
                let around = |mb: &Mb| near_count(mb, a, b, left, up, $tc as usize, s.chroma as usize);
                let on = if !s.cabac {
                    let mut some = false;
                    if READ {
                        if cat == 5 { for j in 0..4 { let o = $tc as usize + [0, 1, 4, 5][j]; let mut p = [0; 16]; let nc = near_count(mb, a, b, left, up, o, 1); let t = short(&mut self.b, nc, 16, &mut p)?; mb.tc[o] = t; for q in 0..16 { l[4 * q + j] = p[q] } some |= t > 0 } }
                        else { let nc = if cat == 3 { -(s.chroma as i32) } else { around(mb) }; let mut p = [0; 16]; let t = short(&mut self.b, nc, n, &mut p)?; l[..n].copy_from_slice(&p[..n]); some = t > 0; }
                    }
                    self.m.on(&info, &near, $fa as usize + 2 * $fb as usize, some)
                } else if cat == 5 { true } else {
                    let c = $fa as usize + 2 * $fb as usize;
                    el!(self, v, self.m.on(&info, &near, c, v), |p| p.bin(FLAG[cat] + c, v), |b| { let _ = b; v })
                };
                if on {
                    if READ && s.cabac { block(&mut self.r, cat, n, field, &mut l) }
                    self.m.block(&info, &near, &mut l);
                    if WRITE && s.cabac { block(&mut self.w, cat, n, field, &mut l) }
                    for k in 0..n { mine[slot(k)] = l[k].unsigned_abs().min(255) as u8 }
                    let f: u64 = $f;
                    mb.cbf |= f;
                }
                if !s.cabac {
                    if cat == 5 { for j in 0..4 { let o = $tc as usize + [0, 1, 4, 5][j]; let p: [i32; 16] = std::array::from_fn(|q| l[4 * q + j]); if WRITE { let nc = near_count(mb, a, b, left, up, o, 1); shorten(&mut self.p, nc, 16, &p) } mb.tc[o] = p.iter().filter(|v| **v != 0).count() as u8 } }
                    else {
                        if WRITE { let nc = if cat == 3 { -(s.chroma as i32) } else { around(mb) }; let p: [i32; 16] = std::array::from_fn(|k| if k < n { l[k] } else { 0 }); shorten(&mut self.p, nc, n, &p) }
                        if cat != 0 && cat != 3 { mb.tc[$tc as usize] = l[..n].iter().filter(|v| **v != 0).count() as u8 }
                    }
                }
                l[..n].fill(0);
            }};
        }
        if mb.kind == I16 {
            code!(0, 16, 1 << DC, fa >> DC & 1, fb >> DC & 1, |k: usize| SCAN4[field][k] as usize * 16, (false, 0), (false, 0), false, mb.what, 0);
        }
        for k in 0..16 {
            if mb.cbp >> (k / 4) & 1 == 0 { continue }
            let o = BLOCK[k];
            if mb.t8 {
                if k & 3 > 0 { continue }
                let (sa, sb) = (if o & 3 > 0 { (true, -32) } else { (false, 32) }, if o > 3 { (true, -128) } else { (false, 128) });
                code!(5, 64, 0x33 << o, 0, 0, |i: usize| (o + (i & 1) + (i & 2) * 2) * 16 + (i >> 2), sa, sb, false, mb.modes[o], o);
                continue;
            }
            let (ca, sa) = if o & 3 > 0 { (mb.cbf >> (o - 1) & 1, (true, -16)) } else { (fa >> (o + 3) & 1, (false, 48)) };
            let (cb, sb) = if o > 3 { (mb.cbf >> (o - 4) & 1, (true, -64)) } else { (fb >> (o + 12) & 1, (false, 192)) };
            if mb.kind == I16 { code!(1, 15, 1 << o, ca, cb, |i: usize| o * 16 + i + 1, sa, sb, false, mb.what, o) } else { code!(2, 16, 1 << o, ca, cb, |i: usize| o * 16 + i, sa, sb, false, mb.modes[o], o) }
        }
        let cc = mb.cbp >> 4;
        let rows = 2 * s.chroma as usize;
        if cc > 0 {
            for c in 0..2u32 {
                let base = 256 + 128 * c as usize;
                const TALL: [usize; 8] = [0, 2, 1, 5, 3, 6, 4, 7]; // place of the k-th number in 2 x 4
                code!(3, rows * 2, 1 << (DC + 1 + c), fa >> (DC + 1 + c) & 1, fb >> (DC + 1 + c) & 1, |k: usize| base + 16 * if rows == 4 { TALL[k] } else { k }, (false, 0), (false, 0), c == 1, mb.cmode, 0);
            }
        }
        if cc > 1 {
            for c in 0..2 {
                for k in 0..rows * 2 {
                    let (o, bit) = (256 + 128 * c + 16 * k, 16 + 8 * c + k);
                    let (ca, sa) = if k & 1 > 0 { (mb.cbf >> (bit - 1) & 1, (true, -16)) } else { (fa >> (bit + 1) & 1, (false, 16)) };
                    let down = rows * 2 - 2;
                    let (cb, sb) = if k > 1 { (mb.cbf >> (bit - 2) & 1, (true, -32)) } else { (fb >> (bit + down) & 1, (false, 16 * down as isize)) };
                    code!(4, 15, 1 << bit, ca, cb, |i: usize| o + i + 1, sa, sb, c == 1, mb.cmode, bit);
                }
            }
        }
        Some(())
    }
}

    /// For the short codes: how many numbers the blocks to the left and above have.
    #[inline(always)]
    fn near_count(mb: &Mb, a: &Mb, b: &Mb, left: bool, up: bool, o: usize, chroma: usize) -> i32 {
    let (x, y, w, h) = if o < 16 { (o & 3, o >> 2, 4, 4) } else { (o & 1, (o & 7) >> 1, 2, 2 * chroma) };
    let na = if x > 0 { Some(mb.tc[o - 1]) } else if left { Some(a.tc[o + w - 1]) } else { None };
    let nb = if y > 0 { Some(mb.tc[o - w]) } else if up { Some(b.tc[o + (h - 1) * w]) } else { None };
    match (na, nb) { (Some(a), Some(b)) => (a as i32 + b as i32 + 1) >> 1, (Some(a), None) | (None, Some(a)) => a as i32, _ => 0 }
}

/// Finds the code at this place in a table of codes.
#[inline(always)]
fn find(b: &mut Bits, t: &[(u8, u8)]) -> Option<usize> {
    let w = b.look();
    let k = t.iter().position(|&(n, c)| n > 0 && w >> (32 - n as u32) == c as u32)?;
    b.at += t[k].0 as usize;
    Some(k)
}
static T420: [(u8, u8); 20] = [(2, 1), (0, 0), (0, 0), (0, 0), (6, 7), (1, 1), (0, 0), (0, 0), (6, 4), (6, 6), (3, 1), (0, 0), (6, 3), (7, 3), (7, 2), (6, 5), (6, 2), (8, 3), (8, 2), (7, 0)];
static T422: [(u8, u8); 36] = [(1, 1), (0, 0), (0, 0), (0, 0), (7, 15), (2, 1), (0, 0), (0, 0), (7, 14), (7, 13), (3, 1), (0, 0), (9, 7), (7, 12), (7, 11), (5, 1), (9, 6), (9, 5), (7, 10), (6, 1), (10, 7), (10, 6), (9, 4), (7, 9), (11, 7), (11, 6), (10, 5), (7, 8), (12, 7), (12, 6), (11, 5), (10, 4), (13, 7), (12, 5), (12, 4), (11, 4)];
fn tokens(nc: i32) -> &'static [(u8, u8)] { match nc { -1 => &T420, -2 => &T422, 0..=1 => &TOKEN[0], 2..=3 => &TOKEN[1], 4..=7 => &TOKEN[2], _ => &TOKEN[3] } }
fn zeros(n: usize, total: usize) -> &'static [(u8, u8)] { match n { 4 => &ZEROS4[total - 1], 8 => &ZEROS8[total - 1], _ => &ZEROS[total - 1] } }

/// Reads a block in short codes. Returns how many numbers are not 0.
fn short(b: &mut Bits, nc: i32, n: usize, l: &mut [i32; 16]) -> Option<u8> {
    let k = find(b, tokens(nc))?;
    let (total, ones) = (k / 4, k % 4);
    if total == 0 { return Some(0) }
    if total > n { return None }
    let mut v = [0i32; 16];
    let mut size = if total > 10 && ones < 3 { 1 } else { 0 };
    for k in 0..total {
        if k < ones { v[k] = 1 - 2 * b.u(1) as i32; continue }
        let z = b.look().leading_zeros();
        if z > 25 { return None }
        b.at += z as usize + 1;
        let more = if z == 14 && size == 0 { 4 } else if z >= 15 { z - 3 } else { size };
        let mut c = (z.min(15) << size) + b.u(more);
        if z >= 15 && size == 0 { c += 15 }
        if z >= 16 { c = c.wrapping_add((1 << (z - 3)) - 4096) }
        if k == ones && ones < 3 { c += 2 }
        v[k] = if c & 1 == 0 { (c as i32 + 2) >> 1 } else { (-(c as i32) - 1) >> 1 };
        if size == 0 { size = 1 }
        if v[k].abs() > 3 << (size - 1) && size < 6 { size += 1 }
    }
    let mut left = if total < n { find(b, zeros(n, total))? } else { 0 };
    let mut at = left + total;
    if at > n { return None }
    for k in 0..total {
        at -= 1;
        l[at] = v[k];
        if left > 0 && k + 1 < total { let r = find(b, &RUN[left.min(7) - 1])?; if r > left { return None } left -= r; at -= r }
    }
    Some(total as u8)
}
fn shorten(p: &mut Pen, nc: i32, n: usize, l: &[i32; 16]) {
    let mut v = [(0i32, 0usize); 16];
    let mut total = 0;
    for k in (0..n).rev() { if l[k] != 0 { v[total] = (l[k], k); total += 1 } }
    let ones = v[..total].iter().take(3).take_while(|v| v.0.abs() == 1).count();
    let (len, code) = tokens(nc)[total * 4 + ones];
    p.bits(len as u32, code as u32);
    if total == 0 { return }
    let mut size = if total > 10 && ones < 3 { 1u32 } else { 0 };
    for k in 0..total {
        let x = v[k].0;
        if k < ones { p.bits(1, (x < 0) as u32); continue }
        let mut c = if x > 0 { 2 * x as u32 - 2 } else { (-2 * x) as u32 - 1 };
        if k == ones && ones < 3 { c -= 2 }
        if size == 0 && c < 14 { p.bits(c + 1, 1); } else if size == 0 && c < 30 { p.bits(15, 1); p.bits(4, c - 14); } else if size > 0 && c < 15 << size { p.bits((c >> size) + 1, 1); p.bits(size, c & ((1 << size) - 1)); } else {
            c -= if size == 0 { 30 } else { 15 << size };
            let mut z = 15;
            while z < 25 && c >= (2 << (z - 3)) - 4096 { z += 1 }
            p.bits(z, 0); p.bits(1, 1);
            p.bits(z - 3, c.wrapping_sub(if z > 15 { (1 << (z - 3)) - 4096 } else { 0 }) & ((1 << (z - 3)) - 1));
        }
        if size == 0 { size = 1 }
        if x.abs() > 3 << (size - 1) && size < 6 { size += 1 }
    }
    let mut left = v[0].1 + 1 - total;
    if total < n { let (len, code) = zeros(n, total)[left]; p.bits(len as u32, code as u32); }
    for k in 0..total - 1 {
        if left == 0 { break }
        let r = v[k].1 - v[k + 1].1 - 1;
        let (len, code) = RUN[left.min(7) - 1][r];
        p.bits(len as u32, code as u32);
        left -= r;
    }
}
