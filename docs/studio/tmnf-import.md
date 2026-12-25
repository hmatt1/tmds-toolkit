# Tracks from TrackMania Nations Forever (M24)

Somebody has a `.Challenge.Gbx` of their own and wants to drive it here. The plan it belongs to: [tracks-and-blocks.md](tracks-and-blocks.md) (M24, T4.1 to T4.6). **State: built.** `tmds gbx check` counts (6), and a track opens in the builder with its gaps marked (8). Still open: what real tracks say to it (6, *Next*). Looked up on 2026-12-25. **(counted)** was compared for this page, **(?)** is a guess; the rest is from the sources named. No track of that game was opened for it.

**In short:** the file can be read with a small reader of our own. The DS's Stadium is a smaller sister of theirs: **each of its 124 blocks has a partner there, by name.** No shapes were compared. The other way round it is 119 of about 410 names, and the missing ones are what large tracks are made of: open platforms, dirt, trenches. What decides is how many blocks a track has. So the first step only counts.

## 1. The file

| Part | What we need of it | Described in |
|---|---|---|
| **Header,** not compressed | that it is a challenge (`0x03043000`); environment, name, author, laps, medal times, in a short XML | [Mania Tech Wiki, GBX](https://wiki.xaseco.org/wiki/GBX) |
| **Body,** one LZO1X block after its two lengths | chunk `0x0304301F`: size of the grid, and for each block name, turn (0 to 3), x, y, z, flags | the same page |
| **Flags** | bits 0-5 the variant, 12 on the ground, 14 a pillar | [Engine Wiki, map blocks](https://kalmarv.github.io/engine-wiki/engines/gamebox/world/blocks/), measured on the 65 campaign tracks |

- **All we need is described.** Before the block list come a few chunks that cannot be skipped, and two small classes in them (`CGameCtnCollectorList`, `CGameCtnChallengeParameters`); a block can carry a skin (`CGameCtnBlockSkin`). All three are on the wiki page. Behind the list reading stops.
- **Plain road is one name.** `StadiumRoadMain` is a dead end, corner, straight, T or cross by its variant. Whoever reads only names gets this most common block wrong.
- **Licences.** The wikis name none, so we take facts from them and no text. GBX.NET puts what it knows about chunks under the Unlicense, its library under MIT and its LZO part under [GPL 3](https://github.com/BigBang1112/gbx-net#license). `pygbx` and `TMTrackNN` are GPL 3: for this page we compared the names and sizes in the second with ours, but no code and no table comes from them.
- **LZO: the crate [`lzo`](https://crates.io/crates/lzo) 0.1.4, Apache-2.0.** By its own account it only unpacks, without `unsafe` or dependencies, and was tried with damaged data. It is young; the other choice is [`lzokay`](https://crates.io/crates/lzokay) 2.0.1, MIT. **Not `lzo1x`, `rust-lzo` or `minilzo-rs`: they are GPL.**
- **Read like anything from a stranger:** limits for the file, for the unpacked length *before* unpacking, for blocks and names; what is wrong refuses the file.

## 2. Which block becomes which

**A cell is 32 x 8 x 32 m in both games** ([Engine Wiki](https://kalmarv.github.io/engine-wiki/engines/gamebox/world/blocks/), [track-pieces.md](../formats/track-pieces.md) 2.3). For 103 of the 124 pairs the footprint is the same, too (counted, against the footprints in `TMTrackNN`). The names of the DS's files are mostly theirs without `StadiumRoadMain`; `Turbo` is called `SpeedBoost` here, `FW` `SpeedTrap`, `Checkpoint` `CP`.

| There | Here | Confidence |
|---|---|---|
| `RoadMain` by variant; `GTCurve2` to `5`; `GTDiag...` | straight, corner, T, cross; curves; S-curves | high |
| slopes, `BiSlope...`, `RoadTilt...` with all transitions | the same | high; the crest is one row higher here |
| start, finish, start and finish in one, checkpoints on road and grass | start, finish, multilap, checkpoints | high for what they do; they look different |
| `Turbo`, `FW`, also up, down, left, right | boost, engine off | high. `FWSlope` and `FWTilt` are two blocks each here |
| `HolePillar...`, `Hole`, `RoadStretch`, `Bump1`, `Ramp`, `RampLow` | the obstacles | high; bump and ramps have another height |
| **`LoopLeft`, `LoopRight`** | **the loops: they do exist here,** 2 x 11 x 3 cells in both | high |
| `YShaped...` | the forks | medium: on a slope the footprints differ |
| `Platform...`: turbo, checkpoints, `Wall1`, `2`, `4`, `LoopStart`, `LoopEnd`, `ToRoad` | the platform blocks | medium: most are one row higher here |
| `PlatformGridStraight`, `CircuitBase` | `PlatformStraight`, one cell wide, only above the ground | low: no borders, and none on the grass |
| rings, `Airship`, `SculptA` to `C` | the same as scenery and checkpoints | medium |

**Without a partner,** 291 names (counted): open platforms with their borders (84), dirt (64), trenches (23), towers and lights (18), sculpture bridges (16), tubes (15), fabric (14), inflatables (10), curved walls, beams, roulette turbos, water. A part of it is only scenery.

**Four traps.**

- **A turn goes the other way round:** one step takes +X to +Z there and +X to -Z here ([track-pieces.md](../formats/track-pieces.md) 2.5). So turns 1 and 3 change places, or curves point the wrong way.
- ***Not turned* is another way, and not the same for each block** (found while building this): held against the footprints in `TMTrackNN`, forks and some slopes are a quarter apart; a start is half a turn apart (?). No description that we found says it for all. **So it is worked out of the tracks** (2.1), and what they don't tell is said.
- **A large block is named by another cell:** after turning, there by its lowest x and z, here by its **highest** x and lowest z (2.3). So x moves by the width less one.
- **The ground is row 1 there and row 0 here.**

Whether *left* means the same in both, nobody has compared; if not, 2.1 shows it.

### 2.1 Which way the blocks look

Blocks that stand beside each other go on from each other. So for each kind the right one of four ways is the one in which most of its ends meet, with the builder's own rules for that ([track-builder.md](track-builder.md) 3): `Rests` in `build/fit/road.rs`. All tracks that are given at once count together.

**Blocks that stand beside each other can agree on a wrong way:** banked road turned half round, all of it, meets itself again. So after all kinds are settled each is turned on trial, the others may follow it, and what counts is how many ends meet in all (`Rests::settle`).

**Tried** with the 31 Stadium tracks of the DS, written as tracks of the other game with any way for each kind (`nations_rom_tests.rs`): all of the 2918 ends that meet were found again from all together, and as many or more from each track alone. **That shows that the method works, not yet that the names mean the same blocks:** only real tracks can. For that the command says how many ends meet, warns if it is fewer than six for each that misses, and names the blocks whose ends seldom do.

**One file alone is the usual case,** since somebody opens one track (`nations::ways`):

- **A start looks the same half round, as far as its road goes.** It is turned to where the road goes on. A checkpoint, on which a car is put down again, is turned away from where one comes from.
- **A boost has an arrow and no direction:** on the DS it pulls whichever way somebody drives over it ([physics.md](../formats/physics.md)). So its arrow is turned as it looks right, and nobody is asked.
- **Certain is a kind only if no other way comes near,** also with all others turned to suit it. The rest is named on the page: *This file doesn't tell for certain which way these look.* Kinds without a road, like a ring in the air, are always among them.
- **Measured** on the same tracks, each alone, with five sets of ways: of 8640 blocks 96 % stand as they were, or so that nobody can tell; 3 % don't and are named; 0.7 % don't and are not named, half of them the arrows of boosts. **All 115 starts look the right way.**
- More tracks help: `tmds gbx open --with FOLDER`.

### 2.2 Where each part is from

| Part | Source |
|---|---|
| Header, body, chunks, the words that refer back, the classes before the blocks | [Mania Tech Wiki](https://wiki.xaseco.org/wiki/GBX) |
| The second set of numbers for the same classes (`0x24003000` for `0x03043000`), and the number of Stadium | GBX.NET, `Resources/WrapTMF.txt`, `ClassIdRemap.txt`, `CollectionId.txt`: [the Unlicense](https://github.com/BigBang1112/gbx-net/blob/master/Resources/LICENSE) |
| Flags, variants of plain road, how blocks turn and which cell names them, the chunks of TMUnlimiter | [Engine Wiki](https://kalmarv.github.io/engine-wiki/engines/gamebox/world/blocks/) |
| **The names of blocks** | the DS's own file names, and the names of the parts of that game's blocks in GBX.NET's `Resources/FileHashes_TMUF.txt` (the Unlicense): `Road\Main\GTDiag\2x2SlopeMirrorAir` is `RoadMainGTDiag2x2SlopeMirror` |
| Six short spellings: `FW`, `StartLine`, `FinishLine`, `StartFinishLine`, `Bump1`, `CheckpointRingHRoad`; and which obstacles are called without `RoadMain` | only seen in the list of `TMTrackNN` (GPL 3) while planning. Nothing was copied: the table has the public form, `FreeWheeling`, `Start`, `Bump`, and takes both |
| Which pairs count as *not for certain* (`UNSURE`), and the way that is taken as long as no track says more (`usual_turn`) | our own comparison of footprints with that list, and for the start a guess. No size or footprint of it is in the code |
| Which kinds have no partner (`Circuit`, `Trench` and so on) | the folders in the same file, and that list for `Trench` and `Deco` |

The table is in `crates/tmds-core/src/nations.rs`, written for this. A test holds it against the file names in the person's DS game: all but 12 agree word for word, and those 12 are named there with the reason.

**`lzo` 0.1.4:** the licence file in the package is the unchanged Apache License 2.0, `Cargo.toml` says the same. One source file, `#![forbid(unsafe_code)]`, no dependencies. It builds for Windows and WebAssembly; for Linux the code was checked by the compiler, but not linked or run; `tools/licences.py`, which lists what is in the website, takes it.

## 3. A block without a partner

1. **It is left out, and said.** Its place is marked in the builder, with its name (8).
2. **The nearest one, only if the person wants it,** one kind at a time: *12 dirt roads: put plain road there?* It drives differently, and the page says so.
3. **Later a block of one's own** ([own-blocks.md](own-blocks.md)): dirt as painted ground, a wide platform. The shape is ours, never theirs.

**Before anything opens there is a page,** as for a friend's track (built, 8).

- **What counts is the road, not the number:** 79 of 80 blocks are no track if the missing one is in the middle. The builder knows which ends meet ([track-builder.md](track-builder.md) 3).
- **It is never called finished** as long as something is missing. Medal times are not taken over: it is another car. A jump that was made for theirs can be impossible here (T4.6).

## 4. Size

| | There | Here |
|---|---|---|
| Grid | 32 x 32 x 32 | 20 x 20 x 20 |
| Blocks | the first campaign track has 397 ([tracks-and-blocks.md](tracks-and-blocks.md)); about 3500 one-minute player tracks had [around 100 each](https://donadigo.com/tmtracknn) after preparation for a program | 126 in the builder, 127 in a race |
| Height | 32 rows | 20; a block without a raised form stands only on the ground |

**Only what is driven on comes along at first,** and the track is moved to where all of it has room, with as many of its gaps as possible. How many tracks fit then, nobody knows. The 20 cells are fixed throughout our code, so a larger grid is a piece of work of its own, *Studio only*, with a new number in the track's file.

**One that is too large comes in parts** (built): the first grows from the start along the road, over gaps as well, as long as there is room for the next block. What leads out of it, and all behind that, is for the next part, which is a track of its own without a start. A part of fewer than 5 blocks is not offered, and no more than 12 are.

## 5. Clean

- **Only files that the person has.** The program loads nothing from the net. Nobody who works on this, assistants included, fetches anything from `tmnf.exchange`, `original.tm-exchange.com`, `maniapark.com` or `item.exchange`, not for tests either.
- **Nothing of Nadeo's in the repository:** no track, model, picture or list out of the game's files. The names of blocks are in our table; a reader can't do without them.
- **Tests with files of our own:** a small writer in the tests makes them from nothing, with an unpacked body, which the format allows, and one packed by hand. Then damaged ones. Whoever has the game tries their own files, locally, as with the ROM.
- **It is its author's track.** Name and author stay with it (`author` and `source` are kept free in the file for that). The author's login and region are in the header, too: they are neither shown nor stored.
- **A track with a password** is not opened, and the page says why. The author did not want it to be changed.

## 6. The first step: `tmds gbx check` (built)

`tmds gbx check FILE... [--game ROM] [--json [--names]]` reads and counts, and writes nothing. A folder is every `.Challenge.Gbx` in it.

- **For each track:** how many blocks fit; what has no partner, by kind and name; what is only scenery; its size; whether it fits as a whole. **For many** the sum, and what is missing on most of them.
- **With the DS game** the size is exact, and it follows the road: over how many blocks it goes, over how many places where nothing stands, how many checkpoints are on it, and where it stops and why. It crosses jumps of up to 8 squares, and leaves a block with a single end straight ahead, as ramps are. So it gets to the finish on 25 of the 31 Stadium tracks of the DS; on the other six the blocks alone don't tell how one goes on.
- **It says what it can't know:** shapes, the other car, a mod, pictures of somebody's own, TMUnlimiter (whose real track is elsewhere in the file), other environments, and a password.
- **Files from strangers:** 16 MB at most, 32 MB unpacked, 100 000 blocks, and together what takes 1 GB of memory; the length is looked at before anything is made. Every cut and 20 000 damaged files give an answer and no panic. Names of tracks and people are not in the JSON without `--names`, and a block's name is only repeated if it looks like one.
- **Reading stops behind the blocks.** The rest is only looked through for the marks of laps, password, mod and TMUnlimiter.

**Next:** the owner runs it over the campaign and their own tracks. That decides question 1, and shows whether the names and ways are right. `quarter_turns` in its JSON is what all of them together say about each kind: once that is known it belongs into `usual_turn`, and then a single file is certain about nearly all.

## 7. Questions

Decided by the owner on 2026-12-25, as recommended.

| | Question | Answer |
|---|---|---|
| 1 | Tracks that are too large: a larger grid for the Studio, or only those that fit? | **Decide after the count.** Until then only what fits, and the page says what does not |
| 2 | May the nearest block be put in by itself? | **No.** Left out and marked; the person chooses for each kind |
| 3 | May a converted track be shared with *Share it*? | **Not at first.** It is somebody else's work; later with the author's name and a sentence that they should be asked |

## 8. Into the builder (built)

*Add file*, a drop or a phone's `+` opens the page; `viewers/nations.rs`. It is kept like a friend's track: not as a file, but as the track that it becomes.

- **The page says, before anything is opened:** name and author; how many blocks fit, and for which there is nothing here; how far the road goes from the start, and what is missing there; whether it is too large, and then its parts to choose from. A map shows from above what fits and what is missing, and the building area as a frame. Below that the names of all that is missing, and what
  is not certain: ways, heights, blocks without room, and that jumps are made for another car.
- **Not opened, with the reason:** a password, another environment than Stadium, nothing that fits, a damaged file. TMUnlimiter is a warning, since the real track is elsewhere in the file then.
- ***Open what fits*** makes a track of one's own and leads into the builder, never to the race: nobody has driven there yet. A second time it is the one that is there.
- **In the builder** each gap has a mark. *Show the first gap* and *Next gap* lead from one to the next, and the blocks that fit at the road's end there are in the list. **The nearest block is offered, and put there only if somebody says so:** here, or wherever one of that name is missing and a road leads to it. One undo takes it back. *Your track is ready* is not said as long as a gap is open. **Leave it open** takes a gap out of the list and its mark away, until the track is opened again; *Show them again* brings them back.
- **The nearest** is plain road, or the narrow platform for an open one, in the form and turn in which most roads around the gap go on (`nations::nearest`). A row of gaps is closed from its ends. **Each offer is tried before it is made** (`BlockKit::fillers`): in the middle of a row no road ends, so there the button closes all gaps from the end of the road up to that one, and says how many. *In 4 of 6 places* says the same of a name whose other gaps lie behind gaps of another kind. **Tried:** of 84 straights and corners that were taken out of the DS's own tracks 81 came back as they were, 1 was not offered. Where no road ends nothing is offered.
- **What is kept:** in the track's file `source` has the game, the names of the missing blocks and their cells, and `author` who has built it. **Whether a gap is closed nobody writes down: it is when something stands there.** So undo, a state from before and a second window need to know nothing of it. `needs` stays 1: an older version shows the same track without the marks.
- **Not shared** (question 3): `build.export` and *Share it* say `converted`, for its copies too. A ghost that is given away by itself has the layout in it, as from every track that is built here.
- **The account's name and the region** are not read out of the file at all. Names of blocks are repeated only if they look like names of the game.
- **By command:** `build.preview_nations`, `build.import_nations`, `build.gaps`, `build.close_gaps` ([commands.md](commands.md)), and without the app `tmds gbx open FILE --game ROM -o Hills.tmdstrack`, with `--part`, `--close BLOCK` and `--with FOLDER`. That file can be added to the app, and has its gaps.

**Not yet:** slopes and banks in a gap, large missing blocks as more than the one cell that names them, the time of day, and many tracks at once (T4.3).
