"""Where files are saved, and what the window says and offers when something is missing: a drive, a folder, or files."""
from window import *
import string, survey

q = lambda *n: os.path.join(WORK, *n)
photos = q("Photos")
os.makedirs(photos)
for k in range(3):
    noisy(320, 240, k=k).save(os.path.join(photos, f"a{k}.jpg"), quality=92)
one = os.path.join(photos, "a0.jpg")
gone = next(l for l in reversed(string.ascii_uppercase) if l + ":\\" not in os.listdrives()) + ":\\Archive"  # a drive that isn't connected. Asking for each of them could wait for a server that is off
line = lambda: (app.place_line["text"], str(app.place_line["style"]))
real_choose = app_module.filedialog.askdirectory


def begun():  # "place" is only the look at the folder in the background; an answer about the last one can come late
    return [e for e in seen if e[0] != "place"]


def work(word, choice=None, answer=False):
    CHOICE["value"], ANSWER["value"] = choice, answer
    offered.clear(), press(word)
    wait(lambda: not app.finding and not app.proc)
    CHOICE["value"], ANSWER["value"] = None, False


# -- the engine
big = q("big.png")
noisy(2400, 1600).save(big)
start = time.time()
code, lines = fka("pack", big)
full = time.time() - start
start = time.time()
code, lines = fka("pack", "-o", gone, big)
check("engine: a missing drive is said before the work", code == 1 and [l[0] for l in lines if l[0] in ("ok", "fail")] == ["fail"] and "can't be reached" in lines[-2][2], lines)
check("and takes no time", time.time() - start < max(full / 2, .3), (time.time() - start, full))
code, lines = fka("unpack", "-o", gone, big + ".fka")
check("the same for restoring", code == 1 and "can't be reached" in lines[-2][2], lines)
code, lines = fka("pack", "-o", q("engine", "new", "deep"), one)
check("a new folder on a drive that is there is made", code == 0 and os.path.exists(q("engine", "new", "deep", "a0.jpg.fka")), lines)

# -- the empty window
root.geometry("980x400"), wait(lambda: False, .3)
check("the empty list says what fits in it", app.empty.winfo_ismapped() and "RAW photos" in app.empty["text"] and "MP4" in app.empty["text"])
check("all of it can be read in the lowest window", app.empty.winfo_y() >= 0 and app.empty.winfo_height() >= app.empty.winfo_reqheight() and app.empty.winfo_y() + app.empty.winfo_height() <= app.tree.winfo_height(),
      (app.empty.winfo_y(), app.empty.winfo_reqheight(), app.tree.winfo_height()))
root.geometry("980x580")
check("next to each file, if nothing is chosen", "next to its photo" in line()[0] and line()[1] == "Grey.TLabel", line())
check("Compress is the main button", str(button("Compress")["style"]) == "Main.TButton" and all(str(b["style"]) != "Main.TButton" for b in app.buttons if b["text"] != "Compress"))
for word, buttons in (("Compress", ["Add files...", "Add folder..."]), ("Restore", ["Add .fka files...", "Add folder..."]), ("Check", ["Add .fka files...", "Add folder..."])):
    work(word)
    check(f"{word} without files offers to add some", len(asked) == 1 and offered == [buttons], (asked, offered))
asked.clear(), offered.clear(), app.begin("compare")
check("Free up space too, and says what it does", "Recycle Bin" in asked[0] and offered[0] == ["Add files...", "Add folder..."], (asked, offered))
opened, real_overview = [], survey.Overview
survey.Overview = lambda *a: opened.append(a)
CHOICE["value"] = 2
asked.clear(), offered.clear(), app.estimate()
CHOICE["value"] = None
check("Estimate leads to a whole folder", offered == [["Add files...", "Add folder...", "Search a folder..."]] and len(opened) == 1, (offered, opened))
survey.Overview = real_overview

# -- choosing files
got = {}
app_module.filedialog.askopenfilenames = lambda **k: (got.update(k), ())[1]
app.add_files()
kinds = [(name, set(ends.split())) for name, ends in got["filetypes"]]
check("the first filter has everything", kinds[0][1] == {"*" + e for e in (*app_module.PHOTOS, *app_module.VIDEOS, *options.PACKED)} == set().union(*(k[1] for k in kinds[1:])), [k[0] for k in kinds])
check("RAW, pictures, videos and packed files can be chosen", ["*.arw" in kinds[1][1], "*.png" in kinds[2][1], "*.mov" in kinds[3][1], "*.fka" in kinds[4][1]] == [True] * 4, [k[0] for k in kinds])
work("Restore", 0)
check("Restore looks for packed files first", "*.fka" in got["filetypes"][0][1] and "*.arw" not in got["filetypes"][0][1].split(), got["filetypes"][0])

# -- a drive that is not connected
app.add([photos]), wait(lambda: not app.adding)
check("with files the text in the list is gone", not app.empty.winfo_ismapped())
app.set["out"] = gone
app.folder.set(gone)
wait(lambda: "can't be reached" in line()[0], 5)
check("the window says that the folder can't be reached", "can't be reached" in line()[0] and line()[1] == "Warn.TLabel", line())
work("Compress")
check("Compress asks before the work", len(asked) == 1 and gone in asked[0] and "Nothing has been done" in asked[0] and offered == [["Choose another folder...", "Save next to each file"]], (asked, offered))
check("Cancel does nothing", not begun() and all(state(p) == "" for p in app.items) and app.folder.get() == gone and not os.path.exists(one + ".fka"), seen)
check("and all buttons work again", str(button("Compress")["state"]) == "normal" and str(app.stop_button["state"]) == "disabled")
app_module.filedialog.askdirectory = lambda **k: ""
work("Compress", 0)
check("no other folder chosen: nothing is done", not begun() and app.folder.get() == gone, seen)
other = q("Other")
os.makedirs(other)
app_module.filedialog.askdirectory = lambda **k: other
work("Compress", 0)
check("another folder: the work goes on there", os.path.exists(os.path.join(other, "Photos", "a0.jpg.fka")) and app.folder.get() == other, (os.listdir(other), app.status.get()))
check("and it is remembered", options.load(app_module.OPENER)["out"] == other, options.load(app_module.OPENER)["out"])
check("nothing was left there to try it", os.listdir(other) == ["Photos"], os.listdir(other))
app.set["out"] = gone
app.folder.set(gone)
work("Compress", 1)
check("next to each file: the work goes on", os.path.exists(one + ".fka") and app.folder.get() == "", app.status.get())
app.keep()
check("and the folder is remembered for the next time", options.load(app_module.OPENER)["out"] == gone, options.load(app_module.OPENER)["out"])
check("the line says so", "next to its photo" in line()[0], line())

# -- a new folder
new = q("New", "deep")
app.folder.set(new)
wait(lambda: "isn't there yet" in line()[0], 5)
check("a folder that isn't there yet is said", "doesn't exist yet" in line()[0], line())
work("Compress")
check("No doesn't make it", len(asked) == 1 and new in asked[0] and not os.path.exists(q("New")) and not begun(), (asked, seen))
work("Compress", answer=True)
check("Yes makes it, and the work goes on", os.path.exists(os.path.join(new, "Photos", "a0.jpg.fka")), app.status.get())
wait(lambda: line()[1] == "Grey.TLabel", 5)
check("then the line is quiet", line()[1] == "Grey.TLabel" and "this folder" in line()[0], line())
work("Compress")
check("a folder that is there needs no question", not asked and begun(), asked)

# -- a folder that can't be written in, and a file
subprocess.run(["icacls", other, "/deny", f"{os.environ['USERNAME']}:(WD,AD)"], capture_output=True, check=True)
app.folder.set(other)
work("Compress")
subprocess.run(["icacls", other, "/remove:d", os.environ["USERNAME"]], capture_output=True, check=True)
check("no permission is said before the work", len(asked) == 1 and "ermission" in asked[0] and not begun(), (asked, seen))
app.folder.set(one)
work("Compress")
check("so is a file", len(asked) == 1 and "not a folder" in asked[0] and not begun(), asked)

# -- restoring
app.clear(), app.add([one + ".fka"]), wait(lambda: not app.adding)
app.folder.set(gone)
work("Restore")
check("Restore asks too", len(asked) == 1 and gone in asked[0] and not begun(), (asked, seen))
back = q("Back")
work_folder = app.folder.set(back)
work("Restore", answer=True)
check("and restores exactly into a new folder", os.path.exists(os.path.join(back, "a0.jpg")) and sha(os.path.join(back, "a0.jpg")) == sha(one), app.status.get())

# -- a server that takes its time
slow, app_module.look_at = app_module.look_at, lambda *a: (time.sleep(1), "there")[1]
app.clear(), app.add([photos]), wait(lambda: not app.adding)
app.folder.set(other)
seen.clear(), asked.clear(), button("Compress").invoke()
check("the window doesn't wait for a slow server", app.finding and not app.proc and str(button("Compress")["state"]) == "disabled" and "Looking for" in app.status.get(), app.status.get())
late = q("late.jpg")
shutil.copy(one, late)
app.add([late]), app.begin("pack")
wait(lambda: begun() and not app.finding and not app.proc)
check("then the work is done, once, with what was added meanwhile", len([e for e in seen if e[0] == "start"]) == 1 and late in worked() and not asked, (seen, asked))
app_module.look_at = slow
app.folder.set("")
root.update()

# -- the question with its own buttons
import importlib
ask = importlib.reload(sys.modules["style"]).ask
for keys, answer in ((("<Return>",), 0), (("<Escape>",), None)):
    def push():
        box = next(c for c in root.winfo_children() if isinstance(c, tk.Toplevel) and c.title() == "Question")
        box.update()
        (box.focus_get() if keys == ("<Return>",) else box).event_generate(keys[0])
    root.focus_force(), wait(lambda: False, .2)
    root.after(300, push)
    given = ask(root, "Question", "What now?", ["First...", "Second"])
    check(f"{keys[0]} answers it", given == answer, given)

root.destroy()
done()
