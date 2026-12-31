"""The window of an archive: files come in, also by drag and drop, and others go."""
from window import *
import ctypes, folders
from PIL import ImageGrab

top = os.path.join(WORK, "My film.dra")
pictures(os.path.join(top, "Media"))
os.makedirs(os.path.join(top, "empty"))
with open(os.path.join(top, "project.drp"), "wb") as f:
    f.write(b"project " * 5000)
file = top + ".fka"
fka("archive", top)
folders.messagebox.askyesno = folders.messagebox.showinfo = lambda title, text, **k: (asked.append(text), True)[1]
gone = []
bin_there = [True]
folders.tools.has_bin = lambda p: bin_there[0]


def recycle(paths, window=0):
    gone.extend(paths)
    [os.unlink(p) for p in paths]
    return paths


folders.tools.recycle = recycle
idle = lambda: not c.busy
answers = []
style.ask = lambda parent, title, text, choices: (asked.append(text), offered.append(choices), answers.pop(0) if answers else None)[2]


def drop(window, *paths):
    """What Windows sends when files are dropped."""
    k = ctypes.windll.kernel32
    k.GlobalAlloc.restype = k.GlobalLock.restype = ctypes.c_void_p
    d = struct.pack("<IiiII", 20, 5, 5, 0, 1) + ("\0".join(paths) + "\0\0").encode("utf-16-le")
    h = k.GlobalAlloc(0x42, ctypes.c_size_t(len(d)))
    ctypes.memmove(k.GlobalLock(ctypes.c_void_p(h)), d, len(d))
    k.GlobalUnlock(ctypes.c_void_p(h))
    ctypes.windll.user32.SendMessageW(ctypes.c_void_p(int(window.wm_frame(), 16)), 0x233, ctypes.c_void_p(h), None)


def picture(name):
    if os.environ.get("SHOW"):
        c.lift(), wait(lambda: False, .4)
        ImageGrab.grab(window=int(c.wm_frame(), 16)).save(os.path.join(os.environ["SHOW"], name + ".png"))


def inside():
    r = subprocess.run([EXE, "list", file], capture_output=True, encoding="utf-8")
    return {l.split("\t")[3] for l in r.stdout.splitlines()}


c = folders.Contents(root, EXE, app.set, file)
wait(idle)
was, n = inside(), len(c.rows)
# -- pictures
photo = "Media\\big.jpg"
c.tree.item(c.rows["Media"], open=True)
wait(lambda: c.little.get(photo) and not c.reader.asked, 20)
check("small pictures of the rows on the screen", c.little.get(photo) and photo in c.shots and "project.drp" not in c.little, {k: bool(v) for k, v in c.little.items()})
c.go_to(photo)
wait(lambda: c.large.get(photo), 20)
image = folders.pictures.Image.open(os.path.join(top, photo))
check("a large one of the chosen file, with its size and date", c.at == photo and c.large[photo].size[0] / c.large[photo].size[1] == image.width / image.height and "big.jpg" in c.caption.get() and time.strftime("%Y-%m-%d", time.localtime(os.stat(os.path.join(top, photo)).st_mtime)) in c.caption.get(), (c.at, c.caption.get()))
image.close()
picture("pictures")
c.go_to("project.drp")
wait(lambda: False, .2)
check("a file without a picture", "no picture" in c.canvas.itemcget(c.canvas.find_all()[0], "text"))
wait(lambda: not c.reader.proc, 15)
check("the helper ends when nothing is asked for", not c.reader.proc)
c.with_pictures.set("0"), c.pictures_changed()
check("without pictures: the list as before", str(c.tree["style"]) == "Treeview" and len(c.split.panes()) == 1 and app.set["archive_pictures"] == "0")
c.with_pictures.set("1"), c.pictures_changed()
check("and back", len(c.split.panes()) == 2 and str(c.tree["style"]) == "Pictures.Treeview")
c.tree.selection_set()
picture("contents")
song, more = os.path.join(WORK, "song.wav"), os.path.join(WORK, "More")
with open(song, "wb") as f:
    f.write(bytes(k % 90 for k in range(300000)))
os.makedirs(more)
noisy(500, 400, k=8).save(os.path.join(more, "new.png"))

drop(c, song, more)
wait(lambda: asked, 5)
check("dropped: asked first, and nothing is done yet", len(asked) == 1 and "2 files or folders" in asked[0] and "Recycle Bin" in asked[0] and not c.busy and inside() == was, asked)
answers.append(0)
c.add([song, more], "")
check("it works in the background", c.busy and str(c.keys[-1]["state"]) == "disabled")
drop(c, song)
wait(lambda: False, .3)
check("dropped while it works: said, nothing else", len(asked) == 2, asked)
wait(idle)
check("both are in", inside() == was | {"song.wav", "More", "More\\new.png"} and "Added" in c.status.get(), c.status.get())
check("the list shows them", len(c.rows) == n + 3, len(c.rows))
check("the archive from before went to the Recycle Bin", gone == [os.path.join(WORK, "My film.dra (before).fka")] and not os.path.exists(gone[0]) and "Recycle Bin" in c.status.get(), gone)

c.tree.item(c.rows["Media"], open=True)
c.tree.selection_set(c.rows["Media\\big.png"])
folders.filedialog.askopenfilenames = lambda **k: (song.replace("\\", "/"),)
answers.append(0)
c.add_files()
wait(idle)
check("to the folder of the chosen file", "Media\\song.wav" in inside() and offered[-1][0] == 'In the folder "Media"', offered[-1])
check("open folders stay open", c.tree.item(c.rows["Media"], "open"))
folders.filedialog.askdirectory = lambda **k: more.replace("\\", "/")
answers.append(1)
c.tree.selection_set(c.rows["Media"])
noisy(500, 400, k=9).save(os.path.join(more, "new.png"))
state = sha(file)
c.add_folder()
answers.append(None)
wait(lambda: not c.busy and not answers)
check("a name that is there: asked, and Cancel changes nothing", "already in the archive (" in asked[-1] and "new.png" in asked[-1] and sha(file) == state and "Nothing was changed" in c.status.get(), (asked[-1], c.status.get()))
answers.extend([0, 0])
c.add([more], "")
wait(lambda: not c.busy and not answers), wait(idle)
fka("unpack", "--only", "More/new.png", "-o", os.path.join(WORK, "b"), file)
check("replaced", sha(os.path.join(WORK, "b", "My film.dra", "More", "new.png")) == sha(os.path.join(more, "new.png")), c.status.get())
answers.extend([0, 1])
c.add([more], "")
wait(lambda: not c.busy and not answers), wait(idle)
check("left: nothing to add", "Nothing to add" in c.status.get(), c.status.get())

# -- out
asked.clear()
c.tree.selection_set()
c.remove()
check("nothing is chosen: said", asked and not c.busy)
c.tree.selection_set(c.rows["More"], c.rows["More\\new.png"], c.rows["song.wav"])
c.remove()
check("asked, with the number of files", "Delete 2 file(s)" in asked[-1] and not c.busy and "song.wav" in inside(), asked[-1])
answers.append(0)
c.lift(), c.tree.focus_force(), root.update()
c.tree.event_generate("<Delete>")
wait(lambda: not answers, 3)
if answers:  # another program is in front: then Windows gives us no keys
    print("the key was not tried")
    c.remove()
wait(idle)
check("deleted", inside() == was | {"Media\\song.wav"} and "Deleted" in c.status.get() and "More" not in c.rows, c.status.get())
picture("contents_changed")

# -- a drive without a Recycle Bin
bin_there[0] = False
answers.extend([0, 0])
c.add([song], "")
wait(lambda: not c.busy and not answers), wait(idle)
before = os.path.join(WORK, "My film.dra (before).fka")
check("no Recycle Bin: asked, and kept", os.path.exists(before) and before in c.status.get() and len(gone) == 4, (c.status.get(), gone))
os.unlink(before)
c.tree.selection_set(c.rows["song.wav"])
answers.extend([0, 1])
c.remove()
wait(lambda: not c.busy and not answers), wait(idle)
check("or deleted, if that is chosen", not os.path.exists(before) and "song.wav" not in inside(), c.status.get())

# -- stopped
state = sha(file)
answers.append(0)
c.add([song], "")
c.halted()
wait(idle)
check("stopped: as it was", "Stopped" in c.status.get() and sha(file) == state and not [f for f in os.listdir(WORK) if ".tmp" in f or "before" in f], (c.status.get(), os.listdir(WORK)))
c.check()
wait(idle)
check("and it is good", "good" in c.status.get(), c.status.get())
# -- sorting, icons and sizes
c.tree.selection_set()
names = lambda up="": [c.paths[r].rpartition("\\")[2] for r in c.tree.get_children(c.rows[up] if up else "")]
real = {p: os.path.getsize(os.path.join(top, p)) for p in c.kinds if c.kinds[p] == "file" and os.path.exists(os.path.join(top, p))}
plain_order = names("Media")
c.sort("Size")
up = [c.sums["Media\\" + n][0] for n in names("Media")]
c.sort("Size")
down = [c.sums["Media\\" + n][0] for n in names("Media")]
check("sorted by size: rising, then falling", up == sorted(up) and down == sorted(up, reverse=True) and len(up) > 4, (up, down))
check("the heading says so", "\u25bc" in c.tree.heading("Size", "text") and "\u25b2" not in c.tree.heading("In the archive", "text"))
c.sort("Size")
check("the third time: as in the archive", names("Media") == plain_order)
c.sort("Size left"), c.sort("Size left")
left = [c.sums["Media\\" + n][1] / c.sums["Media\\" + n][0] for n in names("Media")]
check("by what is left", left == sorted(left, reverse=True), left)
inner = [p for p in c.kinds if p.startswith("Media\\") and c.kinds[p] == "file"]
check("a folder has the sum of what is in it", c.sums["Media"][:2] == [sum(c.sums[p][k] for p in inner) for k in (0, 1)] and c.tree.set(c.rows["Media"], "Size") == folders.size(c.sums["Media"][0]), c.sums["Media"])
pictures_of = {str(c.tree.item(c.rows[p], "image")[0]) for p in ("Media", "Media\\big.png", "project.drp")}
check("a folder, a picture and another file have different icons", len(pictures_of) == 3, pictures_of)
c.tree.item(c.rows["Media"], open=True)
wait(lambda: False, .3)
shown = [r for r in c.rows.values() if c.tree.bbox(r) and c.numbers(r)[0]]
check("every row on the screen has its bar", len([i for i in c.bars.find_all() if c.bars.type(i) == "rectangle"]) >= 1 + len(shown), len(shown))
if c.map:
    area = {p: w * h for _, _, w, h, p in c.map.blocks}
    check("the map has the files, the largest is the largest block", max(area, key=area.get) == max(inner, key=lambda p: c.sums[p][0]) and len(area) > 5, area)
    x, y, w, h, p = c.map.blocks[0]
    c.map.event_generate("<Motion>", x=int(x + w / 2), y=int(y + h / 2)), root.update()
    check("the mouse on a block says which file it is", p in c.hint.get() and "\u2192" in c.hint.get(), c.hint.get())
    c.map.event_generate("<Button-1>", x=int(x + w / 2), y=int(y + h / 2)), root.update()
    check("a click chooses it in the list", [c.paths[r] for r in c.tree.selection()] == [p] and c.map.find_withtag("mark"), c.tree.selection())
picture("contents_sizes")

# -- the percentage counts what is chosen, not the whole archive
long_one = os.path.join(WORK, "Long.dra")
os.makedirs(long_one)
for k in range(3):
    with open(os.path.join(long_one, f"{k}.bin"), "wb") as f:
        f.write(os.urandom(90_000_000))
fka("archive", long_one)
v = folders.Contents(root, EXE, app.set, long_one + ".fka")
wait(lambda: not v.busy)
said = []
v.status.trace_add("write", lambda *_: said.append(v.status.get()))
v.wanted = None
v.ready("Restoring", ["0.bin"])
v.begin(v.pick, ["0.bin"], os.path.join(WORK, "part"))
wait(lambda: not v.busy)
seen_ = [int(t.split(": ")[1][:-1]) for t in said if t.startswith("Restoring: ")]
check("one of three files: it goes up to the end", seen_ and max(seen_) >= 90 and seen_ == sorted(seen_), seen_)
v.close()

# -- dragged out: dropped in a real folder by the same part of Windows that Explorer uses, only without a mouse
import dnd
from ctypes import wintypes
temp = os.path.join(WORK, "temp")
os.makedirs(temp)
folders.tempfile.tempdir = temp
goal = os.path.join(WORK, "goal")
os.makedirs(goal)
shell = ctypes.windll.shell32
shell.SHBindToObject.argtypes = [ctypes.c_void_p] * 5
handed, during, let_go = [], [], [True]


def shell_drop(window, paths, away=False, before=None):
    data, item, folder, target, effect = dnd.data_of(paths), ctypes.c_void_p(dnd.shell.ILCreateFromPathW(goal)), ctypes.c_void_p(), ctypes.c_void_p(), wintypes.DWORD(3 if away else 1)
    shell.SHBindToObject(None, item, None, dnd._guid("{000214E6-0000-0000-C000-000000000046}"), ctypes.cast(ctypes.byref(folder), ctypes.c_void_p))
    assert data and dnd._call(folder, 8, int(window.wm_frame(), 16), dnd._guid("{00000122-0000-0000-C000-000000000046}"), ctypes.cast(ctypes.byref(target), ctypes.c_void_p)) == 0
    call = lambda n, *kinds: ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, *kinds)(ctypes.cast(target, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents[n])
    V, U, L = ctypes.c_void_p, wintypes.DWORD, ctypes.c_longlong
    call(3, V, U, L, V)(target, data, 1, 0, ctypes.byref(effect))
    call(4, U, L, V)(target, 1, 0, ctypes.byref(effect))
    during.append(({p: os.path.getsize(p) if os.path.isfile(p) else None for p in paths}, effect.value))
    if before:
        s = dnd.Source(before)
        ask = lambda escape, keys: ctypes.WINFUNCTYPE(ctypes.c_long, V, wintypes.BOOL, U)(ctypes.cast(s.it, ctypes.POINTER(ctypes.POINTER(V))).contents[3])(s.it, escape, keys)
        ctypes.WINFUNCTYPE(ctypes.c_long, V, U)(ctypes.cast(s.it, ctypes.POINTER(ctypes.POINTER(V))).contents[4])(s.it, effect.value if let_go[0] else 0)
        assert ask(0, 1) == 0
        if ask(0, 0) != s.DROP:
            call(5)(target)
            return False
    handed.append({p: sha(p) if os.path.isfile(p) else None for p in paths})
    call(6, V, U, L, V)(target, data, 0, 0, ctypes.byref(effect))
    dnd._call(data, 2)
    return True


real_drag, folders.dnd.drag_files = folders.dnd.drag_files, shell_drop
c.winfo_containing = lambda x, y: None  # wherever the mouse of this computer is just now
state = sha(file)
box = lambda p: (c.tree.see(c.rows[p]), root.update(), c.tree.bbox(c.rows[p], "#0"))[2]
three = ["Media\\big.jpg", "Media\\big.png", "project.drp"]
c.tree.selection_set(*(c.rows[p] for p in three))
x, y, w, h = box(three[1])
c.tree.event_generate("<ButtonPress-1>", x=x + 60, y=y + 8), c.tree.event_generate("<B1-Motion>", x=x + 90, y=y + 30), root.update()
check("the drag begins at once, with empty files", during and len(during[0][0]) == 3 and not any(during[0][0].values()) and during[0][1], during)
check("the real files are there before the other program hears of the drop", handed and sorted(handed[0].values()) == sorted(sha(os.path.join(top, p)) for p in three), handed)
arrived = lambda *names: wait(lambda: all(os.path.exists(os.path.join(goal, n)) for n in names), 15)
check("Windows put them where they were dropped", arrived("big.jpg", "big.png", "project.drp") and all(sha(os.path.join(goal, os.path.basename(p))) == sha(os.path.join(top, p)) for p in three), os.listdir(goal))
wait(lambda: False, .3)
check("moved, so nothing is left in the temporary folder", not [f for _, _, fs in os.walk(temp) for f in fs], list(os.walk(temp)))
check("and that is said", "3 file(s) or folder(s) handed over" in c.status.get(), c.status.get())
c.drag(["Media", "Media\\big.png", "empty"])
check("whole folders, empty ones too", arrived("Media", "empty") and sum(len(f) for _, _, f in os.walk(os.path.join(goal, "Media"))) == len(inner) and all(sha(os.path.join(goal, p)) == sha(os.path.join(top, p)) for p in inner if os.path.exists(os.path.join(top, p))), list(os.walk(goal)))
let_go[0] = False
n = len(handed)
c.drag(["Media\\big.bmp"])
check("let go where nothing takes it: nothing is restored, nothing stays", len(handed) == n and not c.busy and not [f for _, _, fs in os.walk(temp) for f in fs])
let_go[0] = True
c.winfo_containing = lambda x, y: c.tree
c.drag(["Media\\big.bmp"])
check("on its own window: nothing", len(handed) == n and not [f for _, _, fs in os.walk(temp) for f in fs])
c.winfo_containing = lambda x, y: None
c.after(30, c.halted)
c.drag(["Media"])
check("stopped while the files are made: nothing is dropped, nothing stays", len(handed) == n and not c.busy and "Stopped" in c.status.get() and not [f for _, _, fs in os.walk(temp) for f in fs], (c.status.get(), list(os.walk(temp))))
c.after(1000, lambda: None)
wait(lambda: not c.sending, 3)

# the real one of Windows, which asks our side whether to go on: that always says no here, so nothing is dropped anywhere
asked_us = []
source_was = dnd.Source.go_on


def let_go_now(self, this, escape, keys):
    """As if the button was let go over a place that takes the files. What comes after is ours."""
    asked_us.append(keys)
    self.effect = 1
    return source_was(self, this, 0, 0)


def makes():
    """The files are being made for a while, and the window answers meanwhile. In the end: no, so nothing is dropped."""
    until = time.time() + 2
    while time.time() < until:
        c.update()
        time.sleep(.01)
    during_.append(len(asked_us))
    return False


during_ = []
dnd.Source.go_on = let_go_now


class Thread(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("flags", wintypes.DWORD), *((n, wintypes.HWND) for n in ("active", "focus", "capture", "menu", "moving", "caret")), ("place", wintypes.RECT)]


def nudge(thread, end):
    """Windows only asks when the mouse moves: this says so to our own window. No answer for long: the test ends."""
    user, stop = ctypes.WinDLL("user32"), time.time() + 20
    user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, ctypes.c_size_t, ctypes.c_ssize_t]
    while not end.wait(.05):
        t = Thread(ctypes.sizeof(Thread))
        user.GetGUIThreadInfo(thread, ctypes.byref(t))
        if t.capture:
            user.PostMessageW(t.capture, 0x200, 1, 0)
        if time.time() > stop:
            print("FAIL   the drag of Windows never asks", flush=True)
            os._exit(1)


import threading
end = threading.Event()
threading.Thread(target=nudge, args=(ctypes.windll.kernel32.GetCurrentThreadId(), end), daemon=True).start()
gone_ = real_drag(c, [os.path.join(goal, "big.png")], True, makes)
end.set()
check("the drag of Windows works with our side of it, and waits while the files are made", gone_ is False and during_ == [1] and len(asked_us) == 1 and os.path.exists(os.path.join(goal, "big.png")), (asked_us, during_))
dnd.Source.go_on = source_was

# -- opened with a double click
opened_ = []
folders.os.startfile = lambda p: opened_.append(p)
c.tree.selection_set(c.rows["Media\\big.png"])
x, y, w, h = box("Media\\big.png")
for event in ("<ButtonPress-1>", "<ButtonRelease-1>", "<ButtonPress-1>", "<ButtonRelease-1>"):
    c.tree.event_generate(event, x=x + 60, y=y + 8)
wait(lambda: opened_, 20)
check("a double click opens a temporary copy", len(opened_) == 1 and opened_[0].startswith(temp) and os.path.basename(opened_[0]) == "big.png" and sha(opened_[0]) == sha(os.path.join(top, "Media", "big.png")), (opened_, c.status.get()))
c.open("Media\\big.png")
check("again: the same copy, at once", len(opened_) == 2 and opened_[0] == opened_[1])
row = c.rows["Media"]
was_open = c.tree.item(row, "open")
c.double(type("E", (), dict(zip("xy", (lambda b: (b[0] + 60, b[1] + 8))(box("Media")))))())
check("a folder isn't opened that way", len(opened_) == 2 and not c.busy)
c.kinds["Media\\setup.exe"] = "file"
n = len(asked)
c.open("Media\\setup.exe")
check("a program: asked first", len(asked) == n + 1 and "program" in asked[-1] and len(opened_) == 2 and not c.busy, asked[n:])
del c.kinds["Media\\setup.exe"]
c.open("project.drp")
wait(lambda: len(opened_) == 3, 20)
with open(opened_[0], "ab") as f:
    f.write(b"changed")
c.open("Media\\big.png")
wait(lambda: len(opened_) == 4, 20)
check("a copy that was changed isn't given again", opened_[3] != opened_[0] and sha(opened_[3]) == sha(os.path.join(top, "Media", "big.png")), opened_)
check("the archive is as it was", sha(file) == state)

back = os.path.join(WORK, "all")
folders.filedialog.askdirectory = lambda **k: back
os.makedirs(back)
c.everything()
wait(idle)
check("everything comes out", os.path.exists(os.path.join(back, "My film.dra", "Media", "song.wav")) and "Restored" in c.status.get(), c.status.get())
answers.append(None)
c.close()
check("closing: the copies are asked about, and Cancel stays", c.winfo_exists() and "temporary copies" in asked[-1], asked[-1])
answers.append(1)
c.close()
check("deleted, but not the one that was changed", not c.winfo_exists() and [os.path.join(a, f) for a, _, fs in os.walk(temp) for f in fs] == [opened_[0]], [f for _, _, f in os.walk(temp)])
check("and that one was named", any("were changed" in t and "big.png" in t for t in asked), asked[-3:])
root.destroy()
done()
