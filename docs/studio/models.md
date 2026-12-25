# 3D models as files (M22)

The game's cars, blocks and tracks as files that Blender and other programs open. First **out** (this page), later **in** (7).

**State:** out is built: in the app, as `tmds models export` and as the command `models.export`, for models, blocks, cars and whole tracks. In (7) is begun: a file opens beside its original.

What somebody saves belongs to the makers of the game. Every file says that in its `copyright`, and the app says it in one quiet sentence.

## 1. The format

**glTF 2.0, as one `.glb` file.** Blender, Godot and three.js open it without help (tried, 6), and by their makers' word so do Windows and Unreal; it is an open standard with a
[checker](https://github.com/KhronosGroup/glTF-Validator); and everything is in one file, pictures included. OBJ knows neither parts nor colours at the corners, FBX is closed, STL has no pictures.

The writer is our own: some 900 lines with its pictures and colours, and 560 for the reader. JSON, packing and check values come from crates that are in the tree already.

## 2. What becomes what

| On the DS | In the file | |
|---|---|---|
| **Size** | 1 unit = **1 metre**. A cell of a track is 32 x 8 x 32 m, a car 3.9 to 5 m long | exact: the game's speedometer counts a unit as a metre, too |
| **Directions** | X to the left, Y up, Z forward | exact: glTF has the same. Blender turns Y up into its own Z up by itself |
| **Shape** | triangles, each corner at the very same place | exact. Strips and quads become triangles, in the same order |
| **Names** | of the model, its shapes, materials and pictures | exact. A shape's name is in our note, since other programs don't show it. What decides the names of objects: 5 |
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

### Our notes

Beside each object, material and shape is a small note, `extras.tmds`, for whoever reads the file again. Other programs pass over it. **Files that people keep can't be changed afterwards, so this form stays.** What is added later gets new names,
and a reader passes over names that it does not know. If something has to mean another thing, `version` becomes 2, and a reader that only knows 1 says that the file is from a newer toolkit.

| At | What it says |
|---|---|
| the file (`asset`) | `version`, and what was `lost`, in sentences |
| a **scene** | its `role`: `seen`, `collision` or `distance` |
| an **object** | `version` and `role`, see below |
| a **material** | `version`; `dif_amb`, `spe_emi` and `polygon_attr`: the DS's own values for colours, light and transparency; `colour`: whose colour the corners have, `light` (the game's light), `own` or `material`; with `light` also `lit_as`: which light that is, `race`, `neutral` or `car`, or `program` if another program is to light it; and `seen_from`, if it is in the colours: the direction in which one looked (both are not in files of the first version, of 2026-12-24); for a mirror `reflection`: its size |
| a **shape** | its name, `colour` as above, and what is needed to get back exactly what was saved: `lifted`, `no_direction` |

| `role` of an object | What else |
|---|---|
| `block`, and its `collision` and `distance` | `block`: its name in every command, like `sta/0x07`; `turn`: 0 to 3 quarters to the left, seen from above; `raised`: which of its models above the ground. On a track also `number`, its place in the track's file |
| `pillar` | the `block` that stands on it, with that one's `turn` and `number`; `pillar`: its own number |
| `line` | `line`: `start`, `checkpoint` or `finish`; `number` as in the app; `width_m` and `height_m`: how far it reaches, with its middle at the object |
| `track` | `track`, like `sta/easy/0`, if it is one of the game's. Of a person's own nothing is said. `time_of_day` |
| `ground`, `sky`, `surroundings` | |
| `car` for all of it, `body`, `wheel`, `hub`, `distance` | `car`, like `rally/3` (skins from 1 on); `look`, as `--select` has it; `which`: `front left` and so on |
| `model` | any other |

**Blender keeps the notes at objects and materials** if *Custom Properties* is ticked when saving there, and never those at shapes (5.2 and 4.4, tried). So the note at a material has to be enough to know whether the game's light is in the colours; a material that is
used both ways is in the file twice. An object that somebody has renamed, moved or copied is still known by its note.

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
| A **block** | one object, turned as it is shown, on the ground or raised, its cell's middle at 0 |
| A **car** | body, wheels and hubs in the chosen skin, standing on the ground, each wheel with its middle on its axle. Looks as in the app: in a race, as others see it, in the shop, when choosing a skin. Only the first has wheels of its own |
| A **track** | see below |

**A track** is a tree of objects, with the track's name at the top. A puzzle is there as it is given, without the blocks that are missing. **A track that somebody has built,** out of a save or in the track builder, can be saved like any other, in the app and by command, and is called
only by what it is: `Stadium track`. What its author has called it, whose save it is from and its slot are not in the file, which goes to others. Its blocks are the game's, so what the card says of them holds there, too: *The models belong to the makers of the game they are from.*

- `Blocks`: each block at its place, called by the name of its model and its number on the track: `Road 007`.
- `Pillars`, if it has some.
- `Lines`: empty objects without a shape, called `Start`, `Checkpoint 1`, `Finish`, where the game has its lines, and turned as they are.
- **Only if ticked** the landscape: `Ground`, `Surroundings`, and `Sky`, an object of its own. A track's blocks reach over some 500 m, the landscape over 2400. Many programs begin with all of a file in view, and then the track is a small ring under a dome (tried
  with three.js).

**Names don't depend on chance.** A shape is called after its model, `Road`, however often and wherever it is used, and an object after what it is. A single thing is always one object, turned or not. The same thing gives the same names and the same tree each time.

**A block that is turned gets shapes of its own,** `Road, turned 90`, since the light falls on it otherwise. So on a track a kind of block is there up to four times, with the same pictures. *Lit by the other program* needs it only once, unless it has reflections or
lamps.

**Two more things if ticked, each in a scene of its own,** so that they don't lie over what is seen: glTF programs show the first scene.

- **The collision shape,** what cars really drive on, coloured by what the car feels there: `... collision`. Its materials are called after the surface (`Tarmac`, `Stone`).
- **The game's simple models for the distance:** `... (distance)`. Most blocks have one, and a car in a race has the one that is shown of all others. A block without one is not in that scene.

Blender 5.2 shows the first scene and leaves the collections of the others unticked. **Blender 4.4 shows all at once:** there one hides them by hand. glTF's own way of hiding something (`KHR_node_visibility`) is known to neither, and nor is its extension for simple models
(`MSFT_lod`): both show the simple model inside of the full one (tried). New simple models, made by the program, come with scenery ([model-import.md](model-import.md) 8).

**Sizes:** of the 123 tracks the largest has 0.9 MB, with everything ticked 1.6 MB (both `sta/extreme/0`). Putting one together and writing it takes 0.2 s at most, with everything 0.4 s. Blender opens it in 0.3 s (the first file after its start in 2 s).

**Skins.** One file has one skin. An extension for all 16 in one (`KHR_materials_variants`) can follow, if somebody misses it.

**In the app:** *Save as 3D model…* where one looks at the thing, on a track under *More options*. The card is at the edge, so that one can turn the view, which decides the light and the reflections. After saving it says what the file has not
(`model_view/save_card.rs`; each view only says what it shows). In the model viewer that includes parts of a file that could not be read.

**By command:** `tmds models export <rom> <what> <file.glb>`, with `what` as the app's `--select` has it (`sta/0x07`, `desert/3/race`, `sta/easy/0`), a track also by its name (`Stadium B1`), or a model's path; `--light program`, `--collision`, `--distance`, `--landscape`,
`--raised`, `--time-of-day`, `--force`. It opens no saves. For programs it is `models.export` ([commands.md](commands.md)), also for a track that they have built (`t4`), under the same rules for files as every other command. It is a query and no job: it takes less time than a picture. Both look at the thing
from the place where the app looks first, so *light as in the game* can differ a little from what somebody has saved in the app.

**On the web** it is the same code: a track saved in Chrome and in Edge with the other program's light has the same shapes, pictures and light as the one of `tmds`, byte for byte; only the note from where it was seen is another one. The site's download grows by 71 KB.

**Only an idea:** a ghost's drive as an animation of its car, or its line as a curve.

## 6. How we know

- **Out and in again** (T2.1), all 1747 models: 1 559 490 corners of triangles have the same place, direction, colour and place on the picture, bit by bit, once the changes above are allowed for. Every
  picture, material and name is the same. (`every_model_out_and_in_again`)
- **Drawn again:** a Stadium bend, the Desert's start and the Rally car, 640 x 480, without haze. Our renderer draws the original, the file with our notes, and the file as every other program understands it: **no pixel
  differs**. Of a whole track (`sta/easy/0`) 96 of 307,200 pixels do, 41 of them clearly, most likely since the game's quarter turns are a hair off and a file can only have real ones. (`files_look_like_the_original`) The third holds from where one looked when saving; from
  elsewhere the light and the reflections stay behind.
- **All blocks, cars and tracks:** 402 blocks, 236 of them raised as well, each with its collision shape and 595 with their simple model, which lie where the block is; the three cars with one skin each in all four looks, their wheels round their axles to 2 cm and on the
  ground; and the 123 tracks, once plain and once with everything, with every object at its place, its note, and start, checkpoints and finish where they are (`crates/tmds-models/tests/game.rs`).
- **The Khronos validator** (2.0.0-dev.3.10) has no error, warning or hint for any of the 1747 models, nor for all tracks, plain and with everything. It is not part of the repository; `write_samples` writes files for it.
- **Blender** 5.2 and 4.4 and **three.js** 0.188 in Chrome, all without a window: names, places, scenes and numbers of triangles are right. Drawn from the same place, the pixels of a block, a car and a whole track differ from ours by 4 to 6 of 255 on average,
  nearly all of them darker, as section 4 says.
- **Godot** 4.8 with `--headless` reads the same files: objects, numbers of triangles, colours at the corners, no light. It draws nothing that way, so how it looks there nobody has seen.
- **In the app**, through its real card: a made-up model in every test run, a block, a car and a track with the game (`model_view/save_card_tests.rs`), and a visitor in Chrome and Edge (`tests/browser/run.py`).
- Made-up models go through the same in every test run, damaged files among them (`crates/tmds-models/tests/made_up.rs`).

**Not tried:** Windows' own viewer, Unreal. The app names only programs that were tried.

## 7. In again (later)

How models come in, ours, those that Blender has saved again, and those from elsewhere: [model-import.md](model-import.md).
