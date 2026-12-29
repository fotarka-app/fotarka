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
check("again: it exists", "exists already" in w.status.get() and w.made == file, (w.status.get(), w.made))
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
check("the chosen files are counted", c.status.get().startswith("1 chosen"), c.status.get())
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
check("one archive, and said", j.title() == "One archive from .fka files" and j.made == made and "Done, and checked: 2 file(s)" in j.status.get() and all(map(os.path.exists, single)), j.status.get())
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
questions = []
ask_was = folders.style.ask
folders.style.ask = lambda parent, title, text, choices: (questions.append(text), CHOICE["value"])[1]
for value, inside in ((0, {**want, "words.txt": sha(os.path.join(trip, "words.txt"))}), (1, {k + ".fka": sha(os.path.join(trip, k + ".fka")) for k in want} | {"words.txt": sha(os.path.join(trip, "words.txt"))})):
    CHOICE["value"] = value
    w = folders.Make(root, EXE, app.set, trip, os.path.join(WORK, f"made {value}"))
    w.start()
    wait(lambda: w.made or "Not archived" in w.status.get())
    wait(idle(w))
    check(f"a folder with .fka files: asked, answer {value}", len(questions) == value + 1 and "2 of these files" in questions[-1] and got(os.path.join(WORK, f"made {value}", "Trip.fka")) == inside, (questions, w.status.get()))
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
wait(lambda: not c.busy and any("in the archive already" in q for q in questions), 20)
wait(lambda: not c.busy and "Added" in c.status.get(), 20)
check("the same once more: replaced, still as the original", "Day 2\\new.jpg" in c.rows and "Day 2\\new.jpg.fka" not in c.rows and got(made)["Day 2\\new.jpg"] == want["a.jpg"], list(c.rows))
c.close()
root.destroy()
done()
