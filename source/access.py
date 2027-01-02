"""Tells screen readers what the windows show. Tk itself says nothing to Windows about its buttons, lists and fields.
Every part of a Tk window is a window for Windows too, so names, kinds and states can be attached to it (Dynamic Annotation of Microsoft Active Accessibility)."""
import ctypes, os, re, time, tkinter as tk, uuid
from ctypes import wintypes as w
from tkinter import ttk
import style

NAME, VALUE, HELP, ROLE, STATE, LIVE = (uuid.UUID(u).bytes_le for u in (
    "608d3df8-8128-4aa7-a428-f55e49267291", "123fe443-211a-4615-9527-c45a7e93717a", "c831e11f-44db-4a99-9768-cb8f978b7231",
    "cb905ff2-7bd1-4c05-b3c8-e6c241364d70", "a8d4d5b0-0a21-42d0-a5c0-514e984f457b", "c12bcd8e-2a8e-4950-8ae7-3625111d58eb"))
# The same for UI Automation, which Narrator uses.
NAME2, TYPE2 = (uuid.UUID(u).bytes_le for u in ("c3a6921b-4a99-44f1-bca6-61187052c431", "ca774fea-28ac-4bc2-94ca-acec6d6c10a3"))
TYPES = {"TButton": 50000, "TMenubutton": 50000, "TCheckbutton": 50002, "TRadiobutton": 50013, "TEntry": 50004, "TSpinbox": 50004, "TCombobox": 50003, "Treeview": 50008, "Listbox": 50008, "TLabel": 50020,
         "TProgressbar": 50012, "TScale": 50015, "TNotebook": 50018, "Text": 50004}
ROLES = {"TButton": 0x2B, "TMenubutton": 0x39, "TCheckbutton": 0x2C, "TRadiobutton": 0x2D, "TEntry": 0x2A, "TSpinbox": 0x2A, "TCombobox": 0x2E, "Treeview": 0x21, "Listbox": 0x21, "TLabel": 0x29,
         "TProgressbar": 0x30, "TScale": 0x33, "TNotebook": 0x3C, "Text": 0x2A}
OFF, FOCUSED, CHECKED, READ_ONLY, FOCUSABLE = 1, 4, 0x10, 0x40, 0x100000
FOCUS, STATE_CHANGE, NAME_CHANGE, VALUE_CHANGE, LIVE_CHANGE = 0x8005, 0x800A, 0x800C, 0x800E, 0x8019
CLIENT = 0xFFFFFFFC


class Guid(ctypes.Structure):
    _fields_ = [("bytes", ctypes.c_ubyte * 16)]


class Variant(ctypes.Structure):
    _fields_ = [("kind", ctypes.c_ushort), ("no", ctypes.c_ushort * 3), ("number", ctypes.c_longlong), ("more", ctypes.c_longlong)]


class Speaker:
    """IAccPropServices of Windows."""
    def __init__(self):
        ole = ctypes.OleDLL("ole32")
        ole.CoInitializeEx.restype = ctypes.c_long  # it may have been done already
        ole.CoInitializeEx(None, 2)
        self.it = ctypes.c_void_p()
        a, b = (Guid.from_buffer_copy(uuid.UUID(u).bytes_le) for u in ("b5f8350b-0548-48b1-a6ee-88bd00b4a5e7", "6e26e776-04f0-495d-80e4-3330352e3169"))
        ole.CoCreateInstance(ctypes.byref(a), None, 1, ctypes.byref(b), ctypes.byref(self.it))
        table = ctypes.cast(ctypes.cast(self.it, ctypes.POINTER(ctypes.c_void_p))[0], ctypes.POINTER(ctypes.c_void_p))
        where = [ctypes.c_void_p, w.HWND, w.DWORD, w.DWORD]
        self.number_ = ctypes.WINFUNCTYPE(ctypes.HRESULT, *where, Guid, Variant)(table[6])
        self.text_ = ctypes.WINFUNCTYPE(ctypes.HRESULT, *where, Guid, w.LPCWSTR)(table[7])
        self.clear_ = ctypes.WINFUNCTYPE(ctypes.HRESULT, *where, ctypes.POINTER(Guid), ctypes.c_int)(table[9])
        self.notify = ctypes.WinDLL("user32").NotifyWinEvent
        self.notify.argtypes, self.notify.restype = [w.DWORD, w.HWND, w.LONG, w.LONG], None

        self.kernel = ctypes.WinDLL("kernel32")
        self.kernel.OpenMutexW.restype, self.kernel.CloseHandle.argtypes = ctypes.c_void_p, [ctypes.c_void_p]

    def focus(self, h):
        """Windows passes on only some of our focus events to Narrator, so for it the part with the focus is news as well. Others would say it twice."""
        self.say(h, FOCUS)
        if m := self.kernel.OpenMutexW(0x100000, False, "NarratorRunning"):
            self.kernel.CloseHandle(m)
            self.number(h, LIVE, 2)  # at once
            self.say(h, LIVE_CHANGE)

    def number(self, h, what, n):
        self.number_(self.it, h, CLIENT, 0, Guid.from_buffer_copy(what), Variant(3, (0, 0, 0), n, 0))

    def text(self, h, what, t):
        self.text_(self.it, h, CLIENT, 0, Guid.from_buffer_copy(what), t)

    def clear(self, h):
        all = (Guid * 8)(*(Guid.from_buffer_copy(g) for g in (NAME, VALUE, HELP, ROLE, STATE, LIVE, NAME2, TYPE2)))
        self.clear_(self.it, h, CLIENT, 0, all, 8)

    def say(self, h, event):
        self.notify(event, h, -4, 0)


speaker = None
told = {}  # path of a widget -> (its window, what was attached)


def text_of(c):
    try:
        v = str(c.cget("textvariable"))
        return str(c.getvar(v)) if v else str(c.cget("text"))
    except tk.TclError:
        return ""


def before(c):
    """The label in front of a field is its name."""
    last = ""
    for other in c.master.winfo_children():
        if other is c:
            break
        if other.winfo_class() == "TLabel" and (t := text_of(other)):
            last = t
    return last


def name_of(c):
    if t := getattr(c, "access_name", ""):
        return t.rstrip(":")
    kind = c.winfo_class()
    if kind in ("TButton", "TMenubutton", "TCheckbutton", "TRadiobutton", "TLabel"):
        return text_of(c)
    if kind == "TProgressbar":
        return "Progress"
    return before(c).rstrip(":")


def row_of(t):
    """The row of a list that has the focus, with the names of the columns."""
    row = t.focus()
    if not row or not t.exists(row):
        return "empty" if not t.get_children() else ""
    parts = [t.item(row, "text")]
    if t.get_children(row):
        parts.append("open" if t.item(row, "open") else "closed")
    columns = t.cget("columns")
    values = [t.set(row, c) for c in columns]
    parts += [f"{t.heading(c, 'text')} {v}" for c, v in zip(columns, values) if v]
    same = t.get_children(t.parent(row))
    chosen = "" if row in t.selection() else "not selected, "
    return ", ".join(p for p in parts if p) + f", {chosen}{same.index(row) + 1} of {len(same)}"


def value_of(c):
    kind = c.winfo_class()
    if kind in ("TEntry", "TSpinbox", "TCombobox"):
        return "" if str(c.cget("show") if kind == "TEntry" else "") else c.get()
    if kind == "TScale":
        near = [o for o in c.master.winfo_children() if o.winfo_class() == "TLabel" and o is not c]
        return text_of(near[-1]) if near else f"{float(c.get()):.0f}"
    if kind == "TNotebook" and c.select():
        return c.tab(c.select(), "text")
    if kind == "TProgressbar":
        return f"{100 * float(c.cget('value')) / max(1.0, float(c.cget('maximum'))):.0f}%"
    return ""


def describe(c, focused=False):
    """Attaches what changed. Returns the window of this widget, and what changed."""
    kind = c.winfo_class()
    if kind not in ROLES or not c.winfo_exists():
        return None, set()
    h = c.winfo_id()
    state = FOCUSABLE if kind not in ("TLabel", "TProgressbar") else READ_ONLY
    if isinstance(c, ttk.Widget):
        state |= (OFF if c.instate(["disabled"]) else 0) | (CHECKED if kind in ("TCheckbutton", "TRadiobutton") and c.instate(["selected"]) else 0) | (READ_ONLY if c.instate(["readonly"]) else 0)
    state |= FOCUSED if focused else 0
    name, value = name_of(c), value_of(c)
    if kind == "Treeview" and focused:
        name = f"{row_of(c)}"
    now = {NAME: name, VALUE: value, STATE: state, ROLE: ROLES[kind], HELP: getattr(c, "access_help", "") or (name_of(c) if kind == "Treeview" else "")}
    # Narrator doesn't get values and checks this way, so they are said with the name.
    more = ("on" if state & CHECKED else "off") if kind in ("TCheckbutton", "TRadiobutton") else value if kind in ("TCombobox", "TScale", "TProgressbar", "TNotebook", "TSpinbox") else ""
    now |= {NAME2: f"{name}, {more}" if more and name else name or more, TYPE2: 50007 if kind == "Treeview" and focused else TYPES[kind]}
    old, was = told.get(str(c), (None, {}))
    if old != h:
        was = {}
        if getattr(c, "live", False):
            speaker.number(h, LIVE, 1)  # polite: after what is being said
    changed = {k for k, v in now.items() if was.get(k, "") != v}
    for k in changed:
        speaker.number(h, k, now[k]) if k in (STATE, ROLE, TYPE2) else speaker.text(h, k, now[k])
    told[str(c)] = (h, now)
    return h, changed


def safely(do):
    def run(e):
        try:
            if speaker and isinstance(e.widget, tk.Misc):
                do(e.widget)
        except (tk.TclError, OSError, KeyError, ValueError, AttributeError):
            pass  # a window that is just closing. The program must never fail because of this
    return run


def focus_in(c):
    kind = c.winfo_class()
    if kind == "Treeview" and not c.focus() and c.get_children():
        c.focus(c.get_children()[0])
    h, _ = describe(c, True)
    if h:
        speaker.focus(h)
    c.after_idle(lambda: safely(around)(Now(c)))


class Now:
    def __init__(self, widget):
        self.widget = widget


def around(c):
    """All other parts of this window, for those who look around with the keys of their screen reader."""
    todo, now = [c.winfo_toplevel()], c.focus_get()  # the focus may have moved on
    while todo:
        x = todo.pop()
        if x is not now:
            describe(x)
        todo += [y for y in x.winfo_children() if not isinstance(y, (tk.Toplevel, tk.Menu))]


def focus_out(c):
    describe(c)


def changed(c):
    """After a key or a click: did the part with the focus change?"""
    c.after_idle(lambda: safely(tell)(Now(c)))


def tell(c):
    if c.focus_get() is not c:
        return
    h, what = describe(c, True)
    if not h:
        return
    if STATE in what:
        speaker.say(h, STATE_CHANGE)
    if NAME in what or NAME2 in what:
        speaker.say(h, NAME_CHANGE)
    if VALUE in what:
        speaker.say(h, VALUE_CHANGE)


def words(text):
    return re.sub(r"[\d.,:%]+", " ", text).split()[:2]


def mapped(c):
    describe(c)
    if getattr(c, "live", False) and not getattr(c, "live_on", False):
        c.live_on, c.last_said = True, (0, [])
        var = str(c.cget("textvariable"))

        def say(*_):
            try:
                if not c.winfo_exists():
                    return
                text = text_of(c)
                # Progress that only counts on is said now and then. Anything else at once.
                if text and (words(text) != c.last_said[1] or time.time() - c.last_said[0] > 20):
                    c.last_said = time.time(), words(text)
                    h, what = describe(c)
                    if h:
                        speaker.say(h, LIVE_CHANGE)
            except (tk.TclError, OSError):
                pass
        keep = tk.StringVar(c, name=var)
        c.live_var = keep
        style.follow(c, keep, say)


def gone(c):
    old = told.pop(str(c), None)
    if old:
        speaker.clear(old[0])


def install(root):
    global speaker
    if os.name != "nt":
        return  # only Windows is told this way
    try:
        speaker = Speaker()
    except OSError:
        return  # without it the program works as before
    for event, do in (("<FocusIn>", focus_in), ("<FocusOut>", focus_out), ("<KeyRelease>", changed), ("<ButtonRelease>", changed), ("<<TreeviewSelect>>", changed), ("<<TreeviewOpen>>", changed),
                      ("<<TreeviewClose>>", changed), ("<<ComboboxSelected>>", changed), ("<<NotebookTabChanged>>", changed), ("<Map>", mapped), ("<Destroy>", gone)):
        root.bind_all(event, safely(do), add=True)
