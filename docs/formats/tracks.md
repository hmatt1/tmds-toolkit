# Built-in tracks: sources, the `Track` table, placement, scene, start and checkpoints

Status: spec for M4, written 2026-12-22 from the decompilation and checked on the supported ROM; spec-gate fixes
applied (medals from ghosts, the piece 45 pillar rule, the pinned sine table, minors).

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the
anchor; line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code. Lua positions are written `[n]` (1-based, as in the
chunk); the game's `LuaRef` helpers take 0-based indices (`getNumber(0)` is `[1]`), as in
[track-pieces.md](track-pieces.md) (M3's spec, which lands on `main` with M3; until then it is
`.opencode/work/track-pieces.md` in this worktree). fx32 is 20.12 fixed point; "raw" is the s32.

This spec builds on: [lua-chunk.md](lua-chunk.md) (evaluation, `lua_next` order), [track-pieces.md](track-pieces.md)
(catalog, shapes, rotation grids, model offsets, roles, markers, trigger boxes, model and collision names),
[nsbmd.md](nsbmd.md) (texture batches), [nds-3d.md](nds-3d.md) (lights, material slots, `setupMaterials`, fog, clear
colour, lamp materials), [hzc.md](hzc.md) (collision) and [strings.md](strings.md) (text keys). It does not repeat them.

## 0. What a track view is made of

| Element | Source | Section |
|---|---|---|
| Pieces: id, rotation, grid cell | the scene's `Track` table | §2, §3 |
| Piece models, offsets, pillars, roles | catalog chunks and overlay 2 code ([track-pieces.md](track-pieces.md)) | §3 |
| Environment, time of day, laps, author time | the `Track` table, then `RaceSetup` rules | §1.2, §2 |
| Sky | `Sky/<env>/sky_<tod>` | §4.3 |
| Ground plane | `misc/<ground>/<ground>`'s texture on 25 quads drawn by code | §4.4 |
| Surroundings | two models per environment, four instances | §4.5 |
| Lights, material colours, fog, ground colour, sky turn | `Scripts/config/tracks`, entry `<env>_<tod>`, plus code constants | §4.2, §4.6 |
| Start position and direction, start camera | start piece + `PieceData` marker vectors, `config/cameras` | §5.3-§5.5 |
| Checkpoints, finish lines | role predicates + `PieceData` trigger values | §5.1-§5.2 |
| Medal times | races: author from `AuthorTime`, gold/silver/bronze from the medal ghost files' finish times; platform: `PlatformProgression` (retries); puzzle: `PuzzleProgression` (times) | §2.5 |

There is no other static scenery: no `.pvs` files, no track objects, no stands beyond the four surroundings (§4.7).

## 1. Track sources and naming

### 1.1 Files

`ScriptFile::load` (`src/resources/script_file.cpp:60-76`) resolves a script name `N` as the first that exists of
`scripts/N.lua`, `scripts/N.luac`, `scenes/N.dcs`, `scenes/N.dcsc` (VFS lookups are case-insensitive, [vfs.md](vfs.md)).
Track names are therefore given without the `scenes/` prefix and extension.

| Name | Files **(ROM)** | Content |
|---|---|---|
| `<env>/<difficulty>/<n>` | 90: `sta`/`des`/`ral` × `practice`, `easy`, `medium`, `hard`, `extreme`, `bonus` × 0..4 | race tracks (campaign, Quick Race) |
| `pla/<difficulty>/<n>` | 15: `practice`..`extreme` × 0..2 | platform tracks |
| `puz/<difficulty>/<n>` | 15: same | puzzles: the fixed pieces only (the player adds the rest, §1.4) |
| `puz/<difficulty>/<n>-Layout` | 15: same | the puzzle's editor palette and stock (§1.4); **no `Track` table** |
| `tracks/prebuild<env>` | 3: `Scripts/tracks/prebuild{0,1,2}.luac` | the editor's starting track for a new track |

**(ROM)** The puzzle folder is stored as `Scenes/puz/Easy` (capital E); the game asks for `puz/easy/...` and finds it
because lookups ignore case. Every `.dcsc` except the 15 layouts, and the three prebuilds, hold a `Track` table: 123
tables in all. The difficulty names are `raceSetupGetDifficultyName`'s table (`src/race/race_setup.cpp:54,123-125`;
index 6 `custom` is a saved track, never a file); the environment short names `sta`/`des`/`ral` are
`raceSetupGetEnvironmentShortName` (`:52,102-104`).

### 1.2 Who loads which file, and what decides environment and time of day

`RaceSetup` (`src/race/race_setup.h`) holds `mode`, `environment`, `timeOfDay`, `difficulty`, `trackNumber`. Its
constructor and `raceSetupReset` set `timeOfDay = 2` (`race_setup.cpp:62-77,93-99`).

| Mode (`RaceSetup::mode`) | Set up by | File the pieces come from | Environment | Time of day |
|---|---|---|---|---|
| 1 campaign race | `StartRaceState::enter` → `raceSetupSetRace(1, n, d, env, 3)` (`src/overlay3/race_starter.cpp:58-75`) | `raceTrackLoad`: `<env>/<difficulty>/<n>` (`src/overlay2/ov002_race_track.cpp:465-472`) | the file's `Environment` (below) | **the profile's `nextTimeOfDay`**, which then advances 0→1→2→0 (`raceSetupSetRace`, `race_setup.cpp:165-184`) |
| 8 platform | `raceSetupSetRace(8, n, d, 3, 3)` (`race_starter.cpp:80-83`) | `raceTrackLoad`: `pla/<difficulty>/<n>` (`ov002_race_track.cpp:467-471`) | the file's | the profile's `nextTimeOfDay` |
| 7 puzzle | `raceSetupSetRace(7, n, d, 3, 3)` (`race_starter.cpp:76-79`) | `TrackEditor::enter`: `puz/<difficulty>/<n>`, pieces locked (`src/editor/track_editor.cpp:725-752`); `raceTrackLoad` does nothing in modes 6 and 7 (`ov002_race_track.cpp:462`) | the file's | the profile's `nextTimeOfDay` |
| 3 Quick Race | `raceSetupNextShuffledTrack` (`race_setup.cpp:228-290`, from `InGameMode::enter`, `src/core/in_game_mode.cpp:162-166`) | `raceTrackLoad`: `<env>/<difficulty>/<n>` | from the shuffled index (`order / 15` = difficulty, `(order mod 15) / 5` = environment, `order mod 5` = n), **not** the file's | **the file's `TimeOfDay`** (default 1 when absent, `:264-267`) |
| 6 editor | `raceSetupSetRace(6, slot, 6, env, menu tod)` (`race_starter.cpp:121-123`) | a saved track, or `tracks/prebuild<env>` when the slot is negative (`track_editor.cpp:753-760`) | the menu's | the menu's |
| 4, 5 Hot Seat | `raceSetupSetRace(mode, first listed track, d, env, k)` with k = the profile's `nextTimeOfDay`, then advanced (`race_starter.cpp:102-116`); k is never 3, so `raceSetupReadTrackInfo` is not called | `raceTrackLoad`: `<env>/<difficulty>/<n>` | the menu's | the profile's `nextTimeOfDay` |
| 2 network race | `NetworkGame::setupRace` (`src/network/network_game.cpp:455-503`) | `raceTrackLoad`: `<env>/<difficulty>/<n>`, or the received track (difficulty 6) | built-in: the session's `settings.environment` (`:477`) | built-in: **always 0 (`rise`)** (`:478`; `setupPlayerCars` only clamps values ≥ 3 to 0, `:517-521`); custom: the saved track's (`:465-475`, `:507-515`) |

`raceSetupReadTrackInfo(path, &env, &tod, &lap, &time)` (`race_setup.cpp:341-361`) is how modes 1, 7, 8 and 3 learn the
file's environment and time of day before anything is loaded. It takes a **path**, built as
`"%s/%s/%d"` (env short name, difficulty name, track number), `"puz/%s/%d"` or `"pla/%s/%d"` (`:168-174`, `:262`); the
menu's numbers (difficulty, environment, track number 0..4 or 0..2) are the only index involved. It walks the whole
`Track` table with the same prefix tests as the loader (§2.1); its lap and time outputs are discarded by both callers.
In mode 1 the `environment` argument is overwritten by the file's; in modes 7 and 8 the argument 3 is overwritten, so a
platform or puzzle file without an `Environment` row would leave environment 3 and index past every 3-entry table
(**(ROM)** every table has one).

**For a viewer:** use the file's `Environment`, and the file's `TimeOfDay` as the default (what Quick Race shows),
offering all three times of day, since campaign, platform, puzzle, Hot Seat and network play ignore the file's value.

### 1.3 Names, indices, progression

- **Display name** (`getTrackName`, `src/overlay2/ov002_race_hud.cpp:1237-1257`): the text of `StadiumEnvironment`,
  `DesertEnvironment` or `RallyEnvironment` (by environment), or `PlatformMode` / `PuzzleMode` (by mode), then the
  letter `'A' + difficulty` and `n + 1`; for example `sta/practice/0` is "<Stadium text>A1". Text lookup:
  [strings.md](strings.md).
- **Author** (`getTrackNameAndAuthor`, `:1208-1233`): the `TrackInfo` author name, or the literal `Firebrand` when it is
  empty. **(ROM)** No built-in table has an `AuthorName` row, so every built-in track shows `Firebrand`.
- **Progress index** of a race: `difficulty × 15 + environment × 5 + n` (`RaceSetup::trackOrder`, `race_setup.h`;
  `getRequiredMedals`, `src/io/progression.cpp:120`). Platform and puzzle: `n + difficulty × 3` (`:113,127`).
- **`Scripts/config/RaceProgression`** (`loadRaceProgression`, `progression.cpp:444-462`): per row `[1]` difficulty
  name, `[2]` unused byte, `[3]` 1-based progress index, `[4..6]` gold/silver/bronze medals required to unlock, `[7]`
  copper reward (all `>> 12`). **`PlatformProgression`** (`:422-442`): `[1]` difficulty, `[2]` 1-based index, `[3..5]`
  medals required, `[6..8]` **gold/silver/bronze retry targets**, `[9]` coppers. **`PuzzleProgression`** (`:464-484`):
  `[1]` difficulty, `[2]` index, `[3..5]` medals required, `[6..8]` **gold/silver/bronze time targets, raw fx32
  seconds**, `[9]` coppers. Rows are stored at their index (`self->races[index]`, ...), so row order does not matter.
- **Locks** (`isRaceLocked`, `:330-347`): race `n = 4` of difficulties 0..4 is locked by the `TrackShop` lock bit
  `difficulty + environment × 5`; other races by medal counts. A viewer shows built-in tracks regardless.
- `Scripts/config/tracks` is **not** a track list: it holds only the per environment and time of day colours (§4.2).

### 1.4 Puzzles and layouts

A puzzle is played in the editor (mode 7): `TrackEditor::enter` loads `puz/<d>/<n>` through `trackLoaderLoadTrack` and
adds its pieces with `editorGridAddPieces(..., locked = 1)` (`track_editor.cpp:725-731`;
`src/overlay2/ov002_editor_grid.cpp:174-176`: locked pieces are fixed). The editor's palette comes from
`puz/<d>/<n>-Layout` instead of `screens/<Env>/TrackPieceLayout` (`editorUiLoadLayout`,
`src/overlay2/ov002_editor_ui.cpp:1141-1147`): a layout chunk with its own `TopFolder` whose piece entries carry the
stock at `[3]` ([track-pieces.md](track-pieces.md) 1.2). The piece catalog itself is still the environment's
(`trackSceneLoad`, §4.1). **(ROM)** Layout chunks define `TopFolder` and `TP_`/`TPV_` globals and nothing else. A viewer
shows a puzzle's `.dcsc` as an incomplete track (start, finish and the given pieces; 2 to 47 pieces) and may list the
layout's pieces and stock alongside.

## 2. The `Track` table

### 2.1 Walk and dispatch

`trackLoaderLoadTrack(loader, rec, name, out)` (`src/overlay2/ov002_track_loader.cpp:100-141`) loads the script, takes
global `Track` and walks it with `LuaRef::first/next`, i.e. in `lua_next` order ([lua-chunk.md](lua-chunk.md) 6.1). Each
value is a row table; `[1]` is read with `getString` (a non-string `[1]` gives NULL and the `strncmp` crashes: reject).
The type is matched by **prefix** (`strncmp` with a fixed length), first match wins, in this order:

| Test | Compared prefix | Row type |
|---|---|---|
| `strncmp(type, "TrackPiece", 10)` | `TrackPiece` | piece |
| `strncmp(type, "Environment", 10)` | `Environmen` | environment |
| `strncmp(type, "TimeOfDay", 8)` | `TimeOfDa` | time of day |
| `strncmp(type, "AuthorTime", 8)` | `AuthorTi` | author time |
| `strncmp(type, "AuthorName", 8)` | `AuthorNa` | author name |
| `strncmp(type, "LapCount", 8)` | `LapCount` | laps |

Any other row is ignored. Numbers are read with `getNumber` (`lua_tonumber`: a missing field reads 0). **(ROM)** All
123 tables have consecutive integer keys `[1]..[n]` (so `lua_next` order is row order), only these six type strings
(spelled exactly), `TrackPiece` rows of exactly 6 fields and other rows of exactly 2, every number of the right type.
A decoder should accept exactly these six names and field counts and reject anything else rather than reproduce the
prefix matching.

### 2.2 Rows

| Row | Fields | Read as | Effect |
|---|---|---|---|
| `{"Environment", e}` | e: number | `e >> 12` into `TrackInfo::environment` (`:125-126`) | environment 0 Stadium, 1 Desert, 2 Rally; also picks the Y offset of **later** piece rows (§3.1). Not range-checked: reject outside 0..2 |
| `{"TimeOfDay", t}` | t: number | `t >> 12` into `TrackInfo::timeOfDay` (`:127-128`) | 0 `rise`, 1 `day`, 2 `set` (`raceSetupGetTimeOfDayName`, `race_setup.cpp:49,118-120`); reject outside 0..2 |
| `{"AuthorTime", t}` | t: number | **raw** (no shift) to `TrackInfo::setAuthorTime` (`:129-130`) | fx32 seconds (§2.5) |
| `{"AuthorName", s}` | s: string | `snprintf(authorName, 10, "%s", s)`, then `authorName[11] = 0` (`:131-133`) | keeps **9** characters; **(ROM)** never present |
| `{"LapCount", n}` | n: number | `(u8)(n >> 12)` into `TrackInfo::lapCount` (`:134-135`) | §2.6 |
| `{"TrackPiece", id, rot, gx, gy, gz}` | five numbers | id `(u32)(id >> 12)`, rotation `(u8)(rot >> 12)` (no mask), gx, gy, gz **fx32 kept whole** (`:108-124`) | a new `TrackPiece` at the position of §3.1, appended to `out`; skipped when `out` is NULL |

After the walk, when `out` is not NULL, layer 0's visuals are re-sorted (`:138-140`); this has no data effect.
`TrackPiece` takes the id as `u32` and stores it in an `s32` field (`TrackPiece::TrackPiece`,
`src/overlay2/ov002_track_piece.cpp:228-251`), but the catalog and packed format treat ids as `u8`; reject ids outside
1..255 and ids missing from the environment's catalog ([track-pieces.md](track-pieces.md) 1.4: an unknown id
dereferences NULL). Reject rotations > 3 ([track-pieces.md](track-pieces.md) 2.4).

### 2.3 Order effects and defaults

- `rec` is the race's `RaceTrack::trackInfo` (`raceTrackLoad`, `ov002_race_track.cpp:472`), freshly constructed:
  `TrackInfo::TrackInfo` (`src/race/track_info.cpp:31-37`) sets lapCount 1, environment 0, timeOfDay 1, authorTime 0,
  medal times 0, names empty, retries `0xFF`.
- Rows are applied in walk order and a later row of a type overwrites an earlier one. Piece rows use the environment
  **as set so far**, so a piece row before the `Environment` row gets Stadium's Y offset (§3.1).
- Model names, roles and catalog come from `RaceSetup::environment` (§1.2), not from `TrackInfo::environment`
  ([track-pieces.md](track-pieces.md) 4.1, 5.1). For a viewer both are the file's last `Environment` value.
- **(ROM)** In every table the header rows come first, in the order `Environment`, `TimeOfDay`, `AuthorTime`,
  `LapCount` (113 tables), or with `AuthorTime` missing (9: six puzzles and the three prebuilds) or `LapCount` missing (1:
  `des/medium/0`); then only `TrackPiece` rows. So every piece row sees the final environment.

### 2.4 Count limits

- `RaceTrack::pieces` has 127 entries (`src/overlay2/ov002_race_track.h`); `raceTrackLoad` copies `list.size()` pieces
  with no bound check (`ov002_race_track.cpp:496-511`). The packed format stores at most 127 (7 bits,
  `trackLoaderPack`, `ov002_track_loader.cpp:229-236`). A decoder must reject more than 127 piece rows.
- Grid indices are `u8` with `0xFF` meaning empty (`raceTrackFillGrid`, `ov002_race_track.cpp:1140`), consistent with
  ≤ 127.
- **(ROM)** 2..126 piece rows per table; 6478 in all.

### 2.5 Times and medals

- Times are **fx32 seconds**: the HUD shows `seconds >> 12` as minutes and seconds and `FX_Mul(fraction, 100.0) >> 12`
  as hundredths, clamped to `[0, 0x176FFD7]` (`src/overlay2/ov002_hud_timer.cpp:336-354`).
- **Built-in races** (modes 1 and 3, difficulty ≠ 6): `RaceResultScreen::getRaceMedal`
  (`src/menus/race_result_screens.cpp:577-618`) takes the **author** time from `TrackInfo::authorTime` (the `AuthorTime`
  row), but **gold, silver and bronze from the medal ghosts' recordings**: `finishTime` of ghost 2, 1 and 0
  (`:593-602`). Ghost `ghostIndex` k loads `ghosts/<env>/<difficulty>/<n>/<name>.bin` with name
  `raceSetupGetMedalName(k)` = `bronze`, `silver`, `gold` for k = 0, 1, 2 (`GhostPlayer::load`,
  `src/overlay2/ov002_ghost_player.cpp:94-105`; `race_setup.cpp:53,134-138`), and `raceSetupSetRace` /
  `raceSetupNextShuffledTrack` add ghosts 0, 1, 2 in that order (`race_setup.cpp:212-215,286-288`). `finishTime` is the
  file's second u32, read only when the first is 4 (`CarRecording::loadFile`, `src/race/car_recording.cpp:421-448`;
  [inventory.md](inventory.md) §5). The grade is strict: race time < author → author medal, else < gold, < silver,
  < bronze (`:604-617`). The HUD's target times (`raceHudSetupTargets`, `src/overlay2/ov002_race_hud.cpp:1098-1119`,
  with `raceHudSetGhostChoice`, `:1008-1010`) and the track menu (`ChallengeSelectScreen::readGhostTime`,
  `src/overlay3/challenge_select.cpp:686-704`) use the same ghost times. The gold/silver/bronze that
  `TrackInfo::setAuthorTime` derives while loading a built-in track are not used for them.
- **Custom tracks and editor test drives**: `TrackInfo::setAuthorTime` (`track_info.cpp:97-108`): author time t; t = 0
  gives gold = silver = bronze = 0; otherwise gold = t + 0x2000 (2.0 s), silver = gold + 0x3000 (3.0 s), bronze =
  silver + 0x5000 (5.0 s), i.e. author + 2, + 5, + 10 seconds, with s32 wrap-around. `getRaceMedal` uses these stored
  times for difficulty 6 (`race_result_screens.cpp:584-589`); the mode 6 result screen shows them
  (`:470-483`) and the mode 6 HUD targets author + 0x2000 (`ov002_race_hud.cpp:1057-1068`).
- **(ROM)** For every one of the 90 races, author < gold < silver < bronze (gold is 0.02 to 14.29 s above the author
  time). Example `sta/practice/0`: `AuthorTime` 66273 (0:16.17 on the HUD), ghosts gold 0x11880, silver 0x1271C,
  bronze 0x15114 (0:17.53, 0:18.44, 0:21.06), not author + 2/5/10 s.
- **Platform** (mode 8): medals are graded by retries, from `PlatformProgression` `[6..8]` (`getPlatformMedalTargets`,
  `progression.cpp:141-156`). The `AuthorTime` row is still read but no medal uses it. **(ROM)** 12 of 15 platform tables
  have `AuthorTime` 0.
- **Puzzle** (mode 7): gold/silver/bronze times from `PuzzleProgression` `[6..8]` (`getPuzzleMedalTargets`,
  `:159-170`). **(ROM)** Puzzle `AuthorTime` rows are 0 or absent.
- Medal ghosts exist for the 90 races only ([inventory.md](inventory.md) §5); their frame data is M6's concern, but a
  track viewer reads their headers for the medal times.

### 2.6 Laps

`raceTrackLoad` sets `RaceTrack::lapCount = trackInfo.lapCount` and `multilap = lapCount != 1`
(`ov002_race_track.cpp:493-495`); `RaceState::restart` starts `lapsLeft` at it (`src/race/race_state.cpp:257`). Whether
the finish line counts laps depends on the **start piece** being a multilap piece, not on the lap count
(`RaceState::onFinishLine`, `race_state.cpp:315-367`, §5.6). **(ROM)** Lap counts are 1, 2 or 3; every table with more
than one lap starts on a multilap piece; one (`ral/hard/1`) starts on a multilap piece with 1 lap (a one-lap circuit).
A `LapCount` of 0 would make `lapsLeft` 0 and never finish: reject 0.

## 3. Placement

### 3.1 Grid to world

For a `TrackPiece` row with fx32 gx, gy, gz (`trackLoaderLoadTrack`, `ov002_track_loader.cpp:115-122`):

- x = T(F(M(gx, 0x20000))), z = T(F(M(gz, 0x20000)));
- y = T(F(M(gy, 0x8000))) + 0x59A + `pieceYOffsetByEnvironment[env]`, env = `TrackInfo::environment` at that row;

where M is `FX_Mul` (`(a·b + 0x800) >> 12` in 64 bits, `FX_MulInline`, `src/vendor/NitroSDK/include/nitro/fx/fx.h:445-448`),
F is `FX_Floor` (clears the 12 fraction bits: floor for any sign, `fx.h:412-415`), and T(v) is `(s32)((double)v + 0.5)`
(C truncation toward zero). Because F already gives a whole number, T changes the result only for negative values,
where it adds one raw unit (for example −4096 → −4095). 0x20000 = 32.0 and 0x8000 = 8.0 are the cell size
([track-pieces.md](track-pieces.md) 2.3); 0x59A = 1434 raw ≈ 0.35 lifts ground pieces off y = 0.

`pieceYOffsetByEnvironment` is three fx32 at overlay 2 `.rodata` `0x0212BD60` (`ov002_track_loader.cpp:33`).
**(ROM)** It holds 0xCD (≈ 0.05) for Stadium and 0 for Desert and Rally; read it from the ROM like
[track-pieces.md](track-pieces.md) §3.

**(ROM)** Every gx, gy, gz in the 123 tables is a whole number in 0..19 (gy ≤ 17), so for them x = gx·0x20000,
y = gy·0x8000 + 0x59A + offset, z = gz·0x20000 exactly. The formula above is what a decoder implements; it should
still reject fractional or out-of-range cells (§3.6).

The packed (custom) format computes the same position from integer cells, going through `(fx32)((double)(g·4096) + 0.5)`
first (`trackLoaderUnpack`, `:270-273`); for cells 0..63 that is identical.

### 3.2 The piece and its model

`TrackPiece::TrackPiece` (`ov002_track_piece.cpp:228-251`) stores id, shape id (from the catalog), dup index 0,
checkpoint number `0xFF`, position and rotation, then calls `trackPieceSetPosition` and `trackPieceUpdateMarkers`.

- **Grid cell** (`trackPieceSetPosition`, `:312-314`; `trackPieceGetGridPos`, `:963-967`): `FX_Div(x, 32.0) >> 12`,
  `FX_Div(y, 8.0) >> 12`, `FX_Div(z, 32.0) >> 12`. With §3.1's positions this gives back gx, gy, gz (the Y offsets are
  smaller than a cell).
- **Raised** = y > 1.0 and the catalog piece has a `name2` (`:330`), i.e. gy ≥ 1 with `name2`.
- **Model path** `Tracks/<env>/<name>`: `name1` (or `name2` without `name1`) when not raised; `name2` when raised,
  except `balloon`/`zeppelin` (case-insensitive), which become `<word>`, `<word>F` or `<word>FB` by
  `TrackScene::balloonVariant` 0/1/2 (`:316-360`). `balloonVariant` is 0, or `random() % 3` in modes 1 and 8
  (`trackSceneLoadConfig`, `src/overlay2/ov002_track_scene.cpp:501-503`); a viewer offers the three variants, default 0.
- **Low model** `<modelPath>_low` when it exists (`:362-368`; `trackPieceLoadModel`, `:573-585`). The race switches
  between full and low models by distance and polygon budget (§3.7). A viewer draws the full model and may offer the
  low models.
- **Matrix** (`trackPieceLoadModel`, `:568`; `trackPieceUpdateTransform`, `:661-705`): rotation about Y by
  `s_unk_0212b654[rotation]`, translation = position + `s_off_NN[rotation]` chosen by the shape's unrotated
  `(sx, sz)` ([track-pieces.md](track-pieces.md) 2.5, 3.4). **(ROM)** the angle table is 0, 0x1922, 0x3244, 0x4B66
  (0, π/2, π, 3π/2 in fx32 radians).
- **Sine and cosine.** Every Y rotation here goes through the NitroSDK table lookup. For an fx32 angle `rad` (radians,
  0x6488 = 2π): r = `FX_ModS32(rad, 0x6488)` (the hardware divider's remainder, sign of the dividend,
  `src/vendor/NitroSDK/src/fx/src/fx_cp.c:386-392`); the helpers in `ov002_track_piece.cpp:59-81` and
  `ov002_track_scene.cpp:161-171` first fold a negative angle (take r of −rad, then r = 0x6488 − r), while `RotY`
  (`race_state.cpp:170-177`) does not fold (it only gets the four non-negative quarter angles); then
  idx = r · 0xFFFF / 0x6488 (integer division), and `FX_SinIdx(idx)` / `FX_CosIdx(idx)` read the s16 pair at entry
  `idx >> 4` of `FX_SinCosTable_`, 4096 entries of (s16 sin, s16 cos) (`fx_trig.h:148-168`). For the quarter turns
  0, 0x1922, 0x3244, 0x4B66 the index is 0, 0x3FFF, 0x7FFF, 0xBFFF, entries 0, 1023, 2047, 3071, one entry short of the
  exact quarter for rotations 1-3. **(ROM)** The (sin, cos) used are: rotation 0 (0, 4096), rotation 1 (4096, 6),
  rotation 2 (6, −4096), rotation 3 (−4096, −6). The backdrops' π (§4.5) is rotation 2's pair. A faithful viewer uses
  these, not `sin`/`cos` of the exact angle. Where the table lives: §7 item 8.
- **Pillars** ([track-pieces.md](track-pieces.md) 2.6; `trackPieceCreatePillars`, `ov002_track_piece.cpp:737-795`).
  Let G = the piece's grid row (`gridPos.y`, a `u8`). G = 0 or G > 15: no pillars (`:740-743`). Otherwise, with
  base = 0 and h = G, each set bit i of h (i = 0..3, heights 1, 2, 4, 8 from `s_unk_0212b64c`) adds one pillar part
  `TrackPiece(comboParts[i])` at y = T(base · 0x8000) + 0x59A (no environment offset), the parent's x and z and rotation,
  then base += that height (`:781-794`). **Rally piece 45 exception** (`:744-780`, id 45 and environment 2 only): for
  y = G down to 0, ask for the piece in the parent's column at y (x, z = the parent's position, y = T(y · 0x8000)) with
  `raceTrackGetPieceAt` (`editorGridPieceAt` in modes 6 and 7); at the first one with id 57 (others are passed over):
  - y = 1: no pillars;
  - found piece's y + 0x8000 ≥ the parent's y: no pillars;
  - G − y = 1: no pillars;
  - otherwise h = G − y − 1 and base = y + 1, then the bit loop above. (A following `y == 1` adjustment is dead code,
    `:773-776`.)

  With no 57 in the column, the normal stack. During loading the race grid is still empty, so the first stack is always
  the normal one; §3.4 rebuilds it.

### 3.3 Piece order (Rally)

In Rally (`raceSetup->environment == 2`) `raceTrackLoad` puts every piece with id 0x39 (57) first, in file order, then
the rest in file order (`ov002_race_track.cpp:498-511`); the editor does the same (`raceTrackSetPieces`, `:1113-1130`;
`editorGridAddPieces`, `ov002_editor_grid.cpp:176-183`). The reason is §3.4's pillar rule for piece 45. The order is the
index used by the grid, dup indices and `cp<n>` piece indices; it does **not** change checkpoint numbers, since 57 is not
a checkpoint piece and numbering follows the relative order of checkpoint pieces (§5.1).

### 3.4 Grid fill

`raceTrackFillGrid` (`ov002_race_track.cpp:1139-1233`) clears the 20×20×20 grid (`[y][x][z]`, `0xFF` empty) and, for
each piece i in §3.3's order, writes i into every occupied cell of its rotated footprint
([track-pieces.md](track-pieces.md) 2.3, 2.4), and for pieces that have pillars into the cells of every layer
0..gy−1 using the rotated grid's first layer (`:1156-1174`). Later pieces overwrite earlier ones. Rally exception: while
filling the pillar layers of a piece 45 (0x2D), a cell that already holds a piece 57 is not written and the pillars are
rebuilt with `trackPieceUpdatePillars(piece, position, TRUE)` (`:1164-1167`; `ov002_track_piece.cpp:709-733`), so
`trackPieceCreatePillars` runs again with the 57s already in the grid (§3.3 puts them first) and applies §3.2's rule.
During `trackLoaderLoadTrack` the grid is still empty (`0xFF` from `RaceTrack::RaceTrack`, `:452`), so the pillars are
first built full height and only changed here. The other pillar cells of the 45 are still written even when the rebuilt
stack is shorter. There is no bounds check on cells; a decoder rejects any footprint or pillar cell outside 0..19.

**(ROM)** Five pieces 45 in three tables hit the rule, each standing directly on top of a column of piece 57 cells, so
the scan meets the 57 at y = G − 1 and **all five end with no pillars**: `pla/easy/2` (two pieces 45 at row 4 over 57
cells in rows 0..3), `pla/medium/2` (two, the same), `ral/bonus/4` (one piece 45 at cell (11, 3, 9), rotation 3, over
57 cells in rows 0..2: no pillars, and its three pillar-layer cells stay the 57's).

The grid matters to a viewer only for overlays (occupied cells) and for the pillar exception above.

### 3.5 Collision variants (`_dup`)

Still in `raceTrackFillGrid` (`:1186-1232`): for each piece i in order, count pieces with the same id; one → dup index
0; otherwise `raceTrackFindNeighboursOfKind` (`:1393-1432`) scans the piece's grid layer gy for cells holding i and marks
`dupIndex` of every same-id piece in the 3×3 cells around each (window `x−1..x+1` clipped to 0..19, shifted to `0..2`
at x = 0), and i takes the lowest unmarked index (0..8); with no same-id neighbour it takes 0. A neighbour not yet
processed (index > i) still has the `dupIndex` 0 the constructor gave it (`TrackPiece::TrackPiece`,
`ov002_track_piece.cpp:231`), so it marks 0. Two quirks:

- The "cell holds i" test skips cell value 0, so **the piece at index 0 never finds its neighbours** and always gets 0.
  It is still a neighbour for the others: their window test only skips `0xFF` (`:1417-1418`), so cells holding 0 mark
  piece 0's index (0).
- Cell value `0xFF` passes the same test and is used to index `pieces[255]`, beyond the 127-entry array (it reads bytes
  of the grid and compares them with the piece pointer; never equal in practice). `RaceTrack::pieces` is at 0x60 and
  `grid` at 0x25C (`ov002_race_track.h`), so `pieces[255]` is the four grid bytes `[1][5][12..15]` read as a
  little-endian word; it can equal a piece's address only if that word is a main-RAM address
  (0x02000000..0x023FFFFF). **(ROM)** It never is on the 123 tables.

The index only names a separate collision object; every variant loads the same `.hzc` ([track-pieces.md](track-pieces.md)
4.2). **It has no visual effect.** A viewer may show it as information. **(ROM)** Highest dup index 5
(`sta/easy/1`); in 7 tables the index-0 piece has a same-id neighbour (the first quirk applies).

### 3.6 Decoder checks (fail closed)

Reject: a row whose `[1]` is not one of the six names (§2.1); wrong field counts or types; more than 127 pieces;
environment or time of day outside 0..2; lap count 0; rotation > 3; ids not in the environment's catalog; fractional
cells or cells outside 0..19; any footprint or pillar cell outside the grid. **(ROM)** None of the 123 tables trips any
of these.

### 3.7 What the race draws differently

- **Detail levels** (`raceTrackUpdateDetail`, `ov002_race_track.cpp:847-964`; `raceTrackSetDetailLevels`,
  `:1013-1063`; `trackPieceSetDetailLevel`, `ov002_track_piece.cpp:615-642`): full model near the camera, low model
  farther, the farthest `farCullCount` + 1 of the nine tracked far pieces hidden (`farCullCount` at most 7, so up to
  8), the next three low models drawn with alpha 30 (`trackPieceSetLowModelTranslucent`, `:648-657`), adapting to a
  2000-polygon budget. Draw orders by level are `s_unk_0212b650` (**(ROM)** 25, 30, 50, 60). Special cases:
  `des/practice/3` (Desert, difficulty 0, track 3) caps `farCullCount` at 4, so up to 5 pieces are hidden
  (`maxFarCullCount`, `ov002_race_track.cpp:321-328`; `:1021-1041`) and `des/practice/1` forces size 10 on pieces 101
  and 106 (`trackPieceUpdateCentre`, `ov002_track_piece.cpp:498-500`). A viewer draws every piece at level 0.
- **Markers** (arrows and arches) are made only while `showPieceMarkers` is set; `raceTrackLoad` clears it for races
  (`ov002_race_track.cpp:463`), so races show none ([track-pieces.md](track-pieces.md) 5.1). A viewer may offer them as an
  overlay.
- **Culling** per piece (`cull`, the "no cull" ids `s_unk_0212b674`, `trackPieceLoadModel`, `:556-561`) and the culling
  sphere ([nds-3d.md](nds-3d.md) §11) can be skipped by a viewer.

## 4. The scene beyond the pieces

### 4.1 Load order

`InGameMode::enter` (`src/core/in_game_mode.cpp:144-316`) makes a new `TrackScene` (`:211-213`), whose constructor
reads `config/tracks` (`TrackScene::TrackScene`, `ov002_track_scene.cpp:185-197` → `trackSceneLoadConfig`,
`:460-504`); then `trackSceneLoad` (`:279`), the players, `RaceTrack` and `raceTrackLoad` (`:287-290`), and finally
`raceTrackResetToStart` (`:309`). `trackSceneLoad` (`ov002_track_scene.cpp:231-299`), in order:

1. sky model (`:237-244`), §4.3;
2. ground particles with `misc/<ground>/<ground>` (`:253-265`), §4.4;
3. `trackSceneSetLights` (`:267`): four lights, material slots 0 and 1, fog (§4.6);
4. a collision plane, normal (0, 1, 0) through y = 0, surface 1 (Stadium, Rally) or 3 (Desert) (`:269-277`); invisible;
5. the environment's `Tracks/<env>/textureBatch`, kept loaded (`:279-281`; [nsbmd.md](nsbmd.md));
6. the piece catalog: `loadLayout`, `loadPieceData` (`:283-286`; [track-pieces.md](track-pieces.md) 1.1);
7. the four surroundings (`:288-294`), §4.5;
8. layer 0's camera: far clip 0x578000 (1400.0), near clip 1.0 (`:296-298`); both layers share that camera
   (`Application::setLayers`, `src/core/application.cpp:259-281`).

`<env>` is `sta`/`des`/`ral`, `<ground>` is `stadiumGrass`/`desertSand`/`rallyGrass` (`raceSetupGetGroundName`,
`race_setup.cpp:50,108-110`), `<tod>` is `rise`/`day`/`set`. Material edits at model load use the colour slots as they
are at that moment ([nds-3d.md](nds-3d.md) §10.2): the sky and ground models load before step 3, the surroundings, the
texture batch and the pieces after it. Of these only the pieces, surroundings and texture batch are track/misc models
whose colours step 3 decides; the ground model's materials are never drawn (§4.4) and sky materials are not edited
beyond the light mask.

### 4.2 `Scripts/config/tracks`

`trackSceneLoadConfig` (`ov002_track_scene.cpp:460-504`) builds the key `"<env>_<tod>"` (`:465`) and walks global
`tracks`; the entry whose key equals it as a `NameId<GeneralNames>` (lower-cased, `src/resources/name_table.h:188`) is
read (`:471`). Its 26 numbers, all fx32 with 1.0 = full intensity:

| Positions | Field (`TrackScene`, `src/overlay2/ov002_track_scene.h`) | Used for |
|---|---|---|
| `[1..3]` | `fogColor` r, g, b | fog colour (`setFog`) |
| `[4..6]` | `material0Ambient` | colour slot 0 (cars) ambient |
| `[7..9]` | `material0Diffuse` | slot 0 diffuse |
| `[10..12]` | `material0Specular` | slot 0 specular |
| `[13..15]` | `groundColor` | the ground quads' vertex colour (§4.4) |
| `[16..18]` | `material1Ambient` | colour slot 1 (track and misc models) ambient |
| `[19..21]` | `material1Diffuse` | slot 1 diffuse |
| `[22..24]` | `material1Specular` | slot 1 specular |
| `[25]` | `skySpinSpeed = FX_Mul([25], 0x29)` | added to the sky angle every frame (§4.3) |
| `[26]` | `skyAngle` | the sky's starting Y angle, fx32 radians |

Alpha stays 1.0 (`FxColor` default, `src/graphics/graphics_manager.h:64-71`). Colours become 5-bit by integer division by
132 ([nds-3d.md](nds-3d.md) §5). With no matching entry the constructor's defaults stay: fog and slot 0 colours
(0xE14, 0xD9A, 0xFD7), slot 1 and ground white, sky speed 1, angle 0 (`:185-197`).

**(ROM)** Nine entries, `sta|des|ral` × `rise|day|set`, each exactly 26 numbers. Fog colours are 5-bit 18..20 per
channel (grey, `sta_rise` slightly blue); ground colours 21..31; only the `day` entries turn the sky (`[25]` gives
1 or 2 raw per frame), `rise` and `set` hold it at angles between about 1.6 and 4.2 radians. The three Rally entries
differ only in slot 1 ambient and the sky values. A viewer reads the entry from the ROM.

### 4.3 Sky

`Sky/<env>/sky_<tod>` (`ov002_track_scene.cpp:237-244`): a `Visual3d` on layer 0, draw order 11, scale
(0x1B85, 0x1800, 0x1B85) ≈ (1.72, 1.5, 1.72), loaded and kept. Every frame `trackSceneUpdateSky` (`:376-384`) adds
`skySpinSpeed` to `skyAngle` (back to 0 once it reaches 0x6488 = 2π), rotates the sky about Y by it (§3.2's sine table
rule) and puts it at the camera's x and z with **y = 0** (`trackSceneUpdate`, `:358-361`). The sky is not fogged and its
materials keep their colours ([nds-3d.md](nds-3d.md) §10.2). **(ROM)** All nine sky models exist; `sky_day` (Stadium) is
two unlit, textured materials `sky01`/`sky02`, radius about 668 before scaling, so ≈ 1150 after, inside the 1400 far
clip.

A viewer: draw the sky first, centred under the camera (x, z) at y = 0, with the entry's angle; animate the `day`
spin optionally (one frame = 1/60 s).

### 4.4 Ground plane

Not a model: `GroundParticles` (`src/graphics/ground_particles.cpp:45-95`), a particle system with no particles and a
custom draw, made with the name `misc/<ground>/<ground>` (`trackSceneLoad`, `:253-265`: draw order 4, drawn immediately).
Its colour is `trackScene->groundColor` taken in the constructor (`:45-49`). The texture is the model's **widest** bound
texture (`particleContextFindTexture`, `src/graphics/particle_context.cpp:56-134`), bound with repeat in S and T, no
flip, colour 0 transparent (`particleContextBindTexture`, `:161-177`, called with `trns` TRUE at `:379`); the texture
matrix is identity and material colours are zeroed before the draw (`drawVisualParticles`, `:204-206,371-382`). The
model's own polygons are never drawn.

`GroundParticles::draw` (`ground_particles.cpp:60-95`), in world space (the camera matrix only):

- polygon attributes: no lights, modulate, no culling, polygon ID 0, alpha 31, **fog on**;
- c = clamp((camera y − 0x2666) >> 2, 0, 0x2000) (camera y in raw fx32; 0x2666 ≈ 2.4); quad height
  h = 0xF9A − c − 0xF32 = 0x68 − c raw, so the plane sits at y ≈ 0.025 and sinks to ≈ −1.975 as the camera rises
  from 2.4 to 10.4 units;
- 5 × 5 quads, i, j = 0..4: scale (0x10002, 1.0, 0x10002) then translate (i·0xFFFC − 0xC000, 0xF9A − c,
  j·0xFFFC − 0xC000) in scaled units; corners (±0x7FFE, −0xF32, ±0x7FFE) as fx16. In world units each quad is
  ≈ 256 × 256 centred on x, z ≈ 256·i − 192 and 256·j − 192, so the plane covers about −320..960 on x and z, a
  1280-unit square centred on (320, 320);
- vertex colour `GX_RGB(r/132, g/132, b/132)` of `groundColor`;
- texture coordinates `G3_TexCoord(0x900000, 0)`, `(0x900000, 0x900000)`, `(0, 0x900000)`, `(0, 0)` for the corners
  (−x, +z), (−x, −z), (+x, −z), (+x, +z). `G3_TexCoord` packs `(s16)(v >> 8)` in 1.11.4 texels (`GX_FX16ST`,
  `src/vendor/NitroSDK/include/nitro/gx/g3.h:614`), so 0x900000 (2304.0) **wraps to −1792 texels**: each quad repeats
  the texture 14 times per axis (**(ROM)** every ground texture is 128 × 128), mirrored relative to the intended +18.

**(ROM)** `misc/stadiumGrass`, `desertSand` and `rallyGrass` each hold one 128 × 128 4×4-compressed texture (`grass`,
`desertsand`, `rallygrass`) on a dummy quad.

### 4.5 Surroundings

`trackSceneCreateStadiumBackdrop` / `DesertBackdrop` / `RallyBackdrop` (`ov002_track_scene.cpp:388-456`) each place two
models four times on layer 0, draw order 21, culling disabled, loaded but not kept. Instance i uses model `[i >> 1]`;
instances 1 and 3 are rotated about Y by 0x3244 (π, §3.2's rule: index 0x7FFF); the translation is the offset below
plus (0x140000, 0, 0x140000) = (320, 0, 320).

| Environment | Model A (instances 0, 1) | Model B (instances 2, 3) | Offsets 0..3 (x or z, fx32) |
|---|---|---|---|
| Stadium | `tracks/sta/StadiumSide` | `tracks/sta/StadiumScreen` | x +0x1E0000, x −0x1FFFFF, z −0x1D7FFF, z +0x1D8000 |
| Desert | `misc/desertsand/lg_dune` | `misc/desertsand/sm_dune` | x +0x271000, x −0x270FFF, z −0x270FFF, z +0x271000 |
| Rally | `misc/rallygrass/bighill` | `misc/rallygrass/smallhill` | x +0x24E000, x −0x24DFFF, z −0x243FFF, z +0x244000 |

That is ±480/512, ±472 (Stadium), ±625 (Desert), ±590 and ±580 (Rally) world units from (320, 0, 320). They are track or
misc models, so slot 1's colours and light mask 0xC apply ([nds-3d.md](nds-3d.md) §10.2; `dunes` gets halved
specular). **(ROM)** All six models exist; `StadiumSide`/`StadiumScreen` take textures from the Stadium texture batch,
the dunes and hills have their own.

### 4.6 Lights, material slots, fog, clear colour

Specified in [nds-3d.md](nds-3d.md) §9, §10.2 and the "Race" row of §10.3; summary with this spec's sources:

- `trackSceneSetLights` (`ov002_track_scene.cpp:303-319`): lights 0 and 1 direction normalize(−0xFFF, −0x13FF, 0),
  lights 2 and 3 normalize(0x800, −0x1A65, 0x800), all white; slot 0 = `config/tracks` `[4..12]` with light mask 3;
  slot 1 = `[16..24]` with mask 0xC; fog on, colour `[1..3]`, slope 1, offset 0x60.
- Every frame `trackSceneUpdate` (`:358-373`) re-aims light 1 (colour 0x385 → 6) and light 2 (0x68F → 12) from the
  camera's horizontal forward. Track pieces use lights 2 and 3 only (mask 0xC), so light 2 follows the camera and light 3
  is fixed.
- Clear colour black, alpha 0 ([nds-3d.md](nds-3d.md) §9); the sky covers it.
- Projection: vertical field of view from the camera's `fov` in degrees (`Camera::setFov`, `src/race/camera.cpp:31-36`;
  `NNS_G3dGlbPerspectiveW`, `src/graphics/graphics_manager.cpp:1121`), aspect 0x1555 (4:3), near 1.0, far 1400.0 (§4.1).

### 4.7 What is not there

- **PVS:** `GraphicsManager::loadModel` asks `PvsTable` for every model name (`graphics_manager.cpp:655-658`) and
  `modelExists` looks for `graphics/<name>.pvs` first (`:618-636`), but **(ROM)** the VFS has no `.pvs` file, so no
  model of a track scene uses one.
- **Track objects:** `TrackObjectSetup` registers handlers for `FixedCamera`, `CameraTrigger`, `CarCamTrigger`,
  `CameraFovTrigger`, `SoundSource`, `ChallengeFinishLine`, `ChallengeFinishBox`
  (`src/overlay2/ov002_track_object_setup.cpp:397-405`), but the function `InGameMode::enter` calls after
  `trackSceneLoad` to set them up is empty (`func_ov002_0211e7ac`, `:437`; `in_game_mode.cpp:280`), no `Track` row
  names them, and who would call the handlers is not decompiled yet (`src/race/track_object_handlers.cpp:46`). Treated as
  unused (medium; §7).
- **Stands, crowds, other props:** none beyond §4.5's surroundings and pieces such as the Stadium sculptures, which are
  ordinary catalog pieces.
- The collision ground plane (§4.1 step 4) is invisible.

### 4.8 Viewer recipe

1. Environment e and time of day t from the file (§1.2); load catalog, `PieceData`, overlay 2 tables
   ([track-pieces.md](track-pieces.md)).
2. Material preset "race" for (e, t) from `config/tracks` (§4.2, [nds-3d.md](nds-3d.md) §10.3).
3. Sky (§4.3), ground plane (§4.4), surroundings (§4.5), texture batch.
4. Pieces with §3's matrices, models (full detail, balloon variant 0) and pillars; start gate lamps (§5.4).
5. Optional overlays: grid cells, roles, markers, trigger rectangles (§5.2), start point, collision meshes.
6. Camera: the start camera of §5.5, then orbit/fly.

## 5. Checkpoints, start, finish, laps

### 5.1 Roles and triggers

Roles come from the four code predicates for the race's environment ([track-pieces.md](track-pieces.md) 5.1, 3).

- **Start piece** = the first piece, in §3.3's order, that is a start or multilap piece (`findStartPiece`,
  `ov002_race_track.cpp:356-367`). Further start pieces are ignored.
- **Finish lines** (`raceTrackMakeFinishLines`, `:1268-1274`): a trigger named `finish` on **every** finish or multilap
  piece, including the start piece when it is multilap.
- **Checkpoints** (`raceTrackMakeCheckpoints`, `:1285-1352`): every checkpoint piece, in §3.3's order, gets
  `checkpointNumber` 0, 1, 2, ... and a trigger `cp<number>`; then, if the start piece is a multilap piece, it gets the
  next number (it has no `cp` trigger) and `checkpointCount` counts it.
- Both are rebuilt at every full restart (`RaceState::restart`, `race_state.cpp:255-262`).

**(ROM)** Every table has exactly one start-or-multilap piece; finish-or-multilap pieces: one, except `des/bonus/2`,
`ral/hard/2` and `ral/hard/4`, which have two; checkpoints 0..11.

### 5.2 Trigger geometry

[track-pieces.md](track-pieces.md) 5.3 (from `raceTrackMakeCheckpoints` and `raceTrackMakeFinishLine`,
`ov002_race_track.cpp:1356-1388`): the model matrix scaled by the catalog's trigger scales and moved by its trigger
offsets, with Stadium piece 0x81's fixed tilt and the checkpoint/finish difference in how the Z offset is applied. A
viewer draws each as the rectangle described there.

### 5.3 Start position and direction

At a full restart `RaceState::restart` calls `setRespawnPoint(&start->position, start->rotation, start)`
(`race_state.cpp:263-268`). `RaceState::setRespawnPoint` (`:475-517`):

- P = the piece's **position** (§3.1, without the model offset `s_off`);
- o = the start piece's `PieceData` marker `raisedOffset` when the piece is raised, else `groundOffset`; d = its
  `direction` (default (0, 0, −0xFFF) for a piece without an entry);
- R = `RotY` by 0, 0x1922, 0x3244, 0x4B66 for rotation 0..3 (§3.2's sine rule); S = P + o·R, D = d·R (row vectors,
  `MTX_MultVec33`).

`trackSceneSetStartPoint(S, D)` (`ov002_track_scene.cpp:528-559`) casts a segment from S straight down, length 10.0,
through the collision world; on a hit the point is the hit minus 0xB8 (≈ 0.045) in y, else S. The start piece's
collision is enabled just before (`raceTrackSetCurrentPiece`, `race_state.cpp:266`), and the y = 0 plane is always there.
Enabling a piece's collision also adds its pillars' meshes, after the piece's (`trackPieceSetCollision`,
`ov002_track_piece.cpp:505-528`), each transformed by its own model matrix. `CollisionWorld::castSegment`
(`src/collision/collision_world.cpp:129-150`) tests the shapes from the last added to the first and `hits[0]` is the
first one hit in that order (the pillars, then the start piece, then the ground plane added by `trackSceneLoad`), not
the nearest; within one mesh `TrimeshPrimitive::intersectSegment` keeps the nearest triangle
(`src/collision/trimesh_primitive.cpp:122-195`, with `intersectSegmentTriangle` `:276-324` and the plane's
`PlaneShape::intersectSegment`, `src/collision/collision_shape.cpp:129-167`). **(ROM)** Every one of the 123 drops
hits the start piece's own mesh.
The start matrix is `mtxBasisFromDirection(point, D, up = (0, 1, 0))`: row 2 = D normalised, row 0 = normalise(up × row
2), row 1 = row 2 × row 0 ([track-pieces.md](track-pieces.md) 2.5). If D.y ≠ 0 the code first multiplies D.y by −0xFFF
as an integer (no shift), turning D nearly vertical; **(ROM)** every start and multilap marker direction is
(0, 0, −0xFFF), so this never happens. Every player's car matrix is set to the start matrix (`Player::reset`,
`src/overlay2/ov002_player.cpp:136-154`), so the car faces D: at rotation 0, −Z.

A viewer without collision can use S with y unchanged (the drop is at most 10 units onto the start piece's surface) and
mark it as approximate, or drop it onto the start piece's `.hzc`.

### 5.4 Start gate lamps

`raceTrackLoad` and `raceTrackResetToStart` give the start piece's model to `trackSceneSetStartModel`
(`ov002_race_track.cpp:513-515,578`), which attaches a `VisualShader` with lamps (13, 0, 0) unless replaying
(`ov002_track_scene.cpp:508-523`). Before the countdown the start gate therefore shows its red lamp; the countdown lights
red, red, amber, green ([nds-3d.md](nds-3d.md) §11; `RaceState::updateCountdown`, `race_state.cpp:414-473`). Only the
start piece gets a shader: lamp materials on any other piece render as ordinary materials. A viewer default: lamps
(13, 0, 0) on the start piece.

### 5.5 Start camera (default viewer camera)

There is no intro fly-over: the race starts on the chosen chase camera. `RaceTrack::RaceTrack` picks the kind from the
profile's saved camera for the environment: 0 → kind 1 (`Chase1Camera`), 1 → kind 3 (car-mounted), else kind 2
(`ov002_race_track.cpp:441-448`). A new or reset profile has `cameras[0..2]` = 0 (`Profile::reset`,
`src/io/profile.cpp:43-53`), so the default start camera is kind 1, `Chase1Camera`; the viewer uses it:

- Parameters from `Scripts/config/cameras`, table `cameras`, entry keyed by the environment short name
  (`Chase1Camera::loadConfig`, `src/race/chase1_camera.cpp:247-268`): `Chase1Height` H, `Chase1Distance` D,
  `Chase1LookAtOffset` L, `Chase1FOV` (degrees), plus damping values that do not matter at rest. Constructor defaults
  if missing: H 0x2A00, D 0x6333, L 0x4800, FOV 0x32000 (`:76-91`).
- At rest on a flat start (`Chase1Camera::reset` and the first `update`, `:95-245`): with car position C and forward
  f = row 2 of the start matrix, eye E = C − f·D + (0, 1, 0)·H and target A = E + f·L; A.y is raised to at least 0x59A;
  if E.y < 0xD9A, E is moved to A − |A − E|·normalise(A.x − E.x, A.y − 0xD9A, A.z − E.z).
- The camera's **world matrix** is `mtxLookAt(E, A, up = (0, 1, 0))` (`src/collision/matrix_math.cpp:188-196`): row 2 =
  normalise(A − E), row 0 = normalise(up × row 2), row 1 = row 2 × row 0, row 3 = E. It is not a view matrix:
  `GraphicsManager::setupCamera` (`src/graphics/graphics_manager.cpp:1120-1142`) builds the view from it with
  `NNS_G3dGlbLookAt(eye = row 3, up = row 1, target = row 3 + row 2)` (mirrored first only in mirror mode), after
  `NNS_G3dGlbPerspectiveW` with the camera's field of view (§4.6).

**(ROM)** `config/cameras` has `sta`, `des`, `ral`: FOV 70 / 67.5 / 67.5, height ≈ 2.25 / 2.65 / 2.42, distance
≈ 4.85 / 6.15 / 5.95, look-at offset 3.25 in all.

### 5.6 Laps and finishing (for completeness)

`RaceState::onFinishLine` (`race_state.cpp:315-367`): if the start piece is not multilap, crossing a finish line ends
the race once every checkpoint has been passed (`checkpointsPassed == checkpointCount`). If it is multilap, the first
crossing after a restart is skipped (`skipFinishLine`), and each later crossing with every `cp0..cp(count−2)` passed
counts a lap; the last lap finishes, otherwise the start piece counts as a checkpoint and the checkpoints are re-armed.

## 6. Census (ROM)

Scripts: `scripts/census.py` and `scripts/table.py` in this phase's scratch folder (not in the repo). They read
`tmds lua eval --json` dumps of all 163 chunks and overlay 2 bytes from the ROM, and emulate §2-§5 (row dispatch,
positions, Rally order, grid fill with pillars and the 45-on-57 rule, dup indices with the index-0 quirk, roles).
Footprints use the 58 shape grids at the addresses of [track-pieces.md](track-pieces.md) 3.4 and shape sizes from the
`TPV_` names (1.8 there).

### 6.1 Summary

| | Count |
|---|---|
| `Scenes/**.dcsc` | 135: 90 race, 15 platform, 15 puzzle, 15 puzzle layouts |
| `Track` tables | 123 (the 120 non-layout scenes and 3 prebuilds) |
| Pieces | 6478; 2..126 per table (races 17..114, platform 52..126, puzzles 2..47, prebuilds 11) |
| Raised pieces / with pillars | 4238 / 773 (pillars only in Rally) |
| Balloon or zeppelin pieces raised | 29 |
| Environments | races by folder; platform and puzzle track n is environment n (0 Stadium, 1 Desert, 2 Rally) |
| Times of day (rise / day / set) | races 20 / 54 / 16; platform 3 / 12 / 0; puzzles 2 / 13 / 0; prebuilds 0 / 3 / 0 |
| Laps (1 / 2 / 3) | races 66 (one implicit) / 3 / 21; all others 1 |
| Race author times (HUD form) | 0:14.66 (`ral/practice/1`, raw 60088) .. 2:23.69 (`ral/extreme/4`) |
| Medal ghost times | every race has version-4 gold/silver/bronze ghosts with author < gold < silver < bronze (§2.5) |
| Grid extent used | 0..19 on every axis (union); highest piece row gy 17 |
| Out of grid, unknown ids, fractional cells, rotations > 3, rows before `Environment` | none |
| Cells claimed by more than one piece | 3 tables: `des/medium/0` (three identical copies of piece 70 at one cell: 6 cells each claimed three times), `sta/extreme/1` (piece 2 twice at one cell, rotations 0 and 2), `pla/easy/2` (3 cells where a raised piece 49 with pillars and a piece 51 with pillars meet) |
| Piece 45 pillar cells skipped over piece 57 | 3 tables: `pla/easy/2` (8 cells, 2 pieces), `pla/medium/2` (8, 2), `ral/bonus/4` (3, 1); all five pieces end with no pillars (§3.4) |
| Highest dup index | 5 |
| `.pvs` files | none |
| Sky, ground and surrounding models | all 9 + 3 + 6 present |

Overlapping copies are drawn by the game as they are (coincident models); a viewer draws them too and lists them.

### 6.2 Per table

Columns: environment, time of day (the file's), laps (`1*`: no `LapCount` row, default 1), author time as the HUD shows
it with the raw fx32, piece rows, bounds in grid cells x / y / z (inclusive, footprints and pillars included), the start
piece's role, checkpoint pieces, raised pieces (with pillars; balloon/zeppelin), highest dup index, notes.

| Scene | Env | ToD | Laps | Author time | Pieces | Bounds x / y / z | Start | CP | Raised | Dup | Notes |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `sta/practice/0` | Sta | set | 1 | 0:16.17 (66273) | 62 | 8-16 / 1-12 / 1-18 | start | 2 | 62, 1 balloon/zeppelin | 2 |  |
| `sta/practice/1` | Sta | rise | 1 | 0:19.01 (77905) | 60 | 0-16 / 2-14 / 1-14 | start | 2 | 60 | 4 |  |
| `sta/practice/2` | Sta | day | 1 | 0:18.76 (76881) | 51 | 3-19 / 0-11 / 8-19 | start | 2 | 43 | 2 |  |
| `sta/practice/3` | Sta | day | 1 | 0:21.20 (86876) | 45 | 0-13 / 0-11 / 1-17 | start | 2 | 17, 1 balloon/zeppelin | 2 |  |
| `sta/practice/4` | Sta | set | 1 | 0:25.11 (102891) | 62 | 4-15 / 0-11 / 2-16 | start | 2 | 53 | 3 |  |
| `sta/easy/0` | Sta | set | 3 | 0:52.84 (216473) | 41 | 0-17 / 0-11 / 7-19 | multilap | 4 | 37, 3 balloon/zeppelin | 1 |  |
| `sta/easy/1` | Sta | day | 1 | 0:21.00 (86016) | 92 | 5-16 / 3-11 / 0-18 | start | 2 | 92 | 5 |  |
| `sta/easy/2` | Sta | day | 1 | 0:35.94 (147251) | 45 | 3-16 / 0-11 / 3-16 | start | 3 | 35 | 2 |  |
| `sta/easy/3` | Sta | day | 1 | 0:16.67 (68321) | 35 | 5-15 / 0-11 / 3-16 | start | 2 | 26, 2 balloon/zeppelin | 2 |  |
| `sta/easy/4` | Sta | rise | 1 | 0:30.86 (126443) | 60 | 6-16 / 0-11 / 7-19 | start | 5 | 54 | 4 |  |
| `sta/medium/0` | Sta | day | 3 | 1:36.79 (396492) | 49 | 0-14 / 0-11 / 2-19 | multilap | 5 | 24 | 2 |  |
| `sta/medium/1` | Sta | day | 1 | 0:43.22 (177070) | 81 | 0-19 / 0-7 / 1-19 | start | 3 | 10 | 3 |  |
| `sta/medium/2` | Sta | rise | 3 | 1:14.59 (305561) | 36 | 0-16 / 0-11 / 7-18 | multilap | 3 | 28, 1 balloon/zeppelin | 2 |  |
| `sta/medium/3` | Sta | day | 3 | 1:22.21 (336773) | 62 | 1-16 / 0-11 / 5-15 | multilap | 4 | 41, 1 balloon/zeppelin | 2 |  |
| `sta/medium/4` | Sta | day | 1 | 0:42.57 (174407) | 114 | 0-17 / 0-10 / 0-19 | start | 4 | 64 | 4 |  |
| `sta/hard/0` | Sta | day | 2 | 1:01.58 (252272) | 53 | 5-18 / 0-11 / 4-19 | multilap | 4 | 29 | 3 |  |
| `sta/hard/1` | Sta | day | 1 | 0:54.95 (225116) | 80 | 2-17 / 1-11 / 0-19 | start | 3 | 80 | 2 |  |
| `sta/hard/2` | Sta | day | 1 | 0:33.34 (136601) | 57 | 7-19 / 0-5 / 6-17 | start | 5 | 10 | 3 |  |
| `sta/hard/3` | Sta | day | 1 | 0:43.30 (177397) | 66 | 0-19 / 0-8 / 2-19 | start | 5 | 32 | 1 |  |
| `sta/hard/4` | Sta | day | 1 | 0:58.72 (240558) | 111 | 0-18 / 0-11 / 0-19 | start | 4 | 86 | 3 |  |
| `sta/extreme/0` | Sta | rise | 1 | 0:57.43 (235274) | 81 | 1-19 / 0-10 / 0-19 | start | 5 | 60 | 2 |  |
| `sta/extreme/1` | Sta | day | 1 | 1:02.86 (257515) | 75 | 1-18 / 0-12 / 0-19 | start | 4 | 52 | 2 | 1 cell claimed twice |
| `sta/extreme/2` | Sta | rise | 3 | 1:04.93 (265994) | 49 | 1-13 / 0-10 / 3-12 | multilap | 5 | 16, 1 balloon/zeppelin | 2 |  |
| `sta/extreme/3` | Sta | day | 3 | 1:01.01 (249937) | 37 | 1-9 / 1-12 / 4-13 | multilap | 4 | 37 | 3 |  |
| `sta/extreme/4` | Sta | day | 3 | 1:30.85 (372162) | 53 | 4-13 / 2-7 / 4-15 | multilap | 4 | 53 | 3 |  |
| `sta/bonus/0` | Sta | day | 1 | 0:29.64 (121446) | 35 | 5-19 / 0-14 / 0-19 | start | 1 | 29, 1 balloon/zeppelin | 2 |  |
| `sta/bonus/1` | Sta | day | 1 | 0:21.27 (87162) | 36 | 5-13 / 0-11 / 5-15 | start | 4 | 23, 1 balloon/zeppelin | 2 |  |
| `sta/bonus/2` | Sta | day | 1 | 0:29.85 (122306) | 51 | 3-19 / 0-11 / 8-18 | start | 5 | 43, 1 balloon/zeppelin | 2 |  |
| `sta/bonus/3` | Sta | day | 1 | 0:25.73 (105431) | 31 | 5-15 / 0-15 / 0-19 | start | 1 | 20 | 1 |  |
| `sta/bonus/4` | Sta | day | 1 | 0:39.53 (161955) | 54 | 1-13 / 0-6 / 2-19 | start | 3 | 49 | 2 |  |
| `des/practice/0` | Des | set | 1 | 0:17.72 (72622) | 70 | 2-18 / 3-10 / 4-18 | start | 2 | 70 | 3 |  |
| `des/practice/1` | Des | rise | 1 | 0:20.70 (84828) | 41 | 3-18 / 0-11 / 1-17 | start | 1 | 9 | 2 |  |
| `des/practice/2` | Des | day | 1 | 0:20.12 (82452) | 58 | 3-13 / 0-11 / 3-19 | start | 2 | 35 | 3 |  |
| `des/practice/3` | Des | set | 1 | 0:22.68 (92938) | 47 | 4-18 / 0-4 / 2-12 | start | 2 | 16 | 2 |  |
| `des/practice/4` | Des | rise | 1 | 0:19.76 (80977) | 44 | 1-14 / 0-11 / 3-18 | start | 1 | 30 | 3 |  |
| `des/easy/0` | Des | rise | 1 | 0:23.87 (97812) | 37 | 3-17 / 4-11 / 5-15 | start | 1 | 37 | 3 |  |
| `des/easy/1` | Des | day | 1 | 0:27.39 (112230) | 60 | 0-19 / 0-9 / 2-18 | start | 2 | 56 | 2 |  |
| `des/easy/2` | Des | day | 1 | 0:29.17 (119521) | 45 | 5-14 / 0-5 / 11-19 | start | 1 | 13 | 2 |  |
| `des/easy/3` | Des | day | 1 | 0:25.42 (104161) | 73 | 10-14 / 2-13 / 6-17 | start | 2 | 73 | 2 |  |
| `des/easy/4` | Des | day | 3 | 0:46.55 (190709) | 45 | 8-16 / 0-6 / 6-17 | multilap | 1 | 24 | 2 |  |
| `des/medium/0` | Des | day | 1* | 0:34.15 (139919) | 30 | 5-15 / 8-15 / 0-19 | start | 2 | 30 | 1 | no `LapCount` row; 6 cells claimed three times |
| `des/medium/1` | Des | day | 1 | 0:41.75 (171008) | 57 | 4-17 / 2-8 / 0-19 | start | 2 | 57 | 3 |  |
| `des/medium/2` | Des | day | 1 | 0:29.85 (122306) | 55 | 1-15 / 0-5 / 3-13 | start | 5 | 24 | 2 |  |
| `des/medium/3` | Des | day | 1 | 0:38.15 (156303) | 63 | 1-19 / 0-19 / 0-17 | start | 2 | 50 | 3 |  |
| `des/medium/4` | Des | day | 1 | 1:00.81 (249118) | 110 | 0-17 / 1-14 / 3-17 | start | 3 | 110 | 3 |  |
| `des/hard/0` | Des | day | 1 | 0:24.90 (102031) | 53 | 8-16 / 0-3 / 10-17 | start | 7 | 10 | 3 |  |
| `des/hard/1` | Des | day | 1 | 0:52.28 (214179) | 78 | 0-14 / 0-7 / 2-18 | start | 3 | 25 | 2 |  |
| `des/hard/2` | Des | set | 1 | 0:25.85 (105922) | 48 | 3-13 / 0-7 / 9-18 | start | 5 | 36 | 2 |  |
| `des/hard/3` | Des | day | 1 | 0:26.51 (108625) | 40 | 7-15 / 0-5 / 12-19 | start | 5 | 17 | 3 |  |
| `des/hard/4` | Des | rise | 1 | 0:22.70 (93020) | 55 | 3-13 / 0-5 / 6-18 | start | 4 | 12 | 2 |  |
| `des/extreme/0` | Des | rise | 1 | 0:20.25 (82944) | 46 | 7-15 / 0-3 / 6-16 | start | 4 | 4 | 3 |  |
| `des/extreme/1` | Des | day | 2 | 0:36.28 (148643) | 37 | 3-10 / 0-5 / 8-19 | multilap | 4 | 3 | 3 |  |
| `des/extreme/2` | Des | day | 1 | 0:24.69 (101171) | 40 | 3-12 / 0-3 / 4-17 | start | 4 | 8 | 2 |  |
| `des/extreme/3` | Des | set | 1 | 0:29.72 (121774) | 48 | 6-15 / 0-5 / 7-19 | start | 6 | 14 | 3 |  |
| `des/extreme/4` | Des | day | 3 | 1:29.00 (364584) | 47 | 1-9 / 0-3 / 5-18 | multilap | 6 | 15 | 2 |  |
| `des/bonus/0` | Des | day | 1 | 0:55.90 (229007) | 72 | 1-19 / 0-5 / 5-16 | start | 6 | 38 | 2 |  |
| `des/bonus/1` | Des | rise | 3 | 0:55.15 (225935) | 46 | 2-13 / 0-4 / 7-18 | multilap | 3 | 7 | 3 |  |
| `des/bonus/2` | Des | set | 1 | 0:19.82 (81223) | 59 | 5-13 / 0-6 / 8-18 | start | 2 | 34 | 2 | 2 finish pieces |
| `des/bonus/3` | Des | set | 3 | 0:54.34 (222617) | 47 | 3-12 / 0-5 / 8-18 | multilap | 3 | 23 | 2 |  |
| `des/bonus/4` | Des | day | 1 | 0:34.98 (143319) | 67 | 6-17 / 4-10 / 5-16 | start | 2 | 67 | 3 |  |
| `ral/practice/0` | Ral | rise | 1 | 0:15.39 (63078) | 40 | 3-14 / 0-8 / 3-18 | start | 1 | 35 (35 pillared) | 2 |  |
| `ral/practice/1` | Ral | set | 1 | 0:14.66 (60088) | 51 | 4-18 / 0-5 / 5-17 | start | 4 | 0 | 1 |  |
| `ral/practice/2` | Ral | day | 1 | 0:19.97 (81838) | 53 | 3-18 / 0-5 / 4-19 | start | 4 | 9 (6 pillared) | 1 |  |
| `ral/practice/3` | Ral | rise | 1 | 0:18.41 (75448) | 47 | 0-8 / 0-9 / 2-17 | start | 2 | 34 (34 pillared) | 2 |  |
| `ral/practice/4` | Ral | set | 1 | 0:17.58 (72048) | 56 | 4-18 / 0-7 / 9-19 | start | 4 | 42 (35 pillared) | 3 |  |
| `ral/easy/0` | Ral | rise | 1 | 0:19.09 (78233) | 17 | 5-18 / 0-4 / 5-19 | start | 1 | 10 (10 pillared) | 1 |  |
| `ral/easy/1` | Ral | day | 1 | 0:16.22 (66478) | 18 | 7-16 / 0-3 / 4-13 | start | 1 | 0 | 0 |  |
| `ral/easy/2` | Ral | day | 3 | 1:04.66 (264888) | 50 | 3-17 / 0-6 / 12-19 | multilap | 6 | 12 (12 pillared) | 3 |  |
| `ral/easy/3` | Ral | set | 1 | 0:19.14 (78438) | 25 | 1-14 / 0-8 / 9-19 | start | 4 | 20 (17 pillared), 3 balloon/zeppelin | 1 |  |
| `ral/easy/4` | Ral | rise | 1 | 0:36.75 (150528) | 38 | 5-19 / 0-9 / 0-18 | start | 3 | 35 (35 pillared) | 1 |  |
| `ral/medium/0` | Ral | rise | 1 | 0:22.30 (91381) | 44 | 3-15 / 0-15 / 1-19 | start | 4 | 16 (14 pillared), 2 balloon/zeppelin | 2 |  |
| `ral/medium/1` | Ral | day | 1 | 0:29.62 (121364) | 59 | 0-18 / 0-5 / 0-12 | start | 6 | 0 | 2 |  |
| `ral/medium/2` | Ral | rise | 2 | 0:54.59 (223641) | 55 | 3-19 / 0-7 / 6-19 | multilap | 6 | 14 (12 pillared), 2 balloon/zeppelin | 3 |  |
| `ral/medium/3` | Ral | set | 3 | 1:01.31 (251166) | 66 | 4-13 / 0-12 / 2-19 | multilap | 4 | 26 (10 pillared), 2 balloon/zeppelin | 2 |  |
| `ral/medium/4` | Ral | day | 1 | 0:46.27 (189562) | 59 | 6-19 / 0-5 / 4-19 | start | 8 | 32 | 2 |  |
| `ral/hard/0` | Ral | set | 3 | 1:45.80 (433397) | 48 | 1-14 / 0-4 / 11-19 | multilap | 8 | 17 (15 pillared) | 2 |  |
| `ral/hard/1` | Ral | day | 1 | 0:39.88 (163389) | 82 | 0-18 / 0-5 / 0-18 | multilap | 7 | 0 | 3 | multilap start, 1 lap |
| `ral/hard/2` | Ral | set | 1 | 0:26.33 (107888) | 56 | 4-18 / 0-5 / 2-18 | start | 3 | 33 (25 pillared), 1 balloon/zeppelin | 1 | 2 finish pieces |
| `ral/hard/3` | Ral | day | 3 | 1:35.16 (389816) | 53 | 1-17 / 0-5 / 3-19 | multilap | 5 | 28 (13 pillared) | 2 |  |
| `ral/hard/4` | Ral | day | 1 | 0:34.86 (142827) | 54 | 4-18 / 0-5 / 3-14 | start | 6 | 15 (10 pillared), 2 balloon/zeppelin | 2 | 2 finish pieces |
| `ral/extreme/0` | Ral | day | 3 | 1:03.39 (259686) | 41 | 6-19 / 0-6 / 5-15 | multilap | 4 | 4 (3 pillared) | 1 |  |
| `ral/extreme/1` | Ral | day | 3 | 1:13.78 (302243) | 27 | 5-15 / 0-3 / 7-19 | multilap | 6 | 1 (1 pillared) | 1 |  |
| `ral/extreme/2` | Ral | rise | 1 | 0:32.77 (134266) | 51 | 5-16 / 0-6 / 5-18 | start | 7 | 27 (25 pillared), 1 balloon/zeppelin | 2 |  |
| `ral/extreme/3` | Ral | rise | 3 | 1:56.35 (476610) | 38 | 0-19 / 0-3 / 5-17 | multilap | 7 | 0 | 0 |  |
| `ral/extreme/4` | Ral | rise | 3 | 2:23.69 (588595) | 62 | 6-15 / 0-7 / 0-19 | multilap | 11 | 25 (20 pillared) | 3 |  |
| `ral/bonus/0` | Ral | day | 3 | 1:06.32 (271687) | 45 | 5-16 / 0-5 / 3-16 | multilap | 4 | 0 | 1 |  |
| `ral/bonus/1` | Ral | day | 1 | 0:24.47 (100270) | 65 | 1-15 / 0-10 / 2-13 | start | 4 | 18 (13 pillared), 2 balloon/zeppelin | 3 |  |
| `ral/bonus/2` | Ral | day | 1 | 0:26.38 (108093) | 46 | 5-19 / 0-7 / 1-13 | start | 2 | 19 (19 pillared) | 2 |  |
| `ral/bonus/3` | Ral | set | 3 | 0:42.30 (173301) | 40 | 8-17 / 0-7 / 7-15 | multilap | 3 | 40 (21 pillared) | 2 |  |
| `ral/bonus/4` | Ral | day | 1 | 0:34.73 (142295) | 45 | 6-16 / 0-6 / 6-15 | start | 3 | 45 (45 pillared) | 3 | 3 pillar cells over piece 57 |
| `pla/practice/0` | Sta | day | 1 | 0 | 54 | 2-16 / 0-19 / 1-19 | start | 4 | 40, 1 balloon/zeppelin | 4 |  |
| `pla/practice/1` | Des | day | 1 | 0 | 52 | 2-18 / 3-8 / 0-16 | start | 4 | 52 | 2 |  |
| `pla/practice/2` | Ral | day | 1 | 1:48.63 (444989) | 86 | 1-16 / 0-6 / 0-19 | start | 8 | 68 (54 pillared) | 2 |  |
| `pla/easy/0` | Sta | day | 1 | 0 | 125 | 1-18 / 4-17 / 0-19 | start | 7 | 125 | 2 |  |
| `pla/easy/1` | Des | day | 1 | 0 | 71 | 1-16 / 6-15 / 2-19 | start | 5 | 71 | 2 |  |
| `pla/easy/2` | Ral | day | 1 | 0 | 77 | 7-19 / 0-7 / 1-16 | start | 5 | 77 (42 pillared) | 2 | 3 cells claimed twice; 8 pillar cells over piece 57 |
| `pla/medium/0` | Sta | day | 1 | 1:24.30 (345300) | 87 | 0-18 / 2-13 / 0-19 | start | 6 | 87 | 2 |  |
| `pla/medium/1` | Des | day | 1 | 0 | 99 | 3-19 / 0-11 / 0-19 | start | 9 | 96 | 4 |  |
| `pla/medium/2` | Ral | rise | 1 | 0 | 101 | 0-18 / 0-6 / 5-19 | start | 7 | 91 (81 pillared) | 3 | 8 pillar cells over piece 57 |
| `pla/hard/0` | Sta | day | 1 | 0 | 116 | 3-19 / 3-18 / 0-19 | start | 7 | 116 | 4 |  |
| `pla/hard/1` | Des | day | 1 | 0 | 126 | 1-18 / 2-14 / 1-19 | start | 11 | 126 | 2 |  |
| `pla/hard/2` | Ral | rise | 1 | 2:01.48 (497623) | 92 | 1-16 / 0-6 / 2-18 | start | 6 | 92 (45 pillared) | 2 |  |
| `pla/extreme/0` | Sta | day | 1 | 0 | 115 | 1-19 / 1-17 / 3-19 | start | 9 | 115 | 3 |  |
| `pla/extreme/1` | Des | day | 1 | 0 | 88 | 8-12 / 1-6 / 1-18 | start | 8 | 88 | 2 |  |
| `pla/extreme/2` | Ral | rise | 1 | 0 | 97 | 0-19 / 0-5 / 4-19 | start | 6 | 81 (53 pillared) | 3 |  |
| `puz/practice/0` | Sta | rise | 1 | (none) | 2 | 8-12 / 0-1 / 8-15 | start | 0 | 0 | 0 | no `AuthorTime` row |
| `puz/practice/1` | Des | day | 1 | (none) | 4 | 10-10 / 8-9 / 3-16 | start | 0 | 4 | 0 | no `AuthorTime` row |
| `puz/practice/2` | Ral | rise | 1 | 0 | 31 | 2-18 / 0-4 / 2-18 | start | 1 | 3 (3 pillared) | 1 |  |
| `puz/easy/0` | Sta | day | 1 | (none) | 6 | 1-17 / 0-1 / 2-18 | start | 4 | 0 | 0 | no `AuthorTime` row |
| `puz/easy/1` | Des | day | 1 | 0 | 10 | 4-14 / 0-5 / 1-18 | start | 4 | 2 | 1 |  |
| `puz/easy/2` | Ral | day | 1 | 0 | 47 | 7-13 / 0-7 / 3-15 | start | 2 | 45 (45 pillared) | 2 |  |
| `puz/medium/0` | Sta | day | 1 | 0 | 10 | 1-18 / 2-7 / 2-17 | start | 3 | 10 | 0 |  |
| `puz/medium/1` | Des | day | 1 | 0 | 14 | 5-14 / 0-5 / 3-16 | start | 4 | 0 | 0 |  |
| `puz/medium/2` | Ral | day | 1 | (none) | 36 | 2-18 / 0-3 / 2-16 | start | 6 | 0 | 0 | no `AuthorTime` row |
| `puz/hard/0` | Sta | day | 1 | 0 | 28 | 5-15 / 1-3 / 4-14 | start | 6 | 28 | 0 |  |
| `puz/hard/1` | Des | day | 1 | (none) | 19 | 5-15 / 0-5 / 3-17 | start | 5 | 16 | 0 | no `AuthorTime` row |
| `puz/hard/2` | Ral | day | 1 | 0 | 8 | 8-12 / 0-15 / 8-16 | start | 6 | 8 (8 pillared) | 0 |  |
| `puz/extreme/0` | Sta | day | 1 | 0 | 9 | 2-17 / 3-11 / 3-17 | start | 5 | 9 | 0 |  |
| `puz/extreme/1` | Des | day | 1 | 0 | 10 | 5-13 / 0-9 / 5-13 | start | 8 | 7 | 0 |  |
| `puz/extreme/2` | Ral | day | 1 | (none) | 12 | 0-18 / 0-3 / 3-16 | start | 10 | 12 (12 pillared) | 0 | no `AuthorTime` row |
| `tracks/prebuild0` | Sta | day | 1 | (none) | 11 | 8-12 / 0-1 / 6-12 | start | 1 | 0 | 1 | no `AuthorTime` row |
| `tracks/prebuild1` | Des | day | 1 | (none) | 11 | 8-12 / 0-1 / 6-12 | start | 1 | 0 | 1 | no `AuthorTime` row |
| `tracks/prebuild2` | Ral | day | 1 | (none) | 11 | 8-12 / 0-1 / 6-12 | start | 1 | 0 | 1 | no `AuthorTime` row |

Not races: the 15 `-Layout` chunks (no `Track` table, §1.4). The 15 puzzles are partial tracks (§1.4); the three
prebuilds are the same 11-piece starter loop in each environment. Platform and puzzle times in the table are the files'
`AuthorTime` values, which no medal uses (§2.5).

## 7. Open questions

1. **Ground plane texture coordinates** (§4.4). The 0x900000 texture coordinate exceeds the 1.11.4 range and wraps to
   −1792 texels in the packing macro. Recommended: reproduce the wrapped value (14 mirrored repeats per quad); confirm in
   melonDS (L3) that the grass tiles at that density.
2. **Ground plane height and the near clip.** The plane drops with camera height (§4.4). A free viewer camera should
   apply the same formula from its own eye height. Recommended default: yes, as the game.
3. **Default chase camera kind.** Settled: `Profile::reset` sets `cameras[0..2]` = 0 (`src/io/profile.cpp:51-53`),
   which `RaceTrack::RaceTrack` maps to kind 1 (`Chase1Camera`) (§5.5).
4. **Track objects** (§4.7). Whether anything calls the registered track-object handlers (camera triggers, sound
   sources, challenge finish boxes) is not decompiled. Recommended: none for built-in tracks (no `Track` row or other file
   names them); revisit if the lookup is found.
5. **Material edits of cached models.** `setupMaterials` uses the colour slots when a model is first loaded; models kept
   loaded from an earlier screen or race (the texture batch is kept, `trackSceneLoad`, `:281`) keep the colours of that
   moment. Recommended: the viewer applies the selected (environment, time of day) preset to every model.
6. **Start point drop** (§5.3). The exact start height needs the collision ray against the start piece's `.hzc`.
   Recommended: offer S unchanged by default and the collision drop once M3's `.hzc` reader is wired in.
7. **Balloon variant** in modes other than 1 and 8 stays 0; Quick Race (mode 3) therefore always shows the plain
   balloon/zeppelin. Recommended default for the viewer: 0, with a selector.
8. **Sine table.** Pinned: `FX_SinCosTable_` is ARM9 data at `0x020D438C` (`dsd-config/arm9/symbols.txt`), 4096 ×
   (s16 sin, s16 cos) = 16 384 bytes. **(ROM)** The ARM9 binary is stored uncompressed: header ARM9 ROM offset
   `0x4000`, RAM address `0x02000000`, entry `0x02000800`, and the SDK module parameters at ARM9 offset `0xBA0` have
   `compressed_static_end` = 0 (the decompilation's `extract/arm9/arm9.yaml` also says `compressed: false`); so the
   table is at ROM offset `0x4000 + (0x020D438C − 0x02000000)` = `0xD838C`. Every entry k equals
   round(4096 · sin(2πk/4096)) and round(4096 · cos(2πk/4096)) exactly. Recommended: the tool generates the table with
   that formula and a corpus test compares all 4096 pairs with the ROM at that offset (refusing other ROMs, as
   [track-pieces.md](track-pieces.md) §3 does); the four quarter-turn pairs of §3.2 are the ones a track view uses.
