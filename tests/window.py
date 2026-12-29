"""Opens the window for the tests, which drive it from inside."""
from common import *
import importlib.machinery, importlib.util, time, tkinter as tk

sys.path.insert(0, SOURCE)
loader = importlib.machinery.SourceFileLoader("app", os.path.join(SOURCE, "app.pyw"))
app_module = importlib.util.module_from_spec(importlib.util.spec_from_loader("app", loader))
loader.exec_module(app_module)
import options, style, tools
app_module.HERE, app_module.EXE, app_module.OPENER, app_module.DRAGGER = SOURCE, EXE, os.path.join(BIN, "fotarka-open.exe"), os.path.join(BIN, "fotarka-drag.exe")
options.drag_helper = lambda *a: None  # the helper of the installed program is left alone

asked, offered, moved = [], [], []  # questions and messages, the buttons of some, and what would have gone to the Recycle Bin
ANSWER = {"value": False}
for m in (app_module.messagebox, tools.messagebox):
    m.askyesno = lambda title, text, **k: (asked.append(text), ANSWER["value"])[1]
    m.showinfo = m.showerror = lambda title, text, **k: asked.append(text)
CHOICE = {"value": None}  # the number of the button in questions with their own buttons; None: Cancel
style.ask = lambda parent, title, text, choices: (asked.append(text), offered.append(choices), CHOICE["value"])[2]
tools.recycle = lambda paths, window=0: (moved.extend(paths), list(paths))[1]

root = tk.Tk()
app = app_module.App(root)
seen = []  # every line of the engine
handle = app.handle
app.handle = lambda e: (seen.append(e), handle(e))[1]


def wait(test=lambda: not app.proc, most=90):
    end = time.time() + most
    while time.time() < end and not test():
        root.update()
        time.sleep(.01)
    for _ in range(15):  # what follows on finished work
        root.update()
        time.sleep(.01)
    return test()


def button(word):
    return next(b for b in app.buttons if b["text"].startswith(word))


def press(word):
    seen.clear(), asked.clear()
    button(word).invoke()


def state(path):
    return app.tree.set(app.items[path][0], "state")


def worked():
    return {e[1] for e in seen if e[0] in ("ok", "keep", "skip", "fail", "mend")}
