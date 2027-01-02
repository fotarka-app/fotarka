"""The second copy of what phones sent: every file that was received also goes to another folder, for example on a server. Nothing here needs a window.

A file is only copied when it is complete here, and packed if it is to be packed. The copy is read again from the server before it gets its name. What couldn't be copied
stays on a list, also when Fotarka is closed: a server that is off gets everything later. Nothing there is ever written over or deleted."""
import collections, contextlib, json, os, re, threading
import backup, options, system
from backup import digest, long
from catalogue import original

TODO = os.path.join(options.FOLDER, "phone_copies.txt")
THERE = os.path.join(options.FOLDER, "phone_second.txt")


def lines(path):
    """Our lists have one entry in each line. A line that was cut off, by a power failure for example, is left out."""
    with contextlib.suppress(OSError), open(path, encoding="utf-8") as f:
        for l in f:
            with contextlib.suppress(ValueError):
                if isinstance(e := json.loads(l), list):
                    yield e


def add_lines(path, all, sure=False):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "a", encoding="utf-8", newline="\n") as f:
        f.write("".join("\n" + json.dumps(e) for e in all))  # first the end of the line before: it may have been cut off
        if sure:
            f.flush()
            os.fsync(f.fileno())


def within(path, top):
    return system.same(path).startswith(system.same(os.path.join(top, "")))


def make(top, folder):
    """Makes a folder in another one. That one isn't made: if it isn't there, its drive or server is away, and the files would go to a wrong place."""
    if not os.path.isdir(long(top)):
        raise FileNotFoundError(2, f"{top} can't be reached")
    at = top
    for part in filter(None, folder[len(top):].split(os.sep)):
        at = os.path.join(at, part)
        try:
            os.mkdir(long(at))
        except FileExistsError:
            if not os.path.isdir(long(at)):
                raise


def called(top):
    """The name of a folder, also of a whole drive or of what a server shares."""
    from phone import clean
    return clean(re.split(r"[\\/]", top.rstrip("\\/"))[-1].replace(":", ""), "Files")


class Places:
    """Where an original is, by its size and checksum. Kept between two times; the last entry counts."""
    def __init__(self, path):
        self.path, self.all, self.lock, n = path, {}, threading.Lock(), 0
        for e in lines(path):
            n += 1
            if len(e) == 3 and type(e[0]) is int and isinstance(e[1], str) and isinstance(e[2], str):
                self.all[e[0], e[1]] = e[2]
        if n > 2 * len(self.all) + 1000:
            with contextlib.suppress(OSError):
                options.write(path, "".join(json.dumps([*k, v]) + "\n" for k, v in self.all.items()))

    def get(self, size, sha):
        with self.lock:
            return self.all.get((size, sha))

    def put(self, *entries):
        with self.lock:
            new = [e for e in entries if self.all.get(e[:2]) != e[2]]
            self.all.update({e[:2]: e[2] for e in new})
            if new:
                with contextlib.suppress(OSError):
                    add_lines(self.path, new)


class Second:
    """Makes the copies, one after the other. `server` is the one of phone.py: its settings say where."""
    def __init__(self, server):
        self.server, self.lock, self.wake, self.again = server, threading.RLock(), threading.Event(), threading.Event()
        self.there, self.todo, self.trouble, self.now, self.empty = Places(THERE), collections.OrderedDict(), "", None, False
        self.coming = {}  # see promise
        with options.alone("phone copies"):
            for e in lines(TODO):
                if all(isinstance(x, str) for x in e):
                    self.todo.update([e]) if len(e) == 2 else self.todo.pop(e[0], None) if len(e) == 1 else None
            self.keep()
        threading.Thread(target=self.run, daemon=True).start()

    def keep(self):
        """The list, as short as it can be."""
        with contextlib.suppress(OSError):
            if all := [*self.todo.items(), *self.coming.items()]:
                options.write(TODO, "".join(json.dumps(e) + "\n" for e in all))
            elif os.path.exists(TODO):
                os.unlink(TODO)

    def note(self, all):
        with contextlib.suppress(OSError), options.alone("phone copies"):
            add_lines(TODO, all, True) if self.todo or self.coming else self.keep()

    @property
    def folder(self):
        return self.server.values["copy"]

    def rel(self, path):
        """Where a file goes in the second folder: into a folder that is called like the main one, and there to the same place."""
        v = self.server.values
        for top in sorted(filter(None, [v["folder"], *v["also"]]), key=len, reverse=True):
            if within(path, top):
                return os.path.join(called(top), path[len(os.path.join(top, "")):])
        return os.path.join(called(os.path.dirname(path)), os.path.basename(path))

    def add(self, *paths):
        if not self.folder or not paths:
            return
        with self.lock:
            new = [(p, self.rel(p)) for p in paths if p not in self.todo]
            self.todo.update(new)
            there = {p: self.coming.pop(p, None) for p in paths}
            self.note([e for e in new if there[e[0]] != e[1]])
        self.wake.set()

    def promise(self, path):
        """This file gets its name in a moment, and then `add` is called. It is on the list before, so that it isn't forgotten if everything ends right between the two."""
        if self.folder:
            with self.lock:
                self.coming[path] = self.rel(path)
                self.note([(path, self.coming[path])])

    def never(self, path):
        """It didn't get that name."""
        with self.lock:
            if self.coming.pop(path, None) and path not in self.todo:
                self.note([[path]])

    def change(self):
        """Another folder was chosen, or the same one again: whoever does that wants it now."""
        self.empty = True
        if not self.folder:
            with self.lock:
                self.todo.clear()
                self.note([])
        self.trouble = ""
        self.wake.set(), self.again.set()

    def missing(self, stop):
        """What is in the main folder and not in the second one: [(path, bytes)]. Looks at names, sizes and dates only."""
        from phone import COMING
        top, out = self.server.folder, []
        for folder, dirs, files in options.walk(top):
            dirs[:] = [d for d in dirs if d.lower() not in options.CACHE_NAMES and d != COMING and not os.path.islink(os.path.join(folder, d)) and not os.path.isjunction(os.path.join(folder, d))]
            for f in files:
                if stop.is_set():
                    return []
                if f.lower() in backup.JUNK:
                    continue
                p = os.path.join(folder, f)
                with contextlib.suppress(OSError, UnicodeEncodeError):
                    s = os.stat(long(p))
                    with contextlib.suppress(OSError):
                        t = os.stat(long(os.path.join(self.folder, self.rel(p))))
                        if t.st_size == s.st_size and abs(t.st_mtime - s.st_mtime) <= 2:
                            continue
                    out.append((p, s.st_size))
        return out

    # -- the work
    def away(self, where):
        """Why nothing can be copied now."""
        if not os.path.isdir(long(where)):
            return f"{where} can't be reached. The copies are made when it is there again."
        with os.scandir(long(where)) as d:  # a drive that isn't connected can leave an empty folder on Linux and macOS
            empty = next(d, None) is None
        if empty and not self.empty:
            with self.there.lock:
                before = any(within(p, where) for p in self.there.all.values())
            if before:
                return f"{where} is empty now, although files were copied there before. Is it the right drive? If so, choose it again."
        self.empty = False
        return ""

    def run(self):
        halt, failed, rest = self.server.halt, 0, 5
        while not halt.is_set():
            with self.lock:
                job = next(iter(self.todo.items()), None)
            where = self.folder
            if not job or not where:
                self.now, self.trouble = None, ""
                self.wake.wait()
                self.wake.clear()
                continue
            try:
                why = self.away(where)
                if not why:
                    self.now = job[0]
                    to = self.one(where, *job)
                    with self.lock:
                        self.todo.pop(job[0], None)
                        self.note([job[:1]])
                    failed, rest, self.trouble = 0, 5, ""
                    self.server.tell("copied", job[0], to)
                    continue
            except backup.Stopped:
                return  # it stays on the list
            except Exception as e:
                why = f"{os.path.basename(job[0])} isn't copied yet: {getattr(e, 'strerror', None) or e}"
                failed += 1
                with self.lock:
                    if job[0] in self.todo:
                        self.todo.move_to_end(job[0])
                    if failed < len(self.todo) and getattr(e, "errno", 0) != 28:
                        continue  # the others first
            self.now, self.trouble, failed = None, why, 0
            self.again.wait(rest)
            self.again.clear()
            rest = min(rest * 2, 300)

    def one(self, where, path, rel):
        """Copies one file, and remembers where its original is now. Returns the copy, or None if the file isn't here any more."""
        halt = self.server.halt
        source = next((q for q in (path, *(path + e for e in options.PACKED)) if os.path.isfile(long(q))), None)
        if not source:
            top = path[:-len(os.path.join("", *re.split(r"[\\/]" if system.WINDOWS else "/", rel)[1:]))].rstrip("\\/")
            if os.path.isdir(long(os.path.join(top, ""))):
                return None  # somebody moved or deleted it: that isn't our business
            raise OSError(2, "the folder that it is in can't be reached")
        rel += source[len(path):]
        folder, name = os.path.split(os.path.join(where, rel))
        end = os.path.splitext(name)[1] if options.packed(name) else ""
        stem, kind = os.path.splitext(name[:len(name) - len(end)])
        mine = None  # the checksum, if it is needed
        for k in range(1, 100000):
            to = os.path.join(folder, stem + (f" ({k})" if k > 1 else "") + kind + end)
            if not os.path.lexists(long(to)):
                make(where, folder)
                sha = backup.copy(source, to, halt)[2]
                break
            if os.path.isfile(long(to)) and os.path.getsize(long(to)) == os.path.getsize(long(source)):
                mine = mine or digest(source, halt, fresh=True)
                if digest(to, halt, fresh=True) == mine:
                    sha = mine.hex()
                    break
        if o := original(long(to)) if end else (os.path.getsize(long(to)), sha):
            self.there.put((*o, to))
        return to

    def sure(self, path, size, sha):
        """Reads the copy of a file again, completely. Returns why the phone should keep its own, or nothing."""
        where = self.folder
        if not os.path.isdir(long(where)):
            return "The second folder can't be reached now, so the copy there can't be checked."
        for p in dict.fromkeys(q for q in (self.there.get(size, sha), os.path.join(where, self.rel(path))) if q and within(q, where)):
            with contextlib.suppress(OSError):
                if self.server.right(p, size, sha):
                    self.there.put((size, sha, p))
                    return ""
        self.add(path)
        return "There is no good copy in the second folder yet. It is being made now."
