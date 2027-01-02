"""Makes Fotarka.app and its disk image, for the processor of this Mac: python3 app.py FKA OUTPUT_FOLDER. build.sh does this. Needs Pillow and PyInstaller."""
import glob, io, os, platform, re, shutil, struct, subprocess, sys, tempfile

from PIL import Image
import PIL, PyInstaller

here = os.path.dirname(os.path.abspath(__file__))
top = os.path.dirname(os.path.dirname(here))
fka, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
with open(os.path.join(top, "source", "engine", "Cargo.toml"), encoding="utf-8") as f:
    version = re.search(r'^version = "(.+)"', f.read(), re.M)[1]
with open(os.path.join(top, "source", "app.pyw"), encoding="utf-8") as f:
    assert f'TITLE = "Fotarka {version}"' in f.read(), "app.pyw and Cargo.toml have different versions"
run = lambda *args, **k: subprocess.run(args, check=True, **k)


def oldest(folder):
    """The oldest macOS that every part runs on."""
    best = (10, 15)
    for d, _, files in os.walk(folder):
        for n in files:
            p = os.path.join(d, n)
            if os.path.islink(p) or not (n.endswith((".so", ".dylib")) or os.access(p, os.X_OK) and "." not in n):
                continue
            for m in re.findall(r"(?:minos|cmd LC_VERSION_MIN_MACOSX\n.*\n *version) (\d+)\.(\d+)", subprocess.run(["vtool", "-arch", platform.machine(), "-show-build", p], capture_output=True, text=True).stdout):
                best = max(best, (int(m[0]), int(m[1])))
    return ".".join(map(str, best))


with tempfile.TemporaryDirectory() as made:
    shutil.copy(fka, os.path.join(made, "fka"))
    # the icon, with the edge that icons have on a Mac
    side = Image.open(os.path.join(top, "source", "app.ico")).convert("RGBA")
    parts = b""
    for name, n in ((b"ic11", 32), (b"ic07", 128), (b"ic13", 256), (b"ic09", 512)):
        picture, edge, b = Image.new("RGBA", (n, n)), round(n * .1), io.BytesIO()
        picture.paste(side.resize((n - 2 * edge,) * 2, Image.LANCZOS), (edge, edge))
        picture.save(b, "PNG")
        parts += name + struct.pack(">I", 8 + b.tell()) + b.getvalue()
    with open(os.path.join(made, "Fotarka.icns"), "wb") as f:
        f.write(b"icns" + struct.pack(">I", 8 + len(parts)) + parts)
    # the licenses of what is packed along
    to = os.path.join(made, "licenses")
    os.mkdir(to)
    shutil.copy(os.path.join(top, "LICENSE"), os.path.join(to, "Fotarka.txt"))
    shutil.copy(os.path.join(top, "setup", "linux", "copyright"), os.path.join(to, "Rust.txt"))
    for name, module, pattern in (("Pillow", PIL, "[Pp]illow-*"), ("PyInstaller", PyInstaller, "[Pp]y[Ii]nstaller-*")):
        base = os.path.dirname(os.path.dirname(module.__file__))
        shutil.copy(glob.glob(os.path.join(base, pattern + ".dist-info", "licenses", "*"))[0], os.path.join(to, name + ".txt"))
    shutil.copy(os.path.join(here, "Tcl and Tk.txt"), to)
    shutil.copy(glob.glob(os.path.join(sys.base_prefix, "lib", "python3*", "LICENSE.txt"))[0], os.path.join(to, "Python.txt"))

    def build(minimum):
        run(sys.executable, "-m", "PyInstaller", "-y", "--clean", "--log-level", "WARN", "--distpath", os.path.join(made, "dist"), "--workpath", os.path.join(made, "build"), os.path.join(here, "build.spec"),
            env=dict(os.environ, FOTARKA_TOP=top, FOTARKA_MADE=made, FOTARKA_VERSION=version, FOTARKA_OLDEST=minimum))
    build("11.0")
    app = os.path.join(made, "dist", "Fotarka.app")
    if (minimum := oldest(app)) != "11.0":
        build(minimum)
    run("codesign", "--verify", "--deep", "--strict", app)
    os.makedirs(out, exist_ok=True)
    shutil.rmtree(os.path.join(out, "Fotarka.app"), ignore_errors=True)
    run("ditto", app, os.path.join(out, "Fotarka.app"))
    image = os.path.join(made, "image")
    os.mkdir(image)
    run("ditto", app, os.path.join(image, "Fotarka.app"))
    os.symlink("/Applications", os.path.join(image, "Applications"))
    name = os.path.join(out, f"fotarka-{version}-macos-{'apple' if platform.machine() == 'arm64' else 'intel'}.dmg")
    if os.path.exists(name):
        os.unlink(name)
    run("hdiutil", "create", "-quiet", "-volname", "Fotarka", "-srcfolder", image, "-format", "UDZO", name)
    print(name, "for macOS", minimum, "and later")
