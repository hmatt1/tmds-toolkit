# A track of one's own into the real game

M21, step 6: a copy of the person's save with their track in it. What the game stores, how the copy is made, and what it would not take.
`file:line` is the decompilation, except where a file of this repository is named. **(measured)** was tried in the real game in an emulator, with made-up saves.

**State (2026-12-24):** packing and the copy are built in `tmds-core` and proven against the game's own code (7), and so are the figures for the memory (3.2) and the command line (6). Three reviews of everything that writes a save (6.1) are worked in. **2026-12-25:** the page in the app (6.2), also for tracks with blocks of one's own, and `add-track --track`.

**In short**

- **Yes, it works (measured).** Four tracks packed by us were in the game's lists with their names, goals and dates. One was raced: 3334 steps, no value different from the same track built in the game itself. Two were opened in the game's editor and saved there again; what we read back then was the same track, but for the author and the date, which the game sets itself.
- **A track of the builder goes the whole way (measured):** built, stored as its file, into a copy of a save, opened in the game's editor, driven to the finish, saved there, raced from *Solo > Custom*; race and platform, in all three environments. In DeSmuME, too.
- **With hills, too (measured):** a track with two hills, built in the app, was raced from the two copies that the app made: at the finish in the same time as here, to the last bit (6.3).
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
| | both kinds stand side by side, and both are kept | a track that was a race before it became platform has times, too |
| **Not driven yet** | times 0, retries 255 | then the game lists it **only in its editor (measured)**. That is right: there one drives it to the finish, and it is raced from then on |
| **Blocks** | 1 to 126: number, turn, cell, in their order; in Rally every 57 first | the 127th would be lost in the editor. The game's editor puts the 57 first when it opens a track, and the race does so every time; done beforehand, the track stays the same |

**The author's time comes from a test drive here.** The physics is the game's, so the time could have been driven there. It only goes with a track that has everything ([custom-tracks.md](../formats/custom-tracks.md) §5): a time says to the game that somebody has reached the finish. If something is missing, the track goes as *not driven yet*, whatever the file says, and the person is told that its goals were left out.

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

There is only one version of the save's form, and nothing in it says so. A save from a European cartridge probably has the same ([save.md](../formats/save.md) §9.4). It counts as one if all ten check values are right, and those are at fixed places. **Nobody has tried a European save,** and the command's help says so.

### 1.3 Which save is not touched

- **A damaged one,** if only one of ten check values is wrong. The game would reset it with everything in it, the new track included. The message says: *Make a copy of it before you start the game with it.*
- **One with a damaged track,** if its first copy is bad. The game repairs that when it starts, and has a mistake there: with a free place in front it can write the repair over another track (save.md §3.3). *Ours could be that one.* A bad **second** copy does no harm; the game does not look at it. The message is the same: whoever starts the game with it can lose a track.
- **A full one:** all 60 places taken. Then a track can be replaced.

## 2. The copy

`SaveCopy::open(file)`, then `add`, `replace`, `remove` as often as one likes, then `finish()`, which gives the new file.

1. **The free place** is the first one, where the game itself would put it. `add` says which.
2. Only the list and the two copies of that place are written. Where a longer track was before, its end stays behind the new one, as in the game.
3. **Before anything is given out** the result is read by our own reader and compared:
   - the new place holds the track with every field, twice, with good check values;
   - every other place holds what it held;
   - every marker in what was written is right (no check value covers them, and the game does not mind a wrong one);
   - no byte is different but those of the list and of the changed places; what a short file grew by is compared, too.

   If one of these fails there is no file, but an error.
4. Whoever writes the file (the command line, the app) makes a **new** one, never over anything that is there. `tmds-files` does it for both: `OwnSave::store`, and `write_new` for any other file.
   - **Nothing has its name before it is whole.** It is written as `my.sav.tmds-part1`, read again, and only then named, in one go and never over something that is there (`naming.rs`, which the videos use as well: a second name for the file, or on a USB stick Windows' `RenameAsync` with `FailIfExists`). Whoever ends the program in the middle finds a file with that long ending, and none that looks like a save. Where a disk can do neither, it is written once more under its name.
   - **Two that belong together** are both written first. Then the save gets its name, and after it the game: a game never stands there without its save.
   - The save is **read once more** before the new file is made, and again when it is written. If it has changed, somebody is playing: there is no copy, and the person is told to close the game first. If it was written less than ten minutes ago, there is a warning; also if its date is in the future or missing, since then nobody can tell (a flash card's clock can be wrong).
   - The new file is read back **through the handle it was written with**. On Windows nobody else can write, rename or delete it meanwhile.
   - If something is wrong it is **emptied through that handle,** and then removed: under the long ending there is nothing but ours. If that can't be done, it is said what is left. Nothing with a name of its own is ever deleted.
   - `my.sav:x` is refused. On Windows that is a hidden part of `my.sav`.

### 2.1 What the person is told

Before: **close the game, then make the copy.** A running emulator can have a newer save than the file.

After, in this order:

1. **Rename the old save,** to `game old.sav` for example, and keep it.
2. **Put the new file where it was,** with the name it had.
3. **Start the game anew. Don't load a save state from before:** the old save is in it, and the emulator goes on with that one.

| | |
|---|---|
| **melonDS** | The save is beside the game unless the settings name another folder, and has its name with `.sav` **(measured)** |
| **DeSmuME** | The same with `.dsv` **(measured)**. If there is one, a `.sav` beside it is not looked at. Or *File > Import Backup Memory* and pick the new file (the function behind it was tried with a `.sav`) |
| **Flash card** | On the card, in place of the old one. **Eject the card properly** before it is taken out. Not tried |
| **A real cartridge** | Needs a device or a program that writes the cartridge's save. Not tried by us |

**Whoever passes the new file on passes on everything in it,** the names of all players, too. The command says so.

*In the game:* **Solo > Custom**. If you haven't driven the track to the finish here: **Editor > Load**, touch the flag, reach the finish **without cheats**, and save it. With a cheat on, the game's save button only makes a noise (`src/overlay2/ov002_editor_ui.cpp:409`).

The flash card's part is from what others write.

## 3. What the game would not take

| | Then |
|---|---|
| No blocks, more than 126, a block outside the grid or turned too often, number 0 | refused, with the block |
| A number that is not in the environment's catalog, a footprint outside the grid | refused, as when a track is opened (`CustomTrack::load`). **It needs the person's game,** and the game would crash |
| A part of a pillar (88 kinds, only in Rally), which the game's editor does not offer | refused (`NewTrack::check_blocks`). Only a bare packed file can bring one |
| Name too long, empty, with other letters, taken | refused; a fitting one is offered: `GameName::suggest`, `GameName::numbered` |
| Two starts, no finish and so on | goes, as *not driven yet*: the game says it itself when one touches the flag |
| **No start** | the same. It would even load in a race, only nobody could finish it |
| More than nine of one kind around one block | refused: the game reads through a null pointer there ([custom-tracks.md](../formats/custom-tracks.md) §5.1) |
| Six blocks near the car | the builder's hint is enough |
| **Too much to load** | **a warning** (3.2) |

### 3.1 Memory: what happens (measured)

Everything comes from one block of 2 822 208 bytes, and the function that hands it out does not look whether there is any left (`func_02077218`, `src/core/game_allocator.cpp`). `moreCoreUsed` was larger than `moreCoreBlockSize` in all 34 tracks that froze while they were loaded. The allocator then writes behind the block, where the ARM9 may not write, and the console stands still.

- **Loading is not all.** The results after the finish need 8 KB more. One track is loaded and hangs at the finish.
- So `moreCoreUsed` may be **2 816 064** at most after loading.
- Behind the block 2 KB of the heap are left over (`game_allocator.cpp:124`), so a track that needs a little too much can get away with it. Nobody should count on that; the figure below does not.
- **The editor's test drive needs far more than a race: 310 to 430 KB** (measured, 147 tracks). The editor stays in memory with all it has loaded. A track with more than about 600 KB of files is raced without trouble and freezes there. Opening it in the editor takes less than a race: only one froze then, and that one freezes in a race, too.

### 3.2 A figure beforehand

`Placement::game_memory` tells how many KB are likely left, **at the finish of a race** and **in the editor's test drive,** from the environment, the files of the kinds of blocks, and the
numbers of blocks and pillars. How it was made: [custom-tracks.md](../formats/custom-tracks.md) §5.1.

- **Less than 40 KB left at the finish:** *This track may be too much for the original game: it can freeze, also at the finish.*
- **Nobody has driven it, and less than 40 KB left in the editor:** *This track may be too much for the original game's editor: it can freeze in the test drive.* The way out is to drive it here first: then its time goes along, and it is raced at once.
- What helps in both cases: fewer **kinds** of blocks. More of the same kind hardly matter.
- **How certain:** both were tried on tracks they had not seen.
  - The race's on 55, 31 of them in Rally: too hopeful by 33 KB at most (in the Stadium), so 40 is enough, but not by much.
  - The editor's on 57 around its limit: too hopeful by 23 KB at most, and all 11 that froze would have been warned of; the last of them had 2 KB left by the figure.
    On 10 of the 46 that went well the finish was not reached in the measurement. The results take up to 32 KB more there, so the figure can be that much too hopeful for those.
  - All were blocks at random, not tracks a person has built.
- **It never forbids.** The person has a copy, and a console that stands still is switched off and on.
- The game's own 123 tracks are far from it in a race.

## 4. Out again, instead, several

- **Taking out:** `remove` sets the size to 0, as the game does. The track's bytes stay in the file until another one takes the place. *Whoever gives their save to others should know that*; it is the same with a track deleted in the game.
- **Replacing:** in the same place. The name may stay the same, or be one that no other track has.
- **The builder knows its own.** After a change the person wants the *same* track renewed, not a second one. The copy cannot tell by itself; a name is not enough, since the track may have been changed in the game. So the app asks: *A track called MY TRACK is in this save already (slot 4, 18 blocks, 24 December). Put yours in its place, or beside it as MY TRACK 2?* Nothing is chosen beforehand. `SaveCopy::track_at` has the name, the blocks and the date.
- **Several at once:** `add` for each, one `finish`. All or none: if one is refused there is no file, and it is said which.
- **From one save into another:** the same way, since a track that was read can be packed again. The other person's name does not go with it (9, question 2).

## 5. Later, only ideas

- **Straight onto a console.** The game has *Data Share*: a track goes from one DS to another by local wireless, in eight pieces, unchanged and unchecked (custom-tracks.md §6). A computer would have to speak the DS's own wireless; ordinary network cards do so badly or not at all. In an emulator with two instances it could be tried.
- **A code or QR: the game has nothing like it.** Its only codes are the cheats typed as a name, and a DS has no camera. Between two of our apps it would do: a track of 18 blocks has 115 bytes, the largest 493, and a QR code holds 2 953.

## 6. How it is used

**The command line,** new files only:

```
tmds saves add-track <ROM> <SAVE> --out <NEW> (--track <FILE.tmdstrack> | --packed <FILE> | --from-save <SAVE> --from-slot <SLOT>)
                     [--name NAME] [--author NAME] [--replace SLOT] [--time-of-day rise|day|set] [--date "2026-12-24 11:05"]
tmds saves remove-track <SAVE> <SLOT> --out <NEW>
tmds saves list <SAVE>
```

- **Where the track is from** is always said. A packed track cannot be recognised, so nobody guesses that a file is one.
- **`--track`** takes a track of the builder, one's own or one that somebody has shared. **The best time goes along only if it is driven again:** in one go, on exactly this layout and these laps, and the stored buttons have to give the same time once more, just now, with the physics
  of this version (`BlockKit::for_a_save`). So nobody's file can claim a time. If it stays, the command says why. A track with blocks of one's own is refused, with the way to the page of 6.2; so is the solution of a puzzle.
- **The name** stays, if the game can have it. One of the builder's becomes the nearest name that the game can have. A name that was typed and does not fit is answered with one that does; one out of a file is in no message, neither of an error nor of success (save.md §6).
- **The author** is empty unless one is typed, also when the track is from another save: it is somebody's name.
- **The date** is the computer's in UTC, since nothing here knows the time zone. The app has to give its own.
- **If something is missing for a race to the end,** the goals stay behind, and it says that, what is missing, and where the track is in the game.
- **What is odd about the save** is said: that it was filled up, was cut off, has other data behind it or an ending that does not fit. So is a name of `--out` that does not end as such files do.
- **When a track is replaced** it says how many blocks the old one had and when it was saved, or that it could not be read.
- `list` is another name for `show`. Several tracks at once: one after the other for now.

**Then the app:** 6.2.

### 6.1 What there is to review

| Writes | Where | What must hold |
|---|---|---|
| the bytes of a track | `custom/write.rs`, `NewTrack::pack` | nothing the game's editor could not have saved |
| the bytes of a save | `save/copy.rs`, `SaveCopy::finish`; `save/record.rs`, `write_record` | nothing is given out that `check` has not compared with the original. That `check` can fail is a test of its own: every bit of all that was written, a byte outside, in another track, in what the file grew by |
| a file | `new_file.rs` and `naming.rs` of `tmds-files`, `write_new` or `prepare` and `name`, **the only place** | `create_new`: what is there is never opened for writing. Read back through the same handle and compared; if that fails, it is emptied through it. The name comes last, and never replaces anything. **Only our own file with the long ending is deleted** |

**A safety review on 2026-12-25** found no way to write over, change or shorten a save, a game or an earlier copy. It found four cases in which somebody ends up with files that look right and are not, and five smaller points. All nine were so, and are mended, each with a test: the window that closes too early (6.2, 9), names of copies that are in use (7), two downloads with two names (10), a result that nobody sees (12), two saves of one game (5), the endings (8), the steps after it (11), and a friend's solution of a puzzle, which `add-track --track` took for a race.

### 6.2 The page (built)

***Into the real game***, under *More* in the builder and on the page of a block. A page of its own like *Share it*: `library/into_game/` of `tmds-app` (`page.rs` is what one sees, `files.rs` reads and writes, `blocks.rs` is about 6.3). What follows was decided before; where it was built in another way, that is said behind it.

**What goes along**

1. **The track as it is now,** with a time only if it was driven **on exactly this layout and these laps, in one go, with today's physics.** Any other time says something about another track. Without one it goes as *not driven yet*, and the card says so and what that means.
2. **The date is the person's clock.** `SavedDate::at` takes seconds of any clock: UTC less the browser's `getTimezoneOffset()` times 60.

**Which save**

3. **The person picks the file each time,** and there it says **Close the game first.** The library's copy is from some day in the past: with it, everything since then would be lost. If the library has one, the card may say so, but it does not begin with it.
4. **The picked save does not go into the library,** nor does the new file. The person can add either like any other.

**Before the button can be pressed**

5. The card has said everything: name and slot, what is missing, the memory, what is odd about the save, that it was written minutes ago or has a date nobody can go by. *Built, too:* how long ago it was written, and whether there is another save of the same name beside it, such as DeSmuME's `.dsv` beside a `.sav`, and which of the two is newer. A browser doesn't tell what else is in the folder.
6. If a name is taken it asks, and nothing is chosen beforehand (4). The replaced track's **name, blocks and date are on the card only**, in no message, log or list of commands (`SaveCopy::track_at`). If it cannot be read, the card says that something is there.
7. **Where to: a folder is picked, and the name is typed in the app.** *Built: the folder of the picked save is taken until somebody chooses another one, so there is one dialog less.* The system's own dialog for saving asks *Replace?* by itself and then replaces. Here the answer to a name that is there is another name. *Built: a name has to be free in the folder of the picked save as well, whatever folder was chosen.* There may be a copy of before with which somebody plays, and the new save is to go there.
8. The app suggests a name without the track's or the profile's name in it: `trackmania-ds with my track`. **Its ending follows the kind of the save** (`SaveCopy::container`) and is not typed: `.sav`, or `.dsv` for DeSmuME's. A raw save that ends in `.srm` (RetroArch) keeps that. If the ending is another one than the old save's, the page says so.

**When it is pressed**

9. The save is read **then**, not when it was picked: a card can stay open for an hour. And again before and after the new file is written (`OwnSave::open`, `prepare`). **Whoever closes the window meanwhile** waits until both files have their names, a minute at most; then it closes by itself. If it has gone wrong, it stays and says so.
10. **In a browser** there is only what the person has picked and a download. The picked file is read again **just before the download**; if the browser no longer gives it, or it is another one, there is none. The card does not say that the new file was read back, since the page cannot do that. It says: *The copy was checked before it was handed over.* **After the first of two downloads** the name and the blocks can't be changed any more, as the two would not fit each other; another save can be picked, and **Begin anew** begins anew.

**After it**

11. The card asks where the new file goes (melonDS, DeSmuME, a flash card, something else) and shows the steps of 2.1 for that. *Built: nothing is asked, since the steps are the same for all of them.* **They call the old file by its name:** *Rename "TrackMania.sav" to "TrackMania old.sav".* If there is such a file, it is *TrackMania old 2.sav*; in a browser nobody can look, and it says so. And: *If you have played since, make the copy again.*
12. **If it failed,** the card says so first and in plain words: *There is no copy*, then why, then *Your own save was not changed*. If something was left behind (`NewFileError::NoGood`), it says where and what: an **empty** file that can be deleted, or one that is no good and must not be used. The app does not delete it. **Whoever has left the page** gets a message with the same words and the button **Show it**, and the page stays until they have seen it.
13. **No program may press it.** It is no command of the session for others than the person ([commands.md](commands.md)).

**Two things that were not decided before:**

- **The date is in UTC on a computer:** nothing in the toolkit knows a computer's time zone, and it takes no new library for that. A browser gives the person's own.
- **A save that is full** asks which track makes room. Nothing is chosen beforehand.

### 6.3 With blocks of one's own: two copies

The game knows only its own blocks. So a track with hills or paint needs a copy of the game with them in it (way 1 of [track-builder.md](track-builder.md) 9.7, [own-blocks.md](own-blocks.md) 7), and the page makes both.

- **Both have one name, in one folder.** Emulators and flash cards find a save by the name of its game. So nothing has to be renamed, and the person's own game keeps its own save. A name that the picked save has, or any game or save in the folder, is refused.
- **In the copy all blocks of one number are the same.** If the track has several there, the page says which and in how many places, and asks which one all of them get; the game's own is always among them. **Nothing is chosen beforehand.** If that changes any place, nobody has driven that
  track, and it goes as *not driven yet*.
- **Their looks are made here,** near and far, out of the recipe that the track carries (`tmds_models::into_game::with_its_looks`). What can't be seen in the game can't go along, and that is said with the block's name.
- **The same checks as `tmds blocks into-game`, from the same place** (`tmds_models::into_game`): room for pictures, names of pictures, the memory on each of the game's 123 tracks, room in the archive. For the track itself the memory is counted with the new files.
- **What changes besides:** how many of the game's own tracks have such a block, and what becomes of their medals. Other tracks of one's own change as well.
- **From the page of a block** there is a copy of the game with this one. The save is asked for as well, but not needed: without it the game begins anew in the copy.
- **In a browser, too:** the copy of 32 MB is made there. Two blocks take 0.65 s on a computer without a browser, in pieces, so that the page stays alive (measured). In Chrome and Edge the page stands still for 0.07 s when the copy is downloaded, and for 0.4 s with a processor slowed down four times. The program has 32 MB more memory from the first copy on, and none for the next ones; the browser gives back what it had for them (measured). **There are two buttons,** because browsers stop a second download that begins by itself.
- It is said each time that the copy is for oneself, and that it was tried in melonDS and not on a DS.

**The proof (2026-12-25):** `write_two_hills_to_play` goes the way through the app: a straight track in the Stadium with two hills of 1.5 m, as nobody has driven it and then with a time. Both pairs of copies were played in melonDS, with `Playing` of `tools/emulator-trace/looks_in_game.py`, which plays in the race and in the editor.

| | |
|---|---|
| *Solo > Custom*, full throttle as in the test drive | the track as it was built; **finish at 28492 of 4096 a second, the very time that was driven in the app** |
| *Editor > Load*, flag, full throttle | the track as it was built; the test drive reaches the finish |
| What is seen | both hills, from afar and near, with their kerbs; at most 986 triangles and squares and 3120 corners |

## 7. How it is checked

| | Against | Result |
|---|---|---|
| The 123 tracks of the game, 6478 blocks, through the editor's grid | `trackLoaderPack`, byte for byte | the same |
| 9000 made-up tracks: every number of blocks from 1 to 126, all 402 kinds, any value the editor can store | the same | the same |
| 9000 more, from the 314 kinds the editor offers, **in no order** | the editor's own grid, which orders them, and the packer | the same; 1417 were put in another order |
| Which characters a name can have, all 256 | the three keyboards in the ROM | the same |
| 7560 tracks into 126 full saves: every size, every place | `storeTrack`, `writeTrack`, `SaveTables::save`; **whole chips** | the same |
| 1200 changes in any order: 516 added, 344 replaced, 340 taken out | the same, after each one | the same |
| After each of these the game starts with our file | `SaveTables::load`, `readTrack` | nothing reset or repaired, all 55 400 tracks read |
| Refusals, both kinds of files, growing, damage, 1500 saves with random damage | tests without a ROM | refused, or as good as any |
| The commands: what they refuse leaves no file and changes none; no name or path in a message | the program itself, with a word hidden in every place of a save | nothing got out |
| The disk gives back something else or is full; the save changes before the new file is made, or while it is being written | a disk and a player made up for this (`tmds-files`) | no new file, or an emptied one; never deleted, and said. What the game has written meanwhile stays |
| The real game in melonDS: lists, race, editor, saved again | | as above, *In short* |
| **The whole way with six tracks of the builder,** race and platform in each environment: its file, `add-track`, *Editor > Load*, flag, driven to the finish with the buttons, saved by the game, read by us, raced from *Solo > Custom*; then with their goals into another save by `add-track` and raced from there | the real game in melonDS | all six at the finish each time; the game's own goals; 44 to 58 bytes changed by its saving |
| **A `.dsv` that has grown:** a save that DeSmuME itself had made (8 192 bytes), two tracks into it | the real game in DeSmuME (its library, built from source, b549f71) | not changed by starting; one track raced, the other driven in the editor and saved. The ending DeSmuME writes then is ours, byte for byte |
| A `.sav` of ours beside the game, and by import | the same | the same chip |
| **The page in Chrome and Edge:** a track with a hill and a save picked from the disk, both downloads; without a save, with one that is gone since, and without the game | the desktop's copies (`tests/browser/visits.py`) | the copy of the game is the same, byte for byte, and that of the save but for its day; the picked save is untouched. In the other cases nothing comes, and the page says why |

`tmds-oracle/tests/into_the_game.rs`, `tmds-core/tests/into_the_game.rs`, `tmds-cli/tests/saves.rs`, and in `tmds-core/src/save/copy.rs` and `tmds-files`.

**Not proven:**

- A real console, a real cartridge, a flash card.
- **A save somebody has played with for a long time.** All here were made up, by us or by a few minutes in an emulator.
- A European save.
- Tracks with turns, jumps and pillars driven to the finish *from our file*. The six above are straight roads of 8 blocks; the 18 blocks of the first track were raced, and 100 larger ones only loaded and set down at the finish.
- That names have 10 characters at most and lose the spaces at both ends: read in the source, not run against it.
- The two warnings on other tracks than ours. Ours were blocks at random.

## 8. Steps

1. **Packing and the copy** (built).
2. **The figure of 3.2,** with the measured tracks as its test (built).
3. **The command line** (built).
4. **Three reviews of 6.1** (worked in).
5. **The whole circle in the emulator** with tracks of the builder (done, from its branch). Its file has an option of its own by now: `--track FILE.tmdstrack` (built).
6. The page (6.2), and with it the copy of the game (6.3) (built).

## 9. Decided

By the owner, 2026-12-24:

| | Question | Answer |
|---|---|---|
| 1 | A track that nobody has driven | **It goes.** The person is told that it is in the editor until somebody has driven it |
| 2 | The author | **Empty** unless somebody types a name. The profile's name is not read |
| 3 | The bit that opens *Puzzle* | **Left alone** |
| 4 | A name that is taken | **Ask:** in its place, or beside it as *MY TRACK 2* |
| 5 | Too much for the game's memory | **A warning** below 40 KB, never a refusal. The sentence for the editor (3.2) is newer than this answer |

A save with a damaged track is refused, and which one is said. **The game must not be started with it to repair it:** that is just when it can write over another track (1.3). A copy of the save comes first.
