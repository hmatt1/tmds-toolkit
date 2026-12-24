# The track builder (M21)

Build a track from the game's own blocks, drive it at once, and find it again. The plan it belongs to is [tracks-and-blocks.md](tracks-and-blocks.md) (M21, T1.1 to T1.6). `more-tracks.md` is the page about driving on every track, on the branch of that name.

**State: design, waiting for the owner (8).** Nothing of it can be used yet. Built so far are the rules of 1 without a window (`tmds-core/src/build/`), and their comparison with the game's own editor (6). `file:line` is the decompilation, except where a file of this repository is named. **(measured)** was tried for this page with the game's files; **(proposed)** waits for the owner, all of them in 8.

**In short**

- A builder's track is a list of up to 126 blocks, each a number, a cell and a turn. That is all the game stores as well, so whatever is built here fits a real save.
- **What fits here:** at an open road end the builder shows the blocks that go on from it, already turned and at the right height. The game has nothing like it. We work it out from the shapes the car drives on (3).
- **Test drive** is one key away at any moment, and leads back to the same place.
- It keeps itself. There is no Save button.
- The first step is a whole small thing: a track from nothing, driven, closed and found again (7).

## 1. The game's editor

### 1.1 What it does

| | The game | Where |
|---|---|---|
| **Grid** | 20 x 20 x 20 cells of 32 x 8 x 32 units. A block has to be inside with its whole footprint | `editorGridFits`, `src/overlay2/ov002_editor_grid.cpp` |
| **Turning** | quarter turns. A long block is moved with it, so that it stays where it was as well as it can | `rotateShapeGrid`, `TrackEditor::rotatePiece` |
| **Height** | row 0 is the ground. A block without a raised model stands only there, one without a ground model only above. The top row is 20 less the block's height, and 16 less it for blocks with pillars. This binds the hand, not the track: `sta/medium/1` and `pla/practice/0` each have a block on the ground that the editor only puts above it **(measured)** | `src/editor/track_editor.cpp` |
| **Pillars** | come by themselves under raised blocks of some kinds, down to the ground, and **fill the cells below**. Rally block 45 stops at a 57 | [track-pieces.md](../formats/track-pieces.md), `editorGridAddPiece` |
| **Something is there already** | what the new block overlaps, pillars included, is taken away without a word, in the same undo step | `TrackEditor::placeNewPiece`, `commitMove` |
| **Undo** | the last 35 entries; one step of a person can take several | `editorGridPushUndo` |
| **A new track** | is no empty one: 11 blocks from `tracks/prebuild<n>`, with a start, a checkpoint and a finish. It can be driven at once **(measured)** | `TrackEditor::enter` |
| **Test drive** | from the start, with everything that counts; or from any place: the car is dropped on the block there, without countdown, checkpoints or finish | `src/overlay2/ov002_editor_test_drive.cpp` |
| **Saving** | into one of 60 places: names, date, laps, race or platform, time of day, difficulty, goals, blocks | [custom-tracks.md](../formats/custom-tracks.md) 1 |

### 1.2 Its limits

| Limit | When | Here |
|---|---|---|
| **126 blocks** | always (`editorGridIsFull`) | the same, always |
| **Cost 260**, and a second one of 310, 300 or 290 (Stadium, Desert, Rally) | only until everything is unlocked, and not in puzzles | no limit; the details say how much of it a track takes **(proposed)** |
| **Blocks from the shop** | until they are bought | all can be used; the details name those that the game sells **(proposed)** |
| **Name:** 10 capital letters | typed on its keyboard | up to 64 characters of any kind. Only a copy for the game needs a short one, and is asked for it then |

Neither money nor cost keeps a finished track from being raced in the game: only the editor looks at them ([custom-tracks.md](../formats/custom-tracks.md) 2.2).

### 1.3 When it can be raced

`TrackCheckScreen::enter` (`src/menus/track_check_screen.cpp`) asks for exactly one start or multilap block; with a start block at least one finish; with a multilap block no finish of its own, at least one checkpoint, and at least 2 laps.
It never asks whether the road connects or a checkpoint can be reached. **Nor will we claim it:** the car alone can tell.

### 1.4 What stays, and what we do better

**Has to stay,** or the track is another one in the real game: the grid, the height rules, 126 blocks, pillars and what they fill, one block in a cell, and **the order of the blocks**. The order decides the numbers of checkpoints, which start counts, and which collision variant a block has. So a new block takes the first free place in the list, as in the game.

**Better here:**

| | The game | Here |
|---|---|---|
| Finding a block | folders in folders | pictures, a search, and what fits |
| Overlaps | gone without a word | shown before the click: those that would go are marked, and it says how many |
| Not possible | an error sound | why, in one sentence, while the block is still in the hand |
| What is missing | one message at the end | all of it, at all times |
| Undo | 35 | no limit on the number ([session.md](session.md) 5) |
| The author's time | gone after each change, undo included | belongs to the layout it was driven on. Undo brings the layout back, and with it the time |
| Height | up and down until it fits | an open end brings its height along |

**Traps of the game itself** that a builder can fall into:

- **More than nine blocks of one kind side by side:** the game can't load such a track. Such a block is refused, with the reason.
- **Six blocks near the car:** the game writes where it should not ([collision.md](../formats/collision.md) 3.4). At least 7 of its own 90 races have such places. So this is a hint and no refusal, and it comes with step 2.
- **Rally's 45 and 57 in one column:** the game's editor can lose sight of the 57 ([custom-tracks.md](../formats/custom-tracks.md) 2.3), and it lets a 45 into a 57 or its pillars, so that both stand in each other. Here the grid is always that of the race, and the 57 is replaced like anything else.

## 2. For the person

Pictures of a first sketch were made with the real renderer and the real block pictures; what is in its lists and its number of blocks are made up. They hold the game's graphics and so are not in this repository.

### 2.1 The screen

```
< Tracks   My first track   Rename                    Undo  Redo |  From here   TEST DRIVE
+--------------------+----------------------------------------------------------------+
| Search             |                                          Follow   From above   |
| Fits here | All |  |                                                                |
| In use             |              the track, the grid on the ground,                |
| [] [] [] []        |              the block in the hand with a green frame          |
| [] [] [] []        |                                                                |
| Also possible: 36  |                                                                |
| [] [] [] []        |     Click: put it here   R: turn   Page up, down: height       |
+--------------------+----------------------------------------------------------------+
  To be raced it still needs a finish.  Show finish blocks              8 of 126 blocks
```

At 390 points the pictures are one row below the track, and **Turn**, **Higher**, **Lower** and **Put it here** are buttons above it. The rest is the same.

### 2.2 One block

1. **Pick** a picture. It is in the hand from then on, until Esc.
2. **See it:** the real block stands where it would go, half transparent, in a frame. Green: it goes there. Orange: *Replaces 2 blocks*, and those are marked. Red: it can't, and why.
3. **Click** puts it there. The next open end is chosen, and the hand is ready for the next one.

| Does | Mouse and keys | Touch |
|---|---|---|
| Put it there | click | tap where, then **Put it here** |
| Turn, around its middle | R, back with Shift+R | **Turn** |
| Higher, lower | Page up, Page down | **Higher**, **Lower** |
| Take away | click a block, then Del; or right click | tap a block, then **Remove** |
| Pick up and move | drag a block | step 2 |
| Undo, redo | Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | the buttons |
| Nothing in the hand | Esc | tap the picture again |
| Test drive, and back | Enter; Esc | the button |

Near an open end the block snaps to it; elsewhere it follows the pointer over the grid at the chosen height. **R** first goes through the turns that fit, if there are any, and Shift lets go of the snapping for a moment.

### 2.3 The camera

- **It never moves while somebody looks for a place.** Drag with the right button to turn, with the middle one or Shift to move, the wheel goes towards the pointer. On a phone: one finger turns, two move and zoom.
- **Follow the road** (on at first): after a block has been put down, the camera glides on only if the next open end would be out of sight or hidden under the panel. It stops at the first touch.
- **From above** and back is one key (T). **F** brings the whole track into view.
- After a test drive the camera stands exactly where it stood before.

### 2.4 Test drive

- **Test drive** starts at the start block, with countdown, checkpoints and finish. It works as soon as there is a start, finished or not.
- **From here** (step 2) drops the car on the block in the middle of the view, facing along its road, as the game does. Nothing counts there.
- Esc, or the finish, leads back into building: same place, same block in the hand, same undo steps. *You left the road here* marks where the car last touched a block, if it fell.
- It is the same car and the same physics as everywhere (`more-tracks.md` 4 has what is proven).

### 2.5 Words

Always the first one that is true, below the track; a click on it helps.

| When | Text | Button |
|---|---|---|
| No start | A track needs a start. | Show start blocks |
| Two starts | It has 2 starts, but may only have one. | Show them |
| No finish | To be raced it still needs a finish. | Show finish blocks |
| Multilap, no checkpoint | With this start the track is driven in laps. It still needs a checkpoint. | Show checkpoints |
| Multilap and a finish | With this start the finish is there already. Take the other one away. | Show it |
| All there | It can be raced. Drive it to the finish to set its first time. | Test drive |
| Driven | Your time: 0:41.90. | Test drive |
| **In the hand** | | |
| Outside | It would stick out of the building area. | |
| Too high | This block can't stand higher than row 14. | |
| Only on the ground, only above it | This block only stands on the ground. *(Or: only above it.)* | |
| 126 | The game takes no more than 126 blocks. | |
| Ten side by side | The game can't load more than nine of these side by side. | |

## 3. What fits here

The game has no list of which block goes with which; only its road painter knows four kinds of road. So we compare what the car drives on.

**How:** each block, in both forms and all turns, is cut at the borders of its cells. Every 2 units along a border the height of the ground is taken, and how steeply it meets the border. Two blocks fit where their heights are within 0.6 units over at least 8 units. A border that nobody continues is an **open end**.

**How well (measured)**, against every place where the 270 medal ghosts of the 90 races cross from one block to the next:

| | Stadium | Desert | Rally |
|---|---|---|---|
| The block that really comes next is offered | 1040 of 1043 | 916 of 924 | 722 of 722 |
| Blocks offered at one end, the middle case | 44 of 124 | 67 of 104 | 37 of 86 |
| Time for one end | 0.4 ms | 0.3 ms | 0.15 ms |

All 1912 forms and turns together take about 0.1 s once. All times on this page are from this project's computer; a browser has not been measured.

**44 are too many to look through,** so the order matters. How often is the block that really comes next among the first ones?

| Order | First 5 | First 8 | First 12 |
|---|---|---|---|
| Smoothest first | 22, 39, 21 % | 32, 50, 32 % | 42, 58, 47 % |
| Same folder first | 22, 36, 23 % | 30, 49, 34 % | 39, 57, 48 % |
| **As often as in the game's other tracks** | **42, 60, 51 %** | **54, 69, 63 %** | **65, 77, 69 %** |

(Stadium, Desert, Rally. The track in question was left out of the count.)

- So the list has two parts: *The game's own tracks go on like this most often*, 8 of them, and *Also possible*, by kind: curves, slopes, jumps, checkpoints, finish.
- **The count is made on the person's device** from their own game, and is in no file of ours. The table above counted what medal ghosts drive over. Whether counting the blocks beside each other does as well, which needs no ghosts, is checked in step 1; until the count is there, the smoothest come first.
- **It says what it is:** *Worked out from the shape of the road, not by the game.* It never forbids anything: jumps, walls and gaps are what makes tracks fun, and **All blocks** is beside it.
- **Limits:** it knows nothing of speed. A block that fits may still throw the car off.

## 4. Where a track lives

### 4.1 Beginnings

| | |
|---|---|
| **New track** | pick Stadium, Desert or Rally. It has a start block and its open end, so the first thing one sees is what fits |
| **The game's small example** | the 11 blocks the game itself begins with |
| **A copy of a game track** (step 2) | *Build on this track* beside each race and platform track |
| **A copy of one of your own from a save** (step 2) | the same. The save is never touched |

In the list of tracks, *Built here* is a part of **Your tracks**, above those from saves.

### 4.2 In the library

- **By itself:** a second after the last change, and at once before a test drive, when somebody leaves, or when the window is closed. *Kept on this device* says so; if it can't be kept, a warning says why, as for ghosts ([library.md](library.md) 3.3).
- **A kind of its own,** `track`, with ids like `t4`. An older version of the app doesn't show it and leaves it alone (library.md 7.4).
- **Recycle bin:** *Move to the bin* and *Put back* as for ghosts, with no new rule. Only whole tracks go there. **An earlier state of a track does not:** there would be one for every click.
- **After closing the app the undo steps are gone.** In their place the file keeps the layout as it was when the track was last opened: *Go back to how it was before* (step 2).
- With the box unticked a track is only open, and closing the window asks, as for a drive.

### 4.3 The file

```json
{ "format": "tmds-track", "version": 1, "needs": 1, "name": "My first track",
  "environment": "stadium", "time_of_day": "day", "kind": "race", "laps": 1,
  "blocks": [[4, 8, 0, 12, 0], [2, 8, 0, 11, 1]],
  "best": { "layout": "9c1e...", "time_raw": 171622 }, "begun_from": "sta/easy/0" }
```

- A block is its number, cell x, y, z, and turn, in the game's order. **No model, picture, name of a block or anything else of the game.**
- `best` counts only while `layout` is the fingerprint of the blocks above.
- Read like anything from a stranger: length first, then every value, and a block that the person's game doesn't have refuses the track and names it. 126 blocks take about 2.5 KB.
- **`begun_from`** matters for sharing. The layout of a race is the game's, so a file to share (step 5) has the name of the race and only what was changed. Whoever opens it needs the game anyway. A copy that nobody has changed can't be shared.

### 4.4 Later, and already possible with this model

- **A file to share** (step 5) is 4.3 without `best`, with `begun_from` as said. The name goes along only if ticked.
- **A copy of a save with the track in it** (step 6): never the person's own file. A new file is written beside it, with one free place filled, everything else the same byte for byte, and read again before anybody is told that it worked.
  The model has all that the packed form needs, in its order. What is missing is a writer, which is to be checked against the game's `trackLoaderPack`, and an emulator that loads the result.

## 5. How it fits in

### 5.1 The model

| Where | What |
|---|---|
| `tmds-core/src/build/` | `Layout`: 126 places, each a block or empty. The rules of 1 as plain functions: what a block fills, whether it can stand there, what it would replace. Later the cost. `fit.rs`: 3. No window, no session |
| `tmds-session/src/build.rs` | the tracks of the project, their commands, the open end that is chosen |
| `tmds-app/src/tracks/build/` | the panel, the hand, the camera, the words. A mode of the Tracks view, with the same picture |

In `tracks/mod.rs`, `app.rs` and `session.rs` only the lines that call these.

### 5.2 Undo

**A whole layout is one value of the document** (`Part::Layout(4)`), with name, laps, kind and time of day beside it.

| | One value for all blocks | One for each block |
|---|---|---|
| Undo gives back | exactly the layout, the order and so the fingerprint: its ghosts and its time are there again | the same, if nobody else was at it |
| Person and program at once | the older of the two is a `conflict`, and says who | works, but undoing one can put a block **into** another, which nothing would notice |
| Memory of a step | about 1.5 KB: 20,000 steps in the 32 MiB of a browser | about 0.1 KB |

So: one value. The clash it brings is rare and is said; the one it avoids is a broken track.

### 5.3 Commands

Everything a hand can do, as [commands.md](commands.md) 1 wants it. `build` is what a person calls it.

| Command | Kind | Parameters | Result, notes |
|---|---|---|---|
| `build.new` | E | `environment`, `name`?, `example`?; later `from`? | the id, `t4` |
| `build.open`, `build.close` | V | `track` | |
| `build.get` | Q | `track`? | blocks, laps, what is missing, how much of each limit |
| `build.place` | E | `block`, `cell`, `turn`, `replace`? | its place, and what it replaced. Without `replace` an overlap is the error `exists`. The app's click sends it |
| `build.move` | E | `place`, `cell`?, `turn`?, `replace`? | the same |
| `build.remove` | E | `places` | |
| `build.set` | E | `name`?, `laps`?, `kind`?, `time_of_day`? | |
| `build.ends`, `build.fits` | Q | `track`?; `end`, `limit`? | open ends; the blocks that fit, with cell and turn, best first |

- Reasons are fixed words beside the sentence: `outside`, `too_high`, `only_ground`, `only_raised`, `full`, `too_many_alike`.
- A row of blocks as one step is `edit.apply`. Test drive is `drive.start`, as on every track.
- **No command deletes a track.** That is the library's, and the person's.

### 5.4 Which track a ghost is of

- The **fingerprint** of the layout, as `more-tracks.md` 2 has it. Each change makes another track: older ghosts stay with the older layout, and say *Driven on another version of this track*. Undo brings them back.
- A track in the builder also needs a name that stays the same while it changes: `t4`. `CustomSource` gets a third kind for that beside a slot and a packed file.

### 5.5 Drawing it again

| After each change | (measured) |
|---|---|
| Place all blocks, 40 to 62 of them | 0.5 to 1.3 ms; 0.05 to 0.2 ms once it is known which simple models exist |
| The ground to drive on, only for a test drive | 0.75 to 1.6 ms |
| Models | those that are loaded stay (`Stage::reuse`); a new block loads one |

So everything is simply made anew after each change: no second set of rules for a part of a track. What the first use of a new model costs, and all of it in a browser, is measured in step 1; if it can be felt, the models of the 8 blocks offered first are loaded ahead.

## 6. How it is checked

- **Against the game's code** (**built**, `tmds-oracle/tests/build_vs_game.rs`): random building through the game's own `TrackEditor::placeNewPiece`, `commitMove` and `EditorGrid`, and the same through ours. After each step the blocks, their slots, every cell and *full* are compared, and whether the block could stand there at all.
  **No difference** in 27,000 steps: 14,414 blocks put, 5,457 moved, 1,394 taken away, 7,733 replaced, 779 refused, 4,956 more because the track was full. The highest row is the same for all 314 blocks.
  - **Undo:** the game's gives back the same blocks (10,449 steps back and forth), but in whatever slots are free then. Ours gives back the slots, too.
  - **A full track** takes a block that replaces another here, and not in the game.
  - **45 and 57 in one column** (1.4) differed after 266 of about 6,000 steps in rounds of little else. Any other difference fails the test.
- **What is missing** (1.3) is compared with `TrackCheckScreen` already (`custom_core_vs_game.rs`), and is used as it is.
- **Without the game's files:** the rules on made-up shapes, undo down to nothing by a random test, damaged files, a stop after each write.
- **As a person:** a recorded walk through the first step at desktop size and at 390 points: a track with a start, a curve and a finish; driven; closed; found again.

## 7. Steps

| | Step | One can | New for the person |
|---|---|---|---|
| **1** | **Build, drive, find it again** | place, turn, raise, take away, replace; what fits; all blocks and search; undo and redo; what is missing; laps; drive from the start; kept, bin | a track of one's own |
| **2** | **Begin with something** | copy a game track or one from a save; pick up and move; **From here**; back to how it was before; hint at six blocks near the car | change a track one knows |
| **3** | **Faster** | draw a road by dragging; select several: move, copy, turn, mirror, paste | large tracks |
| **4** | **Goals and tries** | the author's time and medals as in the game (+2, +5, +10 s); platform tracks; ghosts of older versions | hunting on a track of one's own |
| **5** | **Share** | a file, checked when opened | others drive it |
| **6** | **Into the game** | a copy of a save with the track in it, tried in an emulator | the real console |

Puzzles with their stock of blocks (`more-tracks.md` 3) can follow after step 2.

**Why 1 is the smallest one that is fun:** without *what fits*, a beginner turns blocks until they give up. Without driving it is a drawing program. Without keeping, nobody builds a second track. Everything else can wait.

**Order inside step 1:** the rules with their comparison; *what fits*; session and commands; library; the picture, the panel and the hand; test drive; the walk.

**It needs from others:** driving on own tracks (step 2 of `more-tracks.md`), for *Test drive*. Today a session drives only races and, soon, platform tracks (`tmds_session::can_drive`).

## 8. Questions for the owner

| | Question | I would |
|---|---|---|
| 1 | Overlaps: replace as the game does, or refuse? | **Replace,** but show it before the click. Refusing means taking away by hand first, for every correction |
| 2 | Blocks the game sells, and its two budgets: limits, or only told? | **Only told,** in the details. Both end in the game itself once everything is unlocked, and a finished track races without them |
| 3 | A new track: only a start block, or the game's small example? | **A start block,** with the example beside it. The first click is then already building |
| 4 | More than 126 blocks, for this app only? | **Not in M21.** Every track built here then fits the real game, without a switch that somebody has to understand |
| 5 | The author's time: does one undo bring it back? | **Yes.** The game forgets it, but the layout is the very same one |
| 6 | Sharing a copy of a game track: only the changes in the file? | **Yes.** The layout of a race belongs to the game |
| 7 | Test drive needs own tracks from m9. Wait for it, or build the small part here? | **Take it from m9.** Until then the rest of step 1 goes ahead |
