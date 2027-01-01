//! LZMS, as Windows makes and reads it (cabinet.dll), for the systems that don't have it. Windows' own one stays in use on Windows, and the
//! tests there prove that each can read what the other makes.
//! One stream from the front: every yes or no, with a range coder whose chances follow the last 64 answers. One stream from the back: letters,
//! lengths and distances, with Huffman codes that are made again every few hundred symbols. And addresses in programs are made absolute first.

/// Bases of the slots for distances and lengths, and how many more bits each has.
struct Slots { base: Vec<u32>, more: Vec<u8> }
impl Slots {
    fn new(runs: &[u8], end: u32) -> Slots {
        let (mut base, mut at) = (Vec::new(), 0u32);
        for (k, n) in runs.iter().enumerate() { for _ in 0..*n { at += 1 << k; base.push(at) } }
        base.push(end);
        let more = base.windows(2).map(|w| (w[1] - w[0]).ilog2() as u8).collect();
        Slots { base, more }
    }
    fn of(&self, v: u32) -> usize { self.base.partition_point(|b| *b <= v) - 1 }
}
struct Shape { far: Slots, long: Slots }
fn shape() -> &'static Shape {
    static S: std::sync::OnceLock<Shape> = std::sync::OnceLock::new();
    S.get_or_init(|| Shape {
        far: Slots::new(&[9, 0, 9, 7, 10, 15, 15, 20, 20, 30, 33, 40, 42, 45, 60, 73, 80, 85, 95, 105, 6], 0x7FFF_FFFF),
        long: Slots::new(&[27, 4, 6, 4, 5, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 1], 0x4001_08AB),
    })
}

/// How long the code of every symbol is, at most 15 bits.
fn lengths(often: &[u32], out: &mut [u8]) {
    const MOST: usize = 15;
    let n = often.len();
    if n < 2 { out.fill(1); return }
    let mut leaf: Vec<u32> = often.iter().enumerate().map(|(s, f)| f << 10 | s as u32).collect();
    leaf.sort_unstable();
    let (mut weight, mut up) = (Vec::with_capacity(n - 1), vec![0usize; n - 1]);
    let (mut i, mut b) = (0, 0);
    for e in 0..n - 1 {
        let mut sum = 0;
        for _ in 0..2 {
            if i < n && (b == e || leaf[i] >> 10 <= weight[b]) { sum += leaf[i] >> 10; i += 1 } else { sum += weight[b]; up[b] = e; b += 1 }
        }
        weight.push(sum);
    }
    let mut count = [0usize; MOST + 2];
    count[1] = 2;
    let mut deep = vec![0usize; n - 1];
    for k in (0..n - 2).rev() {
        deep[k] = deep[up[k]] + 1;
        let mut len = deep[k];
        if len >= MOST { len = MOST - 1; while count[len] == 0 { len -= 1 } }
        count[len] -= 1;
        count[len + 1] += 2;
    }
    let mut all = leaf.iter();
    for len in (1..=MOST).rev() { for s in all.by_ref().take(count[len]) { out[(s & 1023) as usize] = len as u8 } }
}

const QUICK: u32 = 10;
struct Code { often: Vec<u32>, len: Vec<u8>, word: Vec<u16>, every: u32, left: u32, quick: Vec<u16>, order: Vec<u16>, first: [u32; 17], start: [u32; 17] }
impl Code {
    fn new(n: usize, every: u32, read: bool) -> Code {
        let mut c = Code { often: vec![1; n], len: vec![0; n], word: vec![0; n], every, left: every, quick: if read { vec![0; 1 << QUICK] } else { Vec::new() }, order: vec![0; n], first: [0; 17], start: [0; 17] };
        c.build();
        c
    }
    fn build(&mut self) {
        lengths(&self.often, &mut self.len);
        let mut count = [0u32; 17];
        for l in &self.len { count[*l as usize] += 1 }
        count[0] = 0;
        let (mut word, mut at) = (0, 0);
        for l in 1..16 { word = (word + count[l - 1]) << 1; self.first[l] = word; self.start[l] = at; at += count[l]; }
        self.start[16] = at;
        let mut next = [0u32; 17];
        for (s, l) in self.len.iter().enumerate() {
            let l = *l as usize;
            self.word[s] = (self.first[l] + next[l]) as u16;
            self.order[(self.start[l] + next[l]) as usize] = s as u16;
            next[l] += 1;
        }
        if self.quick.is_empty() { return }
        self.quick.fill(0);
        for (s, l) in self.len.iter().enumerate().filter(|l| *l.1 as u32 <= QUICK) {
            let free = QUICK - *l as u32;
            let at = (self.word[s] as usize) << free;
            self.quick[at..at + (1 << free)].fill((s as u16) << 4 | *l as u16);
        }
    }
    fn seen(&mut self, s: usize) {
        self.often[s] += 1;
        self.left -= 1;
        if self.left == 0 {
            self.build();
            for f in &mut self.often { *f = (*f >> 1) + 1 }
            self.left = self.every;
        }
    }
}
struct Codes { letter: Code, far: Code, long: Code, apart: Code, power: Code }
impl Codes {
    fn new(size: usize, read: bool) -> Codes {
        let n = if size < 2 { 0 } else { 1 + shape().far.of(size as u32 - 1) };
        Codes { letter: Code::new(256, 1024, read), far: Code::new(n, 1024, read), long: Code::new(54, 512, read), apart: Code::new(n, 1024, read), power: Code::new(8, 512, read) }
    }
}

/// The questions. Each has chances of its own, for what the last answers to the same question were.
const MATCH: usize = 0; // or a letter?
const APART: usize = 1; // with differences, or plain?
const FAR: usize = 2; // the distance of an earlier one? (plain)
const STEP: usize = 5; // the same with differences
const BASE: [usize; 9] = [0, 16, 48, 112, 176, 240, 304, 368, 432];
#[derive(Clone, Copy)]
struct Chance { zeros: u32, last: u64 }
impl Chance {
    fn zero(&self) -> u32 { self.zeros.clamp(1, 63) }
    fn saw(&mut self, bit: bool) { self.zeros = self.zeros + (self.last >> 63) as u32 - bit as u32; self.last = self.last << 1 | bit as u64 }
}
const START: [Chance; 432] = [Chance { zeros: 48, last: 0x5555_5555 }; 432];

/// Where we are: the last answers, and the last distances. What came directly before is not offered again.
#[derive(Clone, Copy)]
struct State { last: [u8; 8], far: [u32; 4], apart: [u64; 4], before: usize }
impl State {
    fn new() -> State { State { last: [0; 8], far: [1, 2, 3, 4], apart: [1, 2, 3, 4], before: 0 } }
    fn place(&self, q: usize) -> usize { BASE[q] + self.last[q] as usize }
    fn answer(&mut self, q: usize, bit: bool) { self.last[q] = ((self.last[q] << 1 | bit as u8) as usize & (BASE[q + 1] - BASE[q] - 1)) as u8 }
}
fn take<T: Copy>(q: &mut [T; 4], k: usize, skip: usize) -> T {
    let v = q[k + skip];
    q[k + skip] = q[k];
    for j in (1..=k).rev() { q[j] = q[j - 1] }
    q[0] = v;
    v
}
fn push<T: Copy>(q: &mut [T; 4], v: T) { *q = [v, q[0], q[1], q[2]] }

struct Reader<'a> { z: &'a [u8], next: usize, range: u32, code: u32, end: usize, buf: u64, bits: u32, s: State, chance: [Chance; 432] }
impl Reader<'_> {
    fn word(&self, at: usize) -> u32 { self.z.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u32) }
    #[inline(always)]
    fn ask(&mut self, q: usize) -> bool {
        let c = &mut self.chance[self.s.place(q)];
        let p = c.zero();
        if self.range <= 0xFFFF {
            let w = self.z.get(self.next..self.next + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u32);
            self.range <<= 16;
            self.code = self.code << 16 | w;
            self.next += 2;
        }
        let bound = (self.range >> 6) * p;
        let bit = self.code >= bound;
        if bit { self.range -= bound; self.code -= bound } else { self.range = bound }
        c.saw(bit);
        self.s.answer(q, bit);
        bit
    }
    /// At least 33 bits are there after this.
    #[inline(always)]
    fn fill(&mut self) {
        while self.bits <= 48 {
            let w = if self.end >= 2 { self.end -= 2; self.word(self.end) } else { 0 };
            self.buf |= (w as u64) << (48 - self.bits);
            self.bits += 16;
        }
    }
    #[inline(always)]
    fn drop(&mut self, n: u32) { self.buf <<= n; self.bits -= n }
    #[inline(always)]
    fn symbol(&mut self, c: &mut Code) -> Option<usize> {
        self.fill();
        let e = *c.quick.get((self.buf >> (64 - QUICK)) as usize)?;
        let s = if e != 0 { self.drop(e as u32 & 15); (e >> 4) as usize } else {
            let l = (QUICK as usize + 1..16).find(|l| { let w = (self.buf >> (64 - l)) as u32; w.wrapping_sub(c.first[*l]) < c.start[l + 1] - c.start[*l] })?;
            let w = (self.buf >> (64 - l)) as u32;
            self.drop(l as u32);
            c.order[(c.start[l] + w - c.first[l]) as usize] as usize
        };
        c.seen(s);
        Some(s)
    }
    #[inline(always)]
    fn number(&mut self, c: &mut Code, slots: &Slots) -> Option<u32> {
        let s = self.symbol(c)?;
        self.fill();
        let n = slots.more[s] as u32;
        let v = if n == 0 { 0 } else { (self.buf >> (64 - n)) as u32 };
        self.drop(n);
        Some(slots.base[s] + v)
    }
}

pub fn unpack(z: &[u8], size: usize) -> Option<Vec<u8>> {
    if z.len() < 4 || z.len() % 2 != 0 || size > i32::MAX as usize { return None }
    let sh = shape();
    let mut c = Codes::new(size, true);
    let mut r = Reader { z, next: 4, range: u32::MAX, code: 0, end: z.len(), buf: 0, bits: 0, s: State::new(), chance: START };
    r.code = r.word(0) << 16 | r.word(2);
    let mut d = vec![0u8; size];
    let mut at = 0;
    while at < size {
        if !r.ask(MATCH) {
            d[at] = r.symbol(&mut c.letter)? as u8;
            at += 1;
            r.s.before = 0;
            continue;
        }
        let apart = r.ask(APART);
        let first = if apart { STEP } else { FAR };
        let again = if !r.ask(first) { None } else if !r.ask(first + 1) { Some(0) } else if !r.ask(first + 2) { Some(1) } else { Some(2) };
        let skip = (r.s.before == first) as usize;
        r.s.before = first;
        if !apart {
            let far = match again { Some(k) => take(&mut r.s.far, k, skip), None => { let v = r.number(&mut c.far, &sh.far)?; push(&mut r.s.far, v); v } } as usize;
            let n = r.number(&mut c.long, &sh.long)? as usize;
            if far > at || n > size - at { return None }
            if far >= n { d.copy_within(at - far..at - far + n, at) } else { for k in at..at + n { d[k] = d[k - far] } }
            at += n;
        } else {
            let pair = match again { Some(k) => take(&mut r.s.apart, k, skip), None => {
                let p = r.symbol(&mut c.power)? as u64;
                let v = p << 32 | r.number(&mut c.apart, &sh.far)? as u64;
                push(&mut r.s.apart, v);
                v
            } };
            let step = 1usize << (pair >> 32);
            let far = (pair & 0xFFFF_FFFF) as usize * step;
            let n = r.number(&mut c.long, &sh.long)? as usize;
            if far + step > at || n > size - at { return None }
            for k in at..at + n { d[k] = d[k - far].wrapping_add(d[k - step]).wrapping_sub(d[k - far - step]) }
            at += n;
        }
    }
    addresses(&mut d, true);
    Some(d)
}

/// In programs, addresses relative to the instruction become those from the start, so that the same target looks the same everywhere.
/// Only near places where two instructions had the same target.
fn addresses(d: &mut [u8], undo: bool) {
    let size = d.len() as i32;
    if size <= 17 { return }
    let mut seen = vec![-65536i32; 65536];
    let mut close = -1024i32;
    let mut i = 1usize;
    while i < size as usize - 16 {
        let (n, most) = match d[i] {
            0x48 if d[i + 1] == 0x8B && matches!(d[i + 2], 5 | 13) || matches!(d[i], 0x48 | 0x4C) && d[i + 1] == 0x8D && d[i + 2] & 7 == 5 => (3, 1023),
            0x4C if d[i + 1] == 0x8D && d[i + 2] & 7 == 5 => (3, 1023),
            0xE8 => (1, 511),
            0xE9 => { i += 5; continue }
            0xF0 if d[i + 1] == 0x83 && d[i + 2] == 5 => (3, 1023),
            0xFF if d[i + 1] == 0x15 => (2, 1023),
            _ => { i += 1; continue }
        };
        let b: &mut [u8; 4] = (&mut d[i + n..i + n + 4]).try_into().unwrap();
        let (is, here) = (u32::from_le_bytes(*b), i as u32);
        let other = if i as i32 - close <= most { if undo { is.wrapping_sub(here) } else { is.wrapping_add(here) } } else { is };
        *b = other.to_le_bytes();
        let goal = (here.wrapping_add(if undo { other } else { is }) & 0xFFFF) as usize;
        i += n + 3;
        if i as i32 - seen[goal] <= 65535 { close = i as i32 }
        seen[goal] = i as i32;
        i += 1;
    }
}

// ---- packing

/// The numbers of both streams, and the same state that the reader will have.
struct Writer { front: Vec<u8>, low: u64, range: u32, held: u32, many: u32, back: Vec<u16>, buf: u64, bits: u32, s: State, chance: [Chance; 432], c: Codes }
impl Writer {
    fn shift(&mut self) {
        if (self.low as u32) < 0xFFFF_0000 || self.low >> 32 != 0 {
            let up = (self.low >> 32) as u32;
            while self.many > 0 { self.front.extend(((self.held + up) as u16).to_le_bytes()); self.held = 0xFFFF; self.many -= 1 }
            self.held = (self.low >> 16) as u32 & 0xFFFF;
        }
        self.many += 1;
        self.low = (self.low & 0xFFFF) << 16;
    }
    fn tell(&mut self, q: usize, bit: bool) {
        let c = &mut self.chance[self.s.place(q)];
        let p = c.zero();
        c.saw(bit);
        self.s.answer(q, bit);
        if self.range <= 0xFFFF { self.range <<= 16; self.shift() }
        let bound = (self.range >> 6) * p;
        if bit { self.low += bound as u64; self.range -= bound } else { self.range = bound }
    }
    fn put(&mut self, v: u32, n: u32) {
        self.buf = self.buf << n | v as u64;
        self.bits += n;
        while self.bits >= 16 { self.bits -= 16; self.back.push((self.buf >> self.bits) as u16) }
    }
    fn item(&mut self, d: &[u8], at: usize, i: &Item) {
        let sh = shape();
        if i.len == 0 {
            self.tell(MATCH, false);
            let s = d[at] as usize;
            let (w, n) = (self.c.letter.word[s], self.c.letter.len[s]);
            self.put(w as u32, n as u32);
            self.c.letter.seen(s);
            self.s.before = 0;
            return;
        }
        self.tell(MATCH, true);
        self.tell(APART, i.apart);
        let first = if i.apart { STEP } else { FAR };
        let skip = (self.s.before == first) as usize;
        self.s.before = first;
        macro_rules! number { ($code:ident, $slots:expr, $v:expr) => {{
            let s = $slots.of($v);
            let (w, n) = (self.c.$code.word[s], self.c.$code.len[s]);
            self.put(w as u32, n as u32);
            self.put($v - $slots.base[s], $slots.more[s] as u32);
            self.c.$code.seen(s);
        }} }
        self.tell(first, i.again < 3);
        if i.again < 3 {
            self.tell(first + 1, i.again > 0);
            if i.again > 0 { self.tell(first + 2, i.again > 1) }
            if i.apart { take(&mut self.s.apart, i.again as usize, skip); } else { take(&mut self.s.far, i.again as usize, skip); }
        } else if i.apart {
            let p = (i.far >> 32) as usize;
            let (w, n) = (self.c.power.word[p], self.c.power.len[p]);
            self.put(w as u32, n as u32);
            self.c.power.seen(p);
            number!(apart, sh.far, i.far as u32);
            push(&mut self.s.apart, i.far);
        } else {
            number!(far, sh.far, i.far as u32);
            push(&mut self.s.far, i.far as u32);
        }
        number!(long, sh.long, i.len);
    }
    fn finish(mut self) -> Vec<u8> {
        for _ in 0..4 { self.shift() }
        if self.bits > 0 { let n = 16 - self.bits; self.put(0, n) }
        let mut z = self.front.split_off(2); // the first word is what was held before anything came
        for w in self.back.iter().rev() { z.extend(w.to_le_bytes()) }
        z
    }
}

/// A letter (len 0), or something that was there before. `again`: 0 to 2, or 3 for a new distance, which then is in `far`.
#[derive(Clone, Copy, Default)]
struct Item { len: u32, again: u8, apart: bool, far: u64 }

/// Equal bytes from here on, at most so many.
#[inline(always)]
fn same(d: &[u8], a: usize, b: usize, mut n: usize, most: usize) -> usize {
    while n + 8 <= most {
        let x = u64::from_le_bytes(d[a + n..a + n + 8].try_into().unwrap()) ^ u64::from_le_bytes(d[b + n..b + n + 8].try_into().unwrap());
        if x != 0 { return n + x.trailing_zeros() as usize / 8 }
        n += 8;
    }
    while n < most && d[a + n] == d[b + n] { n += 1 }
    n
}
/// The same for differences: bytes that differ from those one step before as they did back there.
#[inline(always)]
fn like(d: &[u8], at: usize, far: usize, step: usize, most: usize) -> usize {
    let mut n = 0;
    while n < most && d[at + n].wrapping_sub(d[at + n - step]) == d[at + n - far].wrapping_sub(d[at + n - far - step]) { n += 1 }
    n
}

/// Binary trees of all places that begin with the same four bytes, and the last place for two and three bytes.
struct Finder { two: Vec<u32>, three: Vec<u32>, four: Vec<u32>, tree: Vec<u32>, bits: u32 }
impl Finder {
    fn new(n: usize) -> Finder {
        let bits = n.max(2).ilog2().clamp(10, 22);
        Finder { two: vec![0; 1 << 16], three: vec![0; 1 << 16], four: vec![0; 1 << bits], tree: vec![0; 2 * n], bits }
    }
    /// Notes this place, and gives longer and longer matches: (length, distance).
    fn find(&mut self, d: &[u8], at: usize, nice: usize, depth: usize, out: &mut Vec<(u32, u32)>) {
        out.clear();
        let most = (d.len() - at).min(nice);
        if most < 4 { return }
        let v = u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
        let (h2, h3, h4) = ((v & 0xFFFF) as usize, ((v << 8).wrapping_mul(0x9E37_79B1) >> 16) as usize, (v.wrapping_mul(0x9E37_79B1) >> (32 - self.bits)) as usize);
        let me = at as u32 + 1;
        let mut best = 1;
        for c in [std::mem::replace(&mut self.two[h2], me), std::mem::replace(&mut self.three[h3], me)] {
            if c == 0 || best == most { continue }
            let c = c as usize - 1;
            if d[c] != d[at] || d[c + best] != d[at + best] { continue }
            let n = same(d, c, at, 0, most);
            if n > best { best = n; out.push((n as u32, (at - c) as u32)) }
        }
        let mut cur = std::mem::replace(&mut self.four[h4], me) as usize;
        let (mut p0, mut p1, mut l0, mut l1, mut left) = (2 * at + 1, 2 * at, 0, 0, depth);
        loop {
            if cur == 0 || left == 0 { self.tree[p0] = 0; self.tree[p1] = 0; return }
            left -= 1;
            let (c, pair) = (cur - 1, 2 * (cur - 1));
            let n = same(d, c, at, l0.min(l1), most);
            if n > best { best = n; out.push((n as u32, (at - c) as u32)) }
            if n == most { self.tree[p1] = self.tree[pair]; self.tree[p0] = self.tree[pair + 1]; return }
            if d[c + n] < d[at + n] { self.tree[p1] = cur as u32; p1 = pair + 1; cur = self.tree[p1] as usize; l1 = n } else { self.tree[p0] = cur as u32; p0 = pair; cur = self.tree[p0] as usize; l0 = n }
        }
    }
}

const NICE: usize = 96;
const DEPTH: usize = 40;
const CHUNK: usize = 2048;
const POWERS: usize = 6;
const PART: u32 = 64; // parts of a bit

/// The cheapest way to every place of a chunk.
#[derive(Clone, Copy)]
struct Node { cost: u32, item: Item, s: State }

/// None if it doesn't get smaller.
pub fn pack(d: &[u8]) -> Option<Vec<u8>> {
    if d.len() < 8 || d.len() > i32::MAX as usize { return None }
    let sh = shape();
    let mut d = d.to_vec();
    addresses(&mut d, false);
    let d = &d[..];
    let size = d.len();
    let price: [u32; 65] = std::array::from_fn(|p| (-(p.clamp(1, 63) as f32 / 64.0).log2() * PART as f32).round() as u32);
    let mut w = Writer { front: Vec::new(), low: 0, range: u32::MAX, held: 0, many: 1, back: Vec::new(), buf: 0, bits: 0, s: State::new(), chance: START, c: Codes::new(size, false) };
    let mut finder = Finder::new(size);
    let mut steps = vec![0u32; POWERS << 16];
    let note = |steps: &mut [u32], at: usize, p: usize| -> usize {
        let s = 1usize << p;
        if at < s || at + 4 > size { return 0 }
        let x = |k: usize| d[at + k].wrapping_sub(d[at + k - s]);
        let v = u32::from_le_bytes([x(0), x(1), x(2), x(3)]) ^ ((at & (s - 1)) as u32).wrapping_mul(0x0101_6B43);
        std::mem::replace(&mut steps[p << 16 | (v.wrapping_mul(0x9E37_79B1) >> 16) as usize], at as u32 + 1) as usize
    };
    let empty = Node { cost: u32::MAX, item: Item::default(), s: State::new() };
    let mut nodes = vec![empty; CHUNK + NICE + 2];
    let mut found = Vec::new();
    let mut way: Vec<Item> = Vec::new();
    let (mut at, mut long_cost) = (0usize, [0u32; NICE + 1]);
    while at < size {
        if crate::pool::stopped() || w.front.len() + 2 * w.back.len() >= size { return None }
        // What everything costs now.
        for (n, c) in long_cost.iter_mut().enumerate().skip(1) { let s = sh.long.of(n as u32); *c = (w.c.long.len[s] + sh.long.more[s]) as u32 * PART }
        let cost = |s: &State, q: usize, bit: bool| { let z = w.chance[s.place(q)].zero(); price[if bit { 64 - z } else { z } as usize] };
        nodes[0] = Node { cost: 0, item: Item::default(), s: w.s };
        let (mut i, mut end, mut long) = (0, 0, None);
        while at + i < size && i < CHUNK && !(i > 256 && i == end) {
            let here = at + i;
            if i > 0 {
                let Node { item, .. } = nodes[i];
                let mut s = nodes[i - (item.len as usize).max(1)].s;
                follow(&mut s, &item);
                nodes[i].s = s;
            }
            let Node { cost: so_far, s, .. } = nodes[i];
            let most = (size - here).min(NICE);
            macro_rules! reach { ($from:expr, $to:expr, $cost:expr, $item:expr) => {
                while end < i + $to { end += 1; nodes[end].cost = u32::MAX }
                for n in $from..=$to { let c = $cost + long_cost[n]; let o = &mut nodes[i + n]; if c < o.cost { o.cost = c; o.item = Item { len: n as u32, ..$item } } }
            } }
            // A letter.
            if end <= i { end = i + 1; nodes[end].cost = u32::MAX }
            let c = so_far + cost(&s, MATCH, false) + w.c.letter.len[d[here] as usize] as u32 * PART;
            if c < nodes[i + 1].cost { nodes[i + 1].cost = c; nodes[i + 1].item = Item::default() }
            let base = so_far + cost(&s, MATCH, true);
            finder.find(d, here, NICE, DEPTH, &mut found);
            let mut whole: Option<Item> = None; // so long that there is nothing to think about
            // With an earlier distance.
            for apart in [false, true] {
                let first = if apart { STEP } else { FAR };
                let (skip, base) = ((s.before == first) as usize, base + cost(&s, APART, apart) + cost(&s, first, true));
                for k in 0..3 {
                    let (far, step) = if apart { let v = s.apart[k + skip]; ((v as u32 as usize) << (v >> 32), 1usize << (v >> 32)) } else { (s.far[k + skip] as usize, 0) };
                    if far + step > here { continue }
                    let n = if apart { like(d, here, far, step, most) } else { same(d, here - far, here, 0, most) };
                    if n == 0 { continue }
                    let item = Item { len: 0, again: k as u8, apart, far: 0 };
                    if n == NICE && whole.is_none() { whole = Some(Item { len: 1, ..item }) }
                    let c = base + cost(&s, first + 1, k > 0) + if k > 0 { cost(&s, first + 2, k > 1) } else { 0 };
                    reach!(1, n, c, item);
                }
            }
            // With a new one.
            if !found.is_empty() {
                let base = base + cost(&s, APART, false) + cost(&s, FAR, false);
                let mut from = 2;
                for (n, far) in &found {
                    let (n, k) = (*n as usize, sh.far.of(*far));
                    let item = Item { len: 0, again: 3, apart: false, far: *far as u64 };
                    reach!(from, n, base + (w.c.far.len[k] + sh.far.more[k]) as u32 * PART, item);
                    from = n + 1;
                    if n == NICE && whole.is_none() { whole = Some(Item { len: 1, ..item }) }
                }
            }
            let plain = found.last().map_or(0, |f| f.0 as usize);
            let base = base + cost(&s, APART, true) + cost(&s, STEP, false);
            for p in 0..POWERS {
                let c = note(&mut steps, here, p);
                if c == 0 || plain > 16 { continue }
                let (far, step) = (here + 1 - c, 1 << p);
                if far % step != 0 || far + step > here { continue }
                let n = like(d, here, far, step, most);
                if n < 4 { continue }
                let k = sh.far.of((far >> p) as u32);
                let item = Item { len: 0, again: 3, apart: true, far: (p as u64) << 32 | (far >> p) as u64 };
                if n == NICE && whole.is_none() { whole = Some(Item { len: 1, ..item }) }
                reach!(3, n, base + (w.c.power.len[p] + w.c.apart.len[k] + sh.far.more[k]) as u32 * PART, item);
            }
            if let Some(mut m) = whole {
                let (far, step) = match (m.again, m.apart) {
                    (3, false) => (m.far as usize, 0), (3, true) => ((m.far as u32 as usize) << (m.far >> 32), 1usize << (m.far >> 32)),
                    (k, false) => (s.far[k as usize + (s.before == FAR) as usize] as usize, 0),
                    (k, true) => { let v = s.apart[k as usize + (s.before == STEP) as usize]; ((v as u32 as usize) << (v >> 32), 1usize << (v >> 32)) }
                };
                m.len = if m.apart { like(d, here, far, step, size - here) } else { same(d, here - far, here, NICE, size - here) } as u32;
                long = Some(m);
                break;
            }
            i += 1;
        }
        // Back along the cheapest way, then write it.
        way.clear();
        let mut k = i;
        while k > 0 { let n = nodes[k].item; way.push(n); k -= (n.len as usize).max(1) }
        for n in way.iter().rev() { w.item(d, at, n); at += (n.len as usize).max(1) }
        if let Some(m) = long {
            w.item(d, at, &m);
            for p in at + 1..at + m.len as usize { finder.find(d, p, NICE, 4, &mut found); }
            at += m.len as usize;
        }
    }
    let z = w.finish();
    (z.len() < size).then_some(z)
}

/// The state after this item.
#[inline(always)]
fn follow(s: &mut State, i: &Item) {
    s.answer(MATCH, i.len > 0);
    if i.len == 0 { s.before = 0; return }
    s.answer(APART, i.apart);
    let first = if i.apart { STEP } else { FAR };
    let skip = (s.before == first) as usize;
    s.before = first;
    s.answer(first, i.again < 3);
    if i.again < 3 {
        s.answer(first + 1, i.again > 0);
        if i.again > 0 { s.answer(first + 2, i.again > 1) }
        if i.apart { take(&mut s.apart, i.again as usize, skip); } else { take(&mut s.far, i.again as usize, skip); }
    } else if i.apart { push(&mut s.apart, i.far) } else { push(&mut s.far, i.far as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn noise(n: usize, seed: u64) -> Vec<u8> { let mut x = seed | 1; (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 24) as u8 }).collect() }
    fn samples() -> Vec<(String, Vec<u8>)> {
        let mut all: Vec<(String, Vec<u8>)> = Vec::new();
        let own = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        all.push(("program".into(), own[..own.len().min(3 << 20)].to_vec()));
        all.push(("text".into(), include_bytes!("main.rs").to_vec()));
        all.push(("twice".into(), [noise(200_000, 5), noise(200_000, 5)].concat()));
        all.push(("zeros".into(), vec![0; 300_000]));
        let n = noise(1 << 20, 9);
        all.push(("sound".into(), (0..1 << 18).flat_map(|k| (((k as f32 * 0.01).sin() * 9000.0) as i16 + (n[k] & 31) as i16).to_le_bytes()).collect()));
        all.push(("table".into(), (0..60_000u32).flat_map(|k| [k * 7, k / 3, 1000 + n[k as usize] as u32, k * k]).flat_map(|v| v.to_le_bytes()).collect()));
        all.push(("few".into(), n.iter().map(|b| b & 3).collect()));
        all.push(("steps".into(), (0..400_000u32).map(|k| (k / 7 * 3) as u8).collect()));
        for k in [8usize, 9, 16, 17, 18, 19, 33, 100, 255, 1000, 4097] { all.push((format!("{k}"), own[4000..4000 + k].to_vec())); all.push((format!("{k} a"), vec![7; k])) }
        if let Ok(f) = std::env::var("ANY") { for f in f.split(';') { let mut d = std::fs::read(f).unwrap(); d.truncate(32 << 20); all.push((f.into(), d)) } }
        all
    }
    #[test]
    fn comes_back() {
        for (name, d) in samples() { if let Some(z) = pack(&d) { assert!(unpack(&z, d.len()).is_some_and(|b| b == d), "{name}") } else { assert!(d.len() < 100 || name.contains('/'), "{name}") } }
    }
    /// Damaged data: an error or something else, but no crash.
    #[test]
    fn damaged() {
        let d = include_bytes!("main.rs");
        let z = pack(d).unwrap();
        let r = noise(8000, 3);
        for k in 0..400 {
            let mut z = z.clone();
            for j in 0..1 + k % 4 { let p = u32::from_le_bytes(r[16 * k + 4 * j..][..4].try_into().unwrap()) as usize % z.len(); z[p] ^= 1 << (k % 8) }
            if k % 5 == 0 { z.truncate(z.len() / 2 & !1) }
            unpack(&z, d.len() + k % 3);
        }
        for k in 0..60 { unpack(&r[k..k + 2 * k], 5000); }
    }
    /// Windows can read ours, and we can read what Windows makes. (ANY: more files, FROM: the sizes are shown.)
    #[cfg(windows)]
    #[test]
    fn as_windows() {
        for (name, d) in samples() {
            let t = std::time::Instant::now();
            let ours = pack(&d);
            let a = t.elapsed().as_secs_f32();
            let t = std::time::Instant::now();
            let theirs = crate::blocks::squeeze(&d);
            let b = t.elapsed().as_secs_f32();
            let (mut c, mut e) = (0.0, 0.0);
            if let Some(z) = &theirs {
                let t = std::time::Instant::now();
                assert!(unpack(z, d.len()).is_some_and(|b| b == d), "{name}: made by Windows");
                c = t.elapsed().as_secs_f32();
                let t = std::time::Instant::now();
                assert!(crate::blocks::expand(z, d.len()).is_some());
                e = t.elapsed().as_secs_f32();
            }
            if let Some(z) = &ours { assert!(crate::blocks::expand(z, d.len()).is_some_and(|b| b == d), "{name}: made by us") }
            println!("{:9} ours {:9} {a:.2} s  Windows {:9} {b:.2} s  reading {c:.2} {e:.2}  {name}", d.len(), ours.map_or(0, |z| z.len()), theirs.map_or(0, |z| z.len()));
        }
    }
}
