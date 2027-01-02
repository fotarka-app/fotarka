"""Fotarka: a window for fka.exe."""
import ctypes, glob, json, os, queue, re, subprocess, sys, tempfile, threading, time, tkinter as tk, traceback
from tkinter import filedialog, messagebox, ttk
from PIL import Image, ImageTk
import access, backup, first, folders, jobs, options, pictures, plugin, progress, receive, search, sizes, small, style, survey, system, tools, versions, watch
from system import HIDE, WINDOWS
if WINDOWS:
    import dnd
else:
    from system import desktop
    if system.MAC:
        import mac_dnd as dnd
    else:
        import linux_dnd as dnd

HERE = getattr(sys, "_MEIPASS", os.path.dirname(os.path.abspath(__file__)))
EXE = os.path.join(HERE, system.FKA)
DRAGGER = os.path.join(HERE, "fotarka-drag.exe")
OPENER = os.path.join(HERE, "fotarka-open.exe")
TITLE = "Fotarka 1.21.0"
PHOTOS = (*options.RAWS, *options.KINDS["take_jpeg"], *options.KINDS["take_other"])
VIDEOS = options.KINDS["take_video"]
DOWNLOADS = "https://github.com/fotarka-app/fotarka/releases/latest"
WHOLE = (*options.RAWS, *options.KINDS["take_jpeg"])  # these are finished when the work is stopped


def is_video(path):
    return options.plain(path).lower().endswith(VIDEOS)


size = style.size


def clock(s):
    s = int(s)
    return f"{s // 3600}:{s // 60 % 60:02}:{s % 60:02}"


def log_error():
    """The error that is being handled, for a report. Without this nobody would ever see it: the program has no console."""
    try:
        os.makedirs(options.FOLDER, exist_ok=True)
        name = os.path.join(options.FOLDER, "errors.txt")
        with open(name, "w" if os.path.exists(name) and os.path.getsize(name) > 1e6 else "a", encoding="utf-8") as f:
            f.write(f"{time.strftime('%Y-%m-%d %H:%M:%S')}  {TITLE}\n{traceback.format_exc()}\n")
    except OSError:
        pass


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
        return pictures.decode(data)
    finally:
        options.gone(tmp)


def tools_alive(pid):
    """Is this one of our windows that is still open?"""
    if not WINDOWS:
        return desktop.alive(pid)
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


PACKED = ("already packed", "already packed, not copied")  # of .fka files in the list, when the photos are compressed


FILTERS = (("All photos, videos and .fka files", (*PHOTOS, *VIDEOS, *options.PACKED)), ("RAW photos (ARW, NEF, CR2, RAF, DNG and others)", options.RAWS),
           ("Pictures (JPEG, PNG, TIFF and others)", (*options.KINDS["take_jpeg"], *options.KINDS["take_other"])), ("Videos (MOV, MP4, MKV, MXF and others)", VIDEOS),
           ("Packed files (.fka)", options.PACKED))
EMPTY = """Drop photos, videos or folders here,
or use "Add files..." and "Add folder..."

RAW photos from nearly all cameras  \u00b7  JPEG, PNG, TIFF and other pictures
MOV, MP4, MKV, MXF, R3D and other videos  \u00b7  packed .fka files

Compress makes a smaller .fka file from each of them. Your originals are not changed."""


def look_at(folder, write=False):
    """Can files be saved there? "there", "new" (it can be made), "away" (no such drive or server), or why not. Can take long: never in the window's own time."""
    try:
        if os.path.isdir(folder):
            if write:  # Windows removes this empty file when it is closed
                name = backup.long(os.path.join(folder, f"fotarka {os.getpid()}.tmp"))
                os.close(os.open(name, os.O_CREAT | os.O_EXCL | os.O_RDWR | getattr(os, "O_TEMPORARY", 0)))
                if not WINDOWS:
                    os.unlink(name)
            return "there"
        if os.path.exists(folder):
            return "This is a file, not a folder."
        if not WINDOWS and not system.connected(system.drive(folder)):
            return "away"
        while (up := os.path.dirname(folder)) != folder:
            folder = up
            if os.path.isdir(folder):
                return "new"
        return "away"
    except (OSError, ValueError) as e:
        return getattr(e, "strerror", None) or str(e)


def inside(path, folder):
    return system.same(os.path.abspath(path)).startswith(system.same(folder).rstrip(os.sep) + os.sep)


class App:
    def __init__(self, root, hidden=False):
        """`hidden`: only small windows are shown, until someone asks for the list."""
        self.hidden, self.small, self.zoom, self.following, self.speed = hidden, None, False, False, progress.Speed()
        self.root, self.proc, self.closing = root, None, False
        self.tops, self.places = {}, set()  # imported folders by their name in the output, and all output paths
        self.items = {}   # path -> (row, path inside the output folder, size)
        self.events, self.dropped = queue.Queue(), queue.Queue()
        self.set = options.load(OPENER)
        self.icons = sizes.Icons(root)
        self.side, self.pictures, self.making, self.saving = 0, {}, False, None
        self.press, self.dragging, self.restored, self.helper = None, False, {}, None  # dragging files out of the list
        self.mend, self.matches, self.paused, self.unfinished = [], [], False, os.path.join(options.FOLDER, f"job_{os.getpid()}.json")
        self.order, self.problems, self.looks = [], {}, {}  # all rows, also hidden ones; path -> (tag, text); said about files in progress
        self.adding, self.waiting, self.after_adding, self.cancel, self.last, self.newest = None, [], None, False, None, None
        self.only = tk.StringVar(value="0")  # the list shows only problems
        root.report_callback_exception = self.trouble_here
        self.telling = self.finding = self.only_now = self.placing = False  # finding: is the folder there? only_now: "Save in" was emptied for this time
        root.title(TITLE)
        system.icon(root, HERE)
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.names, self.later, self.made, self.results, self.sorting, self.before_adding, self.work = {}, [], {}, {}, None, "", None  # added during work; photo -> its .fka; row -> (after, share); (column, falling)
        style.apply(root, self.set["theme"])
        access.install(root)
        style.clear_up(root)
        self.theme = self.set["theme"]
        bar = ttk.Frame(root, padding=8)
        bar.pack(fill="x")
        self.buttons, self.workers = [], {}  # workers: the buttons and menu entries whose text says how many files are chosen
        for text, action in (("Add files...", self.add_files), ("Add folder...", self.add_folder), ("Clear list", self.clear)):
            self.buttons.append(ttk.Button(bar, text=text, command=action))
            self.buttons[-1].pack(side="left", padx=(0, 6))
        self.stop_button = ttk.Button(bar, text="Stop", command=self.stop, state="disabled")
        self.stop_button.pack(side="right")
        self.pause_button = ttk.Button(bar, text="Pause", command=self.pause, state="disabled")
        self.pause_button.pack(side="right", padx=(0, 6))
        self.hub = receive.Hub(root, EXE)
        more = ttk.Menubutton(bar, text="Tools")
        menu = tk.Menu(more, tearoff=False)
        menus = (("Receive from a phone or camera...", lambda: self.hub.show()), None, ("Archive a whole folder...", self.archive), ("Put selected files in one archive...", self.join), ("Put selected files in an existing archive...", self.join_known), ("Open an archive of a folder...", self.open_archive), None,
                             ("Search all archives...", lambda: search.Search(root, EXE, self.set)), ("Known archives...", lambda: search.Known(root, EXE, self.set)), ("Find files that are already archived...", lambda: search.Twice(root, EXE, self.set)), None,
                             ("Free up space: remove packed originals...", lambda: self.begin("compare")), ("Backup to a server or drive...", lambda: backup.Backups(root, EXE)), ("Cache manager...", lambda: tools.Cache(root, EXE)), None,
                             ("What isn't packed yet...", self.overview),
                             ("Estimate the savings...", self.estimate), ("Statistics...", lambda: tools.Statistics(root)), ("Test with your own photos...", self.trial), None,
                             ("Repair damaged .fka files", lambda: self.begin("repair")), ("Add repair data to older files", lambda: self.begin("protect")), ("Rename .arwz files to .fka...", self.rename), None,
                             ("Schedule and watched folders..." if jobs.SCHEDULE else "Saved tasks...", lambda: tools.Schedule(root, self.set)), ("Lightroom plug-in...", lambda: tools.Lightroom(root, HERE, jobs.command()[0])), None,
                             ("First setup...", self.first_setup), ("Tip: the right-click menu...", lambda: first.Tip(root, HERE)), ("Versions and Windows...", lambda: versions.Versions(root, HERE, self.set, self.options_changed)),
                             ("Look for a new version...", self.new_version))
        for item in menus if WINDOWS else [m for m in menus if m is None or not m[0].startswith(("Lightroom", "Tip", "Versions"))]:
            menu.add_separator() if item is None else menu.add_command(label=item[0], command=item[1])
        more.configure(menu=menu)
        if system.MAC:
            desktop.menu_bar(root, (("Add files...", self.add_files, "\u2318O"), ("Add a folder...", self.add_folder, "\u21e7\u2318O")), [None if menu.type(k) == "separator" else (menu.entrycget(k, "label"), lambda k=k: menu.invoke(k))
                              for k in range(menu.index("end") + 1)], self.show_options, self.close, self.show)
            root.bind("<Command-o>", lambda e: self.add_files())
            root.bind("<Command-O>", lambda e: self.add_folder())
        more.pack(side="left", padx=(8, 0))
        self.menu = menu
        for k in range(menu.index("end") + 1):
            if menu.type(k) == "command" and (mode := {"Free": "compare", "Estimate": "estimate", "Repair": "repair", "Add": "protect"}.get(menu.entrycget(k, "label").split()[0])):
                self.workers[mode] = (k, menu.entrycget(k, "label"))
        ttk.Button(bar, text="Watch prediction", command=self.watch).pack(side="left", padx=(8, 0))
        self.watcher = None
        for text, mode in (("Check integrity", "check"), ("Restore", "unpack"), ("Compress", "pack")):
            self.buttons.append(ttk.Button(bar, text=text, command=lambda m=mode: self.begin(m), **(dict(style="Main.TButton", default="active") if mode == "pack" else {})))
            self.buttons[-1].pack(side="right", padx=(0, 6))
            self.workers[mode] = (self.buttons[-1], text)
        row = ttk.Frame(root, padding=(8, 0, 8, 2))
        row.pack(fill="x")
        ttk.Label(row, text="Save in:").pack(side="left")
        self.folder = tk.StringVar(value=self.set["out"] if self.set["remember"] == "1" else "")
        e = ttk.Entry(row, textvariable=self.folder)
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.folder)
        ttk.Button(row, text="Choose...", command=self.choose).pack(side="left")
        ttk.Label(row, text="(empty = next to each file)", style="Grey.TLabel").pack(side="left", padx=6)
        row = ttk.Frame(root, padding=(8, 0, 8, 6))
        row.pack(fill="x")
        self.place_line = ttk.Label(row, style="Grey.TLabel")
        self.place_line.live = True
        self.place_line.pack(anchor="w")
        self.place_timer, self.placed = None, 0
        self.folder.trace_add("write", lambda *_: self.tell_place())
        root.bind("<FocusIn>", lambda e: e.widget is root and time.time() - self.placed > 5 and self.look_place(), add=True)  # a drive may be connected now
        self.tell_place()
        row = ttk.Frame(root, padding=(8, 0, 8, 6))
        row.pack(fill="x")
        ttk.Button(row, text="Options...", command=self.show_options).pack(side="left", padx=(0, 14))
        self.threads = options.Threads(row, "Processor threads:", self.set["threads"], self.change_threads, 260)
        self.threads.pack(side="left")
        ttk.Label(row, text="(you can change this during work)", style="Grey.TLabel").pack(side="left")
        middle = ttk.Frame(root, padding=(8, 0))
        middle.pack(fill="both", expand=True)
        self.tree = ttk.Treeview(middle, columns=("before", "after", "ratio", "state"), selectmode="extended")
        for c, text, w in (("#0", "File", 380), ("before", "Before", 80), ("after", "After", 80), ("ratio", "Size left", 70), ("state", "Result", 250)):
            side = "w" if c in ("#0", "state") else "e"  # numbers stand under each other
            self.tree.heading(c, text=text, anchor=side, command=lambda c=c: self.sort(c))
            self.tree.column(c, width=w, stretch=side == "w", anchor=side)
        scroll = ttk.Scrollbar(middle, command=self.tree.yview)
        self.tree.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right", fill="y")
        self.tree.pack(fill="both", expand=True)
        self.tree.access_name = "Files"
        text = EMPTY if WINDOWS or dnd.there(root) else EMPTY.replace("Drop photos, videos or folders here,\nor use", "Add photos, videos or folders\nwith")
        self.empty = ttk.Label(self.tree, text=text, style="Empty.TLabel", justify="center")
        self.colours()
        for key in ("<Button-3>", "<Button-2>", "<Control-Button-1>") if system.MAC else ("<Button-3>",):  # the right button is the second one in older versions of Tk on macOS
            self.tree.bind(key, self.menu_at)
        for key in ("<App>" if WINDOWS else "<Menu>", "<Shift-F10>"):
            self.tree.bind(key, self.menu_at)
        self.tree.bind("<ButtonPress-1>", self.pressed)
        self.tree.bind("<B1-Motion>", self.moved)
        self.tree.bind("<ButtonRelease-1>", self.released)
        self.tree.bind("<Double-1>", lambda e: self.view(self.tree.identify_row(e.y)))
        self.tree.bind("<Return>", lambda e: self.view(self.tree.focus()))
        for key in ("<Delete>", "<BackSpace>") if system.MAC else ("<Delete>",):
            self.tree.bind(key, self.remove)
        self.tree.bind("<Escape>", lambda e: self.tree.selection_set())
        self.tree.bind(f"<{system.CTRL}-a>", lambda e: self.tree.selection_set(self.tree.get_children()))
        self.tree.bind("<<TreeviewSelect>>", self.chosen_changed)
        self.tip = tools.Tip(self.tree, self.tip_text)
        bottom = ttk.Frame(root, padding=8)
        bottom.pack(fill="x", side="bottom", before=middle)  # in a low window the list gives way
        self.name_buttons(9999)
        root.update_idletasks()  # all buttons must fit, whatever the scale of the screen
        wide = bar.winfo_reqwidth()
        if not WINDOWS and (area := style.screen(*root.winfo_pointerxy())) and wide + 20 > area[2] - area[0]:  # the letters are wider there: two rows
            low = ttk.Frame(bar)
            low.pack(side="bottom", fill="x", pady=(6, 0), before=self.buttons[0])
            for b in (self.stop_button, self.pause_button, *self.buttons[3:6]):
                b.pack(in_=low, side="right", padx=(0, 0 if b is self.stop_button else 6))
                b.lift()
            root.update_idletasks()
            wide = max(bar.winfo_reqwidth(), 880)  # the other rows need this
        self.name_buttons()
        root.minsize(wide, 400)
        self.place(max(980, wide + 20), 580)
        self.bar = ttk.Progressbar(bottom)
        self.bar.pack(fill="x")
        self.hint, self.hinted = ttk.Frame(bottom), ""  # what a finished work did not do, with a button for that
        self.hint_button = ttk.Button(self.hint, command=lambda: self.hint_action())
        self.hint_button.pack(side="right", padx=(12, 0))
        self.buttons.append(self.hint_button)
        self.hint_text = ttk.Label(self.hint, style="Warn.TLabel", justify="left")
        self.hint_text.live = True
        self.hint_text.pack(side="left", fill="x", expand=True)
        self.hint_text.bind("<Configure>", lambda e: self.hint_text.configure(wraplength=max(e.width - 4, 200)))
        self.status = tk.StringVar(value="The list is still empty.")
        self.only_box = ttk.Checkbutton(bottom, text="Show only problems", variable=self.only, onvalue="1", offvalue="0", command=self.filter, state="disabled")
        self.only_box.pack(side="right", pady=(4, 0), padx=(12, 0))
        line = ttk.Label(bottom, textvariable=self.status)
        progress.turn(line, lambda: not self.paused and bool(self.proc or self.adding or self.finding or self.following))
        line.live = True  # screen readers say what changes here
        line.pack(anchor="w", pady=(4, 0))
        self.options_changed()
        self.hwnd = None
        options.drag_helper(self.set, OPENER)
        self.poll()

    def tip_text(self, row, column):
        """The path of a file, or all of its result. Nothing if it can be read in the list."""
        if column == "#0":
            return "" if self.tip.fits(row, column, 30 + self.side) else self.path_of(row) or self.tree.item(row, "text")
        return "" if column != "#4" or self.tip.fits(row, column) and not self.tags(row) else self.tree.set(row, "state")

    # -- whole folders
    def archive(self, folder=""):
        if self.small:
            self.small.destroy()
            self.small = None
        return folders.Make(self.root, EXE, self.set, folder, self.where())

    def join(self, paths=None):
        """The chosen files, or all in the list, or others."""
        paths = paths or self.chosen("pack") + self.chosen("unpack") or list(self.items)
        paths = paths or [os.path.normpath(p) for p in filedialog.askopenfilenames(parent=self.root, title="Put these files in one archive", initialdir=self.last_folder())]
        return folders.Join(self.root, EXE, self.set, paths, self.where()) if paths else None

    def join_known(self, paths=None):
        """The same, in an archive that is there already."""
        paths = paths or self.chosen("pack") + self.chosen("unpack") or list(self.items)
        paths = paths or [os.path.normpath(p) for p in filedialog.askopenfilenames(parent=self.root, title="Add these files to an archive", initialdir=self.last_folder())]
        return search.Known(self.root, EXE, self.set, paths) if paths else None

    def open_archive(self):
        path = filedialog.askopenfilename(parent=self.root, title="Open an archive of a folder", filetypes=[("Archives of folders", "*.fka")], initialdir=self.last_folder())
        if path and not folders.is_archive(path):
            messagebox.showinfo(TITLE, "This is not an archive of a folder. To restore it, add it to the list.")
        elif path:
            folders.Contents(self.root, EXE, self.set, os.path.normpath(path))

    # -- the window itself
    def place(self, wide, high):
        """Where it was last time, if that is still on a screen."""
        self.root.geometry(f"{wide}x{high}")
        m = re.fullmatch(r"(\d+)x(\d+)\+(-?\d+)\+(-?\d+)( zoomed)?", self.set["window"])
        if m:
            a, b, x, y = map(int, m.groups()[:4])
            if style.screen(x + a // 2, y + 10, False):  # the title bar can be reached
                style.put(self.root, x, y, f"{max(a, wide - 20)}x{max(b, 400)}")
                if m[5] and self.hidden:
                    self.zoom = True
                elif m[5]:
                    system.zoom(self.root)

    def show(self):
        """The large window instead of the small one. The work goes on."""
        self.hidden = False
        self.root.deiconify()
        if self.zoom:
            system.zoom(self.root)
        if self.small:
            self.small.destroy()
            self.small = None
        self.root.lift()
        self.root.focus_force()

    def leave(self):
        """Closes the window, and remembers where it was."""
        if self.saving:  # the slider was moved just now
            self.root.after_cancel(self.saving)
            self.keep()
        self.hub.stop()
        try:
            now = options.load(OPENER)  # another window may have changed something
            zoomed = system.zoomed(self.root)
            old = self.set["window"].removesuffix(" zoomed")
            now["window"] = (old or "1000x580+60+60") + " zoomed" if zoomed else self.root.geometry()
            if self.root.state() in ("zoomed", "normal"):
                options.save(now)
        except (OSError, tk.TclError):
            pass
        self.root.destroy()

    def colours(self):
        for tag in ("good", "bad", "warn"):
            self.tree.tag_configure(tag, foreground=style.C[tag])

    # -- list
    def add(self, paths):
        """Folders are read in the background: that can take minutes on a slow drive. Small ones are there at once."""
        if one := next((p for p in paths if folders.project(p)), None):
            k = style.ask(self.root, TITLE, f"{os.path.basename(one)} is the archive of a DaVinci Resolve project. It is only useful as a whole.\n\nOne archive keeps everything together in one file, and restoring it gives you the same folder again.", ("One archive", "Only its photos and videos"))
            if k != 1:
                paths = [p for p in paths if p != one]
                if k == 0:
                    self.archive(one)
                if not paths:
                    return
        if self.proc:
            self.later += [os.path.abspath(p) for p in paths]
            self.note_work()
            self.status.set(f"{len(self.later)} file(s) or folder(s) will be added when the current work is finished.")
            return
        self.waiting.append([os.path.abspath(p) for p in paths])
        if self.adding:
            return  # these come next
        self.cancel = False
        self.adding = threading.Thread(target=self.scan, args=(options.kinds(self.set),), daemon=True)
        self.adding.start()
        self.adding.join(.25)
        if not self.adding.is_alive():
            self.take_events()
        if self.adding:
            self.enable(False)
            self.pause_button.configure(state="disabled")
            self.bar.configure(mode="indeterminate")
            self.bar.start(15)

    def scan(self, wanted):
        """In the background: finds the files, and never touches the window."""
        others, bad, batch, sent = [0], [], [], time.time()

        def give(p, place):
            nonlocal batch, sent
            try:
                try:
                    p.encode()
                except UnicodeEncodeError:  # Windows allows such names, but no list can hold them
                    bad.append(f"its name contains an invalid character: {p.encode(errors='replace').decode()}")
                    return True
                if not p.lower().endswith((*PHOTOS, *VIDEOS, *options.PACKED)) or options.is_text(p):
                    return False
                batch.append((p, place, os.path.getsize(p)))
            except OSError as e:
                bad.append(str(e))
            if len(batch) >= 200 or time.time() - sent > .2:
                self.events.put(["found", batch])
                batch, sent = [], time.time()
            return True

        try:
            while self.waiting and not self.cancel:
                for p in self.waiting.pop(0):
                    if not os.path.isdir(p):
                        give(p, os.path.basename(p))
                        continue
                    top = self.top_name(p)
                    for folder, dirs, files in options.walk(p, onerror=lambda e: bad.append(str(e))):
                        dirs[:] = sorted(d for d in dirs if d.lower() not in options.CACHE_NAMES)  # restored copies
                        for f in sorted(files):
                            if self.cancel:
                                return
                            full = os.path.join(folder, f)
                            if not f.lower().endswith(wanted) or not give(full, os.path.join(top, os.path.relpath(full, p))):
                                others[0] += 1
        except Exception as e:
            log_error()
            bad.append(f"{type(e).__name__}: {e}")
        finally:
            self.events.put(["found", batch])
            self.events.put(["added", others[0], bad])

    def added(self, others, bad):
        """All files are in the list."""
        self.adding = None
        self.bar.stop()
        self.bar.configure(mode="determinate", value=0)
        if self.waiting and not self.cancel:  # dropped at the very last moment
            self.add(self.waiting.pop(0))
            return
        self.waiting.clear()
        self.enable(True)
        self.name_buttons()
        before, self.before_adding = self.before_adding, ""
        self.status.set(before + f"{len(self.items)} file(s), {size(sum(i[2] for i in self.items.values()))}" + (".  Stopped before all files were found." if self.cancel else "")
                        + (f".  {others} other file(s) in these folders were skipped (see Options > Compressing)." if others else "")
                        + (f".  {len(bad)} can't be read: {bad[0]}" if bad else ""))
        if self.sorting:
            self.arrange()
        then, self.after_adding = self.after_adding, None
        if then and not self.cancel:
            then()

    def when_added(self, then):
        """Does this as soon as no folder is being read."""
        if self.adding:
            self.after_adding = then
        else:
            then()

    def top_name(self, folder):
        """The imported folder keeps its name in the output. Two different folders of the same name stay apart."""
        name = os.path.basename(folder) or folder[:1]  # D:\ becomes D
        k, unique = 1, name
        while self.tops.get(unique.lower(), folder.lower()) != folder.lower():
            k += 1
            unique = f"{name} ({k})"
        self.tops[unique.lower()] = folder.lower()
        return unique

    def add_one(self, p, place, n):
        """`place` is the path inside the output folder."""
        if not self.known(p):
            folder, name = os.path.split(place)
            k = 1
            while place.lower() in self.places:  # photos of the same name from different folders, added one by one
                k += 1
                place = os.path.join(folder, f"{os.path.basename(os.path.dirname(p)) or 'photos'}{f' ({k - 1})' if k > 2 else ''}", name)
            self.insert(p, place, n)

    def known(self, p):
        """Is it in the list already? Windows sees no difference between capitals and small letters, except in a few folders."""
        q = self.names.get(system.loose(p))
        if p in self.items or q not in self.items:
            return p in self.items
        try:
            return os.path.samefile(p, q)
        except OSError:
            return True

    def insert(self, p, place, n):
        row = self.tree.insert("", "end", text=place, values=(size(n), "", "", ""), image=self.icon(p))
        self.order.append(row)
        self.items[p] = (row, place, n)
        self.names[system.loose(p)] = p
        self.places.add(place.lower())
        self.empty.place_forget()
        if self.only.get() == "1":
            self.tree.detach(row)
        return row

    def sort(self, column):
        """A click on a heading: rising, falling, and the third time as the files were added."""
        falling = self.sorting == (column, False)
        self.sorting = None if self.sorting == (column, True) else (column, falling)
        for c, text in (("#0", "File"), ("before", "Before"), ("after", "After"), ("ratio", "Size left"), ("state", "Result")):
            self.tree.heading(c, text=text + ({False: "  \u25b2", True: "  \u25bc"}[falling] if self.sorting and c == column else ""))
        self.arrange()

    def arrange(self):
        """Puts the rows in the order that was chosen, also after work and when files were added."""
        column, falling = self.sorting or ("", False)
        sizes = {i[0]: i[2] for i in self.items.values()}
        number = lambda row: int(row[1:], 16)
        key = {"#0": lambda r: self.tree.item(r, "text").lower(), "before": lambda r: sizes.get(r, 0), "after": lambda r: self.results.get(r, (-1, -1))[0], "ratio": lambda r: self.results.get(r, (-1, -1))[1],
               "state": lambda r: (0 if "bad" in self.tags(r) else 1 if "warn" in self.tags(r) else 2, self.tree.set(r, "state").split(" (")[0])}[column] if self.sorting else number
        self.order.sort(key=number)
        self.order.sort(key=key, reverse=falling)
        if column in ("after", "ratio"):  # without a number: always at the end
            self.order.sort(key=lambda r: self.results.get(r, (-1, -1))[column == "ratio"] < 0)
        self.lay()

    def menu_at(self, e):
        """The menu of the chosen files. A click on another row chooses that one first."""
        row = self.tree.identify_row(e.y) if e.num == 3 else self.tree.focus()
        if not row or not self.path_of(row):
            return
        if row not in self.tree.selection():
            self.tree.selection_set(row)
            self.tree.focus(row)
            self.name_buttons()
        path, free = self.path_of(row), not self.proc and not self.adding
        m = tk.Menu(self.tree, tearoff=False)
        m.add_command(label="View", command=lambda: self.view(row))
        m.add_command(label="Watch prediction", command=self.watch, state="normal" if free else "disabled")
        m.add_separator()
        for mode, text in (("pack", "Compress"), ("unpack", "Restore"), ("check", "Check integrity"), ("repair", "Repair"), ("compare", "Free up space: remove the original...")):
            n = len([q for q in self.chosen(mode) if mode != "compare" or q in self.made or options.found(q)])
            also = mode in ("unpack", "check") and not n and any(q in self.made for q in self.chosen("pack"))
            if n or also:
                m.add_command(label=text + (f" ({n})" if n > 1 else ""), command=lambda mode=mode: self.begin(mode), state="normal" if free else "disabled")
        if n := len(self.chosen("pack") + self.chosen("unpack")):
            m.add_command(label="Put in one archive..." + (f" ({n})" if n > 1 else ""), command=self.join, state="normal" if free else "disabled")
            m.add_command(label="Add to an archive..." + (f" ({n})" if n > 1 else ""), command=self.join_known, state="normal" if free else "disabled")
        m.add_separator()
        m.add_command(label=system.SHOW, command=lambda: system.show_file(path))
        m.add_command(label="Copy the path", command=lambda: (self.root.clipboard_clear(), self.root.clipboard_append("\n".join(p for p, i in self.items.items() if i[0] in self.tree.selection()))))
        m.add_separator()
        m.add_command(label="Remove from the list", accelerator="\u232b" if system.MAC else "Del", command=lambda: self.remove(None), state="normal" if free else "disabled")
        style.paint(self.root)
        box = self.tree.bbox(row)
        x, y = (e.x_root, e.y_root) if e.num == 3 else (self.tree.winfo_rootx() + 60, self.tree.winfo_rooty() + (box[1] + box[3] if box else 40))
        try:
            m.tk_popup(x, y)
        finally:
            m.grab_release()

    def path_of(self, row):
        return next((p for p, i in self.items.items() if i[0] == row), None)

    # -- problems: they are remembered until the file itself is fine, whatever else is done
    def problem(self, p, tag=None, text=""):
        if tag:
            self.problems[p] = (tag, text)
        else:
            self.problems.pop(p, None)
        self.count_problems()

    def count_problems(self):
        n = len(self.problems)
        self.only_box.configure(text=f"Show only problems ({n})" if n else "Show only problems", state="normal" if n and not self.proc else "disabled")
        if not n and self.only.get() == "1" and not self.proc:
            self.only.set("0")
            self.filter()

    def filter(self):
        self.lay()
        self.chosen_changed()

    def lay(self):
        """Shows all rows, or only those of files with a problem, in the order that was chosen. The list itself stays the same."""
        only = self.only.get() == "1"
        keep = {self.items[p][0] for p in self.problems if p in self.items}
        chosen = [r for r in self.tree.selection() if not only or r in keep]
        shown = [r for r in self.order if not only or r in keep]
        self.tree.set_children("", *shown)  # all at once: one by one takes minutes with 100,000 rows
        if set(self.tree.selection()) != set(chosen):  # only then: a new selection takes the place of what was said about the work
            self.tree.selection_set(*chosen)
        self.last = None

    def tags(self, row):
        return {"bad", "warn"} & set(self.tree.item(row, "tags"))

    def follow(self):
        """Shows the row that was just finished, unless somebody is looking at another part of the list. Once per look at the
        engine and not for every file: with thousands of small photos the window would spend all its time on it."""
        row, self.newest = self.newest, None
        if row and self.tree.exists(row) and (self.only.get() == "0" or row in self.tree.get_children()) and (self.last is None or not self.tree.exists(self.last) or self.tree.bbox(self.last)):
            self.tree.see(row)
            self.tree.update_idletasks()
            self.last = row

    def put(self, p, place):
        """A file of work that was not finished: its place is known."""
        if not self.known(p) and os.path.isfile(p):
            self.insert(p, place, os.path.getsize(p))

    def rename(self):
        """Old packed files get the new ending. Nothing inside of them changes."""
        old = [p for p in self.items if p.lower().endswith(".arwz")]
        if self.proc or not old:
            messagebox.showinfo(TITLE, "Wait until the current work is finished." if self.proc else "Add some .arwz files or their folders first.")
            return
        if not messagebox.askyesno(TITLE, f"Rename {len(old)} .arwz file(s) to .fka?\n\nOnly the names change. Fotarka opens both, so this is optional. ARW Packer (0.13 and earlier) doesn't recognize files that end in .fka."):
            return
        done, failed = tools.rename(old)
        for p, new in done.items():
            row, place, n = self.items.pop(p)
            self.places.discard(place.lower())
            place = options.plain(place) + ".fka"
            self.places.add(place.lower())
            self.items[new] = (row, place, n)
            self.names[system.loose(new)] = new
            self.made = {a: new if b == p else b for a, b in self.made.items()}
            self.restored.pop(p, None)
            if p in self.problems:
                self.problems[new] = self.problems.pop(p)
            self.tree.item(row, text=place)
        if self.sorting:
            self.arrange()
        self.status.set(f"{len(done)} file(s) renamed." + (f" {len(failed)} kept their name: {failed[0]}" if failed else ""))

    def estimate(self):
        if not self.fits("estimate"):
            return
        todo = self.chosen("estimate") or [p for p in self.items if not options.packed(p)]
        if self.proc or self.adding:
            messagebox.showinfo(TITLE, "Wait until the current work is finished.")
        elif not todo:
            self.nothing("estimate", "")
        else:
            tools.Estimate(self.root, EXE, todo, str(options.count(self.set["threads"])))

    def overview(self):
        survey.Overview(self.root, EXE, self.set, self.folder.get().strip(), str(options.count(self.set["threads"])), self.add, self.last_folder())

    def trial(self):
        w = survey.Trial(self.root, EXE, self.set, str(options.count(self.set["threads"])))
        w.version = TITLE

    def new_version(self):
        """Fotarka never goes online by itself. The browser shows the page."""
        if messagebox.askyesno(TITLE, f"You have {TITLE}.\n\nOpen the download page in your browser to see if there is a newer version? Fotarka itself never goes online.\n\n{DOWNLOADS}"):
            system.open_file(DOWNLOADS)

    def add_files(self, packed=False):
        kinds = FILTERS[::-1] if packed else FILTERS  # Windows begins with the first one
        self.add_from(filedialog.askopenfilenames(title="Add packed files" if packed else "Add photos and videos", initialdir=self.last_folder(), filetypes=[(name, " ".join("*" + e for e in ends)) for name, ends in kinds]))

    def add_folder(self):
        if d := filedialog.askdirectory(title="Add a folder with all its subfolders" + (" (Windows doesn't show the files here)" if WINDOWS else ""), initialdir=self.last_folder()):
            self.add_from([d])

    def last_folder(self):
        """Where files were added from last time, also after a restart. None: Windows chooses."""
        return self.set["last"] if self.set["last"] and options.soon(lambda: os.path.isdir(self.set["last"]), False) else None

    def add_from(self, paths):
        if paths:
            folder = os.path.normpath(paths[0])
            folder = folder if options.soon(lambda: os.path.isdir(folder), False) else os.path.dirname(folder)
            if folder != self.set["last"]:
                self.set["last"] = folder
                self.keep()
        self.add(paths)

    def choose(self):
        if d := filedialog.askdirectory(title="Save packed and restored files in"):
            self.folder.set(os.path.normpath(d))
        return bool(d)

    # -- where files are saved
    def where(self):
        """The folder of "Save in", complete. Nothing: next to each file."""
        folder = self.folder.get().strip().strip('"').strip()  # Explorer copies paths with quotation marks
        return os.path.abspath(folder) if folder else ""

    def tell_place(self):
        """Another folder in "Save in"."""
        self.only_now = False
        self.place_line_now("there")
        if self.place_timer:
            self.root.after_cancel(self.place_timer)
        self.place_timer = self.root.after(400, self.look_place)

    def place_line_now(self, state):
        """The line under "Save in"."""
        folder = self.where()
        text = {"new": "This folder doesn't exist yet. You are asked before it is created.", "away": "This folder can't be reached at the moment. Is the drive connected, or is the server on?"}.get(state, "Files can't be saved here: " + state)
        if state == "there":
            text = ("Packed and restored files are saved in " + ("this folder" if os.path.isabs(self.folder.get().strip().strip('"')) else folder) + ", with their subfolders. Nothing is overwritten.") if folder else \
                "Each .fka file is saved next to its photo or video, and each restored file next to its .fka file. Nothing is overwritten."
        self.place_line.configure(text=text, style="Grey.TLabel" if state == "there" else "Warn.TLabel")

    def look_place(self):
        """Is the folder there? In the background: a server that is off takes long to say nothing."""
        self.place_timer, folder = None, self.where()
        if folder and not self.placing:
            self.placing, self.placed = True, time.time()
            threading.Thread(target=lambda: self.events.put(["place", folder, look_at(folder)]), daemon=True).start()

    def find_folder(self, folder, mode, then):
        """Before the work, not after hours of it: can files be saved in this folder?"""
        got = []
        t = threading.Thread(target=lambda: got.append(look_at(folder, True)), daemon=True)
        t.start()
        t.join(.25)
        slow = self.finding = t.is_alive()
        if slow:
            self.enable(False)
            for b in (self.pause_button, self.stop_button):
                b.configure(state="disabled")
            self.status.set(f"Looking for {folder}...")

        def look():
            if t.is_alive():
                self.root.after(100, look)
                return
            self.finding = False
            if slow and not self.adding:
                self.enable(True)
                self.chosen_changed()
            if self.settle(got[0], folder, mode):
                self.when_added(then)
        look()

    def settle(self, state, folder, mode):
        """What to do about a folder that isn't there. True: go on with what "Save in" says now."""
        if state == "there":
            return True
        if state == "new":
            if not messagebox.askyesno(TITLE, f"This folder doesn't exist yet:\n{folder}\n\nCreate it?"):
                return False
            try:
                os.makedirs(folder, exist_ok=True)
                self.tell_place()
                return True
            except OSError as e:
                state = e.strerror or str(e)
        else:
            self.place_line_now(state)
        why = "It can't be reached. Is the drive connected, or is the server on?" if state == "away" else state
        k = style.ask(self.root, TITLE, f"Files can't be saved in {folder}\n\n{why}\n\nNothing has been done yet, and your files have not been changed." + (
                      " If you save next to each file now, Fotarka still remembers this folder for the next time you open it." if self.set["remember"] == "1" and self.set["out"] and os.path.abspath(self.set["out"]) == folder else ""),
                      ["Choose another folder...", "Save next to each file"])
        if k == 1:
            self.folder.set("")
            self.only_now = True
        return k == 1 or k == 0 and self.choose()

    def clear(self):
        self.tree.delete(*self.order)
        for old in (self.items, self.names, self.pictures, self.tops, self.places, self.order, self.problems, self.looks, self.made, self.results):
            old.clear()
        self.only.set("0")
        self.last = None
        self.tell_hint()
        self.bar.configure(value=0)
        self.status.set("The list is empty. The files themselves are still where they were.")
        self.count_problems()
        self.name_buttons()

    def remove(self, _):
        if not self.proc and not self.adding:
            rows = set(self.tree.selection())
            self.problems = {p: i for p, i in self.problems.items() if p in self.items and self.items[p][0] not in rows}
            self.order = [r for r in self.order if r not in rows]
            self.items = {p: i for p, i in self.items.items() if i[0] not in rows}
            self.places = {i[1].lower() for i in self.items.values()}
            self.tree.delete(*rows)
            self.count_problems()
            self.chosen_changed()

    # -- options
    def show_options(self):
        options.Options(self.root, self.set, OPENER, self.options_changed)

    def first_setup(self):
        def changed():
            self.folder.set(self.set["out"] if self.set["remember"] == "1" else "")
            self.options_changed()
        first.First(self.root, HERE, jobs.command()[0], self.set, OPENER, changed)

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
            self.watcher = watch.Watch(self.root, EXE, lambda: options.count(self.set["threads"]), lambda: options.pack_choices(self.set))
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
                messagebox.showinfo(TITLE, "Add a file first, and then select it in the list.")

    def options_changed(self):
        if self.theme != self.set["theme"]:
            self.theme = self.set["theme"]
            style.apply(self.root, self.theme)
            self.colours()
            self.show_icons()
        self.threads.set(self.set["threads"])
        self.tell(f"threads {options.count(self.set['threads'])}")
        side = int(self.set["list_size"]) if self.set["list_size"] in options.LIST else 0
        ttk.Style(self.root).configure("Treeview", rowheight=max(20, side + 4))
        self.tree.column("#0", width=380 + side)
        if side != self.side:
            self.side, self.pictures = side, {}
            self.show_icons()

    def icon(self, path):
        """What Windows shows for this kind of file, until there is a thumbnail."""
        name = options.plain(path)
        return self.icons.of(name, options.packed(path) and sizes.kind(name) == 2)  # a .fka that is no photo or video is a whole folder

    def show_icons(self):
        for p, i in self.items.items():
            if not self.pictures.get(i[0]):
                self.tree.item(i[0], image=self.icon(p))

    def keep(self):
        self.saving = None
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
                    if not (path := self.path_of(row)):  # its original is in the Recycle Bin
                        self.making = False
                        continue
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
    def chosen(self, mode):
        """The chosen files that this work is for: photos and videos, or packed files."""
        rows = set(self.tree.selection() or (self.tree.get_children() if self.only.get() == "1" else ()))
        return [p for p, i in self.items.items() if i[0] in rows and options.packed(p) != (mode in ("pack", "compare", "estimate"))] if rows else []

    def chosen_changed(self, _=None):
        self.name_buttons()
        rows = len(self.tree.selection())
        if not self.proc and not self.adding and not rows and self.only.get() == "1":
            self.status.set(f"Files with a problem: {len(self.problems)} of {len(self.items)}. Only the files that are shown will be processed.")
        elif not self.proc and not self.adding and self.items:
            self.status.set(f"{rows} of {len(self.items)} file(s) selected. Only these will be processed. Press Esc or click below the list to clear the selection." if rows else f"{len(self.items)} file(s) in the list. Nothing is selected, so all of them will be processed.")

    def name_buttons(self, count=None):
        """What will be worked on is on the button itself: a file is soon chosen by accident."""
        self.empty.place_forget() if self.items else self.empty.place(relx=.5, rely=.55, anchor="center")
        word = "selected" if count is not None or self.tree.selection() else "shown"
        for mode, (thing, text) in self.workers.items():
            n = len(self.chosen(mode)) if count is None else count
            if isinstance(thing, int):
                self.menu.entryconfigure(thing, label=text + (f" ({n} {word})" if n else ""))
            else:
                thing.configure(text=f"{text.split()[0]} {word} ({n})" if n else text)

    def begin(self, mode):
        """A button or the menu: the chosen files, or all of them if nothing is chosen."""
        new = self.packed_ones(mode) if mode in ("check", "unpack", "repair", "protect") and not self.proc and not self.adding else None
        if new is not None:
            if new:
                self.start(mode, new)
        elif self.fits(mode):
            self.start(mode, set(self.chosen(mode)) or None)

    def packed_ones(self, mode):
        """Photos were just compressed, and now their .fka files are meant: these are not in the list yet. None: there are none."""
        rows = set(self.tree.selection() or (self.tree.get_children() if self.only.get() == "1" else ()))
        if self.chosen(mode):
            return None
        made = [(p, z) for p, z in self.made.items() if p in self.items and (self.items[p][0] in rows if rows else not self.known(z)) and os.path.exists(z)]
        listed = set() if rows else {p for p in self.items if options.packed(p)}
        what = {"check": "Check", "unpack": "Restore", "repair": "Repair", "protect": "Add repair data to"}[mode]
        if not made:
            return None
        if not messagebox.askyesno(TITLE, f"{what} {'also ' if listed else ''}the packed files of {'the' if listed else 'these'} {len(made)} photo(s) or video(s){' that were just compressed' if listed else ''}?\n\nTheir .fka files are added to the list."
                                   + (f" If you choose No, only the {len(listed)} in the list are processed." if listed else "")):
            return listed
        for p, z in made:
            self.put(z, self.items[p][1] + os.path.splitext(z)[1])
        return listed | {z if z in self.items else self.names.get(system.loose(z), z) for _, z in made}

    def fits(self, mode):
        """Files are chosen, but not of the kind for this work: that must not mean the whole list."""
        if self.proc or self.adding or self.chosen(mode) or not self.tree.selection() and self.only.get() == "0":
            return True
        kind = "a photo or video that can be packed" if mode in ("pack", "compare", "estimate") else "a .fka file"
        messagebox.showinfo(TITLE, f"None of the selected files is {kind}.\n\nSelect others, or press Esc in the list to clear the selection. All files are then processed." if self.tree.selection() else f"None of the files that are shown is {kind}.\n\nTurn off \"Show only problems\" to work on the others.")
        return False

    def start(self, mode, only=None, sure=None):
        """`sure`: files can be saved in this folder."""
        if self.proc or self.adding or self.finding:
            return
        self.mend, self.matches, self.paused = ([], [], False)
        photos = mode in ("pack", "compare")
        folder = self.where()
        todo = {p: i for p, i in self.items.items() if options.packed(p) != photos and (only is None or p in only)}
        if not todo:
            self.nothing(mode, folder)
            return
        if folder and mode in ("pack", "unpack") and sure != folder:
            self.find_folder(folder, mode, lambda: self.start(mode, only, folder))
            return
        if mode == "pack":
            self.target, self.stayed, self.left_out = folder, [], []
            rows = set(self.tree.selection())
            for p, i in self.items.items():
                if options.packed(p) and (only is None or i[0] in rows):
                    away = self.target and not inside(p, self.target)
                    if away:
                        self.left_out.append(p)
                    if self.tree.set(i[0], "state") in ("", *PACKED):
                        self.tree.set(i[0], "state", PACKED[bool(away)])
        if mode == "pack" or self.hinted == "free" and mode != "check":
            self.tell_hint()
        fd, self.list = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
        with open(fd, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(f"{p}\t{i[1]}\n" for p, i in todo.items())
        args = [EXE, mode, "--lines", "--list", self.list] + (["-o", folder] if folder else [])
        if mode == "compare":  # drives without a Recycle Bin need no test: their originals stay
            args.append("--bin")
            self.states = tools.states(todo)
        args += [a for a in options.pack_arguments(self.set) if mode == "pack" or a not in options.pack_choices(self.set)] + (options.copy_rest(self.set) if mode == "pack" and folder else [])
        if self.set["remember"] == "1" and self.set["out"] != folder and not self.only_now:
            self.set["out"] = folder
            self.keep()
        try:
            self.proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                         encoding="utf-8", errors="replace", creationflags=HIDE)
        except OSError as e:
            options.gone(self.list)
            messagebox.showerror(TITLE, f"{system.FKA} can't be started: {e}")
            return
        if mode in ("pack", "unpack"):  # to go on after the program or the computer was closed
            try:
                os.makedirs(options.FOLDER, exist_ok=True)
                self.work = dict(mode=mode, folder=folder, files=[(p, i[1]) for p, i in todo.items()])
                self.note_work()
            except OSError:
                pass
        for p, i in todo.items():
            self.tree.item(i[0], values=(size(i[2]), "", "", "waiting"), tags=())
            self.results.pop(i[0], None)
        self.speed = progress.Speed()
        self.mode, self.began, self.total = mode, time.time(), sum(i[2] for i in todo.values())
        self.done = self.before = self.after = self.bad = self.good = self.skipped = self.kept = self.by_card = self.copied = self.binless = 0
        self.cards = []  # what each of several graphics cards did
        self.read_now, self.stayed_here, self.passed = {}, set(), [0, 0, 0]  # bytes of files in progress that are packed, and what became of them; files left as they are; the same sums of finished files, and bytes that needed no work
        self.parts, self.job, self.active = {}, set(todo), set()  # large files in progress: bytes done; all files in progress
        self.looks, self.last, self.fresh = {}, None, 0  # fresh: problems of this work
        self.count, self.rest, self.since = len(todo), 0, None  # time spent in pauses
        self.bar.configure(maximum=self.total, value=0)
        self.enable(False)
        threading.Thread(target=self.read, args=(self.proc,), daemon=True).start()
        if self.set["watch"] == "1" or self.watcher and self.watcher.winfo_exists():
            self.watch()

    def nothing(self, mode, folder):
        """Why this work can't begin, and what to do instead."""
        if self.hidden:
            if self.small:
                self.small.nothing("There is no .fka file here." if mode not in ("pack", "compare", "estimate") else "Everything here is already packed." if self.items else "There are no photos or videos here that can be compressed. To store a folder with other files, use Fotarka > Archive in one file.")
            return
        add = [("Add files...", self.add_files), ("Add folder...", self.add_folder)]
        if mode not in ("pack", "compare", "estimate"):
            text, ways = ("There is no .fka file in the list.\n\nThis works with packed files. They have the name of the photo or video followed by .fka, "
                          "and are next to the original, or in the folder that was chosen under \"Save in\"."), [("Add .fka files...", lambda: self.add_files(True)), add[1]]
        elif not self.items:
            text, ways = {"pack": "The list is empty.\n\nFirst add the photos and videos that you want to make smaller. You can also drop them onto the window.",
                          "compare": "The list is empty.\n\nFirst add the originals that you want to remove, or their folder. Fotarka tests that each one is packed and can be restored exactly. "
                                     f"Only then does it ask you and move them to the {system.BIN}.",
                          "estimate": "The list is empty.\n\nThis packs a few of your photos and videos to see how much smaller they get. Nothing is saved.\n\n"
                                      "Add some first. You can also search a whole folder without adding it, and then use \"Measure the savings\" there."}[mode], add + [("Search a folder...", self.overview)] * (mode == "estimate")
        elif mode == "pack" and folder:
            text, ways = (f"Everything in the list is already packed.\n\nCompress doesn't copy packed files to another folder. For a copy in {folder}, use Tools > Backup to a server or drive.",
                          [("Make a backup...", lambda: backup.Backups(self.root, EXE))])
        else:
            messagebox.showinfo(TITLE, "Everything in the list is already packed.")
            return
        k = style.ask(self.root, TITLE, text, [w[0] for w in ways])
        if k is not None:
            ways[k][1]()

    def tell_hint(self, kind="", text="", label="", action=None):
        """A line with a button over the progress bar. Nothing: it goes away."""
        self.hinted, self.hint_action = kind, action
        self.hint_text.configure(text=text)
        if kind:
            self.hint_button.configure(text=label)
            self.hint.pack(fill="x", pady=(0, 6), before=self.bar)
        else:
            self.hint.pack_forget()

    def hint_after_packing(self):
        """"Done" is soon taken for more than it is: for a full copy in the other folder, or for a disk that is freer now."""
        stayed = [p for p in self.stayed if not inside(p, self.target)] if self.target else []
        if n := len(stayed) + len(self.left_out):
            why = ([f"{len(self.left_out)} already packed"] if self.left_out else []) + ([f"{len(stayed)} can't be made smaller"] if stayed else [])
            self.tell_hint("copy", f"This is not a full copy: {n} of {len(self.job) + len(self.left_out)} file(s) were not saved in {self.target} ({', '.join(why)}). They are still where they were before. "
                           "To copy everything, make a backup" + (", or switch on \"Also copy files that don't get smaller\" in Options > Compressing." if stayed and self.set["copy_rest"] != "1" else "."), "Make a backup...", lambda: backup.Backups(self.root, EXE))
        elif self.good + self.skipped and self.set["offer_free"] != "1":
            self.tell_hint("free", "The originals are still there, so you haven't gained any disk space yet. You can remove them whenever you want. Every packed file is tested first, and you are asked.",
                           "Free up space...", lambda: self.start("compare", self.job))

    def read(self, proc):
        for line in proc.stdout:
            self.events.put(line.rstrip("\n").split("\t"))
        self.events.put(["finished", proc.wait()])

    def enable(self, on):
        for b in self.buttons[2:]:  # adding files is always possible: they wait
            b.configure(state="normal" if on else "disabled")
        self.stop_button.configure(state="disabled" if on else "normal")
        self.only_box.configure(state="normal" if on and self.problems else "disabled")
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
            self.status.set("Paused. Files in progress may take a moment to stop.")
        else:
            self.rest += time.time() - self.since
            self.since = None

    def note_work(self):
        """What to go on with, also what waits to be added."""
        if self.work and self.proc:
            try:
                options.write(self.unfinished, json.dumps(dict(self.work, later=self.later)))
            except (OSError, ValueError):
                pass

    def forget(self):
        self.work = None
        try:
            os.unlink(self.unfinished)
        except OSError:
            pass

    def tip_once(self):
        """Once, also for those who had Fotarka before there was a tip."""
        if self.set["tip"] != "1" and options.menu_there() and not self.proc:
            self.set["tip"] = "1"
            self.keep()
            first.Tip(self.root, HERE)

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
            try:
                left = [(p, place) for p, place in job["files"] if os.path.isfile(p) and not done(os.path.join(job["folder"], place) if job["folder"] else p)]
                later = [p for p in job.get("later", []) if os.path.exists(p)]
            except (KeyError, TypeError, ValueError, AttributeError):
                continue  # damaged
            wait = f"{len(later)} file(s) or folder(s) that you dropped in the meantime have not been added yet."
            if not left:
                if later and messagebox.askyesno(TITLE, wait + "\n\nAdd them now?"):
                    self.add(later)
                    return
            elif messagebox.askyesno(TITLE, f"{'Compressing' if job['mode'] == 'pack' else 'Restoring'} was not finished last time: {len(left)} of {len(job['files'])} file(s) are left." + (f"\n{wait}" if later else "") + "\n\nContinue now?"):
                self.folder.set(job["folder"])
                for p, place in left:
                    self.put(p, place)
                self.start(job["mode"], {p for p, _ in left})
                if later:
                    self.add(later)
                return

    def stop(self):
        if self.adding:
            self.cancel = True
        elif self.proc and self.proc.stdin and not self.proc.stdin.closed:
            if not self.closing:
                self.forget()  # stopped on purpose
            self.pause_button.configure(state="disabled")
            options.hush(self.proc)  # the program stops after the photos it is working on; a large file stops at once
            self.stop_button.configure(state="disabled")
            self.status.set("Stopping. Photos in progress are finished first" + (", others stop at once..." if self.large() else "..."))

    def large(self):
        """Files in progress that stop at once and begin again from the start: all but camera photos and JPEG."""
        return [p for p in self.active if p in self.parts or not options.plain(p).lower().endswith(WHOLE)]

    def trouble(self, *_):
        """An error that nobody expected. It is written down, and the window goes on."""
        log_error()
        self.status.set(f"Something went wrong, but the program continues. Details are in {os.path.join(options.FOLDER, 'errors.txt')}")

    def trouble_here(self, *error):
        """The same after a click. In another window than the main one, nobody would see the line at the bottom."""
        self.trouble()
        try:
            w = self.root.grab_current() or self.root.focus_get()
            w = w and w.winfo_toplevel()
        except (tk.TclError, KeyError):  # a list or menu that tkinter doesn't know
            w = None
        if w and w is not self.root and not self.telling:
            self.telling = True  # one message at a time
            try:
                messagebox.showerror(TITLE, f"Something went wrong: {error[1]}\n\nThe program continues. Details are in {os.path.join(options.FOLDER, 'errors.txt')}", parent=w)
            finally:
                self.telling = False

    def poll(self):
        """Whatever goes wrong here, the next look comes: otherwise the window would stand still for ever."""
        try:
            self.hwnd = dnd.still_accept(self.root, self.dropped.put, self.hwnd)
            while not self.dropped.empty():
                paths = self.dropped.get()
                if not self.dragging:  # not our own files
                    self.add(paths)
            self.take_events()
            if self.closing and not self.proc:
                return  # the window is gone
            if self.proc and not self.closing and not self.paused and str(self.stop_button["state"]) == "normal":
                self.progress()
            self.visible()
        except Exception:
            self.trouble()
        self.root.after(150 if self.events.empty() else 1, self.poll)

    def take_events(self):
        """For a moment only: the window must answer in between, however much there is to show."""
        end = time.time() + .1
        while not self.events.empty() and time.time() < end:
            e = self.events.get()
            try:
                self.handle(e)
            except Exception:
                if self.closing and not self.proc:
                    return
                self.trouble()
                if e[0] == "finished":
                    self.enable(True)
            if self.closing and not self.proc:
                return
        self.follow()

    def so_far(self):
        """Bytes that were packed until now, what became of them, and the bytes of all that is to be packed."""
        now = self.read_now.values()
        return self.passed[0] + sum(a for a, _ in now), self.passed[1] + sum(b for _, b in now), self.total - self.passed[2]

    def progress(self):
        spent = time.time() - self.began - self.rest
        done = self.done + sum(self.parts.values())
        speed = self.speed.text(spent, done)
        text = f"{self.good + self.bad + self.skipped + self.kept} of {self.count} files   elapsed {clock(spent)}" + (f"   {speed}" if speed else "")
        self.bar.configure(value=done)
        if done:
            text += f"   about {clock(spent * (self.total - done) / done)} left"
            read, made, whole = self.so_far()
            if self.mode == "pack" and read:
                text += f"   {size(read)} -> {size(made)} ({100 * made / read:.1f}%), about {size(int(made / read * whole))} in the end"
        self.status.set(text + (f"   {len(self.later)} more to add afterwards" if self.later else ""))

    def handle(self, e):
        if e[0] == "picture":
            _, row, side, image = e
            self.making = False
            if image and side == self.side and self.tree.exists(row):
                self.pictures[row] = ImageTk.PhotoImage(image)
                self.tree.item(row, image=self.pictures[row])
        elif e[0] == "place":
            self.placing = False
            if e[1] != self.where():
                self.look_place()
            elif e[2] != "there" or str(self.place_line["style"]) == "Warn.TLabel":
                self.place_line_now(e[2])
        elif e[0] == "found":
            for p, place, n in e[1]:
                self.add_one(p, place, n)
            self.status.set(f"Reading the folders: {len(self.items)} file(s) so far. Click Stop to cancel.")
        elif e[0] == "added":
            self.added(e[1], e[2])
        elif e[0] in ("begin", "part", "healed", "look", "ok", "fail", "skip", "keep", "mend") and e[1] not in self.job:
            pass  # not a file of this work
        elif e[0] == "look":
            self.looks[e[1]] = e[2] if self.mode == "repair" else "this file is empty (0 bytes)" if "empty" in e[2] else e[2].replace("it is", "this is", 1) if e[2].startswith("it is not") else f"this {'video' if is_video(e[1]) else 'photo'} looks damaged: {e[2]}"
        elif e[0] == "begin":
            self.active.add(e[1])
            self.tree.set(self.items[e[1]][0], "state", "working...")
        elif e[0] == "part":
            row, _, n = self.items[e[1]]
            self.parts[e[1]] = min(max(int(e[2]), self.parts.get(e[1], 0)), n)
            if len(e) > 4 and self.mode == "pack":
                self.read_now[e[1]] = int(e[3]), int(e[4])
            self.tree.set(row, "state", f"working: {100 * self.parts[e[1]] // max(n, 1)}%")
        elif e[0] == "healed":
            self.looks[e[1]] = "the .fka file is damaged: repair it (Tools)"
        elif e[0] in ("ok", "fail", "skip", "keep", "mend"):
            row, _, n = self.items[e[1]]
            self.parts.pop(e[1], None)
            self.active.discard(e[1])
            self.done += n
            self.read_now.pop(e[1], None)
            packed = (int(e[2]), int(e[3])) if e[0] == "ok" else (n, n) if e[0] == "keep" else None
            self.passed = [self.passed[0] + packed[0], self.passed[1] + packed[1], self.passed[2]] if packed else [*self.passed[:2], self.passed[2] + n]
            look, old = self.looks.pop(e[1], None), self.problems.get(e[1])
            # What was said about an original stays true when it is only compared, or when it was packed before.
            if not look and old and old[0] == "warn" and (self.mode == "compare" or e[0] == "skip" and self.mode == "pack"):
                look = old[1]
            self.bar.configure(value=self.done)
            if e[0] == "ok":
                a, b = int(e[2]), int(e[3])
                self.good, self.before, self.after = self.good + 1, self.before + a, self.after + b
                word = {"pack": "Compressed, checked", "unpack": "Restored exactly", "check": "OK, can be restored exactly", "repair": f"Repaired completely, {b} place(s)",
                        "protect": "Repair data added", "compare": "Packed, can be restored exactly"}[self.mode]
                if self.mode == "pack":
                    self.made[e[1]] = e[5]
                    if len(e) > 6:
                        self.by_card, word = self.by_card + 1, "Compressed by the graphics card, checked"
                if self.mode in ("pack", "compare"):
                    self.results[row] = (b, b / a)
                elif self.mode != "check" and self.mode != "repair":
                    self.results[row] = (b, -1)
                if self.mode == "compare":
                    self.matches.append((e[1], a, b, self.states.get(e[1]), look, e[5], tools.states(e[5:6]).get(e[5])))
                self.tree.item(row, values=(size(a), size(b) if self.mode not in ("check", "repair") else "", f"{100 * b / a:.1f}%" if self.mode in ("pack", "compare") else "",
                                            f"{word} ({e[4]} s)" + (f", but {look}" if look else "")), tags=("warn" if look else "good",))
            elif e[0] == "skip":
                self.skipped += 1
                if self.mode == "pack":
                    self.made[e[1]] = e[2].removesuffix(" already exists.")
                self.tree.item(row, values=(size(n), "", "", {"repair": "not damaged", "protect": "already has repair data"}.get(self.mode, "already done") + (f", but {look}" if look else "")), tags=("warn",) if look else ())
            elif e[0] == "keep":
                self.kept += 1
                self.binless += self.mode == "compare" and "has no Recycle Bin" in e[2]
                copied = len(e) > 3  # to the folder for packed files, as it is
                self.copied += copied
                if not copied:
                    self.stayed_here.add(e[1])
                    if self.mode == "pack":
                        self.stayed.append(e[1])
                still = old if self.mode == "compare" and not look else None  # it was not solved by looking
                self.tree.item(row, values=(size(n), "", "", (f"{look[0].upper()}{look[1:]}" + ("" if "empty" in look else ". Left as it is") + (", copied unchanged" if copied else "") if look else ("original stays: " if self.mode == "compare" else "left as it is: ") + ((f"{e[2][0].lower()}{e[2][1:]}".split(", so")[0] if "not supported" in e[2] else "can't be made smaller") + (", already copied" if copied and len(e) > 4 else ", copied unchanged" if copied else ", not copied" if self.target and not inside(e[1], self.target) else "") if self.mode == "pack" else e[2])) + (f"; before: {still[1]}" if still else "")), tags=("warn",) if look else (still[0],) if still else ())
            else:
                self.bad += 1
                if e[0] == "mend":
                    self.mend.append(e[1])
                self.tree.item(row, values=(size(n), "", "", e[2]), tags=("bad",))
            if e[0] in ("fail", "mend"):
                self.problem(e[1], "bad", e[2])
            elif look:
                self.problem(e[1], "warn", look)
            elif old and not (e[0] == "keep" and self.mode == "compare"):
                self.problem(e[1])
            self.fresh += e[1] in self.problems and (self.mode != "compare" or e[0] != "keep")
            self.newest = row
        elif e[0] == "card":
            self.cards.append((e[1], int(e[2])))
        elif e[0] == "drag":
            self.drag_ready(*e[1:])
        elif e[0] == "finished":
            self.follow()
            self.proc = None
            try:
                options.gone(self.list)
            except OSError:
                pass
            if self.closing:
                self.leave()  # what is left stays noted for next time
                return
            self.forget()
            self.active = set()
            self.enable(True)
            left = self.count - self.good - self.bad - self.skipped - self.kept
            for p in self.job:
                row = self.items[p][0]
                if self.tree.set(row, "state") == "waiting" or self.tree.set(row, "state").startswith("working"):
                    tag, text = self.problems.get(p, ("", ""))
                    self.tree.item(row, values=(*self.tree.item(row, "values")[:3], "not done" + (f"; before: {text}" if text else "")), tags=(tag,) if tag else ())
            self.parts = {}
            text = f"Done in {clock(time.time() - self.began - self.rest)}: {self.good} OK, {self.bad} failed" + (f", {self.skipped} already done" if self.skipped else "") + (f", {self.copied} copied unchanged" if self.copied else "") + (f", {self.kept - self.copied} left as they are" if self.kept > self.copied else "") + (f", {left} not done" if left else "")
            if self.mode == "pack" and self.before:
                text += f".  {size(self.before)} -> {size(self.after)} ({100 * self.after / self.before:.1f}%), {size(self.before - self.after)} smaller"
                if self.set["gpu"] == "1":
                    text += f".  The graphics card packed {self.by_card or 'none'} of them" if len(self.cards) < 2 or not self.by_card else ".  Packed by " + ", ".join(f"{n}: {k}" for n, k in self.cards)
            warned = self.fresh - self.bad
            self.status.set(text + (f".  {warned} need{'s' if warned == 1 else ''} your attention" if warned > 0 else ""))
            if self.sorting:
                self.arrange()
            if self.only.get() == "1":
                self.filter() if self.problems else self.count_problems()
                self.status.set(text)
            elif self.fresh:  # the first one, and not the end of the list
                first = next((r for r in self.tree.get_children() if self.tags(r)), None)
                if first:
                    self.tree.see(first)
            self.root.after(50, self.finished)

    def finished(self):
        self.following = True  # there may be a question now
        try:
            self.follow_up()
        finally:
            self.following = False
        if self.later and not self.proc:  # dropped while it worked
            paths, self.later = self.later, []
            self.before_adding = self.status.get() + ".  Now "
            self.add(paths)

    def follow_up(self):
        """What may follow on the work that was just done."""
        self.name_buttons()
        if self.mode == "pack":
            self.hint_after_packing()
        if self.mode == "compare":
            matches, self.matches = self.matches, []
            gone = tools.free_space(self, matches, self.bad, self.kept - self.binless, self.binless)
            for p in gone:
                self.problems.pop(p, None)
                self.tree.item(self.items.pop(p)[0], values=("", "", "", f"original in the {system.BIN}"), tags=())
            self.count_problems()
            self.name_buttons()
            if gone:
                self.status.set(f"{len(gone)} original(s), {size(sum(m[1] for m in matches if m[0] in gone))}, are now in the {system.BIN}.")
        elif self.mode == "check" and self.mend:
            mend, self.mend = set(self.mend), []
            if messagebox.askyesno(TITLE, f"{len(mend)} damaged file(s) can be repaired completely with their repair data.\n\nRepair them now?"):
                self.start("repair", mend)
        elif self.mode == "pack" and self.set["offer_free"] == "1" and self.good + self.skipped and not self.ended_early():
            self.start("compare", self.job)  # not what else is in the list

    def ended_early(self):
        return self.count > self.good + self.bad + self.skipped + self.kept

    def close(self):
        if self.helper:
            options.hush(self.helper)
        if not self.proc:
            if self.hub.busy() and not messagebox.askyesno(TITLE, "Files from a phone or camera are still arriving, or being packed or copied.\n\nStop and close? What hasn't arrived is sent the next time. Files that arrived are safe."):
                return
            self.leave()
        elif not self.closing and messagebox.askyesno(TITLE, self.close_text()):
            self.closing = True
            self.stop()

    def close_text(self):
        large = self.large()
        percent = lambda p: 100 * self.parts.get(p, 0) // max(self.items[p][2], 1)
        text = "Stop and close?\n\nPhotos in progress are finished first." if len(large) < len(self.active) or not large else "Stop and close?"
        if large:
            text += f"\n\n{len(large)} file(s) in progress stop at once: large files, videos, and pictures such as PNG. Their progress is lost, and they start again from the beginning:\n"
            text += "\n".join(f"  {os.path.basename(p)} ({percent(p)}%)" for p in large[:5]) + (f"\n  and {len(large) - 5} more" if len(large) > 5 else "")
        text += "\n\nThe program can continue with the rest next time." if self.mode in ("pack", "unpack") else "\n\nThe rest is not remembered, so start this work again next time."
        return text + (f"\n\n{len(self.later)} file(s) or folder(s) that you dropped have not been added yet" + (", but they are remembered too." if self.work else ". Add them again next time.") if self.later else "")

    # -- dragging files to other programs
    def pressed(self, e):
        row = self.tree.identify_row(e.y)
        self.press = (e.x, e.y, row) if row and self.tree.identify_region(e.x, e.y) in ("tree", "cell") else None
        if not row and self.tree.identify_region(e.x, e.y) == "nothing":
            self.tree.selection_set()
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
        if not dnd.OUT:
            self.status.set(f"Dragging files out of this window doesn't work on {system.NAME} yet. Use Restore, or right-click a file and choose Show in folder.")
            return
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
            options.gone(name)
            self.status.set(f"{system.FKA} can't be started: {e}")
            return
        total = sum(self.items[p][2] for p in todo)
        self.status.set(f"Restoring {len(todo)} file(s), {size(total)}, for the other program. Keep holding the mouse button, or drag again when they are ready.")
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
        options.gone(name)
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
            self.status.set("The files are ready. You can drag them now.")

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
            self.status.set("These files are no longer there.")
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
        if path and folders.is_archive(path):
            folders.Contents(self.root, EXE, self.set, path)
        elif path and is_video(path):
            try:
                if not options.packed(path):
                    system.open_file(path)
                elif WINDOWS:
                    subprocess.Popen([OPENER, path])
                else:
                    self.play(path)
            except OSError as e:
                messagebox.showerror(TITLE, f"This video can't be opened: {e}")
        elif path:
            Viewer(self.root, [p for p in self.items if not is_video(p) and not folders.is_archive(p)], path)


    def play(self, path):
        """Linux: a packed video is restored to a temporary place, and opens in the program that the desktop uses for it."""
        name = os.path.basename(options.plain(path))
        self.status.set(f"Restoring {name} to open it...")
        said = queue.Queue()

        def work():
            try:
                place = desktop.for_now()
                r = subprocess.run([EXE, "unpack", "-o", place, path], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace")
                out = os.path.join(place, name)
                if r.returncode or not os.path.isfile(out):
                    said.put(f"{name} can't be opened: " + ((r.stderr or r.stdout).strip().split("\n")[-1] or "it can't be restored"))
                    return
                os.chmod(out, 0o400)  # changes in a temporary copy would be lost
                system.open_file(out)
                said.put(f"Opened a temporary copy of {name}.")
            except OSError as e:
                said.put(f"{name} can't be opened: {e.strerror or e}")

        def look():
            if said.empty():
                self.root.after(100, look)
            else:
                self.status.set(said.get())
        threading.Thread(target=work, daemon=True).start()
        look()


class Viewer(tk.Toplevel):
    """Shows the camera's preview picture. Left and Right change the photo."""
    def __init__(self, root, paths, path):
        super().__init__(root, background="#111")
        self.paths, self.at, self.image = paths, paths.index(path), None
        self.got, self.busy, self.shown = queue.Queue(), None, None  # what was read, the photo that is being read, and the one on the screen
        self.timers = []
        self.geometry("1100x760")
        self.label = tk.Label(self, background="#111", foreground="#ccc")
        self.label.pack(fill="both", expand=True)
        self.bind("<Left>", lambda e: self.move(-1))
        self.bind("<Right>", lambda e: self.move(1))
        self.bind("<Escape>", lambda e: self.destroy())
        self.label.bind("<Configure>", lambda e: self.draw())
        style.near(self, root)
        self.load()

    def move(self, step):
        self.at = (self.at + step) % len(self.paths)
        self.load()

    def load(self):
        path = self.paths[self.at]
        self.title(f"{os.path.basename(path)}  ({self.at + 1} of {len(self.paths)})")
        if not self.busy:  # one at a time: with the key held down, those in between are left out
            self.busy = path
            threading.Thread(target=self.read, args=(path,), daemon=True).start()
            self.timers = [self.after(300, self.still)]
            self.look()

    def look(self):
        if self.got.empty():
            self.timers = [*self.timers[:1], self.after(20, self.look)]
        else:
            self.loaded(*self.got.get())

    def read(self, path):
        """In the background: a large photo from a slow drive takes a while."""
        try:
            image, text = preview(path), ""
        except (OSError, ValueError) as e:
            image, text = None, str(e)
        except Exception as e:
            log_error()
            image, text = None, f"This photo can't be shown: {e}"
        self.got.put((path, image, text))

    def destroy(self):
        for t in self.timers:
            self.after_cancel(t)
        super().destroy()

    def still(self):
        if self.busy and self.shown != self.paths[self.at]:
            self.image = None
            self.label.configure(image="", text="Loading...")

    def loaded(self, path, image, text):
        self.busy = None
        if path != self.paths[self.at]:
            self.load()
            return
        self.shown, self.image = path, image
        if not image:
            self.label.configure(image="", text=text)
        self.draw()

    def draw(self):
        w, h = self.label.winfo_width(), self.label.winfo_height()
        if self.image and w > 10 and h > 10:
            k = min(w / self.image.width, h / self.image.height)
            self.photo = ImageTk.PhotoImage(self.image.resize((max(1, int(self.image.width * k)), max(1, int(self.image.height * k)))))
            self.label.configure(image=self.photo, text="")


def job(ident):
    """Work that Windows or "Run now" started. A window opens only when something is wrong."""
    r = jobs.run(EXE, ident)
    if r and r[1] and not os.environ.get("FOTARKA_SETTINGS"):
        root = tk.Tk()
        root.withdraw()
        system.icon(root, HERE)
        root.attributes("-topmost", True)
        more = f"\n... and {len(r[1]) - 6} more" if len(r[1]) > 6 else ""
        if messagebox.askyesno("Fotarka: result of a task", f"Result: {r[0]}\n\n" + "\n".join(r[1][:6]) + more + "\n\nOpen the full report?", icon="warning", parent=root):
            system.open_file(r[2])


def no_schedule(root):
    """Tells the user that tasks of an older version no longer start by themselves."""
    box = []
    threading.Thread(target=lambda: box.append(jobs.switch_off()), daemon=True).start()

    def look():
        if not box:
            root.after(500, look)
        elif box[0]:
            names = "\n".join(f"{jobs.text(j)}: {', '.join(j['folders'])}" for j in box[0][:5]) + (f"\n... and {len(box[0]) - 5} more" if len(box[0]) > 5 else "")
            messagebox.showwarning(TITLE, "These tasks no longer start by themselves:\n\n" + names + "\n\nMicrosoft Defender blocks unsigned programs that use scheduled tasks, so this version of Fotarka doesn't use them. "
                                   "To run a task, open Tools > Saved tasks, select it, and click \"Run now\".", parent=root)
    root.after(1500, look)


def begin(args):
    """--do MODE --list FILE: from the right-click menu. Otherwise files and folders to add."""
    if args == ["--view"]:  # Linux: started from the menu, without a file
        args = []
    jobs.take_over()
    threading.Thread(target=options.tidy if WINDOWS else lambda: (options.tidy(), desktop.tidy()), daemon=True).start()
    root = tk.Tk()
    if system.MAC:  # files that are opened in the Finder are told after the start
        root.withdraw()
        came, app = [], None
        desktop.opened(root, lambda paths: came.extend(paths) if app is None else look_into(app, paths))
        end = time.time() + (.6 if not args and getattr(sys, "frozen", False) else 0)
        while time.time() < end and not came:
            root.update()
            time.sleep(.02)
        if came:
            args = ["--view", *came]
        else:
            root.deiconify()
    hidden = args[:1] == ["--do"] and len(args) >= 4 or args[:1] in (["--open"], ["--view"]) and len(args) > 1
    if hidden:
        root.withdraw()
    app = App(root, hidden)
    if args[:1] == ["--do"] and len(args) >= 4:
        try:
            with open(args[3], encoding="utf-8") as f:
                paths = list(dict.fromkeys(filter(None, f.read().split("\n"))))
            os.unlink(args[3])
        except OSError:
            paths = []
        paths = [p for p in paths if os.path.exists(p)]
        if args[1] == "join":
            if paths := [p for p in paths if os.path.isfile(p)]:
                app.join(paths)
            small.alone(app)
            root.mainloop()
            return
        if args[1] == "add":
            if paths:
                app.join_known(paths)
            small.alone(app)
            root.mainloop()
            return
        if args[1] == "archive":
            for p in filter(os.path.isdir, paths):
                app.archive(p)
            small.alone(app)
            root.mainloop()
            return
        app.small = small.Small(app, args[1])
        small.alone(app)
        app.add(paths)
        root.after(200, lambda: app.when_added(lambda: app.start(args[1])))
    elif args[:1] == ["--view"] and len(args) > 1:  # Linux: a double-click
        look_into(app, args[1:])
    elif args[:1] == ["--open"] and len(args) > 1:
        folders.Contents(root, EXE, app.set, args[1])
        small.alone(app)
    elif args:
        app.add(args)
    elif first.needed():
        root.after(200, app.first_setup)
    else:
        root.after(300, lambda: (app.unfinished_work(), app.tip_once(), no_schedule(root)))
    root.mainloop()


def look_into(app, paths):
    """A double-click on a file, or several files that were opened with Fotarka."""
    path = os.path.abspath(paths[0])
    if len(paths) > 1 or not options.packed(path) or not os.path.isfile(path):
        app.show()
        app.add(paths)
    elif folders.is_archive(path):
        folders.Contents(app.root, EXE, app.set, path)
        small.alone(app)
    elif is_video(path):
        app.show()
        app.add([path])
        app.when_added(lambda: app.play(path))
    else:  # the other photos of this folder come with the arrow keys
        beside = sorted((e.path for e in os.scandir(os.path.dirname(path)) if options.packed(e.name) and not is_video(e.name) and (e.path == path or options.plain(e.name).lower().endswith(PHOTOS))), key=str.lower)
        Viewer(app.root, beside if path in beside else [path], path)
        small.alone(app)


def main():
    if sys.argv[1:2] == ["--job"] and len(sys.argv) > 2:
        job(sys.argv[2])
    elif sys.argv[1:2] == ["--lightroom"] and len(sys.argv) > 4:
        plugin.main(EXE, os.path.join(HERE, "app.ico"), sys.argv[2:5])
    elif sys.argv[1:2] == ["--goodbye"]:  # the uninstaller
        jobs.remove_tasks()
        tools.plugin_remove(sys.executable)
    elif sys.argv[1:2] == ["--machine-path"] and len(sys.argv) > 2:  # with administrator rights
        sys.exit(versions.machine_path(sys.argv[2]))
    else:
        begin(sys.argv[1:])


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        log_error()
        if sys.argv[1:2] not in (["--job"], ["--goodbye"], ["--machine-path"]):  # nobody is there to read it
            text = f"Fotarka can't go on: {e}\n\nDetails are in {os.path.join(options.FOLDER, 'errors.txt')}"
            if WINDOWS:
                ctypes.windll.user32.MessageBoxW(None, text, TITLE, 0x10)
            else:
                print(text, file=sys.stderr)
                desktop.alarm(TITLE, text)
        sys.exit(1)
