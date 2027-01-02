"""What the tests of receiving have in common: generated pictures, a receiving side in a temporary folder, and looking at what came."""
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
    return phone.Server(EXE, {**phone.SETTINGS, "also": [], "port": 0, "folder": top, **values}, list(phone.settings()[1]), lambda *a: told.append(a), "127.0.0.1")


def tree(folder="in"):
    top = os.path.join(WORK, folder)
    return {os.path.relpath(os.path.join(d, f), top).replace(os.sep, "/"): os.path.join(d, f) for d, _, fs in os.walk(top) for f in fs}


read = lambda p: open(p, "rb").read()
WHEN = time.mktime((2026, 7, 14, 12, 0, 0, 0, 0, -1))


def end():
    """No problem may have been told, apart from those that a test wanted."""
    problems = [x for x in told if x[0] == "problem"]
    check("no problem was told", not problems, problems)
    shutil.rmtree(WORK, ignore_errors=True)
    print(f"{good} passed, {bad} failed")
    os._exit(bad > 0)
