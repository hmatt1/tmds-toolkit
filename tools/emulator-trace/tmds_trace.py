"""Traces the real TrackMania DS, step by step, in a private copy of the melonDS workbench.

    python tmds_trace.py state   --track StadiumA1 --out StadiumA1.state
    python tmds_trace.py run     --state StadiumA1.state --inputs "a:600" --out trace.jsonl
    python tmds_trace.py compare one.jsonl two.jsonl

How it works, the trace format and what each value means: docs/studio/emulator-trace.md. Windows, standard library only.
"""
import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import struct
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from puzzle_blocks import PuzzleEditor, parse_blocks  # noqa: E402
from workbench import Workbench, WorkbenchError  # noqa: E402

ROM_SHA1 = "cb3d7bc711edd63b3a079375bbab719d8f6f1ade"
# melonDS hashes the image it runs, in which it has changed the secure area: not the file's hash
IMAGE_SHA1 = "94fc15cb837682743569049a63100c0c18aa4adb"

BUTTONS = ("a", "b", "x", "y", "l", "r", "start", "select", "up", "down", "left", "right")

# ---------------------------------------------------------------- where things are in the game's memory (USA ROM)

ADDRESSES_VERSION = 2
ADDRESSES = {
    "step": 0x01fff43c,             # start of LocalPlayer::update: once per race step, right after the physics; r0 player, r1 frames
    "local_player_vtable": 0x0212d370,
    "input": 0x020e54c0,            # pointers to the game's objects
    "pad_input": 0x027e0ba4,
    "race_track": 0x0212e598,
    "race_hud": 0x0212e5c0,
    "track_scene": 0x027e0bb8,
    "progression": 0x020ffd2c,
    "race_setup": 0x020ffc58,
}
# the game's save tables: profile in use, then 16 bytes for each table; a profile's first one holds the next race's time of day
SAVE_TABLES, PROFILE_TIME_OF_DAY, SETUP_TIME_OF_DAY = 0x020f361c, 0xA4, 0x24
TIMES_OF_DAY = ("sunrise", "day", "sunset")
PLAYER_SIZE, CAR_SIZE, GEARBOX_SIZE, WHEEL_SIZE, WHEELS = 0xF8, 0x3FC, 0x78, 0x48, 4
PLAYER_CAR = 0xB4
CAR_WHEELS, CAR_GEARBOX, CAR_ROOF_REST = 0x244, 0x308, 0x3F9
SCENE_BALLOON = 0xFC           # 0 to 2, drawn at random when a race is loaded: which balloon (or zeppelin) carries its raised pieces
TRACK_PIECE_COUNT, TRACK_PIECES, TRACK_CURRENT, TRACK_NEAR = 0x5C, 0x60, 0x21A0, 0x23A0
TRACK_STATE, TRACK_REPLAY_MODE, TRACK_RETRIES = 0x58, 0x24A4, 0x24B0
STATE_LAPS_LEFT, STATE_CHECKPOINTS, STATE_SIZE = 0x1C, 0x40, 0x44
SETUP_MODE, SETUP_ENVIRONMENT, SETUP_GROUP, SETUP_NUMBER = 0x10, 0x20, 0x28, 0x2C

# name: (offset, struct format). fx32 values stay raw: 0x1000 is 1.0
CAR_FIELDS = {
    "position": (0xF8, "<3i"), "on_ground": (0x104, "B"), "wheel_on_ground": (0x106, "4B"), "landed": (0x214, "B"),
    "forward_speed": (0x220, "<i"), "side_speed": (0x224, "<i"), "velocity": (0x228, "<3i"), "speed": (0x234, "<i"),
    "steering": (0x250, "<i"), "angular_velocity": (0x264, "<3i"), "time": (0x274, "<i"), "power_slide": (0x2E4, "<i"),
    "throttle": (0x2E8, "<i"), "brake": (0x2EC, "<i"), "steer_input": (0x2F0, "<i"), "frame_count": (0x2FC, "<i"),
    "collided": (0x30C, "B"), "frames_in_air": (0x334, "<i"), "on_speed_boost": (0x368, "B"), "on_speed_trap": (0x369, "B"),
    "on_loop": (0x36A, "B"), "on_half_loop": (0x36B, "B"), "at_bounds": (0x36C, "B"), "drift_energy": (0x3D8, "<i"),
}
GEARBOX_FIELDS = {"gear": (0x34, "<i"), "rpm": (0x44, "<i")}
WHEEL_SURFACE = 0x44


def decode(data, fields):
    out = {}
    for name, (offset, fmt) in fields.items():
        values = struct.unpack_from(fmt, data, offset)
        out[name] = values[0] if len(values) == 1 else list(values)
    return out


def u32(data, offset=0):
    return struct.unpack_from("<I", data, offset)[0]


# ---------------------------------------------------------------- buttons

def parse_inputs(text):
    """'a:300 a+left:40 -:10' to [(buttons, frames)]; '-' is no button, '#' starts a comment."""
    out = []
    for item in re.sub(r"#.*", "", text).split():
        m = re.fullmatch(r"([a-z+]+|-):(\d+)", item)
        buttons = [] if m and m[1] == "-" else m[1].split("+") if m else [""]
        if any(b not in BUTTONS for b in buttons) or int(m[2]) == 0:
            raise ValueError("'%s' is not BUTTONS:FRAMES, such as a+left:40 or -:10" % item)
        out.append((buttons, int(m[2])))
    if not out:
        raise ValueError("no inputs")
    return out


def load_inputs(text):
    """parse_inputs for the text itself or for a file that holds it."""
    if os.path.isfile(text):
        with open(text, encoding="utf-8") as f:
            text = f.read()
    return parse_inputs(text)


def format_inputs(inputs):
    return " ".join("%s:%d" % ("+".join(b) or "-", n) for b, n in inputs)


def begins_at(text):
    """The update of the countdown with which a list of buttons begins, if its file says so ('# begins at update 0')."""
    if os.path.isfile(text):
        with open(text, encoding="utf-8") as f:
            m = re.search(r"^# begins at update (\d+)\s*$", f.read(), re.M)
            return int(m[1]) if m else None
    return None


def update_of(step):
    """Which update of the race a trace's first step is: the car's counter begins with the 16 in which it settles."""
    return step["frame_count"] - 17


def boot(bench):
    """Boots the ROM and makes sure that it is the game we know, run by the interpreter."""
    bench.call("game.boot", path=bench.rom)
    status = bench.wait_paused()
    if status["rom_sha1"] != IMAGE_SHA1 or status["jit_enabled"]:
        raise WorkbenchError("unexpected image %s or JIT %s" % (status["rom_sha1"], status["jit_enabled"]))


# ---------------------------------------------------------------- one trace

class Tracer:
    def __init__(self, bench):
        self.bench = bench
        self.connection = bench.connection
        self.where = None       # the addresses found at the last step, read again at every step
        self.base_frame = 0
        self.steps = []
        self.pieces = self.balloon = None

    def _find(self, player):
        """Follows the pointers from the player and the game's globals."""
        b = self.bench
        if b.word(player) != ADDRESSES["local_player_vtable"]:
            raise WorkbenchError("no local player at %08x: is this state in a race?" % player)
        car = b.word(player + PLAYER_CAR)
        wheel_list, wheel_count = struct.unpack("<2I", b.read(car + CAR_WHEELS, 8))
        if wheel_count != WHEELS:
            raise WorkbenchError("the car at %08x has %d wheels" % (car, wheel_count))
        w = {"player": player, "car": car, "gearbox": b.word(car + CAR_GEARBOX), "wheel_list": wheel_list,
             "wheels": struct.unpack("<4I", b.read(wheel_list, 16))}
        for name in ("input", "pad_input", "race_track", "race_hud"):
            w[name] = b.word(ADDRESSES[name])
        self.where = w

    def _read_step(self, player):
        w = self.where
        read = lambda addr, size: ("memory.read", {"addr": addr, "size": size})  # noqa: E731
        calls = [read(w["player"], PLAYER_SIZE), read(w["car"], CAR_SIZE), read(w["gearbox"], GEARBOX_SIZE),
                 read(w["wheel_list"], 16)] + [read(a, WHEEL_SIZE) for a in w["wheels"]]
        calls += [read(ADDRESSES[n], 4) for n in ("input", "pad_input", "race_track", "race_hud")]
        calls += [read(w["input"] + 4, 4), read(w["pad_input"] + 4, 3), read(w["race_track"] + TRACK_CURRENT, 4),
                  read(w["race_track"] + TRACK_NEAR, 20), read(w["race_hud"] + 0x150, 0x12)]
        data = [bytes.fromhex(r["hex"]) for r in self.connection.calls(calls)]
        return data if player == w["player"] and self._same(data) else None

    def _same(self, data):
        """Whether what was read belongs together: the pointers in it lead to where it was read."""
        w = self.where
        return (u32(data[0]) == ADDRESSES["local_player_vtable"] and u32(data[0], PLAYER_CAR) == w["car"]
                and u32(data[1], CAR_GEARBOX) == w["gearbox"] and struct.unpack_from("<2I", data[1], CAR_WHEELS) == (w["wheel_list"], WHEELS)
                and struct.unpack("<4I", data[3]) == w["wheels"]
                and [u32(d) for d in data[8:12]] == [w[n] for n in ("input", "pad_input", "race_track", "race_hud")])

    @staticmethod
    def _ranges():
        """The same reads as expressions for the emulator's run.trace, and the counts of the race behind them."""
        car, track, hud = "[r0+0x%x]" % PLAYER_CAR, "[0x%x]" % ADDRESSES["race_track"], "[0x%x]" % ADDRESSES["race_hud"]
        wheels = "[%s+0x%x]" % (car, CAR_WHEELS)
        out = [("r0", PLAYER_SIZE), (car, CAR_SIZE), ("[%s+0x%x]" % (car, CAR_GEARBOX), GEARBOX_SIZE), (wheels, 16)]
        out += [("[%s+%d]" % (wheels, 4 * i), WHEEL_SIZE) for i in range(WHEELS)]
        out += [("0x%x" % ADDRESSES[n], 4) for n in ("input", "pad_input", "race_track", "race_hud")]
        out += [("[0x%x]+4" % ADDRESSES["input"], 4), ("[0x%x]+4" % ADDRESSES["pad_input"], 3), ("%s+0x%x" % (track, TRACK_CURRENT), 4),
                ("%s+0x%x" % (track, TRACK_NEAR), 20), (hud + "+0x150", 0x12)]
        out += [("%s+0x%x" % (track, TRACK_RETRIES), 4), ("[%s+0x%x]" % (track, TRACK_STATE), STATE_SIZE), ("%s+0x%x" % (track, TRACK_REPLAY_MODE), 4)]
        return [{"addr": address, "size": size} for address, size in out]

    def _read_pieces(self):
        b, track = self.bench, self.where["race_track"]
        self.balloon = b.word(b.word(ADDRESSES["track_scene"]) + SCENE_BALLOON)
        count = b.word(track + TRACK_PIECE_COUNT)
        addresses = struct.unpack("<%dI" % count, b.read(track + TRACK_PIECES, 4 * count))
        self.piece_index = {a: i for i, a in enumerate(addresses)}
        self.pieces = []
        for a in addresses:
            piece = b.read(a, 0xC0)
            self.pieces.append({"id": u32(piece), "cell": list(struct.unpack_from("<3i", piece, 0x34)), "rotation": piece[0x9C]})

    def _step(self):
        status = self.connection.call("status.get")
        info = status["break_info"]
        if info["pc"] != ADDRESSES["step"] or info["cpu"] != "arm9":
            raise WorkbenchError("stopped at %08x, not at a race step" % info["pc"])
        player, frames = status["registers"][0]["r"][:2]
        data = self._read_step(player) if self.where else None
        if data is None:
            self._find(player)
            data = self._read_step(player)
            if data is None:
                raise WorkbenchError("the game's pointers do not agree with each other")
        if self.pieces is None:
            self._read_pieces()
        self._note(data, frames, status["frame"] - self.base_frame)

    def _note(self, data, frames, frame):
        """Adds a step, made of what _read_step or run.trace has read."""
        player_data, car, gearbox = data[:3]
        wheels = data[4:8]
        keys, pad, current, near, hud = data[12:17]
        near = struct.unpack("<5I", near)
        piece = lambda a: self.piece_index[a] if a else None  # noqa: E731
        step = {"step": len(self.steps), "frame": frame, "frames": frames}
        step["keys"], step["keys_previous"] = struct.unpack("<2H", keys)
        step["pad"] = list(struct.unpack("<BBb", pad))
        step["started"] = player_data[0xE6]
        step["finish_time"] = u32(player_data, 0xA8)
        step["clock"], step["clock_running"] = struct.unpack_from("<i", hud)[0], hud[0x11]
        step["current_piece"] = piece(u32(current))
        step["near_pieces"] = [piece(a) for a in near]
        step.update(decode(car, CAR_FIELDS))
        step.update(decode(gearbox, GEARBOX_FIELDS))
        step["wheel_surfaces"] = [struct.unpack_from("<i", w, WHEEL_SURFACE)[0] for w in wheels]
        step["car"], step["gearbox"], step["wheels"] = car.hex(), gearbox.hex(), [w.hex() for w in wheels]
        if data[17:]:
            step["retries"], step["laps_left"] = u32(data[17]), struct.unpack_from("<i", data[18], STATE_LAPS_LEFT)[0]
            step["checkpoints"], step["replay_mode"] = u32(data[18], STATE_CHECKPOINTS), u32(data[19])
        self.steps.append(step)

    def run(self, state, inputs, pictures=None, picture_frames=()):
        b, c = self.bench, self.connection
        b.wait_paused()
        b.call("state.load", path=os.path.abspath(state))
        self.base_frame = b.wait_paused()["frame"]
        c.call("events.subscribe", events=["breakpoint_hit"])
        c.events.clear()
        b.call("breakpoint.set", kind="exec", addr=ADDRESSES["step"])
        try:
            sent = 0
            for buttons, frames in split_inputs(inputs, picture_frames):
                # one call per stretch, always from pause to pause: then a stretch is exactly its number of frames
                call = c.send([("input.send", {"buttons": buttons, "frames": frames, "capture": False})])[0]
                while c.wait(call, "breakpoint_hit") is not None:
                    self._step()
                    # its reply would come 30 ms late: a call without an id gets none
                    c.notify("execution.control", action="resume")
                reply = c.result(call)
                if reply["overridden"] or reply["interrupted"]:
                    raise WorkbenchError("somebody pressed a button or paused the emulator: this trace is worthless")
                sent += frames
                frame = b.wait_paused()["frame"] - self.base_frame
                if frame != sent:
                    raise WorkbenchError("%d frames were sent, the emulator is at %d" % (sent, frame))
                if sent in picture_frames:
                    shots(b, pictures, "step%05d" % self.steps[-1]["step"])
        finally:
            if b.process.running():
                b.call("breakpoint.clear", id=-1)
        self.check()

    def run_by_update(self, state, inputs):
        """Like run, but the counts are updates of the race, not frames: the buttons change as an update begins, for the next one.

        So a drive stays the same drive where the game drops a frame. X and Y reach the game once per frame: where it makes two
        updates in one, the second can't be the first to see them.
        """
        b = self.bench
        b.wait_paused()
        b.call("breakpoint.clear", id=-1)
        played = [{"buttons": buttons, "count": count} for buttons, count in inputs]
        updates = sum(i["count"] for i in played)
        # one call plays everything, which can take a quarter of an hour
        self.connection.sock.settimeout(3600)
        reply = b.call("run.trace", state=os.path.abspath(state), inputs=played, advance="hit", addr=ADDRESSES["step"],
                       ranges=self._ranges(), max_frames=2 * updates + 3600)
        b.wait_paused()
        if reply["overridden"] or reply["end"] != "inputs":
            raise WorkbenchError("the drive was not played to its end (%s)" % ("somebody pressed a button" if reply["overridden"] else reply["end"]))
        for hit in reply["hits"]:
            data = [bytes.fromhex(d) for d in hit["data"]]
            if self.where is None:
                self._find(hit["r"][0])
                self._read_pieces()
            if hit["r"][0] != self.where["player"] or not self._same(data):
                raise WorkbenchError("the game's pointers do not agree with each other in step %d" % len(self.steps))
            self._note(data, hit["r"][1], hit["frame"])
        self.check()

    def check(self):
        """What must hold in every trace, whatever was driven."""
        if not self.steps:
            raise WorkbenchError("no race step ran")
        for a, b in zip(self.steps, self.steps[1:]):
            # placing the car (a restart or respawn) starts its counters again
            if b["frame_count"] != a["frame_count"] + 1 and b["frame_count"] > a["frame_count"]:
                raise WorkbenchError("steps are missing after step %d" % a["step"])
            if b["frame_count"] == a["frame_count"] + 1 and b["time"] != a["time"] + 0x44:
                raise WorkbenchError("the car's time did not move by one step after step %d" % a["step"])
            if b["frame"] < a["frame"]:
                raise WorkbenchError("the frame counter went back after step %d" % a["step"])


def refuse_existing(*paths):
    """Before the work starts, so that it isn't lost to a name that is taken."""
    for path in paths:
        if path and os.path.lexists(path):
            raise WorkbenchError("%s exists already: give another name" % path)


def create(path, mode):
    """Opens a new file; one that appeared since refuse_existing is left alone too."""
    try:
        return open(path, mode.replace("w", "x"), **({} if "b" in mode else {"encoding": "ascii", "newline": "\n"}))
    except FileExistsError:
        raise WorkbenchError("%s exists already: give another name" % path) from None


def split_inputs(inputs, at):
    """The same inputs, with a stretch ending at each of these frames: a picture can only be taken between two."""
    done, out = 0, []
    for buttons, frames in inputs:
        for cut in sorted(f for f in at if done < f < done + frames):
            out.append((buttons, cut - done))
            frames, done = frames - (cut - done), cut
        out.append((buttons, frames))
        done += frames
    return out


def parse_frames(text):
    """'60,200-260/10' to a set of frames."""
    out = set()
    for item in filter(None, text.replace(" ", "").split(",")):
        m = re.fullmatch(r"(\d+)(?:-(\d+)/(\d+))?", item)
        if not m or m[3] == "0":
            raise ValueError("'%s' is not a frame such as 60, or a stretch such as 200-260/10" % item)
        out.update(range(int(m[1]), int(m[2]) + 1, int(m[3])) if m[2] else [int(m[1])])
    return out


def sha1_file(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha1").hexdigest()


def write_trace(path, tracer, state, inputs):
    header = {
        "format": "tmds-emulator-trace", "version": 1, "rom_sha1": ROM_SHA1,
        "state": os.path.splitext(os.path.basename(state))[0], "state_sha1": sha1_file(state),
        "inputs": format_inputs(inputs), "addresses_version": ADDRESSES_VERSION,
        "addresses": {k: "%08x" % v for k, v in ADDRESSES.items()},
        "found": {k: ["%08x" % x for x in v] if isinstance(v, tuple) else "%08x" % v for k, v in tracer.where.items()},
        "balloon_variant": tracer.balloon, "pieces": tracer.pieces, "steps": len(tracer.steps),
    }
    with create(path, "w") as f:
        for line in [header] + tracer.steps:
            f.write(json.dumps(line, separators=(",", ":")) + "\n")


def read_trace(path):
    with open(path, encoding="ascii") as f:
        lines = [json.loads(line) for line in f]
    if not lines or lines[0].get("format") != "tmds-emulator-trace" or lines[0].get("version") != 1:
        raise ValueError("%s is not a trace of version 1" % path)
    return lines[0], lines[1:]


def steps_sha1(steps):
    """A hash of the steps alone: the same for every state of the same race, which differ in the clock and the saved time."""
    return hashlib.sha1("".join(json.dumps(s, separators=(",", ":")) + "\n" for s in steps).encode("ascii")).hexdigest()


def ranges(steps, test):
    """The stretches of steps for which test is true, as 'first-last'."""
    out = []
    for s in steps:
        if test(s):
            if out and out[-1][1] == s["step"] - 1:
                out[-1][1] = s["step"]
            else:
                out.append([s["step"], s["step"]])
    return ["%d-%d" % tuple(r) if r[0] != r[1] else str(r[0]) for r in out]


def summary(steps):
    """What happened in a trace, from the car's own flags."""
    # about 100 steps after the finish the game shows the replay: the step function still runs, the physics doesn't
    replay = next((b["step"] for a, b in zip(steps, steps[1:]) if a["finish_time"] and not b["finish_time"]), None)
    steps = steps[:replay]
    driving = [s for s in steps if s["started"]]
    flown, landings = 0, []
    for s in driving:
        if s["landed"] and flown >= 8:      # the wheels lose the ground for a few steps on bumps too
            landings.append("%d (after %d steps)" % (s["step"], flown))
        flown = s["frames_in_air"]
    placed = [b for a, b in zip(steps, steps[1:]) if b["frame_count"] < a["frame_count"]]
    out = {
        "steps": len(steps), "started at": driving[0]["step"] if driving else None,
        "top speed": round(max(s["speed"] for s in steps) / 4096, 2),
        "crash": ranges(driving, lambda s: s["collided"]), "boost": ranges(driving, lambda s: s["on_speed_boost"]),
        "loop": ranges(driving, lambda s: s["on_loop"]), "half loop": ranges(driving, lambda s: s["on_half_loop"]),
        "bounds": ranges(driving, lambda s: s["at_bounds"]), "landing": landings,
        "speed trap": ranges(driving, lambda s: s["on_speed_trap"]),
        "resting on the roof": ranges(driving, lambda s: s["car"][2 * CAR_ROOF_REST:][:2] != "00"),
        "retries at the end": steps[-1].get("retries"),
        "respawn": [str(s["step"]) for s in placed if s["started"]], "restart": [str(s["step"]) for s in placed if not s["started"]],
        "finish": next(("step %d, %.3f s" % (s["step"], s["finish_time"] / 4096) for s in steps if s["finish_time"]), None),
        "replay from": replay,
    }
    return {k: v for k, v in out.items() if v not in (None, [])}


# ---------------------------------------------------------------- the menus

ENVIRONMENTS = ("Stadium", "Desert", "Rally")
GROUPS = "ABCDEF"


RACE, PUZZLE, PLATFORM = 1, 7, 8        # the game's race modes
MODES = {"Platform": PLATFORM, "Puzzle": PUZZLE}
FLAG_BUTTON = 244, 12                   # the editor's button that tests a track, on the touch screen


def parse_track(name):
    """(mode, environment or None, group, number)"""
    m = re.fullmatch(r"(Stadium|Desert|Rally)([A-F])([1-5])|(Platform|Puzzle)([A-E])([1-3])", name)
    if not m:
        raise ValueError("'%s' is not a track such as StadiumA1, RallyF5, PlatformB2 or PuzzleE3" % name)
    if m[4]:
        return MODES[m[4]], None, GROUPS.index(m[5]), int(m[6]) - 1
    return RACE, ENVIRONMENTS.index(m[1]), GROUPS.index(m[2]), int(m[3]) - 1


def shots(bench, folder, name):
    if folder:
        os.makedirs(folder, exist_ok=True)
        r = bench.call("screen.capture", screen="both")
        for side in ("top", "bottom"):
            with open(os.path.join(folder, "%s_%s.png" % (name, side)), "wb") as f:
                f.write(base64.b64decode(r[side + "_png"]))


def frames_to_race(bench, limit=1500):
    """How many frames can go by from here before the one with the race's first update."""
    c = bench.connection
    c.call("events.subscribe", events=["breakpoint_hit"])
    c.events.clear()
    bench.call("breakpoint.set", kind="exec", addr=ADDRESSES["step"])
    try:
        for frame in range(limit):
            call = c.send([("input.send", {"buttons": [], "frames": 1, "capture": False})])[0]
            hit = False
            while c.wait(call, "breakpoint_hit") is not None:
                hit = True
                c.notify("execution.control", action="resume")
            c.result(call)
            bench.wait_paused()
            if hit:
                return frame
    finally:
        bench.call("breakpoint.clear", id=-1)
    raise WorkbenchError("no race began within %d frames" % limit)


def make_state(bench, track, out, pictures=None, wait=0, alone=False, time_of_day="sunrise", blocks=()):
    """From a fresh save through the menus to the countdown of a race, against all three medal ghosts or none.

    Platform and puzzle tracks have no menu of ghosts. Their state is taken just before update 0 of the countdown. blocks: what is
    placed in a puzzle before that, by hand (puzzle_blocks.py).
    """
    mode, environment, group, number = parse_track(track)
    b = bench

    def press(button, wait=60, times=1):
        for _ in range(times):
            b.hold([button], 5)
            b.hold([], wait)

    b.hold([], 750)                         # logos
    if group or number == 4 or mode != RACE:
        # the game's own cheat for locked tracks (it also turns saving off), before the menu that shows the locks
        cheats = b.word(ADDRESSES["progression"]) + 4
        b.call("memory.write", addr=cheats, hex=struct.pack("<I", b.word(cheats) | 2).hex())
    if mode != RACE:
        # platform and puzzle have a lock of their own, which the cheat leaves alone: the game's switch that unlocks everything
        b.call("memory.write", addr=b.word(ADDRESSES["progression"]), hex="01")
    press("a"), press("a", 90)              # select a profile, enter a name
    if mode == RACE:
        press("start", 90), press("a", 90, 3)   # name, save, solo, race: the difficulties
        press("down", 20, group), press("a")
        press("down", 20, environment), press("a")
    else:
        press("start", 90), press("a", 90, 2)   # name, save, solo: race, platform, puzzle
        press("down", 20, 1 if mode == PLATFORM else 2), press("a", 90)
        press("down", 20, group), press("a", 90)
    press("down", 20, number)
    shots(b, pictures, track + "_menu")
    # the game goes by the profile, not by the track's file: sunrise, day, sunset, and so on with every race that is started
    tables = b.word(SAVE_TABLES)
    profile = b.word(tables + 4 + 16 * 3 * b.read(tables + 2, 1)[0])
    b.call("memory.write", addr=profile + PROFILE_TIME_OF_DAY, hex=struct.pack("<I", TIMES_OF_DAY.index(time_of_day)).hex())
    if wait:
        # the balloon is drawn at random, seeded with the time since boot as the race begins to load. Without waiting, that is the
        # same time in every run
        b.hold([], wait)
    if mode == RACE:
        press("a", 500)                     # loads the race and shows the opponents
        if alone:
            press("down", 20, 4)            # all, gold, silver, bronze, none
        shots(b, pictures, track + "_opponents")
        press("a", 20)                      # the countdown begins
        shots(b, pictures, track + "_countdown")
    else:
        b.hold(["a"], 5)                    # loads the track; platform goes on into the countdown by itself
        if mode == PUZZLE:
            b.hold([], 420)
            shots(b, pictures, track + "_editor")
            if blocks:
                editor = PuzzleEditor(b)
                editor.place_all(blocks)
                b.hold([], 60)
                shots(b, pictures, track + "_built")
                print("placed %d blocks; the game has left: %r" % (len(blocks), editor.left()))
            for _ in range(6):              # the game tests the track as it is, with nothing placed as it is given
                b.call("input.send", buttons=[], frames=1, touch=dict(zip("xy", FLAG_BUTTON)), capture=False)
                b.wait_paused()
        before = os.path.join(b.folder, "before.state")
        b.call("state.save", path=before)
        frames = frames_to_race(b)
        b.call("state.load", path=before)
        b.wait_paused()
        if frames > 1:
            b.hold([], frames - 1)
    setup = b.word(ADDRESSES["race_setup"])
    found = tuple(b.word(setup + o) for o in (SETUP_MODE, SETUP_ENVIRONMENT, SETUP_GROUP, SETUP_NUMBER))
    if found != (mode, found[1] if environment is None else environment, group, number):
        raise WorkbenchError("the menus led to mode %d, environment %d, group %d, track %d, not to %s" % (*found, track))
    if b.word(setup + SETUP_TIME_OF_DAY) != TIMES_OF_DAY.index(time_of_day):
        raise WorkbenchError("the race is not at " + time_of_day)
    b.wait_paused()
    # it gets its name only once it is proven to be in the countdown: the race starts from it
    unproven = os.path.join(b.folder, "unproven.state")
    b.call("state.save", path=unproven)
    tracer = Tracer(b)
    tracer.run(unproven, [([], 200)])
    first = next((s["step"] for s in tracer.steps if s["started"]), None)
    if first is None or first < 100:
        raise WorkbenchError("the state is not in the countdown (the race starts at step %s)" % first)
    if mode != RACE and update_of(tracer.steps[0]) != 0:
        raise WorkbenchError("the state is at update %d of the countdown, not before it" % update_of(tracer.steps[0]))
    with open(unproven, "rb") as source, create(out, "wb") as target:
        shutil.copyfileobj(source, target)
    return first, tracer.balloon


# ---------------------------------------------------------------- command line

def compare(one, two):
    (header1, steps1), (header2, steps2) = read_trace(one), read_trace(two)
    for key in sorted(set(header1) | set(header2)):
        if header1.get(key) != header2.get(key):
            print("header: %s differs" % key)
            if key in ("state_sha1", "inputs", "steps"):
                print("  %s\n  %s" % (header1.get(key), header2.get(key)))
    for a, b in zip(steps1, steps2):
        if a != b:
            print("step %d is the first that differs:" % a["step"])
            for key in a:
                if a[key] != b.get(key):
                    x, y = a[key], b.get(key)
                    if key in ("car", "gearbox"):
                        x, y = bytes.fromhex(x), bytes.fromhex(y)
                        x = y = "words at " + " ".join("%x" % i for i in range(0, len(x), 4) if x[i:i + 4] != y[i:i + 4])
                    print("  %s: %s\n  %s  %s" % (key, x, " " * len(key), y))
            return 1
    if len(steps1) != len(steps2):
        print("the first %d steps are identical, then one trace ends" % min(len(steps1), len(steps2)))
        return 1
    print("identical: all %d steps%s" % (len(steps1), "" if header1 == header2 else " (the headers differ)"))
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    state = commands.add_parser("state", help="go through the menus to a race and save a state in its countdown")
    state.add_argument("--track", required=True, help="a track, such as StadiumA1, RallyC4, PlatformB2 or PuzzleA1")
    state.add_argument("--pictures", help="save pictures of the menus to this folder")
    state.add_argument("--alone", action="store_true", help="without the medal ghosts, for pictures; their engines are still heard")
    state.add_argument("--time-of-day", choices=TIMES_OF_DAY, default="sunrise", help="a new profile's first race is at sunrise")
    state.add_argument("--blocks", help="what is placed in a puzzle first: ID:X,Y,Z:TURNS ..., or a file with a line '# blocks ...'")
    state.add_argument("--wait", type=int, default=0, help="frames to wait before the race is loaded: another moment can draw another balloon")
    run = commands.add_parser("run", help="play buttons from a state and write what the car did in every step")
    run.add_argument("--state", required=True)
    run.add_argument("--inputs", required=True, help="BUTTONS:FRAMES ..., such as 'a:300 a+left:40 -:10', or a file with that")
    run.add_argument("--by-update", action="store_true", help="the counts are updates of the race, not frames: for drives that must stay the same where the game drops a frame")
    run.add_argument("--roll-on", type=int, default=0, metavar="N", help="hold nothing for N more after --inputs, such as 140 to see what follows the finish")
    run.add_argument("--pictures", help="save pictures to this folder: of the end, or of --picture-frames")
    run.add_argument("--picture-frames", default="", help="take them after these frames, such as '60,120,200-260/10' (every 10th of a stretch)")
    for p in (state, run):
        p.add_argument("--out", required=True)
        p.add_argument("--melonds", default=os.environ.get("TMDS_MELONDS"), help="melonDS.exe, a portable build of the workbench (TMDS_MELONDS)")
        p.add_argument("--rom", default=os.environ.get("TMDS_ROM"), help="your ROM (TMDS_ROM)")
        p.add_argument("--port", type=int, default=47960, help="this port and the next are used")
    both = commands.add_parser("compare", help="compare two traces; the exit code is 0 when all steps are identical")
    both.add_argument("one")
    both.add_argument("two")
    a = parser.parse_args()
    if a.command == "compare":
        return compare(a.one, a.two)
    if not a.melonds or not a.rom:
        parser.error("give --melonds and --rom, or set TMDS_MELONDS and TMDS_ROM")
    refuse_existing(a.out)
    if sha1_file(a.rom) != ROM_SHA1:
        parser.error("this is not TrackMania DS (USA)")
    if a.command == "state":
        blocks = parse_blocks(a.blocks) if a.blocks else ()
        if blocks and parse_track(a.track)[0] != PUZZLE:
            parser.error("--blocks are for puzzles")
        parse_track(a.track)
    else:
        inputs = load_inputs(a.inputs)
        picture_frames = parse_frames(a.picture_frames)
        if a.roll_on > 0:
            inputs.append(([], a.roll_on))
        if picture_frames and not a.pictures:
            parser.error("--picture-frames needs --pictures")
        if picture_frames and a.by_update:
            parser.error("--picture-frames are frames: they don't go with --by-update")
    folder = tempfile.mkdtemp(prefix="tmds-trace-")
    try:
        with Workbench(a.melonds, a.rom, os.path.join(folder, "emulator"), a.port, a.command == "state") as bench:
            boot(bench)
            if a.command == "state":
                first, balloon = make_state(bench, a.track, a.out, a.pictures, a.wait, a.alone, a.time_of_day, blocks)
                print("%s: the race starts at step %d of this state, balloon variant %d" % (a.out, first, balloon))
            else:
                tracer = Tracer(bench)
                begin = time.perf_counter()
                if a.by_update:
                    tracer.run_by_update(a.state, inputs)
                else:
                    tracer.run(a.state, inputs, a.pictures, picture_frames)
                seconds = time.perf_counter() - begin
                if not picture_frames:
                    shots(bench, a.pictures, os.path.splitext(os.path.basename(a.out))[0])
                write_trace(a.out, tracer, a.state, inputs)
                begin, wanted = update_of(tracer.steps[0]), begins_at(a.inputs)
                if wanted is not None and wanted != begin:
                    print("  WARNING: the buttons are made for a state at update %d of the countdown, this one is at %d" % (wanted, begin))
                print("%s: %d steps in %.1f s (%.0f a second)" % (a.out, len(tracer.steps), seconds, len(tracer.steps) / seconds))
                print("  sha1 of the steps: " + steps_sha1(tracer.steps))
                for name, value in summary(tracer.steps).items():
                    print("  %s: %s" % (name, ", ".join(value) if isinstance(value, list) else value))
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (WorkbenchError, ValueError, OSError) as error:
        sys.exit("error: %s" % error)
