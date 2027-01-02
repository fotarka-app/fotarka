"""What is the same on Linux and macOS: locks, names, and the small pictures for the lists. linux.py and mac.py do the rest."""
import contextlib, errno, fcntl, os, re, shutil, subprocess, sys, tempfile, time, tkinter as tk

QUIET = dict(stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def said(*args):
    """What a small program answers. Nothing if it isn't there."""
    try:
        return subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", timeout=3).stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        return ""


def _geometry(self, new=None):
    """A window that was never shown doesn't tell which size it was given, so that is kept here."""
    if new and (m := re.match(r"(\d+)x(\d+)", new)):
        self.asked_size = int(m[1]), int(m[2])
    return _wm_geometry(self, new)


_wm_geometry = tk.Wm.wm_geometry
tk.Wm.wm_geometry = tk.Wm.geometry = _geometry


# -- files
def rename_in_steps(old, new):
    """Gives a file another name on a disk that can't refuse a taken name in one step."""
    if os.path.isdir(old):
        if os.path.lexists(new):
            raise FileExistsError(errno.EEXIST, "Another file has this name already", new)
        os.rename(old, new)
        return
    try:
        os.link(old, new)  # refuses too
    except FileExistsError:
        raise
    except OSError:  # without links: FAT and some servers
        if os.path.lexists(new):
            raise FileExistsError(errno.EEXIST, "Another file has this name already", new) from None
        os.rename(old, new)
    else:
        os.unlink(old)


def append(path, data):
    """Puts this at the end in one step."""
    fd = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o666)
    try:
        if data and os.write(fd, data) != len(data):
            raise OSError(errno.ENOSPC, os.strerror(errno.ENOSPC), path)
    finally:
        os.close(fd)


def within(path, folder):
    """Is this path the folder, or in it, also under another name? On a USB stick or a server, "Photos" and "PHOTOS" can be the same folder."""
    try:
        it = os.stat(folder)
    except OSError:
        return False
    while True:
        with contextlib.suppress(OSError):
            if os.path.samestat(os.stat(path), it):
                return True
        if os.path.dirname(path) == path:
            return False
        path = os.path.dirname(path)


def connected(drive):
    try:
        return not drive or os.path.ismount(drive) or bool(os.listdir(drive))
    except OSError:
        return False


# -- one at a time
def _place(name):
    """A file in the memory that only this user has. It is gone after a restart."""
    folder = os.environ.get("XDG_RUNTIME_DIR") or ""
    return os.path.join(folder if os.path.isdir(folder) else tempfile.gettempdir(), name)


def _hold(name):
    """The file, locked, or None if another program of ours has it. The lock goes with the program, however it ends."""
    try:
        fd = os.open(_place(name), os.O_RDWR | os.O_CREAT | os.O_CLOEXEC, 0o600)
    except OSError:
        return None
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return fd
    except OSError:
        os.close(fd)
        return None


slots = []  # kept as long as the program runs


def slot():
    """How many of these windows are open already, in all our programs."""
    for n in range(10):
        if (fd := _hold(f"fotarka_small{n}")) is not None:
            slots.append(fd)
            return n
    return 0


def let_go(place):
    """This window is closed: the next one can stand in its place."""
    if place in slots:
        slots.remove(place)
        os.close(place)


@contextlib.contextmanager
def alone(what):
    """Reading a list, changing it and saving it, while no other window of ours does the same. After 5 seconds it goes on anyway."""
    end = time.monotonic() + 5
    while (fd := _hold(f"fotarka_{what}")) is None and time.monotonic() < end:
        time.sleep(.02)
    try:
        yield
    finally:
        if fd is not None:
            os.close(fd)


# -- small pictures for the lists
def drawn(kind, side, back):
    """A folder, a photo, a video, an archive or a sheet of paper, as a picture."""
    from PIL import Image, ImageDraw
    k = 8
    image = Image.new("RGB", (16 * k, 16 * k), back)
    d = ImageDraw.Draw(image)
    box = lambda a, b, c, e, colour, r=1: d.rounded_rectangle((a * k, b * k, c * k - 1, e * k - 1), r * k, fill=colour)
    dot = lambda x, y, r, colour: d.ellipse(((x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k), fill=colour)
    shape = lambda colour, *p: d.polygon([(x * k, y * k) for x, y in p], fill=colour)
    if kind == "folder":
        box(1, 2.5, 7.5, 8, "#d9a62e")
        box(1, 4.5, 15, 13.5, "#f5cd62")
    elif kind == "photo":
        box(1, 2.5, 15, 13.5, "#3b82d6")
        dot(5, 6, 1.5, "#ffe28a")
        shape("#dcecfa", (2, 12.5), (6, 8.5), (8, 10.5), (11, 6.5), (14, 10), (14, 12.5))
    elif kind == "video":
        box(1, 2.5, 15, 13.5, "#e06a2c")
        shape("#ffffff", (6.3, 5.2), (11, 8), (6.3, 10.8))
    elif kind == "packed":
        box(1.5, 2, 14.5, 14, "#2f9e6e")
        box(7, 2, 9, 9, "#ffffff", 0)
        box(6.3, 8, 9.7, 11, "#ffffff", .5)
    else:
        box(3, 1.5, 13, 14.5, "#9aa3ad")
        box(3.7, 2.2, 12.3, 13.8, "#f7f8fa", .6)
        for y in (5, 7.5, 10):
            box(5.3, y, 10.7, y + .9, "#aab2bb", 0)
    return image.resize((side, side), Image.LANCZOS)


# -- copies that are only made to look at them
def _looked_at():
    base = os.environ.get("XDG_CACHE_HOME") or ""
    cache = os.path.expanduser("~/Library/Caches" if sys.platform == "darwin" else "~/.cache")
    return os.path.join(base if os.path.isabs(base) else cache, "fotarka", "open")


def for_now():
    """A new folder for a file that is only opened. tidy() clears it away later."""
    os.makedirs(_looked_at(), mode=0o700, exist_ok=True)
    return tempfile.mkdtemp(dir=_looked_at())


def tidy():
    """Opened copies that are older than two days. They can't have been changed: they are write-protected."""
    with contextlib.suppress(OSError):
        for f in os.scandir(_looked_at()):
            if f.is_dir(follow_symlinks=False) and time.time() - f.stat(follow_symlinks=False).st_mtime > 2 * 86400:
                shutil.rmtree(f.path, ignore_errors=True)
