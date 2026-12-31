"""The small window for work that was started with a right-click in Explorer. The large window works behind it, unseen."""
import os, time, tkinter as tk
from tkinter import ttk
import progress, style

size = style.size
DOING = {"pack": "Compressing", "check": "Checking", "repair": "Repairing", "compare": "Comparing with the originals", "unpack": "Restoring", "protect": "Adding repair data"}


def clock(s):
    s = int(s)
    return f"{s // 3600}:{s // 60 % 60:02}:{s % 60:02}"


def ratio(read, made, total):
    """What became of the bytes so far, and how large all of it will be if the rest is alike."""
    if not read:
        return "", ""
    return f"{100 * made / read:.1f}%  ({size(read)} -> {size(made)})", f"about {size(int(made / read * total))}"


class Facts(ttk.Frame):
    """The numbers while it works, in two columns."""
    def __init__(self, parent):
        super().__init__(parent)
        self.values = {}
        for k, name in enumerate(("Files", "Elapsed", "Done", "Time left", "Size left so far", "Expected size", "Speed")):
            ttk.Label(self, text=name + ":", style="Grey.TLabel").grid(row=k // 2, column=k % 2 * 2, sticky="w", padx=(0 if k % 2 == 0 else 16, 8), pady=1)
            v = self.values[name] = tk.StringVar(self)
            ttk.Label(self, textvariable=v).grid(row=k // 2, column=k % 2 * 2 + 1, sticky="w")
        self.speed = progress.Speed()
        self.columnconfigure(1, weight=3, minsize=230)
        self.columnconfigure(3, weight=2, minsize=110)

    def show(self, files, spent, done, total, read=None, made=0, whole=None, moved=None):
        """`read` and `made`: bytes that were packed, and what became of them. None: this work makes nothing smaller. `moved`: what the speed is about, if it isn't `done`."""
        left = f"about {clock(spent * (total - done) / done)}" if done and spent > 2 and done < total else ""
        a, b = ratio(read, made, total if whole is None else whole)
        for name, text in zip(self.values, (files, clock(spent), f"{size(done)} of {size(total)}", left or "...", "-" if read is None else a or "...", "-" if read is None else b or "...", self.speed.text(spent, done if moved is None else moved) or "...")):
            self.values[name].set(text)


class Small(tk.Toplevel):
    """Shows what the hidden window `app` does."""
    def __init__(self, app, mode):
        super().__init__(app.root)
        self.app, self.mode, self.begun, self.idle, self.told, self.finished = app, mode, False, 0, "", False
        self.title(f"{DOING.get(mode, 'Working')} - Fotarka")
        self.resizable(False, False)
        body = ttk.Frame(self, padding=14)
        body.pack(fill="both", expand=True)
        self.name = tk.StringVar(self, "Reading the files...")
        l = ttk.Label(body, textvariable=self.name, width=74)
        l.pack(anchor="w")
        progress.turn(l, lambda: not self.finished and not app.paused)
        self.bar = ttk.Progressbar(body, length=500)
        self.bar.pack(fill="x", pady=(8, 8))
        self.facts = Facts(body)
        self.facts.pack(fill="x")
        self.text = tk.StringVar(self)
        self.line = ttk.Label(body, textvariable=self.text, justify="left", wraplength=500)
        self.line.live = True  # screen readers say what changes here
        self.after_done = tk.StringVar(self, app.set["small_close"])
        self.box = ttk.Checkbutton(body, text="Close this window if everything goes well", variable=self.after_done, onvalue="1", offvalue="0", command=self.keep)
        self.box.pack(anchor="w", pady=(10, 0))
        row = ttk.Frame(body)
        row.pack(fill="x", pady=(12, 0))
        self.list_button = ttk.Button(row, text="Show the list", command=app.show)
        self.list_button.pack(side="left")
        self.hint_button = ttk.Button(row, command=self.hint)
        self.close_button = ttk.Button(row, text="Close", command=app.close)
        self.stop_button = ttk.Button(row, text="Stop", command=app.stop)
        self.stop_button.pack(side="right")
        self.pause_button = ttk.Button(row, text="Pause", command=app.pause)
        self.pause_button.pack(side="right", padx=6)
        self.protocol("WM_DELETE_WINDOW", app.close)
        self.bind("<Escape>", lambda e: app.close())
        style.stand(self)
        self.timer = self.after(100, self.look)

    def destroy(self):
        self.after_cancel(self.timer)
        super().destroy()

    def keep(self):
        self.app.set["small_close"] = self.after_done.get()
        self.app.keep()

    def hint(self):
        if self.app.hinted == "copy":  # another large window
            action = self.app.hint_action
            self.app.show()
            action()
        else:
            self.app.hint_action()

    def nothing(self, text):
        self.told = text

    def look(self):
        app = self.app
        busy = app.proc or app.adding or app.finding or app.following
        self.begun = self.begun or bool(app.proc)
        self.idle = 0 if busy else self.idle + 1
        if busy:
            self.working()
        elif self.idle == 3:
            self.done()
        if self.winfo_exists():
            self.timer = self.after(150, self.look)

    def working(self):
        app = self.app
        if self.finished:  # something follows, such as a repair
            self.finished = False
            self.line.pack_forget(), self.close_button.pack_forget(), self.hint_button.pack_forget()
            self.facts.pack(fill="x", after=self.bar)
            self.box.pack(anchor="w", pady=(10, 0), after=self.facts)
            self.stop_button.pack(side="right")
            self.pause_button.pack(side="right", padx=6)
        for mine, his in ((self.stop_button, app.stop_button), (self.pause_button, app.pause_button)):
            mine.configure(state=str(his["state"]), text=his["text"])
        if not app.proc:
            self.name.set(app.status.get())
            return
        self.bar.configure(maximum=max(1, app.total), value=float(app.bar["value"]))
        percent = min(99, int(100 * float(app.bar["value"]) / max(1, app.total)))
        self.title(f"{percent}% {DOING[app.mode]} - Fotarka")
        if app.paused or str(app.stop_button["state"]) == "disabled":
            self.name.set(app.status.get())
        else:
            names = sorted(os.path.basename(p) for p in app.active)
            self.name.set((names[0] if len(names[0]) < 60 else names[0][:40] + "..." + names[0][-16:]) + (f"  and {len(names) - 1} more" if len(names) > 1 else "") if names else DOING[app.mode] + "...")
        spent = (app.since or time.time()) - app.began - app.rest
        read, made, whole = app.so_far()
        self.facts.show(f"{app.good + app.bad + app.skipped + app.kept} of {app.count}", spent, min(app.total, int(float(app.bar["value"]))), app.total, read if app.mode == "pack" else None, made, whole)

    def done(self):
        app, self.finished = self.app, True
        well = self.begun and not app.bad and not app.fresh and not app.ended_early()
        if well and app.set["small_close"] == "1":
            app.close()
            return
        self.title(("Done" if well else "Done, but check the result" if self.begun and not app.ended_early() else "Not everything was done" if self.begun else "Nothing was done") + " - Fotarka")
        self.name.set({"pack": "Compressed" if app.good else "Nothing was compressed", "check": "Checked", "repair": "Repaired", "compare": "Compared with the originals"}.get(app.mode, "Done") if self.begun and not app.ended_early() else "Not everything was done." if self.begun else "Nothing was done.")
        if self.begun:
            self.bar.configure(value=float(app.bar["value"]))
        about = [f"{os.path.basename(p)}: {app.tree.set(app.items[p][0], 'state')}" for p in (app.job if self.begun else ()) if p in app.items and (p in app.problems or p in app.stayed_here)]
        about = about[:4] + ([f"... and {len(about) - 4} more: see the list"] if len(about) > 4 else [])
        self.text.set("\n\n".join(filter(None, (self.told or app.status.get(), "\n".join(about), app.hint_text["text"] if app.hinted else ""))))
        self.facts.pack_forget(), self.box.pack_forget(), self.stop_button.pack_forget(), self.pause_button.pack_forget()
        self.line.pack(anchor="w", fill="x", after=self.bar)
        self.close_button.pack(side="right")
        if app.hinted:
            self.hint_button.configure(text=app.hint_button["text"])
            self.hint_button.pack(side="left", padx=6)
        self.close_button.focus_set()
        self.close_button.bind("<Return>", lambda e: app.close())


def alone(app):
    """Ends the program when the last of its windows is closed. The large one was never shown."""
    if app.hidden and not any(isinstance(w, tk.Toplevel) for w in app.root.winfo_children()):
        app.leave()
    elif app.hidden:
        app.root.after(200, lambda: alone(app))
