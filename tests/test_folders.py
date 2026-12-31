"""The windows for archives of whole folders."""
from window import *
import folders

made_up = os.path.join(WORK, "My film.dra")
pictures(os.path.join(made_up, "Media"))
os.makedirs(os.path.join(made_up, "empty"))
with open(os.path.join(made_up, "project.drp"), "wb") as f:
    f.write(b"project " * 5000)
facts = lambda top: {os.path.relpath(os.path.join(a, n), top): (sha(os.path.join(a, n)), os.stat(os.path.join(a, n)).st_mtime_ns) if n in fs else None for a, ds, fs in os.walk(top) for n in ds + fs}
before, out = facts(made_up), os.path.join(WORK, "out")
folders.messagebox.askyesno = lambda title, text, **k: (asked.append(text), True)[1]
idle = lambda w: lambda: not w.busy

app.folder.set(out)
CHOICE["value"] = None
app.add([made_up])
check("a .dra folder: asked, and Cancel adds nothing", len(asked) == 1 and "DaVinci" in asked[0] and not app.items, asked)
CHOICE["value"] = 1
app.add([made_up])
wait(lambda: not app.adding)
check("only its photos: as before", len(app.items) == 8, len(app.items))
app.clear()
CHOICE["value"] = 0
app.add([made_up])
wait(lambda: False, .3)
w = next(c for c in root.winfo_children() if isinstance(c, folders.Make))
check("one archive: the window has the folder", w.folder.get() == made_up and w.out.get() == out and not app.items)
w.start()
check("it works in the background", w.busy and str(w.keys[0]["state"]) == "disabled" and str(w.stopper["state"]) == "normal")
wait(idle(w))
file = os.path.join(out, "My film.dra.fka")
check("made, and said", "Done, and checked" in w.status.get() and os.path.exists(file) and facts(made_up) == before, w.status.get())
check("it is known as an archive, other files are not", folders.is_archive(file) and not folders.is_archive(os.path.join(made_up, "project.drp")))
w.start()
wait(idle(w))
check("again: it exists", "already exists" in w.status.get() and w.made == file, (w.status.get(), w.made))
w.folder.set(os.path.join(WORK, "gone"))
asked.clear()
w.start()
check("a folder that is not there", asked and not w.busy, asked)
w.folder.set("C:\\")
asked.clear()
w.start()
check("a whole drive is refused", asked and not w.busy, asked)
os.chmod(file, 0o600)
os.unlink(file)
w.folder.set(made_up)
w.start()
wait(lambda: False, .4)
w.halted()
wait(idle(w))
check("stopped: nothing is left", "Stopped" in w.status.get() and not os.listdir(out), (w.status.get(), os.listdir(out)))
w.start()
wait(idle(w))
check("and made after all", os.path.exists(file), w.status.get())
w.close()

app.add([file])
wait(lambda: not app.adding)
app.view(app.items[file][0])
c = next(c for c in root.winfo_children() if isinstance(c, folders.Contents))
wait(idle(c))
check("its contents: everything is in the list", set(c.rows) == set(before), set(c.rows) ^ set(before))
check("folders have their files below them", c.tree.parent(c.rows["Media\\big.jpg"]) == c.rows["Media"] and "9 file(s)" in c.status.get(), c.status.get())
back = os.path.join(WORK, "back")
os.makedirs(back)
folders.filedialog.askdirectory = lambda **k: back
asked.clear()
c.some()
check("nothing is chosen: said", asked and not c.busy)
c.tree.selection_set(c.rows["Media\\big.png"])
root.update()
check("the chosen files are counted", c.status.get().startswith("1 selected"), c.status.get())
c.some()
wait(idle(c))
check("one file is restored", facts(os.path.join(back, "My film.dra")).get("Media\\big.png") == before["Media\\big.png"] and len([v for v in facts(back).values() if v]) == 1, c.status.get())
back = os.path.join(WORK, "all back")
os.makedirs(back)
c.everything()
wait(idle(c))
check("everything is restored", facts(os.path.join(back, "My film.dra")) == before and "Restored" in c.status.get(), c.status.get())
c.check()
wait(idle(c))
check("checked", "good" in c.status.get(), c.status.get())
c.destroy()

app.folder.set(os.path.join(WORK, "by the list"))
ANSWER["value"] = True
press("Restore")
wait()
check("the list restores archives too", facts(os.path.join(WORK, "by the list", "My film.dra")) == before, state(file))
press("Check")
wait()
check("and checks them", worked() == {file} and app.items[file][0] and "bad" not in app.tags(app.items[file][0]), state(file))
with open(os.path.join(WORK, "bad.dra.fka"), "wb") as f:
    f.write(open(file, "rb").read()[:3000])
c = folders.Contents(root, EXE, app.set, os.path.join(WORK, "bad.dra.fka"))
wait(idle(c))
check("a damaged archive: said, no crash", "damaged" in c.status.get() and not c.rows, c.status.get())
c.destroy()

# -- single .fka files
CHOICE["value"] = 0
trip = os.path.join(WORK, "Trip")
os.makedirs(os.path.join(trip, "Day 2"))
noisy(900, 600).save(os.path.join(trip, "a.jpg"), quality=90), noisy(700, 500, k=2).save(os.path.join(trip, "Day 2", "b.png"))
with open(os.path.join(trip, "words.txt"), "wb") as f:
    f.write(b"words " * 900)
fka("pack", trip)
want = {os.path.relpath(p, trip): sha(p) for p in (os.path.join(trip, "a.jpg"), os.path.join(trip, "Day 2", "b.png"))}
[os.unlink(os.path.join(trip, p)) for p in want]
single = [os.path.join(trip, p + ".fka") for p in want]
app.folder.set("")
app.clear()
app.add(single)
wait(lambda: not app.adding)
j = app.join()
check("the window for single files: a name is proposed", j.out.get() == os.path.join(trip, "Trip.fka") and "2 file(s)" in j.status.get(), (j.out.get(), j.status.get()))
j.out.set(os.path.join(WORK, "Joined"))
said = []
j.status.trace_add("write", lambda *_: said.append(j.status.get()))
j.start()
wait(idle(j))
made = os.path.join(WORK, "Joined.fka")
check("one archive, and said", j.title() == "One archive from selected files" and j.made == made and "Done, and checked: 2 file(s)" in j.status.get() and all(map(os.path.exists, single)), j.status.get())
got = lambda p: (fka("unpack", "-o", os.path.join(WORK, "g"), p), {k: v[0] for k, v in facts(os.path.join(WORK, "g", os.path.basename(p)[:-4])).items() if v}, shutil.rmtree(os.path.join(WORK, "g")))[1]
check("with the originals in it", got(made) == want)
j.start()
wait(idle(j))
check("the same name again: refused", "already exists" in j.status.get() and not j.made, j.status.get())
j.close()
state_ = sha(single[0])
with open(os.path.join(WORK, "broken.jpg.fka"), "wb") as f:
    f.write(open(single[0], "rb").read()[:9000])
j = folders.Join(root, EXE, app.set, [single[1], os.path.join(WORK, "broken.jpg.fka")])
j.out.set(os.path.join(WORK, "No.fka"))
j.start()
wait(idle(j))
check("a damaged one is named", "No archive was made" in j.status.get() and "broken.jpg.fka" in j.status.get() and not os.path.exists(os.path.join(WORK, "No.fka")), j.status.get())
j.close()
os.makedirs(os.path.join(WORK, "Few"))
few = [os.path.join(WORK, "Few", n) for n in ("one.jpg", "two.png", "words.txt")]
noisy(800, 500, k=1).save(few[0], quality=91), noisy(400, 300, k=3).save(few[1]), shutil.copy2(os.path.join(trip, "words.txt"), few[2])
j = app.join(few + single[:1])
check("photos that are not packed: the text says so", "Packs these files" in " ".join(str(c.cget("text")) for c in j.body.winfo_children() if c.winfo_class() == "TLabel"))
j.out.set(os.path.join(WORK, "Few.fka"))
j.start()
wait(idle(j))
check("chosen files of any kind, and a .fka, in one archive", "4 file(s)" in j.status.get() and "is left" in j.status.get() and "Your files are still there" in j.status.get() and
      got(os.path.join(WORK, "Few.fka")) == {**{"Few\\" + os.path.basename(p): sha(p) for p in few}, "Trip\\a.jpg": want["a.jpg"]}, (j.status.get(), got(os.path.join(WORK, "Few.fka"))))
j.close()
app.clear()
app.add(few[:2])
wait(lambda: not app.adding)
app.tree.selection_set(app.items[few[1]][0])
j = app.join()
check("only what is chosen in the list", j.paths == few[1:2], j.paths)
j.close()
app.tree.selection_set()
j = app.join()
check("nothing chosen: all of the list", sorted(j.paths) == few[:2], j.paths)
j.close()
questions = []
ask_was = folders.style.ask
folders.style.ask = lambda parent, title, text, choices: (questions.append(text), CHOICE["value"])[1]
for value, inside in ((0, {**want, "words.txt": sha(os.path.join(trip, "words.txt"))}), (1, {k + ".fka": sha(os.path.join(trip, k + ".fka")) for k in want} | {"words.txt": sha(os.path.join(trip, "words.txt"))})):
    CHOICE["value"] = value
    w = folders.Make(root, EXE, app.set, trip, os.path.join(WORK, f"made {value}"))
    w.start()
    wait(lambda: w.made or "Not archived" in w.status.get())
    wait(idle(w))
    check(f"a folder with .fka files: asked, answer {value}", len(questions) == value + 1 and ".fka files (2)" in questions[-1] and got(os.path.join(WORK, f"made {value}", "Trip.fka")) == inside, (questions, w.status.get()))
    w.close()
CHOICE["value"] = 0
c = folders.Contents(root, EXE, app.set, made)
wait(idle(c))
folders.tools.recycle = lambda paths, hwnd=0: [os.unlink(p) for p in paths] and True
shutil.copy2(single[0], os.path.join(WORK, "new.jpg.fka"))
c.add([os.path.join(WORK, "new.jpg.fka")], "Day 2")
wait(lambda: not c.busy and "Added" in c.status.get(), 20)
check("added to an archive: asked, and in it as the original", "new.jpg" in str(list(c.rows)) and "Day 2\\new.jpg" in c.rows and sum("How should they be" in q for q in questions) == 3, (list(c.rows), c.status.get(), questions))
c.add([os.path.join(WORK, "new.jpg.fka")], "Day 2")
wait(lambda: not c.busy and any("already in the archive (" in q for q in questions), 20)
wait(lambda: not c.busy and "Added" in c.status.get(), 20)
check("the same once more: replaced, still as the original", "Day 2\\new.jpg" in c.rows and "Day 2\\new.jpg.fka" not in c.rows and got(made)["Day 2\\new.jpg"] == want["a.jpg"], list(c.rows))
c.close()

# -- the originals go to the Recycle Bin afterwards. Here they are really deleted, to keep the Recycle Bin of this computer clean
moved = []
folders.tools.recycle = lambda paths, hwnd=0: (moved.append(list(paths)), [shutil.rmtree(p) if os.path.isdir(p) else os.unlink(p) for p in paths], paths)[2]
set_ = lambda name: os.path.join(WORK, "free", name)


def make(name, on=True, answer=0, join=False, during=None, bin=True):
    """A folder is archived. `during`: happens while the question is open."""
    moved.clear(), questions.clear()
    shutil.rmtree(set_(name), ignore_errors=True), os.makedirs(os.path.join(set_(name), "empty"))
    noisy(400, 300).save(os.path.join(set_(name), "x.jpg"), quality=90)
    with open(os.path.join(set_(name), "y.txt"), "wb") as f:
        f.write(b"words " * 700)
    folders.tools.has_bin = lambda p: bin
    folders.style.ask = lambda parent, title, text, choices: (questions.append(text), during and during(), answer)[2]
    files = [os.path.join(set_(name), n) for n in ("x.jpg", "y.txt")]
    w = folders.Join(root, EXE, app.set, files) if join else folders.Make(root, EXE, app.set, set_(name))
    if on:
        w.free.set("1")
    w.start()
    wait(lambda: w.made or "rchive" in w.status.get() and not w.busy)
    wait(idle(w))
    return w


w = make("Off", on=False)
check("off, unless it is chosen: nothing is asked, nothing goes", app.set["free_archive"] == "0" and folders.options.DEFAULTS["free_archive"] == "0" and w.free.get() == "0" and not questions and os.path.exists(set_("Off")) and w.made, w.status.get())
check("but a button is there for it", str(w.keys[2]["state"]) == "normal")
answer_was, folders.style.ask = folders.style.ask, lambda *a: (questions.append(a[2]), None)[1]
w.keys[2].invoke()
wait(idle(w))
check("asked, and Cancel keeps all", len(questions) == 1 and "2 original(s)" in questions[0] and "only copy" in questions[0] and not moved and "stay where they are" in w.status.get(), (questions, w.status.get()))
w.close()
w = make("On")
check("on: compared, asked, and the folder is moved", moved == [[set_("On")]] and "in the Recycle Bin" in w.status.get() and os.path.exists(w.made) and str(w.keys[2]["state"]) == "disabled", (moved, w.status.get()))
check("the archive gives it back", set(got(w.made)) == {"x.jpg", "y.txt"})
w.close()
w = make("Late", during=lambda: open(os.path.join(set_("Late"), "new.txt"), "w").close())
check("a new file while it asks: the folder stays", not moved and "has changed in the meantime" in w.status.get() and os.path.exists(set_("Late")), w.status.get())
w.close()
w = make("Lost", during=lambda: os.unlink(set_("Lost") + ".fka"))
check("the archive is gone while it asks: the folder stays", not moved and "has changed in the meantime" in w.status.get() and os.path.exists(set_("Lost")), w.status.get())
w.close()
w = make("Edit", on=False)
with open(os.path.join(set_("Edit"), "y.txt"), "ab") as f:
    f.write(b"more")
w.free_up()
wait(idle(w))
check("changed after the archive was made: not even asked, and it is named", not questions and not moved and "y.txt" in w.status.get(), (questions, w.status.get()))
w.close()
w = make("Server", bin=False)
check("no Recycle Bin: all stays, and it is said", not questions and not moved and "no Recycle Bin" in w.status.get(), w.status.get())
w.close()
w = make("Stop", on=False)
w.free_up()
w.halted()
wait(idle(w))
check("stopped: all stays, and the archive too", not moved and "stay where they are" in w.status.get() and os.path.exists(w.made), w.status.get())
w.close()
w = make("Few", join=True)
check("chosen files: only these go, their folder and the archive in it stay", moved == [[os.path.join(set_("Few"), n) for n in ("x.jpg", "y.txt")]] and sorted(os.listdir(set_("Few"))) == ["Few.fka", "empty"] and "2 original(s) are now in the Recycle Bin" in w.status.get(), (moved, w.status.get(), os.listdir(set_("Few"))))
w.close()
w = make("Part", join=True, during=lambda: open(os.path.join(set_("Part"), "y.txt"), "ab").write(b"!"))
check("one is changed while it asks: that one stays", moved == [[os.path.join(set_("Part"), "x.jpg")]] and "1 stayed where they were" in w.status.get(), (moved, w.status.get()))
w.close()
app.set["free_archive"] = "1"
w = folders.Make(root, EXE, app.set, set_("Off"))
check("the option turns it on for new windows", w.free.get() == "1")
w.close()

# -- a second copy
app.set["free_archive"], app.set["remember"] = "0", "1"
other = os.path.join(WORK, "other drive")
folders.tools.has_bin = lambda p: True


def two(name, free, folder, answer=0, during=None):
    moved.clear(), questions.clear()
    os.makedirs(set_(name))
    noisy(400, 300).save(os.path.join(set_(name), "x.jpg"), quality=90)
    folders.style.ask = lambda parent, title, text, choices: (questions.append(text), during and during(), answer)[2]
    w = folders.Make(root, EXE, app.set, set_(name))
    w.free.set(free), w.second.set(folder)
    w.start()
    wait(lambda: w.made or not w.busy)
    wait(idle(w))
    return w


w = two("Copy", "0", other)
there = os.path.join(other, "Copy.fka")
check("a second copy, the same", os.path.exists(there) and sha(there) == sha(w.made) and "Second copy, read back" in w.status.get() and "same drive" in w.status.get() and not moved, w.status.get())
check("the folder is remembered", app.set["second"] == other and folders.Make(root, EXE, app.set, "").second.get() == other)
w.close()
w = two("Both", "1", other)
check("with freeing: the question says that there are two", "second copy" in questions[0] and moved == [[set_("Both")]] and os.path.exists(os.path.join(other, "Both.fka")) and "Its second copy" in w.status.get(), (questions, w.status.get()))
w.close()
gone_ = next(d for d in "QRSTXYZ" if d + ":\\" not in os.listdrives()) + ":\\Backup"
w = two("Alone", "1", gone_)
check("no second copy: not asked, the originals stay, and it is said", not questions and not moved and "NO second copy" in w.status.get() and "can't be reached" in w.status.get() and os.path.exists(set_("Alone")) and os.path.exists(w.made), w.status.get())
w.close()
w = two("Beside", "1", os.path.join(WORK, "free"))
check("the folder of the archive itself is no second place", not moved and "itself" in w.status.get(), w.status.get())
w.close()
with open(os.path.join(other, "Taken.fka"), "wb") as f:
    f.write(b"something else")
w = two("Taken", "0", other)
check("another file has that name: it stays, the copy gets a number", open(os.path.join(other, "Taken.fka"), "rb").read() == b"something else" and sha(os.path.join(other, "Taken (2).fka")) == sha(w.made), w.status.get())
w.close()
w = two("Late copy", "1", other, during=lambda: os.unlink(os.path.join(other, "Late copy.fka")))
check("the copy is gone while it asks: the originals stay", not moved and "has changed in the meantime" in w.status.get(), w.status.get())
w.close()
# -- a message of any window needs that window: none of its own names may hide what Tk calls so
import inspect, small, search, survey, versions, watch, first, jobs, backup
windows = {c for m in (folders, tools, small, search, survey, versions, watch, first, jobs, backup) for c in vars(m).values() if inspect.isclass(c) and issubclass(c, tk.Toplevel) and c is not tk.Toplevel}
hidden = [(c.__name__, n) for c in windows for n in ("state", "title", "geometry", "withdraw", "deiconify", "update", "bind", "winfo_toplevel") if getattr(c, n) is not getattr(tk.Toplevel, n) or f"self.{n} = " in inspect.getsource(c)]
check("no window hides a name that messages need", len(windows) > 10 and not hidden, (len(windows), hidden))
w = folders.Make(root, EXE, app.set, "")
root.update()
asked.clear()
w.folder.set("")
w.start()
check("an archive without a folder: said, and nothing breaks", asked and "Choose a folder first" in asked[0] and style.shown(w) is w, asked)
w.destroy()

root.destroy()
done()
