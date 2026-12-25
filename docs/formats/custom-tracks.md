# Custom tracks: the packed track, placement, medals, names, validity

Status: spec for M8, written 2026-12-22 from the decompilation; spec gate passed; read by `tmds_core::custom`; the
oracle has run: the game's own code packed, read, placed and checked the same tracks ([../oracle.md](../oracle.md), M8). Read-only:
this document describes how to read and show a track. How one is written: [into-the-game.md](../studio/into-the-game.md).

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the anchor;
line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), **(inferred)** a conclusion, **(by reading)** a behaviour followed through the code
but not run.

Builds on, and does not repeat: [tracks.md](tracks.md) (placement §3, scene §4, start, checkpoints and laps §5, medals §2.5),
[track-pieces.md](track-pieces.md) (catalog, shapes, roles, trigger boxes), [strings.md](strings.md) (text encoding). Where the 60
saved tracks lie in a save file: [save.md](save.md).

## 0. Summary for implementers

- A custom track is one **packed track**: a bit stream of 409 header bits and 28 bits per piece, 52 to 496 bytes. The same bytes
  are in a save slot, in a "Send Track" transfer and in a network race.
- It has **no magic, version, length or checksum**. Its size follows from its piece count (§1.3), which is the only built-in
  check.
- It is placed exactly like a built-in **race** track. `tmds_core::tracks::place` needs no change (§2.5).
- Unlike a built-in track, it brings its own time of day, names and medal goals (§2.4, §3).
- **The game checks nothing when it loads one**, neither values nor whether its blocks are unlocked. A viewer checks the values
  (§1.4).
- A saved track may be unfinished: no author run, no start, no finish. Show it, and say what is missing (§5).

## 1. The packed track

### 1.1 Bit order

Written by `trackLoaderPack` (`src/overlay2/ov002_track_loader.cpp:196-252`), read by `trackLoaderUnpackInfo` (`:283-314`) and
`trackLoaderUnpack` (`:256-279`). The menus read the header with a second reader, `SavedTracks::parseInfo`
(`src/io/saved_tracks.cpp:228-256`): same fields, same order.

Bit n of the stream is bit `n & 7` of byte `n >> 3` (lowest bit first), and a field's first bit is its lowest
(`TrackLoader::readBits`, `ov002_track_loader.cpp:65-74`). **The four times are an exception:** each is four 8-bit fields,
**highest byte first** (`trackLoaderReadU32`, `:358-364`).

### 1.2 Fields

| Bit | Width | Field | Unit, range | Used for |
|---|---|---|---|---|
| 0 | 12 × (8 + 8) | track name, author name | bytes, **interleaved**: name[0], author[0], name[1], ... | §4 |
| 192 | 8 | `lapCount` | laps; the editor writes 1, or 2..50 | §2.4 |
| 200 | 1 | `isPlatform` | 0 race, 1 platform | mode and medals |
| 201 | 8 | `authorRetries` | retries 0..250; 0xFF none | §3 |
| 209 | 2 | `environment` | 0 Stadium, 1 Desert, 2 Rally | |
| 211 | 2 | `timeOfDay` | 0 `rise`, 1 `day`, 2 `set` | |
| 213 | 4 | `difficulty` | 0..4 practice..extreme, chosen by the author | **a label only**; read by the track settings screen alone |
| 217 | 7 | year | 0..99, from 2000 | "last updated" |
| 224 | 4 | month | 1..12 | |
| 228 | 5 | day | 1..31 | |
| 233 | 5 | hour | 0..23 | |
| 238 | 6 | minute | 0..59 | |
| 244 | 6 | "second" | **the hour again** (`:218`) | nothing useful |
| 250 | 32 | `authorTime` | fx32 seconds, s32; 0 none | §3 |
| 282 | 32 | `goldTime` | the same | |
| 314 | 32 | `silverTime` | | |
| 346 | 32 | `bronzeTime` | | |
| 378 | 8 | `goldRetries` | retries; 0xFF none | |
| 386 | 8 | `silverRetries` | | |
| 394 | 8 | `bronzeRetries` | | |
| 402 | 7 | `pieceCount` | 0..127 | |
| 409 | 28 each | pieces | below | |

A piece: **id 8, rotation 2** (quarter turns), **x 6, y 6, z 6** (grid cell). There is no variant field: raised models, pillars
and collision variants are worked out on load.

- **Date:** the console's clock when the track was last saved (`TrackInfo::stampDate`, `src/race/track_info.cpp:90-93`;
  `TrackEditor::saveTrack`, `src/editor/track_editor.cpp:2035-2059`). A received track keeps the sender's date. The lists show
  day, month, year, hour and minute (`SavedTrackScreen::showItemDetails`, `src/menus/saved_track_screen.cpp:245-296`). The real
  second is lost, so sorting by date is exact to the minute only.
- **Order of pieces:** the order of the editor's slots, not of placing: a new piece takes the first free slot
  (`editorGridAddPiece`, `src/overlay2/ov002_editor_grid.cpp:207-219`). The order matters: it decides checkpoint numbers, the
  first start piece and collision variants.
- **At most 126 pieces come from the editor.** Its slot 0 means "empty", and `editorGridIsFull` stops at 126 (`:691-706`). The
  format and the race loader take 127. In the editor the 127th piece of such a track would be lost (by reading, `:213-219`).

### 1.3 Size

`size = ceil((409 + 28 × pieceCount) / 8)`: 52 bytes for 0 pieces, 90 for 11, 493 for 126, 496 (0x1F0) for 127. Every count gives
a different size. The last byte always ends in **3 or 7 unused bits**, which the writer leaves 0 (`memset`,
`ov002_track_loader.cpp:200`).

The game never compares the size with the count: `trackLoaderUnpack` ignores its size argument (`ov002_track_loader.cpp:258`) and
reads as many pieces as the count says, past the data if need be.

### 1.4 Bad values: what the game does, what a viewer does

`trackLoaderUnpack` and `raceTrackLoad` (`src/overlay2/ov002_race_track.cpp:460-518`) test nothing but the save's checksum. In the
table, "refuse" means: do not draw the track, list it with its reason.

| Value | The game | Viewer |
|---|---|---|
| Size does not fit the count | reads leftover memory as pieces, or ignores bytes | refuse |
| Unused bits not 0 | ignores them | accept, note it |
| Piece count 0 | an empty track without a start | show the header, "no blocks" |
| Id not in the environment's catalog, id 0 | reads through a null pointer (`TrackPieceCatalog::getShapeId`, `ov002_track_piece_catalog.cpp:473-478`; [track-pieces.md](track-pieces.md) 1.4) | refuse, name the id |
| Cell 20..63, or a footprint or pillar cell outside the grid | writes outside the 20 × 20 × 20 grid (`raceTrackFillGrid`, `ov002_race_track.cpp:1139-1185`) | refuse |
| Rotation | 2 bits: always valid | |
| Environment 3 | indexes past every 3-entry table (`pieceYOffsetByEnvironment`, folder names) | refuse |
| Time of day 3 | the same: no such sky | refuse to draw as stored; offer the three real ones |
| `lapCount` 0 | a multilap race never ends, since the laps left count down from 0 (`RaceState::onFinishLine`, `src/race/race_state.cpp:350-353`); the times of its laps find no room in the recording's table and are left out (`car_recording.cpp:461-469`); no effect on other tracks | show, "0 laps: cannot be finished"; it can be driven |
| `lapCount` ≠ 1 with an ordinary start | sets `multilap`, but the finish line follows the start piece (tracks.md §2.6) | show as one lap, note it |
| Difficulty 5..15 | not used in a race | show "unknown" |
| Names without an end | cut at 11 characters by `parseInfo` (`saved_tracks.cpp:234-235`) | §4 |
| Date out of range | printed as it is | "date not set"; raw value in the details |
| Times negative or out of order | compared as they are | show raw, note it |

**Where to check:** the decoder refuses sizes, environment, time of day, id 0 and cells above 19 itself, so that the reason names
the piece and the value. `place` would refuse them too, but with a message about script numbers. Ids missing from the catalog and
footprints outside the grid are left to `place`, which has the catalog and names them. A refused track still gives its header; of a
bare file whose size does not fit (§6) nothing is shown, since it is probably no track at all.

Several pieces in one cell are allowed: the game draws them all (tracks.md §6). A viewer lists them as an oddity.

## 2. From packed track to placed track

### 2.1 The load routes

| Use | Route | Differences |
|---|---|---|
| **Race, platform** | `StartRaceState::enter` (`src/overlay3/race_starter.cpp:58-75`): mode 8 if `isPlatform`, else mode 1, difficulty 6. `raceTrackLoad` reads the slot (`SavedTracks::readTrack`), copies the header from the menu's list, then unpacks header and pieces again | **the reference for a viewer** |
| Hot seat | the same loader. Before it, `NetworkGame::setupPlayerCars` sets the track's own environment and time of day (`src/network/network_game.cpp:505-532`) | a platform track is driven as a race |
| Network race | the host sends the packed track (§6); the others unpack it from `NetworkGame::trackData` | the same |
| **Edit** | `TrackEditor::loadTrack` (`track_editor.cpp:2066-2085`): unpacks, then `editorGridAddPieces` | the editor's grid, §2.3 |
| **Validate** (full test drive) | `TrackEditor::checkTrack` (`:2165-2176`), `TrackCheckScreen::enter` (§5), `EditorTestDrive::startTestDrive` (`src/overlay2/ov002_editor_test_drive.cpp:144-178`), which hands the editor's pieces to `raceTrackSetPieces(.., TRUE)` | the editor's grid, §2.3 |

If a slot cannot be read, the race shows an error and ends (`updateRace`, `src/race/update_race.cpp:101-107`).

### 2.2 Placement

`trackLoaderUnpack` makes each piece at the position of tracks.md §3.1 (`ov002_track_loader.cpp:269-274`): whole cells × (32, 8,
32), +0x59A and the environment's offset in y. For cells 0..63 the arithmetic is exact and equal to a `TrackPiece` row's with the
same numbers. The header is read first, so **every piece sees the right environment**; a script's row order cannot go wrong here.

Everything after that is the code built-in races use, from the same lines on (`raceTrackLoad`, `ov002_race_track.cpp:493-515`):

- Rally puts every piece 57 first (tracks.md §3.3).
- Grid fill, pillars and the 45-over-57 rule (§3.4), collision variants (§3.5).
- Start piece, finish lines, checkpoints, lap rules (tracks.md §5).

**So the custom route adds no placement rule of its own.** No loader asks whether a block has been bought either: locks matter
only when a block is picked in the editor (`isBlockLocked`, called from `ov002_editor_ui.cpp` alone). So a locked block never
keeps a track from being shown or raced, and a viewer does not say that it does. It may name the blocks of a track that the game sells (the shop
list, [track-pieces.md](track-pieces.md) §6.1), as something to know before building with them. Which of them a save has
unlocked is not read.

### 2.3 The editor can differ

A test drive in the game's editor works on the editor's grid. For a Rally piece 45 above a 57 it can show other pillars; the two
cases are described and tested in [../oracle.md](../oracle.md), "The editor's route". The viewer shows the track **as raced**.

That section leaves open whether its second case (a later piece in a 57's cells) can be built in the game. **It can**, in a model
of the editor's grid code with the catalog's shapes (57 is two cells high and has pillars of its own **(ROM)**); it was not tried
in the game. Placing and moving a piece first removes what it overlaps (`placeNewPiece`, `commitMove`,
`track_editor.cpp:1357-1399`, `:1718-1756`), but two things escape this:

- A 45 with a 57 below it stops looking at the 57 (`editorGridFindOverlap`, `ov002_editor_grid.cpp:632-634`).
- The road painter replaces the previous road piece by a joining one **without looking for overlaps** (`roadPainterPaint`,
  `ov002_road_painter.cpp:165-180`).

One way, all in one Rally column:

1. Paint a road of the 45 family over a 57, and turn. The joining piece is not a 45, so its pillars take all cells of the 57
   (`ov002_editor_grid.cpp:231-253`). Delete it: the cells are empty, but the 57 is still there. The grid no longer knows it.
2. Put another 57 higher up and a 45 directly on it, in an earlier slot than step 4's piece will get. This 45 has no pillars.
3. Delete that second 57. Because the 45 has no pillars, it gets none now, and the cells below stay empty
   (`ov002_editor_grid.cpp:398-409`, `:437-446`).
4. Put a piece into the first 57's cells. Nothing is removed.

Saved and loaded again in the editor, this is the second case. The race builds its own grid from the pieces, as `place` does, and
draws all of them.

Step 3 shows a **third, much simpler difference**, for as long as the editor stays open: a 45 whose supporting 57 was deleted has
no pillars in a test drive, but has them when raced. Loading the track makes the pillars again.

### 2.4 Differences from a built-in track

| | Built-in ([tracks.md](tracks.md)) | Custom |
|---|---|---|
| Source | Lua table, 123 in the ROM | bit stream |
| Cells | fx32, could be fractional | whole, 0..63 |
| Piece count | not bounded by the format | 0..127 |
| **Time of day** | mostly the profile's next one; the file's only in Quick Race | **always the track's** |
| Laps | `LapCount` row, default 1 | always stored |
| Race medals | author from the file, the rest from ghost files | all four stored (§3) |
| Platform medals | `PlatformProgression` | stored |
| **Ghosts** | three medal ghosts | none: the game asks for `ghosts/<env>/custom/...`, which does not exist **(ROM)** (`GhostPlayer::load`, `ov002_ghost_player.cpp:94-105`) |
| Saved results | best time, medals | none: difficulty 6 is skipped (`RaceResultScreen::saveMedal`, `src/menus/race_result_screens.cpp:517-525`; `recordRaceTime`) |
| Balloon picture | random in modes 1 and 8 | the same |
| Name, author | game text, `Firebrand` | stored (§4) |
| Guaranteed raceable | yes: all 123 pass the check of §5 **(ROM)** | no |

### 2.5 What `tmds_core` needs

`place` takes a `TrackTable`, and a packed track fits it without loss:

- `environment`, `time_of_day`, `lap_count`, `author_time` from the header, all `has_*` flags true;
- per piece: `raw` = the five numbers `<< 12`, `environment_at_row` = the header's environment, `row` = its index;
- `rows`: one `RowType::TrackPiece` per piece and nothing else, so that `row` is a position in it. The header has no rows; the
  `has_*` flags then mean "the value is stored";
- **`author_name`: always `None`.** `TrackTable` derives `Debug`, so a name in it could reach a log or a failed test's output.

`place` then checks ids and cells itself. `MAX_PIECES` = 127 is right for a packed track. `TrackLibrary::start` works unchanged
and gives `None` without a start.

What does **not** fit, and where it is instead:

- `Track::source`: `TrackSource::custom` makes one from a `CustomSource` (a saved slot or a packed file): a race or platform track
  **without a difficulty**, as the game has it with mode 1 or 8 and difficulty 6 (`StartRaceState::enter`,
  `src/overlay3/race_starter.cpp:58-75`). `TrackSource::as_custom` tells them from built-in ones.
- `Medals` holds the stored goals in its race and platform variants, each `None` where "none" is stored. The author's retries have no place there, so they are read
  from the header. `custom_medal_times` gives the default goals, **not** the track's (§3).
- Names, date, difficulty and the platform flag have no place in `TrackTable`. `CustomTrack` keeps the decoded header beside it, in
  a type whose `Debug` leaves the names out.
- `path` is copied into error messages. Pass "slot 12", never the track's or author's name.
- `lap_count` 0 is accepted here, unlike in a script.

### 2.6 Two points left open by earlier work

Both concern what counts as crossing a line (tracks.md §5.6; [ghosts.md](ghosts.md) §6). They matter only to code that runs a path
through a custom track, not to drawing one. The geometry was measured with tmds-core's trigger matrices **(ROM)**.

**Triggers close to the start.** `triggerListUpdate` runs in every update, **also during the countdown** (`updateRace`,
`update_race.cpp:165`). It tests a point 3, 3.5 or 2 u ahead of the car's movement. **For a car that has not moved at all since
the last update the direction is world +Z**, whichever way it faces (`src/overlay2/ov002_trigger_list.cpp:428-431`). The side of
each trigger was recorded before that at the car's own position (`Player::reset`), so a trigger between the two points counts as
crossed while the car waits.

- **On a multilap start this can happen.** The start point lies exactly in the block's own finish plane, for all four rotations
  **(ROM)**. So any movement of the test point off the plane, inside the rectangle, is a crossing. The first one, which the game
  means to ignore (`skipFinishLine`), can be used up in the countdown.
- **How many crossings the countdown brings is not known.** In the first updates the car still settles on its springs, and the
  test point lies along that small movement, not towards +Z. Only once it is fully at rest does the point stand at +Z; for
  rotations 1 and 3 that is along the plane, 12 to 21 raw off it by the sine table's rounding.
- From rest, driving off crosses the plane again for rotations 0 and 1 (14 of the 25 built-in multilap tracks) and not for 2 and 3
  (11 tracks), computed in fixed-point arithmetic **(ROM)**.
- A debugging session noted in the source shows that settling matters: after a restart on `sta/easy/0`, rotation 3, there were
  crossings after 7 **and** after 80 frames (`race_state.cpp:308-311`). Rest alone explains only one.
- **It makes no difference with one checkpoint or more:** a crossing counts only if every checkpoint is passed. With none, an
  extra crossing would count a lap (inferred). The game's check requires a checkpoint on multilap tracks (§5).
- **A few other triggers are near enough, too.** Nothing in the way of a checkpoint asks whether the countdown is running
  (`CheckpointTriggerPart::onEnter`, `src/collision/checkpoint_trigger_part.cpp:50-55`; `RaceState::onCheckpoint`,
  `race_state.cpp:369-375`), so one that is crossed then counts as passed before the race begins.
  - **With the test point straight towards +Z, forwards, back, up or down, no checkpoint is reached,** from any start block, in any
    rotation and free place up to two columns and four rows away. The only hit is Desert's finish 7 two rows below multilap block 16,
    which the check forbids. (Oracle, in the game's race loop.)
  - **After one small movement at a slant, or two in turn, some are:**

    | Start | Reached | By a movement |
    |---|---|---|
    | Rally 31, 42, and 60 when raised | checkpoint 19 two rows above | upwards |
    | Desert multilap block 16 | checkpoint 24 two rows below | steeply down |
    | Stadium multilap block 23 | checkpoint 128 four rows below | steeply down |
    | Stadium 4 | in the column behind it and turned at right angles: checkpoint 123 one row below, 126 or 127 two, 128 one to three | backwards, almost level |
    | Desert 4 | finish 7 two rows below | down |

    Computed with tmds-core's matrices and the formula of `TriggerPlane::crossedInside`
    (`src/collision/trigger_plane.cpp:39-67`), then confirmed in
    the game's race loop, in 4058 directions from every start block: it reaches these and no others (oracle). For the Rally row, a car
    that rests and then rises a little is enough. Tracks with these pairs can pass the check of §5.
  - The last row matters without checkpoints: a finish then ends the race at once (`race_state.cpp:317-321`).
  - **How a waiting car really moves in the countdown is not known,** and so neither is whether any of this happens in the game. None
    of the 123 built-in tracks has such a pair (computed, **ROM**).

**What this means for a path check.** `ghosts::run_track` does not skip record 0, as this section used to say. It tests it along the
step from the start matrix, and skips the first crossing of a multilap line, as the game does
(`crates/tmds-core/src/ghosts/run.rs:275`, `:282-292`). A recording begins when the countdown is over, so what the car crossed before
is not in it. For a track with one of the pairs above, the result can therefore differ from the race, even if the track passes §5. For
the built-in tracks it cannot, and custom tracks have no ghosts (§2.4).

**A checkpoint overlapping the finish.** `RaceState::restart` makes finish lines first, then checkpoints
(`race_state.cpp:258-261`), and each update tests them in that order. If the car passes both in one update, **the finish is judged
first, without that checkpoint**, and with an ordinary start the car has to cross the line again. On a multilap track nothing is
lost: the first crossing is the ignored one, and each later one counts the lap and passes the checkpoint for the next (oracle).

- Side by side this cannot happen: the closest parallel planes are 25 (Stadium), 32 (Desert) and 20 u (Rally) apart, and the
  longest step of a medal ghost is 2.34 u.
- **Stacked it can (ROM).** The planes coincide and the areas overlap when the checkpoint stands exactly two rows above or below,
  turned the same way or by a half turn. These are all the pairs whose blocks do not overlap:

  | Finish or multilap block | Checkpoint two rows above | Two rows below |
  |---|---|---|
  | Stadium multilap block 23 | 25 | |
  | Desert finish 7 | 17, 24, 51, 107 | |
  | Desert multilap block 16 | 24 | 24 |
  | Rally multilap block 18 | 19 | |
  | Rally multilap block 60 | 19, 24 | 19, 33, 44 |

- **The Rally pairs below block 60** can be built in the editor only with block 60 in row 16 or higher. In rows 1 to 15 it has pillars
  (`trackPieceCreatePillars`, `ov002_track_piece.cpp:740-743`), which fill the place, and the editor removes what overlaps
  (`editorGridFindOverlap`, `ov002_editor_grid.cpp:609-646`; `track_editor.cpp:1374-1375`). The race never checks: it writes one block
  over the other (`raceTrackFillGrid`, `ov002_race_track.cpp:1139-1185`). So a track from elsewhere can have such a pair in any row.
- One built-in track has a pair: `des/hard/0`, checkpoint 24 above finish 7.
- Planes at right angles were not measured. There, passing both in one update takes a coincidence.

A viewer may note "checkpoint n shares its plane with the finish". Nothing else changes.

## 3. Medals

| | Author | Gold, silver, bronze | Better means |
|---|---|---|---|
| Race (`isPlatform` 0) | `authorTime` | the stored times | strictly less (`getRaceMedal`, `race_result_screens.cpp:577-618`) |
| Platform (1) | `authorRetries`, shown as the best; there is no author medal | the stored retries (`getPlatformMedalTargets`, `src/io/progression.cpp:141-156`) | less or equal (`getPlatformMedal`, `race_result_screens.cpp:620-634`) |

**Derived once, then stored.** The packed track always holds the results, and no loader works them out again:

- When a full test drive ends with a better time, `TrackInfo::setAuthorTime` sets gold, silver, bronze to **author + 2, + 5, + 10
  s** (`track_info.cpp:97-108`; `RaceResultScreen::saveRecord`, `race_result_screens.cpp:807-821`). `setAuthorRetries` caps the
  author at 250 and sets **+1, +2, +3** (`track_info.cpp:110-124`).
- The author can then change the goals (`TrackSettingsScreen::update`, `src/menus/track_settings_screen.cpp:143-244`): times in
  steps of 0x19A raw (0.1 s), with gold ≥ author and 0x19A between the medals, bronze without an upper limit; retries with author
  ≤ gold ≤ silver ≤ bronze ≤ 254.
- **Every change to the pieces, undo and redo included, clears the author's result** and with it all goals (time 0, retries 0xFF).
  So does another number of laps (`track_settings_screen.cpp:118-124`). Switching between race and platform clears nothing.

So **show the stored values; never recompute them.** Time 0 and retries 0xFF mean "none". Both sets are stored whatever the type,
and only the type's own set counts. Times use the HUD's digits (tracks.md §2.5).

**Known difference: a platform goal of 255.** The result screen compares it like any other, so up to 255 retries meet it
(`getPlatformMedal`, `race_result_screens.cpp:624-632`). tmds-core says "no goal". That is what is meant: the game sets 0xFF for "no
result" (`track_info.cpp:110-124`), and its HUD shows such a target as `--` (`src/hud/retries_panel.cpp:142-143`). Only unusual data
shows the difference: the settings allow at most 254 (`track_settings_screen.cpp:233`), and a track without an author's run is left out
of the race lists (`src/overlay3/saved_tracks_list.cpp:240`).

## 4. Names

- **Length.** 12 bytes each; the game shows 11 at most (`parseInfo`), and its keyboard types 10 (`FileNameEntryScreen`,
  `src/menus/file_name_entry_screen.cpp:89-91`).
- **Encoding: Latin-1**, one byte per character, as [strings.md](strings.md) §6. The keyboard offers the digits, `A`-`Z`, `' ! , .
  ?`, space, accented capitals, `ß`, `¿` and `¡` (`src/menus/on_screen_keyboard.cpp:55-61`). No lower case.
- **The track name** is typed, or by default the environment's word and a number (`TrackEditor::makeDefaultName`,
  `track_editor.cpp:2262-2305`). Within one save the game keeps names different; a list must still tell slots apart by number.
- **The author name** is the name of the profile that saved the track (`saveTrack`, `:2051`).

**The bytes after the end are not part of the name, and can be personal:**

- `saveTrack` copies **12 bytes from an 11-byte profile name**. The 12th is the first letter of the profile's first hot-seat
  player name (`Profile`, `src/io/save_tables.h:405-408`). That is why `parseInfo` clears it.
- Bytes between the terminating 0 and the 12th can be leftovers of older names or memory.

**Showing names safely:**

1. **The decoder cuts**, at the first 0 and at 11 bytes in any case. What follows never leaves it: at most a flag "leftover bytes
   present". No raw-byte field and no hex view of a packed track.
2. Decode as Latin-1. Replace control characters (0x00..0x1F, 0x7F..0x9F), the no-break space 0xA0 and the invisible soft hyphen
   0xAD by a visible sign.
3. An empty name is valid data: show "(no name)".
4. Draw as plain text, never as markup. Do not use a name as a file name.
5. The names are the visitor's data: keep them out of logs, error messages, test output and window titles that end up in
   screenshots.
6. **JSON output leaves both names out, unless an explicit option asks for them.** It is made to be passed on.

## 5. What makes a track raceable

Two separate things:

**The structure**, tested by `TrackCheckScreen::enter` (`src/menus/track_check_screen.cpp:68-107`) before a full test drive. The
first four rows are the game's conditions; it shows only one message, a viewer can list all. Start, finish and multilap blocks:
track-pieces.md §5.1.

| Condition | Say to the visitor |
|---|---|
| no start and no multilap block | "No start: place a start block or a multilap block" |
| more than one of them together | "More than one start" |
| start block, but no finish | "No finish" |
| multilap start: a finish block as well; or no checkpoint | "A multilap track cannot have a separate finish" ; "A multilap track needs at least one checkpoint" |
| no checkpoint, normal start | nothing: **this is allowed** |
| laps | the check sets 1 lap for a normal start, and at least 2 for multilap |

**Known difference: 0 laps on a multilap track.** The game's check passes such a track, because it sets the laps to 2 first
(`track_check_screen.cpp:85-89`). tmds-core reports "0 laps: cannot be finished". Only the editor runs that check. A race takes the
stored 0 (`ov002_race_track.cpp:493-494`, `race_state.cpp:257`) and counts down from it before it compares with 0 (`:350-351`), so it
never ends.

**The author's run**: `TrackInfo::isValidated` (`track_info.cpp:79-87`). A race track needs an author time ≠ 0, a platform track
author retries ≠ 0xFF. Say "The author has not finished this track yet".

- **Without it the track can still be saved.** The save button shows a warning, and A goes on to the save screen
  (`src/overlay2/ov002_editor_ui.cpp:413-423`; `EditorMessageScreen::updateScreen`,
  `src/menus/editor_message_screen.cpp:109-124`). It can also be sent to others (`ShareHostScreen`, `validatedOnly` 0).
- The race, hot-seat and network lists leave it out (`FrontEndSavedTrackScreen::addEntry`,
  `src/overlay3/saved_tracks_list.cpp:240`); the editor lists it.
- For a track made in the game, an author's run implies that the structure passed, since every change clears the run. Data from
  elsewhere need not follow this, and **the race itself checks neither**: without a start it loads and can never be finished (by
  reading, `race_state.cpp:316-332`). So a viewer tests both.

The game does not test whether the checkpoints can be reached or the blocks connect. A viewer should not claim it.

**Seen in the running game** (melonDS, 2026-12-24): in its editor a new block takes the place of what it covers, so blocks never lie in each other there; the flag refuses a track without a start, with two, without a finish, and one with a multilap block
that has another start or finish or no checkpoint; the cost ends at 260, and the block that reaches it may go over; blocks go up to row 19; the goals are the test drive's time + 2, + 5 and + 10 s; a name has at most 10 characters.

### 5.1 Tracks that the game cannot load

Nothing in the game looks whether a track is too much for it. Two things are:

**Too many different blocks: it freezes, while it loads or at the finish.** (measured, 2026-12-24, in an emulator, with 168 made-up tracks: 134 were loaded, 34 froze the game)

- **Why:** all memory comes from one block of 2 822 208 bytes, and the function that hands it out does not look whether any is left (`func_02077218`, `src/core/game_allocator.cpp`).
  In every track that froze, `moreCoreUsed` had grown past `moreCoreBlockSize`. The allocator then writes behind the block, where the ARM9 may not write (data abort in `sys_alloc`), and
  the console stands still. Behind the block 2 KB of the heap are left over (`game_allocator.cpp:124`): so much too much can go well.
- **The results after the finish need 8 KB more** than loading does, however long the drive was. One track was loaded and froze there.
- **What counts** are the files of all models and low models, each once, and of all collision shapes, once for each collision variant (`Placement::bytes_to_load`); then the number of
  blocks, and of the pillars below raised ones. One more of a kind costs less than 1 KB, one more *kind* about 15 to 20.
- **How much is left,** in KB: *room - 1.221 x KB of files - 0.64 x blocks - 1.15 x pillars*, with a room of 1117 in the Stadium, 1193 in the Desert, 1178 in Rally
  (`Placement::game_memory`). It was made from 113 of the tracks: wrong by 22 KB at most, and less than 0 for all 32 that froze.
  Against the 55 measured later it is too hopeful by 33 KB at most, and less than 0 for both that froze.
- **A test drive in the game's editor needs more,** since the editor stays in memory: 330 KB in the Stadium, 414 in the Desert, 388 in Rally (made from 90 tracks, 53 driven, 37 frozen; within
  17 to 26 KB. On 57 later ones around the limit it is too hopeful by 23 KB at most, and at most 2 for the 11 that froze). So from about 600 KB of files on, a track freezes there that is raced without trouble. The game itself does not look at that either.
- **No single number of KB is right for all:** in the Stadium 871 KB of files froze the game, in the Desert 906 KB were still raced.
- It is not the number of kinds: of two tracks with 56 kinds one was loaded and one was not, and one with 62 was. The editor's second meter (`envCost`) is no measure either.
- **Below 40 KB left the person is told:** *This track may be too much for the original game: it can freeze, also at the finish.* It is never forbidden, and this toolkit has no trouble with
  such tracks. The game's own 123 tracks need up to 554 KB of files and are far from it.
- **Not measured:** races with others (hot seat, wireless). The game's editor needs less for opening a track and more for its test drive.

**More than nine variants of one kind: it fails when the car comes near.** Each block gets a collision variant that no neighbour of its kind has, out of nine. If all are taken it gets
none, and switching it on reads through a null pointer ([collision.md](collision.md) 10). That takes more than nine of one kind around one block. In 24 003 dense heaps of a single kind, in each
other, it did not happen once, and the ninth variant was needed once. It is refused here, and needs no warning of its own.

## 6. A shared track

"Send Track" is local wireless only. The host offers the track under its name (`SendTrackScreen::offerTrack`,
`src/overlay3/send_track_send.cpp:272-293`: 14 bytes of user data, the first 11 the track name, beside the player's name). Then it
sends the **packed track, unchanged**, in messages of 0x10C bytes (`TrackDataPiece`, `src/network/saved_track_transfer.h:11-18`):

| Offset | Type | Field |
|---|---|---|
| 0 | s32 | message type 0x14 |
| 4 | u16 | size of the packed track |
| 6 | u16 | piece number 0..7 (low byte), sender (high byte) |
| 8 | u8 | not used |
| 9 | 0x100 bytes | data at piece number × 0x100 |
| 0x109 | u8 | "everyone has everything" (network race only) |

- Eight pieces are always sent, though a track fills two at most. The receiver answers with message 0x15 once it has all eight
  (`receiveTrackPieces`, `send_track_recv.cpp:432-465`).
- **Bytes beyond the size are not track data.** In Send Track they are whatever the sender's memory held (`sendTrackPieces`,
  `send_track_send.cpp:304-326`).
- No checksum of its own. The receiver does not check size, contents or validity, asks for another name if the name is taken, and
  saves the track with new check values.
- A network race uses the same messages (`SavedTrackTransfer`, `src/network/saved_track_transfer.cpp`), and nothing is saved.

**No file form exists.** The game writes packed tracks only into its save, and no published file format or collection was found
(one web search, 2026-12-22). What a visitor can have is a **save file**. A bare packed track would have to be cut out of a save,
a memory dump or a radio capture by a tool.

If bare packed tracks are accepted: only when the visitor says that the file is one ("Open as packed track"), and only if the size
fits the count exactly (§1.3) and §1.4 passes. **Never detect them silently:** there is no magic, and a few pieces give few values
to test.

## 7. Test data without a real save

Real tracks are personal data and never go into the repository. The game's own writer can make packed tracks from the ROM's 123
tables at test time.

**Host build** (extends the M4 library, [../oracle.md](../oracle.md)): `trackLoaderPack`, `trackLoaderWriteU32`,
`trackLoaderUnpack`, `trackLoaderUnpackInfo`, `trackLoaderReadU32`, `SavedTracks::parseInfo`, `TrackInfo`'s functions, and the
"difficulty 6" branch of `raceTrackLoad`. M4 already makes real `TrackPiece` objects from a table; the packer takes an array of
127 pointers to them.

- `trackLoaderUnpack` keeps pointers in a `std::vector<u32>`: the same change as for `trackLoaderLoadTrack`.
- `TrackEditor::saveTrack` passes the editor grid itself as that array: `EditorGrid::pieces` is at offset 0. Take the pieces
  through `editorGridAddPieces` to get the real slot order: slot 0 empty, and in Rally **every 57 first**.

| Check | Proves | Does not prove |
|---|---|---|
| Pack all 123 tables, decode with tmds-core: same header, same pieces in the **editor's order** (Rally: 57s first, then the rest, each in file order) | order, widths and bit order of all fields that differ | fields the tables lack: names, date, retries |
| Generated headers with every bit of every field set alone, and 0..127 pieces | each field's place; the size rule | |
| `trackLoaderUnpackInfo` and `parseInfo` against tmds-core's header on random bytes, at least 52 | equal header values on hostile input, before the viewer's checks | anything about pieces |
| `trackLoaderUnpack` on generated tracks with valid values only: environment 0..2, ids from its catalog, cells whose footprint and pillars stay in the grid | piece fields and positions | what the game does with bad pieces. **It cannot be run on them:** an unknown id dereferences a null pointer, environment 3 reads past a table |
| Load the packed tables with `raceTrackLoad`, difficulty 6, and compare with `place` | §2.2: the custom route places alike | that the viewer draws alike |
| The packed table against the same table loaded as a script | that both of the game's routes agree | |
| `TrackCheckScreen::enter`'s conditions on tables with starts, finishes and checkpoints removed | §5 | whether a track can be driven |
| `isValidated`, `setAuthorTime`, `setAuthorRetries` over their whole range | §3's defaults | |

Unit tests in CI, which has no ROM, use small tracks from an encoder written in the test, with invented names.

What stays unproven without a real track: what the bytes after a name really hold, and how real tracks use the format. Someone
could check that privately with their own save and report only "passes" or "fails".

## 8. Checks for Phase B

- **L1:** every bit is a field, a name's leftover or an unused bit; decoding and encoding give the same bytes. This needs the
  leftovers, which the decoder does not give out (§4). So the accounting is done by a **reader that exists only in the tests** and
  is compared with the decoder field by field. It reports positions and counts, never bytes: no `assert_eq!` on raw bytes or
  names, which would print them.
- **L2:** the table of §7.
- **Robustness:** every length 0..600; all 128 counts against wrong sizes; ids, cells, environment and time of day over their full
  range; names without an end, full of control bytes, empty.
- **Names:** the marker test of [save.md](save.md) §8, for a bare packed track as well: name tails in no output at all, names in
  JSON only with the option.
- **§2.6:** the plane distances and the sides at rest, as a corpus test with the game's fixed-point arithmetic.
- **L3** in melonDS, with tracks made for the test: one per environment, one with changed medal goals, one without an author's
  run.

## 9. Open questions

1. **Unfinished tracks.** *Default: draw them, with the list of what is missing. Refuse only what §1.4 refuses.*
2. **One bad piece.** *Decided: refuse the whole track and name the piece. Leaving it out would show a track that does not exist.*
3. **Time of day.** *Default: the track's own, with the other two on offer, as for built-in tracks.*
4. **Bare packed tracks.** *Decided: only in the command line, and only by an explicit choice. Nobody is known to have such
   files.*
5. **Author names.** *Default: show the author beside the track, as the game does; nowhere else.*
6. **Default or changed goals.** Whether to say that the goals are the automatic + 2, + 5, + 10 s. *Default: no; show the times.*
7. **Editor difference (§2.3).** *Default: as raced, no note.*
8. **Tracks from other regions' cartridges.** The packed format has no language or region field, but only the USA version was
   read. *Default: accept; the catalog is the supported ROM's.*
