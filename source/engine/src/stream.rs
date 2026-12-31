//! H.264 and H.265 inside a file: cuts frames into their parts, packs the pictures with the models, and builds the same bytes again.
use crate::{watch, avc, coder::*, hevc, vmodel::*};

/// Without the bytes that keep the data apart from its markers.
pub fn bare(n: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(n.len());
    let mut z = 0;
    for &b in n {
        if z >= 2 && b == 3 { z = 0; continue }
        o.push(b);
        z = if b == 0 { z + 1 } else { 0 };
    }
    o
}
/// And with them again.
fn dressed(d: &[u8], o: &mut Vec<u8>) {
    let mut z = 0;
    for &b in d {
        if z == 2 && b < 4 { o.push(3); z = 0 }
        o.push(b);
        z = if b == 0 { z + 1 } else { 0 };
    }
}

const FILL: [&[u8]; 3] = [&[0], &[0, 0, 3], &[0, 3, 0]];

/// What the pictures have in common, from the index of the file.
#[derive(Default)]
struct Sets { a: Vec<avc::Sps>, b: Vec<avc::Pps>, c: Vec<hevc::Sps>, d: Vec<hevc::Pps> }
impl Sets {
    fn learn(&mut self, hevc: bool, raw: &[u8]) {
        if raw.len() < 4 { return }
        // The newest one with a number counts.
        if hevc { match raw[0] >> 1 & 63 { 33 => if let Some(s) = hevc::sps(raw) { self.c.retain(|o| o.id != s.id); self.c.push(s) }, 34 => if let Some(p) = hevc::pps(raw) { self.d.retain(|o| o.id != p.id); self.d.push(p) }, _ => () } }
        else { match raw[0] & 31 { 7 => if let Some(s) = avc::sps(raw) { self.a.retain(|o| o.id != s.id); self.a.push(s) }, 8 => if let Some(p) = avc::pps(raw) { self.b.retain(|o| o.id != p.id); self.b.push(p) }, _ => () } }
    }
}
enum Head { A(avc::Slice), H(hevc::Slice) }
impl Head {
    fn read(s: &Sets, hevc: bool, raw: &[u8], before: Option<&hevc::Slice>) -> Option<Head> {
        if raw.len() < 4 { return None }
        if hevc { matches!(raw[0] >> 1 & 63, 0..=9 | 16..=21).then(|| hevc::header(raw, &s.c, &s.d, before))?.map(Head::H) } else { matches!(raw[0] & 31, 1 | 5).then(|| avc::header(raw, &s.a, &s.b))?.map(Head::A) }
    }
    /// Its size in bytes, with the part of a byte that belongs to the pictures already.
    fn size(&self) -> usize { match self { Head::A(s) => s.head.div_ceil(8), Head::H(s) => s.head / 8 } }
    /// Does it repeat the sizes of the rows?
    fn sized(&self) -> bool { matches!(self, Head::H(s) if s.entries.is_some()) }
    fn body(&self) -> usize { match self { Head::A(s) => s.head / 8, Head::H(s) => s.head / 8 } }
    /// The size of a picture, and whether a new one starts.
    fn area(&self) -> (usize, usize, bool) { match self { Head::A(s) => (s.w * 16, s.h * 16, s.first == 0), Head::H(s) => (s.s.w, s.s.h, s.first) } }
}
#[derive(Default)]
struct Views { a: avc::Pics, h: hevc::Pics }

/// Goes through one slice. Returns where it ended (reading), what was written, and where its rows end in that.
fn walk<M: Model, const READ: bool, const WRITE: bool>(h: &Head, raw: &[u8], m: &mut M, v: &mut Views, room: &mut Box<[i32; 1024]>) -> Option<(usize, Vec<u8>, Vec<usize>)> {
    match h {
        Head::A(s) => {
            v.a.next(s);
            let mut p = avc::Pen::default();
            let part = if s.cabac { 0 } else { s.head & 7 };
            if part > 0 { avc::Plain::bits(&mut p, part as u32, raw[s.head / 8] as u32 >> (8 - part)); }
            let mut w = avc::Walk::<M, READ, WRITE> { r: avc::Reader::new(raw, s.head / 8, s), w: avc::Writer::new(s), b: avc::Bits { d: raw, at: s.head }, p, m, s, pics: &mut v.a };
            let end = w.run()?;
            Some((end, if s.cabac { w.w.out } else { w.p.out }, Vec::new()))
        }
        Head::H(s) => {
            v.h.next(s);
            let mut w = hevc::Walk::<M, READ, WRITE> { r: hevc::reader(raw, s), w: hevc::writer(s), m, s, pics: &mut v.h, now: Default::default(), l: std::mem::replace(room, Box::new([0; 1024])), cuts: Vec::new() };
            let end = w.run();
            let (out, cuts) = (w.w.out, w.cuts);
            Some((end?, out, cuts))
        }
    }
}

/// Fills in the sizes of the rows of an H.265 picture, which its header repeats. False if they are not as expected.
fn sizes(raw: &mut [u8], s: &hevc::Slice, cuts: &[usize]) -> bool {
    let Some((at, n, bits)) = s.entries else { return false };
    if n != cuts.len() || n == 0 { return false }
    let mut o = Vec::with_capacity(n);
    let (mut z, mut extra, mut k, mut last) = (0, 0usize, 0, 0usize);
    for (i, &b) in raw[s.head / 8..].iter().enumerate() {
        while k < n && cuts[k] == i { o.push(i + extra - last); last = i + extra; k += 1 }
        if z == 2 && b < 4 { extra += 1; z = 0 }
        z = if b == 0 { z + 1 } else { 0 };
    }
    if o.len() != n || o.iter().any(|v| *v == 0 || bits < 32 && (*v - 1) >> bits > 0) { return false }
    let mut p = at;
    for v in o { for b in (0..bits).rev() { let m = 128 >> (p & 7); if (v - 1) >> b & 1 > 0 { raw[p >> 3] |= m } else { raw[p >> 3] &= !m } p += 1 } }
    true
}

/// With `G` = 1 every picture is read, packed and rebuilt in one go, and what the rebuilding shows is written after it. With 2, the way of older versions,
/// it is written before, so that takes a trial first.
pub struct Stream<C: Coder, const AVX: bool, const G: usize> { pub m: Real<C, AVX, G>, pub careful: bool, pub failed: bool, hevc: bool, wide: usize, sets: Sets, tried: Views, views: Views, last: Vec<u8>, /* the slice that parts of it may follow */ before: Option<Box<hevc::Slice>>, seen: usize, show: Option<watch::Claim>, /* the bytes of the picture that is shown */ was: usize, half: bool, small: Vec<u8>, room: Box<[i32; 1024]> }

impl<C: Coder, const AVX: bool, const G: usize> Stream<C, AVX, G> {
    /// `setup`: the descriptions from the index of the file.
    pub fn new(c: C, hevc: bool, wide: usize, setup: &[Vec<u8>]) -> Self {
        let mut sets = Sets::default();
        for s in setup { sets.learn(hevc, &bare(s)) }
        Stream { m: Real::new(c), careful: true, failed: false, hevc, wide, sets, tried: Views::default(), views: Views::default(), last: Vec::new(), before: None, seen: 0, show: None, was: 0, half: false, small: Vec::new(), room: Box::new([0; 1024]) }
    }
    pub fn finish(mut self) -> C { self.shown(); self.m.c }
    fn remember(&mut self, h: &Head) { if let Head::H(s) = h { if !s.joined && s.can_go_on() { self.before = Some(Box::new(s.clone())) } } }
    /// A new picture starts: is it one for the window?
    fn look(&mut self, h: &Head) {
        let (w, rows, new) = h.area();
        if !new { return }
        self.shown();
        self.seen += 1;
        // The first ones have nothing before them.
        if self.seen < watch::EARLY.load(std::sync::atomic::Ordering::SeqCst) { return }
        // Pictures of every second row are shown twice as high.
        self.half = matches!(h, Head::A(s) if s.field);
        (self.show, self.was) = (watch::claim(), 0);
        if self.show.is_some() { watch::begin(watch::Sheet::new(if self.hevc { watch::HEVC } else { watch::AVC }, std::time::Instant::now(), 4, w, rows)) }
    }
    fn shown(&mut self) { if let Some(s) = self.show.take() { s.end(0); s.show(watch::How { was: self.was, gain: 1.0, turn: 1 + self.half as u32 * 256, ..Default::default() }) } }

    /// The parts of a frame: how many bytes are in front of each, where it starts, and its size.
    fn parts(&self, d: &[u8]) -> Option<Vec<(usize, usize, usize)>> {
        let mut all = Vec::new();
        let mut at = 0;
        if self.wide > 0 {
            while at < d.len() {
                let n = d.get(at..at + self.wide)?.iter().fold(0usize, |v, b| v << 8 | *b as usize);
                if n > d.len() - at - self.wide { return None }
                all.push((self.wide, at + self.wide, n));
                at += self.wide + n;
            }
            return Some(all);
        }
        let marker = |from: usize| d[from.min(d.len())..].windows(3).position(|w| w == [0, 0, 1]).map(|k| from + k);
        let mut next = marker(0)?;
        if d[..next].iter().any(|b| *b > 0) { return None }
        while next < d.len() {
            let start = next + 3;
            let front = start - at;
            let end = match marker(start) { Some(e) => { next = e; e } None => { next = d.len(); d.len() } };
            // zeros in front of a marker belong to it
            let mut e = end;
            while e > start && d[e - 1] == 0 { e -= 1 }
            if end == d.len() && e < end { e = end }
            all.push((front, start, e - start));
            at = e;
        }
        Some(all)
    }

    /// Packs one frame. False: it is not made as expected, and nothing was written.
    pub fn pack(&mut self, d: &[u8]) -> bool {
        let Some(parts) = self.parts(d) else { return false };
        self.m.count(parts.len(), 0);
        for (front, start, n) in parts {
            if self.wide == 0 { self.m.count(front, 1); }
            self.part(&d[start..start + n]);
            self.was += front + n;
            if self.failed { return false }
        }
        true
    }

    fn part(&mut self, nal: &[u8]) {
        let mut raw = bare(nal);
        let mut some = None;
        if let Some(h) = Head::read(&self.sets, self.hevc, &raw, self.before.as_deref()) {
            if G == 1 && !self.careful { return self.once(nal, raw, &h) }
            // First without a model: is the result the same to the last bit?
            if let Some((end, mut out, cuts)) = walk::<Nothing, true, true>(&h, &raw, &mut Nothing, &mut self.tried, &mut self.room) {
                let body = h.body();
                if end <= raw.len() && end - body == out.len() && !out.is_empty() {
                    let differs = raw[end - 1] ^ out[out.len() - 1];
                    *out.last_mut().unwrap() ^= differs;
                    let mut back = Vec::with_capacity(nal.len() + 8);
                    dressed(&raw[..end], &mut back);
                    // Whatever is after the picture is kept as it is.
                    if out[..] == raw[body..end] && nal.starts_with(&back) { some = Some((h, back.len(), differs, cuts)) }
                }
            }
        }
        let Some((h, end, differs, cuts)) = some else {
            self.m.count(0, 2);
            self.m.count(nal.len(), 3);
            let mut b = nal.to_vec();
            let old = std::mem::take(&mut self.small);
            self.m.bytes(&mut b, &old, 0);
            self.sets.learn(self.hevc, &raw);
            if b.len() < 4096 { self.small = b } else { self.small = old }
            return;
        };
        if G == 1 { return self.once(nal, raw, &h) }
        self.remember(&h);
        self.m.count(1, 2);
        let mut derived = false;
        if let Head::H(s) = &h {
            let was = raw[..h.size()].to_vec();
            derived = sizes(&mut raw, s, &cuts) && raw[..h.size()] == was[..];
            if derived { sizes_away(&mut raw, s) } else { raw[..h.size()].copy_from_slice(&was) }
        }
        self.head(&raw[..h.size()]);
        self.m.count(derived as usize, 7);
        self.tail(differs, &nal[end..]);
        self.look(&h);
        walk::<_, true, false>(&h, &raw, &mut self.m, &mut self.views, &mut self.room);
    }
    /// Reads, packs and rebuilds a slice at the same time. If it is not the same then, `failed` says that this group must be packed again, with care.
    fn once(&mut self, nal: &[u8], mut raw: Vec<u8>, h: &Head) {
        self.remember(h);
        self.m.count(1, 2);
        let (was, body) = (raw[..h.size()].to_vec(), h.body());
        if let Head::H(s) = h { sizes_away(&mut raw, s) }
        self.head(&raw[..h.size()]);
        self.look(h);
        let made = walk::<_, true, true>(h, &raw, &mut self.m, &mut self.views, &mut self.room);
        let derived = match (h, &made) { (Head::H(s), Some((_, _, cuts))) => sizes(&mut raw, s, cuts) && raw[..h.size()] == was[..], _ => false };
        raw[..h.size()].copy_from_slice(&was);
        let good = made.and_then(|(end, mut out, _)| {
            if end > raw.len() || end.checked_sub(body)? != out.len() { return None }
            let differs = raw[end - 1] ^ out.last()?;
            *out.last_mut()? ^= differs;
            let mut back = Vec::with_capacity(nal.len() + 8);
            dressed(&raw[..end], &mut back);
            (out[..] == raw[body..end] && nal.starts_with(&back)).then_some((differs, back.len()))
        });
        let Some((differs, end)) = good else { self.failed = true; return };
        if h.sized() {
            self.m.count(derived as usize, 7);
            if !derived { self.m.bytes(&mut was.clone(), &[], 10) }
        }
        self.tail(differs, &nal[end..]);
    }
    /// What the last byte of a picture has instead of the usual, and what comes after it.
    fn tail(&mut self, differs: u8, tail: &[u8]) {
        self.m.count(differs as usize, 4);
        let mut tail = tail.to_vec();
        self.m.count(tail.len(), 5);
        if !tail.is_empty() {
            // Some cameras fill up a picture in one of these ways.
            let way = FILL.iter().position(|f| tail.iter().zip(f.iter().cycle()).all(|(a, b)| a == b)).unwrap_or(FILL.len());
            self.m.count(way, 8);
            if way == FILL.len() { self.m.bytes(&mut tail, &[], 9) }
        }
    }
    fn head(&mut self, d: &[u8]) {
        self.m.count(d.len(), 6);
        let mut b = d.to_vec();
        let old = std::mem::take(&mut self.last);
        self.m.bytes(&mut b, &old, 1);
        self.last = b;
    }

    fn tail_back(&mut self, most: usize) -> Option<(u8, Vec<u8>)> {
        let differs = self.m.count(0, 4) as u8;
        let n = self.m.count(0, 5);
        if n > most { return None }
        let mut tail = vec![0; n];
        if n > 0 {
            match FILL.get(self.m.count(0, 8)) { Some(f) => tail.iter_mut().zip(f.iter().cycle()).for_each(|(a, b)| *a = *b), None => self.m.bytes(&mut tail, &[], 9) }
        }
        Some((differs, tail))
    }

    pub fn unpack(&mut self, out: &mut Vec<u8>, most: usize) -> Option<()> {
        for _ in 0..self.m.count(0, 0) {
            if out.len() > most { return None }
            let from = out.len();
            if self.wide == 0 {
                let front = self.m.count(0, 1);
                if front < 3 || front > most { return None }
                out.resize(out.len() + front - 1, 0);
                out.push(1);
            }
            let start = out.len();
            if self.wide > 0 { out.resize(start + self.wide, 0) }
            if self.m.count(0, 2) == 0 {
                let n = self.m.count(0, 3);
                if n > most { return None }
                let mut b = vec![0; n];
                let old = std::mem::take(&mut self.small);
                self.m.bytes(&mut b, &old, 0);
                self.sets.learn(self.hevc, &bare(&b));
                out.extend_from_slice(&b);
                if b.len() < 4096 { self.small = b } else { self.small = old }
            } else {
                let n = self.m.count(0, 6);
                if n > 1 << 16 { return None }
                let mut raw = vec![0; n];
                let old = std::mem::take(&mut self.last);
                self.m.bytes(&mut raw, &old, 1);
                let mut derived = G == 2 && self.m.count(0, 7) == 1;
                self.last = raw.clone();
                let before = if G == 2 { Some(self.tail_back(most)?) } else { None };
                let h = Head::read(&self.sets, self.hevc, &raw, self.before.as_deref())?;
                if h.size() != raw.len() { return None }
                self.remember(&h);
                self.look(&h);
                let (_, body, cuts) = walk::<_, false, true>(&h, &raw, &mut self.m, &mut self.views, &mut self.room)?;
                if G == 1 && h.sized() {
                    derived = self.m.count(0, 7) == 1;
                    if !derived { self.m.bytes(&mut raw, &[], 10) }
                }
                let (differs, tail) = match before { Some(t) => t, None => self.tail_back(most)? };
                raw.truncate(h.body());
                raw.extend_from_slice(&body);
                *raw.last_mut()? ^= differs;
                if let (true, Head::H(s)) = (derived, &h) { if !sizes(&mut raw, s, &cuts) { return None } }
                dressed(&raw, out);
                out.extend_from_slice(&tail);
            }
            if self.wide > 0 {
                let n = out.len() - start - self.wide;
                for k in 0..self.wide { out[start + k] = (n >> (8 * (self.wide - 1 - k))) as u8 }
            }
            self.was += out.len() - from;
        }
        Some(())
    }
}
/// The sizes of the rows are not kept: they follow from the pictures.
fn sizes_away(raw: &mut [u8], s: &hevc::Slice) {
    let Some((at, n, bits)) = s.entries else { return };
    for p in at..at + n * bits as usize { raw[p >> 3] &= !(128 >> (p & 7)) }
}
