"""What Windows does for the other files, done for Linux. Only the desktop's own tools are used, and each may be missing: then that one function is not there."""
import contextlib, ctypes, errno, fcntl, mmap, os, re, shutil, subprocess, tkinter as tk
from tkinter import filedialog
from unix import QUIET, alone, append, connected, drawn, for_now, rename_in_steps, said, slot, slots, tidy, within  # noqa: F401 (for the other files)


# -- how it looks
def _font(key, otherwise):
    m = re.fullmatch(r"'(.+?)(?: (?:Regular|Medium))? (\d+(?:\.\d+)?)'", said("gsettings", "get", "org.gnome.desktop.interface", key))
    return m[1] if m else otherwise


FONT, MONO = _font("font-name", "sans-serif"), _font("monospace-font-name", "monospace")


def fonts(root):
    """The letters of the desktop, instead of those of old X programs."""
    from tkinter import font
    for name in ("TkDefaultFont", "TkTextFont", "TkMenuFont", "TkHeadingFont", "TkCaptionFont", "TkTooltipFont"):
        with contextlib.suppress(tk.TclError):
            font.nametofont(name, root).configure(family=FONT)


def dark():
    return "dark" in said("gsettings", "get", "org.gnome.desktop.interface", "color-scheme")


def _name(kind, word):
    """The desktop knows by this name which program a window belongs to (StartupWMClass in fotarka.desktop)."""
    start = kind.__init__

    def init(self, *a, **k):
        if word not in k and (word == "class_" or len(a) < 3):
            k[word] = "Fotarka"
        start(self, *a, **k)
    kind.__init__ = init


_name(tk.Tk, "className")
_name(tk.Toplevel, "class_")


def icon(root, here):
    from PIL import Image, ImageTk
    picture = Image.open(os.path.join(here, "app.ico")).convert("RGBA")
    root.fotarka_icons = [ImageTk.PhotoImage(picture.resize((n, n), Image.LANCZOS), master=root) for n in (128, 48, 32, 16)]
    root.iconphoto(True, *root.fotarka_icons)


def zoomed(window):
    return bool(int(window.attributes("-zoomed")))


def zoom(window):
    window.attributes("-zoomed", True)


def wheel(widget, do):
    """Calls do(steps) when the mouse wheel turns; down is more than 0."""
    widget.bind("<Button-4>", lambda e: do(-1), add=True)
    widget.bind("<Button-5>", lambda e: do(1), add=True)


class _Screen(ctypes.Structure):
    _fields_ = [("number", ctypes.c_int), ("x", ctypes.c_short), ("y", ctypes.c_short), ("wide", ctypes.c_short), ("high", ctypes.c_short)]


def screens():
    """All screens: (left, top, right, bottom)."""
    try:
        x, xinerama = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXinerama.so.1")
    except OSError:
        return []
    x.XOpenDisplay.restype, x.XOpenDisplay.argtypes, x.XCloseDisplay.argtypes, x.XFree.argtypes = ctypes.c_void_p, [ctypes.c_char_p], [ctypes.c_void_p], [ctypes.c_void_p]
    xinerama.XineramaQueryScreens.restype, xinerama.XineramaQueryScreens.argtypes = ctypes.POINTER(_Screen), [ctypes.c_void_p, ctypes.POINTER(ctypes.c_int)]
    d = x.XOpenDisplay(None)
    if not d:
        return []
    try:
        n = ctypes.c_int()
        found = xinerama.XineramaQueryScreens(d, ctypes.byref(n))
        out = [(s.x, s.y, s.x + s.wide, s.y + s.high) for s in (found[k] for k in range(n.value))] if found else []
        if found:
            x.XFree(found)
        return out
    finally:
        x.XCloseDisplay(d)


def screen(x, y, near=True):
    """The screen at this point: (left, top, right, bottom). None if there is no screen, and `near` is off."""
    all = screens()
    here = next((s for s in all if s[0] <= x < s[2] and s[1] <= y < s[3]), None)
    far = lambda s: max(s[0] - x, x - s[2], 0) + max(s[1] - y, y - s[3], 0)
    return here or (min(all, key=far) if near and all else None)


# -- choosing files: with the dialogs of the desktop, where they are
def _chosen(more, parent=None, title=None, initialdir=None, initialfile=None, filetypes=None, confirmoverwrite=True, **_):
    """The paths that were chosen. None: this desktop has no such dialog."""
    if not shutil.which("zenity"):
        return None
    parent = parent or tk._get_default_root()
    args = ["zenity", "--file-selection", "--separator=\n", *more] + ([f"--title={title}"] if title else [])
    if initialdir or initialfile:
        args.append("--filename=" + os.path.join(initialdir or os.path.expanduser("~"), initialfile or ""))
    for name, ends in filetypes or ():
        ends = ends.split() if isinstance(ends, str) else ends
        args.append(f"--file-filter={name.replace('|', '/')} | " + " ".join(f"{e.lower()} {e.upper()}" if e != e.upper() else e for e in ends))  # cameras write DSC00001.ARW
    if filetypes and "--save" not in more:
        args.append("--file-filter=All files | *")
    try:
        p = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8", errors="surrogateescape")
    except OSError:
        return None
    # Our window goes on, but doesn't take clicks or keys until the dialog is closed.
    before, done, wall = parent.grab_current(), tk.BooleanVar(parent), tk.Frame(parent.winfo_toplevel(), width=1, height=1)
    wall.place(x=0, y=0)
    box = []

    def look():
        if p.poll() is None:
            timer[0] = parent.after(50, look)
        else:
            box.append(p.stdout.read())
            done.set(True)
    timer = [parent.after(50, look)]
    try:
        with contextlib.suppress(tk.TclError):
            wall.grab_set()
        parent.wait_variable(done)
    finally:
        if p.poll() is None:  # the window was closed meanwhile
            p.terminate()
        with contextlib.suppress(tk.TclError):
            parent.after_cancel(timer[0])
            wall.destroy()
            if before and before.winfo_exists():
                before.grab_set()
    if not box or p.returncode not in (0, 1, 5):
        return None
    return [l for l in box[0].rstrip("\n").split("\n") if l] if p.returncode == 0 else []


def _dialogs():
    def instead(name, more, one):
        old = getattr(filedialog, name)

        def ask(**options):
            r = _chosen(more, **options)
            if r is None:
                return old(**options)
            return (r[0] if r else "") if one else tuple(r)
        setattr(filedialog, name, ask)
    instead("askopenfilename", [], True)
    instead("askopenfilenames", ["--multiple"], False)
    instead("askdirectory", ["--directory"], True)
    instead("asksaveasfilename", ["--save"], True)


_dialogs()


# -- files
def open_file(path):
    """In the program that the desktop uses for it."""
    if not shutil.which("xdg-open"):
        raise OSError(errno.ENOENT, "xdg-open is not installed")
    subprocess.Popen(["xdg-open", path], start_new_session=True, **QUIET)


def show_file(path):
    """In the file manager, chosen. If it can't do that: its folder."""
    from urllib.parse import quote
    path = os.path.abspath(path)
    if not said("gdbus", "call", "--session", "--timeout", "2", "--dest", "org.freedesktop.FileManager1", "--object-path", "/org/freedesktop/FileManager1",
                 "--method", "org.freedesktop.FileManager1.ShowItems", f"['file://{quote(os.fsencode(path))}']", "").startswith("()"):
        with contextlib.suppress(OSError):
            open_file(os.path.dirname(path))


_c = ctypes.CDLL(None, use_errno=True)


def rename_new(old, new):
    """Gives a file another name, and never replaces one: os.rename would do that here without a word. The same as in the engine."""
    r = -1
    if hasattr(_c, "renameat2"):
        r = _c.renameat2(-100, ctypes.c_char_p(os.fsencode(old)), -100, ctypes.c_char_p(os.fsencode(new)), 1)
        if r and (e := ctypes.get_errno()) not in (errno.EINVAL, errno.ENOSYS, errno.ENOTSUP):
            raise OSError(e, "Another file has this name already" if e == errno.EEXIST else os.strerror(e), old, None, new)
    if r:
        rename_in_steps(old, new)


def _mounts():
    """{folder where a disk or server is: its kind}"""
    out = {}
    with contextlib.suppress(OSError):
        with open("/proc/self/mountinfo", encoding="utf-8", errors="surrogateescape") as f:
            for line in f:
                left, _, right = line.partition(" - ")
                out[re.sub(r"\\([0-7]{3})", lambda m: chr(int(m[1], 8)), left.split()[4])] = right.split()[0]
    return out


SERVERS = ("nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "fuse.sshfs", "fuse.gvfsd-fuse", "fuse.vmhgfs-fuse", "vmhgfs", "davfs", "fuse.rclone", "fuse.davfs2", "ncpfs", "afs", "ceph", "fuse.glusterfs")


def has_bin(path):
    """Only then are originals moved there. Servers and disks where no Trash can be made have none: these files stay."""
    if not shutil.which("gio"):
        return False
    path = os.path.realpath(path)
    while not os.path.lexists(path) and os.path.dirname(path) != path:
        path = os.path.dirname(path)
    mounts, top = _mounts(), path
    while top not in mounts and os.path.dirname(top) != top:
        top = os.path.dirname(top)
    if mounts.get(top) in SERVERS or mounts.get(top) in ("tmpfs", "ramfs", "overlay", "squashfs", "iso9660", "devtmpfs"):
        return False
    try:
        if os.stat(path).st_dev == os.stat(os.path.expanduser("~")).st_dev:
            return True
    except OSError:
        return False
    own = os.path.join(top, f".Trash-{os.getuid()}")
    return os.access(own if os.path.isdir(own) else top, os.W_OK)


def recycle(paths, window=0):
    """Moves files to the Trash. Returns those that are gone from their place. A file that can't go there stays: nothing is ever deleted instead."""
    paths = [os.path.abspath(p) for p in paths if has_bin(p)]
    for k in range(0, len(paths), 200):
        with contextlib.suppress(OSError):
            subprocess.run(["gio", "trash", "--", *paths[k:k + 200]], **QUIET)
    return [p for p in paths if not os.path.lexists(p)]


def unbuffered(path, step):
    """The parts of a file from the disk or the server itself, not from what Linux still has in memory."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_DIRECT)
        direct = True
    except OSError as e:
        if e.errno != errno.EINVAL:
            raise
        fd, direct = os.open(path, os.O_RDONLY), False  # this disk can't do that
    try:
        os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
        with contextlib.closing(mmap.mmap(-1, step)) as room:  # begins at the start of a page, as it must
            while True:
                try:
                    n = os.readv(fd, [room])
                except OSError as e:
                    if not direct or e.errno != errno.EINVAL:
                        raise
                    at, direct = os.lseek(fd, 0, os.SEEK_CUR), False  # the odd end of a file
                    fcntl.fcntl(fd, fcntl.F_SETFL, fcntl.fcntl(fd, fcntl.F_GETFL) & ~os.O_DIRECT)
                    os.lseek(fd, at, os.SEEK_SET)
                    continue
                if not n:
                    return
                yield room[:n]
    finally:
        os.close(fd)


def drive(path):
    """Where a stick, another disk or a server is found. Nothing for the disk of the system."""
    m = re.match(r"/(?:(?:run/)?media/[^/]+/[^/]+|mnt/[^/]+|run/user/\d+/gvfs/[^/]+)", os.path.abspath(path))
    return m[0] if m else ""


def alive(pid):
    """Is this one of our windows that is still open?"""
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            return b"app.pyw" in f.read()
    except OSError:
        return False


@contextlib.contextmanager
def awake(why):
    """The computer doesn't go to sleep meanwhile."""
    try:  # it ends with its input, so also when this program is ended by force
        p = subprocess.Popen(["systemd-inhibit", "--what=sleep:idle", "--who=Fotarka", f"--why={why}", "cat"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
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
    base = os.environ.get("XDG_CONFIG_HOME") or ""
    return os.path.join(base if os.path.isabs(base) else os.path.expanduser("~/.config"), "fotarka")


def alarm(title, text):
    """A message when nothing else works."""
    subprocess.run(["zenity", "--error", f"--title={title}", "--no-markup", f"--text={text}"])
