//! Photos of other cameras, and compressed ARW photos. camera.rs finds the pixels; they are predicted by fast.rs.
//! Streams: the plan (with a checksum), up to 3 preview pictures, the bytes that can't be
//! made smaller, all other bytes in 4 parts, 16 strips.
use crate::{crx, bytes, camera::{self, How, Plan}, coder::*, fast, format::{sure, Kind}, jpeg, more, pool::{copy, parallel, same, work}, sha256::sha256, watch, waves};
use std::ops::Range;

const STRIPS: usize = 16;
const PREVIEWS: usize = 3;
const PARTS: usize = 4;
const PIECE: usize = 1 << 16;
const MOST_SIDE: usize = 24 << 20; // more than this would take too long

/// The end of the JPEG picture that begins at `at`, if it is of a kind that viewers can show.
fn jpeg_end(d: &[u8], mut at: usize) -> Option<usize> {
    at += 2;
    let mut shown = false;
    loop {
        if *d.get(at)? != 0xFF { return None }
        let kind = *d.get(at + 1)?;
        match kind {
            0xFF => { at += 1; continue }
            0xD9 => return shown.then_some(at + 2),
            0xC0..=0xC2 => shown = true,
            0xC4 | 0xDA..=0xDF | 0xE0..=0xEF | 0xFE => {}
            _ => return None,
        }
        at += 2 + ((*d.get(at + 2)? as usize) << 8 | *d.get(at + 3)? as usize).max(2);
        if kind == 0xDA {
            loop {
                at += d.get(at..)?.iter().position(|&b| b == 0xFF)?;
                if !matches!(*d.get(at + 1)?, 0 | 0xD0..=0xD7) { break }
                at += 2;
            }
        }
    }
}

/// Place and size of the JPEG pictures outside of the pixels, the largest first.
pub fn previews(d: &[u8], areas: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut areas = areas.to_vec();
    areas.sort();
    areas.push((d.len(), 0));
    let (mut out, mut from) = (Vec::new(), 0);
    for (start, size) in areas {
        let d = &d[..start];
        let mut at = from;
        while let Some(k) = d.get(at..).and_then(|d| d.windows(3).position(|w| w == [0xFF, 0xD8, 0xFF])) {
            at += k;
            match jpeg_end(d, at) {
                Some(end) => { if end - at > 4000 { out.push((at, end - at)) } at = end }
                None => at += 2,
            }
        }
        from = start + size;
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.1));
    out.truncate(PREVIEWS);
    out
}

/// The other bytes are divided between threads, but small amounts stay together.
fn part(size: usize) -> usize { size.div_ceil(PARTS).max(1 << 20) }

struct Notes { plan: Plan, values: usize, jpegs: Vec<(usize, usize)>, side: usize, left: usize, dense: Vec<usize> }

impl Notes {
    fn write(&self) -> Vec<u8> {
        let p = &self.plan;
        let mut v = vec![p.how as usize, p.width, p.height, p.period];
        v.extend(p.a);
        v.extend([self.values, self.side, self.left, p.areas.len(), self.jpegs.len(), self.dense.len()]);
        for a in p.areas.iter().chain(&self.jpegs) { v.extend([a.0, a.1]) }
        v.extend(&self.dense);
        let mut out: Vec<u8> = v.iter().flat_map(|&v| (v as u32).to_le_bytes()).collect();
        let check = sha256(&out);
        out.extend_from_slice(&check[..8]);
        out
    }
    fn read(z: &[u8]) -> Option<Self> {
        let (d, check) = z.split_at_checked(z.len().checked_sub(8)?)?;
        if sha256(d)[..8] != *check { return None }
        let v: Vec<usize> = d.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize).collect();
        let how = How::from(*v.first()?)?;
        let n = v.get(12..18)?;
        let (areas, jpegs) = (n[3], n[4]);
        if v.len() != 18 + 2 * (areas + jpegs) + n[5] { return None }
        let pairs: Vec<_> = v[18..18 + 2 * (areas + jpegs)].chunks(2).map(|p| (p[0], p[1])).collect();
        let plan = Plan { how, width: v[1], height: v[2], period: v[3], a: v[4..12].try_into().ok()?, areas: pairs[..areas].to_vec() };
        Some(Notes { plan, values: n[0], side: n[1], left: n[2], jpegs: pairs[areas..].to_vec(), dense: v[18 + pairs.len() * 2..].to_vec() })
    }
    /// The parts of the file that are neither pixels nor previews.
    fn others(&self, size: usize) -> Option<Vec<Range<usize>>> {
        let mut cuts = [&self.plan.areas[..], &self.jpegs].concat();
        cuts.sort();
        cuts.push((size, 0));
        let (mut out, mut at) = (Vec::new(), 0);
        for (start, n) in cuts {
            if start < at || start + n > size { return None }
            out.push(at..start);
            at = start + n;
        }
        Some(out)
    }
}

fn strip_rows(p: &Plan) -> usize {
    if p.period == 6 { p.height.div_ceil(6 * STRIPS) * 6 } else { (p.height.div_ceil(STRIPS) + 1) & !1 }
}

/// The colours of the pixels, for the window. `d`: the file; `gone`: bytes that are missing in it.
fn sensor(p: &Plan, d: &[u8], gone: usize) -> watch::Sensor { if p.period == 6 { watch::Sensor::xtrans(camera::xtrans(d, 0).or_else(|| camera::xtrans(d, gone))) } else { watch::Sensor::BAYER } }

fn strip<C: Coder>(p: &Plan, c: &mut C, px: &mut [u16], max: i32, w: Option<&mut watch::Strip>) {
    if p.period == 6 { fast::code_xtrans(c, px, p.width, max, w) } else { fast::code(c, px, p.width, max, w) }
}

struct Ready { plan: Plan, values: Vec<u16>, left: Vec<u8>, strips: Vec<Vec<u8>>, seen: Vec<watch::Strip>, waves: bool, shown: Vec<u8> }

/// Reads the pixels as this plan says, and packs them. None if the exact bytes would not come back.
fn pixels(t: &Tables, d: &[u8], p: &Plan, on: bool, only: bool, card: bool) -> Option<Ready> {
    if only && matches!(p.how, How::Wavelet | How::Sony | How::Steps) { return None }
    let was: usize = p.areas.iter().map(|a| a.1).sum();
    if p.how == How::Wavelet {
        let sheets = on.then(watch::Sheets::default);
        let (strips, left) = crx::pack(t, d, p, sheets.as_ref())?;
        let shown = sheets.and_then(|s| s.finish(crx::how(camera::turn(d).max(1) as u32, was))).unwrap_or_default();
        return Some(Ready { plan: p.clone(), values: Vec::new(), left, strips, seen: Vec::new(), waves: false, shown });
    }
    let begun = std::time::Instant::now();
    let real = |b: &[u8]| { let mut at = 0; p.areas.iter().all(|a| { at += a.1; b.get(at - a.1..at).is_some_and(|b| same(b, &d[a.0..a.0 + a.1])) }) && at == b.len() };
    let (rows, width) = (strip_rows(p), p.width);
    if p.how == How::Sony {
        let (mut px, mut heads) = work(|| camera::read_sony(d, p).filter(|(px, h)| real(&camera::write_sony(px, h))))?;
        let (strips, seen): (Vec<_>, Vec<_>) = parallel(px.chunks_mut(rows * width).zip(heads.chunks_mut(rows * width / 16)).map(|(x, h)| move || {
            let mut e = Encoder::new();
            let mut w = on.then(|| watch::Strip::new(begun, width, x.len() / width, watch::Sensor::BAYER));
            fast::code_sony(&mut e, x, h, width, w.as_mut());
            let z = e.finish();
            let (mut px, mut heads) = (vec![0; x.len()], vec![[0; 2]; h.len()]);
            fast::code_sony(&mut Decoder::new(&z), &mut px, &mut heads, width, None);
            ((px == x && heads == h).then_some(z), w)
        }).collect()).into_iter().unzip();
        let strips = strips.into_iter().collect::<Option<_>>()?;
        return Some(Ready { plan: p.clone(), values: Vec::new(), left: Vec::new(), strips, seen: seen.into_iter().flatten().collect(), waves: false, shown: Vec::new() });
    }
    // Lossless JPEG shares its work between threads itself.
    let own = matches!(p.how, How::Plain | How::Packed | How::Ljpeg | How::Panasonic | How::Steps | How::Canon | How::Fuji);
    let mut clock = std::time::Instant::now();
    let (mut px, left) = if own { camera::read(d, p) } else { work(|| camera::read(d, p)) }?;
    let again = if own { camera::write(p, &px, &left) } else { work(|| camera::write(p, &px, &left)) }?;
    crate::gpu::time("photo: read and written", &mut clock);
    if !real(&again) { return None }
    drop(again);
    crate::gpu::time("photo: compared", &mut clock);
    if p.how == How::Steps {
        // Panasonic's numbers are coded themselves; the largest pixel is noted.
        let steps = more::steps(p);
        let max = parallel(px.chunks(rows * width).map(|x| move || { let mut x = x.to_vec(); x.chunks_mut(width).for_each(|r| steps.row(r)); x.into_iter().max().unwrap_or(0) }).collect()).into_iter().max()? as usize;
        let mut plan = p.clone();
        plan.a[3] = max;
        let (strips, seen): (Vec<_>, Vec<_>) = parallel(px.chunks_mut(rows * width).map(|x| move || {
            let mut w = on.then(|| watch::Strip::new(begun, width, x.len() / width, watch::Sensor::BAYER));
            (sure(x, |e, x| fast::code_steps(e, x, width, max as i32, steps, w.as_mut()), |c, x| fast::code_steps(c, x, width, max as i32, steps, None)), w)
        }).collect()).into_iter().unzip();
        let strips = strips.into_iter().collect::<Option<_>>()?;
        return Some(Ready { plan, values: Vec::new(), left, strips, seen: seen.into_iter().flatten().collect(), waves: false, shown: Vec::new() });
    }
    // Some values never occur: number only those that do.
    let count = parallel(px.chunks(px.len().div_ceil(16).max(1 << 20)).map(|x| move || { let mut c = vec![0u32; 65536]; x.iter().for_each(|&v| c[v as usize] += 1); c }).collect());
    let count: Vec<u32> = (0..65536).map(|v| count.iter().map(|c| c[v]).sum()).collect();
    let values: Vec<u16> = (0..=65535).filter(|&v| count[v as usize] > 0).collect();
    // The graphics card is much faster. It has a method of its own, for the usual kind of sensor.
    let mut shown = Vec::new();
    let mut quick = |plan: &Plan, px: &mut [u16], max: u16, values: &[u16]| {
        if plan.period != 2 || !card { return None }
        let (strips, view) = waves::pack(t, px, width, plan.height, max as u32)?;
        if on { shown = view.show(px, camera::turn(d).max(1) as u32, values, was) }
        Some(strips)
    };
    // It does better with the values as they are, if there are no gaps between those that are frequent.
    let gaps: f64 = values.windows(2).map(|v| count[v[1] as usize] as f64 * ((v[1] - v[0]) as f64).log2()).sum();
    if gaps < px.len() as f64 * 0.01 {
        if let Some(strips) = quick(p, &mut px, *values.last()?, &[]) { return Some(Ready { plan: p.clone(), values: Vec::new(), left, strips, seen: Vec::new(), waves: true, shown }) }
    }
    let mut rank = vec![0u16; 65536];
    values.iter().enumerate().for_each(|(k, &v)| rank[v as usize] = k as u16);
    let (rank, max) = (&rank, values.len() as i32 - 1);
    parallel(px.chunks_mut(rows * width).map(|x| move || x.iter_mut().for_each(|v| *v = rank[*v as usize])).collect());
    // Fujifilm has two kinds of sensors: see which one this is.
    let mut plan = p.clone();
    if p.how == How::Plain && p.period == 6 && p.height > 200 {
        let part = &px[p.height / 12 * 6 * width..][..96 * width];
        let n = parallel([6, 2].map(|period| { let q = Plan { period, ..p.clone() }; move || { let mut e = Encoder::new(); strip(&q, &mut e, &mut part.to_vec(), max, None); e.finish().len() } }).into());
        if n[1] < n[0] { plan.period = 2 }
    }
    let p = &plan;
    crate::gpu::time("photo: values", &mut clock);
    if let Some(strips) = quick(p, &mut px, max as u16, &values) { return Some(Ready { plan, values, left, strips, seen: Vec::new(), waves: true, shown }) }
    if only { return None }
    let rows = strip_rows(p);
    let (strips, seen): (Vec<_>, Vec<_>) = parallel(px.chunks_mut(rows * width).map(|x| move || {
        let mut w = on.then(|| watch::Strip::new(begun, width, x.len() / width, sensor(p, d, 0)));
        (sure(x, |e, x| strip(p, e, x, max, w.as_mut()), |c, x| strip(p, c, x, max, None)), w)
    }).collect()).into_iter().unzip();
    let strips = strips.into_iter().collect::<Option<_>>()?;
    Some(Ready { plan, values, left, strips, seen: seen.into_iter().flatten().collect(), waves: false, shown: Vec::new() })
}

/// The numbers for the header, and all streams, and the kind of file: some can't be opened by old versions.
/// `only`: only if the graphics card does it. `card`: it may.
pub fn pack(t: &Tables, d: &[u8], show: Option<&mut Vec<u8>>, only: bool, card: bool) -> Option<([usize; 8], Vec<Vec<u8>>, Kind)> {
    let plans = camera::find(d);
    let mut aside = (0, 0);
    let mut clock = std::time::Instant::now();
    // The previews are packed at the same time as the pixels. Which bytes are pixels is nearly always clear from the start.
    let first = &plans.first()?.areas;
    let small = |areas: &[(usize, usize)]| {
        let found = previews(d, areas);
        let packed: Vec<_> = std::thread::scope(|s| {
            let all: Vec<_> = found.iter().copied().map(|j| s.spawn(move || Some((j, jpeg::pack(t, &d[j.0..j.0 + j.1]).ok()?)))).collect();
            all.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
        });
        (found, packed)
    };
    let (ready, early) = std::thread::scope(|s| {
        let early = (!only).then(|| s.spawn(|| small(first)));
        (plans.iter().find_map(|p| pixels(t, d, p, show.is_some(), only, card)), early.and_then(|e| e.join().ok()))
    });
    let ready = ready?;
    crate::gpu::time("photo: PIXELS", &mut clock);
    let turn = camera::turn(d);
    if let Some(s) = show {
        let was = ready.plan.areas.iter().map(|a| a.1).sum();
        *s = if ready.seen.is_empty() { ready.shown } else { watch::finish(ready.seen, strip_rows(&ready.plan), turn.max(1) as u32, &ready.values, was) };
    }
    let (found, mut small) = early.filter(|_| ready.plan.areas == *first).unwrap_or_else(|| small(&ready.plan.areas));
    let mut n = Notes { plan: ready.plan, values: ready.values.len(), jpegs: small.iter().map(|s| s.0).collect(), side: 0, left: ready.left.len(), dense: Vec::new() };
    crate::gpu::time("photo: previews", &mut clock);
    let mut side = Vec::new();
    if n.values > 0 {
        side = vec![0u8; 8192];
        ready.values.iter().for_each(|&v| side[v as usize >> 3] |= 1 << (v & 7));
    }
    // An unusual preview stays with the other bytes. Note where, so that it can be shown.
    if let (true, Some(j)) = (small.is_empty(), found.first()) {
        aside = (side.len() + j.0 - n.plan.areas.iter().filter(|a| a.0 < j.0).map(|a| a.1).sum::<usize>(), j.1);
    }
    n.others(d.len())?.into_iter().for_each(|r| side.extend_from_slice(&d[r]));
    side.extend_from_slice(&ready.left);
    n.side = side.len();
    // Parts that look like noise are packed already: keep them as they are.
    let (mut soft, mut dense) = (Vec::new(), Vec::new());
    for (k, p) in side.chunks(PIECE).enumerate() {
        let mut c = [0u32; 256];
        p.iter().for_each(|&b| c[b as usize] += 1);
        let bits: f64 = c.iter().filter(|&&c| c > 0).map(|&c| c as f64 * (p.len() as f64 / c as f64).log2()).sum();
        if p.len() == PIECE && bits > 7.9 * PIECE as f64 { dense.extend_from_slice(p); n.dense.push(k) } else { soft.extend_from_slice(p) }
    }
    if soft.len() > MOST_SIDE { return None }
    let size = part(soft.len());
    let mut soft = parallel(soft.chunks_mut(size).map(|p| move || bytes::sure(t, p)).collect()).into_iter().collect::<Option<Vec<_>>>()?;
    crate::gpu::time("photo: side", &mut clock);
    soft.resize(PARTS, Vec::new());
    let kind = if ready.waves { Kind::Waves } else if n.plan.how.new() { Kind::Later } else { Kind::Camera };
    let first = n.jpegs.first().copied().unwrap_or((0, 0));
    let mut streams = vec![n.write()];
    small.resize(PREVIEWS, ((0, 0), Vec::new()));
    streams.extend(small.into_iter().map(|s| s.1));
    streams.push(dense);
    streams.extend(soft);
    streams.extend(ready.strips);
    Some(([first.0, first.1, turn, aside.0, aside.1, 0, 0, 0], streams, kind))
}

/// How many streams come before the pixels.
pub const FIRST: usize = 2 + PREVIEWS + PARTS;

/// All bytes that are neither pixels nor previews with their own stream.
fn side(t: &Tables, z: &[u8], streams: &[Range<usize>], n: &Notes) -> Result<Vec<u8>, String> {
    let get = |k: usize| streams.get(k).and_then(|r| z.get(r.clone())).ok_or(String::new());
    let dense = get(1 + PREVIEWS)?;
    if dense.len() != n.dense.len() * PIECE || dense.len() > n.side { return Err(String::new()) }
    let mut soft = vec![0u8; n.side - dense.len()];
    let size = part(soft.len());
    let list: Vec<_> = soft.chunks_mut(size).enumerate().map(|(k, p)| Ok::<_, String>((get(2 + PREVIEWS + k)?, p))).collect::<Result<_, _>>()?;
    parallel(list.into_iter().map(|(z, p)| move || bytes::code(&mut Decoder::new(z), t, p)).collect());
    let (mut out, mut at, mut from) = (Vec::with_capacity(n.side), 0, 0);
    for k in 0..n.side.div_ceil(PIECE) {
        if n.dense.binary_search(&k).is_ok() { out.extend_from_slice(dense.get(from..from + PIECE).ok_or("")?); from += PIECE; continue }
        let m = PIECE.min(soft.len() - at);
        out.extend_from_slice(&soft[at..at + m]);
        at += m;
    }
    Ok(out)
}

/// The preview that has no stream of its own.
pub fn aside(t: &Tables, z: &[u8], streams: &[Range<usize>], place: (usize, usize)) -> Option<Vec<u8>> {
    let n = Notes::read(z.get(streams.first()?.clone())?)?;
    Some(side(t, z, streams, &n).ok()?.get(place.0..place.0.checked_add(place.1)?)?.to_vec())
}

/// `waves`: the pixels are packed with the method for graphics cards. `sure`: the card is not used now.
pub fn unpack(t: &Tables, z: &[u8], streams: &[Range<usize>], size: usize, show: Option<&mut Vec<u8>>, waves: bool, sure: bool) -> Result<Vec<u8>, String> {
    let (begun, on) = (std::time::Instant::now(), show.is_some());
    let get = |k: usize| streams.get(k).and_then(|r| z.get(r.clone())).ok_or(String::new());
    let n = Notes::read(get(0)?).ok_or("")?;
    let p = &n.plan;
    let others = n.others(size).ok_or("")?;
    let (rows, width, sony) = (strip_rows(p), p.width, p.how == How::Sony);
    let strips = &streams[FIRST.min(streams.len())..];
    let wave = p.how == How::Wavelet;
    if width == 0 || rows == 0 || !wave && !waves && strips.len() != p.height.div_ceil(rows) || waves && (p.period != 2 || wave || sony || p.how == How::Steps) || n.jpegs.len() > PREVIEWS { return Err(String::new()) }
    let mut px = vec![0u16; if wave || waves { 0 } else { width * p.height }];
    let mut heads = vec![[0u16; 2]; if sony { px.len() / 16 } else { 0 }];
    let was: usize = p.areas.iter().map(|a| a.1).sum();
    let mut view = None;
    let (side, jpegs, mut seen) = std::thread::scope(|s| {
        let side = s.spawn(|| side(t, z, streams, &n));
        let jpegs: Vec<_> = n.jpegs.iter().enumerate().map(|(k, j)| { let z = get(1 + k); s.spawn(move || jpeg::unpack(t, z?, j.1)) }).collect();
        let part = |x: &[u16], s: watch::Sensor| on.then(|| watch::Strip::new(begun, width, x.len() / width, s));
        let part = &part;
        // X-Trans: which colours the pixels have is in the headers.
        let (mut side, mut early) = (Some(side), None);
        let mut colours = watch::Sensor::BAYER;
        if on && p.period == 6 {
            let h = side.take().unwrap().join().unwrap_or(Err(String::new()))?;
            colours = sensor(p, h.get(if n.values > 0 { 8192 } else { 0 }..).unwrap_or(&[]), n.jpegs.iter().map(|j| j.1).sum());
            early = Some(h);
        }
        let seen: Vec<_> = if sony {
            parallel(px.chunks_mut(rows * width).zip(heads.chunks_mut(rows * width / 16)).zip(strips).map(|((x, h), r)| move || {
                let mut w = part(x, watch::Sensor::BAYER);
                fast::code_sony(&mut Decoder::new(&z[r.clone()]), x, h, width, w.as_mut());
                w
            }).collect()).into_iter().flatten().collect()
        } else if waves {
            let list: Vec<_> = strips.iter().map(|r| z.get(r.clone())).collect::<Option<_>>().ok_or("")?;
            let (new, v) = waves::unpack(t, &list, width, p.height, sure).ok_or("")?;
            px = new;
            if on { view = Some(v) }
            Vec::new()
        } else if wave { Vec::new() } else if p.how == How::Steps {
            let (steps, max) = (more::steps(p), p.a[3] as i32);
            parallel(px.chunks_mut(rows * width).zip(strips).map(|(x, r)| move || {
                let mut w = part(x, watch::Sensor::BAYER);
                fast::code_steps(&mut Decoder::new(&z[r.clone()]), x, width, max, steps, w.as_mut());
                w
            }).collect()).into_iter().flatten().collect()
        } else {
            parallel(px.chunks_mut(rows * width).zip(strips).map(|(x, r)| move || {
                let mut w = part(x, colours);
                strip(p, &mut Decoder::new(&z[r.clone()]), x, n.values as i32 - 1, w.as_mut());
                w
            }).collect()).into_iter().flatten().collect()
        };
        let jpegs = jpegs.into_iter().map(|h| h.join().unwrap_or(Err(String::new()))).collect::<Result<Vec<_>, _>>()?;
        Ok::<_, String>((match (side, early) { (Some(h), _) => h.join().unwrap_or(Err(String::new()))?, (_, e) => e.unwrap_or_default() }, jpegs, seen))
    })?;
    if side.len() != n.side { return Err(String::new()) }
    let (mut at, end) = (0, n.side.checked_sub(n.left).ok_or("")?);
    let turn = camera::turn(side.get(if n.values > 0 { 8192 } else { 0 }..).unwrap_or(&[])).max(1) as u32;
    let mut show = show;
    if let (Some(s), false, true) = (show.as_deref_mut(), seen.is_empty(), n.values == 0) { *s = watch::finish(std::mem::take(&mut seen), rows, turn, &[], was) }
    let areas = if sony { work(|| camera::write_sony(&px, &heads)) } else if wave { let list: Vec<_> = strips.iter().map(|r| z.get(r.clone())).collect::<Option<_>>().ok_or("")?; { let sheets = on.then(watch::Sheets::default); let d = crx::unpack(t, &list, p, &side[end..], sheets.as_ref()).ok_or("")?; if let (Some(s), Some(v)) = (show.as_deref_mut(), sheets.and_then(|s| s.finish(crx::how(turn, was)))) { *s = v } d } } else if p.how == How::Steps { camera::write(p, &px, &side[end..]).ok_or("")? } else {
        let mut values = Vec::new();
        if n.values > 0 || !waves {
            at = 8192;
            let table = side.get(..8192).ok_or("")?;
            values = (0..65536usize).filter(|i| table[i >> 3] >> (i & 7) & 1 == 1).map(|i| i as u16).collect();
            if values.is_empty() || values.len() != n.values { return Err(String::new()) }
            let list = &values;
            if let (Some(s), Some(v)) = (show.as_deref_mut(), view.take()) { *s = v.show(&px, turn, &values, was) }
            parallel(px.chunks_mut(rows * width).map(|x| move || x.iter_mut().for_each(|v| *v = list[(*v as usize).min(list.len() - 1)])).collect());
        }
        if let (Some(s), Some(v)) = (show.as_deref_mut(), view) { *s = v.show(&px, turn, &[], was) }
        if let (Some(s), false) = (show, seen.is_empty()) {
            // (The recording was made with the numbers, and needs the values only for its labels.)
            *s = watch::finish(seen, rows, turn, &values, was);
        }
        if matches!(p.how, How::Plain | How::Packed | How::Ljpeg | How::Panasonic | How::Canon | How::Fuji) { camera::write(p, &px, &side[end..]) } else { work(|| camera::write(p, &px, &side[end..])) }.ok_or("")?
    };
    let mut out = vec![0u8; size];
    for r in others {
        out[r.clone()].copy_from_slice(side.get(at..at + r.len()).ok_or("")?);
        at += r.len();
    }
    if at != end { return Err(String::new()) }
    let mut from = 0;
    for a in &p.areas {
        copy(areas.get(from..from + a.1).ok_or("")?, &mut out[a.0..a.0 + a.1]);
        from += a.1;
    }
    for (a, j) in n.jpegs.iter().zip(&jpegs) { out.get_mut(a.0..a.0 + a.1).filter(|o| o.len() == j.len()).ok_or("")?.copy_from_slice(j) }
    Ok(out)
}
