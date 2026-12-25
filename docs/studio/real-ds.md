# Own blocks in the real game (M25): what an experiment has shown

Made on 2026-12-24 with changed copies of the owner's own game, in two emulators. It answers questions 2, 3 and 4 of [tracks-and-blocks.md](tracks-and-blocks.md), "To find out first".
**(measured)** was tried in the real game in an emulator, **(read)** is from the decompilation (`file:line`). What the toolkit does with it now: [own-blocks.md](own-blocks.md), the copy of the game in 7.

## In short

| | |
|---|---|
| **Replace the look of a block** | **Works.** Another texture, moved corners, eight times as many polygons: in the editor, in a race, beside other blocks, near and far |
| **Replace what is driven on** | **Works.** The car follows the new shape and its surfaces |
| **Does our simulation agree there?** | **Yes, in every number of every step:** 34 drives, 51 563 steps, 271 numbers each, nine copies with shapes the game never had, all three cars |
| **Room** | Enough for a handful of blocks of the size of the game's own. **Pictures and polygons are the limit, not the ROM** |
| **Add a block** | By reading: **mostly data, no change to the program,** as long as it has one of the 58 footprints. Not tried |
| **Give it to others** | A patch of a few KB that has nothing of the game in it but what the block was made from |

So M23 can promise its drives on own blocks, and M25's "replace" can be built.

## 1. Replacing a block (measured)

The block: Stadium's plain straight, `StraightGround` (0x02), with its model for the distance `StraightGround_low` and its collision `StraightGround.hzc`.

| Copy | Change | In the game |
|---|---|---|
| Texture | one of its own, 64 x 64 in 16 colours, in both models | shown near and far, and in the editor |
| Corners | the kerbs four times as high, the same 12 polygons | walls beside the road. **The car drives as before,** to the same hundredth: only the look was changed |
| Hill, seen | cut into 8 along the road and lifted by 3 units: 96 polygons instead of 12 | the car drives **through** the hill |
| Hill, driven on too | the same for the collision, 270 triangles instead of 18 | the car goes over it, jumps, lands |

All four, and wild shapes of 2, were also opened in the game's editor. The hill was raced in DeSmuME, too: 6.09 units at the highest point there, 6.10 in melonDS.

### 1.1 What has to be changed in the ROM

All files are in `vfs.zip` ([vfs.md](../formats/vfs.md)). It is the **last** thing in the ROM, with 133 620 free bytes behind it.

1. **The new file.** Its record goes to the old place if it is no longer than before. Otherwise it goes behind the last record, over the old central directory, which is written again behind it.
2. **Central directory:** sizes, CRC and place of the changed file. Names and order stay.
3. **End record of the zip:** where the central directory begins.
4. **`vfs.bin` and `vfs.dat` stay as they are:** they count from the beginning of the central directory, not of the file.
5. **The ROM's file table:** the end of `vfs.zip`. **Header:** the used size (0x80) and the header's own CRC (0x15E).

**The toolkit does it otherwise now** ([own-blocks.md](own-blocks.md) 7.1): the archive keeps its place and its size, so 3 and 5 are not needed, and the seals behind the header stay whole.

**There is no check in the game.** Its unzip was built without the CRC (`src/vendor/zlib/minizip/unzip.c:15`), and no code of the game looks at the ROM as a whole (read). Only the sizes have to agree in both places. A copy
with nothing changed comes out byte for byte the same as the original.

**A copy of 64 MB works as well** (size byte 0x14 = 9, the archive moved into the second half): in melonDS and in DeSmuME. So the size of the ROM need not be a limit, at least not there.

### 1.2 What a writer of models has to know

- **Colours of the material do not work.** The game replaces them in every track model when it loads it ([nds-3d.md](../formats/nds-3d.md) §10.2). A colour has to be in the texture, or in the corners (`COLOR` instead of `NORMAL`, which is then not lit).
- **A texture of its own beside the environment's.** If a model has a `TEX0`, the game takes **all** its textures from there, by their position in the list (`src/resources/model_resource.cpp:446-452`). But before it loads one it looks whether one
  **of that name** is in the video memory already (`src/graphics/texture_manager.cpp:125-133`). So the `TEX0` lists all names of the model in their order, those of the environment with a tiny stand-in picture, and the block has both.
- **Names of own textures must be new in the whole environment.** Two blocks that both call theirs `Road` get the picture of whichever was first.
- **The model for the distance has to be changed as well,** or the block turns into the old one some cells ahead.
- **The box** in the model's header has to fit: the game leaves a model out when its box is not in the picture.
- **The icon** in the editor's bar is a picture of its own (`Editor/cell/StadiumBlocks`) and stays the old one.

### 1.3 Which block to replace

**Replacing a block changes every track that has it,** the game's own, too: the plain straight is in 28 of Stadium's 41. Then the medals no longer fit, and the ghosts drive through the air.

**24 blocks of the editor are in none of the game's 123 tables,** counted from the ROM. Whoever replaces one of these changes no race of the game:

| | |
|---|---|
| Stadium (7) | 0x65, 0x7c, 0x7d, 0x81, 0x85, 0xc9, 0xca |
| Desert (13) | 0x0d, 0x2b, 0x2d, 0x35, 0x36, 0x37, 0x38, 0x4f, 0x5b, 0x5c, 0x5d, 0x60, 0x61 |
| Rally (4) | 0x19, 0x20, 0x4a, 0x4d |

They keep their footprint, their price in the shop and their role: 0x7c, 0x7d and 0x81 are checkpoints, 0x20 is a finish. Whether a puzzle hands one of them out as a loose block was not looked at.

## 2. Driving on a shape the game never had (measured)

**The question** was whether `tmds-sim`, proven on the game's own blocks, is also right on others.

**How it was tried.** Copies of the game in which the ground of a block is a field of 8 x 8 or 14 x 14 quarters, every corner at a random height, **every triangle with a random surface.** Then drives with random buttons in melonDS, all of the car's
memory written down at every step, and the simulation with the same file and the same buttons.

| Copy | Ground |
|---|---|
| hill | 3 units, smooth |
| 1 | up to 0.8 units, seven surfaces |
| 2 | up to 1.5, with boosts and speed traps |
| 3 | up to 3.5: steep slopes from one quarter to the next |
| 4 | with three upright blocks to crash into |
| 5 | up to 2, with loop and rumble surfaces |
| 6 | 392 triangles, more than any block of the game has |
| 7, 8 | Desert (one block) and Rally (two), up to 1.4, nine surfaces |

**Result: no difference** in 34 drives with 51 563 steps, from the countdown to the finish or to the end of the buttons. Among them are 4072 steps in the air, 352 with a crash, 2397 on a boost, 3758 under a speed trap, 673 on a loop surface.

- **The test can fail.** For the first seven copies the same drives were compared with the original's shape: each differs at the first step on the changed block. (Six more drives never touched one. They are not counted.) Later all 34 were compared like that, Desert and Rally among them: each is another drive there.
- **The grid in the `.hzc` need not be the game's own.** The writer here made it with random numbers of cells, and put each triangle into every cell its box touches. The game takes it, and the simulation reads the same file.
- In two drives the buttons began a new race after the finish. The comparison ends there.

**What it does not show:** blocks of several cells, raised ones with pillars, ground with holes, two changed blocks through each other, a sixth block near the car ([collision.md](../formats/collision.md) §3.4).

### 2.1 Rules for a shape

- **It must not rise far above the cells of its footprint:** a block of one layer about 12 units at most. The game finds the block under the car by its cell: the layer the car is nearest to, then the one above, then the one below
  ([collision.md](../formats/collision.md) §3.1). On a higher hill the car would be in layers without a block, and could fall through (read, not tried; the highest place driven over here was 6 units up).
- **A triangle is only hit from its front.** Which side that is follows from the order of its corners.
- At most 65 535 corners and triangles by the form. The time a step takes grows with the triangles near the car.

## 3. Room

### 3.1 The picture: polygons and corners (measured)

The game counts them itself. Read in every fourth picture of all 90 races, each driven to the finish with its ghosts, 77 250 pictures:

| | Stadium | Desert | Rally |
|---|---|---|---|
| Polygons, mean | 1043 | 943 | 1049 |
| Pictures with more than 1500 | 12 % | 9 % | 12 % |
| Corners, mean | 3257 | 2593 | 2735 |
| **Races that hit the limit of the DS at some time** (2048 or 6144) | **11 of 30** | **6 of 30** | **9 of 30** |

- **The game itself is at the limit.** What is drawn last is then missing. In Stadium it is the corners that run out, not the polygons.
- **From 2000 polygons on it draws less in the distance,** and from 1860 down it goes back (`src/overlay2/ov002_race_track.cpp:927-960`). It looks at polygons only, so **nothing helps when the corners run out.**
- **Tried with greedy blocks,** four of them on a track of eight: 504 polygons each fill the 6144 corners, and with 2040 each the arch of the checkpoint is gone. It does not crash, and in the emulator it does not become slower.
- So a block should have **no more than the game's own:**

| | Near: half have up to / most | Far: half have up to / most | Collision: half have up to / most |
|---|---|---|---|
| Stadium | 121 / 366 polygons | 55 / 132 | 64 / 360 triangles |
| Desert | 126 / 542 | 66 / 282 | 75 / 372 |
| Rally | 40 / 354 | 25 / 181 | 36 / 197 |

- **Strips matter:** a strip of quads needs 2 corners for each, single quads need 4. The writer here made single ones.

### 3.2 Textures (measured)

| Left in a race | Stadium | Desert | Rally | All |
|---|---|---|---|---|
| Ordinary textures | **34 800 bytes** | 47 920 | 17 392 | 196 608 |
| Compressed ones (4 x 4) | 7 936 | 3 840 | 17 920 | 131 072 |
| Colours | 13 480 | 10 528 | 10 128 | 65 536 |

Stadium was read on an own track, too: the same but for the colours, where the lower number is given.

- That is for **all** new blocks of a track together. 64 x 64 in 16 colours takes 2048 bytes and 32 for the colours: 16 of them in Stadium, 8 in Rally.
- **If there is no room the texture is left out,** and the block is drawn without a picture. Tried: with 2032 bytes left, one of 2048 is refused and one of 1024 taken.
- At most 96 textures at a time. A race has 51 (Stadium), 48 (Desert) or 58 (Rally) of its own, the same in all 30 of an environment, so 45, 48 and 38 are free. And 16 colours are cheaper than 256: those always take 512 bytes.
- **Free of cost:** the textures of the environment.

### 3.3 Main memory (measured)

As in [custom-tracks.md](../formats/custom-tracks.md) §5.1: 1.22 bytes for each byte of the files of a **kind** of block. The game's own races leave 150 KB (Stadium), 374 (Desert) and 182 (Rally) at least. An own texture stays in main memory as well,
so it counts twice, once in each model that has it. `Placement::game_memory` needs only the size of the new files to tell it.

### 3.4 The ROM

- **The toolkit's own copies use another room:** the 147 442 bytes of names within the archive that the game skips ([own-blocks.md](own-blocks.md) 7.1). What follows is behind the archive, and using it changes the table of files.
- 133 620 bytes are free. Packing all files again as well as zlib can gives about 130 000 more (worked out from samples).
- The hill with its texture takes 8.3 KB packed. The game's own blocks take about 6 KB (near, far and collision).
- So 15 to 20 blocks fit, twice as many after packing again, and more than anybody needs in a copy of 64 MB.

**How much could a new block take, then?** Near 120 polygons, far 50, one texture of 64 x 64 in 16 colours or those of the environment, 60 to 100 triangles to drive on. With that, a track with five to ten new kinds should be nothing special for the game (worked out from the above, not tried).

## 4. Adding a block (read before it was tried)

**Tried since:** [own-blocks.md](own-blocks.md) 7.7, and whether to offer it in 7.8. What follows was read beforehand. It held, but for the index: it need not grow.

**Most of it is data.** The program asks its catalog for everything about a block, and the catalog is a Lua file ([track-pieces.md](../formats/track-pieces.md) §1).

| | What stands against it |
|---|---|
| **Number** | One byte. Free of 1 to 254: 130 in Stadium, 150 in Desert, 80 in Rally. A save has 8 bits for it |
| **Catalog** | A new row in `TrackPieceLayout.luac`: number, footprint, two costs, names of the models. Needs a writer for Lua chunks |
| **Footprint** | **58 fixed ones,** in the program's code. Any of them can be used again. A new one means new code (`TrackPieceShape0..57`, `ov002_track_piece_catalog.cpp:89-321`). An unknown number becomes shape 0, one cell |
| **Role** | Start, finish, multilap and checkpoint are lists of numbers **in the code.** A new block is none of them. Exception: Stadium's 55 and 56 are checkpoints for the program and in no catalog, so they are free. They need a row in `PieceData.luac` |
| **Files** | New names, so `vfs.bin` and `vfs.dat` have to be written anew. The form is known completely |
| **The editor's bar** | The folders are Lua tables, too: up to 10 entries each, the game has at most 5 |
| **Icon** | The cell with the block's number in `StadiumBlocks` (255 cells), `DesertBlocks` (256), `RallyBlocks` (254): there is one for nearly every number, but its picture would have to be put in |
| **Shop, lock** | None: what the shop does not list is not locked (`isBlockLocked`, `src/io/progression.cpp:358-372`) |
| **Fixed numbers elsewhere** | Few: 57 and 45 (Rally's pillars), 2 and 3 (painting roads), 128 and 129 (the ring), six per environment that are never left out of the picture. New ones meet none of them |

- **So: adding looks possible without changing the program,** for blocks with one of the 58 footprints and without a role. What is missing is a writer for Lua chunks and one for the index.
- **The danger is in the saves.** A track with a new block, loaded in a game without it, crashes: the catalog gives nothing for an unknown number, and the game uses that (`ov002_track_piece_catalog.cpp:473-484`). That holds for sending a track to a friend, too.
  With a *replaced* block it only looks and drives differently there.
- New footprints and roles would need changed code in overlay 2. Not looked into.

## 5. How people would get it

**Never a ROM.** Two ways, and they do not exclude each other:

1. **The toolkit makes the copy (the better one).** Somebody shares a **block**: a small file with the model, the texture and what is driven on. The person opens it in the app beside their own game, picks the block it takes the place of, and gets a new copy
   of their game. Several blocks from several people go together, the app can measure (3) and warn before, and own blocks and the copy come from the same place.
2. **A patch file** for people without the toolkit. It fits exactly one combination of blocks.

| Form | Size for the texture / the hill | |
|---|---|---|
| **BPS** | **1.8 KB / 8.5 KB** | Can say *copy from there*, and has checksums of the original, the result and itself: it refuses a wrong game. Many patch programs take it. Written and applied here for the experiment, the result was right |
| xdelta (VCDIFF) | not made, should be similar | Widespread for DS games |
| IPS | 306 KB, nearly all of it the game's own list of files, moved by some bytes | Only up to 16 MB, no checksums. **Unsuitable** |

- **What is in the patch** is only what is new. If a block was made by changing one of the game's, its shape is still partly the game's. A block of one's own has nothing of it but names.
- **The person's file is never written.** The rules of [into-the-game.md](into-the-game.md) §2 hold here as well: a new file, read back, nothing overwritten. `tmds-files` has that.
- Before: the SHA-1 of the ROM has to be the known one. **After: the copy is not "the supported ROM" any more,** so the toolkit has to know its own copies again, or keep working with the original and lay the blocks over it.
- **A drive on a changed block is no drive on the game's track.** Ghosts and times need the block in their mark, not only its number.

## 6. What it would take

| Step | What | Depends on |
|---|---|---|
| 1 (done) | **Blocks laid over the game's files** in the toolkit: the app and the simulation use a changed model and `.hzc` without a copy of the ROM | nothing. It is what M23 needs, too |
| 2 (done) | **Writer for `.hzc`** in `tmds-core`, with the game's own `buildGrid` as a comparison | small; the crude one here has about 50 lines |
| 3 | **Writer for `.nsbmd` with `TEX0`:** strips, few corners, small textures | the way in from Blender (M22). The crude one here has about 200 lines and makes no strips |
| 4 (done, for shapes) | **The copy:** the archive, the file table, the header; a BPS file | about 100 lines here |
| 5 | **Measuring before:** polygons and corners along a track, textures, memory | the camera and the drives are there; the limits are in 3 |
| 6 | Adding blocks: writers for Lua chunks and the index | 1 to 4, and a try of its own first |

## 7. Not proven

- **A real console.** Two emulators only. The header of late DS games has a signature behind it (0xF80), and this ROM has one. The copies of this experiment change the header (0x80, 0x15E) and the table of files. Whether a DSi or 3DS minds that was not tried. **The toolkit's own copies change neither** ([own-blocks.md](own-blocks.md) 7.1), and no console has tried those either. The two fields could also be left
  as they are, since the game does not read them; not tried either.
- That a greedy block is no slower on a console. The emulator's drawing is faster than the real one.
- Pictures along a track with new blocks in Desert and Rally: there only what is driven on was changed.
- Adding: everything in 4.

The tools of the experiment, the pictures and the traces are not in this repository, since they hold data of the game.
