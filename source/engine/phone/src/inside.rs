//! What the app can call. Strings are UTF-8 and end with 0. Everything returns: an unexpected error is told like any other.
use super::*;
use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{atomic::AtomicU64, OnceLock};

/// How far the file is that is being packed: bytes of the original.
static DONE: AtomicU64 = AtomicU64::new(0);

/// The lines that the program would write.
pub fn heard(line: &str) {
    let mut parts = line.split('\t');
    if parts.next() == Some("part") { if let Some(n) = parts.nth(1).and_then(|n| n.parse().ok()) { DONE.store(n, SeqCst) } }
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(Tables::new)
}

/// # Safety
/// `p` must be a string that ends with 0.
unsafe fn path(p: *const c_char) -> PathBuf { PathBuf::from(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()) }

/// Puts a text in the room that the app gives, and always ends it with 0.
unsafe fn tell(text: &str, to: *mut c_char, room: usize) {
    if room == 0 { return }
    let mut n = text.len().min(room - 1);
    while !text.is_char_boundary(n) { n -= 1 }
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), to as *mut u8, n); *to.add(n) = 0; }
}

/// `trust`: the computer restores and compares everything, so it is not done here as well. `mode`: "pack", "unpack" or "check". 0: done, and `to` is the new file. 1: it can't be made smaller. 2: it went wrong, or was stopped. `to` says why.
/// # Safety
/// The strings must end with 0, `to` must have `room` bytes.
#[no_mangle]
pub unsafe extern "C" fn fotarka_do(mode: *const c_char, source: *const c_char, folder: *const c_char, threads: u32, trust: bool, to: *mut c_char, room: usize) -> i32 {
    let (mode, source, folder) = unsafe { (path(mode), path(source), path(folder)) };
    DONE.store(0, SeqCst);
    STOP.store(false, SeqCst);
    pool::set_limit(threads as usize);
    pool::TRUST.store(trust, SeqCst);
    let name = PathBuf::from(source.file_name().unwrap_or_default());
    let r = catch_unwind(AssertUnwindSafe(|| one(tables(), &mode.to_string_lossy(), &source, &name, Some(&folder))));
    let (code, text) = match r {
        Ok(Ok((_, _, place))) => (0, place.to_string_lossy().into_owned()),
        Ok(Err(e)) => match e.strip_prefix(KEEP) { Some(e) => (1, e.to_string()), None => (2, e.trim_start_matches(|c: char| c < ' ').to_string()) },
        Err(_) => (2, "This file could not be packed because of an error in Fotarka.".to_string()),
    };
    unsafe { tell(&text, to, room) };
    code
}

#[no_mangle]
pub extern "C" fn fotarka_progress() -> u64 { DONE.load(SeqCst) }

/// The file that is being worked on is given up, and nothing of it stays.
#[no_mangle]
pub extern "C" fn fotarka_stop() { STOP.store(true, SeqCst) }

#[cfg(test)]
mod test {
    use super::*;
    use std::ffi::CString;

    fn run(mode: &str, source: &Path, folder: &Path, trust: bool) -> (i32, String) {
        let c = |p: &str| CString::new(p).unwrap();
        let mut room = vec![0u8; 2000];
        let code = unsafe { fotarka_do(c(mode).as_ptr(), c(source.to_str().unwrap()).as_ptr(), c(folder.to_str().unwrap()).as_ptr(), 0, trust, room.as_mut_ptr() as *mut c_char, room.len()) };
        (code, CStr::from_bytes_until_nul(&room).unwrap().to_str().unwrap().into())
    }

    #[test]
    fn there_and_back() {
        let top = std::env::temp_dir().join(format!("fotarka phone é {}", std::process::id()));
        fs::create_dir_all(&top).unwrap();
        let source = top.join("Été.bmp");
        let mut d = vec![0u8; 54];
        d[..2].copy_from_slice(b"BM");
        for k in 0..300_000u32 { d.push((k / 900) as u8) }
        fs::write(&source, &d).unwrap();
        let mut both = Vec::new();
        for trust in [false, true] {
            let (code, packed) = run("pack", &source, &top.join(format!("out {trust}")), trust);
            assert_eq!((code, fotarka_progress() <= d.len() as u64), (0, true), "{packed}");
            assert_eq!(run("check", Path::new(&packed), &top, false).0, 0);
            let (code, back) = run("unpack", Path::new(&packed), &top.join(format!("back {trust}")), false);
            assert_eq!(code, 0, "{back}");
            assert!(fs::read(back).unwrap() == d);
            both.push(fs::read(packed).unwrap());
        }
        assert!(both[0] == both[1]);
        fs::write(top.join("noise.bin"), (0..9000u32).map(|k| (k.wrapping_mul(2654435761) >> 13) as u8 ^ (k * k >> 7) as u8).collect::<Vec<_>>()).unwrap();
        assert_ne!(run("pack", &top.join("nothing.jpg"), &top, true).0, 0);
        fs::remove_dir_all(&top).unwrap();
    }
}
