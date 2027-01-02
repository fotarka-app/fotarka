"""Shows how the compressor predicts what it packs, from recordings that fka.exe makes while it works."""
import bisect, math, os, struct, subprocess, tempfile, threading, time, tkinter as tk
from tkinter import ttk
from PIL import Image, ImageDraw, ImageTk
import progress, style, system

GROUND, PANEL, TEXT, SOFT = "#16181c", "#0e0f12", "#ffffff", "#b4b9c2"
BYTES, WAVELET = 9, 10
FILM = (6, 7)  # H.264 and HEVC: maps of details and movements instead of pictures
ROWS, COARSE, BOARD = 0, 1, 2  # in which order the points were worked on
SPEEDS = (("Real speed", 1), ("4 times slower", 4), ("16 times slower", 16), ("64 times slower", 64))
TITLES = {None: ("The picture so far", "What was predicted", "Prediction error", "Space each part needs"),
          6: ("Detail and movement", "What was expected", "Difference", "Space each part needs"),
          7: ("Detail and movement", "What was expected", "Difference", "Space each part needs"),
          BYTES: ("The data so far", "What was predicted", "Not predicted", "Space each part needs")}
HEAT_TEXT = "Dark blue needs little space, yellow a lot. Added up, this is the size of the packed file."
PREDICTED = "Before a {} is stored, its value is guessed from what is already known. This picture is made of those guesses. The more it looks like the real one, the smaller the file."
ERROR = "The real value minus the guess, amplified. Grey is a perfect guess and takes up hardly any space. What is left is mostly noise, which can't be predicted."
# What is predicted at one place, and what the first picture shows.
KINDS = {0: ("pixel", "The light that the sensor recorded, before any colour correction. Each point represents a few pixels."),
         1: ("pixel", "The part of the picture that has been packed so far. Large pictures are split into bands, each with its own thread."),
         2: ("block of 8 x 8 pixels", "A JPEG consists of blocks. This is the average colour of each. The details are predicted too, and are included in the space."),
         3: ("block of 4 x 4 pixels", "A HAP frame has two colours for every block. This is their average."),
         4: ("block of 8 x 8 pixels", "A ProRes frame consists of blocks. This is the average colour of each. The details are predicted too, and are included in the space."),
         5: ("block of 16 x 16 pixels", "An R3D frame consists of blocks. This is the average of each. The details are predicted too, and are included in the space."),
         6: ("block of 4 x 4 pixels", "The camera has already compressed this video: every frame holds only movements, and the detail that they don't explain. Bright means a lot of detail. A coloured block moves, and its colour shows the direction."),
         7: ("block of 4 x 4 pixels", "The camera has already compressed this video: every frame holds only movements, and the detail that they don't explain. Bright means a lot of detail. A coloured block moves differently from its neighbours."),
         8: ("block of 8 x 8 pixels", "ProRes RAW holds the light of the sensor. This is the average green of each block. The rest is predicted too, and is included in the space."),
         BYTES: ("byte", "The bytes of the file from top to bottom."),
         WAVELET: ("number", "The camera splits this photo into a small picture and finer and finer details. This is the small one. The details are included in the space.")}
DATA = ("Data with rows, like a picture, is shown as one.", "Text is blue, small numbers are green, large numbers are orange, zero is black and 255 is white.")
METHODS = {"": "Usual method", "fast": "Faster method", "card": "Method for graphics cards", "any": "Method for any kind of data", "bits": "Method for data that is already packed",
           "repeats": "Windows' method for repeats (LZMS)", "none": "Left as it is"}
TURN = {4: Image.Transpose.FLIP_TOP_BOTTOM, 3: Image.Transpose.ROTATE_180, 6: Image.Transpose.ROTATE_270, 8: Image.Transpose.ROTATE_90}
COLOURS = (("#d9534f", "red"), ("#4caf50", "green"), ("#4caf50", "green"), ("#4a86e8", "blue"))
HEAT = [c for i in range(256) for c in (min(255, max(0, int((i - 70) * 2.6))), min(255, max(0, int((i - 125) * 2.4))), max(0, min(255, int(40 + i * 1.1)) - max(0, int((i - 110) * 2.2))))]
MISS = [c for i in range(256) for c in (24 + int(i * .88), 28 + int(i * .42), 36 + int(i * .1))]


def size(n):
    for unit, by in (("GB", 1e9), ("MB", 1e6), ("KB", 1e3)):
        if n >= by:
            return f"{n / by:.3g} {unit}" if n / by < 999.5 else f"{n / by:.0f} {unit}"
    return f"{n} bytes"


class Recording:
    def __init__(self, path):
        with open(path, "rb") as f:
            d = f.read()
        if d[:8] != b"ARWTRC3\0":
            raise ValueError("This recording can't be read.")
        self.kind, self.w, self.h, self.strips, self.turn, looks, self.cell, self.order, times = struct.unpack_from("<9I", d, 8)
        shape, self.turn = self.turn >> 8, self.turn & 255  # 1: every second row, 2: two pixels in one
        at = 44
        self.starts = struct.unpack_from(f"<{self.strips + 1}I", d, at)
        at += 4 * self.strips + 4
        # Of every row of points; or of every round, when the points of a round are done together.
        self.times = [t / 1e6 for t in struct.unpack_from(f"<{times}I", d, at)]
        at += 4 * times
        self.pictures = []
        for mode, bytes_ in (("RGB", 3), ("RGB", 3), ("L", 1), ("L", 1)):
            n = self.w * self.h * bytes_
            self.pictures.append(Image.frombytes(mode, (self.w, self.h), d[at:at + n]))
            at += n
        for k, colours in ((2, MISS), (3, HEAT)):
            if k == 3 or self.kind == BYTES:
                p = Image.frombytes("P", (self.w, self.h), self.pictures[k].tobytes())
                p.putpalette(colours)
                self.pictures[k] = p
        self.pictures = [p.convert("RGB") for p in self.pictures]
        if self.order == BOARD:
            row = bytes(255 * (1 - x % 2) for x in range(self.w + 1))
            self.pictures.append(Image.frombytes("L", (self.w, self.h), b"".join(row[y % 2:][:self.w] for y in range(self.h))))
        if shape:
            self.pictures = [p.resize((self.w * (1 + (shape >> 1)), self.h * (1 + (shape & 1))), Image.Resampling.NEAREST) for p in self.pictures]
        if self.turn in TURN:
            self.pictures = [p.transpose(TURN[self.turn]) for p in self.pictures]
        self.board = self.pictures.pop() if self.order == BOARD else None
        # By strip, or by round: x, y, guess, how sure, real, bits, places around, what they count, what they are.
        self.looks = [[] for _ in range(self.strips if self.order == ROWS else times)]
        for _ in range(looks):
            strip, x, y, n, guess, spread, real, bits = struct.unpack_from("<4I4f", d, at)
            at += 32
            v = struct.unpack_from(f"<{2 * n}b{2 * n}f", d, at)
            at += 10 * n
            self.looks[min(strip, len(self.looks) - 1)].append((x, y, guess, spread, real, bits, tuple(zip(v[:2 * n:2], v[1:2 * n:2])), v[2 * n:3 * n], v[3 * n:]))
        for l in self.looks:
            l.sort(key=lambda v: (v[1] // 16, v[0]))
        self.method, self.device, was, now, self.why, self.name = (d[at:].decode("utf-8", "replace").split("\n", 5) + [""] * 6)[:6]
        self.was, self.now = int(was or 0), int(now or 0)
        self.length = max(self.times) or 0.001
        # Before the first points, a photo is read and its patterns are learned: nothing to see.
        self.begin = max(0, min(self.times) - self.length / 50) if self.order == ROWS and self.kind != BYTES else 0

    def ready(self, strip, t):
        """Rows of points that this strip has finished at this moment."""
        a, b = self.starts[strip:strip + 2]
        return bisect.bisect_right(self.times, t, a, b) - a

    def rounds(self, t):
        return bisect.bisect_right(self.times, t)

    def share(self, k, t):
        """How much of a strip or a round is done."""
        if self.order == ROWS:
            return self.ready(k, t) / max(1, self.starts[k + 1] - self.starts[k])
        a = self.times[k - 1] if k else 0
        return min(1, max(0, (t - a) / max(1e-6, self.times[k] - a)))

    def box(self, y0, y1, w, h):
        """The part of a picture of w x h that shows these rows, the way the camera was held."""
        a, b = y0 / self.h, y1 / self.h
        if self.turn == 8:
            return int(a * w), 0, int(b * w), h
        if self.turn == 6:
            return int((1 - b) * w), 0, int((1 - a) * w), h
        if self.turn in (3, 4):
            return 0, int((1 - b) * h), w, int((1 - a) * h)
        return 0, int(a * h), w, int(b * h)

    def spot(self, x, y, w, h):
        a, b = (x + .5) / self.cell / self.w, (y + .5) / self.cell / self.h
        a, b = {8: (b, 1 - a), 6: (1 - b, a), 3: (1 - a, 1 - b), 4: (a, 1 - b)}.get(self.turn, (a, b))
        return a * w, b * h


class Watch(tk.Toplevel):
    """Plays recordings: of one file, or of the files that are being worked on."""
    always_dark = True  # colours are judged better on dark ground

    def __init__(self, root, exe, threads, choices=lambda: []):
        super().__init__(root, background=GROUND)
        self.exe, self.threads, self.choices = exe, threads, choices
        self.title("Prediction view")
        area = style.screen(root.winfo_rootx() + 50, root.winfo_rooty() + 50) or (0, 0, 1240, 820)
        self.geometry(f"{min(1240, area[2] - area[0] - 40)}x{min(820, area[3] - area[1] - 60)}")
        self.minsize(800, 520)
        self.update_idletasks()
        style.title_bar(self, True)
        self.folder = tempfile.mkdtemp(prefix="fotarka_watch_")
        self.next = os.path.join(self.folder, "next.trace")
        self.rec = self.failed = self.mouse = self.sized = None
        self.follow, self.busy, self.playing, self.at, self.last = False, False, True, 0.0, time.time()
        self.large, self.band, self.history, self.places = 0, 0, [], []
        label = lambda box, t="", s=10, c=SOFT, b="normal", **k: tk.Label(box, text=t, background=GROUND, foreground=c, font=(style.FONT, system.points(s), b), justify="left", anchor="w", **k)
        frame = lambda box, **k: tk.Frame(box, background=GROUND, **k)
        top = frame(self)
        top.pack(fill="x", padx=12, pady=(8, 0))
        self.result = label(top, s=13, c=TEXT, b="bold")
        self.result.pack(side="right", padx=(12, 0))
        self.file = label(top, "Prediction view", 13, TEXT, "bold")
        self.file.pack(side="left")
        self.method = label(self)
        self.method.pack(fill="x", padx=12)
        bar = frame(self)
        bar.pack(side="bottom", fill="x", padx=12, pady=(0, 10))
        self.button = ttk.Button(bar, text="Pause", width=8, command=self.pause)
        self.button.pack(side="left")
        ttk.Button(bar, text="Again", width=8, command=self.again).pack(side="left", padx=6)
        self.speed = ttk.Combobox(bar, values=[s[0] for s in SPEEDS], state="readonly", width=15)
        self.speed.current(0)
        self.speed.pack(side="left", padx=(6, 12))
        self.speed.bind("<<ComboboxSelected>>", lambda e: (self.speed.selection_clear(), self.focus_set(), self.rec and self.at >= self.rec.length and self.again()))
        self.info = label(bar, width=15)
        self.info.configure(anchor="e")
        self.info.pack(side="right", padx=(12, 0))
        self.line = tk.Canvas(bar, height=18, background=GROUND, highlightthickness=0, cursor="hand2")
        self.line.pack(side="left", fill="x", expand=True)
        self.line.bind("<Button-1>", self.seek)
        self.line.bind("<B1-Motion>", self.seek)
        side = frame(self, width=300)
        side.pack(side="right", fill="y", padx=(0, 12), pady=(6, 8))
        side.pack_propagate(False)
        self.head = label(side, "One place", 12, TEXT, "bold")
        self.head.pack(fill="x")
        self.near = tk.Canvas(side, width=300, height=126, background=PANEL, highlightthickness=0)
        self.near.pack(pady=(4, 0))
        self.numbers = label(side, c=TEXT)
        self.numbers.configure(height=5, anchor="nw", font=(style.MONO, system.points(11)))
        self.numbers.pack(fill="x", pady=(6, 2))
        self.about = label(side, s=9, wraplength=296)
        self.about.pack(fill="x", pady=(0, 10))
        self.name = label(side, s=12, c=TEXT, b="bold")
        self.name.pack(fill="x")
        self.meaning = label(side, wraplength=296)
        self.meaning.pack(fill="x", pady=(2, 10))
        self.parts_head = label(side, "Size left of each part, in %", 12, TEXT, "bold")
        self.parts = tk.Canvas(side, width=300, height=64, background=PANEL, highlightthickness=0)
        self.screen = tk.Label(self, background=GROUND, foreground=SOFT, font=(style.FONT, system.points(12)))
        progress.turn(self.screen, lambda: not self.rec and self.screen["text"].endswith("..."))
        self.screen.pack(fill="both", expand=True, padx=(12, 10), pady=(4, 8))
        self.screen.bind("<Motion>", lambda e: self.point((e.x, e.y)))
        self.screen.bind("<Leave>", lambda e: self.point(None))
        self.screen.bind("<Button-1>", self.press)
        self.bind("<space>", lambda e: self.focus_get() is not self.button and self.pause())
        for k in range(4):
            self.bind(str(k + 1), lambda e, k=k: self.choose(k))
        self.bind("<Escape>", lambda e: self.destroy())
        self.focus_set()  # so that the space bar and Esc work at once
        self.tick()

    def destroy(self):
        self.after_cancel(self.timer)
        super().destroy()
        for f in ("next.trace", "next.part", "one.trace"):
            try:
                os.unlink(os.path.join(self.folder, f))
            except OSError:
                pass
        try:
            os.rmdir(self.folder)
        except OSError:
            pass  # still being written; Windows cleans its temporary folder

    # -- what is shown
    def say(self, text):
        """Words instead of the pictures."""
        self.rec, self.places = None, []
        self.screen.configure(image="", text=text)
        for l in (self.result, self.method, self.numbers, self.about, self.name, self.meaning, self.info):
            l.configure(text="")
        self.near.delete("all")
        self.line.delete("all")

    def photo(self, path):
        """Records one file: a photo, one frame of a video, or a part of anything else. Nothing is saved from it."""
        self.follow, self.busy, self.failed, self.history = False, True, None, []
        self.say(f"Working on {os.path.basename(path)}...")
        self.title(f"Prediction view - {os.path.basename(path)}")
        self.file.configure(text=os.path.basename(path))
        self.show_parts()
        threading.Thread(target=self.record, args=(path, os.path.join(self.folder, "one.trace"), str(self.threads()), *self.choices()), daemon=True).start()

    def record(self, path, out, *more):
        try:
            r = subprocess.run([self.exe, "watch", path, out, *more], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", creationflags=system.HIDE)
            if r.returncode or not os.path.exists(out):
                raise ValueError(r.stderr.strip() or "This file can't be shown.")
            rec = Recording(out)
            rec.name = path
            os.unlink(out)
            self.failed = rec
        except (OSError, ValueError, struct.error) as e:
            self.failed = str(e)

    def live(self):
        """From now on, shows files that are being worked on."""
        if not self.follow:
            self.follow, self.history = True, []
        if not self.rec:
            self.say("Waiting for the next part...")

    def play(self, rec, again=False):
        self.rec, self.busy, self.at, self.sized, self.playing, self.last = rec, False, rec.begin, None, True, time.time()
        self.band = len(rec.looks) // 2
        name = os.path.basename(rec.name)
        self.title(f"Prediction view - {name}")
        self.file.configure(text=name if len(name) < 70 else name[:40] + "..." + name[-25:])
        self.head.configure(text="One " + KINDS.get(rec.kind, KINDS[1])[0])
        self.about.configure(text=self.around())
        method = METHODS.get(rec.method, METHODS[""])
        if rec.method == "none":
            method += ": " + (rec.why[:1].lower() + rec.why[1:]).rstrip(".")
        elif rec.method in ("", "fast", "card"):
            method += ", on " + (rec.device or "the processor")
        self.method.configure(text=method)
        share = f"  ({100 * rec.now / rec.was:.1f}%)" if rec.was else ""
        part = {BYTES: "This part: "}.get(rec.kind, "Pixels: " if rec.kind in (0, 1, WAVELET) else "This picture: " if rec.kind == 2 else "This frame: ")
        self.result.configure(text=part + (f"{size(rec.was)} \u2192 " if rec.was else "") + size(rec.now) + share)
        self.button.configure(text="Pause")
        self.near.delete("all")
        self.numbers.configure(text="")
        self.explain()
        if self.follow and not again and rec.was:
            self.history = self.history[-59:] + [100 * rec.now / rec.was]
        self.show_parts()

    def around(self):
        rec = self.rec
        if rec.kind == BYTES:
            return "Bottom row: the bytes before this one. Top row: where the same bytes appeared before, and what followed them." if rec.method != "bits" else "Predicted bit by bit, from the last 12, 16 and 20 bits."
        text = "The place with the white border is guessed from those around it. A bigger circle counts more, and a hollow one is subtracted."
        if any(p == (0, 0) for l in rec.looks for v in l[:1] for p in v[6]):
            text += " The circle in the middle is the previous frame."
        return text + " Point at the picture to see other places."

    def explain(self):
        """The text about the large picture."""
        rec, k = self.rec, self.large
        self.name.configure(text=TITLES.get(rec.kind, TITLES[None])[k])
        what, first = KINDS.get(rec.kind, KINDS[1])
        if rec.kind == BYTES:
            text = (first + " Each point represents " + (f"{max(1, round(rec.was / rec.w / rec.h))} bytes. " if rec.was > 1.5 * rec.w * rec.h else "one byte. ") + " ".join(DATA),
                    "What the method expected at each place. Where it looks like the real data, little has to be stored.",
                    "Dark: the bytes were as expected. Bright: the bytes were a surprise and have to be stored.", HEAT_TEXT.replace(" Added up, this is the size of the packed file.", ""))[k]
            if rec.method == "repeats":
                text += "\n\nWindows doesn't reveal how its method works inside, so this view searches for the repeats itself. The space shown is what the part really took, spread over its bytes."
        else:
            text = (first, PREDICTED.format(what.split(" of ")[0]) if rec.kind not in FILM else "What was expected, based on the surrounding blocks and the previous frame. The better it fits, the smaller the file.",
                    ERROR if rec.kind not in FILM else "The real detail minus what was expected. Grey is a perfect guess.", HEAT_TEXT)[k]
        if k == 0 and rec.order == COARSE:
            text += "\n\nThis method works from coarse to fine: thousands of pixels at once, all over the picture."
        elif k == 0 and rec.order == BOARD:
            text += "\n\nThis method treats the blocks like the squares of a chessboard: first all the white ones at once, then all the black ones."
        self.meaning.configure(text=text)

    def show_parts(self):
        """How small each of the last parts became."""
        c = self.parts
        c.delete("all")
        if len(self.history) < 2:
            self.parts_head.pack_forget()
            return c.pack_forget()
        self.parts_head.pack(fill="x")
        c.pack(pady=(4, 0))
        for k, v in enumerate(self.history):
            h, x = 46 * min(100, v) / 100, 3 + 5 * (k + 60 - len(self.history)) - (0 if len(self.history) > 1 else 0)
            c.create_rectangle(x, 60 - h, x + 4, 60, fill="#5a9be8" if k + 1 < len(self.history) else TEXT, outline="")
        c.create_text(4, 2, text=f"Now {self.history[-1]:.1f}%, on average {sum(self.history) / len(self.history):.1f}%", fill=SOFT, anchor="nw", font=(style.FONT, system.points(8)))

    # -- keys and the mouse
    def pause(self):
        if self.rec and self.at >= self.rec.length and self.playing:
            return self.again()
        self.playing = not self.playing
        self.button.configure(text="Pause" if self.playing else "Play")

    def again(self):
        if self.rec:
            self.play(self.rec, True)

    def seek(self, e):
        if self.rec:
            self.at = min(1, max(0, e.x / max(1, self.line.winfo_width()))) * self.rec.length
            self.playing, self.sized = False, None
            self.button.configure(text="Play")

    def choose(self, k):
        if self.rec and k != self.large:
            self.large, self.sized = k, None
            self.explain()

    def over(self, spot):
        """Which picture is under the mouse: its number, and its place on the screen."""
        if spot and self.rec:
            x, y = spot[0] - self.edge[0], spot[1] - self.edge[1]
            for k, (px, py, w, h) in enumerate(self.places):
                if px <= x < px + w and py <= y < py + h:
                    return k, (x - px) / w, (y - py) / h
        return None

    def point(self, spot):
        self.mouse = spot
        self.screen.configure(cursor="hand2" if self.rec and self.places and (self.over(spot) or (self.large,))[0] != self.large else "")
        if self.rec and (not self.playing or self.at >= self.rec.length):
            self.draw()

    def press(self, e):
        k = self.over((e.x, e.y))
        if k:
            self.choose(k[0])

    # -- drawing
    def tick(self):
        now = time.time()
        if self.failed is not None:
            result, self.failed = self.failed, None
            if isinstance(result, str):
                self.busy = False
                self.say(result)
            else:
                self.play(result)
        if self.follow and self.playing and (not self.rec or self.at >= self.rec.length) and os.path.exists(self.next):
            try:
                rec = Recording(self.next)
                os.unlink(self.next)  # asks for the next recording
                self.play(rec)
            except (OSError, ValueError, struct.error):
                pass
        if self.rec:
            if self.playing and self.at < self.rec.length:
                self.at += min(0.2, now - self.last) / SPEEDS[self.speed.current()][1]
                self.draw()
            elif self.sized != (self.screen.winfo_width(), self.screen.winfo_height()):
                self.draw()
        self.last = now
        self.timer = self.after(33, self.tick)

    def arrange(self, w, h):
        """One picture is large, the others are beside or under it: whatever makes it larger."""
        pw, ph = self.rec.pictures[0].size
        fit = lambda a, b: min(a / pw, b / ph)
        beside, under = (fit(w * .77 - 12, h - 24), fit(w * .23, h / 3 - 26)), (fit(w, h * .74 - 24), fit(w / 3 - 10, h * .26 - 28))
        wide = beside[0] * 1.02 >= under[0]
        a, b = beside if wide else under
        b = min(b, (a * ph - 52) / 3 / ph if wide else (a * pw - 24) / 3 / pw)
        main, small = [(max(1, int(pw * k)), max(1, int(ph * k))) for k in (a, b)]
        self.places, n = [None] * 4, 0
        for k in range(4):
            if k == self.large:
                self.places[k] = (0, 24, *main)
            else:
                self.places[k] = (main[0] + 12, 24 + n * (small[1] + 26), *small) if wide else (n * (small[0] + 12), main[1] + 50, *small)
                n += 1
        return max(p[0] + p[2] for p in self.places), max(p[1] + p[3] for p in self.places)

    def draw(self):
        rec, w, h = self.rec, self.screen.winfo_width(), self.screen.winfo_height()
        if w < 200 or h < 150:
            return
        if self.sized != (w, h):
            all_ = self.arrange(w, h)
            self.edge = (w - all_[0]) // 2, (h - all_[1]) // 2
            way = lambda p, s: Image.Resampling.NEAREST if s[0] >= p.width * 2 else Image.Resampling.BOX if s[0] < p.width else Image.Resampling.BILINEAR
            self.small = [p.resize(s[2:], way(p, s[2:])) for p, s in zip(rec.pictures, self.places)]
            self.frame = Image.new("RGB", all_, GROUND)
            on = ImageDraw.Draw(self.frame)
            for k, (x, y, a, b) in enumerate(self.places):
                on.text((x, y - 20), f"{k + 1}  {TITLES.get(rec.kind, TITLES[None])[k]}", TEXT if k == self.large else SOFT, font_size=13)
                on.rectangle((x, y, x + a - 1, y + b - 1), "#26292f")
            self.shown, self.sized = [None] * (rec.strips if rec.order == ROWS else 1), (w, h)
        if rec.order == ROWS:
            for s in range(rec.strips):
                n = rec.ready(s, self.at)
                if n and n != self.shown[s]:
                    for (x, y, a, b), p in zip(self.places, self.small):
                        box = rec.box(rec.starts[s], rec.starts[s] + n, a, b)
                        self.frame.paste(p.crop(box), (x + box[0], y + box[1]))
                    self.shown[s] = n
        else:
            n = rec.rounds(self.at)
            if n and n != self.shown[0]:
                for k, (x, y, a, b) in enumerate(self.places):
                    self.frame.paste(self.partly(k, n, (a, b)), (x, y))
                self.shown[0] = n
        image = self.frame.copy()
        self.place(image)
        self.photo_image = ImageTk.PhotoImage(image)
        self.screen.configure(image=self.photo_image, text="")
        self.line.delete("all")
        a, done = self.line.winfo_width(), min(1, self.at / rec.length)
        self.line.create_rectangle(0, 7, a, 11, fill="#33373f", outline="")
        self.line.create_rectangle(0, 7, a * done, 11, fill="#5a9be8", outline="")
        self.line.create_oval(max(0, a * done - 12), 3, max(12, a * done), 15, fill=TEXT, outline="")
        self.info.configure(text=f"{min(self.at, rec.length):.2f} of {rec.length:.2f} s")

    def partly(self, k, n, to):
        """A picture after n rounds, when all of it is worked on at once."""
        rec, whole = self.rec, self.small[k]
        if n >= len(rec.times):
            return whole
        if rec.order == BOARD:
            return Image.composite(whole, Image.new("RGB", to, "#26292f"), rec.board.resize(to, Image.Resampling.BOX if to[0] < rec.board.width else Image.Resampling.NEAREST))
        step = 8 >> (n - 1)
        p = rec.pictures[k]
        return p.resize((max(1, p.width // step), max(1, p.height // step)), Image.Resampling.NEAREST).resize(to, Image.Resampling.NEAREST) if step > 1 else whole

    def chosen(self):
        """The place that is shown in detail: the one at the mouse, or one that is being worked on."""
        rec, spot = self.rec, self.over(self.mouse)
        if spot:
            known = [l for k, v in enumerate(rec.looks) if v for l in v[:math.ceil(rec.share(k, self.at) * len(v))]]
            pw, ph = rec.pictures[0].size
            return min(known, key=lambda l: sum(((a - b) * c) ** 2 for a, b, c in zip(rec.spot(l[0], l[1], 1, 1), spot[1:], (pw, ph))), default=None)
        share = rec.share(self.band, self.at)
        if not 0 < share < 1 or not rec.looks[self.band]:  # follow a band that is being worked on
            active = [k for k in range(len(rec.looks)) if 0 < rec.share(k, self.at) < 1 and rec.looks[k]]
            self.band = min(active, key=lambda k: abs(k - len(rec.looks) // 2), default=self.band)
        looks = rec.looks[self.band] or next((l for l in reversed(rec.looks) if l), None)
        return looks and looks[min(len(looks) - 1, int(rec.share(self.band, self.at) * len(looks)))]

    def place(self, image):
        """What counts for the place at the white ring."""
        rec, look = self.rec, self.chosen()
        if not look:
            return
        x, y, guess, spread, real, bits, places, weights, values = look
        d = ImageDraw.Draw(image)
        for k, (px, py, w, h) in enumerate(self.places):
            a, b = rec.spot(x, y, w, h)
            r = 6 if k == self.large else 4
            d.ellipse((px + a - r, py + b - r, px + a + r, py + b + r), outline="#000000", width=4)
            d.ellipse((px + a - r, py + b - r, px + a + r, py + b + r), outline=TEXT, width=2)
        c = self.near
        c.delete("all")
        if rec.kind == BYTES:
            return self.bytes(look)
        bayer = rec.kind == 0 and rec.cell == 4
        far = max(max(abs(a), abs(b)) for a, b in places) if places else 0
        to_y, to_x = lambda v: v, lambda v: v
        if far > 9:  # those that are far away are drawn nearer
            rows, columns = (sorted({p[k] for p in places} | {0}) for k in (0, 1))
            to_y, to_x = lambda v: rows.index(v) - rows.index(0), lambda v: columns.index(v) - columns.index(0)
        ups, rights = [to_y(p[0]) for p in places] + [0], [abs(to_x(p[1])) for p in places] + [1]
        z = min(22, 116 / (max(ups) - min(ups) + 1), (200 if far > 9 else 280) / (2 * max(rights) + 1))
        middle, bottom = 195 if far > 9 else 150, 63 + z * (max(ups) + min(ups)) / 2
        own = sum(w for p, w in zip(places, weights) if p == (0, 0))
        seen = {}
        for p, w in zip(places, weights):  # a place can count twice
            seen[p] = seen.get(p, 0) + w
        for (up, right), weight in list(seen.items()) + [((0, 0), 0)]:
            if (up, right) == (0, 0) and weight:
                continue  # the frame before
            px, py, here = middle + to_x(right) * z, bottom - to_y(up) * z, not (up or right)
            colour = COLOURS[((y - up) & 1) * 2 + ((x + right) & 1)][0] if bayer else "#b9c0cc"
            e = z / 2 - 1
            c.create_rectangle(px - e, py - e, px + e, py + e, fill="#1d2026", outline=TEXT if here else "#30343c", width=2 if here else 1)
            r = min(e, 1.2 * e * abs(own if here else weight) ** 0.5)
            if here and own:
                c.create_oval(px - r, py - r, px + r, py + r, fill="", outline="#ffd166", width=3)
            elif here:
                c.create_oval(px - e / 3, py - e / 3, px + e / 3, py + e / 3, fill=colour, outline="")
            elif r > .8:
                c.create_oval(px - r, py - r, px + r, py + r, fill=colour if weight > 0 else "", outline=colour)
        if far > 9:
            c.create_text(4, 4, text=f"up to {far} pixels away", fill=SOFT, anchor="nw", font=(style.FONT, system.points(8)))
        name = COLOURS[(y & 1) * 2 + (x & 1)][1] + " pixel" if bayer else "pixel" if rec.kind == 0 else "number" if rec.kind == WAVELET else "detail" if rec.kind in FILM else "brightness"
        off = real - guess
        lines = [f"{name:<12}{real:9.0f}", f"predicted   {guess:9.1f}", f"error       {off:+9.1f}" + (f" (\u00b1{spread:.1f})" if 0 < spread < 100 else f" (\u00b1{spread:.0f})" if spread else "")]
        self.numbers.configure(text="\n".join(lines + [f"stored in   {bits:9.1f} bits"]))

    def bytes(self, look):
        x, y, guess, _, real, bits, places, _, values = look
        c, z = self.near, 31
        for (up, right), v in list(zip(places, values)) + [((0, 0), real)]:
            px, py, here = 280 + right * z, 88 - up * 48, not right
            c.create_rectangle(px - 14, py - 14, px + 14, py + 14, fill="#1d2026", outline=("#ffd166" if up else TEXT) if here else "#30343c", width=2 if here else 1)
            c.create_text(px, py, text=f"{int(v):02X}", fill="#ffd166" if up and here else TEXT, font=(style.MONO, system.points(10)))
        if self.rec.method != "bits":
            c.create_text(4, 10, text="where it appeared before" if len(places) > 8 else "these bytes are new", fill=SOFT, anchor="w", font=(style.FONT, system.points(8)))
        name = lambda v: f"{int(v):02X}" + (f"  '{chr(int(v))}'" if 32 <= v < 127 else "")
        self.numbers.configure(text="\n".join((f"byte        {name(real)}", f"predicted   {name(guess)}", "as expected" if guess == real else "a surprise", f"stored in   {bits:.1f} bits")))
