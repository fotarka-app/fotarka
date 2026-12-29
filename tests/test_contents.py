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
check("a name that is there: asked, and Cancel changes nothing", "in the archive already" in asked[-1] and "new.png" in asked[-1] and sha(file) == state and "Nothing was changed" in c.status.get(), (asked[-1], c.status.get()))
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

# -- dragged out
handed, down_now = [], [True]
folders.dnd.held = lambda: down_now[0]
folders.dnd.drag_files = lambda w, paths, away=False: (handed.append((paths, away)), True)[1]
cache = os.path.join(WORK, "Fotarka cache")
state = sha(file)
box = lambda p: (c.tree.see(c.rows[p]), root.update(), c.tree.bbox(c.rows[p], "#0"))[2]
c.tree.selection_set(c.rows["Media\\big.png"], c.rows["project.drp"], c.rows["Media\\big.jpg"])
x, y, w, h = box("Media\\big.png")
c.tree.event_generate("<ButtonPress-1>", x=x + 60, y=y + 8), c.tree.event_generate("<B1-Motion>", x=x + 90, y=y + 30), root.update()
wait(lambda: handed, 30)
got = handed[-1][0] if handed else []
check("three files are dragged with the mouse, restored", len(got) == 3 and all(sha(p) == sha(os.path.join(top, "Media" if "big" in p else "", os.path.basename(p))) for p in got) and handed[-1][1], got)
check("they are in the folder for such copies", all(p.startswith(cache) for p in got), got)
n = len(handed)
c.drag(["Media\\big.jpg", "project.drp", "Media\\big.png"])
check("again: at once, nothing is restored twice", len(handed) == n + 1 and not c.busy and handed[-1][0] == got)
with open(got[0], "ab") as f:
    f.write(b"changed")
c.drag(["Media\\big.jpg", "project.drp", "Media\\big.png"])
wait(idle), wait(lambda: False, .1)
check("a copy that was changed is not given again", handed[-1][0] != got and sha(handed[-1][0][0]) != sha(got[0]), handed[-1])
down_now[0] = False
n = len(handed)
c.drag(["Media", "Media\\big.png", "empty"])
wait(idle)
check("the button is up already: said", len(handed) == n and "drag them now" in c.status.get(), c.status.get())
c.drag(["Media", "empty"])
tops = handed[-1][0]
check("whole folders, empty ones too", [os.path.basename(p) for p in tops] == ["Media", "empty"] and os.path.isdir(tops[1]) and sum(len(f) for _, _, f in os.walk(tops[0])) == len(inner), tops)
drop(c, tops[0])
n = len(asked)
wait(lambda: False, .3)
check("dropped on its own window: nothing", len(asked) == n, asked[n:])
wait(lambda: not c.sending, 3)
check("the archive is as it was", sha(file) == state)

back = os.path.join(WORK, "all")
folders.filedialog.askdirectory = lambda **k: back
os.makedirs(back)
c.everything()
wait(idle)
check("everything comes out", os.path.exists(os.path.join(back, "My film.dra", "Media", "song.wav")) and "Restored" in c.status.get(), c.status.get())
answers.append(None)
c.close()
check("closing: the copies are asked about, and Cancel stays", c.winfo_exists() and "restored copies" in asked[-1], asked[-1])
answers.append(1)
c.close()
check("deleted, but not the one that was changed", not c.winfo_exists() and [os.path.join(a, f) for a, _, fs in os.walk(cache) for f in fs] == [got[0]], [f for _, _, f in os.walk(cache)])
root.destroy()
done()
