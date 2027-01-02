"""Receiving from a phone: pairing, arriving, checking, names, going on after a break, and phones that don't behave. All files are made here."""
import io, os, random, shutil, socket, struct, subprocess, sys, tempfile, threading, time
WORK = tempfile.mkdtemp(prefix="fotarka_phone_")
os.environ["FOTARKA_SETTINGS"] = os.path.join(WORK, "settings")
here = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.environ.get("FOTARKA_SOURCE") or os.path.join(here, "..", "source"), here]
from PIL import Image
import options, phone, qr
from catalogue import original
from phone_client import Lost, Phone, sha
name = "fka.exe" if os.name == "nt" else "fka"
EXE = next(p for p in (os.path.join(os.environ.get("FOTARKA_EXE", ""), name), os.path.join(here, "..", name), os.path.join(here, "..", "source", "engine", "target", "release", name)) if os.path.isfile(p))
good = bad = 0


def check(text, ok, more=""):
    global good, bad
    good, bad = good + bool(ok), bad + (not ok)
    print(("PASS  " if ok else "FAIL  ") + text, "" if ok else more, flush=True)


def wait(what, most=60):
    end = time.monotonic() + most
    while not what():
        if time.monotonic() > end:
            return False
        time.sleep(.02)
    return True


def picture(k, kind="JPEG", side=700):
    r = random.Random(k)
    i = Image.effect_mandelbrot((side, side * 3 // 4), (-2 + k / 50, -1.5, 1, 1.5), 60).convert("RGB")
    i.putpixel((r.randrange(side), 9), (k % 256, 9, 9))
    i = Image.blend(i, Image.effect_noise(i.size, 60).convert("RGB"), .3)
    b = io.BytesIO()
    i.save(b, kind, **(dict(quality=92) if kind == "JPEG" else {}))
    return b.getvalue()


def packed(data, name):
    """What the phone does with a photo before it sends it."""
    d = tempfile.mkdtemp(dir=WORK)
    with open(os.path.join(d, name), "wb") as f:
        f.write(data)
    subprocess.run([EXE, "pack", os.path.join(d, name)], capture_output=True, check=True)
    with open(os.path.join(d, name + ".fka"), "rb") as f:
        return f.read()


told = []


def serve(folder="in", **values):
    top = os.path.join(WORK, folder)
    os.makedirs(top, exist_ok=True)
    told.clear()
    return phone.Server(EXE, dict(phone.SETTINGS, also=[], port=0, folder=top, **values), list(phone.settings()[1]), lambda *a: told.append(a), "127.0.0.1")


def tree(folder="in"):
    top = os.path.join(WORK, folder)
    return {os.path.relpath(os.path.join(d, f), top).replace(os.sep, "/"): os.path.join(d, f) for d, _, fs in os.walk(top) for f in fs}


read = lambda p: open(p, "rb").read()
WHEN = time.mktime((2026, 7, 14, 12, 0, 0, 0, 0, -1))

# -- pairing
s = serve(keep="plain")
link = s.pair()
check("the link holds all that the phone needs", link.startswith("fotarka://pair?v=1&") and len(s.code) >= 20 and len(link) < 300, link)
check("and fits in a QR code", len(qr.make(link)) < 80, len(qr.make(link)))
p = Phone(link)
check("a phone with the code is let in, and gets a key", p.hi["ok"] and len(p.hi["key"]) > 30 and p.hi["ready"] and p.hi["free"] > 0, p.hi)
check("the key itself isn't kept on the computer", p.key not in read(phone.DEVICES).decode() and "Test iPhone" in read(phone.DEVICES).decode())
r = Phone(link, device="d2")
check("the code works only once", not r.hi["ok"] and "no longer valid" in r.hi["why"], r.hi)
link2 = s.pair()
for k in range(10):
    Phone(link2.replace("c=", "c=x"), device="d3")
check("ten wrong codes end it, also for the right one", not Phone(link2, device="d3").hi["ok"])
s.pair(); s.until = time.monotonic() - 1
check("a code that is too old doesn't work", not Phone(link2.split("&c=")[0] + "&c=" + s.code, device="d3").hi["ok"])
p = Phone(link, key=p.key)
check("the right key is let in without a code", p.hi["ok"])
r = Phone(link, key="wrong")
check("another key isn't", not r.hi["ok"] and r.hi["unknown"], r.hi)
check("nor is another phone with this key", not Phone(link, device="d9", key=p.key).hi["ok"])
check("without hello there is nothing", not wait(lambda: False, 0) and (lambda q: q is None)(Phone(link, hello=False).send(do="state").get(timeout=10)))
check("another version is told to update", "Update" in Phone(link, hello=False).ask(do="hello", version=99, device="d1", key=p.key)["why"])

# -- files as they are
photo, other = picture(1), picture(2)
r = p.give(photo, "IMG_0001.JPG", date=WHEN)
check("a photo arrives", r["ok"] and r["name"] == "IMG_0001.JPG", r)
t = tree()
check("in the folder of the phone and the month", list(t) == ["Test iPhone/2026-07/IMG_0001.JPG"], t)
check("exactly as it was, with its date", read(list(t.values())[0]) == photo and abs(os.stat(list(t.values())[0]).st_mtime - WHEN) < 2)
r = p.give(photo, "IMG_0001.JPG", date=WHEN)
check("the same again isn't stored twice", r["ok"] and r.get("have") and len(tree()) == 1, (r, tree()))
r = p.give(other, "IMG_0001.JPG", date=WHEN)
check("another photo with this name gets a number", r["ok"] and r["name"] == "IMG_0001 (2).JPG" and read(tree()["Test iPhone/2026-07/IMG_0001 (2).JPG"]) == other, r)
a, b = picture(3), os.urandom(50000)
r = p.give(a, "IMG_0001.JPG", date=WHEN, group="live 1"), p.give(b, "IMG_0001.MOV", date=WHEN, group="live 1")
check("both parts of a Live Photo get the same number", [x["name"] for x in r] == ["IMG_0001 (3).JPG", "IMG_0001 (3).MOV"], r)
r = p.give(b"", "empty.txt", date=WHEN)
check("an empty file", r["ok"] and read(tree()["Test iPhone/2026-07/empty.txt"]) == b"", r)
names = ["../../../evil.jpg", "..\\..\\evil2.jpg", "C:\\Windows\\evil3.jpg", "/etc/evil4.jpg", "CON.jpg", "nul", "a:b.jpg", "trailing. ", ".hidden", "x" * 400 + ".jpg", "\u00e9t\u00e9 \U0001F600.jpg", "e\u0301.jpg",
         "tab\tline\n.jpg", "\u202egpj.exe", "???"]
rs = [p.give(b"n%d" % k, n, date=WHEN) for k, n in enumerate(names)]
check("no name leads out of the folder, and all arrive", all(r["ok"] for r in rs) and all(k.startswith("Test iPhone/2026-07/") and k.count("/") == 2 for k in tree()) and not any("evil" in f for f in os.listdir(WORK)),
      [r for r in rs if not r["ok"]] + list(tree()))
check("with their endings", all(tree().get("Test iPhone/2026-07/" + r["name"]) for r in rs) and rs[9]["name"].endswith(".jpg") and "\u00e9t\u00e9" in rs[10]["name"], [r["name"] for r in rs])
check("no folder for incoming files stays", phone.COMING not in os.listdir(os.path.join(WORK, "in")))

# -- what the computer has already
r = p.ask(do="have", files=[dict(size=len(x), sha=sha(x)) for x in (photo, other, b"not there", b[:-1] + b"x")])
check("it knows what it has, by the contents", r["have"] == [True, True, False, False], r)

# -- a connection that breaks
big = os.urandom(5 << 20)
n = len(tree())
p.give(big, "big.bin", stop=3 << 20, date=WHEN)
wait(lambda: not s.links or all(l.phone is None or l is not None and not l.files for l in s.links))
check("half a file has no name", len([k for k in tree() if phone.COMING not in k]) == n and any(k.startswith(phone.COMING) for k in tree()), list(tree())[-3:])
held = Phone(link, key=p.key)  # a phone that went out of reach: the computer hasn't noticed yet
x = held.begin(big, "big.bin", date=WHEN)
held.send(big[x["at"]:x["at"] + 1000], do="data", id=x["id"], at=x["at"])
p = Phone(link, key=p.key)
check("a phone that comes back takes the place of its old connection", wait(lambda: held.waiting is None, 10))
slow = 0
for _ in range(20):  # again and again, in the middle of a file
    x = p.begin(big, "big.bin", date=WHEN)
    p.send(big[x["at"]:x["at"] + 1000], do="data", id=x["id"], at=x["at"]) if x["ok"] else None
    t = time.monotonic()
    p = Phone(link, key=p.key)
    x = p.begin(big, "big.bin", date=WHEN)
    p.ask(do="drop", id=x.get("id"))
    slow = max(slow, time.monotonic() - t if x["ok"] else 99)
check("also twenty times in a row, without waiting", slow < 4, slow)
r = p.give(big, "big.bin", date=WHEN)
check("it goes on where it stopped", r["ok"] and 1 << 20 <= r["began"] <= 4 << 20 and read(tree()["Test iPhone/2026-07/big.bin"]) == big, r)
p.give(big + b"1", "big2.bin", stop=2 << 20, date=WHEN)
wait(lambda: not any(l.files for l in s.links))
part = next(v for k, v in tree().items() if k.startswith(phone.COMING))
with open(part, "r+b") as f:
    f.write(b"damaged!")
p = Phone(link, key=p.key)
r = p.give(big + b"1", "big2.bin", date=WHEN)
check("what was damaged meanwhile is noticed", not r["ok"] and "sent again" in r["why"] and not os.path.exists(part), r)
check("and then it works", p.give(big + b"1", "big2.bin", date=WHEN)["ok"])

# -- phones that don't behave
b0 = p.begin(b"12345", "odd.bin")
r = [p.ask(b"345", do="data", id=b0["id"], at=2), p.ask(b"123456789", do="data", id=b0["id"], at=0), p.ask(do="end", id=b0["id"])]
check("parts that don't fit are refused", not any(x["ok"] for x in r), r)
r = [p.ask(do="begin", name="x", size=5, sha="zz", bytes=5), p.ask(do="begin", name="x", size=-1, sha="0" * 64, bytes=-1), p.ask(do="begin", name="", size=1, sha="0" * 64, bytes=1),
     p.ask(do="begin", name="x", size=1 << 60, sha="0" * 64, bytes=1 << 60), p.ask(do="dance")]
check("nonsense is refused", not any(x["ok"] for x in r), r)
unexpected, threading.excepthook = [], lambda a: unexpected.append(f"{a.exc_type.__name__}: {a.exc_value}")
chance, odd = random.Random(4), [None, True, -1, 1 << 70, float("inf"), float("nan"), "", "../../x", "a" * 5000, "\0", [], [[]], {}, 0.5, "0" * 64]
for _ in range(25):
    q = Phone(link, key=p.key)
    try:
        for _ in range(20):
            data = bytes(chance.choice([0, 10, 1000]))
            m = dict(chance.choice([dict(do="begin", name="a", size=len(data), bytes=len(data), sha=sha(data)), dict(do="data", id=1, at=0), dict(do="end", id=1), dict(do="sure", size=5, sha="0" * 64), dict(do="have", files=[dict(size=5, sha="0" * 64)]), dict(do="drop", id=1)]))
            m[chance.choice(list(m))] = chance.choice(odd)
            q.send(data, **m)
    except Lost:
        pass
    time.sleep(.02)
    q.close()
p = Phone(link, key=p.key)
check("five hundred odd messages only end their own connection", p.ask(do="state")["ok"] and not unexpected, unexpected[:3])
check("and none of them stays behind", wait(lambda: len(s.links) == 1, 5), len(s.links))
threading.excepthook = threading.__excepthook__
x = p.begin(b"twice", "t.bin")
q2 = Phone(s.pair(), device="d7", name="Another one")
y = q2.begin(b"twice", "t.bin")
check("another device with the same file at the same time needn't send it", x["ok"] and y["ok"] and y["at"] == 5, (x, y))
y = q2.send(do="end", id=y["id"])
p.ask(b"twi", do="data", id=x["id"], at=0)
time.sleep(.2)
early = not y.empty()
p.ask(do="drop", id=x["id"])
check("if the first one gives up it hears that, and sends it itself", not early and not y.get(timeout=5)["ok"])
x = p.begin(b"both", "b.bin")
y = q2.begin(b"both", "b.bin")
y = q2.send(do="end", id=y["id"])
p.ask(b"both", do="data", id=x["id"], at=0)
u, v = p.ask(do="end", id=x["id"]), y.get(timeout=5)
check("otherwise both hear that it is there, once", u["ok"] and not u.get("have") and v["ok"] and v["have"] and sum(k.endswith("b.bin") for k in tree()) == 1, (u, v, list(tree())))
check("two phones with the same name get a folder each", phone.settings()[1] and Phone(s.pair(), name="Test iPhone", device="d8").hi["ok"] and [q["name"] for q in s.phones if q["id"] == "d8"] == ["Test iPhone 2"], s.phones)
check("until it is given up", q2.give(b"twice", "t.bin")["ok"])
q2.sock.sendall(struct.pack(">II", 1 << 30, 5))
check("a message that is far too long ends the connection", q2.send(do="state").get(timeout=10) is None)
for junk in (b"GET / HTTP/1.1\r\n\r\n", os.urandom(300), b""):
    c = socket.create_connection(("127.0.0.1", s.port)); c.sendall(junk); c.close()
many = [socket.create_connection(("127.0.0.1", s.port)) for _ in range(40)]
check("others that only hold the line don't stop a phone", p.ask(do="state")["ok"])
for c in many:
    c.close()
wait(lambda: len(s.links) < 5)
p = Phone(link, key=p.key)
check("and it lets others in again", p.hi["ok"])
real = shutil.disk_usage
shutil.disk_usage = lambda f: type(real(f))(1, 1, 10 << 20)
r = p.begin(b"no room", "full.bin")
shutil.disk_usage = real
check("a full disk is said before anything is sent", not r["ok"] and r["stop"] and "not enough space" in r["why"], r)

# -- packed on the phone
z = packed(a, "IMG_0009.JPG")
r = p.give(a, "IMG_0009.JPG", z, date=WHEN)
check("what the phone packed is restored, if originals are kept", r["ok"] and read(tree()["Test iPhone/2026-07/IMG_0009.JPG"]) == a and not any(k.endswith(".fka") for k in tree()), r)
c = picture(5)
z = bytearray(packed(c, "IMG_0010.JPG"))
z[len(z) // 3:len(z) // 2] = os.urandom(len(z) // 2 - len(z) // 3)
r = p.give(c, "IMG_0010.JPG", bytes(z), date=WHEN)
check("one that can't be restored is refused, and the original is asked for", not r["ok"] and r.get("again") and not any("0010" in k for k in tree()), r)
check("the original comes then", p.give(c, "IMG_0010.JPG", date=WHEN)["ok"])
r = p.give(picture(6), "IMG_0011.JPG", packed(picture(7), "IMG_0011.JPG"), date=WHEN)
check("a packed file of another photo is refused", not r["ok"] and r.get("again") and not any("0011" in k for k in tree()), r)
r = p.ask(do="sure", size=len(photo), sha=sha(photo))
check("it can say that it still has a photo, after reading it", r["ok"] and r["name"] == "IMG_0001.JPG", r)
f = tree()["Test iPhone/2026-07/IMG_0001.JPG"]
st = os.stat(f)
with open(f, "r+b") as h:
    h.seek(5000), h.write(b"damage")
os.utime(f, ns=(st.st_atime_ns, st.st_mtime_ns))
r = p.ask(do="sure", size=len(photo), sha=sha(photo))
check("it doesn't say so for a damaged one with the same size and date", not r["ok"], r)
check("and then it doesn't have it any more", p.ask(do="have", files=[dict(size=len(photo), sha=sha(photo))])["have"] == [False])
s.remove("d1")
check("a phone that was removed is cut off", wait(lambda: p.waiting is None) and not Phone(link, key=p.key).hi["ok"])
s.close()
check("nothing listens any more", wait(lambda: socket.socket().connect_ex(("127.0.0.1", s.port)) != 0, 5))

# -- kept as .fka
s = serve("in2", keep="fka", sort="one")
link = s.pair()
p = Phone(link, name="iPad", device="e1")
a, b, c = picture(11), picture(12), picture(13)
r = [p.give(a, "A.JPG", date=WHEN), p.give(b, "B.JPG", packed(b, "B.JPG"), date=WHEN)]
check("one comes as it is, one packed", all(x["ok"] for x in r), r)
check("both end as .fka", wait(lambda: sorted(tree("in2")) == ["iPad/A.JPG.fka", "iPad/B.JPG.fka"]), tree("in2"))
t = tree("in2")
check("of exactly the originals", original(t["iPad/A.JPG.fka"]) == (len(a), sha(a)) and original(t["iPad/B.JPG.fka"]) == (len(b), sha(b)))
check("they can be restored", subprocess.run([EXE, "check", *t.values()], capture_output=True).returncode == 0)
check("with their dates", all(abs(os.stat(v).st_mtime - WHEN) < 2 for v in t.values()))
check("it knows them by their original", p.ask(do="have", files=[dict(size=len(x), sha=sha(x)) for x in (a, b, c)])["have"] == [True, True, False])
check("the same again isn't stored twice", p.give(a, "A.JPG", date=WHEN).get("have") and len(tree("in2")) == 2)
check("another one with this name gets a number", p.give(c, "A.JPG", date=WHEN)["name"] == "A (2).JPG" and wait(lambda: "iPad/A (2).JPG.fka" in tree("in2")), tree("in2"))
noise = os.urandom(300000)
check("what doesn't get smaller stays as it is", p.give(noise, "noise.heic", date=WHEN)["ok"] and wait(lambda: s.packs == 0) and read(tree("in2")["iPad/noise.heic"]) == noise, tree("in2"))
check("it is still sure about all of them", all(p.ask(do="sure", size=len(x), sha=sha(x))["ok"] for x in (a, b, c, noise)))
with open(t["iPad/B.JPG.fka"], "r+b") as f:
    f.seek(os.path.getsize(t["iPad/B.JPG.fka"]) // 3)
    f.write(os.urandom(len(b) // 3))
check("but not about a damaged .fka", not p.ask(do="sure", size=len(b), sha=sha(b))["ok"])
check("the statistics count them", len([l for l in read(os.path.join(options.FOLDER, "history.tsv")).decode().splitlines() if "in2" in l]) == 3)
check("nothing is left to do, and no list of it", not os.path.exists(phone.TODO) and s.packs == 0)

# -- the connection is lost while the computer still checks a file, or before the phone has heard that it is safe
fka, d = s.fka, picture(17)
s.fka = lambda *x: (time.sleep(1.5), fka(*x))[1]
e = packed(d, "L.JPG")
x = p.begin(d, "L.JPG", e, date=WHEN)
p.ask(e, do="data", id=x["id"], at=0)
p.send(do="end", id=x["id"])
time.sleep(.3)
p.close()
p = Phone(link, name="iPad", device="e1", key=p.key)
x = p.begin(d, "L.JPG", e, date=WHEN)
t = time.monotonic()
y = p.ask(do="end", id=x["id"])
check("the phone comes back during that, and only waits for the answer", x["at"] == len(e) and y["ok"] and not y.get("have") and time.monotonic() - t > .4 and "iPad/L.JPG.fka" in tree("in2"), (x, y))
p.close()
p = Phone(link, name="iPad", device="e1", key=p.key)
x = p.begin(d, "L.JPG", e, date=WHEN)
check("or afterwards: nothing is sent again", x["at"] == len(e) and p.ask(do="end", id=x["id"])["ok"], x)
s.fka = fka
p.close()
p = Phone(link, name="iPad", device="e1", key=p.key)
os.unlink(tree("in2")["iPad/L.JPG.fka"])
x = p.begin(d, "L.JPG", e, date=WHEN)
check("unless it is gone again", x["ok"] and x["at"] == 0, x)
p.ask(do="drop", id=x["id"])
p.give(d, "L.JPG", e, date=WHEN)
try:
    p.sock.tls.unwrap()
except OSError:
    p.sock.flush()
wait(lambda: not any(l.phone and l.phone["id"] == "e1" for l in s.links))
p = Phone(link, name="iPad", device="e1", key=p.key)
x = p.begin(d, "L.JPG", e, date=WHEN)
check("a phone that had heard everything sends it again if it wants to", x["ok"] and x["at"] == 0, x)
p.ask(do="drop", id=x["id"])

# -- closed in the middle, and opened again
fka = s.fka
s.fka = lambda *x: (time.sleep(1), fka(*x))[1]
d = picture(14)
r = p.give(d, "D.JPG", date=WHEN)
s.close()
check("the phone hears that it is safe before it is packed", r["ok"] and read(tree("in2")["iPad/D.JPG"]) == d)
check("its packing waits for the next time", wait(lambda: os.path.exists(phone.TODO)) and b"D.JPG" in read(phone.TODO))
time.sleep(1.5)
extra = os.path.join(WORK, "old photos")
os.makedirs(extra)
e1, e2 = picture(15), picture(16)
open(os.path.join(extra, "mine.jpg"), "wb").write(e1)
open(os.path.join(extra, "packed.jpg.fka"), "wb").write(packed(e2, "packed.jpg"))
s.values["also"] = [extra]
s2 = phone.Server(EXE, dict(s.values, port=0), phone.settings()[1], lambda *a: told.append(a), "127.0.0.1")
check("it is packed then", wait(lambda: "iPad/D.JPG.fka" in tree("in2") and "iPad/D.JPG" not in tree("in2")), tree("in2"))
p = Phone(s2.pair(), name="iPad", device="e1", key=p.key)
check("photos in other folders count too", p.hi["ok"] and p.ask(do="have", files=[dict(size=len(x), sha=sha(x)) for x in (e1, e2, d, b"no")])["have"] == [True, True, True, False])

# -- many at the same time
left, who = [], dict(id="x", name="P0")


def in_and_out(k):
    for n in range(300):
        h = sha(b"%d %d" % (k, n))
        try:
            c = s2.begin(who, dict(name="x", size=9, bytes=9, sha=h))
            c.close()
            os.unlink(c.part)
            s2.leave(c.part)
        except OSError as e:
            left.append(e)


ts = [threading.Thread(target=in_and_out, args=(k,)) for k in range(4)]
[x.start() for x in ts], [x.join() for x in ts]
check("a file can start at the moment when another one ends", not left, (len(left), left[:2]))
ps = [Phone(s2.pair(), name=f"P{k}", device=f"m{k}") for k in range(4)]
lot = [[picture(100 + 10 * k + n, side=300) for n in range(6)] for k in range(4)]
bad_ones = []


def send(k):
    for n, x in enumerate(lot[k]):
        if not ps[k].give(x, f"IMG_{n}.JPG", date=WHEN)["ok"]:
            bad_ones.append((k, n))


ts = [threading.Thread(target=send, args=(k,)) for k in range(4)]
[x.start() for x in ts], [x.join() for x in ts]
check("four phones at the same time", not bad_ones and wait(lambda: s2.packs == 0, 120), (bad_ones, s2.packs))
t = tree("in2")
check("every photo is there, in the folder of its phone", all(original(t.get(f"P{k}/IMG_{n}.JPG.fka", "")) == (len(x), sha(x)) for k in range(4) for n, x in enumerate(lot[k])), sorted(t))
big = os.urandom(200 << 20)
began = time.perf_counter()
r = ps[0].give(big, "big.bin", step=4 << 20, date=WHEN)
print(f"      200 MB in {time.perf_counter() - began:.1f} s with everything checked ({200 / (time.perf_counter() - began):.0f} MB/s)")
check("a large file", r["ok"])
s2.close()
problems = [x for x in told if x[0] == "problem"]
check("no problem was told", not problems, problems)
shutil.rmtree(WORK, ignore_errors=True)
print(f"{good} passed, {bad} failed")
os._exit(bad > 0)
