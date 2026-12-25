# Tracks from TrackMania Nations Forever (M24)

Somebody has a `.Challenge.Gbx` of their own and wants to drive it here. The plan it belongs to: [tracks-and-blocks.md](tracks-and-blocks.md) (M24, T4.1 to T4.6). **State: a proposal, nothing is built.** Looked up on 2026-12-25. **(counted)** was compared for this page, **(?)** is a guess; the rest is from the sources named. No track of that game was opened for it.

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

**Three traps.**

- **A turn goes the other way round:** one step takes +X to +Z there and +X to -Z here ([track-pieces.md](../formats/track-pieces.md) 2.5). So turns 1 and 3 change places, or curves point the wrong way.
- **A large block is named by another cell:** after turning, there by its lowest x and z, here by its **highest** x and lowest z (2.3). So x moves by the width less one.
- **The ground is row 1 there and row 0 here.**

Whether *not turned* and *left* mean the same in both, nobody has compared (6).

## 3. A block without a partner

1. **It is left out, and said.** Its place is marked in the builder, with its name.
2. **The nearest one, only if the person wants it,** one kind at a time: *12 dirt roads: put plain road there?* It drives differently, and the page says so.
3. **Later a block of one's own** ([own-blocks.md](own-blocks.md)): dirt as painted ground, a wide platform. The shape is ours, never theirs.

**Before anything opens there is a page,** as for a friend's track:

> **Hills** by Jo, for TrackMania Nations Forever
> **61 of 80 blocks fit.** 12 dirt roads and 7 trench blocks have no partner here.
> From the start the road goes on for 34 blocks. Then there is a gap.
> It is 24 cells long; there is room for 20.
> [ Open it in the builder ]   [ Show what is missing ]   [ Not now ]

- **What counts is the road, not the number:** 79 of 80 blocks are no track if the missing one is in the middle. The builder knows which ends meet ([track-builder.md](track-builder.md) 3).
- **It is never called finished** as long as something is missing. Medal times are not taken over: it is another car. A jump that was made for theirs can be impossible here (T4.6).

## 4. Size

| | There | Here |
|---|---|---|
| Grid | 32 x 32 x 32 | 20 x 20 x 20 |
| Blocks | the first campaign track has 397 ([tracks-and-blocks.md](tracks-and-blocks.md)); about 3500 one-minute player tracks had [around 100 each](https://donadigo.com/tmtracknn) after preparation for a program | 126 in the builder, 127 in a race |
| Height | 32 rows | 20; a block without a raised form stands only on the ground |

**Only what is driven on comes along at first,** and the track is moved to where most of it fits. How many tracks fit then, nobody knows. The 20 cells are fixed throughout our code, so a larger grid is a piece of work of its own, *Studio only*, with a new number in the track's file.

## 5. Clean

- **Only files that the person has.** The program loads nothing from the net. Nobody who works on this, assistants included, fetches anything from `tmnf.exchange`, `original.tm-exchange.com`, `maniapark.com` or `item.exchange`, not for tests either.
- **Nothing of Nadeo's in the repository:** no track, model, picture or list out of the game's files. The names of blocks are in our table; a reader can't do without them.
- **Tests with files of our own:** a small writer in the tests makes them from nothing, with an unpacked body, which the format allows, and one packed by hand. Then damaged ones. Whoever has the game tries their own files, locally, as with the ROM.
- **It is its author's track.** Name and author stay with it (`author` and `source` are kept free in the file for that). The author's login and region are in the header, too: they are neither shown nor stored.
- **A track with a password** is not opened, and the page says why. The author did not want it to be changed.

## 6. The first step

**`tmds gbx check FILE...`: read and count, nothing else.** For each file: is it a Stadium challenge, how many blocks, how many have a partner, which have none, how large what is driven on is, whether it fits 20 x 20 x 20 and 126. With `--json`. No track, no window.

It needs the reader, `lzo`, the table and made-up files. **And it answers what this page can't:** over the campaign and the tracks that the owner has, how many fit. Then come one made-up track with a block of each kind to compare turns and places by eye, the page of section 3, and opening in the builder.

## 7. Questions

| | Question | Recommended |
|---|---|---|
| 1 | Tracks that are too large: a larger grid for the Studio, or only those that fit? | **Decide after the count.** Until then only what fits, and the page says what does not |
| 2 | May the nearest block be put in by itself? | **No.** Left out and marked; the person chooses for each kind |
| 3 | May a converted track be shared with *Share it*? | **Not at first.** It is somebody else's work; later with the author's name and a sentence that they should be asked |
