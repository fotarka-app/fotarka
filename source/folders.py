"""Whole folders in one .fka: a window that makes such an archive, and one that shows what is in it."""
import os, subprocess, tempfile, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
import options, small, style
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
        self.status.set(f"{self.doing}: {min(99, int(100 * n / whole))}%" if whole > 1 else self.doing)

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
        self.foot(("Make the archive", self.start), ("Show in Explorer", self.show))
        self.keys[0].configure(style="Main.TButton")
        self.facts = small.Facts(self.body)
        self.bind("<Return>", lambda e: e.widget.winfo_class() != "TButton" and self.start())
        self.keys[1].configure(state="disabled")
        self.status.set("Choose a folder." if not folder else "Ready.")
        self.fit()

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

    def start(self):
        top = self.folder.get().strip().strip('"')
        top = top and os.path.abspath(top)  # without a \\ at its end, except for a drive
        if self.busy:
            return
        if not top or not os.path.isdir(top) or not os.path.basename(top):
            messagebox.showinfo(TITLE, "Choose a folder first. A whole drive can't be archived.", parent=self)
            return
        self.made, self.doing = None, "Working"
        self.bar.configure(value=0, maximum=1)
        self.working(True)
        self.status.set("Looking what is in the folder...")
        self.begin(self.work, top, self.out.get().strip().strip('"'))

    def work(self, top, out):
        files = whole = 0
        for folder, _, names in os.walk(long(top)):
            for f in names:
                if self.halt.is_set():
                    raise Stopped
                try:
                    whole, files = whole + os.path.getsize(os.path.join(folder, f)), files + 1
                except OSError:
                    pass  # fka.exe says what is wrong with it
        self.say("whole", files, whole)
        self.began, self.files, self.whole = time.time(), files, whole
        return self.run("archive", top, *options.pack_choices(self.values), *(["-o", out] if out else []))

    def on_whole(self, files, whole):
        self.doing = f"{files} file(s), {size(whole)}"
        self.bar.configure(maximum=max(1, whole))
        self.status.set(self.doing)

    def on_part(self, n, read=0, made=0):
        self.bar.configure(value=n)
        percent = min(99, int(100 * n / max(1, self.whole)))
        self.title(f"{percent}% {TITLE}")
        self.facts.show(str(self.files), time.time() - self.began, min(n, self.whole), self.whole, read, made)
        self.status.set(f"Working: {percent}%" if n < self.whole else "Everything is packed. The finished archive is checked now...")

    def working(self, on):
        super().working(on)
        if on:
            self.facts.pack(fill="x", before=self.stopper.master, pady=(4, 0))
        else:
            self.title(TITLE)
            self.facts.pack_forget()
        self.after_idle(self.fit)
        if not on and not self.made:
            self.keys[1].configure(state="disabled")

    def on_end(self, e):
        self.bar.configure(value=0)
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
        self.working(False)

    def show(self):
        if self.made:
            subprocess.Popen(f'explorer.exe /select,"{os.path.abspath(self.made)}"')


class Contents(Work):
    """What is in an archive. All of it or chosen files can be restored."""
    def __init__(self, root, exe, values, path):
        super().__init__(root, os.path.basename(path), "860x560")
        self.exe, self.values, self.path, self.rows = exe, values, path, {}
        self.tree = self.table(self.body, (("Size", 100), ("In the archive", 110)), ("Name", 520), height=16)
        self.foot(("Restore everything...", self.everything), ("Restore the chosen files...", self.some), ("Check", self.check))
        self.tree.bind("<<TreeviewSelect>>", lambda e: self.told())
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
        super().on_error(text.removeprefix("ValueError: "))

    def fill(self, all):
        files = [e for e in all if e[0] == "file"]
        for kind, a, b, path in all:
            if not path:
                continue
            up, _, name = path.rpartition("\\")
            self.rows[path] = self.tree.insert(self.rows.get(up, ""), "end", text=name + ("\\" if kind == "folder" else ""), values=("", "") if kind == "folder" else (size(int(a)), size(int(b))))
        self.paths = {r: p for p, r in self.rows.items()}
        self.summary = f"{len(files)} file(s), {size(sum(int(e[1]) for e in files))}. They take {size(os.path.getsize(self.path))} here."
        self.status.set(self.summary)

    def told(self):
        if not self.busy and self.rows:
            n = len(self.tree.selection())
            self.status.set(f"{n} chosen. A folder stands for all that is in it." if n else self.summary)

    def ready(self, doing):
        self.doing = doing
        self.bar.configure(value=0, maximum=max(1, os.path.getsize(self.path)))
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
            self.ready("Restoring")
            self.begin(self.pick, paths, d)

    def pick(self, paths, d):
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(p + "\n" for p in paths)
        try:
            return self.run("unpack", self.path, "--only-list", name, "-o", d)
        finally:
            os.unlink(name)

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
        if e[0] == "ok":
            self.bar.configure(value=float(self.bar["maximum"]))
            self.status.set(f"Restored, bit for bit the same: {self.wanted}" if self.wanted else "Everything in this archive is good.")
        elif e[0] == "mend":
            self.status.set(f"{e[2]} Add this file to the list of Fotarka, then Tools, Repair.")
        else:
            self.status.set(e[2])
