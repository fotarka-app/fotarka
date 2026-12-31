"""The list of all archives: searching in it, adding to one of them, and files that are archived already."""
from window import *
import catalogue, folders, search

q = lambda *n: os.path.join(WORK, *n)
idle = lambda w: lambda: not w.busy
answers = []
style.ask = lambda parent, title, text, choices: (asked.append(text), offered.append(choices), answers.pop(0) if answers else None)[2]
folders.messagebox.askyesno = lambda title, text, **k: (asked.append(text), True)[1]
search.messagebox.showinfo = lambda title, text, **k: asked.append(text)


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
    return path


def child(kind):
    return next((c for c in root.winfo_children() if isinstance(c, kind)), None)


# -- two archives
one, two = q("Trip"), q("Birthday")
for k, top in enumerate((one, two)):
    os.makedirs(os.path.join(top, "Day 1"))
    noisy(600, 400, k=k + 3).save(os.path.join(top, "Day 1", f"IMG_{k}.jpg"), quality=90)
    write(os.path.join(top, "notes.txt"), f"notes {k} ".encode() * 300)
os.utime(os.path.join(one, "Day 1", "IMG_0.jpg"), (1_700_000_000, 1_700_000_000))  # 2023-11-14
w = folders.Make(root, EXE, app.set, one)
w.start()
wait(idle(w))
check("a new archive is known at once", [a.name for a in catalogue.load()] == ["Trip"] and len(catalogue.load()[0].rows()) == 2, w.status.get())
w.close()
fka("archive", two)
a, b = one + ".fka", two + ".fka"
before = sha(a), sha(b)
c = folders.Contents(root, EXE, app.set, b)
wait(idle(c))
c.close()
check("one that was opened too, the newest first", [x.name for x in sorted(catalogue.load(), key=lambda x: x.name)] == ["Birthday", "Trip"])
all = catalogue.find(catalogue.load())
check("both are there", [x.state for x in all] == ["here"] * 2 and {x.now for x in all} == {a, b}, [(x.state, x.now) for x in all])
check("the date and the checksum are those of the original", next(r for x in all for r in x.rows() if r[0].endswith("IMG_0.jpg"))[2:] == (1_700_000_000, sha(os.path.join(one, "Day 1", "IMG_0.jpg"))), all[0].rows())

# -- searching
s = search.Search(root, EXE, app.set)
wait(lambda: s.all is not None)
check("nothing is shown before a word is typed", not s.known and "4 file(s) in 2 archive(s)" in s.status.get(), s.status.get())


def look(word):
    s.word.set(word)
    wait(lambda: not s.timer and False, .6)
    return sorted(r[1][0] for r in s.known.values())


check("a part of a name, small letters or not", look("img") == ["Day 1\\IMG_0.jpg", "Day 1\\IMG_1.jpg"], look("img"))
check("two words, one of them the archive", look("trip .txt") == ["notes.txt"], look("trip .txt"))
check("a date", look("2023-11") == ["Day 1\\IMG_0.jpg"], look("2023-11"))
check("nothing", look("nowhere") == [] and "0 file(s)" in s.status.get())
look("img_1")
s.tree.selection_set(next(iter(s.known)))
root.update()
check("it says where it is", b in s.status.get(), s.status.get())
s.open()
c = child(folders.Contents)
wait(idle(c))
check("shown in its archive", c.path == b and [c.paths[r] for r in c.tree.selection()] == ["Day 1\\IMG_1.jpg"])
c.close()

# -- a drive that is away
x = catalogue.load()[0]
real = catalogue.volume
catalogue.volume = lambda drive: ("", "")
away = catalogue.find(catalogue.load())
check("its disk is not connected", [y.state for y in away] == ["away"] * 2 and "Not connected" in away[0].place(), [y.state for y in away])
s2 = search.Search(root, EXE, app.set)
wait(lambda: s2.all is not None)
s2.word.set("img")
wait(lambda: False, .6)
check("found all the same", len(s2.known) == 2 and "can't be reached" in s2.status.get(), s2.status.get())
asked.clear()
s2.tree.selection_set(next(iter(s2.known)))
s2.open()
check("but not opened, and said", asked and "Not connected" in asked[0] and not child(folders.Contents), asked)
s2.destroy()
catalogue.volume = lambda drive: ("Disk", x.serial) if drive.upper() == "Q:" else ("", "")
drives, os.listdrives = os.listdrives, lambda: ["Q:\\"]
there, os.path.isfile = os.path.isfile, lambda p: p.upper().startswith("Q:") or there(p)
moved_ = catalogue.find(catalogue.load())
check("the same disk with another letter is found", [y.state for y in moved_] == ["here"] * 2 and moved_[0].now[:2] == "Q:", [y.now for y in moved_])
catalogue.volume, os.listdrives, os.path.isfile = real, drives, there

# -- changed elsewhere
fka("add", a, write(q("later.txt"), b"later " * 200))
for f in os.listdir(WORK):
    if "(before)" in f:
        os.unlink(q(f))
all = search.ready(EXE)
check("changed by another program: read again", any(r[0] == "later.txt" for y in all for r in y.rows()))
write(os.path.join(catalogue.FOLDER, "broken.tsv"), b"\xff{")
check("a damaged list is left out", len(catalogue.load()) == 2)

# -- adding to one of them
s.destroy()
new = noisy(500, 300, k=9)
new.save(q("New.jpg"), quality=90)
k = app.join_known([q("New.jpg")])
wait(lambda: k.known)
check("choose an archive: both are offered", {y.name for y in k.known.values()} == {"Trip", "Birthday"} and "New.jpg" in str([l.cget("text") for l in k.body.winfo_children() if l.winfo_class() == "TLabel"]))
k.tree.selection_set(next(r for r, y in k.known.items() if y.name == "Trip"))
asked.clear()
answers.append(None)
k.open()
c = child(folders.Contents)
wait(lambda: asked)
wait(idle(c))
check("asked before it is changed, and Cancel changes nothing", c.path == a and "Add \"New.jpg\"" in asked[0] and "New.jpg" not in c.rows and not child(search.Known), asked)
answers.append(0)
c.add([q("New.jpg")], "")
wait(lambda: not c.busy and "New.jpg" in c.rows)
check("added", "New.jpg" in c.rows and "Added, and checked" in c.status.get(), c.status.get())
c.close()
check("and the list knows it", any(r[0] == "New.jpg" for y in catalogue.load() for r in y.rows()))

# -- finding and forgetting
[os.unlink(q(f)) for f in os.listdir(WORK) if "(before)" in f]  # the test has no Recycle Bin
for y in catalogue.load():
    catalogue.forget(y)
k = search.Known(root, EXE, app.set)
wait(lambda: "No archives are known" in k.status.get())
check("nothing is known", not k.known, k.status.get())
folders.filedialog.askdirectory = lambda **o: WORK
k.look_in()
wait(idle(k))
check("found in a folder", {y.name for y in k.known.values()} == {"Trip", "Birthday"} and "2 archive(s) found" in k.status.get(), k.status.get())
answers.append(0)
name = k.chosen().name
k.forget()
wait(lambda: len(k.known) == 1)
check("one is forgotten, and stays where it is", len(k.known) == 1 and name not in {y.name for y in k.known.values()} and os.path.exists(a) and os.path.exists(b))
k.look_in()
wait(idle(k))
k.destroy()

# -- what is archived already
gone = []


def recycle(paths, window=0):
    gone.extend(paths)
    [os.unlink(p) for p in paths]
    return paths


tools.recycle, tools.has_bin = recycle, lambda p: True
box = q("box")
photo = os.path.join(two, "Day 1", "IMG_1.jpg")
write(os.path.join(box, "sub", "another name.jpg"), open(photo, "rb").read())
other = bytearray(open(photo, "rb").read())
other[len(other) // 2] ^= 1
write(os.path.join(box, "one bit.jpg"), other)
write(os.path.join(box, "new.txt"), b"never archived")
write(os.path.join(box, "empty.txt"), b"")
shutil.copy2(photo, os.path.join(box, "single.jpg"))
fka("pack", os.path.join(box, "single.jpg"))
os.unlink(os.path.join(box, "single.jpg"))
shutil.copy2(b, os.path.join(box, "Copy.fka"))
state = {f: sha(f) for a_, _, fs in os.walk(box) for f in [os.path.join(a_, n) for n in fs]}
t = search.Twice(root, EXE, app.set, box)
t.look()
wait(idle(t))
check("found by what is in them: under another name, and as a single .fka", {os.path.basename(f[0]) for f in t.found.values()} == {"another name.jpg", "single.jpg.fka"}, ([f[0] for f in t.found.values()], t.status.get()))
check("nothing is changed by looking", {f: sha(f) for f in state} == state and "2 of 6 file(s)" in t.status.get(), t.status.get())
asked.clear()
t.remove()
wait(idle(t))
check("asked, and Cancel keeps all", len(asked) == 1 and "just been restored from the archive" in asked[0] and not gone and "stay where they are" in t.status.get(), (asked, t.status.get()))
# one is changed while the question is open
style.ask = lambda parent, title, text, choices: (open(os.path.join(box, "sub", "another name.jpg"), "ab").write(b"!"), 0)[1]
t.remove()
wait(idle(t))
check("one that was changed while it asked stays", [os.path.basename(p) for p in gone] == ["single.jpg.fka"] and os.path.exists(os.path.join(box, "sub", "another name.jpg")) and "1 stay" in t.status.get(), (gone, t.status.get()))
gone.clear()
write(os.path.join(box, "sub", "another name.jpg"), open(photo, "rb").read())
t.look()
wait(idle(t))
style.ask = lambda parent, title, text, choices: (asked.append(text), 0)[1]
d = bytearray(open(b, "rb").read())
whole = bytes(d)
r = next(l.split("\t") for l in subprocess.run([EXE, "list", b], capture_output=True, encoding="utf-8").stdout.splitlines() if l.endswith("IMG_1.jpg"))
d[len(d) // 3] ^= 255
write(b, d)
asked.clear()
t.remove()
wait(idle(t))
check("a damaged archive: nothing goes, nothing is asked", not gone and not asked and "stay where they are" in t.status.get() and "damaged" in t.status.get(), (gone, asked, t.status.get()))
write(b, whole)
t.look()
wait(idle(t))
t.remove()
wait(idle(t))
check("and now it goes", [os.path.basename(p) for p in gone] == ["another name.jpg"] and not t.found, (gone, t.status.get()))
check("all else is there", sorted(os.listdir(box)) == ["Copy.fka", "empty.txt", "new.txt", "one bit.jpg", "sub"], os.listdir(box))
t.halt.set()
t.destroy()
root.destroy()
done()
