"""Windows over all archives: search in them, choose one, and find files that are in one already."""
import os, subprocess, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
import backup, catalogue, folders, options, progress, style, system, tools
from survey import Stopped, Worker

size = style.size
day = lambda t: time.strftime("%Y-%m-%d %H:%M", time.localtime(min(max(0, t), 32503680000)))  # Windows can't show more


def ready(exe, tell=lambda all: None):
    """In the background: all known archives, where they are, and read again if they were changed."""
    all = catalogue.find(catalogue.load())
    if catalogue.fresh(exe, all):
        all = catalogue.find(catalogue.load())
    for a in all:
        a.rows()
    return all


class Known(Worker):
    """The archives that Fotarka knows. `files`: one is chosen to put these in."""
    def __init__(self, root, exe, values, files=()):
        self.title_ = "Add to an archive" if files else "Known archives"
        super().__init__(root, self.title_, "900x460")
        self.exe, self.values, self.files, self.known = exe, values, list(files), {}
        what = f'"{os.path.basename(self.files[0])}"' if len(self.files) == 1 else f"{len(self.files)} files or folders"
        self.note(f"Choose the archive to add {what} to. You are asked to confirm before it is changed." if files else
                  "Fotarka knows the archives that it has made or opened. Their file lists are kept on this computer, so you can search them even when the drive is not connected.")
        self.tree = self.table(self.body, (("Files", 70), ("Size", 90), ("Last read", 130)), ("Archive", 520), 10, "browse")
        self.tip = tools.Tip(self.tree, lambda row, column: self.known[row].place() if column == "#0" else "")
        self.status = tk.StringVar(self, "Looking...")
        l = ttk.Label(self.body, textvariable=self.status)
        progress.turn(l, lambda: self.busy or self.waits)
        l.live = True
        l.pack(anchor="w")
        r = self.row()
        self.main = ttk.Button(r, text="Add to this archive..." if files else "Open", command=self.open, style="Main.TButton")
        self.main.pack(side="left", padx=(0, 6))
        ttk.Button(r, text="Another archive...", command=self.other).pack(side="left", padx=(0, 6))
        ttk.Button(r, text="Find archives in a folder...", command=self.look_in).pack(side="left", padx=(0, 6))
        if not files:
            ttk.Button(r, text="Remove from the list...", command=self.forget).pack(side="left")
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        self.tree.bind("<Double-1>", lambda e: self.tree.identify_row(e.y) and self.open())
        self.tree.bind("<Return>", lambda e: self.open())
        self.bind("<Escape>", lambda e: self.destroy())
        self.show()

    def show(self):
        self.later(lambda: ready(self.exe), self.fill)

    def fill(self, all, said=""):
        all.sort(key=lambda a: a.state != "here")  # each part stays in its order
        self.tree.delete(*self.tree.get_children())
        self.known = {self.tree.insert("", "end", text=f"{a.name}   ({a.place()})", values=(len(a.rows()), size(a.size), day(a.read)), tags=() if a.state == "here" else ("away",)): a for a in all}
        self.recolour()
        n = sum(a.state == "here" for a in all)
        self.status.set(said or (f"{len(all)} archive(s). Within reach at the moment: {n}." if all else "No archives are known yet. Find archives in a folder, or choose one."))
        if all:
            row = self.tree.get_children()[0]
            self.tree.selection_set(row), self.tree.focus(row)

    def recolour(self):
        self.tree.tag_configure("away", foreground=style.C["grey"])

    def chosen(self):
        return next((self.known[r] for r in self.tree.selection()), None)

    def open(self):
        a = self.chosen()
        if not a:
            messagebox.showinfo(self.title_, "Select an archive in the list first.", parent=self)
        elif a.state != "here":
            messagebox.showinfo(self.title_, a.place() + "\n\nConnect that drive, then open this window again." if a.state == "away" else a.place() + "\n\nIf it was moved, use \"Another archive\".", parent=self)
        else:
            self.go(a.now)

    def go(self, path):
        folders.Contents(self.master, self.exe, self.values, path, coming=self.files)
        if self.files:
            self.destroy()

    def other(self):
        path = filedialog.askopenfilename(parent=self, title="Choose an archive", filetypes=[("Fotarka archives", "*.fka")])
        if path and not folders.is_archive(path):
            messagebox.showinfo(self.title_, "This .fka file is one photo or video, not an archive of several files.", parent=self)
        elif path:
            self.go(os.path.normpath(path))

    def look_in(self):
        if not self.busy and (d := filedialog.askdirectory(parent=self, title="Find archives in this folder and its subfolders")):
            self.status.set("Looking for archives...")
            self.begin(self.walk, os.path.normpath(d))

    def walk(self, top):
        n = bad = 0
        for folder, dirs, files in options.walk(top):
            dirs[:] = [d for d in dirs if d.lower() not in options.CACHE_NAMES]
            for f in files:
                if self.halt.is_set():
                    raise Stopped
                p = os.path.join(folder, f)
                if options.packed(f) and folders.is_archive(p):
                    try:
                        catalogue.look(self.exe, p)
                        n += 1
                    except ValueError:
                        bad += 1
                    self.say("found", n)
        return f"{n} archive(s) found there." + (f" {bad} could not be read." if bad else ""), ready(self.exe)

    def on_found(self, n):
        self.status.set(f"Looking for archives: {n} found...")

    def on_end(self, e):
        self.fill(e[1], e[0])

    def on_stopped(self):
        self.status.set("Stopped.")

    def on_error(self, text):
        self.status.set(text)

    def forget(self):
        a = self.chosen()
        if a and style.ask(self, self.title_, f"Remove this archive from the list?\n\n{a.place()}\n\nThe archive itself is not changed. It appears in the list again when you open it.", ["Remove"]) == 0:
            catalogue.forget(a)
            self.show()


class Search(tools.Window):
    """Which archive has this file?"""
    MOST = 2000  # rows

    def __init__(self, root, exe, values):
        super().__init__(root, "Search all archives", "980x560")
        self.exe, self.values, self.all, self.texts, self.known, self.timer, self.turn = exe, values, None, [], {}, None, 0
        r = self.row()
        ttk.Label(r, text="Search:").pack(side="left")
        self.word = tk.StringVar(self)
        e = ttk.Entry(r, textvariable=self.word)
        e.access_name = "Part of a name, a folder, an archive or a date"
        e.pack(side="left", fill="x", expand=True, padx=6)
        ttk.Button(r, text="Known archives...", command=lambda: Known(self.master, exe, values)).pack(side="left")
        self.note("Type parts of a file, folder or archive name in any order, or a date such as 2026-12 or 2026-12-24. The date is when the file was last changed. For photos, that is usually the day they were taken.", pady=(4, 0))
        self.tree = self.table(self.body, (("Size", 90), ("Date", 130), ("Archive", 220)), ("File", 480), 14, "browse")
        self.tree.column("Archive", anchor="w"), self.tree.heading("Archive", anchor="w")
        self.tip = tools.Tip(self.tree, lambda row, column: self.known[row][1][0] if column == "#0" else self.known[row][0].place() if column == "#3" else "")
        self.status = tk.StringVar(self, "Reading the lists...")
        l = ttk.Label(self.body, textvariable=self.status, justify="left", wraplength=940)
        progress.turn(l, lambda: self.waits)
        l.live = True
        l.pack(anchor="w", fill="x")
        r = self.row()
        ttk.Button(r, text="Show it in its archive", command=self.open, style="Main.TButton").pack(side="left")
        ttk.Button(r, text="Close", command=self.destroy).pack(side="right")
        style.follow(self, self.word, lambda *_: self.soon())
        self.tree.bind("<<TreeviewSelect>>", lambda e: self.told())
        self.tree.bind("<Double-1>", lambda e: self.tree.identify_row(e.y) and self.open())
        self.tree.bind("<Return>", lambda e: self.open())
        self.bind("<Escape>", lambda e: self.destroy())
        e.focus_set()
        self.later(self.read, self.filled)

    def read(self):
        """In the background. The text of every row is made once, so that typing is quick."""
        all = ready(self.exe)
        return all, [(f"{r[0]}\t{a.name}\t{day(r[2])[:10]}".lower(), a, r) for a in all for r in a.rows()]

    def filled(self, r):
        self.all, self.texts = r
        self.find()

    def recolour(self):
        self.tree.tag_configure("away", foreground=style.C["grey"])

    def soon(self):
        if self.timer:
            self.after_cancel(self.timer)
        self.timer = self.after(200, self.find)

    def find(self):
        self.timer = None
        if self.all is None:
            return
        self.turn += 1
        turn, words, texts = self.turn, self.word.get().lower().split(), self.texts
        self.later(lambda: [t for t in texts if all(x in t[0] for x in words)] if words else [], lambda found: turn == self.turn and self.show(words, found))

    def show(self, words, found):
        self.tree.delete(*self.tree.get_children())
        self.known = {}
        self.recolour()
        found.sort(key=lambda t: t[1].state != "here")
        for _, a, r in found[:self.MOST]:
            up, _, name = r[0].rpartition(os.sep)
            self.known[self.tree.insert("", "end", text=name + (f"   ({up})" if up else ""), values=(size(r[1]), day(r[2]), a.name), tags=() if a.state == "here" else ("away",))] = a, r
        away = sum(a.state != "here" for a in self.all)
        self.status.set((f"{len(found)} file(s) found." + (f" The first {self.MOST} are shown." if len(found) > self.MOST else "") if words else
                         f"{len(self.texts)} file(s) in {len(self.all)} archive(s)." if self.all else "No archives are known yet. Click \"Known archives\" to find yours.") + (f" {away} archive(s) can't be reached at the moment. Their files are grey." if away else ""))

    def chosen(self):
        return next((self.known[r] for r in self.tree.selection()), None)

    def told(self):
        if c := self.chosen():
            self.status.set(f"{c[1][0]}\nArchive: {c[0].place()}")

    def open(self):
        c = self.chosen()
        if not c:
            messagebox.showinfo("Search all archives", "Select a file in the list first.", parent=self)
        elif c[0].state != "here" or not os.path.isfile(c[0].now):
            messagebox.showinfo("Search all archives", c[0].place() if c[0].state != "here" else f"No longer there: {c[0].now}", parent=self)
        else:
            folders.Contents(self.master, self.exe, self.values, c[0].now, show=c[1][0])


class Twice(folders.Work):
    """Files in a folder that are in an archive already, bit for bit. Those that the archive really gives back can go."""
    NAME = "Files that are already archived"

    def __init__(self, root, exe, values, folder=""):
        super().__init__(root, self.NAME, "980x600")
        self.exe, self.values, self.found, self.all = exe, values, {}, []
        self.note("Finds files in a folder that are already in one of your archives, under any name. It compares the contents of the files, not their names. "
                  "A single .fka file counts as its original photo or video. Nothing is changed until you confirm.")
        self.folder = tk.StringVar(self, folder)
        r = self.row()
        ttk.Label(r, text="Folder:").pack(side="left")
        e = ttk.Entry(r, textvariable=self.folder)
        e.access_name = "Folder to search"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.folder)
        ttk.Button(r, text="Choose...", command=self.choose).pack(side="left")
        self.tree = self.table(self.body, (("Size", 90), ("In the archive", 300), ("Archive", 200)), ("File", 360), 12)
        for c in ("In the archive", "Archive"):
            self.tree.column(c, anchor="w"), self.tree.heading(c, anchor="w")
        self.tip = tools.Tip(self.tree, lambda row, column: self.found[row][0] if column == "#0" else self.found[row][3] if column == "#2" else self.found[row][2].place() if column == "#3" else "")
        self.foot(("Search", self.look), (f"Move to the {system.BIN}...", self.remove), ("Known archives...", lambda: Known(self.master, exe, values)))
        self.keys[0].configure(style="Main.TButton")
        self.keys[1].configure(state="disabled")
        self.bind("<Return>", lambda e: e.widget.winfo_class() == "TEntry" and self.look())
        self.recolour()
        self.status.set("Choose a folder, then click Search.")

    def recolour(self):
        self.tree.tag_configure("away", foreground=style.C["grey"])

    def working(self, on):
        super().working(on)
        if not on and not self.found:
            self.keys[1].configure(state="disabled")

    def choose(self):
        if d := filedialog.askdirectory(parent=self, title="Folder to search", initialdir=self.folder.get() or None):
            self.folder.set(os.path.normpath(d))

    def look(self):
        top = self.folder.get().strip().strip('"')
        if self.busy:
            return
        if not os.path.isdir(top):
            messagebox.showinfo(self.NAME, "Choose a folder first.", parent=self)
            return
        self.tree.delete(*self.tree.get_children())
        self.found = {}
        self.working(True)
        self.status.set("Reading the lists of your archives...")
        self.begin(self.scan, os.path.abspath(top))

    def scan(self, top):
        all = ready(self.exe)
        by = {}
        for a in all:
            for p, n, _, h in a.rows():
                if n:
                    by.setdefault(n, {}).setdefault(h, []).append((a, p))
        for k in by.values():
            for l in k.values():
                l.sort(key=lambda x: x[0].state != "here")  # one that can be reached is of more use
        todo, seen, bad = [], 0, 0
        for folder, dirs, files in os.walk(folders.long(top), onerror=lambda e: None):
            dirs[:] = [d for d in dirs if d.lower() not in options.CACHE_NAMES and not os.path.islink(p := os.path.join(folder, d)) and not os.path.isjunction(p)]
            for f in files:
                if self.halt.is_set():
                    raise Stopped
                p = os.path.join(folder, f)
                try:
                    if os.path.islink(p):
                        continue
                    n = os.path.getsize(p)
                    seen += 1
                    o = catalogue.original(p) if options.packed(f) else None
                    if o and o[1] in by.get(o[0], {}):
                        todo.append((p, n, o[1], o[0]))
                    elif not o and n in by and not folders.is_archive(p):  # an archive is never offered here
                        todo.append((p, n, None, n))
                except OSError:
                    bad += 1
            self.say("seen", seen)
        whole, done, out = sum(t[1] for t in todo if not t[2]) or 1, 0, []
        for p, n, h, of in todo:
            if not h:
                try:
                    def tell(k):
                        nonlocal done
                        done += k
                        self.say("compared", done, whole)
                    h = backup.digest(p, self.halt, tell).hex()
                except backup.Stopped:
                    raise Stopped from None
                except OSError:
                    bad += 1
                    continue
            if there := by[of].get(h):
                out.append((p.removeprefix("\\\\?\\") if not p.startswith("\\\\?\\UNC") else p, n, *there[0]))
        return "found", out, seen, bad, len(all)

    def on_seen(self, n):
        self.status.set(f"Searching: {n} file(s)...")

    def on_compared(self, n, whole):
        self.bar.configure(value=n, maximum=whole)
        self.status.set(f"Comparing files of the same size: {min(99, 100 * n // whole)}%")

    def on_end(self, e):
        self.bar.configure(value=0)
        if e[0] == "proved":
            self.proved(*e[1:])
            return
        _, out, seen, bad, known = e
        for f in out:
            up, _, name = f[0].rpartition(os.sep)
            self.found[self.tree.insert("", "end", text=f"{name}   ({up})", values=(size(f[1]), f[3], f[2].name), tags=() if f[2].state == "here" else ("away",))] = f
        self.working(False)
        away = sum(f[2].state != "here" for f in out)
        self.status.set("No archives are known yet. Click \"Known archives\" to find yours." if not known else
                        (f"{len(out)} of {seen} file(s), {size(sum(f[1] for f in out))}, are already in an archive." if out else f"None of these {seen} file(s) is in a known archive.")
                        + (f" Some are in archives that can't be reached at the moment ({away}). They stay where they are." if away else "") + (f" {bad} could not be read." if bad else ""))

    def remove(self):
        if self.busy:
            return
        rows = self.tree.selection() or self.tree.get_children()
        files = [self.found[r] for r in rows]
        go = [f for f in files if f[2].state == "here" and tools.has_bin(f[0])]
        if not go:
            self.status.set(f"Nothing can be moved: these archives can't be reached at the moment, or the files are on a drive without a {system.BIN}.")
            return
        self.working(True)
        self.status.set("Testing that these files can be restored from the archives...")
        self.begin(self.prove, go, len(files) - len(go))

    def prove(self, go, left):
        """In the background: every archive restores its files from the disk now, and each is compared once more."""
        groups, same, said = {}, [], []
        for f in go:
            groups.setdefault(f[2].now, []).append(f[0])
        before = tools.states([folders.long(p) for p in [*groups, *(f[0] for f in go)]])
        for k, (path, files) in enumerate(groups.items()):
            name, last = self.write(files), ("fail", "", f"{system.FKA} stopped before it had finished.")
            try:
                for e in self.engine("same", "--anywhere", "--threads", str(options.count(self.values["threads"])), *(["--low"] if self.values["pack_low"] == "1" else []), "--files", name, files=[(path, os.path.basename(path))]):
                    if e[0] == "part":
                        self.say("proving", k + int(e[2]) / max(1, int(e[3])), len(groups))
                    elif e[0] == "same":
                        same.append(e[1])
                    elif e[0] in ("ok", "keep", "fail"):
                        last = e
            finally:
                options.gone(name)
            if last[0] == "fail":
                said.append(f"{os.path.basename(path)}: {last[2]}")
        return "proved", go, set(same), before, left, said

    def on_proving(self, n, whole):
        self.bar.configure(value=n, maximum=whole)
        self.status.set(f"Testing that these files can be restored from the archives: {min(99, int(100 * n / whole))}%")

    def on_stopped(self):
        super().on_stopped()
        self.status.set("Stopped. All files stay where they are.")

    def proved(self, all, same, before, left, said):
        self.working(False)
        go = [f for f in all if f[0] in same]
        left += len(all) - len(go)
        why = "\n".join(said)
        if not go:
            self.status.set("All files stay where they are. " + (why or "The files in the archive are different from these."))
            return
        archives = list(dict.fromkeys(f[2].now for f in go))
        few = lambda l: "\n".join(l[:5]) + (f"\n... and {len(l) - 5} more" if len(l) > 5 else "")
        if style.ask(self, self.NAME, f"{len(go)} file(s), {size(sum(f[1] for f in go))}, have just been restored from the archive and are identical:\n\n{few([f[0] for f in go])}\n\n"
                     + (f"{left} other file(s) stay where they are.\n\n" if left else "") + f"Move them to the {system.BIN}? They are still in:\n{few(archives)}\n\nYou gain the space when you empty the {system.BIN}.", [f"Move to the {system.BIN}"]) != 0:
            self.status.set("All files stay where they are.")
            return
        now = tools.states([folders.long(p) for p in [*archives, *(f[0] for f in go)]])
        still = lambda p: now.get(folders.long(p)) == before.get(folders.long(p)) is not None
        gone = set(tools.recycle([f[0] for f in go if still(f[0]) and still(f[2].now)], int(self.wm_frame(), 16)))
        for r in [r for r, f in self.found.items() if f[0] in gone]:
            self.tree.delete(r)
            del self.found[r]
        left += len(go) - len(gone)
        self.status.set(f"{len(gone)} file(s) are now in the {system.BIN}. You gain the space when you empty it." + (f" {left} stay." if left else "") + (f"\n{why}" if why else ""))
        self.working(False)

    @staticmethod
    def write(paths):
        return folders.write(paths)
