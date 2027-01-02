"""A camera that sends its photos with FTP: everything arrives exactly, nothing else is possible, and what isn't complete doesn't count."""
from phone_common import *
import ftplib, functools, re, ssl, warnings
import camera
from PIL import Image

warnings.simplefilter("ignore")
LENS = "ILCE-7M3"


def arw(k, size=60000, model=LENS):
    """The layout of a Sony RAW photo, with made-up pixels: a small picture, the date in EXIF, and the pixels at the end."""
    r = random.Random(k)
    px = b"".join(struct.pack("<H", 512 + n % 400 + r.randrange(60)) for n in range(size // 2))
    name, date = model.encode() + b"\0", b"2026:07:14 12:00:%02d\0" % (k % 60)
    tags = lambda t: struct.pack("<H", len(t)) + b"".join(struct.pack("<HHII", *x) for x in t) + bytes(4)
    main, sub, exif = 8, 200, 400
    d = b"II*\0" + struct.pack("<I", main) + tags([(0x110, 2, len(name), 600), (0x132, 2, 20, 640), (0x14A, 4, 1, sub), (0x8769, 4, 1, exif)])
    d = d.ljust(sub, b"\0") + tags([(256, 4, 1, 200), (257, 4, 1, size // 400), (259, 3, 1, 1), (262, 3, 1, 32803), (0x111, 4, 1, 1024), (0x117, 4, 1, len(px))])
    d = d.ljust(exif, b"\0") + tags([(0x9003, 2, 20, 640)])
    return ((d.ljust(600, b"\0") + name).ljust(640, b"\0") + date).ljust(1024, b"\0") + px


@functools.cache
def jpeg(k, two=False):
    i = Image.open(io.BytesIO(picture(k % 140)))
    e = Image.Exif()
    e[0x110], e[0x132] = LENS, "2026:07:14 12:00:%02d" % (k % 60)
    b = io.BytesIO()
    if two:
        i.save(b, "MPO", quality=92, exif=e, save_all=True, append_images=[i.resize((350, 262))])
    else:
        i.save(b, "JPEG", quality=92, exif=e)
    return b.getvalue()


class Safe(ftplib.FTP_TLS):
    """Like a camera that doesn't check who the computer is."""
    def __init__(self, *a, **k):
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        c.check_hostname, c.verify_mode = False, ssl.CERT_NONE
        self.old = k.pop("old", None)
        if self.old:
            c.set_ciphers("ALL:@SECLEVEL=0")
            c.minimum_version = c.maximum_version = self.old
        super().__init__(*a, context=c, **k)


def lens(s, safe=True, user=camera.USER, word=None, **k):
    f = (Safe if safe else ftplib.FTP)(timeout=60, encoding="utf-8", **k)
    f.connect("127.0.0.1", s.camera.port)
    f.login(user, word or s.values["camera_password"])
    if safe:
        f.prot_p()
    return f


def refused(do):
    try:
        return do() and None
    except ftplib.Error as e:
        return str(e)
    except (OSError, EOFError) as e:
        return type(e).__name__


quiet = lambda s: wait(lambda: not s.packs and not s.busy and not s.second.todo)

# -- what a file says about itself
at = os.path.join(WORK, "x")


def facts(b):
    with open(at, "wb") as f:
        f.write(b)
    return camera.Facts(at)


raw, jpg, two = arw(1), jpeg(2), jpeg(3, True)
for what, b in (("RAW", raw), ("JPEG", jpg), ("JPEG with a second picture in it", two)):
    f = facts(b)
    check(f"{what}: camera and date are read", f.model == LENS and time.strftime("%Y-%m-%d %H:%M", time.localtime(f.when or 0)) == "2026-07-14 12:00" and f.whole and f.known, vars(f))
    cut = [n for n in [1, 2, 50, *range(100, len(b) - 20, len(b) // 40)] if facts(b[:-n]).whole]
    check(f"{what}: it is noticed when the end is missing", not cut, cut)
movie = struct.pack(">I4s", 16, b"ftyp") + b"isom0000" + struct.pack(">I4s", 5000, b"mdat") + bytes(4992)
check("a video: the same", facts(movie).whole and not facts(movie[:-1]).whole and not facts(movie[:-3000]).whole)
odd = [b"", b"x", b"\xff\xd8", b"II*\0", b"II*\0\xff\xff\xff\xff", b"just words, and some more of them", b"II*\0" + struct.pack("<I", 8) + b"\xff\xff" + bytes(40), b"\xff\xd8\xff\xd8" * 9]
loop = b"II*\0" + struct.pack("<IH", 8, 1) + struct.pack("<HHII", 0x14A, 4, 1, 8) + struct.pack("<I", 8)
check("nonsense doesn't confuse it", all(isinstance(facts(b).whole, bool) for b in odd + [loop]))
r = random.Random(7)
for _ in range(1500):
    b = bytearray(r.choice((raw[:3000], jpg[:3000], two[:3000])))
    for _ in range(r.randrange(1, 9)):
        b[r.randrange(len(b) if r.random() < .3 else 300)] = r.randrange(256)
    facts(bytes(b))
check("and neither do 1,500 damaged files", True)

# -- sending
s = serve("in")
check("without being asked nothing listens for a camera", s.camera is None and not s.values["camera_password"])
s.change(camera=1, camera_port=0)
check("switched on, it has a password that can be typed on a camera", s.camera and re.fullmatch("[a-z2-9]{8}", s.values["camera_password"]), s.camera_wrong)
check("which is kept", phone.settings()[0]["camera_password"] == s.values["camera_password"] and phone.settings()[0]["camera"] == 1)
f = lens(s)
check("an encrypted connection", isinstance(f.sock, ssl.SSLSocket) and f.voidcmd("NOOP")[:3] == "200")
for k in (10, 11):
    f.storbinary(f"STOR DSC000{k}.ARW", io.BytesIO(arw(k)))
    f.storbinary(f"STOR DSC000{k}.JPG", io.BytesIO(jpeg(k)))
quiet(s)
t = tree("in")
want = {f"{LENS}/2026-07/DSC000{k}.{e}.fka": m(k) for k in (10, 11) for e, m in (("ARW", arw), ("JPG", jpeg))}
check("photos are in a folder for the camera and the month, packed", set(t) == set(want), sorted(t))
check("and each of them is exactly what was sent", all(original(t.get(p, "")) == (len(b), sha(b)) for p, b in want.items()))
check("they have the date when they were taken", all(abs(os.path.getmtime(p) - WHEN) < 60 for p in t.values()))
check("the window hears of it", sum(x[0] == "file" and x[1] == LENS and x[5] == "new" for x in told) == 4 and ("camera", "hidden") in told and s.values["camera_name"] == LENS, told)
n = len(told)
f.storbinary("STOR DSC00010.ARW", io.BytesIO(arw(10)))
quiet(s)
check("the same photo again isn't kept twice", any(x[0] == "file" and x[5] == "have" for x in told[n:]) and len(tree("in")) == 4, sorted(tree("in")))
f.storbinary("STOR DSC00011_1.ARW", io.BytesIO(arw(40)))
f.storbinary("STOR DSC00010.ARW", io.BytesIO(arw(41)))
f.storbinary("STOR DSC00010.JPG", io.BytesIO(jpeg(41)))
quiet(s)
t = tree("in")
check("another photo with the same name gets a number, and nothing is written over", original(t.get(f"{LENS}/2026-07/DSC00010 (2).ARW.fka", "")) == (len(arw(41)), sha(arw(41))) and f"{LENS}/2026-07/DSC00010 (2).JPG.fka" in t and
      all(original(t.get(p, "")) == (len(b), sha(b)) for p, b in want.items()), sorted(t))
check("what the camera adds to a name when it sends again isn't kept", f"{LENS}/2026-07/DSC00011 (2).ARW.fka" in t, sorted(t))

# -- what isn't complete
n, was = len(told), set(tree("in"))
whole = arw(50)
e = refused(lambda: f.storbinary("STOR DSC00050.ARW", io.BytesIO(whole[:-5000])))
check("a photo that ends too early is refused", e and e.startswith("451") and "complete" in e and set(tree("in")) == was, (e, set(tree("in")) - was))
g = lens(s, safe=False)
c = g.transfercmd("STOR DSC00050.ARW")
c.sendall(whole[:20000])
c.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("hh" if os.name == "nt" else "ii", 1, 0))
c.close()
e = refused(g.voidresp)
check("so is one whose connection breaks", e and e[:3] in ("426", "451") and wait(lambda: not s.busy, 10) and set(tree("in")) == was, (e, sorted(set(tree("in")) - was)))
g.storbinary("STOR DSC00050_1.ARW", io.BytesIO(whole))
quiet(s)
check("the camera can send it again on the same connection", original(tree("in").get(f"{LENS}/2026-07/DSC00050.ARW.fka", "")) == (len(whole), sha(whole)))
check("it is said when photos come unencrypted", ("camera", "open") in told[n:])
c = f.ntransfercmd("STOR DSC00051.JPG")[0]
c.sendall(jpeg(51))
socket.socket.shutdown(c, socket.SHUT_RDWR), c.close()  # without the word that ends an encrypted connection
check("a complete photo counts, even if the encryption ends suddenly", f.voidresp()[:3] == "226")
c = f.ntransfercmd("STOR DSC00052.JPG")[0]
c.sendall(jpeg(52)[:-900])
socket.socket.shutdown(c, socket.SHUT_RDWR), c.close()
check("an incomplete one doesn't", (refused(f.voidresp) or "")[:3] in ("451", "426"))
c = f.ntransfercmd("STOR notes.txt")[0]
c.sendall(b"nobody knows how long this should be")
socket.socket.shutdown(c, socket.SHUT_RDWR), c.close()
check("nor does a file that can't be asked", (refused(f.voidresp) or "")[:3] in ("451", "426"))
f.storbinary("STOR empty.txt", io.BytesIO(b""))
quiet(s)
check("nothing is left of them", not any("52" in p or "notes" in p or "empty" in p or phone.COMING in p for p in tree("in")) and not os.path.exists(os.path.join(WORK, "in", phone.COMING)), sorted(tree("in")))

# -- what isn't possible
t = {p: os.path.getmtime(x) for p, x in tree("in").items()}
for c in ("RETR DSC00010.ARW", "DELE DSC00010.ARW", "RMD " + LENS, "RNFR DSC00010.ARW", "APPE DSC00010.ARW", "SITE CHMOD 777 x", "REST 100", "PORT 127,0,0,1,1,1", "XYZ", "run", "__init__ x", "MODE B"):
    if not c.startswith("SITE"):
        check(f"no {c.split()[0]}", (refused(lambda: f.sendcmd(c)) or "")[:1] == "5", c)
check("no file here can be seen", not any(LENS in x for x in f.nlst("/")), f.nlst("/"))
n = len(tree("in"))
for k, where in enumerate(("../../../out.jpg", "..\\..\\out.jpg", "/etc/out.jpg", "C:\\out.jpg", "//server/share/out.jpg", "con.jpg", ".hidden.jpg", "a/../../" + phone.COMING + "/b.jpg", "x:y.jpg")):
    f.storbinary("STOR " + where, io.BytesIO(jpeg(100 + k)))
f.mkd("../../made"), f.cwd("../../made"), f.cwd("/DCIM/100MSDCF")
check("the camera believes that it is in its folder", f.pwd() == "/DCIM/100MSDCF", f.pwd())
f.storbinary("STOR DSC00060.JPG", io.BytesIO(jpeg(60)))
check("and that its photo is there", f.size("DSC00060.JPG") == len(jpeg(60)) and "DSC00060.JPG" in f.nlst() and "DSC00060.JPG" in dict(f.mlsd()))
quiet(s)
check("whatever the name says, it arrives in the folder", len(tree("in")) == n + 10 and set(os.listdir(WORK)) == {"in", "settings", "x"} and
      all(p.startswith(LENS + "/2026-07/") for p in tree("in")), sorted(tree("in")))
for who, word in (("fotarka", "wrong"), ("admin", s.values["camera_password"]), ("", "")):
    check(f"wrong name or password: {who or 'none'}", (refused(lambda: lens(s, False, who, word or " ")) or "")[:3] == "530")
g = ftplib.FTP(timeout=20)
g.connect("127.0.0.1", s.camera.port)
check("before the password nothing is possible", all((refused(lambda: g.sendcmd(c)) or "")[:3] == "530" for c in ("PASV", "STOR x.jpg", "LIST", "MKD x", "PWD")))
g.close()

# -- old and new encryption, large photos, and several at the same time
for old in (ssl.TLSVersion.TLSv1, ssl.TLSVersion.TLSv1_2, ssl.TLSVersion.TLSv1_3):
    try:
        g = lens(s, old=old)
    except (ssl.SSLError, OSError) as e:
        if old == ssl.TLSVersion.TLSv1:  # not every system can do that any more
            print("      no", old.name, "on this system")
            continue
        check(old.name, False, e)
        continue
    g.storbinary(f"STOR V{old.value}.JPG", io.BytesIO(jpeg(200 + old.value % 9)))
    check(f"{old.name} works", g.sock.version() and g.quit())
large, began = arw(300)[:1024] + os.urandom(48_000_000), time.perf_counter()
f.storbinary("STOR DSC00070.ARW", io.BytesIO(large), 1 << 18)
print(f"      48 MB in {time.perf_counter() - began:.1f} s with everything checked")
wrong = []


def many(k):
    try:
        g = lens(s, safe=k % 2 == 0)
        for n in range(5):
            g.storbinary(f"STOR M{k}_{n:05d}.JPG", io.BytesIO(jpeg(400 + 10 * k + n)))
        g.quit()
    except Exception as e:
        wrong.append(e)


ts = [threading.Thread(target=many, args=(k,)) for k in range(4)]
[x.start() for x in ts], [x.join() for x in ts]
check("all of them are packed after a while", wait(lambda: not s.packs and not s.busy, 300), s.packs)
have = {original(p) for p in tree("in").values() if p.endswith(".fka")} | {(os.path.getsize(p), sha(read(p))) for p in tree("in").values() if not p.endswith(".fka")}
check("four cameras at the same time", not wrong and all((len(b), sha(b)) in have for b in (jpeg(400 + 10 * k + n) for k in range(4) for n in range(5))), wrong)
check("and the large photo", (len(large), sha(large)) in have)

# -- the second folder, and other choices
os.makedirs(os.path.join(WORK, "nas"))
s.change(copy=os.path.join(WORK, "nas"))
f.storbinary("STOR DSC00080.ARW", io.BytesIO(arw(80)))
quiet(s)
check("the second folder gets it too", wait(lambda: original(tree("nas").get(f"in/{LENS}/2026-07/DSC00080.ARW.fka", "")) == (len(arw(80)), sha(arw(80))), 20), sorted(tree("nas")))
f.storbinary("STOR DSC00010.ARW", io.BytesIO(arw(10)))
check("so does an older photo, when the camera sends it again", wait(lambda: f"in/{LENS}/2026-07/DSC00010.ARW.fka" in tree("nas"), 20) and quiet(s) and len(tree("nas")) == 2, sorted(tree("nas")))
s.change(keep="plain", sort="day")
f.storbinary("STOR DSC00081.ARW", io.BytesIO(arw(81)))
check("unpacked and by day, if that is chosen", read(tree("in")[f"{LENS}/2026-07/2026-07-14/DSC00081.ARW"]) == arw(81))
p = Phone(s.pair())
check("a phone hears that the computer has the photo already", p.ask(do="have", files=[dict(size=len(arw(80)), sha=sha(arw(80)))])["have"] == [True])
check("no problem was told apart from the refused ones", all("complete" in x[1] or "sent again" in x[1].lower() for x in told if x[0] == "problem"), [x for x in told if x[0] == "problem"])
quiet(s)
old = [lens(s) for _ in range(12)]  # each time its Wi-Fi was lost, and it never said goodbye
old[-1].storbinary("STOR DSC00082.ARW", io.BytesIO(arw(82)))
check("a camera that lost its connection many times still gets in", s.index.find(len(arw(82)), sha(arw(82))) and len(s.camera.visits) <= 8 and refused(lambda: old[0].sendcmd("NOOP")), len(s.camera.visits))
busy = []
for x in old[-8:]:  # eight files on their way
    busy.append(x.transfercmd(f"STOR DSC001{len(busy):02}.ARW"))
    busy[-1].sendall(arw(100 + len(busy))[:30000])
wait(lambda: sum(v.busy for v in s.camera.visits) == 8, 10)
check("but never in place of one that is sending", refused(lambda: lens(s)))
for k, (x, c) in enumerate(zip(old[-8:], busy)):
    c.sendall(arw(101 + k)[30000:]), c.unwrap() if isinstance(c, ssl.SSLSocket) else None, c.close(), x.voidresp()
check("and those eight arrive", all(s.index.find(len(arw(101 + k)), sha(arw(101 + k))) for k in range(8)))
quiet(s), [x.close() for x in old]
f = lens(s)
port, word = s.camera.port, s.values["camera_password"]
s.change(camera_password=camera.password())
check("with a new password the old one is useless, also for a camera that is connected", refused(lambda: f.sendcmd("NOOP")) and (refused(lambda: lens(s, word=word)) or "")[:3] == "530")
with socket.create_server(("127.0.0.1", 0)) as taken:
    s.change(camera_port=taken.getsockname()[1])
    check("a port that is taken is explained", s.camera is None and "another program" in s.camera_wrong, s.camera_wrong)
s.change(camera_port=0)
port = s.camera.port
s.change(camera=0)
check("switched off, nothing listens", s.camera is None and refused(lambda: ftplib.FTP().connect("127.0.0.1", port, 3)))
s.close()
left, n32 = os.path.join(WORK, "in", phone.COMING), phone.LENS + "ab" * 16
os.makedirs(left)
ages = {n32 + ".part": 7200, n32.replace("ab", "cd") + ".part": 60, "f" * 64 + ".part": 86400, "e" * 64 + ".part": 40 * 86400, "d" * 64 + ".fka": 40 * 86400, "somebody's.part": 90 * 86400}
for name, age in ages.items():
    open(os.path.join(left, name), "wb").close()
    os.utime(os.path.join(left, name), (time.time() - age,) * 2)
serve("in").close()
check("what was never completed is removed after a while, and nothing else", sorted(os.listdir(left)) == sorted([n32.replace("ab", "cd") + ".part", "f" * 64 + ".part", "somebody's.part"]), os.listdir(left))
told.clear()
end()
