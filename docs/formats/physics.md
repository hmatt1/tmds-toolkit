# Driving physics: one race step, exactly

Status: spec for M10 (`tmds-sim`), written 2026-12-22 from the decompilation, reviewed and corrected the same day. What the
comparison with the game's own code has confirmed is in [oracle.md](../oracle.md), "M10". The collision world is in
[collision.md](collision.md).

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the anchor;
line numbers are as of 2026-12-22. Everything is read from the code unless marked: **(ROM)** observed on the supported ROM,
**(measured)** worked out from the ROM's tracks and medal ghosts ([collision.md](collision.md) §8), **(inferred)** concluded from
such facts.

Builds on, and does not repeat: [cars.md](cars.md) (parameters §5, matrices §2, resting on the springs §2.4),
[tracks.md](tracks.md) (placement, start §5.3, laps §5.6), [track-pieces.md](track-pieces.md) (triggers §5.3),
[ghosts.md](ghosts.md) (recording §2, triggers §5.2 and §6).

## 0. What to know first

1. The simulation is **one whole race update** (`updateRace` and the few lines around it), without drawing and sound. The car's
   own step is one part of it.
2. **There is one step length, 0x44 raw (0.0166 s), and no randomness** in the step. The same start and the same buttons give the
   same drive.
3. **Ground controls act one update late, air controls at once** (§5.3).
4. Wheels and body corners are rays. Their result depends on the way driven so far ([collision.md](collision.md) §0).
5. All arithmetic is fixed point with a rounding rule per operation. Two formulas that are equal on paper are not equal here. Keep
   the order of operations exactly as written.
6. Cars, ghosts and network players never touch each other, in any mode (§10).

## 1. Units and names

fx32 is 20.12 fixed point: 1.0 = 0x1000 = 4096 raw. Hexadecimal constants are raw.

| Quantity | Unit |
|---|---|
| Position, length, compression | u (1 u = 1 m) |
| Velocity | u/s |
| Acceleration, friction limit | u/s² |
| Turning rate | rad/s |
| Angle | rad, 0x6488 = 2π |
| Time | s |
| Engine speed | rpm |

The car's matrix M has rows **left, up, forward, position** ([cars.md](cars.md) §2.1). Vectors are rows: a point is `v · M`.
Wheels are numbered front left, front right, rear left, rear right.

## 2. Arithmetic

`tmds_core::tracks::fx` has these already, except `inv64`, `mul64` and `dot`, which `tmds-sim` adds. Its `div` answers `None` for
a zero divisor; in this document that means 0 (§2.4).

### 2.1 Numbers

| Here | Meaning | Game |
|---|---|---|
| `mul(a, b)` | (a·b + 0x800) >> 12, product in 64 bits, result cut to 32 | `FX_Mul`, `FX_MulInline`, `FX_MUL` |
| `div(a, b)` | q = (a << 32) / b cut toward 0; (q + 0x80000) >> 20 | `FX_Div` |
| `div0(a, b)` | 0 if b = 0, else `div(a, b)` | the code's own guard |
| `inv(b)` | `div(1.0, b)` | `FX_Inv` |
| `inv64(b)` | (0x1000 << 32) / b cut toward 0, not rounded | `FX_InvFx64c` |
| `mul64(v, i)` | (i·v + 2^31) >> 32 | `FX_Mul32x64c` |

`>>` is always the arithmetic shift, so it rounds down. `mul` rounds a half **up** also for negative numbers: `mul(-0x800, 1)` is
0, `mul(0x800, 1)` is 1.

### 2.2 Vectors and matrices

| Here | Meaning | Rounding |
|---|---|---|
| `v ∘ k` | `mul` on each component | rounds |
| `dot(a, b)` | 64-bit sum of products | + 0x800, >> 12 |
| `cross(a, b)` | per component | + 0x800, >> 12 |
| `mag(v)` | (⌊√(4·Σv²)⌋ + 1) >> 1 | rounds |
| `norm(v)` | with S = Σv²: t = ⌊2^56 / S⌋ · ⌊√(4·S)⌋; each component (t·v + 2^44) >> 45. **(0, 0, 1.0) for the zero vector** | rounds; `VEC_Normalize` |
| `rotate(v, M)`, `point(v, M)` | v · M without, with the position | **cuts** (>> 12 without 0x800) |
| `A · B` | matrix product (3 × 3 part) | **cuts** |
| `rotAxis(a, θ)` | turn about axis a | cuts; `MTX_RotAxis43` |
| `inverse(M)` | `MTX_Inverse43` | mixed: its determinants round, the rest cuts |

A vector scaled twice is rounded twice: `v ∘ a ∘ b` is not `v ∘ mul(a, b)`. The text writes out which one the game does.

### 2.3 Sine and cosine

An angle θ becomes a table index with the folded rule of [tracks.md](tracks.md) §3.2 (`sin_cos_folded`). The table is the ROM's,
4096 entries; the generated one is identical ([oracle.md](../oracle.md)). Nothing interpolates.

### 2.4 The divider and the square root

The DS computes both in hardware ([oracle.md](../oracle.md), "FX functions"). Three rules a normal division does not give:

- x / 0: the 64-bit quotient is −1 for x ≥ 0 and +1 for x < 0. After `div`'s rounding that is 0.
- The most negative number over −1 is itself.
- The square root is rounded down.

Where the step can divide by zero: only `inverse` guards itself (a determinant of 0 leaves its output unwritten), the code guards
the rest with `div0`, and flat grids do it unguarded ([collision.md](collision.md) §2.3).

### 2.5 Wrapping

The console's 32-bit sums, differences and cut results wrap, silently. Use wrapping operations everywhere: they cost nothing, and
a panic or a saturation would be a difference. **Nothing in the step saturates**, except where a clamp is written out.

By reading, with the ROM's cars and positions within the world's edges:

| Where | Can it wrap? |
|---|---|
| Near-piece cells, 8 bits ([collision.md](collision.md) §3.3) | **Yes, in ordinary driving** (row −1) |
| Loop gravity: a product of two fx32 in **32 bits** (§7.4) | No, but close: up to 61 % of the range in Rally |
| `rpm << 10` (§7.2) | No: it takes about 520 000 rpm |
| Angle index, r · 0xFFFF | No: up to 79 % of the range |
| `front`/`rearWheelAngle`, which nothing reads | After about half an hour of driving |
| Step counters, race clock | After about 31 million updates |
| Triangle test, normalising | No |

Other parameters (R9.6, "try it") can reach any of them.

### 2.6 Floating point

`double` occurs in three places, always as (integer + 0.5) cut toward 0, and never changes a non-negative number:

- the pad's values (§5.2), where it shifts "right" by one raw unit;
- the clock's step (§8.3): no effect;
- the number of corner hits (§7.8): no effect.

So the simulation needs no floating point.

### 2.7 Where a plain reading misleads

- `frameTime` is `inv(59.83)` = 0x44, set at start-up (`src/core/startup_globals.cpp:50`), and equals the 0x44 written in the
  physics. `framesPerSecond` is 60 and used only for two angles that nothing reads.
- The step integrates 0x44 raw = 0.016602 s, but there are 59.83 steps per second, so the car's world runs 0.7 % slow
  ([ghosts.md](ghosts.md) §2.5).
- The byte that would run a gearbox timer (`data_ov002_0212e594`) is never set (`src/overlay2/ov002_gearbox.cpp:27-30`).
- Parameters named "handbrake", "slipstream", "self righting" and `AngularFrictionXZAir` do nothing ([cars.md](cars.md) §5.3).
- Some comments in the decompilation are wrong about a value or a purpose. The formulas here are from the code.

## 3. One race update

`Application::runFrames` (`src/core/application.cpp:184-234`) runs 0 to 3 updates per picture. **Each update is the same whatever
their number**, with one exception: the pad is read before each one, and in a single race only the run-out after the finish (§8.3)
looks at how many frames have passed. The simulation has no notion of a picture; every update is one frame.

Between updates nothing changes the state, except the pad. Sound, drawing and the camera read it only.

| # | Stage | Code | Purpose in one sentence |
|---|---|---|---|
| W1 | `restartKeys` | `updateRace`, `src/race/update_race.cpp:118-159` | Puts the car back when respawn or restart was pressed |
| W2 | `padInputUpdate` | `src/core/pad_input.cpp:77` | Turns the held buttons into accelerator, brake and steering |
| W3 | `stepRecording` | `src/race/recording_manager.cpp:93-98` | Writes down where the car was before this step |
| W4 | `updateCars` | `src/car/vehicle_config.cpp:280-286` → `CarPhysics::update` | Moves the car: §7 |
| W5 | `playerManagerUpdateAll` | `LocalPlayer::update`, `src/car/local_player_update.cpp:90-159`; `Player::update`, `src/overlay2/ov002_player.cpp:156-169` | Hands the buttons to the car for the **next** step; shows the car at its new place and measures its speed |
| W6 | `raceTrackUpdate` | `src/overlay2/ov002_race_track.cpp:745-818` | Decides which pieces can be touched in the next step |
| W7 | `triggerListUpdate` | `src/overlay2/ov002_trigger_list.cpp:392-448` | Checks checkpoints and the finish line |
| W8 | `raceHudUpdate` | `src/overlay2/ov002_race_hud.cpp:803-820` | Lets the race clock tick |
| W9 | `updateCountdown` | `src/race/race_state.cpp:414-473` | Starts the race when the countdown reaches zero |
| W10 | `finish` | the race state's `update`, e.g. `src/race/quick_race.cpp`, `src/overlay2/ov002_race_mode_race.cpp` | Notes the finish time and lets the car roll out |

W1 to W8 are `updateRace`, W9 and W10 follow in the race state's `update` (races, quick races, platform). A puzzle's test drive
runs W9 and W10 **before** W1 (`src/race/puzzle_test_drive.cpp:97-142`). That gives the same car, clock and recording, because
nothing between W8 of one update and W1 of the next depends on it; only the end comes one update later (§8.4).

The camera, sky, particles and car models come between W7 and W8 and feed nothing back into the state. The only thing the pad does
there is change the camera.

### 3.1 W5 in detail

1. `applyControls` (§5.2): the pad's values of **this** update go into the car, to be used by W4 of the next.
2. The shown matrix = the car's matrix.
3. Sound, rumble and loop camera (not simulated; §4.5 lists what they read).
4. `Player::update`: `displacement` = shown position − position at the last update; `velocity` (shown) = displacement ∘ 0x3BD38,
   `speed` = `mag`. It is this velocity, not the physics one, that W6, W7 and the speedometer use.

## 4. State

"Start" is the value after a reset (§9.1). **S** marks what must be saved to go on exactly. The rest is recomputed before it is
read, or read by nothing.

### 4.1 The car's motion

| Name | Unit | Start | S | Written in | Game field |
|---|---|---|---|---|---|
| M: left, up, forward, position | u | start matrix | S | C5, C11 | `matrix` |
| Previous matrix | | = M | | C12 | `prevMatrix`; equals M at the start of every step |
| Velocity v | u/s | 0 | S | C3-C9 | `velocityX..Z` |
| Turning rate ω (world axes) | rad/s | 0 | S | C5-C9 | `angularVelocityX..Z` |
| Push p from corner hits | u/s | 0 | S | C4, C5, C7 | `collisionPushX..Z` |
| Speed \|v\| after the move | u/s | 0 | S | C5 | `speedMagnitude` |
| Forward and side speed | u/s | 0 | | C2 | `forwardSpeed`, `sideSpeed` |
| Speed as part of top speed | 1 | 0 | | C3 | `speedFraction` |
| Row to repair next, 0..3 | | 0 | S | C11 | `fixRowIndex`. **Hidden** |

### 4.2 Wheels and ground

| Name | Unit | Start | S | Written in | Game field |
|---|---|---|---|---|---|
| Any wheel touches | | **1** | S | C7 | `onGround` (`setMatrix` sets it, `car_physics.cpp:827`) |
| Per wheel: touches | | 0 | S | C7 | `touching` |
| Per wheel: ground normal | 1 | 0 | S | C7 | `contactNormal`; kept when the ray hits nothing |
| Per wheel: compression | u | 0 | S | C7, C8 | `compression`. The step does not read the old one, but W3 records it, one step late |
| Per wheel: surface number | | 0 | S | C12 | `surface`; used in the **next** step |
| Ground direction | 1 | (0, 1.0, 0) | S | C4 | `groundNormalX..Z`; kept in the air |
| Steps on the ground / in the air | steps | 0 | S | C4 | `framesOnGround`, `framesInAir` |
| Upside down; floor under the roof | ; u | 0 | S | C7 | `upsideDown`, `upsideDownFloorY` |
| Resting on the roof | | 0 | S | C5 | `restingUpsideDown`; read at the start of the next C5 |
| On loop, on half loop, on boost | | 0 | | C1 | `onLoopDeLoop`, `onHalfLoop`, `onSpeedBoost` |
| Steps on a half loop | steps | 0 | S | C1 | `halfLoopFrames` |
| Numbers in force on the surface | | the car's | | C1 | `surfaceParams` |

### 4.3 Driver and engine

| Name | Unit | Start | S | Written in | Game field |
|---|---|---|---|---|---|
| Accelerator, brake, wanted steering | 1 | 0 | S | W5 | `throttle`, `brake`, `steerInput`. **One update old** |
| Steering | 1 | 0 | S | C2 | `steering`, −0xFFF..0x1000, positive = left |
| Slowed steering | 1 | 0 | S | C5 | `rampedSteering` |
| Drive | 1 | see below | S | C2 | `drive` |
| Lost grip | 1 | 0 | S | C3 | `powerSlide`, 0..0xF9A |
| Slide energy | u | 0 | S | C5 | `driftEnergy` |
| Body lean | rad | 0 | S | C9 | `bodyRoll`; a running value, recorded by W3 |
| Pull factor | 1 | 1.0 | S | C1, C2 | `torqueScale` |
| On a speed trap; drive kept there | | 0 | S | C1, C7, W7 | `onSpeedTrap`, `speedTrapDrive` |
| Gear | | 1 | S | C2 | `Gearbox::gear`, −1 or 1.. |
| Shift pause left | s | 0 | S | C2 | `shiftDelay` |
| Time towards changing direction | s | 0 | S | C2 | `reverseHoldTime`; **not cleared when the brake is let go** |
| rpm, pull, gearbox brake, coasting friction | | 0 | | C2 | `rpm`, `driveForce`, `brake`, `engineBrakeFriction` |
| Air turning: active, left, right, step | rad/s | 0 | S | C6 | `airControlStarted`, `airTurnLeft`, `airTurnRight`, `airTurnStep` |
| Velocity when air control began | u/s | – | S | C6 | `airStartVelocity` |
| Steering spring speed | 1/s | 0 | S | C2 | `steeringSpeed`; never moves with the ROM's cars |

`drive` is not cleared by a reset, but the first C2 after one writes it before C1 can read it. Save it for any other moment. In
the same way left, right and start velocity of the air turning keep their old values over a reset; C6 sets all three before it
reads them.

### 4.4 World and race

| Name | Start | S | Written in |
|---|---|---|---|
| Collision world | start or checkpoint piece only | S | W1, W6: [collision.md](collision.md) §7 |
| Shown matrix (position for W5, the record for W3) | start matrix | S | W1, W5 |
| Started; finish time | 0 | S | W1, W9, W10 |
| Race clock; counting down; running | 0x3000, yes, yes | S | W1, W8, W9, W7 at the finish |
| Checkpoints passed; laps left; first crossing skipped; finished | 0; laps; yes; no | S | W1, W7 |
| Per trigger: side of the plane, inside, armed | §9.1 | S | W1, W7 |
| Respawn position, direction, piece; last checkpoint piece | the start's | S | W1, W7 |
| Respawn count | 0 | S | W1. For the display and platform medals |
| Frames left of the run-out; restart allowed | 100; yes | S | W10 |
| The pad's buttons in the last update | – | S | for "pressed" (§5.1) |
| The recorder: packed matrix, last written values, record count, bytes | empty | S, or see below | W3 |

**The recorder** (`CarRecording::writeFrame`, `src/race/car_recording.cpp:145-285`) runs before the car's step, so it writes the
lean, steering and drawn compressions of the **previous** step (`src/overlay2/ov002_player_car.cpp:959-966`), beside the shown
matrix. It has state of its own: what it wrote last decides what the next record holds. That state belongs to a saved one too,
unless ghosts are written afterwards from the values W3 saw. `tmds-sim` does the latter: every step reports them, and
`tmds_core::ghosts::RecordWriter` makes the file.

### 4.5 For display and sound

These follow from the step and influence nothing in it. Keep them for the effects of R2, and save them if those are to continue
exactly.

| What | Rule |
|---|---|
| Body lean | C9; **recorded**, so it is state (§4.3) |
| Wheel angles, wheel places | C12; [cars.md](cars.md) §2.3 |
| Drawn compression | compression clamped to the visual travel; recorded |
| Shown rpm | moves towards the engine's by `mul(difference, 0x4CD)` when falling, `0x19A` when rising (`local_player_update.cpp:99-102`) |
| Skid | \|side speed\| above about 1.4 u/s (> 0x1666 or < −0x1665) with a wheel on the ground (`:113`) |
| Crash sound | a corner hit in this step, at most one per 0x800 of time (`:127-136`) |
| Edge sound | the car was stopped by the world's edge at more than 2 u/s (`:121-126`) |
| Boost sound, widening view | the step in which the pull factor changes to the boost value (`car_physics.cpp:1559-1566`) |
| Loop camera | from the first step on a loop surface until 0x333 after the last (`local_player_update.cpp:142-157`) |

The sound's own random numbers (`application->random`, `:133`) choose between crash sounds. They do not reach the car. The car's
own generator is seeded and never used.

### 4.6 Never read

`landed`, `allWheelsOnGround`, `wheelOnGround`, `time`, `frameCount`, `timeSincePlaced`, `settleTime`, `settleMove`,
`lastUprightTime`, `rawCompression`, `airStartForward`, `frontWheelAngle`, `rearWheelAngle`, `Gearbox::rearRadius` and the unnamed
fields are written, but nothing that matters reads them. An oracle can compare them as extra witnesses.

**Uninitialised memory:** the constructor leaves several fields unset, and `LocalPlayer::load` runs 30 steps on them
(`src/overlay2/ov002_local_player.cpp:108-119`). A reset always follows before the race and sets every field that is read, so
nothing of it survives. Start the simulation at a reset, not at the load.

## 5. Input

### 5.1 Buttons

The simulation's input is **the set of held buttons in every update**. Of the pad it reads:

| Button | Bit | On the ground | In the air (§7.6) |
|---|---|---|---|
| A | 0x001 | accelerate | without it the car is slowed |
| B | 0x002 | brake, reverse | slows |
| Left, Right | 0x020, 0x010 | steer | turn |
| Down | 0x080 | – | slows, like B |
| X | 0x400 | respawn | respawn |
| Y | 0x800 | restart | restart |
| R | 0x100 | horn | horn |

(`padInputSetKeys(0, 0)`, `src/core/pad_input.cpp`; `RaceTrack`'s constructor, `ov002_race_track.cpp:449-451`.) Up, L and the
touch screen do nothing in a race. START pauses, unless R is held; SELECT changes the camera.

**Steering is left, none or right.** There is nothing between, on any control.

**Pressed** means held now and not in the last update. X, Y, R and START use it. **The horn** sounds in the update in which R is pressed, and
only while a restart is allowed (`canRestart()`, `src/race/update_race.cpp:120-157`): in the countdown and the race, not in the run-out.

**Opposite directions.** `PadTouchInput::update` (`src/core/pad_touch_input.cpp`) cleans the buttons first: the direction held
longer wins, and two pressed at the same moment cancel. So the race never sees Left and Right together. Up and Down get the same
rule (`:84-92`), so **Up can cancel Down**, which slows the car in the air; Up does nothing else. A tool should apply this rule to
raw input, or refuse both at once. A closed lid counts as no buttons. The class can also hold buttons back until they are released
(`ignoreUntilReleased`, `:102-112`), but nothing in the decompiled source calls that.

### 5.2 From the pad to the car

W2: accelerator 255 or 0, brake 255 or 0, steering +127 (left, checked first), −127 (right) or 0.

`applyControls` (`ov002_local_player.cpp:185-215`) in W5:

- accelerator and brake: 1.0 or 0;
- steering: +1.0 for left, 0, and `div(-0x7EFFF, 0x7F000)` = −1.0 for right (the 0.5 of §2.6, lost again in the rounding);
- **if the race has not started, or the finish time is set: accelerator and brake are 0.** Steering still works.

The gearbox is always automatic (`InGameMode::enter` sets it). The code for changing gears by hand is unreachable.

### 5.3 When a button acts

| Button held in update n | Acts in |
|---|---|
| A, B, Left, Right on the ground | the car's step of update **n + 1** |
| A, B, Left, Right, Down in the air | the car's step of update **n** |
| X, Y | update n, before everything else |

In the air both ways are at work: steering and accelerator still arrive late through §5.2 (for example for the slide of §7.5),
while §7.6 reads the pad directly.

- The race starts at the end of countdown update 181. The first step with the accelerator is that of update 183, so records 0 and
  1 of any recording show the same place. **(ROM)** They do in all 270 medal ghosts.
- **During the countdown the wheels turn** and the slowed steering follows, so the buttons of the countdown matter.
- After the finish the accelerator still works for one more step.

### 5.4 What a recording must hold

To repeat a drive exactly:

1. **The buttons of every update from the reset on**, the 181 of the countdown included; and the buttons held in the update before
   the reset (for "pressed"). One entry per update, not per picture.
2. The **16 settling steps** of a reset read the pad too, if the car hangs in the air for more than 8 of them (§9.1). They use the
   buttons of the update that resets.
3. **Track** (all pieces in order) and **car**.
4. **The balloon variant 0..2**, which names the collision mesh as well as the model. Campaign and platform races draw it when the race is loaded
   (`random() % 3`, `trackSceneLoadConfig`, `src/overlay2/ov002_track_scene.cpp:501-503`), but **it is not random: it depends only on how
   long the DS has been on.** Variant 1 for the first 178 seconds, then 2, then 0, for 210 seconds each, then 1 again (measured,
   [emulator-trace.md](../studio/emulator-trace.md)). Quick races always have 0. **(ROM)** In Rally the
   variant 1, `balloonF`, has another collision shape than the other two (vertices up to 9.3 u apart). It is on 8 tracks:
   `ral/easy/3`, `ral/medium/0`, `2` and `3`, `ral/hard/2` and `4`, `ral/extreme/2`, `ral/bonus/1`. Stadium's zeppelins collide
   alike in all three.
   **A new drive uses 0:** it is what quick races have, it collides like 2, so in two of three cases like the game, and what the viewer shows. In the
   first three minutes the game would have 1; of 12 782 simulated landings on the one balloon that hangs under a usual line, 3 went
   differently. The variant is in every ghost file, so none of them is ever checked with the wrong one.
5. **What an earlier attempt left:** the `current` piece, any piece enabled without a slot, and so the shape list
   ([collision.md](collision.md) §7). After a full restart everything else is new. In `tmds-sim` this and point 1's buttons before
   the reset are the whole `RunStart`. The race also keeps its old last checkpoint piece, but does not read it before the next
   checkpoint; `tmds-sim` sets it to the start piece, so that equal situations are equal states.
6. The race mode, as far as it changes the rules (§8, §9): single race, platform, puzzle, hot seat or network (the last has its
   own bounce, §10).

A version of the simulation and check values along the way (R3.4) catch the rest.

## 6. Before the first step: numbers per car

From [cars.md](cars.md) §5, by key. Derived once:

| Number | Rule | Code |
|---|---|---|
| Gravity G (negative) | constant per car, [cars.md](cars.md) §2.4 | `loadCarParams`, `src/car/car_physics.cpp:996-1003` |
| Wheel places P_i, radii | `FrontWheel`, `RearWheel`; right wheels with x negated | `createWheels`, `:802-818` |
| Corners K: left front, right front, left rear, right rear | `ChassisExtentRightFront`, `...Rear`; left ones with x negated | `:1034-1039` |
| Roof point | (0, `mul(mul(H, 0x800), 0xAE1)` + `FrontWheel.y`, 0) | `updateContacts`, `:1124-1125` |
| Half first gear speed | `mul(gear speed 1, 0x800)` | `:1049` |
| Bounce | `CollisionElasticity`; 205 raw in network races | `src/car/vehicle_config.cpp:94-97` |

H is the height of the car's `lod1` model: `mul(box height, posScale)` of the model's header, not `boxPosScale`
(`GraphicsManager::getModelSize`, `src/graphics/graphics_manager.cpp:2208`; `tmds_core::nsbmd` reads both). So the **model file is
an input of the physics**. All skins of a car have the same geometry **(ROM)**.

**Gears** (`gearboxSetGears`, `src/overlay2/ov002_gearbox.cpp:64-93`). For a gear with speed s, time t, the speed before it s₀ (0
for the first and for reverse), and R = `RpmAutoUpshift`, or `RpmMax` for the last gear and for reverse:

1. ratio = `div0(s, R >> 10)`;
2. start rpm = `div0(s₀, ratio) << 10` if s₀ > 0, else 0;
3. torque = `div0(mul(mul(s, ratio), div0(R − start, R)), t)`;
4. downshift rpm = start − 500.0, for the second gear on; 0 for the first and reverse.

Top speed = `mul(RpmMax >> 10, ratio of the last gear)`. tmds-core's `Gearbox` has these and the torque curve, compared with the
game ([oracle.md](../oracle.md), M5).

## 7. The car's step

`CarPhysics::update` (`car_physics.cpp:270-291`). dt = 0x44. "Touching", surfaces and "on the ground" are those of the **last**
step until C7 renews them.

| # | Stage | Code | Purpose in one sentence |
|---|---|---|---|
| C1 | `updateSurface` | `:1508-1590` | Finds out what the wheels stand on and which special surface is at work |
| C2 | `updateSteeringAndThrottle` | `:742-786` | Turns the front wheels towards the wanted direction and lets the engine and gearbox work out their pull |
| C3 | `applyDriveForce` | `:302-338` | Pushes the car forward along the ground, and loosens the grip when braking in a turn |
| C4 | `applyFrictionAndGravity` | `:375-461` | Stops sideways sliding as far as the grip allows, brakes, and pulls the car down |
| C5 | `steerAndMove` | `:475-581` | Turns the car, moves it, and keeps it inside the world |
| C6 | `applyAirControl` | `:1600-1653` | Lets the driver turn and slow the car in a long jump |
| C7 | `updateContacts` | `:1101-1251` | Feels for the ground under each wheel and for walls at the four corners, and bounces the car off |
| C8 | `clampCompression` | `src/car/car_wheel.cpp:116-123` | Keeps the springs within their travel |
| C9 | `applySuspension` | `car_physics.cpp:606-725` | Lets the springs carry and level the car, and damps its turning |
| C10 | `clampCompression` | as C8 | As C8; it changes nothing, because C9 does not touch the compressions |
| C11 | `fixRow` | `src/car/car_physics.h:59-74` | Repairs one of the three directions of the car's matrix, which wears out by rounding |
| C12 | `updateWheels` | `car_physics.cpp:882-989` | Turns the drawn wheels and notes the surfaces for the next step |

### 7.1 C1 `updateSurface`

1. Count the wheels per surface number, −1 to 11. The most frequent wins; **on a tie the lowest number**. (Two wheels on grass,
   two on tarmac: tarmac.)
2. If `surfaceParams` has an entry for it ([cars.md](cars.md) §5.5): side friction, both steering strengths and ground turning
   friction = `mul(car's, entry's)`; driving friction = **the entry's itself**. Otherwise the car's own five numbers. A wheel in
   the air counts as surface 0 (C12).
3. If **any** wheel is on 7: on boost, pull factor = `SpeedBoostTorque`.
4. If any wheel is on 8: at the first touch, kept drive = `drive` as the last step left it; on the trap from now on.
5. On the trap and on boost at once: the trap ends.
6. On loop = any wheel on 9; on half loop = any wheel on 10. Steps on a half loop: + 1, or 0 when off it.
7. Neither on boost nor on a trap: pull factor = 1.0.

A wheel counts for a special surface even if it did not touch, as long as its ray hit something.

### 7.2 C2 `updateSteeringAndThrottle`

1. **Steering** moves towards the wanted steering by `mul(SteerRate, dt)` and stops there. (`UseSpringSteering` is off in the ROM;
   with it: spring speed += `mul(mul(wanted − s, SteerSpring) − mul(spring speed, SteerFriction), dt)`, then s += `mul(spring
   speed, dt)`.)
2. Forward speed f = `dot(forward, v)`; side speed s = `dot(left, v)`.
3. **Drive:**
   - on boost: 1.0;
   - on a trap: −brake if f > 0x19A and the brake is pressed, else the kept drive; then pull factor = `mul(factor,
     SpeedTrapTorque)`, and 0 when below 32;
   - accelerator and brake together: 1.0 if speed < half first gear speed, else 0;
   - accelerator: its value;
   - else −brake.
4. **Gearbox** with f, drive and up.y (below).
5. Steering is clamped to −0xFFF..0x1000. So full right is one raw unit less than full left.

**Gearbox** (`Gearbox::update`, `ov002_gearbox.cpp:114-201`), g = gear:

1. Gas = drive if drive ≥ 0 and g > 0; −drive if drive ≤ 0 and g < 0; else 0.
2. Shift pause > 0: gas = 0, and the pause goes down by dt, not below 0.
3. Gearbox brake b (`gearboxGetBrake`, `:249-275`):
   - g > 0: |drive| if drive < 0; drive if drive > 0 **and f ≤ 0**; else 0;
   - g < 0: drive if drive > 0; |drive| if drive < 0 and f ≥ 0; else 0.
4. **Changing direction:** if |f| < `mul(1.0 − |up.y|, 10.0)` + 205 and b > 0: hold time += dt; when it exceeds 205 the gear
   becomes −1, or 1 if it was −1, and the hold time 0. That takes four steps. The hold time adds up over separate touches, and
   because of rule 3 it also grows when the car **accelerates from a standstill** or against rolling backwards.
5. rpm = `div0(f, ratio of the gear) << 10`, at least `RpmMin`.
6. Torque τ from the curve ([cars.md](cars.md) §5.6; `gearboxGetTorque`, `:218-239`): below the gear's start rpm `mul(T, div0(rpm,
   start))`; up to `RpmAutoUpshift` T; up to `RpmMax` T + `mul(−T, div0(rpm − up, max − up))`; up to `RpmFullEngineBraking`
   `mul(TorqueEngineBraking, div0(rpm − max, full − max))`; above, `TorqueEngineBraking`.
7. If τ < 0 the gas counts as 1.0, else as at least 0. **Pull** = `div0(mul(τ, gas), ratio)`.
8. Coasting friction = `FallingRpmFriction` if gas = 0, else 0.
9. Forward gears: if rpm > `RpmAutoUpshift` and there is a higher gear: gear + 1, shift pause = `GearUpShiftDelay`. Else if rpm <
   the gear's downshift rpm and g > 1: gear − 1.

Rules 1 and 3 use the gear before rule 4, rules 5 to 9 the one after it. The value rule 7 puts in place of the gas is only for the
pull; rule 8 tests the gas as rule 2 left it.

### 7.3 C3 `applyDriveForce`

1. n = `norm`(sum of the normals of the touching wheels).
2. If any wheel touches: t = forward − (n ∘ `dot(n, forward)`); k = `mul(mul(pull factor, pull), dt)`; **v += t ∘ k**.
3. **Lost grip:** if the brake is pressed, the gear is not −1 and |wanted steering| > 0.5: + `PowerSlideIncrement`, at most 0xF9A
   (97.5 %). Else − `PowerSlideDecrement`, not below 0.
4. Speed fraction = `div0(f, top speed)`.

Grip does not limit the pull.

### 7.4 C4 `applyFrictionAndGravity`

**On the ground only** (`onGround` of the last step), with f and s from C2, so without C3's push:

1. Grip limit = 500.0 if speed < 2.0, else `mul(side friction, 1.0 − lost grip)`; L = `mul(limit, dt)`. **v += left ∘ clamp(−s,
   −L, L).** The car slides when |s| is larger than L.
2. Forward friction F (`getForwardFriction`, `:345-365`):
   - `mul(b, BrakeFriction)` if the gearbox brake b > 0;
   - \+ coasting friction, if the shift pause is 0 or the accelerator is not pressed;
   - \+ `mul(mul(|slowed steering|, SteerBrakeFriction), x)`, x = `div(clamp(speed − Low, 0, High − Low), High − Low)`, or 0 if
     the two are equal.

   L = `mul(F, dt)`; **v += forward ∘ clamp(−f, −L, L).**
3. Drag: **v −= v ∘ `mul(driving friction, dt)`**, from the v just changed.

**Always:**

4. Push p = p ∘ 0xF33 (95 %).
5. Ground direction: if wheels touch, the sum of their normals, else the old one; then `norm`, also of the old one. Steps on the
   ground + 1 and in the air = 0 if any wheel touches; otherwise the other way round. C6, C7 and C9 use the counts as they stand
   here; C7 does not change them.
6. **Gravity.** Off loops (surfaces 9 and 10) the acceleration is (0, G, 0). On them it leans towards the track with speed: r =
   `div(clamp(speed − 2.0, 0, 20.0), 20.0)`, a = n ∘ G ∘ 0xC00 (75 %, rounded twice; n is the ground direction of rule 5), and

   g = ((r·a.x) >> 12, G + ((r·(a.y − G)) >> 12), (r·a.z) >> 12), products in 32 bits.

   **v += g ∘ dt.** At 22 u/s and more, gravity pulls straight into the track at 75 % of its strength.

### 7.5 C5 `steerAndMove`

1. **Turning**, on the ground and with a top speed above 0: e = speed fraction, times `SteerSpeedMultiplier` when the accelerator
   is not pressed; q = 1.0 − clamp(`div0(e − F1, F2 − F1)`, 0, 1.0) with F1, F2 = `SteerEffectSpeedFraction1`, `2`; q = `mul(q,
   q)`; strength = slow + `mul(fast − slow, 1.0 − q)`. **ω −= up ∘ `mul(mul(mul(steering, strength), f), dt)`.** Backwards f is
   negative, so the same steering turns the car the other way.
2. **Slide energy** (also in the air): h = 1.0 − |steering|. If h < 0xE66 (steering more than 10 %): energy += `mul(|mul(s, dt)|,
   |steering|)`. If the accelerator is above 10 %: **v += forward ∘ `mul(mul(energy, DriftForwardMultiplier), h)`.** Then energy =
   `mul(energy, DriftEnergyDecay)`. Because of h the energy is given back when the steering is straightened, not in the turn.
3. **Move:** w = v + p. If the car rests on its roof, or the accelerator is 0 and `dot(w, w)` < 0x19A: w = 0 and the car does not
   turn (the dead zone of [cars.md](cars.md) §2.4). Otherwise θ = `mul(−mag(ω), dt)` and **M = M · `rotAxis(norm(ω), θ)`** (3 × 3
   part). Then **position += w ∘ dt**, in both cases.
4. Resting on the roof = no. Then, with up.y as step 3 left it: (a) up.y < 0 **and** "upside down" (from the last C7): if
   position.y < floor: position.y = floor, v.y = 0, v.x and v.z × 0x59A, ω and p × 0x733, resting = yes; nothing else in this
   case. (b) In every other case: if position.y < −0xCCC (−0.8): v.y = 0 and position.y = −0x7FF (−0.5).
5. **The world's edges**, in the order x low, x high, z low, z high: beyond −0x2FFFF or 0x290000 (−48 and 656) the coordinate is
   set to the edge and v ∘ 0xF85 (97 %).
6. Speed = `mag(v)`, without p.
7. Slowed steering += `mul(steering − it, SteerBrakeRamp)`.

There is no other limit on speed on the ground.

### 7.6 C6 `applyAirControl`

Only when more than 8 steps in a row had no touching wheel; otherwise "active" = no and nothing else. Buttons are those held
**now**.

1. When it becomes active: turn step = `AirTurnFactor`, neither side chosen, v₀ = v.
2. Left: if right is not chosen, left is chosen. If left is chosen: **ω.y −= step**, step = `mul(step, AirTurnDecay)`. Right is
   the same with ω.y += step. **The first side held is the only one until the wheels touch again.** The axis is the world's, not
   the car's.
3. B or Down: v′ = v − forward ∘ `AirBrakeFactor`; taken only if `dot(v′, v₀)` > 0.
4. A not held: the same with `AirDragFactor`, from the v just made.

### 7.7 C7 `updateContacts`: the rays

M is the matrix after C5. Queued in this order, then cast at once ([collision.md](collision.md) §4):

| Ray | Start | Direction | Length | When |
|---|---|---|---|---|
| Wheels 0..3 | `point(P, M)` − up ∘ radius, then + up ∘ 0x1800; y at least 20 raw | −up | 0x2B32 (2.7) | always |
| Corners left front, right front, left rear, right rear | roof point through M | to `point(K, M)`: length ℓ = `mag`, each component `mul64(·, inv64(ℓ))` | ℓ | not on a loop, and not after more than 6 steps on a half loop |
| Roof | position | +up | 2.0 | up.y < 0 |
| Loop | position | −up | 1.0 | on a loop or half loop |

Before the rays are queued, **in every step**: upside down = (up.y < 0) (`:1134-1137`).

A wheel's ray starts 1.5 u above the bottom of the tyre and ends 1.2 u below it.

**Wheels** (`setWheelContact`, `:1283-1302`), with entry 0 of each list:

- no hit: does not touch; compression = radius − 0x1332; the normal stays;
- hit: compression = 0x1800 − distance; touches if > 0; normal = the hit's, even if it does not touch; compression clamped as in
  C8.

On the ground = any wheel touches.

### 7.8 C7, continued: corners

For each corner in order, unless its ray was not cast or hit nothing (`collideCorner`, `:1369-1492`). d = distance (signed), n =
normal:

1. r = `point(K, M)` − position; speed of the corner c = (`point(K, M)` − `point(K, previous matrix)`) ∘ `inv(dt)`.
2. a = min(`dot(c, n)`, 0): how fast it goes into the wall.
3. j = `div0(mul(−(bounce + 1.0), a), inv(10.0) + div(dot(k, k), 0x1FFE))` with k = `cross(r, n)`. (A mass of 10 and a moment of
   inertia of 2.)
4. J = (`mul(n.x, j)`, `mul(mul(n.y + 1.0, j), n.y)`, `mul(n.z, j)`). y is not like the others.
5. After more than 8 steps in the air, a spin: t = −`norm(r)` with t.y = `mul(t.y, 0x333)`; u = `cross(t, n)` ∘ `mul(max((0x3000 −
   d) / 2, 0), 60.0)`, the half cut toward 0; u.x and u.z once more × |`mul(n.y, 0x19A)|`; u.y negated, except in Rally. Spin sum
   += u.
6. Impulse sum += J ∘ `div(1.0, 10.0)`.
7. Push: m = `norm(n − r ∘ 0xC00)`, m.y = 0; **p += m ∘ `mul(d, 4.25)`**.
8. Normal sum += n; hits + 1.

Then, still in `updateContacts` (`:1178-1250`):

9. If upside down: with a roof hit, floor = the hit's y + 1.0; without one, upside down = no. In every other case the floor keeps
   its value.
10. Loop ray hit: **v += (−n ∘ |d|) ∘ `mul(div(clamp(speed − 1.0, 0, 5.0), 5.0), 2.0)`**. It keeps the car on the track.
11. No corner hit: done. Otherwise N = normal sum / hits (each component cut toward 0, not normalised); **v −= N ∘ `dot(N, v)`**,
    unless N is zero.
12. Resting on the roof: done.
13. With i = `inv(hits << 12)`: **v += impulse sum ∘ i; ω += spin sum ∘ i.**
14. Desert only: q = `norm(impulse sum)`; if fewer than 16 steps on the ground and 0xE3D < q.y < 0xFAE: v += q ∘ 15.0.
15. **v ∘ 0xEF6** (93.5 %); in the Desert only x and z. Kept drive − 0x400, not below 0.

Step 15 in the code chooses between two dampings, but the condition is always true (`:1234-1250`); the other branch is dead.

On a loop there are no corner rays, so nothing stops the body from passing through walls there.

### 7.9 C8 `clampCompression`

Each compression is kept within ± `WheelTravelPhys` / 2 (cut toward 0). Without a hit this gives the lower limit with the ROM's
cars.

### 7.10 C9 `applySuspension`

F = 0, T = 0. "On the ground" is the new one from C7, speed is C5's.

1. **Springs**, for each touching wheel, unless the car rests on its roof: q = normal ∘ compression; F += (`mul(q.x, LinearXZ)`,
   `mul(q.y, LinearY)`, `mul(q.z, LinearXZ)`); lever = `rotate((mul(P.x, Roll), P.y, mul(P.z, Pitch)), M)`; **T += `cross(q,
   lever)`**.
2. **Turning friction:** ω in the car's axes, o = `rotate(ω, inverse(M without position))`; D = (−`mul(o.x, XZ)`, −`mul(o.y, Y)`,
   −`mul(o.z, XZ)`), Y = the surface's `AngularFrictionYGround` on the ground, else `AngularFrictionYAir`; XZ =
   `AngularFrictionXZGround` always. If the determinant is 0, M itself takes the place of the inverse.
3. **Body lean** ([cars.md](cars.md) §5.4), with D.y.
4. **The nose drops** if no wheel touches after C7 **and** C4's count of steps in the air is above 4: if up.y ≥ 0xF29: T −= left ∘
   `CentreOfGravityInZ`; else if up.y > 0: T −= left ∘ `mul(CentreOfGravityInZ, up.y >> 2)`.
5. T += `rotate(D, M)`.
6. **Damping:** if n > 0 springs acted: F −= up ∘ `mul(dot(v, up), SuspensionFrictionLinear · n)`.
7. **v += F ∘ dt; ω += T ∘ dt.**
8. On a loop or half loop: if `mag(v)` > 64.0 (Desert 48.0): v = `norm(v)` ∘ that.
9. If `mag(ω)` > 15.0: ω = `norm(ω)` ∘ 15.0.

T is `cross(force, lever)`, the opposite of the textbook, and C5 turns by −|ω|. The two signs cancel.

A resting car needs no rule of its own: springs, gravity and damping balance, and the dead zone of C5 holds it still.

### 7.11 C11 `fixRow`

By the row counter: 0: forward = `norm(forward)`; 1: left = `cross(up, forward)`; 2: left = `norm(left)`; 3: up = `cross(forward,
left)`. Then the counter goes on, 3 → 0.

So M is never exactly square, and what happens to it depends on the step number modulo 4.

### 7.12 C12 `updateWheels`

1. Each wheel turns by `spin_step` ([cars.md](cars.md) §2.3). For display.
2. **Surface of each wheel = entry 0 of its ray's hits, or 0 without a hit.** So a car in the air is "on tarmac": a boost or a
   loop ends one step after its last ray hit.
3. Previous matrix = M.

## 8. Checkpoints, laps, clock

### 8.1 W7: triggers

As in `tmds_core::ghosts::run_track` ([ghosts.md](ghosts.md) §5.2, §6), with the shown position and velocity of W5. Order: finish
lines first, then checkpoints, each in the order of the pieces. In one update several can count; the game goes on after the
finish.

- **Checkpoint:** counts once (armed → not). It ends a speed trap (`clearSpeedTrap`), notes the time (the clock **before** W8),
  counts, and sets the respawn point from the piece ([tracks.md](tracks.md) §5.3's rule). Stadium's rings 0x80 and 0x81 count but
  **do not move the respawn point** (`RaceState::onCheckpoint`, `src/race/race_state.cpp:369-412`).
- **Finish:** [tracks.md](tracks.md) §5.6. The end of a lap also counts as a checkpoint, with the start piece as respawn point,
  and arms all others again.

### 8.2 Unusual lap counts and tracks

| Case | What happens |
|---|---|
| Start piece not multilap | The lap count is ignored. The finish counts once **all** checkpoints were passed; without checkpoints, at the first crossing |
| Multilap start, n laps | n crossings after the skipped first one, each with all checkpoints |
| Multilap start, 0 laps | Never ends: the laps left go 0, -1, -2. Only a file can have that; the editor sets 2 at least |
| No start piece | No respawn point and no start; the finish does nothing. Refuse, or drive without a race |
| Several start pieces | The first counts |
| Several finish lines | Any of them |

### 8.3 W8 to W10: clock, start, end

- The clock moves by 0x44 per update while it runs: down to 0 and not below in the countdown, then up. Counting down from 0x3000
  takes **181 updates**.
- W9, while the countdown is on: at 0 the race starts, the clock is 0 and counts up. The next update's record is number 0, at time
  0.
- Finish time = the clock before W8 in the update that crossed. W10 then sets it for the player with its **low five bits cleared**
  (`setFinishTime`, `ov002_local_player.cpp:175-180`); the recording gets the full value. From W5 of the next update on,
  accelerator and brake are 0. (A finish at clock 0, in the first update after the countdown, would count as "not finished" for
  the pedals.)
- **The run-out:** a count of 100 goes down by the update's number of **frames**, beginning in the crossing update
  (`src/race/quick_race.cpp:110`, `src/overlay2/ov002_race_mode_race.cpp:146`, `src/race/platform_race.cpp:118`); at 0 the result
  screen comes. Usually an update is one frame, and 99 updates follow the crossing one. After slow pictures the first update of a
  picture counts for up to 4 (`src/core/application.cpp:217-228`), so fewer follow. The simulation takes 1; a comparison with an
  emulator feeds in the game's own argument. In this time X and Y do nothing.
- Nothing else in a single race counts frames. The race clock does not: `raceHudUpdate` sets `frames` to 1 outside a network game
  (`src/overlay2/ov002_race_hud.cpp:812-814`). In the emulator an update for 4 frames moves it by one 0x44, like any other.
- A pause (START) stops everything between two updates. Going on changes nothing in the state of §4. After the finish there is no
  pause.

### 8.4 The other kinds of race

The car, the triggers, X and Y, the clock and the recording are the same in all of them. What differs:

| Kind (race mode) | State | Difference to a single race |
|---|---|---|
| Quick race (3) | `QuickRace` | none in the drive |
| Platform (8), also your own track made as one | `PlatformRace` | none in the drive. The result is the respawn count of W1. `restartCount` is counted, but nothing reads it |
| Your own track, raced (1) | `RaceModeRace` | none |
| Puzzle (7) | `PuzzleTestDrive`, `src/race/puzzle_test_drive.cpp` | W9 and W10 come before W1. Always **one lap**, whatever the track says (`EditorTestDrive::startTestDrive` with `fullRun` 0). The run-out begins one update later, and the update that ends it still drives: 100 updates follow the crossing one. Record 0 of its recording is written in the update of the "go" itself, not in the next one, since the countdown comes before `updateRace` |
| The editor's test drive from the start (6) | `EditorTestDrive` with `fullRun`, `src/overlay2/ov002_editor_test_drive.cpp` | The track's laps. Nothing is recorded (`raceTrackRestart`, `ov002_race_track.cpp:1080`). After the end `finished` stays set and X and Y stay off |

A test drive **from a placed piece** (`fullRun` 0, `EditorTestDrive::restart`, `src/overlay2/ov002_editor_test_drive.cpp:87-139`) has no countdown, no checkpoints and no finish, one lap, and nothing is recorded. The simulation has it as `World::from_here`:

1. The car is reset at the start as always (9.1), with the start piece near.
2. From the point 2 u above the lower end of the chosen cell, and then row by row down: the piece in that cell, or the next one below, comes near (`raceTrackSetCurrentPieceAt`), and a ray goes from 4 u higher straight down for 18 u. The first hit in the order of the shapes, not the highest one, is the place, and **the next restart begins to look there**. Without any hit the height is 0.
3. `setRespawnPoint` with that place, no piece and the direction of the rotation (0: towards -z), then the car's reset once more. The pedals work at once. The clock counts down from 3 s and stays at 0; nobody reads it.
4. X and Y both lead back to 1, since no checkpoint is ever counted. The triggers go on noting the car, without any effect. A checkpoint does not end a speed trap there either.

## 9. Reset, respawn, restart

### 9.1 The car's reset

`LocalPlayer::reset` (`ov002_local_player.cpp:152-173`), after the start matrix was made:

1. Shown matrix = start matrix; velocity 0; not started; finish time 0; buttons handed to the car: none.
2. Every trigger notes on which side the start position is.
3. `CarPhysics::reset`, then `setMatrix(start matrix)`: the start values of §4.
4. **16 steps of the car** (§7), with no accelerator, brake or steering. C6 still reads the pad, so in a reset in mid-air the held
   buttons count from the ninth step on.

The shown matrix stays the start matrix until the next W5. So the first velocity after a reset is the settling distance × 59.83,
nearly straight up or down.

### 9.2 The start matrix

`trackSceneSetStartPoint` ([tracks.md](tracks.md) §5.3): a ray 10 u down through the current world, 0xB8 below the hit, facing the
piece's direction. For a respawn the same with the checkpoint's point and direction. The world then holds only that piece, its
pillars and the ground (and leaks, [collision.md](collision.md) §3.4).

### 9.3 X and Y in a race (W1)

The keys count (`update_race.cpp:118-121`) while a race camera is on, the state machine is in none of five result and menu states
(0x2B, 0x2C, 0x2E, 0x2F, 0x58), the race is not the replay chosen by button, and the race state allows a restart (always, until
the finish; in a hot-seat turn not in the countdown). While somebody drives a single race, only the last matters. **Restart in the
pause menu** (`src/overlay2/ov002_pause_screen.cpp:506-530`) does the same as Y: near pieces off, `raceTrackRestart` to the start.

**X pressed:**

1. Respawn count + 1, or 0 if no checkpoint was passed.
2. In the Stadium, if exactly one checkpoint was passed and it is a ring (0x80, 0x81): treat as a restart, count 0.
3. All near pieces off, slots 0 to 4 in order.
4. No checkpoint passed: restart (below). Otherwise: the checkpoint piece on; start matrix from the respawn point; reset (§9.1);
   started = yes.

**Y pressed** (after X, if both): count 0, near pieces off, restart.

**Restart** (`RaceState::restart`, `race_state.cpp:226-286`): checkpoints 0; laps as the track says; triggers made new, all armed;
first crossing skipped again; the start piece on; start matrix; reset; clock 0x3000 down.

Then **the same update goes on with W2 to W9**: the car takes one more step, with no pedals, and the clock ticks.

- On a respawn the clock runs on, checkpoints stay passed, and the car stands still at the checkpoint. Speed, gear and everything
  in §4.1 to §4.3 is lost.
- The recording goes on after a respawn, whose record is a jump ([ghosts.md](ghosts.md) §5.2), and begins anew after a restart.
- The game resets the car twice on a restart, the first time with the old start matrix. Nothing of the first survives, so once is
  enough.

### 9.4 The defined start

For `tmds-sim`, a run begins with: ground plane; the start piece (and pillars) enabled in slot 0; `current` = none; every other
mesh where nobody has put it; triggers new; start matrix; reset; clock 0x3000 down; buttons of the update before = none. Then
update 1 of 181.

That is the game's state after the ghost menu closes (`GhostSelectScreen::leave` → `raceTrackResetWithHud`,
`src/menus/ghost_select_screen.cpp:69-101`), except for leaks from the menu's own updates and the buttons. After Y in a race, only
`current` differs.

One of these leaks could move the car: a second piece that the menu's updates switched on ([collision.md](collision.md) 7) is still
there when the car settles. **(measured)** On all 131 built-in tables the car stands exactly as at the defined start.

**Own tracks have no ghost menu:** `RaceModeRace::enter` leads them straight into the race (`src/overlay2/ov002_race_mode_race.cpp:73`, difficulty 6), as platform tracks and
puzzles are. So they begin at the defined start, whatever lies beside it: 400 made-up layouts, 240 of them with blocks in each other, and 14 recordings of the real game. (Led through the menu all the same,
the car stood a few raw units elsewhere on 10 of the 240.)

### 9.5 Falling off

There is no "off the track". Below everything lies the ground plane at y = 0, with grass or sand. A car under y = −0.8 is lifted
to −0.5 (§7.5 step 4). Upwards there is no limit. The edges are §7.5 step 5. No mode puts the car back by itself.

## 10. More than one car

**No car influences another, in any mode.**

- Only the local player has physics. Medal ghosts, hot-seat ghosts and replays follow records (`GhostPlayer::update`), network
  players follow received states (`src/overlay2/ov002_network_player.cpp`).
- Cars are not in the collision world ([collision.md](collision.md) §1). There is no slipstream, though a number for it is read.
- **Network races** differ in one number, the bounce (205), and in rules around the race (time limits, a restart that keeps the
  clock in points games). They also run at least two updates per picture.
- **Hot seat** is a single race per turn, with its own clock limits. The car starts each turn with a reset.
- The near pieces follow the *followed* car. That is the local player whenever it is driven.

**For training:** cars can share the parameters, the sine table, the placed track and the moved meshes. Everything in §4 is each
car's own, and so are [collision.md](collision.md) §7's near slots, shape list and mesh holders. The game has one collision world
and one list of candidate triangles because it has one car. Nothing else is shared.

## 11. Stages as a trace

The physics lab and the oracle need the values between stages. The stages are those of §3 (W1 to W10) and §7 (C1 to C12), by the
code's names, plus these inside C2 and C7:

| Inside | Sub-stage | Shows |
|---|---|---|
| C2 | `Gearbox::update` | gas, brake, rpm, torque, pull, gear change |
| C4 | side, forward, drag, gravity | four changes of v |
| C7 | rays, wheels, corners 0..3, loop pull, response | each ray with all its hits, triangle and shape; j, J, spin and push per corner |
| C9 | springs, turning friction, nose, damping, limits | F and T per wheel and per cause |

- **The sub-stages of C4 and C9 are ours.** The game's functions do all of it in one go, so only their sum can be compared.
- The hook is a type parameter with empty default methods, so an unused trace compiles to nothing. It receives references and
  cannot change the state.
- A stage reports its inputs, its results and the state after it. For "explain this step", recomputing a formula from the reported
  inputs has to give the reported result; a test can do that for every stage.
- Every change of v and ω is reported with its cause. Their sum is the whole change, which makes force arrows honest: a force is
  Δv / dt.
- "Step back" runs forward again from the last saved state.

## 12. Speed

- **Dearest:** the rays: about 100 triangle tests per step ([collision.md](collision.md) §9). Then normalising (5 to 10 per step,
  each with a 64-bit division and a square root) and the matrix work of C7 and C9.
- **Free to leave out** when nobody looks: wheel angles, lean (but a ghost file needs it), the fields of §4.6.
- **Once per track:** moved meshes, trigger planes and their inverses, start and respawn matrices of every checkpoint. The respawn
  drop depends only on the piece, if there are no leaks.
- **Once per car type:** §6.
- **Parallel:** one car per task, no locks. Within one car's step nothing is worth splitting.
- **Saved states:** §4's S rows and [collision.md](collision.md) §7 are small and have a fixed size, except the shape list (five
  pieces with up to four pillars each, so at most 26 entries). A save is a copy without pointers.

**Measured** (2026-12-23, `examples/speed.rs`, 300 000 updates on each race, random driving; AMD Ryzen 9 9950X, 16 cores, 32 threads;
rustc 1.99.1, release). Three runs, the middle one. The computer was **not idle**: other programs took about a quarter of it. The numbers for one
core moved by less than 3 %, those for all cores by up to 25 %.

| | Stadium | Desert | Rally |
|---|---|---|---|
| Updates per second, one core | 1.26 million | 1.21 million | 1.39 million |
| The same with every value traced | 1.15 million | 1.13 million | 1.34 million |
| All cores | 17.5 million | 16.4 million | 19.4 million |
| A drive of one minute (3771 updates), ready for a ghost and for changes | 3.7 ms | 3.6 ms | 3.0 ms |
| One button changed 30 s before its end | 1.8 ms | 1.7 ms | 1.4 ms |
| One button changed 1 s before its end | 0.12 ms | 0.10 ms | 0.09 ms |
| A reset, with its 16 settling steps | 14 µs | 9 µs | 10 µs |

A state has 688 bytes. **WebAssembly** (Node 22, one thread, the made-up course of `examples/made_up_speed.rs`): 3 million updates in 1.86 s,
against 1.35 s natively, so 1.4 times as long. A drive of one minute takes about 5 ms there.

**Proposed targets**

- **R5.3, the input editor:** after a change of a button anywhere in a drive of one minute, the new path is there within one picture,
  **16 ms, in the browser** too. Here that takes about 5 ms at most, so a processor of a third of this speed is enough. Longer drives: show the
  part up to the next saved state first and the rest over the following pictures; `Drive::advance(n)` stops after n updates for that.
- **R10.2, training:** **1 million updates per second and core, 10 million on this computer**, without a trace. That is 46 hours of
  driving in one second. A reset costs as much as 11 to 18 updates, so short attempts are not a problem.

## 13. Oracle plan

### 13.1 What the host build can run

| Part | State |
|---|---|
| `car_physics.cpp`, `car_wheel.cpp`, `ov002_gearbox.cpp`, `VehicleConfig` | built and run whole in M5, on a flat plane |
| Placement, `raceTrackSetCurrentPiece`, `raceTrackIsPieceNear`, `trackPieceSetCollision`, `removeShape`, `castSegment`, meshes, start matrix, `RaceState::restart` | built in M4 |
| `triggerListUpdate`, triggers, `onCheckpoint`, `onFinishLine`, `Timer`, `LocalPlayer::reset` and `placeAtStart`, recording | built in M6 |
| **New:** `queueSegment` and `castQueuedSegments` with meshes, `TrimeshPrimitive::intersectQueuedSegments`, `collisionMeshQueryBox` | M4 stubs them |
| **New:** `raceTrackUpdate`, `applyControls`, `padInputUpdate`, `PadTouchInput::update`, `updateCountdown`, `updateRace` itself | plain code; the pad's register reads become a value from Rust |

To stub: drawing detail (`raceTrackUpdateDetail`), camera, sound, rumble, particles, HUD other than its clock. None returns
anything the step uses.

Host traps:

- `TrimeshQueuedHit` keeps a pointer in 32 bits (`collision_world.h:57`; `trimesh_primitive.cpp:338`, `:362`): needs a
  pointer-sized type.
- `nearPieces[255]`: the glue must check before the call and stop. On the host it would hit something else than on the DS.
- `car_physics.cpp` declares its own reduced collision interface (M5 handles it), and `race_state.cpp` its own views (M4, M6).
- Fresh cars contain uninitialised memory (§4.6): compare from the first reset on.

### 13.2 Entry points

1. **Whole updates:** track, car, balloon variant, buttons per update in; after each update the state of §4 and the near slots,
   shape list and mesh holders out.
2. **Per stage:** the glue calls C1 to C12 itself in the order of §7 on one copy, and `CarPhysics::update` on another, and
   compares the two. The glue also has to count `frameCount` and `time`, which `CarPhysics::update` does itself. So the stage-wise
   trace is proven to be the game's. Its output feeds a comparison per stage.
3. **From any state:** set all S fields, run one step. Millions of made-up states reach branches that drives rarely do.
4. **World alone:** a list of positions and velocities through `raceTrackUpdate`; rays through `castQueuedSegments`, with all
   hits. For made-up worlds, append the shapes in the wanted order, then move each mesh to the piece that shall hold it.

Compare raw integers, all fields, no tolerance; report the first stage that differs, not only the first update.

### 13.3 Inputs that reach every branch

| Generator | Reaches |
|---|---|
| Random held buttons, changing every 1 to 60 updates, on all 90 races and the platform and puzzle tables | ordinary driving, walls, edges, piece borders |
| A simple driver that steers along a medal ghost's path, with noise | far parts of tracks, loops, boosts, finishes, laps |
| The same, with X at random moments, also in the air, on traps, on boosts, twice in a row; Y in and after the countdown | §9, leftovers of an earlier attempt |
| Random full states above, below, inside and beside pieces; upside down; at the edges; on every surface number −1..11 per wheel | C1 ties, roof rest, spin, half loops, faces above the car |
| States with speeds at each limit ± 1 raw | clamps: grip, dead zone, gears, caps 48, 64 and 15 |
| Tracks made of small pieces, stacked same-kind pieces, pillars | shared meshes, 8-bit cells, five full slots |
| Long runs of 100 000 updates | rare paths, matrix wear |

Count every branch on both sides and fail if one was never reached. Dead with the ROM's data: spring steering, meshes without a
grid, manual gears, the second damping of §7.8, both directions at once.

**Deliberate errors** must show: one raw unit in a constant of each stage, the row counter off by one, first hit changed to
nearest hit, a box per ray, meshes not shared, buttons one update earlier.

### 13.4 The second witness

The host build shares three things with nobody's hardware: our model of the divider and square root, the host's compiler, and our
glue. A run traced from the **real program in an emulator** covers the last two, and the emulator's own model of the units instead
of ours. It is not proof about real hardware.

**Addresses** (supported ROM; ITCM and main code are fixed, overlay 2 must be loaded):

| What | Address |
|---|---|
| `updateRace` (enter = begin of an update) | 0x01FFFA74 |
| `CarPhysics::update` (r0 = the car) | 0x020A5320 |
| C1, C2, C3, C4 | 0x020A074C, 0x020A32A4, 0x020A5024, 0x020A49A0 |
| C5, C6, C7, C9, C12 | 0x020A3FE4, 0x020A0444, 0x020A17C0, 0x020A35C0, 0x020A25A8 |
| C8 and C10 | 0x01FFF404, four calls each. C7 calls it too, for every wheel whose ray hit |
| C11 | inlined into `CarPhysics::update`; its result shows at the entry of C12 |
| `Gearbox::update` | 0x021127E0 |
| `raceTrackUpdate`, `raceTrackSetCurrentPiece`, `trackPieceSetCollision` | 0x021150E4, 0x02115730, 0x02108B6C |
| `triggerListUpdate`, `raceHudUpdate`, `trackSceneSetStartPoint` | 0x0210FDB4, 0x0211B924, 0x02120BF4 |
| Pointers: pad, players, race, collision world | 0x027E0504, 0x027E0BB4, 0x0212E598, 0x020F57B4 |
| Local player | entry (word at +0x34 of the players object) of the list its first word points to; its car's physics at +0xB4 |

**What to dump:** at each entry of C1 to C12, the car's 0x3FC bytes from r0, its four wheels (0x48 bytes each; the list of
pointers is at +0x244) and the gearbox (0x78 bytes; pointer at +0x308). At each entry of `updateRace`: the pad's held and previous
buttons (two 16-bit words at +4 and +6), the local player's matrix, velocity, finish time and started flag (+0x64, +0x94, +0xA8,
+0xE6), the race's `current` piece and near slots (+0x21A0, +0x23A0), and the shape list (+4 of the collision world). Function
entries and exits are enough; no instruction trace is needed. Log every `trackPieceSetCollision` call too: it is the history of
the shape list. The rays' hits are not compared in the emulator; they show in the wheels and corners.

**Feeding buttons:** play them in, but **take as input what the game itself saw**, the pad words at each `updateRace`. That makes
the comparison independent of dropped pictures and of the emulator's timing. Start from an emulator state saved in the ghost menu,
and record from the reset on.

**Runs**, each compared in every step and stage:

- a whole race with each car, Stadium, Desert and Rally, with grass, gravel or sand;
- a loop (surface 9), and a half loop (10) if a built-in track has one that can be reached;
- a crash at speed, on the ground and out of the air (more than 8 steps, for the spin), in the Desert too;
- a boost, and a speed trap followed by a checkpoint;
- a respawn at a checkpoint, one in the air, and a restart after it;
- a long jump with turning, braking and landing; one landing on the roof;
- Rally with a balloon near the road, noting the variant.

Start with the Stadium race before `tmds-sim` exists, against the host build: it tests the oracle itself, which so far has only
seen flat ground.

### 13.5 Order of work

1. Arithmetic: `inv64`, `mul64`, wrapping.
2. World: moved meshes, box query, rays, shape list, near pieces; against entry point 4.
3. The car on the flat plane, stage by stage; against M5's build as it is.
4. The car on real tracks from made-up states (entry point 3), then whole updates.
5. Race: triggers, clock, countdown, respawn, restart, finish.
6. Save and restore: at every update of a run, save, restore into a fresh simulation, run on, compare. Any forgotten field shows
   here. Compare the ghost's bytes too.
7. The second witness; its first race as early as step 3.

### 13.6 Blind spots

- The divider and square root on real hardware, above all x / 0 (used by two flat meshes) and 0 / 0.
- Interrupts that use the divider while the game waits for it: the game's own interrupt handlers touch neither unit, and the SDK
  saves both when it switches threads. The SDK's own handlers were not checked.
- The heap word of [collision.md](collision.md) §3.4.
- Our glue around `updateRace`, if both sides are given the same wrong order. The second witness covers it.
- Paths neither generators nor tracks reach; the branch count shows which.

## 14. Open questions

1. **A sixth near piece.** *Default: stop and say so ([collision.md](collision.md) §3.4). A live drive refuses only that one update.*
2. **Balloon variant.** *Default: 0, as in quick races; stored in every recording, and a choice in the UI for the eight Rally
   tracks.*
3. **Leftovers of the ghost menu.** *Default: the defined start of §9.4.*
4. **Divider and interrupts** (§13.6). *Default: no interference. A difference in the second witness that moves from run to run
   would point here.*
5. **Is there a half loop, and are there speed traps, on a built-in track that a car can reach?** The surfaces exist (72 and 26
   triangles, [hzc.md](hzc.md) §5), the tracks were not searched. *Default: test them with made-up states and own tracks.*
6. **Quick custom test drives in the editor** start at a chosen place without countdown and ignore checkpoints and finish
   (`src/overlay2/ov002_editor_test_drive.cpp:87-142`). *Default: not simulated.*
7. **Network races** (bounce 205, points games). *Default: not simulated; the number is a parameter.*
8. **Buttons across a pause.** The pause menu's buttons can be held when the race goes on. *Default: a recording holds what each
   race update saw, so nothing special is needed.*

## 15. Later

Wanted, and not begun (changed cars are done: `CarModel::modified`):

- **A trace that explains itself:** it gives every input of each value, and a test works the results out again from them.
- **`step_batch`:** many cars in one call, for training.
- **More traces from the emulator:** several laps, a speed trap, a half loop, a respawn at a ring, groups C to F, an own track.
