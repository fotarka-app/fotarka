"""The engine on Linux and macOS, with what only exists there: names, rights, dates and links. Needs nothing but Python.
FKA: the program (otherwise source/engine/target/release/fka)."""
import hashlib, os, random, shutil, signal, stat, subprocess, sys, tempfile, time

if sys.platform == "win32":
    print("this is for Linux and macOS"), print("0 passed, 0 failed"), sys.exit()
FKA = os.environ.get("FKA") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "source", "engine", "target", "release", "fka")
WORK = tempfile.mkdtemp(prefix="fotarka_test_")
os.environ["FOTARKA_SETTINGS"] = os.path.join(WORK, "settings")
good = bad = 0
r = random.Random(3)


def check(name, ok, more=""):
    global good, bad
    good, bad = good + bool(ok), bad + (not ok)
    print("PASS  " if ok else "FAIL  ", name, "" if ok else repr(more)[:600], flush=True)


def fka(*a):
    p = subprocess.run([FKA, *a], capture_output=True, stdin=subprocess.DEVNULL)
    return p.returncode, [l.split("\t") for l in p.stdout.decode("utf-8", "replace").splitlines()]


def sha(f):
    with open(f, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def write(f, d, date=None, mode=None):
    os.makedirs(os.path.dirname(f), exist_ok=True)
    with open(f, "wb") as g:
        g.write(d)
    if mode is not None:
        os.chmod(f, mode)
    if date:
        os.utime(f, ns=(date, date))


def text(n, k=0):
    return b"".join(b"%d, %d, something that repeats\n" % (j * k, j % 17) for j in range(n))


def picture(w, h, k=0):
    """Uncompressed, as .ppm."""
    return b"P6\n%d %d\n255\n" % (w, h) + bytes(min(255, max(0, x * (c + 1) // 6 + y // 5 + k + r.randrange(9))) for y in range(h) for x in range(w) for c in range(3))


def tree(d):
    """Everything in a folder: what it is, its checksum, and its date as exact as an archive keeps it."""
    return {os.path.relpath(os.path.join(a, n), d): ("folder" if os.path.isdir(os.path.join(a, n)) else sha(os.path.join(a, n)), os.stat(os.path.join(a, n)).st_mtime_ns // 100) for a, ds, fs in os.walk(d) for n in ds + fs}


p = lambda *n: os.path.join(WORK, *n)
MAC = sys.platform == "darwin"
write(p("Case"), b"")
CASE = not os.path.exists(p("case"))  # do two names that only differ in capital letters fit in one folder? Not on most Macs
os.remove(p("Case"))
DATE = 1_500_000_000_123_456_700

# -- single files
write(p("one", "a.ppm"), picture(300, 200), DATE)
write(p("one", "B", "a.ppm"), picture(320, 200, 9), DATE - 10 ** 16)
if CASE:
    write(p("one", "b", "a.ppm"), picture(320, 210, 30), DATE)
write(p("one", "odd: \\ name?*. .ppm"), picture(200, 200, 5), DATE)
write(p("one", "nul.ppm"), picture(200, 210, 5), DATE)
if not MAC:  # there, every name is UTF-8
    write(os.path.join(os.fsencode(p("one")), b"not \xff utf-8.ppm").decode("utf-8", "surrogateescape"), picture(210, 210, 7), DATE)
os.symlink(p("one", "a.ppm"), p("one", "link.ppm"))
before = tree(p("one"))
code, said = fka("pack", "-o", p("out"), p("one"))
packed = tree(p("out"))
check("all files are packed, with names that Windows can't have", code == 0 and sum(k.endswith(".fka") for k in packed) == 4 + CASE + (not MAC), (code, said))
CASE and check("two folders that only differ in capital letters stay two", {os.path.join("one", "B", "a.ppm.fka"), os.path.join("one", "b", "a.ppm.fka")} <= set(packed), list(packed))
check("the packed file has the date of the original", packed[os.path.join("one", "a.ppm.fka")][1] == DATE // 100)
code, said = fka("unpack", "-o", p("back"), p("out"))
back = tree(p("back", "out"))
files = {os.path.join("one", k): v for k, v in before.items() if v[0] != "folder" and "link" not in k}
check("they are restored exactly, with their dates", code == 0 and {k: v for k, v in back.items() if v[0] != "folder"} == files, back)
check("the originals are as they were", before == tree(p("one")))
code, said = fka("pack", "-o", p("out"), p("one", "a.ppm"))
write(p("out", "b.ppm.fka"), b"mine")
write(p("b.ppm"), picture(300, 220, 1))
code, said = fka("pack", "-o", p("out"), p("b.ppm"))
with open(p("out", "b.ppm.fka"), "rb") as f:
    check("a file that is there is never replaced", f.read() == b"mine" and not any(l[0] == "ok" for l in said), said)
long = "ä" * 120 + ".ppm"  # 244 bytes (macOS counts units of UTF-16 instead, so there they are all short): there is room for ".fka", but not for the name of an unfinished file
write(p("long", long), picture(200, 200, 2))
code, said = fka("pack", p("long", long))
check("a long name", code == 0 and os.path.exists(p("long", long + ".fka")), said)
long = ("x" * 249 if MAC else "ä" * 124) + ".ppm"
write(p("long", long), picture(200, 200, 2))
code, said = fka("pack", p("long", long))
check("one that is too long is explained", code == 1 and "too long" in str(said) and "bytes" in str(said), (code, said))
check("nothing unfinished is left", not [f for a, _, fs in os.walk(WORK) for f in fs if f.endswith(".tmp")])

# -- rights
if os.geteuid():
    os.makedirs(p("shut"))
    os.chmod(p("shut"), 0o555)
    code, said = fka("pack", "-o", p("shut"), p("b.ppm"))
    check("a folder without the right to write", code == 1 and "ermission" in str(said), said)
    code, said = fka("pack", "-o", "/media/nobody/NOT THERE/Archive", p("b.ppm"))
    check("the same for a disk that isn't connected", code == 1 and "can't be reached" in str(said), said)
    code, said = fka("pack", "-o", p("new", "er"), p("b.ppm"))
    check("a new folder is made", code == 0 and os.path.exists(p("new", "er", "b.ppm.fka")), said)
    os.chmod(p("shut"), 0o755)
    write(p("secret.ppm"), picture(200, 200), mode=0)
    code, said = fka("pack", p("secret.ppm"))
    check("a file without the right to read", code == 1 and "ermission" in str(said), said)
    os.chmod(p("secret.ppm"), 0o644)

# -- a folder in one file
F = p("trip")
write(p(F, "text.txt"), text(50_000, 3), DATE)
write(p(F, "picture.ppm"), picture(400, 300), DATE + 5_000_000_100)
write(p(F, "twice.ppm"), picture(10, 10) + b"", DATE)
shutil.copy2(p(F, "picture.ppm"), p(F, "Übung 漢字 🎞.ppm"))
write(p(F, ".hidden"), b"h" * 50)
write(p(F, "nothing"), b"")
write(p(F, "sub", "deeper", "locked.txt"), text(2000), DATE, 0o444)
write(p(F, "sub", "before 1970.txt"), text(100), -5 * 10 ** 17)
write(p(F, "sub", "name with a space at the end "), text(100), DATE)
write(p(F, "sub", "script.sh"), b"#!/bin/sh\n" * 30, DATE, 0o755)
os.makedirs(p(F, "empty", "too"))
os.utime(p(F, "empty"), ns=(DATE, DATE))
before = tree(F)
code, said = fka("archive", "-o", p("arch"), F)
Z = p("arch", "trip.fka")
check("a folder becomes an archive", code == 0 and os.path.exists(Z), said)
code, said = fka("unpack", "-o", p("arch back"), Z)
after = tree(p("arch back", "trip"))
check("everything comes back, with all dates", code == 0 and after == before, {k: (before.get(k), after.get(k)) for k in {*before, *after} if before.get(k) != after.get(k)})
mode = lambda f: stat.S_IMODE(os.stat(p("arch back", "trip", f)).st_mode)
check("what was read-only is read-only again, and nothing else is", mode("sub/deeper/locked.txt") & 0o222 == 0 and mode("text.txt") & 0o200 and mode("sub") & 0o200, [oct(mode(f)) for f in ("sub/deeper/locked.txt", "text.txt", "sub")])
code, said = fka("list", Z)
check("the list has the names with /", any("sub/deeper/locked.txt" in x for l in said for x in l), said[:5])
code, said = fka("unpack", "-o", p("some"), "--only", "sub/deeper", Z)
check("only one folder of it", code == 0 and [k for k, v in tree(p("some")).items() if v[0] != "folder"] == ["trip/sub/deeper/locked.txt"], (said, list(tree(p("some")))))
code, said = fka("add", "--into", "sub", Z, p("b.ppm"))
code2, said2 = fka("remove", Z, "sub/deeper")
inside = {l for s in fka("list", Z)[1] for l in s}
check("files are added and deleted", code == code2 == 0 and "sub/b.ppm" in inside and "sub/deeper/locked.txt" not in inside, (said[-2:], said2[-2:], inside))
check("the changed archive is whole", fka("check", Z)[0] == 0)
for name, what in (("a:b.txt", "a name with :"), ("a\\b.txt", "a name with \\"), (b"\xff.txt".decode("utf-8", "surrogateescape"), "a name that is not UTF-8")):
    if MAC and "UTF-8" in what:
        continue
    d = p("bad")
    write(p(d, "fine.txt"), text(100)), write(p(d, name), text(100))
    code, said = fka("archive", "-o", p("no"), d)
    check(f"{what} can't be in an archive, and that is said", code == 1 and "can't be kept" in str(said) and not os.path.exists(p("no", "bad.fka")), said)
    shutil.rmtree(d)
if CASE:
    write(p("case", "A.txt"), text(100)), write(p("case", "a.txt"), text(200))
    code, said = fka("archive", "-o", p("no"), p("case"))
    check("two names that Windows takes for the same", code == 1 and "capital letters" in str(said), said)
    code, said = fka("join", p("no.fka"), p("case", "A.txt"), p("case", "a.txt"))
    check("the same for selected files: none is left out in silence", code == 1 and "capital letters" in str(said) and not os.path.exists(p("no.fka")), said)
    write(p("up", "X", "1.txt"), text(300)), write(p("up", "x", "2.txt"), text(400))
    code, said = fka("join", p("no.fka"), p("up", "X", "1.txt"), p("up", "x", "2.txt"))
    check("nor are files in two such folders mixed", code == 1 and not os.path.exists(p("no.fka")), said)

# -- a letter with an accent can be written in two ways, which macOS takes for the same name
one, two = "\u00e9t\u00e9.txt", "e\u0301te\u0301.txt"
write(p("way 1", one), text(100)), write(p("way 2", two), text(200))
code, said = fka("join", p("ways.fka"), p("way 1", one), p("way 2", two))
if code == 0:
    code, said = fka("unpack", "-o", p("ways"), p("ways.fka"))
    got = sorted(v[0] for v in tree(p("ways")).values() if v[0] != "folder")
    want = sorted([sha(p("way 1", one)), sha(p("way 2", two))])
    check("two ways to write one name: both files come back, or it is said that they don't", got == want or code == 1 and "fail" in str(said), (code, said, len(got)))
else:
    check("two ways to write one name: that is said", "fail" in str(said), said)
if MAC:
    made = lambda f: os.stat(f).st_birthtime
    write(p("born", "a.ppm"), picture(300, 200), DATE)
    subprocess.run(["SetFile", "-d", "03/04/2011 05:06:07", p("born", "a.ppm")])
    fka("pack", "-o", p("born 2"), p("born", "a.ppm")), fka("archive", "-o", p("born 2"), p("born"))
    fka("unpack", "-o", p("born 3"), p("born 2", "born.fka"))
    check("the day on which a file was made is kept", made(p("born", "a.ppm")) == made(p("born 2", "a.ppm.fka")) == made(p("born 3", "born", "a.ppm")) < 1.4e9, [made(p(*f)) for f in (("born", "a.ppm"), ("born 2", "a.ppm.fka"), ("born 3", "born", "a.ppm"))])
os.makedirs(p("linked")), write(p("linked", "a.txt"), text(50)), os.symlink("/etc", p("linked", "etc"))
code, said = fka("archive", "-o", p("no"), p("linked"))
check("a link is refused", code == 1 and "link" in str(said), said)
if hasattr(os, "mkfifo"):
    os.makedirs(p("pipe")), os.mkfifo(p("pipe", "fifo"))
    q = subprocess.Popen([FKA, "pack", p("pipe", "fifo")], stdout=subprocess.PIPE)
    wait = [q.poll() is None and time.sleep(.1) for _ in range(50)]
    check("the same when it is given by itself", q.poll() == 1), q.kill()
    try:
        q = subprocess.run([FKA, "archive", "-o", p("no"), p("pipe")], capture_output=True, stdin=subprocess.DEVNULL, timeout=10)
        check("something that is no file is refused, and nobody waits for it", q.returncode == 1, q.stdout)
    except subprocess.TimeoutExpired:
        check("something that is no file is refused, and nobody waits for it", False, "it waits")

# -- several programs at once, and one that is killed
write(p("busy.fka"), b"")
os.remove(p("busy.fka"))
fka("join", p("busy.fka"), p("b.ppm"))
for k in range(6):
    write(p("more", f"{k}.txt"), text(3000, k))
all = [subprocess.Popen([FKA, "add", p("busy.fka"), p("more", f"{k}.txt")], stdout=subprocess.PIPE) for k in range(6)]
done = [(q.communicate(), q.returncode)[1] for q in all]
inside = {x for l in fka("list", p("busy.fka"))[1] for x in l}
there = sum(f"{k}.txt" in inside for k in range(6))
check("six programs change one archive: it stays whole, and none says it worked when it did not", fka("check", p("busy.fka"))[0] == 0 and there == sum(c == 0 for c in done) >= 1, (there, done))
os.makedirs(p("large"))
for k in range(40):
    write(p("large", f"{k}.ppm"), picture(500, 300, k))
q = subprocess.Popen([FKA, "pack", "-o", p("killed"), p("large")], stdout=subprocess.DEVNULL)
time.sleep(.25)
q.send_signal(signal.SIGKILL), q.wait()
whole = [k for k in tree(p("killed")) if k.endswith(".fka")] if os.path.exists(p("killed")) else []
check("killed: what has its final name is whole", not whole or fka("check", p("killed"))[0] == 0, whole)
code, said = fka("pack", "-o", p("killed"), p("large"))
check("and the next run does the others", sum(k.endswith(".fka") for k in tree(p("killed"))) == 40 and fka("check", p("killed"))[0] == 0, (code, len(whole)))

for k in range(60):
    write(p("large", f"{k}.ppm"), picture(500, 300, k + 50))
for name, args in (("pack", ("pack", "-o", p("stopped"), p("large"))), ("archive", ("archive", "-o", p("stopped 2"), p("large")))):
    q = subprocess.Popen([FKA, *args], stdout=subprocess.DEVNULL)
    time.sleep(.3)
    running = q.poll() is None
    q.send_signal(signal.SIGINT)
    t = time.time()
    q.wait(30)
    left = tree(p("stopped" if name == "pack" else "stopped 2")) if os.path.exists(p("stopped" if name == "pack" else "stopped 2")) else {}
    check(f"Ctrl+C while it works ({name}): it ends soon, and leaves nothing unfinished", running and time.time() - t < 5 and q.returncode == 130 and not [k for k in left if k.endswith(".tmp")], (running, time.time() - t, q.returncode, list(left)[-3:]))
if MAC:
    # -- a USB disk and a memory card, as images
    place = tempfile.mkdtemp(prefix="fotarka_disks_", dir="/tmp")  # not WORK: that may be on an image itself
    for kind in ("ExFAT", "MS-DOS FAT32"):
        disk, image = os.path.join(place, kind[:2]), os.path.join(place, kind[:2] + ".dmg")
        os.makedirs(disk)
        q = subprocess.run(["hdiutil", "create", "-size", "300m", "-fs", kind, "-volname", "TEST", image], capture_output=True, text=True)
        q = q.returncode and q or subprocess.run(["hdiutil", "attach", "-nobrowse", "-mountpoint", disk, image], capture_output=True, text=True)
        if q.returncode:
            check(f"{kind}: the disk is there", False, q.stderr)
            continue
        d = lambda *n: os.path.join(disk, *n)
        try:
            shutil.copytree(p("large"), d("photos"))
            first = {k: v[0] for k, v in tree(d("photos")).items() if "._" not in k}
            code, said = fka("pack", d("photos"))
            check(f"{kind}: photos are packed next to the originals", code == 0 and sum(k.endswith(".ppm.fka") and "._" not in k for k in tree(d("photos"))) == len(first), said[-3:])
            code, said = fka("archive", "-o", d("arch"), d("photos"))
            check(f"{kind}: a folder becomes an archive", code == 0 and fka("check", d("arch", "photos.fka"))[0] == 0, said[-3:])
            code, said = fka("unpack", "-o", d("back"), d("arch", "photos.fka"))
            back = {k: v[0] for k, v in tree(d("back", "photos")).items() if not k.endswith(".fka") and "._" not in k}
            check(f"{kind}: and comes back exactly", code == 0 and back == first, said[-3:])
            write(d("mine", "0.ppm.fka"), b"mine")
            code, said = fka("pack", "-o", d("mine"), p("large", "0.ppm"))
            with open(d("mine", "0.ppm.fka"), "rb") as f:
                check(f"{kind}: a file that is there is never replaced", f.read() == b"mine", said)
            check(f"{kind}: nothing unfinished is left", not [f for a, _, fs in os.walk(disk) for f in fs if f.endswith(".tmp")])
            with open(d("full"), "wb") as f:
                f.write(bytes(max(0, shutil.disk_usage(disk).free - 3_000_000)))
            code, said = fka("archive", "-o", d("too much"), p("large"))
            check(f"{kind}: too little space is said, and nothing unfinished is left", code == 1 and "space" in str(said) and not any("photos" not in a and f.endswith((".tmp", "large.fka")) for a, _, fs in os.walk(d("too much")) for f in fs), (code, said[-3:]))
        finally:
            subprocess.run(["hdiutil", "detach", "-force", disk], capture_output=True)
    shutil.rmtree(place, ignore_errors=True)
shutil.rmtree(WORK, ignore_errors=True)
print(f"{good} passed, {bad} failed")
sys.exit(bad > 0)
