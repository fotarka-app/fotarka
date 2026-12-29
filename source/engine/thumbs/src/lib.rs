//! Explorer thumbnails for .fka files, made from the camera's preview picture. The RAW pixels are never unpacked.
#![allow(non_snake_case)]
use fotarka::{coder::Tables, format};
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

type Id = [u8; 16];
const UNKNOWN: Id = id(0, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const FACTORY: Id = id(1, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const WITH_STREAM: Id = id(0xb824b49d, 0x22ac, 0x4161, [0xac, 0x8a, 0x99, 0x16, 0xe8, 0xfa, 0x3f, 0x7f]);
const THUMBNAIL: Id = id(0xe357fccd, 0xa995, 0x4576, [0xb0, 0x1f, 0x23, 0x46, 0x30, 0x15, 0x4e, 0x96]);
const OURS: Id = id(0xb1e6c2a4, 0x7d3f, 0x4c58, [0x9a, 0x21, 0x5f, 0x0e, 0x8d, 0x6c, 0x3b, 0x72]);
const NO_INTERFACE: i32 = 0x80004002u32 as i32;
const FAILED: i32 = 0x80004005u32 as i32;
static ALIVE: AtomicU32 = AtomicU32::new(0);

const fn id(a: u32, b: u16, c: u16, d: [u8; 8]) -> Id {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const Startup, output: *mut c_void) -> i32;
    fn GdiplusShutdown(token: usize);
    fn GdipCreateBitmapFromStream(stream: *mut c_void, bitmap: *mut *mut c_void) -> i32;
    fn GdipCreateBitmapFromScan0(w: i32, h: i32, stride: i32, format: i32, data: *mut u8, bitmap: *mut *mut c_void) -> i32;
    fn GdipGetImageWidth(image: *mut c_void, v: *mut u32) -> i32;
    fn GdipGetImageHeight(image: *mut c_void, v: *mut u32) -> i32;
    fn GdipImageRotateFlip(image: *mut c_void, kind: i32) -> i32;
    fn GdipGetImageGraphicsContext(image: *mut c_void, g: *mut *mut c_void) -> i32;
    fn GdipSetInterpolationMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipSetPixelOffsetMode(g: *mut c_void, mode: i32) -> i32;
    fn GdipDrawImageRectI(g: *mut c_void, image: *mut c_void, x: i32, y: i32, w: i32, h: i32) -> i32;
    fn GdipDeleteGraphics(g: *mut c_void) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipCreateHBITMAPFromBitmap(bitmap: *mut c_void, out: *mut *mut c_void, background: u32) -> i32;
}
#[link(name = "shlwapi")]
extern "system" {
    fn SHCreateMemStream(data: *const u8, bytes: u32) -> *mut c_void;
}
#[repr(C)]
struct Startup { version: u32, callback: *const c_void, no_thread: i32, no_codecs: i32 }

/// Calls entry `index` of a COM object's function table.
macro_rules! com {
    ($object:expr, $index:expr, ($($t:ty),*), ($($a:expr),*)) => {{
        let table = *($object as *const *const usize);
        let f: unsafe extern "system" fn(*mut c_void, $($t),*) -> i32 = std::mem::transmute(*table.add($index));
        f($object, $($a),*)
    }};
}

#[repr(C)]
struct Table<const N: usize>([usize; N]);

#[repr(C)]
struct Provider {
    stream_table: *const Table<4>,
    thumb_table: *const Table<4>,
    count: AtomicU32,
    stream: *mut c_void,
}

unsafe fn query(p: *mut Provider, want: *const Id, out: *mut *mut c_void) -> i32 {
    *out = match *want {
        UNKNOWN | WITH_STREAM => p.cast(),
        THUMBNAIL => (&raw mut (*p).thumb_table).cast(),
        _ => { *out = null_mut(); return NO_INTERFACE }
    };
    (*p).count.fetch_add(1, SeqCst);
    0
}
unsafe fn release(p: *mut Provider) -> u32 {
    let n = (*p).count.fetch_sub(1, SeqCst) - 1;
    if n == 0 {
        if !(*p).stream.is_null() { com!((*p).stream, 2, (), ()); }
        drop(Box::from_raw(p));
        ALIVE.fetch_sub(1, SeqCst);
    }
    n
}
/// The second interface starts one pointer further into the object.
unsafe fn whole(p: *mut c_void) -> *mut Provider { p.cast::<*const c_void>().sub(1).cast() }

unsafe extern "system" fn s_query(p: *mut Provider, i: *const Id, o: *mut *mut c_void) -> i32 { query(p, i, o) }
unsafe extern "system" fn s_add(p: *mut Provider) -> u32 { (*p).count.fetch_add(1, SeqCst) + 1 }
unsafe extern "system" fn s_release(p: *mut Provider) -> u32 { release(p) }
unsafe extern "system" fn t_query(p: *mut c_void, i: *const Id, o: *mut *mut c_void) -> i32 { query(whole(p), i, o) }
unsafe extern "system" fn t_add(p: *mut c_void) -> u32 { s_add(whole(p)) }
unsafe extern "system" fn t_release(p: *mut c_void) -> u32 { release(whole(p)) }

unsafe extern "system" fn initialize(p: *mut Provider, stream: *mut c_void, _: u32) -> i32 {
    if stream.is_null() || !(*p).stream.is_null() { return FAILED }
    com!(stream, 1, (), ());
    (*p).stream = stream;
    0
}

unsafe fn read(stream: *mut c_void, data: &mut Vec<u8>, upto: usize) {
    while data.len() < upto {
        let (at, mut got) = (data.len(), 0u32);
        data.resize(upto, 0);
        let r = com!(stream, 3, (*mut u8, u32, *mut u32), (data.as_mut_ptr().add(at), (upto - at) as u32, &mut got));
        data.truncate(at + got as usize);
        if r < 0 || got == 0 { return }
    }
}

unsafe fn picture(stream: *mut c_void) -> Option<Vec<u8>> {
    let mut stat = [0u64; 10]; // STATSTG: the size is its third 8-byte value
    if com!(stream, 12, (*mut u64, u32), (stat.as_mut_ptr(), 1)) < 0 { return None }
    let total = stat[2];
    let mut d = Vec::new();
    read(stream, &mut d, 400.min(total) as usize);
    let i = format::info(&d, total).ok()?;
    if matches!(i.kind, format::Kind::Bits | format::Kind::Video | format::Kind::Archive) { return None } // a video or a whole folder
    let small = i.small;
    // Other pictures have to be restored completely, which must not take long here.
    use format::Kind::*;
    if small > match i.kind { Finest | Mixed => 3 << 20, Picture | Fresh => 8 << 20, _ => 64 << 20 } { return None }
    read(stream, &mut d, small);
    format::preview(&Tables::new(), &d, total).ok()
}

unsafe fn draw(jpeg: &[u8], size: u32) -> Option<*mut c_void> {
    let mut token = 0usize;
    if GdiplusStartup(&mut token, &Startup { version: 1, callback: null(), no_thread: 0, no_codecs: 0 }, null_mut()) != 0 { return None }
    let memory = SHCreateMemStream(jpeg.as_ptr(), jpeg.len() as u32);
    let (mut image, mut small, mut g, mut out) = (null_mut(), null_mut(), null_mut(), null_mut());
    let mut ok = !memory.is_null() && GdipCreateBitmapFromStream(memory, &mut image) == 0;
    if ok {
        let turn = [0, 4, 2, 6, 5, 1, 7, 3][(fotarka::jpeg::turn(jpeg) - 1) as usize];
        GdipImageRotateFlip(image, turn);
        let (mut w, mut h) = (0u32, 0u32);
        GdipGetImageWidth(image, &mut w);
        GdipGetImageHeight(image, &mut h);
        let k = (size as f64 / w.max(h).max(1) as f64).min(1.0);
        let (w, h) = (((w as f64 * k).round() as i32).max(1), ((h as f64 * k).round() as i32).max(1));
        ok = GdipCreateBitmapFromScan0(w, h, 0, 0x26200A, null_mut(), &mut small) == 0 && GdipGetImageGraphicsContext(small, &mut g) == 0;
        if ok {
            GdipSetInterpolationMode(g, 7);
            GdipSetPixelOffsetMode(g, 4);
            ok = GdipDrawImageRectI(g, image, 0, 0, w, h) == 0 && GdipCreateHBITMAPFromBitmap(small, &mut out, 0xFF000000) == 0;
        }
    }
    if !g.is_null() { GdipDeleteGraphics(g); }
    if !small.is_null() { GdipDisposeImage(small); }
    if !image.is_null() { GdipDisposeImage(image); }
    if !memory.is_null() { com!(memory, 2, (), ()); }
    GdiplusShutdown(token);
    (ok && !out.is_null()).then_some(out)
}

unsafe extern "system" fn thumbnail(p: *mut c_void, size: u32, bitmap: *mut *mut c_void, alpha: *mut u32) -> i32 {
    let stream = (*whole(p)).stream;
    if stream.is_null() || bitmap.is_null() { return FAILED }
    *bitmap = null_mut();
    match catch_unwind(AssertUnwindSafe(|| draw(&picture(stream)?, size.clamp(16, 2560)))) {
        Ok(Some(b)) => { *bitmap = b; if !alpha.is_null() { *alpha = 1 } 0 }
        _ => FAILED,
    }
}

unsafe extern "system" fn f_query(p: *mut c_void, i: *const Id, o: *mut *mut c_void) -> i32 {
    if *i == UNKNOWN || *i == FACTORY { *o = p; 0 } else { *o = null_mut(); NO_INTERFACE }
}
unsafe extern "system" fn f_count(_: *mut c_void) -> u32 { 1 } // the factory lives as long as the DLL
unsafe extern "system" fn f_create(_: *mut c_void, outer: *mut c_void, i: *const Id, o: *mut *mut c_void) -> i32 {
    *o = null_mut();
    if !outer.is_null() { return 0x80040110u32 as i32 }
    static STREAM: std::sync::OnceLock<Table<4>> = std::sync::OnceLock::new();
    static THUMB: std::sync::OnceLock<Table<4>> = std::sync::OnceLock::new();
    let p = Box::into_raw(Box::new(Provider {
        stream_table: STREAM.get_or_init(|| Table([s_query as *const () as usize, s_add as *const () as usize, s_release as *const () as usize, initialize as *const () as usize])),
        thumb_table: THUMB.get_or_init(|| Table([t_query as *const () as usize, t_add as *const () as usize, t_release as *const () as usize, thumbnail as *const () as usize])),
        count: AtomicU32::new(1),
        stream: null_mut(),
    }));
    ALIVE.fetch_add(1, SeqCst);
    let r = query(p, i, o);
    release(p);
    r
}
unsafe extern "system" fn f_lock(_: *mut c_void, on: i32) -> i32 {
    if on != 0 { ALIVE.fetch_add(1, SeqCst); } else { ALIVE.fetch_sub(1, SeqCst); }
    0
}

#[no_mangle]
unsafe extern "system" fn DllGetClassObject(class: *const Id, i: *const Id, o: *mut *mut c_void) -> i32 {
    *o = null_mut();
    if *class != OURS { return 0x80040111u32 as i32 }
    static TABLE: std::sync::OnceLock<Table<5>> = std::sync::OnceLock::new();
    #[allow(dead_code)] // COM reads it
    #[repr(C)]
    struct Factory(*const Table<5>);
    unsafe impl Sync for Factory {}
    unsafe impl Send for Factory {}
    static ONE: std::sync::OnceLock<Factory> = std::sync::OnceLock::new();
    let f = ONE.get_or_init(|| Factory(TABLE.get_or_init(|| Table([f_query as *const () as usize, f_count as *const () as usize, f_count as *const () as usize, f_create as *const () as usize, f_lock as *const () as usize]))));
    f_query((&raw const *f) as *mut c_void, i, o)
}

#[no_mangle]
extern "system" fn DllCanUnloadNow() -> i32 { (ALIVE.load(SeqCst) != 0) as i32 }
