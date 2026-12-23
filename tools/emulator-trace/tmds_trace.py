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
from workbench import Workbench, WorkbenchError  # noqa: E402

ROM_SHA1 = "cb3d7bc711edd63b3a079375bbab719d8f6f1ade"
# melonDS hashes the image it runs, in which it has changed the secure area: not the file's hash
IMAGE_SHA1 = "94fc15cb837682743569049a63100c0c18aa4adb"

BUTTONS = ("a", "b", "x", "y", "l", "r", "start", "select", "up", "down", "left", "right")

# ---------------------------------------------------------------- where things are in the game's memory (USA ROM)

ADDRESSES_VERSION = 1
ADDRESSES = {
    "step": 0x01fff43c,             # start of LocalPlayer::update: once per race step, right after the physics; r0 player, r1 frames
    "local_player_vtable": 0x0212d370,
    "input": 0x020e54c0,            # pointers to the game's objects
    "pad_input": 0x027e0ba4,
    "race_track": 0x0212e598,
    "race_hud": 0x0212e5c0,
    "progression": 0x020ffd2c,
    "race_setup": 0x020ffc58,
}
PLAYER_SIZE, CAR_SIZE, GEARBOX_SIZE, WHEEL_SIZE, WHEELS = 0xF8, 0x3FC, 0x78, 0x48, 4
PLAYER_CAR = 0xB4
CAR_WHEELS, CAR_GEARBOX = 0x244, 0x308
TRACK_PIECE_COUNT, TRACK_PIECES, TRACK_CURRENT, TRACK_NEAR = 0x5C, 0x60, 0x21A0, 0x23A0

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


def format_inputs(inputs):
    return " ".join("%s:%d" % ("+".join(b) or "-", n) for b, n in inputs)


# ---------------------------------------------------------------- one trace

class Tracer:
    def __init__(self, bench):
        self.bench = bench
        self.connection = bench.connection
        self.where = None       # the addresses found at the last step, read again at every step
        self.base_frame = 0
        self.steps = []
        self.pieces = None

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
        same = (player == w["player"] and u32(data[0]) == ADDRESSES["local_player_vtable"] and u32(data[0], PLAYER_CAR) == w["car"]
                and u32(data[1], CAR_GEARBOX) == w["gearbox"] and struct.unpack_from("<2I", data[1], CAR_WHEELS) == (w["wheel_list"], WHEELS)
                and struct.unpack("<4I", data[3]) == w["wheels"]
                and [u32(d) for d in data[8:12]] == [w[n] for n in ("input", "pad_input", "race_track", "race_hud")])
        return data if same else None

    def _read_pieces(self):
        b, track = self.bench, self.where["race_track"]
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
        player_data, car, gearbox = data[:3]
        wheels = data[4:8]
        keys, pad, current, near, hud = data[12:]
        near = struct.unpack("<5I", near)
        piece = lambda a: self.piece_index[a] if a else None  # noqa: E731
        step = {"step": len(self.steps), "frame": status["frame"] - self.base_frame, "frames": frames}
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
        self.steps.append(step)

    def run(self, state, inputs):
        b, c = self.bench, self.connection
        b.wait_paused()
        b.call("state.load", path=os.path.abspath(state))
        self.base_frame = b.wait_paused()["frame"]
        c.call("events.subscribe", events=["breakpoint_hit"])
        c.events.clear()
        b.call("breakpoint.set", kind="exec", addr=ADDRESSES["step"])
        try:
            sent = 0
            for buttons, frames in inputs:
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
        finally:
            if b.process.running():
                b.call("breakpoint.clear", id=-1)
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
        "pieces": tracer.pieces, "steps": len(tracer.steps),
    }
    with open(path, "w", encoding="ascii", newline="\n") as f:
        for line in [header] + tracer.steps:
            f.write(json.dumps(line, separators=(",", ":")) + "\n")


def read_trace(path):
    with open(path, encoding="ascii") as f:
        lines = [json.loads(line) for line in f]
    if not lines or lines[0].get("format") != "tmds-emulator-trace" or lines[0].get("version") != 1:
        raise ValueError("%s is not a trace of version 1" % path)
    return lines[0], lines[1:]


def refuse_existing(*paths):
    """A trace or a state takes minutes to make, and other files may depend on it: none is ever written over."""
    for path in paths:
        if path and os.path.exists(path):
            raise WorkbenchError("%s exists already" % path)


def check_image(status):
    """The emulator runs the image we think it does, and without the JIT."""
    if status["rom_sha1"] != IMAGE_SHA1 or status["jit_enabled"]:
        raise WorkbenchError("unexpected image %s or JIT %s" % (status["rom_sha1"], status["jit_enabled"]))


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
        "respawn": [str(s["step"]) for s in placed if s["started"]], "restart": [str(s["step"]) for s in placed if not s["started"]],
        "finish": next(("step %d, %.3f s" % (s["step"], s["finish_time"] / 4096) for s in steps if s["finish_time"]), None),
        "replay from": replay,
    }
    return {k: v for k, v in out.items() if v not in (None, [])}


# ---------------------------------------------------------------- the menus

ENVIRONMENTS = ("Stadium", "Desert", "Rally")
GROUPS = "ABCDEF"


def parse_track(name):
    m = re.fullmatch(r"(Stadium|Desert|Rally)([A-F])([1-5])", name)
    if not m:
        raise ValueError("'%s' is not a race such as StadiumA1, DesertB3 or RallyF5" % name)
    return ENVIRONMENTS.index(m[1]), GROUPS.index(m[2]), int(m[3]) - 1


def shots(bench, folder, name):
    if folder:
        os.makedirs(folder, exist_ok=True)
        r = bench.call("screen.capture", screen="both")
        for side in ("top", "bottom"):
            with open(os.path.join(folder, "%s_%s.png" % (name, side)), "wb") as f:
                f.write(base64.b64decode(r[side + "_png"]))


def make_state(bench, track, out, pictures=None):
    """From a fresh save through the menus to the countdown of a race, against all opponents."""
    environment, group, number = parse_track(track)
    b = bench

    def press(button, wait=60, times=1):
        for _ in range(times):
            b.hold([button], 5)
            b.hold([], wait)

    b.hold([], 750)                         # logos
    if group or number == 4:
        # the game's own cheat for locked tracks (it also turns saving off), before the menu that shows the locks
        cheats = b.word(ADDRESSES["progression"]) + 4
        b.call("memory.write", addr=cheats, hex=struct.pack("<I", b.word(cheats) | 2).hex())
    press("a"), press("a", 90)              # select a profile, enter a name
    press("start", 90), press("a", 90, 3)   # name, save, solo, race: the difficulties
    press("down", 20, group), press("a")
    press("down", 20, environment), press("a")
    press("down", 20, number)
    shots(b, pictures, track + "_menu")
    press("a", 500)                         # loads the race and shows the opponents
    shots(b, pictures, track + "_opponents")
    press("a", 20)                          # all of them: the countdown begins
    shots(b, pictures, track + "_countdown")
    setup = b.word(ADDRESSES["race_setup"])
    found = b.word(setup + 0x10), b.word(setup + 0x20), b.word(setup + 0x28), b.word(setup + 0x2C)
    if found != (1, environment, group, number):
        raise WorkbenchError("the menus led to mode %d, environment %d, group %d, track %d, not to %s" % (*found, track))
    b.wait_paused()
    b.call("state.save", path=os.path.abspath(out))
    # the proof that it is in the countdown: the race starts from it
    tracer = Tracer(b)
    tracer.run(out, [([], 200)])
    first = next((s["step"] for s in tracer.steps if s["started"]), None)
    if first is None or first < 100:
        os.remove(out)
        raise WorkbenchError("the state is not in the countdown (the race starts at step %s)" % first)
    return first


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
    state.add_argument("--track", required=True, help="a race, such as StadiumA1 or RallyC4")
    state.add_argument("--pictures", help="save pictures of the menus to this folder")
    run = commands.add_parser("run", help="play buttons from a state and write what the car did in every step")
    run.add_argument("--state", required=True)
    run.add_argument("--inputs", required=True, help="BUTTONS:FRAMES ..., such as 'a:300 a+left:40 -:10', or a file with that")
    run.add_argument("--pictures", help="save a picture of the end to this folder")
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
        parse_track(a.track)
    else:
        text = a.inputs
        if os.path.isfile(text):
            with open(text, encoding="utf-8") as f:
                text = f.read()
        inputs = parse_inputs(text)
    folder = tempfile.mkdtemp(prefix="tmds-trace-")
    try:
        with Workbench(a.melonds, a.rom, os.path.join(folder, "emulator"), a.port, a.command == "state") as bench:
            bench.call("game.boot", path=bench.rom)
            check_image(bench.wait_paused())
            if a.command == "state":
                first = make_state(bench, a.track, a.out, a.pictures)
                print("%s: the race starts at step %d of this state" % (a.out, first))
            else:
                tracer = Tracer(bench)
                begin = time.perf_counter()
                tracer.run(a.state, inputs)
                seconds = time.perf_counter() - begin
                shots(bench, a.pictures, os.path.splitext(os.path.basename(a.out))[0])
                write_trace(a.out, tracer, a.state, inputs)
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
