//! Which files we take, by the end of their name.
use std::path::Path;

/// Photos as the camera's sensor saw them.
pub const RAWS: [&str; 29] = ["arw", "arq", "sr2", "srf", "dng", "nef", "nrw", "cr2", "cr3", "crw", "raf", "orf", "rw2", "rwl", "raw", "pef", "srw", "3fr", "fff", "iiq",
                              "mos", "mef", "mrw", "erf", "kdc", "dcr", "k25", "gpr", "x3f"];
pub const JPEGS: [&str; 7] = ["jpg", "jpeg", "jpe", "jfif", "jif", "mpo", "insp"];
pub const PICTURES: [&str; 37] = ["png", "apng", "gif", "tif", "tiff", "bmp", "dib", "tga", "psd", "psb", "webp", "heic", "heif", "hif", "avif", "jxl", "jp2", "j2k", "jpf", "jpx", "ppm", "pgm", "pbm", "pnm",
                                  "pam", "pfm", "dpx", "cin", "exr", "hdr", "ico", "dds", "qoi", "pcx", "sgi", "fits", "fts"];
pub const VIDEOS: [&str; 48] = ["r3d", "nev", "braw", "crm", "ari", "arx", "mlv", "mov", "qt", "mp4", "m4v", "avi", "mkv", "webm", "mts", "m2ts", "mxf", "mpg", "mpeg", "m2v", "m2t", "vob", "tod",
                                "wmv", "asf", "flv", "f4v", "3gp", "3g2", "ogv", "dv", "dif", "y4m", "yuv", "insv", "lrv", "360", "rm", "rmvb",
                                "ts", "h264", "264", "avc", "h265", "265", "hevc", "ser", "cine"];

/// What we make, and what versions before 1.0 (ARW Packer) made. Only the name is different.
pub const PACKED: [&str; 2] = ["fka", "arwz"];

pub fn is_packed(p: &Path) -> bool { PACKED.iter().any(|e| has_ext(p, e)) }

/// photo.arw becomes photo.arw.fka, or photo.arw.arwz when that one is there already.
pub fn packed_name(p: &Path) -> std::path::PathBuf {
    let with = |e: &str| { let mut n = p.as_os_str().to_owned(); n.push("."); n.push(e); std::path::PathBuf::from(n) };
    PACKED.iter().map(|e| with(e)).find(|n| n.exists()).unwrap_or_else(|| with(PACKED[0]))
}

pub fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Files that end in .ts are mostly program text. Videos have the same mark at the start of every packet.
pub fn is_text(p: &Path) -> bool {
    let mut b = [0u8; 377];
    has_ext(p, "ts") && !std::fs::File::open(p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok_and(|_| [0, 188, 376].iter().all(|k| b[*k] == 0x47))
}

pub fn is_raw(p: &Path) -> bool { RAWS.iter().any(|e| has_ext(p, e)) }
pub fn is_picture(p: &Path) -> bool { JPEGS.iter().chain(&PICTURES).any(|e| has_ext(p, e)) }
pub fn is_video(p: &Path) -> bool { VIDEOS.iter().any(|e| has_ext(p, e)) }
