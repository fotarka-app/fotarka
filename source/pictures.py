"""The pictures of what is in an archive, for its window. Nothing is restored on the disk."""
import collections, io, subprocess, threading
from PIL import Image, ImageOps
import sizes
from survey import HIDE

LARGE = 1600  # the longest side that is kept for the large picture
SMALL = 40


def decode(data, most=None):
    """A picture, the right way up. `most`: larger ones are made smaller while they are read, which is much faster."""
    try:
        image = Image.open(io.BytesIO(data))
        if most:
            image.draft("RGB", (most, most))
        image = ImageOps.exif_transpose(image)
        image.load()
        if image.mode.startswith("I"):  # 16 bits of grey
            image = image.convert("I").point(lambda v: v / 256).convert("L")
        image = image if image.mode in ("L", "RGB", "RGBA") else image.convert("RGBA" if "transparency" in image.info or image.mode in ("LA", "PA") else "RGB")
        if most:
            image.thumbnail((most, most))
        return image
    except Exception:  # a damaged picture can raise nearly anything
        raise ValueError("This picture can't be shown here. Compressing and restoring still work.") from None


def flat(image, back, side=None):
    """On this colour, for a list or a ground of one colour. `side`: in the middle of a square."""
    image = image.convert("RGBA")
    size = (side + 6, side) if side else image.size
    ground = Image.new("RGB", size, back)
    ground.paste(image, ((size[0] - 6 * bool(side) - image.width) // 2, (size[1] - image.height) // 2), image)
    return ground


class Reader:
    """One fka.exe that gives the pictures that are asked for. It ends when nothing was asked for a while, so that nothing holds the archive."""
    MOST = 4  # asked for at a time: what is on the screen changes quickly

    def __init__(self, exe, path):
        self.exe, self.path, self.proc, self.asked, self.got = exe, path, None, set(), collections.deque()

    def ask(self, name):
        if len(self.asked) >= self.MOST or name in self.asked:
            return False
        try:
            name.encode()
            if not self.proc:
                self.proc = subprocess.Popen([self.exe, "pictures", self.path], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, creationflags=HIDE)
                threading.Thread(target=self.read, args=(self.proc,), daemon=True).start()
            self.proc.stdin.write(name.encode() + b"\n")
            self.proc.stdin.flush()
        except (OSError, ValueError):  # a name with a broken letter, or it ended
            self.got.append((name, None, None))
            return True
        self.asked.add(name)
        return True

    def read(self, proc):
        """In the background."""
        f = proc.stdout
        while line := f.readline():
            n, _, name = line.rstrip(b"\n").partition(b"\t")
            data, large, small = f.read(int(n)) if int(n) > 0 else b"", None, None
            if data:
                try:
                    large = decode(data, LARGE)
                    small = large.copy()
                    small.thumbnail((SMALL, SMALL))
                except (ValueError, MemoryError):
                    large = small = None
            self.got.append((name.decode(), large, small))
        proc.wait()
        self.got.append((None, proc, None))

    def results(self):
        """What came since the last time: (path, large picture, small picture), with None where there is none."""
        out = []
        while self.got:
            name, large, small = self.got.popleft()
            if name is None:  # it ended
                if large is self.proc:
                    out += [(p, None, None) for p in self.asked]
                    self.asked, self.proc = set(), None
                continue
            self.asked.discard(name)
            out.append((name, large, small))
        return out

    def stop(self):
        proc, self.proc, self.asked = self.proc, None, set()
        if proc:
            try:
                proc.stdin.close()
            except OSError:
                pass
            proc.kill()  # it only reads


def shown(name, bytes_):
    """Is there any use in asking for a picture of this file?"""
    return 0 < bytes_ <= 1 << 30 and sizes.kind(name.removesuffix(".fka")) == 0
