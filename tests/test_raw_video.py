"""ProRes RAW: made here, because no camera's film may be in the tests. Whole videos, damaged ones, and videos of a kind that isn't known."""
from window import *
from raw_film import frame, movie, rnd

src, out, back = (os.path.join(WORK, n) for n in ("in", "out", "back"))
os.makedirs(src)
good = [frame(600, 330, t) for t in range(9)]  # not a multiple of 16: the last tiles of a row are shorter
good[5] = good[4]
movie(os.path.join(src, "good.mov"), b"aprn", 600, 330, good)
movie(os.path.join(src, "best.mov"), b"aprh", 256, 144, [frame(256, 144, t, 12) for t in range(5)])
bad = list(good)
for k, f in enumerate(good):
    d = bytearray(f)
    for _ in range(3):
        d[rnd.randrange(900, len(d) - 600)] ^= 1 << rnd.randrange(8)
    bad[k] = bytes(d)
bad[1] = bad[1][:len(bad[1]) // 2]  # half of a frame, and one that is something else
bad[7] = rnd.randbytes(9000)
movie(os.path.join(src, "damaged.mov"), b"aprn", 600, 330, bad)
NAMES = sorted(os.listdir(src))
made = {}
for name, set_ in (("", {}), (" without AVX2", {"FOTARKA_NO_AVX2": "1"})):
    os.environ.update(set_)
    code_, lines = fka("pack", "-o", out + name, src)
    code2, _ = fka("unpack", "-o", back + name, out + name)
    [os.environ.pop(k) for k in set_]
    here = {f: os.path.join(a, f) for a, _, fs in os.walk(back + name) for f in fs}
    packed = {f: os.path.join(a, f) for a, _, fs in os.walk(out + name) for f in fs}
    check(f"ProRes RAW{name}: all are packed and come back exactly", code_ == code2 == 0 and sorted(here) == NAMES and all(sha(here[n]) == sha(os.path.join(src, n)) for n in NAMES), lines)
    made[name] = {n: sha(p) for n, p in packed.items()}
left = {n: os.path.getsize(p) / os.path.getsize(os.path.join(src, n[:-4])) for n, p in packed.items()}
check("the model is used, for damaged videos too", left["good.mov.fka"] < .85 and left["damaged.mov.fka"] < .92, left)
check("the same file with and without AVX2", made[""] == made[" without AVX2"])
one = packed["good.mov.fka"]
fka("pack", "--no-repair", "-o", os.path.join(WORK, "bare"), os.path.join(src, "good.mov"))
with open(next(os.path.join(a, f) for a, _, fs in os.walk(os.path.join(WORK, "bare")) for f in fs), "rb") as f:
    bare = f.read()  # without repair data the damage reaches the method itself
with open(one, "rb") as f:
    whole = f.read()
check("the header has a number that older versions refuse", struct.unpack_from("<I", whole, 20)[0] == 5, whole[:32])

# -- damaged packed files: never a crash, never a wrong video
wrong = []
folder = os.path.join(WORK, "hurt")
os.makedirs(folder)
for k in range(24):
    d = bytearray(bare if k % 2 else whole)
    for _ in range(1 + k % 3 * 40):
        d[rnd.randrange(70, len(d))] ^= 1 << rnd.randrange(8)
    with open(os.path.join(folder, f"{k}.mov.fka"), "wb") as f:
        f.write(d)
code_, lines = fka("unpack", "-o", os.path.join(WORK, "hurt back"), folder)
real = sha(os.path.join(src, "good.mov"))
for a, _, fs in os.walk(os.path.join(WORK, "hurt back")):
    wrong += [f for f in fs if sha(os.path.join(a, f)) != real]
check("24 damaged files: repaired or refused, none is wrong", code_ in (0, 1) and not wrong and sum(l[0] in ("ok", "fail", "mend") for l in lines) == 24, (code_, wrong, lines[-3:]))

# -- a video that Fotarka has no method for says so
for size in (200_000, 900_000):
    p = os.path.join(WORK, f"other {size}.mov")
    movie(p, b"xyz1", 640, 360, [rnd.randbytes(size) for _ in range(6)])
    lines = fka("pack", p)[1]
    check(f"a video of an unknown kind, {size * 6 >> 20} MB: the message says that it isn't supported", [l[2] for l in lines if l[0] == "keep"] == ["This kind of video (xyz1) is not supported yet, so it can't be made smaller."] and not os.path.exists(p + ".fka"), lines)
p = os.path.join(WORK, "strange.mov")
movie(p, b"\x01\n\t\xff", 640, 360, [rnd.randbytes(200_000) for _ in range(6)])
check("an unreadable name of a codec is left out", [l[2] for l in fka("pack", p)[1] if l[0] == "keep"] == ["This kind of video is not supported yet, so it can't be made smaller."])
p = os.path.join(WORK, "noise.bin")
with open(p, "wb") as f:
    f.write(rnd.randbytes(5_000_000))
check("other files keep the old message", [l[2] for l in fka("pack", p)[1] if l[0] == "keep"] == ["It can't be made smaller."])

# -- the prediction view, while it is packed and while it is restored
import watch
for name, p in (("packing", os.path.join(src, "good.mov")), ("restoring", one)):
    rec = os.path.join(WORK, name)
    subprocess.run([EXE, "watch", p, rec], stdin=subprocess.DEVNULL)
    r = watch.Recording(rec)
    check(f"the prediction view while {name}", r.kind in watch.KINDS and (r.kind, r.w, r.h) == (8, 38, 21) and all(len(i.convert("L").getcolors()) > 20 for i in r.pictures) and any(r.looks), (r.kind, r.w, r.h))
    if os.environ.get("SHOW"):
        [i.resize((760, 420)).save(f"{os.environ['SHOW']}{name}{k}.png") for k, i in enumerate(r.pictures)]

# -- what the window, Lightroom and planned work make of a video that isn't supported
import jobs, plugin
places = [os.path.join(WORK, "folder", n) for n in ("a.mov", "good.mov", "noise.mp4")]
os.makedirs(os.path.dirname(places[0]))
movie(places[0], b"xyz1", 640, 360, [rnd.randbytes(200_000) for _ in range(6)])
shutil.copy(os.path.join(src, "good.mov"), places[1])
with open(places[2], "wb") as f:
    f.write(rnd.randbytes(5_000_000))
app.add([places[0], places[2]])
press("Compress"), wait(lambda: not app.proc and state(places[0]) and state(places[2]))
check("the list says that it isn't supported", state(places[0]).startswith("left as it is: this kind of video (xyz1) is not supported yet"), state(places[0]))
check("other files: as before", state(places[2]).startswith("left as it is: can't be made smaller"), state(places[2]))
w = plugin.Plugin(EXE, "archive", [places[0]])
w.archive()
check("Lightroom says it too", w.result[places[0]] == "This kind of video (xyz1) is not supported yet", w.result)
old = time.time() - 9999
[os.utime(p, (old, old)) for p in places]
info = [os.stat(p) for p in places]
os.makedirs(os.path.dirname(jobs.KEPT), exist_ok=True)
with open(jobs.KEPT, "w", encoding="utf-8") as f:  # as version 1.4 left it: all three could not get smaller
    f.writelines(f"{p}\t{i.st_size}\t{i.st_mtime_ns}\n" for p, i in zip(places, info))
now = time.time
jobs.time.time = lambda: now() + 1000  # they are not new any more
tried = []
for _ in range(2):
    run = jobs.Run(EXE, dict(id="t", kind="compress", folders=[os.path.dirname(places[0])], out="", copy=""))
    run.values["take_video"] = "1"
    pack = run.pack
    run.pack = lambda *a, files=None: (tried.append(sorted(os.path.basename(p) for p, _ in files)), pack(*a, files=files))[1]
    run.compress()
jobs.time.time = now
check("planned work tries MOV files of older versions again, once", tried == [["a.mov", "good.mov"]] and os.path.exists(places[1] + ".fka"), tried)
root.destroy()
done()
