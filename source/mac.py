"""What Windows does for the other files, done for macOS: with its own functions, called through the Objective-C runtime, and a few of its small programs."""
import contextlib, ctypes, errno, fcntl, os, platform, re, subprocess, tkinter as tk
from ctypes import c_bool, c_char_p, c_double, c_int, c_long, c_uint, c_ulong, c_void_p
from tkinter import filedialog
from unicodedata import normalize
from unix import QUIET, alone, append, connected, drawn, for_now, let_go, rename_in_steps, said, slot, slots, tidy, within  # noqa: F401 (for the other files)

FONT, MONO = ".AppleSystemUIFont", "Menlo"
LETTERS = 4 / 3  # a point is as large as a pixel here, on Windows it is larger


# -- Objective-C
_objc, _c = ctypes.CDLL("/usr/lib/libobjc.A.dylib"), ctypes.CDLL(None, use_errno=True)
_cf = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
ctypes.CDLL("/System/Library/Frameworks/AppKit.framework/AppKit")
for f, gives, takes in ((_c.mmap, c_void_p, [c_void_p, c_ulong, c_int, c_int, c_int, c_long]), (_c.msync, c_int, [c_void_p, c_ulong, c_int]), (_c.munmap, c_int, [c_void_p, c_ulong]),
                        (_objc.objc_getClass, c_void_p, [c_char_p]), (_objc.sel_registerName, c_void_p, [c_char_p]), (_objc.objc_autoreleasePoolPush, c_void_p, []),
                        (_objc.objc_autoreleasePoolPop, None, [c_void_p]), (_objc.object_getClass, c_void_p, [c_void_p]), (_objc.class_replaceMethod, c_void_p, [c_void_p, c_void_p, c_void_p, c_char_p]),
                        (_cf.CFURLCreateFromFileSystemRepresentation, c_void_p, [c_void_p, c_char_p, c_long, c_bool]), (_cf.CFRelease, None, [c_void_p])):
    f.restype, f.argtypes = gives, takes


_statfs = getattr(_c, "statfs$INODE64" if platform.machine() == "x86_64" else "statfs")


class Rect(ctypes.Structure):
    _fields_ = [("x", c_double), ("y", c_double), ("wide", c_double), ("high", c_double)]


def name(text):
    """A selector."""
    return _objc.sel_registerName(text.encode())


def kind(text):
    return _objc.objc_getClass(text.encode())


def send(it, what, *args, takes=(), gives=c_void_p):
    """[it what]. On Intel processors, a large structure comes back in another way."""
    how = "objc_msgSend_stret" if gives is Rect and platform.machine() == "x86_64" else "objc_msgSend"
    return ctypes.CFUNCTYPE(gives, c_void_p, c_void_p, *takes)((how, _objc))(it, name(what), *args)


@contextlib.contextmanager
def pool():
    """What macOS makes in between is cleared away at the end."""
    p = _objc.objc_autoreleasePoolPush()
    try:
        yield
    finally:
        _objc.objc_autoreleasePoolPop(p)


@contextlib.contextmanager
def url(path):
    b = os.fsencode(os.path.abspath(path))
    u = _cf.CFURLCreateFromFileSystemRepresentation(None, b, len(b), os.path.isdir(path) and not os.path.islink(path))
    try:
        yield u
    finally:
        if u:
            _cf.CFRelease(u)


def spelled(path):
    """A name as its folder has it. macOS hands over \u00e9 as two characters, e and an accent, while most names have one: it is the same file, but not the same text."""
    if path.isascii():
        return path
    done = "/" if path.startswith("/") else ""
    for part in path.split("/"):
        if not part.isascii():
            with contextlib.suppress(OSError):
                names = os.listdir(done or ".")
                if part not in names:
                    part = next((n for n in names if normalize("NFC", n) == normalize("NFC", part)), part)
        done = os.path.join(done, part)
    return done


# -- how it looks
def fonts(root):
    """Tk takes the letters of macOS by itself."""


def dark():
    return said("defaults", "read", "-g", "AppleInterfaceStyle") == "Dark"


def title_bar(window, is_dark):
    with contextlib.suppress(tk.TclError):
        window.tk.call("::tk::unsupported::MacWindowStyle", "appearance", window._w, "darkaqua" if is_dark else "aqua")


def icon(root, here):
    """The app has its own. Python alone would show the one of Python in the Dock."""
    import sys
    if not getattr(sys, "frozen", False):
        from PIL import Image, ImageTk
        root.fotarka_icon = ImageTk.PhotoImage(Image.open(os.path.join(here, "app.ico")).convert("RGBA").resize((256, 256), Image.LANCZOS), master=root)
        root.iconphoto(True, root.fotarka_icon)


def zoomed(window):
    return window.state() == "zoomed"


def zoom(window):
    window.state("zoomed")


def wheel(widget, do):
    """Calls do(steps) when the mouse wheel turns; down is more than 0. Older versions of Tk count single steps, newer ones 120 for each."""
    widget.bind("<MouseWheel>", lambda e: do(-e.delta if abs(e.delta) < 120 else int(-e.delta / 120)), add=True)


def screens():
    """The usable part of all screens, without the menu bar and the Dock: (left, top, right, bottom)."""
    out = []
    with pool():
        all = send(kind("NSScreen"), "screens")
        for k in range(send(all, "count", gives=c_ulong) if all else 0):
            s = send(all, "objectAtIndex:", k, takes=(c_ulong,))
            whole, use = send(s, "frame", gives=Rect), send(s, "visibleFrame", gives=Rect)
            if not k:
                high = whole.high  # macOS counts from the bottom of the first screen
            out.append((int(use.x), int(high - use.y - use.high), int(use.x + use.wide), int(high - use.y)))
    return out


def screen(x, y, near=True):
    """The screen at this point: (left, top, right, bottom). None if there is no screen, and `near` is off."""
    all = screens()
    far = lambda s: max(s[0] - x, x - s[2], 0) + max(s[1] - y, y - s[3], 0)
    best = min(all, key=far, default=None)
    return best if best and (near or far(best) < 120) else None  # (the menu bar and the Dock belong to the screen too)


def _dialogs():
    """The dialogs of macOS don't show their title, so it stands in them as a text. Names come back as their folder has them."""
    def instead(name):
        old = getattr(filedialog, name)

        def ask(**options):
            if options.get("title"):
                options.setdefault("message", options["title"])
            r = old(**options)
            return spelled(r) if isinstance(r, str) else tuple(map(spelled, r))
        setattr(filedialog, name, ask)
    for n in ("askopenfilename", "askopenfilenames", "askdirectory", "asksaveasfilename"):
        instead(n)


_dialogs()


def menu_bar(root, files, more, options, quit, show):
    """The menu at the top of the screen. `files` and `more`: (text, what it does, key), None for a line."""
    def edit(what):
        return lambda: (at := root.focus_get()) and at.event_generate(what)

    def bar(name, menus):
        b = tk.Menu(root, name=name, tearoff=False)
        b.add_cascade(menu=tk.Menu(b, name="apple", tearoff=False))  # what every program has: About, Settings, Quit
        for title, items in (*menus, ("Edit", [("Cut", edit("<<Cut>>"), "\u2318X"), ("Copy", edit("<<Copy>>"), "\u2318C"), ("Paste", edit("<<Paste>>"), "\u2318V"), ("Select all", edit("<<SelectAll>>"), "\u2318A")])):
            m = tk.Menu(b, tearoff=False)
            for item in items:
                if item is None:
                    m.add_separator()
                else:
                    m.add_command(label=item[0], command=item[1], **(dict(accelerator=item[2]) if len(item) > 2 else {}))
            b.add_cascade(menu=m, label=title)
        b.add_cascade(menu=tk.Menu(b, name="window", tearoff=False), label="Window")
        return b
    root.configure(menu=bar("top", (("File", files), ("Tools", more))))
    root.option_add("*Toplevel.menu", str(bar("others", ())))  # Tk would show one for programmers there
    root.createcommand("::tk::mac::ShowPreferences", options)
    root.createcommand("::tk::mac::Quit", quit)
    root.createcommand("::tk::mac::ReopenApplication", show)  # a click on the icon in the Dock


def opened(root, do):
    """Calls do(paths) for files that are opened in the Finder, or dropped on the icon."""
    root.createcommand("::tk::mac::OpenDocument", lambda *paths: do([spelled(p) for p in paths]))


def alarm(title, text):
    """A message when nothing else works."""
    subprocess.run(["osascript", "-e", "on run a", "-e", "display alert (item 1 of a) message (item 2 of a) as critical", "-e", "end run", title, text], **QUIET)


# -- files
def open_file(path):
    """In the program that macOS uses for it."""
    r = subprocess.run(["open", path], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace")
    if r.returncode:
        raise OSError(errno.ENOENT, "there is no program for this kind of file" if "No application" in r.stderr else r.stderr.strip().split("\n")[0] or "it was refused", path)


def show_file(path):
    """In the Finder, chosen. If it is gone: its folder."""
    if subprocess.run(["open", "-R", path], **QUIET).returncode:
        subprocess.run(["open", os.path.dirname(os.path.abspath(path))], **QUIET)


def rename_new(old, new):
    """Gives a file another name, and never replaces one: os.rename would do that here without a word. The same as in the engine."""
    if _c.renamex_np(c_char_p(os.fsencode(old)), c_char_p(os.fsencode(new)), c_uint(4)):
        if (e := ctypes.get_errno()) not in (errno.EINVAL, errno.ENOSYS, errno.ENOTSUP, errno.EOPNOTSUPP):
            raise OSError(e, "Another file has this name already" if e == errno.EEXIST else os.strerror(e), old, None, new)
        rename_in_steps(old, new)


def _makes_bin(path):
    """A disk of this computer that can be written to gets a Trash when it is needed. What a server does isn't known."""
    b = ctypes.create_string_buffer(4096)
    return not _statfs(os.fsencode(path), b) and int.from_bytes(b[64:68], "little") & 0x1001 == 0x1000  # local, and not read-only


def has_bin(path):
    """Only then are originals moved there. Many servers have none: these files stay."""
    path = os.path.abspath(path)
    while not os.path.lexists(path) and os.path.dirname(path) != path:
        path = os.path.dirname(path)
    with pool(), url(path) as u:  # NSTrashDirectory of the user, for the disk of this file
        return bool(u and _makes_bin(path) or u and send(send(kind("NSFileManager"), "defaultManager"), "URLForDirectory:inDomain:appropriateForURL:create:error:", 102, 1, u, False, None, takes=(c_ulong, c_ulong, c_void_p, c_bool, c_void_p)))


def recycle(paths, window=0):
    """Moves files to the Trash. Returns those that are gone from their place. A file that can't go there stays: nothing is ever deleted instead."""
    gone = []
    for p in map(os.path.abspath, paths):
        if os.path.lexists(p) and has_bin(p):
            with pool(), url(p) as u:
                if u and send(send(kind("NSFileManager"), "defaultManager"), "trashItemAtURL:resultingItemURL:error:", u, None, None, takes=(c_void_p,) * 3, gives=c_bool) and not os.path.lexists(p):
                    gone.append(p)
    return gone


def unbuffered(path, step):
    """The parts of a file from the disk or the server itself, not from what macOS still has in memory."""
    fd = os.open(path, os.O_RDONLY)
    try:
        if n := os.fstat(fd).st_size:  # what is in memory already would be used all the same, so it is thrown out first
            at = _c.mmap(None, n, 1, 1, fd, 0)  # to read, shared
            if at not in (None, c_void_p(-1).value):
                _c.msync(at, n, 2)  # MS_INVALIDATE
                _c.munmap(at, n)
        fcntl.fcntl(fd, 48, 1)  # F_NOCACHE: nor is it kept now
        while d := os.read(fd, step):
            yield d
    finally:
        os.close(fd)


def drive(path):
    """Where a stick, another disk or a server is found. Nothing for the disk of the system."""
    m = re.match(r"/Volumes/[^/]+", os.path.abspath(path))
    return m[0] if m and not os.path.islink(m[0]) else ""  # the disk of the system is there as a link


def alive(pid):
    """Is this one of our windows that is still open?"""
    line = said("ps", "-p", str(pid), "-o", "command=")
    return "app.pyw" in line or "Fotarka.app/Contents/MacOS/" in line


@contextlib.contextmanager
def awake(why):
    """The computer doesn't go to sleep meanwhile."""
    try:  # it ends with its input, so also when this program is ended by force
        p = subprocess.Popen(["caffeinate", "-i", "cat"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        p = None
    try:
        yield
    finally:
        if p:
            with contextlib.suppress(OSError):
                p.stdin.close()
            p.wait()


def settings():
    """Where the engine looks for them too."""
    return os.path.expanduser("~/Library/Application Support/Fotarka")


# -- files that are dropped on a window
targets, arrived = {}, []  # {the part of a window that macOS knows: its window}, [(window, paths)]
_kept = []  # what macOS calls must stay in memory


def paths_of(board):
    """The files on a pasteboard."""
    want = send(kind("NSArray"), "arrayWithObject:", kind("NSURL"), takes=(c_void_p,))
    urls, out = send(board, "readObjectsForClasses:options:", want, None, takes=(c_void_p, c_void_p)), []
    for k in range(send(urls, "count", gives=c_ulong) if urls else 0):
        u = send(urls, "objectAtIndex:", k, takes=(c_ulong,))
        u = send(u, "filePathURL") or u  # the Finder may give a number instead of the name
        if send(u, "isFileURL", gives=c_bool):
            out.append(spelled(os.fsdecode(send(send(u, "path"), "UTF8String", gives=c_char_p))))
    return out


def view_of(window):
    """The part of a window that macOS gives dropped files to."""
    import _tkinter
    library = _c
    for place in (None, getattr(_tkinter, "__file__", None)):
        with contextlib.suppress(OSError, TypeError):
            library = ctypes.CDLL(place)
            for f in ("Tk_MacOSXGetNSWindowForDrawable", "TkMacOSXDrawable"):
                if hasattr(library, f):
                    get = getattr(library, f)
                    get.restype, get.argtypes = c_void_p, [c_ulong]
                    w = get(window.winfo_id())
                    return send(w, "contentView") if w else None
    return None


def accept(window):
    """From now on, files can be dropped on this window. They come into `arrived`: Tk can't be called while macOS is calling us."""
    view = view_of(window)
    if not view:
        return False
    targets[view] = window
    if not _kept:
        entered = ctypes.CFUNCTYPE(c_ulong, c_void_p, c_void_p, c_void_p)(lambda me, _, info: 1 if me in targets else 0)  # 1: a copy

        def dropped(me, _, info):
            with pool():
                found = paths_of(send(info, "draggingPasteboard"))
            if found and me in targets:
                arrived.append((targets[me], found))
            return bool(found)
        took = ctypes.CFUNCTYPE(c_bool, c_void_p, c_void_p, c_void_p)(dropped)
        _kept.extend((entered, took))
        its = _objc.object_getClass(view)
        for n in ("draggingEntered:", "draggingUpdated:"):
            _objc.class_replaceMethod(its, name(n), ctypes.cast(entered, c_void_p), b"Q@:@")
        _objc.class_replaceMethod(its, name("performDragOperation:"), ctypes.cast(took, c_void_p), b"B@:@")
    with pool():
        text = send(kind("NSString"), "stringWithUTF8String:", b"public.file-url", takes=(c_char_p,))
        send(view, "registerForDraggedTypes:", send(kind("NSArray"), "arrayWithObject:", text, takes=(c_void_p,)), takes=(c_void_p,), gives=None)
    return True
