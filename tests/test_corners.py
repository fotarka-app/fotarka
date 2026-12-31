"""Rare cases: folders that can't be read, locked files, strange names, two programs at once, and files with a wrong length."""
from window import *
import ctypes, threading, types
import jobs


def packed(folder, n, wide=200):
    os.makedirs(folder, exist_ok=True)
    out = [os.path.join(folder, f"{k}.jpg") for k in range(n)]
    for q in out:
        noisy(wide, wide).save(q, quality=92)
    return out


def kinds(lines):
    return {l[1]: l[0] for l in lines if l[0] in ("ok", "keep", "skip", "fail", "mend")}


class Locked:
    """Opened by another program that shares it with nobody."""
    def __init__(self, path):
        self.k = ctypes.WinDLL("kernel32", use_last_error=True)
        self.k.CreateFileW.restype, self.k.CreateFileW.argtypes = ctypes.c_void_p, [ctypes.c_wchar_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p]
        self.path = path

    def __enter__(self):
        self.h = self.k.CreateFileW(self.path, 0x80000000, 0, None, 3, 0, None)

    def __exit__(self, *_):
        self.k.CloseHandle(ctypes.c_void_p(self.h))


# -- a folder that can't be read
arch = os.path.join(WORK, "arch")
a, b, c = (packed(os.path.join(arch, n), 1)[0] for n in ("a", "b locked", "c"))
fka("pack", a, c)
with open(c + ".fka", "r+b") as f:
    f.seek(3000), f.write(bytes(40))
me = os.environ["USERDOMAIN"] + "\\" + os.environ["USERNAME"]
subprocess.run(["icacls", os.path.dirname(b), "/deny", f"{me}:(RD)"], capture_output=True, check=True)
try:
    code, lines = fka("pack", "--skip", arch)
    r = kinds(lines)
    check("a folder that can't be read is named", code == 1 and r.get(os.path.dirname(b)) == "fail", lines)
    check("and the rest is done", r.get(a) == r.get(c) == "skip" or c in r and a in r, r)
    run = jobs.Run(EXE, dict(id="t", kind="check", folders=[arch], full=0, repair=0))
    run.check()
    check("a planned check finds the damage behind it", any(c + ".fka" in l for l in run.problems) and any("b locked" in l for l in run.problems), run.lines)
finally:
    subprocess.run(["icacls", os.path.dirname(b), "/remove:d", me], capture_output=True)

# -- a good .fka is never blamed for an original that can't be read
one = packed(os.path.join(WORK, "lock"), 1)[0]
fka("pack", one)
with Locked(one):
    for mode in ("pack", "compare"):
        said = fka(mode, one)[1]
        check(f"{mode}: a locked original", any(l[0] == "fail" and "Can't read this file" in l[2] for l in said) and not any("in the way" in l[-1] or "different from what is in" in l[-1] for l in said), said)
app.add([one]), wait(lambda: not app.adding)
os.rename(one, one + ".away")
button("Compress").invoke(), wait()
check("a deleted original", "Can't read this file" in state(one), state(one))
os.rename(one + ".away", one)
with open(one, "ab") as f:
    f.write(b"changed")
check("a changed original is still noticed", any("in the way" in l[-1] for l in fka("pack", one)[1]))
app.clear()

# -- two programs on one folder
both = os.path.join(WORK, "both")
packed(both, 40, 500)
codes = []
work = [threading.Thread(target=lambda: codes.append(fka("pack", "--skip", both))) for _ in range(2)]
[t.start() for t in work], [t.join() for t in work]
words = [sorted(set(kinds(l).values())) for _, l in codes]
check("two programs at once: no false failures", [c for c, _ in codes] == [0, 0] and all(set(w) <= {"ok", "skip"} for w in words), words)
check("every photo once, nothing half done", sum(list(kinds(l).values()).count("ok") for _, l in codes) == 40 and len(os.listdir(both)) == 80, len(os.listdir(both)))
check("and all are good", fka("check", both)[0] == 0)
check("the same file given twice", list(kinds(fka("pack", "--skip", a, a)[1]).values()) == ["skip"])

# -- the end of a .fka is lost, or has grown
ends = os.path.join(WORK, "ends")
os.makedirs(ends)
pictures = {"a.jpg": lambda q: noisy(600, 400).save(q, quality=92), "b.png": lambda q: noisy(600, 400).save(q), "c.arw": lambda q: camera(q, 600, 400)}
if FFMPEG:
    pictures["d.mov"] = lambda q: video(q, *PRORES, size="640x360", noise=4)
for name, make in pictures.items():
    q = os.path.join(ends, name)
    make(q), fka("pack", q)
    with open(q + ".fka", "rb") as f:
        good = f.read()
    for what, d in (("one byte lost", good[:-1]), ("300 bytes lost", good[:-300]), ("5 bytes more", good + b"extra"), ("70000 bytes more", good + bytes(70000))):
        z = os.path.join(ends, "x " + name + ".fka")
        with open(z, "wb") as f:
            f.write(d)
        back = os.path.join(ends, "back")
        first, quick = fka("check", z)[1], fka("check", "--quick", z)[1]
        fka("unpack", "-o", back, z)
        exact = os.path.exists(os.path.join(back, "x " + name)) and sha(os.path.join(back, "x " + name)) == sha(q)
        shutil.rmtree(back, ignore_errors=True)
        fixed = fka("repair", z)[0]
        with open(z, "rb") as f:
            same = f.read() == good
        check(f"{name}, {what}: found, restored and repaired", list(kinds(first).values()) == list(kinds(quick).values()) == ["mend"] and exact and fixed == 0 and same, (first, quick, exact, fixed, same))
        os.unlink(z)

# -- names
long = os.path.join(WORK, "long")
os.makedirs(long)
for n in (243, 251, 253):
    shutil.copy(one, "\\\\?\\" + os.path.join(long, "n" * (n - 4) + ".jpg"))
r = {len(os.path.basename(l[1])): (l[0], l[-1]) for l in fka("pack", long)[1] if l[0] in ("ok", "fail")}
check("names of up to 251 letters", r[243][0] == r[251][0] == "ok", r)
check("longer ones are explained", r[253][0] == "fail" and "255" in r[253][1], r)
check("nothing half done stays", not any(f.endswith(".tmp") for f in os.listdir(long)))
odd = os.path.join(WORK, "odd")
q = packed(odd, 2)
os.rename(q[1], os.path.join(odd, "broken \ud800.jpg"))
app.add([odd]), wait(lambda: not app.adding, 10)
check("a name with a broken letter is told", len(app.items) == 1 and "invalid character" in app.status.get(), app.status.get())
button("Compress").invoke(), wait()
check("and the others are compressed", os.path.exists(q[0] + ".fka"), state(q[0]))
app.clear()
app.folder.set(f'"{os.path.join(WORK, "quoted out")}"')
ANSWER["value"] = True  # the folder is new
app.add([a]), button("Compress").invoke(), wait()
ANSWER["value"] = False
check("a folder with quotation marks", os.path.exists(os.path.join(WORK, "quoted out", "0.jpg.fka")), state(a))
app.folder.set(""), app.clear()
dup = os.path.join(WORK, "Dup")
packed(dup, 4)
app.add([dup]), app.add([dup.upper()]), app.add([os.path.join(dup, "0.JPG")])
check("other capitals are the same file", len(app.items) == 4, list(app.items))
app.clear(), app.add([dup.upper()])
check("also after the list was cleared", len(app.items) == 4)
app.clear()

# -- a problem stays until it is solved
app.add([os.path.join(dup, "0.jpg")])
q = next(iter(app.items))
with Locked(q):
    button("Compress").invoke(), wait()
before = len(app.problems)
app.begin("compare"), wait()
check("free up space doesn't forget a problem", before == 1 and len(app.problems) == 1 and "Can't read" in state(q) and app.tags(app.items[q][0]) == {"bad"}, (before, app.problems, state(q)))
button("Compress").invoke(), wait()
check("compressing solves it", not app.problems, app.problems)
app.clear()

# -- damage: no false alarms, and more that is found
import struct
odds = os.path.join(WORK, "odds")
os.makedirs(odds)
put = lambda name, d: open(os.path.join(odds, name), "wb").write(d)
put("black.yuv", bytes(200000) + os.urandom(100000)), put("dark.raw", bytes(9000) + os.urandom(100000))


def tif(length, following):
    px = noisy(300, 200).tobytes()
    tags = [(256, 3, 1, 300), (257, 3, 1, 200), (258, 3, 1, 8), (259, 3, 1, 1), (262, 3, 1, 2), (273, 4, 1, 8), (277, 3, 1, 3), (278, 3, 1, 200), (279, 4, 1, len(px) + length)]
    return b"II*\0" + struct.pack("<I", 8 + len(px)) + px + struct.pack("<H", len(tags)) + b"".join(struct.pack("<HHII", *t) for t in tags) + struct.pack("<I", following)


put("too long.tif", tif(5000, 0)), put("next.tif", tif(0, 0xDEADBEEF))
fine = set(os.listdir(odds))
noisy(500, 400).save(os.path.join(WORK, "l.tif"), compression="tiff_lzw")
with open(os.path.join(WORK, "l.tif"), "rb") as f:
    lzw = f.read()
with open(os.path.join(ends, "c.arw"), "rb") as f:
    d = f.read()
put("cut.arw", d[:-200]), put("cut 1.tif", lzw[:-1]), put("cut 100.tif", lzw[:-100])
if FFMPEG:
    video(os.path.join(WORK, "v.mov"), *PRORES, size="640x360", noise=4), video(os.path.join(WORK, "f.mp4"), "-c:v", "libx264", "-movflags", "frag_keyframe+empty_moov", size="640x360", noise=4)
    with open(os.path.join(WORK, "v.mov"), "rb") as f:
        d = f.read()
    old = d[struct.unpack(">I", d[:4])[0]:]
    put("old.mov", old), fine.add("old.mov")
    put("old cut.mov", old[:len(old) // 2]), put("half zeros.mov", d[:len(d) // 2] + bytes(len(d) - len(d) // 2))
    with open(os.path.join(WORK, "f.mp4"), "rb") as f:
        put("fragments cut.mp4", f.read()[:-50])
lines = fka("pack", "-o", os.path.join(WORK, "odds out"), odds)[1]
said = {os.path.basename(l[1]): l[2] for l in lines if l[0] == "look"}
check("no false alarms", not fine & set(said), {k: v for k, v in said.items() if k in fine})
check("this damage is noticed", set(os.listdir(odds)) - fine <= set(said), set(os.listdir(odds)) - fine - set(said))

# -- words
app.add([os.path.join(ends, "b.png"), os.path.join(ends, "a.jpg")])
app.mode, app.active = "pack", set(app.items)
check("closing: PNG stops at once, JPEG is finished", "1 file(s) in progress stop at once" in app.close_text() and "b.png" in app.close_text() and "finished first" in app.close_text(), app.close_text())
app.active = set()
r = subprocess.run([EXE, "check", odd + "\\..\\Dup\\..\\odds"], capture_output=True, encoding="utf-8", stdin=subprocess.DEVNULL)
check("a check of nothing says so", "no .fka files" in r.stderr, r)
root.destroy()
done()
