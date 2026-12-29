"""Whole folders in one .fka, such as an archive of a DaVinci Resolve project (Name.dra). All files are made up."""
import ctypes, random, sqlite3, subprocess, threading, time
from common import *

ROOT = os.path.join(WORK, "in")
long = lambda p: "\\\\?\\" + os.path.abspath(p)


def facts(top):
    """All there is to know about a folder: contents, dates and attributes."""
    all = {}
    for folder, dirs, files in os.walk(long(top)):
        for p in [folder] + [os.path.join(folder, f) for f in files]:
            s = os.stat(p)
            all[os.path.relpath(p, long(top))] = (None if os.path.isdir(p) else sha(p), s.st_mtime_ns, s.st_birthtime_ns, s.st_file_attributes & 0x2027)
    return all


def write(path, data):
    os.makedirs(os.path.dirname(long(path)), exist_ok=True)
    with open(long(path), "wb") as f:
        f.write(data)


def project(top, media=True):
    """As Resolve lays it out: the project file, and the media below it under the drive they came from."""
    r = random.Random(3)
    write(os.path.join(top, "project.drp"), b"PK" + r.randbytes(90000))
    write(os.path.join(top, "Timeline.xml"), ("<clip name='A001' in='%d'/>\n" * 3000 % tuple(range(3000))).encode())
    if media:
        m = os.path.join(top, "MediaFiles", "D", "Shoot é 2026")
        os.makedirs(m)
        if FFMPEG:
            video(os.path.join(m, "A001.mov"), *PRORES, noise=10)
            video(os.path.join(m, "B001.mp4"), "-c:v", "libx264", "-coder", "0", "-b:v", "20M", noise=10)
        noisy(1200, 800).save(os.path.join(m, "still.jpg"), quality=92)
        noisy(700, 500).save(os.path.join(m, "title.png"))
        camera(os.path.join(m, "photo.arw"), 640, 400)
        write(os.path.join(m, "sound.wav"), b"RIFF" + b"".join(struct.pack("<hh", int(9000 * (k % 100 / 100)) + r.randrange(60), k % 77) for k in range(200000)))
        write(os.path.join(top, "MediaFiles", "E", "same as still.jpg"), open(os.path.join(m, "still.jpg"), "rb").read())
        write(os.path.join(m, "Lut.cube"), b"".join(b"%.6f %.6f %.6f\n" % (a / 16, b / 16, c / 16) for a in range(17) for b in range(17) for c in range(17)))
    write(os.path.join(top, "empty file.txt"), b"")
    write(os.path.join(top, ".hidden", "Thumbs.db"), r.randbytes(5000))
    write(os.path.join(top, "Fotarka Cache", "kept too.txt"), b"nothing may be left out")
    write(os.path.join(top, "日本語 \U0001F3AC", "name.txt"), "text é 日本".encode() * 40)
    write(os.path.join(top, "read only.txt"), b"abc" * 300)
    write(os.path.join(top, *["a rather long name of a folder %d" % k for k in range(9)], "deep.txt"), b"deep" * 100)
    os.makedirs(os.path.join(top, "empty folder", "another one"))
    db = sqlite3.connect(os.path.join(top, "Project.db"))
    db.execute("create table t (a, b)")
    db.executemany("insert into t values (?, ?)", [(k, "clip %d" % k) for k in range(3000)])
    db.commit(), db.close()
    k32 = ctypes.windll.kernel32
    os.utime(os.path.join(top, "Timeline.xml"), ns=(10 ** 18, 1_234_567_890_123_456_700))
    os.utime(os.path.join(top, "empty folder"), ns=(10 ** 18, 1_100_000_000_000_000_000))
    k32.SetFileAttributesW(os.path.join(top, "read only.txt"), 1)
    k32.SetFileAttributesW(os.path.join(top, ".hidden"), 2)


def words(out, kind):
    return [l for l in out if l and l[0] == kind]


dra = os.path.join(ROOT, "My film.dra")
project(dra)
before = facts(dra)
out = os.path.join(WORK, "out")
code, said = fka("archive", "-o", out, dra)
file = os.path.join(out, "My film.dra.fka")
check("one file for the whole folder", code == 0 and os.listdir(out) == ["My film.dra.fka"], said)
total = sum(os.path.getsize(os.path.join(a, f)) for a, _, fs in os.walk(long(dra)) for f in fs)
check("it is smaller than the folder", os.path.getsize(file) < total * .9, (os.path.getsize(file), total))
check("the folder itself is untouched", facts(dra) == before)

back = os.path.join(WORK, "back")
code, said = fka("unpack", "-o", back, file)
again = os.path.join(back, "My film.dra")
check("restored under its own name", code == 0 and os.listdir(back) == ["My film.dra"], said)
now = facts(again)
check("same files and folders", set(now) == set(before), set(now) ^ set(before))
check("same bytes, dates and attributes, also of folders", now == before, [(k, before[k], now.get(k)) for k in before if before[k] != now.get(k)][:5])
db = sqlite3.connect(os.path.join(again, "Project.db"))
check("its database still works", db.execute("select count(*) from t").fetchone()[0] == 3000)
db.close()

r = subprocess.run([EXE, "list", file], capture_output=True, encoding="utf-8")
names = {l.split("\t")[3]: l.split("\t") for l in r.stdout.splitlines()}
check("the list names everything", set(names) - {""} == set(before) - {"."}, set(names) ^ set(before))
code, said = fka("check", file)
check("check: good", code == 0 and words(said, "ok"), said)
code, said = fka("check", "--quick", file)
check("quick check: good", code == 0 and words(said, "ok"), said)
code, said = fka("archive", "--skip", "-o", out, dra)
check("a second time: exists already", words(said, "skip") and not words(said, "fail"), said)
code, said = fka("unpack", "--skip", "-o", back, file)
check("restored a second time: nothing is overwritten", words(said, "skip") and facts(again) == before, said)
write(os.path.join(again, "Timeline.xml"), b"edited")
code, said = fka("unpack", "-o", back, file)
check("a folder that was changed is not touched", words(said, "fail") and open(os.path.join(again, "Timeline.xml"), "rb").read() == b"edited", said)

# -- single files
some = os.path.join(WORK, "some")
code, said = fka("unpack", "--only", "MediaFiles/D/Shoot é 2026/still.jpg", "--only", "empty folder", "-o", some, file)
got = facts(os.path.join(some, "My film.dra"))
check("one file comes out alone", code == 0 and [k for k in got if got[k][0]] == ["MediaFiles\\D\\Shoot é 2026\\still.jpg"] and got["MediaFiles\\D\\Shoot é 2026\\still.jpg"] == before["MediaFiles\\D\\Shoot é 2026\\still.jpg"], (said, sorted(got)))
code, said = fka("unpack", "--only", "timeline.XML", "-o", some, file)
check("a second one joins it", code == 0 and "Timeline.xml" in facts(os.path.join(some, "My film.dra")), said)
code, said = fka("unpack", "--only", "Timeline.xml", "--skip", "-o", some, file)
check("again: it is there already", words(said, "skip"), said)
code, said = fka("unpack", "--only", "not here.txt", "-o", some, file)
check("a name that is not in it", words(said, "fail"), said)
check("nothing half done stays", not [f for a, ds, fs in os.walk(WORK) for f in ds + fs if ".tmp" in f])

# -- .fka files in the folder stay what they are
inner = os.path.join(ROOT, "with packed")
noisy(300, 200).save(os.path.join(ROOT, "a.jpg"), quality=90)
os.makedirs(inner)
fka("pack", "-o", inner, os.path.join(ROOT, "a.jpg"))
shutil.copy(file, os.path.join(inner, "an older archive.fka"))
want = facts(inner)
fka("archive", "-o", out, inner)
fka("unpack", "-o", back, os.path.join(out, "with packed.fka"))
check(".fka files and archives in the folder come back as they were", len(want) == 3 and facts(os.path.join(back, "with packed")) == want)
empty = os.path.join(ROOT, "nothing")
os.makedirs(empty)
code, said = fka("archive", "-o", out, empty)
fka("unpack", "-o", back, os.path.join(out, "nothing.fka"))
check("an empty folder", code == 0 and facts(os.path.join(back, "nothing")) == facts(empty), said)

# -- damage
data = open(file, "rb").read()


def damaged(name, change, *args):
    p = os.path.join(WORK, name, "My film.dra.fka")
    d = bytearray(data)
    change(d)
    write(p, d)
    code, said = fka("check", p)
    return p, code, said


def spot(d, at, n=3000):
    d[at:at + n] = bytes(b ^ 0x5A for b in d[at:at + n])


p, code, said = damaged("small damage", lambda d: spot(d, len(d) // 3))
check("small damage: check says it can be repaired", words(said, "mend"), said)
fka("unpack", "-o", os.path.join(WORK, "healed"), p)
check("small damage: restored exactly all the same", facts(os.path.join(WORK, "healed", "My film.dra")) == before)
fka("repair", p)
check("small damage: repair gives the same file again", open(p, "rb").read() == data)
for name, at in (("start", 0), ("list", int(len(data) * .975))):
    p, code, said = damaged(name + " gone", lambda d: spot(d, at))
    fka("repair", p)
    check(f"damage at the {name}: repaired", open(p, "rb").read() == data, said)

plain = os.path.join(WORK, "plain")
fka("archive", "--no-repair", "-o", plain, dra)
data = open(os.path.join(plain, "My film.dra.fka"), "rb").read()
p, code, said = damaged("end gone", lambda d: spot(d, len(d) - 200, 200))
fka("unpack", "-o", os.path.join(WORK, "no end"), p)
check("without repair data and without its list: all is found again", facts(os.path.join(WORK, "no end", "My film.dra")) == before, said)
p, code, said = damaged("one bad", lambda d: spot(d, len(d) // 2, 50))
check("without repair data: check names the damaged file", code and words(said, "fail"), said)
code, said = fka("unpack", "-o", os.path.join(WORK, "rest"), p)
rest = os.listdir(os.path.join(WORK, "rest"))
got = facts(os.path.join(WORK, "rest", rest[0])) if rest else {}
lost = [k for k in before if before[k] != got.get(k)]
check("without repair data: the others are saved, in a folder that says so", rest == ["My film.dra (incomplete)"] and 1 <= len(lost) <= 2 and words(said, "fail"), (rest, lost, said))
p, code, said = damaged("cut", lambda d: d.__delitem__(slice(len(d) // 2, None)))
check("half of the file: said, not a crash", code and words(said, "fail"), said)
r = random.Random(1)
bad = []
lite = os.path.join(ROOT, "lite", "My film.dra")
project(lite, False)
fka("archive", "--no-repair", "-o", os.path.join(WORK, "lite"), lite)
data, whole = open(os.path.join(WORK, "lite", "My film.dra.fka"), "rb").read(), facts(lite)
for k in range(25):
    p, code, said = damaged("many", lambda d: spot(d, r.randrange(len(d) - 40), r.choice((1, 4, 30))))
    if not words(said, "fail") and not words(said, "ok"):
        bad.append(said)
    if words(said, "ok"):  # only the list twice: nothing may be lost
        fka("unpack", "-o", os.path.join(WORK, f"many {k}"), p)
        if facts(os.path.join(WORK, f"many {k}", "My film.dra")) != whole:
            bad.append("different")
check("25 random damages: found, or without effect", not bad, bad[:3])


# -- evil archives must not write outside of their folder
def u32(n): return struct.pack("<I", n)
at = data.index(b"FKAENTRY")
line = data[at + 12:at + 12 + struct.unpack("<I", data[at + 8:at + 12])[0]]
bad = []
for name in ("..\\out.txt", "C:\\out.txt", "a\\..\\..\\x", "\\\\server\\x", "a/../x", "con:stream"):
    w = name.encode("utf-16-le")
    e = line[:125] + u32(len(w) // 2) + w
    hash = hashlib.sha256(e).digest()
    head = data[:at]
    k = head.index(data[-40:-8])  # the checksum of the list
    foot = struct.pack("<QQQQ", at, len(e), len(e), 1) + hash + b"FKALIST1"
    q = os.path.join(WORK, "evil", "x.fka")
    write(q, head[:k] + hash + head[k + 32:] + e + foot)
    r = subprocess.run([EXE, "list", q], capture_output=True)
    if r.returncode == 0 or fka("unpack", "-o", os.path.join(WORK, "evil", "to"), q)[0] == 0:
        bad.append(name)
check("names that lead out of the folder are refused", not bad and not os.path.exists(os.path.join(WORK, "evil", "to")), bad)

# -- what can't be archived is said, and nothing is left behind
code, said = fka("archive", "-o", os.path.join(dra, "MediaFiles"), dra)
check("not into the folder itself", words(said, "fail") and facts(dra) == before, said)
busy = os.path.join(ROOT, "busy")
project(busy, False)
h = ctypes.windll.kernel32.CreateFileW(os.path.join(busy, "Project.db"), 0xC0000000, 0, None, 3, 0, None)
code, said = fka("archive", "-o", out, busy)
ctypes.windll.kernel32.CloseHandle(h)
check("a file in use: refused, with its name", words(said, "fail") and "Project.db" in str(said) and not os.path.exists(os.path.join(out, "busy.fka")), said)
subprocess.run(["cmd", "/c", "mklink", "/J", os.path.join(busy, "junction"), dra], capture_output=True)
code, said = fka("archive", "-o", out, busy)
check("a link to another folder: refused, with its name", words(said, "fail") and "junction" in str(said), said)
os.rmdir(os.path.join(busy, "junction"))
stopped = []
for wait in (.05, .3, 1):
    q = subprocess.Popen([EXE, "archive", "--lines", "-o", os.path.join(WORK, "stopped"), dra], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
    time.sleep(wait)
    q.stdin.close()
    q.wait()
    stopped += os.listdir(os.path.join(WORK, "stopped")) if os.path.exists(os.path.join(WORK, "stopped")) else []
check("stopped: nothing half done stays", set(stopped) <= {"My film.dra.fka"}, stopped)
growing = os.path.join(ROOT, "growing")
os.makedirs(growing)
for k in range(12):
    noisy(900, 700).save(os.path.join(growing, f"{k}.png"))
end = threading.Event()


def grow():
    k = 0
    while not end.is_set():
        write(os.path.join(growing, "log.txt"), b"x" * k)
        k += 1
        time.sleep(.01)


w = threading.Thread(target=grow)
w.start()
time.sleep(.1)
code, said = fka("archive", "-o", out, growing)
end.set(), w.join()
check("a folder that changes meanwhile: refused", words(said, "fail") and "changed" in str(said) and not os.path.exists(os.path.join(out, "growing.fka")), said)
code, said = fka("cache", file)
check("an archive is no photo: said for the cache", words(said, "fail") and "archive" in str(said), said)
r = subprocess.run([EXE, "preview", file, os.path.join(WORK, "p.jpg")], capture_output=True, encoding="utf-8")
check("no preview, and no crash", r.returncode and r.stderr.strip() and "panick" not in r.stderr, r.stderr)
code, said = fka("compare", "-o", out, dra)
check("other files are not disturbed", facts(dra) == before)
os.system(f'attrib -r "{dra}\\*" /s')
done()
