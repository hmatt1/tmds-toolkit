"""Takes the pictures of README and guide again, all at once, and puts them into docs/images (docs/development.md, "The pictures in README and guide").

    python tools/pictures.py [--pack TRIES.ghostpack] [--only NAME]

`TMDS_ROM` names the game. `--pack` is a training on a track of the game, for the picture `tries`; it is in no repository, and without it that picture stays as it is. The app paints them without
a window (`write_guide_pictures` in crates/tmds-app/src/guide_pictures.rs): in an empty library of its own, with drives that it drives itself and a save that is made up. **Look at each of them before
you commit it.** Needs Pillow and a graphics card.
"""

import argparse
import os
import subprocess
import sys
import tempfile

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
IMAGES = os.path.join(ROOT, "docs", "images")
NAMES = [
    "drive", "drive-finish", "home", "tracks", "library", "physics", "ghosts", "line-speed", "many-ghosts", "editor", "build", "your-tracks", "cars", "blocks",
    "sounds", "tries",
]  # fmt: skip
SIZE = (1280, 800)


def without_the_window(im):
    """Only what is drawn in 3D: from the middle on until there is the window's own colour."""
    w, h = im.size
    colour = im.getpixel((3, h // 2))
    left = next(x for x in range(w) if im.getpixel((x, h // 2)) != colour)
    right = next(x for x in reversed(range(w)) if im.getpixel((x, h // 2)) != colour)

    def is_outside(y):
        row = [im.getpixel((x, y)) for x in range(left, right, 7)]
        return row.count(colour) > 0.8 * len(row)

    top = next(y for y in range(h // 2, 0, -1) if is_outside(y)) + 1
    bottom = next(y for y in range(h // 2, h) if is_outside(y))
    return im.crop((left, top, right + 1, bottom))


def made(file, name):
    im = Image.open(file).convert("RGB")
    if name == "tries":
        im = without_the_window(im)
        return im.resize((SIZE[0], round(im.height * SIZE[0] / im.width)), Image.Resampling.LANCZOS)
    if im.size != SIZE:
        sys.exit(f"{name}: {im.size}, and not {SIZE}")
    return im


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--pack", help="the tries of a training")
    p.add_argument("--only", choices=NAMES, help="only this one")
    a = p.parse_args()
    if not os.environ.get("TMDS_ROM"):
        sys.exit("TMDS_ROM is not set: these are pictures of the game")
    names = [a.only] if a.only else NAMES
    if not a.pack and "tries" in names:
        names = [n for n in names if n != "tries"]
        print("no --pack: tries.png stays as it is")
    if not names:
        return
    with tempfile.TemporaryDirectory() as folder:
        env = {**os.environ, "TMDS_RENDER_DIR": folder, "TMDS_RENDER_ONLY": a.only or "", "TMDS_REQUIRE_GPU": "1", "PACK": os.path.abspath(a.pack) if a.pack else ""}
        command = ["cargo", "test", "--locked", "-p", "tmds-app", "--features", "review-renders", "--", "--include-ignored", "--exact", "app::review_renders::guide_pictures::write_guide_pictures"]
        done = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8")
        there = [n for n in names if os.path.isfile(os.path.join(folder, n + ".png"))]
        if done.returncode or there != names:
            sys.exit(f"{done.stdout[-3000:]}\n{done.stderr[-2000:]}\nmissing: {sorted(set(names) - set(there))}. Nothing was changed")
        # All of them are good before the first one is changed.
        for name, im in [(n, made(os.path.join(folder, n + ".png"), n)) for n in names]:
            to = os.path.join(IMAGES, name + ".png")
            # 256 colours are enough, and under a third of the size. They are spread over all that there are, so that the few pixels of a scale or a button keep theirs: the
            # usual way goes by how many pixels have a colour, and turned a green into a blue.
            im.quantize(256, method=Image.Quantize.MAXCOVERAGE, kmeans=3).save(to, optimize=True)
            print(f"{name}.png  {im.width} x {im.height}  {os.path.getsize(to) / 1000:.0f} KB")
    print("Look at each of them before you commit it: no path, no name of a computer, nothing of a person.")


if __name__ == "__main__":
    main()
