//! Range coder with 64-bit precision. The same model code drives the encoder and the decoder.

pub trait Coder {
    /// Codes one bit; p1 is the probability of a 1, out of 65536.
    fn bit(&mut self, bit: bool, p1: u32) -> bool;
    /// Codes a value below `n`, all equally likely.
    fn uniform(&mut self, value: u32, n: u32) -> u32;
    const DECODES: bool;
    /// For decoding: a number below `total` that lies in the interval of the coded symbol.
    fn target(&mut self, total: u32) -> u32;
    /// Codes the symbol with this interval of `total`.
    fn interval(&mut self, low: u32, size: u32, total: u32);
    /// Bits used so far, with their fractions. Only for showing what happens.
    fn bits(&self) -> f64;
}

pub struct Encoder {
    low: u128,
    range: u64,
    cache: u32,
    pending: u64,
    first: bool,
    pub out: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Self {
        Encoder { low: 0, range: u64::MAX, cache: 0, pending: 0, first: true, out: Vec::new() }
    }
    fn shift(&mut self) {
        let carry = (self.low >> 64) as u32;
        let top = (self.low >> 32) as u32;
        if carry != 0 || top != u32::MAX {
            if !self.first {
                self.out.extend_from_slice(&self.cache.wrapping_add(carry).to_be_bytes());
            }
            self.first = false;
            for _ in 0..self.pending {
                self.out.extend_from_slice(&u32::MAX.wrapping_add(carry).to_be_bytes());
            }
            self.pending = 0;
            self.cache = top;
        } else {
            self.pending += 1;
        }
        self.low = (self.low & 0xFFFF_FFFF) << 32;
    }
    #[inline(always)]
    fn normalize(&mut self) {
        if self.range < 1 << 32 {
            self.range <<= 32;
            self.shift();
        }
    }
    pub fn finish(mut self) -> Vec<u8> {
        for _ in 0..3 {
            self.shift();
        }
        self.out
    }
}

impl Coder for Encoder {
    #[inline(always)]
    fn bit(&mut self, bit: bool, p1: u32) -> bool {
        let bound = (self.range >> 16) * p1 as u64;
        if bit {
            self.range = bound;
        } else {
            self.low += bound as u128;
            self.range -= bound;
        }
        self.normalize();
        bit
    }
    #[inline(always)]
    fn uniform(&mut self, value: u32, n: u32) -> u32 {
        let r = self.range / n as u64;
        self.low += (r * value as u64) as u128;
        self.range = r;
        self.normalize();
        value
    }
    const DECODES: bool = false;
    #[inline(always)]
    fn target(&mut self, _: u32) -> u32 { 0 }
    #[inline(always)]
    fn interval(&mut self, low: u32, size: u32, total: u32) {
        let r = self.range / total as u64;
        self.low += (r * low as u64) as u128;
        self.range = r * size as u64;
        self.normalize();
    }
    fn bits(&self) -> f64 {
        (self.out.len() as u64 * 8 + self.pending * 32) as f64 - (self.range as f64).log2()
    }
}

pub struct Decoder<'a> {
    data: &'a [u8],
    pos: usize,
    code: u64,
    range: u64,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let mut d = Decoder { data, pos: 0, code: 0, range: u64::MAX };
        d.code = (d.word() as u64) << 32;
        d.code |= d.word() as u64;
        d
    }
    #[inline(always)]
    fn word(&mut self) -> u32 {
        let w = match self.data.get(self.pos..self.pos + 4) {
            Some(b) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            None => 0,
        };
        self.pos += 4;
        w
    }
    #[inline(always)]
    fn normalize(&mut self) {
        if self.range < 1 << 32 {
            self.range <<= 32;
            self.code = self.code << 32 | self.word() as u64;
        }
    }
}

impl Coder for Decoder<'_> {
    #[inline(always)]
    fn bit(&mut self, _: bool, p1: u32) -> bool {
        let bound = (self.range >> 16) * p1 as u64;
        let bit = self.code < bound;
        if bit {
            self.range = bound;
        } else {
            self.code -= bound;
            self.range -= bound;
        }
        self.normalize();
        bit
    }
    #[inline(always)]
    fn uniform(&mut self, _: u32, n: u32) -> u32 {
        let r = self.range / n as u64;
        let v = (self.code / r).min(n as u64 - 1); // the limit only matters for damaged files
        self.code = self.code.wrapping_sub(v * r);
        self.range = r;
        self.normalize();
        v as u32
    }
    const DECODES: bool = true;
    #[inline(always)]
    fn target(&mut self, total: u32) -> u32 {
        self.range /= total as u64; // now the size of one unit
        (self.code / self.range).min(total as u64 - 1) as u32
    }
    #[inline(always)]
    fn interval(&mut self, low: u32, size: u32, _: u32) {
        self.code = self.code.wrapping_sub(low as u64 * self.range);
        self.range *= size as u64;
        self.normalize();
    }
    fn bits(&self) -> f64 {
        self.pos as f64 * 8.0 - (self.range as f64).log2()
    }
}

/// Logistic helpers. Only plain arithmetic is used, so every computer gets the same tables.
pub struct Tables {
    pub stretch: Vec<f32>, // probability / 16 -> ln(p / (1 - p))
    pub squash: Vec<f32>,  // (x + 12) * 128 -> probability
}

fn exp(x: f64) -> f64 {
    let y = x / 1024.0;
    let mut r = 1.0 + y * (1.0 + y / 2.0 * (1.0 + y / 3.0 * (1.0 + y / 4.0)));
    for _ in 0..10 {
        r *= r;
    }
    r
}

impl Tables {
    pub fn new() -> Self {
        let squash: Vec<f32> = (0..=3072).map(|i| (1.0 / (1.0 + exp(-(i as f64 / 128.0 - 12.0)))) as f32).collect();
        let stretch = (0..4096)
            .map(|i| {
                let p = (i as f64 + 0.5) / 4096.0;
                let (mut a, mut b) = (-12.0f64, 12.0f64);
                for _ in 0..50 {
                    let m = (a + b) / 2.0;
                    if 1.0 / (1.0 + exp(-m)) < p { a = m } else { b = m }
                }
                a as f32
            })
            .collect();
        Tables { stretch, squash }
    }
    #[inline(always)]
    pub fn squash(&self, x: f32) -> f32 {
        let t = (x.max(-11.99).min(11.99) + 12.0) * 128.0;
        let i = t as usize;
        let f = t - i as f32;
        self.squash[i] + (self.squash[i + 1] - self.squash[i]) * f
    }
}

/// An adaptive bit probability that learns fast at first and slowly later.
#[derive(Clone, Copy)]
pub struct Prob {
    pub p: u16,
    pub n: u16,
}

/// 2 / (2 n + 3) in 32 bits, rounded up: exact for all 16-bit numbers (see the test).
static STEPS: [u32; 1024] = {
    let mut t = [0u32; 1024];
    let mut n = 0;
    while n < 1024 {
        let d = 2 * n as u64 + 3;
        t[n] = (((2u64 << 32) + d - 1) / d) as u32;
        n += 1;
    }
    t
};

#[test]
fn steps_are_exact() {
    for n in 0..=1000u64 {
        for x in 0..65536u64 {
            assert_eq!(x * STEPS[n as usize] as u64 >> 32, x * 2 / (2 * n + 3));
        }
    }
}

pub const NEW: Prob = Prob { p: 32768, n: 0 };

impl Prob {
    #[inline(always)]
    pub fn update(&mut self, bit: bool, limit: u16) {
        // p += (target - p) * 2 / (2 n + 3), rounded towards zero, without a division.
        let k = STEPS[self.n as usize & 1023] as u64;
        if bit {
            self.p += ((65535 - self.p as u64) * k >> 32) as u16;
        } else {
            self.p -= (self.p as u64 * k >> 32) as u16;
        }
        if self.n < limit {
            self.n += 1;
        }
    }
}

/// Mixes K predictions in the logistic domain and codes one bit with the result.
#[inline(always)]
pub fn mixed<C: Coder, const K: usize>(c: &mut C, t: &Tables, bit: bool, slots: [&mut Prob; K], w: &mut [f32; K],
                                       rate: f32, limit: u16) -> bool {
    let mut x = [0f32; K];
    let mut dot = 0f32;
    for k in 0..K {
        x[k] = t.stretch[(slots[k].p >> 4) as usize];
        dot += x[k] * w[k];
    }
    let p = t.squash(dot);
    let bit = c.bit(bit, ((p * 65536.0) as u32).clamp(24, 65536 - 24));
    let e = (bit as u32 as f32 - p) * rate;
    for k in 0..K {
        w[k] += e * x[k];
        slots[k].update(bit, limit);
    }
    bit
}
