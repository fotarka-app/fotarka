//! waves.rs on a graphics card. Every step gives what the version for processors would give; the checks compare them.
mod vk;
use crate::waves::*;
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex, OnceLock};
use vk::{Buffer, Card, Work, BINDINGS, NUMBERS};

static PROGRAMS: [&[u8]; 10] = [include_bytes!("waves0.spv"), include_bytes!("waves1.spv"), include_bytes!("waves2.spv"), include_bytes!("waves3.spv"), include_bytes!("waves4.spv"),
    include_bytes!("waves5.spv"), include_bytes!("waves6.spv"), include_bytes!("waves7.spv"), include_bytes!("waves8.spv"), include_bytes!("waves9.spv")];
// What the programs are for.
const ERRORS: usize = 0; const NOTES: usize = 1; const STREAMS: usize = 2; const TOGETHER: usize = 3; const RESTORE: usize = 4;
const ROUGH: usize = 5; const LEARN: usize = 6; const CHOOSE: usize = 7; const EXPECT: usize = 8; const MEND: usize = 9;
// The buffers, as in waves.comp.
const PX: usize = 0; const ERR: usize = 1; const GEO: usize = 2; const GROUP: usize = 3; const WEIGHT: usize = 4; const SCALE: usize = 5; const CHANCE: usize = 6; const GUIDE: usize = 7;
const LANE: usize = 8; const WORD: usize = 9; const NOTE: usize = 10; const COUNT: usize = 11; const SUMS: usize = 12; const JOB: usize = 13; const LIST: usize = 14; const PACKED: usize = 15;
const TASK: usize = 8192; // samples of one group of the least squares
const JOBS: usize = 8192;

pub struct Gpu { card: Card, b: Vec<Buffer>, up: Buffer, down: Buffer, room: usize }

/// This thread goes before others as long as it exists: it has little to do itself, but keeps the card at work. That is
/// also why it does everything alone: new threads would have to wait for a free processor first.
struct First(i32);
#[link(name = "kernel32")]
extern "system" { fn GetCurrentThread() -> isize; fn GetThreadPriority(t: isize) -> i32; fn SetThreadPriority(t: isize, p: i32) -> i32; }
impl First { fn new() -> First { unsafe { let p = GetThreadPriority(GetCurrentThread()); SetThreadPriority(GetCurrentThread(), 2); First(p) } } }
impl Drop for First { fn drop(&mut self) { unsafe { SetThreadPriority(GetCurrentThread(), self.0); } } }

fn geometry(all: &[Pass]) -> Vec<i32> {
    all.iter().flat_map(|p| {
        let mut g = [0i32; 72];
        g[..5].copy_from_slice(&[p.step as i32, p.oy as i32, p.ox as i32, p.class as i32, (p.own[0] | p.own[1] << 8 | p.own[2] << 16 | p.own[3] << 24) as i32]);
        for (g, t) in g[8..].iter_mut().zip(&p.taps) { *g = t.0 << 16 | t.1 & 0xFFFF }
        g[71] = !p.taps.is_empty() as i32;
        g
    }).collect()
}

/// With FOTARKA_TIMES set, says how long every step takes.
pub fn time(what: &str, t: &mut std::time::Instant) {
    if std::env::var_os("FOTARKA_TIMES").is_some() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() % 1_000_000);
        eprintln!("{now:6} {:?}  {what}: {:.1} ms", std::thread::current().id(), t.elapsed().as_secs_f64() * 1000.0)
    }
    *t = std::time::Instant::now();
}

impl Gpu {
    pub fn open(wanted: &str) -> Option<Gpu> {
        let card = Card::open(wanted, &PROGRAMS)?;
        let mut g = Gpu { up: card.buffer(16, true, false)?, down: card.buffer(16, true, true)?, b: Vec::new(), room: 0, card };
        g.reserve(1 << 22)?;
        Some(g)
    }
    pub fn name(&self) -> &str { &self.card.name }
    pub fn lost(&self) -> bool { self.card.lost }

    /// Room for pictures of this many pixels.
    fn reserve(&mut self, pixels: usize) -> Option<()> {
        if pixels <= self.room { return Some(()) }
        let n = pixels as u64;
        let size = |k: usize| -> u64 { match k {
            PX | ERR => n * 2, GEO => 64 * 72 * 4, GROUP | LIST => (n / 512 + 4096) * 4, WEIGHT => (PASSES * SETS * WEIGHTS * 4) as u64, SCALE => (PASSES * (PARTS + CELLS) * 4) as u64,
            CHANCE => (CONTEXTS * SYMBOLS * 4) as u64, GUIDE => (CONTEXTS * 128) as u64, LANE => 32768 * 8, WORD => n * 5 / 2 + (4 << 20), NOTE => n * 4, COUNT => (CONTEXTS * SYMBOLS * 4).max(PASSES * CELLS * 8) as u64,
            SUMS => (JOBS * 630 * 4) as u64, JOB => JOBS as u64 * 16, _ => n * 9 / 4 + (1 << 20) } };
        if (0..BINDINGS).any(|k| size(k) > self.card.largest) || (0..BINDINGS).map(size).sum::<u64>() > self.card.memory() / 10 * 8 { return None }
        for b in self.b.drain(..) { self.card.free(b) }
        self.room = 0;
        for k in 0..BINDINGS { let b = self.card.buffer(size(k), false, false)?; self.b.push(b) }
        for (b, read) in [(&mut self.up, false), (&mut self.down, true)] { let new = self.card.buffer(n * 9 / 4 + (32 << 20), true, read)?; self.card.free(std::mem::replace(b, new)) }
        self.card.bind(&std::array::from_fn(|k| &self.b[k]));
        self.room = pixels;
        Some(())
    }
    /// Puts something in a buffer of the card, before the next work.
    fn send<T: Copy + Send + Sync>(&mut self, to: usize, data: &[T]) -> Option<()> {
        self.up.slice(data.len()).copy_from_slice(data);
        let (b, up) = (&self.b, &self.up);
        self.card.run(|w| w.copy(up, &b[to], std::mem::size_of_val(data) as u64))
    }
    fn fetch<T: Copy>(&mut self, from: usize, n: usize) -> Option<&mut [T]> {
        let (b, down) = (&self.b, &self.down);
        self.card.run(|w| w.copy(&b[from], down, (n * std::mem::size_of::<T>()) as u64))?;
        Some(self.down.slice(n))
    }
    fn run(&mut self, f: impl FnOnce(&Work, &[Buffer])) -> Option<()> { let b = &self.b; self.card.run(|w| f(w, b)) }

    /// Learns from the picture and codes it, as `learn` and `encode` do.
    pub fn encode(&mut self, px: &[u16], width: usize, height: usize, max: u32, swap: bool) -> Option<(Model, Vec<u32>, Vec<u32>, Vec<u16>)> {
        let mut t = std::time::Instant::now();
        self.reserve(px.len())?;
        time("room", &mut t);
        let all = passes(swap);
        let (bw, bh) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
        let mean = (px.iter().step_by(97).map(|&v| v as u64).sum::<u64>() / px.len().div_ceil(97) as u64) as u32;
        let mut m = Model { width, height, max, swap, lanes: lanes(px.len()), mean, groups: Vec::new(), weights: vec![0; PASSES * SETS * WEIGHTS], scale: vec![0; PASSES * PARTS], mend: vec![0; PASSES * CELLS], chances: Vec::new() };
        let numbers = numbers(&m);
        self.send(PX, px)?;
        self.send(GEO, &geometry(&all))?;
        time("pixels to the card", &mut t);
        let blocks = bw * bh;
        self.run(|w, _| w.start(ROUGH, &numbers(0, [blocks as i32, 0, 0, 0]), blocks.div_ceil(64), 1))?;
        let rough = self.fetch::<f32>(SUMS, blocks)?.to_vec();
        m.groups = first_groups(&rough);
        for round in 0..ROUNDS {
            let mut list: Vec<Vec<u32>> = vec![Vec::new(); SETS];
            m.groups.iter().enumerate().for_each(|(k, &g)| list[g as usize].push(k as u32));
            let mut from = 0;
            let starts: Vec<usize> = list.iter().map(|l| { from += l.len(); from - l.len() }).collect();
            let mut jobs: Vec<[u32; 4]> = Vec::new();
            for (k, p) in all.iter().enumerate() {
                if p.taps.is_empty() { continue }
                let skip = (p.rows(height) * p.columns(width)).div_ceil(look(px.len()));
                let per = (32 / p.step).max(1).pow(2);
                for g in 0..SETS {
                    let n = list[g].len().div_ceil(skip) * per;
                    for a in (0..n).step_by(TASK) {
                        // (Samples are numbered from the first block of the group; a part begins with a whole block.)
                        jobs.push([(k | g << 8) as u32, (starts[g] + a / per * skip) as u32, TASK.min(n - a) as u32, skip as u32]);
                    }
                }
            }
            if jobs.len() > JOBS { return None }
            self.send(LIST, &list.concat())?;
            self.send(JOB, &jobs)?;
            self.run(|w, _| w.start(LEARN, &numbers(0, [0, floor(max) as i32, 0, 0]), jobs.len(), 1))?;
            const N: usize = WEIGHTS;
            let sums = &*self.fetch::<f32>(SUMS, jobs.len() * 630)?;
            let mut each: Vec<Vec<&[f32]>> = vec![Vec::new(); PASSES * SETS];
            for (j, s) in jobs.iter().zip(sums.chunks_exact(630)) { each[(j[0] & 255) as usize * SETS + (j[0] >> 8) as usize].push(s) }
            for (w, e) in m.weights.chunks_mut(N).zip(&each) {
                let mut t = [0f64; 630];
                for s in e { t.iter_mut().zip(*s).for_each(|(t, s)| *t += *s as f64) }
                let (mut a, mut b) = (vec![0f64; N * N], vec![0f64; N]);
                for i in 0..N { a[i * N..][..=i].copy_from_slice(&t[i * (i + 1) / 2..][..=i]); b[i] = t[N * (N + 1) / 2 + i] }
                solve(&mut a, &mut b);
                w.copy_from_slice(&whole_weights(&b));
            }
            self.send(WEIGHT, &m.weights)?;
            if round + 1 == ROUNDS { break }
            self.run(|w, _| for a in (0..blocks).step_by(32768) { w.start(CHOOSE, &numbers(0, [a as i32, blocks as i32, 0, 0]), 32768.min(blocks - a), 1) })?;
            for (g, &n) in m.groups.iter_mut().zip(&*self.fetch::<u32>(GROUP, blocks)?) { *g = n as u8 }
        }
        self.send(GROUP, &m.groups.iter().map(|&g| g as u32).collect::<Vec<_>>())?;
        time("weights", &mut t);
        self.run(|w, _| for (k, p) in all.iter().enumerate() { w.start(ERRORS, &numbers(k, [0; 4]), p.columns(width).div_ceil(8), p.rows(height).div_ceil(8)) })?;
        time("errors", &mut t);
        // How large the errors will be: three rounds of least squares, then a correction.
        let mut jobs: Vec<[u32; 4]> = Vec::new();
        for (k, p) in all.iter().enumerate() {
            let (r, c) = (p.rows(height), p.columns(width));
            let skip = (r * c).div_ceil(look(px.len()) / 4);
            let n = r.div_ceil(skip) * c;
            for a in (0..n).step_by(TASK) { jobs.push([k as u32, a as u32, TASK.min(n - a) as u32, skip as u32]) }
            m.scale[k * PARTS] = 2048; m.scale[k * PARTS + 1] = 2048; m.scale[k * PARTS + PARTS - 1] = 4096;
        }
        self.send(JOB, &jobs)?;
        for _ in 0..3 {
            self.send(SCALE, &[&m.scale[..], &m.mend].concat())?;
            self.run(|w, _| w.start(EXPECT, &numbers(0, [0; 4]), jobs.len(), 1))?;
            const N: usize = PARTS;
            let sums = &*self.fetch::<f32>(SUMS, jobs.len() * 136)?;
            let mut each = vec![[0f64; 136]; PASSES];
            for (j, s) in jobs.iter().zip(sums.chunks_exact(136)) { each[j[0] as usize].iter_mut().zip(s).for_each(|(t, s)| *t += *s as f64) }
            for (s, t) in m.scale.chunks_mut(N).zip(&each) {
                let (mut a, mut b) = (vec![0f64; N * N], vec![0f64; N]);
                for i in 0..N { a[i * N..][..=i].copy_from_slice(&t[i * (i + 1) / 2..][..=i]); b[i] = t[N * (N + 1) / 2 + i] }
                solve(&mut a, &mut b);
                s.copy_from_slice(&whole_scale(&b));
            }
        }
        self.send(SCALE, &[&m.scale[..], &m.mend].concat())?;
        self.run(|w, b| {
            w.clear(&b[COUNT], (PASSES * CELLS * 8) as u64);
            w.wait();
            for (k, p) in all.iter().enumerate() {
                let (r, c) = (p.rows(height), p.columns(width));
                let skip = (r * c).div_ceil(look(px.len()) / 4);
                w.start(MEND, &numbers(k, [skip as i32, 0, 0, 0]), c.div_ceil(64), r.div_ceil(skip));
            }
        })?;
        for (m, c) in m.mend.iter_mut().zip(self.fetch::<u32>(COUNT, PASSES * CELLS * 2)?.chunks_exact(2)) { *m = mended(c[0] as u64, c[1]) }
        self.send(SCALE, &[&m.scale[..], &m.mend].concat())?;
        time("size of the errors", &mut t);
        self.run(|w, b| {
            w.clear(&b[COUNT], (CONTEXTS * SYMBOLS * 4) as u64);
            w.wait();
            for (k, p) in all.iter().enumerate() { w.start(NOTES, &numbers(k, [0; 4]), p.columns(width).div_ceil(8), p.rows(height).div_ceil(8)) }
        })?;
        time("symbols", &mut t);
        m.chances = self.fetch::<u32>(COUNT, CONTEXTS * SYMBOLS)?.chunks(SYMBOLS).flat_map(chances).collect();
        self.send(CHANCE, &both(&m.chances))?;
        let most: usize = all.iter().map(|p| (p.rows(height) * p.columns(width)).div_ceil(m.lanes)).sum();
        let room = most * 5 / 4 + 16;
        if (room * m.lanes * 2) as u64 > self.b[WORD].size { return None }
        self.run(|w, _| w.start(STREAMS, &numbers(0, [room as i32, 0, 0, 0]), m.lanes / 64, 1))?;
        time("streams", &mut t);
        let done = self.fetch::<[u32; 2]>(LANE, m.lanes)?.to_vec();
        if done.iter().any(|d| d[1] == u32::MAX) { return None }
        let (states, mut ends) = (done.iter().map(|d| d[0]).collect::<Vec<_>>(), Vec::with_capacity(m.lanes));
        let mut end = 0;
        for d in &done { end += d[1]; ends.push(end) }
        if end as u64 * 2 > self.b[PACKED].size { return None }
        self.send(LANE, &states.iter().zip(&ends).map(|(&s, &e)| [s, e]).collect::<Vec<_>>())?;
        self.run(|w, _| w.start(TOGETHER, &numbers(0, [room as i32, 0, 0, 0]), m.lanes / 64, 1))?;
        let near = &*self.fetch::<u16>(PACKED, end as usize)?;
        let mut words = vec![0u16; end as usize];
        words.copy_from_slice(near);
        time("from the card", &mut t);
        Some((m, ends, states, words))
    }

    /// Restores the pixels, as `decode` does.
    pub fn decode(&mut self, m: &Model, ends: &[u32], states: &[u32], words: &[u16]) -> Option<Vec<u16>> {
        let mut t = std::time::Instant::now();
        let n = m.width * m.height;
        self.reserve(n)?;
        if ends.len() != m.lanes || states.len() != m.lanes || ends.windows(2).any(|e| e[0] > e[1]) || ends[m.lanes - 1] as usize != words.len() || std::mem::size_of_val(words) as u64 > self.up.size.min(self.b[WORD].size) { return None }
        let all = passes(m.swap);
        self.send(WORD, words)?;
        self.send(GEO, &geometry(&all))?;
        self.send(GROUP, &m.groups.iter().map(|&g| g as u32).collect::<Vec<_>>())?;
        self.send(WEIGHT, &m.weights)?;
        self.send(SCALE, &[&m.scale[..], &m.mend].concat())?;
        self.send(CHANCE, &both(&m.chances))?;
        self.send(GUIDE, &guides(&starts(&m.chances)))?;
        self.send(LANE, &states.iter().zip([0].iter().chain(ends)).map(|(&s, &e)| [s, e]).collect::<Vec<_>>())?;
        time("streams to the card", &mut t);
        let numbers = numbers(m);
        self.run(|w, _| for k in 0..PASSES { w.start(RESTORE, &numbers(k, [words.len() as i32, 0, 0, 0]), m.lanes / 64, 1); w.wait() })?;
        time("pixels", &mut t);
        let near = &*self.fetch::<u16>(PX, n)?;
        let mut px = vec![0u16; n];
        px.copy_from_slice(near);
        time("from the card", &mut t);
        Some(px)
    }
}

fn both(chances: &[u32]) -> Vec<u32> { chances.iter().zip(starts(chances)).map(|(&c, s)| c << 16 | s).collect() }

/// The numbers that all programs get, then the pass and four more.
fn numbers(m: &Model) -> impl Fn(usize, [i32; 4]) -> [i32; NUMBERS] {
    let c = coarse(m.max);
    let n = [m.width as i32, m.height as i32, m.max as i32, m.mean as i32, m.lanes as i32, c as i32, (13107 >> c).max(1)];
    move |pass, a| [n[0], n[1], n[2], n[3], n[4], n[5], n[6], pass as i32, a[0], a[1], a[2], a[3]]
}

/// May the graphics card be used? Only if somebody asked for it.
pub static USE: AtomicBool = AtomicBool::new(false);

static CARD: OnceLock<Option<Mutex<Option<Gpu>>>> = OnceLock::new();
/// The card, if there is one that can be used. FOTARKA_GPU has a part of its name, if there are several.
fn card() -> Option<&'static Mutex<Option<Gpu>>> {
    CARD.get_or_init(|| {
        let mut g = Gpu::open(&std::env::var("FOTARKA_GPU").unwrap_or_default())?;
        g.test().then(|| Mutex::new(Some(g)))
    }).as_ref()
}

/// Gets the card ready in the background: that takes a moment.
pub fn warm() -> Option<std::thread::JoinHandle<()>> { USE.load(Relaxed).then(|| std::thread::spawn(|| { card(); })) }

/// As `with`, but only if the card is ready. Restoring one photo takes no longer with the processor than getting the card ready.
pub fn with_ready<T>(f: impl FnOnce(&mut Gpu) -> Option<T>) -> Option<T> { CARD.get()?; with(f) }

/// Lets the card work, one file at a time. None if there is no card, if it may not be used, or if it failed. After a
/// failure of the card itself it is not used any more.
pub fn with<T>(f: impl FnOnce(&mut Gpu) -> Option<T>) -> Option<T> {
    if !USE.load(Relaxed) { return None }
    let mut g = card()?.lock().ok()?;
    let r = { let _first = First::new(); f(g.as_mut()?) };
    if g.as_ref().is_some_and(|g| g.lost()) { *g = None }
    r
}

/// Its name, for the window. None if there is none that can be used.
pub fn name() -> Option<String> { card()?.lock().ok()?.as_ref().map(|g| g.name().to_string()) }

impl Gpu {
    /// The processor and the card must restore a small picture that is made here.
    fn test(&mut self) -> bool {
        let (w, h) = (322, 290);
        let mut r = 1u32;
        let mut px: Vec<u16> = (0..w * h).map(|i| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            let (x, y) = (i % w, i / w);
            if x > 250 && y > 200 { 4095 } else { (300 + x * 5 + y * 3 + (x & 1) * 200 + (r >> 20) as usize % (20 + x / 4) + if x % 50 < 3 { 900 } else { 0 }) as u16 }
        }).collect();
        let Some((m, ends, states, words)) = self.encode(&px, w, h, 4095, false) else { return false };
        self.decode(&m, &ends, &states, &words).is_some_and(|p| p == px) && decode(&m, &ends, &states, &words).is_some_and(|p| p == px) && check(&m, &ends, &states, &words, &mut px)
    }
}
