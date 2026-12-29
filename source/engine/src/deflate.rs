//! Undoes Deflate, the compression inside PNG and TIFF files, in such a way that exactly the same bytes can be made again.
//! What the usual program (zlib) would have done is worked out step by step, and only the differences are noted. So files of
//! other programs can be restored too: they just need more notes.
use crate::{coder::*, ng::{Medium, FAST, NONE, QUICK, RLE}};

const MATCH: u32 = 1 << 31;
const LEAST: usize = 3;
const MOST: usize = 258;
const BEFORE: [(u16, u8); 29] = {
    let (mut t, mut k, mut at) = ([(0, 0); 29], 0, 3u16);
    while k < 28 { let e = if k < 8 { 0 } else { (k as u8 - 4) / 4 }; t[k] = (at, e); at += 1 << e; k += 1 }
    t[28] = (258, 0);
    t
};
const AWAY: [(u16, u8); 30] = {
    let (mut t, mut k, mut at) = ([(0, 0); 30], 0, 1u16);
    while k < 30 { let e = if k < 4 { 0 } else { (k as u8 - 2) / 2 }; t[k] = (at, e); at = at.wrapping_add(1 << e); k += 1 }
    t
};
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn length_code(len: usize) -> usize {
    if len == MOST { return 28 }
    let v = len as u32 - 3;
    if v < 8 { return v as usize }
    let e = 29 - v.leading_zeros();
    (4 * e + (v >> e)) as usize
}
fn away_code(dist: usize) -> usize {
    let v = dist as u32 - 1;
    if v < 4 { return v as usize }
    let e = 30 - v.leading_zeros();
    (2 * e + (v >> e)) as usize
}

struct Reader<'a> { d: &'a [u8], at: usize, bits: u64, n: u32 }

impl Reader<'_> {
    #[inline(always)]
    fn fill(&mut self) {
        while self.n <= 56 {
            self.bits |= (self.d.get(self.at).copied().unwrap_or(0) as u64) << self.n;
            self.at += 1;
            self.n += 8;
        }
    }
    #[inline(always)]
    fn get(&mut self, k: u32) -> usize {
        let v = self.bits & ((1 << k) - 1);
        self.bits >>= k;
        self.n -= k;
        v as usize
    }
    fn over(&self) -> bool { self.at - self.n as usize / 8 > self.d.len() }
    #[inline(always)]
    fn symbol(&mut self, t: &[u16]) -> Option<usize> {
        let e = t[(self.bits & 32767) as usize];
        if e == 0 { return None }
        self.get(e as u32 & 15);
        Some(e as usize >> 4)
    }
}

/// Code of every symbol, its bits in the order of the file.
fn codes(lengths: &[u8]) -> Vec<(u32, u32)> {
    let (mut count, mut next) = ([0u32; 17], [0u32; 17]);
    lengths.iter().for_each(|&l| count[l as usize] += 1);
    count[0] = 0;
    for k in 1..17 { next[k] = (next[k - 1] + count[k - 1]) << 1 }
    lengths.iter().map(|&l| if l == 0 { (0, 0) } else { let c = next[l as usize]; next[l as usize] += 1; (c.reverse_bits() >> (32 - l as u32), l as u32) }).collect()
}

/// For reading: 15 bits lead to the symbol and its length. None if two codes are in each other's way.
fn table(lengths: &[u8], t: &mut Vec<u16>) -> Option<()> {
    t.clear();
    t.resize(32768, 0);
    if lengths.iter().map(|&l| if l > 0 { 32768usize >> l } else { 0 }).sum::<usize>() > 32768 { return None }
    for (k, (c, n)) in codes(lengths).into_iter().enumerate() {
        if n > 0 { for i in (c as usize..32768).step_by(1 << n) { t[i] = (k << 4) as u16 | n as u16 } }
    }
    Some(())
}

fn usual() -> (Vec<u8>, Vec<u8>) {
    ((0..288).map(|k| match k { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect(), vec![5; 30])
}

/// The header of a block with codes of its own.
#[derive(Clone, PartialEq, Default, Debug)]
struct Trees { lengths: Vec<u8>, away: Vec<u8>, small: Vec<u8>, list: Vec<(u8, u8)> }

fn read_trees(r: &mut Reader) -> Option<Trees> {
    r.fill();
    let (a, b, n) = (r.get(5) + 257, r.get(5) + 1, r.get(4) + 4);
    if a > 286 || b > 30 { return None }
    let mut own = [0u8; 19];
    for k in 0..n { r.fill(); own[ORDER[k]] = r.get(3) as u8 }
    let mut t = Vec::new();
    table(&own, &mut t)?;
    let (mut all, mut list) = (Vec::new(), Vec::new());
    while all.len() < a + b {
        r.fill();
        let s = r.symbol(&t)?;
        let (v, times, extra) = match s {
            16 => { let e = r.get(2); (*all.last()?, 3 + e, e) }
            17 => { let e = r.get(3); (0, 3 + e, e) }
            18 => { let e = r.get(7); (0, 11 + e, e) }
            s => (s as u8, 1, 0),
        };
        list.push((s as u8, extra as u8));
        all.extend(std::iter::repeat_n(v, times));
    }
    if all.len() != a + b || r.over() { return None }
    let away = all.split_off(a);
    Some(Trees { lengths: all, away, small: ORDER[..n].iter().map(|&k| own[k]).collect(), list })
}

struct Writer { out: Vec<u8>, bits: u64, n: u32 }

impl Writer {
    #[inline(always)]
    fn put(&mut self, v: u32, k: u32) {
        self.bits |= (v as u64) << self.n;
        self.n += k;
        if self.n >= 32 { self.out.extend_from_slice(&(self.bits as u32).to_le_bytes()); self.bits >>= 32; self.n -= 32 }
    }
    fn whole(&mut self) {
        while self.n > 0 { self.out.push(self.bits as u8); self.bits >>= 8; self.n = self.n.saturating_sub(8) }
        self.bits = 0;
    }
    fn trees(&mut self, t: &Trees) {
        self.put(t.lengths.len() as u32 - 257, 5);
        self.put(t.away.len() as u32 - 1, 5);
        self.put(t.small.len() as u32 - 4, 4);
        let mut own = [0u8; 19];
        for (k, &l) in t.small.iter().enumerate() { own[ORDER[k]] = l; self.put(l as u32, 3) }
        let c = codes(&own);
        for &(s, e) in &t.list {
            self.put(c[s as usize].0, c[s as usize].1);
            self.put(e as u32, match s { 16 => 2, 17 => 3, 18 => 7, _ => 0 });
        }
    }
}

/// The lengths that zlib gives to symbols that are used this often. Its choices among equals matter here.
fn build(often: &[u32], most: usize) -> Vec<u8> {
    let n = often.len();
    let (mut f, mut dad, mut depth, mut len) = (often.to_vec(), vec![0usize; 2 * n + 1], vec![0u8; 2 * n + 1], vec![0u8; 2 * n + 1]);
    f.resize(2 * n + 1, 0);
    let mut heap = vec![0usize];
    let mut top = 0;
    for k in 0..n { if f[k] > 0 { heap.push(k); top = k } }
    while heap.len() < 3 {
        let k = if top < 2 && heap.len() > 1 || heap.len() == 1 { if heap.len() == 1 { 0 } else { top + 1 } } else { 0 };
        f[k] = 1;
        heap.push(k);
        top = top.max(k);
    }
    fn less(f: &[u32], depth: &[u8], a: usize, b: usize) -> bool { f[a] < f[b] || f[a] == f[b] && depth[a] <= depth[b] }
    fn down(heap: &mut [usize], f: &[u32], depth: &[u8], mut k: usize) {
        let v = heap[k];
        let mut j = 2 * k;
        while j < heap.len() {
            if j + 1 < heap.len() && less(f, depth, heap[j + 1], heap[j]) { j += 1 }
            if less(f, depth, v, heap[j]) { break }
            heap[k] = heap[j];
            k = j;
            j *= 2;
        }
        heap[k] = v;
    }
    for k in (1..=(heap.len() - 1) / 2).rev() { down(&mut heap, &f, &depth, k) }
    let (mut node, mut sorted) = (n, Vec::new());
    loop {
        let a = heap[1];
        let last = heap.pop().unwrap();
        heap[1] = last;
        down(&mut heap, &f, &depth, 1);
        let b = heap[1];
        sorted.extend([a, b]);
        f[node] = f[a].wrapping_add(f[b]);
        depth[node] = depth[a].max(depth[b]) + 1;
        (dad[a], dad[b]) = (node, node);
        heap[1] = node;
        node += 1;
        down(&mut heap, &f, &depth, 1);
        if heap.len() < 3 { break }
    }
    let root = heap[1];
    let (mut count, mut over) = ([0i32; 17], 0i32);
    len[root] = 0;
    for &k in sorted.iter().rev() {
        let mut l = len[dad[k]] as usize + 1;
        if l > most { l = most; over += 1 }
        len[k] = l as u8;
        if k < n { count[l] += 1 }
    }
    if over > 0 {
        while over > 0 {
            let mut l = most - 1;
            while count[l] == 0 { l -= 1 }
            count[l] -= 1;
            count[l + 1] += 2;
            count[most] -= 1;
            over -= 2;
        }
        let mut order = sorted.iter().filter(|k| **k < n);
        for l in (1..=most).rev() { for _ in 0..count[l] { if let Some(&k) = order.next() { len[k] = l as u8 } } }
    }
    len.truncate(top + 1);
    len
}

/// How zlib writes these lengths.
fn arrange(lengths: Vec<u8>, away: Vec<u8>) -> Trees {
    let mut list = Vec::new();
    for part in [&lengths, &away] {
        let (mut count, mut before) = (0, 255u8);
        let (mut most, mut least) = if part[0] == 0 { (138, 3) } else { (7, 4) };
        for k in 0..part.len() {
            let (v, next) = (part[k], part.get(k + 1).copied().unwrap_or(255));
            count += 1;
            if count < most && v == next { continue }
            if count < least { for _ in 0..count { list.push((v, 0)) } }
            else if v != 0 {
                if v != before { list.push((v, 0)); count -= 1 }
                list.push((16, count as u8 - 3));
            } else if count <= 10 { list.push((17, count as u8 - 3)) } else { list.push((18, count as u8 - 11)) }
            count = 0;
            before = v;
            (most, least) = if next == 0 { (138, 3) } else if v == next { (6, 3) } else { (7, 4) };
        }
    }
    let mut often = [0u32; 19];
    list.iter().for_each(|e| often[e.0 as usize] += 1);
    let mut own = build(&often, 7);
    own.resize(19, 0);
    let n = (4..=19).rev().find(|&n| own[ORDER[n - 1]] != 0).unwrap_or(4);
    Trees { lengths, away, small: ORDER[..n].iter().map(|&k| own[k]).collect(), list }
}

/// What zlib calls its level, and two more of its settings. `ng`: 0 for zlib, others for zlib-ng (since v1.6; see ng.rs).
/// That one also depends on how many bytes the program gives at a time (`feed`; 0: all).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Way { pub level: u8, pub filtered: bool, pub wide: bool, pub ng: u8, pub feed: u32 }

const LEVELS: [(usize, usize, usize, usize); 10] = [(0, 0, 0, 0), (4, 4, 8, 4), (4, 5, 16, 8), (4, 6, 32, 32), (4, 4, 16, 16), (8, 16, 32, 32), (8, 16, 128, 128), (8, 32, 128, 256), (32, 128, 258, 1024), (32, 258, 258, 4096)];

struct Guess<'a> {
    d: &'a [u8],
    way: Way,
    set: (usize, usize, usize, usize), // good, lazy, nice, chain
    window: usize,
    head: Vec<u32>,
    before: Vec<u32>,
    next: usize,                       // the first place that is not in the lists yet
    ready: Option<(usize, usize)>,     // a match at the current place that is known already
}

impl<'a> Guess<'a> {
    fn new(d: &'a [u8], way: Way, window: usize) -> Self {
        Guess { d, way, set: LEVELS[way.level as usize], window, head: vec![0; if way.wide { 65536 } else { 32768 }], before: vec![0; window], next: 0, ready: None }
    }
    #[inline(always)]
    fn insert(&mut self, to: usize) {
        let end = (to + 1).min(self.d.len().saturating_sub(2));
        while self.next < end {
            let p = self.next;
            let (a, b, c) = (self.d[p] as usize, self.d[p + 1] as usize, self.d[p + 2] as usize);
            let h = if self.way.wide { (a << 12 ^ b << 6 ^ c) & 65535 } else { (a << 10 ^ b << 5 ^ c) & 32767 };
            self.before[p & (self.window - 1)] = self.head[h];
            self.head[h] = p as u32;
            self.next += 1;
        }
    }
    #[inline(always)]
    fn common(&self, a: usize, b: usize, most: usize) -> usize {
        let (x, y) = (&self.d[a..a + most], &self.d[b..b + most]);
        let mut n = 0;
        while n + 8 <= most {
            let v = u64::from_le_bytes(x[n..n + 8].try_into().unwrap()) ^ u64::from_le_bytes(y[n..n + 8].try_into().unwrap());
            if v != 0 { return n + v.trailing_zeros() as usize / 8 }
            n += 8;
        }
        while n < most && x[n] == y[n] { n += 1 }
        n
    }
    /// The longest match at `p` that is longer than `than`: length and distance.
    fn find(&mut self, p: usize, than: usize) -> (usize, usize) {
        let none = (LEAST - 1, 0);
        let left = self.d.len() - p;
        if left < LEAST { return none }
        self.insert(p);
        let far = self.window.max(512) - 262;
        let mut at = self.before[p & (self.window - 1)] as usize;
        if at == 0 || p - at > far { return none }
        let limit = p.saturating_sub(far);
        let (good, _, nice, mut chain) = self.set;
        if than >= good { chain >>= 2 }
        let (nice, most) = (nice.min(left), MOST.min(left));
        let (mut best, mut from) = (than, 0);
        if best >= most { return none }
        loop {
            if self.d[at + best] == self.d[p + best] && self.d[at] == self.d[p] {
                let n = self.common(at, p, most);
                if n > best {
                    (best, from) = (n, at);
                    if n >= nice || n >= most { break }
                }
            }
            at = self.before[at & (self.window - 1)] as usize;
            chain -= 1;
            if at <= limit || chain == 0 { break }
        }
        if best <= than { return none }
        if self.way.level > 3 && best <= 5 && (self.way.filtered || best == LEAST && p - from > 4096) { return none }
        (best, p - from)
    }
    /// What zlib would do at `p`.
    #[inline(always)]
    fn token(&mut self, p: usize) -> u32 {
        let (len, dist) = self.ready.take().unwrap_or_else(|| self.find(p, LEAST - 1));
        let byte = self.d[p] as u32;
        if len < LEAST { return byte }
        if self.way.level > 3 && p + 1 < self.d.len() && len < self.set.1 {
            let next = self.find(p + 1, len);
            if next.0 > len { self.ready = Some(next); return byte }
        }
        MATCH | (len as u32) << 16 | (dist as u32 - 1)
    }
    /// This is what really happened at `p`.
    #[inline(always)]
    fn follow(&mut self, p: usize, token: u32, guess: u32) {
        if token != guess { self.ready = None }
        if token & MATCH != 0 {
            let len = (token >> 16 & 511) as usize;
            if self.way.level > 3 || len <= self.set.1 { self.insert(p + len - 1) } else { self.insert(p); self.next = self.next.max((p + len).min(self.d.len().saturating_sub(2))) }
        }
    }
    /// The nearest place where at least `len` bytes are the same.
    fn nearest(&mut self, p: usize, len: usize) -> usize {
        if self.d.len() - p < LEAST { return 0 }
        self.insert(p);
        let (mut at, mut chain) = (self.before[p & (self.window - 1)] as usize, 4096);
        while at > 0 && p - at <= self.window && chain > 0 {
            if self.common(at, p, len) == len { return p - at }
            let next = self.before[at & (self.window - 1)] as usize;
            if next >= at { break }
            at = next;
            chain -= 1;
        }
        0
    }
}

/// Everything that the data was made of. The compressed bytes that were used are counted too.
pub fn inflate(d: &[u8], most: usize) -> Option<(Vec<u8>, usize)> {
    let mut r = Reader { d, at: 0, bits: 0, n: 0 };
    let mut out: Vec<u8> = Vec::with_capacity((d.len() * 4).min(most));
    let (mut a, mut b) = (Vec::new(), Vec::new());
    loop {
        crate::pool::hold();
        r.fill();
        let (last, kind) = (r.get(1) == 1, r.get(2));
        match kind {
            0 => {
                r.get(r.n % 8);
                r.fill();
                let (n, m) = (r.get(16), r.get(16));
                if n ^ m != 0xFFFF { return None }
                let at = r.at - r.n as usize / 8;
                out.extend_from_slice(d.get(at..at + n)?);
                r = Reader { d, at: at + n, bits: 0, n: 0 };
            }
            1 | 2 => {
                let t = if kind == 1 { usual() } else { let t = read_trees(&mut r)?; (t.lengths, t.away) };
                table(&t.0, &mut a)?;
                table(&t.1, &mut b)?;
                loop {
                    r.fill();
                    let s = r.symbol(&a)?;
                    if s < 256 { out.push(s as u8); continue }
                    if s == 256 { break }
                    let (from, e) = *BEFORE.get(s - 257)?;
                    let len = from as usize + r.get(e as u32);
                    let (from, e) = *AWAY.get(r.symbol(&b)?)?;
                    let dist = from as usize + r.get(e as u32);
                    let at = out.len().checked_sub(dist)?;
                    if out.len() + len > most { return None }
                    if dist >= len { out.extend_from_within(at..at + len) } else { for k in 0..len { out.push(out[at + k]) } }
                }
            }
            _ => return None,
        }
        if out.len() > most || r.over() { return None }
        if last { break }
    }
    Some((out, r.at - r.n as usize / 8))
}

struct Notes { hit: Vec<Prob>, kind: Vec<Prob>, len: Vec<Prob>, dist: Vec<Prob>, near: [Prob; 2], tree: Vec<Prob> }

fn tree<C: Coder>(c: &mut C, p: &mut [Prob], bits: u32, v: usize) -> usize {
    let mut node = 1;
    for k in (0..bits).rev() {
        let s = &mut p[node];
        let bit = c.bit(v >> k & 1 == 1, (s.p as u32).clamp(24, 65512));
        s.update(bit, 250);
        node = node * 2 | bit as usize;
    }
    node - (1 << bits)
}

fn flag<C: Coder>(c: &mut C, p: &mut Prob, v: bool) -> bool {
    let bit = c.bit(v, (p.p as u32).clamp(4, 65532));
    p.update(bit, 1000);
    bit
}

/// Notes all differences between `packed` and what zlib makes of `raw`, or (for a decoder) makes `packed` again.
/// Stops with None if the data is not what we think it is. With `few`, only a sample is looked at.
pub fn code<C: Coder>(c: &mut C, raw: &[u8], packed: &[u8], way: Way, window: usize, few: Option<(usize, &mut usize)>) -> Option<Vec<u8>> {
    let mut g = Guess::new(raw, way, window);
    let mut m = (way.ng > 0).then(|| Medium::new(raw, way.level, way.ng, way.feed as usize));
    let mut r = Reader { d: packed, at: 0, bits: 0, n: 0 };
    let mut w = Writer { out: Vec::new(), bits: 0, n: 0 };
    let mut n = Notes { hit: vec![NEW; 64], kind: vec![NEW; 64], len: vec![NEW; 1024], dist: vec![NEW; 64], near: [NEW; 2], tree: vec![NEW; 17 * 32] };
    let (mut a, mut b, mut tokens) = (Vec::new(), Vec::new(), Vec::new());
    let (mut p, mut old, mut kind_before, mut history, mut wrong) = (0, if way.wide { 32767 } else { 16383 }, 0, 0usize, 0);
    let (limit, count_wrong) = match few { Some((n, w)) => (n, Some(w)), None => (usize::MAX, None) };
    let size = |c: &mut C, k: &mut [Prob], v: usize, old: &mut usize| -> usize {
        if !flag(c, &mut k[0], v == *old) { *old = c.uniform(v as u32 >> 16, 65536) as usize * 65536 + c.uniform(v as u32 & 65535, 65536) as usize }
        *old
    };
    loop {
        crate::pool::hold();
        r.fill();
        let last = flag(c, &mut n.kind[8], !C::DECODES && r.get(1) == 1);
        let kind = tree(c, &mut n.kind[16 + 4 * kind_before..], 2, if C::DECODES { 0 } else { r.get(2) });
        kind_before = kind;
        w.put(last as u32, 1);
        w.put(kind as u32, 2);
        if kind == 0 {
            if !C::DECODES && r.get(r.n % 8) != 0 { return None }
            w.whole();
            r.fill();
            let len = if C::DECODES { 0 } else { let v = r.get(16); r.get(16); v };
            let len = size(c, &mut n.kind[1..], len, &mut old);
            if len > 65535 { return None }
            w.put(len as u32 | (len as u32 ^ 0xFFFF) << 16, 32);
            w.whole();
            w.out.extend_from_slice(raw.get(p..p + len)?);
            let at = r.at - r.n as usize / 8;
            r = Reader { d: packed, at: at + len, bits: 0, n: 0 };
            p += len;
            if p > 0 { g.insert(p - 1) }
            g.ready = None;
        } else if kind < 3 {
            let mut real = Trees::default();
            if !C::DECODES {
                if kind == 2 { real = read_trees(&mut r)? } else { (real.lengths, real.away) = usual() }
                table(&real.lengths, &mut a)?;
                table(&real.away, &mut b)?;
            }
            tokens.clear();
            let (mut often, mut often_away) = (vec![0u32; 286], vec![0u32; 30]);
            // A block ends with the data, or after as many tokens as the one before, or else its size is noted.
            // That comes first, so the encoder has to read ahead.
            let count = if C::DECODES { 0 } else {
                let (mut q, mut n) = (Reader { d: r.d, at: r.at, bits: r.bits, n: r.n }, 0usize);
                loop {
                    q.fill();
                    let s = q.symbol(&a)?;
                    if s == 256 { break }
                    if s > 256 { q.get(BEFORE.get(s - 257)?.1 as u32); let e = q.symbol(&b)?; q.get(AWAY.get(e)?.1 as u32); }
                    n += 1;
                    if q.over() { return None }
                }
                n
            };
            let to_end = flag(c, &mut n.kind[2], last && count != old);
            let count = if to_end { usize::MAX } else { size(c, &mut n.kind[3..], count, &mut old) };
            while tokens.len() < count && !(to_end && p == raw.len()) {
                if p >= raw.len() { return None }
                let guess = match &mut m { Some(m) => m.token(p), None => g.token(p) };
                let mut token = raw[p] as u32;
                if !C::DECODES {
                    r.fill();
                    let s = r.symbol(&a)?;
                    if s > 255 {
                        let (from, e) = *BEFORE.get(s.checked_sub(257)?)?;
                        let len = from as usize + r.get(e as u32);
                        if s == 284 && len == MOST { return None } // two ways to write this
                        let (from, e) = *AWAY.get(r.symbol(&b)?)?;
                        token = MATCH | (len as u32) << 16 | (from as u32 + r.get(e as u32) as u32 - 1);
                    }
                }
                let was = (guess >> 31) as usize;
                let hit = flag(c, &mut n.hit[was << 3 | history], token == guess);
                history = history << 1 & 7 | !hit as usize;
                if hit { token = guess } else {
                    wrong += 1;
                    if was == 0 || flag(c, &mut n.hit[16], token & MATCH != 0) {
                        let hint = if was == 1 { 1 } else { 0 };
                        let len = tree(c, &mut n.len[hint * 256..], 8, (token >> 16 & 511) as usize - if token & MATCH != 0 { LEAST } else { 0 }) + LEAST;
                        if len > raw.len() - p { return None }
                        let near = g.nearest(p, len);
                        let mut dist = (token & 32767) as usize + 1;
                        if near > 0 && flag(c, &mut n.near[hint], dist == near) { dist = near } else {
                            let e = tree(c, &mut n.dist[hint * 32..], 4, dist.ilog2().min(15) as usize);
                            dist = (1 << e) + c.uniform(dist as u32 & ((1 << e) - 1), 1 << e) as usize;
                        }
                        if dist > 32768 { return None }
                        token = MATCH | (len as u32) << 16 | (dist as u32 - 1);
                    } else { token = raw[p] as u32 }
                }
                match &mut m { Some(m) => m.follow(p, token, guess), None => g.follow(p, token, guess) }
                if token & MATCH == 0 { often[token as usize] += 1; p += 1 } else {
                    let len = (token >> 16 & 511) as usize;
                    often[257 + length_code(len)] += 1;
                    often_away[away_code((token & 32767) as usize + 1)] += 1;
                    p += len;
                }
                tokens.push(token);
                if tokens.len() >= limit { break }
            }
            if let Some(w) = count_wrong { *w = wrong; return None }
            often[256] = 1;
            if !C::DECODES { r.fill(); if r.symbol(&a)? != 256 || r.over() { return None } }
            if kind == 2 {
                let plan = arrange(build(&often, 15), build(&often_away, 15));
                if flag(c, &mut n.kind[5], real == plan) { real = plan } else {
                    // The lengths one by one, compared with the expected ones.
                    let sizes = [c.uniform(real.lengths.len().max(257) as u32 - 257, 32) as usize + 257, c.uniform(real.away.len().max(1) as u32 - 1, 32) as usize + 1];
                    if sizes[0] > 286 || sizes[1] > 30 { return None }
                    let mut own = [vec![0u8; sizes[0]], vec![0u8; sizes[1]]];
                    for (k, (own, plan)) in own.iter_mut().zip([&plan.lengths, &plan.away]).enumerate() {
                        let truth = [&real.lengths, &real.away][k];
                        for (i, o) in own.iter_mut().enumerate() {
                            let expected = plan.get(i).copied().unwrap_or(0) as usize;
                            *o = tree(c, &mut n.tree[expected * 32..], 4, truth.get(i).copied().unwrap_or(0) as usize) as u8;
                        }
                    }
                    let [lengths, away] = own;
                    let plan = arrange(lengths, away);
                    if flag(c, &mut n.kind[6], real == plan) { real = plan } else {
                        let k = c.uniform(real.small.len().max(4) as u32 - 4, 16) as usize + 4;
                        real.small.resize(k, 0);
                        for s in &mut real.small { *s = c.uniform(*s as u32, 8) as u8 }
                        let k = c.uniform(real.list.len() as u32, 512) as usize;
                        real.list.resize(k, (0, 0));
                        for (s, e) in &mut real.list { *s = c.uniform(*s as u32, 19) as u8; if *s > 15 { *e = c.uniform(*e as u32, 128) as u8 } }
                        (real.lengths, real.away) = (plan.lengths, plan.away);
                        if real.small.len() > 19 { return None }
                    }
                }
                w.trees(&real);
            } else if C::DECODES { (real.lengths, real.away) = usual() }
            let (x, y) = (codes(&real.lengths), codes(&real.away));
            let get = |t: &[(u32, u32)], k: usize| t.get(k).copied().unwrap_or((0, 0));
            for &k in &tokens {
                if k & MATCH == 0 { let e = get(&x, k as usize); w.put(e.0, e.1); continue }
                let (len, dist) = ((k >> 16 & 511) as usize, (k & 32767) as usize + 1);
                let q = length_code(len);
                let e = get(&x, 257 + q);
                w.put(e.0, e.1);
                w.put((len - BEFORE[q].0 as usize) as u32, BEFORE[q].1 as u32);
                let q = away_code(dist);
                let e = get(&y, q);
                w.put(e.0, e.1);
                w.put((dist - AWAY[q].0 as usize) as u32, AWAY[q].1 as u32);
            }
            let e = get(&x, 256);
            w.put(e.0, e.1);
        } else { return None }
        if last { break }
    }
    if p != raw.len() { return None }
    w.whole();
    Some(w.out)
}

/// The settings that fit best, judged by the first part of the data.
pub fn settle(raw: &[u8], packed: &[u8], window: usize, row: usize) -> Way {
    let few = &raw[..raw.len().min(3 << 20)];
    let mut best = (usize::MAX, Way { level: 6, filtered: false, wide: false, ng: 0, feed: 0 });
    for level in [6, 9, 1, 5, 4, 3, 2, 7, 8] {
        for (filtered, wide) in [(false, false), (true, false), (false, true), (true, true)] {
            if filtered && level < 4 { continue }
            let (way, mut wrong) = (Way { level, filtered, wide, ng: 0, feed: 0 }, usize::MAX);
            // The size of the blocks tells which table is used; a wrong one costs a little there.
            code(&mut Encoder::new(), few, packed, way, window, Some((12_000, &mut wrong)));
            if wrong < best.0 { best = (wrong, way) }
            if wrong == 0 { return way }
        }
    }
    // Is it zlib-ng? It always uses the largest window.
    if window == 32768 && best.0 > 60 {
        let row = row as u32;
        'all: for (levels, list) in [(&[6][..], &[(RLE, 0), (NONE, 0)][..]), (&[6, 4, 5, 3], &[(3, 0), (1, row), (1, 0), (3, row), (2, 0), (2, row)]), (&[6], &[(QUICK, 0), (QUICK, row), (FAST, 0), (FAST, row)])] {
            for &(ng, feed) in list { for &level in levels {
                let (way, mut wrong) = (Way { level, filtered: false, wide: true, ng, feed }, usize::MAX);
                code(&mut Encoder::new(), few, packed, way, window, Some((12_000, &mut wrong)));
                if wrong < best.0 { best = (wrong, way) }
                if wrong == 0 { break 'all }
            } }
        }
    }
    best.1
}

pub fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in d.chunks(5552) {
        for &x in part { a += x as u32; b += a }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}
