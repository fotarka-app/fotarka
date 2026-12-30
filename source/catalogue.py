"""What is in every archive that Fotarka made or opened, also when its drive is not connected.
Each archive has a small file of its own in our settings: a line about the archive, then one for each file in it. The archives themselves are never changed."""
import ctypes, hashlib, json, os, subprocess, threading, time
from ctypes import wintypes as w
import options
from survey import HIDE

FOLDER = os.path.join(options.FOLDER, "archives")
kernel = ctypes.WinDLL("kernel32")
kernel.GetVolumeInformationW.argtypes = [w.LPCWSTR, w.LPWSTR, w.DWORD, ctypes.POINTER(w.DWORD), ctypes.c_void_p, ctypes.c_void_p, w.LPWSTR, w.DWORD]
kernel.GetDriveTypeW.argtypes = [w.LPCWSTR]


def volume(drive):
    """The name and the number of a disk of this computer. Letters change, and the number stays. Nothing for network drives."""
    if len(drive) != 2 or kernel.GetDriveTypeW(drive + "\\") not in (2, 3):
        return "", ""
    name, number = ctypes.create_unicode_buffer(261), w.DWORD()
    if not kernel.GetVolumeInformationW(drive + "\\", name, 261, ctypes.byref(number), None, None, None, 0):
        return "", ""
    return name.value, f"{number.value:08x}"


class Archive:
    def __init__(self, head, text):
        self.path, self.size, self.time, self.label, self.serial, self.read = (head[k] for k in ("path", "size", "time", "label", "serial", "read"))
        self.text, self.rows_, self.now, self.state = text, None, None, "?"  # now: where it is at the moment

    @property
    def name(self):
        return options.plain(os.path.basename(self.path))

    def rows(self):
        """(path in it, size, time, checksum) of every file."""
        if self.rows_ is None:
            self.rows_ = [(p[5], int(p[1]), int(p[3]), p[4]) for l in self.text.splitlines() if len(p := l.split("\t", 5)) == 6 and p[0] == "file"]
            self.text = ""
        return self.rows_

    def file(self):
        return os.path.join(FOLDER, key(self.path, self.serial) + ".tsv")

    def place(self):
        """In words: where it is."""
        disk = f'"{self.label}"' if self.label else os.path.splitdrive(self.path)[0]
        return {"here": self.now, "away": f"Not connected: {disk}, {self.path}", "gone": f"Not there any more: {self.path}"}.get(self.state, self.path)


def key(path, serial):
    path = os.path.normcase(os.path.abspath(path))
    return hashlib.sha256(((serial + path[2:]) if serial else path).encode(errors="surrogatepass")).hexdigest()[:20]


def look(exe, path):
    """The lines of an archive: kind, size, size there, time, checksum, path. What is in it is remembered."""
    try:
        s = os.stat(path)
        r = subprocess.run([exe, "index", path], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", creationflags=HIDE)
    except OSError as e:
        raise ValueError(e.strerror or "This file can't be read.") from None
    if r.returncode:
        raise ValueError(r.stderr.strip() or "This file can't be read.")
    try:
        path = os.path.abspath(path)
        label, serial = volume(os.path.splitdrive(path)[0])
        a = Archive(dict(path=path, size=s.st_size, time=s.st_mtime_ns, label=label, serial=serial, read=int(time.time())), r.stdout)
        os.makedirs(FOLDER, exist_ok=True)
        new = f"{a.file()}.{os.getpid()}.{threading.get_ident()}.tmp"
        with open(new, "w", encoding="utf-8", newline="\n") as f:
            f.write(json.dumps({k: getattr(a, k) for k in ("path", "size", "time", "label", "serial", "read")}) + "\n" + r.stdout)
        os.replace(new, a.file())
    except (OSError, UnicodeError):
        pass  # only the search is worse for it
    return [l.split("\t", 5) for l in r.stdout.splitlines()]


def note(exe, path):
    """After an archive was made. That work is done, whatever happens here."""
    try:
        look(exe, path)
    except ValueError:
        pass


def load():
    """All known archives, the newest first."""
    out = []
    try:
        names = os.listdir(FOLDER)
    except OSError:
        return out
    for n in names:
        if n.endswith(".tsv"):
            try:
                with open(os.path.join(FOLDER, n), encoding="utf-8") as f:
                    head, _, text = f.read().partition("\n")
                out.append(Archive(json.loads(head), text))
            except (OSError, ValueError, KeyError, TypeError):
                pass  # damaged: it comes back when the archive is opened
    return sorted(out, key=lambda a: a.read, reverse=True)


def find(archives, most=5):
    """Which of them are there now? A server that is off can take Windows long: after `most` seconds it counts as not connected."""
    disks = {v[1]: d for d in (d.rstrip("\\") for d in os.listdrives()) if (v := volume(d))[1]}
    roots, ends = {}, []
    for a in archives:
        drive, rest = os.path.splitdrive(a.path)
        a.state, a.now = "away", None
        if a.serial:
            if a.serial in disks:
                a.now = disks[a.serial] + rest
                a.state = "here" if os.path.isfile(a.now) else "gone"
        else:
            roots.setdefault(drive, []).append(a)

    def ask(drive, all):
        if os.path.isdir(drive + "\\"):
            for p, a in [(a.path, a) for a in all]:
                there[p] = os.path.isfile(p)
    there = {}
    for drive, all in roots.items():
        t = threading.Thread(target=ask, args=(drive, all), daemon=True)
        t.start()
        ends.append(t)
    end = time.time() + most
    for t in ends:
        t.join(max(0, end - time.time()))
    there = dict(there)
    for all in roots.values():
        for a in all:
            if a.path in there:
                a.state, a.now = ("here", a.path) if there[a.path] else ("gone", None)
    return archives


def fresh(exe, archives):
    """Reads those again that were changed by another program or computer. True if there were some."""
    n = 0
    for a in archives:
        if a.state == "here":
            try:
                s = os.stat(a.now)
                if (s.st_size, s.st_mtime_ns) != (a.size, a.time):
                    look(exe, a.now)
                    n += 1
            except (OSError, ValueError):
                pass
    return n > 0


def forget(a):
    try:
        os.unlink(a.file())
    except OSError:
        pass


def original(path):
    """Size and checksum of what a single .fka was made of. None for other files, and for archives."""
    try:
        with open(path, "rb") as f:
            b = f.read(400)
    except OSError:
        return None
    if len(b) < 40 or b[:7] != b"ARWPACK" or b[7:8] not in b"1234":
        return None
    n = 5 if b[7:8] in b"12" else 10
    count = int.from_bytes(b[12 + 4 * n:16 + 4 * n], "little")
    at = 16 + 4 * (n + count)
    if count > 64 or len(b) < at + 64 or hashlib.sha256(b[:at + 32]).digest() != b[at + 32:at + 64] or n == 10 and b[16] == 11:
        return None
    return int.from_bytes(b[8:16], "little"), b[at:at + 32].hex()
