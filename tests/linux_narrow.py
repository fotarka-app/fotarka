"""Part of test_linux_window.py: the main window on a screen of 1024 points."""
from common import *
import importlib.machinery, importlib.util, time, tkinter as tk
sys.path.insert(0, SOURCE)
import style

style.screen = lambda *a: (0, 0, 1024, 768)
spec = importlib.util.spec_from_loader("app", importlib.machinery.SourceFileLoader("app", os.path.join(SOURCE, "app.pyw")))
app_module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(app_module)
root = tk.Tk()
app = app_module.App(root)
root.geometry(f"{root.minsize()[0]}x600+0+0")
end = time.time() + .8
while time.time() < end:
    root.update()
    time.sleep(.01)
rows = {}
for b in (app.stop_button, app.pause_button, *app.buttons[:6]):
    x, y = b.winfo_rootx() - root.winfo_rootx(), b.winfo_rooty() - root.winfo_rooty()
    if b.winfo_viewable() and x >= 0 and x + b.winfo_width() <= root.winfo_width() and b.winfo_width() >= b.winfo_reqwidth():
        rows.setdefault(y, []).append(b["text"])
if os.environ.get("SHOW"):
    print(rows, root.geometry(), root.minsize())
    time.sleep(float(os.environ["SHOW"]))
print("good" if sorted(map(len, rows.values())) == [3, 5] and root.minsize()[0] <= 1024 else f"bad {rows} {root.geometry()} {root.minsize()}")
root.destroy()
