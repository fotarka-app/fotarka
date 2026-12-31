//! Fotarka: packs photos and videos without losing anything.
mod reuse;
use fotarka::{archive, camera, repair::{self, Healed}, watch, blocks, coder::Tables, format, look, kinds::*, pool::{self, STOP}, settings::{self, Settings}, sha256::Sha256};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::fs::FileTimesExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

/// A line for whoever listens. If the window is gone, the work must end properly, not with a crash that leaves half a file.
macro_rules! say { ($($a:tt)*) => {{ let _ = writeln!(std::io::stdout(), $($a)*); }} }

const HELP: &str = "Fotarka 1.16.0 - packs photos and videos without losing anything

  fka pack    [-o folder] photos or folders...   makes photo.arw.fka files
  fka unpack  [-o folder] files or folders...    restores the exact files
  fka cache   files or folders...                restores for other programs in the cache folder, only once
  fka check   files or folders...                restores in memory and compares the checksum
  fka repair  files or folders...                puts small damage right, with the repair data in the files
  fka protect files or folders...                adds repair data to files of older versions
  fka compare [-o folder] photos or folders...   are they packed, and does that restore exactly these photos?
  fka estimate photos or folders...              packs a few of them to see how much would be saved
  fka archive [-o folder] folders...             puts each folder with all that is in it in one file: Name.fka
  fka join    new.fka files or folders...        puts files from anywhere in one new archive; .fka files go in as the
                                                 files they were made of, without packing them again
  fka add     file.fka files or folders...       puts more in such an archive
  fka remove  file.fka paths...                  takes files or folders out of it, by their paths in the archive
  fka same    file.fka files or the folder...    are these originals in it as they are now, and does all of it restore?
  fka list    file.fka                           shows what is in such an archive (unpack restores the folder)
  fka watch   file output.trace                  records how the pixels are predicted, for the window
  fka preview file output.jpg                    saves the preview picture of a photo

Options:  --threads N  processor threads to use in all (0 = all of this computer)
          --low        give way to other programs
          --skip       leave out photos that are already done

          --no-repair  pack without repair data (it takes about 1.6% of the packed size)
          --smallest   H.264 and H.265 videos: 0.1 to 0.3% smaller, but about 1.4 times slower; versions before 1.4 can open them
          --smallest-jpeg   JPEG photos: 5 to 7% smaller, but about 10 times slower; versions before 1.6 can't open them
          --fast-video R3D and ProRes videos: about 3 to 5 times faster, also to restore. R3D and ProRes 422 get 1 to 2 points
                       larger, ProRes 4444 smaller. Versions before 1.15 can't open them
          --gpu        RAW photos, R3D and ProRes videos: packs them with the graphics card, many times faster and about as small.
                       The processor checks every file. Versions before 1.12 (for videos: 1.15) can't open them; without a card
                       it is done as usual
          --card NAME  the same with this graphics card, or a part of its name (can be given more than once, to use several
                       at the same time; fka cards shows them all)
          --copy       pack, with -o: files that would not get at least 3% smaller are copied to that folder as they are
          --only PATH  unpack: only this file or folder of an archive (can be given more than once)
          --convert    archive, add, same: .fka files go in as the files they were made of, as with join
          --anywhere   same: the files may be anywhere in the archive, under any name
          --into PATH  add: the folder in the archive where they go
          --replace    add: new files take the place of those with the same name
          --leave      add: files that are in the archive already are left out
          --quick      check: only read the files with repair data, which is much faster than restoring them
          --cache X    where the cache is: beside (a folder Fotarka cache next to the files, the usual), same
                       (the same folder), or the path of one folder for everything
          --types a,b    only take these kinds from folders, for example arw,jpg

It takes the photos of cameras (ARW, DNG, NEF, CR2, RAF and others), JPEG, PNG, GIF, TIFF, BMP, TGA, DPX, EXR, FITS and
nearly all other pictures, and videos: R3D, MOV, MP4, AVI, MKV, MXF, MTS, WebM, Y4M, SER, BRAW and many others.
RAW photos, JPEG, PNG, GIF, TIFF, RED, HAP, ProRes, H.264, H.265, Motion JPEG and video without compression have
methods of their own. Files that would not get at least 3% smaller, repair data included, are left as they are; HEIC and
WebP are like that.

Folders keep their name and their subfolders inside the output folder.

Originals are never changed or deleted, and existing files are never overwritten. When an archive of a folder is
changed, the one from before stays next to it as Name (before).fka.";

const EXISTS: char = '\u{1}'; // marks the message for --skip
const TAKEN: char = '\u{4}'; // another program just made this file: look again
const MEND: char = '\u{3}'; // marks damage that can be put right
const COPIED: char = '\u{5}'; // marks a file that is left as it is, with the place of its copy
/// A .fka must be at least 3% smaller than its original, also with its repair data.
fn gains(packed: u64, original: u64) -> bool {
    (packed + if PROTECT.load(SeqCst) { repair::extra(packed) } else { 0 }) * 100 < original * 97
}

thread_local! { static SHOWN: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; } // compare: the original whose .fka is tested
thread_local! { static ONLY: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) }; } // unpack: only these files of an archive
static PROTECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static CONVERT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // .fka files go in an archive as what they were made of
static BIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // compare: only for drives with a Recycle Bin
static QUICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static COPY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // pack: what can't be made smaller is copied
const HEADLESS: [&str; 2] = ["yuv", "raw"]; // pixels from the first byte on, black ones too
const KEEP: char = '\u{2}'; // marks a file that is left as it is

/// Files to work on, with their path relative to the folder that was given. What can't be read is named, and the rest goes on.
fn collect(p: &Path, base: &Path, take: &dyn Fn(&Path) -> bool, out: &mut Vec<(PathBuf, PathBuf)>, failed: &mut usize) {
    let no = |p: &Path, e: std::io::Error, failed: &mut usize| { say!("fail\t{}\tCan't read this: {e}", p.display()); *failed += 1 };
    let folder = match fs::metadata(p) { Ok(m) => m.is_dir(), Err(e) => return no(p, e, failed) };
    if !folder { return out.push((p.to_path_buf(), p.strip_prefix(base).unwrap_or(p).to_path_buf())) }
    let mut items = Vec::new();
    match fs::read_dir(p) { Ok(all) => for e in all { match e { Ok(e) => items.push(e), Err(e) => { no(p, e, failed); break } } }, Err(e) => return no(p, e, failed) }
    items.sort_by_key(|e| e.file_name());
    for e in items {
        let kind = match e.file_type() { Ok(k) => k, Err(x) => { no(&e.path(), x, failed); continue } };
        if kind.is_dir() && e.file_name().eq_ignore_ascii_case(settings::CACHE) { continue } // restored copies
        if kind.is_dir() || (kind.is_file() && take(&e.path())) { collect(&e.path(), base, take, out, failed) }
    }
}

/// Is `place` really the finished result of `source`? Its name alone does not prove that. An error says that one can't be read.
fn finished(t: &Tables, mode: &str, source: &Path, place: &Path) -> Result<bool, String> {
    let (original, packed) = if mode != "unpack" { (source, place) } else { (place, source) };
    if original.is_dir() { return if packed.is_file() && is_archive(packed) { archive::same(t, packed, original, CONVERT.load(SeqCst)) } else { Ok(false) } }
    let mut start = Vec::new();
    let no = |p: &Path, e: std::io::Error| if p == source { format!("Can't read this file: {e}") } else { format!("Can't read {}: {e}", p.display()) };
    let total = fs::metadata(packed).map_err(|e| no(packed, e))?.len();
    fs::File::open(packed).and_then(|f| f.take(400).read_to_end(&mut start)).map_err(|e| no(packed, e))?;
    let size = fs::metadata(original).map_err(|e| no(original, e))?.len();
    let Ok(i) = format::info(&start, total) else { return Ok(false) };
    Ok(size == i.size && checksum(original).map_err(|e| no(original, e))? == i.hash)
}

fn is_archive(p: &Path) -> bool {
    let mut b = Vec::new();
    fs::File::open(p).and_then(|f| Ok((f.metadata()?.len(), f.take(400).read_to_end(&mut b)?))).is_ok_and(|(n, _)| format::info(&b, n).is_ok_and(|i| i.kind == format::Kind::Archive))
}

/// A whole folder becomes one file.
fn pack_folder(t: &Tables, source: &Path, place: &Path) -> Result<(usize, usize, PathBuf), String> {
    let full = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.into()));
    let to = place.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if to.ancestors().find(|p| p.exists()).is_some_and(|p| full(p).starts_with(full(source))) { return Err("The archive can't be saved inside of the folder that is archived. Choose another place.".into()) }
    let step = |done: u64, read: u64, made: u64| { say!("part\t{}\t{done}\t{read}\t{made}", source.display()); !STOP.load(SeqCst) };
    let all = std::cell::RefCell::new((0u64, Vec::new()));
    fotarka::video::ENOUGH.store(970, SeqCst);
    save(source, place, |f| {
        *all.borrow_mut() = archive::pack(t, source, CONVERT.load(SeqCst), f, place, &step)?;
        if PROTECT.load(SeqCst) { repair::protect_file(f).map_err(|e| format!("Can't write {}: {e}", place.display()))?; }
        Ok(())
    }, |tmp| {
        // Every file inside was restored and compared one by one already: only the disk can still be wrong.
        let whole = !PROTECT.load(SeqCst) || fs::File::open(tmp).ok().and_then(|f| repair::examine_file(&f)).is_some_and(|r| r.bad == 0 && r.more == 0);
        Ok(whole && archive::verify(t, tmp, &all.borrow().1, &|_| !STOP.load(SeqCst))?)
    })?;
    let n = fs::metadata(place).map_err(|e| format!("Can't read {}: {e}", place.display()))?.len();
    let total = all.borrow().0;
    Ok((total as usize, n as usize, place.to_path_buf()))
}

/// Files that go from an archive, or come into it. The changed archive is written next to the old one, and checked. Only then it takes its place,
/// and the old one gets another name: nothing is deleted here.
/// Files from anywhere in one new archive. `place` is the archive.
fn join_files(t: &Tables, place: &Path, files: &[PathBuf]) -> Result<(usize, usize, PathBuf), String> {
    let full = |p: &Path| fs::canonicalize(p).map_err(|e| format!("Can't read {}: {e}", p.display()));
    if !has_ext(place, "fka") { return Err("The name of the archive must end in .fka.".into()) }
    if place.exists() { return Err(format!("{} already exists. Choose another name.", place.display())) }
    let to = place.parent().unwrap_or(Path::new("."));
    if !to.is_dir() { return Err(format!("There is no folder {}", to.display())) }
    let to = full(to)?;
    for p in files { let f = full(p)?; if f.is_dir() && to.starts_with(f) { return Err("The archive can't be saved inside of a folder that goes into it. Choose another place.".into()) } }
    let step = |done: u64, read: u64, made: u64| { say!("part\t{}\t{done}\t{read}\t{made}", place.display()); !STOP.load(SeqCst) };
    let all = std::cell::RefCell::new((0u64, Vec::new()));
    fotarka::video::ENOUGH.store(970, SeqCst);
    save(place, place, |f| {
        *all.borrow_mut() = archive::join(t, files, f, place, &step)?;
        if PROTECT.load(SeqCst) { repair::protect_file(f).map_err(|e| format!("Can't write {}: {e}", place.display()))?; }
        Ok(())
    }, |tmp| {
        let whole = !PROTECT.load(SeqCst) || fs::File::open(tmp).ok().and_then(|f| repair::examine_file(&f)).is_some_and(|r| r.bad == 0 && r.more == 0);
        Ok(whole && archive::verify(t, tmp, &all.borrow().1, &|_| !STOP.load(SeqCst))?)
    })?;
    let n = fs::metadata(place).map_err(|e| format!("Can't read {}: {e}", place.display()))?.len();
    let total = all.borrow().0;
    Ok((total as usize, n as usize, place.to_path_buf()))
}
/// For the originals of an archive: "same" for those that may go, and "stay" with the reason for the others.
fn covers(t: &Tables, source: &Path, files: &[PathBuf]) -> Result<(usize, usize, PathBuf), String> {
    let step = |done: u64| { say!("part\t{}\t{done}", source.display()); !STOP.load(SeqCst) };
    let mut stay = 0;
    let good = archive::covers(t, source, files, CONVERT.load(SeqCst), &step, &mut |p, why| match why { None => say!("same\t{}", p.display()), Some(w) => { stay += 1; say!("stay\t{}\t{w}", p.display()) } })?;
    if stay > 0 { return Err(format!("{KEEP}{stay} of these files are not in the archive as they are now")) }
    Ok((good as usize, fs::metadata(source).map_or(0, |m| m.len() as usize), source.to_path_buf()))
}
/// The same for files that may be anywhere in the archive.
fn holds(t: &Tables, source: &Path, files: &[PathBuf]) -> Result<(usize, usize, PathBuf), String> {
    let step = |done: u64, of: u64| { say!("part\t{}\t{done}\t{of}", source.display()); !STOP.load(SeqCst) };
    let mut stay = 0;
    let good = archive::holds(t, source, files, &step, &mut |p, why| match why { None => say!("same\t{}", p.display()), Some(w) => { stay += 1; say!("stay\t{}\t{w}", p.display()) } })?;
    if stay > 0 { return Err(format!("{KEEP}{stay} of these files are not in the archive as they are now")) }
    Ok((good as usize, fs::metadata(source).map_or(0, |m| m.len() as usize), source.to_path_buf()))
}

fn contents(t: &Tables, p: &Path) -> Result<(repair::Healed, Vec<archive::Entry>), String> {
    let mut z = repair::Healed::open(p).map_err(|e| format!("Can't read this file: {e}"))?;
    let n = z.size();
    let all = archive::list(t, &mut z, n).or_else(|e| if z.heal() { let n = z.size(); archive::list(t, &mut z, n) } else { Err(e) })?;
    Ok((z, all))
}

/// For the window: reads paths, one per line, and gives the picture of each: its size, a tab, the path, and then the picture. -1: there is none.
/// Several are made at once, so they don't come in order.
fn pictures(t: &Tables, p: &Path) -> Result<(), String> {
    let (z, all) = contents(t, p)?;
    let z = std::sync::Mutex::new(z);
    let known: std::collections::HashMap<String, archive::Entry> = all.into_iter().map(|e| (e.path().display().to_string(), e)).collect();
    std::panic::set_hook(Box::new(|_| {}));
    let output = std::sync::Mutex::new(std::io::stdout());
    let healed = std::sync::Once::new();
    std::thread::scope(|s| for _ in 0..3 {
        s.spawn(|| loop {
            let mut name = String::new();
            if std::io::stdin().read_line(&mut name).unwrap_or(0) == 0 { break }
            let name = name.trim_end_matches(['\n', '\r']).to_string();
            let make = || { let mut z = z.lock().unwrap().again().map_err(|e| e.to_string())?; archive::picture(t, &mut z, known.get(&name).ok_or("It is not in the archive.")?) };
            let mut r = make();
            if r.as_ref().is_err_and(|e| e.contains("damaged")) { healed.call_once(|| { z.lock().unwrap().heal(); }); r = make() }
            let mut o = output.lock().unwrap();
            let done = match &r { Ok(d) => writeln!(o, "{}\t{name}", d.len()).and_then(|_| o.write_all(d)), Err(_) => writeln!(o, "-1\t{name}") }.and_then(|_| o.flush());
            if done.is_err() { break }
        });
    });
    Ok(())
}

fn change_folder(t: &Tables, source: &Path, what: &archive::Change) -> Result<(usize, usize, PathBuf), String> {
    let no = |e: std::io::Error| format!("Can't read this file: {e}");
    let state = || fs::metadata(source).and_then(|m| Ok((m.len(), m.modified()?)));
    let was = state().map_err(no)?;
    if !is_archive(source) { return Err("This is not an archive of a folder.".into()) }
    if let archive::Change::Add { files, .. } = what {
        let me = fs::canonicalize(source).map_err(no)?;
        for f in files.iter() { if me.starts_with(fs::canonicalize(f).map_err(|e| format!("Can't read {}: {e}", f.display()))?) { return Err(format!("{} can't be added: this archive itself is in it.", f.display())) } }
    }
    let step = |done: u64, read: u64, made: u64| { say!("part\t{}\t{done}\t{read}\t{made}", source.display()); !STOP.load(SeqCst) };
    fotarka::video::ENOUGH.store(970, SeqCst);
    let tmp = unfinished(source)?;
    let text = |e: std::io::Error| format!("Can't write {}: {e}", tmp.display());
    let mut f = fs::OpenOptions::new().read(true).write(true).create_new(true).open(&tmp).map_err(text)?;
    let result = (|| {
        let Some((total, all)) = archive::change(t, source, what, &mut f, &tmp, &step)? else { return Err(format!("{EXISTS}Nothing to add: all of it is in the archive already.")) };
        if PROTECT.load(SeqCst) { repair::protect_file(&f).map_err(text)?; }
        f.sync_all().map_err(text)?;
        drop(f);
        let whole = !PROTECT.load(SeqCst) || fs::File::open(&tmp).ok().and_then(|f| repair::examine_file(&f)).is_some_and(|r| r.bad == 0 && r.more == 0);
        if !whole || !archive::verify(t, &tmp, &all, &|_| !STOP.load(SeqCst))? { return Err(format!("Can't write {}: the disk returned different data", tmp.display())) }
        let n = fs::metadata(&tmp).map_err(text)?.len();
        if state().map_err(no)? != was { return Err("This archive was changed by another program meanwhile. Nothing was done.".into()) }
        if STOP.load(SeqCst) { return Err(pool::STOPPED.into()) }
        // From here on it can't be stopped. Whatever happens, the old archive and the new one are both whole.
        let stem = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let aside = (1..).map(|k| source.with_file_name(format!("{stem} (before{}).fka", if k > 1 { format!(" {k}") } else { String::new() }))).find(|p| !p.exists()).unwrap();
        let moved = |a: &Path, b: &Path| { let mut r = Ok(()); for _ in 0..50 { if b.exists() { return Err(format!("{} already exists.", b.display())) } r = fs::rename(a, b); if r.is_ok() { break } std::thread::sleep(std::time::Duration::from_millis(100)) } r.map_err(|e| format!("Can't write {}: {e}. The archive is as it was.", b.display())) };
        moved(source, &aside)?;
        if let Err(e) = moved(&tmp, source) {
            return Err(match moved(&aside, source) { Ok(()) => e, Err(_) => format!("The changed archive could not get its name. Your archive is whole, but is called {} now.", aside.display()) });
        }
        Ok((total as usize, n as usize, aside))
    })();
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result
}

/// And back. The folder gets its name only when everything is in it.
fn unpack_folder(t: &Tables, source: &Path, place: Option<&Path>, only: &[PathBuf]) -> Result<(usize, usize, PathBuf), String> {
    let total = fs::metadata(source).map_err(|e| format!("Can't read this file: {e}"))?.len();
    let size = { let mut b = Vec::new(); let _ = fs::File::open(source).and_then(|f| f.take(400).read_to_end(&mut b)); format::info(&b, total).map_or(1, |i| i.size) };
    let step = |done: u64| { say!("part\t{}\t{}", source.display(), (done as u128 * total as u128 / size.max(1) as u128) as u64); !STOP.load(SeqCst) };
    let told = |d: &archive::Done| if d.healed { say!("healed\t{}", source.display()) };
    let names = |l: &[String]| { let more = l.len().saturating_sub(5); format!("{}{}", l[..l.len() - more].join("; "), if more > 0 { format!("; and {more} more") } else { String::new() }) };
    let Some(place) = place else {
        let d = archive::unpack(t, source, None, only, &step)?;
        told(&d);
        return if d.lost.is_empty() { Ok((total as usize, d.bytes as usize, PathBuf::new())) } else { Err(format!("{} of {} files in this archive are damaged: {}", d.lost.len(), d.lost.len() + d.files, names(&d.lost))) };
    };
    let tmp = unfinished(place)?;
    // Windows and antivirus programs may still look at the new files for a moment.
    let gone = |p: &Path| { for _ in 0..20 { if fs::remove_dir_all(p).is_ok() || !p.exists() { break } std::thread::sleep(std::time::Duration::from_millis(100)) } };
    let moved = |a: &Path, b: &Path| { let mut r = Ok(()); for _ in 0..50 { if b.exists() { return Err(format!("{TAKEN}{} already exists.", b.display())) } r = fs::rename(a, b); if r.is_ok() { break } std::thread::sleep(std::time::Duration::from_millis(100)) } r.map_err(|e| format!("Can't write {}: {e}", b.display())) };
    let d = match archive::unpack(t, source, Some(&tmp), only, &step) { Ok(d) => d, Err(e) => { gone(&tmp); return Err(e) } };
    told(&d);
    if !only.is_empty() {
        // Some files: they are put where they belong, next to what may be there already. Nothing is overwritten.
        let mut all = Vec::new();
        let mut failed = 0;
        collect(&tmp, &tmp, &|_| true, &mut all, &mut failed);
        let mut there = 0;
        for (p, rel) in &all {
            let to = place.join(rel);
            if to.exists() { there += 1; continue }
            fs::create_dir_all(to.parent().unwrap()).map_err(|e| format!("Can't write {}: {e}", to.display()))?;
            moved(p, &to)?;
        }
        gone(&tmp);
        if !d.lost.is_empty() { return Err(format!("Not restored: {}", names(&d.lost))) }
        if there > 0 { return Err(format!("{EXISTS}{there} of {} files exist already in {}.", all.len(), place.display())) }
        return Ok((total as usize, d.bytes as usize, place.to_path_buf()));
    }
    if !d.lost.is_empty() {
        if d.files == 0 { gone(&tmp); return Err(format!("This archive is damaged: {}", names(&d.lost))) }
        let name = (1..).map(|k| { let mut n = place.as_os_str().to_owned(); n.push(if k > 1 { format!(" (incomplete {k})") } else { " (incomplete)".into() }); PathBuf::from(n) }).find(|p| !p.exists()).unwrap();
        moved(&tmp, &name)?;
        return Err(format!("{} of {} files are damaged and could not be restored: {}. All others are in {}", d.lost.len(), d.lost.len() + d.files, names(&d.lost), name.display()));
    }
    if let Err(e) = moved(&tmp, place) { gone(&tmp); return Err(e) }
    Ok((total as usize, d.bytes as usize, place.to_path_buf()))
}

/// The checksum of a file on the disk, whatever its size.
fn checksum(p: &Path) -> std::io::Result<[u8; 32]> {
    let (mut f, mut h, mut part) = (fs::File::open(p)?, Sha256::new(), vec![0u8; 4 << 20]);
    loop {
        match f.read(&mut part)? { 0 => return Ok(h.finish()), n => h.update(&part[..n]) }
    }
}

/// A restored copy that can be used again: the same photo, or our copy that another program has changed since.
fn cached(source: &Path, place: &Path) -> Option<bool> {
    let (z, m) = (fs::metadata(source).ok()?, fs::metadata(place).ok()?);
    let mut start = Vec::new();
    fs::File::open(source).and_then(|f| f.take(400).read_to_end(&mut start)).ok()?;
    let i = format::info(&start, z.len()).ok()?;
    let (a, b) = (z.modified().ok()?, m.modified().ok()?);
    // Restored files get the date of the packed one. Some disks only keep even seconds.
    let apart = a.duration_since(b).unwrap_or_else(|e| e.duration());
    if m.len() == i.size && (apart.as_secs() <= 2 || checksum(place).is_ok_and(|h| h == i.hash)) { return Some(true) }
    Some(b > a && m.len() > 0).filter(|&later| later).map(|_| false)
}

/// A name for a file that is not finished: next to the final one, and never longer than Windows allows.
fn unfinished(target: &Path) -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStrExt;
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let long = |n: &std::ffi::OsStr| n.encode_wide().count();
    let mut name = target.file_name().unwrap_or_default().to_owned();
    if long(&name) > 255 { return Err(format!("This name is too long: with its new ending it would have {} characters, and Windows allows 255.", long(&name))) }
    name.push(format!(".{}.tmp", std::process::id()));
    if long(&name) > 255 { name = format!("fotarka {} {}.tmp", std::process::id(), COUNT.fetch_add(1, SeqCst)).into() }
    Ok(target.with_file_name(name))
}

/// Writes next to the final name first, checks what is on the disk, then renames. Never overwrites.
fn save(source: &Path, target: &Path, write: impl FnOnce(&mut fs::File) -> Result<(), String>, check: impl FnOnce(&Path) -> Result<bool, String>) -> Result<(), String> {
    let text = |e: std::io::Error| format!("Can't write {}: {e}", target.display());
    if target.exists() {
        return Err(format!("{TAKEN}{} already exists.", target.display()));
    }
    let tmp = unfinished(target)?;
    if let Some(d) = target.parent() {
        fs::create_dir_all(d).map_err(text)?;
    }
    let mut f = fs::OpenOptions::new().read(true).write(true).create_new(true).open(&tmp).map_err(text)?;
    let result = (|| {
        write(&mut f)?;
        if let Ok(m) = fs::metadata(source) {
            let mut times = fs::FileTimes::new();
            if let Ok(t) = m.modified() { times = times.set_modified(t) }
            if let Ok(t) = m.created() { times = times.set_created(t) }
            let _ = f.set_times(times);
        }
        f.sync_all().map_err(text)?;
        drop(f);
        if !check(&tmp)? { return Err(format!("Can't write {}: the disk returned different data", target.display())) }
        if fs::hard_link(&tmp, target).is_ok() { return Ok(()) }
        if target.exists() { return Err(format!("{TAKEN}{} already exists.", target.display())) }
        fs::rename(&tmp, target).map_err(text)
    })();
    let _ = fs::remove_file(&tmp);
    result
}

fn save_bytes(source: &Path, target: &Path, data: &[u8]) -> Result<(), String> {
    save(source, target, |f| f.write_all(data).map_err(|e| format!("Can't write {}: {e}", target.display())), |p| Ok(fs::read(p).is_ok_and(|d| d == data)))
}

/// Copies a file that can't be made smaller to the folder for packed files, so that nothing is missing there. What is on
/// the disk is read again and compared. Says if the same file was there already, or None if the original is in that folder itself.
fn copy_over(source: &Path, relative: &Path, folder: &Path) -> Result<Option<(PathBuf, bool)>, String> {
    let to = folder.join(relative);
    let no = |e: std::io::Error| format!("Can't read this file: {e}");
    let me = fs::canonicalize(source).map_err(no)?;
    if fs::canonicalize(folder).is_ok_and(|f| me.starts_with(f)) { return Ok(None) }
    let there = || -> Result<Option<(PathBuf, bool)>, String> {
        let same = fs::metadata(&to).is_ok_and(|m| m.is_file() && fs::metadata(source).is_ok_and(|s| s.len() == m.len())) && checksum(&to).is_ok_and(|a| checksum(source).is_ok_and(|b| a == b));
        if same { Ok(Some((to.clone(), true))) } else { Err(format!("It can't be made smaller, and was not copied: a different file is in the way: {}", to.display())) }
    };
    if to.exists() { return there() }
    let hash = std::cell::Cell::new([0u8; 32]);
    let r = save(source, &to, |f| {
        let (mut from, mut h, mut part) = (fs::File::open(source).map_err(no)?, Sha256::new(), vec![0u8; 4 << 20]);
        loop {
            if pool::stopped() { return Err(pool::STOPPED.into()) }
            let n = from.read(&mut part).map_err(no)?;
            if n == 0 { break }
            h.update(&part[..n]);
            f.write_all(&part[..n]).map_err(|e| format!("Can't write {}: {e}", to.display()))?;
        }
        hash.set(h.finish());
        Ok(())
    }, |tmp| checksum(tmp).map(|h| h == hash.get()).map_err(|e| format!("Can't read {}: {e}", tmp.display())));
    match r { Err(e) if e.starts_with(TAKEN) => there(), r => r.map(|_| Some((to.clone(), false))) }
}

/// A new .fka, with repair data at its end. Returns its size.
fn save_packed(source: &Path, target: &Path, mut z: Vec<u8>) -> Result<usize, String> {
    let mut clock = Instant::now();
    if PROTECT.load(SeqCst) { repair::protect(&mut z); }
    fotarka::gpu::time("repair data", &mut clock);
    let r = save_bytes(source, target, &z).map(|_| z.len());
    fotarka::gpu::time("saved", &mut clock);
    r
}

/// Videos and other files, from disk to disk. The window hears how far it is.
fn pack_blocks(t: &Tables, source: &Path, place: &Path) -> Result<(usize, usize, PathBuf), String> {
    let no = |e: std::io::Error| format!("Can't read this file: {e}");
    let mut from = fs::File::open(source).map_err(no)?;
    let size = from.metadata().map_err(no)?.len();
    // Repair data takes 1.8% more.
    fotarka::video::ENOUGH.store(if PROTECT.load(SeqCst) { 952 } else { 970 }, SeqCst);
    let step = |part: u64, whole: u64| move |done: u64| { let (read, made) = fotarka::pool::made(); say!("part\t{}\t{}\t{read}\t{made}", source.display(), part + done * whole / 100); !STOP.load(SeqCst) };
    fotarka::pool::set_made(0, 0);
    let known = std::cell::Cell::new((0u64, [0u8; 32], [0u8; 32]));
    let inner = std::cell::Cell::new(0u64);
    let proven = std::cell::Cell::new(false);
    save(source, place, |f| {
        let text = |e: std::io::Error| format!("Can't write {}: {e}", place.display());
        let start = format::blocks_header(format::Kind::Blocks, 0, size, &[0; 32]);
        f.write_all(&start).map_err(text)?;
        let mut to = Summed(f, Sha256::new());
        let (h, n, kind, note) = blocks::pack(t, &mut from, size, &mut to, &step(0, 90)).map_err(|e| if e == blocks::NO_GAIN || e.starts_with(blocks::NO_METHOD) { format!("{KEEP}{e}") } else { e })?;
        let total = start.len() as u64 + n;
        known.set((total, h, to.1.finish()));
        proven.set(matches!(kind, format::Kind::Video | format::Kind::Mixed));
        if !gains(total, size) { return Err(format!("{KEEP}{}", blocks::NO_GAIN)) }
        f.seek(SeekFrom::Start(0)).and_then(|_| f.write_all(&format::blocks_header(kind, note, size, &h))).map_err(text)?;
        inner.set(total);
        if PROTECT.load(SeqCst) {
            repair::protect_file(f).map_err(text)?;
            known.set((f.metadata().map_err(text)?.len(), known.get().1, known.get().2));
        }
        Ok(())
    }, |tmp| {
        // Restores everything from the disk, and compares it with the original once more.
        let (total, hash, sum) = known.get();
        let mut z = fs::File::open(tmp).map_err(no)?;
        let mut start = Vec::new();
        Read::by_ref(&mut z).take(400).read_to_end(&mut start).map_err(no)?;
        let i = format::info(&start, total)?;
        z.seek(SeekFrom::Start(i.start as u64)).map_err(no)?;
        if z.metadata().map_err(no)?.len() != total { return Ok(false) }
        if i.repair && !fs::File::open(tmp).ok().and_then(|f| repair::examine_file(&f)).is_some_and(|r| r.bad == 0) { return Ok(false) }
        // The pieces of these were restored and compared one by one already: only the disk can still be wrong.
        if proven.get() { let mut s = Summed(&mut std::io::sink(), Sha256::new()); std::io::copy(&mut z.take(inner.get() - i.start as u64), &mut s).map_err(no)?; return Ok(i.hash == hash && i.size == size && s.1.finish() == sum) }
        Ok(blocks::unpack(t, i.kind, &mut z, size, &mut std::io::sink(), &step(size / 10 * 9, 10))? == i.hash && i.hash == hash)
    })?;
    Ok((size as usize, known.get().0 as usize, place.to_path_buf()))
}

fn unpack_blocks(t: &Tables, source: &Path, z: &mut Healed, i: &format::Info, place: Option<&Path>) -> Result<(usize, usize, PathBuf), String> {
    let no = |e: std::io::Error| format!("Can't read this file: {e}");
    let total = z.size() as usize;
    z.seek(SeekFrom::Start(i.start as u64)).map_err(no)?;
    let step = |done: u64| {
        SHOWN.with_borrow(|s| match s { Some(p) => say!("part\t{}\t{done}", p.display()), None => say!("part\t{}\t{}", source.display(), done * total as u64 / i.size.max(1)) });
        !STOP.load(SeqCst)
    };
    let mut restore = |to: &mut dyn Write| {
        let same = blocks::unpack(t, i.kind, z, i.size, &mut Dyn(to), &step)? == i.hash;
        let end = z.stream_position().map_err(no)?;
        let more = end + if i.repair { repair::extra(end) } else { 0 } != z.size();
        if same && !more { Ok(()) } else { Err("This file is damaged: it can't be restored exactly.".to_string()) }
    };
    match place {
        Some(p) => save(source, p, |f| restore(f), |tmp| Ok(checksum(tmp).is_ok_and(|h| h == i.hash)))?,
        None => restore(&mut std::io::sink())?,
    }
    Ok((total, i.size as usize, place.unwrap_or(Path::new("")).to_path_buf()))
}

/// Passes everything on, and knows its checksum.
struct Summed<'a, W: Write>(&'a mut W, Sha256);
impl<W: Write> Write for Summed<'_, W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { let n = self.0.write(b)?; self.1.update(&b[..n]); Ok(n) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

struct Dyn<'a>(&'a mut dyn Write);
impl Write for Dyn<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.write(b) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}

/// PNG, TIFF and other pictures. What we don't understand is treated like any other file.
fn pack_picture(t: &Tables, source: &Path, place: &Path) -> Result<(usize, usize, PathBuf), String> {
    let data = fs::read(source).map_err(|e| format!("Can't read this file: {e}"))?;
    let size = data.len() as u64;
    // The name may be wrong.
    let jpeg = if data.starts_with(&[0xFF, 0xD8]) { format::pack(t, &data).ok() } else { None };
    let Some(out) = jpeg.or_else(|| format::pack_picture(t, &data)) else { if pool::stopped() { return Err(pool::STOPPED.into()) } notice(source, look::jpeg(&data)); drop(data); return pack_blocks(t, source, place) };
    // Pictures that repeat, or that are mostly something else, may be smaller in another way.
    let out = match blocks::better(t, &data, out.len()) { Some(z) => [format::blocks_header(format::Kind::Mixed, blocks::MIXED_BLOCK, size, &fotarka::sha256::sha256(&data)), z].concat(), None => out };
    if pool::stopped() { return Err(pool::STOPPED.into()) }
    if !gains(out.len() as u64, size) { drop(data); return pack_blocks(t, source, place) }
    let n = save_packed(source, place, out)?;
    Ok((data.len(), n, place.to_path_buf()))
}

/// Does this original look damaged, or is it something else than its name says? `read_all`: also for JPEG, which is read in full.
fn damaged(source: &Path, read_all: bool) -> Option<&'static str> {
    let mut f = fs::File::open(source).ok()?;
    let size = f.metadata().ok()?.len();
    look::other(&mut f, size, is_video(source), HEADLESS.iter().any(|e| has_ext(source, e))).or_else(|| {
        let mut start = Vec::new();
        f.seek(SeekFrom::Start(0)).ok()?;
        (&mut f).take(16).read_to_end(&mut start).ok()?;
        if !start.starts_with(&[0xFF, 0xD8]) { return look::wrong(&start, source.extension()?.to_str()?) }
        if !read_all || size > 1 << 30 { return None }
        look::jpeg(&fs::read(source).ok()?)
    })
}

/// The original looks damaged. It is packed all the same, but this is said.
fn notice(source: &Path, what: Option<&str>) { if let Some(w) = what { say!("look\t{}\t{w}", source.display()) } }

fn jpeg_name(p: &Path) -> bool { JPEGS.iter().any(|e| has_ext(p, e)) }

/// Damage in a file with repair data: is there any, and can it be put right?
fn damage(source: &Path) -> Result<bool, String> {
    let r = fs::File::open(source).ok().and_then(|f| repair::examine_file(&f)).ok_or("This file is damaged, and so is its repair data.")?;
    if r.bad == 0 { return Ok(true) }
    if r.lost > 0 { return Err(format!("This file is damaged in {} of {} places. That is too much for its repair data.", r.bad, r.blocks)) }
    if r.more > 0 && r.bad == 1 { return Err(format!("{MEND}{} bytes that don't belong to it are behind the end of this file. Repairing moves them to a file of their own.", r.more)) }
    Err(format!("{MEND}Damaged in {} of {} places, but it can be repaired completely.", r.bad, r.blocks))
}

/// Is this .fka marked as one with repair data? None if its beginning can't be read as a .fka.
fn marked(source: &Path) -> Option<bool> {
    let mut start = Vec::new();
    let f = fs::File::open(source).ok()?;
    let n = f.metadata().ok()?.len();
    f.take(400).read_to_end(&mut start).ok()?;
    format::info(&start, n).ok().map(|i| i.repair)
}

/// Writes the right bytes over the damaged ones, and proves that the file is good again.
fn repair_one(t: &Tables, source: &Path) -> Result<(usize, usize, PathBuf), String> {
    let no = |e: std::io::Error| format!("Can't repair this file: {e}");
    let size = fs::metadata(source).map_err(no)?.len() as usize;
    if marked(source) == Some(false) {
        return match one(t, "check", source, source, None) { Ok(_) => Err(format!("{EXISTS}not damaged")), Err(e) => Err(format!("{e} It has no repair data.")) };
    }
    let r = fs::File::open(source).ok().and_then(|f| repair::examine_file(&f)).ok_or("This file is damaged, and it has no repair data that can be used.")?;
    if r.bad == 0 { return Err(format!("{EXISTS}not damaged")) }
    if r.lost > 0 { return damage(source).map(|_| (0, 0, PathBuf::new())) }
    // Whatever is behind the end may be of use to somebody: it is never thrown away.
    if r.more > 0 {
        let place = (1..).map(|k| { let mut n = source.as_os_str().to_owned(); n.push(if k > 1 { format!(".rest {k}") } else { ".rest".into() }); PathBuf::from(n) }).find(|p| !p.exists()).unwrap();
        let mut from = fs::File::open(source).map_err(no)?;
        from.seek(SeekFrom::Start(r.total)).map_err(no)?;
        let mut sum = [0; 32];
        save(source, &place, |f| { let mut to = Summed(f, Sha256::new()); let n = std::io::copy(&mut from.take(r.more), &mut to).map_err(no)?; sum = to.1.finish(); if n == r.more { Ok(()) } else { Err("Can't repair this file: its end can't be read.".into()) } }, |_| Ok(true))?;
        if !checksum(&place).is_ok_and(|h| h == sum) { let _ = fs::remove_file(&place); return Err("Can't repair this file: the disk returned different data.".into()) }
        say!("look\t{}\t{} bytes that were behind its end are now in {}", source.display(), r.more, place.display());
    }
    let m = fs::metadata(source).map_err(no)?;
    let (locked, date) = (m.permissions(), m.modified());
    let open = |on: bool| if locked.readonly() { let mut p = locked.clone(); #[allow(clippy::permissions_set_readonly_false)] p.set_readonly(!on); let _ = fs::set_permissions(source, p); };
    open(true);
    let done = (|| {
        let f = fs::OpenOptions::new().read(true).write(true).open(source).map_err(no)?;
        repair::apply(&f, &r).map_err(no)?;
        if let Ok(d) = date { let _ = f.set_modified(d); }
        Ok::<_, String>(())
    })();
    open(false);
    done?;
    damage(source)?;
    one(t, "check", source, source, None)?;
    Ok((size, r.bad as usize, source.into()))
}

/// Adds repair data to a file that has none. It is written next to the old one first, and only a perfect file gets it.
fn protect_one(t: &Tables, source: &Path) -> Result<(usize, usize, PathBuf), String> {
    let no = |e: std::io::Error| format!("Can't add repair data: {e}");
    if marked(source) == Some(true) { return Err(format!("{EXISTS}has repair data already")) }
    one(t, "check", source, source, None)?;
    let m = fs::metadata(source).map_err(no)?;
    let tmp = unfinished(source)?;
    let done = (|| {
        let mut to = fs::OpenOptions::new().read(true).write(true).create_new(true).open(&tmp).map_err(no)?;
        std::io::copy(&mut fs::File::open(source).map_err(no)?, &mut to).map_err(no)?;
        if !repair::protect_file(&to).map_err(no)? { return Err(format!("{KEEP}made by a very old version: restore and pack it again for repair data")) }
        let mut times = fs::FileTimes::new();
        if let Ok(d) = m.modified() { times = times.set_modified(d) }
        if let Ok(d) = m.created() { times = times.set_created(d) }
        let _ = to.set_times(times);
        to.sync_all().map_err(no)?;
        drop(to);
        damage(&tmp)?;
        one(t, "check", &tmp, &tmp, None)?;
        let n = fs::metadata(&tmp).map_err(no)?.len() as usize;
        fs::rename(&tmp, source).map_err(no)?;
        Ok((m.len() as usize, n, source.into()))
    })();
    if done.is_err() { let _ = fs::remove_file(&tmp); }
    done
}

/// Deletes a restored copy that another program doesn't need any more: only if it is exact, and can be restored again.
fn uncache_one(t: &Tables, copy: &Path, packed: &Path) -> Result<(usize, usize, PathBuf), String> {
    let no = |e: std::io::Error| format!("Can't delete this copy: {e}");
    if !finished(t, "unpack", packed, copy)? { return Err(format!("{KEEP}changed since it was restored, or another file")) }
    one(t, "check", packed, packed, None).map_err(|e| format!("Not deleted, because the packed file has a problem: {}", e.trim_start_matches(MEND)))?;
    let m = fs::metadata(copy).map_err(no)?;
    #[allow(clippy::permissions_set_readonly_false)]
    if m.permissions().readonly() { let mut p = m.permissions(); p.set_readonly(false); let _ = fs::set_permissions(copy, p); }
    fs::remove_file(copy).map_err(no)?;
    if let Some(d) = copy.parent() { if d.file_name().is_some_and(|n| settings::is_cache(n)) { let _ = fs::remove_dir(d); } } // only when it is empty
    Ok((m.len() as usize, 0, copy.into()))
}

/// Packs a few files of every kind in a temporary folder, to see how much smaller they get, and how fast.
fn estimate(t: &Tables, list: &[(PathBuf, PathBuf)]) {
    let mut groups: std::collections::BTreeMap<(String, String), Vec<(u64, &Path)>> = Default::default();
    for (p, _) in list {
        if packed_name(p).exists() { continue } // done already
        let kind = p.extension().map_or(String::new(), |e| e.to_string_lossy().to_uppercase());
        groups.entry((kind, camera_of(p))).or_default().push((fs::metadata(p).map_or(0, |m| m.len()), p));
    }
    let folder = std::env::temp_dir().join(format!("fotarka_estimate_{}", std::process::id()));
    say!("start\t{}", groups.len());
    for ((kind, camera), mut files) in groups {
        files.sort();
        let all: u64 = files.iter().map(|f| f.0).sum();
        // From the middle of every third, by size. Large videos take too long: a small one stands for them.
        let picks: Vec<_> = if is_video(files[0].1) { files.first().filter(|f| f.0 < 400 << 20).into_iter().collect() } else if files.len() < 3 { files.iter().collect() } else { [1, 3, 5].iter().map(|k| &files[files.len() * k / 6]).collect() };
        let began = Instant::now();
        let (mut a, mut b) = (0, 0);
        for (n, p) in picks {
            if STOP.load(SeqCst) { break }
            let name = PathBuf::from(p.file_name().unwrap_or_default());
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| one(t, "pack", p, &name, Some(&folder))));
            match r { Ok(Ok((_, z, place))) => { a += n; b += z as u64; let _ = fs::remove_file(place); } Ok(Err(e)) if e.starts_with(KEEP) => { a += n; b += n } _ => {} }
        }
        say!("guess\t{kind}\t{camera}\t{}\t{all}\t{a}\t{b}\t{:.2}", files.len(), began.elapsed().as_secs_f32());
    }
    let _ = fs::remove_dir(&folder);
}

/// Network drives and memory cards have none: Windows would delete for good.
fn has_bin(p: &Path) -> bool {
    #[link(name = "kernel32")]
    extern "system" { fn GetDriveTypeW(root: *const u16) -> u32; }
    let full = std::path::absolute(p).unwrap_or_else(|_| p.into());
    let Some(std::path::Component::Prefix(d)) = full.components().next() else { return false };
    let root: Vec<u16> = format!("{}\\\0", d.as_os_str().to_string_lossy()).encode_utf16().collect();
    matches!(d.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)) && unsafe { GetDriveTypeW(root.as_ptr()) } == 3
}

fn camera_of(p: &Path) -> String {
    let mut b = Vec::new();
    if is_video(p) || fs::File::open(p).and_then(|f| f.take(64 << 10).read_to_end(&mut b)).is_err() { return String::new() }
    camera::name(&b)
}

/// Is there anything of this path? A drive or server that isn't connected has nothing at all.
fn reachable(folder: &Path) -> bool {
    std::path::absolute(folder).is_ok_and(|f| f.ancestors().any(|p| p.exists()))
}

/// Did the graphics card pack this file?
fn by_card(p: &Path) -> bool {
    let mut start = Vec::new();
    let Ok(f) = fs::File::open(p) else { return false };
    let size = f.metadata().map_or(0, |m| m.len());
    f.take(4096).read_to_end(&mut start).is_ok() && format::info(&start, size).is_ok_and(|i| i.kind == format::Kind::Waves)
}

fn one(t: &Tables, mode: &str, source: &Path, relative: &Path, folder: Option<&Path>) -> Result<(usize, usize, PathBuf), String> {
    watch::set_name(&source.to_string_lossy());
    let target = |name: &Path| match folder {
        Some(f) => f.join(name),
        None => source.with_file_name(name.file_name().unwrap_or_default()),
    };
    match mode {
        "repair" => return repair_one(t, source),
        "protect" => return protect_one(t, source),
        "uncache" => return uncache_one(t, source, relative),
        _ => {}
    }
    let place = match mode {
        "archive" => {
            let mut n = target(relative).into_os_string();
            n.push(".fka");
            n.into()
        }
        "pack" | "compare" => packed_name(&target(relative)),
        "unpack" => {
            if !is_packed(relative) { return Err("This is not a .fka or .arwz file.".into()) }
            target(&relative.with_extension(""))
        }
        "cache" => settings::cache_place(source, folder.unwrap_or(Path::new("beside"))),
        _ => PathBuf::new(),
    };
    // Said before the work instead of after it: a large file takes minutes.
    if matches!(mode, "pack" | "archive" | "unpack") && folder.is_some_and(|f| !reachable(f)) {
        return Err(format!("Can't write {}: this drive or server can't be reached. Is it connected?", place.display()));
    }
    if mode == "compare" {
        if BIN.load(SeqCst) && !has_bin(source) { return Err(format!("{KEEP}this drive has no Recycle Bin")) }
        if BIN.load(SeqCst) && !place.is_file() { return Err(format!("{KEEP}not packed yet")) }
        if !place.is_file() { return Err(format!("Not packed yet: there is no {}", place.display())) }
        if !finished(t, mode, source, &place)? { return Err(format!("This is not what is in {}", place.display())) }
        let n = |p: &Path| fs::metadata(p).map_or(0, |m| m.len() as usize);
        // Version 1.0.0 made some small files larger. Nothing is won when such an original goes.
        if BIN.load(SeqCst) && n(&place) >= n(source) { return Err(format!("{KEEP}its packed file is not smaller")) }
        // Restores everything from the disk. What comes out has the checksum that was just compared with the original.
        SHOWN.set(Some(source.into()));
        let r = one(t, "check", &place, &place, None);
        SHOWN.set(None);
        r.map_err(|e| if e == pool::STOPPED { e } else { format!("The packed file has a problem: {}", e.trim_start_matches(MEND)) })?;
        // The last moment to fetch a good copy from the camera card.
        notice(source, damaged(source, true));
        return Ok((n(source), n(&place), place));
    }
    let some = mode == "unpack" && ONLY.with_borrow(|o| !o.is_empty());
    if mode != "check" && mode != "cache" && !some && place.exists() {
        let done = finished(t, mode, source, &place)?;
        return Err(if done { format!("{EXISTS}{} already exists.", place.display()) } else { format!("A different or damaged file is in the way: {}", place.display()) });
    }
    if mode == "cache" {
        if !is_packed(source) { return Err("This is not a .fka or .arwz file.".into()) }
        // The original may still be there. Then nothing has to be restored.
        for (p, changed) in [(source.with_extension(""), false), (place.clone(), true)] {
            if cached(source, &p).is_some_and(|same| same || changed) { return Err(format!("{EXISTS}{}", p.display())) }
        }
        if place.exists() { return Err(format!("Another file with this name is in the way: {}", place.display())) }
    }
    if mode == "archive" { return pack_folder(t, source, &place) }
    let size = fs::metadata(source).map_err(|e| format!("Can't read this file: {e}"))?.len();
    let jpeg = jpeg_name(source);
    if mode == "pack" {
        if size == 0 { notice(source, Some("it is empty (0 bytes)")); return Err(format!("{KEEP}empty file")) }
        notice(source, damaged(source, false));
        if size > 1 << 30 || is_video(source) { return pack_blocks(t, source, &place) }
        if !(jpeg || is_raw(source)) { return pack_picture(t, source, &place) }
    } else {
        let no = |e: std::io::Error| format!("Can't read this file: {e}");
        let begin = |z: &mut Healed| { let mut b = Vec::new(); z.seek(SeekFrom::Start(0)).and_then(|_| z.take(400).read_to_end(&mut b)).map_err(no)?; format::info(&b, z.size()) };
        let mut z = Healed::open(source).map_err(no)?;
        let mut healed = false;
        let i = match begin(&mut z) { Err(e) => { healed = z.heal(); if healed { begin(&mut z)? } else { return Err(e) } } i => i? };
        if mode == "check" {
            if healed { damage(source)?; }
            if i.repair && QUICK.load(SeqCst) { return damage(source).map(|_| (size as usize, i.size as usize, place)) }
        }
        if i.kind == format::Kind::Archive {
            if mode == "cache" { return Err("This is an archive of a whole folder. Restore it to use what is in it.".into()) }
            let r = unpack_folder(t, source, (mode != "check").then_some(&*place), &ONLY.with_borrow(|o| o.clone()));
            if mode == "check" && i.repair && !pool::stopped() { damage(source)?; }
            return r;
        }
        if some { return Err("This is not an archive of a folder.".into()) }
        if i.kind.large() {
            let to = (mode != "check").then_some(&*place);
            let mut r = unpack_blocks(t, source, &mut z, &i, to);
            if r.is_err() && i.repair && !healed && !pool::stopped() {
                if mode == "check" { damage(source)?; }
                healed = z.heal();
                if healed { r = unpack_blocks(t, source, &mut z, &i, to) }
            }
            if r.is_ok() && mode == "check" && i.repair { damage(source)?; }
            if r.is_ok() && healed { say!("healed\t{}", source.display()) }
            return r;
        }
    }
    let read = fs::read(source).map_err(|e| format!("Can't read this file: {e}"));
    let data = if mode == "pack" { read? } else {
        // Damage is put right in memory. The file itself is only changed by "repair".
        let good = |z: &Vec<u8>| repair::examine(z.len() as u64, &mut |at, b| { z.get(at as usize..at as usize + b.len()).map(|d| b.copy_from_slice(d)).is_some() }).is_none_or(|r| r.bad == 0);
        match read {
            Ok(z) if good(&z) => z,
            r => {
                if mode == "check" { damage(source)?; }
                let whole = r.as_ref().err().cloned();
                match repair::healed(source, r.as_ref().ok().cloned()) { Some(z) => { say!("healed\t{}", source.display()); z } None => match whole { Some(e) => return Err(e), None => r? } }
            }
        }
    };
    if mode == "pack" && jpeg {
        // Rare kinds of JPEG are treated like any other file.
        let Ok(out) = format::pack(t, &data) else { notice(source, look::jpeg(&data)); drop(data); return pack_blocks(t, source, &place) };
        if !gains(out.len() as u64, size) { return Err(format!("{KEEP}{}", blocks::NO_GAIN)) }
        let n = save_packed(source, &place, out)?;
        return Ok((data.len(), n, place));
    }
    // Camera photos with pixels that we can't predict are treated like any other file too.
    if mode == "pack" && !format::is_known(&data) { drop(data); return pack_picture(t, source, &place) }
    // One camera photo at a time is recorded, and only when the last recording was taken.
    let raw = mode == "pack" || format::info(&data, size).is_ok_and(|i| !matches!(i.kind, format::Kind::Jpeg | format::Kind::Finest | format::Kind::Picture | format::Kind::Fresh));
    let claim = if raw { watch::claim() } else { None };
    let mut seen = Vec::new();
    let waves = mode != "pack" && format::info(&data, size).is_ok_and(|i| i.kind == format::Kind::Waves);
    let card = waves || mode == "pack" && fotarka::gpu::USE.load(SeqCst);
    let record = (claim.is_some() && !card).then_some(&mut seen);
    let out = if mode == "pack" { format::pack_with(t, &data, record) } else { format::unpack_with(t, &data, record) };
    // The method for graphics cards has nothing to show. The recording is made with the other one then.
    if let (true, true, Ok(out)) = (card, claim.is_some(), &out) { let _ = format::pack_with(t, if waves { out } else { &data }, Some(&mut seen)); }
    if let Some(c) = claim { if out.is_ok() && !seen.is_empty() { c.save(&seen) } }
    // Photos that are mostly something else than pixels: the slightly smaller files of the processor's method may be just small enough.
    let slow = card && mode == "pack" && out.as_ref().is_ok_and(|o| !gains(o.len() as u64, size)) && !pool::stopped();
    let out = if slow { format::pack_with(t, &data, Some(&mut Vec::new())) } else { out };
    let out = match out {
        Err(_) if mode == "pack" && format::find(&data).is_err() => { drop(data); return pack_blocks(t, source, &place) }
        o => o?,
    };
    if mode == "pack" && !gains(out.len() as u64, size) { return Err(format!("{KEEP}{}", blocks::NO_GAIN)) }
    if mode == "pack" {
        let n = save_packed(source, &place, out)?;
        return Ok((data.len(), n, place));
    }
    if mode != "check" {
        save_bytes(source, &place, &out)?;
    }
    Ok((data.len(), out.len(), place))
}

/// Below normal: the computer stays quick for everything else.
fn low_priority() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetPriorityClass(process: isize, class: u32) -> i32;
    }
    unsafe { SetPriorityClass(GetCurrentProcess(), 0x4000) };
}

/// Works on a file only for the window: nothing is saved but the recording.
fn watch_one(t: &Tables, source: &Path, to: &Path) -> Result<(), String> {
    let no = |e: std::io::Error| format!("Can't read this file: {e}");
    let size = fs::metadata(source).map_err(no)?.len();
    let mut start = Vec::new();
    fs::File::open(source).and_then(|f| f.take(400).read_to_end(&mut start)).map_err(no)?;
    watch::set_name(&source.to_string_lossy());
    let packed = is_packed(source);
    let kind = if packed { Some(format::info(&start, size)?) } else { None };
    let _ = fs::remove_file(to);
    if let Some(i) = kind.as_ref().filter(|i| i.kind.large()) {
        watch::aim(Some(to.into()), true);
        let mut z = fs::File::open(source).map_err(no)?;
        z.seek(SeekFrom::Start(i.start as u64)).map_err(no)?;
        return blocks::unpack(t, i.kind, &mut z, i.size, &mut std::io::sink(), &|_| true).map(|_| ());
    }
    if !packed && (is_video(source) || size > 1 << 30) {
        watch::aim(Some(to.into()), true);
        let mut f = fs::File::open(source).map_err(no)?;
        return if fotarka::video::index(&mut f, size).is_some_and(|i| i.method().is_some()) { blocks::pack(t, &mut f, size, &mut std::io::sink(), &|_| true).map(|_| ()) } else { Ok(()) };
    }
    let d = fs::read(source).map_err(no)?;
    let raw = kind.map_or(!d.starts_with(&[0xFF, 0xD8]) && format::is_known(&d), |i| !matches!(i.kind, format::Kind::Jpeg | format::Kind::Finest | format::Kind::Picture | format::Kind::Fresh));
    if raw {
        let mut seen = Vec::new();
        let waves = packed && format::info(&start, size)?.kind == format::Kind::Waves;
        let d = if waves { format::unpack(t, &d)? } else { d }; // (shown with the method that is not for graphics cards)
        let _ = if packed && !waves { format::unpack_with(t, &d, Some(&mut seen))? } else { format::pack_with(t, &d, Some(&mut seen))? };
        watch::aim(Some(to.into()), true);
        if let (false, Some(c)) = (seen.is_empty(), watch::claim()) { c.save(&seen) }
        return Ok(());
    }
    watch::aim(Some(to.into()), true);
    if packed { format::unpack(t, &d).map(|_| ()) } else if d.starts_with(&[0xFF, 0xD8]) { format::pack(t, &d).map(|_| ()) } else { format::pack_picture(t, &d); Ok(()) }
}

#[global_allocator]
static MEMORY: reuse::Reuse = reuse::Reuse::new();

/// Can this be a video of which the graphics card does several parts at once?
fn has_groups(p: &Path) -> bool { p.extension().is_some_and(|e| ["r3d", "mov", "mxf"].iter().any(|n| e.eq_ignore_ascii_case(n))) && fs::metadata(p).is_ok_and(|m| m.len() > 100 << 20) }

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mode = args.first().and_then(|a| a.to_str()).unwrap_or("").to_string();
    let t = Tables::new();
    if std::env::var_os("FOTARKA_USE_GPU").is_some_and(|v| v == "1") { fotarka::gpu::USE.store(true, SeqCst) } // from the window
    if mode == "preview" && args.len() == 3 {
        let r = fs::read(&args[1]).map_err(|e| e.to_string()).and_then(|d| format::preview(&t, &d, d.len() as u64))
            .and_then(|j| fs::write(&args[2], j).map_err(|e| e.to_string()));
        if let Err(e) = r { eprintln!("{e}"); std::process::exit(1) }
        return;
    }
    if mode == "watch" && args.len() >= 3 {
        pool::set_limit(args.get(3).and_then(|v| v.to_str()).and_then(|v| v.parse().ok()).unwrap_or(0));
        // Ends the program as soon as there is a recording.
        let r = watch_one(&t, Path::new(&args[1]), Path::new(&args[2]));
        eprintln!("{}", r.err().unwrap_or_else(|| "There is no prediction view for this file: it is packed with a general method that doesn't know its pixels.".into()));
        std::process::exit(1);
    }
    if mode == "list" && args.len() == 2 {
        // What is in an archive: folder or file, its size, what it takes, and its path.
        let p = Path::new(&args[1]);
        match contents(&t, p) {
            Ok((_, all)) => for e in &all { say!("{}\t{}\t{}\t{}", if e.is_folder() { "folder" } else { "file" }, e.size, e.len, e.path().display()) },
            Err(e) => { eprintln!("{e}"); std::process::exit(1) }
        }
        return;
    }
    if mode == "index" && args.len() == 2 {
        // For the window. As list, with the date (seconds since 1970) and the checksum of the original before the path.
        match contents(&t, Path::new(&args[1])) {
            Ok((_, all)) => for e in &all {
                let hash: String = e.hash.iter().map(|b| format!("{b:02x}")).collect();
                say!("{}\t{}\t{}\t{}\t{hash}\t{}", if e.is_folder() { "folder" } else { "file" }, e.size, e.len, (e.modified / 10_000_000) as i64 - 11_644_473_600, e.path().display())
            },
            Err(e) => { eprintln!("{e}"); std::process::exit(1) }
        }
        return;
    }
    if mode == "card" && args.len() == 1 {
        // The graphics cards that --gpu would use.
        let all = fotarka::gpu::names();
        for n in &all { say!("{n}") }
        std::process::exit(all.is_empty() as i32);
    }
    if mode == "cards" && args.len() == 1 {
        // For the window: every graphics card that can be chosen.
        let all = fotarka::gpu::every();
        for (n, part) in &all { say!("{n}\t{}", if *part { "part of the processor" } else { "" }) }
        std::process::exit(all.is_empty() as i32);
    }
    if mode == "pictures" && args.len() == 2 {
        low_priority();
        pool::set_limit((pool::processors() / 2).max(1));
        if let Err(e) = pictures(&t, Path::new(&args[1])) { eprintln!("{e}"); std::process::exit(1) }
        return;
    }
    if !["same", "join", "add", "remove", "archive", "pack", "unpack", "check", "cache", "repair", "protect", "compare", "estimate", "uncache", "camera"].contains(&mode.as_str()) || args.len() < 2 {
        say!("{HELP}");
        std::process::exit(if mode.is_empty() || mode == "--help" { 0 } else { 2 });
    }
    // The window reads tab-separated lines and closes our input to stop after the current photos.
    // It may also send "threads N", "watch FILE" or "watch off" at any time.
    let (mut folder, mut lines, mut list, mut failed) = (None, false, Vec::new(), 0);
    let mut skip = ["cache", "repair", "protect"].contains(&mode.as_str());
    if mode == "cache" { folder = Some(Settings::load().cache) }
    let mut types: Option<Vec<String>> = None;
    pool::set_limit(0);
    let mut i = 1;
    let mut only = Vec::new();
    let (mut into, mut files, mut replace, mut anywhere) = (PathBuf::new(), Vec::new(), None, false);
    while i < args.len() {
        if args[i] == if mode == "cache" { "--cache" } else { "-o" } && i + 1 < args.len() {
            folder = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        } else if args[i] == "--threads" && i + 1 < args.len() {
            pool::set_limit(args[i + 1].to_str().and_then(|v| v.parse().ok()).unwrap_or(0));
            i += 1;
        } else if args[i] == "--types" && i + 1 < args.len() {
            types = Some(args[i + 1].to_string_lossy().split(',').map(|t| t.trim().trim_start_matches('.').to_string()).collect());
            i += 1;
        } else if args[i] == "--only" && i + 1 < args.len() {
            only.push(PathBuf::from(args[i + 1].to_string_lossy().replace('/', "\\").trim_matches('\\')));
            i += 1;
        } else if args[i] == "--only-list" && i + 1 < args.len() {
            match fs::read_to_string(&args[i + 1]) { Ok(text) => only.extend(text.lines().filter(|l| !l.is_empty()).map(PathBuf::from)), Err(e) => { eprintln!("Can't read the list: {e}"); std::process::exit(2) } }
            i += 1;
        } else if args[i] == "--into" && i + 1 < args.len() {
            into = PathBuf::from(args[i + 1].to_string_lossy().replace('/', "\\").trim_matches('\\'));
            i += 1;
        } else if args[i] == "--replace" || args[i] == "--leave" {
            replace = Some(args[i] == "--replace");
        } else if args[i] == "--files" && i + 1 < args.len() {
            match fs::read_to_string(&args[i + 1]) { Ok(text) => files.extend(text.lines().filter(|l| !l.is_empty()).map(PathBuf::from)), Err(e) => { eprintln!("Can't read the list: {e}"); std::process::exit(2) } }
            i += 1;
        } else if args[i] == "--no-repair" {
            PROTECT.store(false, SeqCst);
        } else if args[i] == "--smallest" {
            fotarka::video::SMALLEST.store(true, SeqCst);
        } else if args[i] == "--fast-video" {
            fotarka::video::FAST.store(true, SeqCst);
        } else if args[i] == "--smallest-jpeg" {
            fotarka::jpeg::SMALLEST.store(true, SeqCst);
        } else if args[i] == "--gpu" {
            fotarka::gpu::USE.store(true, SeqCst);
        } else if args[i] == "--card" && i + 1 < args.len() {
            fotarka::gpu::USE.store(true, SeqCst);
            fotarka::gpu::WANTED.lock().unwrap().push(args[i + 1].to_string_lossy().into_owned());
            i += 1;
        } else if args[i] == "--copy" {
            COPY.store(true, SeqCst);
        } else if args[i] == "--anywhere" {
            anywhere = true;
        } else if args[i] == "--convert" {
            CONVERT.store(true, SeqCst);
        } else if args[i] == "--bin" {
            BIN.store(true, SeqCst);
        } else if args[i] == "--quick" {
            QUICK.store(true, SeqCst);
        } else if args[i] == "--skip" {
            skip = true;
        } else if args[i] == "--low" {
            low_priority();
        } else if args[i] == "--lines" {
            lines = true;
        } else if args[i] == "--list" && i + 1 < args.len() {
            // One file per line: its path, a tab, and its path inside the output folder.
            match fs::read_to_string(&args[i + 1]) {
                Ok(text) => list.extend(text.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.into(), b.into()))),
                Err(e) => { eprintln!("Can't read the list: {e}"); std::process::exit(2) }
            }
            i += 1;
        } else {
            let p = std::path::absolute(&args[i]).unwrap_or_else(|_| PathBuf::from(&args[i]));
            // The folder that was given keeps its own name in the output.
            let base = p.parent().unwrap_or(&p).to_path_buf();
            if ["same", "join", "add", "remove"].contains(&mode.as_str()) {
                if list.is_empty() { list.push((p.clone(), PathBuf::from(p.file_name().unwrap_or_default()))) } else if mode != "remove" { files.push(p) } else { only.push(PathBuf::from(args[i].to_string_lossy().replace('/', "\\").trim_matches('\\'))) }
                i += 1;
                continue;
            }
            if mode == "archive" {
                if p.is_dir() && p.file_name().is_some() { list.push((p.clone(), p.file_name().unwrap().into())) } else { say!("fail\t{}\tThis is not a folder.", p.display()); failed += 1 }
                i += 1;
                continue;
            }
            let take = |p: &Path| match &types {
                _ if !["pack", "compare", "estimate"].contains(&mode.as_str()) => is_packed(p),
                Some(t) => t.iter().any(|t| has_ext(p, t)),
                None => (is_raw(p) || is_picture(p) || is_video(p)) && !is_text(p),
            };
            collect(&p, &base, &take, &mut list, &mut failed);
        }
        i += 1;
    }
    let mut seen = std::collections::HashSet::new();
    list.retain(|i| seen.insert(i.clone())); // given twice
    if ["same", "join", "add", "remove"].contains(&mode.as_str()) {
        if list.len() != 1 || if mode != "remove" { files.is_empty() } else { only.is_empty() } { eprintln!("Give one archive, and what to {mode}."); std::process::exit(2) }
        // The same folder twice, or once more with a \ at its end.
        for f in &mut files { *f = f.components().collect() }
        let mut seen = std::collections::HashSet::new();
        files.retain(|f| seen.insert(f.to_string_lossy().to_lowercase()));
    }
    if list.is_empty() && failed == 0 { eprintln!("Nothing to do: there are no {} here.", if ["pack", "compare", "estimate"].contains(&mode.as_str()) { "photos or videos" } else if mode == "archive" { "folders" } else { ".fka files" }) }
    if lines {
        std::thread::spawn(|| {
            for l in std::io::stdin().lines().map_while(Result::ok) {
                if let Some(n) = l.strip_prefix("threads ").and_then(|n| n.trim().parse().ok()) { pool::set_limit(n) }
                if l == "pause" || l == "resume" { pool::pause(l == "pause") }
                if let Some(p) = l.strip_prefix("watch ") {
                    watch::aim((p != "off").then(|| PathBuf::from(p)), false);
                }
            }
            STOP.store(true, SeqCst);
            pool::pause(false);
        });
    }
    std::panic::set_hook(Box::new(|_| {}));
    if mode == "estimate" { return estimate(&t, &list) }
    if mode == "camera" { // for the window: which camera made these photos?
        for (p, _) in &list { if !STOP.load(SeqCst) { say!("camera\t{}\t{}", p.display(), camera_of(p)) } }
        return;
    }
    // Every ARW photo gives 16 threads work, and small photos less. There is always more waiting than there are threads,
    // to fill the gaps while others are read, written or finished.
    let card = fotarka::gpu::USE.load(SeqCst);
    let weight = |p: &Path| {
        let size = fs::metadata(p).map_or(0, |m| m.len());
        if ["same", "join", "add", "remove", "archive"].contains(&mode.as_str()) { return 1000 }
        if card && is_raw(p) { return (size >> 23).clamp(4, 16) as usize } // the card needs many photos at once
        if is_raw(p) || (mode != "pack" && size > 8 << 20) { 16 } else if !jpeg_name(p) { size.div_ceil(blocks::BLOCK as u64).clamp(4, 1000) as usize } else { (size as usize / 600_000).clamp(1, 16) }
    };
    // With a graphics card there is more waiting. A photo of 100 MP (16) needs about 1 GB then: at most half of what is free is used.
    let most = if card || fotarka::video::FAST.load(SeqCst) { (blocks::free() >> 27) as usize } else { usize::MAX };
    let room = |threads: usize| if threads < 3 { 1 } else { (threads + if card { 64 } else { 32 }).min(most) };
    let busy = std::sync::Mutex::new(0usize);
    let workers = (pool::processors() + 2).min(64).min(list.len().max(1));
    let (next, bad, sum_in, sum_out) = (AtomicUsize::new(0), AtomicUsize::new(failed), AtomicUsize::new(0), AtomicUsize::new(0));
    let start = Instant::now();
    let warm = if list.is_empty() { None } else { fotarka::gpu::warm(if card && list.iter().any(|p| has_groups(&p.0)) { 3 } else { list.len() }) };
    say!("start\t{}", list.len());
    std::thread::scope(|s| {
        for _ in 0..workers {
            let (t, mode, list, folder, room, weight, busy, only) = (&t, &mode, &list, &folder, &room, &weight, &busy, &only);
            let (next, bad, sum_in, sum_out) = (&next, &bad, &sum_in, &sum_out);
            let (files, into, replace) = (&files, &into, &replace);
            s.spawn(move || { ONLY.set(only.clone()); while !STOP.load(SeqCst) {
                if pool::paused() { std::thread::sleep(std::time::Duration::from_millis(50)); continue }
                let (item, load) = {
                    let mut b = busy.lock().unwrap();
                    let Some(item) = list.get(next.load(SeqCst)) else { break };
                    let load = weight(&item.0);
                    if *b > 0 && *b + load > room(pool::limit()) {
                        drop(b);
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    next.fetch_add(1, SeqCst);
                    *b += load;
                    (item, load)
                };
                let (p, rel) = item;
                let began = Instant::now();
                say!("begin\t{}", p.display());
                let work = || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode.as_str() {
                    "add" => change_folder(t, p, &archive::Change::Add { files, into, replace: *replace, convert: CONVERT.load(SeqCst) }),
                    "same" if anywhere => holds(t, p, files),
                    "same" => covers(t, p, files),
                    "join" => join_files(t, p, files),
                    "remove" => change_folder(t, p, &archive::Change::Remove(only)),
                    _ => match (one(t, mode, p, rel, folder.as_deref()), folder) {
                        (Err(e), Some(f)) if mode == "pack" && COPY.load(SeqCst) && e.starts_with(KEEP) => Err(match copy_over(p, rel, f)? { Some((to, there)) => format!("{COPIED}{}\t{}{}", &e[1..], to.display(), if there { "\tthere" } else { "" }), None => e }),
                        (r, _) => r,
                    },
                }))
                    .unwrap_or_else(|_| Err("Unexpected error (is there enough memory?).".into()));
                let mut r = work();
                if r.as_ref().is_err_and(|e| e.starts_with(TAKEN)) { r = work() } // is it the same photo?
                *busy.lock().unwrap() -= load;
                match r {
                    Ok((a, b, out)) => {
                        let full = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.into()).display().to_string();
                        if mode == "pack" || mode == "archive" && !CONVERT.load(SeqCst) { // .fka files were counted when they were made
                            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                            settings::note("history.tsv", &format!("{now}\t{a}\t{b}\t{:.2}\t{}\t{}", began.elapsed().as_secs_f32(), camera_of(p), full(p)));
                        }
                        // Files that went in an archive from .fka files were counted when those were made.
                        if mode == "join" && !files.iter().any(|f| f.is_dir() || is_packed(f)) {
                            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                            settings::note("history.tsv", &format!("{now}\t{a}\t{b}\t{:.2}\t\t{}", began.elapsed().as_secs_f32(), full(p)));
                        }
                        if mode == "cache" { settings::note("cached.tsv", &format!("{}\t{}", full(&out), full(p))) }
                        sum_in.fetch_add(a, SeqCst);
                        sum_out.fetch_add(b, SeqCst);
                        let by = if card && mode == "pack" && (by_card(&out) || fotarka::gpu::has_done(&p.to_string_lossy())) { "\tcard" } else { "" }; // the window tells
                        say!("ok\t{}\t{a}\t{b}\t{:.2}\t{}{by}", p.display(), began.elapsed().as_secs_f32(), out.display());
                    }
                    Err(e) if skip && e.starts_with(EXISTS) => say!("skip\t{}\t{}", p.display(), &e[1..]),
                    Err(e) if e == pool::STOPPED => {} // the window shows it as not done
                    Err(e) if e.starts_with(COPIED) => say!("keep\t{}\t{}", p.display(), &e[1..]),
                    Err(e) if e.starts_with(KEEP) => say!("keep\t{}\t{}", p.display(), &e[1..]),
                    Err(e) if e.starts_with(MEND) => {
                        bad.fetch_add(1, SeqCst);
                        say!("mend\t{}\t{}", p.display(), &e[1..]);
                    }
                    Err(e) => {
                        let e = e.trim_start_matches([EXISTS, TAKEN]);
                        let e = if mode == "add" { e.split_once('\t').map_or(e.into(), |(n, names)| format!("{n} of these files are in the archive already: {names}. Use --replace or --leave.")) } else { e.to_string() };
                        bad.fetch_add(1, SeqCst);
                        say!("fail\t{}\t{e}", p.display());
                    }
                }
            } });
        }
    });
    let (a, b) = (sum_in.into_inner(), sum_out.into_inner());
    // For the window: what every card did, if there are several.
    if card && mode != "repair" { let all = fotarka::gpu::done(); if all.len() > 1 { for (n, k) in all { say!("card\t{n}\t{k}") } } }
    say!("end\t{a}\t{b}\t{:.1}\t{:.2}%", start.elapsed().as_secs_f32(), if a > 0 { 100.0 * b as f64 / a as f64 } else { 0.0 });
    if let Some(w) = warm { let _ = w.join(); } // never leave while the driver of the card is still starting
    std::process::exit((bad.into_inner() > 0) as i32);
}
