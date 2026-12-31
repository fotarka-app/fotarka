//! A whole folder in one .fka: every file with the best method for it, and with names, dates, attributes and empty folders.
//! Layout: the header that every large .fka has, then the files one after the other, then the list of all of them.
//! In front of every file is its own line of that list, so the list can be made again should its end be lost.
//! A file inside is a complete .fka of its own, or the bytes as they are when it doesn't get smaller.
use crate::{any, blocks, coder::Tables, format::{self, Kind}, kinds::*, pool::{self, stopped, STOPPED}, repair::Healed, sha256::{sha256, Sha256}};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::{ffi::{OsStrExt, OsStringExt}, fs::{FileTimesExt, MetadataExt, OpenOptionsExt}};
use std::path::{Component, Path, PathBuf};
use std::sync::{atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst}, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const BEFORE: &[u8; 8] = b"FKAENTRY";
const END: &[u8; 8] = b"FKALIST1";
const FOOT: u64 = 72;
/// The note in the header: another number means that a newer version made it.
pub const NOTE: usize = 1;
/// Files up to this size are packed side by side, in memory.
const SMALL: u64 = 64 << 20;
const TOGETHER: u64 = 400 << 20;
const DAMAGED: &str = "This archive is incomplete or damaged.";

const FOLDER: u8 = 0;
const PLAIN: u8 = 1;
const PACKED: u8 = 2;
/// Never in a file: this one is a .fka on the disk, and goes in as what it was made of. `len` is its own size there.
const TAKEN: u8 = 3;

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub kind: u8,
    pub attributes: u32,
    pub created: u64,       // as Windows counts: 100 ns since 1601
    pub modified: u64,
    pub size: u64,
    pub hash: [u8; 32],     // of the original
    pub at: u64,            // place in the archive
    pub len: u64,           // bytes there
    pub skip: u32,          // so many of them are a header with a checksum of its own
    pub sum: [u8; 32],      // of the others
    pub path: Vec<u16>,     // inside the folder; empty: the folder itself
}

impl Entry {
    pub fn is_folder(&self) -> bool { self.kind == FOLDER }
    pub fn is_packed(&self) -> bool { self.kind == PACKED }
    pub fn path(&self) -> PathBuf { std::ffi::OsString::from_wide(&self.path).into() }
    fn write(&self) -> Vec<u8> {
        let mut o = vec![self.kind];
        o.extend(self.attributes.to_le_bytes());
        for v in [self.created, self.modified, self.size] { o.extend(v.to_le_bytes()) }
        o.extend(self.hash);
        for v in [self.at, self.len] { o.extend(v.to_le_bytes()) }
        o.extend(self.skip.to_le_bytes());
        o.extend(self.sum);
        o.extend((self.path.len() as u32).to_le_bytes());
        for c in &self.path { o.extend(c.to_le_bytes()) }
        o
    }
    fn read(d: &mut &[u8]) -> Option<Entry> {
        let mut take = |n: usize| -> Option<&[u8]> { let (a, b) = d.split_at_checked(n)?; *d = b; Some(a) };
        let kind = take(1)?[0];
        let four = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let eight = |b: &[u8]| u64::from_le_bytes(b.try_into().unwrap());
        let attributes = four(take(4)?);
        let (created, modified, size) = (eight(take(8)?), eight(take(8)?), eight(take(8)?));
        let hash = take(32)?.try_into().unwrap();
        let (at, len) = (eight(take(8)?), eight(take(8)?));
        let skip = four(take(4)?);
        let sum = take(32)?.try_into().unwrap();
        let n = four(take(4)?) as usize;
        let path = take(n.checked_mul(2)?)?.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let e = Entry { kind, attributes, created, modified, size, hash, at, len, skip, sum, path };
        (kind <= PACKED && e.safe() && at.checked_add(len).is_some()).then_some(e)
    }
    /// Only names that stay inside of the folder. A damaged or evil archive must not write anywhere else.
    fn safe(&self) -> bool {
        if self.path.is_empty() { return self.kind == FOLDER }
        self.path.split(|c| *c == b'\\' as u16).all(|p| !p.is_empty() && p != [46] && p != [46, 46] && p.iter().all(|c| *c > 31 && !b"<>:\"/|?*".iter().any(|b| *b as u16 == *c)))
            && self.path().components().all(|c| matches!(c, Component::Normal(_)))
    }
}

/// What happens to single files, for the window: main.rs takes it whenever it says how far the archive is.
pub enum News {
    /// Files of the same size are read, to find those that are there twice: how many of how many.
    Twice(usize, usize),
    Begin(PathBuf),
    /// It is packed, and takes up this much.
    End(PathBuf, u64),
}
static NEWS: Mutex<Option<Vec<News>>> = Mutex::new(None);
/// From now on they are kept until they are taken.
pub fn listen() { *NEWS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new()) }
pub fn news() -> Vec<News> { NEWS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(std::mem::take).unwrap_or_default() }
fn note(n: News) { if let Some(l) = NEWS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { l.push(n) } }

/// Names that end with a space or a dot can come from other systems. Without the first characters added here, Windows leaves that end out, and
/// would silently open "a.txt" instead of "a.txt ". A file with the name of a device, such as nul, needs them too.
pub fn exact(p: &Path) -> PathBuf {
    let device = |n: &str| ["CON", "PRN", "AUX", "NUL", "CLOCK$", "CONIN$", "CONOUT$"].contains(&n) || (n.starts_with("COM") || n.starts_with("LPT")) && n.chars().count() == 4;
    let odd = |c: Component| matches!(c, Component::Normal(n) if n.encode_wide().last().is_some_and(|c| c == b' ' as u16 || c == b'.' as u16)
        || device(n.to_string_lossy().split('.').next().unwrap_or_default().trim_end().to_uppercase().as_str()));
    let w: Vec<u16> = p.as_os_str().encode_wide().collect();
    let slash = b'\\' as u16;
    let start = if w.starts_with(&[slash, slash, b'?' as u16]) || w.starts_with(&[slash, slash, b'.' as u16]) || !p.components().any(odd) { return p.to_path_buf() }
        else if w.starts_with(&[slash, slash]) { ("\\\\?\\UNC\\", 2) } else if w.get(1..3) == Some(&[b':' as u16, slash]) { ("\\\\?\\", 0) } else { return p.to_path_buf() };
    PathBuf::from(std::ffi::OsString::from_wide(&start.0.encode_utf16().chain(w[start.1..].iter().map(|c| if *c == b'/' as u16 { slash } else { *c })).collect::<Vec<_>>()))
}

/// What a folder has. Links are refused: what they lead to belongs somewhere else, and to leave them out in silence would be wrong.
fn look(top: &Path) -> Result<Vec<(PathBuf, Entry)>, String> {
    let mut all = Vec::new();
    let mut todo = vec![(top.to_path_buf(), PathBuf::new())];
    while let Some((p, inside)) = todo.pop() {
        let no = |e: std::io::Error| format!("Can't read {}: {e}", p.display());
        let m = fs::symlink_metadata(&p).map_err(no)?;
        if m.file_type().is_symlink() && p != top { return Err(format!("{} is a link to another place. An archive can't contain links: put the real files there, or remove the link.", p.display())) }
        let folder = fs::metadata(&p).map_err(no)?.is_dir();
        let path: Vec<u16> = inside.as_os_str().encode_wide().collect();
        let e = Entry { kind: if folder { FOLDER } else { PLAIN }, attributes: m.file_attributes() & 0x2027, created: m.creation_time(), modified: m.last_write_time(), size: if folder { 0 } else { m.len() }, hash: [0; 32], at: 0, len: 0, skip: 0, sum: [0; 32], path };
        if !e.path.is_empty() && !e.safe() { return Err(format!("The name of {} can't be kept in an archive.", p.display())) }
        all.push((p.clone(), e));
        if folder { for i in fs::read_dir(&p).map_err(no)? { let n = i.map_err(no)?.file_name(); todo.push((exact(&p.join(&n)), inside.join(&n))) } }
        if stopped() { return Err(STOPPED.into()) }
    }
    // A few folders of Windows (for Linux programs) can hold A.txt and a.txt. Most others can't, so they could not come back everywhere.
    let mut names = std::collections::HashSet::new();
    if let Some((p, _)) = all.iter().find(|a| !names.insert(a.1.path().to_string_lossy().to_lowercase())) { return Err(format!("{} exists twice, with different capital letters. Rename one of the two.", p.display())) }
    all.sort_by(|a, b| a.1.path.split(|c| *c == 92).cmp(b.1.path.split(|c| *c == 92)));
    Ok(all)
}

/// The .fka files among these become what they were made of: with its name, size and checksum, but still with the path of the .fka.
/// One that is an archive itself stays as it is, and one whose place is taken by another file. If the original lies next to it, they become one.
#[derive(Default)]
struct Convert(std::cell::RefCell<HashMap<PathBuf, Option<[u8; 32]>>>, /** Originals that became one with their .fka. */ std::cell::RefCell<Vec<(PathBuf, Vec<u16>, [u8; 32])>>);
impl Convert {
    fn new() -> Convert { Convert::default() }
    fn run(&self, all: &mut Look) -> Result<(), String> {
        let lower = |p: &[u16]| String::from_utf16_lossy(p).to_lowercase();
        let mut names: HashMap<String, usize> = all.iter().enumerate().map(|(k, a)| (lower(&a.1.path), k)).collect();
        let mut gone = std::collections::HashSet::new();
        for k in 0..all.len() {
            if stopped() { return Err(STOPPED.into()) }
            let (p, e) = &all[k];
            if e.kind != PLAIN || !is_packed(&e.path()) { continue }
            let no = |x: std::io::Error| format!("Can't read {}: {x}", p.display());
            let begin = |z: &mut Healed| { let mut b = Vec::new(); z.seek(SeekFrom::Start(0)).and_then(|_| z.take(400).read_to_end(&mut b)).map_err(no)?; format::info(&b, z.size()) };
            let mut z = Healed::open(p).map_err(no)?;
            let i = begin(&mut z).or_else(|x| if z.heal() { begin(&mut z) } else { Err(format!("{}: {x} Nothing was saved. Leave this file out, or use a good copy of it.", p.display())) })?;
            if i.kind == Kind::Archive { continue }
            let mut n = e.clone();
            n.path.truncate(e.path.iter().rposition(|c| *c == b'.' as u16).unwrap_or(0));
            if n.path.last().is_none_or(|c| [b'\\' as u16, b'.' as u16, b' ' as u16].contains(c)) || !n.safe() { continue }
            (n.kind, n.size, n.hash, n.len) = (TAKEN, i.size, i.hash, e.size);
            match names.get(&lower(&n.path)) {
                Some(&o) => {
                    let (q, o_) = &all[o];
                    if o_.kind != PLAIN || o_.size != i.size || gone.contains(&o) { continue }
                    let sum = *self.0.borrow_mut().entry(q.clone()).or_insert_with(|| checksum(q).ok());
                    if sum != Some(i.hash) { continue }
                    (n.path, n.attributes, n.created, n.modified) = (o_.path.clone(), o_.attributes, o_.created, o_.modified);
                    gone.insert(o);
                    self.1.borrow_mut().push((q.clone(), n.path.clone(), i.hash));
                    names.insert(lower(&n.path), k);
                }
                None => { names.insert(lower(&n.path), k); }
            }
            all[k].1 = n;
        }
        let mut k = 0;
        all.retain(|_| { k += 1; !gone.contains(&(k - 1)) });
        all.sort_by(|a, b| a.1.path.split(|c| *c == 92).cmp(b.1.path.split(|c| *c == 92)));
        Ok(())
    }
}

/// Is this still the .fka that we looked at? What is in it is proven later.
fn still(p: &Path, e: &Entry) -> bool { fs::metadata(p).is_ok_and(|m| m.len() == e.len) }
fn spoiled(p: &Path) -> String { format!("{} is damaged: it can't be restored exactly, so nothing was saved. Leave this file out, or use a good copy of it.", p.display()) }

/// A .fka in memory, without its repair data. It was restored, and gives the original.
fn take(t: &Tables, p: &Path, e: &Entry) -> Result<Vec<u8>, String> {
    let read = fs::read(p).map_err(|x| format!("Can't read {}: {x}", p.display()));
    let good = |z: &[u8]| -> Option<Vec<u8>> {
        let i = format::info(&z[..z.len().min(400)], z.len() as u64).ok()?;
        for n in if i.repair { crate::repair::sizes(z.len() as u64) } else { vec![z.len() as u64] } {
            let mut d = z[..n as usize].to_vec();
            format::set_bare(&mut d);
            let same = |i: format::Info| i.hash == e.hash && i.size == e.size;
            if !format::info(&d, n).is_ok_and(same) { continue }
            let out = if i.kind.large() {
                // It must end where the file ends.
                let (mut r, mut o) = (std::io::Cursor::new(&d), Vec::with_capacity(e.size as usize));
                r.set_position(i.start as u64);
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| blocks::unpack(t, i.kind, &mut r, e.size, &mut o, &|_| !stopped()).is_ok().then_some((o, r.position())))).ok().flatten().filter(|r| r.1 == n).map(|r| r.0)
            } else { format::unpack(t, &d).ok() };
            if out.is_some_and(|o| o.len() as u64 == e.size && pool::work(|| sha256(&o)) == e.hash) { return Some(d) }
        }
        None
    };
    if let Some(d) = read.as_ref().ok().and_then(|z| good(z)) { return Ok(d) }
    if stopped() { return Err(STOPPED.into()) }
    crate::repair::healed(p, read.as_ref().ok().cloned()).and_then(|z| good(&z)).ok_or_else(|| read.err().unwrap_or_else(|| spoiled(p)))
}

/// The same for a large one, from disk to disk. What was written is restored, not what was read.
fn take_large(t: &Tables, p: &Path, e: &Entry, pen: &mut Pen, step: &dyn Fn(u64) -> bool) -> Result<Entry, String> {
    let mut z = Healed::open(p).map_err(|x| format!("Can't read {}: {x}", p.display()))?;
    let begin = pen.at;
    for round in 0..2 {
        if round > 0 && !z.heal() { break }
        let total = z.size();
        let mut h = Vec::new();
        if z.seek(SeekFrom::Start(0)).and_then(|_| Read::by_ref(&mut z).take(400).read_to_end(&mut h)).is_err() { continue }
        let Ok(i) = format::info(&h, total) else { continue };
        h.truncate(i.start);
        format::set_bare(&mut h);
        for n in if i.repair { crate::repair::sizes(total) } else { vec![total] } {
            let mut e = Entry { kind: PACKED, len: n, ..e.clone() };
            pen.go(begin)?;
            pen.line(&e)?; // written again when all is known
            e.at = pen.at;
            pen.put(&h)?;
            let (mut sum, mut part, mut left) = (Sha256::new(), vec![0u8; 4 << 20], n.saturating_sub(h.len() as u64));
            sum.update(&h);
            if z.seek(SeekFrom::Start(h.len() as u64)).is_err() { break }
            while left > 0 {
                if stopped() { return Err(STOPPED.into()) }
                let k = left.min(part.len() as u64) as usize;
                if z.read_exact(&mut part[..k]).is_err() { break }
                sum.update(&part[..k]);
                pen.put(&part[..k])?;
                left -= k as u64;
            }
            if left > 0 { continue }
            e.sum = sum.finish();
            pen.f.set_len(pen.at).map_err(|x| pen.no(x))?;
            pen.go(e.at + h.len() as u64)?;
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| blocks::unpack(t, i.kind, &mut *pen.f, e.size, &mut std::io::sink(), step)));
            if stopped() { return Err(STOPPED.into()) }
            if !matches!(r, Ok(Ok(hash)) if hash == e.hash) || !pen.f.stream_position().is_ok_and(|at| at == e.at + e.len) { continue }
            pen.go(begin)?;
            pen.line(&e)?;
            pen.go(e.at + e.len)?;
            return Ok(e);
        }
    }
    Err(spoiled(p))
}

pub fn checksum(p: &Path) -> std::io::Result<[u8; 32]> { sum_of(&mut File::open(p)?, u64::MAX) }
fn sum_of(f: &mut impl Read, most: u64) -> std::io::Result<[u8; 32]> { sum_with(f, most, &mut |_| true) }
/// `on` hears how many bytes were read, and says whether to go on.
fn sum_with(f: &mut impl Read, most: u64, on: &mut dyn FnMut(u64) -> bool) -> std::io::Result<[u8; 32]> {
    let mut read = 0;
    let (mut h, mut part, mut f) = (Sha256::new(), vec![0u8; 4 << 20], f.take(most));
    loop {
        if stopped() { return Err(std::io::Error::other(STOPPED)) }
        match f.read(&mut part)? { 0 => return Ok(h.finish()), n => { h.update(&part[..n]); read += n as u64; if !on(read) { return Err(std::io::Error::other(STOPPED)) } } }
    }
}

struct Summed<'a, W: Write>(&'a mut W, Sha256, u64);
impl<W: Write> Write for Summed<'_, W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { let n = self.0.write(b)?; self.1.update(&b[..n]); self.2 += n as u64; Ok(n) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

/// The best .fka for a file in memory. None if it doesn't get smaller.
fn small(t: &Tables, d: &[u8], video: bool) -> Option<Vec<u8>> {
    if d.is_empty() { return None }
    let safe = |f: &dyn Fn() -> Option<Vec<u8>>| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok().flatten();
    let photo = safe(&|| if video { None } else if d.starts_with(&[0xFF, 0xD8]) || format::is_known(d) { format::pack(t, d).ok() } else { None });
    let known = photo.is_some();
    let mut z = photo.or_else(|| if video { None } else { safe(&|| format::pack_picture(t, d)) }).filter(|z| z.len() < d.len());
    if !known && !video { if let Some(o) = safe(&|| blocks::better(t, d, z.as_ref().map_or(d.len(), |z| z.len()))) { z = Some([format::blocks_header(Kind::Mixed, blocks::MIXED_BLOCK, d.len() as u64, &sha256(d)), o].concat()) } }
    if z.is_none() && !stopped() {
        let mut o = Vec::new();
        if let Ok((hash, _, kind, note)) = blocks::pack(t, &mut std::io::Cursor::new(d), d.len() as u64, &mut o, &|_| !stopped()) { z = Some([format::blocks_header(kind, note, d.len() as u64, &hash), o].concat()) }
    }
    z.filter(|z| z.len() < d.len())
}

/// Files that go from disk to disk: all that is large and no picture.
fn long(p: &Path, size: u64) -> bool { size > 1 << 30 || size > SMALL && !(is_raw(p) || is_picture(p)) }

/// The same for all that can come in.
fn slow(p: &Path, e: &Entry) -> bool {
    if e.kind != TAKEN { return long(p, e.size) }
    let mut b = Vec::new();
    e.size > SMALL && File::open(p).and_then(|f| f.take(17).read_to_end(&mut b)).is_ok_and(|n| n == 17 && b[7] >= b'3' && [2, 4, 5, 10].contains(&b[16]))
}

struct Pen<'a> { f: &'a mut File, at: u64, target: &'a Path }
impl Pen<'_> {
    fn no(&self, e: std::io::Error) -> String { format!("Can't write {}: {e}", self.target.display()) }
    fn put(&mut self, d: &[u8]) -> Result<(), String> { self.f.write_all(d).map_err(|e| self.no(e))?; self.at += d.len() as u64; Ok(()) }
    fn go(&mut self, at: u64) -> Result<(), String> { self.f.seek(SeekFrom::Start(at)).map_err(|e| self.no(e))?; self.at = at; Ok(()) }
    /// The line of the list that is in front of a file.
    fn line(&mut self, e: &Entry) -> Result<(), String> { let b = e.write(); self.put(&[&BEFORE[..], &(b.len() as u32).to_le_bytes(), &b, &sha256(&b)[..8]].concat()) }
}

/// Has the file changed since we looked at the folder?
fn same_as(p: &Path, e: &Entry) -> bool { fs::symlink_metadata(p).is_ok_and(|m| m.len() == e.size && m.last_write_time() == e.modified) }
fn changed(p: &Path) -> String { format!("{} was changed while the archive was being made. Close the programs that use this folder, then try again.", p.display()) }

/// Packs the folder. Returns the bytes of all its files, and the list. `step` hears how many of these bytes are done.
pub fn pack(t: &Tables, top: &Path, convert: bool, f: &mut File, target: &Path, step: &dyn Fn(u64, u64, u64) -> bool) -> Result<(u64, Vec<Entry>), String> {
    let gone = || format!("Files were added or removed in {} while the archive was being made. Close the programs that use this folder, then try again.", top.display());
    let c = Convert::new();
    let see = || { let mut l = look(top)?; if convert { c.run(&mut l)? } Ok(l) };
    build(t, see()?, None, &see, &gone, f, target, step)
}

/// Packs these files and folders, from anywhere. They keep the folders that they don't have in common. .fka files go in as what they were made of.
pub fn join(t: &Tables, files: &[PathBuf], f: &mut File, target: &Path, step: &dyn Fn(u64, u64, u64) -> bool) -> Result<(u64, Vec<Entry>), String> {
    let now = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos() as u64 / 100) + 116_444_736_000_000_000;
    let c = Convert::new();
    let see = || gather(files, now, &c);
    let all = see()?;
    let need = all.iter().map(|e| if e.1.kind == TAKEN { e.1.len } else { e.1.size }).sum::<u64>();
    room(target, need + need / 40 + (8 << 20), "")?;
    build(t, all, None, &see, &|| "Files were added or removed while the archive was being made. Try again.".into(), f, target, step)
}

/// These files and folders with the places that they have in an archive of `join`.
fn gather(files: &[PathBuf], now: u64, c: &Convert) -> Result<Look, String> {
    let mut base = files.first().and_then(|p| p.parent()).ok_or("A whole drive can't be put in an archive.")?.to_path_buf();
    for p in files {
        let up = p.parent().ok_or("A whole drive can't be put in an archive.")?;
        while !base.as_os_str().is_empty() && !up.ancestors().any(|a| a.as_os_str().eq_ignore_ascii_case(base.as_os_str())) { if !base.pop() { base = PathBuf::new() } }
    }
    // On several drives: a folder for each of them.
    let inside = |p: &Path| -> PathBuf {
        let mut c = p.components();
        if !base.as_os_str().is_empty() { for _ in base.components() { c.next(); } return c.as_path().into() }
        c.map(|c| match c { Component::Prefix(p) => p.as_os_str().to_string_lossy().trim_matches(['\\', '?', '.', ':']).replace([':', '\\', '?'], " ").into(), c => c.as_os_str().to_owned() }).filter(|c| c.as_os_str() != "\\").collect()
    };
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().collect() };
    {
        let mut all: Look = vec![(base.clone(), Entry { kind: FOLDER, attributes: 0, created: now, modified: now, size: 0, hash: [0; 32], at: 0, len: 0, skip: 0, sum: [0; 32], path: Vec::new() })];
        let mut there: std::collections::HashSet<String> = [String::new()].into();
        for r in files {
            if fs::symlink_metadata(r).is_ok_and(|m| m.file_type().is_symlink()) { return Err(format!("{} is a link to another place. An archive can't contain links: use the real file or folder.", r.display())) }
            let root = inside(r);
            for (a, b) in r.ancestors().zip(root.ancestors()).skip(1).take_while(|a| !a.1.as_os_str().is_empty()) {
                if !there.insert(b.to_string_lossy().to_lowercase()) { break }
                let m = fs::metadata(a).map_err(|e| format!("Can't read {}: {e}", a.display()))?;
                all.push((a.into(), Entry { attributes: if a.parent().is_some() { m.file_attributes() & 0x2027 } else { 0 }, created: m.creation_time(), modified: m.last_write_time(), path: wide(b), ..all[0].1.clone() }));
            }
            for (p, mut e) in look(r)? {
                let b = if e.path.is_empty() { root.clone() } else { root.join(e.path()) };
                e.path = wide(&b);
                if !e.safe() { return Err(format!("The name of {} can't be kept in an archive.", p.display())) }
                if there.insert(b.to_string_lossy().to_lowercase()) { all.push((p, e)) } // a file and its folder may both be chosen
            }
        }
        c.run(&mut all)?;
        all.sort_by(|a, b| a.1.path.split(|c| *c == 92).cmp(b.1.path.split(|c| *c == 92)));
        Ok(all)
    }
}

fn room(target: &Path, need: u64, why: &str) -> Result<(), String> {
    match space(target).filter(|f| *f < need) { Some(free) => Err(format!("There is not enough space{why}. Up to {:.1} GB are needed, and {:.1} GB are free.", need as f64 / 1e9, free as f64 / 1e9)), None => Ok(()) }
}

type Look = Vec<(PathBuf, Entry)>;

/// Writes an archive of `all`. What has a place already is in the archive `old`, and is copied from there as it is packed.
/// `again` looks at the new files once more, to see that nothing has changed.
#[allow(clippy::too_many_arguments)]
fn build(t: &Tables, mut all: Look, mut old: Option<&mut Healed>, again: &dyn Fn() -> Result<Look, String>, gone: &dyn Fn() -> String, f: &mut File, target: &Path, step: &dyn Fn(u64, u64, u64) -> bool) -> Result<(u64, Vec<Entry>), String> {
    let kept: Vec<usize> = (0..all.len()).filter(|k| all[*k].1.at > 0).collect();
    let fresh: Vec<usize> = (0..all.len()).filter(|k| !all[*k].0.as_os_str().is_empty()).collect();
    let was: Look = fresh.iter().map(|k| all[*k].clone()).collect();
    let total: u64 = all.iter().map(|e| e.1.size).sum();
    // Files that are there twice are kept once.
    let mut sizes: HashMap<u64, Vec<usize>> = HashMap::new();
    for (k, (_, e)) in all.iter().enumerate() { if e.kind != FOLDER && e.size > 0 { sizes.entry(e.size).or_default().push(k) } }
    let twice: Vec<usize> = sizes.into_values().filter(|v| v.len() > 1).flatten().collect();
    let (known, twice): (Vec<usize>, Vec<usize>) = twice.into_iter().partition(|k| all[*k].1.at > 0 || all[*k].1.kind == TAKEN);
    let next = AtomicUsize::new(0);
    let sums: Mutex<HashMap<usize, [u8; 32]>> = Mutex::new(known.into_iter().map(|k| (k, all[k].1.hash)).collect());
    let trouble = Mutex::new(None);
    let seen = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let all_of: Vec<_> = (0..4.min(twice.len())).map(|_| s.spawn(|| while let Some(&k) = twice.get(next.fetch_add(1, SeqCst)) {
        match checksum(&all[k].0) { Ok(h) => { sums.lock().unwrap().insert(k, h); } Err(e) => { *trouble.lock().unwrap() = Some(format!("Can't read {}: {e}", all[k].0.display())); break } }
            seen.fetch_add(1, SeqCst);
        })).collect();
        while all_of.iter().any(|h| !h.is_finished()) { note(News::Twice(seen.load(SeqCst), twice.len())); step(0, 0, 0); std::thread::sleep(Duration::from_millis(20)) }
    });
    if stopped() { return Err(STOPPED.into()) }
    if let Some(e) = trouble.into_inner().unwrap() { return Err(e) }
    let sums = sums.into_inner().unwrap();
    let mut first: HashMap<[u8; 32], usize> = HashMap::new();
    let mut copy_of: HashMap<usize, usize> = HashMap::new();
    let taken = |k: &usize| all[*k].1.kind == TAKEN;
    for k in kept.iter().copied().chain((0..all.len()).filter(taken)).chain((0..all.len()).filter(|k| all[*k].1.at == 0 && !taken(k))) { if let Some(h) = sums.get(&k) { let o = *first.entry(*h).or_insert(k); if o != k { copy_of.insert(k, o); } } }

    let head = format::blocks_header(Kind::Archive, NOTE, total, &[0; 32]);
    let mut pen = Pen { f, at: 0, target };
    pen.put(&head)?;
    let (done, made) = (AtomicU64::new(0), AtomicU64::new(0)); // read, and what became of it
    let tell = || { let d = done.load(SeqCst); step(d, d, made.load(SeqCst)) };
    // What stays: every byte is compared with its checksum on the way.
    for &k in kept.iter().filter(|k| !copy_of.contains_key(k)) {
        let z = old.as_deref_mut().ok_or(DAMAGED)?;
        let (from, begin) = (all[k].1.clone(), pen.at);
        let mut e = from.clone();
        e.at = pen.at + BEFORE.len() as u64 + 4 + e.write().len() as u64 + 8;
        for round in 0.. {
            pen.go(begin)?;
            pen.line(&e)?;
            if copy(z, &from, &mut pen, &|n| { let d = done.load(SeqCst) + n / COPY; step(d, d, made.load(SeqCst) + n) })? { break }
            if round > 0 || !z.heal() { return Err(format!("This archive is damaged at {}, so nothing was changed. Try to repair it first.", e.path().display())) }
        }
        pen.f.set_len(pen.at).map_err(|x| pen.no(x))?;
        done.fetch_add(e.len / COPY, SeqCst);
        made.fetch_add(e.len, SeqCst);
        all[k].1 = e;
    }
    // Nothing to pack for these: folders, copies, and what is there now.
    let there: Vec<bool> = (0..all.len()).map(|k| all[k].1.kind == FOLDER || all[k].1.at > 0 || copy_of.contains_key(&k)).collect();
    for &k in copy_of.keys().filter(|k| all[**k].1.at == 0) { done.fetch_add(all[k].1.size, SeqCst); note(News::End(all[k].0.clone(), 0)) }
    let mut k = 0;
    while k < all.len() {
        if stopped() || !tell() { return Err(STOPPED.into()) }
        // As many small files at once as fit in the memory that we allow ourselves.
        let (mut end, mut bytes, mut count) = (k, 0, 0);
        while end < all.len() && count < 256 {
            let (p, e) = &all[end];
            if !there[end] {
                if slow(p, e) || bytes > 0 && bytes + e.size > TOGETHER { break }
                bytes += e.size;
                count += 1;
            }
            end += 1;
        }
        let next = AtomicUsize::new(k);
        let ready: Mutex<HashMap<usize, Result<(Option<Vec<u8>>, Vec<u8>, [u8; 32]), String>>> = Mutex::new(HashMap::new());
        let left = AtomicUsize::new(count.min(pool::limit() + 2));
        let (list, there) = (&all, &there);
        let r = std::thread::scope(|s| {
            for _ in 0..left.load(SeqCst) {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, SeqCst);
                        if i >= end || stopped() { break }
                        let (p, e) = &list[i];
                        crate::watch::set_name(&p.to_string_lossy());
                        if there[i] { continue }
                        note(News::Begin(p.clone()));
                        let r = if e.kind == TAKEN { if still(p, e) { take(t, p, e).map(|z| (Some(z), Vec::new(), e.hash)) } else { Err(changed(p)) } } else { fs::read(p).map_err(|e| format!("Can't read {}: {e}", p.display())).and_then(|d| {
                            if d.len() as u64 != e.size || !same_as(p, e) { return Err(changed(p)) }
                            let hash = pool::work(|| sha256(&d));
                            let z = small(t, &d, is_video(p) && !is_text(p));
                            // What was packed is restored and compared. That asks for its places itself: inside of `work` it would wait for
                            // helpers that find no place, for ever when all places are taken this way.
                            if let Some(z) = &z { if !format::info(z, z.len() as u64).is_ok_and(|i| i.hash == hash && i.size == e.size) || format::unpack(t, z).as_ref() != Ok(&d) { return Err("The check failed, so nothing was saved.".into()) } }
                            Ok(match z { Some(z) => (Some(z), Vec::new(), hash), None => (None, d, hash) })
                        }) };
                        let len = r.as_ref().map_or(0, |(z, plain, _)| z.as_ref().unwrap_or(plain).len() as u64);
                        made.fetch_add(len, SeqCst);
                        done.fetch_add(e.size, SeqCst);
                        note(News::End(p.clone(), len));
                        ready.lock().unwrap().insert(i, r);
                    }
                    left.fetch_sub(1, SeqCst);
                });
            }
            while left.load(SeqCst) > 0 { if !tell() { break } std::thread::sleep(Duration::from_millis(if count > 8 { 100 } else { 20 })) }
        });
        let () = r;
        if stopped() { return Err(STOPPED.into()) }
        let mut ready = ready.into_inner().unwrap();
        for i in k..end {
            if let Some(r) = ready.remove(&i) {
                let (z, plain, hash) = r?;
                let e = &mut all[i].1;
                let d = z.as_ref().unwrap_or(&plain);
                (e.kind, e.hash, e.len, e.sum) = (if z.is_some() { PACKED } else { PLAIN }, hash, d.len() as u64, pool::work(|| sha256(d)));
                e.at = pen.at + BEFORE.len() as u64 + 4 + e.write().len() as u64 + 8;
                let e = e.clone();
                pen.line(&e)?;
                pen.put(d)?;
            } else if !there[i] { return Err(format!("Can't read {}", all[i].0.display())) }
        }
        k = end;
        if k < all.len() {
            let (p, e) = &all[k];
            if !there[k] && slow(p, e) {
                let (before, was) = (done.load(SeqCst), made.load(SeqCst));
                pool::set_made(0, 0);
                note(News::Begin(p.clone()));
                let e = if e.kind == TAKEN { if !still(p, e) { return Err(changed(p)) } take_large(t, p, e, &mut pen, &|n| step(before + n, before + n, was + (n as u128 * e.len as u128 / e.size.max(1) as u128) as u64))? }
                    else { large(t, p, e, &mut pen, &|n| { let (a, b) = pool::made(); step(before + n, before + a, was + b) })? };
                made.fetch_add(e.len, SeqCst);
                done.fetch_add(e.size, SeqCst);
                note(News::End(p.clone(), e.len));
                all[k].1 = e;
                k += 1;
            }
        }
    }
    // Copies and folders have only a line.
    for k in 0..all.len() {
        if let Some(&o) = copy_of.get(&k) {
            if sums[&o] != all[o].1.hash || all[o].1.at == 0 { return Err(changed(&all[o].0)) }
            let o = all[o].1.clone();
            let e = &mut all[k].1;
            (e.kind, e.hash, e.at, e.len, e.skip, e.sum) = (o.kind, o.hash, o.at, o.len, o.skip, o.sum);
        } else if all[k].1.kind != FOLDER { if sums.get(&k).is_some_and(|h| *h != all[k].1.hash) { return Err(changed(&all[k].0)) } continue }
        pen.line(&all[k].1.clone())?;
    }
    let list: Vec<Entry> = all.iter().map(|e| e.1.clone()).collect();
    let text: Vec<u8> = list.iter().flat_map(|e| e.write()).collect();
    let hash = sha256(&text);
    let tight = if text.len() < 1 << 20 { any::pack(t, &text).filter(|z| any::unpack(t, z, text.len()).as_ref() == Some(&text)).map(|z| (1u64, z)) } else { blocks::squeeze(&text).filter(|z| blocks::expand(z, text.len()).as_ref() == Some(&text)).map(|z| (2, z)) };
    let (how, z) = tight.unwrap_or((0, text.clone()));
    let at = pen.at;
    pen.put(&z)?;
    pen.put(&[&at.to_le_bytes()[..], &(z.len() as u64).to_le_bytes(), &(text.len() as u64 | how << 56).to_le_bytes(), &(list.len() as u64).to_le_bytes(), &hash, END].concat())?;
    // The folder must still be as it was at the start, or the archive would be a mix of two moments.
    let now = again()?;
    if now.len() != was.len() { return Err(gone()) }
    for (a, b) in now.iter().zip(&was) { if a.1.path != b.1.path || (a.1.kind == TAKEN) != (b.1.kind == TAKEN) || a.1.kind == TAKEN && (a.1.len, a.1.hash) != (b.1.len, b.1.hash) || a.1.kind.min(1) != b.1.kind.min(1) || a.1.kind != FOLDER && (a.1.size, a.1.modified) != (b.1.size, b.1.modified) { return Err(changed(&a.0)) } }
    pen.go(0)?;
    pen.put(&format::blocks_header(Kind::Archive, NOTE, total, &hash))?;
    pen.f.seek(SeekFrom::End(0)).map_err(|e| pen.no(e))?;
    Ok((total, list))
}

/// One large file, straight from disk to disk.
fn large(t: &Tables, p: &Path, e: &Entry, pen: &mut Pen, step: &dyn Fn(u64) -> bool) -> Result<Entry, String> {
    let no = |e: std::io::Error| format!("Can't read {}: {e}", p.display());
    let mut e = e.clone();
    crate::watch::set_name(&p.to_string_lossy());
    let mut from = File::open(p).map_err(no)?;
    let begin = pen.at;
    pen.line(&e)?; // written again at the end, when all is known
    e.at = pen.at;
    let start = format::blocks_header(Kind::Blocks, 0, e.size, &[0; 32]);
    pen.put(&start)?;
    let mut to = Summed(&mut *pen.f, Sha256::new(), 0);
    match blocks::pack(t, &mut from, e.size, &mut to, step) {
        Ok((hash, n, kind, note)) if (start.len() as u64 + n) * 100 < e.size * 99 => {
            let sum = to.1.finish();
            pen.go(e.at)?;
            pen.put(&format::blocks_header(kind, note, e.size, &hash))?;
            (e.kind, e.hash, e.len, e.skip, e.sum) = (PACKED, hash, start.len() as u64 + n, start.len() as u32, sum);
        }
        r => {
            if let Err(m) = r { if m != blocks::NO_GAIN && !m.starts_with(blocks::NO_METHOD) { return Err(if m == STOPPED { m } else { format!("{}: {m}", p.display()) }) } }
            pen.go(e.at)?;
            pen.f.set_len(e.at).map_err(|x| pen.no(x))?;
            from.seek(SeekFrom::Start(0)).map_err(no)?;
            let mut to = Summed(&mut *pen.f, Sha256::new(), 0);
            let mut part = vec![0u8; 8 << 20];
            loop {
                if stopped() { return Err(STOPPED.into()) }
                let n = from.read(&mut part).map_err(no)?;
                if n == 0 { break }
                to.write_all(&part[..n]).map_err(|x| format!("Can't write {}: {x}", pen.target.display()))?;
                pool::set_made(to.2, to.2);
                step(to.2);
            }
            let (sum, n) = (to.1.finish(), to.2);
            (e.kind, e.hash, e.len, e.skip, e.sum) = (PLAIN, sum, n, 0, sum);
        }
    }
    if e.kind == PLAIN && e.len != e.size || !same_as(p, &e) { return Err(changed(p)) }
    pen.go(begin)?;
    pen.line(&e)?;
    pen.go(e.at + e.len)?;
    Ok(e)
}

/// The list of an archive. If its end is damaged, the lines in front of the files give the same.
/// Copying goes this much faster than packing: for the time that is left.
pub const COPY: u64 = 50;

/// One file from archive to archive. False: it is damaged.
fn copy(z: &mut Healed, e: &Entry, pen: &mut Pen, step: &dyn Fn(u64) -> bool) -> Result<bool, String> {
    let (mut left, mut h, mut part, mut skip) = (e.len, Sha256::new(), vec![0u8; (4 << 20).min(e.len.max(1)) as usize], e.skip as usize);
    if z.seek(SeekFrom::Start(e.at)).is_err() { return Ok(false) }
    while left > 0 {
        if stopped() || !step(e.len - left) { return Err(STOPPED.into()) }
        let n = left.min(part.len() as u64) as usize;
        if z.read_exact(&mut part[..n]).is_err() { return Ok(false) }
        if left == e.len && e.kind == PACKED && !format::info(&part[..n.min(400)], e.len).is_ok_and(|i| i.hash == e.hash && i.size == e.size) { return Ok(false) }
        let head = skip.min(n);
        skip -= head;
        h.update(&part[head..n]);
        pen.put(&part[..n])?;
        left -= n as u64;
    }
    Ok(h.finish() == e.sum)
}

/// What to change in an archive.
pub enum Change<'a> { /** These go, and all that is in them. */ Remove(&'a [PathBuf]), /** These come into the folder `into`. What is there already: Some(true) takes its place, Some(false) is left out, None is an error. */ Add { files: &'a [PathBuf], into: &'a Path, replace: Option<bool>, /** .fka files go in as what they were made of */ convert: bool } }

/// Begins the message when files are in the archive already.
pub const THERE: char = '\u{1}';

/// Writes the changed archive to `f`. The old one is only read. `None`: there is nothing to change.
pub fn change(t: &Tables, path: &Path, what: &Change, f: &mut File, target: &Path, step: &dyn Fn(u64, u64, u64) -> bool) -> Result<Option<(u64, Vec<Entry>)>, String> {
    let mut z = Healed::open(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let n = z.size();
    let mut old = match list(t, &mut z, n) { Ok(l) => l, Err(e) => { if !z.heal() { return Err(e) } let n = z.size(); list(t, &mut z, n)? } };
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let (mut new, mut roots): (Look, Vec<(&PathBuf, Vec<u16>)>) = (Vec::new(), Vec::new());
    match what {
        Change::Remove(gone) => {
            let gone: Vec<(String, &PathBuf)> = gone.iter().map(|p| (lower(p), p)).collect();
            if let Some(g) = gone.iter().find(|g| g.0.is_empty() || !old.iter().any(|e| lower(&e.path()) == g.0)) { return Err(format!("{} is not in this archive.", g.1.display())) }
            old.retain(|e| { let p = lower(&e.path()); !gone.iter().any(|(g, _)| p == *g || p.strip_prefix(g.as_str()).is_some_and(|r| r.starts_with('\\'))) });
            if old.len() < 2 { return Err("This would leave nothing in the archive. Delete the .fka file itself instead.".into()) }
        }
        Change::Add { files, into, replace, convert } => {
            // The names that are there: small letters -> as it is written, and is it a folder?
            let mut names: HashMap<String, (Vec<u16>, bool)> = old.iter().map(|e| (lower(&e.path()), (e.path.clone(), e.kind == FOLDER))).collect();
            let Some((base, true)) = names.get(&lower(into)).cloned() else { return Err(format!("There is no folder {} in this archive.", into.display())) };
            let join = |a: &[u16], b: &[u16]| { let mut p = a.to_vec(); if !p.is_empty() && !b.is_empty() { p.push(92) } p.extend(b); p };
            let mut clash = Vec::new();
            let mut coming: Look = Vec::new();
            for r in files.iter() {
                if fs::symlink_metadata(r).is_ok_and(|m| m.file_type().is_symlink()) { return Err(format!("{} is a link to another place. An archive can't contain links: add the real file or folder.", r.display())) }
                let Some(name) = r.file_name() else { return Err("A whole drive can't be added.".into()) };
                let root = join(&base, &name.encode_wide().collect::<Vec<_>>());
                for (p, mut e) in look(r)? {
                    e.path = join(&root, &e.path);
                    if !e.safe() { return Err(format!("The name of {} can't be kept in an archive.", p.display())) }
                    coming.push((p, e));
                }
                roots.push((r, root));
            }
            if *convert { Convert::new().run(&mut coming)? }
            {
                for (p, mut e) in coming {
                    // A folder that is there already keeps the way its name is written, and its date.
                    let whole: PathBuf = std::ffi::OsString::from_wide(&e.path).into();
                    let up = names[&lower(whole.parent().unwrap_or(Path::new("")))].0.clone();
                    e.path = join(&up, &whole.file_name().unwrap_or_default().encode_wide().collect::<Vec<_>>());
                    if !e.safe() { return Err(format!("The name of {} can't be kept in an archive.", p.display())) }
                    let key = lower(&whole);
                    match names.get(&key) {
                        Some((_, folder)) if *folder != (e.kind == FOLDER) => return Err(format!("{} is a file in one place and a folder in the other. Rename one of them.", e.path().display())),
                        Some((_, true)) => continue,
                        Some((_, false)) => {
                            clash.push(e.path().display().to_string());
                            if *replace != Some(true) { continue }
                            old.retain(|o| lower(&o.path()) != key);
                            if new.iter().any(|(_, n)| lower(&n.path()) == key) { return Err(format!("Two of these files have the same name: {}", e.path().display())) }
                        }
                        None => { names.insert(key, (e.path.clone(), e.kind == FOLDER)); }
                    }
                    new.push((p, e));
                }
            }
            if !clash.is_empty() && replace.is_none() { return Err(format!("{THERE}{}\t{}", clash.len(), clash[..clash.len().min(5)].join("; "))) }
            if new.is_empty() { return Ok(None) }
        }
    }
    let need = old.iter().map(|e| e.len).sum::<u64>() + new.iter().map(|e| if e.1.kind == TAKEN { e.1.len } else { e.1.size }).sum::<u64>();
    let need = need + need / 40 + (8 << 20);
    room(target, need, ": the changed archive is written next to the old one first")?;
    let mut all: Look = old.into_iter().map(|e| (PathBuf::new(), e)).chain(new).collect();
    all.sort_by(|a, b| a.1.path.split(|c| *c == 92).cmp(b.1.path.split(|c| *c == 92)));
    let before: Look = all.iter().filter(|a| !a.0.as_os_str().is_empty()).cloned().collect();
    // Everything that came with the added folders must still be there, and nothing else.
    let count: Vec<usize> = roots.iter().map(|r| look(r.0).map(|l| l.len())).collect::<Result<_, _>>()?;
    let again = || {
        for (r, n) in roots.iter().zip(&count) { if look(r.0)?.len() != *n { return Err(changed(r.0)) } }
        before.iter().map(|(p, e)| { let m = fs::symlink_metadata(p).map_err(|_| changed(p))?; if e.kind == TAKEN { return Ok((p.clone(), Entry { len: m.len(), ..e.clone() })) } Ok((p.clone(), Entry { size: if e.kind == FOLDER { 0 } else { m.len() }, modified: m.last_write_time(), ..e.clone() })) }).collect()
    };
    build(t, all, Some(&mut z), &again, &|| "Files were added or removed in the folder during the work. Try again.".into(), f, target, step).map(Some)
}

/// The list of all files.
pub fn list(t: &Tables, z: &mut (impl Read + Seek), total: u64) -> Result<Vec<Entry>, String> {
    let mut start = Vec::new();
    z.seek(SeekFrom::Start(0)).and_then(|_| Read::by_ref(z).take(400).read_to_end(&mut start)).map_err(|e| format!("Can't read this file: {e}"))?;
    let i = format::info(&start, total)?;
    if i.kind != Kind::Archive { return Err("This is not an archive of a folder.".into()) }
    let mut read = |at: u64, n: u64| -> Option<Vec<u8>> { if n > 1 << 32 || at.checked_add(n)? > total { return None } let mut d = vec![0; n as usize]; z.seek(SeekFrom::Start(at)).ok()?; z.read_exact(&mut d).ok()?; Some(d) };
    let parse = |text: &[u8]| -> Option<Vec<Entry>> { let mut d = text; let mut all = Vec::new(); while !d.is_empty() { all.push(Entry::read(&mut d)?) } (sha256(text) == i.hash).then_some(all) };
    let mut end = || -> Option<Vec<Entry>> {
        for n in if i.repair { crate::repair::sizes(total) } else { vec![total] } {
            let Some(f) = n.checked_sub(FOOT).and_then(|at| read(at, FOOT)).filter(|f| f.ends_with(END)) else { continue };
            let v = |k: usize| u64::from_le_bytes(f[k * 8..k * 8 + 8].try_into().unwrap());
            let (at, len, how, size) = (v(0), v(1), v(2) >> 56, v(2) & ((1 << 56) - 1));
            if size > 1 << 32 { continue }
            let d = read(at, len)?;
            let text = match how { 0 => d, 1 => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| any::unpack(t, &d, size as usize))).ok()??, 2 => blocks::expand(&d, size as usize)?, _ => return None };
            return parse(&text);
        }
        None
    };
    if let Some(all) = end() { return Ok(all) }
    // From file to file.
    let (mut at, mut all) = (i.start as u64, Vec::new());
    while let Some(h) = read(at, 12).filter(|h| h.starts_with(BEFORE)) {
        let n = u32::from_le_bytes(h[8..12].try_into().unwrap()) as u64;
        let Some(b) = read(at + 12, n + 8) else { break };
        let (b, check) = b.split_at(n as usize);
        if sha256(b)[..8] != *check { break }
        let Some(e) = Entry::read(&mut &b[..]) else { break };
        at += 20 + n;
        if e.kind != FOLDER && e.at == at { at += e.len }
        all.push(e);
    }
    all.sort_by(|a, b| a.path.split(|c| *c == 92).cmp(b.path.split(|c| *c == 92)));
    let text: Vec<u8> = all.iter().flat_map(|e| e.write()).collect();
    if sha256(&text) != i.hash { return Err(DAMAGED.into()) }
    Ok(all)
}

/// Reads all from the disk again and compares it with what was meant to be written. `step` hears how many bytes of the archive were read.
pub fn verify(t: &Tables, path: &Path, wanted: &[Entry], step: &dyn Fn(u64) -> bool) -> Result<bool, String> {
    let no = |e: std::io::Error| format!("Can't read {}: {e}", path.display());
    let mut f = File::open(path).map_err(no)?;
    let total = f.metadata().map_err(no)?.len();
    if list(t, &mut f, total)? != wanted { return Ok(false) }
    let mut seen = std::collections::HashSet::new();
    let mut done = 0;
    for e in wanted.iter().filter(|e| e.kind != FOLDER) {
        if e.len > 0 && !seen.insert(e.at) { continue }
        f.seek(SeekFrom::Start(e.at)).map_err(no)?;
        if e.kind == PACKED {
            let mut h = Vec::new();
            Read::by_ref(&mut f).take(400.min(e.len)).read_to_end(&mut h).map_err(no)?;
            if !format::info(&h, e.len).is_ok_and(|i| i.hash == e.hash && i.size == e.size) { return Ok(false) }
            f.seek(SeekFrom::Start(e.at + e.skip as u64)).map_err(no)?;
        }
        match sum_with(&mut f, e.len - e.skip as u64, &mut |n| step(done + n)) { Ok(h) => if h != e.sum { return Ok(false) }, Err(_) if stopped() => return Err(STOPPED.into()), Err(x) => return Err(no(x)) }
        done += e.len;
        if !step(done) { return Err(STOPPED.into()) }
    }
    Ok(true)
}

/// Does this folder have the same files, bit for bit, as the archive?
pub fn same(t: &Tables, path: &Path, folder: &Path, convert: bool) -> Result<bool, String> {
    let mut z = Healed::open(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let n = z.size();
    let all = list(t, &mut z, n)?;
    let mut now = look(folder)?;
    if convert { Convert::new().run(&mut now)? }
    if now.len() != all.len() || now.iter().zip(&all).any(|(a, b)| a.1.path != b.path || a.1.size != b.size || (a.1.kind == FOLDER) != (b.kind == FOLDER)) { return Ok(false) }
    for ((p, n), e) in now.iter().zip(&all).filter(|e| e.1.kind != FOLDER) { if if n.kind == TAKEN { n.hash } else { checksum(p).map_err(|e| format!("Can't read {}: {e}", p.display()))? } != e.hash { return Ok(false) } }
    Ok(true)
}

/// May these originals go? The whole archive is restored from the disk, then every original is read and compared with it.
/// `files`: one folder that was archived, or what `join` got. `tell` hears of each file: None if it is in the archive bit for bit, or why it must stay.
pub fn covers(t: &Tables, path: &Path, files: &[PathBuf], convert: bool, step: &dyn Fn(u64) -> bool, tell: &mut dyn FnMut(&Path, Option<&str>)) -> Result<u64, String> {
    let d = unpack(t, path, None, &[], &|n| step(n / 2))?;
    if !d.lost.is_empty() || d.healed { return Err("This archive is damaged. Your originals stay where they are. Repair the archive first.".into()) }
    let mut z = Healed::open(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let n = z.size();
    let all: HashMap<Vec<u16>, Entry> = list(t, &mut z, n)?.into_iter().map(|e| (e.path.clone(), e)).collect();
    let c = Convert::new();
    let folder = files.len() == 1 && files[0].is_dir();
    let now = if folder { let mut l = look(&files[0])?; if convert { c.run(&mut l)? } l } else { gather(files, 0, &c)? };
    let (mut read, mut good) = (0, 0);
    for (p, e) in now.iter().filter(|a| folder || a.1.kind != FOLDER) {
        if stopped() || !step(d.bytes / 2 + read.min(d.bytes) / 2) { return Err(STOPPED.into()) }
        let why = match all.get(&e.path) {
            None => Some("it is not in the archive"),
            Some(o) if (o.kind == FOLDER) != (e.kind == FOLDER) || o.size != e.size => Some("it was changed after the archive was made"),
            Some(o) if e.kind != FOLDER && (if e.kind == TAKEN { e.hash } else { checksum(p).map_err(|x| if stopped() { STOPPED.into() } else { format!("Can't read {}: {x}", p.display()) })? }) != o.hash => Some("it was changed after the archive was made"),
            _ => None,
        };
        read += e.size;
        if e.kind != FOLDER || why.is_some() { tell(p, why) }
        if e.kind != FOLDER && why.is_none() { good += e.size }
    }
    for (p, place, hash) in c.1.borrow().iter() { let ok = all.get(place).is_some_and(|o| o.hash == *hash); tell(p, (!ok).then_some("it is not in the archive")) }
    Ok(good)
}

/// Are these files in the archive, anywhere and under any name? Those that are there are restored from the disk now, to prove it.
/// A single .fka counts as what it was made of. `tell` hears of each: None if the archive gives it back bit for bit, or why it must stay.
pub fn holds(t: &Tables, path: &Path, files: &[PathBuf], step: &dyn Fn(u64, u64) -> bool, tell: &mut dyn FnMut(&Path, Option<&str>)) -> Result<u64, String> {
    let mut z = Healed::open(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let n = z.size();
    let all = list(t, &mut z, n)?;
    let known: HashMap<([u8; 32], u64), &Entry> = all.iter().filter(|e| e.kind != FOLDER).map(|e| ((e.hash, e.size), e)).collect();
    let whole = files.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum::<u64>();
    let (mut read, mut good, mut found, mut only) = (0, 0, Vec::new(), std::collections::BTreeMap::new());
    for f in files {
        if stopped() || !step(read, whole * 2) { return Err(STOPPED.into()) }
        let len = fs::symlink_metadata(f).ok().filter(|m| m.is_file()).map(|m| m.len());
        let single = || { let mut b = Vec::new(); File::open(f).ok()?.take(400).read_to_end(&mut b).ok()?; format::info(&b, len?).ok().filter(|i| i.kind != Kind::Archive).map(|i| (i.hash, i.size)) };
        let key = if is_packed(f) { single() } else { None }.or_else(|| Some((checksum(f).ok()?, len?)));
        if stopped() { return Err(STOPPED.into()) }
        read += len.unwrap_or(0);
        let e = key.and_then(|k| known.get(&k));
        if let Some(e) = e { only.insert(e.path.clone(), e.path()); }
        found.push((f, e));
    }
    if !only.is_empty() {
        let only: Vec<PathBuf> = only.into_values().collect();
        let size = all.iter().map(|e| e.size).sum::<u64>().max(1);
        let d = unpack(t, path, None, &only, &|n| step(whole + (n.min(size) as u128 * whole as u128 / size as u128) as u64, whole * 2))?;
        if !d.lost.is_empty() || d.healed { return Err("This archive is damaged. Your files stay where they are. Repair the archive first.".into()) }
    }
    for (f, e) in found { tell(f, if e.is_none() { Some("it is not in the archive as it is now") } else { None }); good += e.map_or(0, |e| e.size) }
    Ok(good)
}

/// The picture that shows what this file in an archive looks like: what the camera put in it, or the file itself.
pub fn picture(t: &Tables, z: &mut Healed, e: &Entry) -> Result<Vec<u8>, String> {
    if e.kind == FOLDER || e.size > 1 << 30 || e.len > 1 << 30 { return Err("This file is too large to be shown here.".into()) }
    let mut d = vec![0; e.len as usize];
    z.seek(SeekFrom::Start(e.at)).and_then(|_| z.read_exact(&mut d)).map_err(|_| DAMAGED)?;
    // A single .fka that is in the archive as it is shows its photo too.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| format::preview(t, &d, e.len))).unwrap_or(Err(DAMAGED.into()))
}

fn time(v: u64) -> SystemTime {
    const BASE: u64 = 116_444_736_000_000_000;
    let part = |n: u64| Duration::new(n / 10_000_000, (n % 10_000_000) as u32 * 100);
    if v >= BASE { UNIX_EPOCH + part(v - BASE) } else { UNIX_EPOCH - part(BASE - v) }
}
/// Dates and attributes as they were.
fn dress(p: &Path, e: &Entry) -> std::io::Result<()> {
    #[link(name = "kernel32")]
    extern "system" { fn SetFileAttributesW(path: *const u16, attributes: u32) -> i32; }
    let f = fs::OpenOptions::new().access_mode(0x100).custom_flags(0x0200_0000).open(p)?;
    f.set_times(fs::FileTimes::new().set_modified(time(e.modified)).set_created(time(e.created)))?;
    drop(f);
    let mut w: Vec<u16> = std::path::absolute(p)?.as_os_str().encode_wide().collect();
    if w.len() > 240 && !w.starts_with(&[92, 92]) { w.splice(0..0, "\\\\?\\".encode_utf16()); }
    w.push(0);
    if unsafe { SetFileAttributesW(w.as_ptr(), if e.attributes == 0 { 0x80 } else { e.attributes }) } == 0 { return Err(std::io::Error::last_os_error()) }
    Ok(())
}

/// Restores one file of the archive. With `to` = None it is only checked.
fn restore(t: &Tables, z: &mut Healed, e: &Entry, to: Option<&Path>, step: &dyn Fn(u64) -> bool) -> Result<(), String> {
    let bad = |_| DAMAGED.to_string();
    let no = |x: std::io::Error| format!("Can't write it: {x}");
    let mut f = to.map(|p| fs::OpenOptions::new().write(true).create_new(true).open(p)).transpose().map_err(no)?;
    let mut sink = std::io::sink();
    let out: &mut dyn Write = match &mut f { Some(f) => f, None => &mut sink };
    z.seek(SeekFrom::Start(e.at)).map_err(bad)?;
    if e.kind == PACKED {
        let mut h = Vec::new();
        Read::by_ref(z).take(400.min(e.len)).read_to_end(&mut h).map_err(bad)?;
        let i = format::info(&h, e.len).map_err(|_| DAMAGED)?;
        if i.size != e.size || i.hash != e.hash || i.kind == Kind::Archive { return Err(DAMAGED.into()) }
        if i.kind.large() {
            z.seek(SeekFrom::Start(e.at + i.start as u64)).map_err(bad)?;
            struct All<'a>(&'a mut dyn Write);
            impl Write for All<'_> { fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.write(b) } fn flush(&mut self) -> std::io::Result<()> { self.0.flush() } }
            if blocks::unpack(t, i.kind, z, e.size, &mut All(out), step)? != e.hash { return Err(DAMAGED.into()) }
        } else {
            z.seek(SeekFrom::Start(e.at)).map_err(bad)?;
            let d = blocks::full(z, e.len as usize).map_err(bad)?;
            out.write_all(&format::unpack(t, &d)?).map_err(no)?;
        }
    } else {
        let (mut left, mut h, mut part) = (e.len, Sha256::new(), vec![0u8; (4 << 20).min(e.len.max(1)) as usize]);
        if e.len != e.size { return Err(DAMAGED.into()) }
        while left > 0 {
            if stopped() { return Err(STOPPED.into()) }
            let n = left.min(part.len() as u64) as usize;
            z.read_exact(&mut part[..n]).map_err(bad)?;
            h.update(&part[..n]);
            out.write_all(&part[..n]).map_err(no)?;
            left -= n as u64;
            step(e.len - left);
        }
        if h.finish() != e.hash { return Err(DAMAGED.into()) }
    }
    if let (Some(f), Some(p)) = (f, to) {
        f.sync_all().map_err(no)?;
        drop(f);
        // What the disk has now, not what we think we wrote.
        if checksum(p).map_err(no)? != e.hash { return Err("Can't write it: the disk returned different data".into()) }
        dress(p, e).map_err(no)?;
    }
    Ok(())
}

/// What came of it: files that are good, whether damage was put right on the way, and what could not be restored.
pub struct Done { pub files: usize, pub bytes: u64, pub healed: bool, pub lost: Vec<String> }

/// Restores the files in `to` (a new folder), or checks them all when there is none. `only`: these files, or all in these folders.
pub fn unpack(t: &Tables, path: &Path, to: Option<&Path>, only: &[PathBuf], step: &dyn Fn(u64) -> bool) -> Result<Done, String> {
    let no = |e: std::io::Error| format!("Can't read this file: {e}");
    let mut z = Healed::open(path).map_err(no)?;
    let mut healed = false;
    let n = z.size();
    let all = match list(t, &mut z, n) { Ok(l) => l, Err(e) => { if !z.heal() { return Err(e) } healed = true; let n = z.size(); list(t, &mut z, n)? } };
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let wanted: Vec<String> = only.iter().map(|p| lower(p)).collect();
    // The path itself, or a folder that it is in.
    let names: std::collections::HashSet<&str> = wanted.iter().map(|w| w.as_str()).collect();
    let chosen: Vec<&Entry> = all.iter().filter(|e| wanted.is_empty() || { let p = lower(&e.path()); names.contains(p.as_str()) || p.match_indices('\\').any(|(k, _)| names.contains(&p[..k])) }).collect();
    let there: std::collections::HashSet<String> = if only.is_empty() { Default::default() } else { all.iter().map(|e| lower(&e.path())).collect() };
    if let Some(w) = wanted.iter().zip(only).find(|w| !there.contains(w.0)) { return Err(format!("{} is not in this archive.", w.1.display())) }
    let total: u64 = chosen.iter().map(|e| e.size).sum();
    let write = |e: std::io::Error| format!("Can't write: {e}");
    if let Some(to) = to {
        if let Some(free) = space(to).filter(|f| *f < total + (8 << 20)) { return Err(format!("There is not enough space: {:.1} GB are needed, and {:.1} GB are free.", total as f64 / 1e9, free as f64 / 1e9)) }
        fs::create_dir_all(to).map_err(write)?;
        for e in &chosen { let p = exact(&to.join(e.path())); fs::create_dir_all(if e.kind == FOLDER { &p } else { p.parent().unwrap() }).map_err(write)?; }
    }
    let good = Mutex::new((z, healed, false)); // the archive, healed, already tried
    let lost = Mutex::new(Vec::new());
    let (files, done, parts) = (AtomicUsize::new(0), AtomicU64::new(0), AtomicU64::new(0)); // parts: of the files that are not finished
    let one = |e: &Entry, step: &dyn Fn(u64) -> bool| {
        if stopped() { return }
        let place = to.map(|t| exact(&t.join(e.path())));
        crate::watch::set_name(&path.join(e.path()).to_string_lossy());
        let run = || -> Result<(), String> {
            let mut z = good.lock().unwrap().0.again().map_err(no)?;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| restore(t, &mut z, e, place.as_deref(), step))).unwrap_or(Err(DAMAGED.into()))
        };
        let mut r = run();
        if r.is_err() && !stopped() {
            if let Some(p) = &place { let _ = fs::remove_file(p); }
            { let mut g = good.lock().unwrap(); if !g.2 { g.2 = true; if g.0.heal() { g.1 = true } } }
            r = run();
        }
        match r {
            Ok(()) => { files.fetch_add(1, SeqCst); }
            Err(x) => { if let Some(p) = &place { let _ = fs::remove_file(p); } if x != STOPPED { lost.lock().unwrap().push(format!("{}: {}", e.path().display(), x)) } }
        }
        done.fetch_add(e.size, SeqCst);
    };
    // Small files side by side, then the large ones, which use all threads themselves.
    let (few, many): (Vec<&Entry>, Vec<&Entry>) = chosen.iter().copied().filter(|e| e.kind != FOLDER).partition(|e| e.size > SMALL);
    let (next, busy, left) = (AtomicUsize::new(0), AtomicU64::new(0), AtomicUsize::new(many.len().min(pool::limit() + 2)));
    std::thread::scope(|s| {
        for _ in 0..left.load(SeqCst) {
            s.spawn(|| {
                while let Some(e) = many.get(next.fetch_add(1, SeqCst)) {
                    while busy.load(SeqCst) > TOGETHER && !stopped() { std::thread::sleep(Duration::from_millis(5)) }
                    busy.fetch_add(e.size, SeqCst);
                    let seen = std::cell::Cell::new(0u64);
                    let part = |n: u64| { parts.fetch_add(n.wrapping_sub(seen.replace(n)), SeqCst); };
                    one(e, &|n| { part(n.min(e.size)); !stopped() });
                    part(0);
                    busy.fetch_sub(e.size, SeqCst);
                }
                left.fetch_sub(1, SeqCst);
            });
        }
        while left.load(SeqCst) > 0 { step((done.load(SeqCst) + parts.load(SeqCst)).min(total)); std::thread::sleep(Duration::from_millis(20)) }
    });
    for e in few { let n = done.load(SeqCst); one(e, &|k| step(n + k)) }
    if stopped() { return Err(STOPPED.into()) }
    // The folders last: every new file in them changes their date.
    if let Some(to) = to { for e in chosen.iter().rev().filter(|e| e.kind == FOLDER) { dress(&exact(&to.join(e.path())), e).map_err(write)? } }
    let healed = good.into_inner().unwrap().1;
    Ok(Done { files: files.into_inner(), bytes: total, healed, lost: lost.into_inner().unwrap() })
}

/// Free bytes at this place. None if Windows doesn't know.
fn space(p: &Path) -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" { fn GetDiskFreeSpaceExW(path: *const u16, free: *mut u64, all: *mut u64, left: *mut u64) -> i32; }
    let p = std::path::absolute(p).ok()?;
    let p = p.ancestors().find(|p| p.exists())?;
    let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    let mut n = 0;
    (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(n)
}
