"""Draws the icons of the web version (docs/studio/offline.md) and of the app: a road with a bend, on green, with a start line. Nothing in it is from the game.

    python tools/site/icons.py

Writes crates/tmds-app/web/icon-*.png and crates/tmds-app/icon.ico, which are in the repository. Needs Pillow.
"""

import math
import os

from PIL import Image, ImageDraw

WEB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "tmds-app", "web")
# Drawn so many times as large, for smooth edges.
FINE = 4
GROUND, GROUND_2 = (34, 110, 74), (28, 94, 63)
ROAD, EDGE, LINE = (44, 48, 58), (244, 245, 247), (255, 201, 60)


def road(t):
    """The middle of the road, from the lower left to the upper right, in parts of the picture."""
    p = [(0.27, 1.12), (0.27, 0.30), (0.73, 0.70), (0.73, -0.12)]
    k = [(1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t**2, t**3]
    return sum(a * x for a, (x, _) in zip(k, p)), sum(a * y for a, (_, y) in zip(k, p))


def draw(size, safe=1.0):
    """`safe`: how much of the picture is seen for sure. Android cuts icons into any shape."""
    n = size * FINE
    im = Image.new("RGB", (n, n), GROUND)
    d = ImageDraw.Draw(im)
    for i in range(-8, 9, 2):
        x = n * i / 8
        d.polygon([(x, 0), (x + n / 8, 0), (x + n / 8 + n / 2, n), (x + n / 2, n)], fill=GROUND_2)
    at = lambda p: tuple(n * (0.5 + (c - 0.5) * safe) for c in p)
    dots = [at(road(i / 2000)) for i in range(-200, 2201)]
    for width, colour in ((0.300, EDGE), (0.250, ROAD)):
        r = n * width * safe / 2
        for x, y in dots:
            d.ellipse((x - r, y - r, x + r, y + r), fill=colour)
    # The dashes in the middle.
    for i in range(7, 20, 2):
        # Its two sides, as one shape: pieces of a line would have gaps where they meet.
        half = n * 0.014 * safe
        left, right = [], []
        for k in range(41):
            t = (i + k / 40) / 20
            (x, y), (x2, y2) = at(road(t)), at(road(t + 1e-4))
            along = math.atan2(y2 - y, x2 - x)
            left.append((x - half * math.sin(along), y + half * math.cos(along)))
            right.append((x + half * math.sin(along), y - half * math.cos(along)))
        d.polygon(left + right[::-1], fill=LINE)
    # The start line: three rows of squares across the road.
    t = 0.155
    (x, y), (x2, y2) = at(road(t)), at(road(t + 0.01))
    along = math.atan2(y2 - y, x2 - x)
    side = n * 0.250 * safe / 6
    u, v = (math.cos(along), math.sin(along)), (-math.sin(along), math.cos(along))
    for row in range(2):
        for column in range(-3, 3):
            corners = [(row, column), (row + 1, column), (row + 1, column + 1), (row, column + 1)]
            where = [(x + side * (a * u[0] + b * v[0]), y + side * (a * u[1] + b * v[1])) for a, b in corners]
            d.polygon(where, fill=EDGE if (row + column) % 2 else (20, 22, 27))
    return im.resize((size, size), Image.LANCZOS)


def rounded(im):
    n = im.width * FINE
    mask = Image.new("L", (n, n), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, n - 1, n - 1), radius=n * 0.2, fill=255)
    im = im.convert("RGBA")
    im.putalpha(mask.resize(im.size, Image.LANCZOS))
    return im


if __name__ == "__main__":
    for name, im in {
        "icon-192": rounded(draw(192)),
        "icon-512": rounded(draw(512)),
        "icon-maskable-512": draw(512, 0.8),
        # An iPhone rounds it itself.
        "icon-180": draw(180),
    }.items():
        path = os.path.join(WEB, name + ".png")
        im.save(path, optimize=True)
        print(name, os.path.getsize(path), "bytes")
    # Each size drawn for itself: a small one made out of a large one is a blur.
    first, *others = [rounded(draw(n)) for n in (256, 64, 48, 32, 24, 20, 16)]
    path = os.path.join(WEB, "..", "icon.ico")
    first.save(path, sizes=[i.size for i in (first, *others)], append_images=others)
    print("icon.ico", os.path.getsize(path), "bytes")
