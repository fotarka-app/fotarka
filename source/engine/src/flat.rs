//! Video without compression: every frame is one or more planes of plain numbers, for the models in raster.rs.
use crate::{watch, coder::*, raster::{self, Shape}};

/// Numbers have 8 or 16 bits, or 10: three in 32 bits, the first one in the lowest bits (v210).
#[derive(Clone, PartialEq, Debug)]
pub struct Plane { pub width: usize, pub channels: usize, pub bits: usize, pub big: bool, pub row: usize, pub rows: usize }

impl Plane {
    fn numbers(&self) -> usize { self.width * self.channels }
    fn used(&self) -> usize { match self.bits { 8 => self.numbers(), 10 => self.numbers() / 3 * 4, _ => self.numbers() * 2 } }
    fn good(&self) -> bool {
        self.width > 0 && self.rows > 0 && (1..=4).contains(&self.channels) && [8, 10, 16].contains(&self.bits) && self.width < 1 << 17 && self.rows < 1 << 17 && self.row < 1 << 21 && self.used() <= self.row
            && (self.bits != 10 || self.numbers() % 3 == 0)
    }
    fn read(&self, d: &[u8], px: &mut [u16]) {
        match self.bits {
            8 => for (p, b) in px.iter_mut().zip(d) { *p = *b as u16 },
            10 => for (p, b) in px.chunks_mut(3).zip(d.chunks(4)) { let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]); for k in 0..3 { p[k] = (v >> (10 * k) & 1023) as u16 } },
            _ => for (p, b) in px.iter_mut().zip(d.chunks(2)) { *p = if self.big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) } },
        }
    }
    fn write(&self, px: &[u16], d: &mut [u8]) {
        match self.bits {
            8 => for (p, b) in px.iter().zip(d) { *b = *p as u8 },
            10 => for (p, b) in px.chunks(3).zip(d.chunks_mut(4)) { b.copy_from_slice(&(p[0] as u32 & 1023 | (p[1] as u32 & 1023) << 10 | (p[2] as u32 & 1023) << 20).to_le_bytes()) },
            _ => for (p, b) in px.iter().zip(d.chunks_mut(2)) { b.copy_from_slice(&if self.big { p.to_be_bytes() } else { p.to_le_bytes() }) },
        }
    }
}

pub fn size(p: &[Plane]) -> usize { p.iter().map(|p| p.row * p.rows).sum() }

/// The planes of a frame, by the name of the format. `pad`: rows of RGB are filled up to 4 bytes, as in AVI files.
pub fn planes(codec: &[u8; 4], width: usize, height: usize, depth: usize, pad: bool) -> Vec<Plane> {
    let one = |width: usize, channels: usize, bits: usize, big: bool, row: usize| vec![Plane { width, channels, bits, big, row, rows: height }];
    let half = (width.div_ceil(2), height.div_ceil(2));
    let plane = |width: usize, channels: usize, rows: usize| Plane { width, channels, bits: 8, big: false, row: width * channels, rows };
    let out = match codec {
        b"2vuy" | b"UYVY" | b"HDYC" | b"yuvs" | b"YUY2" | b"YUYV" => one(half.0, 4, 8, false, half.0 * 4),
        b"v210" => one(width.div_ceil(6) * 3, 4, 10, false, width.div_ceil(48) * 128),
        b"v308" => one(width, 3, 8, false, width * 3),
        b"v408" | b"BGRA" | b"RGBA" | b"ARGB" => one(width, 4, 8, false, width * 4),
        b"b48r" => one(width, 3, 16, true, width * 6),
        b"b64a" => one(width, 4, 16, true, width * 8),
        b"raw " | b"\0\0\0\0" | b"DIB " | b"RGB " if depth == 24 || depth == 32 => { let n = width * depth / 8; one(width, depth / 8, 8, false, if pad { n.div_ceil(4) * 4 } else { n }) }
        b"I420" | b"IYUV" | b"YV12" => vec![plane(width, 1, height), plane(half.0, 1, half.1), plane(half.0, 1, half.1)],
        b"NV12" => vec![plane(width, 1, height), plane(half.0, 2, half.1)],
        b"Y800" | b"GREY" => vec![plane(width, 1, height)],
        _ => Vec::new(),
    };
    if out.iter().all(|p| p.good()) { out } else { Vec::new() }
}

pub fn save(p: &[Plane], n: &mut Vec<u32>) {
    n.push(p.len() as u32);
    for p in p { n.extend([p.width as u32, p.channels as u32, p.bits as u32, p.big as u32, p.row as u32, p.rows as u32]) }
}

pub fn load(n: &mut std::slice::Iter<u32>) -> Option<Vec<Plane>> {
    let count = *n.next()?;
    if count > 4 { return None }
    (0..count).map(|_| {
        let mut get = || n.next().map(|v| *v as usize);
        let p = Plane { width: get()?, channels: get()?, bits: get()?, big: get()? == 1, row: get()?, rows: get()? };
        p.good().then_some(p)
    }).collect()
}

/// Codes one frame. Only the ends of the rows and a few numbers go elsewhere.
pub fn pack(c: &mut Encoder, t: &Tables, planes: &[Plane], d: &[u8], side: &mut Vec<u8>, notes: &mut Vec<u32>) -> Option<()> {
    if d.len() != size(planes) { return None }
    let mut at = 0;
    let mut ready = Vec::new();
    for p in planes {
        let mut px = vec![0u16; p.numbers() * p.rows];
        let mut again = vec![0u8; p.row];
        for (row, px) in d[at..].chunks(p.row).zip(px.chunks_mut(p.numbers())) {
            p.read(row, px);
            if p.bits == 10 { p.write(px, &mut again[..p.used()]); if again[..p.used()] != row[..p.used()] { return None } }
        }
        at += p.row * p.rows;
        ready.push(px);
    }
    at = 0;
    for (k, (p, mut px)) in planes.iter().zip(ready).enumerate() {
        for row in d[at..].chunks(p.row).take(p.rows) { side.extend_from_slice(&row[p.used()..]) }
        at += p.row * p.rows;
        let max = if p.bits == 8 { 255 } else { px.iter().copied().max()?.max(1) as i32 };
        let s = Shape { width: p.width, channels: p.channels, max };
        let model = watch::hidden(|| raster::choose(t, &px, s));
        notes.extend([max as u32, model as u32]);
        // The first plane is the picture, the others are its colours.
        if k == 0 { raster::code(c, t, &mut px, s, model) } else { watch::hidden(|| raster::code(c, t, &mut px, s, model)) }
    }
    Some(())
}

pub fn unpack(c: &mut Decoder, t: &Tables, planes: &[Plane], side: &mut &[u8], notes: &mut std::slice::Iter<u32>, out: &mut Vec<u8>) -> Option<()> {
    for (k, p) in planes.iter().enumerate() {
        let (max, model) = (*notes.next()?, *notes.next()?);
        if max == 0 || max > 65535 || model > 1 || model == 1 && max > 255 || out.len() + p.row * p.rows > out.capacity() { return None }
        let mut px = vec![0u16; p.numbers() * p.rows];
        let s = Shape { width: p.width, channels: p.channels, max: max as i32 };
        if k == 0 { raster::code(c, t, &mut px, s, model as u8) } else { watch::hidden(|| raster::code(c, t, &mut px, s, model as u8)) }
        let mut row = vec![0u8; p.row];
        for px in px.chunks(p.numbers()) {
            let (a, b) = row.split_at_mut(p.used());
            p.write(px, a);
            let (e, rest) = side.split_at_checked(b.len())?;
            b.copy_from_slice(e);
            *side = rest;
            out.extend_from_slice(&row);
        }
    }
    Some(())
}
