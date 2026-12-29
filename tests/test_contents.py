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
back = os.path.join(WORK, "all")
folders.filedialog.askdirectory = lambda **k: back
os.makedirs(back)
c.everything()
wait(idle)
check("everything comes out", os.path.exists(os.path.join(back, "My film.dra", "Media", "song.wav")) and "Restored" in c.status.get(), c.status.get())
c.close()
root.destroy()
done()
