# Training on the GPU: is it worth it?

**Decided by the owner on 2026-12-23: yes, all of it on the card.** Not for its speed, which was not measured: they want it this way. How it was built, and its limits: [training.md](training.md) 12. It is an option; the
processor's version stays and is the same to the last bit.

What follows is the older estimate, from before that.

Researched on 2026-12-23. **Not yet.** Nothing here was measured except the first row; the rest are estimates (E) or published figures (P).

| | Physics steps per second | A simple agent, 100 million decisions* | Effort |
|---|---|---|---|
| One core today (Ryzen 9 9950X) | 1.1 to 1.4 million, measured | about 8 minutes (E) | none |
| All 16 cores | 15 to 25 million (E) | about 2 minutes (E) | small |
| GPU (RTX 5070 Ti) | 20 to 150 million (E) | just under 2 minutes (E) | large |

*4 physics steps per decision, 4096 cars, 1 microsecond of network work per decision. How many decisions an agent needs here is not known.

**Why not yet:** running and training the network costs about 1 microsecond per decision ([Isaac Lab, Cartpole](https://isaac-sim.github.io/IsaacLab/v2.3.2/source/overview/reinforcement-learning/performance_benchmarks.html), P),
which caps training near a million decisions per second however fast the physics is. A GPU version would shorten training by a factor of about 1.0 to 1.3 (E).

**The experiment that settles it:** train with the real simulation on all cores, then with a stand-in that returns stored observations at once.

- Less than 1.5 times faster with the stand-in: the physics is not the brake, stop.
- At least 2 times faster, in a setup people really use, with the cars stepping while the network learns: port only the ray casting as a test. Go on if no bit differs, it builds on
  Windows unpatched, and it is at least 5 times faster than all cores.

**If it comes to that,** compile the same Rust with NVIDIA's [cuda-oxide](https://github.com/NVIDIA/cuda-rust) (alpha today) instead of writing the physics a second time.

**Cheaper gains first:** all cores; starting each episode from a saved state after the countdown; a decision every 4 steps; `torch.compile`; stepping while learning; link-time optimisation.

**What the Python side does from the start,** so that a GPU version changes nobody's script: one batched class with `backend` and `device`; tensors on the chosen device in buffers allocated once; rewards
over the whole batch; a declared autoreset mode; `send` and `recv` beside `step`; versions of physics and observations in the environment's name; named fields, never the raw state.
