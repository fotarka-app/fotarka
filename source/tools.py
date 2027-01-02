"""The windows of the Tools menu: free up space, cache, statistics, estimate, saved tasks and Lightroom."""
import collections, ctypes, datetime, os, shlex, shutil, struct, subprocess, tempfile, threading, time, tkinter as tk
from ctypes import wintypes as w
from tkinter import filedialog, font, messagebox, ttk
import jobs, options, progress, style, system
from system import HIDE, WINDOWS
if not WINDOWS:
    from system import desktop

HISTORY = os.path.join(options.FOLDER, "history.tsv")
CACHED = os.path.join(options.FOLDER, "cached.tsv")
size = style.size


def clock(s):
    s = int(s)
    return f"{s // 3600} h {s // 60 % 60} min" if s >= 3600 else f"{s // 60} min {s % 60} s" if s >= 60 else f"{s} s"


def lines(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return [l.rstrip("\n").split("\t") for l in f]
    except OSError:
        return []


# -- the Recycle Bin
if WINDOWS:
    class Operation(ctypes.Structure):
        _fields_ = [("window", w.HWND), ("what", w.UINT), ("source", w.LPCWSTR), ("to", w.LPCWSTR), ("flags", w.WORD),
                    ("stopped", w.BOOL), ("names", ctypes.c_void_p), ("title", w.LPCWSTR)]


    def has_bin(path):
        """Network drives and memory cards have no Recycle Bin: Windows would delete for good."""
        drive = os.path.splitdrive(os.path.abspath(path))[0] + "\\"
        return not drive.startswith("\\\\") and ctypes.windll.kernel32.GetDriveTypeW(drive) == 3


    def recycle(paths, window=0):
        """Moves files to the Recycle Bin. Returns those that are gone from their place. Windows asks when a file doesn't fit there."""
        paths = [os.path.abspath(p) for p in paths if has_bin(p)]
        for k in range(0, len(paths), 200):
            op = Operation(window, 3, "\0".join(paths[k:k + 200]) + "\0", None, 0x40 | 0x10 | 0x4000, False, None, None)
            ctypes.windll.shell32.SHFileOperationW(ctypes.byref(op))
        return [p for p in paths if not os.path.exists(p)]
else:
    has_bin, recycle = desktop.has_bin, desktop.recycle


def states(paths):
    """Size and time of change of files, to notice later that one was changed."""
    out = {}
    for p in paths:
        try:
            s = os.stat(p)
            out[p] = (s.st_size, s.st_mtime_ns)
        except OSError:
            pass
    return out


class Tip:
    """The whole text of a cell of a list, when it doesn't fit. `text` gives it for a row and a column, or nothing."""
    def __init__(self, tree, text):
        self.tree, self.text, self.cell, self.timer, self.box = tree, text, None, None, None
        self.tree.bind("<Motion>", self.over, add=True)
        for e in ("<Leave>", "<ButtonPress>", "<MouseWheel>", "<Key>"):  # (on Linux the wheel is a button)
            self.tree.bind(e, self.hide, add=True)

    def over(self, e):
        cell = (self.tree.identify_row(e.y), self.tree.identify_column(e.x))
        if cell != self.cell:
            self.hide()
            self.cell = cell
            if cell[0] and (text := self.text(*cell)):
                self.timer = self.tree.after(400, self.show, text, e.x_root + 14, e.y_root + 18)

    def fits(self, row, column, more=8):
        shown = self.tree.item(row, "text") if column == "#0" else self.tree.set(row, column)
        return font.nametofont("TkDefaultFont").measure(shown) + more <= self.tree.column(column, "width")

    def show(self, text, x, y):
        self.timer = None
        self.box = tk.Toplevel(self.tree)
        self.box.overrideredirect(True)
        self.box.attributes("-topmost", True)
        tk.Label(self.box, text=text, justify="left", wraplength=560, background=style.C["tip"], foreground=style.C["tip_text"], relief="solid", borderwidth=1, padx=6, pady=4).pack()
        self.box.update_idletasks()
        left, top, right, bottom = style.screen(x, y)
        high = self.box.winfo_reqheight()
        self.box.geometry(f"+{max(left, min(x, right - self.box.winfo_reqwidth() - 8))}+{y if y + high < bottom else max(top, y - high - 28)}")

    def hide(self, _=None):
        self.cell = None
        if self.timer:
            self.tree.after_cancel(self.timer)
        if self.box:
            self.box.destroy()
        self.timer = self.box = None


class Window(tk.Toplevel):
    def __init__(self, root, title, geometry):
        super().__init__(root)
        self.title(title)
        self.geometry(geometry)
        if root.state() != "withdrawn":
            self.transient(root)
        self.body = ttk.Frame(self, padding=12)
        self.body.pack(fill="both", expand=True)
        self.waits = 0  # work of self.later that isn't done
        style.near(self, root)

    def note(self, text, **how):
        l = ttk.Label(self.body, text=text, style="Grey.TLabel", justify="left", wraplength=700)
        l.pack(anchor="w", fill="x", **how)
        l.bind("<Configure>", lambda e: l.configure(wraplength=max(200, e.width - 4)))
        return l

    def table(self, parent, columns, first, height=10, mode="extended"):
        f = ttk.Frame(parent)
        f.pack(fill="both", expand=True, pady=6)
        t = ttk.Treeview(f, columns=[c for c, _ in columns], height=height, selectmode=mode)
        t.access_name = first[0]
        t.heading("#0", text=first[0], anchor="w")
        t.column("#0", width=first[1])
        for c, width in columns:
            t.heading(c, text=c, anchor="e")
            t.column(c, width=width, anchor="e", stretch=False)
        s = ttk.Scrollbar(f, command=t.yview)
        t.configure(yscrollcommand=s.set)
        s.pack(side="right", fill="y")
        t.pack(fill="both", expand=True)
        if mode == "extended":
            t.bind(f"<{system.CTRL}-a>", lambda e: t.selection_set(t.get_children()))
        return t

    def row(self):
        f = ttk.Frame(self.body)
        f.pack(fill="x", pady=(6, 0))
        return f

    def later(self, work, then):
        """Works in the background, then calls `then` with the result in this window."""
        box, wrong = [], []
        self.waits += 1

        def run():
            try:
                box.append(work())
            except Exception as e:
                wrong.append(e)
        threading.Thread(target=run, daemon=True).start()

        def fail():
            raise wrong[0]  # is written down and shown, instead of waiting for ever

        def look():
            if not self.winfo_exists():
                return
            if box or wrong:
                self.waits -= 1
            if box:
                then(box[0])
            elif wrong:
                self.after(1, fail)
            else:
                self.after(80, look)
        look()


def free_space(app, found, failed, kept=0, away=0):
    """`found`: (path, bytes, packed bytes, state before the test, what looks damaged, packed file, its state after the test) of originals that were just compared with what is packed.
    `away`: how many weren't compared, because their drive has no Recycle Bin."""
    here = [f for f in found if has_bin(f[0])]
    away += len(found) - len(here)
    if not here:
        messagebox.showinfo("Free up space", "None of the originals can be removed." + (f"\n\n{failed} file(s) are different from the packed version, or their .fka file has a problem." if failed else "")
                            + (f"\n\n{kept} file(s) stay because they are not packed yet, or because packing doesn't make them smaller. The list shows which ones." if kept else "")
                            + (f"\n\n{away} file(s) are on a drive without a {system.BIN}. They stay where they are." if away else ""))
        return []
    total, hurt = sum(f[1] for f in here), [f"{os.path.basename(f[0])}: {f[4]}" for f in here if f[4]]
    if not messagebox.askyesno("Free up space", f"{len(here)} original(s), {size(total)}, are packed and can be restored exactly. This has just been tested.\n\n"
                               + (f"BUT {len(hurt)} of these originals look{'s' if len(hurt) == 1 else ''} damaged, and restoring gives you the same damaged file. If there is still a good copy on the camera card or in a backup, copy it from there first:\n"
                                  + "\n".join(hurt[:8]) + (f"\n... and {len(hurt) - 8} more" if len(hurt) > 8 else "") + "\n\n" if hurt else "")
                               + f"Move these originals to the {system.BIN}? The .fka files take up {size(sum(f[2] for f in here))}. You gain the space when you empty the {system.BIN}."
                               + (f"\n\n{failed} other file(s) stay: they are different from the packed version, or their .fka file has a problem." if failed else "")
                               + (f"\n\n{kept} other file(s) stay: they are not packed yet, or packing doesn't make them smaller." if kept else "")
                               + (f"\n\n{away} file(s) on drives without a {system.BIN} stay too." if away else "")
                               + "\n\nLightroom shows photos as missing when their originals are gone. For photos that are in a catalog, use the Lightroom plug-in instead (Tools).", default="no", icon="warning"):
        return []
    gone, changed = [], 0
    for k in range(0, len(here), 200):  # Windows can take long for each, so everything is looked at again right before
        part = here[k:k + 200]
        now = states(p for f in part for p in (f[0], f[5]))
        good = [f[0] for f in part if f[3] and f[6] and now.get(f[0]) == f[3] and now.get(f[5]) == f[6]]  # the test may have been hours ago, and a server can be off by now
        changed += len(part) - len(good)
        gone += recycle(good, int(app.root.wm_frame(), 16)) if good else []
    if changed:
        messagebox.showinfo("Free up space", f"{changed} original(s) stay: the photo or its .fka file was changed after the test, or the .fka file can't be reached anymore. To remove them, use Free up space again.")
    return gone


# -- cache
def original_size(packed):
    """The size of the original, from the start of a .fka."""
    with open(packed, "rb") as f:
        b = f.read(16)
    if b[:7] != b"ARWPACK":
        raise ValueError
    return struct.unpack("<Q", b[8:])[0]


def cache_copies(more=()):
    """Restored copies that are still there: {folder: [(copy, packed, bytes, exact)]}."""
    known = {e[0]: e[1] for e in lines(CACHED) if len(e) == 2}
    for folder in more:
        for d, _, files in options.walk(folder):
            if os.path.basename(d).lower() in options.CACHE_NAMES:
                known.update({os.path.join(d, f): z for f in files if (z := options.found(os.path.join(os.path.dirname(d), f)))})
    out = collections.defaultdict(list)
    for copy, packed in known.items():
        try:
            c = os.stat(copy)
        except OSError:
            continue
        try:
            exact = c.st_size == original_size(packed) and abs(c.st_mtime - os.stat(packed).st_mtime) <= 2
        except (OSError, ValueError, struct.error):
            exact = False
        out[os.path.dirname(copy)].append((copy, packed, c.st_size, exact))
    return dict(sorted(out.items()))


def rename(paths):
    """Gives .arwz files the new ending. Returns {old: new}, and what could not be renamed."""
    done, failed = {}, []
    for p in paths:
        new = options.plain(p) + options.PACKED[0]
        try:
            original_size(p)  # is it really one of ours?
            system.rename_new(p, new)
            done[p] = new
        except (OSError, ValueError, struct.error) as e:
            failed.append(f"{os.path.basename(p)}: {getattr(e, 'strerror', None) or 'not one of our files'}")
    moved = {system.same(p): n for p, n in done.items()}
    more = [f"{e[0]}\t{moved[system.same(e[1])]}\n" for e in lines(CACHED) if len(e) == 2 and system.same(e[1]) in moved]
    if more:  # restored copies belong to the new name now
        with open(CACHED, "a", encoding="utf-8", newline="\n") as f:
            f.writelines(more)
    return done, failed


class Cache(Window):
    def __init__(self, root, exe):
        super().__init__(root, "Cache manager", "820x480")
        self.exe, self.more, self.copies = exe, [], {}
        self.note("These copies were restored for Lightroom and other programs. Keep the photos that you are working on. "
                  "If you drag a packed file again, a deleted copy is restored to the same place.")
        self.tree = self.table(self.body, (("Files", 70), ("Size", 100), ("Changed", 90)), ("Folder", 500))
        self.total = ttk.Label(self.body)
        progress.turn(self.total, lambda: self.waits)
        self.total.pack(anchor="w")
        r = self.row()
        self.delete = ttk.Button(r, text="Delete the selected copies", command=self.remove)
        self.delete.pack(side="left")
        ttk.Button(r, text="Open folder", command=self.open).pack(side="left", padx=6)
        ttk.Button(r, text="Search a folder...", command=self.search).pack(side="left")
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.show()

    def show(self, then=""):
        self.delete.configure(state="disabled")
        self.total.configure(text="Looking...")
        self.later(lambda: cache_copies(self.more), lambda c: self.fill(c, then))

    def fill(self, copies, then):
        self.copies = copies
        self.tree.delete(*self.tree.get_children())
        for folder, c in copies.items():
            changed = sum(not x[3] for x in c)
            self.tree.insert("", "end", iid=folder, text=folder, values=(len(c), size(sum(x[2] for x in c)), changed or ""))
        n = sum(x[2] for c in copies.values() for x in c)
        self.total.configure(text=then or (f"Restored copies: {sum(map(len, copies.values()))}, {size(n)} in total." if copies else "Fotarka doesn't know of any restored copies. Use \"Search a folder\" to find older ones."))
        self.delete.configure(state="normal" if copies else "disabled")

    def search(self):
        if d := filedialog.askdirectory(parent=self):
            self.more.append(os.path.normpath(d))
            self.show()

    def open(self):
        for f in self.tree.selection()[:3]:
            system.open_file(f)

    def remove(self):
        chosen = [x for f in self.tree.selection() for x in self.copies.get(f, [])]
        exact, changed = [x for x in chosen if x[3]], sum(not x[3] for x in chosen)
        if not exact:
            messagebox.showinfo("Cache manager", "Select one or more folders first." if not chosen else "All copies in there were changed by another program. They are kept, because these changes exist nowhere else.", parent=self)
            return
        if not messagebox.askyesno("Cache manager", f"Delete these restored copies ({len(exact)}, {size(sum(x[2] for x in exact))})?\n\nEvery packed file is tested first, so each copy can be restored again. Lightroom shows these photos as missing until then."
                                   + (f"\n\nCopies that have been changed since they were restored are kept ({changed})." if changed else ""), parent=self):
            return
        self.delete.configure(state="disabled")
        self.total.configure(text="Testing the packed files, then deleting the copies...")
        self.later(lambda: delete_copies(self.exe, exact), lambda r: self.show(f"Copies deleted: {r[0]}, {size(r[1])} freed." + (f" Kept: {len(r[2])}. {r[2][0]}" if r[2] else "")))


def delete_copies(exe, copies):
    fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
    with open(fd, "w", encoding="utf-8", newline="\n") as f:
        f.writelines(f"{c[0]}\t{c[1]}\n" for c in copies)
    try:
        r = subprocess.run([exe, "uncache", "--list", name], capture_output=True, encoding="utf-8", errors="replace", creationflags=HIDE, stdin=subprocess.DEVNULL)
    finally:
        options.gone(name)
    e = [l.split("\t") for l in r.stdout.split("\n") if l]
    return sum(x[0] == "ok" for x in e), sum(int(x[2]) for x in e if x[0] == "ok"), [f"{os.path.basename(x[1])}: {x[2]}" for x in e if x[0] in ("fail", "keep")]


# -- statistics
LAST = 32503680000  # the year 3000: Windows can't show dates that are far away or before 1970


def history(more=()):
    """What was packed: [(time, before, after, seconds, camera, path)]. A file that was packed again counts once."""
    all = {}
    for folder in more:
        for d, _, files in options.walk(folder):
            for f in files:
                if options.packed(f):
                    p = os.path.join(d, f)
                    try:
                        s = os.stat(p)
                        all[options.plain(p).lower()] = (min(max(s.st_mtime, 0), LAST), original_size(p), s.st_size, 0, "", options.plain(p))
                    except (OSError, ValueError, struct.error):
                        pass
    for e in lines(HISTORY):
        try:
            when, before, after = map(int, e[:3])
            if 0 <= when <= LAST and 0 <= before < 1 << 60 and 0 <= after < 1 << 60:  # otherwise the line is damaged
                all[e[5].lower()] = (when, before, after, float(e[3]), e[4], e[5])
        except (IndexError, ValueError):
            pass
    return list(all.values())


def append(path, data):
    """Puts this at the end in one step. Python looks for the end first and writes then: what fka.exe wrote in between would be lost."""
    if not WINDOWS:
        return desktop.append(path, data)
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.argtypes, k.CreateFileW.restype = [ctypes.c_wchar_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p], ctypes.c_void_p
    k.WriteFile.argtypes, k.CloseHandle.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p], [ctypes.c_void_p]
    h, n = k.CreateFileW(path, 0x100004, 7, None, 4, 0x80, None), ctypes.c_uint()  # may only append; shared with everybody; made if it isn't there
    if h == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if data and (not k.WriteFile(h, data, len(data), ctypes.byref(n), None) or n.value != len(data)):
            raise ctypes.WinError(ctypes.get_last_error())
    finally:
        k.CloseHandle(h)


def forget(paths):
    """Takes files out of the statistics. Returns how many were recorded. The list as it was stays in history.tsv.bak."""
    gone, found, keep = {p.lower() for p in paths}, set(), []
    if not any(len(e) > 5 and e[5].lower() in gone for e in lines(HISTORY)):
        return 0
    # The list is taken away first. What is packed meanwhile begins a new one, and what is kept is put behind that.
    os.replace(HISTORY, HISTORY + ".bak")
    time.sleep(.1)  # a line that was being written
    with open(HISTORY + ".bak", "rb") as f:
        old = f.read()
    for line in old.splitlines(keepends=True):
        e = line.decode("utf-8", "replace").rstrip("\r\n").split("\t")
        if len(e) > 5 and e[5].lower() in gone:
            found.add(e[5].lower())
        else:
            keep.append(line)
    try:
        append(HISTORY, b"".join(keep))
    except OSError:
        if not os.path.exists(HISTORY) or not os.path.getsize(HISTORY):
            os.replace(HISTORY + ".bak", HISTORY)
        raise
    return len(found)


class Statistics(Window):
    def __init__(self, root):
        super().__init__(root, "Statistics", "820x620")
        self.more = []
        self.big = ttk.Label(self.body, font=(style.FONT, system.points(22)))
        self.big.pack(anchor="w")
        self.small = ttk.Label(self.body, style="Grey.TLabel")
        progress.turn(self.small, lambda: self.waits)
        self.small.pack(anchor="w", pady=(0, 8))
        ttk.Label(self.body, text="Space saved per month").pack(anchor="w")
        self.chart = tk.Canvas(self.body, height=170, background=style.C["field"], highlightthickness=0)
        self.chart.pack(fill="x", pady=4)
        self.chart.bind("<Configure>", lambda e: self.draw())
        book = ttk.Notebook(self.body)
        book.access_name = "Statistics"
        book.pack(fill="both", expand=True)
        self.tables = {}
        for name in ("Cameras", "File types", "Months"):
            f = ttk.Frame(book)
            book.add(f, text=name)
            self.tables[name] = self.table(f, (("Files", 70), ("Before", 100), ("After", 100), ("Saved", 100), ("Size left", 80)), ("", 280), 7)
            self.tables[name].access_name = name
        f = ttk.Frame(book)
        book.add(f, text="Files")
        r = ttk.Frame(f)
        r.pack(fill="x", pady=(6, 0))
        ttk.Label(r, text="Search:").pack(side="left")
        self.word = tk.StringVar(self)
        style.follow(self, self.word, lambda *_: self.files())
        ttk.Entry(r, textvariable=self.word, width=30).pack(side="left", padx=6)
        self.found = ttk.Label(r, style="Grey.TLabel")
        self.found.pack(side="left", padx=6)
        ttk.Button(r, text="Remove the selected files...", command=self.forget).pack(side="right")
        self.list = self.table(f, (("Packed on", 130), ("Before", 90), ("After", 90), ("Size left", 75)), ("File", 380), 6)
        self.tip = Tip(self.list, lambda row, column: self.known[row] if column == "#0" else "")
        self.known, self.all = {}, []
        r = self.row()
        ttk.Button(r, text="Add a folder with .fka files...", command=self.search).pack(side="left")
        ttk.Label(r, text="Files have been recorded since v0.13. To include older ones, add their folder.", style="Grey.TLabel").pack(side="left", padx=8)
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.months = []
        self.show()

    def search(self):
        if d := filedialog.askdirectory(parent=self):
            self.more.append(os.path.normpath(d))
            self.show()

    def show(self):
        self.small.configure(text="Looking...")
        self.later(lambda: self.sums(history(self.more)), self.fill)

    def sums(self, h):
        """In the background: with a million files this takes seconds."""
        kind = lambda x: os.path.splitext(x[5])[1][1:].upper() or "(none)"
        month = lambda x: datetime.datetime.fromtimestamp(x[0]).strftime("%Y-%m")
        groups = {}
        for name, key in (("Cameras", lambda x: x[4] or "(not known)"), ("File types", kind), ("Months", month)):
            g = groups[name] = collections.defaultdict(lambda: [0, 0, 0])
            for x in h:
                v = g[key(x)]
                v[0], v[1], v[2] = v[0] + 1, v[1] + x[1], v[2] + x[2]
        return sorted(h, reverse=True), groups

    def fill(self, found):
        h, groups = found
        self.all = h
        self.files()
        before, after = sum(x[1] for x in h), sum(x[2] for x in h)
        self.big.configure(text=f"{size(before - after)} saved" if h else "Nothing has been compressed yet")
        self.small.configure(text=f"{len(h)} file(s): {size(before)} became {size(after)}, {100 * after / before:.1f}% of the original size." if before else "")
        for name, g in groups.items():
            t = self.tables[name]
            t.delete(*t.get_children())
            order = sorted(g.items(), reverse=True) if name == "Months" else sorted(g.items(), key=lambda i: i[1][2] - i[1][1])
            for k, (n, a, b) in order:
                t.insert("", "end", text=k, values=(n, size(a), size(b), size(a - b), f"{100 * b / a:.1f}%" if a else ""))
            if name == "Months":
                self.months = [(k, v[1] - v[2]) for k, v in sorted(g.items())][-12:]
        self.draw()

    MOST = 2000  # rows in the list: more would only make it slow

    def files(self):
        """The newest files first, and only those with the word in their path."""
        word = self.word.get().strip().lower()
        h = [x for x in self.all if word in x[5].lower()]
        self.list.delete(*self.list.get_children())
        self.known = {}
        for x in h[:self.MOST]:
            row = self.list.insert("", "end", text=f"{os.path.basename(x[5])}   ({os.path.dirname(x[5])})", values=(datetime.datetime.fromtimestamp(x[0]).strftime("%Y-%m-%d %H:%M"), size(x[1]), size(x[2]), f"{100 * x[2] / x[1]:.1f}%" if x[1] else ""))
            self.known[row] = x[5]
        self.found.configure(text=f"{len(h)} files" + (f", the newest {self.MOST} are shown" if len(h) > self.MOST else ""))

    def forget(self):
        paths = [self.known[r] for r in self.list.selection()]
        if not paths:
            messagebox.showinfo("Statistics", "Select one or more files in the list first. " + system.ALL + " selects all files that are shown.", parent=self)
        elif messagebox.askyesno("Statistics", f"Remove {len(paths)} file(s) from the statistics?\n\nOnly the statistics change. The photos and their .fka files stay as they are.", parent=self):
            try:
                n = forget(paths)
            except OSError as e:
                messagebox.showerror("Statistics", f"The statistics can't be changed at the moment: {e}", parent=self)
                return
            inside = lambda p: any(system.same(p).startswith(system.same(os.path.join(m, ""))) for m in self.more)
            again = sum(map(inside, paths))
            if again:
                messagebox.showinfo("Statistics", f"Some of them are also in a folder that you added here ({again}). That folder has been removed as well. Its files appear again if you add it again.", parent=self)
                self.more = []
            self.show()

    def recolour(self):
        self.chart.configure(background=style.C["field"])
        self.draw()

    def draw(self):
        c, m = self.chart, self.months
        c.delete("all")
        wide, high = c.winfo_width(), c.winfo_height()
        top = max((v for _, v in m), default=0)
        if top <= 0 or wide < 50:
            return
        base, room = high - 24, high - 48
        step = min(90, (wide - 20) / len(m))
        c.create_line(10, base, wide - 10, base, fill=style.C["line"])
        for k, (name, v) in enumerate(m):
            x, h = 10 + step * (k + .5), max(1, room * max(v, 0) / top)
            half = min(18, step / 2 - 3)
            c.create_rectangle(x - half, base - h, x + half, base, fill=style.C["bar"], outline="")
            c.create_text(x, base - h - 9, text=size(v), fill=style.C["text"], font=(style.FONT, system.points(8)))
            c.create_text(x, base + 11, text=name, fill=style.C["grey"], font=(style.FONT, system.points(8)))


# -- estimate
class Estimate(Window):
    def __init__(self, root, exe, items, threads):
        super().__init__(root, "Estimate", "780x440")
        self.head = ttk.Label(self.body, text="Packing a few files of each type to measure the savings...", font=(style.FONT, system.points(13)))
        self.head.pack(anchor="w")
        self.ended = False
        progress.turn(self.head, lambda: not self.ended)
        self.tree = self.table(self.body, (("Files", 60), ("Before", 95), ("After", 95), ("Saved", 95), ("Size left", 75), ("Time", 95)), ("File type", 220))
        self.note("This is measured with up to three files per file type and camera. Nothing is saved. Videos differ a lot, so their numbers are only rough estimates. "
                  "Files that are already packed are not included. Packing several files at once is faster than the times shown.")
        r = self.row()
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(f"{p}\t{p}\n" for p in items)
        self.proc = subprocess.Popen([exe, "estimate", "--lines", "--threads", threads, "--list", name], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                     encoding="utf-8", errors="replace", creationflags=HIDE)
        self.name, self.sums = name, [0, 0, 0, 0]
        self.got = collections.deque()
        threading.Thread(target=self.read, daemon=True).start()
        self.look()

    def read(self):
        for l in self.proc.stdout:
            self.got.append(l.rstrip("\n").split("\t"))
        self.proc.wait()
        options.gone(self.name)
        self.got.append(["end"])

    def look(self):
        if not self.winfo_exists():
            return
        while self.got:
            e = self.got.popleft()
            if e[0] == "guess":
                n, all, a, b, s = int(e[3]), int(e[4]), int(e[5]), int(e[6]), float(e[7])
                name = f"{e[1]}  {e[2]}".strip()
                if a:
                    then, time = all * b / a, all * s / a
                    for k, v in enumerate((n, all, then, time)):
                        self.sums[k] += v
                    self.tree.insert("", "end", text=name, values=(n, size(all), size(then), size(all - then), f"{100 * b / a:.1f}%", clock(time)))
                else:
                    self.tree.insert("", "end", text=name, values=(n, size(all), "", "not measured", "", ""))
            elif e[0] == "end":
                self.ended = True
                n, all, then, time = self.sums
                self.head.configure(text=f"You would save about {size(all - then)}: {size(all)} becomes {size(then)}, in {clock(time)} at most." if n else "There is nothing new to pack in the list.")
                return
        self.after(100, self.look)

    def destroy(self):
        if self.proc.poll() is None:
            options.hush(self.proc)
        super().destroy()


# -- schedule
class Schedule(Window):
    def __init__(self, root, values):
        super().__init__(root, "Schedule and watched folders" if jobs.SCHEDULE else "Saved tasks", "980x470")
        self.values = values
        self.note("Save checks and folders here that you need again and again, and start them with \"Run now\". They run in the background, and you only see a message when something is wrong. "
                  + ("Windows can't start them automatically for now, because Microsoft Defender blocks unsigned programs that use scheduled tasks." if WINDOWS else "They don't start by themselves.") if not jobs.SCHEDULE else
                  "Windows starts these tasks by itself, even when this window is closed, as long as you are signed in. If the computer was off, a task runs as soon as possible afterwards. "
                  "You only see a message when something is wrong. A laptop on battery power waits, unless you allow the task to run on battery.")
        self.tree = self.table(self.body, (("Folders", 320), ("Last time", 290)), ("Task", 330), 8, "browse")
        for c in ("Folders", "Last time"):  # words, not numbers
            self.tree.heading(c, anchor="w")
            self.tree.column(c, anchor="w", stretch=True)
        self.tip = Tip(self.tree, self.tip_text)
        self.tree.bind("<Double-1>", lambda e: self.edit())
        r = self.row()
        for text, do in (("New integrity check...", lambda: self.edit("check")), ("New watched folder..." if jobs.SCHEDULE else "New folders to compress...", lambda: self.edit("pack")), ("Change...", self.edit), ("Run now", self.now),
                         ("Last report", self.report), ("Remove", self.remove)):
            ttk.Button(r, text=text, command=do).pack(side="left", padx=(0, 6))
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.jobs = []
        self.show()
        if jobs.SCHEDULE:
            self.look_after()

    def look_after(self, wait=300):
        """Is all planned work really there? An antivirus program may take it away some time after it was planned."""
        self.after(wait, lambda: self.later(lambda: [(j, e) for j in jobs.load() if (e := jobs.missing(j))], self.tell))

    def tell(self, bad):
        if bad:
            messagebox.showwarning(self.title(), "This scheduled task can't run:\n\n" + "\n".join(f"{jobs.text(j)}: {e}" for j, e in bad[:5]), parent=self)

    def show(self):
        if not self.winfo_exists():
            return
        now = jobs.load()
        if now != self.jobs or not self.tree.get_children():
            chosen, self.jobs = self.tree.selection(), now
            self.tree.delete(*self.tree.get_children())
            for j in now:
                self.tree.insert("", "end", iid=j["id"], text=jobs.text(j), values=(", ".join(j["folders"]), j["last"] or "not yet"))
            self.tree.selection_set([c for c in chosen if self.tree.exists(c)])
        self.after(1500, self.show)

    def tip_text(self, row, column):
        if self.tip.fits(row, column, 30 if column == "#0" else 8):
            return ""
        return self.tree.item(row, "text") if column == "#0" else "\n".join(next(j["folders"] for j in self.jobs if j["id"] == row)) if column == "#1" else self.tree.set(row, column)

    def chosen(self):
        j = next((j for j in self.jobs if j["id"] in self.tree.selection()), None)
        if not j:
            messagebox.showinfo(self.title(), "Select a task first.", parent=self)
        return j

    def edit(self, kind=None):
        if j := jobs.new(kind) if kind else self.chosen():
            Edit(self, dict(j), bool(kind))

    def now(self):
        if j := self.chosen():
            exe, script = jobs.command()
            try:
                if error := jobs.missing(j):
                    raise OSError(error)
                line = f'"{exe}" {script}--job {j["id"]}'
                subprocess.Popen(line if WINDOWS else shlex.split(line))
            except OSError as e:
                messagebox.showerror(self.title(), f"This can't be started: {e}", parent=self)
                return
            messagebox.showinfo(self.title(), "The task has started and runs in the background. The result will appear here.", parent=self)

    def report(self):
        if j := self.chosen():
            if j.get("report") and os.path.exists(j["report"]):
                system.open_file(j["report"])
            else:
                messagebox.showinfo(self.title(), "There is no report yet.", parent=self)

    def remove(self):
        if (j := self.chosen()) and messagebox.askyesno(self.title(), f"Remove this?\n\n{jobs.text(j)}", parent=self):
            jobs.unschedule(j)
            with options.alone("jobs"):
                jobs.save([x for x in jobs.load() if x["id"] != j["id"]])
            self.show()


class Edit(tk.Toplevel):
    def __init__(self, parent, job, fresh):
        super().__init__(parent)
        self.parent, self.job, self.fresh = parent, job, fresh
        self.title(jobs.KINDS[job["kind"]])
        self.resizable(False, False)
        self.transient(parent)
        f = ttk.Frame(self, padding=12)
        f.pack()
        ttk.Label(f, text="Folders, including everything in them:" if job["kind"] == "check" or not jobs.SCHEDULE else "Watch these folders, including everything in them:").pack(anchor="w")
        r = ttk.Frame(f)
        r.pack(fill="x", pady=4)
        self.list = tk.Listbox(r, width=70, height=4)
        self.list.insert("end", *job["folders"])
        self.list.pack(side="left")
        b = ttk.Frame(r)
        b.pack(side="left", padx=6, anchor="n")
        ttk.Button(b, text="Add...", command=self.add).pack(fill="x")
        ttk.Button(b, text="Remove", command=lambda: [self.list.delete(i) for i in reversed(self.list.curselection())]).pack(fill="x", pady=4)
        r = ttk.Frame(f)
        if jobs.SCHEDULE:
            r.pack(anchor="w", pady=6)
        self.every, self.time = tk.StringVar(self, jobs.EVERY[job["every"]]), tk.StringVar(self, job["time"])
        self.weekday, self.day = tk.StringVar(self, jobs.DAYS[(int(job["day"]) - 1) % 7]), tk.StringVar(self, job["day"])
        ttk.Combobox(r, textvariable=self.every, values=[v for k, v in jobs.EVERY.items() if k != "hour" or job["kind"] == "pack"], state="readonly", width=12).pack(side="left")
        self.parts = {}
        for name, text, make in (("week", "on", lambda p: ttk.Combobox(p, textvariable=self.weekday, values=jobs.DAYS, state="readonly", width=11)),
                                 ("month", "on day", lambda p: ttk.Spinbox(p, textvariable=self.day, from_=1, to=28, width=4)), ("time", "at", lambda p: ttk.Entry(p, textvariable=self.time, width=6))):
            p = self.parts[name] = ttk.Frame(r)
            ttk.Label(p, text=text).pack(side="left", padx=6)
            make(p).pack(side="left")
        style.follow(self, self.every, lambda *_: self.refresh())
        self.refresh()
        self.vars = {}
        if job["kind"] == "check":
            self.tick(f, "repair", "Repair damaged files at once if their repair data allows it")
            self.tick(f, "full", "Restore every file completely in memory", "Off: files with repair data are only read, which also finds all damage and is much faster. Files without repair data are always restored.")
        else:
            self.path(f, "out", "Save the .fka files in (empty = next to each photo):")
            self.path(f, "copy", "Also copy them to, for example, your server (empty = no copy):")
            ttk.Label(f, style="Grey.TLabel", wraplength=520, justify="left", text="The originals stay. Files that are less than two minutes old wait until the next run. Every copy is read again and compared.").pack(anchor="w", pady=(8, 0))
        if jobs.SCHEDULE:
            self.tick(f, "battery", "Also run when a laptop is on battery power", "Off: Windows waits until it is plugged in again.")
        r = ttk.Frame(f)
        r.pack(fill="x", pady=(12, 0))
        ttk.Button(r, text="Cancel", command=self.destroy).pack(side="right")
        ttk.Button(r, text="Save", command=self.apply).pack(side="right", padx=6)
        style.near(self, parent)
        self.grab_set()

    def tick(self, f, name, text, note=""):
        self.vars[name] = tk.IntVar(self, self.job.get(name, 0))
        ttk.Checkbutton(f, text=text, variable=self.vars[name]).pack(anchor="w", pady=(6, 0))
        if note:
            ttk.Label(f, text=note, style="Grey.TLabel", wraplength=500, justify="left").pack(anchor="w", padx=20)

    def path(self, f, name, text):
        self.vars[name] = tk.StringVar(self, self.job[name])
        ttk.Label(f, text=text).pack(anchor="w", pady=(6, 2))
        r = ttk.Frame(f)
        r.pack(fill="x")
        e = ttk.Entry(r, textvariable=self.vars[name], width=66)
        e.pack(side="left", padx=(0, 6))
        style.path_field(e, self.vars[name])
        ttk.Button(r, text="Choose...", command=lambda: self.vars[name].set(os.path.normpath(filedialog.askdirectory(parent=self) or self.vars[name].get() or ""))).pack(side="left")

    def how(self):
        return next(k for k, v in jobs.EVERY.items() if v == self.every.get())

    def refresh(self):
        for p in self.parts.values():
            p.pack_forget()
        for name in {"hour": (), "day": ("time",), "week": ("week", "time"), "month": ("month", "time")}[self.how()]:
            self.parts[name].pack(side="left")

    def add(self):
        if d := filedialog.askdirectory(parent=self):
            self.list.insert("end", os.path.normpath(d))

    def apply(self):
        j = self.job
        j["folders"], j["every"], j["time"] = list(self.list.get(0, "end")), self.how(), self.time.get().strip()
        for k, v in self.vars.items():
            j[k] = v.get().strip() if isinstance(v, tk.StringVar) else v.get()
            if j[k] == ".":
                j[k] = ""
        try:
            j["time"] = datetime.datetime.strptime(j["time"], "%H:%M").strftime("%H:%M")
            j["day"] = jobs.DAYS.index(self.weekday.get()) + 1 if j["every"] == "week" else min(28, max(1, int(self.day.get())))
        except ValueError:
            messagebox.showwarning(self.title(), "The time must look like 02:00.", parent=self)
            return
        if not j["folders"]:
            messagebox.showwarning(self.title(), "Add a folder first.", parent=self)
            return
        if jobs.SCHEDULE and not jobs.load() and not messagebox.askyesno(self.title(), "Your antivirus program may object to this.\n\nFotarka is not signed yet, and malware creates scheduled tasks too. On one computer, Microsoft Defender "
                                                       "quarantined Fotarka.exe right after this step. Photos and .fka files were not touched, but Fotarka no longer started.\n\nSchedule it anyway?", parent=self, icon="warning", default="no"):
            return
        error = ""
        if not jobs.SCHEDULE:
            j["off"] = 1
        elif not (error := jobs.schedule(j)) and (error := jobs.missing(j)):
            jobs.unschedule(j)
        if error:
            messagebox.showerror(self.title(), f"Windows can't schedule this: {error}", parent=self)
            return
        with options.alone("jobs"):
            jobs.save([x for x in jobs.load() if x["id"] != j["id"]] + [j])
        self.destroy()
        self.parent.show()
        if jobs.SCHEDULE:
            self.parent.look_after(30000)


# -- Lightroom
PLUGIN = "Fotarka.lrplugin"
MODULES = os.path.join(os.environ.get("APPDATA", ""), "Adobe", "Lightroom", "Modules")


def plugin_state(exe):
    """Is the plug-in there, and does it use this copy of the program?"""
    try:
        with open(os.path.join(MODULES, PLUGIN, "fotarka.txt"), encoding="utf-8") as f:
            return "here" if system.same(f.read().strip()) == system.same(exe) else "other"
    except OSError:
        return "none"


def plugin_install(here, exe):
    to = os.path.join(MODULES, PLUGIN)
    os.makedirs(to, exist_ok=True)
    source = os.path.join(here, "lightroom")
    old = os.path.join(MODULES, "ARW Packer.lrplugin")  # before 1.0: Lightroom would show both
    if os.path.exists(os.path.join(old, "arwpack.txt")):
        shutil.rmtree(old, ignore_errors=True)
    for f in os.listdir(source):
        shutil.copyfile(os.path.join(source, f), os.path.join(to, f))
    with open(os.path.join(to, "fotarka.txt"), "w", encoding="utf-8") as f:
        f.write(exe)


def plugin_away():
    shutil.rmtree(os.path.join(MODULES, PLUGIN), ignore_errors=True)


def plugin_remove(exe):
    """For the uninstaller: only if it uses this copy of the program."""
    if plugin_state(exe) == "here":
        plugin_away()


class Lightroom(Window):
    def __init__(self, root, here, exe):
        super().__init__(root, "Lightroom plug-in", "720x420")
        self.here, self.exe = here, exe
        ttk.Label(self.body, text="Pack and restore photos inside Lightroom Classic", font=(style.FONT, system.points(13))).pack(anchor="w")
        self.note("In Lightroom's Library, select photos, then open Library > Plug-in Extras:\n\n"
                  f"Archive the selected photos: packs the originals, tests every packed file, and then moves the originals to the {system.BIN}. Ratings, keywords and edits stay in the catalog. "
                  "Lightroom shows these photos as missing, but you can still see them. If they have Smart Previews, you can still edit them too.\n\n"
                  "Bring the selected photos back: restores the originals to the same place, and Lightroom finds them again.", pady=8)
        self.there = ttk.Label(self.body)
        self.there.pack(anchor="w", pady=6)
        r = self.row()
        self.button = ttk.Button(r, command=self.install)
        self.button.pack(side="left")
        self.off = ttk.Button(r, text="Remove the plug-in", command=self.remove)
        self.off.pack(side="left", padx=6)
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.show()

    def show(self):
        s = plugin_state(self.exe)
        self.there.configure(text={"none": "The plug-in is not installed.", "here": "The plug-in is installed. Lightroom loads it when it starts.", "other": "The plug-in is installed, but it belongs to another copy of Fotarka."}[s])
        self.button.configure(text={"none": "Install the plug-in", "here": "Install it again", "other": "Use this copy"}[s])
        self.off.configure(state="disabled" if s == "none" else "normal")

    def install(self):
        try:
            plugin_install(self.here, self.exe)
            messagebox.showinfo("Lightroom plug-in", "Done. Restart Lightroom to see it under Library > Plug-in Extras.", parent=self)
        except OSError as e:
            messagebox.showerror("Lightroom plug-in", f"It can't be installed: {e}", parent=self)
        self.show()

    def remove(self):
        plugin_away()
        self.show()
