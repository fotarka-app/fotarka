"""Everything on a server: photos, archives and packed files on a Windows network path, also with very long names. This computer is the server, where Windows allows that."""
import os, sys, tempfile
home = tempfile.mkdtemp(prefix="fotarka_network_")
NET = "\\\\localhost\\" + home[0] + "$" + home[2:]
if os.name != "nt" or not os.path.isdir(NET):
    print("0 passed, 0 failed (this computer can't be a server for itself)")
    sys.exit()
tempfile.tempdir = NET
from window import *
import backup, folders, progress, search, threading
long = backup.long
folders.messagebox.askyesno = lambda title, text, **k: (asked.append(text), True)[1]
idle = lambda w: lambda: not w.busy
facts = lambda top: {os.path.relpath(os.path.join(a, n), long(top)): (sha(os.path.join(a, n)), os.stat(os.path.join(a, n)).st_mtime_ns) if n in fs else None for a, ds, fs in os.walk(long(top)) for n in ds + fs}
check("the work is on a network path", WORK.startswith("\\\\localhost\\"), WORK)

deep = os.path.join(WORK, "photos", *["a folder with quite a long name %d" % k for k in range(8)])
os.makedirs(long(deep))
for k, f in enumerate(("one.jpg", "two.png", "three.arw")):
    p = os.path.join(WORK, f)
    camera(p, 640, 400) if f.endswith("arw") else noisy(800, 600, k=k).save(p)
    backup.shutil.move(p, long(os.path.join(deep, f)))
check("their names are longer than 260 letters", len(os.path.join(deep, "one.jpg")) > 260)
before = facts(os.path.join(WORK, "photos"))

# -- single files
app.folder.set("")
app.add([os.path.join(WORK, "photos")])
wait(lambda: not app.adding)
press("Compress"), wait()
now = facts(os.path.join(WORK, "photos"))
check("all are packed, next to the originals", len(app.items) == 3 and sum(p.endswith(".fka") for p in now) == 3 and {p: v for p, v in now.items() if v and not p.endswith(".fka")} == {p: v for p, v in before.items() if v}, sorted(now))
app.folder.set(os.path.join(WORK, "back"))
app.clear(), app.add([p for a, _, fs in os.walk(long(deep)) for f in fs if f.endswith(".fka") for p in [progress.bare(os.path.join(a, f))]])
wait(lambda: not app.adding)
press("Restore"), wait()
have = {os.path.basename(p): v for p, v in facts(os.path.join(WORK, "back")).items() if v}
check("and restored exactly", have == {os.path.basename(p): v for p, v in before.items() if v}, (have, [e for e in seen if e[0] == "fail"]))
app.clear(), app.add([os.path.join(WORK, "photos")])
wait(lambda: not app.adding)
ANSWER["value"] = True
asked.clear(), app.begin("compare"), wait(lambda: not app.proc and asked, 30)
check("free up space: nothing is moved, and the reason is the right one", not moved and any("without a Recycle Bin" in a and "3 file(s)" in a for a in asked) and not any("not packed yet" in a for a in asked), (moved, asked))

# -- an archive of a folder
top, file = os.path.join(WORK, "photos"), os.path.join(WORK, "out", "photos.fka")
[os.unlink(os.path.join(long(deep), f)) for f in os.listdir(long(deep)) if f.endswith(".fka")]
before = facts(top)
w = folders.Make(root, EXE, app.set, top, os.path.join(WORK, "out"))
w.start(), wait(idle(w))
made = [f for f in os.listdir(os.path.join(WORK, "out"))]
check("an archive of the folder", len(made) == 1 and "Done, and checked" in w.status.get(), (made, w.status.get()))
file = os.path.join(WORK, "out", made[0])
w.close()
c = folders.Contents(root, EXE, app.set, file)
wait(idle(c))
check("its contents are all there", set(c.rows) == set(before), set(c.rows) ^ set(before))
back = os.path.join(WORK, "all back")
os.makedirs(back)
folders.filedialog.askdirectory = lambda **k: back
c.everything(), wait(idle(c))
check("and come back exactly, with their long names", facts(os.path.join(back, "photos")) == before, c.status.get())
c.destroy()

# -- a backup
here, there = os.path.join(WORK, "photos"), os.path.join(WORK, "server")
os.makedirs(there)
for n in (0, 1, 511, 513, 70001):
    with open(os.path.join(here, f"n{n}.bin"), "wb") as f:
        f.write(os.urandom(n))
h = [backup.copy(os.path.join(a, f), os.path.join(there, os.path.relpath(progress.bare(a), here), f), threading.Event()) for a, _, fs in os.walk(long(here)) for f in fs]
check("copies to a server, of every size", {k: v for k, v in facts(there).items() if v} == {k: v for k, v in facts(here).items() if v} and len(h) == 8, len(h))
shutil.rmtree(long(WORK), ignore_errors=True), shutil.rmtree(home, ignore_errors=True)
done()
