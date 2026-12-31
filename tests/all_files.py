"""Files of every kind, made here, and what the prediction view shows of them."""
import os
from common import *
from red_film import r3d
from raw_film import frame, movie

join = os.path.join
src = join(WORK, "in")
os.makedirs(src)
at = lambda n: join(src, n)
CARDS = [l[0] for l in fka("cards")[1] if l[0]] if "--no-card" not in sys.argv else []


# -- files of every kind
def tiff(path, i, more=()):
    px = i.tobytes()
    tags = sorted([(256, i.width), (257, i.height), (258, 8), (259, 1), (262, 1), (273, 200), (277, 1), (278, i.height), (279, len(px)), *more])
    d = b"II*\0" + struct.pack("<IH", 8, len(tags)) + b"".join(struct.pack("<HHII", a, 4, 1, v) for a, v in tags) + bytes(4)
    with open(path, "wb") as f:
        f.write(d.ljust(200, b"\0") + px)


picture = noisy(900, 600, 8)
camera(at("photo.arw"), 1200, 800)
camera(at("large.arw"), 2600, 1800)  # large enough for a graphics card
picture.save(at("photo.jpg"), quality=90)
picture.save(at("photo.png"))
picture.save(at("photo.bmp"))
tiff(at("photo.tif"), picture.convert("L"))
turned = Image.Exif()
turned[274] = 6
picture.save(at("upright.jpg"), quality=90, exif=turned)
r3d(at("film.R3D"), 5, 9, 12)  # (with less than 1 MB the fast method isn't used)
movie(at("raw film.mov"), b"aprn", 600, 330, [frame(600, 330, t) for t in range(4)])
with open(at("text.txt"), "w") as f:
    f.write("\n".join(f"{k}: the number {k * k % 997} {('stays', 'goes', 'runs')[k % 3]} at home" for k in range(9000)))
with open(EXE, "rb") as f, open(at("program.exe"), "wb") as g:
    g.write(f.read(2_500_000))
with open(at("noise.dat"), "wb") as f:
    f.write(os.urandom(900_000))
with open(at("tiny.txt"), "w") as f:
    f.write("hello")
with open(at("\u00fc \u65e5\u672c.csv"), "w", encoding="utf-8") as f:
    f.write("\n".join(f"{k};{k * 7 % 100};{k % 9}" for k in range(30000)))
# (kind, size of the picture in points, methods that may be used)
WANT = {"photo.arw": (0, (300, 208), ("",)), "large.arw": (0, (650, 458), ("",)), "photo.jpg": (2, None, ("",)), "photo.png": (1, None, ("",)), "photo.bmp": (1, None, ("",)), "photo.tif": (1, None, ("",)),
        "upright.jpg": (2, None, ("",)), "film.R3D": (5, (40, 9), ("",)), "raw film.mov": (8, (38, 21), ("",)), "text.txt": (9, None, ("any",)), "program.exe": (9, None, ("any", "repeats")),
        "noise.dat": (9, None, ("none",)), "tiny.txt": (9, None, ("any", "repeats", "none")), "\u00fc \u65e5\u672c.csv": (9, None, ("any", "repeats"))}
if FFMPEG:
    for name, kind, *codec in (("prores.mov", 4, *PRORES), ("film.mp4", 6, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p"),
                               ("small film.mp4", 7, "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-x265-params", "log-level=error"), ("frames.avi", 1, "-c:v", "rawvideo", "-pix_fmt", "bgr24"),
                               ("jpegs.mov", 2, "-c:v", "mjpeg", "-pix_fmt", "yuvj422p")):
        video(at(name), *codec, seconds=.3 if name == "frames.avi" else 1, size="320x180" if name == "frames.avi" else "640x360", noise=6)
        WANT[name] = kind, None, ("",)
    subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "sine=440:duration=6", at("sound.wav")], check=True)
    WANT["sound.wav"] = 9, None, ("any", "bits", "repeats")
