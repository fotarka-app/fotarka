"""What only the Mac version of the window does: Trash, locks, disks, sleep, menus, dropped files, and files from the Finder.

Needs a Mac with a screen. The Trash gets a few small files with "fotarka_test" in their names, and they are taken out again where macOS allows it."""
import sys
if sys.platform != "darwin":
    print("0 passed, 0 failed")
    sys.exit()
import ctypes, os, shutil, subprocess, threading, time
from window import *
import backup, catalogue, first, folders, jobs, mac, mac_dnd, search, system
from tkinter import filedialog

W = lambda *n: os.path.join(WORK, *n)
os.environ["FKA_TEST"] = "1"
ME = f"fotarka_test_{os.getpid()}"


def write(path, data=b"x"):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
    return path


def read(path):
    with open(path, "rb") as f:
        return f.read()


def refused(a, b):
    try:
        mac.rename_new(a, b)
    except FileExistsError as e:
        return bool(e.strerror)
    return False


def disk(kind):
    """A disk of its own, as a stick would be."""
    image, name = W(kind.replace(" ", "") + ".dmg"), f"FK {kind[:5]}{os.getpid() % 1000}"
    subprocess.run(["hdiutil", "create", "-quiet", "-size", "200m", "-fs", kind, "-volname", name, image], check=True)
    subprocess.run(["hdiutil", "attach", "-quiet", "-nobrowse", image], check=True)
    return next(os.path.join("/Volumes", n) for n in os.listdir("/Volumes") if n.lower() == name.lower())


stick = disk("MS-DOS FAT32")
apple, old = disk("APFS"), disk("HFS+")

# -- a name is never taken from another file
for where, place in (("the disk of the system", W("n")), ("a FAT stick", os.path.join(stick, "n"))):
    a, b = write(os.path.join(place, "a"), b"A"), write(os.path.join(place, "b"), b"B")
    check(f"rename on {where}: an existing file stays", refused(a, b) and read(a) == b"A" and read(b) == b"B")
    check(f"rename on {where}: also with other capitals", refused(a, os.path.join(place, "B")) and read(b) == b"B")
    mac.rename_new(a, a + "2")
    check(f"rename on {where}: works when the name is free", read(a + "2") == b"A" and not os.path.exists(a))
    os.mkdir(os.path.join(place, "d")), write(os.path.join(place, "e", "x"))
    check(f"rename on {where}: an empty folder stays too", refused(os.path.join(place, "e"), os.path.join(place, "d")) and os.path.exists(os.path.join(place, "e", "x")))

# -- reading from the disk itself
for place in (WORK, stick, apple):
    for n in (0, 1, 4095, 4096, 4097, 16384, 5 << 20, (8 << 20) + 13):
        p = write(os.path.join(place, "direct"), os.urandom(n))
        if b"".join(backup.unbuffered(p)) != read(p):
            check(f"read from the disk itself: {n} bytes on {place}", False)
    os.unlink(p)
check("read from the disk itself: the same bytes, whatever the size", True)

# -- the Trash
names = ["one.jpg", "-two.jpg", "été n°3.jpg", "%41 & 'x'.jpg", "日本 🎞.jpg"]
for where, place in (("the disk of the system", W("trash")), ("an Apple stick", os.path.join(apple, "trash"))):
    t = [write(os.path.join(place, f"{ME} {n}"), n.encode()) for n in names]
    check(f"{where}: here is a Trash", tools.has_bin(t[0]) and tools.has_bin(place))
    gone = mac.recycle(t)
    check(f"{where}: moved to the Trash, whatever their names", gone == t and not any(map(os.path.exists, t)), gone)
    bin_ = os.path.expanduser("~/.Trash") if place.startswith(WORK) else os.path.join(apple, ".Trashes", str(os.getuid()))
    try:
        there = [n for n in os.listdir(bin_) if n.startswith(ME)]
        check(f"{where}: they are all there, unchanged", sorted(read(os.path.join(bin_, n)).decode() for n in there) == sorted(names), there)
        for n in there:
            os.unlink(os.path.join(bin_, n))
    except (PermissionError, FileNotFoundError):
        print("SKIP   looking into the Trash is not allowed here")
t = write(os.path.join(stick, f"{ME}.jpg"))
can, gone = tools.has_bin(t), mac.recycle([t])
check("a FAT stick: in the Trash, or still there; never just deleted", gone == ([t] if can else []) and os.path.exists(t) != bool(gone), (can, gone))
link = W("trash", ME + " link")
os.symlink(write(W("kept.jpg")), link)
check("a link goes, and not the file behind it", mac.recycle([link]) == [link] and not os.path.lexists(link) and os.path.exists(W("kept.jpg")))
p = write(W("locked", "a.jpg"))
os.chmod(W("locked"), 0o500)
check("a file that can't be moved stays, and isn't counted", mac.recycle([p]) == [] and os.path.exists(p))
os.chmod(W("locked"), 0o700)
p = write(W("pinned.jpg"))
os.chflags(p, 2)  # "Locked" in the Finder
gone = mac.recycle([p])
check("one that is locked in the Finder: gone and told, or still there", os.path.exists(p) != bool(gone), gone)
if os.path.exists(p):
    os.chflags(p, 0)
check("a file that isn't there", mac.recycle([W("nothing.jpg")]) == [])

# -- disks
check("a stick and the disk of the system are known by their place", [system.drive(x) for x in (os.path.join(stick, "a", "b"), "/Volumes/My disk/c", "/Users/me/a")] == [stick, "/Volumes/My disk", ""])
main = next((os.path.join("/Volumes", n) for n in os.listdir("/Volumes") if os.path.islink(os.path.join("/Volumes", n))), None)
check("the name of the system's disk under /Volumes is not another disk", not main or system.drive(main + "/Users") == "", main)
check("one that is not connected", system.connected(stick) and not system.connected("/Volumes/NOT THERE") and system.connected("") and app_module.look_at("/Volumes/NOT THERE/Photos") == "away")
check("both folders on one drive are noticed", backup.one_drive(dict(here=W("trash"), there=W("new", "er"))) and not backup.one_drive(dict(here=WORK, there=stick)))
os.makedirs(W("same", "in")), os.makedirs(W("same", "in2"))
if os.path.exists(W("SAME")):
    check("a folder and its backup can't be in each other, also with other capitals", backup.wrong(dict(here=W("same"), there=W("SAME/in"))) and backup.wrong(dict(here=W("SAME"), there=W("same")))
          and not backup.wrong(dict(here=W("same/in"), there=W("same/in2"))))
a = catalogue.Archive(dict(path="/Volumes/NOT THERE/Trip.fka", size=1, time=1, label="", serial="", read=1), "")
b = catalogue.Archive(dict(path=W("gone.fka"), size=1, time=1, label="", serial="", read=1), "")
catalogue.find([a, b])
check("an archive on a disk that isn't connected, and one that is gone", (a.state, b.state) == ("away", "gone") and "/Volumes/NOT THERE" in a.place(), (a.state, b.state, a.place()))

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
code = f"import sys; sys.path.insert(0, {SOURCE!r}); import mac; print(mac.slot()); sys.stdout.flush(); sys.stdin.read()"
ps = [subprocess.Popen([sys.executable, "-c", code], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) for _ in range(2)]
n = [int(p.stdout.readline()) for p in ps]
check("small windows stand beside each other", len(set(n)) == 2, n)
for p in ps:
    p.communicate("")
check("this program is not one of our windows, and a dead one isn't either", not mac.alive(1) and not mac.alive(99998) and not mac.alive(os.getpid()))
sleep = lambda: "caffeinate" in subprocess.run(["pmset", "-g", "assertions"], capture_output=True, text=True).stdout
with mac.awake("test"):
    time.sleep(.5)
    on = sleep()
time.sleep(.3)
check("no sleep during a backup, and after it again", on and not sleep(), (on, sleep()))

# -- where it looks, and what it says
env = {k: v for k, v in os.environ.items() if k != "FOTARKA_SETTINGS"}
check("the engine and the window keep their settings in the same place", mac.settings().endswith("/Library/Application Support/Fotarka"))
words = [app.menu.entrycget(k, "label") for k in range(app.menu.index("end") + 1) if app.menu.type(k) == "command"]
check("no menu entries for what only Windows has", len(words) > 15 and not [w for w in words if "Lightroom" in w or "Windows" in w or "right-click" in w], words)


def texts(w):
    out = []
    for c in w.winfo_children():
        if not c.winfo_manager() and not isinstance(c, (tk.Toplevel, tk.Menu)):
            continue
        for k in ("text", "label"):
            try:
                out.append(str(c.cget(k)))
            except tk.TclError:
                pass
        out += texts(c)
    return out


checks = dict(options=lambda: options.Options(root, app.set, "x", lambda: None), first=lambda: first.First(root, SOURCE, EXE, app.set, "x", lambda: None), statistics=lambda: tools.Statistics(root),
              cache=lambda: tools.Cache(root, EXE), backup=lambda: backup.Backups(root, EXE), tasks=lambda: tools.Schedule(root, app.set), archive=lambda: folders.Make(root, EXE, app.set),
              search=lambda: search.Search(root, EXE, app.set), known=lambda: search.Known(root, EXE, app.set))
screen = mac.screen(0, 0)
for name, make in checks.items():
    w = make()
    wait(lambda: False, .4)
    bad = [x for x in texts(w) if any(t in x for t in ("Windows", "Recycle", "Explorer", "fka.exe", "Linux", "file manager", "the desktop"))]
    check(f"{name}: no words about other systems", not bad, bad)
    x, y = w.winfo_rootx(), w.winfo_rooty()
    check(f"{name}: all of it is on the screen", x >= screen[0] and y >= screen[1] and x + w.winfo_width() <= screen[2] + 1 and y + w.winfo_height() <= screen[3] + 8, (w.geometry(), screen))
    w.destroy()
bar = root.nametowidget(root["menu"])
tops = [bar.entrycget(k, "label") for k in range(1, bar.index("end") + 1)]
in_bar = bar.nametowidget(bar.entrycget(3, "menu"))
check("the menus at the top of the screen", tops == ["", "File", "Tools", "Edit", "Window"] or tops == ["File", "Tools", "Edit", "Window"], tops)
e = tk.Entry(root)
e.pack(), e.insert(0, "abc"), e.focus_force(), root.update()
for k in range(1, bar.index("end") + 1):
    if bar.entrycget(k, "label") == "Edit":
        m = bar.nametowidget(bar.entrycget(k, "menu"))
        m.invoke(3), m.invoke(0), root.update()
check("Edit: select all and cut", e.get() == "" and root.clipboard_get() == "abc", e.get())
e.destroy()

root.withdraw()
places = []
for k in range(12):
    w = tk.Toplevel(root)
    w.geometry("300x200")
    style.stand(w)
    places.append(w.winfo_y())
    w.destroy()
check("a small window takes the place of one that was closed", len(set(places)) == 1, places)
root.deiconify()

# -- light and dark
for mode in ("dark", "light"):
    style.apply(root, mode)
    w = tk.Toplevel(root)
    style.paint(w), root.update()
    now = [root.tk.call("::tk::unsupported::MacWindowStyle", "appearance", x._w) for x in (root, w)]
    check(f"the title bars are {mode}", [str(x) for x in now] == ["darkaqua" if mode == "dark" else "aqua"] * 2, now)
    w.destroy()

# -- the wheel: both ways of counting
turned = []
f = tk.Frame(root, width=50, height=50)
f.pack(), root.deiconify(), root.lift(), root.update(), f.focus_force(), root.update()
mac.wheel(f, turned.append)
for d in (1, -3, 120, -240):
    f.tk.call("event", "generate", f._w, "<MouseWheel>", "-delta", d)
    root.update()
check("the wheel turns the right way", [(t > 0) - (t < 0) for t in turned] == [-1, 1, -1, 1] and turned[2] == -1, turned)
f.destroy()

# -- dropped files, as macOS hands them over
NSObject = mac.kind("NSObject")
_objc = mac._objc
_objc.objc_allocateClassPair.restype, _objc.objc_allocateClassPair.argtypes = ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_size_t]
_objc.class_addMethod.argtypes, _objc.objc_registerClassPair.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_char_p], [ctypes.c_void_p]
board = mac.send(mac.send(mac.kind("NSPasteboard"), "pasteboardWithUniqueName"), "retain")
give = ctypes.CFUNCTYPE(ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(lambda *_: board)
Fake = _objc.objc_allocateClassPair(NSObject, b"FotarkaTestDrag", 0)
_objc.class_addMethod(Fake, mac.name("draggingPasteboard"), ctypes.cast(give, ctypes.c_void_p), b"@@:")
_objc.objc_registerClassPair(Fake)
fake = mac.send(mac.send(Fake, "alloc"), "init")


def drop(window, *paths):
    with mac.pool():
        mac.send(board, "clearContents", gives=ctypes.c_long)
        for p in paths:
            with mac.url(p) as u:
                mac.send(board, "writeObjects:", mac.send(mac.kind("NSArray"), "arrayWithObject:", u, takes=(ctypes.c_void_p,)), takes=(ctypes.c_void_p,), gives=ctypes.c_bool) if len(paths) == 1 else None
        if len(paths) > 1:
            many = mac.send(mac.kind("NSMutableArray"), "array")
            for p in paths:
                with mac.url(p) as u:
                    mac.send(many, "addObject:", u, takes=(ctypes.c_void_p,), gives=None)
            mac.send(board, "writeObjects:", many, takes=(ctypes.c_void_p,), gives=ctypes.c_bool)
        view = mac.view_of(window)
        how = mac.send(view, "draggingEntered:", fake, takes=(ctypes.c_void_p,), gives=ctypes.c_ulong)
        return how, mac.send(view, "performDragOperation:", fake, takes=(ctypes.c_void_p,), gives=ctypes.c_bool)


root.deiconify(), wait(lambda: False, .5)
with mac.pool():
    kinds = mac.send(mac.view_of(root), "registeredDraggedTypes")
    check("macOS knows that files can be dropped here", kinds and mac.send(kinds, "count", gives=ctypes.c_ulong) >= 1)
names = ["a.jpg", "été n°3 & co.jpg", "100% #1 {x} [y] $z.jpg", "日本 🎞.jpg", "quote ' \" \\ ;.jpg"]
os.makedirs(W("drop", "Folder"))
for k, n in enumerate([*names, "Folder/b.jpg"]):
    noisy(300, 200, k=k).save(W("drop", n), quality=90)
app.clear(), root.update()
r = drop(root, *[W("drop", n) for n in names])
wait(lambda: len(app.items) == 5 and not app.adding, 10)
check("files with all kinds of names are dropped", r == (1, True) and sorted(map(os.path.basename, app.items)) == sorted(names), (r, list(app.items)))
r = drop(root, W("drop", "Folder"))
wait(lambda: len(app.items) == 6 and not app.adding, 10)
check("and a folder", len(app.items) == 6, (r, list(app.items)))
fka("archive", "-o", W("dropped"), W("drop", "Folder"))
c = folders.Contents(root, EXE, app.set, W("dropped", "Folder.fka"))
wait(lambda: c.rows and not c.busy, 15), wait(lambda: False, .5)
got, c.add = [], lambda paths, into: got.append(paths)
r = drop(c, W("drop", "a.jpg"))
wait(lambda: got, 10)
check("on an archive too", got == [[W("drop", "a.jpg")]], (r, got))
c.drag(["b.jpg"])
check("dragging out isn't there yet, and says so", "macOS" in c.status.get(), c.status.get())
c.destroy(), app.clear()
wait(lambda: False, .3)

# -- files from the Finder
ran, run_ = [], subprocess.run
subprocess.run = lambda args, *a, **k: (ran.append(args), subprocess.CompletedProcess(args, 0, "", ""))[1] if args[0] == "open" else run_(args, *a, **k)
system.show_file(W("drop", "a.jpg"))
check("show in the Finder: the file itself", ran == [["open", "-R", W("drop", "a.jpg")]], ran)
photos = W("Photos")
os.makedirs(photos)
for k in range(3):
    noisy(300, 200, k=k).save(os.path.join(photos, f"P{k}.JPG"), quality=90)
app.add([photos]), wait(lambda: not app.adding)
app.start("pack"), wait()
check("packed", all(os.path.exists(os.path.join(photos, f"P{k}.JPG.fka")) for k in range(3)), app.status.get())
from unicodedata import normalize
two = [W("drop", n) for n in names]
check("names with accents are spelled as the folder has them", [mac.spelled(normalize("NFD", p)) for p in two] == two and mac.spelled(W("drop", "né.jpg")) == W("drop", "né.jpg"))
came = []
mac.opened(root, came.extend)
root.tk.call("::tk::mac::OpenDocument", os.path.join(photos, "P1.JPG.fka"), W("drop", names[1]), W("drop", names[2]))
check("names come from the Finder as they are", came == [os.path.join(photos, "P1.JPG.fka"), W("drop", names[1]), W("drop", names[2])], came)
opened = lambda: [w for w in root.winfo_children() if isinstance(w, app_module.Viewer)]
app_module.look_into(app, came[:1])
wait(lambda: opened() and opened()[0].shown, 10)
v = opened()[0]
check("a packed photo is shown, with those beside it", v.image and len(v.paths) == 3 and v.at == 1, (v.paths, v.at))
v.destroy()
fka("archive", "-o", WORK, photos)
app_module.look_into(app, [W("Photos.fka")])
c = next(w for w in root.winfo_children() if isinstance(w, folders.Contents))
wait(lambda: c.rows and not c.busy, 20)
check("an archive shows what is in it", "P0.JPG" in c.rows, (list(c.rows)[:5], c.status.get()))
ran.clear()
c.open("P0.JPG")
wait(lambda: ran, 15)
check("one file of it opens as a copy", len(ran) == 1 and read(ran[0][1]) == read(os.path.join(photos, "P0.JPG")), ran)
c.destroy()
if FFMPEG:
    run_([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=10", "-t", "1", "-c:v", "prores_ks", W("clip.mov")], check=True)
    fka("pack", W("clip.mov"))
    ran.clear()
    app.play(W("clip.mov.fka"))
    wait(lambda: ran, 30)
    s = ran[0][1] if ran else ""
    check("a packed video is restored and played, and its copy can't be changed", s and "/Library/Caches/" in s and read(s) == read(W("clip.mov")) and not os.stat(s).st_mode & 0o222, s)
    old = os.path.dirname(s)
    os.utime(old, (1, 1)), mac.tidy()
    check("it is cleared away later", not os.path.exists(old))
subprocess.run = run_

# -- a backup to a FAT stick and to an Apple one
for where, place in (("a FAT stick", stick), ("an Apple stick", apple)):
    b = dict(backup.new(), here=photos, there=os.path.join(place, "Copy"), all=1)
    os.makedirs(b["there"])
    heard = []
    backup.Work(EXE, b, lambda *e: heard.append(e)).begin("back_up").join(60)
    look = heard[-1][2][0] if heard[-1][2] else type("", (), dict(errors=[str(heard[-1])]))
    check(f"a backup to {where}: everything is there, the same", not look.errors and all(read(os.path.join(b["there"], n)) == read(os.path.join(photos, n)) for n in os.listdir(photos)), look.errors)


# -- an accent can be stored in two ways, and an older Mac disk turns one into the other
mine = W("Été à la mer")
os.makedirs(os.path.join(mine, "Forêt"))
for k, n in enumerate(("Été.jpg", "Forêt/Noël.jpg", normalize("NFD", "Forêt/Pâques.jpg"), "plain.jpg")):
    noisy(300, 200, k=k).save(os.path.join(mine, n), quality=90)
fka("pack", mine)
b = dict(backup.new(), here=mine, there=os.path.join(old, "Été"), all=1)
os.makedirs(b["there"])
for what in ("back_up", "compare", "compare"):
    heard = []
    backup.Work(EXE, b, lambda *e: heard.append(e)).begin(what, *([True] if what == "compare" else [])).join(60)
    got = heard[-1]
look = got[2] if not isinstance(got[2], tuple) else got[2][0]
print("       names there:", [ascii(n) for n in sorted(os.listdir(b["there"]))])
check("a backup to an older Mac disk: names with accents are found again", look and len(look.same) == 8 and not (look.missing or look.only or look.different or look.errors),
      look and (look.missing, look.only, look.different, look.errors) or got)
b = dict(backup.new(), here=mine, there=os.path.join(apple, "Older"), all=1)
os.makedirs(os.path.join(b["there"], "Forêt"))
for d, _, files in os.walk(mine):
    for n in files:  # as an older Mac, or another backup program, could have stored them
        shutil.copy2(os.path.join(d, n), os.path.join(b["there"], normalize("NFD", os.path.relpath(d, mine)), normalize("NFD", n)))
heard = []
backup.Work(EXE, b, lambda *e: heard.append(e)).begin("compare").join(60)
two = heard[-1][2]
check("the same when the backup stores all accents in the other way", two and len(two.same) == 8 and not (two.missing or two.only or two.different), two and (two.missing, two.only, two.different) or heard[-1])
b["there"] = os.path.join(old, "Été")
os.unlink(os.path.join(mine, "Été.jpg"))
backup.Work(EXE, b, lambda *e: heard.append(e)).begin("transfer", [(None, next(n for n in os.listdir(b["there"]) if normalize("NFC", n) == "Été.jpg"), 1)], True).join(60)
done_, failed = heard[-1][2] or (0, heard[-1])
check("and one is brought back", done_ == 1 and not failed and read(os.path.join(mine, "Été.jpg")) == read(os.path.join(b["there"], "Été.jpg")), failed)
name = os.path.join(options.FOLDER, "errors.txt")
check("no errors were written down", not os.path.exists(name), os.path.exists(name) and open(name).read())
root.destroy()
for d in (stick, apple, old):
    subprocess.run(["hdiutil", "detach", "-quiet", "-force", d])
done()
