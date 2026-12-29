"""What version 1.6 learned: PNG files of other programs, and JPEG photos with the strongest method."""
import random, struct, zlib
from PIL import ImageDraw, ImageFilter
from common import *


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(path, w, h, packed):
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", packed) + chunk(b"IEND", b""))


def trip(name, folder, *flags):
    """Packs a folder and restores it: the size of every packed file. Every file must come back exactly."""
    out, back = os.path.join(WORK, name), os.path.join(WORK, name + " back")
    code, _ = fka("pack", "--no-repair", *flags, "-o", out, folder)
    fka("unpack", "-o", back, out)
    made = {f[:-4]: os.path.join(a, f) for a, _, fs in os.walk(out) for f in fs}
    here = {f: os.path.join(a, f) for a, _, fs in os.walk(back) for f in fs}
    check(f"{name}: all come back exactly", len(made) > 0 and set(here) == set(made) and all(sha(here[n]) == sha(os.path.join(folder, n)) for n in made), (sorted(made), sorted(here)))
    return made


def kind(path):
    with open(path, "rb") as f:
        return f.read(17)[16]


# -- PNG: the pixels are always the same, so all packed files should have nearly the same size
W, H = 900, 600
soft = noisy(W, H, 14).filter(ImageFilter.GaussianBlur(.7))
pen = ImageDraw.Draw(soft)
for k in range(40):
    pen.rectangle((k * 20, 200 + k * 3, k * 20 + 12, 330), fill=(k * 6, 90, 200))
pixels = soft.tobytes()
raw = b"".join(b"\0" + pixels[y * W * 3:(y + 1) * W * 3] for y in range(H))
src = os.path.join(WORK, "png files")
os.makedirs(src)
for level in range(1, 10):
    for name, feed in (("whole", len(raw)), ("rows", 3 * W + 1), ("odd", 7777)):
        if name == "whole" or level in (1, 2, 4, 6):
            o = zlib.compressobj(level)
            png(os.path.join(src, f"{name} {level}.png"), W, H, b"".join(o.compress(raw[k:k + feed]) for k in range(0, len(raw), feed)) + o.flush())
for name, how in (("runs", zlib.Z_RLE), ("codes", zlib.Z_HUFFMAN_ONLY), ("filtered", zlib.Z_FILTERED)):
    o = zlib.compressobj(6, zlib.DEFLATED, 15, 8, how)
    png(os.path.join(src, name + ".png"), W, H, o.compress(raw) + o.flush())
png(os.path.join(src, "small window.png"), W, H, (lambda o: o.compress(raw) + o.flush())(zlib.compressobj(6, zlib.DEFLATED, 12)))
soft.save(os.path.join(src, "deflate.tif"), compression="tiff_adobe_deflate")
made = trip("PNG", src)
check("PNG: all are packed", set(made) == set(os.listdir(src)), sorted(set(os.listdir(src)) - set(made)))
sizes = {n: os.path.getsize(p) for n, p in made.items()}
least = min(sizes.values())
NG = getattr(zlib, "ZLIBNG_VERSION", "")
usual = {n: round(s / least, 3) for n, s in sizes.items() if s > least * (1.03 if n in ("small window.png", "whole 9.png") else 1.01) and not (NG and n[:-4].endswith((" 7", " 8")))}
check("PNG: how it was compressed costs nearly nothing", not usual, usual)
print("      zlib-ng", NG or "is not here: only the other zlib was tested")

# -- damaged PNG files are packed in another way, or exactly
bad, rnd = os.path.join(WORK, "bad"), random.Random(4)
os.makedirs(bad)
for name in ("whole 6", "rows 4", "whole 1", "runs"):
    with open(os.path.join(src, name + ".png"), "rb") as f:
        d = bytearray(f.read())
    for k in range(3):
        d[rnd.randrange(60, len(d) - 20)] ^= 1 << rnd.randrange(8)
    with open(os.path.join(bad, name + ".png"), "wb") as f:
        f.write(d)
    with open(os.path.join(bad, name + " cut.png"), "wb") as f:
        f.write(d[:len(d) * 2 // 3])
trip("damaged PNG", bad)

# -- JPEG with --smallest
jpg = os.path.join(WORK, "jpg files")
os.makedirs(jpg)
p = lambda n: os.path.join(jpg, n)
big = noisy(1100, 740, 24).filter(ImageFilter.GaussianBlur(.8))
big.save(p("usual.jpg"), quality=92)
big.save(p("progressive.jpg"), quality=90, progressive=True)
big.save(p("optimized.jpg"), quality=75, optimize=True)
big.save(p("large 444.jpg"), quality=97, subsampling=0)
big.save(p("422.jpg"), quality=88, subsampling=1)
big.convert("L").save(p("grey.jpg"), quality=85)
big.convert("CMYK").save(p("cmyk.jpg"), quality=85)
big.save(p("restarts.jpg"), quality=88, restart_marker_blocks=16)
for w, h in ((1, 1), (7, 9), (16, 17), (640, 8), (9, 700)):
    big.crop((0, 0, w, h)).save(p(f"{w}x{h}.jpg"), quality=90)
Image.new("RGB", (800, 500), (90, 120, 200)).save(p("one colour.jpg"), quality=90)
with open(p("usual.jpg"), "rb") as f:
    d = bytearray(f.read())
with open(p("cut.jpg"), "wb") as f:
    f.write(d[:len(d) // 2])
for k in range(5):
    d[rnd.randrange(700, len(d))] ^= 1 << rnd.randrange(8)
with open(p("wrong bits.jpg"), "wb") as f:
    f.write(d)
fast, least = trip("JPEG", jpg), trip("JPEG, smallest", jpg, "--smallest-jpeg")
os.environ["FOTARKA_NO_AVX2"] = "1"
plain = trip("JPEG, smallest, without AVX2", jpg, "--smallest-jpeg")
os.environ.pop("FOTARKA_NO_AVX2")
size = lambda m, n: os.path.getsize(m[n])
check("smallest is smaller", all(size(least, n) < size(fast, n) * .985 for n in ("usual.jpg", "progressive.jpg", "optimized.jpg", "large 444.jpg", "422.jpg")), {n: round(size(least, n) / size(fast, n), 3) for n in least if n in fast})
check("the same file with and without AVX2", {n: sha(q) for n, q in plain.items()} == {n: sha(q) for n, q in least.items()})
check("the kinds are right", kind(fast["usual.jpg"]) == 1 and kind(least["usual.jpg"]) == 7, (kind(fast["usual.jpg"]), kind(least["usual.jpg"])))
check("the new kind can be checked", fka("check", least["usual.jpg"])[0] == 0)

# -- damage in the new kinds is always found
for name, path in (("JPEG", least["usual.jpg"]), ("PNG", made["whole 4.png"]), ("PNG, fast", made["whole 1.png"])):
    with open(path, "rb") as f:
        z = f.read()
    wrong = 0
    for k in range(12):
        b = bytearray(z)
        b[rnd.randrange(8, len(z))] ^= 1 << rnd.randrange(8)
        q = os.path.join(WORK, "hurt.fka")
        with open(q, "wb") as f:
            f.write(b if k % 4 else b[:rnd.randrange(20, len(z))])
        wrong += fka("check", q)[0] == 0
    check(f"{name}: damage is always found", wrong == 0, wrong)
done()
