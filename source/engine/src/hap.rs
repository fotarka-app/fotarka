//! HAP video: every frame is a picture of 4 x 4 blocks with two colours (DXT1), packed with Snappy. Undoes Snappy, predicts
//! the blocks from their neighbours and the frame before, and makes exactly the same Snappy data again.
use crate::{watch, coder::*, mix::*};

pub type Block = [u16; 4]; // two colours, 16 choices of 2 bits

pub fn unsnap(d: &[u8], most: usize) -> Option<Vec<u8>> {
    let (mut n, mut i, mut s) = (0usize, 0, 0);
    loop {
        let b = *d.get(i)? as usize;
        i += 1;
        n |= (b & 127) << s;
        s += 7;
        if b < 128 { break }
        if s > 28 { return None }
    }
    if n > most { return None }
    let mut o = Vec::with_capacity(n);
    let le = |i: usize, k: usize| d.get(i..i + k).map(|b| b.iter().rev().fold(0usize, |v, &b| v << 8 | b as usize));
    while i < d.len() {
        let t = d[i] as usize;
        i += 1;
        if t & 3 == 0 {
            let mut l = t >> 2;
            if l >= 60 { let k = l - 59; l = le(i, k)?; i += k }
            o.extend_from_slice(d.get(i..i + l + 1)?);
            i += l + 1;
        } else {
            let (l, back, k) = match t & 3 {
                1 => ((t >> 2 & 7) + 4, (t >> 5) << 8 | le(i, 1)?, 1),
                2 => ((t >> 2) + 1, le(i, 2)?, 2),
                _ => ((t >> 2) + 1, le(i, 4)?, 4),
            };
            i += k;
            let from = o.len().checked_sub(back).filter(|_| back > 0)?;
            if o.len() + l > n { return None }
            for k in 0..l { let b = o[from + k]; o.push(b) }
        }
        if o.len() > n { return None }
    }
    (o.len() == n).then_some(o)
}

/// Snappy as in its reference program. The versions differ in the size of the parts: 32 or 64 KB.
pub fn snap(d: &[u8], part: usize) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len() + d.len() / 6 + 32);
    let mut n = d.len();
    while n > 127 { o.push(n as u8 | 128); n >>= 7 }
    o.push(n as u8);
    let mut t = vec![0u16; 1 << 14];
    d.chunks(part).for_each(|d| snap_part(d, &mut t, &mut o));
    o
}

fn snap_part(d: &[u8], t: &mut [u16], o: &mut Vec<u8>) {
    let mut size = 256;
    while size < t.len() && size < d.len() { size <<= 1 }
    let shift = 32 - size.trailing_zeros();
    t[..size].fill(0);
    let word = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
    let hash = |v: u32| (v.wrapping_mul(0x1e35a7bd) >> shift) as usize;
    fn plain(d: &[u8], o: &mut Vec<u8>) {
        let n = d.len() - 1;
        if n < 60 { o.push((n << 2) as u8) } else {
            let k = if n < 256 { 1 } else { 2 };
            o.push(((59 + k) << 2) as u8);
            for j in 0..k { o.push((n >> (8 * j)) as u8) }
        }
        o.extend_from_slice(d);
    }
    fn copy(back: usize, mut l: usize, o: &mut Vec<u8>) {
        let one = |l: usize, o: &mut Vec<u8>| if l < 12 && back < 2048 {
            o.extend_from_slice(&[(1 | (l - 4) << 2 | (back >> 8) << 5) as u8, back as u8])
        } else {
            o.extend_from_slice(&[(2 | (l - 1) << 2) as u8, back as u8, (back >> 8) as u8])
        };
        while l >= 68 { one(64, o); l -= 64 }
        if l > 64 { one(60, o); l -= 60 }
        one(l, o);
    }
    let mut next = 0;
    if d.len() >= 15 {
        let (last, mut at) = (d.len() - 15, 1);
        'all: loop {
            let (mut skip, mut ahead, mut found) = (32, at, 0usize);
            loop {
                at = ahead;
                ahead = at + (skip >> 5);
                skip += 1;
                if ahead > last { break 'all }
                let w = word(at);
                let h = hash(w);
                found = std::mem::replace(&mut t[h], at as u16) as usize;
                if w == word(found) { break }
            }
            plain(&d[next..at], o);
            loop {
                let start = at;
                at += 4;
                while at < d.len() && d[found + at - start] == d[at] { at += 1 }
                copy(start - found, at - start, o);
                next = at;
                if at >= last { break 'all }
                t[hash(word(at - 1))] = (at - 1) as u16;
                let w = word(at);
                found = std::mem::replace(&mut t[hash(w)], at as u16) as usize;
                if w != word(found) { break }
            }
            at += 1;
        }
    }
    if next < d.len() { plain(&d[next..], o) }
}

pub struct Model { m: Mix<5>, before: Vec<Block> }

impl Model {
    pub fn new() -> Self { Model { m: Mix::new(256), before: Vec::new() } }
    /// Codes a frame in place. `across` is the number of blocks in a row.
    pub fn code<C: Coder>(&mut self, c: &mut C, t: &Tables, f: &mut [Block], across: usize) {
        const NONE: Block = [0; 4];
        let before = std::mem::take(&mut self.before);
        let old = |i: usize| before.get(i).copied().unwrap_or(NONE);
        let known = before.len() == f.len();
        let m = &mut self.m;
        let red = |v: u16| (v >> 11) as i32;
        let green = |v: u16| (v >> 5 & 63) as i32;
        let blue = |v: u16| (v & 31) as i32;
        let short = |b: &Block| hash([b[0] as i32 | (b[1] as i32) << 16, b[2] as i32 | (b[3] as i32) << 16]) as i32;
        let show = watch::on();
        // The mean of the two colours of a block, for the window.
        let colours = |b: &Block| [(red(b[0]) + red(b[1])) as f32 * 4.11, (green(b[0]) + green(b[1])) as f32 * 2.02, (blue(b[0]) + blue(b[1])) as f32 * 4.11];
        let mut paid = if show { c.bits() } else { 0.0 };
        let mut show_block = |c: &C, i: usize, b: &Block, left: &Block, up: &Block, corner: &Block, p: &Block, still: i32| {
            let (now, l, u, z, o) = (colours(b), colours(left), colours(up), colours(corner), colours(p));
            // Where the blocks around did not change, the frame before; otherwise the way the blocks around go on.
            let guess: [f32; 3] = if still > 0 { o } else { std::array::from_fn(|k| (l[k] + u[k] - z[k]).clamp(0.0, 255.0)) };
            let bits = c.bits() - paid;
            paid = c.bits();
            let grey = |v: &[f32; 3]| v[0] * 0.3 + v[1] * 0.59 + v[2] * 0.11;
            let (x, y) = (i % across, i / across);
            watch::cell(x, y, now, guess, [grey(&now), grey(&guess)], bits);
            if x + 1 == across { watch::row(y, y + 1) }
            if watch::wants_cell(x, y) { watch::look(x * 4, y * 4, grey(&guess), grey(&now), bits, &[(0, -1), (1, 0), (1, -1), (0, 0)], &if still > 0 { [0.0, 0.0, 0.0, 1.0] } else { [1.0, 1.0, -1.0, 0.0] }, &[grey(&l), grey(&u), grey(&z), grey(&o)]) }
        };
        for i in 0..f.len() {
            let x = i % across;
            let left = if x > 0 { f[i - 1] } else { NONE };
            let up = if i >= across { f[i - across] } else { NONE };
            let corner = if x > 0 && i >= across { f[i - across - 1] } else { NONE };
            let right = if i >= across && x + 1 < across { f[i - across + 1] } else { up };
            let p = old(i);
            let still = known as i32 * ((x > 0 && old(i - 1) == left) as i32 * 2 + (i >= across && old(i - across) == up) as i32);
            let b = f[i];
            // The same block as before, above or to the left?
            let alike = (up == left) as i32 | ((up == p) as i32) << 1 | ((left == p) as i32) << 2;
            let mut done = false;
            for (k, q) in [p, up, left].into_iter().enumerate() {
                if k == 0 && !known || k == 2 && up == left { continue }
                let e = k as i32;
                let at = m.place([hash([1, e, still]), hash([2, e, short(&q)]), hash([3, e, still, alike]), hash([4, e, q[2] as i32, q[3] as i32]), hash([5, e, still, (corner == up) as i32, (right == up) as i32, (corner == left) as i32])]);
                if m.bit(c, t, k * 4 + still as usize, &at, 0, b == q) { f[i] = q; done = true; break }
            }
            if done { if show { show_block(c, i, &f[i], &left, &up, &corner, &p, still) } continue }
            let mut new = NONE;
            for e in 0..2 {
                let first = if e == 1 { new[0] } else { 0 };
                let (l, u, q, z, r) = (left[e], up[e], p[e], corner[e], right[e]);
                let mut value = 0u16;
                let mut miss = 0; // how far the last part of the colour was from its guess
                for ch in 0..3 {
                    let (get, bits): (&dyn Fn(u16) -> i32, u32) = match ch { 0 => (&green, 6), 1 => (&red, 5), _ => (&blue, 5) };
                    let v = get(b[e]);
                    let (l, u, q, z, r, o, lo) = (get(l), get(u), get(q), get(z), get(r), get(first), get(left[0]));
                    let mean = (l + u + 1) / 2;
                    let plane = (l + u - z).clamp(0, (1 << bits) - 1);
                    let key = (e * 3 + ch) as i32;
                    let guess = if e == 1 { (o + l - lo).clamp(0, (1 << bits) - 1) } else { plane };
                    let seen = value as i32 >> if ch == 1 { 5 } else { 11 };
                    let hashes = [hash([10, key, l, u]), hash([11, key, q, still]), hash([12, key, if e == 1 { o } else { r }, mean]), hash([13, key, guess, miss]), hash([14, key, seen, if e == 1 { o } else { plane / 2 }])];
                    let at = m.place(hashes);
                    let set = 16 + (e * 3 + ch) * 2;
                    let mut n = 1;
                    for k in (bits - 4..bits).rev() { n = n * 2 | m.bit(c, t, set, &at, n, v >> k & 1 == 1) as usize }
                    let top = n as i32 & 15;
                    let at = m.place(hashes.map(|h| h ^ (top as u32 + 1).wrapping_mul(0x2545F491)));
                    let mut low = 1;
                    for k in (0..bits - 4).rev() { low = low * 2 | m.bit(c, t, set + 1, &at, low, v >> k & 1 == 1) as usize }
                    let v = top << (bits - 4) | low as i32 & ((1 << (bits - 4)) - 1);
                    miss = (v - guess).clamp(-4, 4);
                    value |= (v as u16) << [5, 11, 0][ch];
                }
                new[e] = value;
            }
            // Which of the four colours, point by point.
            let far = (green(new[0]) - green(new[1])).abs().max((red(new[0]) - red(new[1])).abs() * 2);
            let far = 32 - far.leading_zeros() as i32;
            let kind = (new[0] > new[1]) as i32 + (new[0] == new[1]) as i32 * 2;
            let same = (p[0] == new[0] && p[1] == new[1]) as i32;
            let word = |b: &Block| b[2] as u32 | (b[3] as u32) << 16;
            let (wl, wu, wp, wb) = (word(&left), word(&up), word(&p), word(&b));
            let mut w = 0u32;
            for k in 0..16 {
                let (x, y) = (k & 3, k >> 2);
                let get = |w: u32, x: usize, y: usize| (w >> (2 * (y * 4 + x)) & 3) as i32;
                let l = if x > 0 { get(w, x - 1, y) } else { 4 + get(wl, 3, y) };
                let u = if y > 0 { get(w, x, y - 1) } else { 4 + get(wu, x, 3) };
                let ul = if x > 0 && y > 0 { get(w, x - 1, y - 1) } else { 4 };
                let ur = if x < 3 && y > 0 { get(w, x + 1, y - 1) } else { 4 };
                let l2 = if x > 1 { get(w, x - 2, y) } else { 4 };
                let q = get(wp, x, y);
                let pos = k as i32;
                let near = l | u << 3;
                let at = m.place([hash([20, near, ul | ur << 3, kind]), hash([21, q | same << 2, near]), hash([22, pos, near, far]), hash([23, pos, w as i32]), hash([24, near, l2 | ul << 3, far, kind])]);
                let set = 32 + k * 2 + same as usize;
                let v = get(wb, x, y);
                let a = m.bit(c, t, set, &at, 1, v >> 1 == 1) as u32;
                let b = m.bit(c, t, set, &at, 2 + a as usize, v & 1 == 1) as u32;
                w |= (a << 1 | b) << (2 * k);
            }
            new[2] = w as u16;
            new[3] = (w >> 16) as u16;
            f[i] = new;
            if show { show_block(c, i, &new, &left, &up, &corner, &p, still) }
        }
        self.before = f.to_vec();
    }
}
