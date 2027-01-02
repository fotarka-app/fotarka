"""The options: saved as name=value lines, which fotarka-open.exe reads too."""
import contextlib, ctypes, os, queue, random, re, shutil, subprocess, tempfile, threading, time, tkinter as tk
from tkinter import filedialog, messagebox, ttk
import progress, style, system
from system import HIDE, WINDOWS
if WINDOWS:
    import winreg
else:
    from system import desktop

PACKED = (".fka", ".arwz")  # ours, and that of versions before 1.0 (ARW Packer). Only the name is different.


def packed(path):
    return path.lower().endswith(PACKED)


def plain(path):
    """photo.arw.fka and photo.arw.arwz become photo.arw."""
    return os.path.splitext(path)[0] if packed(path) else path


def found(path):
    """The packed file of a photo, if there is one."""
    return next((path + e for e in PACKED if os.path.exists(path + e)), None)


def own_folder():
    """Our settings. The first time they begin as those of ARW Packer, which keeps its own."""
    if not WINDOWS:
        return desktop.settings()
    base = os.environ.get("APPDATA", os.path.expanduser("~"))
    ours, old, new = os.path.join(base, "Fotarka"), os.path.join(base, "ARW Packer"), os.path.join(base, f"Fotarka.{os.getpid()}.tmp")
    if not os.path.exists(ours) and os.path.isdir(old):
        try:
            os.mkdir(new)
            for f in os.listdir(old):
                if os.path.isfile(os.path.join(old, f)) and not f.startswith("job_"):
                    shutil.copy2(os.path.join(old, f), new)
            os.rename(new, ours)
        except OSError:
            shutil.rmtree(new, ignore_errors=True)
    return ours


FOLDER = os.environ.get("FOTARKA_SETTINGS") or own_folder()
FILE = os.path.join(FOLDER, "settings.txt")
COMMAND = r"Software\Classes\Fotarka.File\shell\open\command"
SERVER = r"Software\Classes\CLSID\{B1E6C2A4-7D3F-4C58-9A21-5F0E8D6C3B72}\InprocServer32"
MENU = r"Software\Classes\Directory\shell\Fotarka\shell\1\command"
OLD_MENU = r"Software\Classes\Directory\shell\Fotarka\command"  # before 1.7
CACHE = "Fotarka cache"  # the folder next to packed files with restored copies
CACHE_NAMES = (CACHE.lower(), "arwz cache")  # the second one before 1.0: where it exists it stays in use
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
PROGRAMS = "lightroom.exe; lightroomcc.exe; photoshop.exe; bridge.exe; resolve.exe; adobe premiere pro.exe; afterfx.exe; captureone.exe; darktable.exe; dxo photolab.exe; affinity photo 2.exe"
DEFAULTS = dict(viewer="", program="", quick="0", folder="1", ahead="1", behind="0", view_threads="0", threads="", low="1", space_gb="3",
                thumbnails="", pack_low="1", skip="1", remember="1", out="", list_size="0", watch="0",
                drag_out="", cache="beside", explorer_drag="1", startup="0", drag_programs=PROGRAMS, take_jpeg="1", take_other="1", take_video="1", repair="1", smallest="0", smallest_jpeg="0", fast_video="0", gpu="0", cards="", copy_rest="0", offer_free="0", free_archive="0", second="", archive_pictures="1", small_close="0", tip="", menu="1", theme="auto", window="", last="")
RAWS = (".arw", ".arq", ".sr2", ".srf", ".dng", ".nef", ".nrw", ".cr2", ".cr3", ".crw", ".raf", ".orf", ".rw2",
        ".rwl", ".raw", ".pef", ".srw", ".3fr", ".fff", ".iiq", ".mos", ".mef", ".mrw", ".erf", ".kdc", ".dcr",
        ".k25", ".gpr", ".x3f")
KINDS = {"take_jpeg": (".jpg", ".jpeg", ".jpe", ".jfif", ".jif", ".mpo", ".insp"),
         "take_other": (".png", ".apng", ".gif", ".tif", ".tiff", ".bmp", ".dib", ".tga", ".psd", ".psb", ".webp", ".heic", ".heif",
                        ".hif", ".avif", ".jxl", ".jp2", ".j2k", ".jpf", ".jpx", ".ppm", ".pgm", ".pbm", ".pnm", ".pam", ".pfm",
                        ".dpx", ".cin", ".exr", ".hdr", ".ico", ".dds", ".qoi", ".pcx", ".sgi",
                        ".fits", ".fts"),
         "take_video": (".r3d", ".nev", ".braw", ".crm", ".ari", ".arx", ".mlv", ".mov", ".qt", ".mp4", ".m4v", ".avi", ".mkv",
                        ".webm", ".mts", ".m2ts", ".mxf", ".mpg", ".mpeg", ".m2v", ".m2t", ".vob", ".tod", ".wmv", ".asf", ".flv",
                        ".f4v", ".3gp", ".3g2", ".ogv", ".dv", ".dif", ".y4m", ".yuv", ".insv", ".lrv", ".360", ".rm", ".rmvb",
                        ".ts", ".h264", ".264", ".avc", ".h265", ".265", ".hevc",
                        ".ser", ".cine")}
THREADS = max(1, os.cpu_count() or 8)
VIEWERS = {"imageglass": "ImageGlass", "default": "The default Windows program", "program": "Another program:", "off": "Nothing (not set up)"}
CACHES = {"beside": "In a folder named \"Fotarka cache\" next to the packed files", "same": "In the same folder as the packed files", "folder": "In one folder for everything:"}
LIST = {"0": "Off", "48": "Small", "96": "Large"}


def ours(key, program, name=None):
    """Is this copy of the program the one that Windows uses?"""
    if not WINDOWS:
        return False
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as k:
            return os.path.normcase(program) in os.path.normcase(winreg.QueryValueEx(k, name)[0])
    except OSError:
        return False


def used_opener():
    """The fotarka-open.exe that Windows uses now, of this or of another version. Nothing if none is set up, or if it is gone."""
    if not WINDOWS:
        return None
    for key in (COMMAND, MENU, OLD_MENU, SERVER):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as k:
                text = winreg.QueryValueEx(k, None)[0]
        except OSError:
            continue
        exe = os.path.join(os.path.dirname(text.split('"')[1] if text.startswith('"') and text.count('"') > 1 else text), "fotarka-open.exe")
        if os.path.isfile(exe):
            return exe
    return None


def menu_there():
    """Is Fotarka in the right-click menu of Explorer?"""
    if not WINDOWS:
        return False
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, MENU):
            return True
    except OSError:
        return False


def count(value):
    """Threads for a saved value: 0 means all, also on a computer with more of them."""
    n = int(value) if str(value).isdecimal() else 0
    return THREADS if n == 0 else min(n, THREADS)


class Threads(ttk.Frame):
    """A slider for the number of processor threads. Calls `changed` with the value to save."""
    def __init__(self, parent, text, value, changed, length=200, width=None):
        super().__init__(parent)
        self.changed, self.value = changed, count(value)
        ttk.Label(self, text=text, width=width).pack(side="left")
        self.scale = ttk.Scale(self, from_=1, to=max(2, THREADS), length=length, command=self.move)
        self.label = ttk.Label(self, width=16)
        self.scale.pack(side="left", padx=6)
        self.label.pack(side="left")
        self.set(value)

    def set(self, value):
        self.value = count(value)
        self.scale.set(self.value)
        self.show()

    def show(self):
        self.label.configure(text=f"all {THREADS}" if self.value == THREADS else f"{self.value} of {THREADS}")

    def move(self, position):
        n = min(THREADS, round(float(position)))
        if n != self.value:
            self.value = n
            self.show()
            self.changed("0" if n == THREADS else str(n))


def load(opener):
    values, old = dict(DEFAULTS), {}
    try:
        with open(FILE, encoding="utf-8", errors="replace") as f:
            for line in f:
                name, sign, value = line.strip().partition("=")
                old[name] = value
                if sign and name in values and (value.isdecimal() or not DEFAULTS[name].isdecimal()):  # a damaged number counts as not there
                    values[name] = value.replace("\0", "")
    except OSError:
        pass
    if values["viewer"] not in ("", "imageglass", "default", "off"):
        values["program"], values["viewer"] = values["viewer"], "program"
    if "threads" not in old:  # options of v0.5 and before
        values["threads"] = {"low": "2", "medium": "8"}.get(old.get("pack"), "0")
        values["view_threads"] = "0" if values["view_threads"] == "8" else values["view_threads"]
    if "cache" not in old and values["drag_out"]:  # chosen in v0.11
        values["cache"] = "folder"
    opener = used_opener() or opener  # with several versions, one of them does this for all
    values["startup"] = "1" if ours(RUN, dragger(opener), "Fotarka drag") else "0"
    # Show what is really set up in Windows.
    if not ours(COMMAND, opener):
        values["viewer"] = "off"
    elif values["viewer"] in ("", "off"):
        values["viewer"] = "imageglass"
    values["thumbnails"] = "1" if ours(SERVER, os.path.join(os.path.dirname(opener), "fotarka_thumbs.dll")) else "0"
    use_card(values)
    return values


def use_card(values):
    """Everything that fka.exe is started for should use the graphics card, or not. No names: the best one."""
    os.environ["FOTARKA_USE_GPU"] = values["gpu"]
    os.environ["FOTARKA_CARDS"] = values["cards"]


def cards(exe):
    """The graphics cards that fka.exe can use, the best one first: their names, and what else there is to say."""
    try:
        r = subprocess.run([exe, "cards"], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", timeout=90, creationflags=HIDE)
        return [(l.split("\t") + [""])[:2] for l in r.stdout.splitlines() if l.strip()] if r.returncode == 0 else []
    except (OSError, subprocess.TimeoutExpired):
        return []


def soon(ask, otherwise, most=1.5):
    """The answer of ask(), or `otherwise` if it takes too long: a server that is switched off lets Windows wait for half a minute, and the window with it."""
    box = []

    def work():
        with contextlib.suppress(OSError, ValueError):
            box.append(ask())
    t = threading.Thread(target=work, daemon=True)
    t.start()
    t.join(most)
    return box[0] if box else otherwise


def gone(path):
    """Deletes a temporary file of ours. An antivirus program may be reading it: then Windows clears it away some day."""
    with contextlib.suppress(OSError):
        os.unlink(path)


def tidy():
    """Lists of file names and other small temporary things that stayed behind when Fotarka was ended by force. Only our own exact names, and only
    after two days. Restored copies ("Fotarka ...") are never touched: somebody may still need them."""
    mine = re.compile(r"fotarka_(([a-z0-9_]{8}|drag_\d+|menu_[a-z]+(_\d+)?)\.(txt|xml|jpg)|estimate_\d+|old|(trial|watch)_[a-z0-9_]{8})")
    with contextlib.suppress(OSError):
        for f in os.scandir(tempfile.gettempdir()):
            with contextlib.suppress(OSError):
                if mine.fullmatch(f.name) and not f.is_symlink() and not f.is_junction() and time.time() - f.stat().st_mtime > 2 * 86400:
                    shutil.rmtree(f.path, ignore_errors=True) if f.is_dir() else os.unlink(f.path)


def exact(path):
    """The full path of this. Windows and os.path.abspath leave out spaces and dots at the end of a name, and would open another file."""
    return os.path.normpath(path) if os.path.isabs(path) else os.path.abspath(path)


def walk(top, onerror=None):
    """os.walk, without folders whose name ends with a space or a dot: Windows programs would find the files of another folder in them."""
    for folder, dirs, files in os.walk(top, onerror=onerror):
        if not WINDOWS:  # it gives them in no order at all
            dirs.sort(key=str.lower), files.sort(key=str.lower)
        for d in [d for d in dirs if d.endswith((" ", ".")) and WINDOWS]:
            dirs.remove(d)
            if onerror:
                onerror(OSError(22, "The name of this folder ends with a space or a dot, so Windows programs can't open it. Rename it first", os.path.join(folder, d)))
        yield folder, dirs, files


def hush(proc):
    """Closes the input of a program of ours, which tells it to stop. It may have ended at this very moment."""
    with contextlib.suppress(OSError, ValueError):
        proc.stdin.close()


def dragger(opener):
    return os.path.join(os.path.dirname(opener), "fotarka-drag.exe")


def cache(v):
    """Where files are restored for other programs, for fka.exe."""
    return v["drag_out"] if v["cache"] == "folder" and v["drag_out"] else "same" if v["cache"] == "same" else "beside"


def drag_helper(values, opener):
    """Dragging from Explorer needs a small program that waits in the background, also when the window is closed."""
    if not WINDOWS:
        return
    opener = used_opener() or opener
    try:
        subprocess.Popen([dragger(opener)] + ([] if values["explorer_drag"] == "1" else ["--stop-all"]), cwd=os.path.dirname(opener), creationflags=HIDE)
    except OSError:
        pass  # everything else works without it


def tell_windows(before, now, opener, first=False):
    """Sets up what changed in Windows, with the version that Windows uses already. Returns what went wrong. `first`: also what is on but not set up."""
    if not WINDOWS:
        return []
    wrong, first, opener = [], first and not used_opener() and (now["viewer"] != "off" or "1" in (now["thumbnails"], now["menu"])), used_opener() or opener
    if (first or any(before[k] != now[k] for k in ("viewer", "program", "thumbnails", "menu"))) and subprocess.run([opener, "--register"], creationflags=HIDE).returncode:
        wrong.append("Windows refused the change for .fka files.")
    if before["startup"] != now["startup"] and subprocess.run([dragger(opener), "--startup", "on" if now["startup"] == "1" else "off"], creationflags=HIDE).returncode:
        wrong.append("Windows did not allow the helper to start by itself.")
    drag_helper(now, opener)
    return wrong


def write(path, text, errors="replace"):
    """Saves one of our own files. It is either the old or the new one, whatever happens: also when the power fails, or when two windows save at the same moment."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    new = f"{path}.{os.getpid()}.{threading.get_ident()}.tmp"
    try:
        with open(new, "w", encoding="utf-8", newline="\n", errors=errors) as f:
            f.write(text)
            f.flush()
            os.fsync(f.fileno())
        end = time.monotonic() + 5
        while True:  # another program may be reading the old one at this moment
            try:
                return os.replace(new, path)
            except PermissionError:
                if time.monotonic() > end:
                    raise
                time.sleep(random.uniform(.005, .05))
    except BaseException:
        with contextlib.suppress(OSError):
            os.unlink(new)
        raise


def aside(path):
    """A file of ours that can't be read is kept, not written over."""
    with contextlib.suppress(OSError):
        os.replace(path, path + ".bad")


@contextlib.contextmanager
def alone(what):
    """Reading a list, changing it and saving it, while no other window of ours does the same."""
    if not WINDOWS:
        with desktop.alone(what):
            yield
        return
    k = ctypes.WinDLL("kernel32")
    k.CreateMutexW.restype, k.WaitForSingleObject.argtypes = ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_uint]
    k.ReleaseMutex.argtypes = k.CloseHandle.argtypes = [ctypes.c_void_p]
    h = k.CreateMutexW(None, False, f"Fotarka {what}")
    got = h and k.WaitForSingleObject(h, 5000) in (0, 0x80)  # 0x80: the one that had it has ended. After 5 seconds it goes on anyway.
    try:
        yield
    finally:
        if got:
            k.ReleaseMutex(h)
        if h:
            k.CloseHandle(h)


def save(values):
    out = dict(values, viewer=values["program"] if values["viewer"] == "program" else values["viewer"])
    write(FILE, "".join(f"{k}={str(v).replace(chr(10), ' ').strip()}\n" for k, v in out.items()))
    use_card(values)


def is_text(path):
    """Files that end in .ts are mostly program text. Videos have the same mark at the start of every packet."""
    if not path.lower().endswith(".ts"):
        return False
    try:
        with open(path, "rb") as f:
            b = f.read(377)
        return len(b) < 377 or any(b[k] != 0x47 for k in (0, 188, 376))
    except OSError:
        return True


def kinds(v):
    """Endings of the files to take from folders."""
    return (*RAWS, *PACKED, *(e for k, ends in KINDS.items() if v[k] == "1" for e in ends))


def pack_choices(v):
    """What the packed files are like. For fka pack only."""
    return ([] if v["repair"] == "1" else ["--no-repair"]) + (["--smallest"] if v["smallest"] == "1" else []) + (["--smallest-jpeg"] if v["smallest_jpeg"] == "1" else []) + (["--fast-video"] if v["fast_video"] == "1" else [])


def copy_rest(v):
    """With a folder for packed files: what can't be made smaller goes there too."""
    return ["--copy"] if v["copy_rest"] == "1" else []


def pack_arguments(v):
    return ["--threads", str(count(v["threads"]))] + (["--low"] if v["pack_low"] == "1" else []) + (["--skip"] if v["skip"] == "1" else []) + pack_choices(v)


class Options(tk.Toplevel):
    def __init__(self, root, values, opener, changed):
        super().__init__(root)
        self.values, self.opener, self.changed, self.vars = values, opener, changed, {}
        self.title("Options")
        self.resizable(False, False)
        self.transient(root)
        book = ttk.Notebook(self)
        book.access_name = "Options"
        book.pack(padx=10, pady=10, fill="both")

        page = self.page(book, "Viewing", WINDOWS)
        self.choice(page, "viewer", "Double-clicking a .fka file opens it in", VIEWERS)
        row = ttk.Frame(page)
        row.pack(fill="x", pady=2)
        self.program = ttk.Entry(row, textvariable=self.var("program"), width=46)
        self.program.access_name = "Path of another program"
        self.program.pack(side="left", padx=(20, 6))
        self.browse = ttk.Button(row, text="Choose...", command=self.choose)
        self.browse.pack(side="left")
        self.check(page, "quick", "Open the quick preview instead of the RAW photo",
                   "Shows the camera's own JPEG, which opens at once and hardly uses the processor. Right-click a file to open it the other way.")
        self.check(page, "folder", "Show the whole folder, so that the arrow keys work",
                   "Off: only the photo that you open is restored.")
        self.check(page, "prepare", "Prepare other photos in advance", "The next photo appears instantly, but the processor is busier.")
        self.row = ttk.Frame(page)
        self.row.pack(fill="x", padx=20)
        for name, text, low in (("ahead", "next photos", 0), ("behind", "previous photos", 0)):
            s = ttk.Spinbox(self.row, textvariable=self.var(name), from_=low, to=5, width=3, state="readonly")
            s.access_name = "Prepare: " + text
            s.pack(side="left")
            ttk.Label(self.row, text=text).pack(side="left", padx=(4, 14))
        self.check(page, "thumbnails", "Show thumbnails of .fka files in Explorer", "They are made from the camera's JPEG, without unpacking the RAW photo. Videos have none.")

        self.check(page, "menu", "Right-click menu in Explorer", "Compress photos, videos and folders; check and repair .fka files. In Windows 11, it is under \"Show more options\".")

        page = self.page(book, "Processor and disk")
        ttk.Label(page, text="Processor threads to use").pack(anchor="w")
        for name, text in (("threads", "Compressing, restoring, checking"), ("view_threads", "Opening files"))[:2 if WINDOWS else 1]:
            Threads(page, text, self.values[name], self.var(name).set, width=32).pack(anchor="w", padx=20, pady=2)
        if WINDOWS:
            self.check(page, "low", "Give other programs priority when opening photos")
        self.check(page, "pack_low", "Give other programs priority when compressing")
        self.check(page, "fast_video", "Faster method for R3D and ProRes videos", "Packs and restores 3 to 5 times as fast" + ("" if system.MAC else ", without a graphics card") + ". R3D and ProRes 422 files get 1 to 2 percentage points larger, ProRes 4444 files smaller. Versions before 1.15 can't open them.")
        here = ttk.Frame(page) if system.MAC else page  # no graphics card is used on a Mac: that part is not shown
        self.check(here, "gpu", "Use the graphics card for RAW photos, R3D and ProRes", "They are compressed, checked and restored several times as fast. The files are about the same size, at most a few percent larger. "
                   "The processor still checks every file before it is saved. Versions before 1.12 can't open these photos, and versions before 1.15 can't open these videos. No graphics card is needed to open them.")
        self.card = ttk.Label(here, text="Looking for a graphics card...", style="Grey.TLabel", wraplength=style.WIDE, justify="left")
        self.card.pack(anchor="w", padx=20)
        progress.turn(self.card, lambda: self.card["text"].endswith("..."))
        self.card_row, self.cards = ttk.Frame(here), {}  # a box for every card, if there are several
        self.found = queue.Queue()
        found = self.found  # (not self: the search may take longer than the window is open, and would keep it in memory)
        threading.Thread(target=lambda: found.put([] if system.MAC else cards(os.path.join(os.path.dirname(opener), system.FKA))), daemon=True).start()
        self.look = self.after(100, self.show_card)
        row = ttk.Frame(page)
        row.pack(fill="x", pady=(10, 0))
        ttk.Label(row, text="Temporary space for opened photos (GB):").pack(side="left")
        ttk.Spinbox(row, textvariable=self.var("space_gb"), from_=1, to=1000, width=6).pack(side="left", padx=6)
        self.clean = ttk.Button(page, text="Delete temporary photos now", command=self.clean_up)
        self.clean.pack(anchor="w", pady=8)
        if not WINDOWS:
            row.pack_forget(), self.clean.pack_forget()

        page = self.page(book, "Compressing")
        ttk.Label(page, text="From folders, take RAW photos from all cameras and:").pack(anchor="w")
        row = ttk.Frame(page)
        row.pack(fill="x", padx=16)
        for name, text in (("take_jpeg", "JPEG"), ("take_other", "PNG, TIFF, GIF, BMP and other pictures"), ("take_video", "Videos")):
            ttk.Checkbutton(row, text=text, variable=self.var(name), onvalue="1", offvalue="0").pack(side="left", padx=4)
        ttk.Label(page, style="Grey.TLabel", wraplength=style.WIDE, justify="left", text="JPEG gets 10 to 20% smaller, R3D 16 to 20%, ProRes 20% or more, ProRes RAW about a third, PNG and "
                  "HAP often half. Videos from phones and cameras (H.264, H.265) get 5 to 15% smaller, but take a long time.").pack(anchor="w", padx=20)
        self.check(page, "skip", "Skip files that are already done", "Off: they are reported as failed. Either way, existing files are never overwritten.")
        self.check(page, "copy_rest", "Also copy files that don't get smaller to the \"Save in\" folder", "They are copied unchanged, and every copy is compared with its original.")
        self.check(page, "repair", "Add repair data", "Small damage from a failing disk or a bad copy can then be repaired completely. It adds about 1.8% to the .fka file. Versions before 0.13 can't open these files.")
        self.check(page, "smallest_jpeg", "Smallest files for JPEG photos", "Another 5 to 7% smaller, but 10 times slower. Versions before 1.6 can't open them.")
        self.check(page, "smallest", "Smallest files for H.264 and H.265 videos", "Only 0.1 to 0.3% smaller, but 1.4 times slower. Off: versions before 1.4 can't open the videos.")
        self.check(page, "offer_free", f"When done, offer to move the originals to the {system.BIN}", "Every packed file is tested once more, and you are asked before anything is removed.")
        self.check(page, "free_archive", "Also offer this after making an archive", "The whole archive is restored and compared with your originals first, and then you are asked. You can also choose this for a single archive.")
        self.check(page, "remember", "Remember the \"Save in\" folder")
        self.check(page, "watch", "Open the prediction view when work starts", "Shows how the files are predicted. Takes a little processor time.")
        ttk.Label(page, style="Grey.TLabel", wraplength=style.WIDE, justify="left",
                  text="Every packed file is always unpacked again and compared with its original. This can't be turned off.").pack(anchor="w", pady=10)

        page = self.page(book, "Appearance")
        self.choice(page, "theme", "Colours", style.MODES)
        self.choice(page, "list_size", "Thumbnails in this program's list", LIST)

        page = self.page(book, "Other programs", WINDOWS)
        self.check(page, "explorer_drag", "Drag .fka files from Explorer into other programs",
                   "If you drop them onto Lightroom, for example, they are restored first, and the program receives the restored files. A small helper program runs in the background for this.")
        self.check(page, "startup", "Start this helper with Windows", "Off: it starts when you open Fotarka and runs until you sign out.")
        ttk.Label(page, text="Programs that receive restored files:").pack(anchor="w", pady=(8, 2))
        ttk.Entry(page, textvariable=self.var("drag_programs"), width=64).pack(anchor="w", padx=20)
        self.choice(page, "cache", "Restored files are kept", CACHES)
        row = ttk.Frame(page)
        row.pack(fill="x", padx=20)
        self.cache = ttk.Entry(row, textvariable=self.var("drag_out"), width=46)
        self.cache.access_name = "Folder for the cache"
        self.cache.pack(side="left", padx=(20, 6))
        style.path_field(self.cache, self.vars["drag_out"])
        self.cache_button = ttk.Button(row, text="Choose...", command=lambda: self.choose_folder("drag_out"))
        self.cache_button.pack(side="left")
        ttk.Label(page, style="Grey.TLabel", wraplength=style.WIDE, justify="left", text="They are restored only once and take up their full size on the disk. Lightroom and other programs keep using them there. If you delete them, "
                  "drag the packed files again. They are restored to the same place, and the program finds them.").pack(anchor="w", padx=20, pady=(4, 0))

        row = ttk.Frame(self, padding=(10, 0, 10, 10))
        row.pack(fill="x")
        ttk.Button(row, text="Cancel", command=self.destroy).pack(side="right")
        ttk.Button(row, text="Save", command=self.apply).pack(side="right", padx=6)
        self.vars["prepare"].set("1" if int(values["ahead"]) + int(values["behind"]) else "0")
        for name in ("viewer", "prepare", "folder", "cache"):
            style.follow(self, self.vars[name], lambda *_: self.refresh())
        self.refresh()
        style.near(self, root)
        self.grab_set()

    def var(self, name):
        return self.vars.setdefault(name, tk.StringVar(self, self.values.get(name, "0")))

    def page(self, book, title, here=True):
        """`here`: off for what this system doesn't have."""
        f = ttk.Frame(book, padding=12)
        if here:
            book.add(f, text=title)
        return f

    def check(self, page, name, text, note=""):
        ttk.Checkbutton(page, text=text, variable=self.var(name), onvalue="1", offvalue="0").pack(anchor="w", pady=(8, 0))
        if note:
            ttk.Label(page, text=note, style="Grey.TLabel", wraplength=style.WIDE, justify="left").pack(anchor="w", padx=20)

    def destroy(self):
        self.after_cancel(self.look)
        super().destroy()

    def show_card(self):
        try:
            found = self.found.get_nowait()
        except queue.Empty:
            self.look = self.after(100, self.show_card)
            return
        if len(found) < 2:
            self.card["text"] = f"Your card: {found[0][0]}" if found else "No suitable graphics card was found. The processor does the work, as without this option."
            return
        # Names of cards that are not there now stay chosen: a card in a box of its own comes and goes.
        names, chosen = [n for n, _ in found], [n for n in self.values["cards"].split(";") if n]
        self.away = [n for n in chosen if n not in names]
        if not set(chosen) & set(names):
            chosen = names[:1]
        self.card_row.pack(anchor="w", padx=20, after=self.card)
        for name, more in found:
            self.cards[name] = tk.StringVar(self, "1" if name in chosen else "0")
            ttk.Checkbutton(self.card_row, text=name + (f"  ({more})" if more else ""), variable=self.cards[name], onvalue="1", offvalue="0").pack(anchor="w")
        self.card["text"] = "Several cards can work at the same time. This helps most if they are about equally fast. A much slower card only gets the photos that the others have no time for."
        style.follow(self, self.vars["gpu"], lambda *_: self.refresh())
        self.refresh()

    def chosen_cards(self):
        """For the options. Nothing: the best one, also if there is a better one some day."""
        if not self.cards:
            return self.values["cards"]
        names = [n for n, v in self.cards.items() if v.get() == "1"]
        return "" if names == list(self.cards)[:1] and not self.away else ";".join(names + self.away)

    def choice(self, page, name, title, options):
        ttk.Label(page, text=title).pack(anchor="w", pady=(6, 2))
        for value, text in options.items():
            ttk.Radiobutton(page, text=text, value=value, variable=self.var(name)).pack(anchor="w", padx=20)

    def choose_folder(self, name):
        if d := filedialog.askdirectory(parent=self, initialdir=self.vars[name].get() or None):
            self.vars[name].set(os.path.normpath(d))

    def refresh(self):
        custom = "normal" if self.vars["viewer"].get() == "program" else "disabled"
        self.program.configure(state=custom)
        self.browse.configure(state=custom)
        for w in (self.cache, self.cache_button):
            w.configure(state="normal" if self.vars["cache"].get() == "folder" else "disabled")
        for w in self.card_row.winfo_children():
            w.configure(state="normal" if self.vars["gpu"].get() == "1" else "disabled")
        on = self.vars["prepare"].get() == "1" and self.vars["folder"].get() == "1"
        if on and self.vars["ahead"].get() == "0" and self.vars["behind"].get() == "0":
            self.vars["ahead"].set("1")
        for w in self.row.winfo_children():
            w.configure(state=("readonly" if isinstance(w, ttk.Spinbox) else "normal") if on else "disabled")

    def choose(self):
        if p := filedialog.askopenfilename(parent=self, filetypes=[("Programs", "*.exe")]):
            self.vars["program"].set(os.path.normpath(p))

    def clean_up(self):
        subprocess.run([self.opener, "--clean"], creationflags=HIDE)
        self.clean.configure(text="Deleted (photos that are open are kept)")

    def apply(self):
        new = {k: v.get() for k, v in self.vars.items()}
        if new["viewer"] == "program" and not os.path.isfile(new["program"]):
            messagebox.showwarning("Options", "Choose the program that should open the photos.", parent=self)
            return
        if not new["space_gb"].strip().isdigit() or not 1 <= int(new["space_gb"]) <= 1000:
            messagebox.showwarning("Options", "The temporary space must be a number from 1 to 1000.", parent=self)
            return
        if new["cache"] == "folder" and not os.path.isdir(new["drag_out"]):
            messagebox.showwarning("Options", "Choose the folder for restored files.", parent=self)
            return
        if new.pop("prepare") == "0":
            new["ahead"] = new["behind"] = "0"
        new["cards"] = self.chosen_cards()
        if self.cards and not any(v.get() == "1" for v in self.cards.values()):
            new["gpu"] = "0"  # none is chosen
        before = dict(self.values)
        self.values.update(new)
        try:
            save(self.values)
        except OSError as e:
            messagebox.showerror("Options", f"The options can't be saved: {e}", parent=self)
            return
        for text in tell_windows(before, self.values, self.opener):
            messagebox.showerror("Options", text, parent=self)
        self.destroy()
        self.changed()
