"""The first setup: the choices that matter most, when Fotarka is opened for the first time."""
import os, sys, tkinter as tk
from tkinter import filedialog, font, messagebox, ttk
from PIL import Image, ImageTk
import options, style, system, tools, versions
from system import WINDOWS

HALF = str(max(1, options.THREADS // 2))
VIEWERS = {"imageglass": "ImageGlass, if it is installed", "default": "The default Windows program for the photo", "off": "Nothing: keep what a double-click does now"}
WHERE = {"beside": "Next to the originals", "folder": "In one folder:"}
SPEED = {"0": "All of it (other programs still have priority)", HALF: "Half of it, so that the computer stays cooler and quieter"}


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
        ttk.Label(self.body, text="Welcome to Fotarka" if fresh else "First setup", font=(style.FONT, system.points(14))).pack(anchor="w")
        ttk.Label(self.body, justify="left", text="Fotarka makes photos and videos smaller without losing anything.\n"
                  "Each one becomes a .fka file, which can be restored to exactly the same photo or video.\n"
                  "Your originals stay where they are unless you remove them yourself.").pack(anchor="w", pady=(4, 6))
        ttk.Label(self.body, style="Grey.TLabel", text="These are the most important choices. You can change all of them later, in Options or with Tools > First setup.").pack(anchor="w", pady=(0, 6))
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
        self.rest = self.check(g, "copy_rest", "Also copy files there that don't get 3% smaller", now["copy_rest"])
        self.rest.pack_configure(padx=(20, 0), pady=(4, 0))
        g = self.group(0, "What should be packed from folders?")
        ttk.Label(g, text="RAW photos from all cameras, and:").pack(anchor="w")
        for key, text in (("take_jpeg", "JPEG photos"), ("take_other", "PNG, TIFF and other pictures"), ("take_video", "Videos (these take the longest)")):
            self.check(g, key, text, now[key])
        g = self.group(0, "How much of the processor may it use?")
        self.radio(g, "threads", SPEED, now["threads"] or "0")
        g = self.group(0 if WINDOWS else 1, "Safety")
        self.check(g, "repair", "Add repair data to protect against small damage (1.8% larger)", now["repair"])
        self.check(g, "offer_free", f"After packing, offer to move originals to the {system.BIN}", now["offer_free"])
        self.small(g, "Every packed file is tested first, and you are always asked.")

        g = self.group(1, "Double-clicking a .fka file opens it in", WINDOWS)
        self.radio(g, "viewer", {**VIEWERS, **({"program": f"The program you chose: {os.path.basename(now['program'])}"} if now["viewer"] == "program" else {})}, now["viewer"])
        g = self.group(1, "In Windows", WINDOWS)
        self.check(g, "thumbnails", "Show thumbnails of .fka files in Explorer", now["thumbnails"])
        self.check(g, "menu", "Add Fotarka to the right-click menu", now["menu"])
        self.drag = "1" if now["explorer_drag"] == "1" and now["startup"] == "1" else "0"
        self.check(g, "drag", "Drag .fka files from Explorer into Lightroom and other programs", self.drag)
        self.small(g, "A small helper program starts with Windows for this.")
        self.home, self.path = versions.own_folder(here), WINDOWS and versions.in_path()
        if WINDOWS and versions.is_copy(self.home):
            self.check(g, "path", "Add the fka command for scripts (PATH)", "1" if self.path else "0")
        if WINDOWS and os.path.isdir(os.path.dirname(tools.MODULES)):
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
        style.follow(self, self.vars["where"], lambda *_: self.refresh())
        self.refresh()
        style.near(self, root)
        self.bind("<Escape>", lambda e: self.later())
        self.ready.focus_set()
        self.grab_set()

    def var(self, key, value):
        return self.vars.setdefault(key, tk.StringVar(self, value))

    def group(self, side, title, here=True):
        """`here`: off for what this system doesn't have."""
        f = ttk.LabelFrame(self.sides[side], text=title, padding=(10, 4, 10, 8))
        if here:
            f.pack(fill="x", pady=5)
        return f

    def small(self, parent, text):
        ttk.Label(parent, text=text, style="Grey.TLabel", wraplength=330, justify="left").pack(anchor="w", padx=(20, 0))

    def check(self, parent, key, text, value):
        c = ttk.Checkbutton(parent, text=text, variable=self.var(key, value), onvalue="1", offvalue="0")
        c.pack(anchor="w", pady=1)
        return c

    def radio(self, parent, key, choices, value, side="top"):
        if value not in choices:
            choices = {**choices, value: f"{value} of {options.THREADS} threads, as set now"}
        for v, text in choices.items():
            ttk.Radiobutton(parent, text=text, value=v, variable=self.var(key, value)).pack(anchor="w", side=side, pady=1, padx=(0, 12 if side == "left" else 0))

    def refresh(self):
        for x in (self.out, self.choose_out, self.rest):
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
        if new["where"] == "folder" and not options.soon(lambda: os.path.isdir(new["out"]), False, 5):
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
        tip = WINDOWS and new["menu"] == "1" and self.values["tip"] != "1"
        self.values["tip"] = "1" if tip else self.values["tip"]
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
        root = self.master
        self.destroy()
        self.changed()
        if tip and not wrong:
            Tip(root, self.here)


class Tip(tk.Toplevel):
    """Shows once where Fotarka is in Explorer: a drawing of the right-click menu of a folder."""
    MENU = ("Open", "Fotarka", "Give access to", "Properties")
    CHOICES = ("Compress the photos and videos in it", "Archive in one file", "Add to an archive", "Check the .fka files in it")  # as in menu.rs

    def __init__(self, root, here):
        super().__init__(root)
        self.title("Tip")
        self.resizable(False, False)
        self.transient(root)
        body = ttk.Frame(self, padding=(20, 14))
        body.pack()
        ttk.Label(body, text="You can start Fotarka from Explorer", font=(style.FONT, system.points(14))).pack(anchor="w")
        text = "Right-click photos, videos or a folder, and choose Fotarka."
        if sys.getwindowsversion().build >= 22000:
            text += '\nIn Windows 11, click "Show more options" first, or hold Shift while you right-click.'
        ttk.Label(body, text=text, justify="left").pack(anchor="w", pady=(4, 10))
        self.icon = ImageTk.PhotoImage(Image.open(os.path.join(here, "app.ico")).convert("RGBA").resize((self.row(20),) * 2, Image.LANCZOS), master=self)
        self.picture = tk.Canvas(body, highlightthickness=0, borderwidth=0)
        self.picture.access_name = f"Drawing: the right-click menu of a folder. The Fotarka entry contains: {', '.join(self.CHOICES)}"
        self.picture.pack()
        self.recolour()
        ttk.Label(body, text="You can also double-click a .fka file, or drop files onto the Fotarka window.", style="Grey.TLabel").pack(anchor="w", pady=(10, 0))
        ok = ttk.Button(body, text="OK", command=self.destroy)
        ok.pack(anchor="e", pady=(12, 0))
        self.bind("<Return>", lambda e: self.destroy())
        style.near(self, root)
        ok.focus_set()

    def row(self, n):
        """Sizes follow the letters, which are larger on a screen with large text."""
        return round(n * font.nametofont("TkDefaultFont", self).metrics("linespace") / 15)

    def recolour(self):
        c, C, u, letters = self.picture, style.C, self.row, font.nametofont("TkDefaultFont", self)
        c.delete("all")
        c.configure(background=style.ground())
        # the folder that was clicked
        c.create_polygon(u(8), u(10), u(26), u(10), u(31), u(16), u(56), u(16), u(56), u(50), u(8), u(50), fill="#d9a62e")
        c.create_rectangle(u(8), u(21), u(56), u(50), fill="#f5cd62", width=0)
        name = c.create_text(u(32), u(62), text="Holiday", fill="#ffffff", font=letters)
        x1, y1, x2, y2 = c.bbox(name)
        c.tag_lower(c.create_rectangle(x1 - u(4), y1 - u(1), x2 + u(4), y2 + u(1), fill=C["choice"], width=0), name)
        # its menu, and the one that opens from it
        high, x, y = u(26), u(76), u(24)
        wide, more = (max(letters.measure(t) for t in texts) + u(70) for texts in (self.MENU, self.CHOICES))
        self.menu(x, y, wide, high, self.MENU, 1, True)
        self.menu(x + wide - u(2), y + high, more, high, self.CHOICES, None, False)
        c.create_rectangle(x + u(2), y + high + u(1), x + wide - u(4), y + 2 * high + u(5), outline="#e5383b", width=max(2, u(2)))
        c.configure(width=x + wide + more + u(4), height=y + max(len(self.MENU), 1 + len(self.CHOICES)) * high + u(12))

    def menu(self, x, y, wide, high, texts, chosen, first):
        c, C, u = self.picture, style.C, self.row
        c.create_rectangle(x, y, x + wide, y + len(texts) * high + u(6), fill=C["field"], outline=C["line"])
        for n, text in enumerate(texts):
            top = y + u(3) + n * high
            if n == chosen:
                c.create_rectangle(x + u(3), top, x + wide - u(3), top + high, fill=C["over"], width=0)
                c.create_line(x + wide - u(16), top + high / 2 - u(4), x + wide - u(12), top + high / 2, x + wide - u(16), top + high / 2 + u(4), fill=C["text"], width=max(1, u(1)))
            if n == chosen or not first:
                c.create_image(x + u(18), top + high / 2, image=self.icon)
            c.create_text(x + u(38), top + high / 2, text=text, anchor="w", fill=C["text"], font=font.nametofont("TkDefaultFont", self))
