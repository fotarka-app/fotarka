"""Fotarka: a window for fka.exe."""
import glob, io, json, os, queue, subprocess, sys, tempfile, threading, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
from PIL import Image, ImageOps, ImageTk
import dnd, jobs, options, plugin, tools, watch

HERE = getattr(sys, "_MEIPASS", os.path.dirname(os.path.abspath(__file__)))
EXE = os.path.join(HERE, "fka.exe")
DRAGGER = os.path.join(HERE, "fotarka-drag.exe")
OPENER = os.path.join(HERE, "fotarka-open.exe")
HIDE = subprocess.CREATE_NO_WINDOW
TITLE = "Fotarka 1.0.0"
PHOTOS = (*options.RAWS, *options.KINDS["take_jpeg"], *options.KINDS["take_other"])
VIDEOS = options.KINDS["take_video"]


def is_video(path):
    return options.plain(path).lower().endswith(VIDEOS)


def size(n):
    return f"{n / 1e9:.2f} GB" if n >= 1e9 else f"{n / 1e6:.1f} MB"


def clock(s):
    s = int(s)
    return f"{s // 3600}:{s // 60 % 60:02}:{s % 60:02}"


def preview(path):
    """A picture of a photo or .fka file, the right way up: the camera's preview for RAW photos."""
    if is_video(path):
        raise ValueError("Videos are not shown here.")
    fd, tmp = tempfile.mkstemp(suffix=".jpg", prefix="fotarka_")
    os.close(fd)
    try:
        r = subprocess.run([EXE, "preview", path, tmp], capture_output=True, encoding="utf-8", errors="replace", creationflags=HIDE)
        if r.returncode:
            raise ValueError(r.stderr.strip() or "This photo can't be shown.")
        with open(tmp, "rb") as f:
            data = f.read()
        try:
            image = ImageOps.exif_transpose(Image.open(io.BytesIO(data)))
            image.load()
            if image.mode.startswith("I"):  # 16 bits of grey
                image = image.convert("I").point(lambda v: v / 256).convert("L")
            return image if image.mode in ("L", "RGB", "RGBA") else image.convert("RGBA" if "transparency" in image.info or image.mode in ("LA", "PA") else "RGB")
        except Exception:  # a damaged picture can raise nearly anything
            raise ValueError("This picture can't be shown here. Compressing and restoring still work.") from None
    finally:
        os.unlink(tmp)


def tools_alive(pid):
    """Is this one of our windows that is still open?"""
    import ctypes
    k = ctypes.windll.kernel32
    k.OpenProcess.restype = ctypes.c_void_p
    h = k.OpenProcess(0x1000, False, pid)
    if not h:
        return False
    b, n, code = ctypes.create_unicode_buffer(1024), ctypes.c_uint(1024), ctypes.c_uint(0)
    k.QueryFullProcessImageNameW(ctypes.c_void_p(h), 0, b, ctypes.byref(n))
    k.GetExitCodeProcess(ctypes.c_void_p(h), ctypes.byref(code))
    k.CloseHandle(ctypes.c_void_p(h))
    return code.value == 259 and os.path.basename(b.value).lower() in ("fotarka.exe", "python.exe", "pythonw.exe")


class App:
    def __init__(self, root):
        self.root, self.proc, self.closing = root, None, False
        self.tops, self.places = {}, set()  # imported folders by their name in the output, and all output paths
        self.items = {}   # path -> (row, path inside the output folder, size)
        self.events, self.dropped = queue.Queue(), queue.Queue()
        self.set = options.load(OPENER)
        self.side, self.pictures, self.making, self.saving = 0, {}, False, None
        self.press, self.dragging, self.restored, self.helper = None, False, {}, None  # dragging files out of the list
        self.mend, self.matches, self.paused, self.unfinished = [], [], False, os.path.join(options.FOLDER, f"job_{os.getpid()}.json")
        root.title(TITLE)
        root.iconbitmap(default=os.path.join(HERE, "app.ico"))
        root.protocol("WM_DELETE_WINDOW", self.close)
        bar = ttk.Frame(root, padding=8)
        bar.pack(fill="x")
        self.buttons = []
        for text, action in (("Add files...", self.add_files), ("Add folder...", self.add_folder), ("Clear list", self.clear)):
            self.buttons.append(ttk.Button(bar, text=text, command=action))
            self.buttons[-1].pack(side="left", padx=(0, 6))
        self.stop_button = ttk.Button(bar, text="Stop", command=self.stop, state="disabled")
        self.stop_button.pack(side="right")
        self.pause_button = ttk.Button(bar, text="Pause", command=self.pause, state="disabled")
        self.pause_button.pack(side="right", padx=(0, 6))
        more = ttk.Menubutton(bar, text="Tools")
        menu = tk.Menu(more, tearoff=False)
        for item in (("Free up space: remove packed originals...", lambda: self.start("compare")), ("Cache manager...", lambda: tools.Cache(root, EXE)), None,
                             ("Estimate the savings...", self.estimate), ("Statistics...", lambda: tools.Statistics(root)), None,
                             ("Repair damaged .fka files", lambda: self.start("repair")), ("Add repair data to older files", lambda: self.start("protect")), ("Rename .arwz files to .fka...", self.rename), None,
                             ("Schedule and watched folders...", lambda: tools.Schedule(root, self.set)), ("Lightroom plug-in...", lambda: tools.Lightroom(root, HERE, jobs.command()[0]))):
            menu.add_separator() if item is None else menu.add_command(label=item[0], command=item[1])
        more.configure(menu=menu)
        more.pack(side="left", padx=(8, 0))
        self.menu = menu
        ttk.Button(bar, text="Watch prediction", command=self.watch).pack(side="left", padx=(8, 0))
        self.watcher = None
        for text, mode in (("Check integrity", "check"), ("Restore", "unpack"), ("Compress", "pack")):
            self.buttons.append(ttk.Button(bar, text=text, command=lambda m=mode: self.start(m)))
            self.buttons[-1].pack(side="right", padx=(0, 6))
        row = ttk.Frame(root, padding=(8, 0, 8, 6))
        row.pack(fill="x")
        ttk.Label(row, text="Save in:").pack(side="left")
        self.folder = tk.StringVar(value=self.set["out"] if self.set["remember"] == "1" else "")
        ttk.Entry(row, textvariable=self.folder).pack(side="left", fill="x", expand=True, padx=6)
        ttk.Button(row, text="Choose...", command=self.choose).pack(side="left")
        ttk.Label(row, text="(empty = next to each file)", foreground="#666").pack(side="left", padx=6)
        row = ttk.Frame(root, padding=(8, 0, 8, 6))
        row.pack(fill="x")
        ttk.Button(row, text="Options...", command=self.show_options).pack(side="left", padx=(0, 14))
        ttk.Label(row, text="When you open a .fka:").pack(side="left")
        self.quick, self.prepare = tk.StringVar(), tk.StringVar()
        for text, var in (("Quick preview instead of RAW", self.quick), ("Prepare the next photos", self.prepare)):
            ttk.Checkbutton(row, text=text, variable=var, onvalue="1", offvalue="0", command=self.switch).pack(side="left", padx=8)
        row = ttk.Frame(root, padding=(8, 0, 8, 6))
        row.pack(fill="x")
        self.threads = options.Threads(row, "Processor threads:", self.set["threads"], self.change_threads, 260)
        self.threads.pack(side="left")
        ttk.Label(row, text="(can be changed while it works)", foreground="#666").pack(side="left")
        middle = ttk.Frame(root, padding=(8, 0))
        middle.pack(fill="both", expand=True)
        self.tree = ttk.Treeview(middle, columns=("before", "after", "ratio", "state"), selectmode="extended")
        for c, text, w in (("#0", "File", 380), ("before", "Before", 80), ("after", "After", 80), ("ratio", "Size left", 70), ("state", "Result", 250)):
            self.tree.heading(c, text=text, anchor="w")
            self.tree.column(c, width=w, stretch=c in ("#0", "state"))
        scroll = ttk.Scrollbar(middle, command=self.tree.yview)
        self.tree.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right", fill="y")
        self.tree.pack(fill="both", expand=True)
        self.tree.tag_configure("bad", foreground="#b00020")
        self.tree.tag_configure("good", foreground="#14703a")
        self.tree.bind("<ButtonPress-1>", self.pressed)
        self.tree.bind("<B1-Motion>", self.moved)
        self.tree.bind("<ButtonRelease-1>", self.released)
        self.tree.bind("<Double-1>", lambda e: self.view(self.tree.identify_row(e.y)))
        self.tree.bind("<Return>", lambda e: self.view(self.tree.focus()))
        self.tree.bind("<Delete>", self.remove)
        bottom = ttk.Frame(root, padding=8)
        bottom.pack(fill="x")
        root.update_idletasks()  # all buttons must fit, whatever the scale of the screen
        wide = bar.winfo_reqwidth()
        root.geometry(f"{max(980, wide + 20)}x580")
        root.minsize(wide, 400)
        self.bar = ttk.Progressbar(bottom)
        self.bar.pack(fill="x")
        self.status = tk.StringVar(value="Drop photos, videos, .fka files or folders here. Double-click one to view it, or drag it to another program. Originals stay as they are.")
        ttk.Label(bottom, textvariable=self.status).pack(anchor="w", pady=(4, 0))
        self.options_changed()
        dnd.accept_files(root, self.dropped.put)
        options.drag_helper(self.set, OPENER)
        self.poll()

    # -- list
    def add(self, paths):
        if self.proc:
            self.status.set("Wait until the current work is done, then add more.")
            return
        others, wanted = 0, options.kinds(self.set)
        for p in paths:
            p = os.path.abspath(p)
            if os.path.isdir(p):
                top = self.top_name(p)
                for folder, dirs, files in os.walk(p):
                    dirs[:] = sorted(d for d in dirs if d.lower() not in options.CACHE_NAMES)  # restored copies
                    for f in sorted(files):
                        others += not f.lower().endswith(wanted) or options.is_text(os.path.join(folder, f)) or not self.add_one(os.path.join(folder, f), os.path.join(top, os.path.relpath(os.path.join(folder, f), p)))
            else:
                self.add_one(p, os.path.basename(p))
        self.status.set(f"{len(self.items)} file(s), {size(sum(i[2] for i in self.items.values()))}"
                        + (f".  {others} other file(s) in these folders are left out (see Options, Compressing)." if others else ""))

    def top_name(self, folder):
        """The imported folder keeps its name in the output. Two different folders of the same name stay apart."""
        name = os.path.basename(folder) or folder[:1]  # D:\ becomes D
        k, unique = 1, name
        while self.tops.get(unique.lower(), folder.lower()) != folder.lower():
            k += 1
            unique = f"{name} ({k})"
        self.tops[unique.lower()] = folder.lower()
        return unique

    def add_one(self, p, place):
        """`place` is the path inside the output folder. False if it is another kind of file."""
        if not p.lower().endswith((*PHOTOS, *VIDEOS, *options.PACKED)) or options.is_text(p):
            return False
        if p not in self.items:
            folder, name = os.path.split(place)
            k = 1
            while place.lower() in self.places:  # photos of the same name from different folders, added one by one
                k += 1
                place = os.path.join(folder, f"{os.path.basename(os.path.dirname(p)) or 'photos'}{f' ({k - 1})' if k > 2 else ''}", name)
            n = os.path.getsize(p)
            row = self.tree.insert("", "end", text=place, values=(size(n), "", "", ""))
            self.items[p] = (row, place, n)
            self.places.add(place.lower())
        return True

    def put(self, p, place):
        """A file of work that was not finished: its place is known."""
        if p not in self.items and os.path.isfile(p):
            n = os.path.getsize(p)
            self.items[p] = (self.tree.insert("", "end", text=place, values=(size(n), "", "", "")), place, n)
            self.places.add(place.lower())

    def rename(self):
        """Old packed files get the new ending. Nothing inside of them changes."""
        old = [p for p in self.items if p.lower().endswith(".arwz")]
        if self.proc or not old:
            messagebox.showinfo(TITLE, "Wait until the current work is done." if self.proc else "Add some .arwz files or their folders first.")
            return
        if not messagebox.askyesno(TITLE, f"Rename {len(old)} .arwz file(s) to .fka?\n\nOnly the names change. Fotarka opens both, so this is not needed. ARW Packer (0.13 and before) doesn't see files that end in .fka."):
            return
        done, failed = tools.rename(old)
        for p, new in done.items():
            row, place, n = self.items.pop(p)
            self.places.discard(place.lower())
            place = options.plain(place) + ".fka"
            self.places.add(place.lower())
            self.items[new] = (row, place, n)
            self.restored.pop(p, None)
            self.tree.item(row, text=place)
        self.status.set(f"{len(done)} file(s) renamed." + (f" {len(failed)} kept their name: {failed[0]}" if failed else ""))

    def estimate(self):
        todo = [p for p in self.items if not options.packed(p)]
        if self.proc or not todo:
            messagebox.showinfo(TITLE, "Wait until the current work is done." if self.proc else "Add some photos or videos first.")
        else:
            tools.Estimate(self.root, EXE, todo, str(options.count(self.set["threads"])))

    def add_files(self):
        self.add(filedialog.askopenfilenames(filetypes=[("Photos and videos", " ".join("*" + e for e in (*PHOTOS, *VIDEOS, *options.PACKED)))]))

    def add_folder(self):
        if d := filedialog.askdirectory():
            self.add([d])

    def choose(self):
        if d := filedialog.askdirectory():
            self.folder.set(os.path.normpath(d))

    def clear(self):
        self.tree.delete(*self.tree.get_children())
        for old in (self.items, self.pictures, self.tops, self.places):
            old.clear()

    def remove(self, _):
        if not self.proc:
            rows = set(self.tree.selection())
            self.items = {p: i for p, i in self.items.items() if i[0] not in rows}
            self.places = {i[1].lower() for i in self.items.values()}
            self.tree.delete(*rows)

    # -- options
    def show_options(self):
        options.Options(self.root, self.set, OPENER, self.options_changed)

    def change_threads(self, value):
        self.set["threads"] = value
        self.tell(f"threads {options.count(value)}")
        if self.saving:
            self.root.after_cancel(self.saving)
        self.saving = self.root.after(600, self.keep)  # not at every step of the slider

    def tell(self, text):
        """Sends a wish to the program that is working."""
        if self.proc and not self.proc.stdin.closed:
            try:
                self.proc.stdin.write(text + "\n")
                self.proc.stdin.flush()
            except OSError:
                pass

    # -- prediction view
    def watch(self):
        """Shows the files in progress, or else the chosen one."""
        if not self.watcher or not self.watcher.winfo_exists():
            self.watcher = watch.Watch(self.root, EXE, lambda: options.count(self.set["threads"]))
            self.watcher.bind("<Destroy>", lambda e: e.widget is self.watcher and self.tell("watch off"))
        if self.proc:
            self.watcher.live()
            self.tell(f"watch {self.watcher.next}")
        else:
            rows = self.tree.selection() or self.tree.get_children()[:1]
            path = next((p for p, i in self.items.items() if rows and i[0] == rows[0]), None)
            if path:
                self.watcher.photo(path)
            else:
                self.watcher.destroy()
                messagebox.showinfo(TITLE, "Add a photo or video first, and select it in the list.")

    def options_changed(self):
        self.threads.set(self.set["threads"])
        self.tell(f"threads {options.count(self.set['threads'])}")
        self.quick.set(self.set["quick"])
        self.prepare.set("1" if int(self.set["ahead"]) + int(self.set["behind"]) else "0")
        side = int(self.set["list_size"])
        ttk.Style(self.root).configure("Treeview", rowheight=max(20, side + 4))
        self.tree.column("#0", width=380 + side)
        if side != self.side:
            self.side, self.pictures = side, {}
            for row in self.tree.get_children():
                self.tree.item(row, image="")

    def switch(self):
        """The two switches on the main window."""
        self.set["quick"] = self.quick.get()
        if self.prepare.get() == "0":
            self.set["ahead"] = self.set["behind"] = "0"
        elif self.set["ahead"] == self.set["behind"] == "0":
            self.set["ahead"] = "1"
        self.keep()

    def keep(self):
        try:
            options.save(self.set)
        except OSError as e:
            self.status.set(f"The options can't be saved: {e}")

    # -- thumbnails in the list
    def visible(self):
        """Asks for the pictures of the rows on the screen; they are made one at a time in the background."""
        if self.side and not self.making:
            for y in range(24, self.tree.winfo_height(), self.side + 4):
                row = self.tree.identify_row(y)
                if row and row not in self.pictures:
                    self.pictures[row], self.making = None, True
                    path = next(p for p, i in self.items.items() if i[0] == row)
                    threading.Thread(target=self.make, args=(row, path, self.side), daemon=True).start()
                    break

    def make(self, row, path, side):
        try:
            image = preview(path)
            image.thumbnail((side, side))
        except (OSError, ValueError):
            image = None
        self.events.put(["picture", row, side, image])

    # -- work
    def start(self, mode, only=None):
        if self.proc:
            return
        self.mend, self.matches, self.paused = ([], [], False)
        photos = mode in ("pack", "compare")
        todo = {p: i for p, i in self.items.items() if options.packed(p) != photos and (only is None or p in only)}
        if not todo:
            messagebox.showinfo(TITLE, "Add some photos or videos first." if photos else "Add some .fka files first.")
            return
        folder = self.folder.get().strip()
        fd, self.list = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(f"{p}\t{i[1]}\n" for p, i in todo.items())
        args = [EXE, mode, "--lines", "--list", self.list] + (["-o", os.path.abspath(folder)] if folder else [])
        if mode == "compare":  # drives without a Recycle Bin need no test: their originals stay
            args.append("--bin")
            self.states = tools.states(todo)
        args += [a for a in options.pack_arguments(self.set) if a != "--no-repair" or mode == "pack"]
        if self.set["remember"] == "1" and self.set["out"] != folder:
            self.set["out"] = folder
            self.keep()
        try:
            self.proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                         encoding="utf-8", errors="replace", creationflags=HIDE)
        except OSError as e:
            os.unlink(self.list)
            messagebox.showerror(TITLE, f"fka.exe can't be started: {e}")
            return
        if mode in ("pack", "unpack"):  # to go on after the program or the computer was closed
            try:
                os.makedirs(options.FOLDER, exist_ok=True)
                with open(self.unfinished, "w", encoding="utf-8") as f:
                    json.dump(dict(mode=mode, folder=os.path.abspath(folder) if folder else "", files=[(p, i[1]) for p, i in todo.items()]), f)
            except OSError:
                pass
        for p, i in todo.items():
            self.tree.item(i[0], values=(size(i[2]), "", "", "waiting"), tags=())
        self.mode, self.began, self.total = mode, time.time(), sum(i[2] for i in todo.values())
        self.done = self.before = self.after = self.bad = self.good = self.skipped = self.kept = 0
        self.parts = {}  # large files in progress: bytes done
        self.count, self.rest, self.since = len(todo), 0, None  # time spent in pauses
        self.bar.configure(maximum=self.total, value=0)
        self.enable(False)
        threading.Thread(target=self.read, args=(self.proc,), daemon=True).start()
        if self.set["watch"] == "1" or self.watcher and self.watcher.winfo_exists():
            self.watch()

    def read(self, proc):
        for line in proc.stdout:
            self.events.put(line.rstrip("\n").split("\t"))
        self.events.put(["finished", proc.wait()])

    def enable(self, on):
        for b in self.buttons:
            b.configure(state="normal" if on else "disabled")
        self.stop_button.configure(state="disabled" if on else "normal")
        self.pause_button.configure(state="disabled" if on else "normal", text="Pause")
        for k in range(self.menu.index("end") + 1):
            if self.menu.type(k) == "command" and self.menu.entrycget(k, "label").split()[0] in ("Free", "Estimate", "Repair", "Add", "Rename"):
                self.menu.entryconfigure(k, state="normal" if on else "disabled")

    def pause(self):
        """Keeps everything as it is. Closing the program now is fine too: it goes on next time."""
        self.paused = not self.paused
        self.tell("pause" if self.paused else "resume")
        self.pause_button.configure(text="Continue" if self.paused else "Pause")
        if self.paused:
            self.since = time.time()
            self.status.set("Paused. What was begun may take a moment to stop.")
        else:
            self.rest += time.time() - self.since
            self.since = None

    def forget(self):
        try:
            os.unlink(self.unfinished)
        except OSError:
            pass

    def unfinished_work(self):
        """Work of a window that was closed before it was done."""
        for name in glob.glob(os.path.join(glob.escape(options.FOLDER), "job_*.json")):
            pid = os.path.basename(name)[4:-5]
            if not pid.isdigit() or tools_alive(int(pid)):
                continue
            try:
                with open(name, encoding="utf-8") as f:
                    job = json.load(f)
                os.unlink(name)
            except (OSError, ValueError):
                continue
            done = lambda p: options.found(p) if job["mode"] == "pack" else os.path.exists(options.plain(p))
            left = [(p, place) for p, place in job["files"] if os.path.isfile(p) and not done(os.path.join(job["folder"], place) if job["folder"] else p)]
            if left and messagebox.askyesno(TITLE, f"{'Compressing' if job['mode'] == 'pack' else 'Restoring'} was not finished last time: {len(left)} of {len(job['files'])} file(s) are left.\n\nContinue now?"):
                self.folder.set(job["folder"])
                for p, place in left:
                    self.put(p, place)
                self.start(job["mode"], {p for p, _ in left})
                return

    def stop(self):
        if self.proc and self.proc.stdin and not self.proc.stdin.closed:
            if not self.closing:
                self.forget()  # stopped on purpose
            self.pause_button.configure(state="disabled")
            self.proc.stdin.close()   # the program stops after the photos it is working on; a large file stops at once
            self.stop_button.configure(state="disabled")
            self.status.set("Stopping after the current photos...")

    def poll(self):
        while not self.dropped.empty():
            paths = self.dropped.get()
            if not self.dragging:  # not our own files
                self.add(paths)
        while not self.events.empty():
            self.handle(self.events.get())
            if self.closing and not self.proc:
                return  # the window is gone
        if self.proc and not self.closing and not self.paused and str(self.stop_button["state"]) == "normal":
            self.progress()
        self.visible()
        self.root.after(150, self.poll)

    def progress(self):
        spent = time.time() - self.began - self.rest
        text = f"{self.good + self.bad + self.skipped + self.kept} of {self.count} files   elapsed {clock(spent)}"
        done = self.done + sum(self.parts.values())
        self.bar.configure(value=done)
        if done:
            text += f"   about {clock(spent * (self.total - done) / done)} left"
            if self.mode == "pack" and self.before:
                text += f"   {size(self.before)} -> {size(self.after)} ({100 * self.after / self.before:.1f}%)"
        self.status.set(text)

    def handle(self, e):
        if e[0] == "picture":
            _, row, side, image = e
            self.making = False
            if image and side == self.side and self.tree.exists(row):
                self.pictures[row] = ImageTk.PhotoImage(image)
                self.tree.item(row, image=self.pictures[row])
        elif e[0] == "part" and e[1] in self.items:
            row, _, n = self.items[e[1]]
            self.parts[e[1]] = min(int(e[2]), n)
            self.tree.set(row, "state", f"{100 * self.parts[e[1]] // max(n, 1)}%")
        elif e[0] == "healed":
            self.tree.set(self.items[e[1]][0], "state", "damaged, but put right") if e[1] in self.items else None
        elif e[0] in ("ok", "fail", "skip", "keep", "mend") and e[1] in self.items:
            row, _, n = self.items[e[1]]
            self.parts.pop(e[1], None)
            self.done += n
            self.bar.configure(value=self.done)
            if e[0] == "ok":
                a, b = int(e[2]), int(e[3])
                self.good, self.before, self.after = self.good + 1, self.before + a, self.after + b
                word = {"pack": "Compressed, checked", "unpack": "Restored exactly", "check": "OK, restores exactly", "repair": f"Repaired completely, {b} places",
                        "protect": "Repair data added", "compare": "Packed, restores exactly"}[self.mode]
                if self.mode == "compare":
                    self.matches.append((e[1], a, b, self.states.get(e[1])))
                self.tree.item(row, values=(size(a), size(b) if self.mode not in ("check", "repair") else "", f"{100 * b / a:.1f}%" if self.mode in ("pack", "compare") else "",
                                            f"{word} ({e[4]} s)"), tags=("good",))
            elif e[0] == "skip":
                self.skipped += 1
                self.tree.item(row, values=(size(n), "", "", {"repair": "not damaged", "protect": "has repair data already"}.get(self.mode, "already done")), tags=())
            elif e[0] == "keep":
                self.kept += 1
                self.tree.item(row, values=(size(n), "", "", "left as it is: " + ("can't be made smaller" if self.mode == "pack" else e[2])), tags=())
            else:
                self.bad += 1
                if e[0] == "mend":
                    self.mend.append(e[1])
                self.tree.item(row, values=(size(n), "", "", e[2]), tags=("bad",))
            self.tree.see(row)
        elif e[0] == "drag":
            self.drag_ready(*e[1:])
        elif e[0] == "finished":
            self.proc = None
            try:
                os.unlink(self.list)
            except OSError:
                pass
            if self.closing:
                self.root.destroy()  # what is left stays noted for next time
                return
            self.forget()
            self.enable(True)
            left = self.count - self.good - self.bad - self.skipped - self.kept
            for p, (row, _, n) in self.items.items():
                if self.tree.set(row, "state") == "waiting" or p in self.parts:
                    self.tree.set(row, "state", "not done")
            self.parts = {}
            text = f"Done: {self.good} OK, {self.bad} failed" + (f", {self.skipped} already done" if self.skipped else "") + (f", {self.kept} left as they are" if self.kept else "") + (f", {left} not done" if left else "")
            if self.mode == "pack" and self.before:
                text += f".  {size(self.before)} -> {size(self.after)} ({100 * self.after / self.before:.1f}%), saved {size(self.before - self.after)}"
            self.status.set(text + f"  in {clock(time.time() - self.began - self.rest)}")
            self.root.after(50, self.finished)

    def finished(self):
        """What may follow on the work that was just done."""
        if self.mode == "compare":
            matches, self.matches = self.matches, []
            gone = tools.free_space(self, matches, self.bad)
            for p in gone:
                self.tree.item(self.items.pop(p)[0], values=("", "", "", "original in the Recycle Bin"), tags=())
            if gone:
                self.status.set(f"{len(gone)} original(s), {size(sum(m[1] for m in matches if m[0] in gone))}, are in the Recycle Bin.")
        elif self.mode == "check" and self.mend:
            mend, self.mend = set(self.mend), []
            if messagebox.askyesno(TITLE, f"{len(mend)} damaged file(s) can be repaired completely with their repair data.\n\nRepair them now?"):
                self.start("repair", mend)
        elif self.mode == "pack" and self.set["offer_free"] == "1" and self.good + self.skipped and not self.ended_early():
            self.start("compare")

    def ended_early(self):
        return self.count > self.good + self.bad + self.skipped + self.kept

    def close(self):
        if self.helper:
            self.helper.stdin.close()
        if not self.proc:
            self.root.destroy()
        elif not self.closing and messagebox.askyesno(TITLE, "Stop after the current photos and close?\n\nThe program can go on with the rest next time."):
            self.closing = True
            self.stop()

    # -- dragging files to other programs
    def pressed(self, e):
        row = self.tree.identify_row(e.y)
        self.press = (e.x, e.y, row) if row and self.tree.identify_region(e.x, e.y) in ("tree", "cell") else None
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
        rows = self.tree.selection() if row in self.tree.selection() else (row,)
        self.drag([p for p, i in self.items.items() if i[0] in rows])
        return "break"

    def drag(self, paths):
        """Drags files out of the window. Other programs can't read .fka, so these are restored first."""
        if self.helper:
            self.status.set("Files are still being restored for dragging.")
            return
        todo = [p for p in paths if options.packed(p) and not self.there(p)]
        if not todo:
            self.drag_now(paths)
            return
        fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(f"{p}\t{self.items[p][1]}\n" for p in todo)
        args = [EXE, "cache", "--lines", "--list", name, "--cache", options.cache(self.set), "--threads", str(options.count(self.set["threads"]))]
        try:
            self.helper = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8", errors="replace", creationflags=HIDE)
        except OSError as e:
            os.unlink(name)
            self.status.set(f"fka.exe can't be started: {e}")
            return
        total = sum(self.items[p][2] for p in todo)
        self.status.set(f"Restoring {len(todo)} file(s), {size(total)}, for the other program. Keep the mouse button down, or drag again when they are ready.")
        threading.Thread(target=self.restore, args=(self.helper, name, paths), daemon=True).start()

    def restore(self, proc, name, paths):
        bad = []
        for line in proc.stdout:
            e = line.rstrip("\n").split("\t")
            if e[0] == "fail":
                bad.append(e[2])
            elif e[0] in ("ok", "skip"):  # skip: it was there already
                self.events.put(["drag", "one", e[1], os.path.normpath(e[5 if e[0] == "ok" else 2])])
        proc.wait()
        os.unlink(name)
        self.events.put(["drag", "end", paths, bad])

    def drag_ready(self, what, value, more):
        if what == "one":
            if os.path.exists(more):
                self.restored[value] = (more, os.stat(more).st_size, os.stat(more).st_mtime)
            return
        self.helper = None
        paths = [p for p in value if p in self.items]
        if more:
            self.status.set(f"{len(more)} file(s) can't be dragged: {more[0]}")
        elif paths and dnd.held():
            self.drag_now(paths)
        else:
            self.status.set("The files are ready: drag them now.")

    def there(self, path):
        """The restored copy of a .fka file, if it is still the one we made."""
        out = self.restored.get(path)
        try:
            return out[0] if out and (os.stat(out[0]).st_size, os.stat(out[0]).st_mtime) == out[1:] else None
        except OSError:
            return None

    def drag_now(self, paths):
        files = [self.there(p) if options.packed(p) else p for p in paths]
        if not all(f and os.path.exists(f) for f in files):
            self.status.set("These files are not there any more.")
            return
        self.dragging = True
        try:
            taken = dnd.drag_files(self.root, files)
        finally:
            # A drop on our own window arrives a little later.
            self.root.after(500, lambda: setattr(self, "dragging", False))
        if taken:
            self.status.set(f"{len(files)} file(s) handed over." + (f" The restored files stay in {os.path.dirname(files[0])}" if options.packed(paths[0]) else ""))

    # -- viewer
    def view(self, row):
        path = next((p for p, i in self.items.items() if i[0] == row), None)
        if path and is_video(path):
            try:
                subprocess.Popen([OPENER, path]) if options.packed(path) else os.startfile(path)
            except OSError as e:
                messagebox.showerror(TITLE, f"This video can't be opened: {e}")
        elif path:
            Viewer(self.root, [p for p in self.items if not is_video(p)], path)


class Viewer(tk.Toplevel):
    """Shows the camera's preview picture. Left and Right change the photo."""
    def __init__(self, root, paths, path):
        super().__init__(root, background="#111")
        self.paths, self.at, self.image = paths, paths.index(path), None
        self.geometry("1100x760")
        self.label = tk.Label(self, background="#111", foreground="#ccc")
        self.label.pack(fill="both", expand=True)
        self.bind("<Left>", lambda e: self.move(-1))
        self.bind("<Right>", lambda e: self.move(1))
        self.bind("<Escape>", lambda e: self.destroy())
        self.label.bind("<Configure>", lambda e: self.draw())
        self.focus_set()
        self.load()

    def move(self, step):
        self.at = (self.at + step) % len(self.paths)
        self.load()

    def load(self):
        path = self.paths[self.at]
        self.title(f"{os.path.basename(path)}  ({self.at + 1} of {len(self.paths)})")
        try:
            self.image = preview(path)
        except (OSError, ValueError) as e:
            self.image = None
            self.label.configure(image="", text=str(e))
        self.draw()

    def draw(self):
        w, h = self.label.winfo_width(), self.label.winfo_height()
        if self.image and w > 10 and h > 10:
            k = min(w / self.image.width, h / self.image.height)
            self.photo = ImageTk.PhotoImage(self.image.resize((max(1, int(self.image.width * k)), max(1, int(self.image.height * k)))))
            self.label.configure(image=self.photo, text="")


def job(ident):
    """Work that Windows started. A window opens only when something is wrong."""
    r = jobs.run(EXE, ident)
    if r and r[1] and not os.environ.get("FOTARKA_SETTINGS"):
        root = tk.Tk()
        root.withdraw()
        root.iconbitmap(default=os.path.join(HERE, "app.ico"))
        root.attributes("-topmost", True)
        more = f"\n... and {len(r[1]) - 6} more" if len(r[1]) > 6 else ""
        if messagebox.askyesno("Fotarka: planned work", f"Result: {r[0]}\n\n" + "\n".join(r[1][:6]) + more + "\n\nOpen the full report?", icon="warning", parent=root):
            os.startfile(r[2])


def begin(args):
    """--do MODE --list FILE: from the right-click menu. Otherwise files and folders to add."""
    jobs.take_over()
    root = tk.Tk()
    app = App(root)
    if args[:1] == ["--do"] and len(args) >= 4:
        try:
            with open(args[3], encoding="utf-8") as f:
                paths = list(dict.fromkeys(f.read().splitlines()))
            os.unlink(args[3])
        except OSError:
            paths = []
        app.add([p for p in paths if os.path.exists(p)])
        root.after(200, lambda: app.start(args[1]))
    elif args:
        app.add(args)
    else:
        root.after(300, app.unfinished_work)
    root.mainloop()


if __name__ == "__main__":
    if sys.argv[1:2] == ["--job"] and len(sys.argv) > 2:
        job(sys.argv[2])
    elif sys.argv[1:2] == ["--lightroom"] and len(sys.argv) > 4:
        plugin.main(EXE, os.path.join(HERE, "app.ico"), sys.argv[2:5])
    elif sys.argv[1:2] == ["--goodbye"]:  # the uninstaller
        jobs.remove_tasks()
        tools.plugin_remove(sys.executable)
    else:
        begin(sys.argv[1:])
