# An environment to pick from

The design of the kit, 2026-12-23. **Milestone A1 of it is built,** and what is built is described in [training.md](training.md) 4; where the two differ, that page counts. **The numbers here are of the prototype,** not of what was built from it. Not yet: `depth` and what follows it in the table of senses, `on_road` and the terms behind it, `acts`, several tracks, `starts.anywhere`, `place`, door 3, `hash`, `half`. What for, with which methods and in which order: [training-plan.md](training-plan.md); its milestones A1 to A11 are the only list. What small tries showed is marked *(tried)*; their numbers are rough and their code is not in the
repository.

## 1. The idea

You put your own driving school together from parts: what the agent **sees**, what it is **paid** for, when a try **ends**, and **where** it drives. Each part works alone and with all others. No ghost is in any of them; medal times are only for comparing
afterwards.

| Sees | Is paid for | A try ends | Drives on |
|---|---|---|---|
| `car` its speed, tilt, wheels, gear | `closer` metres made good towards the finish | `finished` | one track |
| `lidar` distances around it | `finish`, `checkpoint` | `stuck` no closer for 5 s | several, or a whole environment |
| `compass` where the next checkpoint is | `time` each second costs | `time_limit` | some to learn on, others to test on |
| `pressed` what it did last | `speed`, `on_road` | `off_track` | easy ones first |
| `depth`, `picture` small images | `crash`, `slide`, `air`, `smooth` | `upside_down` | a random one each time |
| `height_map`, `grid`, `pieces_near` the ground around it | `early`, `fast` at a place | `at` a place | the made-up one, later your own |
| `everything` all there is to know | your own function | your own function | from the start, or from a moment of a run |

**There is one way to say it, `make`.** A name is a ready-made set of parts, and each part can be set otherwise:

```python
from tmds_py import make, sees, pays, Tracks

envs = make("tmds/Beginner-v1", tracks="Stadium B1", num_envs=256)

envs = make(
    "tmds/AnyTrack-v1",
    sees=[sees.car(), sees.lidar(rays=32, heights=2, far_m=80), sees.pressed(last_s=0.2)],
    pays=[pays.closer(per_m=0.1), pays.finish(10), pays.crash(-0.5)],
    tracks=Tracks("Stadium *", test=0.2, choose="easier first"),
    num_envs=1024, backend="cuda",
)
envs.save("my-school.toml")     # and make("my-school.toml") is the same again
```

`gym.make_vec("tmds/Beginner-v1", ...)` gives the same. Tracks are called as in the app, `Stadium B1`, or as in the command line, `sta/easy/0`.

**Can it learn without a ghost? Yes** *(tried)*: with `car`, 64 rays and `compass`, paid for metres made good and the finish, trained on the processor. "Finished" is with chance in the actions, from 256 slightly different starts.

| Track | Decisions, training | Finished | Best of the test, and gold |
|---|---|---|---|
| **Stadium B1, 3 laps, five trainings** | 2 million, half a minute | **61, 64, 62, 66, 64 %** | 58.5 to 60.3 s, gold 62.2 s |
| **The same without the lidar** | 2 million | **52, 50, 56, 30, 53 %** | 114 to 137 s: it creeps |
| The same without the compass, one training | 2 million | 79 % | 62.2 s |
| `ral/easy/1`, open country, one training | 2 million, half a minute | 91 % | 14.4 s, gold 19.9 s |
| The same without the compass | 2 million | **0 %** | |
| `des/easy/0`, with a jump, one training | 3 million, 67 s | 18 % | 26.8 s, gold 24.6 s |
| `sta/easy/2`, with a loop; `sta/hard/0` | 4 million | **0 %** | |
| Two tracks, paid for checkpoints and finish only | 2 million | **0 %** | |

So the reward needs a sense of distance, which is the hard part (4). The lidar makes the difference between creeping and racing. Walls can take the compass's place, open country cannot.

## 2. What it sees

**"Honest"** is what a player could know from the screen; **"privileged"** is not. The environment lists both, so nobody fools themselves.

| Name | Settings | Shape | Cost for 4096 cars on the card | Network | |
|---|---|---|---|---|---|
| `car` | which of speed, spin, tilt, wheels, steering, gear, air time | about 16 | none | small, dense | honest, but for lost grip and the engine's pull |
| `pressed` | how far back | 9 for each decision | none | dense | honest |
| `compass` | direction; `distance` | 3 or 4 | none | dense | nearly honest: a player sees the arch, or knows the track; but where several checkpoints count, it gives away which one to take |
| `lidar` | `rays`, `heights`, `angle`, `far_m`, `level`, `gives` | heights x rays x (1 to 3) | 64 rays: **0.2 ms** *(tried)* | dense, or 1D convolution | nearly honest |
| `depth` | size, angle | 1 x 36 x 64 | 1.9 to 2.8 ms *(tried)* | convolution | nearly honest |
| `picture` | size, `colours` | 3 x 84 x 84 | see 6 | convolution | honest |
| `height_map` | size, step | 1 x 32 x 32 | as many rays downwards | convolution | nearly honest |
| `grid` | size, step | 1 x 16 x 32 x 32 | not tried | 3D convolution | nearly honest |
| `pieces_near` | `most`, `far_m` | most x 12, and a mask | small | attention, or dense | nearly honest |
| `road_ahead` | `most` | most x 12, and a mask | a look-up | attention, or dense | **privileged:** its order comes from the flood (4) and gives away the way |
| `left`, built as `to_finish` | | 1 | a look-up | dense | privileged |
| `everything` | | car, place, checkpoints, `left`, **and the clocks of the ends**: else nobody could know when it counts as stuck | none | dense | privileged |

For comparison, a decision's physics with everything around it takes 2.6 ms for 4096 cars.

**Lidar.** Rays against the *whole* track, not the five pieces that the physics knows, through a tree of boxes over all triangles: 3800 to 6500 triangles on three tracks, up to 500 KB, one for all cars. 700 000 sampled distances were the same on processor and card, bit for bit *(tried)*.
- **Frame:** turned with the car, because in a loop "level" means nothing; `level=True` for those who want it. A fan of 180 degrees; below the horizon it sees the road, its edge, holes and landings, and slightly above it ramps and walls.
- **Gives** the distance as `exp(-d / 20 m)`, so that near things count more; if wanted the slope hit, and the surface. In Stadium many shapes carry no surface in the game's files, so there the edge shows as a step or a gap, not as another number.
- 32 rays at 2 heights to begin with. Noise can be switched on.

**Next after lidar: `depth`,** because it is the same ray caster with more rays, and leads to pictures. A **height map** fails under bridges and in loops, where two roads lie above each other. The **3D grid** copes with that but needs the largest network.

**Put together** as a dictionary of named parts, `{"car": (16,), "lidar": (2, 32, 1), ...}`, a Gymnasium `Dict`; `flat=True` gives one vector when nothing in it is an image or a list, as CleanRL's simple files expect. The names and the order never depend on what else was picked.
- **Lists of changing length** always have the same shape, the unused places 0, and a second entry `pieces_near_mask` that says which count. So the card needs no other shapes.
- **The network builds itself:** an encoder for each part by its shape (dense, 1D, 2D, list), joined, then actor and critic. Stable-Baselines3 does it this way for dictionaries.
- **The critic may see more:** `critic_sees=[...]` is a second dictionary under `infos["critic"]`. It is only needed while learning. Isaac Lab has such groups, too.
- **Memory:** `last=4` on any part stacks its last moments, begun anew with each try. An LSTM is a matter of the training file.
- **Small to store:** pictures are `uint8`; `half=True` gives everything else as 16-bit floats.

## 3. What it does, what it is paid for, when a try ends

**Actions.** `acts.nine()`, the default: gas, nothing or brake, each with left, straight or right, one number from 0 to 8, as DQN's family needs it. `acts.buttons()`: two or three numbers at once (`MultiDiscrete`: steering 3, pedals 4, if wanted X). Not `MultiBinary`: left and right together do not exist.
All actions are always allowed; there are no masks.

**A decision lasts a number of steps,** 4 unless said otherwise, down to 1 for exact work. If it may change within a try, `acts.nine(steps=(1, 4, 15))`, the length is part of the action; on the card all cars then wait for the longest, so it is for few cars. `infos["took_s"]` says how long it was, from the beginning.

**Time is in seconds everywhere,** the discount too: `look_ahead_s=7` instead of `gamma`, because 0.99 means 7 s at 15 decisions a second but only 1.7 s at one for each step. `envs.gamma` is the number that follows from it.

**The reward** is a list of terms with weights, as in Isaac Lab. **Each is logged by itself** (`infos["paid"]["closer"]`), so one sees what the agent really earns with.

| Term | Can it be farmed? |
|---|---|
| `closer`: 0.1 for each metre made good, minus the same for each metre lost | Not by going to and fro. With a discount a little by **respawning**, so the button is not among the actions |
| `finish`, `checkpoint` | No: each counts once |
| `early`, `fast`: seconds and speed at a place | No: once |
| `time` | No, but alone it teaches to end quickly: a warning with `off_track` or `stuck` as an end |
| `speed` | **Yes:** circles. A warning unless `closer` is there too |
| `on_road`, `air` | **Yes:** by standing still, by jumping on the spot |
| `crash`, `slide`, `smooth` | No, they only take; too strong and it does not drive |
| your own | nobody knows |

**Not `gamma x now - before`,** the form that no loop can cheat (Ng and others, 1999). With 1700 m left it pays 1.7 for every decision spent *standing*, and driving at 40 m/s adds only 0.27: finishing in 60 s and crawling until the time is up both come to about 170. It is there for who asks for it (`pays.closer(shaped=True)`),
with this warning.

**A test for each preset:** a finished try is worth more than any of a list of bad habits driven by script: standing, circling, to and fro, respawning, crashing at the end.

**Ends** are a list too, each one "ended" or "only cut off" (`terminated`, `truncated`). The two are never thrown together, also not in a store of past moments. **The last observation** is in `infos["final_obs"]` in every mode, not only where the car has already begun anew.

## 4. Knowing the way without a ghost

`closer` needs the distance left **over the track's own surfaces**. *(Tried on all 90 races.)* The computer lays a point on every metre of every surface, joins neighbours if a car could go from one to the other, also up a loop, adds flights off edges, and floods from each checkpoint and the
finish backwards. That takes **0.2 to 0.4 s for a track, once**. The agent never sees it.

| Against the way gold drove, which the flood does not know | |
|---|---|
| Finds some way to the finish | 90 of 90 |
| Legs between checkpoints within 10 % of gold's length | 287 of 423 |
| 10 to 30 % shorter | 63, mostly better lines, some false |
| **More than 30 % shorter** | **29, mostly jumps no car can make** |
| Longer | 44 |
| The same order of checkpoints as gold | 37 of 90; the order of the game's list is gold's on 64 |

**Where it fails, the agent fails:** on `sta/easy/2` the flood first sent it to the wrong checkpoint; told the right order, it always came to the first one, 450 m on, and then followed a shortcut of 359 m that does not exist (gold: 836 m).

**What to do about it (A4):**
1. **Prove the flights with the real physics.** Let cars drive off those edges, thousands at once, at speeds they can have there, and keep the links where one lands.
2. **The order:** any that the game allows, starting the way the car looks. After each checkpoint the best order of those left. Where the track's list gives a way that is not much longer, take that. `order=[...]` for the user.
3. **A page that shows it:** each track's map of distances. A track whose flood is doubtful says so when it is chosen.

## 5. Where it drives, and how a try begins

- **Several tracks in one batch** cost nothing more: every car has its own track already in the simulation.
- **Kept back** are tracks by a rule that looks at each track alone: a number made from its fingerprint, below the share or not. So `Tracks("sta/easy/*", test=0.2)` can never train on what `Tracks("sta/*", test=0.2)` tests. Only `envs.test()` drives there.
- **A new track for each try,** at random or `"easier first"`: easy is where many finish now.
- **Different cars together** (Stadium, Desert, Rally): allowed. `car` then says which one it is.
- **Changed physics** (`grip=(0.9, 1.1)`): possible, clearly named *not the game*, and never in a ghost.

**A try can begin in three ways, and it is kept which one it was** (`infos["began"]`):

| | | Can become a ghost |
|---|---|---|
| `starts.countdown(vary_s=0.7)` | the real start, then up to so long at random | yes |
| `starts.run(run, at_s=21.4, vary_s=3)` | a moment of a run that has its buttons. Varied by changing buttons up to 3 s earlier, never by inventing a state | yes: the run's buttons up to there belong to it |
| `starts.anywhere()` | placed on the road with a sensible speed: for learning on long tracks | **no**, and `ghost` says why |

**Improve this part** (A2) then is a set of the same parts:

```python
envs = make("tmds/ImprovePart-v1", tracks="Stadium B1",
            starts=starts.run("mine.ghost", at_s=21.4, vary_s=3),     # everything before stays
            change_until=place(checkpoint=2, lap=1),
            ends=[ends.at(place(checkpoint=3, lap=1)), ends.stuck(seconds=3)],
            pays=[pays.closer(), pays.early(per_s=1), pays.fast(per_m_per_s=0.02)])
```

It needs from the kit: that start; `place(...)`, a checkpoint, a metre of the run or a plane, **with its lap**; the end `at` a place; pay `early` and `fast` at the end of the try. It learns and drives up to the later place; `change_until` is what is replaced in the run. **Driving on** to the finish, by an agent or a search, is
the test's job, and its finish time is the result.

## 6. Pictures only

**One ray caster for all three:** lidar, depth and pictures are the same rays with other answers. The app's renderer is no way: it uses another interface (wgpu), so its pictures would have to leave the card.
- **Cost** *(tried, on the collision shapes and without textures)*: 84 x 84 for **1024 cars in 1.4 to 1.8 ms**. The game's visible models have more triangles, and textures cost more; I expect several times that, still possible.
- **Memory:** 128 steps of 1024 cars in 84 x 84 with three colours are 2.6 GB. So one grey channel, or fewer cars.
- **Lost against the game:** the DS's own look (its blending, fog, dithering, 256 x 192), other cars, effects, and the panel. An agent from here would not simply drive in a real DS.
- **What it takes:** the visible models and textures in the tree of boxes, the game's camera, simple light.

## 7. Written down

`make(...)` in Python and a `.toml` file say the same. The file holds all settings, also those left alone, the version, tracks by name and fingerprint, and seeds. Without a word about it, it runs on both processor and card.

| Preset | Sees | Drives on |
|---|---|---|
| `tmds/Beginner-v1` | `car`, `lidar`, `compass` | one track |
| `tmds/Record-v1` | `everything`, `lidar` | one track |
| `tmds/ImprovePart-v1` | as Record | a stretch of a run |
| `tmds/AnyTrack-v1` | as Beginner | many, a fifth kept back |
| `tmds/SensorsOnly-v1` | `car`, `lidar`, `pressed`, stacked | one track |
| `tmds/PicturesOnly-v1` | `picture`, stacked | one track |

**An error says what to do:** `there is no sense "lidr"; did you mean "lidar"?`; `flat=True cannot take "depth", which is an image: leave out flat, or depth`; `"picture" is on the card only: backend="cuda"`.

## 8. Adding a part

**Yours, in Python,** over all cars at once, with numpy or torch as the backend has it:

```python
@sees.part(shape=(1,), low=-1, high=1, honest=True)
def slip(cars):
    return (cars.velocity_m_per_s * cars.left).sum(-1, keepdims=True) / 20
```

**Ours, in Rust,** once for both sides: a function `(given, car, settings, out)`, an entry in the list with its name, shape and range, and a line in the table of the documents. The tests take it from the list: the same on both sides, inside its range, and named in the documents.

## 9. Any approach

**Yes: the environment never knows which method uses it.** There are three doors, and nothing behind one of them needs another.

**Door 1, Gymnasium,** for everything that learns from tries: single, many, on the card. Several processes work, each with its own environment, made inside it *(tried: three processes gave the numbers of one)*. On the card one process is the right number.

**Door 2, moments,** for everything that searches. A *moment* is one car with everything that belongs to its try: the exact state, reward, time, `closer`, clocks, its chance, how it began, **and the buttons that led there**, or it could never become a ghost. So a search and a learner agree on every value.

```python
envs.clone(source, to)            # car source[i] into car to[i], numbers or tensors, one call
kept = envs.moments(cars)         # rows, on the card or brought to the processor
envs.put(kept[rows], cars)        # exactly there again, at any time
envs.hash(cars)                   # 64 bits: "have I been here"; one's own rule is a function over the fields
```

- *(Tried)* On the card this works already with torch alone, because the cars' memory is a tensor: 1024 cars copied after 200 decisions drove on for 300 more like their originals, 307 200 states without a difference, observations, rewards and ends too.
- **Is a restored state exactly the state?** `save` and `clone`: every bit. The row of numbers (`Sim.state`, 732 bytes): it **drives on exactly alike** *(tried: 12 800 states, 20 steps later, none different)*, but what nothing will read any more is 0 in it. So `hash` is made from the row, not from the memory.
- **An archive of hundred thousands:** an estimated 1 to 1.5 KB for a moment, and the buttons as a tree: each moment knows the one it came from and only the buttons since. Today's reserved rows of buttons would take 15 KB each.
- A copy has the same chance as its original, so both would begin their *next* try alike; `clone(..., new_chance=True)` changes that.
- `Sim` gets the same calls, for cars without a task.

**Door 3, whole lists of buttons,** for evolution and polishing:

```python
result = drive(lines, track="Rally B2", start=moment, until=None, backend="cuda")   # lines: tries x steps
result.finish_time_s, result.to_finish_m, result.first_difference_s, result.moments
save_ghost("faster.ghost", result, 17)
```

*(Tried)* The drive that an agent had found on `ral/easy/1` without a ghost, its buttons changed at random at single steps, 4096 versions to the end on the card, the best kept, again and again: **14.73 s became 13.61 s in five minutes**, 1.1 million whole drives; gold is 19.90 s. Driven again, the file is the same drive.

**What each family needs**

| Family | Needs from us | State | First small example |
|---|---|---|---|
| **PPO, PPG, curiosity (RND)** | tries, `final_obs`, rewards by term | there | `ppo.py`, there |
| **PQN** | the same, one number as an action | there | from CleanRL's `pqn.py` (MIT): no store, so it fits best |
| **DQN, C51, Rainbow, QR-DQN, IQN** | a store on the card that keeps *ended* and *cut off* apart; returns over several steps for each car | store missing | IQN from CleanRL's `rainbow_atari.py` (MIT), its idea from [fqf-iqn-qrdqn](https://github.com/toshikwa/fqf-iqn-qrdqn.pytorch) (MIT) |
| **Discrete SAC** | the same store | store missing | CleanRL's `sac_atari.py` |
| **IMPALA, APPO** | environments in several processes, on the processor | works *(tried)* | not ours: plug `gym.make("tmds/...")` into [Sample Factory](https://github.com/alex-petrenko/sample-factory) (MIT) or Ray's RLlib (Apache-2.0) |
| **AlphaZero, Gumbel MuZero** | `clone`, `put`, and a function that gives a state's value | works on the card, without a name yet | not ours: the search asks `clone` and `step` where MuZero asks its learned model. [mctx](https://github.com/google-deepmind/mctx) (Apache-2.0) is JAX and wants the game inside its program; [LightZero](https://github.com/opendilab/LightZero) (Apache-2.0) is PyTorch |
| **Go-Explore** | `moments`, `put`, `hash`; the cells are the user's function | the same | ours, from the paper: **the original code may not be used commercially**, so nothing of it is copied |
| **Beam search, shifting presses** | `clone`, or door 3 | the same | ours: beam search over an existing drive |
| **CMA-ES, genetic algorithms** | door 3; for small networks door 1 with a batch of networks | tried, no name yet | [pycma](https://github.com/CMA-ES/pycma) (BSD) over the moments of the presses; [evotorch](https://github.com/nnaisense/evotorch) (Apache-2.0) |
| **NEAT** | door 1, on the processor | there | [neat-python](https://github.com/CodeReclaimers/neat-python) (BSD) |
| **DreamerV3 and other world models** | door 1; pictures | there but for pictures | not ours: [dreamerv3](https://github.com/danijar/dreamerv3) (MIT). An exact simulator needs no learned one; for pictures it may still pay |
| **JAX** | our tensors through DLPack | not tried: JAX has no CUDA on Windows | copies only (`copy=True`), since JAX takes for granted that nothing changes; PyTorch hands them over in the order of its current stream |

**Examples, one file each, in this order:** PPO, PQN, IQN, beam search, Go-Explore.

**One test for every finished agent,** part of A1. A policy is any function from what it sees to actions, a search's list of buttons included:

```python
table = envs.test(policy, tries=256, chance=True)
```

| Says | |
|---|---|
| How good | the best run found, with its ghost; the share of 256 tries that finish, from slightly different starts, since one start without chance is always the same run; the middle time |
| How it came about | method, steps or drives used, seeds, with or without chance in the actions |
| What it knew | the senses, those that are privileged by name; whether the route was used, and by whom (reward only, or seen); what it learned from (tries, whose drives) |
| On what | tracks, those never driven apart from the others; versions of kit and simulation |

Two tables with the same settings can be compared, whatever made the agents.

## 10. A whole decision in one recorded graph

PyTorch can record what the card does and play it again without the processor (`torch.cuda.CUDAGraph`). It is for later (A11), but the way for it has to be open from the beginning. **It works with our kernels** *(tried)*: one decision with network, random choice, physics, reward, ends and beginning anew, recorded once and played 1000 times
for 512 cars with 6408 ends, gave exactly what an ordinary environment gave with the same actions, and a valid ghost. No times were measured.

| In today's `cuda.py` | In a graph | So |
|---|---|---|
| The kernels, their memory, the chance of each car | fine: all of it lies on the card | |
| New tensors in each step | fine by itself: when played they are the same places again. So what was handed out changes, as with `copy=False` | copy what is to be kept |
| Torch's random numbers | fine: PyTorch moves them on | |
| `_trouble`, a forbidden action | noted by the kernel and brought over also when played | the processor looks at it **outside** |
| `_stream`: waiting for another stream | **recording breaks off with an error** | outside, before |
| `_over` in `NextStep`: a new tensor under the same name | **wrong in silence:** the graph goes on reading the first one. Seen after 65 decisions | a fixed tensor that is written into |
| `Disabled` asks the card whether a car has ended | not possible | not in a graph |
| One's own Python functions | only what they do on the card; what they count in Python is left out in silence | said in the documents |

**`step` therefore gets a core:**

```python
core = envs.core()                 # fixed tensors: core.actions, .seen, .final_obs, .reward, .terminated, .truncated, .paid
core.decide()                      # only starts kernels; may be recorded
envs.check()                       # outside, now and then: forbidden actions, streams
```

`step` is `check`, copying the actions in, `decide`, and handing out copies. The test: `decide` within a graph against `step`, all modes that can. PyTorch's own parts have to run once before recording.

## 11. What has to be right in A1

It can't be added later without breaking names, files or results:

1. The names of parts, terms, ends and actions; shapes and units; that every part says whether it is honest.
2. The dictionary, with masks for lists.
3. Seconds everywhere; `took_s`; the length of a decision as a setting.
4. `terminated` and `truncated` apart, and `final_obs` in every mode.
5. **What a moment holds,** with the buttons that led there and how the try began, and its version. `clone`, `moments`, `put` and `hash` then are small.
6. The rule for tracks that are kept back.
7. The table of the test.
8. The core in fixed memory (10).
9. The file, and the version in the name.

Everything else can come one by one: each sense, term and end is a new entry.

**Thrown away:** the line of the ghost in observation, reward, end and gates. Its results stay in [training.md](training.md) 9 as history. The physics, the race's rules, restarts, named fields, streams and hooks on the card stay (12 there).

**Risks:** the flood on hard tracks (A4 decides how many of the 90 can be used); many tracks at once may need larger networks and much more time than the minutes above; `closer` pays for the shortest way, which is not always the fastest; each choice multiplies what has to be tested, so only the presets are promised to learn.

**Looked at:** Isaac Lab (terms with weights, noise and history for each part, groups; its ray caster drives walking robots over height maps), Gymnasium-Robotics (dictionaries; sparse and dense rewards by name), PufferLib (flattens dictionaries for simple networks), Stable-Baselines3 (an encoder for each part),
TMRL and Linesight (agents for other TrackMania games: lidar from the screen and pictures, but both need a line or lap recorded by a person first).

## 12. Where this differs from the plan

1. **Lidar belongs into A1,** not A5. The bar of A1 is 60 % on Stadium B1 in 4 of 5 trainings: with 64 rays five of five passed it, without them none, at twice the time. The tree of boxes and its equality on both sides are tried. A5 then is depth and height map, or goes.
2. **Copying cars on the card is not missing, only its name.** Moments, archive and `put` work today with torch's own means; A2 can begin with it.
3. **The recorded inner loop** is no longer "nobody has tried it": it works (10), but for two places in our own `step`.
4. **Go-Explore:** besides being no longer looked after, the original code is licensed for non-commercial use only.
5. **Several processes** are tried, no longer "try".
