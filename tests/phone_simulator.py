"""The app itself on simulated devices: it pairs, sends the whole photo library to the real receiving side, and is photographed. Only on a Mac, after phone/build.sh simulator.
python tests/phone_simulator.py APP FOLDER_FOR_PICTURES "iPhone 17" "iPad Pro 11-inch (M5)" """
import faulthandler, json, os, random, re, shutil, subprocess, sys, tempfile, time
faulthandler.dump_traceback_later(1100, exit=True)  # where it hangs, if it does
WORK = tempfile.mkdtemp(prefix="fotarka_phone_")
os.environ["FOTARKA_SETTINGS"] = os.path.join(WORK, "settings")
here = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.join(here, "..", "source"), here]
from PIL import Image
import phone
from catalogue import original
from phone_client import sha
APP, SHOTS, NAMES = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), sys.argv[3:]
EXE = next(p for p in (os.path.join(here, "..", "fka"), os.path.join(here, "..", "source", "engine", "target", "release", "fka")) if os.path.isfile(p))
IDENT = "io.github.fotarka-app.phone"
good = bad = 0
os.makedirs(SHOTS, exist_ok=True)


def check(text, ok, more=""):
    global good, bad
    good, bad = good + bool(ok), bad + (not ok)
    print(("PASS  " if ok else "FAIL  ") + text, "" if ok else str(more)[:1800], flush=True)


def sim(*a, **env):
    r = subprocess.run(["xcrun", "simctl", *a], capture_output=True, text=True, env={**os.environ, **{"SIMCTL_CHILD_" + k: v for k, v in env.items()}}, timeout=300)
    return r.stdout + r.stderr


def allow(u):
    """Gives the app the whole photo library, as a person would. (simctl privacy doesn't do this for iOS 26.)"""
    import sqlite3
    sim("shutdown", u)
    c = sqlite3.connect(os.path.expanduser(f"~/Library/Developer/CoreSimulator/Devices/{u}/data/Library/TCC/TCC.db"))
    have = [r[1] for r in c.execute("PRAGMA table_info(access)")]
    row = {k: v for k, v in dict(service="kTCCServicePhotos", client=IDENT, client_type=0, auth_value=2, auth_reason=2, auth_version=2, flags=0, indirect_object_identifier="UNUSED", last_modified=int(time.time())).items() if k in have}
    c.execute(f"INSERT OR REPLACE INTO access ({','.join(row)}) VALUES ({','.join('?' * len(row))})", list(row.values()))
    c.commit(), c.close()
    sim("boot", u), sim("bootstatus", u, "-b")


def why(u):
    """Something took too long: what the app and the system say about it."""
    import glob
    for f in sorted(glob.glob(os.path.expanduser("~/Library/Logs/DiagnosticReports/Fotarka*")), key=os.path.getmtime)[-1:]:
        t = open(f, encoding="utf-8", errors="replace").read()
        d = json.loads(t.split("\n", 1)[1]) if f.endswith(".ips") else {}
        print("      CRASH", {k: d.get(k) for k in ("exception", "termination", "asi")})
        for th in d.get("threads", []):
            if th.get("triggered"):
                print("      ", [x.get("symbol") for x in th["frames"][:24]])
    print("      LOG", "\n      ".join(l[:400] for l in sim("spawn", u, "log", "show", "--last", "2m", "--style", "compact", "--predicate", 'process == "Fotarka" AND messageType >= 16').splitlines()[-25:]))
    sim("io", u, "screenshot", os.path.join(SHOTS, f"stuck-{time.time():.0f}.png"))


made = os.path.join(WORK, "made")
os.makedirs(made)
for k in range(12):
    i = Image.effect_mandelbrot((1600, 1200), (-2 + k / 14, -1.5, 1, 1.5), 90).convert("RGB")
    a = Image.linear_gradient("L").resize(i.size).convert("RGB")
    i = Image.blend(Image.merge("RGB", [c.point(lambda v, k=k, n=n: (v * (n + 2) + 20 * k) % 256) for n, c in enumerate(i.split())]), Image.blend(a, Image.effect_noise(i.size, 50).convert("RGB"), .3), .5)
    i.save(os.path.join(made, f"photo{k}.{'png' if k == 11 else 'jpg'}"), **({} if k == 11 else dict(quality=92)))
if shutil.which("ffmpeg"):
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-t", "4", "-pix_fmt", "yuv420p", os.path.join(made, "clip.mp4")])
everything = sorted(os.path.join(made, f) for f in os.listdir(made))
devices = {d["name"]: d["udid"] for r, l in sorted(json.loads(sim("list", "devices", "available", "-j"))["devices"].items()) if "iOS" in r for d in l}
told = []
for name in NAMES:
    u, short = devices[name], name.split()[0]
    sim("boot", u), sim("bootstatus", u, "-b")
    allow(u)
    print(f"      {name} is on")
    sim("status_bar", u, "override", "--time", "9:41", "--batteryState", "charged", "--batteryLevel", "100")
    print("     ", sim("install", u, APP).strip() or "installed")
    sim("addmedia", u, *everything)
    folder = os.path.join(WORK, short)
    os.makedirs(folder)
    s = phone.Server(EXE, {**phone.SETTINGS, "also": [], "port": 0, "folder": folder}, None, lambda *a: told.append(a))
    link = s.pair("My computer")
    box = sim("get_app_container", u, IDENT, "data").strip()
    notes = os.path.join(box, "Documents", "try.txt")

    def go(steps, until, most=90, **env):
        if os.path.exists(notes):
            os.unlink(notes)
        sim("terminate", u, IDENT)
        out = sim("launch", u, IDENT, TRY=steps, LINK=link, **env)
        end = time.monotonic() + most
        while time.monotonic() < end:
            t = open(notes, encoding="utf-8").read() if os.path.exists(notes) else ""
            if f"did {until}\n" in t:
                return t
            time.sleep(.2)
        why(u)
        return f"TIME IS UP {out} " + (open(notes, encoding="utf-8").read() if os.path.exists(notes) else "nothing was said")

    def shot(what):
        time.sleep(1.5)
        sim("io", u, "screenshot", os.path.join(SHOTS, f"{short}-{what}.png"))

    if "TIME IS UP" in (t := go("home", "home", 60)):
        check(f"{short}: the app starts", False, t)
        continue
    shot("1-first")
    t = go("scan", "scan", 60)
    check(f"{short}: a scanned code is asked about", "asks=true" in t, t)
    shot("0-scanned")
    t = go("pair,count", "count")
    check(f"{short}: it pairs, and counts what is new", "pair " in t and "none" not in t.split("\n")[0] and "new " in t and "new -1" not in t, t)
    shot("2-paired")
    t = go("new", "new"), shot("3-new")
    t = go("send,count", "send", 180, WAY="least")
    check(f"{short}: it sends the whole library", " wrong=0 " in t and "error=-" in t, t)
    shot("4-sent")
    end = time.monotonic() + 60
    while s.packs and time.monotonic() < end:
        time.sleep(.1)
    got = {}
    for d, _, fs in os.walk(folder):
        for f in fs:
            p = os.path.join(d, f)
            got[os.path.relpath(p, folder)] = original(p)[1] if f.endswith(".fka") else sha(open(p, "rb").read())
    print(f"      {short}: {t.strip().splitlines()[1:2]} {len(got)} files there")
    want = {sha(open(p, "rb").read()) for p in everything}
    check(f"{short}: every generated photo and video is there, exactly", want <= set(got.values()), (len(want), len(want & set(got.values())), sorted(got)))
    t = go("send,count", "count", 120)
    check(f"{short}: the next time there is nothing to send", "files=0" in t and "new 0" in t, t)
    t = go("sure", "sure", 120)
    n = [int(x) for x in re.findall(r"=(\d+)", t)][:4]
    check(f"{short}: before deleting, the computer reads all of it again", len(n) == 4 and n[0] == n[1] == n[2] > 0 and n[3] == 0, t)
    lost = next(os.path.join(d, f) for d, _, fs in os.walk(folder) for f in sorted(fs) if f.endswith(".fka"))
    with open(lost, "r+b") as f:  # one is damaged on the computer, with the same size and date
        f.seek(os.path.getsize(lost) // 2)
        f.write(b"damaged")
    when = os.stat(lost).st_mtime
    os.utime(lost, (when, when))
    t = go("sure", "sure", 120)
    m = [int(x) for x in re.findall(r"=(\d+)", t)][:4]
    check(f"{short}: and doesn't confirm one that is damaged there", len(m) == 4 and m[3] == 1 and m[2] == n[2] - 1, (os.path.basename(lost), t))
    settings = os.path.join(box, "Library", "Application Support", "settings.json")
    kept = json.load(open(settings, encoding="utf-8"))
    kept.pop("goals", None)  # as an older version of the app has saved them
    json.dump(kept, open(settings, "w", encoding="utf-8"))
    t = go("make", "make", FOLDER="Trips/Summer by the sea")
    check(f"{short}: after an update it is still paired, and it can make folders on the computer", "goal=Trips / Summer by the sea" in t and 'root ' + short + ': ["' in t and '"Trips"' in t and os.path.isdir(os.path.join(folder, "Trips", "Summer by the sea")), t)
    for n in ("Family", "Weddings", "Winter 2026"):
        os.makedirs(os.path.join(folder, n))
    t = go("all", "all", 120)
    got = [original(p)[1] if p.endswith(".fka") else sha(open(p, "rb").read()) for d, _, fs in os.walk(os.path.join(folder, "Trips")) for p in (os.path.join(d, f) for f in fs)]
    check(f"{short}: everything goes into that folder, and only the damaged one is sent again", " wrong=0 " in t and "error=-" in t and want <= set(got) and int(re.search("had=(\\d+)", t)[1]) >= int(re.search("files=(\\d+)", t)[1]) - 1, (t, len(want), len(want & set(got))))
    go("folder", "folder"), time.sleep(3), shot("9-folder")
    go("automatic,folder", "folder"), time.sleep(3), shot("9-folders")
    for k, p in enumerate(("choose", "free", "options"), 5):
        go(p, p), shot(f"{k}-{p}")
    sim("ui", u, "appearance", "dark")
    go("home", "home"), shot("8-dark")
    crash = [f for f in os.listdir(os.path.expanduser("~/Library/Logs/DiagnosticReports")) if f.startswith("Fotarka")] if os.path.isdir(os.path.expanduser("~/Library/Logs/DiagnosticReports")) else []
    check(f"{short}: it never crashed", not crash, crash)
    s.close()
    sim("shutdown", u)
check("no problem was told", not [x for x in told if x[0] == "problem"], [x for x in told if x[0] == "problem"])
print(f"{good} passed, {bad} failed")
os._exit(bad > 0)
