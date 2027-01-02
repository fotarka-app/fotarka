"""Several versions on one computer: which one Windows uses for .fka files and the right-click menu, and which one is the fka command."""
import ctypes, glob, os, re, subprocess, sys, tkinter as tk
from ctypes import wintypes as w
from tkinter import filedialog, messagebox, ttk
import options, style, system, tools
from system import HIDE, WINDOWS

UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
# Where Windows keeps the PATH: of this user, and of everybody. The tests use places of their own.
if WINDOWS:
    import winreg
    USER = (winreg.HKEY_CURRENT_USER, "Environment")
    MACHINE = (winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
_names = {}


def same(a, b):
    return os.path.normcase(os.path.normpath(a)) == os.path.normcase(os.path.normpath(b))


def is_copy(folder):
    """Is there a complete Fotarka in this folder?"""
    return all(os.path.isfile(os.path.join(folder, *f)) for f in (("Fotarka.exe",), ("_internal", "fka.exe"), ("_internal", "fotarka-open.exe")))


def name(folder):
    """What this copy calls itself: 1.2.2."""
    exe = os.path.join(folder, "_internal", "fka.exe")
    try:
        key = exe, os.path.getmtime(exe)
        if key not in _names:
            first = subprocess.run([exe], stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace", creationflags=HIDE, timeout=20).stdout[:200]
            _names[key] = m[1] if (m := re.match(r"Fotarka (\d+(\.\d+)+)", first)) else "unknown version"
        return _names[key]
    except (OSError, subprocess.SubprocessError):
        return "unknown version"


def order(folder):
    return [int(n) for n in re.findall(r"\d+", name(folder))]


def command_folder(folder):
    """The folder of a copy that goes in the PATH: the setup makes one with only fka.exe in it."""
    own = os.path.join(folder, "cli")
    return own if os.path.isfile(os.path.join(own, "fka.exe")) else folder


def home_of(entry):
    """The copy that an entry of the PATH belongs to, or nothing."""
    entry = os.path.expandvars(entry.strip().strip('"'))
    if not entry or not os.path.isfile(os.path.join(entry, "fka.exe")):
        return None
    return next((os.path.normpath(f) for f in (entry, os.path.dirname(os.path.normpath(entry))) if is_copy(f)), None)


# -- the PATH
def read_path(place):
    try:
        with winreg.OpenKey(*place) as k:
            return winreg.QueryValueEx(k, "Path")
    except FileNotFoundError:
        return "", winreg.REG_EXPAND_SZ


def changed_path(text, new=None):
    """This PATH without any Fotarka, and with the folder `new` at the end. All other entries stay exactly as they are."""
    kept = [e for e in text.split(";") if not home_of(e)]
    if new:
        while kept and not kept[-1].strip():
            kept.pop()
        kept.append(new)
    return ";".join(kept)


def write_path(place, new=None):
    old, kind = read_path(place)
    text = changed_path(old, new)
    if text == old:
        return
    if kind not in (winreg.REG_SZ, winreg.REG_EXPAND_SZ):
        raise OSError("The PATH in Windows is not a text value. It was not changed.")
    with winreg.OpenKey(*place, 0, winreg.KEY_SET_VALUE) as k:
        winreg.SetValueEx(k, "Path", 0, kind, text)
    ctypes.windll.user32.SendMessageTimeoutW(w.HWND(0xFFFF), 0x1A, w.WPARAM(0), ctypes.c_wchar_p("Environment"), 2, 2000, None)


def in_path():
    """The copy whose fka is found first: what is for everybody comes before what is for this user."""
    return next((h for place in (MACHINE, USER) for e in read_path(place)[0].split(";") if (h := home_of(e))), None)


def protected(folder):
    """Only administrators can change programs there, so everybody may use it."""
    return any(p and os.path.normcase(os.path.normpath(folder)).startswith(os.path.normcase(p) + os.sep) for p in map(os.environ.get, ("ProgramFiles", "ProgramW6432")))


def plan_path(folder):
    """What has to change: (administrator rights are needed, for everybody, for this user). `folder`: the chosen copy, or nothing."""
    machine = [h for e in read_path(MACHINE)[0].split(";") if (h := home_of(e))]
    if not machine:
        return False, None, folder
    if folder and protected(folder):
        return not all(same(h, folder) for h in machine), folder, None
    return True, None, folder


def as_administrator(folder):
    """Changes the PATH of everybody in a second process, after Windows asked. False if the answer was no."""
    class Info(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("mask", w.ULONG), ("window", w.HWND), ("verb", w.LPCWSTR), ("file", w.LPCWSTR), ("args", w.LPCWSTR), ("folder", w.LPCWSTR), ("show", ctypes.c_int), ("instance", w.HINSTANCE),
                    ("list", ctypes.c_void_p), ("class_", w.LPCWSTR), ("key", w.HKEY), ("hot", w.DWORD), ("icon", w.HANDLE), ("process", w.HANDLE)]
    import jobs
    exe, script = jobs.command()
    i = Info(size=ctypes.sizeof(Info), mask=0x40, verb="runas", file=exe, args=f'{script}--machine-path "{folder or "none"}"', show=0)
    if not ctypes.windll.shell32.ShellExecuteExW(ctypes.byref(i)):
        return False
    k, code = ctypes.WinDLL("kernel32"), w.DWORD(1)
    k.WaitForSingleObject(w.HANDLE(i.process), 60000)
    k.GetExitCodeProcess(w.HANDLE(i.process), ctypes.byref(code))
    k.CloseHandle(w.HANDLE(i.process))
    return code.value == 0


def machine_path(folder):
    """The second process. For everybody only a copy that nobody else can change."""
    if folder != "none" and not (is_copy(folder) and protected(folder)):
        return 1
    try:
        write_path(MACHINE, None if folder == "none" else command_folder(folder))
    except OSError:
        return 1
    return 0


def set_path(folder):
    """The fka command is this copy from now on, or none. Returns what went wrong, or nothing."""
    ask, everybody, user = plan_path(folder)
    try:
        if ask and not as_administrator(everybody):
            return "The fka command for all users was not changed, because that needs administrator rights."
        write_path(USER, command_folder(user) if user else None)
    except OSError as e:
        return f"Windows refused to change the PATH: {e}"
    return ""


# -- .fka files, thumbnails, the right-click menu and the helper for dragging
def in_windows():
    return os.path.dirname(os.path.dirname(o)) if (o := options.used_opener()) else None


def run(*args):
    return subprocess.run(args, creationflags=HIDE, stdin=subprocess.DEVNULL).returncode


def set_windows(folder, values):
    """Windows uses this copy from now on, or none. Returns what went wrong, or nothing."""
    before = options.used_opener()
    if not folder:
        return "Windows refused the change for .fka files." if before and run(before, "--unregister") else ""
    opener = os.path.join(folder, "_internal", "fotarka-open.exe")
    if not before and values["viewer"] == "off":  # nothing was set up: then all of it
        values.update(viewer="imageglass", thumbnails="1", menu="1")
    options.save(values)  # the program that is started now reads them
    if run(opener, "--register"):
        return "Windows refused the change for .fka files."
    if values["startup"] == "1" and run(options.dragger(opener), "--startup", "on"):
        return "Windows did not allow the helper for dragging to start by itself."
    options.drag_helper(values, opener)
    return ""


# -- the copies on this computer
def installed():
    """Folders that a setup made."""
    for root in (winreg.HKEY_LOCAL_MACHINE, winreg.HKEY_CURRENT_USER):
        try:
            with winreg.OpenKey(root, UNINSTALL) as all_:
                for n in range(winreg.QueryInfoKey(all_)[0]):
                    try:
                        with winreg.OpenKey(all_, winreg.EnumKey(all_, n)) as k:
                            if winreg.QueryValueEx(k, "DisplayName")[0].startswith("Fotarka"):
                                yield winreg.QueryValueEx(k, "InstallLocation")[0]
                    except OSError:
                        pass
        except OSError:
            pass


def copies(own, more=()):
    """All copies that can be found: this one, those in use, installed ones, and folders next to this one. The newest first."""
    found = [own, in_windows(), in_path(), *installed(), *glob.glob(os.path.join(glob.escape(os.path.dirname(own)), "Fotarka*", "")), *more]
    out = {os.path.normcase(os.path.normpath(f)): os.path.normpath(f) for f in found if f and is_copy(f)}
    return sorted(out.values(), key=lambda f: (order(f), f), reverse=True)


def own_folder(here):
    """The folder with Fotarka.exe. From the source code there is none."""
    return os.path.dirname(sys.executable) if getattr(sys, "frozen", False) else os.path.dirname(here)


class Versions(tools.Window):
    """Tools > Versions and Windows."""
    NONE = "None"

    def __init__(self, root, here, values, changed):
        super().__init__(root, "Versions and Windows", "760x340")
        self.own, self.values, self.changed, self.more = own_folder(here), values, changed, []
        ttk.Label(self.body, text="Which version does Windows use?", font=(style.FONT, system.points(13))).pack(anchor="w")
        self.note("You can keep several versions of Fotarka. They share their options and statistics, and all of them open the same .fka files.", pady=6)
        self.boxes = {}
        for key, title, text in (("windows", "Double-click, thumbnails and right-click menu:", "Also for dragging .fka files from Explorer into other programs."),
                                 ("path", "The fka command (PATH):", "For scripts and the command line. Close and reopen any open command windows to use it.")):
            ttk.Label(self.body, text=title).pack(anchor="w", pady=(10, 2))
            box = self.boxes[key] = ttk.Combobox(self.body, state="readonly", width=100)
            box.access_name = title
            box.pack(anchor="w", fill="x")
            self.note(text)
        self.plugin = ttk.Label(self.body, style="Grey.TLabel", wraplength=700, justify="left")
        self.plugin.pack(anchor="w", pady=(10, 0))
        r = self.row()
        ttk.Button(r, text="Cancel", command=self.destroy).pack(side="right")
        ttk.Button(r, text="Save", command=self.apply).pack(side="right", padx=6)
        ttk.Button(r, text="Another folder...", command=self.browse).pack(side="left")
        self.show()

    def text(self, folder):
        return f"{name(folder)}{' (this one)' if same(folder, self.own) else ''}   {folder}" if folder else self.NONE

    def show(self, keep=None):
        self.list = copies(self.own, self.more) + [None]
        self.now = {"windows": in_windows(), "path": in_path()}
        for key, box in self.boxes.items():
            box.configure(values=[self.text(f) for f in self.list])
            want = keep[key] if keep else self.now[key]
            box.current(next((k for k, f in enumerate(self.list) if f and want and same(f, want)), len(self.list) - 1))
        try:
            with open(os.path.join(tools.MODULES, tools.PLUGIN, "fotarka.txt"), encoding="utf-8") as f:
                home = os.path.dirname(f.read().strip())
            self.plugin.configure(text=f"The Lightroom plug-in uses {self.text(home) if is_copy(home) else 'a version that is no longer there'}. To change it, open Tools > Lightroom plug-in in the version you want to use.")
        except OSError:
            pass

    def chosen(self, key):
        return self.list[self.boxes[key].current()]

    def browse(self):
        d = filedialog.askdirectory(parent=self, title="The folder with Fotarka.exe")
        if d and not is_copy(d):
            messagebox.showinfo("Versions", "There is no complete Fotarka in this folder. Choose the folder with Fotarka.exe.", parent=self)
        elif d:
            self.more.append(os.path.normpath(d))
            self.show({k: self.chosen(k) for k in self.boxes})

    def apply(self):
        wrong = []
        for key, change in (("windows", lambda f: set_windows(f, self.values)), ("path", set_path)):
            new, old = self.chosen(key), self.now[key]
            if not (new is old or new and old and same(new, old)):
                wrong += filter(None, [change(new)])
        self.changed()
        if wrong:
            messagebox.showerror("Versions", "\n\n".join(wrong), parent=self)
            self.show()
        else:
            self.destroy()
