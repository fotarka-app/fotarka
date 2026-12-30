"""Whole folders in one .fka: a window that makes such an archive, and one that shows what is in it."""
import os, queue, shutil, subprocess, tempfile, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
import dnd, options, sizes, small, style, tools
from survey import HIDE, Stopped, Worker

size = style.size
TITLE = "Archive a folder"


def is_archive(path):
    """Is this .fka a whole folder? Its 17th byte says what a .fka is."""
    try:
        with open(path, "rb") as f:
            b = f.read(17)
        return options.packed(path) and len(b) == 17 and b[:7] == b"ARWPACK" and b[16] == 11
    except OSError:
        return False


def origin(path):
    """The size of what this .fka was made of. None for other files, and for archives, which stay as they are when they go in another archive."""
    if not options.packed(path):
        return None
    try:
        with open(path, "rb") as f:
            b = f.read(17)
        return int.from_bytes(b[8:16], "little") if len(b) == 17 and b[:7] == b"ARWPACK" and not (b[7:8] >= b"3" and b[16] == 11) else None
    except OSError:
        return None


CONVERT = ("As the original files", "As .fka files, as they are")


def about(n):
    """The question when .fka files go in an archive."""
    return (f"{n} of these files are .fka files. How should they be in the archive?\n\n"
            "As the original files: photo.jpg.fka is photo.jpg in the archive, and that is what you get when you restore. They are not packed again, only copied and tested, and take the same space.\n\n"
            "The .fka files that you have now are not changed.")


def project(path):
    """An archive of a DaVinci Resolve project is a folder that ends in .dra. It is only of use as a whole."""
    return path.lower().rstrip("\\/").endswith(".dra") and os.path.isdir(path)


def long(path):
    p = os.path.abspath(path)
    return p if p.startswith("\\\\") else "\\\\?\\" + p


class Work(Worker):
    """Both windows: a bar, a line of text, and one run of fka.exe."""
    def foot(self, *buttons):
        self.bar = ttk.Progressbar(self.body)
        self.bar.pack(fill="x", pady=(8, 2))
        self.status = tk.StringVar(self)
        l = ttk.Label(self.body, textvariable=self.status, justify="left", wraplength=700)
        l.live = True
        l.pack(anchor="w", fill="x")
        l.bind("<Configure>", lambda e: l.configure(wraplength=max(200, e.width - 4)))
        r = self.row()
        self.keys = []
        for text, action in buttons:
            self.keys.append(ttk.Button(r, text=text, command=action))
            self.keys[-1].pack(side="left", padx=(0, 6))
        ttk.Button(r, text="Close", command=self.close).pack(side="right")
        self.stopper = ttk.Button(r, text="Stop", command=self.halted, state="disabled")
        self.stopper.pack(side="right", padx=6)
        self.protocol("WM_DELETE_WINDOW", self.close)
        self.bind("<Escape>", lambda e: self.close())  # asks first while it works

    def halted(self):
        self.status.set("Stopping...")
        self.stop()

    def close(self):
        if self.busy and not messagebox.askyesno(TITLE, "This is not finished. Stop it?\n\nNothing half done is kept, and what you had stays as it is.", parent=self):
            return
        self.destroy()

    def working(self, on):
        for b in self.keys:
            b.configure(state="disabled" if on else "normal")
        self.stopper.configure(state="normal" if on else "disabled")

    def run(self, mode, path, *args):
        """In the background: the last line that says how it went."""
        last = ("fail", path, "fka.exe stopped before it was done.")
        for e in self.engine(mode, "--threads", str(options.count(self.values["threads"])), *(["--low"] if self.values["pack_low"] == "1" else []), "--skip", *args, files=[(path, os.path.basename(path))]):
            if e[0] == "part":
                self.say("part", *map(int, e[2:5]))
            elif e[0] in ("ok", "skip", "fail", "mend"):
                last = e
        return last

    def on_part(self, n, *made):
        self.bar.configure(value=n)
        whole = float(self.bar["maximum"])
        self.status.set(f"{self.doing}: {min(99, int(100 * n / whole))}%" if whole > 1 and n else f"{self.doing}...")  # some files say nothing until they are done

    def on_stopped(self):
        self.working(False)
        self.bar.configure(value=0)
        self.status.set("Stopped. Nothing half done was kept.")

    def on_error(self, text):
        self.working(False)
        self.bar.configure(value=0)
        self.status.set(text)


class Make(Work):
    """Puts a whole folder in one file."""
    called = TITLE

    def __init__(self, root, exe, values, folder="", out=""):
        super().__init__(root, TITLE, "760x356")
        self.exe, self.values, self.made = exe, values, None
        self.note("Puts a folder with everything in it in one .fka file: subfolders, empty folders, names and dates, and files of any kind. Photos and videos in it are compressed as always. "
                  "Use this for folders that must stay together, such as the .dra archive of a DaVinci Resolve project. Everything is checked before the file counts as done, and your folder stays as it is.")
        self.folder, self.out = tk.StringVar(self, folder), tk.StringVar(self, out)
        for text, name, var, choose in (("Folder:", "Folder to archive", self.folder, self.choose), ("Save in:", "Folder for the archive, empty for next to the folder", self.out, self.choose_out)):
            r = self.row()
            ttk.Label(r, text=text, width=9).pack(side="left")
            e = ttk.Entry(r, textvariable=var)
            e.access_name = name
            e.pack(side="left", fill="x", expand=True, padx=6)
            style.path_field(e, var)
            ttk.Button(r, text="Choose...", command=choose).pack(side="left")
        ttk.Label(self.body, text="(empty = next to the folder)", style="Grey.TLabel").pack(anchor="w", padx=70)
        self.ending()
        self.status.set("Choose a folder." if not folder else "Ready.")
        self.fit()

    def ending(self):
        """The lower part of both windows."""
        self.free, self.comparing, self.top, self.convert = tk.StringVar(self, self.values["free_archive"]), False, None, False
        ttk.Checkbutton(self.body, text="Afterwards, offer to move the originals to the Recycle Bin (everything is compared first)", variable=self.free, onvalue="1", offvalue="0").pack(anchor="w", pady=(6, 0))
        self.foot(("Make the archive", self.start), ("Show in Explorer", self.show), ("Free up space...", self.free_up))
        self.keys[0].configure(style="Main.TButton")
        self.facts = small.Facts(self.body)
        self.bind("<Return>", lambda e: e.widget.winfo_class() not in ("TButton", "TCheckbutton") and self.start())
        for b in self.keys[1:]:
            b.configure(state="disabled")

    # -- the originals, when their archive is made
    def originals(self):
        return [self.top]

    def state(self):
        """All originals and the archive as they are now, to notice every change until they are moved."""
        found = [long(self.made)]
        for p in self.originals():
            if os.path.isdir(p):
                for a, ds, fs in os.walk(long(p)):
                    found += [os.path.join(a, n) for n in fs]
                    found += [os.path.join(a, d) for d in ds]
            else:
                found.append(long(p))
        return {p: None if os.path.isdir(p) else s for p, s in tools.states(found).items()}

    def free_up(self):
        if self.busy or not self.made:
            return
        if not all(map(tools.has_bin, self.originals())):
            self.status.set(f"{self.made}\nYour originals stay: their drive has no Recycle Bin, so they would be gone for good.")
            return
        self.comparing = True
        self.bar.configure(value=0)
        self.working(True)
        self.status.set("Comparing your originals with the archive...")
        self.begin(self.compare)

    def compare(self):
        """In the background: which originals are in the archive bit for bit? Everything is read from the disk again."""
        before = self.state()
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(p + "\n" for p in self.originals())
        same, stay, last = [], [], ("fail", "", "fka.exe stopped before it was done.")
        try:
            for e in self.engine("same", "--threads", str(options.count(self.values["threads"])), *(["--low"] if self.values["pack_low"] == "1" else []), *(["--convert"] if self.convert else []), "--files", name,
                                 files=[(self.made, os.path.basename(self.made))]):
                if e[0] == "part":
                    self.say("part", int(e[2]))
                elif e[0] == "same":
                    same.append(e[1])
                elif e[0] == "stay":
                    stay.append((e[1], e[2]))
                elif e[0] in ("ok", "keep", "fail", "mend"):
                    last = e
        finally:
            os.unlink(name)
        return "compared", last, same, stay, before

    def compared(self, last, same, stay, before):
        self.comparing = False
        self.working(False)
        if last[0] not in ("ok", "keep"):
            self.status.set("Your originals stay where they are: " + last[2])
            return
        why = f"{os.path.basename(stay[0][0])}: {stay[0][1]}" + (f", and {len(stay) - 1} more" if len(stay) > 1 else "") if stay else ""
        sure = set(same)
        go = [p for p in self.originals() if not stay] if self.top else [p for p in dict.fromkeys(self.originals()) if p in sure]  # a folder goes as a whole, or not at all
        if not go:
            self.status.set(f"Your originals stay where they are. {why}")
            return
        n, bytes_ = len(same), sum(before[long(p)][0] for p in same if before.get(long(p)))
        text = f"{n} original(s), {size(bytes_)}, were compared with the archive. It restores each of them exactly.\n\n" + (f"This folder with everything in it:\n{self.top}" if self.top else "\n".join(go[:6]) + (f"\n... and {len(go) - 6} more" if len(go) > 6 else ""))
        text += (f"\n\n{len(stay)} file(s) stay: {why}" if stay else "") + f"\n\nMove them to the Recycle Bin? Then the archive is the only copy, if you have no backup:\n{self.made}\n\nThe space is free when you empty the Recycle Bin."
        if style.ask(self, TITLE, text, ["Move to the Recycle Bin"]) != 0:
            self.status.set(f"Your originals stay where they are.\n{self.made}")
            return
        now = self.state()
        changed = {p for p in now.keys() | before.keys() if now.get(p, 0) != before.get(p, 0)}
        if long(self.made) in changed or self.top and changed:
            self.status.set("Your originals stay where they are: files were changed just now. Try again.")
            return
        go = [p for p in go if long(p) not in changed]
        gone = tools.recycle(go, int(self.wm_frame(), 16))
        left = len(go) - len(gone) + len(changed)
        self.status.set((f"{n if self.top else len(gone)} original(s) are in the Recycle Bin. The space is free when you empty it." if gone else "Your originals are still there.")
                        + (f" {left + len(stay)} could not be moved, or stay." if left + len(stay) else "") + f"\nThe archive: {self.made}")
        if gone and not left and not stay:
            self.keys[2].configure(state="disabled")

    def fit(self):
        """As high as what is in it."""
        if not self.winfo_exists():
            return
        self.update_idletasks()
        self.geometry(f"{max(760, self.winfo_width())}x{self.body.winfo_reqheight()}")

    def choose(self):
        if d := filedialog.askdirectory(parent=self, title="Folder to archive", initialdir=self.folder.get() or None):
            self.folder.set(os.path.normpath(d))

    def choose_out(self):
        if d := filedialog.askdirectory(parent=self, title="Save the archive in", initialdir=self.out.get() or None):
            self.out.set(os.path.normpath(d))

    def start(self, convert=None):
        """`convert`: do .fka files go in as the originals? None: ask, if there are any."""
        top = self.folder.get().strip().strip('"')
        top = top and os.path.abspath(top)  # without a \\ at its end, except for a drive
        if self.busy:
            return
        if not top or not os.path.isdir(top) or not os.path.basename(top):
            messagebox.showinfo(TITLE, "Choose a folder first. A whole drive can't be archived.", parent=self)
            return
        self.made, self.doing, self.top, self.convert = None, "Working", top, bool(convert)
        self.bar.configure(value=0, maximum=1)
        self.working(True)
        self.status.set("Looking what is in the folder...")
        self.begin(self.work, top, self.out.get().strip().strip('"'), convert)

    def work(self, top, out, convert):
        files = whole = single = 0
        for folder, _, names in os.walk(long(top)):
            for f in names:
                if self.halt.is_set():
                    raise Stopped
                try:
                    n = origin(os.path.join(folder, f)) if convert is not False else None
                    whole, files, single = whole + (os.path.getsize(os.path.join(folder, f)) if n is None else n), files + 1, single + (n is not None)
                except OSError:
                    pass  # fka.exe says what is wrong with it
        if single and convert is None:
            return "ask", single
        self.say("whole", files, whole)
        self.began, self.files, self.whole = time.time(), files, whole
        return self.run("archive", top, *(["--convert"] if convert else []), *options.pack_choices(self.values), *(["-o", out] if out else []))

    def on_whole(self, files, whole):
        self.doing = f"{files} file(s), {size(whole)}"
        self.bar.configure(maximum=max(1, whole))
        self.status.set(self.doing)

    def on_part(self, n, read=0, made=0):
        self.bar.configure(value=n)
        percent = min(99, int(100 * n / max(1, self.whole)))
        if self.comparing:
            self.title(f"{percent}% {self.called}")
            self.status.set(f"Comparing your originals with the archive: {percent}%")
            return
        self.title(f"{percent}% {self.called}")
        self.facts.show(str(self.files), time.time() - self.began, min(n, self.whole), self.whole, read, made)
        self.status.set(f"Working: {percent}%" if n < self.whole else "Everything is packed. The finished archive is checked now...")

    def working(self, on):
        super().working(on)
        if on and not self.comparing:
            self.facts.pack(fill="x", before=self.stopper.master, pady=(4, 0))
        elif on:
            pass
        else:
            self.title(self.called)
            self.facts.pack_forget()
        self.after_idle(self.fit)
        if not on and not self.made:
            for b in self.keys[1:]:
                b.configure(state="disabled")

    def on_error(self, text):
        self.comparing = False
        super().on_error(text)

    def on_stopped(self):
        was, self.comparing = self.comparing, False
        super().on_stopped()
        if was:
            self.status.set(f"Stopped. Your originals stay where they are.\nThe archive: {self.made}")

    def finished(self):
        """The archive is there."""
        self.working(False)
        if self.made and self.free.get() == "1":
            self.free_up()

    def on_end(self, e):
        self.bar.configure(value=0)
        if e[0] == "compared":
            self.compared(*e[1:])
            return
        if e[0] == "ask":
            self.working(False)
            k = style.ask(self, TITLE, about(e[1]), CONVERT)
            if k is None:
                self.status.set("Nothing was done.")
            else:
                self.start(k == 0)
            return
        if e[0] == "ok":
            self.made = e[5]
            a, b = int(e[2]), int(e[3])
            self.bar.configure(value=float(self.bar["maximum"]))
            self.status.set(f"Done, and checked: {size(a)} became {size(b)}" + (f" ({100 * b / a:.1f}%)" if a else "") + f".\n{self.made}\nYour folder is still there. Before you delete it, restore the archive once and open what came out.")
        elif e[0] == "skip":
            self.made = os.path.join(self.out.get().strip().strip('"') or os.path.dirname(e[1]), os.path.basename(e[1]) + ".fka")
            self.status.set("This archive exists already, and has exactly these files.")
        else:
            self.status.set("Not archived: " + e[2])
        self.finished()

    def show(self):
        if self.made:
            subprocess.Popen(f'explorer.exe /select,"{os.path.abspath(self.made)}"')


class Join(Make):
    """Puts chosen files in one new archive: photos, videos and others, and .fka files as what they were made of."""
    called = "One archive from chosen files"

    def __init__(self, root, exe, values, paths, out=""):
        Work.__init__(self, root, self.called, "760x330")
        self.exe, self.values, self.made, self.paths = exe, values, None, paths
        self.single = len([p for p in paths if options.packed(p)])  # .fka files
        self.note("Packs these files, and puts them in one archive. " + ("The .fka files among them go in as the files that they were made of, without packing them again. " if self.single else "")
                  + "Every file is restored and compared before the archive counts as done, and your files stay where they are." if self.single < len(paths) else
                  "Puts these .fka files in one archive. Each of them is in it as the file that it was made of: photo.jpg.fka becomes photo.jpg. Nothing is packed again, so this is quick, and no quality is lost. "
                  "Every file is restored and compared before the archive counts as done, and the single .fka files stay where they are.")
        try:
            base = os.path.commonpath([os.path.dirname(p) for p in paths])
        except ValueError:  # on several drives
            base = ""
        name = os.path.basename(base) or "Archive"
        place = out if out and os.path.isdir(out) else base or os.path.dirname(paths[0])
        self.out = tk.StringVar(self, next(p for k in range(1, 9999) if not os.path.exists(p := os.path.join(place, name + (f" ({k})" if k > 1 else "") + ".fka"))))
        r = self.row()
        ttk.Label(r, text="Archive:", width=9).pack(side="left")
        e = ttk.Entry(r, textvariable=self.out)
        e.access_name = "Name and place of the new archive"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.out)
        ttk.Button(r, text="Choose...", command=self.choose_out).pack(side="left")
        self.ending()
        n = len([p for p in paths if is_archive(p)])
        self.status.set(f"{len(paths)} file(s), {size(sum(os.path.getsize(p) for p in paths if os.path.exists(p)))}." + (f" {n} of them are archives themselves, and go in as they are." if n else ""))
        self.fit()

    def choose_out(self):
        now = self.out.get().strip().strip('"')
        if p := filedialog.asksaveasfilename(parent=self, title="Save the archive as", initialdir=os.path.dirname(now) or None, initialfile=os.path.basename(now), filetypes=[("Fotarka archive", "*.fka")], confirmoverwrite=False):
            self.out.set(os.path.normpath(p))

    def start(self):
        out = self.out.get().strip().strip('"')
        if self.busy:
            return
        if not os.path.isabs(out) or not os.path.basename(out):
            messagebox.showinfo(TITLE, "Choose a name and a place for the archive first.", parent=self)
            return
        if not out.lower().endswith(".fka"):
            out += ".fka"
            self.out.set(out)
        self.made, self.doing = None, "Working"
        self.bar.configure(value=0, maximum=1)
        self.working(True)
        self.status.set("Looking at the files...")
        self.begin(self.work, out)

    def work(self, out):
        whole = 0
        for p in self.paths:
            n = origin(p)
            whole += n if n is not None else os.path.getsize(p) if os.path.exists(p) else 0
        self.say("whole", len(self.paths), whole)
        self.began, self.files, self.whole = time.time(), len(self.paths), whole
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(p + "\n" for p in self.paths)
        try:
            return self.run("join", out, "--files", name, *options.pack_choices(self.values))
        finally:
            os.unlink(name)

    def originals(self):
        return self.paths

    def on_end(self, e):
        self.bar.configure(value=0)
        if e[0] == "compared":
            self.compared(*e[1:])
            return
        if e[0] == "ok":
            self.made = e[5]
            self.bar.configure(value=float(self.bar["maximum"]))
            self.status.set(f"Done, and checked: {len(self.paths)} file(s) in one archive of {size(int(e[3]))}. " + (f"Before they had {size(int(e[2]))}" + (f" ({100 * int(e[3]) / int(e[2]):.1f}% is left)." if int(e[2]) else ".") if self.single < len(self.paths) else f"Their originals have {size(int(e[2]))}.") + f"\n{self.made}\n"
                            f"{'Your files' if self.single < len(self.paths) else 'The single .fka files'} are still there. Before you delete them, open the archive once and look at what is in it.")
        else:
            self.status.set("No archive was made: " + e[2])
        self.finished()


class Contents(Work):
    """What is in an archive. All of it or chosen files can be restored, others can come in, and parts can go."""
    def __init__(self, root, exe, values, path):
        super().__init__(root, os.path.basename(path), "940x740" if root.winfo_screenheight() > 800 else "940x620")
        self.exe, self.values, self.path, self.rows = exe, values, path, {}
        self.dropped, self.news, self.changing, self.into = queue.Queue(), "", None, ""  # news: said after the list was read again; changing: the work that changes the archive
        self.tree = self.table(self.body, (("Size", 90), ("In the archive", 110), ("Size left", 80)), ("Name", 380), height=6)
        self.icons, self.sorting, self.sums = sizes.Icons(self), None, {}  # sums: path -> size, size in the archive, is it a folder?
        self.helping, self.copies, self.made, self.sending, self.press = None, {}, [], False, None  # for dragging out: what is being restored, what was, is it being dragged?
        for c in ("#0", *self.tree["columns"]):
            self.tree.heading(c, command=lambda c=c: self.sort(c))
        scroll = next(c for c in self.tree.master.winfo_children() if c.winfo_class() == "TScrollbar")
        self.bars = sizes.Bars(self.tree.master, self.tree, self.numbers)
        self.bars.pack(side="right", fill="y", before=self.tree)
        self.tree.configure(yscrollcommand=lambda *a: (scroll.set(*a), self.bars.soon()))
        self.hint = tk.StringVar(self)
        if self.winfo_screenheight() > 800:
            self.map = sizes.Map(self.body, self.go_to, self.hint.set)
            self.map.pack(fill="x", pady=(0, 2))
            r = ttk.Frame(self.body)
            r.pack(fill="x")
            sizes.Key(r).pack(side="left")
            ttk.Label(self.body, textvariable=self.hint, style="Grey.TLabel").pack(anchor="w", fill="x")
        else:
            self.map = None
        self.tree.bind("<ButtonPress-1>", self.pressed)
        self.tree.bind("<B1-Motion>", self.moved)
        self.tree.bind("<ButtonRelease-1>", self.released)
        self.tree.bind("<Double-1>", self.double)
        self.tree.bind("<Return>", lambda e: [self.open(self.paths[r]) for r in self.tree.selection()[:1] if self.kinds[self.paths[r]] == "file"] and "break")
        self.foot(("Restore everything...", self.everything), ("Restore the chosen files...", self.some), ("Check", self.check))
        r = self.row()
        for text, action in (("Add files...", self.add_files), ("Add a folder...", self.add_folder), ("Delete the chosen...", self.remove)):
            self.keys.append(ttk.Button(r, text=text, command=action))
            self.keys[-1].pack(side="left", padx=(0, 6))
        ttk.Label(r, text="or drop files here. Drag files out to restore them, double-click to open.", style="Grey.TLabel").pack(side="left", padx=6)
        self.facts = small.Facts(self.body)
        self.tree.bind("<Delete>", lambda e: self.remove())
        self.hwnd = None
        self.watch()
        self.tree.bind("<<TreeviewSelect>>", lambda e: self.told(), add="+")
        self.working(True)
        self.stopper.configure(state="disabled")
        self.status.set("Reading the list...")
        self.wanted = None
        self.begin(self.look)

    def look(self):
        r = subprocess.run([self.exe, "list", self.path], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", creationflags=HIDE)
        if r.returncode:
            raise ValueError(r.stderr.strip() or "This file can't be read.")
        return "list", [l.split("\t", 3) for l in r.stdout.splitlines()]

    def on_error(self, text):
        self.helping = None
        super().on_error(text.removeprefix("ValueError: "))

    def on_stopped(self):
        self.helping = None
        super().on_stopped()

    def fill(self, all):
        opened = {p for p, r in self.rows.items() if self.tree.item(r, "open")}
        self.tree.delete(*self.tree.get_children())
        self.rows = {}
        files = [e for e in all if e[0] == "file"]
        self.sums = {e[3]: [int(e[1]), int(e[2]), False] if e[0] == "file" else [0, 0, True] for e in all}
        for _, a, b, path in files:
            while path:
                path = path.rpartition("\\")[0]
                if path in self.sums:
                    self.sums[path][0] += int(a)
                    self.sums[path][1] += int(b)
        for kind, a, b, path in all:
            if not path:
                continue
            up, _, name = path.rpartition("\\")
            self.rows[path] = self.tree.insert(self.rows.get(up, ""), "end", text=name + ("\\" if kind == "folder" else ""), values=self.words(path),
                                               image=self.icons.of(name, kind == "folder"))
            if path in opened:
                self.tree.item(self.rows[path], open=True)
        self.kinds, self.sizes = {e[3]: e[0] for e in all}, {e[3]: int(e[1]) for e in all}
        self.paths = {r: p for p, r in self.rows.items()}
        self.most = {}
        for p, (a, _, _) in self.sums.items():
            if p:
                up = p.rpartition("\\")[0]
                self.most[up] = max(a, self.most.get(up, 0))
        self.arrange()
        self.bars.soon()
        if self.map:
            self.map.show(self.sums)
        self.summary = f"{len(files)} file(s), {size(sum(int(e[1]) for e in files))}. They take {size(os.path.getsize(self.path))} here."
        if self.news:  # it stays until something else is chosen or done
            self.summary = f"{self.news}\n{self.summary}"
        self.status.set(self.summary)
        self.news = ""

    def recolour(self):
        """The icons stand on the colour of the list."""
        for p, r in self.rows.items():
            self.tree.item(r, image=self.icons.of(p, self.kinds[p] == "folder"))

    def words(self, path):
        a, b, folder = self.sums[path]
        return ("", "", "") if folder and not a else (size(a), size(b) if b or not a else "twice", sizes.percent(b, a) if a else "")

    def numbers(self, row):
        """For the bars."""
        path = self.paths.get(row)
        return (*self.sums[path][:2], self.most[path.rpartition("\\")[0]]) if path else (0, 0, 0)

    def sort(self, column):
        """A click on a heading: rising, falling, and the third time as in the archive."""
        self.sorting = None if self.sorting == (column, True) else (column, self.sorting == (column, False))
        for c in ("#0", *self.tree["columns"]):
            text = "Name" if c == "#0" else c
            self.tree.heading(c, text=text + ({False: "  \u25b2", True: "  \u25bc"}[self.sorting[1]] if self.sorting and c == column else ""))
        self.arrange()

    def arrange(self):
        """Every folder is sorted for itself."""
        column, falling = self.sorting or ("", False)
        key = {"": lambda p: 0, "#0": lambda p: p.rpartition("\\")[2].lower(), "Size": lambda p: self.sums[p][0], "In the archive": lambda p: self.sums[p][1],
               "Size left": lambda p: self.sums[p][1] / self.sums[p][0] if self.sums[p][0] else -1}[column]
        inside = {}
        for p in self.rows:
            inside.setdefault(p.rpartition("\\")[0], []).append(p)
        for up, paths in inside.items():
            self.tree.set_children(self.rows.get(up, ""), *(self.rows[p] for p in sorted(paths, key=key, reverse=falling)))
        self.bars.soon()

    def go_to(self, path):
        """A block of the map was clicked."""
        if row := self.rows.get(path):
            self.tree.see(row)
            self.tree.selection_set(row)
            self.tree.focus(row)

    def told(self):
        if self.map:
            self.map.mark(self.paths[r] for r in self.tree.selection())
        if not self.busy and self.rows:
            n = len(self.tree.selection())
            self.status.set(f"{n} chosen. A folder stands for all that is in it." if n else self.summary)

    def ready(self, doing, paths=()):
        """`paths`: only these are restored. The numbers of fka.exe are for the whole archive."""
        self.doing, self.changing = doing, None
        part = sum(self.sums[p][0] for p in paths if not any(p.startswith(q + "\\") for q in paths)) / max(1, self.sums[""][0]) if paths else 1
        self.bar.configure(value=0, maximum=max(1, os.path.getsize(self.path) * part))
        self.working(True)
        self.status.set(doing)

    def place(self):
        d = filedialog.askdirectory(parent=self, title="Restore in this folder", initialdir=os.path.dirname(self.path))
        return os.path.normpath(d) if d else None

    def everything(self):
        if d := self.place():
            self.wanted = os.path.join(d, options.plain(os.path.basename(self.path)))
            self.ready("Restoring")
            self.begin(self.run, "unpack", self.path, "-o", d)

    def some(self):
        paths = [self.paths[r] for r in self.tree.selection()]
        if not paths:
            messagebox.showinfo(TITLE, "Choose files or folders in the list first.", parent=self)
        elif d := self.place():
            self.wanted = os.path.join(d, options.plain(os.path.basename(self.path)))
            self.ready("Restoring", paths)
            self.begin(self.pick, paths, d)

    def pick(self, paths, d):
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(p + "\n" for p in paths)
        try:
            return self.run("unpack", self.path, "--only-list", name, "-o", d)
        finally:
            os.unlink(name)

    # -- dragging files out
    def pressed(self, e):
        row = self.tree.identify_row(e.y)
        self.press = (e.x, e.y, row) if row and self.tree.identify_region(e.x, e.y) in ("tree", "cell") and "indicator" not in self.tree.identify_element(e.x, e.y) else None
        # A click on one of several chosen files keeps them all, in case they are dragged.
        if self.press and not e.state & 5 and len(self.tree.selection()) > 1 and row in self.tree.selection():
            self.tree.focus(row)
            return "break"

    def released(self, e):
        if self.press and not e.state & 5 and len(self.tree.selection()) > 1:
            self.tree.selection_set(self.press[2])
        self.press = None

    def moved(self, e):
        if not self.press or abs(e.x - self.press[0]) + abs(e.y - self.press[1]) < 8:
            return None
        row, self.press = self.press[2], None
        self.drag([self.paths[r] for r in (self.tree.selection() if row in self.tree.selection() else (row,))])
        return "break"

    def drag(self, paths):
        """Other programs can't read an archive. Empty files with the same names are dragged, and when they are let go somewhere the real ones take their place."""
        if self.busy:
            self.status.set("Drag again when the current work is done.")
            return
        paths = tuple(sorted(p for p in paths if not any(p.startswith(q + "\\") for q in paths)))
        if self.there(paths):
            self.drag_now(paths, self.copies[paths][1])
            return
        try:
            d, tops = self.new_place(paths)
            for p, top in zip(paths, tops):
                os.makedirs(top if self.kinds[p] == "folder" else os.path.dirname(top), exist_ok=True)
                if self.kinds[p] == "file":
                    open(top, "xb").close()
        except OSError as e:
            self.status.set(f"The files can't be restored for dragging: {e.strerror}")
            return
        self.drag_now(paths, tops, lambda: self.dropped_there(paths, d, tops))
        if not self.copies.get(paths, ("",))[0] == d:  # not dropped, or not restored
            shutil.rmtree(long(d), ignore_errors=True)

    def new_place(self, paths):
        """A new temporary folder for these files, on a drive with enough room, and where they will be in it."""
        need = sum(self.sums[p][0] for p in paths)
        chosen, error = options.cache(self.values), None
        beside = os.path.join(os.path.dirname(os.path.abspath(self.path)), options.CACHE)
        for base in (chosen if os.path.isabs(chosen) else tempfile.gettempdir(), tempfile.gettempdir(), beside):
            try:
                if shutil.disk_usage(base if os.path.isdir(base) else os.path.dirname(base)).free < need + (64 << 20):
                    continue
                os.makedirs(base, exist_ok=True)
                d = tempfile.mkdtemp(prefix="Fotarka ", dir=base)
                break
            except OSError as e:
                error = e  # such as an archive on a disk that can only be read
        else:
            raise error or OSError(28, f"there is no drive with {size(need)} free")
        tops, used = [], set()
        for k, p in enumerate(paths):
            name = p.rpartition("\\")[2]
            tops.append(os.path.join(d, str(k), name) if name.lower() in used else os.path.join(d, name))
            used.add(name.lower())
        return d, tops

    def dropped_there(self, paths, d, tops):
        """The mouse button was let go: now the files are needed. The other program waits until they are there."""
        x, y = self.winfo_pointerxy()
        over = self.winfo_containing(x, y)
        if over is not None and over.winfo_toplevel() is self:
            return False
        self.fetch(paths, d, tops)
        while self.winfo_exists() and self.busy:
            self.update()
            time.sleep(.01)
        return self.winfo_exists() and paths in self.copies and self.copies[paths][0] == d

    def fetch(self, paths, d, tops, then=None):
        self.wanted, self.helping = None, then or (lambda: None)
        self.ready("Restoring", paths)
        self.begin(self.copy, paths, d, tops)

    def copy(self, paths, d, tops):
        """In the background: restores in a folder of its own first, so that nothing half done has a real name."""
        inner = tempfile.mkdtemp(prefix="new ", dir=d)
        try:
            e = self.pick(paths, inner)
            if e[0] == "ok":
                root = os.path.join(inner, options.plain(os.path.basename(self.path)))
                for p, k in self.kinds.items():  # empty folders too
                    if k == "folder" and any(p == q or p.startswith(q + "\\") for q in paths):
                        os.makedirs(long(os.path.join(root, p)), exist_ok=True)
                files = {}
                for p, top in zip(paths, tops):
                    os.makedirs(os.path.dirname(top), exist_ok=True)
                    self.swap(long(os.path.join(root, p)), long(top))
                    for f in [os.path.join(a, f) for a, _, names in os.walk(long(top)) for f in names] if self.kinds[p] == "folder" else [long(top)]:
                        files[f] = os.stat(f).st_size, os.stat(f).st_mtime_ns
                self.copies[paths] = d, tops, files
                self.made.append((d, files))
        finally:
            shutil.rmtree(long(inner), ignore_errors=True)
        return e

    @staticmethod
    def swap(new, top):
        """The real one takes the place of the empty one. Explorer may be looking at that for a moment."""
        for n in range(50):
            try:
                if os.path.isdir(top):
                    os.rmdir(top)  # only if it is empty
                os.replace(new, top)
                return
            except OSError:
                if n == 49:
                    raise
                time.sleep(.1)

    def there(self, paths):
        """The restored copies, if they are still as we made them."""
        c = self.copies.get(paths)
        return c and all(map(os.path.exists, c[1])) and all(self.same(f, s) for f, s in c[2].items())

    def same(self, f, s):
        try:
            return (os.stat(f).st_size, os.stat(f).st_mtime_ns) == s
        except OSError:
            return False

    def drag_now(self, paths, tops, before=None):
        self.sending = True
        try:
            taken = dnd.drag_files(self, tops, True, before)
        finally:
            if self.winfo_exists():
                self.after(500, lambda: setattr(self, "sending", False))  # a drop on our own window arrives a little later
        if self.winfo_exists() and taken:
            self.status.set(f"{len(tops)} file(s) or folder(s) handed over, bit for bit the same as they were.")

    def fetched(self, e):
        then, self.helping = self.helping, None
        self.bar.configure(value=0)
        self.status.set(self.summary if e[0] == "ok" else e[2])
        if e[0] == "ok":
            then()

    # -- opening one file
    PROGRAMS = (".exe", ".com", ".bat", ".cmd", ".ps1", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".hta", ".msi", ".msp", ".scr", ".cpl", ".lnk", ".url", ".reg", ".jar", ".msc", ".pif", ".appref-ms", ".py", ".pyw")

    def double(self, e):
        row = self.tree.identify_row(e.y)
        if row and self.kinds[self.paths[row]] == "file" and self.tree.identify_region(e.x, e.y) in ("tree", "cell"):
            self.press = None
            self.open(self.paths[row])
            return "break"

    def open(self, path):
        """A temporary copy opens in the program that Windows uses for it."""
        if self.busy:
            self.status.set("Open it again when the current work is done.")
            return
        name = path.rpartition("\\")[2]
        if name.lower().endswith(self.PROGRAMS) and style.ask(self, TITLE, f'"{name}" is a program or can start one. Open it only if you know where it comes from.', ["Open it"]) != 0:
            return
        if self.there((path,)):
            self.start_file(path)
            return
        try:
            d, tops = self.new_place((path,))
        except OSError as e:
            self.status.set(f"This file can't be opened: {e.strerror}")
            return
        self.fetch((path,), d, tops, lambda: self.start_file(path))

    def start_file(self, path):
        top = self.copies[(path,)][1][0]
        try:
            os.startfile(top)
            self.status.set(f"Opened a temporary copy: {top}\nWhat you change in it stays in the copy. To keep that, add the file to the archive again.")
        except OSError as e:
            self.status.set(f"Windows can't open this file: {e.strerror}. It is here: {top}")

    def close(self):
        """Restored copies that Explorer didn't take away are still there. Another program may need them."""
        if self.busy or self.sending:
            super().close()
            return
        there = {f: s for _, files in self.made for f, s in files.items() if os.path.exists(f)}
        left = {f: s for f, s in there.items() if self.same(f, s)}
        if len(there) > len(left):
            new = [f.removeprefix("\\\\?\\") for f in there if f not in left]
            messagebox.showinfo(TITLE, f"{len(new)} temporary copies were changed. They are not in the archive, and stay where they are:\n\n" + "\n".join(new[:5]) + ("\n..." if len(new) > 5 else ""), parent=self)
        if left:
            k = style.ask(self, TITLE, f"{len(left)} temporary copies, {size(sum(s[0] for s in left.values()))}, are still in\n{os.path.dirname(self.made[0][0])}\n\n"
                          "Keep them if a program still has them open or works with them, or if copying isn't finished yet. The archive has all of them in any case.", ["Keep them", "Delete the copies"])
            if k is None:
                return
            if k == 1:
                for f, s in left.items():
                    try:
                        if self.same(f, s):  # one that was changed meanwhile stays
                            os.unlink(f)
                    except OSError:
                        pass
        elif not self.made:
            self.destroy()
            return
        for d, _ in self.made:
            for a, _, _ in os.walk(long(d), topdown=False):
                try:
                    os.rmdir(a)  # only empty ones
                except OSError:
                    pass
            try:
                if os.path.basename(os.path.dirname(d)) == options.CACHE:
                    os.rmdir(os.path.dirname(d))
            except OSError:
                pass
        self.destroy()

    # -- changing the archive
    def watch(self):
        """Files that were dropped on this window."""
        if not self.winfo_exists():
            return
        self.hwnd = dnd.still_accept(self, self.dropped.put, self.hwnd)
        while not self.dropped.empty():
            paths = self.dropped.get()
            if self.sending:  # our own files
                continue
            if self.busy:
                self.status.set("Drop these again when the current work is done.")
                continue
            x, y = self.winfo_pointerxy()
            self.add(paths, self.folder_of(self.tree.identify_row(y - self.tree.winfo_rooty()) if self.winfo_containing(x, y) is self.tree else ""))
        self.after(150, self.watch)

    def folder_of(self, row):
        """The folder in the archive that this row is, or is in."""
        path = self.paths.get(row, "") if self.rows else ""
        return path if self.kinds.get(path) == "folder" or not path else path.rpartition("\\")[0]

    def add_files(self):
        if paths := filedialog.askopenfilenames(parent=self, title="Add these files to the archive"):
            self.add([os.path.normpath(p) for p in paths], self.folder_of(next(iter(self.tree.selection()), "")))

    def add_folder(self):
        if d := filedialog.askdirectory(parent=self, title="Add this folder to the archive"):
            self.add([os.path.normpath(d)], self.folder_of(next(iter(self.tree.selection()), "")))

    def add(self, paths, into, how=None, convert=None):
        """`how`: what to do about files that are there already. `convert`: do .fka files go in as the originals? None: ask, if there are any."""
        if self.busy or not self.rows and not self.known():
            return
        top = options.plain(os.path.basename(self.path))
        if how is None and convert is None:
            what = f'"{os.path.basename(paths[0])}"' if len(paths) == 1 else f"{len(paths)} files or folders"
            k = style.ask(self, TITLE, f"Add {what} to this archive?\n\n{self.promise()}", [f'In the folder "{into}"', f'At the top, in "{top}"'] if into else ["Add"])
            if k is None:
                return
            into = into if k == 0 else ""
        self.files, self.into, self.convert = paths, into, convert
        self.change("add", "Adding", paths, "--files", ["--into", into, *([how] if how else []), *(["--convert"] if convert else [])])

    def known(self):
        """An archive of an empty folder has no rows, but can be added to."""
        return hasattr(self, "kinds")

    def promise(self):
        return "The changed archive is written next to this one and checked. Only then it takes its place, and the archive from before goes to the Recycle Bin." if tools.has_bin(self.path) else \
            "The changed archive is written next to this one and checked. Only then it takes its place. You are asked what to do with the archive from before, because this drive has no Recycle Bin."

    def remove(self):
        if self.busy:
            return
        paths = {self.paths[r] for r in self.tree.selection()}
        paths = sorted(p for p in paths if not any(p.startswith(q + "\\") for q in paths))  # what is in a chosen folder goes with it
        if not paths:
            messagebox.showinfo(TITLE, "Choose files or folders in the list first.", parent=self)
            return
        gone = [p for p, k in self.kinds.items() if k == "file" and any(p == q or p.startswith(q + "\\") for q in paths)]
        names = "\n".join(paths[:6]) + (f"\n... and {len(paths) - 6} more" if len(paths) > 6 else "")
        if style.ask(self, TITLE, f"Delete {len(gone)} file(s), {size(sum(self.sizes[p] for p in gone))}, from this archive?\n\n{names}\n\n{self.promise()}", ["Delete from the archive"]) == 0:
            self.change("remove", "Deleting", paths, "--only-list", [])

    def change(self, mode, doing, names, option, more):
        self.ready(doing)
        self.changing, self.began, self.whole = mode, time.time(), 1
        self.facts.pack(fill="x", pady=(4, 0), after=self.bar)
        self.begin(self.changed, mode, names, option, more)

    def changed(self, mode, names, option, more):
        files, new, single = 0, 0, 0
        convert = self.convert if mode == "add" else False
        for p in names if mode == "add" else ():
            for folder, _, inside in os.walk(long(p)) if os.path.isdir(p) else [(os.path.dirname(long(p)), None, [os.path.basename(p)])]:
                for f in inside:
                    if self.halt.is_set():
                        raise Stopped
                    try:
                        n = origin(os.path.join(folder, f)) if convert is not False else None
                        new, files, single = new + (os.path.getsize(os.path.join(folder, f)) if n is None else n), files + 1, single + (n is not None)
                    except OSError:
                        pass  # fka.exe says what is wrong with it
        if single and convert is None:
            return "ask", single
        self.say("whole", files, new + os.path.getsize(self.path) // 50)  # copying is that much faster
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(p + "\n" for p in names)
        try:
            return self.run(mode, self.path, option, name, *more, *options.pack_choices(self.values))
        finally:
            os.unlink(name)

    def on_whole(self, files, whole):
        self.count, self.whole = files, max(1, whole)
        self.bar.configure(maximum=self.whole)

    def on_part(self, n, read=0, made=0):
        if not self.changing:
            super().on_part(n)
            return
        self.bar.configure(value=n)
        self.facts.show(f"{self.count} new" if self.count else "-", time.time() - self.began, min(n, self.whole), self.whole)
        self.status.set(f"{self.doing}: {min(99, 100 * n // self.whole)}%" if n < self.whole * .995 else "Everything is written. The changed archive is checked now...")

    def working(self, on):
        super().working(on)
        if not on:
            self.facts.pack_forget()

    def after_change(self, e):
        """The archive was changed, or not."""
        mode, self.changing = self.changing, None
        if e[0] == "ask":
            k = style.ask(self, TITLE, about(e[1]), CONVERT)
            if k is None:
                self.status.set("Nothing was changed.")
            else:
                self.add(self.files, self.into, None, k == 0)
            return
        if e[0] == "skip" and len(e) > 3:
            k = style.ask(self, TITLE, f"{e[2]} of these files are in the archive already:\n\n" + e[3].replace("; ", "\n") + ("\n..." if int(e[2]) > 5 else "") + "\n\nThe other files are added in any case.", ["Replace them", "Leave those in the archive"])
            if k is None:
                self.status.set("Nothing was changed.")
            else:
                self.add(self.files, self.into, ("--replace", "--leave")[k], self.convert is True)
            return
        if e[0] != "ok":
            self.status.set(e[2] if e[0] == "skip" else "Nothing was changed: " + e[2])
            return
        before = e[5]
        self.news = "Added, and checked." if mode == "add" else "Deleted from the archive, and the rest was checked."
        if tools.has_bin(before):
            self.news += " The archive from before is in the Recycle Bin." if tools.recycle([before], int(self.wm_frame(), 16)) else f" The archive from before is still there: {before}"
        elif style.ask(self, TITLE, f"The changed archive is checked and in its place.\n\nThe archive from before is {before}. It takes {size(os.path.getsize(before))}, and this drive has no Recycle Bin.", ["Keep it", "Delete it for good"]) == 1:
            try:
                os.unlink(before)
            except OSError as x:
                self.news += f" The archive from before can't be deleted: {x.strerror}"
        else:
            self.news += f" The archive from before is {before}"
        self.working(True)
        self.stopper.configure(state="disabled")
        self.begin(self.look)

    def check(self):
        self.wanted = None
        self.ready("Checking")
        self.begin(self.run, "check", self.path)

    def on_end(self, e):
        self.bar.configure(value=0)
        if e[0] == "list":
            self.working(False)
            self.fill(e[1])
            return
        self.working(False)
        if self.helping:
            self.fetched(e)
            return
        if self.changing:
            self.after_change(e)
            return
        if e[0] == "ok":
            self.bar.configure(value=float(self.bar["maximum"]))
            self.status.set(f"Restored, bit for bit the same: {self.wanted}" if self.wanted else "Everything in this archive is good.")
        elif e[0] == "mend":
            self.status.set(f"{e[2]} Add this file to the list of Fotarka, then Tools, Repair.")
        else:
            self.status.set(e[2])
