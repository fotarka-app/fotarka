//! Large pieces of memory are used again for the next photo. Windows clears every page before it gives it to a program, one
//! by one when they are first touched, and with many threads that takes about as long as the work itself.
//! The program never has more memory because of this than it needed at its peak anyway.
use std::{alloc::{GlobalAlloc, Layout, System}, cell::UnsafeCell, sync::atomic::{AtomicBool, Ordering::*}};

/// Smaller pieces are not worth it.
const LEAST: usize = 1 << 18;
/// Pieces with more alignment than this have to go back to the system in another way.
const ALIGN: usize = 16;
/// How many pieces can be kept.
const PLACES: usize = 512;

pub struct Reuse { busy: AtomicBool, kept: UnsafeCell<Kept> }
/// `used` and `spare` are bytes, `peak` is the most that was used so far. The oldest piece is the first one.
struct Kept { n: usize, used: usize, spare: usize, peak: usize, all: [(usize, usize); PLACES] }

// SAFETY: `kept` is only touched in `with`, by one thread at a time.
unsafe impl Sync for Reuse {}

/// The size that is really asked for: steps of about an eighth, so that pieces of similar sizes fit each other.
fn step(size: usize) -> Option<usize> { size.checked_next_multiple_of((size.checked_next_power_of_two()? >> 4).max(4096)) }

impl Kept {
    fn remove(&mut self, i: usize) -> *mut u8 {
        let (p, size) = self.all[i];
        self.all.copy_within(i + 1..self.n, i);
        self.n -= 1;
        self.spare -= size;
        p as *mut u8
    }
    fn count(&mut self, size: usize) { self.used += size; self.peak = self.peak.max(self.used) }
}

impl Reuse {
    pub const fn new() -> Reuse { Reuse { busy: AtomicBool::new(false), kept: UnsafeCell::new(Kept { n: 0, used: 0, spare: 0, peak: 0, all: [(0, 0); PLACES] }) } }
    fn with<T>(&self, f: impl FnOnce(&mut Kept) -> T) -> T {
        while self.busy.compare_exchange_weak(false, true, Acquire, Relaxed).is_err() { std::hint::spin_loop(); if self.busy.load(Relaxed) { std::thread::yield_now() } }
        // SAFETY: only one thread gets here at a time, and `f` neither panics nor asks for memory.
        let r = f(unsafe { &mut *self.kept.get() });
        self.busy.store(false, Release);
        r
    }
    /// A piece that was used before. If there is none, older ones may have to go first, so that the peak stays as it is.
    fn take(&self, size: usize) -> Option<*mut u8> {
        loop {
            let (mine, old) = self.with(|k| {
                if let Some(i) = (0..k.n).rev().find(|&i| k.all[i].1 == size) { k.count(size); return (Some(k.remove(i)), None) }
                if k.n > 0 && k.used + size + k.spare > k.peak { let s = k.all[0].1; return (None, Some((k.remove(0), s))) }
                k.count(size);
                (None, None)
            });
            // SAFETY: it came from the system with this layout, and nobody has it.
            match old { Some((p, s)) => unsafe { System.dealloc(p, Layout::from_size_align_unchecked(s, ALIGN)) }, None => return mine }
        }
    }
    fn keep(&self, p: *mut u8, size: usize) -> bool {
        self.with(|k| {
            k.used -= size;
            if k.n == PLACES || k.used + k.spare + size > k.peak { return false }
            k.all[k.n] = (p as usize, size);
            k.n += 1;
            k.spare += size;
            true
        })
    }
    /// The same for every request with this layout, so that a piece is always given back as it was asked for.
    fn large(l: Layout) -> Option<Layout> {
        if l.size() < LEAST || l.align() > ALIGN { return None }
        Layout::from_size_align(step(l.size())?, ALIGN).ok()
    }
}

// SAFETY: every large piece comes from the system with the layout that `large` gives, belongs to one owner at a time, and goes
// back to the system with the same layout.
unsafe impl GlobalAlloc for Reuse {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some(big) = Self::large(l) else { return unsafe { System.alloc(l) } };
        self.take(big.size()).unwrap_or_else(|| unsafe { System.alloc(big) })
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let Some(big) = Self::large(l) else { return unsafe { System.alloc_zeroed(l) } };
        match self.take(big.size()) {
            Some(p) => { unsafe { p.write_bytes(0, l.size()) }; p }
            None => unsafe { System.alloc_zeroed(big) },
        }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(big) = Self::large(l) else { return unsafe { System.dealloc(p, l) } };
        if !self.keep(p, big.size()) { unsafe { System.dealloc(p, big) } }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, size: usize) -> *mut u8 {
        let new = unsafe { Layout::from_size_align_unchecked(size, l.align()) }; // the caller promises that it is one
        match (Self::large(l), Self::large(new)) {
            (None, None) => unsafe { System.realloc(p, l, size) },
            (Some(a), Some(b)) if a.size() == b.size() => p,
            _ => unsafe {
                let q = self.alloc(new);
                if !q.is_null() { q.copy_from_nonoverlapping(p, l.size().min(size)); self.dealloc(p, l) }
                q
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(n: usize) -> Layout { Layout::from_size_align(n, 2).unwrap() }
    #[test]
    fn pieces_come_back() {
        let a = Reuse::new();
        unsafe {
            let p = a.alloc(l(5_000_000));
            p.write_bytes(7, 5_000_000);
            a.dealloc(p, l(5_000_000));
            assert!(a.with(|k| (k.n, k.used)) == (1, 0));
            let q = a.alloc_zeroed(l(4_990_000)); // the same step
            assert_eq!((q, a.with(|k| k.n)), (p, 0));
            assert!((0..4_990_000).all(|i| q.add(i).read() == 0));
            q.add(4_000_000).write(9);
            let q = a.realloc(q, l(4_990_000), 9_000_000);
            assert_eq!(q.add(4_000_000).read(), 9);
            let q = a.realloc(q, l(9_000_000), 100);
            let q = a.realloc(q, l(100), 2_000_000);
            assert_eq!(q.read(), 0);
            a.dealloc(q, l(2_000_000));
            assert_eq!(a.with(|k| k.used), 0);
        }
    }
    #[test]
    fn never_more_than_the_peak() {
        let a = Reuse::new();
        let mut r = 1u32;
        let mut next = |n: usize| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as usize % n };
        let (mut have, mut most): (Vec<(*mut u8, usize)>, usize) = (Vec::new(), 0);
        for k in 0..4000 {
            if have.len() > 12 || have.len() > 2 && next(2) == 0 {
                let (p, n) = have.swap_remove(next(have.len()));
                unsafe { assert!(p.read() == n as u8 && p.add(n - 1).read() == n as u8); a.dealloc(p, l(n)) }
            } else {
                let n = [300_000, 300_100, 1_000_000, 3_000_000][next(4)] + next(3) * (k % 5) * 1000;
                let p = unsafe { a.alloc(l(n)) };
                unsafe { p.write(n as u8); p.add(n - 1).write(n as u8) }
                have.push((p, n));
            }
            most = most.max(have.iter().map(|h| step(h.1).unwrap()).sum());
            a.with(|k| assert!(k.used + k.spare <= most && k.peak == most && k.spare == k.all[..k.n].iter().map(|x| x.1).sum()));
        }
        for (p, n) in have { unsafe { a.dealloc(p, l(n)) } }
    }
    #[test]
    fn steps() { for n in [LEAST, LEAST + 1, 48_674_304, 1 << 30] { let s = step(n).unwrap(); assert!(s >= n && s <= n + n / 7 && step(s) == Some(s)) } }
}
