//! Tests for the camera formats, with pictures that are made here.
use crate::{camera::{self, How, Plan}, coder::*, crx, format, fuji, more};

/// A picture with soft shapes, edges, noise and white parts.
fn picture(w: usize, h: usize, bits: usize, low: i32) -> Vec<u16> {
    let mut r = 12345u32;
    let mut next = || { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 16) as i32 };
    let top = (1i32 << bits) - 1;
    let mut v = Vec::new();
    for y in 0..h { for x in 0..w {
        let c = [700, 1200, 1200, 500][(y & 1) * 2 + (x & 1)] << bits >> 12;
        let shape = if (x / 90 + y / 70) % 2 == 0 { 2 } else { 1 } * (100 + (x * 60 / w + y * 90 / h) as i32);
        let clean = c * shape / 130;
        let noise = (next() % 64 + next() % 64 - 63) * (1 + (clean as f32).sqrt() as i32) / 60;
        let sun = if (x as i32 - w as i32 / 2).pow(2) + (y as i32 - h as i32 / 3).pow(2) < 1600 { top } else { 0 };
        v.push((clean + noise + sun).clamp(low, top) as u16);
    } }
    v
}

fn tiff(magic: &[u8; 4], tags: &[(u16, u16, u32)], data: &[u8], place: u16, size: u16) -> Vec<u8> {
    let mut d = magic.to_vec();
    let start = 8 + 2 + 12 * (tags.len() as u32 + 2) + 4;
    d.extend(8u32.to_le_bytes());
    let mut all = tags.to_vec();
    all.push((place, 4, start));
    all.push((size, 4, data.len() as u32));
    all.sort();
    d.extend((all.len() as u16).to_le_bytes());
    for (t, kind, v) in all { d.extend(t.to_le_bytes()); d.extend(kind.to_le_bytes()); d.extend(1u32.to_le_bytes()); d.extend(v.to_le_bytes()) }
    d.extend(0u32.to_le_bytes());
    d.extend(data);
    d
}

fn back(name: &str, d: &[u8], how: How) {
    let t = Tables::new();
    assert!(camera::find(d).iter().any(|p| p.how == how), "{name}: not found");
    let z = format::pack(&t, d).unwrap();
    assert_eq!(z[16], if how.new() { 8 } else { 3 }, "{name}: packed in another way");
    assert!(format::unpack(&t, &z).unwrap() == d, "{name}: not the same");
    println!("{name}: {} -> {} ({:.1}%)", d.len(), z.len(), 100.0 * z.len() as f64 / d.len() as f64);
    // Damage must give an error, not another picture.
    for k in 0..40 { let mut z = z.clone(); let at = 600 + (z.len() - 700) * k / 40; z[at] ^= 1 << (k % 8); if let Ok(x) = format::unpack(&t, &z) { assert!(x == d) } }
    // Damaged photos must be packed in another way, or exactly.
    for k in 0..12 { let mut x = d.to_vec(); let at = d.len() * k / 12 + 3; x[at] ^= 1 << (k % 8); if let Ok(z) = format::pack(&t, &x) { assert!(format::unpack(&t, &z).unwrap() == x) } }
    let cut = &d[..d.len() * 2 / 3];
    if let Ok(z) = format::pack(&t, cut) { assert!(format::unpack(&t, &z).unwrap() == cut) }
}

fn plan(how: How, w: usize, h: usize, a: [usize; 8], size: usize) -> Plan { Plan { how, width: w, height: h, period: 2, a, areas: vec![(0, size)] } }

/// The numbers that Panasonic would store for these pixels: the smallest step that fits.
fn steps(px: &[u16], version: usize, bits: usize) -> Vec<u16> {
    let n = if bits == 14 { 11 } else { 14 };
    let mut out = Vec::new();
    for g in px.chunks(n) {
        let mut size = 3;
        for s in (0..4).rev() {
            let mut o = Vec::new();
            let mut ok = true;
            let mut last = [0i32; 2];
            for (p, &v) in g.iter().enumerate() {
                let step = 1 << [0, 1, 2, 4][s];
                let mut q = v as i32;
                if version == 4 {
                    if p > 1 {
                        let mut from = last[p & 1] - 0x80 * step;
                        if from < 0 || step == 16 { from &= step - 1 }
                        q = (q - from) / step;
                        if q < 1 || q > 255 { ok = false; q = q.clamp(1, 255) }
                        last[p & 1] = from + q * step;
                    } else { last[p & 1] = q }
                } else {
                    q += 15;
                    if p > 1 {
                        let half = (1 << (bits - 5)) * step;
                        let from = if half < 1 << (bits - 1) && last[p & 1] > half { last[p & 1] - half } else { 0 };
                        q = (q - from) / step;
                        let most = (1 << (bits - 4)) - 1;
                        if q < 0 || q > most { ok = false; q = q.clamp(0, most) }
                        last[p & 1] = from + q * step;
                    } else { last[p & 1] = q }
                }
                o.push(q as u16 | if p % 3 == 2 { (s as u16) << 14 } else { 0 });
            }
            if s == 3 || ok { size = out.len(); out.extend(o); if s < 3 { out.drain(size - n..size); } } else { break }
        }
        let _ = size;
    }
    out
}

#[test]
fn panasonic() {
    for (version, bits, w) in [(4usize, 12usize, 1400usize), (5, 12, 1400), (5, 14, 1008), (6, 14, 1100), (6, 12, 1400), (7, 14, 1008)] {
        let (d, how) = rw2(version, bits, w, 900);
        back(&format!("Panasonic {version} with {bits} bits"), &d, how);
    }
}
fn rw2(version: usize, bits: usize, w: usize, h: usize) -> (Vec<u8>, How) {
    let px = picture(w, h, bits, 16);
    let n = [0, 0, 0, 0, 14, 128 / bits, if bits == 14 { 11 } else { 14 }, 9][version];
    let (how, mut a, px) = if version == 4 || version == 6 { (How::Steps, [version, bits, 0, 0, 0, 0, 0, 0], steps(&px, version, bits)) } else { (How::Panasonic, [bits, 0, 0, 0, 0, 0, 0, 0], px) };
    let mut size = w * h / n * 16;
    let mut left = Vec::new();
    if version < 6 { let all = size.div_ceil(0x4000) * 0x4000; left = vec![0; all - size]; size = all; if version == 4 { a[2] = 0x1FF8 } else { a[1] = 0x1FF8 } }
    let data = more::write(&plan(how, w, h, a, size), &px, &left).unwrap();
    let d = tiff(b"IIU\0", &[(2, 3, w as u32), (3, 3, h as u32), (10, 3, bits as u32), (45, 3, version as u32)], &data, 0x118, 0x117);
    (d, how)
}

#[test]
fn olympus_and_pentax() {
    back("Olympus", &orf(1200, 800), How::Olympus);
    back("Pentax", &pef(1200, 800), How::Pentax);
}
fn orf(w: usize, h: usize) -> Vec<u8> {
    let data = more::write(&plan(How::Olympus, w, h, [0; 8], 0), &picture(w, h, 12, 0), &[0; 7]).unwrap();
    tiff(b"IIRO", &[(256, 4, w as u32), (257, 4, h as u32), (258, 3, 16), (259, 3, 1)], &data, 273, 279)
}
fn pef(w: usize, h: usize) -> Vec<u8> {
    let px = picture(w, h, 12, 0);
    let tags = [(256, 4, w as u32), (257, 4, h as u32), (258, 3, 12), (259, 3, 65535)];
    let empty = tiff(b"II*\0", &tags, &[0; 100], 273, 279);
    let p = camera::find(&empty).into_iter().find(|p| p.how == How::Pentax).unwrap();
    let mut p = plan(How::Pentax, w, h, p.a, 0);
    let mut size = 0;
    // (The writer wants to know the size: try until it is right.)
    let data = loop { p.areas[0].1 = size; match camera::write_any(&p, &px, &[]) { Ok(d) => break d, Err(n) => size = n } };
    tiff(b"II*\0", &tags, &data, 273, 279)
}

#[test]
fn canon() {
    let (w, h) = (1200usize, 800usize);
    for (levels, tiles) in [(0usize, 1usize), (0, 2), (3, 1), (3, 2)] {
        let d = crx::made(&picture(w, h, 14, 0), w, h, levels, tiles);
        back(&format!("Canon with {levels} levels and {tiles} tiles"), &d, if levels == 0 { How::Canon } else { How::Wavelet });
    }
}

#[test]
fn fujifilm() {
    let (w, h) = (1200usize, 804usize);
    for (xtrans, bits) in [(true, 14), (false, 14), (true, 16), (false, 16)] {
        let mut px = picture(w, h, bits, 0);
        if xtrans { for (i, v) in px.iter_mut().enumerate() { let g = [[1, 1, 0, 1, 1, 2], [1, 1, 2, 1, 1, 0], [2, 0, 1, 0, 2, 1]][[0, 1, 2, 1, 0, 2][i / w % 6]][i % w % 6]; let _ = g; *v = (*v as usize * [3, 4, 2][g] / 4) as u16 } }
        back(&format!("Fujifilm {}, {bits} bits", if xtrans { "X-Trans" } else { "Bayer" }), &fuji::made(&px, w, h, xtrans, bits), How::Fuji);
    }
}

/// Which of these does the graphics card pack? The guide has the same list.
#[test]
fn with_the_card() {
    crate::gpu::USE.store(true, std::sync::atomic::Ordering::SeqCst); // (pictures as small as those above never get there)
    if crate::gpu::names().is_empty() { return println!("no graphics card") }
    let (w, h) = (2520usize, 1680usize);
    let px = picture(w, h, 14, 0);
    let all = [("Canon CR3, lossless", crx::made(&px, w, h, 0, 2), true), ("Canon CR3, C-RAW", crx::made(&px, w, h, 3, 2), false), ("Fujifilm, Bayer", fuji::made(&px, w, h, false, 14), true), ("Fujifilm, X-Trans", fuji::made(&px, w, h, true, 14), false),
        ("Olympus", orf(w, h), true), ("Pentax", pef(w, h), true), ("Panasonic 5", rw2(5, 12, w, h).0, true), ("Panasonic 7", rw2(7, 14, w, h).0, true), ("Panasonic 6", rw2(6, 14, 2530, h).0, false)];
    for (name, d, card) in all {
        let t = Tables::new();
        let z = format::pack(&t, &d).unwrap();
        println!("{name}: kind {}, {:.1}%", z[16], 100.0 * z.len() as f64 / d.len() as f64);
        assert_eq!(z[16] == 12, card, "{name}");
        assert!(format::unpack(&t, &z).unwrap() == d, "{name}: not the same");
    }
}

/// The window gets a recording of every kind of RAW photo, while it is packed and while it is restored, and the result is the same with and without it.
/// MADE=folder keeps the files and the recordings.
#[test]
fn all_are_shown() {
    let t = Tables::new();
    let (w, h) = (1200usize, 804usize);
    let mut all: Vec<(String, Vec<u8>, u32)> = Vec::new();
    for (l, k) in [(0usize, 1usize), (3, 1), (3, 2)] { all.push((format!("canon {l} {k}.cr3"), crx::made(&picture(w, h, 14, 0), w, h, l, k), if l == 0 { 0 } else { 10 })) }
    for x in [true, false] { all.push((format!("fuji {x}.raf"), fuji::made(&picture(w, h, 14, 0), w, h, x, 14), 0)) }
    all.push(("olympus.orf".into(), orf(w, h), 0));
    all.push(("pentax.pef".into(), pef(w, h), 0));
    for (v, bits, w) in [(4usize, 12usize, 1400usize), (5, 12, 1400), (6, 14, 1100), (7, 14, 1008)] { all.push((format!("panasonic {v}.rw2"), rw2(v, bits, w, 900).0, 0)) }
    let keep = |name: &str, d: &[u8]| if let Ok(f) = std::env::var("MADE") { std::fs::write(std::path::Path::new(&f).join(name), d).unwrap() };
    for (name, d, kind) in &all {
        keep(name, d);
        let good = |v: &[u8], what: &str| {
            let word = |k: usize| u32::from_le_bytes(v[8 + 4 * k..12 + 4 * k].try_into().unwrap()) as usize;
            assert!(v.starts_with(b"ARWTRC3\0") && word(0) == *kind as usize && word(1) > 50 && word(2) > 40 && word(5) > 100, "{name}, {what}");
        };
        let mut seen = Vec::new();
        let plain = format::pack_by(&t, d, None, false).unwrap();
        assert!(format::pack_by(&t, d, Some(&mut seen), false).unwrap() == plain, "{name}: another result");
        good(&seen, "packed");
        keep(&format!("{name}.packed"), &seen);
        let mut again = Vec::new();
        assert!(format::unpack_with(&t, &plain, Some(&mut again)).unwrap() == *d, "{name}: not the same");
        good(&again, "restored");
        keep(&format!("{name}.restored"), &again);
        // The prediction is the same in both directions.
        let n = |v: &[u8]| { let word = |k: usize| u32::from_le_bytes(v[8 + 4 * k..12 + 4 * k].try_into().unwrap()) as usize; (44 + 4 * word(3) + 4 + 4 * word(8), word(1) * word(2) * 7) };
        let ((a, m), (b, _)) = (n(&seen), n(&again));
        assert!(seen[a..a + m] == again[b..b + m], "{name}: other pictures");
    }
}
