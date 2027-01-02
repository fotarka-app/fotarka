"""Backups of an archive on a server or another drive: what is missing there, what is different, and copying it.
It works in one direction, from this computer to the backup, and never deletes or overwrites a file: one that has to go is moved aside."""
import collections, ctypes, datetime, hashlib, json, os, re, shutil, threading, time, tkinter as tk, uuid
from tkinter import filedialog, messagebox, ttk
import jobs, options, progress, style, system
from system import WINDOWS
if not WINDOWS:
    from system import desktop
from tools import Tip, Window, clock

FILE = os.path.join(options.FOLDER, "backups.json")
ASIDE = "Fotarka replaced"  # in the top folder: files that made place for a good one
PART = ".fotarka_part"  # the ending of a copy that is not finished
JUNK = ("thumbs.db", "desktop.ini")  # Windows makes these itself
STEP = 4 << 20
size = style.size


class Stopped(Exception):
    pass


def load():
    try:
        with open(FILE, encoding="utf-8") as f:
            all = json.load(f)
        return [{**new(), **b, **{k: os.path.abspath(b[k]) for k in ("here", "there") if os.path.isabs(b[k])}} for b in all if isinstance(b["id"], str) and isinstance(b["here"], str) and isinstance(b["there"], str)]
    except (ValueError, TypeError, KeyError):  # damaged: kept, not written over
        options.aside(FILE)
        return []
    except OSError:
        return []


def save(all):
    options.write(FILE, json.dumps(all, indent=1))


def new():
    return dict(id=uuid.uuid4().hex[:8], here="", there="", all=1, last="", result="")


def book(b):
    return os.path.join(options.FOLDER, f"backup_{b['id']}.tsv")


def load_book(b):
    """What every file was when it was copied and read again: {key: (bytes, time of change, SHA-256)}. This tells later which of two files changed."""
    out = {}
    try:
        with open(book(b), encoding="utf-8", errors="surrogatepass") as f:
            for l in f:
                p = l.rstrip("\n").split("\t")
                if len(p) == 4 and len(p[3]) == 64:
                    out[p[0]] = (int(p[1]), int(p[2]), p[3])
    except (OSError, ValueError):
        pass
    return out


def save_book(b, known):
    try:
        options.write(book(b), "".join(f"{k}\t{n}\t{t}\t{h}\n" for k, (n, t, h) in known.items()), "surrogatepass")
    except OSError:
        pass  # the last one stays. It only helps to tell which of two files is good, and must not hide what happened to the files


def long(path):
    """Windows only takes more than 260 letters when the path begins like this."""
    path = options.exact(path)
    if path.startswith("\\\\?\\") or not WINDOWS:
        return path
    return "\\\\?\\UNC\\" + path[2:] if path.startswith("\\\\") else "\\\\?\\" + path


def key(rel):
    """The same file has the same key, also when one of the two was renamed from .arwz to .fka."""
    return system.same(options.plain(rel) + options.PACKED[0] if options.packed(rel) else rel)


def wrong(b):
    """Why these two folders can't be a backup of each other. Nothing if they can."""
    if not b["here"] or not b["there"]:
        return "Choose both folders."
    here, there = (os.path.normcase(os.path.realpath(b[k])) for k in ("here", "there"))
    inside = lambda a, c: (a + os.sep).startswith(c.rstrip(os.sep) + os.sep)
    if inside(here, there) or inside(there, here) or not WINDOWS and (desktop.within(here, there) or desktop.within(there, here)):
        return "One of the folders is inside the other. A backup needs its own location on another drive."
    return ""


def one_drive(b):
    """Are both folders on the same drive?"""
    if WINDOWS:
        return len({os.path.splitdrive(os.path.realpath(b[k]))[0].lower() for k in ("here", "there")}) == 1
    try:
        places = []
        for k in ("here", "there"):
            p = os.path.realpath(b[k])
            while not os.path.exists(p):
                p = os.path.dirname(p)
            places.append(os.stat(p).st_dev)
        return places[0] == places[1]
    except OSError:
        return False


def reach(folder):
    """Is the folder there now? A server that is off can take Windows a while."""
    return os.path.isdir(long(folder))


def scan(top, all, stop, tell=lambda n: None):
    """{path in small letters: (path inside top, bytes, time of change)}, what could not be read, how many files were left out, and old unfinished copies."""
    out, bad, left, old = {}, [], 0, []
    base = long(top)
    inside = lambda p: p[len(base):].lstrip(os.sep)  # os.path.relpath leaves out a space at the end
    short = lambda p: os.path.join(top, inside(p))
    for folder, dirs, files in os.walk(base, onerror=lambda e: bad.append(f"{short(e.filename)}: {e.strerror}")):
        for d in list(dirs):
            p = os.path.join(folder, d)
            if d.lower() in options.CACHE_NAMES or folder == base and d == ASIDE:
                dirs.remove(d)
            elif os.path.islink(p) or os.path.isjunction(p):
                dirs.remove(d)
                bad.append(f"{short(p)}: this is a link to another folder, so it was skipped")
        for f in files:
            if stop.is_set():
                raise Stopped
            p = os.path.join(folder, f)
            if re.fullmatch("[0-9a-f]{12}" + re.escape(PART), f):
                old.append(p)
                continue
            if f.lower() in JUNK:
                continue
            if not all and not options.packed(f):
                left += 1
                continue
            try:
                p.encode()
                s = os.stat(p)
            except UnicodeEncodeError:
                bad.append(f"{short(p).encode(errors='replace').decode()}: the name contains an invalid character, so it was skipped")
                continue
            except OSError as e:
                bad.append(f"{short(p)}: {e.strerror}")
                continue
            rel = inside(p)
            k = system.same(rel)
            if system.MAC and k in out:  # a server can have both
                bad.append(f"{short(p)}: another file here has the same name, only its accents are stored differently, so it was skipped")
                continue
            out[k] = (rel, s.st_size, s.st_mtime_ns)
        tell(len(out))
    return out, bad, left, old


def digest(path, stop, tell=lambda n: None, fresh=False):
    """SHA-256 of a file. `fresh`: from the disk or the server itself, not from what Windows still has in memory."""
    h = hashlib.sha256()
    for part in (unbuffered(path) if fresh else plain_parts(path)):
        if stop.is_set():
            raise Stopped
        h.update(part)
        tell(len(part))
    return h.digest()


def plain_parts(path):
    with open(long(path), "rb") as f:
        while part := f.read(STEP):
            yield part


def unbuffered(path):
    if not WINDOWS:
        yield from desktop.unbuffered(path, STEP)
        return
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.argtypes, k.CreateFileW.restype = [ctypes.c_wchar_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p], ctypes.c_void_p
    k.ReadFile.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p]
    k.VirtualAlloc.argtypes, k.VirtualAlloc.restype = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_uint, ctypes.c_uint], ctypes.c_void_p
    k.VirtualFree.argtypes, k.CloseHandle.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_uint], [ctypes.c_void_p]
    h = k.CreateFileW(long(path), 0x80000000, 7, None, 3, 0x20000000 | 0x08000000, None)  # no buffering, one after the other
    if h in (None, ctypes.c_void_p(-1).value):
        yield from plain_parts(path)
        return
    room, n = k.VirtualAlloc(None, STEP, 0x3000, 4), ctypes.c_uint()
    try:
        if not room:
            raise MemoryError
        while True:
            if not k.ReadFile(h, room, STEP, ctypes.byref(n), None):
                raise ctypes.WinError(ctypes.get_last_error())
            if not n.value:
                return
            yield ctypes.string_at(room, n.value)
            if n.value < STEP:  # the end. Asking once more, from a place that isn't a multiple of 512, is an error on some servers
                return
    finally:
        if room:
            k.VirtualFree(room, 0, 0x8000)
        k.CloseHandle(h)


def make(top, folder):
    """Makes a folder in another one. That one isn't made: if it isn't there, its drive or server is away, and the files would go to a wrong place."""
    at, folder = long(top), long(folder)  # both the same way, also where a name ends with a space
    if not os.path.isdir(at):
        raise FileNotFoundError(2, f"{top} can't be reached")
    if not system.same(os.path.join(folder, "")).startswith(system.same(os.path.join(at, ""))):
        raise ValueError(folder)
    for part in filter(None, folder[len(at):].split(os.sep)):
        at = os.path.join(at, part)
        try:
            os.mkdir(at)
        except FileExistsError:
            if not os.path.isdir(at):
                raise


def copy(source, to, stop, tell=lambda n: None, aside=None, top=None):
    """One file, under another name until it was read again and is the same. Returns its size, time and SHA-256. `aside`: where a file goes that is in the way.
    `top`: the folder that all of this is in. It is never made: if it isn't there, its drive is away."""
    was = os.stat(long(source))
    if os.path.exists(long(to)) and not aside:
        raise FileExistsError(17, "Another file with this name has appeared there in the meantime")
    make(top, os.path.dirname(to)) if top else os.makedirs(long(os.path.dirname(to)), exist_ok=True)
    if shutil.disk_usage(long(os.path.dirname(to))).free < was.st_size + (64 << 20):
        raise OSError(28, "There is not enough space on that drive")
    part = os.path.join(os.path.dirname(to), uuid.uuid4().hex[:12] + PART)
    try:
        h = hashlib.sha256()
        with open(long(part), "xb") as f:
            for d in plain_parts(source):
                if stop.is_set():
                    raise Stopped
                h.update(d)
                f.write(d)
                tell(len(d))
            f.flush()
            os.fsync(f.fileno())
        if digest(part, stop, fresh=True) != h.digest():
            raise OSError(23, "The copy was not identical, so it was deleted")
        if digest(source, stop, fresh=True) != h.digest():  # the disk gave something else the first time, or it changed
            raise OSError(23, "Reading it twice gave two different results, so the copy was deleted")
        now = os.stat(long(source))
        if (now.st_size, now.st_mtime_ns) != (was.st_size, was.st_mtime_ns):
            raise OSError(5, "It was changed while it was being copied. Try again")
        os.utime(long(part), ns=(was.st_atime_ns, was.st_mtime_ns))
        if aside and os.path.exists(long(to)):
            make(top, os.path.dirname(aside)) if top else os.makedirs(long(os.path.dirname(aside)), exist_ok=True)
            system.rename_new(long(to), long(aside))
            try:
                system.rename_new(long(part), long(to))
            except OSError:
                system.rename_new(long(aside), long(to))
                raise
        else:
            system.rename_new(long(part), long(to))
        if os.stat(long(to)).st_size != was.st_size:
            raise OSError(23, "The copy is missing or not as it should be. Check the server")
        return was.st_size, was.st_mtime_ns, h.hexdigest()
    finally:
        try:
            os.unlink(long(part))
        except OSError:
            pass


class Look:
    """What a comparison found. Every list has paths inside the two folders: (here, there, bytes[, words])."""
    def __init__(self):
        self.missing, self.different, self.only, self.same, self.errors, self.deep, self.left, self.old, self.empty = [], [], [], [], [], False, 0, [], False

    def text(self):
        parts = [f"{len(self.same)} {'identical' if self.deep else 'in both places'}"]
        for l, word in ((self.missing, "missing from the backup"), (self.different, "different or damaged"), (self.only, "only in the backup"), (self.errors, "could not be read")):
            if l:
                parts.append(f"{len(l)} {word}")
        if self.left:
            parts.append(f"{self.left} other file(s) not packed and NOT in this backup")
        return ", ".join(parts)


class Work(threading.Thread):
    """Comparing and copying in the background. `say` gets (what, ...) and must not touch the window."""
    def __init__(self, exe, b, say):
        super().__init__(daemon=True)
        self.exe, self.b, self.say, self.halt, self.run_, self.todo = exe, b, say, threading.Event(), None, None

    def begin(self, what, *args):
        self.todo = (what, args)
        self.start()
        return self

    def stop(self):
        self.halt.set()
        if self.run_:
            self.run_.stop()

    def run(self):
        if WINDOWS:
            ctypes.windll.kernel32.SetThreadExecutionState(0x80000001)  # no sleep while this thread lives
            self.do()
        else:
            with desktop.awake("A backup is being made or checked"):
                self.do()

    def do(self):
        self.known = load_book(self.b)
        try:
            for name, k in (("folder on this computer", "here"), ("backup", "there")):
                self.say("status", f"Looking for the {name}...")
                if not reach(self.b[k]):
                    self.say("end", f"The {name} can't be reached at the moment: {self.b[k]}", None)
                    return
            r = getattr(self, self.todo[0])(*self.todo[1])
            self.say("end", "", r)
        except Stopped:
            self.say("end", "Stopped. The files copied so far are complete.", None)
        except Exception as e:
            self.say("end", f"{type(e).__name__}: {e}" if not isinstance(e, OSError) else f"It could not continue: {e.strerror or e}", None)

    def path(self, side, rel):
        p = os.path.join(self.b[side], rel)
        return long(p) if re.search(r"[ .](\\|$)", rel) else p  # fka.exe needs the exact name too

    # -- comparing
    def compare(self, deep=False):
        look, stop = Look(), self.halt
        look.deep = deep
        here, bad, look.left, _ = scan(self.b["here"], self.b["all"], stop, lambda n: self.say("status", f"Reading this computer: {n} file(s)"))
        there, worse, _, look.old = scan(self.b["there"], self.b["all"], stop, lambda n: self.say("status", f"Reading the backup: {n} file(s)"))
        self.both()
        look.errors, look.empty = bad + worse, not there and bool(self.known)
        doubt, free = [], {}
        for k in there.keys() - here.keys():
            free.setdefault(key(k), k)  # an .arwz that is an .fka here
        used = set()
        for k, (rel, n, time_) in here.items():
            match = k if k in there else free.pop(key(k), None)
            if match is None:
                look.missing.append((rel, None, n))
                continue
            used.add(match)
            other, m, then = there[match]
            if n != m:
                look.different.append((rel, other, n, f"different size in the backup: {size(m)}"))
            elif deep or abs(time_ - then) > 2 * 10 ** 9:  # another date says little: only the content counts
                doubt.append((rel, other, n))
            else:
                look.same.append((rel, other, n))
        look.only = [(None, rel, n) for k, (rel, n, _) in there.items() if k not in used]
        try:
            self.contents(look, doubt)
            self.judge(look)
            if deep:
                self.sound(look)
        finally:
            save_book(self.b, self.known)
        for l in (look.missing, look.different, look.only, look.same):
            l.sort(key=lambda x: (x[0] or x[1]).lower())
        return look

    def both(self):
        for k in ("here", "there"):
            if not reach(self.b[k]):
                raise OSError(0, f"{self.b[k]} is no longer there. The files copied so far are complete")

    def drive(self, side):
        """Which drive the folder is on, or None if it isn't there. (On Linux and macOS a drive that is disconnected can leave an empty folder.)"""
        try:
            return 0 if WINDOWS and reach(self.b[side]) else None if WINDOWS else os.stat(self.b[side]).st_dev
        except OSError:
            return None

    def remember(self, rel, sha):
        s = os.stat(long(self.path("here", rel)))
        self.known[system.same(rel)] = (s.st_size, s.st_mtime_ns, sha)

    def contents(self, look, doubt):
        """Reads both files in full, both at the same time."""
        meter = Meter(self.say, "Reading and comparing", sum(2 * d[2] for d in doubt))
        for rel, other, n in doubt:
            got, errors = {}, []

            def read(side, p):
                try:
                    got[side] = digest(p, self.halt, meter.add, fresh=True)
                except Stopped:
                    pass
                except OSError as e:
                    errors.append((side, e.strerror or str(e)))
            t = threading.Thread(target=read, args=("there", self.path("there", other)), daemon=True)
            t.start()
            read("here", self.path("here", rel))
            t.join()
            if self.halt.is_set():
                raise Stopped
            if errors:
                side, why = errors[0]
                look.different.append((rel, other, n, f"can't be read {'in the backup' if side == 'there' else 'on this computer'}: {why}"))
            elif got["here"] == got["there"]:
                look.same.append((rel, other, n))
                self.remember(rel, got["here"].hex())
            else:
                look.different.append((rel, other, n, "the content is different"))

    def engine(self, paths, words):
        """fka.exe tests packed files: {path: what is wrong}. Nothing is written."""
        out = {}
        if not paths:
            return out
        self.run_ = jobs.Run(self.exe, dict(folders=[]))
        done = 0
        for e in self.run_.pack("check", "--quick", files=[(p, p) for p in paths]):
            if e[0] in ("ok", "fail", "mend"):
                done += 1
                self.say("status", f"{words}: {done} of {len(paths)}")
                if e[0] != "ok":
                    out[e[1]] = e[2]
        self.run_ = None
        if self.halt.is_set():
            raise Stopped
        self.both()  # without the server every file there would look damaged
        if done < len(paths):
            raise OSError(0, f"{system.FKA} stopped before it had finished")
        return out

    def judge(self, look):
        """Which of two different files is the good one? Packed files can tell."""
        pairs = [d for d in look.different if options.packed(d[0]) and options.packed(d[1])]
        bad = self.engine([self.path("here", d[0]) for d in pairs] + [self.path("there", d[1]) for d in pairs], "Testing which one is good")
        for d in list(look.different):
            a, b = self.path("here", d[0]) in bad, self.path("there", d[1]) in bad
            words = ("both are damaged" if a and b else "yours is damaged, the backup is good" if a else "the backup is damaged, yours is good" if b
                     else self.by_book(d) or ("both are good, but they are different files" if d in pairs else d[3] + "; it is not known which one is good"))
            look.different[look.different.index(d)] = (*d[:3], words)

    def by_book(self, d):
        """What was written down when the backup was made can tell too, for files that have no checksum of their own."""
        was = self.known.get(system.same(d[0]))
        if not was:
            return ""
        try:
            s = os.stat(long(self.path("here", d[0])))
            here = digest(self.path("here", d[0]), self.halt, fresh=True).hex() if s.st_size == was[0] else ""
            there = digest(self.path("there", d[1]), self.halt, fresh=True).hex() if os.path.getsize(long(self.path("there", d[1]))) == was[0] else ""
        except OSError:
            return ""
        if here == was[2]:
            return "the backup is damaged or was changed, yours is good"
        if there == was[2]:
            return "yours is damaged, the backup is good" if (s.st_size, s.st_mtime_ns) == was[:2] else "changed here after the backup"
        return ""

    def sound(self, look):
        """Two files can be the same and both damaged."""
        packed = [d for d in look.same if options.packed(d[0])]
        bad = self.engine([self.path("here", d[0]) for d in packed], "Testing the packed files")
        for d in packed:
            if self.path("here", d[0]) in bad:
                look.same.remove(d)
                look.different.append((*d[:3], "both are damaged in the same way"))

    # -- copying
    def transfer(self, files, back=False, replace=False):
        """To the backup, or back from it. Returns (copied, [(path, why not)])."""
        source, target = ("there", "here") if back else ("here", "there")
        i, j = (1, 0) if back else (0, 1)
        done, failed = 0, []
        bad = self.engine([self.path(source, f[i]) for f in files if options.packed(f[i])], "Testing the files first")
        good = [f for f in files if self.path(source, f[i]) not in bad]
        failed += [(self.path(source, f[i]), "it is damaged, so it was not copied: " + bad[self.path(source, f[i])]) for f in files if self.path(source, f[i]) in bad]
        need = sum(f[2] for f in good)
        free = shutil.disk_usage(long(self.b[target])).free
        if need + (64 << 20) > free:
            raise OSError(28, f"there is not enough space: {size(need)} is needed and {size(free)} is free. Nothing was copied")
        meter, drive = Meter(self.say, "Bringing back" if back else "Copying", sum(f[2] for f in good)), self.drive(target)
        stamp = datetime.datetime.now().strftime("%Y-%m-%d %H%M%S")
        try:
            for f in good:
                a, name = self.path(source, f[i]), f[j] or f[i]
                b = self.path(target, name)
                meter.name = os.path.basename(a)
                if self.drive(target) != drive:  # without this, the folder would be made again on another drive
                    raise OSError(0, f"{self.b[target]} is no longer there. The files copied so far are complete")
                try:
                    was = copy(a, b, self.halt, meter.add, os.path.join(self.b[target], ASIDE, stamp, name) if replace else None, self.b[target])
                    self.known[system.same(name if back else f[0])] = was
                    done += 1
                except OSError as e:
                    failed.append((a, e.strerror or str(e)))
                    self.both()
        finally:
            save_book(self.b, self.known)
        return done, failed

    def back_up(self):
        """Compares, and copies what is missing."""
        look = self.compare()
        if look.empty:
            raise OSError(0, "this backup is now empty, although files were copied there before. Is this the right drive or folder? To fill it again, use Compare and then \"Copy to the backup\"")
        for p in look.old:  # copies that were cut off, by a power failure for example. A day old, so nobody is writing them
            try:
                if time.time() - os.path.getmtime(p) > 86400:
                    os.unlink(p)
            except OSError:
                pass
        done, failed = self.transfer(look.missing) if look.missing else (0, [])
        if done:
            look = self.compare()
        return look, done, failed


class Meter:
    def __init__(self, say, word, total):
        self.say, self.word, self.total, self.done, self.began, self.last, self.name, self.lock, self.speed = say, word, total, 0, time.time(), 0, "", threading.Lock(), progress.Speed()

    def add(self, n):
        with self.lock:
            self.done += n
            if time.time() - self.last < .2:
                return
            self.last = time.time()
        spent = self.last - self.began
        left = f", about {clock(spent * (self.total - self.done) / self.done)} left" if spent > 2 and self.done < self.total else ""
        speed = self.speed.text(spent, self.done)
        self.say("part", self.done, self.total, f"{self.word}: {size(self.done)} of {size(self.total)}{speed and ', ' + speed}{left}" + (f"   {self.name}" if self.name else ""))


# -- the window
GROUPS = (("missing", "Missing from the backup"), ("different", "Different or damaged"), ("only", "Only in the backup"), ("errors", "Could not be read"), ("same", "Identical on both sides"))


class Backups(Window):
    MOST = 3000  # rows in a group

    def __init__(self, root, exe):
        super().__init__(root, "Backup to a server or drive", "980x640")
        self.exe, self.work, self.look, self.got, self.rows, self.then = exe, None, None, collections.deque(), {}, None
        self.note("Copies your archive to a server, a network drive or another disk, and shows what is missing or damaged there. Every copy is read again and compared. "
                  "Nothing is ever deleted or overwritten: if a file has to be replaced by a good one, it is moved to the folder \"" + ASIDE + "\".")
        self.list = self.table(self.body, (("Backup", 280), ("Last time", 120), ("Result", 260)), ("This computer", 270), 4, "browse")
        self.list.access_name = "Backups"
        for c in ("Backup", "Last time", "Result"):
            self.list.heading(c, anchor="w")
            self.list.column(c, anchor="w", stretch=c != "Last time")
        self.list.bind("<Double-1>", lambda e: self.list.identify_row(e.y) and self.edit())
        self.list.bind("<<TreeviewSelect>>", lambda e: self.changed())
        self.tip = Tip(self.list, lambda row, column: "" if self.tip.fits(row, column, 30 if column == "#0" else 8) else self.list.item(row, "text") if column == "#0" else self.list.set(row, column))
        r = self.row()
        self.buttons = {}
        for name, text, do in (("new", "New backup...", lambda: self.edit(True)), ("change", "Change...", self.edit), ("remove", "Remove from the list", self.remove)):
            self.buttons[name] = ttk.Button(r, text=text, command=do)
            self.buttons[name].pack(side="left", padx=(0, 6))
        self.buttons["now"] = ttk.Button(r, text="Back up now", command=lambda: self.start("back_up"))
        self.buttons["now"].pack(side="right")
        self.buttons["deep"] = ttk.Button(r, text="Check every byte", command=lambda: self.start("compare", True))
        self.buttons["deep"].pack(side="right", padx=6)
        self.buttons["compare"] = ttk.Button(r, text="Compare", command=lambda: self.start("compare"))
        self.buttons["compare"].pack(side="right")
        self.files = self.table(self.body, (("Size", 90), ("Status", 330)), ("File", 480), 10)
        self.files.access_name = "Files of this backup"
        self.files.heading("Status", anchor="w")
        self.files.column("Status", anchor="w", stretch=True)
        self.files.bind("<<TreeviewSelect>>", lambda e: self.name())
        self.tip2 = Tip(self.files, lambda row, column: "" if column == "#1" or self.tip2.fits(row, column, 50 if column == "#0" else 8) else self.files.item(row, "text") if column == "#0" else self.files.set(row, column))
        r = self.row()
        for name, text, do in (("copy", "Copy to the backup", self.copy), ("bring", "Bring back", self.bring), ("good", "Replace with the good one", self.repair)):
            self.buttons[name] = ttk.Button(r, text=text, command=do)
            self.buttons[name].pack(side="left", padx=(0, 6))
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.buttons["stop"] = ttk.Button(r, text="Stop", command=self.stop)
        self.buttons["stop"].pack(side="right", padx=6)
        self.bar = ttk.Progressbar(self.body)
        self.bar.pack(fill="x", pady=(8, 2))
        self.status = tk.StringVar(self, "")
        self.line = ttk.Label(self.body, textvariable=self.status, wraplength=940, justify="left")
        self.line.live = True
        self.line.pack(anchor="w")
        progress.turn(self.line, lambda: self.work)
        self.show()
        self.poll()

    # -- the list of backups
    def show(self, chosen=None):
        self.all = load()
        chosen = chosen or next(iter(self.list.selection()), None)
        self.list.delete(*self.list.get_children())
        for b in self.all:
            self.list.insert("", "end", iid=b["id"], text=b["here"], values=(b["there"], b["last"] or "never", b["result"]))
        rows = self.list.get_children()
        if rows:
            self.list.selection_set(chosen if chosen in rows else rows[0])
            self.list.focus(self.list.selection()[0])
        else:
            self.status.set("Start with \"New backup...\" and choose the folder of your archive and a folder on the server.")
        self.changed()

    def chosen(self):
        return next((b for b in self.all if b["id"] in self.list.selection()), None)

    def changed(self):
        if self.work and self.list.exists(self.work.b["id"]):  # the choice stays while it works
            if self.list.selection() != (self.work.b["id"],):
                self.list.selection_set(self.work.b["id"])
            return
        if self.look and (not self.chosen() or self.look[0] != self.chosen()["id"]):
            self.fill(None)
        self.name()

    def edit(self, fresh=False):
        b = new() if fresh else self.chosen()
        if b and not self.work:
            Edit(self, dict(b), fresh)

    def keep(self, b, old):
        self.look = None
        self.files.delete(*self.files.get_children())
        self.rows = {}
        with options.alone("backups"):
            save([x for x in load() if x["id"] != old] + [b])
        self.show(b["id"])

    def remove(self):
        b = self.chosen()
        if b and not self.work and messagebox.askyesno("Backup", f"Remove this backup from the list?\n\n{b['here']}\n{b['there']}\n\nAll files stay where they are, on this computer and in the backup.", parent=self):
            with options.alone("backups"):
                save([x for x in load() if x["id"] != b["id"]])
            if os.path.exists(book(b)):
                os.unlink(book(b))
            self.fill(None)
            self.show()

    # -- work
    def start(self, what, *args, then=None):
        b = self.chosen()
        if b and not self.work:
            self.then = then
            self.bar.configure(value=0)
            self.work = Work(self.exe, b, lambda *e: self.got.append(e)).begin(what, *args)
            self.name()

    def stop(self):
        if self.work:
            self.work.stop()
            self.buttons["stop"].configure(state="disabled")
            self.status.set("Stopping...")

    def poll(self):
        if not self.winfo_exists():
            return
        try:
            last = None
            while self.got:
                e = self.got.popleft()
                if e[0] == "end":
                    self.done(e[1], e[2])
                    last = None
                else:
                    last = e
            if last and self.work and not self.work.halt.is_set():
                if last[0] == "part":
                    self.bar.configure(maximum=max(1, last[2]), value=last[1])
                self.status.set(last[-1])
        finally:
            self.after(100, self.poll)

    def done(self, error, r):
        what, b = self.work.todo[0], self.work.b
        self.work = None
        self.bar.configure(value=0)
        if error:
            self.note_down(b, error)
            self.status.set(error)
            self.name()
            return
        if what == "transfer":
            n, failed = r
            text = f"{n} file(s) copied, and every copy was read again." + self.why(failed)
            self.before = text
            self.start("compare")  # what is it like now?
            return
        copied, failed = "", []
        if what == "back_up":
            r, n, failed = r
            copied = f"{n} file(s) copied, and every copy was read again. " if n else "Nothing was missing. " if not failed else ""
        text = r.text() + "."
        self.note_down(b, r.text())
        self.fill((b["id"], r))
        before, self.before = getattr(self, "before", ""), ""
        self.status.set((before + " " if before else "") + copied + "Now: " + text + self.why(failed))

    def why(self, failed):
        return f"\n{len(failed)} could not be copied. {os.path.basename(failed[0][0])}: {failed[0][1].rstrip('.')}." if failed else ""

    def note_down(self, b, text):
        with options.alone("backups"):
            all = load()
            for x in all:
                if x["id"] == b["id"]:
                    x["last"], x["result"] = datetime.datetime.now().strftime("%Y-%m-%d %H:%M"), text
                    self.list.set(x["id"], "Last time", x["last"])
                    self.list.set(x["id"], "Result", text)
            save(all)
        self.all = all

    # -- the files
    def fill(self, look):
        self.look = look
        self.files.delete(*self.files.get_children())
        self.rows = {}
        if not look:
            return
        for name, title in GROUPS:
            l = getattr(look[1], name)
            if not l:
                continue
            total = size(sum(x[2] for x in l)) if name != "errors" else ""
            top = self.files.insert("", "end", text=f"{title} ({len(l)})", values=(total, ""), open=name in ("missing", "different", "errors"))
            self.rows[top] = (name, None)
            for x in l[:self.MOST]:
                if name == "errors":
                    row = self.files.insert(top, "end", text=x, values=("", ""))
                else:
                    row = self.files.insert(top, "end", text=x[0] or x[1], values=(size(x[2]), x[3] if len(x) > 3 else ""))
                self.rows[row] = (name, x)
            if len(l) > self.MOST:
                self.rows[self.files.insert(top, "end", text=f"... and {len(l) - self.MOST} more")] = (name, None)
        self.name()

    def those(self, name):
        """The chosen files of a group. All of them if nothing is chosen, or its heading."""
        if not self.look:
            return []
        all, chosen = getattr(self.look[1], name), [self.rows[r] for r in self.files.selection() if r in self.rows]
        if not chosen or (name, None) in chosen:
            return all
        return [x for n, x in chosen if n == name]

    def mendable(self):
        """[(file, back)]: pairs of which exactly one is good."""
        return [(x, x[3].startswith("yours")) for x in self.those("different") if x[3].startswith(("yours", "the backup is damaged", "changed here"))]

    def name(self):
        """What the buttons can do now, and for how many files."""
        free, b = not self.work, self.chosen()
        for k in ("new", "change", "remove", "compare", "deep", "now"):
            self.buttons[k].configure(state="normal" if free and (b or k == "new") else "disabled")
        for k, text, n in (("copy", "Copy to the backup", len(self.those("missing"))), ("bring", "Bring back", len(self.those("only"))), ("good", "Replace with the good one", len(self.mendable()))):
            self.buttons[k].configure(text=text + (f" ({n})" if n else ""), state="normal" if free and n else "disabled")
        self.buttons["stop"].configure(state="disabled" if free else "normal")

    def copy(self):
        self.start("transfer", self.those("missing"))

    def bring(self):
        l = self.those("only")
        if l and messagebox.askyesno("Backup", f"Copy {len(l)} file(s), {size(sum(x[2] for x in l))}, from the backup to this computer?\n\n{self.chosen()['here']}", parent=self):
            self.start("transfer", l, True)

    def repair(self):
        """One direction at a time: first what is damaged on the backup."""
        l = self.mendable()
        to = [x for x, back in l if not back]
        back = not to
        todo = to or [x for x, _ in l]
        if todo and messagebox.askyesno("Backup", f"{len(todo)} file(s) {'on this computer' if back else 'in the backup'} are damaged{'' if back else ' or older'}, but the other copy is good.\n\nReplace them with the good copy? "
                                        f"The files that are there now are kept in the folder \"{ASIDE}\"" + (" on this computer." if back else " in the backup."), parent=self):
            self.start("transfer", todo, back, True)

    def destroy(self):
        if self.work:
            if not messagebox.askyesno("Backup", "The backup is still running. Stop it and close?\n\nThe files copied so far are complete, and the next backup continues with the rest.", parent=self):
                return
            if self.work:
                self.work.stop()
        super().destroy()


class Edit(tk.Toplevel):
    def __init__(self, parent, b, fresh):
        super().__init__(parent)
        self.parent, self.b, self.was = parent, b, (b["here"], b["there"])
        self.title("New backup" if fresh else "Change the backup")
        self.resizable(False, False)
        self.transient(parent)
        f = ttk.Frame(self, padding=12)
        f.pack()
        self.vars = {}
        for name, text in (("here", "Folder of your archive on this computer:"), ("there", "Folder of the backup, for example " + ("\\\\server\\photos or X:\\Photos:" if WINDOWS else "/media/you/Backup or /mnt/server/photos:"))):
            self.vars[name] = tk.StringVar(self, b[name])
            ttk.Label(f, text=text).pack(anchor="w", pady=(6, 2))
            r = ttk.Frame(f)
            r.pack(fill="x")
            e = ttk.Entry(r, textvariable=self.vars[name], width=66)
            e.access_name = text
            e.pack(side="left", padx=(0, 6))
            style.path_field(e, self.vars[name])
            c = ttk.Button(r, text="Choose...", command=lambda name=name: self.choose(name))
            c.access_name = "Choose: " + text
            c.pack(side="left")
        self.all = tk.IntVar(self, b["all"])
        ttk.Checkbutton(f, text="Also copy all other files in this folder", variable=self.all).pack(anchor="w", pady=(10, 0))
        ttk.Label(f, style="Grey.TLabel", wraplength=520, justify="left", text="On (safest): copies everything in the folder, including originals and the small files that Lightroom and other programs keep next to photos (.xmp). "
                  "Off: copies only .fka and .arwz files. Everything else then has no backup.").pack(anchor="w", padx=20)
        r = ttk.Frame(f)
        r.pack(fill="x", pady=(12, 0))
        ttk.Button(r, text="Cancel", command=self.destroy).pack(side="right")
        ttk.Button(r, text="Save", command=self.apply).pack(side="right", padx=6)
        style.near(self, parent)
        self.grab_set()

    def choose(self, name):
        if d := filedialog.askdirectory(parent=self, initialdir=self.vars[name].get() or None):
            self.vars[name].set(os.path.normpath(d))

    def apply(self):
        for name, v in self.vars.items():
            p = v.get().strip().strip('"').strip()
            self.b[name] = (os.path.abspath(p) if os.path.isabs(p) else os.path.normpath(p)) if p else ""
        self.b["all"] = self.all.get()
        error = wrong(self.b) or next((f"This is not a full path: {self.b[k]}" for k in ("here", "there") if not os.path.isabs(self.b[k])), "")
        if not error and not reach(self.b["here"]):
            error = f"This folder does not exist: {self.b['here']}"
        if error:
            messagebox.showwarning("Backup", error, parent=self)
            return
        if one_drive(self.b) and not messagebox.askyesno(
                "Backup", "Both folders are on the same drive. If that drive fails, you lose both.\n\nUse it anyway?", icon="warning", default="no", parent=self):
            return
        if not reach(self.b["there"]):
            if not messagebox.askyesno("Backup", f"This folder does not exist at the moment:\n\n{self.b['there']}\n\nCreate it? If the server is off, choose No and try again later.", parent=self):
                return
            try:
                os.makedirs(long(self.b["there"]))
            except OSError as e:
                messagebox.showerror("Backup", f"It can't be created: {e.strerror}", parent=self)
                return
        old = self.b["id"]
        if (self.b["here"], self.b["there"]) != self.was:  # another backup: what was written down doesn't hold for it
            self.b["id"], self.b["last"], self.b["result"] = new()["id"], "", ""
        self.destroy()
        self.parent.keep(self.b, old)
