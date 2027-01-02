//! JPEG photos: undoes their last step (Huffman coding) and stores the same numbers with better predictions.
//! The original file is rebuilt to the last bit. Anything unusual gives an error, and the caller stores it another way.
use crate::{watch, bytes, jmodel, coder::*, pool::{inside, parallel, work}};

/// Pack JPEG with the strongest method: about 10 times slower, and only v1.6 and later can open it.
pub static SMALLEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const ZIGZAG: [usize; 64] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56,
    57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];
const ODD: &str = "This kind of JPEG has no special method.";

const MOST: usize = 1 << 24; // blocks: 2 GB of memory

type Block = [i16; 64]; // rows of 8, quantized

struct Component { id: u8, h: usize, v: usize, table: usize, quant: [i32; 64], wide: usize, high: usize, real: (usize, usize) }

type Huffman = ([u8; 17], Vec<u8>);

/// What the headers have said so far.
#[derive(Default)]
struct Headers {
    quant: [Option<[i32; 64]>; 4],
    tables: [Option<Huffman>; 8], // 0-3 DC, 4-7 AC
    restart: usize,
    parts: Vec<Component>,
    across: usize, // groups of blocks (MCU)
    down: usize,
    progressive: bool,
}

/// One pass over the picture: the components with their tables, the range of numbers, and the bits of them.
struct Scan { parts: Vec<(usize, usize, usize)>, first: usize, last: usize, high: u32, low: u32 }

fn two(d: &[u8], at: usize) -> Result<usize, String> {
    d.get(at..at + 2).map(|b| (b[0] as usize) << 8 | b[1] as usize).ok_or(ODD.into())
}

impl Headers {
    /// Reads headers from `at`. Returns the place after them, and the scan that starts there or None at the end.
    fn next(&mut self, d: &[u8], mut at: usize) -> Result<(usize, Option<Scan>), String> {
        let odd = || String::from(ODD);
        loop {
            if *d.get(at).ok_or_else(odd)? != 0xFF { return Err(odd()) }
            let kind = *d.get(at + 1).ok_or_else(odd)?;
            if kind == 0xFF { at += 1; continue }
            if kind == 0xD9 { return Ok((at, None)) }
            let n = two(d, at + 2)?;
            let mut s = d.get(at + 4..at + 2 + n.max(2)).ok_or_else(odd)?;
            at += 2 + n;
            match kind {
                0xDB => while !s.is_empty() {
                    let (wide, id) = ((s[0] >> 4) as usize, (s[0] & 15) as usize);
                    let size = 64 * (wide + 1);
                    if wide > 1 || id > 3 || s.len() < 1 + size { return Err(odd()) }
                    let mut q = [0i32; 64];
                    for k in 0..64 {
                        q[ZIGZAG[k]] = if wide == 1 { two(s, 1 + 2 * k)? as i32 } else { s[1 + k] as i32 }.max(1);
                    }
                    self.quant[id] = Some(q);
                    s = &s[1 + size..];
                },
                0xC4 => while !s.is_empty() {
                    let (class, id) = ((s[0] >> 4) as usize, (s[0] & 15) as usize);
                    if class > 1 || id > 3 || s.len() < 17 { return Err(odd()) }
                    let mut counts = [0u8; 17];
                    counts[1..].copy_from_slice(&s[1..17]);
                    let n: usize = counts.iter().map(|&c| c as usize).sum();
                    if n > 256 || s.len() < 17 + n { return Err(odd()) }
                    self.tables[class * 4 + id] = Some((counts, s[17..17 + n].to_vec()));
                    s = &s[17 + n..];
                },
                0xC0..=0xC2 => {
                    if s.len() < 6 || s[0] != 8 || !self.parts.is_empty() || s.len() < 6 + 3 * s[5] as usize { return Err(odd()) }
                    self.progressive = kind == 0xC2;
                    let (height, width, n) = (two(s, 1)?, two(s, 3)?, s[5] as usize);
                    let list: Vec<_> = (0..n).map(|k| { let p = &s[6 + 3 * k..]; (p[0], (p[1] >> 4) as usize, (p[1] & 15) as usize, p[2] as usize) }).collect();
                    if n == 0 || n > 4 || width == 0 || height == 0 || list.iter().any(|p| p.1 == 0 || p.2 == 0 || p.1 > 4 || p.2 > 4 || p.3 > 3) { return Err(odd()) }
                    let (hm, vm) = if n == 1 { (1, 1) } else { (list.iter().map(|p| p.1).max().unwrap(), list.iter().map(|p| p.2).max().unwrap()) };
                    self.across = width.div_ceil(8 * hm);
                    self.down = height.div_ceil(8 * vm);
                    for (id, h, v, table) in list {
                        let (h, v) = if n == 1 { (1, 1) } else { (h, v) };
                        let real = ((width * h).div_ceil(8 * hm), (height * v).div_ceil(8 * vm));
                        self.parts.push(Component { id, h, v, table, quant: [1; 64], wide: self.across * h, high: self.down * v, real });
                    }
                }
                0xDD => self.restart = two(s, 0)?,
                0xDA => {
                    let n = *s.first().ok_or_else(odd)? as usize;
                    if n == 0 || n > self.parts.len() || s.len() != 4 + 2 * n { return Err(odd()) }
                    let mut parts = Vec::new();
                    for k in 0..n {
                        let (id, t) = (s[1 + 2 * k], s[2 + 2 * k] as usize);
                        let c = self.parts.iter().position(|p| p.id == id).ok_or_else(odd)?;
                        if parts.iter().any(|p: &(usize, usize, usize)| p.0 >= c) || t >> 4 > 3 || t & 15 > 3 { return Err(odd()) }
                        parts.push((c, t >> 4, 4 + (t & 15)));
                    }
                    let e = &s[1 + 2 * n..];
                    let scan = Scan { parts, first: e[0] as usize, last: e[1] as usize, high: e[2] as u32 >> 4, low: e[2] as u32 & 15 };
                    let fine = if self.progressive {
                        scan.last < 64 && scan.first <= scan.last && scan.low < 14 && (scan.high == 0 || scan.high == scan.low + 1) && if scan.first == 0 { scan.last == 0 } else { n == 1 }
                    } else { (scan.first, scan.last, scan.high, scan.low) == (0, 63, 0, 0) };
                    let missing = |k: usize| self.tables[k].is_none();
                    if !fine || scan.parts.iter().any(|p| scan.first == 0 && scan.high == 0 && missing(p.1) || scan.last > 0 && missing(p.2)) { return Err(odd()) }
                    return Ok((at, Some(scan)));
                }
                0xC3..=0xCF | 0xD8 => return Err(odd()),
                _ => {}
            }
        }
    }
    fn set_quant(&mut self) -> Result<(), String> {
        for p in &mut self.parts { p.quant = self.quant[p.table].ok_or(ODD)? }
        Ok(())
    }
    fn blocks(&self) -> usize { self.parts.iter().map(|p| p.wide * p.high).sum() }
    fn empty(&self) -> Vec<Vec<Block>> { self.parts.iter().map(|p| vec![[0; 64]; p.wide * p.high]).collect() }

    /// Calls `f` for every block of a scan, in order: component, tables, place, and whether a new group or restart part begins.
    fn visit(&self, s: &Scan, mut f: impl FnMut(usize, usize, usize, usize, Option<usize>) -> Result<(), String>) -> Result<(), String> {
        let single = s.parts.len() == 1;
        let (across, down) = if single { self.parts[s.parts[0].0].real } else { (self.across, self.down) };
        for m in 0..across * down {
            let mut fresh = (self.restart > 0 && m > 0 && m % self.restart == 0).then(|| (m / self.restart - 1) % 8);
            for &(c, dc, ac) in &s.parts {
                let p = &self.parts[c];
                let (h, v) = if single { (1, 1) } else { (p.h, p.v) };
                for q in 0..h * v {
                    f(c, dc, ac, (m / across * v + q / h) * p.wide + m % across * h + q % h, fresh.take())?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) struct Bits<'a> { pub d: &'a [u8], pub at: usize, pub bits: u64, pub n: u32 }

impl Bits<'_> {
    #[inline(always)]
    pub fn fill(&mut self) {
        if let Some(b) = self.d.get(self.at..self.at + 4) {
            // Four bytes at once if none of them is FF.
            let v = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            if self.n <= 32 && v & 0x8080_8080 & (v & 0x7F7F_7F7F).wrapping_add(0x0101_0101) == 0 {
                self.bits = self.bits << 32 | v as u64;
                self.n += 32;
                self.at += 4;
                return;
            }
        }
        self.fill_slowly();
    }
    #[inline(never)]
    fn fill_slowly(&mut self) {
        while self.n <= 48 {
            let b = match self.d.get(self.at) {
                Some(&0xFF) => if self.d.get(self.at + 1) == Some(&0) { self.at += 2; 0xFF } else { break },
                Some(&b) => { self.at += 1; b }
                None => break,
            };
            self.bits = self.bits << 8 | b as u64;
            self.n += 8;
        }
    }
    fn take(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 { return Ok(0) }
        if self.n < n { return Err(ODD.into()) }
        self.n -= n;
        Ok((self.bits >> self.n) as u32 & ((1u32 << n) - 1))
    }
    pub fn symbol(&mut self, table: &[u16]) -> Result<u8, String> {
        if self.n < 32 { self.fill() }
        let next = if self.n >= 16 { self.bits >> (self.n - 16) } else { self.bits << (16 - self.n) } as usize & 0xFFFF;
        let e = table[next];
        if e == 0 { return Err(ODD.into()) }
        self.take((e & 31) as u32)?;
        Ok((e >> 5) as u8)
    }
    pub fn number(&mut self, size: u32) -> Result<i32, String> {
        if size == 0 { return Ok(0) }
        let v = self.take(size)? as i32;
        Ok(if v >> (size - 1) == 0 { v - (1 << size) + 1 } else { v })
    }
    /// The bits up to the next whole byte must all be the same.
    pub fn end(&mut self, pad: &mut Option<bool>) -> Result<(), String> {
        let n = self.n % 8;
        if n > 0 {
            let v = self.take(n)?;
            let one = v != 0;
            if (one && v != (1 << n) - 1) || pad.is_some_and(|p| p != one) { return Err(ODD.into()) }
            *pad = Some(one);
        }
        if self.n > 0 { return Err(ODD.into()) }
        Ok(())
    }
}

pub(crate) fn quick_table(t: &([u8; 17], Vec<u8>)) -> Result<Vec<u16>, String> {
    let mut out = vec![0u16; 65536];
    let (mut code, mut k) = (0usize, 0);
    for n in 1..=16usize {
        for _ in 0..t.0[n] {
            let (a, b) = (code << (16 - n), (code + 1) << (16 - n));
            if b > 65536 { return Err(ODD.into()) }
            out[a..b].fill((t.1[k] as u16) << 5 | n as u16);
            k += 1;
            code += 1;
        }
        code <<= 1;
    }
    Ok(out)
}

pub(crate) fn codes(t: &([u8; 17], Vec<u8>)) -> [(u32, u32); 256] {
    let mut out = [(0, 0); 256];
    let (mut code, mut k) = (0u32, 0);
    for n in 1..=16 {
        for _ in 0..t.0[n] {
            out[t.1[k] as usize] = (code, n as u32);
            k += 1;
            code += 1;
        }
        code <<= 1;
    }
    out
}

/// Reads one scan into the blocks. Returns the place after it.
fn read(d: &[u8], at: usize, l: &Headers, s: &Scan, blocks: &mut [Vec<Block>], pad: &mut Option<bool>) -> Result<usize, String> {
    let mut tables: Vec<Vec<u16>> = vec![Vec::new(); 8];
    for p in &s.parts {
        for k in [p.1, p.2] { if let (true, Some(t)) = (tables[k].is_empty(), &l.tables[k]) { tables[k] = quick_table(t)? } }
    }
    let odd = || String::from(ODD);
    let mut b = Bits { d, at, bits: 0, n: 0 };
    let (mut last, mut skip) = ([0i32; 4], 0u32); // blocks that have no more numbers
    l.visit(s, |c, dc, ac, i, fresh| {
        if let Some(r) = fresh {
            if skip > 0 { return Err(odd()) }
            b.end(pad)?;
            if d.get(b.at..b.at + 2) != Some(&[0xFF, 0xD0 + r as u8]) { return Err(odd()) }
            b.at += 2;
            last = [0; 4];
        }
        let block = &mut blocks[c][i];
        let mut z = s.first;
        if z == 0 {
            if s.high > 0 {
                b.fill();
                block[0] |= (b.take(1)? << s.low) as i16;
            } else {
                let size = b.symbol(&tables[dc])? as u32;
                if size > 11 { return Err(odd()) }
                last[c] += b.number(size)?;
                block[0] = i16::try_from(last[c] << s.low).map_err(|_| odd())?;
            }
            z = 1;
        }
        if s.last == 0 { return Ok(()) }
        let one = 1i16 << s.low;
        let better = |b: &mut Bits, v: &mut i16| -> Result<(), String> { // one more bit of a known number
            if b.n < 8 { b.fill() }
            if b.take(1)? == 1 { *v += if *v < 0 { -one } else { one } }
            Ok(())
        };
        while z <= s.last && skip == 0 {
            let code = b.symbol(&tables[ac])?;
            let (mut run, size) = ((code >> 4) as usize, (code & 15) as u32);
            if size == 0 && run < 15 {
                if run > 0 && !l.progressive { return Err(odd()) }
                b.fill();
                skip = (1 << run) + b.take(run as u32)?;
                break;
            }
            if s.high == 0 {
                z += run;
                if size > 0 {
                    if z > s.last || size > 10 { return Err(odd()) }
                    block[ZIGZAG[z]] = (b.number(size)? << s.low) as i16;
                }
                z += 1;
            } else {
                if size > 1 { return Err(odd()) }
                let new = if size == 1 { if b.take(1)? == 1 { one } else { -one } } else { 0 };
                while z <= s.last {
                    let v = &mut block[ZIGZAG[z]];
                    if *v != 0 { better(&mut b, v)? } else {
                        if run == 0 { *v = new; z += 1; break }
                        run -= 1;
                    }
                    z += 1;
                }
            }
        }
        if skip > 0 {
            if s.high > 0 { while z <= s.last { let v = &mut block[ZIGZAG[z]]; if *v != 0 { better(&mut b, v)? } z += 1 } }
            skip -= 1;
        }
        Ok(())
    })?;
    if skip > 0 { return Err(odd()) }
    b.end(pad)?;
    Ok(b.at)
}

struct Writer<'a> { out: &'a mut Vec<u8>, bits: u64, n: u32, skip: u32, later: Vec<u8> }

impl Writer<'_> {
    #[inline(always)]
    fn put(&mut self, v: u32, size: u32) {
        self.bits = self.bits << size | v as u64;
        self.n += size;
        if self.n >= 32 {
            self.n -= 32;
            let v = (self.bits >> self.n) as u32;
            if v & 0x8080_8080 & (v & 0x7F7F_7F7F).wrapping_add(0x0101_0101) == 0 { self.out.extend_from_slice(&v.to_be_bytes()) } else {
                for b in v.to_be_bytes() { self.out.push(b); if b == 0xFF { self.out.push(0) } }
            }
        }
    }
    fn code(&mut self, c: (u32, u32)) { self.put(c.0, c.1) }
    fn fill(&mut self, pad: bool) {
        let k = (8 - self.n % 8) % 8;
        self.put(if pad { (1 << k) - 1 } else { 0 }, k);
        while self.n > 0 {
            self.n -= 8;
            let b = (self.bits >> self.n) as u8;
            self.out.push(b);
            if b == 0xFF { self.out.push(0) }
        }
    }
    fn bits(&mut self, list: &[u8]) { for &b in list { self.put(b as u32, 1) } }
    /// The blocks without more numbers, and the single bits that were kept for after them.
    fn skipped(&mut self, ac: &[(u32, u32); 256]) {
        if self.skip > 0 {
            let n = 31 - self.skip.leading_zeros();
            self.code(ac[(n << 4) as usize]);
            self.put(self.skip & ((1 << n) - 1), n);
            self.skip = 0;
            let list = std::mem::take(&mut self.later);
            self.bits(&list);
        }
    }
}

/// Writes a scan again, in the way of the usual encoders (libjpeg).
fn write(l: &Headers, s: &Scan, blocks: &[Vec<Block>], pad: bool, out: &mut Vec<u8>) {
    let tables: Vec<_> = l.tables.iter().map(|t| t.as_ref().map(codes).unwrap_or([(0, 0); 256])).collect();
    let mut w = Writer { out, bits: 0, n: 0, skip: 0, later: Vec::new() };
    let mut last = [0i32; 4];
    let sized = |v: i32| { let s = 32 - v.unsigned_abs().leading_zeros(); (s, (if v < 0 { v - 1 } else { v }) as u32 & ((1u32 << s) - 1)) };
    let end = s.parts[0].2;
    let _ = l.visit(s, |c, dc, ac, i, fresh| {
        if let Some(r) = fresh {
            w.skipped(&tables[end]);
            w.fill(pad);
            w.out.extend_from_slice(&[0xFF, 0xD0 + r as u8]);
            last = [0; 4];
        }
        let (block, ac) = (&blocks[c][i], &tables[ac]);
        if s.first == 0 {
            let v = block[0] as i32 >> s.low;
            if s.high > 0 { w.put(v as u32 & 1, 1) } else {
                let (size, bits) = sized(v - last[c]);
                last[c] = v;
                w.code(tables[dc][size as usize & 255]);
                w.put(bits, size);
            }
        }
        if s.last == 0 { return Ok(()) }
        let mut run = 0;
        if s.high == 0 {
            for z in s.first.max(1)..=s.last {
                let v = block[ZIGZAG[z]] as i32;
                let v = if v < 0 { -(-v >> s.low) } else { v >> s.low };
                if v == 0 { run += 1; continue }
                w.skipped(ac);
                while run > 15 { w.code(ac[0xF0]); run -= 16 }
                let (size, v) = sized(v);
                let c = ac[(run << 4 | size as usize) & 255];
                w.put(c.0 << size | v, c.1 + size);
                run = 0;
            }
            if run > 0 {
                w.skip += 1;
                if w.skip == 0x7FFF || !l.progressive { w.skipped(ac) }
            }
            return Ok(());
        }
        // One more bit of the numbers that are known, and the numbers that become 1.
        let size = |z: usize| (block[ZIGZAG[z]].unsigned_abs() >> s.low) as u32;
        let new = (s.first..=s.last).rev().find(|&z| size(z) == 1).unwrap_or(0);
        let mut mine: Vec<u8> = Vec::new();
        for z in s.first..=s.last {
            let v = size(z);
            if v == 0 { run += 1; continue }
            while run > 15 && z <= new {
                w.skipped(ac);
                w.code(ac[0xF0]);
                run -= 16;
                w.bits(&mine);
                mine.clear();
            }
            if v > 1 { mine.push(v as u8 & 1); continue }
            w.skipped(ac);
            w.code(ac[(run << 4 | 1) & 255]);
            w.put((block[ZIGZAG[z]] > 0) as u32, 1);
            w.bits(&mine);
            mine.clear();
            run = 0;
        }
        if run > 0 || !mine.is_empty() {
            w.skip += 1;
            w.later.extend_from_slice(&mine);
            if w.skip == 0x7FFF || w.later.len() > 1000 - 64 + 1 { w.skipped(ac) }
        }
        Ok(())
    });
    w.skipped(&tables[end]);
    w.fill(pad);
}

// ---- the model: numbers inside the block first, then its edges, then its brightness (as in Dropbox' Lepton)

const COS: [i32; 32] = { // cos(k pi / 16) * 8192
    const Q: [i32; 9] = [8192, 8035, 7568, 6811, 5793, 4551, 3135, 1598, 0];
    let mut t = [0; 32];
    let mut k = 0;
    while k < 32 {
        let a = if k <= 16 { k } else { 32 - k };
        t[k] = if a <= 8 { Q[a] } else { -Q[16 - a] };
        k += 1;
    }
    t
};

/// The waves that a block is made of: WAVES[u][x], as exact fractions so that every computer has the same numbers.
const WAVES: [[f32; 8]; 8] = {
    let mut t = [[0.0; 8]; 8];
    let mut u = 0;
    while u < 8 {
        let mut x = 0;
        while x < 8 {
            t[u][x] = if u == 0 { 5793.0 } else { COS[(2 * x + 1) * u % 32] as f32 } / 8192.0;
            x += 1;
        }
        u += 1;
    }
    t
};

/// What a block's neighbours need to know about it.
#[derive(Clone, Copy)]
struct Seen { inner: u8, edge: [u8; 2], low: [i32; 16], right: [i32; 16] } // two last rows and columns, brightness * 8

const NONE: Seen = Seen { inner: 0, edge: [0; 2], low: [0; 16], right: [0; 16] };

/// How likely each group is: the chance (of 32767) that the number is in group 0, up to group 1, up to group 2...
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Chances { upto: [i16; 16], n: i16 }

/// Every size keeps a small chance.
const LEAST: [u16; 16] = {
    let mut t = [0; 16];
    let mut k = 0;
    while k < 16 { t[k] = (k as u16 + 1) * 24; k += 1 }
    t
};

fn first_chances() -> Chances {
    let mut upto = [32767i16; 16];
    for k in 0..15 { upto[k] = (32767 - (32767 >> (k + 1))) as i16 }
    Chances { upto, n: 0 }
}

struct Model {
    counts: Vec<Prob>,
    size: [Vec<Chances>; WAYS],
    weights: Vec<[f32; WAYS]>,
    sign: Vec<Prob>,
    step: [i16; 512],
    goal: [[i16; 16]; 16],
}

/// A number is one of 16 groups; inside a group all numbers are about equally likely.
const FIRST: [u32; 16] = [0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 64, 128, 256, 512, 1024];
const COUNT: [u32; 16] = [1, 1, 1, 1, 2, 2, 4, 4, 8, 8, 32, 64, 128, 256, 512, 3072];
const GROUP: [u8; 32] = [0, 1, 2, 3, 4, 4, 5, 5, 6, 6, 6, 6, 7, 7, 7, 7, 8, 8, 8, 8, 8, 8, 8, 8, 9, 9, 9, 9, 9, 9, 9, 9];
const MIX: f32 = 0.02;
const LONG: i16 = 400;
const WAYS: usize = 3; // distributions that are combined

/// `level` for all numbers up to 127; larger ones are the same.
const LEVELS: [u8; 128] = {
    let mut t = [0; 128];
    let mut k = 0;
    while k < 128 { t[k] = slow_level(k as i32) as u8; k += 1 }
    t
};

#[inline(always)]
fn level(v: i32) -> usize { LEVELS[v.clamp(0, 127) as usize] as usize }

const fn slow_level(v: i32) -> usize { // 0, 1, 2, 3, 4, 5-6, 7-8, 9-12, ...
    match v { 0..=4 => v as usize, 5..=6 => 5, 7..=8 => 6, 9..=12 => 7, 13..=20 => 8, 21..=40 => 9, 41..=100 => 10, _ => 11 }
}

#[inline(always)]
fn single<C: Coder>(c: &mut C, slot: &mut Prob, bit: bool) -> bool {
    let bit = c.bit(bit, (slot.p as u32).clamp(64, 65536 - 64));
    slot.update(bit, 250);
    bit
}

impl Model {
    fn new() -> Self {
        Model { counts: vec![NEW; 3 * 64 * 128], size: std::array::from_fn(|_| vec![first_chances(); 64 * 256]), weights: vec![[1.0 / WAYS as f32; WAYS]; 64 * 4], sign: vec![NEW; 65 * 27],
            step: std::array::from_fn(|n| (32768.0 / (n as f32 + 1.6)).min(20000.0) as i16),
            goal: std::array::from_fn(|s| std::array::from_fn(|k| if k < s { 0 } else { 32767 })) }
    }
    #[inline(always)]
    fn count<C: Coder>(&mut self, c: &mut C, kind: usize, ctx: usize, value: usize, bits: usize) -> usize {
        let mut node = 1;
        for k in (0..bits).rev() {
            let slot = &mut self.counts[(kind * 64 + ctx.min(63)) * 128 + node];
            node = node * 2 | single(c, slot, value >> k & 1 == 1) as usize;
        }
        node - (1 << bits)
    }
    /// A number with its sign. `sign` tells what the sign may depend on; without it both are equally likely.
    #[inline(always)]
    fn number<C: Coder, const AVX: bool>(&mut self, c: &mut C, at: usize, ctx: [usize; WAYS], set: usize, sign: Option<usize>, value: i32) -> i32 {
        let v = value.unsigned_abs();
        let group = if v < 32 { GROUP[v as usize] as usize } else { (36 - v.leading_zeros() as usize).min(15) };
        let mut d = [std::ptr::null_mut::<Chances>(); WAYS];
        for k in 0..WAYS { d[k] = &mut self.size[k][at << 8 | ctx[k] & 255] }
        let w = &mut self.weights[at * 4 + set];
        let mut part = [0i32; WAYS];
        for k in 0..WAYS { part[k] = (w[k] * 64000.0) as i32 }
        // SAFETY: the pointers lead to different tables.
        let d: [&mut Chances; WAYS] = unsafe { std::array::from_fn(|k| &mut *d[k]) };
        let mut sum = [0u16; 16];
        #[cfg(target_arch = "x86_64")]
        if AVX {
            use std::arch::x86_64::*;
            // SAFETY: AVX is only true on a processor that has it; every place is 32 bytes.
            unsafe {
                let mut s = _mm256_loadu_si256(LEAST.as_ptr().cast());
                for k in 0..WAYS {
                    let u = _mm256_slli_epi16(_mm256_loadu_si256(d[k].upto.as_ptr().cast()), 1);
                    s = _mm256_add_epi16(s, _mm256_mulhi_epu16(u, _mm256_set1_epi16(part[k] as i16)));
                }
                _mm256_storeu_si256(sum.as_mut_ptr().cast(), s);
            }
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: every ARM processor with 64 bits has these instructions; every place is 32 bytes.
        unsafe {
            use std::arch::aarch64::*;
            for h in 0..2 {
                let mut s = vreinterpretq_s16_u16(vld1q_u16(LEAST.as_ptr().add(h * 8)));
                for k in 0..WAYS { // 2 * u * part >> 16; for a `part` of 32768 and more, which is negative here, 2 * u is missing
                    let u = vld1q_s16(d[k].upto.as_ptr().cast::<i16>().add(h * 8));
                    s = vmlaq_s16(vaddq_s16(s, vqdmulhq_n_s16(u, part[k] as i16)), u, vdupq_n_s16((part[k] >> 15 << 1) as i16));
                }
                vst1q_u16(sum.as_mut_ptr().add(h * 8), vreinterpretq_u16_s16(s));
            }
        }
        if !AVX && cfg!(not(target_arch = "aarch64")) {
            sum = LEAST;
            for k in 0..WAYS { for i in 0..16 { sum[i] += ((d[k].upto[i] as i32 * 2 * part[k]) >> 16) as u16 } }
        }
        let total = sum[15] as u32;
        let n = if C::DECODES { let t = c.target(total); let mut n = 0; for i in 0..15 { n += (sum[i] as u32 <= t) as usize } n } else { group };
        let from = if n > 0 { sum[n - 1] as u32 } else { 0 };
        c.interval(from, sum[n] as u32 - from, total);
        // Trust the distributions that were right, and let all of them learn.
        let mut p = [0f32; WAYS];
        let mut mean = 0f32;
        for k in 0..WAYS { p[k] = (d[k].upto[n] as i32 - if n > 0 { d[k].upto[n - 1] as i32 } else { 0 } + 8) as f32; mean += p[k] * w[k] }
        let (f, mut all) = (MIX / mean, 0f32);
        for k in 0..WAYS { w[k] = (w[k] * (1.0 - MIX + p[k] * f)).max(0.004); all += w[k] }
        let all = 1.0 / all;
        let goal = &self.goal[n];
        for k in 0..WAYS {
            w[k] *= all;
            let s = self.step[d[k].n as usize & 511] as i32;
            d[k].n = (d[k].n + 1).min(LONG);
            #[cfg(target_arch = "x86_64")]
            if AVX {
                use std::arch::x86_64::*;
                // SAFETY: as above.
                unsafe {
                    let u = _mm256_loadu_si256(d[k].upto.as_ptr().cast());
                    let e = _mm256_sub_epi16(_mm256_loadu_si256(goal.as_ptr().cast()), u);
                    _mm256_storeu_si256(d[k].upto.as_mut_ptr().cast(), _mm256_add_epi16(u, _mm256_mulhrs_epi16(e, _mm256_set1_epi16(s as i16))));
                }
                continue;
            }
            #[cfg(target_arch = "aarch64")]
            // SAFETY: as above.
            unsafe {
                use std::arch::aarch64::*;
                for h in 0..2 {
                    let at = d[k].upto.as_mut_ptr().cast::<i16>().add(h * 8);
                    let u = vld1q_s16(at);
                    vst1q_s16(at, vaddq_s16(u, vqrdmulhq_n_s16(vsubq_s16(vld1q_s16(goal.as_ptr().cast::<i16>().add(h * 8)), u), s as i16)));
                }
            }
            #[cfg(not(target_arch = "aarch64"))]
            for i in 0..16 { d[k].upto[i] += (((((goal[i] as i32 - d[k].upto[i] as i32) * s) >> 14) + 1) >> 1) as i16 }
        }
        if n == 0 { return 0 }
        let (first, count) = (FIRST[n], COUNT[n]);
        let (inside, minus) = match sign {
            None => { let r = c.uniform((v.wrapping_sub(first)) << 1 | (value < 0) as u32, count * 2); (r >> 1, r & 1 == 1) }
            Some(s) => {
                let minus = single(c, &mut self.sign[at * 27 + s], value < 0);
                (if count > 1 { c.uniform(v.wrapping_sub(first), count) } else { 0 }, minus)
            }
        };
        let v = (first + inside) as i32;
        if minus { -v } else { v }
    }
}

/// Codes the rows from..to (in groups) of all components in place.
fn code<C: Coder>(c: &mut C, t: &Tables, l: &Headers, blocks: &mut [&mut [Block]], best: bool) {
    if best {
        let mut parts: Vec<_> = blocks.iter_mut().zip(&l.parts).map(|(b, p)| jmodel::Part { wide: p.wide, h: p.h, v: p.v, quant: p.quant, blocks: b }).collect();
        return jmodel::code(c, t, &mut parts);
    }
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && std::env::var_os("FOTARKA_NO_AVX2").is_none() {
        // SAFETY: the processor has AVX2. Whole numbers and single steps give the same result either way.
        return unsafe { code_avx2(c, l, blocks) };
    }
    model::<C, false>(c, l, blocks)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn code_avx2<C: Coder>(c: &mut C, l: &Headers, blocks: &mut [&mut [Block]]) {
    model::<C, true>(c, l, blocks)
}

#[inline(always)]
fn model<C: Coder, const AVX: bool>(c: &mut C, l: &Headers, blocks: &mut [&mut [Block]]) {
    let show = watch::on();
    let (most_h, most_v) = (l.parts.iter().map(|p| p.h).max().unwrap_or(1), l.parts.iter().map(|p| p.v).max().unwrap_or(1));
    for (part, (p, blocks)) in l.parts.iter().zip(blocks).enumerate() {
        let (sx, sy) = (most_h / p.h, most_v / p.v);
        let mut m = Model::new();
        let mut seen = vec![NONE; p.wide * 2];
        let mut misses = vec![0i32; p.wide * 2];
        let rows = blocks.len() / p.wide;
        let q: [f32; 64] = std::array::from_fn(|k| p.quant[k] as f32);
        let inverse: [f32; 64] = std::array::from_fn(|k| 1.0 / (WAVES[0][0] * q[k]));
        for y in 0..rows {
            crate::pool::hold();
            let (now, up) = ((y & 1) * p.wide, (y + 1 & 1) * p.wide);
            for x in 0..p.wide {
                let i = y * p.wide + x;
                let zero = [0i16; 64];
                let above = if y > 0 { blocks[i - p.wide] } else { zero };
                let left = if x > 0 { blocks[i - 1] } else { zero };
                let corner = if x > 0 && y > 0 { blocks[i - p.wide - 1] } else { zero };
                let (sa, sl) = (if y > 0 { seen[up + x] } else { NONE }, if x > 0 { seen[now + x - 1] } else { NONE });
                let around = |a: u8, b: u8| match (x > 0, y > 0) { (true, true) => (a as usize + b as usize + 1) / 2, (true, false) => b as usize, _ => a as usize };
                let b = &mut blocks[i];
                let before = if show { c.bits() } else { 0.0 };

                // inside: 7 x 7
                let is = |b: &Block, k: usize| (b[k] != 0) as usize;
                let mut inner = 0;
                for z in 1..64 { let k = ZIGZAG[z]; if k > 7 && k & 7 != 0 { inner += is(b, k) } }
                let inner = m.count(c, 0, around(sa.inner, sl.inner), inner, 6).min(49);
                let mut left_over = inner;
                let mut z = 1;
                while left_over > 0 && z < 64 {
                    let k = ZIGZAG[z];
                    z += 1;
                    if k < 8 || k & 7 == 0 { continue }
                    let abs = |b: &Block, k: usize| b[k].unsigned_abs() as i32;
                    let near = level((abs(&above, k) * 13 + abs(&left, k) * 13 + abs(&corner, k) * 6 + 8) / 16);
                    let (u, v) = (k & 7, k >> 3);
                    let before = if u > 1 { abs(b, k - 1) } else { 0 } + if v > 1 { abs(b, k - 8) } else { 0 };
                    let far = if u > 2 { abs(b, k - 2) } else { 0 } + if v > 2 { abs(b, k - 16) } else { 0 } + if u > 1 && v > 1 { abs(b, k - 9) } else { 0 };
                    let many = level(left_over as i32).min(11);
                    let ctx = [near * 16 + many, level(before) * 16 + level(far), left_over.min(49)];
                    let got = m.number::<C, AVX>(c, k, ctx, (left_over > 8) as usize, None, b[k] as i32);
                    b[k] = got as i16;
                    left_over -= (got != 0) as usize;
                }

                // edges, guessed from the picture going on smoothly from the block before
                let mut edge = [0u8; 2];
                let mut sums = [[0f32; 8]; 2]; // how much of each wave fits to the block at the left, and above
                if x > 0 {
                    for k in 1..8 {
                        let mut s = [0f32; 8];
                        for u in 0..8 { let a = k * 8 + u; s[u] = left[a] as f32 * q[a] * WAVES[u][7] - if u > 0 { b[a] as f32 * q[a] * WAVES[u][0] } else { 0.0 } }
                        sums[0][k] = ((s[0] + s[1]) + (s[2] + s[3])) + ((s[4] + s[5]) + (s[6] + s[7]));
                    }
                }
                if y > 0 {
                    for v in 0..8 {
                        let (e, f) = (WAVES[v][7], if v > 0 { WAVES[v][0] } else { 0.0 });
                        for k in 0..8 { let a = v * 8 + k; sums[1][k] += above[a] as f32 * q[a] * e - b[a] as f32 * q[a] * f }
                    }
                }
                for side in 0..2 {
                    let step = if side == 0 { 8 } else { 1 };
                    let mut n = 0;
                    for k in 1..8 { n += is(b, k * step) }
                    let ctx = level(inner as i32) * 4 + around(sa.edge[side], sl.edge[side]) / 2;
                    let mut n = m.count(c, 1 + side, ctx, n, 3);
                    edge[side] = n as u8;
                    for k in 1..8 {
                        if n == 0 { break }
                        let at = k * step;
                        let sum = sums[side][k] * inverse[at];
                        let guess = sum.clamp(-2000.0, 2000.0) as i32;
                        let fine = (sum.abs() * 4.0).min(2000.0) as i32;
                        let abs = |b: &Block, k: usize| b[k].unsigned_abs() as i32;
                        let mean = (abs(&above, at) + abs(&left, at) + 1) / 2;
                        let before = if k > 1 { abs(b, at - step) } else { 0 };
                        let ctx = [level(guess.abs()) * 16 + n, level(mean) * 16 + level(before), n * 16 + level(inner as i32)];
                        let sure = level(fine).min(8);
                        let sign = if fine == 0 { 0 } else { 9 * (1 + (sum < 0.0) as usize) + sure };
                        let got = m.number::<C, AVX>(c, at, ctx, 2 + side, Some(sign), b[at] as i32);
                        b[at] = got as i16;
                        n -= (got != 0) as usize;
                    }
                }

                // brightness: continue the slopes of the neighbours
                let mut half = [[0f32; 8]; 8];
                for v in 0..8 {
                    for u in 0..8 {
                        let k = v * 8 + u;
                        if k == 0 || b[k] == 0 { continue }
                        let f = b[k] as f32 * q[k];
                        for x in 0..8 { half[v][x] += f * WAVES[u][x] }
                    }
                }
                let mut px = [0i32; 64]; // brightness * 8, without the mean
                for y in 0..8 {
                    let mut s = [0f32; 8];
                    for v in 0..8 { let f = WAVES[v][y]; for x in 0..8 { s[x] += half[v][x] * f } }
                    for x in 0..8 { px[y * 8 + x] = (s[x] * 2.0) as i32 }
                }
                let mut guesses = [0i32; 16];
                let mut n = 0;
                if y > 0 { for k in 0..8 {
                    let (a, b, c, d) = (sa.low[k], sa.low[8 + k], px[k], px[8 + k]);
                    guesses[n] = b + (b - a) / 2 - c + (d - c) / 2;
                    n += 1;
                } }
                if x > 0 { for k in 0..8 {
                    let (a, b, c, d) = (sl.right[k], sl.right[8 + k], px[8 * k], px[8 * k + 1]);
                    guesses[n] = b + (b - a) / 2 - c + (d - c) / 2;
                    n += 1;
                } }
                let g = &mut guesses[..n];
                g.sort_unstable();
                let (mean, spread) = if n == 0 { (0, 0) } else { (g[n / 4..n - n / 4].iter().sum::<i32>() / (n - n / 4 * 2) as i32, g[n - 1 - n / 8] - g[n / 8]) };
                let guess = mean.clamp(-20000, 20000).div_euclid(p.quant[0]).clamp(-2047, 2047); // the first number is 8 times the mean
                let miss = (if y > 0 { misses[up + x] } else { 0 } + if x > 0 { misses[now + x - 1] } else { 0 } + 1) / 2;
                let s = level(spread / p.quant[0].max(1));
                let ctx = [s * 16 + level(miss), level(miss) * 16 + level(inner as i32), s * 16 + level(inner as i32)];
                let d = m.number::<C, AVX>(c, 0, ctx, 0, None, b[0] as i32 - guess);
                b[0] = (guess + d) as i16;
                misses[now + x] = d.abs();
                if show {
                    // The first number of a block is its mean.
                    let light = |v: i32| (v * p.quant[0]) as f32 / 8.0 + if part == 0 || l.parts.len() != 3 { 128.0 } else { 0.0 };
                    let bits = c.bits() - before;
                    if part < 3 { watch::block(x * sx, y * sy, sx, sy, part, light(b[0] as i32), light(guess), bits) }
                    if part == 0 {
                        watch::row(y * sy, (y + 1) * sy);
                        if watch::wants_cell(x * sx, y * sy) { watch::look(x * sx * 8, y * sy * 8, light(guess), light(b[0] as i32), bits, &[(0, -1), (1, 0)], &[(x > 0) as u8 as f32 / n.max(8) as f32 * 8.0, (y > 0) as u8 as f32 / n.max(8) as f32 * 8.0], &[light(left[0] as i32), light(above[0] as i32)]) }
                    }
                }
                let mean = b[0] as i32 * p.quant[0];
                let mut e = Seen { inner: inner as u8, edge, low: [0; 16], right: [0; 16] };
                for k in 0..8 {
                    e.low[k] = px[48 + k] + mean;
                    e.low[8 + k] = px[56 + k] + mean;
                    e.right[k] = px[8 * k + 6] + mean;
                    e.right[8 + k] = px[8 * k + 7] + mean;
                }
                seen[now + x] = e;
            }
        }
    }
}

/// Splits the picture in bands that are coded on their own.
fn bands<'a>(l: &Headers, mut rest: Vec<&'a mut [Block]>, count: usize) -> Vec<Vec<&'a mut [Block]>> {
    (0..count).map(|k| {
        let rows = l.down * (k + 1) / count - l.down * k / count;
        rest.iter_mut().zip(&l.parts).map(|(r, p)| {
            let (a, b) = std::mem::take(r).split_at_mut(rows * p.v * p.wide);
            *r = b;
            a
        }).collect()
    }).collect()
}

/// The size of the headers, a flag, the number of bands; then the sizes of the streams and the streams.
pub fn pack(t: &Tables, d: &[u8]) -> Result<Vec<u8>, String> { pack_shown(t, d, None, false) }

/// Some rows of the picture, for the window. A cell is a block of brightness.
fn sheet(l: &Headers, begun: std::time::Instant, k: usize, count: usize) -> watch::Sheet {
    let rows = l.down * (k + 1) / count - l.down * k / count;
    let (h, v) = (l.parts.iter().map(|p| p.h).max().unwrap_or(1), l.parts.iter().map(|p| p.v).max().unwrap_or(1));
    watch::Sheet::new(watch::JPEG, begun, 8, l.across * h * 8, rows * v * 8)
}
fn how(l: &Headers, d: &[u8], was: usize) -> watch::How { watch::How { was, yuv: l.parts.len() == 3, gain: 4.0, turn: turn(d).max(1), ..Default::default() } }

pub fn pack_shown(t: &Tables, d: &[u8], show: Option<watch::Claim>, best: bool) -> Result<Vec<u8>, String> {
    let begun = std::time::Instant::now();
    if !d.starts_with(&[0xFF, 0xD8]) { return Err(ODD.into()) }
    let (mut l, mut blocks, mut other, mut pad) = (Headers::default(), Vec::new(), d[..2].to_vec(), None);
    let (mut at, mut coded) = (2, 0);
    work(|| loop {
        let (next, scan) = l.next(d, at)?;
        other.extend_from_slice(&d[at..next]);
        at = next;
        let Some(s) = scan else { break Ok::<(), String>(()) };
        if blocks.is_empty() {
            if l.blocks() > MOST.min(d.len() * 8) { return Err(ODD.into()) }
            l.set_quant()?;
            blocks = l.empty();
        }
        at = read(d, at, &l, &s, &mut blocks, &mut pad)?;
        coded += at - next;
    })?;
    if blocks.is_empty() { return Err(ODD.into()) }
    other.extend_from_slice(&d[at..]);
    let pad = pad.unwrap_or(true);
    let count = (coded / if best { 600_000 } else { 300_000 }).clamp(1, 16).min(l.down);
    let headers = other.len();
    // The proof has two parts: the numbers lead to the exact file, and every band leads back to the same numbers.
    let blocks = &blocks;
    let (same, streams) = std::thread::scope(|s| {
        let prove = || work(|| rebuild(&other, blocks, pad, d.len()).is_ok_and(|x| x == d));
        let (now, same) = if inside() { (prove(), None) } else { (true, Some(s.spawn(prove))) };
        let show = &show;
        let streams = parallel((0..count).map(|k| { let l = &l; move || {
            let mut own: Vec<Vec<Block>> = l.parts.iter().zip(blocks).map(|(p, b)| b[l.down * k / count * p.v * p.wide..l.down * (k + 1) / count * p.v * p.wide].to_vec()).collect();
            let slices = |v: &mut Vec<Vec<Block>>, f: &mut dyn FnMut(&mut [&mut [Block]])| f(&mut v.iter_mut().map(|b| &mut b[..]).collect::<Vec<_>>());
            let mut e = Encoder::new();
            slices(&mut own, &mut |b| match show { Some(s) => s.run(k, sheet(l, begun, k, count), || code(&mut e, t, l, b, best)), None => code(&mut e, t, l, b, best) });
            let z = e.finish();
            if crate::pool::trusted() { return Some(z) }
            let mut again: Vec<Vec<Block>> = own.iter().map(|b| vec![[0; 64]; b.len()]).collect();
            slices(&mut again, &mut |b| code(&mut Decoder::new(&z), t, l, b, best));
            (again.iter().zip(&l.parts).zip(blocks).all(|((x, p), b)| x[..] == b[l.down * k / count * p.v * p.wide..l.down * (k + 1) / count * p.v * p.wide])).then_some(z)
        } }).collect());
        (same.map_or(now, |s| s.join().unwrap_or(false)), streams)
    });
    if !same { return Err(ODD.into()) }
    let mut streams = streams.into_iter().collect::<Option<Vec<_>>>().ok_or(ODD)?;
    streams.insert(0, work(|| bytes::sure(t, &other)).ok_or(ODD)?);
    if let Some(s) = show { s.show(how(&l, d, d.len())) }
    let mut out = Vec::new();
    for v in [headers, pad as usize, count, l.blocks()] { out.extend_from_slice(&(v as u32).to_le_bytes()) }
    for s in &streams { out.extend_from_slice(&(s.len() as u32).to_le_bytes()) }
    streams.iter().for_each(|s| out.extend_from_slice(s));
    Ok(out)
}

/// The file from its headers and numbers.
fn rebuild(other: &[u8], blocks: &[Vec<Block>], pad: bool, size: usize) -> Result<Vec<u8>, String> {
    let (mut l, mut at) = (Headers::default(), 2);
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&other[..2]);
    loop {
        let (next, scan) = l.next(other, at)?;
        out.extend_from_slice(&other[at..next]);
        at = next;
        let Some(s) = scan else { break };
        write(&l, &s, blocks, pad, &mut out);
        if out.len() > size { return Err(ODD.into()) }
    }
    out.extend_from_slice(&other[at..]);
    Ok(out)
}

pub fn unpack(t: &Tables, z: &[u8], size: usize) -> Result<Vec<u8>, String> { unpack_shown(t, z, size, None, false) }
pub fn unpack_shown(t: &Tables, z: &[u8], size: usize, show: Option<watch::Claim>, best: bool) -> Result<Vec<u8>, String> {
    let begun = std::time::Instant::now();
    let bad = || String::from("This file is damaged.");
    let get = |k: usize| z.get(4 * k..4 * k + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).ok_or_else(bad);
    let (headers, pad, count, blocks) = (get(0)?, get(1)? == 1, get(2)?, get(3)?);
    if count == 0 || count > 16 || headers > size || headers < 4 { return Err(bad()) }
    let mut at = 4 * (5 + count);
    let mut streams = Vec::new();
    for k in 0..=count {
        let n = get(4 + k)?;
        streams.push(z.get(at..at + n).ok_or_else(bad)?);
        at += n;
    }
    let mut other = vec![0u8; headers];
    work(|| bytes::code(&mut Decoder::new(streams[0]), t, &mut other));
    let mut l = Headers::default();
    if l.next(&other, 2)?.1.is_none() || count > l.down || l.blocks() != blocks || blocks > MOST { return Err(bad()) }
    l.set_quant()?;
    let mut blocks = l.empty();
    let list = bands(&l, blocks.iter_mut().map(|b| &mut b[..]).collect(), count);
    let seen = &show;
    parallel(list.into_iter().zip(&streams[1..]).enumerate().map(|(k, (mut b, s))| { let l = &l; move || match seen { Some(c) => c.run(k, sheet(l, begun, k, count), || code(&mut Decoder::new(s), t, l, &mut b, best)), None => code(&mut Decoder::new(s), t, l, &mut b, best) } }).collect());
    if let Some(s) = show { s.show(how(&l, &other, size)) }
    work(|| rebuild(&other, &blocks, pad, size))
}

/// The orientation in the EXIF block of a JPEG, 1 to 8.
pub fn turn(d: &[u8]) -> u32 {
    let find = || {
        let mut at = 2;
        while *d.get(at)? == 0xFF && *d.get(at + 1)? != 0xDA {
            let n = two(d, at + 2).ok()?;
            let s = d.get(at + 4..at + 2 + n.max(2))?;
            if d[at + 1] == 0xE1 && s.starts_with(b"Exif\0\0") {
                let e = &s[6..];
                let small = e.first()? == &b'I';
                let num = |at: usize, n: usize| e.get(at..at + n).map(|b| b.iter().enumerate().fold(0usize, |v, (k, &x)| if small { v | (x as usize) << (8 * k) } else { v << 8 | x as usize }));
                let dir = num(4, 4)?;
                for k in 0..num(dir, 2)? {
                    if num(dir + 2 + 12 * k, 2)? == 274 { return num(dir + 10 + 12 * k, 2) }
                }
                return None;
            }
            at += 2 + n;
        }
        None
    };
    find().filter(|t| (1..=8).contains(t)).unwrap_or(1) as u32
}
