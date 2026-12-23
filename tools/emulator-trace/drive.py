"""Drives a race in the real game along a medal ghost's path and writes the buttons it pressed.

    tmds ghosts show ROM sta/easy/2 bronze --path > path.csv
    python drive.py --state StadiumB3.state --path path.csv --out StadiumB3.txt

The buttons are an ordinary input file: `tmds_trace.py run --inputs StadiumB3.txt` plays them again without this driver.
It is a simple driver, made to reach loops, jumps and checkpoints, not to be fast. Then-actions such as a respawn are
added by hand to the file, or with --then.
"""
import argparse
import csv
import math
import os
import shutil
import struct
import sys
import tempfile

sys.dont_write_bytecode = True
from tmds_trace import (Tracer, boot, create, format_inputs, parse_inputs, refuse_existing, sha1_file, summary,  # noqa: E402
                        write_trace, ADDRESSES, ROM_SHA1)
from workbench import Workbench, WorkbenchError  # noqa: E402

ONE = 4096.0


def read_path(path):
    """[(x, y, z, speed)] of a ghost, from `tmds ghosts show --path`."""
    with open(path, encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(line for line in f if not line.startswith("#")))
    names = {n.split("_")[0]: n for n in rows[0]}
    speed = next(n for n in rows[0] if "kmh" in n)
    return [(float(r[names["x"]]), float(r[names["y"]]), float(r[names["z"]]), float(r[speed]) / 3.6) for r in rows]


class Driver:
    def __init__(self, path, look=1.0, pace=1.0):
        self.path = path
        self.at = 0
        self.look, self.pace = look, pace

    def buttons(self, step):
        """What to press in the next frame, from the car's state after this step."""
        if not step["started"]:
            return ("a",)
        x, y, z = (v / ONE for v in step["position"])
        rows = struct.unpack_from("<9i", bytes.fromhex(step["car"]), 0xD4)
        side, forward = rows[0:3], rows[6:9]
        speed = step["speed"] / ONE

        def distance(i):
            px, py, pz, _ = self.path[i]
            return math.dist((x, y, z), (px, py, pz))

        # the nearest point, looking only a little ahead: a path can cross itself
        window = range(self.at, min(self.at + 90, len(self.path)))
        self.at = min(window, key=distance)
        ahead = self.at
        while ahead < len(self.path) - 1 and distance(ahead) < self.look * (5 + 0.28 * speed):
            ahead += 1
        px, py, pz, _ = self.path[ahead]
        to = (px - x, py - y, pz - z)
        left = sum(a * b for a, b in zip(to, side))         # matrix row 0 points to the car's left
        front = sum(a * b for a, b in zip(to, forward))
        angle = math.atan2(left, front)
        wanted = self.pace * min(p[3] for p in self.path[self.at:ahead + 1])
        out = ["b"] if speed > wanted * 1.12 + 1 else ["a"] if speed < wanted * 1.04 + 1 else []
        if angle > 0.035:
            out.append("left")
        elif angle < -0.035:
            out.append("right")
        return tuple(out)


def drive(bench, state, driver, frames):
    """The trace and the buttons of a drive, one input a frame."""
    tracer, inputs = Tracer(bench), []
    c = bench.connection
    bench.call("state.load", path=os.path.abspath(state))
    tracer.base_frame = bench.wait_paused()["frame"]
    c.call("events.subscribe", events=["breakpoint_hit"])
    bench.call("breakpoint.set", kind="exec", addr=ADDRESSES["step"])
    buttons = ("a",)
    for _ in range(frames):
        call = c.send([("input.send", {"buttons": buttons, "frames": 1, "capture": False})])[0]
        while c.wait(call, "breakpoint_hit") is not None:
            tracer._step()
            c.notify("execution.control", action="resume")
        reply = c.result(call)
        if reply["overridden"] or reply["interrupted"]:
            raise WorkbenchError("somebody pressed a button or paused the emulator")
        bench.wait_paused()
        if inputs and inputs[-1][0] == list(buttons):
            inputs[-1] = (inputs[-1][0], inputs[-1][1] + 1)
        else:
            inputs.append((list(buttons), 1))
        if tracer.steps:
            buttons = driver.buttons(tracer.steps[-1])
            # a ghost's recording goes on for some 99 steps after the finish
            if driver.at >= len(driver.path) - 2 or tracer.steps[-1]["finish_time"]:
                break
    bench.call("breakpoint.clear", id=-1)
    tracer.check()
    return tracer, inputs


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--state", required=True)
    p.add_argument("--path", required=True, help="CSV from `tmds ghosts show ROM TRACK MEDAL --path`")
    p.add_argument("--frames", type=int, default=2400, help="stop after this many frames")
    p.add_argument("--look", type=float, default=1.0, help="how far ahead it steers: less follows the path closer, more is calmer")
    p.add_argument("--pace", type=float, default=1.0, help="speed compared with the ghost's")
    p.add_argument("--then", help="inputs to add to the end of the file, such as 'a+x:3 a:300'")
    p.add_argument("--trace", help="also write the drive's own trace: it must equal the one `run` makes from the buttons")
    p.add_argument("--out", required=True, help="the input file to write")
    p.add_argument("--melonds", default=os.environ.get("TMDS_MELONDS"))
    p.add_argument("--rom", default=os.environ.get("TMDS_ROM"))
    p.add_argument("--port", type=int, default=47960)
    a = p.parse_args()
    if not a.melonds or not a.rom or sha1_file(a.rom) != ROM_SHA1:
        p.error("give --melonds and --rom (TrackMania DS, USA), or set TMDS_MELONDS and TMDS_ROM")
    refuse_existing(a.out, a.trace)
    path = read_path(a.path)
    folder = tempfile.mkdtemp(prefix="tmds-drive-")
    try:
        with Workbench(a.melonds, a.rom, os.path.join(folder, "emulator"), a.port) as bench:
            boot(bench)
            tracer, inputs = drive(bench, a.state, Driver(path, a.look, a.pace), a.frames)
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    if a.trace:
        write_trace(a.trace, tracer, a.state, inputs)
    with create(a.out, "w") as f:
        items = format_inputs(inputs + (parse_inputs(a.then) if a.then else [])).split()
        f.writelines(" ".join(items[i:i + 12]) + "\n" for i in range(0, len(items), 12))
    for name, value in summary(tracer.steps).items():
        print("  %s: %s" % (name, ", ".join(value) if isinstance(value, list) else value))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (WorkbenchError, ValueError, OSError) as error:
        sys.exit("error: %s" % error)
