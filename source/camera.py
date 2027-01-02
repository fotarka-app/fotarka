"""Receiving from a camera: many can send each photo over Wi-Fi as soon as it is taken, with FTP. Nothing here needs a window.

This is the part of FTP (RFC 959, 2428 and 4217) that a camera needs to send, and nothing else: nobody can read, change or delete anything through it, and nobody sees what is here.
Every photo goes the same way as those of a phone: it gets its name when it is complete and was read again from the disk, and only then the camera hears that it has arrived.
FTP has no checksum, and a camera that is switched off in the middle looks as if the file had ended. So the file itself is asked whether its end is there."""
import contextlib, hashlib, hmac, ipaddress, math, os, re, secrets, select, shutil, socket, ssl, struct, threading, time, uuid
import backup, options, phone, system
from backup import digest, long
from system import WINDOWS
if not WINDOWS:
    from system import desktop

KEY = os.path.join(options.FOLDER, "camera_key.pem")
USER = "fotarka"
PORT = 2121
LETTERS = "abcdefghkmnpqrstuvwxyz23456789"  # without those that look alike: the password is typed on the camera


def password():
    return "".join(secrets.choice(LETTERS) for _ in range(8))


# -- what a file says about itself
class Short(Exception):
    """Something should be there, but the file ends before."""


class Facts:
    """When a photo was taken, with which camera, and whether the file is complete. `known`: a kind of file whose end can be checked."""
    def __init__(self, path):
        self.when, self.model, self.whole, self.known = None, "", True, True
        with open(long(path), "rb") as f:
            self.f, self.size = f, os.fstat(f.fileno()).st_size
            try:
                head = self.at(0, min(16, self.size))
                if head[:2] == b"\xff\xd8":
                    self.jpeg()
                elif head[:4] in (b"II*\0", b"MM\0*"):
                    self.tiff(0)
                elif head[4:8] == b"ftyp":
                    self.boxes()
                else:
                    self.known = False
            except Short:
                self.whole = False
            except (struct.error, ValueError, OverflowError, RecursionError):  # not as it should be, but that isn't what was asked
                self.known = False

    def at(self, pos, n):
        if pos < 0 or n > 1 << 24:
            raise ValueError
        if pos + n > self.size:
            raise Short
        self.f.seek(pos)
        return self.f.read(n)

    def boxes(self):
        pos = 0
        while pos < self.size:
            n, kind = struct.unpack(">I4s", self.at(pos, 8))
            if n == 1:
                n = struct.unpack(">Q", self.at(pos + 8, 8))[0]
            if n == 0:
                return
            if n < 8:
                raise ValueError
            pos += n
        if pos > self.size:
            raise Short

    def jpeg(self):
        pos, ends = 2, 0
        while True:
            mark, kind = self.at(pos, 2)
            if mark != 255:
                raise ValueError
            if kind == 255:
                pos += 1
                continue
            n = struct.unpack(">H", self.at(pos + 2, 2))[0]
            if kind == 0xDA:
                break
            body = pos + 4
            if kind == 0xE1 and n > 8 and self.at(body, 6) == b"Exif\0\0":
                with contextlib.suppress(Short, ValueError, struct.error):
                    self.tiff(body + 6, False)
            elif kind == 0xE2 and n > 6 and self.at(body, 4) == b"MPF\0":  # several pictures in one file: where the last one ends
                with contextlib.suppress(Short, ValueError, struct.error):
                    ends = self.several(body + 4)
            pos += 2 + n
        if ends > self.size:
            raise Short
        end, pos = self.size, pos + 2 + n
        tail = b""
        while end > pos:  # the end of the picture: somewhere near the end of the file
            start = max(pos, end - (1 << 20))
            part = self.at(start, end - start) + tail[:1]
            if b"\xff\xd9" in part:
                return
            tail, end = part, start
        raise Short

    def several(self, base):
        order = "<" if self.at(base, 2) == b"II" else ">"
        first = struct.unpack(order + "I", self.at(base + 4, 4))[0]
        for tag, kind, n, value, _ in self.table(base, base + first, order)[0]:
            if tag == 0xB002:
                at = base + struct.unpack(order + "I", value)[0]
                return max((base + o if o else 0) + s for s, o in (struct.unpack(order + "4xII4x", self.at(at + 16 * k, 16)) for k in range(min(n // 16, 50))))
        return 0

    def table(self, base, pos, order):
        n = struct.unpack(order + "H", self.at(pos, 2))[0]
        b = self.at(pos + 2, 12 * n + 4)
        return [(*struct.unpack(order + "HHI", b[12 * k:12 * k + 8]), b[12 * k + 8:12 * k + 12], pos + 2 + 12 * k + 8) for k in range(n)], struct.unpack(order + "I", b[-4:])[0]

    def tiff(self, base, strips=True):
        """All tables of it. `strips`: does the file end where the pictures in it say?"""
        order = "<" if self.at(base, 2) == b"II" else ">"
        todo, seen = [struct.unpack(order + "I", self.at(base + 4, 4))[0]], set()
        while todo and len(seen) < 60:
            pos = todo.pop(0)
            if not pos or pos in seen:
                continue
            seen.add(pos)
            all, after = self.table(base, base + pos, order)
            todo.append(after)
            got = {}
            for tag, kind, n, value, at in all:
                each = {2: 1, 3: 2, 4: 4, 13: 4}.get(kind)
                if not each or tag not in ((0x110, 0x9003, 0x132) if kind == 2 else (0x8769, 0x14A, 0x111, 0x117, 0x144, 0x145, 0x201, 0x202)):
                    continue
                if n * each > 4:
                    value = self.at(base + struct.unpack(order + "I", value)[0], n * each)
                got[tag] = value[:n].split(b"\0")[0].decode("latin-1").strip() if kind == 2 else struct.unpack(order + str(n) + "HI"[each == 4], value[:n * each])
            self.model = self.model or str(got.get(0x110, ""))
            for tag in (0x9003, 0x132):
                if (t := got.get(tag)) and (tag == 0x9003 or self.when is None):
                    with contextlib.suppress(ValueError, OverflowError):
                        self.when = time.mktime(time.strptime(t[:19], "%Y:%m:%d %H:%M:%S"))
            todo += [*got.get(0x8769, ()), *got.get(0x14A, ())]
            if strips:
                for a, b in ((0x111, 0x117), (0x144, 0x145), (0x201, 0x202)):
                    if any(o + n > self.size for o, n in zip(got.get(a, ()), got.get(b, ()))):
                        raise Short


# -- who we are for a camera. Theirs are older than phones: a key that all of them know (RSA), and old versions of TLS too. Without them the camera would send everything openly.
def prime(bits):
    small = [n for n in range(3, 2000, 2) if all(n % k for k in range(3, math.isqrt(n) + 1, 2))]
    while True:
        n = secrets.randbits(bits) | 3 << bits - 2 | 1
        if any(n % k == 0 for k in small) or (n - 1) % 65537 == 0:
            continue
        s = (n - 1 & -(n - 1)).bit_length() - 1
        for _ in range(16):
            x = pow(secrets.randbelow(n - 3) + 2, n - 1 >> s, n)
            if x not in (1, n - 1) and not any((x := x * x % n) == n - 1 for _ in range(s - 1)):
                break
        else:
            return n


def certificate(bits=2048):
    """A new key and its certificate, as phone.certificate makes them, with RSA."""
    from phone import _der, _whole
    p, q, e = prime(bits // 2), prime(bits // 2), 65537
    n, d = p * q, pow(e, -1, math.lcm(p - 1, q - 1))
    none, public = bytes([5, 0]), _der(0x30, _whole(n), _whole(e))
    sign = _der(0x30, bytes.fromhex("06092a864886f70d01010b"), none)
    name = _der(0x30, _der(0x31, _der(0x30, bytes.fromhex("0603550403"), _der(12, b"Fotarka"))))
    body = _der(0x30, _der(0xA0, _whole(2)), _whole(secrets.randbits(120) + 1), sign, name, _der(0x30, _der(0x17, b"200101000000Z"), _der(0x17, b"491231235959Z")), name,
                _der(0x30, _der(0x30, bytes.fromhex("06092a864886f70d010101"), none), _der(3, b"\0" + public)))
    mark = bytes.fromhex("3031300d060960864801650304020105000420") + hashlib.sha256(body).digest()
    size = (bits + 7) // 8
    made = pow(int.from_bytes(b"\0\1" + b"\xff" * (size - len(mark) - 3) + b"\0" + mark), d, n).to_bytes(size)
    private = _der(0x30, _whole(0), *map(_whole, (n, e, d, p, q, d % (p - 1), d % (q - 1), pow(q, -1, p))))
    return phone.pem("RSA PRIVATE KEY", private) + phone.pem("CERTIFICATE", _der(0x30, body, sign, _der(3, b"\0" + made)))


def context():
    def read():
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        with contextlib.suppress(ValueError, ssl.SSLError):
            import warnings
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")
                c.minimum_version = ssl.TLSVersion.TLSv1
            c.set_ciphers("ALL:!aNULL:!eNULL:!RC4:!3DES:@SECLEVEL=0")
        c.num_tickets = 0  # a camera that doesn't read them would end its connection with an error
        c.load_cert_chain(KEY)
        return c
    with options.alone("camera key"):
        try:
            return read()
        except (OSError, ValueError, ssl.SSLError):
            options.aside(KEY)
            was = None if WINDOWS else os.umask(0o077)
            try:
                options.write(KEY, certificate())
            finally:
                if was is not None:
                    os.umask(was)
            return read()


# -- the connections
class Plain:
    """A connection that isn't encrypted, used like phone.Secure."""
    def __init__(self, raw):
        self.raw, self.over = raw, False

    def recv_into(self, room):
        until = time.monotonic() + self.raw.gettimeout()
        while not select.select([self.raw], [], [], .25)[0]:
            if self.over or time.monotonic() > until:
                raise ConnectionError
        return self.raw.recv_into(room)

    def sendall(self, b):
        self.raw.sendall(b)


class Cameras:
    """Listens for cameras, as long as it is open. `server` is the one of phone.py: its folder, its lists and its settings count here too."""
    def __init__(self, server, host=None):
        self.server, self.context, self.open, self.visits = server, context(), True, set()
        self.began = time.monotonic()
        self.socket = socket.create_server((host or "", server.values["camera_port"]))
        self.port = self.socket.getsockname()[1]
        self.socket.settimeout(.2)
        self.door = threading.Thread(target=self.accept, daemon=True)
        self.door.start()

    def accept(self):
        with self.socket:
            while self.open:
                try:
                    s, who = self.socket.accept()
                except TimeoutError:
                    continue
                except OSError:
                    time.sleep(.2)
                    continue
                with self.server.lock:
                    here = ipaddress.ip_address(who[0])
                    near = here.is_private or here.is_loopback or here.is_link_local
                    if near and len(self.visits) >= 8:  # a camera that lost its Wi-Fi never said goodbye, so its old connections still seem to be there
                        idle = [v for v in self.visits if not v.busy and (not v.known or v.peer == who[0])]
                        if idle:
                            old = min(idle, key=lambda v: (v.known, v.last))
                            self.visits.discard(old)
                            old.end()
                    if not near or len(self.visits) >= 8:
                        s.close()
                        continue
                    v = Visit(self, s, who[0])
                    self.visits.add(v)
                threading.Thread(target=v.run, daemon=True).start()

    def close(self):
        self.open = False
        self.door.join(2)
        with self.server.lock:
            all = list(self.visits)
        for v in all:
            v.end()


class End(Exception):
    """The camera says goodbye."""


class Film:
    """A file that has arrived completely, as phone.Server.store wants it."""
    def __init__(self, who, m, part):
        self.phone, self.m, self.part = who, m, part

    def finish(self):
        return self.m["sum"]

    def close(self):
        pass


class Visit:
    """One connection of a camera."""
    FREE = ("USER", "PASS", "AUTH", "PBSZ", "PROT", "QUIT", "FEAT", "SYST", "NOOP", "OPTS", "HELP")  # before it has said the password

    def __init__(self, cameras, raw, peer):
        self.cameras, self.server, self.raw, self.peer, self.sock = cameras, cameras.server, raw, peer, Plain(raw)
        self.rest, self.user, self.known, self.hidden, self.door = b"", "", False, False, None
        self.at, self.sent, self.made, self.wrong, self.name = "/", {}, set(), 0, ""
        self.busy, self.last = False, time.monotonic()  # is a file coming, and when did it last say something

    def end(self):
        self.sock.over = True
        with contextlib.suppress(OSError):
            self.raw.shutdown(socket.SHUT_RDWR)

    def say(self, code, text):
        self.sock.sendall(f"{code} {text}\r\n".encode("utf-8", "replace"))

    def line(self):
        room = bytearray(1024)
        while b"\n" not in self.rest:
            if len(self.rest) > 2048:
                raise ConnectionError
            n = self.sock.recv_into(memoryview(room))
            if not n:
                raise ConnectionError
            self.rest += room[:n]
        l, self.rest = self.rest.split(b"\n", 1)
        l = re.sub(rb"\xff[\xf0-\xff]", b"", l)  # (signs of Telnet, which come before ABOR)
        return l.decode("utf-8", "replace").strip("\r\0 ")

    def run(self):
        s = self.server
        try:
            self.raw.settimeout(60)
            with contextlib.suppress(OSError):
                self.raw.setsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE, 1)
                self.raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.say(220, "Fotarka")
            if WINDOWS:
                self.serve()
            else:
                with desktop.awake("A camera is connected"):
                    self.serve()
        except (OSError, ValueError, End):
            pass
        finally:
            self.shut()
            self.end()
            self.raw.close()
            with s.lock:
                self.cameras.visits.discard(self)
            if self.known:
                s.tell("gone", self.name)
                s.tell("camera", "gone")

    def serve(self):
        while self.cameras.open:
            self.busy = False
            what, _, more = self.line().partition(" ")
            self.busy, self.last = self.known, time.monotonic()
            what, more = what.upper(), more.strip()
            do = getattr(self, "do_" + {"XPWD": "PWD", "XCWD": "CWD", "XMKD": "MKD", "XCUP": "CDUP", "NLST": "LIST", "MLSD": "LIST"}.get(what, what), None) if what.isalpha() else None
            if not self.known and what not in self.FREE:
                self.say(530, "Log in first")
            elif do:
                do(more, what) if what in ("NLST", "LIST", "MLSD") else do(more)
            elif what in ("RETR", "DELE", "RMD", "XRMD", "RNFR", "RNTO", "MDTM", "MFMT", "APPE"):
                self.say(550, "This is only for sending new files")
            else:
                self.say(502, "Not possible here")

    # -- saying hello
    def do_AUTH(self, m):
        if m.upper() not in ("TLS", "TLS-C", "SSL") or not isinstance(self.sock, Plain):
            return self.say(504, "Only TLS")
        self.say(234, "Begin")
        self.rest = b""  # what came openly before doesn't count
        self.raw.settimeout(20)
        try:
            self.sock = phone.Secure(self.raw, self.cameras.context, True)
        except (OSError, ssl.SSLError):
            self.server.tell("camera", "secure")
            raise
        self.raw.settimeout(900 if self.known else 60)

    def do_PBSZ(self, m):
        self.say(200, "PBSZ=0")

    def do_PROT(self, m):
        if m.upper() not in ("C", "P"):
            return self.say(536, "Only C and P")
        self.hidden = m.upper() == "P"
        self.say(200, "Good")

    def do_USER(self, m):
        self.user = m
        self.say(331, "And the password?")

    def do_PASS(self, m):
        v = self.server.values
        if not self.known:
            good = hmac.compare_digest(self.user.lower().encode(), USER.encode()) & hmac.compare_digest(m.encode(), v["camera_password"].encode()) and bool(v["camera_password"])
            if not good:
                self.wrong += 1
                self.server.tell("camera", "wrong")
                time.sleep(1.5)
                self.say(530, "Wrong user name or password")
                if self.wrong >= 3:
                    raise End
                return
            self.known, self.name = True, v["camera_name"] or "Camera"
            self.raw.settimeout(900)
            if WINDOWS:
                import ctypes
                ctypes.windll.kernel32.SetThreadExecutionState(0x80000001)  # the computer doesn't sleep while this thread lives
            self.server.tell("connected", self.name)
            self.server.tell("camera", "here")
        self.say(230, "Welcome")

    def do_QUIT(self, m):
        self.say(221, "Goodbye")
        raise End

    def do_SYST(self, m):
        self.say(215, "UNIX Type: L8")

    def do_FEAT(self, m):
        self.sock.sendall(b"211-Possible:\r\n AUTH TLS\r\n PBSZ\r\n PROT\r\n EPSV\r\n PASV\r\n SIZE\r\n UTF8\r\n211 End\r\n")

    def do_NOOP(self, m):
        self.say(200, "Good")

    do_OPTS = do_TYPE = do_ALLO = do_ACCT = do_SITE = do_HELP = do_NOOP  # files are always taken as they are, whatever the type

    def do_MODE(self, m):
        self.say(200, "Good") if m.upper() == "S" else self.say(504, "Only S")

    def do_STRU(self, m):
        self.say(200, "Good") if m.upper() == "F" else self.say(504, "Only F")

    def do_REST(self, m):
        self.say(350, "From the beginning") if m == "0" else self.say(502, "Only whole files")

    def do_ABOR(self, m):
        self.shut()
        self.say(226, "Nothing is going on")

    # -- folders: there are none. The camera may go wherever it wants, and sees only what it has just sent.
    def path(self, m):
        out = []
        for x in ((m if m.startswith(("/", "\\")) else self.at + "/" + m).replace("\\", "/")).split("/"):
            if x == "..":
                out = out[:-1]
            elif x not in ("", "."):
                out.append(x)
        return "/" + "/".join(out)[:1000]

    def do_PWD(self, m):
        self.say(257, '"' + self.at.replace('"', '""') + '"')

    def do_CWD(self, m):
        self.at = self.path(m)
        self.say(250, "Good")

    def do_CDUP(self, m):
        self.do_CWD("..")

    def do_MKD(self, m):
        p = self.path(m)
        if len(self.made) < 1000:
            self.made.add(p)
        self.say(257, '"' + p.replace('"', '""') + '"')

    def do_SIZE(self, m):
        n = self.sent.get(self.path(m))
        self.say(213, str(n)) if n is not None else self.say(550, "Not there")

    def do_LIST(self, m, what):
        here = self.path("" if m.startswith("-") else m).rstrip("/") + "/"
        inside = lambda all: [(p[len(here):], all) for p in all if p.startswith(here) and "/" not in p[len(here):] and p != here]
        out = []
        for name, _ in inside(self.made):
            out.append({"NLST": name, "MLSD": f"type=dir; {name}"}.get(what, f"drwxr-xr-x 1 fotarka fotarka 0 Jan 1 2026 {name}"))
        for name, _ in inside(self.sent):
            n = self.sent[here + name]
            out.append({"NLST": name, "MLSD": f"type=file;size={n}; {name}"}.get(what, f"-rw-r--r-- 1 fotarka fotarka {n} Jan 1 2026 {name}"))
        with self.way() as s:
            if s:
                s.sendall("".join(l + "\r\n" for l in out).encode("utf-8", "replace"))
                self.bye(s)
        self.say(226, "Done") if s else None

    # -- the second connection, for the files. The camera always opens it (that is called passive).
    def shut(self):
        if self.door:
            self.door.close()
        self.door = None

    def listen(self):
        self.shut()
        self.door = socket.create_server((self.raw.getsockname()[0], 0), backlog=1)
        self.door.settimeout(.25)
        return self.door.getsockname()[1]

    def do_PASV(self, m):
        port = self.listen()
        self.say(227, f"Entering Passive Mode ({self.raw.getsockname()[0].replace('.', ',')},{port >> 8},{port & 255})")

    def do_EPSV(self, m):
        if m.upper() == "ALL":
            return self.say(200, "Good")
        self.say(229, f"Entering Extended Passive Mode (|||{self.listen()}|)")

    def do_PORT(self, m):
        self.say(502, "Only passive mode (PASV)")

    do_EPRT = do_PORT

    @staticmethod
    def bye(way):
        """An encrypted connection ends with a word, and the other side may wait for it."""
        if not isinstance(way, Plain):
            with contextlib.suppress(OSError, ValueError, ssl.SSLError):
                way.tls.unwrap()
            with contextlib.suppress(OSError, ValueError, ssl.SSLError):
                way.flush()

    @contextlib.contextmanager
    def way(self):
        """The connection for one file, or None if there is none: then the camera has heard that already."""
        if not self.door:
            self.say(425, "First PASV")
            yield None
            return
        self.say(150, "Go")
        raw, until = None, time.monotonic() + 30
        try:
            while not raw and time.monotonic() < until and self.cameras.open and not self.sock.over:
                with contextlib.suppress(TimeoutError):
                    raw, who = self.door.accept()
                    if who[0] != self.peer:  # somebody else
                        raw.close()
                        raw = None
            self.shut()
            way = None
            if raw:
                raw.settimeout(60)
                with contextlib.suppress(OSError, ssl.SSLError):
                    way = phone.Secure(raw, self.cameras.context, True) if self.hidden and not isinstance(self.sock, Plain) else Plain(raw)
            if not way:
                self.say(425, "There is no connection for the file")
            yield way
        finally:
            self.shut()
            if raw:
                with contextlib.suppress(OSError):
                    raw.shutdown(socket.SHUT_RDWR)
                raw.close()

    # -- a file
    def do_STOU(self, m):
        self.do_STOR(m or "file")

    def do_STOR(self, m):
        there = self.path(m)
        name = there.rsplit("/", 1)[1]
        if not name:
            return self.say(553, "A file needs a name")
        with self.way() as way:
            if not way:
                return
            try:
                n = self.take(name, way)
            except phone.Refused as e:
                answer = 451, str(e)
            except OSError as e:
                answer = (452, "There is not enough space") if getattr(e, "errno", 0) == 28 else (426, "The connection was lost") if isinstance(e, (ConnectionError, TimeoutError, ssl.SSLError)) else (451, f"It can't be saved: {e.strerror or e}")
                if answer[0] != 426:
                    self.server.tell("problem", f"{name} from the camera: {answer[1]}")
            else:
                answer = 226, "Saved and checked"
                if len(self.sent) > 5000:
                    self.sent.clear()
                self.sent[there] = n
        self.say(*answer)

    def take(self, name, way):
        """Everything that comes, until the end. Returns how many bytes it was."""
        s = self.server
        if not s.there():
            raise phone.Refused("The folder for received files can't be reached on the computer")
        top, h, n, room, sudden = s.folder, hashlib.sha256(), 0, bytearray(1 << 18), False
        part = os.path.join(top, phone.COMING, f"{phone.LENS}{uuid.uuid4().hex}.part")
        enough = lambda: shutil.disk_usage(long(top)).free > 200 << 20
        with s.lock:
            s.busy[part] = phone.Job("camera", None)
        s.tell("coming", self.name, name, 0)
        s.tell("camera", "open" if isinstance(way, Plain) else "hidden")
        mine = True
        try:
            backup.make(top, os.path.dirname(part))
            with open(long(part), "xb") as f:
                while True:
                    if n % (64 << 20) < len(room) and not enough():
                        raise OSError(28, "There is not enough space on the computer")
                    try:
                        k = way.recv_into(memoryview(room))
                    except ConnectionError:
                        if not (sudden := getattr(way, "sudden", False)):
                            raise
                        k = 0  # an encrypted connection ended without a word. Some devices do that, so the file has to tell whether it is complete
                    if not k:
                        break
                    f.write(memoryview(room)[:k])
                    h.update(memoryview(room)[:k])
                    n += k
                    s.tell("bytes", k)
                f.flush()
                os.fsync(f.fileno())
            self.bye(way)
            if not n and not sudden:
                return 0  # a try, whether something can be written here
            facts = Facts(part)
            if not facts.whole or sudden and not facts.known:
                raise phone.Refused("The file isn't complete. Send it again")
            if facts.model and facts.model != s.values["camera_name"]:
                s.change(camera_name=facts.model[:40])
            who = dict(id="camera", name=facts.model or "Camera")
            plain = re.sub(r"^(.{8})_\d{1,3}(\.\w+)$", r"\1\2", name)  # the camera adds _1 when it sends one again that was interrupted
            sha = h.hexdigest()
            s.index.ready.wait(max(0, self.cameras.began + 10 - time.monotonic()))  # right after the start the list isn't ready yet. A large one takes longer than a camera waits
            if s.index.ready.is_set() and (old := s.index.find(n, sha)):
                s.tell("file", who["name"], old, n, n, "have")
                if not s.second.there.get(n, sha) and (options.packed(old) or not s.packs):
                    s.second.add(old)  # (if one is wanted)
                return n
            m = dict(name=plain, size=n, bytes=n, sha=sha, sum=sha, packed=False, date=facts.when or time.time(), group=f"{os.path.splitext(plain)[0]} {facts.when}", top=top)
            m["in"] = None
            mine = False
            out = s.finish(Film(who, m, part))  # (it ends being busy with it, too)
            if not out["ok"]:
                raise OSError(28, out["why"]) if out.get("stop") else phone.Refused(out["why"])
            return n
        finally:
            if mine:
                options.gone(long(part))
                s.leave(part)
            elif os.path.exists(long(part)):
                options.gone(long(part))
