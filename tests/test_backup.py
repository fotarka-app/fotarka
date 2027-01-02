"""Backups: nothing may be lost, whatever goes wrong. Everything that can break is broken here on purpose.

FOTARKA_BACKUP_TO: an empty folder on a server, to test there (default: a temporary folder)"""
from window import *
import datetime, hashlib, threading
import backup

for m in (backup.messagebox,):
    m.askyesno = lambda title, text, **k: (asked.append(text), ANSWER["value"])[1]
    m.showinfo = m.showerror = m.showwarning = lambda title, text, **k: asked.append(text)
here, there = os.path.join(WORK, "Archive"), os.path.join(os.environ.get("FOTARKA_BACKUP_TO") or WORK, "Server", "Photos")
os.makedirs(os.path.join(here, "2026", "été")), os.makedirs(there)
A, B = (lambda *n: os.path.join(here, *n)), (lambda *n: os.path.join(there, *n))
for n, name in enumerate(("one", "two", "three", "four", "five", "six")):
    noisy(500, 400, k=n).save(A("2026", f"{name}.png"))
noisy(300, 200).save(A("2026", "été", "photo n°3 'x' & y.jpg"), quality=90)
fka("pack", here)
for name in ("one", "two", "three", "four", "five"):
    os.unlink(A("2026", f"{name}.png"))  # as after "Free up space"
with open(A("2026", "one.xmp"), "w") as f:
    f.write("<rating 3>")
open(A("empty.txt"), "w").close()
b = dict(backup.new(), here=here, there=there)
backup.save([b])


def tree(top):
    return {os.path.relpath(os.path.join(d, f), top): sha(os.path.join(d, f)) for d, _, fs in os.walk(top) for f in fs}


def go(what, *args, b=b, during=None):
    """The work, without the window: (error, result)."""
    said = []
    w = backup.Work(EXE, b, lambda *e: said.append(e))
    if during:
        during(w)
    w.begin(what, *args).join(120)
    return said[-1][1], said[-1][2]


def damage(path, at=None, keep_time=True):
    s = os.stat(path)
    with open(path, "r+b") as f:
        f.seek(at or s.st_size // 2)
        x = f.read(64)
        f.seek(at or s.st_size // 2)
        f.write(bytes(255 - c for c in x))
    if keep_time:
        os.utime(path, ns=(s.st_atime_ns, s.st_mtime_ns))


def damage_much(path, keep_time=True):
    for k in range(20, 80, 4):  # more than the repair data can mend
        damage(path, os.path.getsize(path) * k // 100, keep_time)


def parts():
    return [f for _, _, fs in os.walk(os.path.dirname(there)) for f in fs if f.endswith(backup.PART)]


first = tree(here)
# -- the usual
e, r = go("compare")
check("compare writes nothing there", not e and not os.listdir(there) and len(r.missing) == len(first), (e, r and r.text()))
e, r = go("back_up")
check("everything is copied, and the same", not e and r[1] == len(first) and not r[2] and tree(there) == first, (e, r))
check("nothing here changed", tree(here) == first)
check("dates are kept", all(abs(os.stat(A(p)).st_mtime_ns - os.stat(B(p)).st_mtime_ns) < 2e6 for p in first))
check("nothing half done is left", not parts())
check("what was copied is written down", len(backup.load_book(b)) == len(first))
e, r = go("back_up")
check("again: nothing to do", not e and r[1] == 0 and len(r[0].same) == len(first) and not r[0].missing + r[0].different + r[0].only, (e, r))
e, r = go("compare", True)
check("every byte: all identical", not e and len(r.same) == len(first) and "identical" in r.text(), (e, r and r.text()))

# -- damage with the same size and date, which only reading finds
fk = lambda n: os.path.join("2026", n + ".png.fka")
damage_much(B(fk("one"))), damage_much(A(fk("two"))), damage_much(A(fk("three"))), damage_much(B(fk("three")))
damage(B("2026", "one.xmp"), 2), damage(A("2026", "six.png"))
before_there, before_here = tree(there), tree(here)
e, r = go("compare", True)
found = {d[0]: d[3] for d in r.different}
check("damage on the backup is found", found.get(fk("one"), "").startswith("the backup is damaged"), found)
check("damage here is found", found.get(fk("two"), "").startswith("yours is damaged"), found)
check("both damaged: no good copy is claimed", found.get(fk("three"), "").startswith("both are damaged"), found)
check("a file without a checksum of its own: the record tells", found.get(os.path.join("2026", "one.xmp"), "").startswith("the backup is damaged") and found.get(os.path.join("2026", "six.png"), "").startswith("yours is damaged"), found)
check("looking changes nothing", tree(there) == before_there and tree(here) == before_here)
e, r = go("back_up")
check("a backup never writes over the good copy", tree(there) == before_there and r[1] == 0)

# -- putting it right
w = backup.Backups(root, EXE)
free = lambda: not w.work
w.start("compare", True), wait(free)
shown = {w.files.item(x, "text") for g in w.files.get_children() for x in w.files.get_children(g)}
check("the window lists them", {fk("one"), fk("two"), fk("three")} <= shown and "(4)" in w.buttons["good"]["text"], w.buttons["good"]["text"])
ANSWER["value"] = False
w.repair(), wait(free)
check("No changes nothing", tree(there) == before_there and tree(here) == before_here)
ANSWER["value"] = True
asked.clear(), w.repair(), wait(free)
check("the backup is mended first", "in the backup" in asked[0] and sha(B(fk("one"))) == first[fk("one")] and sha(B("2026", "one.xmp")) == first[os.path.join("2026", "one.xmp")] and tree(here) == before_here, asked)
aside = tree(os.path.join(there, backup.ASIDE))
check("the damaged ones are kept", sorted(aside.values()) == sorted((before_there[fk("one")], before_there[os.path.join("2026", "one.xmp")])), aside)
w.start("compare", True), wait(free)
asked.clear(), w.repair(), wait(free)
check("then this computer", "this computer" in asked[0] and sha(A(fk("two"))) == first[fk("two")] and sha(A("2026", "six.png")) == first[os.path.join("2026", "six.png")], asked)
check("where both are damaged nothing is touched", sha(A(fk("three"))) == before_here[fk("three")] and sha(B(fk("three"))) == before_there[fk("three")])
ANSWER["value"] = False

# -- damaged files are not copied as if they were good
shutil.copy(A(fk("four")), A("new.png.fka"))
damage_much(A("new.png.fka"))
e, r = go("back_up")
check("a damaged file is not copied, and named", r[1] == 0 and len(r[2]) == 1 and "damaged" in r[2][0][1] and not os.path.exists(B("new.png.fka")), (e, r))
os.unlink(A("new.png.fka"))

# -- a changed file
with open(A("2026", "one.xmp"), "w") as f:
    f.write("<rating 5, more words>")
e, r = go("compare")
check("changed after the backup", [d[3] for d in r.different if d[0].endswith("one.xmp")] == ["changed here after the backup"], r.different)
one = [d for d in r.different if d[0].endswith("one.xmp")]
e, r = go("transfer", one, False, True)
check("the new one goes there, the old one is kept", sha(B("2026", "one.xmp")) == sha(A("2026", "one.xmp")) and first[os.path.join("2026", "one.xmp")] in tree(os.path.join(there, backup.ASIDE)).values(), (e, r))

# -- lost here
os.unlink(A(fk("four"))), shutil.rmtree(A("2026", "été"))
e, r = go("compare")
check("lost here: only on the backup", len(r.only) == 3 and not r.missing, r.text())
e, r = go("back_up")
check("a backup doesn't delete what was lost here", os.path.exists(B(fk("four"))))
e, r = go("transfer", go("compare")[1].only, True)
check("brought back, exactly", r[0] == 3 and all(sha(A(p)) == first[p] for p in first if "four" in p or "été" in p), (e, r))

# -- older ending
os.rename(B(fk("five")), B("2026", "five.png.arwz"))
e, r = go("compare", True)
check(".arwz there and .fka here are the same file", not r.missing and not r.only, (r.missing, r.only))
shutil.copy2(A(fk("five")), A("2026", "five.png.arwz"))
e, r = go("compare")
check("both endings here: none is overlooked", len(r.missing) == 1 and len([s for s in r.same if "five" in s[0]]) == 1, (r.missing, r.same))
os.unlink(A("2026", "five.png.arwz"))

# -- things that go wrong while copying
with open(A("big.bin"), "wb") as f:
    f.write(os.urandom(30 << 20))
state_there = tree(there)



def with_(where, name, value, work):
    old = getattr(where, name)
    setattr(where, name, value)
    try:
        return work()
    finally:
        setattr(where, name, old)


def fails(name, where, what, value, words, result=None):
    e, r = with_(where, what, value, lambda: go("back_up"))
    said = e or (r and r[2] and r[2][0][1]) or ""
    check(name, words in said and tree(there) == state_there and not parts() and os.path.exists(A("big.bin")), (e, r and r[1:], parts()))


def boom(*a, **k):
    raise OSError(59, "An unexpected network error occurred")


real_fsync, real_digest, real_rename, real_reach = os.fsync, backup.digest, os.rename, backup.reach
fails("the network fails while writing", os, "fsync", boom, "network error")
fails("the network fails at the end", os, "rename", lambda a, b: boom() if str(a).endswith(backup.PART) else real_rename(a, b), "network error")
fails("the server stored something else", backup, "digest", lambda p, *a, **k: b"x" * 32 if p.endswith(backup.PART) else real_digest(p, *a, **k), "not identical")
fails("the disk here reads differently twice", backup, "digest", lambda p, *a, **k: b"x" * 32 if p.endswith("big.bin") else real_digest(p, *a, **k), "two different")
fails("no space", backup.shutil, "disk_usage", lambda p: shutil._ntuple_diskusage(10 ** 9, 10 ** 9, 10 ** 6), "not enough space")


def touch(p, *a, **k):
    if p.endswith(backup.PART):
        with open(A("big.bin"), "ab") as f:
            f.write(b"more")
    return real_digest(p, *a, **k)


fails("the file grows while it is copied", backup, "digest", touch, "")
calls = []
fails("the server is off", backup, "reach", lambda f: f != there, "can't be reached")


def dies(p, *a, **k):
    calls.append(p)
    boom()


gone = {"now": False}
e, r = with_(backup, "reach", lambda f: not (gone["now"] and f == there), lambda: with_(os, "fsync", lambda n: (gone.update(now=True), boom()), lambda: go("back_up")))
check("the server goes away in the middle: it stops and says so", "no longer there" in e and tree(there) == state_there and not parts(), (e, r))
gone = {"now": False}
real_engine = backup.jobs.Run.pack
with open(A("x.png.fka"), "wb") as f:
    f.write(open(A(fk("four")), "rb").read())
damage_much(B(fk("four")), False)


def vanish(self, *a, **k):
    gone["now"] = True
    return real_engine(self, *a, **k)


e, r = with_(backup, "reach", lambda f: not (gone["now"] and f == there), lambda: with_(backup.jobs.Run, "pack", vanish, lambda: go("compare")))
check("without the server nothing is called damaged", "no longer there" in e and r is None, (e, r))
os.unlink(A("x.png.fka"))
e, r = go("compare")
go("transfer", [d for d in r.different if "four" in d[0]], False, True)
state_there = tree(there)

# -- replacing that fails halfway
damage_much(B(fk("one")), False)
broken_ = sha(B(fk("one")))
e, r = go("compare")
pair = [d for d in r.different if d[0] == fk("one")]
n = {"k": 0}


def second(a, b_):
    if str(a).endswith(backup.PART):
        boom()
    return real_rename(a, b_)


e, r = with_(os, "rename", second, lambda: go("transfer", pair, False, True))
check("a replacement that fails puts the old one back", sha(B(fk("one"))) == broken_ and not parts(), (e, r))
go("transfer", pair, False, True)
check("and works the next time", sha(B(fk("one"))) == first[fk("one")])
state_there = tree(there)

# -- a name that is taken meanwhile
real_copy = backup.copy


def race(source, to, *a, **k):
    if to.endswith("big.bin"):
        with open(to, "wb") as f:
            f.write(b"somebody else")
    return real_copy(source, to, *a, **k)


e, r = with_(backup, "copy", race, lambda: go("back_up"))
with open(B("big.bin"), "rb") as f:
    check("a file that came there meanwhile is not written over", f.read() == b"somebody else" and r[1] == 0 and len(r[2]) == 1, (e, r))
os.unlink(B("big.bin"))

# -- stop, and a program that is killed
e, r = go("back_up", during=lambda w: threading.Timer(0, lambda: None).start() or setattr(w, "say", lambda *x, s=w.say, w=w: (s(*x), w.halt.set() if x[0] == "part" else None)))
check("Stop leaves nothing half done", "Stopped" in e and tree(there) == state_there and not parts(), e)
code = f"""import sys, os, time; sys.path.insert(0, {SOURCE!r}); import backup
backup.os.fsync = lambda n: (print('writing', flush=True), time.sleep(60))
backup.save_book = lambda *a: None
w = backup.Work({EXE!r}, {b!r}, lambda *e: None).begin('back_up'); w.join()"""
p = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE)
p.stdout.readline(), p.kill(), p.wait()
check("killed while copying: the name is not there, only an unfinished copy", len(parts()) == 1 and not os.path.exists(B("big.bin")), parts())
e, r = go("compare")
check("an unfinished copy is not taken for a file", not r.only and len(r.missing) == 1, (r.only, r.missing))
unfinished = next(os.path.join(d, f) for d, _, fs in os.walk(there) for f in fs if f.endswith(backup.PART))
e, r = go("back_up")
check("the next time it is copied, a fresh leftover stays", sha(B("big.bin")) == sha(A("big.bin")) and os.path.exists(unfinished), (e, r))
os.utime(unfinished, (1e9, 1e9))
go("back_up")
check("an old leftover goes", not parts())

# -- the wrong drive, links, long names, broken names
empty = os.path.join(WORK, "Other drive")
os.makedirs(empty)
wrong = dict(b, there=empty)
e, r = go("back_up", b=wrong)
check("an empty drive where a backup was: it asks", "right drive" in e and not os.listdir(empty), (e, r))
subprocess.run(["cmd", "/c", "mklink", "/J", A("link"), WORK], capture_output=True)
e, r = go("compare")
check("a link to another folder is named, not followed", len(r.errors) == 1 and "link" in r.errors[0] and not r.missing, (r.errors, r.missing))
os.rmdir(A("link"))
deep = A(*["a long name for a folder with photos"] * 8)
os.makedirs("\\\\?\\" + deep)
with open("\\\\?\\" + os.path.join(deep, "deep.png.fka"), "wb") as f:
    f.write(open(A(fk("four")), "rb").read())
with open("\\\\?\\" + A("broken \ud800.txt"), "wb") as f:
    f.write(b"x")
e, r = go("back_up")
check("a path of more than 260 letters", r and r[1] == 1 and os.path.exists(backup.long(os.path.join(B(*["a long name for a folder with photos"] * 8), "deep.png.fka"))), (e, r and r[1:]))
check("a name with a broken letter is said", r and any("invalid character" in x for x in r[0].errors), r and r[0].errors)
os.unlink("\\\\?\\" + A("broken \ud800.txt"))
only = dict(b, all=0)
e, r = go("compare", b=only)
check("only packed files: what has no backup is said", r.left == 5 and "NOT in this backup" in r.text(), r.text())

# -- settings
check("one folder inside the other", backup.wrong(dict(here=here, there=A("2026"))) and backup.wrong(dict(here=B("x"), there=there)) and backup.wrong(dict(here=here, there=here.upper())) and not backup.wrong(b))
check("the archive next to it with a similar name is fine", not backup.wrong(dict(here=here, there=here + " copy")))
with open(backup.FILE, "w") as f:
    f.write("{broken")
check("a broken list is kept aside", backup.load() == [] and os.path.exists(backup.FILE + ".bad"))
backup.save([b])
w.show()
d = backup.Edit(w, dict(b), False)
d.vars["there"].set(empty)
ANSWER["value"] = True
asked.clear(), d.apply()
now = backup.load()
check("the same drive is warned about", "same drive" in asked[0], asked)
check("another folder begins its own record", len(now) == 1 and now[0]["id"] != b["id"] and now[0]["there"] == empty and not backup.load_book(now[0]))
w.start("back_up")
other = w.work
w.list.selection_set(()), root.update()
check("the choice stays while it works", w.list.selection() == (now[0]["id"],) or not w.work, w.list.selection())
wait(free)
check("a whole backup from the window", tree(empty) == {k: v for k, v in tree(here).items() if backup.ASIDE not in k and "three.png.fka" not in k} and "three.png.fka: it is damaged" in w.status.get(), w.status.get())
check("the list remembers when", datetime.datetime.now().strftime("%Y-%m-%d") in backup.load()[0]["last"] and "in both places" in backup.load()[0]["result"], backup.load())
ANSWER["value"] = True
w.remove()
check("removing it from the list leaves all files", backup.load() == [] and len(tree(empty)) > 5)
w.destroy()
# -- the drive is disconnected between two files
few, usb = os.path.join(WORK, "few"), os.path.join(WORK, "usb")
os.makedirs(few), os.makedirs(os.path.join(usb, "copy"))
for k in range(4):
    noisy(200, 150, k=60 + k).save(os.path.join(few, f"{k}.png"))
b2, real_copy = dict(backup.new(), here=few, there=os.path.join(usb, "copy")), backup.copy


def unplug(*a, **k):
    r = real_copy(*a, **k)
    os.rename(usb, usb + " off")
    return r


e, r = with_(backup, "copy", unplug, lambda: go("back_up", b=b2))
check("a drive that is disconnected: its folder isn't made again somewhere else", "no longer there" in e and not os.path.exists(usb) and len(os.listdir(os.path.join(usb + " off", "copy"))) == 1, (e, r))
os.rename(usb + " off", usb)
e, r = go("back_up", b=b2)
check("connected again, it goes on", not e and r[1] == 3 and tree(os.path.join(usb, "copy")) == tree(few), (e, r))
w.destroy()
shutil.rmtree("\\\\?\\" + WORK, ignore_errors=True)
shutil.rmtree(backup.long(os.path.dirname(there)), ignore_errors=True)
done()
