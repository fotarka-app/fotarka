"""The window: places, sorting, the menu of the list, colours, statistics, and files that are dropped during work."""
from window import *
import ctypes, threading, types
import jobs, style

real_info = app_module.messagebox.Message(root, title="Fotarka test message", message="Test", type="ok").show
d = os.path.join(WORK, "p")
os.makedirs(d)
for n, wide in enumerate((300, 200, 500, 400)):
    noisy(wide, 240, k=n).save(os.path.join(d, f"{n}.jpg"), quality=92)
p = lambda n: os.path.join(d, f"{n}.jpg")
names = lambda: [os.path.basename(app.path_of(r)) for r in app.tree.get_children()]
row = lambda path: app.items[path][0]

# -- sizes
check("sizes from bytes to GB", [style.size(n) for n in (0, 250, 1000, 14600, 999949, 999950, 2.5e6, 999.96e6, 3.21e9)] == ["0 bytes", "250 bytes", "1.0 KB", "14.6 KB", "999.9 KB", "1.0 MB", "2.5 MB", "1.00 GB", "3.21 GB"], [style.size(n) for n in (999950, 999.96e6)])

# -- sorting
app.add([d]), root.update()
app.sort("before")
check("sorted by size", names() == ["1.jpg", "0.jpg", "3.jpg", "2.jpg"], names())
app.sort("before")
check("and the other way", names() == ["2.jpg", "3.jpg", "0.jpg", "1.jpg"], names())
app.sort("before")
check("and as they were", names() == ["0.jpg", "1.jpg", "2.jpg", "3.jpg"], names())
app.sort("before"), app.sort("before")
press("Compress"), wait()
app.sort("ratio")
r = [app.results[x][1] for x in app.tree.get_children()]
check("sorted by what is left", r == sorted(r) and len(r) == 4, r)
app.sort("ratio"), app.sort("ratio")

# -- right after compressing
ANSWER["value"] = True
press("Check"), wait()
check("the new .fka files are checked, after asking", len(asked) == 1 and len(app.items) == 8 and all(state(p(n) + ".fka").startswith("OK") for n in range(4)), (asked, len(app.items)))
app.clear()
app.add([d + "/0.jpg", d + "/1.jpg"])
app.tree.selection_set(row(p(1))), root.update()
press("Compress"), wait()
check("done before", state(p(1)) == "already done", state(p(1)))
press("Check"), wait()
check("only the packed file of the chosen photo", p(1) + ".fka" in app.items and p(0) + ".fka" not in app.items and state(p(1) + ".fka").startswith("OK"), list(app.items))
ANSWER["value"] = False

# -- the menu of the list
app.clear(), app.add([d]), root.update()
menus = []
tk.Menu.tk_popup = lambda self, x, y, entry="": menus.append([self.entrycget(k, "label") for k in range(self.index("end") + 1) if self.type(k) == "command"])
x, y, w, h = app.tree.bbox(row(p(2)))
app.menu_at(types.SimpleNamespace(num=3, x=x + 5, y=y + 5, x_root=0, y_root=0))
check("a right click chooses the row", app.tree.selection() == (row(p(2)),), app.tree.selection())
check("and shows what fits a photo", "Compress" in menus[0] and "Repair" not in menus[0] and "Show in Explorer" in menus[0], menus)
check("the original can go only when it is packed", any(m.startswith("Free up") for m in menus[0]))
noisy(200, 200).save(os.path.join(WORK, "new.jpg"))
app.add([os.path.join(WORK, "new.jpg")])
app.tree.selection_set(row(os.path.join(WORK, "new.jpg"))), app.tree.focus(row(os.path.join(WORK, "new.jpg")))
app.menu_at(types.SimpleNamespace(num="??"))
check("and not before", not any(m.startswith("Free up") for m in menus.pop()))
app.tree.selection_set(row(p(0) + ".fka"), row(p(1) + ".fka")), app.tree.focus(row(p(0) + ".fka"))
app.menu_at(types.SimpleNamespace(num="??"))
check("the menu key does the same for several", "Check integrity (2)" in menus[1] and "Compress" not in menus[1], menus[1])

# -- files that are dropped during work
app.clear(), app.add([p(0) + ".fka", p(1) + ".fka"])
press("Check")
app.add([p(2)])
check("files dropped during work wait", app.later == [p(2)] and p(2) not in app.items and str(app.buttons[0]["state"]) == "normal")
wait(), wait(lambda: p(2) in app.items, 5)
check("and are added afterwards", p(2) in app.items and not app.later and "Done: 2 OK" in app.status.get(), app.status.get())

# -- after Clear list
app.clear()
check("nothing stays after Clear list", float(app.bar["value"]) == 0 and not app.items and not app.tree.get_children())

# -- places
import tools
root.geometry("1040x600+300+200"), root.update()
inside = lambda w: abs((w.winfo_rootx() + w.winfo_width() / 2) - (root.winfo_rootx() + root.winfo_width() / 2)) < 30 and abs((w.winfo_rooty() + w.winfo_height() / 2) - (root.winfo_rooty() + root.winfo_height() / 2)) < 60
for name, make in (("Options", lambda: options.Options(root, app.set, app_module.OPENER, lambda: None)), ("Statistics", lambda: tools.Statistics(root)), ("Schedule", lambda: tools.Schedule(root, app.set)), ("Cache", lambda: tools.Cache(root, EXE))):
    w = make()
    for _ in range(20):
        root.update(), time.sleep(.01)
    check(f"{name} opens over the main window", inside(w), (w.geometry(), root.geometry()))
    w.focus_force(), root.update()
    w.event_generate("<Escape>"), root.update()
    check(f"Esc closes {name}", not w.winfo_exists())
box = []


def close_message():
    u = ctypes.WinDLL("user32")
    u.FindWindowW.restype = ctypes.c_void_p
    for _ in range(100):
        time.sleep(.05)
        if h := u.FindWindowW("#32770", "Fotarka test message"):
            time.sleep(.3)
            r = style.w.RECT()
            u.GetWindowRect(ctypes.c_void_p(h), ctypes.byref(r))
            box.append(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
            u.PostMessageW(ctypes.c_void_p(h), 0x10, 0, 0)
            return


t = threading.Thread(target=close_message)
t.start(), real_info(), t.join()
check("messages open over the main window", box and abs(box[0][0] - root.winfo_rootx() - root.winfo_width() / 2) < 30 and abs(box[0][1] - root.winfo_rooty() - root.winfo_height() / 2) < 40, (box, root.geometry()))

# -- colours
for mode, light in (("dark", False), ("light", True)):
    app.set["theme"] = mode
    app.options_changed(), root.update()
    c = [sum(root.winfo_rgb(x)) / 3 / 65535 for x in (style.C["back"], style.C["text"], str(root["background"]))]
    check(f"{mode} colours", (c[0] > c[1]) == light and (c[2] > .5) == light, c)


def contrast(a, b):
    l = []
    for x in (a, b):
        v = [int(x[k:k + 2], 16) / 255 for k in (1, 3, 5)]
        v = [q / 12.92 if q <= .04045 else ((q + .055) / 1.055) ** 2.4 for q in v]
        l.append(.2126 * v[0] + .7152 * v[1] + .0722 * v[2])
    return (max(l) + .05) / (min(l) + .05)


low = {(n, k, on): round(contrast(c[k], c[on]), 1) for n, c in (("light", style.LIGHT), ("dark", style.DARK)) for k in ("text", "grey", "good", "bad", "warn") for on in ("back", "field") if contrast(c[k], c[on]) < 4.5}
check("all text can be read easily (4.5 to 1)", not low, low)

# -- statistics
h = os.path.join(os.environ["FOTARKA_SETTINGS"], "history.tsv")
with open(h, "rb") as f:
    before = f.read().splitlines()
one = [l for l in before if b"\\0.jpg" in l]
check("statistics: one file is forgotten, the others stay", len(one) == 1 and tools.forget([p(0)]) == 1 and open(h, "rb").read().splitlines() == [l for l in before if l not in one], (len(before), one))
check("the list as it was is kept", open(h + ".bak", "rb").read().splitlines() == before)
check("a file that isn't there is no problem", tools.forget(["C:\\nothing.jpg"]) == 0)
s = tools.Statistics(root)
wait(lambda: s.all, 5)
s.word.set("\\2.j")
check("statistics: searching", [s.known[r] for r in s.list.get_children()] == [p(2)], s.known)
s.destroy()

# -- planned work on a laptop
seen_xml = []
jobs.schtasks = lambda *a: seen_xml.append(open(a[a.index("/XML") + 1], encoding="utf-16").read()) or ""
import xml.etree.ElementTree as tree
for battery in (0, 1, None):
    j = jobs.new("check")
    if battery is None:
        del j["battery"]  # planned by an older version
    else:
        j["battery"] = battery
    jobs.schedule(j)
waits = [next(e.text for e in tree.fromstring(x).iter() if e.tag.endswith("DisallowStartIfOnBatteries")) for x in seen_xml]
check("on the battery only when allowed", waits == ["true", "false", "true"], waits)

# -- the window comes back where it was
options.save(dict(app.set, theme="light"))
root.geometry("1240x640+260+180"), root.update()
app.leave()
root = tk.Tk()
again = app_module.App(root)
root.update()
check("the window opens where it was", root.geometry() == "1240x640+260+180", root.geometry())
again.set["window"] = "1100x640+90000+90000"
again.place(1000, 580), root.update()
check("but never outside of the screens", root.winfo_x() < 20000, root.geometry())
root.destroy()
done()
