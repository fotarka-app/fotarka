//! waves.rs and tides.rs on a graphics card. Every step gives what the version for processors would give; the checks compare them.
mod tides;
mod vk;
use crate::waves::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed}, Arc, Condvar, Mutex, OnceLock};
use vk::{Buffer, Card, Work, BINDINGS, NUMBERS};

static PROGRAMS: [&[u8]; 15] = [include_bytes!("waves0.spv"), include_bytes!("waves1.spv"), include_bytes!("waves2.spv"), include_bytes!("waves3.spv"), include_bytes!("waves4.spv"),
    include_bytes!("waves5.spv"), include_bytes!("waves6.spv"), include_bytes!("waves7.spv"), include_bytes!("waves8.spv"), include_bytes!("waves9.spv"),
    include_bytes!("tides0.spv"), include_bytes!("tides1.spv"), include_bytes!("tides2.spv"), include_bytes!("tides3.spv"), include_bytes!("tides4.spv")];
// What the programs are for.
const ERRORS: usize = 0; const NOTES: usize = 1; const STREAMS: usize = 2; const TOGETHER: usize = 3; const RESTORE: usize = 4;
const ROUGH: usize = 5; const LEARN: usize = 6; const CHOOSE: usize = 7; const EXPECT: usize = 8; const MEND: usize = 9;
// The buffers, as in waves.comp.
const PX: usize = 0; const ERR: usize = 1; const GEO: usize = 2; const GROUP: usize = 3; const WEIGHT: usize = 4; const SCALE: usize = 5; const CHANCE: usize = 6; const GUIDE: usize = 7;
const LANE: usize = 8; const WORD: usize = 9; const NOTE: usize = 10; const COUNT: usize = 11; const SUMS: usize = 12; const JOB: usize = 13; const LIST: usize = 14; const PACKED: usize = 15;
const TASK: usize = 8192; // samples of one group of the least squares
const JOBS: usize = 8192;

pub struct Gpu { /** Which of the cards in use this is. */ pub place: usize, card: Card, b: Vec<Buffer>, up: Buffer, down: Buffer, room: usize, /** The same for videos: only one of both has the memory. */ tides: usize, /** The programs for videos gave the right results. */ videos: bool, /** The card had no memory left. */ full: bool, /** How many photos share the memory of this card. */ shares: Arc<AtomicUsize> }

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

/// Getting a card ready can take many seconds the first time, because its driver translates the programs. After this many it
/// counts as one that doesn't work.
const READY: u64 = 60;

impl Gpu {
    /// Opens a card and tries it.
    fn ready(name: &str, shares: &Arc<AtomicUsize>, seconds: u64) -> Option<Gpu> {
        let (name, shares) = (name.to_string(), shares.clone());
        vk::within(seconds, move || Gpu::open(&name, &shares).and_then(|mut g| g.test().then_some(g)))
    }
    fn open(name: &str, shares: &Arc<AtomicUsize>) -> Option<Gpu> {
        let card = Card::open(name, &PROGRAMS)?;
        let mut g = Gpu { place: 0, shares: shares.clone(), up: card.buffer(16, true, false)?, down: card.buffer(16, true, true)?, b: Vec::new(), room: 0, tides: 0, videos: false, full: false, card };
        g.reserve(1 << 22)?;
        Some(g)
    }
    /// The first of the chosen cards, for tests.
    #[cfg(test)]
    pub fn first() -> Option<Gpu> { Gpu::open(&chosen().first()?.name, &Default::default()) }
    pub fn lost(&self) -> bool { self.card.lost }
    /// The bytes of the card that may be used. FOTARKA_GPU_MEMORY is for tests: less than there is, in MB.
    fn memory(&self) -> u64 {
        let less = std::env::var("FOTARKA_GPU_MEMORY").ok().and_then(|v| v.parse::<u64>().ok()).map_or(u64::MAX, |v| v << 20);
        self.card.memory().min(less) / 10 * 8
    }
    /// Gives back everything that it has on the card.
    fn close(mut self) {
        self.clear();
        for b in [self.up, self.down] { self.card.free(b) }
    }
    /// How many photos can be on the card at once? Each needs room for more than 100 MP, about 1.4 GB. Graphics that are part
    /// of the processor have no pauses to fill: there it would only take more memory.
    fn places(&self) -> usize { ((self.memory() / 1_500_000_000) as usize).clamp(1, if self.card.shared { 1 } else { MOST }) }

    /// Room for pictures of this many pixels.
    fn reserve(&mut self, pixels: usize) -> Option<()> {
        if pixels <= self.room { return Some(()) }
        let r = self.grow(pixels);
        if r.is_none() { self.clear() }
        r
    }
    fn clear(&mut self) {
        for b in self.b.drain(..) { self.card.free(b) }
        self.room = 0;
        self.tides = 0;
    }
    fn grow(&mut self, pixels: usize) -> Option<()> {
        self.full = false;
        let n = pixels as u64;
        let size = |k: usize| -> u64 { match k {
            PX | ERR => n * 2, GEO => 64 * 72 * 4, GROUP | LIST => (n / 512 + 4096) * 4, WEIGHT => (PASSES * SETS * WEIGHTS * 4) as u64, SCALE => (PASSES * (PARTS + CELLS) * 4) as u64,
            CHANCE => (CONTEXTS * SYMBOLS * 4) as u64, GUIDE => (CONTEXTS * 128) as u64, LANE => 32768 * 8, WORD => n * 5 / 2 + (8 << 20), NOTE => n * 4, COUNT => (CONTEXTS * SYMBOLS * 4).max(PASSES * CELLS * 8) as u64,
            SUMS => (JOBS * 630 * 4) as u64, JOB => JOBS as u64 * 16, _ => n * 9 / 4 + (1 << 20) } };
        let (all, most) = ((0..BINDINGS).map(size).sum::<u64>(), self.memory());
        if (0..BINDINGS).any(|k| size(k) > self.card.largest) || all > most { return None }
        self.clear();
        // A very large photo needs more than its share: then there have to be fewer at once.
        if all > most / self.shares.load(Relaxed).max(1) as u64 { self.full = true; return None }
        self.full = true;
        for k in 0..BINDINGS { let b = self.card.buffer(size(k), false, false)?; self.b.push(b) }
        for (b, read) in [(&mut self.up, false), (&mut self.down, true)] { let new = self.card.buffer(n * 9 / 4 + (32 << 20), true, read)?; self.card.free(std::mem::replace(b, new)) }
        self.card.bind(&std::array::from_fn(|k| &self.b[k]));
        self.room = pixels;
        self.full = false;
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
            solved::<N>(&mut m.weights, each.iter().map(|e| {
                let mut t = vec![0f64; 630];
                for s in e { t.iter_mut().zip(*s).for_each(|(t, s)| *t += *s as f64) }
                t
            }), whole_weights);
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
            let mut each = vec![vec![0f64; 136]; PASSES];
            for (j, s) in jobs.iter().zip(sums.chunks_exact(136)) { each[j[0] as usize].iter_mut().zip(s).for_each(|(t, s)| *t += *s as f64) }
            solved::<N>(&mut m.scale, each.into_iter(), whole_scale);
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

    /// The errors of all pixels of the picture that `encode` just packed.
    pub fn errors(&mut self, m: &Model) -> Option<Room> {
        let mut t = std::time::Instant::now();
        let r = errors_in_planes(m, self.fetch::<u16>(ERR, m.width * m.height)?);
        time("errors from the card", &mut t);
        Some(r)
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

/// Solves the least squares of these sums (the lower half of a matrix, then the right side), four at a time.
fn solved<const N: usize>(to: &mut [i32], mut sums: impl Iterator<Item = Vec<f64>>, whole: fn(&[f64]) -> Vec<i32>) {
    let (mut a, mut b) = (vec![[0f64; 4]; N * N], vec![[0f64; 4]; N]);
    for to in to.chunks_mut(4 * N) {
        for l in 0..to.len() / N {
            let Some(t) = sums.next() else { return };
            for i in 0..N { for j in 0..=i { a[i * N + j][l] = t[i * (i + 1) / 2 + j] } b[i][l] = t[N * (N + 1) / 2 + i] }
        }
        solve_four(&mut a, &mut b);
        for (l, to) in to.chunks_mut(N).enumerate() { to.copy_from_slice(&whole(&b.iter().map(|b| b[l]).collect::<Vec<_>>())) }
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

/// The cards that are used, each of them ready for several photos at once: while one photo is sent, or waits for the
/// processor, the card works on another. Each has buffers of its own.
struct Cards { state: Mutex<Vec<One>>, changed: Condvar, begun: AtomicBool, /** Photos that wait for a card now. */ waiting: AtomicUsize }
struct One { name: String, shared: bool, /** It is not known yet if it works. */ opening: bool, free: Vec<Gpu>, /** Places for photos, also those in use. */ all: usize, shares: Arc<AtomicUsize>,
    /** What it needs for a million pixels when it has work all the time, in seconds: packing, restoring, packing videos. */ pace: [f64; 3], /** Photos it has done. */ done: usize }

/// Photos on one card at the same time.
const MOST: usize = 3;

static CARDS: OnceLock<Cards> = OnceLock::new();

/// Names of cards, or parts of them, from --card.
pub static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The cards to use: those of --card or FOTARKA_GPU (with ; between them), and no others. Or those that were chosen in the
/// window (FOTARKA_CARDS), as far as they are still there. Or else the best one.
fn chosen() -> Vec<vk::Found> {
    let list = |v: &str| std::env::var(v).unwrap_or_default().split(';').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect::<Vec<_>>();
    let all = vk::cards();
    let take = |wanted: &[String]| -> Vec<bool> {
        // A whole name means only that card: it can also be the start of another name.
        let exact = |w: &str| all.iter().any(|c| c.name == w);
        all.iter().map(|c| wanted.iter().any(|w| if exact(w) { c.name == *w } else { c.name.to_lowercase().contains(&w.to_lowercase()) })).collect()
    };
    let mut wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if wanted.is_empty() { wanted = list("FOTARKA_GPU") }
    let mut use_it = take(&wanted);
    if wanted.is_empty() {
        use_it = take(&list("FOTARKA_CARDS"));
        if !use_it.contains(&true) { use_it.iter_mut().take(1).for_each(|u| *u = true) }
    }
    all.into_iter().zip(use_it).filter(|(_, u)| *u).map(|(c, _)| c).collect()
}

impl Cards {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<One>> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
}

/// The cards. The first one that asks also gets them ready, all at the same time; the others can use what is ready.
fn cards() -> &'static Cards {
    let c = CARDS.get_or_init(|| Cards { changed: Condvar::new(), begun: AtomicBool::new(false), waiting: AtomicUsize::new(0),
        state: Mutex::new(chosen().into_iter().map(|c| One { shared: c.shared(), name: c.name, opening: true, free: Vec::new(), all: 0, shares: Default::default(), pace: [0.0; 3], done: 0 }).collect()) });
    if !c.begun.swap(true, Relaxed) {
        let all: Vec<_> = c.lock().iter().map(|o| (o.name.clone(), o.shares.clone())).collect();
        std::thread::scope(|s| for (k, (name, shares)) in all.iter().enumerate() {
            s.spawn(move || {
                let g = Gpu::ready(name, shares, READY);
                let o = &mut c.lock()[k];
                o.opening = false;
                if let Some(g) = g { o.all = 1; o.shares.store(1, Relaxed); o.free.push(g) }
                c.changed.notify_all();
            });
        });
    }
    c
}

/// Makes room for `n` photos at once on every card, as far as its memory allows.
fn more(n: usize) {
    let c = cards();
    let count = c.lock().len();
    std::thread::scope(|s| for k in 0..count {
        s.spawn(move || {
            let mut all = c.lock();
            while all[k].opening { all = c.changed.wait(all).unwrap_or_else(|e| e.into_inner()) }
            let (name, shares) = (all[k].name.clone(), all[k].shares.clone());
            if all[k].all == 0 { return }
            drop(all);
            for i in 1..n {
                let Some(g) = Gpu::ready(&name, &shares, READY) else { return };
                if g.places() <= i { return g.close() }
                let o = &mut c.lock()[k];
                if o.all == 0 { return } // it failed meanwhile
                o.all += 1;
                shares.store(o.all, Relaxed);
                o.free.push(g);
                c.changed.notify_all();
            }
        });
    });
}

/// Gets the cards ready in the background for this many files: that takes a moment.
pub fn warm(files: usize) -> Option<std::thread::JoinHandle<()>> {
    USE.load(Relaxed).then(|| std::thread::spawn(move || { more(files.min(MOST)) }))
}

/// How many can be at work on all cards at once?
pub fn places() -> usize { CARDS.get().map_or(0, |c| c.lock().iter().map(|o| if o.opening { 1 } else { o.all }).sum()) }

/// As `with`, but only if a card is ready. Restoring one photo takes no longer with the processor than getting a card ready.
pub fn with_ready<T>(pixels: usize, f: impl Fn(&mut Gpu) -> Option<T>) -> Option<T> {
    if !CARDS.get()?.lock().iter().any(|o| o.all > 0) { return None }
    with(1, pixels, f)
}

/// The name of one of the cards in use.
pub fn name(place: usize) -> String { CARDS.get().and_then(|c| c.lock().get(place).map(|o| o.name.clone())).unwrap_or_default() }

/// Lets a card work, as soon as one has a place. None if there is no card, if none may be used, or if all of them failed.
/// A card that fails is not used any more. `what`: 0 is packing, 1 is restoring, 2 is packing videos.
pub fn with<T>(what: usize, pixels: usize, f: impl Fn(&mut Gpu) -> Option<T>) -> Option<T> {
    if !USE.load(Relaxed) { return None }
    let c = cards();
    let mut tried: Vec<usize> = Vec::new();
    loop {
        let mut all = c.lock();
        let (k, mut g) = loop {
            let can: Vec<usize> = (0..all.len()).filter(|k| !tried.contains(k) && (all[*k].opening || all[*k].all > 0)).collect();
            if can.is_empty() { return None }
            // How long would the photo take on this card, if it has a place? Before anything is known, a card that is part of
            // the processor counts as much slower: it also takes memory and power from the processor.
            let known = can.iter().map(|&k| all[k].pace[what]).filter(|&p| p > 0.0).fold(f64::MAX, f64::min);
            let known = if known == f64::MAX { 1.0 } else { known };
            let pace = |k: usize| if all[k].pace[what] > 0.0 { all[k].pace[what] } else if all[k].shared { known * 6.0 } else { known };
            let best = can.iter().copied().min_by(|&a, &b| pace(a).total_cmp(&pace(b))).unwrap();
            // The quickest card that has a place. A slower one gets the photo only if it would be finished there before the
            // best one has done all that wait for it: otherwise everybody would wait for the slow one.
            let free = can.iter().copied().filter(|&k| !all[k].free.is_empty()).min_by(|&a, &b| pace(a).total_cmp(&pace(b)));
            let queue = (c.waiting.load(Relaxed) + all[best].all) as f64 * pace(best);
            if let Some(k) = free.filter(|&k| k == best || pace(k) * all[k].all as f64 <= queue) { let g = all[k].free.pop().unwrap(); break (k, g) }
            c.waiting.fetch_add(1, Relaxed);
            all = c.changed.wait(all).unwrap_or_else(|e| e.into_inner());
            c.waiting.fetch_sub(1, Relaxed);
        };
        let several = all[k].all as f64;
        g.place = k;
        drop(all);
        let t = std::time::Instant::now();
        // For tests: this card fails.
        if std::env::var("FOTARKA_GPU_BREAK").is_ok_and(|b| !b.is_empty() && c.lock()[k].name.contains(&b)) { g.card.lost = true }
        let r = { let _first = First::new(); catch_unwind(AssertUnwindSafe(|| f(&mut g))).ok().flatten() };
        let took = t.elapsed().as_secs_f64() / several / (pixels.max(1) as f64 / 1e6);
        let mut all = c.lock();
        let o = &mut all[k];
        // Other programs may need the memory of the card: then there is one photo less on it, and this one tries again.
        let again = g.full && o.all > 1 && !g.lost();
        if g.lost() { o.all = 0; o.free.clear() } else if again { g.close(); o.all -= 1; o.shares.store(o.all, Relaxed) } else if o.all > 0 { o.free.push(g) }
        if r.is_some() { o.done += (what != 2) as usize; o.pace[what] = if o.pace[what] == 0.0 { took } else { (o.pace[what] * 3.0 + took) / 4.0 } }
        drop(all);
        c.changed.notify_all();
        if r.is_some() { return r }
        if !again { tried.push(k) } // another card may have more memory, or still work
    }
}

/// Videos of which a card did at least a part.
static VIDEOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// This video counts for the card that did most of its groups.
pub fn did_video(name: &str, groups: &[usize]) {
    let Some(k) = (0..groups.len()).rev().max_by_key(|k| groups[*k]).filter(|k| groups[*k] > 0) else { return };
    VIDEOS.lock().unwrap_or_else(|e| e.into_inner()).push(name.to_string());
    if let Some(c) = CARDS.get() { if let Some(o) = c.lock().get_mut(k) { o.done += 1 } }
}
pub fn has_done(name: &str) -> bool { VIDEOS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|n| n == name) }

/// What every card has done so far.
pub fn done() -> Vec<(String, usize)> { CARDS.get().map_or(Vec::new(), |c| c.lock().iter().map(|o| (o.name.clone(), o.done)).collect()) }

/// The names of the cards that are used and work.
pub fn names() -> Vec<String> {
    let c = cards();
    let mut all = c.lock();
    while all.iter().any(|o| o.opening) { all = c.changed.wait(all).unwrap_or_else(|e| e.into_inner()) }
    all.iter().filter(|o| o.all > 0).map(|o| o.name.clone()).collect()
}

/// Every card of this computer that can do the work, the best one first, and if it is a part of the processor.
pub fn every() -> Vec<(String, bool)> {
    let all = vk::cards();
    std::thread::scope(|s| {
        let all: Vec<_> = all.into_iter().map(|c| s.spawn(move || Gpu::ready(&c.name, &Default::default(), READY).map(|_| (c.name.clone(), c.shared())))).collect();
        all.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
    })
}

impl Gpu {
    /// The processor and the card must restore a small picture that is made here.
    fn test(&mut self) -> bool {
        self.videos = catch_unwind(AssertUnwindSafe(|| self.test_tides())).unwrap_or(false) || self.card.lost;
        let (w, h) = (322, 290);
        let mut r = 1u32;
        let mut px: Vec<u16> = (0..w * h).map(|i| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            let (x, y) = (i % w, i / w);
            if x > 250 && y > 200 { 4095 } else { (300 + x * 5 + y * 3 + (x & 1) * 200 + (r >> 20) as usize % (20 + x / 4) + if x % 50 < 3 { 900 } else { 0 }) as u16 }
        }).collect();
        let Some((m, ends, states, words)) = self.encode(&px, w, h, 4095, false) else { return false };
        let Some(err) = self.errors(&m) else { return false };
        self.decode(&m, &ends, &states, &words).is_some_and(|p| p == px) && decode(&m, &ends, &states, &words).is_some_and(|p| p == px) && check(&m, &ends, &states, &words, &mut px, Some(err))
    }
}
