"""ProRes RAW: made here, because no camera's film may be in the tests. Whole videos, damaged ones, and videos of a kind that isn't known."""
import math
import random
import struct
from window import *

rnd = random.Random(7)
SCAN = [0, 8, 1, 9, 16, 24, 17, 25, 2, 10, 3, 11, 18, 26, 19, 27, 32, 40, 33, 34, 41, 48, 56, 49, 42, 35, 43, 50, 57, 58, 51, 59,
        4, 12, 5, 6, 13, 20, 28, 21, 14, 7, 15, 22, 29, 36, 44, 37, 30, 23, 31, 38, 45, 52, 60, 53, 46, 39, 47, 54, 61, 62, 55, 63]
DC = [0x010, 0x021, 0x032, 0x033, 0x033, 0x033, 0x044, 0x044, 0x044, 0x044, 0x044, 0x044, 0x076]
ZEROS = [0x200, 0x100, 0, 0, 0x211, 0x211, 0x111, 0x111, 0x011, 0x011, 0x021, 0x021, 0x222] + [0x022] * 12 + [0x032, 0x032, 0x044]
OTHERS = [0x100, 0x111, 0x222, 0x222, 0x122, 0x122, 0x433, 0x433] + [0x233] * 6 + [0x033]


def code(o, book, v):
    switch, exp, rice = book >> 8, book >> 4 & 15, book & 15
    if v < (switch + 1) << rice:
        o.append("0" * (v >> rice) + "1" + (format(v & ((1 << rice) - 1), f"0{rice}b") if rice else ""))
    else:
        b = format(v - ((switch + 1) << rice) + (1 << exp), "b")
        o.append("0" * (len(b) - 1 - exp + switch + 1) + b)


def value_book(v):
    for top, book in ((0, 0), (1, 0x211), (3, 0x111), (6, 0x222), (9, 0x122), (17, 0x233), (19, 0x133), (41, 0x244), (93, 0x355)):
        if v <= top:
            return book
    return 0x166


def part(blocks):
    """The numbers of one colour in a tile."""
    o, n = [], len(blocks)
    p = blocks[0][0]
    code(o, 0x2BC, 2 * p if p >= 0 else -2 * p - 1)
    c, minus = 0, False
    for k in range(1, n):
        d, p = blocks[k][0] - p, blocks[k][0]
        book = 0x064 if k % 16 == 1 else DC[min((c + 1) // 2, 12)]
        c = 0 if d == 0 else 2 * abs(d) - ((d < 0) != minus)
        minus = d < 0
        code(o, book, c)
    v = [blocks[k % n][SCAN[k // n]] for k in range(64 * n)]
    last = max((k + 1 for k in range(n, 64 * n) if v[k]), default=n)
    book, zeros, others, at = 0x031, 0x000, 0x042, n

    def number(x):
        nonlocal book
        code(o, book, abs(x) - 1)
        book = value_book(abs(x) - 1)
        o.append("1" if x < 0 else "0")
    while at < 64 * n:
        run = at
        while run < last and v[run]:
            run += 1
        code(o, others, run - at)
        for x in v[at:run]:
            number(x)
        at = run
        if at == last:
            break
        while not v[at]:
            at += 1
        code(o, zeros, at - run - 1)
        zeros = ZEROS[min(at - run - 1, 27)]
        others = OTHERS[min(abs(v[at]) - 1, 14)]
        number(v[at])
        at += 1
    s = "".join(o)
    s += "0" * (-len(s) % 8)
    return int(s, 2).to_bytes(len(s) // 8, "big")


def frame(w, h, t, large=1.0):
    across, down = (w + 15) // 16, (h + 15) // 16
    tiles = []
    for y in range(down):
        x, n = 0, 16
        while x < across:
            while across - x < n:
                n //= 2
            parts = []
            for c in (2, 1, 3, 0):
                blocks = []
                for i in range(x, x + n):
                    b = [int(600 * math.sin(i / 9 + t / 20) * math.cos(y / 7) + 90 * c + rnd.gauss(0, 9))] + [0] * 63
                    rough = large * (1 + 6 * (math.sin(i / 5 + y / 3) > 0))
                    for k in range(1, 64):
                        b[k] = int(rnd.gauss(0, rough * 5 / (1 + (k & 7) + (k >> 3))))
                    blocks.append(b)
                parts.append(part(blocks))
            tiles.append(bytes([64, 3 + y % 3]) + b"".join(struct.pack(">H", len(p)) for p in parts[:3]) + b"".join(parts))
            x += n
    head = bytearray(152)
    head[:2] = struct.pack(">H", 152)
    head[3], head[4:8], head[8:12] = 1, b"test", struct.pack(">HH", w, h)
    head[70:72] = struct.pack(">H", 4 << 1 | 17)
    d = b"prrf" + head + b"".join(struct.pack(">H", len(i)) for i in tiles) + b"".join(tiles) + bytes(500)
    return struct.pack(">I", len(d) + 4) + d


def box(name, *d):
    d = b"".join(d)
    return struct.pack(">I", len(d) + 8) + name + d


def movie(path, codec, w, h, frames):
    places, at = [], 16
    for f in frames:
        places.append(at)
        at += len(f)
    u = struct.pack
    about = u(">I", 86) + codec + bytes(6) + u(">H", 1) + bytes(16) + u(">HH", w, h) + bytes(50)
    table = box(b"stbl", box(b"stsd", u(">II", 0, 1), about), box(b"stsz", u(">III", 0, 0, len(frames)), *(u(">I", len(f)) for f in frames)),
                box(b"stsc", u(">IIIII", 0, 1, 1, 1, 1)), box(b"stco", u(">II", 0, len(frames)), *(u(">I", p) for p in places)))
    with open(path, "wb") as f:
        f.write(box(b"free") + box(b"mdat", *frames)
                + box(b"moov", box(b"trak", box(b"mdia", box(b"hdlr", bytes(8), b"vide", bytes(12)), box(b"minf", table)))))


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
press("Compress"), wait()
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
