"""Shared by the tests. All test files are generated: no photo or video of anybody is used.

FOTARKA_EXE: the folder with fka.exe (default: source, where build.ps1 puts it)
FFMPEG:      ffmpeg.exe for the video tests (default: from PATH; without it they are left out)
"""
import hashlib, os, shutil, struct, subprocess, sys, tempfile
from PIL import Image, ImageChops

sys.stdout.reconfigure(encoding="utf-8")
sys.dont_write_bytecode = True
SOURCE = os.path.abspath(os.environ.get("FOTARKA_SOURCE") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "source"))
BIN = os.path.abspath(os.environ.get("FOTARKA_EXE") or SOURCE)
EXE = os.path.join(BIN, "fka.exe" if os.name == "nt" else "fka")
FFMPEG = os.environ.get("FFMPEG") or shutil.which("ffmpeg")
WORK = tempfile.mkdtemp(prefix="fotarka_test_")
os.makedirs(os.path.join(WORK, "settings"))
os.environ["FOTARKA_SETTINGS"] = os.path.join(WORK, "settings")  # never the real settings and statistics
passed, failed = [], []


def check(name, ok, more=""):
    (passed if ok else failed).append(name)
    print("PASS  " if ok else "FAIL  ", name, "" if ok else more, flush=True)


def done():
    shutil.rmtree(WORK, ignore_errors=True)
    print(f"{len(passed)} passed, {len(failed)} failed")
    sys.exit(bool(failed))


def verbatim(path):
    """The name as Windows takes it when it is very long, or ends with a dot or a space."""
    path = os.path.abspath(path)
    if os.name != "nt":
        return path
    return "\\\\?\\UNC" + path[1:] if path.startswith("\\\\") else "\\\\?\\" + path


def sha(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def fka(*args):
    """Runs the engine: (exit code, its lines cut at the tabs)."""
    r = subprocess.run([EXE, *args], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace")
    return r.returncode, [l.split("\t") for l in r.stdout.splitlines()]


def older(needs, path):
    """Can the older version in OLDER open this file? Versions before `needs` must say that they can't: (as it should be, what it said)."""
    run = lambda *a: subprocess.run([os.environ["OLDER"], *a], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace")
    r = run()
    version = tuple(int(n) for n in (r.stdout + r.stderr).split()[1].split("."))
    r = run("check", path)
    return (r.returncode == 0 if version >= needs else r.returncode == 1 and "newer version" in r.stdout), (version, r.stdout)


def noisy(w, h, sigma=30, k=0):
    """A soft picture with noise, as from a camera."""
    base = [Image.linear_gradient("L").rotate(90 * (k + j)).resize((w, h)) for j in range(3)]
    return Image.merge("RGB", [ImageChops.add(b, Image.effect_noise((w, h), sigma), 2) for b in base])


def pictures(folder):
    os.makedirs(folder, exist_ok=True)
    p = lambda name: os.path.join(folder, name)
    big = noisy(1200, 800)
    big.save(p("big.jpg"), quality=92)
    big.save(p("progressive.jpg"), quality=90, progressive=True)
    exif = Image.Exif()
    exif[0x0112], exif[0x010F], exif[0x0110] = 6, "TestCam", "T1"
    os.makedirs(p("été 2026"), exist_ok=True)
    big.save(p("été 2026/photo été n°3.jpg"), quality=90, exif=exif)
    big.save(p("big.png")), big.save(p("big.bmp")), big.save(p("big.tif")), big.save(p("lzw.tif"), compression="tiff_lzw")
    big.save(p("big.webp"), quality=80)


def small(folder):
    os.makedirs(folder, exist_ok=True)
    for n in (16, 24, 32, 48, 64, 96, 128, 200, 320):
        noisy(n, n).save(os.path.join(folder, f"s{n}.jpg"), quality=92)
        noisy(n, n).save(os.path.join(folder, f"s{n}.png"))
    noisy(16, 16).save(os.path.join(folder, "s16.bmp"))
    noisy(16, 16).save(os.path.join(folder, "s16.tif"))
    with open(os.path.join(folder, "text.jpg"), "wb") as f:
        f.write((b"This is not a photo at all, only a few words. " * 9)[:250])
    camera(os.path.join(folder, "s32.arw"), 32, 32)
    camera(os.path.join(folder, "s16.arw"), 16, 16)


def camera(path, w, h):
    """The layout of an uncompressed Sony photo, with made-up pixels."""
    import random
    r = random.Random(w)
    px = struct.pack(f"<{w * h}H", *(512 + x * 3 + y * 2 + r.randrange(90) for y in range(h) for x in range(w)))
    tags = [(256, w), (257, h), (259, 1), (262, 32803), (273, 200), (279, len(px))]
    d = b"II*\0" + struct.pack("<I", 8) + struct.pack("<HHHIII", 1, 330, 4, 1, 26, 0) + struct.pack("<H", 6) + b"".join(struct.pack("<HHII", a, 4, 1, v) for a, v in tags) + b"\0" * 4
    with open(path, "wb") as f:
        f.write(d.ljust(200, b"\0") + px)


def video(path, *codec, seconds=2, size="1280x720", noise=0):
    more = ["-vf", f"noise=alls={noise}:allf=t"] if noise else []
    subprocess.run([FFMPEG, "-v", "error", "-y", "-f", "lavfi", "-i", f"testsrc2=size={size}:rate=30:duration={seconds}", *more, *codec, path], check=True)
PRORES = ("-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le")
