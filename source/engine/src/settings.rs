//! Options shared by the window and the opener: "name=value" lines in %APPDATA%\Fotarka\settings.txt (~/.config/fotarka on Linux).
use std::path::{Component, Path, PathBuf, Prefix};

/// The folder next to packed files with copies for programs that can't read .fka.
pub const CACHE: &str = "Fotarka cache";
/// Its name before 1.0. Where it exists it stays in use: Lightroom knows the photos by their place in it.
const OLD_CACHE: &str = "ARWZ cache";

pub fn is_cache(name: &std::ffi::OsStr) -> bool { name.eq_ignore_ascii_case(CACHE) || name.eq_ignore_ascii_case(OLD_CACHE) }

/// The folder of our settings and lists.
pub fn folder() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("FOTARKA_SETTINGS") { return Some(f.into()) }
    let ours = crate::system::settings()?;
    let all = ours.parent()?;
    let old = all.join("ARW Packer");
    if !ours.exists() && old.is_dir() {
        // The first time: begin with the options and lists of ARW Packer, which keeps its own.
        let new = all.join(format!("Fotarka.{}.tmp", std::process::id()));
        let copied = std::fs::create_dir(&new).and_then(|_| {
            for e in std::fs::read_dir(&old)?.flatten() {
                let name = e.file_name();
                if e.file_type()?.is_file() && !name.to_string_lossy().starts_with("job_") { std::fs::copy(e.path(), new.join(name))?; }
            }
            std::fs::rename(&new, &ours)
        });
        if copied.is_err() { let _ = std::fs::remove_dir_all(&new); }
    }
    Some(ours)
}

/// Adds a line to a list there. Several programs may do so at the same time.
pub fn note(list: &str, line: &str) {
    let Some(f) = folder() else { return };
    let _ = std::fs::create_dir_all(&f);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f.join(list)) { let _ = std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes()); }
}

/// Where the restored copy of a packed file goes: "beside", "same", or below one folder with the whole path, so that
/// photos of the same name never meet.
pub fn cache_place(source: &Path, cache: &Path) -> PathBuf {
    let name = Path::new(source.file_stem().unwrap_or_default());
    let folder = source.parent().unwrap_or(Path::new(""));
    if cache == Path::new("same") { return folder.join(name) }
    // Something that was dragged out of the cache itself stays there.
    if cache == Path::new("beside") {
        return if folder.file_name().is_some_and(is_cache) { folder.join(name) } else { folder.join(if folder.join(OLD_CACHE).is_dir() { OLD_CACHE } else { CACHE }).join(name) };
    }
    let mut to = cache.to_path_buf();
    for c in folder.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => to.push((d as char).to_string()),
                Prefix::UNC(a, b) | Prefix::VerbatimUNC(a, b) => { to.push(a); to.push(b) }
                _ => {}
            },
            Component::Normal(n) => to.push(n),
            _ => {}
        }
    }
    to.join(name)
}

/// Programs that can't read .fka files, and use the folder of the photos.
pub const PROGRAMS: &str = "lightroom.exe; lightroomcc.exe; photoshop.exe; bridge.exe; resolve.exe; adobe premiere pro.exe; afterfx.exe; captureone.exe; darktable.exe; dxo photolab.exe; affinity photo 2.exe";

pub struct Settings {
    pub viewer: String,     // imageglass, default, off, or the path of a program
    pub quick: bool,        // double-click opens the camera's preview instead of the RAW photo
    pub folder: bool,       // the viewer sees the whole folder
    pub ahead: usize,       // photos prepared in advance
    pub behind: usize,
    pub threads: usize,     // processor threads for opening photos, 0 = all
    pub low: bool,          // give way to other programs
    pub space: u64,         // bytes of restored photos to keep
    pub thumbnails: bool,   // in Explorer
    pub cache: PathBuf,     // beside, same, or a folder: where files are restored for other programs
    pub menu: bool,         // right-click menu in Explorer
    pub drag: bool,         // dragging from Explorer to other programs restores first
    pub programs: Vec<String>, // which ones: lightroom.exe
}

impl Settings {
    pub fn load() -> Self {
        let text = folder().and_then(|f| std::fs::read_to_string(f.join("settings.txt")).ok()).unwrap_or_default();
        let get = |name: &str| text.lines().filter_map(|l| l.split_once('=')).find(|l| l.0.trim() == name).map(|l| l.1.trim().to_string());
        let number = |name: &str, usual: usize, max: usize| get(name).and_then(|v| v.parse().ok()).unwrap_or(usual).min(max);
        Settings {
            viewer: get("viewer").filter(|v| !v.is_empty()).unwrap_or("imageglass".into()),
            quick: number("quick", 0, 1) == 1,
            folder: number("folder", 1, 1) == 1,
            ahead: number("ahead", 1, 5),
            behind: number("behind", 0, 5),
            threads: number("view_threads", 0, 4096),
            low: number("low", 1, 1) == 1,
            space: number("space_gb", 3, 1000).max(1) as u64 * 1_000_000_000,
            thumbnails: number("thumbnails", 1, 1) == 1,
            cache: match (get("cache").as_deref(), get("drag_out").filter(|f| !f.is_empty())) {
                (Some("same"), _) => "same".into(),
                (Some("folder") | None, Some(f)) => f.into(),
                _ => "beside".into(),
            },
            menu: number("menu", 1, 1) == 1,
            drag: number("explorer_drag", 1, 1) == 1,
            programs: get("drag_programs").unwrap_or(PROGRAMS.into()).split(';').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect(),
        }
    }
}
