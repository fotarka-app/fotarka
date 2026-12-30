"""Single .fka files become one archive, without packing them again. What comes out must be the originals, and nothing damaged may go in."""
import random, struct, subprocess
from common import *

r = random.Random(9)
top = os.path.join(WORK, "Trip")
orig = os.path.join(WORK, "originals")
os.makedirs(os.path.join(top, "Day 2"))
words = lambda said, kind: [l for l in said if l and l[0] == kind]


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def tree(top):
    return {os.path.relpath(os.path.join(a, f), top): sha(os.path.join(a, f)) for a, _, fs in os.walk(top) for f in fs}


def back(p):
    to = os.path.join(WORK, "back")
    code, said = fka("unpack", "-o", to, p)
    got = tree(os.path.join(to, os.path.basename(p)[:-4])) if code == 0 else said
    shutil.rmtree(to, ignore_errors=True)
    return got


def listed(p):
    return {l.split("\t")[3]: tuple(map(int, l.split("\t")[1:3])) for l in subprocess.run([EXE, "list", p], capture_output=True, encoding="utf-8").stdout.splitlines()}


# -- files of many kinds
noisy(1200, 800).save(os.path.join(top, "a.jpg"), quality=92)
noisy(900, 700, k=3).save(os.path.join(top, "b.png"))
noisy(800, 600, k=4).save(os.path.join(top, "Day 2", "c.bmp"))
noisy(700, 500, k=6).save(os.path.join(top, "Day 2", "a.jpg"), quality=90)
write(os.path.join(top, "clip.avi"), b"RIFF" + bytes(r.randrange(30) for _ in range(1 << 20)) * 3)
write(os.path.join(top, "large.avi"), b"RIFF" + bytes(r.randrange(40) for _ in range(1 << 20)) * 70)  # from disk to disk
fka("pack", "--no-repair", os.path.join(top, "b.png"))
fka("pack", top)
os.rename(os.path.join(top, "Day 2", "c.bmp.fka"), os.path.join(top, "Day 2", "c.bmp.arwz"))
packed = [os.path.join(a, f) for a, _, fs in os.walk(top) for f in fs if f.endswith((".fka", ".arwz"))]
check("all of them are packed", len(packed) == 6, os.listdir(top))
want = {os.path.relpath(p, top).rpartition(".")[0]: sha(p.rpartition(".")[0]) for p in packed}
for p in packed:
    os.makedirs(os.path.dirname(os.path.join(orig, os.path.relpath(p, top))), exist_ok=True)
    os.replace(p.rpartition(".")[0], os.path.join(orig, os.path.relpath(p, top)).rpartition(".")[0])
before = tree(top)
dates = {os.path.relpath(p, top).rpartition(".")[0]: os.stat(p).st_mtime_ns for p in packed}

# -- chosen files
box = os.path.join(WORK, "box")
os.makedirs(box)
one = os.path.join(box, "All.fka")
code, said = fka("join", one, *packed)
check("six files in one archive", code == 0 and len(words(said, "ok")) == 1, said[-3:])
check("under the names of the originals", {k for k in listed(one)} == {"", "Day 2", *want}, listed(one))
check("the originals come out", back(one) == want)
separate = sum(map(os.path.getsize, packed))
check("not larger than the single files together", os.path.getsize(one) < separate * 1.002 + 8000, (os.path.getsize(one), separate))
check("the single files are untouched", tree(top) == before)
check("the archive is good, also with its repair data", fka("check", one)[0] == 0 and fka("check", "--quick", one)[0] == 0)
to = os.path.join(WORK, "dates")
fka("unpack", "-o", to, one)
check("with the dates of the .fka files", {k: os.stat(os.path.join(to, "All", k)).st_mtime_ns for k in want} == dates)
code, said = fka("join", one, *packed)
check("a name that is taken: refused", code == 1 and "already exists" in words(said, "fail")[0][2] and back(one) == want, said)
if older := os.environ.get("OLDER"):
    code = subprocess.run([older, "unpack", "-o", os.path.join(WORK, "older"), one], capture_output=True).returncode
    check("the version before opens it", code == 0 and tree(os.path.join(WORK, "older", "All")) == want)
two = os.path.join(box, "Two.fka")
code, said = fka("join", two, os.path.join(top, "Day 2", "a.jpg.fka"), os.path.join(top, "Day 2", "c.bmp.arwz"))
check("from one folder: without that folder", code == 0 and set(listed(two)) == {"", "a.jpg", "c.bmp"}, listed(two))
code, said = fka("join", os.path.join(top, "In.fka"), top)
check("not inside of a folder that goes in", code == 1 and not os.path.exists(os.path.join(top, "In.fka")), said)
code, said = fka("join", os.path.join(box, "Mix.fka"), os.path.join(top, "a.jpg.fka"), orig, os.path.join(top, "Day 2"))
got = back(os.path.join(box, "Mix.fka"))
check("files and folders, packed and not", code == 0 and {k.replace("Trip\\", "", 1) if k.startswith("Trip\\") else k: v for k, v in got.items()} ==
      {"a.jpg": want["a.jpg"], "Day 2\\a.jpg": want["Day 2\\a.jpg"], "Day 2\\c.bmp": want["Day 2\\c.bmp"], **{"originals\\" + k: v for k, v in want.items()}}, got)
check("what is there twice takes no space", os.path.getsize(os.path.join(box, "Mix.fka")) < separate * 1.002 + 12000, os.path.getsize(os.path.join(box, "Mix.fka")))

# -- a whole folder
code, said = fka("archive", "-o", box, "--convert", top)
file = os.path.join(box, "Trip.fka")
check("a folder with .fka files", code == 0 and back(file) == want, said[-3:])
code, said = fka("archive", "-o", box, "--convert", "--skip", top)
check("once more: it knows that nothing is new", code == 0 and words(said, "skip"), said)
code, said = fka("archive", "-o", os.path.join(WORK, "asis"), top)
check("without --convert they stay .fka files", code == 0 and back(os.path.join(WORK, "asis", "Trip.fka")) == before)
near = os.path.join(WORK, "Near")
os.makedirs(near)
for f in ("a.jpg", "b.png"):
    shutil.copy2(os.path.join(top, f + ".fka"), near), shutil.copy2(os.path.join(orig, f), near)
noisy(300, 200).save(os.path.join(near, "b.png"))  # another picture now
shutil.copy2(one, os.path.join(near, "All.fka"))
os.utime(os.path.join(near, "a.jpg"), (1500000000, 1500000000))
fka("archive", "-o", box, "--convert", near)
got = back(os.path.join(box, "Near.fka"))
check("the original next to it: one file. Another picture with that name, or an archive: both stay", got == {"a.jpg": want["a.jpg"], "b.png": sha(os.path.join(near, "b.png")), "b.png.fka": before["b.png.fka"], "All.fka": sha(one)}, got)

# -- into an archive
fka("add", two, "--convert", os.path.join(top, "b.png.fka"), os.path.join(top, "large.avi.fka"))
check("added as originals", back(two) == {"a.jpg": want["Day 2\\a.jpg"], "c.bmp": want["Day 2\\c.bmp"], "b.png": want["b.png"], "large.avi": want["large.avi"]}, listed(two))
state = sha(two)
code, said = fka("add", two, "--convert", os.path.join(top, "a.jpg.fka"))
check("a name that is there: asked, by the name of the original", code == 1 and "a.jpg" in str(said) and sha(two) == state, said)
fka("add", two, "--convert", "--replace", os.path.join(top, "a.jpg.fka"))
check("replaced", back(two)["a.jpg"] == want["a.jpg"])

# -- damage
for name in ("a.jpg.fka", "large.avi.fka"):
    p = os.path.join(WORK, "bad", name)
    d = open(os.path.join(top, name), "rb").read()
    write(p, d[:len(d) // 2] + bytes(300) + d[len(d) // 2 + 300:])
    code, said = fka("join", os.path.join(box, f"healed {name}"), p)
    check(f"{name}, a little damaged: put right on the way", code == 0 and back(os.path.join(box, f"healed {name}")) == {name[:-4]: want[name[:-4]]}, said)
    write(p, d[:len(d) // 4] + bytes(len(d) // 2) + d[len(d) // 4 * 3:])
    state = sorted(os.listdir(box))
    code, said = fka("join", os.path.join(box, "no.fka"), os.path.join(top, "b.png.fka"), p)
    check("much damaged: it is named, and there is no archive", code == 1 and name in words(said, "fail")[0][2] and sorted(os.listdir(box)) == state, said)
p = os.path.join(WORK, "bad", "b.png.fka")
d = bytearray(open(os.path.join(top, "b.png.fka"), "rb").read())
d[len(d) // 2] ^= 1
write(p, d)
code, said = fka("join", os.path.join(box, "no.fka"), p)
check("one wrong bit, no repair data: refused", code == 1 and "b.png.fka" in words(said, "fail")[0][2] and not os.path.exists(os.path.join(box, "no.fka")), said)
write(p, b"no fka at all" * 40)
state = sha(two)
code, said = fka("add", two, "--convert", p)
check("something else with that name: refused, nothing changed", code == 1 and "b.png.fka" in words(said, "fail")[0][2] and sha(two) == state, said)

# -- may the originals go?
def same(*a):
    code, said = fka("same", *a)
    return code, {l[1] for l in said if l[0] == "same"}, {l[1]: l[2] for l in said if l[0] == "stay"}, (words(said, "ok") + words(said, "keep") + words(said, "fail"))[-1]


state = tree(top), sha(one), sha(file)
code, yes, no, last = same(one, *packed)
check("the .fka files that an archive was made from: all may go", code == 0 and last[0] == "ok" and yes == set(packed) and not no, (yes, no, last))
code, yes, no, last = same(file, "--convert", top)
check("a folder: all of it may go", last[0] == "ok" and yes == set(packed) and not no, (yes, no, last))
code, yes, no, last = same(file, top)
check("the .fka files are not in it as such: they stay", last[0] == "keep" and not yes and no, (yes, no, last))
code, yes, no, last = same(os.path.join(box, "Near.fka"), "--convert", near)
check("an original that became one with its .fka: both may go", last[0] == "ok" and {os.path.join(near, "a.jpg"), os.path.join(near, "a.jpg.fka")} <= yes and len(yes) == 5, (yes, no, last))
plain_ = os.path.join(WORK, "Plain")
os.makedirs(os.path.join(plain_, "empty"))
noisy(500, 400).save(os.path.join(plain_, "x.jpg"), quality=90)
write(os.path.join(plain_, "y.txt"), b"abc " * 800)
write(os.path.join(plain_, "big.avi"), bytes(r.randrange(40) for _ in range(1 << 20)) * 66)
fka("archive", "-o", box, plain_)
p = os.path.join(box, "Plain.fka")
check("a folder with other files", same(p, plain_)[3][0] == "ok")
write(os.path.join(plain_, "new.txt"), b"new")
code, yes, no, last = same(p, plain_)
check("a new file: it is named, and stays", last[0] == "keep" and list(no) == [os.path.join(plain_, "new.txt")] and "not in the archive" in no[os.path.join(plain_, "new.txt")] and len(yes) == 3, (yes, no))
os.unlink(os.path.join(plain_, "new.txt"))
s_ = os.stat(os.path.join(plain_, "y.txt"))
write(os.path.join(plain_, "y.txt"), b"abd " + b"abc " * 799)
os.utime(os.path.join(plain_, "y.txt"), ns=(s_.st_atime_ns, s_.st_mtime_ns))
code, yes, no, last = same(p, plain_)
check("one other letter, with the same size and date: seen", last[0] == "keep" and list(no) == [os.path.join(plain_, "y.txt")], (yes, no))
write(os.path.join(plain_, "y.txt"), b"abc " * 800)
d = bytearray(open(p, "rb").read())
d[len(d) // 2] ^= 1
bad = os.path.join(WORK, "Plain.fka")
write(bad, d)
code, yes, no, last = same(bad, plain_)
check("one wrong bit in the archive: nothing may go, though it can be repaired", code == 1 and last[0] == "fail" and "damaged" in last[2] and not yes, (yes, no, last))
check("nothing was changed by looking", (tree(top), sha(one), sha(file)) == state)

# -- the same by contents, wherever they are; and what the window asks for
def anywhere(*a):
    code, said = fka("same", "--anywhere", *a)
    return code, {l[1] for l in said if l[0] == "same"}, {l[1]: l[2] for l in said if l[0] == "stay"}, (words(said, "ok") + words(said, "keep") + words(said, "fail"))[-1]


p = os.path.join(box, "Plain.fka")
far = os.path.join(WORK, "far", "other name.jpg")
os.makedirs(os.path.dirname(far))
shutil.copy2(os.path.join(plain_, "x.jpg"), far)
code, yes, no, last = anywhere(p, far, os.path.join(plain_, "y.txt"))
check("under another name in another folder: in the archive", last[0] == "ok" and yes == {far, os.path.join(plain_, "y.txt")} and not no, (yes, no, last))
fka("pack", far)
code, yes, no, last = anywhere(p, far + ".fka", os.path.join(WORK, "new", "none.txt"), one)
check("a single .fka counts as its original; others stay", yes == {far + ".fka"} and len(no) == 2 and last[0] == "keep", (yes, no, last))
code, yes, no, last = anywhere(bad, far)
check("a damaged archive proves nothing", last[0] in ("ok", "fail") and (last[0] == "fail") == (not yes), (yes, no, last))
raw = open(p, "rb").read()
at = next(int(k) for k in (len(raw) // 5,))
index = [l.split("\t", 5) for l in subprocess.run([EXE, "index", p], capture_output=True, encoding="utf-8").stdout.splitlines()]
check("index: checksums and dates of the originals", all(sha(os.path.join(plain_, e[5])) == e[4] and int(os.stat(os.path.join(plain_, e[5])).st_mtime) == int(e[3]) for e in index if e[0] == "file" and e[5] != "y.txt") and len(index) == 5, index)
r_ = subprocess.run([EXE, "pictures", p], input=b"x.jpg\ny.txt\nnone.jpg\n", capture_output=True).stdout
got_ = {}
while r_:
    head, _, r_ = r_.partition(b"\n")
    n, name = head.split(b"\t")
    got_[name] = r_[:max(0, int(n))]
    r_ = r_[max(0, int(n)):]
check("pictures: those that were asked for", got_[b"x.jpg"] == open(os.path.join(plain_, "x.jpg"), "rb").read() and got_[b"none.jpg"] == b"" and set(got_) == {b"x.jpg", b"y.txt", b"none.jpg"}, {k: len(v) for k, v in got_.items()})
done()
