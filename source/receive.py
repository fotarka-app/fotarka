"""The window that receives files from the iPhone and iPad app, and from a camera. phone.py and camera.py do the work."""
import collections, os, queue, sys, threading, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
from PIL import ImageTk
import backup, camera, phone, progress, qr, style, system
from tools import Tip, Window

size = style.size
KEEP = {"fka": "Packed .fka files (smaller, can be restored exactly)", "plain": "The original files, unchanged"}
TWICE = ", in both folders"
NOWHERE = "nowhere: received files are only in the folder above"
TITLE = "Receive from a phone or camera"
SAID = {"here": "A camera is connected.", "gone": "The camera isn't connected now. What it sent is here.",
        "hidden": "The camera sends, and the connection is encrypted.", "open": "The camera sends, but the connection isn't encrypted. Switch \"Secure Protocol\" on in the camera.",
        "wrong": "A camera tried to connect with a wrong user name or password. Compare both with the ones above.",
        "secure": "A camera connected, but the encryption didn't work. Set \"Root Certificate Error\" to \"Connect\" in the camera."}


def first_folder():
    home = os.path.expanduser("~")
    return os.path.join(next((p for p in (os.path.join(home, "Pictures"), home) if os.path.isdir(p))), "From my phone")


class Hub:
    """The receiving itself. It belongs to the program, not to the window, so that it can go on when the window is closed."""
    def __init__(self, root, exe):
        self.root, self.exe, self.server, self.error, self.window, self.said = root, exe, None, "", None, queue.SimpleQueue()
        self.values, self.phones = phone.settings()
        self.values["folder"] = self.values["folder"] or first_folder()
        self.here, self.files, self.total, self.came, self.saved, self.looked, self.now = collections.Counter(), [], 0, 0, 0, 0, ""
        self.problems, self.timer, self.last, self.twice, self.copies = [], None, 0, set(), 0
        self.camera = ""  # what was heard last about a camera
        if self.values["always"]:
            root.after(1500, self.start)

    def start(self):
        if not self.server:
            try:
                self.server, self.error = phone.Server(self.exe, self.values, self.phones, lambda *a: self.said.put(a), os.environ.get("FOTARKA_LISTEN")), ""
            except OSError as e:
                self.error = f"This computer can't receive anything now: {e}"
        if not self.timer:
            self.look()

    def stop(self):
        if self.timer:
            self.root.after_cancel(self.timer)
        s, self.server, self.timer = self.server, None, None
        self.here.clear()
        self.now = ""
        if s:
            s.close()

    def busy(self):
        """Is something arriving, or being packed, checked or copied?"""
        return bool(self.server and (self.server.busy or self.server.packs or self.server.second.now or any(l.files for l in list(self.server.links))))

    def look(self):
        news = False
        for _ in range(5000):
            try:
                what, *a = self.said.get_nowait()
            except queue.Empty:
                break
            news = True
            if what == "bytes":
                self.total += a[0]
                self.last = time.monotonic()
            elif what == "connected":
                self.here[a[0]] += 1
            elif what == "gone":
                self.here[a[0]] -= 1
                self.here = +self.here
                self.now = self.now if self.here else ""
            elif what == "coming":
                self.now = a[1]
            elif what == "file":
                name, path, full, sent, how = a
                self.files.append((name, path, full, sent, how))
                self.came += how != "have"
                if self.window:
                    self.window.add(len(self.files) - 1)
            elif what == "smaller":
                self.saved += a[1] - a[2]
                if self.window:
                    self.window.smaller(a[0], a[2])
            elif what == "copied":
                self.twice.update((a[0], a[0] + ".fka") if a[1] else ())
                self.copies += bool(a[1])
                if self.window:
                    self.window.copied(a[0])
            elif what == "camera":
                self.camera = a[0]
            elif what == "looking":
                self.looked = a[0]
            elif what == "paired" and self.window:
                self.window.paired(a[0])
            elif what == "network":
                if self.window:
                    self.window.obstacle(a[0])
            elif what == "problem":
                self.problems.append(a[0])
                if self.window:
                    self.window.trouble(a[0])
        if self.window:
            self.window.refresh(news)
        self.timer = self.root.after(150, self.look)

    def show(self):
        if self.window:
            self.window.deiconify()
            self.window.lift()
        else:
            self.window = Receive(self)


class Receive(Window):
    def __init__(self, hub):
        super().__init__(hub.root, TITLE, "900x700")
        self.hub, self.speed, self.began, self.code, self.picture, self.looking = hub, progress.Speed(), time.monotonic(), "", None, None
        self.about = None
        self.minsize(760, 560)
        self.status = ttk.Label(self.body, font=(style.FONT, system.points(13)))
        self.status.live = True
        progress.turn(self.status, hub.busy)
        self.status.pack(anchor="w")
        self.more = ttk.Label(self.body, style="Grey.TLabel")
        self.more.live = True
        self.more.pack(anchor="w", pady=(0, 6))

        # -- what stands in the way
        self.wall = ttk.Frame(self.body)
        self.wall_text = ttk.Label(self.wall, style="Warn.TLabel", justify="left", wraplength=640)
        self.wall_text.live = True
        self.wall_text.pack(side="left", fill="x", expand=True)
        self.wall_open = ttk.Button(self.wall, text="Open Windows settings...")
        self.wall_open.pack(side="right", padx=(12, 0))

        # -- pairing
        self.pairing = ttk.Frame(self.body)
        self.square = tk.Label(self.pairing, background="#ffffff", borderwidth=0)
        self.square.access_name = "QR code to scan with the phone"
        self.square.pack(side="left", padx=(0, 16), pady=6)
        right = ttk.Frame(self.pairing)
        right.pack(side="left", fill="both", expand=True, pady=6)
        ttk.Label(right, text="Pair a device", font=(style.FONT, system.points(13))).pack(anchor="w")
        ttk.Label(right, justify="left", wraplength=440, text="1.  Connect it to the same Wi-Fi as this computer, or connect this computer to its personal hotspot.\n"
                  "2.  Open Fotarka on it, and choose \"Scan the code\".\n3.  Point it at this square.\n\n"
                  "This is done once for each device. The code works a single time, and for ten minutes. Everything that is sent is encrypted.").pack(anchor="w", pady=(6, 8))
        if system.WINDOWS:
            ttk.Label(right, style="Grey.TLabel", justify="left", wraplength=440, text="If Windows asks whether networks may access this app, choose Allow. Otherwise the phone can't reach this computer. Only devices that you paired get in.").pack(anchor="w")
        row = ttk.Frame(right)
        row.pack(anchor="w", pady=(8, 0))
        ttk.Button(row, text="Copy the code as text", command=self.copy).pack(side="left")
        self.hide = ttk.Button(row, text="Close the code", command=self.unpair)
        self.hide.pack(side="left", padx=6)

        # -- where they go
        self.where = row = ttk.Frame(self.body)
        row.pack(fill="x", pady=(4, 2))
        ttk.Label(row, text="Save in:").pack(side="left")
        self.folder = tk.StringVar(self, hub.values["folder"])
        e = ttk.Entry(row, textvariable=self.folder, state="readonly")
        e.access_name = "Folder for received files"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.folder)
        ttk.Button(row, text="Choose...", command=self.choose).pack(side="left")
        known = ttk.Menubutton(row, text="Favourites and recent")
        self.known = tk.Menu(known, tearoff=False, postcommand=self.fill_known)
        known.configure(menu=self.known)
        known.pack(side="left", padx=(6, 0))
        ttk.Button(row, text="Open", command=lambda: self.hub.server and self.hub.server.there() and system.open_file(self.folder.get())).pack(side="left", padx=(6, 0))
        row = ttk.Frame(self.body)
        row.pack(fill="x", pady=2)
        ttk.Label(row, text="Also copy to:").pack(side="left")
        self.second = tk.StringVar(self)
        e = ttk.Entry(row, textvariable=self.second, state="readonly")
        e.access_name = "Second folder for received files"
        e.pack(side="left", fill="x", expand=True, padx=6)
        style.path_field(e, self.second)
        ttk.Button(row, text="Choose...", command=self.choose_second).pack(side="left")
        self.no_second = ttk.Button(row, text="Don't copy", command=self.stop_second)
        self.no_second.pack(side="left", padx=(6, 0))
        row = ttk.Frame(self.body)
        row.pack(fill="x", pady=(0, 2))
        self.both = tk.StringVar(self, str(hub.values["both"]))
        self.both_box = ttk.Checkbutton(row, text="The phone may only delete what is in both folders", variable=self.both, onvalue="1", offvalue="0")
        self.both_box.pack(side="left")
        self.copying = ttk.Label(row, style="Grey.TLabel", anchor="e")
        self.copying.live = True
        self.copying.pack(side="right", fill="x", expand=True, padx=(12, 0))
        self.copying.bind("<Configure>", lambda e: self.copying.configure(wraplength=max(200, e.width - 4)))
        row = ttk.Frame(self.body)
        row.pack(fill="x", pady=2)
        ttk.Label(row, text="Keep:").pack(side="left")
        self.keep = tk.StringVar(self, hub.values["keep"])
        for k, text in KEEP.items():
            ttk.Radiobutton(row, text=text, value=k, variable=self.keep).pack(side="left", padx=(6, 6))
        self.sort = tk.StringVar(self, phone.SORTS[hub.values["sort"]])
        c = ttk.Combobox(row, textvariable=self.sort, values=list(phone.SORTS.values()), state="readonly", width=24)
        c.access_name = "How received files are sorted"
        c.pack(side="right")
        row = ttk.Frame(self.body)
        row.pack(fill="x", pady=2)
        self.also = ttk.Label(row, style="Grey.TLabel")
        self.also.pack(side="left")
        ttk.Button(row, text="Add a folder...", command=self.add_also).pack(side="right")
        self.clear_also = ttk.Button(row, text="Only this folder", command=lambda: self.change(also=[]))
        self.clear_also.pack(side="right", padx=6)

        # -- what came
        self.tree = self.table(self.body, (("Device", 130), ("Original", 90), ("Sent", 90), ("Result", 215)), ("File", 315), 4, "browse")
        self.tip = Tip(self.tree, lambda row, column: self.hub.files[int(row)][1] if column == "#0" else "")
        self.tree.bind("<Double-1>", lambda e: self.reveal())
        for k in range(max(0, len(hub.files) - 500), len(hub.files)):
            self.add(k)
        self.wrong = ttk.Label(self.body, style="Warn.TLabel", wraplength=840, justify="left")
        self.wrong.live = True
        self.wrong.pack(anchor="w")

        # -- devices
        row = self.row()
        self.device = tk.StringVar(self)
        ttk.Label(row, text="Paired devices:").pack(side="left")
        self.devices = ttk.Combobox(row, textvariable=self.device, state="readonly", width=32)
        self.devices.access_name = "Paired devices"
        self.devices.pack(side="left", padx=6)
        self.forget = ttk.Button(row, text="Remove...", command=self.remove)
        self.forget.pack(side="left")
        ttk.Button(row, text="Pair a device...", command=self.pair).pack(side="left", padx=6)
        row = self.row()
        self.always = tk.StringVar(self, str(hub.values["always"]))
        ttk.Checkbutton(row, text="Receive whenever Fotarka is open, also without this window", variable=self.always, onvalue="1", offvalue="0").pack(side="left")
        self.lens = ttk.Button(row, text="Camera...", command=self.camera)
        self.lens.pack(side="left", padx=12)
        ttk.Button(row, text="Close", command=self.destroy).pack(side="right")

        for var, do in ((self.keep, lambda: dict(keep=self.keep.get())), (self.sort, lambda: dict(sort=next(k for k, v in phone.SORTS.items() if v == self.sort.get()))),
                        (self.always, lambda: dict(always=int(self.always.get()))), (self.both, lambda: dict(both=int(self.both.get())))):
            style.follow(self, var, lambda *_, do=do: self.change(**do()))
        self.protocol("WM_DELETE_WINDOW", self.destroy)
        hub.start()
        self.show_second()
        self.list_devices()
        self.ask_windows()
        if hub.phones or hub.values["camera"]:
            self.refresh(True)
        else:
            self.pair()

    def change(self, **values):
        if self.hub.server:
            self.hub.server.change(**values)
        else:
            self.hub.values.update(values)
        self.show_also()

    def camera(self):
        """The window about the camera, once."""
        if self.about and self.about.winfo_exists():
            self.about.lift()
        else:
            self.about = Camera(self)

    # -- the network
    def ask_windows(self):
        """Does Windows let a phone in? Looked at again and again, because it is changed while this window is open."""
        said, program = self.hub.said, sys.executable
        if not self.hub.here and not (self.looking and self.looking.is_alive()):
            self.looking = threading.Thread(target=lambda: said.put(("network", phone.obstacles(program))), daemon=True)
            self.looking.start()
        self.after(4000, self.ask_windows)

    def obstacle(self, what):
        if what and not self.hub.here:
            name = f" \"{what[1]}\"" if what[1] else ""
            self.wall_text["text"] = "Windows's firewall blocks Fotarka, so a phone can't reach it. To change this, click the button, choose \"Allow an app or feature\", then tick Fotarka." if what[0] == "blocked" else \
                f"Windows treats the network{name} as public, which can keep a phone out. If it is your own, click the button, open its properties and choose \"Private network\"."
            self.wall_open.configure(command=lambda: os.startfile("firewall.cpl" if what[0] == "blocked" else "ms-settings:network-status"))
            self.wall.pack(fill="x", pady=(0, 6), after=self.more)
        else:
            self.wall.pack_forget()

    # -- pairing
    def pair(self):
        if not self.hub.server:
            self.hub.start()
        if not self.hub.server:
            return self.refresh(True)
        self.code = self.hub.server.pair()
        self.picture = ImageTk.PhotoImage(qr.picture(self.code, system.points(230)), master=self)
        self.square.configure(image=self.picture)
        self.pairing.pack(fill="x", before=self.where)
        self.hide.configure(state="normal" if self.hub.phones or self.hub.values["camera"] else "disabled")
        self.refresh(True)

    def unpair(self):
        self.code = ""
        if self.hub.server:
            self.hub.server.code = ""
        self.pairing.pack_forget()

    def paired(self, name):
        self.unpair()
        self.list_devices(name)
        self.more["text"] = f"{name} is paired. Choose photos there, and send them."

    def copy(self):
        self.clipboard_clear()
        self.clipboard_append(self.code)
        self.more["text"] = "Copied. Paste it in Fotarka on the phone. Don't share it: whoever has it can send files to this computer."

    def list_devices(self, chosen=None):
        names = [p["name"] for p in self.hub.phones]
        self.devices["values"] = [f"{p['name']}   (last seen {time.strftime('%Y-%m-%d', time.localtime(p.get('last', 0)))})" for p in self.hub.phones]
        if names:
            self.devices.current(names.index(chosen) if chosen in names else 0)
        else:
            self.device.set("none yet")
        self.forget.configure(state="normal" if names else "disabled")
        self.show_also()

    def remove(self):
        k = self.devices.current()
        if 0 <= k < len(self.hub.phones) and self.hub.server and messagebox.askyesno(TITLE, f"Remove {self.hub.phones[k]['name']}?\n\nIt can't send anything to this computer until you pair it again. Files that came from it stay.", parent=self):
            self.hub.server.remove(self.hub.phones[k]["id"])
            self.list_devices()

    # -- folders
    def choose(self):
        if d := filedialog.askdirectory(parent=self, initialdir=self.folder.get() or None):
            self.use(os.path.normpath(d))

    def use(self, folder):
        """Another main folder."""
        v = self.hub.values
        if v["copy"] and (why := backup.wrong(dict(here=folder, there=v["copy"]))):
            return messagebox.showwarning(TITLE, f"{folder}\n\nThis folder can't be used together with the second one, {v['copy']}.\n\n{why}", parent=self)
        self.folder.set(folder)
        self.change(**phone.main_folder(v, folder))

    def fill_known(self):
        """The menu, each time it is opened."""
        m, v, now = self.known, self.hub.values, self.folder.get()
        like = lambda f, all: any(system.same(f) == system.same(g) for g in all)
        m.delete(0, "end")
        if like(now, v["favourites"]):
            m.add_command(label="Remove this folder from the favourites", command=lambda: self.change(favourites=[f for f in v["favourites"] if system.same(f) != system.same(now)]))
        else:
            m.add_command(label="Add this folder to the favourites", command=lambda: self.change(favourites=v["favourites"] + [now]))
        recent = [f for f in v["recent"] if not like(f, v["favourites"] + [now])]
        for title, all in (("Favourites", sorted(v["favourites"], key=str.lower)), ("Recent", recent)):
            if all:
                m.add_separator()
                m.add_command(label=title, state="disabled")
                for f in all:
                    m.add_command(label=("\u2713 " if like(f, [now]) else "    ") + f, command=lambda f=f: self.use(f))
        if recent:
            m.add_separator()
            m.add_command(label="Clear the recent folders", command=lambda: self.change(recent=[]))

    def choose_second(self):
        v = self.hub.values
        d = filedialog.askdirectory(parent=self, initialdir=v["copy"] or None, title="Where should received files also go? For example to a folder on your server")
        if not d:
            return
        d = os.path.normpath(d)
        pair = dict(here=self.folder.get(), there=d)
        if why := backup.wrong(pair):
            return messagebox.showwarning(TITLE, f"{d}\n\n{why}", parent=self)
        if backup.one_drive(pair) and not messagebox.askyesno(TITLE, f"{d}\n\nThis is on the same drive as the main folder. If this drive fails, both copies are gone.\n\nUse it anyway?", parent=self):
            return
        self.change(copy=d)
        self.show_second()
        if s := self.hub.server:
            self.later(lambda: s.second.missing(s.halt), lambda found: self.ask_rest(s, d, found))

    def ask_rest(self, s, folder, found):
        """What is in the main folder already doesn't go there by itself."""
        if found and self.hub.server is s and self.hub.values["copy"] == folder and messagebox.askyesno(
                TITLE, f"From now on, everything that a phone sends is also copied to {folder}.\n\nThe main folder already contains {len(found)} file(s) ({size(sum(n for _, n in found))}) that aren't there. Copy them too?", parent=self):
            s.second.add(*(p for p, _ in found))

    def stop_second(self):
        s = self.hub.server
        n = len(s.second.todo) if s else 0
        if n and not messagebox.askyesno(TITLE, f"{n} file(s) haven't been copied yet.\n\nStop copying? What is there already stays.", parent=self):
            return
        self.change(copy="")
        self.show_second()

    def show_second(self):
        c = self.hub.values["copy"]
        self.second.set(c or NOWHERE)
        for b in (self.no_second, self.both_box):
            b.configure(state="normal" if c else "disabled")

    def add_also(self):
        if d := filedialog.askdirectory(parent=self, title="Where else may files be that the phone doesn't have to send again?"):
            self.change(also=self.hub.values["also"] + [os.path.normpath(d)])

    def show_also(self):
        also = self.hub.values["also"]
        self.also["text"] = "Files that are in this folder already aren't sent again." if not also else \
            f"Files aren't sent again if they are in this folder, or in {also[0] if len(also) == 1 else f'{len(also)} others: ' + ', '.join(os.path.basename(a) or a for a in also)[:60]}."
        self.clear_also.configure(state="normal" if also else "disabled")

    # -- what comes
    def add(self, k):
        name, path, full, sent, how = self.hub.files[k]
        text = "was here already" if how == "have" else "copied from a folder here" if how == "put" else "safe" if sent >= full else f"safe, {100 - 100 * sent / max(full, 1):.0f}% less to send"
        self.tree.insert("", 0, iid=str(k), text=os.path.basename(path), values=(name, size(full), size(sent) if how == "new" else "-", text + (TWICE if path in self.hub.twice else "")))
        if len(rows := self.tree.get_children()) > 2000:
            self.tree.delete(rows[-1])

    def smaller(self, path, now):
        for k in range(len(self.hub.files) - 1, max(-1, len(self.hub.files) - 3000), -1):
            if self.hub.files[k][1] == path:
                name, _, full, sent, how = self.hub.files[k]
                self.hub.files[k] = (name, path + ".fka", full, sent, how)
                if self.tree.exists(str(k)):
                    self.tree.item(str(k), text=os.path.basename(path) + ".fka", values=(name, size(full), *((size(sent) if how == "new" else "-", f"safe, now {size(now)}") if how != "have" else ("-", "was here already"))))

    def copied(self, path):
        """It is in the second folder too."""
        for k in range(len(self.hub.files) - 1, max(-1, len(self.hub.files) - 3000), -1):
            if self.hub.files[k][1] in (path, path + ".fka") and self.tree.exists(str(k)):
                v = self.tree.item(str(k), "values")
                if not v[3].endswith(TWICE):
                    self.tree.item(str(k), values=(*v[:3], v[3] + TWICE))

    def reveal(self):
        if s := self.tree.selection():
            p = self.hub.files[int(s[0])][1]
            if os.path.exists(p):
                system.show_file(p)

    def trouble(self, text):
        n = len(self.hub.problems)
        self.wrong["text"] = text + (f"  ({n} notes in all)" if n > 1 else "")

    def refresh(self, news):
        h, s = self.hub, self.hub.server
        if self.code and s and time.monotonic() > s.until:
            self.code = s.pair()  # a code that is shown always works
            self.picture = ImageTk.PhotoImage(qr.picture(self.code, system.points(230)), master=self)
            self.square.configure(image=self.picture)
        rate = self.speed.text(time.monotonic() - self.began, h.total)
        moving = rate and time.monotonic() - h.last < 3
        if not s:
            text = h.error or "Not receiving."
        elif not s.there():
            text = "This folder can't be reached. Choose another one."
        elif h.here:
            text = f"{', '.join(h.here)}: " + (f"receiving at {rate}" if moving else "checking" if s.busy else "packing" if s.packs else "connected")
        else:
            text = f"Packing {s.packs} received file(s)" if s.packs else ("Ready for your phone and your camera." if s.camera else "Ready. Open Fotarka on your phone.") if h.phones else \
                "Ready for your camera." if s.camera else "Ready for a phone to pair."
        if self.status["text"] != text:
            self.status["text"] = text
        text, bad = "", False
        if s and h.values["copy"]:
            n = len(s.second.todo)
            bad = bool(s.second.trouble)
            text = (s.second.trouble + (f"  ({n} waiting)" if n > 1 else "")) if bad else f"Copying, {n} to go" if n else f"{h.copies} file(s) copied there, none waiting." if h.copies else ""
        if self.copying["text"] != text:
            self.copying.configure(text=text, style="Warn.TLabel" if bad else "Grey.TLabel")
        if news or not self.more["text"]:
            parts = [f"{h.came} file(s) received"] if h.came else []
            parts += [f"{size(h.total)} came over the network"] if h.total else []
            parts += [f"{size(h.saved)} saved by packing them here"] if h.saved else []
            parts += [f"{s.packs} still to pack"] if s and s.packs else []
            if s and not s.index.ready.is_set():
                parts.append(f"looking at the files that are here already ({h.looked})")
            if parts or not self.more["text"]:
                self.more["text"] = ", ".join(parts) + "." if parts else f"This computer: {phone.socket.gethostname()}" + (f", {phone.addresses()[0]}" if phone.addresses() else ", not on a network")

    def destroy(self):
        h = self.hub
        if not h.values["always"] and h.busy() and not messagebox.askyesno(TITLE, "Files are still arriving, or being packed or copied.\n\nStop receiving? The phone or camera keeps what hasn't arrived, and sends it the next time. "
                                                                           "Files that arrived and aren't packed or copied yet are safe here, and that is done the next time.", parent=self):
            return
        h.window = None
        if h.server:
            h.server.code = ""
        if not h.values["always"]:
            h.stop()
        super().destroy()


class Camera(Window):
    """What has to be set in the camera, and whether it works."""
    def __init__(self, parent):
        super().__init__(parent, "Receive from a camera", "760x590")
        self.hub = parent.hub
        self.minsize(640, 590)
        v = self.hub.values
        self.note("Many cameras can send each photo over Wi-Fi as soon as it is taken. They call this FTP. The photos go to the same folder as those of your phone, and are checked, packed and copied in the same way.")
        self.on = tk.StringVar(self, str(v["camera"]))
        ttk.Checkbutton(self.body, text="Receive photos from a camera", variable=self.on, onvalue="1", offvalue="0").pack(anchor="w", pady=(10, 6))
        self.status = ttk.Label(self.body, justify="left", wraplength=700)
        self.status.live = True
        self.status.pack(anchor="w", fill="x")
        self.status.bind("<Configure>", lambda e: self.status.configure(wraplength=max(200, e.width - 4)))

        f = self.facts = ttk.Frame(self.body)
        f.pack(fill="x", pady=(10, 4))
        ttk.Label(f, text="Type this in the camera", font=(style.FONT, system.points(13))).grid(row=0, column=0, columnspan=3, sticky="w", pady=(0, 6))
        self.fields = {}
        for k, name in enumerate(("Host name", "Port", "User", "Password"), 1):
            ttk.Label(f, text=name + ":").grid(row=k, column=0, sticky="w", padx=(0, 14), pady=2)
            self.fields[name] = x = tk.StringVar(self)
            e = ttk.Entry(f, textvariable=x, state="normal" if name == "Port" else "readonly", width=26, font=(style.MONO, system.points(12)))
            e.access_name = name + " for the camera"
            e.grid(row=k, column=1, sticky="w", pady=2)
            if name == "Port":
                self.port = e
                e.bind("<Return>", lambda e: self.other_port()), e.bind("<FocusOut>", lambda e: self.other_port())
        ttk.Button(f, text="New password", command=self.renew).grid(row=4, column=2, sticky="w", padx=8)
        self.others = ttk.Label(f, style="Grey.TLabel")
        self.others.live = True
        self.others.grid(row=1, column=2, sticky="w", padx=8)

        steps = ttk.Frame(self.body)
        steps.pack(fill="both", expand=True, pady=(8, 0))
        ttk.Label(steps, text="Where that is in a Sony camera", font=(style.FONT, system.points(13))).pack(anchor="w", pady=(0, 4))
        self.steps = ttk.Label(steps, justify="left", wraplength=700, text=(
            "1.  Connect the camera to the same Wi-Fi as this computer: MENU > Network > Wi-Fi Settings.\n"
            "2.  MENU > Network > FTP Transfer Func. > Server Setting > Server 1. Type what is above.\n"
            "3.  In there, switch \"Secure Protocol\" on, and set \"Root Certificate Error\" to \"Connect\". The photos are encrypted then.\n"
            "4.  Go back, and switch \"FTP Function\" on.\n"
            "5.  Switch the automatic transfer on. It is called \"Auto Trans When Shot\" or \"Automatic Transfer\".\n"
            "6.  If you take RAW and JPEG together, choose under \"RAW+J Trans. Trgt.\" which of them it sends.\n\n"
            "These are the names in an A7 III. Other cameras with FTP have similar ones. Sony cameras send photos this way, but no videos."))
        self.steps.pack(anchor="w", fill="x")
        self.steps.bind("<Configure>", lambda e: self.steps.configure(wraplength=max(200, e.width - 4)))
        row = self.row()
        self.when = ttk.Label(row, style="Grey.TLabel", justify="left", wraplength=560)
        self.when.live = True
        self.when.pack(side="left", fill="x", expand=True)
        ttk.Button(row, text="Close", command=self.destroy).pack(side="right")
        style.follow(self, self.on, lambda *_: self.switch())
        self.show()

    def switch(self):
        self.hub.camera = ""
        self.change(camera=int(self.on.get()))

    def change(self, **values):
        """(The settings of the receiving, which makes a password the first time.)"""
        if not self.hub.server:
            self.hub.start()
        if self.hub.server:
            self.hub.server.change(**values)
        else:
            self.hub.values.update(values)
        self.show(False)

    def renew(self):
        if messagebox.askyesno("Receive from a camera", "Make a new password?\n\nThe camera can't send anything until you type the new one there.", parent=self):
            self.hub.camera = ""
            self.change(camera_password=camera.password())

    def other_port(self):
        p, now = self.fields["Port"].get().strip(), self.hub.values["camera_port"]
        if p == str(now):
            return
        if p.isdecimal() and 1024 <= int(p) < 65536 and int(p) != (self.hub.server.port if self.hub.server else 0):
            self.change(camera_port=int(p))
        else:
            self.fields["Port"].set(str(now))
            messagebox.showwarning("Receive from a camera", "The port must be a number between 1024 and 65535 that nothing else uses.", parent=self)

    def show(self, again=True):
        """Looked at again and again, as long as the window is there."""
        h, s, v = self.hub, self.hub.server, self.hub.values
        on, all_ = bool(v["camera"]), phone.addresses()
        now = {"Host name": (all_[0] if all_ else "no network") if on else "", "Port": str(v["camera_port"]), "User": camera.USER if on else "", "Password": v["camera_password"] if on else ""}
        for k, x in self.fields.items():
            if x.get() != now[k] and not (k == "Port" and self.focus_get() is self.port):
                x.set(now[k])
        bad = bool(on and (s and s.camera_wrong or h.camera in ("wrong", "secure", "open") or not all_))
        text = "Off. Nothing listens for a camera." if not on else s.camera_wrong if s and s.camera_wrong else h.error if not s else "This computer isn't connected to a network." if not all_ else \
            SAID.get(h.camera) or "Ready. Waiting for the camera to connect."
        if self.status["text"] != text:
            self.status.configure(text=text, style="Warn.TLabel" if bad else "TLabel")
        other = f"If that doesn't work: {', '.join(all_[1:3])}" if on and len(all_) > 1 else ""
        when = "Photos arrive whenever Fotarka is open." if v["always"] else "Photos arrive while the window for receiving is open. To receive without it, switch on \"Receive whenever Fotarka is open\" there."
        for l, t in ((self.others, other), (self.when, when + " If the camera was switched off before it had sent everything, choose \"FTP Transfer\" in its menu. Photos that are here already aren't kept twice.")):
            if l["text"] != t:
                l["text"] = t
        if again:
            self.after(500, self.show)
