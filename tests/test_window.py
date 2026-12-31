"""The window: which files it works on, what the rows say, progress, freeing space."""
from window import *

src = os.path.join(WORK, "p")
os.makedirs(src)
for n in range(5):
    noisy(500, 400, k=n).save(os.path.join(src, f"{n}.jpg"), quality=92)
if FFMPEG:
    video(os.path.join(src, "v.mov"), *PRORES, size="1920x1080", noise=14, seconds=3)
app.add([src])
photos = [p for p in app.items if p.endswith(".jpg")]
clip = os.path.join(src, "v.mov")

# -- only the chosen files
app.tree.selection_set(*(app.items[p][0] for p in photos[:2]))
root.update()
check("the button says that only the chosen files are taken", button("Compress")["text"] == "Compress selected (2)", button("Compress")["text"])
check("a button without fitting files says so", button("Restore")["text"] == "Restore", button("Restore")["text"])
press("Restore")
check("a button without fitting files explains itself and does nothing", not app.proc and len(asked) == 1 and "None of the selected" in asked[0], asked)
press("Compress"), wait()
check("only the chosen files are compressed", worked() == set(photos[:2]), worked())
app.tree.selection_set()
root.update()
check("without a choice it is all files", button("Compress")["text"] == "Compress", button("Compress")["text"])

# -- progress of a large file
press("Compress")
if FFMPEG:
    states, bars, begun = [], [], time.time()
    while app.proc and time.time() - begun < 90:
        root.update()
        if state(clip) not in states[-1:]:
            states.append(state(clip))
        bars.append(float(app.bar["value"]))
        time.sleep(.01)
    check("a large file says that it is being worked on", any(s.startswith("working") for s in states), states)
    check("its percentage moves in steps", len({s for s in states if "%" in s}) >= 8, states)
    check("the bar never goes back or too far", bars == sorted(bars) and bars[-1] <= app.total, bars[-5:])
wait()
check("all files are compressed", all(options.found(p) for p in app.items), app.status.get())

# -- originals and packed files in one list
app.add([src])
packed = [p for p in app.items if options.packed(p)]
check("both are in the list", len(packed) == len(photos) + bool(FFMPEG), packed)
press("Check"), wait()
check("all packed files are fine", all(state(p).startswith("OK") for p in packed), [state(p) for p in packed])
app.start("compare")
most = 0
while app.proc:
    root.update()
    most = max(most, app.done + sum(app.parts.values()))
    time.sleep(.01)
wait()
check("free up space leaves the rows of packed files as they were", all(state(p).startswith("OK") for p in packed), [state(p) for p in packed])
check("its progress never goes over the end", most <= app.total, (most, app.total))
check("it asks, and moves nothing after No", len(asked) == 1 and "Recycle Bin" in asked[0] and not moved, asked)

# -- a packed file that is not smaller, as version 1.0.0 made them
import grown
g = os.path.join(src, "grown.jpg")
check("made a packed file that is larger", grown.grown(g))
app.add([g])
ANSWER["value"] = True
asked.clear()
app.start("compare"), wait()
check("the original of a larger packed file stays", g not in moved and g in app.items and "smaller" in state(g), (state(g), len(moved)))
check("the others would go to the Recycle Bin", set(moved) == {*photos, *([clip] if FFMPEG else [])}, moved)

# -- after compressing, only those files are offered for removal
ANSWER["value"] = False
app.clear()
other = os.path.join(WORK, "other")
os.makedirs(other)
for n in range(3):
    noisy(400, 300, k=n).save(os.path.join(other, f"{n}.jpg"), quality=92)
fka("pack", os.path.join(other, "0.jpg"))
app.add([other])
app.set["offer_free"] = "1"
one = os.path.join(other, "1.jpg")
app.tree.selection_set(app.items[one][0])
root.update()
press("Compress"), wait(), wait()
check("the offer to free space is for the files that were just compressed", app.mode == "compare" and app.count == 1 and state(one).startswith("Packed"), (app.mode, app.count, state(one)))

root.destroy()
done()
