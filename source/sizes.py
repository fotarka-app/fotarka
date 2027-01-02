"""What the list of an archive shows besides text: the icons of Windows, bars that compare the sizes, and a map of all files."""
import ctypes, os, tkinter as tk, tkinter.font
from ctypes import wintypes as w
from PIL import Image, ImageTk
import options, style, system
from system import WINDOWS

size = style.size


# -- the icons that Explorer shows
if WINDOWS:
    class Info(ctypes.Structure):
        _fields_ = [("icon", w.HICON), ("number", ctypes.c_int), ("what", w.DWORD), ("name", ctypes.c_wchar * 260), ("kind", ctypes.c_wchar * 80)]


    class Head(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("wide", w.LONG), ("high", w.LONG), ("planes", w.WORD), ("bits", w.WORD), ("more", w.DWORD * 6)]


    shell, user, gdi = ctypes.WinDLL("shell32"), ctypes.WinDLL("user32"), ctypes.WinDLL("gdi32")
    shell.SHGetFileInfoW.argtypes = [w.LPCWSTR, w.DWORD, ctypes.c_void_p, w.UINT, w.UINT]
    user.DestroyIcon.argtypes = [w.HICON]
    user.DrawIconEx.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int, w.HICON, ctypes.c_int, ctypes.c_int, w.UINT, w.HANDLE, w.UINT]
    gdi.CreateCompatibleDC.argtypes, gdi.CreateCompatibleDC.restype = [w.HDC], w.HDC
    gdi.CreateDIBSection.argtypes, gdi.CreateDIBSection.restype = [w.HDC, ctypes.c_void_p, w.UINT, ctypes.c_void_p, w.HANDLE, w.DWORD], w.HANDLE
    gdi.SelectObject.argtypes, gdi.SelectObject.restype = [w.HDC, w.HANDLE], w.HANDLE
    gdi.DeleteObject.argtypes, gdi.DeleteDC.argtypes = [w.HANDLE], [w.HDC]


    def drawn(icon, side, back):
        """An icon of Windows on this colour, as a picture."""
        head, bits = Head(40, side, -side, 1, 32), ctypes.c_void_p()
        dc = gdi.CreateCompatibleDC(None)
        sheet = gdi.CreateDIBSection(dc, ctypes.byref(head), 0, ctypes.byref(bits), None, 0)
        if not sheet:
            gdi.DeleteDC(dc)
            return None
        before = gdi.SelectObject(dc, sheet)
        ctypes.memmove(bits, bytes((*back[::-1], 255)) * side * side, 4 * side * side)
        user.DrawIconEx(dc, 0, 0, icon, side, side, 0, None, 3)
        gdi.GdiFlush()
        image = Image.frombuffer("RGB", (side, side), ctypes.string_at(bits, 4 * side * side), "raw", "BGRX", 0, 1).copy()
        gdi.SelectObject(dc, before), gdi.DeleteObject(sheet), gdi.DeleteDC(dc)
        return image
else:
    drawn = system.desktop.drawn


class Icons:
    """One picture for every kind of file. Only the ending counts: the file itself is not looked at."""
    def __init__(self, window, side=16, room=None):
        """`room`: the width and height that they take, if other pictures stand among them."""
        self.room = room
        self.window, self.side, self.known, self.back = window, side, {}, None

    def of(self, name, folder=False):
        if self.back != style.C["field"]:  # other colours
            self.back, self.known = style.C["field"], {}
        end = os.sep if folder else os.path.splitext(name)[1].lower()
        if end not in self.known:
            self.known[end] = self.make("folder" if folder else "x" + end, folder)
        return self.known[end]

    def make(self, name, folder):
        if not WINDOWS:
            what = "folder" if folder else "packed" if options.packed(name) else ("photo", "video", "paper")[kind(name)]
            return self.beside(drawn(what, self.side, self.back), tuple(int(self.back[k:k + 2], 16) for k in (1, 3, 5)))
        i = Info()
        # an icon, a small one, by the name alone
        if not shell.SHGetFileInfoW(name, 0x10 if folder else 0x80, ctypes.byref(i), ctypes.sizeof(i), 0x111) or not i.icon:
            return ""
        try:
            back = tuple(int(self.back[k:k + 2], 16) for k in (1, 3, 5))
            image = drawn(i.icon, self.side, back)
            if not image:
                return ""
            return self.beside(image, back)
        finally:
            user.DestroyIcon(i.icon)

    def beside(self, image, back):
        """With some room before the name."""
        wide = Image.new("RGB", self.room or (self.side + 4, self.side), back)
        wide.paste(image, ((self.room[0] - 6 - self.side) // 2, (self.room[1] - self.side) // 2) if self.room else (0, 0))
        return ImageTk.PhotoImage(wide, master=self.window)


# -- colours
KINDS = ("Photos", "Videos", "Other files")
LIGHT, DARK = ("#257de0", "#f47230", "#00b894"), ("#338ced", "#e76624", "#00a888")  # also different for people who see colours in another way


def kind(name):
    end = os.path.splitext(name)[1].lower()
    return 1 if end in options.KINDS["take_video"] else 0 if end in options.RAWS or any(end in options.KINDS[k] for k in ("take_jpeg", "take_other")) else 2


def percent(after, before):
    return "<1%" if 0 < after < before / 200 else f"{100 * after / before:.0f}%"


def colour(n):
    return (DARK if style.C["back"] == style.DARK["back"] else LIGHT)[n]


def pale(c, part=.3):
    """This colour, almost gone in the ground."""
    a, b = (tuple(int(x[k:k + 2], 16) for k in (1, 3, 5)) for x in (c, style.C["field"]))
    return "#%02x%02x%02x" % tuple(round(p * part + q * (1 - part)) for p, q in zip(a, b))


class Bars(tk.Canvas):
    """Stands beside a list: how large each file was, and how much of that is left. The longest bar is the largest thing in the same folder."""
    def __init__(self, parent, tree, numbers):
        super().__init__(parent, width=170, highlightthickness=0, borderwidth=0)
        self.tree, self.numbers, self.waiting = tree, numbers, None  # numbers(row) -> (before, after, the largest before in the same folder)
        self.access_name = "Bars: the size of each file, and how much of it is left. The columns of the list show the same in numbers."
        self.bind("<Configure>", lambda e: self.soon())
        style.wheel(self, lambda n: tree.yview_scroll(3 * n, "units"))
        self.bind("<Button-1>", self.click)
        for event in ("<<TreeviewSelect>>", "<<TreeviewOpen>>", "<<TreeviewClose>>"):
            tree.bind(event, lambda e: self.soon(), add="+")

    def recolour(self):
        self.soon()

    def soon(self):
        if not self.waiting:
            self.waiting = self.after(15, self.draw)

    def click(self, e):
        if row := self.tree.identify_row(e.y):
            self.tree.selection_set(row)
            self.tree.focus(row)

    def draw(self):
        self.waiting = None
        C, wide = style.C, self.winfo_width()
        self.delete("all")
        self.configure(background=C["field"])
        first, y, chosen = True, 0, set(self.tree.selection())
        while y < self.winfo_height():
            row = self.tree.identify_row(y)
            box = row and self.tree.bbox(row)
            if not box:
                y += 4
                continue
            if first:
                self.create_rectangle(0, 0, wide, box[1], fill=C["button"], width=0)
                self.create_text(8, box[1] / 2, text="Size, and how much is left", anchor="w", fill=C["text"], font="TkDefaultFont")
                first = False
            top, high = box[1], box[3]
            if row in chosen:
                self.create_rectangle(0, top, wide, top + high, fill=C["choice"], width=0)
            before, after, most = self.numbers(row)
            if before and most:
                room = wide - 16
                a = max(2, room * before / most)
                b = min(a, max(1, a * after / before)) if after else 0
                one = "#ffffff" if row in chosen else colour(0)
                self.create_rectangle(8, top + 5, 8 + a, top + high - 5, fill=pale(colour(0), .35), width=0)
                if b:
                    self.create_rectangle(8, top + 5, 8 + b, top + high - 5, fill=one, width=0)
            y = top + high + 1


def shares(sizes, x, y, wide, high):
    """Cuts a rectangle in pieces as large as these sizes (the largest first), each as square as can be."""
    out, n, left = [], 0, float(sum(sizes))
    while n < len(sizes) and wide > 0 and high > 0 and left > 0:
        side, area = min(wide, high), wide * high / left
        took, best, m = 0., None, n
        while m < len(sizes):
            more = took + sizes[m]
            deep = more * area / side
            worst = max(deep / (sizes[k] * area / deep) if sizes[k] * area / deep < deep else (sizes[k] * area / deep) / deep for k in (n, m)) if sizes[m] else 1e18
            if best is not None and worst > best:
                break
            took, best, m = more, worst, m + 1
        deep, at = took * area / side, 0.
        for k in range(n, m):
            long = side * sizes[k] / took
            out.append((x, y + at, deep, long) if wide >= high else (x + at, y, long, deep))
            at += long
        x, y, wide, high = (x + deep, y, wide - deep, high) if wide >= high else (x, y + deep, wide, high - deep)
        left -= took
        n = m
    return out + [(x, y, 0, 0)] * (len(sizes) - n)


class Map(tk.Canvas):
    """All files as blocks: a block is as large as the original, and its bright part as what is left of it in the archive."""
    def __init__(self, parent, choose, told):
        super().__init__(parent, height=150, highlightthickness=0, borderwidth=0, takefocus=0)
        self.choose, self.told = choose, told  # called with the path that was clicked, and with a line of text about the one under the mouse
        self.access_name = "Map of the sizes. The list shows the same in numbers."
        self.inside, self.waiting, self.blocks, self.chosen, self.over = {}, None, [], (), None
        self.bind("<Configure>", lambda e: self.soon())
        self.bind("<Motion>", self.moved)
        self.bind("<Leave>", lambda e: self.moved(None))
        self.bind("<Button-1>", lambda e: (p := self.at(e.x, e.y)) and self.choose(p))

    def show(self, sizes):
        """{path: (before, after, folder?)}, folders with the sum of what is in them."""
        self.sizes, self.inside = sizes, {}
        for p in sizes:
            if p:
                self.inside.setdefault(p.rpartition(os.sep)[0], []).append(p)
        for l in self.inside.values():
            l.sort(key=lambda p: -sizes[p][0])
        self.soon()

    def recolour(self):
        self.soon()

    def soon(self):
        if not self.waiting:
            self.waiting = self.after(60, self.draw)

    def draw(self):
        self.waiting, self.blocks = None, []
        self.delete("all")
        self.configure(background=style.ground())
        self.lay("", 0, 0, self.winfo_width(), self.winfo_height())
        self.mark(self.chosen)

    def lay(self, folder, x, y, wide, high):
        paths = self.inside.get(folder, [])
        for p, (a, b, c, d) in zip(paths, shares([self.sizes[p][0] for p in paths], x, y, wide, high)):
            if c < 2 or d < 2:
                continue  # too small to be seen
            if self.sizes[p][2] and c > 8 and d > 8:
                named = 15 if c > 70 and d > 40 else 0
                if named:
                    self.words(a + 3, b + 1, c - 6, p.rpartition(os.sep)[2] + os.sep, style.C["text"])
                self.lay(p, a + 1, b + 1 + named, c - 2, d - 2 - named)
            else:
                self.block(p, a, b, c, d)

    def block(self, p, a, b, c, d):
        before, after, folder = self.sizes[p]
        one = colour(2 if folder else kind(p))
        c, d = max(1, c - 1), max(1, d - 1)  # a gap between them
        self.create_rectangle(a, b, a + c, b + d, fill=pale(one), width=0)
        part = d * min(1, after / before) if before else 0
        self.create_rectangle(a, b + d - part, a + c, b + d, fill=one, width=0)
        self.blocks.append((a, b, c, d, p))
        if c > 56 and d > 18:
            self.words(a + 4, b + 2, c - 8, p.rpartition(os.sep)[2], "#ffffff" if style.C["back"] == style.DARK["back"] else "#000000")
            if d > 34:
                self.words(a + 4, b + 17, c - 8, f"{size(before)} \u2192 {size(after)}", "#ffffff" if style.C["back"] == style.DARK["back"] else "#000000")

    def words(self, x, y, room, text, ink):
        """One line that ends where the block does."""
        font = tk.font.nametofont("TkDefaultFont", self)
        if font.measure(text) > room:
            while text and font.measure(text + "...") > room:
                text = text[:-1]
            text = text and text + "..."
        if text not in ("", "..."):
            shade = "#000000" if ink == "#ffffff" else "#ffffff" if ink == "#000000" else None
            for dx, dy in ((1, 1), (-1, 0)) if shade else ():
                self.create_text(x + dx, y + dy, text=text, anchor="nw", fill=shade, font=font)
            self.create_text(x, y, text=text, anchor="nw", fill=ink, font=font)

    def at(self, x, y):
        return next((p for a, b, c, d, p in self.blocks if a <= x < a + c + 1 and b <= y < b + d + 1), None)

    def moved(self, e):
        p = self.at(e.x, e.y) if e else None
        if p != self.over:
            self.over = p
            self.told(told(p, *self.sizes[p][:2]) if p else "")

    def mark(self, paths):
        """A frame around what is chosen in the list."""
        self.chosen = tuple(paths)
        self.delete("mark")
        if self.chosen:
            for a, b, c, d, p in self.blocks:
                if any(p == q or p.startswith(q + os.sep) for q in self.chosen):
                    self.create_rectangle(a, b, a + c - 1, b + d - 1, outline=style.C["text"], width=2, tags="mark")


def told(path, before, after):
    if before and not after:
        return f"{path}   {size(before)}, and takes up no space: the same file is in this archive twice"
    return f"{path}   {size(before)} \u2192 {size(after)}" + (f" ({percent(after, before)})" if before else "")


class Key(tk.Canvas):
    """What the colours of the map mean."""
    def __init__(self, parent):
        super().__init__(parent, height=18, width=560, highlightthickness=0, borderwidth=0)
        self.access_name = "Blue: photos, orange: videos, green: other files. The bright part shows how much is left."
        self.recolour()

    def recolour(self):
        self.delete("all")
        self.configure(background=style.ground())
        x = 0
        for n, text in enumerate((*KINDS, "Pale: the original   Bright: what is left")):
            if n < 3:
                self.create_rectangle(x, 4, x + 11, 15, fill=colour(n), width=0)
                x += 16
            t = self.create_text(x, 9, text=text, anchor="w", fill=style.C["grey"], font="TkDefaultFont")
            x = self.bbox(t)[2] + 14
