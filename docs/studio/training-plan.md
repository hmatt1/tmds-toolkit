# AI training: what comes next

Written on 2026-12-23. **Built so far:** the exact simulation for thousands of cars at once, a Gymnasium environment, a PPO example. Everything else here is a plan. How the environment is put together from parts (what an agent sees, what it is
paid for, when a try ends) is a design of its own; this page says **what you can aim for, which methods can be used, and in which order it is built**.

## 1. Two aims, one kit

| | **Record on one track** | **Better in one part** | **Drive any track** |
|---|---|---|---|
| Trains on | One track, always the same start | One stretch of it, from many starts just before it | Many tracks, some kept back |
| May see | Everything, also where it is and what time it is | The same | Only what helps anywhere: car, lidar, the road ahead. Never the place on the map |
| Is paid for | Time | Time at a place **behind** the stretch | Getting closer to the finish, finishing |
| Learning by heart | Is fine: the game does exactly the same each time | Is fine | Is the mistake to look for |
| Judged by | Its best time, and how often it gets there | Time saved in the whole run | Tracks that it has **never** driven |
| Methods that fit | IQN, search, evolution | Search, evolution, IQN | PPO, PQN, discrete SAC |

It is one setting, not three programs:

```python
goal = Record("Stadium A1")
goal = Section("Stadium A1", first="checkpoint 1", last="checkpoint 2", judged_at="finish")
goal = AnyTrack("sta/*", kept_back=0.2)
```

**Why a stretch is judged behind its end.** The fastest way through one corner can leave the car badly placed for the next. So what counts is the time at a later place, at best the finish. That has a price: after a change the old buttons no longer fit what
comes after, so the rest is driven anew, by the agent or by a search.

**What a person can set for a stretch:** where it begins and ends (checkpoint, metre, moment, or marked in the app's input editor); from where it is entered (always the same state, or many slightly different ones, which makes it sturdier); what is
judged (time at a later place, speed at the end, both with weights); what stays as it is (everything before; if wanted the buttons after). A **run in parts** trains one stretch after the other and joins them, each beginning where the one before ended.

**In between:** learn on many tracks first, then go on with one. That is often quicker than beginning from nothing, and needs only that both stages see the same things.

## 2. What each method needs

*There* means: in the package today. *Try* means: should work, nobody has done it.

| Method | Needs from us | State | An example to build on |
|---|---|---|---|
| **PPO** | Many cars, rewards, the last observation of a try | There | Ours, from CleanRL |
| **PQN** | The same; one number as an action (nine choices) | There; try | CleanRL `pqn.py`: plain numbers as they are, no store; `pqn_atari_envpool_lstm.py` with a memory |
| **DQN, C51, Rainbow** | A store for past moments, some of it on the card; returns over several steps; for Rainbow important moments drawn more often | Store missing | CleanRL `dqn.py`, `c51.py`, `rainbow_atari.py` (made for pictures: a dense network in place of its first layers) |
| **QR-DQN, IQN** | The same store; a decision every few steps, down to every single one | Store missing | None in CleanRL; its `c51.py` or `rainbow_atari.py` are the nearest to begin with. [Linesight](https://github.com/Linesight-RL/linesight) uses such a method for another TrackMania, but states no licence: read, not copy |
| **Discrete SAC** | The same store | Store missing | CleanRL `sac_atari.py` (pictures, as above) |
| **PPG** | As PPO; it learns the value in phases of its own, which is meant to help on levels never seen | There; try | CleanRL `ppg_procgen.py`. For *any track* |
| **Curiosity** (RND, added to PPO) | A reward of its own beside ours, each logged by itself | There with the kit (A1) | CleanRL `ppo_rnd_envpool.py`. For rewards that come seldom, and for finding ways nobody thought of |
| **From one agent to another** (QDagger) | A finished agent as teacher, and its moments in the store | Store missing | CleanRL `qdagger_dqn_atari_impalacnn.py`. When what the agent sees has changed, or a smaller network is wanted |
| **IMPALA, APPO** | Environments in several programs at once | Try | [Sample Factory](https://github.com/alex-petrenko/sample-factory) (APPO, MIT). Not urgent: the physics takes about a tenth of the time here |
| **AlphaZero-style search with a network** | Copying single cars in a batch, on the card; the value of a state | Copying missing | [mctx](https://github.com/google-deepmind/mctx) (JAX, Apache-2.0). MuZero learns a model of the game; ours is exact, so the search can use the real one |
| **Go-Explore** | Saving exact states, an archive, a rule for "have I been here" | Saving is there; the rest is missing | Its paper; the original code is no longer looked after |
| **Beam search** | Copying single cars; driving many lists of buttons at once | In the app as `runs.try`; missing in Python | Ours to write; no network at all |
| **CMA-ES, genetic algorithms** | Driving many lists of buttons, or many small networks, to the end in one call | Missing in Python | [pycma](https://github.com/CMA-ES/pycma), [evosax](https://github.com/RobertTLange/evosax) |
| **NEAT** | Nothing special; each network has another shape, so it runs on the processor | Try | Libraries of others |
| **World models** (DreamerV3 and others) | Only the usual interface | Try | [dreamerv3](https://github.com/danijar/dreamerv3) (MIT). Of little use while we have the exact simulator; perhaps for learning from pictures |

**So five pieces open the way for nearly everything:**
1. A **store for past moments** on the card (DQN's family, SAC, recorded drives).
2. **Copying and saving single cars** in a batch, on processor and card (all searches).
3. **Lists of buttons**, thousands at once, from any saved moment to the end (evolution, beam search, polishing).
4. **How long a decision lasts** as a free choice, down to one step.
5. **One test for every finished agent**, whatever it has learned with.

## 3. Networks and memory

These are not methods but parts of the network. They can be used with most methods above.

| Part | What it is good for here | Needs from us | When |
|---|---|---|---|
| **Cross-attention over the road ahead** | An agent for any track: it looks at the next pieces of the road, bends, jumps and surfaces, and picks what matters now | A new sense, `road_ahead`: the next pieces as a list (place and direction as seen from the car, width, surface, kind), with a mark for "no more" | With *any track*; compared with lidar, and with both |
| **Attention over other things** (cars, obstacles) | A changing number of others | The same kind of list. **Hardly needed now:** in this game nobody touches you, since rivals are ghosts. It costs nothing extra once `road_ahead` is there | Later, if there are races where cars meet |
| **Transformer with a memory** (GTrXL) | When one moment doesn't tell enough: lidar or pictures only | Whole tries in order, and a mark where one begins | After the simple ways: a few past moments together, then an LSTM (CleanRL `ppo_atari_lstm.py`). CleanRL's `ppo_trxl` is one to begin with. **Not needed** when an agent sees everything |
| **Decision Transformer** | Learns from recorded drives, good and bad, and is told a time to aim for | A collection of drives with what was seen, pressed and earned; the time that is still left as an input | With recorded drives (A6). It is good at repeating what is in its drives, not at beating them: then a method of section 2 goes on from there. Examples: [CORL](https://github.com/corl-team/CORL) (Apache-2.0), the [original](https://github.com/kzl/decision-transformer) (MIT) |

**No ghosts by default.** Agents learn on their own. Recorded drives are only used by who chooses A6, and the first collection is made by our own agents while they learn: from the first crashes to the best run. A person's own drives, or medal ghosts (which
have no buttons, only steering), can be added by choice, and every result says what it learned from.

The network is put together from what was picked: a small encoder for each sense, joined, then a memory if wanted, then the decision. Each of these can be the user's own PyTorch module.

## 4. What CleanRL gives us

Its files were looked at on 2026-12-23. It is MIT: a file that we adapt keeps its licence text, as `ppo.py` does.

**Each file needs a small conversion.** CleanRL is fixed to Python below 3.11 and Gymnasium 0.29.1; our package needs Gymnasium 1.1 or newer, where a try begins anew in another way. That is what we have done for `ppo.py`. Files made for pictures get a dense
network in front, or the one that is put together from what was picked (3).

| Use | Files | Where |
|---|---|---|
| **We bring it, tested** | `ppo.py` (there), `pqn.py`, `ppo_rnd_envpool.py` | A4 |
| **We bring it for its milestone** | `ppg_procgen.py`, `ppo_atari_lstm.py`, `ppo_trxl` | A7 |
| | `qdagger_dqn_...py` | A6 |
| **A page says how** | `dqn.py`, `c51.py`, `rainbow_atari.py`, `sac_atari.py` | A4 |
| **We learned from it** | `ppo_continuous_action_isaacgym`: everything stays on the card. Ours does so already | Done |
| **For later, if at all** | JAX files (`..._xla_jax_scan.py`, `dqn_jax.py`): our tensors can be handed to JAX, but our physics is no JAX program, so it can't be melted into one with the learning | A10 |
| | `ppo_atari_multigpu.py`: for more than one graphics card | A10 |
| | `ppo_pettingzoo_ma_atari.py`: for cars that race each other. In our simulation each car is alone on the track | Not planned |

**For every example, from the beginning:** the same switches on the command line, a log for TensorBoard, Weights & Biases only if somebody asks for it (it sends data away), fixed seeds. CleanRL's `tuner_example.py` shows how to let the computer look for good settings; ours comes with the
fair test (A3), since a search for settings needs a number to go by.

**Beside CleanRL:** [CORL](https://github.com/corl-team/CORL) for recorded drives (A6). [LeanRL](https://github.com/meta-pytorch/LeanRL) showed how to make the same kind of files quicker; it is no longer looked after, and is not needed for it: PyTorch
has all of it.

**Quicker with PyTorch alone (A10).** Most of our time goes into the network and the learning, so this is where it counts. Looked up in PyTorch's source on 2026-12-23:

1. **`torch.compile`** for the update and for `get_action_and_value`. `mode="reduce-overhead"` records CUDA graphs **by itself**; so a function gets either that mode, or the usual mode and a graph of our own around it (`tensordict`'s `CudaGraphModule`
   does the latter). Not one inside the other. PyTorch promises no gain, and leaves out graphs that change their inputs.
2. **`capturable=True` in Adam**, since its step is recorded too; the learning rate then has to be a tensor that is written into, or the falling rate would stay as it was when recorded.
3. **The whole inner loop** (network, buttons, physics, what it sees, reward) as one CUDA graph. Our kernels run on PyTorch's own stream, so they can be recorded like PyTorch's, but **nobody has tried it**. It needs from us:
   - memory that is always the same: today each step hands out new tensors (`copy=False` is the beginning of it);
   - nothing that asks the card for an answer, and nothing that the processor counts along: work on the processor is left out when a graph is played again, without a word. Our late check for a forbidden button and our waiting between streams have to
     move outside;
   - the same shapes always. Ours are.
4. **Proof:** the same drives, number for number, with and without the graph. PyTorch warns that breaking some of these rules gives wrong numbers in silence.

LeanRL reported up to 6.8 times for PPO on Atari and 5.7 for SAC, on a data centre's card and against files that copy between processor and card. Ours no longer copies, so less is left to gain; how much, only a try can say.

## 5. Milestones

| | Milestone | What it brings | Done when |
|---|---|---|---|
| **A1** | **The kit** | Pick what it sees, is paid for, when a try ends; the compass; the distance to the finish without a ghost | A beginner's agent finishes an easy race without ever having seen a ghost |
| **A2** | **Lidar, and distances one can trust** | Lidar on processor and card; false shortcuts found by letting cars try them | The distance is right on a stated number of the 90 races, and the kit says which |
| **A3** | **Aims and one fair test** | `Record`, `Section`, `AnyTrack`; tracks kept back; one test and one table for all agents | The same agent, tested twice, gives the same table |
| **A4** | **More ways to learn** | PQN first, then curiosity (RND), both without a store; then the store on the card and IQN; pages for DQN, C51, Rainbow and SAC | Each example finishes the race of A1, several seeds, numbers told honestly |
| **A5** | **Search without a network** | Copying cars, lists of buttons; beam search that polishes a drive, evolution, Go-Explore | A drive of a person gets faster, proven by driving it again; the result opens in the input editor |
| **A6** | **Learning from drives and from other agents** | Collections of drives, imitation, Decision Transformer; a new agent taught by a finished one (QDagger) | An agent told "0:60" and "0:58" drives accordingly on a track it knows |
| **A7** | **An agent for any track** | `road_ahead` with cross-attention, PPG, stacked moments, LSTM, transformer memory | On tracks never driven, shown to be better than without it, or left out |
| **A8** | **Eyes** | Depth camera, then pictures drawn on the card | An agent that sees only pictures finishes one track |
| **A9** | **Search with a network** | An AlphaZero-style search on the exact simulator | Beats the same network without the search |
| **A10** | **Faster and larger** | `torch.compile` and CUDA graphs, first for the update, then for the whole inner loop; a search for good settings; JAX; several cards | The same drives, number for number, in less time. The first step (points 1 and 2) can come with A4 |
| **Along the way** | **In the app** | Watch agents learn; mark a stretch in the input editor and send it to training; open the result as a ghost; compare agents | |

```text
A1 kit -> A2 lidar, distances -> A3 aims, fair test -+-> A4 ways to learn -+-> A7 any track -> A8 eyes
                                                     |                      +-> A6 recorded drives
                                                     +-> A5 search ----------> A9 search with a network
```

**Order, and why.** A1 to A3 first: without a trustworthy distance and one fair test, nobody can tell which method is better. Then A4 and A5 side by side: they share little code. **A5 is the quickest way to faster drives on one track**, since the simulator is
exact and it needs no training. A7 is only worth it once agents drive many tracks at all. A8 and A9 are the largest.

**What we promise.** We build and test the examples named here, so that each of them runs and learns. For all other methods we keep the doors open: the usual interface, exact states, lists of buttons, tensors that never leave the card. Whether a method of
somebody else's then learns well is theirs to find out.

## 6. Risks

- **An agent for any track may stay weak.** Loops and jumps already defeat the first agents. Easier tracks first, starts anywhere on a track, and more training are the first answers.
- **Too many choices.** Each one multiplies what has to be tested. So there are few presets that are promised to learn, and everything else is marked as an experiment.
- **Unfair comparisons.** Methods are compared by the same test, with several seeds, with what they saw and how many steps they used.
- **Finding faults instead of lines.** Searches will find places where the game itself goes wrong. That is interesting and allowed, but marked, and never where the simulation has to stop ([collision.md](../formats/collision.md) 3.4).

*Methods looked up in December 2026: [PQN](https://arxiv.org/abs/2407.04811), [IQN](https://arxiv.org/abs/1806.06923), [discrete SAC](https://arxiv.org/abs/1910.07207), [IMPALA](https://arxiv.org/abs/1802.01561),
[Go-Explore](https://arxiv.org/abs/2004.12919), [GTrXL](https://arxiv.org/abs/1910.06764), [Decision Transformer](https://arxiv.org/abs/2106.01345); the files of [CleanRL](https://github.com/vwxyzjn/cleanrl).*
