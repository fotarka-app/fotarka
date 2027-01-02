"""Pictures of the windows on a Mac: python3 mac_look.py OUTPUT_FOLDER. All photos in them are made here."""
import os, sys, traceback
from window import *
import backup, first, folders, mac, mac_dnd, search, system

to = os.path.abspath(sys.argv[1])
os.makedirs(to, exist_ok=True)
print("Python", sys.version.split()[0], "Tk", root.tk.call("info", "patchlevel"), "macOS", mac.platform.mac_ver()[0], "screens", mac.screens(), "dark", mac.dark())
W = lambda *n: os.path.join(WORK, *n)


def rest(seconds=.7):
    end = time.time() + seconds
    while time.time() < end:
        root.update()
        time.sleep(.01)


def shot(name):
    root.lift()
    for w in root.winfo_children():
        if isinstance(w, tk.Toplevel) and w.winfo_viewable():
            w.lift()
    rest()
    subprocess.run(["screencapture", "-x", os.path.join(to, name + ".png")])
    print("picture", name, flush=True)


def part(name, do):
    """One window, and the next one all the same if this goes wrong."""
    try:
        w = do()
        rest()
        shot(name)
        if isinstance(w, tk.Toplevel):
            w.destroy()
    except Exception:
        print("FAIL  ", name)
        traceback.print_exc()
    for w in root.winfo_children():
        if isinstance(w, tk.Toplevel):
            w.destroy()
    rest(.2)


photos = W("Holiday")
os.makedirs(photos)
for k in range(6):
    noisy(1200, 800, 12, k).save(os.path.join(photos, f"DSC0{k + 1201}.jpg"), quality=92)
camera(os.path.join(photos, "DSC01210.ARW"), 1200, 800)
noisy(900, 600, 8).save(os.path.join(photos, "Drawing.tif"))


def colours(mode):
    app.set["theme"] = mode
    app.options_changed()


colours("light")
root.deiconify()
part("1 empty", lambda: None)
app.add([photos])
wait(lambda: len(app.items) >= 8, 20)
press("Compress"), wait()
part("2 packed", lambda: None)
part("3 options", lambda: app.show_options())
part("4 statistics", lambda: tools.Statistics(root))
part("5 archive", lambda: folders.Make(root, EXE, app.set, photos))
fka("archive", "-o", W("arch"), photos)
part("6 contents", lambda: folders.Contents(root, EXE, app.set, W("arch", "Holiday.fka")))
part("7 backup", lambda: backup.Backups(root, EXE))
part("8 viewer", lambda: app_module.Viewer(root, [os.path.join(photos, "DSC01201.jpg.fka")], os.path.join(photos, "DSC01201.jpg.fka")))
colours("dark")
part("9 dark", lambda: None)
part("10 dark options", lambda: app.show_options())
part("11 first setup", lambda: app.first_setup())
done()
