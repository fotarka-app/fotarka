//! One limit for all processor work of this program, whatever number of photos is in progress. It can change at any time.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::Scope;

static STATE: Mutex<(usize, usize)> = Mutex::new((usize::MAX, 0)); // allowed, working now
/// Large files stop in the middle when this is set.
pub static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub const STOPPED: &str = "Stopped before it was finished.";

static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn paused() -> bool { PAUSED.load(std::sync::atomic::Ordering::Relaxed) }

/// Work that has begun stops at the next place where it asks `stopped`. Nothing new begins until this is called again.
pub fn pause(on: bool) {
    let _s = STATE.lock().unwrap();
    PAUSED.store(on, std::sync::atomic::Ordering::Relaxed);
    FREE.notify_all();
}

/// Long work asks this again and again. During a pause it waits here.
pub fn stopped() -> bool {
    hold();
    STOP.load(Relaxed) || END.with_borrow(|e| e.as_ref().is_some_and(|e| e.load(Relaxed)))
}

thread_local! { static END: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) }; }
/// The work of this thread also stops when this is set: only one file is given up then, not everything.
pub fn stop_with(e: &Arc<AtomicBool>) { END.set(Some(e.clone())) }

/// Waits as long as there is a pause, unless everything is stopped. Costs nothing otherwise.
pub fn hold() {
    if !paused() { return }
    let mut s = STATE.lock().unwrap();
    while paused() && !STOP.load(std::sync::atomic::Ordering::Relaxed) { s = FREE.wait(s).unwrap() }
}

static FREE: Condvar = Condvar::new();

/// Processor threads of this computer, also beyond the first 64.
pub fn processors() -> usize {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetActiveProcessorCount(group: u16) -> u32;
    }
    match unsafe { GetActiveProcessorCount(0xFFFF) } { 0 => 8, n => n as usize }
}

/// 0 means all of them.
pub fn set_limit(n: usize) {
    STATE.lock().unwrap().0 = if n == 0 { processors() } else { n };
    FREE.notify_all();
}

pub fn limit() -> usize {
    STATE.lock().unwrap().0.min(processors())
}

thread_local! { static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Is this thread at work already? Then it does everything itself, or it might wait for its own place.
pub fn inside() -> bool { INSIDE.get() }

struct Turn;
impl Drop for Turn {
    fn drop(&mut self) {
        INSIDE.set(false);
        STATE.lock().unwrap_or_else(|e| e.into_inner()).1 -= 1;
        FREE.notify_one();
    }
}

/// Waits for a free place, then does the work. Work inside of work is done at once.
pub fn work<T>(f: impl FnOnce() -> T) -> T {
    if inside() { return f() }
    let mut s = STATE.lock().unwrap();
    while s.1 >= s.0 || paused() { s = FREE.wait(s).unwrap() }
    s.1 += 1;
    drop(s);
    INSIDE.set(true);
    let _turn = Turn;
    f()
}

/// Runs the tasks side by side and returns their results in order.
pub fn parallel<T: Send, F: FnOnce() -> T + Send>(tasks: Vec<F>) -> Vec<T> {
    if inside() { return tasks.into_iter().map(|f| f()).collect() }
    std::thread::scope(|s| {
        let all: Vec<_> = tasks.into_iter().map(|f| s.spawn(move || work(f))).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

thread_local! { static METER: RefCell<Option<Arc<AtomicU64>>> = const { RefCell::new(None) }; }

thread_local! { static MADE: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) }; }

/// Packing a large file says how many of its bytes are written, and what became of them. Only to show it.
pub fn set_made(bytes: u64, packed: u64) { MADE.set((bytes, packed)) }
pub fn made() -> (u64, u64) { MADE.get() }

/// Work on a piece says that it is `n` bytes further.
pub fn tick(n: usize) { METER.with_borrow(|m| if let Some(m) = m { m.fetch_add(n as u64, Relaxed); }) }

/// A piece of a large file, in progress on a thread of its own.
pub struct Piece<T> { size: u64, rounds: u64, meter: Arc<AtomicU64>, result: Receiver<T> }

impl<T> Piece<T> {
    fn now(&self) -> u64 { (self.meter.load(Relaxed) / self.rounds).min(self.size) }
}

/// Begins with a piece of `size` bytes. `rounds`: how many times the work goes over all of its bytes.
pub fn begin<'s, T: Send + 's>(s: &'s Scope<'s, '_>, size: usize, rounds: u64, f: impl FnOnce() -> T + Send + 's) -> Piece<T> {
    let (size, meter, (tell, result)) = (size as u64, Arc::new(AtomicU64::new(0)), channel());
    let own = meter.clone();
    s.spawn(move || {
        METER.set(Some(own.clone()));
        let r = work(f);
        own.store(size * rounds, Relaxed);
        let _ = tell.send(r);
    });
    Piece { size, rounds, meter, result }
}

/// Bytes that are done in all these pieces.
pub fn ahead<T>(busy: &VecDeque<Piece<T>>) -> u64 { busy.iter().map(Piece::now).sum() }

/// The result of the first piece. `step` hears how far all of them are while this waits. None if the work failed.
pub fn first<T>(busy: &mut VecDeque<Piece<T>>, done: u64, step: &dyn Fn(u64) -> bool) -> Option<T> {
    let mut told = 0;
    loop {
        match busy.front()?.result.recv_timeout(std::time::Duration::from_millis(250)) {
            Ok(r) => { busy.pop_front(); return Some(r) }
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => { let n = done + ahead(busy); if n > told { told = n; step(n); } } // when it stops, the pieces notice that themselves
        }
    }
}
