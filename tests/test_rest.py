"""Files that can't be made 3% smaller: with the option they are copied to the folder for packed files, as they are."""
from window import *
import first, jobs

join = os.path.join
src, out = join(WORK, "Photos"), join(WORK, "Disk")
os.makedirs(join(src, "sub")), os.makedirs(out)
noisy(400, 300).save(join(src, "a.jpg"), quality=92)
for n in ("noise.heic", join("sub", "éà noise.webp")):
    with open(join(src, n), "wb") as f:
        f.write(os.urandom(300_000))
open(join(src, "empty.jpg"), "wb").close()
rest = ["noise.heic", join("sub", "éà noise.webp"), "empty.jpg"]
os.utime(join(src, rest[0]), (1_600_000_000, 1_600_000_000))
before = {n: sha(join(src, n)) for n in ["a.jpg", *rest]}
files = lambda top: sorted(os.path.relpath(join(d, f), top) for d, _, l in os.walk(top) for f in l)
kept = lambda lines: {os.path.basename(l[1]): l[3:] for l in lines if l[0] == "keep"}

# -- the engine
code, lines = fka("pack", "-o", out, src)
check("without the option they are not copied", code == 0 and files(out) == [join("Photos", "a.jpg.fka")] and all(v == [] for v in kept(lines).values()) and len(kept(lines)) == 3, lines)
code, lines = fka("pack", "--copy", "--skip", "-o", out, src)
to = lambda n: join(out, "Photos", n)
check("with it they are copied, and everything is there", code == 0 and files(join(out, "Photos")) == sorted(["a.jpg.fka", *rest]), (lines, files(out)))
check("the copies are the same", all(sha(to(n)) == before[n] for n in rest))
check("with their date", os.path.getmtime(to(rest[0])) == 1_600_000_000)
check("it is said where", kept(lines)["noise.heic"] == [to("noise.heic")], lines)
code, lines = fka("pack", "--copy", "--skip", "-o", out, src)
check("the next time they are there already", code == 0 and kept(lines)["noise.heic"] == [to("noise.heic"), "there"] and len(kept(lines)) == 3, lines)
with open(to("noise.heic"), "r+b") as f:
    f.seek(1000), f.write(b"changed")
other = sha(to("noise.heic"))
code, lines = fka("pack", "--copy", "--skip", "-o", out, src)
check("a different file is never overwritten, and it is said", code == 1 and sha(to("noise.heic")) == other and any(l[0] == "fail" and "in the way" in l[2] and l[1].endswith("noise.heic") for l in lines), lines)
os.unlink(to("noise.heic"))
os.makedirs(to("noise.heic"))
code, lines = fka("pack", "--copy", "--skip", "-o", out, src)
check("nor a folder with that name", code == 1 and os.path.isdir(to("noise.heic")) and any(l[0] == "fail" and "in the way" in l[2] for l in lines), lines)
os.rmdir(to("noise.heic"))
code, lines = fka("pack", "--copy", src)
check("next to the originals nothing is copied", code == 0 and files(src) == sorted(["a.jpg", "a.jpg.fka", *rest]) and all(v == [] for v in kept(lines).values()), (lines, files(src)))
os.unlink(join(src, "a.jpg.fka"))
code, lines = fka("pack", "--copy", "-o", src, join(src, "noise.heic"))
check("nor if the original is in that folder itself", code == 0 and files(src) == sorted(["a.jpg", *rest]) and kept(lines)["noise.heic"] == [], (lines, files(src)))
code, lines = fka("pack", "--copy", "-o", "Q:\\not there", join(src, "noise.heic"))
check("a drive that isn't there is named", code == 1 and any(l[0] == "fail" for l in lines), lines)
check("no unfinished files are left", not [f for f in files(WORK) if f.endswith(".tmp")])
check("the originals are unchanged", {n: sha(join(src, n)) for n in before} == before)
shutil.rmtree(join(out, "Photos"))
big = join(WORK, "big.mp4")
with open(big, "wb") as f:
    [f.write(os.urandom(1 << 20)) for _ in range(40)]
code, lines = fka("pack", "--copy", "-o", out, big)
check("a large file is copied in parts", code == 0 and sha(join(out, "big.mp4")) == sha(big), lines)
os.unlink(join(out, "big.mp4"))

# -- the window
check("the option is off by default", options.DEFAULTS["copy_rest"] == "0" and app.set["copy_rest"] == "0")
app.add([src]), wait(lambda: not app.adding)
app.folder.set(out)
app.status.set(""), press("Compress"), wait(lambda: app.status.get().startswith("Done"))
check("without it: not a full copy, and the option is named", app.hinted == "copy" and "Copy files that don't get smaller" in app.hint_text["text"] and "not copied" in state(join(src, "noise.heic")) and "3 left as they are" in app.status.get(), (app.hint_text["text"], app.status.get()))
app.set["copy_rest"] = "1"
app.status.set(""), press("Compress"), wait(lambda: app.status.get().startswith("Done"))
check("with it: all is there", files(join(out, "Photos")) == sorted(["a.jpg.fka", *rest]) and all(sha(to(n)) == before[n] for n in rest), files(out))
check("the list says so", state(join(src, "noise.heic")).endswith("can't be made smaller, copied unchanged") and "copied unchanged" in state(join(src, "empty.jpg")), (state(join(src, "noise.heic")), state(join(src, "empty.jpg"))))
check("and the line at the end", "3 copied unchanged" in app.status.get() and "left as they are" not in app.status.get(), app.status.get())
check("nothing is missing now", app.hinted != "copy", app.hint_text["text"])
app.status.set(""), press("Compress"), wait(lambda: app.status.get().startswith("Done"))
check("again: already copied", state(join(src, "noise.heic")).endswith("already copied"), state(join(src, "noise.heic")))
press("Check"), wait()
check("other work is not disturbed by it", not any(e[0] == "fail" for e in seen), seen)

# -- the options and the first setup
o = options.Options(root, app.set, app_module.OPENER, lambda: None)
root.update()
check("all of the options fit on a small screen", o.winfo_reqheight() <= 725 * root.winfo_fpixels("1i") / 96, o.winfo_reqheight())
o.destroy()
app.set["copy_rest"] = "0"
w = first.First(root, SOURCE, EXE, app.set, app_module.OPENER, lambda: None)
root.update()
w.vars["where"].set("beside"), root.update()
check("the first setup has it, off, and grey without a folder", w.vars["copy_rest"].get() == "0" and str(w.rest["state"]) == "disabled")
w.vars["where"].set("folder"), w.vars["out"].set(out), root.update()
check("with a folder it can be chosen", str(w.rest["state"]) == "normal")
check("all of the first setup fits on a small screen", w.winfo_reqheight() <= 725 * root.winfo_fpixels("1i") / 96, w.winfo_reqheight())
w.vars["copy_rest"].set("1")
options.tell_windows = lambda *a, **k: []
first.versions.set_path = lambda *a: ""
w.vars["plugin"].set("0") if "plugin" in w.vars else None
first.tools.plugin_install = first.tools.plugin_away = lambda *a: None
w.apply()
check("and is saved", options.load("")["copy_rest"] == "1" and options.load("")["out"] == out, options.load("")["copy_rest"])

# -- planned work
shutil.rmtree(join(out, "Photos"))
old = time.time() - 500
[os.utime(join(src, n), (old, old)) for n in before]
real = jobs.time.time
jobs.time.time = lambda: real() + 500  # (files that were just written wait for the next time)
job = dict(jobs.new("compress"), folders=[src], out=out, copy="")
r = jobs.Run(EXE, job)
text = r.compress()
check("planned work copies them too", all(os.path.isfile(to(n)) and sha(to(n)) == before[n] for n in rest[:2]) and "2 copied unchanged" in text, (text, files(out)))
check("and only once", "copied" not in jobs.Run(EXE, job).compress())
os.unlink(to("noise.heic"))
check("but again if a copy is gone", "1 copied unchanged" in jobs.Run(EXE, job).compress() and os.path.isfile(to("noise.heic")))
jobs.time.time = real
root.destroy()
done()
