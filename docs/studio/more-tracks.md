# Driving on every track

R3.1: first the 90 races, then platform tracks, puzzles and the tracks somebody built. This is what the game does there, what we do, and what is proven. `file:line` is the decompilation, except where a file of this repository is named.

**In short**

| | Can be driven | Rated by | Medal ghosts | Not possible |
|---|---|---|---|---|
| **Platform** (15) | yes, to the end | retries: fewer is better | none in the game | |
| **Own tracks** from a save | every track with a start, finished or not | the goals the author stored: time, or retries | none in the game | tracks without a start |
| **Puzzles** (15) | yes, **as they are given** | time, by the game's own goals | none in the game | placing blocks: that is the track builder's (M21) |

The car, the collisions, checkpoints, X and Y are the same code on all of them ([physics.md](../formats/physics.md) 8.4). What differs is what counts, what the display shows, and what a person has to be told.

## 1. Platform

**In the game** (`PlatformRace`, `src/race/platform_race.cpp`; race mode 8):

- **The drive is a race:** countdown, checkpoints, one lap, finish, the same run-out of 100 frames. The clock runs, too, and is not shown.
- **What counts is the retries:** how often **X** put the car back to a checkpoint (`respawnCount`, `src/race/update_race.cpp:118-160`).
  - X before the first checkpoint is a restart, and Y is one: both set the count to **0**.
  - In the Stadium X at a ring that is the **only** checkpoint so far is a restart as well, count 0. With two or more passed, rings among them, X is a retry like any other: the car goes back to the last checkpoint that is no ring (or to the start), the count goes up and the clock runs on. No platform track has its ring first.
  - So a "try" is not a fall. **Falling does nothing:** below every track lies the ground, nobody is put back, and whoever finds the way back up may drive on without a retry. The game never presses X for anybody.
- **Medals** (`getPlatformMedal`, `src/menus/race_result_screens.cpp:620-634`): *as few as* the goal is enough; with times it has to be *less*. There is no author medal. Gold is always **0** retries:

  | | Practice | Easy | Medium | Hard | Extreme |
  |---|---|---|---|---|---|
  | Silver / bronze | 6 / 10 | 5 / 9 | 4 / 8 | 3 / 7 | 2 / 6 |

- **The best** is the fewest retries (`recordPlatformRetries`, `src/io/profile_progress.cpp:388`). The time is neither shown nor kept. It is stored in 8 bits, so a drive with 256 retries is kept as 0; the medal of that drive is still worked out from 256.
- **The display:** the lower screen has *Retries*, *Target* and *Best* in place of the clock (`RetriesPanel`, `src/hud/retries_panel.cpp`). The number blinks at the finish like the time of a race; if it is a new best, *Best* takes it and blinks as well (`raceHudUpdateBest`). At checkpoints there is **no** split. The countdown and speed are as in a race.
- **No medal ghosts, and no ghost at all** beside the car: only the replay after the finish. A recording has the same format; it holds the time, and nobody can see the retries in it but by its jumps.

**With us**

- Everything around a race works: *Drive*, keeping, watching, comparing, the editor, the lab, sound, video. There is only nobody in the list of ghosts at first.
- **The display shows the retries where the clock would be,** in the game's digits, and blinks them at the finish. Nothing says "exact" about its place: the game has it on its lower screen.
- **The card at the finish** says the medal, then *2 retries*, and the time below it, smaller, since it is ours to say. What was missing: *2 retries fewer is gold*. In the race display, too, it is **Retries 2** and not a bare number.
- **What is better:** fewer retries; of the same number the faster drive. **The game itself counts only the retries**: for it two drives with as many are alike. The second half is our own rule, for whoever drives with 0 for the tenth time. Of two that are the same in both the earlier one stays the best. A ghost whose retries nobody knows is never the best, and comes behind all others. It decides what *the fastest drive* is that is held, and has to be asked wherever drives are sorted.
- **Retries of a ghost** are in our part of its file (offset 44, kind 1: that is what the field was made for). While it is watched they go up where X was pressed, by its buttons, in the picture in which the car jumps back; the display, the line under the timeline and a video have them from the same place. A ghost without our part shows its time only.
- **The library** has them in its list, too, and rates by them. A version from before does not know them and drops them whenever it writes the list; then the files are read once more for them, that of a ghost in the recycle bin as well, and the list gets them back.
- **Programs** get them, too: `retries` in `ghosts.list` and in the table, also for tracks that are not open, and the filter `retries_at_most`.
- A ghost that is driven on a platform track is kept as **kind 1**. No new meaning in the file.

## 2. Own tracks

**In the game** a saved track is raced by the same states, as a race or as platform, whatever its header says ([custom-tracks.md](../formats/custom-tracks.md) 2.1).

- **What the game refuses to drive:** nothing, once it is in a race. It is kept away from unfinished tracks by its **lists**: they leave out what has no author's result (`isValidated`). The check for start, finish and checkpoints belongs to the editor alone. A race on a track without a start loads and can never be finished.
- **Goals** are the author's: his time + 2, + 5, + 10 s, or his retries + 1, + 2, + 3, unless he changed them. They are stored, and we never work them out again.
- **No ghosts:** the save has none for own tracks.

**With us**

| The track | What a person gets |
|---|---|
| Whole, with an author's result | everything, with its own goals |
| Whole, without a result | everything. *It hasn't been driven to the finish since it was last changed*, and that no goals are set |
| No finish | *Drive*, and before it: *This track has no finish: you can drive, but not arrive.* Such a drive can be kept |
| 0 laps on a multilap track | the same: *This track is set to 0 laps: you can drive, but not arrive.* |
| More than one start | *This track has more than one start. You begin at the one that comes first in the save.* As in the game |
| No start | *This track has no start, so there is nowhere to put the car.* No *Drive* |
| More than 64 finish lines and checkpoints | *This track has 66 checkpoints and finish lines. With more than 64 it can't be driven here.* 64 is our own limit |
| A block without a shape | *More than nine blocks of one kind stand close together on this track. The game itself fails there, so it can't be driven here.* ([custom-tracks.md](../formats/custom-tracks.md) 5.1). No track is known that has one |
| A damaged slot | says so |

- **0 laps on a multilap track** are counted down from 0, so the race never ends. So it is here, too: on 26 tracks with laps, set to 0, both sides count 108 laps in 818 913 updates and never finish (`a_track_with_0_laps_never_ends`).
- **The start is exact.** An own track has no ghost menu before the race (`RaceModeRace::enter`, `src/overlay2/ov002_race_mode_race.cpp:73`), so nothing beside the start can be switched on by it (4).
- **Which track is it?** A slot is no name: slot 3 of another save is another track, and the same track can lie in two slots. So a ghost on an own track belongs to the **layout**: `TrackLayout::fingerprint()`, which our part of a ghost's file has already. Another number of laps, or one block turned, is another track.
  - In the session the race is known as `own/race/stadium/<fingerprint>` (`Track::identity`, `CustomSource::Layout`). Race and platform are two, since they are rated otherwise.
  - **After a restart** the library knows by the fingerprint where a stored drive belongs: it goes through the tracks of all open saves (`know_own_tracks`, `library/on_track.rs`). It is there again when the track is opened, from whichever save and slot, and *Watch it* opens the track.
  - Is no open save the one that has it, the library says: *It was driven on a track that somebody has built. Open the save which has that track to watch it.* It does not say *another version of this track*: from a save nobody can tell what a slot had before. The track builder can (its document, 5.4).
  - **A track that is laid out exactly like one of the game's** has the same fingerprint. A drive stays on the one it was driven on (`on` in the library's list); a file from elsewhere is taken to be of the game's.
  - The list of the library and a ghost's file have the fingerprint, and never what the track or its author is called.
- **Any layout can be driven, wherever it comes from:** `Race::of` for the session, `TracksView::drive_on` in the app, `Headless::open_own` without a window. They take a placed track, or one as a save has it, and never ask where it is from.
- **A ghost does not take the track with it** unless somebody ticks that: the track is the author's, and may have his name. Without it the file can only be tried where the track is.
- A ghost that has no part of ours cannot be matched to an own track by anybody. The person says which one it is, as for the 90 races.

## 3. Puzzles

**In the game** (`TrackEditor` with `isPuzzle`, `PuzzleTestDrive`; race mode 7):

- **How they are defined:** `puz/<difficulty>/<n>` has the given blocks, 2 to 47 of them, which cannot be moved or covered. `puz/<difficulty>/<n>-Layout` has the palette with a **stock**: how many of each block there are. Placing takes one, removing gives it back.
- **What counts as solved:** crossing the finish line after all checkpoints, in the test drive. **Nothing looks at the blocks.** Nobody has to use them all, or any.
- **Goals are times** (`PuzzleProgression`); the time has to be less. One lap always. The editor opens first; touching the flag starts the countdown at once. After the finish 100 updates follow instead of 99, then the results, without a replay.
- **The game never stores a solution.** In a puzzle the editor has no buttons for saving, loading and clearing (`editorUiBuild`, `src/overlay2/ov002_editor_ui.cpp:818`), and the save has only the best time, the medal and the number of finishes ([save.md](../formats/save.md)). **So there is no solution that somebody made in the game and saved,** and none can be read from a save.
- The drive can be started with nothing placed. The given blocks then stand there, and below them is grass or sand, which a car can cross.

**With us**

- **At once:** a puzzle can be driven **as it is given**, with the game's own rules and goals: *Without blocks of your own: they come with the track builder. Some puzzles can be finished over the grass all the same.* That is the game's own behaviour, no invention: **at least 7 of the 15** can be, each driven to the finish in the game's own code (4).
- **A way for today:** who has built a solution as a track of their own in the game's free editor can drive it as that. It is then an own track, with that one's goals, and is not called a solved puzzle.
- **Waits for M21:** placing blocks from the stock, keeping a solution, and with it a ghost on a solved puzzle. The physics is ready for that: the editor hands its blocks over in the same way.
- **One difference to know:** a test drive works on the editor's grid, a race on its own. On two arrangements of Rally pieces 45 and 57 they can differ ([custom-tracks.md](../formats/custom-tracks.md) 2.3). On the 15 puzzles as given they are the same.

## 4. What is proven

**Before this milestone:** all 123 tables, 160 made-up layouts of their pieces, and all four sets of rules, in the host build of the game's code ([oracle.md](../oracle.md), M10). In the emulator: the 90 races only.

**What none of the 123 tables has** (`tmds-oracle/tests/blocks_vs_game.rs`). The editor offers 314 blocks. On the ground and raised most of them are two shapes, 469 in all:

| | Blocks | Shapes | Shapes in no track | Blocks in no track at all |
|---|---|---|---|---|
| Stadium | 124 | 186 | 25 | 7: among them the speed traps to one side, a boost, two platform checkpoints, a ring |
| Desert | 104 | 173 | 39 | 13: among them four boosts on slopes, crossings with holes, signs |
| Rally | 86 | 110 | 7 | 4: among them a finish on the high road |

- **All 71 shapes are now driven on both sides**, turned each way, with a car thrown at them from everywhere: 17 040 moments, 2 213 358 updates, no difference.
- **Odd tracks, too:** 240 layouts of any blocks anywhere, in each other, without a finish (72), without a checkpoint (62), with several starts and laps: 1 347 988 updates, no difference from the defined start on.
- **Every block of the editor:** `every_block_agrees` drives all 469 shapes turned each way, 1876, and fails if one of them was not touched by a wheel and by a corner of the body: 2 928 939 updates, no difference. So **every block's collision is proven** against the game's code, not only those of the races.
- **No difference at the start either.** Until 2026-12-24 this page had one: on 10 of the 240 odd tracks the car stood a few raw units elsewhere. That was our own test, which had led own tracks through the game's ghost menu. The game leads them past it, straight into the race. Without the menu all 240 begin alike, and the 13 recordings of such tracks say the same.
- **The 24 blocks in one go:** `blocks_in_no_track_are_driven_over_in_one_go` drives over every one of them, on three tracks of ours and with one file of buttons each (`drives/own-*.txt`): 19 201 updates, no difference. The same files are for the emulator.
- **Two of 15 odd tracks make the real game hang** while it loads them: [custom-tracks.md](../formats/custom-tracks.md) 5.1.

**Platform to the end.** There are no medal ghosts to follow there, so `tmds-sim/examples/find_drive.rs` looks for a way by trying. The drives it found are only buttons, ours, and lie in `tmds-oracle/tests/drives`. `platform_tracks_agree_to_the_finish` drives them on both sides, with X where they have it, and compares every number of every update, the retries among them.

| | A (practice) | B | C | D | E (extreme) |
|---|---|---|---|---|---|
| **Stadium** | 88.0 s, 2 retries | 381.9 s, 3 | 262.4 s, 1 | 250.3 s, 4 | 313.8 s, 4 |
| **Desert** | 125.5 s, **0** | 175.1 s, 3 | 228.1 s, 1 | 223.7 s, 2 | 200.9 s, 6 |
| **Rally** | 343.8 s, 4 | 208.1 s, 2 | 269.5 s, 5 | 231.3 s, 3 | 288.4 s, 3 |

**All 15 to the finish, 220 514 updates, no difference**, and each is good for bronze at least. **The real game in an emulator drives them the same**, all 15 in every one of 220 514 recorded steps, with the same number of retries, laps and checkpoints in its memory in each (2026-12-24). Beside them are a drive with Y after two retries (`pla-practice-0-y`) and one with X at the first ring (`sta-medium-1-ring`, a race), both recorded as well. They are no good drives: a search finds a way, not a line.

**Puzzles as given:** the same search, four minutes for each, found a way for seven: A1 (24.9 s), A2, B1, B3, C2, C3 and D3. `puzzles_as_given_agree_to_the_finish` drives them with the puzzle's own rules in the game's code: 39 528 updates, no difference; and the real game in an emulator drives all seven the same, 39 294 recorded steps. Those are 234 fewer: six of the recordings stop 60 steps after the finish, so the last 39 of the run-out's 99, in which the car only rolls on, are proven by the host build only. That of A1 goes to the end. For the other eight it found none; that does not prove that there is none. None of the seven is fast enough for a medal: B1 takes 47.2 s, and bronze is under 17 s.

**Own tracks in the emulator** (2026-12-24): 14 recordings, one of a track that was built in the game's editor and driven to the finish, 13 of odd ones; 17 379 steps, no difference.

**Still only the host build, no real game in an emulator:** the 24 blocks below, a track without a finish, one with 0 laps, and puzzles with blocks placed. The recordings that were asked for:

| | What | Why |
|---|---|---|
| 1, **done** | Each platform track to the finish, with the 15 files `tmds-oracle/tests/drives/pla-*.txt`: same form as `tools/emulator-trace/cases`, from update 0 of the countdown on, buttons for each update. If time is short: `pla-practice-0` (2 retries), `pla-practice-1` (none) and `pla-extreme-1` (6) | the acceptance of this milestone; 14 of them have retries |
| 2, **done** | One of them with X at the first ring of a Stadium track, one with Y after two retries | the count goes back to 0 |
| 3, **done** | The lower screen at the finish of a platform track, in pictures, 60 steps before to 200 after | how the number blinks |
| 4, **save made** | `new-blocks.sav`: three tracks of ours, one per environment, on which the 24 blocks stand that no track has; driven over each with `drives/own-stadium.txt`, `own-desert.txt`, `own-rally.txt` | blocks nobody has seen in the real game's physics |
| 5, **save made** | `no-end.sav`: one own track without a finish, and one with 0 laps, four times around | whether the race loads as the code says, and never ends |
| 7, **save made** | `loads.sav`: the two tracks that hang the game, with ever fewer blocks: which of them load? | where the limit is (custom-tracks.md 5.1) |
| 6, **done**, with the other six | `puz/practice/0` (`puz-practice-0.txt`) over the grass to the finish, nothing placed | the puzzle's rules: one more update, and that nothing has to be placed |

The saves are made up and lie beside the recordings, outside the repository, with a text that says what to do.

## 5. What a person sees

| | Platform | Own | Puzzle as given |
|---|---|---|---|
| **Drive** | beside Play, as on a race | the same; what is missing is said before | the same, with the sentence of 3 |
| Display | retries, speed | as its kind | clock, speed; the game has no split there |
| Finish | medal, retries, then the time | by its goals | medal by time |
| *Best* | fewest retries, then time | as its kind | time |
| Ghosts | one's own, and imported ones | by layout | those driven on the puzzle as given |
| Editor, lab, sound, video | as on a race | the same | the same |
| List of tracks, `tracks.list` | `can_drive` | the same | the same |

- **Nothing to watch at first.** On these tracks the bar has *Drive* and no timeline to play until there is a ghost. *Nobody has driven here yet. Drive this track yourself, or add a ghost.*
- **Honest labels:** *exact* for the physics on all of them, since it is the same proven code; the display is *partly ours*, as on a race.
- **Commands:** none is new. `tracks.open` opens these tracks. `drive.get` already has `respawns`, which is the number of retries; new beside it is `counts_respawns`: the track is rated by them. `last` and `fastest` have `respawns` there, too, and `fastest` is then the best one. `tracks.get` has in `medals` how many respawns are still enough.

## 6. In steps

1. **Platform** (*built*): goals and grades by retries, `Race` without medals, display, card, what is held; the search and its drives; tests.
2. **Own tracks** (*built*): ghosts by layout; the sentences of 2; 0 laps; the save files for the emulator.
   - **From the track builder** the library needs two things once its tracks lie there as files: the identity of each (`TrackSource::custom` with `CustomSource::Layout` and the fingerprint it works out already), beside those of the saves in `Links::own`; and that `TracksView::open_layout` opens a built track, too, if no save has the layout. Then *Watch it*, the list and a restart work for built tracks as they do for saves. An older layout of a built track is in its file (`before`, `times`): the builder can say *Driven on another version of this track*.
3. **Puzzles as given:** goals by time, the sentence, one lap.

**Where:** goals and what is better in `tmds-session/src/score.rs`, a file of its own; the others only ask it.

**Decided by the owner** (2026-12-24):

1. Of the same number of retries the faster drive is better. The game only counts retries.
2. Tracks without a finish can be driven, and it says so before.
3. Puzzles as given now, clearly labelled: *The game lets you build the missing blocks first. That comes with the track builder.*
