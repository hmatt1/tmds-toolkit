# Ghosts: medal recordings, playback, splits

Status: spec for M6, written 2026-12-22 from the decompilation and checked on the supported ROM; spec-gate
fixes applied (validity check, short files, playback details). Implemented in `tmds-core::ghosts` (`tmds ghosts list`,
`tmds ghosts show`); compared with the game's own code, host-built ([oracle.md](../oracle.md), M6).

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the
anchor; line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code; **(inferred)** marks a conclusion from such facts.

Units: fx32 is 20.12 fixed point and "raw" is the integer. **u** is the game's length unit (1 u = 1 m on the speedometer).
A **record** is one frame of a recording, numbered from 0. A **tick** is one step of the race clock, 0x44 raw (0.0166 s).

Builds on, and does not repeat: [cars.md](cars.md) (matrix conventions §2.1, car assembly §2, ghost cars §6),
[tracks.md](tracks.md) (start matrix §5.3, checkpoints and laps §5, medals §2.5), [track-pieces.md](track-pieces.md) §5.3
(trigger rectangles).

## 0. Summary for implementers

- A file is a small header and a stream of variable-length records, one per game frame, no compression.
- Record i belongs to race time **i × 0x44 raw**. Playback is one record per update, nominally 59.83 per
  second, without interpolation.
- **The declared stream size is right in 268 of the 270 files (ROM).** Bytes after it are leftovers and are ignored. In the
  other two it is too large, and the recording is complete all the same (§3).
- **One file is damaged:** `ghosts/ral/extreme/0/silver.bin` is good for its first 28.8 s only (§3.4).
- A decoder needs a validity check (§3.5); the game has none. The check verifies a stream up to `dataSize`. It cannot replace
  `dataSize`: some leftover bytes pass it too.

## 1. File layout

`ghosts/<env>/<difficulty>/<n>/<medal>.bin`; the medal is `bronze`, `silver` or `gold` for ghost 0, 1, 2 (`GhostPlayer::load`,
`src/overlay2/ov002_ghost_player.cpp:94-105`; [tracks.md](tracks.md) §2.5). Little-endian, read by
`CarRecording::loadFile` (`src/race/car_recording.cpp:421-448`):

| Offset | Type | Field | Unit | Used by |
|---|---|---|---|---|
| 0 | s32 | `version` | must be 4 | anything else: nothing more is read, and the ghost has no recording data |
| 4 | u32 | `finishTime` | fx32 seconds | medal grade, HUD target, ghost menu ([tracks.md](tracks.md) §2.5); the split at the finish (§6) |
| 8 | u32 | `dataSize` | bytes | size of the buffer, and where playback stops (`readFrame`, `:300`) |
| 12 | u32 | `lapCount` | laps | only the size of the table below |
| 16 | u32 | `checkpointCount` | checkpoints per lap | the table's size and index |
| 20 | u32 × (`lapCount` × `checkpointCount`) | `checkpointTimes` | fx32 seconds | splits (§6). Skipped when either count is 0 |
| then | u8 × `dataSize` | records | | §2 |

- There is **no** flags field, checksum, track name, car, skin or player name. `recordDetail` (§2.4) is not stored either.
- The loader checks nothing but the version. A decoder must bound `lapCount × checkpointCount` by the file's size before
  it allocates.
- `checkpointCount` includes the start line on a multilap track ([tracks.md](tracks.md) §5.1).
- **No code that writes this file was found.** The game makes recordings in memory with the same class (`writeFrame`); the
  "save ghost" screens exist, but no writer behind them was found ([inventory.md](inventory.md) §5).

**(ROM)** All 270 are version 4. Lap and checkpoint counts equal the track's own in every file. Every time is a multiple of
0x44.

## 2. Records

### 2.1 Layout

`CarRecording::readFrame` (`car_recording.cpp:299-417`) and `writeFrame` (`:145-285`). A record is a flag byte, then the
fields whose bit is set, **in this order** (not in bit order):

| Order | Flag | Field | Data | Coding |
|---|---|---|---|---|
| 1 | 0x01 | up (matrix row 1) | 3 × s16 | difference, raw |
| 2 | 0x02 | forward (row 2) | 3 × s16 | difference, raw |
| 3 | 0x08 | position x, z | 2 × s16 | difference, raw; y unchanged |
| 3 | 0x10 | position x, y, z | 3 × s16 | difference, raw |
| 3 | 0x20 | position x, y, z | 3 × s32 | absolute, raw |
| 4 | 0x40 | steering | s8 | absolute, × 64 → fx32, −1..1 |
| 5 | 0x04 | body lean | s8 | absolute, × 8 → fx32 radians |
| 6 | 0x80 | wheel compressions | 4 × u8, wheel i in byte i | absolute, × 2 → raw u |

A record is 1 to 31 bytes. The reader takes the first of 0x08, 0x10, 0x20 that is set; the writer never sets two.
Wheel order is that of [cars.md](cars.md) §2.3.

A record without data (flag byte 0) is valid: nothing changed.

### 2.2 State carried from record to record

Everything. A field that is absent keeps its value. Before record 0 (`rewind`, `:67-83`; `begin`, `:96-108`):

- the **packed matrix** is the identity: up (0, 1, 0), forward (0, 0, 1), position (0, 0, 0);
- steering, lean, wheel angle and compressions are 0.

So record 0 holds the difference from the identity, and in practice an absolute position.

**Keep the packed matrix apart from the pose.** Differences are added to the packed matrix, which is never normalised. The
pose (§4) is computed from a copy (`:412-416`). Adding differences to a normalised matrix drifts.

### 2.3 What the writer leaves out

- A row or the position is written only when it has moved by **more than 15 raw** since the last written value (`VEC_Mag`,
  `:156-168`). The error does not add up, because the writer compares with its own packed matrix. So a decoded position is
  within 15 raw (0.004 u) and a row within 0.21° of the real car.
- 0x08 is used when y is exactly unchanged, 0x10 when every difference is under 0x7FFF (8 u), 0x20 otherwise (`:226-265`).
- Steering is `>> 6`. Lean is `>> 3`, then clamped to ±127 (±0.248 rad, 14.2°). Compression is the *drawn* compression
  ([cars.md](cars.md) §2.3) `>> 1`, capped at 255 (510 raw). Each is written only when its stored value changes (`:172-197`).
- There is no lower limit on the compression: a negative one would spill its sign bits into the bytes of all higher wheels
  (`:188-192`). It does not happen with the ROM's cars, whose `WheelTravelVisualMin` is positive.
- Recording stops without notice when 0x30 bytes or fewer are left in the buffer (`:150-152`). The game's buffer is
  0x1E000 bytes (`recordingBufferSize`, `src/race/recording_manager.cpp:24`). **(ROM)** Eight medal ghosts are larger than
  that, up to 161 370 bytes, so they were not made with the retail game (inferred).

### 2.4 Full and reduced detail

`recordDetail` (1 by default) = 0 drops steering, lean and compressions (`:171`). Only hot-seat recordings do this, and they
are never in a file. **(ROM)** Every medal ghost has full detail. [cars.md](cars.md) §6 says how to treat a recording without it.

### 2.5 Records and time

One record per race update: `updateRace` calls `RecordingManager::stepRecording`, before the physics, once the player has
started (`src/race/update_race.cpp:160-173`; `recording_manager.cpp:93-98`). The race clock adds one tick per update
(`raceHudUpdate`, `src/overlay2/ov002_race_hud.cpp:812-820`; `Timer::advanceFrames`, `src/core/startup_globals.cpp:79-90`):
`frameTime` = 0x44 raw, the rounded inverse of the 59.83 Hz refresh rate (`:50,56`).

- **Record i ↔ race time i × 0x44 raw.** Record 0 is the car at the start as the clock starts.
- **While record i is on screen, the running clock already shows (i + 1) × 0x44:** the ghost is placed first and the HUD adds the
  tick afterwards, in the same update (`update_race.cpp:163,173`). Checkpoint and finish times are taken in between and use i × 0x44.
- **Race time is not wall time.** 0x44 raw is 0.016602 s and a display frame lasts 0.016715 s, so the clock runs 0.68 % slow. At
  speed 1 a viewer plays 59.83 records per second and shows i × 0x44.
- 59.83 Hz is nominal: after slow frames the game runs up to three updates before it draws again, and sometimes fewer updates than
  frames have passed (`Application::runFrames`, `src/core/application.cpp:184-234`).
- The clock always advances by one tick outside network races, even after a slow frame (`ov002_race_hud.cpp:812-814`), so in
  the retail game records and ticks cannot drift apart. In nine medal ghosts they do (§7.3).

## 3. Where a stream ends: the size anomaly

**(ROM)** After the header, 257 files hold more bytes than `dataSize` (3 to 1578), 11 hold exactly that and 2 hold fewer.
Three separate causes. Offsets in this section count from the first record, not from the start of the file.

### 3.1 The extra bytes are leftovers, not data

- In **all** files but the three of §3.3 and §3.4, walking the records ends **exactly** at `dataSize`, and every record up to
  there passes the check of §3.5.
- The extra bytes do not continue the stream. Of the 251 longer tails (16 bytes or more) none passes the check to its end: 187
  fail in their first record, the other 64 after 1 to 33 records.
- Of the 252 files with at least 16 extra bytes, 240 have a stretch of 12 bytes or more that occurs in some ghost's stream,
  and in 175 the extra bytes are covered completely by such stretches. In 172 files the first stretch comes from **another**
  ghost (160 times the same environment, 108 times another medal of the same track), usually from nearly the same distance
  into that ghost's stream. In 68 it repeats the file's own last part. The rest probably comes from recordings that were not
  shipped.
- 209 of those 240 first stretches start at a source offset that is a multiple of 48.
- The amount is about 1 % of `dataSize`: 0.85 to 1.07 % in 235 files.

So they are **leftovers of other recordings, or of the same one, from the tool that exported the ghosts**. The source of the bytes is
shown by the data. How they got there is not known; the multiples of 48 suggest an intermediate form in lines of 48 bytes (inferred).
They are not padding and not a second stream. The game reads `dataSize` bytes and never sees them. A decoder skips them and
reports their count, so that every byte is accounted for ([verification.md](../verification.md), L1).

### 3.2 What the game does with a file that is too short

`loadFile` allocates `dataSize` bytes and reads what there is. A short read is not noticed (`:438-442`;
`dsPackedFile::read`, `src/io/packed_file.cpp:79-107`), and the memory is not cleared (`operator new[]` is `dlmalloc`,
`src/core/game_allocator.cpp:111-113`). `readFrame` tests only the start of each record against `dataSize` (`:300`). It would
therefore play the file's leftover bytes and then whatever the memory held before.

### 3.3 The two short files: the header is wrong, the recording is complete

`ghosts/sta/practice/0/gold.bin` and `ghosts/sta/practice/4/gold.bin` hold 2500 and 973 bytes less than declared.

- The check of §3.5 stops at offset **19 330** and **29 069**, after 1155 and 1688 records. Both are exactly **99 records after the
  finish**, where 125 other files end.
- **First file, the end is proven:** all 206 bytes from 19 330 on are a copy of the same track's bronze, from its offset 19 332, and the
  byte before does not match. Its `dataSize` equals that bronze's too, the only size shared by two files.
- **Second file, the end is very likely:** the 307 bytes after it have no known source. The check gives only an upper limit, but
  an earlier end could differ by a few records at most, because 252 files have 94 to 100 records after the finish.
- The remainders are 1.07 % and 1.06 % of the stream, as in §3.1.

So `dataSize` belongs to another recording (inferred for the second file) and **nothing is missing**. A viewer ends them at the
offsets above.

In the game, both ghosts drive normally, finish and coast. About 1.65 s after the finish their pose starts to follow the 206 or 307
leftover bytes, read as records, and then uncleared heap memory until `dataSize`. This can be seen only if the player is still
racing then.

### 3.4 The damaged file

`ghosts/ral/extreme/0/silver.bin` is longer than declared, but its stream breaks at offset 30 430 (record 1736, 28.8 s):

- the bytes at 30 432..30 511 are **the file's header again**, all 80 of them, followed by the stream's first 30 432 bytes
  again;
- after that repeat, 18 508 bytes (1109 records) are valid as differences and end 1.02 % before the end of the file.

**The damage is in the ROM, not in the extraction:** the file inflated with an independent zlib has the size and CRC-32 stored in
the archive (80 342 bytes, `227E394A`), and its first 30 512 bytes (header and 30 432) occur again from file offset 30 512.

The lengths fit one explanation: the export wrote its first part twice, the second time in place of the second part. 30 720 bytes
(640 × 48, about 1790 records) of the drive are **lost** (inferred). The last 1109 records cannot be placed, because the position and
rows they add to are gone.

In the game this silver ghost drives correctly for 28.8 s, jumps 368 u, returns to the start at record 1746, repeats the first
part with a wrong orientation, and leaves the map at record 3503. Its medal time and splits come from the header and are not
affected.

### 3.5 Validity check

For each record that starts before `dataSize`: decode it, **encode the new state again by the writer's integer rules, and compare the
bytes**. The stream is valid up to the first record that differs, does not fit into `dataSize` and the file, or fails the row test.

The writer's rules (`writeFrame`, `car_recording.cpp:155-284`), with d the difference to the last packed value:

| Field | Written when | Therefore never in a valid record |
|---|---|---|
| 0x01, 0x02 rows | `VEC_Mag(d)` > 15 | dx² + dy² + dz² ≤ 240 |
| position, any form | the same test | the same |
| 0x08 | dy = 0 and \|dx\|, \|dz\| < 0x7FFF | ±0x7FFF, −0x8000 |
| 0x10 | dy ≠ 0 and all three < 0x7FFF | dy = 0; ±0x7FFF, −0x8000 |
| 0x20 | otherwise | every axis difference below 0x7FFF |
| 0x40, 0x04, 0x80 | the stored value changes | an unchanged value; lean −128 (the clamp is ±127, `:177-182`) |

`VEC_Mag` rounds: it is (⌊√(4 · sum)⌋ + 1) >> 1, so "> 15" means a **sum of squares of 241 or more**. Use integers.
239 and 240 are not sums of three squares, so the largest sum that is left out is 238 (234 for x and z alone).

**Row test:** the packed up and forward rows keep a length within 4096 ± 64 raw. This limit is **empirical**, not a rule of the writer:
valid ROM records stay within 4082..4104. It matters: without it the check passes four leftover records of `sta/practice/0` gold.
They must also stay perpendicular: |up · forward| at most 256 raw (3.6°), empirical as well. **(ROM)** At most 27 raw; packing
alone can add about 30 (two rows, each up to 15 raw off). Without this limit a crafted file can turn one row onto the other in valid
steps, and the shown matrix collapses.

**What the check does not do.** It verifies a stream; it does not find its end alone.

- 64 leftover tails have at least one record that passes (§3.1). In those files only `dataSize` gives the end.
- **A 0x00 byte always passes**, as an empty record. Zero padding decodes as a car that stands still.
- So when `dataSize` is too large, the first failure is an **upper limit** for the true end. For the two files of §3.3 other evidence
  supports it.

**(ROM)** 815 020 records pass. The check fails before `dataSize` only in the three files of §3.3 and §3.4, at the offsets given
there. The smallest sum of squares in the ROM is 241.

Result to report: `valid to dataSize`, `declared size too large` (first failure after the finish record), or `damaged from record n`
(before it). Valid is not yet complete: `writeFrame` stops without notice when the buffer is full (§2.3), so a recording can end before
its finish. Decide that by the path (§7.2), not by the clock: `ral/medium/2` and `des/extreme/4` bronze end 1 and 16 records before
their finish time and cross the line all the same (§7.3).

## 4. From a record to a pose

`readFrame` (`:385-416`), after adding the differences:

1. Copy the packed matrix.
2. row 1 = `normalize(row 1)`; row 2 = `normalize(row 2)`.
3. row 0 = `normalize(row 1 × row 2)`. The cross product rounds each component: 64-bit sum + 0x800, `>> 12` (`:289-297`).
4. row 3 = the packed position, unchanged.

`normalize` is `VEC_Normalize` (`src/vendor/NitroSDK/src/fx/src/fx_vec.c:358-384`); a zero vector becomes (0, 0, 1)
(`src/collision/fx_vec3_impl.h:15-24`). Rows 1 and 2 are normalised separately and are **not** made perpendicular. **(ROM)** Their
dot product stays under 27 raw (0.4°). Keep it: the game draws it.

This matrix **M** goes to the car unchanged (`GhostPlayer::update`, `ov002_ghost_player.cpp:121-124` → `Player::placeCar`,
`src/overlay2/ov002_player.cpp:114-120`). It is the matrix "M" of [cars.md](cars.md) §2: rows left, up, forward, position. The
recorded lean becomes the car's `bodyRoll`, applied as in [cars.md](cars.md) §2.2.

| Value | Source |
|---|---|
| Position, orientation, lean | recorded |
| Suspension, steering | recorded; the game shows them only at level 0, which medal ghosts never have ([cars.md](cars.md) §6) |
| Wheel spin | not recorded; −0x800 raw per moving record, in the wrong direction ([cars.md](cars.md) §6) |
| Lamps, engine, gear, rpm, sound, smoke | not recorded; the game sets none of them for a ghost. What our app shows instead: [car-effects.md](car-effects.md) |

**No interpolation:** each update shows exactly one record.

## 5. Playback

### 5.1 In a race

- **Before the start.** `GhostPlayer::reset` rewinds the recording and sets `waiting`; `Player::reset` puts the car on the start
  matrix (`ov002_ghost_player.cpp:195-207`; `ov002_player.cpp:136-154`). `update` does nothing while waiting (`:117-119`).
- **Start.** When the countdown reaches 0, `playerManagerStartAll` starts all players (`RaceState::updateCountdown`,
  `src/race/race_state.cpp:454-464`). The countdown runs from 0x3000 (`raceHudRestart`, `ov002_race_hud.cpp:319-339`) in steps of 0x44,
  i.e. **181 updates**, about 3.03 s. The next update shows record 0. **(ROM)** Record 0 is 0.006 to 0.058 u from the start
  matrix (the car resting on its springs, [cars.md](cars.md) §2.4), and record 1 has the same position.
- **After the finish.** The recording goes on: the car coasts without throttle until the race state ends, 100 frames after the
  finish (`RaceModeRace::update`, `src/overlay2/ov002_race_mode_race.cpp:134-151`). **(ROM)** 252 files have 94 to 100 records
  after the finish tick, 127 of them 99.
- **End of the data.** `readFrame` sets `atEnd` and changes nothing more (`:300-303`). Nobody reads `atEnd` for medal ghosts: the car
  **stands still at its last pose**, still drawn, until the race is over. Only the replay of the player's own last race starts
  again from the beginning (`ov002_race_mode_race.cpp:106-112`).
- **Restart and respawn.** A restart from the start line rewinds the ghosts. When the *player* goes back to a checkpoint, the
  ghosts drive on (`RaceState::restart`, `race_state.cpp:239-246`).
- **Hidden ghosts** still advance; `update` does not test `active` before stepping.

### 5.2 Teleports inside a recording

If the recorded player returns to a checkpoint, recording and clock go on, and the car's jump becomes one 0x20 record (or 0x10 when
under 8 u on every axis). **(ROM)** No medal ghost has one: 0x20 occurs only in record 0, and the longest step is 2.34 u. A
viewer that interpolates must also handle other recordings: a jump under 8 u looks like any 0x08 or 0x10 record, so the flag is not
enough. Do not interpolate across a 0x20 record **or a step longer than 4 u** (860 km/h; an empirical limit), **or when the up or the
forward row changes by more than 2048 raw** (29°): a return over less than 4 u can turn the car over in one valid record, and halfway
the row would be 0. **(ROM)** The largest change is 1057 raw. With the limits of §3.5 no matrix in between comes near to collapsing.

**What the game does with the triggers on such a return** (`updateRace`, `src/race/update_race.cpp:120-173`), all in one update:

1. `RaceState::restart` (`race_state.cpp:239-300`) resets the player. `LocalPlayer::reset` and `placeAtStart`
   (`ov002_local_player.cpp:132-173`) put the car on the respawn matrix, stop it, record anew on which side of every trigger it stands
   (`triggerListResetPoint`), and let its physics settle for 16 steps. The matrix that is recorded stays the respawn matrix.
2. `stepRecording` writes it: this is the record with the jump.
3. The physics takes one more step, and `triggerListUpdate` tests the triggers along the way from the respawn matrix to where the
   car now is. On flat ground that is straight up or down, so nothing ahead of the car is passed. The recording has this place as the
   **next** record.

A path check must do the same: reset the sides at the jump's record, test nothing there, and go on with the next record. A test at the
jump's own record would look 3 u towards +z from a standing car and count checkpoints the game does not. A return of less than a jump
cannot be told from driving.

One thing is not in any recording: where the last update before the return left the car, because the respawn matrix takes its record. What
that update passed is lost.

### 5.3 Laps

Nothing in the stream marks a lap. Laps come from the checkpoint table (§6).

### 5.4 Seeking

The stream only goes forward: records have different lengths and depend on all earlier ones. **Decode the whole ghost once** and
keep an array of poses; no index is needed. **(ROM)** The largest ghost has 10 399 records, all 270 together 815 020.

### 5.5 Recipe

1. Read the header; decode records with the check of §3.5.
2. Pose array: M, lean, and the raw steering and compressions.
3. Clock T in ticks (it may be fractional). Shown record: `min(floor(T), last)`. Advance T by 59.83 × speed per second. Race time =
   T × 0x44 raw, stopped at `finishTime` or at the last record, whichever comes first.
4. Several ghosts share one T.
5. Before T = 0, show the car at record 0. After the last record, leave it there.
6. Car: level 2 (`lod3`) with lean and shadow, or the detailed mode ([cars.md](cars.md) §6).

**Overlapping cars.** The game's rules ([cars.md](cars.md) §2.9; `playerCarUpdate`, `src/overlay2/ov002_player_car.cpp:723-738`) have
two gaps that a viewer would notice:

- The pair rule hides silver near bronze and gold near silver **without asking whether the other ghost is shown**. A ghost that is
  switched off still moves, and can hide a visible one.
- Bronze and gold are never compared with each other.

For a viewer:

- Ghosts switched off take no part in any rule.
- **With a followed ghost:** hide any other within 0.32 u of it, and its shadow within 2.24 u, as the game does for the followed car.
- **All pairs of the remaining shown ghosts,** bronze and gold included, and all pairs when no car is followed: within 0.35 u draw only
  the lower medal, as the game does. Without this rule the three cars flicker through each other at the start.

## 6. Checkpoint times and splits

**Table index.** `getCheckpointTime(checkpoint, lap)` (`car_recording.cpp:450-459`), lap from 0:
`lap × checkpointCount + checkpoint`, except that the **last** checkpoint uses `lap − 1` when lap ≠ 0. Outside the table it gives 0.

The exception exists for the start line of a multilap track. Crossing it first reduces `lapsLeft` and then reports the last
checkpoint number (`RaceState::onFinishLine`, `race_state.cpp:350-357`), so the lap has already moved on. In the file it simply
means: **row = lap, column = checkpoint number, and the last column of a multilap track is the end of that lap.**

- Checkpoint numbers follow the order of the track's pieces, **not the driving order** ([tracks.md](tracks.md) §5.1). **(ROM)** On 26 of
  90 tracks the times within a lap do not rise with the number. Sort by time to list splits. The driving order is the same for all
  three medals and all laps.
- The end of the last lap is never stored: the finish calls `raceHudOnFinish` instead (`race_state.cpp:351-353`). **(ROM)** So the 75
  ghosts of multilap tracks have exactly one 0, the last entry; use `finishTime` there. All other entries are set.

**The HUD's comparison** (`raceHudShowSplitGhost`, `ov002_race_hud.cpp:369-401`): difference = race clock − the target ghost's table
entry, or its `finishTime` at the finish.

- ≤ 0: ahead, shown with "−" (`setAhead`); > 0: behind, "+" (`setBehind`). Shown for 120 frames, under the race time.
- It uses the header only, never the ghost car's position.
- Target: gold when all ghosts or gold are chosen, else silver or bronze; with no ghost, the next medal the player's best time has not
  beaten (`raceHudSetupTargets`, `:1098-1119`; `getNextTargetTime`, `:1141`).
- Digits: minutes, seconds, hundredths, cut off and not rounded ([tracks.md](tracks.md) §2.5).

**When a checkpoint counts** (needed only to check paths, or to show the crossing in 3D). `triggerListUpdate`
(`src/overlay2/ov002_trigger_list.cpp:392-448`) tests a point **ahead** of the car: position + direction of movement × 3.0 u
(Stadium), 3.5 u (Desert) or 2.0 u (Rally) (`:295`). The checkpoint counts when that point changes side of the trigger's plane inside its
rectangle (`TriggerPlane::crossedInside`, `src/collision/trigger_plane.cpp:39-67`). The clock value is then stored
(`localPlayerPassCheckpoint`, `src/overlay2/ov002_local_player.cpp:243-254`). So a checkpoint is passed 2 to 3.5 u *before* the car's
origin reaches it.

## 7. Census (ROM)

Two independent decoders read all 270 files to the end. `tmds-core` ran every path against its track's trigger matrices with the
game's fixed-point arithmetic. Records after the true ends of §3.3 and §3.4 are left out.

### 7.1 Counts and ranges

| | Value |
|---|---|
| Files / tracks | 270 / 90 |
| Laps: 1 / 2 / 3 | 198 / 9 / 63 files |
| Checkpoints per lap | 1 to 12, at most 36 table entries |
| Finish time | 16.4 to 171.0 s (987 to 10 302 ticks) |
| Records per file | 1085 to 10 399 (without the damaged file's lost part); 815 020 in all |
| Record size | 1 to 30 bytes, 16.9 on average |
| `dataSize` | 16 762 to 161 370 bytes |
| Distinct flag bytes | 77 |
| Records with 0x01, 0x02 | 293 012, 574 383 |
| Records with 0x08, 0x10, 0x20 | 170 178, 644 161, 270 (each file's record 0) |
| Records with 0x40, 0x04, 0x80 | 326 031, 378 839, 620 681 |
| Empty records | 296 |
| Row differences after record 0 | −1053 to 993 raw |
| Position differences | −8600 to 9488 raw per axis; longest step 2.34 u |
| Steering byte | −64 to 64 (the full range) |
| Lean byte: Stadium / Desert / Rally | −39..38 / −127..127 / −52..51 |
| Compression byte | 20 (Stadium, Desert) or 102 (Rally) to 255 |
| Position | x, z −48 to 656 u; y −0.8 to 118.2 u |
| Highest speed, §8 formula (cut off, not rounded: `Speedometer::update`, `src/hud/speedometer.cpp:95-98`) | 503 / 417 / 418 km/h (Stadium / Desert / Rally) |

No flag bit is unused, and no file lacks one of the detail fields.

### 7.2 Paths against tracks

- **All 269 undamaged ghosts pass every checkpoint on every lap and end the race at a finish line,** by the game's own lap rules
  ([tracks.md](tracks.md) §5.6).
- In 250 of them the finish is crossed at **exactly** record `finishTime / 0x44`, and 1604 of their 1607 checkpoint times agree to the
  record as well. This confirms §2.5, the look-ahead distances and the trigger geometry together. The other three are explained
  in §7.3. The rounding of `triggerListUpdate` (`ov002_trigger_list.cpp:392-448`) and `TriggerPlane::crossedInside`
  (`trigger_plane.cpp:39-67`) matters: twice the tested point is within 1 raw of the plane, and floating point is a record off.
- In 11 files everything is exactly one record later. **This is what the retail code gives** (it records before the physics step, §2.5).
  The other files come from a version that recorded one step later (inferred). One record is 0.017 s, so a viewer can ignore it.
- The other 8 undamaged files are those of "clock ahead of the records" in §7.3.
- Damaged silver: it passes its first five checkpoints before the break, with the same clock drift.
- **Record 0 is tested too,** along the step from the start matrix. That step is 0.006 to 0.058 u long in all 270 ghosts (§5.1). A car
  that has not moved at all has no direction, and the game then takes +z, whichever way the car faces. No built-in track has a
  trigger that close to the start, so this changes nothing for the medal ghosts. In a live race the triggers are also tested in the
  countdown; the first of those updates settles the car, the others look towards +z. `run_track` counts what they pass at record 0
  or 1.
- **The retail game's records are one later than its crossings:** what an update passes at clock t is found at record t + 1. A race driven
  and recorded with the game's own code confirms it ([oracle.md](../oracle.md), M6).

### 7.3 Anomalies

| What | Where | Consequence |
|---|---|---|
| Declared size too large | `sta/practice/0` gold, `sta/practice/4` gold | §3.3; complete |
| Damaged | `ral/extreme/0` silver | §3.4; 28.8 s usable |
| **Clock ahead of the records** | 9 files: `des/bonus/0` (all three), `sta/extreme/2` bronze and silver, `ral/extreme/0` bronze and silver, `des/extreme/4` bronze, `ral/medium/2` bronze | below |
| Checkpoint time does not fit | `sta/extreme/0`, checkpoint 2, all three | below |
| Stronger lean than the car has | 39 of the 90 Desert ghosts | below |
| Unusual length after the finish | 4 files with 200 records, 3 with 455, 583 and 840; `ral/bonus/3` bronze and silver with 92 and 93 | the car coasts; play them |

**Clock ahead of the records.** In these files the table's times grow away from the records steadily, by 45 to 114 ticks (0.75 to
1.9 s) at the finish of the eight undamaged ones. The clock counted dropped frames and the recording did not (inferred; the retail clock
cannot do this, §2.5). Since the game plays one record per frame, **these ghosts reach the finish earlier than their own medal
time**, and so do they in a viewer that follows the game. Two of them even have fewer records than finish ticks (16 and 1 fewer).

**`sta/extreme/0`, checkpoint 2.** It is a ring (piece 128) in mid-air over a jump. The table's times come 26 records (0.43 s) after the
path crosses the ring's trigger. In all three ghosts they fit a trigger 31.3 to 32.3 u further along the jump; a cell is 32 u. The
trigger geometry itself is right: the same piece is a checkpoint on six other tracks, and there all 21 times agree to the record. That
the ring was moved by one cell after the ghosts were recorded is an inference.

**Lean.** `BodyRollMax` allows bytes of −39..38 (Stadium), −52..51 (Rally) and −90..89 (Desert); the ranges are uneven because the shift
rounds down. Stadium and Rally use exactly these. 39 Desert ghosts go beyond, up to the writer's own limit of ±127, so they were
probably recorded with other car numbers (inferred). Show the lean as recorded.

## 8. What a viewer can offer

| Feature | Honest? | How |
|---|---|---|
| Play, pause, scrub, any speed | yes | §5.5. Between records at slow speed: hold (the game) or interpolate, labelled as an addition |
| Speed | yes | below |
| Driven path | yes | the positions, a line through the car's origin; mark checkpoints at their times |
| Splits, gaps between medals | yes | from the tables (§6), as the HUD does |
| Three medals side by side | yes | one clock. Mark the nine files of §7.3: car and table disagree there |
| Distance, height, air time | distance and height yes | sum of steps; air time is not recorded (compression has no "no contact" value) |
| Steering | yes | the recorded value is the car's *smoothed* steering ([cars.md](cars.md) §2.3), not the button |
| Accelerator, brake, gear, rpm, drift, surface | **no** | not in the data. Do not derive "inputs" from speed |

**Speed.** `Player::update` (`src/overlay2/ov002_player.cpp:156-169`) works on ghosts too: velocity = `FX_Mul(P_i − P_(i−1), 0x3BD38)` per
component, speed = `VEC_Mag`. The HUD shows `FX_Mul(speed, 14746) >> 12` km/h (× 3.6, cut off; `Speedometer::update`,
`src/hud/speedometer.cpp:95-98`). With recorded positions this is **exactly** what the game's speedometer shows when it follows a ghost
in a replay, **from record 1 on**. At record 0 the game measures from the start matrix (`ov002_player.cpp:147,165`), which gives up to
about 12 km/h for one update although the car stands still; show 0 there. The live car's reading can differ by up to about 2 km/h,
because each recorded position is up to 15 raw off. A graph may be smoothed; the number should not be.

**Playback needs beyond the car assembly of [cars.md](cars.md):** the pose array, a clock in ticks, per-ghost skins (three different ones
from 0..12, [cars.md](cars.md) §6), the overlap rule, and start lamps if the countdown is shown ([tracks.md](tracks.md) §5.4).

## 9. Checks for Phase B

- **L1:** header + valid records + leftovers = file size for all 270; every valid record encodes back to the same bytes; the ends and
  results of §3; the census of §7.1.
- **L2** against the game's code: `readFrame` on every file up to its true end (packed matrix, pose, steering, lean, compressions);
  `loadFile`, `getCheckpointTime`; `writeFrame` for the encoder, with generated poses on both sides of every limit in §3.5: sums of
  squares 238 and 241 (nothing lies between), axis differences 0x7FFE and 0x7FFF, dy 0 and 1, lean at ±127 and beyond. Keep compressions at 0 or above, or test
  the spill of negative ones (§2.3) on purpose.
- **Validity check:** hand-made records with sums 238 (rejected) and 241 (accepted), an 0x20 record with a small step, 0x10 with dy = 0,
  ±0x7FFF and −0x8000, lean −128, an unchanged steering byte; and a stream with **zero padding** inside a too large `dataSize`, which
  must be accepted as empty records and is a known limit.
- **Paths:** the counts of §7.2, with the tool's own trigger matrices.
- **L3** in melonDS: one medal ghost at the start, at a checkpoint and after its data ends; `ral/extreme/0` silver at 28.8 s;
  `sta/practice/0` gold after the finish.
- **Robustness:** truncated files, counts that overflow, a `dataSize` larger than the file, random streams.

## 10. Open questions

1. **Damaged silver.** *Default: play the valid 28.8 s, then stop with a note "recording damaged in the game's data"; splits from the
   header stay available. Do not imitate the game's wild ride, and do not guess where the last 1109 records belong.*
2. **Two wrong sizes.** *Default: end where the check stops (§3.3) and mention it only in the file details.*
3. **Nine ghosts whose clock runs ahead.** *Default: play as the game does, one record per tick, and show a note with the difference. An
   option may stretch the time between checkpoints to match the table, labelled as such.*
4. **Interpolation.** *Default: off at speed 1 (faithful); on below speed 1, linear for the position and normalised for the rows,
   never across a jump (§5.2).*
5. **After the finish.** *Default: play the coasting part with the race time stopped, then hold the last pose; the timeline marks the
   finish.*
6. **`sta/extreme/0` checkpoint 2.** The table's time is what the HUD uses. *Default: show the table's time; do not move the marker.*
7. **The game's behaviour in §3.3 and §3.4** is read from the code and has not been watched. *Default: confirm in melonDS (L3); no part
   of the decoder depends on it.*
8. **How the files were exported** (lines of 48 bytes, about 1 % too much) is inferred from the data; no such code is in the game. *Default: do not
   rely on it.*
