//! SHA-256, used to prove that a restored file is the original.
// The constants are the fractional parts of cube and square roots of the first primes.
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
    0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
    0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut s = Sha256::new();
    s.update(data);
    s.finish()
}

/// For data that comes in parts.
pub struct Sha256 { h: [u32; 8], rest: Vec<u8>, size: u64 }

impl Default for Sha256 { fn default() -> Self { Self::new() } }

impl Sha256 {
    pub fn new() -> Self {
        Sha256 { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], rest: Vec::new(), size: 0 }
    }
    pub fn update(&mut self, mut data: &[u8]) {
        self.size += data.len() as u64;
        if !self.rest.is_empty() {
            let n = (64 - self.rest.len()).min(data.len());
            self.rest.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.rest.len() < 64 { return }
            whole_blocks(&mut self.h, &self.rest);
            self.rest.clear();
        }
        let whole = data.len() / 64 * 64;
        whole_blocks(&mut self.h, &data[..whole]);
        self.rest.extend_from_slice(&data[whole..]);
    }
    pub fn finish(mut self) -> [u8; 32] {
        self.rest.push(0x80);
        while self.rest.len() % 64 != 56 { self.rest.push(0) }
        self.rest.extend_from_slice(&(self.size * 8).to_be_bytes());
        whole_blocks(&mut self.h, &self.rest);
        result(&self.h)
    }
}

fn whole_blocks(h: &mut [u32; 8], data: &[u8]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("sha") && is_x86_feature_detected!("sse4.1") && is_x86_feature_detected!("ssse3") && std::env::var_os("FOTARKA_NO_AVX2").is_none() {
        // SAFETY: the processor has these instructions.
        return unsafe { blocks(h, data) };
    }
    for block in data.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let a = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ w[i - 15] >> 3;
            let b = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ w[i - 2] >> 10;
            w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b);
        }
        let mut v = *h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let t1 = v[7].wrapping_add(s1).wrapping_add(v[4] & v[5] ^ !v[4] & v[6]).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let t2 = s0.wrapping_add(v[0] & v[1] ^ v[0] & v[2] ^ v[1] & v[2]);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
}

fn result(h: &[u32; 8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sha,sse4.1,ssse3")]
unsafe fn blocks(h: &mut [u32; 8], data: &[u8]) {
    use std::arch::x86_64::*;
    // The instructions want the state as (a b e f) and (c d g h).
    let mut abef = _mm_set_epi32(h[0] as i32, h[1] as i32, h[4] as i32, h[5] as i32);
    let mut cdgh = _mm_set_epi32(h[2] as i32, h[3] as i32, h[6] as i32, h[7] as i32);
    let turn = _mm_set_epi8(12, 13, 14, 15, 8, 9, 10, 11, 4, 5, 6, 7, 0, 1, 2, 3);
    for block in data.chunks_exact(64) {
        let (a, c) = (abef, cdgh);
        let mut w = [_mm_setzero_si128(); 4];
        for k in 0..4 {
            w[k] = _mm_shuffle_epi8(_mm_loadu_si128(block.as_ptr().add(16 * k).cast()), turn);
        }
        for k in 0..16 {
            if k >= 4 {
                let t = _mm_add_epi32(_mm_sha256msg1_epu32(w[0], w[1]), _mm_alignr_epi8(w[3], w[2], 4));
                w = [w[1], w[2], w[3], _mm_sha256msg2_epu32(t, w[3])];
            }
            let m = _mm_add_epi32(w[k.min(3)], _mm_loadu_si128(K.as_ptr().add(4 * k).cast()));
            cdgh = _mm_sha256rnds2_epu32(cdgh, abef, m);
            abef = _mm_sha256rnds2_epu32(abef, cdgh, _mm_shuffle_epi32(m, 0x0E));
        }
        abef = _mm_add_epi32(abef, a);
        cdgh = _mm_add_epi32(cdgh, c);
    }
    let (mut p, mut q) = ([0u32; 4], [0u32; 4]);
    _mm_storeu_si128(p.as_mut_ptr().cast(), abef);
    _mm_storeu_si128(q.as_mut_ptr().cast(), cdgh);
    *h = [p[3], p[2], q[3], q[2], p[1], p[0], q[1], q[0]];
}

#[test]
fn known_results() {
    let hex = |d: &[u8]| sha256(d).iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(hex(&vec![b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    let data: Vec<u8> = (0..5000u32).map(|k| (k * 7 >> 3) as u8).collect();
    for step in [1, 63, 64, 65, 1000] {
        let mut s = Sha256::new();
        data.chunks(step).for_each(|c| s.update(c));
        assert_eq!(s.finish(), sha256(&data));
    }
}
