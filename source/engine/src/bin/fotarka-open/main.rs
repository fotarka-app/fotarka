//! Opens a .fka like a normal picture. The viewer sees all photos of the folder (view.rs). Where Windows can't do
//! that, only this photo is restored in a temporary folder.
//!   fotarka-open [--full | --quick] file.fka     (otherwise as chosen in the settings)
//!   fotarka-open --clean                         (removes temporary photos)
//!   fotarka-open --register | --unregister        (--register also follows the settings)
#![windows_subsystem = "windows"]
mod menu;
mod view;
use fotarka::{blocks, coder::Tables, format, kinds::*, settings::Settings, sha256::sha256};
use std::ffi::{c_void, OsStr};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const KEEP_FOR: Duration = Duration::from_secs(24 * 3600);
const TYPE: &str = "Fotarka.File";
const OLD_TYPE: &str = "ARWPacker.arwz"; // of versions before 1.0
const THUMBNAILS: &str = "{B1E6C2A4-7D3F-4C58-9A21-5F0E8D6C3B72}"; // our add-on
const THUMBNAIL_KIND: &str = "{E357FCCD-A995-4576-B01F-234630154E96}"; // Windows: thumbnail provider

#[repr(C)]
struct ExecuteInfo {
    size: u32, mask: u32, window: *mut c_void, verb: *const u16, file: *const u16, parameters: *const u16,
    directory: *const u16, show: i32, instance: *mut c_void, id_list: *mut c_void, class: *const u16,
    key: *mut c_void, hot_key: u32, icon: *mut c_void, process: *mut c_void,
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteExW(info: *mut ExecuteInfo) -> i32;
    fn SHChangeNotify(event: i32, flags: u32, a: *const c_void, b: *const c_void);
}
#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, kind: u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn SetPriorityClass(process: isize, class: u32) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(window: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn AllowSetForegroundWindow(process: u32) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegSetKeyValueW(key: isize, sub: *const u16, name: *const u16, kind: u32, data: *const c_void, bytes: u32) -> i32;
    fn RegGetValueW(key: isize, sub: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, bytes: *mut u32) -> i32;
    fn RegDeleteTreeW(key: isize, sub: *const u16) -> i32;
}
const USER: isize = 0x8000_0001u32 as i32 as isize; // HKEY_CURRENT_USER

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// Starts a program with a file, or a file with its default program.
fn launch(file: &OsStr, argument: Option<&Path>, quiet: bool) -> bool {
    let file = wide(file);
    let argument = argument.map(|a| { let mut q = std::ffi::OsString::from("\""); q.push(a); q.push("\""); wide(q) });
    let mut i: ExecuteInfo = unsafe { std::mem::zeroed() };
    i.size = std::mem::size_of::<ExecuteInfo>() as u32;
    i.mask = 0x100 | if quiet { 0x400 } else { 0 }; // finish before we exit; no error window
    i.file = file.as_ptr();
    i.parameters = argument.as_ref().map_or(std::ptr::null(), |a| a.as_ptr());
    i.show = 1;
    unsafe { AllowSetForegroundWindow(u32::MAX); ShellExecuteExW(&mut i) != 0 }
}

/// Shows a photo in the chosen program, or in the Windows default program.
fn launch_photo(photo: &Path, viewer: &str) -> bool {
    let program = match viewer { "default" | "off" => None, "imageglass" => Some("ImageGlass.exe"), other => Some(other) };
    program.is_some_and(|p| launch(OsStr::new(p), Some(photo), true)) || launch(photo.as_os_str(), None, false)
}

/// Removes our own old temporary photos: after a day, or the oldest ones when they take too much space.
fn clean(root: &Path, current: &Path, space: u64) {
    let mut all = Vec::new();
    for d in fs::read_dir(root).into_iter().flatten().flatten() {
        if d.path() == current || !d.file_type().is_ok_and(|t| t.is_dir()) { continue }
        for f in fs::read_dir(d.path()).into_iter().flatten().flatten() {
            if let Ok(m) = f.metadata() {
                // Only photos we restored: they are marked read-only. Anything saved next to them stays.
                if m.is_file() && m.permissions().readonly() && is_photo(&f.path()) {
                    // The folder changes when a photo is opened again, so its date says when it was last used.
                    let used = d.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                    all.push((used, m.len(), f.path(), d.path()));
                }
            }
        }
        let _ = fs::remove_dir(d.path()); // only works when it is empty
    }
    all.sort();
    let mut total: u64 = all.iter().map(|a| a.1).sum();
    for (used, size, file, folder) in all {
        if used.elapsed().is_ok_and(|t| t > KEEP_FOR) || total > space {
            total -= size;
            remove(&file);
            let _ = fs::remove_dir(folder);
        }
    }
}

/// The kinds of files we make: photos, videos and quick previews.
fn is_photo(file: &Path) -> bool {
    is_raw(file) || is_picture(file) || is_video(file)
}

fn remove(file: &Path) {
    if let Ok(m) = fs::metadata(file) {
        let mut p = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        let _ = fs::set_permissions(file, p);
    }
    let _ = fs::remove_file(file);
}

/// photo.ARW.fka is shown as photo.ARW (the same for other cameras), or as photo.jpg when only the preview is wanted. Other kinds keep their name.
fn photo_name(source: &Path, quick: bool) -> std::ffi::OsString {
    let mut n = PathBuf::from(source.file_stem().unwrap_or(OsStr::new("photo")));
    let raw = is_raw(&n);
    if !raw && is_photo(&n) { return n.into_os_string() }
    if quick {
        if raw { n.set_extension(""); }
        n.as_mut_os_string().push(".jpg");
    } else if !raw {
        n.as_mut_os_string().push(".arw");
    }
    n.into_os_string()
}

/// Restores one photo or video, or only the preview of a photo, in a temporary folder.
fn restore(source: &Path, quick: bool, set: &Settings) -> Result<PathBuf, String> {
    let unread = |e: std::io::Error| format!("The file can't be read: {e}");
    let mut from = fotarka::repair::Healed::open(source).map_err(unread)?;
    let total = from.size();
    let mut start = Vec::new();
    Read::by_ref(&mut from).take(400).read_to_end(&mut start).map_err(unread)?;
    let info = match format::info(&start, total) {
        Err(e) if !from.heal() => return Err(e),
        Err(_) => { start.clear(); from.seek(SeekFrom::Start(0)).and_then(|_| Read::by_ref(&mut from).take(400).read_to_end(&mut start)).map_err(unread)?; format::info(&start, from.size())? }
        i => i?,
    };
    let (size, hash) = (info.size, info.hash);
    let large = info.kind.large(); // from disk to disk
    let quick = quick && info.preview;
    let root = std::env::temp_dir().join("Fotarka");
    let folder = root.join(hash[..8].iter().map(|b| format!("{b:02x}")).collect::<String>());
    let target = folder.join(photo_name(source, quick));
    clean(&root, &folder, set.space);
    if !quick && fs::metadata(&target).is_ok_and(|m| m.len() == size) && (large || fs::read(&target).is_ok_and(|d| sha256(&d) == hash)) {
        // Still there from last time. Touch the folder so that it counts as just used.
        let mark = folder.join(format!("{}.tmp", std::process::id()));
        let _ = fs::write(&mark, b"").and_then(|_| fs::remove_file(&mark));
        return Ok(target);
    }
    let t = Tables::new();
    let data = if large { Vec::new() } else {
        if quick {
            let z = fs::read(source).map_err(unread)?;
            format::preview(&t, &z, total).or_else(|e| { let z = fotarka::repair::healed(source, Some(z)).ok_or(e)?; format::preview(&t, &z, z.len() as u64) })?
        } else { fotarka::repair::unpack(&t, source)?.0 }
    };
    let failed = |e: std::io::Error| format!("The photo can't be written to the temporary folder: {e}");
    fs::create_dir_all(&folder).map_err(failed)?;
    let part = folder.join(format!("{}.tmp", std::process::id()));
    let write = |from: &mut fotarka::repair::Healed| {
        let mut f = fs::File::create(&part)?;
        if large {
            from.seek(SeekFrom::Start(info.start as u64))?;
            let mut to = std::io::BufWriter::new(&mut f);
            if blocks::unpack(&t, info.kind, from, size, &mut to, &|_| true).map_err(std::io::Error::other)? != hash { return Err(std::io::Error::other("this file is damaged")) }
            to.flush()?;
        }
        f.write_all(&data)?;
        if let Ok(t) = fs::metadata(source).and_then(|m| m.modified()) { let _ = f.set_modified(t); }
        if large { f.sync_all()?; } // it is used again later without being compared
        drop(f);
        if target.exists() { remove(&target) }
        fs::rename(&part, &target)?;
        // Read-only: changes to this copy would be lost.
        let mut p = fs::metadata(&target)?.permissions();
        p.set_readonly(true);
        fs::set_permissions(&target, p)
    };
    let mut written = write(&mut from);
    if written.is_err() && large && from.heal() { written = write(&mut from) }
    if let Err(e) = written {
        let _ = fs::remove_file(&part);
        // Two double-clicks at once: the other one may have written the same photo.
        if large && !fs::metadata(&target).is_ok_and(|m| m.len() == size) || !large && !fs::read(&target).is_ok_and(|d| d == data) { return Err(failed(e)) }
    }
    Ok(target)
}

fn set(key: &str, value: &str) -> Result<(), String> {
    set_name(key, None, value)
}

fn set_name(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let (data, name) = (wide(value), name.map(wide));
    match unsafe { RegSetKeyValueW(USER, wide(key).as_ptr(), name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()), 1, data.as_ptr().cast(), data.len() as u32 * 2) } {
        0 => Ok(()),
        e => Err(format!("Windows refused the change (error {e}).")),
    }
}

/// For this user only; no administrator rights are needed.
fn register(s: &Settings) -> Result<(), String> {
    unregister()?;
    let class = format!("Software\\Classes\\{TYPE}");
    if s.menu { menu::register()?; }
    if s.viewer == "off" && !s.thumbnails && !s.menu { return Ok(()) }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let (exe, packer) = (me.display(), me.with_file_name("fka.exe"));
    set(&class, "Compressed photo or video")?;
    set(&format!("{class}\\DefaultIcon"), "%SystemRoot%\\System32\\imageres.dll,-72")?;
    if s.viewer != "off" {
        set(&format!("{class}\\shell"), "open")?;
        set(&format!("{class}\\shell\\open\\command"), &format!("\"{exe}\" \"%1\""))?;
    }
    if s.thumbnails {
        let server = format!("Software\\Classes\\CLSID\\{THUMBNAILS}");
        set(&server, "Fotarka thumbnails")?;
        set(&format!("{server}\\InprocServer32"), &me.with_file_name("fotarka_thumbs.dll").display().to_string())?;
        set_name(&format!("{server}\\InprocServer32"), Some("ThreadingModel"), "Both")?;
        set(&format!("{class}\\ShellEx\\{THUMBNAIL_KIND}"), THUMBNAILS)?;
    }
    // The choices for a .fka file, in a menu of their own.
    let icon = me.parent().and_then(|p| p.parent()).map(|p| p.join("Fotarka.exe")).filter(|p| p.exists()).unwrap_or_else(|| me.clone()).display().to_string();
    let mut own = vec![("Restore the original here", format!("\"{}\" unpack \"%1\"", packer.display()))];
    if s.viewer != "off" { for (text, option) in [("Open the full RAW photo", "--full"), ("Open a quick preview", "--quick")] { own.push((text, format!("\"{exe}\" {option} \"%1\""))) } }
    if s.menu { for (text, mode) in [("Check integrity", "check"), ("Repair damage", "repair"), ("Put in one archive", "join"), ("Add to an archive", "add")] { own.push((text, format!("\"{exe}\" --menu {mode} \"%1\""))) } }
    menu::submenu(&format!("{class}\\shell\\Fotarka"), &icon, &own)?;
    for e in PACKED { set(&format!("Software\\Classes\\.{e}"), TYPE)?; }
    unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) }
    Ok(())
}

fn unregister() -> Result<(), String> {
    menu::unregister();
    let value = |key: &str| {
        let (mut data, mut bytes) = ([0u16; 64], 128u32);
        let e = unsafe { RegGetValueW(USER, wide(key).as_ptr(), std::ptr::null(), 2, std::ptr::null_mut(), data.as_mut_ptr().cast(), &mut bytes) };
        (e, data)
    };
    for e in PACKED {
        let key = format!("Software\\Classes\\.{e}");
        let (found, data) = value(&key);
        if found == 0 && data.starts_with(&wide(TYPE)) {
            unsafe { RegDeleteTreeW(USER, wide(&key).as_ptr()) };
            // An older ARW Packer that is still set up opens its files again.
            if e == "arwz" && value(&format!("Software\\Classes\\{OLD_TYPE}")).0 == 0 { set(&key, OLD_TYPE)?; }
        }
    }
    unsafe {
        RegDeleteTreeW(USER, wide(format!("Software\\Classes\\{TYPE}")).as_ptr());
        RegDeleteTreeW(USER, wide(format!("Software\\Classes\\CLSID\\{THUMBNAILS}")).as_ptr());
        SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null());
    }
    Ok(())
}

/// Below normal: the computer stays quick for everything else.
fn low_priority() {
    unsafe { SetPriorityClass(GetCurrentProcess(), 0x4000) };
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    // Without this, a double-click on a file with an unforeseen problem would just do nothing.
    if std::panic::catch_unwind(run).is_err() {
        if std::env::var_os("FOTARKA_TEST").is_none() {
            unsafe { MessageBoxW(std::ptr::null_mut(), wide("This file could not be opened because of an unexpected error. Fotarka > Check integrity tells more about it.").as_ptr(), wide("Fotarka").as_ptr(), 0x30) };
        }
        std::process::exit(1);
    }
}

fn run() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let has = |x: &str| args.iter().any(|a| a == x);
    let file = args.iter().find(|a| !a.to_string_lossy().starts_with("--"));
    // For tests: no windows. "0" restores one photo; another number shows the folder until it is unused for so many seconds.
    let seconds = std::env::var("FOTARKA_TEST").ok().map(|v| v.parse::<u64>().unwrap_or(0));
    let test = seconds.is_some();
    let s = Settings::load();
    fotarka::pool::set_limit(s.threads);
    let quick = has("--quick") || s.quick && !has("--full");
    if has("--menu") { return menu::collect(&args) }
    let result = if has("--register") {
        register(&s)
    } else if has("--clean") {
        clean(&std::env::temp_dir().join("Fotarka"), Path::new(""), 0);
        view::tidy();
        Ok(())
    } else if has("--unregister") {
        unregister()
    } else if let Some(file) = file {
        unsafe { CoInitializeEx(std::ptr::null_mut(), 2 | 4) };
        // A whole folder is no photo: our window shows what is in it.
        let first = || { let mut z = Vec::new(); let f = fs::File::open(file).ok()?; let n = f.metadata().ok()?.len(); f.take(400).read_to_end(&mut z).ok()?; format::info(&z, n).ok() };
        if first().is_some_and(|i| i.kind == format::Kind::Archive) {
            let app = std::env::current_exe().ok().and_then(|m| Some(m.parent()?.parent()?.join("Fotarka.exe"))).filter(|a| a.exists());
            let started = test || app.is_some_and(|a| std::process::Command::new(a).arg("--open").arg(file).spawn().is_ok());
            if !started { unsafe { MessageBoxW(std::ptr::null_mut(), wide("This is an archive of a whole folder. Open it in Fotarka with Tools > Open an archive of a folder.").as_ptr(), wide("Fotarka").as_ptr(), 0x40) }; }
            return;
        }
        // A damaged file is not listed in the folder view; restoring it alone tells the user what is wrong.
        if s.low { low_priority() }
        // The folder view is for picture viewers. A video opens in its own default program.
        let inside = PathBuf::from(photo_name(Path::new(file), false));
        let (video, raw) = (is_video(&inside), is_raw(&inside));
        let viewer = if video { "default" } else { &s.viewer };
        // Some cameras store no preview: those photos are opened in full.
        let shown = |f: &str| { let mut z = Vec::new(); let f = fs::File::open(f).ok()?; let n = f.metadata().ok()?.len(); f.take(400).read_to_end(&mut z).ok()?; Some(format::info(&z, n).ok()?.preview) };
        let quick = quick && raw && file.to_str().and_then(|f| shown(f)).unwrap_or(true);
        if s.folder && !video && seconds != Some(0) && view::open(Path::new(file), quick, &s, seconds) { return }
        restore(Path::new(file), quick, &s).and_then(|photo| {
            if test || launch_photo(&photo, viewer) {
                Ok(())
            } else {
                Err("No program could open this file.".into())
            }
        }).map_err(|e| format!("{}\n\n{e}", file.to_string_lossy()))
    } else {
        Err("Double-click a .fka file to open it with this program.".into())
    };
    if let Err(e) = result {
        if !test {
            unsafe { MessageBoxW(std::ptr::null_mut(), wide(&e).as_ptr(), wide("Fotarka").as_ptr(), 0x30) };
        }
        std::process::exit(1);
    }
}
