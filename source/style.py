"""How the windows look and where they open: light or dark colours, and always near the window they belong to."""
import contextlib, ctypes, gc, tkinter as tk
from ctypes import wintypes as w
from tkinter import font, messagebox, ttk
import system
from system import FONT, MONO, WINDOWS, wheel
if WINDOWS:
    import winreg
else:
    from system import desktop

LIGHT = dict(back="#f0f0f0", field="#ffffff", text="#000000", grey="#666666", good="#14703a", bad="#b00020", warn="#8a5300", line="#d0d0d0", button="#e6e6e6", over="#dcecfa",
             choice="#0078d7", bar="#2a78d6", tip="#ffffe8", tip_text="#222222")
DARK = dict(back="#202124", field="#2a2b2f", text="#e8e8ea", grey="#a4a7ae", good="#6fd08c", bad="#ff8a8a", warn="#f0b45a", line="#4a4c52", button="#34363b", over="#43464d",
            choice="#2f62a0", bar="#5a9be8", tip="#3a3c42", tip_text="#f2f2f2")
MODES = {"auto": "As Windows" if WINDOWS else "As macOS" if system.MAC else "As the desktop", "light": "Light", "dark": "Dark"}
C = dict(LIGHT)
WIDE = 525 if WINDOWS else 660  # lines of text in Options: the letters are larger on Linux and macOS
_first = {}  # the theme that ttk begins with


def dark(mode):
    if mode != "auto":
        return mode == "dark"
    if not WINDOWS:
        return desktop.dark()
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize") as k:
            return winreg.QueryValueEx(k, "AppsUseLightTheme")[0] == 0
    except OSError:
        return False


def own():
    """Are the colours ours? Windows draws its own light windows; elsewhere everything is drawn by Tk."""
    return not WINDOWS or C["back"] == DARK["back"]


def ground():
    return C["back"] if own() else "SystemButtonFace"


def apply(root, mode):
    """Colours for all windows that are open or will be opened."""
    C.update(DARK if dark(mode) else LIGHT)
    is_dark = own()
    if "theme" not in _first and not WINDOWS:
        desktop.fonts(root)
    s = ttk.Style(root)
    _first.setdefault("theme", s.theme_use())
    # Windows draws its own buttons, and only in light colours. The dark ones are drawn by Tk.
    s.theme_use("clam" if is_dark else _first["theme"])
    if is_dark:
        s.configure(".", background=C["back"], foreground=C["text"], fieldbackground=C["field"], bordercolor=C["line"], lightcolor=C["back"], darkcolor=C["back"], troughcolor=C["field"],
                    insertcolor=C["text"], selectbackground=C["choice"], selectforeground="#ffffff", arrowcolor=C["text"], focuscolor=C["grey"])
        s.map(".", background=[("disabled", C["back"])], foreground=[("disabled", "#74777e")])
        for name in ("TButton", "TMenubutton"):
            s.configure(name, background=C["button"], padding=(3, 3), relief="flat", borderwidth=1)
            s.map(name, background=[("disabled", C["back"]), ("active", C["over"])], foreground=[("disabled", "#74777e")])
        for name in ("TCheckbutton", "TRadiobutton"):
            s.configure(name, indicatorbackground=C["field"], indicatorforeground="#ffffff", indicatormargin=(2, 2, 6, 2))
            s.map(name, background=[("active", C["back"])], indicatorbackground=[("selected", C["choice"])], foreground=[("disabled", "#74777e")])
        for name in ("TEntry", "TCombobox", "TSpinbox"):
            s.map(name, fieldbackground=[("disabled", C["back"]), ("readonly", C["field"])], foreground=[("disabled", "#74777e"), ("readonly", C["text"])], selectbackground=[("readonly", C["field"])],
                  selectforeground=[("readonly", C["text"])])
            s.configure(name, background=C["button"])
        s.configure("Treeview", background=C["field"], fieldbackground=C["field"], foreground=C["text"], borderwidth=0)
        s.map("Treeview", background=[("selected", C["choice"])], foreground=[("selected", "#ffffff")])
        s.configure("Treeview.Heading", background=C["button"], relief="flat", padding=(4, 3))
        s.map("Treeview.Heading", background=[("active", C["over"])])
        s.configure("TNotebook", background=C["back"])
        s.configure("TNotebook.Tab", background=C["back"], padding=(10, 4), bordercolor=C["line"], lightcolor=C["line"])
        s.map("TNotebook.Tab", background=[("selected", C["button"])], lightcolor=[("selected", C["line"])])
        s.configure("TProgressbar", background="#3fa45b", troughcolor=C["field"])
        s.configure("Horizontal.TScale", background="#6b9fe0", troughcolor=C["field"], gripcount=0, sliderlength=22)  # without lines it is one block
        s.map("Horizontal.TScale", background=[("disabled", C["line"]), ("active", "#8ab4ea")])
        s.configure("Vertical.TScrollbar", background=C["button"], troughcolor=C["field"])
        s.map("Vertical.TScrollbar", background=[("disabled", C["field"]), ("active", C["over"])], arrowcolor=[("disabled", C["field"])])
        s.configure("Main.TButton", background=C["choice"], foreground="#ffffff")
        s.map("Main.TButton", background=[("disabled", C["back"]), ("active", C["bar"])], foreground=[("disabled", "#74777e")])
    bold = font.nametofont("TkDefaultFont", root).copy()
    bold.configure(weight="bold")
    _first["bold"] = bold  # a font lives as long as somebody holds it
    s.configure("Main.TButton", font=bold)
    s.configure("Empty.TLabel", background=C["field"], foreground=C["grey"])
    s.configure("Grey.TLabel", foreground=C["grey"])
    s.configure("Warn.TLabel", foreground=C["warn"])
    for name, colour in (("background", C["field"]), ("foreground", C["text"]), ("selectBackground", C["choice"]), ("selectForeground", "#ffffff")):
        root.option_add(f"*TCombobox*Listbox.{name}", colour)
        root.option_add(f"*Listbox.{name}", colour)
    for name, colour in (("background", C["back"] if is_dark else "SystemMenu"), ("foreground", C["text"] if is_dark else "SystemMenuText"), ("activeBackground", C["choice"] if is_dark else "SystemHighlight"),
                         ("activeForeground", "#ffffff" if is_dark else "SystemHighlightText")):
        root.option_add(f"*Menu.{name}", colour)
    todo = [root]
    while todo:
        c = todo.pop()
        todo += c.winfo_children()
        if c is root or isinstance(c, tk.Toplevel) and c.winfo_class() != "Menu" and not c.overrideredirect() and not getattr(c, "always_dark", False):
            paint(c)
        if hasattr(c, "recolour"):
            c.recolour()


def title_bar(window, is_dark):
    if system.MAC:
        desktop.title_bar(window, is_dark)
    if not WINDOWS:
        return  # the desktop draws it
    on = ctypes.c_int(is_dark)
    ctypes.windll.dwmapi.DwmSetWindowAttribute(w.HWND(int(window.wm_frame(), 16)), 20, ctypes.byref(on), 4)


def paint(window):
    """The parts of a window that ttk doesn't draw: its ground, its title bar, its menus."""
    is_dark = own()
    window.configure(background=ground())
    window.update_idletasks()
    title_bar(window, C["back"] == DARK["back"])
    if not getattr(window, "titled", False):  # Tk can give a window a new handle when it is shown: that one begins with a light title bar
        window.titled = True
        window.bind("<Map>", lambda e: e.widget is window and title_bar(window, C["back"] == DARK["back"]), add="+")
    todo = list(window.winfo_children())
    while todo:
        c = todo.pop()
        if isinstance(c, tk.Menu):
            c.configure(background=C["back"] if is_dark else "SystemMenu", foreground=C["text"] if is_dark else "SystemMenuText", activebackground=C["choice"] if is_dark else "SystemHighlight",
                        activeforeground="#ffffff" if is_dark else "SystemHighlightText", disabledforeground="#74777e" if is_dark else "SystemDisabledText")
        if isinstance(c, tk.Listbox):
            c.configure(background=C["field"], foreground=C["text"])
        if not isinstance(c, tk.Toplevel):
            todo += c.winfo_children()


# -- places
if WINDOWS:
    class Info(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("all", w.RECT), ("work", w.RECT), ("flags", w.DWORD)]


    user = ctypes.WinDLL("user32")
    user.MonitorFromPoint.argtypes, user.MonitorFromPoint.restype = [w.POINT, w.DWORD], w.HANDLE
    user.GetMonitorInfoW.argtypes = [w.HANDLE, ctypes.c_void_p]


    def screen(x, y, near=True):
        """The usable part of the screen at this point: (left, top, right, bottom). None if there is no screen, and `near` is off."""
        m = user.MonitorFromPoint(w.POINT(int(x), int(y)), 2 if near else 0)
        i = Info(ctypes.sizeof(Info))
        if not m or not user.GetMonitorInfoW(m, ctypes.byref(i)):
            return None
        return i.work.left, i.work.top, i.work.right, i.work.bottom
else:
    screen = system.desktop.screen


def asked(window):
    """The size that was given to a window, or (1, 1): as large as what is in it."""
    if not WINDOWS:
        return getattr(window, "asked_size", (1, 1))
    return tuple(int(n) for n in window.geometry().split("+")[0].split("x"))


def put(window, x, y, size=""):
    """Where a window opens. On Linux the desktop decides that itself, unless it hears that somebody wants it so."""
    if not WINDOWS:
        window.positionfrom("user")
    window.geometry(f"{size}+{x}+{y}")


def middle(area, wide, high):
    """Where a window of this size begins, so that it is in the middle of `area` = (x, y, width, height), and all of it on the screen."""
    x, y = area[0] + (area[2] - wide) // 2, area[1] + (area[3] - high) // 2
    left, top, right, bottom = screen(area[0] + area[2] // 2, area[1] + area[3] // 2) or (0, 0, 10 ** 5, 10 ** 5)
    return max(left, min(x, right - wide)), max(top, min(y, bottom - high))


def shown(parent):
    """The window that a question belongs to. After a right-click the large one is hidden, and a small one takes its place. None: there is none."""
    top = parent.winfo_toplevel()
    return parent if top.state() != "withdrawn" else next((c for c in reversed(top.winfo_children()) if isinstance(c, tk.Toplevel) and c.winfo_viewable()), None)


if WINDOWS:
    slots = []  # kept as long as the program runs

    def slot():
        """How many of these windows are open already, in all our programs: each stands a little lower than the one before."""
        k = ctypes.WinDLL("kernel32", use_last_error=True)
        k.CreateMutexW.restype, k.CreateMutexW.argtypes = ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_int, ctypes.c_wchar_p]
        for n in range(10):
            h = k.CreateMutexW(None, 0, f"Local\\FotarkaSmall{n}")
            if ctypes.get_last_error() != 183:
                slots.append(h)
                return n
            k.CloseHandle(ctypes.c_void_p(h))
        return 0
else:
    slot = system.desktop.slot


def stand(window):
    """Puts a window on the screen with the mouse."""
    window.withdraw()
    paint(window)
    x, y = window.winfo_pointerxy()
    left, top, right, bottom = screen(x, y) or (0, 0, window.winfo_screenwidth(), window.winfo_screenheight())
    size = asked(window)
    wide, high = size if size[0] > 1 else (window.winfo_reqwidth(), window.winfo_reqheight())
    n = 34 * slot()
    if system.MAC:  # one program has all windows there, and goes on when this one is closed
        place = desktop.slots[-1]
        window.bind("<Destroy>", lambda e: e.widget is window and desktop.let_go(place), add=True)
    put(window, max(left, min(left + (right - left - wide) // 2 + n, right - wide)), max(top, min(top + (bottom - top - high) // 2 + n, bottom - high - 32)))
    window.deiconify()
    window.lift()
    window.focus_force()


def near(window, parent):
    """Puts a new window over the middle of the one it belongs to."""
    window.withdraw()  # so that it doesn't jump
    paint(window)
    window.bind("<Escape>", lambda e: window.destroy())
    parent = parent.winfo_toplevel()
    if parent.state() == "withdrawn":
        stand(window)
        return
    if parent.winfo_viewable():
        wide, high = (max(a, b) for a, b in ((window.winfo_reqwidth(), 0), (window.winfo_reqheight(), 0)))
        size = asked(window)
        if size[0] > 1:  # a size was asked for
            wide, high = size
        x, y = middle((parent.winfo_rootx(), parent.winfo_rooty(), parent.winfo_width(), parent.winfo_height()), wide, high + 32)
        put(window, x, y)
    window.deiconify()
    window.focus_set()


if WINDOWS:
    HOOK = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, ctypes.c_int, w.WPARAM, w.LPARAM)
    user.SetWindowsHookExW.argtypes, user.SetWindowsHookExW.restype = [ctypes.c_int, HOOK, w.HINSTANCE, w.DWORD], ctypes.c_void_p
    user.UnhookWindowsHookEx.argtypes = [ctypes.c_void_p]
    user.CallNextHookEx.argtypes, user.CallNextHookEx.restype = [ctypes.c_void_p, ctypes.c_int, w.WPARAM, w.LPARAM], ctypes.c_ssize_t
    user.SetWindowPos.argtypes = [w.HWND, w.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.UINT]
    user.GetWindowRect.argtypes = [w.HWND, ctypes.c_void_p]
    user.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, ctypes.c_int]
_show = messagebox.Message.show


def _show_near(self, **options):
    """Windows puts its messages in the middle of the screen, which can be far away. This puts them over our window."""
    parent = {**self.options, **options}.get("parent") or self.master or tk._get_default_root()
    parent = parent and shown(parent.winfo_toplevel())
    if parent:
        options["parent"] = parent
    if not parent or not parent.winfo_viewable() or not WINDOWS:  # Tk puts its own messages over the window
        return _show(self, **options)
    area = parent.winfo_rootx(), parent.winfo_rooty(), parent.winfo_width(), parent.winfo_height()
    moved = []

    def activate(code, wp, lp):
        name = ctypes.create_unicode_buffer(16)
        if code == 5 and not moved and user.GetClassNameW(wp, name, 16) and name.value == "#32770":
            r = w.RECT()
            user.GetWindowRect(wp, ctypes.byref(r))
            moved.append(middle(area, r.right - r.left, r.bottom - r.top))
            user.SetWindowPos(wp, None, *moved[0], 0, 0, 0x15)  # keep its size and order, don't activate
        return user.CallNextHookEx(None, code, wp, lp)
    call = HOOK(activate)
    hook = user.SetWindowsHookExW(5, call, None, ctypes.windll.kernel32.GetCurrentThreadId())
    try:
        return _show(self, **options)
    finally:
        if hook:
            user.UnhookWindowsHookEx(hook)


messagebox.Message.show = _show_near


def ask(parent, title, text, choices):
    """A question whose buttons say what they do. Gives the number of the button, or None for Cancel."""
    parent = shown(parent) or parent
    box, answer = tk.Toplevel(parent), []
    box.title(title)
    box.resizable(False, False)
    if parent.winfo_viewable():
        box.transient(parent)
    body = ttk.Frame(box, padding=(18, 16, 18, 14))
    body.pack(fill="both")
    label = ttk.Label(body, text=text, wraplength=480, justify="left")
    label.pack(anchor="w")
    row = ttk.Frame(body)
    row.pack(anchor="e", pady=(16, 0))

    def button(k, name):
        b = ttk.Button(row, text=name, command=lambda: (answer.append(k), box.destroy()), default="active" if k == 0 else "normal")
        b.pack(side="left", padx=(8, 0))
        b.bind("<Return>", lambda e: b.invoke())
        return b
    first = [button(k, name) for k, name in enumerate(choices)][0]
    button(None, "Cancel")
    first.access_name = f"{text} {choices[0]}"  # screen readers begin here
    near(box, parent)
    first.focus_set()
    box.grab_set()
    parent.wait_window(box)
    return answer[0] if answer else None


def clear_up(root):
    """The parts of a closed window refer to each other, so Python only clears them away after a long time, perhaps in another thread, which may not touch Tk. So it is asked for soon after a window is closed, here."""
    waiting = []

    def closed(e):
        if isinstance(e.widget, tk.Toplevel) and type(e.widget) is not tk.Toplevel:  # not for the little texts under the mouse
            with contextlib.suppress(tk.TclError):
                if waiting:
                    root.after_cancel(waiting.pop())
                waiting.append(root.after(1500, lambda: (waiting.clear(), gc.collect())))
    root.bind_all("<Destroy>", closed, add=True)


def follow(widget, var, do):
    """Calls do() when the variable changes, as long as the widget is there. A link that stays would keep a closed window, with its pictures, in memory."""
    link = var.trace_add("write", do)

    def leave(e):
        if e.widget is widget:
            with contextlib.suppress(tk.TclError):
                var.trace_remove("write", link)
    widget.bind("<Destroy>", leave, add=True)


def path_field(entry, var):
    """A path that is too long for its field shows its end, which tells folders apart. All of it appears under the mouse."""
    typing, box = [], []

    def end(*_):
        if not typing and entry.winfo_exists():
            entry.icursor("end")
            entry.xview_moveto(1)

    def typed(_):
        if not typing:
            typing.append(1)
            entry.after_idle(typing.clear)

    def hide(_=None):
        while box:
            b = box.pop()
            b.destroy() if isinstance(b, tk.Toplevel) else entry.after_cancel(b)

    def show():
        box.clear()
        b = tk.Toplevel(entry)
        box.append(b)
        b.overrideredirect(True)
        b.attributes("-topmost", True)
        tk.Label(b, text=var.get(), justify="left", wraplength=700, background=C["tip"], foreground=C["tip_text"], relief="solid", borderwidth=1, padx=6, pady=4).pack()
        b.update_idletasks()
        x, y = entry.winfo_rootx(), entry.winfo_rooty() + entry.winfo_height() + 2
        b.geometry(f"+{max(screen(x, y)[0], min(x, screen(x, y)[2] - b.winfo_reqwidth() - 8))}+{y}")

    def over(_):
        hide()
        if entry.xview() != (0.0, 1.0):
            box.append(entry.after(400, show))
    for e in ("<Key>", "<<Paste>>", "<<Cut>>"):
        entry.bind(e, typed, add=True)
    entry.bind("<Configure>", end, add=True)
    entry.bind("<FocusOut>", end, add=True)
    entry.bind("<Enter>", over, add=True)
    for e in ("<Leave>", "<ButtonPress>", "<Key>", "<Destroy>"):
        entry.bind(e, hide, add=True)
    follow(entry, var, lambda *_: typing or entry.after_idle(end))


# -- numbers
def size(n):
    if abs(n) < 1000:
        return f"{n:.0f} bytes"
    for unit in ("KB", "MB", "GB"):
        n /= 1000
        if abs(n) < 999.95 or unit == "GB":
            return f"{n:.2f} GB" if unit == "GB" else f"{n:.1f} {unit}"
