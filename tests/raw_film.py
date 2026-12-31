"""ProRes RAW films made here: no camera's film may be in the tests."""
import math
import random
import struct

rnd = random.Random(7)
SCAN = [0, 8, 1, 9, 16, 24, 17, 25, 2, 10, 3, 11, 18, 26, 19, 27, 32, 40, 33, 34, 41, 48, 56, 49, 42, 35, 43, 50, 57, 58, 51, 59,
        4, 12, 5, 6, 13, 20, 28, 21, 14, 7, 15, 22, 29, 36, 44, 37, 30, 23, 31, 38, 45, 52, 60, 53, 46, 39, 47, 54, 61, 62, 55, 63]
DC = [0x010, 0x021, 0x032, 0x033, 0x033, 0x033, 0x044, 0x044, 0x044, 0x044, 0x044, 0x044, 0x076]
ZEROS = [0x200, 0x100, 0, 0, 0x211, 0x211, 0x111, 0x111, 0x011, 0x011, 0x021, 0x021, 0x222] + [0x022] * 12 + [0x032, 0x032, 0x044]
OTHERS = [0x100, 0x111, 0x222, 0x222, 0x122, 0x122, 0x433, 0x433] + [0x233] * 6 + [0x033]


def code(o, book, v):
    switch, exp, rice = book >> 8, book >> 4 & 15, book & 15
    if v < (switch + 1) << rice:
        o.append("0" * (v >> rice) + "1" + (format(v & ((1 << rice) - 1), f"0{rice}b") if rice else ""))
    else:
        b = format(v - ((switch + 1) << rice) + (1 << exp), "b")
        o.append("0" * (len(b) - 1 - exp + switch + 1) + b)


def value_book(v):
    for top, book in ((0, 0), (1, 0x211), (3, 0x111), (6, 0x222), (9, 0x122), (17, 0x233), (19, 0x133), (41, 0x244), (93, 0x355)):
        if v <= top:
            return book
    return 0x166


def part(blocks):
    """The numbers of one colour in a tile."""
    o, n = [], len(blocks)
    p = blocks[0][0]
    code(o, 0x2BC, 2 * p if p >= 0 else -2 * p - 1)
    c, minus = 0, False
    for k in range(1, n):
        d, p = blocks[k][0] - p, blocks[k][0]
        book = 0x064 if k % 16 == 1 else DC[min((c + 1) // 2, 12)]
        c = 0 if d == 0 else 2 * abs(d) - ((d < 0) != minus)
        minus = d < 0
        code(o, book, c)
    v = [blocks[k % n][SCAN[k // n]] for k in range(64 * n)]
    last = max((k + 1 for k in range(n, 64 * n) if v[k]), default=n)
    book, zeros, others, at = 0x031, 0x000, 0x042, n

    def number(x):
        nonlocal book
        code(o, book, abs(x) - 1)
        book = value_book(abs(x) - 1)
        o.append("1" if x < 0 else "0")
    while at < 64 * n:
        run = at
        while run < last and v[run]:
            run += 1
        code(o, others, run - at)
        for x in v[at:run]:
            number(x)
        at = run
        if at == last:
            break
        while not v[at]:
            at += 1
        code(o, zeros, at - run - 1)
        zeros = ZEROS[min(at - run - 1, 27)]
        others = OTHERS[min(abs(v[at]) - 1, 14)]
        number(v[at])
        at += 1
    s = "".join(o)
    s += "0" * (-len(s) % 8)
    return int(s, 2).to_bytes(len(s) // 8, "big")


def frame(w, h, t, large=1.0):
    across, down = (w + 15) // 16, (h + 15) // 16
    tiles = []
    for y in range(down):
        x, n = 0, 16
        while x < across:
            while across - x < n:
                n //= 2
            parts = []
            for c in (2, 1, 3, 0):
                blocks = []
                for i in range(x, x + n):
                    b = [int(600 * math.sin(i / 9 + t / 20) * math.cos(y / 7) + 90 * c + rnd.gauss(0, 9))] + [0] * 63
                    rough = large * (1 + 6 * (math.sin(i / 5 + y / 3) > 0))
                    for k in range(1, 64):
                        b[k] = int(rnd.gauss(0, rough * 5 / (1 + (k & 7) + (k >> 3))))
                    blocks.append(b)
                parts.append(part(blocks))
            tiles.append(bytes([64, 3 + y % 3]) + b"".join(struct.pack(">H", len(p)) for p in parts[:3]) + b"".join(parts))
            x += n
    head = bytearray(152)
    head[:2] = struct.pack(">H", 152)
    head[3], head[4:8], head[8:12] = 1, b"test", struct.pack(">HH", w, h)
    head[70:72] = struct.pack(">H", 4 << 1 | 17)
    d = b"prrf" + head + b"".join(struct.pack(">H", len(i)) for i in tiles) + b"".join(tiles) + bytes(500)
    return struct.pack(">I", len(d) + 4) + d


def box(name, *d):
    d = b"".join(d)
    return struct.pack(">I", len(d) + 8) + name + d


def movie(path, codec, w, h, frames):
    places, at = [], 16
    for f in frames:
        places.append(at)
        at += len(f)
    u = struct.pack
    about = u(">I", 86) + codec + bytes(6) + u(">H", 1) + bytes(16) + u(">HH", w, h) + bytes(50)
    table = box(b"stbl", box(b"stsd", u(">II", 0, 1), about), box(b"stsz", u(">III", 0, 0, len(frames)), *(u(">I", len(f)) for f in frames)),
                box(b"stsc", u(">IIIII", 0, 1, 1, 1, 1)), box(b"stco", u(">II", 0, len(frames)), *(u(">I", p) for p in places)))
    with open(path, "wb") as f:
        f.write(box(b"free") + box(b"mdat", *frames)
                + box(b"moov", box(b"trak", box(b"mdia", box(b"hdlr", bytes(8), b"vide", bytes(12)), box(b"minf", table)))))
