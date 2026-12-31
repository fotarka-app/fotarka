//! Lets .fka files be dragged from Explorer to programs that can't read them, such as Lightroom.
//!   fotarka-drag             waits in the background; one from another folder is replaced
//!   fotarka-drag --stop      ends it, if it runs from this folder (--stop-all: from any folder)
//!   fotarka-drag --startup on|off|gone      starts it with Windows, for this user (gone: only takes away our own entry)
//!
//! How it works: when something is dragged over one of the chosen programs, an invisible window is held under the mouse.
//! Windows tells it which files are dragged. Anything without .fka goes on to the program as usual. Packed files are
//! caught when they are let go, restored in the cache folder, and then dropped at the same place in the program.
#![windows_subsystem = "windows"]
use fotarka::{kinds::is_packed, settings::{self, Settings}};
use std::cell::RefCell;
use std::ffi::{c_void, OsString};
use std::io::{BufRead, Write};
use std::os::windows::{ffi::{OsStrExt, OsStringExt}, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

type P = *mut c_void;
#[repr(C)] #[derive(Clone, Copy, Default, PartialEq, Debug)] struct Point { x: i32, y: i32 }
#[repr(C)] #[derive(Clone, Copy, Default)] struct Rect { l: i32, t: i32, r: i32, b: i32 }
#[repr(C)] struct Class { size: u32, style: u32, run: extern "system" fn(P, u32, usize, isize) -> isize, a: i32, b: i32, instance: P, icon: P, cursor: P, brush: P, menu: *const u16, name: *const u16, small: P }
#[repr(C)] struct Message { window: P, message: u32, w: usize, l: isize, time: u32, at: Point, more: u32 }
#[repr(C)] struct Paint { dc: P, erase: i32, area: Rect, a: i32, b: i32, c: [u8; 32] }
#[repr(C)] struct Format { kind: u16, device: P, aspect: u32, index: i32, medium: u32 }
#[repr(C)] struct Medium { kind: u32, data: P, release: P }
#[repr(C)] struct Input { kind: u32, x: i32, y: i32, data: u32, flags: u32, time: u32, extra: usize }

#[repr(C)] struct ThreadInfo { size: u32, flags: u32, active: P, focus: P, capture: P, menu: P, moved: P, caret: P, area: Rect }

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(c: *const Class) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: P, menu: P, instance: P, data: P) -> P;
    fn DefWindowProcW(w: P, m: u32, a: usize, b: isize) -> isize;
    fn GetMessageW(m: *mut Message, w: P, a: u32, b: u32) -> i32;
    fn DispatchMessageW(m: *const Message) -> isize;
    fn PostMessageW(w: P, m: u32, a: usize, b: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> P;
    fn SetTimer(w: P, id: usize, ms: u32, f: P) -> usize;
    fn GetAsyncKeyState(k: i32) -> i16;
    fn GetGUIThreadInfo(thread: u32, i: *mut ThreadInfo) -> i32;
    fn ScreenToClient(w: P, p: *mut Point) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn GetCursorPos(p: *mut Point) -> i32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn GetTopWindow(w: P) -> P;
    fn GetWindow(w: P, what: u32) -> P;
    fn GetWindowRect(w: P, r: *mut Rect) -> i32;
    fn GetWindowLongPtrW(w: P, i: i32) -> isize;
    fn IsWindowVisible(w: P) -> i32;
    fn IsIconic(w: P) -> i32;
    fn GetWindowThreadProcessId(w: P, id: *mut u32) -> u32;
    fn SetWindowPos(w: P, after: P, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn ShowWindow(w: P, how: i32) -> i32;
    fn SetLayeredWindowAttributes(w: P, key: u32, alpha: u8, flags: u32) -> i32;
    fn SetProcessDpiAwarenessContext(c: isize) -> i32;
    fn GetDpiForWindow(w: P) -> u32;
    fn InvalidateRect(w: P, r: *const Rect, erase: i32) -> i32;
    fn BeginPaint(w: P, p: *mut Paint) -> P;
    fn EndPaint(w: P, p: *const Paint) -> i32;
    fn FillRect(dc: P, r: *const Rect, brush: P) -> i32;
    fn DrawTextW(dc: P, t: *const u16, n: i32, r: *mut Rect, how: u32) -> i32;
    fn SendInput(n: u32, i: *const Input, size: i32) -> u32;
    fn SetForegroundWindow(w: P) -> i32;
    fn LoadCursorW(i: P, name: usize) -> P;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(c: u32) -> P;
    fn CreateFontW(h: i32, w: i32, e: i32, o: i32, weight: i32, i: u32, u: u32, s: u32, set: u32, p: u32, c: u32, q: u32, f: u32, name: *const u16) -> P;
    fn SelectObject(dc: P, o: P) -> P;
    fn DeleteObject(o: P) -> i32;
    fn SetTextColor(dc: P, c: u32) -> u32;
    fn SetBkMode(dc: P, m: i32) -> i32;
}
#[link(name = "dwmapi")]
extern "system" { fn DwmGetWindowAttribute(w: P, what: u32, to: P, n: u32) -> i32; }
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(rights: u32, inherit: i32, id: u32) -> P;
    fn GetCurrentThreadId() -> u32;
    fn CloseHandle(h: P) -> i32;
    fn QueryFullProcessImageNameW(h: P, flags: u32, to: *mut u16, n: *mut u32) -> i32;
}
#[link(name = "ole32")]
extern "system" {
    fn OleInitialize(r: P) -> i32;
    fn RegisterDragDrop(w: P, target: P) -> i32;
    fn DoDragDrop(data: P, source: P, allowed: u32, effect: *mut u32) -> i32;
    fn ReleaseStgMedium(m: *mut Medium);
    fn CoTaskMemFree(p: P);
}
#[link(name = "shell32")]
extern "system" {
    fn DragQueryFileW(d: P, i: u32, to: *mut u16, n: u32) -> u32;
    fn ILCreateFromPathW(p: *const u16) -> P;
    fn SHCreateShellItemArrayFromIDLists(n: u32, lists: *const P, out: *mut P) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegSetKeyValueW(key: isize, sub: *const u16, name: *const u16, kind: u32, data: *const c_void, bytes: u32) -> i32;
    fn RegGetValueW(key: isize, sub: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: P, bytes: *mut u32) -> i32;
    fn RegDeleteKeyValueW(key: isize, sub: *const u16, name: *const u16) -> i32;
}

/// Also the name in ARW Packer: only one helper may run, so a newer one takes the place of an older one.
const CLASS: &str = "ARWPackerDrag";
const NOTE: &str = "FotarkaDragNote";
const HANDED: u32 = 0x8001; // our message: files were let go over the program
const COPY: u32 = 1;
const HALF: i32 = 90; // half the size of the invisible window

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> { s.as_ref().encode_wide().chain([0]).collect() }

/// What is going on. The mouse is looked at some times per second; nothing listens in between.
#[derive(PartialEq, Debug)]
enum Step { Idle, Held, Asking(Instant), Caught, Passed }

struct State {
    step: Step,
    probe: P, note: P,
    programs: Vec<String>,
    files: Vec<PathBuf>,       // the packed files and all others that are dragged
    program: P,                // the window they were held over
    at: Point,
    text: String,
    work: Option<Work>,
    hide: Option<Instant>,
    up: Option<Instant>,       // since when the button is up
}

/// Restoring in the background. Dragged folders may hold packed files too.
struct Work { child: Child, lines: Receiver<String>, list: PathBuf, all: Vec<PathBuf>, places: Vec<(PathBuf, PathBuf)>, bad: Vec<String>, count: usize, done: usize, program: P, at: Point, began: Instant }

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> { STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f))) }

fn log(text: &str) {
    // Only for tests.
    if let Some(p) = std::env::var_os("FOTARKA_DRAG_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(p) { let _ = writeln!(f, "{text}"); }
    }
}

fn program_of(w: P) -> String { path_of(w).file_name().map_or(String::new(), |n| n.to_string_lossy().to_lowercase()) }

fn path_of(w: P) -> PathBuf {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(w, &mut id);
        let h = OpenProcess(0x1000, 0, id);
        if h.is_null() { return PathBuf::new() }
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n);
        CloseHandle(h);
        if ok == 0 { return PathBuf::new() }
        PathBuf::from(OsString::from_wide(&b[..n as usize]))
    }
}

/// The window under a point, as if ours were not there.
fn under(at: Point, ours: [P; 2]) -> P {
    unsafe {
        let mut w = GetTopWindow(null_mut());
        while !w.is_null() {
            let (mut r, mut cloaked) = (Rect::default(), 0u32);
            if !ours.contains(&w) && IsWindowVisible(w) != 0 && IsIconic(w) == 0 && GetWindowLongPtrW(w, -20) & 0x20 == 0 // not one that clicks go through
                && GetWindowRect(w, &mut r) != 0 && at.x >= r.l && at.x < r.r && at.y >= r.t && at.y < r.b
                && (DwmGetWindowAttribute(w, 14, (&mut cloaked as *mut u32).cast(), 4) != 0 || cloaked == 0) { return w }
            w = GetWindow(w, 2);
        }
    }
    null_mut()
}

fn cursor() -> Point { let mut p = Point::default(); unsafe { GetCursorPos(&mut p) }; p }
fn button_down() -> bool { unsafe { GetAsyncKeyState(if GetSystemMetrics(23) != 0 { 2 } else { 1 }) < 0 } }

fn place_probe(probe: P, at: Point) { unsafe { SetWindowPos(probe, -1isize as P, at.x - HALF, at.y - HALF, HALF * 2, HALF * 2, 0x10 | 0x40) }; }
fn hide(w: P) { unsafe { ShowWindow(w, 0) }; }

/// Moves the mouse by nothing: a drag looks again at what is under it.
fn nudge() {
    let i = Input { kind: 0, x: 0, y: 0, data: 0, flags: 1, time: 0, extra: 0 };
    unsafe { SendInput(1, &i, std::mem::size_of::<Input>() as i32) };
}

fn tick(s: &mut State) {
    let (down, at) = (button_down(), cursor());
    if s.hide.is_some_and(|h| h < Instant::now()) { s.hide = None; hide(s.note) }
    if !down {
        // Letting go over our window arrives as a drop of its own, maybe a little later.
        if s.step != Step::Idle && s.up.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(400) { s.step = Step::Idle; hide(s.probe); }
        return;
    }
    if s.up.take().is_some() { s.step = Step::Idle; hide(s.probe) } // pressed again
    let ours = [s.probe, s.note];
    let over = |s: &State| { let w = under(at, ours); let p = program_of(w); (w, s.programs.contains(&p)) };
    match s.step {
        Step::Idle => {
            let set = Settings::load();
            s.programs = set.programs;
            // Only what is dragged from somewhere else matters: not the work inside the program.
            s.step = if set.drag && s.work.is_none() && !over(s).1 { Step::Held } else { Step::Passed };
        }
        Step::Held => if let (w, true) = over(s) {
            s.program = w;
            s.files.clear();
            place_probe(s.probe, at);
            nudge();
            s.step = Step::Asking(Instant::now());
        },
        Step::Asking(since) => {
            place_probe(s.probe, at);
            // Not a drag of files: a scroll bar, or marked text.
            if since.elapsed() > Duration::from_millis(500) { hide(s.probe); s.step = Step::Passed }
        }
        Step::Caught => match over(s) {
            (w, true) => { s.program = w; place_probe(s.probe, at) }
            _ => { hide(s.probe); s.step = Step::Held }
        },
        Step::Passed => {}
    }
}

/// Does this drag hold packed files? A folder counts when there is one in it.
fn packed(p: &Path, depth: usize) -> bool {
    if is_packed(p) { return true }
    if depth > 16 || !p.is_dir() { return false }
    std::fs::read_dir(p).is_ok_and(|d| d.flatten().take(20_000).any(|e| {
        let folder = e.file_type().is_ok_and(|t| t.is_dir());
        if folder { !settings::is_cache(&e.file_name()) && packed(&e.path(), depth + 1) } else { is_packed(&e.path()) }
    }))
}

fn say(s: &mut State, text: String, seconds: u64) {
    log(&format!("note {text}"));
    s.text = text;
    s.hide = (seconds > 0).then(|| Instant::now() + Duration::from_secs(seconds));
    unsafe {
        let k = GetDpiForWindow(s.note).max(96) as i32;
        let (w, h) = (430 * k / 96, 74 * k / 96);
        SetWindowPos(s.note, -1isize as P, s.at.x + 24, s.at.y + 24, w, h, 0x10 | 0x40);
        InvalidateRect(s.note, null(), 1);
    }
}

/// The files were let go: start restoring them.
fn begin(s: &mut State) {
    let files = std::mem::take(&mut s.files);
    if files.is_empty() || s.work.is_some() { return }
    let made = (|| -> Result<Work, String> {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut c = Command::new(me.with_file_name("fka.exe"));
        c.args(["cache", "--lines"]);
        // Many files don't fit in a command line, and folders are searched by the program itself.
        let list = std::env::temp_dir().join(format!("fotarka_drag_{}.txt", std::process::id()));
        let mut text = String::new();
        for f in &files {
            if f.is_dir() { c.arg(f); } else if is_packed(f) { let f = f.to_string_lossy(); text += &format!("{f}\t{f}\n"); }
        }
        std::fs::write(&list, text).map_err(|e| e.to_string())?;
        c.arg("--list").arg(&list);
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().map_err(|e| format!("fka.exe can't be started: {e}"))?;
        let (to, lines) = channel();
        let out = child.stdout.take().ok_or("no output")?;
        std::thread::spawn(move || for l in std::io::BufReader::new(out).lines().map_while(Result::ok) { if to.send(l).is_err() { break } });
        Ok(Work { child, lines, list, all: files, places: Vec::new(), bad: Vec::new(), count: 0, done: 0, program: s.program, at: s.at, began: Instant::now() })
    })();
    match made { Ok(w) => s.work = Some(w), Err(e) => say(s, e, 8) }
}

/// Follows the restoring. When everything is there, returns what to drop, and where.
fn follow(s: &mut State) -> Option<(Vec<PathBuf>, P, Point)> {
    let w = s.work.as_mut()?;
    let ended = loop {
        match w.lines.try_recv() {
            Ok(l) => {
                let e: Vec<&str> = l.split('\t').collect();
                match e[0] {
                    "start" => w.count = e.get(1).and_then(|n| n.parse().ok()).unwrap_or(0),
                    "ok" if e.len() > 5 => { w.places.push((e[1].into(), e[5].into())); w.done += 1 }
                    "skip" if e.len() > 2 => { w.places.push((e[1].into(), e[2].into())); w.done += 1 }
                    "fail" => { w.bad.push(e[1..].join(": ")); w.done += 1 }
                    _ => {}
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => break false,
            Err(_) => break true,
        }
    };
    if !ended {
        if w.began.elapsed() > Duration::from_millis(400) {
            let text = format!("Restoring for the other program: {} of {}\nClick here to stop.", w.done, w.count);
            if text != s.text { say(s, text, 0) }
        }
        return None;
    }
    let mut w = s.work.take()?;
    let _ = w.child.wait();
    let _ = std::fs::remove_file(&w.list);
    log(&format!("restored {} bad {} in {} ms", w.places.len(), w.bad.len(), w.began.elapsed().as_millis()));
    if w.done < w.count { say(s, "Stopped. Nothing was handed over.".into(), 4); return None }
    if let Some(b) = w.bad.first() {
        let text = format!("{} file(s) can't be restored: {b}", w.bad.len());
        say(s, text, 12);
        if w.places.is_empty() { return None }
    } else { hide(s.note); s.text.clear(); }
    Some((to_drop(&w.all, &w.places), w.program, w.at))
}

/// Files are replaced by their restored copies. A folder becomes every folder that holds photos, because programs don't
/// always look into subfolders.
fn to_drop(all: &[PathBuf], places: &[(PathBuf, PathBuf)]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for f in all {
        if f.is_dir() {
            let mut folders: Vec<_> = places.iter().filter(|p| p.0.starts_with(f)).filter_map(|p| p.1.parent()).map(PathBuf::from).collect();
            others(f, 0, &mut folders);
            folders.sort();
            out.extend(folders);
        } else if is_packed(f) {
            out.extend(places.iter().filter(|p| p.0 == *f).map(|p| p.1.clone()));
        } else { out.push(f.clone()) }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// Folders with photos that are not packed.
fn others(f: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    use fotarka::kinds::*;
    let mut found = false;
    for e in std::fs::read_dir(f).into_iter().flatten().flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < 16 && !settings::is_cache(&e.file_name()) { others(&p, depth + 1, out) }
        } else { found |= is_raw(&p) || is_picture(&p) || is_video(&p) }
    }
    if found { out.push(f.to_path_buf()) }
}

// -- the two sides of a drag, as Windows wants them: tables of functions
type Guid = [u8; 16];
const UNKNOWN: Guid = [0, 0, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const TARGET: Guid = [0x22, 1, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const SOURCE: Guid = [0x21, 1, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const DATA: Guid = [0x0E, 1, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const DATA_OF_ITEMS: Guid = [0x9F, 0xBD, 0xC0, 0xB8, 0x24, 0xED, 0x5C, 0x45, 0x83, 0xE6, 0xD5, 0x39, 0x0C, 0x4F, 0xE8, 0xC4];

fn ask(this: P, id: *const Guid, out: *mut P, known: Guid) -> i32 {
    unsafe { if *id == UNKNOWN || *id == known { *out = this; 0 } else { *out = null_mut(); 0x8000_4002u32 as i32 } }
}
extern "system" fn ask_target(this: P, id: *const Guid, out: *mut P) -> i32 { ask(this, id, out, TARGET) }
extern "system" fn ask_source(this: P, id: *const Guid, out: *mut P) -> i32 { ask(this, id, out, SOURCE) }
extern "system" fn keep(_: P) -> u32 { 1 } // these objects are never freed

#[repr(C)]
struct TargetTable {
    ask: extern "system" fn(P, *const Guid, *mut P) -> i32, add: extern "system" fn(P) -> u32, release: extern "system" fn(P) -> u32,
    enter: extern "system" fn(P, P, u32, Point, *mut u32) -> i32, over: extern "system" fn(P, u32, Point, *mut u32) -> i32,
    leave: extern "system" fn(P) -> i32, dropped: extern "system" fn(P, P, u32, Point, *mut u32) -> i32,
}
static TARGET_TABLE: TargetTable = TargetTable { ask: ask_target, add: keep, release: keep, enter, over, leave, dropped };
#[allow(dead_code)] // Windows reads it
struct Thing<T: 'static>(&'static T);
static TARGET_THING: Thing<TargetTable> = Thing(&TARGET_TABLE);

fn files_of(data: P) -> Vec<PathBuf> {
    let f = Format { kind: 15, device: null_mut(), aspect: 1, index: -1, medium: 1 };
    let mut m = Medium { kind: 0, data: null_mut(), release: null_mut() };
    let mut out = Vec::new();
    unsafe {
        let table = *(data as *const *const P);
        let get: extern "system" fn(P, *const Format, *mut Medium) -> i32 = std::mem::transmute(*table.add(3));
        if get(data, &f, &mut m) != 0 { return out }
        for i in 0..DragQueryFileW(m.data, u32::MAX, null_mut(), 0) {
            let mut b = vec![0u16; DragQueryFileW(m.data, i, null_mut(), 0) as usize + 1];
            let n = DragQueryFileW(m.data, i, b.as_mut_ptr(), b.len() as u32);
            out.push(OsString::from_wide(&b[..n as usize]).into());
        }
        ReleaseStgMedium(&mut m);
    }
    out
}

extern "system" fn enter(_: P, data: P, _: u32, _: Point, effect: *mut u32) -> i32 {
    let files = files_of(data);
    let ours = files.iter().any(|f| packed(f, 0));
    log(&format!("enter {} file(s), packed {ours}", files.len()));
    with(|s| {
        if ours { s.files = files; s.step = Step::Caught } else { s.step = Step::Passed; hide(s.probe) }
    });
    unsafe { *effect = if ours { *effect & COPY } else { 0 } };
    0
}
extern "system" fn over(_: P, _: u32, _: Point, effect: *mut u32) -> i32 {
    let ours = with(|s| !s.files.is_empty()).unwrap_or(false);
    unsafe { *effect = if ours { *effect & COPY } else { 0 } };
    0
}
extern "system" fn leave(_: P) -> i32 { 0 }
extern "system" fn dropped(_: P, _: P, _: u32, at: Point, effect: *mut u32) -> i32 {
    log("dropped");
    with(|s| { s.at = at; s.step = Step::Idle; hide(s.probe); unsafe { PostMessageW(s.probe, HANDED, 0, 0) } });
    unsafe { *effect &= COPY };
    0
}

#[repr(C)]
struct SourceTable {
    ask: extern "system" fn(P, *const Guid, *mut P) -> i32, add: extern "system" fn(P) -> u32, release: extern "system" fn(P) -> u32,
    go_on: extern "system" fn(P, i32, u32) -> i32, feedback: extern "system" fn(P, u32) -> i32,
}
static SOURCE_TABLE: SourceTable = SourceTable { ask: ask_source, add: keep, release: keep, go_on, feedback };
static SOURCE_THING: Thing<SourceTable> = Thing(&SOURCE_TABLE);
thread_local! { static SINCE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; static TAKES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Our own drag has no button that is held: it stays over the program for a moment, then drops.
extern "system" fn go_on(_: P, escape: i32, _: u32) -> i32 {
    if escape != 0 { return 0x40101 }
    let since = SINCE.get().unwrap_or_else(|| { let n = Instant::now(); SINCE.set(Some(n)); n });
    // As soon as the program shows that it takes files; it gets a while for that.
    let wait = if TAKES.get() { 250 } else { 2500 };
    if since.elapsed() > Duration::from_millis(wait) { 0x40100 } else { 0 }
}
extern "system" fn feedback(_: P, e: u32) -> i32 { TAKES.set(e & 0xFFFF != 0); 0x40102 }

fn hand_over(files: &[PathBuf], program: P, at: Point, ours: [P; 2]) -> bool {
    unsafe {
        // Something else may be in front by now.
        if program_of(under(at, ours)) != program_of(program) { SetForegroundWindow(program); std::thread::sleep(Duration::from_millis(300)) }
        if program_of(under(at, ours)) != program_of(program) { return false }
        let lists: Vec<P> = files.iter().map(|f| ILCreateFromPathW(wide(f).as_ptr())).collect();
        let (mut array, mut data, mut effect, mut result) = (null_mut(), null_mut(), 0, 0);
        if !lists.is_empty() && lists.iter().all(|l| !l.is_null()) && SHCreateShellItemArrayFromIDLists(lists.len() as u32, lists.as_ptr(), &mut array) >= 0 {
            let table = *(array as *const *const P);
            let bind: extern "system" fn(P, P, *const Guid, *const Guid, *mut P) -> i32 = std::mem::transmute(*table.add(3));
            if bind(array, null_mut(), &DATA_OF_ITEMS, &DATA, &mut data) >= 0 {
                let before = cursor();
                SetCursorPos(at.x, at.y);
                SINCE.set(None);
                TAKES.set(false);
                // The drag only goes on when its own hidden window hears from the mouse. No button is held, so we tell it.
                let me = GetCurrentThreadId();
                let end = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let stop = end.clone();
                let mover = std::thread::spawn(move || while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    let mut g: ThreadInfo = std::mem::zeroed();
                    g.size = std::mem::size_of::<ThreadInfo>() as u32;
                    if GetGUIThreadInfo(me, &mut g) != 0 && !g.capture.is_null() {
                        let mut p = at;
                        ScreenToClient(g.capture, &mut p);
                        PostMessageW(g.capture, 0x200, 1, (p.y as isize) << 16 | (p.x as isize & 0xFFFF));
                    }
                    std::thread::sleep(Duration::from_millis(30));
                });
                result = DoDragDrop(data, (&raw const SOURCE_THING) as P, COPY, &mut effect);
                end.store(true, std::sync::atomic::Ordering::SeqCst);
                let _ = mover.join();
                if before != at { SetCursorPos(before.x, before.y); }
            }
        }
        for x in [data, array] { if !x.is_null() { let release: extern "system" fn(P) -> u32 = std::mem::transmute(*(*(x as *const *const P)).add(2)); release(x); } }
        for l in lists { CoTaskMemFree(l) }
        log(&format!("handed over {files:?} result {result:x} effect {effect}"));
        result == 0x40100 && effect != 0
    }
}

extern "system" fn run(w: P, m: u32, a: usize, b: isize) -> isize {
    match m {
        0x113 => { // timer
            with(tick);
            if let Some((files, program, at)) = with(follow).flatten() {
                let ours = with(|s| [s.probe, s.note]).unwrap_or([null_mut(); 2]);
                // Without holding our state: messages arrive during the drag.
                if !hand_over(&files, program, at, ours) {
                    let place = files.first().and_then(|f| f.parent()).map_or(String::new(), |p| p.display().to_string());
                    with(|s| say(s, format!("The program didn't accept the files. The restored files are in {place}"), 12));
                }
            }
            0
        }
        HANDED => { with(begin); 0 }
        0x201 => { with(|s| match &mut s.work { Some(k) => drop(k.child.stdin.take()), None => { s.hide = None; hide(s.note) } }); 0 } // click on the note
        0x0F => unsafe {
            let mut p: Paint = std::mem::zeroed();
            let dc = BeginPaint(w, &mut p);
            let text = with(|s| if w == s.note { s.text.clone() } else { String::new() }).unwrap_or_default();
            if !text.is_empty() {
                let k = GetDpiForWindow(w).max(96) as i32;
                let mut r = Rect::default();
                GetWindowRect(w, &mut r);
                let mut r = Rect { l: 0, t: 0, r: r.r - r.l, b: r.b - r.t };
                let brush = CreateSolidBrush(0x2A2A2A);
                FillRect(dc, &r, brush);
                DeleteObject(brush);
                let font = CreateFontW(-15 * k / 96, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
                let old = SelectObject(dc, font);
                SetTextColor(dc, 0xF0F0F0);
                SetBkMode(dc, 1);
                r = Rect { l: 14 * k / 96, t: 10 * k / 96, r: r.r - 14 * k / 96, b: r.b - 8 * k / 96 };
                DrawTextW(dc, wide(&text).as_ptr(), -1, &mut r, 0x10 | 0x800); // several lines, no special &
                SelectObject(dc, old);
                DeleteObject(font);
            }
            EndPaint(w, &p);
            0
        },
        0x10 => { unsafe { PostQuitMessage(0) }; 0 } // asked to stop
        _ => unsafe { DefWindowProcW(w, m, a, b) },
    }
}

/// Tests have a helper of their own.
fn class() -> String { if std::env::var_os("FOTARKA_SETTINGS").is_some() { format!("{CLASS}Test") } else { CLASS.into() } }

fn running() -> P { unsafe { FindWindowW(wide(class()).as_ptr(), null()) } }

/// Does this window belong to a program in our own folder?
fn is_ours(w: P) -> bool {
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    !w.is_null() && me.is_some() && path_of(w).canonicalize().ok() == me
}

fn stop_running(all: bool) {
    for _ in 0..40 {
        let w = running();
        if w.is_null() || !all && !is_ours(w) { return }
        unsafe { PostMessageW(w, 0x10, 0, 0) };
        std::thread::sleep(Duration::from_millis(50));
    }
}

const OLD_NAME: &str = "ARW Packer drag";

/// ARW Packer's helper started with Windows: then ours does from now on.
fn take_over() {
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let mut n = 0u32;
    if unsafe { RegGetValueW(0x8000_0001u32 as i32 as isize, key.as_ptr(), wide(OLD_NAME).as_ptr(), 2, null_mut(), null_mut(), &mut n) } == 0 { startup("on"); }
}

/// With Windows, for this user only.
fn startup(what: &str) -> bool {
    let (user, key, name) = (0x8000_0001u32 as i32 as isize, wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), wide("Fotarka drag"));
    let old = wide(OLD_NAME);
    unsafe {
        let Ok(me) = std::env::current_exe() else { return false };
        let v = wide(format!("\"{}\"", me.display()));
        if what == "gone" {
            let (mut b, mut n) = ([0u16; 1024], 2048u32);
            if RegGetValueW(user, key.as_ptr(), name.as_ptr(), 2, null_mut(), b.as_mut_ptr().cast(), &mut n) != 0 || String::from_utf16_lossy(&b[..n as usize / 2]).to_lowercase() != String::from_utf16_lossy(&v).to_lowercase() { return true }
        }
        if what != "gone" { RegDeleteKeyValueW(user, key.as_ptr(), old.as_ptr()); }
        if what != "on" { return matches!(RegDeleteKeyValueW(user, key.as_ptr(), name.as_ptr()), 0 | 2) }
        RegSetKeyValueW(user, key.as_ptr(), name.as_ptr(), 1, v.as_ptr().cast(), v.len() as u32 * 2) == 0
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--startup") { std::process::exit(!startup(args.get(1).map_or("off", |v| v)) as i32) }
    if args.first().is_some_and(|a| a.starts_with("--stop")) { return stop_running(args[0] == "--stop-all") }
    if class() == CLASS { take_over() }
    if is_ours(running()) { return }
    stop_running(true);
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        if OleInitialize(null_mut()) < 0 { std::process::exit(1) }
        let (name, note) = (wide(class()), wide(NOTE));
        for n in [&name, &note] {
            let c = Class { size: std::mem::size_of::<Class>() as u32, style: 0, run, a: 0, b: 0, instance: null_mut(), icon: null_mut(), cursor: LoadCursorW(null_mut(), 32512), brush: null_mut(), menu: null(), name: n.as_ptr(), small: null_mut() };
            RegisterClassExW(&c);
        }
        // On top, not in the taskbar, never active, see-through.
        let make = |n: &Vec<u16>, alpha: u8| { let w = CreateWindowExW(0x0808_0088, n.as_ptr(), wide("Fotarka").as_ptr(), 0x8000_0000, 0, 0, 10, 10, null_mut(), null_mut(), null_mut(), null_mut()); SetLayeredWindowAttributes(w, 0, alpha, 2); w };
        let (probe, note) = (make(&name, 1), make(&note, 240));
        STATE.with(|s| *s.borrow_mut() = Some(State { step: Step::Idle, probe, note, programs: Vec::new(), files: Vec::new(), program: null_mut(), at: Point::default(), text: String::new(), work: None, hide: None, up: None }));
        if RegisterDragDrop(probe, (&raw const TARGET_THING) as P) < 0 { std::process::exit(1) }
        SetTimer(probe, 1, 30, null_mut());
        log("ready");
        let mut m: Message = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { DispatchMessageW(&m); }
        with(|s| if let Some(w) = &mut s.work { drop(w.child.stdin.take()) });
    }
}
