"""The work behind the Lightroom plug-in: a small window with progress.
Fotarka.exe --lightroom archive|bring LIST RESULT. The result has one line per photo: its path, and what went wrong (or nothing)."""
import os, threading, tkinter as tk
from tkinter import ttk
import jobs, options, system, tools


class Plugin:
    def __init__(self, exe, what, paths):
        self.run, self.what, self.paths = jobs.Run(exe, dict(folders=[])), what, paths
        self.result = {p: "not done" for p in paths}
        self.stopped, self.done, self.step, self.looks = False, 0, "", {}
        self.steps = 1 if what == "bring" else 2

    def stop(self):
        self.stopped = True
        self.run.stop()

    def follow(self, mode, *args, files):
        for e in self.run.pack(mode, *args, files=files):
            if e[0] == "look":
                self.looks[e[1]] = e[2]
            if e[0] in ("ok", "skip", "keep", "fail", "mend"):
                self.done += 1
                yield e

    def bring(self):
        self.step = "Restoring"
        for e in self.follow("unpack", files=[(z, z) for z in (options.found(p) or p + ".fka" for p in self.paths)]):
            p = options.plain(e[1])
            self.result[p] = "" if e[0] == "ok" and os.path.exists(p) else e[2]

    def archive(self, window=0):
        self.step = "Packing"
        ready = []
        for e in self.follow("pack", "--skip", *options.pack_choices(self.run.values), files=[(p, p) for p in self.paths]):
            if e[0] in ("ok", "skip"):  # packed before: tested below like all others
                ready.append(e[1])
            else:
                self.result[e[1]] = e[2].split(", so")[0].rstrip(".") if "not supported" in e[2] else "can't be made smaller" if e[0] == "keep" and "smaller" in e[2] else e[2]
        if self.stopped or not ready:
            return
        self.step, before, good = "Testing every packed file", tools.states(ready), {}
        for e in self.follow("compare", "--bin", files=[(p, p) for p in ready]):
            if e[0] == "ok" and e[1] in self.looks:  # nobody is asked here, so it stays
                self.result[e[1]] = f"packed, but the original looks damaged ({self.looks[e[1]]}), so it stays. Is there still a good copy on the camera card?"
            elif e[0] == "ok":
                good[e[1]] = e[5], tools.states(e[5:6]).get(e[5])
            else:
                self.result[e[1]] = e[2]
        if self.stopped:
            return
        self.step = f"Moving the originals to the {system.BIN}"
        gone = set(tools.recycle([p for p, (z, s) in good.items() if s and before.get(p) and tools.states([p, z]) == {p: before[p], z: s}], window))  # the first were tested a while ago
        for p in good:
            self.result[p] = "" if p in gone else "packed, but the original is still there"


def main(exe, ico, args):
    with open(args[1], encoding="utf-8", errors="replace") as f:
        paths = list(dict.fromkeys(l for l in f.read().split("\n") if l))
    work, box = Plugin(exe, args[0], paths), []

    def go():
        try:
            work.bring() if args[0] == "bring" else work.archive(window)
        except Exception as e:
            for p in paths:
                if work.result[p] == "not done":
                    work.result[p] = f"{type(e).__name__}: {e}"
        box.append(True)

    root = tk.Tk()
    root.title("Fotarka")
    system.icon(root, os.path.dirname(ico))
    root.resizable(False, False)
    root.attributes("-topmost", True)
    f = ttk.Frame(root, padding=16)
    f.pack()
    label = ttk.Label(f, width=60)
    label.pack(anchor="w")
    bar = ttk.Progressbar(f, length=420, maximum=len(paths) * work.steps)
    bar.pack(pady=10)

    def stop():
        button.configure(state="disabled")
        work.stop()
    button = ttk.Button(f, text="Stop", command=stop)
    button.pack(anchor="e")
    root.protocol("WM_DELETE_WINDOW", stop)
    root.update()
    window = int(root.wm_frame(), 16)
    threading.Thread(target=go, daemon=True).start()

    def look():
        if box:
            root.destroy()
            return
        label.configure(text="Stopping..." if work.stopped else f"{work.step}: {work.done - (len(paths) if work.step.startswith('Test') else 0) if work.done >= 0 else 0} of {len(paths)}")
        bar.configure(value=work.done)
        root.after(100, look)
    look()
    root.mainloop()
    options.write(os.path.abspath(args[2]), "".join(f"{p}\t{' '.join(m.split())}\n" for p, m in work.result.items()))
