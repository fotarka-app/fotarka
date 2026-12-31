//! H.265 (HEVC) video, in the same way as H.264: every decision is taken apart, coded with a better model, and built again.
use crate::{watch, avc::{golomb, Bits, Port, Reader, Writer}, hevctab::START, vmodel::*};

#[derive(Clone, Default, Debug)]
struct Set { polls: Vec<(i32, bool)>, early: usize } // distances of the pictures it refers to, and whether they are used now
#[derive(Clone, Debug)]
pub struct Sps { pub id: u32, chroma: u32, pub w: usize, pub h: usize, depth: [u32; 2], poc_bits: u32, cb: u32, ctb: u32, tb: [u32; 2], levels: [u32; 2], amp: bool, sao: bool, pcm: Option<[u32; 4]>, sets: Vec<Set>, pub long: Option<Vec<bool>>, tmvp: bool }
#[derive(Clone, Debug)]
pub struct Pps { pub id: u32, sps: u32, dependent: bool, output: bool, extra: u32, hide: bool, init: bool, refs: [u32; 2], qp: i32, skip: bool, dqp: Option<u32>, chroma_qp: bool, wp: bool, wb: bool, bypass: bool, sync: bool, tiles: Option<(Vec<usize>, Vec<usize>, bool)>, across: bool, over: bool, off: bool, order: bool, more: bool }

fn log2up(n: u32) -> u32 { if n < 2 { 0 } else { 32 - (n - 1).leading_zeros() } }
fn set(b: &mut Bits, k: usize, n: usize, all: &[Set]) -> Option<Set> {
    let mut s = Set::default();
    if k > 0 && b.u(1) == 1 {
        let back = if k == n { b.ue() as usize + 1 } else { 1 };
        let sign = b.u(1) as i32;
        let d = (1 - 2 * sign) * (b.ue().min(1 << 16) as i32 + 1);
        let r = all.get(k.checked_sub(back)?)?;
        let m = r.polls.len();
        let f: Vec<(bool, bool)> = (0..=m).map(|_| { let u = b.u(1) == 1; (u, u || b.u(1) == 1) }).collect();
        let (e, l) = (r.early, m - r.early);
        let mut early = Vec::new();
        for i in (0..l).rev() { let p = r.polls[e + i].0 + d; if p < 0 && f[e + i].1 { early.push((p, f[e + i].0)) } }
        if d < 0 && f[m].1 { early.push((d, f[m].0)) }
        for i in 0..e { let p = r.polls[i].0 + d; if p < 0 && f[i].1 { early.push((p, f[i].0)) } }
        let mut late = Vec::new();
        for i in (0..e).rev() { let p = r.polls[i].0 + d; if p > 0 && f[i].1 { late.push((p, f[i].0)) } }
        if d > 0 && f[m].1 { late.push((d, f[m].0)) }
        for i in 0..l { let p = r.polls[e + i].0 + d; if p > 0 && f[e + i].1 { late.push((p, f[e + i].0)) } }
        s.early = early.len();
        s.polls = early; s.polls.extend(late);
    } else {
        let (e, l) = (b.ue(), b.ue());
        if e > 16 || l > 16 { return None }
        let mut p = 0;
        for _ in 0..e { p -= b.ue().min(1 << 16) as i32 + 1; s.polls.push((p, b.u(1) == 1)) }
        p = 0;
        for _ in 0..l { p += b.ue().min(1 << 16) as i32 + 1; s.polls.push((p, b.u(1) == 1)) }
        s.early = e as usize;
    }
    Some(s)
}
fn scaling(b: &mut Bits) { for size in 0..4 { for _ in (0..6).step_by(if size == 3 { 3 } else { 1 }) { if b.u(1) == 0 { b.ue(); } else { if size > 1 { b.se(); } for _ in 0..64.min(1 << (4 + 2 * size)) { b.se(); } } } } }

pub fn sps(d: &[u8]) -> Option<Sps> {
    let mut b = Bits { d, at: 20 };
    let sub = b.u(3); b.u(1);
    b.at += 96;
    if sub > 0 { let f: Vec<(u32, u32)> = (0..sub).map(|_| (b.u(1), b.u(1))).collect(); b.at += 2 * (8 - sub as usize); for (p, l) in f { b.at += 88 * p as usize + 8 * l as usize } }
    let id = b.ue();
    let chroma = b.ue();
    if chroma > 2 { return None }
    let (w, h) = (b.ue() as usize, b.ue() as usize);
    if b.u(1) == 1 { for _ in 0..4 { b.ue(); } }
    let depth = [b.ue(), b.ue()];
    let poc_bits = b.ue().wrapping_add(4);
    let all = b.u(1) == 1;
    for _ in 0..if all { sub + 1 } else { 1 } { b.ue(); b.ue(); b.ue(); }
    let cb = b.ue().wrapping_add(3); let ctb = cb.wrapping_add(b.ue());
    let t = b.ue().wrapping_add(2); let tb = [t, t.wrapping_add(b.ue())];
    let levels = [b.ue(), b.ue()];
    if b.u(1) == 1 && b.u(1) == 1 { scaling(&mut b) }
    let (amp, sao) = (b.u(1) == 1, b.u(1) == 1);
    let pcm = if b.u(1) == 1 { let x = [b.u(4) + 1, b.u(4) + 1]; let lo = b.ue().wrapping_add(3); let hi = lo.wrapping_add(b.ue()); b.u(1); Some([x[0], x[1], lo, hi]) } else { None };
    let n = b.ue() as usize;
    if n > 64 || depth[0] > 8 || depth[1] > 8 || poc_bits > 16 || !(4..=6).contains(&ctb) || cb > ctb || tb[1] > 5 || tb[0] >= cb || w == 0 || h == 0 || w * h > 1 << 26 || w > 1 << 14 || h > 1 << 14 || w % (1 << cb) > 0 || h % (1 << cb) > 0 || levels[0] > 4 || levels[1] > 4 { return None }
    let mut sets = Vec::new();
    for k in 0..n { let s = set(&mut b, k, n, &sets)?; sets.push(s) }
    let long = if b.u(1) == 1 { let n = b.ue().min(33); Some((0..n).map(|_| { b.u(poc_bits); b.u(1) == 1 }).collect()) } else { None };
    let tmvp = b.u(1) == 1;
    b.u(1);
    let mut plain = true;
    if b.u(1) == 1 {
        if b.u(1) == 1 && b.u(8) == 255 { b.u(32); }
        if b.u(1) == 1 { b.u(1); }
        if b.u(1) == 1 { b.u(4); if b.u(1) == 1 { b.u(24); } }
        if b.u(1) == 1 { b.ue(); b.ue(); }
        b.u(3);
        if b.u(1) == 1 { for _ in 0..4 { b.ue(); } }
        if b.u(1) == 1 { b.u(32); b.u(32); if b.u(1) == 1 { b.ue(); } plain = b.u(1) == 0 }
        if plain && b.u(1) == 1 { b.u(3); for _ in 0..5 { b.ue(); } }
    }
    if plain && b.u(1) == 1 && b.u(1) == 1 { b.u(7); if b.u(9) > 0 { return None } }
    if b.over() { return None }
    Some(Sps { id, chroma, w, h, depth, poc_bits, cb, ctb, tb, levels, amp, sao, pcm, sets, long, tmvp })
}
pub fn pps(d: &[u8]) -> Option<Pps> {
    let mut b = Bits { d, at: 16 };
    let (id, sps) = (b.ue(), b.ue());
    let (dependent, output, extra, hide, init) = (b.u(1) == 1, b.u(1) == 1, b.u(3), b.u(1) == 1, b.u(1) == 1);
    let refs = [b.ue().min(99) + 1, b.ue().min(99) + 1];
    let qp = 26i32.wrapping_add(b.se());
    b.u(1);
    let skip = b.u(1) == 1;
    let dqp = if b.u(1) == 1 { Some(b.ue()) } else { None };
    b.se(); b.se();
    let (chroma_qp, wp, wb, bypass, tiled, sync) = (b.u(1) == 1, b.u(1) == 1, b.u(1) == 1, b.u(1) == 1, b.u(1) == 1, b.u(1) == 1);
    let tiles = if tiled {
        let (c, r) = (b.ue() as usize, b.ue() as usize);
        if c > 40 || r > 40 { return None }
        let same = b.u(1) == 1;
        let (mut x, mut y) = (vec![0; c + 1], vec![0; r + 1]);
        if !same { for v in &mut x[..c] { *v = b.ue().min(9999) as usize + 1 } for v in &mut y[..r] { *v = b.ue().min(9999) as usize + 1 } }
        b.u(1);
        Some((x, y, same))
    } else { None };
    let across = b.u(1) == 1;
    let (mut over, mut off) = (false, false);
    if b.u(1) == 1 { over = b.u(1) == 1; off = b.u(1) == 1; if !off { b.se(); b.se(); } }
    if b.u(1) == 1 { scaling(&mut b) }
    let order = b.u(1) == 1;
    b.ue();
    let more = b.u(1) == 1;
    if b.u(1) == 1 && b.u(1) == 1 { b.u(7); if skip && b.ue() > 0 { return None } if b.u(2) > 0 { return None } }
    (!b.over() && refs[0] <= 16 && refs[1] <= 16).then_some(Pps { id, sps, dependent, output, extra, hide, init, refs, qp, skip, dqp, chroma_qp, wp, wb, bypass, sync, tiles, across, over, off, order, more })
}

#[derive(Clone, Debug)]
pub struct Slice { pub first: bool, /* it goes on with the slice before */ pub joined: bool, /* where the slice starts, and this part of it */ at: usize, from: usize, pub kind: u32, pub sao: [bool; 2], pub refs: [u32; 2], pub zero: bool, pub merge: u32, pub qp: i32, start: usize, pub head: usize, pub s: Sps, pub p: Pps, across: usize, order: Vec<u32>, place: Vec<u32>, tile: Vec<u16>, /* sizes of the rows: first bit, how many, bits of each */ pub entries: Option<(usize, usize, u32)> }

/// `before`: the slice that a part may belong to.
pub fn header(d: &[u8], ss: &[Sps], ps: &[Pps], before: Option<&Slice>) -> Option<Slice> {
    let nal = d[0] >> 1 & 63;
    if d[0] & 1 > 0 || *d.get(1)? >> 3 > 0 { return None }
    let mut b = Bits { d, at: 16 };
    let first = b.u(1) == 1;
    if (16..24).contains(&nal) { b.u(1); }
    let id = b.ue();
    let p = ps.iter().rev().find(|p| p.id == id)?;
    let s = ss.iter().rev().find(|s| s.id == p.sps)?;
    let (cw, ch) = (s.w.div_ceil(1 << s.ctb), s.h.div_ceil(1 << s.ctb));
    let mut at = 0;
    let mut joined = false;
    if !first { joined = p.dependent && b.u(1) == 1; at = b.u(log2up((cw * ch) as u32)) as usize }
    if joined {
        // Some cameras make every row of blocks a part of its own. Such a part has nearly nothing in its header.
        let o = before.filter(|o| o.p.id == p.id && o.s.id == s.id && (o.s.w, o.s.h) == (s.w, s.h) && at < cw * ch && o.at < at)?;
        let entries = sizes(&mut b, p)?;
        if b.over() { return None }
        return Some(Slice { first, joined, from: at, head: b.at, entries, ..o.clone() });
    }
    b.u(p.extra);
    let kind = b.ue();
    if kind > 2 || at >= cw * ch { return None }
    if p.output { b.u(1); }
    let (mut used, mut tmvp) = (0, false);
    if !matches!(nal, 19 | 20) {
        b.u(s.poc_bits);
        let n = s.sets.len();
        let r = if b.u(1) == 0 { set(&mut b, n, n, &s.sets)? } else { let k = b.u(log2up(n as u32)); s.sets.get(k as usize)?.clone() };
        used = r.polls.iter().filter(|p| p.1).count();
        if let Some(l) = &s.long {
            let k = if !l.is_empty() { b.ue() } else { 0 };
            let n = b.ue();
            if k > 33 || n > 33 { return None }
            for i in 0..k + n {
                if i < k { if l[if l.len() > 1 { b.u(log2up(l.len() as u32)) as usize } else { 0 }.min(l.len() - 1)] { used += 1 } } else { b.u(s.poc_bits); if b.u(1) == 1 { used += 1 } }
                if b.u(1) == 1 { b.ue(); }
            }
        }
        tmvp = s.tmvp && b.u(1) == 1;
    }
    let mut sao = [false; 2];
    if s.sao { sao[0] = b.u(1) == 1; if s.chroma > 0 { sao[1] = b.u(1) == 1 } }
    let (mut refs, mut zero, mut init, mut merge) = (p.refs, false, false, 5);
    if kind < 2 {
        if b.u(1) == 1 { refs[0] = b.ue().min(99) + 1; if kind == 0 { refs[1] = b.ue().min(99) + 1 } }
        if refs[0] > 16 || refs[1] > 16 { return None }
        if p.order && used > 1 { for l in 0..2 - kind as usize { if b.u(1) == 1 { for _ in 0..refs[l] { b.u(log2up(used as u32)); } } } }
        if kind == 0 { zero = b.u(1) == 1 }
        if p.init { init = b.u(1) == 1 }
        if tmvp { let l = if kind == 0 { 1 - b.u(1) as usize } else { 0 }; if refs[l] > 1 { b.ue(); } }
        if p.wp && kind == 1 || p.wb && kind == 0 {
            b.ue(); if s.chroma > 0 { b.se(); }
            for l in 0..2 - kind as usize {
                let y: Vec<u32> = (0..refs[l]).map(|_| b.u(1)).collect();
                let c: Vec<u32> = (0..refs[l]).map(|_| if s.chroma > 0 { b.u(1) } else { 0 }).collect();
                for (y, c) in y.iter().zip(&c) { if *y == 1 { b.se(); b.se(); } if *c == 1 { for _ in 0..4 { b.se(); } } }
            }
        }
        merge = 5u32.checked_sub(b.ue())?;
        if merge == 0 { return None }
    }
    let qp = p.qp.wrapping_add(b.se());
    if p.chroma_qp { b.se(); b.se(); }
    let mut off = p.off;
    if p.over && b.u(1) == 1 { off = b.u(1) == 1; if !off { b.se(); b.se(); } }
    if p.across && (sao[0] || sao[1] || !off) { b.u(1); }
    let entries = sizes(&mut b, p)?;
    if b.over() || !(-48..=51).contains(&qp) { return None }
    // the order of the blocks
    let n = cw * ch;
    let (mut order, mut place, mut tile) = (Vec::with_capacity(n), vec![0; n], vec![0; n]);
    if let Some((x, y, same)) = &p.tiles {
        let sizes = |v: &[usize], n: usize| -> Option<Vec<usize>> { let k = v.len(); if *same { Some((0..k).map(|i| (i + 1) * n / k - i * n / k).collect()) } else { let sum: usize = v.iter().sum(); let mut v = v.to_vec(); v[k - 1] = n.checked_sub(sum)?; Some(v) } };
        let (x, y) = (sizes(x, cw)?, sizes(y, ch)?);
        let (mut t, mut y0) = (0, 0);
        for h in &y { let mut x0 = 0; for w in &x { for j in y0..y0 + h { for i in x0..x0 + w { tile[j * cw + i] = t; order.push((j * cw + i) as u32) } } t += 1; x0 += w } y0 += h }
    } else { order.extend(0..n as u32) }
    for (k, o) in order.iter().enumerate() { place[*o as usize] = k as u32 }
    let start = match kind { 2 => 0, 1 => 1 + init as usize, _ => 2 - init as usize };
    Some(Slice { first, joined, at, from: at, kind, sao, refs, zero, merge, qp, start, head: b.at, s: s.clone(), p: p.clone(), across: cw, order, place, tile, entries })
}
/// The end of a header: the sizes of the rows, and what is not known.
fn sizes(b: &mut Bits, p: &Pps) -> Option<Option<(usize, usize, u32)>> {
    let mut entries = None;
    if p.tiles.is_some() || p.sync { let n = b.ue(); if n > 1 << 14 { return None } if n > 0 { let k = b.ue().wrapping_add(1); if k > 32 { return None } entries = Some((b.at, n as usize, k)); b.at += (n * k) as usize } }
    if p.more { let n = b.ue(); b.at += 8 * n.min(1 << 16) as usize }
    b.u(1);
    b.at = b.at.div_ceil(8) * 8;
    Some(entries)
}
fn states(s: &Slice) -> [u8; 1024] {
    let mut r = [0; 1024];
    for k in 0..179 {
        let v = START[s.start][k] as i32;
        let p = (((v >> 4) * 5 - 45) * s.qp.clamp(0, 51) >> 4) + ((v & 15) << 3) - 16;
        let p = p.clamp(1, 126);
        r[k] = if p <= 63 { (63 - p) as u8 * 2 } else { (p - 64) as u8 * 2 + 1 };
    }
    r
}
impl Slice { pub fn can_go_on(&self) -> bool { self.p.dependent } }
impl Pps { pub fn parts(&self) -> bool { self.dependent } }
pub fn reader<'a>(d: &'a [u8], s: &Slice) -> Reader<'a> { Reader::with(d, s.head / 8, states(s)) }
pub fn writer(s: &Slice) -> Writer { Writer::with(states(s)) }

// places of the decisions in the table
const SAO: usize = 0; const SPLIT: usize = 2; const BYPASS: usize = 5; const SKIPS: usize = 6; const DQP: usize = 9; const PRED: usize = 12; const PART: usize = 13; const PREV: usize = 17; const CMODE: usize = 18; const MERGE: usize = 20;
const IDC: usize = 22; const REFS: usize = 27; const MORE0: usize = 31; const MORE1: usize = 34; const MVP: usize = 35; const ROOT: usize = 36; const TSPLIT: usize = 37; const LUMA: usize = 40; const COLOUR: usize = 42;
const TSKIP: usize = 47; const LASTS: usize = 53; const GROUPS: usize = 89; const SIGS: usize = 93; const ONES: usize = 137; const TWOS: usize = 161;

/// What a 4x4 unit of the picture belongs to.
#[derive(Clone, Copy, Default)]
pub struct Unit { depth: u8, kind: u8, mode: u8, tu: u8, qp: i8, level: u8, part: u8, sao: u8, mvd: [[i8; 2]; 2], refs: [i8; 2], cbf: u8 }
const INTRA: u8 = 1; const INTER_: u8 = 2; const SKIPPED: u8 = 3;
#[derive(Default)]
pub struct Pic { u: Vec<Unit>, lv: [Vec<u8>; 3] }
#[derive(Default)]
pub struct Pics { p: [Pic; 2], shape: (usize, usize), w4: usize, /* for the next part of a slice: what was learned in the row above, and at the end */ kept: Option<([u8; 1024], usize)>, end: Option<([u8; 1024], i32)> }
impl Pics {
    pub fn next(&mut self, s: &Slice) {
        if !s.first && self.shape == (s.s.w, s.s.h) { return }
        self.p.rotate_right(1);
        let (w, h) = (s.s.w.div_ceil(64) * 16, s.s.h.div_ceil(64) * 16);
        if self.shape != (s.s.w, s.s.h) { (self.shape, self.w4) = ((s.s.w, s.s.h), w); for p in &mut self.p { *p = Pic { u: vec![Unit::default(); w * h], lv: std::array::from_fn(|c| vec![0; w * h * if c == 0 { 16 } else { 8 }]) } } }
        self.p[0].u.fill(Unit::default());
        for l in &mut self.p[0].lv { l.fill(0) }
    }
}
/// The orders in which 4x4 numbers are written: diagonal, rows, columns. As y * 4 + x.
pub const ORDER4: [[u8; 16]; 3] = [[0, 4, 1, 8, 5, 2, 12, 9, 6, 3, 13, 10, 7, 14, 11, 15], [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15]];
/// The same for the groups of 16 numbers in a larger block: (x, y).
pub fn groups(log: u32, scan: usize) -> &'static [(u8, u8)] {
    static G: std::sync::OnceLock<Vec<Vec<(u8, u8)>>> = std::sync::OnceLock::new();
    &G.get_or_init(|| (0..12).map(|k| {
        let (n, scan) = (1i32 << (k / 3), k % 3);
        let mut o = Vec::new();
        match scan { 0 => for d in 0..2 * n - 1 { for x in 0..n { let y = d - x; if (0..n).contains(&y) { o.push((x as u8, y as u8)) } } }, 1 => for y in 0..n { for x in 0..n { o.push((x as u8, y as u8)) } }, _ => for x in 0..n { for y in 0..n { o.push((x as u8, y as u8)) } } }
        o
    }).collect())[(log as usize - 2) * 3 + scan]
}

/// What is left of a number: short for small ones.
#[inline(always)]
fn rest<P: Port>(p: &mut P, r: u32, rice: u32) -> Option<u32> {
    if P::READS {
        let mut z = 0;
        while z < 29 && p.half(false) { z += 1 }
        if z > 28 { return None }
        Some(if z < 4 { (z << rice) + fixed(p, 0, rice) } else { (((1 << (z - 3)) + 2) << rice) + fixed(p, 0, z - 3 + rice) })
    } else {
        let q = r >> rice;
        let (z, base, bits) = if q < 4 { (q, q << rice, rice) } else { let e = 31 - (q - 2).leading_zeros(); (e + 3, ((1 << e) + 2) << rice, e + rice) };
        for _ in 0..z { p.half(true); }
        p.half(false);
        fixed(p, r - base, bits);
        Some(r)
    }
}

pub struct Shape { pub log: u32, pub c: usize, pub scan: usize, pub hide: bool }
/// Writes or reads the numbers of one block. `l` is y * 32 + x.
fn residual<P: Port>(p: &mut P, s: &Shape, l: &mut [i32; 1024]) -> Option<()> {
    let (log, c) = (s.log, s.c);
    let order = &ORDER4[s.scan];
    let gs = groups(log, s.scan);
    // the last number in the order
    let (mut lg, mut lk) = (0, 0);
    'f: for g in (0..gs.len()).rev() { for k in (0..16).rev() { if l[at(gs[g], order[k])] != 0 { (lg, lk) = (g, k); break 'f } } }
    let o = at(gs[lg], order[lk]);
    let (mut x, mut y) = ((o & 31) as u32, (o >> 5) as u32);
    if s.scan == 2 { std::mem::swap(&mut x, &mut y) }
    let (off, shift) = if c == 0 { (3 * (log - 2) + ((log - 1) >> 2), (log + 1) >> 2) } else { (15, log - 2) };
    let class = |v: u32| if v < 4 { v } else { let k = 31 - v.leading_zeros(); 2 * k + (v >> (k - 1) & 1) };
    let pre = |p: &mut P, v: u32, base: usize| { let v = class(v); let mut n = 0; while n < 2 * log - 1 && p.bin(base + (off + (n >> shift)) as usize, v > n) { n += 1 } n };
    let px = pre(p, x, LASTS);
    let py = pre(p, y, LASTS + 18);
    let post = |p: &mut P, v: u32, n: u32| if n < 4 { n } else { let k = (n >> 1) - 1; let mut r = 0; for b in (0..k).rev() { r = r << 1 | p.half(v >> b & 1 > 0) as u32 } ((2 + (n & 1)) << k) + r };
    x = post(p, x, px);
    y = post(p, y, py);
    if s.scan == 2 { std::mem::swap(&mut x, &mut y) }
    if x >> log > 0 || y >> log > 0 { return None }
    if P::READS {
        lg = gs.iter().position(|g| (g.0 as u32, g.1 as u32) == (x >> 2, y >> 2))?;
        lk = order.iter().position(|k| *k as u32 == (y & 3) * 4 + (x & 3))?;
    }
    let mut full = [0u16; 9]; // which groups have numbers, a row each
    let mut one = 1;
    for g in (0..=lg).rev() {
        let (gx, gy) = (gs[g].0 as usize, gs[g].1 as usize);
        let near = (full[gy] >> (gx + 1) & 1) as usize | ((full[gy + 1] >> gx & 1) as usize) << 1;
        let end = if g == lg { lk } else { 16 };
        let mut some = true;
        let mut infer = false;
        if g < lg && g > 0 {
            some = p.bin(GROUPS + (near > 0) as usize + if c > 0 { 2 } else { 0 }, (0..16).any(|k| l[at(gs[g], order[k])] != 0));
            infer = some;
        }
        if !some { if P::READS { for k in 0..16 { l[at(gs[g], order[k])] = 0 } } continue }
        full[gy] |= 1 << gx;
        let (mut list, mut n) = ([0u8; 16], 0);
        if g == lg { list[0] = lk as u8; n = 1 }
        for k in (0..end).rev() {
            let q = order[k] as usize;
            let o = at(gs[g], order[k]);
            let on = if k == 0 && infer && n == 0 { true } else {
                let (xp, yp) = (q & 3, q >> 2);
                let ctx = if log == 2 { [0, 1, 4, 5, 2, 3, 4, 5, 6, 6, 8, 8, 7, 7, 8, 8][q] } else if o == 0 { 0 } else {
                    let v = match near { 0 => if xp + yp == 0 { 2 } else if xp + yp < 3 { 1 } else { 0 }, 1 => if yp == 0 { 2 } else if yp == 1 { 1 } else { 0 }, 2 => if xp == 0 { 2 } else if xp == 1 { 1 } else { 0 }, _ => 2 };
                    if c == 0 { v + if g > 0 { 3 } else { 0 } + if log == 3 { if s.scan == 0 { 9 } else { 15 } } else { 21 } } else { v + if log == 3 { 9 } else { 12 } }
                };
                p.bin(SIGS + ctx + if c > 0 { 27 } else { 0 }, l[o] != 0)
            };
            if on { list[n] = k as u8; n += 1 } else { l[o] = 0 }
        }
        if n == 0 { continue }
        let mut set = if g == 0 || c > 0 { 0 } else { 2 };
        if g != lg && one == 0 { set += 1 }
        one = 1;
        let mut v = [1u32; 16];
        let mut first = 99;
        for i in 0..n.min(8) {
            let a = l[at(gs[g], order[list[i] as usize])].unsigned_abs();
            if p.bin(ONES + set * 4 + one + if c > 0 { 16 } else { 0 }, a > 1) { v[i] = 2; one = 0; if first == 99 { first = i } } else if one > 0 && one < 3 { one += 1 }
        }
        if first < 99 { let a = l[at(gs[g], order[list[first] as usize])].unsigned_abs(); if p.bin(TWOS + set + if c > 0 { 4 } else { 0 }, a > 2) { v[first] = 3 } }
        let hidden = s.hide && list[0] - list[n - 1] > 3;
        let mut neg = [false; 16];
        for i in 0..n - hidden as usize { neg[i] = p.half(l[at(gs[g], order[list[i] as usize])] < 0) }
        let mut rice = 0;
        for i in 0..n {
            let o = at(gs[g], order[list[i] as usize]);
            if v[i] == if i >= 8 { 1 } else if i == first { 3 } else { 2 } {
                let r = l[o].unsigned_abs().wrapping_sub(v[i]);
                let r = rest(p, r, rice)?;
                v[i] += r;
                if v[i] > 3 << rice && rice < 4 { rice += 1 }
            }
            if P::READS { l[o] = if neg[i] { -(v[i] as i32) } else { v[i] as i32 } }
        }
    }
    Some(())
}
#[inline(always)]
pub fn at(g: (u8, u8), k: u8) -> usize { (g.1 as usize * 4 + (k as usize >> 2)) * 32 + g.0 as usize * 4 + (k as usize & 3) }

pub struct Walk<'a, M: Model, const READ: bool, const WRITE: bool> { pub r: Reader<'a>, pub w: Writer, pub m: &'a mut M, pub s: &'a Slice, pub pics: &'a mut Pics, pub now: State, pub l: Box<[i32; 1024]>, pub cuts: Vec<usize> }
#[derive(Default, Clone, Copy)]
pub struct State { pub ctb: usize, qp: i32, coded: bool, bypass: bool, kind: u8, part: u8, modes: [u8; 4], cmode: u8, x: usize, y: usize, log: u32 }

macro_rules! el {
    ($s:ident, $v:ident, $m:expr, |$p:ident| $f:expr) => {{
        #[allow(unused_assignments, unused_mut)]
        let mut $v = Default::default();
        if false { $v = $m; }
        if READ { let $p = &mut $s.r; $v = $f; }
        $v = $m;
        if WRITE { let $p = &mut $s.w; $f; }
        $v
    }};
}
fn fixed<P: Port>(p: &mut P, v: u32, n: u32) -> u32 { let mut r = 0; for b in (0..n).rev() { r = r << 1 | p.half(v >> b & 1 > 0) as u32 } r }
fn unary<P: Port>(p: &mut P, v: u32, most: u32) -> u32 { let mut n = 0; while n < most && p.half(v > n) { n += 1 } n }

impl<M: Model, const READ: bool, const WRITE: bool> Walk<'_, M, READ, WRITE> {
    #[inline(always)]
    fn unit(&self, x: usize, y: usize) -> &Unit { &self.pics.p[0].u[(y >> 2) * self.pics.w4 + (x >> 2)] }
    #[inline(always)]
    fn old(&self, x: usize, y: usize) -> &Unit { &self.pics.p[1].u[(y >> 2) * self.pics.w4 + (x >> 2)] }
    /// Is this place part of the slice, and done already? (Only for places to the left and above.)
    #[inline(always)]
    fn there(&self, x: isize, y: isize) -> bool {
        if x < 0 || y < 0 || x as usize >= self.s.s.w { return false }
        let k = self.s.s.ctb;
        let a = (y as usize >> k) * self.s.across + (x as usize >> k);
        let t = self.s.place[a] as usize;
        t <= self.now.ctb && t >= self.s.place[self.s.at] as usize && self.s.tile[a] == self.s.tile[self.s.order[self.now.ctb] as usize]
    }
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, f: impl Fn(&mut Unit)) {
        let w4 = self.pics.w4;
        for j in y >> 2..(y + h).div_ceil(4) { for u in &mut self.pics.p[0].u[j * w4 + (x >> 2)..j * w4 + (x + w).div_ceil(4)] { f(u) } }
    }

    /// Goes through the whole slice. For reading: where it ended.
    pub fn run(&mut self) -> Option<usize> {
        let s = self.s;
        let k = s.s.ctb;
        self.now = State { ctb: s.place[s.from] as usize, qp: s.qp, ..State::default() };
        let begin = self.now.ctb;
        let mut kept: Option<([u8; 1024], usize)> = None;
        if s.joined {
            kept = self.pics.kept.take();
            let (st, qp) = self.pics.end.take()?;
            if begin > 0 && s.tile[s.from] == s.tile[s.order[begin - 1] as usize] { self.r.state = st; self.w.state = st; self.now.qp = qp }
        }
        loop {
            let t = self.now.ctb;
            let a = s.order[t] as usize;
            let (cx, cy) = (a % s.across, a / s.across);
            let row = s.p.sync && (cx == 0 || s.tile[a] != s.tile[a - 1]);
            if row && (t > begin || s.joined) {
                // starts with what was learned up to the second block of the row above
                let st = match &kept { Some((st, y)) if *y + 1 == cy && self.there(((cx + 1) << k) as isize, (cy << k) as isize - 1) => *st, _ => states(s) };
                self.r.state = st; self.w.state = st;
                self.now.qp = s.qp;
            } else if t > begin && s.tile[a] != s.tile[s.order[t - 1] as usize] { let st = states(s); self.r.state = st; self.w.state = st; self.now.qp = s.qp }
            if s.sao[0] || s.sao[1] { self.sao(cx, cy) }
            self.tree(cx << k, cy << k, k, 0)?;
            if READ && self.r.over() { return None }
            let last = t + 1 == s.order.len();
            let end = el!(self, v, self.m.flag(X_END, [last as i32, 0, 0, 0], v), |p| p.stop(v));
            if s.p.sync && (if cx > 0 { s.tile[a] == s.tile[a - 1] && (cx == 1 || s.tile[a] != s.tile[a - 2]) } else { false }) { kept = Some((if READ { self.r.state } else { self.w.state }, cy)) }
            if end && s.p.dependent { self.pics.kept = kept; self.pics.end = Some((if READ { self.r.state } else { self.w.state }, self.now.qp)) }
            if end { return Some(if READ { self.r.place() } else { 0 }) }
            if last { return None }
            self.now.ctb += 1;
            let b = s.order[t + 1] as usize;
            if s.tile[b] != s.tile[a] || s.p.sync && (b % s.across == 0 || s.tile[b] != s.tile[b - 1]) {
                if READ { if !self.r.stop(true) { return None } let p = self.r.place(); self.r.restart(p) }
                if WRITE { self.w.stop(true); self.cuts.push(self.w.out.len()) }
            }
        }
    }

    fn sao(&mut self, cx: usize, cy: usize) {
        let s = self.s;
        let k = s.s.ctb;
        let (x, y) = (cx << k, cy << k);
        let left = cx > 0 && self.there(x as isize - 1, y as isize);
        let up = cy > 0 && self.there(x as isize, y as isize - 1);
        let old = self.old(x, y).sao as i32;
        let (a, b) = (if left { self.unit(x - 1, y).sao as i32 } else { -1 }, if up { self.unit(x, y - 1).sao as i32 } else { -1 });
        let mut now = 0u8;
        if left && el!(self, v, self.m.flag(X_SAO, [a, old, b, 0], v), |p| p.bin(SAO, v)) { now = a as u8 | 128 }
        if now == 0 && up && el!(self, v, self.m.flag(X_SAO + 1, [b, old, a, 0], v), |p| p.bin(SAO, v)) { now = b as u8 | 128 }
        if now == 0 {
            let mut kind = 0u32;
            for c in 0..3usize {
                if !s.sao[(c > 0) as usize] { continue }
                if c < 2 { kind = el!(self, v, self.m.number(X_SAO + 2 + c, [old, a, b, now as i32], v), |p| if !p.bin(SAO + 1, v > 0) { 0 } else { 1 + p.half(v > 1) as u32 }) }
                if kind == 0 { continue }
                now |= (kind as u8) << if c == 0 { 0 } else { 2 };
                let most = (1 << (s.s.depth[(c > 0) as usize].min(2) + 3)) - 1;
                let mut o = [0u32; 4];
                for i in 0..4 { o[i] = el!(self, v, self.m.number(X_SAO + 4, [kind as i32 * 16 + c as i32 * 4 + i as i32, if i > 0 { o[i - 1] as i32 } else { -1 }, i as i32, self.now.qp], v), |p| unary(p, v, most)) }
                if kind == 1 {
                    for i in 0..4 { if o[i] > 0 { el!(self, v, self.m.flag(X_SAO + 5, [i as i32, c as i32, 0, 0], v), |p| p.half(v)); } }
                    el!(self, v, self.m.even(v, 5), |p| fixed(p, v, 5));
                } else if c < 2 { el!(self, v, self.m.number(X_SAO + 6, [c as i32, old, a, b], v), |p| fixed(p, v, 2)); }
            }
        }
        self.fill(x, y, (1 << k).min(self.s.s.w - x), 4, |u| u.sao = now & 127);
        self.fill(x, y, 4, (1 << k).min(self.s.s.h - y), |u| u.sao = now & 127);
        let (w, h) = ((1 << k).min(self.s.s.w - x), (1 << k).min(self.s.s.h - y));
        self.fill(x + w - 4, y, 4, h, |u| u.sao = now & 127);
        self.fill(x, y + h - 4, w, 4, |u| u.sao = now & 127);
    }

    fn tree(&mut self, x: usize, y: usize, log: u32, depth: u32) -> Option<()> {
        let s = self.s;
        let n = 1usize << log;
        let split = if x + n <= s.s.w && y + n <= s.s.h && log > s.s.cb {
            let (l, t) = (self.there(x as isize - 1, y as isize), self.there(x as isize, y as isize - 1));
            let (a, b) = (if l { *self.unit(x - 1, y) } else { Unit::default() }, if t { *self.unit(x, y - 1) } else { Unit::default() });
            let (da, db) = (if l { a.depth as i32 } else { -1 }, if t { b.depth as i32 } else { -1 });
            let ctx = SPLIT + (da > depth as i32) as usize + (db > depth as i32) as usize;
            let o = *self.old(x, y);
            let o2 = *self.old(x + n / 2, y + n / 2);
            let d = depth as i32;
            el!(self, v, self.m.flag(X_SPLIT, [d * 64 + (da + 1) * 8 + db + 1, d * 64 + o.depth as i32 * 8 + o2.depth as i32, d * 1024 + a.level as i32 * 32 + b.level as i32, d * 256 + (a.kind * 4 + b.kind) as i32 * 8 + o.kind as i32], v), |p| p.bin(ctx, v))
        } else { log > s.s.cb };
        if s.p.dqp.is_some_and(|d| log + d >= s.s.ctb) { self.now.coded = false }
        if !split {
            let paid = if M::REAL && watch::on() { self.m.bits() } else { 0.0 };
            self.coding(x, y, log, depth)?;
            if M::REAL && watch::on() { self.show(x, y, n, paid) }
            return Some(());
        }
        for k in 0..4 { let (a, b) = (x + (k & 1) * n / 2, y + (k >> 1) * n / 2); if a < s.s.w && b < s.s.h { self.tree(a, b, log - 1, depth + 1)? } }
        Some(())
    }

    /// For the window: how much detail a block has, and what the ones around it and the frame before let expect.
    #[inline(never)]
    fn show(&self, x: usize, y: usize, n: usize, paid: f64) {
        let light = |u: &Unit| u.level as f32 * 14.0;
        let bits = (self.m.bits() - paid) / ((n / 4) * (n / 4)) as f64;
        let intra = self.s.kind == 2;
        for j in (y..(y + n).min(self.s.s.h)).step_by(4) { for i in (x..(x + n).min(self.s.s.w)).step_by(4) {
            let (u, o) = (self.unit(i, j), self.old(i, j));
            let (l, t) = (self.there(x as isize - 1, j as isize), self.there(i as isize, y as isize - 1));
            let then = light(o);
            let left = if l { light(self.unit(x - 1, j)) } else { then };
            let up = if t { light(self.unit(i, y - 1)) } else { then };
            let guess = if intra { (left + up) * 0.5 } else { (left + up + then * 2.0) * 0.25 };
            let real = light(u);
            let k = (u.refs[0] < 0) as usize;
            let turn = |u: &Unit| if u.kind == INTRA && !intra { (6.0, 0.0) } else { (u.mvd[k][0] as f32, u.mvd[k][1] as f32) };
            let (a, b) = (turn(u), turn(if l { self.unit(x - 1, j) } else { o }));
            watch::cell(i / 4, j / 4, watch::tint(real, a.0, a.1), watch::tint(guess, b.0, b.1), [real, guess], bits);
            if watch::wants_cell(i / 4, j / 4) { watch::look(i, j, guess, real, bits, &[(0, -1), (1, 0), (0, 0)], &if intra { [0.5, 0.5, 0.0] } else { [0.25, 0.25, 0.5] }, &[left, up, then]) }
        } }
        watch::row(y / 4, (y + n) / 4);
    }

    fn coding(&mut self, x: usize, y: usize, log: u32, depth: u32) -> Option<()> {
        let s = self.s;
        let n = 1usize << log;
        let (l, t) = (self.there(x as isize - 1, y as isize), self.there(x as isize, y as isize - 1));
        let (a, b) = (if l { *self.unit(x - 1, y) } else { Unit::default() }, if t { *self.unit(x, y - 1) } else { Unit::default() });
        let o = *self.old(x + n / 2, y + n / 2);
        self.now.bypass = s.p.bypass && el!(self, v, self.m.flag(X_BYPASS, [0; 4], v), |p| p.bin(BYPASS, v));
        (self.now.x, self.now.y, self.now.log) = (x, y, log);
        let near = [(a.kind * 4 + b.kind) as i32 * 8 + depth as i32, o.kind as i32 * 8 + depth as i32, a.level as i32 * 32 + b.level as i32, (a.depth * 4 + b.depth) as i32 * 8 + depth as i32 + o.level as i32 * 256];
        let mut kind = INTRA;
        if s.kind < 2 {
            let ctx = SKIPS + (a.kind == SKIPPED) as usize + (b.kind == SKIPPED) as usize;
            if el!(self, v, self.m.flag(X_SKIP, near, v), |p| p.bin(ctx, v)) {
                self.now.kind = SKIPPED;
                let m = self.merge(&a, &b, &o, 0);
                let qp = self.now.qp as i8;
                self.fill(x, y, n, n, |u| *u = Unit { depth: depth as u8, kind: SKIPPED, qp, part: m as u8, sao: u.sao, ..Unit::default() });
                return Some(());
            }
            if !el!(self, v, self.m.flag(X_PRED, near, v), |p| p.bin(PRED, v)) { kind = INTER_ }
        }
        self.now.kind = kind;
        let low = log == s.s.cb;
        let mut part = 0u32;
        if kind == INTER_ || low {
            part = el!(self, v, self.m.number(X_PART + (kind == INTRA) as usize, near, v), |p| if p.bin(PART, v == 0) { 0 } else if kind == INTRA { 3 }
                else if low { if p.bin(PART + 1, v == 1) { 1 } else if log == 3 { 2 } else if p.bin(PART + 2, v == 2) { 2 } else { 3 } }
                else if !s.s.amp { if p.bin(PART + 1, v == 1) { 1 } else { 2 } }
                else { let up = p.bin(PART + 1, matches!(v, 1 | 4 | 5)); if p.bin(PART + 3, v < 3) { if up { 1 } else { 2 } } else { (if up { 4 } else { 6 }) + p.half(v & 1 > 0) as u32 } });
        }
        self.now.part = part as u8;
        let qp = self.now.qp as i8;
        let k = part as u8;
        self.fill(x, y, n, n, |u| *u = Unit { depth: depth as u8, kind, qp, part: k, sao: u.sao, mode: 1, refs: [-1; 2], ..Unit::default() });
        let mut root = true;
        if kind == INTRA {
            if let (Some(p), 0) = (s.s.pcm, part) { if log >= p[2] && log <= p[3] && el!(self, v, self.m.flag(X_PCM, near, v), |p| p.stop(v)) {
                let bits = (n * n) as u32 * p[0] + [0, (n * n / 2) as u32, (n * n) as u32][s.s.chroma as usize] * p[1];
                let mut raw = vec![0u8; bits as usize / 8];
                if READ { let at = self.r.place(); let k = raw.len(); raw.copy_from_slice(self.r.d.get(at..at + k)?); self.r.restart(at + k) }
                self.m.plain(&mut raw);
                if WRITE { self.w.out.extend_from_slice(&raw) }
                return Some(());
            } }
            let count = if part == 3 { 4 } else { 1 };
            let size = if part == 3 { n / 2 } else { n };
            let mut prev = [false; 4];
            for k in 0..count { prev[k] = el!(self, v, self.m.flag(X_PREV, [k as i32 * 2 + (k > 0 && prev[k - 1]) as i32, a.mode as i32 * 64 + b.mode as i32, o.mode as i32 * 8 + log as i32, (a.kind * 4 + b.kind) as i32], v), |p| p.bin(PREV, v)) }
            for k in 0..count {
                let (px, py) = (x + (k & 1) * size, y + (k >> 1) * size);
                let get = |w: &Self, i: isize, j: isize, up: bool| { if !w.there(i, j) { return 1 } let u = w.unit(i as usize, j as usize); if u.kind != INTRA || up && j as usize >> s.s.ctb != py >> s.s.ctb { 1 } else { u.mode } };
                let (ma, mb) = (get(self, px as isize - 1, py as isize, false), get(self, px as isize, py as isize - 1, true));
                let mut c = if ma == mb { if ma < 2 { [0, 1, 26] } else { [ma, 2 + (ma + 29) % 32, 2 + (ma - 2 + 1) % 32] } } else { [ma, mb, if ma != 0 && mb != 0 { 0 } else if ma != 1 && mb != 1 { 1 } else { 26 }] };
                let om = self.old(px, py).mode as i32;
                let mode = if prev[k] {
                    let i = el!(self, v, self.m.number(X_MPM, [ma as i32 * 64 + mb as i32, om * 64 + ma as i32, log as i32, om * 64 + mb as i32], v), |p| unary(p, v, 2));
                    c[i.min(2) as usize]
                } else {
                    c.sort_unstable();
                    let r: u32 = el!(self, v, self.m.tree(X_REM, 5, [ma as i32 * 64 + mb as i32, om, log as i32, 0], v), |p| fixed(p, v, 5));
                    let mut r = r as u8;
                    for m in c { if r >= m { r += 1 } }
                    r
                };
                self.now.modes[k] = mode;
                self.fill(px, py, size, size, |u| u.mode = mode);
            }
            if count == 1 { self.now.modes = [self.now.modes[0]; 4] }
            if s.s.chroma > 0 {
                let m = self.now.modes[0];
                let v: u32 = el!(self, v, self.m.number(X_CMODE, [m as i32, log as i32, a.mode as i32, b.mode as i32], v), |p| if !p.bin(CMODE, v > 0) { 0 } else { 1 + fixed(p, v.wrapping_sub(1), 2) });
                let mut c = if v == 0 { m } else { let c = [0, 26, 10, 1][(v - 1) as usize & 3]; if c == m { 34 } else { c } };
                const WIDE: [u8; 35] = [0, 1, 2, 2, 2, 2, 3, 5, 7, 8, 10, 11, 13, 15, 16, 18, 19, 20, 21, 22, 23, 23, 24, 24, 25, 25, 26, 27, 27, 28, 28, 29, 29, 30, 31];
                if s.s.chroma == 2 { c = WIDE[c as usize] }
                self.now.cmode = c;
            }
        } else {
            let (h, q) = (n / 2, n / 4);
            let parts: &[(usize, usize, usize, usize)] = &match part {
                0 => vec![(0, 0, n, n)], 1 => vec![(0, 0, n, h), (0, h, n, h)], 2 => vec![(0, 0, h, n), (h, 0, h, n)], 3 => vec![(0, 0, h, h), (h, 0, h, h), (0, h, h, h), (h, h, h, h)],
                4 => vec![(0, 0, n, q), (0, q, n, n - q)], 5 => vec![(0, 0, n, n - q), (0, n - q, n, q)], 6 => vec![(0, 0, q, n), (q, 0, n - q, n)], _ => vec![(0, 0, n - q, n), (n - q, 0, q, n)] };
            let mut merged = false;
            for (i, &(dx, dy, w, h)) in parts.iter().enumerate() { merged = self.motion(x + dx, y + dy, w, h, depth, i)? }
            if !(part == 0 && merged) { root = el!(self, v, self.m.flag(X_ROOT, [near[1], a.level as i32 * 32 + b.level as i32, o.level as i32 * 8 + part as i32, log as i32 * 64 + self.now.qp], v), |p| p.bin(ROOT, v)) }
        }
        if root { self.transform(x, y, x, y, log, 0, 0, [true; 4])? }
        let qp = self.now.qp as i8;
        self.fill(x, y, n, n, |u| u.qp = qp);
        Some(())
    }

    fn merge(&mut self, a: &Unit, b: &Unit, o: &Unit, i: usize) -> u32 {
        let most = self.s.merge - 1;
        if most == 0 { return 0 }
        let k = if self.now.kind == SKIPPED { 8 } else { 0 } + i as i32 * 16;
        el!(self, v, self.m.number(X_MERGE, [k + self.now.log as i32 * 64, k + (a.kind * 4 + b.kind) as i32 * 64, k + (a.part * 8 + b.part) as i32 * 64, k + (o.kind * 8 + o.part) as i32 * 64], v), |p| if !p.bin(MERGE + 1, v > 0) { 0 } else { 1 + unary(p, v.wrapping_sub(1), most - 1) })
    }

    /// One part of a block that is predicted from other pictures. Tells whether it takes over the motion of a neighbour.
    fn motion(&mut self, x: usize, y: usize, w: usize, h: usize, depth: u32, i: usize) -> Option<bool> {
        let s = self.s;
        let (l, t) = (self.there(x as isize - 1, y as isize), self.there(x as isize, y as isize - 1));
        let (a, b) = (if l { *self.unit(x - 1, y) } else { Unit::default() }, if t { *self.unit(x, y - 1) } else { Unit::default() });
        let o = *self.old(x, y);
        let size = (w * 64 + h) as i32;
        let k = self.now.part as i32 * 4 + i as i32;
        if el!(self, v, self.m.flag(X_MERGEF, [k * 8 + depth as i32, (a.kind * 4 + b.kind) as i32 + size * 16, o.kind as i32 * 8 + depth as i32, a.level as i32 * 32 + b.level as i32], v), |p| p.bin(MERGE, v)) {
            self.merge(&a, &b, &o, i.min(1) + 1);
            return Some(true);
        }
        let mut used = 1u32; // 1 first list, 2 second, 3 both
        if s.kind == 0 {
            let lists = |u: &Unit| (u.refs[0] >= 0) as i32 + 2 * (u.refs[1] >= 0) as i32;
            used = el!(self, v, self.m.number(X_IDC, [size, lists(&a) * 16 + lists(&b) * 4 + lists(&o), depth as i32, lists(&o) + 4 * (a.kind * 4 + b.kind) as i32], v), |p| if w + h != 12 && p.bin(IDC + depth as usize, v == 3) { 3 } else { 1 + p.bin(IDC + 4, v == 2) as u32 });
        }
        let (mut refs, mut mvd) = ([-1i8; 2], [[0i8; 2]; 2]);
        for l in 0..2 {
            if used >> l & 1 == 0 { continue }
            let most = s.refs[l] - 1;
            if most > 0 { refs[l] = el!(self, v, self.m.number(X_REF + l, [a.refs[l] as i32 * 32 + b.refs[l] as i32, o.refs[l] as i32, used as i32 * 8 + depth as i32, refs[0] as i32], v), |p| { let mut n = 0; while n < most && if n < 2 { p.bin(REFS + 2 * l + n as usize, v > n) } else { p.half(v > n) } { n += 1 } n }) as i8 } else { refs[l] = 0 }
            if !(l == 1 && s.zero && used == 3) {
                let c = [a.mvd[l], b.mvd[l], o.mvd[l], if l == 1 { mvd[0] } else { [0; 2] }];
                let to = |k: usize| [level(c[0][k].unsigned_abs() as u32) * 16 + level(c[1][k].unsigned_abs() as u32), level(c[2][k].unsigned_abs() as u32) * 16 + level(c[3][k].unsigned_abs() as u32), refs[l] as i32 * 4 + l as i32, size, c[2][k] as i32, c[3][k] as i32];
                // the bits of both directions are mixed: the reader takes them together
                let mut d = [0i32; 2];
                if READ { d = difference(&mut self.r, d) }
                d[0] = self.m.shift(0, to(0), 0, d[0]);
                d[1] = self.m.shift(1, to(1), d[0], d[1]);
                if WRITE { difference(&mut self.w, d); }
                mvd[l] = [d[0].clamp(-127, 127) as i8, d[1].clamp(-127, 127) as i8];
            }
            el!(self, v, self.m.flag(X_MVP, [l as i32, refs[l] as i32, size, 0], v), |p| p.bin(MVP, v));
        }
        self.fill(x, y, w, h, |u| { u.refs = refs; u.mvd = mvd });
        Some(false)
    }

    #[allow(clippy::too_many_arguments)]
    fn transform(&mut self, x: usize, y: usize, bx: usize, by: usize, log: u32, depth: u32, blk: usize, up: [bool; 4]) -> Option<()> {
        let s = self.s;
        let intra = self.now.kind == INTRA;
        let four = intra && self.now.part == 3;
        let most = s.s.levels[intra as usize] + four as u32;
        let o = *self.old(x, y);
        let (l, t) = (self.there(x as isize - 1, y as isize), self.there(x as isize, y as isize - 1));
        let (a, b) = (if l { *self.unit(x - 1, y) } else { Unit::default() }, if t { *self.unit(x, y - 1) } else { Unit::default() });
        let k = (log * 8 + depth) as i32 * 4 + self.now.kind as i32;
        let split = if log <= s.s.tb[1] && log > s.s.tb[0] && depth < most && !(four && depth == 0) {
            el!(self, v, self.m.flag(X_TSPLIT, [k * 64 + (a.tu * 8 + b.tu) as i32, k * 8 + o.tu as i32, k * 1024 + a.level as i32 * 32 + b.level as i32, k * 64 + self.now.qp], v), |p| p.bin(TSPLIT + 5 - log as usize, v))
        } else { log > s.s.tb[1] || four && depth == 0 || s.s.levels[0] == 0 && !intra && self.now.part > 0 && depth == 0 };
        let mut cbf = [false; 4]; // first colour, its lower half, second colour, its lower half
        if s.s.chroma > 0 { if log > 2 {
            for c in 0..2 {
                if up[2 * c] || up[2 * c + 1] {
                    for h in 0..if s.s.chroma == 2 && (!split || log == 3) { 2 } else { 1 } {
                        let near = [k * 8 + c as i32 * 4 + cbf[0] as i32 * 2 + cbf[1] as i32, k * 256 + (a.cbf * 16 + b.cbf) as i32 , k * 64 + (o.cbf * 2) as i32 + c as i32, (c + 2 * h) as i32 + 4 * self.now.cmode as i32];
                        cbf[2 * c + h] = el!(self, v, self.m.flag(X_CBFC + c, near, v), |p| p.bin(COLOUR + depth as usize, v));
                    }
                }
            }
        } else { cbf = up } }
        if split {
            let n = 1usize << (log - 1);
            for k in 0..4 { self.transform(x + (k & 1) * n, y + (k >> 1) * n, x, y, log - 1, depth + 1, k, cbf)? }
            return Some(());
        }
        let any = cbf.contains(&true);
        let luma = if intra || depth > 0 || any { el!(self, v, self.m.flag(X_CBF, [k * 4 + cbf[0] as i32 + 2 * cbf[2] as i32, k * 1024 + a.level as i32 * 32 + b.level as i32, k * 256 + o.level as i32 * 4 + o.cbf as i32 % 4, k * 64 + self.now.qp], v), |p| p.bin(LUMA + (depth == 0) as usize, v)) } else { true };
        let n = 1usize << log;
        let bits = luma as u8 + 2 * (cbf[0] || cbf[1]) as u8 + 4 * (cbf[2] || cbf[3]) as u8;
        self.fill(x, y, n, n, |u| { u.tu = log as u8; u.cbf = bits });
        if !luma && !any { return Some(()) }
        if s.p.dqp.is_some() && !self.now.coded {
            self.now.coded = true;
            let q = self.now.qp;
            let near = [if l { a.qp as i32 - q } else { 0 }, if t { b.qp as i32 - q } else { 0 }, o.qp as i32 - q, 0, 0];
            let v: i32 = el!(self, v, self.m.vector(2, near, [self.now.log as i32, self.now.kind as i32, near[0] + near[1], a.level as i32 + b.level as i32], v), |p| {
                let m = v.unsigned_abs();
                let mut n = 0;
                while n < 5 && p.bin(DQP + (n > 0) as usize, m > n) { n += 1 }
                if n == 5 { n += golomb(p, m.wrapping_sub(5), 0) }
                if n > 0 && p.half(v < 0) { -(n as i32) } else { n as i32 }
            });
            if v.abs() > 99 { return None }
            self.now.qp = q + v;
        }
        if luma {
            let m = self.now.modes[if four { ((y - self.now.y) * 2 >> self.now.log) * 2 + ((x - self.now.x) * 2 >> self.now.log) } else { 0 }];
            self.numbers(x, y, log, 0, if intra { m } else { 255 })?;
        }
        if s.s.chroma > 0 && any && (log > 2 || blk == 3) {
            let (x, y, lc) = if log > 2 { (x, y, log - 1) } else { (bx, by, 2) };
            let tall = s.s.chroma == 2;
            for c in 0..2 { for h in 0..1 + tall as usize { if cbf[2 * c + h] { self.numbers(x / 2, if tall { y } else { y / 2 } + (h << lc), lc, c + 1, if intra { self.now.cmode } else { 255 })? } } }
        }
        Some(())
    }

    /// The numbers of one block.
    fn numbers(&mut self, x: usize, y: usize, log: u32, c: usize, mode: u8) -> Option<()> {
        let s = self.s;
        let k = (c > 0) as usize;
        let skip = s.p.skip && !self.now.bypass && log == 2 && el!(self, v, self.m.flag(X_TSKIP + k, [mode as i32, self.now.qp, self.now.kind as i32, 0], v), |p| p.bin(TSKIP + k, v));
        let small = log == 2 || log == 3 && c == 0;
        let scan = if !small { 0 } else if (6..=14).contains(&mode) { 2 } else if (22..=30).contains(&mode) { 1 } else { 0 };
        let shape = Shape { log, c, scan, hide: s.p.hide && !self.now.bypass };
        if READ { residual(&mut self.r, &shape, &mut self.l)? }
        let n = 1usize << log;
        let w = self.pics.w4 * if c == 0 { 4 } else { 2 };
        if M::REAL {
            let w4 = self.pics.w4;
            let (ux, uy) = if c == 0 { (x >> 2, y >> 2) } else { (x >> 1, y >> if s.s.chroma == 2 { 2 } else { 1 }) };
            let (now, rest) = self.pics.p.split_at_mut(1);
            let old = &rest[0];
            let (left, above) = (x >= n, y >= n);
            let q = (n >> 2) * if c == 0 { 1 } else { 2 };
            let u = &now[0].u;
            let tu = if c == 0 { log } else { log + 1 } as u8;
            let size = |u: &Unit| u.tu == tu || c > 0 && log == 2 && u.tu == 2;
            let info = Wide { log, c, scan, mode, hide: shape.hide, kind: self.now.kind, slice: s.kind as u8, qp: self.now.qp, skip,
                a: if left { u[uy * w4 + ux - 1].level } else { 0 }, b: if above { u[(uy.max(1) - 1) * w4 + ux].level } else { 0 }, o: old.u[uy * w4 + ux].level,
                sa: left && size(&u[uy * w4 + ux - q.min(ux)]), sb: above && size(&u[uy.saturating_sub(if c > 0 && s.s.chroma == 2 { q / 2 } else { q }) * w4 + ux]), so: size(&old.u[uy * w4 + ux]) };
            let (first, second) = now[0].lv.split_at_mut(2);
            let _ = &second;
            let (mine, other): (&mut Vec<u8>, &[u8]) = if c == 2 { (&mut second[0], &first[1]) } else { (&mut first[c], &[]) };
            self.m.wide(&info, Planes { mine, other, old: &old.lv[c], at: y * w + x, w }, &mut self.l);
        } else if false { let _ = w; }
        if WRITE { residual(&mut self.w, &shape, &mut self.l)? }
        let mut sum = 0u32;
        for j in 0..n { for v in &mut self.l[j * 32..j * 32 + n] { sum += v.unsigned_abs(); *v = 0 } }
        if c == 0 { let v = level(sum).min(31) as u8; self.fill(x, y, n, n, |u| u.level = v) }
        Some(())
    }
}
/// How the motion differs from what was expected: both directions, in the order of the standard.
fn difference<P: Port>(p: &mut P, d: [i32; 2]) -> [i32; 2] {
    let a = [d[0].unsigned_abs(), d[1].unsigned_abs()];
    let some = [p.bin(MORE0, a[0] > 0), p.bin(MORE0, a[1] > 0)];
    let mut r = [0; 2];
    let more = [some[0] && p.bin(MORE1, a[0] > 1), some[1] && p.bin(MORE1, a[1] > 1)];
    for k in 0..2 { if some[k] { let m = if more[k] { 2 + golomb(p, a[k].wrapping_sub(2), 1) } else { 1 } as i32; r[k] = if p.half(d[k] < 0) { -m } else { m } } }
    r
}
