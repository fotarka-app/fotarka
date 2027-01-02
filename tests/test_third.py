"""What a third round of tests found: pauses that go on, damaged originals that are about to be removed, planned work that is gone."""
from window import *
import subprocess, threading
import jobs, plugin

p = os.path.join(WORK, "p")
os.makedirs(p)
q = lambda name: os.path.join(p, name)
answers = []
for m in (app_module.messagebox, tools.messagebox):
    m.askyesno = lambda title, text, **k: (asked.append(text), answers.pop(0) if answers else False)[1]
    m.showwarning = lambda title, text, **k: asked.append(text)

# -- damaged originals are named before they are removed
big = Image.linear_gradient("L").resize((900, 600)).convert("RGB")  # half of it gets smaller too
for name in ("good.png", "cut.png", "good.jpg", "cut.jpg"):
    big.save(q(name), quality=90, compress_level=1, **({"comment": b"made for a test " * 2000} if name.endswith("jpg") else {}))
for name in ("cut.png", "cut.jpg"):
    with open(q(name), "r+b") as f:
        f.truncate(os.path.getsize(q(name)) // 2)
app.add([p]), wait(lambda: not app.adding), press("Compress"), wait()
app.clear()  # what was said while packing is forgotten
app.add([p]), wait(lambda: not app.adding)
asked.clear(), app.begin("compare"), wait()
text = asked[0] if asked else ""
check("free up space names damaged originals", "2 of these originals look damaged" in text and "cut.png" in text and "cut.jpg" in text, asked)
check("and no good ones", "good." not in text, text)
check("the list says it too", all("damaged" in state(q(n)) for n in ("cut.png", "cut.jpg")) and not any("damaged" in state(q(n)) for n in ("good.png", "good.jpg")), [state(q(n)) for n in os.listdir(p) if q(n) in app.items])
check("No removes nothing", not moved, moved)
app.clear(), app.add([q("good.png"), q("good.jpg")]), asked.clear(), app.begin("compare"), wait()
check("good originals: no such words", asked and "damaged" not in asked[0], asked)
app.clear()
w = plugin.Plugin(EXE, "archive", [q("good.png"), q("cut.png")])
w.archive()
check("Lightroom: a damaged original stays", moved == [q("good.png")] and "damaged" in w.result[q("cut.png")], (moved, w.result))
moved.clear()
w = plugin.Plugin(EXE, "archive", [q("good.png"), q("good.jpg")])
real = w.follow


def away(what, *a, **k):  # the server with the packed files goes off right after the test
    yield from real(what, *a, **k)
    if what == "compare":
        os.rename(q("good.jpg.fka"), q("away.fka"))


w.follow = away
w.archive()
os.rename(q("away.fka"), q("good.jpg.fka"))
check("Lightroom: an original whose packed file is gone by then stays", moved == [q("good.png")] and not w.result[q("good.png")] and "still there" in w.result[q("good.jpg")], (moved, w.result))

# -- planned work that is gone
jobs.SCHEDULE = True  # it is switched off, but must still work when it comes back
job = dict(jobs.new("check"), folders=[p])
real = jobs.schtasks
jobs.schtasks = lambda *a: ""
check("all there: nothing to say", jobs.missing(job) == "", jobs.missing(job))
jobs.schtasks = lambda *a: "ERROR" if "/Query" in a else ""
check("the task is gone", "antivirus" in jobs.missing(job))
jobs.save([job])
s = tools.Schedule(root, app.set)
s.tree.selection_set(job["id"])
asked.clear(), s.now()
check("Run now says so", len(asked) == 1 and "can't be started" in asked[0], asked)
asked.clear(), wait(lambda: asked, 5)
check("the window says it by itself", len(asked) == 1 and "can't run" in asked[0], asked)
command = jobs.command
jobs.command, jobs.schtasks = (lambda: (q("gone.exe"), "")), (lambda *a: "")
asked.clear(), s.now()
check("the program is gone", len(asked) == 1 and "gone.exe is no longer there" in asked[0], asked)
jobs.save([])
jobs.command = command
made = []
jobs.schtasks = lambda *a: (made.append(a), "")[1]
e = tools.Edit(s, dict(job), True)
asked.clear(), e.apply()
check("a warning before the first plan", len(asked) == 1 and "antivirus" in asked[0] and not made and not jobs.load(), (asked, made))
answers[:] = [True]
asked.clear(), e.apply()
check("then it is planned", len(jobs.load()) == 1 and any("/Create" in a for a in made), made)
e = tools.Edit(s, dict(jobs.new("check"), folders=[p]), True)
jobs.schtasks = lambda *a: "ERROR" if "/Query" in a else ""
asked.clear(), e.apply()
check("a task that vanishes at once is not kept", len(asked) == 1 and len(jobs.load()) == 1, asked)
e.destroy()
b = tools.ttk.Button(s, command=lambda: 1 / 0)
s.focus_force(), root.update()
asked.clear(), s.after(1, b.invoke), wait(lambda: asked, 5)
check("an error is shown in the window where it happened", asked and "division" in asked[0], asked)
s.destroy()
jobs.schtasks = real

# -- scheduling is switched off: nothing is made in Windows, and what older versions made is removed there
import types
windows = {}


def tasks(args, **_):
    name = args[args.index("/TN") + 1]
    if "/Create" in args:
        windows[name] = open(args[args.index("/XML") + 1], encoding="utf-16").read()
    elif name not in windows:
        return types.SimpleNamespace(returncode=1, stdout="", stderr="ERROR: not found")
    elif "/Delete" in args:
        del windows[name]
    return types.SimpleNamespace(returncode=0, stdout=windows.get(name, ""), stderr="")


real, jobs.subprocess = jobs.subprocess, types.SimpleNamespace(run=tasks, SubprocessError=jobs.subprocess.SubprocessError)
mine, other, arw, gone = (dict(jobs.new("check"), id=k, folders=[p]) for k in ("mine", "other", "arw", "gone"))
arw["home"] = "ARW Packer"
jobs.schedule(mine)
jobs.command = lambda: (q("another & version.exe"), "")
jobs.schedule(other)
jobs.command = command
windows[f"{jobs.OLD_GROUP}\\arw"] = "<Task/>"
jobs.save([mine, other, arw, gone])
jobs.SCHEDULE = False
jobs.take_over()
names = lambda: sorted(n.split("\\")[-1] for n in windows)
check("tasks of ARW Packer are left alone", names() == ["arw", "mine", "other"], names())
check("only the task that starts this copy is removed in Windows", [j["id"] for j in jobs.switch_off()] == ["mine"] and names() == ["arw", "other"], names())
check("all of them stay in the list", [j["id"] for j in jobs.load()] == ["mine", "other", "arw", "gone"], jobs.load())
check("and this is said only once", jobs.switch_off() == [])
s = tools.Schedule(root, app.set)
check("the window has no times", s.title() == "Saved tasks" and s.tree.item("mine", "text") == jobs.KINDS["check"], s.tree.item("mine", "text"))
e = tools.Edit(s, dict(jobs.new("pack"), id="fresh", folders=[p]), True)
asked.clear(), e.apply()
check("a new task is only saved", not asked and "fresh" in [j["id"] for j in jobs.load()] and names() == ["arw", "other"], (asked, names()))
started = []
real_popen, tools.subprocess.Popen = tools.subprocess.Popen, lambda a, **_: started.append(a)
s.tree.selection_set("mine"), asked.clear(), s.now()
tools.subprocess.Popen = real_popen
check("Run now starts it", len(started) == 1 and started[0].endswith("--job mine") and "has started" in asked[0], (started, asked))
for n in ("arw", "other"):
    s.show(), s.tree.selection_set(n)
    answers[:] = [True]
    s.remove()
check("Remove also removes tasks of other copies in Windows", not windows and sorted(j["id"] for j in jobs.load()) == ["fresh", "gone", "mine"], (names(), jobs.load()))
s.destroy()
jobs.subprocess = real
jobs.save([])

# -- a pause in a large picture
def used(r):
    import ctypes
    t = [ctypes.c_uint64() for _ in range(4)]
    ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(int(r._handle)), *map(ctypes.byref, t))
    return (t[2].value + t[3].value) / 1e7


f = os.path.join(WORK, "large.png")
noisy(4000, 3000, 12).save(f, compress_level=1)
r = subprocess.Popen([EXE, "pack", "--lines", f], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")
r.stdout.readline(), r.stdout.readline()
time.sleep(.3)
r.stdin.write("pause\n"), r.stdin.flush()
time.sleep(1)
a = used(r)
time.sleep(1.5)
check("a large PNG stands still in a pause", r.poll() is None and used(r) - a < .3, (r.poll(), used(r) - a))
r.stdin.write("resume\n"), r.stdin.flush()
check("and is packed after it", any(l.startswith("ok") for l in iter(r.stdout.readline, "")) and fka("check", f + ".fka")[0] == 0)
r.stdin.close(), r.wait()

# -- a pause also stops large files that were begun
if FFMPEG:
    v = os.path.join(WORK, "v")
    os.makedirs(v)
    one = os.path.join(v, "1.mov")
    subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=25:d=6,noise=alls=12:allf=t", "-c:v", "prores_ks", "-profile:v", "3", one], check=True)
    size = os.path.getsize(one)

    def paused(mode, args, ending):
        """Reads the lines while it works: how far it is two moments after a pause, and what follows."""
        r = subprocess.Popen([EXE, mode, "--lines", *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")
        lines = []
        t = threading.Thread(target=lambda: lines.extend(iter(r.stdout.readline, "")), daemon=True)
        t.start()
        far = lambda: max([int(l.split("\t")[2]) for l in lines if l.startswith("part")] or [0])
        end = time.time() + 60
        while far() < size * .1 and r.poll() is None and time.time() < end:
            time.sleep(.01)
        r.stdin.write("pause\n"), r.stdin.flush()
        time.sleep(1.5)
        a, cpu = far(), used(r)
        time.sleep(2.5)
        b, cpu = far(), used(r) - cpu
        alive = r.poll() is None
        if ending == "resume":
            r.stdin.write("resume\n"), r.stdin.flush()
        else:
            r.stdin.close()
        began = time.time()
        r.wait(90)
        t.join(5)
        return a, b, cpu, alive, time.time() - began, lines

    a, b, cpu, alive, _, lines = paused("pack", [one], "resume")
    check(f"packing stands still in a pause ({100 * a // size}%)", alive and 0 < a == b < size and cpu < .3, (a, b, size, cpu))
    check("and goes on to the end", any(l.startswith("ok") for l in lines) and fka("check", one + ".fka")[0] == 0, lines[-3:])
    a, b, cpu, alive, _, lines = paused("unpack", ["-o", os.path.join(WORK, "out"), one + ".fka"], "resume")
    check(f"so does restoring ({100 * a // size}%)", alive and a == b < size and cpu < .3, (a, b, size, cpu))
    check("which is exact after it", sha(os.path.join(WORK, "out", "1.mov")) == sha(one))
    os.unlink(one + ".fka")
    a, b, cpu, alive, spent, lines = paused("pack", [one], "stop")
    check("stopping in a pause ends it at once", alive and spent < 3 and not any(l.startswith("ok") for l in lines), (spent, lines[-3:]))
    check("and leaves nothing behind", os.listdir(v) == ["1.mov"], os.listdir(v))
else:
    print("no ffmpeg: the videos are left out")

root.destroy()
done()
