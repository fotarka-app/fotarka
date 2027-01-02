"""Whole folders in one .fka: a window that makes such an archive, and one that shows what is in it."""
import collections, os, queue, shutil, subprocess, tempfile, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
from PIL import ImageTk
import backup, catalogue, options, pictures, progress, sizes, small, style, system, tools
from system import WINDOWS
if WINDOWS:
    import dnd
else:
    if system.MAC:
        import mac_dnd as dnd
    else:
        import linux_dnd as dnd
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


CONVERT = ("As the original files", "As .fka files, unchanged")


def about(n):
    """The question when .fka files go in an archive."""
    return (f"Some of these files are .fka files ({n}). How should they be stored in the archive?\n\n"
            "As the original files: photo.jpg.fka becomes photo.jpg in the archive, and that is what you get when you restore it. The files are not packed again, only copied and tested, and take up the same space.\n\n"
            "Your existing .fka files are not changed.")


def project(path):
    """An archive of a DaVinci Resolve project is a folder that ends in .dra. It is only of use as a whole."""
    return path.lower().rstrip("\\/").endswith(".dra") and os.path.isdir(path)


def long(path):
    p = options.exact(path)
    return p if p.startswith("\\\\") or not WINDOWS else "\\\\?\\" + p


def write(paths):
    """A list for fka.exe, in a temporary file."""
    fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
    with open(fd, "w", encoding="utf-8", newline="\n") as f:
        f.writelines(p + "\n" for p in paths)
    return name


class Work(Worker):
    """Both windows: a bar, a line of text, and one run of fka.exe."""
    kind = "finished"

    def foot(self, *buttons):
        self.bar = ttk.Progressbar(self.body)
        self.bar.pack(fill="x", pady=(8, 2))
        self.status = tk.StringVar(self)
        l = ttk.Label(self.body, textvariable=self.status, justify="left", wraplength=700)
        progress.turn(l, lambda: self.busy)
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
        if self.busy and not messagebox.askyesno(TITLE, "This is not finished yet. Stop it?\n\nNothing incomplete is kept, and your existing files stay as they are.", parent=self):
            return
        self.destroy()

    def working(self, on):
        for b in self.keys:
            b.configure(state="disabled" if on else "normal")
        self.stopper.configure(state="normal" if on else "disabled")

    def run(self, mode, path, *args):
        """In the background: the last line that says how it went."""
        last = ("fail", path, f"{system.FKA} stopped before it had finished.")
        for e in self.engine(mode, "--threads", str(options.count(self.values["threads"])), *(["--low"] if self.values["pack_low"] == "1" else []), "--skip", *args, files=[(path, os.path.basename(path))]):
            if e[0] == "part":
                self.say("part", *map(int, e[2:5]))
            elif e[0] == "file" or e[0] == "packed":
                self.say("file", *e[:2])
            elif e[0] == "twice" or e[0] == "check":
                self.say(e[0], int(e[1]), int(e[2]))
            elif e[0] == "repair" and len(e) == 1:
                self.say("repair")
            elif e[0] in ("ok", "skip", "fail", "mend"):
                last = e
        return last

    def on_part(self, n, *made):
        self.bar.configure(value=n)
        whole = float(self.bar["maximum"])
        self.status.set(f"{self.doing}: {min(99, int(100 * n / whole))}%" if whole > 1 and n else f"{self.doing}...")  # some files say nothing until they are done

    def on_file(self, what, path):
        """A file in an archive that is being made is begun ("file"), or packed."""

    def on_twice(self, k, n):
        self.status.set(f"Looking for identical files: {k} of {n}")

    def on_repair(self):
        self.status.set("Everything is packed. Adding repair data...")

    def on_check(self, n, whole):
        self.bar.configure(value=float(self.bar["maximum"]) * n / whole)
        self.status.set(f"Checking the {self.kind} archive: {min(99, 100 * n // whole)}%")

    def on_stopped(self):
        self.working(False)
        self.bar.configure(value=0)
        self.status.set("Stopped. Nothing incomplete was kept.")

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
        self.note("Puts a folder and everything in it into one .fka file: files of any kind, subfolders and empty folders, with their names and dates. Photos and videos are compressed as usual. "
                  "Use this for folders that must stay together, such as the .dra archive of a DaVinci Resolve project. Everything is checked before the archive is saved, and your folder is not changed.")
        self.folder, self.out = tk.StringVar(self, folder), tk.StringVar(self, out)
        for text, name, var, choose in (("Folder:", "Folder to archive", self.folder, self.choose), ("Save in:", "Folder for the archive. Leave empty to save it next to the folder", self.out, self.choose_out)):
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
        self.free, self.comparing, self.top, self.convert = tk.StringVar(self, self.values["free_archive"]), "", None, False  # comparing: what it does after the archive was made
        self.second, self.second_there, self.second_states = tk.StringVar(self, self.values["second"] if self.values["remember"] == "1" else ""), None, None
        r = self.row()
        ttk.Label(r, text="Copy to:", width=9).pack(side="left")
        e = ttk.Entry(r, textvariable=self.second)
        e.access_name = "Folder for a second copy of the archive. Leave empty for no copy"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.second)
        ttk.Button(r, text="Choose...", command=self.choose_second).pack(side="left")
        ttk.Label(self.body, text="(a second copy, ideally on another drive or a server; empty = none)", style="Grey.TLabel").pack(anchor="w", padx=70)
        ttk.Checkbutton(self.body, text=f"When done, offer to move the originals to the {system.BIN} (everything is compared first)", variable=self.free, onvalue="1", offvalue="0").pack(anchor="w", pady=(6, 0))
        self.foot(("Make the archive", self.start), (system.SHOW, self.show), ("Free up space...", self.free_up))
        self.keys[0].configure(style="Main.TButton")
        self.facts, self.map, self.checking = small.Facts(self.body), progress.Folder(self.body), None
        self.bind("<Return>", lambda e: e.widget.winfo_class() not in ("TButton", "TCheckbutton") and self.start())
        for b in self.keys[1:]:
            b.configure(state="disabled")

    # -- the originals, when their archive is made
    def originals(self):
        return [self.top]

    def as_now(self):
        """All originals and the archive as they are now, to notice every change until they are moved."""
        found = [long(self.made)] + ([long(self.second_there)] if self.second_there else [])
        for p in self.originals():
            if os.path.isdir(p):
                for a, ds, fs in os.walk(long(p)):
                    found += [os.path.join(a, n) for n in fs]
                    found += [os.path.join(a, d) for d in ds]
            else:
                found.append(long(p))
        return {p: None if os.path.isdir(p) else s for p, s in tools.states(found).items()}

    # -- a second copy of the archive
    def choose_second(self):
        if d := filedialog.askdirectory(parent=self, title="Folder for the second copy", initialdir=self.second.get() or None):
            self.second.set(os.path.normpath(d))

    def second_folder(self):
        return self.second.get().strip().strip('"')

    def copy_second(self, folder):
        """In the background. The copy is read back from its drive and compared. Returns where it is; an error says why there is none."""
        both = lambda p: tools.states([long(self.made), long(p)])
        if self.second_there and self.second_folder_of(self.second_there) == self.second_folder_of(os.path.join(folder, "x")) and len(both(self.second_there)) == 2 and both(self.second_there) == self.second_states:
            return self.second_there  # nothing has changed since
        self.second_there = None
        self.comparing = "Saving the second copy"
        self.say("part", 0)
        if not os.path.isabs(folder):
            raise OSError(22, "Choose a full path, including the drive or server")
        if not os.path.isdir(folder):
            if not system.connected(system.drive(os.path.abspath(folder))):
                raise OSError(2, "That drive or server can't be reached")
            os.makedirs(folder)
        if os.path.samefile(folder, os.path.dirname(self.made)):
            raise OSError(22, "The archive itself is in this folder. Choose another one, ideally on another drive")
        name, ending = os.path.splitext(os.path.basename(self.made))
        whole, done = max(1, os.path.getsize(self.made)), 0

        def tell(n):
            nonlocal done
            done += n
            self.say("part", int(self.whole * min(done, whole) / whole))
        try:
            for k in range(1, 999):
                to = os.path.join(folder, name + (f" ({k})" if k > 1 else "") + ending)
                if not os.path.exists(to):
                    backup.copy(self.made, to, self.halt, tell)
                    break
                if os.path.getsize(to) == whole and backup.digest(to, self.halt, fresh=True) == backup.digest(self.made, self.halt, fresh=True):
                    break  # it is there already
        except backup.Stopped:
            raise Stopped from None
        self.second_there, self.second_states = to, both(to)
        catalogue.note(self.exe, to)
        return to

    @staticmethod
    def second_folder_of(path):
        return os.path.normcase(os.path.dirname(os.path.abspath(path)))

    def only_copy(self, folder):
        """The work when no original goes."""
        try:
            return "second", self.copy_second(folder), ""
        except OSError as e:
            return "second", None, str(e.strerror or e)

    def copied(self, there, why):
        self.comparing = ""
        self.working(False)
        said = self.said + "\n" if self.said else ""
        if there:
            near = os.stat(there).st_dev == os.stat(self.made).st_dev
            self.status.set(f"{said}Second copy, read back and identical: {there}" + ("\nBoth are on the same drive, so this doesn't help if that drive fails." if near else ""))
        else:
            self.status.set(f"{said}There is NO second copy: {why}.")

    def free_up(self):
        if self.busy or not self.made:
            return
        if not all(map(tools.has_bin, self.originals())):
            self.status.set(f"{self.made}\nYour originals stay where they are. Their drive has no {system.BIN}, so they would be deleted permanently.")
            return
        self.comparing = "Comparing your originals with the archive"
        self.bar.configure(value=0)
        self.working(True)
        self.status.set("Comparing your originals with the archive...")
        self.begin(self.compare, self.second_folder())

    def compare(self, folder=""):
        """In the background: which originals are in the archive bit for bit? Everything is read from the disk again."""
        if folder:
            try:
                self.copy_second(folder)
            except OSError as e:
                return "compared", ("fail", "", f"there is NO second copy. {e.strerror or e}."), [], [], {}
            self.comparing = "Comparing your originals with the archive"
        else:
            self.second_there = None
        before = self.as_now()
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(p + "\n" for p in self.originals())
        same, stay, last = [], [], ("fail", "", f"{system.FKA} stopped before it had finished.")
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
            options.gone(name)
        return "compared", last, same, stay, before

    def compared(self, last, same, stay, before):
        self.comparing = ""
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
        text = f"{n} original(s), {size(bytes_)}, were compared with the archive. All of them can be restored exactly.\n\n" + (f"This folder with everything in it:\n{self.top}" if self.top else "\n".join(go[:6]) + (f"\n... and {len(go) - 6} more" if len(go) > 6 else ""))
        text += (f"\n\n{len(stay)} file(s) stay: {why}" if stay else "") + f"\n\nMove them to the {system.BIN}? " + (f"After that, they are in the archive and in its second copy, which was read back and is identical:\n{self.made}\n{self.second_there}" if self.second_there else f"After that, the archive is your only copy, unless you have a backup:\n{self.made}") + f"\n\nYou gain the space when you empty the {system.BIN}."
        if style.ask(self, TITLE, text, [f"Move to the {system.BIN}"]) != 0:
            self.status.set(f"Your originals stay where they are.\n{self.made}")
            return
        now = self.as_now()
        changed = {p for p in now.keys() | before.keys() if now.get(p, 0) != before.get(p, 0)}
        if long(self.made) in changed or self.second_there and long(self.second_there) in changed or self.top and changed:
            self.status.set("Your originals stay where they are: something has changed in the meantime. Try again.")
            return
        go = [p for p in go if long(p) not in changed]
        gone = tools.recycle(go, int(self.wm_frame(), 16))
        left = len(go) - len(gone) + len(changed)
        self.status.set((f"{n if self.top else len(gone)} original(s) are now in the {system.BIN}. You gain the space when you empty it." if gone else "Your originals are still there.")
                        + (f" {left + len(stay)} stayed where they were." if left + len(stay) else "") + f"\nThe archive: {self.made}" + (f"\nIts second copy: {self.second_there}" if self.second_there else ""))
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
        self.status.set("Looking at what is in the folder...")
        self.begin(self.work, top, self.out.get().strip().strip('"'), convert)

    def work(self, top, out, convert):
        files = whole = single = 0
        all, last = [], time.time()
        for folder, _, names in os.walk(long(top)):
            if time.time() - last > .3:
                last = time.time()
                self.say("found", files, whole)
            for f in names:
                if self.halt.is_set():
                    raise Stopped
                try:
                    n = origin(os.path.join(folder, f)) if convert is not False else None
                    all.append((os.path.join(folder, f), os.path.getsize(os.path.join(folder, f)) if n is None else n))
                    whole, files, single = whole + all[-1][1], files + 1, single + (n is not None)
                except OSError:
                    pass  # fka.exe says what is wrong with it
        if single and convert is None:
            return "ask", single
        self.say("whole", files, whole, top, all)
        self.began, self.files, self.whole = time.time(), files, whole
        e = self.run("archive", top, *(["--convert"] if convert else []), *options.pack_choices(self.values), *(["-o", out] if out else []))
        if e[0] == "ok":
            catalogue.note(self.exe, e[5])
        return e

    def on_found(self, files, whole):
        self.status.set(f"Looking at what is in the folder: {files} file(s), {size(whole)} so far...")

    def on_whole(self, files, whole, top="", all=()):
        self.doing = f"{files} file(s), {size(whole)}"
        self.map.begin(top, all)
        self.bar.configure(maximum=max(1, whole))
        self.status.set(self.doing)

    def on_part(self, n, read=0, made=0):
        self.bar.configure(value=n)
        percent = min(99, int(100 * n / max(1, self.whole)))
        if self.comparing:
            self.title(f"{percent}% {self.called}")
            self.status.set(f"{self.comparing}: {percent}%")
            return
        self.title(f"{percent}% {self.called}")
        self.facts.show(f"{len(self.map.ended)} of {self.files}", time.time() - self.began, min(n, self.whole), self.whole, read, made)
        self.map.part = n
        if n or self.map.active:  # before that, it looks for identical files
            self.status.set(f"Working: {percent}%" if n < self.whole else "Everything is packed. Finishing the archive...")

    def on_file(self, what, path):
        self.map.told(what, path)

    def on_repair(self):
        super().on_repair()
        self.map.check(0)

    def on_check(self, n, whole):
        super().on_check(n, whole)
        self.checking = self.checking or time.time()
        self.title(f"Checking: {min(99, 100 * n // whole)}% {self.called}")
        spent = time.time() - self.checking
        self.facts.values["Files"].set(f"{self.files} of {self.files}")
        self.facts.values["Elapsed"].set(small.clock(time.time() - self.began))
        self.facts.values["Time left"].set(f"about {small.clock(spent * (whole - n) / n)}" if n and spent > 2 else "...")
        self.facts.values["Speed"].set(self.facts.speed.text(spent, n) or "...")
        self.map.check(n / whole)

    def poll(self):
        super().poll()
        if self.winfo_exists() and self.busy and not self.comparing and self.map.winfo_ismapped():
            self.map.draw()

    def working(self, on):
        super().working(on)
        if on and not self.comparing:
            self.checking = None
            self.map.begin("", [])
            self.map.pack(fill="x", before=self.stopper.master, pady=(4, 0))
            self.facts.pack(fill="x", before=self.stopper.master, pady=(4, 0))
        elif on:
            pass
        else:
            self.title(self.called)
            self.facts.pack_forget()
            self.map.pack_forget()
        self.after_idle(self.fit)
        if not on and not self.made:
            for b in self.keys[1:]:
                b.configure(state="disabled")

    def on_error(self, text):
        self.comparing = ""
        super().on_error(text)

    def on_stopped(self):
        was, self.comparing = self.comparing, ""
        super().on_stopped()
        if was:
            self.status.set(f"Stopped. Your originals stay where they are.\nThe archive: {self.made}")

    def finished(self):
        """The archive is there."""
        self.working(False)
        self.said = self.status.get()
        if not self.made:
            return
        if self.values["remember"] == "1" and self.values["second"] != self.second_folder():
            self.values["second"] = self.second_folder()
            try:
                options.save(self.values)
            except OSError:
                pass  # it works without
        if self.free.get() == "1" and all(map(tools.has_bin, self.originals())):
            self.free_up()
        elif self.second_folder():
            self.comparing = "Saving the second copy"
            self.working(True)
            self.begin(self.only_copy, self.second_folder())
        elif self.free.get() == "1":
            self.free_up()  # says why not

    def on_end(self, e):
        self.bar.configure(value=0)
        if e[0] == "compared":
            self.compared(*e[1:])
            return
        if e[0] == "second":
            self.copied(*e[1:])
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
            self.status.set(f"Done, and checked: {size(a)} became {size(b)}" + (f" ({100 * b / a:.1f}%)" if a else "") + f".\n{self.made}\nYour folder is still there. Before you delete it, restore the archive once and check the result.")
        elif e[0] == "skip":
            self.made = os.path.join(self.out.get().strip().strip('"') or os.path.dirname(e[1]), os.path.basename(e[1]) + ".fka")
            self.status.set("This archive already exists and contains exactly these files.")
        else:
            self.status.set("Not archived: " + e[2])
        self.finished()

    def show(self):
        if self.made:
            system.show_file(self.made)


class Join(Make):
    """Puts chosen files in one new archive: photos, videos and others, and .fka files as what they were made of."""
    called = "One archive from selected files"

    def __init__(self, root, exe, values, paths, out=""):
        Work.__init__(self, root, self.called, "760x330")
        self.exe, self.values, self.made, self.paths = exe, values, None, paths
        self.single = len([p for p in paths if options.packed(p)])  # .fka files
        self.note("Packs these files into one archive. " + ("Any .fka files among them are stored as their original files, without being packed again. " if self.single else "")
                  + "Every file is restored and compared before the archive is saved, and your files stay where they are." if self.single < len(paths) else
                  "Puts these .fka files into one archive. Each of them is stored as its original file: photo.jpg.fka becomes photo.jpg. Nothing is packed again, so this is quick, and no quality is lost. "
                  "Every file is restored and compared before the archive is saved, and the single .fka files stay where they are.")
        try:
            base = os.path.commonpath([os.path.dirname(p) for p in paths])
        except ValueError:  # on several drives
            base = ""
        name = os.path.basename(base) or "Archive"
        place = out if out and options.soon(lambda: os.path.isdir(out), False) else base or os.path.dirname(paths[0])
        called = [os.path.join(place, name + (f" ({k})" if k > 1 else "") + ".fka") for k in range(1, 9999)]
        self.out = tk.StringVar(self, options.soon(lambda: next(p for p in called if not os.path.exists(p)), called[0]))
        r = self.row()
        ttk.Label(r, text="Archive:", width=9).pack(side="left")
        e = ttk.Entry(r, textvariable=self.out)
        e.access_name = "Name and location of the new archive"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.out)
        ttk.Button(r, text="Choose...", command=self.choose_out).pack(side="left")
        self.ending()
        n, whole = options.soon(lambda: (len([p for p in paths if is_archive(p)]), sum(os.path.getsize(p) for p in paths if os.path.exists(p))), (0, None))
        self.status.set(f"{len(paths)} file(s)" + ("" if whole is None else f", {size(whole)}") + "." + (f" Archives among them are stored unchanged ({n})." if n else ""))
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
            messagebox.showinfo(TITLE, "Choose a name and a location for the archive first.", parent=self)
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
        whole, all = 0, []
        for p in self.paths:
            n = origin(p)
            all.append((p, n if n is not None else os.path.getsize(p) if os.path.exists(p) else 0))
            whole += all[-1][1]
        self.say("whole", len(self.paths), whole, "", all)
        self.began, self.files, self.whole = time.time(), len(self.paths), whole
        name = write(self.paths)
        try:
            e = self.run("join", out, "--files", name, *options.pack_choices(self.values))
        finally:
            options.gone(name)
        if e[0] == "ok":
            catalogue.note(self.exe, e[5])
        return e

    def originals(self):
        return self.paths

    def on_end(self, e):
        self.bar.configure(value=0)
        if e[0] == "compared":
            self.compared(*e[1:])
            return
        if e[0] == "second":
            self.copied(*e[1:])
            return
        if e[0] == "ok":
            self.made = e[5]
            self.bar.configure(value=float(self.bar["maximum"]))
            self.status.set(f"Done, and checked: {len(self.paths)} file(s) in one archive of {size(int(e[3]))}. " + (f"Before, they took up {size(int(e[2]))}" + (f" ({100 * int(e[3]) / int(e[2]):.1f}% is left)." if int(e[2]) else ".") if self.single < len(self.paths) else f"Their originals take up {size(int(e[2]))}.") + f"\n{self.made}\n"
                            f"{'Your files' if self.single < len(self.paths) else 'The single .fka files'} are still there. Before you delete them, open the archive once and check what is in it.")
        else:
            self.status.set("No archive was made: " + e[2])
        self.finished()


class Contents(Work):
    """What is in an archive. All of it or chosen files can be restored, others can come in, and parts can go."""
    def __init__(self, root, exe, values, path, show="", coming=()):
        """`show`: this file is chosen in the list. `coming`: these files are to be added."""
        wide = min(1180, root.winfo_screenwidth() - 40)
        super().__init__(root, os.path.basename(path), f"{wide}x740" if root.winfo_screenheight() > 800 else f"{wide}x620")
        self.exe, self.values, self.path, self.rows, self.first, self.coming = exe, values, path, {}, show, list(coming)
        self.dropped, self.news, self.changing, self.into = queue.Queue(), "", None, ""  # news: said after the list was read again; changing: the work that changes the archive
        self.split = ttk.PanedWindow(self.body, orient="horizontal")
        self.split.pack(fill="both", expand=True)
        left = ttk.Frame(self.split)
        self.split.add(left, weight=4)
        self.tree = self.table(left, (("Size", 90), ("In the archive", 110), ("Size left", 80)), ("Name", 360 if wide > 1100 else 230), height=6)
        self.side = ttk.Frame(self.split, padding=(8, 6, 0, 6))  # the picture of the chosen file
        self.canvas = tk.Canvas(self.side, width=270, height=80, highlightthickness=0, borderwidth=0)
        self.canvas.pack(fill="both", expand=True)
        self.caption = tk.StringVar(self)
        l = ttk.Label(self.side, textvariable=self.caption, justify="left", wraplength=260)
        l.pack(anchor="w", fill="x", pady=(4, 0))
        l.bind("<Configure>", lambda e: l.configure(wraplength=max(120, e.width - 4)))
        self.canvas.access_name = "Picture of the selected file"
        self.canvas.bind("<Configure>", lambda e: self.draw())
        self.canvas.bind("<Double-1>", lambda e: self.at and self.open(self.at))
        self.reader, self.at, self.quiet, self.times = pictures.Reader(exe, path), "", 0, {}
        self.large, self.little, self.shots = collections.OrderedDict(), {}, {}  # path -> its picture; in the list; and as Tk needs it
        self.with_pictures = tk.StringVar(self, values["archive_pictures"])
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
        self.foot(("Restore everything...", self.everything), ("Restore the selected files...", self.some), ("Check", self.check))
        r = self.row()
        for text, action in (("Add files...", self.add_files), ("Add a folder...", self.add_folder), ("Delete the selected files...", self.remove)):
            self.keys.append(ttk.Button(r, text=text, command=action))
            self.keys[-1].pack(side="left", padx=(0, 6))
        ttk.Label(r, text="or drop files here. Drag files out to restore them, or double-click to open them." if dnd.OUT else "or drop files here. Double-click a file to open it." if dnd.there(self) else "Double-click a file to open it.", style="Grey.TLabel").pack(side="left", padx=6)
        ttk.Checkbutton(r, text="Pictures", variable=self.with_pictures, onvalue="1", offvalue="0", command=self.pictures_changed).pack(side="right")
        self.facts = small.Facts(self.body)
        for key in ("<Delete>", "<BackSpace>") if system.MAC else ("<Delete>",):
            self.tree.bind(key, lambda e: self.remove())
        self.dress()
        self.look_pictures()
        self.hwnd = None
        self.watch()
        self.tree.bind("<<TreeviewSelect>>", lambda e: self.told(), add="+")
        self.working(True)
        self.stopper.configure(state="disabled")
        self.status.set("Reading the list...")
        self.wanted = None
        self.begin(self.look)

    def look(self):
        all = catalogue.look(self.exe, self.path)
        return "list", [[*e[:3], e[5]] for e in all], {e[5]: int(e[3]) for e in all}

    # -- pictures: small ones in the list, and a large one of the chosen file
    def dress(self):
        """The list with pictures has higher rows."""
        on = self.with_pictures.get() == "1"
        ttk.Style(self).configure("Pictures.Treeview", rowheight=pictures.SMALL + 4)
        self.tree.configure(style="Pictures.Treeview" if on else "Treeview")
        self.icons = sizes.Icons(self, room=(pictures.SMALL + 6, pictures.SMALL) if on else None)
        there = str(self.side) in map(str, self.split.panes())
        if on and not there:
            self.split.add(self.side, weight=1)
        elif there and not on:
            self.split.forget(self.side)

    def pictures_changed(self):
        self.values["archive_pictures"] = self.with_pictures.get()
        try:
            options.save(self.values)
        except OSError:
            pass
        self.dress()
        self.recolour()

    def look_pictures(self):
        """Asks for the picture of the chosen file, then for those of the rows on the screen, and shows what came."""
        if not self.winfo_exists():
            return
        self.after(60, self.look_pictures)
        for path, large, little in self.reader.results():
            if path not in self.rows:
                continue
            self.little[path] = little
            if little:
                self.small_picture(path)
            self.large[path] = large
            while len(self.large) > 12:  # they need memory
                self.large.popitem(last=False)
            if path == self.at:
                self.draw()
        if self.with_pictures.get() != "1" or self.changing or not self.rows:
            return
        if self.at and self.at not in self.large and self.can(self.at):
            self.reader.ask(self.at)
        for y in range(8, self.tree.winfo_height(), pictures.SMALL + 4):
            if len(self.reader.asked) >= self.reader.MOST - 1:  # one place stays free for the chosen file
                break
            path = self.paths.get(self.tree.identify_row(y))
            if path and path not in self.little and self.can(path):
                self.reader.ask(path)
        self.quiet = 0 if self.reader.asked else self.quiet + 1
        if self.quiet == 50:
            self.reader.stop()

    def can(self, path):
        return self.kinds[path] == "file" and pictures.shown(path, self.sizes[path])

    def small_picture(self, path):
        self.shots[path] = ImageTk.PhotoImage(pictures.flat(self.little[path], style.C["field"], pictures.SMALL), master=self)
        self.tree.item(self.rows[path], image=self.shots[path])

    def choose_picture(self):
        """The file that has the focus in the list is shown."""
        rows = self.tree.selection()
        row = self.tree.focus() if self.tree.focus() in rows else rows[0] if rows else ""
        path = self.paths.get(row, "")
        if path != self.at:
            self.at = path
            self.draw()

    def draw(self):
        c, p = self.canvas, self.at
        c.delete("all")
        c.configure(background=style.C["field"])
        if p and self.kinds.get(p) == "file":
            self.caption.set(f"{p.rpartition(os.sep)[2]}\n{size(self.sizes[p])}, {time.strftime('%Y-%m-%d %H:%M', time.localtime(min(max(0, self.times.get(p, 0)), 32503680000)))}")
        else:
            self.caption.set("")
        wide, high = c.winfo_width(), c.winfo_height()
        image = self.large.get(p)
        if image and wide > 20 and high > 20:
            self.large.move_to_end(p)
            k = min(wide / image.width, high / image.height, 4)
            new = image.resize((max(1, int(image.width * k)), max(1, int(image.height * k))))
            self.photo = ImageTk.PhotoImage(pictures.flat(new, style.C["field"]), master=self)
            c.create_image(wide // 2, high // 2, image=self.photo)
            return
        text = "Select a photo in the list to see it here." if not p or self.kinds.get(p) != "file" else "Loading..." if p not in self.large and self.can(p) else \
            "Videos are not shown here.\nDouble-click to open them." if sizes.kind(p) == 1 else "This file has no picture.\nDouble-click to open it."
        c.create_text(wide // 2, high // 2, text=text, fill=style.C["grey"], width=max(60, wide - 20), justify="center", font="TkDefaultFont")

    def destroy(self):
        self.reader.stop()
        super().destroy()

    def on_error(self, text):
        self.helping = None
        super().on_error(text.removeprefix("ValueError: "))

    def on_stopped(self):
        self.helping = None
        super().on_stopped()

    def fill(self, all):
        opened = {p for p, r in self.rows.items() if self.tree.item(r, "open")}
        self.tree.delete(*self.tree.get_children())
        self.reader.stop()  # the archive may be another one now
        self.rows, self.at = {}, ""
        self.reader = pictures.Reader(self.exe, self.path)
        self.large.clear(), self.little.clear(), self.shots.clear()
        files = [e for e in all if e[0] == "file"]
        self.sums = {e[3]: [int(e[1]), int(e[2]), False] if e[0] == "file" else [0, 0, True] for e in all}
        for _, a, b, path in files:
            while path:
                path = path.rpartition(os.sep)[0]
                if path in self.sums:
                    self.sums[path][0] += int(a)
                    self.sums[path][1] += int(b)
        for kind, a, b, path in all:
            if not path:
                continue
            up, _, name = path.rpartition(os.sep)
            self.rows[path] = self.tree.insert(self.rows.get(up, ""), "end", text=name + (os.sep if kind == "folder" else ""), values=self.words(path),
                                               image=self.icons.of(name, kind == "folder"))
            if path in opened:
                self.tree.item(self.rows[path], open=True)
        self.kinds, self.sizes = {e[3]: e[0] for e in all}, {e[3]: int(e[1]) for e in all}
        self.paths = {r: p for p, r in self.rows.items()}
        self.most = {}
        for p, (a, _, _) in self.sums.items():
            if p:
                up = p.rpartition(os.sep)[0]
                self.most[up] = max(a, self.most.get(up, 0))
        self.arrange()
        self.bars.soon()
        if self.map:
            self.map.show(self.sums)
        self.summary = f"{len(files)} file(s), {size(sum(int(e[1]) for e in files))}. They take up {size(os.path.getsize(self.path))} here."
        if self.news:  # it stays until something else is chosen or done
            self.summary = f"{self.news}\n{self.summary}"
        self.status.set(self.summary)
        self.news = ""
        self.draw()
        if self.first:
            show, self.first = self.first, ""
            self.go_to(show)
        if self.coming:
            coming, self.coming = self.coming, []
            self.after(100, lambda: self.add(coming, ""))

    def recolour(self):
        """The icons and pictures stand on the colour of the list."""
        self.dress()
        on = self.with_pictures.get() == "1"
        for p, r in self.rows.items():
            if on and self.little.get(p):
                self.small_picture(p)
            else:
                self.tree.item(r, image=self.icons.of(p, self.kinds[p] == "folder"))
        self.draw()

    def words(self, path):
        a, b, folder = self.sums[path]
        return ("", "", "") if folder and not a else (size(a), size(b) if b or not a else "twice", sizes.percent(b, a) if a else "")

    def numbers(self, row):
        """For the bars."""
        path = self.paths.get(row)
        return (*self.sums[path][:2], self.most[path.rpartition(os.sep)[0]]) if path else (0, 0, 0)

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
        key = {"": lambda p: 0, "#0": lambda p: p.rpartition(os.sep)[2].lower(), "Size": lambda p: self.sums[p][0], "In the archive": lambda p: self.sums[p][1],
               "Size left": lambda p: self.sums[p][1] / self.sums[p][0] if self.sums[p][0] else -1}[column]
        inside = {}
        for p in self.rows:
            inside.setdefault(p.rpartition(os.sep)[0], []).append(p)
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
        self.choose_picture()
        if self.map:
            self.map.mark(self.paths[r] for r in self.tree.selection())
        if not self.busy and self.rows:
            n = len(self.tree.selection())
            self.status.set(f"{n} selected. A folder includes everything in it." if n else self.summary)

    def ready(self, doing, paths=()):
        """`paths`: only these are restored. The numbers of fka.exe are for the whole archive."""
        self.doing, self.changing = doing, None
        part = sum(self.sums[p][0] for p in paths if not any(p.startswith(q + os.sep) for q in paths)) / max(1, self.sums[""][0]) if paths else 1
        self.bar.configure(value=0, maximum=max(1, options.soon(lambda: os.path.getsize(self.path), 1) * part))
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
            messagebox.showinfo(TITLE, "Select files or folders in the list first.", parent=self)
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
            options.gone(name)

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
        if not dnd.OUT:
            self.status.set(f"Dragging files out of an archive doesn't work on {system.NAME} yet. Use \"Restore the selected files...\".")
            return
        if self.busy:
            self.status.set("Drag again when the current work is finished.")
            return
        paths = tuple(sorted(p for p in paths if not any(p.startswith(q + os.sep) for q in paths)))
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
            self.status.set(f"The files can't be restored to be dragged: {e.strerror}")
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
            name = p.rpartition(os.sep)[2]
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
                    if k == "folder" and any(p == q or p.startswith(q + os.sep) for q in paths):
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
            self.status.set(f"{len(tops)} file(s) or folder(s) handed over, bit for bit identical to the originals.")

    def fetched(self, e):
        then, self.helping = self.helping, None
        self.bar.configure(value=0)
        self.status.set(self.summary if e[0] == "ok" else e[2])
        if e[0] == "ok":
            then()

    # -- opening one file
    PROGRAMS = (".exe", ".com", ".bat", ".cmd", ".ps1", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".hta", ".msi", ".msp", ".scr", ".cpl", ".lnk", ".url", ".reg", ".jar", ".msc", ".pif", ".appref-ms", ".py", ".pyw", ".sh", ".run", ".desktop", ".appimage", ".deb", ".rpm", ".pl")

    def double(self, e):
        row = self.tree.identify_row(e.y)
        if row and self.kinds[self.paths[row]] == "file" and self.tree.identify_region(e.x, e.y) in ("tree", "cell"):
            self.press = None
            self.open(self.paths[row])
            return "break"

    def open(self, path):
        """A temporary copy opens in the program that Windows uses for it."""
        if self.busy:
            self.status.set("Open it again when the current work is finished.")
            return
        name = path.rpartition(os.sep)[2]
        if name.lower().endswith(self.PROGRAMS) and style.ask(self, TITLE, f'"{name}" is a program or can start one. Only open it if you know where it comes from.', ["Open it"]) != 0:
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
            system.open_file(top)
            self.status.set(f"Opened a temporary copy: {top}\nYour changes are only saved in this copy. To keep them, add the file to the archive again.")
        except OSError as e:
            self.status.set(f"{'Windows' if WINDOWS else 'The desktop'} can't open this file: {e.strerror}. It is here: {top}")

    def close(self):
        """Restored copies that Explorer didn't take away are still there. Another program may need them."""
        if self.busy or self.sending:
            super().close()
            return
        there = {f: s for _, files in self.made for f, s in files.items() if os.path.exists(f)}
        left = {f: s for f, s in there.items() if self.same(f, s)}
        if len(there) > len(left):
            new = [f.removeprefix("\\\\?\\") for f in there if f not in left]
            messagebox.showinfo(TITLE, f"Some temporary copies were changed ({len(new)}). The changes are not in the archive, and the copies stay where they are:\n\n" + "\n".join(new[:5]) + ("\n..." if len(new) > 5 else ""), parent=self)
        if left:
            k = style.ask(self, TITLE, f"There are still temporary copies ({len(left)}, {size(sum(s[0] for s in left.values()))}) in\n{os.path.dirname(self.made[0][0])}\n\n"
                          "Keep them if a program is still using them, or if copying isn't finished yet. All of these files are still in the archive in any case.", ["Keep them", "Delete the copies"])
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
                self.status.set("Drop these again when the current work is finished.")
                continue
            x, y = self.winfo_pointerxy()
            self.add(paths, self.folder_of(self.tree.identify_row(y - self.tree.winfo_rooty()) if self.winfo_containing(x, y) is self.tree else ""))
        self.after(150, self.watch)

    def folder_of(self, row):
        """The folder in the archive that this row is, or is in."""
        path = self.paths.get(row, "") if self.rows else ""
        return path if self.kinds.get(path) == "folder" or not path else path.rpartition(os.sep)[0]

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
        return f"The changed archive is written next to this one and checked. Only then does it replace this one, which goes to the {system.BIN}." if tools.has_bin(self.path) else \
            f"The changed archive is written next to this one and checked. Only then does it replace this one. You are asked what to do with the old archive, because this drive has no {system.BIN}."

    def remove(self):
        if self.busy:
            return
        paths = {self.paths[r] for r in self.tree.selection()}
        paths = sorted(p for p in paths if not any(p.startswith(q + os.sep) for q in paths))  # what is in a chosen folder goes with it
        if not paths:
            messagebox.showinfo(TITLE, "Select files or folders in the list first.", parent=self)
            return
        gone = [p for p, k in self.kinds.items() if k == "file" and any(p == q or p.startswith(q + os.sep) for q in paths)]
        names = "\n".join(paths[:6]) + (f"\n... and {len(paths) - 6} more" if len(paths) > 6 else "")
        if style.ask(self, TITLE, f"Delete {len(gone)} file(s), {size(sum(self.sizes[p] for p in gone))}, from this archive?\n\n{names}\n\n{self.promise()}", ["Delete from the archive"]) == 0:
            self.change("remove", "Deleting", paths, "--only-list", [])

    def change(self, mode, doing, names, option, more):
        self.reader.stop()
        self.ready(doing)
        self.changing, self.began, self.whole, self.now, self.kind = mode, time.time(), 1, {}, "changed"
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
            options.gone(name)

    def on_whole(self, files, whole):
        self.count, self.whole = files, max(1, whole)
        self.bar.configure(maximum=self.whole)

    def on_part(self, n, read=0, made=0):
        if not self.changing:
            super().on_part(n)
            return
        self.bar.configure(value=n)
        self.facts.show(f"{self.count} new" if self.count else "-", time.time() - self.began, min(n, self.whole), self.whole, moved=made)
        self.status.set(f"{self.doing}: {min(99, 100 * n // self.whole)}%" + (f"   {next(iter(self.now))}" if self.now else "") if n < self.whole * .995 else "Everything is written. Finishing the changed archive...")

    def on_file(self, what, path):
        """What is being added."""
        if what == "file":
            self.now[os.path.basename(path)] = True
        else:
            self.now.pop(os.path.basename(path), None)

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
            k = style.ask(self, TITLE, f"Some of these files are already in the archive ({e[2]}):\n\n" + e[3].replace("; ", "\n") + ("\n..." if int(e[2]) > 5 else "") + "\n\nThe other files are added in any case.", ["Replace them", "Keep the ones in the archive"])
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
            self.news += f" The old archive is in the {system.BIN}." if tools.recycle([before], int(self.wm_frame(), 16)) else f" The old archive is still there: {before}"
        elif style.ask(self, TITLE, f"The changed archive has been checked and is in place.\n\nThe old archive is {before}. It takes up {size(os.path.getsize(before))}, and this drive has no {system.BIN}.", ["Keep it", "Delete it permanently"]) == 1:
            try:
                os.unlink(before)
            except OSError as x:
                self.news += f" The old archive can't be deleted: {x.strerror}"
        else:
            self.news += f" The old archive is {before}"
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
            self.times = e[2]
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
            self.status.set(f"Restored, bit for bit identical: {self.wanted}" if self.wanted else "Everything in this archive is good.")
        elif e[0] == "mend":
            self.status.set(f"{e[2]} Add this file to the list in Fotarka, then use Tools > Repair damaged .fka files.")
        else:
            self.status.set(e[2])
