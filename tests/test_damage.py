"""The engine says when an original looks damaged. It never says so about a good file, and packs both exactly."""
from common import *

src = os.path.join(WORK, "in")
os.makedirs(src)
p = lambda name: os.path.join(src, name)


def cut(good, bad, part=.5):
    with open(good, "rb") as f:
        d = f.read()
    with open(bad, "wb") as f:
        f.write(d[:int(len(d) * part)])


pictures(p("good")), small(p("good/small"))
big = noisy(900, 700)
big.save(p("good/restart.jpg"), quality=90, restart_marker_blocks=8)
big.convert("CMYK").save(p("good/cmyk.jpg")), big.convert("L").save(p("good/grey.jpg"))
with open(p("good/big.jpg"), "rb") as f, open(p("good/more behind.jpg"), "wb") as g:
    g.write(f.read() + bytes(5000) + b"something after the end")
camera(p("good/photo.arw"), 600, 400)
bad = {"half.jpg": "good/big.jpg", "half progressive.jpg": "good/progressive.jpg", "half.png": "good/big.png", "half.tif": "good/big.tif", "half.arw": "good/photo.arw"}
if FFMPEG:
    video(p("good/a.mp4"), "-c:v", "libx264", "-crf", "24", size="640x360", noise=4)
    video(p("good/front.mp4"), "-c:v", "libx264", "-crf", "24", "-movflags", "+faststart", size="640x360", noise=4)
    video(p("good/fragments.mp4"), "-c:v", "libx264", "-movflags", "frag_keyframe+empty_moov", size="640x360", noise=4)
    video(p("good/b.mov"), *PRORES, size="640x360", noise=4), video(p("good/c.avi"), "-c:v", "mjpeg", size="640x360"), video(p("good/d.mkv"), "-c:v", "libx264", size="640x360")
    bad.update({"half.mp4": "good/a.mp4", "half front.mp4": "good/front.mp4", "half.mov": "good/b.mov"})
for b, g in bad.items():
    cut(p(g), p(b))
cut(p("good/big.jpg"), p("start only.jpg"), .001)
with open(p("zeros.jpg"), "wb") as f:
    f.write(bytes(300000))
open(p("empty.jpg"), "wb").close(), open(p("empty.mp4"), "wb").close()

out, back = os.path.join(WORK, "out"), os.path.join(WORK, "back")
code, lines = fka("pack", "-o", out, src)
said = {os.path.relpath(l[1], src): l[2] for l in lines if l[0] == "look"}
names = set(os.listdir(src)) - {"good"}
check("every damaged or empty original is named", names <= set(said), names - set(said))
words = os.path.join("good", "small", "text.jpg")  # a text with the name of a photo
check("that is no JPEG", said.pop(words, "") == "it is not a JPEG", said)
check("nothing is said about good files", set(said) <= names, {k: v for k, v in said.items() if k not in names})
check("empty files are called empty, and get no .fka", all("empty" in said[n] and not os.path.exists(os.path.join(out, "in", n + ".fka")) for n in ("empty.jpg", "empty.mp4")), said)
check("that is no failure", code == 0 and not any(l[0] == "fail" for l in lines), [l for l in lines if l[0] == "fail"])
fka("unpack", "-o", back, out)
packed = [os.path.join(a, f) for a, _, b in os.walk(out) for f in b]
same = [sha(os.path.join(back, os.path.relpath(z, WORK))[:-4]) == sha(os.path.join(src, os.path.relpath(z, os.path.join(out, "in")))[:-4]) for z in packed] if packed else []
check("damaged files are restored exactly too", len(same) > 15 and all(same) and any("half" in z for z in packed), (len(same), sum(same)))
one = p("good/big.jpg")
r = {m: [l for l in fka("compare", *m, one)[1] if l[0] in ("keep", "fail")] for m in ((), ("--bin",))}
check("free up space: a photo that is not packed is no failure", r[("--bin",)][0][0] == "keep" and "not packed yet" in r[("--bin",)][0][2], r)
check("a plain compare still calls it one", r[()][0][0] == "fail", r)
done()
