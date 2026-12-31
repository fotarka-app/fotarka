//! Any kind of bytes: tables, text, and pictures in files that have no method of their own. Sixteen contexts for every bit: the bytes
//! before, what followed the last time the same bytes came, and the bytes beside and above, when the data has rows.
use crate::{watch, coder::*, jmodel::{hash, Net, Sets}};

/// How far the byte above is (0: there are no rows), and how many bytes a pixel has.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Form { pub row: usize, pub step: usize }

/// How different are bytes at this distance? In a few places of the data.
fn apart(d: &[u8], lag: usize, len: usize) -> u64 {
    let n = 12;
    let mut sum = 0u64;
    for k in 0..n {
        let at = lag + (d.len() - lag - len) / n * k;
        sum += d[at..at + len].iter().zip(&d[at - lag..at - lag + len]).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() as u64;
    }
    sum
}

pub fn form(d: &[u8]) -> Form {
    let most = (d.len() / 4).min(1 << 17);
    if most < 64 { return Form { row: 0, step: 1 } }
    let len = 512.min(d.len() / 4);
    let mut step = (1, u64::MAX);
    // The nearer one, unless another is clearly better.
    for s in [1, 2, 3, 4, 6, 8, 12, 16] { let v = apart(d, s, len); if v < step.1 - step.1 / 12 { step = (s, v) } }
    let mut row = (0, u64::MAX);
    for r in 48..most { let v = apart(d, r, len); if v < row.1 - row.1 / 40 { row = (r, v) } }
    if row.1 == u64::MAX || row.1 > step.1 + step.1 / 2 || step.1 == 0 { row.0 = 0 }
    Form { row: row.0, step: step.0 }
}

/// With what is needed to restore it in front. The caller proves it.
pub fn pack(t: &Tables, d: &[u8]) -> Option<Vec<u8>> {
    let f = form(d);
    let mut z = (f.row as u32 | (f.step as u32) << 24).to_le_bytes().to_vec();
    let mut e = Encoder::new();
    code(&mut e, t, &mut d.to_vec(), f);
    z.extend(e.finish());
    (z.len() < d.len()).then_some(z)
}

pub fn unpack(t: &Tables, z: &[u8], size: usize) -> Option<Vec<u8>> {
    let n = u32::from_le_bytes(z.get(..4)?.try_into().ok()?) as usize;
    let f = Form { row: n & 0xFFFFFF, step: n >> 24 };
    if f.step == 0 || f.step > 16 || f.row > 1 << 17 || f.row > 0 && f.row < 32 { return None }
    let mut d = vec![0; size];
    code(&mut Decoder::new(&z[4..]), t, &mut d, f);
    Some(d)
}

/// How large the tables are: so that a small part doesn't need the memory of a large one.
fn room(n: usize) -> u32 { (usize::BITS - (n / 24).leading_zeros()).clamp(10, 15) }

pub fn code<C: Coder>(c: &mut C, t: &Tables, d: &mut [u8], f: Form) {
    #[cfg(target_arch = "x86_64")]
    if crate::mix::quick() {
        #[target_feature(enable = "avx2,bmi1,bmi2,lzcnt")]
        unsafe fn fast<C: Coder>(c: &mut C, t: &Tables, d: &mut [u8], f: Form) { model(c, t, d, f) }
        // SAFETY: the processor was just checked. The steps are the same either way.
        return unsafe { fast(c, t, d, f) };
    }
    model(c, t, d, f)
}

const LONG: usize = 7;
const SHORT: usize = 4;

#[inline(always)]
fn model<C: Coder>(c: &mut C, t: &Tables, d: &mut [u8], f: Form) {
    let mut net = Net::new(t, room(d.len()), 64, 512, 68, 34, 0.012);
    let step = f.step.max(1);
    let bits = (usize::BITS - d.len().leading_zeros()).clamp(12, 20);
    let mut seen = [vec![0u32; 1 << bits], vec![0u32; 1 << bits]];
    let mut found = [0usize; 2];
    let mut long = [0usize; 2];
    let mut word = 0i32;
    let show = watch::reads();
    if show { watch::shape(f.row, step) }
    for i in 0..d.len() {
        let get = |k: usize| if k <= i && k > 0 { d[i - k] as i32 } else { 0 };
        let (c1, c2, c3, c4) = (get(1), get(2), get(3), get(4));
        let last = c1 | c2 << 8 | c3 << 16 | c4 << 24;
        // Where did this come before?
        for (k, need) in [LONG, SHORT].into_iter().enumerate() {
            if long[k] > 0 && d[found[k]] as i32 == c1 { found[k] += 1; long[k] += 1 } else { long[k] = 0 }
            if i < need { continue }
            let h = hash([last, if need > 4 { get(5) | get(6) << 8 | get(7) << 16 } else { 0 }]) >> (32 - bits);
            if long[k] == 0 {
                let at = seen[k][h as usize] as usize;
                if at > 0 { let mut n = 0; while n < 64 && n < at && d[at - 1 - n] == d[i - 1 - n] { n += 1 } if n >= need { found[k] = at; long[k] = n } }
            }
            seen[k][h as usize] = i as u32;
        }
        let hope = |k: usize| if long[k] > 0 { d[found[k]] as i32 | (long[k].min(15) as i32 + (long[k] >= 32) as i32 + (long[k] >= 400) as i32) << 8 } else { -1 };
        let (m0, m1) = (hope(0), hope(1));
        let letter = c1 >= 128 || (c1 as u8).is_ascii_alphanumeric();
        word = if letter { hash([word, c1 | 32]) as i32 } else { 0 };
        let (w, ww, up, side, right, high) = if f.row > 0 { (get(step), get(2 * step), get(f.row), get(f.row + step), if f.row > step { get(f.row - step) } else { 0 }, get(2 * f.row)) } else { (get(step), get(2 * step), 0, 0, 0, 0) };
        let phase = (i % step) as i32;
        let slope = (w + up - side).clamp(0, 255);
        let mut h = if f.row > 0 { [hash([1, phase]), hash([2, c1]), hash([3, last & 0xFFFF]), hash([4, last & 0xFFFFFF]), hash([5, last]), hash([6, last, get(5) | get(6) << 8]),
            hash([7, m0]), hash([8, m1, c1]), hash([9, slope, phase]), hash([10, up, w]), hash([11, (w + up) / 2, (slope - w) >> 3]), hash([12, up, high]),
            hash([13, (up + right) / 2, w >> 2]), hash([14, (w * 2 - ww).clamp(0, 255), (up - side) >> 3]), hash([15, slope, c1]), hash([16, (i % f.row) as i32])] }
        else { [hash([1, phase]), hash([2, c1]), hash([3, last & 0xFFFF]), hash([4, last & 0xFFFFFF]), hash([5, last]), hash([6, last, get(5) | get(6) << 8]),
            hash([7, m0]), hash([8, m1, c1]), hash([9, last, get(5)]), hash([10, word, c1]), hash([11, w, phase]), hash([12, w, ww, phase]),
            hash([13, last >> 8 & 0xFFFF]), hash([14, last >> 16 & 0xFFFF, (i & 3) as i32]), hash([15, (w * 2 - ww).clamp(0, 255), phase]), hash([16, c1 >> 4 | c2 & 0xF0 | (c3 & 0xF0) << 4 | (c4 & 0xF0) << 8])] };
        let near = (long[0].min(63).ilog2_or() * 4 + long[1].min(15).ilog2_or().min(3)) as usize;
        let expect = if m0 >= 0 { m0 & 255 } else if m1 >= 0 { m1 & 255 } else { -1 };
        let mut v = 0usize;
        let mut seen = watch::Bits::new(if show { c.bits() } else { 0.0 });
        for half in 0..2usize {
            if half == 1 { for x in &mut h { *x = (*x ^ (v as u32 + 1)).wrapping_mul(0x2545F491) ^ *x >> 13 } }
            let p = net.place(h);
            let mut node = 1usize;
            let sure = expect >= 0 && (half == 0 || expect >> 4 == v as i32);
            let s = Sets { a: (if sure { near } else { 0 }) * 2 + half, b: c1 as usize * 2 + half, d: (if half == 0 { 16 } else { v }) * 4 + (phase & 3) as usize, s: (if half == 0 { 16 } else { v }) * 2 + sure as usize };
            for k in (0..4).rev() {
                let bit = d[i] >> (4 * (1 - half) + k) & 1 == 1;
                node = node * 2 | net.bit(c, t, &p, s, node, bit) as usize;
                if show { seen.bit(c.bits(), v << (4 - k) | node & ((1 << (4 - k)) - 1), (4 * (1 - half) + k) as u32) }
            }
            v = v << 4 | node & 15;
        }
        d[i] = v as u8;
        if show { let (guess, bits) = seen.end(v as u8); let m = (long[0] == 0) as usize; watch::byte(i, guess, bits, found[m], long[m]) }
    }
}

trait Log { fn ilog2_or(self) -> usize; }
impl Log for usize { #[inline(always)] fn ilog2_or(self) -> usize { if self == 0 { 0 } else { self.ilog2() as usize + 1 } } }

#[cfg(test)]
mod tests {
    use super::*;
    /// ANY=file;file… shows how small they get. Without it, a few made pieces are checked.
    #[test]
    fn exact() {
        let t = Tables::new();
        let mut all: Vec<(String, Vec<u8>)> = vec![("none".into(), vec![]), ("one".into(), vec![7]), ("same".into(), vec![9; 5000]), ("rows".into(), (0..90_000usize).map(|i| ((i % 300) / 3 + i / 300 * 2 + (i * 7919 >> 5 & 3)) as u8).collect()),
            ("text".into(), b"The same words come again and again, and then other words. ".repeat(40))];
        if let Ok(f) = std::env::var("ANY") { all.extend(f.split(';').filter(|f| !f.is_empty()).map(|f| (f.to_string(), { let mut d = std::fs::read(f).unwrap(); d.truncate(2 << 20); d }))) }
        let (mut a, mut b) = (0, 0);
        std::thread::scope(|s| { let mut j = Vec::new(); for (name, d) in &all { let t = &t; j.push(s.spawn(move || {
            let f = form(d);
            let mut e = Encoder::new();
            let start = std::time::Instant::now();
            code(&mut e, t, &mut d.clone(), f);
            let time = start.elapsed().as_secs_f32();
            let z = e.finish();
            let mut o = vec![0; d.len()];
            code(&mut Decoder::new(&z), t, &mut o, f);
            assert!(o == *d, "{name}");
            println!("{:9} {:9} lzms {:9} {f:?} {:.2} MB/s {name}", d.len(), z.len(), crate::blocks::squeeze(d).map_or(d.len(), |z| z.len()), d.len() as f32 / 1e6 / time);
            (d.len(), z.len())
        })) } for x in j { let x = x.join().unwrap(); a += x.0; b += x.1 } });
        println!("all {a} {b}");
    }
}
