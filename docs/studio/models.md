# 3D models as files (M22)

The game's cars, blocks and tracks as files that Blender and other programs open. First **out** (this page), later **in** (7).

**State:** the writer and the reader are built (`crates/tmds-models`) and tried with every model of the game (6). **Not built yet:** the button in the app, the command,
collision shapes, whole tracks. What is only planned says so.

What somebody saves belongs to the makers of the game. Every file says that in its `copyright`, and the app will say it in one quiet sentence.

## 1. The format

**glTF 2.0, as one `.glb` file.** Blender reads it without help, and by their makers' word so do Windows, Godot, Unreal and three.js; it is an open standard with a
[checker](https://github.com/KhronosGroup/glTF-Validator); and everything is in one file, pictures included. OBJ knows neither parts nor colours at the corners, FBX is closed, STL has no pictures.

The writer is our own: some 900 lines, and 500 for the reader. JSON, packing and check values come from crates that are in the tree already.

## 2. What becomes what

| On the DS | In the file | |
|---|---|---|
| **Size** | 1 unit = **1 metre**. A cell of a track is 32 x 8 x 32 m, a car 3.9 to 5 m long | exact: the game's speedometer counts a unit as a metre, too |
| **Directions** | X to the left, Y up, Z forward | exact: glTF has the same. Blender turns Y up into its own Z up by itself |
| **Shape** | triangles, each corner at the very same place | exact. Strips and quads become triangles, in the same order |
| **Names** | of the model, its shapes, materials and pictures | exact. Other programs don't show the names of shapes |
| **Pictures** | PNG inside the file, whole texels without smoothing | exact, but as colours: a palette is not kept as one |
| **Repeating, mirroring** | the same three ways in glTF | exact |
| **Holes in a picture** | *cut out* (`MASK`) | exact |
| **Half transparent** | *blended* (`BLEND`), for a picture with half-transparent texels or a material that is | looks the same; what is drawn first is up to the other program |
| **Seen from both sides** | `doubleSided` | exact |
| **Colours at the corners** | `COLOR_0` | exact |
| **The game's light** | see 3 | |
| **Reflections** (windows, chrome) | stand still, as seen from where one looks when saving | **ours**: glTF has nothing that moves with the view |
| **Parts** (body, four wheels, hubs) | each an object of its own with its own middle, so that wheels can be turned | exact, as the car stands at rest |
| **Nodes** | their place is worked into the corners | the game has one node in each model, and in only 10 models it moves, turns or scales anything |

The game has no animations of pictures, materials or joints, so there are none to save ([nsbmd.md](../formats/nsbmd.md) 15).

**What we write for ourselves.** Beside each material and shape is a small note (`extras.tmds`) with the DS's own values: its colours, light, transparency, reflection. Other programs
pass over it. With it we get back exactly what was saved.

## 3. Light

The DS lights a model at its corners, with lamps that partly move with the camera. No other program does that. So there are two kinds of file:

- **As in the game** (the default). The light is in the colours, worked out with the game's formula as seen from where one looks when saving, and the file says *show the colours as they are*
  (`KHR_materials_unlit`). It looks like in the app at once, everywhere, but another program's lamps do nothing to it.
- **Lit by the other program.** Pictures and directions only, for whoever wants to build a scene with lamps of their own. Lamps such as the red ones at the start keep their colour.

Both have the directions for the light, so a person can change from one to the other in Blender.

## 4. What is lost

Said to the person after saving, if it concerns the thing (`Written::lost`):

- **Reflections stand still.** 112 of the game's 1747 models have some.
- **What lies exactly on another surface is lifted by 2 mm,** or it would flicker elsewhere. 32 models: the sheen on the Desert car where one chooses or buys a skin.
- **A picture that always faces you** stands still. 2 models, which the game never shows.

Always so, and only said here:

- **The haze** of a race. The app shows a block with it, so there it is a little paler than in the file.
- **A car's shadow.** On the DS that is a space in which the ground is darkened, no surface.
- **The DS's rough colours.** Other programs multiply colours as light, the DS as they are shown. So they are a little darker there, by 3 % of full brightness at most.
- **Triangles without a surface,** which strips need to get from one place to another: 65 in the whole game, one whole shape among them.
- **Where a picture would be** that the game itself doesn't find, as on the cars in its shop.

## 5. What can be saved (planned)

| Thing | In the file |
|---|---|
| A **model** | one object |
| A **block** | one object, on the ground or raised, its cell's middle at 0. If wanted, its **collision shape** as a second one, called `... collision`, coloured by what the car feels there |
| A **car** | body, wheels and hubs in the chosen skin, standing on the ground. Looks as in the app: in a race, as others see it, in the shop, when choosing a skin |
| A **track** | each block an object at its place, called by its name and number; blocks of the same kind share their shape. Pillars, surroundings, ground and sky apart from them. Empty objects called `Start`, `Checkpoint 1`, `Finish` where the game has its lines |

**A block that is turned gets colours of its own,** since the light falls on it otherwise. So on a track a kind of block is there up to four times, once for each way it is turned, with the same pictures. *Lit by the
other program* needs it only once.

**Simpler models for the distance.** The game has some: most blocks have a second model, and a car has three. **Each becomes a file of its own.** glTF has an extension for putting them into one file (`MSFT_lod`), but Blender 4.4 and 5.2 don't
know it: both show the simple model inside of the full one (tried). Making new simple models is T2.3 and comes later.

**Skins.** One file has one skin. An extension for all 16 in one (`KHR_materials_variants`) can follow, if somebody misses it.

**In the app:** *Save as 3D model...* where one looks at the thing, with a small card: the light, and for a block its collision shape. **By command:** `tmds models export <rom> <what> <file.glb>`, with
`what` as the app's `--select` has it (`sta/0x07`, `desert/3/race`, `sta/easy/0`) or a model's path. In a session it is `models.export`, a job, beside `models.export_textures` ([commands.md](commands.md)).

**Only an idea:** a ghost's drive as an animation of its car, or its line as a curve.

## 6. How we know

- **Out and in again** (T2.1), all 1747 models: 1 559 490 corners of triangles have the same place, direction, colour and place on the picture, bit by bit, once the changes above are allowed for. Every
  picture, material and name is the same. (`every_model_out_and_in_again`)
- **Drawn again:** a Stadium bend, the Desert's start and the Rally car, 640 x 480, without haze. Our renderer draws the original, the file with our notes, and the file as every other program understands it: **no pixel
  differs**. (`a_model_a_block_and_a_car_look_the_same`) The second holds from where one looked when saving; from elsewhere the light and the reflections stay behind.
- **The Khronos validator** (2.0.0-dev.3.10) has no error, warning or hint for any of the 1747, nor for the three above in both kinds. It is not part of the repository; `write_saved_models` writes the files for it.
- **Blender** 5.2 and 4.4, without a window: the names, sizes and numbers of triangles are right. Drawn from the same place, the pixels of the thing differ from ours by 4 to 6 of 255 on average, nearly all of them darker, as section 4 says.
- Made-up models go through the same in every test run, damaged files among them (`crates/tmds-models/tests/made_up.rs`).

**Not tried:** Windows' own viewer, Godot, Unreal, three.js.

## 7. In again (later)

The reader of today only knows our own files. It is strict, and a base for the real one:

1. **A file of ours, unchanged:** the notes give back the same model.
2. **A file of ours, changed in Blender:** Blender keeps notes at materials as *custom properties* if one ticks that when saving. Where they are gone, and for **models from elsewhere**, the DS's values are chosen from what glTF says: one
   or both sides, transparency, light yes or no.
3. **What the DS cannot do** is worked out and shown before anything is taken over: too many corners, large pictures, smooth transparency (T2.3, T2.4).
4. **What is driven on** is a second shape (T2.2): an object called `... collision`, as we write it, or made from the first.
5. **Pictures** then need a real PNG and JPEG reader. That is the one place where a crate will be worth it.
