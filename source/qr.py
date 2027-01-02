"""QR codes, for the camera of a phone: bytes, error correction M, as small as they can be (ISO/IEC 18004)."""
# For each version from 1: bytes of correction per block, then the blocks as (how many, bytes of data in each).
PLAN = ((10, (1, 16)), (16, (1, 28)), (26, (1, 44)), (18, (2, 32)), (24, (2, 43)), (16, (4, 27)), (18, (4, 31)), (22, (2, 38), (2, 39)), (22, (3, 36), (2, 37)), (26, (4, 43), (1, 44)),
        (30, (1, 50), (4, 51)), (22, (6, 36), (2, 37)), (22, (8, 37), (1, 38)), (24, (4, 40), (5, 41)), (24, (5, 41), (5, 42)))
PLACES = ((), (6, 18), (6, 22), (6, 26), (6, 30), (6, 34), (6, 22, 38), (6, 24, 42), (6, 26, 46), (6, 28, 50), (6, 30, 54), (6, 32, 58), (6, 34, 62), (6, 26, 46, 66), (6, 26, 48, 70))
MASKS = (lambda r, c: (r + c) % 2, lambda r, c: r % 2, lambda r, c: c % 3, lambda r, c: (r + c) % 3, lambda r, c: (r // 2 + c // 3) % 2, lambda r, c: r * c % 2 + r * c % 3,
         lambda r, c: (r * c % 2 + r * c % 3) % 2, lambda r, c: ((r + c) % 2 + r * c % 3) % 2)
POWER, LOG = [1] * 255, [0] * 256
for _k in range(1, 255):
    POWER[_k] = POWER[_k - 1] << 1 ^ (0x11D if POWER[_k - 1] & 128 else 0)
for _k in range(255):
    LOG[POWER[_k]] = _k


def correction(data, n):
    """The `n` bytes of Reed and Solomon for these."""
    g = [1]
    for k in range(n):
        g = [a ^ (POWER[(LOG[b] + k) % 255] if b else 0) for a, b in zip(g + [0], [0] + g)]
    rest = list(data) + [0] * n
    for k in range(len(data)):
        if rest[k]:
            for j in range(1, n + 1):
                rest[k + j] ^= POWER[(LOG[rest[k]] + LOG[g[j]]) % 255] if g[j] else 0
    return rest[-n:]


def checked(value, bits, poly):
    """`value`, with the check bits of BCH behind it."""
    v = value << bits
    while v.bit_length() > bits:
        v ^= poly << v.bit_length() - poly.bit_length()
    return value << bits | v


def make(text):
    """The squares, row by row: True is dark. There is no white edge around it: whoever draws it has to leave four squares."""
    data = text.encode()
    for version, (more, *blocks) in enumerate(PLAN, 1):
        room, count = sum(n * size for n, size in blocks), 8 if version < 10 else 16
        if 4 + count + 8 * len(data) <= 8 * room:
            break
    else:
        raise ValueError("This text is too long for a QR code")
    bits = f"0100{len(data):0{count}b}" + "".join(f"{b:08b}" for b in data)
    bits += "0" * min(4, 8 * room - len(bits))
    bits += "0" * (-len(bits) % 8)
    full = [int(bits[k:k + 8], 2) for k in range(0, len(bits), 8)]
    full += [(0xEC, 0x11)[k % 2] for k in range(room - len(full))]
    parts, at = [], 0
    for n, size in blocks:
        for _ in range(n):
            parts.append(full[at:at + size])
            at += size
    ends = [correction(p, more) for p in parts]
    stream = [p[k] for k in range(max(map(len, parts))) for p in parts if k < len(p)] + [e[k] for k in range(more) for e in ends]

    side = 17 + 4 * version
    dark, fixed = [[False] * side for _ in range(side)], [[False] * side for _ in range(side)]

    def put(r, c, on):
        if 0 <= r < side and 0 <= c < side:
            dark[r][c], fixed[r][c] = bool(on), True
    for k in range(side):
        put(6, k, k % 2 == 0), put(k, 6, k % 2 == 0)
    for r, c in ((3, 3), (3, side - 4), (side - 4, 3)):
        for y in range(-4, 5):
            for x in range(-4, 5):
                put(r + y, c + x, max(abs(x), abs(y)) not in (2, 4))
    places = PLACES[version - 1]
    for r in places:
        for c in places:
            if not (r == 6 and c in (6, places[-1]) or c == 6 and r == places[-1]):
                for y in range(-2, 3):
                    for x in range(-2, 3):
                        put(r + y, c + x, max(abs(x), abs(y)) != 1)
    if version >= 7:
        v = checked(version, 12, 0x1F25)
        for k in range(18):
            put(k // 3, side - 11 + k % 3, v >> k & 1), put(side - 11 + k % 3, k // 3, v >> k & 1)

    def form(mask):
        v = checked(mask, 10, 0x537) ^ 0x5412  # M is 00
        for k in range(15):
            on = v >> k & 1
            put(*((k, 8) if k < 6 else (k + 1, 8) if k < 8 else (side - 15 + k, 8)), on)
            put(*((8, side - 1 - k) if k < 8 else (8, 7) if k == 8 else (8, 14 - k)), on)
        put(side - 8, 8, True)
    form(0)
    free, c, up = [], side - 1, True
    while c > 0:
        c -= c == 6
        for r in range(side - 1, -1, -1) if up else range(side):
            free += [(r, x) for x in (c, c - 1) if not fixed[r][x]]
        c, up = c - 2, not up
    flow = "".join(f"{b:08b}" for b in stream)
    for k, (r, c) in enumerate(free):
        dark[r][c] = k < len(flow) and flow[k] == "1"

    def turn(mask):
        for r, c in free:
            dark[r][c] ^= MASKS[mask](r, c) == 0
        form(mask)

    def points():
        """How hard it is to read: long lines, blocks, what looks like a corner, and too much of one colour."""
        n = 0
        for lines in (dark, list(zip(*dark))):
            for l in lines:
                t = "".join("1" if v else "0" for v in l)
                for run in t.replace("01", "0 1").replace("10", "1 0").split():
                    n += len(run) - 2 if len(run) > 4 else 0
                n += 40 * sum(t.startswith(p, k) for p in ("10111010000", "00001011101") for k in range(side - 10))
        n += 3 * sum(dark[r][c] == dark[r][c + 1] == dark[r + 1][c] == dark[r + 1][c + 1] for r in range(side - 1) for c in range(side - 1))
        return n + 10 * int(abs(sum(map(sum, dark)) * 20 / side ** 2 - 10))
    score = []
    for m in range(8):
        turn(m)
        score.append((points(), m))
        turn(m)
    turn(min(score)[1])
    return dark


def picture(text, size):
    """The code in black on white, about `size` points wide, with the white edge that cameras need."""
    from PIL import Image
    rows = make(text)
    n = len(rows) + 8
    i = Image.new("L", (n, n), 255)
    for r, row in enumerate(rows):
        for c, on in enumerate(row):
            if on:
                i.putpixel((c + 4, r + 4), 0)
    step = max(1, size // n)
    return i.resize((n * step, n * step), Image.NEAREST)
