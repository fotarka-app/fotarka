"""What only the Linux version of the window does: Trash, locks, the dialogs of the desktop, opening with a double-click, rights, and where windows open.

Needs a desktop. The Trash, the dialogs and the programs that open files are replaced: nothing of the user is touched."""
import os, sys, tempfile
if os.name == "nt":
    print("0 passed, 0 failed")
    sys.exit()
base = os.path.expanduser("~/.cache/fotarka-tests")
os.makedirs(base, exist_ok=True)
tempfile.tempdir = os.environ["TMPDIR"] = base
OWN = tempfile.mkdtemp(prefix="own_")
tools_ = os.path.join(OWN, "bin")
os.makedirs(tools_)
os.environ["XDG_DATA_HOME"], os.environ["XDG_CACHE_HOME"] = os.path.join(OWN, "data"), os.path.join(OWN, "cache")
os.environ["PATH"] = tools_ + ":" + os.environ["PATH"]
for name in ("xdg-open", "zenity", "gdbus"):
    with open(os.path.join(tools_, name), "w") as f:
        f.write(f'#!/bin/sh\nfor a in "$@"; do printf "%s\\n" "$a"; done >> "{OWN}/{name}.said"\n[ -f "{OWN}/{name}.answer" ] && cat "{OWN}/{name}.answer"\n[ -f "{OWN}/{name}.code" ] && exit $(cat "{OWN}/{name}.code")\nexit 0\n')
    os.chmod(f.name, 0o755)
import shutil, subprocess, threading, time
from window import *
import backup, catalogue, folders, jobs, linux, linux_dnd, search, small, system
from tkinter import filedialog

real_recycle = linux.recycle
W = lambda *n: os.path.join(WORK, *n)
os.environ["FKA_TEST"] = "1"


def said(name, clear=True):
    p = os.path.join(OWN, name + ".said")
    try:
        with open(p) as f:
            return f.read().splitlines()
    except OSError:
        return []
    finally:
        if clear and os.path.exists(p):
            os.unlink(p)


def answer(name, text, code=0):
    for end, t in ((".answer", text), (".code", str(code))):
        with open(os.path.join(OWN, name + end), "w") as f:
            f.write(t)


def write(path, data=b"x"):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
    return path


def read(path):
    with open(path, "rb") as f:
        return f.read()


# -- a name is never taken from another file
a, b = write(W("n", "a"), b"A"), write(W("n", "b"), b"B")
for how in ("in one step", "on a disk that can't do it in one step"):
    keep = linux._c
    if how != "in one step":
        linux._c = object()
    try:
        linux.rename_new(a, b)
        stopped = False
    except FileExistsError as e:
        stopped = bool(e.strerror)
    check(f"rename {how}: an existing file stays", stopped and read(a) == b"A" and read(b) == b"B")
    linux.rename_new(a, a + "2")
    check(f"rename {how}: works when the name is free", read(a + "2") == b"A" and not os.path.exists(a))
    os.symlink("nowhere", W("n", "link"))
    try:
        linux.rename_new(a + "2", W("n", "link"))
        stopped = False
    except FileExistsError:
        stopped = True
    check(f"rename {how}: nor is a link replaced that leads nowhere", stopped and os.path.islink(W("n", "link")))
    os.unlink(W("n", "link"))
    os.mkdir(W("n", "d")), write(W("n", "e", "x"))
    try:
        linux.rename_new(W("n", "e"), W("n", "d"))
        stopped = False
    except FileExistsError:
        stopped = True
    check(f"rename {how}: nor an empty folder", stopped and os.path.exists(W("n", "e", "x")))
    shutil.rmtree(W("n", "d")), shutil.rmtree(W("n", "e"))
    linux.rename_new(a + "2", a)
    linux._c = keep

# -- reading from the disk itself
for n in (0, 1, 4095, 4096, 4097, 5 << 20, (8 << 20) + 13):
    p = write(W("direct"), os.urandom(n))
    if b"".join(backup.unbuffered(p)) != read(p):
        check(f"read from the disk itself: {n} bytes", False)
check("read from the disk itself: the same bytes, whatever the size", True)
m = write(f"/dev/shm/fotarka_{os.getpid()}", os.urandom(100001))
check("also where that isn't possible", b"".join(backup.unbuffered(m)) == read(m))
os.unlink(m)

# -- the Trash
t = [write(W("trash", n), n.encode()) for n in ("one.jpg", "-two.jpg", "été n°3.jpg", "%41 & 'x'.jpg")]
check("here is a Trash", tools.has_bin(t[0]) and tools.has_bin(W("trash")))
check("not for files in the memory", not tools.has_bin("/dev/shm/x"))
check("nor for the files of the system", not tools.has_bin("/proc/cpuinfo"))
gone = real_recycle(t)
there = os.path.join(OWN, "data", "Trash", "files")
check("moved to the Trash, whatever their names", gone == t and not any(map(os.path.exists, t)) and sorted(read(os.path.join(there, f)).decode() for f in os.listdir(there)) == sorted(map(os.path.basename, t)), (gone, os.path.isdir(there) and os.listdir(there)))
p = write(W("locked", "a.jpg"))
os.chmod(W("locked"), 0o500)
check("a file that can't be moved stays, and isn't counted", real_recycle([p]) == [] and os.path.exists(p))
os.chmod(W("locked"), 0o700)
mounts, linux._mounts = linux._mounts, lambda: {"/": "ext4", os.path.realpath(WORK): "cifs"}
check("a server has no Trash", not tools.has_bin(W("trash")) and real_recycle([p]) == [] and os.path.exists(p))
linux._mounts = mounts

# -- drives
check("a stick, a disk and a server are known by their place", [system.drive(x) for x in ("/media/me/STICK/a/b", "/run/media/me/My disk/c", "/mnt/nas/x", "/home/me/a", "/run/user/1000/gvfs/smb-share:server=a,share=b/c")]
      == ["/media/me/STICK", "/run/media/me/My disk", "/mnt/nas", "", "/run/user/1000/gvfs/smb-share:server=a,share=b"])
check("one that is not connected", not system.connected("/media/nobody/NOT THERE") and system.connected("") and app_module.look_at("/media/nobody/NOT THERE/Photos") == "away")
check("a folder that can be made, one that is there, and no right to write", [app_module.look_at(x, True) for x in (W("new", "er"), W("trash"))] == ["new", "there"] and "ermission" in app_module.look_at("/usr", True), app_module.look_at("/usr", True))
check("and no trace of trying", os.listdir(W("trash")) == [])
a = catalogue.Archive(dict(path="/media/nobody/NOT THERE/Trip.fka", size=1, time=1, label="", serial="", read=1), "")
b = catalogue.Archive(dict(path=W("gone.fka"), size=1, time=1, label="", serial="", read=1), "")
catalogue.find([a, b])
check("an archive on a disk that isn't connected, and one that is gone", (a.state, b.state) == ("away", "gone") and "/media/nobody/NOT THERE" in a.place(), (a.state, b.state, a.place()))
check("both folders on one drive are noticed", backup.one_drive(dict(here=W("trash"), there=W("new", "er"))) and not backup.one_drive(dict(here=WORK, there="/dev/shm")))

for n in ("same/in", "same/in2"):
    os.makedirs(W(n))
inside = [backup.wrong(dict(here=W(h), there=W(t))) for h, t in (("same", "same/in"), ("same/in", "same"), ("same", "same/new/er"), ("same", "same"))]
check("a folder and its backup can't be in each other, but beside each other", all(inside) and not backup.wrong(dict(here=W("same/in"), there=W("same/in2"))), inside)
stat = os.stat
os.stat = lambda p, *a, **k: stat(p.replace("SAME", "same") if isinstance(p, str) else p, *a, **k)  # a disk that doesn't tell capitals apart
check("also when the disk doesn't tell capitals apart", backup.wrong(dict(here=W("same"), there=W("SAME/in"))) and backup.wrong(dict(here=W("SAME"), there=W("same"))) and not backup.wrong(dict(here=W("same/in"), there=W("SAME/in2"))))
os.stat = stat

# -- one at a time
order = []


def other():
    with options.alone("jobs"):
        order.append("other")


with options.alone("jobs"):
    th = threading.Thread(target=other)
    th.start()
    time.sleep(.3)
    order.append("first")
th.join()
check("two windows don't save the same list at once", order == ["first", "other"], order)
code = f"import sys; sys.path.insert(0, {SOURCE!r}); import linux; print(linux.slot()); sys.stdout.flush(); sys.stdin.read()"
ps = [subprocess.Popen([sys.executable, "-c", code], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) for _ in range(2)]
n = []
for p in ps:
    n.append(int(p.stdout.readline()))
check("small windows stand beside each other", len(set(n)) == 2, n)
for p in ps:
    p.communicate("")
check("this program is not one of our windows, and a dead one isn't either", not linux.alive(1) and not linux.alive(4194303))
may = subprocess.run(["systemd-inhibit", "--what=sleep:idle", "true"], capture_output=True).returncode == 0  # not when signed in from another computer
with linux.awake("test"):
    time.sleep(.3)
    r = subprocess.run(["systemd-inhibit", "--list"], capture_output=True, text=True).stdout
check("no sleep during a backup, and after it again", not may or "Fotarka" in r and "Fotarka" not in subprocess.run(["systemd-inhibit", "--list"], capture_output=True, text=True).stdout, r)

# -- where it looks, and what it says
check("the engine and the window keep their settings in the same place", "FOTARKA_SETTINGS" in os.environ and linux.settings().endswith("/fotarka"))
words = [app.menu.entrycget(k, "label") for k in range(app.menu.index("end") + 1) if app.menu.type(k) == "command"]
check("no menu entries for what only Windows has", len(words) > 15 and not [w for w in words if "Lightroom" in w or "Windows" in w or "right-click" in w], words)


def texts(w):
    out = []
    for c in w.winfo_children():
        if not c.winfo_manager() and not isinstance(c, (tk.Toplevel, tk.Menu)):  # not shown
            continue
        for k in ("text", "label"):
            try:
                out.append(str(c.cget(k)))
            except tk.TclError:
                pass
        out += texts(c)
    return out


w = tk.Toplevel(root)
check("the desktop knows whose windows these are", root.winfo_class() == w.winfo_class() == "Fotarka", (root.winfo_class(), w.winfo_class()))
w.destroy()
import first
checks = dict(options=lambda: options.Options(root, app.set, "x", lambda: None), first=lambda: first.First(root, SOURCE, EXE, app.set, "x", lambda: None), statistics=lambda: tools.Statistics(root), cache=lambda: tools.Cache(root, EXE),
              backup=lambda: backup.Backups(root, EXE), tasks=lambda: tools.Schedule(root, app.set), archive=lambda: folders.Make(root, EXE, app.set), search=lambda: search.Search(root, EXE, app.set), known=lambda: search.Known(root, EXE, app.set), twice=lambda: search.Twice(root, EXE, app.set))
root.geometry("1300x640+300+200")
wait(lambda: False, .4)
for name, make in checks.items():
    w = make()
    wait(lambda: False, .4)
    bad = [x for x in texts(w) if "Windows" in x or "Recycle" in x or "Explorer" in x or "fka.exe" in x]
    check(f"{name}: no words about Windows", not bad, bad)
    x, y = w.winfo_rootx() + w.winfo_width() / 2, w.winfo_rooty() + w.winfo_height() / 2
    if root.winfo_screenwidth() < 1700 or root.winfo_screenheight() < 1000:  # the main window of this test doesn't fit, so the others make way
        sx, sy, sw, sh = w.winfo_rootx(), w.winfo_rooty(), root.winfo_screenwidth(), root.winfo_screenheight()
        check(f"{name}: all of it is on the screen", sx >= 0 and sy >= 0 and sx + w.winfo_width() <= sw and sy + w.winfo_height() <= sh, (w.geometry(), sw, sh))
        w.destroy()
        continue
    check(f"{name}: opens over the main window", abs(x - root.winfo_rootx() - root.winfo_width() / 2) < 60 and root.winfo_rooty() - 300 < y < root.winfo_rooty() + root.winfo_height(), (w.geometry(), root.geometry()))
    w.destroy()

# -- the dialogs of the desktop
p = write(W("pick", "a 1.JPG")), write(W("pick", "b|2.jpg"))
answer("zenity", "\n".join(p) + "\n")
got = filedialog.askopenfilenames(title="Pick", initialdir=W("pick"), filetypes=[("Photos", "*.jpg *.arw"), ("Packed", ("*.fka",))])
s = said("zenity")
check("several files are chosen", got == p, got)
check("capitals count as the same, and all files can be shown", "--file-filter=Photos | *.jpg *.JPG *.arw *.ARW" in s and "--file-filter=All files | *" in s and "--multiple" in s and f"--filename={W('pick')}/" in s, s)
answer("zenity", W("pick") + "\n")
check("a folder is chosen", filedialog.askdirectory() == W("pick") and "--directory" in said("zenity"))
answer("zenity", "", 1)
check("cancelled: as Tk says it", filedialog.askdirectory() == "" and filedialog.askopenfilenames() == () and filedialog.askopenfilename() == "")
o = options.Options(root, app.set, "x", lambda: None)
answer("zenity", W("pick") + "\n")
filedialog.askdirectory(parent=o)
check("the window that asked keeps the clicks afterwards", o.grab_current() is o)
o.destroy()
said("zenity")
system.show_file(W("pick", "a 1.JPG"))
wait(lambda: said("xdg-open", False), 5)
s = said("gdbus")
check("show in folder: the file itself, or else its folder", any("a%201.JPG" in x for x in s) and said("xdg-open") == [W("pick")], s)

# -- rights, links and odd names
photos = W("Photos")
for k in range(3):
    os.makedirs(photos, exist_ok=True)
    noisy(300, 200, k=k).save(os.path.join(photos, f"P{k}.JPG"), quality=90)
os.makedirs(os.path.join(photos, "shut"))
os.symlink(W("pick"), os.path.join(photos, "link"))
odd = os.path.join(photos, "new\nline.jpg")
shutil.copy(os.path.join(photos, "P0.JPG"), odd)
shutil.copy(os.path.join(photos, "P0.JPG"), os.fsencode(photos) + b"/bad\xff.jpg")
os.chmod(os.path.join(photos, "shut"), 0)
app.add([photos]), wait(lambda: not app.adding)
names = sorted(map(os.path.basename, app.items))
told = app.status.get()
app.clear(), app.add([os.path.join(photos, "P0.JPG"), os.fsdecode(os.fsencode(photos) + b"/bad\xff.jpg")]), wait(lambda: not app.adding)
check("a name with a broken letter is told", len(app.items) == 1 and "invalid character" in app.status.get(), app.status.get())
app.clear(), app.add([photos]), wait(lambda: not app.adding)
check("a folder: what can be used is there, in order, and the rest is said", [n for n in names if n.startswith("P")] == ["P0.JPG", "P1.JPG", "P2.JPG"] and not any("\udcff" in n for n in names) and "can't be read" in told, (names, told))
app.start("pack"), wait()
check("packed", all(os.path.exists(os.path.join(photos, f"P{k}.JPG.fka")) for k in range(3)), (app.status.get(), seen))
os.chmod(os.path.join(photos, "shut"), 0o700)
os.unlink(odd) if os.path.exists(odd) else None
b = dict(backup.new(), here=photos, there=W("Copy"), all=1)
os.makedirs(W("Copy"))
heard = []
backup.Work(EXE, b, lambda *e: heard.append(e)).begin("back_up").join(60)
look = heard[-1][2][0]
check("backup: a link is named and not followed, a broken name is named", any("link" in e and "skipped" in e for e in look.errors) and any("invalid character" in e for e in look.errors) and not os.path.exists(W("Copy", "link")), look.errors)
check("backup: everything else is there, the same", all(read(W("Copy", f"P{k}.JPG.fka")) == read(os.path.join(photos, f"P{k}.JPG.fka")) for k in range(3)))

# -- a narrow screen
check("the main window fits on this screen", root.minsize()[0] <= root.winfo_screenwidth(), (root.minsize(), root.winfo_screenwidth()))
p = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "linux_narrow.py")], capture_output=True, text=True)
check("on a narrow screen the buttons are in two rows, and all can be seen", p.stdout.strip() == "good", p.stdout + p.stderr)

# -- files that are dropped, as the file manager does it
def drop(title, *paths):
    p = subprocess.Popen([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "linux_drop.py"), title, *paths], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    wait(lambda: p.poll() is not None, 15)
    return p.communicate()[0]


if linux_dnd.there(root):
    names = ["a.jpg", "été n°3 & co.jpg", "100% #1 {x} [y] $z.jpg", "日本 🎞.jpg", "quote ' \" \\ ;.jpg"]
    os.makedirs(W("drop", "Folder"))
    for k, n in enumerate([*names, "Folder/b.jpg"]):
        noisy(300, 200, k=k).save(W("drop", n), quality=90)
    title = root.title()
    root.title("Fotarka drop test")
    app.clear(), root.update()
    r = drop("Fotarka drop test", *[W("drop", n) for n in names])
    wait(lambda: len(app.items) == 5 and not app.adding, 10)
    check("files with all kinds of names are dropped", sorted(map(os.path.basename, app.items)) == sorted(names), (r, list(app.items)))
    r = drop("Fotarka drop test", W("drop", "Folder"))
    wait(lambda: len(app.items) == 6 and not app.adding, 10)
    check("and a folder", len(app.items) == 6, (r, list(app.items)))
    root.title(title)
    fka("archive", "-o", W("dropped"), W("drop", "Folder"))
    c = folders.Contents(root, EXE, app.set, W("dropped", "Folder.fka"))
    wait(lambda: c.rows and not c.busy, 15), wait(lambda: False, .5)
    got, c.add = [], lambda paths, into: got.append(paths)
    r = drop("Folder.fka", W("drop", "a.jpg"))
    wait(lambda: got, 10)
    check("on an archive too", got == [[W("drop", "a.jpg")]], (r, got))
    c.destroy(), app.clear()
else:
    print("SKIP   dropping files: tkdnd is not installed")

# -- what can't be read is named, and the rest is done
p = W("rights")
for k, d in enumerate(("a", "shut", "c")):
    os.makedirs(os.path.join(p, d))
    noisy(300, 200, k=k).save(os.path.join(p, d, "x.jpg"), quality=90)
os.chmod(os.path.join(p, "shut"), 0)
code, lines_ = fka("pack", p)
check("packing names the folder that can't be opened, and does the rest", code == 1 and os.path.join(p, "shut") in str(lines_) and all(os.path.exists(os.path.join(p, d, "x.jpg.fka")) for d in "ac"), lines_)
with open(os.path.join(p, "c", "x.jpg.fka"), "r+b") as f:
    f.seek(3000), f.write(bytes(40))
run = jobs.Run(EXE, dict(id="t", kind="check", folders=[p], full=0, repair=0))
run.check()
check("a saved check finds the damage behind it", any("x.jpg.fka" in l for l in run.problems) and any("shut" in l for l in run.problems), run.lines)
code, lines_ = fka("archive", "-o", W("made"), p)
check("no archive of a folder that can't be read completely", code == 1 and not os.path.exists(W("made", "rights.fka")), lines_)
os.chmod(os.path.join(p, "shut"), 0o755)
p = os.path.join(p, "shut", "x.jpg")
app.clear(), app.add([p]), wait(lambda: not app.adding)
os.chmod(p, 0)
app.start("pack"), wait()
before = len(app.problems)
app.begin("compare"), wait()
check("free up space doesn't forget a problem", before == 1 and len(app.problems) == 1 and os.path.exists(p), (before, app.problems, state(p)))
os.chmod(p, 0o644)
app.clear()

# -- a double-click
opened = lambda: [w for w in root.winfo_children() if isinstance(w, app_module.Viewer)]
app_module.look_into(app, [os.path.join(photos, "P1.JPG.fka")])
wait(lambda: opened() and opened()[0].shown, 10)
v = opened()[0]
check("a packed photo is shown, with those beside it", v.image and len(v.paths) == 3 and v.at == 1, (v.paths, v.at))
v.destroy()
os.unlink(os.fsencode(photos) + b"/bad\xff.jpg")
code, lines_ = fka("archive", "-o", WORK, photos)
check("an archive is not made without a link that is in the folder", code == 1 and not os.path.exists(W("Photos.fka")) and "link" in str(lines_), lines_)
os.unlink(os.path.join(photos, "link"))
fka("archive", "-o", WORK, photos)
app_module.look_into(app, [W("Photos.fka")])
c = next(w for w in root.winfo_children() if isinstance(w, folders.Contents))
wait(lambda: c.rows and not c.busy, 20)
check("an archive shows what is in it", "P0.JPG" in c.rows, (list(c.rows)[:5], c.status.get()))
answer("xdg-open", "")
said("xdg-open")
c.open("P0.JPG")
wait(lambda: said("xdg-open", False), 15)
s = said("xdg-open")
check("one file of it opens as a copy", len(s) == 1 and read(s[0]) == read(os.path.join(photos, "P0.JPG")), s)
c.drag(["P0.JPG"])
check("dragging out isn't there yet, and says so", "Linux" in c.status.get())
c.destroy()
if FFMPEG:
    subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=10", "-t", "1", "-c:v", "prores_ks", W("clip.mov")], check=True)
    fka("pack", W("clip.mov"))
    app.play(W("clip.mov.fka"))
    wait(lambda: said("xdg-open", False), 30)
    s = said("xdg-open")
    check("a packed video is restored and played, and its copy can't be changed", len(s) == 1 and s[0].startswith(OWN) and read(s[0]) == read(W("clip.mov")) and not os.stat(s[0]).st_mode & 0o222, s)
    old = os.path.dirname(s[0])
    os.utime(old, (1, 1)), linux.tidy()
    check("it is cleared away later", not os.path.exists(old))

# -- a saved task
j = dict(jobs.new("check"), folders=[photos], off=1)
jobs.save([j])
w = tools.Schedule(root, app.set)
root.update()
w.tree.selection_set(w.tree.get_children()[0])
w.now()
wait(lambda: jobs.load()[0]["last"], 30)
check("a saved task runs, and its result is there", jobs.load()[0]["last"] and not jobs.load()[0]["bad"], (jobs.load(), open(jobs.load()[0]["report"], encoding="utf-8").read()))
w.destroy()
check("no errors were written down", not os.path.exists(os.path.join(options.FOLDER, "errors.txt")), os.path.exists(os.path.join(options.FOLDER, "errors.txt")) and open(os.path.join(options.FOLDER, "errors.txt")).read()[-900:])
root.destroy()
shutil.rmtree(OWN, ignore_errors=True)
done()
