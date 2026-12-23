# Training agents: `tmds-py`

Design for M20 (R10), written 2026-12-23 against Gymnasium 1.4.0, CleanRL's `ppo.py` of that day (which pins Gymnasium 0.29.1), PyO3 0.30 and
maturin 1.17. For users there is [training.md](../training.md). What was measured, and what differs from the plan, is in 9.

## 0. In short

- `tmds-sim` gets `step_batch`: many cars, all cores, the same result for any number of threads.
- `crates/tmds-py` is one crate with two faces. **Its Rust** has the line along the track, progress, observations, rewards and episodes, and is tested
  without Python. **Its Python** (package `tmds_py`, cargo feature `python`) is a thin layer on it. So CI needs no Python.
- Two ways in: `Sim`, plain cars without any idea of a task; and Gymnasium environments, single and vector.
- Python is called once per batch and step. What the task is (observation, reward, end) can be replaced by functions over the whole batch.
- It rests on `tmds-sim` and `tmds-core` only.

## 1. The batch

`tmds_sim::step_batch(worlds, states, buttons, results)` is one update of every car. `Worlds` says which car drives on which track. Cars share nothing but
the tracks, which nobody changes, so threads cannot change a result; a test compares 1, 3 and 16 threads with single steps. `Sim` rests on it. The
environments call `tmds_sim::step` for each car themselves, with all updates of a decision, reward and observation in one go, so threads are woken once per decision.

Threads come from [rayon](https://github.com/rayon-rs/rayon) (MIT or Apache-2.0), behind the feature `parallel`, off by default: the website does not get it. Without it the same
functions run on one thread. Starting threads anew for each call would cost more than 256 cars take.

## 2. `Sim`

| | |
|---|---|
| `Sim(track, cars, rom, threads)` | `track`: `made-up`, or one of the game's, like `sta/easy/0`, with the visitor's own ROM, read at run time |
| `step(buttons, updates=1)` | One `uint16` for each car, the console's bits (`tmds_py.Buttons`) |
| `get(name)` | One field of all cars as an array, by its name with its unit (3) |
| `state()`, `set_state(words, cars)` | The whole state as `int32`, in the order of [studio-ghost.md](../formats/studio-ghost.md) 2.7, which never changes. What is set is checked |
| `save()`, `restore(saved)`, `copy()` | Quick and exact, without looking inside |
| `reset(cars)` | To the start, before the countdown |

## 3. Names and units

As in the commands ([commands.md](commands.md)): `position_m`, `velocity_m_per_s`, `forward`, `up`, `left`, `spin_rad_per_s`, `speed_m_per_s`, `kmh` (the
speedometer's whole number), `steering` (1 is full left), `gear`, `wheels_touch`, `race_time_s`, `step` (the countdown from -181), `checkpoints`, `laps_left`, `respawns`,
`finish_time_s` (NaN before), and of the task `progress_m`, `gained_m`, `line_distance_m`, `next_checkpoint_m`. `Batch.FIELDS` has them all. 1 m is 1 u of the game, y is up. Numbers are `float32`, which holds the
game's positions and speeds exactly.

## 4. The task

**The line.** Progress needs a way to follow: a list of points. For the 90 races it is a medal ghost's path (`line="gold"`), read from the visitor's ROM; for the made-up
track its middle; or the user's own points. It is taken anew at every metre. It goes through all laps, loops and jumps, because somebody drove it.

**Where a car is on the line** is searched only near the place where it was: from 10 m behind to 25 m ahead. So a loop, a crossing or the next lap, where
other parts of the line are close by, cannot confuse it. In a jump it is the nearest point as well.

**Progress** is that place in metres from the start, but **never beyond the next checkpoint that the race has not counted**. The race's own rules decide what counts
(`tmds_sim::Events`), so a shortcut past a checkpoint earns nothing until the car comes back. Where the line passes the checkpoints, lap by lap, is worked out once with
the race's own test; a line that misses one is refused. A checkpoint that counts puts the car at least at its place.

**Reward** of a decision: `0.1 x (progress now - progress before) + 10 at the finish`. So an episode's reward is the distance made good, wherever and however it was driven: going round in
circles or back and forth earns nothing. Discounting makes fast better than slow.

| | |
|---|---|
| Loops, jumps | nothing special |
| Laps | the line has them all, one after the other; the end of a lap is a checkpoint like others |
| Respawn (X) | the car is put back and its progress with it: the reward is negative by that much |
| Driving back | negative, the same metres forward again positive |

**The end.** `terminated`: finished, or **lost**, more than 40 m from the line. `truncated`: the time limit; **stuck**, less than 2 m of new progress in 5 s; or a
sixth near piece, where the simulation stops. `infos["end"]` says which.

**A decision** holds its buttons for 4 updates, 15 decisions a second. Episodes begin at the "go"; the countdown has been driven once and is copied.

**Actions:** `Discrete(9)`: gas, nothing or brake, each with left, straight or right. Any other list of buttons can be given, with `respawn`, `down` for the air or gas and brake together.

**Observation:** 57 `float32`, about -1 to 1, all as seen from the car, so that it does not matter where on the map it is.

| | Numbers |
|---|---|
| Velocity forward, left, up / 50 m/s; spin / 5 rad/s | 6 |
| Which way is up; | 3 |
| Wheels that touch; time in the air | 5 |
| Steering, slowed steering, lost grip, gear / 5, pull factor, on a trap | 6 |
| The line at 0 m: where it is, / 10 m, and its direction | 6 |
| The line 5, 10, 15, 20, 30, 40, 55, 70, 90, 110 m ahead, each / its distance | 30 |
| Way to the next checkpoint / 100 m | 1 |

An agent therefore knows the way, like a person who has driven the track. **Rays to the road's edge** are not in it: see 9.

**Replacing it.** `observation=`, `reward=` and `end=` take functions over the whole batch. They get a `Batch` with every field of 3 for the moment after the decision, before any reset, plus
`gained_m`, `reward`, `terminated`, `truncated`, and give back an array.

## 5. Gymnasium

| Name | |
|---|---|
| `tmds/MadeUp-v1` | needs no game |
| `tmds/Race-v1` | `track="sta/easy/0"`, `rom=` or the variable `TMDS_ROM` |

Both with `gym.make` (one car) and `gym.make_vec` (`RaceVectorEnv`, through `vector_entry_point`). **The number behind v** goes up when the same seed and actions give
other numbers: physics (`SIM_VERSION`), observation, reward or end. A test pins a drive's checksum, so it cannot be forgotten.

**Autoreset:** all three modes of Gymnasium, named in `metadata["autoreset_mode"]`. `NEXT_STEP` is the default, as in Gymnasium, because all its wrappers know it. **`SAME_STEP`** is what
CleanRL's loop was written for: every step is a real one. `DISABLED` takes `reset(options={"reset_mask": mask})`. In `SAME_STEP` the last observation is in `infos["final_obs"]`.

**Seeds.** The simulation has no chance in it, so without more every episode begins alike. With `random_start=n` the seed drives the first 0 to n decisions at random before the agent takes over; car `i` has
its own numbers, whatever the number of threads or cars.

**Arrays.** They are allocated once and filled in Rust with the GIL released. `copy=True`, the default, gives a copy of the observations, as Gymnasium's own do and its checker
demands; `copy=False` gives the buffer itself, which the next step overwrites.

**CleanRL.** `ppo.py` there reads `infos["final_info"]` as Gymnasium 0.29 made it. The example is that file with this environment, the episode's
statistics from `infos["episode"]`, and nothing else moved.

## 6. Ghosts

Every car keeps its episode's buttons. `envs.save_ghost(path, i)` writes the last one that ended, also after a reset, as a `.ghost` file. The code is **`tmds-sim`'s**: `Drive`
drives the buttons again from the countdown on, `ghost::write_ghost` writes them. So the file is one like the app's own, with its check values, and opens there with **Add file**.
A test compares its finish time with the one the agent saw. Ghosts of the made-up track can be written and checked, but the app cannot show them: it has no such track.

## 7. The made-up track

About 500 m with invented numbers and shapes, nothing of the game: six turns, one checkpoint, a finish. The road lies 0.125 m above the grass, so leaving it costs time but
is no end. It takes about 17 s.

## 8. Room for a GPU, without building for it

The environments talk to a backend with few functions (`seed`, `reset`, `decide`, `get`, `ghost`, `line`) and take `backend="cpu"`. Another one is an entry in `tmds_py.BACKENDS`. Nobody
sees the state's layout, only named fields. What decides whether one is worth it: [gpu-training.md](gpu-training.md).

## 9. Measured

Ryzen 9 9950X (16 cores, 32 threads), Windows 11, Python 3.12.9, Gymnasium 1.4.0, NumPy 2.5.5, PyTorch 2.16.0 on the processor, 2026-12-23. **The computer was busy:** other
programs took 40 to 50 % of it, so these are lower bounds.

**Speed,** millions of updates a second on `sta/easy/0`, the best of ten tries. To repeat: `cargo run --release -p tmds-py --example speed -- sta/easy/0` and
`python examples/speed.py sta/easy/0`.

| Cars | Threads | Rust: `step_batch` | Rust: with reward and observation | Python: environment | Python: own reward |
|---|---|---|---|---|---|
| 1 | 1 | 1.50 | 0.95 | 0.42 | 0.40 |
| 256 | 1 | 1.16 | 1.01 | 0.83 | 0.88 |
| 256 | 16 | 3.84 | 5.33 | 4.56 | 4.04 |
| 4096 | 1 | 1.69 | 1.48 | 0.85 | 0.76 |
| 4096 | 8 | 6.97 | 7.45 | 4.72 | 4.96 |
| 4096 | 16 | 8.99 | 9.56 | 8.21 | 8.26 |
| 4096 | 32 | 9.80 | 12.03 | 9.51 | 7.72 |

- **Python's own part** of a step is 5 microseconds for one car, half of the time, and about 50 for 4096 cars, 2 to 3 %. Most of the latter is the copy of the observations.
- One car alone is driven by the caller itself: handing it to another thread made it ten times slower.

**Learning,** `examples/ppo.py` with 256 cars, five seeds each. `finish` counts the last tenth of the training, while the agent still tries things out.

| Track | Decisions | 80 % finish after* | At the end | Finish time, the middle one | Best | Gold medal |
|---|---|---|---|---|---|---|
| Made-up | 2 million | 1.1 to 1.3 million | 99 to 100 % | 17.1 to 17.3 s | | |
| `sta/easy/0`, 3 laps, 14 checkpoints | 4 million | 0.6 to 0.8 million, then fewer again | **83 to 92 %** | 60.8 to 61.3 s | 56.6 to 57.3 s | 62.18 s |

*Ten rounds of 32 768 decisions together.

![Share of finished episodes and finish times over the training, five runs on each of two tracks](../images/training-curve.svg)

- 2 million decisions took 30 s, 4 million 44 s, when nobody else used the processor; up to six times as long when somebody did.
- **What is poor:** on the race one episode in ten still does not finish, and the share swings on the way there. Driving faster first costs safety. The settings were not tuned.
- Four other races, **one seed each**, 4 million decisions:

| Track | Finish at the end** | Best | Gold | Bronze |
|---|---|---|---|---|
| `sta/easy/2`, with a loop | 85 % | 37.25 s | 38.99 s | 47.26 s |
| `des/easy/0` | 80 % | 24.14 s | 24.60 s | 29.25 s |
| `ral/easy/1` | 100 % | 16.77 s | 19.90 s | 24.03 s |
| `sta/hard/0`, 2 laps | 91 % | 68.48 s | 64.43 s | 73.87 s |

**The last round only.

- *Best* is the fastest of all episodes of a training, so also a matter of luck. `tmds ghosts check` drove that of `sta/easy/0`, seed 1, again: 0:56.92, "these buttons give exactly this ghost".
- The same seed gives the same run: every number of the table was equal in two runs, on both tracks.
- To repeat: `python examples/ppo.py --seed 1`, and `python examples/ppo.py --env-id tmds/Race-v1 --track sta/easy/0 --total-timesteps 4000000 --seed 1`; the picture:
  `examples/curve.py`.

**A GPU version is not worth it now.** The environment took 10 to 12 % of the training's time (12.6 of 108.6 s with 256 cars, 2.5 of 24.0 s with 1024). With a simulation that takes no time at all, training would be 1.1
times faster; [gpu-training.md](gpu-training.md) asks for 1.5. This holds for a small network on the processor.

**Rays:** ten more cost as much as one update, 1.3 microseconds, a quarter of a decision. They see only the up to five pieces near the car, which is not the road's edge ahead. So the
observation has none, and the agent learns without.

**What changed on the way**

- A bronze or silver ghost hits walls and backs up now and then; there its line lies on itself. Progress survives it, but `gold` is the default. One silver ghost, that of
  `ral/extreme/0`, is damaged ([ghosts.md](../formats/ghosts.md) 3.4) and is refused as a line. All others lead through every checkpoint and lap.
- CleanRL's loop needs only the changes that its file names at the top.

## 10. Later

Watching agents learn in the app and `ghosts.import` with a list (R10.6); a second algorithm (R10.5); several tracks in one batch and starts in the middle of a track (R10.4); tracks of
your own from a save; rays; pixels; wheels for people without Rust.
