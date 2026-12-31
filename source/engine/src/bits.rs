//! Video that a camera has already packed, such as RED's R3D: every bit is predicted from the 12, 16 and 20 bits before it.
use crate::{watch, coder::*};

const SEEN: [u32; 3] = [12, 16, 20];

struct Model { slots: [Vec<Prob>; 3], weights: Vec<[f32; 3]>, h: usize }

impl Model {
    fn new() -> Self { Model { slots: SEEN.map(|k| vec![NEW; 1 << k]), weights: vec![[0.38; 3]; 256], h: 0 } }
    #[inline(always)]
    fn byte<C: Coder>(&mut self, c: &mut C, t: &Tables, b: u8, at: Option<usize>) -> u8 {
        let mut out = 0;
        let mut seen = watch::Bits::new(if at.is_some() { c.bits() } else { 0.0 });
        for i in (0..8).rev() {
            let h = self.h;
            #[cfg(target_arch = "x86_64")]
            for (s, k) in self.slots.iter().zip(SEEN) {
                // What is needed four bits later is known now: it is one of 16 neighbours.
                // SAFETY: a hint for the processor, and the place is inside the table.
                unsafe { std::arch::x86_64::_mm_prefetch::<3>(s.as_ptr().add(h << 4 & ((1 << k) - 1)).cast()) }
            }
            let [x, y, z] = &mut self.slots;
            let slots = [&mut x[h & 0xFFF], &mut y[h & 0xFFFF], &mut z[h & 0xFFFFF]];
            let bit = mixed(c, t, b >> i & 1 == 1, slots, &mut self.weights[h & 255], 0.004, 1000) as usize;
            self.h = h << 1 | bit;
            out = out << 1 | bit as u8;
            if at.is_some() { seen.bit(c.bits(), out as usize, i) }
        }
        if let Some(i) = at { let (guess, bits) = seen.end(out); watch::byte(i, guess, bits, 0, 0) }
        out
    }
}

/// None if it doesn't get smaller.
pub fn pack(t: &Tables, d: &[u8]) -> Option<Vec<u8>> {
    let (mut c, mut m, show) = (Encoder::new(), Model::new(), watch::reads());
    for (k, &b) in d.iter().enumerate() {
        m.byte(&mut c, t, b, show.then_some(k));
        if k & 0xFFFF == 0 && crate::pool::stopped() { return None }
        if c.out.len() >= d.len() { return None }
    }
    let z = c.finish();
    (z.len() + z.len() / 64 < d.len()).then_some(z)
}

pub fn unpack(t: &Tables, z: &[u8], size: usize) -> Vec<u8> {
    let (mut c, mut m, show) = (Decoder::new(z), Model::new(), watch::reads());
    let mut at = 0;
    let mut out = vec![0; size];
    for p in out.chunks_mut(1 << 16) {
        if crate::pool::stopped() { break } // the caller sees this too
        p.iter_mut().for_each(|b| { *b = m.byte(&mut c, t, 0, show.then_some(at)); at += 1 });
    }
    out
}
