# Driving on every track

R3.1: first the 90 races, then platform tracks, puzzles and the tracks somebody built. This is what the game does there, what we do, and what is proven. `file:line` is the decompilation, except where a file of this repository is named.

**In short**

| | Can be driven | Rated by | Medal ghosts | Not possible |
|---|---|---|---|---|
| **Platform** (15) | yes, to the end | retries: fewer is better | none in the game | |
| **Own tracks** from a save | every track with a start, finished or not | the goals the author stored: time, or retries | none in the game | tracks without a start |
| **Puzzles** (15) | yes, **as they are given** | time, by the game's own goals | none in the game | placing the missing blocks: that is the track builder's (M21), and all it needs is in 3 |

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
- **Programs** get them, too: `retries` in `ghosts.list` and in the table, also for tracks that are not open, and the filter `retries_at_most`; and `retries` in `runs.get` and `runs.try`, whose `best` rates variants as the app rates drives.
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
| A multilap start and a finish | *Here a lap ends at the start and at the finish, whichever you cross.* As in the game (`RaceState::onFinishLine` does not ask which line it was) |
| No start | *This track has no start, so there is nowhere to put the car.* No *Drive* |
| More than 64 finish lines and checkpoints | *This track has 66 checkpoints and finish lines. With more than 64 it can't be driven here.* 64 is our own limit |
| A block without a shape | *More than nine blocks of one kind stand close together on this track. The game itself fails there, so it can't be driven here.* ([custom-tracks.md](../formats/custom-tracks.md) 5.1). No track is known that has one |
| A damaged slot | says so |

- **0 laps on a multilap track** are counted down from 0, so the race never ends. So it is here, too: on 26 tracks with laps, set to 0, both sides count 108 laps in 818 913 updates and never finish (`a_track_with_0_laps_never_ends`).
- **The start is exact.** An own track has no ghost menu before the race (`RaceModeRace::enter`, `src/overlay2/ov002_race_mode_race.cpp:73`), so nothing beside the start can be switched on by it (4).
- **Which track is it?** A slot is no name: slot 3 of another save is another track, and the same track can lie in two slots. So a ghost on an own track belongs to the **layout**: `TrackLayout::fingerprint()`, which our part of a ghost's file has already. Another number of laps, one block turned, or the same blocks in another order is another track: the order decides which start counts and how the checkpoints are numbered. The details say so.
  - In the session the race is known as `own/race/stadium/<fingerprint>` (`Track::identity`, `CustomSource::Layout`). Race and platform are two, since they are rated otherwise.
  - **After a restart** the library knows by the fingerprint where a stored drive belongs: it goes through the tracks of all open saves (`know_own_tracks`, `library/on_track.rs`). It is there again when the track is opened, from whichever save and slot, and *Watch it* opens the track.
  - Is no open save the one that has it, the library says: *It was driven on a track that somebody has built. Open the save which has that track to watch it.* It does not say *another version of this track*: from a save nobody can tell what a slot had before. The track builder can (its document, 5.4).
  - **Two tracks with one layout** have one fingerprint: somebody's track that is laid out exactly like one of the game's, or a race and a platform track. A drive stays on the one it was driven on (`on` in the library's list). If that one can't be opened now, the drive is on none, and never counts as one of the other's. A file from elsewhere, which has no `on`, is taken to be of the game's, and else of the one that is rated like it.
  - The list of the library and a ghost's file have the fingerprint, and never what the track or its author is called.
- **Any layout can be driven, wherever it comes from:** `Race::of` for the session, `TracksView::drive_on` in the app, `Headless::open_own` without a window. They take a placed track, or one as a save has it, and never ask where it is from.
- **A ghost does not take the track with it** unless somebody ticks that: the track is the author's, and may have his name. Without it the file can only be tried where the track is.
- A ghost that has no part of ours cannot be matched to an own track by anybody. The person says which one it is, as for the 90 races.

## 3. Puzzles

**In the game** (`TrackEditor` with `isPuzzle`, `PuzzleTestDrive`; race mode 7) a puzzle is the track editor with some blocks that stand there already and a few to build with. Then the player
drives. `editor` below is `src/editor/track_editor.cpp`, `grid` and `ui` are `src/overlay2/ov002_editor_grid.cpp` and `ov002_editor_ui.cpp`.

### 3.1 With us: as they are given

- **A puzzle can be driven as it is given,** with the game's own rules and goals. Before the drive, in a line that stays: *This is the puzzle as it is given. Without the missing blocks you may not get to the finish.*
  That is the game's own behaviour, no invention: there the drive can be started with nothing placed, and below the given blocks is grass or sand, which a car can cross. **At least 7 of the 15 can be
  finished so** (3.2, 4).
- **Medals** by the game's goals: the time has to be **less**. **The display** has the clock and no times at the checkpoints, as in the game (`raceHudOnCheckpoint`); the line under the timeline has them. The game's lower screen also has *Best* and, as the target, gold (`src/overlay2/ov002_race_hud.cpp:1038`). We leave
  both out of the picture, as on a race: goals and best drive are in the app's own panels.
- **At the finish** the game notes it one update later than in a race, and 100 updates follow instead of 99. **The engine and all other sounds of the car fade away** in 32 updates (`carAudioFadeOut`, `src/race/puzzle_test_drive.cpp:130`), which no race does; here too, at the wheel, for whoever watches, and in a film. Then it goes to white and to the results. No replay runs behind them, as one does after a race;
  *View replay* is a button there. Here the card comes, as after every drive, and *Watch it* is on it.
- **What is kept** is a ghost like others: kind 2 in our part of its file, by the puzzle's fingerprint in the library, there again the next time.
- **A solution that somebody has built as a track of their own** in the game's free editor can be driven as that. It is then an own track with that one's goals, and no solved puzzle.
- **The game never stores a solution.** In a puzzle its editor has no buttons for saving and loading (`ui:818`), and the save has only the best time, the medal and the number of finishes
  ([save.md](../formats/save.md)). So none can be read from a save.

### 3.2 What each of the 15 gives

All of it is read from the person's own game, and nothing of it lies in this repository but these counts. **For the blocks themselves:** `TrackLibrary::load` with `puz/easy/0` gives those that stand there, with their
cells and the goals (`Track::medals`), and `TrackLibrary::puzzle_stock` those to build with, each with its number and its slot, in the order of the game's bar (`editorUiReadFolder`, `ui:1158`). To look at them: `tmds tracks show GAME puz/easy/0`, with `--json`
for programs, or `tracks.get`, where they are `to_build_with`.

| | | Stand there | Checkpoints | To build with: kinds, blocks | Finished as given |
|---|---|---|---|---|---|
| **A1** | Stadium | 2 | 0 | 2, 16 | 24.9 s |
| **A2** | Desert | 4 | 0 | 4, 6 | yes |
| **A3** | Rally | 31 | 1 | 3, 14 | |
| **B1** | Stadium | 6 | 4 | 4, 15 | 47.2 s |
| **B2** | Desert | 10 | 4 | 3, 28 | |
| **B3** | Rally | 47 | 2 | 3, 22 | yes |
| **C1** | Stadium | 10 | 3 | 4, 36 | |
| **C2** | Desert | 14 | 4 | 5, 76 | yes |
| **C3** | Rally | 36 | 6 | 4, 76 | yes |
| **D1** | Stadium | 28 | 6 | 3, 23 | |
| **D2** | Desert | 19 | 5 | 4, 78 | |
| **D3** | Rally | 8 | 6 | 3, 76 | yes |
| **E1** | Stadium | 9 | 5 | 5, 76 | |
| **E2** | Desert | 10 | 8 | 3, 104 | |
| **E3** | Rally | 12 | 10 | 6, 21 | |

- **The start and the finish always stand there already,** one of each, and every checkpoint. No multilap block; one lap.
- **No block is in the stock twice**, so one number for each id is enough. No file has a stock over 104, or a track over 114 blocks with all of them placed: the limit of 126 is never met.
- **The table is held to the game's files** by a test (`the_puzzles_are_as_the_document_says`), and so is what stands here below it.
- As given none is fast enough for a medal in the drives we have. An empty field means that a search of four minutes found no way, not that there is none.

### 3.3 Where one may build

| Rule | Where |
|---|---|
| Anywhere in the grid of 20 x 20 x 20 where the whole footprint fits, as in the free editor, with its rules about height | `editorGridFits`, `grid:583` |
| **Not on a given block:** neither in a cell of it nor in one of its pillars. For a new block with pillars the whole column below it counts as well. Then nothing is placed. This goes before the exception for 45 over 57 (`grid:632`), so not even a raised 45 may stand over a given 57; no puzzle has one | `editorGridOverlapsFixed`, `grid:653`; `placeNewPiece`, `editor:1357`; `commitMove`, `editor:1718` |
| What lies under a new block and is one's own is taken away and goes back into the stock, in the same step of undo | `editor:1373-1386` |
| A given block cannot be picked, moved, turned or deleted | `editor:987-999`, `:1140` |
| Placing takes one from the stock, taking away gives it back, undo and redo as well. Moving and turning cost nothing. At 0 the block cannot be chosen any more | `ui:525`, `:1088`, `:1113` |
| **One button clears everything** (13), after a question: one's own blocks go and are in the stock again, the given ones stay. Undo and redo are empty then | `ui:826`, `:393`; `editor:549`; `editorGridClear`, `grid:478-508` |
| No cost and no second meter, and nothing has to be bought: the locks of the shop do not count here. Only the 126 blocks | `editorGridIsFull`, `grid:691`; `ui:535` |
| No drawing of roads, no loading, no saving, no track settings: those buttons are not made | `ui:788`, `:818` |
| Undo keeps 34 entries, as in the free editor. Placing a block takes one, and one more for each block that goes for it; moving takes two. So of 34 moves only the last 17 can be taken back | `editorGridPushUndo`, `grid:710` |

### 3.4 What counts as solved

- **Crossing the finish line after all checkpoints, in the drive.** Nothing else is looked at: not whether the blocks connect, not whether all of them were used, or any. Then the time decides about the medal.
- The flag begins the drive at once. The check that a free track has to pass (start, finish, checkpoints) is not made; it would always pass.
- The result has *Next puzzle*, *Modify puzzle*, which leads back to the blocks as they stand, *Change track* and *View replay* (`PuzzleResultScreen`, `src/menus/race_result_screens.cpp:958`).

### 3.5 Solving them in the builder: the plan

**Built** (2026-12-24): the functions 1 to 9, the names, the file and the commands; the window, and the solutions in the library (3.10). The builder's drive on a solution is stored in the library ([hunting.md](hunting.md) 3.2). **Not yet:** sharing a solution. Names such as `Layout`, `Block`, `Rules`, `BlockKit` and `Record` are its own, and *4.6* and the like are the sections of its document, `track-builder.md`.

**What a person does.** Beside a puzzle stands *Build the missing blocks*, and *Go on building* once there is something. The given blocks are there and cannot be picked. The bar has the puzzle's blocks and how many of each are left. *Drive* starts at the start block. At the finish the
card has the time, the medal, *Back to building* and *Next puzzle*.

- **What is built there is called a solution** here, finished or not. It is a track of the builder with three things of its own: which puzzle it is for, its rules, its goals.
- **Our button for a copy stays something else:** a free one, with every block, a race's rules and goals of one's own. Elsewhere it is *Build on this track*, and beside a puzzle it says so: *Copy as a track of your own* (**built**).
- **What one hears while building** is the race's music of the environment, and none of the builder's sounds: by the game's code a puzzle is not the track editor there ([sound.md](../formats/sound.md) 2, 5.7). **With us the builder sounds as always,** and the card beside *Sound* says that this is our addition.
- **What is left is never stored, but counted:** the stock less one's own blocks on the field. The game keeps a number and changes it at every step (`ui:1088`, `:1113`). Counted, it is right after any undo, going back and opening, and nobody can write a wrong one into a file.

**Functions.** All nine are **built**: `tmds-core/src/build/puzzle.rs`, `tracks/source.rs`, and `tmds-session/src/build/solve.rs`.

| | Function | For |
|---|---|---|
| **1** | `TrackLibrary::puzzle(vfs, puzzle) -> Puzzle`: `source`, `environment`, `time_of_day`, `given: Vec<Block>`, `stock: Vec<Stock>`, `medals` | everything of 3.2 in one, read once. `puzzle_stock` stays under it |
| **2** | `Puzzle::left(&Rules, &Layout) -> Result<Vec<Stock>, NotThis>`: `Given` (one is missing, moved or not in its place), `NotInStock`, `TooMany`; and what the game's editor never makes, so only a file from elsewhere can have it: `OnGiven`, `InEachOther`, `CannotStand`, another `Environment` | **the only place that says whether a layout is a solution.** For the bar, before a drive, after a file was read, and for whoever builds by command |
| **3** | `Puzzle::is_given(place) -> bool` | the hand, moving and deleting. The given blocks come first and never go, so theirs are always the first places |
| **4** | `TrackLibrary::solution(vfs, &Puzzle, &Layout, options) -> Track` | the track to drive on: its blocks placed, its `source` as in 3.7, the puzzle's `medals`. Rules, goals, display and sound then follow by themselves, since they ask for the kind |
| **5** | `CustomSource::Solution`, `TrackSource::puzzle()`, and `track_named` reads the name (3.7) | whoever stores a name or shows one |
| **6** | `Facts::kind` in the library, and comparing by it (3.7): **built** | telling the three apart |
| **7** | `Puzzle::is_clear_of_given(&Rules, Block)`, asked before `Rules::place`, which stays as it is. `BlockKit::put_in(puzzle, ..)` does both, and looks at the stock; `may_take` for taking away and moving | the rule below |
| **8** | `BlockKit::offers_in(puzzle, ..)`: `Fits::offers`, less what is used up or would stand on a given block | *what fits* offers nothing that cannot be placed |
| **9** | `State::tested_by` compares with `BlockKit::source(track, record)`, the solution's name; `BestTime` has a `kind` instead of `is_platform`; `medal_of` a time | otherwise a drive on a solution is no test drive, and its time is lost |

**The rule of 7, as the game has it** (`editorGridOverlapsFixed`, asked before anything is taken away): take the cells of the new block, and if pillars go down from it the same cells in **every row below, down to the ground**. If one of them belongs to a given block **or to its pillars**, the block is
refused and nothing changes. So a raised block with pillars can never stand above a given one. Moving asks the same. Only then is one's own taken away as in the free editor. *It can't stand on a block that belongs to the puzzle.*

**At 0 the bar gives none, not for the place of another block of that kind either** (`ui:525`; the real game does so, too). One has to take that away first. Ours is the same: `used_up`.

**By command** ([commands.md](commands.md)): `build.solve` begins a solution or gives the one that is there, `build.clear` takes all of one's own away in a step that undo takes back, and `build.get` has in `puzzle` how many blocks are given, what is left, and the medal.
`build.place`, `build.move` and `build.remove` refuse with `given`, `on_given`, `used_up` or `not_in_stock`. After each change `Puzzle::left` has the last word (`change`), so nothing leads around it, going back to an earlier state neither. A program has solutions of its own, like tracks.

**What cannot happen here:** a full track (114 blocks at most), a second start or finish, a wrong number of checkpoints, laps.

**No difference between the drive in the editor and a race.** The game's own test drive works on the editor's grid, and that can differ from a race's where a Rally block 45 stands over a 57 ([custom-tracks.md](../formats/custom-tracks.md) 2.3). **No puzzle has a 57**, neither given nor to build with (a test looks at all 15).
So the order *every 57 first* does not matter here either, and the layout as raced is the one the game drives on.

### 3.6 What counts as solved, with us

| | Counts |
|---|---|
| **Solved** | the finish line, after all checkpoints, in a drive with `Rules::Puzzle` on a layout that `Puzzle::left` accepts. Nothing else, as in the game: not all blocks need to be used, and nothing asks whether they connect |
| **As given, nothing placed** | solved as well. The game makes no difference either |
| **The medal** | by the time alone, which has to be less than the goal |
| **Not driven in one go** (went back in time, step by step) | the time stays with its remark, but is no solution and wins no medal, as such a time cannot become an author's time |
| **By X back to a checkpoint** | counts, and the clock runs on, as in the game |
| **The best** | the fastest of all solutions of this puzzle and of the drives as given |
| **A layout that breaks a rule** (a file from elsewhere, or changed by hand) | no solution. It is not refused, but opened as a track of one's own, and it says why (`Record::no_solution`): *Puzzle B1 gives no more blocks sta/0x01*. Its file stays as it is until somebody changes the track |

**The game's own record** (best time, medal, how often finished) lies in the person's save, and there it stays. We write nothing into it, and what is driven here is not shown as if it came from there.

### 3.7 A name of its own

**`puz/easy/0/<fingerprint>`:** the puzzle, then the fingerprint of the whole layout in hex, the given blocks included.

- **Not `own/puzzle/stadium/<fingerprint>`,** as this page had it until now. That does not say which puzzle it is, and without the solution at hand nobody could find out its goals or say *Puzzle B1*.
- **In `TrackSource`** it needs no new field: `kind` puzzle, `difficulty` and `number` of the puzzle, `layout` the fingerprint. `as_custom()` has to answer `Some(CustomSource::Solution(..))`. If it said `None`, everything would take it for a track of the game, and its name would go into a ghost's file as one.
- **Nothing placed is no solution:** the layout is then the puzzle's own, and the name is `puz/easy/0`. `TrackLibrary::solution` sees to that.
- **`Track::identity` has to be changed first:** as it is, it makes `own/race/...` of everything built that is no platform track, so also of this.
- An older version does not know such a name in the library's list (`on`), and says that the track is not open. Nothing is lost.

**How the library tells the three apart.** They can have the very same blocks, and then the same fingerprint; that alone is not enough.

| | A track of one's own | A puzzle as given | A solution |
|---|---|---|---|
| Name, and `on` of a ghost | `own/race/stadium/...` | `puz/easy/0` | `puz/easy/0/...` |
| `kind` in our part of a ghost's file | 0 or 1 | 2 | 2 |
| Rules, goals | a race's, its author's | the puzzle's | the puzzle's |
| The track itself | a save, or `.tmdstrack` | the game | `.tmdstrack` with `solves` |
| Where it is listed | *Your tracks* | *Puzzles* | under its puzzle: *Your solution, 14 blocks, 9.84 s, bronze*. Not in *Your tracks* |
| A ghost whose track is not here | *It was driven on a track that somebody has built...* | cannot be | *It was driven on a solution of Puzzle B1 that isn't here. It can be watched as soon as that solution is in your library.* |

- **A ghost without `on`,** from somebody else: kind 2 and one of the 15 fingerprints is the puzzle as given; kind 2 and any other is a solution. **Which puzzle, its start says:** the start block is given and cannot be moved, and all 15 cars stand somewhere else (compared). `Facts::start` has that already. So **the ghost's file stays as it is.**
- **The library knows the kind since 2026-12-24** (`Facts::kind`, on its list `kind`): a drive in a puzzle is on no race that somebody has built with the same blocks, and the other way round. What is left to add is the third column.
- **Lists of earlier versions do not have it.** A drive that was *kept* there has its `on`, and that comes first. One that *came as a file* has none, since those versions knew no track for it: it is found by its fingerprint now, and if a puzzle and a race of
  one's own share that, it goes to the puzzle, as the game's come first. If that is wrong, the page *Ghosts* says so once it is followed: *Its buttons could not be tried: it was driven by other rules.* Opening its file once more changes nothing of that.
- **An unchanged free copy of a puzzle** is such a case: a race with the puzzle's fingerprint. A drive on it is none in the puzzle, and the other way round.

### 3.8 Its file

`.tmdstrack` as it is (4.5), with `"kind": "puzzle"`, `"solves": "puz/easy/0"`, `"laps": 1` and **`"needs": 2`**.

- **`needs` 2, only for these:** a version that does not know them would let somebody move the given blocks, drive by a race's rules and keep that time as a race's. It has to refuse them, as it does by itself. All other tracks stay at 1.
- **When it is read,** `Puzzle::left` decides, not `solves`. That only says which puzzle to ask.
- **`times`** have `"kind": "puzzle"`. **`goals`** stay null: they are the game's.
- **Shared** (4.6), the given blocks do not go along: they are the game's. The form for that is there already: `from` the puzzle, one run for the given blocks, then one's own. **One rule there needs an exception:** *fewer than 5 blocks of one's own can't be shared*. A solution may have one.
- **Into the game's save it cannot go:** the game has no place for it. As a copy of one's own it can, like any other track. So nothing about the original game's memory is said while somebody solves a puzzle.

### 3.9 How it is checked, and what was decided

| | Against |
|---|---|
| Placing, moving, turning, taking away, clearing, undo and what is left, at random, in all 15 | the game's own `TrackEditor` in puzzle mode (`tmds-oracle/tests/puzzle_vs_game.rs`); after each step the blocks, the cells and the stock. **No difference** in 49,000 changes and 109,000 steps back and forth ([oracle.md](../oracle.md), *The editor at work*) |
| 120 of those solutions, as the test drive takes them | the same: every block, line and checkpoint, and the start |
| A drive over ten blocks placed in A1 | the game's own code (`a_solved_puzzle_agrees_to_the_finish`), and **the real game in an emulator**, where they were placed with the stylus: 930 steps, no difference |
| All 15 by commands, and their files | `every_puzzle_can_be_solved_by_commands` (`tmds-session/tests/build_with_the_game.rs`) |
| `Puzzle::left` | without the game's files: each given block missing, moved, turned, in another place; one block too many of each kind; an unknown one |

**Decided by the owner** (2026-12-24):

1. **Several solutions of one puzzle?** One to begin with, and *Make a copy*, which is there, for another. *Take all my blocks away*, as the game has it, but as a step that undo can take back.
2. **Does the drive from the builder count, or only *Race it*?** It counts: in the game that drive is the puzzle. It leaves its best time and its buttons with the solution, as test drives do. *Race it* is for ghosts.
3. **A time that was not driven in one go** wins no medal (3.6).

### 3.10 The window: what came out

In `tmds-app/src/tracks/build/solving.rs`, but for a line here and there. Tests: `solving_tests.rs` beside it, `library/solution_tests.rs`.

| | Built, and why |
|---|---|
| **Beside the puzzle** | *Build the missing blocks*, and *Go on building* once something is placed. On a phone the details are closed: the button is in the line below the picture then |
| **Its blocks** | the game's bar, in its order, each with how many are left; one of which none is left is grey. A click on it says why. No list of all blocks, no search, no laps, nothing about the original game's memory |
| **What is given** | has blue edges around all of it together, also where 47 blocks stand. A click on one says *This block belongs to the puzzle. It stays where it is.* and offers only *Drive from here* |
| **The road begins at the start block,** with the first block that fits in the hand | the last given block, where the builder goes on otherwise, is anywhere |
| ***Take all my blocks away*** | below the blocks, and in *More*. Undo brings them back, so nobody is asked |
| **At the finish** | the time, the medal or how much is missing, *Back to building*, *Drive again*, *Next puzzle* (none after E3). Without a medal it is headed *Puzzle solved*, since the finish alone is what counts (3.4); not driven in one go: *Not solved yet* |
| **On the list** | below its puzzle, *Your solution*, or the name that somebody has given it. Not in *Your tracks*, nor in the number there |
| ***Race it*** | the solution's own page, with the puzzle's goals and its ghosts. With nothing placed that is the puzzle itself |
| **Whose it is** | a solution that a program has built in the app is one like any other, for the list and for the library |
| **A ghost whose solution is not here** | the sentence of 3.7 was to end with *Open the file of that solution to watch it*. But the app opens no `.tmdstrack` from the disk yet, that comes with sharing: whoever did as it says was told that the toolkit can't open this file. A library in a file brings solutions along |

## 4. What is proven

**Before this milestone:** all 123 tables, 160 made-up layouts of their pieces, and all four sets of rules, in the host build of the game's code ([oracle.md](../oracle.md), M10). In the emulator: the 90 races only.

**What none of the 123 tables has** (`tmds-oracle/tests/blocks_vs_game.rs`). The editor offers 314 blocks. On the ground and raised most of them are two shapes, 469 in all:

| | Blocks | Shapes | Shapes in no track | Blocks in no track at all |
|---|---|---|---|---|
| Stadium | 124 | 186 | 25 | 7: among them the speed traps to one side, a boost, two platform checkpoints, a ring |
| Desert | 104 | 173 | 39 | 13: among them four boosts on slopes, crossings with holes, signs |
| Rally | 86 | 110 | 7 | 4: among them a finish on the high road |

- **All 71 shapes are now driven on both sides**, turned each way, with a car thrown at them from everywhere: 17 040 moments, 2 213 358 updates, no difference.
- **Odd tracks, too:** 240 layouts of any blocks anywhere, in each other, without a finish (72), without a checkpoint (62), with several starts and laps: 1 347 988 updates, no difference from the defined start on. None of these drives came near a sixth block, for which the game has no room.
- **And 150 that begin with a multilap block** (`odd_tracks_with_laps_agree`), since there the rules have most to decide: 119 with a finish of its own beside it, 79 without a checkpoint, 28 with 0 laps, some with a second such start: 1 138 716 updates, 1891 laps ended at a start and 1710 at a finish, no difference.
- **Every block of the editor:** `every_block_agrees` drives all 469 shapes turned each way, 1876, and fails if one of them was not touched by a wheel and by a corner of the body: 2 928 939 updates, no difference. So **every block's collision is proven** against the game's code, not only those of the races.
- **No difference at the start either.** Until 2026-12-24 this page had one: on 10 of the 240 odd tracks the car stood a few raw units elsewhere. That was our own test, which had led own tracks through the game's ghost menu. The game leads them past it, straight into the race. Without the menu all 240 begin alike, and the 13 recordings of such tracks say the same.
- **The 24 blocks in one go:** `blocks_in_no_track_are_driven_over_in_one_go` drives over every one of them, on three tracks of ours and with one file of buttons each (`drives/own-*.txt`): 19 201 updates, no difference. The same files are for the emulator.
- **Two of 15 odd tracks make the real game hang** while it loads them, for want of memory: [custom-tracks.md](../formats/custom-tracks.md) 5.1.

**Platform to the end.** There are no medal ghosts to follow there, so `tmds-sim/examples/find_drive.rs` looks for a way by trying. The drives it found are only buttons, ours, and lie in `tmds-oracle/tests/drives`. `platform_tracks_agree_to_the_finish` drives them on both sides, with X where they have it, and compares every number of every update, the retries among them.

| | A (practice) | B | C | D | E (extreme) |
|---|---|---|---|---|---|
| **Stadium** | 88.0 s, 2 retries | 381.9 s, 3 | 262.4 s, 1 | 250.3 s, 4 | 313.8 s, 4 |
| **Desert** | 125.5 s, **0** | 175.1 s, 3 | 228.1 s, 1 | 223.7 s, 2 | 200.9 s, 6 |
| **Rally** | 343.8 s, 4 | 208.1 s, 2 | 269.5 s, 5 | 231.3 s, 3 | 288.4 s, 3 |

**All 15 to the finish, 220 514 updates, no difference**, and each is good for bronze at least. **The real game in an emulator drives them the same**, all 15 in every one of 220 514 recorded steps, with the same number of retries, laps and checkpoints in its memory in each (2026-12-24). Beside them are a drive with Y after two retries (`pla-practice-0-y`) and one with X at the first ring (`sta-medium-1-ring`, a race), both recorded as well. They are no good drives: a search finds a way, not a line.

**Puzzles as given:** the same search, four minutes for each, found a way for seven: A1 (24.9 s), A2, B1, B3, C2, C3 and D3. `puzzles_as_given_agree_to_the_finish` drives them with the puzzle's own rules in the game's code: 39 528 updates, no difference; and the real game in an emulator drives all seven the same, 39 294 recorded steps. Those are 234 fewer: six of the recordings stop 60 steps after the finish, so the last 39 of the run-out's 99, in which the car only rolls on, are proven by the host build only. That of A1 goes to the end. For the other eight it found none; that does not prove that there is none. None of the seven is fast enough for a medal.

**Own tracks in the emulator** (2026-12-24): 19 recordings, 44 941 steps, no difference. One is of a track that was built in the game's editor and driven to the finish, 13 are of odd ones (the first drive agrees at once, without Y before it), three go over the
24 blocks below (19 801 steps), one is of a track without a finish, where the drive simply goes on, and one of a track with 0 laps, four times around: the game counts to -1, -2, -3, -4 and never ends it.

**A puzzle with blocks placed** (2026-12-24) is recorded as well (3.9). The recordings that were asked for:

| | What | Why |
|---|---|---|
| 1, **done** | Each platform track to the finish, with the 15 files `tmds-oracle/tests/drives/pla-*.txt`: same form as `tools/emulator-trace/cases`, from update 0 of the countdown on, buttons for each update. If time is short: `pla-practice-0` (2 retries), `pla-practice-1` (none) and `pla-extreme-1` (6) | the acceptance of this milestone; 14 of them have retries |
| 2, **done** | One of them with X at the first ring of a Stadium track, one with Y after two retries | the count goes back to 0 |
| 3, **done** | The lower screen at the finish of a platform track, in pictures, 60 steps before to 200 after | how the number blinks |
| 4, **done** | `new-blocks.sav`: three tracks of ours, one per environment, on which the 24 blocks stand that no track has; driven over each with `drives/own-stadium.txt`, `own-desert.txt`, `own-rally.txt` | blocks nobody has seen in the real game's physics |
| 5, **done** | `no-end.sav`: one own track without a finish, and one with 0 laps, four times around | whether the race loads as the code says, and never ends |
| 7, **done** | `loads.sav`: the two tracks that hang the game, with ever fewer blocks, and how much memory they take | why they hang, and where the limit is (custom-tracks.md 5.1) |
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
   - **What is said before the drive** is a line above the bar, and stays there when somebody has driven.
   - **Names of tracks:** `tmds_session::track_named` reads both kinds, `sta/easy/0` and `own/race/stadium/<fingerprint>`. Whoever takes a name out of a session, a table or a stored list (hunting, scripts that join the app) has to ask it; `TrackSource::parse` knows the game's only.
   - **The builder's track and the open one:** `TracksView::drive_on` remembers the track it was given. Other balloons or another time of day of the open track no longer put that one's ground under it.
   - **From the track builder** (*built*): the library knows the layouts of the tracks that are built here beside those of the saves (`know_built_tracks`), and `TracksView::open_layout` opens such a track if no save has the layout (`tracks/build/shown.rs`). It is shown like any other race, with *Build on it*. If the track is another one by now, the library says that the drive is from an earlier state of it: it knows those layouts from the track's file (`before`, `times`). The name stands on the page only, never in a message, which goes into the log.
3. **Puzzles as given** (*built*): goals by time, the sentence, one lap, no times at the checkpoints; what the game gives and allows is in 3.2 to 3.4, and the plan for solving them in the builder in 3.5 to 3.9.

**Where:** goals and what is better in `tmds-session/src/score.rs`, a file of its own; the others only ask it.

**Decided by the owner** (2026-12-24):

1. Of the same number of retries the faster drive is better. The game only counts retries.
2. Tracks without a finish can be driven, and it says so before.
3. Puzzles as given now, clearly labelled. The sentence has changed since the builder can solve them (3.1).
