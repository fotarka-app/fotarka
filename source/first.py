"""The first setup: the choices that matter most, when Fotarka is opened for the first time."""
import os, tkinter as tk
from tkinter import filedialog, messagebox, ttk
import options, style, tools, versions

HALF = str(max(1, options.THREADS // 2))
VIEWERS = {"imageglass": "ImageGlass, if it is installed", "default": "The Windows default program for the photo", "off": "Nothing: don't change what a double-click does"}
WHERE = {"beside": "Next to the originals", "folder": "In one folder:"}
SPEED = {"0": "All of it (other programs still go first)", HALF: "Half of it, so that the computer stays cooler and quieter"}


def needed():
    """Nothing was ever saved."""
    return not os.path.exists(options.FILE)


class First(tk.Toplevel):
    def __init__(self, root, here, exe, values, opener, changed):
        super().__init__(root)
        self.here, self.exe, self.values, self.opener, self.changed, self.vars = here, exe, values, opener, changed, {}
        fresh = needed()
        self.title("First setup")
        self.resizable(False, False)
        self.transient(root)
        self.body = ttk.Frame(self, padding=(16, 12))
        self.body.pack(fill="both")
        ttk.Label(self.body, text="Welcome to Fotarka" if fresh else "First setup", font=("Segoe UI", 14)).pack(anchor="w")
        ttk.Label(self.body, justify="left", text="Fotarka makes photos and videos smaller without losing anything.\n"
                  "Each one becomes a .fka file, and that gives back exactly the same photo or video.\n"
                  "Your originals stay, unless you remove them yourself.").pack(anchor="w", pady=(4, 6))
        ttk.Label(self.body, style="Grey.TLabel", text="These are the choices that matter most. You can change all of them later, in Options or with Tools > First setup.").pack(anchor="w", pady=(0, 6))
        columns = ttk.Frame(self.body)
        columns.pack(fill="both")
        self.sides = [ttk.Frame(columns), ttk.Frame(columns)]
        self.sides[0].pack(side="left", anchor="n", padx=(0, 24))
        self.sides[1].pack(side="left", anchor="n")
        # Without anything set up in Windows, all of it is proposed the first time.
        new = fresh and not options.used_opener()
        now = dict(values, **(dict(viewer="imageglass", thumbnails="1", menu="1", startup="1") if new else {}))

        g = self.group(0, "Where should packed files go?")
        self.radio(g, "where", WHERE, "folder" if now["out"] else "beside")
        r = ttk.Frame(g)
        r.pack(fill="x", padx=(20, 0))
        self.out = ttk.Entry(r, textvariable=self.var("out", now["out"]), width=36)
        self.out.access_name = "Folder for packed files"
        self.out.pack(side="left", padx=(0, 6))
        style.path_field(self.out, self.vars["out"])
        self.choose_out = ttk.Button(r, text="Choose...", command=self.choose)
        self.choose_out.pack(side="left")
        g = self.group(0, "What should be packed from folders?")
        ttk.Label(g, text="RAW photos of all cameras, and:").pack(anchor="w")
        for key, text in (("take_jpeg", "JPEG photos"), ("take_other", "PNG, TIFF and other pictures"), ("take_video", "Videos (these take the longest)")):
            self.check(g, key, text, now[key])
        g = self.group(0, "How much of the processor may it use?")
        self.radio(g, "threads", SPEED, now["threads"] or "0")
        g = self.group(0, "Safety")
        self.check(g, "repair", "Add repair data, against small damage (1.8% larger)", now["repair"])
        self.check(g, "offer_free", "After packing, offer to move originals to the Recycle Bin", now["offer_free"])
        self.small(g, "You are always asked first, and every packed file is tested before that.")

        g = self.group(1, "Double-clicking a .fka opens it in")
        self.radio(g, "viewer", {**VIEWERS, **({"program": f"The program you chose: {os.path.basename(now['program'])}"} if now["viewer"] == "program" else {})}, now["viewer"])
        g = self.group(1, "In Windows")
        self.check(g, "thumbnails", "Show thumbnails of .fka files in Explorer", now["thumbnails"])
        self.check(g, "menu", "Add Fotarka to the right-click menu", now["menu"])
        self.drag = "1" if now["explorer_drag"] == "1" and now["startup"] == "1" else "0"
        self.check(g, "drag", "Drag .fka files from Explorer into Lightroom and others", self.drag)
        self.small(g, "A small helper starts with Windows for this.")
        self.home, self.path = versions.own_folder(here), versions.in_path()
        if versions.is_copy(self.home):
            self.check(g, "path", "Add the fka command for scripts (PATH)", "1" if self.path else "0")
        if os.path.isdir(os.path.dirname(tools.MODULES)):
            self.plugin = tools.plugin_state(exe)
            self.check(g, "plugin", "Install the Lightroom Classic plug-in", "0" if self.plugin == "none" else "1")
        g = self.group(1, "Colours")
        self.radio(g, "theme", style.MODES, now["theme"], side="left")

        r = ttk.Frame(self.body)
        r.pack(fill="x", pady=(14, 0))
        ttk.Button(r, text="Decide later", command=self.later).pack(side="left")
        self.ready = ttk.Button(r, text="Start" if fresh else "Save", command=self.apply)
        self.ready.pack(side="right")
        self.protocol("WM_DELETE_WINDOW", self.later)
        self.vars["where"].trace_add("write", lambda *_: self.refresh())
        self.refresh()
        style.near(self, root)
        self.bind("<Escape>", lambda e: self.later())
        self.ready.focus_set()
        self.grab_set()

    def var(self, key, value):
        return self.vars.setdefault(key, tk.StringVar(self, value))

    def group(self, side, title):
        f = ttk.LabelFrame(self.sides[side], text=title, padding=(10, 4, 10, 8))
        f.pack(fill="x", pady=5)
        return f

    def small(self, parent, text):
        ttk.Label(parent, text=text, style="Grey.TLabel", wraplength=330, justify="left").pack(anchor="w", padx=(20, 0))

    def check(self, parent, key, text, value):
        ttk.Checkbutton(parent, text=text, variable=self.var(key, value), onvalue="1", offvalue="0").pack(anchor="w", pady=1)

    def radio(self, parent, key, choices, value, side="top"):
        if value not in choices:
            choices = {**choices, value: f"{value} of {options.THREADS} threads, as now"}
        for v, text in choices.items():
            ttk.Radiobutton(parent, text=text, value=v, variable=self.var(key, value)).pack(anchor="w", side=side, pady=1, padx=(0, 12 if side == "left" else 0))

    def refresh(self):
        for x in (self.out, self.choose_out):
            x.configure(state="normal" if self.vars["where"].get() == "folder" else "disabled")

    def choose(self):
        if d := filedialog.askdirectory(parent=self, initialdir=self.vars["out"].get() or None):
            self.vars["out"].set(os.path.normpath(d))

    def save(self):
        try:
            options.save(self.values)
            return True
        except OSError as e:
            messagebox.showerror("First setup", f"The options can't be saved: {e}", parent=self)
            return False

    def later(self):
        """Nothing changes, and it doesn't ask again."""
        if needed():
            self.save()
        self.destroy()

    def apply(self):
        new = {k: v.get() for k, v in self.vars.items()}
        if new["where"] == "folder" and not os.path.isdir(new["out"]):
            messagebox.showwarning("First setup", "Choose the folder for packed files.", parent=self)
            return
        drag, plugin, path, where = new.pop("drag"), new.pop("plugin", None), new.pop("path", None), new.pop("where")
        if where == "beside":
            new["out"] = ""
        else:
            new["remember"] = "1"
        if drag != self.drag:
            new["startup"] = drag
            new["explorer_drag"] = drag
        elif drag == "1":
            new["startup"] = new["explorer_drag"] = "1"
        before = dict(self.values)
        self.values.update(new)
        if not self.save():
            return
        wrong = options.tell_windows(before, self.values, self.opener, True)
        if path is not None and (path == "1") != bool(self.path):
            wrong.append(versions.set_path(self.home if path == "1" else None))
        if plugin is not None and (plugin == "1") != (self.plugin != "none"):
            try:
                tools.plugin_install(self.here, self.exe) if plugin == "1" else tools.plugin_away()
            except OSError as e:
                wrong.append(f"The Lightroom plug-in can't be changed: {e}")
        if wrong := [x for x in wrong if x]:
            messagebox.showerror("First setup", "\n\n".join(wrong), parent=self)
        self.destroy()
        self.changed()
