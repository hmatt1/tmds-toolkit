# Studio ghosts: a drive with its buttons

Status: spec for M15, written 2026-12-23, version 1. Implemented in `tmds_core::ghosts` (`RecordingHeader`, `RecordWriter`: the game's
part; `track_layout`) and `tmds_sim` (`Drive`: driving; `ghost`: our block, writing and checking); `tmds ghosts drive`, `tmds ghosts check`. How it was compared with the game's own
code: [oracle.md](../oracle.md), "M15".

Builds on [ghosts.md](ghosts.md) (the game's format) and [physics.md](physics.md) (updates, the defined start §9.4). Paths and line
numbers are those of the decompilation, as there. An **update** is one step of the race, 59.83 a second; updates are counted from 0, the first
one of the countdown.

## 0. In short

- One file is two things: a **normal ghost of the game**, byte for byte what the game's recorder makes of the drive, and behind it **our
  block** with what the game's format has no room for: above all the buttons.
- The game's reader stops at `dataSize` and never sees the block. Most medal ghosts have leftover bytes at the same place.
- Buttons, track and start give the whole drive again, to the last bit. So the file can be **checked**, and a drive can be taken over at
  any moment.
- Without the block, with a damaged one, or with one from a newer version, the ghost is still watched like any other.

## 1. The game's part

Header and records as in [ghosts.md](ghosts.md) §1 and §2, written as `RecordingManager` and `CarRecording` write them for a drive that begins
at a reset: one record per update from the "go" on, with full detail, through the finish and the run-out until the race is over or
the driver gives up.

| Field | Value |
|---|---|
| `version` | 4 |
| `finishTime` | The race clock at the finish, in full (`LocalPlayer::setFinishTime`, `ov002_local_player.cpp:175-180`), not with its low bits cleared as the car gets it. **0 when the drive has no finish** |
| `dataSize` | The bytes of the records, exactly |
| `lapCount`, `checkpointCount` | The race's own (`CarRecording::begin`, `car_recording.cpp:96-125`). `lapCount` is the number the track stores, even if it has no line to drive laps over; 1 in a puzzle |
| `checkpointTimes` | The clock at each checkpoint, by `setCheckpointTime` (`car_recording.cpp:461-469`); 0 where the car was not |

**Several laps.** Row = lap, column = checkpoint number; the last column of a multilap track is the end of that lap. The end of the **last** lap
stays 0, as in the medal ghosts: its time is `finishTime`.

**Respawns.** X goes back to the last checkpoint. Recording and clock run on, a checkpoint counts once per lap, so every time in the table is
the first one, with all lost time in it. The game's part cannot say how often X was pressed. Our block can.

**Restarts.** Y, and X before the first checkpoint, begin a new drive: the file holds only what came after the last one (2.3).

*One difference to the game's memory, on purpose:* the game does not clear the table at a restart (`rewind` and `resume` leave it). In a drive
that is given up, checkpoints that this attempt did not reach would keep times of an earlier attempt. We write 0. In a finished drive every
entry has been written anew, so there is no difference.

**Given up.** `finishTime` 0 is what the game itself has after a reset, so a reader takes 0 for "not finished" and never for a time. A
drive that was given up before the "go" has no record and is not written.

**Longer than the game's buffer.** The game stops recording without notice when 0x30 bytes or fewer are left of its 0x1E000
(`writeFrame`, `:150-152`): after about two minutes. We go on. Up to that point the bytes are the game's. The game's reader takes its memory by
`dataSize` and has no limit of its own; eight medal ghosts are longer than the buffer too.

**Longest drive:** 108 000 updates, the countdown included: 30 minutes and 5 seconds. The longest medal ghost has 10 399 records.

## 2. The block

### 2.1 Where, and how it is told apart

It begins exactly where the records end, at `dataSize`, and ends with the file. All numbers are little-endian. **Every version keeps these four
things:**

| Offset | Type | |
|---|---|---|
| 0 | 8 bytes | The mark `FF 54 4D 44 53 67 0D 0A` (`ÿTMDSg`, line end) |
| 8 | u16 | Version |
| 12 | u32 | Length of the block, mark and check value included: exactly the rest of the file |
| length − 20 | 20 bytes | **SHA-1 of everything in the file before it:** the game's header and records, too |

A reader goes through these steps, and nothing else decides:

1. The bytes at `dataSize` begin with the mark. If not: **no block**. The bytes are leftovers.
2. The records are valid up to `dataSize` ([ghosts.md](ghosts.md) §3.5), length and SHA-1 are right. If not: **damaged**.
3. The version is 1. If it is higher: **newer**. What is inside is not looked at.
4. The contents keep every rule of 2.2. If not: **damaged**.

In the cases "no block", "damaged" and "newer" the game's part is used as it is.

- The mark cannot be taken for leftovers: 0xFF is the flag byte of no valid record (it would hold three positions at once), and none of
  the 270 medal ghosts has the mark there **(ROM)**. The line end in it shows a file that went through a text transfer.
- The SHA-1 covers the game's part, so a block behind another recording is not believed.
- It finds accidents, **not forgeries**: anybody can calculate it. Whether a drive is real is shown only by driving it again (3).

### 2.2 Version 1

| Offset | Type | Field | |
|---|---|---|---|
| 8 | u16 | version | 1 |
| 10 | u16 | physics | Version of the simulation that made the check values. It goes up when the same buttons give another drive. Now 1 |
| 12 | u32 | length | |
| 16 | 20 bytes | layout | The track's fingerprint (2.4) |
| 36 | u8 | kind | 0 race, 1 platform, 2 puzzle, 3 test drive in the editor ([physics.md](physics.md) §8.4) |
| 37 | u8 | car | 0 Stadium, 1 Desert, 2 Rally |
| 38 | u8 | balloon | Variant 0 to 2 of balloons and zeppelins, which decides a collision shape on 8 Rally tracks ([physics.md](physics.md) §5.4) |
| 39 | u8 | skin | Skin folder 0 to 15, 255 for "not said" |
| 40 | u8 | piece ahead | The piece last seen ahead of the car before the reset, 255 for none (2.3) |
| 41 | u8 | 0 | |
| 42 | u16 | buttons before | Held in the update before the reset |
| 44 | u32 | respawns | How often X went back to a checkpoint: a platform track's result |
| 48 | u32 | date | Days since 1970-01-01, 0 for "not said" |
| 52 | u32 | updates | 1 to 108 000 |
| 56 | u32 | presses | Entries of the list of buttons |
| 60 | u32 | checks | Check values: updates ÷ interval, rounded up |
| 64 | u16 | interval | Updates between two check values: 60 or a multiple of it. We write 240 (4 seconds) |
| 66 | u8 | length of the track's name | 0 to 32 |
| 67 | u8 | length of the driver's name | 0 to 255 |
| 68 | bytes | track's name | Built-in tracks only, e.g. `sta/easy/0`. ASCII letters, digits, `/`. **A hint:** the fingerprint decides |
| | bytes | driver's name | UTF-8, at most 64 characters, no control characters and none that turn the direction of text |
| | 4 bytes each | buttons | u16 buttons, u16 for how many updates (1 to 65 535) |
| | 8 bytes each | check values | 2.5 |
| | 20 bytes | SHA-1 | 2.1 |

**There is one way to write a block.** Neighbours in the list of buttons differ, unless the first of them has 65 535 updates. The counts add up to
`updates`. Everything unused is 0. A reader writes what it understood again and compares the bytes.

**Buttons** are the console's bits, as the race reads them: A 0x001, B 0x002, right 0x010, left 0x020, up 0x040, down 0x080, R (horn)
0x100, X 0x400, Y 0x800. No other bit is set. They are cleaned as the game cleans them: left and right are never both set, nor up and down
([physics.md](physics.md) §5.1).

**Not in it:** finish time and splits, which the game's part has (one truth); how many pictures each update stood for, because only the run-out
counts them, and the list of buttons already says how many updates there were; paths, the computer, the time of day, anything of the
game's data.

### 2.3 What a run is

Three things and the track give a drive: the buttons before the reset, the piece ahead, and the buttons of every update from
the reset on. The countdown's 181 updates are among them.

**To drive it:** the car settles at the start with "buttons before" held ([physics.md](physics.md) §9.1), that is the state before update 0. Then each
update with its buttons.

- "Buttons before" is needed because X and Y count when *pressed*: held now and not before.
- "Piece ahead" is the one thing a restart does not clear. It can leave a piece out of the collision world: at 4 of 671 places in the ROM
  ([collision.md](collision.md) §7). 255 at the defined start.
- **A restart begins a new run.** Its update 0 is the one in which the restart happened, with Y (or X) held. "Buttons before" are those of the
  update before, so replaying it presses Y again. That is a second reset in the same place, which changes nothing. Later in a run nothing goes
  back to the start.
- A run ends when the race is over (99 updates after the crossing one; 100 in a puzzle), when the driver gives up, or before an update
  that would need a sixth near piece ([collision.md](collision.md) §3.4).

Taking over at update n means: drive the first n updates, then go on with other buttons. That is a new run with the same beginning.

**On a few of your own tracks** the real game does not begin a race at the defined start: a second piece that reaches over the start can still
be on from the menu, and the car settles a little differently ([physics.md](physics.md) §9.4). The buttons of such a file, played into the
game, can then give another drive. On the built-in tracks this does not happen.

### 2.4 The track's fingerprint

SHA-1 of:

| Bytes | |
|---|---|
| 14 | `tmds-layout-1` and a 0 byte |
| 1 | Environment: 0 Stadium, 1 Desert, 2 Rally |
| 1 | Laps, as the track stores them |
| 2 | Number of pieces, u16 |
| 5 for each piece | Id, x, y, z of its cell, rotation 0 to 3, **in the order of the track's file** |

It holds everything of a track that the drive depends on, and nothing else: not its name, author, date, time of day, goals or place
in a save.

- **A built-in track and your own one with the same layout have the same fingerprint.** The car cannot tell them apart, so a ghost
  of one is a ghost of the other.
- **The order counts.** It decides the checkpoints' numbers (the columns of the game's table), which piece wins a shared cell, and
  the first of several starts. So the same picture built in another order is another track. The game keeps the order when it saves.
- **The laps count even where nothing is driven in laps:** the size of the game's table depends on them.
- **Race or platform is not in it.** The drive is the same; what is rated is in `kind`.

### 2.5 The check values

One after every `interval` updates and one after the last update. Each is the first 8 bytes of the SHA-1 over the state's words, each an i32:

1. the car, 80 words: body (left, up, forward, position), velocity, spin, push, speed, row to repair, on the ground; per wheel:
   touches, ground, compression, surface; the ground's direction, steps on the ground and in the air, upside down, floor under
   the roof, resting on the roof, steps on a half loop, accelerator, brake, wanted steering, steering, slowed steering, its spring's speed, drive,
   lost grip, slide energy, pull factor, on a trap, kept drive, gear, shift pause, time holding the other direction; air turn: active, left,
   right, step, start velocity (these six are 0 unless it is active); lean;
   In it, what nothing reads any more is 0: a wheel's ground when it does not touch, the floor under the roof when the car is not upside
   down, the kept drive when it is not on a trap;
2. the race, 29 words: the shown body (12), started, finish time as the car has it, clock, counting down, clock runs, waiting for the start, checkpoints passed,
   laps left, skip the first crossing, finished, finish noted, run-out, restart allowed, respawn piece, last checkpoint piece (0 unless exactly one checkpoint is passed), respawns, over;
   then side, inside and armed of every trigger;
3. the near pieces: five slots, the piece ahead (255 for none); then the number of shapes, and each shape in order: its body and the body whose place its mesh has. Bodies are counted
   through all pieces, each piece first and then its pillars;
4. the buttons of the last update, and 0. (The 0 is the reason of a stop, which no run in a file has but the end of a race: 0 until
   somebody drives on after it.)

They are the state of [physics.md](physics.md) §4. Truth values are 0 and 1.

## 3. Checking a file

1. Find the track by its fingerprint. Not found: it cannot be checked, and is watched.
2. Load it with the block's balloon variant and the car; drive the run.
3. Compare the check values, the game's part (records, then the header), and the respawns.

The result is **the same**, or **differs**, with the earliest place that shows it:

- a check value narrows it to 240 updates, for everything that is in the state, in the countdown and the run-out too;
- a record narrows it to **one** update, for what the recording shows: place, direction, lean, steering, springs. It can be late: a car 15 raw off is not
  recorded;
- a run that cannot be driven to its end says at which update it stopped, and why.

A file with another `physics` number is driven all the same. When it differs, that number is the likely reason.

A ghost that differs is still watched: what was recorded is shown.

## 4. Files from strangers

- Nothing is reserved from a number in the file before the number was compared with the file's length and the limits of 2.2.
- The longest run takes a fraction of a second to drive. Every wrong value ends as "damaged", never as a crash.
- Names are data: they are shown, never run, never used as a path. Our command line leaves the driver's name out of JSON unless asked.
- A drive that checks as "the same" is one the car can do with those buttons. That does not say that a person pressed them.

## 5. What was considered

- *Our block in front, or a file of our own:* the game and other tools could not read it.
- *A check value for each update:* the records already are one for almost everything.
- *Sizes of a few bits for the buttons:* the list is about 1 kB per minute; it is not worth another format.
- *Repeating the finish and the splits in the block:* two truths, of which one is wrong some day.
- *Optional parts with tags:* a new version is enough. Old readers lose the buttons then, not the ghost.
