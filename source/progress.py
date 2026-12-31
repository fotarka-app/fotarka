"""What shows that work goes on: a wheel that turns, the speed, and a map of the folder that becomes an archive."""
import collections, math, os, tkinter as tk
from tkinter import font, ttk
from PIL import Image, ImageDraw, ImageTk
import style

size = style.size
STEPS = 12


def wheels(label):
    """The pictures of the wheel in the colours of now, as high as the text."""
    root, side = label._root(), font.nametofont("TkDefaultFont", label).metrics("linespace")
    key = side, style.C["line"], style.C["bar"]
    if key not in (all := root.__dict__.setdefault("wheels", {})):
        big, made = side * 4, []
        for k in range(STEPS):
            i = Image.new("RGBA", (big + 20, big), (0, 0, 0, 0))  # some room before the text
            d, box, turn = ImageDraw.Draw(i), (6, 6, big - 7, big - 7), 360 * k / STEPS
            d.ellipse(box, outline=style.C["line"], width=max(6, big // 8))
            d.arc(box, turn, turn + 100, fill=style.C["bar"], width=max(6, big // 8))
            made.append(ImageTk.PhotoImage(i.resize((side + 5, side), Image.LANCZOS), master=root))
        all[key] = made
    return all[key]


def turn(label, busy):
    """A wheel turns in front of the text of this label as long as `busy` says so."""
    label.turning = False
    step = 0

    def look():
        nonlocal step
        if not label.winfo_exists():
            return
        if busy():
            step += 1
            label.configure(image=wheels(label)[step % STEPS], compound="left")
            label.turning = True
        elif label.turning:
            label.turning = False
            if any(str(p) in map(str, label.tk.splitlist(label["image"])) for w in label._root().wheels.values() for p in w):  # it may show something else now
                label.configure(image="")
        label.after(80 if label.turning else 200, look)
    look()


class Speed:
    """Bytes per second in the last moments. Files that say nothing until they are done need a longer look back."""
    def __init__(self):
        self.seen = collections.deque()

    def of(self, spent, done):
        s = self.seen
        if s and (spent < s[-1][0] or done < s[-1][1]):  # other work
            s.clear()
        if not s or spent - s[-1][0] >= .2:
            s.append((spent, done))
        while len(s) > 2 and spent - s[1][0] >= 10:
            s.popleft()
        a, b = s[0]
        if spent - a < 1 or done <= b:
            a = b = 0
        return (done - b) / (spent - a) if spent - a >= 1 else 0

    def text(self, spent, done):
        return rate(self.of(spent, done))


def rate(v):
    v /= 1e6
    return "" if v <= 0 else f"{v:.0f} MB/s" if v >= 10 else f"{v:.1f} MB/s" if v >= .1 else f"{v * 1000:.0f} KB/s"


def bare(path):
    """Without the first characters that very long names need."""
    return "\\\\" + path[8:] if path.startswith("\\\\?\\UNC\\") else path[4:] if path.startswith("\\\\?\\") else path


def short(text, room, measure):
    """The start and the end of a long path: the name of the file is at its end."""
    if measure(text) <= room or len(text) < 8:
        return text
    low, high = 4, len(text)
    while low < high:  # the longest that fits
        n = (low + high + 1) // 2
        if measure(text[:n // 3] + "..." + text[-(n - n // 3):]) <= room:
            low = n
        else:
            high = n - 1
    return text[:low // 3] + "..." + text[-(low - low // 3):]


def mix(a, b, part):
    a, b = (tuple(int(c[k:k + 2], 16) for k in (1, 3, 5)) for c in (a, b))
    return "#" + "".join(f"{round(x + (y - x) * part):02x}" for x, y in zip(a, b))


class Folder(ttk.Frame):
    """The whole folder as rows of squares, from its first file to its last. Each stands for the same number of bytes, so a large video has many of them, and many small photos share one."""
    CELL, ROWS = 12, 6
    WORDS = "Waiting", "Being packed", "Packed", "Checked"

    def __init__(self, parent):
        super().__init__(parent)
        self.name = tk.StringVar(self)
        self.line = ttk.Label(self, textvariable=self.name)
        self.line.pack(anchor="w", fill="x")
        self.map = tk.Canvas(self, height=self.CELL * self.ROWS, width=600, highlightthickness=0, borderwidth=0, takefocus=0)
        self.map.access_name = "Map of the folder. The text above it says the same in words."
        self.map.pack(fill="x", pady=(4, 2))
        self.key = tk.Canvas(self, height=18, width=600, highlightthickness=0, borderwidth=0, takefocus=0)
        self.key.access_name = "Grey: waiting, orange: being packed, blue: packed, green: checked."
        self.key.pack(anchor="w")
        self.map.bind("<Configure>", lambda e: self.lay())
        self.begin("", [])

    def begin(self, top, files):
        """`files`: every path with its size, in any order."""
        files = sorted(((bare(p), n) for p, n in files), key=lambda f: f[0].split("\\"))
        self.top, self.files, self.start, self.known, at = bare(top), files, [], {}, 0
        for k, (p, n) in enumerate(files):
            self.known[os.path.normcase(p)] = k
            self.start.append(at)
            at += n
        self.whole, self.active, self.ended, self.read, self.part, self.checked = at, {}, set(), 0, 0, 0
        self.name.set("")
        self.lay()

    def told(self, what, path):
        """A file is begun, or packed."""
        k = self.known.get(os.path.normcase(bare(path)))
        if k is None:
            return
        if what == "file":
            self.active[k] = True
        elif k not in self.ended:
            self.active.pop(k, None)
            self.ended.add(k)
            self.read += self.files[k][1]
            self.fill(k)

    def colours(self):
        c = style.C
        return c["line"], "#e08a1e" if c["back"] == style.LIGHT["back"] else "#f0a040", c["bar"], c["good"]

    def lay(self):
        """The squares, for this width."""
        self.across = max(1, self.map.winfo_width() // self.CELL)
        n = self.across * self.ROWS if self.whole else 0
        self.done, self.shown = [0.0] * n, [None] * n
        self.each = self.whole / n if n else 1
        self.map.delete("all")
        for w in (self.map, self.key):
            w.configure(background=style.C["back"] if style.C["back"] == style.DARK["back"] else "SystemButtonFace")
        self.cells = [self.map.create_rectangle(x := k % self.across * self.CELL, y := k // self.across * self.CELL, x + self.CELL - 2, y + self.CELL - 2, width=0, fill=style.C["line"]) for k in range(n)]
        for k in self.ended:
            self.fill(k)
        self.key.delete("all")
        x = 0
        for colour, text in zip(self.colours(), self.WORDS):
            self.key.create_rectangle(x, 4, x + 10, 14, fill=colour, width=0)
            t = self.key.create_text(x + 16, 9, text=text, anchor="w", fill=style.C["grey"], font="TkDefaultFont")
            x = self.key.bbox(t)[2] + 14
        self.draw()

    def over(self, start, n):
        """The squares that these bytes have a part in, and how much of each."""
        end = start + n
        k = int(start / self.each)
        while n and k < len(self.done) and k * self.each < end:
            yield k, (min(end, (k + 1) * self.each) - max(start, k * self.each)) / self.each
            k += 1

    def fill(self, k):
        for c, part in self.over(self.start[k], self.files[k][1]):
            self.done[c] += part

    def inside(self):
        """How far the only file in work is, in bytes. None: there are several, or it doesn't say."""
        if len(self.active) == 1:
            n = self.files[next(iter(self.active))][1]
            return min(n, self.part - self.read) if self.part > self.read else None

    def draw(self):
        waiting, working, packed, good = self.colours()
        now, extra = set(), {}
        for k in list(self.active):
            now.update(c for c, _ in self.over(self.start[k], self.files[k][1]))
        if n := self.inside():
            extra = dict(self.over(self.start[next(iter(self.active))], n))
        for c in range(len(self.done)):
            part = round(min(1, self.done[c] + extra.get(c, 0)) * 6) / 6
            colour = good if (c + 1) <= self.checked * len(self.done) else (packed if part == 1 else working) if c in now else mix(waiting, packed, part)
            if colour != self.shown[c]:
                self.shown[c] = colour
                self.map.itemconfigure(self.cells[c], fill=colour)
        if self.active:
            self.name.set(self.now())

    def now(self):
        """The file in work, in words."""
        if not self.active:
            return ""
        k = next(iter(self.active))  # the one that has been in work for the longest time
        p, n = self.files[k]
        path = p[len(self.top):].lstrip("\\") if self.top and os.path.normcase(p).startswith(os.path.normcase(self.top) + "\\") else os.path.basename(p)
        inside, more = self.inside(), len(self.active) - 1
        end = f"  ({size(n)}" + (f", {100 * inside // n}%" if inside and n else "") + ")" + (f"  and {more} more" if more else "")
        measure = font.nametofont("TkDefaultFont", self).measure
        return "Now: " + short(path, max(200, self.winfo_width()) - measure("Now: " + end) - 8, measure) + end

    def check(self, part):
        """The finished archive is read again: how much of it."""
        self.checked = part
        self.active.clear()
        self.name.set("All files are packed. The archive is now read from the disk again.")
        self.draw()
