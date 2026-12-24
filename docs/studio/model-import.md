# 3D models in (M22, second half)

**State: a design for the review. Nothing of it is built.** The way out is built: [models.md](models.md). The plan it belongs to: [tracks-and-blocks.md](tracks-and-blocks.md) (M22, T2.1 to T2.4).
**(tried)** was tried for this page with Blender 5.2 and 4.4; **(?)** is a guess.

## 1. What somebody wants

1. **"I have changed the game's block in Blender. Show it to me here."** Later it becomes a block of their own (M23).
2. **"I have a tree from somewhere. Put it beside my track."** Scenery: it is seen, and at first nobody can touch it.
3. **"Would that work on a DS?"** They want to know what is too much, before they work on it for days.

The first version does 1 and 3, and prepares 2. It is for the **studio** only: nothing is written into a game file (M25), and none of the game's models is replaced.

## 2. How it goes

One drops a `.glb` on the window, or takes it by **+ Add file**. It opens in the model viewer that is there already, in the game's light, with a panel:

> **tree.glb**
> 1,240 triangles, 2 pictures, 3.1 m high
> *What is different here*
> - 1 picture was made smaller: 2048 x 2048 to 256 x 256.
> - Shine and bumps are left out: the DS has none.
>
> **On a DS:** too much for scenery. It would take 60 % of what one picture may hold.

- **The size is asked about only if it looks wrong:** under 10 cm or over 1 km. glTF counts in metres, but many files are in centimetres. *This is 310 m high. Make it 3.1 m?*
- **Light:** the game's, or the file's own colours without light. What the file says is chosen first.
- Nothing is kept until somebody clicks **Keep it**, as with saves today.

## 3. What a file still knows after Blender

Our own block, car and track, opened in Blender and saved again **(tried)**:

| | Saved as usual | With *Custom Properties* ticked |
|---|---|---|
| Names, places, parts, triangles | there | there |
| Colours at the corners, directions, places on the picture | there | there |
| "Show the colours as they are" (unlit), cut out, blended | there | there |
| Pictures | there, as PNG | the same |
| Our notes at **materials**: the DS's own light, colours and transparency | **gone** | there |
| Our notes at **shapes**: the original strips and names | **gone** | **gone** |
| The second scene with the collision shape | 5.2 keeps it. 4.4 puts it into the first one; its name is still there | the same |

So there are three kinds of file, and the reader finds out by itself which one it has:

1. **Ours, unchanged** (notes everywhere): exactly the same model as before, as today.
2. **Ours, changed** (notes at materials only): shape from the file, the DS's values from the notes.
3. **From elsewhere** (no notes): everything from what glTF says (4).

**The trap in 2:** *light as in the game* has the light in the colours already. If the game's light fell on it again, it would be there twice. A material that is unlit in the file and lit in its note tells us so. Then the colours are dropped and the
light is worked out anew from the directions, which are in the file for that. Whoever has painted the corners in Blender would lose that, so it can be switched: *Light it anew* or *Leave the colours as they are*.

**A collision shape** is known by its name (`... collision`), not by the scene it lies in.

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

- **Limits before any memory is taken:** 64 MB for a file, the limits of `tmds_render::limits` for corners, triangles, materials and texels, 32 parts within each other, 4096 parts. A picture's size is read and counted before it is unpacked.
- Nothing in a file can make the app open an address or another file.
- Names are cleaned like those of ghosts, and shown to programs only as texts of others ([scripting.md](scripting.md)).
- Tests: our own files with bytes changed at random by the thousand, cut off everywhere, and small made-up files for each row of the table in 4. The example models of the Khronos group are tried by hand, and are not in the repository.

**Pictures need a crate.** Our PNG reader only knows what we write. Real files have every kind of PNG, and JPEG. Writing that ourselves would be unwise. To find out first: which crates, with which licence, without `unsafe` of their own if possible, and how much the web download
grows. If JPEG costs more than 100 KB there, the browser can unpack it itself.

## 6. What the DS can do

Measured for every model, shown as in 2, and only a warning in the studio:

- **Polygons and corners:** 2048 and 6144 for *everything in one picture*, and the game itself aims at 2000. So a model has no limit of its own, but a share. For comparison: a Stadium bend has 132 triangles, the Desert's start 414, and the game's largest model 2714 polygons ([nsbmd.md](../formats/nsbmd.md)).
- **Pictures:** sides up to 1024, 256 colours or fewer in most formats. How much memory is left in a race is not known (tracks-and-blocks.md, *To find out first*, 4).

**Not in the first version:** joining triangles to strips, pictures in the DS's own formats with a palette (T2.4), and simple models for the distance (T2.3). They are of use only when something goes into the game (M25) or stands on a track by the hundred.

## 7. What is driven on

The first version takes no notice of it for driving: scenery can be driven through, and the app says so. A collision shape in the file is kept and can be shown.

Later (T2.2, with M23) it comes from one of three places: an object called `... collision`; the seen shape itself, if it is simple enough (the game's largest has 372 triangles); or a box around it. **Which ground it is,** road or grass, is said by the name of its material, as we
write it: `Tarmac`, `Stone`, `Wood`. That the exact physics hold on shapes the game never had is not proven yet, and must be shown first (tracks-and-blocks.md, *To find out first*, 2).

## 8. Where it is kept

- **A kind of its own in the library,** `model`: the file as it came, byte for byte, and a few lines beside it: size, light, name. So a better reader makes a better model out of it later. 8 MB each at most (?).
- **A track names its scenery by the fingerprint of the file,** with place, turn and size. The builder's track file is JSON of at most 256 KB, so models are never inside of it. Whoever gets a track without its models sees a box there and the name.
- **Sharing a track with its models** in one file asks first: *These models may belong to somebody. Share them only if you may.*

The library and the track file are being worked on by others (`track-builder`). What this page needs from them is only the kind `model` and a list `scenery`, which an older version leaves alone.

## 9. By command

`models.import` with `from` (a file or bytes), `light`, `size`; it answers with what is different and what the DS says of it. `models.check` is the same without keeping anything. On the command line: `tmds models check <file.glb>`. Both need no game.

## 10. Steps

| | Step | Others are touched |
|---|---|---|
| **1** | The reader for all three kinds, the limits, the list of what is different, `tmds models check` | nobody: only `tmds-models` and `tmds-cli` |
| **2** | A `.glb` opens in the model viewer, with the panel of 2 | the list of files that can be opened |
| **3** | Keep it: the library's kind `model` | the library |
| **4** | Scenery on a track | the builder; only when it is merged |

**Finished means:** every model of the game comes back out of our own file exactly, as today; a block saved by Blender without a change looks the same here as the original within what is said in 3; and each row of 4 has a test.

## 11. Questions for the review

1. **Scenery first, or the game's own blocks changed in Blender first?** Recommended: both are the same work up to step 2, so the question can wait until then.
2. **May a model be larger than the DS allows?** Recommended: yes in the studio, with the share of 6 beside it, as the plan has it for tracks.
3. **Light it anew, or leave the colours** (3) as the default for our own changed files? Recommended: anew, since painting the corners is rare and light twice looks wrong on every block.
4. **Two crates for pictures** (5): agreed, if the licence fits and the web download grows by less than 100 KB?
5. **Is it enough to drive through scenery at first** (7)? Recommended: yes, and said on the panel.
