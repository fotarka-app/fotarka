"""Starts the finished Fotarka.app as a person would, and takes pictures: python3 mac_app.py Fotarka.app OUTPUT_FOLDER"""
import ctypes, os, subprocess, sys, time
from common import *
from unicodedata import normalize

app, to = map(os.path.abspath, sys.argv[1:3])
os.makedirs(to, exist_ok=True)
inside = os.path.join(app, "Contents", "MacOS", "Fotarka")
log = os.path.join(os.path.expanduser("~/Library/Application Support/Fotarka"), "errors.txt")
ours = lambda: subprocess.run(["pgrep", "-f", inside], capture_output=True, text=True).stdout.split()
script = lambda t: subprocess.run(["osascript", "-e", t], capture_output=True, text=True)
windows = lambda: script('tell application "System Events" to get name of windows of process "Fotarka"')


def shot(name, seconds=3):
    time.sleep(seconds)
    subprocess.run(["screencapture", "-x", os.path.join(to, name + ".png")])
    r = windows()
    print("picture", name, "| windows:", r.stdout.strip() or r.stderr.strip(), flush=True)
    return normalize("NFC", r.stdout)


photos = os.path.join(WORK, "Photos")
os.makedirs(photos)
for k in range(3):
    noisy(900, 600, 12, k).save(os.path.join(photos, f"Été {k + 1}.jpg"), quality=92)
fka("pack", photos), fka("archive", "-o", WORK, photos)
subprocess.run(["/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister", "-f", app])
start = time.time()
subprocess.run(["open", app], check=True)
while not windows().stdout.strip() and time.time() - start < 60:
    time.sleep(.2)
print(f"the first window after {time.time() - start:.1f} s")
a = shot("app 1 first start")
check("it starts, with the first setup", "Fotarka" in a and "First setup" in a, a)
script('tell application "Fotarka" to quit')
time.sleep(2)
for p in ours():
    os.kill(int(p), 15)
time.sleep(1)
subprocess.run(["open", os.path.join(photos, "Été 2.jpg.fka")])
a = shot("app 2 a packed photo was double-clicked", 7)
check("a double-click on a packed photo shows it, and only that", "Été 2.jpg.fka  (2 of 3)" in a and "Fotarka 1" not in a, a)
subprocess.run(["open", os.path.join(WORK, "Photos.fka")])
a = shot("app 3 then an archive", 5)
check("the next double-click opens in the same program", "Photos.fka" in a and len(ours()) == 1, (a, ours()))
subprocess.run(["open", "-a", app, os.path.join(photos, "Été 1.jpg"), os.path.join(photos, "Été 3.jpg")])
a = shot("app 4 photos dropped on the icon", 5)
check("photos that are dropped on the icon come into the list", "Fotarka 1" in a, a)
subprocess.run(["open", app])
time.sleep(1)
r = script('tell application "System Events" to tell process "Fotarka" to get name of menu bar items of menu bar 1')
print("menus:", r.stdout.strip() or r.stderr.strip())
check("its menus", all(t in r.stdout for t in ("File", "Tools", "Edit")) or "not allowed" in r.stderr, r.stdout + r.stderr)

# A photo on the desktop is dragged into the window with the mouse.
class Point(ctypes.Structure):
    _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double)]


cg = ctypes.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
cg.CGEventCreateMouseEvent.restype, cg.CGEventCreateMouseEvent.argtypes = ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]


def mouse(kind, x, y, pause=.03):
    cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, kind, Point(x, y), 0))
    time.sleep(pause)


desk = os.path.expanduser("~/Desktop/Plage été.jpg")
noisy(900, 600, 12, 7).save(desk, quality=92)
time.sleep(2)
r = script('tell application "Finder" to set desktop position of item "Plage été.jpg" of desktop to {100, 300}')
print("desktop:", r.stdout.strip(), r.stderr.strip())
script('tell application "System Events" to tell process "Fotarka" to set position of every window to {300, 40}')
subprocess.run(["open", app])
time.sleep(1)
shot("app 5 before dragging", 1)
mouse(5, 100, 300, .3), mouse(1, 100, 300, .4)
for k in range(41):
    mouse(6, 100 + 12 * k, 300 + 3 * k)
time.sleep(1)
subprocess.run(["screencapture", "-x", os.path.join(to, "app 6 while dragging.png")])
mouse(6, 585, 421, .3), mouse(2, 585, 421, 2)
shot("app 7 after dragging", 1)
os.unlink(desk)
r = script('tell application "Fotarka" to quit')
end = time.time() + 10
while ours() and time.time() < end:
    time.sleep(.3)
check("it quits when macOS asks", not ours(), (ours(), r.stderr))
check("no errors were written down", not os.path.exists(log), os.path.exists(log) and open(log, encoding="utf-8").read())
done()
