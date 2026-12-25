# Blocks of one's own (M23, first part): the file, and driving on them

**State: decided (6). Built: shapes, placing by kinds, `wearing`, the fingerprint and part 4, the file, `tmds blocks check` and `make`, driving and checking with `--block`, and a copy of the game with blocks replaced, looks included, and its patch (7).** It covers steps 1 and 2 of [real-ds.md](real-ds.md) 6: own blocks in the toolkit, without a copy of the game. **What cannot be changed once a drive is stored:** the fingerprint (4.1), how neighbours are counted and how shapes are named and numbered (3.1).
**(measured)** was counted for this page, **(read)** is from the code, **(?)** is a guess.

## In short

- **A block of one's own wears the number of one of the game's.** From that one it has footprint, role, pillars and where a car is put back. Its own are the look and what is driven on.
- **The placed track carries its own blocks with it.** There is no switch for the whole program and no changed game file. Whoever has the track has the blocks; whoever has none gets the game's.
- **Two ways to use one, one mechanism:** in place of a game's block on a track (first), and as a block of its own beside the game's (when the builder is merged).
- **Only the shape makes it another track.** Then the fingerprint is made of `tmds-layout-2`, which adds the checksums of the own shapes that are driven on. Another look alone changes no drive and no fingerprint.

## 1. The file: `name.tmdsblock`

A plain zip file, not squeezed, laid out as strictly as the exported library, by the same code (`tmds_core::plain_zip`): one entry behind the other, nothing hidden between them. People can open it, and take the model out again. **An entry that this version doesn't know is skipped and kept** when the file is written again.

- **At most 256 entries.** A name has 1 to 64 letters, figures, `.`, `_`, `-` and `/`. No part of it is empty, `.` or `..`, no name is there twice (also not in other letters: `A` and `a`), and none is the folder of another one. The toolkit never uses a name as a path, but other programs do when somebody unpacks the file.

| In it | |
|---|---|
| `block.json` | what follows |
| `ground.hzc`, `raised.hzc` | **What is driven on,** in the game's own form, grid included |
| `ground.glb`, `raised.glb` | **The look,** byte for byte as it came (model-import.md 9, on the branch `models`) |
| `ground-far.glb`, `raised-far.glb` | The look in the distance |

```json
{ "format": "tmds-block", "version": 1, "needs": 1,
  "id": "5f0c9a1be2d34477", "revision": 3, "name": "Small hill", "author": null, "licence": null, "changed": "2026-12-24",
  "stands_for": "sta/0x02", "size": [1, 1, 1],
  "made_from": [{ "block": "sta/0x02", "shape": true, "look": false }, { "car": "rally/3", "shape": false, "look": true }],
  "based_on": [{ "id": "77aa01c2d3e4f506", "revision": 2, "name": "Hill", "author": "Jo", "licence": "CC-BY-4.0" }] }
```

- **`block.json` means the same to everybody:** a field that is there twice is refused, however deep and however it is written, since each program would take another one. **A whole number that does not fit into 64 bits is refused** as well: we could not give it back as it was. Whoever needs one writes it as a text.
- **Everything but `block.json` may be missing. What is not in the file is the game's,** but for the look in the distance: without one the near look is shown there, too. So a new paint is a file with a look only, and nothing of the game has to be in it. A block needs at least one shape or one look.
- **`stands_for`** is one of the 314 blocks of the editor. It gives the environment, the footprint (58 there are, in the game's code), role, pillars and trigger. **`size`** repeats the footprint in cells, so that a file can be checked without the game; with a game open the two have to agree.
- **Ground and raised** are two shapes for about half of the blocks: Stadium 62 of 124, Desert 69 of 104, Rally 24 of 86 (measured). There a file with only one of them changes only that one. **The others have one for both:** there `ground` stands for both, and a `raised` is refused. The zeppelin and the balloon have three, of which the game picks one by chance; an own one stands for all three.
- **`id`** is random and made once, **`revision`** counts up. They answer *Is this a newer version of Small hill?* They never decide whether a drive counts: only the checksums of the shapes do.
- **Somebody else's change is another block:** it gets a new `id`. A block is never replaced because the numbers fit: the person is asked, and sees whose the two are.
- **`based_on` says who had a part in it,** the last one first: of each version `id`, `revision`, name, author and licence, as they stood there. So one can still ask them when their file is gone. At most 100; then no more can be added, and nothing is cut off in silence.
- **`changed`** is the day, no more.
- **`licence`** is one of a short list: `CC0-1.0`, `CC-BY-4.0`, `CC-BY-SA-4.0`, `CC-BY-NC-4.0`, `ask` (nobody may use it without asking). `null` means that nobody has said anything, and *Share* asks then. One that a version does not know counts as `ask`.
- **A change cannot allow more than what it was made of.** `Licence::may_follow` knows it: after `CC0-1.0` anything; after `CC-BY-4.0` anything but `CC0-1.0`; after `CC-BY-SA-4.0` only the same; after `CC-BY-NC-4.0` the same or `ask`; after `ask`, one that nobody knows, or none, only `ask`. `make` and `check` say so and refuse nothing: somebody may have asked.
- **Fields that nobody knows** are written back, as in the track's file (track-builder.md 4.5, on the builder's branch). **`needs` only rises for what has to be understood:** something that changes what is driven on, or how the block stands.
- **Before a block is shared,** the names inside its `.glb` are shown: objects, materials, pictures. Blender puts names of people and folders there.
- **Surfaces** are in the `.hzc`, a number for each triangle. `tmds blocks check` says them in words.
- **Room for the look in the DS's own form (M25), optional:** `ground.nsbmd`, `raised.nsbmd`, `ground-far.nsbmd` and `raised-far.nsbmd`. These names are taken for it. A reader from before skips and keeps them, which today's version does.
  - **So a ready one can be out of date:** somebody with an older version changes the look, and the `.nsbmd` of the old one stays in the file. Therefore `block.json` says for each what it was made of, by the SHA-1 of that `.glb`: `"ds": { "ground": { "from": "<40 digits>", "writer": 1 } }`. **One whose `from` is not the checksum of the look that counts there, or that has none, is not used** but made anew. *That counts there:* without a `.glb` for the distance that is the near one, so a `ground-far.nsbmd` made out of the near look names `ground.glb`.
  - **And by which writer:** `"writer": 1`, a whole number that goes up whenever a writer makes something else of the same `.glb`. One from an older writer than one's own is made anew, as long as the `.glb` is there. One from a newer writer is used.
  - **As built:** `tmds blocks make --game` puts them in (`BlockFile::set_ready_look`), and `ready_look` gives one only if its `from` is right. **Whoever has the writer uses a ready one only if a newer writer made it,** and only if it is a whole file of the game's form: what the same writer would make is made anew, so nobody has to believe a stranger's file. One with lamps of the game's own block in it, which the game needs and the `.glb` does not have, is not put into the file.
- **Names that are taken for a base of one's own:** `base/ground.hzc`, `base/raised.hzc`, `base/ground.glb`, `base/raised.glb`, `base/ground-far.glb` and `base/raised-far.glb`. A block that comes back from Blender and is then lifted needs what it was before that. The entries without `base/` are always what counts for driving and looking.
- **A file that has only the recipe,** without shapes and looks, has `needs` 2. A version from today refuses it as newer. It would take *not there* for *the game's* otherwise.
- **Names that are taken for the block editor** ([block-editor.md](block-editor.md) 8): `recipe.json`, what somebody has done to a block (`BlockFile::recipe`; one that this version understands is no unknown entry, and holds nothing of the game); and `pictures/`, the pictures it needs, called by number (`pictures/1.png`), **never by the name of the person's file.** `made` in the recipe holds the checksums of the shapes **and of the looks** that came out of it, so that a look changed elsewhere is noticed as a shape is.

**Where the corners are:** x to the left, y up, z ahead, as in the game's files and in glTF; Blender turns that by itself (its z is y here). **0 is the middle of the block's first cell, on its ground,** not the middle of the block: if it has more cells, they lie towards less x and more z. One of 5 x 5 cells reaches from -144 to 16 in x and from -16 to 144 in z. 311 of the 314 blocks have every cell of their `size` (measured).

**How a shape is written, so that times stay alive:**

- **Whole numbers in, and one fixed order.** Corners are whole numbers of 1/4096 m, each once, sorted by x, y, z. A triangle begins with its first corner in that order and keeps its direction; triangles are sorted by their corners. So the order in which Blender writes a mesh changes nothing.
- One material, always called `own`, without values; a surface for each triangle; the grid as the game's own `buildGrid` makes it, with 6 cells for every 32 m along x and z and 2 for every 16 m of height, rounded, at least one such lot. That is how 760 of the game's 771 files have it.
- **If a new version has the same triangles and surfaces as the last one, the bytes of the last one stay,** even if a later writer would make others. A shape that is in a valid block is never written anew.
- A test holds a file whose bytes must never change.

**What a reader refuses in a shape,** besides what is damaged. Nothing can be added to this list once there are drives, or they would lose their ground:

- no grid; other materials, or text in the material's values; a surface outside -1 to 11; bytes behind the end;
- a corner that no triangle uses, or that is there twice; a triangle without any area; the same triangle twice, with the same surface or another (the other way round it is another one);
- a shape that is thinner than 51 raw (1.2 cm) along an axis, but not level;
- a grid that does not hold all corners, that reaches further than 512 m from the middle, or has cells smaller than 8 raw (2 mm) along any axis. The drop at a start is 10 m long, so it goes through 5120 at most. With cells below 0.63 raw the game itself loses its direction, stays in the first cell and misses the shape (measured, and the same here). What the toolkit writes has none below 8.8.
- **The size 0 along an axis is allowed only where all corners are level:** where all of them have the very same whole number (1/4096 m) on that axis. A flat road has it, in the game's own files as well: `buildGrid` makes it so, and the game and the simulation can deal with it. A negative size is never allowed.

**For every `.hzc`, the game's too: each entry of the grid belongs to exactly one cell,** as in all 771 files. Otherwise 256 KB could unfold to 4 GB. It does **not** refuse a grid that a later writer would make in another way; `check` says so.

**Limits before anything is read:** 64 MB for the file, 8 MB for a model, 256 KB for a shape, 256 KB for `block.json`; 2048 triangles, as in the simulation. At most 32 different own blocks on a track.

### 1.1 Nothing of the game, or it says so

- **`made_from`** is `null`, or a list of what of the game was changed: `{ "block": "sta/0x02", "shape": true, "look": false }`, or `{ "car": "rally/3", ... }`. `tmds blocks make` writes it by itself, from comparing and from the notes in the `.glb`.
  - **Whatever stands there and nobody understands counts as *something of the game*, and is kept as it is,** also if it is no list at all. A later version may name more than blocks and cars.
  - **It only ever grows.** A new version, or a block based on this one, keeps what was said, also when nothing of the game is found in it any more. Whoever has replaced everything makes a new block.
- **There are three answers,** and *Share* takes only the second:

| `something_of_the_game` | |
|---|---|
| `yes` | Found by comparing, said by a note in a look, or said by the file |
| `nothing_found` | **All of it was compared,** and nothing was found |
| `nobody_can_say` | Nothing was found, but not all could be compared: a shape without the game at hand; a look, also where it was compared and nothing was found; an entry or a field that only a newer version knows |

- **It is not believed, but compared:** with a game open, how many triangles have all three corners exactly where one of the game's blocks has them. `tmds blocks check` says it in its first line: *212 of 270 triangles are exactly those of the game's block sta/0x02.* Without a game it says what the file says of itself, and that nobody has compared it. **A look** is known by our notes in the `.glb`, if they are still there, and by comparing (1.2). Of a note only names like `sta/0x02` and `rally/3` are ever shown; anything else is *something unknown of the game*, since a stranger can write there what they like.
- **From 4 equal triangles on it is *made from* (measured).** The game's corners lie on no round numbers: shapes made of corners on whole metres, flat fields and hills have 2 in common with one of its blocks at most, and all 560 shapes of the game with at least 4 triangles are told as what they are. Which way a triangle faces does not matter. **A shape that somebody has moved or turned as a whole is not found,** and `check` says so.
- **A lifted block of the game is found as well,** though hardly a triangle of it is left: a hill keeps the corners of the block it was made of, seen from above, also where its triangles were folded. From 8 such places on, if they are half of those where the block has corners, it is *made from* it. Measured with the game's own shapes, every corner lifted and every triangle cut into four: 528 of 560 are told. Of 1120 made-up shapes none is: dense fields meet up to 10 places by chance, but never more than a sixth of a block's.
- **A block with something of the game in it is for one's own computer.** The page about models (model-import.md 9) says so already: it cannot be shared. The file may exist, the toolkit marks it, and *Share* refuses it. **On a track it goes along as a difference** (**built**, [track-builder.md](track-builder.md) 9.6): what was done to its points and grounds, put together by the other person's own game. **Later** also by itself.

### 1.2 A look beside the game's

Notes get lost on the way through another program. So `tmds blocks check --game` compares what is in a look with all 1747 models of the game (`tmds_models::open::GamesLooks`; about two seconds, once for all looks):

- **Pictures,** each one in the file, also those that nothing in it shows. **The same pixels: it is the game's,** and the answer is `yes`. One that only looks like it is said by name, with the one of the game, and changes no answer.
- **Shapes,** as the DS gets them: 4 triangles with the very corners of a model, or half of its corners and at least 8. Then the answer is `yes`, too. Corners on whole quarters of a metre do not count: whoever builds something level has them where the game does.
- For programs it is in `looks_compared`, one entry for each look: `pictures`, `pictures_not_read`, `pictures_of_the_game` (`picture`, `of`, `games_picture`, `is_the_same`), `shapes`, `shape_copied_from`.

| Measured | |
|---|---|
| The game's models by their shapes, without any note | 1720 of 1747; with every triangle cut in two 1700; a quarter of each 1590. The others are little more than a square |
| Made-up shapes, flat ones and hills on nets of 1 to 32 m | 0 of 288. Before corners on round numbers were left out, flat ones were taken for the game's |
| The game's 244 pictures: how alike they are to themselves, made twice as large; with every pixel up to 20 lighter or darker; as grey ones. From 0.98 on it is said | half of them 1.000; 1.000; 0.997. The worst tenth 1.000; 0.992; 0.974 |
| Made-up pictures (spots, stripes, squares, frames, runs of light) beside all of the game's | 0.961 at most, but 0.984 for plain discs. So *alike* proves nothing |

**What is not found can be there all the same:** a picture that was cut out, put together from several or painted over; one from the game's menus (158 files, which are no models); a shape that was moved, turned, raised or made larger. Therefore a look in which nothing was found is still `nobody_can_say`, and `check` says why.

## 2. How the toolkit gets at them

**The overlay is part of the placed track, not of the game's files.** Each `PlacedPiece` says which own block it wears, if any, and the `Placement` holds these blocks. Nothing is laid over the game's file system.

- **Nothing can leak.** A list of files laid over the game would hold for every track that is opened: the search for a ghost's track, the medals, the library's own fingerprints of the 90 races would all see the changed block. Here the game's track next to it is untouched.
- **Nothing can be forgotten silently.** An own look or shape has a name of its own that begins with `own-`, which the game cannot have. Who does not know of own blocks and asks the game's files gets *not found*, never the game's block instead.
- **The simulation needs one question more** (`TrackMap::new` asks the placement before the file; the drop at the start does the same in `tmds-core`), about ten lines in `tmds-sim` (?). `World::load`, the app's `ground_of`, headless and the command line are then right without a change.

**Look and shape come from the placed track,** each asked by the name that a piece has:

```rust
// tmds_core::blocks
let track = track.wearing(&library, &vfs, &[block])?;      // way 1: in place of the block it stands for
// For each `model` and `low_model` of a placed piece:
let look = track.placement.own_look(&piece.model);         // Option<(&Arc<OwnBlock>, &Look)>; None: a model of the game
// For each `collision_name`:
match track.placement.shape_source(name) {
    ShapeSource::Own(shape) => shape.mesh(),               // an Hzc
    ShapeSource::Game(path) => read(path),                 // this file of the game
}
let own = track.placement.own_part(&piece);                // Option<(&Arc<OwnBlock>, &Part)>: what the piece wears, for its height
let (model, low) = piece.games_models();                   // what the game has there, whatever look the piece wears
```

- The name of a look holds a checksum of its contents, so whoever keeps loaded models by name never shows an old one. Shapes are named otherwise (3.1), and only within one track.
- **How long that takes** (measured in a release build, on a computer that was busy with other things; half of 30 took less, all took less than the number in brackets):

| | 98 triangles | 968 | 2048, the most |
|---|---|---|---|
| `Shape::build` | 0.13 ms (0.5) | 1.3 ms (1.6) | 2.5 ms (4.2) |
| `findings` (5.1) | 0.16 ms (0.3) | 1.0 ms (1.1) | 1.7 ms (3.4) |
| `Track::wearing`, a track of 51 pieces | 0.21 ms (0.7) | 0.32 ms (0.5) | 0.30 ms (0.8) |

  So all three fit into a picture while somebody drags a hill. The world for driving (`World::load`) comes on top and was not measured. While dragging, give `Shape::build` no `last`; give it when the version is stored.
- **`OwnBlock` is a plain struct,** made by naming its fields: there is no `from_parts`.
- **For the author of the models:** *Your block's look on the track* is an `OwnBlock` with a `Look` of the `.glb`'s bytes and no shape, then `wearing`. If the `.glb` has a collision shape, its corners (whole numbers of 1/4096 m), triangles and surfaces go through `Shape::build`, which writes the `.hzc` and says what is wrong with it. The `.glb` is never looked into here.

## 3. Two ways to use one

| | 1. In place of a game's block | 2. As a block of its own |
|---|---|---|
| What | On this track every `sta/0x02` is mine | `sta/0x02` and mine stand side by side |
| Where | Any race or platform track, the game's or an own one | A track that was built here |
| Kept where | Nowhere: chosen for the open track. The drive says which (4.2) | In the track's file: `needs` 4 (2 is for solutions of puzzles, 3 for the shared track file), a list `own` with `id`, `name`, `stands_for`, both checksums and the recipe, and a list `wears` that says which of `blocks` wear them ([track-builder.md](track-builder.md) 9.3) |
| On a real DS | M25 *replace*: exactly this, for all tracks (7) | M25 *add*: possible, tried in an emulator, not offered yet (7.7, 7.8) |
| Proven | 43 drives in the real game | 6 drives in the real game, beside the old block and alone (7.7) |
| Waits for | nothing | the builder's merge |

**Way 1 comes first.** It needs no other file and no other window, it is what the 34 drives have proven, and it is what somebody wants to do first: drive over it on a track they know. Way 2 is the same thing with a list instead of *every*.

- **"Everywhere" is a wish of the window, not a state of the game:** *Use my hill for the plain straight* is remembered and applied to each track when it is opened.
- **Replacing the block is the same as replacing its files:** no two blocks share a model or a shape, near or far: 1640 files (measured). Pillars are shared by some of Rally's blocks, and those stay the game's (3.1). So way 1 and a copy of the game (M25) are the same drive: 40 drives in the real game, six of them into pillars that two such blocks share.
- **The 24 blocks in no game's track are offered first for a copy of the game.** For way 1 they would be of no use on the game's tracks, since none has them.
- **What follows for a game's track that wears an own shape:** it is not that track any more. No medals, no medal ghosts (they would drive through the hill), no *my best* of the real one. With only another **look** all of that stays.
- **Not in the first version:** puzzles, pillars of their own (Rally's 88 parts), new footprints, new roles.

### 3.1 Kinds, neighbours and names

These rules decide drives, so they are **as permanent as the fingerprint**, and stand in [studio-ghost.md](../formats/studio-ghost.md) 2.5 and 2.6, too.

- **A kind** is the number of a block and two checksums: of the own shape on the ground and of the raised one. **A checksum is 20 zero bytes if the block has no such shape, or if no piece of this block on this track is driven on it.** Kinds that are then equal are one kind. One with two zeros is the game's block.
- **Neighbours are counted by kind.** The game gives blocks *of one number* that touch each other separate meshes ([collision.md](../formats/collision.md) 2.1), since one mesh can only be in one place. Here two pieces are alike if both have the same number and the same kind.
  - Every plain straight replaced by the hill: all are one kind, the game counts one number. The same.
  - The hill beside the game's straight: two kinds here, and two numbers in a game to which the hill was added. The same.
- **An own kind's shape is called as the game calls the block's, with `own-n-` in front** (`Tracks/Sta/own-1-StraightAir`), at both heights: also where it has no shape and the game's is used. So names are shared among one kind just as they are in the game, and never between two. If it had the game's own name where it has no shape, a raised hill and a raised straight beside it would share one mesh, and one of the two would lose its ground.
- **Pillars always keep the game's names,** whatever stands on them, with the variant of the block above them and with the game's shapes. So it is in the real game, for a replaced block and for an added one (7.7).
  - **The catch:** blocks with the same pillars share their meshes, and a mesh can only be in one place. Each counts its own neighbours only, so where two raised ones stand side by side, both can have the variant 0, and **a car drives through one of the two pillars.** The game itself has that between 0x2d, 0x38, 0x3f and 0x4c, and between 0x5e and 0x5f, all in Rally.
    It holds as well for the own block beside the game's, and for two own ones of one number. `check` says it for a block with pillars (`tmds_core::tracks::PILLARS_NOTE`), and the editor should where somebody puts two side by side.
  - Decided on 2026-12-25. The first rule gave mixed kinds pillars of their own, which no copy of the game could have agreed with in every case.
- **Kinds are numbered by their first use** in the order of the race, from 1.
- A red and a blue hill with one shape are one kind here. As two *added* blocks in a game they have two numbers. That changes no drive but by pillars, so with pillars only one of them can be added (7.7).

## 4. The fingerprint

**What it has to do:** a drive counts for the same ground only. Not for the game's track, not for an earlier version of the block. And every fingerprint that exists today stays as it is.

### 4.1 `tmds-layout-2`

**Only if at least one piece has an own kind (3.1).** Otherwise it is `tmds-layout-1`, byte for byte as today. SHA-1 of, with P pieces and K own kinds:

| Offset | Bytes | |
|---|---|---|
| 0 | 14 | `tmds-layout-2` and a 0 byte |
| 14 | 1 | Environment: 0 Stadium, 1 Desert, 2 Rally |
| 15 | 1 | Laps, as the track stores them |
| 16 | 2 | P, u16, little-endian: 1 to 127 |
| 18 | 5 P | For each piece, in the order of the race: id, x, y, z, rotation. **The id is that of the block it stands for.** Offsets 14 to here are exactly those of `tmds-layout-1` |
| 18 + 5 P | 1 | K: 1 to P |
| 19 + 5 P | 41 K | For each own kind: the number of the block it stands for (1), the checksum of the shape on the ground (20), of the raised one (20) |
| 19 + 5 P + 41 K | P | For each piece: 0 for the game's block, n for the nth own kind |

A checksum is the SHA-1 of the whole `.hzc` file, or 20 zero bytes as in 3.1.

**There is one way to write it.** `parse` refuses: two equal entries; an entry with two zeros; a kind that no piece has, or kinds that are not numbered by their first use; a piece whose id is not the number in its entry; and everything that it refuses in `tmds-layout-1`. **After placing, `TrackLayout::of` has to give the same bytes again,** or the layout is refused: only then is it known which shapes are driven on.

- **The number stands in the entry,** although it follows from the pieces: so an entry means something by itself, and part 4 (4.2) has the same ones.
- **The checksum covers all of the file, grid included.** The grid decides which triangles are looked at and in which order, and with that a drive. So no future change in our writer can make the same fingerprint mean another drive, and anybody can work it out with any SHA-1 program.
- **What is not driven on is not in it.** A new version of the hill that only adds a raised shape leaves the times of all tracks alive that have it on the ground, and so does painting one of three hills blue.
- **A block with only another look is never in the list,** also beside one with an own shape. Look, name, author, `id` and `revision` are not in it either. The car cannot tell them apart, and that is what decides today, too.
- **The way does not matter:** every plain straight replaced by the hill, or a track built with hills only, are the same track.
- **A block with one shape for both heights** has it as the one on the ground, and zeros for the raised one.
- **`plain()`** gives the same track with the game's blocks, as `tmds-layout-1`: offsets 14 to 18 + 5 P behind the old head. It answers *is this one of the game's tracks?* wherever a layout could leave the computer.
- **SHA-1** finds accidents, not forgeries, as in the rest of that format. Whoever wants to be sure drives the ghost again.
- **Whatever this cannot say gets a new head, never a new meaning.**

**A second lock is there already:** a ghost has the hash of the meshes that were driven on ([studio-ghost.md](../formats/studio-ghost.md) 2.6). Should some place forget to ask, the check still says *cannot be checked*, not *the same*.

### 4.2 In a ghost's file

- **The fingerprint's field stays, 20 bytes,** and the block's version stays 1.
- **Older versions** find no track with that fingerprint and say so, as long as our block is whole. **If it is damaged they go by laps, checkpoints and the start,** and can then take the drive for one of the game's track. From now on: **if our mark is there but the block is broken, or of a newer version, no track is named.** The library says that it fits none, and it is not put on an open track: a broken one should be sent again, a newer one needs a newer toolkit.
- **Without our block** a drive over the hill looks like one of the game's track to everybody. So the game's part alone is not given away for a track with an own kind.
- **Part 1** (the layout, only if somebody agrees) holds the bytes of 4.1. Older versions cannot use it and keep it (read: `Block::parse`). It names the shapes, and never has them inside.
- **Part 4, new, always written with an own kind,** without bit 15: the fingerprint of `plain()` (20 bytes), K (1 byte), and the K entries of 4.1. Only with it can anybody say *Driven on Stadium A2 with a block of your own in place of the plain straight*, find both, and open them. (Part 2 is taken by training, 3 by hunting.)
  - **It only helps to search.** Whether it is the right track is decided by the fingerprint, once track and blocks are together. If that comes out otherwise, part 4 is ignored, as is one that is not written as here.
  - **Where somebody is asked whether the layout may go into the file,** it is said that whoever gets several such files can see which drives belong to one track. That holds for the fingerprint alone, too.
- **The name of the game's track is not written** as the hint, or older versions would show it there.
- **The balloon** (offset 38) says which of the game's three shapes was driven on. A balloon with an own shape has only that one, so it says 0 then. If a track has an own kind and **a balloon of the game's besides,** the number is still needed, and still there.

### 4.3 The one place that is asked

**Everybody who has a placed `Track` asks `Track::identity()` or `TrackLayout::of(track)`, and both see the own blocks by themselves.** `wearing` makes a game's track with an own shape into `own/race/stadium/<fingerprint>` (`CustomSource::Layout`), without medals. So every place that asks `source.as_custom()` treats it right from the start.

| Place | Has to change |
|---|---|
| **`tmds-core`** `ghosts/write.rs`: `of`, `parse`, `to_track`, `piece_count` | **yes,** here is the change. `to_track` needs the blocks, too, and fails without them |
| `ghosts/write.rs`: `of_blocks` (builder) | **yes:** takes who wears what |
| `ghosts/write.rs`: `of_packed`, and `PackedTrack::identity` (saves) | no: a save cannot hold an own block |
| `custom/track.rs`: `Track::identity`, `with_balloons` | `with_balloons` takes the blocks along |
| `custom/write.rs`, `saves add-track` | **refuses** a track with an own shape: the game would show its own block there. Only the page *Into the real game* packs one, together with a copy of the game that has it |
| `tracks/place.rs`, `mod.rs`: placing, the three comparisons of numbers, `models`, `collision_files`, `bytes_to_load` | **yes.** The two lists name the game's files only |
| **`tmds-sim`** `map.rs`: the shape; `TrackId` | **yes,** both. `TrackId` tells the balloon by the name of the model, which another look changes: it has to go by the shape's |
| `ghost.rs`: part 4. `fits` | part 4 **yes;** `fits` no |
| `ghost.rs`: `write_plain`, and a broken block | **yes** (4.2) |
| **Builder** `build/mod.rs`: `BlockKit::fingerprint`, `at_hand`, `had`; `Before`, `Layout` | **yes,** with way 2 |
| `build/commands.rs`: `begin_with` (build on the open track) | **yes:** it copies the numbers only and would silently lose the own blocks. Until way 2 it refuses |
| track-builder.md 4.6, sharing: what of it is the game's | **yes:** compares `plain()` |
| **Own tracks** `Race::of`, `Race::new` | no |
| `jobs.rs` (`other_track`) | not for the fingerprint, but **yes** for a broken block (4.2) |
| `headless.rs`: `open_own`, `placed` | no; opening one with blocks is new |
| **Hunting:** my best, *Against*, storing by itself | no: all by `Race::source` and `Links::places` |
| **Ghosts** `drive_cmd.rs`: `built_in`, `find` | `find` also tries the blocks that were given, by part 4. **Done** |
| `drive_cmd.rs`: `--include-track` | **yes:** asks `plain()`. Otherwise a game's track with one own block would go into the file as if it were the person's. **Done** |
| **Library** `on_track.rs`: `prints`, `know_own_tracks` | no: they place the game's and the saves' tracks, without blocks |
| `on_track.rs`: `know_built_tracks` | by the builder's `packed`, with way 2 |
| `on_track.rs`: the sentence and *Watch it* for a drive whose track is not found | **yes:** by part 4. Otherwise it says *Open the save which has that track*, which is wrong here |
| **Training** (`tmds-py`, `store.rs`, `course.rs`) | no: it keys by fingerprint **and** meshes |

**For those who build the window** (`tmds-app`, on `blocks`), where the picture would not follow the race:

| Place | What happens without a change |
|---|---|
| `tracks/mod.rs:1421`, `place` | Another picture of the balloon places the track again from its source: **the hill is silently gone from the picture, while the race still has it** |
| `tracks/mod.rs:1343` | The balloon is told by the name of the model, which another look changes |
| `tracks/mod.rs:1503` | Shows the game's author time and file name for a track that is not the game's any more |
| `tracks/own.rs:274` (`place`) | Knows only slots of a save: *it is not in a save* |
| `tracks/own.rs:329, 336` (`open_layout`, `replace_saves`) | Look for a layout among the slots of the saves only, and close what they do not find there |
| `tracks/scene.rs:576` (`collision_overlay`) | Reads every shape from the game's files: *not in the game's files* |

I looked through `blocks`, `track-builder`, `hunting` and `gpu-training` for this list. The rows of the other branches were not checked by anybody else.

**Built now:** `tmds-layout-2` with `plain()`, part 4, `wearing`, and the refusals. The builder's rows, the window's and the library's sentence come with their authors.

### 4.4 Old shapes stay

**A shape stays as long as a stored drive names it** (part 4). If the hill gets a new version, the old shape is still needed to show and check the old drives. The library keeps it, says which drives need it, and **says so before one is deleted:** *3 drives were made on this version. Without it they can be watched, but not checked or taken over.* (For the library's author; `Block::own_ground` in `tmds-sim` names the shapes of a drive.)

## 5. How it is going to be proven

1. **Way 1 against the real game. Done** (`own_blocks_agree_with_the_real_game`): twelve changed copies and their 43 drives, through `wearing` instead of a changed game: 61 955 steps, no difference, and each drive differs on the game's own blocks. The traces stay outside the repository.
2. **Without the game:** shapes made anew from a seed, in the host build of the game's code and in ours.
3. **The grid** against the game's own `buildGrid`. **Done** (`hzc_core_vs_game.rs`): all 771 files of the game, 328 678 entries, come out of the game's code and of ours exactly as they are stored, and 4000 made-up meshes with 1 556 237 entries are the same on both sides.
4. **Kinds beside each other** (3.1) in the host build. **Done** (`own_kinds_vs_game.rs`), before the fingerprint was built: counting by kind is what the game does for one replaced number (3494 tracks) and for two numbers (4800 tracks), blocks with a role among them, and 2 249 491 updates of drives over them agree. So do starts and returns to checkpoints on own shapes.
5. **The fingerprint. Done:** all 123 tables of the game keep theirs, checked against a list made before the change by another program. A triangle, one surface, **or the grid alone** changed: another one. Look, name, revision, or a shape that is not driven on: the same.
6. **By script. Done** (`crates/tmds-cli/tests/blocks.rs`):

```
tmds blocks make SHAPES.json --game ROM -o hill.tmdsblock        corners, triangles and surfaces become a block; nobody has to write a grid
tmds blocks make SHAPES.json -o hill.tmdsblock                   the same without the game, if SHAPES.json says the size
tmds blocks make --game ROM --new-version-of hill.tmdsblock --ground-look hill.glb -o hill2.tmdsblock
tmds blocks make --game ROM --new-version-of hill2.tmdsblock --without ground-look -o hill3.tmdsblock
tmds blocks make --game ROM --based-on theirs.tmdsblock -o mine.tmdsblock
tmds blocks lift --game ROM --block sta/0x02 --shape hill --name "Small hill" -o hill.tmdsblock      one of the game's blocks, lifted ([block-editor.md](block-editor.md))
tmds blocks lift recipe.json --game ROM --name "Small hill" -o hill.tmdsblock
tmds blocks check hill.tmdsblock [--game ROM] [--json]
tmds ghosts drive ROM sta/practice/0 buttons.txt -o drive.bin --block hill.tmdsblock
tmds ghosts check ROM drive.bin --block hill.tmdsblock
tmds blocks into-game hill.tmdsblock bumps.tmdsblock --game ROM [-o copy.nds] [--patch copy.bps]
```

- **What is not given stays as it was** in a new version, and a shape with the same triangles keeps its bytes, so that drives stay valid. If a shape did change, it is said that drives belong to the version before and that this file has to be kept. Nothing is ever overwritten.
- **A new version has the same author.** Another name is refused, with a word about `--based-on`.
- **A ghost says which blocks it takes:** *sta/practice/0 with a block of your own in place of sta/0x02*, also if none is given, and tells a missing block from another version of it (`reason`: `no_block`). If blocks of one number are mixed on its track, only its layout in the file (part 1) can say which piece wears what; without that it is `no_track`.
- **For programs,** `track` is the name by layout (`own/race/stadium/...`) as soon as there is own ground, and `on_track` the game's. So nobody takes such a drive for one of the game's track by mistake.
- **Where the layout can go into the file** (`--include-track`) it is said that whoever gets several ghosts can see which belong to one track.

### 5.1 What `check` says about a shape

None of it is forbidden. The numbers are how many of the game's own 474 shapes for the editor's blocks have it: a finding is worth something only if those have few.

| `code` | | The game's |
|---|---|---|
| `too_high` | Ground more than 11 m above the floor of the block's highest cell: the game may not find the block under the car any more (real-ds.md 2.1) | 3, tops of towers |
| `outside` | Triangles that reach out of the block's cells by more than 3 m | 0 |
| `only_from_below` | Triangles that face down where nothing faces up. Loops are left out | 8 |
| `holes` | Places within the block's cells without ground with ground all around, looked for every half metre; the largest one with its size | 27, all of its blocks called *ObstacleHole* among them |
| `cracks` | Corners at an open edge less than 5 cm apart. Not said of a shape that the lifting rule has made (`made` in its recipe): 1 mm at most there, over all blocks | 15 |
| `many_triangles` | More than any block of the environment has: 360, 372 and 197 | |
| `not_in_grid`, `grid_not_compared`, `other_grid` | The grid leaves out a triangle; that cannot be said; it is not as it is written today | |
| `not_what_is_seen` | The block has no look of its own, and what is driven on is more than 5 cm from the game's ground, which is seen: how far at most, and where | |

- **Which of the game's tracks change if this block takes the place of the game's:** those where it stands at a height for which the file has something. The medals and ghosts there no longer fit. The 24 blocks that no track has are said to be so.
- **Whether it fits the real game** (7.2): room in the archive, and how much more memory a track needs. And whether its look can come into a copy, with what is different there (`looks_come_into_the_game`, `looks_in_the_game`, `looks_not_in_the_game`).
- **That a raised block with pillars can lose one** beside another one that has the same (3.1), for some of Rally's.
- **Without the game** the cells are taken from `size`, all of them.
- **Whether a look is small enough for the DS** is among what `looks_in_the_game` says.

### 5.2 Whether one sees what one drives on

For each height with a look of its own, and for a block that has only a recipe: its look, or the game's lifted, against its shape, or the game's (`tmds_models::open::not_as_seen`, `tmds_core::blocks::seen`). It needs the game. The block's page in the window says the same.

| `code` | | Of the game's own 470 forms |
|---|---|---|
| `floats` | The car is above what is seen, by half a metre and more | 31 |
| `sinks_in` | It is below it | 28 |
| `unseen_ground` | One drives on something, and nothing is seen within a metre | 19 |
| `no_ground` | A road that is seen and driven on goes on, and there is nothing to drive on | 35 |
| `unseen_wall` | A wall that a car can hit, and nothing is seen within a metre | 56 |

- **Each with the place,** the size of the largest one in square metres, how many there are, and how far the two are apart at most. For programs: `at_raw`, `area`, `places`, `apart_raw`.
- **How:** both from above, on a net of points half a metre apart; for each point of the ground the nearest height that is seen, up to 4 m away. What is within half a metre in any direction is right, so a steep slope that lies a little beside is not taken for a high one. Places below 8 square metres are not said.
- **363 of the game's 470 forms have nothing of it.** The others are mostly signs, rocks, gates and loops. **What the game's own block has at the same place, and not less of it, is left out:** all 469 of its looks, saved and used as somebody's own, get no word, and a metre higher 438 of them do.
- **On the ground** the game's own floor is always there at height 0, so a look that lies on it needs no ground of its own.
- **Not said:** what is seen and can be driven through, like a bush; the look in the distance; and what a film or the camera would show.
- **If it cannot be compared,** `seen_not_compared` says why: the look can't be made ready for the game, or it has so many large triangles that it would take too long.
- **`other_ground_than_seen`:** a shape without a look has another ground than the game's block at the same place, 8 square metres of it and more. In the real game one would drive on grass and see road. Dirt, wood, stone and kerbs drive like a road and are not told apart.
- **`not_what_is_seen` stays** for a shape without a look: in a copy of the game the game's block is seen there.

## 6. Decided in the review

| | Question | Decided |
|---|---|---|
| 1 | **The fingerprint as in 4.1** | yes, by kinds. With it the rules of 3.1, which are as permanent |
| 2 | Does another **look alone** keep the track, its medals and its best times? | yes: the drive is the same to the last bit |
| 3 | Part 4 always, or only if somebody agrees? | always. It has checksums only; without it a stored drive could not find its blocks again |
| 4 | Which way first? | in place of a game's block, chosen for each track |
| 5 | A block made by changing one of the game's | may exist, is marked, is not shared as a file; on a track as a difference |

## 7. Into the real game: a copy with blocks replaced

`tmds blocks into-game BLOCK... --game ROM [-o COPY] [--patch PATCH]`. **The person's file is only read,** the copy is a new file, and nothing is ever overwritten. Without `-o` and `--patch` it only says what would happen.
`tmds_core::game_copy` does it: `changes(blocks)` gives the files, `GameCopy::of(rom, files)` the copy, `patch` the difference, and `compare` looks at a copy.

**The copy needs a name of its own.** Emulators and flash cards find a save by the name of the game, and DeSmuME keeps all of them in one folder. So a copy with the wrong name writes times on changed tracks over the person's real ones.
Therefore it is **refused**, and not only warned of, if the copy is called like the game (in any folder), or if a `.sav`, `.dsv` or `.duc` of its name lies beside it or in a folder `saves` there (`tmds_files::belongs_to`, `saves_of`). Another name costs nothing; a save that was written over does not come back.
Saves elsewhere cannot be seen, so the sentence is always said: *Give the copy a name of its own, copy your save, and call that the same.*

**In the app:** *Into the real game* on the page of a block, and *More* in the builder for a track with such blocks ([into-the-game.md](into-the-game.md) 6.3). It asks the same questions as the command, from the same place: `tmds_models::into_game`. There is no patch there, and no added block.

### 7.1 What changes in the file, and what does not

**Only `vfs.zip` changes, and it keeps its place and its size** (0x645C00 to 0x1FDF60C). The header, both programs, the overlays, the table of files and `vfs.bin` are the original's, to the last bit.

- **Why so careful: three seals.** By [GBATEK](https://problemkaputt.de/gbatek.htm) (*DSi Cartridge Header*, about later DS titles) byte 0x1BF says which ones a game has; 0x40 is *RSA and two HMACs*. This ROM has 0x40, and all three are filled:

| Where | What it covers, by GBATEK |
|---|---|
| 0x378 | the first 0x160 bytes of the header, and both programs |
| 0x38C | the overlays of the main program **and the table of files** |
| 0xF80 | the signature: the header from 0 to 0xDFF, and with it the two above |

- **`vfs.zip` is under none of them:** none of the three names the contents of files. DSi titles also have *digests* over a whole range of the card (0x1E0 to 0x207). Here those fields are zero, and so is everything else between 0x1C0 and 0x1000 but the three seals (looked up in the ROM).
- **What that is worth:** a new archive with another end would have changed the table of files, and broken the second seal. So the copies of [real-ds.md](real-ds.md) 1.1 did. These here break none that is known.
- **Not known:** whether a DSi or 3DS looks at anything else, and whether the page is right about this very game. We did not work out the seals ourselves. **No copy was ever tried on a console,** neither DS, DSi nor 3DS. The program says so.
- **Where the room comes from.** In front of each of the 3457 files its name stands a second time, 147 442 bytes in all, and the game skips it: it goes by the list at the end. A file that needs more room pushes the next ones on, and these give up that name.
  Each file has a latest place from which on everything behind it still fits; it moves only if its own place is taken or too late. So there is a way whenever there is room at all, and as few files as possible move.
- **The game's files are never packed anew,** only moved. So the patch can say *copy from there*.
- **Before the copy is given out it is read again, every byte of it:** outside of the archive as before; the list with every field; every other file as it is packed; the new ones unpacked; what stands in front of the files, and that the room between them is empty. A test damages each single byte of a small copy, and none goes unnoticed.

### 7.2 What it says first

- **Which block takes the place of which,** at which height, by whom and under which licence. Two for one number are refused.
- **What one drives on and what one sees,** for both heights: where a shape has no look beside it, one sees the game's block and drives over one's own. And everything that `check` finds in the shapes, first of all triangles that the grid leaves out: a car falls through those.
- **Which of the game's tracks change.** Medals and ghosts there no longer fit, unless only the look is another one: that changes no drive. If there are blocks with the same cells and no role that no track has, they are named.
- **Room in the archive,** in KB, or how much is missing. About 147 KB packed; a shape of 128 triangles takes 2.
- **Memory that each block takes,** always, also if no track of the game changes: for one height, for both, and for each neighbour that touches it. For tracks of one's own it comes on top, and the game's editor, where they have to be driven first, has 330 KB (Stadium), 414 (Desert) or 388 (Rally) less than a race.
- **Memory on the game's tracks:** how much more a track needs with these blocks, beside what the fullest of the game's own races leaves: 150 KB in Stadium, 374 in Desert, 182 in Rally, measured in all 90 ([real-ds.md](real-ds.md) 3.3). Below 40 it warns.
  `Placement::game_memory` alone would promise too much there: it was made for tracks without ghosts, and in the game's races, with their three medal ghosts, it is 37 to 457 KB too high (compared with the measured ones).
- **The look comes along** ([model-import.md](model-import.md) 14): near, and in the distance wherever the game has a model for that; without one of its own for the distance the near one is there. `tmds_models::open::block_looks` makes them, and `changes` in `game_copy/blocks.rs` gets them as they are (`ForTheGame`), since `tmds-core` cannot make any.
  **A block that somebody has painted in the block editor is refused without a look that shows it:** it would drive like grass or boost and look like road. A hill without a look is not refused, and it is said that the real game shows its own block as it was. A shape made by hand with another ground than the game's gets the finding of 5.2 and is not refused.
  What is different on a DS is said for each: fewer colours, too many triangles. **A look that cannot be made is refused,** with the way out (`--without ground-look`), and never left out in silence. A block with a look only is fine.

**Refused with a reason, before anything is written,** because the real game would do it in silence:

| What runs out | When there is no copy | What the game would do |
|---|---|---|
| **Room for pictures,** of all blocks of an environment together | more than 34,800 bytes in the Stadium, 47,920 in the Desert, 17,392 in Rally; or more than 13,480, 10,528 and 10,128 for their colours; or more than 45, 48 and 38 pictures ([real-ds.md](real-ds.md) 3.2) | show the block without a picture |
| **Names** | two different pictures with one name. Ours are named after what is in them, so this takes a ready look from somewhere else | show one of them on both |
| **Main memory** | one of the game's own tracks would have less than nothing left, by the estimate that is rather too hopeful | freeze |
| **Room in the archive** | as before: so many bytes are missing | |
| **What a frame of the DS holds** | one look alone has more than 2048 triangles or squares, or 6144 corners | leave out what comes last |

- **The same picture counts once,** in however many blocks, near and in the distance (`tmds_models::open::pictures_together`). It is counted in the finished files, so also in ready looks of a newer version.
- **All blocks of an environment are counted as if they stood on one track,** although nobody has to build that. Else a track could lose pictures long after the copy was made, and nothing would say why. Whoever wants more makes two copies.
- **Only said, not refused:** less than 40 KB of main memory left on a track of the game, or in the game's editor with all of the blocks on one track. That is an estimate.
- `check` says the same of one block: `fits_into_the_game` is `false` then.

### 7.3 The patch

**BPS,** with check values of the original, the copy and itself. It has the new files in it, and places and lengths: 8.6 KB for two blocks with 128 triangles at both heights. Applied by a second program that shares nothing with ours it gives the same copy.

- **Only blocks of which `check` says *nothing found* come into a patch** (1.1), so none with a look yet. What is missing for that is below. **`GameCopy::patch` asks that itself** and takes the blocks' files, so a button in the app cannot forget it. The copy itself is a whole game and is for nobody else.
- **In its remark** (a small XML, as the form wants it) are name, version, author and licence of each block, as its file says them; that nothing of the game was found in them; that no console has tried it; and the sentence about the save. Nothing of the computer it was made on.
- **A block without a licence, with `ask`, or with one that nobody knows** is not refused, but named: *If it isn't yours, ask ... before you give the patch to anybody.*

**What is still missing before a look may go into a patch.** Comparing (1.2) is there; this is not:

1. **What is enough. Decided on 2026-12-25, not built:** nothing found, no picture that is alike, *and* the person says that they have made all of it themselves. That stands in the patch's remark with their name. Nothing found alone is no proof.
2. **The game's other pictures:** those of its menus and its fonts are not compared.
3. **What really goes into the patch is the file for the DS,** and not the `.glb`. Two kinds have to be refused for good, or compared themselves: one with lamps of the game's block in it (`has_the_games_lamps`), and a ready one of a newer writer, whose own pictures nobody here has looked at.
4. **The one place that asks:** `GameCopy::patch` asks each block by itself, so that no button can forget it, and `tmds-core` opens no look. It has to get what was compared together with the checksums of exactly those looks, and refuse any other.
5. **A test for each way around it:** a picture of the game that was made larger, cut out, or lies unused in the file.

### 7.4 Tried in the real game (melonDS)

- **The whole way, with our own tools only:** two blocks from `blocks make`, a hill for `sta/0x02` and two bumps for `sta/0xc9`, which no track of the game has; the copy from `into-game`; a track of eight blocks from the builder, put into a made-up save by `saves add-track`. Driven in the game's editor, saved by the game, raced under *Solo, Custom*.
  Only the packing of the track was done by a few lines around `NewTrack::pack`, since the builder has no command for it yet.
- **Three drives, 2877 steps up to the end of the race or of the buttons, every number as in the simulation** with the same blocks from their files.
- **3387 of the 3457 files moved and without their second name:** the menus, the editor, saving and the race are the same, picture for picture, but for the time of day in a list.
- **Without the emulator:** all 314 blocks replaced at once. On the 90 races and 15 platform tracks 5666 pieces stand on the very bytes that `wearing` gives them, and 1414 pieces and pillars on the game's.

### 7.5 A copy is not the game

The toolkit takes the original only. A file with its size and its header, but another checksum, is called *a changed copy of the game, or a damaged one. Open the original.*
**Times driven in a copy are no times of the game's tracks,** so it should get a copy of the save, too. The program says so.

**Not yet:** adding a block instead of replacing one (7.7, 7.8), a copy of 64 MB, and a button in the app.

### 7.6 For the merge with `main`

- **`never_over`** and `writing.rs` came to `main` meanwhile. `tmds_files::write_new` cannot write over anything at all, since it only ever makes files that are not there. So `into-game` and `blocks make` stay with it. The test `no_command_writes_past_the_one_place` does not look for `write_new(` yet: it should name it as the second allowed way, so that nobody takes it for an oversight.
- **`ghosts drive --block`:** the block files belong to the `inputs` of its `Writer`, or `-o hill.tmdsblock --force` writes the ghost over the block.
- **A changed copy in the app:** `intake.rs` still says *This isn't the right game file*. `tmds_core::rom::unsupported_error` gives `RomError::ChangedCopy` for one.
- **A button for the copy** has to ask `belongs_to` and `saves_of` as well. In a browser nobody can see the person's folders: there the sentence has to be enough.

### 7.7 Beside the game's blocks: a number of its own (an experiment, not offered yet)

`game_copy::beside` and `GameCopy::with_new` put a block into a copy **beside** the one it was made after. **No program code changes.** Tried in melonDS: driven in the game's editor, saved by the game, loaded again and raced.

- **What it needs:** a free number; a row in `TrackPieceLayout`, in the same folder of the editor as the old block; files with new names; an icon, for now the old one with a figure in the corner. The two chunks get a few instructions before their last `RETURN`, no more of a writer for Lua is needed.
- **The archive keeps its place and its size, and so do `vfs.bin` and `vfs.dat`,** so the table of files and the seals (7.1) stay whole. New entries need 12 bytes each in `vfs.bin`. They come from names that are the end of another name and are now stored once: 2931 bytes, enough for 60 files at least (tried), ten blocks.
- **Never as a patch:** the game's own catalogue and its icons are changed and would be in it. `GameCopy::patch` refuses. What people pass on is the block's file.
- **Not possible:** start, finish and checkpoints, balloons, and Rally's 0x2d and 0x39, which the program knows by their numbers.
- **One with pillars needs a raised shape of its own,** which no other added one has. A second one that only looks different is the same kind in the toolkit, and another number in the game: their pillars would not agree.

**What the game says about the rule of kinds (3.1).** It agrees in all four cases:

| | In both |
|---|---|
| The added block beside and touching the old one | two kinds, each counted for itself. 3 drives, 3631 steps, no difference |
| Only the added block on the track | as if the old one were replaced. 3 drives, 3683 steps, no difference |
| Rally, raised, beside *another* number with the same pillars | they share a pillar's mesh |
| Rally, raised, beside the block it was made after | they share a pillar's mesh |

The meshes were read out of the running game's memory in all four. Nobody has driven into a shared pillar in the emulator yet; in the game's own code and here such drives agree (24 727 updates with a pillar that stands where another kind of the same number has it, [oracle.md](../oracle.md)).

**Still to be seen in the emulator:** the block taken from the editor's bar by hand, with its icon; near and far; **what a game without the block does with such a save;** a drive into a shared pillar.

### 7.8 Is adding worth offering? (decided on 2026-12-25)

**Yes, but second, after replacing, and only when both things below are settled.** The first one is (7.9); the second waits for the emulator. What most people want is there without it: a block for the real game replaces one of the 24 that no track of the game has (7.2). No track of the game changes, and a save with such a track still opens everywhere, only with the game's old block in it.

| | In place of an unused block | Beside the game's |
|---|---|---|
| The game's own tracks | stay | stay |
| **A save with such a track in a game without the block** | opens, shows and drives on the old block. **Nothing says that it is another track** | **the game stops (read: the catalogue gives nothing for an unknown number; not seen yet)** |
| How many | 24, and only with the right footprint: Stadium 7, Desert 13, Rally 4, among them 4 that are checkpoints or a finish | ten and more, any footprint, no role |
| To pass on | patch, or the block's file | the block's file only |
| Which block a number means | always the same place | whatever was added in that copy. **It stays from copy to copy (7.9)** |

- **The last row is the real trouble, more than the crash.** A save knows only the number. If the next copy is made with other blocks, or in another order, 0xc6 is another block there, and every track with it is silently another track. The same goes for a friend's copy.
  **So before it is offered, numbers have to stay. Done:** 7.9.
- **And the save in a game without the block has to be seen once** before anybody is told what happens.

**What a person has to be told,** in this order, before the first such copy is written:

1. *Tracks with an added block only work in copies that have it. In your real game, and in anybody else's, such a save can stop the game. Never put it back there, and don't send such a track to a friend's game.*
2. *Keep this copy's save apart from your real one.* (A copy of the same name is refused already, 7.)
3. *When you make a new copy, give the old one with it, so that your tracks keep their blocks.*
4. *To give a block away, give its file. A copy is for yourself, and there is no patch for added blocks.*
5. *It looks like the block it was made after* until looks come into the copy, and its icon is the old one with a number.
6. For Rally's blocks with pillars: the sentence of 3.1.

**In the toolkit itself none of this is needed:** there a track carries its own blocks with it (2), and *beside* is what the builder offers anyway.

### 7.9 Numbers stay

**A number that was given to a block once never means another one,** in all copies that are made like each other. `tmds_core::game_copy::numbers` keeps that, and `tmds blocks add-to-game BLOCK... --game ROM [--like OLD-COPY] [-o COPY]` uses it. The command is hidden (not in `--help`) until adding is offered.

- **In each copy is a list:** `Scripts/config/tmds-blocks.json`. For every block that has a number, **or had one:** the number, the block's `id`, its version, name and author, beside which block it stands, the checksums of its shapes, and whether it is there.
- **`--like OLD-COPY`** takes the old list over. Every block is known by its `id` and gets its number again, whatever the order, and also if it was not in the copies in between. **What is not given is said by name,** and its number stays unused.
- **A new version of a block keeps the number.** If its shape is another one, that is said: tracks with it are other tracks now, and times and ghosts on them no longer count.
- **Without `--like`** a block asks for a number by its own `id`, and not by its turn. So one block mostly has the same number everywhere, and if somebody forgets the old copy, a number is rather *missing* than another block's. Tried with made-up blocks, five in each of two copies, two of them in both: of 250 numbers 94 were the same block, 141 were missing, **and 15 were another block.** That is a help and no promise, so the command asks for the old copy.
- **Nothing is guessed.** The list is compared with the copy: the numbers in its catalogue, the footprints, the checksums of the shapes. If the list is gone although there are added blocks, if it is damaged, or says something else than the copy, no copy is made like it.
- **Replaced blocks** have no list: with one the copy could not be a patch any more. But `--like` compares the files and says which blocks were replaced in the old copy, since a track with those changes silently as well.

**Where the list lies, and what it survives:**

- **It is a file of the archive like all others,** with an entry in the list of `vfs.zip` and in the game's index, in a folder that the game has. No script asks for it. The archive's size and place, the table of files and the seals stay as in 7.1.
- **A tool that takes the archive apart and packs it anew keeps it,** as it keeps every file. Tried with one that writes all files unpacked, one behind the other, and makes a new index. A tool for ROMs that knows nothing of the archive leaves `vfs.zip` whole (not tried).
- **A tool that only packs the files it knows would drop it.** Then the added blocks are still in the catalogue, and that is noticed: *the old copy has added blocks, but no list*.
- A tool that also changes the numbers can fool nobody but itself: the checksums would not agree.

**Two people.** Their copies were not made like each other, so **one number can be two blocks, and one block can have two numbers.** Neither the game nor a save can tell. Therefore:

- **A track is shared out of the toolkit, never as a save** and not from game to game. In the toolkit's file a track says which blocks it has by their `id` and the checksums of their shapes (3, way 2), and not by a number of any copy.
- **Whoever gets it brings it into the own copy with the numbers of that copy.** `Numbers::number_of(block)` gives them, and only for this very block, shapes included. If one is not in the copy, the track cannot come into its save; first a new copy is made, `--like` the old one, with that block in it. *This way from the toolkit into a save is not built:* `saves add-track` refuses tracks with own blocks, and has to until it knows for which copy the save is.
- **The other way,** a track that was built in a copy's own editor: whoever reads its save needs that copy beside it, to know what the numbers mean. Not built either. Until then `saves track` says that there is no such block, *piece id 198 is not in the Stadium catalog*. `saves show` needs no game and cannot know it.
- **Two copies of one person that were both made like a third** are two lines from then on. Each keeps the numbers of the third, but what came later can meet. A save belongs to its own line.

### 7.10 The look of a lifted block

**`tmds blocks lift` writes it into the file:** `ground.glb` and `raised.glb`, one for each form with a shape of its own, near and in the distance in the same file, with the paint, and their checksums in the recipe's `made`. So a hill is seen in a copy of the game, and by every program that knows no recipe.

- **It is for one's own computer.** The game's shape and pictures are in it: `made_from` says `"look": true`, `something_of_the_game` is `yes`, and neither *Share* nor a patch takes it.
- **The arrows of a boost** go the way of the road (`LiftedBase::turn`), as far as the trial car knows one there.
- **Paint without a look is refused** by `into-game`, as before. The way out for a file from before: `tmds blocks lift` with the `recipe.json` out of it.
- **What a DS has to draw** is said for each look, by `check` and `into-game`: triangles and squares, and corners. For programs `looks_on_the_ds` has `polygons`, `corners` and `bytes`. Beyond the most that one of the game's blocks has it is said, too.

**Tried with all 469 forms of the editor's blocks,** level, and as a hill of 1 m with a stripe of each ground:

| | |
|---|---|
| Through to the DS's form | all of them, near, and the 450 that have a model for the distance |
| A level one beside the game's own look | the same polygons in all, the same corners in 466, two more or less in 3 |
| Light | No corner has a colour of its own, unless the game's block has some, so the light is the game's at each time of day |
| The lamps of a start | all in the file |
| Pictures that the DS's file only names | each is loaded before the first block, with its colours: in the environment's `textureBatch`, or as the landscape's ground |
| Drawn from the DS's form beside the window's picture, five blocks at three times of day (640 x 480) | 1312 pixels clearly different at most, single ones at edges |

**Two things came out of that,** and hold for every look, not only for lifted ones ([model-import.md](model-import.md) 14):

- **The landscape's ground costs nothing:** the game loads `misc/<ground>` before the blocks and keeps it (read, `trackSceneLoad`; and measured: in the memory of the running game it lies before the first picture of a block, in all 90 races). So grass in the Stadium and sand in the Desert take no room for pictures, and keep their size.
- **Gloss goes by the material's name:** the game has a list of eleven that do not shine, `DirtRoad` and `RallyGrass` among them. A second material made from such a one was called `own_...` and shone. It gets another name of that list now.

**Rally's raised blocks stand on pillars** (23 blocks), and the game leaves those as high as they were. So where such a block goes up, its look has walls down to the pillar (`lift::down_to_its_pillar`), near and in the distance. Without them one saw the sky in between; that was found in the real game (7.11). Only the look has them: what is driven on is as before, and so are drives.
**A file that was made before that has the gap in its look,** and a copy of the game is made with that look. The window shows such a block by its recipe, so without the gap. Making it anew helps: `tmds blocks lift` with its `recipe.json`.

### 7.11 Seen in the real game (melonDS, 2026-12-25)

**The game's own code drew it, in an emulator. No DS, DSi or 3DS has shown it,** and what an emulator draws can differ from a console in single pixels, and in how fast it is.

`tools/emulator-trace/looks_in_game.py` plays 34 scenes, hidden and silent, in 10 minutes ([emulator-trace.md](emulator-trace.md)). The sheets of all scenes with own blocks were looked at.

| Copy | Its blocks |
|---|---|
| `hills` | the plain straight as a hill of 1 m: `sta/0x02`, `des/0x02`, `ral/0x02` |
| `paint` | the boost block as a hill, with a stripe of the landscape's ground and a boost in the middle: `sta/0x08`, `des/0x08`, `ral/0x4c` |
| the original | nothing: to compare with |

| Scenes | What was seen |
|---|---|
| `hills-sta`, `-des`, `-ral`: eleven hills in the road, three abreast at one place | The hills are there from afar. **No gap** where two meet, side by side or one behind the other. Kerbs and rails go over them |
| **The change from the simple model to the near one,** a picture at each frame, and the game's own number for each block (`TrackPiece::detailLevel`) | It comes at the same distances as in the original, mostly 64 to 101 m away. No hill jumps |
| `paint-...` at day, sunset and sunrise | Paint near and far, on the slope as well. The arrows point the way the car drives. Nothing white, grey or without a picture, no gloss |
| `air-sta`, `-des`, `-ral`: five cells up | As on the ground. Rally's pillars: see 7.10, repaired and seen again |
| `editor-...` | The hills in the game's editor from above and from the side, and in its test drive. **The bar still has the old icon** |

**Three things that look like mistakes and are the game's own:**

- **Painted sand is redder at sunset than the desert beside it.** The game lights blocks, but not the landscape: that has one fixed colour for each time of day. So painted ground has the light of the road that it is on. It shows most in the Desert at sunset, hardly in the Stadium and not in Rally.
- **A dark line, one pixel high, between two raised blocks** in some pictures: in 17 of 449 of the original in Rally, in 14 of 459 with hills.
- **A boost block has a direction.** Put down the other way round its arrows point at the car, as with the game's own.

**Read out of the running game** in each scene, all as expected:

- **The finish at the same time as in our simulation, to the last bit,** in all 27 races, 15 of them with own blocks.
- As many own pictures as the toolkit has counted, with as many bytes more than in the original at the same time of day.
- The landscape's ground is loaded, and nothing was left out of a picture for want of room. **But it came close:** 1986 of 2048 triangles and squares, and 5658 of 6144 corners, with the Stadium's boost block as a hill seven times on one track, raised, in the editor's test drive (`editor-air-sta`). That block is a rich one before anybody lifts it. Eleven hills of the plain straight and three beside them had 1012 and 3058 at most.

**Not seen in the real game:**

- a real DS;
- other shapes than a hill of 1 m, holes, gravel and *engine off*;
- other blocks than these six, and none of more than one cell;
- a look that is not made by lifting, on a block of the Desert or Rally;
- a race against the three medal ghosts with such blocks, and two consoles with each other.

## 8. In the window

A `.tmdsblock` is opened like any file: dropped, picked, or out of the library. Its page says what it is, and **Use it on a track** puts it in place of the game's block, on the open track and on each one that is opened after it, until somebody takes it away or closes the window.

### 8.1 Who has what: names for the block editor and for this

| Name | | Whose |
|---|---|---|
| `tmds_models::lifted::LiftedBase::new(BlockName, is_raised, catalog, colours, read)` | One form of a block of the game, ready to be lifted: once for each form and time of day | here, **for both** |
| `LiftedBase::model(&self, &Recipe, read) -> Result<RenderModel, String>` | Its look by a recipe, grounds and holes included: as often as somebody pulls at a point | here, **for both** |
| `tmds_models::lifted::look_file(BlockName, is_raised, &Recipe, turn, &Game) -> Result<Vec<u8>, String>` | That look as a `.glb`, near and in the distance, for the block's file (7.10). 35 ms at most. Then `Recipe::note_look`, and `made_from` with `look: true` | here, **for both** |
| `SourceView::use_block(&mut self, &Rc<BlockFile>) -> Result<(), String>` | *Use it on a track.* The view goes to a track that has the block, if the open one has none | here |
| `TracksView::wear(Option<MyBlock>)` | The one place that puts a block on the tracks of the window, or takes it away | here |
| `TmdsApp::edit_block(&Rc<BlockFile>, Option<&Meant>) -> bool` | *Change this block:* shows it in the editor, which gives the `Meant` back to `keep_block`, or says why this version can't change it. Through `SourceView::edit_block(...) -> Result<(), String>` | the editor's, **built,** with the button on the page of a block |
| `TmdsApp::keep_block(&BlockFile, before: Option<&Meant>) -> Result<String, String>` | Stores it, and gives back what the library calls it then (8.4), or says why it can't. `before`: the thing in the library of which this is the next version | here; the editor calls it a second after the last change |

- **What goes back and forth is always a whole `BlockFile`,** with shapes and recipe: whatever a newer version has written into it stays.
- **The editor's own track in the picture** goes through `TrackPicture::wear`, and this through `MyBlock`: both can be there, and the first that wants a place has it.

### 8.2 On the track

- **Seen:** its look, for the ground and for raised. **A block that was lifted is shown by its recipe,** as the game's block in the light of each time of day, if the shapes are still those that came out of it (`made`), and the look as well if the file has one. A look that `made` does not name was changed elsewhere, and is what is seen. Else one sees the game's block and drives on the shape, and the line above the picture says so.
- **Driven on:** the track is placed with `Track::wearing`. With a shape of its own it is another track, known by its layout (4.3): no medals and no ghosts of the game, and its own best times. With a look alone nothing of that changes.
- **A puzzle** can't have another ground yet: the game's block stays, and that is said.
- **In the builder** a test drive has the game's block, if yours has a shape: with another ground it would be another track than the one that is being built. With a look alone it is there.
- **A copy to build on** (*Build on this track*) has the game's blocks, too.
- **Only the near look is another one so far,** in the window as in a film: it draws the near models everywhere.

### 8.3 Drives

- **A drive on it is stored like any other,** under the name of its layout, and never as one on the game's track. The list of the library knows from part 4 (4.2) which track of the game that is with which shapes.
- ***Watch it*** opens that track with the block out of the library. If the block is not there, it says which one is missing. If it is in the recycle bin, it says that with its name, and one button does both: *Put it back and watch*.
- **Only the layout of the whole track says which block it was.** Where the drive names no raised shape, that can mean two things (3.1): nobody drives on a raised piece there, or it was the game's own. So a block that has the shapes a drive names is put on the track first, unseen, and the fingerprints are compared. If they differ, the next one is tried, and if none is right, the block counts as missing.
- **An old tab beside a new one** (a version from before there were blocks) writes the list anew, and leaves out on which blocks a drive was made and by which rules. The next version that knows them reads each such drive once and puts both back (`Edit::Know`, `Learnt`). It is known by that: a drive from the toolkit whose rules are missing.
- **A drive that was *added* by the version before blocks** has its rules on the list, and nothing of its block. So one that was made on none of the tracks that are here is read as well, once in each visit.
- **If the list can't take what was read,** that is not tried again until something has changed it, whoever did (`Links::is_not_known`). Until then a block counts as needed by whatever drive this window has read.

### 8.4 In the library

- **An ordinary thing of the kind `"block"`.** An older version shows it under *other things*, keeps it, and leaves it out of what it exports. Whoever exports blocks is told so. The form of an exported library stays as it is.
- **8 MB each, 64 MB for all blocks together, the recycle bin included.** A larger one can be opened and driven on, and is not stored. The list itself holds to that (`Index::make_with`), so it counts for a library that is added as well, and its message says how many blocks were left out.
- The list has beside it which block of the game it stands for, and the checksums of its shapes, so that a drive finds its block without reading all of them. Also what it is called in its file, whether it has a look, and **whether something of the game is in it** (1.1), as soon as it was compared with the game. None of that goes into an exported list.
- **A block of the kind** *other* is recognised by its contents, and is a block again: an older version may have made the list anew. If somebody has given it a name there, it keeps that.
- **Whoever drops the next version of a block as a file gets a second thing** beside the first, `Hill 2`. *Is this a newer version of Hill?* is not asked yet.
- **A next version takes the place of the last one** (`keep_block` with `before`). **The last one only goes for good if it is certain that no drive needs it** (4.4): none in the library or in its recycle bin, none that is only open, undone or going on in this window, and none of which the list does not say on what it was driven. In doubt it goes into the recycle bin. The list decides that when it is written (`Index::as_made`), so what another window has stored counts, too. *A drive that is only open in another window cannot be seen.*
- **Its name in the library stays then,** as somebody may have given it that there. Only if the block itself is called otherwise than when it was stored last, that name counts. `keep_block` gives back which one holds.
- **Before a block goes for good** it is said how many drives lose it, also for several at once, and also those in the recycle bin. Not if another block with the same shapes stays.
- **In an exported library blocks with something of the game in them are left out** (6, number 5), unless somebody ticks *Blocks with something of the game in them* or *The game, too*: then the file is for oneself. How many are left out, and why, is said before and after. Blocks of which nobody can say it, today all with a look, come along and are named. **What the list only calls a file is looked at by its bytes when the export is made,** and stays out as well if it is such a block; before that it is named, as long as nobody has looked at it (without the game that waits). And it is said that a look has names in it; which ones is on the page of the block.
