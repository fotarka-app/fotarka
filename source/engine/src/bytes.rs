//! General compressor for the parts of the file that are not pixels (camera data and preview pictures).
use crate::coder::*;

pub fn code<C: Coder>(c: &mut C, t: &Tables, data: &mut [u8]) {
    let mut o0 = vec![NEW; 256];
    let mut o1 = vec![NEW; 65536];
    let mut o2 = vec![NEW; 1 << 20];
    let mut o3 = vec![NEW; 1 << 20];
    let mut w = vec![[0.3f32; 4]; 256];
    let (mut h2, mut h3) = (0usize, 0usize);
    let mut last = 0u32;
    for b in data.iter_mut() {
        let mut node = 1usize;
        for k in (0..8).rev() {
            let bit = *b >> k & 1 == 1;
            let i2 = (h2 ^ node * 0x9E5) & 0xFFFFF;
            let i3 = (h3 ^ node * 0x9E5) & 0xFFFFF;
            let bit = mixed(c, t, bit, [&mut o0[node], &mut o1[(last as usize & 255) << 8 | node], &mut o2[i2], &mut o3[i3]],
                            &mut w[node], 0.02, 250);
            node = node * 2 | bit as usize;
        }
        *b = node as u8;
        last = last << 8 | *b as u32;
        h2 = ((last & 0xFFFF).wrapping_mul(0x9E3779B1) >> 12) as usize;
        h3 = ((last & 0xFFFFFF).wrapping_mul(0x85EBCA6B) >> 12) as usize;
    }
}
