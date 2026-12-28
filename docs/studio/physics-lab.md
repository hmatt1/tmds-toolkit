# The physics lab (M17, R9)

What happens to the car in one step of the race, shown in the picture and explained beside it. The rules themselves are in [physics.md](../formats/physics.md) and [collision.md](../formats/collision.md);
this is how they become something to look at.

**Part 1** (this document): the record of a step, overlays, *Explain this step*, stepping by steps and by stages. **Later:** graphs (R9.5), trying other numbers (R9.6), lessons (R9.7); 8 says where they fit in.

## 1. What is explained

**The step that led to the picture.** The picture at step *n* shows the car after update *n*; the lab tells how it got there from step *n* - 1. So going one step on always explains the move that was just seen.

| Whose | What there is | Said as |
|---|---|---|
| Whoever drives, also paused | everything | exact |
| A ghost with buttons that give exactly its drive; a run | everything | exact |
| A medal, or a ghost whose buttons do not fit | place, way it faces, speed, steering as recorded; which wheels touch what is **estimated** by feeling for the road from the recorded place | known, estimated, and a list of what is **unknown**: pedals, engine, grip, forces, crashes. With **Drive your own** beside it |

Nothing is made up for the last row. A force that is not known is not drawn.

## 2. The stages

The game's own code works a step out in stages ([physics.md](../formats/physics.md) 3, 7). These are the ones that can be stopped at. A few that change nothing anybody could see are part of the one before.

| | For people | The game's stages | What it tells |
|---|---|---|---|
| 1 | What the driver does | `restartKeys` | the pedals and the steering that act now: those of the step **before**, in a long jump those of this one. In the countdown and after the finish the pedals do nothing. Put back or not |
| 2 | What the wheels stand on | `updateSurface` | whose grip, drag and steering the car has, boost, speed trap, loop. For a wheel with nothing below it the game takes tarmac |
| 3 | Steering and engine | `updateSteeringAndThrottle` | steering, speed along and across the car, revolutions, gear, pull |
| 4 | The engine pushes | `applyDriveForce` | the push along the road, the grip lost by braking in a turn |
| 5 | Grip, brakes, gravity | `applyFrictionAndGravity` | how much grip is needed, and how much there is; brakes, drag, gravity |
| 6 | Turning and moving | `steerAndMove` | the turn, what a slide gives back, the new place, the edges of the world |
| 7 | In the air | `applyAirControl` | turning and slowing in a long jump |
| 8 | Wheels and walls | `updateContacts`, `clampCompression` | what each wheel touches and how deep, each corner that hit something, the bounce |
| 9 | Springs | `applySuspension` | what each spring pushes, the damping, the nose that drops |
| 10 | The result | `fixRow` to `setFinishTime` | all changes added up, the speed on the display, the clock |

**The order is the game's and can surprise:** the wheels feel for the road at the *new* place (8), and what they find reaches engine, grip and surface only in the *next* step (2 to 5). The crash itself (8) acts at once, and the springs (9) push by the new contacts. The lab says so where it matters.

**Speeds in a crash** are four different ones, and each has its own words: how fast the corner went straight into the obstacle; the car's speed before the hit and after it; and how far it came in this step, which is what the
display shows, and was before the hit. The arrow of the speed has its own number, that of the car after the step; where the display's is another one, a line says why.

## 3. Words and units

- **Lengths are metres, speeds m/s.** That is the game's own: its display turns its units into km/h by 3.6.
- **Forces are accelerations, in m/s².** The game gives the car no weight: it reckons directly with how much the speed changes. So there are no newtons, and an invented weight would be a lie. For beginners: *"An arrow
  shows how strongly something pulls at the car: how much faster it would be after a second of it."*
- The game's gravity is 38 to 45 m/s², more than four times the earth's. That is why jumps are short and grip is high.
- **Grip is one number for the whole car**, sideways only. The game knows no grip of a single wheel, and none that braking and steering share. So the sentence is *"The car slides sideways: it needs more grip than there
  is"*, and never one about a wheel.
- Every number is a whole number of 1/4096. The lab shows it rounded; the exact one (`raw`) is one click or one field away.

**No sentence says more than the game reckons.** Sentences are made from the numbers of the step by rules of ours in one file (`words.rs`). `word_tests.rs` has a made-up state for each case: both pedals, an engine that turns too fast, a
speed trap that has taken the pull, the countdown, after the finish, X, a long jump, nothing below a wheel, front wheels that still point the other way.

Beside the car, what would be a number of m/s² is said as something to imagine: *80 times the grip there is*, *26 km/h more in a second*.

## 4. How the simulation hands it out

`tmds_sim::step` takes an observer as a **type parameter** (`Trace`). With none (`&mut ()`) every report compiles to nothing. That exists since M10 and is not touched.

New is one module, `tmds-sim/src/record/`: `rules.rs` is a table with a line for each rule (inputs, the formula of each case and why it is that case, one sentence, the calculation), `build.rs` finds out which of them applied:

- **`StepRecord::of(world, before, buttons)`** runs **one step again from a copy** of the state, with an observer that keeps every stage's car and every reported value. The drive itself never knows.
- **`StepRecord::equations(world)`** gives the step as a list of `Equation`s. Each has a `Rule`, its inputs (name, value, unit, and **where it is from**: the car before the step, the car's numbers, the surface's, the track, a constant of the
  game, a button, or another equation), and the result that the simulation had.
- **`Equation::recompute()`** works the result out from the inputs alone, with the game's rounding.

**Tests** (`tmds-session/tests/record_vs_game.rs`, `tmds-sim/tests/record.rs`): in every step of all 206 traces of the real game (684 445 steps, 46 million equations of 105 rules), and of made-up drives and moments without a ROM, which have the other two rules, too: each
equation recomputed gives the simulation's number; an input that comes from another equation is that one's result; all changes of the velocity and of the turning add up to the whole change; every part of the car that rules use is explained
(`StepRecord::unexplained` is empty); and the record ends in the same state as the step, to the last bit.

**The formula that people read is tested by itself.** Recomputing says nothing about the text beside it. So the formulas have a fixed notation (`Equation::formula`), and `tmds-sim/tests/shown` reads them as text and works them out in plain
numbers, together with how far off the game's rounding can be. `tests/formulas.rs` and `record_vs_game.rs` hold against it:

- the formula of every equation, in all 206 traces and in the made-up moments, gives the simulation's number;
- the reasons (*because speed is below 2*) are true;
- one input after the other is changed, and the formula goes along with the calculation. An input that never matters is a mistake, or is named in the test with its reason;
- every case of every rule is counted. Cases that change nothing have no equation in a record; they are reached by changed inputs;
- each case is tested sharply at least once: an error of 2 % would be seen. Only the drag is too small in a single step for that;
- in the session the numbers under a formula, rounded as they are shown, give the result behind them (`word_tests.rs`).

**A ray that meets several triangles** takes the first one in the game's own order, which need not be the nearest. The rule says so.

**What proves that the normal path stays as fast:** the files with the step have no change at all (`git diff`); the machine code of the unobserved step is the same instruction for instruction before and after; `examples/speed.rs` was run
before and after, several times, with the spread.

**Cost of looking:** one more step and a list of about 70 equations. The step is looked into once per shown step and only while the lab is open; the equations are only made while the race stands.

**Getting to a moment:** whoever drives has all states already. For a ghost with buttons the session keeps one `Drive` of it: driven once up to where it is needed (1 to 4 ms per minute), then at most 60 steps from the nearest saved state. That is
the same for forward and back. Of a ghost without buttons it keeps which pieces were near after every 60th record.

## 5. The overlays

Each is a switch. They are drawn into the picture, so they are in videos later, too.

| Switch | At first | What |
|---|---|---|
| `forces` | on | an arrow for each cause, all in one scale: **1 m of arrow is 20 m/s²**. What is longer than 6 m (a crash) is cut and has a double head. Springs at their wheels, all else at the car's middle |
| `speed` | on | where the car goes (white) and where it looks (thin): the angle between them is the slide. 1 m is 10 m/s |
| `contacts` | on | a dot where each wheel's ray meets the road, green if it touches, grey if the road is out of reach; red where a corner hit, with the way it pushes back; and the triangles that were touched, filled |
| `grip` | on | a bar over the car, across it: its half length is the grip there is, filled as far as it is needed, red beyond. More than twice the grip is cut there, with two heads, as on an arrow |
| `collision` | off | the shapes that can be hit now, as the game sees them: simpler than the picture |
| `surface` | off | the same shapes filled, by surface |
| `checkpoints` | off | checkpoint and finish planes: orange while they count, grey when not. For a ghost without buttons all are orange |
| `hit_lines` | off | every line that the car felt with in this step ([physics.md](../formats/physics.md) 7.7): to the corners of the body orange, and red from where one met something; down through the wheels green or grey, with how far the spring is pressed; violet those of a loop and of the roof. Of a ghost without buttons only the wheels' are drawn, and the key says so: which others there were depends on the step before |

- **Readable in motion:** arrows are drawn over everything, as thick on the screen near and far, with a dark rim, in colours that differ in brightness as well. A key with names and colours is always there. While the race stands each arrow has its name
  and number as well; where names would cover each other, as from behind, only the largest has. The key has all of them.
- **By stage:** with a stage chosen, only what the stages so far have done is drawn, that stage's own at full strength, and the car stands where it stands then.
- `gpu.rs` has filled triangles for overlays, beside its lines ([render.md](../render.md)).
- The arrow **Slowing** is what the game takes away along the car: the brakes, the engine without gas, and turned front wheels. So it is there without the brake, too.
- **The endless ground** beside the track has no triangles, so it is not drawn by `collision` or `surface`. And only the front of a triangle can be hit. The panel says both while one of the two is on.
- **In a part of a step** the car and the arrows are as that part leaves them. Clock, display, camera, lamps, smoke and the roll of the wheels belong to the end of the step; the panel says so.

## 6. The panel

```
+--------------------------------------+-----------------------------+
| -- Where it goes   156 km/h          | This step  [Close]          |
| -- Engine          38.3              | Your drive  exact           |
| -- Grip            27.0              | [< Step][Step >]  Step 3481 |
|  ...  1 m of arrow is 20 m/s²        | | You are looking back. ... |
|                                      | | [To the end]              |
|     <<[red##yellow|grey]             | | [Drive on from here]      |
|               /                      | The car slides sideways: it |
|      grip <--[car]--> engine         | needs more grip than there  |
|                | \                   | is.                         |
|                v  \ where it goes    | Shown in the picture        |
|             gravity                  | [x] Forces [x] Speed ...    |
|                                      | --------------------------- |
|      Looking back. Your drive        | [> What the game works out] |
|      waits at its end.               |                             |
+--------------------------------------+-----------------------------+
| the bar, or the buttons of whoever drives                          |
+--------------------------------------------------------------------+
```

- **Sentences first**, and at first only those and the switches. On top the two to four that matter in this step (a crash before a landing before a slide before the rest).
- **What the game works out** opens the ten parts, with a line for each and the buttons to go by parts. A part opens to its rules in words, and *Formulas* adds the formula, why it is that one, the same with this step's numbers, and for each number
  where it is from. Closed again, the picture shows the whole step.
- **How the car feels the track** (`feels.rs`) explains what stands behind all parts, for whoever wonders why a wheel is in the road: lines and no box; wheels as springs, drawn beside a real car's with this step's deepest wheel; what a hit of the body
  costs; what is different in a loop, upside down and at checkpoints. Its lengths are the car's own numbers. It is there for medals, too.
- It stands in place of the track's details, at the right; whoever drives has it beside the picture. **Not on phones** ([requirements.md](requirements.md), decision 4).
- **Looking back never changes a drive.** The lab goes through the steps of this attempt that have been driven, and no further. The picture is that moment with all that belongs to it (clock, speed, laps, splits, camera, lamps, smoke, the ghosts), and
  says that the drive waits at its end. Resume, or a driving key, goes on from that end. After the finish it is the same: the result stays, and comes back with the end. Only *Drive on from here* cuts; it says how many steps go, and holds a finished drive first. *Back 2 s* looks two seconds further back meanwhile.
- In a paused drive the mouse turns the camera round the car, as for a ghost; when the drive goes on, it is the game's camera again.
- **The car is always in the picture.** While the lab is open the camera is behind it, near or far, also for whoever has chosen the view on board, in the middle of a loop and after the finish. Closed, everything is as it was
  ([cameras.md](../formats/cameras.md) 8). Where there is no room for the lab, as on a phone, it changes nothing.
- While the race runs there are no sentences: nobody could read them.

## 7. The commands

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `physics.open`, `physics.close` | V | | the lab of the followed ghost, or of whoever drives |
| `physics.set_overlays` | V | `forces`?, `speed`?, `contacts`?, `collision`?, `surface`?, `grip`?, `checkpoints`?, `hit_lines`? | `null`: as at first |
| `physics.step` | V | `steps` | another whole step. Of a ghost that is `playback.step`. One's own drive is only looked into: it stays as it is, and the answer has `waits_at_step`, its end |
| `physics.step_stages` | V | `stages` | on or back by so many stages; past the last one it goes to the next step, as `physics.step` does |
| `drive.from_here` | V | | the only one that cuts: forgets what was driven after the step that is looked at. A finished drive of the person's is held first (`drive.keep_last`) |
| `physics.get_step` | Q | `ghost`?, `at`? | the car: place, speeds, steering, gear, wheels, grip, forces; `how`: `exact` or `estimated`, and `unknown` with what is. After the last record of a medal `has_ended`, and its speeds are `null`, not 0 |
| `physics.explain` | Q | `ghost`?, `at`?, `stage`? | the sentences and the equations with formula, numbers and `why` it is that case; each value with `unit`, `value`, `raw` and `from` |

Units are in the names: `speed_m_per_s`, `acceleration_m_per_s2`, `position_m`. In `physics.explain`, where values are listed, the unit is a field (`m_per_s`).

**Choices of the person** that are there the next time ([library.md](library.md) 7.6): `physics.open`, the eight switches as `physics.forces` and so on, and `tracks.physics_parts`, `tracks.physics_formulas` and `tracks.physics_feels`.

## 8. Room for later

- **Graphs (R9.5):** `Rule` and part name a value for good, so a graph is one of them over many records.
- **Trying (R9.6):** a record takes any `World`; `CarModel::modified` makes one. The panel's title has room for *not the game's physics*.
- **Lessons (R9.7):** lists of the commands above.
