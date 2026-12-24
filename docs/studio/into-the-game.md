# A track of one's own into the real game

M21, step 6: a copy of the person's save with their track in it. What the game stores, how the copy is made, and what it would not take.
`file:line` is the decompilation, except where a file of this repository is named. **(measured)** was tried in the real game in an emulator, with made-up saves.

**State (2026-12-24):** packing and the copy are built in `tmds-core` and proven against the game's own code (7), and so are the figure for the memory (3.2) and the command line (6). Not built yet: the button, which waits for a review of everything that writes a save (6.1).

**In short**

- **Yes, it works (measured).** Four tracks packed by us were in the game's lists with their names, goals and dates. One was raced: 3334 steps, no value different from the same track built in the game itself. Two were opened in the game's editor and saved there again; what we read back then was the same track, but for the author and the date, which the game sets itself.
- **The person's file is never written.** The result is a new file beside it.
- **All other bytes stay.** The game's own code, given the same track, writes exactly the same save.

## 1. What is stored

The form is [custom-tracks.md](../formats/custom-tracks.md) §1.2, written as `trackLoaderPack` does (`src/overlay2/ov002_track_loader.cpp:196-252`). `NewTrack` has what a person decides, `NewTrack::pack` makes the bytes.

| Field | From us | Why so |
|---|---|---|
| **Name** | 1 to 10 characters of the game's keyboard: digits, `A` to `Z`, `' ! , . ?`, space, 25 accented letters and signs | `FileNameEntryScreen` takes 10, though 11 would fit. No lower case, no hyphen. It takes spaces at both ends away, and so must we |
| | not one that the save has already | the game refuses that, too (`onItemChosen`) |
| **Behind a name** | zeros | the game leaves bytes of other names there; ours holds nothing of anybody |
| **Author** | the same letters, or empty | whoever saves the track in the game's editor becomes its author: `saveTrack` puts the profile's name there **(measured)** |
| **Laps** | 1 to 50 | the editor offers 2 to 50 for a multilap start and sets 1 for any other |
| **Kind** | race or platform | |
| **Difficulty** | practice to extreme | a label only |
| **Date** | the person's clock, the hour twice | the packer writes the hour where the second should be |
| **Goals of a race** | the author's time, then gold, silver, bronze: + 2, + 5, + 10 s, or what the person has set, in this order | `setAuthorTime`; nobody works them out again |
| **Goals of platform** | the same with retries: + 1, + 2, + 3, the author's 250 at most | `setAuthorRetries` |
| **Not driven yet** | times 0, retries 255 | then the game lists it **only in its editor (measured)**. That is right: there one drives it to the finish, and it is raced from then on |
| **Blocks** | 1 to 126: number, turn, cell, in their order; in Rally every 57 first | the 127th would be lost in the editor. The game's editor puts the 57 first when it opens a track, and the race does so every time; done beforehand, the track stays the same |

**The author's time comes from a test drive here.** The physics is the game's, so the time could have been driven there. It only goes with a track that has everything ([custom-tracks.md](../formats/custom-tracks.md) §5): a time says to the game that somebody has reached the finish. If something is missing, the track goes as *not driven yet*, whatever the file says.

### 1.1 What else in a save knows about tracks

| | | In the copy |
|---|---|---|
| **The list of sizes** | 60 x 10 bits, 0 for a free place | the only table that changes, with its check value |
| **Both copies of a place** | the packed track and its check value | both are written, as by the game |
| "A track has been saved" | a bit in the profile's progress; it opens *Puzzle* in the menu | **stays.** It is a thing one plays for. It comes by itself when one saves in the game |
| Coppers, medals, records | | stay; own tracks leave no records |
| Blocks from the shop | | stay. Nobody asks for them when a track is raced or opened, only when a block is picked |

The tracks belong to the cartridge, not to a profile: all three see them.

### 1.2 The files

| | |
|---|---|
| `.sav`, 65 536 bytes | as it is |
| Longer (flash cards, 512 KB) | the first 65 536 bytes are the save; what follows stays, whatever it is |
| `.dsv` of DeSmuME | the same, with its end untouched |
| **Shorter** | DeSmuME's file can have 8 KB until the first track is saved. It has to grow to the whole chip: filled with `FF`, as DeSmuME does it, and with the end DeSmuME writes then (its source, `mc.cpp`, `ensure`). A short `.sav` grows as well |
| An end that looks like DeSmuME's and does not fit | refused |
| no$gba, Action Replay, anything else | refused, with the sentence the reader has for it |

There is only one version of the save's form, and nothing in it says so. A save from a European cartridge probably has the same ([save.md](../formats/save.md) §9.4). It counts as one if all ten check values are right, and those are at fixed places.

### 1.3 Which save is not touched

- **A damaged one,** if only one of ten check values is wrong. The game would reset it with everything in it, the new track included. The person is told to keep a copy.
- **One with a damaged track,** if its first copy is bad. The game repairs that when it starts, and has a mistake there: with a free place in front it can write the repair over another track (save.md §3.3). *Ours could be that one.* A bad **second** copy does no harm; the game does not look at it.
- **A full one:** all 60 places taken. Then a track can be replaced.

## 2. The copy

`SaveCopy::open(file)`, then `add`, `replace`, `remove` as often as one likes, then `finish()`, which gives the new file.

1. **The free place** is the first one, where the game itself would put it. `add` says which.
2. Only the list and the two copies of that place are written. Where a longer track was before, its end stays behind the new one, as in the game.
3. **Before anything is given out** the result is read by our own reader and compared:
   - the new place holds the track with every field, twice, with good check values;
   - every other place holds what it held;
   - no byte is different but those of the list, of the changed places, and what the file grew by.

   If one of these fails there is no file, but an error.
4. Whoever writes the file (the command line, the app) makes a **new** one: never over anything that is there, and says so after reading it back from the disk.

### 2.1 What the person is told

> **Your save stays as it is.** This makes a second file with your track in it. **Make a copy of your own save first** all the same: what you do in the game with the new file is only in the new file.

Then, for what they have. The game has to be closed meanwhile: a program that is running would write its own save over the new one.

| | |
|---|---|
| **melonDS** | Put the new file where the old one is and give it its name: that of the game with `.sav`. It is beside the game unless the settings name another folder |
| **DeSmuME** | *File > Import Backup Memory*, and pick the new file. Or as above, with `.dsv` |
| **Flash card** | Put it on the card in place of the old one, with its name |
| **A real cartridge** | Needs a device or a program that writes the cartridge's save. Not tried by us |

*In the game:* **Solo > Custom**. If you haven't driven the track to the finish here: **Editor > Load**, touch the flag, reach the finish, and save it.

Only melonDS was tried. DeSmuME's part is from its source, the flash card's from what others write.

## 3. What the game would not take

| | Then |
|---|---|
| No blocks, more than 126, a block outside the grid or turned too often, number 0 | refused, with the block |
| A number that is not in the environment's catalog, a footprint outside the grid | refused, as when a track is opened (`CustomTrack::load`). **It needs the person's game,** and the game would crash |
| Name too long, empty, with other letters, taken | refused; a fitting one is offered: `GameName::suggest`, `GameName::numbered` |
| Two starts, no finish and so on | goes, as *not driven yet*: the game says it itself when one touches the flag |
| **No start** | the same. It would even load in a race, only nobody could finish it |
| More than nine of one kind around one block | refused: the game reads through a null pointer there ([custom-tracks.md](../formats/custom-tracks.md) §5.1) |
| Six blocks near the car | the builder's hint is enough |
| **Too much to load** | **a warning** (3.2) |

### 3.1 Memory: what happens (measured)

Everything comes from one block of 2 822 208 bytes, and the function that hands it out does not look whether there is any left (`func_02077218`, `src/core/game_allocator.cpp`). `moreCoreUsed` was larger than `moreCoreBlockSize` in all 32 tracks that froze while they were loaded. The allocator then writes behind the block, where the ARM9 may not write, and the console stands still.

- **Loading is not all.** The results after the finish need 8 KB more. One track is loaded and hangs at the finish.
- So `moreCoreUsed` may be **2 816 064** at most after loading.
- The editor needs less to open a track and about 40 KB more for the test drive than for that.

### 3.2 A figure beforehand

`Placement::game_memory` tells how many KB are likely left at the finish, from the environment, the files of the kinds of blocks, and the numbers of blocks and pillars. How it was made, from
113 measured tracks: [custom-tracks.md](../formats/custom-tracks.md) §5.1.

- **Less than 40 KB left:** *This track may be too much for the original game: it can freeze, also at the finish.* What helps: fewer **kinds** of blocks. More of the same kind hardly matter.
- **It never forbids.** The person has a copy, and a console that stands still is switched off and on.
- The game's own 123 tracks are far from it.

## 4. Out again, instead, several

- **Taking out:** `remove` sets the size to 0, as the game does. The track's bytes stay in the file until another one takes the place. *Whoever gives their save to others should know that*; it is the same with a track deleted in the game.
- **Replacing:** in the same place. The name may stay the same, or be one that no other track has.
- **The builder knows its own.** After a change the person wants the *same* track renewed, not a second one. The copy cannot tell by itself; a name is not enough, since the track may have been changed in the game. So the app asks: *A track called MY TRACK is in this save already (place 4, 18 blocks, 24 December). Put yours in its place, or beside it as MY TRACK 2?* Nothing is chosen beforehand.
- **Several at once:** `add` for each, one `finish`. All or none: if one is refused there is no file, and it is said which.
- **From one save into another:** the same way, since a track that was read can be packed again. Then the other person's name goes with it as the author. The app asks whether it should.

## 5. Later, only ideas

- **Straight onto a console.** The game has *Data Share*: a track goes from one DS to another by local wireless, in eight pieces, unchanged and unchecked (custom-tracks.md §6). A computer would have to speak the DS's own wireless; ordinary network cards do so badly or not at all. In an emulator with two instances it could be tried.
- **A code or QR: the game has nothing like it.** Its only codes are the cheats typed as a name, and a DS has no camera. Between two of our apps it would do: a track of 18 blocks has 115 bytes, the largest 493, and a QR code holds 2 953.

## 6. How it is used

**The command line,** new files only:

```
tmds saves add-track <ROM> <SAVE> --out <NEW> (--packed <FILE> | --from-save <SAVE> --from-slot <SLOT>)
                     [--name NAME] [--author NAME] [--replace SLOT] [--time-of-day rise|day|set] [--date "2026-12-24 11:05"]
tmds saves remove-track <SAVE> <SLOT> --out <NEW>
tmds saves list <SAVE>
```

- **Where the track is from** is always said. A packed track cannot be recognised, so nobody guesses that a file is one. The builder's file gets an option of its own when that branch is merged.
- **The name** stays, if the game can have it. A name that was typed and does not fit is answered with one that does; one out of a file is not repeated in a message (save.md §6).
- **The author** is empty unless one is typed, also when the track is from another save: it is somebody's name.
- **The date** is the computer's in UTC, since nothing here knows the time zone. The app has to give its own.
- **If something is missing for a race to the end,** the goals stay behind, and it says what is missing and where the track is in the game.
- `list` is another name for `show`. Several tracks at once: one after the other for now.

**Then the app,** after the review: *Make a copy of my save with this track* at the track. It asks for the save, or takes the one in the library, shows name and slot, and stores the new file where
the person says. What is in the library stays what it was.

### 6.1 What there is to review

| Writes | Where | What must hold |
|---|---|---|
| the bytes of a track | `custom/write.rs`, `NewTrack::pack` | nothing the game's editor could not have saved |
| the bytes of a save | `save/copy.rs`, `SaveCopy::finish`; `save/record.rs`, `write_record` | nothing is given out that `check` has not compared with the original |
| a file | `saves_cmd.rs` of `tmds-cli`, `write_new`, **the only place** | `create_new`: what is there is never opened for writing. Read back and compared; if that fails, the file it made is removed |

## 7. How it is checked

| | Against | Result |
|---|---|---|
| The 123 tracks of the game, 6478 blocks, through the editor's grid | `trackLoaderPack`, byte for byte | the same |
| 9000 made-up tracks: every number of blocks from 1 to 126, all 402 kinds, any value the editor can store | the same | the same |
| 7560 tracks into 126 full saves: every size, every place | `storeTrack`, `writeTrack`, `SaveTables::save`; **whole chips** | the same |
| 1200 changes in any order: 516 added, 344 replaced, 340 taken out | the same, after each one | the same |
| After each of these the game starts with our file | `SaveTables::load`, `readTrack` | nothing reset or repaired, all 55 400 tracks read |
| Refusals, both kinds of files, growing, damage, 1500 saves with random damage | tests without a ROM | refused, or as good as any |
| The commands: what they refuse leaves no file and changes none; no name or path in a message | the program itself, with a word hidden in every place of a save | nothing got out |
| The real game in an emulator: lists, race, editor, saved again | | as above, *In short* |

`tmds-oracle/tests/into_the_game.rs`, `tmds-core/tests/into_the_game.rs`, `tmds-cli/tests/saves.rs`.

**Not proven:** a real console and a real cartridge. DeSmuME and flash cards with our file, above all a `.dsv` that has grown. A track of the builder itself, which comes with its branch. Platform and Rally were in the lists and one Rally track in the editor, but none was driven to the finish from our file.

## 8. Steps

1. **Packing and the copy** (built).
2. **The figure of 3.2,** with the measured tracks as its test (built).
3. **The command line** (built).
4. Review of 6.1.
5. The builder's file as a source, and the whole circle in the emulator with a track of the builder, once its branch is merged.
6. The button.

## 9. Decided

By the owner, 2026-12-24:

| | Question | Answer |
|---|---|---|
| 1 | A track that nobody has driven | **It goes.** The person is told that it is in the editor until somebody has driven it |
| 2 | The author | **Empty** unless somebody types a name. The profile's name is not read |
| 3 | The bit that opens *Puzzle* | **Left alone** |
| 4 | A name that is taken | **Ask:** in its place, or beside it as *MY TRACK 2* |
| 5 | Too much for the game's memory | **A warning** below 40 KB, never a refusal |

A save with a damaged track is refused, and which one is said. The game repairs it by itself when it starts with that save; then it can be tried again.
