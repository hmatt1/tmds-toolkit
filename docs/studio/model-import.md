# 3D models in (M22, second half)

**State: reviewed and decided (11). Nothing of it is built.** The way out is built: [models.md](models.md). The plan it belongs to: [tracks-and-blocks.md](tracks-and-blocks.md) (M22, T2.1 to T2.4).
**(tried)** was tried for this page with Blender 5.2 and 4.4; **(?)** is a guess.

## 1. What somebody wants

1. **"I have changed the game's block in Blender. Show it to me beside the original, in the game's light."** Later it becomes a block of their own (M23).
2. **"Would that work on a DS?"** They want to know what is too much, before they work on it for days.
3. **"I have a tree from somewhere. Put it beside my track."** Scenery: it is seen, and at first nobody can touch it. And then a hundred of them.

**In this order.** The first is worth something from its first day: save a block, change it, drop it here. It is for the **studio** only: nothing is written into a game file (M25), and none of the game's models is replaced.

## 2. How it goes

One drops a `.glb` on the window, or takes it by **+ Add file**.

**A changed block of the game** is known by its note (`block`, `turn`, `raised`; [models.md](models.md) 2). It opens beside the original, both in the game's light, and turning one turns the other. Without a game open there is only the changed one.

**Every other model** opens alone. **A car of the game always stands beside it,** drawn from the open game, or as a plain box of its size if there is none. *Is this the right size?* No rule can know that: glTF counts in metres, but many files are in centimetres. Buttons
make it 100 times smaller or larger, and a field takes any other size.

> **tree.glb**
> 1,240 triangles, 2 pictures, 3.1 m high
> By *somebody*, CC-BY 4.0
> *What is different here*
> - 1 picture was made smaller: 2048 x 2048 to 256 x 256.
> - Shine and bumps are left out: the DS has none.
>
> **On a DS:** 60 % of what one picture may hold.

- **Light:** the game's, or the file's own colours without light. What the file says is chosen first.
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

What lies exactly on another surface was lifted by 2 mm in the file. That stays, and its test for the same depth is dropped: Blender rounds directions, so it could not be put back exactly.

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
| A picture of any size | sides of 8, 16, 32 and so on up to 256 for scenery, whole texels | if it became smaller |
| Smoothly drawn pictures | whole texels: the DS cannot smooth | once |
| Shine, metal, bumps, glow, shadows | left out | yes, by name |
| Bones and movement | left out; it stands as it does at rest | yes |
| Cameras and lamps | left out | no: nobody expects them |

**Refused, with a sentence that helps:** `.gltf` with files beside it (*Save it as one .glb file*), packed shapes (Draco, meshopt: *Save it without compression*), pictures in other formats than PNG and JPEG, and everything that is damaged.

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
- Names are cleaned like those of ghosts, and shown to programs only as texts of others ([scripting.md](scripting.md)).
- Tests: our own files with bytes changed at random by the thousand, cut off everywhere, and small made-up files for each row of the table in 4. The example models of the Khronos group are tried by hand, and are not in the repository.

**Pictures need crates.** Looked up in December 2026: `png` (MIT or Apache, `unsafe` forbidden) and `zune-jpeg` (MIT, Apache or Zlib, `unsafe` forbidden if its features for special processors are off). Both are in our lock file already. **JPEG is only for files from elsewhere:** ours have PNG, and
Blender leaves them so. How much the web download grows is measured before it goes in; above 100 KB the browser unpacks JPEG itself.

## 6. What the DS can do

Measured for every model, shown as in 2, and only a warning in the studio:

- **Polygons and corners:** 2048 and 6144 for *everything in one picture*, and the game itself aims at 2000. So a model has no limit of its own, but a share. For comparison: a Stadium bend has 132 triangles, the Desert's start 414, and the game's largest model 2714 polygons ([nsbmd.md](../formats/nsbmd.md)).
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

`models.import` with `from` (a file or bytes), `light`, `size`; it answers with what is different and what the DS says of it. `models.check` is the same without keeping anything. On the command line: `tmds models check <file.glb>`. Both need no game.

| | Step | Others are touched |
|---|---|---|
| **1** | **A block changed in Blender:** the reader for our own files, unchanged and changed, with all limits; `tmds models check`; a dropped `.glb` opens beside the original | the list of files that can be opened |
| **2** | **Models from elsewhere:** the table of 4, JPEG, the car beside it, whose it is | nobody |
| **3** | Keep it: the library's kind `model`, newer versions | the library |
| **4** | Scenery on a track, `solid: false` | the builder; only when it is merged |
| **5** | Simple models for the distance (8), and with them scenery by the hundred | the builder's picture |

**Finished means:** every model of the game comes back out of our own file exactly, as today; a block saved by Blender without a change looks the same here as the original within what is said in 3; and each row of 4 has a test.

## 11. Decided in the review

1. **The changed block of the game first, scenery after it.** Dropped here, it stands beside the original.
2. A model may be larger than the DS allows, in the studio, with its share of a picture beside it.
3. The light is worked out anew only where the note says `light`.
4. Two crates for pictures, JPEG only for files from elsewhere.
5. Scenery can be driven through at first. The track's file says `solid: false` from the beginning.
6. Simple models by program belong to scenery, with the preview at the real distance.
