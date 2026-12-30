//! General compressor for the parts of the file that are not pixels (camera data and preview pictures).
use crate::coder::*;
use std::sync::Mutex;

const BIG: usize = 1 << 20;
type Table = Box<[Prob; BIG]>;
/// Tables that are as new. Making them takes longer than the work itself when there are only a few bytes.
static SPARE: Mutex<Vec<[Table; 2]>> = Mutex::new(Vec::new());
const SPARES: usize = 32; // 8 MB each

fn tables() -> [Table; 2] {
    let old = SPARE.lock().unwrap_or_else(|e| e.into_inner()).pop();
    old.unwrap_or_else(|| std::array::from_fn(|_| vec![NEW; BIG].into_boxed_slice().try_into().ok().unwrap()))
}

#[inline(always)]
fn hashes(last: u32) -> (usize, usize) {
    (((last & 0xFFFF).wrapping_mul(0x9E3779B1) >> 12) as usize, ((last & 0xFFFFFF).wrapping_mul(0x85EBCA6B) >> 12) as usize)
}
#[inline(always)]
fn place(h: usize, node: usize) -> usize { (h ^ node * 0x9E5) & (BIG - 1) }

/// Makes the tables new again after this data.
fn give_back(mut t: [Table; 2], data: &[u8]) {
    if data.len() > 60_000 { t.iter_mut().for_each(|t| t.fill(NEW)) } else {
        let (mut last, mut h) = (0u32, (0, 0));
        for &b in data {
            for k in 0..8 {
                let node = (256 | b as usize) >> (8 - k);
                t[0][place(h.0, node)] = NEW;
                t[1][place(h.1, node)] = NEW;
            }
            last = last << 8 | b as u32;
            h = hashes(last);
        }
    }
    let mut s = SPARE.lock().unwrap_or_else(|e| e.into_inner());
    if s.len() < SPARES { s.push(t) }
}

/// How many bytes ahead the large tables are fetched, if the data is known.
const AHEAD: usize = 3;

pub fn code<C: Coder>(c: &mut C, t: &Tables, data: &mut [u8]) { run(c, t, data, None) }
/// The same, a little quicker, for bytes that are probably like these: to pack them, or to check what was packed.
pub fn code_like<C: Coder>(c: &mut C, t: &Tables, data: &mut [u8], like: &[u8]) { run(c, t, data, Some(like)) }

/// Packs the bytes and restores them again. None if they aren't the same.
pub fn sure(t: &Tables, data: &[u8]) -> Option<Vec<u8>> {
    let mut e = Encoder::new();
    code_like(&mut e, t, &mut data.to_vec(), data);
    let z = e.finish();
    let mut again = vec![0u8; data.len()];
    code_like(&mut Decoder::new(&z), t, &mut again, data);
    (again == data).then_some(z)
}

#[inline(always)]
fn run<C: Coder>(c: &mut C, t: &Tables, data: &mut [u8], like: Option<&[u8]>) {
    let mut o0 = vec![NEW; 256];
    let mut o1 = vec![NEW; 65536];
    let [mut o2, mut o3] = tables();
    let mut w = vec![[0.3f32; 4]; 256];
    let (mut h2, mut h3) = (0usize, 0usize);
    let mut last = 0u32;
    for (i, b) in data.iter_mut().enumerate() {
        // All 16 places in the large tables that a byte needs, some time before it comes.
        if let Some(&[x, y, z, next]) = like.and_then(|l| l.get((i + AHEAD).wrapping_sub(3)..i + AHEAD + 1)) {
            let h = hashes(u32::from_be_bytes([0, x, y, z]));
            for k in 0..8 { let node = (256 | next as usize) >> (8 - k); near(&o2[place(h.0, node)]); near(&o3[place(h.1, node)]) }
        }
        let mut node = 1usize;
        for k in (0..8).rev() {
            let bit = *b >> k & 1 == 1;
            // The next bit needs one of two places in each of the large tables: have them ready.
            if like.is_none() { for next in [node * 2, node * 2 + 1] { near(&o2[place(h2, next)]); near(&o3[place(h3, next)]) } }
            let bit = mixed(c, t, bit, [&mut o0[node], &mut o1[(last as usize & 255) << 8 | node], &mut o2[place(h2, node)], &mut o3[place(h3, node)]],
                            &mut w[node], 0.02, 250);
            node = node * 2 | bit as usize;
        }
        *b = node as u8;
        last = last << 8 | *b as u32;
        (h2, h3) = hashes(last);
    }
    give_back([o2, o3], data);
}

#[inline(always)]
fn near(p: &Prob) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: this only asks for a place that exists.
    unsafe { std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>((p as *const Prob).cast()) }
}

#[test]
fn tables_are_new_again() {
    let t = Tables::new();
    let mut r = 1u32;
    for n in [0usize, 1, 700, 59_000, 61_000, 700, 20_000] {
        let mut d: Vec<u8> = (0..n).map(|i| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); if r >> 30 == 0 { (r >> 20) as u8 } else { (i / 7) as u8 } }).collect();
        let before = d.clone();
        let mut e = Encoder::new();
        code(&mut e, &t, &mut d);
        let z = e.finish();
        let mut again = vec![0; n];
        code(&mut Decoder::new(&z), &t, &mut again);
        assert!(d == before && again == before);
        // What it is told about the data must make no difference.
        for like in [&before[..], &z[..], &before[..n / 2]] {
            let mut e = Encoder::new();
            code_like(&mut e, &t, &mut d, like);
            assert!(e.finish() == z);
            again.fill(0);
            code_like(&mut Decoder::new(&z), &t, &mut again, like);
            assert!(again == before);
        }
        assert!(SPARE.lock().unwrap().iter().flatten().all(|t| t.iter().all(|p| (p.p, p.n) == (NEW.p, NEW.n))));
    }
}
