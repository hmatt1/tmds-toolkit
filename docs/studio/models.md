# 3D models as files (M22)

The game's cars, blocks and tracks as files that Blender and other programs open. First **out** (this page), later **in** (7).

**State:** out is built: in the app, as `tmds models export` and as the command `models.export`, for models, blocks, cars and whole tracks. In (7) is only a plan.

What somebody saves belongs to the makers of the game. Every file says that in its `copyright`, and the app says it in one quiet sentence.

## 1. The format

**glTF 2.0, as one `.glb` file.** Blender reads it without help, and by their makers' word so do Windows, Godot, Unreal and three.js; it is an open standard with a
[checker](https://github.com/KhronosGroup/glTF-Validator); and everything is in one file, pictures included. OBJ knows neither parts nor colours at the corners, FBX is closed, STL has no pictures.

The writer is our own: some 900 lines with its pictures and colours, and 560 for the reader. JSON, packing and check values come from crates that are in the tree already.

## 2. What becomes what

| On the DS | In the file | |
|---|---|---|
| **Size** | 1 unit = **1 metre**. A cell of a track is 32 x 8 x 32 m, a car 3.9 to 5 m long | exact: the game's speedometer counts a unit as a metre, too |
| **Directions** | X to the left, Y up, Z forward | exact: glTF has the same. Blender turns Y up into its own Z up by itself |
| **Shape** | triangles, each corner at the very same place | exact. Strips and quads become triangles, in the same order |
| **Names** | of the model, its shapes, materials and pictures | exact. A shape's name is in our note, since other programs don't show it |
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

## 5. What can be saved

| Thing | In the file |
|---|---|
| A **model** | one object |
| A **block** | one object, turned as it is shown, on the ground or raised, its cell's middle at 0. If wanted, its collision shape |
| A **car** | body, wheels and hubs in the chosen skin, standing on the ground, each wheel with its middle on its axle. Looks as in the app: in a race, as others see it, in the shop, when choosing a skin. Only the first has wheels of its own |
| A **track** | see below. If wanted, the collision shapes of all its blocks |

**A track** is a tree of objects, with the track's name at the top:

- `Blocks`: each block at its place, called by the name of its model and its number on the track. Blocks of the same kind share their shape.
- `Pillars` and `Surroundings`, if it has some, and `Ground`.
- `Sky`, an object of its own, so that one click hides it.
- `Lines`: empty objects without a shape, called `Start`, `Checkpoint 1`, `Finish`, where the game has its lines, and turned as they are.

The largest of the 123 has 1.1 MB (`pla/medium/0`), 209 objects are the most (`pla/medium/2`). Putting one together and writing it takes a tenth of a second at most, and Blender opens it in about 0.2 s (the first file after its start in 2 s).

**The collision shape** is what cars really drive on, coloured by what the car feels there. It is called `... collision` and lies in **a second scene** of the file, so that it does not cover the model. Blender 5.2 shows the first scene and
leaves the second one's collection unticked. Blender 4.4 shows both at once: there one hides it by hand. glTF's own way of hiding something (`KHR_node_visibility`) is known to neither of them (tried).

**A block that is turned gets colours of its own,** since the light falls on it otherwise. So on a track a kind of block is there up to four times, once for each way it is turned, with the same pictures. *Lit by the
other program* needs it only once.

**Simpler models for the distance.** The game has some: most blocks have a second model, and a car has three. **Each becomes a file of its own.** glTF has an extension for putting them into one file (`MSFT_lod`), but Blender 4.4 and 5.2 don't
know it: both show the simple model inside of the full one (tried). Making new simple models is T2.3 and comes later.

**Skins.** One file has one skin. An extension for all 16 in one (`KHR_materials_variants`) can follow, if somebody misses it.

**In the app:** *Save as 3D model…* where one looks at the thing, with a small card: the light, and where there is one, the collision shape and the simple model for the distance (`model_view/save_card.rs`; each view only says what it shows).

**By command:** `tmds models export <rom> <what> <file.glb>`, with `what` as the app's `--select` has it (`sta/0x07`, `desert/3/race`, `sta/easy/0`) or a model's path; `--light program`, `--collision`, `--distance`, `--raised`,
`--time-of-day`, `--force`. For programs it is `models.export` ([commands.md](commands.md)), under the same rules for files as every other command. It is a query and no job: it takes less time than a picture. Both look at the thing
from the place where the app looks first, so *light as in the game* can differ a little from what somebody has saved in the app.

**On the web** it is the same code: a track saved in Chrome and in Edge with the other program's light is byte for byte the one of `tmds`. The site's download grows by 55 KB.

**Only an idea:** a ghost's drive as an animation of its car, or its line as a curve.

## 6. How we know

- **Out and in again** (T2.1), all 1747 models: 1 559 490 corners of triangles have the same place, direction, colour and place on the picture, bit by bit, once the changes above are allowed for. Every
  picture, material and name is the same. (`every_model_out_and_in_again`)
- **Drawn again:** a Stadium bend, the Desert's start and the Rally car, 640 x 480, without haze. Our renderer draws the original, the file with our notes, and the file as every other program understands it: **no pixel
  differs**. Of a whole track (`sta/easy/0`) 96 of 307,200 pixels do, 41 of them clearly, most likely since the game's quarter turns are a hair off and a file can only have real ones. (`files_look_like_the_original`) The third holds from where one looked when saving; from
  elsewhere the light and the reflections stay behind.
- **All blocks, cars and tracks:** 402 blocks, 236 of them raised as well, each with its collision shape, which lies where the block is; 595 simple models; the three cars with one skin each in all four looks, their wheels round their axles to 2 cm and on the
  ground; and the 123 tracks, with every object at its place, and start, checkpoints and finish where they are (`crates/tmds-models/tests/game.rs`).
- **The Khronos validator** (2.0.0-dev.3.10) has no error or warning for any of the 1747 models, nor for all tracks. Of the empty objects it notes that they are empty. It is not part of the repository; `write_samples` writes files for it.
- **Blender** 5.2 and 4.4, without a window: names, places and numbers of triangles are right. Drawn from the same place, the pixels of a block, a car and a whole track differ from ours by 4 to 6 of 255 on average, nearly all of them darker, as section 4 says.
- **In the app**, through its real card: a made-up model in every test run, a block, a car and a track with the game (`model_view/save_card_tests.rs`), and a visitor in Chrome and Edge (`tests/browser/run.py`).
- Made-up models go through the same in every test run, damaged files among them (`crates/tmds-models/tests/made_up.rs`).

**Not tried:** Windows' own viewer, Godot, Unreal, three.js.

## 7. In again (later)

The reader of today only knows our own files, and is strict. How models come in, ours and those from elsewhere: [model-import.md](model-import.md), a design that waits for its review.
