"""What the window says when work is done, so that nobody takes it for more than it is. And long paths in short fields."""
from window import *
import backup, first, style

q = lambda *n: os.path.join(WORK, *n)
photos, disk = q("Photos"), q("Disk")
os.makedirs(photos), os.makedirs(disk)
for k in range(3):
    noisy(320, 240, k=k).save(os.path.join(photos, f"a{k}.jpg"), quality=92)
Image.frombytes("RGB", (200, 150), os.urandom(90000)).save(os.path.join(photos, "noise.png"))  # nothing to win
shown = lambda: app.hint.winfo_ismapped() and app.hint_text["text"]


def work(word):
    press(word)
    return wait()


# -- next to the photos
app.add([photos]), wait(lambda: not app.adding)
check("nothing is said before", not shown())
work("Compress")
check("after packing: the originals are still there", app.hinted == "free" and "originals are still there" in shown(), shown())
check("Done says smaller, not saved", "smaller" in app.status.get() and "saved" not in app.status.get(), app.status.get())
root.geometry("980x400"), wait(lambda: False, .3)
line = next(w for w in app.hint.master.winfo_children() if w.winfo_class() == "TLabel")
check("all of it fits in the lowest window", line.winfo_rooty() + line.winfo_height() <= root.winfo_rooty() + root.winfo_height(), (line.winfo_rooty(), root.winfo_rooty(), root.winfo_height()))
root.geometry("980x580"), wait(lambda: False, .2)
check("the text is not cut", app.hint_text.winfo_reqwidth() <= app.hint_text.winfo_width() + 2, (app.hint_text.winfo_reqwidth(), app.hint_text.winfo_width()))
work("Check")
check("a check without packed files changes nothing", app.hinted == "free", app.hinted)
ANSWER["value"] = True
asked.clear(), app.hint_button.invoke(), wait()
check("its button frees space, after a question", len(moved) == 3 and any("Recycle Bin" in a for a in asked), (moved, asked))
check("and it goes away", not shown())
ANSWER["value"] = False
for p in moved:
    os.unlink(p)

# -- Restore without packed files
app.clear(), app.add([os.path.join(photos, "noise.png")]), wait(lambda: not app.adding)
work("Restore")
check("Restore says where the packed files are", "next to" in asked[0] and offered[-1][0] == "Add .fka files...", (asked, offered))

# -- into another folder, with files that are packed already
app.clear(), noisy(320, 240, k=7).save(os.path.join(photos, "new.jpg"), quality=92)
app.add([photos]), wait(lambda: not app.adding)
app.folder.set(disk)
work("Compress")
there = [n for _, _, l in os.walk(disk) for n in l]
check("only the new one is written there", there == ["new.jpg.fka"], there)
check("and it is said: 4 of 5 were not copied", app.hinted == "copy" and "not a full copy: 4 of 5" in shown() and "3 already packed, 1 can't be made smaller" in shown(), shown())
check("also in the list", state(os.path.join(photos, "a0.jpg.fka")) == "already packed, not copied", state(os.path.join(photos, "a0.jpg.fka")))
work("Check")
check("it stays after a check", app.hinted == "copy" and "4 OK" in app.status.get() or "3 OK" in app.status.get() and app.hinted == "copy", (app.hinted, app.status.get()))
opened = []
real, backup.Backups = backup.Backups, lambda *a: opened.append(a)
app.hint_button.invoke()
check("its button opens the backup", len(opened) == 1)
backup.Backups = real
app.tree.selection_set(app.items[os.path.join(photos, "new.jpg")][0]), root.update()
work("Compress")
check("only the chosen file is meant: nothing is missing", app.hinted == "free", (app.hinted, shown()))

check("the one that can't be smaller too", "not copied" in state(os.path.join(photos, "noise.png")), state(os.path.join(photos, "noise.png")))

# -- everything is packed already
app.clear()
check("Clear list takes it away", not shown())
app.add([os.path.join(photos, "a0.jpg.fka")]), wait(lambda: not app.adding)
work("Compress")
check("all packed: Compress says so and names the backup", "already packed" in asked[0] and "Backup" in asked[0] and disk in asked[0], asked)
app.clear(), app.add([os.path.join(disk, "Photos")]), wait(lambda: not app.adding)
app.add([os.path.join(photos, "new.jpg")]), wait(lambda: not app.adding)
work("Compress")
check("a packed file that is in that folder is not missed", app.hinted == "free" and state(next(p for p in app.items if options.packed(p))) == "already packed", (app.hinted, shown()))
check("inside: another folder with the same beginning is not", app_module.inside(r"C:\a\b", r"c:\A") and app_module.inside(r"X:\b", "X:\\") and not app_module.inside(r"C:\ab\c", r"C:\a"))
app.folder.set("")

# -- long paths
long = os.path.join("C:\\", *["a long folder name"] * 8)
e = backup.Edit(root, dict(backup.load()[0]) if backup.load() else dict(here="", there="", all=1), True)
e.vars["here"].set(long + r"\Photos"), e.vars["there"].set(long + r"\Disk")
wait(lambda: False, .3)
fields = [w for r in e.winfo_children()[0].winfo_children() for w in r.winfo_children() if w.winfo_class() == "TEntry"]
check("a long path shows its end", all(f.xview()[0] > 0 and f.xview()[1] == 1 for f in fields), [f.xview() for f in fields])
f = fields[0]
f.event_generate("<Enter>"), wait(lambda: False, .7)
tips = [w for w in f.winfo_children() if isinstance(w, tk.Toplevel)]
check("and all of it under the mouse", len(tips) == 1 and tips[0].winfo_children()[0]["text"] == long + r"\Photos", tips)
f.event_generate("<Leave>"), root.update()
check("which goes away again", not f.winfo_children())
f.focus_force(), f.icursor(3), f.xview_moveto(0), root.update()
f.event_generate("<Key>", keysym="x"), wait(lambda: False, .2)
check("typing in the middle stays there", e.vars["here"].get().startswith("C:\\x") and f.index("insert") == 4 and f.xview()[0] == 0, (e.vars["here"].get()[:9], f.index("insert"), f.xview()))
e.vars["there"].set("D:\\x"), wait(lambda: False, .2)
check("a short path is shown completely", fields[1].xview() == (0.0, 1.0), fields[1].xview())
e.destroy(), root.update()

# -- the first window
w = first.First(root, SOURCE, EXE, app.set, app_module.OPENER, lambda: None)
root.update()
words = [c["text"] for c in w.body.winfo_children() if c.winfo_class() == "TLabel"]
check("the first window says what the program does", any("smaller without losing anything" in t for t in words), words)
w.destroy()

# -- the tip after it
w = first.Tip(root, SOURCE)
root.update()
c = w.picture
words = [c.itemcget(i, "text") for i in c.find_all() if c.type(i) == "text"]
menu = open(os.path.join(SOURCE, "engine", "src", "bin", "fotarka-open", "menu.rs"), encoding="utf-8").read()
check("the tip shows the menu as it really is", "Fotarka" in words and all(t in words and f'"{t}"' in menu for t in first.Tip.CHOICES), words)
x1, y1, x2, y2 = c.bbox("all")
check("all of the drawing fits", x1 >= -1 and y1 >= -1 and x2 <= c.winfo_width() + 1 and y2 <= c.winfo_height() + 1, (c.bbox("all"), c.winfo_width(), c.winfo_height()))
w.event_generate("<Escape>"), root.update()
w.winfo_exists() and w.destroy()

# -- once for those who had Fotarka before
tips = lambda: [w for w in root.winfo_children() if isinstance(w, first.Tip)]
# -- while the question is open, hours can go by
late, names = q("Late"), [f"{k} photo.jpg" for k in ("good", "no fka", "other fka", "changed", "gone")]
os.makedirs(late)
for k, n in enumerate(names):
    noisy(320, 240, k=20 + k).save(os.path.join(late, n), quality=92)
app.clear(), app.add([late]), wait(lambda: not app.adding)
work("Compress")
L = {n: os.path.join(late, n) for n in names}


def meanwhile(title, text, **k):
    asked.append(text)
    os.rename(L["no fka photo.jpg"] + ".fka", q("away.fka"))
    with open(L["other fka photo.jpg"] + ".fka", "ab") as f:
        f.write(b"x")
    with open(L["changed photo.jpg"], "ab") as f:
        f.write(b"x")
    os.rename(L["gone photo.jpg"], q("gone.jpg"))
    return True


was, tools.messagebox.askyesno = tools.messagebox.askyesno, meanwhile
moved.clear(), asked.clear(), app.start("compare"), wait()
tools.messagebox.askyesno = was
check("only an original whose packed file is still there, unchanged, is removed", moved == [L["good photo.jpg"]] and set(app.items) >= {L[n] for n in names[1:]}, (moved, asked))
check("and that is said", len(asked) == 2 and asked[1].startswith("4 original(s) stay"), asked)

there = [False]
options.menu_there = lambda: there[0]
app.set["tip"] = ""
app.tip_once()
check("no tip while Fotarka isn't in the menu", not tips() and app.set["tip"] == "")
there[0] = True
app.tip_once(), app.tip_once(), root.update()
check("the tip comes once, and that is remembered", len(tips()) == 1 and "tip=1" in open(options.FILE, encoding="utf-8").read(), tips())
[w.destroy() for w in tips()]

root.destroy()
done()
