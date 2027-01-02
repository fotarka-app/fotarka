"""Makes the package for Ubuntu and Debian: python3 deb.py FKA OUTPUT_FOLDER. build.sh does this. Needs dpkg-deb, which is there on these systems."""
import glob, os, re, struct, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
top = os.path.dirname(os.path.dirname(here))
source = os.path.join(top, "source")
fka, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
with open(os.path.join(source, "engine", "Cargo.toml"), encoding="utf-8") as f:
    version = re.search(r'^version = "(.+)"', f.read(), re.M)[1]
with open(os.path.join(source, "app.pyw"), encoding="utf-8") as f:
    assert f'TITLE = "Fotarka {version}"' in f.read(), "app.pyw and Cargo.toml have different versions"
machine = subprocess.run(["dpkg", "--print-architecture"], capture_output=True, text=True, check=True).stdout.strip()
ONLY_WINDOWS = ("dnd.py",)
REVISION = 2  # of the package for the same version of Fotarka; 1 again for a new version

CONTROL = """Package: fotarka
Version: {version}-{revision}
Architecture: {machine}
Maintainer: Fotarka <fotarka-app@users.noreply.github.com>
Installed-Size: {size}
Depends: python3 (>= 3.12), python3-tk, python3-pil, python3-pil.imagetk, libc6 (>= 2.34)
Recommends: tkdnd, zenity, libglib2.0-bin, xdg-utils, shared-mime-info, desktop-file-utils
Suggests: libvulkan1
Section: graphics
Priority: optional
Homepage: https://github.com/fotarka-app/fotarka
Description: makes photos and videos smaller without losing anything
 Packs RAW, JPEG and other photos, and videos, into .fka files that are
 smaller. Each one can be restored to exactly the same file. Whole folders
 can be put in one archive, and backups can be compared and repaired.
"""
AFTER = """#!/bin/sh
set -e
if [ "$1" = configure ]; then
    python3 -m compileall -q /usr/lib/fotarka || true
fi
"""
BEFORE = """#!/bin/sh
set -e
rm -rf /usr/lib/fotarka/__pycache__
"""

with tempfile.TemporaryDirectory() as d:
    os.chmod(d, 0o755)
    at = lambda *p: os.path.join(d, *p)

    def put(data, *to, mode=0o644):
        os.makedirs(os.path.dirname(at(*to)), exist_ok=True)
        with open(at(*to), "wb") as f:
            f.write(data)
        os.chmod(at(*to), mode)

    def text(path):
        with open(path, "rb") as f:
            return f.read().replace(b"\r\n", b"\n")

    lib = ("usr", "lib", "fotarka")
    for p in sorted(glob.glob(os.path.join(source, "*.py"))) + [os.path.join(source, "app.pyw")]:
        if os.path.basename(p) not in ONLY_WINDOWS:
            put(text(p), *lib, os.path.basename(p))
    put(text(os.path.join(here, "thumb.py")), *lib, "thumb.py", mode=0o755)
    with open(os.path.join(source, "app.ico"), "rb") as f:
        ico = f.read()
    put(ico, *lib, "app.ico")
    for k in range(struct.unpack_from("<H", ico, 4)[0]):  # a picture for every size
        side, n, where = ico[6 + 16 * k] or 256, *struct.unpack_from("<II", ico, 14 + 16 * k)
        put(ico[where:where + n], "usr", "share", "icons", "hicolor", f"{side}x{side}", "apps", "fotarka.png")
    with open(fka, "rb") as f:
        put(f.read(), *lib, "fka", mode=0o755)
    put(b'#!/bin/sh\nexec python3 /usr/lib/fotarka/app.pyw "$@"\n', "usr", "bin", "fotarka", mode=0o755)
    os.symlink("../lib/fotarka/fka", at("usr", "bin", "fka"))
    put(text(os.path.join(here, "fotarka.desktop")), "usr", "share", "applications", "fotarka.desktop")
    put(text(os.path.join(here, "fotarka.xml")), "usr", "share", "mime", "packages", "fotarka.xml")
    put(text(os.path.join(here, "fotarka.thumbnailer")), "usr", "share", "thumbnailers", "fotarka.thumbnailer")
    put(b"Fotarka is free software: GPL-3.0-only. The full text is in /usr/share/common-licenses/GPL-3\nSource: https://github.com/fotarka-app/fotarka\n", "usr", "share", "doc", "fotarka", "copyright")
    size = sum(os.lstat(os.path.join(a, f)).st_size for a, _, fs in os.walk(d) for f in fs) // 1024
    put(CONTROL.format(version=version, revision=REVISION, machine=machine, size=size).encode(), "DEBIAN", "control")
    put(AFTER.encode(), "DEBIAN", "postinst", mode=0o755)
    put(BEFORE.encode(), "DEBIAN", "prerm", mode=0o755)
    for a, ds, _ in os.walk(d):
        os.chmod(a, 0o755)
    os.makedirs(out, exist_ok=True)
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", d, os.path.join(out, f"fotarka_{version}-{REVISION}_{machine}.deb")], check=True)
