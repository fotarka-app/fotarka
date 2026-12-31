"""R3D and ProRes videos packed with the fast method, by the processor (--fast-video) and with the graphics card (--gpu). R3D files are made here: no camera's film may be in the tests."""
import random
from common import *

OLDER = os.environ.get("OLDER")
rnd = random.Random(5)
join = os.path.join
src = join(WORK, "in")
os.makedirs(src)
RED, PRORES = 13, 12  # groups of the new kinds


# -- R3D: blocks of 16 x 16 numbers, eight of them in a part, four parts in a tile
def prefix(n):
    """A code table as in the file: `n` symbols, the first ones with fewer bits."""
    codes = [(i + 2, (1 << i + 2) - 2) for i in range(min(n, 4))]
    left, bits = n - len(codes), max(1, (n - len(codes) - 1).bit_length())
    return codes + [(5 + bits, (0b11111 << bits | i)) for i in range(left)]


FIRST, SIZES, RUNS = (prefix(n) for n in (7, 18, 9))
bits_of = lambda t, k: format(t[k][1], f"0{t[k][0]}b")
far = lambda g, v, k: "0" * g + "1" + (format(v & (1 << k) - 1, f"0{k}b") if k else "")


def average(v):
    m = abs(v)
    if m < 32:
        s = bits_of(FIRST, m >= 16) + far(m >> 2 & 3, m, 2)
    elif m < 512:
        k = m.bit_length() - 3
        s = bits_of(FIRST, k - 1) + far(m >> k & 3, m, k)
    else:
        r = m - 512 + 128
        g = r.bit_length() - 8
        s = bits_of(FIRST, 6) + far(g, r, 7 + g)
    return s + ("" if m == 0 else "1" if v < 0 else "0")


def number(table, add, m):
    if m < 4:
        return bits_of(table, m + add)
    if m < 64:
        k = m.bit_length() - 3
        return bits_of(table, 4 + k + add) + far(m >> k & 3, m, k)
    r = m - 48
    g = r.bit_length() - 5
    return bits_of(table, 8 + add) + far(g, r, 4 + g)


KNOWN = {}


def part(v):
    o, at, end = [average(x) for x in v[:8]], 8, len(v)
    while at < end:
        if v[at] == 0:
            a = at
            while at < end and v[at] == 0:
                at += 1
            o.append(number(RUNS, 0, at - a - 1))
        else:
            k = v[at], at + 1 < end and v[at + 1] == 0
            if k not in KNOWN:
                KNOWN[k] = number(SIZES, 9 if k[1] else 0, abs(k[0]) - 1) + ("1" if k[0] < 0 else "0")
            o.append(KNOWN[k])
            at += 1
    s = "".join(o)
    return len(s), int(s + "0" * (-len(s) % 8), 2).to_bytes((len(s) + 7) // 8, "big")


def r3d(path, across, rows, count):
    """A film: numbers that get smaller towards the fine ones, and change a little from frame to frame."""
    head = bytearray(0x1260)
    head[0x1010:0x101C] = struct.pack(">BBHHHHH", 1, 3, across * 128, rows * 16, 2048, across * rows, 0)
    head[0x121C:0x121C + 68] = b"".join(struct.pack(">H", n << 12 | c) for n, c in FIRST + SIZES + RUNS)
    base = [[[rnd.randrange(-200, 200) if k == 0 else rnd.randrange(-9, 10) for k in range(8)] + [int(rnd.gauss(0, 60 / (1 + (k // 8) ** .8))) for k in range(8, rnd.randrange(700, 2049))] for _ in range(4)] for _ in range(across * rows)]
    out = [bytes(4) + b"RED2" + bytes(504)]
    out[0] = struct.pack(">I", 512) + out[0][4:]
    for t in range(count):
        d = bytearray(head)
        for k, tile in enumerate(base):
            lengths, parts = [], []
            for p, v in enumerate(tile):
                if t and k % 3:  # (the others stay as they are)
                    for _ in range(300):
                        a = rnd.randrange(len(v))
                        v[a] += rnd.choice((-1, 1)) if v[a] or a < 8 else 0
                w = v[:]
                while len(w) > 8 and w[-1] == 0:
                    w.pop()
                n, b = part(w)
                if t == 2 and k == 3 and p == 1:
                    b = rnd.randbytes(len(b))  # one part is something else
                lengths.append(n)
                parts.append(b)
            d += bytes([20 + (k % 7 == 0) + (t > 3)]) + struct.pack(">4H", *lengths) + b"".join(parts)
        d[:8] = struct.pack(">I", len(d)) + b"RDI\x01"
        out.append(bytes(d) + bytes(-len(d) % 512))
        out.append((struct.pack(">I", 512) + b"RDA\x01" + rnd.randbytes(504)))  # sound
    with open(path, "wb") as f:
        f.write(b"".join(out))


r3d(join(src, "film.R3D"), 5, 9, 7)
r3d(join(src, "small.R3D"), 1, 2, 30)
names = ["film.R3D", "small.R3D"]
if FFMPEG:
    def clip(name, size, *codec, filters="noise=alls=8:allf=t", seconds=1):
        subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", f"mandelbrot=s={size}:r=25:start_scale=2.5:end_scale=0.05:end_pts=60", "-t", str(seconds / 2), "-vf", filters, "-c:v", "prores_ks", *codec, join(src, name)], check=True)
        names.append(name)
    clip("hq.mov", "1280x720", "-profile:v", "3", seconds=3)
    clip("light.mov", "1000x562", "-profile:v", "1")
    clip("4444 alpha.mov", "962x540", "-profile:v", "4", "-pix_fmt", "yuva444p10le", "-alpha_bits", "16", filters="noise=alls=8:allf=t,format=yuva444p10le,colorchannelmixer=aa=0.5")
    clip("xq.mov", "640x360", "-profile:v", "5", "-pix_fmt", "yuv444p10le")
    clip("wide.mov", "1920x208", "-profile:v", "2")
    clip("tiny.mov", "64x48", "-profile:v", "3")
    clip("interlaced.mov", "720x576", "-profile:v", "3", "-flags", "+ildct", "-top", "1")
    names.remove("interlaced.mov")  # not understood
    os.rename(join(src, "interlaced.mov"), join(WORK, "interlaced.mov"))
    # A title that stands still.
    subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=12:d=0.1,loop=20:1:0,noise=alls=9", "-frames:v", "20", "-c:v", "prores_ks", "-profile:v", "3", join(src, "still.mov")], check=True)
    names.append("still.mov")

before = {n: sha(join(src, n)) for n in names}
place = lambda n, folder: join(WORK, folder, "in", n + ".fka")


def groups(path):
    """The kinds of the groups in a packed video."""
    with open(path, "rb") as f:
        d = f.read()
    at, kinds = 120, []
    while at + 9 <= len(d):
        kind, _, n = struct.unpack_from("<BII", d, at)
        kinds.append(kind)
        at += 9 + n
    return kinds if at == len(d) else None


def pack(folder, *flags, expect=0):
    code, lines = fka("pack", "--no-repair", *flags, "-o", join(WORK, folder), src)
    check(f"{folder}: all are packed", code == expect and sum(l[0] == "ok" for l in lines) == len(names), [l for l in lines if l[0] not in ("part", "begin", "ok")])
    return lines


def restored(folder, name, *flags):
    b = join(WORK, "back " + name)
    code, _ = fka("unpack", *flags, "-o", b, join(WORK, folder, "in"))
    return code == 0 and {n: sha(join(b, "in", n)) for n in os.listdir(join(b, "in"))} == before


lines = pack("plain")
kinds = {n: groups(place(n, "plain")) for n in names}
check("without the option, no group is of the new kinds", all(k and not {RED, PRORES} & set(k) for k in kinds.values()), kinds)
check("R3D is understood", set(kinds["film.R3D"]) <= {1, 4} and 4 in kinds["film.R3D"], kinds["film.R3D"])
check("nothing is said about the card", not any(len(l) > 6 for l in lines), lines)
if OLDER:
    subprocess.run([OLDER, "pack", "--no-repair", "-o", join(WORK, "older"), src], stdin=subprocess.DEVNULL, capture_output=True)
    check("without the option, the files are the same as those of the older version", all(sha(place(n, "older")) == sha(place(n, "plain")) for n in names))
os.environ["FOTARKA_GPU"] = "there is no such card"
pack("none", "--gpu")
check("without a card, --gpu packs them as always, byte for byte", all(sha(place(n, "none")) == sha(place(n, "plain")) for n in names))
del os.environ["FOTARKA_GPU"]

# -- the fast method without a card
os.environ["FOTARKA_GPU"] = "there is no such card"
lines = pack("fast", "--fast-video")
kinds = {n: groups(place(n, "fast")) for n in names}
new = {n for n in names if RED in kinds[n] or PRORES in kinds[n]}
check("they are of the new kinds, only the very small ones are not", new == set(names) - {"small.R3D", "tiny.mov"}, kinds)
check("nothing is said about a card", not any(len(l) > 6 for l in lines), lines)
check("they come back exactly", restored("fast", "fast"))
check("compare finds the originals", fka("compare", "-o", join(WORK, "fast"), src)[0] == 0)
os.environ["FOTARKA_NO_AVX2"] = "1"
pack("fast, older processor", "--fast-video")
check("an older processor restores what a newer one packed", restored("fast", "fast by older"))
del os.environ["FOTARKA_NO_AVX2"]
check("a newer processor restores what an older one packed", restored("fast, older processor", "older by newer"))
ratio = {n: os.path.getsize(place(n, "fast, older processor")) / os.path.getsize(place(n, "fast")) for n in names}
check("both make files of the same size, nearly", all(abs(r - 1) < .015 for r in ratio.values()), ratio)  # They choose slightly other weights: the quick way to learn them leaves out what is less than 16 blocks at the end of a row, a fifth of the narrow R3D here.
os.environ["FOTARKA_FREE"] = str(1 << 28)
pack("fast, little memory", "--fast-video", "--threads", "1")
del os.environ["FOTARKA_FREE"]
pack("fast, no card", "--fast-video", "--gpu")
for n in ("fast, little memory", "fast, no card"):
    check(f"{n}: the same files", all(sha(place(f, n)) == sha(place(f, "fast")) for f in names))
a = join(WORK, "fast archive")
code, lines = fka("archive", "--fast-video", "-o", a, src)
check("an archive takes the option too, and restores exactly", code == 0 and os.path.getsize(join(a, "in.fka")) != 0 and fka("unpack", "-o", a, join(a, "in.fka"))[0] == 0 and {n: sha(join(a, "in", n)) for n in names} == before, lines)
del os.environ["FOTARKA_GPU"]
if OLDER:
    check("an older version opens it, or says that it needs a newer one", *older((1, 15), place("film.R3D", "fast")))

code, card = fka("card")
if code:
    print("There is no graphics card that can do this here: the rest is left out.")
    done()
print("Graphics card:", card[0][0])

lines = pack("card", "--gpu")
check("the card is used too if both are chosen", any(l[6:] == ["card"] for l in pack("both", "--gpu", "--fast-video")) and all(sha(place(n, "both")) == sha(place(n, "card")) for n in names))
kinds = {n: groups(place(n, "card")) for n in names}
new = {n for n in names if RED in kinds[n] or PRORES in kinds[n]}
print("      new kinds:", {n: sorted(set(k)) for n, k in kinds.items()})
check("they are of the new kinds, only the very small ones are not", new == set(names) - {"small.R3D", "tiny.mov"}, kinds)
check("the very small ones are as always", all(sha(place(n, "card")) == sha(place(n, "plain")) for n in set(names) - new))
if FFMPEG:
    other = fka("pack", "--gpu", "-o", join(WORK, "other"), join(WORK, "interlaced.mov"))[1]
    check("interlaced ones are left as they are, as always", any(l[0] == "keep" for l in other), other)
check("the result says which ones the card packed", {os.path.basename(l[1]) for l in lines if l[0] == "ok" and l[6:] == ["card"]} == new, lines)
ratio = {n: os.path.getsize(place(n, "card")) / os.path.getsize(place(n, "plain")) for n in new}
print("      size compared with the other method:", {n: f"{r:.1%}" for n, r in ratio.items()})
check("they are about as small", all(r < 1.05 for n, r in ratio.items() if os.path.getsize(join(src, n)) > 3 << 20), ratio)
check("the originals are unchanged", before == {n: sha(join(src, n)) for n in names})
check("they come back exactly", restored("card", "usual"))
check("and with one thread", restored("card", "one", "--threads", "1"))
os.environ["FOTARKA_NO_AVX2"] = "1"
check("an older processor restores them exactly", restored("card", "older processor"))
pack("card, older processor", "--gpu")
check("and packs the same with the card", all(sha(place(n, "card, older processor")) == sha(place(n, "card")) for n in names))
del os.environ["FOTARKA_NO_AVX2"]
os.environ["FOTARKA_GPU"] = "e"  # any card: the first one that works
pack("again", "--gpu", "--threads", "2")
check("the number of threads makes no difference", all(sha(place(n, "again")) == sha(place(n, "card")) for n in names))
del os.environ["FOTARKA_GPU"]
check("check says that they are good", fka("check", join(WORK, "card"))[0] == 0)
check("compare finds the originals", fka("compare", "-o", join(WORK, "card"), src)[0] == 0)

# -- a card that stops in the middle, and one with little memory: the processor does the same work
for name, key, value in (("broken card", "FOTARKA_GPU_BREAK", card[0][0][:6]), ("little memory of the card", "FOTARKA_GPU_MEMORY", "12"), ("little memory", "FOTARKA_FREE", str(1 << 28))):
    os.environ[key] = value
    lines = pack(name, "--gpu")
    del os.environ[key]
    check(f"{name}: the result doesn't name the card", name != "broken card" or not any(l[6:] for l in lines if l[0] == "ok"), lines)
    check(f"{name}: they come back exactly", restored(name, name))
    if name == "little memory":
        check(f"{name}: it makes no difference", all(sha(place(n, name)) == sha(place(n, "card")) for n in names))

if OLDER:
    check("an older version opens it, or says that it needs a newer one", *older((1, 15), place("film.R3D", "card")))

# -- damage
for n in ("film.R3D", "light.mov")[:2 if FFMPEG else 1]:
    with open(place(n, "card"), "rb") as f:
        good = f.read()
    bad = join(WORK, "damaged " + n + ".fka")
    wrong = []
    for k in range(25):
        d = bytearray(good)
        if k % 5 == 4:
            d = d[:rnd.randrange(60, len(d))]
        else:
            d[rnd.randrange(16, len(d))] ^= 1 << rnd.randrange(8)
        with open(bad, "wb") as f:
            f.write(d)
        code, lines = fka("check", bad)
        if code != 1 or not any(l[0] == "fail" for l in lines):
            wrong.append((k, code, lines))
    check(f"damage in {n} is always noticed", not wrong, wrong)
code, _ = fka("pack", "--gpu", "-o", join(WORK, "repair"), join(src, "film.R3D"))
p = join(WORK, "repair", "film.R3D.fka")
with open(p, "r+b") as f:
    f.seek(os.path.getsize(p) // 3)
    f.write(bytes(900))
check("small damage is put right", code == 0 and fka("repair", p)[0] == 0 and fka("check", p)[0] == 0)

# -- what the window asks for
t = join(WORK, "trace")
fka("watch", place("film.R3D", "card"), t)
check("the prediction view has something to show", os.path.isfile(t) and os.path.getsize(t) > 1000)
os.environ["FOTARKA_USE_GPU"] = "1"
r = subprocess.Popen([EXE, "pack", "--no-repair", "--lines", "-o", join(WORK, "seen"), join(src, "film.R3D")], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")
live = join(WORK, "live")
r.stdin.write(f"watch {live}\n"), r.stdin.flush()
out = r.stdout.read()
r.stdin.close(), r.wait()
del os.environ["FOTARKA_USE_GPU"]
check("also while it is packed", os.path.isfile(live) and os.path.getsize(live) > 1000 and "\tcard" in out and sha(join(WORK, "seen", "film.R3D.fka")) == sha(place("film.R3D", "card")), out)
a = join(WORK, "archives")
code, lines = fka("archive", "--gpu", "-o", a, src)
b = join(WORK, "archive back")
check("an archive with such videos restores exactly", code == 0 and fka("check", join(a, "in.fka"))[0] == 0 and fka("unpack", "-o", b, join(a, "in.fka"))[0] == 0 and {n: sha(join(b, "in", n)) for n in names} == before, lines)
done()
