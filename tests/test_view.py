"""The prediction view, engine: every kind of file and every method is recorded, and the result is the same with and without it."""
import subprocess
import time
from all_files import *

sys.path.insert(0, SOURCE)
import watch

before = {n: sha(at(n)) for n in WANT}


def seen(path, *flags, use="0", name="trace"):
    """The recording of one file; or the message."""
    to = join(WORK, name)
    r = subprocess.run([EXE, "watch", path, to, "4", *flags], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", env={**os.environ, "FOTARKA_USE_GPU": use})
    if r.returncode:
        return r.stderr.strip()
    r = watch.Recording(to)
    os.unlink(to)
    return r


def sound(r):
    """Is everything there, and at its place?"""
    if isinstance(r, str):
        return False
    across, down = r.w * r.cell, r.h * r.cell
    order = r.starts[0] == 0 and all(a < b for a, b in zip(r.starts, r.starts[1:])) if r.strips else False
    looks = [l for s in r.looks for l in s]
    return (r.kind in watch.KINDS and r.method in watch.METHODS and len(r.pictures) == 4 and len({p.size for p in r.pictures}) == 1 and order and r.length > 0 and r.now > 0 and r.was > 0
            and all(l[0] < across + r.cell and l[1] < down + r.cell and len(l[6]) == len(l[7]) == len(l[8]) and l[5] >= 0 for l in looks)
            and (r.order != watch.ROWS or r.starts[-1] == len(r.times)))


records = {}
for name, (kind, size, methods) in WANT.items():
    r = records[name] = seen(at(name))
    check(f"{name}: recorded", sound(r) and r.kind == kind and (not size or (r.w, r.h) == size) and r.method in methods and os.path.basename(r.name) == name, r if isinstance(r, str) else (r.kind, r.w, r.h, r.method, r.was, r.now))
check("nothing was changed or saved", {n: sha(at(n)) for n in WANT} == before and sorted(os.listdir(src)) == sorted(WANT))
r = records["noise.dat"]
check("data that stays as it is says why", r.method == "none" and "smaller" in r.why and r.now >= r.was, (r.method, r.why))
check("a photo that was held upright is shown so", records["upright.jpg"].pictures[0].height > records["upright.jpg"].pictures[0].width and records["photo.jpg"].pictures[0].height < records["photo.jpg"].pictures[0].width)
r = records["photo.jpg"]
a, b = r.pictures[0].resize((90, 60)).convert("L"), picture.resize((90, 60)).convert("L")
check("the picture is the picture", sum(abs(x - y) for x, y in zip(a.tobytes(), b.tobytes())) / 5400 < 12)
open(join(WORK, "empty.txt"), "w").close()
check("an empty file: a message", seen(join(WORK, "empty.txt")) == "This file is empty.", seen(join(WORK, "empty.txt")))
check("no file: a message", str(seen(join(WORK, "nowhere.txt"))).startswith("Can't read this file"))

# -- the other methods
r = seen(at("film.R3D"), "--fast-video")
check("the fast method for videos", sound(r) and (r.kind, r.method, r.device, r.order) == (5, "fast", "", watch.BOARD) and any(r.looks[0]) and any(r.looks[1]), r if isinstance(r, str) else (r.method, r.device, r.order))
if FFMPEG:
    r = seen(at("prores.mov"), "--fast-video")
    check("also for ProRes", sound(r) and (r.kind, r.method) == (4, "fast"), r if isinstance(r, str) else r.method)
if CARDS:
    r = seen(at("film.R3D"), use="1")
    check("on the graphics card", sound(r) and r.method == "fast" and r.device in CARDS, r if isinstance(r, str) else (r.method, r.device))
    r = seen(at("large.arw"), use="1")
    check("a photo on the graphics card: from coarse to fine", sound(r) and r.method == "card" and r.device in CARDS and r.order == watch.COARSE and len(r.times) == 5 and sum(map(bool, r.looks)) == 4, r if isinstance(r, str) else (r.method, r.device, r.order))
    a, b = (i.resize((130, 90)) for i in (r.pictures[0], records["large.arw"].pictures[0]))
    check("it shows the same picture as the usual method", max(v[1] for v in ImageChops.difference(a, b).getextrema()) < 30, ImageChops.difference(a, b).getextrema())

# -- packed files, and archives
for flags, folder in (([], "plain"), (["--fast-video", "--gpu"], "fast")):
    code, lines = fka("pack", *flags, "-o", join(WORK, folder), *map(at, WANT))
    packed = [n for n in WANT if os.path.exists(join(WORK, folder, n + ".fka"))]
    check(f"packed {flags}", code == 0 and len(packed) >= len(WANT) - 2, [l for l in lines if l[0] in ("keep", "fail", "end")])
    for n in packed:
        r = seen(join(WORK, folder, n + ".fka"))
        small = os.path.getsize(at(n)) < 70_000
        check(f"{n}.fka {folder}: recorded while it is restored", sound(r) and r.kind == WANT[n][0] or small and isinstance(r, str), r if isinstance(r, str) else (r.kind, r.method))
code, lines = fka("archive", "-o", join(WORK, "archives"), src)
r = seen(join(WORK, "archives", "in.fka"))
check("an archive: its largest file is shown", sound(r), (r, code, lines[-3:]))

# -- the result is the same while somebody looks
for flags in ([], ["--fast-video"], *([["--gpu"]] if CARDS else [])):
    to = join(WORK, "looked at" + "".join(flags))
    p = subprocess.Popen([EXE, "pack", "--no-repair", "--lines", *flags, "-o", to, *map(at, WANT)], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, encoding="utf-8")
    live, parts = join(WORK, "live"), []
    p.stdin.write(f"watch {live}\n"), p.stdin.flush()
    while p.poll() is None:
        try:
            parts.append(watch.Recording(live))
            os.unlink(live)
        except (OSError, struct.error):
            time.sleep(.005)
    p.stdin.close()
    fka("pack", "--no-repair", *flags, "-o", to + " not", *map(at, WANT))
    a, b = ({n: sha(join(f, n)) for n in os.listdir(f)} for f in (to, to + " not"))
    check(f"the same files with and without the view {flags}", a == b and len(a) >= len(WANT) - 2, [n for n in a if a[n] != b.get(n)])
    check(f"recordings while they were packed {flags}: {len(parts)}", len(parts) > 3 and all(map(sound, parts)) and len({r.kind for r in parts}) > 1, [(r.kind, r.method) for r in parts])
done()
