"""The first setup, and several versions on one computer. The registry is only used below a key of the test."""
from window import *
import first, versions, winreg

KEY = rf"Software\Fotarka test {os.getpid()}"
HKCU = winreg.HKEY_CURRENT_USER


def put(key, value, name_=None, kind=winreg.REG_SZ):
    with winreg.CreateKey(HKCU, key) as k:
        winreg.SetValueEx(k, name_, 0, kind, value)


def wipe(key):
    try:
        with winreg.OpenKey(HKCU, key) as k:
            for sub in [winreg.EnumKey(k, n) for n in range(winreg.QueryInfoKey(k)[0])]:
                wipe(rf"{key}\{sub}")
        winreg.DeleteKey(HKCU, key)
    except OSError:
        pass


options.COMMAND, options.MENU, options.OLD_MENU, options.SERVER, options.RUN, versions.UNINSTALL = (rf"{KEY}\{n}" for n in ("command", "menu", "old menu", "server", "run", "uninstall"))
versions.USER, versions.MACHINE = (HKCU, rf"{KEY}\user"), (HKCU, rf"{KEY}\machine")
for place in (versions.USER, versions.MACHINE):
    winreg.CreateKey(*place).Close()
versions.installed = lambda: []
tools.MODULES = os.path.join(WORK, "no Lightroom", "Modules")


def copy(name_, cli=False):
    """A folder that looks like an installed Fotarka."""
    folder = os.path.join(WORK, "programs", name_)
    os.makedirs(os.path.join(folder, "_internal"))
    shutil.copy(EXE, os.path.join(folder, "_internal"))
    for f in ("Fotarka.exe", os.path.join("_internal", "fotarka-open.exe"), os.path.join("_internal", "fotarka-drag.exe")):
        open(os.path.join(folder, f), "wb").close()
    if cli:
        os.mkdir(os.path.join(folder, "cli"))
    shutil.copy(EXE, os.path.join(folder, "cli" if cli else "", "fka.exe"))
    return folder


a, b = copy("Fotarka"), copy("Fotarka 2", cli=True)
opener = lambda f: os.path.join(f, "_internal", "fotarka-open.exe")
ran = []


def register(*args):
    """What fotarka-open.exe would do, below our own key."""
    ran.append(args)
    if args[1] == "--register":
        wipe(options.COMMAND), wipe(options.MENU), wipe(options.OLD_MENU), wipe(options.SERVER)
        v = dict(l.rstrip("\n").split("=", 1) for l in open(options.FILE, encoding="utf-8"))
        if v["viewer"] != "off":
            put(options.COMMAND, f'"{args[0]}" "%1"')
        if v["menu"] == "1":
            put(options.MENU, f'"{args[0]}" --menu pack "%1"')
        if v["thumbnails"] == "1":
            put(options.SERVER, os.path.join(os.path.dirname(args[0]), "fotarka_thumbs.dll"))
    elif args[1] == "--unregister":
        wipe(options.COMMAND), wipe(options.MENU), wipe(options.OLD_MENU), wipe(options.SERVER)
    elif args[1] == "--startup":
        put(options.RUN, f'"{args[0]}"' if args[2] == "on" else "", "Fotarka drag")
    return 0


real = subprocess.run
options.subprocess = type("Fake", (), dict(vars(subprocess), run=staticmethod(lambda args, **k: type("R", (), {"returncode": register(*args)})())))
versions.run = register

try:
    # -- the first setup
    check("the first time it is needed", first.needed())
    me = opener(a)
    values = options.load(me)
    versions.own_folder = lambda here: a
    f = first.First(root, SOURCE, "Fotarka.exe", values, me, lambda: None)
    check("everything in Windows is proposed the first time", [f.vars[k].get() for k in ("viewer", "thumbnails", "menu", "drag", "path")] == ["imageglass", "1", "1", "1", "0"], {k: v.get() for k, v in f.vars.items()})
    f.later()
    check("'Decide later' sets up nothing, and doesn't ask again", not ran and not first.needed() and not options.used_opener(), ran)
    os.unlink(options.FILE)
    values = options.load(me)
    f = first.First(root, SOURCE, "Fotarka.exe", values, me, lambda: None)
    f.vars["where"].set("folder"), f.vars["out"].set(os.path.join(WORK, "nowhere"))
    f.vars["viewer"].set("off"), f.vars["thumbnails"].set("0"), f.vars["take_video"].set("0"), f.vars["threads"].set("1"), f.vars["path"].set("1")
    warned = []
    first.messagebox.showwarning = lambda title, text, **k: warned.append(text)
    f.apply()
    check("a folder that isn't there is refused", len(warned) == 1 and f.winfo_exists() and first.needed(), warned)
    f.vars["out"].set(WORK)
    f.apply()
    tips = lambda: [w for w in root.winfo_children() if isinstance(w, first.Tip)]
    check("then the tip about the right-click menu, once", len(tips()) == 1 and options.load(me)["tip"] == "1", tips())
    [w.destroy() for w in tips()]
    now = options.load(me)
    check("the choices are saved", (now["out"], now["take_video"], now["threads"], now["remember"]) == (WORK, "0", "1", "1"), now)
    check("only the right-click menu is set up too, if that is chosen", now["viewer"] == "off" and now["thumbnails"] == "0" and options.used_opener() == me, (now["viewer"], ran))
    check("the helper starts with Windows", now["startup"] == "1", ran)
    check("the fka command is in the PATH", versions.in_path() == a, versions.read_path(versions.USER))
    values = options.load(me)
    ran.clear()
    f = first.First(root, SOURCE, "Fotarka.exe", values, me, lambda: None)
    before = dict(values)
    f.apply()
    check("opened again, it shows what is set, and saving that changes nothing", not tips() and {k: v for k, v in values.items() if k != "threads"} == {k: v for k, v in before.items() if k != "threads"} and not ran, (ran, {k: (before[k], values[k]) for k in values if before[k] != values[k]}))

    # -- two versions
    values.update(viewer="default", thumbnails="1", menu="1")
    check("another version is chosen for Windows", versions.set_windows(b, values) == "" and versions.in_windows() == b, versions.in_windows())
    check("and its helper starts with Windows", options.ours(options.RUN, options.dragger(opener(b)), "Fotarka drag"), ran)
    seen_by_a = options.load(me)
    check("the version that isn't used shows and keeps the same options", (seen_by_a["viewer"], seen_by_a["thumbnails"], seen_by_a["startup"]) == ("default", "1", "1"), seen_by_a)
    ran.clear()
    changed = dict(seen_by_a, thumbnails="0")
    options.save(changed)
    options.tell_windows(seen_by_a, changed, me)
    check("options that are changed there go to the version that Windows uses", ran and all(r[0].startswith(b) for r in ran) and versions.in_windows() == b, ran)
    check("all versions are found", versions.copies(a) == sorted([a, b], reverse=True), versions.copies(a))
    check("their number is read", versions.name(a).count(".") == 2, versions.name(a))
    check("none can be chosen", versions.set_windows(None, changed) == "" and versions.in_windows() is None)
    off = options.load(me)
    check("after none, choosing one sets up everything", versions.set_windows(a, off) == "" and options.load(me)["viewer"] == "imageglass" and versions.in_windows() == a, off["viewer"])
    shutil.rmtree(b)
    put(options.COMMAND, f'"{opener(b)}" "%1"'), put(options.MENU, f'"{opener(b)}" --menu'), put(options.SERVER, os.path.join(b, "_internal", "fotarka_thumbs.dll"))
    check("a version that was deleted doesn't count", options.used_opener() is None and options.load(me)["viewer"] == "off")
    b = copy("Fotarka 2", cli=True)

    # -- the PATH
    odd = r'C:\Tools;%SystemRoot%\x;;"C:\With space";C:\Tools' + ";"
    put(versions.USER[1], odd, "Path", winreg.REG_EXPAND_SZ)
    versions.set_path(a)
    text, kind = versions.read_path(versions.USER)
    check("the PATH gets one entry, and all others stay as they are", text == odd + a and kind == winreg.REG_EXPAND_SZ, text)
    versions.set_path(b)
    check("another version takes its place", versions.read_path(versions.USER)[0] == odd + os.path.join(b, "cli") and versions.in_path() == b, versions.read_path(versions.USER))
    versions.set_path(None)
    check("none: the PATH is as it was", versions.read_path(versions.USER)[0] == odd.rstrip(";"), versions.read_path(versions.USER))
    put(versions.USER[1], r"C:\Tools", "Path")
    versions.set_path(a), versions.set_path(None)
    check("the kind of the text stays the same", versions.read_path(versions.USER) == (r"C:\Tools", winreg.REG_SZ), versions.read_path(versions.USER))

    # -- a version for everybody is found before one of this user
    asked_for = []
    versions.as_administrator = lambda folder: (asked_for.append(folder), versions.machine_path(folder or "none") == 0)[1]
    put(versions.MACHINE[1], rf"C:\Windows;{os.path.join(b, 'cli')};C:\Else", "Path", winreg.REG_EXPAND_SZ)
    check("what is for everybody comes first", versions.in_path() == b)
    check("a version of this user takes its place, with administrator rights", versions.set_path(a) == "" and asked_for == [None] and versions.read_path(versions.MACHINE)[0] == r"C:\Windows;C:\Else" and versions.in_path() == a, (asked_for, versions.read_path(versions.MACHINE)))
    check("a folder that everybody can change is never for everybody", versions.machine_path(a) == 1 and versions.read_path(versions.MACHINE)[0] == r"C:\Windows;C:\Else")
    put(versions.MACHINE[1], rf"C:\Windows;{os.path.join(b, 'cli')}", "Path", winreg.REG_EXPAND_SZ)
    os.environ["ProgramFiles"] = os.path.dirname(a)
    asked_for.clear()
    check("a version in Program Files stays for everybody", versions.set_path(a) == "" and asked_for == [a] and versions.read_path(versions.MACHINE)[0] == rf"C:\Windows;{a}" and versions.read_path(versions.USER)[0] == r"C:\Tools", (asked_for, versions.read_path(versions.MACHINE)))
    asked_for.clear()
    check("without a change nobody is asked", versions.set_path(a) == "" and not asked_for, asked_for)
    versions.as_administrator = lambda folder: False
    check("if the answer is no, that is said and nothing changes", "administrator" in versions.set_path(None) and versions.in_path() == a)

    # -- the window
    versions.as_administrator = lambda folder: versions.machine_path(folder or "none") == 0
    v = versions.Versions(root, SOURCE, options.load(me), lambda: None)
    root.update()
    check("the window shows what is used now", v.chosen("windows") == b and v.chosen("path") == a and "this one" in v.boxes["path"].get(), [x.get() for x in v.boxes.values()])
    v.boxes["windows"].current(v.list.index(a)), v.boxes["path"].current(v.list.index(b))
    v.apply()
    check("the window changes both", versions.in_windows() == a and versions.in_path() == b and not v.winfo_exists(), (versions.in_windows(), versions.in_path()))
finally:
    wipe(KEY)
root.destroy()
done()
