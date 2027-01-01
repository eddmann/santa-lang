"""Draw the site's North Pole landscape on an integer grid, without external assets."""

import zlib
from itertools import pairwise
from math import sin
from random import Random
from struct import pack


def landscape(dest):
    rng = Random(42)
    w, h = 640, 116
    rows = [[None] * w for _ in range(h)]

    def box(x, y, dx, dy, color):
        a, b = max(0, x), min(w, x + dx)
        if a < b:
            for j in range(max(0, y), min(y + dy, h)):
                rows[j][a:b] = [color] * (b - a)

    # Billows and narrow streaks in the sky
    for x, y in [
        (32, 32),
        (105, 47),
        (192, 55),
        (256, 30),
        (391, 43),
        (508, 49),
        (582, 23),
        (630, 35),
    ]:
        for _ in range(12):
            dx = rng.randrange(-19, 20)
            height = int((21 - abs(dx)) * 0.42) + rng.randrange(2, 7)
            box(x + dx, y - height, rng.randrange(5, 15), height, "ffffff")
        box(x - 22, y, 46, 2, "ffffff")
        box(x + 9, y + 4, 22, 1, "ffffff")

    def ridge(anchors, shade, shadow, ice):
        for (x, y), (nx, ny) in pairwise(anchors):
            for i in range(x, nx):
                v = round(
                    y
                    + (ny - y) * (i - x) / (nx - x)
                    + sin(i * 0.55) * 0.8
                    + sin(i * 0.22) * 1.1
                )
                box(i, v, 1, h, shadow if ny > y else shade)
                if ice:
                    n = nx - i if ny < y else i - x
                    snow = int(14 + sin(i * 0.48) * 3 + sin(i * 0.18) * 5 - n * 0.41)
                    box(i, v, 1, snow, ice if ny > y else "faffff")
                    if n % 9 == 2:
                        box(i, v + snow + 3, 2, 1, ice)

    ridge(
        [
            (0, 39),
            (43, 63),
            (83, 30),
            (137, 72),
            (192, 53),
            (207, 60),
            (238, 38),
            (270, 64),
            (298, 45),
            (342, 70),
            (380, 52),
            (424, 66),
            (475, 41),
            (524, 70),
            (582, 28),
            (612, 50),
            (640, 32),
        ],
        "d2e5f4",
        "bdd6ea",
        "e7f5ff",
    )
    ridge(
        [
            (0, 27),
            (55, 61),
            (90, 46),
            (139, 75),
            (172, 55),
            (239, 85),
            (296, 66),
            (351, 84),
            (400, 65),
            (468, 80),
            (515, 53),
            (539, 64),
            (567, 45),
            (598, 68),
            (640, 36),
        ],
        "a9cce1",
        "91b5d1",
        "dcecf9",
    )

    def pine(x, base, height, fir, snow=False):
        y = base - height
        box(x - 1, base - 6, 3, 6, fir[0])
        bands = max(3, height // 10)
        step = max(2, (height - 2) // bands)
        for layer in range(bands):
            reach = round((layer + 1) * height * 0.24 / bands) + 1
            top = y + layer * step
            size = step + step // 2 if layer < bands - 1 else step
            for dy in range(size):
                a = int(reach * (dy + 1) / size)
                if dy < size - 2 and dy % 4 == 3:
                    a += 1
                box(x - a, top + dy, 2 * a + 1, 1, fir[0])
                box(x - a, top + dy, a + 1, 1, fir[1])
                if snow and dy < size * 0.58:
                    box(x - a, top + dy, 2 * a + 1, 1, "afcfe5")
                    box(x - a, top + dy, a + 1, 1, "f8ffff")
                elif snow and dy < size * 0.74:
                    box(x - a, top + dy, 2, 1, "effaff")
                    box(x + a - 1, top + dy, 2, 1, "afcfe5")
        if snow:
            box(x, y - 2, 1, 3, "ffffff")

    for j, c in enumerate(["88b5cd", "639ab4", "3d778e"]):
        for i in range(w):
            base = round(78 + 8 * j + 7 * sin(i * 0.017 + j) + 4 * sin(0.048 * i + j))
            box(i, base, 1, h, c)
            if rng.random() < 0.4:
                pine(i, base + 2, rng.randrange(6, 15 + j * 4), (c, c))
    for x in range(-5, 660, 6):
        pine(x, 102, rng.randint(18, 35), ("275a70", "327084"))
    for x in range(w):
        y = int(91 + 4 * sin(x * 0.024) + 3 * sin(x * 0.05))
        box(x, y, 1, 32, "c2dcee")
        box(x, y, 1, 4, "eaf6ff")
    for x in [53, 78, 99, 151, 181, 215, 222, 355, 377, 389, 475, 516, 545, 566, 601]:
        pine(x, 96, rng.randint(25, 50), ("104256", "1c6273"), True)

    def cabin(x, y):
        # Timber, firelight, tiled roof, snow and the chimney
        for i in range(8):
            box(x + 14 - i * 2, y - 37 - i * 3, 4 + i // 2, 3, "ffffff")
        box(x + 10, y - 34, 6, 17, "763543")
        box(x + 9, y - 36, 8, 3, "bc5141")
        box(x + 9, y - 37, 8, 2, "ffffff")
        box(x - 19, y - 16, 42, 17, "502e39")
        for i in range(4):
            box(x - 18, y - 14 + i * 4, 39, 3, "984538")
            box(x - 18, y - 14 + i * 4, 20, 3, "c6653e")
        for i in [-16, -2, 8, 16]:
            box(x + i - 1, y - 12, 7, 9, "482e3b")
            box(x + i, y - 11, 5, 7, "ffad47")
            box(x + i, y - 11, 5, 4, "ffed91")
            box(x + i + 2, y - 11, 1, 7, "87403b")
            box(x + i, y - 8, 5, 1, "87403b")
            box(x + i - 1, y - 4, 7, 1, "fff8df")
        box(x - 10, y - 12, 7, 13, "392d39")
        box(x - 9, y - 11, 5, 11, "aa3c33")
        box(x - 8, y - 10, 3, 4, "ffdc6d")
        box(x - 9, y - 4, 1, 1, "ffd658")
        for i in range(17):
            box(x - 7 - i, y - 32 + i, 2 * i + 1, 1, "8f4034" if i % 3 else "622d35")
            box(x - 7 + i, y - 32 + i, 19, 1, "c24436" if i % 3 else "a03232")
            box(x - 9 - i, y - 32 + i, 4, 1, "491f2e")
            box(x - 8 + i, y - 32 + i, 5, 1, "491f2e")
            box(x - 10 - i, y - 35 + i, 5, 3, "ffffff")
            box(x - 7 + i, y - 34 + i, 5, 3, "ecf9ff")
            box(x - 7 + i, y - 35 + i, 20 if i < 3 else 3, 2, "ffffff")
        box(x - 5, y - 18, 33, 2, "552638")
        box(x + 9, y - 21, 19, 3, "e9f8ff")
        box(x - 9, y - 21, 5, 4, "ffcd5f")
        box(x - 7, y - 22, 1, 6, "622d35")
        box(x - 20, y, 44, 2, "fbffff")

    cabin(438, 96)
    for x in range(w):
        y = int(98 + 3 * sin(x * 0.033) + 3 * sin(x * 0.011))
        box(x, y, 1, 25, "f6fcff")
        box(x, y + 3, 1, 1, "e4f3fe")
        if x % 7 == 0:
            box(x, y + 7 + rng.randrange(6), rng.randrange(2, 8), 1, "ccdfef")
    for i in range(19):
        box(int(430 + sin(i * 0.28) * 8) - i // 2, 97 + i, 4 + i, 1, "abcce1")
    for x in list(range(372, 422, 8)) + list(range(468, 512, 8)):
        box(x, 94, 3, 10, "753d37")
        box(x - 1, 93, 5, 2, "ffffff")
        box(x, 97, 8, 2, "864338")
        box(x, 96, 8, 1, "e9f8ff")
    for x in [10, 34, 59, 93, 113, 157, 238, 324, 493, 545, 562, 592, 623, 640]:
        tall = min(
            89, round(24 + 65 * (abs(320 - x) / 320) ** 4 * rng.uniform(0.58, 1.15))
        )
        base = rng.randrange(102, 115)
        box(x - 12, base - 1, 25, 2, "adcbe0")
        pine(x, base, tall, ("133646", "1a5262"), True)
    for x in range(w):
        y = int(112 + sin(x * 0.042) * 2 + sin(x * 0.017) * 2)
        box(x, y, 1, 10, "d9eafa")
        box(x, y + 2, 1, 10, "ffffff")
    for i in range(190):
        x, y = rng.randrange(w), rng.randrange(25, 110)
        box(x, y, 1, 1, "ffffff")

    # The sign points along the path to the cabin.
    box(352, 91, 3, 15, "784332")
    box(343, 87, 21, 13, "44283a")
    box(344, 88, 19, 11, "97503a")
    box(342, 86, 23, 2, "ffffff")
    box(349, 90, 2, 7, "ffefc1")
    for row in range(7):
        box(357 - abs(row - 3), 90 + row, 2, 1, "ffefc1")

    def chunk(k, data):
        return pack(">I", len(data)) + k + data + pack(">I", zlib.crc32(k + data))

    raw = b"".join(
        b"\0" + b"".join(bytes.fromhex(c + "ff") if c else bytes(4) for c in row)
        for row in rows
    )
    dest.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
