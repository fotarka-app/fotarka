"""The small windows after a right-click in Explorer: the large one stays hidden."""
from window import *
import folders, small
from PIL import ImageGrab

root.destroy()
folders.messagebox.askyesno = app_module.messagebox.askyesno
made, begin, idle = [], app_module.begin, lambda: not (app.proc or app.adding or app.finding or app.following) and app.small and app.small.finished


class Known(app_module.App):
    def __init__(self, *a):
        super().__init__(*a)
        made.append(self)


app_module.App, tk.Misc.mainloop = Known, lambda self, n=0: None
app_module.first.needed = lambda: False


def start(mode, *paths):
    """As the menu of Explorer does it."""
    global app, root
    lst = os.path.join(WORK, "list.txt")
    with open(lst, "w", encoding="utf-8") as f:
        f.writelines(p + "\n" for p in paths)
    asked.clear()
    begin(["--do", mode, "--list", lst] if mode != "open" else ["--open", *paths])
    app = made[-1]
    root = app.root


def alive():
    try:
        return bool(root.winfo_exists())
    except tk.TclError:
        return False


def until(test, most=90):
    end = time.time() + most
    while time.time() < end and alive() and not test():
        root.update()
        time.sleep(.01)
    return alive() and test()


def picture(w, name):
    if os.environ.get("SHOW"):
        w.lift(), w.update()
        time.sleep(.3)
        w.update()
        ImageGrab.grab(window=int(w.wm_frame(), 16)).save(os.path.join(os.environ["SHOW"], name + ".png"))


tops = lambda: [w for w in root.winfo_children() if isinstance(w, tk.Toplevel) and w.winfo_viewable()]
src = os.path.join(WORK, "Holiday")
pictures(src)
large = os.path.join(src, "large.mov")
video(large, *PRORES, noise=8, seconds=6)
start("pack", src)
until(lambda: app.proc)
check("only the small window is there", root.state() == "withdrawn" and tops() == [app.small], tops())
until(lambda: app.small.facts.values["Size left so far"].get() not in ("", "...") and app.small.facts.values["Time left"].get() not in ("", "..."), 30)
f = {k: v.get() for k, v in app.small.facts.values.items()}
check("the ratio so far, and the size when it is done", "%" in f["Size left so far"] and "->" in f["Size left so far"] and f["Expected size"].startswith("about"), f)
check("its title says how far it is", "% Compressing" in app.small.title(), app.small.title())
picture(app.small, "small_work")
until(lambda: app.active)
app.small.pause_button.invoke()
until(lambda: False, .4)
check("pause", app.paused and app.small.pause_button["text"] == "Continue" and "Paused" in app.small.name.get(), app.small.name.get())
app.small.pause_button.invoke()
until(idle)
picture(app.small, "small_done")
check("the result is said", "Done in" in app.small.text.get() and "smaller" in app.small.text.get() and os.path.exists(large + ".fka"), app.small.text.get())
check("the sums at the end are those of the files", app.so_far()[0] == app.so_far()[2] and app.so_far()[1] >= app.after, (app.so_far(), app.after))
app.small.close_button.invoke()
check("Close ends the program", not alive())

start("check", large + ".fka")
until(idle)
check("checking: no size", "1 OK" in app.small.text.get(), app.small.text.get())
app.small.list_button.invoke()
until(lambda: False, .5)
check("the list can be shown", root.state() != "withdrawn" and not app.small and not tops() and len(app.items) == 1, root.state())
check("files can be dropped on it", app.hwnd == int(root.wm_frame(), 16), app.hwnd)
app.close()

start("pack", large)
check("again: done already", until(idle) and "1 already done" in app.small.text.get(), app.small.text.get())
app.small.after_done.set("1"), app.small.keep()
app.close()
os.unlink(large + ".fka")
start("pack", large)
until(lambda: False, 60)
check("it closes by itself if that is wanted", not alive() and os.path.exists(large + ".fka"))
with open(large + ".fka", "r+b") as f:
    f.seek(5000)
    f.write(b"damaged" * 9)
ANSWER["value"] = False
start("check", large + ".fka")
until(idle)
until(lambda: False, 1)
check("but not when something is wrong", alive() and "1 failed" in app.small.text.get() and "large.mov.fka" in app.small.text.get() and "check the result" in app.small.title() and any("repaired" in a for a in asked), (app.small.text.get(), asked))
picture(app.small, "small_bad")
app.small.after_done.set("0"), app.small.keep()
app.close()
ANSWER["value"] = True
start("check", large + ".fka")
until(lambda: idle() and app.mode == "repair")
check("repairing follows in the same window", "1 OK" in app.small.text.get() and tops() == [app.small], app.small.text.get())
app.close()

empty = os.path.join(WORK, "papers")
os.makedirs(empty)
with open(os.path.join(empty, "a.txt"), "w") as f:
    f.write("text")
start("pack", empty)
until(idle)
check("nothing to compress: said there", "no photos or videos" in app.small.text.get() and app.small.name.get().startswith("Nothing"), app.small.text.get())
app.close()

two = os.path.join(WORK, "Film.dra")
shutil.copytree(src, two)
start("archive", src, two)
until(lambda: False, .3)
w = tops()
check("folders: one small window each, not on the same place", root.state() == "withdrawn" and [type(x) for x in w] == [folders.Make] * 2 and w[0].winfo_rooty() != w[1].winfo_rooty(), w)
CHOICE["value"] = 1  # its .fka files stay as they are
w[0].start()
until(lambda: "->" in w[0].facts.values["Size left so far"].get(), 40)
check("the ratio of an archive", "%" in w[0].facts.values["Size left so far"].get() and "%" in w[0].title(), w[0].facts.values["Size left so far"].get())
picture(w[0], "small_archive")
w[1].close()
check("the other one goes on", until(lambda: not w[0].busy) and "Done, and checked" in w[0].status.get(), w[0].status.get() if alive() else "gone")
a, b = os.path.getsize(src + ".fka"), w[0].facts.values["Size left so far"].get()
picture(w[0], "small_archived")
w[0].close()
until(lambda: False, 2)
check("closing the last one ends the program", not alive())

start("open", src + ".fka")
until(lambda: tops() and not tops()[0].busy)
check("an opened archive: only its own window", root.state() == "withdrawn" and [type(x) for x in tops()] == [folders.Contents] and len(tops()[0].rows) > 5, tops())
tops()[0].close()
until(lambda: False, 2)
check("and that ends too", not alive())

CHOICE["value"] = 0
start("pack", two)
until(lambda: any(isinstance(x, folders.Make) for x in tops()), 10)
until(lambda: False, .6)
check("Compress on a .dra: the window for one archive instead", [type(x) for x in tops()] == [folders.Make] and tops()[0].folder.get() == two, tops())
app.root.destroy()
done()
