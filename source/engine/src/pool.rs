//! One limit for all processor work of this program, whatever number of photos is in progress. It can change at any time.
use std::sync::{Condvar, Mutex};

static STATE: Mutex<(usize, usize)> = Mutex::new((usize::MAX, 0)); // allowed, working now
/// Large files stop in the middle when this is set.
pub static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub const STOPPED: &str = "Stopped before it was finished.";

static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn paused() -> bool { PAUSED.load(std::sync::atomic::Ordering::Relaxed) }

/// Work that has begun is finished, which takes a moment. Nothing new begins until this is called again.
pub fn pause(on: bool) {
    let _s = STATE.lock().unwrap();
    PAUSED.store(on, std::sync::atomic::Ordering::Relaxed);
    FREE.notify_all();
}

pub fn stopped() -> bool { STOP.load(std::sync::atomic::Ordering::Relaxed) }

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
