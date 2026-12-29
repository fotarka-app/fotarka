"""Shows how the compressor predicts the pixels, from a recording that fka.exe makes while it works."""
import bisect, os, struct, subprocess, tempfile, threading, time, tkinter as tk
from tkinter import ttk
from PIL import Image, ImageDraw, ImageTk
import style

TITLES = {None: ("The picture so far", "What was predicted", "Prediction error (stronger)", "Space each part needs"),
          0: ("The photo so far", "What was predicted", "Prediction error (stronger)", "Space each part needs"),
          6: ("Detail and movement", "What was expected", "Difference", "Space each part needs"),
          7: ("Detail and movement", "What was expected", "Difference", "Space each part needs")}
PIXEL = "The square with the white border is predicted from the pixels around it that are already known. A bigger circle counts more; a hollow one is subtracted."
BLOCK = "The square with the white border is a block of {0} pixels. Its {1} is predicted from the blocks around it that are already known. A circle in the middle stands for the frame before. A hollow circle is subtracted."
NOISE = "Grey in the error picture means a perfect prediction. What is left there is mostly noise.\n\n"
HEAT_TEXT = "In the last picture, dark blue needs little space and yellow needs a lot."
VIDEO = ("The film was compressed by its camera already: every frame holds only movements, and the detail that they don't explain. This view shows those.\n\n"
         "Bright blocks have much detail, black ones have none. {} Grey blocks don't.\n\nThe better the expected picture fits, the smaller the file.\n\n")
# What is predicted, its name, the text about the prediction, the text about the pictures.
KINDS = {0: ("pixel", PIXEL, "Each band is worked on by its own thread, all at the same time.\n\n" + NOISE + HEAT_TEXT),
         1: ("pixel", PIXEL, "A large picture has several bands, each with its own thread.\n\n" + NOISE + HEAT_TEXT),
         2: ("block", BLOCK.format("8 x 8", "brightness"), "A JPEG consists of blocks. The pictures show the mean colour of each; its details are predicted too, and count for the space.\n\n" + NOISE + HEAT_TEXT),
         3: ("block", BLOCK.format("4 x 4", "brightness"), "A HAP frame has two colours for every block. The pictures show their mean.\n\n" + NOISE + HEAT_TEXT),
         4: ("block", BLOCK.format("8 x 8", "brightness"), "A ProRes frame consists of blocks. The pictures show the mean colour of each; its details are predicted too, and count for the space.\n\n" + NOISE + HEAT_TEXT),
         5: ("block", BLOCK.format("16 x 16", "brightness"), "A RED frame consists of blocks. The pictures show the mean of each; its details are predicted too, and count for the space.\n\n" + NOISE + HEAT_TEXT),
         6: ("block", BLOCK.format("4 x 4", "detail"), VIDEO.format("A colour shows that a block moves, and in which direction.") + HEAT_TEXT),
         8: ("block", BLOCK.format("8 x 8", "brightness"), "ProRes RAW holds the light of the sensor itself: red, blue and two times green. The pictures show the mean green of each block; the rest is predicted too, and counts for the space.\n\n" + NOISE + HEAT_TEXT),
         7: ("block", BLOCK.format("4 x 4", "detail"), VIDEO.format("A colour shows that a block moves in another way than its neighbours.") + HEAT_TEXT)}
TURN = {4: Image.Transpose.FLIP_TOP_BOTTOM, 3: Image.Transpose.ROTATE_180, 6: Image.Transpose.ROTATE_270, 8: Image.Transpose.ROTATE_90}
COLOURS = (("#d9534f", "red"), ("#4caf50", "green"), ("#4caf50", "green"), ("#4a86e8", "blue"))
HEAT = [c for i in range(256) for c in (min(255, max(0, int((i - 70) * 2.6))), min(255, max(0, int((i - 125) * 2.4))), max(0, min(255, int(40 + i * 1.1)) - max(0, int((i - 110) * 2.2))))]


class Recording:
    def __init__(self, path):
        with open(path, "rb") as f:
            d = f.read()
        if d[:8] != b"ARWTRC2\0":
            raise ValueError("This recording can't be read.")
        self.kind, self.w, self.h, self.strips, self.turn, looks, near, self.cell = struct.unpack_from("<8I", d, 8)
        shape, self.turn = self.turn >> 8, self.turn & 255  # 1: every second row, 2: two pixels in one
        self.starts = struct.unpack_from(f"<{self.strips + 1}I", d, 40)
        at = 44 + 4 * self.strips
        self.places = [struct.unpack_from("<2b", d, at + 2 * k) for k in range(near)]
        at += 2 * near
        self.times = [t / 1e6 for t in struct.unpack_from(f"<{self.h}I", d, at)]
        at += 4 * self.h
        self.pictures = []
        for mode, bytes_ in (("RGB", 3), ("RGB", 3), ("L", 1), ("L", 1)):
            n = self.w * self.h * bytes_
            self.pictures.append(Image.frombytes(mode, (self.w, self.h), d[at:at + n]))
            at += n
        heat = Image.frombytes("P", self.pictures[3].size, self.pictures[3].tobytes())
        heat.putpalette(HEAT)
        self.pictures = [p.convert("RGB") for p in self.pictures[:3]] + [heat.convert("RGB")]
        if shape:
            self.pictures = [p.resize((self.w * (1 + (shape >> 1)), self.h * (1 + (shape & 1))), Image.Resampling.NEAREST) for p in self.pictures]
        if self.turn in TURN:
            self.pictures = [p.transpose(TURN[self.turn]) for p in self.pictures]
        self.looks = [[] for _ in range(self.strips)]
        form = struct.Struct(f"<3I4f{2 * near}f")
        for k in range(looks):
            v = form.unpack_from(d, at + k * form.size)
            self.looks[v[0]].append(v[1:7] + (v[7:7 + near], v[7 + near:]))
        for l in self.looks:
            l.sort(key=lambda v: (v[1] // 16, v[0]))
        self.name = d[at + looks * form.size:].decode("utf-8", "replace")
        self.length = max(self.times) or 0.001

    def ready(self, strip, t):
        """Rows of points that this strip has finished at this moment."""
        a, b = self.starts[strip:strip + 2]
        return bisect.bisect_right(self.times, t, a, b) - a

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
        a, b = x / self.cell / self.w, y / self.cell / self.h
        a, b = {8: (b, 1 - a), 6: (1 - b, a), 3: (1 - a, 1 - b), 4: (a, 1 - b)}.get(self.turn, (a, b))
        return a * w, b * h


class Watch(tk.Toplevel):
    """Plays recordings: of one photo, or of the photos that are being worked on."""
    always_dark = True  # colours are judged better on dark ground

    def __init__(self, root, exe, threads):
        super().__init__(root, background="#16181c")
        self.exe, self.threads = exe, threads
        self.title("Prediction view")
        self.geometry("1240x820")
        self.minsize(860, 560)
        self.update_idletasks()
        style.title_bar(self, True)
        self.folder = tempfile.mkdtemp(prefix="fotarka_watch_")
        self.next = os.path.join(self.folder, "next.trace")
        self.rec = self.frame = self.failed = None
        self.follow, self.busy, self.playing, self.at, self.last, self.sized = False, False, True, 0.0, time.time(), None
        side = tk.Frame(self, background="#16181c", width=300)
        side.pack(side="right", fill="y", padx=(0, 10), pady=10)
        side.pack_propagate(False)
        text = lambda t, s=10, c="#cfd3da", b="normal": tk.Label(side, text=t, background="#16181c", foreground=c, font=("Segoe UI", s, b), justify="left", wraplength=290, anchor="w")
        self.head = text("Predicting one pixel", 13, "#ffffff", "bold")
        self.head.pack(fill="x")
        self.about = text(PIXEL)
        self.about.pack(fill="x", pady=(2, 6))
        self.near = tk.Canvas(side, width=290, height=130, background="#0e0f12", highlightthickness=0)
        self.near.pack()
        self.numbers = text("", 11, "#ffffff")
        self.numbers.configure(height=6, anchor="nw", font=("Consolas", 11))
        self.numbers.pack(fill="x", pady=(8, 12))
        text("What the pictures show", 13, "#ffffff", "bold").pack(fill="x")
        self.meaning = text(KINDS[0][2])
        self.meaning.pack(fill="x", pady=(2, 0))
        bar = tk.Frame(self, background="#16181c")
        bar.pack(side="bottom", fill="x", padx=10, pady=(0, 10))
        self.button = ttk.Button(bar, text="Pause", width=8, command=self.pause)
        self.button.pack(side="left")
        ttk.Button(bar, text="Again", width=8, command=self.again).pack(side="left", padx=6)
        self.speed = tk.DoubleVar(self, -2.3)
        tk.Label(bar, text="Slower", background="#16181c", foreground="#cfd3da").pack(side="left", padx=(12, 4))
        ttk.Scale(bar, variable=self.speed, from_=-6, to=0, length=180).pack(side="left")
        tk.Label(bar, text="Real speed", background="#16181c", foreground="#cfd3da").pack(side="left", padx=4)
        self.info = tk.Label(bar, background="#16181c", foreground="#cfd3da", anchor="w")
        self.info.pack(side="left", fill="x", expand=True, padx=12)
        self.screen = tk.Label(self, background="#16181c", foreground="#cfd3da", font=("Segoe UI", 12))
        self.screen.pack(fill="both", expand=True, padx=10, pady=10)
        self.bind("<space>", lambda e: self.pause())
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

    def photo(self, path):
        """Records one photo, or one frame of a video. Nothing is saved from it."""
        self.follow, self.busy, self.failed, self.rec = False, True, None, None
        self.screen.configure(image="", text=f"Working on {os.path.basename(path)}...")
        threading.Thread(target=self.record, args=(path, os.path.join(self.folder, "one.trace"), str(self.threads())), daemon=True).start()

    def record(self, path, out, threads):
        try:
            r = subprocess.run([self.exe, "watch", path, out, threads], capture_output=True, encoding="utf-8", errors="replace", creationflags=subprocess.CREATE_NO_WINDOW)
            if r.returncode:
                raise ValueError(r.stderr.strip() or "This file can't be shown.")
            rec = Recording(out)
            rec.name = path
            os.unlink(out)
            self.failed = rec
        except (OSError, ValueError, struct.error) as e:
            self.failed = str(e)

    def live(self):
        """From now on, shows photos that are being worked on."""
        self.follow = True
        if not self.rec:
            self.screen.configure(image="", text="Waiting for the next photo or video...")

    def play(self, rec):
        self.rec, self.busy, self.at, self.sized, self.playing, self.last = rec, False, 0.0, None, True, time.time()
        self.band = rec.strips // 2
        unit, about, meaning = KINDS.get(rec.kind, KINDS[1])
        self.head.configure(text=f"Predicting one {unit}")
        self.about.configure(text=about)
        self.meaning.configure(text=meaning)
        self.near.delete("all")
        self.numbers.configure(text="")
        self.button.configure(text="Pause")
        self.title(f"Prediction view - {os.path.basename(rec.name)}")

    def pause(self):
        if self.rec and self.at >= self.rec.length:
            return self.again()
        self.playing = not self.playing
        self.button.configure(text="Pause" if self.playing else "Play")

    def again(self):
        if self.rec:
            self.play(self.rec)

    def tick(self):
        now = time.time()
        if self.failed is not None:
            result, self.failed = self.failed, None
            if isinstance(result, str):
                self.busy = False
                self.screen.configure(image="", text=result)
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
                self.at += min(0.2, now - self.last) * 2 ** self.speed.get()
                self.draw()
                if self.at >= self.rec.length:
                    self.button.configure(text="Play")
            elif self.sized != (self.screen.winfo_width(), self.screen.winfo_height()):
                self.draw()
        self.last = now
        self.timer = self.after(33, self.tick)

    def draw(self):
        rec, w, h = self.rec, self.screen.winfo_width(), self.screen.winfo_height()
        if w < 200 or h < 150:
            return
        if self.sized != (w, h):
            pw, ph = rec.pictures[0].size
            k = min((w - 10) / 2 / pw, (h - 50) / 2 / ph)
            self.size = max(1, int(pw * k)), max(1, int(ph * k))
            self.small = [p.resize(self.size) for p in rec.pictures]
            self.frame = Image.new("RGB", (self.size[0] * 2 + 10, self.size[1] * 2 + 50), "#16181c")
            self.draw_on = ImageDraw.Draw(self.frame)
            for k, t in enumerate(TITLES.get(rec.kind, TITLES[None])):
                self.draw_on.text((self.corner(k)[0] + 2, self.corner(k)[1] - 18), t, "#ffffff", font_size=13)
            self.shown, self.sized = [None] * rec.strips, (w, h)
            for k in range(4):
                x, y = self.corner(k)
                self.frame.paste("#26292f", (x, y, x + self.size[0], y + self.size[1]))
        for s in range(rec.strips):
            n = rec.ready(s, self.at)
            if n and n != self.shown[s]:
                box = rec.box(rec.starts[s], rec.starts[s] + n, *self.size)
                for k in range(4):
                    x, y = self.corner(k)
                    self.frame.paste(self.small[k].crop(box), (x + box[0], y + box[1]))
                self.shown[s] = n
        image = self.frame.copy()
        self.pixel(image)
        self.photo_image = ImageTk.PhotoImage(image)
        self.screen.configure(image=self.photo_image, text="")
        slow = 2 ** -self.speed.get()
        self.info.configure(text=f"{min(self.at, rec.length):.2f} of {rec.length:.2f} s of real work" + (f",  shown {slow:.0f} times slower" if slow >= 1.5 else ""))

    def corner(self, k):
        return k % 2 * (self.size[0] + 10), k // 2 * (self.size[1] + 25) + 20

    def pixel(self, image):
        """The neighbours that count for the pixel at the white ring."""
        rec = self.rec
        share = lambda s: rec.ready(s, self.at) / max(1, rec.starts[s + 1] - rec.starts[s])
        if not 0 < share(self.band) < 1:  # follow a band that is being worked on
            active = [s for s in range(rec.strips) if 0 < share(s) < 1]
            self.band = min(active, key=lambda s: abs(s - rec.strips // 2), default=self.band)
        s = self.band
        looks = rec.looks[s]
        done = share(s)
        if not looks:
            return
        x, y, guess, spread, real, bits, weights, values = looks[min(len(looks) - 1, int(done * len(looks)))]
        a, b = rec.spot(x, y, *self.size)
        d = ImageDraw.Draw(image)
        for k in range(4):
            p, q = self.corner(k)
            d.ellipse((p + a - 5, q + b - 5, p + a + 5, q + b + 5), outline="#ffffff", width=2)
        c, z = self.near, 22
        c.delete("all")
        raw, before = rec.kind == 0, None
        for k, ((up, right), weight) in enumerate(zip(rec.places + [(0, 0)], weights + (0,))):
            px, py = 145 + right * z, 110 - up * z
            colour = COLOURS[((y - up) & 1) * 2 + ((x + right) & 1)][0] if raw else "#b9c0cc"
            if not (up or right) and k < len(rec.places):  # the frame before
                before = weight
                continue
            c.create_rectangle(px - 10, py - 10, px + 10, py + 10, fill="#1d2026", outline="#ffffff" if not (up or right) else "#30343c", width=2 if not (up or right) else 1)
            r = min(10, 13 * abs(weight) ** 0.5)
            if before:
                r = min(9, 13 * abs(before) ** 0.5)
                c.create_oval(px - r, py - r, px + r, py + r, fill="", outline="#ffd166", width=3)
            elif not (up or right):
                c.create_oval(px - 4, py - 4, px + 4, py + 4, fill=colour, outline="")
            elif r > 1:
                c.create_oval(px - r, py - r, px + r, py + r, fill=colour if weight > 0 else "", outline=colour)
        name = COLOURS[(y & 1) * 2 + (x & 1)][1] + " pixel" if raw else "brightness" if rec.kind < 6 else "detail"
        lines = [name, f"predicted {guess:9.1f}", f"real      {real:9.0f}", f"error     {real - guess:+9.1f}"]
        if spread:
            lines.append(f"expected  {'±' + format(spread, '.1f'):>9}")
        self.numbers.configure(text="\n".join(lines + [f"stored in {bits:9.1f} bits"]))
