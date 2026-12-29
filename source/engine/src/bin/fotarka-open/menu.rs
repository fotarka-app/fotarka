//! The right-click menu of Explorer for photos, videos and folders.
//! Windows starts this program once for every chosen file. The first one waits for the others, then opens one window.
use super::{set, set_name, wide, RegDeleteTreeW, USER};
use fotarka::kinds::{JPEGS, PICTURES, RAWS, VIDEOS};
use std::ffi::{c_void, OsString};
use std::io::Write;
use std::time::Duration;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(security: *const c_void, own: i32, name: *const u16) -> *mut c_void;
    fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    fn ReleaseMutex(h: *mut c_void) -> i32;
}

const NAME: &str = "Fotarka";
const OLD_NAME: &str = "ARWPacker"; // before 1.0: the menu would have everything twice

fn keys(name: &str) -> impl Iterator<Item = String> + '_ {
    RAWS.iter().chain(&JPEGS).chain(&PICTURES).chain(&VIDEOS).map(move |e| format!("Software\\Classes\\SystemFileAssociations\\.{e}\\shell\\{name}"))
        .chain(["", ".Archive", ".Check"].iter().map(move |k| format!("Software\\Classes\\Directory\\shell\\{name}{k}")))
}

pub fn register() -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let app = me.parent().and_then(|p| p.parent()).map(|p| p.join("Fotarka.exe")).filter(|p| p.exists()).unwrap_or_else(|| me.clone());
    remove(OLD_NAME);
    for k in keys(NAME) {
        let (text, mode) = if k.ends_with(".Check") { ("Check .fka files with Fotarka", "check") } else if k.ends_with(".Archive") { ("Archive in one file with Fotarka", "archive") } else { ("Compress with Fotarka", "pack") };
        set(&k, text)?;
        set_name(&k, Some("Icon"), &app.display().to_string())?;
        set_name(&k, Some("MultiSelectModel"), "Player")?;
        set(&format!("{k}\\command"), &format!("\"{}\" --menu {} \"%1\"", me.display(), mode))?;
    }
    Ok(())
}

pub fn unregister() { remove(NAME) }

fn remove(name: &str) {
    for k in keys(name) { unsafe { RegDeleteTreeW(USER, wide(k).as_ptr()) }; }
}

/// --menu MODE file...
pub fn collect(args: &[OsString]) {
    let mode = args.get(1).map_or("pack".into(), |m| m.to_string_lossy().into_owned());
    if !["pack", "archive", "check", "repair"].contains(&mode.as_str()) { return }
    let folder = std::env::temp_dir();
    let list = folder.join(format!("fotarka_menu_{mode}.txt"));
    unsafe {
        let mutex = |n: &str| CreateMutexW(std::ptr::null(), 0, wide(format!("Local\\FotarkaMenu{n}{mode}")).as_ptr());
        let (file, first) = (mutex("File"), mutex("First"));
        WaitForSingleObject(file, 10_000);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&list) {
            for a in &args[2..] { let _ = writeln!(f, "{}", a.to_string_lossy()); }
        }
        ReleaseMutex(file);
        if WaitForSingleObject(first, 0) & !0x80 != 0 { return } // another one collects
        let size = || std::fs::metadata(&list).map_or(0, |m| m.len());
        let (mut last, mut calm) = (size(), 0);
        let mine = folder.join(format!("fotarka_menu_{mode}_{}.txt", std::process::id()));
        let got = loop {
            std::thread::sleep(Duration::from_millis(100));
            WaitForSingleObject(file, 10_000);
            let now = size();
            calm = if now == last { calm + 1 } else { 0 };
            last = now;
            // Whoever comes after this starts a new list, and collects it.
            let done = (calm >= 7).then(|| { let r = std::fs::rename(&list, &mine).is_ok(); ReleaseMutex(first); r });
            ReleaseMutex(file);
            if let Some(d) = done { break d }
        };
        let app = std::env::current_exe().ok().and_then(|m| Some(m.parent()?.parent()?.join("Fotarka.exe")));
        if let (true, Some(app)) = (got, app) {
            if std::env::var_os("FOTARKA_TEST").is_none() { let _ = std::process::Command::new(app).args(["--do", &mode, "--list"]).arg(&mine).spawn(); }
        }
    }
}
