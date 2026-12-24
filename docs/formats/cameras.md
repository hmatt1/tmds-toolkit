# The cameras of a race

Which cameras a race has, how the player changes between them, and what the game does by itself. Our code: `tmds-session/src/cameras.rs` (all of
it, in the game's whole numbers), `chase.rs` (behind a ghost), `drive.rs` (behind the car that is driven).

**How sure this is.** Read in the decompilation; paths are its paths. What was compared, and with what, is in section 9. *fx* is a number with 12
bits after the point: `0x1000` is 1.0. A *step* is one update of the race, 512 / 30 631 s; the race clock counts it as `0x44`. Lengths are in u.

## 1. The cameras

`CameraManager` (`src/overlay2/ov002_camera_manager.cpp`) makes one of each. All are updated in the same place: after the car's step and the
trigger lines, before the sound and the picture.

| Kind | Class | What it is | When |
|---|---|---|---|
| 1 | `Chase1Camera` | near, behind the car | the player's choice; the usual one |
| 3 | `CarMountedCamera` | on the bumper; the own car is not drawn | the player's choice; loops |
| 2 | `Chase2Camera` | farther behind, always level | the player's choice |
| 4 | `PullBackCamera` | stands still and draws back | the finish |
| 5 | `StaticCamera` | the track editor's | not in a race |
| 11 | `SpringCamera` | hangs on a spring | made, but nothing switches to it |

`CarMountedCamera` has places for five more kinds (6 to 10: above, beside, in front), and the script has values for a camera on the bonnet.
Nothing makes them.

**Their numbers** are data: `config/cameras`, table `cameras`, one entry for each environment (`sta`, `des`, `ral`), read from the visitor's ROM.

| Keys | For |
|---|---|
| `Chase1Height`, `Distance`, `FOV`, `DirectionDamp`, `DirectionDampInAir`, `UpDamp`, `RollDamp`, `DistanceMultiplier`, `LookAtOffset` | near |
| the same with `Chase2`, without `UpDamp` and `RollDamp` | far |
| `BumperCamPos`, `BumperCamTarget`, `BumperCamFOV`, `BumperCamUpDamp` | bumper |

A field of view is vertical, in degrees. A key that is missing in an entry reads 0.

## 2. Changing between them

- **SELECT**, unless R is held: near, bumper, far, and near again. It changes at once: nothing glides, and no camera starts anew. Only while a
  race runs, and only while exactly one camera is active, so not in a loop and not after the finish.
- The choice is written into the profile, **for each environment** (0 near, 1 bumper, 2 far). The display options set the same value.
- X and Y start both cameras behind the car anew and switch to the chosen one. **The start of a race** (`raceTrackResetToStart`) starts only the
  chosen one anew, and lets it look at the car once before that has settled on its wheels: a trace of that stays in its numbers. The other one goes on
  from wherever it was before the race. In a log of the real game the far camera looked 2 of 4096 to the side because of that, until the car turned.

Both cameras behind the car follow it also while another one is shown, so a switch finds them where they would have been. Only what depends on where
the eye is (the rise in section 3) stands still meanwhile.

## 3. Near (`Chase1Camera::update`)

It starts anew exactly behind the car, with the car's directions and the shortest distance. Then in every step, in this order:

1. **Direction:** `forward += (car's forward - forward) / damp`, made as long as 1. On the ground *damp* is `DirectionDamp`. **In the air** it is
   `DirectionDampInAir`, nearly 1000: the camera keeps looking the way it did, however the car turns.
2. If the car has turned by more than a right angle from it, the direction is the car's side at once, the nearer one.
3. **Up:** the car's up with x and z halved goes in the same way, by `UpDamp`. Then `RollDamp` of the way to the world's up is taken, which is not
   made as long as 1 again. **Upside down in the air** (the car's up has y below `-0x132`) it is the world's up that is followed, and the distance
   grows by `0xA4` per step up to `0x3000`; otherwise it shrinks by `0xF6`.
4. **Distance:** goes 1/16 of the way to `Distance` + 0.05 for each u/s, but at most to `Distance` x `DistanceMultiplier`.
5. **Reversing:** the car reverses from 2.55 u/s backwards until it goes 0.15 u/s forwards. After 60 steps of that the camera swings round the car by
   `0x98` (2.1 degrees) per step to its front; otherwise it swings back as fast.
6. The eye is that far behind and `Height` along up; it looks at a point `LookAtOffset` ahead of itself. That point is never lower than `0x59A`, the
   eye never lower than `0xD9A`. An eye that is lifted stays as far from the point as it was.
7. **Long jumps:** after more than 15 steps in the air, while the eye less half the height is lower than the car, it rises by `0x15C` per step
   up to `0x2400`; otherwise it sinks by `0x11F`. It keeps its distance to the point here, too, so it looks down on the car. The steps in the air
   are counted down again on the ground, not set to 0: after a short hop the next jump counts from there.

## 4. Far (`Chase2Camera::update`)

Like the near one, with these differences:

- Up is always the world's: the picture never tilts, and it swings about the world's up. So upside down adds no distance.
- 0.1 u for each u/s instead of 0.05.
- **Its rise in long jumps does nothing.** The game works it out (after 45 steps in the air), and the place that comes of it, and then builds the
  picture from the place before. We leave it out.

## 5. Bumper (`CarMountedCamera::update`)

Place and target are points of the car, put through its matrix. Up is the car's up with `UpDamp` added to its y, made as long as 1: with the large
number that two environments have, the picture hardly tilts. If up points down and the eye is below 1 u, it is put at 1 u. Nothing is damped, so it is
where the car is in every step.

While the camera that counts most is this one, `PlayerCarList::update` draws neither the player's car nor the ghost of the last race; other cars stay.

## 6. What the game does by itself

| When | What | Where |
|---|---|---|
| Start, countdown | nothing but the chosen camera behind the car that waits | `raceTrackResetToStart` |
| Loops | the bumper camera | 6.1 |
| Jumps | keeps its direction, rises, draws back when upside down | 3 |
| Boost pad | the view gets wider for a moment | 6.2 |
| A crash | nothing: no shaking | |
| Reversing | swings round | 3 |
| X or Y | the chosen camera, anew; what a boost pad did is over | `raceTrackRestart` |
| Finish | stands still, draws back | 6.3 |

### 6.1 Loops (`LocalPlayer::update`)

In the step in which a wheel of the car is on surface 9 (the full loop, not the half one):

1. changing cameras is switched off, and the bumper camera goes into its loop mode: `UpDamp` is left out, so the picture turns with the car, and the eye is
   `0x266` higher along up;
2. it is faded in, by `0x1800` per second of the race clock (41 steps), and what was shown is faded out;
3. when no wheel has been on that surface for `0x333` (0.2 s), changing is possible again, loop mode ends, and it fades back by `0x20CD` per second
   (30 steps).

Between two cameras the game interpolates: the places and the directions linearly, forward made as long as 1 and the others put at right angles to it
(`mtxInterpolate43`); the fields of view by their weights. So for two thirds of a second the eye flies from behind the car to its front.

### 6.2 Boost pads (`CarPhysics::updateSurface`, `cameraManagerUpdateFov`)

In the step in which the boost sound begins, the field of view starts to grow by `0xA66` per step, until that is more than 9 degrees. In every step it
also shrinks by `0x10A`. That makes 16 steps up, to 9.4 degrees, and 2.4 seconds down. It holds for every camera.

### 6.3 Finish (`PullBackCamera`)

In the step of the finish the last picture is taken over as it is. After `0x19A` (7 steps) the eye moves back along the way it looks: in each step by a length
that grows by `0x14` until it is above `0x148`, and then shrinks by 4 to 0. That is 4.2 u in 1.7 s. It follows nobody: the car drives away.

This camera has a **field of view of its own, 55 degrees**, the value every camera has before it reads another. So in that step the picture gets
narrower at once.

After the bumper camera the own car is drawn again, since it is no longer the camera that counts most: the eye draws back through it.

## 7. The game's replay

After a race the game shows its recording (`RaceResultScreen::startReplay`), with the camera the player had chosen. SELECT does nothing
there: changing was switched off at the finish. The car is a recording then, and these are different:

- `Player::isInAir` says no for a recording (only `LocalPlayer::isInAir` asks the car's physics). So the camera follows also in jumps: no slow
  direction, no rise.
- The loop camera belongs to `LocalPlayer::update`, which is about the player's car: it stays away.
- Boost pads widen the view from the physics of the player's car, which is not there.
- There is no finish: the replay ends, or begins anew.
- A car that was put back by X is somewhere else in the next step. The camera does not start anew but comes after it.

Swinging round a car that reverses works from its speed, so it is the same.

## 8. Slips of the game, and what we do

1. If the car comes onto a loop again while the picture is still fading back, and more than half on board, the game takes the bumper for the
   player's choice and stays there afterwards. SELECT goes on from the real choice, so from the near camera the first press leads to the bumper again, and only
   the second one away from it. X or Y end it, too. We go back to the player's choice.
2. X or Y in a loop leaves the loop mode on, so that the bumper camera is 0.15 u higher, and without `UpDamp`, until the next loop is over. We end it.
3. The far camera's rise (section 4) does nothing. We leave it out, as the game's pictures do.
4. After a finish in a loop, `LocalPlayer::update` still ends the loop: 0.2 s after the car has left the surface, the game fades from the camera at the
   finish back to the car, and SELECT works again. A loop that the car reaches after the finish does the same. With us the camera at the finish stays.

**Ours, on purpose:**

- One choice for all environments.
- Behind a ghost with buttons, with what the camera does by itself switched on, it goes by the exact car and has watched the countdown, as for a driver. Otherwise it
  goes by the recording, as in the replay.
- A view that somebody has turned round a ghost by hand goes back to the game's on the way on board, and is not turned there.
- The rise of the near camera also goes on while another camera is shown.
- Behind a ghost that was put back at a checkpoint the camera starts anew, as while driving, and not as in the replay.
- Between two steps the picture may glide. Then the camera goes the same share of the way as the car does.
- **While the physics lab is open** ([physics-lab.md](../studio/physics-lab.md)) its arrows need a car: on board it is the near camera, and loops and the finish change nothing. A drive leads
  these cameras beside its own all the time (`Rigs`), so the lab can be opened and closed in the middle of a loop, and everything is as it was.

## 9. What was compared

**With the real game's numbers, step by step** (`tmds-session`, `cameras/game_tests.rs`). The emulator has written down the game's camera in every step of
four drives: StadiumB3 (a boost pad, a loop, long jumps, a finish in the air) with each of the three cameras, DesertC3 with the bumper's. Here
the same buttons are driven, as the app does it, and compared are the eye, the three directions, the field of view, its widening, how much is on board, and which
camera counts, all to the bit. So speed, jumps, loops, boost pads and the finish are found right, too.

| Way to the camera | Steps the same | Not |
|---|---|---|
| Somebody at the wheel | 9322 of 9453 | 131 |
| The moments that the sounds go by | 9453 of 9453 | |
| The same drive as a ghost with buttons, all switches on | 8745 of 8803 | 58 |

All that differ are steps 90 to 220 of the drive with the far camera, by at most 14 of 4096 u: what is left in the game from before the race (section 2). Given the same leftover, as
the moments are in this test, ours is the same there, too. In the last 10 steps of each log the game shows the replay already.

**With the game's own code** (`tmds-oracle`, `tests/cameras_vs_game.rs`). `Chase1Camera`, `Chase2Camera`, `CarMountedCamera`, `PullBackCamera`,
`CameraController`, the matrix functions, and `CameraManager` with its constructor, the order of SELECT, switching, fading, blending and the field of view are compiled from
the decompilation. The cars are those of all 270 medal ghosts, a third of them backwards, and 180 made-up ones that tumble about every axis; jumps,
loops, boost pads, changes of the camera and restarts come at made-up times, and every drive has a finish. In all **1 066 627 steps** matrix, field of view and
the question whether it is on board are the same to the bit, with each camera on each kind of drive: among them 98 000 steps in front of a car that reverses, 1451 loops
that begin while the picture still fades back from the one before, and 11 535 steps after a finish in a loop. Where the game slips (section 8) nothing is
compared. When the loop camera begins and ends, and what a restart does, is written in the test a second time (`LocalPlayer::update` is not compiled there).

**With pictures of the real game** (`tmds-app`, `tracks/camera_tests.rs`). 13 drives are driven again by their buttons, through all three cameras, and each picture is laid over ours, in
whole pixels of the DS. Of **1550 pictures** 1377 are at exactly the same place, and 171 are off by one pixel. In the other 2, which show almost nothing but
sky, only the clouds are elsewhere: how far the sky has turned depends on how long the game has been running. By the replay's rules (section 7) 642 are at the same place, and the others are up to 12 pixels off,
which is as far as the test looks.

**The step of the finish** is one after the finish time: the time is the clock before that step moves the car.
