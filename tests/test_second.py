"""What a second round of independent tests found: work that goes on in steps, and nothing that is lost without a word."""
from window import *
import json, threading
import jobs, style


def photos(folder, *names):
    os.makedirs(folder, exist_ok=True)
    out = [os.path.join(folder, n) for n in names]
    for q in out:
        noisy(200, 200).save(q, quality=92)
    return out


answers = []  # what is said to the next questions; after that: no
for m in (app_module.messagebox, tools.messagebox):
    m.askyesno = lambda title, text, **k: (asked.append(text), answers.pop(0) if answers else False)[1]

# -- a second batch is checked too
a = photos(os.path.join(WORK, "a"), *(f"{k}.jpg" for k in range(7)))
app.add(a[:3]), wait(lambda: not app.adding), press("Compress"), wait()
answers[:] = [True]
press("Check"), wait()
check("the first batch is checked after a question", len(asked) == 1 and len(worked()) == 3, (asked, worked()))
app.add(a[3:]), wait(lambda: not app.adding), press("Compress"), wait()
answers[:] = [True]
press("Check"), wait()
check("the second one too: all are checked", len(asked) == 1 and "also the packed files of the 4" in asked[0] and worked() == {q + ".fka" for q in a}, (asked, worked()))
press("Check"), wait()
check("then nothing is asked any more", not asked and len(worked()) == 7, asked)
app.clear(), app.add(a[:2]), press("Compress"), wait(), press("Check"), wait()
check("No means nothing", len(asked) == 1 and not worked(), (asked, worked()))
app.clear(), app.add([a[0] + ".fka", a[1]])
press("Compress"), wait(), press("Check"), wait()
check("No with some in the list means only these", worked() == {a[0] + ".fka"}, worked())
app.clear()

# -- what is behind the end of a .fka is kept
z = [q + ".fka" for q in a]
read = lambda q: open(q, "rb").read()
one, two = read(z[0]), read(z[1])
j = os.path.join(WORK, "joined.jpg.fka")
for k, more in enumerate((two, b"extra")):
    with open(j, "wb") as f:
        f.write(one + more)
    said = [l for l in fka("check", j)[1] if l[0] == "mend"]
    check(f"extra bytes are counted {k}", len(said) == 1 and said[0][2].startswith(f"{len(more)} bytes"), said)
    code, lines = fka("repair", j)
    rest = j + (".rest" if not k else ".rest 2")
    check(f"repair keeps them in a file {k}", code == 0 and read(j) == one and read(rest) == more and any(l[0] == "look" and rest in l[2] for l in lines), lines)
with open(j, "wb") as f:
    f.write(one + b"again")
app.add([j]), app.begin("repair"), wait()
check("the window says where", ".rest 3" in state(j) and "Repaired completely" in state(j), state(j))
with open(j, "wb") as f:
    f.write(one + b"once more")
run = jobs.Run(EXE, dict(id="t", kind="check", folders=[WORK], full=0, repair=1))
run.check()
check("planned work too", any(".rest 4" in l for l in run.problems) and read(j) == one, run.lines)
app.clear()

# -- dropped during work, then closed
b = photos(os.path.join(WORK, "b"), "0.jpg", "1.jpg")
c = photos(os.path.join(WORK, "c"), "0.jpg")
app.add(b), press("Compress"), app.add([os.path.dirname(c[0])])
note = json.load(open(app.unfinished, encoding="utf-8"))
check("what was dropped is noted", note["later"] == [os.path.dirname(c[0])] and len(note["files"]) == 2, note)
check("and closing says so", "1 file(s) or folder(s) that you dropped" in app.close_text() and "remembered too" in app.close_text(), app.close_text())
wait(), wait(lambda: not app.adding, 10)
check("without closing it is added", c[0] in app.items and not os.path.exists(app.unfinished), list(app.items))
for q in b:
    os.unlink(q + ".fka")
for name, files, yes in (("goes on with both", [(q, os.path.basename(q)) for q in b], 1), ("only what was dropped", [], 1)):
    app.clear(), asked.clear()
    with open(os.path.join(options.FOLDER, "job_4294967290.json"), "w", encoding="utf-8") as f:
        json.dump(dict(mode="pack", folder="", files=files, later=[os.path.dirname(c[0])]), f)
    answers[:] = [True]
    app.unfinished_work(), wait(), wait(lambda: not app.adding, 10)
    check("next time: " + name, len(asked) == 1 and set(app.items) == {*(q for q, _ in files), *c} and all(os.path.exists(q + ".fka") for q, _ in files), (asked, list(app.items)))
app.clear()

# -- the order stays
d = photos(os.path.join(WORK, "d"), *(f"m{k}.jpg" for k in range(5)))
with open(d[3], "wb") as f:
    f.write(read(a[0])[:9000])
app.add(d), press("Compress"), app.sort("state"), wait()
names = lambda: [app.tree.item(r, "text") for r in app.tree.get_children()]
check("sorted by result, also when the work goes on", names()[0] == "m3.jpg", names())
app.sort("#0"), app.add(photos(os.path.join(WORK, "d"), "aaa.jpg"))
check("new files find their place", names()[0] == "aaa.jpg", names())
app.clear(), app.sort("#0"), app.sort("#0")

# -- renamed files are known
e = os.path.join(WORK, "Old")
os.makedirs(e)
for k in range(2):
    shutil.copy(z[k], os.path.join(e, f"{k}.jpg.arwz"))
app.add([e])
answers[:] = [True]
app.rename(), app.add([e.upper()])
check("renamed files are not added again", len(app.items) == 2, list(app.items))
app.clear()

# -- statistics
h = tools.HISTORY
s = tools.Statistics(root)
wait(lambda: s.all, 5)
s.more.append(os.path.join(WORK, "a")), s.show(), wait(lambda: False, .6)
row = next(r for r, q in s.known.items() if q == a[2])
s.list.selection_set(row), asked.clear()
answers[:] = [True]
s.forget(), wait(lambda: False, .6)
check("forgetting a file of an added folder is explained", len(asked) == 2 and "added here (1)" in asked[1] and a[2] not in s.known.values(), asked)
old = str(s.chart["background"])
app.set["theme"] = "dark" if style.C["back"] == style.LIGHT["back"] else "light"
app.options_changed(), root.update()
check("an open window changes its colours too", str(s.chart["background"]) == style.C["field"] != old and s["background"] == root["background"], (old, s.chart["background"]))
os.rename(h, h + ".away")
check("no list yet: nothing to forget, no error", tools.forget([a[0]]) == 0)
os.rename(h + ".away", h)
s.destroy()
many = photos(os.path.join(WORK, "many"), *(f"{k}.jpg" for k in range(150)))
before = {l.split(b"\t")[5] for l in read(h).splitlines()}
work = threading.Thread(target=fka, args=("pack", os.path.dirname(many[0])))
work.start()
tries = 0
victims = [q.decode() for q in before]
while work.is_alive():
    if victims:
        tools.forget([victims.pop()])
    tries += 1
    time.sleep(.02)
work.join()
now = [l.split(b"\t")[5].decode() for l in read(h).splitlines()]
check("forgetting while photos are packed loses no record", tries > 2 and sorted(q for q in now if q in many) == sorted(many), (tries, len(set(many) - set(now))))

# -- the slider
app.change_threads("4"), app.leave()
check("the slider just before closing", options.load(app_module.OPENER)["threads"] == "4", options.load(app_module.OPENER)["threads"])
done()
