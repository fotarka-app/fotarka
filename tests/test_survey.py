"""The test with own photos, the overview of what is not packed, the link to new versions, and what screen readers are told."""
from window import *
import access, ctypes, options, style, survey

for m in (survey.messagebox,):
    m.showinfo = lambda title, text, **k: asked.append(text)
p = os.path.join(WORK, "My photos")
pictures(p)
os.makedirs(os.path.join(p, "sub"))
q = lambda *n: os.path.join(p, *n)
for n in range(5):
    noisy(300 + 40 * n, 300, k=n).save(q("sub", f"n{n}.png"))
with open(q("sub", "text.jpg"), "wb") as f:
    f.write(b"only words " * 400)
stats = os.path.join(options.FOLDER, "history.tsv")
app.set["take_other"] = "1"
tree = lambda: {os.path.join(d, f): (sha(os.path.join(d, f)), os.stat(os.path.join(d, f)).st_mtime_ns) for d, _, fs in os.walk(p) for f in fs}
before, temp = tree(), lambda: {f for f in os.listdir(tempfile.gettempdir()) if f.startswith("fotarka_trial_")}
temps = temp()

# -- test with own photos
w = survey.Trial(root, EXE, app.set, "8", p)
w.version = app_module.TITLE
w.most.set("3 files"), w.start(), wait(lambda: not w.busy)
t = w.total()
cells = {w.tree.item(r, "text"): w.tree.item(r, "values") for r in w.tree.get_children()}
check("three of every kind", int(cells["PNG"][0]) == 3 and t["wrong"] == 0 and t["good"] >= 5, (cells, w.status.get()))
check("the camera is named", any("T1" in k for k in cells), list(cells))
check("the originals are the same, also their dates", tree() == before)
check("the statistics don't count it", not os.path.exists(stats))
check("nothing stays in the temporary folder", temp() == temps, temp() - temps)
text = w.text()
check("the result has no names of files or folders", app_module.TITLE in text and "PNG" in text and not any(x in text for x in ("My photos", "sub", "n0.png", "été", WORK)), text)
w.most.set("all files"), w.start(), wait(lambda: not w.busy)
check("all files", w.total()["good"] + w.total()["kept"] + w.total()["wrong"] == len(before), (w.total(), len(before), w.bad))
real = survey.digest
survey.digest = lambda f: b"other" if "back" in f and f.endswith(".png") else real(f)
w.most.set("3 files"), w.start(), wait(lambda: not w.busy)
check("a file that comes back different is found", w.total()["wrong"] >= 1 and "NOT THE SAME" in w.status.get(), w.status.get())
survey.digest = real
space = survey.shutil.disk_usage
survey.shutil.disk_usage = lambda f: shutil._ntuple_diskusage(10 ** 9, 10 ** 9, 10 ** 6)
w.start(), wait(lambda: not w.busy)
check("a full temporary drive is said", "enough space" in w.status.get() and temp() == temps, w.status.get())
survey.shutil.disk_usage = space
w.most.set("all files"), w.start(), wait(lambda: w.sums or not w.busy), w.stop(), wait(lambda: not w.busy)
check("Stop works, and cleans up", temp() == temps and str(w.go["state"]) == "normal", (w.status.get(), temp() - temps))
w.folder.set(WORK + "\\nothing"), asked.clear(), w.start()
check("a folder that isn't there", asked and not w.busy)
w.destroy()

# -- what is not packed
added = []
w = survey.Overview(root, EXE, app.set, "", "8", added.extend, p)
w.start(), wait(lambda: not w.busy)
n = len(before)
check("nothing is packed yet", f"0 file(s) packed, {n} not packed yet" in w.status.get() and "You could save" not in w.status.get() and "Measure" in w.status.get(), w.status.get())
w.destroy()
app.add([p]), wait(lambda: not app.adding), press("Compress"), wait()
packed = [e for e in seen if e[0] == "ok"]
os.unlink(q("sub", "n0.png"))
noisy(200, 210).save(q("sub", "later.png"))
w = survey.Overview(root, EXE, app.set, "", "8", added.extend, p)
w.start(), wait(lambda: not w.busy)
rows = {w.tree.item(r, "text"): (r, w.tree.item(r, "values")) for r in w.tree.get_children()}
check("packed files count, also without their original", w.status.get().startswith(f"{len(packed)} file(s) packed"), (w.status.get(), len(packed)))
check("folders with their names", {"sub", "été 2026", "(in the folder itself)"} == set(rows), list(rows))
w.tree.selection_set(rows["sub"][0]), root.update()
check("the chosen folder: only what is not packed", q("sub", "later.png") in w.those() and not any("n1.png" in x for x in w.those()), w.those())
check("a guess from what was packed before", "about" in str(rows["sub"][1]), rows)
those = w.those()
w.to_list()
check("add to the list", added == those)
out = os.path.join(WORK, "Packed")
fka("pack", "-o", out, p)
w = survey.Overview(root, EXE, app.set, out, "8", added.extend, p)
w.start(), wait(lambda: not w.busy)
check("packed files in another folder count", int(w.status.get().split()[0]) >= len(packed), w.status.get())
w.destroy()

# -- a new version
opened = []
app_module.os.startfile, real = (lambda x: opened.append(x)), os.startfile
ANSWER["value"] = False
asked.clear(), app.new_version()
check("No doesn't go online", not opened and app_module.TITLE in asked[0])
ANSWER["value"] = True
app.new_version()
check("Yes opens the page", opened == ["https://github.com/fotarka-app/fotarka/releases/latest"])
app_module.os.startfile = real

# -- screen readers
said = []
if access.speaker:
    notify = access.speaker.notify
    access.speaker.notify = lambda e, h, *a: (said.append((e, h)), notify(e, h, *a))[1]
check("Windows takes names from us", access.speaker is not None)
root.deiconify(), root.focus_force(), wait(lambda: False, .3)
b = app.buttons[0]
b.focus_set(), wait(lambda: False, .2)
told = lambda c: access.told[str(c)][1]
check("a button: name, kind, focus", told(b)[access.NAME] == "Add files..." and told(b)[access.ROLE] == 0x2B and (access.FOCUS, b.winfo_id()) in said, access.told.get(str(b)))
app.tree.focus_set(), wait(lambda: False, .2)
first = app.tree.get_children()[0]
check("the list begins with its first row", "of " in told(app.tree)[access.NAME2], told(app.tree))
app.tree.focus(first), app.tree.selection_set(first), wait(lambda: False, .2)
check("a list: the row, its columns, where it is", "Result" in told(app.tree)[access.NAME] and f"1 of {len(app.items)}" in told(app.tree)[access.NAME], told(app.tree))
said.clear()
app.tree.event_generate("<Down>"), app.tree.event_generate("<KeyRelease-Down>"), wait(lambda: False, .2)
check("the next row is said", f"2 of {len(app.items)}" in told(app.tree)[access.NAME] and (access.NAME_CHANGE, app.tree.winfo_id()) in said, (told(app.tree), said))


m = ctypes.windll.kernel32.CreateMutexW(None, False, "NarratorRunning")  # as if Narrator was running
said.clear(), b.focus_set(), wait(lambda: False, .2)
check("Narrator is told about the focus in its own way", (access.LIVE_CHANGE, b.winfo_id()) in said, said)
ctypes.windll.kernel32.CloseHandle(ctypes.c_void_p(m))
said.clear(), app.buttons[1].focus_set(), wait(lambda: False, .2)
check("others are not told twice", ctypes.windll.kernel32.OpenMutexW(0x100000, False, "NarratorRunning") or [e for e, _ in said].count(access.LIVE_CHANGE) == 0, said)


def nameless(top):
    out, todo = [], [top]
    while todo:
        c = todo.pop()
        todo += [x for x in c.winfo_children() if not isinstance(x, tk.Menu)]
        if c.winfo_class() in access.ROLES and c.winfo_class() not in ("TLabel",) and not access.name_of(c):
            out.append(str(c))
    return out


import backup
backup.save([dict(backup.new(), here=p, there=out)])
for name, make in dict(main=lambda: root, options=lambda: options.Options(root, app.set, app_module.OPENER, lambda: None), backup=lambda: backup.Backups(root, EXE), trial=lambda: survey.Trial(root, EXE, app.set, "8"),
                       overview=lambda: survey.Overview(root, EXE, app.set, "", "8", None), cache=lambda: tools.Cache(root, EXE), statistics=lambda: tools.Statistics(root), schedule=lambda: tools.Schedule(root, app.set)).items():
    x = make()
    wait(lambda: False, .1)
    check(f"everything has a name: {name}", not nameless(x), nameless(x))
    if x is not root and x is not None:
        x.destroy()
said.clear()
app.status.set("Something new to say"), wait(lambda: False, .1)
check("news are said", any(e == access.LIVE_CHANGE for e, _ in said), said)
said.clear()
for k in range(50):
    app.status.set(f"Something new to say {k}")
check("counting is not said every time", len(said) <= 1, len(said))
done()
