//! Does an original look damaged? It is packed like any other file, byte for byte. But somebody should know before the
//! good copy on the camera card is erased. Only the plan of the file is read here, never its pixels.
use std::io::{Read, Seek, SeekFrom};

const CUT: &str = "it ends too early, so part of it is missing";
const NIL: &str = "it contains only zeros where the data should begin";

/// A JPEG that has no end mark after its picture data.
pub fn jpeg(d: &[u8]) -> Option<&'static str> {
    if !d.starts_with(&[0xFF, 0xD8]) { return None }
    let mut at = 2;
    loop {
        // Between two marks there may be filling bytes.
        while d.get(at) == Some(&0xFF) && d.get(at + 1) == Some(&0xFF) { at += 1 }
        let (Some(&a), Some(&m)) = (d.get(at), d.get(at + 1)) else { return Some(CUT) };
        if a != 0xFF { return None } // not built like a JPEG: that is for others to judge
        at += 2;
        match m {
            0xD9 => return None,
            0x01 | 0xD0..=0xD7 => continue,
            _ => {}
        }
        let Some(n) = d.get(at..at + 2) else { return Some(CUT) };
        at += u16::from_be_bytes([n[0], n[1]]) as usize;
        if m == 0xDA {
            // The picture data goes on until a mark that is neither a zero nor a restart.
            loop {
                let Some(k) = d.get(at..).and_then(|r| r.iter().position(|&b| b == 0xFF)) else { return Some(CUT) };
                at += k;
                match d.get(at + 1) { None => return Some(CUT), Some(0 | 0xD0..=0xD7) => at += 2, Some(0xFF) => at += 1, _ => break }
            }
        }
    }
}

/// Every other kind: PNG, TIFF and the camera formats made from it, MP4 and MOV.
pub fn other(f: &mut (impl Read + Seek), size: u64, video: bool, headless: bool) -> Option<&'static str> {
    let start = read(f, 0, 4096)?;
    if !headless && start.len() >= 512 && start.iter().all(|&b| b == 0) { return Some(NIL) }
    if start.starts_with(b"\x89PNG\r\n\x1a\n") { return png(f, size) }
    if start.starts_with(b"II*\0") || start.starts_with(b"MM\0*") { return tiff(f, size, start[0] == b'I') }
    // Older MOV files begin with something else.
    if start.get(4..8).is_some_and(|k| k == b"ftyp" || video && [b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"].iter().any(|o| k == *o)) { return boxes(f, size, video) }
    None
}

/// Up to n bytes. None only if the disk can't be read: then packing says so.
fn read(f: &mut (impl Read + Seek), at: u64, n: u64) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    f.seek(SeekFrom::Start(at)).ok()?;
    f.take(n).read_to_end(&mut b).ok()?;
    Some(b)
}

/// Is a file of a well-known kind none of the pictures that we know at all? A wrong name for another picture is fine.
pub fn wrong(start: &[u8], ext: &str) -> Option<&'static str> {
    let what = match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" => "it is not a JPEG",
        "png" => "it is not a PNG",
        "tif" | "tiff" => "it is not a TIFF",
        "gif" => "it is not a GIF",
        "bmp" => "it is not a BMP",
        _ => return None,
    };
    const KNOWN: [&[u8]; 21] = [&[0xFF, 0xD8], b"\x89PNG", b"GIF8", b"II", b"MM", b"BM", b"BA", b"RIFF", b"RIFX", b"8BPS", &[0xFF, 0x0A], b"\0\0\0\x0CJXL", b"\0\0\0\x0CjP", &[0xFF, 0x4F, 0xFF, 0x51],
        &[0x76, 0x2F, 0x31, 1], b"SDPX", b"XPDS", b"#?", b"DDS ", b"qoif", b"SIMPLE"];
    (!start.is_empty() && !KNOWN.iter().any(|k| start.starts_with(k)) && start.get(4..8) != Some(b"ftyp")).then_some(what)
}

fn png(f: &mut (impl Read + Seek), size: u64) -> Option<&'static str> {
    let mut at = 8;
    for _ in 0..1_000_000 {
        let h = read(f, at, 8)?;
        if h.len() < 8 { return Some(CUT) }
        at += 12 + u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        if at > size { return Some(CUT) }
        if &h[4..] == b"IEND" { return None }
    }
    None
}

fn boxes(f: &mut (impl Read + Seek), size: u64, video: bool) -> Option<&'static str> {
    let (mut at, mut index) = (0, false);
    for _ in 0..100_000 {
        if at + 8 > size { break }
        let h = read(f, at, 16)?;
        let mut n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        if n == 1 && h.len() == 16 { n = u64::from_be_bytes(h[8..16].try_into().unwrap()) }
        index |= &h[4..8] == b"moov";
        if h[..8] == [0; 8] { break } // nothing was written here
        if n == 0 { return None } // until the end, wherever that is
        if n < 8 { return None }
        at = at.saturating_add(n);
        if at > size && matches!(&h[4..8], b"mdat" | b"moov" | b"moof" | b"mfra" | b"meta") { return Some(CUT) }
    }
    (video && !index).then_some("its index is missing, as happens when a recording is interrupted")
}

fn tiff(f: &mut (impl Read + Seek), size: u64, little: bool) -> Option<&'static str> {
    let two = |b: &[u8]| if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) } as u64;
    let four = |b: &[u8]| if little { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } as u64;
    let first = read(f, 4, 4)?;
    if first.len() < 4 { return Some(CUT) }
    let mut todo = vec![(four(&first), false)];
    let mut seen = 0;
    while let Some((at, next)) = todo.pop() {
        if at == 0 { continue }
        seen += 1;
        if seen > 64 { break }
        // Some programs leave nonsense where the place of a next page belongs.
        if at >= size { if next && at / 4 >= size { continue } return Some(CUT) }
        let n = read(f, at, 2)?;
        if n.len() < 2 { return Some(CUT) }
        let n = two(&n);
        let d = read(f, at + 2, n * 12 + 4)?;
        if (d.len() as u64) < n * 12 { return Some(CUT) }
        if d.len() as u64 == n * 12 + 4 { todo.push((four(&d[d.len() - 4..]), true)) }
        let mut short = false;
        let mut list = |tag: u64| -> Vec<u64> {
            let Some(e) = d.chunks_exact(12).find(|e| two(e) == tag) else { return vec![] };
            let (wide, count) = (match two(&e[2..]) { 3 => 2, 4 | 13 => 4, _ => return vec![] }, four(&e[4..]).min(1 << 20));
            let b = if wide * count <= 4 { e[8..].to_vec() } else { read(f, four(&e[8..]), wide * count).unwrap_or_default() };
            short |= (b.len() as u64) < wide * count;
            b.chunks_exact(wide as usize).take(count as usize).map(|v| if wide == 2 { two(v) } else { four(v) }).collect()
        };
        // Strips, tiles, and the camera's own preview: all of them must begin and end inside the file.
        // Some programs name a length that is too large. Without compression we know what a strip really needs.
        let one = |l: Vec<u64>| l.first().copied();
        let (wide, high, colours, kind) = (one(list(256)), one(list(257)), one(list(277)).unwrap_or(1), one(list(259)).unwrap_or(1));
        let (bits, rows) = (one(list(258)).filter(|b| [8, 16, 32].contains(b)), one(list(278)).or(high));
        // Colours may be stored one after the other.
        let apart = one(list(284)) == Some(2);
        let need = |k: usize| if let (Some(w), Some(h), Some(r), Some(bits), 1) = (wide, high, rows, bits, kind) { let k = if apart { k as u64 % h.div_ceil(r.max(1)).max(1) } else { k as u64 }; Some((w.saturating_mul(if apart { 1 } else { colours } * bits)).div_ceil(8).saturating_mul(r.min(h.saturating_sub(k * r)))) } else { None };
        for (start, length) in [(273, 279), (324, 325), (513, 514)] {
            let (a, mut b) = (list(start), list(length));
            if start == 273 { for (k, b) in b.iter_mut().enumerate() { if let Some(n) = need(k).filter(|&n| n > 0) { *b = n.min(*b) } } }
            if a.len() == b.len() && a.iter().zip(&b).any(|(a, b)| a + b > size) { return Some(CUT) }
        }
        todo.extend(list(330).into_iter().map(|at| (at, false)));
        if short { return Some(CUT) }
    }
    None
}
