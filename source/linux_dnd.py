"""Drag and drop for Linux, as dnd.py does it for Windows. It needs the package tkdnd; without it, files are added with the buttons."""
import os, re, tkinter as tk

_known = {}
OUT = False  # dragging files out of the window is not possible yet


def there(window):
    """Is tkdnd installed?"""
    if "there" not in _known:
        try:
            _known["version"] = [int(n) for n in re.findall(r"\d+", str(window.tk.call("package", "require", "tkdnd")))]
            _known["there"] = True
        except tk.TclError:
            _known["there"] = False
    return _known["there"]


def right(path):
    """tkdnd 2.6 takes each byte of a name for a letter, so names with accents have to be put together again."""
    if not os.path.lexists(path):
        try:
            p = os.fsdecode(path.encode("latin-1"))
            return p if os.path.lexists(p) else path
        except UnicodeError:
            pass
    return path


def accept_files(window, on_drop):
    """Calls on_drop(paths) when files are dropped on this window."""
    if there(window):
        def dropped(data):
            on_drop([right(p) for p in window.tk.splitlist(data) if p])
            return "copy"
        command = window.register(dropped)

        def takes(path):
            window.tk.call("tkdnd::drop_target", "register", path, "DND_Files")
            window.tk.call("bind", path, "<<Drop:DND_Files>>", f"{command} %D")

        def inside(path):
            for w in window.tk.splitlist(window.tk.call("winfo", "children", path)):
                if str(window.tk.call("winfo", "toplevel", w)) == window._w:
                    takes(w), inside(w)
        takes(window._w)
        if _known["version"] < [2, 9]:  # Ubuntu 24.04 has 2.6, which only asks what is right under the mouse, and not the window around that
            inside(window._w)
            window.bind("<Map>", lambda e: takes(str(e.widget)) if str(e.widget) != window._w else None, add=True)  # and what is made later
    return True


def still_accept(window, on_drop, before):
    """Here a window keeps what was set up for it."""
    return before or accept_files(window, on_drop)


def held():
    """Files that are ready are dragged again: whether the button is still down isn't known here."""
    return False


def drag_files(window, paths, away=False, before=None):
    """Not possible yet: the files are restored with the buttons instead."""
    return False
