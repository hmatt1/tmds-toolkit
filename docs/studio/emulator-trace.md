# The real game as a witness: traces from an emulator

`tools/emulator-trace` plays chosen buttons in the real TrackMania DS and writes down the car's state after **every race
step**. The game runs in a private copy of the melonDS workbench, driven through its API. This is the second witness of
[requirements.md](requirements.md) R9.8, next to the game's own code run directly (R9.1).

Everything here was measured on 2026-12-22 with the supported ROM (USA, SHA-1 `cb3d7bc711edd63b3a079375bbab719d8f6f1ade`).
Addresses and field meanings come from the decompilation (not public).

## Use

Windows, Python 3.11 or newer, nothing to install. You need your ROM and a **portable** build of the workbench
(`melonDS.exe`, CMake option `PORTABLE`, on by default).

```powershell
$env:TMDS_ROM     = "C:\path\to\TrackMania DS (U).nds"
$env:TMDS_MELONDS = "C:\path\to\melonDS.exe"
cd tools\emulator-trace

# once per race: through the menus to its countdown (about 10 s)
python tmds_trace.py state --track StadiumA1 --out C:\scratch\StadiumA1.state
# play buttons from there; "a+left:40" holds A and left for 40 frames, "-:10" nothing for 10
python tmds_trace.py run --state C:\scratch\StadiumA1.state --inputs "a:300 a+left:40 a:200" --out C:\scratch\one.jsonl
python tmds_trace.py compare C:\scratch\one.jsonl C:\scratch\two.jsonl
```

`--out` refuses a file that exists already: a trace or a state takes minutes to make, and others may depend on it. `drive.py` does the same.

`--inputs` also takes a file. `--pictures FOLDER` saves both screens, taken through the API. A run makes 110 to 150
steps a second on an idle computer, and about 65 beside a full-screen game and a build. Run one at a time while somebody uses the computer; several work with different `--port` values (each uses two
ports).

**States, traces, pictures and ROM copies hold game data: keep them out of the repository.** Button files are fine.

`drive.py` makes button files for longer drives: it steers along a medal ghost's path (`tmds ghosts show ROM TRACK MEDAL
--path`). It is only a way to find buttons. The trace always comes from `run`.

### The emulator is never seen or heard

This is the only way the tool starts it, there is no switch for another:

- **On a hidden Windows desktop of its own** (`CreateDesktop`, then `CreateProcess` with `lpDesktop`). Nothing appears on the
  owner's desktop or taskbar, and it cannot take the focus. The visible desktop is never switched.
- **No sound device and no game controller.** SDL gets its silent stand-in for the sound card and leaves controllers alone, so
  a game running at the same time keeps its own.
- **Below-normal priority**, and it is closed as soon as a command is done.
- It belongs to a job object: Windows ends it when the script ends for any reason.
- The tool sends no keystrokes or mouse events. Buttons go to the emulated console through the API.

Measured while a full-screen game was running: 0 windows on the owner's desktop, 3 visible ones on the hidden one, the foreground
window unchanged, and no sound, XInput or DirectInput library loaded in the emulator. The traces are the same as with sound.

### What protects the owner's files

Each emulator gets a new temporary folder with its own copy of the exe and the ROM. The portable build keeps settings, save
file, knowledge store and API token there, and the folder is deleted afterwards.

## The six cases

`cases/*.txt`; the first line names the race, the second the update of the countdown in which the saved state is and the list begins (17 or 19).
`tmds ghosts drive ROM ral/easy/1 rally-finish.txt -o ghost.bin` reads it and gives the drive of the real game. Each case was run twice, in two emulators, from two states made separately. The hash is
over the step lines only (`run` prints it), so it does not depend on the state file.

| File | Race | What happens (step) | Steps | SHA-1 of the steps |
|---|---|---|---|---|
| `stadium-straight` | StadiumA1 | boosts (269, 687), crashes, landing after 109 steps in the air (872) | 900 | `e248dc6c77734da69f8db9011165fb2e20c6c783` |
| `stadium-steer-brake-restart` | StadiumA1 | steering, brake, one-frame taps, X before a checkpoint (632) and Y (782): both restart | 983 | `1346b29fa1172a7ead4bb96a98768bbd8fe9fc75` |
| `stadium-loop` | StadiumB3 | boost into the loop, on it from 1634 to 1917, landing after 49 (2003) | 2400 | `3ec32f8bdac6525a38bd877a7e82671b0427dfa8` |
| `stadium-respawn` | StadiumB3 | X after a checkpoint (1200): back to it, the clock runs on | 1602 | `1181760e70d6f4cfdaa86a042a4e9459be6be796` |
| `desert-landing` | DesertB1 | boost, crashes, landings after 51, 32 and 124 steps | 2600 | `7248caf0eb92133826072dfff9101c98669c087a` |
| `rally-finish` | RallyB2 | crashes, landings, finish at 28.797 s (1898), then the replay (1997) | 2580 | `1685d103701195a300b59b282ea9e4466fd883d6` |

What happened is read from the car's own flags (`collided`, `on_speed_boost`, `on_loop`, `landed`), not judged from pictures.

**How sure is "identical"?** The hashes cover all bytes of car, gearbox and wheels, pointers included. Three things that could
have made a difference did not: a state made at another time of day, another emulator process, and sending a drive frame by
frame (`drive.py`) or in long stretches (`run`).

## Trace format

One JSON object per line, ASCII. The first is the header: `format` (`tmds-emulator-trace`), `version` (1), `rom_sha1`, `state`,
`state_sha1`, `inputs`, `addresses_version`, `addresses`, `found` (where this race's objects are), `steps` (their number), and
`pieces`, the track's pieces in the game's order with `id`, `cell` (x, y, z) and `rotation`.

Then one line per step. Numbers are the game's own integers: positions, speeds and times are fx32 (4096 is 1.0).

| Field | Meaning |
|---|---|
| `step` | counts the stops from 0. **Not** the car's `frame_count`, which starts again when the car is placed |
| `frame` | emulator frame since the state |
| `frames` | the game's own frame argument: how many display frames this step stands for |
| `keys`, `keys_previous` | the DS buttons the game read in this step and the one before: bit 0 A, 1 B, 2 Select, 3 Start, 4 right, 5 left, 6 up, 7 down, 8 R, 9 L, 10 X, 11 Y |
| `pad` | throttle, brake (0 to 255), steering (-127 to 127, positive is left) **for the next step** |
| `started`, `finish_time` | 1 once the car may drive; the finish time, 0 before |
| `clock`, `clock_running` | race clock: counts down from 3.0 before the start, then up |
| `current_piece`, `near_pieces` | indices into `pieces`: the piece under the car, and the up to five whose collision was on in this step |
| `position` ... `drift_energy`, `gear`, `rpm`, `wheel_surfaces` | decoded from the bytes below, for reading. Surface -1 is none |
| `car`, `gearbox`, `wheels` | **all** their bytes as hex: 0x3FC, 0x78 and 4 x 0x48 |

### Which step is what

The stop is at the start of `LocalPlayer::update` (0x01fff43c), right after the physics. At stop n:

- the car is after step n;
- `keys` are the buttons read in step n, and `pad` was made from them, but the car uses `pad` **in step n + 1**. (Measured:
  left pressed in frame 200 is in `keys` and `pad` at stop 200, in the car's `steer_input` at stop 201. In all six cases
  throttle and brake of every step are the `pad` of the step before, up to the finish.) Air control reads
  `keys` directly, in step n;
- `near_pieces` are the ones step n collided with; `clock` is still the one of step n - 1, because the HUD adds its tick later.

For a replay, use the `keys` of each step, not the buttons sent.

### Things to know when comparing

- **The state is in the countdown, not at the car's first step.** `frame_count` is 34 or 36 at step 0, and the race starts at
  step 162 to 164, depending on the track.
- Placing the car (start, respawn, restart) runs 16 physics steps inside one step of the race. The first stop afterwards
  shows `frame_count` 17 and `time` 17 x 0x44.
- A respawn or restart takes more than one frame; `frame` and `frames` show it. The physics always advances by one step of
  0x44, whatever `frames` says.
- `on_loop` and `on_speed_boost` are one step behind `wheel_surfaces`: the physics sets them at its start, from the wheels of
  the step before. At the end of every stretch in the six cases the flag is still on for one step without its surface.
- **After the finish** the car drives on without throttle for 99 steps. Then the replay begins: `finish_time` is 0 again, the
  step function still runs, the car's physics does not. Compare nothing from there on. `run` prints the step.

## What the first runs corrected

The plan for this tool came from reading code. What was different when measured:

| Expected | Measured |
|---|---|
| The API's `rom_sha1` is the ROM's | It is `94fc15cb837682743569049a63100c0c18aa4adb`, a hash of the image in the emulator's memory. The tool checks the file itself and expects this value from the API |
| Menus: solo, race, practice, stadium | After the name, three presses of A lead to the list of difficulties. Down, not right, moves in every list |
| Unlocking is needed after the first group | Also for track 5 of the first group. It must be set before the list of difficulties opens |
| Nothing about sound | The emulator would play the game's sound: it gets no sound device |

The other addresses, offsets and rules of the plan were right as far as these runs use them.

## The same trace from inside: `run.trace`

A changed workbench has the method `run.trace`, and the menu item *Debug > Run trace...* for a person. It plays a list of inputs
from a savestate without the speed limit, and samples registers and memory at an address without stopping the game. It knows
nothing about TrackMania. Its description is in the workbench's own `tools/workbench/README.md`.

It is the check on this tool, and this tool on it. In all six cases, over all 11 065 steps, it gives the same frame, keys, pad
controls, clock, start and finish fields, and the same bytes of car, gearbox and wheels. Feeding it only the keys the game read, one entry
per step (`advance: "hit"`), gives the same run again, including the respawn, the restarts and the finish.

`tmds_trace.py` doesn't use it: the tool must work with a workbench that lacks it. For one, `input.send` during a break loses a
frame there (measured: a button sent for 4 frames was read in 3; the changed workbench holds it for 4). The tool never sends during
a break, and stops if the frames don't add up.

## Not checked

- 36 of the 90 races were opened: groups A and B of all three environments, and two of each environment from the groups C to F.
  The tool checks in the game's memory that the right race was chosen, so a wrong one cannot go unnoticed.
- No run reached a half loop, a speed trap or a car on its roof for long.
- Whether a real DS computes the same as the emulator: no console was compared.
