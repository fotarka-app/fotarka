"""The window: problems stay visible, and nothing makes it freeze or stand still."""
from window import *

d = os.path.join(WORK, "p")
os.makedirs(d)
for n in range(40):
    noisy(200, 160, k=n).save(os.path.join(d, f"{n:02}.jpg"), quality=92)
p = lambda n: os.path.join(d, f"{n:02}.jpg")
fka("pack", d)
for n in (1, 3, 5, 7):  # damaged, can be repaired
    with open(p(n) + ".fka", "r+b") as f:
        f.seek(os.path.getsize(p(n) + ".fka") // 2)
        f.write(bytes(40))
packed = [p(n) + ".fka" for n in range(40)]
broken = {p(n) + ".fka" for n in (1, 3, 5, 7)}
rows = lambda *paths: [app.items[q][0] for q in paths]
shown = lambda: {app.path_of(r) for r in app.tree.get_children()}

app.add(packed)
root.update()
press("Check"), wait()
check("the number of problems is shown", app.only_box["text"] == "Show only problems (4)", app.only_box["text"])
check("the first problem is on the screen", bool(app.tree.bbox(rows(p(1) + ".fka")[0])))
app.only_box.invoke(), root.update()
check("only the problems are shown", shown() == broken, shown())
check("the buttons say that only those are taken", button("Check")["text"] == "Check shown (4)", button("Check")["text"])
tip = app.tip.text(rows(p(1) + ".fka")[0], "#4")
check("the whole message can be read", tip.startswith("Damaged in") and "repaired completely" in tip, tip)
app.tip.show(tip, 100, 100), root.update()
check("in a small window", app.tip.box.winfo_exists())
app.tip.hide()
app.tree.selection_set(*rows(p(3) + ".fka")), root.update()
app.begin("repair"), wait()
check("after repairing one the others are not forgotten", app.only_box["text"] == "Show only problems (3)" and shown() == broken - {p(3) + ".fka"}, (app.only_box["text"], shown()))
app.only_box.invoke(), root.update()
check("all rows come back in their old order", [app.path_of(r) for r in app.tree.get_children()] == packed)
app.tree.selection_set(), root.update()
app.begin("repair"), wait()
check("without problems the switch is off", app.only_box["text"] == "Show only problems" and str(app.only_box["state"]) == "disabled", app.only_box["text"])

# -- originals that look damaged, and those that are not packed
app.clear()
q = os.path.join(WORK, "q")
os.makedirs(q)
good, half, empty = (os.path.join(q, n) for n in ("good.jpg", "half.jpg", "empty.jpg"))
noisy(900, 700).save(good, quality=92)
with open(good, "rb") as f, open(half, "wb") as g:
    g.write(f.read()[:90000])
open(empty, "wb").close()
app.add([q])
asked.clear()
app.start("compare"), wait()
check("not packed yet is no failure", app.bad == 0 and not app.problems and all("not packed yet" in state(x) for x in (good, half, empty)), [state(x) for x in (good, half, empty)])
check("and the message says it calmly", len(asked) == 1 and "not packed yet" in asked[0], asked)
press("Compress"), wait()
check("an empty file is called empty", state(empty) == "This file is empty (0 bytes)", state(empty))
check("a cut-off photo is called damaged", "looks damaged" in state(half) and app.tree.item(rows(half)[0], "tags") == ("warn",), state(half))
check("a good one is not", state(good).startswith("Compressed") and set(app.problems) == {half, empty}, app.problems)
app.start("compare"), wait()
check("that is still known after another kind of work", half in app.problems and "damaged" in state(half) or "damaged" in app.problems.get(half, ("", ""))[1], state(half))

# -- unexpected errors
app.start("compare")
app.events.put(["ok", good])  # a line that makes no sense

wait()
alive = []
root.after(400, lambda: alive.append(1))
app.events.put(["part"]), app.dropped.put([None])
wait(lambda: alive, 3)
with open(os.path.join(os.environ["FOTARKA_SETTINGS"], "errors.txt"), encoding="utf-8") as f:
    log = f.read()
check("errors are written down", "IndexError" in log and "AttributeError" in log, log[-300:])
check("the window goes on after an error", not app.proc and str(button("Compress")["state"]) == "normal")
app.add([p(0)]), wait(lambda: p(0) in app.items, 3)
check("and still takes files", p(0) in app.items)

# -- a large folder on a slow drive
app.clear()
many = os.path.join(WORK, "many")
for k in range(4):
    os.makedirs(os.path.join(many, str(k)))
    for n in range(500):
        open(os.path.join(many, str(k), f"{n:03}.jpg"), "wb").close()
fast = options.is_text
options.is_text = lambda path: (time.sleep(.001), fast(path))[1]
begun = time.time()
app.add([many])
back = time.time() - begun
check("adding gives the window back at once", back < 1 and app.adding, back)
check("no work can start meanwhile, but it can be stopped", str(button("Compress")["state"]) == "disabled" and str(app.stop_button["state"]) == "normal")
app.add([d])  # dropped while the first is still read
longest = 0
while app.adding and time.time() - begun < 60:
    t = time.time()
    root.update()
    longest = max(longest, time.time() - t)
check("the window answers all the time", longest < .5, longest)
check("all files are there", len(app.items) == 2000 + 80, len(app.items))
check("in their order", [i[1] for i in app.items.values()][:2000] == [os.path.join("many", str(k), f"{n:03}.jpg") for k in range(4) for n in range(500)])
app.clear()
app.add([many])
app.stop(), wait(lambda: not app.adding, 10)
check("Stop ends the reading", not app.adding and len(app.items) < 2000 and str(button("Compress")["state"]) == "normal", len(app.items))
options.is_text = fast

# -- the viewer
app.clear()
app.add([p(n) for n in range(6)])
real = app_module.preview
app_module.preview = lambda path: (time.sleep(.5), real(path))[1]
begun = time.time()
app.view(rows(p(0))[0])
viewer = next(w for w in root.winfo_children() if isinstance(w, app_module.Viewer))
for _ in range(3):
    viewer.move(1)
check("a slow photo doesn't block the window", time.time() - begun < .4, time.time() - begun)
wait(lambda: viewer.image and viewer.shown == p(3), 10)
check("the last one asked for is shown", viewer.shown == p(3) and viewer.image.size == (200, 160), viewer.shown)
viewer.move(1)
viewer.destroy()
wait(lambda: False, 1)
check("closing it while it loads is fine", True)
app_module.preview = real

# -- closing while something is in progress
app.mode, app.parts, app.active = "pack", {p(1): app.items[p(1)][2] // 2}, {p(1), p(2)}
text = app.close_text()
check("closing tells what is lost", "Photos in progress are finished first" in text and "1 file(s) in progress stop at once" in text and "01.jpg (4" in text or "01.jpg (50%)" in text, text)
app.parts, app.active = {}, {p(2)}
check("and only when something is", "lost" not in app.close_text() and "next time" in app.close_text(), app.close_text())
app.mode = "check"
check("a check is not remembered", "not remembered" in app.close_text(), app.close_text())
app.active = set()

root.destroy()
done()
