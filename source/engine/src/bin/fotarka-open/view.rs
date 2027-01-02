//! Shows a whole folder of .fka files as ARW photos. Windows lists every photo at once, but asks us for the content
//! only when a program opens one (the "Cloud Files" feature that OneDrive also uses).
use crate::{is_photo, launch_photo, photo_name, remove, wide};
use fotarka::{coder::Tables, format, kinds::{is_packed, is_raw, is_video}, settings::Settings, sha256::sha256};
use std::collections::HashMap;
use std::ffi::{c_void, OsString};
use std::fs;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const _: () = assert!(std::mem::size_of::<Transfer>() == 40 && std::mem::size_of::<CallbackInfo>() == 152 && std::mem::size_of::<Placeholder>() == 88);

#[repr(C)]
struct Registration { size: u32, name: *const u16, version: *const u16, root_id: *const c_void, root_len: u32, file_id: *const c_void, file_len: u32, provider: [u8; 16] }
#[repr(C)]
struct Policies { size: u32, hydration: [u16; 2], population: [u16; 2], in_sync: u32, hard_link: u32, management: u32 }
#[repr(C)]
struct CallbackInfo {
    size: u32, connection: i64, context: *mut c_void, volume_guid: *const u16, volume_dos: *const u16, serial: u32, root_file: i64,
    root_id: *const c_void, root_len: u32, file: i64, file_size: i64, file_id: *const u32, file_len: u32, path: *const u16, transfer: i64,
    priority: u8, correlation: *const c_void, process: *const c_void, request: i64,
}
type Callback = unsafe extern "system" fn(*const CallbackInfo, *const c_void);
#[repr(C)]
struct CallbackEntry { kind: u32, run: Option<Callback> }
#[repr(C)]
struct Placeholder { name: *const u16, times: [i64; 4], attributes: u32, size: i64, id: *const u32, id_len: u32, flags: u32, result: i32, usn: i64 }
#[repr(C)]
struct Operation { size: u32, kind: u32, connection: i64, transfer: i64, correlation: *const c_void, status: *const c_void, request: i64 }
#[repr(C)]
struct Transfer { size: u32, _pad: u32, flags: u32, status: i32, buffer: *const u8, offset: i64, length: i64 }

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn CreateMutexW(security: *const c_void, owner: i32, name: *const u16) -> *mut c_void;
    fn CreateEventW(security: *const c_void, manual: i32, set: i32, name: *const u16) -> *mut c_void;
    fn SetEvent(event: *mut c_void) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetLastError() -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, how: u32, flags: u32, template: *mut c_void) -> *mut c_void;
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> *mut c_void;
    fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry) -> i32;
}
#[repr(C)]
struct ProcessEntry { size: u32, usage: u32, id: u32, heap: usize, module: u32, threads: u32, parent: u32, priority: i32, flags: u32, name: [u16; 260] }

/// The functions are looked up when needed, so the program also starts on Windows versions without them.
struct Api {
    register: unsafe extern "system" fn(*const u16, *const Registration, *const Policies, u32) -> i32,
    unregister: unsafe extern "system" fn(*const u16) -> i32,
    connect: unsafe extern "system" fn(*const u16, *const CallbackEntry, *const c_void, u32, *mut i64) -> i32,
    disconnect: unsafe extern "system" fn(i64) -> i32,
    create: unsafe extern "system" fn(*const u16, *mut Placeholder, u32, u32, *mut u32) -> i32,
    execute: unsafe extern "system" fn(*const Operation, *mut Transfer) -> i32,
    dehydrate: unsafe extern "system" fn(*mut c_void, i64, i64, u32, *mut c_void) -> i32,
}

impl Api {
    fn load() -> Option<Api> {
        unsafe {
            let m = LoadLibraryExW(wide("cldapi.dll").as_ptr(), std::ptr::null_mut(), 0x800); // from System32 only
            if m.is_null() { return None }
            macro_rules! get { ($n:literal) => {{ let p = GetProcAddress(m, concat!($n, "\0").as_ptr()); if p.is_null() { return None } std::mem::transmute(p) }} }
            Some(Api { register: get!("CfRegisterSyncRoot"), unregister: get!("CfUnregisterSyncRoot"), connect: get!("CfConnectSyncRoot"),
                       disconnect: get!("CfDisconnectSyncRoot"), create: get!("CfCreatePlaceholders"), execute: get!("CfExecute"),
                       dehydrate: get!("CfDehydratePlaceholder") })
        }
    }
}

struct Job { connection: i64, transfer: i64, request: i64, index: usize, size: i64 }

#[derive(Clone, PartialEq)]
struct Photo { source: PathBuf, name: OsString, length: u64, changed: u64, quick: usize, small: usize }

struct State<'a> {
    set: &'a Settings,
    quick: bool,
    jobs: Mutex<(Vec<Job>, bool)>,          // waiting requests, and whether we are closing
    wake: Condvar,
    photos: Mutex<Vec<Photo>>,              // the index is what Windows gives back to us
    ready: Mutex<Vec<(PathBuf, u64)>>,      // restored photos, oldest first
    ahead: Mutex<Ahead>,                    // neighbours, restored before they are asked for
    used: Mutex<(Instant, usize)>,          // last request, and how many are being answered
}

#[derive(Default)]
struct Ahead {
    wanted: Vec<usize>,                     // still to do, most useful last
    busy: Vec<usize>,                       // being restored now
    done: Vec<(usize, Vec<u8>)>,
}

unsafe extern "system" fn fetch(info: *const CallbackInfo, _: *const c_void) {
    let (i, state) = (&*info, &*((*info).context as *const State));
    let index = if i.file_len == 4 { i.file_id.read_unaligned() as usize } else { usize::MAX };
    state.jobs.lock().unwrap().0.push(Job { connection: i.connection, transfer: i.transfer, request: i.request, index, size: i.file_size });
    state.wake.notify_one();
}

unsafe extern "system" fn cancel(info: *const CallbackInfo, _: *const c_void) {
    let (i, state) = (&*info, &*((*info).context as *const State));
    state.jobs.lock().unwrap().0.retain(|j| j.transfer != i.transfer);
}

fn answer(api: &Api, job: &Job, data: Option<&[u8]>) -> bool {
    let op = Operation { size: std::mem::size_of::<Operation>() as u32, kind: 0, connection: job.connection, transfer: job.transfer,
                         correlation: std::ptr::null(), status: std::ptr::null(), request: job.request };
    let send = |status: i32, buffer: *const u8, offset: i64, length: i64| {
        let mut t = Transfer { size: std::mem::size_of::<Transfer>() as u32, _pad: 0, flags: 0, status, buffer, offset, length };
        unsafe { (api.execute)(&op, &mut t) >= 0 }
    };
    match data {
        Some(d) => d.chunks(4 << 20).enumerate().all(|(k, c)| send(0, c.as_ptr(), (k as i64) << 22, c.len() as i64)),
        None => send(0xC000CF06u32 as i32, std::ptr::null(), 0, job.size),
    }
}

fn read(state: &State, t: &Tables, index: usize) -> Option<Vec<u8>> {
    let p = state.photos.lock().unwrap().get(index)?.clone();
    if state.quick {
        // The list was made without knowing the exact size of the previews: fill up with zeros, which JPEG readers ignore.
        let mut j = format::preview(t, &start(&p.source, p.small)?, p.length).ok()?;
        if j.len() > p.quick { return None }
        j.resize(p.quick, 0);
        return Some(j);
    }
    fotarka::repair::unpack(t, &p.source).ok().map(|d| d.0)
}

fn start(file: &Path, bytes: usize) -> Option<Vec<u8>> {
    let mut d = Vec::with_capacity(bytes);
    fs::File::open(file).and_then(|f| f.take(bytes as u64).read_to_end(&mut d)).ok()?;
    Some(d)
}

/// Plans the photos around this one, in the order of their names.
fn look_ahead(state: &State, folder: &Path, index: usize) {
    if state.set.ahead + state.set.behind == 0 { return }
    let photos = state.photos.lock().unwrap();
    let Some(name) = photos.get(index).map(|p| key(&p.name)) else { return };
    // A photo that was replaced is listed twice: its last entry counts.
    let list: std::collections::BTreeMap<String, usize> = photos.iter().enumerate().map(|(i, p)| (key(&p.name), i)).collect();
    let next: Vec<usize> = list.range(name.clone()..).skip(1).take(state.set.ahead).map(|x| *x.1).collect();
    let before: Vec<usize> = list.range(..name).rev().take(state.set.behind).map(|x| *x.1).collect();
    let ready = state.ready.lock().unwrap();
    let new = |i: &usize| !ready.iter().any(|r| r.0 == folder.join(&photos[*i].name));
    let near: Vec<usize> = next.iter().skip(1).rev().chain(before.iter().rev()).chain(next.first()).copied().filter(new).collect();
    let mut a = state.ahead.lock().unwrap();
    a.done.retain(|d| near.contains(&d.0));
    a.wanted = near.into_iter().filter(|i| !a.done.iter().any(|d| d.0 == *i) && !a.busy.contains(i)).collect();
}

fn serve(api: &Api, state: &State, folder: &Path, t: &Tables, cap: u64) {
    loop {
        let job = {
            let mut q = state.jobs.lock().unwrap();
            loop {
                if q.1 { return }
                // The newest request first: that is the photo the user is waiting for.
                if let Some(j) = q.0.pop() { break Some(j) }
                // Nothing to answer: prepare a neighbour. One at a time, so a request finds a free worker.
                let mut a = state.ahead.lock().unwrap();
                if a.busy.is_empty() {
                    if let Some(i) = a.wanted.pop() { a.busy.push(i); break None }
                }
                drop(a);
                q = state.wake.wait(q).unwrap();
            }
        };
        let Some(job) = job else {
            let index = state.ahead.lock().unwrap().busy[0];
            let data = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(state, t, index))).ok().flatten();
            let mut a = state.ahead.lock().unwrap();
            a.busy.clear();
            if let Some(d) = data { a.done.push((index, d)) }
            if a.done.len() > state.set.ahead + state.set.behind { a.done.remove(0); }
            drop(a);
            let _q = state.jobs.lock().unwrap(); // so that no worker misses this between checking and waiting
            state.wake.notify_all();
            continue;
        };
        { let mut u = state.used.lock().unwrap(); *u = (Instant::now(), u.1 + 1) }
        let data = loop {
            let mut a = state.ahead.lock().unwrap();
            a.wanted.retain(|i| *i != job.index);
            if let Some(k) = a.done.iter().position(|d| d.0 == job.index) { break Some(a.done.remove(k).1) }
            if !a.busy.contains(&job.index) {
                drop(a);
                break read(state, t, job.index);
            }
            drop(a);
            std::thread::sleep(Duration::from_millis(20)); // it is almost there
        }.filter(|d| d.len() as i64 == job.size);
        let sent = answer(api, &job, data.as_deref());
        { let mut u = state.used.lock().unwrap(); *u = (Instant::now(), u.1 - 1) }
        let photo = state.photos.lock().unwrap().get(job.index).cloned();
        if let (Some(p), Some(d), true) = (photo, data, sent) {
            let mut ready = state.ready.lock().unwrap();
            let path = folder.join(&p.name);
            ready.retain(|r| r.0 != path);
            ready.push((path, d.len() as u64));
            let mut total: u64 = ready.iter().map(|r| r.1).sum();
            let mut k = 0;
            while total > cap && k + 6 < ready.len() {
                // Give the space of the oldest photo back; it is restored again if it is needed.
                let h = unsafe { CreateFileW(wide(&ready[k].0).as_ptr(), 0x40000, 7, std::ptr::null(), 3, 0, std::ptr::null_mut()) };
                if h as isize != -1 {
                    let done = unsafe { (api.dehydrate)(h, 0, -1, 0, std::ptr::null_mut()) >= 0 };
                    unsafe { CloseHandle(h) };
                    if done { total -= ready.remove(k).1; continue }
                }
                k += 1;
            }
        }
        look_ahead(state, folder, job.index);
        let _q = state.jobs.lock().unwrap();
        state.wake.notify_all();
    }
}

fn key(name: &OsString) -> String { name.to_string_lossy().to_lowercase() }

/// Makes the list of photos in Windows match the .fka files in the folder.
fn update(api: &Api, state: &State, source: &Path, folder: &Path, shown: &mut HashMap<String, usize>) -> Result<(), String> {
    let mut now = HashMap::new();
    for e in fs::read_dir(source).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        if !is_packed(&p) { continue }
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() { continue }
        let name = photo_name(&p, state.quick);
        if is_video(Path::new(&name)) { continue }
        now.entry(key(&name)).or_insert((Photo { source: p, name, length: m.len(), changed: m.last_write_time(), quick: 0, small: 0 }, m.creation_time()));
    }
    let known = state.photos.lock().unwrap().clone();
    shown.retain(|k, i| {
        let same = now.get(k).is_some_and(|n| (&n.0.source, n.0.length, n.0.changed) == (&known[*i].source, known[*i].length, known[*i].changed));
        if !same {
            let path = folder.join(&known[*i].name);
            remove(&path);
            state.ready.lock().unwrap().retain(|r| r.0 != path);
        }
        same
    });
    for (k, (mut photo, created)) in now {
        if shown.contains_key(&k) { continue }
        let Some(Ok(info)) = start(&photo.source, 400).map(|z| format::info(&z, photo.length)) else { continue };
        (photo.quick, photo.small) = (info.quick, info.small);
        if info.size > 2 << 30 || info.kind == format::Kind::Archive { continue }
        if state.quick && !info.preview && is_raw(Path::new(photo.source.file_stem().unwrap_or_default())) { continue }
        let size = if state.quick { info.quick } else { info.size as usize };
        let index = { let mut p = state.photos.lock().unwrap(); p.push(photo.clone()); p.len() - 1 };
        let (name, id) = (wide(&photo.name), index as u32);
        let (created, changed) = (created as i64, photo.changed as i64);
        let mut info = Placeholder { name: name.as_ptr(), times: [created, changed, changed, changed], attributes: 1, size: size as i64,
                                     id: &id, id_len: 4, flags: 2, result: 0, usn: 0 };
        let r = unsafe { (api.create)(wide(folder).as_ptr(), &mut info, 1, 0, std::ptr::null_mut()) };
        if r < 0 || info.result < 0 { return Err(format!("placeholder error {r:x} {:x}", info.result)) }
        shown.insert(k, index);
    }
    Ok(())
}

fn running(program: &str) -> bool {
    unsafe {
        let s = CreateToolhelp32Snapshot(2, 0);
        if s as isize == -1 { return true }
        let mut e: ProcessEntry = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcessEntry>() as u32;
        let (mut more, mut found) = (Process32FirstW(s, &mut e) != 0, false);
        while more && !found {
            let n = e.name.iter().position(|&c| c == 0).unwrap_or(260);
            found = String::from_utf16_lossy(&e.name[..n]).eq_ignore_ascii_case(program);
            more = Process32NextW(s, &mut e) != 0;
        }
        CloseHandle(s);
        found
    }
}

/// Only one process shows a folder. Returns the lock if that is us.
fn lock(id: &str) -> Option<*mut c_void> {
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, wide(format!("Local\\Fotarka-view-{id}")).as_ptr());
        let taken = GetLastError() == 183;
        if m.is_null() { return None }
        if taken { CloseHandle(m); return None }
        Some(m)
    }
}

/// Removes the photos we listed. Anything another program saved there stays.
fn clear(api: &Api, folder: &Path) {
    for f in fs::read_dir(folder).into_iter().flatten().flatten() {
        if f.metadata().is_ok_and(|m| m.is_file() && m.permissions().readonly()) && is_photo(&f.path()) {
            remove(&f.path());
        }
    }
    unsafe { (api.unregister)(wide(folder).as_ptr()) };
    let _ = fs::remove_dir(folder);
}

/// Removes views that no process shows any more.
pub fn tidy() {
    let Some(api) = Api::load() else { return };
    for d in fs::read_dir(std::env::temp_dir().join("Fotarka View")).into_iter().flatten().flatten() {
        if let Some(m) = lock(&d.file_name().to_string_lossy()) { clear(&api, &d.path()); unsafe { CloseHandle(m) }; }
    }
}

/// Opens the photo in a view of its folder. False if this Windows or disk can't do it.
pub fn open(file: &Path, quick: bool, set: &Settings, test: Option<u64>) -> bool {
    let Some(api) = Api::load() else { return false };
    let Ok(file) = std::path::absolute(file) else { return false };
    let Some(source) = file.parent() else { return false };
    let id: String = sha256(format!("{quick}{}", source.to_string_lossy().to_lowercase()).as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
    let root = std::env::temp_dir().join("Fotarka View");
    let (folder, target) = (root.join(&id), root.join(&id).join(photo_name(&file, quick)));
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(format!("Local\\Fotarka-keep-{id}")).as_ptr()) };
    let begun = Instant::now();
    let mutex = loop {
        if let Some(m) = lock(&id) { break m }
        // Another process already shows this folder.
        if target.exists() {
            unsafe { SetEvent(event) };
            return test.is_some() || launch_photo(&target, &set.viewer);
        }
        if begun.elapsed() > Duration::from_secs(12) { return false }
        std::thread::sleep(Duration::from_millis(100));
    };
    // Tidy up after a crash or a shutdown.
    for d in fs::read_dir(&root).into_iter().flatten().flatten() {
        let name = d.file_name().to_string_lossy().into_owned();
        if name == id { clear(&api, &d.path()) } else if let Some(m) = lock(&name) { clear(&api, &d.path()); unsafe { CloseHandle(m) }; }
    }
    let shown = show(&api, source, &folder, &target, quick, set, test, event);
    clear(&api, &folder);
    unsafe { CloseHandle(mutex) };
    if let Err(e) = &shown {
        if test.is_some() { let _ = fs::write(std::env::temp_dir().join("view-error.txt"), e); }
    }
    shown.is_ok()
}

#[allow(clippy::too_many_arguments)]
fn show(api: &Api, source: &Path, folder: &Path, target: &Path, quick: bool, set: &Settings, test: Option<u64>, event: *mut c_void) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let (path, name, version) = (wide(folder), wide("Fotarka"), wide("1.20.0"));
    let r = Registration { size: std::mem::size_of::<Registration>() as u32, name: name.as_ptr(), version: version.as_ptr(), root_id: std::ptr::null(),
                           root_len: 0, file_id: std::ptr::null(), file_len: 0, provider: *b"Fotarka-view-001" };
    // Whole photos on demand; the list of photos is always complete.
    let p = Policies { size: std::mem::size_of::<Policies>() as u32, hydration: [2, 0], population: [3, 0], in_sync: 0, hard_link: 0, management: 0 };
    let e = unsafe { (api.register)(path.as_ptr(), &r, &p, 1 | 2 | 4) };
    let e = if e < 0 { unsafe { (api.register)(path.as_ptr(), &r, &p, 2 | 4) } } else { e };
    if e < 0 { return Err(format!("register {e:x}")) }
    let state = State { set, quick, jobs: Mutex::new((Vec::new(), false)), wake: Condvar::new(), photos: Mutex::new(Vec::new()), ready: Mutex::new(Vec::new()), ahead: Mutex::new(Ahead::default()), used: Mutex::new((Instant::now(), 0)) };
    let table = [CallbackEntry { kind: 0, run: Some(fetch) }, CallbackEntry { kind: 2, run: Some(cancel) }, CallbackEntry { kind: u32::MAX, run: None }];
    let mut connection = 0i64;
    let e = unsafe { (api.connect)(path.as_ptr(), table.as_ptr(), (&state as *const State).cast(), 8, &mut connection) };
    if e < 0 { return Err(format!("connect {e:x}")) }
    let mut shown = HashMap::new();
    let mut result = update(api, &state, source, folder, &mut shown);
    if result.is_ok() && !target.exists() { result = Err("the photo is not listed".into()) }
    let tables = Tables::new();
    let cap = std::env::var("FOTARKA_CAP").ok().and_then(|c| c.parse().ok()).unwrap_or(set.space);
    let workers = (std::thread::available_parallelism().map_or(8, |n| n.get()) / 8).clamp(2, 4);
    std::thread::scope(|s| {
        for _ in 0..workers { s.spawn(|| serve(api, &state, folder, &tables, cap)); }
        if result.is_ok() && test.is_none() && !launch_photo(target, &set.viewer) { result = Err("no viewer".into()) }
        if result.is_ok() {
            let program = match set.viewer.as_str() {
                "imageglass" => "ImageGlass.exe".to_string(),
                path => Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned(),
            };
            let mut met = false; // the chosen viewer was seen; without it, Windows opened its default program
            let mut last = Instant::now(); // when the viewer was last seen or a photo opened
            let mut seen = fs::metadata(source).map(|m| m.last_write_time()).ok();
            loop {
                if unsafe { WaitForSingleObject(event, 1000) } == 0 { last = Instant::now() }
                let changed = fs::metadata(source).map(|m| m.last_write_time()).ok();
                if changed.is_some() && changed != seen {
                    seen = changed;
                    let _ = update(api, &state, source, folder, &mut shown);
                }
                let used = *state.used.lock().unwrap();
                last = if used.1 > 0 { Instant::now() } else { last.max(used.0) };
                let wait = match test {
                    Some(seconds) => seconds,
                    None if set.viewer == "default" => 2 * 3600, // we can't tell when an unknown viewer closes
                    None => {
                        if running(&program) { met = true; last = Instant::now() }
                        if met { 15 } else { 2 * 3600 }
                    }
                };
                if last.elapsed() > Duration::from_secs(wait) { break }
            }
        }
        state.jobs.lock().unwrap().1 = true;
        state.wake.notify_all();
    });
    // No callback runs after this returns, so `state` can go.
    unsafe { (api.disconnect)(connection) };
    result
}
