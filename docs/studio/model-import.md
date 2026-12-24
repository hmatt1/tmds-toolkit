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

**A car of the game stands beside it,** drawn from the open game, or as a plain box of its size if there is none. *Is this the right size?* No rule can know that: glTF counts in metres, but many files are in centimetres. (Buttons that change the size come with step 3, when there is something that keeps it.)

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

**Not in the first version:** joining triangles to strips, and pictures in the DS's own formats with a palette (T2.4). They are of use only when something goes into the game (M25).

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

- **A kind of its own in the library,** `model`: the file as it came, byte for byte, and a few lines beside it: name, size, light, whose it is. So a better reader makes a better model out of it later. 8 MB each at most (?).
- **A newer version of a model works as with saves** (library.md): who drops a file that looks like one that is there is asked *Is this a newer version of tree?* A track that uses it goes on using the old one until somebody says otherwise, for all places at once or for none.
- **A track holds for each thing on it:** the fingerprint of the file, place, turn, **size, light and `solid: false`**. Size and light belong to the thing on the track and not to the model, so the same tree can be there small and large. The builder's track file is JSON of at most 256 KB, so models are never
  inside of it. Whoever gets a track without its models sees a box of the right size there and the name.
- **Sharing a track with its models** in one file asks first, and names whose they are: *These models may belong to somebody. Share them only if you may.* **A changed block of the game cannot be shared with a track:** it is the game's, whatever somebody has done to it. It is known by its note, and
  by its pictures, which are compared with the open game's.

The library and the track file are being worked on by others (`track-builder`). What this page needs from them is only the kind `model` and a list `scenery`, which an older version leaves alone.

## 10. Commands and steps

`tmds models check <file.glb>` says what a file is, what is different here, and what a DS would say. It needs no game. For programs `models.check` and `models.import` come with step 3, when something can be kept.

| | Step | Others are touched |
|---|---|---|
| **1** | **A block changed in Blender. Built:** the reader for our own files, unchanged and changed, with all limits; `tmds models check`; a dropped `.glb` opens beside the original | the list of files that can be opened |
| **2** | **Models from elsewhere. Built** but for bones: the table of 4, JPEG, the car beside it, whose it is | nobody |
| **3** | Keep it: the library's kind `model`, newer versions, another size | the library |
| **4** | Scenery on a track, `solid: false` | the builder; only when it is merged |
| **5** | Simple models for the distance (8), and with them scenery by the hundred | the builder's picture |

**Finished means:** every model of the game comes back out of our own file exactly, as today; a block saved by Blender without a change looks the same here as the original within what is said in 3; and each row of 4 has a test.

## 11. Decided in the review

1. **The changed block of the game first, scenery after it.** Dropped here, it stands beside the original.
2. A model may be larger than the DS allows, in the studio, with its share of a picture beside it.
3. The light is worked out anew only where the note says `light`, and for new materials on such a shape (3).
4. Two crates for pictures. JPEG was to be only for files from elsewhere; it turned out that ours have it, too (5).
5. Scenery can be driven through at first. The track's file says `solid: false` from the beginning.
6. Simple models by program belong to scenery, with the preview at the real distance.
