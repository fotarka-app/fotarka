//! What zlib-ng would do (v1.6). It is a faster zlib, and makes the PNG files of Windows 11, Pillow and .NET.
//! Written after zlib-ng 2.2 (zlib licence): deflate_medium.c, match_tpl.h and deflate.c.

const MATCH: u32 = 1 << 31;
const W: usize = 32768;
const AHEAD: usize = 262;
const FAR: usize = W - AHEAD;

#[derive(Clone, Copy, Default)]
struct M { from: usize, len: usize, at: usize, org: usize }

/// 1 to 3 are for levels 3 to 6.
pub const QUICK: u8 = 4; // level 1
pub const FAST: u8 = 5; // level 2
pub const RLE: u8 = 6; // only repeats of the byte before; of zlib too
pub const NONE: u8 = 7; // no matches at all

pub struct Medium<'a> {
    kind: u8,
    d: &'a [u8],
    lazy: usize,
    nice: usize,
    chain: usize,
    early: bool,
    crc: bool,
    head: Vec<u32>,
    prev: Vec<u32>,
    base: usize,    // where the window begins
    filled: usize,  // the end of what is in the window
    fed: usize,     // the end of what the program gave until now
    feed: usize,    // how much it gives at a time
    end: bool,
    now: usize,
    next: M,
    ready: Option<u32>,
    known: usize,   // all places before this were put into the lists
    lost: bool,     // after a wrong guess
}

/// CRC-32C of four bytes, as the processor does it. Older versions use this to find strings.
const fn crc32c(mut v: u32) -> u32 { let mut k = 0; while k < 32 { v = v >> 1 ^ if v & 1 > 0 { 0x82F6_3B78 } else { 0 }; k += 1 } v }
const CRC: [[u32; 256]; 4] = {
    let (mut t, mut b) = ([[0; 256]; 4], 0);
    while b < 4 { let mut k = 0; while k < 256 { t[b][k] = crc32c((k as u32) << (8 * b)); k += 1 } b += 1 }
    t
};

impl<'a> Medium<'a> {
    pub fn new(d: &'a [u8], level: u8, kind: u8, feed: usize) -> Self {
        // Windows 11 has a version with other numbers for the lower levels.
        let (lazy, nice, chain) = [[(6, 16, 6), (6, 32, 32)], [(12, 32, 24), (4, 16, 16)], [(16, 32, 32); 2], [(16, 128, 128); 2]][(level as usize).max(3) - 3][(kind == 3) as usize];
        let (lazy, nice, chain) = if kind == FAST { (4, 8, 4) } else { (lazy, nice, chain) };
        let crc = kind == 2 || kind == 3;
        let feed = if feed == 0 { d.len() } else { feed };
        Medium { kind, d, lazy, nice, chain, early: level < 5, crc, head: vec![0; 65536], prev: vec![0; W], base: 0, filled: 0, fed: feed.min(d.len()), feed, end: feed >= d.len(), now: 0, next: M::default(), ready: None, known: 0, lost: false }
    }
    /// Puts a place into the lists. Returns the last place with the same four bytes, or 0.
    #[inline(always)]
    fn put(&mut self, p: usize) -> usize {
        let v = match self.d.get(p..p + 4) { Some(b) => u32::from_le_bytes([b[0], b[1], b[2], b[3]]), None => (0..4).fold(0, |v, k| v | (self.d.get(p + k).copied().unwrap_or(0) as u32) << (8 * k)) };
        let h = if self.crc { let b = v.to_le_bytes(); (CRC[0][b[0] as usize] ^ CRC[1][b[1] as usize] ^ CRC[2][b[2] as usize] ^ CRC[3][b[3] as usize]) as usize & 65535 } else { v.wrapping_mul(2654435761) as usize >> 16 };
        let last = self.head[h] as usize;
        self.known = self.known.max(p + 1);
        if last != p { self.prev[p & (W - 1)] = last as u32; self.head[h] = p as u32 } else if self.lost { return self.old(self.prev[p & (W - 1)] as usize) }
        self.old(last)
    }
    #[inline(always)]
    fn old(&self, p: usize) -> usize { if p > self.base { p } else { 0 } }
    fn puts(&mut self, from: usize, n: usize) { for p in from..from + n { self.put(p); } }

    fn longest(&self, p: usize, mut at: usize, ahead: usize) -> (usize, usize) {
        let d = self.d;
        let most = (self.filled - p).min(258);
        let limit = self.base.max(p.saturating_sub(FAR));
        let (mut best, mut from, mut chain) = (2, 0, self.chain);
        let word = |k: usize, n: usize| d.get(k..k + n);
        loop {
            if at >= p { break }
            let n = if best < 4 { 2 } else if best < 8 { 4 } else { 8 };
            let shift = best + 1 - n;
            if word(at + shift, n) == word(p + shift, n) && word(at, n) == word(p, n) {
                let mut len = 0;
                while len + 8 <= most {
                    let v = u64::from_le_bytes(d[at + len..at + len + 8].try_into().unwrap()) ^ u64::from_le_bytes(d[p + len..p + len + 8].try_into().unwrap());
                    if v != 0 { len += v.trailing_zeros() as usize / 8; break }
                    len += 8;
                }
                if len + 8 > most { while len < most && d[at + len] == d[p + len] { len += 1 } }
                if len > best {
                    (best, from) = (len, at);
                    if len >= ahead || len >= self.nice { break }
                } else if self.early { break }
            }
            chain -= 1;
            if chain == 0 { break }
            at = self.prev[at & (W - 1)] as usize;
            if at <= limit { break }
        }
        (best, from)
    }
    fn look(&mut self, ahead: usize) -> M {
        let p = self.now;
        let at = if self.filled - p >= 4 { self.put(p) } else { 0 };
        let mut m = M { from: self.base, len: 1, at: p, org: p };
        if at > 0 && at < p && p - at <= FAR {
            let (len, from) = self.longest(p, at, ahead);
            if len >= 4 && from < p { (m.len, m.from) = (len, from) } else { m.from = from.max(self.base) }
        }
        m
    }
    /// The places inside a match.
    fn insert(&mut self, m: &M, ahead: usize) {
        if ahead <= m.len + 4 { return }
        if m.len < 4 {
            let (at, n) = (m.at + 1, m.len.wrapping_sub(1));
            if n > 0 && n < 4 && at >= m.org { if at + n > m.org { self.puts(at, n) } else { self.puts(at, m.org - at + 1) } }
            return;
        }
        if m.len <= 16 * self.lazy {
            let (at, n) = (m.at + 1, m.len - 1);
            if at >= m.org { if at + n > m.org { self.puts(at, n) } else { self.puts(at, m.org - at + 1) } } else if m.org < at + n { self.puts(m.org, at + n - m.org) }
        } else if m.at + m.len > self.base { self.put(m.at + m.len - 1); }
    }
    /// Moves the border between two matches to the left, if that saves the first one.
    fn fizzle(&self, a: &mut M, b: &mut M) {
        let (d, base) = (self.d, self.base);
        if a.len <= 1 || a.len > 1 + b.from - base || a.len > 1 + b.at - base { return }
        if d[b.from + 1 - a.len] != d[b.at + 1 - a.len] { return }
        let (mut c, mut n) = (*a, *b);
        let limit = base.max(b.at.saturating_sub(FAR));
        let mut changed = false;
        while n.from > base && d[n.from - 1] == d[n.at - 1] {
            if c.len < 1 || n.at <= limit || n.len >= 256 || n.from - base <= 1 { break }
            n.at -= 1;
            n.from -= 1;
            n.len += 1;
            c.len -= 1;
            changed = true;
        }
        if changed && c.len <= 1 && n.len != 2 { n.org += 1; *a = c; *b = n }
    }
    fn fill(&mut self) {
        loop {
            let mut more = 2 * W - (self.filled - self.base);
            if self.now - self.base >= W + FAR { self.base += W; more += W }
            if self.fed == self.filled { break }
            self.filled += more.min(self.fed - self.filled);
            if self.now > self.base && self.filled - self.now >= 3 { self.put(self.now - 1); }
            if self.filled - self.now >= AHEAD { break }
        }
    }
    fn step(&mut self) {
        if self.filled - self.now < AHEAD {
            loop {
                self.fill();
                if self.filled - self.now >= AHEAD || self.end { break }
                if self.fed < self.d.len() { self.fed = (self.fed + self.feed).min(self.d.len()) } else { self.end = true }
            }
            self.next.len = 0;
            if self.filled == self.now { return }
        }
        let ahead = self.filled - self.now;
        if self.kind >= QUICK { return self.simple(ahead) }
        let mut m = if !self.early && self.next.len > 0 { std::mem::take(&mut self.next) } else { self.look(ahead) };
        self.insert(&m, ahead);
        let p = m.at + m.len;
        self.next.len = 0;
        if !self.early && ahead > AHEAD && p - self.base < 2 * W - AHEAD && p < self.filled {
            let was = self.now;
            self.now = p;
            let mut n = self.look(ahead);
            if n.len >= 4 { self.fizzle(&mut m, &mut n) }
            self.next = n;
            self.now = was;
        }
        self.now += m.len;
        // (a match may have become nothing)
        self.ready = match m.len { 0 => None, 1..4 => Some(self.d[m.at] as u32), _ => Some(MATCH | (m.len as u32) << 16 | (m.at - m.from - 1) as u32) };
        self.lost = false;
    }
    fn simple(&mut self, ahead: usize) {
        let p = self.now;
        let (mut len, mut from) = (1, 0);
        if self.kind == QUICK && ahead >= 4 {
            let zero = self.base == 0 && p > 0 && p <= FAR && self.d[..4] == self.d[p..p + 4];
            from = self.put(p);
            if from == 0 && zero { from = self.base } // here the first place counts too
            if (from > 0 || zero) && from < p && p - from <= FAR {
                len = 0;
                while len < ahead.min(258) && self.d[from + len] == self.d[p + len] { len += 1 }
            }
        } else if self.kind == FAST {
            let m = self.look(ahead);
            (len, from) = (m.len, m.from);
            if len >= 4 {
                if len <= self.lazy && ahead - len >= 4 { self.puts(p + 1, len - 1) } else if p + len > self.base { self.put(p + len - 1); }
            }
        }
        self.now += if len < 4 { 1 } else { len };
        self.ready = Some(if len < 4 { self.d[p] as u32 } else { MATCH | (len as u32) << 16 | (p - from - 1) as u32 });
        self.lost = false;
    }
    pub fn token(&mut self, p: usize) -> u32 {
        if self.kind >= RLE {
            let d = self.d;
            if self.kind == RLE && p > 0 && d.len() - p >= 3 {
                let len = d[p..].iter().take(258).take_while(|v| **v == d[p - 1]).count();
                if len >= 3 { return MATCH | (len as u32) << 16 }
            }
            return d[p] as u32;
        }
        while self.ready.is_none() && self.now <= p { let n = self.now; self.step(); if self.now == n && self.next.len == 0 && self.ready.is_none() { break } }
        self.ready.unwrap_or(self.d[p] as u32)
    }
    /// This is what really happened at `p`.
    pub fn follow(&mut self, p: usize, token: u32, guess: u32) {
        self.ready = None;
        if token == guess || self.kind >= RLE { return }
        self.now = p + if token & MATCH > 0 { (token >> 16 & 511) as usize } else { 1 };
        while self.filled < self.now {
            let before = self.filled;
            if self.fed < self.now { self.fed = (self.fed + self.feed).min(self.d.len()) }
            self.fill();
            if self.filled == before && self.fed >= self.now { self.filled = self.fed.min(self.base + 2 * W) .max(self.now) }
        }
        self.next.len = 0;
        while self.known < self.now { self.put(self.known); }
        self.lost = true;
    }
}
