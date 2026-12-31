"""RAW photos packed by the graphics card (--gpu). Without a card, only what doesn't need one is tested."""
from common import *
import random, time

OLDER = os.environ.get("OLDER")
KIND = 12
rnd = random.Random(5)
join = os.path.join
src, out, back = (join(WORK, n) for n in ("in", "out", "back"))
os.makedirs(src)


def raw(path, w, h, bits=14, dng=False, big=False, comb=1, dark=False, says=16):
    """An uncompressed RAW photo with made-up pixels: a soft picture with noise, edges and a preview.
    `says`: the bits that the file claims, always in two bytes. Real cameras write 14 or 12 there (Sony A7 III)."""
    top, bank, rows = (1 << bits) - 1, {}, []
    for y in range(h):  # (rows of the same kind are used again, far enough from each other)
        key = (y & 1, y // 70 % 2, y // 300, rnd.randrange(8))
        if key not in bank:
            row = []
            for x in range(w):
                light = (40 + (x // 90 % 2) * 2700 * key[1] + x + key[2] * 600 + (x & 1 ^ y & 1) * 160) * (.02 if dark else 1)
                row.append(min(top, max(0, int((512 + light + rnd.gauss(0, 1) * (light + 60) ** .5) * top / 16383) // comb * comb)))
            bank[key] = struct.pack(f"{'>' if big else '<'}{w}H", *row)
        rows.append(bank[key])
    data = b"".join(rows)
    e = ">" if big else "<"
    small = join(WORK, "small.jpg")
    noisy(320, 240).save(small, quality=88)
    jpg = open(small, "rb").read()
    entry = lambda t, kind, n, v: struct.pack(e + "HHI", t, kind, n) + (v if isinstance(v, bytes) else struct.pack(e + "HH", v, 0) if kind == 3 else struct.pack(e + "I", v))
    first = 512 + len(jpg)
    if dng:
        tags = [entry(254, 4, 1, 0), entry(256, 4, 1, w), entry(257, 4, 1, h), entry(258, 3, 1, says), entry(259, 3, 1, 1), entry(262, 3, 1, 32803), entry(273, 4, 1, first), entry(277, 3, 1, 1), entry(278, 4, 1, h), entry(279, 4, 1, len(data)),
                entry(33421, 3, 2, struct.pack(e + "HH", 2, 2)), entry(33422, 1, 4, bytes([0, 1, 1, 2])), entry(50706, 1, 4, bytes([1, 4, 0, 0]))]
        d = (b"MM\0*" if big else b"II*\0") + struct.pack(e + "I", 8) + struct.pack(e + "H", len(tags)) + b"".join(tags) + bytes(4)
    else:
        tags = [entry(a, 4, 1, v) for a, v in ((256, w), (257, h), (258, says), (259, 1), (262, 32803), (273, first), (279, len(data)))]
        d = b"II*\0" + struct.pack("<I", 8) + struct.pack("<H", 1) + entry(330, 4, 1, 26) + bytes(4) + struct.pack("<H", len(tags)) + b"".join(tags) + bytes(4)
    with open(path, "wb") as f:
        f.write(d.ljust(512, b"\0") + jpg + data + b"the end")


def compressed(path, w, h, bits=14):
    """A DNG with losslessly compressed pixels (lossless JPEG with two components, as cameras and Lightroom write it)."""
    rows, bank = [], {}
    for y in range(h):
        key = (y & 1, y // 70 % 2, y // 300, rnd.randrange(8))
        if key not in bank:
            bank[key] = [int(512 + l + rnd.gauss(0, 1) * (l + 60) ** .5) for x in range(w) for l in [40 + (x // 90 % 2) * 2700 * key[1] + x + key[2] * 600 + (x & 1 ^ y & 1) * 160]]
        rows.append(bank[key])
    code = {}
    for v in range(-32767, 32768):
        n = abs(v).bit_length()
        code[v] = f"{n:05b}" + (f"{v if v > 0 else v + (1 << n) - 1:0{n}b}" if n else "")
    out, before = [], [1 << bits - 1] * 2
    for r in rows:
        line = [r[0] - before[0], r[1] - before[1]] + [a - b for a, b in zip(r[2:], r)]
        out.append("".join(map(code.__getitem__, line)))
        before = r[:2]
    b = "".join(out)
    b += "1" * (-len(b) % 8)
    scan = b"".join(int(b[i:i + 80000], 2).to_bytes(len(b[i:i + 80000]) // 8, "big") for i in range(0, len(b), 80000)).replace(b"\xff", b"\xff\0")
    lengths = bytes([0, 0, 0, 0, 17] + [0] * 11)
    jpg = (b"\xff\xd8\xff\xc4" + struct.pack(">HB", 3 + 16 + 17, 0) + lengths + bytes(range(17)) + b"\xff\xc3" + struct.pack(">HBHHB", 14, bits, h, w // 2, 2) + bytes([0, 0x11, 0, 1, 0x11, 0])
           + b"\xff\xda" + struct.pack(">HB", 10, 2) + bytes([0, 0, 1, 0, 1, 0, 0]) + scan + b"\xff\xd9")
    entry = lambda t, kind, n, v: struct.pack("<HHI", t, kind, n) + (v if isinstance(v, bytes) else struct.pack("<HH", v, 0) if kind == 3 else struct.pack("<I", v))
    tags = [entry(254, 4, 1, 0), entry(256, 4, 1, w), entry(257, 4, 1, h), entry(258, 3, 1, bits), entry(259, 3, 1, 7), entry(262, 3, 1, 32803), entry(273, 4, 1, 512), entry(277, 3, 1, 1), entry(278, 4, 1, h), entry(279, 4, 1, len(jpg)),
            entry(33421, 3, 2, struct.pack("<HH", 2, 2)), entry(33422, 1, 4, bytes([0, 1, 1, 2])), entry(50706, 1, 4, bytes([1, 4, 0, 0]))]
    with open(path, "wb") as f:
        f.write((b"II*\0" + struct.pack("<IH", 8, len(tags)) + b"".join(tags) + bytes(4)).ljust(512, b"\0") + jpg)

raw(join(src, "usual.arw"), 2720, 1502)
raw(join(src, "dark.arw"), 2400, 1700, dark=True)
raw(join(src, "sixteen.dng"), 2500, 1666, bits=16, dng=True)
raw(join(src, "other order.dng"), 2900, 1400, dng=True, big=True)
raw(join(src, "gaps.dng"), 2048, 2048, bits=16, dng=True, comb=4)
raw(join(src, "small.arw"), 900, 600)
raw(join(src, "says 14.arw"), 2736, 1504, says=14)
raw(join(src, "says 14.dng"), 2512, 1680, dng=True, big=True, says=14)
raw(join(src, "says 12.dng"), 2512, 1682, bits=12, dng=True, says=12)
compressed(join(src, "compressed.dng"), 2600, 1700)
names = sorted(os.listdir(src))
before = {n: sha(join(src, n)) for n in names}
place = lambda n, folder=None: join(folder or out, "in", n + ".fka")
kind = lambda p: open(p, "rb").read(56)
size = lambda n, folder=None: os.path.getsize(place(n, folder))


def restored(folder, name, *flags):
    b = join(WORK, "back " + name)
    code, lines = fka("unpack", *flags, "-o", b, join(folder, "in"))
    return code == 0 and {n: sha(join(b, "in", n)) for n in os.listdir(join(b, "in"))} == before


# -- without a card everything is as always
code, plain = fka("pack", "-o", join(WORK, "plain"), src)
check("without the option, all photos are packed as always", code == 0 and len(os.listdir(join(WORK, "plain", "in"))) == len(names), plain)
os.environ["FOTARKA_GPU"] = "there is no such card"
code, lines = fka("pack", "--gpu", "-o", join(WORK, "none"), src)
check("without a card, --gpu packs them as always, byte for byte", code == 0 and all(sha(place(n, join(WORK, "none"))) == sha(place(n, join(WORK, "plain"))) for n in names), lines)
check("without a card, fka card says so", fka("card")[0] == 1)
del os.environ["FOTARKA_GPU"]
code, card = fka("card")
if code:
    print("There is no graphics card that can do this here: the rest is left out.")
    done()
print("Graphics card:", card[0][0])

# -- packed by the card, restored by the processor and by the card
code, lines = fka("pack", "--gpu", "-o", out, src)
check("the card packs all photos", code == 0 and sum(l[0] == "ok" for l in lines) == len(names), lines)
mark = {n: kind(place(n)) for n in names}
usual = {n: kind(place(n, join(WORK, "plain"))) for n in names}
at = next(i for i in range(56) if mark["usual.arw"][i] == KIND and usual["usual.arw"][i] != KIND)
check("they are of the new kind, only the very small one is not", {n for n in names if mark[n][at] == KIND} == set(names) - {"small.arw"}, {n: mark[n][at] for n in names})
check("the result says which ones the card packed", {os.path.basename(l[1]) for l in lines if l[0] == "ok" and l[6:] == ["card"]} == set(names) - {"small.arw"} and not any(len(l) > 6 for l in plain), lines)
check("without the option, no file is of the new kind", all(usual[n][at] != KIND for n in names))
big = [n for n in names if n != "small.arw"]
ratio = {n: size(n) / size(n, join(WORK, "plain")) for n in big}
print("      size compared with the other method:", {n: f"{r:.1%}" for n, r in ratio.items()})
check("they are about as small as with the other method", max(ratio.values()) < 1.05)
check("the originals are unchanged", before == {n: sha(join(src, n)) for n in names})
check("the processor restores them exactly", restored(out, "processor"))
check("the card restores them exactly", restored(out, "card", "--gpu"))
check("the check is passed, with the processor and with the card", fka("check", out)[0] == 0 and fka("check", "--gpu", out)[0] == 0)
os.environ["FOTARKA_NO_AVX2"] = "1"
check("an older processor restores them exactly", restored(out, "older"))
check("an older processor checks what the card packs", fka("pack", "--gpu", "-o", join(WORK, "older"), src)[0] == 0 and all(sha(place(n, join(WORK, "older"))) == sha(place(n)) for n in names))
del os.environ["FOTARKA_NO_AVX2"]
os.environ["FOTARKA_USE_GPU"] = "1"
fka("pack", "-o", join(WORK, "window"), src)
check("the window's way to ask for the card does the same", all(sha(place(n, join(WORK, "window"))) == sha(place(n)) for n in names))
os.environ["FOTARKA_USE_GPU"] = "0"
fka("pack", "-o", join(WORK, "window off"), src)
check("and off is off", all(sha(place(n, join(WORK, "window off"))) == sha(place(n, join(WORK, "plain"))) for n in names))
del os.environ["FOTARKA_USE_GPU"]
check("one thread is enough", restored(out, "one thread", "--threads", "1"))
fka("pack", "--gpu", "--threads", "1", "-o", join(WORK, "one"), src)
check("the number of threads makes no difference", all(sha(place(n, join(WORK, "one"))) == sha(place(n)) for n in names))
os.environ["FOTARKA_FREE"] = str(1 << 28)
fka("pack", "--gpu", "-o", join(WORK, "little"), src)
check("little free memory makes no difference either", all(sha(place(n, join(WORK, "little"))) == sha(place(n)) for n in names))
del os.environ["FOTARKA_FREE"]
for mb in ("9000", "900", "10"):
    os.environ["FOTARKA_GPU_MEMORY"] = mb
    code, lines = fka("pack", "--gpu", "-o", join(WORK, "card " + mb), src)
    same = [sha(place(n, join(WORK, "card " + mb))) == sha(place(n, out if mb != "10" else join(WORK, "plain"))) for n in names]
    check(f"a card with only {mb} MB packs them as well, or leaves it to the processor", code == 0 and all(same), (lines, same))
del os.environ["FOTARKA_GPU_MEMORY"]
check("photos that are done are left out", all(l[0] in ("start", "skip", "begin", "end") for l in fka("pack", "--skip", "--gpu", "-o", out, src)[1]) and all(l[0] in ("start", "skip", "begin", "end") for l in fka("pack", "--skip", "-o", out, src)[1]))
check("compared with the originals", fka("compare", "-o", out, src)[0] == 0)

# -- a very large photo needs more than its share of the card's memory: then there are fewer at once
huge = join(WORK, "huge")
os.makedirs(huge)
raw(join(huge, "a.arw"), 13200, 10600)
for n in "bc":
    shutil.copy(join(huge, "a.arw"), join(huge, n + ".arw"))
raw(join(huge, "d.arw"), 3000, 2000)
code, lines = fka("pack", "--gpu", "-o", join(WORK, "huge out"), huge)
by = sum(l[0] == "ok" and l[6:] == ["card"] for l in lines)
check("very large photos are packed", code == 0 and sum(l[0] == "ok" for l in lines) == 4, lines)
check("by the card, if it has 3 GB or more", by == 4 or by == 1, lines)
print("      by the card:", by, "of 4")
check("and restored", fka("check", join(WORK, "huge out"))[0] == 0)
shutil.rmtree(huge)
shutil.rmtree(join(WORK, "huge out"))

# -- everything around it
for n in ("usual.arw", "other order.dng"):
    j = join(WORK, "preview.jpg")
    if os.path.exists(j):
        os.unlink(j)  # nothing is written over
    r = fka("preview", place(n), j)
    check(f"the preview of {n} is there", r[0] == 0 and Image.open(j).size == (320, 240), r)
t = join(WORK, "trace")
fka("watch", place("usual.arw"), t)
check("the prediction view has something to show", os.path.isfile(t) and os.path.getsize(t) > 1000)
if OLDER:
    check("an older version opens it, or says that it needs a newer one", *older((1, 12), place("usual.arw")))

# -- archives: photos in them are packed by the card as well
a = join(WORK, "archives")
code, lines = fka("archive", "--gpu", "-o", a, src)
z = join(a, "in.fka")
check("an archive of the folder", code == 0 and os.path.isfile(z), lines)
sizes = {l[3]: int(l[2]) for l in fka("list", z)[1] if l[0] == "file"}
check("the photos in it are packed by the card", abs(sizes[next(k for k in sizes if k.endswith("usual.arw"))] - size("usual.arw")) < size("usual.arw") * .03, (sizes, size("usual.arw")))
for flags in ([], ["--gpu"]):
    b = join(WORK, "archive back" + "".join(flags))
    check(f"the archive restores exactly {flags}", fka("check", *flags, z)[0] == 0 and fka("unpack", *flags, "-o", b, z)[0] == 0 and {n: sha(join(b, "in", n)) for n in names} == before)
code, lines = fka("join", join(WORK, "joined.fka"), join(out, "in"))
code2, _ = fka("same", "--anywhere", join(WORK, "joined.fka"), *(join(src, n) for n in names))
check("packed photos go into an archive", code == 0 and code2 == 0, lines)
shutil.copy(join(src, "dark.arw"), join(WORK, "one more.arw"))
code, lines = fka("add", "--gpu", z, join(WORK, "one more.arw"))
check("photos are added to an archive", code == 0 and fka("check", z)[0] == 0, lines)

# -- mostly something else than pixels: the card's file is just too large then, and the processor's is taken
full, less, more = join(src, "says 14.dng"), size("says 14.dng", join(WORK, "plain")), size("says 14.dng")
extra = int(((less + more) / 2 - .97 * os.path.getsize(full)) / (.97 - 1.018))
tight = join(WORK, "tight.dng")
with open(tight, "wb") as f:
    f.write(open(full, "rb").read() + rnd.randbytes(extra))
fka("pack", "-o", join(WORK, "tight plain"), tight)
code, lines = fka("pack", "--gpu", "-o", join(WORK, "tight card"), tight)
a, b = (join(WORK, "tight " + n, "tight.dng.fka") for n in ("plain", "card"))
check("a photo that only the processor makes small enough is not left out", code == 0 and os.path.isfile(a) and os.path.isfile(b) and sha(a) == sha(b) and [l[6:] for l in lines if l[0] == "ok"] == [[]], lines)

# -- damage
p = join(WORK, "hurt.arw.fka")
whole = open(place("usual.arw"), "rb").read()
bad = bytearray(whole)
bad[len(bad) // 2:len(bad) // 2 + 300] = bytes(300)
open(p, "wb").write(bad)
code, lines = fka("unpack", "-o", join(WORK, "healed"), p)
check("damage is put right with the repair data", code == 0 and sha(join(WORK, "healed", "hurt.arw")) == before["usual.arw"], lines)
fka("pack", "--gpu", "--no-repair", "-o", join(WORK, "bare"), join(src, "usual.arw"))
bare = open(join(WORK, "bare", "usual.arw.fka"), "rb").read()
wrong = []
for flags in ([], ["--gpu"]):
    many = join(WORK, "hurt" + "".join(flags))
    os.makedirs(many)
    for k in range(40):
        bad = bytearray(bare)
        i = rnd.randrange(400 if k % 2 else 60, 200_000 if k % 2 else len(bad))
        if k % 5 == 4:
            del bad[i:]
        else:
            bad[i] ^= 1 << rnd.randrange(8)
        open(join(many, f"{k}.arw.fka"), "wb").write(bad)
    code, lines = fka("check", *flags, many)
    good = [l for l in lines if l[0] == "ok"]
    wrong.append((len(good), sum(l[0] in ("fail", "mend") for l in lines), [l for l in lines if "Unexpected" in " ".join(l)]))
check("damage without repair data is always found, and nothing breaks", all(g == 0 and b == 40 and not u for g, b, u in wrong), wrong)

# -- several cards at the same time
code, every = fka("cards")
names_of = [l[0] for l in every]
check("fka cards lists them, the best one first", code == 0 and names_of[0] == card[0][0] and len(set(names_of)) == len(names_of) and all(len(l) == 2 for l in every), every)
by_cards = lambda lines: sum(l[0] == "ok" and l[6:] == ["card"] for l in lines)
turn = iter(range(1000))
exact = lambda f, *flags: fka("check", *flags, f)[0] == 0 and restored(f, f"turn {next(turn)}", *flags)
os.environ["FOTARKA_GPU_BREAK"] = " "  # every card fails while it works
code, lines = fka("pack", "--gpu", *(a for n in names_of for a in ("--card", n)), "-o", join(WORK, "all broken"), src)
check("if every card fails, the processor does the work", code == 0 and all(sha(place(n, join(WORK, "all broken"))) == sha(place(n, join(WORK, "plain"))) for n in names), lines)
del os.environ["FOTARKA_GPU_BREAK"]
from concurrent.futures import ThreadPoolExecutor


def stuck(at):
    """A driver that never answers: the engine may not wait for it for ever."""
    begun = time.time()
    f = join(WORK, "stuck " + at)
    r = subprocess.run([EXE, "pack", "--gpu", "-o", f, src], env=dict(os.environ, FOTARKA_GPU_HANG=at), capture_output=True, timeout=300)
    return r.returncode, time.time() - begun, all(sha(place(n, f)) == sha(place(n, join(WORK, "plain"))) for n in names)


with ThreadPoolExecutor() as pool:
    for at, (code, took, same) in zip(("list", "open"), pool.map(stuck, ("list", "open"))):
        check(f"a card that never answers ({at}): the processor does the work", code == 0 and same and took < 150, (code, took, same))
code, lines = fka("pack", "--card", "there is no such card", "-o", join(WORK, "no such"), src)
check("a card that isn't there: the processor does the work", code == 0 and all(sha(place(n, join(WORK, "no such"))) == sha(place(n, join(WORK, "plain"))) for n in names), lines)
os.environ["FOTARKA_USE_GPU"], os.environ["FOTARKA_CARDS"] = "1", "a card that was taken out"
code, lines = fka("pack", "-o", join(WORK, "gone"), src)
check("if the chosen card is gone, the window gets the best one", code == 0 and all(sha(place(n, join(WORK, "gone"))) == sha(place(n)) for n in names), lines)
os.environ["FOTARKA_CARDS"] = names_of[-1]
check("the window can choose another one", fka("card")[1] == [[names_of[-1]]], fka("card"))
del os.environ["FOTARKA_USE_GPU"], os.environ["FOTARKA_CARDS"]
if len(names_of) > 1:
    both = [a for n in names_of for a in ("--card", n)]
    code, lines = fka("pack", *both, "-o", join(WORK, "both"), src)
    did = {l[1]: int(l[2]) for l in lines if l[0] == "card"}
    check("both cards together pack all of them", code == 0 and by_cards(lines) == len(names) - 1 and set(did) == set(names_of) and sum(did.values()) == len(names) - 1, lines)
    check("which restore exactly, with both and with the processor", exact(join(WORK, "both")) and exact(join(WORK, "both"), *both))
    for n in names_of:
        f = join(WORK, "only " + n.split()[-1])
        code, lines = fka("pack", "--card", n, "-o", f, src)
        check(f"{n} alone packs them, and they restore exactly", code == 0 and by_cards(lines) == len(names) - 1 and exact(f) and exact(f, "--card", names_of[0]), lines)
    for n in names_of:
        os.environ["FOTARKA_GPU_BREAK"] = n
        f = join(WORK, "without " + n.split()[-1])
        code, lines = fka("pack", *both, "-o", f, src)
        check(f"if {n} fails, the other one does its photos", code == 0 and by_cards(lines) == len(names) - 1 and {l[1]: int(l[2]) for l in lines if l[0] == "card"}[n] == 0 and exact(f), lines)
        check("also when restoring", exact(join(WORK, "both"), *both))
    del os.environ["FOTARKA_GPU_BREAK"]
    os.environ["FOTARKA_GPU_MEMORY"] = "10"
    code, lines = fka("pack", *both, "-o", join(WORK, "both little"), src)
    check("two cards without memory leave it to the processor", code == 0 and all(sha(place(n, join(WORK, "both little"))) == sha(place(n, join(WORK, "plain"))) for n in names), lines)
    del os.environ["FOTARKA_GPU_MEMORY"]

# -- the option in the window
sys.path.insert(0, SOURCE)
import options
v = dict(options.DEFAULTS)
check("the option is off by default", v["gpu"] == "0")
options.save({**v, "gpu": "1"})
check("the window tells the engine", os.environ["FOTARKA_USE_GPU"] == "1" and options.load("")["gpu"] == "1")
options.save(v)
check("and tells it again when it is off", os.environ["FOTARKA_USE_GPU"] == "0")
check("the window knows the cards", options.cards(EXE) == every, options.cards(EXE))
options.save({**v, "gpu": "1"})
from window import *
two = [join(src, n) for n in ("says 14.arw", "small.arw")]
for on, words in (("1", ("Compressed by the graphics card", "packed 1 of them")), ("0", ("Compressed, checked", ""))):
    app.set["gpu"] = on
    options.use_card(app.set)
    os.makedirs(join(WORK, "seen " + on))
    app.folder.set(join(WORK, "seen " + on))
    app.add(two), wait()
    app.status.set(""), press("Compress"), wait(lambda: app.status.get().startswith("Done"))
    check(f"the list says what the card packed (option {on})", state(two[0]).startswith(words[0]) and state(two[1]).startswith("Compressed, checked"), [state(p) for p in two])
    check(f"and so does the line at the end (option {on})", words[1] in app.status.get() and ("graphics" in app.status.get()) == (on == "1"), app.status.get())

# -- a box for every card in the options
app.set.update(gpu="1", cards="")
o = options.Options(root, app.set, app_module.OPENER, lambda: None)
wait(lambda: o.cards or "Your card" in o.card["text"], 30)
if len(names_of) > 1:
    check("the options have a box for every card, and the best one is chosen", list(o.cards) == names_of and [v.get() for v in o.cards.values()] == ["1"] + ["0"] * (len(names_of) - 1), {k: v.get() for k, v in o.cards.items()})
    o.vars["gpu"].set("0")
    check("without the option they are grey", all(str(w["state"]) == "disabled" for w in o.card_row.winfo_children()))
    o.vars["gpu"].set("1")
    check("nothing changed: always the best one", o.chosen_cards() == "")
    [v.set("1") for v in o.cards.values()]
    options.tell_windows = lambda *a, **k: []
    o.apply()
    check("all of them are saved", options.load("")["cards"] == ";".join(names_of) == os.environ["FOTARKA_CARDS"], options.load("")["cards"])
    app.clear()
    os.makedirs(join(WORK, "seen all"))
    app.folder.set(join(WORK, "seen all"))
    app.add([src]), wait(lambda: not app.adding)
    app.status.set(""), press("Compress"), wait(lambda: app.status.get().startswith("Done"))
    check("the window says what each card did", all(f"{n}: " in app.status.get() for n in names_of), app.status.get())
    app.set["cards"] = names_of[-1] + ";A card in a box"
    o = options.Options(root, app.set, app_module.OPENER, lambda: None)
    wait(lambda: o.cards, 30)
    check("a card that isn't connected now stays chosen", [v.get() for v in o.cards.values()] == ["0"] * (len(names_of) - 1) + ["1"] and o.chosen_cards() == names_of[-1] + ";A card in a box", o.chosen_cards())
    [v.set("0") for v in o.cards.values()]
    o.apply()
    check("no card chosen: the option is off", options.load("")["gpu"] == "0")
else:
    check("the options say which card it is", names_of[0] in o.card["text"])
    o.destroy()
root.destroy()
done()
