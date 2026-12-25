# Studio ghosts: a drive with its buttons

Status: spec for M15, written 2026-12-23, version 1; blocks of one's own (2.3 part 4, 2.5) added on 2026-12-24. Implemented in `tmds_core::ghosts` (`RecordingHeader`, `RecordWriter`: the game's
part; `TrackLayout`) and `tmds_sim` (`Drive`: driving; `ghost`: our block, writing and checking); `tmds ghosts drive`, `tmds ghosts check`. How it was compared with the game's own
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
- Without the block the ghost is watched like any other. **With a damaged one, or one from a newer version, nobody can tell on which track it was driven,** so it is put
  on none.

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

**Restarts.** Y, and X before the first checkpoint, begin a new drive: the file holds only what came after the last one (§2.4).

*One difference to the game's memory, on purpose:* the game does not clear the table at a restart (`rewind` and `resume` leave it). In a drive
that is given up, checkpoints that this attempt did not reach would keep times of an earlier attempt. We write 0. In a finished drive every
entry has been written anew, so there is no difference.

**Given up.** `finishTime` 0 is what the game itself has after a reset, so a reader takes 0 for "not finished" and never for a time. A
drive that was given up before the "go" has no record and is not written.

**Longer than the game's buffer.** The game stops recording without notice when 0x30 bytes or fewer are left of its 0x1E000
(`writeFrame`, `:150-152`): after about two minutes. We go on. Up to that point the bytes are the game's. The game's reader takes its memory by
`dataSize` and has no limit of its own; eight medal ghosts are longer than the buffer too.

**Longest drive:** 108 000 updates, the countdown included: 30 minutes and 5 seconds. The longest medal ghost has 10 399 records.

**The editor's test drive.** The game records nothing there. For a drive of that kind (§2.2, kind 3) the file holds what the recorder of a race
would have made of it.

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

1. The bytes at `dataSize` begin with the mark. If not: **no block**, the bytes are leftovers; but see below.
2. The records are valid up to `dataSize` ([ghosts.md](ghosts.md) §3.5), length and SHA-1 are right. If not: **damaged**.
3. The version is 1, and no part has to be understood that the reader does not know (§2.3). Otherwise: **newer**. What is inside is not looked at.
4. The contents keep every rule of §2.2. If not: **damaged**. A bad name costs only the name, a bad layout only the layout.

**A mark that was changed** is not "no block" but damaged, and a reader says by what it can tell:

| The file has | Reason |
|---|---|
| `TMDSg`, before it 0xFF or what a text conversion makes of it (C3 BF, EF BF BD, 7F, `?`), behind it a line end other than 0D 0A | **a text transfer** changed line ends or took the file for text |
| the whole mark at another place | bytes are missing or too many in front of it |
| at `dataSize` a mark with one or two wrong bytes | the mark is damaged |

None of the 270 medal ghosts has `TMDSg` anywhere **(ROM)**. A text transfer often damages the game's part too, so a program looks for it also when
the ghost cannot be read at all.

In the case "no block" the game's part is used as it is.

**In the cases "damaged" and "newer" no track is named,** whatever laps, checkpoints and start would fit: the drive was made in the toolkit, and perhaps on blocks of one's own (2.5) in place of the game's. Versions
from before 2026-12-24 go by those three, and can take it for a drive on the game's track.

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
| 16 | 20 bytes | fingerprint | The track's (§2.5) |
| 36 | u8 | kind | 0 race, 1 platform, 2 puzzle, 3 test drive in the editor ([physics.md](physics.md) §8.4) |
| 37 | u8 | car | 0 Stadium, 1 Desert, 2 Rally |
| 38 | u8 | balloon | Variant 0 to 2 of balloons and zeppelins, which decides a collision shape on 8 Rally tracks ([physics.md](physics.md) §5.4). 0 when the track has none |
| 39 | u8 | skin | Skin folder 0 to 15, 255 for "not said" |
| 40 | u8 | piece ahead | The piece last seen ahead of the car before the reset (§2.4), in the order of §2.5. It exists, or is 255 for none |
| 41 | u8 | 0 | |
| 42 | u16 | buttons before | Held in the update before the reset |
| 44 | u32 | respawns | How often X went back to a checkpoint: a platform track's result |
| 48 | u32 | date | The day of the drive **in UTC**: days since 1970-01-01, 0 for "not said" |
| 52 | u32 | updates | 1 to 108 000 |
| 56 | u32 | presses | Entries of the list of buttons |
| 60 | u32 | checks | Check values: updates ÷ interval, rounded up |
| 64 | u16 | interval | Updates between two check values: 60 or a multiple of it. We write 240 (4 seconds) |
| 66 | u8 | length of the track's name | 0 to 32 |
| 67 | u8 | length of the driver's name | 0 to 255 |
| 68 | 8 bytes | car's numbers | Hash of the car that was driven (§2.6) |
| 76 | 8 bytes | collision meshes | Hash of the meshes that were driven on (§2.6) |
| 84 | u32 | length of the parts | In bytes (§2.3) |
| 88 | bytes | track's name | Built-in tracks only, e.g. `sta/easy/0`. 1 to 32 of A to Z, a to z, 0 to 9 and `/`. **A hint:** the fingerprint decides |
| | bytes | driver's name | UTF-8, see below |
| | 4 bytes each | buttons | u16 buttons, u16 for how many updates (1 to 65 535) |
| | 8 bytes each | check values | §2.7 |
| | bytes | parts | §2.3 |
| | 20 bytes | SHA-1 | §2.1 |

**The driver's name** has 1 to **64 characters** (code points) **and** at most **255 bytes**. These are not allowed; the list is the format's and does not
change with Unicode:

- anywhere: U+0000 to 001F, 007F to 009F (control); 061C, 200B, 200E, 200F, 2028 to 202E, 2060 to 206F, FEFF, FFF9 to FFFB, E0000 to E007F
  (they turn the direction of text, or cannot be seen);
- as the first or last character: U+0020, 00A0, 1680, 2000 to 200D, 202F, 205F, 3000 (spaces and joiners).

A name that breaks this, or is not UTF-8, is **left out and the reader says so; everything else in the file counts**. The same holds for the hint of
the track's name. A writer refuses to write one.

**The balloon** says which of the game's three shapes was driven on. A balloon that has a shape of one's own (2.5) has only that one: then it is 0.

**There is one way to write a block.** Neighbours in the list of buttons differ, unless the first of them has 65 535 updates. The counts add up to
`updates`. Everything unused is 0. A reader writes what it read again and compares the bytes.

**Buttons** are the console's bits, as the race reads them: A 0x001, B 0x002, right 0x010, left 0x020, up 0x040, down 0x080, R (horn)
0x100, X 0x400, Y 0x800. No other bit is set. R sounds the horn when it is **pressed**, not while held, and only while X and Y are taken, so not
in the run-out ([physics.md](physics.md) §5.1). The buttons are cleaned as the game cleans them: left and right are never both set, nor up and down
([physics.md](physics.md) §5.1).

**Not in it:** finish time and splits, which the game's part has (one truth); how many pictures each update stood for, because only the run-out
counts them, and the list of buttons already says how many updates there were; paths, the computer, the time of day, anything of the
game's data.

### 2.3 Parts: room for later

After the check values comes a list of parts, up to the SHA-1:

| Type | |
|---|---|
| u16 | Number of the part, 1 to 32 767. **Bit 15: must be understood** |
| u32 | Length of what follows |
| bytes | |

- The numbers rise, and none is there twice.
- **A reader skips a part it does not know, and keeps it** when it writes the file again, for example with another name. So a part must not depend on
  skin, names, date or other parts.
- If bit 15 is set and the reader does not know the part, the file is **newer** (§2.1): its buttons are not used. Only for something that changes
  what the buttons do.
- A new version of the block is only needed when something in §2.2 has to change.

| Part | |
|---|---|
| 1 | **The track's layout**: the bytes of 2.5. Without bit 15. Its SHA-1 has to be the fingerprint; if not, it is of no use, and is kept as an unknown part is |
| 2 | **Who held the buttons**: one byte, 1 for a program, such as an agent that was trained. Without bit 15. Any other content says nothing and is kept. A person's drive has no such part |
| 3 | **Why it was not driven in one go**: a u32 of bits, 0 if it was. 1: somebody went back in time in it. 2: it goes on from another drive. 4: its buttons were changed by hand. Whoever does not know a bit keeps it. Without bit 15: the buttons are the drive all the same. Without the part nobody knows, which is so for every file from before there was one. It is only what the file says: anybody can write that |
| 4 | **The blocks of one's own that were driven on**: always there if the track has any, without bit 15. The fingerprint of the same track with the game's blocks (20 bytes, `tmds-layout-1`), how many own kinds (u8, 1 or more), and the 41 bytes of each as in 2.5. **It only helps to find track and blocks:** whether they are the right ones is decided by the fingerprint. If it is not written like this, or says something else than part 1, it is ignored and kept as an unknown part is |

**Part 2 is a word, not a proof:** whoever writes the file can leave it out, and files from before it do not have it. `tmds-py` always writes it (`write_ghost_of_program`);
`Block::driven_by_program` reads it. It stays when the file is written again with another name, and when a drive is given away.

**The layout is put in only when whoever makes the file agrees**, and never for one of the game's own tracks: that is the game's data. *One exception, which never leaves the person's library:* a drive on a solution of a puzzle has it there, and `to_give_away` takes it out of whatever is saved, exported or given to a program, since some of these blocks are the game's. It is
the track itself, for everybody who gets the file. Without it a ghost of an own track can only be watched and checked by somebody who has the track.
**One of the game's tracks with blocks of one's own on it is still the game's:** whether it is one is asked of the same layout with the game's blocks. The shapes themselves are never in a ghost. And whoever gets several
ghosts sees by the fingerprint which of them belong to one track; that is said where somebody is asked.

**The game's part alone is not given away for a drive on own blocks:** it would look like a drive on the game's track.

### 2.4 What a run is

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

**On your own tracks** the real game begins at the defined start as well, whatever blocks lie beside it ([physics.md](physics.md) 9.4). Their laps can be 0: then the file has no table of
times, and no finish time.

### 2.5 The track's fingerprint

SHA-1 of:

| Bytes | |
|---|---|
| 14 | `tmds-layout-1` and a 0 byte |
| 1 | Environment: 0 Stadium, 1 Desert, 2 Rally |
| 1 | Laps, as the track stores them |
| 2 | Number of pieces, u16 |
| 5 for each piece | Id, x, y, z of its cell, rotation 0 to 3, **in the order of the race** |

It holds everything of a track that the drive depends on, and nothing else: not its name, author, date, time of day, goals or place
in a save.

- **A built-in track and your own one with the same layout have the same fingerprint.** The car cannot tell them apart, so a ghost
  of one is a ghost of the other.
- **The order of the race** is that of the track's file, but on a Rally track **every piece 57 comes first** (`raceTrackLoad`,
  `ov002_race_track.cpp:498-511`). The editor makes the same order when it opens a track (`editorGridAddPieces`, `ov002_editor_grid.cpp:176-190`)
  and saves the pieces in it (`trackLoaderPack`, `ov002_track_loader.cpp:238`). So a track that is opened and saved unchanged keeps its
  fingerprint. In the order of the file, 9 of the 131 built-in tables would get another one **(measured)**.
- **The order counts.** It decides the checkpoints' numbers (the columns of the game's table), which piece wins a shared cell, and
  the first of several starts. So the same picture built in another order is another track.
- **Every number of a piece** in the block and in the check values counts in this order: the piece ahead, respawn and checkpoint piece, near slots, bodies.
- **The laps count even where nothing is driven in laps:** the size of the game's table depends on them.
- **Race or platform is not in it.** The drive is the same; what is rated is in `kind`.

**With blocks of one's own** ([own-blocks.md](../studio/own-blocks.md)) that a car is driven on, it is the SHA-1 of a second form, with P pieces and K own kinds:

| Offset | Bytes | |
|---|---|---|
| 0 | 14 | `tmds-layout-2` and a 0 byte |
| 14 | 4 + 5 P | As above: environment, laps, number of pieces, and each piece **with the number of the game's block that it stands for** |
| 18 + 5 P | 1 | K, 1 or more |
| 19 + 5 P | 41 K | For each own kind: the number it stands for (1), the checksum of its shape on the ground (20), of the raised one (20) |
| 19 + 5 P + 41 K | P | For each piece: 0 for the game's block, n for the nth own kind |

- **A checksum** is the SHA-1 of the whole `.hzc` file ([hzc.md](hzc.md)). It is 20 zero bytes if the block has no such shape, or if no piece of this block on this track is driven on it. A block with one shape for both heights has it as
  the one on the ground.
- **A kind** is a number and its two checksums. Blocks whose kinds are then equal are one. One with two zeros is the game's block and not in the list, and so is a block that only looks different.
- **Kinds are numbered** from 1 by their first use in the order of the race.
- **There is one way to write it.** A reader refuses two equal entries, two zeros, a kind without a piece or not in its order, and a piece whose number is not that of its kind. And after placing, the same bytes have to come out again: only
  then is it known what is driven on.
- **A track without an own kind has the first form, always.** Whatever these two cannot say gets a new head, never a new meaning.

**How own kinds are placed** decides drives as well, and is as permanent. There are two rules, one for the variants and one for the names; everything else is as in the game ([tracks.md](tracks.md) 3.5, [collision.md](collision.md) 2.1).

1. **Neighbours are counted by kind.** Where the game gives pieces of one number that touch each other separate meshes, two pieces are alike here if they have the same number **and the same kind**.
2. **Names decide who shares a mesh,** and are compared without regard to case. The piece is of the nth own kind, and v is its variant after rule 1:

| | Name |
|---|---|
| **Its shape,** at both heights, also where the kind has no shape there and is driven on the game's | `<folder>/own-n-<model>v_dup` |
| **Each of its pillars** | `<folder>/<pillar's model>v_dup`, **always as in the game,** with the v of the piece above it |
| Shape and pillars of a piece of kind 0 | as in the game |

`<model>` is the game's for this block at this height. Pillars always have the game's shapes.

- **What follows from that:** two kinds never share the mesh of a shape. **Pillars are shared by whoever has the same ones,** as in the game: blocks of different numbers (in Rally 0x2d, 0x38, 0x3f and 0x4c have the same pillars, and so have 0x5e and 0x5f), and two kinds of one number.
  Each counts its own neighbours only, so two of them beside each other can both have the variant 0. A mesh is in one place, and one of the two then lacks a pillar: a car drives through it. That is part of the drive.
- **A block that is replaced everywhere on a track is driven on exactly as in a copy of the game with other files for it.** Compared with the game's own code and with the real game, those pillars included ([oracle.md](../oracle.md), "M23").
- **Mixed kinds are what the game does with a block that was added to it beside the old one,** on the old one's pillars. Compared with the game's code, and with the running game in an emulator ([own-blocks.md](../studio/own-blocks.md) 7.7). And an added one that stands on a track *without* the block it was made after is the same as that block replaced.
  - **Decided on 2026-12-25,** before anybody had a drive on mixed kinds. Until then the pillars of mixed kinds were to have names of their own, and no game could have agreed with that in both cases.
- **By number, not by kind,** the game treats 0x39, which it loads first, and 0x2d, whose pillars stop above a 0x39 ([tracks.md](tracks.md) 3.4). An own kind of one of them has its number, so the same holds for it.

### 2.6 Car and meshes

The fingerprint says which track it is, `car` which kind of car. These two hashes say with **which numbers** they were driven, so that another
version of the game, or a changed car, is noticed as what it is and not taken for a mistake. Each is the first 8 bytes of a SHA-1 over a name and
i32 numbers, little-endian. A truth value is 0 or 1.

**The car**, `tmds-car-1` and a 0 byte, then: kind; the four wheels' places; their radii; the four corners; the roof point; gravity; bounce; spring
steering; top speed; half of the first gear's speed; number of forward gears; per gear, and then for reverse: ratio, start rpm, torque, whether it has a downshift
rpm, that rpm or 0; upshift rpm, highest rpm, rpm of full engine braking, torque of engine braking; for the surfaces -1 to 11 the five numbers in force:
side friction, steering when fast, when slow, angular friction, drag; then the 54 plain numbers of `config/vehicles` in the order of
`CarNumbers` (`tmds-core`, `cars/params.rs`).

**The meshes**, `tmds-meshes-1` and a 0 byte, then: number of bodies; per body (every piece, then its pillars) the number of its mesh, counted by
first use; per mesh: number of vertices, x, y, z of each; number of triangles, three vertex numbers of each; a surface for each triangle, -1 for none; 0 without a
grid, else 1, cells in x, y, z, origin, cells per unit (three i64), where each cell's triangles begin and where the last end, and the triangles
of all cells. **A mesh is counted once for each name without its variant** (`_dup`), names compared without regard to case. So each own kind has meshes of its own, one for each height it stands at, even where it is driven on the game's
shape. Pillars are the game's, one mesh for all that have the same ones.

**A drive with changed physics is never written**, not even without the block: the game's format cannot say that its time is not real.
Track, kind and balloon variant are not asked for when writing. They are those of the world that was driven in.

### 2.7 The check values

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
3. the near pieces: five slots (255 for an empty one), the piece ahead (255 for none); then the number of shapes, and each shape in order: its body and the body whose place its mesh has. Bodies are counted
   through all pieces, each piece first and then its pillars;
4. the buttons of the last update, and 0. (The 0 is the reason of a stop, which no run in a file has but the end of a race: 0 until
   somebody drives on after it.)

They are the state of [physics.md](physics.md) §4. Truth values are 0 and 1.

## 3. Checking a file

1. Find the track by its fingerprint: among the game's, among one's own, or in the file (§2.3). Not found: it cannot be checked, and is watched.
2. Load it with the block's balloon variant and the car. Compare kind, car and the two hashes (§2.6). If one is not the same: it cannot be checked.
3. Drive the run. Compare the check values, **every byte of the game's part**, and the respawns.

The result is **the same**, **not checked** with the reason, or **differs**, with the earliest place that shows it:

- a check value narrows it to 240 updates, for everything that is in the state, in the countdown and the run-out too;
- a record narrows it to **one** update, for what the recording shows: place, direction, lean, steering, springs. It can be late: a car 15 raw off is not
  recorded;
- a run that cannot be driven to its end says at which update it stopped, and why.

A file with another `physics` number is driven all the same. When it differs, that number is the likely reason.

A ghost that differs is still watched: what was recorded is shown.

## 4. Files from strangers

- Nothing is reserved from a number in the file before the number was compared with the file's length and the limits of 2.2.
- The longest run takes a fraction of a second to drive. Every wrong value ends as "damaged", never as a crash.
- Names are data: they are shown, never run, never used as a path. Our command line shows the driver's name only when asked (`--names`).
- A layout from a file is checked like any track of a stranger: number, place and turn of each piece, and then the game's catalogue.
- A drive that checks as "the same" is one the car can do with those buttons. That does not say that a person pressed them.

## 5. What was considered

- *Our block in front, or a file of our own:* the game and other tools could not read it.
- *A check value for each update:* the records already are one for almost everything.
- *Sizes of a few bits for the buttons:* the list is about 1 kB per minute; it is not worth another format.
- *Repeating the finish and the splits in the block:* two truths, of which one is wrong some day.
- *A new version for every addition:* old readers would lose the buttons each time. Hence the parts.
- *Everything as a part:* what every ghost needs has a fixed place, so that there is one way to read it.
- *Track, kind and balloon given by the caller:* they could be wrong. The world that was driven in knows them.
