# The driving physics on the GPU: an experiment

2026-12-23, on an RTX 5070 Ti (driver 610.88) under Windows 11. **It works:** `tmds-sim`, compiled from the same source files, runs as a
CUDA kernel and gives the same state as on the CPU, bit for bit. In the final run 80 430 000 whole states were compared, and none differed.
Speed was not measured. Everything is in `cuda/`, outside the cargo workspace; at first it was in `experiments/gpu-sim`.

**Since then** it has become `backend="cuda"` of tmds-py: [training.md](training.md) 12. What has changed with that is said here; the numbers below are those of the experiment.

## Build and run

In PowerShell, in `cuda`; needs Visual Studio 2022 with C++, rustup and an NVIDIA card of the RTX 50 series:

```powershell
$env:TMDS_ROM = "C:\path\to\the.nds"
./setup.ps1                              # once: 1 minute, everything goes into tools/ (git-ignored), nothing is installed
./build.ps1                              # the first time 4 minutes, then seconds
./target/release/gpu-sim.exe all         # every test, short; `long.ps1` is the final run below, 3 minutes
./build-python.ps1                       # `tmds_py._cuda`, for backend="cuda"; -Python <python.exe> for an installed tmds_py
```

Then `python crates/tmds-py/tests/compare_cuda.py` compares the environments on card and processor, 5 minutes for each mode (`--modes`).

`gpu-sim.exe` without a command lists the others. `mistakes.ps1` puts deliberate mistakes into the GPU's side.

## The way: one source

NVIDIA's [cuda-oxide](https://github.com/NVIDIA/cuda-rust) (commit `42786cc8`, version 0.5.0, "early-stage research project") is a backend
for rustc 1.99.1 that turns Rust functions into kernels. No C++ port was needed.

- **The kernel** (`src/kernels.rs`) is a few lines: each thread takes its car and calls `tmds_sim::step`. So also for `World::start`,
  `step_car` and `cast_rays`.
- **The source** is `crates/tmds-sim/src` itself. `same/` has manifests that compile it twice, for the CPU and for the GPU, so that a deliberate mistake can be put into one side alone. The sine table is made by the compiler in tmds-core itself, for both.
- **The tracks are not flattened.** A `World` is copied to the GPU as one block whose inner addresses are moved to where it lies there (`src/image.rs`), so its `Arc`s and `Vec`s work in the kernel as they are. The 90 races take 31 MB. Every car has its own track.
- The physics has no floating-point instruction. Observations and rewards do: all of them round as on the processor.

**Three small changes in `crates/tmds-sim`,** for things the compiler cannot translate yet. They mean the same; the crate's tests pass, and
so do the comparisons with the game's own code and with the six recorded drives (`tmds-oracle`, 14 tests):

| Where | Was | Is | The compiler's message |
|---|---|---|---|
| `math.rs`, `unit` and `without_part_along` | `v == [0; 3]` | `v[0] \| v[1] \| v[2] == 0` | intrinsic `raw_eq` is not yet supported |
| `near.rs`, `bring_in` | `slots.contains(&piece)` | `slots.iter().any(..)` | `memchr_aligned` has no in-module `mir.func` |
| `physics.rs`, the world's edges | `for (beyond, edge) in [..]` | `for &(beyond, edge) in &[..]` | transmute of an aggregate with `bool` is not byte-faithful |

## What was compared

The host program gives both sides the same buttons and compares every field of every car after every step; a difference is reported with
track, car, step and field. The CPU's side is the original crate. Final run (`long.ps1`):

| Test | How much |
|---|---|
| Arithmetic: products, quotients, square root, vectors, matrices, turns; edge and random numbers | 2 000 000 sets, 78 answers each |
| Rays, up to 10 at once; 234 219 of them exactly at the limit where a triangle stops counting | 600 000 bundles, 3 301 849 rays |
| Single steps from made-up states, one in eight with absurd numbers up to ±2^31 | 1 800 000 |
| Drives from the countdown, 4000 steps per car: the 90 races (8 of them with both balloon shapes), 6272 cars | 25 088 000 states |
| The same on the 33 platform and puzzle tables with their own rules, 2112 cars | 8 448 000 states |
| The races under the test drive's rules, 3136 cars | 12 544 000 states |
| Drives of 150 steps from 229 000 made-up moments of a race | 34 350 000 states |
| The six drives recorded from the real game | 10 588 states; the finish time is the game's, 28.797 s |

On the races two of eight drivers follow a medal ghost's line almost all the time, three do so with wild stretches, and three are wild;
the other tables have no ghosts, so there all are wild.

**Reached in the drives,** in the final run: corner hits 6 076 666, boost 713 073, trap 8 360 910, loop 154 930, half loop 343 767, upside
down 3 616 849, put back to the start 42 393 and to a checkpoint 19 665, checkpoints 30 948, laps 1114, finishes 14 713, stops at a sixth
near piece 49. Each program run prints the whole list. Surface 4 exists on no track and was reached from made-up states only.

**Does the comparison find anything?** Of 12 deliberate mistakes in the GPU's source (a rounding, a limit off by one, an order of tests, a
forgotten value) all 12 are caught. The first version missed one, `facing < 16` for `<= 16`; since then the rays at that limit are made
on purpose. Single bits changed in the GPU's memory are found in the same step and named, unless they change nothing on the CPU either.

**Differences found between CPU and GPU: none,** at any time.

## What was hard

- **Not the physics.** From the first build of the compiler to the first whole step on the GPU there were only the three constructs above.
- `rustfmt` is needed to build cuda-oxide's host crates on Windows, though its book says otherwise. Without it: "expected `u32`, found `i32`"
  in `cuda-core`.
- Cargo confuses the workspaces of this repository and of cuda-oxide when both are used by path; hence the manifests in `same/`.
- **Managed memory must be freed before the program ends.** Left to Windows, 64 MB took 8 seconds and 512 MB over 100, with the program
  already done. So there is none any more: the tracks lie in ordinary memory of the card, which goes with the program.
- cuda-oxide wants CUDA 13; the installed 12.8 is too old. `setup.ps1` unpacks the needed parts of 13.3.1 into `tools/`.

## From an experiment to an option

- **Upkeep:** one source. What cannot be translated stops the build with a message and did not once give a wrong result. Expect a rewritten
  line now and then, and run `long.ps1` after each change of the compiler, which is young and pinned to one Rust version.
- **Done:** the sine table; and for training observations, rewards, ends and starting single cars again, on memory that is torch's own ([training.md](training.md) 12).
- **Other cards:** the kernels are built for `sm_120a` (RTX 50). cuda-oxide supports older ones from `sm_80` (RTX 30) with `--arch`.
- **Without an NVIDIA card** there is no GPU version, and none is needed for the results: the CPU's are the same.
- **Linux** is cuda-oxide's main system, but the scripts here are for Windows.
- **CI** can build the kernels without a card, but not compare.
- Whether it is worth it is still the question of [gpu-training.md](gpu-training.md): how much of the training the physics takes.

## Not verified

- Speed, any other card or driver, and Linux.
- The long run (`long.ps1`) has not been repeated since the changes for `backend="cuda"`, only the short one (`all`): 13.6 million whole states and the six recorded drives, none different, and five of the twelve deliberate mistakes, all caught.
- `step_frames` with more than one picture per update, the trace and ghost recording on the GPU, spring steering (no car has it), and the
  bounce of network races.
- That Rust lays out the state alike in both crates is checked while the tests run, not promised by the language.
