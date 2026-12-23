"""Logs every sound call of a race in the real game: which sound, volume, pitch and pan, step by step.

    python sound_log.py --state RallyB2.state --inputs cases/rally-finish.txt --out rally-sounds.jsonl

It stops at the entries of the sound library's functions, the last place where the game's own code decides anything:
behind them comes the sound driver. With --registers it also writes down what the driver makes of them: the control
registers of the DS's 16 sound channels at the beginning of every step. How to read the log: docs/studio/emulator-trace.md. Windows, standard library only.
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

# The channels' registers, and where the sound driver on the ARM7 keeps what they come from: 16 SNDExChannel, 16 SNDPlayer, 32 SNDTrack
REGISTERS, CAPTURE_REGISTERS, REGISTERS_SIZE = 0x04000400, 0x04000500, 0x120
DRIVER, DRIVER_SIZE = 0x03807bec, 0xf80
CHANNEL_SIZE, PLAYERS, PLAYER_SIZE, TRACKS, TRACK_SIZE = 0x54, 0x540, 0x24, 0x780, 0x40
# in an NNSSndSeqPlayer: the number of its SNDPlayer
DRIVER_PLAYER = 0x3c
# bytes in the sound section of a melonDS savestate: its header, what comes before the channels, a channel, a capture unit
SECTION_HEADER, SAVED_BEFORE, SAVED_CHANNEL, SAVED_CAPTURE = 16, 17, 105, 51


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


def saved_registers(state):
    """SOUNDxCNT of the 16 channels, SOUNDCNT and the two capture controls, as a melonDS savestate has them."""
    with open(state, "rb") as f:
        data = f.read()
    at = 16
    while data[at:at + 4] != b"SPU.":
        at += u32(data, at + 4)
        if at + 16 > len(data):
            raise WorkbenchError("no sound section in the savestate")
    if u32(data, at + 4) != SECTION_HEADER + SAVED_BEFORE + 16 * SAVED_CHANNEL + 2 * SAVED_CAPTURE:
        raise WorkbenchError("a savestate of another melonDS: its sound section has %d bytes" % u32(data, at + 4))
    channels = at + SECTION_HEADER + SAVED_BEFORE
    captures = channels + 16 * SAVED_CHANNEL
    return ([u32(data, channels + SAVED_CHANNEL * n) for n in range(16)], struct.unpack_from("<H", data, at + SECTION_HEADER)[0],
            [data[captures + SAVED_CAPTURE * n] for n in range(2)])


class Registers:
    """The sound registers, kept up to date by every write to them."""

    def __init__(self, state):
        self.channels, self.master, self.captures = saved_registers(state)
        self.writes = 0

    def write(self, address, value, size):
        self.writes += 1
        for i in range(size):
            at, byte = address + i, value >> 8 * i & 0xff
            if at < CAPTURE_REGISTERS:
                if at & 15 < 4:
                    n, shift = at >> 4 & 15, 8 * (at & 3)
                    self.channels[n] = (self.channels[n] & ~(0xff << shift) | byte << shift) & 0xff7f837f
            elif at in (CAPTURE_REGISTERS, CAPTURE_REGISTERS + 1):
                shift = 8 * (at & 1)
                self.master = (self.master & ~(0xff << shift) | byte << shift) & 0xbf7f
            elif at in (CAPTURE_REGISTERS + 8, CAPTURE_REGISTERS + 9):
                self.captures[at & 1] = byte & 0x8f

    def differences(self, state):
        """Where a savestate has other registers. The running bits are left out: the hardware clears them by itself."""
        channels, master, captures = saved_registers(state)
        both = [("channel %d" % n, a, b) for n, (a, b) in enumerate(zip(self.channels, channels))]
        both = [(name, a & 0x7fffffff, b & 0x7fffffff) for name, a, b in both] + [("master", self.master, master)]
        both += [("capture %d" % n, a & 0x7f, b & 0x7f) for n, (a, b) in enumerate(zip(self.captures, captures))]
        return ["%s: %08x, but %08x in the savestate" % d for d in both if d[1] != d[2]]


class SoundLog:
    def __init__(self, bench, names, registers=None):
        self.bench, self.names, self.registers = bench, names, registers
        self.register_lines = []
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

    def _channels(self):
        """One line with the channels in use: their registers now, and what the driver works them out from."""
        handles = list(self.playing)
        c = self.bench.connection
        replies = c.calls([("memory.read", {"addr": DRIVER, "size": DRIVER_SIZE, "cpu": "arm7"})]
                          + [("memory.read", {"addr": h, "size": 4}) for h in handles])
        data, players = bytes.fromhex(replies[0]["hex"]), [u32(bytes.fromhex(r["hex"])) for r in replies[1:]]
        # a handle whose sound is over is empty; streams have handles too, but no player
        alive = [(h, p) for h, p in zip(handles, players) if 0x02000000 <= p < 0x02400000]
        numbers = c.calls([("memory.read", {"addr": p + DRIVER_PLAYER, "size": 1}) for _, p in alive])
        plays = {int(r["hex"], 16): self.playing[h] for (h, _), r in zip(alive, numbers)}
        owner = {}      # track: its player
        for n in range(16):
            at = PLAYERS + PLAYER_SIZE * n
            if data[at] & 1:
                owner.update((t, n) for t in data[at + 8:at + 24] if t != 0xff)
        out = []
        for n in range(16):
            at = CHANNEL_SIZE * n
            if not data[at + 3] & 1:
                continue
            track = (u32(data, at + 0x4c) - DRIVER - TRACKS) // TRACK_SIZE
            if track not in owner:
                continue
            fader, = struct.unpack_from("<h", data, at + 6)
            envelope, = struct.unpack_from("<i", data, at + 0x10)
            sequence, = struct.unpack_from("<h", data, at + 0xc)
            init_pan, user_pan = struct.unpack_from("<2b", data, at + 0xa)
            line = {"channel": n, "play": plays.get(owner[track]), "register": "%08x" % self.registers.channels[n],
                    "fader": fader, "velocity": data[at + 9], "sequence": sequence, "envelope": envelope >> 7,
                    "user_pan": user_pan, "init_pan": init_pan, "pan_range": data[at + 4]}
            out.append(line)
        now = self.registers
        self.register_lines.append({"step": self.step, "writes": now.writes, "master": "%04x" % now.master, "captures": now.captures[:],
                                    "output": ["%08x" % now.channels[n] for n in (1, 3)], "channels": out})

    def run(self, state, inputs):
        b, c = self.bench, self.bench.connection
        b.call("state.load", path=os.path.abspath(state))
        b.wait_paused()
        c.call("events.subscribe", events=["breakpoint_hit"])
        c.events.clear()
        for address in [ADDRESSES["step"], *CALLS]:
            b.call("breakpoint.set", kind="exec", addr=address)
        if self.registers:
            b.call("breakpoint.set", kind="write", addr=REGISTERS, size=REGISTERS_SIZE, cpu="arm7",
                   condition="(addr & 15) < 4 || addr >= %d" % CAPTURE_REGISTERS)
        for buttons, frames in inputs:
            call = c.send([("input.send", {"buttons": buttons, "frames": frames, "capture": False})])[0]
            while c.wait(call, "breakpoint_hit") is not None:
                status = c.call("status.get")
                info = status["break_info"]
                address = info["pc"]
                if info["reason"].startswith("watchpoint"):
                    self.registers.write(*(info[k] for k in ("access_addr", "access_value", "access_size")))
                elif address == ADDRESSES["step"]:
                    self.step += 1
                    if self.registers:
                        self._channels()
                else:
                    self.call(address, status["registers"][0]["r"])
                c.notify("execution.control", action="resume")
            reply = c.result(call)
            if reply["overridden"] or reply["interrupted"]:
                raise WorkbenchError("somebody pressed a button or paused the emulator: this log is worthless")
            b.wait_paused()
        if self.registers:
            end = os.path.join(b.folder, "end.state")
            b.call("state.save", path=end)
            different = self.registers.differences(end)
            if different:
                raise WorkbenchError("a write to the sound registers was missed: " + "; ".join(different))


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--state", required=True)
    p.add_argument("--inputs", required=True, help="as for tmds_trace.py run")
    p.add_argument("--out", required=True)
    p.add_argument("--registers", metavar="FILE", help="also write down the sound channels' registers at every step")
    p.add_argument("--melonds", default=os.environ.get("TMDS_MELONDS"))
    p.add_argument("--rom", default=os.environ.get("TMDS_ROM"))
    p.add_argument("--port", type=int, default=47960)
    a = p.parse_args()
    refuse_existing(*(f for f in (a.out, a.registers) if f))
    if not a.melonds or not a.rom or sha1_file(a.rom) != ROM_SHA1:
        p.error("give --melonds and --rom (TrackMania DS, USA), or set TMDS_MELONDS and TMDS_ROM")
    inputs = load_inputs(a.inputs)
    folder = tempfile.mkdtemp(prefix="tmds-sound-")
    try:
        with Workbench(a.melonds, a.rom, os.path.join(folder, "emulator"), a.port) as bench:
            boot(bench)
            log = SoundLog(bench, sound_names(a.rom), Registers(a.state) if a.registers else None)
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
    if a.registers:
        del header["calls"]
        header.update(format="tmds-emulator-sound-registers", writes=log.registers.writes)
        with create(a.registers, "w") as f:
            for line in [header] + log.register_lines:
                f.write(json.dumps(line, separators=(",", ":")) + "\n")
        print("%s: %d writes to the registers; at the end they are those of the emulator" % (a.registers, log.registers.writes))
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
