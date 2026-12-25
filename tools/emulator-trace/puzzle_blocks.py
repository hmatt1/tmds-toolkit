"""Builds in the game's puzzle editor, as a person would: a block is dragged from the bar with the stylus, turned with L and the pad, and let go.

Nothing is written into the game's memory. It is only read, to see where the block hangs before it is let go, and what the game has made of it.
"""
import math
import os
import re
import struct

from workbench import WorkbenchError

# the game's pointers to the editor's objects (USA ROM), and where things are in them (src/editor/track_editor.h, src/overlay2 of the decompilation)
EDITOR_GRID, EDITOR_UI, APPLICATION = 0x0212e674, 0x0212e240, 0x020f35e0
UI_FOLDER, EDITOR_TARGET, EDITOR_CURSOR, EDITOR_NEW_PIECE = 0x140, 0x70, 0x9C, 0x104
FOLDER_COUNT, FOLDER_SCROLL, FOLDER_IDS, FOLDER_STOCK = 0x08, 0x09, 0x14, 0x50
PIECE_CELL, PIECE_ROTATION, PIECE_SIZE = 0x34, 0x9C, 0xC0
SLOTS, CELL, LEVEL, GROUND = 127, 32 * 4096, 8 * 4096, 0x59A
BAR_X, BAR_Y = (38, 71, 104, 137, 170), 174


def parse_blocks(text):
    """'2:8,0,14:1 1:8,0,11:0' to [(id, (x, y, z), turns)]; also a file with such a line that begins with '# blocks'."""
    if os.path.isfile(text):
        with open(text, encoding="utf-8") as f:
            m = re.search(r"^# blocks (.*)$", f.read(), re.M)
        if not m:
            raise ValueError("%s has no line '# blocks ...'" % os.path.basename(text))
        text = m[1]
    out = []
    for item in text.split():
        m = re.fullmatch(r"(\d+):(\d+),(\d+),(\d+):([0-3])", item)
        if not m or max(int(m[i]) for i in (2, 3, 4)) > 19:
            raise ValueError("'%s' is not ID:X,Y,Z:TURNS, such as 2:8,0,14:1" % item)
        out.append((int(m[1]), (int(m[2]), int(m[3]), int(m[4])), int(m[5])))
    if not out:
        raise ValueError("no blocks")
    return out


class PuzzleEditor:
    """The editor of a puzzle that is on the screen."""

    def __init__(self, bench):
        self.b = bench

    def _ui(self):
        return self.b.word(EDITOR_UI)

    def _editor(self, offset, fmt):
        return struct.unpack(fmt, self.b.read(self.b.word(self._ui()) + offset, struct.calcsize(fmt)))

    def _piece(self, address):
        d = self.b.read(address, PIECE_SIZE)
        return struct.unpack_from("<i", d)[0], struct.unpack_from("<3i", d, PIECE_CELL), d[PIECE_ROTATION]

    def blocks(self):
        """What stands there, in the game's order: [(id, (x, y, z), turns)]."""
        slots = struct.unpack("<%dI" % SLOTS, self.b.read(self.b.word(EDITOR_GRID), 4 * SLOTS))
        return [self._piece(p) for p in slots if p]

    def _bar(self):
        d = self.b.read(self.b.word(self._ui() + UI_FOLDER), 0x5A)
        return d[FOLDER_COUNT], d[FOLDER_SCROLL], struct.unpack_from("<10h", d, FOLDER_IDS), d[FOLDER_STOCK:FOLDER_STOCK + 10]

    def left(self):
        """How many of each block the game still gives: {id: count}."""
        _, _, ids, stock = self._bar()
        return {i: n for i, n in zip(ids, stock) if i not in (-1, 255)}

    def _touch(self, x, y, frames, keys=()):
        self.b.wait_paused()
        point = {"x": max(0, min(255, x)), "y": max(0, min(191, y))}
        self.b.call("input.send", buttons=list(keys), frames=frames, touch=point, capture=False)
        self.b.wait_paused()

    def _button_x(self, block):
        """Where the block's button is on the bar, which shows five, or three and two arrows."""
        for _ in range(12):
            count, scroll, ids, _ = self._bar()
            if block not in ids:
                raise WorkbenchError("the puzzle does not give block %d" % block)
            at = ids.index(block)
            if count <= 5:
                return BAR_X[at]
            at += 1 - scroll
            if 1 <= at <= 3:
                return BAR_X[at]
            self._touch(BAR_X[0] if at < 1 else BAR_X[4], BAR_Y, 4)
            self.b.hold([], 14)
        raise WorkbenchError("the bar does not scroll")

    def _on_screen(self, x, y, z):
        """The point of the touch screen that shows a place, by the game's own camera."""
        camera = self.b.word(self.b.word(self.b.word(APPLICATION) + 4) + 0x28)
        d = self.b.read(camera, 0x64)
        m = [v / 4096 for v in struct.unpack_from("<12i", d, 0x28)]
        up, ahead, eye = m[3:6], m[6:9], m[9:12]
        right = [ahead[1] * up[2] - ahead[2] * up[1], ahead[2] * up[0] - ahead[0] * up[2], ahead[0] * up[1] - ahead[1] * up[0]]
        way = [p - e for p, e in zip((x, y, z), eye)]
        dot = lambda a, b: sum(p * q for p, q in zip(a, b))  # noqa: E731
        half = math.tan(math.radians(struct.unpack_from("<i", d, 0x58)[0] / 4096) / 2)
        far = dot(way, ahead)
        return round(128 + 128 * dot(way, right) / far / (half * 4 / 3)), round(96 - 96 * dot(way, up) / far / half)

    def _cell_on_screen(self, x, z):
        return self._on_screen(x * 32, self._editor(EDITOR_CURSOR, "<3i")[1] / 4096, z * 32)

    def _look_at(self, x, z):
        """Moves the camera with the pad until the cell is about in the middle."""
        for _ in range(400):
            tx, _, tz = self._editor(EDITOR_TARGET, "<3i")
            dx, dz = x * 32 - tx / 4096, z * 32 - tz / 4096
            keys = (["right" if dx > 0 else "left"] if abs(dx) > 24 else []) + (["down" if dz > 0 else "up"] if abs(dz) > 24 else [])
            if not keys:
                return
            self.b.hold(keys, 3)
            self.b.hold([], 1)
            if self._editor(EDITOR_TARGET, "<3i") == (tx, _, tz):
                return      # the edge

    def place(self, block, cell, turns):
        """Whether the game has taken it. False if it has refused it, or gives none."""
        self._look_at(cell[0], cell[2])
        before = self.blocks()
        self._touch(self._button_x(block), BAR_Y, 4)
        self._touch(self._button_x(block), BAR_Y - 24, 4)
        x, y = self._cell_on_screen(cell[0], cell[2])
        self._touch(x, y, 12)
        held = self._editor(EDITOR_NEW_PIECE, "<I")[0]
        if not held:
            self.b.hold([], 24)
            return False
        for _ in range(4):
            if self._piece(held)[2] == turns:
                break
            self._touch(x, y, 3, ("l", "right"))
            self._touch(x, y, 3)
        for _ in range(24):
            level = (self._editor(EDITOR_CURSOR, "<3i")[1] - GROUND) // LEVEL
            if level == cell[1]:
                break
            self._touch(x, y, 3, ("l", "up" if level < cell[1] else "down"))
            self._touch(x, y, 3)
            x, y = self._cell_on_screen(cell[0], cell[2])
            self._touch(x, y, 2)
        # it hangs at its middle: the stylus goes on until its own cell is the one that is meant
        for _ in range(6):
            now = self._piece(held)[1]
            if (now[0], now[2]) == (cell[0], cell[2]):
                break
            cx, _, cz = self._editor(EDITOR_CURSOR, "<3i")
            x, y = self._cell_on_screen(cx / CELL + cell[0] - now[0], cz / CELL + cell[2] - now[2])
            self._touch(x, y, 4)
        meant = (block, tuple(cell), turns)
        if self._piece(held) != meant:
            raise WorkbenchError("the block hangs as %r, not as %r" % (self._piece(held), meant))
        self.b.hold([], 24)
        after = self.blocks()
        if after == before:
            return False
        if meant not in after:
            raise WorkbenchError("the game has made something else of %r" % (meant,))
        return True

    def place_all(self, blocks):
        """All of them, each where nothing is yet. Fails if the game does not take one, or if its order is another one."""
        given, stock = self.blocks(), self.left()
        for b in blocks:
            if not self.place(*b):
                raise WorkbenchError("the game does not take block %d at %r" % (b[0], b[1]))
        if self.blocks() != given + [tuple(b) for b in blocks]:
            raise WorkbenchError("the blocks do not stand there in the order in which they were placed")
        used = {i: sum(b[0] == i for b in blocks) for i in stock}
        if self.left() != {i: n - used[i] for i, n in stock.items()}:
            raise WorkbenchError("the game says that %r are left" % self.left())
