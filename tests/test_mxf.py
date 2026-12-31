"""H.264 and ProRes in MXF, as professional cameras and editing programs make it. The clips are generated."""
import random
from common import *

if not FFMPEG:
    print("without ffmpeg there is nothing to test here")
    done()

src = os.path.join(WORK, "in")
os.makedirs(src)


def clip(name, *codec, seconds=1.2, size="640x360", pix="yuv422p10le"):
    subprocess.run([FFMPEG, "-v", "error", "-y", "-f", "lavfi", "-i", f"mandelbrot=s={size}:r=25:maxiter=200:start_scale=2.5:end_scale=0.05:end_pts=60", "-f", "lavfi", "-i", "anoisesrc=r=48000:a=0.1", "-t", str(seconds),
                    "-vf", f"noise=alls=6:allf=t,gblur=0.8,format={pix}", *codec, os.path.join(src, name)], check=True)


H264 = ("-c:v", "libx264", "-b:v", "8M", "-g", "12", "-bf", "2")
clip("long.mxf", *H264, "-c:a", "pcm_s24le")  # as Sony XAVC: pictures that depend on others, 4:2:2 with 10 bits, and sound in between
clip("silent.mxf", *H264, "-an")
clip("simple.mxf", *H264, "-c:a", "pcm_s16le", pix="yuv420p")
clip("intra.mxf", "-c:v", "libx264", "-b:v", "14M", "-g", "1", "-c:a", "pcm_s24le")
clip("other.mxf", "-c:v", "mpeg2video", "-b:v", "20M", "-c:a", "pcm_s24le", pix="yuv420p")  # not understood
GOOD = ["long.mxf", "silent.mxf", "simple.mxf", "intra.mxf"]
with open(os.path.join(src, "long.mxf"), "rb") as f:
    whole = f.read()


def parts(d):
    """(name, start of its content, its length) of everything in an MXF."""
    at = 0
    while at + 17 <= len(d) and d[at:at + 4] == b"\x06\x0e\x2b\x34":
        n, a = d[at + 16], 1
        if n > 127:
            a = 1 + (n & 127)
            n = int.from_bytes(d[at + 17:at + 16 + a], "big")
        yield d[at:at + 16], at + 16 + a, n
        at += 16 + a + n


pictures_ = [(k, a, n) for k, a, n in parts(whole) if k[4:7] == b"\x01\x02\x01" and k[12] == 0x15]
check("the clip has a part for every picture", len(pictures_) == 30, len(pictures_))
# Some programs put the whole video in one part.
one = b"".join(whole[a:a + n] for _, a, n in pictures_)
head = whole[:pictures_[0][1]]
head = head[:head.rindex(pictures_[0][0])]
with open(os.path.join(src, "one part.mxf"), "wb") as f:
    f.write(head + pictures_[0][0] + b"\x88" + len(one).to_bytes(8, "big") + one)
GOOD += ["one part.mxf", "prores.mxf"]
subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "mandelbrot=s=640x360:r=25:maxiter=200:end_pts=60", "-t", "0.6", "-vf", "noise=alls=6:allf=t", "-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", os.path.join(WORK, "p.mov")], check=True)
with open(os.path.join(WORK, "p.mov"), "rb") as f, open(os.path.join(src, "prores.mxf"), "wb") as g:
    movie = f.read()
    g.write(head + pictures_[0][0] + b"\x88" + len(movie).to_bytes(8, "big") + movie)
# H.265, with a part for every picture. This ffmpeg can't write that, so it is put together here.
subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "mandelbrot=s=640x360:r=25:maxiter=200:end_pts=60", "-t", "1.2", "-vf", "noise=alls=6:allf=t,gblur=0.8,format=yuv420p10le", "-c:v", "libx265", "-b:v", "5M",
                "-x265-params", "log-level=error:aud=1:keyint=12:repeat-headers=1", os.path.join(WORK, "v.h265")], check=True)
with open(os.path.join(WORK, "v.h265"), "rb") as f, open(os.path.join(src, "h265.mxf"), "wb") as g:
    g.write(head)
    for one in f.read().split(b"\0\0\0\1\x46\1")[1:]:
        one = b"\0\0\0\1\x46\1" + one
        g.write(pictures_[0][0] + b"\x83" + len(one).to_bytes(3, "big") + one)
GOOD.append("h265.mxf")
# Damaged ones: wrong bits, a missing piece, a length that leads nowhere, and an end that is missing.
r = random.Random(8)
for k in range(8):
    d = bytearray(whole)
    for _ in range(12):
        d[r.randrange(len(d))] ^= 1 << r.randrange(8)
    if k % 4 == 1:
        a = r.randrange(len(d) // 2)
        del d[a:a + r.randrange(1, 5000)]
    if k % 4 == 2:
        a = r.choice(pictures_)[1]
        d[a - 9:a] = r.randbytes(9)
    if k % 4 == 3:
        del d[r.randrange(len(d) // 3, len(d)):]
    with open(os.path.join(src, f"damaged {k}.mxf"), "wb") as f:
        f.write(d)

before = {f: sha(os.path.join(src, f)) for f in os.listdir(src)}
for name, flags in (("normal", []), ("smallest", ["--smallest"]), ("two threads", ["--threads", "2"])):
    out, back = os.path.join(WORK, name), os.path.join(WORK, name + " back")
    code, said = fka("pack", "--no-repair", *flags, "-o", out, src)
    made = {f[:-4]: os.path.join(a, f) for a, _, fs in os.walk(out) for f in fs}
    left = {f: os.path.getsize(made[f]) / os.path.getsize(os.path.join(src, f)) for f in GOOD if f in made}
    check(f"{name}: H.264 and ProRes in MXF get smaller", code == 0 and len(left) == len(GOOD) and max(left.values()) < .97, (code, left))
    code, _ = fka("unpack", "-o", back, out)
    got = {f: sha(os.path.join(a, f)) for a, _, fs in os.walk(back) for f in fs}
    check(f"{name}: all are restored exactly, the damaged ones too", code == 0 and set(got) == set(made) and all(before[f] == h for f, h in got.items()), code)
    print("      left:", {f: f"{100 * v:.1f}%" for f, v in left.items()}, "damaged ones packed:", sum(f.startswith("damaged") for f in made))
if os.environ.get("OLDER"):
    check("version 1.7 and later can open them", older((1, 7, 0), made["long.mxf"])[0], older((1, 7, 0), made["long.mxf"])[1])
check("the originals are as they were", before == {f: sha(os.path.join(src, f)) for f in os.listdir(src)})
done()
