# Cars and skins: models, assembly, shop, physics parameters, ghost cars

Status: spec for M5, written 2026-12-22 from the decompilation and checked on the supported ROM; spec-gate
fixes applied (draw order, rest pose, shadow drawing, ghosts without detail, minors). Implemented in `tmds_core::cars`
(`tmds cars list`, `tmds cars show`); compared with the game's own code, host-built ([oracle.md](../oracle.md), M5).

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the
anchor; line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code. Lua positions are written `[n]` (1-based, as in the
chunk); the game's `LuaRef` helpers take 0-based indices.

Units: fx32 is 20.12 fixed point and "raw" is the s32. **u** is the game's length unit. The HUD shows u/s × 3.6 as
km/h (`Speedometer::update`, `src/hud/speedometer.cpp:98`), so the game treats 1 u as 1 m. One physics **step** is
0x44 raw (≈ 0.0166 s) and runs once per frame (`CarPhysics::update`, `src/car/car_physics.cpp:270-291`).

Builds on, and does not repeat: [nsbmd.md](nsbmd.md) (models, texture lookup), [nds-3d.md](nds-3d.md) (lights,
material edits, lamps, shadow volumes), [tracks.md](tracks.md) (start matrix, sine table), [lua-chunk.md](lua-chunk.md),
[strings.md](strings.md), [inventory.md](inventory.md) §5-6 (ghost and save layout).

## 0. Where each piece of information lives

| Information | Source | Section |
|---|---|---|
| Models | `Graphics/Cars/<Car>/...nsbmd` | §1 |
| Which model goes where, matrices, shadow | code | §2 |
| Wheel positions, radii, visual travel | `Scripts/config/vehicles`, `carParams` | §2.3, §5 |
| Shop and skin-select views | code constants, plus geometry inside `lod0` | §3 |
| Skin names, prices, free skins | `Scripts/config/SkinShop`, text keys | §4 |
| Owned skins, chosen skins | save file (`ShopLocks`, `Profile.carSkins`) | §4 |
| Physics numbers | `Scripts/config/vehicles` | §5 |

**Car and environment are the same index**: 0 Stadium, 1 Desert, 2 Rally. The car's folder is the environment's long
name (`raceSetupGetEnvironmentName`, `src/race/race_setup.cpp:113-115`). Names are lower-cased before use
([nsbmd.md](nsbmd.md) §13), so case never matters.

## 1. Files

### 1.1 What exists (ROM)

265 files. Per car (`<s>` = skin 0..15):

| File | Count | Own textures (`TEX0`) | Contents |
|---|---|---|---|
| `<Car>/<s>/lod0` | 48 | yes | high-detail car **with** wheels, plus a display stand (§3.2) |
| `<Car>/<s>/lod0shop` | 48 | no | the same car and wheels without the stand |
| `<Car>/<s>/lod1` | 48 | yes | race body, **no wheels**, with the lamp quads |
| `<Car>/<s>/lod3` | 48 | no | low-detail car with wheels built in, no lamps |
| `<Car>/lwheel` | 3 | yes | one wheel, centred on its axle, left side |
| `<Car>/rwheel` | 3 | no | the same for the right side |
| `<Car>/shadow` | 3 | no | closed volume for the shadow, one material, untextured |
| `Stadium/<s>/{fl,fr,rl,rr}` | 64 | no | "hubs": small body-coloured parts just above each wheel's axle |

There is no `lod2` and no other `lod<n>shop`. Desert and Rally have no hubs.

### 1.2 Who loads what

| Where | Models | Code |
|---|---|---|
| Race, every car | `lod1`, `lod3`, `lwheel`, `rwheel`, `shadow`; Stadium also the four hubs | `PlayerCar::PlayerCar`, `src/overlay2/ov002_player_car.cpp:427-636` |
| Hot seat, change of player | the same names with another skin | `playerCarSetSkin`, `ov002_player_car.cpp:974-1011`; `src/race/hot_seat_race.cpp:210,225` |
| Skin select ("vehicle select") | `lod0` | `VehicleSelectScreen::update` → `CarViewerScreen::loadCarModel`, `src/overlay3/vehicle_select.cpp:316`, `src/overlay3/car_viewer.cpp:116-139` |
| Skin shop | `lod0shop`; before it `lod1` and `lwheel`, only for their textures | `ShopSkinListScreen::loadSkinModel`, `src/overlay3/shop_skin_viewer.cpp:251-277` |
| Download Play | the host sends `lod1`, `lod3`, `lwheel`, `rwheel`, `shadow`, and the hubs in Stadium | `src/network/network_file_transfer.cpp:216-238` |

Ghosts are ordinary race cars (§6).

**Never loaded:** `lod0shop` of skins 0-5 (18 files). The shop's preview is always `item + 6`
(`ShopSkinListScreen::onSelectionChanged`, `shop_skin_viewer.cpp:343-346`) and those six skins are not sold.

The race's body list has four slots: slot 0 is `lod1`, slots 1-3 are all `lod3` (`ov002_player_car.cpp:476-491`). Only
slots 0 and 2 are ever shown (§2.8).

## 2. Assembly in a race

This is the part M6 reuses.

### 2.1 Conventions

- Row vectors: a point is `v · M`. `A · B` applies A first. Rows 0, 1, 2 of the car matrix **M** are left, up and
  forward; row 3 is the position. **+X is the car's left, +Y up, +Z forward.**
- `mul(A, B)` = `MTX_Concat43`/`MTX_Concat33`: each element is the 64-bit sum of products `>> 12` (floor, no
  rounding), and row 3 then adds B's row 3 (`src/vendor/NitroSDK/src/fx/src/fx_mtx43.c:410-489`,
  `fx_mtx33.c:410-474`). `point(v, M)` = `MTX_MultVec43`: the same floor, then adds row 3 (`fx_mtx43.c:504-523`).
- `FX_Mul(a, b)` = `(a·b + 0x800) >> 12`.
- Angles are fx32 radians, 0x6488 = 2π. Sine and cosine come from the SDK table, negative angles folded first:
  [tracks.md](tracks.md) §3.2. The car code's copies are `radiansToSinIdx` (`ov002_player_car.cpp:375-385`) and
  `radToIdx` (`src/overlay2/ov002_ghost_player.cpp:45-55`).
- `RotX(θ)`: row 1 = (0, c, s), row 2 = (0, −s, c). A positive θ rolls a wheel **forward**.
- `RotY(θ)`: row 0 = (c, 0, −s), row 2 = (s, 0, c). A positive θ turns +Z towards +X, i.e. **left**
  (`MTX_RotX43_`, `MTX_RotY43_`, `fx_mtx43.c:221-259`).
- `RotAxis(a, θ)` = `MTX_RotAxis43` (`fx_mtx33.c:275-313`): about a unit axis, same sense as the two above.

### 2.2 Body

The model's origin is the car's origin: no offset, scale 1.0 on every part (`Visual3d::Visual3d`,
`src/graphics/visual3d.cpp:15-23`; no car code changes it).

1. body matrix = M.
2. If `bodyRoll` ≠ 0, the 3×3 part becomes `mul(M, RotAxis(row 2 of M, bodyRoll))`; the position is unchanged
   (`playerCarUpdate`, `ov002_player_car.cpp:739-749`).

So the body leans about the car's forward axis **at the car's origin**, and a positive `bodyRoll` raises the car's **left** side
(`MTX_RotAxis33`, `fx_mtx33.c:275-313`: about +Z, row 0 = left turns towards row 1 = up). This applies to all three cars and to every level
of detail. `bodyRoll` comes from the physics (§5.4) or from a recording that has it. **Hot-seat ghosts and network cars never
lean:** the first are recorded without it (§6), and nothing sets it for the second (its only writers are `applySuspension`
and `GhostPlayer::update`).

### 2.3 Wheels and hubs

Four wheels, in this order everywhere (`CarPhysics::createWheels`, `car_physics.cpp:802-818`; `PlayerCar::PlayerCar`,
`ov002_player_car.cpp:523-541`):

| i | Wheel | Model | Rest position P (car space) | Radius | Stadium hub |
|---|---|---|---|---|---|
| 0 | front left | `lwheel` | `FrontWheel` | `FrontRadius` | `fl` |
| 1 | front right | `rwheel` | `FrontWheel` with x negated | `FrontRadius` | `fr` |
| 2 | rear left | `lwheel` | `RearWheel` | `RearRadius` | `rl` |
| 3 | rear right | `rwheel` | `RearWheel` with x negated | `RearRadius` | `rr` |

The right wheel is a separate model, not a mirrored left one. P is the wheel's **centre**.

For the player's car (`CarPhysics::updateWheels`, `car_physics.cpp:882-989`):

1. **Suspension.** vc = `compression` clamped to [`WheelTravelVisualMin`, `WheelTravelVisualMax`]
   (`CarWheel::getVisualPosition`, `src/car/car_wheel.cpp:128-134`). Centre: C = `point(P + (0, vc, 0), M)`. A larger
   compression moves the wheel **up** into the body.
2. **Hub frame** H: rows 0-2 of M, row 3 = C.
3. **Desert only, lean.** With r = `bodyRoll`: if r > 0 the left wheels (i = 0, 2), if r < 0 the right wheels
   (i = 1, 3): add row 1 of M × `FX_Mul(|r|, 0x1333)` (1.2·|r|) to H's position (`FX_Mul` per component), then H's 3×3 =
   `mul(H, RotAxis(row 2 of M, r))` (`:925-946`). The other two wheels are untouched.
4. **Spin** S = `RotX(rotation)`, **steer** T = `RotY(FX_Mul(steering, 0x800))` (half of `steering`, which is in
   −0xFFF..0x1000).
5. Wheel matrix: front `mul(mul(S, T), H)`; rear `mul(S, H)`.
6. Hub matrix: front `mul(T, H)`; rear `H`. So a hub steers and moves with its wheel but does not spin.

**Spin angle** (`CarWheel::spin`, `car_wheel.cpp:158-180`): each step adds `FX_Div(FX_Mul(forwardSpeed, 0x44), radius)`,
capped to ±0x333 (0.2 rad), modulo 2π. The cap is reached at only about 4 u/s (15 km/h); above that the drawn wheels all
turn at the same rate, slower than the road. (The rear wheels may take a separate gearbox spin, `Gearbox::unk_3C`, but
nothing ever sets it.)

**Steering** follows the pad at `SteerRate` per second (`updateSteeringAndThrottle`, `car_physics.cpp:742-754`). Left
gives +0x7F (`src/core/pad_input.cpp:88-93`), which turns the wheels left.

**When the wheels are drawn.** Only while the car shows level 0 (§2.8); at any other level wheels and hubs are hidden
(`playerCarSetLod`, `ov002_player_car.cpp:844-849`; `playerCarUpdate`, `:792-822`).

**Do not copy `playerCarPlaceWheels`** (`:918-950`). It computes wheel matrices for a car whose physics or recording gave
none this frame, but `playerCarUpdate` copies matrices to the wheel models only in the other branch (`:793-805`), so its
result never reaches a wheel model. It only places the tyre smoke.

### 2.4 Rest pose: a still car

In the game a still car is a physics car that has come to rest on its springs (`setWheelContact`,
`car_physics.cpp:1283-1302`; `applySuspension`, `:606-725`): it sinks a little and each wheel moves up by the same amount.
**The tyres stay on the ground and the body lowers.**

**Closed form (approximate).** The balance on level ground, with no steering:

- g = gravity: 0x29FFF Stadium, 0x257FF Desert, 0x2CFFF Rally, raw magnitudes (`loadCarParams`, `:997-1003`);
  k = `SuspensionForceLinearY`; z_f, z_r = |z| of `FrontWheel`, `RearWheel`; L = z_f + z_r;
- p = g / (2k) is the front plus rear compression on one side;
- **c_f = p · z_r / L, c_r = p · z_f / L** (the spring torques about the origin must cancel);
- the car's nose is up by asin((c_r − c_f) / L), less than 0.4°;
- height of M's origin above the ground: −(c_f · z_r + c_r · z_f) / L − (P.y − radius). This needs P.y − radius to be the same
  for both axles, which **(ROM)** holds for all three cars; otherwise add each axle's own P.y − radius to its c in this formula and
  in the one for the nose (each axle's tyre is c below the ground: `castWheelRay`, `car_physics.cpp:1256-1278`;
  `setWheelContact`, `:1283-1302`);
- `bodyRoll` = 0, `steering` = 0, `rotation` = 0; vc = c clamped as in §2.3.

**Why the game does not quite get there: a dead zone.** While the throttle is 0 and |v|² < 0x19A raw (slower than 0.32 u/s,
collision push included), `steerAndMove` neither moves nor turns the body (`:515-530`). The springs still act on the velocity,
but the suspension damping holds it under the limit, so the body **freezes** where it is, short of the balance or past it.
The mean compression can stay wrong by up to 0.316 · `SuspensionFrictionLinear` / k: ±18 raw Stadium, ±52 Desert, ±40
Rally. The pitch freezes with it. The result therefore depends on where the car was put down.

**Running the steps.** M = the start matrix, origin 0xB8 raw below the surface ([tracks.md](tracks.md) §5.3), velocities 0,
then the game's 16 `CarPhysics::update` steps. The game's own code, host-built and run on a flat floor
([oracle.md](../oracle.md), M5), freezes within 13 steps:

| Raw units | Stadium | Desert | Rally |
|---|---|---|---|
| Closed form, front / rear | 123 / 179 | 344 / 424 | 343 / 366 |
| Steps, front / rear | 99 / 178 | 372 / 464 | 345 / 359 |
| 90 medal ghosts, first frame **(ROM)**, front / rear | 100-124 / 156-182 | 380-386 / 452-456 | 334-348 / 358-370 |
| **Tolerance of the closed form against the ghosts** | ±24 (0.006 u) | ±42 (0.0103 u) | ±10 (0.0025 u) |

All 270 medal ghosts begin with a still car (first two frames in the same place) and are within 0.4° of level **(ROM)**. Their
values are even numbers, because half the compression is recorded.

**Recommended for a car viewer: the closed form**, with M level (ignore the pitch), origin at the height above, and vc from c_f
and c_r. It is off by at most about 0.01 u, which cannot be seen, and needs no simulation. Keep the steps as an oracle test
of the physics. M6 needs neither: it reads the compressions from the recording.

On a track, a car waits at the start matrix, 0.045 u below the start surface, and the game runs the 16 steps at once
(`LocalPlayer::placeAtStart`, `src/overlay2/ov002_local_player.cpp:132-139`), so the player never sees it settle. Ghosts and
network cars have no physics: until they move they stand exactly at the start matrix. A viewer that shows a car at rest on a start
should use the start's rotation with the origin at the start surface plus the height above, not the start matrix.

### 2.5 Shadow

A shadow **volume**, not a decal (`playerCarUpdate`, `ov002_player_car.cpp:755-766`):

- matrix = M (**without** the body lean), then its position moves by a fixed **world** offset: d × 0x11F with d =
  normalise(0x1000, −0x1B32, 0) (`:626-635`), `FX_Mul` rounding, then y −= 0x666. `VEC_Normalize`
  (`src/vendor/NitroSDK/src/fx/src/fx_vec.c:358-384`) gives d = (2077, −3530, 0) raw, so the total is exactly
  **(146, −1885, 0) raw**, about (+0.036, −0.460, 0) u.
  The offset does not turn with the car and does not depend on the time of day or the lights.
- It is drawn by `drawShadowVolume` ([nds-3d.md](nds-3d.md) §11): the shape twice in shadow mode with alpha 14. Lights are
  off and emission is 0, so its colour is black: ground in shadow keeps about 17/32 of its colour (hw blend).
- The shadow pass has polygon ID 2, the ID every car material gets at load ([nds-3d.md](nds-3d.md) §10.2), and the DS does
  not draw a shadow on pixels of the same ID (hw). **So a car's shadow never falls on any car's
  body.** Lamps have other IDs (47 to 49), and it does darken them where they are inside of it ([car-effects.md](car-effects.md) 1).
- Shown at levels 0-2, hidden when the car is hidden or on-board (§2.8, §2.9).

**Drawing it with a stencil buffer.** Stencil bit A marks "a car's opaque pixel is in front", bit B is the shadow mask.

1. Draw all opaque geometry of the whole scene (both layers, §2.7). Write bit A = 1 for car parts and 0 for everything else, so
   that a pixel where a track piece covers a car ends at 0.
2. In translucent order, at the shadow's place (§2.7), clear bit B, then **pass 1**: back faces only, no colour and no depth
   writes, depth test "less"; where the depth test **fails**, set B.
3. **Pass 2**: both faces, depth test "less", no depth writes, only where B = 1 and A = 0. Blend black at alpha 14:
   result = pixel · 17/32. Clear B where it draws, so that overlapping faces darken a pixel once (on the DS the equal
   polygon ID prevents it).
4. Repeat 2-3 for each car.

What each pass sends is read from `drawShadowVolume` (`src/graphics/visual3d_context.cpp:993-1009`); how the DS uses the mask,
the IDs and the depth test is (hw), for L3 to confirm.

**Fog.** The volume keeps its material's fog bit, and it does not write depth, so the DS fogs the **darkened** pixel, at the
depth of the ground (hw). A renderer that has already fogged the ground gets the same picture by blending the **fog colour ×
the ground pixel's fog density** instead of black. Blending black over fogged ground makes distant shadows too dark.

**Without a stencil buffer,** project the volume's outline onto the ground and say so. In an empty scene there is nothing to
receive a shadow: draw a ground plane, or no shadow.

### 2.6 Lamps and other material changes

Material edits at load (colours, light mask, polygon ID, `lights` at alpha 4) are in [nds-3d.md](nds-3d.md) §10.2; lamp
materials in its §11. What cars add:

| Lamp | Material | Where (ROM) | Level |
|---|---|---|---|
| Brake | `blight` | `lod1` of all three | rests at 0 (Desert 10), +3 a frame while braking, −3 otherwise, limits 0..16 (Desert 10..23) |
| Reverse | `rlight` | `lod1` of Desert and Rally | 0..24, ±3 a frame, on while in reverse gear |
| Head | `hlight` | `lod1` of Desert | constant 19 |

(`playerCarSetBrakeLights`, `playerCarSetReverseLights`, `ov002_player_car.cpp:680-712`; limits set at `:571-581`.) The
level is the quad's alpha (0-31); at 0 it is not drawn. "Braking" is the brake key in a forward gear or the accelerator in
reverse (`LocalPlayer::update`, `src/car/local_player_update.cpp:103-104`). **At rest: Stadium and Rally show no lamps,
Desert shows dim brake lamps and its headlamps.** Ghosts never brake: nothing calls these functions for them.

**(ROM)** Stadium's brake quad has a white vertex colour and no normals, so the lamp's red colour has no effect on it: it
shows its texture's own colours. The other lamp quads have normals and are lit with the lamp colour.

**Paint.** The body material `matt` has a code path for a replaceable palette, but it is dead, so `matt` always shows its
texture's own palette. A palette slot is made only if the paint model has a palette named `custom_pl` in its texture data
(`Visual3dContext::loadModelSlot`, `src/graphics/visual3d_context.cpp:577-593`; `Model::getCustomPaletteSize`,
`src/resources/model_resource.cpp:531-542`). **(ROM)** No model has one, so no slot is
ever made. ([nsbmd.md](nsbmd.md) §17 question 2.)

Setting `alpha = 31` on the body and wheels each frame (`ov002_player_car.cpp:750-754`) does nothing: the flag that would
use it is never set for cars. Race cars are always opaque.

### 2.7 Draw order

The race has two layers. `GraphicsManager::drawFrame` (`src/graphics/graphics_manager.cpp:889-1027`) draws all of layer 0, then
all of layer 1, each in the order of its element list, which is kept sorted by `drawOrder`, ascending.

**This is the order of translucent polygons in the picture**, because the game always runs the DS in manual sort mode
([nds-3d.md](nds-3d.md) §6). Opaque polygons are drawn first whatever their place (hw).

| Layer | Order | What |
|---|---|---|
| 0 | 4 | ground plane |
| 0 | 11 | sky |
| 0 | 14 | body of the local player and of the last-recording ghost |
| 0 | 16 | their left wheels, then their shadow |
| 0 | 18 | their right wheels |
| 0 | 19, 20 | their left hubs, right hubs |
| 0 | 21 | the four surroundings, then the bodies of all other cars |
| 0 | 24 | shadows of all other cars |
| 0 | after the list | particles: tyre smoke, network name tags, then the HUD's backing (180, 255; not `drawImmediately`) |
| 1 | 25 | near track pieces (detail level 0) |
| 1 | 30 + n | far pieces (level 1), n = whole cells to the followed car, at most 15. Only a **low** model gets the n; a piece without one shows its full model at 30 |
| 1 | 34 | far pieces of the "no cull" ids that have no low model (their full model) |
| 1 | 50 | up to nine tracked farthest pieces (level 2), only on tracks with more than 14 pieces |

(Cars: `ov002_player_car.cpp:499-503,535,563,590-594`. Sky, ground, surroundings: `src/overlay2/ov002_track_scene.cpp:240,260,399`.
Pieces: `raceTrackUpdateDetail`, `src/overlay2/ov002_race_track.cpp:847-964`; `raceTrackAddFarPiece`, `:969-1005`;
`raceTrackSetDetailLevels`, `:1013-1063`; `trackPieceSetDetailLevel`, `src/overlay2/ov002_track_piece.cpp:615-642`. Particles:
`graphics_manager.cpp:963-972,1023-1026`; `src/graphics/visual_particle.cpp:19-23`.) Wheels and hubs of other cars have the
same numbers but are hidden (§2.8).

**Ties.** The sort is stable. On layer 0 the numbers never change, so ties stay in creation order, as the table lists them.
On layer 1 they do **not**: numbers change as the player drives, and `Layer::sortVisualsStep` (`src/graphics/layer.cpp:95-125`)
makes only half a bubble pass per frame. A piece that went from 25 to 31 and back returns *behind* the others at 25, and for a
few frames the list is not sorted at all. Only the full sort at a race start or restart (`ov002_race_track.cpp:958-960`)
starts from creation order.

**Creation order** is the track's row order, each piece followed by its pillars (`TrackPiece`'s constructor places the
piece, loads its model and then makes the pillars: `trackPieceSetPosition`, `ov002_track_piece.cpp:304-384`). In Rally,
pillars that are rebuilt after loading ([tracks.md](tracks.md) §3.4) move to the end. Pillars keep the number they are made
with: 30 with a low model, else 25.

**A viewer that draws everything in full detail** cannot have the game's order throughout, since the game never draws far
pieces that way. tmds-app (`crates/tmds-app/src/tracks/order.rs`) keeps what the order does, the nearest layer on top: layer 0
as in the table, then the pieces the game would have at 25 for the camera, in creation order, then all others at 30 + n
whether they have a low model or not, ties in creation order, pillars with their piece. 34 and 50 are not used. For free
cameras, which are often more than 15 cells from most of a track, ties among the far pieces go by the distance itself. For one car alone: body, left wheels, shadow, right wheels, hubs.

### 2.8 Level of detail

**It does not depend on distance.** `PlayerCarList::update` (`src/car/player_car_list.cpp:66-99`), every frame:

| Car | Level | Drawn |
|---|---|---|
| Local player; ghost of the last recording (replay) | 0 | `lod1` + four wheels + hubs + shadow |
| the same two with the on-board camera (kind 3) | 4 | nothing |
| Every other car: medal ghosts, hot-seat ghosts, network players | 2 | `lod3` + shadow |

The on-board camera is not only a player's choice: **on a loop the game fades to it by itself** and back afterwards
(`LocalPlayer::update`, `src/car/local_player_update.cpp:142-157`). The level follows the camera with the greatest weight in the
blend (`cameraManagerUpdate`, `src/overlay2/ov002_camera_manager.cpp:187-200`), so the player's car disappears about a third of
a second into the fade, not at its start.

Tyre smoke is made at level 0 only. A viewer may offer `lod0`, `lod1` with wheels, and `lod3`, labelled "skin select",
"your car in a race" and "other cars in a race".

### 2.9 Hiding cars that overlap

For a car other than the followed one, with D² the squared distance to it (`playerCarUpdate`,
`ov002_player_car.cpp:723-738`; `playerManagerUpdateDistances`, `src/overlay2/ov002_player_manager.cpp:223-245`):

- D² < 0x5000 raw (closer than 2.24 u): no shadow;
- D² ≤ 0x19A raw (0.32 u): the car is not drawn;
- player 2 within 0.35 u of player 1, or player 3 within 0.35 u of player 2: the higher number is not drawn (D² < 0x200).

At the start line this hides all three medal ghosts, which stand inside the player's car. M6 should do the same when it
follows one car, or cars will flicker through each other.

### 2.10 Lights

As the "Race" row of [nds-3d.md](nds-3d.md) §10.3. Cars are lit by lights 0 and 1, which are the **same on every track**: light 0
is fixed and light 1 follows the camera. Only the material colours (slot 0) depend on environment and time of day.

## 3. Skin select and skin shop

### 3.1 Camera and turntable

The **camera** circles the car; the car stays at the origin with an identity matrix. Per frame
(`VehicleSelectScreen::updateCarView`, `src/overlay3/vehicle_select.cpp:339-378`; `ShopSkinListScreen::updateSkinView`,
`src/overlay3/shop_skin_viewer.cpp:281-327`), in this order:

1. eye = `point((dist, 0, 0), RotY(angle))`, then eye.y = h + 0x1333;
2. look at (0, look, 0) with up (0, 1, 0) (`mtxLookAt`, as in [tracks.md](tracks.md) §5.5); field of view 55° (0x37000);
3. angle += 41 raw, wrapping at 0x6488: one turn in about 628 frames, 10.5 s;
4. h += `FX_Mul(0x800 − h, 0xF33)`: from 0 it reaches 0x800 in three frames, so the eye settles at y ≈ 1.7.

The angle starts at 0: the camera begins on the car's left and moves towards its back.

| | dist | look |
|---|---|---|
| Skin select, all cars | 0x519A (5.1) | 0x733 (0.45) |
| Shop, Stadium / Desert / Rally (`skinViewCameras`, `shop_skin_viewer.cpp:70-74`) | 0x5000 / 0x6CCD / 0x6000 | 0x1733 / 0x2800 / 0x2000 |

The shop looks well above the car, so the car sits low on the screen. Near and far planes are 0x19A and 0x226000 (0.1 and
550), aspect 4:3 (`Application::setLayers`, `src/core/application.cpp:259-279`; `Camera::Camera`,
`src/race/camera.cpp:26-29`). Changing car or skin fades to white, loads, and fades back; angle and height carry on.

Lights and material colours are the same on both screens: rows "Car viewer" and "Skin shop" of [nds-3d.md](nds-3d.md) §10.3.
Neither attaches a shader, and neither model has lamp materials.

### 3.2 Background

- **Skin select:** clear colour white, opaque (`CarViewerScreen::enter`, `src/overlay3/car_viewer.cpp:55-88`), on the
  **lower** screen (`setMainOnBottom(1)`). The stand is inside `lod0` **(ROM)**: material `white` is a dome about 13 u in
  radius and 6 u high; `podiumshadow` is a floor disc about 2.9 u in radius at y ≈ 0.26 with a soft spot texture at alpha
  26; and below that plane the car is modelled a second time, mirrored, so it shows through the disc as a **reflection**
  (all parts except the `lights` sheen of Desert and Rally). Tyres touch the disc at y ≈ 0.26, not at 0.
- **Shop:** clear colour white with alpha 0, so the 2D background `FrontEnd/Screen/BlankTopBG_1Bit` shows behind the car
  (`ShopSkinListScreen::enter`, `shop_skin_viewer.cpp:184-197`). No floor, shadow or reflection.

A viewer that shows `lod0` "as a car" should offer to hide the stand: skip the shapes of `white` and `podiumshadow`, and the
triangles that lie wholly below the disc. (Do not put `lod0`'s textures on `lod0shop`: the body images have different sizes,
and DS texture coordinates are in texels.)

### 3.3 The textures the shop does not find

`lod0shop` has no textures of its own. The shop loads two models first so that it can borrow theirs by name: the skin's
`lod1` and `lwheel` ([nsbmd.md](nsbmd.md) §13). That covers the body and the wheels. The rest exist only in `lod0`, which the
shop never loads: `glass` and `envmap` (Desert, Rally) and `CarDetails_s` (Stadium). The screen releases every model before
each load (`shop_skin_viewer.cpp:256-257`), so no earlier screen can have left them behind.

From the code, those materials are then drawn **untextured**: format 0, so the pixel is the lit vertex colour.

| Material | With its texture (skin select) | In the shop |
|---|---|---|
| `glass` (Desert, Rally) | the texture is plain black **(ROM)**: black windows | plain lit light-grey surfaces, opaque |
| `lights` (Desert, Rally) | faint sphere-mapped sheen, alpha 4 | a flat veil of the lit colour at alpha 4, barely visible |
| `parts` (Stadium) | suspension, cockpit and driver details | plain lit light-grey surfaces |

The model viewer's "not found" is therefore correct. A car view should draw them untextured in its shop mode, with a note,
and should use `lod0` when the user simply wants to see the skin. This has not been compared with the running game (§8.1).

## 4. Skins

### 4.1 The index

A skin is a number 0..15 per car. The game shows it as "n/16", counting from 1 (`VehicleSelectScreen::onCarLoaded`,
`vehicle_select.cpp:323-332`). The chosen skins are `Profile.carSkins[3]`, 4 bits each in the save; a new profile has skin 2
for Stadium and 0 for the others (`Profile::reset`, `src/io/profile.cpp:70-73`). The skin also picks the horn sound: skin
modulo 8 (`InGameMode::enter`, `src/core/in_game_mode.cpp:253`).

### 4.2 `Scripts/config/SkinShop`

`loadSkinShop` (`src/io/progression.cpp:540-562`) walks global `SkinShop` in `lua_next` order and appends each row:

| Position | Field (`SkinShopEntry`, `src/io/save_tables.h:85-93`) | Rule |
|---|---|---|
| `[1]` | `unk_00` (u8) | `>> 12`; **(ROM)** 1..48 in order; only packed into the menu item's id, no visible effect |
| `[2]` | `price` (s16) | `>> 12`, coppers |
| `[3]` | `car` | `>> 12`, 0..2 |
| `[4]` | `notInShop` (u8) | `>> 12`; 1 = free from the start and not listed |
| `[5]` | `name` | a text key |

The row's position in the walk is its **entry index**. There is no bound check against the 49 slots. The code assumes, and
never checks, that entry index = `skin + car · 16` and that each car's first six rows are the free ones (§1.2's
`item + 6`). **(ROM)** Both hold. A decoder must verify both and reject a table where they do not.

### 4.3 Names

`[5]` is looked up as a text key ([strings.md](strings.md) §3). **(ROM)** All 48 keys exist in all six languages, and **every
text is a placeholder**: the car's name, a word for "skin" and the number ("RallySkin11", "StadionSkin3", "CocheRally7"). In
English the text equals the key. So there are no real skin names. A viewer should show "Skin 11 of 16" and keep the game's
text as a detail.

The car's own name is the text `CarName<car>` (`vehicle_select.cpp:326`): "Stadium", "Desert", "Rally", translated.

### 4.4 Locks

- `ShopLocks.skinLocks[49]`, 1 = locked, bit = entry index, all 1 in a new save (`src/io/shop_locks.cpp:18-58`). In the save
  they are the last 49 bits of the table, after 192 block and 48 track bits. **(ROM)** The 49th has no skin.
- `isSkinLocked(car, skin)` (`progression.cpp:408-417`): 0 with the skins cheat; 0 for a `notInShop` skin **whatever its
  bit says**; else the bit `skin + car · 16`.
- `getSkinShopEntry` sets `owned` = for sale and bit 0 (`:397-404`), so a free skin reports `owned` = 0. Do not use `owned`
  to mean "available"; use `isSkinLocked`.

**What unlocks a skin:** buying it, or the skins cheat for the session. Nothing else: `setSkinLock` has one caller, the
purchase screen. **`Scripts/config/rewardShop` is not read by any code**, so its 70 rows unlock nothing. It looks like the
remains of an unfinished reward system; a viewer should not present it as game behaviour.

### 4.5 What the screens do

| State | Shop list (`addShopItem`, `src/overlay3/shop_lists_base.cpp:105-148`) | Skin select |
|---|---|---|
| Free (`notInShop`) | not listed | selectable |
| Locked, price ≤ coppers | choosing it asks to confirm (screen 0x79) | skipped by the arrows |
| Locked, price > coppers | choosing it says there is not enough money (0x7A) | skipped |
| Bought | still listed with its price; choosing it does nothing (0x98, `FrontEndMenuScreen::chooseItem`, `src/overlay3/front_end_menu_screen.cpp:392-404`) | selectable |

Moving the cursor previews any listed skin, whatever its state. Buying clears the bit and takes the coppers
(`ShopPurchaseConfirmScreen::onItemChosen`, `src/overlay3/shop_purchase_confirm.cpp:160-180`) but does **not** select the
skin. Skin select steps past locked skins and wraps around (`vehicle_select.cpp:243-276`).

Without a save, a viewer can show "free" or "price". With one: "free", "bought" or "locked".

## 5. `Scripts/config/vehicles`

### 5.1 Reading it

`VehicleConfig::loadParams` (`src/car/vehicle_config.cpp:109-241`) reads two globals:

- `carParams`: one table per car, keyed by name (case-insensitive). The race loads only the cars it needs; a tool loads all
  three. **(ROM)** Each has the same 60 keys, exactly the 60 the code reads. All numbers are fx32 except one boolean.
- `surfaceParams`: one table per surface name (§5.5).

Negative constants carry the chunk compiler's one-unit offset ([lua-chunk.md](lua-chunk.md) §5.6). Keep the raw value.

Status: **U** used; **–** read but no code uses it; **off** used only by a switch that is off in the ROM. "/step" values are
applied once per physics step, not per second. All functions are in `src/car/car_physics.cpp` unless noted.

### 5.2 Body, wheels, suspension

| Key | Unit | Status | Meaning (function) |
|---|---|---|---|
| `FrontWheel`, `RearWheel` {x, y, z} | u | U | centre of the **left** wheel (§2.3); also where the suspension pushes (`loadCarParams` `:1030-1033`) |
| `FrontRadius`, `RearRadius` | u | U | wheel radius: ray length and spin (`castWheelRay`, `CarWheel::spin`) |
| `WheelTravelPhys` | u | U | compression is kept within ± half of this (`CarWheel::clampCompression`) |
| `WheelTravelVisualMin`, `...Max` | u | U | limits of the **drawn** compression (§2.3) |
| `ChassisExtentRightFront`, `...RightRear` {x, y, z} | u | U | two corners of the collision body, mirrored for the other two (`updateContacts`, `collideCorner`) |
| `SuspensionForceLinearY`, `...LinearXZ` | 1/s² | U | spring: acceleration per u of compression, per wheel, vertical and horizontal parts (`applySuspension`) |
| `SuspensionFrictionLinear` | 1/s | U | damping of up/down speed, per touching wheel (`applySuspension`) |
| `SuspensionForceRoll`, `...Pitch` | 1/(u²·s²) | U | scale of the springs' turning effect, side to side and front to back (`applySuspension`) |
| `CollisionElasticity` | 0..1 | U | bounce off walls (`collideCorner`); replaced by 205 raw in network races (`vehicle_config.cpp:94-97`) |
| `CentreOfGravityInZ` | rad/s² | U | nose-down pull after 4 frames in the air (`applySuspension` `:656-667`) |
| `BodyRollMultiplier` | internal | U | how strongly the drawn body leans in a turn (§5.4) |
| `BodyRollMax` | rad | U | limit of that lean |

### 5.3 Engine, brakes, steering, grip

| Key | Unit | Status | Meaning (function) |
|---|---|---|---|
| `Gears` | table | U | `[1]` reverse, `[2]`.. forward gears, each {speed in mph, seconds from the previous gear's speed to it **at full pull**} (§5.6). The last gear and reverse take longer: their pull fades from `RpmAutoUpshift` on. At most 6 forward gears fit |
| `RpmMin`, `RpmMax`, `RpmAutoUpshift`, `RpmFullEngineBraking` | rpm | U | lowest rpm; rpm of zero pull; shift point; rpm of full engine braking (`Gearbox::update`, `gearboxGetTorque`, `src/overlay2/ov002_gearbox.cpp:114-239`) |
| `GearUpShiftDelay` | s | U | no pull for this long after shifting up |
| `TorqueEngineBraking` | internal | U | negative pull above `RpmMax` |
| `FallingRpmFriction` | u/s² | U | slowing when off the accelerator, in gear |
| `BrakeFriction` | u/s² | U | slowing at full brake (`getForwardFriction`) |
| `SideFriction` | u/s² | U | grip: the most sideways speed cancelled per second (`applyFrictionAndGravity`) |
| `NormalDrivingFriction` | 1/s | U | drag proportional to speed; **replaced**, not scaled, on a listed surface (`updateSurface` `:1555`) |
| `SteerRate` | 1/s | U | how fast the steering follows the pad |
| `SteerWhenSlow`, `SteerWhenFast` | rad/(u·s) | U | turning strength at low and high speed (`steerAndMove`) |
| `SteerEffectSpeedFraction1`, `...2` | of top speed | U | where the change from slow to fast begins and ends |
| `SteerSpeedMultiplier` | factor | U | applied to that speed fraction when off the accelerator |
| `SteerBrakeFriction` | u/s² | U | slowing caused by steering |
| `SteerBrakeFrictionLow`, `...High` | u/s | U | speeds between which that slowing fades in |
| `SteerBrakeRamp` | /step | U | how fast that slowing follows the steering |
| `AngularFrictionYGround`, `AngularFrictionYAir` | 1/s | U | how fast turning dies out, on the ground and in the air |
| `AngularFrictionXZGround` | 1/s | U | the same for pitch and roll; used in the air too, despite the name |
| `DriftForwardMultiplier`, `DriftEnergyDecay` | factor; /step | U | a slide stores "energy" that pushes the car forward again (`steerAndMove` `:503-514`) |
| `PowerSlideIncrement`, `PowerSlideDecrement` | /step | U | braking while steering reduces grip step by step, by up to 97.5 % (`applyDriveForce` `:326-336`) |
| `SpeedBoostTorque` | factor | U | on a boost pad, engine pull is multiplied by this **and the accelerator counts as fully pressed**, whatever the driver does (`updateSurface` `:1559-1568`; `updateSteeringAndThrottle` `:763-764`) |
| `SpeedTrapTorque` | /step | U | from the first touch of a speed trap on, engine pull is multiplied by this every step, down to 0. **Leaving the trap does not end it** (`onSpeedTrap` stays set): only a boost pad (`updateSurface` `:1574-1576`), a checkpoint (`localPlayerPassCheckpoint`, `ov002_local_player.cpp:243-246` → `clearSpeedTrap`, `src/car/car_wheel.cpp:58-60`) or `CarPhysics::reset` does. Until then the accelerator is the value captured at the first touch, less 0x400 for each step with a body collision (`:1244-1247`); the brake still works above 0.1 u/s (`updateSteeringAndThrottle` `:765-774`) |
| `AirBrakeFactor`, `AirDragFactor` | u/s per step | U | slowing in the air with the brake, and without the accelerator (`applyAirControl`) |
| `AirTurnFactor`, `AirTurnDecay` | rad/s per step; /step | U | turning in the air, and how it fades |
| `UseSpringSteering` | bool | U | selects spring steering; **(ROM)** false in all three |
| `SteerSpring`, `SteerFriction` | 1/s²; 1/s | off | the spring steering's stiffness and damping |
| `AngularFrictionYHandbrake`, `AngularFrictionXZAir`, `HandbrakeFriction`, `SelfRightingTorque` | ? | – | copied into the car, never used: meaning unknown beyond the names |
| `SlipstreamBoost` | ? | – | read, never used |

**Gravity is not in the file.** It is a code constant per car (§2.4).

### 5.4 Body lean

Per step (`applySuspension`, `car_physics.cpp:638-655`), with y the turning rate about the car's up axis and a the
`AngularFriction` in force (ground value × surface factor, or the air value):
`bodyRoll += FX_Mul(FX_Mul(speed, BodyRollMultiplier), −FX_Mul(y, a)) >> 7`; if row 1's y < 0x9C3, × 0xE66; then
× 0xCCD; then clamp to ±`BodyRollMax`. A viewer needs this only to simulate; M6 reads the lean from the recording.

### 5.5 Surfaces

**(ROM)** Only `Grass`, `Gravel` and `Sand` have entries, with five factors each (`SideFriction`, `SteerWhenFast`,
`SteerWhenSlow`, `AngularFrictionYGround`, `NormalDrivingFriction`). The code also knows `Tarmac`, `Rumble`, `Dirt` and
`Wood`; without an entry the car's own numbers apply unchanged. So **dirt drives like tarmac**. The
surface under most wheels decides (`updateSurface`, `car_physics.cpp:1508-1557`).

### 5.6 The friendly subset

The code supports a small, honest set. Every figure is for flat tarmac, no boost, no steering, and
**assumes `NormalDrivingFriction` = 0** (no drag). **(ROM)** It is 0 for all three cars. The decoder must check that and refuse to
give these figures otherwise. They do not hold on grass, gravel or sand, which set a drag of their own:

| Show | Compute | Why it is valid |
|---|---|---|
| **Speed of each gear** | v_n = `FX_Div(mph, 0x23CB)` u/s; × 3.6 for km/h | `loadParams` `:182-192` |
| **Top speed** | v of the last gear | Its ratio is set so that rpm = `RpmMax` there, where the pull is zero (`gearboxSetGears`, `ov002_gearbox.cpp:82-93`). Approached, never quite reached. Downhill can exceed it |
| **Acceleration in gear n** | (v_n − v_(n−1)) / t_n u/s², with v_0 = 0 | `setupGear` (`:64-78`) divided by the ratio in `update` reduces to this. Constant within a gear; in the last gear it falls to 0 between `RpmAutoUpshift` / `RpmMax` of top speed and top speed |
| **Time to a speed** | add t_n for each full gear and `GearUpShiftDelay` per shift; the last part in proportion. In the last gear above `RpmAutoUpshift` / `RpmMax` of top speed (v_a) the pull falls linearly to 0 at top speed v_t, so there add (v_t − v_a) / a · ln((v_t − v_a) / (v_t − v)); v_t itself is never reached: each step's gain is rounded to a whole raw unit (`FX_Mul(.., 0x44)`, `applyDriveForce` `:318-322`), so the car stops gaining just short of it (**(ROM)** within 0.01 u/s). Give no time where the gain is under 4 raw per step (**(ROM)** above 99.9 % of v_t) | `gearboxGetTorque` (`:218-239`). A step simulation agrees within 0.03 s for 0-100 km/h and within 0.25 s up to that limit |
| **Braking** | `BrakeFriction` + `FallingRpmFriction` u/s² | both apply at full brake (`getForwardFriction` `:345-365`) |
| **Coasting** | `FallingRpmFriction` u/s² | |
| **Grip** | `SideFriction` u/s², times the surface's factor | at 2 u/s and above; below that, grip is practically unlimited |

Notes for the viewer:
- **The HUD reads 0.7 % lower** than these speeds: a step advances 0x44/0x1000 s but the display runs at 59.83 frames per
  second, and the HUD measures real movement (`Player::update`, `src/overlay2/ov002_player.cpp:156-169`). Multiply by 0.9932 to
  match the HUD.
- Acceleration is not limited by grip anywhere in the code, so the two figures are independent.
- **Do not combine the figures into star ratings or a "handling" score.** Steering depends on nine keys, speed and
  sliding, and the code gives no single number for it.
- **(ROM)** Top speeds span about 250 to 610 km/h. Grip and top speed rank the cars in the same order: Rally, Desert,
  Stadium. Rally has the strongest first gear. Stadium's last gear is far taller than its others and accelerates harder than any
  of them.

### 5.7 `Scripts/config/caraudio`

Engine sound only (`carAudioLoadParams`, `src/overlay2/ov002_car_audio.cpp:208-312`): global `AudioParams`, one table per car with
`MaxRPM`, `ReverseGear` and three rpm ranges (`Idle`, `RevLow`, `RevMed`: volume plus start, sustain, decay and release
rpm, scaled so that 1024 = `MaxRPM`), either per gear in `Gears` or once for all gears. **(ROM)** Stadium has one set,
Desert two gears, Rally three. Nothing here affects driving or drawing.

## 6. Ghost cars

A recording has no skin ([inventory.md](inventory.md) §5), so the game chooses one per race.

| Ghost | Player number | Skin | Model |
|---|---|---|---|
| Bronze, silver, gold medal | 1, 2, 3 | random (below) | level 2: `lod3`, wheels built in and not turning |
| Hot seat | 1, 2, 3 | that player's skin (below) | the same, and no lean |
| Replay of the last race | the last | the player's own skin | level 0: `lod1` with turning wheels, as the player's car |

(`raceSetupSetRace`, `src/race/race_setup.cpp:148-224`; `raceSetupNextShuffledTrack`, `:228-290`; medal names `:134-138`.)

- **Random skins:** three different numbers from 0..12, none equal to the player's skin (`random % 13`, `:194-210`). So medal
  ghosts can wear skins the player has not bought, and **never skins 13-15**.
- **Hot-seat skins:** there are only four, the profile's own and three random ones. Player j (from 0) and their ghost use number
  j mod 4 (`src/race/hot_seat_race.cpp:208,225`), so **players 5-8 repeat the skins of players 1-4**.
- **Not transparent.** No alpha, tint or outline: medal ghosts are opaque and have shadows. They are told apart by skin alone.
- **Lean** applies to `lod3` too, for medal ghosts (§2.2). Suspension and steering are not visible at level 2.
- Which ghosts appear is the player's choice before the race (`GhostSelectScreen::leave`,
  `src/menus/ghost_select_screen.cpp:69-92`); the rest are hidden. Ghosts wait at the start matrix until the countdown ends.

**Wheels of a level-0 ghost** (`GhostPlayer::update`, `src/overlay2/ov002_ghost_player.cpp:116-189`), with R the recorded
matrix, b_i the recorded compression byte and s the recorded steering:

- centre C_i = `point(P_i + (0, 2·b_i, 0), R)`; H_i = rows of R with position C_i;
- S = `RotX(w)`, T = `RotY(FX_Mul(s, 0x800))`; front wheel `mul(mul(S, T), H)`, rear `mul(S, H)`, front hub `mul(T, H)`,
  rear hub H, as in §2.3;
- b_i is unsigned and was capped at 0xFF when written (`CarRecording::writeFrame`, `src/race/car_recording.cpp:186-193`), so a
  replay shows **at most 510 raw** (0.125 u) of compression, less than the live car's `WheelTravelVisualMax` in all three cars.
  **(ROM)** 268 of the 270 medal ghosts reach the cap;
- so 0xFF means "510 raw or more", not a compression of 510; the other bytes are exact to 1 raw;
- the bytes are the wheels' own only for compressions ≥ 0: the writer does not mask a negative one, and its sign bits spill into
  the bytes of all higher wheels (`writeFrame`, `:186-193`; `ghosts.md` §2.3). The ROM's cars never have one, because the
  *drawn* compression is recorded and `WheelTravelVisualMin` is positive in all three **(ROM)**;
- **no Desert lean on the wheels** (step 3 of §2.3 is missing here, while the body still leans);
- w is not recorded: it goes **down** 0x800 in every frame that moved the car, whatever the speed, and wraps by adding 0x6488
  (`CarRecording::readFrame`, `src/race/car_recording.cpp:385-390`). The wheels really do turn backwards at a fixed rate.

**Recordings without detail.** Hot-seat recordings are made with `recordDetail` = 0 (`hot_seat_race.cpp:133,213`): steering, lean
and compressions are never written and read back as 0. The game shows such ghosts only at level 2, where nothing is missing. A
"detailed" mode must not use the zeros as they are: a compression of 0 puts the wheels 0.02-0.11 u too low, in the ground. Use
lean 0, steering 0 and the rest compressions of §2.4. A recording is without detail when no frame has any of the flags 0x04,
0x40, 0x80. **(ROM)** Every medal ghost has all three.

**For M6.** The faithful default is level 2, opaque, with a fixed choice of three different skins, since the game's random
choice cannot be reproduced. An optional "detailed" mode can use the level-0 rules above; it looks better, and the game uses
it for replays. In that mode, turn the wheels by distance / radius and say that this differs from the game.

## 7. Census (ROM)

| | Stadium | Desert | Rally |
|---|---|---|---|
| Files | 131 | 67 | 67 |
| Skins (free / sold) | 16 (6 / 10) | 16 (6 / 10) | 16 (6 / 10) |
| Triangles `lod0` (with stand and reflection) | 4760 | 3026 | 3070 |
| Triangles `lod0shop` | 2147 | 1328 | 1353 |
| Triangles `lod1` (without wheels) | 917 | 532 | 523 |
| Triangles `lod3` | 446 | 112 | 98 |
| Triangles per wheel / shadow volume | 36 / 116 | 36 / 100 | 36 / 108 |
| Triangles, hubs (`fl`, `fr`, `rl`, `rr`) | 8, 8, 15, 15 | – | – |
| Forward gears | 5 | 3 | 2 |

Triangles count a quad as two. A level-0 race car is `lod1` + 4 wheels + hubs: 1107, 676 and 667.

- **Skins differ only in the body texture.** For each car and model kind, all 16 skins have identical display lists,
  materials and structure code; only the name of the `matt` texture, and in `lod0` and `lod1` its image and palette, differ.
  All 48 body images are different, in both sizes (512 × 512 in `lod0`, 256 × 256 in `lod1`). A viewer can load the
  geometry once per car.
- No file is missing and no two files are identical.
- Desert's body textures are numbered oddly: skin 0 uses `body_11` and skin 11 uses `body`. **Never derive the texture from
  the skin number;** read it from the model.
- Prices: 500 to 5000 coppers, the same ten prices in the same order for each car, 12 250 for a full set.
- Names: 48 of 48 are placeholders, in all six languages; none is missing.
- `rewardShop`: 70 rows, no reader. `Graphics/EnvMaps` (4 models): no code names them.

**Checks for Phase B** ([verification.md](../verification.md)). Corpus: every statement above, plus the entry-index rule (§4.2),
the 60 keys (§5.1) and `NormalDrivingFriction` = 0 (§5.6). Against the game's code: `CarWheel::spin`, `clampCompression` and `getVisualPosition`,
`updateWheels` with a stand-in car, `GhostPlayer::update`'s matrices, `gearboxSetGears`, `gearboxGetTorque` and
`getTopSpeed`, and `isSkinLocked`. Visual, in melonDS: skin select, shop, start line, each car.

## 8. Open questions

1. **Shop windows.** §3.3 follows from the code but has not been seen in the running game. Compare a Desert skin in the shop
   and in skin select. *Default: untextured, marked "as in the shop".*
2. **Shadow without a ground.** The game always has one. *Default: a neutral ground plane at tyre height that can be switched
   off, and the shadow with it.*
3. **Which model by default?** `lod0` is the prettiest but includes the stand; `lod1` with wheels is what one drives. *Default:
   `lod1` assembled, with "skin select" (`lod0` as it is), "shop" and "other cars" as alternatives.*
4. **Race lights in a car view** need an environment and a time of day. *Default: the car viewer's lights for all four
   choices, with a race preset at the car's own environment and "day".*
5. **`SkinShop` `[1]`** has no visible effect; its purpose is unknown. *Default: show it only in the raw table.*
6. **Four unused physics keys and `SlipstreamBoost`** (§5.3). *Default: list them as "not used by the game".*
