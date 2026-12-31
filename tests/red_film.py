"""R3D films made here: no camera's film may be in the tests."""
import random
import struct

rnd = random.Random(5)


# -- R3D: blocks of 16 x 16 numbers, eight of them in a part, four parts in a tile
def prefix(n):
    """A code table as in the file: `n` symbols, the first ones with fewer bits."""
    codes = [(i + 2, (1 << i + 2) - 2) for i in range(min(n, 4))]
    left, bits = n - len(codes), max(1, (n - len(codes) - 1).bit_length())
    return codes + [(5 + bits, (0b11111 << bits | i)) for i in range(left)]


FIRST, SIZES, RUNS = (prefix(n) for n in (7, 18, 9))
bits_of = lambda t, k: format(t[k][1], f"0{t[k][0]}b")
far = lambda g, v, k: "0" * g + "1" + (format(v & (1 << k) - 1, f"0{k}b") if k else "")


def average(v):
    m = abs(v)
    if m < 32:
        s = bits_of(FIRST, m >= 16) + far(m >> 2 & 3, m, 2)
    elif m < 512:
        k = m.bit_length() - 3
        s = bits_of(FIRST, k - 1) + far(m >> k & 3, m, k)
    else:
        r = m - 512 + 128
        g = r.bit_length() - 8
        s = bits_of(FIRST, 6) + far(g, r, 7 + g)
    return s + ("" if m == 0 else "1" if v < 0 else "0")


def number(table, add, m):
    if m < 4:
        return bits_of(table, m + add)
    if m < 64:
        k = m.bit_length() - 3
        return bits_of(table, 4 + k + add) + far(m >> k & 3, m, k)
    r = m - 48
    g = r.bit_length() - 5
    return bits_of(table, 8 + add) + far(g, r, 4 + g)


KNOWN = {}


def part(v):
    o, at, end = [average(x) for x in v[:8]], 8, len(v)
    while at < end:
        if v[at] == 0:
            a = at
            while at < end and v[at] == 0:
                at += 1
            o.append(number(RUNS, 0, at - a - 1))
        else:
            k = v[at], at + 1 < end and v[at + 1] == 0
            if k not in KNOWN:
                KNOWN[k] = number(SIZES, 9 if k[1] else 0, abs(k[0]) - 1) + ("1" if k[0] < 0 else "0")
            o.append(KNOWN[k])
            at += 1
    s = "".join(o)
    return len(s), int(s + "0" * (-len(s) % 8), 2).to_bytes((len(s) + 7) // 8, "big")


def r3d(path, across, rows, count):
    """A film: numbers that get smaller towards the fine ones, and change a little from frame to frame."""
    head = bytearray(0x1260)
    head[0x1010:0x101C] = struct.pack(">BBHHHHH", 1, 3, across * 128, rows * 16, 2048, across * rows, 0)
    head[0x121C:0x121C + 68] = b"".join(struct.pack(">H", n << 12 | c) for n, c in FIRST + SIZES + RUNS)
    base = [[[rnd.randrange(-200, 200) if k == 0 else rnd.randrange(-9, 10) for k in range(8)] + [int(rnd.gauss(0, 60 / (1 + (k // 8) ** .8))) for k in range(8, rnd.randrange(700, 2049))] for _ in range(4)] for _ in range(across * rows)]
    out = [bytes(4) + b"RED2" + bytes(504)]
    out[0] = struct.pack(">I", 512) + out[0][4:]
    for t in range(count):
        d = bytearray(head)
        for k, tile in enumerate(base):
            lengths, parts = [], []
            for p, v in enumerate(tile):
                if t and k % 3:  # (the others stay as they are)
                    for _ in range(300):
                        a = rnd.randrange(len(v))
                        v[a] += rnd.choice((-1, 1)) if v[a] or a < 8 else 0
                w = v[:]
                while len(w) > 8 and w[-1] == 0:
                    w.pop()
                n, b = part(w)
                if t == 2 and k == 3 and p == 1:
                    b = rnd.randbytes(len(b))  # one part is something else
                lengths.append(n)
                parts.append(b)
            d += bytes([20 + (k % 7 == 0) + (t > 3)]) + struct.pack(">4H", *lengths) + b"".join(parts)
        d[:8] = struct.pack(">I", len(d)) + b"RDI\x01"
        out.append(bytes(d) + bytes(-len(d) % 512))
        out.append((struct.pack(">I", 512) + b"RDA\x01" + rnd.randbytes(504)))  # sound
    with open(path, "wb") as f:
        f.write(b"".join(out))
