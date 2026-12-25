# AI training: what comes next

Written on 2026-12-23. **Built so far:** the exact simulation for thousands of cars at once, on processor and graphics card; **A1**, the environment that is put together from parts, without a ghost, with a lidar and one test for all agents ([training.md](training.md) 4, its design in [training-environment.md](training-environment.md)); a PPO example. Everything else here is a plan. This page says **what you can aim for, which methods can be used, and in which order it is built**.

## 1. Aims

| | **Record on one track** | **Improve this part** | **Drive any track** |
|---|---|---|---|
| Trains on | One track, always the same start | One stretch of a run that exists | Many tracks, some kept back |
| May see | Everything, also where it is | The same | What helps anywhere: car, lidar, compass. Never the place on the map |
| Is paid for | Metres made good and the finish; time only as a small part, since alone it teaches to end quickly | Being early, and fast, at a later place | Metres made good and the finish |
| Learning by heart | Is fine: the game does exactly the same each time | Is fine | Is the mistake to look for |
| Judged by | The best time found, **and** the share that finishes from slightly different starts: from one start, without chance, the same agent drives the same run each time | Time at the finish, after the rest was driven anew | The share that finishes on tracks it has **never** driven |
| Methods that fit | Search, IQN, PPO | Search first, then any of the others | PPO, PQN, discrete SAC |

**An aim is no second way of saying things.** It is a ready-made set of the kit's own parts (what it sees, is paid for, when a try ends, tracks, starts), and each of them can be set otherwise:

```python
envs = make("tmds/Record-v1", tracks="Stadium A1")
envs = make("tmds/AnyTrack-v1", tracks=Tracks("sta/*", test=0.2), sees=[sees.car(), sees.lidar(rays=64)])
```

**Improve this part**, in a player's words:

1. **From** a moment of a run that you choose. Everything before it stays as it is. The run has to have its buttons: your own drive, or one that an agent has made. Medal ghosts have none.
2. **Change until** a place on the track, with its lap. (A moment would mean nothing: after a change the car is elsewhere at that time.)
3. **It must still be good at** a later place, usually some seconds on, and it learns and drives up to there. The fastest way through one corner can leave the car badly placed for the next.
4. **After that** the old buttons no longer fit. An agent that knows the whole track, or a search, drives on, and what counts is shown: the time at the finish.

To make it sturdy it can be entered a little differently each time: by changing buttons a few seconds earlier, never by inventing a state. **Part after part:** each is trained from the exact end of the one before; improving an early part makes all later ones invalid, and the program says so.
In the app the stretch is marked in the input editor.

**Many tracks first, then one:** possible if both stages see the same things, so without the place on the map. Whether it is quicker than beginning from nothing is to be tried.

## 2. What each method needs

*There* means: in the package today. *Try* means: should work, nobody has done it.

| Method | Needs from us | State | An example to build on |
|---|---|---|---|
| **PPO** | Many cars, rewards, the last observation of a try | There | Ours, from CleanRL |
| **PQN** | The same; one number as an action (nine choices) | There; try | CleanRL `pqn.py`: plain numbers as they are, no store; `pqn_atari_envpool_lstm.py` with a memory |
| **DQN, C51, Rainbow** | A store for past moments on the card, which keeps *ended* and *cut off* apart; returns over several steps for each car; for C51 and Rainbow a range of values that fits our rewards | Store missing | CleanRL `dqn.py`, `c51.py`, `rainbow_atari.py` (made for pictures: a dense network in place of its first layers) |
| **QR-DQN, IQN** | The same store; a decision every few steps, down to every single one | Store missing | None in CleanRL; its `c51.py` or `rainbow_atari.py` are the nearest to begin with. [Linesight](https://github.com/Linesight-RL/linesight) uses such a method for another TrackMania, but states no licence: read, not copy |
| **Discrete SAC** | The same store | Store missing | CleanRL `sac_atari.py` (pictures, as above) |
| **PPG** | As PPO; from time to time its network also learns the value, so that it needs fewer steps | There; try | CleanRL `ppg_procgen.py`. An experiment, no milestone rests on it |
| **Curiosity** (RND, added to PPO) | A reward of its own beside ours, each logged by itself | There with the kit (A1) | CleanRL `ppo_rnd_envpool.py`. For rewards that come seldom, and for finding ways nobody thought of |
| **From one agent to another** (QDagger) | A finished agent that says what it would do for what the pupil sees | There with the kit | CleanRL `qdagger_dqn_atari_impalacnn.py`. When what the agent sees has changed, or a smaller network is wanted |
| **IMPALA, APPO** | Environments in several programs at once | Tried: three programs gave the numbers of one, each with an environment made inside it | [Sample Factory](https://github.com/alex-petrenko/sample-factory) (APPO, MIT). Not urgent: the physics takes about a tenth of the time here |
| **AlphaZero-style search with a network** | Copying single cars in a batch, on the card; the value of a state | Copying is there (`envs.clone`, A1); the value of a state is the user's | Ours to write, in PyTorch. [mctx](https://github.com/google-deepmind/mctx) is for JAX, which would need our physics as a JAX program. MuZero learns a model of the game; ours is exact |
| **Go-Explore** | Saving exact states, an archive, a rule for "have I been here" | Saving is there (`envs.moments`); the rest is missing | Its paper only: the original code is no longer looked after **and may not be used commercially**, so nothing of it is copied |
| **Shifting presses** | One press a step earlier or later, kept if it is faster, again and again | There (`runs.try` in the app and on the command line); missing in Python | Ours. The simplest of all, and it suits an exact simulator best |
| **Beam search** | Copying single cars; a rule for which to keep, and for leaving out near-twins | Copying is there on both (`envs.clone`, A1) | Ours to write; no network at all |
| **CMA-ES, genetic algorithms** | Many lists of buttons, or many small networks, driven to the end in one call. CMA-ES wants numbers: the moments of the presses | Processor: by a loop; missing on the card | [pycma](https://github.com/CMA-ES/pycma), [evosax](https://github.com/RobertTLange/evosax) |
| **NEAT** | Nothing special; each network has another shape, so it runs on the processor | Try | Libraries of others |
| **World models** (DreamerV3 and others) | Only the usual interface | Try | [dreamerv3](https://github.com/danijar/dreamerv3) (MIT). Of little use while we have the exact simulator; perhaps for learning from pictures |

**So five pieces open the way for nearly everything:**
1. A **store for past moments** on the card (DQN's family, SAC, recorded drives).
2. **Copying and saving single cars** in a batch, on the card too, and inside the environment: with the buttons that led there, or the result can never become a ghost (all searches). *There since A1.*
3. **Lists of buttons**, thousands at once, from any saved moment to the end (evolution, beam search, polishing).
4. **How long a decision lasts** as a free choice, down to one step; with it everything that is about time is given in **seconds**, the discount too: 0.99 looks about 7 seconds ahead at 15 decisions a second, but only 1.7 at one for each step. *There since A1.*
5. **One test for every finished agent**, whatever it has learned with. *There since A1.*

## 3. Networks and memory

These are not methods but parts of the network. They can be used with most methods above.

| Part | What it is good for here | Needs from us | When |
|---|---|---|---|
| **Cross-attention over the road** | An agent for any track: it looks at the pieces of road near it, bends, jumps and surfaces, and picks what matters now | Two new senses, lists with a mark for "no more": `pieces_near`, without an order; `road_ahead`, in the order in which one drives them. The second **gives away the way**, and says so | With *any track*; compared with lidar, and with a plain network on the same list, which may do as well |
| **Attention over other things** (cars, obstacles) | A changing number of others | The same kind of list. **Hardly needed now:** in this game nobody touches you, since rivals are ghosts. It costs nothing extra once `road_ahead` is there | Later, if there are races where cars meet |
| **Transformer with a memory** (GTrXL) | When one moment doesn't tell enough: lidar or pictures only | Whole tries in order, and a mark where one begins | After the simple ways: a few past moments together, then an LSTM (CleanRL `ppo_atari_lstm.py`). CleanRL's `ppo_trxl` is one to begin with. **Not needed** when an agent sees everything, its own time limits included |
| **Decision Transformer** | Learns from recorded drives, good and bad, and is told a time to aim for | A collection of drives with what was seen, pressed and earned; the time that is still left as an input | With recorded drives (A8). It is good at repeating what is in its drives, not at beating them: then a method of section 2 goes on from there. Examples: [CORL](https://github.com/corl-team/CORL) (Apache-2.0), the [original](https://github.com/kzl/decision-transformer) (MIT) |

**No ghosts by default.** Agents learn on their own. Recorded drives are only used by who chooses A8, and the first collection is made by our own agents while they learn: from the first crashes to the best run. A person's own drives can be added by choice; medal ghosts can't be
imitated, since they hold no gas and brake. Every result says what it learned from.

The network is put together from what was picked: a small encoder for each sense, joined, then a memory if wanted, then the decision. Each of these can be the user's own PyTorch module.

## 4. What CleanRL gives us

Its files were looked at on 2026-12-23. It is MIT: a file that we adapt keeps its licence text, as `ppo.py` does.

**Each file needs a small conversion.** CleanRL is fixed to Python below 3.11 and Gymnasium 0.29.1; our package needs Gymnasium 1.1 or newer, where a try begins anew in another way. That is what we have done for `ppo.py`. Files made for pictures get a dense
network in front, or the one that is put together from what was picked (3).

| Use | Files | Where |
|---|---|---|
| **We bring it, tested** | `ppo.py` (there), `pqn.py` | A6 |
| **We bring it for its milestone** | `ppo_atari_lstm.py`, `ppo_trxl` | A7 |
| | `qdagger_dqn_...py` | A8 |
| **A page says how** | `dqn.py`, `c51.py`, `rainbow_atari.py`, `sac_atari.py`, `ppo_rnd_envpool.py` (curiosity), `ppg_procgen.py` | A6 |
| **We learned from it** | `ppo_continuous_action_isaacgym`: everything stays on the card. Ours does so already | Done |
| **For later, if at all** | JAX files (`..._xla_jax_scan.py`, `dqn_jax.py`): our tensors can be handed to JAX, but our physics is no JAX program, so it can't be melted into one with the learning | A11 |
| | `ppo_atari_multigpu.py`: for more than one graphics card | A11 |
| | `ppo_pettingzoo_ma_atari.py`: for cars that race each other. In our simulation each car is alone on the track | Not planned |

**For every example, from the beginning:** the same switches on the command line, a log for TensorBoard, Weights & Biases only if somebody asks for it (it sends data away), fixed seeds. CleanRL's `tuner_example.py` shows how to let the computer look for good settings; ours comes with the
fair test (A1), since a search for settings needs a number to go by.

**Beside CleanRL:** [CORL](https://github.com/corl-team/CORL) for recorded drives (A8). [LeanRL](https://github.com/meta-pytorch/LeanRL) showed how to make the same kind of files quicker; it is no longer looked after, and is not needed for it: PyTorch
has all of it.

**Quicker with PyTorch alone (A6, A11).** Most of our time goes into the network and the learning, so this is where it counts. Looked up in PyTorch's source on 2026-12-23:

1. **`torch.compile`** for the update and for `get_action_and_value`. `mode="reduce-overhead"` records CUDA graphs **by itself**; so a function gets either that mode, or the usual mode and a graph of our own around it (`tensordict`'s `CudaGraphModule`
   does the latter). Not one inside the other. PyTorch promises no gain, and leaves out graphs that change their inputs.
2. **`capturable=True` in Adam**, since its step is recorded too; the learning rate then has to be a tensor that is written into, or the falling rate would stay as it was when recorded.
3. **The whole inner loop** (network, buttons, physics, what it sees, reward) as one CUDA graph. Our kernels run on PyTorch's own stream, so they can be recorded like PyTorch's. **Tried, and it works:** a decision with network and random choice, recorded once and played again, gives what an ordinary environment gives, and a test keeps it so (`envs.core.decide()`, A1). It needed from us:
   - memory that is always the same;
   - nothing that asks the card for an answer, and nothing that the processor counts along: work on the processor is left out when a graph is played again, without a word. Our late check for a forbidden button and our waiting between streams are
     outside (`envs.check()`);
   - the same shapes always. Ours are.
4. **Proof:** the same drives, number for number, with and without the graph. PyTorch warns that breaking some of these rules gives wrong numbers in silence.

LeanRL reported up to 6.8 times for PPO on Atari and 5.7 for SAC, on a data centre's card and against files that copy between processor and card. Ours no longer copies, so less is left to gain; how much, only a try can say.

## 5. Milestones

| | Milestone | What it brings | Done when |
|---|---|---|---|
| **A1**, built | **The kit and one fair test** | Pick what it sees, is paid for, when a try ends; compass, **lidar** on processor and card; the distance to the finish without a ghost; copying cars with their buttons; one test and one table for all agents | At least 60 % of 256 tries finish `sta/easy/0` (Stadium B1) in 4 of 5 trainings, without a ghost anywhere. *Reached with chance in the actions: 68.4, 66.8, 69.1, 66.4, 64.8 %, and 10 of 10 with five more, the lowest 61.7 %; on the card 66.0 % in one training. Without chance only 2 of 10* |
| **A2** | **Improve this part** | Places with their lap, and ends and pay there; shifting presses, beam search; the stretch marked in the input editor | Five drives get faster within a fixed computing time, proven by driving them again; compared with PPO in the same time |
| **A3**, begun | **Watch them learn** | *There: one file with the tries of a training, `tries.ghostpack`.* In the app: many agents at once, the best one marked, a slider over the training; their drives as ghosts, marked as a program's | Somebody without Python can follow a training that runs |
| **A4** | **Distances one can trust** | False shortcuts found by letting cars try them; a page that shows each track's distances | Right within 10 % on a number of tracks that is fixed beforehand; the kit names the others |
| **A5** | **What the lidar is worth** | The lidar itself came with A1, since without it no agent reached A1's bar. Left are its proof and its costs: how many rays, heights and metres, on several tracks. Depth pictures are in A9. If A7 answers it on the way, this one falls away | A table of sizes against share finished and time, several seeds each |
| **A6** | **More ways to learn** | PQN; then the store on the card and IQN; pages for the others; `torch.compile` for the update | Each better than PPO at something that is named, or left out |
| **A7** | **Any track** | Many tracks at once, starts anywhere, a plain network first; then `pieces_near`, cross-attention, memory | Share finished on tracks never driven, over several splits; attention and memory only stay if they beat the plain network |
| **A8** | **Learning from drives and from other agents** | Collections of our agents' drives, imitation, Decision Transformer, QDagger | Told "60 s" and "58 s", it lands within a stated margin |
| **A9** | **Eyes** | Depth camera, then pictures drawn on the card | An agent that sees only pictures finishes one track, with its share told |
| **A10** | **Go-Explore, and search with a network** | An archive of moments; an AlphaZero-style search on the exact simulator | Finds a way that the searches of A2 don't |
| **A11** | **Faster and larger** | The whole inner loop as one CUDA graph; a search for good settings; if somebody needs it JAX and several cards | The same drives, number for number, in less time |

```text
A1 kit, test -+-> A2 improve a part ---------------------------> A10 deeper search
              +-> A3 watch them learn
              +-> A4 distances -> A5 lidar -+-> A7 any track -> A9 eyes
              +-> A6 more ways to learn ----+-> A8 drives, teachers
                                            +-> A11 faster
```

**Order, and why.** Without a kit and one fair test nobody can tell which method is better. **A2 comes early** because it needs no training and polishes drives that exist; whether it also finds a fast drive from nothing quicker than PPO is open: PPO needed half a minute for a best of 1:01.1 to 1:03.5 on a race whose gold
is 1:02.2 (0:58.5 was the prototype, before the kit). A4 and A7 build on each other; A5 is small. A9 to A11 are the largest and can wait.

**Recorded drives need no large files:** track, start, buttons and version are enough, since everything an agent would have seen can be worked out again, for any choice of senses.

**What we promise.** We build and test the examples named here, so that each of them runs and learns. For all other methods we keep the doors open: the usual interface, exact states, lists of buttons, tensors that never leave the card. Whether a method of
somebody else's then learns well is theirs to find out.

## 6. Risks

- **An agent for any track may stay weak.** Loops and jumps already defeat the first agents, on at least one track because the distance had a false shortcut: so A4 comes before A7. Then easier tracks first, and starts anywhere.
- **A discounted reward for getting closer** can make standing still nearly as good as finishing. The usual one is plain metres, with respawning not among the actions.
- **Small print of our numbers:** the physics took a tenth of the time with a small network on the processor, without lidar or pictures.
- **Too many choices.** Each one multiplies what has to be tested. So there are few presets that are promised to learn, and everything else is marked as an experiment.
- **Unfair comparisons.** Methods are compared by the same test, with several seeds, with what they saw and how many steps they used.
- **Finding faults instead of lines.** Searches will find places where the game itself goes wrong. That is interesting and allowed, but marked, and never where the simulation has to stop ([collision.md](../formats/collision.md) 3.4).

*Methods looked up in December 2026: [PQN](https://arxiv.org/abs/2407.04811), [IQN](https://arxiv.org/abs/1806.06923), [discrete SAC](https://arxiv.org/abs/1910.07207), [IMPALA](https://arxiv.org/abs/1802.01561),
[Go-Explore](https://arxiv.org/abs/2004.12919), [GTrXL](https://arxiv.org/abs/1910.06764), [Decision Transformer](https://arxiv.org/abs/2106.01345); the files of [CleanRL](https://github.com/vwxyzjn/cleanrl).*
