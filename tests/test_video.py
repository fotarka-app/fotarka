"""H.264 and H.265: the faster method, "smallest", damaged videos, and videos that can't get smaller."""
import random
from common import *

if not FFMPEG:
    print("without ffmpeg there is nothing to test here")
    done()

SOFT = "noise=alls=6:allf=t,gblur=0.8,format=yuv420p"


def clip(path, *codec, seconds=2, filters=SOFT, size="960x540"):
    subprocess.run([FFMPEG, "-v", "error", "-y", "-f", "lavfi", "-i", f"mandelbrot=s={size}:r=30:maxiter=200:start_scale=2.5:end_scale=0.005:end_pts=400",
                    "-t", str(seconds), "-vf", filters, *codec, path], check=True)


src = os.path.join(WORK, "in")
os.makedirs(src)
H265 = ("-c:v", "libx265", "-b:v", "9M", "-x265-params")
clip(os.path.join(src, "simple.mp4"), "-c:v", "libx264", "-coder", "0", "-bf", "0", "-b:v", "12M")
clip(os.path.join(src, "parts.ts"), "-c:v", "libx264", "-slices", "4", "-b:v", "12M")
clip(os.path.join(src, "rows.mkv"), *H265, "log-level=error")
clip(os.path.join(src, "deep.mp4"), *H265, "log-level=error:wpp=0", filters=SOFT + "10le")
rnd = random.Random(5)
for f in os.listdir(src):  # some bits are wrong, and a piece is missing: such videos exist
    with open(os.path.join(src, f), "rb") as h:
        d = bytearray(h.read())
    a = len(d) // 12
    for _ in range(9):
        d[rnd.randrange(a, len(d) * 9 // 10)] ^= 1 << rnd.randrange(8)
    at = rnd.randrange(a, len(d) // 2)
    d[at:at + 300] = bytes(300)
    with open(os.path.join(src, "damaged " + f), "wb") as h:
        h.write(d)



def full_packets(film, path, pid=256):
    """A transport stream in which the last packet of every frame is full, so that its header has only 4 bytes. That happens by chance in others."""
    with open(film, "rb") as h:
        d = h.read()
    starts = [i for i in range(len(d) - 5) if d[i] == 0 and d[i:i + 5] == b"\0\0\0\1\x09"] + [len(d)]
    count = {}

    def packet(who, first, more, content):
        count[who] = count.get(who, -1) + 1
        return bytes([0x47, first << 6 | who >> 8, who & 255, (0x30 if more else 0x10) | count[who] & 15]) + more + content
    table = lambda t: (b"\0" + t + bytes(4)).ljust(184, b"\xff")
    out = packet(0, 1, b"", table(bytes.fromhex("00b00d0001c100000001f000"))) + packet(4096, 1, b"", table(bytes.fromhex("02b0120001c10000e100f000") + bytes.fromhex("1be100f000")))
    for a, b in zip(starts, starts[1:]):
        v = bytes.fromhex("000001e000008080052100010001") + d[a:b]
        n = len(v) % 184
        if n:  # what is missing is filled up in the first packet
            gap = 184 - n
            out += packet(pid, 1, bytes([gap - 1]) + (b"\0" + b"\xff" * (gap - 2) if gap > 1 else b""), v[:n])
        for k in range(n, len(v), 184):
            out += packet(pid, k == 0, b"", v[k:k + 184])
    with open(path, "wb") as h:
        h.write(out)


film = os.path.join(WORK, "film.h264")
clip(film, "-c:v", "libx264", "-x264-params", "aud=1", "-b:v", "12M")
full_packets(film, os.path.join(src, "full packets.ts"))
NAMES = sorted(os.listdir(src))
sizes = {}
for name, flags in (("fast", []), ("smallest", ["--smallest"]), ("fast, without AVX2", [])):
    out, back = os.path.join(WORK, name), os.path.join(WORK, name + " back")
    if "AVX2" in name:
        os.environ["FOTARKA_NO_AVX2"] = "1"
    code, _ = fka("pack", "--no-repair", *flags, "-o", out, src)
    os.environ.pop("FOTARKA_NO_AVX2", None)
    made = {f[:-4]: os.path.join(a, f) for a, _, fs in os.walk(out) for f in fs}
    fka("unpack", "-o", back, out)
    here = {f: os.path.join(a, f) for a, _, fs in os.walk(back) for f in fs}
    check(f"{name}: all good videos are packed", code == 0 and all(n in made for n in NAMES if not n.startswith("damaged")), sorted(made))
    check(f"{name}: all come back exactly", set(here) == set(made) and all(sha(here[n]) == sha(os.path.join(src, n)) for n in made))
    sizes[name] = {n: (os.path.getsize(p), sha(p)) for n, p in made.items()}
fast, least = sizes["fast"], sizes["smallest"]
check("smallest is smaller, but not by much", all(1 < fast[n][0] / least[n][0] < 1.005 for n in fast if n in least), {n: fast[n][0] / least[n][0] for n in fast if n in least})
check("the same file with and without AVX2", fast == sizes["fast, without AVX2"])

# -- a long video that is packed too tightly already
tight = os.path.join(WORK, "tight.mp4")
clip(tight, "-c:v", "libx264", "-preset", "medium", "-b:v", "70M", seconds=5, filters="noise=alls=30:allf=t,format=yuv420p", size="1280x720")
r = subprocess.run([EXE, "pack", tight], capture_output=True, encoding="utf-8", env=dict(os.environ, FOTARKA_TRIAL="1"))
share = next((float(l.split()[1]) for l in r.stderr.splitlines() if l.startswith("trial ")), 0)
seen = max((int(l.split("\t")[2]) for l in r.stdout.splitlines() if l.startswith("part\t")), default=0)
check("a video that can't get smaller is left early", os.path.getsize(tight) > 24 << 20 and share > .962 and "\nkeep\t" in r.stdout and not os.path.exists(tight + ".fka") and seen < os.path.getsize(tight) * .9, (os.path.getsize(tight), share, seen))
done()
