"""The window that receives files from a phone."""
from window import *
import phone, receive
from phone_client import Phone, sha
from PIL import ImageGrab

WHEN = time.time() - 86400
for m in (receive.messagebox,):
    m.askyesno = lambda title, text, **k: (asked.append(text), ANSWER["value"])[1]
os.environ["FOTARKA_LISTEN"] = "127.0.0.1"  # only this computer: Windows doesn't ask anything then
there = os.path.join(WORK, "From my phone")
receive.first_folder = lambda: there
app.hub.values["folder"] = there
hub, got = app.hub, {}


def phoned(do):
    """A phone that works at the same time as the window."""
    box = []
    import threading
    threading.Thread(target=lambda: box.append(do()), daemon=True).start()
    wait(lambda: box, 60)
    return box[0]


check("nothing listens before the window is opened", hub.server is None)
hub.show()
w = hub.window
wait(lambda: w.code)
check("without a device it begins with the code", w.code.startswith("fotarka://pair") and w.pairing.winfo_ismapped() and w.picture.width() > 150, w.code)
check("and says so", "pair" in w.status["text"] and str(w.hide["state"]) == "disabled", w.status["text"])
if os.name == "nt":
    nets = phone.networks()
    check("it can ask Windows about the networks and the firewall", all(isinstance(n, str) and isinstance(p, bool) for n, p in nets) and phone.blocked(r"C:\no such program.exe") is False, nets)
real = phone.obstacles
for said, words in (("blocked", ""), "firewall"), (("public", "Home"), 'network "Home" as public'):
    phone.obstacles = lambda program, said=said: said
    w.ask_windows()
    check(f"what keeps a phone out is explained: {said[0]}", wait(lambda: w.wall.winfo_ismapped() and words in w.wall_text["text"], 10), w.wall_text["text"])
phone.obstacles = lambda program: None
w.ask_windows()
check("and it goes away when it is solved", wait(lambda: not w.wall.winfo_ismapped(), 10))
p = phoned(lambda: Phone(w.code, name="My iPhone"))
wait(lambda: not w.code)
check("a paired device closes the code and is in the list", p.hi["ok"] and not w.pairing.winfo_ismapped() and "My iPhone" in w.device.get(), (p.hi, w.device.get()))
check("the folder was made", os.path.isdir(there))
if os.environ.get("SHOT"):
    w.pair(), wait(lambda: False, .5)
    ImageGrab.grab((w.winfo_rootx(), w.winfo_rooty(), w.winfo_rootx() + w.winfo_width(), w.winfo_rooty() + w.winfo_height())).save(os.environ["SHOT"] + "-pair.png")
    w.unpair()
photos = os.path.join(WORK, "made")
os.makedirs(photos)
pictures(photos)
files = [os.path.join(photos, f) for f in sorted(os.listdir(photos)) if os.path.isfile(os.path.join(photos, f))]
r = phoned(lambda: [p.give(open(f, "rb").read(), os.path.basename(f), date=WHEN) for f in files])
check("files arrive", all(x["ok"] for x in r), r)
wait(lambda: not hub.busy() and len(hub.files) == len(files) and len(w.tree.get_children()) == len(files))
rows = [w.tree.item(k) for k in w.tree.get_children()]
check("and are in the list, as safe", len(rows) == len(files) and all("safe" in str(x["values"][3]) for x in rows), rows)
check("those that could be packed say how small they are now", any("now" in str(x["values"][3]) and x["text"].endswith(".fka") for x in rows), rows)
check("what was received is counted", f"{len(files)} file(s) received" in w.more["text"] and "saved" in w.more["text"], w.more["text"])
if os.environ.get("SHOT"):
    wait(lambda: False, .5)
    ImageGrab.grab((w.winfo_rootx(), w.winfo_rooty(), w.winfo_rootx() + w.winfo_width(), w.winfo_rooty() + w.winfo_height())).save(os.environ["SHOT"] + "-list.png")
r = phoned(lambda: p.give(open(files[0], "rb").read(), os.path.basename(files[0]), date=WHEN))
wait(lambda: len(w.tree.get_children()) == len(files) + 1)
check("one that is here already says so", r.get("have") and "already" in str(w.tree.item(w.tree.get_children()[0])["values"][3]), r)
new = os.urandom(3000) * 90
phoned(lambda: [p.give(new, "twice.bin", date=WHEN) for _ in range(2)])
wait(lambda: not hub.busy() and sum("twice" in w.tree.item(k)["text"] for k in w.tree.get_children()) == 2, 30)
wait(lambda: False, .5)
twice = [w.tree.item(k) for k in w.tree.get_children() if "twice" in w.tree.item(k)["text"]]
check("sent twice and then packed: both lines say what is there now", [x["text"] for x in twice] == ["twice.bin.fka"] * 2 and "already" in str(twice[0]["values"][3]) and "now" in str(twice[1]["values"][3]), twice)
w.keep.set("plain"), w.sort.set("All in one folder")
phoned(lambda: p.give(b"just some bytes", "note.txt", date=WHEN))
check("the choices count from then on", open(os.path.join(there, "My iPhone", "note.txt"), "rb").read() == b"just some bytes" and phone.settings()[0]["keep"] == "plain")
other = os.path.join(WORK, "elsewhere")
os.makedirs(other)
open(os.path.join(other, "x.bin"), "wb").write(b"elsewhere")
receive.filedialog.askdirectory = lambda **k: other
w.add_also()
wait(lambda: hub.server.index.ready.is_set())
check("files in another folder don't have to come again", phoned(lambda: p.ask(do="have", files=[dict(size=9, sha=sha(b"elsewhere"))]))["have"] == [True] and "elsewhere" in w.also["text"], w.also["text"])
w.choose()
phoned(lambda: p.give(b"to the other folder", "y.txt", date=WHEN))
check("another folder can be chosen", os.path.exists(os.path.join(other, "My iPhone", "y.txt")) and phone.settings()[0]["folder"] == other)
x = phoned(lambda: p.begin(b"z" * 1000, "z.txt"))
ANSWER["value"] = False
asked.clear(), w.destroy()
check("closing while something arrives asks first", len(asked) == 1 and "still arriving" in asked[0] and w.winfo_exists() and hub.server, asked)
asked.clear(), app.close()
check("so does closing the program", len(asked) == 1 and root.winfo_exists(), asked)
phoned(lambda: p.ask(do="drop", id=x["id"]))
w.always.set("1"), w.destroy(), wait(lambda: False, .3)
check("it can go on without its window", hub.server and not hub.window and phoned(lambda: p.give(b"later", "later.txt", date=WHEN))["ok"])
hub.show()
w = hub.window
check("the window shows it when it is opened again", w.tree.item(w.tree.get_children()[0])["text"] == "later.txt" and not w.code)
ANSWER["value"] = True
w.remove()
check("a removed device is cut off", wait(lambda: p.waiting is None, 10) and w.device.get() == "none yet" and not phone.settings()[1])
w.always.set("0"), w.destroy()
check("closed, nothing listens any more", hub.server is None and hub.timer is None)
done()
