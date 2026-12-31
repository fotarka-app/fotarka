"""What shows that work goes on: the wheel, the speed, and the map of a folder that becomes an archive."""
import random, time
from window import *
import folders, progress, small, survey, tools

p = lambda *n: os.path.join(WORK, *n)
r = random.Random(4)

# -- the speed
s = progress.Speed()
for k in range(40):
    v = s.of(k * .5, k * 25_000_000)
check("the speed of even work", abs(v - 50e6) < 1e6, v)
for k in range(40, 80):
    v = s.of(k * .5, 40 * 25_000_000 + (k - 40) * 5_000_000)
check("it follows when work gets slower", abs(v - 10e6) < 1e6, v)
check("nothing happened for a while: the average, not 0", s.of(80, 40 * 25_000_000 + 39 * 5_000_000) > 0)
check("other work begins at 0", s.of(.5, 0) == 0 and s.of(3, 60e6) == 24e6, list(s.seen))
check("in words", [progress.rate(v) for v in (0, 4e3, 2.34e6, 95.4e6, 1.2e9)] == ["", "4 KB/s", "2.3 MB/s", "95 MB/s", "1200 MB/s"], [progress.rate(v) for v in (0, 4e3, 2.34e6, 95.4e6, 1.2e9)])

# -- long names
measure = len
check("a short path stays", progress.short("a\\b.jpg", 40, measure) == "a\\b.jpg")
t = progress.short("a very long folder\\" * 9 + "the name.jpg", 40, measure)
check("a long one keeps the name of the file", len(t) <= 40 and t.endswith("the name.jpg") and "..." in t and t.startswith("a very"), t)
check("paths with and without the characters for long names", progress.bare("\\\\?\\C:\\a") == "C:\\a" and progress.bare("\\\\?\\UNC\\s\\d") == "\\\\s\\d")

# -- the wheel
w = tk.Toplevel(root)
l = tools.ttk.Label(w, text="Looking...")
l.pack()
busy = [True]
progress.turn(l, lambda: busy[0])
seen = set()
wait(lambda: seen.add(str(l["image"])) or len(seen) > 5, 3)
check("the wheel turns", len(seen) > 5, seen)
busy[0] = False
wait(lambda: not l.turning, 2)
check("and goes away", str(l["image"]) in ("", "()") or not l.tk.splitlist(l["image"]), l["image"])
w.destroy()
wait(lambda: False, .3)

# -- what the engine says about single files
F = p("trip")
os.makedirs(os.path.join(F, "a"))
os.makedirs(os.path.join(F, "b", "empty"))
for k in range(9):
    noisy(700, 500, k=k).save(os.path.join(F, "a", f"{k}.jpg"), quality=93)
shutil.copy(os.path.join(F, "a", "3.jpg"), os.path.join(F, "b", "twice.jpg"))
with open(os.path.join(F, "b", "large.bin"), "wb") as f:
    f.write(b"".join(bytes(r.choices(range(40), k=1 << 16)) * 4 for _ in range(300)))
open(os.path.join(F, "b", "nothing.txt"), "w").close()
files = {os.path.join(a, f) for a, _, fs in os.walk(F) for f in fs}
code, said = fka("archive", "-o", p("out"), F)
begun, packed = [l[1] for l in said if l[0] == "file"], {l[1]: int(l[2]) for l in said if l[0] == "packed"}
check("every file is reported once", code == 0 and set(packed) == files and sorted(begun) == sorted(set(begun)) and len(begun) == len(files) - 1, (code, begun, packed))
check("the file that is there twice takes up nothing", sorted(packed.values())[0] == 0 and [os.path.basename(k) for k, v in packed.items() if v == 0 and "nothing" not in k] in (["twice.jpg"], ["3.jpg"]), packed)
total = sum(map(os.path.getsize, files))
check("in the end, all bytes are done", max(int(l[2]) for l in said if l[0] == "part") == total, (total, [l for l in said if l[0] == "part"][-2:]))
steps = [int(l[1]) for l in said if l[0] == "check"]
check("the final check says how far it is", steps == sorted(steps) and len(steps) > 1 and steps[-1] > .8 * os.path.getsize(p("out", "trip.fka")) and any(l == ["repair"] for l in said), steps[-3:])
code, said = fka("join", p("one.fka"), os.path.join(F, "a", "1.jpg"), os.path.join(F, "b", "large.bin"))
check("the same for an archive of selected files", code == 0 and sum(l[0] == "packed" for l in said) == 2 and any(l[0] == "check" for l in said), said[-3:])
noisy(700, 500, k=77).save(p("new.jpg"), quality=93)
code, said = fka("add", p("one.fka"), p("new.jpg"))
check("and when files are added", code == 0 and [l[1] for l in said if l[0] == "packed"] == [p("new.jpg")] and any(l[0] == "check" for l in said), said[-3:])

# -- the window
w = folders.Make(root, EXE, app.set, F, p("shown"))
seen, named, colours, words = set(), set(), set(), set()
on_check = w.on_check
w.on_check = lambda *a: (on_check(*a), seen.add(w.status.get().split(":")[0]))  # with a small archive this is over in a moment
w.start()


def look():
    seen.add(w.status.get().split(":")[0])
    named.add(w.map.name.get().split("  (")[0])
    colours.update(w.map.shown)
    words.add(w.facts.values["Speed"].get())
    return not w.busy


wait(look, 90)
check("the window names the file in work", any(n.startswith("Now: ") and n.endswith((".jpg", ".bin")) for n in named), named)
check("the path is the one in the folder", all("trip" not in n for n in named), named)
check("all files are counted", len(w.map.ended) == len(w.map.files) == len(files), (len(w.map.ended), len(w.map.files)))
_, _, blue, green = w.map.colours()
check("the map becomes blue and then green", blue in colours and green in colours, colours)
check("and the text says that it is checked", "Checking the finished archive" in seen, seen)
check("it is done, and the map is gone", w.made and os.path.exists(w.made) and not w.map.winfo_ismapped(), w.status.get())
w.destroy()

# -- the map alone: many files, large ones, none
m = progress.Folder(tk.Toplevel(root))
m.pack(fill="both", expand=True)
root.update()
all = [(f"\\\\?\\C:\\top\\d{k % 50}\\{k}.jpg", r.randrange(1, 9_000_000)) for k in range(100_000)]
t = time.time()
m.begin("C:\\top", all)
for q, _ in all[:50_000]:
    m.told("file", q), m.told("packed", q)
m.draw()
check("100,000 files are no trouble", time.time() - t < 6, time.time() - t)
m.begin("C:\\top", [("C:\\top\\big.mov", 1000), ("C:\\top\\small.jpg", 1000)])
m.told("file", "C:\\top\\big.mov")
m.part = 500
m.draw()
root.update()
half = m.shown.count(m.colours()[2]) / len(m.shown)
check("a large file fills up while it is packed", .2 < half < .3 and "50%" in m.name.get(), (half, m.name.get()))
m.told("packed", "C:\\TOP\\big.mov"), m.told("packed", "C:\\elsewhere.txt"), m.draw()
check("a file that is not known is no trouble", len(m.ended) == 1)
m.begin("C:\\top", [("C:\\top\\empty.txt", 0)])
m.told("file", "C:\\top\\empty.txt"), m.draw(), m.told("packed", "C:\\top\\empty.txt"), m.check(1)
check("a folder with only empty files is no trouble", len(m.ended) == 1 and not m.shown)
m.master.destroy()
root.destroy()
done()
