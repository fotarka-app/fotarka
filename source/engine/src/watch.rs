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

#[derive(Clone, Copy, Default)]
struct Point { real: [f32; 3], guess: [f32; 3], one: [f32; 2], bits: f32 }

pub struct Look { x: u32, y: u32, guess: f32, spread: f32, real: f32, bits: f32, weights: [f32; NEAR], values: [f32; NEAR] }

pub struct Strip {
    begun: Instant,
    width: usize,
    points: Vec<Point>,
    times: Vec<u32>, // microseconds, for every row of points
    looks: Vec<Look>,
}

impl Strip {
    pub fn new(begun: Instant, width: usize, rows: usize) -> Self {
        let n = rows.div_ceil(CELL);
        Strip { begun, width: width / CELL, points: vec![Point::default(); width / CELL * n], times: vec![0; n], looks: Vec::new() }
    }
    #[inline(always)]
    pub fn pixel(&mut self, x: usize, y: usize, guess: f32, real: f32) {
        if x / CELL >= self.width { return }
        let p = &mut self.points[y / CELL * self.width + x / CELL];
        let (colour, share) = [(0, 0.25), (1, 0.125), (1, 0.125), (2, 0.25)][(y & 1) * 2 + (x & 1)];
        p.real[colour] += real * share;
        p.guess[colour] += guess * share;
        if y % CELL == 0 && x % CELL == 1 { p.one = [real, guess] }
    }
    #[inline(always)]
    pub fn cost(&mut self, x: usize, y: usize, bits: f64) {
        if x / CELL < self.width { self.points[y / CELL * self.width + x / CELL].bits += bits as f32 }
    }
    pub fn row_done(&mut self, y: usize) {
        self.times[y / CELL] = self.begun.elapsed().as_micros() as u32;
    }
    #[inline(always)]
    pub fn wants(&self, x: usize, y: usize) -> bool {
        let step = (self.width * CELL / COLUMNS) & !1;
        y >= 4 && (y & !1) % ROWS == 4 && step > 0 && x >= 6 && (x & !1) % step == step / 2 & !1 && (x & 1) == (x / step & 1) && (y & 1) == (x / step / 2 & 1)
    }
    pub fn look(&mut self, x: usize, y: usize, guess: f32, spread: f32, real: f32, bits: f64, weights: [f32; NEAR], values: [f32; NEAR]) {
        self.looks.push(Look { x: x as u32, y: y as u32, guess, spread, real, bits: bits as f32, weights, values });
    }
}

/// The recording as one file for the window.
pub fn finish(strips: Vec<Strip>, rows: usize, turn: u32, values: &[u16]) -> Vec<u8> {
    let points: Vec<&Point> = strips.iter().flat_map(|s| &s.points).collect();
    // Colours for the screen: from the darkest to the brightest parts, with the average of the photo in grey.
    let mut range: Vec<(f32, f32)> = (0..3).map(|c| {
        let mut v: Vec<f32> = points.iter().step_by(37).map(|p| p.real[c]).collect();
        if v.is_empty() { return (0.0, 1.0) }
        v.sort_by(f32::total_cmp);
        let (a, b) = (v[v.len() / 500], v[v.len() - 1 - v.len() / 200]);
        (a, (b - a).max(1.0))
    }).collect();
    let mean = |c: usize| points.iter().map(|p| p.real[c] as f64).sum::<f64>() as f32 / points.len().max(1) as f32 - range[c].0;
    let (green, scale) = (mean(1).max(1.0), range[1].1);
    let gains: Vec<f32> = (0..3).map(|c| (mean(c) / green).clamp(0.1, 4.0) * scale).collect();
    for c in 0..3 { range[c].1 = gains[c] }
    let show = |c: usize, v: f32| ((v - range[c].0) / range[c].1).clamp(0.0, 1.0).powf(0.42) * 255.0;
    let looks: usize = strips.iter().map(|s| s.looks.len()).sum();
    let width = strips.first().map_or(0, |s| s.width);
    let down = points.len() / width.max(1);
    let mut starts: Vec<usize> = (0..strips.len()).map(|k| k * rows.div_ceil(CELL)).collect();
    starts.push(down);
    let mut out = start(0, width, down, &starts, turn, looks, NEAR, CELL);
    PLACES.iter().for_each(|p| out.extend_from_slice(&[p.0 as u8, p.1 as u8]));
    strips.iter().flat_map(|s| &s.times).for_each(|t| out.extend_from_slice(&t.to_le_bytes()));
    points.iter().for_each(|p| out.extend((0..3).map(|c| show(c, p.real[c]) as u8)));
    points.iter().for_each(|p| out.extend((0..3).map(|c| show(c, p.guess[c]) as u8)));
    out.extend(points.iter().map(|p| (128.0 + 6.0 * (show(1, p.one[0]) - show(1, p.one[1]))).clamp(0.0, 255.0) as u8));
    out.extend(points.iter().map(|p| (p.bits * 16.0 / (CELL * CELL) as f32).clamp(0.0, 255.0) as u8));
    let value = |v: f32| {
        let i = v.max(0.0).min(values.len() as f32 - 1.0);
        let (a, b) = (values[i as usize] as f32, values[(i as usize + 1).min(values.len() - 1)] as f32);
        a + (b - a) * i.fract()
    };
    for (k, s) in strips.iter().enumerate() {
        for l in &s.looks {
            for v in [k as u32, l.x, l.y + (k * rows) as u32] { out.extend_from_slice(&v.to_le_bytes()) }
            for v in [value(l.guess), l.spread, value(l.real), l.bits] { out.extend_from_slice(&v.to_le_bytes()) }
            l.weights.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
            l.values.iter().for_each(|v| out.extend_from_slice(&value(*v).to_le_bytes()));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn start(kind: u32, width: usize, down: usize, starts: &[usize], turn: u32, looks: usize, near: usize, cell: usize) -> Vec<u8> {
    let mut out = b"ARWTRC2\0".to_vec();
    for v in [kind as usize, width, down, starts.len() - 1, turn as usize, looks, near, cell].iter().chain(starts) { out.extend_from_slice(&(*v as u32).to_le_bytes()) }
    out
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
}
/// The file that this thread works on, for the title of the window.
pub fn name() -> String { NAME.with(|n| n.borrow().clone()) }
pub fn set_name(n: &str) { NAME.with(|v| *v.borrow_mut() = n.to_string()) }

/// The right to make the next recording. Without a result it goes back.
pub struct Claim { to: PathBuf, name: String, seen: Mutex<Vec<(usize, Box<Sheet>)>> }
pub fn claim() -> Option<Claim> {
    if !WANTED.load(SeqCst) { return None }
    let mut s = SLOT.lock().unwrap();
    if s.as_ref()?.exists() && !once() { return None }
    s.take().map(|to| Claim { to, name: name(), seen: Mutex::new(Vec::new()) })
}
impl Drop for Claim { fn drop(&mut self) { let mut s = SLOT.lock().unwrap(); if WANTED.load(SeqCst) && s.is_none() { *s = Some(std::mem::take(&mut self.to)) } } }
impl Claim {
    /// Does a part of the work and records it.
    pub fn run<R>(&self, k: usize, sheet: Sheet, f: impl FnOnce() -> R) -> R {
        begin(sheet);
        let r = f();
        self.end(k);
        r
    }
    pub fn end(&self, k: usize) { ON.set(false); if let Some(s) = NOW.take() { self.seen.lock().unwrap().push((k, s)) } }
    /// Gives the recording to the window.
    pub fn show(self, how: How) {
        let mut seen = std::mem::take(&mut *self.seen.lock().unwrap());
        seen.sort_by_key(|s| s.0);
        let sheets: Vec<Sheet> = seen.into_iter().map(|s| *s.1).collect();
        if !sheets.is_empty() { self.save(&together(&sheets, how)) }
    }
    pub fn save(self, data: &[u8]) {
        let tmp = self.to.with_extension("part");
        let ok = std::fs::write(&tmp, [data, self.name.as_bytes()].concat()).and_then(|_| std::fs::rename(&tmp, &self.to)).is_ok();
        if !ok { let _ = std::fs::remove_file(&tmp); }
        if once() { std::process::exit(!ok as i32) }
    }
}

/// How the numbers become colours. `yuv`: brightness and two colours around zero. `stretch`: from the darkest to the brightest.
#[derive(Clone, Copy, Default)]
pub struct How { pub yuv: bool, pub stretch: bool, pub swap: bool, pub grey: bool, pub gain: f32, pub turn: u32 }

struct Seen { x: u32, y: u32, guess: f32, real: f32, bits: f32, weights: [f32; 9], values: [f32; 9] }
/// A part of a picture: what every cell is, what was expected, and the space it takes.
pub struct Sheet { kind: u32, begun: Instant, cell: usize, w: usize, h: usize, real: Vec<[f32; 3]>, guess: Vec<[f32; 3]>, one: Vec<[f32; 2]>, bits: Vec<f32>, times: Vec<u32>, looks: Vec<Seen>, places: &'static [(i8, i8)], packed: bool, size: (usize, usize) }
impl Sheet {
    /// `cell`: how many pixels wide and high a cell is.
    pub fn new(kind: u32, begun: Instant, cell: usize, width: usize, rows: usize) -> Self {
        let (w, h) = (width.div_ceil(cell), rows.div_ceil(cell));
        Sheet { kind, begun, cell, w, h, real: vec![[0.0; 3]; w * h], guess: vec![[0.0; 3]; w * h], one: vec![[0.0; 2]; w * h], bits: vec![0.0; w * h], times: vec![0; h], looks: Vec::new(), places: &[], packed: false, size: (width, rows) }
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
pub fn look(x: usize, y: usize, guess: f32, real: f32, bits: f64, places: &'static [(i8, i8)], weights: &[f32], values: &[f32]) {
    with(|s| {
        s.places = places;
        let nine = |v: &[f32]| std::array::from_fn(|k| v.get(k).copied().unwrap_or(0.0));
        s.looks.push(Seen { x: x as u32, y: y as u32, guess, real, bits: bits as f32, weights: nine(weights), values: nine(values) })
    })
}

fn together(all: &[Sheet], how: How) -> Vec<u8> {
    let (w, first) = (all[0].w, &all[0]);
    let how = if first.packed { How { yuv: true, turn: how.turn | 512, ..how } } else { how };
    let near = all.iter().map(|s| s.places).find(|p| !p.is_empty()).unwrap_or(&[]);
    let mut starts = vec![0];
    for s in all { starts.push(starts.last().unwrap() + s.h) }
    let down = *starts.last().unwrap();
    let real: Vec<&[f32; 3]> = all.iter().flat_map(|s| &s.real).collect();
    // Brightness for the screen.
    let (low, scale) = if how.stretch {
        let mut v: Vec<f32> = real.iter().step_by(1 + real.len() / 100_000).flat_map(|p| if how.yuv { vec![p[0]] } else { p.to_vec() }).collect();
        v.sort_by(f32::total_cmp);
        let (a, b) = (v[v.len() / 200], v[v.len() - 1 - v.len() / 50]);
        (a, 255.0 / (b - a).max(1e-3))
    } else { (0.0, 1.0) };
    // Only brightness was recorded.
    let how = How { grey: !how.yuv && first.kind == PICTURE && real.iter().all(|p| p[1] == 0.0 && p[2] == 0.0), ..how };
    let bright = |v: f32| (v - low) * scale;
    // Colours of a camera without its white balance: on average, a picture is grey.
    let mean = |k: usize| if first.kind == RED { let mut v: Vec<f32> = real.iter().map(|p| p[k]).collect(); v.sort_by(f32::total_cmp); v[v.len() / 2] } else { 0.0 };
    let (mu, mv) = (mean(1), mean(2));
    let colours = |p: &[f32; 3]| -> [u8; 3] {
        let c = if how.grey { [bright(p[0]); 3] } else if how.yuv { let (y, u, v) = (bright(p[0]), (p[1] - mu) * scale, (p[2] - mv) * scale); [y + 1.402 * v, y - 0.344 * u - 0.714 * v, y + 1.772 * u] } else { p.map(bright) };
        let c = c.map(|v| v.clamp(0.0, 255.0) as u8);
        if how.swap { [c[2], c[1], c[0]] } else { c }
    };
    let bits: Vec<f32> = all.iter().flat_map(|s| s.bits.iter().copied()).collect();
    let mut sorted: Vec<f32> = bits.iter().copied().step_by(1 + bits.len() / 100_000).collect();
    sorted.sort_by(f32::total_cmp);
    let most = sorted[sorted.len() - 1 - sorted.len() / 50].max(0.05);
    let looks: usize = all.iter().map(|s| s.looks.len()).sum();
    let mut out = start(first.kind, w, down, &starts, how.turn, looks, near.len(), first.cell);
    near.iter().for_each(|p| out.extend_from_slice(&[p.0 as u8, p.1 as u8]));
    all.iter().flat_map(|s| &s.times).for_each(|t| out.extend_from_slice(&t.to_le_bytes()));
    real.iter().for_each(|p| out.extend(colours(p)));
    all.iter().flat_map(|s| &s.guess).for_each(|p| out.extend(colours(p)));
    out.extend(all.iter().flat_map(|s| &s.one).map(|p| (128.0 + how.gain * scale * (p[0] - p[1])).clamp(0.0, 255.0) as u8));
    out.extend(bits.iter().map(|b| (b / most).max(0.0).sqrt().min(1.0).mul_add(250.0, 0.0) as u8));
    for (k, s) in all.iter().enumerate() {
        for l in &s.looks {
            for v in [k as u32, l.x, l.y + (starts[k] * s.cell) as u32] { out.extend_from_slice(&v.to_le_bytes()) }
            let light = |v: f32| if how.stretch { bright(v) } else { v };
            for v in [light(l.guess), 0.0, light(l.real), l.bits] { out.extend_from_slice(&v.to_le_bytes()) }
            for v in l.weights[..near.len()].iter().copied().chain(l.values[..near.len()].iter().map(|v| light(*v))) { out.extend_from_slice(&v.to_le_bytes()) }
        }
    }
    out
}

/// A colour for a movement: the direction gives the colour, the speed how strong it is. `light` is 0 to 255.
pub fn tint(light: f32, x: f32, y: f32) -> [f32; 3] {
    let speed = ((x * x + y * y).sqrt() / 24.0).min(1.0).sqrt();
    let a = y.atan2(x);
    std::array::from_fn(|k| { let c = 0.5 + 0.5 * (a + k as f32 * 2.0943951).cos(); (light * 0.95 + 26.0) * (1.0 - speed) + (60.0 + 0.9 * light) * speed * c * 1.6 })
}
