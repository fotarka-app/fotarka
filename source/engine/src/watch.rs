//! Records what the models really do, so that the window can show it. It never changes the result.
use std::{cell::{Cell, RefCell}, path::PathBuf, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex}, time::Instant};

pub const CELL: usize = 4;      // pixels per side of a point in the pictures
pub const NEAR: usize = 27;     // pixels that a prediction is made from
const COLUMNS: usize = 32;      // looks at the neighbours, per row of looks
const ROWS: usize = 16;

/// Position of those pixels: rows up, columns to the right.
pub const PLACES: [(i8, i8); NEAR] = [(0, -2), (0, -4), (2, -2), (2, 2), (4, 0), (2, 4), (2, -4), (0, -1), (2, -1), (2, 1), (1, 0), (1, 2), (3, 0), (1, -1),
    (1, 1), (3, -1), (4, -2), (4, 2), (0, -6), (1, -4), (1, 4), (1, -3), (1, 3), (0, -3), (2, 0), (1, -2), (3, 1)];

/// How much each pixel counts, from the weights of the differences that the model works with.
pub fn influence(w: &[f32; 24]) -> [f32; NEAR] {
    let mut r = [0f32; NEAR];
    r[..24].copy_from_slice(w);
    let sum = |k: &[usize]| k.iter().map(|&k| w[k]).sum::<f32>();
    let rest = 0.5 * (1.0 - sum(&[0, 1, 2, 3, 4, 5, 6, 16, 17, 18]));
    r[0] += rest;
    r[24] += rest;
    for (used, mean) in [(&[7usize, 8, 9, 23][..], [7usize, 8, 9, 23]), (&[10, 11, 12, 19, 20][..], [10, 25, 11, 12]), (&[13, 14, 15, 21, 22][..], [13, 14, 15, 26])] {
        let s = sum(used) * 0.25;
        for k in mean { r[k] -= s }
    }
    r
}

/// The pixels that count for a sensor with the X-Trans pattern: all near ones, whatever their colour.
pub const AROUND: [(i8, i8); 24] = [(0, -1), (0, -2), (0, -3), (1, -3), (1, -2), (1, -1), (1, 0), (1, 1), (1, 2), (1, 3), (2, -2), (2, -1), (2, 0), (2, 1), (2, 2),
    (3, -1), (3, 0), (3, 1), (0, -6), (6, -2), (6, 2), (4, 0), (0, -4), (6, 0)];
/// The same as `influence` for those.
pub fn influence_around(w: &[f32; 24]) -> [f32; 24] {
    let mut r = *w;
    let rest = 0.5 * (1.0 - w[..23].iter().sum::<f32>() + 0.25 * w[23]);
    r[18] += rest;
    r[23] = rest;
    r
}

#[derive(Clone, Copy, Default)]
struct Point { real: [f32; 3], guess: [f32; 3], one: [f32; 2], bits: f32 }

/// How one place was predicted, with what is around it (rows up, columns right), what that counts, and what it is.
struct Look { x: u32, y: u32, guess: f32, spread: f32, real: f32, bits: f32, places: Vec<(i8, i8)>, weights: Vec<f32>, values: Vec<f32> }

/// Which colour every pixel has: 0 red, 1 green, 2 blue, 3 unknown. It repeats every 2 or every 6 pixels.
#[derive(Clone, Copy)]
pub struct Sensor { side: usize, colours: [u8; 36], share: [f32; 3], green: (usize, usize) }
impl Sensor {
    pub const BAYER: Sensor = Sensor { side: 2, colours: { let mut c = [0; 36]; c[1] = 1; c[2] = 1; c[3] = 2; c }, share: [0.25, 0.125, 0.25], green: (1, 0) };
    pub fn xtrans(colours: Option<[u8; 36]>) -> Sensor {
        let colours = colours.filter(|c| (0..3).all(|k| c.contains(&k)) && c.iter().all(|k| *k < 3)).unwrap_or([3; 36]);
        let share = |k: u8| 1.0 / (colours.iter().filter(|c| **c == k || **c == 3).count() as f32).max(1.0);
        let green = colours.iter().position(|c| *c == 1).unwrap_or(0);
        Sensor { side: 6, colours, share: [share(0), share(1), share(2)], green: (green % 6, green / 6) }
    }
    /// How many pixels wide a point of the pictures is.
    fn cell(&self) -> usize { if self.side == 6 { 6 } else { CELL } }
}

pub struct Strip {
    begun: Instant,
    width: usize,
    sensor: Sensor,
    cell: usize,
    points: Vec<Point>,
    times: Vec<u32>, // microseconds, for every row of points
    looks: Vec<Look>,
}

impl Strip {
    pub fn new(begun: Instant, width: usize, rows: usize, sensor: Sensor) -> Self {
        let cell = sensor.cell();
        let n = rows.div_ceil(cell);
        Strip { begun, width: width / cell, sensor, cell, points: vec![Point::default(); width / cell * n], times: vec![0; n], looks: Vec::new() }
    }
    #[inline(always)]
    pub fn pixel(&mut self, x: usize, y: usize, guess: f32, real: f32) {
        let (c, s) = (self.cell, &self.sensor);
        if x / c >= self.width { return }
        let p = &mut self.points[y / c * self.width + x / c];
        match s.colours[y % s.side * s.side + x % s.side] as usize {
            3 => for k in 0..3 { p.real[k] += real * s.share[k]; p.guess[k] += guess * s.share[k] },
            k => { p.real[k] += real * s.share[k]; p.guess[k] += guess * s.share[k] }
        }
        if (x % c, y % c) == s.green { p.one = [real, guess] }
    }
    #[inline(always)]
    pub fn cost(&mut self, x: usize, y: usize, bits: f64) {
        if x / self.cell < self.width { self.points[y / self.cell * self.width + x / self.cell].bits += bits as f32 }
    }
    pub fn row_done(&mut self, y: usize) {
        self.times[y / self.cell] = self.begun.elapsed().as_micros() as u32;
    }
    #[inline(always)]
    pub fn wants(&self, x: usize, y: usize) -> bool {
        let step = (self.width * self.cell / COLUMNS) & !1;
        y >= 4 && (y & !1) % ROWS == 4 && step > 0 && x >= 6 && (x & !1) % step == step / 2 & !1 && (x & 1) == (x / step & 1) && (y & 1) == (x / step / 2 & 1)
    }
    pub fn look(&mut self, x: usize, y: usize, guess: f32, spread: f32, real: f32, bits: f64, places: &[(i8, i8)], weights: &[f32], values: &[f32]) {
        self.looks.push(Look { x: x as u32, y: y as u32, guess, spread, real, bits: bits as f32, places: places.to_vec(), weights: weights.to_vec(), values: values.to_vec() });
    }
}

/// Colours of a sensor for the screen: from the darkest to the brightest parts, with the average of the photo in grey.
struct Tone([(f32, f32); 3]);
impl Tone {
    fn new<'a>(points: impl Iterator<Item = &'a [f32; 3]> + Clone) -> Tone {
        let mut range: [(f32, f32); 3] = std::array::from_fn(|c| {
            let mut v: Vec<f32> = points.clone().step_by(37).map(|p| p[c]).collect();
            if v.is_empty() { return (0.0, 1.0) }
            v.sort_by(f32::total_cmp);
            let (a, b) = (v[v.len() / 500], v[v.len() - 1 - v.len() / 200]);
            (a, (b - a).max(1.0))
        });
        let count = points.clone().count().max(1) as f32;
        let mean: [f32; 3] = std::array::from_fn(|c| points.clone().map(|p| p[c] as f64).sum::<f64>() as f32 / count - range[c].0);
        let (green, scale) = (mean[1].max(1.0), range[1].1);
        for c in 0..3 { range[c].1 = (mean[c] / green).clamp(0.1, 4.0) * scale }
        Tone(range)
    }
    fn show(&self, c: usize, v: f32) -> f32 { ((v - self.0[c].0) / self.0[c].1).clamp(0.0, 1.0).powf(0.42) * 255.0 }
    fn all(&self, p: &[f32; 3]) -> [u8; 3] { std::array::from_fn(|c| self.show(c, p[c]) as u8) }
}

/// In which order the points of a picture were worked on.
pub const ROWWISE: u32 = 0;
/// First few points, far from each other, then those between them: every time is for four times as many.
pub const COARSE: u32 = 1;
/// First every second block, then the others.
pub const BOARD: u32 = 2;

/// All that the window gets.
struct Trace { kind: u32, w: usize, h: usize, starts: Vec<usize>, turn: u32, cell: usize, order: u32, times: Vec<u32>, real: Vec<[u8; 3]>, guess: Vec<[u8; 3]>, error: Vec<u8>, bits: Vec<u8>, looks: Vec<(u32, Look)>, about: About }
/// The method, the graphics card (or nothing), the bytes before and after, and why a file stays as it is.
#[derive(Default)]
struct About { method: &'static str, device: String, was: u64, now: u64, why: String }
impl Trace {
    fn write(&self) -> Vec<u8> {
        let mut out = b"ARWTRC3\0".to_vec();
        for v in [self.kind as usize, self.w, self.h, self.starts.len() - 1, self.turn as usize, self.looks.len(), self.cell, self.order as usize, self.times.len()].iter().chain(&self.starts) { out.extend_from_slice(&(*v as u32).to_le_bytes()) }
        self.times.iter().for_each(|t| out.extend_from_slice(&t.to_le_bytes()));
        self.real.iter().chain(&self.guess).for_each(|p| out.extend_from_slice(p));
        out.extend_from_slice(&self.error);
        out.extend_from_slice(&self.bits);
        for (k, l) in &self.looks {
            for v in [*k, l.x, l.y, l.places.len() as u32] { out.extend_from_slice(&v.to_le_bytes()) }
            for v in [l.guess, l.spread, l.real, l.bits] { out.extend_from_slice(&v.to_le_bytes()) }
            l.places.iter().for_each(|p| out.extend_from_slice(&[p.0 as u8, p.1 as u8]));
            l.weights.iter().chain(&l.values).for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        }
        // (The name of the file comes behind it.)
        let a = &self.about;
        out.extend_from_slice([a.method, &a.device, &a.was.to_string(), &a.now.to_string(), &a.why].map(|t| t.replace(['\n', '\r'], " ")).join("\n").as_bytes());
        out.push(b'\n');
        out
    }
}

/// What somebody else than this thread did, for the recording: the graphics card, and how long it took.
pub fn paced<R>(device: String, seconds: f32, f: impl FnOnce() -> R) -> R { PACE.set(Some((device, seconds))); let r = f(); PACE.set(None); r }
pub fn pace() -> Option<(String, f32)> { PACE.with(|p| p.borrow().clone()) }

/// The recording as one file for the window. `was`: the bytes that the pixels took.
pub fn finish(strips: Vec<Strip>, rows: usize, turn: u32, values: &[u16], was: usize) -> Vec<u8> {
    let points: Vec<&Point> = strips.iter().flat_map(|s| &s.points).collect();
    let tone = Tone::new(points.iter().map(|p| &p.real));
    let (width, cell) = strips.first().map_or((0, CELL), |s| (s.width, s.cell));
    let down = points.len() / width.max(1);
    let mut starts: Vec<usize> = (0..strips.len()).map(|k| k * rows.div_ceil(cell)).collect();
    starts.push(down);
    let green = |p: &Point| 128.0 + 6.0 * (tone.show(1, p.one[0]) - tone.show(1, p.one[1]));
    let (real, guess) = (points.iter().map(|p| tone.all(&p.real)).collect(), points.iter().map(|p| tone.all(&p.guess)).collect());
    let error = points.iter().map(|p| green(p).clamp(0.0, 255.0) as u8).collect();
    let bits = points.iter().map(|p| (p.bits * 16.0 / (cell * cell) as f32).clamp(0.0, 255.0) as u8).collect();
    let now = points.iter().map(|p| p.bits as f64).sum::<f64>() / 8.0;
    let times = strips.iter().flat_map(|s| s.times.iter().copied()).collect();
    let looks = strips.into_iter().enumerate().flat_map(|(k, s)| s.looks.into_iter().map(move |mut l| { l.y += (k * rows) as u32; named(&mut l, values); (k as u32, l) })).collect();
    Trace { kind: 0, w: width, h: down, starts, turn, cell, order: ROWWISE, times, real, guess, error, bits, looks, about: About { was: was as u64, now: now as u64, ..Default::default() } }.write()
}
/// The model worked with the numbers of the values.
fn named(l: &mut Look, values: &[u16]) {
    if values.is_empty() { return }
    let value = |v: f32| {
        let i = v.max(0.0).min(values.len() as f32 - 1.0);
        let (a, b) = (values[i as usize] as f32, values[(i as usize + 1).min(values.len() - 1)] as f32);
        a + (b - a) * i.fract()
    };
    (l.guess, l.real) = (value(l.guess), value(l.real));
    l.values.iter_mut().for_each(|v| *v = value(*v));
}

/// A photo that was packed from coarse to fine: many pixels at once.
pub struct Passes { width: usize, down: usize, points: Vec<Point>, looks: Vec<(u32, Look)> }
/// Some rows of it, for one thread.
pub struct Rows<'a> { width: usize, from: usize, points: &'a mut [Point], looks: Vec<(u32, Look)> }
impl Passes {
    pub fn new(width: usize, height: usize) -> Self { let (w, h) = (width / CELL, height.div_ceil(CELL)); Passes { width: w, down: h, points: vec![Point::default(); w * h], looks: Vec::new() } }
    /// All rows for `f`, in parts. It gets the pixel rows of its part too.
    pub fn each(&mut self, height: usize, f: impl Fn(&mut Rows, std::ops::Range<usize>) + Sync) {
        let (width, f) = (self.width, &f);
        let n = self.down.div_ceil(crate::pool::limit().max(1) * 4).max(1);
        let looks = crate::pool::parallel(self.points.chunks_mut(n * width).enumerate().map(|(k, points)| move || {
            let mut r = Rows { width, from: k * n * CELL, points, looks: Vec::new() };
            f(&mut r, k * n * CELL..((k + 1) * n * CELL).min(height));
            r.looks
        }).collect());
        self.looks.extend(looks.into_iter().flatten());
    }
    pub fn finish(self, seconds: f32, device: String, turn: u32, values: &[u16], was: usize) -> Vec<u8> {
        let tone = Tone::new(self.points.iter().map(|p| &p.real));
        // Five rounds. After each there are four times as many pixels: at first one of 32 x 32, in the end all.
        let times = (0..5).map(|k| ((seconds * 1e6 / 4f32.powi(4 - k)) as u32).max(1 + k as u32)).collect();
        let now = self.points.iter().map(|p| p.bits as f64).sum::<f64>() / 8.0;
        let mut looks = self.looks;
        looks.iter_mut().for_each(|l| named(&mut l.1, values));
        Trace {
            kind: 0, w: self.width, h: self.down, starts: vec![0, self.down], turn, cell: CELL, order: COARSE, times, looks,
            real: self.points.iter().map(|p| tone.all(&p.real)).collect(), guess: self.points.iter().map(|p| tone.all(&p.guess)).collect(),
            error: self.points.iter().map(|p| (128.0 + 6.0 * (tone.show(1, p.one[0]) - tone.show(1, p.one[1]))).clamp(0.0, 255.0) as u8).collect(),
            bits: self.points.iter().map(|p| p.bits.clamp(0.0, 255.0) as u8).collect(),
            about: About { method: "card", device, was: was as u64, now: now as u64, ..Default::default() },
        }.write()
    }
}
impl Rows<'_> {
    #[inline(always)]
    pub fn pixel(&mut self, x: usize, y: usize, guess: f32, real: f32, bits: f32) {
        if x / CELL >= self.width { return }
        let p = &mut self.points[(y - self.from) / CELL * self.width + x / CELL];
        let (colour, share) = [(0, 0.25), (1, 0.125), (1, 0.125), (2, 0.25)][(y & 1) * 2 + (x & 1)];
        p.real[colour] += real * share;
        p.guess[colour] += guess * share;
        if y % CELL == 0 && x % CELL == 1 { p.one = [real, guess] }
        p.bits += bits;
    }
    /// `round`: 0 to 4, from coarse to fine.
    #[allow(clippy::too_many_arguments)]
    pub fn look(&mut self, round: u32, x: usize, y: usize, guess: f32, spread: f32, real: f32, bits: f32, places: Vec<(i8, i8)>, weights: Vec<f32>, values: Vec<f32>) {
        self.looks.push((round, Look { x: x as u32, y: y as u32, guess, spread, real, bits, places, weights, values }));
    }
}

// ---------------------------------------------------------------- everything that is not a RAW photo
pub const PICTURE: u32 = 1;
pub const JPEG: u32 = 2;
pub const HAP: u32 = 3;
pub const PRORES: u32 = 4;
pub const RED: u32 = 5;
pub const AVC: u32 = 6;
pub const HEVC: u32 = 7;
pub const PRORES_RAW: u32 = 8;
/// Any kind of bytes.
pub const BYTES: u32 = 9;
/// A RAW photo that the camera has packed with wavelets: the smallest of the pictures in it, and the space of all.
pub const WAVELET: u32 = 10;

/// Where the window wants the next recording. It removes the file when it has read it.
static SLOT: Mutex<Option<PathBuf>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
static ONCE: AtomicBool = AtomicBool::new(false);
/// The first frame of a video that is worth showing: the ones at the start have little before them.
pub static EARLY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);
/// From now on, recordings go there. `once`: the program ends after the first one.
pub fn aim(to: Option<PathBuf>, once: bool) { let mut s = SLOT.lock().unwrap(); WANTED.store(to.is_some(), SeqCst); ONCE.store(once, SeqCst); *s = to }
pub fn once() -> bool { ONCE.load(SeqCst) }
/// Is the window waiting for a recording?
pub fn wanted() -> bool { WANTED.load(SeqCst) && SLOT.lock().unwrap().as_ref().is_some_and(|p| !p.exists()) }

thread_local! {
    static NAME: RefCell<String> = const { RefCell::new(String::new()) };
    static ON: Cell<bool> = const { Cell::new(false) };
    static NOW: RefCell<Option<Box<Sheet>>> = const { RefCell::new(None) };
    static PACE: RefCell<Option<(String, f32)>> = const { RefCell::new(None) };
    static READ: Cell<bool> = const { Cell::new(false) };
    static BYTES_NOW: RefCell<Option<Box<Bytes>>> = const { RefCell::new(None) };
}
/// The file that this thread works on, for the title of the window.
pub fn name() -> String { NAME.with(|n| n.borrow().clone()) }
pub fn set_name(n: &str) { NAME.with(|v| *v.borrow_mut() = n.to_string()) }

/// The parts of a picture, from all threads.
#[derive(Default)]
pub struct Sheets(Mutex<Vec<(usize, Box<Sheet>)>>);
impl Sheets {
    /// Does a part of the work and records it.
    pub fn run<R>(&self, k: usize, sheet: Sheet, f: impl FnOnce() -> R) -> R {
        begin(sheet);
        let r = f();
        self.end(k);
        r
    }
    pub fn end(&self, k: usize) { ON.set(false); if let Some(s) = NOW.take() { self.0.lock().unwrap().push((k, s)) } }
    /// The recording. None if there is nothing.
    pub fn finish(&self, how: How) -> Option<Vec<u8>> {
        let mut seen = std::mem::take(&mut *self.0.lock().unwrap());
        seen.sort_by_key(|s| s.0);
        let sheets: Vec<Sheet> = seen.into_iter().map(|s| *s.1).collect();
        (!sheets.is_empty()).then(|| together(sheets, how))
    }
}

/// The right to make the next recording. Without a result it goes back.
pub struct Claim { to: PathBuf, name: String, seen: Sheets }
pub fn claim() -> Option<Claim> {
    if !WANTED.load(SeqCst) { return None }
    let mut s = SLOT.lock().unwrap();
    if s.as_ref()?.exists() && !once() { return None }
    s.take().map(|to| Claim { to, name: name(), seen: Sheets::default() })
}
impl Drop for Claim { fn drop(&mut self) { let mut s = SLOT.lock().unwrap(); if WANTED.load(SeqCst) && s.is_none() { *s = Some(std::mem::take(&mut self.to)) } } }
impl Claim {
    pub fn run<R>(&self, k: usize, sheet: Sheet, f: impl FnOnce() -> R) -> R { self.seen.run(k, sheet, f) }
    pub fn end(&self, k: usize) { self.seen.end(k) }
    /// Gives the recording to the window.
    pub fn show(self, how: How) { if let Some(d) = self.seen.finish(how) { self.save(&d) } }
    /// The same for bytes. `packed`: how many they are now.
    pub fn bytes(self, seen: Bytes, d: &[u8], method: &'static str, packed: usize, why: &str) {
        let (method, why) = if packed >= d.len() && why.is_empty() { ("none", "It can't be made smaller") } else { (method, why) };
        if !d.is_empty() { self.save(&seen.finish(d, method, packed, why)) }
    }
    pub fn save(self, data: &[u8]) {
        let tmp = self.to.with_extension("part");
        let ok = std::fs::write(&tmp, [data, self.name.as_bytes()].concat()).and_then(|_| std::fs::rename(&tmp, &self.to)).is_ok();
        if !ok { let _ = std::fs::remove_file(&tmp); }
        if once() { std::process::exit(!ok as i32) }
    }
}

// ---------------------------------------------------------------- any kind of bytes
/// What was expected for every byte, and the space it took.
pub struct Bytes { begun: Instant, guess: Vec<u8>, bits: Vec<f32>, times: Vec<u32>, form: (usize, usize), looks: Vec<(usize, usize, usize)>, every: usize }
const STEP: usize = 4096; // bytes between two times
/// Does some work with `n` bytes and records it.
pub fn bytes<R>(n: usize, f: impl FnOnce() -> R) -> (R, Bytes) {
    BYTES_NOW.set(Some(Box::new(Bytes { begun: Instant::now(), guess: vec![0; n], bits: vec![0.0; n], times: Vec::new(), form: (0, 1), looks: Vec::new(), every: (n / 900).max(1) })));
    READ.set(true);
    let r = f();
    READ.set(false);
    (r, *BYTES_NOW.take().unwrap())
}
/// Are the bytes recorded that this thread works on?
#[inline(always)]
pub fn reads() -> bool { READ.get() }
fn with_bytes(f: impl FnOnce(&mut Bytes)) { BYTES_NOW.with(|n| if let Some(b) = n.borrow_mut().as_mut() { f(b) }) }
/// The data has rows of so many bytes, and pixels of so many.
pub fn shape(row: usize, step: usize) { with_bytes(|b| b.form = (row, step)) }
/// The next byte. `found`: the place where the same bytes came before (`long` of them), and what follows there.
pub fn byte(i: usize, guess: u8, bits: f32, found: usize, long: usize) {
    with_bytes(|b| {
        if i >= b.guess.len() { return }
        b.guess[i] = guess;
        b.bits[i] = bits;
        if i % STEP == STEP - 1 || i + 1 == b.guess.len() { let t = b.begun.elapsed().as_micros() as u32; b.times.push(t) }
        if i % b.every == b.every / 2 { b.looks.push((i, found, long)) }
    })
}
/// What a byte with these bits was expected to be: the costs tell which way the model leaned. A bit that took more than one was a surprise.
pub struct Bits { paid: f64, first: f64, guess: Option<u8> }
impl Bits {
    pub fn new(now: f64) -> Self { Bits { paid: now, first: now, guess: None } }
    /// `node`: the bits so far, with a one in front; `left`: how many are still to come.
    #[inline(always)]
    pub fn bit(&mut self, now: f64, bits: usize, left: u32) {
        if self.guess.is_none() && now - self.paid > 1.0 { self.guess = Some((((bits ^ 1) << left) | (1 << left >> 1)) as u8) }
        self.paid = now;
    }
    pub fn end(self, real: u8) -> (u8, f32) { (self.guess.unwrap_or(real), (self.paid - self.first) as f32) }
}

/// Windows' own method doesn't tell what it does. This finds the same kind of repeats in the data, and shares out the space that it really took.
pub fn repeats(d: &[u8], packed: usize, seconds: f32) -> Bytes {
    let n = d.len();
    let mut b = Bytes { begun: Instant::now(), guess: vec![0; n], bits: vec![0.0; n], times: Vec::new(), form: (0, 1), looks: Vec::new(), every: (n / 900).max(1) };
    let mut count = [1f32; 256];
    d.iter().for_each(|v| count[*v as usize] += 1.0);
    let cost = count.map(|c| -(c / (n as f32 + 256.0)).log2());
    let (mut last, mut then) = (vec![0u32; 1 << 18], vec![0u8; 65536]);
    let (mut i, mut from, mut long, mut before) = (0, 0, 0, 0usize);
    while i < n {
        if long > 0 && d[from] != d[i] { long = 0 }
        if i + 5 <= n {
            let h = (u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]).wrapping_mul(0x9E3779B1) ^ (d[i + 4] as u32).wrapping_mul(0x85EBCA6B)) as usize >> 14 & 0x3FFFF;
            if long == 0 {
                let at = last[h] as usize;
                if at > 0 && d[at - 1..at + 4] == d[i..i + 5] {
                    from = at - 1;
                    long = d[from..].iter().zip(&d[i..]).take(4096).take_while(|(a, b)| a == b).count();
                    b.bits[i] = 24.0;
                }
            }
            last[h] = i as u32 + 1;
        }
        if i % b.every == b.every / 2 { b.looks.push((i, from, long)) }
        if long > 0 { b.guess[i] = d[from]; b.bits[i] += 0.02; from += 1; long -= 1 } else { b.guess[i] = then[before]; b.bits[i] = cost[d[i] as usize] }
        then[before] = d[i];
        before = (before << 8 | d[i] as usize) & 0xFFFF;
        i += 1;
    }
    let scale = (packed as f64 * 8.0 / b.bits.iter().map(|v| *v as f64).sum::<f64>().max(1.0)) as f32;
    b.bits.iter_mut().for_each(|v| *v *= scale);
    b.times = (0..n.div_ceil(STEP)).map(|k| (seconds as f64 * 1e6 * (((k + 1) * STEP).min(n)) as f64 / n as f64) as u32).collect();
    b
}

/// How bytes become a picture: so many in a line, in a point, and lines in a point.
struct Map { line: usize, along: usize, lines: usize, w: usize, h: usize, rows: bool }
impl Map {
    fn new(n: usize, form: (usize, usize)) -> Map {
        let (row, step) = (form.0, form.1.max(1));
        if row >= 16 * step && row % step == 0 && n / row >= 16 && n / row * step * 8 >= row {
            // Several parts of a long, narrow picture go beside each other.
            let (w, h) = (row / step, n / row);
            let line = if h > 4 * w { row * ((1.6 * h as f64 / w as f64).sqrt().round() as usize).max(1) } else { row };
            let k = (line / step).div_ceil(900).max((n / line).div_ceil(900)).max(1);
            return Map { line, along: k * step, lines: k, w: line.div_ceil(k * step), h: n.div_ceil(line * k), rows: true };
        }
        let along = n.div_ceil(200_000).max(1);
        let w = (((n.div_ceil(along)) as f64 * 1.6).sqrt().ceil() as usize).max(1);
        Map { line: w * along, along, lines: 1, w, h: n.div_ceil(w * along), rows: false }
    }
    fn place(&self, i: usize) -> (usize, usize) { (i % self.line / self.along, i / self.line / self.lines) }
}

impl Bytes {
    fn finish(self, d: &[u8], method: &'static str, packed: usize, why: &str) -> Vec<u8> {
        let (n, m, step) = (d.len(), Map::new(d.len(), self.form), self.form.1.max(1));
        // Of numbers with two bytes, only the higher one can be seen: it changes less.
        let calm = |p: usize| d.iter().skip(p + step).step_by(step * 7).zip(d.iter().skip(p).step_by(step * 7)).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>();
        let high = if m.rows && step == 2 { Some((calm(1) < calm(0)) as usize) } else { None };
        // Letters are blue, small numbers green, large ones orange; 0 is nearly black and 255 white.
        let colour = |v: u8| -> [f32; 3] { let k = v as f32; match v { 0 => [16.0, 18.0, 24.0], 255 => [240.0; 3], 9 | 10 | 13 | 32..=126 => [40.0 + k * 0.3, 90.0 + k * 0.6, 170.0 + k * 0.6], 1..=31 => [50.0, 130.0 + k * 2.0, 90.0], _ => [120.0 + k * 0.5, 60.0 + k * 0.35, 40.0] } };
        let mut points = vec![([0f32; 3], [0f32; 3], [0f32; 3], 0f32, 0f32, 0f32); m.w * m.h];
        for i in 0..n {
            let (x, y) = m.place(i);
            let p = &mut points[y * m.w + x];
            let (v, g) = (d[i], self.guess[i]);
            (p.3, p.4, p.5) = (p.3 + 1.0, p.4 + (v != g) as u32 as f32, p.5 + self.bits[i]);
            let at = i % m.line % step;
            if !m.rows { let (a, b) = (colour(v), colour(g)); for c in 0..3 { p.0[c] += a[c]; p.1[c] += b[c]; p.2[c] += 1.0 } }
            else if step == 3 || step == 4 { if at < 3 { p.0[at] += v as f32; p.1[at] += g as f32; p.2[at] += 1.0 } }
            else if high.is_none_or(|h| h == at) { for c in 0..3 { p.0[c] += v as f32; p.1[c] += g as f32; p.2[c] += 1.0 } }
        }
        let mean = |v: &[f32; 3], n: &[f32; 3]| std::array::from_fn(|c| (v[c] / n[c].max(1.0)) as u8);
        let last = |i: usize| self.times.get(i.min(n - 1) / STEP).or(self.times.last()).copied().unwrap_or(1).max(1);
        let looks = self.looks.iter().filter(|l| l.0 >= 8).map(|&(i, from, long)| {
            let (x, y) = m.place(i);
            let old = long > 0 && from >= 8;
            let places = (1..=8).rev().map(|k| (0, -k)).chain((0..=8).rev().map(|k| (1, -k)).take(if old { 9 } else { 0 })).collect();
            let values: Vec<f32> = d[i - 8..i].iter().chain(if old { &d[from - 8..=from] } else { &[][..] }).map(|v| *v as f32).collect();
            (0, Look { x: x as u32, y: y as u32, guess: self.guess[i] as f32, spread: 0.0, real: d[i] as f32, bits: self.bits[i], places, weights: vec![1.0; values.len()], values })
        }).collect();
        Trace {
            kind: BYTES, w: m.w, h: m.h, starts: vec![0, m.h], turn: 1, cell: 1, order: ROWWISE, times: (0..m.h).map(|y| last((y + 1) * m.line * m.lines - 1)).collect(),
            real: points.iter().map(|p| mean(&p.0, &p.2)).collect(), guess: points.iter().map(|p| mean(&p.1, &p.2)).collect(),
            error: points.iter().map(|p| (p.4 / p.3.max(1.0) * 255.0) as u8).collect(),
            bits: points.iter().map(|p| ((p.5 / p.3.max(1.0) / 8.0).min(1.0).sqrt() * 250.0) as u8).collect(),
            looks, about: About { method, was: n as u64, now: packed as u64, why: why.into(), ..Default::default() },
        }.write()
    }
}

/// How the numbers become colours. `yuv`: brightness and two colours around zero. `stretch`: from the darkest to the brightest.
/// `raw`: the light of a sensor. `was`: the bytes before. `order`: see `ROWWISE`; then `seconds` is what all of it took.
#[derive(Clone, Copy, Default)]
pub struct How { pub yuv: bool, pub stretch: bool, pub swap: bool, pub grey: bool, pub raw: bool, pub gain: f32, pub turn: u32, pub was: usize, pub order: u32, pub seconds: f32, pub method: &'static str }

/// A part of a picture: what every cell is, what was expected, and the space it takes.
pub struct Sheet { kind: u32, begun: Instant, cell: usize, w: usize, h: usize, real: Vec<[f32; 3]>, guess: Vec<[f32; 3]>, one: Vec<[f32; 2]>, bits: Vec<f32>, times: Vec<u32>, looks: Vec<Look>, packed: bool, size: (usize, usize) }
impl Sheet {
    /// `cell`: how many pixels wide and high a cell is.
    pub fn new(kind: u32, begun: Instant, cell: usize, width: usize, rows: usize) -> Self {
        let (w, h) = (width.div_ceil(cell), rows.div_ceil(cell));
        Sheet { kind, begun, cell, w, h, real: vec![[0.0; 3]; w * h], guess: vec![[0.0; 3]; w * h], one: vec![[0.0; 2]; w * h], bits: vec![0.0; w * h], times: vec![0; h], looks: Vec::new(), packed: false, size: (width, rows) }
    }
    /// Two pixels of a video together: a colour, brightness, the other colour, brightness.
    pub fn packed(mut self) -> Self { self.packed = true; self }
}
/// What a number has to be multiplied with for 0 to 255.
pub fn light(max: i32) -> f32 { let mut p = false; with(|s| p = s.packed); 255.0 / if p { (max as u32 + 1).next_power_of_two() - 1 } else { max as u32 } as f32 }
pub fn begin(s: Sheet) { NOW.set(Some(Box::new(s))); ON.set(true) }
#[inline(always)]
pub fn on() -> bool { ON.get() }
/// Work that is not part of the picture.
pub fn hidden<R>(f: impl FnOnce() -> R) -> R { let was = ON.replace(false); let r = f(); ON.set(was); r }
fn with(f: impl FnOnce(&mut Sheet)) { NOW.with(|n| if let Some(s) = n.borrow_mut().as_mut() { f(s) }) }

/// One number of a pixel. Several pixels share a cell.
pub fn pixel(x: usize, y: usize, colour: usize, real: f32, guess: f32, bits: f64) {
    with(|s| {
        let c = s.cell;
        if x / c >= s.w || y / c >= s.h { return }
        let k = y / c * s.w + x / c;
        // Cells at the edges have fewer pixels.
        let share = 1.0 / (c.min(s.size.0 - x / c * c) * c.min(s.size.1 - y / c * c)) as f32;
        let (colour, real, guess) = if s.packed { ([1, 0, 2, 3][colour & 3], if colour & 1 == 0 { real - 128.0 } else { real }, if colour & 1 == 0 { guess - 128.0 } else { guess }) } else { (colour, real, guess) };
        if colour < 3 { s.real[k][colour] += real * share; s.guess[k][colour] += guess * share }
        if x % c == 0 && y % c == 0 && colour == 0 { s.one[k] = [real, guess] }
        s.bits[k] += bits as f32 * share;
    })
}
/// The number of a block, which covers some cells.
#[allow(clippy::too_many_arguments)]
pub fn block(x: usize, y: usize, w: usize, h: usize, colour: usize, real: f32, guess: f32, bits: f64) {
    with(|s| {
        let share = bits as f32 / (w * h * s.cell * s.cell) as f32;
        for j in y..(y + h).min(s.h) { for i in x..(x + w).min(s.w) {
            let k = j * s.w + i;
            s.real[k][colour] = real;
            s.guess[k][colour] = guess;
            if colour == 0 { s.one[k] = [real, guess] }
            s.bits[k] += share;
        } }
    })
}
/// A cell with its colours, for the maps of a video.
pub fn cell(x: usize, y: usize, real: [f32; 3], guess: [f32; 3], one: [f32; 2], bits: f64) {
    with(|s| if x < s.w && y < s.h { let k = y * s.w + x; s.real[k] = real; s.guess[k] = guess; s.one[k] = one; s.bits[k] += bits as f32 / (s.cell * s.cell) as f32 })
}
/// Space for something that isn't shown itself: a part of a block, or a finer detail.
pub fn spend(x: usize, y: usize, w: usize, h: usize, bits: f64) {
    with(|s| { let share = bits as f32 / (w * h * s.cell * s.cell) as f32; for j in y..(y + h).min(s.h) { for i in x..(x + w).min(s.w) { s.bits[j * s.w + i] += share } } })
}
/// A part of a colour, where several pixels of a sensor share a cell.
pub fn light_of(x: usize, y: usize, colour: usize, share: f32, real: f32, guess: f32) {
    with(|s| if x < s.w && y < s.h { let k = y * s.w + x; s.real[k][colour] += real * share; s.guess[k][colour] += guess * share; if colour == 1 { s.one[k] = [real, guess] } })
}
/// These rows of cells are finished.
pub fn row(from: usize, to: usize) { with(|s| { let t = s.begun.elapsed().as_micros() as u32; let h = s.h; for v in &mut s.times[from.min(h)..to.min(h)] { *v = (*v).max(t) } }) }
/// This row of pixels is finished.
pub fn pixels_done(y: usize) { let mut c = 1; with(|s| c = s.cell); row(y / c, y / c + 1) }
/// Is this place shown in detail? There are about 32 x 24 of them.
pub fn wants(x: usize, y: usize) -> bool {
    let mut r = false;
    with(|s| { let (a, b) = ((s.w * s.cell / 32).max(1), (s.w * s.cell / 40).max(1)); r = x % a == a / 2 && y % b == b / 2 });
    r
}
pub fn wants_cell(x: usize, y: usize) -> bool { let mut r = false; with(|s| { let n = (s.w / 32).max(1); r = x % n == n / 2 && y % n == n / 2 }); r }
/// The same for a block of n x n cells.
pub fn wants_part(x: usize, y: usize, n: usize) -> bool { let mut r = false; with(|s| { let k = (s.w / 32).max(1); let some = |v: usize| (v + k - 1 - k / 2) / k * k + k / 2 < v + n; r = some(x) && some(y) }); r }
/// How a prediction was made: the places around it (rows up, columns right), what they count, and what they are.
#[allow(clippy::too_many_arguments)]
pub fn look(x: usize, y: usize, guess: f32, real: f32, bits: f64, places: &[(i8, i8)], weights: &[f32], values: &[f32]) {
    with(|s| {
        let cut = |v: &[f32]| (0..places.len()).map(|k| v.get(k).copied().unwrap_or(0.0)).collect();
        s.looks.push(Look { x: x as u32, y: y as u32, guess, spread: 0.0, real, bits: bits as f32, places: places.to_vec(), weights: cut(weights), values: cut(values) })
    })
}

fn together(mut all: Vec<Sheet>, how: How) -> Vec<u8> {
    let (w, kind, cell, packed) = (all[0].w, all[0].kind, all[0].cell, all[0].packed);
    let how = if packed { How { yuv: true, turn: how.turn | 512, ..how } } else { how };
    let mut starts = vec![0];
    for s in &all { starts.push(starts.last().unwrap() + s.h) }
    let down = *starts.last().unwrap();
    let mut looks = Vec::new();
    for (k, s) in all.iter_mut().enumerate() { looks.extend(std::mem::take(&mut s.looks).into_iter().map(|mut l| { l.y += (starts[k] * cell) as u32; (k as u32, l) })) }
    let real: Vec<&[f32; 3]> = all.iter().flat_map(|s| &s.real).collect();
    // Brightness for the screen.
    let (low, scale) = if how.stretch {
        let mut v: Vec<f32> = real.iter().step_by(1 + real.len() / 100_000).flat_map(|p| if how.yuv { vec![p[0]] } else { p.to_vec() }).collect();
        v.sort_by(f32::total_cmp);
        let (a, b) = (v[v.len() / 200], v[v.len() - 1 - v.len() / 50]);
        (a, 255.0 / (b - a).max(1e-3))
    } else { (0.0, 1.0) };
    // Only brightness was recorded.
    let how = How { grey: !how.yuv && kind == PICTURE && real.iter().all(|p| p[1] == 0.0 && p[2] == 0.0), ..how };
    let bright = |v: f32| (v - low) * scale;
    // Colours of a camera without its white balance: on average, a picture is grey.
    let mean = |k: usize| if kind == RED { let mut v: Vec<f32> = real.iter().map(|p| p[k]).collect(); v.sort_by(f32::total_cmp); v[v.len() / 2] } else { 0.0 };
    let (mu, mv) = (mean(1), mean(2));
    let tone = how.raw.then(|| Tone::new(real.iter().copied()));
    let colours = |p: &[f32; 3]| -> [u8; 3] {
        if let Some(t) = &tone { return t.all(p) }
        let c = if how.grey { [bright(p[0]); 3] } else if how.yuv { let (y, u, v) = (bright(p[0]), (p[1] - mu) * scale, (p[2] - mv) * scale); [y + 1.402 * v, y - 0.344 * u - 0.714 * v, y + 1.772 * u] } else { p.map(bright) };
        let c = c.map(|v| v.clamp(0.0, 255.0) as u8);
        if how.swap { [c[2], c[1], c[0]] } else { c }
    };
    let bits: Vec<f32> = all.iter().flat_map(|s| s.bits.iter().copied()).collect();
    let mut sorted: Vec<f32> = bits.iter().copied().step_by(1 + bits.len() / 100_000).collect();
    sorted.sort_by(f32::total_cmp);
    let most = sorted[sorted.len() - 1 - sorted.len() / 50].max(0.05);
    let off = |p: &[f32; 2]| match &tone { Some(t) => how.gain * (t.show(1, p[0]) - t.show(1, p[1])), None => how.gain * scale * (p[0] - p[1]) };
    if how.stretch { for (_, l) in &mut looks { (l.guess, l.real) = (bright(l.guess), bright(l.real)); l.values.iter_mut().for_each(|v| *v = bright(*v)) } }
    let mut times: Vec<u32> = all.iter().flat_map(|s| s.times.iter().copied()).collect();
    if how.order == BOARD {
        let t = (how.seconds * 1e6) as u32;
        times = vec![(t / 2).max(1), t.max(2)];
        starts = vec![0, down];
        // Which of both halves a place belongs to.
        for (k, l) in &mut looks { *k = (l.x / cell as u32 + l.y / cell as u32) & 1 }
    }
    let now = bits.iter().map(|v| *v as f64).sum::<f64>() * (cell * cell) as f64 / 8.0;
    Trace {
        kind, w, h: down, starts, turn: how.turn, cell, order: how.order, times, looks,
        guess: all.iter().flat_map(|s| &s.guess).map(colours).collect(),
        error: all.iter().flat_map(|s| &s.one).map(|p| (128.0 + off(p)).clamp(0.0, 255.0) as u8).collect(),
        bits: bits.iter().map(|b| (b / most).max(0.0).sqrt().min(1.0).mul_add(250.0, 0.0) as u8).collect(),
        real: real.iter().map(|p| colours(p)).collect(),
        about: About { method: how.method, device: pace().map_or(String::new(), |p| p.0), was: how.was as u64, now: now as u64, ..Default::default() },
    }.write()
}

/// A colour for a movement: the direction gives the colour, the speed how strong it is. `light` is 0 to 255.
pub fn tint(light: f32, x: f32, y: f32) -> [f32; 3] {
    let speed = ((x * x + y * y).sqrt() / 24.0).min(1.0).sqrt();
    let a = y.atan2(x);
    std::array::from_fn(|k| { let c = 0.5 + 0.5 * (a + k as f32 * 2.0943951).cos(); (light * 0.95 + 26.0) * (1.0 - speed) + (60.0 + 0.9 * light) * speed * c * 1.6 })
}
