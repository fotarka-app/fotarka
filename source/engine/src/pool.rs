//! One limit for all processor work of this program, whatever number of photos is in progress. It can change at any time.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::Scope;

static STATE: Mutex<(usize, usize)> = Mutex::new((usize::MAX, 0)); // allowed, working now
/// Large files stop in the middle when this is set.
pub static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Only the iPhone and iPad app sets this, when the computer that receives a file restores and compares all of it before it says that it has it.
/// The slow half of the work, restoring everything once more here, is left out then. The programs for computers never do.
pub static TRUST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn trusted() -> bool { TRUST.load(std::sync::atomic::Ordering::Relaxed) }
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

pub use crate::system::processors;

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

/// For work that only waits, for a graphics card for example: meanwhile this thread's place is free for others.
pub fn away<T>(f: impl FnOnce() -> T) -> T {
    if !inside() { return f() }
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
            while s.1 >= s.0 || paused() { s = FREE.wait(s).unwrap_or_else(|e| e.into_inner()) }
            s.1 += 1;
            INSIDE.set(true);
        }
    }
    drop(Turn);
    let _back = Back;
    f()
}

type Job = Box<dyn FnOnce() + Send>;
/// Threads that stay for the next work: Windows takes long to make one, above all when the driver of a graphics card is loaded.
struct Crew { jobs: VecDeque<Job>, threads: usize, idle: usize }
static CREW: Mutex<Crew> = Mutex::new(Crew { jobs: VecDeque::new(), threads: 0, idle: 0 });
static CALL: Condvar = Condvar::new();

/// Gives work to the crew. More threads are only made if there are fewer than processors. No job waits for another one.
fn hand_out(jobs: Vec<Job>) {
    let mut c = CREW.lock().unwrap_or_else(|e| e.into_inner());
    let n = jobs.len();
    c.jobs.extend(jobs);
    while c.idle < c.jobs.len() && c.threads < processors() {
        let made = std::thread::Builder::new().spawn(|| {
            let mut c = CREW.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(j) = c.jobs.pop_front() {
                    c.idle -= 1;
                    drop(c);
                    j();
                    c = CREW.lock().unwrap_or_else(|e| e.into_inner());
                    c.idle += 1;
                } else { c = CALL.wait(c).unwrap_or_else(|e| e.into_inner()) }
            }
        });
        if made.is_err() { assert!(c.threads > 0, "no threads"); break }
        c.threads += 1;
        c.idle += 1;
    }
    drop(c);
    for _ in 0..n { CALL.notify_one() }
}

/// Runs the tasks side by side and returns their results in order.
pub fn parallel<T: Send, F: FnOnce() -> T + Send>(tasks: Vec<F>) -> Vec<T> {
    if inside() || tasks.is_empty() { return tasks.into_iter().map(|f| f()).collect() }
    let left = Arc::new((Mutex::new(tasks.len()), Condvar::new()));
    let mut results: Vec<Option<std::thread::Result<T>>> = tasks.iter().map(|_| None).collect();
    let jobs = tasks.into_iter().zip(&mut results).map(|(f, to)| {
        let left = left.clone();
        let job: Box<dyn FnOnce() + Send + '_> = Box::new(move || {
            *to = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(f))));
            // From here on nothing is touched any more but `left`, which this job owns a part of.
            let mut n = left.0.lock().unwrap_or_else(|e| e.into_inner());
            *n -= 1;
            if *n == 0 { left.1.notify_one() }
        });
        // SAFETY: everything that the job borrows lives until this function ends, and that waits for all of the jobs. A job
        // never ends before it has counted itself: a panic of the task is caught.
        unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Job>(job) }
    }).collect();
    hand_out(jobs);
    let mut n = left.0.lock().unwrap_or_else(|e| e.into_inner());
    while *n > 0 { n = left.1.wait(n).unwrap_or_else(|e| e.into_inner()) }
    drop(n);
    results.into_iter().map(|r| r.unwrap().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
}

#[test]
fn the_crew() {
    std::thread::scope(|s| for k in 0..20usize { s.spawn(move || for n in [1usize, 3, 40] {
        let own = vec![k; n];
        assert!(parallel(own.iter().enumerate().map(|(i, v)| move || { let more = parallel(vec![|| i]); *v * 1000 + more[0] }).collect()) == (0..n).map(|i| k * 1000 + i).collect::<Vec<_>>());
        assert!(std::panic::catch_unwind(|| parallel((0..n).map(|i| move || assert!(i != n / 2)).collect())).is_err());
    }); });
    // Other tests use the same crew meanwhile.
    assert!((0..600).any(|_| { std::thread::sleep(std::time::Duration::from_millis(100)); CREW.lock().unwrap().jobs.is_empty() }));
    assert!(CREW.lock().unwrap().threads <= processors());
}

/// Work in rounds: the parts of a round are done side by side, and all of them are finished before the next round
/// begins. The same threads stay for all rounds. They join as soon as there is a free place; even one of them is enough.
pub fn rounds(count: &[usize], f: impl Fn(usize, usize) + Sync) {
    let (state, done, broken) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
    struct Guard<'a>(&'a AtomicBool);
    impl Drop for Guard<'_> { fn drop(&mut self) { if std::thread::panicking() { self.0.store(true, Release) } } }
    let help = || {
        let _guard = Guard(&broken);
        let mut idle = 0;
        loop {
            let s = state.load(Acquire);
            let (round, part) = ((s >> 32) as usize, s as u32 as usize);
            if round == count.len() || broken.load(Acquire) { return }
            if part < count[round] {
                if state.compare_exchange_weak(s, s + 1, AcqRel, Relaxed).is_err() { continue }
                f(round, part);
                idle = 0;
                if done.fetch_add(1, AcqRel) + 1 < count[round] as u64 { continue }
                done.store(0, Release);
                let mut next = round + 1;
                while next < count.len() && count[next] == 0 { next += 1 }
                state.store((next as u64) << 32, Release);
            } else {
                idle += 1;
                if idle < 2000 { std::hint::spin_loop() } else { std::thread::yield_now() }
            }
        }
    };
    if count.iter().all(|&n| n == 0) { return }
    state.store((count.iter().position(|&n| n > 0).unwrap() as u64) << 32, Release);
    parallel((0..if inside() { 1 } else { limit().max(1) }).map(|_| &help).collect());
}

#[test]
fn rounds_are_in_order() {
    let (count, seen) = ([3, 0, 500, 1, 64, 0], Mutex::new(Vec::new()));
    rounds(&count, |r, p| seen.lock().unwrap().push((r, p)));
    let seen = seen.into_inner().unwrap();
    assert!(seen.windows(2).all(|w| w[0].0 <= w[1].0));
    let mut all = seen.clone();
    all.sort();
    assert!(all == count.iter().enumerate().flat_map(|(r, &n)| (0..n).map(move |p| (r, p))).collect::<Vec<_>>());
    assert!(std::panic::catch_unwind(|| rounds(&[50], |_, p| assert!(p != 7))).is_err());
}

const PART: usize = 2 << 20;

/// Large copies and comparisons, shared by a few threads.
pub fn copy(from: &[u8], to: &mut [u8]) {
    if from.len() <= PART { return to.copy_from_slice(from) }
    assert_eq!(from.len(), to.len());
    parallel(to.chunks_mut(from.len().div_ceil(8)).zip(from.chunks(from.len().div_ceil(8))).map(|(a, b)| move || a.copy_from_slice(b)).collect());
}

pub fn same<T: PartialEq + Sync>(a: &[T], b: &[T]) -> bool {
    let n = a.len().div_ceil(8).max(PART / 2);
    a.len() == b.len() && parallel(a.chunks(n).zip(b.chunks(n)).map(|(a, b)| move || a == b).collect()).into_iter().all(|s| s)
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
        // Never waits for others while it keeps a place that they may need.
        let p = busy.front()?;
        match away(|| p.result.recv_timeout(std::time::Duration::from_millis(250))) {
            Ok(r) => { busy.pop_front(); return Some(r) }
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => { let n = done + ahead(busy); if n > told { told = n; step(n); } } // when it stops, the pieces notice that themselves
        }
    }
}

#[test]
fn a_piece_inside_of_work() {
    // As many threads as there are places, and each of them waits for a piece that needs a place too.
    let n = limit() + 2;
    std::thread::scope(|s| for k in 0..n { s.spawn(move || {
        let r = work(|| std::thread::scope(|s| { let mut busy = VecDeque::from([begin(s, 1, 1, move || k * 2)]); first(&mut busy, 0, &|_| true) }));
        assert_eq!(r, Some(k * 2));
    }); });
}
