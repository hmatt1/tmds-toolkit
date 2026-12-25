# Training agents: `tmds-py`

Design for M20 (R10), written 2026-12-23 against Gymnasium 1.4.0, CleanRL's `ppo.py` of that day (which pins Gymnasium 0.29.1), PyO3 0.30 and
maturin 1.17. For users there is [training.md](../training.md). **Since milestone A1** the environment is put together from parts and no ghost is in it any more: 3 to 5. Why it is as it is: [training-environment.md](training-environment.md). What was measured is in 9.

## 0. In short

- `tmds-sim` gets `step_batch`: many cars, all cores, the same result for any number of threads.
- `crates/tmds-py` is one crate with two faces. **Its Rust** has the parts, the distances over the track, the lidar and the tries, and is tested
  without Python. **Its Python** (package `tmds_py`, cargo feature `python`) is a thin layer on it. So CI needs no Python.
- Two ways in: `Sim`, plain cars without any idea of a task; and Gymnasium environments, single and vector.
- Python is called once per batch and step. What an agent sees, is paid for, and when a try ends is picked from a list, or added as functions over the whole batch.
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
`finish_time_s` (NaN before), and of the task `to_finish_m`, `gained_m`, `driven_m`, `to_checkpoint_m`, `on_track`, `crashed`, `try_s`, `took_s`, `began` and others. `Batch.FIELDS` has them all, explained below. `left` is always the side; how far it still is to drive is `to_finish_m` everywhere (only the simulation's `laps_left` keeps its old name). Nothing here takes a range of steps yet; when it does, it is `first_step` and `last_step`, both included. 1 m is 1 u of the game, y is up. Numbers are `float32`, which holds the
game's positions and speeds exactly.

**What a function of one's own can read** (`Batch.FIELDS`), one value for each car unless said otherwise. Directions are of the world, with y up; multiplied with `forward`, `left` or `up` and added up they are the car's own.

| Field | |
|---|---|
| `position_m`, `velocity_m_per_s`, `spin_rad_per_s` | 3 numbers each |
| `forward`, `up`, `left` | the car's axes, 3 numbers each of length 1 |
| `speed_m_per_s`, `kmh`, `steering`, `gear` | the physics' speed; the speedometer's; -1 (right) to 1 (left); the gear |
| `wheels_touch`, `steps_in_air`, `upside_down` | 4 truths; steps of the game since the last touch; on its roof |
| `race_time_s`, `step`, `started`, `finished`, `stopped`, `finish_time_s`, `best_time_s` | the race's clock; steps since the "go"; the last is the best finish of this car so far |
| `checkpoints`, `laps_left`, `respawns` | what the race has counted |
| `to_finish_m`, `to_checkpoint_m` | metres still to drive; the way to the middle of the next checkpoint as the crow flies, 3 numbers. *These come from the distances, as do the next three* |
| `gained_m`, `unsettled_m`, `on_track` | made good in this decision; what of it is still open; on a piece of the track |
| `driven_m`, `crashed`, `counted` | in this decision: metres driven; a hit that `crash` pays for; checkpoints and laps that count |
| `try_s`, `took_s`, `decisions`, `pressed`, `began`, `back_at_start` | seconds of the try and of this decision; decisions so far; the last action, -1 for none; how the try began; whether the agent has gone back to where all begin |

Besides them there are `paid`, by the terms' names, `end`, `just_begun` and `just_driven` (4).

## 4. The kit

`make(name or file, sees=, critic_sees=, pays=, ends=, starts=, tracks=, actions=, decision_steps=, look_ahead_s=, distances=, flat=, seed=, own=)`. What is not given is as in the ready-made set. `make`, `gym.make_vec` and `RaceVectorEnv` are the same thing, with 256 cars unless told otherwise; only `gym.make_vec` has Gymnasium's own usual number, 1.

**The one list of our parts** is `CATALOGUE` in `crates/tmds-py/src/kit.rs`: name, settings with their usual values, words, and for senses what of it no player could know. Python makes `sees`, `pays` and `ends` from it, and the tests go through it. A new part of ours is an entry there and its lines in `observe.rs` or `episode.rs`;
both processors then have it.

**What it sees.** `float32`, from -5 to 5, as a dictionary in the list's order, or with `flat=True` one row; `envs.layout` says which numbers are what, and `layout.split(row)` takes a row apart. That one row of 32-bit floats is promised for senses that are numbers, as all are today; the pictures of A9 will not be in it. `last=4` on any part puts its last four moments in front, the newest first; a new try fills all with its first.

| Part | Shape | What of it no player could know | |
|---|---|---|---|
| `car` | 20 | **lost grip, pull of the engine** | velocity forward, left, up / 50 m/s; spin / 5 rad/s; how high each axis of the car points; wheels that touch; time in the air / 1 s; steering, slowed steering, lost grip, pull factor, gear / 5, on a trap |
| `pressed` | last x actions | nothing | a 1 at what was done, the newest first; all 0 before the first decision |
| `compass` | 4 | **which checkpoint to take next,** where several count: that order comes from the distances | direction to the middle of the next checkpoint as seen from the car, and how far / 200 m, at most 3. As the crow flies |
| `lidar` | heights x rays x 1 to 3 | nothing, but no player measures so well | `1 / (1 + metres / 20)`, 0 for nothing within `far_m`; with `slope` how the thing hit lies to the car, with `surface` its kind / 10 |
| `road` | 5 x 3 | where the road leads, behind bends as well | places 10, 20, 40, 70 and 110 m on along the distances' way, as seen from the car, each / its metres. In the air it goes on from where the car took off; behind the next checkpoint towards the one after it |
| `to_finish` | 1 | all of it | metres to the finish over the track, all laps, / 1000 |
| `everything` | 44 and one for each checkpoint and finish, so it is for one track | place, distance, which checkpoints count, clocks | `car`; place, axes, velocity in the world; clock; `to_finish`; laps; **the clocks of the ends**, 0 to 1; respawns; which checkpoints still count |

- **The lidar's rays** meet all collision triangles of the track and the ground, through a tree of boxes (`tree.rs`): not only the up to five pieces that the physics knows. They begin 0.8 m above the car and turn with it, because in a loop "level" means nothing. The formula has no `exp`, since that is not rounded alike everywhere.
- **`critic_sees`** is what a critic sees *instead* of the agent's senses, in `infos["critic"]` and `infos["final_critic"]`. Without it a critic sees what the agent does.

**What it is paid for.** Each term by itself is in `infos["paid"]`, its sum over a try in `infos["earned"]`.

| Part | |
|---|---|
| `closer(per_m=0.1)` | metres made good, negative when lost. At once never more than a car can drive in a decision (150 m/s); **the rest is settled in the next ones,** so the sum is the way made good. A loss that is still open when the try ends is settled at once; were it dropped, falling 400 m and driving them again would pay. A gain that is still open is only paid in full at the finish: elsewhere it would reward a jump in the distances |
| `finish(points=10)`, `checkpoint(points=1)` | laps count like checkpoints. **Each once in a try,** also when the car begins again with `RESTART` |
| `time(per_s=-0.1)`, `speed(per_m=0.01)` | `speed` is for metres driven, not for being put back |
| `crash(points=-0.5, over_m_per_s=5)` | for a decision in which the body hit something harder than that |

`closer(shaped=1)` is the form `before - gamma x now`, which no loop can cheat; but with 1700 m left it pays 1.7 for every decision spent standing. `RESPAWN` and `RESTART` are not among the usual actions, because with a discount an agent can earn the same metres again and again; whoever adds one gets a warning. So does `speed` without `closer`,
`time` without either where a try can fail, and `time` or `crash` above 0, which pay for what they should cost.

**A test drives bad habits by script** on the made-up track, for each ready-made set: standing, circling, to and fro, letting oneself be put back or beginning again and again, stopping or leaving the road just before the finish. None earns as much as finishing, neither plainly nor discounted.

**When a try ends.** `finished` always; `stuck(seconds=5, metres=2)`, `off_track(seconds=2)` and `upside_down(seconds=2)` are failures of the task, `terminated`. `time_limit(seconds=120)` and `refused`, a sixth near piece, where the simulation stops, only cut it off, `truncated`: the car could have driven on, so what its last moment is still worth belongs to the
last reward. `infos["end"]` says which, as a number; `envs.end_name(number)` is its name, also of an end of one's own. **`final_obs`** is there in every mode.

**Time is in seconds,** the discount too: `look_ahead_s=7`, and `envs.gamma` follows from it and from how long a decision lasts, `decision_steps`, from 1 step of the game on. `infos["took_s"]` says how long it was.

**How a try begins** is kept with it (`infos["began"]`), since it decides what may become of it:
- `starts.countdown(vary_s=0.7)`: at the "go"; then for up to so long buttons at random, by the seed: from 1 to 10 stretches of 4 steps, each with one of the nine usual actions. **That does not depend on what the agent can do or how often it decides.** Two cars can begin alike by chance; in the test they never do.
- `starts.run(file, at_s, vary_s)`: at a moment of a drive that has its buttons. The last `vary_s` before it are driven each time, with two stretches of other buttons in them. Its tries can become ghosts: the drive's buttons belong to them. Refused are a drive on another track or with another version of the simulation, and a moment behind its finish.
  In the middle of a jump the last known distance counts. The file is read once.
- *Placed* on the road comes with A7. The mark for it exists, and such a car is refused as a ghost.

### How far it is to the finish

`way.rs`, without anybody's drive. Points lie on every metre of every surface, neighbours are joined where a car could go from one to the other, also up a loop, and flights lead from edges to where a car would land. Then the distances are flooded backwards from every checkpoint and the finish. Flights are taken only where no road leads
on. It takes up to 0.4 s for a track, once in a program.

- **It has a version of its own** (`distances=1`), in every file and table. Every ready-made set names the one it has, so `tmds/Beginner-v1` stays what it is: when A4 brings a better one, that comes with sets of other names, and both run side by side. A file that does not say which one it wants is told which it gets.
- **Version 2** (`distances=2`, since 1.0.0) knows more of what a car can't do: be faster at an edge than the road before it lets it (25 m/s and what 16 m/s² gather on it), go where there is not 1.4 m of room to each side, drive up something steep where a road leads on, and **turn round behind a gate**. None of that is forbidden, it only counts as a detour, so that every
  track keeps a way. The last one mattered most: the way of version 1 went through a checkpoint and back again on many tracks, and an agent that is shown this drives into the wall. Against gold: its order on 66 races rather than 52, legs that are much too short 19 rather than 28 of 423. Most of those left are in Rally, where one can drive straight across.
  Version 1 is the same to the last bit as before.
- **Nothing of it is stored in a file.** It is worked out from the visitor's own game when it is needed, so it neither goes stale nor gets into the repository.
- **The next goal** is the first checkpoint, in the order found, that the race still counts. The list's own order is taken if it is at most 15 % longer than the best one; else the best, beginning the way the car looks.

**Against the way that gold drove,** which only this test knows (`tests/way.rs`): all 90 races have a way. Of 423 legs between checkpoints 283 are within 10 % of gold's, 60 are up to 30 % shorter, **37 are shorter still,** 43 longer. Gold's order on 52 of 90.

**When it is doubtful:** 31 races have a leg that is much too short, mostly because the way takes a jump that no car can. The kit can't know that yet; it warns when the way rests on a flight of more than 80 m. That names 61 races, 27 of those 31 among them (also `sta/easy/2`, the one with the loop), but 34 without need: `ral/easy/1` is one, and learns well.
**There is no warning for four races whose distances are wrong:** `ral/easy/0`, `sta/medium/2`, `des/medium/4`, `des/extreme/2`. Letting cars prove the flights is A4.

### As a file

`envs.save("my-school.toml")`, `make("my-school.toml")`. It has every setting, also those left alone, the versions of kit, simulation and distances, the seed, and a list of tracks with their fingerprints, today one: another track of that name is an error, another version a warning. **It is complete:** it opens although the ready-made set that it began with is gone.
How many cars and what drives them is not in it.

- **By hand it can be short:** `track = "Stadium B1"`, `sees = ["car", {name = "lidar", rays = 32}]`, and the rest is as usual. Names that don't exist are an error, at every place.
- **Functions of one's own** are named in it (`own = true`) with their settings, but can't be held. Loading says which are missing: `make("my-school.toml", own=[slip, flying])`.
- **No folders are in it.** The run of `starts.run` lies beside the file, by its name and checksum; `save` puts it there. A name with a folder or another computer in it is refused.

**Tracks kept back:** `Tracks("Stadium B1", test=0.2)` is an error if this track is one of the fifth that is for tests. The rule looks at the track alone, a number made from its fingerprint, so no choice of tracks can ever train on what another one tests. Naming another track, `tracks="Stadium B2"` or `--track`, keeps the file's `test`. Several tracks at once come with A7.

**An agent and what it fits to:** `envs.interface()` are plain values, every sense with all its settings, its last moments and its place; actions; versions. `ppo.py` keeps them with the weights in `agent.pt`, and `--load` compares them (`envs.check_interface`): other senses, settings or actions are an error, other versions or another track a warning. Without `--track` it drives where it has learned.

**Opening somebody's `agent.pt`:** `ppo.py` reads it with `weights_only=True`, which lets only plain values and tensors in. That is a guard, not a promise: PyTorch had holes in it twice, [CVE-2025-32434](https://nvd.nist.gov/vuln/detail/CVE-2025-32434) up to 2.5.1 and [CVE-2026-24747](https://nvd.nist.gov/vuln/detail/CVE-2026-24747) up to 2.9, through which a prepared file could run code. So `--load` refuses to work with anything
older than 2.10.0, the first version without a known hole (looked up on 2026-12-23), and it is still best to open only agents of people you trust.

### Parts of one's own

`@sees.part(shape=...)`, `@pays.part`, `@ends.part` over a function that gets all cars at once (`Batch`) with every field of 3, `paid`, `end`, `just_begun` and `just_driven`.

- **A batch is of one moment.** What was read from it stays as it was. What was not read until the end of the step cannot be read later: an error, not the numbers of another moment.
- **In `SAME_STEP` senses are called twice** in a step in which tries end: for the last moment, and again when those cars have begun anew. The second time only their rows are used.
- **What a function gets is its own:** a copy, also of `paid` and `end`. Changing it changes nothing.
- **With `backend="cuda"` every step in `SAME_STEP` asks a sense twice,** since nobody knows without waiting whether a try has ended.
- **A function that remembers** something of each car is given by a factory, so that every environment has a memory of its own, that of the test too. It starts afresh for `just_begun` and goes on for `just_driven`:

  ```python
  @sees.part(remembers=True)
  def longest():
      memory = {}
      def look(cars):
          most = np.maximum(memory.get("s", 0), cars.try_s)
          memory["s"] = np.where(cars.just_begun, cars.try_s, most)
          return memory["s"]
      return look
  ```

  But `clone` and `put` know nothing of its memory; for the last moments `last=` is better, which they copy.
- **Whether a player could know it** only its author can say: `@sees.part(honest=True)`. Otherwise the test's table has "not said". What a function reads is noted, and named there.
- **In other processes** (`multiprocessing`, `AsyncVectorEnv`) parts are found by their names, so a decorated function has to stand at the top of a file.

### Copying cars

`envs.clone(source, to)`, `kept = envs.moments(cars)`, `envs.put(kept[rows], cars)`. A moment has everything that belongs to a try: the exact state, clocks, sums, last moments, its chance, how it began, **and the buttons that led there,** so it can still become a ghost. A copy goes on like its original, bit for bit, on both backends. Its next try would begin alike,
too; `new_chance=True` changes that.

### The same test for every agent

`envs.test(policy, tries=256, about={"method": ...})`. A policy is any function from what the cars see to an action for each. If it has a second parameter `chance`, it is tested with and without.

**The test decides, whatever the agent's environment says** (version 1, `TEST_VERSION`):

- **Where a try begins:** at the start of the race, then from 1 to 10 stretches of 4 steps of buttons at random, the same for every agent, and no two of the 256 alike. The table says how many really differ.
- **Going back** to the start, with a restart or a respawn before the first checkpoint, ends a try: from there all are alike, and one good run would count 256 times. The table says how many did.
- **When it ends:** at the finish, or when **twice the time of the bronze medal** is over (made-up track: 60 s), by the race's clock. That is the only measure of a track that rests neither on our distances nor on an agent; nobody sees it or learns from it. An agent that stands still for five seconds may go on. How many tries its own ends would have ended is noted, and how many of those that finished.
- **Chance:** the random numbers of Python, numpy and torch begin with the test's seed, and go on afterwards as if nothing had been. So a test can be repeated: `ppo.py --load agent.pt --total-timesteps 0` gave three agents of `sta/easy/0` the same table again on the same backend, and without chance on the other one, too. With chance another backend draws other numbers, which made a difference of one to three in a hundred, and so does another number of cars.

**The agent's own stay** its senses, its actions and how often it decides. What is unusual is in the table: "in the training tries began with run(mine.ghost, at_s=55)".

**The table** says how many finished, the middle time, the best run with its ghost; track, number of cars, seed, backend, versions; every sense, and what of it no player could know; which of one's own functions read what; whether the distances were used and by whom; and what the caller says in `about` of the method, steps, seeds and what it learned from. What isn't said is there as "not said".

## 5. Gymnasium

| Name | Sees | |
|---|---|---|
| `tmds/Beginner-v2` | `car`, `lidar`, `road` | the usual one since 1.0.0, with `distances=2` and `time_limit(300)` |
| `tmds/Beginner-v1` | `car`, `compass`, `lidar` | |
| `tmds/SensorsOnly-v1` | `car`, `pressed`, `lidar`, the last 4 moments of each | no compass, so nothing of the way |
| `tmds/KnowsEverything-v1` | `lidar`, `everything` | much that no player could know |

All are paid with `closer` and `finish`, end with `stuck` and `time_limit`, and drive on the made-up track unless told otherwise. The ones with `-v1` have `distances=1` and stay what they are. With `gym.make` (one car) and `gym.make_vec`. **The number behind v** goes up when the same seed and actions give other numbers. A test pins a drive's checksum with the parts of version 1, so it cannot be forgotten; a new part does not touch it.

**Autoreset:** all three modes of Gymnasium. `NEXT_STEP` is the default, as in Gymnasium, because all its wrappers know it. **`SAME_STEP`** is what CleanRL's loop was written for: every step is a real one. `DISABLED` takes `reset(options={"reset_mask": mask})`, booleans, one for each car. `final_obs` is made like what is seen, one table or dictionary for all cars, not Gymnasium's list of objects.

**Seeds.** Car `i` begins with the seed + `i`, as in Gymnasium's own vectors, whatever the number of threads or cars. So with 256 cars the seeds 1 and 2 share 255 of their 256 cars' chance. **Runs to be compared need seeds as far apart as there are cars;** `ppo.py --seed n` takes `n x` the number of cars.

**Processes.** An environment has threads, and they do not survive a `fork`, the usual way of `multiprocessing` on Linux before Python 3.14. Make the environment inside the process that uses it, not before. There is little reason for it:
one `RaceVectorEnv` uses all cores by itself.

**Arrays.** They are allocated once and filled in Rust with the GIL released. `copy=True`, the default, gives a copy of what is seen, as Gymnasium's own do and its checker demands; `copy=False` gives the buffer itself, which the next step overwrites.

**CleanRL needs an environment of its own first:** it pins Gymnasium 0.29.1, `tmds-py` needs 1.1 or newer, and one Python environment cannot have both. The example is its `ppo.py` for Gymnasium 1, with the changes named at its top. It is under CleanRL's MIT licence, whose text is beside it in `LICENSE-CleanRL`. It is in the package, `python/tmds_py/example/ppo.py`, and `tmds-train` runs it.

**`step` has a core,** `envs.core.decide()`: it works in memory that stays where it is (`core.actions`, `.seen`, `.final_obs`, `.reward`, `.terminated`, `.truncated`, `.paid` and others), and only what is around it checks and copies. What that is for: 12.

## 6. Ghosts

Every car keeps its try's buttons, as pairs of what was held and for how many updates. `envs.save_ghost(path, i)` writes the last one that ended, also after a reset, as a `.ghost` file. The code is **`tmds-sim`'s**: `Drive`
drives the buttons again from the countdown on, `ghost::write_ghost_of_program` writes them. So the file is one like the app's own, with its check values, and opens there with **Add file**.
It is written only if driving again gives exactly the state that the agent's car was in, also for a try that did not finish. The file says that **a program drove**
([studio-ghost.md](../formats/studio-ghost.md) 2.3, part 2), always: `tmds_sim::ghost::Block::driven_by_program`. Ghosts of the made-up track can be written and checked, but the app cannot show them: it has no such track.

### Packs: the tries of a whole training

`envs.record(path, tries=1000, mb=4, name=)` keeps tries as they end, in the ghost pack of [ghost-pack.md](../formats/ghost-pack.md): `Cars::keep` hands over the presses that a car has anyway, with the check value of its last state, so nothing is driven again for it. Only a try that ended because the simulation stopped is, as its last update is no part of a drive.
`tmds_py.Pack` reads one.

- **Which stay** (`keep.rs`): the first, the last, those that were the best when they ended, and of all others every n-th. When it is full n doubles. So the file lies evenly over the training, however long that becomes. The best ones get a quarter of the room: in a test in which every try was a little better than the last they had left no room for the others.
- **Nothing beside the file is needed to go on** with it: n, the best and the count are found from what is in it.
- **Every try that has ended counts,** not every one begun. Over a whole training that is the same.
- **With `backend="cuda"`** there are none: to see whether a try has ended, the processor would have to wait for the card in every step.

`stadium-b1`, seed 1: all 2469 tries of 2 million decisions are 1.2 MB. Driven again, all are the same, in 0.6 s on 16 cores.

### Stop and go on

`ppo.py` writes `training.pt` every minute, at Ctrl+C and at the end: weights, the optimiser's state, the count, the switches. `--resume` goes on in the same folder, with the same table, curves and pack. **It is not the same training as one without a stop:** all cars begin new tries, and chance begins anew, by the seed and the number of the part.
What decides a training can't be changed on the way (`FIXED`); its length, threads and limits can.

**What it writes is limited** and said beforehand: the pack, at most 5000 rounds in table and curves (of a longer training every n-th), and files of a fixed size. **Of the computer nothing is in it:** no folder, no name. TensorBoard would put the computer's name into the name of its file; it is told another one while it makes it.

**The same seed gives the same agent only with the same number of threads for PyTorch.** Found on `sta/easy/0`: with seed 1, 68.4 % with 8 threads and 76.2 % with 4.

## 7. The made-up track

About 500 m with invented numbers and shapes, nothing of the game: six turns, one checkpoint, a finish. The road lies 0.125 m above the grass, so leaving it costs time but
is no end. It takes about 17 s.

## 8. Room for a GPU, without building for it

The environments talk to a backend with few functions (`seed`, `reset`, `decide`, `get`, `ghost`, `moments`, `put`, `stir`, `openings`, `set_chances`) and take `backend="cpu"`. Another one is an entry in `tmds_py.BACKENDS`. Nobody
sees the state's layout, only named fields. What decides whether one is worth it: [gpu-training.md](gpu-training.md).

## 9. Measured

### Version 1.0.0: `Beginner-v2`, 6 million decisions

On 2026-12-25, seed 1, 8 threads, one training for each track. With chance in the actions; in brackets the likeliest. *Before* is `Beginner-v1` with 2 million decisions.

| Track | Before | Now | | Track | Before | Now |
|---|---|---|---|---|---|---|
| `sta/practice/0` | 63 % | 95 (98) % | | `des/easy/0` | 0 % | 82 (99) % |
| `sta/practice/3` | 34 % | 97 (99) % | | `des/easy/4` | 0 % | 0 % |
| `sta/easy/0` | 68 % | 95 (90) % | | `des/extreme/1` | 0 % | 0 % |
| `sta/easy/2` | 0 % | 0 % | | `ral/practice/0` | 84 % | 99 (99) % |
| `sta/easy/3` | 2 % | 99 (100) % | | `ral/easy/1` | 100 % | 100 (100) % |
| `sta/hard/0` | 0 % | 82 (97) % | | `ral/easy/2` | 32 % | 98 (98) % |
| `des/practice/0` | 82 % | 100 (100) % | | `ral/medium/4` | 0 % | 86 (86) % |
| `des/practice/4` | 16 % | 90 (98) % | | `ral/extreme/2`, `pla/practice/0` | 0 % | 0 % |

**What made the difference,** each tried with 2 million decisions on the ten tracks that did worst:

- **The sense `road`:** nearly all of it. `sta/easy/3` from 2 to 95 %, `des/practice/4` from 16 to 84, `des/easy/0` from 0 to 53, `sta/hard/0` from 0 to 16. The compass points at the next checkpoint through all walls, and agents stood before the wall.
- **Three times as many decisions:** `sta/hard/0` from 21 to 82 %, `ral/medium/4` from 2 to 86, `sta/easy/0` from 64 to 95. To go on with a finished training helps nearly as much (73 and 72 %).

**What did not help:** version 2 of the distances alone, without showing them; ending a try one second after leaving the track; beginning half of all tries at moments that cars had reached before (`envs.moments`, `envs.put`): all of them stood before the same obstacle; another seed on the four races that fail.

**What is wrong on those that fail:** on `sta/easy/2` and `des/extreme/1` the way still turned back behind the first checkpoint when it was last looked at; `des/easy/4` wants 67 m/s up a bank; on `ral/extreme/2` it leads down from the road and up again elsewhere.

### The kit before 1.0.0, without any ghost

`tmds-train` on the processor, 256 cars, 2 million decisions, the network with two layers of 64, `Beginner` unless said otherwise. Each value is one training; the test (version 1, see 4) is 256 tries, and the best is that of both ways to choose.

| Track | Finish, with chance | Finish, the likeliest | Best of the test | Gold |
|---|---|---|---|---|
| **`sta/easy/0`, seeds 1 to 5** | **68.4, 66.8, 69.1, 66.4, 64.8 %** | 53.1, 52.0, 59.8, 53.9, 53.9 % | 61.08, 62.01, 62.62, 62.34, 63.45 s | 62.19 s |
| the same, seeds 6 to 10 | 62.9, 61.7, 65.6, 63.7, 69.1 % | 60.5, 37.1, 48.4, 61.7, 45.3 % | 62.72, 62.70, 61.79, 62.37, 62.42 s | |
| the same, **all of it on the card,** seed 1 | 66.0 % | 49.2 % | 62.52 s | |
| the same, `SensorsOnly`, seeds 1, 2 | 84.8, 89.1 % | 73.0, 82.0 % | 64.02, 64.86 s | |
| the same, `KnowsEverything`, seeds 1, 2 | 80.1, 83.2 % | 81.6, 74.2 % | 66.52, 64.43 s | |
| `ral/easy/1`, seed 1 | 100.0 %, but see below | 96.1 % | 14.86 s | 19.90 s |
| `des/easy/0`, seed 1 | **0 %** | 2.0 % | 28.99 s | 24.60 s |
| the same, 4 million | 15.6 % | 8.2 % | 27.24 s | |
| `sta/hard/0`, seed 1 | **0 %** | 0 % | | 64.43 s |
| `sta/easy/2`, with a loop, seed 1 | **0 %** | 0 % | | 38.99 s |
| made-up, seed 1 | 100.0 % | 100.0 % | 14.91 s | |

- **The aim of A1 is reached:** at least 60 % in 5 of the 5 trainings on `sta/easy/0`, with chance in the actions as in the training, and in all of the five more that were run to see how firm that is. The lowest is 61.7 %, so there is not much room. Two states of the reward before this one, each with a mistake in it, had 9 of 10.
- **Without chance only 2 of 10 reach 60 %.** Those tries that do finish are quicker then: the middle one takes 63.4 to 65.7 s, with chance 69.2 to 71.3 s, in all ten trainings. But in all ten fewer finish, so these are partly the better ones.
- **On the card** the cars do the same as on the processor, but the network rounds otherwise, so it is another training, not the same one again. One was run with this state; the two before had 62 % and, under the first test, 59 %.
- **The test is not the training's own measure.** It draws its starts so that none is there twice and gives twice the bronze time, but a car may stand still for longer than five seconds. On `sta/easy/0` that hardly matters, at most two tries of 256. **On `ral/easy/1` it does:** 68 of the 256 that finished would have been ended as *stuck* by the agent's own environment; by its rules it is 188 of 256, 73.4 %.
- **`Beginner` is not the best of the three here:** those that see more, or more moments, finish more often. That is two seeds each, so no more than a hint.
- `ral/easy/1`, `des/easy/0`, `sta/hard/0` and `sta/easy/2` are among the tracks that the kit doubts (4).
- `tmds ghosts check` drove the best runs of these trainings and tests on the game's tracks again, 36 files: "these buttons give exactly this ghost".

**What was tried on `sta/easy/0` before settling,** since a track on which one has chosen says less than a new one: with the prototype five trainings with the lidar (61 to 66 %), five without it (30 to 56 %) and one without the compass (79 %), which is why `Beginner` has both; then the built kit, with everything as it is now but for mistakes in the reward, five (62 to 72 %), ten (57 to 75 %) and ten more trainings (58 to 74 %). PPO's settings are those that were there before, from the time of the gold ghost's line; none was changed for this. Nothing was changed after looking at the test's results but mistakes in the reward and the test itself.

### Before: with the gold ghost's line

**History.** Until A1 the agent saw the line that the gold ghost drove and was paid for metres along it. That environment (`tmds/Race-v1`, `tmds/MadeUp-v1`) is gone, so these numbers can't be repeated with today's files.

Ryzen 9 9950X (16 cores, 32 threads), Windows 11, Python 3.12.9, Gymnasium 1.4.0, NumPy 2.5.5, PyTorch 2.16.0 on the processor, 2026-12-23. **The computer was busy:** other
programs took 40 to 50 % of it, so these are lower bounds.

**Speed,** millions of updates a second on `sta/easy/0`, the best of ten tries. Today's numbers: `cargo run --release -p tmds-py --example training_speed -- sta/easy/0` and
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

**Learning,** `ppo.py` with 256 cars, five seeds each, measured again on the same day after `stuck` had become an end of the task and running out of time was no longer counted as one. Two things are measured:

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

**A GPU version is not worth it now.** The environment took 10 to 12 % of the training's time (12.6 of 108.6 s with 256 cars, 2.5 of 24.0 s with 1024). With a simulation that takes no time at all, training would be 1.1
times faster; [gpu-training.md](gpu-training.md) asks for 1.5. This holds for a small network on the processor.

**Rays:** ten more cost as much as one update, 1.3 microseconds, a quarter of a decision. They see only the up to five pieces near the car, which is not the road's edge ahead. So the
lidar of the kit has a way of its own (4).

**What changed on the way**

- A bronze or silver ghost hits walls and backs up now and then; there its line lies on itself. Progress survives it, but `gold` is the default. One silver ghost, that of
  `ral/extreme/0`, is damaged ([ghosts.md](../formats/ghosts.md) 3.4) and is refused as a line. All others lead through every checkpoint and lap.
- CleanRL's loop needs only the changes that its file names at the top.

## 10. Later

Watching agents learn while they do (11); a second algorithm (R10.5); several tracks in one batch and starts in the middle of a track (R10.4); tracks of
your own from a save; pixels.

## 11. Watching agents learn (R10.6)

**Built since:** a finished training, or one that goes on, as one file (6), which the app reads. **This design is older,** and its folder with a file for each try has been given up for that: thousands of files, and a hundred times as large. What it says about the slider and the colours stays a plan.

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

- **One source.** `crates/tmds-py/src` has a car's try in `episode.rs`: plain numbers without a pointer, with everything that happens in a decision (physics, distances, reward, ends, random starts, beginning anew), and what it sees in `observe.rs`. The processor's
  `Cars` and the kernels call the same functions. What differs is where the buttons of an episode are written: a list there, a row of fixed length here.
- **Torch owns all memory.** Cars, buttons, what is seen, rewards and masks are torch tensors. A kernel gets their addresses and writes into them, so there is nothing to copy, to hand over or to free. The track with its distances and its tree of boxes is copied there once, as one block whose
  inner addresses are made right beforehand. **No managed memory:** what once froze program starts for up to 110 s does not exist any more.
- **Order.** Every kernel is started on torch's *current* stream of that moment, so it runs after what torch has put there and before what comes next. If the stream is another one than last time, it waits for the last one first.
- **Nothing is asked in between.** An `if any car has ended` would bring a number to the processor in every step. So in `SAME_STEP` the cars that begin anew are chosen by a mask on the card, in every step, and `infos` always has all its entries, with their masks.
- **What is handed out does not change:** every step writes into new tensors. With `copy=False` they are the same ones again.
- **Mistakes are loud, but may be late.** An action that does not exist is noted on the card: that car stands still in that step, and a few steps later it is raised, until a whole `reset`; one with a mask is not enough. Fields and ghosts can still be read. **Numbers of cars** for `clone`, `moments` and `put` that lie on the card are looked at first, which waits for it once: a wrong one would end the whole program there.
- **Kernels and module are of one source:** both carry a number made from it, and stale ones are refused. `DISABLED` has to ask in every step whether a car has ended, and does.
- **`backend="cuda"`** is the same `RaceVectorEnv`, with torch in the place of NumPy. The user's functions get torch tensors.
- **Ghosts.** Each car has three rows of buttons on the card: this episode, the one before, and its fastest finish so far. They are fetched when a file is written; the file is made on the processor, by driving again, as ever.

**What runs where**

| | With the kernels | `--cuda`, no kernels | `--no-cuda`, or no card |
|---|---|---|---|
| Physics, the race's rules, what the agent sees, rewards, ends, beginning anew | card | processor | processor |
| The network, the learning, the rollout's storage | card | card | processor |
| The log (once in an iteration), writing ghosts, the files | processor | processor | processor |

`ppo.py` says at its start which one it is. Within an iteration it never waits for the card: with PyTorch's `set_sync_debug_mode("error")` all parts of the kit run through. PyTorch says itself that this mode does not see every wait yet.

**Compared with the processor,** same seeds and actions, after every step (`tests/compare_cuda.py`): what is seen with every sense of the kit switched on, each term of the reward, both kinds of end, `infos`, the last things seen, what a critic sees, and all that is in each car. Every fourth track begins within a run (`starts.run`), every fifth is paid with `closer(shaped=1)`, and decisions last
4, 7 or 1 steps. At the end cars are copied, and the buttons that came along have to give the same ghosts.

| Mode | Tracks | Whole cars | Finished | Stuck | Off the track | Out of time | On the roof | Refused | Different |
|---|---|---|---|---|---|---|---|---|---|
| `SameStep` | made-up and the 90 races | 717 990 | 11 | 2544 | 1066 | 206 | 4 | 2 | **0** |
| `NextStep` | the same | 717 990 | 10 | 2528 | 1044 | 202 | 8 | 2 | **0** |
| `Disabled` | the same | 791 430 | 8 | 2555 | 1078 | 197 | 5 | 0 | **0** |
| all three, longer drives | made-up and 4 races | 1 399 020 | 393 | 3478 | 4425 | 872 | 0 | 0 | **0** |

- Also reached: 157 times put back to a checkpoint, 9428 to the start, 3572 checkpoints, 29 laps; 4866 ghosts and 4903 of copied cars, byte for byte the same. With the environment before the kit it had been 10.9 million whole cars.
- **All that is seen and paid is 32-bit floats and equal to the last bit,** the lidar too. The physics is whole numbers. For the floats the kernels are built without fused products and sums (`CUDA_OXIDE_NO_FMA`), and every operation in them rounds as on the processor.
- One bit changed in one car's memory on the card is found in the same step.

**A decision in a recorded graph.** `envs.core.decide()` only starts kernels and writes into tensors that stay, so PyTorch can record it (`torch.cuda.graph`), with a network and a random choice in front, and play it again without the processor. A test does so 400 times in `NextStep` and `SameStep`, with last moments, a critic and a sense in Python, against an ordinary environment
with the same actions: nothing differs. Three rules: PyTorch's libraries must have been used once before the recording; `envs.check()` stays outside, now and then, for actions that don't exist and for changed streams; and what one's own functions count in Python is not played again. `DISABLED` asks the card in every step and can't be recorded with `step`. Nothing uses it yet: that is A11.

**One's own functions** get tensors on the card. One that uses only operators and methods that both have works on both sides:

```python
@pays.part
def flying(cars):                              # numpy and torch
    return -(cars.steps_in_air > 30) * cars.speed_m_per_s * 0.001
```

Others need their library's own calls, and what comes back must be a tensor on the card, else it is an error:

```python
    return np.where(cars.finish_time_s < 60, 20, 0)         # numpy: np.where, np.linalg.norm, ...

    return torch.where(cars.finish_time_s < 60, 20.0, 0.0)  # torch
```

The results can differ in the last bit: numpy makes 64 bits of `0.5 * (x > 3)`, torch 32, and the two round sums differently.

**When a program ends:** after its end, an error, `os._exit`, Ctrl+C, Ctrl+Break and a kill it is gone within a second or so, and new programs start as always. Ctrl+Break is handed on as Ctrl+C: left to Windows, about one in five programs stayed until it was killed.

**Limits**

- **Cards:** the kernels are built for `sm_120a`, the RTX 50 series, and were tested on an RTX 5070 Ti. `--arch` builds for others from RTX 30 on: not tried. One card, the first.
- **Windows only** so far. To build them: Visual Studio 2022 with C++ and about 5 GB of tools in a git-ignored folder ([gpu-experiment.md](gpu-experiment.md)). To use them: the driver and PyTorch.
- **A young compiler,** tied to one version of Rust. So this is an option: the workspace, CI, the app and the usual installation know nothing of it. CI could build the kernels but has no card to run them.
- **`RaceEnv`,** the single car, stays on the processor.

**Where it lives:** in `cuda/`, outside the workspace. Inside `crates/` cargo would mix up its workspace and cuda-oxide's.

**Licences** of what one would hand out, `_cuda.pyd`: our code, cuda-oxide's host library (Apache-2.0, its notice has to go with it), PyO3 (MIT or Apache-2.0). Nothing of the CUDA toolkit is in it: the kernels call no foreign function, and the driver's `nvcuda.dll` belongs to the driver. PyTorch
brings its own CUDA parts, under NVIDIA's terms.

**The new task needed no new idea here:** kernels, streams, memory, modes and comparison stayed as they were, since they call `episode.rs` and `observe.rs`, whatever is in them.
