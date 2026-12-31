//! Finds the frames in video files that are no MOV or MP4: RED R3D, AVI, Y4M, SER, MKV, transport streams, plain H.264 and H.265, and H.264, H.265 or Apple ProRes in MXF.
use crate::{flat, red, video::{number, Index, Setup}};
use std::io::{Read, Seek, SeekFrom};

fn read(from: &mut (impl Read + Seek), at: u64, n: usize) -> Option<Vec<u8>> {
    let mut d = vec![0u8; n];
    from.seek(SeekFrom::Start(at)).ok()?;
    from.read_exact(&mut d).ok()?;
    Some(d)
}

pub fn index(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let start = read(from, 0, 16.min(size) as usize)?;
    if start.len() < 16 { return None }
    match &start[..4] {
        _ if &start[4..7] == b"RED" => r3d(from, size),
        b"RIFF" | b"RIFX" if &start[8..11] == b"AVI" => avi(from, size),
        b"YUV4" => y4m(from, size),
        b"LUCA" => ser(from, size),
        b"\x1A\x45\xDF\xA3" => mkv(from, size).or_else(|| prores(from, size)),
        b"\x06\x0E\x2B\x34" => mxf(from, size).or_else(|| prores(from, size)),
        [0, 0, 1, _] | [0, 0, 0, 1] => plain(from, 0, size),
        _ => packets(from, size),
    }
}

/// Packets that start at multiples of 512 bytes.
fn r3d(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let first = read(from, 0, 4)?;
    let mut at = number(&first, 0, 4)?;
    let mut frames = Vec::new();
    loop {
        at = at.div_ceil(512) * 512;
        // The next packet is after some empty space.
        let mut found = None;
        for _ in 0..64 {
            if at + 8 > size { break }
            let h = read(from, at, 8)?;
            if let Some(p) = red::packet(&h) { found = Some(p); break }
            if h.iter().any(|b| *b != 0) { break }
            at += 512;
        }
        let Some((n, picture)) = found else { break };
        if at + n as u64 > size { break }
        if picture { frames.push((at, n as u32)) }
        at += n as u64;
    }
    (!frames.is_empty()).then(|| Index { codec: *b"RED ", across: 1, frames, planes: Vec::new(), setup: Default::default() })
}

fn avi(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let word = |d: &[u8], at: usize| d.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as u64);
    let (mut at, mut ends) = (0u64, vec![size]);
    let (mut frames, mut streams, mut video) = (Vec::new(), 0u32, None::<(u32, [u8; 4], usize, usize, usize)>);
    while at + 8 <= size && frames.len() < 1 << 24 {
        while ends.len() > 1 && at >= *ends.last()? { ends.pop(); }
        let h = read(from, at, 12.min(size - at) as usize)?;
        let n = word(&h, 4)?;
        let id: [u8; 4] = h[..4].try_into().ok()?;
        if &id == b"RIFF" || &id == b"LIST" { ends.push(at + 8 + n); at += 12; continue }
        if n > size - at - 8 { break }
        if &id == b"strf" {
            // The first stream with a picture size is the video.
            if video.is_none() && n >= 40 {
                let f = read(from, at + 8, 40)?;
                let (w, h) = (word(&f, 4)? as usize, (word(&f, 8)? as u32 as i32).unsigned_abs() as usize);
                if word(&f, 0)? >= 40 && w > 0 && h > 0 && w < 1 << 16 && h < 1 << 16 { video = Some((streams, f[16..20].try_into().ok()?, w, h, f[14] as usize)) }
            }
            streams += 1;
        }
        if let Some(v) = video {
            let digits = [b'0' + (v.0 / 10) as u8, b'0' + (v.0 % 10) as u8];
            if id[..2] == digits && matches!(&id[2..], b"dc" | b"db") && n > 0 { frames.push((at + 8, n as u32)) }
        }
        at += 8 + n + (n & 1);
    }
    let (_, codec, w, h, depth) = video?;
    let planes = flat::planes(&codec, w, h, depth, true);
    let mut setup = Setup::default();
    if let (b"H264" | b"h264" | b"X264" | b"x264" | b"HEVC", Some(f)) = (&codec, frames.first()) {
        let d = read(from, f.0, f.1.min(1 << 20) as usize)?;
        let marks: Vec<usize> = d.windows(3).enumerate().filter(|w| w.1 == [0, 0, 1]).map(|w| w.0 + 3).collect();
        setup.sets = described(&codec == b"HEVC", &d, &marks);
    }
    (!frames.is_empty()).then_some(Index { codec, across: w.div_ceil(4).max(1), frames, planes, setup })
}

/// Videos of planets: pictures without compression, and at the end the time of each.
fn ser(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let h = read(from, 0, 178)?;
    if !h.starts_with(b"LUCAM-RECORDER") { return None }
    let word = |at: usize| u32::from_le_bytes(h[at..at + 4].try_into().unwrap()) as usize;
    let (kind, width, rows, depth, count) = (word(18), word(26), word(30), word(34), word(38));
    if width == 0 || rows == 0 || width > 1 << 16 || rows > 1 << 16 || !(1..=16).contains(&depth) || count == 0 { return None }
    let (channels, bytes) = (if kind >= 100 { 3 } else { 1 }, if depth > 8 { 2 } else { 1 });
    let row = width * channels * bytes;
    let all = row.checked_mul(rows).filter(|a| *a < 1 << 30)?;
    // Programs don't agree on what the note about the order of the bytes means: the smoother picture is right.
    let some = read(from, 178, all)?;
    let rough = |big: bool| some.chunks_exact(2 * channels * bytes).map(|b| { let v = |k: usize| if big { u16::from_be_bytes([b[k], b[k + 1]]) } else { u16::from_le_bytes([b[k], b[k + 1]]) }; v(0).abs_diff(v(channels * 2)) as u64 }).sum::<u64>();
    let big = bytes == 2 && rough(true) < rough(false);
    let frames: Vec<_> = (0..count as u64).map(|k| (178 + k * all as u64, all as u32)).take_while(|f| f.0 + all as u64 <= size).collect();
    let planes = vec![flat::Plane { width, channels, bits: bytes * 8, big, row, rows }];
    (!frames.is_empty()).then_some(Index { codec: *b"SER ", across: 1, frames, planes, setup: Default::default() })
}

fn y4m(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let start = read(from, 0, size.min(4096) as usize)?;
    if !start.starts_with(b"YUV4MPEG2 ") { return None }
    let end = start.iter().position(|b| *b == b'\n')?;
    let (mut w, mut h, mut kind) = (0usize, 0usize, "420");
    for part in std::str::from_utf8(&start[10..end]).ok()?.split(' ') {
        match part.as_bytes().first() { Some(b'W') => w = part[1..].parse().ok()?, Some(b'H') => h = part[1..].parse().ok()?, Some(b'C') => kind = &part[1..], _ => {} }
    }
    let deep = ["p10", "p12", "p14", "p16", "mono9", "mono1"].iter().any(|k| kind.contains(k));
    let (bits, bytes) = if deep { (16, 2) } else { (8, 1) };
    let plane = |width: usize, rows: usize| flat::Plane { width, channels: 1, bits, big: false, row: width * bytes, rows };
    let planes = if kind.starts_with("420") { vec![plane(w, h), plane(w.div_ceil(2), h.div_ceil(2)), plane(w.div_ceil(2), h.div_ceil(2))] }
        else if kind.starts_with("422") { vec![plane(w, h), plane(w.div_ceil(2), h), plane(w.div_ceil(2), h)] }
        else if kind.starts_with("444") && !kind.contains("alpha") { vec![plane(w, h); 3] }
        else if kind.starts_with("mono") { vec![plane(w, h)] } else { return None };
    let all = flat::size(&planes);
    if all == 0 || w > 1 << 16 || h > 1 << 16 { return None }
    let (mut at, mut frames) = (end as u64 + 1, Vec::new());
    while at < size {
        let h = read(from, at, 80.min(size - at) as usize)?;
        if !h.starts_with(b"FRAME") { break }
        at += h.iter().position(|b| *b == b'\n')? as u64 + 1;
        if at + all as u64 > size { break }
        frames.push((at, all as u32));
        at += all as u64;
    }
    (!frames.is_empty()).then_some(Index { codec: *b"Y4M ", across: 1, frames, planes, setup: Default::default() })
}

/// Every ProRes frame starts with its size and a name.
fn prores(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    const PART: usize = 8 << 20;
    let (mut at, mut frames, mut end) = (0u64, Vec::new(), 0u64);
    while at < size {
        let d = read(from, at, PART.min((size - at) as usize))?;
        let mut k = 0;
        while k + 8 <= d.len() {
            let Some(p) = d[k + 4..].windows(4).position(|w| w == b"icpf") else { break };
            let (from, n) = (at + (k + p) as u64, number(&d, k + p, 4)?);
            if from >= end && n > 100 && n < 1 << 28 && from + n <= size { frames.push((from, n as u32)); end = from + n }
            k = if end > at + (k + p) as u64 { (end - at).min(d.len() as u64) as usize } else { k + p + 1 };
        }
        // Other videos in these files have their name nowhere near the start.
        if frames.is_empty() && at >= 24 << 20 { return None }
        if d.len() < PART { break }
        at = (at + PART as u64 - 8).max(end.min(size));
    }
    (!frames.is_empty()).then_some(Index { codec: *b"apch", across: 1, frames, planes: Vec::new(), setup: Default::default() })
}

/// The first H.264 or H.265 track of an MKV. Its blocks may be anywhere, so the file is read from box to box.
fn mkv(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    // A number with its length in the first bits. None for the size: until something else starts.
    let num = |d: &[u8], keep: bool| -> Option<(u64, usize)> {
        let n = d.first()?.leading_zeros() as usize + 1;
        if n > 8 { return None }
        let v = number(d, 0, n)?;
        let mask = (1u64 << (7 * n)) - 1;
        Some((if keep { v } else if v & mask == mask { u64::MAX } else { v & mask }, n))
    };
    let (mut at, mut frames, mut track) = (0u64, Vec::new(), None::<(u64, bool, usize, Setup)>);
    let mut buffer = (0u64, Vec::new());
    while at < size && frames.len() < 1 << 24 {
        // Most boxes are small: read many at once.
        if at < buffer.0 || at + 32 > buffer.0 + buffer.1.len() as u64 { let n = (size - at).min(1 << 16); buffer = (at, read(from, at, n as usize)?) }
        let h = &buffer.1[(at - buffer.0) as usize..];
        let (id, a) = num(h, true)?;
        let (n, b) = num(h.get(a..)?, false)?;
        let start = at + (a + b) as u64;
        // Segment, Cluster, Tracks and BlockGroup: go inside.
        if [0x18538067, 0x1F43B675, 0x1654AE6B, 0xA0].contains(&id) { at = start; continue }
        if n > size.saturating_sub(start) { break }
        if id == 0xAE && track.is_none() && n < 1 << 20 {
            let d = read(from, start, n as usize)?;
            let (mut k, mut who, mut hevc, mut setup, mut wide) = (0, 0, None, None, 0);
            while k < d.len() {
                let (id, a) = num(&d[k..], true)?;
                let (n, b) = num(d.get(k + a..)?, false)?;
                k += a + b;
                if id == 0xE0 { continue }
                let v = d.get(k..k.checked_add(usize::try_from(n).ok()?)?)?;
                match id {
                    0xD7 => who = number(v, 0, v.len().min(8))?,
                    0x86 => hevc = match v { b"V_MPEG4/ISO/AVC" => Some(false), b"V_MPEGH/ISO/HEVC" => Some(true), _ => None },
                    0x63A2 => setup = Some(v.to_vec()),
                    0xB0 => wide = number(v, 0, v.len().min(4))? as usize,
                    _ => {}
                }
                k += v.len();
            }
            if let (Some(hevc), Some(d)) = (hevc, setup) { track = Some((who, hevc, wide, Setup::read(hevc, &d)?)) }
        } else if (id == 0xA3 || id == 0xA1) && n > 4 {
            let (who, a) = num(h.get(a + b..)?, false)?;
            // Only blocks with a single frame.
            if track.as_ref().is_some_and(|t| t.0 == who) && h.get(start as usize - at as usize + a + 2)? & 6 == 0 && n > a as u64 + 3 && n < 1 << 28 {
                frames.push((start + a as u64 + 3, (n - a as u64 - 3) as u32));
            }
        }
        at = start + n;
    }
    let (_, hevc, wide, setup) = track?;
    (!frames.is_empty()).then_some(Index { codec: if hevc { *b"HEVC" } else { *b"H264" }, across: wide.div_ceil(4).max(1), frames, planes: Vec::new(), setup })
}

/// H.264 or H.265 in the files of professional cameras, such as Sony XAVC. Everything in there has a name of 16 bytes and a length.
/// Most often every picture is a part of its own. Some programs put the whole video in one part.
fn mxf(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let (mut at, mut frames, mut track) = (0u64, Vec::new(), None::<[u8; 4]>);
    let mut buffer = (0u64, Vec::new());
    while at + 17 <= size && frames.len() < 1 << 24 {
        if at < buffer.0 || at + 32 > buffer.0 + buffer.1.len() as u64 { let n = (size - at).min(1 << 16); buffer = (at, read(from, at, n as usize)?) }
        let h = &buffer.1[(at - buffer.0) as usize..];
        if h.len() < 17 || h[..4] != [6, 14, 43, 52] { break }
        let (n, a) = if h[16] < 128 { (h[16] as u64, 1) } else { let k = (h[16] & 127) as usize; if k == 0 || k > 8 || h.len() < 17 + k { break } (number(h, 17, k)?, 1 + k) };
        let start = at + 16 + a as u64;
        if n > size.saturating_sub(start) { break }
        // A picture of a video. The last four bytes tell which video, if there are several.
        if h[4..7] == [1, 2, 1] && h[8..13] == [13, 1, 3, 1, 0x15] && n > 4 {
            let who: [u8; 4] = h[12..16].try_into().ok()?;
            if track.is_none() {
                let d = read(from, start, 4)?;
                if d[..3] != [0, 0, 1] && d[..] != [0, 0, 0, 1] { return None } // another kind of video
                track = Some(who);
            }
            if track == Some(who) { frames.push((start, n)) }
        }
        at = start + n;
    }
    let first = *frames.first()?;
    if frames.iter().any(|f| f.1 >= 1 << 28) || frames.len() == 1 { return if frames.len() == 1 { plain(from, first.0, first.0 + first.1) } else { None } }
    // What kind it is, and its descriptions, are at the start of the first picture.
    let mut all = plain(from, first.0, first.0 + first.1)?;
    all.frames = frames.into_iter().map(|f| (f.0, f.1 as u32)).collect();
    Some(all)
}

/// Only the parts of one picture after another, with markers. It is cut in front of the descriptions and pictures.
fn plain(from: &mut (impl Read + Seek), begin: u64, size: u64) -> Option<Index> {
    const PART: usize = 8 << 20;
    let start = read(from, begin, (size - begin).min(1 << 16) as usize)?;
    // The first description tells what it is. Notes may come before it; other videos use the highest bit.
    let mut kinds = start.windows(5).filter(|w| w[..3] == [0, 0, 1]).map(|w| (w[3], w[4])).take_while(|w| w.0 < 128);
    let hevc = kinds.find_map(|w| if [0x40, 0x42].contains(&w.0) && w.1 == 1 { Some(true) } else if w.0 & 31 == 7 && w.0 > 32 { Some(false) } else { None })?;
    let (mut at, mut frames, mut last) = (begin, Vec::new(), begin);
    while at < size {
        let d = read(from, at, PART.min((size - at) as usize))?;
        for k in 0..d.len().saturating_sub(5) {
            if d[k + 2] != 1 || d[k] != 0 || d[k + 1] != 0 { continue }
            // The first slice of a picture, or what is in front of one.
            let new = if hevc { let t = d[k + 3] >> 1 & 63; t < 32 && d[k + 5] & 128 > 0 } else { let t = d[k + 3] & 31; (t == 1 || t == 5) && d[k + 4] & 128 > 0 };
            let here = at + k as u64;
            if new && here > last + 3 { frames.push((last, (here - last) as u32)); last = here }
        }
        if d.len() < PART { break }
        at += PART as u64 - 5;
    }
    if size - last > u32::MAX as u64 { return None }
    frames.push((last, (size - last) as u32));
    // Later groups need the descriptions too.
    let marks: Vec<usize> = start.windows(3).enumerate().filter(|w| w.1 == [0, 0, 1]).map(|w| w.0 + 3).collect();
    let sets = described(hevc, &start, &marks);
    Some(Index { codec: if hevc { *b"HEVC" } else { *b"H264" }, across: 1, frames, planes: Vec::new(), setup: Setup { wide: 0, sets } })
}
fn described(hevc: bool, d: &[u8], marks: &[usize]) -> Vec<Vec<u8>> {
    marks.windows(2).filter(|w| w[0] < d.len() && if hevc { (32..35).contains(&(d[w[0]] >> 1 & 63)) } else { matches!(d[w[0]] & 31, 7 | 8) }).take(20)
        .map(|w| { let mut e = w[1] - 3; while e > w[0] && d[e - 1] == 0 { e -= 1 } d[w[0]..e].to_vec() }).collect()
}

/// Where the content of a transport packet starts: after its header.
pub fn content(p: &[u8]) -> usize { if p[3] & 16 == 0 { 188 } else if p[3] & 32 > 0 { (5 + p[4] as usize).min(188) } else { 4 } }
pub fn who(p: &[u8]) -> u16 { (p[1] as u16 & 31) << 8 | p[2] as u16 }

/// Transport streams: TS, and MTS or M2TS from cameras. A frame here is all packets from the start of a picture to the next one.
fn packets(from: &mut (impl Read + Seek), size: u64) -> Option<Index> {
    let start = read(from, 0, size.min(4 << 20) as usize)?;
    let step = [188, 192].into_iter().find(|s| start.len() > s * 8 && (0..8).all(|k| start[k * s + s - 188] == 0x47))?;
    let skip = step - 188;
    // The list of programs, then the list of streams.
    let (mut list, mut video) = (None, None);
    for p in start.chunks_exact(step).map(|p| &p[skip..]) {
        if p[0] != 0x47 { return None }
        let a = content(p);
        if p[1] & 64 == 0 || a >= 180 || !(who(p) == 0 || Some(who(p)) == list) { continue }
        let Some(t) = p.get(a + 1 + p[a] as usize..) else { continue };
        if t.len() < 12 { continue }
        let end = (3 + ((t[1] as usize & 15) << 8 | t[2] as usize)).min(t.len()).saturating_sub(4);
        if t[0] == 0 && end >= 12 { list = Some((t[10] as u16 & 31) << 8 | t[11] as u16) }
        if t[0] == 2 {
            let mut k = 12 + ((t[10] as usize & 15) << 8 | t[11] as usize);
            while k + 5 <= end {
                if t[k] == 0x1B || t[k] == 0x24 { video = Some(((t[k + 1] as u16 & 31) << 8 | t[k + 2] as u16, t[k] == 0x24)); break }
                k += 5 + ((t[k + 3] as usize & 15) << 8 | t[k + 4] as usize);
            }
        }
        if video.is_some() { break }
    }
    let (pid, hevc) = video?;
    let (mut at, mut frames, mut last) = (0u64, Vec::new(), None::<u64>);
    let part = step * 40000;
    while at < size {
        let d = read(from, at, part.min((size - at) as usize))?;
        let mut broken = false;
        for (k, p) in d.chunks_exact(step).enumerate() {
            let here = at + (k * step) as u64;
            if p[skip] != 0x47 { broken = true; if let Some(l) = last.take() { frames.push((l, (here - l) as u32)) } break }
            if who(&p[skip..]) == pid && p[skip + 1] & 64 > 0 {
                if let Some(l) = last { if here - l > 1 << 28 { return None } frames.push((l, (here - l) as u32)) }
                last = Some(here);
            }
        }
        if broken || d.len() < part { break }
        at += part as u64;
    }
    // Without the last one, which may be cut off.
    let mut v = Vec::new();
    for p in start.chunks_exact(step).map(|p| &p[skip..]).filter(|p| p[0] == 0x47 && who(p) == pid) { v.extend_from_slice(&p[content(p)..]); if v.len() > 1 << 17 { break } }
    let marks: Vec<usize> = v.windows(3).enumerate().filter(|w| w.1 == [0, 0, 1]).map(|w| w.0 + 3).collect();
    let sets = described(hevc, &v, &marks);
    (!frames.is_empty()).then_some(Index { codec: if hevc { *b"HEVC" } else { *b"H264" }, across: pid as usize, frames, planes: Vec::new(), setup: Setup { wide: if skip > 0 { 6 } else { 5 }, sets } })
}
