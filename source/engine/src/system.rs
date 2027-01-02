//! What every system does in its own way: the same functions for Windows, and for Linux and macOS.
//! In an archive everything is as on Windows: names in UTF-16 with \ between folders, dates as 100 ns since 1601, and its attributes.
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
pub use system::*;

/// What an archive keeps of a file or folder.
pub struct Kept { pub attributes: u32, pub created: u64, pub modified: u64 }

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::{ffi::{OsStrExt, OsStringExt}, fs::{FileExt, FileTimesExt, MetadataExt, OpenOptionsExt}};
    use std::ffi::{c_char, c_void, OsStr};

    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileAttributesW(path: *const u16, attributes: u32) -> i32;
        fn GetDiskFreeSpaceExW(path: *const u16, free: *mut u64, all: *mut u64, left: *mut u64) -> i32;
        fn GlobalMemoryStatusEx(info: *mut [u64; 8]) -> i32;
        fn GetActiveProcessorCount(group: u16) -> u32;
        fn CreateMutexW(rights: *const u8, mine: i32, name: *const u16) -> isize;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn ReleaseMutex(h: isize) -> i32;
        fn CloseHandle(h: isize) -> i32;
        fn OpenProcess(access: u32, inherit: i32, id: u32) -> isize;
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetCurrentProcess() -> isize;
        fn SetPriorityClass(process: isize, class: u32) -> i32;
        fn GetCurrentThread() -> isize;
        fn GetThreadPriority(t: isize) -> i32;
        fn SetThreadPriority(t: isize, p: i32) -> i32;
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *const c_void;
    }

    pub fn wide(p: &Path) -> Vec<u16> { p.as_os_str().encode_wide().collect() }
    pub fn unwide(p: &[u16]) -> PathBuf { std::ffi::OsString::from_wide(p).into() }
    /// How long a name is, as the system counts. At most 255 are possible.
    pub fn long(n: &OsStr) -> usize { n.encode_wide().count() }

    pub fn kept(m: &fs::Metadata) -> Kept { Kept { attributes: m.file_attributes() & 0x2027, created: m.creation_time(), modified: m.last_write_time() } }
    /// Dates and attributes as they were.
    pub fn dress(p: &Path, k: &Kept) -> io::Result<()> {
        let f = fs::OpenOptions::new().access_mode(0x100).custom_flags(0x0200_0000).open(p)?;
        f.set_times(fs::FileTimes::new().set_modified(time(k.modified)).set_created(time(k.created)))?;
        drop(f);
        let mut w = wide(&std::path::absolute(p)?);
        if w.len() > 240 && !w.starts_with(&[92, 92, 63, 92]) { if w.starts_with(&[92, 92]) { w.splice(..2, "\\\\?\\UNC\\".encode_utf16()) } else { w.splice(0..0, "\\\\?\\".encode_utf16()) }; }
        w.push(0);
        if unsafe { SetFileAttributesW(w.as_ptr(), if k.attributes == 0 { 0x80 } else { k.attributes }) } == 0 { return Err(io::Error::last_os_error()) }
        Ok(())
    }
    /// The same dates for another file.
    pub fn same_dates(m: &fs::Metadata, f: &File) {
        let mut times = fs::FileTimes::new();
        if let Ok(t) = m.modified() { times = times.set_modified(t) }
        if let Ok(t) = m.created() { times = times.set_created(t) }
        let _ = f.set_times(times);
    }

    /// Free bytes at this place. None if Windows doesn't know.
    pub fn space(p: &Path) -> Option<u64> {
        let p = std::path::absolute(p).ok()?;
        let p = p.ancestors().find(|p| p.exists())?;
        let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        let mut n = 0;
        (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(n)
    }
    /// Free memory.
    pub fn memory() -> Option<u64> {
        let mut m = [0u64; 8];
        m[0] = 64;
        (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m[2])
    }
    /// Processor threads of this computer, also beyond the first 64.
    pub fn processors() -> usize { match unsafe { GetActiveProcessorCount(0xFFFF) } { 0 => 8, n => n as usize } }

    /// Something of which there is only one on this computer, until it is dropped.
    pub struct Lock(isize);
    /// None: another program has had it for a minute.
    pub fn lock(name: &str) -> Option<Lock> {
        let name: Vec<u16> = format!("Global\\{name}\0").encode_utf16().collect();
        // SAFETY: the name ends with a zero, and the handle is only used here.
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h == 0 { return Some(Lock(0)) } // (it belongs to another user of this computer)
            // 0: it is free. 0x80: the program that had it was ended.
            if matches!(WaitForSingleObject(h, 60_000), 0 | 0x80) { return Some(Lock(h)) }
            CloseHandle(h);
        }
        None
    }
    impl Drop for Lock { fn drop(&mut self) { if self.0 != 0 { unsafe { ReleaseMutex(self.0); CloseHandle(self.0); } } } }

    /// On Windows the window says when to stop.
    pub fn on_stop(_: &'static std::sync::atomic::AtomicBool) {}
    pub fn was_stopped() -> bool { false }

    /// Does this program still run?
    pub fn runs(id: u32) -> bool {
        let h = unsafe { OpenProcess(0x1000, 0, id) };
        if h != 0 { unsafe { CloseHandle(h); } }
        h != 0
    }

    /// Gives a file or folder its final name. Unlike `fs::rename`, it never replaces a file, even one that appears at the last moment.
    pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        let long = |p: &Path| -> io::Result<Vec<u16>> {
            let w = wide(&std::path::absolute(p)?);
            let start = |s: &str| w.starts_with(&s.encode_utf16().collect::<Vec<_>>());
            let mut out: Vec<u16> = if start(r"\\?\") || start(r"\\.\") { w } else if start(r"\\") { r"\\?\UNC\".encode_utf16().chain(w[2..].iter().copied()).collect() } else { r"\\?\".encode_utf16().chain(w).collect() };
            out.push(0);
            Ok(out)
        };
        let (a, b) = (long(from)?, long(to)?);
        if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    /// Network drives and memory cards have none: Windows would delete for good.
    pub fn has_bin(p: &Path) -> bool {
        let full = std::path::absolute(p).unwrap_or_else(|_| p.into());
        let Some(std::path::Component::Prefix(d)) = full.components().next() else { return false };
        let root: Vec<u16> = format!("{}\\\0", d.as_os_str().to_string_lossy()).encode_utf16().collect();
        matches!(d.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)) && unsafe { GetDriveTypeW(root.as_ptr()) } == 3
    }

    /// Below normal: the computer stays quick for everything else.
    pub fn low_priority() { unsafe { SetPriorityClass(GetCurrentProcess(), 0x4000) }; }
    /// This thread comes before others, until this is dropped.
    pub struct First(i32);
    impl First { pub fn new() -> First { unsafe { let p = GetThreadPriority(GetCurrentThread()); SetThreadPriority(GetCurrentThread(), 2); First(p) } } }
    impl Drop for First { fn drop(&mut self) { unsafe { SetThreadPriority(GetCurrentThread(), self.0); } } }

    pub fn read_at(f: &File, b: &mut [u8], at: u64) -> io::Result<usize> { f.seek_read(b, at) }
    pub fn write_at(f: &File, b: &[u8], at: u64) -> io::Result<usize> { f.seek_write(b, at) }

    /// A function of the library of Vulkan, which comes with the driver of the graphics card.
    pub fn vulkan(name: &std::ffi::CStr) -> Option<*const c_void> {
        let dll: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
        // SAFETY: both names end with a zero. It is never unloaded.
        unsafe {
            let dll = LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), 0x800); // only from the folder of Windows
            if dll.is_null() { return None }
            let f = GetProcAddress(dll, name.as_ptr());
            (!f.is_null()).then_some(f)
        }
    }

    /// The folder in which programs keep their settings.
    pub fn settings() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Fotarka")) }
}

#[cfg(unix)]
mod system {
    use super::*;
    use std::os::unix::{ffi::OsStrExt, fs::{FileExt, PermissionsExt}};
    use std::ffi::{c_char, c_int, c_long, c_void, CStr, CString, OsStr};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    extern "C" {
        fn kill(id: c_int, signal: c_int) -> c_int;
        fn nice(more: c_int) -> c_int;
        fn statvfs(path: *const c_char, to: *mut [u64; 32]) -> c_int;
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *const c_void;
    }

    /// A name that other systems can't have becomes one that `Entry::safe` refuses: nothing may come back under another name.
    pub fn wide(p: &Path) -> Vec<u16> {
        let Some(t) = p.to_str() else { return vec![b'?' as u16] };
        t.encode_utf16().map(|c| match c { 47 => 92, 92 => b'?' as u16, c => c }).collect()
    }
    pub fn unwide(p: &[u16]) -> PathBuf { String::from_utf16_lossy(&p.iter().map(|c| match *c { 92 => 47, 47 => b'?' as u16, c => c }).collect::<Vec<_>>()).into() }
    /// How long a name is, as the system counts. At most 255 are possible.
    pub fn long(n: &OsStr) -> usize { n.as_bytes().len() }

    fn ticks(t: SystemTime) -> u64 {
        let part = |d: Duration| d.as_secs().saturating_mul(10_000_000).saturating_add(d.subsec_nanos() as u64 / 100);
        match t.duration_since(UNIX_EPOCH) { Ok(d) => BASE.saturating_add(part(d)), Err(e) => BASE.saturating_sub(part(e.duration()) + (e.duration().subsec_nanos() % 100 > 0) as u64) }
    }
    /// Of the attributes only "read-only", and not for folders: on Windows that means something else there.
    pub fn kept(m: &fs::Metadata) -> Kept {
        let modified = m.modified().map_or(BASE, ticks);
        Kept { attributes: (!m.is_dir() && m.permissions().mode() & 0o222 == 0) as u32, created: m.created().map_or(modified, ticks), modified }
    }
    /// Both dates. Linux can't set the day on which a file was made.
    #[allow(unused_variables)]
    fn dates(modified: SystemTime, created: Option<SystemTime>) -> fs::FileTimes {
        let t = fs::FileTimes::new().set_modified(modified);
        #[cfg(target_vendor = "apple")]
        if let Some(c) = created { return std::os::darwin::fs::FileTimesExt::set_created(t, c) }
        t
    }
    /// The dates as they were, and "read-only".
    pub fn dress(p: &Path, k: &Kept) -> io::Result<()> {
        let f = File::open(p)?;
        f.set_times(dates(time(k.modified), Some(time(k.created))))?;
        let m = f.metadata()?;
        if k.attributes & 1 != 0 && !m.is_dir() { f.set_permissions(fs::Permissions::from_mode(m.permissions().mode() & 0o7555))? }
        Ok(())
    }
    /// The same dates for another file.
    pub fn same_dates(m: &fs::Metadata, f: &File) { if let Ok(t) = m.modified() { let _ = f.set_times(dates(t, m.created().ok())); } }

    /// Free bytes at this place. None if the system doesn't know.
    pub fn space(p: &Path) -> Option<u64> {
        let p = std::path::absolute(p).ok()?;
        let p = CString::new(p.ancestors().find(|p| p.exists())?.as_os_str().as_bytes()).ok()?;
        let mut s = [0u64; 32]; // larger than it is on any system
        if unsafe { statvfs(p.as_ptr(), &mut s) } != 0 { return None }
        // Size of a block, size of a part; then all parts, free ones, and those that we may use (32 bits each on macOS).
        let free = if cfg!(target_vendor = "apple") { s[3] & 0xFFFF_FFFF } else { s[4] };
        s[1].checked_mul(free)
    }
    /// What iOS still gives to this app. With more than that, it ends the app at once.
    #[cfg(target_os = "ios")]
    pub fn memory() -> Option<u64> {
        extern "C" { fn os_proc_available_memory() -> usize; }
        // SAFETY: it only returns a number; 0 where there is no limit, as in the simulator.
        Some(unsafe { os_proc_available_memory() } as u64).filter(|&n| n > 0)
    }
    /// Free memory.
    #[cfg(target_os = "macos")]
    pub fn memory() -> Option<u64> {
        extern "C" { fn sysctlbyname(name: *const c_char, to: *mut c_void, size: *mut usize, new: *const c_void, n: usize) -> c_int; }
        fn read<T: Default>(name: &CStr) -> Option<T> {
            let (mut v, mut n) = (T::default(), size_of::<T>());
            // SAFETY: the system writes at most `n` bytes, and says how many.
            (unsafe { sysctlbyname(name.as_ptr(), (&raw mut v).cast(), &mut n, std::ptr::null(), 0) } == 0 && n == size_of::<T>()).then_some(v)
        }
        Some(read::<u64>(c"hw.memsize")? / 100 * read::<u32>(c"kern.memorystatus_level")?.min(100) as u64) // what is free, in percent
    }
    /// Free memory.
    #[cfg(not(target_vendor = "apple"))]
    pub fn memory() -> Option<u64> {
        let t = fs::read_to_string("/proc/meminfo").ok()?;
        Some(t.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?.split_whitespace().next()?.parse::<u64>().ok()? << 10)
    }
    pub fn processors() -> usize { std::thread::available_parallelism().map_or(8, |n| n.get()) }

    /// Something of which there is only one on this computer, until it is dropped (or the program is ended).
    pub struct Lock(#[allow(dead_code)] Option<File>);
    /// None: another program has had it for a minute.
    pub fn lock(name: &str) -> Option<Lock> {
        // A folder in the memory, only for this user. It is empty again after a restart.
        let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|f| f.is_dir()).unwrap_or_else(std::env::temp_dir);
        let Ok(f) = fs::OpenOptions::new().create(true).truncate(false).write(true).open(folder.join(name)) else { return Some(Lock(None)) }; // (it belongs to another user)
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            match f.try_lock() {
                Ok(()) => return Some(Lock(Some(f))),
                Err(fs::TryLockError::Error(_)) => return Some(Lock(None)),
                Err(fs::TryLockError::WouldBlock) => if Instant::now() > end { return None }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// Then the program doesn't say that all went well.
    pub fn was_stopped() -> bool { ASKED.load(std::sync::atomic::Ordering::SeqCst) }
    static STOP: std::sync::OnceLock<&'static std::sync::atomic::AtomicBool> = std::sync::OnceLock::new();
    /// Ctrl+C, and the end of the session: what is unfinished is removed first. The second time, the program ends at once.
    pub fn on_stop(stop: &'static std::sync::atomic::AtomicBool) {
        extern "C" { fn signal(which: c_int, what: usize) -> usize; }
        extern "C" fn stopped(which: c_int) {
            ASKED.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(s) = STOP.get() { s.store(true, std::sync::atomic::Ordering::SeqCst) }
            unsafe { signal(which, 0) }; // 0: as it is without us
        }
        let _ = STOP.set(stop);
        // SAFETY: all that is done there is allowed in a signal handler.
        for which in [1, 2, 15] { if unsafe { signal(which, stopped as extern "C" fn(c_int) as usize) } == 1 { unsafe { signal(which, 1); } } } // 1: somebody wants it ignored (nohup)
    }

    /// May this file be made, with the folders that are missing for it? Yes if it is there already: what happens then is decided later.
    pub fn can_make(file: &Path) -> bool {
        extern "C" { fn access(path: *const c_char, what: c_int) -> c_int; }
        let Ok(f) = std::path::absolute(file) else { return true };
        if fs::symlink_metadata(&f).is_ok() { return true }
        let Some(Ok(there)) = f.ancestors().skip(1).find(|p| p.exists()).map(|p| CString::new(p.as_os_str().as_bytes())) else { return true };
        unsafe { access(there.as_ptr(), 3) == 0 } // 3: to write and to enter
    }

    /// Does this program still run?
    pub fn runs(id: u32) -> bool { c_int::try_from(id).is_ok_and(|id| id > 0 && (unsafe { kill(id, 0) } == 0 || io::Error::last_os_error().kind() == io::ErrorKind::PermissionDenied)) }

    /// Gives a file or folder its final name. Unlike `fs::rename`, it never replaces a file, even one that appears at the last moment.
    pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
        let (a, b) = (CString::new(from.as_os_str().as_bytes())?, CString::new(to.as_os_str().as_bytes())?);
        #[cfg(target_os = "linux")]
        let r = {
            extern "C" { fn syscall(number: c_long, ...) -> c_long; }
            const RENAMEAT2: c_long = if cfg!(target_arch = "x86_64") { 316 } else { 276 };
            unsafe { syscall(RENAMEAT2, -100 as c_int, a.as_ptr(), -100 as c_int, b.as_ptr(), 1 as c_int) } // 1: don't replace
        };
        #[cfg(target_vendor = "apple")]
        let r = {
            extern "C" { fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> c_int; }
            unsafe { renamex_np(a.as_ptr(), b.as_ptr(), 4) as c_long }
        };
        if r == 0 { return Ok(()) }
        let e = io::Error::last_os_error();
        // EINVAL, ENOSYS, EOPNOTSUPP: this kind of disk or server doesn't know "don't replace".
        if !matches!(e.raw_os_error(), Some(22 | 38 | 95 | 45 | 102)) { return Err(e) }
        // A folder never takes the place of a file, or of a folder with something in it.
        if fs::symlink_metadata(from)?.is_dir() { return if fs::symlink_metadata(to).is_ok() { Err(io::ErrorKind::AlreadyExists.into()) } else { fs::rename(from, to) } }
        // For a file, the name is taken with an empty one first. This fails if there is one already.
        fs::OpenOptions::new().write(true).create_new(true).open(to)?;
        fs::rename(from, to).inspect_err(|_| if fs::symlink_metadata(to).is_ok_and(|m| m.is_file() && m.len() == 0) { let _ = fs::remove_file(to); })
    }

    /// Where there is no trash, the programs of the desktop say so, and delete nothing.
    pub fn has_bin(_: &Path) -> bool { true }

    /// Below normal: the computer stays quick for everything else.
    pub fn low_priority() { unsafe { nice(10) }; }
    /// Only Windows lets a program decide this for a single thread.
    pub struct First;
    impl First { #[allow(clippy::new_without_default)] pub fn new() -> First { First } }
    impl Drop for First { fn drop(&mut self) {} }

    pub fn read_at(f: &File, b: &mut [u8], at: u64) -> io::Result<usize> { f.read_at(b, at) }
    pub fn write_at(f: &File, b: &[u8], at: u64) -> io::Result<usize> { f.write_at(b, at) }

    /// A function of the library of Vulkan, which comes with the driver of the graphics card.
    pub fn vulkan(name: &CStr) -> Option<*const c_void> {
        let names: &[&CStr] = if cfg!(target_vendor = "apple") { &[c"libvulkan.1.dylib", c"libMoltenVK.dylib"] } else { &[c"libvulkan.so.1"] };
        // SAFETY: all names end with a zero. It is never unloaded.
        unsafe {
            let l = names.iter().map(|n| dlopen(n.as_ptr(), 2)).find(|l| !l.is_null())?;
            let f = dlsym(l, name.as_ptr());
            (!f.is_null()).then_some(f)
        }
    }

    /// The folder in which programs keep their settings.
    pub fn settings() -> Option<PathBuf> {
        let home = || std::env::var_os("HOME").map(PathBuf::from);
        if cfg!(target_vendor = "apple") { return Some(home()?.join("Library/Application Support/Fotarka")) }
        Some(std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(home()?.join(".config")))?.join("fotarka"))
    }
}

/// 1970 as Windows counts.
const BASE: u64 = 116_444_736_000_000_000;
fn time(v: u64) -> std::time::SystemTime {
    let part = |n: u64| std::time::Duration::new(n / 10_000_000, (n % 10_000_000) as u32 * 100);
    if v >= BASE { std::time::UNIX_EPOCH + part(v - BASE) } else { std::time::UNIX_EPOCH - part(BASE - v) }
}
