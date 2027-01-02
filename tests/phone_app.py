"""The part of the iPhone app that has no screen, against the real receiving side. Only on a Mac: phone/build.sh check makes the program first.
python tests/phone_app.py PROGRAM"""
import faulthandler, hashlib, os, random, re, shutil, subprocess, sys, tempfile, threading, time, unicodedata
faulthandler.dump_traceback_later(400, exit=True)  # where it hangs, if it does
WORK = tempfile.mkdtemp(prefix="fotarka_phone_")
os.environ["FOTARKA_SETTINGS"] = os.path.join(WORK, "settings")
here = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.join(here, "..", "source"), here]
from PIL import Image
import phone, qr
from catalogue import original
from phone_client import sha
TOOL, EXE = os.path.abspath(sys.argv[1]), next(p for p in (os.path.join(here, "..", "fka"), os.path.join(here, "..", "source", "engine", "target", "release", "fka")) if os.path.isfile(p))
good = bad = 0


def check(text, ok, more=""):
    global good, bad
    good, bad = good + bool(ok), bad + (not ok)
    print(("PASS  " if ok else "FAIL  ") + text, "" if ok else str(more)[:1500], flush=True)


r = subprocess.run([TOOL, "plan"], capture_output=True, text=True, timeout=60)
print(r.stdout, end="")
check("the choice between packing and sending", r.returncode == 0)

# -- the codes
made = []
for k, n in enumerate((3, 12, 25, 40, 60, 80, 104, 120, 150, 178, 200, 250, 280, 320, 360, 400)):
    t = "fotarka://" + "".join(random.Random(k).choices("abcdefghijkmnpqrstuvwxyz0123456789-_=&%.", k=n))
    made.append((os.path.join(WORK, f"qr{k}.png"), t))
    qr.picture(t, 600).save(made[-1][0])
r = [l.split("\t") for l in subprocess.run([TOOL, "qr", *(m[0] for m in made)], capture_output=True, text=True).stdout.splitlines()]
check("Apple's reader reads our QR codes, of all sizes", [e[2] for e in r if e[0] == "qr"] == [m[1] for m in made], [(len(m[1]), e[2] == m[1]) for m, e in zip(made, r)])

# -- files to send
files = os.path.join(WORK, "files")
os.makedirs(files)
for k in range(8):
    i = Image.effect_mandelbrot((1600, 1200), (-2 + k / 9, -1.5, 1, 1.5), 80).convert("RGB")
    Image.blend(i, Image.effect_noise(i.size, 50).convert("RGB"), .25).save(os.path.join(files, f"IMG_{k:04}.JPG"), quality=92)
i.crop((0, 0, 400, 300)).save(os.path.join(files, "Scr\u00e9en shot \u00e9.png"))
for n, size in (("IMG_0003.MOV", 9 << 20), ("empty.bin", 0), ("IMG_0100.HEIC", 1 << 20)):
    with open(os.path.join(files, n), "wb") as f:
        f.write(random.Random(n).randbytes(size))
WHAT = {n: open(os.path.join(files, n), "rb").read() for n in os.listdir(files)}
TOTAL = sum(map(len, WHAT.values()))
told = []


def serve(folder, port=0, **values):
    top = os.path.join(WORK, folder)
    os.makedirs(top, exist_ok=True)
    return phone.Server(EXE, {**phone.SETTINGS, "also": [], "port": port, "folder": top, **values}, None, lambda *a: told.append(a))


def send(link, way="automatic", checks=1, skip=1, background=False, folder=files, **env):
    p = subprocess.Popen([TOOL, link, folder, way, str(checks), str(skip)], stdout=subprocess.PIPE, text=True, env={**os.environ, **env})
    if background:
        return p
    return [l.rstrip("\n").split("\t") for l in p.communicate(timeout=180)[0].splitlines()], p.returncode


def arrived(folder):
    """What is there, by the original names, with the checksum of the original."""
    out = {}
    for d, _, fs in os.walk(os.path.join(WORK, folder)):
        for f in fs:
            p = os.path.join(d, f)
            out[unicodedata.normalize("NFC", f.removesuffix(".fka"))] = original(p)[1] if f.endswith(".fka") else sha(open(p, "rb").read())
    return out


RIGHT = {unicodedata.normalize("NFC", n): sha(b) for n, b in WHAT.items()}
sent = lambda r: next((int(e[1]) for e in r if e[0] == "sent"), -1)
for way, checks, keep in (("least", 1, "fka"), ("least", 0, "plain"), ("fastest", 1, "fka"), ("automatic", 1, "fka"), ("automatic", 0, "plain")):
    name = f"{way} {checks} {keep}"
    s = serve(name, keep=keep)
    r, code = send(s.pair(), way, checks, SURE="1")
    end = time.monotonic() + 60
    while s.packs and time.monotonic() < end:
        time.sleep(.05)
    check(f"{name}: everything arrives, exactly", code == 0 and arrived(name) == RIGHT, (code, arrived(name), r[-6:]))
    here_ = [e for e in r if e[0] == "state" and e[2] == "packing"]
    print(f"      {name}: {sent(r) / 1e6:.1f} of {TOTAL / 1e6:.1f} MB sent, {len(here_)} packed on this side, {[e[2] for e in r if e[0] == 'sent']} s")
    check(f"{name}: {'less' if way == 'least' else 'as much'} data goes over the network", 0 < sent(r) < TOTAL * .97 if way == "least" else sent(r) == TOTAL if way == "fastest" else 0 < sent(r) <= TOTAL)
    check(f"{name}: the computer reads all of it again, and is sure", [e[2] for e in r if e[0] == "sure"] == ["true"] * len(WHAT), [e for e in r if e[0] == "sure"])
    key = next(e[1] for e in r if e[0] == "key")
    r, code = send(s.pair(), way, checks, KEY=key)
    check(f"{name}: a second time nothing is sent", code == 0 and sent(r) == 0 and arrived(name) == RIGHT, r[-3:])
    s.close()

# -- folders on the computer
s = serve("chosen", keep="plain")
r, code = send(s.pair(), BROWSE="Trips/\u00c9t\u00e9 a:b")
key = next(e[1] for e in r if e[0] == "key" and e[1])
made = [e[1] for e in r if e[0] == "made"]
check("folders can be made, and seen", code == 0 and [unicodedata.normalize("NFC", m) for m in made] == ["Trips", "Trips/\u00c9t\u00e9 a_b"] and [e[1:3] for e in r if e[0] == "list"][:2] == [["chosen", ""], ["chosen", "Trips"]] and os.path.isdir(os.path.join(WORK, "chosen", "Trips", "\u00c9t\u00e9 a_b")), r)
inside = lambda *d: {k: v for k, v in arrived(os.path.join("chosen", *d)).items()}
r, code = send(s.pair(), "least", KEY=key, INTO="Trips", SURE="1")
check("files go into the chosen one, and nowhere else", code == 0 and inside("Trips") == RIGHT and sorted(os.listdir(os.path.join(WORK, "chosen"))) == ["Trips"] and [e[2] for e in r if e[0] == "sure"] == ["true"] * len(WHAT), (r[-3:], os.listdir(os.path.join(WORK, "chosen"))))
r, code = send(s.pair(), KEY=key, INTO=made[1])
check("into another one they come without being sent again", code == 0 and sent(r) == 0 and inside(*made[1].split("/")) == RIGHT, (r[-3:], inside(*made[1].split("/"))))
os.makedirs(os.path.join(WORK, "chosen", "Third"))
r, code = send(s.pair(), KEY=key, INTO="Third", FILL="0")
check("unless they should stay where they are", code == 0 and sent(r) == 0 and not inside("Third"), r[-3:])
r, code = send(s.pair(), KEY=key, INTO="Third", FILL="0", skip=0, way="fastest")
check("without skipping they are sent", code == 0 and sent(r) == TOTAL and inside("Third") == RIGHT, r[-3:])
r, code = send(s.pair(), KEY=key, INTO="Not there")
check("a folder that is gone is said once, before anything is sent", code == 3 and "Choose another one" in str(r) and not [e for e in r if e[0] == "state"], r)
can, phone.CAN = phone.CAN, []
r, code = send(s.pair(), KEY=key, INTO="Third")
check("with an older version on the computer that is said", code == 3 and "1.20.0" in str(r), r)
r, code = send(s.pair(), KEY=key)
check("without a folder it works with that too", code == 0 and sent(r) == 0, r[-3:])
phone.CAN = can
nas = os.path.join(WORK, "nas")
s.change(copy=nas)
r, code = send(s.pair(), KEY=key, SURE="1")
check("why the phone should keep its files is said", "second folder can't be reached" in str([e for e in r if e[0] == "sure"]) and not [e for e in r if e[0] == "sure" and e[2] == "true"], r[-3:])
os.makedirs(nas)
s.change(copy=nas)
send(s.pair(), KEY=key, SURE="1")
end = time.monotonic() + 60
while (s.second.todo or s.second.now) and time.monotonic() < end:
    time.sleep(.05)
r, code = send(s.pair(), KEY=key, SURE="1")
check("and when both folders have them, they may go", [e[2] for e in r if e[0] == "sure"] == ["true"] * len(WHAT) and arrived("nas") == RIGHT, (r[-5:], arrived("nas")))
s.close()

# -- without skipping, and with the connection going away
s = serve("again", keep="plain")
port, link, lines = s.port, s.pair(), []
p = send(link, "fastest", background=True)
t = threading.Thread(target=lambda: [lines.append(l.rstrip("\n").split("\t")) for l in p.stdout], daemon=True)
t.start()
for _ in range(3):
    time.sleep(.25)
    s.close()
    time.sleep(.3)
    s = serve("again", port, keep="plain")
p.wait(120), t.join(5)
check("a computer that goes away and comes back: it goes on by itself", p.returncode == 0 and arrived("again") == RIGHT and ["line", "-"] in lines, (p.returncode, arrived("again"), lines[-8:]))
key = next(l[1] for l in lines if l[0] == "key")
r, code = send(link, "fastest", 1, 0, KEY=key)
check("without skipping they are sent again, but not stored twice", code == 0 and sent(r) == TOTAL and arrived("again") == RIGHT, (code, r[-2:], arrived("again")))
s.close()

# -- the computer can't restore what was packed
s = serve("broken", keep="plain")
real, n = s.fka, []


def broken(*a):
    if a[0] == "unpack" and len(n) < 3:
        n.append(1)
        return []
    return real(*a)


s.fka = broken
r, code = send(s.pair(), "least")
check("what can't be restored there is sent once more, as it is", code == 0 and len(n) == 3 and arrived("broken") == RIGHT, (code, n, arrived("broken")))
key = next(e[1] for e in r if e[0] == "key")

# -- an iPhone and an iPad with the same photos, at the same time
for way in ("fastest", "least"):
    b2 = serve("both " + way, keep="plain")
    two = []
    for d in ("iphone", "ipad"):
        two.append(send(b2.pair(), way, background=True, DEVICE=d))
        end = time.monotonic() + 20
        while b2.code and time.monotonic() < end:  # the code works once
            time.sleep(.005)
    r2 = [[l.split("\t") for l in p.communicate(timeout=180)[0].splitlines()] for p in two]
    wrong = [e for r in r2 for e in r if e[0] == "error" or e[0] == "state" and "failed" in e[2]]
    check(f"{way}: two devices with the same files at the same time: everything arrives, and nothing is refused", [p.returncode for p in two] == [0, 0] and not wrong and arrived("both " + way) == RIGHT, (wrong, arrived("both " + way)))
    print(f"      {way}: both together sent {sum(map(sent, r2)) / 1e6:.1f} MB of 2 x {TOTAL / 1e6:.1f} MB")
    check(f"{way}: and most of it only once", sum(map(sent, r2)) < TOTAL * 1.4, [sent(r) for r in r2])
    b2.close()

# -- it stops, and only talks to the right one
link = s.pair()
out, _ = (p := send(link, "least", 1, 0, KEY=key, STOP="0.4", background=True)).communicate(timeout=30)
check("it stops when it is told to", p.returncode == 3 and "doesn't stop" not in out, (p.returncode, out[-300:]))
check("and its temporary files are gone", not [f for f in os.listdir(tempfile.gettempdir()) if f.startswith("fotarka check")], os.listdir(tempfile.gettempdir()))
r, code = send(link, KEY="wrong")
check("a computer that doesn't know this phone says so", code == 3 and "Pair them again" in str(r), r)
p = send(re.sub("f=[^&]+", "f=" + "A" * 43, link), KEY=key, background=True)
time.sleep(14)
p.kill()
out = p.communicate()[0]
check("another computer at the same address isn't told anything", "key\t" not in out and "Looking for" in out, out)
r, code = send(re.sub("a=[^&]+", "a=192.0.2.77", re.sub("h=[^&]+", "h=nowhere.local", link)), KEY=key)
check("a computer with a new address is found on the network", code == 0, (code, phone.addresses(), r[-4:]))
s.close()

# -- a video of more than 4 GB, with a break in the middle
if shutil.disk_usage(WORK).free > 16 << 30:
    large = os.path.join(WORK, "large")
    os.makedirs(large)
    block, h, size = random.Random(5).randbytes(8 << 20), hashlib.sha256(), 0
    with open(os.path.join(large, "IMG_9000.MOV"), "wb") as f:
        while size < 4400 << 20:
            b = size.to_bytes(8) + block[8:]
            f.write(b), h.update(b)
            size += len(b)
    s, lines, began = serve("large there", keep="plain"), [], time.monotonic()
    port = s.port
    p = send(s.pair(), "fastest", background=True, folder=large)
    part = os.path.join(WORK, "large there", phone.COMING)
    while time.monotonic() < began + 120 and not any(os.path.getsize(os.path.join(part, f)) > 2200 << 20 for f in (os.listdir(part) if os.path.isdir(part) else [])):
        time.sleep(.02)
    s.close()
    time.sleep(1)
    s = serve("large there", port, keep="plain")
    r = [l.split("\t") for l in p.communicate(timeout=300)[0].splitlines()]
    memory = next((int(e[1]) for e in r if e[0] == "memory"), 1 << 40)
    print(f"      {size / 1e9:.1f} GB in {time.monotonic() - began:.0f} s, sent {sent(r) / 1e9:.2f} GB, with {memory / 1e6:.0f} MB of memory")
    check("without needing much memory", memory < 200e6, memory)
    there = [os.path.join(d, f) for d, _, fs in os.walk(os.path.join(WORK, "large there")) for f in fs]
    with open(there[0], "rb") as f:
        same = hashlib.file_digest(f, "sha256").hexdigest() == h.hexdigest()
    # (up to 12 MB may have arrived without the phone hearing of it: it counts only what was confirmed)
    check("a video of more than 4 GB arrives exactly, with a break in the middle", p.returncode == 0 and same and len(there) == 1 and size - (12 << 20) <= sent(r) < size + (100 << 20), (p.returncode, same, there, sent(r), r[-4:]))
    s.close()
check("no problem was told", not [x for x in told if x[0] == "problem" and "sends the original" not in x[1]], [x for x in told if x[0] == "problem"])
shutil.rmtree(WORK, ignore_errors=True)
print(f"{good} passed, {bad} failed")
os._exit(bad > 0)
