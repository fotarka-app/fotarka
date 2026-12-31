"""The prediction view, window: it shows every kind of file, at real speed, and follows the work."""
from window import *
from all_files import *
import watch

v = watch.Watch(root, EXE, lambda: 4, lambda: [])
check("real speed at the beginning", v.speed.get() == "Real speed" and watch.SPEEDS[v.speed.current()][1] == 1)


def show(name):
    v.photo(at(name))
    wait(lambda: not v.busy, 60)
    v.playing, v.sized = False, None


for name in WANT:
    show(name)
    faces = []
    for k in range(4):
        v.choose(k)
        for share in (0, .4, 1):
            v.at = v.rec.length * share
            v.draw()
        root.update()
        faces.append((v.name["text"], v.meaning["text"]))
        whole = v.frame
    check(f"{name}: shown", v.rec and len(set(faces)) == 4 and all(a and b for a, b in faces) and v.result["text"] and v.method["text"] and len(whole.convert("L").getcolors()) > 8, faces)
    v.choose(0)
    x, y, w, h = v.places[0]
    if any(v.rec.looks):
        v.mouse = v.edge[0] + x + w // 2, v.edge[1] + y + h // 2
        v.draw()
        check(f"{name}: the place at the mouse", len(v.numbers["text"].splitlines()) == 4 and len(v.near.find_all()) > 2, v.numbers["text"])
        v.mouse = None
v.say("words")
check("words instead of pictures", v.screen["text"] == "words" and not v.numbers["text"])

show("photo.arw")
begun, v.playing, v.at, v.last = time.time(), True, 0.0, time.time()
v.rec.length, v.rec.times = 1.0, [t / max(v.rec.times) for t in v.rec.times]
wait(lambda: v.at >= 1, 10)
took = time.time() - begun
check("what took a second is shown in a second", .9 < took < 1.5, took)
v.speed.current(1)
begun, v.at = time.time(), .75
wait(lambda: v.at >= 1, 10)
check("four times slower", .85 < time.time() - begun < 1.6, time.time() - begun)
v.speed.current(0)
v.pause()
check("Pause at the end begins again", v.playing and v.at < 1)
v.pause()
now = v.at
wait(lambda: False, .3)
check("Pause", v.at == now and v.button["text"] == "Play")
v.choose(2)
check("another picture is large", v.large == 2 and v.name["text"] == "Prediction error")
v.draw()


class At:
    x, y = v.edge[0] + v.places[0][0] + 5, v.edge[1] + v.places[0][1] + 5


v.press(At)
check("a click on a small picture makes it large", v.large == 0)
for size in ("800x520", "1900x700", "700x1100"):
    v.geometry(size), root.update()
    v.sized = None
    v.draw()
    w, h = v.screen.winfo_width(), v.screen.winfo_height()
    check(f"everything fits in {size}", all(p[0] >= 0 and p[0] + p[2] <= w and p[1] + p[3] <= h for p in v.places) and v.frame.width <= w and v.frame.height <= h, (v.places, w, h))
with open(v.next, "wb") as f:
    f.write(b"something else")
v.rec = None
v.live()
wait(lambda: False, .2)
check("a broken recording is passed over", v.winfo_exists() and not v.rec)
v.destroy()
check("nothing stays in the temporary folder", not os.path.exists(v.folder))

# -- from the main window, while it works
app.add([at(n) for n in WANT])
wait(lambda: len(app.items) == len(WANT), 20)
names, methods = set(), set()
app.set["skip"] = "0"
press("Compress")
app.watch()
v = app.watcher
play = v.play
v.play = lambda rec, again=False: (names.add(os.path.basename(rec.name)), methods.add(rec.method), play(rec, again))
wait(most=120)
wait(lambda: False, .5)
check("the view follows the work", len(names) > 2 and v.history and len(v.parts.find_all()) > 2, (names, methods))
v.destroy(), root.update()
app.watch()
wait(lambda: app.watcher.rec, 30)
check("after the work: the chosen file", app.watcher.rec and not app.watcher.follow)
app.watcher.destroy()
root.destroy()
done()
