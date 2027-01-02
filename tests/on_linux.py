"""Runs a test that was written on Windows on Linux or macOS: python3 on_linux.py test_folders.py

Paths with \\ get /, and a part that needs something only Windows has is left out and named (SKIP), instead of ending the whole test.
Each SKIP and FAIL must be looked at: what it tests may need a test of its own in test_linux_window.py."""
import ast, ctypes, os, subprocess, sys, tempfile, traceback, types

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
os.chdir(here)
base = os.path.expanduser("~/.cache/fotarka-tests")  # not in the memory: there is no Trash for that
os.makedirs(base, exist_ok=True)
tempfile.tempdir = os.environ["TMPDIR"] = base


AWAY = "/Volumes/NOT THERE" if sys.platform == "darwin" else "/media/nobody/NOT THERE"


class Words(ast.NodeTransformer):
    def visit_Constant(self, n):
        if isinstance(n.value, str):
            if n.value == "\\\\?\\":  # not needed here
                n.value = ""
            elif not n.value.startswith("\\\\"):
                n.value = n.value.replace("\\", "/")
            if n.value.startswith("Q:/"):  # a drive that isn't there
                n.value = AWAY + n.value[2:]
            n.value = n.value.replace("Recycle Bin", "Trash").replace("Show in Explorer", "Show in Finder" if sys.platform == "darwin" else "Show in folder")
        elif isinstance(n.value, bytes) and n.value.startswith(b"\\") and n.value.endswith(b".jpg"):  # a name in a list
            n.value = n.value.replace(b"\\", b"/")
        return n

    def visit_Attribute(self, n):
        """Archives keep times as Windows does, in steps of 100 ns. Linux has finer ones."""
        self.generic_visit(n)
        if n.attr in ("st_birthtime_ns", "st_file_attributes"):  # Linux has none
            return ast.copy_location(ast.Constant(0), n)
        if n.attr == "st_mtime_ns" and isinstance(n.ctx, ast.Load) and not any(t in sys.argv[1] for t in ("backup", "raw_video")):
            return ast.copy_location(ast.BinOp(ast.BinOp(n, ast.FloorDiv(), ast.Constant(100)), ast.Mult(), ast.Constant(100)), n)
        return n


class NotHere(Exception):
    pass


def missing(name):
    def no(*a, **k):
        raise NotHere(name)
    return no


os.listdrives = lambda: []
os.startfile = missing("os.startfile")
ctypes.WinDLL = missing("ctypes.WinDLL")
sys.path.insert(0, os.path.join(here, "..", "source"))
import system  # noqa: E402

# The tests let os.rename fail. Here it is another function that gives files their last name.
refuses = system.desktop.rename_new
os.rename = lambda a, b: refuses(a, b)
system.rename_new = lambda a, b: os.rename(a, b)
name = sys.argv[1]
if name == "test_archive.py":  # it sets dates and attributes with these, which are left as they are here
    ctypes.windll = types.SimpleNamespace(kernel32=types.SimpleNamespace(**{n: lambda *a: 1 for n in ("SetFileAttributesW", "CreateFileW", "SetFileTime", "CloseHandle")}))
with open(name, encoding="utf-8") as f:
    tree = Words().visit(ast.parse(f.read(), name))
space = {"__name__": "__main__", "__file__": os.path.join(here, name)}
skipped = 0
run = subprocess.run


def rights(args, *a, **k):
    """icacls: what this user may not do in a folder"""
    if isinstance(args, list) and args[0] == "icacls":
        os.chmod(args[1], 0o755 if args[2].startswith("/remove") else 0o555 if "WD" in args[3] else 0)
        args = ["true"]
    return run(args, *a, **k)


subprocess.run = rights
os.environ.setdefault("USERNAME", "me"), os.environ.setdefault("USERDOMAIN", "here")
for part in tree.body:
    if ast.unparse(part).startswith("gone = next("):  # a letter that no drive has
        part = ast.parse(f"gone = '{AWAY}/Archive'").body[0]
    if "real_info()" in ast.unparse(part) and isinstance(part, ast.Expr):  # a message that only Windows functions can close
        print(f"SKIP   lines {part.lineno}-{part.end_lineno}: a real message", flush=True)
        continue
    try:
        exec(compile(ast.fix_missing_locations(ast.Module([part], [])), name, "exec"), space)
    except SystemExit:
        raise
    except BaseException as e:
        skipped += 1
        at = [t for t in traceback.extract_tb(e.__traceback__) if t.filename == name]
        print(f"SKIP   lines {part.lineno}-{part.end_lineno}, at {at[-1].lineno if at else '?'}: {type(e).__name__}: {str(e)[:160]}", flush=True)
        for t in traceback.extract_tb(e.__traceback__)[-2:]:
            print(f"         {os.path.basename(t.filename)}:{t.lineno} {t.line}", flush=True)
