"""Drag and drop for macOS, as dnd.py does it for Windows."""
import tkinter as tk
import mac

OUT = False  # dragging files out of the window is not possible yet
_wanted = {}  # what is called for a window
_looking = []


def there(window):
    return True


def _look(window):
    while mac.arrived:
        w, paths = mac.arrived.pop(0)
        try:
            if w.winfo_exists() and str(w) in _wanted:
                w.focus_force()
                _wanted[str(w)](paths)
        except tk.TclError:
            pass  # it was closed meanwhile
    window.after(100, lambda: _look(window))


def accept_files(window, on_drop):
    """Calls on_drop(paths) when files are dropped on this window."""
    top = window.winfo_toplevel()
    _wanted[str(top)] = on_drop

    def begin(e=None):
        """macOS knows a window only once it was shown."""
        if (e is None or e.widget is top) and not getattr(top, "takes_files", False):
            top.takes_files = mac.accept(top)

    def leave(e):
        if e.widget is top:
            _wanted.pop(str(top), None)
            for view in [v for v, w in mac.targets.items() if w is top]:
                del mac.targets[view]
    if top.winfo_viewable():
        begin()
    top.bind("<Map>", lambda e: top.after_idle(begin), add=True)
    top.bind("<Destroy>", leave, add=True)
    if not _looking:
        root = window._root()
        _looking.append(root)
        root.after(100, lambda: _look(root))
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
