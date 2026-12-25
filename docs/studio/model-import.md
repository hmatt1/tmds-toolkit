# 3D models in (M22, second half)

**State: decided (11). Steps 1 and 2 of 10 are built:** a `.glb` opens in the app, a changed block or car beside its original, a model from elsewhere beside a car; and `tmds models check` says what a file is. Nothing is kept yet, and nothing stands on a track. The way out:
[models.md](models.md). The plan it belongs to: [tracks-and-blocks.md](tracks-and-blocks.md) (M22, T2.1 to T2.4). The code: `crates/tmds-models/src/open/`, and `model_view/glb_view.rs` in the app.
**(tried)** was tried for this page with Blender 5.2 and 4.4; **(?)** is a guess.

## 1. What somebody wants

1. **"I have changed the game's block in Blender. Show it to me beside the original, in the game's light."** Later it becomes a block of their own (M23).
2. **"Would that work on a DS?"** They want to know what is too much, before they work on it for days.
3. **"I have a tree from somewhere. Put it beside my track."** Scenery: it is seen, and at first nobody can touch it. And then a hundred of them.

**In this order.** The first is worth something from its first day: save a block, change it, drop it here. It is for the **studio** only: nothing is written into a game file (M25), and none of the game's models is replaced.

## 2. How it goes

One drops a `.glb` on the window, or takes it by **+ Add file**.

**A changed block or car of the game** is known by its note (`block`, `turn`, `raised`, or `car`; [models.md](models.md) 2), and **where the notes are gone by its names**: Blender keeps what objects and shapes are called, and the game's models have names of their own. One name is not enough, since a stranger's town
can have a `Road`, too: a material or a picture has to be called like one of that block's. A whole track, or several blocks put together, has no original beside it. It stands
beside the original, in two pictures with one camera, both in the game's light: turning one turns the other. Beside them it is said what has changed: *106 corners have moved or are new. New material: Lawn. Another picture: photo.* Without a game open there is only the changed one, and a
hint. A whole track has no original beside it yet.

**A car of the game stands beside it,** drawn from the open game, or as a plain box of its size if there is none. *Is this the right size?* No rule can know that: glTF counts in metres, but many files are in centimetres. (Buttons that change the size come with step 4, when there is something that keeps it.)

> **tree.glb**
> 1,240 triangles, 2 pictures, 3.1 m high
> By *somebody*, CC-BY 4.0
> *What is different here*
> - 1 picture was made smaller: 2048 x 2048 to 256 x 256.
> - Shine and bumps are left out: the DS has none.
>
> **On a DS:** at most 60 % of what one frame holds.

- **Light:** the game's, or the file's own colours without light, as the file says.
- **Whose it is:** `asset.copyright`, and the author and the licence where a file has them (`asset.extras`, as Sketchfab writes them), are read, shown, and kept with the model. They are texts of others.
- Nothing is kept until somebody clicks **Keep it**, as with saves today.

## 3. What a file still knows after Blender

Our own block, car and track, opened in Blender and saved again **(tried)**:

| | Saved as usual | With *Custom Properties* ticked |
|---|---|---|
| Names, places, parts, triangles | there | there |
| Colours at the corners, directions, places on the picture | there | there |
| "Show the colours as they are" (unlit), cut out, blended | there | there |
| Pictures | there, as PNG | the same |
| Our notes at **objects** and **materials** | **gone** | there |
| Our notes at **shapes**: the original strips and names | **gone** | **gone** |
| The second scene with the collision shape | 5.2 keeps it. 4.4 puts it into the first one; its name is still there | the same |

So there are three kinds of file, and the reader finds out by itself which one it has:

1. **Ours, unchanged** (notes everywhere): exactly the same model as before, as today.
2. **Ours, changed** (notes at objects and materials only): shape from the file, the DS's values from the notes.
3. **From elsewhere** (no notes): everything from what glTF says (4).

**The trap in 2:** *light as in the game* has the light in the colours already. If the game's light fell on it again, it would be there twice. So the note at the material says whose colour the corners have. **Only where it says `light`** the colours are dropped and the light
is worked out anew from the directions, which are in the file for that. `own` stays as it is, and so does everything without a note. Whoever has painted over the light in Blender can switch to *Leave the colours as they are*.

**Paint is told from light.** To compare, the original is saved and opened again in the very way of the file: in the light and from the side that the note at each material names (`lit_as`, `seen_from`; [models.md](models.md) 2). Then each triangle is compared with the one that was there: its place,
its material and what that looks like (colour, how solid, both sides, cut out), where its picture lies, how it is shaded, and the colours at its corners, which Blender leaves alone whatever else one does. The shape that cars drive on and the simple model are looked at, too. *Nothing is different* names what was looked at.

- **What somebody has painted is what they see:** a material with paint on it keeps its colours, all others get the game's light anew, and it is said which (*Painted: start_track. It keeps your colours; the rest is in the game's light.*). Beside each other there is no edge to be seen, also from the other side (tried with half
  a road). *Leave its colours as they are* does so for the whole model.
- **Files of the first version** (published 2026-12-24) name neither light nor side, and neither do files without notes. There nobody can tell paint from light, and that is said.
- **Tried:** the game's 402 blocks in the light of a race and in neutral light, from the side and from straight above, and all of them through Blender 5.2 and 4.4. Nothing is called painted. In three (`des/0x5b` to `0x5d`) Blender loses the direction of four corners, and that is told as shading. It also drops triangles
  that lie exactly on others; those are not missed.

**A new material needs light, too (tried).** Blender has one set of colours for all of a shape. So the faces that get a new material still carry the old light in their colours. If a neighbour in the same shape says `light`, those colours are dropped for a new material that is to be lit, and it gets the
game's light like all others.

What lies exactly on another surface was lifted by 2 mm in the file. That stays, and its test for the same depth is dropped: Blender rounds directions, so it could not be put back exactly.

**Blender 5.2 loses some colours (tried):** for some unlit materials, half-transparent ones and others, it writes white. So a material that is white all over is never called painted. With our notes that does not matter where the light is worked out anew; without them those parts are too bright. 4.4 writes them right.

**A collision shape** is known by the `role` in its note, or by its name (`... collision`), not by the scene it lies in. So are the simple models.

## 4. What becomes what

| In the file | Here | Said to the person |
|---|---|---|
| Triangles, strips, fans, with or without a list of corners | triangles | |
| Parts within parts, turned, stretched, mirrored | worked into the corners; a mirrored part is turned inside out again, so that its front stays in front | |
| Colour and picture of the material, multiplied | the DS's material, white where nothing is said | |
| A moved or turned picture (`KHR_texture_transform`) | worked into the places on the picture | |
| Cut out, blended, both sides | the same on the DS | |
| Lit, or unlit | the game's light by the directions at the corners, or the colours as they are. No directions: those of the triangles | |
| A picture of any size | sides of 8, 16, 32 and so on up to 512, which the game's largest has, whole texels. For scenery less may be enough (step 4) | if it has another size |
| Smoothly drawn pictures | whole texels: the DS cannot smooth | once |
| Glow without a picture | the DS has that, too | |
| Shine, metal, bumps, glow and shadows as pictures | left out | yes, by name |
| Colours at the corners and light at once | one colour for all becomes the material's; else the colours, without light: the DS has one or the other | yes |
| Movement | left out; it stands as it does at rest | yes |
| Bones | **refused for now:** without them the shape has another size or stands in another way | yes |
| Cameras and lamps | left out | no: nobody expects them |

**Refused, with a sentence that helps:** bones; `.gltf` with files beside it and other forms of 3D models such as `.blend` and `.obj` (*In Blender: File, Export, glTF 2.0*), packed shapes (Draco, meshopt: *Save it without compression*), pictures in other formats than PNG and JPEG, and everything that is damaged.

## 5. Files from strangers

Every number in such a file can be a lie. The rules are those of our other readers:

- **Limits before any memory is taken:**
  - 64 MB for a file, and **4 MB for its description**: as JSON in memory that is many times as much.
  - **Triangles are counted after repeated parts:** a small file can show one shape ten thousand times. At most what `tmds_render::limits` allows for one model. 4096 parts.
  - **Pictures one at a time,** each once, however many shapes use it. Its size is read before it is unpacked: 4096 x 4096 at most, and it is made smaller before the next one. Today's reader unpacks them for each shape, and must not be used for strangers' files as it is.
  - An object that is its own child, or the child of two, is refused. Today's reader refuses every depth that we don't write.
- **What we never write, others do:** numbers of several kinds in one stretch (interleaved), small whole numbers (`KHR_mesh_quantization`), lists of exceptions (sparse), and lists that several shapes share, each using a part. Numbers are read one by one where they are needed, never
  unpacked as a whole.
- **An extension that a file *requires* and that we don't know is refused by its name.** One that it only uses is passed over, and said.
- Nothing in a file can make the app open an address or another file.
- **Names** are cut to 100 letters where they are read, before anything copies them: a name of 3 MB at a material with ten thousand pieces would be 30 GB.
- **Counted for all objects together:** 174,762 triangles, 16,384 pieces of shapes, also those without a surface, and 4,096 objects. Ours that nobody has touched are read by the strict reader, which takes all there is in them: so only if nothing in them is hidden, in another scene or there twice, and what comes out is counted again.
- **What the renderer would refuse is refused while opening:** 256 pictures or 16 of 512 x 512 on one shape.
- **Nothing is farther away than 1000 km,** after everything is in its place.
- **Pictures** are at most 4096 x 4096, and all of a file together have at most as many pixels as four of those. They are made smaller row by row: the largest takes 75 to 170 MB for a moment instead of 360 (measured). A JPEG may go over its picture sixteen times at that size. Lossless ones are refused. Each picture is unpacked once, however often the file is looked at.
- Names are cleaned like those of ghosts, and shown to programs only as texts of others ([scripting.md](scripting.md)).
- Tests: files with bytes and values changed at random by the thousand, cut off everywhere, small files that would become large, and made-up files for the rows of the table in 4 (`open/tests.rs`). **Real files out of Blender** 5.2 and 4.4 (`tests/blender.rs`): untouched, moved corners, a new
  material, a changed picture, a photo, a new name, a copy, stretched and mirrored, paint, a shifted picture, and Blender's cube beside it, each with and without *Custom Properties*. Untouched and with our notes, **not one pixel differs** from the original, wherever one looks from. Of 37 example models of the Khronos group, tried by hand and not in the
  repository, 32 open; four have bones, one has 501,776 triangles.

**Pictures need crates:** `png` and `jpeg-decoder`, both MIT or Apache and without `unsafe` (`jpeg-decoder` only with its feature `platform_independent`). **Measured:** together they add 60 KB to the web download (gzip); the reader, the comparison and the view add another 117 KB.
The first choice for JPEG, `zune-jpeg`, would have made the two 132 KB, over the limit of 100 KB. `jpeg-decoder` is older, and its makers only mend it now. So it was tried with damaged pictures, and none broke it: 6 million of 16 x 16 (their headers can say up to 65,536 pixels), and 77,000 of 512 x 512, 1600 x 1200, 4096 x 16 and 4096 x 4096, in one step and in ten. A test in `open/pictures.rs` goes on with the small ones.

**JPEG is needed for our own blocks, too (tried):** whoever puts a photo on one in Blender has a JPEG in the file, and Blender has no choice for PNG there. JPEGs with four colours, for printing, are refused.

## 6. What the DS can do

Measured for every model, shown as in 2, and only a warning in the studio:

- **Polygons and corners:** 2048 and 6144 for *everything in one frame*, and the game itself aims at 2000. **A square is one polygon there, and a file has only triangles,** so what is shown is *at most* so many percent. Nothing is called too much: the game's own largest model has 2714 polygons ([nsbmd.md](../formats/nsbmd.md)). For comparison: a Stadium bend has 132 triangles, the Desert's start 414.
- **Pictures:** sides up to 1024, 256 colours or fewer in most formats. How much memory is left in a race is not known (tracks-and-blocks.md, *To find out first*, 4).

**For the real game** there is less room than for the studio. What a block can have there is in 12.

## 7. What is driven on

**Each thing on a track says `solid: false`,** from the first version on, although nothing else can be said yet: the track's file must not mean something else later. Scenery can be driven through, and the app says so. A collision shape in the file is kept and can be shown.

Later (T2.2, with M23) it comes from one of three places: an object with the role `collision`; the seen shape itself, if it is simple enough (the game's largest has 372 triangles); or a box around it. **Which ground it is,** road or stone, is said by the name of its material, as we
write it: `Tarmac`, `Stone`, `Wood`. That the exact physics hold on shapes the game never had is not proven yet, and must be shown first (tracks-and-blocks.md, *To find out first*, 2).

**What is driven on gets a fixed form and a checksum of its own.** A drive is only the same drive on the same ground. If the ground were worked out from the `.glb` each time, a better reader would change it, and with it every ghost. So what comes out of the reader is written down once, in the
game's own numbers (corners as whole numbers of 1/4096 m, three to a triangle, a surface for each, in a fixed order), and a ghost names the checksum of that, not of the `.glb`.

## 8. Scenery, and simple models for the distance

A tree is a tree; a hundred of them are the reason for T2.3. **Simpler models made by the program belong to the step in which they are seen first: scenery on a track (10, step 5).** The game shows how far one may go: 595 of its blocks have a simple model, and in the
step's first days those pairs are measured: how many triangles are left, how far the outline moves, and from which distance the game shows them.

- **How:** edges are drawn together, the least important first, as is usual (quadric error), and never across an edge between two materials or two parts of a picture. The person chooses how many triangles are left, or takes the proposal.
- **The preview is at the real distance.** Left the full model, right the simple one, each as large as it is seen in a race at the place where one takes over from the other: on a screen of 256 x 192 pixels with the race's camera, enlarged with whole pixels. A slider moves both nearer and
  farther. Below stands how many pixels differ. Near by, every simple model looks bad, and that is not what it is for.
- **Beside it the sum for the track:** the most triangles that the camera sees at once along the whole way, with and without simple models.

## 9. Where it is kept

- **A kind of its own in the library,** `model`: the file as it came, byte for byte, and a few lines beside it: name, size, light, whose it is, which block it is made from. So a better reader makes a better model out of it later.
- **Name:** the file's, without `.glb`, by the library's rules (library.md 4.1). **Bin:** as everything else (library.md 15): moved there with one click, put back with its name and number, gone only by *Delete for good*. A model that a track or an own block uses can go there, too, and is said to be missing then.
- **Limits:** 8 MB each, the same as in an own block (own-blocks.md 3), and 64 MB of models together, the bin included. The game's blocks have 62 KB on average, and 199 KB at most. Larger ones up to 64 MB can be looked at, but not kept, and that is said. The list holds only the few lines, below 1 KB for each.
- **A newer version of a model works as with saves** (library.md): who drops a file that looks like one that is there is asked *Is this a newer version of tree?* A track that uses it goes on using the old one until somebody says otherwise, for all places at once or for none.
- **A track holds for each thing on it:** the fingerprint of the file, place, turn, **size, light and `solid: false`**. Size and light belong to the thing on the track and not to the model, so the same tree can be there small and large. The builder's track file is JSON of at most 256 KB, so models are never
  inside of it. Whoever gets a track without its models sees a box of the right size there and the name.
- **Sharing a track with its models** in one file asks first, and names whose they are: *These models may belong to somebody. Share them only if you may.* **A changed block of the game cannot be shared with a track:** it is the game's, whatever somebody has done to it. It is known by its note, and
  by its pictures, which are compared with the open game's.

The library and the track file are being worked on by others (`track-builder`). What this page needs from them is only the kind `model` and a list `scenery`, which an older version leaves alone.

## 10. Commands and steps

`tmds models check <file.glb>` says what a file is, what is different here, and what a DS would say. It needs no game. For programs `models.check` and `models.import` come with step 4, when something can be kept.

| | Step | Others are touched |
|---|---|---|
| **1** | **A block changed in Blender. Built:** the reader for our own files, unchanged and changed, with all limits; `tmds models check`; a dropped `.glb` opens beside the original | the list of files that can be opened |
| **2** | **Models from elsewhere. Built** but for bones: the table of 4, JPEG, the car beside it, whose it is | nobody |
| **3** | **On the track** in the place of the game's block (13), and what the real game can have of it (12). **Built** | the picture of a track |
| **4** | Keep it: the library's kind `model`, newer versions, another size | the library |
| **5** | Scenery on a track, `solid: false` | the builder; only when it is merged |
| **6** | Simple models for the distance (8), and with them scenery by the hundred | the builder's picture |

**Finished means:** every model of the game comes back out of our own file exactly, as today; a block saved by Blender without a change looks the same here as the original within what is said in 3; and each row of 4 has a test.

## 11. Decided in the review

1. **The changed block of the game first, scenery after it.** Dropped here, it stands beside the original.
2. A model may be larger than the DS allows, in the studio, with its share of a picture beside it.
3. The light is worked out anew only where the note says `light`, and for new materials on such a shape (3).
4. Two crates for pictures. JPEG was to be only for files from elsewhere; it turned out that ours have it, too (5).
5. Scenery can be driven through at first. The track's file says `solid: false` from the beginning.
6. Simple models by program belong to scenery, with the preview at the real distance.

## 12. Into the real game: what the DS can have of a file

Own blocks are for the real game, as a patch or mod (own-blocks.md, real-ds.md, on the branch `blocks`). **What comes out of a `.glb`, and what the DS can have of it, is worked out here,** without a window and without a graphics card. How it becomes a file of the game is in 14.

**Built** (`crates/tmds-models/src/open/ds.rs`):

```rust
// tmds_models::open
pub fn for_the_ds(o: &Opened, block: &Subject, game: &Game, own: OwnPictures) -> Result<DsLook, String>;

DsLook     { near: DsModel, far: Option<DsModel>, said: Vec<String> }   // said: what is different then, in sentences
DsModel    { materials: Vec<DsMaterial>, pictures: Vec<DsPicture> }
DsMaterial { name, is_the_games, polygon_attr: u32, picture: Option<usize>, reflects, wrap: [Wrap; 2], polygons: Vec<Vec<DsCorner>> }   // three or four corners each
DsCorner   { at: [i32; 3], light: DsLight, mirror: Option<[i16; 3]>, on: [i32; 2] }               // 1/4096 m, seen from the block's own place; 1/16 pixel
DsLight    = Normal([i16; 3]) | Colour(Rgb5) | Material                 // lit by the game; a colour of its own; the material's
DsPicture  = Game { name, size } | Own { name, size, colours: Vec<Rgb5>, has_holes, texels: Vec<u8> }
```

- **Two triangles become one square** where they share an edge and all that belongs to its corners, lie in one plane to 1.6 cm, and have a picture that is not folded. **Measured with all 642 forms of the game's blocks and their 599 simple models:** 125,377 polygons, and the game has 123,736. Every corner is where the game has it to 1/2000 m, and all
  materials and pictures are found to be the game's.
- **Light:** what is lit has directions, and the game lights it at each time of day. What is painted, or has colours of its own, has those and no light. `Material`: neither is in the file, as in some of the game's.
- **A material's colour is lost in the game,** which replaces it in every model of a track. So it is worked into the picture. Without a picture there is a new one of 8 x 8 in that colour, 32 bytes and one of 96 places: so light still falls on it.
- **Names:** a material that the block had keeps its name, and what is not here can be taken from there, such as how it reflects. New ones begin with `own_`, since the game treats some names in a way of its own (`tracklight`, `shadowback`, `dunes` and others). At most 16 letters. The lamps of a start come from the game's block.
- **Pictures:** one that is the same as one of the game's stays that one, by its name, and costs nothing; those of all other blocks of the environment are looked through as well. An own one is made smaller to 64 x 64 and 16 colours, or to what the writer asks for. **Its name is made out of what is in it,** so two blocks with the same picture share it, and no
  others have one name. A hole is one of the colours. More than 255 materials are refused: a model counts them in one byte. Half transparent pictures are not in it yet: what is more than half transparent is a hole, and that is said.
- **The far model** is what has the role `distance` in the file. If there is none, `far` is `None`; an own block can have it in a file of its own (`ground-far.glb`), which goes through the same function as its near one. Making one is 8.
- **Not handed over:** reflections of new materials, glow, bones, movement, and the collision shape, which goes its own way (`Shape::build`).
- **Open the file as it is shown on a track** (`Opening::as_beside`, with the painted materials that `Opened::beside` tells): otherwise paint over the game's light is taken for light.

**The limits stand beside the model** on its page, quietly (`open/room.rs`): about 120 polygons near and 50 in the distance, own pictures of 64 x 64 in 16 colours, the game's for nothing (real-ds.md 3), and which colours would be lost. Only for blocks, and with the way there: `tmds blocks make`.

## 13. A changed block on the track

**Built.** On the page of a changed block there is **Show it on the track.** Theirs is drawn wherever that block stands, in the track's own light and at each time of day.

- **Which track:** the open one if the block is on it, or while somebody drives. If it has the block only in its other form, on the ground or above it, the line says so, and nobody is taken away. Else the first of the game's tracks that has it; if there is none, the line says that. The camera goes in front of the first of them, and **Next one** to the others.
- **The next version keeps the view.** Change, drop, look: if the same block is shown on the open track already, **Show it on the track** changes only the block. It does not go there by itself, since the page beside the original comes first and says what is different.
- **A quiet line above the picture:** *Your block is here 38 times. Only its look is yours.* **Show the game's** and **Back to your block** compare, and **Take it away** ends it. Only where somebody has moved what one drives on: *You have moved the road or a wall. Cars still drive where the game's was.* with **Collision shapes** beside it. All else comes to whoever points at it.
  On a phone of 390 x 760 the picture has 429 of 477 points left, and 385 with the second line. That the road has moved is measured (`Opened::road_has_moved`): places on the collision shape that had a surface within 0.5 m, and now have none that near, by 0.1 m.
- **Only the look.** The placed track knows of it, the simulation does not. The same buttons give the same drive with and without it, byte for byte, and the ghosts are in the same places (`a_changed_block_changes_no_drive`).
- **The placed track says which pieces have the look:** it is opened with `Track::wearing`, and `Placement::own_part` is asked (own-blocks.md 2). It stays the same track, with its name, medals and ghosts. The game's model of each piece is still known (`PlacedPiece::games_models`): it is loaded as well, for the start's lamps, for **Show the game's**, and if the other cannot be drawn.
- **A block on the ground and the same above it** often are two models. Only the one that was saved is replaced, and the line says how many of the other there are. A balloon has three pictures, and a changed one stands for all of them. So it stays when another picture places the track anew.
- **The start's lamps:** a saved start holds only the red one, so amber and green come from the game's block. They go where the red one has gone, and are stretched as it is, but not turned. Whoever takes the red one away has no lamps. The Desert's multilap block has an amber part above the ground and no red one: that stays where it is.
- **A block is one model with one piece for each material** (`StandsFor::models`), however many objects it has: a picture holds 8,192 objects and 32,768 pieces, and each of a file's was one of them at every place. **What is still too much is counted before it is drawn:** then the game's block is there, the line says why, and the rest of the track is as it was. A film says the same. At another
  time of day, or with fewer places, it is tried again.
- **A film has it as the window does.** **A track saved as a 3D model has the game's block,** and the card says so: the changed one is a file of its own already.
- **Not for cars:** they stand beside their original, and that is all.
- **It is only there until the window is closed,** or another block is shown (9).

**Untouched blocks change no pixel:** 192 pictures, of blocks on the ground and above it and of all three starts, at each time of day, with each lamp where the game has any (the Rally's start has none), near and from afar.

**What is too much?** Measured with 38 of one block on one track, whole pictures of 1920 x 1080:

| Triangles in each | Together | Built-in graphics (a new AMD Radeon) | A graphics card (RTX 5070 Ti) |
|---|---|---|---|
| 2,000 | 0.08 million | 5 ms | 3 to 6 ms |
| 10,000 | 0.4 million | 7 ms | 4 to 11 ms |
| 30,000 | 1.1 million | 8 ms | 5 ms |
| 170,000 (nearly the most in a file) | 6.5 million | 35 ms | 11 ms |

60 pictures a second leave 16.7 ms for each. **From 2 million triangles on the line says that it can stutter.** Nothing is refused. Older built-in graphics and phones were not measured, and are slower.

## 14. Into the real game: the file

**Built** (`open/nsbmd.rs`, `open/strips.rs`): the look of a block as an `.nsbmd`, with a `TEX0` if it has pictures that are not the game's.

```rust
// tmds_models::open
pub fn game_look(glb: &[u8], at: LookAt, game: &Game, own: OwnPictures) -> Result<GameLook, String>;
pub const LOOK_WRITER: u32 = 2;                                    // 2: the landscape's pictures, and what does not shine

LookAt   { environment, id: u8, raised: bool, far: bool }          // where it is to go
GameLook { bytes: Vec<u8>, replaces: Vec<String>, polygons, corners, picture_bytes, said: Vec<String>, has_the_games_lamps: bool }

pub fn block_looks(file: &BlockFile, game: &Game) -> Result<Vec<BlockLook>, NoLook>;   // all of a .tmdsblock, for `tmds blocks into-game`
```

- **One call for each file of a block:** near and `far`, on the ground and `raised`. It takes the bytes of a `.glb`, ours or anybody's, and needs no notes in it. `replaces` names the game's files that it stands for, three for a balloon. It is empty where the game has no model for the distance.
- **`far`:** what is marked in the file as the simple model for the distance, else all of it. So it can have the near look, or a `.glb` of its own (`ground-far.glb`).
  - **A new picture goes there as well.** Whoever puts a photo on the road does that on what they see, and forgets the simple model. If that still has the picture that was there before, it gets the new one, and that is said. **What is painted at the corners does not go there,** since the simple model has other corners.
- **The same input always gives the same bytes,** on every computer, and `LOOK_WRITER` goes up when that changes. A test holds the checksums of two files. The steps between colours are a table for that: one of 65,536 inputs lay so near to a step that a power worked out elsewhere could have fallen on the other side.
- **Where it stands:** turned back as it was saved. A file made from another block stands in the same first cell as that did.
- **Each material** is that of the game's block, with what somebody has changed: which sides are seen, how solid it is, how its picture goes on. Light and haze are the game's to give. Where the picture lies is worked into the corners, so no texture matrix is needed, but for the few that reflect.
- **What does not shine** the game knows by the material's name alone (`Model::setupMaterials`): eleven names. If one of these is there in two looks, the second one gets another name of the list that is still free. If none is left, it is said that it shines.
- **Strips:** first those that have the fewest others beside them, each as long as can be. **Only what is different is sent:** a colour, a direction or a place on the picture stays until there is another one.
- **`TEX0`:** if a model has one, the game takes all of its pictures from there, by their number. So all are named, in the model's order. Those of the game are loaded already and found by name: all of the environment's blocks, and the ground around the track; in their place there is one grey picture of 8 x 8, once for all. The screens where the environment's would not be loaded yet (`isNotCanvasMode`) do not exist: nobody ever sets display mode 6
  (read). 4, 16 or 256 colours, whatever is enough.
- **Refused in words:** more than 2048 triangles or squares, or 6144 corners, which is all that a picture holds; more than 255 materials; larger than the DS can count. **Only said:** more polygons or corners than the largest of the game's blocks, and more bytes of pictures than are left in a race.
- **Nobody gets a file that we cannot read ourselves:** each is read back, and every byte of it has to be accounted for.

**Proven, in this order:**

| | |
|---|---|
| **Our own reader** | All 1233 looks of the game's blocks (638 near, 595 far), out of a `.glb` that another program has saved: the same polygons, colours and places on the pictures, corner by corner, and the same materials, all lamps of the starts among them. Only three shapes without any area are left out |
| **Drawn** (640 x 480) | 902 of them are the same as the game's to the pixel. Where one is not, 2.6 % of the picture differ at most: squares with an uneven picture are divided along the other side by our renderer, which the DS does not do |
| **Corners** | **3 % fewer than the game's own files:** 230,822 for 238,089 near, 106,385 for 108,878 far. For a single one up to 29 % more |
| **The real game,** in melonDS, unchanged blocks | 324 of Stadium's 376 files written anew in one copy (for the others the archive has no room): race and editor look the same, the car is at the same place to the last bit at all of 46 moments, on two tracks. Up to 3 % of the pixels differ, at the edges of fields |
| **The real game,** a photo on the finish | There from afar, near, and in the editor, at the same time and speed. The game counts 1024 bytes of pictures and 32 of colours more, once for both models |

One call takes 72 ms (release, one core), most of it for finding out what is painted.

**Seen since:** lifted and painted blocks in all three environments, near and far, at each time of day ([own-blocks.md](own-blocks.md) 7.11).

**Not proven:** a real console, a photo on a block of the Desert or Rally in the real game, a block with holes in its picture there.
