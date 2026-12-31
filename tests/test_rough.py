"""Rough treatment: wrong commands, killed programs, leftovers, damaged settings, windows that save at the same moment, servers that don't answer."""
from window import *
import json, random, threading
import backup, folders, jobs

d = os.path.join(WORK, "r")
os.makedirs(d)
photo = os.path.join(d, "photo.jpg")
noisy(500, 400).save(photo, quality=92)
other = os.path.join(d, "other.jpg")
noisy(300, 200, k=1).save(other, quality=90)
before = sha(photo), sha(other)


def said(*args):
    r = subprocess.run([EXE, *args], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace")
    return r.returncode, r.stdout + r.stderr


# -- commands that would destroy something
for mode in ("preview", "watch"):
    r = said(mode, photo, photo)
    check(f"{mode} never writes over its own source", r[0] == 1 and "already exists" in r[1] and sha(photo) == before[0], r)
    r = said(mode, photo, other)
    check(f"{mode} never writes over another file", r[0] == 1 and sha(other) == before[1], r)
r = said("preview", photo, os.path.join(WORK, "new.jpg"))
check("preview still makes a new picture", r[0] == 0 and os.path.getsize(os.path.join(WORK, "new.jpg")) > 100, r)
trace = os.path.join(WORK, "t.trace")
said("watch", photo, trace)
first = os.path.exists(trace) and os.path.getsize(trace)
said("watch", other, trace)
check("a recording may be made again under its name", first and os.path.getsize(trace) not in (0, first), first)

# -- commands with mistakes
r = said("pack", "--replcae", photo)
check("an unknown option is refused", r[0] == 2 and "Unknown option" in r[1] and not os.path.exists(photo + ".fka"), r)
r = said("pack", photo, "-o")
check("an option without its value too", r[0] == 2 and not os.path.exists(photo + ".fka"), r)
r = said("pack", "--threads", "many", photo)
check("and a number that is none", r[0] == 2 and "number" in r[1] and not os.path.exists(photo + ".fka"), r)
odd = os.path.join(d, "-odd.jpg")
shutil.copy(other, odd)
r = subprocess.run([EXE, "pack", "-odd.jpg"], cwd=d, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8")
check("a file whose name begins with - is packed", r.returncode == 0 and os.path.exists(odd + ".fka"), r.stdout + r.stderr)
r = said("repair", other)
check("repairing something else says what it is", r[0] == 1 and "not a .fka file" in r[1] and sha(other) == before[1], r)

# -- what a killed run has left
fresh, old, strange = photo + ".fka.999999991.tmp", photo + ".fka.999999992.tmp", photo + ".fka.backup.tmp"
beside = other + ".fka.999999993.tmp"
for p in (fresh, old, strange, beside):
    with open(p, "wb") as f:
        f.write(b"unfinished")
for p in (old, strange, beside):
    os.utime(p, (time.time() - 3 * 86400,) * 2)
r = said("pack", photo)
check("an old leftover for the same file is removed", r[0] == 0 and not os.path.exists(old), r)
check("a new one, one of another file, and other names stay", all(map(os.path.exists, (fresh, strange, beside))))

# killed at any moment: under its final name there is a whole file or none
many = os.path.join(WORK, "many")
os.makedirs(many)
for n in range(12):
    noisy(700, 500, k=n).save(os.path.join(many, f"{n}.jpg"), quality=93)
sums = {n: sha(os.path.join(many, n)) for n in os.listdir(many)}
wrong, whole = [], 0
for k in range(10):
    out = os.path.join(WORK, f"out{k}")
    p = subprocess.Popen([EXE, "pack", "-o", out, many], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
    time.sleep(.05 + .06 * k)
    p.kill(), p.wait()
    done_ = [os.path.join(a, f) for a, _, fs in os.walk(out) for f in fs if f.endswith(".fka")]
    whole += len(done_)
    if done_ and said("check", *done_)[0]:
        wrong.append(k)
check(f"killed 10 times: all {whole} finished files are whole", not wrong and whole, wrong)
check("and the photos are as they were", sums == {n: sha(os.path.join(many, n)) for n in os.listdir(many)})

# -- our own settings
F = os.path.join(options.FOLDER, "x.json")
errors = []


def many_writes(k):
    try:
        for n in range(40):
            options.write(F, json.dumps([k] * 3000))
    except Exception as e:
        errors.append(repr(e))


workers = [threading.Thread(target=many_writes, args=(k,)) for k in range(6)]
[t.start() for t in workers]
broken = 0
while any(t.is_alive() for t in workers):
    try:
        with open(F, encoding="utf-8") as f:
            broken += len(set(json.load(f))) != 1
    except OSError:
        pass
    except ValueError:
        broken += 1
check("written by six at once, and read meanwhile: always a whole file", not errors and not broken, (errors[:2], broken))
check("and nothing is left over", not [n for n in os.listdir(options.FOLDER) if n.endswith(".tmp")])
jobs.save([])


def one_more(k):
    for n in range(10):
        with options.alone("jobs"):
            jobs.save(jobs.load() + [dict(jobs.new("check"), id=f"{k}_{n}")])


workers = [threading.Thread(target=one_more, args=(k,)) for k in range(4)]
[t.start() for t in workers], [t.join() for t in workers]
check("four that add to one list at once: nothing is lost", len(jobs.load()) == 40, len(jobs.load()))
for module, name in ((jobs, "scheduled tasks"), (backup, "backups")):
    for text in ('[{"id": 5}]', '{"a": 1}', "[1, 2]", "null", '[{"id": "a", "kind": "unknown", "folders": 7}]', '[{"id": "a"', "\x00\x01"):
        with open(module.FILE, "w", encoding="utf-8") as f:
            f.write(text)
        try:
            r = module.load()
        except Exception as e:
            r = repr(e)
        if r != []:
            check(f"damaged list of {name}: {text!r}", False, r)
    check(f"a damaged list of {name} counts as empty, and is kept", os.path.exists(module.FILE + ".bad"))
good = dict(options.DEFAULTS, threads="5", list_size="48", out="C:\\two  spaces\\é", viewer="off")
options.save(good)
r = options.load(app_module.OPENER)
check("options come back as they were", (r["threads"], r["list_size"], r["out"]) == ("5", "48", "C:\\two  spaces\\é"), r)
dice = random.Random(7)
with open(options.FILE, "rb") as f:
    text = f.read()
try:
    for k in range(300):
        b = bytearray(text)
        for _ in range(dice.randrange(1, 9)):
            b[dice.randrange(len(b))] = dice.randrange(256)
        with open(options.FILE, "wb") as f:
            f.write(b[:dice.randrange(len(b))] if k % 3 == 0 else b)
        v = options.load(app_module.OPENER)
        options.count(v["threads"]), options.pack_choices(v)
        if any(options.DEFAULTS[n].isdecimal() and not v[n].isdecimal() for n in v):
            raise ValueError([(n, v[n]) for n in v if options.DEFAULTS[n].isdecimal() and not v[n].isdecimal()])
    check("300 damaged settings files are read without trouble", True)
except Exception as e:
    check("300 damaged settings files are read without trouble", False, repr(e))

# -- unfinished work that can't be read
for n, text in enumerate(('{"mode": "pack"}', "[]", "7", '{"mode": "pack", "files": [["a"]], "folder": ""}', '{"mode": "pack", "files": [[1, 2]], "folder": "", "later": 5}')):
    with open(os.path.join(options.FOLDER, f"job_99999{n}.json"), "w") as f:
        f.write(text)
try:
    app.unfinished_work()
    check("damaged notes of unfinished work are passed over", not [n for n in os.listdir(options.FOLDER) if n.startswith("job_99999")])
except Exception as e:
    check("damaged notes of unfinished work are passed over", False, repr(e))

# -- the engine ends by itself, or is killed
trouble = []
root.report_callback_exception = lambda *e: trouble.append(e[1])
app.clear(), app.add([many]), root.update()
press("Compress")
while app.proc and not app.active:
    root.update()
app.proc.kill(), app.proc.wait()
app.stop()
check("Stop at the moment the engine has ended", wait(lambda: not app.proc, 20) and not trouble, trouble)
check("the window can go on after that", str(button("Compress")["state"]) == "normal", app.status.get())
press("Compress"), wait()
check("and packs all the rest", all(state(os.path.join(many, n)).startswith(("already", "Compressed")) for n in sums), [state(os.path.join(many, n)) for n in sums])

# -- a server that doesn't answer
real = os.path.isdir
os.path.isdir = lambda p: time.sleep(4) or False if "server" in str(p) else real(p)
app.set["last"] = "\\\\server\\photos"
t = time.time()
check("a server that is off doesn't hold up the window", app.last_folder() is None and time.time() - t < 2.5, time.time() - t)
os.path.isdir = real
w = tools.Window(root, "Test", "300x200")
w.later(lambda: 1 / 0, lambda r: None)
wait(lambda: trouble, 5)
check("work in the background that fails is told", len(trouble) == 1 and isinstance(trouble[0], ZeroDivisionError), trouble)
w.destroy()
# -- characters in names that some programs take for the end of a line
import catalogue
odd = os.path.join(WORK, "names")
os.makedirs(odd)
for n, c in enumerate("\u2028\u2029\x85"):
    noisy(500, 400, k=n).save(os.path.join(odd, f"a{c}b.jpg"), quality=90)
fka("archive", "-o", WORK, odd)
r = catalogue.look(EXE, odd + ".fka")
check("names with line characters stay whole in the list of an archive", sorted(l[5] for l in r if l[0] == "file") == sorted(os.listdir(odd)), r)
app.clear(), app.add([odd]), root.update()
press("Compress"), wait()
check("and such photos are packed", all(os.path.exists(os.path.join(odd, f"a{c}b.jpg.fka")) for c in "\u2028\u2029\x85"), ([state(p) for p in app.items], os.listdir(odd)))

# -- hardly any threads: nobody may wait for a place that is only free afterwards
few = os.path.join(WORK, "few")
os.makedirs(few)
for k in range(12):
    with open(os.path.join(few, f"{k}.txt"), "w") as f:
        f.write(" ".join(str(n * n % (k + 77)) for n in range(4000)))
    noisy(90, 60, k=k).save(os.path.join(few, f"{k}.jpg"))
for n in ("1", "2", "3"):
    try:
        r = subprocess.run([EXE, "archive", "-o", os.path.join(WORK, "few" + n), few, "--threads", n], capture_output=True, timeout=60).returncode
    except subprocess.TimeoutExpired:
        r = "it stands still"
    check(f"an archive is made with {n} thread(s)", r == 0, r)

# -- planned work with an engine that breaks down, and photos that disappear meanwhile
import jobs
task = os.path.join(WORK, "task")
os.makedirs(task)
for k in range(3):
    noisy(200, 150, k=k).save(os.path.join(task, f"{k}.jpg"))
    os.utime(os.path.join(task, f"{k}.jpg"), (time.time() - 9000,) * 2)
real_time, jobs.time.time = jobs.time.time, lambda: real_time() + 9000
run = jobs.Run(EXE, dict(id="t", kind="compress", folders=[task], out="", copy=""))
run.pack = lambda *a, files=None: iter([["keep", os.path.join(task, "gone.jpg"), "?"], ["ok", files[1][0], "10", "5", "0.1", files[1][0] + ".fka"]])
try:
    r = run.compress()
except Exception as e:
    r = repr(e)
check("a photo that disappears doesn't end planned work", r.startswith("1 new file(s)"), r)
jobs.time.time = real_time
run = jobs.Run(sys.executable, dict(id="t", kind="check", folders=[task], full=0, repair=0))
run.values = dict(run.values, threads="0")
r = run.check()
check("an engine that breaks down is reported", len(run.problems) == 1 and "stopped before" in run.problems[0], (r, run.problems))
with options.alone("jobs"):
    jobs.save([dict(id="z", kind="check", folders=[task], full=0, repair=0, when="day", at="03:00")])
real_write, options.write = options.write, lambda *a, **k: (_ for _ in ()).throw(OSError(28, "no space"))
try:
    r = jobs.run(EXE, "z")
except Exception as e:
    r = repr(e)
options.write = real_write
check("problems are shown even when the report can't be saved", isinstance(r, tuple) and "report" in str(r[1]), r)
with options.alone("jobs"):
    jobs.save([])

# -- dates that Windows can store but not show, and damaged statistics
odd = os.path.join(WORK, "dates")
os.makedirs(odd)
for k, when in enumerate((-11644473599, -86400, 253402300799, 568971820800)):
    noisy(300, 200, k=k).save(os.path.join(odd, f"{k}.jpg"), quality=90)
    os.utime(os.path.join(odd, f"{k}.jpg"), (when, when))
fka("pack", "-o", os.path.join(WORK, "dated"), odd), fka("unpack", "-o", os.path.join(WORK, "undated"), os.path.join(WORK, "dated"))
here = lambda d: sorted((f, os.stat(os.path.join(a, f)).st_mtime_ns) for a, _, fs in os.walk(d) for f in fs)
check("very old and very late dates come back exactly", here(odd) == here(os.path.join(WORK, "undated")) and len(here(odd)) == 4)
with open(tools.HISTORY, "a", encoding="utf-8") as f:
    f.write("".join(f"{t}\t{b}\t5\t1.0\tC\tC:\\x{t}.arw\n" for t, b in ((99999999999999999, 10), (-5, 10), (1700000000, "9" * 400), ("\u0661", 10))))
s = tools.Statistics(root)
s.more = [os.path.join(WORK, "dated")]
s.show()
end = time.time() + 5
while time.time() < end and not s.all:
    root.update()
check("the statistics show them, and leave damaged lines out", len([x for x in s.all if "dated" in x[5]]) == 4 and "saved" in s.big["text"], (s.big["text"], s.all[:3]))
s.destroy()

# -- what stayed behind in the temporary folder
import tempfile
real_temp, tempfile.tempdir = tempfile.gettempdir(), os.path.join(WORK, "temp")
os.makedirs(tempfile.tempdir)
for f in ("fotarka_abcd1_23.txt", "fotarka_estimate_12", "fotarka_watch_abcdefgh", "Fotarka abcdefgh", "fotarka_mine.txt", "fotarka_test_abcdefgh", "fotarka_abcdefgh.txt.arw", "fotarka_newnewne.txt"):
    p = os.path.join(tempfile.tempdir, f)
    if "." in f:
        open(p, "w").close()
    else:
        os.makedirs(p)
        open(os.path.join(p, "x"), "w").close()
    if "new" not in f:
        os.utime(p, (time.time() - 3 * 86400,) * 2)
options.tidy()
check("only our own old temporary files are cleared away", sorted(os.listdir(tempfile.tempdir)) == ["Fotarka abcdefgh", "fotarka_abcdefgh.txt.arw", "fotarka_mine.txt", "fotarka_newnewne.txt", "fotarka_test_abcdefgh"], os.listdir(tempfile.tempdir))
tempfile.tempdir = real_temp

# -- right-click: a list that stayed behind is not continued, and many calls at once become one list
opener = next((p for p in (app_module.OPENER, os.path.join(BIN, "_internal", "fotarka-open.exe")) if os.path.exists(p)), "")
if opener:
    place = os.path.join(WORK, "menu")
    os.makedirs(place)
    with open(os.path.join(place, "fotarka_menu_pack.txt"), "w") as f:
        f.write("C:\\left\\behind.arw\n")
    env = dict(os.environ, TEMP=place, TMP=place, FOTARKA_TEST="1")
    each = [subprocess.Popen([opener, "--menu", "pack", f"C:\\new\\{k}.arw"], env=env) for k in range(12)]
    for p in each:
        p.wait()
    got = sorted(l for f in os.listdir(place) for l in open(os.path.join(place, f)).read().split("\n") if l)
    check("a right-click works on the selected files only", got == sorted(f"C:\\new\\{k}.arw" for k in range(12)) and "fotarka_menu_pack.txt" not in os.listdir(place), (got, os.listdir(place)))

# -- work that is stopped says nothing about the files: they are not damaged
big = os.path.join(WORK, "stopped", "big.png")
os.makedirs(os.path.dirname(big))
noisy(2600, 1800).save(big, compress_level=1)
fka("pack", "-o", os.path.join(WORK, "stopped", "out"), big)
said_of_it, stopped = [], 0
for n in range(16):
    p = subprocess.Popen([EXE, "check", os.path.join(WORK, "stopped", "out"), "--lines"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")
    time.sleep(.04 * n)
    p.stdin.close()
    text = p.stdout.read()
    p.wait()
    said_of_it += [l for l in text.split("\n") if l.startswith("fail")]
    stopped += "\nok\t" not in "\n" + text
check("a check that is stopped doesn't call a good file damaged", not said_of_it and stopped, (stopped, said_of_it[:2]))

# -- names that end with a space or a dot: Windows leaves that out, and would open the file with the shorter name
top = "\\\\?\\" + os.path.join(WORK, "ends")
twins = {"a.txt": b"one" * 200, "a.txt ": b"TWO" * 200, "x\\f.txt": b"1" * 50, "x \\f.txt": b"2" * 50, "x.\\f.txt": b"3" * 50, "x.\\last.": b"4", "nul": b"6", "sub\\con.txt": b"7", "Fotarka cache\\f.txt": b"5"}
for name, data in twins.items():
    os.makedirs(os.path.dirname(os.path.join(top, "in", name)), exist_ok=True)
    with open(os.path.join(top, "in", name), "wb") as f:
        f.write(data)


def found(folder):
    out = {}
    for d, _, files in os.walk(os.path.join(top, folder)):
        for f in files:
            with open(os.path.join(d, f), "rb") as g:
                out[os.path.join(d, f)[len(os.path.join(top, folder)) + 1:]] = g.read()
    return out


w = os.path.join(WORK, "ends")
r = said("archive", "-o", os.path.join(w, "arc"), os.path.join(w, "in"))
z = os.path.join(w, "arc", "in.fka")
s = said("same", z, os.path.join(w, "in"))
u = said("unpack", "-o", os.path.join(w, "back"), z)
check("an archive keeps files whose names end with a space or a dot", (r[0], s[0], u[0]) == (0, 0, 0) and found("back\\in") == twins, (r, s, u, found("back\\in")))
with open(os.path.join(top, "in", "a.txt "), "r+b") as f:
    f.write(b"X")
s = said("same", z, os.path.join(w, "in"))
check("and notices when one of them has changed", s[0] == 1 and "a.txt \tit was changed" in s[1], s)
with open(os.path.join(top, "in", "a.txt "), "r+b") as f:
    f.write(b"T")
u = said("unpack", "-o", os.path.join(w, "some"), "--only", "x.", "--only", "a.txt ", "--only", "Fotarka cache", z)
check("one of them alone comes back too", u[0] == 0 and found("some\\in") == {k: v for k, v in twins.items() if k[0] in "xaF" and not k.startswith(("x\\", "x \\")) and k != "a.txt"}, (u, found("some\\in")))
b = {**backup.new(), "here": os.path.join(w, "in"), "there": os.path.join(w, "copy"), "all": 1}
os.makedirs(b["there"])
heard = []
job = backup.Work(EXE, b, lambda *e: heard.append(e))
job.begin("back_up")
job.join(60)
kept = {k: v for k, v in twins.items() if not k.startswith("Fotarka cache")}  # restored copies are left out
check("a backup keeps them too", found("copy") == kept, (heard[-1:], found("copy")))
with open(os.path.join(top, "copy", "a.txt "), "wb") as f:
    f.write(b"bad" * 200)
heard.clear()
job = backup.Work(EXE, b, lambda *e: heard.append(e))
job.begin("compare", True)
job.join(60)
look = heard[-1][-1]
check("and finds the one that is different", [d[0] for d in look.different] == ["a.txt "], vars(look) if look else heard)
sub = os.path.join(top, "photos", "sub ")
os.makedirs(sub)
os.makedirs(sub[:-1])
shutil.copy(photo, os.path.join(sub, "p.jpg"))
shutil.copy(other, os.path.join(sub[:-1], "p.jpg"))
r = said("pack", "-o", os.path.join(w, "packed"), os.path.join(w, "photos"))
check("packing names the folder that can't be opened, and does the rest", r[0] == 1 and r[1].count("\nok\t") == 1 and "Rename it first" in r[1], r)
seen = []
check("so do the windows", sum(len(f) for _, _, f in options.walk(os.path.join(w, "photos"), seen.append)) == 1 and len(seen) == 1, seen)
shutil.rmtree(top)

# -- names that begin with a dash
os.makedirs(os.path.join(WORK, "dash", "D"))
for name in ("-one.txt", "two.txt", "--low"):
    with open(os.path.join(WORK, "dash", "D", name), "w") as f:
        f.write(name)
z = os.path.join(WORK, "dash", "D.fka")
said("archive", os.path.join(WORK, "dash", "D"))
r = [said("remove", z, "-one.txt"), said("remove", z, "--", "-one.txt"), said("remove", z, ".\\--low")]
check("names that begin with a dash can be given after --", [x[0] for x in r] == [2, 0, 0] and [l.split("\t")[-1] for l in said("list", z)[1].split("\n") if l.startswith("file")] == ["two.txt"], (r, said("list", z)))

# -- several programs change one archive at the same moment: what was reported as done may not get lost
rng, lost, went = random.Random(4), [], 0
for turn in range(25):
    d = os.path.join(WORK, f"same moment {turn}")
    os.makedirs(os.path.join(d, "F"))
    for k in range(3):
        with open(os.path.join(d, "F", f"{k}.txt"), "wb") as f:
            f.write(rng.randbytes(300))
    z = os.path.join(d, "F.fka")
    fka("archive", "--no-repair", "-o", d, os.path.join(d, "F"))
    run, want = [], {"0.txt", "1.txt", "2.txt"}
    for k in range(6):
        new = os.path.join(d, f"new {k}.txt")
        with open(new, "wb") as f:
            f.write(rng.randbytes(300))
        run.append((new, subprocess.Popen([EXE, *(("protect", z) if k % 2 else ("add", "--no-repair", z, new))], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)))
        time.sleep(rng.random() * .012)
    for k, (new, p) in enumerate(run):
        if p.wait() == 0:
            went += 1
            want |= {os.path.basename(new)} if k % 2 == 0 else set()
    there = {l[3] for l in fka("list", z)[1] if l[0] == "file"}
    if there != want or fka("check", z)[0]:
        lost.append((want - there, there - want))
check("changes of one archive at the same moment: none that was reported gets lost", not lost and went >= 25, (went, lost))

# -- a closed window doesn't stay in memory: with its pictures it is more than 2 MB, and Windows has a limit for such things
import weakref
from options import Options
d = os.path.join(WORK, "remains")
os.makedirs(os.path.join(d, "F"))
for k in range(5):
    noisy(200, 150, k=k).save(os.path.join(d, "F", f"{k}.jpg"))
fka("archive", "-o", d, os.path.join(d, "F"))
for name, make in dict(archive=lambda: folders.Contents(root, EXE, app.set, os.path.join(d, "F.fka")), options=lambda: Options(root, app.set, app_module.OPENER, lambda: None), backup=lambda: backup.Backups(root, EXE)).items():
    w = make()
    wait(lambda: False, .5)
    alive = weakref.ref(w)
    w.destroy()
    del w
    wait(lambda: alive() is None, 60)  # (Options looks for graphics cards in the background)
    check(f"a closed window is really gone: {name}", alive() is None)

# -- a very long list, and its order
app.clear(), root.update()
for k in range(30000):
    app.insert(f"C:\\nowhere\\{k}.jpg", f"{k}.jpg", (k * 7919) % 30011)
began = time.time()
app.sort("before"), root.update()
spent = time.time() - began
rows = app.tree.get_children()
check("30,000 files are in order at once", spent < 5 and [app.items[f"C:\\nowhere\\{k}.jpg"][0] for k in sorted(range(30000), key=lambda k: (k * 7919) % 30011)] == list(rows), f"{spent:.1f}s")
app.sort("before"), app.sort("before"), app.clear(), root.update()

check("the photos are still as they were", (sha(photo), sha(other)) == before)
done()
