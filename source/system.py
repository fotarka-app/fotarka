"""What differs between Windows and Linux, in a few words that all windows use. linux.py does the rest for Linux."""
import os, subprocess

WINDOWS = os.name == "nt"
HIDE = subprocess.CREATE_NO_WINDOW if WINDOWS else 0  # no black window for the programs that are started
FKA = "fka.exe" if WINDOWS else "fka"
BIN = "Recycle Bin" if WINDOWS else "Trash"
FILES = "Explorer" if WINDOWS else "the file manager"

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
    from linux import FONT, MONO, connected, drive, icon, open_file, rename_new, show_file, wheel, zoom, zoomed
