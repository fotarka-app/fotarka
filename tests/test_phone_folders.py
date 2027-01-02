"""Receiving from a phone: folders that it chooses and makes, and the second copy on a server. All files are made here."""
from phone_common import *
import re

# -- folders that the phone chooses
s3 = serve("in3", keep="plain")
p = Phone(s3.pair(), name="iPhone", device="f1")
check("the phone hears what this version can do, and where files go", {"folders", "put", "copy"} <= set(p.hi["can"]) and p.hi["root"] == "in3" and p.hi["copy"] == "", p.hi)
for n in ("Trip 10", "Trip 2", "Winter", ".hidden", "Winter/Snow"):
    os.makedirs(os.path.join(WORK, "in3", *n.split("/")))
open(os.path.join(WORK, "in3", "a file"), "w").close()
r = p.ask(do="folders", into=[])
check("it sees the folders, and nothing else, in a natural order", r["ok"] and r["names"] == ["Trip 2", "Trip 10", "Winter"] and not r["more"] and r["root"] == "in3", r)
check("and those inside", p.ask(do="folders", into=["Winter"])["names"] == ["Snow"])
r = p.ask(do="make", into=["Winter"], name="\u00c9t\u00e9 \U0001F3D4")
check("it can make one", r["ok"] and not r["there"] and os.path.isdir(os.path.join(WORK, "in3", "Winter", r["name"])) and r["name"] in p.ask(do="folders", into=["Winter"])["names"], r)
new = r["name"]
check("the same one again is the one that is there", (lambda x: x["ok"] and x["there"] and x["name"] == new)(p.ask(do="make", into=["Winter"], name=new)))
r = [p.ask(do="make", into=[], name=x) for x in ("", "...", "  ", phone.COMING, "a file")]
check("not with every name", not any(x["ok"] for x in r), r)
r = [p.ask(do="make", into=[], name=x) for x in ("../out", "C:\\out", "a/b", "nul")]
check("and never outside", all(x["ok"] for x in r) and not any("out" in f for f in os.listdir(WORK)) and len(p.ask(do="folders", into=[])["names"]) == 7, (r, os.listdir(WORK)))
outside = os.path.join(WORK, "outside")
os.makedirs(outside)
link3 = os.path.join(WORK, "in3", "leads out")
subprocess.run(["cmd", "/c", "mklink", "/J", link3, outside], capture_output=True) if os.name == "nt" else os.symlink(outside, link3)
ways = [[".."], ["Winter", "..", ".."], ["leads out"], ["C:\\"], ["/"], ["Winter/Snow"], ["Winter\\Snow"], [""], ["."], ["not there"], ["a file"], [phone.COMING], [5], "Winter", {"a": 1}, ["\0"], ["\ud800"], ["x"] * 50, ["Winter "], ["x" * 5000]]
ways = [w for w in ways if not (w == ["Winter "] and os.name != "nt")]
r = [[p.ask(do=x, into=w, name="n") for x in ("folders", "make")] + [p.begin(b"out", "out.txt", into=w), p.ask(do="put", into=w, name="n", size=3, sha=sha(b"out"))] for w in ways]
check("no way leads out of the main folder", not any(x["ok"] for y in r for x in y) and not os.listdir(outside) and "leads out" not in p.ask(do="folders", into=[])["names"], [(w, y) for w, y in zip(ways, r) if any(x["ok"] for x in y)])
a, b, c = picture(31), picture(32), picture(33)
r = p.give(a, "A.JPG", into=["Winter", "Snow"], date=WHEN), p.give(b, "B.JPG", packed(b, "B.JPG"), into=["Winter", new], date=WHEN), p.give(c, "C.JPG", into=[], date=WHEN), p.give(a + b"1", "A.JPG", into=["Winter", "Snow"], date=WHEN)
t = tree("in3")
check("files go exactly there, without other folders", all(x["ok"] for x in r) and read(t["Winter/Snow/A.JPG"]) == a and read(t[f"Winter/{new}/B.JPG"]) == b and read(t["C.JPG"]) == c and read(t["Winter/Snow/A (2).JPG"]) == a + b"1", (r, list(t)))
p.give(picture(34), "D.JPG", date=WHEN)
check("and without a choice as before", "iPhone/2026-07/D.JPG" in tree("in3"), list(tree("in3")))
ask = dict(do="put", name="A.JPG", size=len(a), sha=sha(a), date=WHEN)
r = p.ask(into=["Trip 2"], **ask)
check("what is here already gets a place in the chosen folder without being sent", r["ok"] and r["have"] and read(tree("in3")["Trip 2/A.JPG"]) == a and read(tree("in3")["Winter/Snow/A.JPG"]) == a, r)
n = len(tree("in3"))
check("only once", p.ask(into=["Trip 2"], **ask)["have"] and p.ask(into=["Winter", "Snow"], **ask)["have"] and len(tree("in3")) == n)
check("what isn't here has to be sent", p.ask(do="put", into=["Trip 2"], name="N.JPG", size=5, sha=sha(b"never"))["have"] is False)
f = tree("in3")["Trip 2/A.JPG"]
for f in (f, tree("in3")["Winter/Snow/A.JPG"]):
    st = os.stat(f)
    with open(f, "r+b") as h:
        h.seek(4000), h.write(b"damage")
    os.utime(f, ns=(st.st_atime_ns, st.st_mtime_ns))
n = len(tree("in3"))
check("a damaged one isn't copied", p.ask(into=["Trip 10"], **ask)["have"] is False and len(tree("in3")) == n, list(tree("in3")))
x = p.begin(b"both of us", "b.bin", into=["Trip 2"])
q2 = Phone(s3.pair(), device="f2", name="iPad")
y = q2.begin(b"both of us", "b.bin", into=["Trip 10"])
y = q2.send(do="end", id=y["id"])
p.ask(b"both of us", do="data", id=x["id"], at=0)
p.ask(do="end", id=x["id"])
check("two devices with the same file and another folder: it is in both", y.get(timeout=10)["ok"] and {"Trip 2/b.bin", "Trip 10/b.bin"} <= set(tree("in3")), list(tree("in3")))
x = p.begin(b"on its way", "way.bin", into=["Trip 2"])
p.ask(b"on ", do="data", id=x["id"], at=0)
os.makedirs(os.path.join(WORK, "other main", "Trip 2"))
s3.change(**phone.main_folder(s3.values, os.path.join(WORK, "other main")))
p.ask(b"its way", do="data", id=x["id"], at=3)
r = p.ask(do="end", id=x["id"])
check("another main folder while a file arrives: it still goes where it was meant to", r["ok"] and read(tree("in3")["Trip 2/way.bin"]) == b"on its way" and not tree("other main"), (r, tree("other main")))
check("the next one goes to the new one", p.give(b"next", "next.bin", into=["Trip 2"])["ok"] and list(tree("other main")) == ["Trip 2/next.bin"])
check("where the chosen folder isn't there, that is said", "Choose another one" in p.begin(b"x", "x.bin", into=["Winter"])["why"])
check("both main folders are remembered, the last one first", [os.path.basename(f) for f in s3.values["recent"]] == ["other main", "in3"] and [os.path.basename(f) for f in phone.settings()[0]["recent"]] == ["other main", "in3"], s3.values["recent"])
check("what came to the one before still counts when the phone wants to delete it", p.ask(do="sure", size=len(c), sha=sha(c))["ok"] and p.ask(do="sure", size=10, sha=sha(b"both of us"))["ok"])
v = dict(phone.SETTINGS, folder="m0", recent=[])
for k in range(1, 15):
    v.update(phone.main_folder(v, f"m{k}"))
v.update(phone.main_folder(v, "m9"))
check("ten are remembered, each once", v["recent"][:3] == ["m9", "m14", "m13"] and len(v["recent"]) == phone.RECENT == len(set(v["recent"])) and phone.SETTINGS["recent"] == [], v["recent"])
s3.close()

# -- reading again from a server. (This computer is one for itself, where Windows allows that.)
if os.name == "nt":
    net = "\\\\localhost\\" + WORK[0] + "$" + WORK[2:]
    step = phone.backup.STEP
    for n in (0, 1, 512, 500000, step - 1, step, step + 5, 3 * step):
        open(os.path.join(WORK, f"n{n}"), "wb").write(os.urandom(n) if n < step else (os.urandom(4096) * (n // 4096 + 1))[:n])
    ends = {n: [phone.backup.digest(os.path.join(top, f"n{n}"), threading.Event(), fresh=x) for top in (WORK, net) for x in (False, True)] for n in (0, 1, 512, 500000, step - 1, step, step + 5, 3 * step)} if os.path.isdir(net) else {}
    check("files of every size can be read again from a server", all(len(set(v)) == 1 for v in ends.values()), ends)
    print(f"      {len(ends)} sizes over the network path")

# -- the second folder
nas = os.path.join(WORK, "nas")
os.makedirs(nas)
early = picture(40)
os.makedirs(os.path.join(WORK, "in4"))
open(os.path.join(WORK, "in4", "early.jpg"), "wb").write(early)
s4 = serve("in4", keep="fka", copy=nas)
p = Phone(s4.pair(), name="My phone", device="g1")
check("the phone hears about it", p.hi["copy"] == nas and p.hi["both"] is True and p.hi["copies"] == 0, p.hi)
quiet = lambda s: wait(lambda: not s.packs and not s.second.todo and not s.second.now, 60)
a, b, noise = picture(41), picture(42), os.urandom(200000)
r = p.give(a, "A.JPG", date=WHEN), p.give(b, "B.JPG", packed(b, "B.JPG"), date=WHEN), p.give(noise, "N.heic", into=[], date=WHEN)
check("files go there too, packed as they are here", all(x["ok"] for x in r) and quiet(s4) and sorted(tree("nas")) == ["in4/My phone/2026-07/A.JPG.fka", "in4/My phone/2026-07/B.JPG.fka", "in4/N.heic"], list(tree("nas")))
check("identical, with their dates", all(read(v) == read(tree("in4")[k[4:]]) and abs(os.stat(v).st_mtime - os.stat(tree("in4")[k[4:]]).st_mtime) < 2 for k, v in tree("nas").items()))
check("and that is told", len([x for x in told if x[0] == "copied" and x[2]]) == 3 and not s4.second.trouble and not os.path.exists(phone.copies.TODO), told)
sure = lambda data: p.ask(do="sure", size=len(data), sha=sha(data))
check("the phone may delete what is in both", all(sure(x)["ok"] for x in (a, b, noise)))
f = tree("nas")["in4/My phone/2026-07/A.JPG.fka"]
st = os.stat(f)
with open(f, "r+b") as h:
    h.seek(st.st_size // 2), h.write(b"damage")
os.utime(f, ns=(st.st_atime_ns, st.st_mtime_ns))
r = sure(a)
check("not what is damaged there", not r["ok"] and "second folder" in r["why"], r)
check("that gets a new copy, and the damaged one isn't written over", quiet(s4) and "in4/My phone/2026-07/A (2).JPG.fka" in tree("nas") and b"damage" in read(f) and sure(a)["ok"], list(tree("nas")))
os.unlink(tree("nas")["in4/N.heic"])
check("nor what is missing there: it is copied again", not sure(noise)["ok"] and quiet(s4) and sure(noise)["ok"])
r = p.ask(do="put", into=[], name="A.JPG", size=len(a), sha=sha(a), date=WHEN)
check("what is put in another folder here is copied too", r["have"] and quiet(s4) and "in4/A.JPG.fka" in tree("nas"), list(tree("nas")))
m = s4.second.missing(threading.Event())
check("what was here before can be found", [os.path.basename(x[0]) for x in m] == ["early.jpg"] and m[0][1] == len(early), m)
s4.second.add(*(x[0] for x in m))
check("and copied", quiet(s4) and read(tree("nas")["in4/early.jpg"]) == early and not s4.second.missing(threading.Event()))
os.rename(nas, nas + " off")
c, d, e = picture(43), picture(44), picture(45)
r = p.give(c, "C.JPG", date=WHEN), p.give(d, "D.JPG", date=WHEN), p.give(e, "E.JPG", date=WHEN)
check("a server that is off holds nothing up here", all(x["ok"] for x in r) and wait(lambda: not s4.packs and len(s4.second.todo) == 3 and s4.second.trouble), (list(s4.second.todo), s4.second.trouble))
check("it is said, and the phone keeps its files", "can't be reached" in s4.second.trouble and "can't be reached" in sure(c)["why"] and p.ask(do="state")["copies"] == 3, s4.second.trouble)
check("the folder isn't made anew somewhere else", not os.path.exists(nas))
s4.close()
with open(phone.copies.TODO, "a") as f:
    f.write('\n["cut of')  # a power failure
os.unlink(tree("in4")["My phone/2026-07/E.JPG.fka"])  # somebody deletes one here meanwhile
os.rename(nas + " off", nas)
s4 = serve("in4", keep="fka", copy=nas)
p = Phone(s4.pair(), name="My phone", device="g1")
check("everything is copied when it is there again, also after Fotarka was closed", quiet(s4) and {"in4/My phone/2026-07/C.JPG.fka", "in4/My phone/2026-07/D.JPG.fka"} <= set(tree("nas")) and not any("E.JPG" in k for k in tree("nas")), list(tree("nas")))
check("then the phone may delete it", sure(c)["ok"] and sure(d)["ok"])
shutil.copytree(nas, nas + " full"), shutil.rmtree(nas), os.makedirs(nas)
p.give(picture(46), "F.JPG", date=WHEN)
check("a folder that is suddenly empty gets nothing", wait(lambda: "empty" in s4.second.trouble) and not os.listdir(nas), s4.second.trouble)
s4.change(copy=nas)
check("until it is chosen again", quiet(s4) and "in4/My phone/2026-07/F.JPG.fka" in tree("nas"), s4.second.trouble)
real = phone.backup.copy
phone.backup.copy = lambda a, b, *c, **d: (_ for _ in ()).throw(OSError(13, "no")) if "G.JPG" in a else real(a, b, *c, **d)
p.give(picture(47), "G.JPG", date=WHEN), p.give(picture(48), "H.JPG", date=WHEN)
check("one that can't be copied doesn't stop the others, and is tried again", wait(lambda: "in4/My phone/2026-07/H.JPG.fka" in tree("nas") and "G.JPG" in s4.second.trouble), (s4.second.trouble, list(tree("nas"))))
phone.backup.copy = real
s4.second.again.set()
check("then it works", quiet(s4) and "in4/My phone/2026-07/G.JPG.fka" in tree("nas") and not s4.second.trouble)
s4.change(both=0)
shutil.rmtree(nas)
check("without that wish only this computer counts", sure(a)["ok"])
p.give(picture(49), "I.JPG", date=WHEN)
wait(lambda: s4.second.todo and s4.second.trouble)
s4.change(copy="")
check("without a second folder nothing waits for it", not s4.second.todo and wait(lambda: not s4.second.trouble) and not os.path.exists(phone.copies.TODO))
check("the name of a whole drive or server", [phone.copies.called(x) for x in (r"D:\\"[:3], "/home/me/Photos/", "//nas/Photos")] == ["D", "Photos", "Photos"], [phone.copies.called(x) for x in (r"D:\\"[:3], "/home/me/Photos/", "//nas/Photos")])
s4.close()

# -- everything ends at the worst moment: what the folders and lists look like then, and what happens the next time
top, nas = os.path.join(WORK, "in5"), os.path.join(WORK, "nas5")
os.makedirs(top), os.makedirs(nas)
one = {n: picture(60 + k) for k, n in enumerate(("both.jpg", "packed.jpg", "other.jpg", "named.jpg", "moved.jpg"))}
strange, put = picture(80), lambda n, b: open(os.path.join(top, n), "wb").write(b)
put("both.jpg", one["both.jpg"]), put("both.jpg.fka", packed(one["both.jpg"], "both.jpg"))  # it was packed, and the original was about to be removed
put("packed.jpg.fka", packed(one["packed.jpg"], "packed.jpg"))  # it was removed, but the second folder didn't know yet
put("other.jpg", one["other.jpg"]), put("other.jpg.fka", packed(strange, "other.jpg"))  # somebody's file with that name
put("named.jpg", one["named.jpg"])  # it had just got its name
with open(phone.TODO, "w", encoding="utf-8") as f:
    f.write("".join(os.path.join(top, n) + "\n" for n in ("both.jpg", "packed.jpg", "other.jpg", "named.jpg", "never.jpg")))
with open(phone.copies.TODO, "w", encoding="utf-8") as f:
    f.write("".join(phone.json.dumps([os.path.join(top, n), os.path.join("in5", n)]) + "\n" for n in ("never2.jpg",)))
s5 = serve("in5", keep="fka", copy=nas)
check("what was going on is ended", wait(lambda: not os.path.exists(phone.TODO), 60) and quiet(s5), (s5.packs, list(s5.second.todo), s5.second.trouble))
t, u = tree("in5"), {k[len("in5/"):]: v for k, v in tree("nas5").items()}
check("an original that was packed already is only kept packed", "both.jpg" not in t and original(t["both.jpg.fka"]) == (len(one["both.jpg"]), sha(one["both.jpg"])), sorted(t))
check("one whose packed file is something else stays, and both are as they were", read(t["other.jpg"]) == one["other.jpg"] and original(t["other.jpg.fka"]) == (len(strange), sha(strange)), sorted(t))
check("the others are packed", sorted(t) == ["both.jpg.fka", "named.jpg.fka", "other.jpg", "other.jpg.fka", "packed.jpg.fka"], sorted(t))
check("and all are in the second folder", all(read(u.get(n, t[n])) == read(t[n]) and n in u for n in ("both.jpg.fka", "packed.jpg.fka", "named.jpg.fka", "other.jpg")), sorted(u))
check("nothing waits any more", not os.path.exists(phone.TODO) and not os.path.exists(phone.copies.TODO))
told[:] = [x for x in told if not (x[0] == "problem" and "other.jpg" in x[1])]
written, real = [], phone.system.rename_new
phone.system.rename_new = lambda a, b: (written.append((os.path.basename(b), [os.path.basename(x) for f in (phone.TODO, phone.copies.TODO) if os.path.exists(f) for x in re.findall(r"[^\\/\"]+\.\w+(?=[\"\n])", open(f, encoding="utf-8").read())])), real(a, b))[1]
p = Phone(s5.pair(), name="My phone", device="k1")
p.give(one["moved.jpg"], "moved.jpg", into=[], date=WHEN), quiet(s5)
ready = picture(71)
p.give(ready, "ready.jpg", packed(ready, "ready.jpg"), into=[], date=WHEN), quiet(s5)
s5.change(keep="plain"), p.give(picture(72), "plain.jpg", into=[], date=WHEN), quiet(s5)
phone.system.rename_new = real
first = {}
[first.setdefault(n, l) for n, l in written]
check("before a file gets its name it is written down what has to be done with it", all(n in first.get(n, ()) for n in ("moved.jpg", "plain.jpg")), first)
check("and that is done", quiet(s5) and {"in5/moved.jpg.fka", "in5/ready.jpg.fka", "in5/plain.jpg"} <= set(tree("nas5")) and not os.path.exists(phone.copies.TODO), sorted(tree("nas5")))
s5.close()
end()
