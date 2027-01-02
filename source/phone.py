"""Receiving files from the iPhone and iPad app, over the local network. Nothing here needs a window.

The phone reads a QR code once. It holds the address, the checksum of our certificate, and a code that works a single time. From then on both know each other:
the phone only talks to the computer with that certificate, and we only listen to phones that have the key they got from us. Everything is encrypted (TLS 1.3).

A message is: the length of its words and of its data (4 bytes each, the first one is the highest), the words as JSON, the data. Every question has a number "n", and the answer
has the same one: answers come when they are ready, not in order. A file gets its name only when it is complete and was read again from the disk."""
import base64, collections, contextlib, ctypes, hashlib, hmac, json, os, queue, re, secrets, select, shutil, socket, ssl, struct, subprocess, tempfile, threading, time, urllib.parse, uuid
import backup, copies, options, system
from backup import digest, long
from catalogue import original
from system import HIDE, WINDOWS
if not WINDOWS:
    from system import desktop

VERSION = 1
PORT = 48621
DEVICES = os.path.join(options.FOLDER, "phones.json")
KEY = os.path.join(options.FOLDER, "phone_key.pem")
INDEX = os.path.join(options.FOLDER, "phone_index.tsv")
TODO = os.path.join(options.FOLDER, "phone_todo.tsv")
CAME = os.path.join(options.FOLDER, "phone_received.txt")
COMING = "Fotarka incoming"  # the folder for what isn't complete yet, in the folder for received files
LENS = "camera "  # what comes from a camera and isn't complete yet has a name that begins with this
WORDS, DATA = 1 << 20, 16 << 20  # the largest message
WAIT = 600  # seconds that a code for pairing works
SORTS = {"month": "A folder for each month", "day": "A folder for each day", "one": "All in one folder"}
SETTINGS = dict(folder="", keep="fka", sort="month", also=[], always=0, port=PORT, copy="", both=1, recent=[], favourites=[], camera=0, camera_port=2121, camera_password="", camera_name="")
CAN = ["folders", "put", "copy"]  # what older versions don't do. The phone asks before it uses them
RECENT = 10


# -- who we are: a certificate that we sign ourselves. The phone knows its checksum, so nobody else has to vouch for it.
P = 2 ** 256 - 2 ** 224 + 2 ** 192 + 2 ** 96 - 1  # the curve P-256 (FIPS 186-4)
N = 0xFFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551
G = (0x6B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C296, 0x4FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5)


def _plus(a, b):
    if a is None or b is None:
        return a or b
    if a[0] == b[0] and (a[1] + b[1]) % P == 0:
        return None
    s = (3 * a[0] * a[0] - 3) * pow(2 * a[1], -1, P) if a == b else (b[1] - a[1]) * pow(b[0] - a[0], -1, P)
    x = (s * s - a[0] - b[0]) % P
    return x, (s * (a[0] - x) - a[1]) % P


def _times(k, p=G):
    out = None
    while k:
        out, p, k = _plus(out, p) if k & 1 else out, _plus(p, p), k >> 1
    return out


def _der(tag, *parts):
    b = b"".join(parts)
    n = len(b)
    return bytes([tag]) + (bytes([n]) if n < 128 else (lambda m: bytes([128 + len(m)]) + m)(n.to_bytes((n.bit_length() + 7) // 8))) + b


def _whole(v):
    return _der(2, v.to_bytes(v.bit_length() // 8 + 1))


def pem(kind, b):
    t = base64.b64encode(b).decode()
    return f"-----BEGIN {kind}-----\n" + "\n".join(t[k:k + 64] for k in range(0, len(t), 64)) + f"\n-----END {kind}-----\n"


def certificate():
    """A new private key and its certificate, as the text that Python's ssl reads. OpenSSL uses the key; here it only signs this one certificate."""
    key = secrets.randbelow(N - 1) + 1
    x, y = _times(key)
    point = b"\0\4" + x.to_bytes(32) + y.to_bytes(32)
    curve, sign = bytes.fromhex("06082a8648ce3d030107"), _der(0x30, bytes.fromhex("06082a8648ce3d040302"))
    name = _der(0x30, _der(0x31, _der(0x30, bytes.fromhex("0603550403"), _der(12, b"Fotarka"))))
    body = _der(0x30, _der(0xA0, _whole(2)), _whole(secrets.randbits(120) + 1), sign, name, _der(0x30, _der(0x17, b"260101000000Z"), _der(0x18, b"21260101000000Z")), name,
                _der(0x30, _der(0x30, bytes.fromhex("06072a8648ce3d0201"), curve), _der(3, point)))
    while True:
        k = secrets.randbelow(N - 1) + 1
        r = _times(k)[0] % N
        s = pow(k, -1, N) * (int.from_bytes(hashlib.sha256(body).digest()) + r * key) % N
        if r and s:
            break
    whole = _der(0x30, body, sign, _der(3, b"\0" + _der(0x30, _whole(r), _whole(s))))
    private = _der(0x30, _whole(1), _der(4, key.to_bytes(32)), _der(0xA0, curve), _der(0xA1, _der(3, point)))
    return pem("EC PRIVATE KEY", private) + pem("CERTIFICATE", whole)


def identity():
    """Our settings for TLS, and the checksum of the certificate. Made the first time, and kept: phones know it."""
    def read():
        with open(KEY, encoding="ascii") as f:
            cert = ssl.PEM_cert_to_DER_cert("-----BEGIN CERT" + f.read().split("-----BEGIN CERT")[1])
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        c.minimum_version = ssl.TLSVersion.TLSv1_3
        c.num_tickets = 0
        c.load_cert_chain(KEY)
        return c, hashlib.sha256(cert).digest()
    with options.alone("phone key"):
        try:
            return read()
        except (OSError, ValueError, IndexError, ssl.SSLError):
            options.aside(KEY)
            was = None if WINDOWS else os.umask(0o077)  # only for this user
            try:
                options.write(KEY, certificate())
            finally:
                if was is not None:
                    os.umask(was)
            return read()


def cards():
    """The addresses of all network cards, on Linux and macOS. (Asking for the computer's own name can take half a minute there.)"""
    class Card(ctypes.Structure):
        pass
    Card._fields_ = [("next", ctypes.POINTER(Card)), ("name", ctypes.c_char_p), ("flags", ctypes.c_uint), ("address", ctypes.c_void_p)]
    libc, first, out = ctypes.CDLL(None, use_errno=True), ctypes.POINTER(Card)(), []
    if libc.getifaddrs(ctypes.byref(first)):
        return []
    try:
        p = first
        while p:
            c = p.contents
            if c.address and c.flags & 1 and not c.flags & 0x18:  # (on, and neither this computer itself nor a tunnel)
                b = ctypes.string_at(c.address, 8)
                if (b[1] if b[0] == 16 else b[0]) == socket.AF_INET:
                    out.append(socket.inet_ntoa(b[4:8]))
            p = c.next
    finally:
        libc.freeifaddrs(first)
    return out


def addresses():
    """Where phones on the same network may find this computer, the most likely place first."""
    out = []
    with contextlib.suppress(OSError), socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.connect(("192.0.2.1", 9))  # (sends nothing: it only asks the system which way it would go)
        out.append(s.getsockname()[0])
    with contextlib.suppress(OSError):
        out += [a[4][0] for a in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET)] if WINDOWS else cards()
    return [a for a in dict.fromkeys(out) if not a.startswith(("127.", "169.254.", "0."))][:6]


# -- what is kept between two times
def fresh(v):
    return list(v) if isinstance(v, list) else v


def main_folder(values, folder):
    """The settings that change when this becomes the main folder. The one before is remembered."""
    out = []
    for f in [folder, values["folder"], *values["recent"]]:
        if f and not any(system.same(f) == system.same(g) for g in out):
            out.append(f)
    return dict(folder=folder, recent=out[:RECENT])


def settings():
    try:
        with open(DEVICES, encoding="utf-8") as f:
            d = json.load(f)
        s = {k: fresh(v) if type(d.get("settings", {}).get(k)) is not type(v) else d["settings"][k] for k, v in SETTINGS.items()}
        s.update({k: [f for f in v if isinstance(f, str) and f] for k, v in s.items() if isinstance(v, list)})
        return s, [p for p in d["phones"] if all(isinstance(p[k], str) for k in ("id", "name", "key"))]
    except (ValueError, TypeError, KeyError, AttributeError):  # damaged: kept, not written over
        options.aside(DEVICES)
    except OSError:
        pass
    return {k: fresh(v) for k, v in SETTINGS.items()}, []


def save(values, phones):
    options.write(DEVICES, json.dumps(dict(settings=values, phones=phones), indent=1))


RESERVED = {"con", "prn", "aux", "nul", *(f"{a}{n}" for a in ("com", "lpt") for n in range(10))}


def clean(name, other="file"):
    """A name from the phone, as one that every system takes. It can never lead to another folder."""
    name = re.sub(r'[\x00-\x1f\x7f<>:"/\\|?*\u202a-\u202e\u2066-\u2069]', "_", str(name)).encode("utf-8", "replace").decode("utf-8", "replace").strip().rstrip(". ").lstrip()
    stem, end = os.path.splitext(name)
    while stem and len((stem + end).encode("utf-16-le")) > 2 * 180 or len((stem + end).encode()) > 200:
        stem = stem[:-1]
        if not stem:
            return other
    name = (stem + end).lstrip(".") or other
    return "_" + name if name.split(".")[0].strip().lower() in RESERVED else name


def allowed(name):
    """Can this be the name of a folder that a phone chooses? One name only, and none that leads somewhere else or that is ours."""
    try:
        name.encode()
    except UnicodeEncodeError:
        return False
    return name not in ("", ".", "..") and not re.search(r'[\x00/\\]', name) and not (WINDOWS and (re.search(r'[\x01-\x1f<>:"|?*]', name) or name[-1] in ". ")) \
        and system.loose(name) != system.loose(COMING) and name.lower() not in options.CACHE_NAMES


def digests(path):
    return digest(path, threading.Event(), fresh=True).hex()


class Index:
    """Which originals are in the folders already, packed or not: by their size, and only where the size fits by their checksum."""
    def __init__(self, tell=lambda n: None):
        self.files, self.sizes, self.lock, self.ready, self.tell, self.stop = {}, collections.defaultdict(set), threading.RLock(), threading.Event(), tell, False

    def put(self, path, stat, size, sha):
        with self.lock:
            self.drop(path)
            self.files[path] = (stat.st_size, stat.st_mtime_ns, size, sha)
            self.sizes[size].add(path)

    def drop(self, path):
        with self.lock:
            if old := self.files.pop(path, None):
                self.sizes[old[2]].discard(path)

    def look(self, path, s, known=None):
        """One file: what it is, or the original that is packed in it."""
        if known and known[:2] == (s.st_size, s.st_mtime_ns):
            return self.put(path, s, known[2], known[3])
        if options.packed(path):
            if o := original(long(path)):
                self.put(path, s, *o)
        else:
            self.put(path, s, s.st_size, None)

    def scan(self, folders):
        known = {}
        with contextlib.suppress(OSError, ValueError), open(INDEX, encoding="utf-8", errors="surrogatepass") as f:
            for l in f:
                e = l.rstrip("\n").split("\t")
                if len(e) == 5:
                    known[e[0]] = (int(e[1]), int(e[2]), int(e[3]), e[4] or None)
        n = 0
        for top in folders:
            for folder, dirs, files in options.walk(top):
                dirs[:] = [d for d in dirs if d.lower() not in options.CACHE_NAMES and d != COMING]
                for f in files:
                    if self.stop:
                        return
                    p = os.path.join(folder, f)
                    with contextlib.suppress(OSError, UnicodeEncodeError):
                        p.encode()
                        self.look(p, os.stat(long(p)), known.get(p))
                    n += 1
                    if n % 500 == 0:
                        self.tell(n)
        self.ready.set()
        self.tell(n)
        self.save()

    def save(self):
        with self.lock:
            text = "".join(f"{p}\t{s}\t{t}\t{n}\t{h or ''}\n" for p, (s, t, n, h) in self.files.items() if "\n" not in p and "\t" not in p)
        with contextlib.suppress(OSError):
            options.write(INDEX, text, "surrogatepass")

    def find(self, size, sha, folder=None):
        """Where this original is, or None. What has changed since is looked at again; only files with the right size are ever read. `folder`: only directly in this one."""
        with self.lock:
            paths = sorted(self.sizes.get(size, ()))
        if folder:
            paths = [p for p in paths if system.same(os.path.dirname(p)) == system.same(folder)]
        for p in paths:
            try:
                s, e = os.stat(long(p)), self.files.get(p)
                if not e:
                    continue
                if e[:2] != (s.st_size, s.st_mtime_ns):
                    self.look(p, s)
                    e = self.files.get(p)
                    if not e or e[2] != size:
                        continue
                if e[3] is None:
                    self.put(p, s, size, digest(p, threading.Event()).hex())
                    e = self.files.get(p)
                if e and e[3] == sha:
                    return p
            except OSError:
                self.drop(p)
        return None


class Refused(Exception):
    """Said to the phone, in words for a person."""


class Server:
    """Listens as long as it is open. `tell(what, ...)` is called from its threads: the window puts that in a line and looks later."""
    def __init__(self, exe, values=None, phones=None, tell=lambda *a: None, host=None):
        v, p = settings()
        self.exe, self.values, self.phones, self.tell, self.lock = exe, values or v, p if phones is None else phones, tell, threading.RLock()
        self.context, self.print = identity()
        self.code, self.until, self.wrong = "", 0, 0
        self.links, self.open, self.coming, self.taken, self.stems, self.busy, self.told = set(), True, {}, set(), {}, {}, collections.OrderedDict()
        self.index = Index(lambda n: tell("looking", n))
        self.work, self.packing, self.halt = queue.Queue(), queue.Queue(), threading.Event()
        self.procs, self.packs, self.turn, self.promised = set(), 0, threading.Lock(), set()  # turn: one check at a time uses all threads
        self.socket = self.listen(host)
        self.tidy()
        self.port = self.socket.getsockname()[1]
        self.came, self.second = copies.Places(CAME), copies.Second(self)
        self.host, self.camera, self.camera_wrong = host, None, ""
        self.cameras()
        self.socket.settimeout(.2)  # closing it doesn't wake a thread that waits for it on every system
        self.door = threading.Thread(target=self.accept, daemon=True)
        self.door.start()
        for do in [self.index_all, self.pack_all] + [self.worker] * 3:
            threading.Thread(target=do, daemon=True).start()

    def listen(self, host):
        wanted = [self.values["port"], 0]
        for port in wanted:
            with contextlib.suppress(OSError):
                if host:
                    return socket.create_server((host, port))
                if socket.has_dualstack_ipv6():
                    with contextlib.suppress(OSError):
                        return socket.create_server(("", port), family=socket.AF_INET6, dualstack_ipv6=True)
                return socket.create_server(("", port))
        raise OSError("No other program can connect to this computer: its network is not available")

    def tidy(self):
        """What was never completed: a camera begins such a file again, and a phone goes on with it, unless it was given up long ago."""
        place = os.path.join(self.folder, COMING)
        with contextlib.suppress(OSError):
            for f in os.listdir(long(place)):
                p = long(os.path.join(place, f))
                most = 3600 if re.fullmatch(LENS + r"[0-9a-f]{32}\.part", f) else 30 * 86400 if re.fullmatch(r"[0-9a-f]{64}\.(part|fka)", f) else None
                if most and time.time() - os.path.getmtime(p) > most:
                    options.gone(p)
            os.rmdir(long(place))  # (only if it is empty)

    def close(self):
        self.open, self.index.stop = False, True
        self.halt.set()
        self.second.wake.set(), self.second.again.set()
        if self.camera:
            self.camera.close()
        self.door.join(2)
        with self.lock:
            links, procs = list(self.links), list(self.procs)
        for l in links:
            l.end()
        for p in procs:
            options.hush(p)
        for _ in range(3):
            self.work.put(None)
        self.packing.put(None)
        self.index.save()

    @property
    def folder(self):
        return self.values["folder"]

    def there(self):
        """Can files be put in the folder? It is made the first time, if what it is in exists."""
        f = self.folder
        if f and not os.path.isdir(long(f)) and os.path.isdir(long(os.path.dirname(f))):
            with contextlib.suppress(OSError):
                os.mkdir(long(f))
        return bool(f) and os.path.isdir(long(f))

    def change(self, **values):
        """Other settings, from now on."""
        with self.lock:
            again = any(values.get(k, self.values[k]) != self.values[k] for k in ("folder", "also"))
            if again:  # what is in the folder before can still be asked for
                with self.index.lock:
                    self.came.put(*((size, sha, p) for p, (_, _, size, sha) in self.index.files.items() if sha))
            self.values.update(values)
            self.keep()
        if "copy" in values:
            self.second.change()
        if {"camera", "camera_port", "camera_password"} & set(values):
            self.cameras()
        if again:
            self.index.stop = True
            self.index = Index(lambda n: self.tell("looking", n))
            threading.Thread(target=self.index_all, daemon=True).start()

    def cameras(self):
        """Listens for cameras too, or doesn't any more."""
        import camera
        old, self.camera, self.camera_wrong = self.camera, None, ""
        if old:
            old.close()
        if self.values["camera"]:
            if not self.values["camera_password"]:
                self.values["camera_password"] = camera.password()
                self.keep()
            try:
                self.camera = camera.Cameras(self, self.host)
            except (OSError, OverflowError) as e:
                self.camera_wrong = f"Port {self.values['camera_port']} can't be used, probably because another program uses it. ({getattr(e, 'strerror', None) or e})"

    # -- pairing
    def pair(self, name=None):
        """The text for the QR code. It works once, and for ten minutes."""
        self.code, self.until, self.wrong = secrets.token_urlsafe(16), time.monotonic() + WAIT, 0
        b64 = lambda b: base64.urlsafe_b64encode(b).decode().rstrip("=")
        host = socket.gethostname().split(".")[0]
        return "fotarka://pair?" + urllib.parse.urlencode(dict(v=VERSION, n=(name or host)[:40], a=",".join(addresses()), h=host + ".local", p=self.port, f=b64(self.print), c=self.code), safe=",")

    def admit(self, m):
        """The phone that says hello, if we know it or if it has the code."""
        ident, name = str(m.get("device", ""))[:64], clean(m.get("name", ""), "iPhone")[:60]
        with self.lock:
            if code := m.get("code"):
                good = self.code and time.monotonic() < self.until and hmac.compare_digest(str(code).encode(), self.code.encode())
                if not good:
                    self.wrong += 1
                    if self.wrong >= 10:
                        self.code = ""
                    raise Refused("This code is no longer valid. Show a new one on the computer, and scan that.")
                self.code = ""
                key = secrets.token_urlsafe(32)
                others, base = {system.loose(p["name"]) for p in self.phones if p["id"] != ident}, name
                for k in range(2, 1000):  # every iPhone is called "iPhone" as long as nobody gives it a name
                    if system.loose(name) not in others:
                        break
                    name = f"{base} {k}"
                self.phones[:] = [p for p in self.phones if p["id"] != ident] + [dict(id=ident, name=name, key=hashlib.sha256(key.encode()).hexdigest(), last=int(time.time()))]
                self.keep()
                self.tell("paired", name)
                return self.phones[-1], key
            h = hashlib.sha256(str(m.get("key", "")).encode()).hexdigest()
            for p in self.phones:
                if p["id"] == ident and hmac.compare_digest(p["key"], h):
                    p["last"] = int(time.time())
                    self.keep()
                    return p, None
        time.sleep(1)
        raise Refused("This computer doesn't know this device any more. Pair them again.")

    def keep(self):
        try:
            save(self.values, self.phones)
        except OSError as e:
            self.tell("problem", f"The list of phones can't be saved: {e.strerror or e}")

    def remove(self, ident):
        """This phone can't connect any more."""
        with self.lock:
            self.phones[:] = [p for p in self.phones if p["id"] != ident]
            self.keep()
            links = [l for l in self.links if l.phone and l.phone["id"] == ident]
        for l in links:
            l.end()

    # -- work that takes longer
    def accept(self):
        with self.socket:
            while self.open:
                try:
                    s, _ = self.socket.accept()
                except TimeoutError:
                    continue
                except OSError:
                    time.sleep(.2)
                    continue
                with self.lock:
                    if len(self.links) >= 16:
                        s.close()
                        continue
                    l = Link(self, s)
                    self.links.add(l)
                threading.Thread(target=l.run, daemon=True).start()

    def index_all(self):
        folders = []
        for f in [self.folder] + self.values["also"]:
            if f and not any(system.same(f) == system.same(g) for g in folders):
                folders.append(f)
        self.index.scan(folders)

    def worker(self):
        while job := self.work.get():
            link, n, do = job
            link.answer(n, self.said(do))

    def said(self, do):
        """What the phone hears about this."""
        try:
            return do()
        except Again as e:
            return dict(ok=False, why=str(e), again=True)
        except Refused as e:
            return dict(ok=False, why=str(e))
        except OSError as e:
            return dict(ok=False, why=f"The computer can't save it: {e.strerror or e}", stop=getattr(e, "errno", 0) == 28)
        except Exception as e:
            self.tell("problem", f"{type(e).__name__}: {e}")
            return dict(ok=False, why="The computer had an unexpected problem with this file.")

    def fka(self, *args):
        """Runs the engine, and gives its lines. Closing its input stops it."""
        if self.halt.is_set():
            raise Refused("The computer stopped receiving.")
        p = subprocess.Popen([self.exe, args[0], "--lines", "--low", *args[1:]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                             encoding="utf-8", errors="replace", creationflags=HIDE)
        with self.lock:
            self.procs.add(p)
        try:
            return [l.rstrip("\n").split("\t") for l in p.stdout if not l.startswith("part\t")]
        finally:
            with self.lock:
                self.procs.discard(p)
            options.hush(p)
            p.wait()

    # -- names
    def spot(self, phone, m):
        """The folder for a file: the one that the phone chose, or one for this phone and for its date."""
        try:
            t = time.localtime(max(0, min(float(m.get("date") or 0), 32503680000)) or time.time())
        except (OSError, OverflowError, ValueError, TypeError):
            t = time.localtime()
        if m["in"]:
            return m["in"]
        how = self.values["sort"]
        return os.path.join(m["top"], clean(phone["name"], "iPhone"), *([time.strftime("%Y-%m", t)] if how in ("month", "day") else []), *([time.strftime("%Y-%m-%d", t)] if how == "day" else []))

    def name(self, phone, m):
        """A name that is free, and is ours from now on. If it needs a number, the other files of the same photo get the same one. None: exactly this file has this name already."""
        folder, name, group = self.spot(phone, m), clean(m["name"]), (phone["id"], str(m.get("group") or ""))
        stem, end = os.path.splitext(name)
        with self.lock:
            first = self.stems.get(group) if group[1] else None
            for t in ([first] if first else []) + [""] + [f" ({k})" for k in range(2, 100000)]:
                p = os.path.join(folder, stem + t + end)
                if system.loose(p) in self.taken:
                    continue
                there = next((q for q in (p, *(p + e for e in options.PACKED)) if os.path.lexists(long(q))), None)
                if there:
                    with contextlib.suppress(OSError):
                        self.index.look(there, os.stat(long(there)), self.index.files.get(there))
                        e = self.index.files.get(there)
                        if e and e[2] == m["size"]:
                            if e[3] is None:
                                self.index.put(there, os.stat(long(there)), m["size"], digest(there, self.halt).hex())
                            if self.index.files[there][3] == m["sha"]:
                                self.stems[group] = t
                                return None, there
                    continue
                self.taken.add(system.loose(p))
                if group[1]:
                    self.stems[group] = t
                    if len(self.stems) > 50000:
                        self.stems.pop(next(iter(self.stems)))
                return p, None
        raise Refused("There is no free name for this file.")

    # -- folders that the phone chooses in the main one
    def inside(self, into):
        """The full path of such a folder. `into`: the names that lead to it. It has to be there, and it can't be anywhere else."""
        if not isinstance(into, list) or len(into) > 40 or not all(isinstance(x, str) for x in into):
            raise Refused("The computer doesn't understand this folder.")
        if not self.there():
            raise Refused("The folder for received files can't be reached on the computer.")
        path = self.folder
        for x in into:
            path = os.path.join(path, x)
            if not allowed(x) or os.path.islink(long(path)) or os.path.isjunction(long(path)):
                raise Refused("The computer can't save in this folder.")
        if not os.path.isdir(long(path)):
            raise Refused(f"The folder \"{' / '.join(into)}\" isn't in \"{self.root()}\" on the computer. Choose another one.")
        return path

    def root(self):
        """What the main folder is called."""
        return re.split(r"[\\/]" if WINDOWS else "/", self.folder.rstrip("\\/"))[-1] or self.folder

    def folders(self, into):
        """What a phone sees of the main folder: only the names of the folders in it."""
        names, room = [], WORDS - 50000
        with os.scandir(long(self.inside(into))) as d:
            for e in d:
                with contextlib.suppress(OSError):
                    if e.is_dir(follow_symlinks=False) and not e.is_junction() and allowed(e.name) and not e.name.startswith(".") and not (WINDOWS and e.stat(follow_symlinks=False).st_file_attributes & 6):
                        names.append(e.name)
        names.sort(key=lambda n: [(0, int(x), "") if x.isdecimal() else (1, 0, x) for x in re.split(r"(\d+)", n.lower())])
        out = []
        for n in names:
            room -= len(json.dumps(n)) + 2
            if room < 0 or len(out) == 5000:
                break
            out.append(n)
        return dict(ok=True, root=self.root(), names=out, more=len(out) < len(names))

    def make(self, into, name):
        """A new folder there. If there is one with this name already, it is that one."""
        top, n = self.inside(into), clean(name, "")
        if not n or not allowed(n):
            raise Refused("A folder can't have this name.")
        with os.scandir(long(top)) as d:
            there = next((e for e in d if system.loose(e.name) == system.loose(n)), None)
        if there and not (there.is_dir(follow_symlinks=False) and not there.is_junction()):
            raise Refused(f"There is a file called \"{there.name}\" already.")
        if not there:
            os.mkdir(long(os.path.join(top, n)))
        return dict(ok=True, name=there.name if there else n, there=bool(there))

    def put(self, phone, m):
        """A file that is on this computer already also gets a place in the folder that the phone chose, without being sent. have=False: it has to be sent."""
        size, sha = m.get("size"), str(m.get("sha", ""))
        if type(size) is not int or not re.fullmatch("[0-9a-f]{64}", sha) or not m.get("name"):
            raise Refused("The computer doesn't understand this file.")
        self.ready()
        m = dict(m, size=size, sha=sha, top=self.folder)
        m["in"] = self.inside(m.get("into"))
        for _ in range(3):  # the one that is here may just be getting packed
            if p := self.index.find(size, sha, m["in"]):
                self.tell("file", phone["name"], p, size, 0, "have")
                return dict(ok=True, have=True, name=os.path.basename(p))
            p = self.index.find(size, sha)
            if not p:
                break
            to, there = self.name(phone, m)
            if there:
                self.tell("file", phone["name"], there, size, 0, "have")
                return dict(ok=True, have=True, name=os.path.basename(there))
            done = to + (os.path.splitext(p)[1] if options.packed(p) else "")
            pack, good = self.values["keep"] == "fka" and not options.packed(done), False
            try:
                self.promise(done, pack)
                h = backup.copy(p, done, self.halt, top=self.folder)[2]
                if (original(long(done)) if options.packed(p) else (size, h)) != (size, sha):  # it isn't what it was any more
                    options.gone(long(done))
                    self.index.drop(p)
                    continue
                self.stored(done, size, sha)
                good = True
            except backup.Stopped:
                raise Refused("The computer stopped receiving.") from None
            except FileNotFoundError:
                continue
            finally:
                self.free(to)
                if not good:
                    self.forget(done) if pack else self.second.never(done)
            self.tell("file", phone["name"], done, size, 0, "put")
            self.later(done) if pack else self.second.add(done)
            return dict(ok=True, have=True, name=os.path.basename(done))
        return dict(ok=True, have=False)

    def ready(self):
        """Waits until it is known what is here."""
        while not self.index.ready.wait(1):
            if self.halt.is_set():
                raise Refused("The computer stopped receiving.")

    def stored(self, path, size, sha):
        self.index.put(path, os.stat(long(path)), size, sha)
        self.came.put((size, sha, path))

    def free(self, path):
        with self.lock:
            self.taken.discard(system.loose(path))

    # -- a file
    def begin(self, phone, m, over=lambda: False, link=None):
        """What the phone wants to send: {name, group, date, size, sha: of the original, packed, bytes, sum: of what is sent}."""
        sha, total, size, packed = str(m.get("sha", "")), m.get("bytes"), m.get("size"), bool(m.get("packed"))
        whole = str(m.get("sum", "")) if packed else sha
        if not all(re.fullmatch("[0-9a-f]{64}", h) for h in (sha, whole)) or not all(type(n) is int and 0 <= n < 1 << 42 for n in (total, size)) or not packed and total != size or not m.get("name"):
            raise Refused("The computer doesn't understand this file.")
        if not self.there():
            raise Refused("The folder for received files can't be reached on the computer.")
        m = dict(m, top=self.folder)  # (also when another folder is chosen while it arrives)
        m["in"] = self.inside(m["into"]) if m.get("into") is not None else None
        place = os.path.join(m["top"], COMING)
        part = os.path.join(place, whole + (".fka" if packed else ".part"))
        with self.lock:
            job = self.told.get(part)
        if job and job.phone == phone["id"] and job.link is not link and not job.link.sock.clean and self.index.find(size, sha):
            return Waiting(m, job)  # everything had come, but the connection was lost before the phone heard of it
        mine = False
        for _ in range(100):  # an old connection of this phone may just be ending
            with self.lock:
                job = self.busy.get(part)
                if mine := not job:
                    self.busy[part] = Job(phone["id"], link)
                    break
                if job.ending or job.phone != phone["id"]:
                    return Waiting(m, job)
            if over():
                break
            time.sleep(.05)
        if not mine:
            raise Refused("This file is being received already.")
        try:
            backup.make(m["top"], place)  # after this file counts as busy: `leave` keeps the folder then
            c = Coming(phone, dict(m, sha=sha, size=size, bytes=total, packed=packed, sum=whole), part, self.halt)
            if shutil.disk_usage(long(place)).free < total - c.at + (size if packed and self.values["keep"] == "plain" else 0) + (200 << 20):
                c.close()
                raise OSError(28, "There is not enough space on the computer")
            return c
        except BaseException:
            self.leave(part)
            raise

    def leave(self, part, out=None):
        """This file isn't coming any more: it is complete, or its phone is gone. `out`: how it ended."""
        if part is None:  # (see Waiting)
            return
        with self.lock:
            if job := self.busy.pop(part, None):
                job.out = out or dict(ok=False, why="Another device has stopped sending this file.")
                if job.out["ok"] and job.link:
                    self.told[part] = job
                    while len(self.told) > 200:
                        self.told.popitem(False)
                job.done.set()
            if not self.busy:
                with contextlib.suppress(OSError):
                    os.rmdir(long(os.path.dirname(part)))  # only if it is empty

    def finish(self, c):
        """Everything of a file has arrived."""
        out = None
        try:
            out = self.said(lambda: self.store(c))
        finally:
            c.close()
            self.leave(c.part, out)
        return out

    def store(self, c):
        """Checks it, and gives it its name. Only then the phone hears that it is safe."""
        m, done = c.m, None
        if c.finish() != m["sum"]:
            options.gone(long(c.part))
            raise Refused("What arrived is not what the phone sent. It has to be sent again.")
        to, there = self.name(c.phone, m)
        if there:
            options.gone(long(c.part))
            self.tell("file", c.phone["name"], there, m["size"], m["bytes"], "have")
            return dict(ok=True, have=True, name=os.path.basename(there))
        fka = self.values["keep"] == "fka"
        pack, end = fka and not m["packed"], to + (options.PACKED[0] if fka and m["packed"] else "")
        try:
            backup.make(m["top"], os.path.dirname(to))
            self.promise(end, pack)
            done = self.store_packed(c, to, fka) if m["packed"] else self.store_plain(c, to)
        finally:
            self.free(to)
            if not done:
                self.forget(end) if pack else self.second.never(end)
        self.later(done) if pack else self.second.add(done)  # what gets packed is copied after that
        self.tell("file", c.phone["name"], done, m["size"], m["bytes"], "new")
        return dict(ok=True, name=os.path.basename(done))

    def dated(self, path, m):
        with contextlib.suppress(OSError, ValueError, TypeError, OverflowError):
            if (t := float(m.get("date") or 0)) > 0:
                os.utime(long(path), (t, t))

    def store_plain(self, c, to):
        m = c.m
        if digests(c.part) != m["sha"]:  # from the disk itself
            options.gone(long(c.part))
            raise Refused("The disk of the computer returned different data. Check this disk.")
        self.dated(c.part, m)
        system.rename_new(long(c.part), long(to))
        self.stored(to, m["size"], m["sha"])
        return to

    def store_packed(self, c, to, fka):
        """Packed on the phone. It is restored here completely, and must be what the phone had."""
        m = c.m
        if original(long(c.part)) != (m["size"], m["sha"]):
            options.gone(long(c.part))
            return self.again("The packed file is not complete.")
        if not fka:
            out = tempfile.mkdtemp(prefix="unpacked ", dir=long(os.path.dirname(c.part)))
            try:
                with self.turn:
                    r = self.fka("unpack", "-o", out, c.part)
                if self.halt.is_set():
                    raise Refused("The computer stopped receiving.")
                back = os.path.join(out, os.path.basename(c.part)[:-4])
                if not any(e[0] == "ok" for e in r) or not os.path.isfile(back) or digests(back) != m["sha"]:
                    options.gone(long(c.part))
                    return self.again("The packed file could not be restored exactly.")
                self.dated(back, m)
                system.rename_new(back, long(to))
            finally:
                shutil.rmtree(out, ignore_errors=True)
            options.gone(long(c.part))
        else:
            to += options.PACKED[0]
            with self.turn:
                r = self.fka("check", c.part)
            if self.halt.is_set():
                raise Refused("The computer stopped receiving.")
            if not any(e[0] == "ok" for e in r):
                options.gone(long(c.part))
                return self.again("The packed file could not be restored exactly.")
            self.dated(c.part, m)
            system.rename_new(long(c.part), long(to))
            self.record(to, m["size"])
        self.stored(to, m["size"], m["sha"])
        return to

    def again(self, why):
        self.tell("problem", f"{why} The phone sends the original instead.")
        raise Again(why)

    def record(self, packed, size):
        """For the statistics. (The engine itself does this for what it packs here.)"""
        import tools
        with contextlib.suppress(OSError):
            tools.append(tools.HISTORY, f"{int(time.time())}\t{size}\t{os.path.getsize(long(packed))}\t0\t\t{options.plain(packed)}\n".encode("utf-8", "replace"))

    # -- packing what came as it was. The phone doesn't wait for this: its file is safe already.
    def promise(self, path, pack):
        """A file gets this name in a moment. What has to be done with it then is written down first: it isn't forgotten if everything ends right after that."""
        if not pack:
            return self.second.promise(path)
        with contextlib.suppress(OSError), options.alone("phone todo"), open(TODO, "a", encoding="utf-8", errors="surrogatepass") as f:
            self.promised.add(path)
            f.write(path + "\n")
            f.flush()
            os.fsync(f.fileno())

    def later(self, path):
        """It was promised before."""
        with self.lock:
            self.packs += 1
        self.packing.put(path)

    def pack_all(self):
        """One after the other. A file that came as it was is only removed when its packed version was restored and is the same."""
        with contextlib.suppress(OSError), options.alone("phone todo"):
            with open(TODO, encoding="utf-8", errors="surrogatepass") as f:
                old = [l.rstrip("\n") for l in f]
            new = [p for p in old if p in self.promised]  # it has come since the program was opened
            old = [p for p in dict.fromkeys(old) if p and p not in self.promised]
            done = [p for p in old if not os.path.isfile(long(p))]  # packed, but maybe not on the list for the second folder yet
            self.second.add(*(p + options.PACKED[0] for p in done if os.path.isfile(long(p + options.PACKED[0]))))
            options.write(TODO, "".join(p + "\n" for p in new + [p for p in old if p not in done]), "surrogatepass")
            for p in old:
                if p not in done:
                    self.later(p)
        while path := self.packing.get():
            now = path
            try:
                for again in (True, True, False):
                    while copies.within(path, self.folder) and not os.path.isdir(long(self.folder)):  # its drive is away for a moment
                        if self.halt.wait(2):
                            raise Refused("")
                    try:
                        now = self.pack(path) or path
                        break
                    except OSError:  # maybe just because of that
                        if not again:
                            raise
                        if self.halt.wait(2):
                            raise Refused("") from None
            except Refused:
                return  # it stays on the list
            except Exception as e:
                self.tell("problem", f"{os.path.basename(path)} stays as it is: {getattr(e, 'strerror', None) or e}")
            self.second.add(now)  # first: it is always on one of the two lists
            with self.lock:
                self.packs -= 1
            self.forget(path)
            self.tell("packed", self.packs)

    def forget(self, path):
        self.promised.discard(path)
        with contextlib.suppress(OSError), options.alone("phone todo"):
            with open(TODO, encoding="utf-8", errors="surrogatepass") as f:
                rest = [l for l in f if l.rstrip("\n") != path]
            options.write(TODO, "".join(rest), "surrogatepass") if rest else os.unlink(TODO)

    def pack(self, path):
        was, known = os.stat(long(path)), self.index.files.get(path)
        v = options.load(os.path.join(os.path.dirname(self.exe), "fotarka-open.exe"))
        new = path + options.PACKED[0]
        if os.path.isfile(long(new)) and self.right(new, was.st_size, digests(path)):  # everything ended last time just before the original was removed
            r = [("ok",)]
        else:
            r = self.fka("pack", *options.pack_choices(v), "--threads", str(options.count(v["threads"])), path)
        if self.halt.is_set() and not any(e[0] in ("ok", "keep") for e in r):
            raise Refused("")
        if not any(e[0] == "ok" for e in r):
            for e in r:
                if e[0] == "fail":
                    raise OSError(e[2])
            return
        sha = known[3] if known and known[:2] == (was.st_size, was.st_mtime_ns) and known[3] else digests(path)
        now = os.stat(long(path))
        if (now.st_size, now.st_mtime_ns) != (was.st_size, was.st_mtime_ns) or original(long(new)) != (was.st_size, sha):
            return  # somebody is working on it: both stay
        self.stored(new, was.st_size, sha)
        os.unlink(long(path))
        self.index.drop(path)
        self.tell("smaller", path, was.st_size, os.path.getsize(long(new)))
        return new

    def right(self, path, size, sha):
        """Is this file, or what is packed in it, exactly this original? All of it is read from the disk again, and restored if it is packed."""
        if not options.packed(path):
            return os.path.getsize(long(path)) == size and digests(path) == sha
        with self.turn:
            return original(long(path)) == (size, sha) and any(e[0] == "ok" for e in self.fka("check", path))

    def sure(self, m):
        """The phone wants to delete its own file. Reads everything again from the disk, here and, if that is wanted, in the second folder."""
        size, sha = m["size"], m["sha"]
        for _ in range(2):  # it may just be getting packed
            p = self.index.find(size, sha) or self.came.get(size, sha)
            try:
                if p and self.right(p, size, sha):
                    if self.values["both"] and self.values["copy"]:
                        if why := self.second.sure(p, size, sha):
                            return dict(ok=False, why=why)
                    return dict(ok=True, name=os.path.basename(p))
            except OSError:
                pass
            if p:
                self.index.drop(p)
        return dict(ok=False, why="The computer doesn't have this file any more, or can't read it.")


class Again(Refused):
    """What the phone packed is no good. The original has to come."""


class Job:
    """What is known of a file that is arriving, for others who want to send the same one."""
    def __init__(self, phone, link):
        self.phone, self.link, self.ending, self.done, self.out = phone, link, False, threading.Event(), None


class Waiting:
    """A file that needn't be sent, because it is arriving already: from another device, or it was complete when the connection was lost."""
    part = None

    def __init__(self, m, job):
        self.m, self.job, self.at = m, job, m["bytes"]

    def add(self, at, data):
        raise Refused("This part doesn't fit.")

    def close(self):
        pass


class Coming:
    """A file that is arriving. What came before the connection was lost is read again, and it goes on from there."""
    def __init__(self, phone, m, part, halt):
        self.phone, self.m, self.part, self.sum, self.at, self.last = phone, m, part, hashlib.sha256(), 0, time.monotonic()
        self.file = open(long(part), "r+b" if os.path.exists(long(part)) else "x+b")
        while b := self.file.read(4 << 20):
            if halt.is_set():
                break
            self.sum.update(b)
            self.at += len(b)
        if self.at > m["bytes"]:
            self.file.seek(0), self.file.truncate()
            self.sum, self.at = hashlib.sha256(), 0

    def add(self, at, data):
        if at != self.at or at + len(data) > self.m["bytes"]:
            raise Refused("This part doesn't fit.")
        self.file.write(data)
        self.sum.update(data)
        self.at += len(data)

    def finish(self):
        """Makes sure that it is on the disk. The checksum of what came."""
        if self.at != self.m["bytes"]:
            raise Refused("A part of this file is missing.")
        self.file.flush()
        os.fsync(self.file.fileno())
        self.file.close()
        return self.sum.hexdigest()

    def close(self):
        with contextlib.suppress(OSError):
            self.file.close()


def networks():
    """What Windows thinks of the networks that this computer is connected to: [(name, is it private?)]."""
    from ctypes import POINTER, byref, c_int, c_ulong, c_void_p, c_wchar_p
    guid = lambda s: (ctypes.c_char * 16).from_buffer_copy(uuid.UUID(s).bytes_le)

    def call(p, n, *a, result=ctypes.HRESULT):  # the function with this number of a COM object
        table = ctypes.cast(ctypes.cast(p, POINTER(c_void_p))[0], POINTER(c_void_p))
        return ctypes.WINFUNCTYPE(result, c_void_p, *(c_int if type(x) is int else c_void_p for x in a))(table[n])(p, *a)
    ole, out = ctypes.OleDLL("ole32"), []
    begun = ctypes.windll.ole32.CoInitializeEx(None, 2) in (0, 1)
    try:
        manager, every = c_void_p(), c_void_p()
        ole.CoCreateInstance(guid("DCB00C01-570F-4A9B-8D69-199FDBA5723B"), None, 23, guid("DCB00000-570F-4A9B-8D69-199FDBA5723B"), byref(manager))
        try:
            call(manager, 7, 1, byref(every))
            while True:
                net, n, name, kind = c_void_p(), c_ulong(), c_void_p(), c_int()
                call(every, 8, 1, byref(net), byref(n))
                if not n.value:
                    break
                call(net, 7, byref(name)), call(net, 18, byref(kind))
                out.append((ctypes.cast(name, c_wchar_p).value or "", kind.value != 0))
                ctypes.windll.oleaut32.SysFreeString(name)
                call(net, 2, result=c_ulong)
        finally:
            for p in (every, manager):
                if p:
                    call(p, 2, result=c_ulong)
    finally:
        if begun:
            ctypes.windll.ole32.CoUninitialize()
    return out


def blocked(program):
    """Has Windows's firewall a rule against this program? That happens when its question is answered with Cancel. Only reads."""
    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules") as k:
        for n in range(winreg.QueryInfoKey(k)[1]):
            rule = str(winreg.EnumValue(k, n)[1]).lower().split("|")
            if {"action=block", "active=true", "dir=in", "app=" + program.lower()} <= set(rule) and "protocol=17" not in rule:
                return True
    return False


def obstacles(program):
    """Why a phone may not get through to this computer, as (what it is, name of the network)."""
    if not WINDOWS:
        return None
    with contextlib.suppress(Exception):
        if blocked(program):
            return "blocked", ""
    with contextlib.suppress(Exception):
        all_ = networks()
        if all_ and not any(private for _, private in all_):
            return "public", all_[0][0]
    return None


class Secure:
    """An encrypted connection that can be read and written at the same time. (Python's own, ssl.SSLSocket, sometimes fails when two threads do that.)
    The encryption only works in memory here, by one thread at a time, and the bytes go through the plain socket."""
    def __init__(self, raw, context, server):
        self.raw, self.came, self.goes, self.turn, self.sending = raw, ssl.MemoryBIO(), ssl.MemoryBIO(), threading.Lock(), threading.Lock()
        self.tls, self.over = context.wrap_bio(self.came, self.goes, server_side=server), False
        self.clean = self.sudden = False  # did the other side end it properly? Or did it just end?
        while True:
            try:
                self.tls.do_handshake()
                return self.flush()
            except ssl.SSLWantReadError:
                self.flush()
                self.more()

    def flush(self):
        with self.sending:
            with self.turn:
                b = self.goes.read()
            if b:
                self.raw.sendall(b)

    def more(self):
        if WINDOWS:  # a connection that is ended by another thread doesn't wake this one there
            until = time.monotonic() + self.raw.gettimeout()
            while not select.select([self.raw], [], [], .25)[0]:
                if self.over or time.monotonic() > until:
                    raise ConnectionError
        b = self.raw.recv(1 << 18)
        if not b:
            self.sudden = True
            raise ConnectionError
        with self.turn:
            self.came.write(b)

    def recv_into(self, room):
        while True:
            try:
                with self.turn:
                    n = self.tls.read(len(room), room)
                    self.clean = not n
                    return n
            except ssl.SSLWantReadError:
                if self.goes.pending:
                    self.flush()
                self.more()
            except ssl.SSLZeroReturnError:
                self.clean = True
                return 0

    def sendall(self, b):
        b, at = memoryview(b), 0
        with self.sending:
            while at < len(b):
                with self.turn:
                    for _ in range(16):
                        at += self.tls.write(b[at:at + 16384])
                        if at >= len(b):
                            break
                    out = self.goes.read()
                self.raw.sendall(out)


class Link:
    """One connection of a phone."""
    def __init__(self, server, sock):
        self.server, self.raw, self.sock, self.phone, self.files, self.count = server, sock, None, None, {}, 0

    def end(self):
        """Also from another thread. It isn't closed here: its own thread could go on waiting then, for the next connection that gets the same number."""
        if self.sock:
            self.sock.over = True
        with contextlib.suppress(OSError):
            self.raw.shutdown(socket.SHUT_RDWR)

    def exactly(self, n):
        b = bytearray(n)
        v, at = memoryview(b), 0
        while at < n:
            k = self.sock.recv_into(v[at:])
            if not k:
                raise ConnectionError
            at += k
        return b

    def read(self):
        a, b = struct.unpack(">II", self.exactly(8))
        if a > (WORDS if self.phone else 4096) or b > (DATA if self.phone else 0):
            raise ConnectionError
        m = json.loads(self.exactly(a))
        if not isinstance(m, dict):
            raise ValueError
        return m, self.exactly(b)

    def answer(self, n, m):
        b = json.dumps(dict(m, n=n)).encode()
        try:
            self.sock.sendall(struct.pack(">II", len(b), 0) + b)
        except (OSError, ValueError):
            self.end()  # the phone connects again and asks once more, instead of waiting for this answer

    def run(self):
        s = self.server
        try:
            self.raw.settimeout(15)
            self.raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.sock = Secure(self.raw, s.context, True)
            m, _ = self.read()
            if m.get("do") != "hello":
                return
            if m.get("version") != VERSION:
                return self.answer(m.get("n"), dict(ok=False, why="Fotarka on the computer and on this device don't have the same version. Update the older one."))
            try:
                self.phone, key = s.admit(m)
            except Refused as e:
                return self.answer(m.get("n"), dict(ok=False, why=str(e), unknown=not m.get("code")))
            with s.lock:  # a phone that comes back: its old connection may not know yet that it is dead
                old = [l for l in s.links if l is not self and l.phone and l.phone["id"] == self.phone["id"]]
            for l in old:
                l.end()
            self.answer(m.get("n"), dict(ok=True, computer=socket.gethostname().split(".")[0], version=VERSION, addresses=addresses(), **self.state(), **(dict(key=key) if key else {})))
            s.tell("connected", self.phone["name"])
            self.raw.settimeout(120)  # the phone says something at least every 30 seconds
            if WINDOWS:
                ctypes.windll.kernel32.SetThreadExecutionState(0x80000001)  # the computer doesn't sleep while this thread lives
                self.serve()
            else:
                with desktop.awake("Files are coming from a phone"):
                    self.serve()
        except (OSError, ValueError, KeyError, TypeError, ArithmeticError, struct.error, RecursionError):
            pass
        finally:
            self.end()
            self.raw.close()
            with s.lock:
                s.links.discard(self)
            if self.phone:
                s.tell("gone", self.phone["name"])

    def serve(self):
        try:
            while self.server.open:
                self.do(*self.read())
        finally:  # at once: this phone may be back already, and wants to go on with these files
            for c in self.files.values():
                c.close()
                self.server.leave(c.part)
            self.files.clear()

    def state(self):
        v = self.server.values
        try:
            free = shutil.disk_usage(long(self.server.folder)).free if self.server.there() else 0
        except OSError:
            free = 0
        s = self.server
        return dict(ready=bool(free), free=free, keep=v["keep"], looking=not s.index.ready.is_set(), packing=s.packs, can=CAN, root=s.root(), sort=v["sort"],
                    copy=v["copy"], both=bool(v["both"] and v["copy"]), copies=len(s.second.todo))

    def do(self, m, data):
        s, n, what = self.server, m.get("n"), m.get("do")
        later = lambda do: s.work.put((self, n, do))
        try:
            if what == "data":
                c = self.files[m["id"]]
                c.add(m["at"], data)
                s.tell("bytes", len(data))
                self.answer(n, dict(ok=True, at=c.at))
            elif what == "begin":
                c = s.begin(self.phone, m, lambda: self.sock.over, self)
                self.count += 1
                self.files[self.count] = c
                s.tell("coming", self.phone["name"], str(m["name"]), c.m["size"])
                self.answer(n, dict(ok=True, id=self.count, at=c.at))
            elif what == "end":
                c = self.files.pop(m["id"])
                if isinstance(c, Waiting):
                    threading.Thread(target=self.wait, args=(n, c), daemon=True).start()
                else:
                    with s.lock:
                        s.busy[c.part].ending = True
                    later(lambda: s.finish(c))
            elif what == "drop":  # the phone gives it up; what has come stays for the next time
                if c := self.files.pop(m.get("id"), None):
                    c.close()
                    s.leave(c.part)
                self.answer(n, dict(ok=True))
            elif what == "have":
                wanted = [(int(f["size"]), str(f["sha"])) for f in m["files"][:2000]]
                later(lambda: self.have(wanted))
            elif what == "sure":
                f = dict(size=int(m["size"]), sha=str(m["sha"]))
                later(lambda: s.sure(f))
            elif what == "folders":
                later(lambda: s.folders(m.get("into", [])))
            elif what == "make":
                later(lambda: s.make(m.get("into", []), m.get("name", "")))
            elif what == "put":
                later(lambda: s.put(self.phone, m))
            elif what == "state":
                self.answer(n, dict(ok=True, **self.state()))
            else:
                self.answer(n, dict(ok=False, why="Fotarka on the computer doesn't know this yet. Update it."))
        except Refused as e:
            self.answer(n, dict(ok=False, why=str(e)))
        except OSError as e:
            self.answer(n, dict(ok=False, why=f"The computer can't save it: {e.strerror or e}", stop=e.errno == 28))

    def wait(self, n, c):
        job = c.job
        while not job.done.wait(.5):
            if self.sock.over or self.server.halt.is_set():
                return
        out = job.out
        if out["ok"] and c.m.get("into") is not None and job.phone != self.phone["id"]:  # the other device may have sent it to another folder
            out = self.server.said(lambda: self.server.put(self.phone, c.m))
            if out["ok"] and not out["have"]:
                out = dict(ok=False, why="It has to be sent again.")
        self.answer(n, dict(out, have=True) if out["ok"] and (job.link is self or job.phone != self.phone["id"]) else out)

    def have(self, wanted):
        self.server.ready()
        return dict(ok=True, have=[bool(self.server.index.find(*w)) for w in wanted])
