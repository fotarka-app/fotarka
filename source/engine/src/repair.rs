//! Repair data: about 1.6% at the end of a .fka, enough to put small damage right.
//! The file is cut into blocks. Every group of up to 128 blocks gets two more, P and Q, as in RAID 6: any two blocks of a
//! group can be computed again. The blocks of a group lie far apart, so one damaged stretch hits many groups only a little.
//! Layout: the file itself, a checksum of every block and a foot, for every section its P and Q blocks, then the checksums
//! and the foot once more.
//! Everything follows from the size of the file itself, so nothing has to be looked up in a place that may be damaged.
use crate::{coder::Tables, format, sha256::sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use crate::system;
use std::path::Path;

const GROUP: u64 = 128;
const GROUPS: u64 = 1024;       // in a section
const FOOT: u64 = 64;
const MARK: &[u8; 8] = b"ARWREPR1";
const SIZES: [(u64, u64); 4] = [(64 << 10, 256), (1 << 20, 1024), (256 << 20, 4096), (u64::MAX, 16384)];

fn block(n: u64) -> u64 { SIZES.iter().find(|s| n <= s.0).unwrap().1 }

struct Section { first: u64, count: u64, groups: u64, parity: u64 } // parity: number of its first P block

struct Plan { size: u64, block: u64, sections: Vec<Section>, blocks: u64, parity: u64 }

impl Plan {
    fn new(size: u64) -> Plan {
        let block = block(size);
        let blocks = size.div_ceil(block);
        let (mut sections, mut parity) = (Vec::new(), 0);
        let mut first = 0;
        while first < blocks {
            let count = (blocks - first).min(GROUP * GROUPS);
            let groups = count.div_ceil(GROUP);
            sections.push(Section { first, count, groups, parity });
            parity += groups * 2;
            first += count;
        }
        Plan { size, block, sections, blocks, parity }
    }
    fn sums(&self) -> u64 { (self.blocks + self.parity) * 4 }
    fn sums_at(&self) -> [u64; 2] { let ends = self.size + self.sums() + FOOT; [self.size, ends + self.parity * self.block] }
    fn total(&self) -> u64 { self.sums_at()[1] + self.sums() + FOOT }
    fn place(&self, i: u64) -> u64 { if i < self.blocks { i * self.block } else { self.size + self.sums() + FOOT + (i - self.blocks) * self.block } }
}

/// Bytes of repair data for a file of `n` bytes.
pub fn extra(n: u64) -> u64 { Plan::new(n).total() - n }

const CRC: [[u32; 256]; 8] = {
    let mut t = [[0u32; 256]; 8];
    let mut k = 0;
    while k < 256 { let (mut c, mut n) = (k as u32, 0); while n < 8 { c = if c & 1 > 0 { 0xEDB88320 ^ c >> 1 } else { c >> 1 }; n += 1 } t[0][k] = c; k += 1 }
    let mut s = 1;
    while s < 8 { let mut k = 0; while k < 256 { t[s][k] = t[s - 1][k] >> 8 ^ t[0][(t[s - 1][k] & 255) as usize]; k += 1 } s += 1 }
    t
};

fn crc(d: &[u8]) -> u32 {
    let mut c = !0u32;
    let mut parts = d.chunks_exact(8);
    for p in &mut parts {
        let a = c ^ u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        c = CRC[7][(a & 255) as usize] ^ CRC[6][(a >> 8 & 255) as usize] ^ CRC[5][(a >> 16 & 255) as usize] ^ CRC[4][(a >> 24) as usize]
            ^ CRC[3][p[4] as usize] ^ CRC[2][p[5] as usize] ^ CRC[1][p[6] as usize] ^ CRC[0][p[7] as usize];
    }
    for &b in parts.remainder() { c = CRC[0][(c as u8 ^ b) as usize] ^ c >> 8 }
    !c
}

// -- numbers of 8 bits, as in RAID 6
fn double(v: u8) -> u8 { v << 1 ^ if v & 128 > 0 { 0x1D } else { 0 } }
fn times(mut a: u8, mut b: u8) -> u8 { let mut r = 0; while b > 0 { if b & 1 > 0 { r ^= a } a = double(a); b >>= 1 } r }
fn power(n: u64) -> u8 { (0..n).fold(1, |v, _| double(v)) }
fn inverse(a: u8) -> u8 { (1..=255).find(|&b| times(a, b) == 1).unwrap() }
fn scale(d: &mut [u8], by: u8) { let t: Vec<u8> = (0..=255).map(|v| times(v, by)).collect(); d.iter_mut().for_each(|v| *v = t[*v as usize]) }
fn add(to: &mut [u8], d: &[u8]) { to.iter_mut().zip(d).for_each(|(a, b)| *a ^= b) }
/// q = 2q + d, for whole blocks.
fn step(q: &mut [u8], d: &[u8]) { q.iter_mut().zip(d).for_each(|(q, d)| *q = *q << 1 ^ ((*q as i8 >> 7) as u8 & 0x1D) ^ d) }

type Get<'a> = &'a mut dyn FnMut(u64, &mut [u8]) -> bool; // false: the disk can't read it
const READ: u64 = 4 << 20;

/// Reads block `i`; the last one is filled up with zeros.
fn load(p: &Plan, i: u64, get: Get) -> (Vec<u8>, bool) {
    let mut b = vec![0u8; p.block as usize];
    let at = p.place(i);
    let n = if i < p.blocks { (p.size - at).min(p.block) } else { p.block } as usize;
    let ok = get(at, &mut b[..n]);
    if !ok { b.fill(0) }
    (b, ok)
}

/// Goes through the blocks of a section in large steps. A stretch that can't be read is tried again block by block.
fn walk(p: &Plan, first: u64, count: u64, get: Get, each: &mut dyn FnMut(u64, &[u8], bool)) {
    let many = READ / p.block;
    let mut buffer = vec![0u8; READ as usize];
    let mut i = first;
    while i < first + count {
        let n = many.min(first + count - i);
        let all = &mut buffer[..(n * p.block) as usize];
        let at = p.place(i);
        let real = if i < p.blocks { (p.size - at).min(all.len() as u64) as usize } else { all.len() };
        all[real..].fill(0);
        if get(at, &mut all[..real]) {
            for (k, b) in all.chunks(p.block as usize).enumerate() { each(i + k as u64, b, true) }
        } else {
            for k in i..i + n { let (b, ok) = load(p, k, get); each(k, &b, ok) }
        }
        i += n;
    }
}

/// Computes the repair data of the first `size` bytes. `put` gets every part with its place.
fn encode(size: u64, get: Get, put: &mut dyn FnMut(u64, &[u8]) -> bool) -> bool {
    let p = Plan::new(size);
    let (mut sums, mut ends) = (Vec::with_capacity(p.sums() as usize), Vec::new());
    let mut good = true;
    for s in &p.sections {
        let len = (s.groups * p.block) as usize;
        let (mut a, mut b) = (vec![0u8; len], vec![0u8; len]);
        walk(&p, s.first, s.count, get, &mut |i, d, ok| {
            good &= ok;
            sums.extend_from_slice(&crc(d).to_le_bytes());
            let g = ((i - s.first) % s.groups * p.block) as usize;
            add(&mut a[g..g + d.len()], d);
            step(&mut b[g..g + d.len()], d);
        });
        for (k, x) in [&a, &b].into_iter().enumerate() {
            for d in x.chunks(p.block as usize) { ends.extend_from_slice(&crc(d).to_le_bytes()) }
            good &= put(p.place(p.blocks + s.parity + k as u64 * s.groups), x);
        }
    }
    sums.extend_from_slice(&ends);
    let foot = foot(&p, &sums);
    sums.extend_from_slice(&foot);
    for at in p.sums_at() { good &= put(at, &sums) }
    good
}

fn foot(p: &Plan, sums: &[u8]) -> Vec<u8> {
    let mut f = MARK.to_vec();
    f.extend_from_slice(&p.size.to_le_bytes());
    f.extend_from_slice(&sha256(sums));
    let c = sha256(&f);
    f.extend_from_slice(&c[..16]);
    f
}

/// The same as `encode` for a file in memory, on several threads: each has some of the groups.
fn encode_whole(z: &[u8]) -> Vec<u8> {
    let p = Plan::new(z.len() as u64);
    let block = p.block as usize;
    let mut out = vec![0u8; (p.total() - p.size) as usize];
    let mut sums = vec![0u32; (p.blocks + p.parity) as usize];
    for s in &p.sections {
        let (groups, count) = (s.groups as usize, s.count as usize);
        let own = &z[(s.first * p.block) as usize..];
        let part = groups.div_ceil(8).max(8);
        let done = crate::pool::parallel((0..groups).step_by(part).map(|from| move || {
            let to = groups.min(from + part);
            let len = (to - from) * block;
            let (mut a, mut b, mut c) = (vec![0u8; len], vec![0u8; len], Vec::with_capacity((to - from) * 130));
            let mut last = vec![0u8; block];
            for row in (0..count).step_by(groups) { for g in from..to.min(count - row) {
                let at = (row + g) * block;
                let d = if at + block <= own.len() { &own[at..at + block] } else { last.fill(0); last[..own.len() - at].copy_from_slice(&own[at..]); &last[..] };
                let k = (g - from) * block;
                c.push(((row + g), crc(d)));
                add(&mut a[k..k + block], d);
                step(&mut b[k..k + block], d);
            } }
            (from, a, b, c)
        }).collect());
        let ends = (p.blocks + s.parity) as usize;
        for (from, a, b, c) in done {
            for (i, c) in c { sums[s.first as usize + i] = c }
            for (k, x) in [&a, &b].into_iter().enumerate() {
                let first = ends + k * groups + from;
                x.chunks(block).enumerate().for_each(|(i, d)| sums[first + i] = crc(d));
                let at = (p.place(first as u64) - p.size) as usize;
                out[at..at + x.len()].copy_from_slice(x);
            }
        }
    }
    let mut sums: Vec<u8> = sums.iter().flat_map(|c| c.to_le_bytes()).collect();
    let foot = foot(&p, &sums);
    sums.extend_from_slice(&foot);
    for at in p.sums_at() { let at = (at - p.size) as usize; out[at..at + sums.len()].copy_from_slice(&sums) }
    out
}

#[test]
fn both_ways_are_the_same() {
    for n in [1usize, 255, 256, 70_000, 1 << 20, (1 << 20) + 1, 3_000_001] {
        let z: Vec<u8> = (0..n).map(|i| (i * 7 ^ i >> 5) as u8).collect();
        let mut more = vec![0u8; extra(n as u64) as usize];
        encode(n as u64, &mut |at, b| { b.copy_from_slice(&z[at as usize..at as usize + b.len()]); true }, &mut |at, d| { let at = at as usize - n; more[at..at + d.len()].copy_from_slice(d); true });
        assert!(more == encode_whole(&z), "{n}");
    }
}

/// Adds repair data to a packed file in memory. False if it can't have any: it has some, or is from an old version.
pub fn protect(z: &mut Vec<u8>) -> bool {
    if !format::set_protected(z) { return false }
    let more = encode_whole(z);
    z.extend_from_slice(&more);
    true
}

fn read_at(f: &File, mut at: u64, mut b: &mut [u8]) -> bool {
    while !b.is_empty() {
        match system::read_at(f, b, at) { Ok(n) if n > 0 => { at += n as u64; b = &mut b[n..] } _ => return false }
    }
    true
}

fn write_at(f: &File, mut at: u64, mut b: &[u8]) -> bool {
    while !b.is_empty() {
        match system::write_at(f, b, at) { Ok(n) if n > 0 => { at += n as u64; b = &b[n..] } _ => return false }
    }
    true
}

/// The same for a file on the disk, of any size.
pub fn protect_file(f: &File) -> std::io::Result<bool> {
    let size = f.metadata()?.len();
    let mut start = vec![0u8; 400.min(size) as usize];
    if !read_at(f, 0, &mut start) { return Err(std::io::ErrorKind::UnexpectedEof.into()) }
    if !format::set_protected(&mut start) { return Ok(false) }
    let failed = || std::io::Error::other("the disk is full or can't be written");
    if !write_at(f, 0, &start) { return Err(failed()) }
    if !encode(size, &mut |at, b| read_at(f, at, b), &mut |at, d| write_at(f, at, d)) { return Err(failed()) }
    Ok(true)
}

/// What is wrong with a file, and the right bytes for it. `total` is how long it must be: the end may be lost, or have grown by `more` bytes.
pub struct Report { pub total: u64, pub more: u64, pub blocks: u64, pub bad: u64, pub lost: u64, pub patches: BTreeMap<u64, Vec<u8>> }

/// The size of the file itself, from the size with repair data.
pub(crate) fn sizes(total: u64) -> Vec<u64> {
    let mut out = Vec::new();
    let mut from = 1;
    for (to, _) in SIZES {
        // Inside of one block size, a longer file always has a longer total.
        let (mut a, mut b) = (from, to.min(total));
        while a < b { let m = a + (b - a) / 2; if Plan::new(m).total() < total { a = m + 1 } else { b = m } }
        if a <= to && a <= total && Plan::new(a).total() == total { out.push(a) }
        from = to.saturating_add(1);
    }
    out
}

/// The size of the file itself, when the length of the whole is wrong: from a foot near the end that is still good.
fn feet(total: u64, get: Get) -> Vec<u64> {
    const PART: u64 = 1 << 20;
    let (mut out, mut end) = (Vec::new(), total);
    let last = total.saturating_sub(total / 32 + PART);
    while end > last {
        let from = end.saturating_sub(PART);
        let mut b = vec![0u8; ((end + FOOT).min(total) - from) as usize];
        if get(from, &mut b) {
            for w in b.windows(FOOT as usize).rev().filter(|w| w.starts_with(MARK) && sha256(&w[..48])[..16] == w[48..]) {
                let size = u64::from_le_bytes(w[8..16].try_into().unwrap());
                if size > 0 && size < total && !out.contains(&size) { out.push(size) }
            }
        }
        end = from;
    }
    out
}

/// Checks every block and computes the damaged ones again. None: this file has no repair data (any more).
/// `get` says false for what lies behind the end.
pub fn examine(total: u64, get: Get) -> Option<Report> {
    examine_as(sizes(total), total, get).or_else(|| { let f = feet(total, get); examine_as(f, total, get) })
}

fn examine_as(sizes: Vec<u64>, total: u64, get: Get) -> Option<Report> {
    let mut found = None;
    for size in sizes {
        let p = Plan::new(size);
        let (n, at) = (p.sums() as usize, p.sums_at());
        let copies: Vec<Vec<u8>> = (0..2).map(|k| { let mut b = vec![0u8; n + FOOT as usize]; if !get(at[k], &mut b) { b.fill(0) } b }).collect();
        // The checksums of one copy may be damaged and the foot of the other: any pair that fits will do.
        let good = (0..4).find(|k| foot(&p, &copies[k / 2][..n]) == copies[k % 2][n..]).map(|k| { let mut b = copies[k / 2][..n].to_vec(); b.extend_from_slice(&copies[k % 2][n..]); b });
        if let Some(g) = good { found = Some((p, copies, g)); break }
    }
    let (p, copies, good) = found?;
    let mut r = Report { total: p.total(), more: total.saturating_sub(p.total()), blocks: p.blocks + p.parity, bad: (p.total() < total) as u64, lost: 0, patches: BTreeMap::new() };
    for (k, c) in copies.iter().enumerate() {
        if *c != good { r.bad += 1; r.patches.insert(p.sums_at()[k], good.clone()); }
    }
    let right = |i: u64, d: &[u8]| crc(d).to_le_bytes() == good[i as usize * 4..i as usize * 4 + 4];
    for s in &p.sections {
        let mut wrong: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let ends = p.blocks + s.parity;
        walk(&p, s.first, s.count, get, &mut |i, d, ok| if !ok || !right(i, d) { wrong.entry((i - s.first) % s.groups).or_default().push(i) });
        walk(&p, ends, s.groups * 2, get, &mut |i, d, ok| if !ok || !right(i, d) { wrong.entry((i - ends) % s.groups).or_default().push(i) });
        for (g, bad) in wrong {
            r.bad += bad.len() as u64;
            let members: Vec<u64> = (s.first + g..s.first + s.count).step_by(s.groups as usize).collect();
            let fixed = (bad.len() <= 2).then(|| mend(&p, &members, [ends + g, ends + s.groups + g], &bad, get)).filter(|f| f.iter().all(|(i, d)| right(*i, d)));
            match fixed {
                Some(f) => for (i, mut d) in f { let at = p.place(i); if i < p.blocks { d.truncate((p.size - at).min(p.block) as usize) } r.patches.insert(at, d); },
                None => r.lost += bad.len() as u64,
            }
        }
    }
    Some(r)
}

/// Computes one or two blocks of a group from all others.
fn mend(p: &Plan, members: &[u64], ends: [u64; 2], bad: &[u64], get: Get) -> Vec<(u64, Vec<u8>)> {
    let len = p.block as usize;
    let (mut a, mut b) = (vec![0u8; len], vec![0u8; len]);
    for &i in members {
        if bad.contains(&i) { b.iter_mut().for_each(|v| *v = double(*v)); continue }
        let d = load(p, i, get).0;
        add(&mut a, &d);
        step(&mut b, &d);
    }
    let lost: Vec<u64> = bad.iter().copied().filter(|i| members.contains(i)).collect();
    let weight = |i: u64| power(members.len() as u64 - 1 - members.iter().position(|m| *m == i).unwrap() as u64);
    let mut out = Vec::new();
    match lost[..] {
        [x, y] => {
            add(&mut a, &load(p, ends[0], get).0);      // x + y
            add(&mut b, &load(p, ends[1], get).0);      // u x + v y
            let (u, v) = (weight(x), weight(y));
            let mut dx = a.clone();
            scale(&mut dx, v);
            add(&mut dx, &b);
            scale(&mut dx, inverse(u ^ v));
            add(&mut a, &dx);
            return vec![(x, dx), (y, a)];
        }
        [x] if !bad.contains(&ends[0]) => { let mut d = a.clone(); add(&mut d, &load(p, ends[0], get).0); out.push((x, d)) }
        [x] => { let mut d = b.clone(); add(&mut d, &load(p, ends[1], get).0); scale(&mut d, inverse(weight(x))); out.push((x, d)) }
        _ => {}
    }
    // P and Q themselves, now that all others are known.
    if let Some((x, d)) = out.first().cloned() {
        let u = weight(x);
        add(&mut a, &d);
        let mut d = d;
        scale(&mut d, u);
        add(&mut b, &d);
    }
    if bad.contains(&ends[0]) { out.push((ends[0], a)) }
    if bad.contains(&ends[1]) { out.push((ends[1], b)) }
    out
}

pub fn examine_file(f: &File) -> Option<Report> {
    let total = f.metadata().ok()?.len();
    examine(total, &mut |at, b| read_at(f, at, b))
}

/// Puts the right bytes in place. Only blocks that are known to be wrong are written.
pub fn apply(f: &File, r: &Report) -> std::io::Result<()> {
    for (at, d) in &r.patches { if !write_at(f, *at, d) { return Err(std::io::Error::other("the disk can't be written")) } }
    if f.metadata()?.len() != r.total { f.set_len(r.total)? }
    f.sync_all()
}

/// Restores a photo from its .fka in memory. Damage is put right if there is repair data; then the second value is true.
pub fn unpack(t: &Tables, path: &Path) -> Result<(Vec<u8>, bool), String> {
    let read = std::fs::read(path);
    let first = read.as_ref().map_err(|e| format!("Can't read this file: {e}")).and_then(|z| format::unpack(t, z));
    match first {
        Ok(d) => Ok((d, false)),
        Err(e) => Ok((format::unpack(t, &healed(path, read.ok()).ok_or(e)?)?, true)),
    }
}

/// The whole file with all damage put right, if that is possible.
pub fn healed(path: &Path, z: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let f = File::open(path).ok()?;
    let r = examine_file(&f)?;
    if r.lost > 0 || r.bad == 0 { return None }
    let mut z = match z {
        Some(z) => z,
        None => {
            // Parts of the disk can't be read. The holes are exactly the blocks that we know.
            let total = f.metadata().ok()?.len();
            let mut z = vec![0u8; total as usize];
            for (k, b) in z.chunks_mut(256).enumerate() { read_at(&f, k as u64 * 256, b); }
            z
        }
    };
    z.resize(r.total as usize, 0);
    for (at, d) in &r.patches { z.get_mut(*at as usize..*at as usize + d.len())?.copy_from_slice(d) }
    Some(z)
}

/// A packed file that reads as if it were not damaged.
pub struct Healed { file: File, at: u64, size: u64, patches: BTreeMap<u64, Vec<u8>> }

impl Healed {
    pub fn open(path: &Path) -> std::io::Result<Healed> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Healed { file, at: 0, size, patches: BTreeMap::new() })
    }
    /// Looks for damage. True if there was some, and all of it can be put right.
    pub fn heal(&mut self) -> bool {
        match examine_file(&self.file) { Some(r) if r.lost == 0 && r.bad > 0 => { (self.patches, self.size) = (r.patches, r.total); true } _ => false }
    }
    pub fn size(&self) -> u64 { self.size }
    /// The same file, for another thread.
    pub fn again(&self) -> std::io::Result<Healed> { Ok(Healed { file: self.file.try_clone()?, at: 0, size: self.size, patches: self.patches.clone() }) }
}

impl Read for Healed {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let mut n = b.len().min(self.size.saturating_sub(self.at) as usize);
        if n == 0 { return Ok(0) }
        if let Some((at, d)) = self.patches.range(..=self.at).next_back() {
            if self.at < at + d.len() as u64 {
                let from = (self.at - at) as usize;
                n = n.min(d.len() - from);
                b[..n].copy_from_slice(&d[from..from + n]);
                self.at += n as u64;
                return Ok(n);
            }
        }
        if let Some((at, _)) = self.patches.range(self.at..).next() { n = n.min((at - self.at) as usize) }
        let n = system::read_at(&self.file, &mut b[..n], self.at)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Healed {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = match to { SeekFrom::Start(n) => n, SeekFrom::Current(n) => self.at.saturating_add_signed(n), SeekFrom::End(n) => self.size.saturating_add_signed(n) };
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, mut v: u64) -> Vec<u8> { (0..n).map(|_| { v ^= v << 13; v ^= v >> 7; v ^= v << 17; v as u8 }).collect() }

    fn whole(d: &[u8]) -> Vec<u8> {
        let mut z = d.to_vec();
        z.resize(d.len() + extra(d.len() as u64) as usize, 0);
        encode(d.len() as u64, &mut |at, b| { b.copy_from_slice(&d[at as usize..at as usize + b.len()]); true }, &mut |at, x| { z[at as usize..at as usize + x.len()].copy_from_slice(x); true });
        z
    }

    fn look(z: &[u8]) -> Option<Report> { examine(z.len() as u64, &mut |at, b| z.get(at as usize..at as usize + b.len()).map(|d| b.copy_from_slice(d)).is_some()) }

    #[test]
    fn sizes_are_found_again() {
        for n in (1..3000).chain((60 << 10..70 << 10).step_by(7)).chain((1 << 20) - 50..(1 << 20) + 50).chain([20_409_868, (256 << 20) - 1, 256 << 20, (256 << 20) + 1, 3 << 30, 200 << 30]) {
            assert!(sizes(n + extra(n)).contains(&n), "{n}");
        }
    }

    #[test]
    fn damage_is_repaired() {
        for (k, n) in [1usize, 255, 256, 900, 5000, 65536, 65537, 700_001, 3_000_000].into_iter().enumerate() {
            let z = whole(&noise(n, 99 + k as u64));
            assert_eq!(z.len() as u64, n as u64 + extra(n as u64));
            assert_eq!(look(&z).unwrap().bad, 0);
            let b = block(n as u64) as usize;
            let groups = n.div_ceil(b).div_ceil(128);
            // One stretch anywhere: as long as the groups allow, wherever it begins.
            for place in 0..40 {
                let mut x = z.clone();
                let len = groups * b / 2;
                let from = (z.len() - 1) * place / 39;
                for v in x[from..].iter_mut().take(len.max(1)) { *v ^= 0x5A }
                let r = look(&x).unwrap_or_else(|| panic!("{n} {place}"));
                assert_eq!(r.lost, 0, "{n} {place}");
                for (at, d) in &r.patches { x[*at as usize..*at as usize + d.len()].copy_from_slice(d) }
                assert!(x == z, "{n} {place}");
            }
        }
    }

    #[test]
    fn too_much_damage_is_noticed() {
        let mut x = whole(&noise(100_000, 5));
        for v in &mut x[..30_000] { *v = 0 }
        assert!(look(&x).unwrap().lost > 0);
        x.truncate(90_000);
        assert!(look(&x).is_none());
    }

    #[test]
    fn a_wrong_length_is_repaired() {
        for (k, n) in [1usize, 300, 5000, 65537, 700_001, 3_000_000].into_iter().enumerate() {
            let z = whole(&noise(n, 7 + k as u64));
            let p = Plan::new(n as u64);
            for less in [1, 63, 64, 65, 1000, z.len() - n - (p.sums() + FOOT) as usize] {
                let mut x = z.clone();
                x.truncate(z.len().saturating_sub(less).max(n + (p.sums() + FOOT) as usize));
                let r = look(&x).unwrap_or_else(|| panic!("{n} -{less}"));
                assert!(r.bad > 0 && r.lost == 0 && r.total == z.len() as u64, "{n} -{less}");
                x.resize(r.total as usize, 0);
                for (at, d) in &r.patches { x[*at as usize..*at as usize + d.len()].copy_from_slice(d) }
                assert!(x == z, "{n} -{less}");
            }
            for more in [1usize, 7, 64, 5000, 900_000] {
                let mut x = z.clone();
                x.extend(noise(more, 3));
                let r = look(&x).unwrap_or_else(|| panic!("{n} +{more}"));
                assert!(r.bad == 1 && r.lost == 0 && r.total == z.len() as u64 && r.patches.is_empty(), "{n} +{more}");
            }
        }
    }
}
