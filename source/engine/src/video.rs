//! Videos whose frames we understand: HAP, Apple ProRes, ProRes RAW, RED, Motion JPEG, H.264, H.265 and video without compression. The file is cut into pieces that stand on their
//! own: groups of frames for the models, and everything else for LZMS.
use crate::{watch, containers, mix, stream::Stream, flat, jpeg, red, blocks::{self, expand, full, squeeze, window, DAMAGED}, coder::*, hap, pool::{ahead, begin, first, limit, stop_with, stopped, tick, work, STOPPED}, praw, prores, sha256::Sha256, tides};
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, Arc, Mutex};

/// The largest group of frames. Larger ones save a little more, smaller ones keep more threads busy.
const GROUP: usize = 48 << 20;
const GAP: u64 = 1 << 20; // more than this between two frames (sound, for example) is a piece of its own
const HEAD: usize = 9;    // method, size, packed size
const STORED: u8 = 0;
const LZMS: u8 = 1;
pub const HAP: u8 = 2;
pub const PRORES: u8 = 3;
pub const RED: u8 = 4;
pub const MJPEG: u8 = 5;
pub const FLAT: u8 = 6;
pub const AVC: u8 = 7;
pub const HEVC: u8 = 8;
/// The same with half the predictions: much faster, and 0.1 to 0.3% larger. Since v1.4.
pub const AVC_FAST: u8 = 9;
pub const HEVC_FAST: u8 = 10;
/// Since v1.5.
pub const PRORES_RAW: u8 = 11;
/// The same formats with the method for graphics cards (tides.rs). Since v1.15.
pub const PRORES_QUICK: u8 = 12;
pub const RED_QUICK: u8 = 13;
/// Is this one of the methods for H.264 and H.265?
fn stream(m: u8) -> bool { (AVC..=HEVC_FAST).contains(&m) }
/// Pack H.264 and H.265 with all predictions, as before v1.4.
pub static SMALLEST: AtomicBool = AtomicBool::new(false);
/// R3D and ProRes with the method for graphics cards (tides.rs), also if there is none.
pub static FAST: AtomicBool = AtomicBool::new(false);
/// How small a file must get to be worth it, in thousandths.
pub static ENOUGH: AtomicU32 = AtomicU32::new(970);

/// The pictures of a video, in the order of the file.
pub struct Index { pub codec: [u8; 4], pub across: usize, pub frames: Vec<(u64, u32)>, pub planes: Vec<flat::Plane>, pub setup: Setup }

/// For H.264 and H.265: how many bytes give the size of a part (0: markers instead), and the descriptions of the pictures.
#[derive(Default, Clone)]
pub struct Setup { pub wide: usize, pub sets: Vec<Vec<u8>> }

impl Setup {
    /// From the box of an MP4 or the start of an MKV.
    pub fn read(hevc: bool, d: &[u8]) -> Option<Setup> {
        let mut s = Setup { wide: (d.get(if hevc { 21 } else { 4 })? & 3) as usize + 1, sets: Vec::new() };
        let mut take = |at: &mut usize| -> Option<()> { let n = number(d, *at, 2)? as usize; s.sets.push(d.get(*at + 2..*at + 2 + n)?.to_vec()); *at += 2 + n; Some(()) };
        if hevc {
            let mut at = 23;
            for _ in 0..*d.get(22)? { let n = number(d, at + 1, 2)?; at += 3; for _ in 0..n { take(&mut at)? } }
        } else {
            let mut at = 6;
            for _ in 0..d.get(5)? & 31 { take(&mut at)? }
            let n = *d.get(at)?;
            at += 1;
            for _ in 0..n { take(&mut at)? }
        }
        Some(s)
    }
}

impl Index {
    pub fn method(&self) -> Option<u8> {
        match &self.codec { b"Hap1" => Some(HAP), b"apch" | b"apcn" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => Some(PRORES), b"aprn" | b"aprh" => Some(PRORES_RAW), b"RED " => Some(RED),
            b"MJPG" | b"mjpg" | b"dmb1" | b"jpeg" | b"mjpa" | b"AVDJ" => Some(MJPEG), b"avc1" | b"avc3" | b"H264" | b"h264" | b"X264" | b"x264" => Some(AVC), b"hvc1" | b"hev1" | b"HEVC" | b"dvh1" | b"dvhe" => Some(HEVC), _ if !self.planes.is_empty() => Some(FLAT), _ => None }
    }
    /// The largest group of frames.
    fn group(&self) -> usize { match self.method() { Some(MJPEG) => 6 << 20, Some(FLAT) => 24 << 20, Some(AVC | HEVC) => {
        // Slow to model: short videos are cut into more groups, so that every thread has work.
        let all: u64 = self.frames.iter().map(|f| f.1 as u64).sum();
        ((all / 16) as usize).clamp(4 << 20, 16 << 20)
    } Some(PRORES | PRORES_RAW) => {
        // The same for ProRes. Each group learns from its own frames only, so it needs a few of them.
        let all: u64 = self.frames.iter().map(|f| f.1 as u64).sum();
        let few = 4 * (all / self.frames.len().max(1) as u64) as usize + (1 << 20);
        ((all / 32) as usize).max(few).clamp(8 << 20, GROUP)
    } _ => GROUP } }
    /// Already packed by looking at other frames: nothing repeats any more.
    pub fn tight(&self) -> bool { matches!(&self.codec, b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"av01" | b"vp09" | b"mp4v" | b"H264" | b"h264" | b"XVID" | b"DIVX" | b"DX50" | b"FMP4") }
}

pub(crate) fn number(d: &[u8], at: usize, n: usize) -> Option<u64> { Some(d.get(at..at + n)?.iter().fold(0, |v, &b| v << 8 | b as u64)) }

/// The boxes inside a box: name and content.
fn boxes(d: &[u8]) -> Vec<(&[u8], &[u8])> {
    let (mut at, mut all) = (0, Vec::new());
    while let (Some(n), Some(name)) = (number(d, at, 4), d.get(at + 4..at + 8)) {
        let (n, head) = match n { 0 => ((d.len() - at) as u64, 8), 1 => (number(d, at + 8, 8).unwrap_or(0), 16), n => (n, 8) };
        if n < head as u64 || n > (d.len() - at) as u64 { break }
        all.push((name, &d[at + head..at + n as usize]));
        at += n as usize;
    }
    all
}

fn inside<'a>(d: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(d, |d, name| boxes(d).into_iter().find(|b| b.0 == *name).map(|b| b.1))
}

/// Reads the index of a MOV or MP4 file.
fn movie(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let mut at = 0;
    let movie = loop {
        let mut h = [0u8; 16];
        from.seek(SeekFrom::Start(at)).ok()?;
        if size - at < 16 { return None }
        from.read_exact(&mut h).ok()?;
        if !h[4..8].iter().all(|b| (32..127).contains(b)) { return None }
        let (n, head) = match number(&h, 0, 4)? { 0 => (size - at, 8), 1 => (number(&h, 8, 8)?, 16), n => (n, 8) };
        if n < head || n > size - at { return None }
        if &h[4..8] == b"moov" {
            if n > 256 << 20 { return None }
            from.seek(SeekFrom::Start(at + head)).ok()?;
            break full(from, (n - head) as usize).ok()?;
        }
        at += n;
    };
    boxes(&movie).into_iter().filter(|b| b.0 == b"trak").find_map(|(_, trak)| {
        let media = inside(trak, &[b"mdia"])?;
        if inside(media, &[b"hdlr"])?.get(8..12)? != b"vide" { return None }
        let table = inside(media, &[b"minf", b"stbl"])?;
        let get = |name: &[u8; 4]| inside(table, &[name]);
        let (about, sizes, runs) = (get(b"stsd")?, get(b"stsz")?, get(b"stsc")?);
        let codec: [u8; 4] = about.get(12..16)?.try_into().ok()?;
        let (same, count) = (number(sizes, 4, 4)?, number(sizes, 8, 4)? as usize);
        if same == 0 && sizes.len() < 12 + 4 * count || same > 0 && count as u64 > size { return None }
        let (places, wide) = match get(b"stco") { Some(p) => (p, 4), None => (get(b"co64")?, 8) };
        let chunks = number(places, 4, 4)? as usize;
        if places.len() < 8 + wide * chunks { return None }
        let list = number(runs, 4, 4)? as usize;
        let (mut frames, mut k) = (Vec::new(), 0);
        for r in 0..list {
            let (first, each) = (number(runs, 8 + 12 * r, 4)? as usize, number(runs, 12 + 12 * r, 4)?);
            let end = if r + 1 < list { number(runs, 20 + 12 * r, 4)? as usize } else { chunks + 1 };
            if first == 0 || end > chunks + 1 { return None }
            for c in first..end {
                let mut at = number(places, 8 + wide * (c - 1), wide)?;
                for _ in 0..each {
                    if k == count { break }
                    let n = if same > 0 { same } else { number(sizes, 12 + 4 * k, 4)? };
                    if at.checked_add(n)? > size { return None }
                    if n > 0 { frames.push((at, n as u32)) }
                    at += n;
                    k += 1;
                }
            }
        }
        frames.sort_unstable();
        let mut end = 0;
        frames.retain(|f| { let ok = f.0 >= end; if ok { end = f.0 + f.1 as u64 } ok });
        let planes = flat::planes(&codec, number(about, 40, 2)? as usize, number(about, 42, 2)? as usize, number(about, 90, 2).unwrap_or(0) as usize, false);
        let setup = match &codec {
            b"avc1" | b"avc3" => about.windows(4).position(|w| w == b"avcC").and_then(|k| Setup::read(false, &about[k + 4..])),
            b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => about.windows(4).position(|w| w == b"hvcC").and_then(|k| Setup::read(true, &about[k + 4..])),
            _ => None }.unwrap_or(Setup { wide: 4, sets: Vec::new() });
        Some(Index { setup, planes, codec, across: (number(about, 40, 2)? as usize).div_ceil(4).max(1), frames })
    })
}

/// Finds the pictures of a video.
pub fn index(from: &mut (impl Read + Seek), size: u64) -> Option<Index> { movie(from, size).or_else(|| containers::index(from, size)) }

/// A part of the file, and the frames in it (their places count from its start).
pub struct Piece { pub size: usize, pub frames: Vec<(usize, usize)> }

/// `most`: how many frames a group can have.
pub fn cut(i: &Index, size: u64, most: usize) -> Vec<Piece> {
    let mut all = Vec::new();
    let mut at = 0;
    let other = |to: u64, at: &mut u64, all: &mut Vec<Piece>| while *at < to {
        let n = (to - *at).min(blocks::BLOCK as u64);
        all.push(Piece { size: n as usize, frames: Vec::new() });
        *at += n;
    };
    let mut k = 0;
    while k < i.frames.len() {
        let start = i.frames[k].0;
        // What is between two groups belongs to the next one, if it is small.
        if start - at > GAP { other(start, &mut at, &mut all) }
        let (from, mut frames) = (at, Vec::new());
        while let Some(&(a, n)) = i.frames.get(k) {
            let end = a + n as u64;
            if !frames.is_empty() && (end - from > i.group() as u64 || a - at > GAP || frames.len() >= most) { break }
            if n as usize > GROUP * 4 { break }
            frames.push(((a - from) as usize, n as usize));
            at = end;
            k += 1;
        }
        if frames.is_empty() { let end = i.frames[k].0 + i.frames[k].1 as u64; other(end, &mut at, &mut all); k += 1; continue }
        all.push(Piece { size: (at - from) as usize, frames });
    }
    other(size, &mut at, &mut all);
    all
}

/// What the header says about the methods, so that older versions know that they can't read a file.
pub fn note(i: &Index) -> usize { match i.method() { Some(HEVC) if i.setup.sets.iter().any(|s| s.len() > 4 && s[0] >> 1 & 63 == 34 && crate::hevc::pps(&crate::stream::bare(s)).is_some_and(|p| p.parts())) => 6, Some(PRORES_RAW) => 5, Some(m) if m >= AVC => if SMALLEST.load(Relaxed) { 3 } else { 4 }, Some(m) if m > PRORES => 2, _ => 1 } }

/// Can the models read this video? Tries three of its frames. Interlaced ProRes, for example, is left to the other methods.
pub fn fits(i: &Index, from: &mut (impl Read + Seek)) -> bool {
    let Some(method) = i.method() else { return false };
    let n = i.frames.len();
    n > 0 && [n / 4, n / 2, n - 1].iter().filter(|k| {
        let (at, size) = i.frames[**k];
        let Ok(d) = from.seek(SeekFrom::Start(at)).and_then(|_| full(from, size as usize)) else { return false };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        match method {
            HAP => hap_read(&d, &mut a, &mut b, &mut 0).is_some(),
            PRORES => prores::read(&d, &mut a, &mut b, true).is_some(),
            PRORES_RAW => praw::read(&d, &mut a, &mut b).is_some_and(|_| b[1] < 16), // some tiles may be odd, but not many
            RED => red::read(&d, &mut a, true).is_some(),
            MJPEG => d.starts_with(&[0xFF, 0xD8]),
            AVC | HEVC => true, // the parts that are not as expected are kept as they are
            _ => size as usize == flat::size(&i.planes),
        }
    }).count() >= 2
}

/// Writes a number in as few bytes as it needs.
pub(crate) fn put(o: &mut Vec<u8>, mut v: u32) { while v > 127 { o.push(v as u8 | 128); v >>= 7 } o.push(v as u8) }
pub(crate) fn get(d: &mut &[u8]) -> Option<u32> {
    let mut v = 0u32;
    for s in 0..5 {
        let (&b, rest) = d.split_first()?;
        *d = rest;
        v |= (b as u32 & 127) << (7 * s);
        if b < 128 { return Some(v) }
    }
    None
}

/// The parts of a HAP frame: where its data starts, and the size of each Snappy part.
fn hap_parts(d: &[u8]) -> Option<(usize, Vec<usize>)> {
    let section = |at: usize| -> Option<(usize, usize, u8)> { // start and size of the content, kind
        let h = d.get(at..at + 4)?;
        let n = h[0] as usize | (h[1] as usize) << 8 | (h[2] as usize) << 16;
        let (start, n) = if n > 0 { (at + 4, n) } else { (at + 8, u32::from_le_bytes(d.get(at + 4..at + 8)?.try_into().ok()?) as usize) };
        (n <= d.len() - start).then_some((start, n, h[3]))
    };
    let (start, n, kind) = section(0)?;
    if start + n != d.len() { return None }
    if kind == 0xBB { return Some((start, vec![n])) }
    if kind != 0xCB { return None }
    let (inner, m, 1) = section(start)? else { return None };
    let data = inner + m;
    let (mut at, mut sizes, mut kinds) = (inner, None, None);
    while at < data {
        let (a, n, kind) = section(at)?;
        match kind { 2 => kinds = Some(d.get(a..a + n)?), 3 => sizes = Some(d.get(a..a + n)?), _ => return None }
        at = a + n;
    }
    if kinds?.iter().any(|k| *k != 0x0B) { return None } // Snappy
    let sizes: Vec<usize> = match sizes { Some(s) => s.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).collect(), None => vec![d.len() - data] };
    (data + sizes.iter().sum::<usize>() == d.len() && sizes.len() == kinds?.len()).then_some((data, sizes))
}

const PARTS: [usize; 2] = [32 << 10, 64 << 10];

fn hap_read(d: &[u8], side: &mut Vec<u8>, notes: &mut Vec<u32>, last: &mut usize) -> Option<Vec<hap::Block>> {
    let (data, sizes) = hap_parts(d)?;
    let (mut at, mut raw, mut lengths, mut version) = (data, Vec::new(), Vec::new(), None);
    for n in sizes {
        let z = &d[at..at + n];
        at += n;
        let r = hap::unsnap(z, 1 << 28)?;
        let known = match version { Some(v) => (hap::snap(&r, PARTS[v]) == z).then_some(v), None => [*last, 1 - *last].into_iter().find(|v| hap::snap(&r, PARTS[*v]) == z) };
        version = Some(known?);
        lengths.push(r.len() as u32);
        raw.extend_from_slice(&r);
    }
    if raw.len() % 8 > 0 { return None }
    *last = version?;
    side.extend_from_slice(&d[..data]);
    notes.extend([data as u32, *last as u32, lengths.len() as u32]);
    notes.extend(lengths);
    Some(raw.chunks_exact(8).map(|b| std::array::from_fn(|k| u16::from_le_bytes([b[2 * k], b[2 * k + 1]]))).collect())
}

/// The memory of the models is large: only the one that is needed is made.
struct Models { hap: Option<hap::Model>, prores: Option<prores::Model>, raw: Option<praw::Model>, red: Option<red::Model> }

impl Models {
    fn new(m: u8) -> Self { Models { hap: (m == HAP).then(hap::Model::new), prores: (m == PRORES).then(prores::Model::new), raw: (m == PRORES_RAW).then(praw::Model::new), red: (m == RED).then(red::Model::new) } }
    fn hap(&mut self) -> &mut hap::Model { self.hap.as_mut().unwrap() }
    fn prores(&mut self) -> &mut prores::Model { self.prores.as_mut().unwrap() }
    fn raw(&mut self) -> &mut praw::Model { self.raw.as_mut().unwrap() }
    fn red(&mut self) -> &mut red::Model { self.red.as_mut().unwrap() }
}

/// A picture of Motion JPEG. Some leave out the usual code tables: then they are added for the model (and true is returned).
fn jpeg_pack(t: &Tables, d: &[u8], show: bool) -> Option<(Vec<u8>, bool)> {
    if let Ok(z) = jpeg::pack_shown(t, d, if show { watch::claim() } else { None }, false) { return Some((z, false)) }
    if !d.starts_with(&[0xFF, 0xD8]) { return None }
    let full = [&d[..2], &usual_tables(), &d[2..]].concat();
    jpeg::pack(t, &full).ok().map(|z| (z, true))
}

fn jpeg_unpack(t: &Tables, z: &[u8], own: bool, size: usize, show: bool) -> Option<Vec<u8>> {
    let extra = if own { 420 } else { 0 };
    let mut d = jpeg::unpack_shown(t, z, size + extra, if show { watch::claim() } else { None }, false).ok()?;
    if own { if d.len() < 422 { return None } d.drain(2..422); }
    (d.len() == size).then_some(d)
}

/// The code tables from the JPEG standard, as one segment.
fn usual_tables() -> Vec<u8> {
    let mut o = vec![0xFF, 0xC4, 1, 0xA2];
    let sizes: [[u8; 16]; 4] = [[0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7D], [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77]];
    let light = "01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9fa";
    let color = "0001020311040521310612415107617113223281081442 91a1b1c109233352f0156272d10a162434e125f11718191a262728292a35363738393a434445464748494a535455565758595a636465666768696a737475767778797a82838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae2e3e4e5e6e7e8e9eaf2f3f4f5f6f7f8f9fa";
    let hex = |s: &str| { let s: Vec<u8> = s.bytes().filter(|b| *b != b' ').collect(); s.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect::<Vec<u8>>() };
    for (id, values) in [(0u8, (0..12).collect()), (0x10, hex(light)), (1, (0..12).collect()), (0x11, hex(color))] {
        o.push(id);
        o.extend(sizes[(id as usize & 1) * 2 + (id as usize >> 4)]);
        o.extend::<Vec<u8>>(values);
    }
    o
}

#[test]
fn tables_are_complete() { assert_eq!(usual_tables().len(), 420); }

const SAME: u32 = 0;
const PLAIN: u32 = 1;
const MODEL: u32 = 2;

/// One of the lists of a group: its size, its packed size (0: not packed), and its bytes.
fn put_part(out: &mut Vec<u8>, part: &[u8]) {
    let z = squeeze(part);
    out.extend_from_slice(&(part.len() as u32).to_le_bytes());
    out.extend_from_slice(&(z.as_ref().map_or(0, |z| z.len()) as u32).to_le_bytes());
    out.extend_from_slice(z.as_deref().unwrap_or(part));
}
fn get_part(z: &mut &[u8], most: usize) -> Option<Vec<u8>> {
    let word = |k: usize| Some(u32::from_le_bytes(z.get(k..k + 4)?.try_into().ok()?) as usize);
    let (n, packed) = (word(0)?, word(4)?);
    if n > most { return None }
    let used = if packed > 0 { packed } else { n };
    let b = z.get(8..8 + used)?;
    *z = &z[8 + used..];
    if packed > 0 { expand(b, n) } else { Some(b.to_vec()) }
}

/// H.264 and H.265: what is between the frames goes to a list of its own.
fn pack_stream<const AVX: bool, const G: usize>(hevc: bool, setup: &Setup, across: usize, d: &[u8], frames: &[(usize, usize)]) -> Option<Vec<u8>> {
    if G == 1 {
        // Nearly every video can be rebuilt, so this doesn't try it first. If a part can't, the group is packed once more, and that part is kept as it is.
        if let Ok(Some(z)) = std::panic::catch_unwind(|| pack_once::<AVX, G>(hevc, setup, across, d, frames, false)) { return Some(z) }
        if stopped() { return None }
    }
    pack_once::<AVX, G>(hevc, setup, across, d, frames, true)
}
fn pack_once<const AVX: bool, const G: usize>(hevc: bool, setup: &Setup, across: usize, d: &[u8], frames: &[(usize, usize)], careful: bool) -> Option<Vec<u8>> {
    let (mut side, mut notes) = (Vec::new(), vec![setup.wide as u32, setup.sets.len() as u32]);
    for s in &setup.sets { notes.push(s.len() as u32); side.extend_from_slice(s) }
    let step = match setup.wide { 5 => 188, 6 => 192, _ => 0 };
    if step > 0 { notes.push(across as u32) }
    notes.push(frames.len() as u32);
    let mut m = Stream::<_, AVX, G>::new(Encoder::new(), hevc, if step > 0 { 0 } else { setup.wide }, &setup.sets);
    m.careful = careful;
    let mut at = 0;
    for &(a, n) in frames {
        if stopped() { return None }
        side.extend_from_slice(&d[at..a]);
        notes.push((a - at) as u32);
        tick(a + n - at);
        at = a + n;
        if step > 0 {
            // The headers of the packets go to the list, their content is the video.
            let (mut v, was) = (Vec::with_capacity(n), side.len());
            for p in d[a..at].chunks_exact(step) {
                let k = video_part(&p[step - 188..], across as u16) + step - 188;
                side.extend_from_slice(&p[..k]);
                v.extend_from_slice(&p[k..]);
            }
            // A header of 4 bytes at the very end of the list can't be read back, not by older versions either. Then this frame, the last one, is kept as it is.
            let short = at == d.len() && n >= step && video_part(&d[at - 188..at], across as u16) == 4;
            let good = n % step == 0 && !short && m.pack(&v);
            if m.failed { return None }
            notes.push(if good { 0 } else { n as u32 + 1 });
            if good { notes.push((n / step) as u32) } else { side.truncate(was); side.extend_from_slice(&d[a..at]) }
            continue;
        }
        let plain = !m.pack(&d[a..at]);
        if m.failed { return None }
        notes.push(if plain { n as u32 + 1 } else { 0 });
        if plain { side.extend_from_slice(&d[a..at]) }
    }
    side.extend_from_slice(&d[at..]);
    let mut text = Vec::new();
    notes.iter().for_each(|&v| put(&mut text, v));
    let mut out = Vec::new();
    put_part(&mut out, &text);
    put_part(&mut out, &side);
    out.extend_from_slice(&m.finish().finish());
    Some(out)
}
/// Where the video starts in a transport packet: after the headers. 188: there is none.
fn video_part(p: &[u8], pid: u16) -> usize {
    if p.len() < 5 || p[0] != 0x47 || containers::who(p) != pid { return 188 }
    let a = containers::content(p);
    if p[1] & 64 == 0 || a >= 188 { return a }
    match p.get(a..a + 9) { Some(h) if h[..3] == [0, 0, 1] && a + 9 + h[8] as usize <= 188 => a + 9 + h[8] as usize, _ => 188 }
}
fn unpack_stream<const AVX: bool, const G: usize>(hevc: bool, mut z: &[u8], size: usize) -> Option<Vec<u8>> {
    let (text, side) = (get_part(&mut z, 2 * size + (1 << 20))?, get_part(&mut z, 2 * size + (1 << 20))?);
    let (mut text, mut side) = (&text[..], &side[..]);
    let wide = get(&mut text)? as usize;
    let count = get(&mut text)?;
    if wide > 6 || count > 1000 { return None }
    fn take<'a>(n: usize, side: &mut &'a [u8]) -> Option<&'a [u8]> { let b = side.get(..n)?; *side = &side[n..]; Some(b) }
    let mut sets = Vec::new();
    for _ in 0..count { sets.push(take(get(&mut text)? as usize, &mut side)?.to_vec()) }
    let step = match wide { 5 => 188, 6 => 192, _ => 0 };
    let across = if step > 0 { get(&mut text)? as u16 } else { 0 };
    let mut m = Stream::<_, AVX, G>::new(Decoder::new(z), hevc, if step > 0 { 0 } else { wide }, &sets);
    let (mut out, mut told) = (Vec::with_capacity(size), 0);
    for _ in 0..get(&mut text)? {
        if stopped() { return None }
        tick(out.len() - told);
        told = out.len();
        out.extend_from_slice(take(get(&mut text)? as usize, &mut side)?);
        match get(&mut text)? {
            0 if step > 0 => {
                let mut v = Vec::new();
                m.unpack(&mut v, size)?;
                let mut v = &v[..];
                for _ in 0..get(&mut text)? {
                    // The header tells how long it is.
                    let k = video_part(side.get(step - 188..)?, across) + step - 188;
                    out.extend_from_slice(take(k, &mut side)?);
                    let b = v.get(..step - k)?;
                    v = &v[step - k..];
                    out.extend_from_slice(b);
                    if out.len() > size { return None }
                }
                if !v.is_empty() { return None }
            }
            0 => m.unpack(&mut out, size)?, n => out.extend_from_slice(take(n as usize - 1, &mut side)?) }
        if out.len() > size { return None }
    }
    out.extend_from_slice(side);
    (out.len() == size && text.is_empty()).then_some(out)
}

/// Records this frame if the window wants one. Not the first ones: they have nothing before them.
fn show(k: usize, method: u8, across: usize, planes: &[flat::Plane], rows: usize) -> Option<watch::Claim> {
    if k < watch::EARLY.load(std::sync::atomic::Ordering::SeqCst) { return None }
    let c = watch::claim()?;
    let now = std::time::Instant::now();
    watch::begin(match method {
        HAP => watch::Sheet::new(watch::HAP, now, 4, across * 4, rows * 4),
        FLAT => { let p = planes.first()?; let s = watch::Sheet::new(watch::PICTURE, now, (p.width / 1000).max(1), p.width, p.rows); if p.channels == 4 && (p.width * 2).abs_diff(across * 4) < 8 { s.packed() } else { s } }
        PRORES => watch::Sheet::new(watch::PRORES, now, 8, across * 8, rows * 8),
        PRORES_RAW => watch::Sheet::new(watch::PRORES_RAW, now, 8, across * 8, rows * 8),
        _ => watch::Sheet::new(watch::RED, now, 16, across * 16, rows * 16),
    });
    Some(c)
}
/// `was`: the bytes of the frame.
fn shown(c: Option<watch::Claim>, method: u8, was: usize) {
    let Some(c) = c else { return };
    c.end(0);
    c.show(watch::How { was, ..how(method) })
}
fn how(method: u8) -> watch::How {
    match method { HAP | FLAT => watch::How { gain: 4.0, turn: 1, ..Default::default() }, PRORES | PRORES_RAW => watch::How { yuv: true, stretch: true, gain: 4.0, turn: 1, ..Default::default() }, _ => watch::How { yuv: true, stretch: true, gain: 2.0, turn: 1, ..Default::default() } }
}

/// A group of frames. None if it was stopped, or if no frame is as we expect.
pub fn pack_group(t: &Tables, method: u8, across: usize, planes: &[flat::Plane], setup: &Setup, d: &[u8], frames: &[(usize, usize)]) -> Option<Vec<u8>> {
    if stream(method) {
        let hevc = matches!(method, HEVC | HEVC_FAST);
        return match (mix::quick(), method >= AVC_FAST) {
            (true, true) => pack_stream::<true, 1>(hevc, setup, across, d, frames), (false, true) => pack_stream::<false, 1>(hevc, setup, across, d, frames),
            (true, false) => pack_stream::<true, 2>(hevc, setup, across, d, frames), (false, false) => pack_stream::<false, 2>(hevc, setup, across, d, frames),
        }
    }
    let (mut side, mut notes, mut c) = (Vec::new(), vec![across as u32, frames.len() as u32], Encoder::new());
    if method == FLAT { flat::save(planes, &mut notes) }
    let mut m = Models::new(method);
    let mut data = Vec::new(); // of Motion JPEG
    let (mut at, mut last, mut any) = (0, 0, false);
    let mut seen: Vec<&[u8]> = Vec::new(); // frames may come back later, in animations for example
    for &(a, n) in frames {
        if stopped() { return None }
        notes.push((a - at) as u32);
        side.extend_from_slice(&d[at..a]);
        tick(a + n - at);
        at = a + n;
        let f = &d[a..at];
        if let Some(ago) = seen.iter().rev().position(|s| *s == f) { notes.extend([SAME, ago as u32]); continue }
        seen.push(f);
        let (s, k) = (side.len(), notes.len());
        notes.push(MODEL);
        let done = if method == HAP {
            hap_read(f, &mut side, &mut notes, &mut last).map(|mut b| { let w = show(seen.len(), method, across, planes, b.len() / across); m.hap().code(&mut c, t, &mut b, across); shown(w, method, n) })
        } else if method == RED {
            red::read(f, &mut side, true).map(|r| { notes.push(n as u32); let (a, b) = r.area(); let w = show(seen.len(), method, a, planes, b); m.red().code(&mut c, t, r); shown(w, method, n) })
        } else if method == MJPEG {
            jpeg_pack(t, f, seen.len() > 1).map(|(z, own)| { notes.extend([own as u32, n as u32, z.len() as u32]); data.extend_from_slice(&z) })
        } else if method == FLAT {
            let w = show(seen.len(), method, across, planes, 0);
            let r = flat::pack(&mut c, t, planes, f, &mut side, &mut notes);
            shown(w, method, n);
            r
        } else if method == PRORES_RAW {
            praw::read(f, &mut side, &mut notes).and_then(|f| {
                let plan = praw::plan(&side[s..], &mut notes[k + 1..].iter())?;
                let (a, b) = plan.area();
                let w = show(seen.len(), method, a, planes, b);
                m.raw().code(&mut c, t, f, &plan);
                shown(w, method, n);
                Some(())
            })
        } else {
            prores::read(f, &mut side, &mut notes, true).and_then(|f| {
                let (_, plan) = prores::plan(&side[s..], &mut notes[k + 1..].iter())?;
                let (a, b) = plan.area();
                let w = show(seen.len(), method, a, planes, b);
                m.prores().code(&mut c, t, f, &plan);
                shown(w, method, n);
                Some(())
            })
        };
        if done.is_some() { any = true; continue }
        side.truncate(s);
        notes.truncate(k);
        notes.extend([PLAIN, n as u32]);
        side.extend_from_slice(f);
    }
    if !any { return None }
    side.extend_from_slice(&d[at..]);
    let mut out = parts(&notes, side);
    out.extend_from_slice(&if method == MJPEG { data } else { c.finish() });
    Some(out)
}

/// The numbers and bytes that belong to a group, packed.
fn parts(notes: &[u32], side: Vec<u8>) -> Vec<u8> {
    let mut text = Vec::new();
    notes.iter().for_each(|&v| put(&mut text, v));
    let mut out = Vec::new();
    for part in [text, side] {
        let z = squeeze(&part);
        out.extend_from_slice(&(part.len() as u32).to_le_bytes());
        out.extend_from_slice(&(z.as_ref().map_or(0, |z| z.len()) as u32).to_le_bytes());
        out.extend_from_slice(z.as_ref().unwrap_or(&part));
    }
    out
}
fn read_parts(z: &mut &[u8], size: usize) -> Option<(Vec<u32>, Vec<u8>)> {
    let mut part = || {
        let word = |k: usize| Some(u32::from_le_bytes(z.get(k..k + 4)?.try_into().ok()?) as usize);
        let (n, packed) = (word(0)?, word(4)?);
        if n > 2 * size + (1 << 20) { return None }
        let used = if packed > 0 { packed } else { n };
        let b = z.get(8..8 + used)?;
        *z = &z[8 + used..];
        if packed > 0 { expand(b, n) } else { Some(b.to_vec()) }
    };
    let (text, side) = (part()?, part()?);
    let (mut text, mut notes) = (&text[..], Vec::new());
    while !text.is_empty() { notes.push(get(&mut text)?) }
    Some((notes, side))
}
fn take<'a>(side: &mut &'a [u8], n: usize) -> Option<&'a [u8]> { let b = side.get(..n)?; *side = &side[n..]; Some(b) }

/// A group of frames with the method for graphics cards. All frames are read first: it learns from them together.
/// Without `sure` it trusts that the frames were written in the usual way: that must be compared then.
fn pack_quick(method: u8, d: &[u8], frames: &[(usize, usize)], sure: bool) -> Option<(Vec<u8>, Option<usize>)> {
    let (mut side, mut notes) = (Vec::new(), vec![frames.len() as u32]);
    let (mut at, mut seen, mut layout): (_, Vec<&[u8]>, Option<tides::Layout>) = (0, Vec::new(), None);
    let mut all: Vec<tides::Frame> = Vec::new();
    let mut clock = std::time::Instant::now();
    for &(a, n) in frames {
        if stopped() { return None }
        notes.push((a - at) as u32);
        side.extend_from_slice(&d[at..a]);
        tick((a + n - at) / 2);
        at = a + n;
        let f = &d[a..at];
        if let Some(ago) = seen.iter().rev().position(|s| *s == f) { notes.extend([SAME, ago as u32]); continue }
        seen.push(f);
        let (s, k) = (side.len(), notes.len());
        notes.push(MODEL);
        // All frames that share a model must have the same size.
        let fits = |layout: &mut Option<tides::Layout>, new: Option<tides::Layout>| -> bool { match (&*layout, new) { (Some(l), Some(n)) => l.shape == n.shape, (None, Some(n)) => { *layout = Some(n); true } _ => false } };
        let done = if method == RED_QUICK {
            red::read(f, &mut side, sure).filter(|r| fits(&mut layout, red::tides(r))).map(|r| { notes.push(n as u32); red::to_tides(layout.as_ref().unwrap(), r) })
        } else {
            prores::read(f, &mut side, &mut notes, sure).and_then(|f| {
                let (_, plan) = prores::plan(&side[s..], &mut notes[k + 1..].iter())?;
                fits(&mut layout, prores::tides(&plan)).then(|| prores::to_tides(&plan, layout.as_ref().unwrap(), f, &mut side))
            })
        };
        if let Some(f) = done { all.push(f); continue }
        side.truncate(s);
        notes.truncate(k);
        notes.extend([PLAIN, n as u32]);
        side.extend_from_slice(f);
    }
    side.extend_from_slice(&d[at..]);
    crate::gpu::time("video: read", &mut clock);
    let l = layout?;
    let (done, card) = tides::pack(&l, &mut all, &|k| { tick(d.len() / 2 / k.max(1)); stopped() })?;
    let mut out = parts(&notes, side);
    out.extend_from_slice(&(all.len() as u32).to_le_bytes());
    out.extend_from_slice(&done);
    Some((out, card))
}

/// Also says where the frames are.
fn unpack_quick(method: u8, mut z: &[u8], size: usize) -> Option<(Vec<u8>, Vec<(usize, usize)>)> {
    let (notes, side) = read_parts(&mut z, size)?;
    let (mut notes, mut side) = (notes.iter(), &side[..]);
    let frames = u32::from_le_bytes(take(&mut z, 4)?.try_into().ok()?);
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut seen: Vec<std::ops::Range<usize>> = Vec::new();
    let (mut told, mut reader): (_, Option<tides::Reader>) = (0, None);
    let mut count = 0;
    // The second frame has one before it to predict from.
    let mut show = |r: &tides::Reader, old: Option<&tides::Frame>, size: usize, took: f32| {
        count += 1;
        if count != frames.min(2) { return }
        let Some(c) = watch::claim() else { return };
        let (kind, cell, usual) = if method == RED_QUICK { (watch::RED, 16, RED) } else { (watch::PRORES, 8, PRORES) };
        let seconds = watch::pace().map_or(took, |p| p.1);
        r.show(old, &c, kind, cell);
        c.show(watch::How { was: size, order: watch::BOARD, seconds, method: "fast", ..how(usual) });
    };
    for _ in 0..*notes.next()? {
        if stopped() { return None }
        tick(out.len() - told);
        told = out.len();
        out.extend_from_slice(take(&mut side, *notes.next()? as usize)?);
        let start = out.len();
        match *notes.next()? {
            SAME => {
                let r = seen.iter().rev().nth(*notes.next()? as usize)?.clone();
                if start + r.len() > size { return None }
                out.extend_from_within(r);
                continue;
            }
            PLAIN => out.extend_from_slice(take(&mut side, *notes.next()? as usize)?),
            _ if method == RED_QUICK => {
                let n = *notes.next()? as usize;
                if n > size - start.min(size) { return None }
                let mut f = red::empty(side)?;
                let r = tides::Reader::of(&mut reader, || red::tides(&f), &mut z, frames)?;
                let new = red::start_tides(&r.l, &f);
                let (begun, old) = (std::time::Instant::now(), r.before(watch::wanted()));
                r.next(new, &mut z)?;
                show(r, old.as_ref(), n, begun.elapsed().as_secs_f32());
                let (l, o) = r.now()?;
                red::from_tides(l, o, &mut f);
                side = side.get(red::write(&f, side, n, &mut out)?..)?;
            }
            _ => {
                let (_, plan) = prores::plan(side, &mut notes)?;
                let r = tides::Reader::of(&mut reader, || prores::tides(&plan), &mut z, frames)?;
                // The quality of the slices is after everything else of this frame.
                let used = prores::used(&plan, side)?;
                let quality = side.get(used..used + prores::slices(&plan))?;
                let mut new = r.l.empty();
                prores::spread(&plan, &r.l, quality, &mut new);
                let (begun, old) = (std::time::Instant::now(), r.before(watch::wanted()));
                r.next(new, &mut z)?;
                let whole = begun.elapsed();
                let (l, o) = r.now()?;
                let f = prores::from_tides(&plan, l, o, quality);
                if prores::write(&plan, &f, side, &mut out)? != used { return None }
                side = &side[used + quality.len()..];
                show(reader.as_ref()?, old.as_ref(), out.len() - start, whole.as_secs_f32());
            }
        }
        if out.len() > size { return None }
        seen.push(start..out.len());
    }
    out.extend_from_slice(side);
    (out.len() == size && notes.next().is_none() && z.is_empty()).then(|| (out, seen.iter().map(|r| (r.start, r.len())).collect()))
}

pub fn unpack_group(t: &Tables, method: u8, mut z: &[u8], size: usize) -> Option<Vec<u8>> {
    if stream(method) {
        let hevc = matches!(method, HEVC | HEVC_FAST);
        return match (mix::quick(), method >= AVC_FAST) {
            (true, true) => unpack_stream::<true, 1>(hevc, z, size), (false, true) => unpack_stream::<false, 1>(hevc, z, size),
            (true, false) => unpack_stream::<true, 2>(hevc, z, size), (false, false) => unpack_stream::<false, 2>(hevc, z, size),
        }
    }
    let (notes, side) = read_parts(&mut z, size)?;
    let mut notes = notes.iter();
    let mut side = &side[..];
    let mut c = Decoder::new(z);
    let mut m = Models::new(method);
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let (across, count) = (*notes.next()? as usize, *notes.next()?);
    if across == 0 { return None }
    let planes = if method == FLAT { flat::load(&mut notes)? } else { Vec::new() };
    let mut seen: Vec<std::ops::Range<usize>> = Vec::new();
    let mut told = 0;
    for _ in 0..count {
        if stopped() { return None }
        tick(out.len() - told);
        told = out.len();
        out.extend_from_slice(take(&mut side, *notes.next()? as usize)?);
        let start = out.len();
        match *notes.next()? {
            SAME => {
                let r = seen.iter().rev().nth(*notes.next()? as usize)?.clone();
                if start + r.len() > size { return None }
                out.extend_from_within(r);
                continue;
            }
            PLAIN => out.extend_from_slice(take(&mut side, *notes.next()? as usize)?),
            _ if method == HAP => {
                let (head, version, parts) = (*notes.next()? as usize, *notes.next()? as usize, *notes.next()? as usize);
                let lengths: Vec<usize> = notes.by_ref().take(parts).map(|v| *v as usize).collect();
                let all = lengths.iter().sum::<usize>();
                if version > 1 || lengths.len() != parts || all > 1 << 28 { return None }
                let mut b = vec![[0u16; 4]; all / 8];
                let w = show(seen.len() + 1, method, across, &planes, b.len() / across);
                m.hap().code(&mut c, t, &mut b, across);
                let raw: Vec<u8> = b.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
                out.extend_from_slice(take(&mut side, head)?);
                let mut at = 0;
                for n in lengths { out.extend_from_slice(&hap::snap(raw.get(at..at + n)?, PARTS[version])); at += n }
                shown(w, method, out.len() - start);
            }
            _ if method == RED => {
                let n = *notes.next()? as usize;
                if n > size - start.min(size) { return None }
                let r = red::empty(side)?;
                let (a, b) = r.area();
                let w = show(seen.len() + 1, method, a, &planes, b);
                m.red().code(&mut c, t, r);
                let used = red::write(m.red().last()?, side, n, &mut out)?;
                shown(w, method, n);
                side = side.get(used..)?;
            }
            _ if method == MJPEG => {
                let (own, n, packed) = (*notes.next()? == 1, *notes.next()? as usize, *notes.next()? as usize);
                if n > size - start.min(size) { return None }
                out.extend_from_slice(&jpeg_unpack(t, take(&mut z, packed)?, own, n, seen.len() > 1)?);
            }
            _ if method == FLAT => { let w = show(seen.len() + 1, method, across, &planes, 0); flat::unpack(&mut c, t, &planes, &mut side, &mut notes, &mut out)?; shown(w, method, out.len() - start) }
            _ if method == PRORES_RAW => {
                let plan = praw::plan(side, &mut notes)?;
                let (a, b) = plan.area();
                let w = show(seen.len() + 1, method, a, &planes, b);
                m.raw().code(&mut c, t, praw::empty(&plan), &plan);
                let used = praw::write(&plan, m.raw().last()?, side, &mut out)?;
                shown(w, method, out.len() - start);
                side = side.get(used..)?;
            }
            _ => {
                let (_, plan) = prores::plan(side, &mut notes)?;
                let (a, b) = plan.area();
                let w = show(seen.len() + 1, method, a, &planes, b);
                m.prores().code(&mut c, t, prores::empty(&plan), &plan);
                let used = prores::write(&plan, m.prores().last()?, side, &mut out)?;
                shown(w, method, out.len() - start);
                side = side.get(used..)?;
            }
        }
        if out.len() > size { return None }
        seen.push(start..out.len());
    }
    out.extend_from_slice(side);
    (out.len() == size && notes.next().is_none()).then_some(out)
}

/// Groups with fewer bytes stay with the usual method: the model of the other one alone would be a good part of them.
const SMALL: usize = 1 << 20;

/// How the method for graphics cards does this group. None if it can't, or if it doesn't save anything.
fn quicker(t: &Tables, method: u8, d: &[u8], p: &Piece, cards: &Mutex<Vec<usize>>) -> Option<(u8, Vec<u8>)> {
    let kind = match method { PRORES => PRORES_QUICK, RED => RED_QUICK, _ => return None };
    if d.len() < SMALL { return None }
    for sure in [false, true] {
        let begun = std::time::Instant::now();
        let (z, card) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pack_quick(kind, d, &p.frames, sure))).ok().flatten()?;
        // The window sees the prediction while it is checked, but at the speed of the packing.
        let (device, seconds) = (card.map_or(String::new(), crate::gpu::name), begun.elapsed().as_secs_f32() / p.frames.len() as f32);
        if watch::paced(device, seconds, || larger(t, kind, &z, d.len())).is_some_and(|b| b == d) {
            if z.len() + z.len() / 64 >= d.len() { return None }
            if let Some(k) = card { let mut c = cards.lock().unwrap(); if c.len() <= k { c.resize(k + 1, 0) } c[k] += 1 }
            return Some((kind, z));
        }
        if stopped() { return None }
    }
    None
}

fn smaller(t: &Tables, i: &Index, method: u8, d: &[u8], p: &Piece, quick: Option<&Mutex<Vec<usize>>>) -> Option<(u8, Vec<u8>)> {
    if let Some(cards) = quick.filter(|_| !p.frames.is_empty()) {
        if let Some(r) = quicker(t, method, d, p, cards) { return Some(r) }
        if stopped() { return None }
    }
    if !p.frames.is_empty() {
        if let Some(z) = pack_group(t, method, i.across, &i.planes, &i.setup, d, &p.frames) {
            if z.len() + z.len() / 64 < d.len() && (crate::pool::trusted() || larger(t, method, &z, d.len()).is_some_and(|b| b == d)) {
                // Where nearly everything repeats, LZMS may find even more.
                let other = (z.len() < d.len() / 10 && d.len() <= blocks::BLOCK).then(|| squeeze(d)).flatten();
                return Some(match other.filter(|o| o.len() < z.len() && expand(o, d.len()).is_some_and(|b| b == d)) { Some(o) => (LZMS, o), None => (method, z) });
            }
        }
        if stopped() { return None }
        if d.len() > blocks::BLOCK { return None } // stored
    }
    let begun = std::time::Instant::now();
    let z = squeeze(d);
    if !p.frames.is_empty() { blocks::show_repeats(d, z.as_ref().map_or(d.len(), |z| z.len()), begun.elapsed().as_secs_f32()) }
    z.filter(|z| crate::pool::trusted() || expand(z, d.len()).is_some_and(|b| b == d)).map(|z| (LZMS, z))
}

fn larger(t: &Tables, method: u8, z: &[u8], size: usize) -> Option<Vec<u8>> {
    match method {
        LZMS => { let begun = std::time::Instant::now(); let d = expand(z, size)?; if size > 1 << 16 { blocks::show_repeats(&d, z.len(), begun.elapsed().as_secs_f32()) } Some(d) }
        PRORES_QUICK | RED_QUICK => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            unpack_quick(method, z, size).map(|r| r.0)
        })).ok().flatten(),
        HAP..=PRORES_RAW => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unpack_group(t, method, z, size))).ok().flatten(),
        _ => None,
    }
}

/// Parts of a long video, from one end to the other. They show soon whether it is worth it. Nothing for short ones.
fn samples(i: &Index, from: &mut (impl Read + Seek), size: u64) -> std::io::Result<Vec<(Vec<u8>, Vec<(usize, usize)>)>> {
    const PART: usize = 1 << 20;
    const COUNT: usize = 5;
    let (mut all, mut at) = (Vec::new(), 0u64);
    for p in cut(i, size, usize::MAX) { let n = p.size as u64; if !p.frames.is_empty() { all.push((at, p.frames)) } at += n }
    if all.len() < COUNT + 1 { return Ok(Vec::new()) }
    let mut parts = Vec::new();
    for k in 0..COUNT {
        let (at, frames) = &all[(2 * k + 1) * all.len() / (2 * COUNT)];
        let n = frames.iter().take_while(|f| f.0 + f.1 <= PART).count().max(1);
        from.seek(SeekFrom::Start(*at))?;
        parts.push((full(from, frames[n - 1].0 + frames[n - 1].1)?, frames[..n].to_vec()));
    }
    Ok(parts)
}
/// A short part learns less than a whole piece, so it looks larger than it will be.
const MARGIN: f64 = 0.01;

/// Whatever happens, the samples are not waited for.
struct Over<'a>(&'a AtomicBool);
impl Drop for Over<'_> { fn drop(&mut self) { self.0.store(true, Relaxed) } }

/// The bytes that all numbers of a frame take, if there is a method for graphics cards.
fn heavy(i: &Index, from: &mut (impl Read + Seek)) -> Option<usize> {
    let method = i.method()?;
    let (at, size) = i.frames[i.frames.len() / 2];
    let d = from.seek(SeekFrom::Start(at)).and_then(|_| full(from, size as usize)).ok()?;
    let (mut side, mut notes) = (Vec::new(), Vec::new());
    let l = if method == RED { red::tides(&red::read(&d, &mut side, false)?) } else { prores::read(&d, &mut side, &mut notes, false)?; prores::tides(&prores::plan(&side, &mut notes.iter())?.1) };
    l.map(|l| l.whole * 2)
}
/// The numbers of a group may take this much memory.
const HEAVY: usize = 512 << 20;

/// Writes all pieces. Returns the checksum of the original, the bytes written, and what the header must say (`note`). Every piece was restored and compared before.
pub fn pack(t: &Tables, i: &Index, from: &mut (impl Read + Seek), size: u64, to: &mut impl Write, step: &dyn Fn(u64) -> bool) -> Result<([u8; 32], u64, usize), String> {
    let mut method = i.method().ok_or(DAMAGED)?;
    let fast = || FAST.load(Relaxed) || crate::gpu::USE.load(Relaxed) && !crate::gpu::names().is_empty();
    let heavy = if i.method().is_some_and(|m| [PRORES, RED].contains(&m)) && fast() { heavy(i, from) } else { None };
    let mut parts = Vec::new();
    if stream(method) {
        if !watch::once() { parts = samples(i, from, size).map_err(|e| format!("Can't read this file: {e}"))? }
        if !SMALLEST.load(Relaxed) { method += AVC_FAST - AVC }
    }
    from.seek(SeekFrom::Start(0)).map_err(|e| format!("Can't read this file: {e}"))?;
    let (mut hash, mut written, mut done, mut quick) = (Sha256::new(), 0u64, 0u64, false);
    let name = &watch::name();
    // Set when the samples say that it isn't worth it, and when they aren't needed any more.
    let (hopeless, over) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (left, count) = (&Mutex::new((0, 0, 0)), parts.len());
    let cards = &Mutex::new(Vec::new()); // groups that each of them did
    let r = std::thread::scope(|s| {
        for (d, frames) in parts {
            let (hopeless, over) = (&hopeless, &over);
            s.spawn(move || work(|| {
                stop_with(over);
                watch::set_name(name);
                let Some(z) = pack_group(t, method, i.across, &i.planes, &i.setup, &d, &frames).map(|z| z.len()).or_else(|| (!stopped()).then_some(d.len())) else { return };
                let mut l = left.lock().unwrap();
                *l = (l.0 + d.len(), l.1 + z, l.2 + 1);
                if l.2 < count { return }
                let share = l.1 as f64 / l.0 as f64;
                if std::env::var_os("FOTARKA_TRIAL").is_some() { eprintln!("trial {share:.4}") }
                if share > ENOUGH.load(Relaxed) as f64 / 1000.0 + MARGIN { hopeless.store(true, Relaxed) }
            }));
        }
        let _over = Over(&over);
        let mut busy = VecDeque::new();
        let mut pieces = cut(i, size, heavy.map_or(usize::MAX, |n| (HEAVY / n).max(2)));
        let mut most = window(pieces.iter().map(|p| p.size.max(p.frames.len() * heavy.unwrap_or(0) / 8)).max().unwrap_or(GROUP));
        // Some groups are at the graphics card, while the processor works on others.
        let more = if heavy.is_some() { crate::gpu::places() } else { 0 };
        if most > limit() { most += more }
        if watch::once() {
            // Only for the window: a part from the middle, not the start that is often black.
            let enough = pieces.iter().map(|p| p.frames.len()).max().unwrap_or(0).min(4);
            let middle = pieces.len() * 2 / 5;
            let k = (0..pieces.len()).filter(|k| pieces[*k].frames.len() >= enough).min_by_key(|k| k.abs_diff(middle)).unwrap_or(0);
            watch::EARLY.store(enough.min(3), std::sync::atomic::Ordering::SeqCst);
            let skip: usize = pieces.drain(..k).map(|p| p.size).sum();
            from.seek(SeekFrom::Start(skip as u64)).map_err(|e| format!("Can't read this file: {e}"))?;
            pieces.truncate(4);
        }
        let mut pieces = pieces.into_iter().peekable();
        while pieces.peek().is_some() || !busy.is_empty() {
            if busy.len() < most.min(limit() + 2 + more) {
                if let Some(p) = pieces.next() {
                    let d = full(from, p.size).map_err(|e| format!("Can't read this file: {e}"))?;
                    hash.update(&d);
                    let hopeless = &hopeless;
                    busy.push_back(begin(s, d.len(), 2, move || {
                        stop_with(hopeless);
                        watch::set_name(name);
                        let r = smaller(t, i, method, &d, &p, heavy.map(|_| cards));
                        if stopped() { return None }
                        let n = d.len();
                        Some((n, r.unwrap_or((STORED, d))))
                    }));
                    continue;
                }
            }
            let (n, (kind, z)) = first(&mut busy, done, step).flatten().ok_or(if stopped() { STOPPED } else { "The check failed, so nothing was saved." })?;
            quick |= kind > PRORES_RAW;
            let mut head = vec![kind];
            head.extend_from_slice(&(n as u32).to_le_bytes());
            head.extend_from_slice(&(z.len() as u32).to_le_bytes());
            to.write_all(&head).and_then(|_| to.write_all(&z)).map_err(|e| format!("Can't write: {e}"))?;
            written += (HEAD + z.len()) as u64;
            done += n as u64;
            crate::pool::set_made(done, written);
            if !step(done + ahead(&busy)) { return Err(STOPPED.to_string()) }
        }
        Ok(())
    });
    if r.is_err() && hopeless.load(Relaxed) && !stopped() { return Err(blocks::NO_GAIN.into()) }
    r?;
    crate::gpu::did_video(name, &cards.lock().unwrap());
    Ok((hash.finish(), written, if quick { 7 } else { note(i) }))
}

pub fn unpack(t: &Tables, from: &mut impl Read, size: u64, to: &mut impl Write, step: &dyn Fn(u64) -> bool) -> Result<[u8; 32], String> {
    let mut hash = Sha256::new();
    let name = &watch::name();
    std::thread::scope(|s| {
        let mut busy = VecDeque::new();
        let (mut left, mut done) = (size, 0u64);
        let (mut most, mut largest) = (2, 0);
        while left > 0 || !busy.is_empty() {
            if left > 0 && busy.len() < most {
                let h = full(from, HEAD).map_err(|_| DAMAGED)?;
                let word = |k: usize| u32::from_le_bytes([h[k], h[k + 1], h[k + 2], h[k + 3]]) as usize;
                let (kind, n, bytes) = (h[0], word(1), word(5));
                if n == 0 || n as u64 > left || n > GROUP * 4 + GAP as usize || bytes > n || kind > RED_QUICK || kind == STORED && bytes != n { return Err(DAMAGED.to_string()) }
                let z = full(from, bytes).map_err(|_| DAMAGED)?;
                if n > largest { (most, largest) = (window(n), n) }
                left -= n as u64;
                busy.push_back(begin(s, n, 1, move || { watch::set_name(name); if stopped() { None } else if kind == STORED { Some(z) } else { larger(t, kind, &z, n) } }));
                continue;
            }
            let d = first(&mut busy, done, step).flatten().ok_or(if stopped() { STOPPED } else { DAMAGED })?;
            hash.update(&d);
            to.write_all(&d).map_err(|e| format!("Can't write: {e}"))?;
            done += d.len() as u64;
            if !step(done + ahead(&busy)) { return Err(STOPPED.to_string()) }
        }
        Ok(())
    })?;
    Ok(hash.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Groups with frames that are not all alike, for both formats. The card is only used if there is one that works.
    #[test]
    fn quick_groups() {
        let red: Vec<Vec<u8>> = (0..4).map(|k| red::sample(3, 4, k)).collect();
        let pro: Vec<Vec<u8>> = (0..4).map(|k| prores::sample(70, 50, k, false)).collect();
        let deep: Vec<Vec<u8>> = (0..4).map(|k| prores::sample(48, 40, k, true)).collect();
        for (kind, all, other) in [(RED_QUICK, &red, red::sample(2, 4, 9)), (PRORES_QUICK, &pro, prores::sample(90, 50, 9, false)), (PRORES_QUICK, &deep, prores::sample(48, 40, 9, false))] {
            for sure in [false, true] {
                let (mut d, mut frames) = (vec![7u8; 100], Vec::new());
                for f in [&all[0], &all[1], &all[1], &other, &all[2], &vec![3u8; 5000], &all[3], &all[0]] { frames.push((d.len(), f.len())); d.extend_from_slice(f); d.extend_from_slice(b"sound") }
                let (z, _) = pack_quick(kind, &d, &frames, sure).unwrap();
                assert!(unpack_quick(kind, &z, d.len()).unwrap().0 == d);
                assert!(unpack_quick(kind, &z, d.len() + 1).is_none() && unpack_quick(kind, &z[..z.len() - 1], d.len()).is_none());
                // One wrong bit anywhere is an error or other bytes, and never anything worse.
                for k in (0..z.len() * 8).step_by(z.len() * 8 / 150 | 1) {
                    let mut bad = z.clone();
                    bad[k / 8] ^= 1 << (k % 8);
                    assert!(larger(&Tables::new(), kind, &bad, d.len()).is_none_or(|b| b != d) || k / 8 < 16);
                }
            }
        }
    }
}
