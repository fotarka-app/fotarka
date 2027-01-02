"""Files that come into an archive of a folder, or go from it. The archive from before must never be at risk."""
import random, subprocess, threading, time
from common import *

r = random.Random(5)
top = os.path.join(WORK, "Film.dra")


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def facts(top):
    return {os.path.relpath(p, top): (None if os.path.isdir(p) else sha(p), os.stat(p).st_mtime_ns) for a, ds, fs in os.walk(top) for p in [a] + [os.path.join(a, f) for f in fs]}


words = lambda said, kind: [l for l in said if l and l[0] == kind]
write(os.path.join(top, "project.drp"), r.randbytes(60000))
write(os.path.join(top, "Media", "notes.txt"), b"some words " * 4000)
write(os.path.join(top, "Media", "empty.txt"), b"")
write(os.path.join(top, "Media", "Sub", "a.txt"), b"deep " * 900)
noisy(1200, 800).save(os.path.join(top, "Media", "still.jpg"), quality=92)
shutil.copy2(os.path.join(top, "Media", "still.jpg"), os.path.join(top, "Media", "Sub", "same as still.jpg"))
noisy(900, 700, k=3).save(os.path.join(top, "Media", "title.png"))
large = bytes(r.randrange(40) for _ in range(1 << 20)) * 70  # more than 64 MB: goes from disk to disk
write(os.path.join(top, "Media", "large.bin"), large)
os.makedirs(os.path.join(top, "empty folder"))
box = os.path.join(WORK, "box")
file = os.path.join(box, "Film.dra.fka")
fka("archive", "-o", box, top)
first = sha(file)
backs = [0]


def back(p=file):
    """What comes out of the archive now."""
    backs[0] += 1
    to = os.path.join(WORK, f"back {backs[0]}")
    code, said = fka("unpack", "-o", to, p)
    got = facts(os.path.join(to, os.path.basename(p)[:-4])) if code == 0 else said
    shutil.rmtree(to, ignore_errors=True)
    return got


def clean():
    """Only the archive stays."""
    [os.unlink(os.path.join(box, f)) for f in os.listdir(box) if f != "Film.dra.fka"]


# -- in
new = os.path.join(WORK, "new")
noisy(1000, 700, k=5).save(os.path.join(WORK, "more.jpg"), quality=90)
write(os.path.join(new, "Music", "song.wav"), b"RIFF" + bytes(k % 97 for k in range(500000)))
write(os.path.join(new, "read.txt"), b"hello " * 300)
os.makedirs(os.path.join(new, "nothing in it"))
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), new)
want = facts(top)
want["more.jpg"] = (sha(os.path.join(WORK, "more.jpg")), os.stat(os.path.join(WORK, "more.jpg")).st_mtime_ns)
want.update({os.path.normpath(os.path.join("new", k)): v for k, v in facts(new).items()})
check("a file and a folder come in", code == 0 and words(said, "ok"), said)
got = back()
check("all of it comes out, the old files too", got == want, [k for k in set(got) | set(want) if not isinstance(got, dict) or got.get(k) != want.get(k)])
old = os.path.join(box, "Film.dra (before).fka")
check("the archive from before is there, untouched", sorted(os.listdir(box)) == ["Film.dra (before).fka", "Film.dra.fka"] and sha(old) == first and words(said, "ok")[0][5] == old, os.listdir(box))
check("check: good, also the quick one", fka("check", file)[0] == 0 and fka("check", "--quick", file)[0] == 0)
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), "--into", "media/sub")
want[os.path.join("Media", "Sub", "more.jpg")] = want["more.jpg"]
check("into a folder of the archive, whatever its capitals", code == 0 and back() == want and "Film.dra (before 2).fka" in os.listdir(box), said)
n = os.path.getsize(file) - os.path.getsize(old)
check("what is there twice takes no space", os.path.getsize(file) < os.path.getsize(old) + os.path.getsize(os.path.join(WORK, "more.jpg")) + 60000, n)
clean()

# -- the same names
state = sha(file)
noisy(1000, 700, k=6).save(os.path.join(WORK, "more.jpg"), quality=90)
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), new)
check("names that are there: refused, and counted", code and words(said, "fail")[0][2].startswith("Some of these files are already in the archive (3)") and "more.jpg" in words(said, "fail")[0][2] and sha(file) == state and os.listdir(box) == ["Film.dra.fka"], said)
write(os.path.join(new, "later.txt"), b"later")
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), new, "--leave")
want[os.path.join("new", "later.txt")] = facts(new)["later.txt"]
check("--leave: only the others come in", code == 0 and back() == want, said)
clean()
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), "--replace")
want["more.jpg"] = (sha(os.path.join(WORK, "more.jpg")), os.stat(os.path.join(WORK, "more.jpg")).st_mtime_ns)
check("--replace: the new one takes its place", code == 0 and back() == want, said)
clean()
state = sha(file)
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), "--leave", "--skip")
check("nothing to add: nothing is written", words(said, "skip") and sha(file) == state and os.listdir(box) == ["Film.dra.fka"], said)
write(os.path.join(WORK, "Media"), b"a file with the name of a folder")
for what, args in (("a file where a folder is", [os.path.join(WORK, "Media"), "--replace"]), ("a folder that isn't in it", [os.path.join(WORK, "more.jpg"), "--into", "nowhere"]), ("the archive itself", [box]),
                   ("a file that isn't there", [os.path.join(WORK, "gone.txt")])):
    code, said = fka("add", file, *args)
    check(f"{what}: refused", code and words(said, "fail") and sha(file) == state and os.listdir(box) == ["Film.dra.fka"], said)

# -- out
code, said = fka("remove", file, "new", "media\\STILL.jpg", "empty folder")
want = {k: v for k, v in want.items() if k.split("\\")[0] not in ("new", "empty folder") and k != "Media\\still.jpg"}
check("a folder and a file go", code == 0 and back() == want, said)
check("the same picture in another folder stays", "Media\\Sub\\same as still.jpg" in want)
clean()
size = os.path.getsize(file)
fka("remove", file, "Media/large.bin"), fka("remove", file, "Media/title.png")
del want["Media\\large.bin"], want["Media\\title.png"]
check("their space is free again", os.path.getsize(file) < size - 200000 and back() == want, (size, os.path.getsize(file)))
clean()
state = sha(file)
for what, args in (("a name that isn't in it", ["nope.txt"]), ("everything", ["Media", "project.drp", "more.jpg"])):
    code, said = fka("remove", file, *args)
    check(f"{what}: refused", code and words(said, "fail") and sha(file) == state and os.listdir(box) == ["Film.dra.fka"], said)
code, said = fka("remove", os.path.join(WORK, "more.jpg"), "x")
check("no archive: refused", code and words(said, "fail"), said)
write(os.path.join(WORK, "large.bin"), large)
code, said = fka("add", file, os.path.join(WORK, "large.bin"), "--into", "Media")
want["Media\\large.bin"] = (sha(os.path.join(WORK, "large.bin")), os.stat(os.path.join(WORK, "large.bin")).st_mtime_ns)
check("a large file comes in", code == 0 and back() == want, said)
clean()
empty = os.path.join(WORK, "Bare")
os.makedirs(empty)
fka("archive", empty)
code, said = fka("add", empty + ".fka", os.path.join(WORK, "more.jpg"))
check("an archive with nothing in it can be filled", code == 0 and set(back(empty + ".fka")) == {".", "more.jpg"}, said)

# -- stopped, damaged, changed
good, whole = open(file, "rb").read(), sha(file)
bad = []
for wait in (.01, .05, .1, .2, .4, .7, 1, 1.5, 2, 3):
    p = subprocess.Popen([EXE, "add", file, "--lines", "--replace", os.path.join(WORK, "large.bin"), os.path.join(WORK, "more.jpg"), "--into", "Media"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
    time.sleep(wait)
    p.stdin.close()
    p.wait()
    left = sorted(os.listdir(box))
    if left != ["Film.dra.fka"] and left != ["Film.dra (before).fka", "Film.dra.fka"] or left[1:] and sha(os.path.join(box, left[0])) != whole or not left[1:] and sha(file) != whole:
        bad.append((wait, left))
    with open(file, "wb") as f:
        f.write(good)
    clean()
check("stopped at any moment: the old one or the new one, never half", not bad, bad)
bad = []
for wait in (.05, .3, .8, 1.5):  # as if the power went off
    p = subprocess.Popen([EXE, "add", file, "--replace", os.path.join(WORK, "large.bin"), "--into", "Media"], stdout=subprocess.DEVNULL)
    time.sleep(wait)
    p.kill(), p.wait()
    if whole not in [sha(os.path.join(box, f)) for f in os.listdir(box)]:
        bad.append((wait, os.listdir(box)))
    clean()
    with open(file, "wb") as f:
        f.write(good)
check("killed at any moment: the archive is whole", not bad, bad)
spoiled = bytearray(good)
at = len(good) // 3
spoiled[at:at + 2000] = bytes(b ^ 90 for b in spoiled[at:at + 2000])
write(file, spoiled)
code, said = fka("add", file, os.path.join(WORK, "more.jpg"), "--into", "Media/Sub", "--replace")
want["Media\\Sub\\more.jpg"] = want["more.jpg"]
got = back()
check("small damage is put right on the way", code == 0 and got == want, (said, [k for k in want if not isinstance(got, dict) or got.get(k) != want[k]]))
plain = os.path.join(WORK, "plain")
fka("archive", "--no-repair", "-o", plain, top)
q = os.path.join(plain, "Film.dra.fka")
d = bytearray(open(q, "rb").read())
d[len(d) // 2] ^= 1
write(q, d)
code, said = fka("add", q, os.path.join(WORK, "more.jpg"))
check("damage that can't be put right: said, and nothing is changed", code and "damaged" in str(said) and open(q, "rb").read() == d and os.listdir(plain) == ["Film.dra.fka"], said)
end = threading.Event()


def grow():
    k = 0
    while not end.is_set():
        write(os.path.join(new, "log.txt"), b"x" * k)
        k += 1
        time.sleep(.005)


state = sha(file)
clean()
w = threading.Thread(target=grow)
w.start()
time.sleep(.05)
code, said = fka("add", file, new, os.path.join(WORK, "large.bin"), "--replace")
end.set(), w.join()
check("a file that changes meanwhile: refused", code and words(said, "fail") and sha(file) == state and os.listdir(box) == ["Film.dra.fka"], said)
h = open(file, "rb")  # Python's files can't be renamed while they are open
code, said = fka("add", file, os.path.join(WORK, "more.jpg"))
h.close()
check("the archive is open in another program: said, and it is as it was", code and words(said, "fail") and sha(file) == state and os.listdir(box) == ["Film.dra.fka"], said)
os.rename(file, file[:-4] + " (before).fka")  # everything ended between the two new names
said = subprocess.run([EXE, "list", file], capture_output=True, text=True, encoding="utf-8")
code2, said2 = fka("check", file)
check("the archive only has its other name: that one is told", said.returncode and code2 and "now called" in said.stderr and "(before).fka" in str(said2), (said, said2))
os.rename(file[:-4] + " (before).fka", file)
older = os.environ.get("OLDER")
if older:
    p = subprocess.run([older, "unpack", "-o", os.path.join(WORK, "older"), file], capture_output=True)
    check("version 1.6 opens a changed archive", p.returncode == 0 and facts(os.path.join(WORK, "older", "Film.dra")) == want)
done()
