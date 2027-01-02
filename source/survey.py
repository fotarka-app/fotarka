"""Two windows of the Tools menu: a test with the user's own photos, and what in a folder is not packed yet."""
import collections, hashlib, os, shutil, subprocess, tempfile, threading, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
import jobs, options, progress, style, system
from system import HIDE
from tools import HISTORY, Estimate, Tip, Window, clock, lines

size = style.size


class Stopped(Exception):
    pass


def digest(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").digest()


def walk(top, values, stop, tell=lambda n: None, bad=None):
    """All files in a folder that Fotarka could pack by its options, and packed ones: (path, bytes)."""
    wanted, n = options.kinds(values), 0
    for folder, dirs, files in options.walk(top, onerror=lambda e: bad is not None and bad.append(f"{e.filename}: {e.strerror}")):
        dirs[:] = [d for d in dirs if d.lower() not in options.CACHE_NAMES]
        for f in files:
            if stop.is_set():
                raise Stopped
            p = os.path.join(folder, f)
            if f.lower().endswith(wanted):
                try:
                    p.encode()
                    b = os.path.getsize(p)
                    if options.packed(f) or not options.is_text(p):
                        n += 1
                        yield p, b
                except (OSError, UnicodeEncodeError) as e:
                    if bad is not None:
                        bad.append(f"{p.encode(errors='replace').decode()}: {getattr(e, 'strerror', None) or 'the name has a broken letter'}")
        tell(n)


def kind(path):
    return os.path.splitext(path)[1][1:].upper()


class Worker(Window):
    """A window with work in the background, that says things with self.say and can be stopped."""
    def __init__(self, *args):
        super().__init__(*args)
        self.halt, self.got, self.busy, self.proc = threading.Event(), collections.deque(), False, None

    def say(self, *e):
        self.got.append(e)

    def begin(self, work, *args):
        self.halt.clear()
        self.got.clear()
        self.busy = True

        def run():
            try:
                self.say("end", work(*args))
            except Stopped:
                self.say("stopped",)
            except Exception as e:
                self.say("error", getattr(e, "strerror", None) or f"{type(e).__name__}: {e}")
        threading.Thread(target=run, daemon=True).start()
        self.poll()

    def poll(self):
        if not self.winfo_exists():
            return
        while self.got:
            e = self.got.popleft()
            if e[0] in ("end", "stopped", "error"):
                self.busy = False
            getattr(self, "on_" + e[0])(*e[1:])
        if self.busy:
            self.after(100, self.poll)

    def engine(self, *args, files, env=None):
        """Runs fka.exe for these files and gives its lines."""
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(f"{a}\t{b}\n" for a, b in files)
        self.proc = p = subprocess.Popen([self.exe, args[0], "--lines", *args[1:], "--list", name], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                         encoding="utf-8", errors="replace", creationflags=HIDE, env={**os.environ, **(env or {})})
        try:
            if self.halt.is_set():
                self.close_input()
            for l in p.stdout:
                yield l.rstrip("\n").split("\t")
            p.wait()
        finally:
            self.close_input()
            p.wait()
            options.gone(name)
        if self.halt.is_set():
            raise Stopped

    def close_input(self):
        options.hush(self.proc)

    def stop(self):
        self.halt.set()
        if self.proc and self.proc.poll() is None:
            self.close_input()

    def destroy(self):
        self.stop()
        super().destroy()


# -- test with own photos
class Trial(Worker):
    """Packs copies in a temporary folder, restores them there, and compares every byte with the original. Nothing else is written."""
    MOST = {"3 files": 3, "10 files": 10, "50 files": 50, "all files": 0}
    AT_ONCE = 4 << 30  # so that a large folder doesn't fill the temporary drive

    def __init__(self, root, exe, values, threads, folder=None):
        super().__init__(root, "Test with your own photos", "960x560")
        self.exe, self.values, self.threads, self.sums, self.bad = exe, values, threads, {}, []
        self.note("Packs copies of your files in a temporary folder, restores them there, and compares every byte with your original. Your files are only read, and the copies are deleted afterwards. "
                  "\"Copy the result\" gives you a text with cameras and numbers, but without file or folder names.")
        r = self.row()
        self.folder = tk.StringVar(self, folder or "")
        ttk.Label(r, text="Folder:").pack(side="left")
        e = ttk.Entry(r, textvariable=self.folder)
        e.access_name = "Folder with your photos"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.folder)
        ttk.Button(r, text="Choose...", command=self.choose).pack(side="left")
        r = self.row()
        ttk.Label(r, text="Files to test per file type and camera:").pack(side="left")
        self.most = tk.StringVar(self, "10 files")
        c = ttk.Combobox(r, textvariable=self.most, values=list(self.MOST), state="readonly", width=12)
        c.access_name = "How many files per file type and camera"
        c.pack(side="left", padx=6)
        self.go = ttk.Button(r, text="Start the test", command=self.start)
        self.go.pack(side="left", padx=6)
        self.tree = self.table(self.body, (("Tested", 70), ("Identical", 80), ("Wrong", 70), ("Left as is", 80), ("Before", 90), ("After", 90), ("Size left", 80)), ("File type and camera", 300))
        self.tree.access_name = "Result for each file type and camera"
        self.bar = ttk.Progressbar(self.body)
        self.bar.pack(fill="x", pady=(6, 2))
        self.status = tk.StringVar(self, "Choose a folder with photos or videos from your camera.")
        l = ttk.Label(self.body, textvariable=self.status, justify="left", wraplength=900)
        progress.turn(l, lambda: self.busy)
        l.live = True
        l.pack(anchor="w")
        r = self.row()
        self.copier = ttk.Button(r, text="Copy the result", command=self.copy, state="disabled")
        self.copier.pack(side="left")
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.stopper = ttk.Button(r, text="Stop", command=self.stop, state="disabled")
        self.stopper.pack(side="right", padx=6)

    def choose(self):
        if d := filedialog.askdirectory(parent=self, initialdir=self.folder.get() or None):
            self.folder.set(os.path.normpath(d))

    def start(self):
        top = self.folder.get().strip().strip('"')
        if not os.path.isdir(top):
            messagebox.showinfo("Test with your own photos", "Choose a folder first.", parent=self)
            return
        self.sums, self.bad = {}, []
        self.tree.delete(*self.tree.get_children())
        self.go.configure(state="disabled")
        self.copier.configure(state="disabled")
        self.stopper.configure(state="normal")
        self.began = time.time()
        self.begin(self.work, top, self.MOST[self.most.get()])

    # in the background
    def work(self, top, most):
        self.say("status", "Looking for photos and videos...")
        files = [(p, b) for p, b in walk(top, self.values, self.halt, lambda n: self.say("status", f"{n} file(s) found"), self.bad) if b and not options.packed(p)]
        names = {}
        for e in self.engine("camera", files=[(p, p) for p, _ in files]) if files else ():
            if e[0] == "camera":
                names[e[1]] = e[2]
                if len(names) % 50 == 0:
                    self.say("status", f"Identifying the cameras: {len(names)} of {len(files)}")
        groups = {}
        for p, b in files:
            groups.setdefault((kind(p), names.get(p, "")), []).append((b, p))
        picks = []
        for g, l in sorted(groups.items()):
            l.sort()  # small and large ones, evenly
            n = min(most or len(l), len(l))
            picks += [(g, p, b) for b, p in (l[(2 * k + 1) * len(l) // (2 * n)] for k in range(n))]
        self.say("many", sum(p[2] for p in picks))
        base = tempfile.mkdtemp(prefix="fotarka_trial_")
        try:
            while picks:
                part = [picks.pop(0)]
                while picks and sum(p[2] for p in part) + picks[0][2] < self.AT_ONCE:
                    part.append(picks.pop(0))
                self.some(base, part)
        finally:
            shutil.rmtree(base, ignore_errors=True)

    def some(self, base, part):
        need, free = 2 * sum(p[2] for p in part), shutil.disk_usage(base).free
        if need + (1 << 30) > free:
            raise OSError(28, f"There is not enough space in the temporary folder: {size(need)} is needed and {size(free)} is free")
        packed, back = os.path.join(base, "packed"), os.path.join(base, "back")
        own = {"FOTARKA_SETTINGS": os.path.join(base, "settings")}  # so that the test isn't counted in the statistics
        os.makedirs(own["FOTARKA_SETTINGS"], exist_ok=True)
        was, todo, info = {}, {}, {}
        for k, (g, p, b) in enumerate(part):
            if self.halt.is_set():
                raise Stopped
            try:
                was[p] = (digest(p), os.stat(p).st_mtime_ns)
            except OSError as e:
                self.say("result", g, b, 0, "wrong", f"{p}: {e.strerror}")
                continue
            todo[p], info[p] = f"{k}{os.path.splitext(p)[1]}", (g, b)
        made = {}
        for e in self.engine("pack", "--threads", self.threads, "-o", packed, files=todo.items(), env=own) if todo else ():
            if e[0] == "ok":
                made[e[1]] = (e[5], int(e[3]))
            elif e[0] == "keep":
                self.say("result", *info.pop(e[1]), 0, "kept", "")
            elif e[0] == "fail":
                self.say("result", *info.pop(e[1]), 0, "wrong", f"{e[1]}: {e[2]}")
            if e[0] in ("ok", "keep", "fail"):
                self.say("doing", os.path.basename(e[1]))
        errors = {}
        for e in self.engine("unpack", "--threads", self.threads, "-o", back, files=[(q, todo[p] + ".fka") for p, (q, _) in made.items()], env=own) if made else ():
            if e[0] == "fail":
                errors[e[1]] = e[2]
        for p, (g, b) in info.items():
            if self.halt.is_set():
                raise Stopped
            why, n = "", 0
            if p not in made:
                why = f"{system.FKA} stopped before it had finished"
            else:
                q, n = made[p]
                try:
                    r = os.path.join(back, todo[p])
                    if q in errors:
                        why = errors[q]
                    elif digest(r) != was[p][0]:
                        why = "THE RESTORED FILE IS NOT THE SAME"
                    elif (digest(p), os.stat(p).st_mtime_ns) != was[p]:
                        why = "the original changed during the test"
                except OSError as e:
                    why = e.strerror or str(e)
            self.say("result", g, b, n, "wrong" if why else "good", f"{p}: {why}" if why else "")
        for f in (packed, back):
            shutil.rmtree(f, ignore_errors=True)

    # in the window
    def on_status(self, text):
        self.status.set(text)

    def on_doing(self, name):
        self.status.set(f"Testing: {name}")

    def on_many(self, n):
        self.bar.configure(maximum=max(1, n), value=0)

    def on_result(self, g, before, after, how, why):
        s = self.sums.setdefault(g, dict(good=0, wrong=0, kept=0, before=0, after=0))
        s[how] += 1
        if how == "good":
            s["before"] += before
            s["after"] += after
        if why:
            self.bad.append(why)
        self.bar.configure(value=float(self.bar.cget("value")) + before)
        row = "\t".join(g)
        if not self.tree.exists(row):
            self.tree.insert("", "end", iid=row, text=" ".join(g).strip())
            self.tree.move(row, "", sorted(self.tree.get_children() + ()).index(row))
        self.tree.item(row, values=self.cells(s))

    def cells(self, s):
        left = f"{100 * s['after'] / s['before']:.1f}%" if s["before"] else ""
        return s["good"] + s["wrong"] + s["kept"], s["good"], s["wrong"], s["kept"], size(s["before"]) if s["before"] else "", size(s["after"]) if s["before"] else "", left

    def total(self):
        t = collections.Counter()
        for s in self.sums.values():
            t.update(s)
        return t

    def finish(self, words):
        self.go.configure(state="normal")
        self.stopper.configure(state="disabled")
        self.bar.configure(value=0)
        t = self.total()
        n = t["good"] + t["wrong"] + t["kept"]
        if n:
            self.copier.configure(state="normal")
            words += f"{n} file(s) tested in {clock(time.time() - self.began)}: {t['good']} restored identically, {t['wrong']} went wrong" + (f", {t['kept']} left unchanged because packing doesn't make them smaller" if t["kept"] else "") + "."
        self.status.set(words + ("\n" + "\n".join(self.bad[:3]) + (f"\n... and {len(self.bad) - 3} more" if len(self.bad) > 3 else "") if self.bad else ""))

    def on_end(self, _):
        self.finish("" if self.sums else "There are no photos or videos to test in this folder. ")

    def on_stopped(self):
        self.finish("Stopped. ")

    def on_error(self, text):
        self.finish(f"The test could not continue: {text}. ")

    def text(self):
        """For somebody else: no names of files or folders."""
        out = [f"{self.version}, test with my own files", "File type and camera | tested | identical | wrong | left as is | before | after | size left"]
        out += [" | ".join([" ".join(g).strip(), *map(str, self.cells(s))]) for g, s in sorted(self.sums.items())]
        return "\n".join(out)

    version = "Fotarka"

    def copy(self):
        self.clipboard_clear()
        self.clipboard_append(self.text())
        self.status.set("The result is on the clipboard.")


# -- what is not packed yet
class Overview(Worker):
    def __init__(self, root, exe, values, out, threads, add, folder=None):
        super().__init__(root, "What isn't packed yet", "980x580")
        self.exe, self.values, self.out, self.threads, self.add, self.found = exe, values, out, threads, add, {}
        self.note("Finds photos and videos that have no .fka file next to them" + (f", or in {out}" if out else "") + ". The possible savings are an estimate, based on what your files of the same type have saved so far.")
        r = self.row()
        self.folder = tk.StringVar(self, folder or "")
        ttk.Label(r, text="Folder:").pack(side="left")
        e = ttk.Entry(r, textvariable=self.folder)
        e.access_name = "Folder to search"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.folder)
        e.bind("<Return>", lambda e: self.start())
        ttk.Button(r, text="Choose...", command=self.choose).pack(side="left")
        self.go = ttk.Button(r, text="Search", command=self.start)
        self.go.pack(side="left", padx=(6, 0))
        self.tree = self.table(self.body, (("Packed", 80), ("Not packed", 90), ("Size", 100), ("Possible savings", 110), ("Can't shrink", 100)), ("Folder", 420))
        self.tree.access_name = "Folders"
        self.tree.bind("<<TreeviewSelect>>", lambda e: self.name())
        self.tip = Tip(self.tree, lambda row, column: self.tree.item(row, "text") if column == "#0" and not self.tip.fits(row, column, 40) else "")
        self.status = tk.StringVar(self, "Choose a folder, for example the one with all your photos.")
        l = ttk.Label(self.body, textvariable=self.status, justify="left", wraplength=920)
        progress.turn(l, lambda: self.busy)
        l.live = True
        l.pack(anchor="w")
        r = self.row()
        self.adder = ttk.Button(r, text="Add to the list", command=self.to_list, state="disabled")
        self.adder.pack(side="left")
        self.measurer = ttk.Button(r, text="Measure the savings...", command=self.measure, state="disabled")
        self.measurer.pack(side="left", padx=6)
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")

    def choose(self):
        if d := filedialog.askdirectory(parent=self, initialdir=self.folder.get() or None):
            self.folder.set(os.path.normpath(d))
            self.start()

    def start(self):
        if self.busy:
            self.stop()
            return
        top = self.folder.get().strip().strip('"')
        if not options.soon(lambda: os.path.isdir(top), False, 5):
            messagebox.showinfo("What isn't packed yet", "Choose a folder first.", parent=self)
            return
        self.top = os.path.abspath(top)
        self.go.configure(text="Stop")
        self.found = {}
        self.tree.delete(*self.tree.get_children())
        self.name()
        self.begin(self.work, self.top)

    def work(self, top):
        """{folder: [packed, [(path, bytes)], nothing to win, could save, bytes that are not known]}. Subfolders of subfolders count in the first one."""
        bad, out, photos, packed = [], {}, [], set()
        for p, b in walk(top, self.values, self.halt, lambda n: self.say("status", f"{n} file(s) found"), bad):
            packed.add(os.path.normcase(options.plain(p))) if options.packed(p) else photos.append((p, b))
        kept = {(l[0], l[1]) for l in lines(jobs.KEPT) if len(l) > 2 and (l[-1] == "6" and len(l) > 3 or not l[0].lower().endswith(jobs.AGAIN))}
        ratio = guesses()
        have = set()
        for p, b in photos:
            if self.halt.is_set():
                raise Stopped
            f = out.setdefault(self.group(top, p), [0, [], 0, 0, 0])
            other = options.found(os.path.join(self.out, os.path.basename(top) or top[:1], os.path.relpath(p, top))) if self.out else None
            if os.path.normcase(p) in packed or other:
                f[0] += 1
                have.add(os.path.normcase(p))
            elif (p, str(b)) in kept:
                f[2] += 1
            else:
                f[1].append((p, b))
                k = kind(p)
                if k in ratio:
                    f[3] += b * (1 - ratio[k])
                else:
                    f[4] += b
        for p in packed - have:  # the original is gone, as it should be
            out.setdefault(self.group(top, p, True), [0, [], 0, 0, 0])[0] += 1
        return out, bad

    def group(self, top, p, small=False):
        first = os.path.relpath(p, top).split(os.sep)
        name = first[0] if len(first) > 1 else ""
        if small:  # only the small letters are known: take the name as it is written
            if not hasattr(self, "written") or self.written[0] != top:
                self.written = (top, {os.path.normcase(d): d for d in os.listdir(top)})
            name = self.written[1].get(name, name)
        return name

    def on_status(self, text):
        self.status.set(text)

    def on_stopped(self):
        self.go.configure(text="Search")
        self.status.set("Stopped.")

    def on_error(self, text):
        self.go.configure(text="Search")
        self.status.set(f"The search could not continue: {text}")

    @staticmethod
    def saving(save, unknown):
        return "" if not save and not unknown else "not known" if not save else f"about {size(save)}" + ("+" if unknown else "")

    def on_end(self, r):
        self.go.configure(text="Search")
        self.found, bad = r
        for name, (n, todo, none, save, unknown) in sorted(self.found.items(), key=lambda i: -sum(b for _, b in i[1][1])):
            row = self.tree.insert("", "end", text=name or "(in the folder itself)", values=(n, len(todo), size(sum(b for _, b in todo)) if todo else "", self.saving(save, unknown), none or ""))
            self.found[row] = self.found.pop(name)
        n, count, bytes_, save, unknown = (sum(x) for x in zip(*((f[0], len(f[1]), sum(b for _, b in f[1]), f[3], f[4]) for f in self.found.values()))) if self.found else (0,) * 5
        text = "There are no photos or videos here." if not n and not count else f"Everything is packed: {n} file(s)." if not count else f"{n} file(s) packed, {count} not packed yet: {size(bytes_)}." + (f" You could save {self.saving(save, 0)}" + (" or more." if unknown else ".") if save else "")
        if unknown and count:
            text += " For some file types, there is no estimate yet. \"Measure the savings\" packs a few of them to find out."
        if bad:
            text += f"\n{len(bad)} could not be read: {bad[0]}"
        self.status.set(text)
        self.name()

    def those(self):
        rows = [r for r in self.tree.selection() if r in self.found] or list(self.found)
        return [p for r in rows for p, _ in self.found[r][1]]

    def name(self):
        n = 0 if self.busy else len(self.those())
        self.adder.configure(text="Add to the list" + (f" ({n})" if n else ""), state="normal" if n else "disabled")
        self.measurer.configure(state="normal" if n else "disabled")

    def to_list(self):
        l = self.those()
        self.destroy()
        self.add(l)

    def measure(self):
        Estimate(self, self.exe, self.those(), self.threads)


def guesses():
    """What is left of files of every kind, by what was packed before: {"ARW": 0.63}."""
    sums = {}
    for l in lines(HISTORY):
        try:
            s = sums.setdefault(kind(l[5]), [0, 0])
            a, b = int(l[1]), int(l[2])
            s[0] += a
            s[1] += b
        except (IndexError, ValueError):
            pass
    return {k: b / a for k, (a, b) in sums.items() if a}
