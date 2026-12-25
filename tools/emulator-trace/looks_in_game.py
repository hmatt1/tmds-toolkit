"""Shows blocks with a look of their own in the real game: lifted and painted ones, in a race and in the game's editor.

    python looks_in_game.py prepare --out C:\\scratch\\looks     # copies, saves, tracks and simulated drives; starts no emulator
    python looks_in_game.py run     --out C:\\scratch\\looks     # plays every scene, hidden and silent, and stops by itself

What is to be seen where: docs/studio/own-blocks.md 7.11. Everything goes into the folder --out, which has to be outside of the repository: copies of the game,
pictures and saves are the game's. `run` prepares first if that is not done, leaves out scenes that it has already played, and writes `report.md`: for each scene
what to look for, its pictures on one sheet, and what was read out of the running game. Windows, standard library only.
"""
import argparse
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import zipfile
import zlib

sys.dont_write_bytecode = True
import tmds_trace as T  # noqa: E402
from workbench import Workbench, WorkbenchError  # noqa: E402

REPOSITORY = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
ENVIRONMENTS = {"sta": ("Stadium", 0, "grass"), "des": ("Desert", 1, "desertsand"), "ral": ("Rally", 2, "rallygrass")}
LIGHTS = {"rise": 0, "day": 1, "set": 2}

# ---------------------------------------------------------------- what is built

# copy: {block: (ready shape, painted)}. "game" is the original itself, to compare with
COPIES = {
    "game": {},
    "hills": {"sta/0x02": ("hill", False), "des/0x02": ("hill", False), "ral/0x02": ("hill", False)},
    "paint": {"sta/0x08": ("hill", True), "des/0x08": ("hill", True), "ral/0x4c": ("hill", True)},
}
# what lies in the landscape there, and costs no picture; Rally's own is on its blocks as well
PAINT = {"sta": "grass", "des": "sand", "ral": "grass"}

# number and quarter turns of the blocks of a straight road towards smaller z: start, the plain straight, the other one that is lifted, checkpoint, finish. The boost blocks
# lie as in the game's own tracks: its gold ghosts drive over them in this direction, and so the arrows point ahead
ROADS = {
    "sta": {"S": (0x04, 0), "h": (0x02, 1), "b": (0x08, 2), "C": (0x18, 0), "F": (0x07, 0)},
    "des": {"S": (0x04, 0), "h": (0x02, 1), "b": (0x08, 2), "C": (0x18, 0), "F": (0x07, 0)},
    "ral": {"S": (0x04, 0), "h": (0x02, 1), "C": (0x18, 2), "F": (0x07, 0)},
    "castle": {"S": (0x3A, 0), "h": (0x2D, 1), "b": (0x4C, 1), "C": (0x3D, 0), "F": (0x3B, 0)},
}
TEN = "ShhhhhhChhhhhF"      # eleven straights: each is a hill in the copy "hills"
MIX = "ShbhbbhChbhhbhF"                          # the game's straight beside, before and behind the lifted one
FIRST_Z, X = 17, 8


def road(kind, plan, beside, y=0):
    """[(number, turns, x, y, z)]: the plan along the road, and more of one letter beside it, at these places of the plan."""
    of = ROADS[kind]
    out = [(*of[c], X, y, FIRST_Z - i) for i, c in enumerate(plan)]
    for letter, side, i in beside:
        out.append((*of[letter], X + side, y, FIRST_Z - i))
    return out


THREE = [("h", 1, 3), ("h", -1, 3), ("h", 1, 4)]                 # three hills abreast, and two one behind the other beside two
BESIDE = [("b", 1, 4), ("h", -1, 4), ("b", -1, 5), ("h", 1, 5)]   # lifted ones and the game's in turns


def tracks():
    """name: (environment, light, blocks)"""
    out = {}
    for e in ENVIRONMENTS:
        out["ten-" + e] = (e, "day", road(e, TEN, THREE))
        kind = "castle" if e == "ral" else e
        for light in LIGHTS:
            out["mix-%s-%s" % (e, light)] = (e, light, road(kind, MIX, BESIDE))
        out["air-" + e] = (e, "day", road(kind, MIX, BESIDE, 5))
    return out


HILLS = "Eleven hills in the road, and at the fourth one hills to the left and right. From afar the hills are there already, and do not jump when the car comes near. " \
    "No gap and no line where two of them meet, side by side or one behind the other. The kerbs go over them. Light and shade are as on the game's road."
MIXED = "Hills with a stripe of %s and a boost, and the game's own straight before, behind and beside them. The paint is on the hill from afar as well as near. The arrows of the boost " \
    "point the way the car drives. The painted %s has the light of the road beside it: the landscape has none, only a colour for each time of day, so that can be lighter or yellower. Nothing is white, grey or without a picture. " \
    "The ground around the track is all there."


def scenes():
    """[(name, copy, track, place, what to look for)]"""
    out = []
    for e in ENVIRONMENTS:
        for light in ("day", "set", "rise"):
            out.append(("game-mix-%s-%s" % (e, light), "game", "mix-%s-%s" % (e, light), "race", "The original, to compare with: flat."))
        out.append(("game-ten-" + e, "game", "ten-" + e, "race", "The original, to compare with: flat."))
    for e in ENVIRONMENTS:
        out.append(("hills-" + e, "hills", "ten-" + e, "race", HILLS))
    for e in ENVIRONMENTS:
        look = MIXED % (PAINT[e], PAINT[e])
        for light in ("day", "set", "rise"):
            more = "" if light == "day" else " The hill takes on the light of the time of day, as the straight beside it does."
            out.append(("paint-%s-%s" % (e, light), "paint", "mix-%s-%s" % (e, light), "race", look + more))
        out.append(("air-" + e, "paint", "air-" + e, "race", look + " All of it five cells up, with what the game puts below raised blocks."))
    out.append(("editor-hills-sta", "hills", "ten-sta", "editor", "The hills in the game's editor, and then in its test drive."))
    for e in ENVIRONMENTS:
        text = "The painted hills in the game's editor, beside its own straights: from above, and near from the side. Its bar still shows the old icon. Then in its test drive."
        out.append(("editor-paint-" + e, "paint", "mix-%s-day" % e, "editor", text))
        text = "The same five cells up. No sky between a hill and what is below it: in Rally the pillars stay as high as they were, and the walls of the hill go down to them."
        out.append(("editor-air-" + e, "paint", "air-" + e, "editor", text))
    return out


# ---------------------------------------------------------------- a packed track (docs/formats/custom-tracks.md 1.2)

def packed(environment, light, blocks):
    """With goals that nobody reaches, so that the game lists it for racing at once."""
    value = used = 0

    def put(v, width):
        nonlocal value, used
        value |= (v & ((1 << width) - 1)) << used
        used += width

    for i in range(12):
        put((b"LOOKS" + bytes(7))[i], 8), put(0, 8)
    put(1, 8), put(0, 1), put(0xFF, 8), put(environment, 2), put(light, 2), put(0, 4)
    for v, width in ((26, 7), (12, 4), (25, 5), (12, 5), (0, 6), (12, 6)):
        put(v, width)
    for seconds in (100, 110, 120, 130):
        for byte in (seconds << 12).to_bytes(4, "big"):
            put(byte, 8)
    for _ in range(3):
        put(0xFF, 8)
    put(len(blocks), 7)
    for number, turns, x, y, z in blocks:
        put(number, 8), put(turns, 2), put(x, 6), put(y, 6), put(z, 6)
    return value.to_bytes((used + 7) // 8, "little")


# ---------------------------------------------------------------- preparing, all with the toolkit's own commands

class Tool:
    def __init__(self, exe, rom, out):
        self.exe, self.rom, self.out = exe, rom, out

    def at(self, *names):
        return os.path.join(self.out, *names)

    def __call__(self, *args):
        done = subprocess.run([self.exe, *args], capture_output=True, text=True, encoding="utf-8",
                              creationflags=subprocess.BELOW_NORMAL_PRIORITY_CLASS | subprocess.CREATE_NO_WINDOW)
        if done.returncode:
            raise WorkbenchError("tmds %s: %s" % (" ".join(args[:2]), done.stderr.strip()))
        return done.stdout


def lifted(tmds, folder, block, shape, is_painted):
    """A block as `tmds blocks lift` makes it; a painted one out of the recipe of the first."""
    name = block.replace("/0x", "-")
    out = os.path.join(folder, name + ".tmdsblock")
    if not is_painted:
        tmds("blocks", "lift", "--game", tmds.rom, "--block", block, "--shape", shape, "--name", "Look " + name, "-o", out)
        return out
    plain, recipe = os.path.join(folder, name + "-plain.tmdsblock"), os.path.join(folder, name + ".json")
    tmds("blocks", "lift", "--game", tmds.rom, "--block", block, "--shape", shape, "--name", "Look " + name, "-o", plain)
    with zipfile.ZipFile(plain) as z:
        r = json.loads(z.read("recipe.json"))
    r.pop("made", None)
    # 8 x 8 fields of 4 m: a stripe of the landscape's ground at one side of the road, and a boost in its middle, one field wide and four long. The hill goes up along the road
    heights = r["heights"]
    is_first = heights[0][4] != heights[4][4]
    fields = [[None] * 8 for _ in range(8)]
    for along in range(8):
        for across, what in ((2, PAINT[block[:3]]), (4, "boost" if 2 <= along < 6 else None)):
            a, b = (along, across) if is_first else (across, along)
            fields[a][b] = what
    r["ground"] = {"rule": 1, "fields": fields}
    with open(recipe, "x", encoding="utf-8") as f:
        json.dump(r, f)
    tmds("blocks", "lift", recipe, "--game", tmds.rom, "--name", "Look " + name, "-o", out)
    return out


def prepare(tmds, save):
    """Everything that `run` needs. It is built in a folder of another name first, so that half of it is never taken for all of it."""
    if os.path.exists(tmds.at("ready.json")):
        return
    for old in ("copies", "blocks", "tracks", "saves"):
        shutil.rmtree(tmds.at(old), ignore_errors=True)
        os.makedirs(tmds.at(old))
    ready = {"copies": {}, "tracks": {}}
    for copy, blocks in COPIES.items():
        if not blocks:
            continue
        folder = tmds.at("blocks", copy)
        os.makedirs(folder)
        files = {block: lifted(tmds, folder, block, *how) for block, how in blocks.items()}
        text = tmds("blocks", "into-game", *files.values(), "--game", tmds.rom, "-o", tmds.at("copies", copy + ".nds"))
        with open(tmds.at("copies", copy + ".txt"), "x", encoding="utf-8") as f:
            f.write(text)
        # what the toolkit says of the pictures, to be compared with the game's own numbers
        own = {}
        for e, (name, *_) in ENVIRONMENTS.items():
            m = re.search(r"On a track of your own in %s .*\n(?:  All .*\n)?  They have (\d+) pictures? of your own with (\d+) bytes, and (\d+) for" % name, text)
            own[e] = [int(v) for v in m.groups()] if m else [0, 0, 0]
        ready["copies"][copy] = {"files": files, "own_pictures": own}
        print("copy %s: %d blocks, own pictures %s" % (copy, len(files), own), flush=True)
    empty = tmds.at("saves", "empty.sav")
    listed = re.findall(r"^\s+(\d+)  ", tmds("saves", "show", save), re.M)
    last = save
    for i, slot in enumerate(listed):
        out = empty if i == len(listed) - 1 else tmds.at("saves", "without-%s.sav" % slot)
        tmds("saves", "remove-track", last, slot, "--out", out)
        last = out
    for name, (e, light, blocks) in tracks().items():
        path = tmds.at("tracks", name + ".bin")
        with open(path, "xb") as f:
            f.write(packed(ENVIRONMENTS[e][1], LIGHTS[light], blocks))
        tmds("saves", "add-track", tmds.rom, last, "--out", tmds.at("saves", name + ".sav"), "--packed", path, "--name", "LOOKS", "--date", "2026-12-25 12:00")
        ready["tracks"][name] = {"environment": e, "light": light, "blocks": blocks, "drives": {}}
    # the drive of each scene in the simulation: the game has to be at the finish at the same time, to the last bit
    with open(tmds.at("tracks", "buttons.txt"), "x", encoding="ascii") as f:
        f.write("# begins at update 0\n%s\n" % T.format_inputs(DRIVE))
    for _, copy, track, _, _ in scenes():
        drives = ready["tracks"][track]["drives"]
        if copy not in drives:
            files = ready["copies"][copy]["files"] if COPIES[copy] else {}
            blocks = [a for block in lifted_on(ready["tracks"][track], copy) for a in ("--block", files[block])]
            ghost = tmds.at("tracks", "%s-%s.ghost" % (track, copy))
            j = json.loads(tmds("ghosts", "drive", tmds.rom, tmds.at("tracks", track + ".bin"), tmds.at("tracks", "buttons.txt"), "--packed", *blocks,
                                "--date", "2026-12-25", "--json", "-o", ghost))
            drives[copy] = finish_of(j)
            print("simulated %s on %s: %s" % (track, copy, "finish after %.3f s" % (drives[copy] / 4096) if drives[copy] else "NOT AT THE FINISH"), flush=True)
    with open(tmds.at("ready.json"), "x", encoding="utf-8") as f:
        json.dump(ready, f, indent=1)


def lifted_on(known, copy):
    """Which of the copy's blocks stand on this track."""
    there = {"%s/0x%02x" % (known["environment"], number) for number, *_ in known["blocks"]}
    return [block for block in COPIES[copy] if block in there]


# nothing for a third of the countdown, then full throttle to the end: so it does not matter whether the game leaves out a frame
WAIT = 60
DRIVE = [([], WAIT), (["a"], 2400)]


def finish_of(j):
    """The finish time of a drive as the simulation says it, raw, or None."""
    return j["finish_time_raw"] if j["finished"] else None


# ---------------------------------------------------------------- the running game

PLAYERS, PLAYER_INDEX, FINISH_TIME, STARTED = 0x027E0BB4, 0x34, 0xA8, 0xE6
# the player has its time without the lowest five bits (Player::setFinishTime), the recording has all of it, and so does our simulation
RECORDINGS, RECORDING_NOW, RECORDING_LAST, RECORDING_TIME = 0x020FFC60, 0x10, 0x14, 0xB0
DETAIL = 0x60                  # of a block on the track: 0 near, more for the simple model
GRAPHICS, POLYGONS, OVERFLOW = 0x027E04A0, 0x770, 0x784
TEXTURES = 0x020FC150          # TextureManager*: three counters of bytes, and at 0x18 the 96 places for pictures
PLACES, PICTURE_NAME = 0x60, 8  # a picture has its name behind two words
FLAG = 244, 12
# on the bar of the editor: the folders that lead to the block that is lifted in the copy "paint"
BAR, FOLDERS = 176, {"sta": (38, 105), "des": (38, 138), "ral": (138, 138)}
EVERY = 8                      # a picture after so many frames; in the scenes of the hills after each one, to see the simple model go
IN_RAM = range(0x02000000, 0x02400000)


class Playing:
    """One emulator with one copy of the game and one save."""

    def __init__(self, exe, rom, save, port, folder):
        self.b = Workbench(exe, rom, folder, port, False)
        try:
            shutil.copyfile(save, os.path.join(folder, "rom", "tm.sav"))
            self.b.call("game.boot", path=self.b.rom)
            status = self.b.wait_paused()
            if status["rom_gamecode"] != "CTRE" or status["jit_enabled"]:
                raise WorkbenchError("unexpected game %s or JIT %s" % (status["rom_gamecode"], status["jit_enabled"]))
        except BaseException:
            self.b.close()
            raise
        self.pictures = []

    def press(self, button, wait, times=1):
        for _ in range(times):
            self.b.hold([button], 5)
            self.b.hold([], wait)

    def touch(self, x, y, wait):
        for _ in range(4):
            self.b.call("input.send", buttons=[], frames=1, touch={"x": x, "y": y}, capture=False)
            self.b.wait_paused()
        self.b.hold([], wait)

    def drag(self, a, b, buttons=()):
        for i in range(20):
            x, y = (round(p + (q - p) * i / 19) for p, q in zip(a, b))
            self.b.call("input.send", buttons=list(buttons), frames=1, touch={"x": x, "y": y}, capture=False)
            self.b.wait_paused()
        self.b.hold([], 20)

    def shot(self, folder, name):
        T.shots(self.b, folder, name)
        self.pictures.append(name)

    def player(self):
        """The local player and its car."""
        b, all_ = self.b, self.b.word(PLAYERS)
        for offset in (0, 4, 8):
            players = b.word(all_ + offset)
            if players in IN_RAM:
                p = b.word(players + 4 * b.word(all_ + PLAYER_INDEX))
                if p in IN_RAM and b.word(p) == T.ADDRESSES["local_player_vtable"]:
                    return p, b.word(p + T.PLAYER_CAR)
        raise WorkbenchError("no car: the track was not loaded")

    def blocks(self):
        """What stands on the track, in its order: (number, turns, x, y, z)."""
        b, track = self.b, self.b.word(T.ADDRESSES["race_track"])
        count = b.word(track + T.TRACK_PIECE_COUNT)
        if count > 127:
            raise WorkbenchError("no track is loaded")
        out = []
        for a in struct.unpack("<%dI" % count, b.read(track + T.TRACK_PIECES, 4 * count)):
            d = b.read(a, 0xC0)
            out.append((T.u32(d), d[0x9C], *struct.unpack_from("<3i", d, 0x34)))
        return out

    def in_memory(self):
        """What the game has loaded: bytes of pictures and colours, and the names of all pictures."""
        b = self.b
        manager = b.word(TEXTURES)
        counters = struct.unpack("<3i", b.read(manager, 12))
        places = b.word(manager + 0x18)
        names = []
        for a in struct.unpack("<%dI" % PLACES, b.read(places, 4 * PLACES)):
            if a in IN_RAM:
                names.append(b.read(a + PICTURE_NAME, 16).rstrip(b"\0").decode("latin-1"))
        return {"picture_bytes": counters[0], "colour_bytes": counters[2], "pictures": names}

    def drawn(self):
        """Triangles and squares and corners of the last frame, and whether something was left out."""
        g = self.b.word(GRAPHICS)
        polygons, corners = struct.unpack("<2i", self.b.read(g + POLYGONS, 8))
        return polygons, corners, bool(self.b.read(g + OVERFLOW, 1)[0])

    def finish_time(self, player):
        """In full, as the recording has it. None before the finish."""
        cut = self.b.word(player + FINISH_TIME)
        if not cut:
            return None
        manager = self.b.word(RECORDINGS)
        times = [self.b.word(r + RECORDING_TIME) for r in (self.b.word(manager + RECORDING_NOW), self.b.word(manager + RECORDING_LAST)) if r in IN_RAM]
        return next((t for t in times if t & ~31 == cut), cut)

    def details(self, blocks):
        calls = [("memory.read", {"addr": a + DETAIL, "size": 4}) for a in blocks]
        return [T.u32(bytes.fromhex(r["hex"])) for r in self.b.connection.calls(calls)]

    def drive(self, folder, every=EVERY, seconds=45):
        """Full throttle to the finish. What was drawn at most, where the car was in each picture, and its time.

        switches: the pictures in which a block has its near model for the first time after its simple one, and how far away it is then.
        """
        p, car = self.player()
        track = self.b.word(T.ADDRESSES["race_track"])
        blocks = struct.unpack("<%dI" % self.b.word(track + T.TRACK_PIECE_COUNT), self.b.read(track + T.TRACK_PIECES, 4 * self.b.word(track + T.TRACK_PIECE_COUNT)))
        places = [struct.unpack("<3i", self.b.read(a + 0x28, 12)) for a in blocks]
        frames, most, over, way, switches, before = 0, [0, 0], 0, [], [], None
        while frames < seconds * 60:
            self.b.hold(["a"], every)
            frames += every
            polygons, corners, is_over = self.drawn()
            most, over = [max(most[0], polygons), max(most[1], corners)], over + is_over
            name = "%04d" % frames
            # of the countdown only a few
            if self.b.read(p + STARTED, 1)[0] or frames % (5 * EVERY) == 0:
                self.shot(folder, name)
            at = [v / 4096 for v in struct.unpack("<3i", self.b.read(car + 0xF8, 12))]
            way.append([name, *(round(v, 1) for v in at)])
            now = self.details(blocks)
            for i, (a, b) in enumerate(zip(before or now, now)):
                if a and not b:
                    switches.append([name, i, round(((places[i][0] / 4096 - at[0]) ** 2 + (places[i][2] / 4096 - at[2]) ** 2) ** 0.5)])
            before = now
            if self.b.word(p + FINISH_TIME):
                break
        return {"finish_raw": self.finish_time(p), "switches": switches, "polygons": most[0], "corners": most[1], "frames_with_too_much": over, "car": way}

    def menu(self):
        self.b.hold([], 750)                              # logos
        self.press("a", 60), self.press("a", 120)         # the profile

    def race(self, folder):
        """Solo > Custom, the only track, to just before its first update."""
        self.menu()
        self.press("a", 90), self.press("down", 30, 4), self.press("a", 90)
        self.shot(folder, "0000-list")
        self.b.hold(["a"], 5)
        before = os.path.join(self.b.folder, "before.state")
        self.b.call("state.save", path=before)
        frames = T.frames_to_race(self.b)
        self.b.call("state.load", path=before)
        self.b.wait_paused()
        self.b.hold([], frames - 1)

    def editor(self, folder, environment):
        """Editor > Load, the only track, the folder with the block, a look around, and the flag."""
        self.menu()
        self.press("down", 30), self.press("a", 90), self.press("down", 30), self.press("a", 120)
        self.press("a", 630)
        self.shot(folder, "0000-editor")
        for x in FOLDERS[environment]:
            self.touch(x, BAR, 40)
        self.shot(folder, "0000-folder")
        # nearer, down to the ground, and round to the side of the road
        self.drag((244, 92), (244, 62)), self.drag((120, 100), (120, 70), "l"), self.drag((120, 90), (60, 90), "l")
        for i, (buttons, frames) in enumerate(((["up"], 1), (["up"], 25), (["l", "up"], 25), (["up"], 20))):
            self.b.hold(buttons, frames), self.b.hold([], 20)
            self.shot(folder, "0000-side-%d" % (i + 1))
        self.touch(*FLAG, 420)


def play(scene, tmds, ready, exe, port, running):
    """One scene: its pictures, and what the game says of itself."""
    name, copy, track, place, _ = scene
    known = ready["tracks"][track]
    rom = tmds.rom if copy == "game" else tmds.at("copies", copy + ".nds")
    folder = tmds.at("pictures", name)
    shutil.rmtree(folder, ignore_errors=True)
    temporary = tempfile.mkdtemp(prefix="tmds-looks-")
    try:
        game = Playing(exe, rom, tmds.at("saves", track + ".sav"), port, os.path.join(temporary, "emulator"))
        running.append(game.b)
        try:
            if place == "race":
                game.race(folder)
            else:
                game.editor(folder, known["environment"])
            b, out = game.b, {}
            if place == "race":
                b.hold([], WAIT)
            out["blocks_as_built"] = sorted(game.blocks()) == sorted(tuple(p) for p in known["blocks"])
            setup = b.word(T.ADDRESSES["race_setup"])
            out["time_of_day"] = b.word(setup + T.SETUP_TIME_OF_DAY)
            out.update(game.in_memory())
            out.update(game.drive(folder, 1 if track.startswith("ten-") and place == "race" else EVERY))
            out["pictures_taken"] = game.pictures
            return out
        finally:
            running.clear()
            game.b.close()
    finally:
        shutil.rmtree(temporary, ignore_errors=True)


# ---------------------------------------------------------------- judging what was read

def judge(scene, got, ready, results):
    """[(is it so, sentence)]: what can be told without a look at the pictures."""
    name, copy, track, place, _ = scene
    known, out = ready["tracks"][track], []
    e = known["environment"]
    out.append((got["blocks_as_built"], "the track's blocks are the ones that were built"))
    if place == "race":
        out.append((got["time_of_day"] == LIGHTS[known["light"]], "time of day %d, wanted %d" % (got["time_of_day"], LIGHTS[known["light"]])))
        want = known["drives"][copy]
        out.append((got["finish_raw"] == want, "finish at %s, in the simulation at %s (4096 are a second)" % (got["finish_raw"], want)))
    else:
        out.append((got["finish_raw"] is not None, "the test drive of the editor reaches the finish"))
    own = [p for p in got["pictures"] if p.startswith("own_")]
    count, size, colours = ready["copies"][copy]["own_pictures"][e] if lifted_on(known, copy) else (0, 0, 0)
    out.append((len(set(own)) == count, "own pictures in the game's memory: %d, the toolkit says %d" % (len(set(own)), count)))
    out.append((ENVIRONMENTS[e][2] in [p.lower() for p in got["pictures"]], "the landscape's ground is loaded"))
    out.append((len(got["pictures"]) < PLACES, "%d of the %d places for pictures are taken" % (len(got["pictures"]), PLACES)))
    plain = results.get("game-mix-%s-%s" % (e, known["light"]))
    if plain and copy != "game" and place == "race":
        more = got["picture_bytes"] - plain["picture_bytes"], got["colour_bytes"] - plain["colour_bytes"]
        # each time of day has a sky of its own, so only the same one can be compared. Four colours are counted by the game with 8 bytes, and take 16
        out.append((more[0] == size and more[1] <= colours, "%d bytes of pictures and %d of colours more than the original, the toolkit says %d and at most %d" % (*more, size, colours)))
    out.append((got["frames_with_too_much"] == 0, "at most %d triangles and squares (2048) and %d corners (6144) in a picture; %d pictures with too much" % (
        got["polygons"], got["corners"], got["frames_with_too_much"])))
    return out


# ---------------------------------------------------------------- pictures on one sheet

def read_png(path):
    """(width, height, rows of RGB). Eight bits a channel, without interlacing."""
    with open(path, "rb") as f:
        d = f.read()
    at, data, head = 8, b"", None
    while at < len(d):
        size, kind = struct.unpack_from(">I4s", d, at)
        body = d[at + 8:at + 8 + size]
        head = struct.unpack(">2I5B", body) if kind == b"IHDR" else head
        data += body if kind == b"IDAT" else b""
        at += 12 + size
    w, h, depth, colour, _, _, interlaced = head
    if depth != 8 or colour not in (2, 6) or interlaced:
        raise ValueError("a form of PNG that is not read here")
    n = 3 if colour == 2 else 4
    raw, long, last, rows = zlib.decompress(data), w * n, bytearray(w * n), []
    for y in range(h):
        kind, row = raw[y * (long + 1)], bytearray(raw[y * (long + 1) + 1:(y + 1) * (long + 1)])
        if kind == 1:
            for i in range(n, long):
                row[i] = (row[i] + row[i - n]) & 255
        elif kind == 2:
            row = bytearray((a + b) & 255 for a, b in zip(row, last))
        elif kind == 3:
            for i in range(long):
                row[i] = (row[i] + ((row[i - n] if i >= n else 0) + last[i]) // 2) & 255
        elif kind == 4:
            for i in range(long):
                a, b, c = row[i - n] if i >= n else 0, last[i], last[i - n] if i >= n else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                row[i] = (row[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        last = row
        if n == 4:
            rgb = bytearray(3 * w)
            for k in range(3):
                rgb[k::3] = row[k::4]
            rows.append(bytes(rgb))
        else:
            rows.append(bytes(row))
    return w, h, rows


def write_png(path, w, rows):
    def part(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    data = zlib.compress(b"".join(b"\0" + r for r in rows), 6)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">2I5B", w, len(rows), 8, 2, 0, 0, 0)) + part(b"IDAT", data) + part(b"IEND", b""))


def sheet(folder, names, sides, path, across=5, most=30):
    """The pictures in their order, from left to right; of more than `most` of a drive every so many. Returns the names that are on it."""
    first = [n for n in names if n.startswith("0000")]
    names = names[len(first):]
    names = first + names[::-(-len(names) // (most - len(first)))]
    tiles = [read_png(os.path.join(folder, "%s_%s.png" % (n, side))) for n in names for side in sides]
    w, h = tiles[0][0], tiles[0][1]
    across = across - across % len(sides)
    rows = []
    for i in range(0, len(tiles), across):
        line = tiles[i:i + across]
        for y in range(h):
            rows.append(b"".join(t[2][y] + b"\x20\x20\x20" * 4 for t in line).ljust((w + 4) * 3 * across, b"\x20"))
        rows += [b"\x20" * ((w + 4) * 3 * across)] * 4
    write_png(path, (w + 4) * across, rows)
    return names


def report(tmds, ready, results):
    """Anew after every scene, so that there is one also if the rest never comes."""
    lines = ["# Own looks in the real game", "", "Each sheet goes from left to right, with some of the pictures of a drive at full throttle; all of them, one every %d frames, are in `pictures`." % EVERY, ""]
    bad = 0
    for scene in scenes():
        name, copy, track, place, look = scene
        got = results.get(name)
        lines += ["## %s" % name, "", "Copy `%s`, track `%s`, %s." % (copy, track, "in a race" if place == "race" else "in the game's editor"), "", "**To look for:** " + look, ""]
        if got is None:
            lines += ["*Not played.*", ""]
            continue
        if "failed" in got:
            bad += 1
            lines += ["**FAILED:** " + got["failed"], ""]
            continue
        for is_so, text in judge(scene, got, ready, results):
            bad += not is_so
            lines.append("- %s %s" % ("ok:" if is_so else "**NOT AS EXPECTED:**", text))
        if got.get("switches"):
            lines.append("- From the simple model to the near one: " + ", ".join("%s (block %d, %d m away)" % tuple(s) for s in got["switches"]))
        lines += ["", "![%s](sheets/%s.png)" % (name, name), "", "On it: " + ", ".join(got["on_sheet"]), ""]
    lines[2:2] = ["**%d of %d scenes played, %d things not as expected.** What is seen nobody has judged yet." % (len(results), len(scenes()), bad), ""]
    with open(tmds.at("report.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    return bad


def run(tmds, exe, port, minutes, only):
    with open(tmds.at("ready.json"), encoding="utf-8") as f:
        ready = json.load(f)
    path, results = tmds.at("results.json"), {}
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            results = {k: v for k, v in json.load(f).items() if "failed" not in v}
    os.makedirs(tmds.at("sheets"), exist_ok=True)
    running, end = [], threading.Event()

    def stop():
        # the emulator ends, whatever it is asked just now, and that call says so
        end.set()
        for bench in list(running):
            bench.process.stop()

    clock = threading.Timer(minutes * 60, stop)
    clock.daemon = True
    clock.start()
    try:
        for scene in scenes():
            name, _, _, place, _ = scene
            if name in results or only and name not in only:
                continue
            if end.is_set():
                print("stopped: %g minutes are over" % minutes)
                break
            begin = time.monotonic()
            try:
                got = play(scene, tmds, ready, exe, port, running)
                sides = ("top",) if place == "race" else ("top", "bottom")
                got["on_sheet"] = sheet(tmds.at("pictures", name), got["pictures_taken"], sides, tmds.at("sheets", name + ".png"), 5 if place == "race" else 6)
            except (WorkbenchError, ValueError, OSError, KeyError, struct.error, IndexError) as error:
                if end.is_set():
                    print("stopped in %s: %g minutes are over" % (name, minutes))
                    break
                traceback.print_exc()
                got = {"failed": str(error)}
            results[name] = got
            with open(path + ".new", "w", encoding="utf-8") as f:
                json.dump(results, f, indent=1)
            os.replace(path + ".new", path)
            report(tmds, ready, results)
            print("%s: %s, %.0f s" % (name, "FAILED" if "failed" in got else "%d pictures" % len(got["pictures_taken"]), time.monotonic() - begin), flush=True)
    finally:
        clock.cancel()
    bad = report(tmds, ready, results)
    print("%s: %d of %d scenes, %d things not as expected" % (tmds.at("report.md"), len(results), len(scenes()), bad))
    return 1 if bad or len(results) < len(scenes()) and not only else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("command", choices=("prepare", "run", "list"), help="prepare starts no emulator; list says what there is to see")
    parser.add_argument("--out", help="a folder outside of the repository; about 150 MB")
    parser.add_argument("--rom", default=os.environ.get("TMDS_ROM"), help="your ROM (TMDS_ROM). It is only read")
    parser.add_argument("--tmds", default=os.environ.get("TMDS"), help="the toolkit's program, tmds.exe (TMDS)")
    parser.add_argument("--melonds", default=os.environ.get("TMDS_MELONDS"), help="melonDS.exe, a portable build of the workbench (TMDS_MELONDS)")
    parser.add_argument("--save", default=os.environ.get("TMDS_MADE_UP_SAVE"),
                        help="a save with a profile in which a track was saved once, best a made-up one (TMDS_MADE_UP_SAVE). It is only read, and its tracks are left out")
    parser.add_argument("--port", type=int, default=47960, help="this port and the next are used")
    parser.add_argument("--minutes", type=float, default=45, help="it stops after so many, wherever it is; a later run goes on from there")
    parser.add_argument("--only", nargs="*", help="these scenes")
    a = parser.parse_args()
    if a.command == "list":
        for name, copy, track, place, look in scenes():
            print("%s (copy %s, track %s, %s)\n  %s" % (name, copy, track, place, look))
        return 0
    unknown = set(a.only or ()) - {s[0] for s in scenes()}
    if unknown:
        parser.error("no such scene: " + ", ".join(sorted(unknown)))
    if not a.out or not a.rom or not a.tmds:
        parser.error("give --out, --rom and --tmds")
    out = os.path.realpath(a.out)
    if os.path.normcase(os.path.commonprefix([out + os.sep, REPOSITORY + os.sep])) == os.path.normcase(REPOSITORY + os.sep):
        parser.error("--out has to be outside of the repository: what goes there is the game's")
    if T.sha1_file(a.rom) != T.ROM_SHA1:
        parser.error("this is not TrackMania DS (USA)")
    os.makedirs(out, exist_ok=True)
    tmds = Tool(a.tmds, a.rom, out)
    if not os.path.exists(tmds.at("ready.json")):
        if not a.save:
            parser.error("give --save")
        prepare(tmds, a.save)
    if a.command == "prepare":
        print("ready: %s. No emulator was started." % out)
        return 0
    if not a.melonds:
        parser.error("give --melonds")
    return run(tmds, a.melonds, a.port, a.minutes, a.only)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (WorkbenchError, ValueError, OSError) as error:
        sys.exit("error: %s" % error)
