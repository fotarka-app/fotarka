"""Drag and drop from and to other programs, using only the Windows API."""
import ctypes, os
from ctypes import wintypes as w

WM_DROPFILES, WM_COPYDATA, WM_COPYGLOBALDATA, WM_NCDESTROY = 0x233, 0x4A, 0x49, 0x82
user, shell = ctypes.WinDLL("user32"), ctypes.WinDLL("shell32")
WNDPROC = ctypes.WINFUNCTYPE(ctypes.c_ssize_t, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
user.SetWindowLongPtrW.argtypes = [w.HWND, ctypes.c_int, ctypes.c_void_p]
user.SetWindowLongPtrW.restype = ctypes.c_void_p
user.CallWindowProcW.argtypes = [ctypes.c_void_p, w.HWND, w.UINT, w.WPARAM, w.LPARAM]
user.CallWindowProcW.restype = ctypes.c_ssize_t
user.ChangeWindowMessageFilterEx.argtypes = [w.HWND, w.UINT, w.DWORD, ctypes.c_void_p]
shell.DragAcceptFiles.argtypes = [w.HWND, w.BOOL]
shell.DragQueryFileW.argtypes = [ctypes.c_void_p, w.UINT, w.LPWSTR, w.UINT]
shell.DragQueryFileW.restype = w.UINT
shell.DragFinish.argtypes = [ctypes.c_void_p]
OUT = True
_alive = []  # Windows keeps calling these, so they must never be garbage collected


def accept_files(window, on_drop):
    """Calls on_drop(paths) when files are dropped. It runs inside a Windows callback: it must
    only store the paths (e.g. queue.put), never touch Tk."""
    window.update_idletasks()
    hwnd = int(window.wm_frame(), 16)
    old = None

    def proc(h, msg, wp, lp):
        if msg == WM_DROPFILES:
            try:
                paths = []
                for i in range(shell.DragQueryFileW(wp, 0xFFFFFFFF, None, 0)):
                    n = shell.DragQueryFileW(wp, i, None, 0) + 1
                    buf = ctypes.create_unicode_buffer(n)
                    shell.DragQueryFileW(wp, i, buf, n)
                    paths.append(buf.value)
                on_drop(paths)
            finally:
                shell.DragFinish(wp)
            return 0
        if msg == WM_NCDESTROY:
            user.SetWindowLongPtrW(h, -4, old)
        return user.CallWindowProcW(old, h, msg, wp, lp)
    callback = WNDPROC(proc)
    _alive.append(callback)
    # Lets Explorer drop files even when this program runs as administrator.
    for msg in (WM_DROPFILES, WM_COPYDATA, WM_COPYGLOBALDATA):
        user.ChangeWindowMessageFilterEx(hwnd, msg, 1, None)
    shell.DragAcceptFiles(hwnd, True)
    old = user.SetWindowLongPtrW(hwnd, -4, ctypes.cast(callback, ctypes.c_void_p))
    return hwnd


def still_accept(window, on_drop, before):
    """Tk gives a window a new handle when it is shown again or gets another place: files must be accepted there too. Returns the handle now."""
    now = int(window.wm_frame(), 16)
    return now if now == before else accept_files(window, on_drop)


# -- dragging files out of the window
ole = ctypes.WinDLL("ole32")
ole.OleInitialize.argtypes = [ctypes.c_void_p]
ole.CoTaskMemFree.argtypes = [ctypes.c_void_p]
shell.ILCreateFromPathW.argtypes, shell.ILCreateFromPathW.restype = [w.LPCWSTR], ctypes.c_void_p
shell.SHCreateShellItemArrayFromIDLists.argtypes = [w.UINT, ctypes.c_void_p, ctypes.c_void_p]
shell.SHDoDragDrop.argtypes = [w.HWND, ctypes.c_void_p, ctypes.c_void_p, w.DWORD, ctypes.c_void_p]
user.GetAsyncKeyState.argtypes, user.GetAsyncKeyState.restype = [ctypes.c_int], ctypes.c_short
user.GetSystemMetrics.argtypes = [ctypes.c_int]


def _guid(text):
    g = (ctypes.c_byte * 16)()
    ole.CLSIDFromString(ctypes.c_wchar_p(text), g)
    return g


def _call(thing, index, *args):
    """Calls a method of a COM object by its place in the table."""
    table = ctypes.cast(thing, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
    kinds = [ctypes.c_void_p] * (len(args) + 1)
    return ctypes.WINFUNCTYPE(ctypes.c_long, *kinds)(table[index])(thing, *args)


def held():
    """Is the main mouse button down, wherever the mouse is?"""
    return user.GetAsyncKeyState(2 if user.GetSystemMetrics(23) else 1) < 0


class Source:
    """The side of a drag that gives the files. `before()` is called when the mouse button is let go over a place that takes them, and only
    after it the other program hears of the drop: so the files may be made then. If it returns False, nothing is dropped."""
    DROP, CANCEL, CURSORS, NO_INTERFACE = 0x40100, 0x40101, 0x40102, -2147467262

    def __init__(self, before):
        self.before, self.effect, self.answer, self.making = before, 0, None, False
        self.kinds = [_guid(g).__class__.from_buffer_copy(_guid(g)) for g in ("{00000000-0000-0000-C000-000000000046}", "{00000121-0000-0000-C000-000000000046}")]
        P, F = ctypes.c_void_p, ctypes.WINFUNCTYPE
        calls = (F(ctypes.c_long, P, P, P)(self.query), F(ctypes.c_ulong, P)(lambda this: 2), F(ctypes.c_ulong, P)(lambda this: 1),
                 F(ctypes.c_long, P, w.BOOL, w.DWORD)(self.go_on), F(ctypes.c_long, P, w.DWORD)(self.feedback))
        self.table = (P * 5)(*(ctypes.cast(c, P).value for c in calls))
        self.thing = P(ctypes.addressof(self.table))
        self.keep = calls
        self.it = ctypes.c_void_p(ctypes.addressof(self.thing))

    def query(self, this, kind, out):
        good = ctypes.string_at(kind, 16) in [bytes(k) for k in self.kinds]
        ctypes.cast(out, ctypes.POINTER(ctypes.c_void_p))[0] = this if good else None
        return 0 if good else self.NO_INTERFACE

    def go_on(self, this, escape, keys):
        if self.making:  # asked again meanwhile: wait
            return 0
        if self.answer is not None:
            return self.answer
        if escape or keys & 2:
            return self.CANCEL
        if keys & 1:
            return 0
        self.answer, self.making = self.CANCEL, True
        try:
            if self.effect and self.before():
                self.answer = self.DROP
        except Exception:
            pass
        self.making = False
        return self.answer

    def feedback(self, this, effect):
        self.effect = effect
        return self.CURSORS


def data_of(paths):
    """These files as Explorer hands them over. Give it back with _call(it, 2)."""
    lists = [shell.ILCreateFromPathW(p) for p in paths]
    array, data = ctypes.c_void_p(), ctypes.c_void_p()
    try:
        if all(lists) and shell.SHCreateShellItemArrayFromIDLists(len(lists), (ctypes.c_void_p * len(lists))(*lists), ctypes.byref(array)) >= 0:
            _call(array, 3, None, _guid("{B8C0BD9F-ED24-455C-83E6-D5390C4FE8C4}"), _guid("{0000010E-0000-0000-C000-000000000046}"), ctypes.cast(ctypes.byref(data), ctypes.c_void_p))
        return data
    finally:
        if array:
            _call(array, 2)
        for l in lists:
            ole.CoTaskMemFree(l)


def drag_files(window, paths, away=False, before=None):
    """Drags existing files to any program, like Explorer does. Call it while the mouse button is down.
    Returns when they are dropped: True if a program took them.
    `away`: these are copies that nobody else needs. Explorer moves them then, so that they don't stay behind.
    `before`: makes the files when the mouse button is let go; until then something with these names is enough."""
    ole.OleInitialize(None)
    data, effect = data_of(paths), w.DWORD(0)
    if not data:
        return False
    source = Source(before) if before else None
    try:
        user.ReleaseCapture()
        # Only copying, if the files must stay where they are.
        done = shell.SHDoDragDrop(int(window.wm_frame(), 16), data, source and source.it, 3 if away else 1, ctypes.byref(effect)) == 0x40100
        return done and (effect.value != 0 or away and not all(map(os.path.exists, paths)))  # Explorer says nothing about what it moved
    finally:
        _call(data, 2)
