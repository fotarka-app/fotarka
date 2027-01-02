"""Drag and drop for Linux, as dnd.py does it for Windows. It needs the package tkdnd; without it, files are added with the buttons."""
import tkinter as tk

_known = {}
OUT = False  # dragging files out of the window is not possible yet


def there(window):
    """Is tkdnd installed?"""
    if "there" not in _known:
        try:
            window.tk.call("package", "require", "tkdnd")
            _known["there"] = True
        except tk.TclError:
            _known["there"] = False
    return _known["there"]


def accept_files(window, on_drop):
    """Calls on_drop(paths) when files are dropped on this window."""
    if there(window):
        def dropped(data):
            on_drop([p for p in window.tk.splitlist(data) if p])
            return "copy"
        command = window.register(dropped)
        window.tk.call("tkdnd::drop_target", "register", window._w, "DND_Files")
        window.tk.call("bind", window._w, "<<Drop:DND_Files>>", f"{command} %D")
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
