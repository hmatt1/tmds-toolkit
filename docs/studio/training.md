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
speedometer's whole number, which the game takes from how far the car was moved in the last update, not from `speed_m_per_s`), `steering` (1 is full left), `gear`, `wheels_touch`, `race_time_s`, `step` (the countdown from -181), `checkpoints`, `laps_left`, `respawns`,
`finish_time_s` (NaN before), and of the task `progress_m`, `gained_m`, `line_distance_m`, `next_checkpoint_m`. `Batch.FIELDS` has them all. Nothing here takes a range of steps yet; when it does, it is `first_step` and `last_step`, both included. 1 m is 1 u of the game, y is up. Numbers are `float32`, which holds the
game's positions and speeds exactly.

## 4. The task

**This will be replaced.** The owner has decided on 2026-12-23 that no ghost belongs in the task: the agent is to find the way by itself, with a lidar. The design is
[training-environment.md](training-environment.md); until it is built, what follows holds.

**The line.** Progress needs a way to follow: a list of points. For the 90 races it is a medal ghost's path (`line="gold"`), read from the visitor's ROM; for the made-up
track its middle; or the user's own points. It is taken anew at every metre. It goes through all laps, loops and jumps, because somebody drove it.

**Where a car is on the line** is searched only near the place where it was: from 10 m behind to 25 m ahead. So a loop, a crossing or the next lap, where
other parts of the line are close by, cannot confuse it. In a jump it is the nearest point as well.

**Progress** is that place in metres from the start, but **never beyond the next checkpoint that the race has not counted**. The race's own rules decide what counts
(`tmds_sim::Events`), so a shortcut past a checkpoint earns nothing until the car comes back. Where the line passes the checkpoints, lap by lap, is worked out once with
the race's own test; a line that misses one is refused. A checkpoint that counts puts the car at least at its place.

**Reward** of a decision: `0.1 x (progress now - progress before) + 10 at the finish`. So an episode's reward is the distance made good, wherever and however it was driven: going round in
circles or back and forth earns nothing. Discounting makes fast better than slow.

**That holds for the plain sum, not for the discounted one** that agents learn from: there, metres gained now count more than the same metres taken away later. With **Respawn** among the actions this can be
farmed: drive 100 m from a checkpoint in 5 s, press X, and again. With a discount of 0.99 each round is worth +2.35, and going on like this 4.4. Driving on is worth 13.3, so it only pays for an agent
that does not get past the next place; but that one it can keep there. `RESPAWN` is therefore not among the usual actions. Whoever adds it can give a reward that only counts progress beyond the farthest
place so far.

| | |
|---|---|
| Loops, jumps | nothing special |
| Laps | the line has them all, one after the other; the end of a lap is a checkpoint like others |
| Respawn (X), not among the usual actions | the car is put back and its progress with it: the reward is negative by that much. See above |
| Driving back | negative, the same metres forward again positive |

**The end.** `terminated`: finished; **lost**, more than 40 m from the line; or **stuck**, less than 2 m of new progress in 5 s. `truncated`: the time limit; or a
sixth near piece, where the simulation stops. `infos["end"]` says which.

The difference matters to whoever learns. After `terminated` comes nothing more: being stuck is a failure of the task, like being lost. `truncated` only cuts off: the car could have driven on, so what its last
observation (`final_obs`) is still worth belongs to the last reward. `examples/ppo.py` adds it, `gamma x value(final_obs)`; CleanRL's `ppo.py` treats both alike. The agent does not see how long it has been stuck, only
that it stands.

**An episode that has ended is over.** With `DISABLED`, and in the single environment, a step without a reset is an error (`ResetNeeded`), or a finished car would earn the 10 again and again.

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
`gained_m`, `reward`, `terminated`, `truncated`, and give back an array. An observation of another shape than `observation_space` says is an error.

- **A batch is of one moment.** What was read from it stays as it was. What was not read until the end of the step cannot be read later: an error, not the numbers of another moment.
- **In `SAME_STEP` the observation function is called twice** in a step in which episodes end: for the last observations, and again when those cars have begun anew. The second time only their rows are used.
- **A function that remembers** something of each car, such as its last observations, starts afresh for the cars in `batch.just_begun` and goes on for those in `batch.just_driven`. That is right in every mode; a test
  does it in all three.

## 5. Gymnasium

| Name | |
|---|---|
| `tmds/MadeUp-v1` | needs no game |
| `tmds/Race-v1` | `track="sta/easy/0"`, `rom=` or the variable `TMDS_ROM` |

Both with `gym.make` (one car) and `gym.make_vec` (`RaceVectorEnv`, through `vector_entry_point`). **The number behind v** goes up when the same seed and actions give
other numbers: physics (`SIM_VERSION`), observation, reward or end. A test pins a drive's checksum, so it cannot be forgotten.

**Autoreset:** all three modes of Gymnasium, named in `metadata["autoreset_mode"]`. `NEXT_STEP` is the default, as in Gymnasium, because all its wrappers know it. **`SAME_STEP`** is what
CleanRL's loop was written for: every step is a real one. `DISABLED` takes `reset(options={"reset_mask": mask})`, booleans, one for each car. In `SAME_STEP` the last observation is in `infos["final_obs"]`.

**Seeds.** The simulation has no chance in it, so without more every episode begins alike. With `random_start=n` the seed drives the first 0 to n decisions at random before the agent takes over; car `i` has
its own numbers, whatever the number of threads or cars.

Car `i` begins with the seed + `i`, as in Gymnasium's own vectors. So with 256 cars the seeds 1 and 2 share 255 of their 256 cars' chance. **Runs to be compared need seeds as far apart as there are cars;** `ppo.py --seed n` takes
`n x` the number of cars.

**Processes.** An environment has threads, and they do not survive a `fork`, the usual way of `multiprocessing` on Linux before Python 3.14. Make the environment inside the process that uses it, not before. There is little reason for it:
one `RaceVectorEnv` uses all cores by itself.

**Arrays.** They are allocated once and filled in Rust with the GIL released. `copy=True`, the default, gives a copy of the observations, as Gymnasium's own do and its checker
demands; `copy=False` gives the buffer itself, which the next step overwrites.

**CleanRL needs an environment of its own first:** it pins Gymnasium 0.29.1, `tmds-py` needs 1.1 or newer, and one Python environment cannot have both. So its files do not run beside `tmds_py` as they are. `ppo.py` there also reads
`infos["final_info"]` as 0.29 made it. The example is that file for Gymnasium 1, with the changes named at its top. It is under CleanRL's MIT licence, whose text is beside it in `LICENSE-CleanRL`.

## 6. Ghosts

Every car keeps its episode's buttons. `envs.save_ghost(path, i)` writes the last one that ended, also after a reset, as a `.ghost` file. The code is **`tmds-sim`'s**: `Drive`
drives the buttons again from the countdown on, `ghost::write_ghost_of_program` writes them. So the file is one like the app's own, with its check values, and opens there with **Add file**.
It is written only if driving again gives exactly the state that the agent's car was in, also for a try that did not finish. The file says that **a program drove**
([studio-ghost.md](../formats/studio-ghost.md) 2.3, part 2), always: `tmds_sim::ghost::Block::driven_by_program`. Ghosts of the made-up track can be written and checked, but the app cannot show them: it has no such track.

## 7. The made-up track

About 500 m with invented numbers and shapes, nothing of the game: six turns, one checkpoint, a finish. The road lies 0.125 m above the grass, so leaving it costs time but
is no end. It takes about 17 s.

## 8. Room for a GPU, without building for it

The environments talk to a backend with few functions (`seed`, `reset`, `decide`, `get`, `ghost`, `line`) and take `backend="cpu"`. Another one is an entry in `tmds_py.BACKENDS`. Nobody
sees the state's layout, only named fields. What decides whether one is worth it: [gpu-training.md](gpu-training.md).

## 9. Measured

Ryzen 9 9950X (16 cores, 32 threads), Windows 11, Python 3.12.9, Gymnasium 1.4.0, NumPy 2.5.5, PyTorch 2.16.0 on the processor, 2026-12-23. **The computer was busy:** other
programs took 40 to 50 % of it, so these are lower bounds.

**Speed,** millions of updates a second on `sta/easy/0`, the best of ten tries. To repeat: `cargo run --release -p tmds-py --example training_speed -- sta/easy/0` and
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

- **Python's own part** of a step is 5 to 8 microseconds for one car, more than half of the time, and about 50 for 4096 cars, 2 to 3 %. Most of the latter is the copy of the observations.
- One car alone is driven by the caller itself: handing it to another thread made it ten times slower.

**Learning,** `examples/ppo.py` with 256 cars, five seeds each, measured again on the same day after `stuck` had become an end of the task and running out of time was no longer counted as one. Two things are measured:

- **In the training** the agent still tries things out, and learns. *Finish* counts the last tenth of it. *Best* is the fastest of all its tries, about 8000 and 5400, on the track it trained on: also a matter of luck.
- **In the test** the finished agent drives 256 tries that it does not learn from, from other random starts (`test.csv`): once **with chance** in its actions, as in the training, and once always taking **the likeliest**.

| | Made-up, 2 million decisions | `sta/easy/0`, 3 laps, 14 checkpoints, 4 million |
|---|---|---|
| Gold medal | | 62.18 s |
| Training: 80 % finish after* | 1.15 to 1.28 million | 0.6 million, then fewer again |
| Training: finish at the end | 99 to 100 % | 83 to 93 % |
| Training: the middle one of those that finish | 16.8 to 17.8 s | 59.9 to 61.8 s |
| Training: best | 15.5 to 16.2 s | 56.5 to 57.2 s |
| **Test with chance: finish** | **98 to 100 %** | **84 to 96 %** |
| Test with chance: the middle one of those that finish | 16.9 to 17.5 s | 60.3 to 61.5 s |
| **Test, the likeliest: finish** | **100, 100, 93, 61 and 0.4 %** | **52 to 77 %** |
| Test, the likeliest: the middle one of those that finish | 16.2 to 17.3 s | 57.5 to 59.2 s |

*Ten rounds of 32 768 decisions together.

![Share of finished episodes and finish times over the training, five runs on each of two tracks](../images/training-curve.svg)

- **Beating gold says less than it seems.** The agent sees the path that the gold ghost drove, but not its speed or buttons: it has not found the way alone. Nor has it driven any other track.
- **Without chance the agent is faster, but finishes less often.** On the made-up track all of those that failed passed beside the one checkpoint, did not turn back, and were *stuck*: the agent of seed 5 did so in 255 of 256 tries. On the race
  most were *lost*, often at the same place, 1700 m from the start. Probably chance often corrected such mistakes in the training, so the agent did not learn to. Whoever shows an agent should use it as it was trained, or test it first.
- 2 million decisions took 16 to 21 s, 4 million 31 to 51 s, without the test, while other programs used about half of the processor.
- **What is poor:** on the race one try in ten does not finish even with chance, and the share swings on the way there. Driving faster first costs safety. The settings were not tuned.
- Four other races, **one seed each**, 4 million decisions:

| Track | Test with chance: finish, the middle one | Test, the likeliest | Best of the training | Gold | Bronze |
|---|---|---|---|---|---|
| `sta/easy/2`, with a loop | 90 %, 40.36 s | 95 %, 39.12 s | 37.47 s | 38.99 s | 47.26 s |
| `des/easy/0` | 73 %, 25.39 s | 97 %, 24.72 s | 24.37 s | 24.60 s | 29.25 s |
| `ral/easy/1` | 98 %, 19.03 s | 99.6 %, 18.03 s | 17.00 s | 19.90 s | 24.03 s |
| `sta/hard/0`, 2 laps | 92 %, 72.91 s | 96 %, 71.87 s | 68.63 s | 64.43 s | 73.87 s |

- **`stuck` as an end of the task** changed little: the shares and times are about those of before. The seeds are now also far enough apart (5).
- `tmds ghosts check` drove the best of all five trainings on `sta/easy/0` again: "these buttons give exactly this ghost".
- The same seed gives the same run: every number of table and test was equal in two runs, on both tracks.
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

Watching agents learn in the app (11); a second algorithm (R10.5); several tracks in one batch and starts in the middle of a track (R10.4); tracks of
your own from a save; rays; pixels; wheels for people without Rust.

## 11. Watching agents learn (R10.6): a design, nothing of it is built

**What one sees.** The track with up to 100 cars at once, all from the "go": tries of one *round* of the training (32 768 decisions, about 45 tries on `sta/easy/0`). Each car has the colour of its reward, on one scale for the whole training, so that the picture
changes colour as the agent gets better; a legend says what the colours mean. The best of the round is solid, with its name and its driven line; the others are see-through. A car whose try has ended stays where it is and fades: that is where
they fail. Below the timeline is a second slider, **Training**, from the first round to the last, with the share that finishes drawn along it. Moving it changes the cars and keeps the moment, so one can hold a bend and watch the rounds go by.
While the training runs, the slider follows the newest round until somebody moves it. All cars say that a program drove them (`driven_by_program`).

**How it gets there: files.** `ppo.py --watch` writes a folder, `runs/<name>/watch`:

| File | |
|---|---|
| `training.json` | once: version, track with its fingerprint, updates in a decision, how many decisions are planned |
| `rounds.jsonl` | one line for each round: number, decisions, seconds, how many finished, and its tries: file, reward, progress, end, time |
| `ghosts/<round>-<n>.ghost` | the tries, as in 6. Written under another name first and renamed; the line comes after them, so what a line names is whole |

- **Files and not a pipe,** because the training must not wait for a viewer, either side may start later or be started again, and the slider needs the past anyway. The app looks into the folder twice a second. The pipe of the scripting has one task here: a program
  can say `training.open { "path" }`. The website cannot watch a folder; there one adds a finished one, as files.
- **Which tries:** the best, and of the rest every n-th *begun*, not ended: short failures end more often and would crowd out the others. Not all: a race's ghost of a minute has up to 58 KiB and takes 4 ms to write, so all 5400 tries of a training on `sta/easy/0` are up to
  300 MiB and 21 s, half as long as the training itself. **20 a round** are up to 140 MiB and 9 s. The default should be measured, and the oldest rounds thinned out.
- **In the app** these cars are a layer of the view, not ghosts of the project: 2000 fit into a project, and a training must not make undo steps. The renderer draws 101 cars in 2.5 to 2.8 ms and 501 in 9 to 10 ms ([ghost-list.md](ghost-list.md)), so 100 are no problem.
  It keeps the rounds next to the slider in memory and reads the others when they are asked for.

**What has to come from `ghosts.import`.** **Keep these** takes the best, or all cars of a round, into the project, and there everything works that works with ghosts. For that it needs, as **one call and one undo step**:

1. A list: for each ghost `from`, `name`, `tags` and `colour`, up to the 500 that can be shown. The limit of 4 MiB holds for each file; for the call as a whole there has to be another one, 500 of these ghosts are 28 MiB, so `from: { "path" }` rather than base64.
2. One job with one answer: the new numbers in the order of the list. The track is asked for once.
3. All or nothing, with the places in the list that are wrong; or, if the caller says so, the good ones and a list of the others.
4. The undo takes all of them back in one step, also while the job is running.
5. `ghosts.list` and `ghosts.get` say `driven_by_program`, and the list shows it.

**In steps:** (1) `ppo.py --watch` and a small class in `tmds_py` that writes the folder, with a measurement of what it costs; (2) reading a finished folder, cars, colours and the slider; (3) live; (4) **Keep these**, once `ghosts.import` takes a list.

**To decide:** how many cars a round, 20 or all; whether **Training** is a view of its own or a page beside **Ghosts** (proposed: a page that is only there while a training is open); and whether the made-up track should be drawable in the app. Without that, nobody
can watch without the game.

## 12. All of it on the graphics card

Decided by the owner on 2026-12-23. An option beside the processor's version, for NVIDIA cards. Looked up that day: cuda-oxide 0.5.0 is still alpha, and the commit used here is its newest; it is tied to Rust 1.99.1. DLPack's header (1.4) says whose
stream counts: the one of the library that takes the data. Gymnasium's statistics wrapper is for NumPy only, and CleanRL's Isaac Gym example keeps its own in torch.

**Design**

- **One source.** `crates/tmds-py/src` splits a car's episode into `episode.rs`: plain numbers without a pointer, with everything that happens in a decision (physics, progress, reward, ends, random starts, beginning anew) and `observe`. The processor's
  `Cars` and the kernels call the same functions. What differs is where the buttons of an episode are written: a list there, a row of fixed length here.
- **Torch owns all memory.** Cars, buttons, observations, rewards and masks are torch tensors. A kernel gets their addresses and writes into them, so there is nothing to copy, to hand over or to free. The track is copied there once, as one block whose
  inner addresses are made right beforehand. **No managed memory:** what once froze program starts for up to 110 s does not exist any more.
- **Order.** Every kernel is started on torch's *current* stream of that moment, so it runs after what torch has put there and before what comes next. If the stream is another one than last time, it waits for the last one first.
- **Nothing is asked in between.** An `if any car has ended` would bring a number to the processor in every step. So in `SAME_STEP` the cars that begin anew are chosen by a mask on the card, in every step, and `infos` always has all its entries, with their masks.
- **What is handed out does not change:** every step writes into new tensors. With `copy=False` they are the same ones again.
- **Mistakes are loud, but may be late.** An action that does not exist is noted on the card and raised a few steps later. `DISABLED` has to ask in every step whether a car has ended, and does.
- **`backend="cuda"`** is the same `RaceVectorEnv`, with torch in the place of NumPy. The user's functions get torch tensors.
- **Ghosts.** Each car has three rows of buttons on the card: this episode, the one before, and its fastest finish so far. They are fetched when a file is written; the file is made on the processor, by driving again, as ever.

**What runs where**

| | With the kernels | `--cuda`, no kernels | `--no-cuda`, or no card |
|---|---|---|---|
| Physics, the race's rules, what the agent sees, rewards, ends, beginning anew | card | processor | processor |
| The network, the learning, the rollout's storage | card | card | processor |
| The log (once in an iteration), writing ghosts, the files | processor | processor | processor |

`examples/ppo.py` says at its start which one it is. Within an iteration it never waits for the card: with PyTorch's `set_sync_debug_mode("error")` it runs through, and an `if over.any()` put in on purpose is caught. PyTorch says itself that this mode does not
see every wait yet.

**Compared with the processor,** same seeds and actions, after every step (`tests/compare_cuda.py`): observations, rewards, both kinds of end, `infos`, last observations, and all that is in each car.

| Mode | Tracks | Whole cars | Finished | Lost | Stuck | Out of time | Refused | Different |
|---|---|---|---|---|---|---|---|---|
| `SameStep` | made-up and the 90 races | 3 498 768 | 320 | 4079 | 4179 | 1825 | 3 | **0** |
| `NextStep` | the same | 3 498 768 | 318 | 4167 | 4167 | 1789 | 0 | **0** |
| `Disabled` | the same | 3 934 752 | 342 | 4221 | 4152 | 1814 | 0 | **0** |

- Also reached: 472 times put back to a checkpoint, 33 225 to the start, 21 795 checkpoints, 532 laps; and 5870 ghosts, byte for byte the same.
- **Observations and rewards are 32-bit floats and equal to the last bit.** The physics is whole numbers. For the floats the kernels are built without fused products and sums (`CUDA_OXIDE_NO_FMA`), and every operation in them rounds as on the processor.
- One bit changed in one car's memory on the card is found in the same step. Kernels built *with* fused products and sums are found at the first observation.
- With `--no-cuda` a training gave the same numbers as before all this, in every column.
- **Not done:** a full training on the card with this task, because the task will be replaced. A short one runs.

**One's own functions** get tensors on the card. One that uses only operators and methods that both have works on both sides:

```python
def reward(cars):                              # numpy and torch
    return cars.reward - (cars.steps_in_air > 30) * cars.speed_m_per_s * 0.001
```

Others need their library's own calls, and what comes back must be a tensor on the card, else it is an error:

```python
def reward(cars):                              # numpy: np.where, np.linalg.norm, ...
    return np.where(cars.finish_time_s < 60, 20, cars.reward)

def reward(cars):                              # torch
    return torch.where(cars.finish_time_s < 60, 20.0, cars.reward)
```

The results can differ in the last bit: numpy makes 64 bits of `0.5 * (x > 3)`, torch 32.

**When a program ends:** after its end, an error, `os._exit`, Ctrl+C, Ctrl+Break and a kill it is gone within a second or so, and new programs start as always. Ctrl+Break is handed on as Ctrl+C: left to Windows, about one in five programs stayed until it was killed.

**Limits**

- **Cards:** the kernels are built for `sm_120a`, the RTX 50 series, and were tested on an RTX 5070 Ti. `--arch` builds for others from RTX 30 on: not tried. One card, the first.
- **Windows only** so far. To build them: Visual Studio 2022 with C++ and about 5 GB of tools in a git-ignored folder ([gpu-experiment.md](gpu-experiment.md)). To use them: the driver and PyTorch.
- **A young compiler,** tied to one version of Rust. So this is an option: the workspace, CI, the app and the usual installation know nothing of it. CI could build the kernels but has no card to run them.
- **`RaceEnv`,** the single car, stays on the processor.

**Where it should live** (recommended): stay outside the workspace, but in a folder of its own such as `cuda/`, no longer under `experiments/`, once the new task is on the card. Inside `crates/` cargo would mix up its workspace and cuda-oxide's.

**Licences** of what one would hand out, `_cuda.pyd`: our code, cuda-oxide's host library (Apache-2.0, its notice has to go with it), PyO3 (MIT or Apache-2.0). Nothing of the CUDA toolkit is in it: the kernels call no foreign function, and the driver's `nvcuda.dll` belongs to the driver. PyTorch
brings its own CUDA parts, under NVIDIA's terms.

**When the task changes,** kernels, streams, memory, modes and comparison stay as they are: they call `episode.rs` and `observe`, whatever is in them.
