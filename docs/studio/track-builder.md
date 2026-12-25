# The track builder (M21)

Build a track from the game's own blocks, drive it at once, and find it again. The plan it belongs to is [tracks-and-blocks.md](tracks-and-blocks.md) (M21, T1.1 to T1.6). `more-tracks.md` is the page about driving on every track, on the branch of that name.

**State: decided and reviewed (8), step 1 is being built.** One can build with the hand in the window, drive on it, find it again, and go back (1 to 5). *From here* (2.4) begins step 2. `file:line` is the decompilation, except where a file of this repository is named. **(measured)** was tried for this page with the game's files; what was decided is in 8.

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
| **Cost 260**, and a second one of 310, 300 or 290 (Stadium, Desert, Rally) | only until everything is unlocked, and not in puzzles | no limit; the details say how much of it a track takes |
| **Blocks from the shop** | until they are bought | all can be used; the details name those that the game sells |
| **Name:** 10 capital letters | typed on its keyboard | up to 64 characters of any kind. Only a copy for the game needs a short one, and is asked for it then |

Neither money nor cost keeps a finished track from being raced in the game: only the editor looks at them ([custom-tracks.md](../formats/custom-tracks.md) 2.2).

### 1.3 When it can be raced

`TrackCheckScreen::enter` (`src/menus/track_check_screen.cpp`) asks for exactly one start or multilap block; with a start block at least one finish; with a multilap block no finish of its own, at least one checkpoint, and at least 2 laps.
It never asks whether the road connects or a checkpoint can be reached. **Nor will we claim it:** the car alone can tell.

**Seen in the game itself** (2026-12-24, its editor in melonDS): a new block replaces what it covers; road ends that don't fit are allowed without a word; no start, two starts and no finish are refused at the flag, and so is a multilap start together with a
start or a finish, or without a checkpoint; that a checkpoint is out of reach nobody says; 126 blocks, or the cost of 260, which the last block may go over; a road can be as high as level 19; it asks for saving before a test drive as well; a name has 1 to 10 characters,
and no second track may have it. A track that was made there (18 blocks, a gap and loose blocks among them) is built again block by block in `build_with_the_game.rs`, and is the same one.

### 1.4 What stays, and what we do better

**Has to stay,** or the track is another one in the real game: the grid, the height rules, 126 blocks, pillars and what they fill, one block in a cell, and **the order of the blocks**. The order decides the numbers of checkpoints, which start counts, and which collision variant a block has. So a new block takes the first free place in the list, as in the game.

**Better here:**

| | The game | Here |
|---|---|---|
| Finding a block | folders in folders | pictures, a search, and what fits |
| Overlaps | gone without a word | shown before the click: those that would go are marked, and it says how many |
| Not possible | an error sound | why, in one sentence, while the block is still in the hand |
| What is missing | one message at the end | all of it, at all times |
| Undo | 35 | no limit on the number ([session.md](session.md) 5), and the last five visits can be gone back to (4.4) |
| The author's time | gone after each change, undo included | belongs to the layout it was driven on. Undo brings the layout back, and with it the time |
| Height | up and down until it fits | an open end brings its height along |

**Traps of the game itself** that a builder can fall into:

- **A large block with nine of its own kind around it:** the game tells such neighbours apart by nine numbers, and can't load the tenth. It is refused, with the reason. Blocks of one cell never have so many.
- **Six blocks near the car:** the game writes where it should not ([collision.md](../formats/collision.md) 3.4). **(measured)** 97 of its 123 tracks have a place where it could happen, and somebody who drives them meets it about once in 600 hours. A hint at each of them would only be in the way. So it comes from 11 blocks around one cell on: ten of the game's tracks have that, and `des/hard/0`, where it really happens, is one of them. It is told once, below the track: *Many blocks are close together at one place. If 6 of them are near the car at once, the game goes wrong, and a test drive stops there.*
- **Too many different blocks:** the game loads a model for each kind, and when its memory is full it freezes, while loading or as late as at the finish (proven in the emulator). Here such a track can be built and driven. The line below the track says so quietly as long as `Placement::game_memory` warns; nobody is kept from the test drive. It counts for each environment what is left, from measurements in the emulator ([custom-tracks.md](../formats/custom-tracks.md) 5.1): *This track may be too much for the original game: it can freeze, also at the finish.*
- **A test drive in the game's own editor** needs 310 to 430 KB more than a race (measured in the emulator), so from about 600 KB of files on a track that nobody has driven yet freezes there. Then the same line says *This track may be too much for the original game's editor: it can freeze in the test drive.* Only for a track without a time in one go on its present layout: whoever has driven it here need not drive it there.
- **Rally's 45 and 57 in one column:** the game's editor can lose sight of the 57 ([custom-tracks.md](../formats/custom-tracks.md) 2.3), and it lets a 45 into a 57 or its pillars, so that both stand in each other. Here the grid is always that of the race, and the 57 is replaced like anything else.

## 2. For the person

Pictures of a first sketch were made with the real renderer and the real block pictures; what is in its lists and its number of blocks are made up. They hold the game's graphics and so are not in this repository.

### 2.1 The screen

```
< Tracks   My first track   Rename                               Undo  Redo  |  TEST DRIVE
+--------------------+----------------------------------------------------------------+
| Search             |                                                         View   |
| Fits here | All    |                                                                |
| [] [] [] []        |              the track, the grid on the ground,                |
| [] [] [] []        |              an arrow at each open end,                        |
| Also possible: 36  |              the block in the hand with a green frame          |
| [] [] [] []        |                                                                |
|                    |     Click: put it here   R: turn   Page up, down: height       |
+--------------------+----------------------------------------------------------------+
  To be raced it still needs a finish.  Show finish blocks              8 of 126 blocks
```

- At 390 points the pictures are one row below the track, and **Turn**, **Higher**, **Lower** and **Put it here** are buttons above it. The rest is the same.
- **The hint at the bottom is there only until somebody has done each thing once** (first *Click*, *R* and *Drag*, then the others)**:** what they have done goes, and with the last one the line. It comes back with the next visit only as long as something was never done.
- **View** is one menu with *Follow the road*, *From above*, *Show all of it*, and *Only blocks in use* for the list.
- **Show all of it** fits the track into what is free of the picture: nothing of it is under the buttons for the camera or for a chosen block. So is a finished track shown when it is opened. For a finger it looks from higher up where the far blocks would be small: they are about twice as high then.
- A new track opens with its start block a little below the middle, looking along the road.

**The first minute.** Somebody who has never built anything has a start, a curve and a finish, and drives them, without reading:

1. *New track*, *Stadium*. The start stands there, an arrow at its end, and the first block that fits is in the hand and in its place already.
2. Click, click: each click puts one down, and the next one is there. Another picture changes what is in the hand.
3. *Show finish blocks* in the line below puts a finish into the hand, at the end of the road. Click.
4. The line says *All it needs is there. Drive it to the finish.*, and **Test drive** is the one large button.

### 2.2 One block

1. **Pick** a picture. It is in the hand from then on, until Esc.
2. **See it:** the real block stands where it would go, half transparent, in a frame, with a sign beside the colour: a tick on green, it goes there; the number of blocks that would go on orange, and those are marked; a cross on red, and why it can't.
3. **Click** puts it there. The next open end is chosen, and the hand is ready for the next one.

| Does | Mouse and keys | Touch |
|---|---|---|
| Put it there | click, or Space | tap where, then **Put it here**, or **Replace 2 and put it here** |
| Turn, around its middle | R, back with Shift+R | **Turn** |
| Higher, lower | Page up, Page down | **Higher**, **Lower** |
| Choose a block that stands there | click, with nothing in the hand | tap |
| Move it | click on it once more, or **Move**, then click where | **Move**, tap where, **Put it here** |
| Take the chosen one away | Del | **Remove** |
| Undo, redo | Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | the buttons |
| Nothing in the hand | Esc, or click on its picture | **Put back**, or tap its picture |
| Test drive, and back | Enter; Esc | the button |
| Test drive from the chosen block, or the one in the middle of the picture | Shift+Enter, or **Drive from here** | **Drive from here** on a chosen block |

- **Only a click builds.** Whoever drags looks around, with either button; nothing is ever taken away by the right one. A click beside an open menu only closes it. *(First planned: the left button builds and nothing else. But everybody drags with it first, and nothing happened.)*
- **R** leaves out what looks the same: a straight that is turned half round is the same straight. After a full round the block is back on the road. A boost has a direction, so it has all its turns.
- **A block held over another one** takes its place the way the road goes: so a checkpoint comes into a finished road.
- **What the road still needs** (*Show finish blocks*) goes to the end of the road, wherever somebody clicks.
- **What is being moved stays in the track until it is put somewhere else** (**built**, step 2): the picture shows it in the hand and a white frame where it was. Esc leaves it there, putting it back in its place is no step, and moving it is one. It is held where the pointer has taken it, however tall it is; it does not snap to the road, and arrows are not in its way. Undone or taken away by a program meanwhile, it is out of the hand.
- **Whoever opens a track that has all it needs** has nothing in the hand and sees all of it: the first click chooses a block. *(First it had the block that fits at some open end, and the first click built that on.)*
- **At the edge** the road can't go on: *The building area ends here. Undo, and turn earlier.* The edge has a line of its own, and a new track begins far back, with 17 cells before it.
- **Undo gives back what was in the hand,** unless somebody has taken another block since. What somebody has picked stays also where no road is open, and another name or other laps are nothing to the hand.
- **A click on the picture of the block in the hand** puts it back, if somebody has picked it there. If it came by itself, or by *Show finish blocks*, the first click picks it, and it stays.
- **A double click puts one block:** after a click the hand takes no other for 0.35 seconds.
- Near an open end the block snaps to it: as long as the pointer is within two columns of where it would stand. One that somebody has turned or raised is loose; it snaps again as soon as its turn and its height are as the road goes there. Elsewhere it follows the pointer over the grid at the chosen height. **R** first goes through the turns that fit, if there are several, and Shift lets go of the snapping for a moment.
- **As long as the mouse rests after a click, the hand stays with the road,** which has gone on from under it. Without that the third click in the same place would put a block on the start.
- A finger's tap only says where; **Put it here** puts it. Whoever takes a block by hand that does not go on from the end, like a tree, keeps it in the hand for the next one.

**Which open end,** when there are several:

- After a block has been put down it is the end of that block. If it has several, the one that goes on straightest; the others keep their arrows.
- If it has none, as a finish, or if it closes a gap, it is the nearest one to it, else none, and the list shows all blocks.
- **A block that is being moved** stays where it was taken until the pointer moves, and goes on from no end. **N** does nothing then, and Ctrl+Z only lets go of it; the next one is a step back.
- **A click on an arrow** chooses that end. **N** or *Next end* goes from one to the next. (Not Tab, as first planned: that goes from button to button, and whoever works without a mouse needs it.) The chosen arrow is large and green, the others small.

### 2.3 The camera

- **It never moves while somebody looks for a place.** Drag with the right button to turn, with the middle one or Shift to move, the wheel goes towards the pointer. On a phone: one finger turns, two move and zoom.
- **Follow the road** (on at first): after a block has been put down, the camera glides on only if the next open end would be out of sight or hidden under the panel. It stops at the first touch.
- *From above* and back is also T, *Show all of it* also F.
- After a test drive the camera stands exactly where it stood before.

### 2.4 Test drive

- **Test drive** starts at the start block, at once, with countdown, checkpoints and finish, and with the camera that somebody has chosen for driving. It works as soon as there is a start, finished or not.
- **Esc** leads back into building at any moment: same place, same block in the hand, same undo steps. (A pause is P there.) The builder is not put away meanwhile, so nothing has to be put back (`tracks/build/trial.rs`). The mouse is where the button was, so the hand stays with the road until the mouse moves, and a key that is still down does nothing before it is up.
- **After the finish:** the time, *Back to building* and *Drive again* (R), and one sentence: *Only your best time stays, with the track.*
- **On a phone** it has the fields for the thumbs, as every drive ([touch.md](touch.md)). *Back to building* is one more small button there, always, not only in a pause. It is in the upper row, where a thumb that slips from a field doesn't get.
- **Race it** (**built**), beside *Make a copy* and on the card after a test drive, opens the track as a race like any other: there drives are held, kept and stored with their ghosts, and *Build on it* leads back. A platform track counts retries in both.
- *You left the road here* marks where the car last touched a block, if it fell, until the next change; *Too many blocks are close together here* where it could not go on.
- **Whoever has never driven here** sees the keys in one line at the lower edge until they have steered once, or for five seconds after the start. A card would hold up the drive; it comes with the first race, whatever was tested before.
- **Nothing is asked, and nothing is left behind but the best time.** Somebody may drive twenty times in ten minutes. So a drive of the person on the track that is open in the builder is no drive like others (`tmds_session::build::TestDrive`): it is not held, not offered, not named before closing, and whoever stores finished drives does not get it, since all of that asks `Session::finished`. At the finish the best time on this layout stays in the track (4.5), with the buttons it was driven with. A program's drive there is one like any other. **On a solution of a puzzle its finish is stored besides,** where finished drives are stored by themselves ([hunting.md](hunting.md) 3.2).
- **Only a drive in one go is a best time,** as in hunting ([hunting.md](hunting.md) 6): who goes back two seconds has not driven it like that. As long as there is no other, such a time is shown, *with going back*; the first one in one go takes its place, however slow it is, and only that can become the author's time.
- **From here** (**built**, step 2) puts the car down on the chosen block, or on the one in the middle of the picture, at that end of its road from which it drives away from whoever looks at it. It drives at once, and R and X lead back there. A line says so to everybody, and that nothing counts.
  - **Nothing counts, as in the game:** no countdown, no checkpoints, no laps, no retries, no finish, and no time is shown. It says so in one line: *Just a try from here. Nothing counts: checkpoints, the finish.* With laps, and on a platform track, *laps* and *retries* stand there too.
  - **It can't become anything:** the simulation notes no "go", no crossing and no record for such a drive (`World::from_here`), so there is no best time, no ghost, nothing to keep or to be asked about, whoever asks.
  - The game puts the car down twice: at the start as always, then at the place, which it looks for downwards from 6 u above the cell. What it has found is where the next restart begins to look; so that is in the state. Compared with the game's own `EditorTestDrive` on all 123 tracks: 984 places, 688,800 updates, 4,457 times put back, no difference in any number of the car (`from_any_place_agrees`).
  - **Which cell:** the middle of a cell need not be on the road, and the road need not be in the row of its block. So the car is tried in the cells that come into question on the finished ground, and the first is taken in which it is on the road of that block. On the 123 tracks, looked at from four sides, that is so in 21,288 of 22,460 cases (`from_here_is_on_the_road`). The others are holes, pillars and Rally's wooden corner, which have no road in the middle: *There is no road in the middle of this block to put the car on. Take the block before it.* The game drops the car through the hole there, or puts it on the pillar.
  - A track needs a start for it. In the game it doesn't.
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
| All there | All it needs is there. Drive it to the finish. | Test drive |
| Driven | Your best time: 0:41.90. *(Or: 0:41.90, with going back.)* | Test drive |
| *Put a checkpoint into the road* | Click on a straight piece of road: the checkpoint takes its place. | |
| The road was whole, and is open again, also after something was moved or taken away | The road is open here now. Go on from the green arrow, or undo. | |
| **In the hand** | | |
| Outside | It would stick out of the building area. | |
| Too high | This block can't stand any higher. | |
| Only on the ground, only above it | This block only stands on the ground. *(Or: only above it.)* | |
| 126 | The game takes no more than 126 blocks. | |
| Too many alike | The game can't load a block with so many of its own kind around it. | |

### 2.6 What a block is called

The game has texts only for the 106 blocks it sells, in all six languages: *Road w/Pillar*, *Straße mit Pfeiler*. The other 208 have just the names of its files (`StandardCornerBasic2x2`), which nobody can read. So:

- **Sold blocks** have the game's own name, in the language chosen for names. *w/* and *Plat.* are written out: *with*, *Platform*.
- **All others get one of ours, in English,** made from the parts of the file's name by a short list of words: *Straight*, *Curve 2 x 2*, *S-curve left 3 x 2*, *Crossing*, *Slope up*. What a list has in common (*Standard*, *Platform*) is its heading and not in each name.
- The search finds a block by our name, the game's name in the chosen language and the file's name.

## 3. What fits here

The game has no list of which block goes with which; only its road painter knows four kinds of road. So we compare what the car drives on.

**How** (**built**, `tmds-core/src/build/fit.rs`): each block, in both forms and all turns, is cut at the borders of its cells. Every 2 units along a border the height of the ground is taken, and how steeply it meets the border. Two blocks fit where their heights are within 0.6 units over at least 8 units.

**Which borders are ends** the shapes don't tell: two roads side by side meet as well. The game's own tracks do. Wherever such a border is in one of its 123 tracks, something goes on there or not; if it does in 40 % of all cases, it is an end. Nearly all borders are below 20 % or above 60 %. What comes out is what one would say: a straight has two ends, a junction three, a crossing four, a start and a finish one, a tree none.
A block that is in no track counts as those that look like it.

**How well (measured)**, against every place where the 270 medal ghosts of the 90 races cross from one block to the next:

| | Stadium | Desert | Rally |
|---|---|---|---|
| The block that really comes next is offered | 1298 of 1345 | 1233 of 1279 | 862 of 863 |
| Blocks offered at one end, the middle case | 44 of 124 | 67 of 104 | 54 of 86 |
| Worked out once, out of the game's files | 0.04 s | 0.03 s | 0.02 s |
| Time for one end | 0.2 ms | 0.3 ms | 0.2 ms |

Those that are missing are the loop of the platforms and the sides of parking slopes, where no arrow is shown; **All blocks** has them. All times on this page are from this project's computer; a browser has not been measured.

**44 are too many to look through,** so the order matters. How often is the block that really comes next among the first ones?

| Order | First 5 | First 8 | First 12 |
|---|---|---|---|
| Smoothest first *(in the experiment)* | 22, 39, 21 % | 32, 50, 32 % | 42, 58, 47 % |
| Same folder first *(in the experiment)* | 22, 36, 23 % | 30, 49, 34 % | 39, 57, 48 % |
| As often as behind the same block in the game's other tracks | 46, 63, 51 % | 56, 70, 63 % | 67, 79, 74 % |
| **The same, and a little for blocks behind ends that look alike** | **46, 66, 53 %** | **60, 74, 65 %** | **71, 83, 78 %** |

(Stadium, Desert, Rally. The track in question was left out of the count.) The last line helps most where a block is rare.

- So the list has two parts: *The game's own tracks go on like this most often*, 8 of them, and *Also possible*, by kind: curves, slopes, jumps, checkpoints, finish. A second start comes last of all.
- **The count is made on the person's device** from their own game, and is in no file of ours. It counts which blocks are beside each other, and needs no ghosts.
- **It says what it is:** *Worked out from the shape of the road, not by the game.* It never forbids anything: jumps, walls and gaps are what makes tracks fun, and **All blocks** is beside it.
- **Limits:** it knows nothing of speed. A block that fits may still throw the car off.

## 4. Where a track lives

### 4.1 Beginnings

| | |
|---|---|
| **New track** | pick Stadium, Desert or Rally. It has a start block and its open end, so the first thing one sees is what fits |
| **Make a copy** | of a track that was built here: *My first track (copy)* |
| **The game's small example** (step 2) | the 11 blocks the game itself begins with |
| **A copy of a game track** (**built**) | *Build on this track* beside each race and platform track, *Copy as a track of your own* beside a puzzle, since the copy is a race and solves nothing ([more-tracks.md](more-tracks.md) 3.5). It is called *Copy of Stadium A1*, has the time of day, the laps and the kind of that track, and a hint `begun_from`. The layout is the very same until something is changed. **A drive that is kept stays with the track it was driven on,** the copy or the game's (`on` in the library's list). A ghost that comes as a file, on a race laid out like the game's, is taken to be of the game's; one in a puzzle is of no copy, and one on the copy of a puzzle not of the puzzle, as other rules hold there. As long as a copy is just as it was made, name included, the button opens that one again instead of making another; `begun_from` has the fingerprint for it. Only Rally D2 has 2 laps instead of 1, since the game's editor knows no multilap start with one |
| **A copy of one of your own from a save** (**built**) | the same, also of one without a start, which can't be driven. The save is never touched. It is called *Copy of a track from My save*: the name somebody has typed in the game is not taken over |

In the list of tracks, *Built here* is a part of **Your tracks**, above *Built in the game*, which has those from saves and says what one can do with them.

### 4.2 In the library

- **By itself:** a second after the last change, and at once before a test drive, when somebody leaves, or when the window is closed. *Kept on this device* says so; if it can't be kept, a warning says why, as for ghosts ([library.md](library.md) 3.3). In a browser the page asks before it is left while something is not stored.
- **A kind of its own,** `track`, with ids like `tf4`. An older version of the app leaves it alone and doesn't show it (library.md 7.4). **If somebody opens the file with an older one, that files it under `other`:** this version looks into those, and treats it as a track.
- **The list of the library never has the name of a track,** only *A track*, its environment and its number of blocks: a name can be personal, and the list goes into places where nobody expects one. The name is in the track's file, which is small and read at the start.
- **Recycle bin:** *Move to the bin* and *Put back* as for ghosts, with no new rule. Drives that were made on a track stay when it goes: in the list they say that it is in the recycle bin, and before it is deleted for good the question says how many there are. Only whole tracks go there. **An earlier state does not:** it is in the track (4.4).
- **A stop after any single write** leaves the state before it or after it, as for everything there (library.md 15.3): first the new bytes, then the list, then the old bytes go.
- With the box unticked a track is only open, and closing the window asks, as for a drive.
- **Into the bin goes the track as it is now:** it is stored first. If that can't be, the app asks: *"Hill" is not stored. Delete it for good?* On the page of the bin each has its name, read out of its file.
- **A game that is closed** takes no track with it: what is not stored yet is stored, or put aside, named before, and there again with the next game.
- **What could not be stored** is tried again when somebody comes back to the window, deletes something, or builds on, and the message says why it didn't work. If only another window was at the storage it is tried again by itself, without a word; and on closing everything is tried once more before anybody is asked.
- **The next day:** whoever closes the app while building goes on there the next time (`tracks.built`, library.md 7.6). Whoever has left the track before sees *Your tracks (1)*.
- **The window stays open** until the last change is stored, five seconds at most, and then asks. In a browser a tab that is hidden or closed puts it where the browser keeps it at once, and the next visit stores it (`library/left_tracks.rs`, `host/goes_tracks.rs`). With the box unticked nothing is put there, and the page asks before it is left. The place is emptied only when everything is stored, and one track that can't be opened keeps none of the others back: it is named once, and tried again with the next game.
- **Nothing is stored that could not be opened again:** each file is read before it takes the place of the old one. What a newer version has written in it comes back, times and states included. If there is no room for all, earlier states go first.

### 4.3 Two at once

- **Two windows with one track:** nobody's work is lost. The first one that stores has the track. The other one finds that it has changed since, and keeps its own as another track, *My first track (other window)*; it says so, and goes on there.
- **Programs build on a copy** (`build.copy`), or on a track they have made. In a track of the person's their edits are refused (`not_allowed`, `why`: `persons_track`) until the person lets them into **this** track; then its state is saved first (4.4). The question belongs to joining the open app, and comes with it.

### 4.4 The way back

- **Before the first change of a visit the state of the track is saved,** with the date. Five stay in its file, about 3.5 KB each. One that equals the newest is not saved again. **When one has to go, days count:** of several of one day one between the first and the newest goes, so that five short visits don't push out how it was yesterday; only if each has a day of its own, the oldest goes.
- **Going back saves what is there now** as well, unless it is on the list already. A visit begins when the track is opened. A visit without a change saves nothing.
- ***Go back to how it was before*** shows them: *Yesterday, 18:20, 14 blocks*. Choosing one is an edit like any other, with Ctrl+Z.
- The undo steps themselves end with the window, as everywhere.

### 4.5 The file

`name.tmdstrack` is JSON, and is the same in the library:

```json
{ "format": "tmds-track", "version": 1, "needs": 1, "id": "5f0c9a1be2d34477",
  "name": "My first track", "author": null, "changed": 1798120000,
  "environment": "stadium", "time_of_day": "day", "kind": "race", "laps": 1, "difficulty": "easy", "goals": null,
  "blocks": [["sta/0x04", 8, 0, 17, 0], ["sta/0x02", 8, 0, 16, 1]],
  "times": [{ "layout": "9c1e...", "kind": "race", "time_raw": 171622, "retries": 0,
              "drive": { "sim": 1, "skin": 0, "balloon": 0, "before": 0, "ahead": 255, "buttons": [[0, 170], [1, 2600]] } }],
  "before": [{ "when": 1798033600, "laps": 1, "blocks": [["sta/0x04", 8, 0, 17, 0]] }],
  "begun_from": null, "source": null }
```

- **`blocks`:** name, cell x, y, z, `rotation`, in the game's order. The name is the one of [commands.md](commands.md) 2, `sta/0x07`, always of the game's block. What stands there of one's own is in `wears` and `own` (9.3). **No model, picture or anything else of the game.**
- **`id`** is random and made once. With it a track is the same one after any change, and two new tracks with the same content are two. A copy gets a new one, and a shared file has none (4.6).
- **`times`:** the best of each layout and kind, by the fingerprint of the layout (5.4). So undo, or going back, finds the time again. 50 at most, the latest ones; those of the present layout and of the states in `before` are spared. **`not_in_one_go`** is there if it was not driven in one go: the bits of hunting's part 3 (1 went back, 16 step by step); one that nobody knows counts as such. **`drive`** is how it was driven: which buttons were held, and for how many updates. With the physics of version `sim` they give the whole drive again, to the last bit; a ghost's file is many times as large. Step 4 makes the author's ghost of it. If a file gets too large, these go first, the oldest before the others, then times, then earlier states. **What had to go is said.** Without blocks of one's own a file is never larger than 256 KB, as older versions read no more. What was driven with another version of the physics is driven again when there is a new time on that layout, and stays only if it still gives its time.
- **`goals`**, **`difficulty`**, **`changed`**, **`author`:** what the game's own form has ([custom-tracks.md](../formats/custom-tracks.md) 1.2), from the start, so that no track has to be guessed at later. `goals` as null are the author's time + 2, + 5, + 10 s. The app only writes `author` when somebody types one.
- **`author`** and **`source`** are kept if they are there, never made up. A track that was made out of one of Nations Forever has both: `source` says so, and which blocks were missing where ([tmnf-import.md](tmnf-import.md) 8).
- **Newer and older versions** as for projects ([session.md](session.md) 10): `needs` above ours is refused and said so; **fields that this version doesn't know are written back.** `needs` 2 is a solution of a puzzle, 3 the form for sharing (4.6), which is never stored, and 4 a track with blocks of one's own on it or in a state from before (9.3). A grid larger than 20 x 20 x 20 and more than 126 blocks get the next numbers, as they are built. **A file says the lowest number that can read it,** and not the version that wrote it: a plain track stays at 1. A larger file than today's limit needs a higher number as well: then this version says *newer*, and not *too large*.
- **Blocks of one's own** have another fingerprint, `tmds-layout-2`, that has a checksum of each such block: the same name with another shape is another track to drive on. `tmds-layout-1` ([studio-ghost.md](../formats/studio-ghost.md) 2.5) stays for tracks of the game's blocks only.
- **Read like anything from a stranger:** 1 MB at most (9.3), then every value within its limits, then the blocks against the person's own game; what is wrong refuses the file and names the block. Names go through the library's `rules::clean`.

### 4.6 Sharing: one file for a friend

**Built** (step 5): *Share it* under *More* in the builder makes the file; *Add file*, a drop and a phone's `+` open it. Code: `tmds-core/src/build/shared.rs` (what is the game's), `tmds-session/src/build/share.rs` (the form), `tmds-app/src/library/give.rs` and `viewers/track.rs`
(the two pages).

**The layout of a race is the game's.** A shared file must not carry it, whatever the track says of itself. So `begun_from` is only a hint for the person, and never decides anything.

**What is the game's is found by comparing,** when a file is made: with each of its 123 tracks, the small examples among them. For each of the four rotations, blocks of the same kind and turn vote for how far the track was moved; the most votes win. A block's place for that is the middle of what it fills, not its cell, which lies in another corner after a turn. The blocks that then are the same, in kind, place and turn, are the game's, if they are **16 or more, or 8 or more and at least a quarter of that track**. A copy of a copy, a copy that was moved or turned, and a file that has lost its `begun_from` come out the same.

**And again with the rest,** until nothing reaches the limit: a track cut in two, with the halves moved apart by different amounts, has two answers, and one comparison finds only the larger half. What was found is taken out, and what is left is compared with all 123 tracks anew, each of them whole, so that the same half put down twice is found twice. The quarter is always one of the whole game track. Each round takes out 8 blocks at least, so there are 15 rounds at most, and one for a small puzzle. No round finds what is not there: blocks that match in the rest match in the whole track too, so the limits below hold for every round.

**Three puzzles are smaller than any limit:** A1, A2 and B1 give 2, 4 and 6 blocks. So:

- **In a solution the blocks that the puzzle gives are always a run of that puzzle,** however few they are. Without its puzzle among the game's tracks no solution is written.
- **Elsewhere a track of the game with fewer than 8 blocks counts if all of it is there,** wherever it was moved to. The price: a track of one's own whose start and finish happen to stand to each other as in Puzzle A1 is said to go on from that, and is refused with fewer than 5 blocks besides.
- **With a block taken away such a small one is known by `begun_from`:** where the track says that it was begun from that puzzle, two of its blocks are enough. That is the only thing the hint does, and it only makes the rule stricter. A track that has lost it, and has only a part of one of these three, goes out as one's own.

**Measured** (2026-12-24, all 123 tracks, 2460 pairs of one environment, in a program that is not kept):

- **Two different tracks of the game share 13 blocks at most** after the best move and turn, nearly all of them 0 to 6. The only exception are Rally C2 and D2, with 52: one was evidently made from the other. So 16 is no chance, and nobody's own track is taken for the game's.
- **Nothing that is missed has more than 15 blocks of the game.** Of copies in which every block was kept with a chance of one in two, 111 of 123 are found, and the others have 7 or fewer blocks of the game's. With a quarter alone (first planned) copies of large tracks slipped through with 25 to 30 blocks.
- Six of the game's tracks have fewer than 12 blocks: what is kept of them is a start and a little road, and is not found.

**Measured again as built** (`tests/shared_corpus.rs`, which stays):

- Reading all 123 takes 4.5 ms, and finding, packing and putting together again at most 1.7 ms for a track.
- **All 123 tracks are found whole,** and none of their blocks goes out as one's own. The same with four blocks more, for the 121 that have room for them.
- In a solution of each of the 15 puzzles all given blocks are a run of it.
- **Of the 101 with 32 blocks or more, cut in two** with one half raised by a row, all 101 are found in both halves, with fewer than 8 blocks left.
- **Every block raised by 0, 1 or 2 rows by chance,** which cuts a track into three that lie in each other: 0 blocks are left of most tracks, and 15 at the very most, in three lots that are each below the limit.

**The form has only what was changed:**

```json
{ "format": "tmds-track", "version": 3, "needs": 3, "environment": "stadium", "kind": "race", "time_of_day": "day", "laps": 3, "layout": "77e0...",
  "from": [{ "track": "sta/easy/0", "moved": [2, 0, 0], "rotation": 0 }],
  "blocks": [[0, 0, 14], ["sta/0x07", 12, 0, 6, 0], [0, 15, 20], ["sta/0x02", 13, 0, 6, 1]],
  "name": "Hills", "author": "Jo", "ghosts": ["<base64>"], "own_blocks": ["<base64>"] }
```

- In `blocks`, three numbers are a run of a game track: which one of `from`, the first block in the game's order (Rally: every 57 first), how many. Five values are a block of one's own. **One after the other they are the list,** so the order is in it, too, and with it the numbers of checkpoints and the fingerprint.
- **`from`** can name the same track more than once, each time moved or turned differently: one entry for each round above that found something.
- **`needs` is 3 for this form.** It was to be 2, but solutions of puzzles took that number first ([more-tracks.md](more-tracks.md)). With 1 or 2, a version from before would take the runs for broken blocks and say *this track is damaged*, instead of *made with a newer version*. With blocks of one's own on the track it is 4 (9.6).
- **A track with nothing of the game in it, and without ghosts, is written in the plain form** with `needs` 1, or 2 for a solution, which older versions read.
- **It is never stored.** Whoever opens it gets a plain track, with a new id. A track of the library in this form is refused with `why`: `shared`.
- **What goes along is a list of what may,** not the stored file less something. Never: `id`, `before`, `times`, `changed`, `begun_from`, `source`, goals, and fields that this version doesn't know. `kind`, `time_of_day` and `difficulty` go out and come in with the words that this version knows, and no others: anything else could be somebody's own text. **Only if ticked, and nothing is ticked to begin with:** `name`, `author`, each ghost, each block of one's own. Without the track's name the file is called `Track_for_a_friend.tmdstrack`, since its own name would tell it.
- **`ghosts`** (10 at most) are whole ghost files that were driven on exactly this layout. The driver's name, the day, the track's layout and every part that this version doesn't know are taken out first (`tmds_sim::ghost::write_to_share`); the layout would bring back what is the game's. **Whose they are:** the page calls only those the person's that are known to be. Those of which nobody has said it stand apart, under *Nobody has said whose these are*; those out of a file or by a program are not offered. `build.export` refuses what is not known to be driven here or by the person (`not_yours`), unless `ghosts_of_others` says so, and its answer names them. **An unchanged copy that was kept as a run is the drive of whoever drove its original,** also if a program has made the copy; if the original is gone, nobody knows.
- **`own_blocks`** (4 at most) are `.tmdsblock` files, whole. A track has its own ones in it (9.6) and needs no such file; **a ghost does** if it was driven with one in place of the game's. The rule for sharing a block holds ([own-blocks.md](own-blocks.md) 1.1): nothing of the game found, all of it compared, and nobody wants to be asked first. **That holds for every block it is based on, too:** a change of somebody's block has no licence of its own, so what counts is what all makers before have said, and one who has said nothing has not said yes. **Its own licence may not allow more than any of theirs** (`Licence::may_follow`), and without one it only goes along if all of theirs are CC0 or CC-BY. The page says what goes along with it: its name, its maker, its licence, the day it was changed, and names, makers and licences of the blocks it is based on. As long as pictures can't be compared, no block with a look goes along. **A ghost whose block is not in the file says so on both sides,** with the game's block it stands for: the ghost itself holds the checksums.
- **How large:** a copy of Stadium A1 with six blocks more has 407 bytes with its name. A drive of 4 s straight on adds 4.3 KB, so about 65 KB for each minute; curves take more. 3 MB at most.

**Whoever opens it** puts it together from their own game and compares the result with `layout`. Another result is refused. (Another edition of the game may have other tracks.) **`layout` is compulsory in this form:** without it nobody would notice that it became another track.

- **Refused before anything is unpacked:** more than 3 MB; lists longer than they may be; a track that the game doesn't have, a number that is not in `from`, a run of no blocks or beyond the end of its track, a rotation above 3, laps outside 1 to 50, and **more than 126 blocks, counted from the lengths of the runs.** So a small file can't ask for a large list. **While unpacking:** a block that its move or turn takes out of the building area. Nothing is cut off or put right: a file is whole or refused.
- **A bad ghost or block is no reason to refuse the track.** It is left out, and the page says how many were.
- **First a page, then the track:** what it is called, who built it, what it goes on from, how many drives are in it. Nothing is stored before somebody presses *Open this track*. Without a game the page says to add one, and goes on by itself when it is there.
- **Then it is a track like any other:** shown as a race with the ghosts of the file, or in the builder if it lacks a start or a finish; stored in the library if the box says so. A ghost out of it counts as one from a file, so it is never *my best*. **If a track is laid out and driven like it already, that one is opened,** and nothing is there twice. Nothing is ever replaced.
- **One's own drive that comes back** in one's own file has lost its name and its day, so it is another file. It is known by its recording, which is compared with those in the library that could be the same.
- **A file is only saved when somebody presses the button.** If a ticked drive can't be read, or the ticks change while it is being read, nothing is saved, and the page says so.
- **What has become of it is said when the storage has answered,** not before: in the library, or open and not stored. **A storage that doesn't answer** is not waited for longer than anywhere else: after two seconds the app says what it waits for, and then opens the track without it.
- **It says so:** *This track goes on from Stadium A1. That part is not in the file: whoever opens it needs their own game, which has it.*

**The rest:**

- **What nobody has changed can't be shared:** if fewer than 5 blocks are one's own or taken away, the app says which race it is instead: *This is Stadium A1 as the game has it, but for 3 blocks.* **A solution of a puzzle** can be shared as soon as one block of one's own is placed.
- **A track from a save** that was not built by the person is somebody else's. The app can't know that; it asks nothing, and the form has no name of an author unless somebody types one.
- **A mirrored track of the game is still the game's** (decided by the owner, 2026-12-24). Four rotations don't find a mirrored copy, and it would go out whole. **So mirroring in the builder has to wait** until the four mirrored rotations are compared as well, and `from` has `"mirrored": true`.
- **By command:** `build.export` and `build.import` (5.3).

### 4.7 A copy of a save with the track in it

Step 6, which is being built on the branch `into-the-game` (`tmds-core`, `tmds`); the button for it comes here later. Never the person's own file. A new file is written beside it, with one free place filled, everything else the same byte for byte, and read again before anybody is told that it worked. The model has all that the packed form needs, in its order.
**That a built track fits is tested from step 1 on:** built tracks go through the game's own `trackLoaderPack` and are loaded by its race and its editor (6). What is missing is a writer of our own, compared with that one, and an emulator that loads the result.

## 5. How it fits in

### 5.1 The model

| Where | What |
|---|---|
| `tmds-core/src/build/` | `Layout`: 126 places, each a block or empty. The rules of 1 as plain functions: what a block fills, whether it can stand there, what it would replace. `fit.rs`: 3. No window, no session |
| `tmds-session/src/build/` | the tracks of the project, their commands, the open end that is chosen; the file (4.5) |
| `tmds-app/src/tracks/build/` | the panel, the hand, the camera, the words. A mode of the Tracks view, with the same picture |

In `tracks/mod.rs`, `app.rs` and `session.rs` only the lines that call these.

### 5.2 Undo

**A whole track is one value of the document** (`Part::Track(4)`): its blocks in their places, name, laps and the rest.

| | One value for the track | One for each block |
|---|---|---|
| Undo gives back | exactly the state from before, the order and so the fingerprint: its ghosts and its time are there again | the same, if nobody else was at it |
| Person and program at once | see below | works, but undoing one can put a block **into** another, which nothing would notice |
| Memory of a step | about 1.5 KB: 20,000 steps in the 32 MiB of a browser | about 0.1 KB |

**Undo goes back to a state of the track, whoever has changed it since.** The state before the person's last step was whole and sound, so it can always come back.

- If a program has built there since, that goes as well, and the app says so: *This also takes back 1 block by tmds mcp.* **Redo** brings back all of it, theirs too. So Ctrl+Z is never stuck.
- What it took back is not in the program's list any more: its `edit.undo` then takes back what it did before that.
- **A program never takes back what the person did:** for it that stays a `conflict`.
- This is a rule for tracks alone. Ghosts have many small values, and session.md 5 holds for them.
- **Making and opening a track is no step.** Undo ends at the state with which it was made or opened, and never makes a track vanish; that is the library's, with its bin.
- In the builder Ctrl+Z is about this track only. Elsewhere, if the last step was in a track, that track is opened instead, and the next Ctrl+Z takes the step back.

### 5.3 Commands

Everything a hand can do, as [commands.md](commands.md) 1 wants it. `build` is what a person calls it.

| Command | Kind | Parameters | Result, notes |
|---|---|---|---|
| `build.new` | R | `environment`, `name`?, `open`? | the id, `t4`. No step (5.2) |
| `build.copy` | R | `track`? or `of`?, `name`?, `open`? | the same, with the blocks of a track. `of`: a track of the game, `sta/easy/0`, or the one that is open, wherever it is from |
| `build.solve` | R | `puzzle`, `name`?, `open`? | a solution of a puzzle, `puz/easy/0`: the one that is there, or a new one ([more-tracks.md](more-tracks.md) 3) |
| `build.open`, `build.close` | V | `track` | which one is in the builder |
| `build.list` | Q | | the tracks of the project; names only with `names: true` |
| `build.get` | Q | `track`? | blocks, laps, what is missing, how many of 126 |
| `build.place` | E | `blocks`, `replace`?, `track`? | puts them one after the other, all or none. Without `replace` an overlap is the error `occupied`, which names what is there. The app's click sends it |
| `build.move` | E | `block`, `cell`?, `rotation`?, `replace`?, `track`? | |
| `build.wear` | E | `blocks`, `own`?, `track`? | a block of one's own in place of the game's, all or none; without `own` the game's again (9) |
| `build.remove` | E | `blocks`, `track`? | all or none |
| `build.clear` | E | `track`? | all of them; in a puzzle its own stay |
| `build.set` | E | `name`?, `laps`?, `track`? | later `kind`, `time_of_day`, `difficulty`, `goals` |
| `build.go_back` | E | `when`, `track`? | one of the states of 4.4 |
| `build.ends` | Q | `track`? | the open ends |
| `build.export` | Q | `to`, `track`?, `name`?, `author`?, `ghosts`?, `ghosts_of_others`?, `overwrite`? | the file for others (4.6), as `.tmdstrack` or in base64; `goes_on_from`, `not_yours`, `missing_blocks`. `why`: `the_games`, `empty`, `nothing_placed`, `other_layout`, `not_yours` |
| `build.import` | R | `from`, `name`?, `open`?, `with_ghosts`? | a track out of such a file: `track`, `is_new`, `goes_on_from`, `ghosts`, `left_out`. No step |
| `build.fits` | Q | `end`, `limit`?, `track`? | the blocks that go on there, with cell and rotation, the most likely first |

- **A block to put** is `{ "block": "sta/0x07", "cell": [12, 0, 6], "rotation": 0 }`, with `own` if one's own is to stand there: its name in `build.get`, or all of it as a track's file has it.
- **A block that is there** is named by what it is and its cell, `{ "block": "sta/0x07", "cell": [12, 0, 6] }`, never by its place in the list, which changes. If another one is there by now, or none, it is `not_found`, and nothing happens.
- Reasons are fixed words beside the sentence (`invalid`, `why`): `outside`, `too_high`, `only_ground`, `only_raised`, `too_many_alike`; and `too_large` for the 127th. In a puzzle also `given`, `on_given`, `used_up`, `not_in_stock`. With blocks of one's own `stands_for_another`, `own_block` (this game can't make it) and `own_blocks` (only the game's have room there).
- `occupied` is a new kind of error, code 1017, exit 7: `exists` is about files. Its `by` lists the blocks.
- Test drive is `drive.start`, as on every track; from here is the same with `place`: `{ "cell": [8, 0, 11], "rotation": 0 }`.
- **No command deletes a track.** That is the library's, and the person's.
- `track` can be left out for the one in the builder, or `last`.

### 5.4 Which track a ghost is of

- The **fingerprint** of the layout, as `more-tracks.md` 2 has it. Each change makes another track: older ghosts stay with the older layout, and say *Driven on another version of this track*. Undo brings them back.
- **Three names, each for its place:** `t4` in the project, counted with its ghosts and never used again; `tf4` in the library; and the random `id` in the file, which tells that both are the same track. `CustomSource` gets a third kind beside a slot and a packed file.

### 5.5 Drawing it again

| After each change | (measured) |
|---|---|
| Place all blocks, 40 to 62 of them | 0.5 to 1.3 ms; 0.05 to 0.2 ms once it is known which simple models exist |
| The ground to drive on, only for a test drive | 0.75 to 1.6 ms |
| Models | those that are loaded stay (`Stage::reuse`); a new block loads one |

So everything is simply made anew after each change: no second set of rules for a part of a track. **What the first use of a block costs (measured):** it is there in the very next picture.

| The longest frame when a block is picked for the first time | Desktop | Chrome, Edge |
|---|---|---|
| Of the 8 offered first, in all three environments | 3.1 to 3.6 ms | 1.1 to 2.5 ms (four of them, Stadium) |
| Of all that fit (44, 66, 55) | 3.9, 27, 14 ms | not measured |

So nothing is loaded ahead. (`how_long_a_new_block_takes` in `builder_tests.rs`, and `tests/browser/tracks.py`, on a computer with an RTX 5070 Ti.)

### 5.6 For the merges to come

**With hunting** (**merged**; the tests are `library/hunting_on_built_tests.rs`):

- **One place decides about closing:** drives and tracks are in one question, and the window waits for both in one way.
- **A test drive never gets to the hunt:** it is not stored there, and the line under the finish does not come up. Everything asks `Session::finished`, and `Wheel::is_test` says which it is. Only the finish of a puzzle's solution does, with its own card (`Wheel::solves`).
- **A library full of drives does not keep out a new track:** those that are stored by themselves leave 50 of the 1,000 places free.
- **A tab that goes leaves tracks behind by the same rule as drives:** the box is ticked, and that is known. Whether the storage takes anything just then is no matter.
- **"Close anyway" is said of a track as it is then.** Whoever builds on is asked again.
- **Nobody is raced in a test drive,** and no best comes onto the track meanwhile: *Against* is not in its bar.
- **Large drives do not take a small track's room** where a tab that goes puts things aside (`localStorage`): tracks go first.
- `not_in_one_go` on the wheel and the bits in `tmds_sim::ghost` are the same there, word for word.

**With joining:** a program's track is not stored, does not count as waiting to be, and does not become the person's because the game is closed.

- **Tracks that a program makes don't go into the person's library by themselves.** They are in the project, and the person decides.
- **A track that a program has made and the person has gone on with is the person's** from then on: it is stored like any of theirs, and the program needs to be let in again (4.3).

## 6. How it is checked

- **Against the game's code** (**built**, `tmds-oracle/tests/build_vs_game.rs`): random building through the game's own `TrackEditor::placeNewPiece`, `commitMove` and `EditorGrid`, and the same through ours. After each step the blocks, their slots, every cell and *full* are compared, and whether the block could stand there at all.
  **No difference** in 27,000 steps: 14,414 blocks put, 5,457 moved, 1,394 taken away, 7,733 replaced, 779 refused, 4,956 more because the track was full. The highest row is the same for all 314 blocks.
  - **Undo:** the game's gives back the same blocks (10,449 steps back and forth), but in whatever slots are free then. Ours gives back the slots, too.
  - **A full track** takes a block that replaces another here, and not in the game.
  - **45 and 57 in one column** (1.4) differed after 266 of about 6,000 steps in rounds of little else. Any other difference fails the test.
- **Fits a real save:** built tracks go through the game's own `trackLoaderPack`, and are loaded again by its race and its editor: the same blocks in the same order and cells.
- **What fits** (3): the two tables there are a test with the game's files, with lower bounds.
- **What is missing** (1.3) is compared with `TrackCheckScreen` already (`custom_core_vs_game.rs`), and is used as it is.
- **Without the game's files:** the rules on made-up shapes, undo down to nothing by a random test, damaged files, a stop after each write.
- **As a person:** a recorded walk through the first step at desktop size and at 390 points (`library/built_walk.rs`, its texts beside it): a track with a start, a curve and a finish; driven; closed; found again.
- **In real browsers** (`tests/browser/tracks.py`): the same with clicks and keys, and the page goes right after a change, before that is stored. The next page has it, and so has the browser when it is started again.

## 7. Steps

| | Step | One can | New for the person |
|---|---|---|---|
| **1** | **Build, drive, find it again** | place, turn, raise, take away, replace; what fits; all blocks and search; undo and redo; what is missing; six blocks near the car; laps; drive from the start; kept, bin; make a copy; go back to how it was before | a track of one's own |
| **2** | **Begin with something** | copy a game track, the game's example or a track from a save; pick up and move; **From here** | change a track one knows |
| **3** | **Faster** | draw a road by dragging; select several: move, copy, turn, mirror, paste | large tracks |
| **4** | **Goals and tries** | the author's time and medals as in the game (+2, +5, +10 s); platform as a kind; time of day; ghosts of older versions | hunting on a track of one's own |
| **5** | **Share** (built) | a file in the form of 4.6 | others drive it |
| **6** | **Into the game** | a copy of a save with the track in it, tried in an emulator | the real console |
| **7** | **Blocks of one's own** (9; begun) | build with a hill out of the block editor | what nobody else has |

Puzzles with their stock of blocks (`more-tracks.md` 3) can follow after step 2.

**Why 1 is the smallest one that is fun:** without *what fits*, a beginner turns blocks until they give up. Without driving it is a drawing program. Without keeping, nobody builds a second track. Everything else can wait.

**Order inside step 1:** the rules with their comparison (**built**); *what fits*; the model and the file; session and commands; library; the picture, the panel and the hand; test drive; the walk.

**It needs from others:** driving by touch, which is being built: until then a test drive on a phone needs a keyboard or a gamepad, and says so.

## 8. Decided

| | Question | Answer |
|---|---|---|
| 1 | Overlaps: replace as the game does, or refuse? | **Replace,** and show it before the click |
| 2 | Blocks the game sells, and its two budgets | **Only told,** in the details. Both end in the game itself once everything is unlocked, and a finished track races without them |
| 3 | What a new track begins with | **A start block.** Asked of the owner once more: an empty field, or a game track? Until then this stands, and step 2 follows directly |
| 4 | More than 126 blocks, for this app only? | **Not in M21.** Every track built here fits the real game, without a switch that somebody has to understand |
| 5 | Does undo bring the author's time back? | **Yes:** the layout is the very same one |
| 6 | Sharing a copy of a game track | **Only the changes** (4.6) |
| 7 | Driving on own tracks | **From m9** |

**After the review,** before anything was built on it: undo goes back to a state, whoever made it (5.2); a way back over visits already in step 1 (4.4); two windows, and programs on a copy (4.3); ids of three kinds (5.4); a block is named by what it is and its cell (5.3); names like `sta/0x07`, `rotation`, `occupied`, lists (5.3); times as a list, and all of the game's own fields in the file from the start (4.5); sharing compares with the game's tracks and never believes a file (4.6).

## 9. Blocks of one's own in the builder (decided; steps A and B are built)

*I made a hill, now I want to build with it.* It is way 2 of [own-blocks.md](own-blocks.md) 3: beside the game's block, at other places of the same track. The blocks come from the block editor (`block-editor.md`, on its own branch). **(read)** is from the code or those pages, **(?)** is a guess.

**Built** (step A): what a track carries (`tmds-core/src/build/own.rs`), which block stands where (`Block::own`, `Layout`), the fingerprint out of the checksums (`TrackLayout::of_layout`), the file with `needs` 4, states from before, undo, the
commands (`build.wear`, `own` in `build.place` and `build.get`), and the app's test drive, race and *Watch* over the track's own blocks. **In the window** all of 9.1, 9.4 and 9.5, as 9.11 says.

**In short**

- **One's own stand beside the game's,** each where somebody puts it. *Everywhere* is a button and not the rule.
- **A track carries its own blocks with it,** as what was done to them: the recipe, below 1 KB. So a block can be changed or deleted, and no track breaks.
- **A block that changes changes no track.** The builder says that there is a newer one, and one click takes it.
- **First step:** the hills that the editor makes today, in a row of their own, put down, driven on and stored. Not shared and not in the real game yet, and the app says so.

### 9.1 Where one finds them

- ***Yours*, the first of the kinds under *All blocks*,** with a picture and the name of each. Only those of the track's environment. If there is none: *You have none yet*, and the way into the editor.
- **In *Fits here* right behind the block it was made from.** That is where a beginner looks, and nobody has to know of *Yours*.
- **From the track itself:** a block is chosen, *Change this block* leads into the editor, and *Back* puts the hill in its place: **there, and nowhere else.** That is the shortest way: no list, no name. *Everywhere on this track* stands beside it for whoever wants that. All of it is one step for undo.
- Those on the track are under *Only blocks in use*, also if the library has lost them.
- **In a puzzle there are none:** it is solved with its own stock. The row is not there.

### 9.2 Beside the game's, or instead of it everywhere?

**Beside.** The rules for it are decided and permanent: kinds, neighbours, names, fingerprint ([own-blocks.md](own-blocks.md) 3.1, 4.1).

| | In place of it everywhere | **Beside it** |
|---|---|---|
| Built | for the open track (*Use it on a track*) | in the core: `Wears` says for each piece what it wears **(read)** |
| Against the real game | 43 drives | 6 drives over both cases, no difference ([own-blocks.md](own-blocks.md) 7.7) |
| In a copy for the DS | offered by command | works in melonDS (driven in the editor, saved, raced), not offered. **Not seen:** the block taken from the bar by hand, a save with it in a game without it, a drive into a shared pillar |

- **Footprint, role, height and pillars are the game's block's.** So the rules of 1 hold as they are, and so does what counts as start, checkpoint or finish.
- **What fits** is taken from the game's block as long as all ends are shut: then every end lies where it lay. An open end or a larger change needs the block's own shape in `fit.rs` (9.8, step D).
- **Nine alike that touch** (*the game can't load that*) are counted by kind, as the race does.
- **At most 32 different ones on a track** ([own-blocks.md](own-blocks.md) 1).
- **Some of Rally's raised blocks share pillars:** where such a one stands beside another, the line says that a car can drive through one of them.
- **The window's *Use it on a track* goes on,** and only on pieces that wear nothing: the core does so already **(read)**. In the builder it does nothing, as today: only the track says there what stands where.

### 9.3 What the track keeps

**Two ways:** point at the block in the library, or carry it. **Carry it.** Pointing needs a library that never lets go of a version while any track, earlier state or track in the bin needs it, and a file for a friend would need the block besides.

**What is carried is the recipe, and not the shape.** The rules by which a recipe becomes a shape never change, and the shape is compared with its checksum (`Recipe::make`, `made` **(read)**). A hill's recipe is some hundred bytes. There is nothing of the game in it. The shape would be 2 to 18 KB, and made from the game's.

```json
{ "format": "tmds-track", "version": 4, "needs": 4,
  "blocks": [["sta/0x04", 8, 0, 17, 0], ["sta/0x02", 8, 0, 16, 0], ["sta/0x02", 8, 0, 15, 0]],
  "wears": [[1, 1, 0]],
  "own": [{ "stands_for": "sta/0x02", "ground": "9c1e...", "raised": "77e0...", "recipe": { "rule": 1, "...": "..." },
            "id": "5f0c9a1be2d34477", "revision": 7, "name": "Small hill", "author": null, "licence": null, "based_on": null }] }
```

- **`wears`:** from which place in `blocks`, how many, which of `own`. **`blocks` stays as it is,** with the game's names. `["own/1", 8, 0, 16, 1]` instead would do here, but not in a shared file: there most blocks are runs of a game track, and a hill in a run would have to say its place, which is the game's (9.6). One form for both is better.
- **Each state in `before` has its own `wears`.** `own` has all versions that the track or one of its states still needs. What none needs goes with the next writing. **A state that this version can't read names its blocks by their places in `own`:** as long as there is one, the whole list stays as it was, and new ones come behind it.
- **In the program a block is known by a checksum of all that is carried,** and not by a number: so it is the same one in each state and each track, and undo, comparing and copying need no rule of their own.
- **Two with the same shapes are one kind** wherever a car is concerned, whatever they are called: a new name makes no other track.
- **Room:** a file has 1 MB at most. 128 KB are for the own blocks of the track, as many for those of each of the five states, and 256 KB for all else, as before. So nothing ever has to go for a hill: an edit that needs more is refused. A hill on one cell takes 0.5 to 2 KB, so 32 of them always fit; of the largest blocks tried (8 KB) it is 16. **Why not more:** a browser on a phone has 5 MB for all that is not stored yet when its tab goes, and a shared file 3 MB with its ghosts.
- **What needs a higher number than 4:** any block without a recipe of today's kind, in the track or in one of its states: a shape or a look in the file, another base than a block of the game, other fields in the recipe, a later rule. Otherwise this version would take it for damaged, or drop it from the states that it can read. A later rule it knows as newer in any case.
- **Where a road ends is not in it,** though a recipe can say so: the heights say it, and there it can be any text.
- **A state that a drive was made on is kept when the track changes,** also in the middle of a visit, and not only for hills: without it nobody could watch that drive any more. It stays within the five: those without a drive go first, and the newest never.
- **32 different ones at most** on a track. One whose checksums this game doesn't reach, or that a newer version has written, refuses the track, and nothing is written over it.
- **`needs` 4 only as long as something is in `own`.** Without any, the file is as today, and older versions read it.
- **Who made it goes along:** author, licence and `based_on` are for sharing (9.6).
- **The look** is the game's block, lifted by the recipe: `LiftedBase` makes it, and nothing has to be stored. Blocks with a look or a shape from Blender have no such recipe; they come in step C, with the shape in the file and its look out of the library.
- **Times** hang on the fingerprint, which has the shapes in it (`tmds-layout-2`). Nothing changes in how they are kept.

### 9.4 When the block changes, or goes

| Somebody | The track | Drives and times |
|---|---|---|
| **changes the block** | stays as it was. A line says *Small hill has changed since. Use the new one here?* with how often it stands there. Yes is one step for undo | the old ones belong to the state before, and are there again with undo or *Go back* |
| changes only its name | as before; the new name is shown as long as the block is in the library | count |
| **goes into the editor from this track** | gets the new one at once, with *Back*. Not with each pull: the editor stores a version a second, the track takes the last one | as above |
| **deletes the block** | nothing happens. It is still under *Only blocks in use* and can be put down again | stay, and can be watched on this track. The question before deleting leaves them out |
| gets a block from a friend's track | the track has it. It is not in the library by itself; *Keep this block* puts it there | |

**Known by `id`:** same `id`, another shape, higher `revision`: that is the newer one. **By the checksums** it is told what is driven on; `id` and `revision` never decide that.

### 9.5 Test drive, race and ghosts

- **Test drive, *From here* and *Race it* go over the track's own blocks,** and show them. *Use it on a track* counts for none of it in the builder: only the track says there what stands where.
- **Ghosts find it by the layout,** and the track has the shapes. So watching asks the track before the library.
- **A copy for *Build on this track*,** which has the game's blocks today, keeps the own ones.

### 9.6 Sharing

**Built** (step B): the form in `tmds-core/src/build/shared.rs` and `tmds-session/src/build/share.rs`, what of a block goes along in `Carried::to_give`, the pages in `library/give.rs` and `viewers/track.rs`.

**The rule of 4.6 holds, and the recipe makes it possible at all.** A block out of the editor is made from the game's, and as a file it can never go along: *it was made from something of the game*. Its recipe has nothing of the game in it, and the friend's own game makes the block. Another result than the checksum is refused.

```json
{ "format": "tmds-track", "version": 4, "needs": 4, "from": [{ "track": "sta/easy/0", "moved": [0, 0, 0], "rotation": 0 }],
  "blocks": [[0, 0, 41]], "wears": [[3, 2, 0], [9, 3, 0]],
  "own": [{ "stands_for": "sta/0x02", "ground": "9c1e...", "raised": "77e0...", "recipe": { "version": 1, "rule": 1, "base": "sta/0x02", "cells": [1, 1], "heights": [["..."]] },
            "id": "5f0c9a1be2d34477", "revision": 7, "name": "Block from a friend", "author": null, "licence": null, "based_on": null }] }
```

- **What is the game's is compared with the game's blocks in place of one's own.** Otherwise a copy of Stadium A1 with hills would go out as somebody's own track. In the file the blocks are runs, and `wears` says which places of the whole list wear what, those in runs included.
- **What goes along of a block is put together out of what may** (`Carried::to_give`), and is not the block less something: the game's block that it stands for, how high its points are pulled, its grounds and holes, two checksums, `id` and `revision`, and what its makers have said.
  Fields that this version doesn't know do not go, in the plain form neither. A recipe with something unknown in it keeps the track here: nobody could say what that is.
- **Each place that wears one counts as changed.** So Stadium A1 with five hills can be shared, though all of its blocks stand where the game has them. The file has none of them. With four it is still Stadium A1, and the page says so.
- **What blocks are called, and who has made them, goes along only if ticked,** as every name. Without that they are called *Block from a friend*.
- **Whoever wants to be asked is asked** (`makers_allow`, the one rule for a block's file as well): licence and `based_on`. Then the track stays here, since without the block it would be another one, and the page says for which block and why. **Whoever has given a licence, or is a maker before, is
  named in any case,** and the page shows with what.
- **`id` and `revision` go along always:** so a newer version from the same friend is known as one (9.4). They are made by chance and say nothing of anybody; two files with one block can be told to be from one hand.
- **A block whose shape is in the track** (step C) goes along only under the rule for files, or not at all. Then the track can't be shared, and the page says which block it is.
- **A drive needs no file of a block that is on the track.** It was driven there only if the whole layout is the same: other hills in the same places are another track.
- **The friend's page** names each block, its maker and its licence, and in how many places it stands. ***Keep this block*** puts it into their library, there and under *More* in the builder, where it stands as long as the library doesn't have it. If another block there has its id, it gets one of its own.
- **Refused:** what a stranger's file says of a block is read as in a track's own file (9.3); a place that wears two, a block that stands nowhere, and more than 32 are *damaged*; a shape that this game doesn't make is `own_block`. With `needs` 3 nobody looks for blocks, and then the layout is another one.
- **Checked by** `share_own_tests.rs` (each field of such a file is on a list, down to the last value) and `tmds-core/tests/own_in_a_track.rs`: all races and platform tracks of the game with 874 blocks changed by chance have no block of the game in the file, only runs, and come out the same. All blocks
  of one track take 22 KB at most.

### 9.7 Older versions, and the real DS

- **Older versions** say *made with a newer version of TMDS Studio*, leave the track where it is and change nothing in it. Those from before tracks could be shared as files don't take the file at all. An exported library brings it in; there it waits for the newer version. **Nobody shows it without its hills:** that is what `needs` is for.
- **Another tab with an older version** shows the track as one it can't read, and writes nothing over it.
- **For the real DS there are three ways,** the best first:
  1. **Every block of that number wears the same one:** a copy with the block replaced, as `into-game` does today. The save opens everywhere, with the game's block in it.
  2. **Some of them:** the hill takes the number of a block that no track of the game has, with the same footprint: Stadium 7, Desert 13, Rally 4 at most. The builder writes that number into the save. A game without the copy shows the old block and says nothing.
  3. **A number of its own.** Second, as decided: only once the emulator has shown what a game without it does with such a save.
- **Way 1 is built:** *More, Into the real game* makes the copy of the save and that of the game together ([into-the-game.md](into-the-game.md) 6.3). Where one number has several blocks on the track, the person chooses. `tmds saves add-track --track` refuses such a track and names that page.
- **Painted blocks look right there:** their looks are made out of the recipe, near and far.

### 9.8 Steps

| | Step | One can | Blocks |
|---|---|---|---|
| **A** | **Build with my hill** | take it from *Yours*, *Fits here* or the track itself; put it beside the game's; test drive, race, ghosts; find it again; take the newer one | what the editor makes today: one cell, no role, a recipe that is understood, borders level |
| **B** | **Share it** | give the track to a friend, and take one | the same |
| **C** | From elsewhere | build with blocks from Blender and from friends | a shape or a look of its own, in the file |
| **D** | Any block | open ends, larger blocks, starts and checkpoints | the shape decides what fits |
| **E** | Into the real game | way 1 of 9.7 (built); way 2 is still open | what is built with today |

**Why A is the smallest that is worth something:** without the test drive over the hill it is a toy, and without storing nobody does it twice. Without sharing it still is what somebody has wished for. B follows directly, since the file is made for it from the start.

**What A needs here** (built): `Block` says which of the track's own blocks stands there. With it undo, comparing and *is it still there* are right by themselves. Then `BlockKit::packed`, `fingerprint`, `source`, the check for nine alike, the file, and the picture and hand in the builder. `find` of 4.6 has to compare without the number from the first day on, though it is only asked in B.

**Measured** (`tests/own_in_a_track.rs`; every race and platform track of the game with blocks changed by chance, 874 of them): the fingerprint out of the checksums is always that of the placed track; making a block takes 0.7 ms, and 8 ms at most; the largest one is 8 KB in the file.

**Checked by:** the same track placed by `wearing` in place of all and by the builder has the same fingerprint; a drive on hill and straight side by side against the traces of 7.7; undo to nothing by the random test, with own blocks in it; a damaged or strange recipe in a file; a walk at 1280 and at 390 points: straight, *Change this block*, *Hill*, *Back*, *Test drive*.

### 9.9 Needed from others

**From the author of the block editor:**

1. A way in and out for the builder: open the editor on *this block of this track*, and with *Back* the whole `BlockFile` as it is then. If nothing was changed: that.
2. A call that says for a recipe whether all borders are level. By the heights; what the recipe says of open ends is only a word.
3. A picture for the list, of the same kind as the game's blocks have. `LiftedBase::model` is there; is it quick enough for a row of them in a browser **(?)**?
4. That rule 1 stays, for grounds and holes as well. This is written there already, and from A on tracks hang on it too.

**From the author of `own-blocks`:**

1. `TrackLayout::of_blocks` with who wears what, and a way to place a built track with `Wears`: `CustomTrack::load_wearing` does it already, but is private.
2. The blocks of the library with their recipes, for the row, and a word when that list changes.
3. *Watch* asks the track for its shapes before the library. And *3 drives lose it* leaves out those whose track carries the block.
4. In [own-blocks.md](own-blocks.md) 3: `wears` instead of `["own/1", ...]`, if question 1 is a yes.

**Not needed:** a list of which tracks use which block, and any rule about old versions in the library because of tracks.

### 9.10 Questions (all three decided as proposed)

| | Question | Proposed |
|---|---|---|
| 1 | **Does a track carry the recipe of its own blocks, or only point at the library?** | Carry it. Changing, deleting, two windows, export and sharing then need no rule of their own |
| 2 | **Does *Back* from the editor change the one block somebody chose, or all of that kind on the track?** | The one. *Everywhere on this track* is a button beside it. Whoever wants a hill wants it in one place, and all at once is undone less easily by eye |
| 3 | **May a copy of a game track be shared if only its hills are new?** | Yes, from five places on. Nothing of the game's layout is in the file, and it is another track to drive on |

### 9.11 The window, as built

- **The looks belong to the stage** (`tracks/hills.rs`, `Stage::worn`), and not to the picture: a stage that is still being loaded has other pieces and perhaps another light. So the builder, the test drive, a race at each time of day and a film of it have
  them by one way. What was made is kept by the block's key, its height and the light; the hand moves without anything being made again. In the hand a hill can be seen through, as the game's blocks (`InPlace::held`).
- **If a look can't be drawn, that is said over the picture:** *A block of your own can't be drawn here, so the game's flat one is shown in its place. Cars drive on yours all the same.*
- **What the library has** the app tells the view (`SourceView::your_blocks`, `library/yours.rs`): each file is read once, and only while a track is in the builder. What has just come out of the editor is in the list at once, also where nothing is stored
  (`build/yours.rs`).
- **The pictures in the list** are the model by day on white, as the game's are, **and twice as high as it is:** else nobody could tell a hill of 1 m from a straight. One is made in each frame, and only of what is in view.
- ***Yours* has all of the environment's, also those that can't be put down yet:** they are grey, and say why. Those are blocks with an open end (`BlockKit::has_open_end`, by the editor's `ends_of`), with more than one cell or a role, from another program, or
  from a newer version. *Fits here* has only those that can be put down.
- **A hill has four turns** where a straight has two: one side can be steeper.
- ***Change this block* opens what stands there:** the block of the library if that is still the same, else the track's own as a new block (`Carried::file`); for the game's block a new one. **Whoever makes it flat has the game's block again.**
- **The way into the editor and back is one step** (`Session::settle_block`): undo then goes on with the track, and does not stop at each point that was pulled.
- **A block that could not be stored** goes onto the track all the same.
- ***Everywhere on this track*** is beside *Change this block* as long as the chosen block is one's own and others of its kind are not the same.
- **From wherever somebody has gone to change a block,** undo is about their track again once they are back at it, by the button and by the key. (Before, the key led into the block first, and the button was grey meanwhile.)
- **How long it takes** (measured, release, a fast computer with Vulkan; `thirty_two_different_hills_are_there_at_once`): a track with 32 different hills opens in 15 to 17 ms, half painted in 16 to 18, with 32 straights in 7. All of it is there in the first picture, and nothing flat is seen before. To drive on they are made in 13 to
  18 ms, once, when the library brings the track. **In a browser (estimated, not measured):** by the 1.4 that the simulation takes longer there, some 50 ms for both together on such a computer, and a quarter of a second on a phone, if that takes five times as long. The window stands still for that long.
- **The question about a newer one** takes the place of the sentence below the picture, with *Use it here* and *Leave it*. Whoever has left it is asked again when there is a still newer one, or the next time the toolkit is opened.
- **What is in the hand goes along with the track** when its blocks get a newer one, another one everywhere, or are made flat, and back with undo; as long as the old one still stands somewhere it stays in the hand. One that is on the track no more can still be put down.
- **A track as a 3D model** has the game's flat blocks in place of one's own, and its card says so.
- **Checked by** `build/yours_tests.rs` (seen pixel by pixel on the track, in the hand, in a test drive, in a race at each time of day, and for a film; 390, 360, 844 and 667 points) and `library/own_on_built_tests.rs` (the whole way through the library).
