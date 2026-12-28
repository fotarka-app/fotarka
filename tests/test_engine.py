"""The engine: sizes, exact restoring, compare and progress."""
from common import *
from grown import grown


def gains():
    """What is saved must be at least 3% smaller, with its repair data."""
    for flags in ([], ["--no-repair"]):
        name = "without repair data" if flags else "with repair data"
        src, out = os.path.join(WORK, "small"), os.path.join(WORK, "small out" + "".join(flags))
        small(src)
        code, lines = fka("pack", *flags, "-o", out, src)
        ratio = {}
        for folder, _, files in os.walk(out):
            for f in files:
                ratio[f] = os.path.getsize(os.path.join(folder, f)) / os.path.getsize(os.path.join(src, f[:-4]))
        check(f"small files {name}: never above 97%", all(r < .97 for r in ratio.values()), {f: f"{r:.1%}" for f, r in ratio.items() if r >= .97})
        check(f"small files {name}: some do get smaller", len(ratio) >= 3, ratio)
        check(f"small files {name}: every file is reported", code == 0 and {l[0] for l in lines} <= {"start", "part", "begin", "ok", "keep", "end", "look"} and [os.path.basename(l[1]) for l in lines if l[0] == "look"] == ["text.jpg"] and sum(l[0] in ("ok", "keep") for l in lines) == len(os.listdir(src)), lines)
        back = os.path.join(WORK, "small back" + "".join(flags))
        fka("unpack", "-o", back, out)
        same = [sha(os.path.join(folder, f)) == sha(os.path.join(src, f)) for folder, _, files in os.walk(back) for f in files]
        check(f"small files {name}: restored exactly", len(same) == len(ratio) and all(same))


def exact():
    src, out, back = (os.path.join(WORK, n) for n in ("pictures", "pictures out", "pictures back"))
    pictures(src)
    before = {f: sha(f) for f in files_of(src)}
    code, _ = fka("pack", "-o", out, src)
    check("pictures are packed", code == 0 and len(files_of(out)) >= 7, files_of(out))
    check("originals are unchanged", before == {f: sha(f) for f in files_of(src)})
    check("packed files pass the check", fka("check", out)[0] == 0)
    fka("unpack", "-o", back, out)
    check("pictures are restored exactly", {sha(f) for f in files_of(back)} <= set(before.values()) and len(files_of(back)) == len(files_of(out)))
    check("skip leaves finished files", all(l[0] in ("skip", "start", "end", "keep", "begin", "part") for l in fka("pack", "--skip", "-o", out, src)[1]))
    z = next(f for f in files_of(out) if f.endswith("big.bmp.fka"))
    with open(z, "r+b") as f:
        f.seek(os.path.getsize(z) // 2)
        f.write(bytes(900))
    check("damage is found and repaired", any(l[0] == "mend" for l in fka("check", z)[1]) and fka("repair", z)[0] == 0 and fka("check", z)[0] == 0)


def files_of(folder):
    return sorted(os.path.join(a, f) for a, _, b in os.walk(folder) for f in b)


def larger():
    """A packed file that is not smaller than its original, from version 1.0.0: the original must stay."""
    p = os.path.join(WORK, "grown.jpg")
    if not grown(p):
        check("made a packed file that is larger", False)
        return
    check("compare --bin keeps an original that is smaller than its packed file", [l[0] for l in fka("compare", "--bin", p)[1] if l[0] in ("ok", "keep", "fail")] == ["keep"], fka("compare", "--bin", p))
    check("such a packed file still passes the check", fka("check", p + ".fka")[0] == 0)


def videos():
    if not FFMPEG:
        print("LEFT OUT  videos: no ffmpeg")
        return
    src = os.path.join(WORK, "videos")
    os.makedirs(src)
    video(os.path.join(src, "a.mp4"), "-c:v", "libx264", "-crf", "23", noise=4)
    video(os.path.join(src, "b.mov"), *PRORES, noise=10)
    video(os.path.join(src, "large.mov"), *PRORES, size="1920x1080", noise=14, seconds=3)
    paths = [os.path.join(src, f) for f in os.listdir(src)]
    before = {p: sha(p) for p in paths}
    code, lines = fka("pack", *paths)
    size = os.path.getsize(os.path.join(src, "large.mov"))
    parts = [int(l[2]) for l in lines if l[0] == "part" and l[1].endswith("large.mov")]
    check("videos are packed", code == 0 and all(os.path.exists(p + ".fka") for p in paths), lines[-4:])
    check("every file says when it begins", {l[1] for l in lines if l[0] == "begin"} == set(paths))
    steps = [b - a for a, b in zip([0] + parts, parts)]
    check("progress of a large video: small steps, never back, never too far", len(parts) > 10 and min(steps) >= 0 and max(steps) <= size * .15 and parts[-1] <= size, (len(parts), size, parts[:12]))
    for mode, folder in (("check", None), ("unpack", os.path.join(WORK, "videos back"))):
        lines = fka(mode, *(["-o", folder] if folder else []), *(p + ".fka" for p in paths))[1]
        z = os.path.getsize(os.path.join(src, "large.mov.fka"))
        parts = [int(l[2]) for l in lines if l[0] == "part" and l[1].endswith("large.mov.fka")]
        check(f"progress of {mode}", len(parts) > 10 and parts == sorted(parts) and parts[-1] <= z, (len(parts), z, parts[-3:]))
    check("videos are restored exactly", all(sha(os.path.join(WORK, "videos back", os.path.basename(p))) == h for p, h in before.items()))
    lines = fka("compare", "--bin", *paths)[1]
    check("compare speaks of the originals only", sum(l[0] == "ok" for l in lines) == 3 and all(l[1] in paths for l in lines if l[0] in ("part", "ok", "healed", "begin")), [l for l in lines if l[0] == "part"][:3])
    parts = [int(l[2]) for l in lines if l[0] == "part" and l[1].endswith("large.mov")]
    check("compare gives its progress in bytes of the original", parts and parts[-1] > size * .9 and parts[-1] <= size, parts[-3:])


def short_video():
    """A short ProRes video is cut into enough groups for several threads, and is the same with any number of threads."""
    if not FFMPEG:
        return
    folder = os.path.join(WORK, "short")
    os.makedirs(folder)
    p = os.path.join(folder, "short.mov")
    video(p, *PRORES, size="1920x1080", noise=14, seconds=2)
    size, made = os.path.getsize(p), []
    for n in ("1", "3", "0"):
        out = os.path.join(folder, n)
        fka("pack", "--threads", n, "--no-repair", "-o", out, p)
        made.append(sha(os.path.join(out, "short.mov.fka")))
    check("a video becomes the same file with any number of threads", len(set(made)) == 1)
    z = open(os.path.join(folder, "0", "short.mov.fka"), "rb").read()
    groups, total, best = 0, 0, 0
    for start in range(8, 400):  # the pieces: method, size, packed size
        at, k, total = start, 0, 0
        while at + 9 <= len(z) and total < size:
            kind, a, b = struct.unpack_from("<BII", z, at)
            if kind > 8 or not 0 < a <= size or b > a:
                break
            at, total, k = at + 9 + b, total + a, k + (kind == 3)
        if total == size:
            best = max(best, k)
    check("a short video has work for several threads", best >= min(4, size // (12 << 20)) and best > 1, (best, size))
    fka("unpack", "-o", os.path.join(folder, "back"), os.path.join(folder, "0"))
    check("a short video is restored exactly", sha(os.path.join(folder, "back", "0", "short.mov")) == sha(p))


def left_alone():
    """The window was killed: nobody listens any more. The engine stops by itself, and nothing half done stays."""
    if not FFMPEG:
        return
    import time
    src, odd = os.path.join(WORK, "killed"), []
    os.makedirs(src)
    for n in "ab":
        video(os.path.join(src, n + ".mov"), *PRORES, size="1920x1080", noise=14, seconds=1)
    for wait in (.2, .4, .7, 1):
        p = subprocess.Popen([EXE, "pack", "--lines", src], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        time.sleep(wait)
        p.stdout.close(), p.stdin.close()
        begun = time.time()
        code = p.wait(30)
        odd += [f for f in os.listdir(src) if f.endswith(".tmp")] + ([f"exit {code}"] if code not in (0, 1) else []) + (["slow"] if time.time() - begun > 5 else [])
        for f in files_of(src):
            if f.endswith(".fka"):
                os.unlink(f)
    check("without a window the engine ends properly, and leaves nothing half done", not odd, odd)


def hasselblad():
    """An uncompressed photo whose preview is behind the pixels, as in 3FR files."""
    import io
    folder, w, h = os.path.join(WORK, "medium"), 1200, 800
    os.makedirs(folder)
    camera(os.path.join(folder, "plain.arw"), w, h)
    px = open(os.path.join(folder, "plain.arw"), "rb").read()[200:]
    os.unlink(os.path.join(folder, "plain.arw"))
    j = io.BytesIO()
    noisy(900, 600).save(j, "JPEG", quality=90)
    jpeg, at = j.getvalue(), 4096
    entry = lambda t, k, v: struct.pack("<HHII", t, k, 1, v)
    first = [entry(259, 3, 7), entry(262, 3, 6), entry(273, 4, at + len(px)), entry(274, 3, 8), entry(279, 4, len(jpeg) + 99), entry(330, 4, 200)]
    raw = [entry(t, 4, v) for t, v in ((256, w), (257, h), (258, 16), (259, 1), (262, 32803), (273, at), (279, len(px)))]
    d = (b"II*\0" + struct.pack("<IH", 8, len(first)) + b"".join(first)).ljust(200, b"\0") + struct.pack("<H", len(raw)) + b"".join(raw)
    photo, shown = os.path.join(folder, "photo.3FR"), os.path.join(WORK, "shown.jpg")
    with open(photo, "wb") as f:
        f.write(d.ljust(at, b"\0") + px + jpeg + b"\0" * 99)
    good = lambda: os.path.exists(shown) and Image.open(shown).size == (900, 600) and Image.open(shown).getexif().get(274) == 8
    fka("preview", photo, shown)
    check("a 3FR photo has a preview", good())
    fka("pack", photo)
    os.path.exists(shown) and os.unlink(shown)
    fka("preview", photo + ".fka", shown)
    check("and has it when it is packed", good())
    before, size = sha(photo), os.path.getsize(photo + ".fka")
    fka("unpack", "-o", os.path.join(folder, "back"), photo + ".fka")
    check("and comes back exactly, much smaller", sha(os.path.join(folder, "back", "photo.3FR")) == before and size < .7 * os.path.getsize(photo), size)


gains(), exact(), larger(), videos(), short_video(), hasselblad(), left_alone()
done()
