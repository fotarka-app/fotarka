"""The same files on several systems: each packs them, and restores what the others packed.

python between.py make FILES              files of many kinds, made here
python between.py pack FILES PACKED       single files, and the folder as one archive
python between.py unpack FILES PACKED...  each must give the same files again; also says whether all PACKED are the same, byte for byte"""
import os, random, sys
from common import *

join = os.path.join


def make(to):
    from raw_film import frame, movie
    from red_film import r3d
    at = lambda n: join(to, n)
    pictures(to), small(at("small"))
    camera(at("photo.arw"), 1200, 800), camera(at("large.arw"), 2600, 1800)
    r3d(at("film.R3D"), 5, 9, 12), movie(at("raw film.mov"), b"aprn", 600, 330, [frame(600, 330, t) for t in range(4)])
    r = random.Random(5)
    with open(at("text.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(f"{k}: the number {k * k % 997} {('stays', 'goes', 'runs')[k % 3]} at home, 日本" for k in range(40000)))
    with open(at("noise.dat"), "wb") as f:
        f.write(r.randbytes(900_000))
    with open(at("numbers.bin"), "wb") as f:
        f.write(b"".join(struct.pack("<If", k * 37, k / 7) for k in range(200_000)))
    open(at("nothing"), "wb").close()
    os.makedirs(at("empty folder"))
    for name, *codec in (("prores.mov", *PRORES), ("film.mp4", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p"),
                         ("small film.mp4", "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-x265-params", "log-level=error"),
                         ("frames.avi", "-c:v", "rawvideo", "-pix_fmt", "yuv420p"), ("jpegs.mov", "-c:v", "mjpeg", "-pix_fmt", "yuvj422p"), ("intra.mxf", "-c:v", "libx264", "-profile:v", "high422", "-pix_fmt", "yuv422p10le", "-g", "1", "-bf", "0", "-r", "25")):
        video(at(name), *codec, seconds=1, size="640x360", noise=6)
    subprocess.run([FFMPEG, "-v", "error", "-f", "lavfi", "-i", "sine=440:duration=6", at("sound.wav")], check=True)


def all(folder):
    return {os.path.relpath(join(a, f), folder).replace(os.sep, "/"): sha(join(a, f)) for a, _, fs in os.walk(folder) for f in fs}


what, files, *packed = sys.argv[1:]
files = os.path.abspath(files)
if what == "make":
    os.makedirs(files)
    make(files)
    print(len(all(files)), "files"), shutil.rmtree(WORK, ignore_errors=True), sys.exit()
before, name = all(files), os.path.basename(files)
if what == "pack":
    to = os.path.abspath(packed[0])
    code, said = fka("pack", "-o", join(to, "single"), files)
    check("single files are packed", code == 0, said)
    code, said = fka("archive", "-o", join(to, "folder"), files)
    check("the folder becomes an archive", code == 0, said)
    check("the originals are as they were", all(files) == before)
else:
    made = {os.path.basename(os.path.abspath(p)): all(p) for p in packed}
    for p in packed:
        system = os.path.basename(os.path.abspath(p))
        out = join(WORK, system)
        code, said = fka("unpack", "-o", join(out, "1"), join(p, "single"))
        back = {"/".join(k.split("/")[2:]): v for k, v in all(join(out, "1")).items()}
        kept = [l for l in said if l[0] not in ("ok", "total")]
        check(f"{system}: single files come back exactly", code == 0 and len(back) > 15 and back.items() <= before.items(), (code, kept[:5], [k for k in back if back[k] != before.get(k)]))
        code, said = fka("unpack", "-o", join(out, "2"), join(p, "folder", name + ".fka"))
        back = all(join(out, "2", name))
        check(f"{system}: the archive comes back exactly", code == 0 and back == before and os.path.isdir(join(out, "2", name, "empty folder")), (code, said[:5]))
    first, *others = made
    for o in others:
        different = [k for k in {*made[first], *made[o]} if made[first].get(k) != made[o].get(k)]
        print(f"INFO   {first} and {o}: {len(made[first])} packed files,", f"different: {sorted(different)}" if different else "all the same bytes", flush=True)
done()
