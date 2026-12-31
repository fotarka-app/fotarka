"""Small things: what the lists and the words say, and what is remembered."""
from window import *
import datetime
import jobs, style, watch

p = os.path.join(WORK, "p")
os.makedirs(os.path.join(p, "sub"))
q = lambda name: os.path.join(p, name)
noisy(300, 200).save(q("a.jpg"), quality=92)
noisy(300, 200).save(q("b.jpg"), quality=80)
noisy(300, 200).save(q("png inside.jpg"), format="PNG")
for name in ("text.jpg", "text.png", "text.tif", "text.bmp", "text.gif"):
    with open(q(name), "wb") as f:
        f.write(b"Only words, no picture. %d " % len(name) + os.urandom(3000))
app.add([p]), wait(lambda: not app.adding), press("Compress"), wait()
check("a text is called what it is not", all(state(q(f"text.{e}")).startswith(f"This is not a {n}") for e, n in (("jpg", "JPEG"), ("png", "PNG"), ("tif", "TIFF"), ("bmp", "BMP"), ("gif", "GIF"))), [state(q(f"text.{e}")) for e in ("jpg", "png", "tif", "bmp", "gif")])
check("another picture with that name is fine", "not a" not in state(q("png inside.jpg")), state(q("png inside.jpg")))
text = app.status.get()
check("the line at the end reads well", text.startswith("Done in 0:") and text.endswith("5 need your attention") and ",  " not in text, text)

names = lambda: [app.path_of(r) for r in app.tree.get_children()]
for falling in (False, True):
    app.sort("ratio")
    share = [app.results.get(app.items[n][0], (0, -1))[1] for n in names()]
    known = [s for s in share if s >= 0]
    check(f"files without a value come last, falling {falling}", share == known + [-1] * (len(share) - len(known)) and len(share) - len(known) >= 5 and known == sorted(known, reverse=falling) and len(known) >= 2, share)
app.sort("ratio")

# -- Add folder begins where it was
where = []
app_module.filedialog.askdirectory = lambda **k: (where.append(k.get("initialdir")), p)[1]
app_module.filedialog.askopenfilenames = lambda **k: (where.append(k.get("initialdir")), [q("sub") + "/x.jpg"])[1]
app.add_folder(), app.add_folder(), app.add_files(), app.add_folder()
check("Add folder begins where it was", where == [None, p, p, q("sub")], where)
check("also after a restart", options.load(app_module.OPENER)["last"] == p, options.load(app_module.OPENER)["last"])
app.set["last"] = q("gone")
where.clear(), app.add_folder()
check("not in a folder that is gone", where == [None], where)
app_module.filedialog.askopenfilenames = lambda **k: ""
app.add_files()
check("Cancel changes nothing", app.set["last"] == p)
wait(lambda: not app.adding)

# -- lists in other windows
s = tools.Statistics(root)
wait(lambda: s.known, 5)
row = next(r for r, n in s.known.items() if n == q("a.jpg"))
check("statistics: the name comes first", s.list.item(row, "text") == f"a.jpg   ({p})", s.list.item(row, "text"))
check("and the path is shown over it", s.tip.text(row, "#0") == q("a.jpg"))
s.destroy()
real, jobs.schtasks = jobs.schtasks, lambda *a: ""
long = [os.path.join("C:\\", "a folder with a long name " * 4, str(k)) for k in range(2)]
j = dict(jobs.new("check"), folders=long)
jobs.save([j])
s = tools.Schedule(root, app.set)
root.update()
check("schedule: the folders have a column", s.tree.set(j["id"], "Folders") == ", ".join(long))
check("and are shown in full", s.tip.text(j["id"], "#1") == "\n".join(long) and not s.tip.text(j["id"], "#2"), s.tip.text(j["id"], "#1"))
s.tip.show("text", 200, 200), root.update()
check("in a small window", s.tip.box.winfo_exists())
s.tip.hide(), s.destroy()
jobs.schtasks = real

# -- dark colours
app.set["theme"] = "dark"
style.apply(root, "dark")
look = tools.ttk.Style(root)
check("dark: a label that is off has no white ground", look.lookup("TLabel", "background", ("disabled",)) == style.C["back"], look.lookup("TLabel", "background", ("disabled",)))
check("dark: the slider is one block", str(look.lookup("Horizontal.TScale", "gripcount")) == "0")


def bar(window):
    import ctypes
    on = ctypes.c_int(-1)
    ctypes.windll.dwmapi.DwmGetWindowAttribute(ctypes.c_void_p(int(window.wm_frame(), 16)), 20, ctypes.byref(on), 4)
    return on.value


v = watch.Watch(root, EXE, lambda: 2)
root.update()
check("the prediction view has a dark title bar", bar(v) == 1, bar(v))
style.apply(root, "light"), root.update()
check("also when the others are light", bar(v) == 1 and bar(root) == 0, (bar(v), bar(root)))
v.destroy()

root.destroy()
done()
