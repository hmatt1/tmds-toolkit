# Blocks of one's own (M23, first part): the file, and driving on them

**State: a proposal, nothing of it is built.** It covers steps 1 and 2 of [real-ds.md](real-ds.md) 6: own blocks in the toolkit, without a copy of the game. Section 4 is **the fingerprint, which cannot be changed later** and has to be decided first.
**(measured)** was counted for this page, **(read)** is from the code, **(?)** is a guess.

## In short

- **A block of one's own wears the number of one of the game's.** From that one it has footprint, role, pillars and where a car is put back. Its own are the look and what is driven on.
- **The placed track carries its own blocks with it.** There is no switch for the whole program and no changed game file. Whoever has the track has the blocks; whoever has none gets the game's.
- **Two ways to use one, one mechanism:** in place of a game's block on a track (first), and as a block of its own beside the game's (when the builder is merged).
- **Only the shape makes it another track.** Then the fingerprint is made of `tmds-layout-2`, which adds the checksum of each own shape. Another look alone changes no drive and no fingerprint.

## 1. The file: `name.tmdsblock`

A plain zip file, not squeezed, laid out and read as strictly as the exported library (`library/bundle.rs`): only the names below, one behind the other, nothing hidden. People can open it, and take the model out again.

| In it | |
|---|---|
| `block.json` | what follows |
| `ground.hzc`, `raised.hzc` | **What is driven on,** in the game's own form, grid included |
| `ground.glb`, `raised.glb` | **The look,** byte for byte as it came (model-import.md 9, on the branch `models`) |
| `ground-far.glb`, `raised-far.glb` | The look in the distance |

```json
{ "format": "tmds-block", "version": 1, "needs": 1,
  "id": "5f0c9a1be2d34477", "revision": 3, "name": "Small hill", "author": null, "licence": null, "changed": 1798120000,
  "stands_for": "sta/0x02", "size": [1, 1, 1], "made_from": null }
```

- **Everything but `block.json` may be missing. What is not in the file is the game's,** but for the look in the distance: without one the near look is shown there, too. So a new paint is a file with a look only, and nothing of the game has to be in it. A block needs at least one shape or one look.
- **`stands_for`** is one of the 314 blocks of the editor. It gives the environment, the footprint (58 there are, in the game's code), role, pillars and trigger. **`size`** repeats the footprint in cells, so that a file can be checked without the game; with a game open the two have to agree.
- **Ground and raised** are two shapes for about half of the blocks: Stadium 62 of 124, Desert 69 of 104, Rally 24 of 86 (measured). There a file with only one of them changes only that one. **The others have one for both:** there `ground` stands for both, and a `raised` is refused. The zeppelin and the balloon have three, of which the game picks one by chance; an own one stands for all three.
- **`id`** is random and made once, **`revision`** counts up. They answer *Is this a newer version of Small hill?* They never decide whether a drive counts: only the checksum of the shape does.
- **`version`, `needs`,** and fields nobody knows: as in the track's file (track-builder.md 4.5, on the builder's branch).
- **Surfaces** are in the `.hzc`, a number for each triangle. `tmds blocks check` says them in words.
- **Later in the same file:** `.nsbmd` for the DS (M25). A reader from before then says *newer*, by `needs`.

**One way to write a shape:** one material, always called `own`, a surface for each triangle, and the grid as the game's own `buildGrid` makes it, its number of cells by a fixed rule. A `.hzc` from elsewhere is written anew when a block is made from it. A reader refuses one with other materials, but **not** one with another grid: a better writer must not make old files useless. It says so.

**Limits before anything is read:** 32 MB for the file, 8 MB for a model, 256 KB for a shape, 64 KB for `block.json`; 2048 triangles, as in the simulation. At most 32 different own blocks on a track.

### 1.1 Nothing of the game, or it says so

- **`made_from`** is `null` or names what was changed: `{ "block": "sta/0x02", "shape": true, "look": false }`. Whoever makes a block from our export has it written by itself, from the notes in the `.glb`.
- **It is not believed, but compared:** with a game open, how many triangles have all three corners exactly where one of the game's blocks has them, and whether a picture is one of the game's. `tmds blocks check` says it in its first line: *Made by changing the game's block sta/0x02: 212 of 270 triangles are the game's.* Without a game it says what the file says of itself, and that nobody has compared it.
- Few equal triangles mean nothing: every flat road has the same corners. From where on it is *made from* is to be measured, as was done for tracks.
- **A block with something of the game in it is for one's own computer.** The page about models (model-import.md 9) says so already: it cannot be shared. The file can exist, the toolkit marks it, and *Share* refuses it. **Later** it can be shared as a difference: only the changed corners, put together from the other person's own game, as the builder does with tracks.

## 2. How the toolkit gets at them

**The overlay is part of the placed track, not of the game's files.** Each `PlacedPiece` says which own block it wears, if any, and the `Placement` holds these blocks. Nothing is laid over the game's file system.

- **Nothing can leak.** A list of files laid over the game would hold for every track that is opened: the search for a ghost's track, the medals, the library's own fingerprints of the 90 races would all see the changed block. Here the game's track next to it is untouched.
- **Nothing can be forgotten silently.** An own look or shape has a name of its own, `Tracks/Sta/own-<checksum>`, which the game cannot have. Who does not know of own blocks and asks the game's files gets *not found*, never the game's block instead.
- **The simulation needs one question more** (`TrackMap::new` asks the placement before the file; the drop at the start does the same in `tmds-core`), about ten lines in `tmds-sim` (?). `World::load`, the app's `ground_of`, headless and the command line are then right without a change.

**For look and shape together there is one function,** and it is the one the window calls:

```rust
// tmds_core::blocks
let block: Arc<OwnBlock> = OwnBlock::read(&bytes)?;             // a file, checked
let track = track.wearing(&library, &vfs, &[block])?;           // way 1: in place of the block it stands for
let part = track.placement.own_part(&piece.model);              // Option<OwnPart>; None: it is the game's
// part.block, part.look (near or far, the .glb's bytes), part.shape (an Hzc), part.is_raised
```

- `own_part` takes any name that a placed block has: `model`, `low_model` or `collision_name`. The name holds a checksum of the contents, so whoever keeps loaded models by name never shows an old one. The name of a shape has its number in the track's list besides: in the game, blocks with one name share one mesh, and two own blocks must not.
- **For the author of the models:** *Your block's look on the track* is `OwnBlock::from_parts` with the bytes of the `.glb` and no shape, then `wearing`. If the `.glb` has a collision shape, its corners (whole numbers of 1/4096 m), triangles and surfaces go through `Shape::build`, which writes the `.hzc` and says what is wrong with it. The `.glb` is never looked into here.

## 3. Two ways to use one

| | 1. In place of a game's block | 2. As a block of its own |
|---|---|---|
| What | On this track every `sta/0x02` is mine | `sta/0x02` and mine stand side by side |
| Where | Any race or platform track, the game's or an own one | A track that was built here |
| Kept where | Nowhere: chosen for the open track. The drive says which (4.2) | In the track's file: `needs` 2, a list `own` with `id`, `name`, `stands_for` and both checksums, and `["own/1", 8, 0, 16, 1]` in `blocks` |
| On a real DS | M25 *replace*: exactly this, for all tracks | M25 *add*, not tried yet |
| Proven | 34 drives in the real game | the parts are; the mixture is not (5) |
| Waits for | nothing | the builder's merge |

**Way 1 comes first.** It needs no other file and no other window, it is what the 34 drives have proven, and it is what somebody wants to do first: drive over it on a track they know. Way 2 is the same thing with a list instead of *every*.

- **"Everywhere" is a wish of the window, not a state of the game:** *Use my hill for the plain straight* is remembered and applied to each track when it is opened.
- **Replacing the block is the same as replacing its files:** no two blocks share a model or a shape, near or far, Rally's pillars included: 1640 files, each of one block (measured). So way 1 and a copy of the game (M25) are the same drive.
- **The 24 blocks in no game's track are offered first for a copy of the game.** For way 1 they would be of no use on the game's tracks, since none has them.
- **What follows for a game's track that wears an own shape:** it is not that track any more. No medals, no medal ghosts (they would drive through the hill), no *my best* of the real one. With only another **look** all of that stays.
- **Not in the first version:** puzzles, pillars of their own (Rally's 88 parts), new footprints, new roles.

**Two kinds beside each other.** The game counts blocks *of one number* that touch, to give them separate meshes ([collision.md](../formats/collision.md) 2.1). An own block with a shape counts as a number of its own there, as an added one would in the game (read). One with only a look counts as the block it stands for.

## 4. The fingerprint

**What it has to do:** a drive counts for the same ground only. Not for the game's track, not for an earlier version of the block. And every fingerprint that exists today stays as it is.

### 4.1 `tmds-layout-2`

**Only if at least one block on the track wears an own shape.** Otherwise it is `tmds-layout-1`, byte for byte as today. SHA-1 of:

| Bytes | |
|---|---|
| 14 | `tmds-layout-2` and a 0 byte |
| 4 + 5 for each piece | Exactly as in 1: environment, laps, number of pieces; id, x, y, z, rotation. **The id is that of the block it stands for** |
| 1 | Number of own blocks, 1 or more |
| 40 for each | SHA-1 of `ground.hzc`, SHA-1 of `raised.hzc`; 20 zero bytes where the file has none |
| 1 for each piece | 0: the game's block. n: the nth own one |

The own ones are numbered by their first use in the order of the race, each is used, and all that wear the same one have the same id. So there is one way to write it, and `parse` refuses the others.

- **The checksum is that of the `.hzc` file, all of it, grid included.** The grid decides which triangles are looked at and in which order, and with that a drive. So no future change in our writer can make the same fingerprint mean another drive, and anybody can work it out with any SHA-1 program.
- **The two shapes always go in together.** Whoever changes only the raised one makes another block, also for tracks that have it only on the ground. Finer would be possible, and harder to understand.
- **Not in it:** look, name, author, `id`, `revision`. The car cannot tell them apart, and that is what decides today, too.
- **The way does not matter:** every plain straight replaced by the hill, or a track built with hills only, are the same track.
- **Two own blocks with the same shape** (a red and a blue hill) are two in the list, because the game would count them as two (3).
- **`plain()`** gives the same track with the game's blocks, as `tmds-layout-1`. It answers *is this one of the game's tracks?* wherever a layout could leave the computer.
- **SHA-1** finds accidents, not forgeries, as in the rest of that format. Whoever wants to be sure drives the ghost again.

**A second lock is there already:** a ghost has the hash of the meshes that were driven on ([studio-ghost.md](../formats/studio-ghost.md) 2.6). Should some place forget to ask, the check still says *cannot be checked*, not *the same*.

### 4.2 In a ghost's file

- **The fingerprint's field stays, 20 bytes.** Older versions find no such track and say so. They never take the drive for one of the game's. The block's version stays 1.
- **Part 1** (the layout, only if somebody agrees) holds the bytes of 4.1. Older versions cannot use it and keep it (read: `Block::parse`). It names the shapes, and never has them inside.
- **Part 4, new, always written with own shapes,** without bit 15: the fingerprint of `plain()`, then for each own block the number it stands for and its two checksums. Only with it can anybody say *Driven on Stadium A2 with a block of your own in place of the plain straight*, find both, and open them. It only helps to search: whether it is the right track is decided by the fingerprint. It gives away no layout. (Part 2 is taken by training, 3 by hunting.)
- **The name of the game's track is not written** as the hint, or older versions would show it there.

### 4.3 The one place that is asked

**Everybody who has a placed `Track` asks `Track::identity()` or `TrackLayout::of(track)`, and both see the own blocks by themselves.** `wearing` makes a game's track with an own shape into `own/race/stadium/<fingerprint>` (`CustomSource::Layout`), without medals. So every place that asks `source.as_custom()` treats it right from the start.

| Place | Has to change |
|---|---|
| **`tmds-core`** `ghosts/write.rs`: `of`, `parse`, `to_track`, `piece_count` | **yes,** here is the change. `to_track` needs the blocks, too, and fails without them |
| `ghosts/write.rs`: `of_blocks` (builder) | **yes:** takes who wears what |
| `ghosts/write.rs`: `of_packed`, and `PackedTrack::identity` (saves) | no: a save cannot hold an own block |
| `custom/track.rs`: `Track::identity`, `with_balloons` | `with_balloons` takes the blocks along |
| `custom/write.rs`, `saves add-track` | **refuses** a track with an own shape: the game would show its own block there |
| `tracks/place.rs`, `mod.rs`: placing, the three comparisons of numbers, `models`, `collision_files`, `bytes_to_load` | **yes.** The two lists name the game's files only |
| **`tmds-sim`** `map.rs`: the shape; `TrackId` | **yes,** both. `TrackId` tells the balloon by the name of the model, which another look changes: it has to go by the shape's |
| `ghost.rs`: part 4. `fits` | part 4 **yes;** `fits` no |
| **Builder** `build/mod.rs`: `BlockKit::fingerprint`, `at_hand`, `had`; `Before`, `Layout` | **yes,** with way 2 |
| `build/commands.rs`: `begin_with` (build on the open track) | **yes:** it copies the numbers only and would silently lose the own blocks. Until way 2 it refuses |
| track-builder.md 4.6, sharing: what of it is the game's | **yes:** compares `plain()` |
| **Own tracks** `Race::of`, `Race::new`, `jobs.rs` (`other_track`) | no |
| `headless.rs`: `open_own`, `placed` | no; opening one with blocks is new |
| **Hunting:** my best, *Against*, storing by itself | no: all by `Race::source` and `Links::places` |
| **Ghosts** `drive_cmd.rs`: `built_in`, `find` | `find` also tries the blocks that were given, by part 4 |
| `drive_cmd.rs`: `--include-track` | **yes:** asks `plain()`. Otherwise a game's track with one own block would go into the file as if it were the person's |
| **Library** `on_track.rs`: `prints`, `know_own_tracks` | no: they place the game's and the saves' tracks, without blocks |
| `on_track.rs`: `know_built_tracks` | by the builder's `packed`, with way 2 |
| `on_track.rs`: the sentence and *Watch it* for a drive whose track is not found | **yes:** by part 4. Otherwise it says *Open the save which has that track*, which is wrong here |
| **Training** (`tmds-py`, `store.rs`, `course.rs`) | no: it keys by fingerprint **and** meshes |

I looked through `blocks`, `track-builder`, `hunting` and `gpu-training` for this list.

**The smallest change to build now:** `tmds-layout-2` with `plain()`, part 4, `wearing`, and the refusals. The builder's rows and the library's sentence come with their authors.

## 5. How it is going to be proven

1. **Way 1 against the real game:** the nine changed copies and their 34 drives, now through `wearing` instead of a changed game. The traces stay outside the repository.
2. **Without the game:** shapes made anew from a seed, in the host build of the game's code and in ours.
3. **The grid** against the game's own `buildGrid`: first on all 771 files of the game, then on made-up shapes.
4. **Two kinds beside each other** (3) in the host build: it is only read so far. **If it comes out otherwise, the placing changes, not the fingerprint.**
5. **The fingerprint:** all 123 tables of the game keep theirs, checked against a list made before the change. Shape, grid or one surface changed: another one. Look, name or revision changed: the same.
6. **By script:** `tmds blocks check FILE`, and `tmds ghosts drive TRACK … --block FILE`. For programs that make shapes, `tmds blocks make` turns corners, triangles and surfaces in JSON into a file, since nobody should have to write a grid.

**What `check` says about a shape** (real-ds.md 2.1): higher above its cells than the game looks; triangles that can only be hit from below; holes; too many triangles, beside what the game's own have; corners outside the footprint; a grid that leaves out a triangle.

## 6. To be decided

| | Question | Proposal |
|---|---|---|
| 1 | **The fingerprint as in 4.1** | yes. Everything else on this page can still be changed later |
| 2 | Does another **look alone** keep the track, its medals and its best times? | yes: the drive is the same to the last bit |
| 3 | Part 4 always, or only if somebody agrees? | always. It has checksums only; without it a stored drive could not find its blocks again |
| 4 | Which way first? | in place of a game's block, chosen for each track |
| 5 | A block made by changing one of the game's | may exist, is marked, is not shared; later as a difference |
