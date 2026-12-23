"""Logs every sound call of a race in the real game: which sound, volume, pitch and pan, step by step.

    python sound_log.py --state RallyB2.state --inputs cases/rally-finish.txt --out rally-sounds.jsonl

It stops at the entries of the sound library's functions, the last place where the game's own code decides anything:
behind them comes the sound driver. How to read the log: docs/studio/emulator-trace.md. Windows, standard library only.
"""
import argparse
import json
import os
import shutil
import struct
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from tmds_trace import (ADDRESSES, ROM_SHA1, WorkbenchError, boot, create, format_inputs, load_inputs,  # noqa: E402
                        refuse_existing, sha1_file, u32)
from workbench import Workbench  # noqa: E402

# address: (name in the log, names of the arguments after the handle; '-' is left out, 's' before a name: signed)
CALLS = {
    0x02031ac8: ("start", ("archive", "index")),                    # NNS_SndArcPlayerStartSeqArc
    0x02031a80: ("start music", ("sequence",)),                     # NNS_SndArcPlayerStartSeq
    0x02031f50: ("start stream", ("stream", "offset")),             # NNS_SndArcStrmStart
    0x0202ebf0: ("stop", ("fade_frames",)),                         # NNS_SndPlayerStopSeq
    0x0202ec00: ("pause", ("on",)),                                 # NNS_SndPlayerPause
    0x0202ec50: ("fade", ("volume", "frames")),                     # NNS_SndPlayerMoveVolume
    0x0202ecb8: ("volume", ("-", "volume")),                        # NNS_SndPlayerSetTrackVolume
    0x0202ece8: ("pitch", ("-", "s pitch")),                        # NNS_SndPlayerSetTrackPitch
    0x0202ed08: ("pan", ("-", "s pan")),                            # NNS_SndPlayerSetTrackPan
    0x0202ed28: ("tempo", ("ratio",)),                              # NNS_SndPlayerSetTempoRatio
    0x02031f78: ("stream stop", ("fade_frames",)),                  # NNS_SndArcStrmStop
    0x02031f94: ("stream fade", ("volume", "frames")),              # NNS_SndArcStrmMoveVolume
    0x02031fc8: ("stream volume", ("channel", "volume")),           # NNS_SndArcStrmSetChannelVolume
    0x02031ff4: ("stream pan", ("channel", "pan")),                 # NNS_SndArcStrmSetChannelPan
}
# NNSSndSeqPlayer, from the handle's pointer: what plays there. Type 1 is a sequence, 2 one of a sequence archive
PLAYER_TYPE, PLAYER_NUMBER, FROM_ARCHIVE = 0x34, 0x38, 2


def sound_names(rom):
    """({(archive, index): name}, [sequence names], [stream names]) from the symbols of the ROM's SDAT."""
    with open(rom, "rb") as f:
        data = f.read()
    at = data.find(b"SDAT\xff\xfe")
    if at < 0:
        raise WorkbenchError("no sound archive in the ROM")
    symbols = at + u32(data, at + 0x10)

    def text(offset):
        start = symbols + offset
        return data[start:data.index(b"\0", start)].decode("ascii") if offset else ""

    def record(number):
        table = symbols + u32(data, symbols + 8 + 4 * number)
        return table + 4, u32(data, table)

    base, count = record(0)
    sequences = [text(u32(data, base + 4 * i)) for i in range(count)]
    base, count = record(1)
    archives = {}
    for i in range(count):
        name, table = text(u32(data, base + 8 * i)), symbols + u32(data, base + 8 * i + 4)
        for k in range(u32(data, table)):
            archives[i, k] = name.removeprefix("SEQARC_") + "/" + text(u32(data, table + 4 + 4 * k))
    base, count = record(7)
    return archives, sequences, [text(u32(data, base + 4 * i)) for i in range(count)]


class SoundLog:
    def __init__(self, bench, names):
        self.bench, self.names = bench, names
        self.playing = {}       # handle address: number of the play
        self.lines = []
        self.plays = 0
        self.step = -1          # calls before the first step of the race get -1

    def _start(self, handle, sound, known_since):
        self.playing[handle] = self.plays
        self.lines.append({"step": self.step, "play": self.plays, "call": known_since, "sound": sound})
        self.plays += 1

    def _name(self, kind, number, index=0):
        archives, sequences, streams = self.names
        if kind == "archive":
            return archives.get((number, index), "%d/%d" % (number, index))
        table = sequences if kind == "sequence" else streams
        return table[number] if number < len(table) else str(number)

    def call(self, address, registers):
        name, arguments = CALLS[address]
        handle, values = registers[0], registers[1:4]
        if name == "start":
            return self._start(handle, self._name("archive", values[0], values[1]), name)
        if name == "start music":
            return self._start(handle, self._name("sequence", values[0]), "start")
        if name == "start stream":
            return self._start(handle, self._name("stream", values[0]), "start")
        if handle not in self.playing:
            # it was started before the log: the player still knows what it plays
            player = self.bench.word(handle)
            sound = "?"
            if player >> 24 == 2 and not name.startswith("stream"):
                kind = self.bench.read(player + PLAYER_TYPE, 2)[0]
                number, index = struct.unpack("<2H", self.bench.read(player + PLAYER_NUMBER, 4))
                sound = self._name("archive", number, index) if kind == FROM_ARCHIVE else self._name("sequence", number)
            self._start(handle, sound, "was playing")
            # the game's own slot (SoundPlaySlot) goes on behind the handle: volume and pan as last given to the library
            volume, _, pan, _ = struct.unpack("<4b", self.bench.read(handle + 4, 4))
            self.lines[-1].update(volume=volume, pan=pan if pan != -128 else None)
        line = {"step": self.step, "play": self.playing[handle], "call": name}
        for argument, value in zip(arguments, values):
            if argument.startswith("s "):
                argument, value = argument[2:], struct.unpack("<i", struct.pack("<I", value))[0]
            if argument != "-":
                line[argument] = value
        self.lines.append(line)

    def run(self, state, inputs):
        b, c = self.bench, self.bench.connection
        b.call("state.load", path=os.path.abspath(state))
        b.wait_paused()
        c.call("events.subscribe", events=["breakpoint_hit"])
        c.events.clear()
        for address in [ADDRESSES["step"], *CALLS]:
            b.call("breakpoint.set", kind="exec", addr=address)
        for buttons, frames in inputs:
            call = c.send([("input.send", {"buttons": buttons, "frames": frames, "capture": False})])[0]
            while c.wait(call, "breakpoint_hit") is not None:
                status = c.call("status.get")
                address = status["break_info"]["pc"]
                if address == ADDRESSES["step"]:
                    self.step += 1
                else:
                    self.call(address, status["registers"][0]["r"])
                c.notify("execution.control", action="resume")
            reply = c.result(call)
            if reply["overridden"] or reply["interrupted"]:
                raise WorkbenchError("somebody pressed a button or paused the emulator: this log is worthless")
            b.wait_paused()


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--state", required=True)
    p.add_argument("--inputs", required=True, help="as for tmds_trace.py run")
    p.add_argument("--out", required=True)
    p.add_argument("--melonds", default=os.environ.get("TMDS_MELONDS"))
    p.add_argument("--rom", default=os.environ.get("TMDS_ROM"))
    p.add_argument("--port", type=int, default=47960)
    a = p.parse_args()
    refuse_existing(a.out)
    if not a.melonds or not a.rom or sha1_file(a.rom) != ROM_SHA1:
        p.error("give --melonds and --rom (TrackMania DS, USA), or set TMDS_MELONDS and TMDS_ROM")
    inputs = load_inputs(a.inputs)
    folder = tempfile.mkdtemp(prefix="tmds-sound-")
    try:
        with Workbench(a.melonds, a.rom, os.path.join(folder, "emulator"), a.port) as bench:
            boot(bench)
            log = SoundLog(bench, sound_names(a.rom))
            begin = time.perf_counter()
            log.run(a.state, inputs)
            seconds = time.perf_counter() - begin
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    header = {"format": "tmds-emulator-sounds", "version": 1, "rom_sha1": ROM_SHA1, "state": os.path.splitext(os.path.basename(a.state))[0],
              "state_sha1": sha1_file(a.state), "inputs": format_inputs(inputs), "steps": log.step + 1, "calls": len(log.lines)}
    with create(a.out, "w") as f:
        for line in [header] + log.lines:
            f.write(json.dumps(line, separators=(",", ":")) + "\n")
    print("%s: %d calls in %d steps, %.1f s" % (a.out, len(log.lines), log.step + 1, seconds))
    started = {}
    for line in log.lines:
        if "sound" in line:
            started.setdefault(line["sound"], []).append(line["step"])
    for sound, steps in started.items():
        print("  %s: %s" % (sound, ", ".join(map(str, steps[:12])) + (" ..." if len(steps) > 12 else "")))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (WorkbenchError, ValueError, OSError) as error:
        sys.exit("error: %s" % error)
