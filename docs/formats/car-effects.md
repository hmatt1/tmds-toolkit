# What a car shows besides itself: lamps, tyre smoke, the widening view

From the decompilation (`src/overlay2/ov002_player_car.cpp`, `ov002_fine_smoke_emitter.cpp`, `ov002_camera_manager.cpp`, `src/car/local_player_update.cpp`), compared with pictures of the running game (5).
All of it hangs on what the car has done in the last steps. The game has it for the car that is driven (and in part for those of a network race), **never for a ghost** ([ghosts.md](ghosts.md) 5).

Implemented in `tmds-session/src/looks.rs` (what there is in a step), `tmds-app/src/tracks/garage.rs` (lamps) and `tmds-app/src/tracks/smoke.rs` (puffs).

## 1. Brake and reverse lamps

Which materials they are is in [cars.md](cars.md) 2.6. In every update (`LocalPlayer::update`, `:103-104`):

- **braking** = the brake's button is held in a forward gear, or the accelerator's in reverse gear;
- **reversing** = the gear is below 0.

**What counts is the button, not what the car makes of it.** Before "go" and after the finish the car gets neither pedal (`LocalPlayer::applyControls` puts 0 into a copy), but the lamps go by the buttons as they were
read: whoever holds the brake in the countdown has them lit. The same holds for the front tyres' smoke (2), after the finish.

A lamp that is on goes up by 3, one that is off down by 3, within its limits: brake 0 to 16 (Desert 10 to 23), reverse 0 to 24. The level is the lamp's alpha. Stadium has no reverse lamp.

**The car's own shadow darkens its lamps.** By the code a lamp is lit with its full colour, whatever light there is: `LampMaterial` sets all four colours of the material, emission as well. But its polygons have IDs of their own
(47 to 49) and are drawn before the car's shadow volume. A shadow spares only what has its own ID, 2, which the body has. So the body is not darkened by its own shadow and the lamps are: black at alpha 14 leaves 17/32 of
them. Where a lamp reaches out of the shadow volume it has its full brightness.

## 2. Tyre smoke

One emitter for each wheel, with room for **four puffs** (`FineSmokeEmitter`). It is on in an update in which its wheel touches the ground, and

- **front wheels:** the car brakes (1) and its speed forwards is above a limit;
- **rear wheels:** its speed sideways is above a limit, to either side.

| u/s | Forwards, for the front | Sideways, for the rear |
|---|---|---|
| Stadium | 36 | 10 |
| Desert | 44 | 12 |
| Rally | 38 | 20 |

(`PlayerCar::PlayerCar`, `:463`, `:571-581`; `playerCarUpdate`, `:782-787`. Two other conditions there, `unk_298` and `unk_2CB`, are never set.)

**A puff begins in every tenth update in which the emitter is on.** The count goes on where it stood when the emitter is off in between. It takes the place of the oldest of the four, whether that one is still
to be seen or not (`fineSmokeEmitterSpawn`).

**Going back with X, or to the start with Y,** hides all puffs at once (`playerCarResetParticles`). The emitters keep their counts, and the next puff takes the place that was next.

**Desert's wheels that the body lifts** would not smoke: a wheel on the side from which the car leans by more than `0x333` (0.2 rad) counts as in the air (`CarPhysics::updateWheels`). That cannot happen: the car's `BodyRollMax`
is 716 (0.175 rad). So it is not in our app.

- It begins near the wheel: at the wheel's middle, 0.25 u lower, plus a random place of -0.1 to 0.1 u in x and z and -0.15 to -0.05 u in y.
- It is a square that faces the camera, with the texture of `particles/finesmoke`. Its side is `205 + 197 n` / 4096 u in its n-th update, counting that in which it begins as the first: 0.1 u, then 2.9 u a second more.
- Its alpha is 21 at first and goes down by 1 in every third update; which ones is random. Below 2 it is gone, which is after about 58 updates.
- **It goes with the wheel**, but for a fortieth (`0x66` / 4096) of the car's way in each update, by which it stays behind.
- Its colour is the diffuse colour of the cars' light (config numbers 6 to 8, [tracks.md](tracks.md) 4.2), made so bright that its largest part is 1, times a random 0.93 to 0.99 for each part.
- It is not lit and not fogged, and has the polygon ID 10 + its place among the four. So puffs of different wheels with the same place do not add up where they overlap. It is drawn after the cars and before the pieces.

## 3. The widening view

When a wheel gets onto a boost pad that the car has not been on in the update before (`CarPhysics::updateSurface`, `src/car/car_physics.cpp:1563`), the view's angle begins to grow (`cameraManagerUpdateFov`), in the same update:

- by `0xA66` (0.65 degrees) in every update until it is more than `0x9000` (9 degrees), which takes 16 updates;
- meanwhile and afterwards it goes down by `0x10A` (0.065 degrees) in every update, to 0. That takes 2.3 seconds.

That is added to the angle of whatever camera there is. Another pad begins it anew from where it stands. Going back with X or Y ends it at once (`raceTrackRestart`).

## 4. In our app

- **For whoever drives, and for a ghost whose buttons are known**, all of it is what the game would show for that drive. Only the puffs' random places and colours are ours: the same step has always the same.
- **For a ghost without buttons it is estimated** from where the car was:
  - the speeds forwards and sideways and the boost pads as for the sounds ([race-sound.md](race-sound.md));
  - **reversing** when it moves backwards;
  - **braking** by the physics: from each record the car is moved on by one step without a pedal and by one with the brake, and which of the two is nearer to the next record counts, if two of three steps say so.
    **That is a guess, and not a good one** (5), so the lamps of these ghosts and the smoke of their front tyres are off until somebody switches on "Guessed braking, too".
- Lamps and smoke are the followed car's, or all cars'. Of all, at most 16 have them, those nearest to the followed one: the same limit as for sounds.
- **The widening view has no choice of whose:** there is only one picture, and it is the followed car's.
- **Where the cars glide between two steps** (slow motion, "Smoother picture") the view and the puffs do so, too, or the car would tremble in front of them. The lamps change step by step, as nothing moves with them.
- `effects.get` tells two things apart: how sure an effect is (`how`), and whether the game has it there at all (`in_the_game`): for a ghost it has none of this.
- The cars in a simple look have neither lamps nor wheels in the game's files where the game draws them ([cars.md](cars.md) 2.8); smoke is shown for them as well.

## 5. How sure this is

**Against the game's pictures** (`tracks/car_effects_tests.rs`): fifteen drives are driven here with the same buttons, and every picture before the finish is compared twice, with an effect and without it, in the
pixels that it changes.

| | Pictures in which it is to be seen | Nearer to the game's with it | Off, of 255: with it, without |
|---|---|---|---|
| Widening view | 275 | 261 | 21, 39 |
| Tyre smoke | 159 | 125 | 21, 28 |

- **The view** is right in every phase; most of the others are at its very beginning and end.
- **Smoke** begins at a random place in the game, so it can never be the same pixels. The limits in 2 are those of the code; with those of Stadium and Rally exchanged only 64 % of the pictures were nearer.

**The lamps** are compared by themselves (`the_lamps_are_the_games`). Three drives were made for it, with braking, reversing and braking in reverse, and the game was run twice for each: once as it is, and once with its lamps
taken out. The pixels that differ are the lamps'. There ours is compared with the game's, allowing for a camera that stands a few pixels off:

| | Pictures | Nearer to the game's than without lamps | Off, of 255: ours, without lamps |
|---|---|---|---|
| Desert, brake | 63 | 63 | 11, 23 |
| Desert, reverse gear | 68 | 67 | 13, 39 |
| Rally, brake | 47 | 47 | 11, 28 |
| Rally, reverse gear | 53 | 53 | 13, 36 |
| Stadium, brake | 27 | 18 | 11, 13 |

- **The shadow on the lamps is proven for Desert:** in six moments the game was drawn with and without the car's shadow. The brake lamp has 174 of 255 without it and 89 with it; all 518 pixels fit 17/32 to one step of the DS's
  colours. The same rule makes ours match with Rally's car, too; without it the lamps there are twice as bright as the game's.
  (An earlier version of this document went by the pictures and gave the lamp a made-up emission of 16 of 31. That is gone.)
- **Stadium's brake lamp** is small and red on red paint, so its pictures say little.
- **Not to be seen in any picture:** lamps before "go" and after the finish, and smoke and view after going back with X. These are from the code.

**Without buttons, against 90 drives of which we know them** (`guesses_against_the_truth`, `tmds-session/tests/heard_vs_game.rs`), found and wrongly shown, in parts of a hundred of what is there:

| | Stadium | Desert | Rally |
|---|---|---|---|
| Puffs behind, by updates | 80, 8 | 86, 8 | 90, 8 |
| Updates of braking | 11, 51 | 19, 80 | 33, 25 |
| Boost pads | 100, 0 | 100, 0 | 100, 0 |

Braking can hardly be seen: a car with gas and brake together loses almost no speed, and drivers do that to slide. Reversing hardly happens in these drives, so nothing is known about it.

## See-through cars (not from the game)

A ghost can be made see-through (`ghosts.set { opacity }`). The game has no such car, so this is ours (`tmds-app/src/cars/draw.rs`, `Glass`):

- It is drawn after everything else, the farthest car first, and so **after the last shadow**. A shadow leaves out whatever has been drawn over the ground before it: drawn earlier, such a car would leave a bright hole of its shape in the shadows
  of others.
- Each has **two polygon IDs of its own** (14 to 45), one for its body and one for its lamps. Two polygons with the same ID do not blend: of two such cars only the first would be seen. The smoke has 10 to 13, the lamps of whole cars 47 to 49.
- In the models a lamp comes before the body. That does no harm to a whole car, but here the body would lie over its lamps, so they are drawn again after it, and only from outside: nothing of such a car hides them from the other side.
- Its smoke is as strong as the car.
- It has no depth, so that everything is seen through it, until all but the driven lines is drawn. Then it writes its depth, or a line behind it would be painted over it. A line behind it shows only as much as one behind a hill does
  (*Through hills and walls*).

`tracks/glass_tests.rs` holds all of this in pictures.
