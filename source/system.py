"""What differs between Windows, Linux and macOS, in a few words that all windows use. linux.py and mac.py do the rest for the last two."""
import os, subprocess, sys
from unicodedata import normalize

WINDOWS, MAC = os.name == "nt", sys.platform == "darwin"
NAME = "Windows" if WINDOWS else "macOS" if MAC else "Linux"
HIDE = subprocess.CREATE_NO_WINDOW if WINDOWS else 0  # no black window for the programs that are started
FKA = "fka.exe" if WINDOWS else "fka"
BIN = "Recycle Bin" if WINDOWS else "Trash"
FILES = "Explorer" if WINDOWS else "the Finder" if MAC else "the file manager"
SHOW = "Show in Explorer" if WINDOWS else "Show in Finder" if MAC else "Show in folder"
CTRL, ALL = ("Command", "\u2318A") if MAC else ("Control", "Ctrl+A")

if WINDOWS:
    FONT, MONO = "Segoe UI", "Consolas"

    def drive(path):
        """The drive or server that a path is on."""
        return os.path.splitdrive(path)[0]

    def connected(drive):
        return os.path.isdir(drive + "\\")

    def open_file(path):
        os.startfile(path)

    def show_file(path):
        subprocess.Popen(f'explorer.exe /select,"{os.path.abspath(path)}"')

    def rename_new(old, new):
        os.rename(old, new)  # Windows refuses when the name is taken

    def icon(root, here):
        root.iconbitmap(default=os.path.join(here, "app.ico"))

    def zoomed(window):
        return window.state() == "zoomed"

    def zoom(window):
        window.state("zoomed")

    def wheel(widget, do):
        """Calls do(steps) when the mouse wheel turns; down is more than 0."""
        widget.bind("<MouseWheel>", lambda e: do(-e.delta // 120), add=True)
else:
    if MAC:
        import mac as desktop
    else:
        import linux as desktop
    FONT, MONO = desktop.FONT, desktop.MONO
    connected, drive, icon, open_file, rename_new, show_file, wheel, zoom, zoomed = (getattr(desktop, n) for n in ("connected", "drive", "icon", "open_file", "rename_new", "show_file", "wheel", "zoom", "zoomed"))


def same(path):
    """Two names of the same file are the same text then. Windows sees no difference between capitals and small letters. macOS writes \u00e9 as one letter or as an e with an accent, depending on the disk."""
    return normalize("NFC", path) if MAC else os.path.normcase(path)


def loose(path):
    """The same, also when a Mac disk sees no difference between capitals and small letters. Most don't: whoever uses this has to look at the files too."""
    return same(path).lower() if MAC else same(path)


def points(n):
    """The size of letters, for a size on Windows."""
    return round(n * desktop.LETTERS) if MAC else n
