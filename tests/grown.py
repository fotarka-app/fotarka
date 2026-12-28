"""Makes a valid packed file that is larger than its original, as version 1.0.0 did with small files."""
from common import *


def grown(p):
    noisy(16, 16).save(p, quality=92)
    with open(p, "rb") as f:
        return make_stored(p, f.read())


def make_stored(p, d):
    """Takes the start of a real packed file of the general method, and puts these bytes in it as they are."""
    like = os.path.join(WORK, "like.jpg")
    with open(like, "wb") as f:
        f.write(b"only words " * 4000)
    fka("pack", "--no-repair", like)
    with open(like + ".fka", "rb") as f:
        z = f.read()
    with open(like, "rb") as f:
        o = f.read()
    size, digest = struct.pack("<Q", len(o)), hashlib.sha256(o).digest()
    at = z.find(digest) + 32
    if z.count(size) != 1 or at < 32:
        return False
    start = z[:at].replace(size, struct.pack("<Q", len(d))).replace(digest, hashlib.sha256(d).digest())
    if hashlib.sha256(start).digest() != z[at:at + 32] and hashlib.sha256(z[:at]).digest() != z[at:at + 32]:
        return False
    start += hashlib.sha256(start).digest()  # the header has a checksum of its own
    at += 32
    n = struct.unpack("<I", z[at:at + 4])[0]
    if at + 4 + n != len(z):
        return False
    with open(p + ".fka", "wb") as f:
        f.write(start + struct.pack("<I", len(d) | 1 << 31) + d)
    return fka("check", p + ".fka")[0] == 0
