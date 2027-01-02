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

# -- favourites, and the folders that were used before
def menu():
    w.fill_known()
    return [w.known.entrycget(k, "label") if w.known.type(k) == "command" else "-" for k in range(w.known.index("end") + 1)]


def click(text):
    w.known.invoke(next(k for k, l in enumerate(menu()) if text in l))


m = menu()
check("the folder before is in the menu", "Add this folder" in m[0] and "    " + there in m and "Recent" in m and "Favourites" not in m, m)
click("Add this folder")
click("    " + there)
check("one click goes back to it", w.folder.get() == there == hub.values["folder"] and phone.settings()[0]["folder"] == there, w.folder.get())
m = menu()
check("the other one is a favourite now, and not in both lists", m.index("Favourites") < m.index("    " + other) and sum(other in l for l in m) == 1 and phone.settings()[0]["favourites"] == [other], m)
click("    " + other)
check("the one that is used has a mark", "\u2713 " + other in menu() and "Remove this folder" in menu()[0], menu())
click("Clear the recent folders")
check("the recent ones can be forgotten, the favourites stay", "Recent" not in menu() and "\u2713 " + other in menu() and not phone.settings()[0]["recent"], menu())
click("Remove this folder")
check("a favourite can be taken out", "Favourites" not in menu())
if os.environ.get("SHOT"):
    for f in ("Weddings", "Family"):
        os.makedirs(os.path.join(WORK, f), exist_ok=True)
    w.change(favourites=[os.path.join(WORK, f) for f in ("Weddings", "Family")], recent=[there]), w.fill_known()

# -- the second folder
nas, warned = os.path.join(WORK, "On the server"), []
os.makedirs(nas)
receive.messagebox.showwarning = lambda title, text, **k: warned.append(text)
check("without a second folder nothing about it can be clicked", str(w.no_second["state"]) == "disabled" == str(w.both_box["state"]) and "nowhere" in w.second.get())
receive.filedialog.askdirectory = lambda **k: os.path.join(other, "My iPhone")
w.choose_second()
check("it can't be inside the main one", len(warned) == 1 and "inside the other" in warned[0] and not hub.values["copy"], warned)
receive.filedialog.askdirectory = lambda **k: nas
ANSWER["value"] = False
asked.clear(), w.choose_second()
check("on the same drive it asks", len(asked) == 1 and "same drive" in asked[0] and not hub.values["copy"], asked)
ANSWER["value"] = True
asked.clear(), w.choose_second()
check("it asks about what is here already", wait(lambda: len(asked) == 2, 20) and "already contains" in asked[1] and w.second.get() == nas and phone.settings()[0]["copy"] == nas, asked)
beyond = os.path.join(nas, os.path.basename(other))
check("that is copied", wait(lambda: os.path.exists(os.path.join(beyond, "My iPhone", "y.txt")) and os.path.exists(os.path.join(beyond, "x.bin")) and not hub.busy(), 30))
phoned(lambda: p.give(b"to both", "both.txt", date=WHEN))
check("and what comes from now on, which the list says", wait(lambda: "in both folders" in str(w.tree.item(w.tree.get_children()[0])["values"][3]), 20) and os.path.exists(os.path.join(beyond, "My iPhone", "both.txt")), w.tree.item(w.tree.get_children()[0]))
check("and the line beside it", wait(lambda: "copied there, none waiting" in w.copying["text"], 5), w.copying["text"])
if os.environ.get("SHOT"):
    wait(lambda: False, .5)
    ImageGrab.grab((w.winfo_rootx(), w.winfo_rooty(), w.winfo_rootx() + w.winfo_width(), w.winfo_rooty() + w.winfo_height())).save(os.environ["SHOT"] + "-second.png")
os.rename(nas, nas + " off")
phoned(lambda: p.give(b"later to both", "both2.txt", date=WHEN))
check("a server that is off is said", wait(lambda: "can't be reached" in w.copying["text"], 20) and str(w.copying["style"]) == "Warn.TLabel" and not hub.busy(), w.copying["text"])
if os.environ.get("SHOT"):
    wait(lambda: False, .5)
    ImageGrab.grab((w.winfo_rootx(), w.winfo_rooty(), w.winfo_rootx() + w.winfo_width(), w.winfo_rooty() + w.winfo_height())).save(os.environ["SHOT"] + "-off.png")
w.both.set("0")
check("the choice about deleting counts at once", phone.settings()[0]["both"] == 0)
warned.clear(), w.use(nas)
check("the second folder can't become the main one", len(warned) == 1 and w.folder.get() == other, warned)
ANSWER["value"] = False
asked.clear(), w.stop_second()
check("to stop copying asks if something waits", len(asked) == 1 and "haven't been copied" in asked[0] and hub.values["copy"] == nas, asked)
ANSWER["value"] = True
w.stop_second()
check("then it ends", not hub.values["copy"] and not hub.server.second.todo and wait(lambda: not w.copying["text"], 5))

# -- a camera
import ftplib, io
phone.addresses = lambda: ["192.0.2.7", "192.0.2.8"]
w.camera()
c = w.about
check("without being asked nothing listens for a camera", "Off" in c.status["text"] and hub.server.camera is None and not c.fields["Password"].get())
c.fields["Port"].set("80"), warned.clear(), c.other_port()
check("a port that can't be used is refused", len(warned) == 1 and c.fields["Port"].get() == "2121", warned)
with __import__("socket").create_server(("127.0.0.1", 0)) as s:
    free = s.getsockname()[1]
c.fields["Port"].set(str(free)), c.other_port()
c.on.set("1")
f = {k: x.get() for k, x in c.fields.items()}
check("switched on, it says what to type", f == {"Host name": "192.0.2.7", "Port": str(free), "User": "fotarka", "Password": phone.settings()[0]["camera_password"]} and len(f["Password"]) == 8 and "Waiting" in c.status["text"], (f, c.status["text"]))


def snap(word, *names):
    try:
        with ftplib.FTP(timeout=20) as t:
            t.connect("127.0.0.1", free), t.login("fotarka", word)
            return [t.storbinary("STOR " + n, io.BytesIO(open(files[0], "rb").read() + n.encode())) for n in names]
    except ftplib.Error as e:
        return str(e)


phoned(lambda: snap("wrong"))
check("a wrong password is said", wait(lambda: "wrong user name or password" in c.status["text"], 5) and str(c.status["style"]) == "Warn.TLabel", c.status["text"])
r = phoned(lambda: snap(f["Password"], "DSC00001.JPG"))
check("a photo from the camera arrives and is in the list", len(r) == 1 and wait(lambda: "DSC00001" in w.tree.item(w.tree.get_children()[0])["text"] and not hub.busy(), 20) and w.tree.item(w.tree.get_children()[0])["values"][0] == "Camera", (r, w.tree.item(w.tree.get_children()[0])))
w.camera()
check("the button shows the same window again", w.about is c)
ANSWER["value"] = True
c.renew()
check("a new password", c.fields["Password"].get() not in ("", f["Password"]) and "530" in phoned(lambda: snap(f["Password"], "DSC00002.JPG")))
c.on.set("0")
check("and off again", wait(lambda: "Off" in c.status["text"], 5) and hub.server.camera is None and not hub.values["camera"])
c.destroy()
ANSWER["value"] = False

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
