# Teach a computer to drive

A program learns to drive TrackMania DS by itself: 256 cars try at once, at first with buttons at random. Nobody shows it how. You need **Python 3.11 or newer** and **your own game file**, which stays on your computer.

**1. Install it.** Download `tmds_py-…-win_amd64.whl` from the [newest release](https://github.com/hmatt1/tmds-toolkit/releases/latest), open a terminal in that folder, and type, with the file's whole name:

```powershell
python -m venv tmds
tmds\Scripts\pip install "tmds_py-….whl[train]"
```

Everything goes into the folder `tmds`. No release there yet? Then [build it from the repository](#build-it-yourself), also with one command.

**2. Train it** on the race Stadium B1:

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
tmds\Scripts\tmds-train --track "Stadium B1"
```

**After 10 to 20 seconds the first cars finish, and after half a minute it is done** (measured on 4 cores of a fast desktop computer; a laptop may take a minute or two). Then about two of three tries reach the finish.

**3. Watch it learn.** Open the [toolkit](https://hmatt1.github.io/tmds-toolkit/) with your game and add the file `tries.ghostpack` from the folder `runs`, which is now beside `tmds`: up to 1000 tries of the training drive at once, from the first crash to the best drive.

*On Linux it is the file with `manylinux`, `python3 -m venv tmds`, `tmds/bin/pip`, `export TMDS_ROM="/path/to/…"` and `tmds/bin/tmds-train`. Without the game: leave out `--track`, and it learns on a small made-up track, which the toolkit can't show.*

---

**More:** [while it trains](#while-it-trains) · [which tracks work](#which-tracks-work) · [pick what it sees, what it is paid for, and when a try ends](#pick-what-it-sees-what-it-is-paid-for-and-when-a-try-ends) · [what is in the folder](#what-is-in-the-folder) · [the words](#the-words) · [make it your own](#make-it-your-own) ·
[build it yourself](#build-it-yourself) · [with an NVIDIA card](#with-an-nvidia-card) · [if something goes wrong](#if-something-goes-wrong)

From here on only `tmds-train` is written. It is in `tmds\Scripts` (on Linux `tmds/bin`).

## While it trains

```text
it writes at most 5 MB, all of it into runs/Beginner-v1-StadiumB1__ppo__1__1798210116
step   655,360  33%    11 s    41 episodes,  73% finished,   288 m short of the finish on average, half of the finished within 105.98 s
```

Every line is a round of 32 768 decisions of all cars together. Watch **finished** go up, and the time and the metres go down. An *episode* is a try.

- **To stop: Ctrl+C.** It finishes the round and saves everything. Pressed twice, it ends at once.
- **To go on:** `tmds-train --resume runs/NAME`. The last line tells you the name. After a crash it goes on from the last minute.
- **To train longer:** `tmds-train --total-timesteps 4000000`, or with `--resume` for a training that is done. The usual number is 2 million decisions.
- **What it writes** has a limit, which the first lines say. 1000 tries take about half a MB. `--ghosts 10000 --ghosts-mb 8` keeps more of them, `--ghosts 0` none. If there are too many, those that stay lie evenly over the training, with the first, the last and the best ones.
- **A name for it:** `--name "My first"`. The toolkit shows it.

At the end the finished agent takes a test of 256 tries, without learning from them.

## Which tracks work

**Start with Stadium B1.** Many other tracks don't work yet. The kit works out by itself how far it is to the finish, over the track's own roads. Where that needs a long jump it may believe in a shortcut that no car can take, and then the agent tries that forever.
For most such tracks you get a warning, but **not for four whose distances are wrong:** Rally B1, Stadium C3, Desert C5 and Desert E3. And of the 61 tracks with a warning about half are fine.

The test is the same for every agent: each try begins a little differently, and has twice the bronze medal's time. Once there is chance in its actions, as in the training. Once it always takes the likeliest action. This is what to expect after 2 million decisions:

| | Tries that finish, with chance | The likeliest action | Best in the test | Gold |
|---|---|---|---|---|
| **Stadium B1,** `Beginner`, ten trainings | **62 to 69 %** | 37 to 62 % | 61.1 to 63.5 s | 62.2 s |
| Stadium B1, `SensorsOnly`, two trainings | 85, 89 % | 73, 82 % | 64.0 and 64.9 s | |
| Stadium B1, `KnowsEverything`, two trainings | 80, 83 % | 82, 74 % | 66.5 and 64.4 s | |
| Rally B2, `Beginner`, one training | 100 %* | 96 % | 14.9 s | 19.9 s |
| Desert B1, one training | **0 %** | 2 % | 29.0 s | 24.6 s |
| Desert B1, one with 4 million decisions | 16 % | 8 % | 27.2 s | |
| Stadium B3, with a loop, and Stadium D1, one each | **0 %** | 0 % | | |
| The made-up track, one training | 100 % | 100 % | 14.9 s | |

*In the test a car may stand still for a while and then go on; in the training a try ends after five seconds without getting closer. By that rule 188 of the 256 tries on Rally B2 would have finished, 73 %.

So one try in three still fails on Stadium B1: the car gets stuck somewhere. **Without chance about half fail:** only 2 of the 10 agents bring at least 60 % of their tries to the finish then. With everything on a graphics card it was 66 and 49 % in one training.

**The same seed gives the same agent,** if `--torch-threads` is the same as well: PyTorch adds up a little differently with another number of threads. The usual number is that of your processor, 8 at most, and these trainings had 8. `--seed 2` is another training.

## Pick what it sees, what it is paid for, and when a try ends

You put a driving school together. On the command line, where settings go into brackets and quotes:

```powershell
tmds-train --track "Stadium B1" --sees car compass "lidar(rays=32, far_m=120)" --pays closer "finish(10)" "time(-0.2)" --ends "stuck(seconds=5)" "time_limit(120)"
```

`tmds-train --list` lists every part with all its settings. A wrong name gives an error that says what you may have meant.

| It sees | | |
|---|---|---|
| `car` | its speed, spin, tilt, wheels, steering, gear | *no player sees two of its numbers: how much grip is lost, how the engine pulls* |
| `lidar` | how far it is to things all around, like a robot vacuum: road, edges, walls | |
| `compass` | in which direction the next checkpoint is, and how far | *where you may take several, it gives away which one is best* |
| `pressed` | which buttons it held last | |
| `to_finish` | how far it still is to drive to the finish | *no player knows that* |
| `everything` | the car, its place on the map, the clock, the checkpoints | *no player knows all that* |

| It is paid for | |
|---|---|
| `closer` | each metre closer to the finish, along the track. Driving back costs as much |
| `finish`, `checkpoint` | reaching them |
| `time` | costs a little every second |
| `speed` | driving fast, wherever to. Alone it teaches to drive in circles |
| `crash` | costs something for each hit |

| A try ends | |
|---|---|
| at the finish | always |
| `stuck` | when it hasn't come closer for some seconds |
| `time_limit` | when the time is up |
| `off_track`, `upside_down` | after some seconds beside the track, or on the roof |

**Three sets are ready to use:**

| Name | It sees | |
|---|---|---|
| `tmds/Beginner-v1` | car, lidar, compass | the usual one |
| `tmds/SensorsOnly-v1` | car, lidar, its last buttons, and what was a moment ago | no hint where to go: it needs walls or edges to follow |
| `tmds/KnowsEverything-v1` | everything, lidar | more than a player could know |

Take one with `--env tmds/SensorsOnly-v1`. Every training writes what you have picked into `environment.toml`, and `--env` takes such a file, too.

## What is in the folder

| File in `runs/NAME` | |
|---|---|
| **`tries.ghostpack`** | tries from the whole training in one file, for the toolkit |
| **`best.ghost`** | the fastest drive of the training: watch it, or race against it. The file says that a program drove |
| `test.ghost`, `test.toml` | the best drive of the test, and its table with everything that decides such a result |
| `progress.csv` | the lines that you have seen, and what each kind of point gave. For a spreadsheet |
| `agent.pt` | the agent itself |
| `environment.toml` | what you have picked |
| `training.pt` | what `--resume` needs |

**To show somebody:** give them `tries.ghostpack` or `best.ghost`. Neither says anything about your computer.

**The agent again:** `tmds-train --env runs/NAME/environment.toml --load runs/NAME/agent.pt --total-timesteps 0` only lets it take the test. With more steps a new training begins with it. It only fits to the same senses and actions; otherwise you are told what is different.
Only open agents of people you trust: a file made with bad intent could do harm to your computer. The program guards against it as far as PyTorch can, and wants PyTorch 2.10 or newer for it.

**Curves:** `tmds\Scripts\pip install tensorboard`, train with `--tensorboard`, and then `tmds\Scripts\tensorboard --logdir runs`.

## The words

- **Agent:** the driver that learns. It is a small neural network: what it sees goes in as numbers, and out comes which buttons to hold.
- **Decision:** 15 times a second the agent picks one of nine things to do: gas, nothing or brake, each with left, straight or right.
- **Try** (also called episode): from the start until one of the ends. Then the next one begins, a little differently each time.
- **Reward:** the points above.
- **Training:** the agent drives, sees which decisions led to more points, and does those a little more often. Again and again, with 256 cars at once.
- **Pack:** many tries in one file. Only their buttons are in it, since these give the whole drive again.

## Make it your own

Write a function that gets all cars at once, and put one line above it. Then it is a part like the others. Here are a reward and a sense:

```python
from tmds_py import pays, sees


# A reward gives one number for each car.
@pays.part
def flying(cars):
    # It costs a little to be in the air for more than half a second.
    return -0.05 * (cars.steps_in_air > 30)


# A sense gives as many numbers for each car as `shape` says.
@sees.part(shape=(1,))
def slip(cars):
    # How fast the car slides sideways.
    return (cars.velocity_m_per_s * cars.left).sum(1) / 20
```

To train with them:

1. `tmds-train --copy mine.py` gives you the whole example as a file of your own.
2. Put the block above right before the line `if __name__ == "__main__":`.
3. Further down is a line `envs = tmds_py.make(`. Put this right below it:

```python
        sees=[sees.car(), sees.lidar(), sees.compass(), slip],
        pays=[pays.closer(), pays.finish(), flying],
```

4. Run it with the Python of step 1: `tmds\Scripts\python mine.py`, on Linux `tmds/bin/python mine.py`. It takes the same switches. The network fits itself to what you picked.

An end of your own works in the same way, with `@ends.part` and a yes or no for each car.

- **If your function has to remember something** from one step to the next, write `@sees.part(remembers=True)`, and let the function give another one that gets the cars. So the test at the end has a memory of its own: [an example](studio/training.md#parts-of-ones-own).
- **The file** `environment.toml` names your functions, but can't hold them. To use it again: `make("environment.toml", own=[slip, flying])`.

### In Python

```python
from tmds_py import make, sees, pays, ends

envs = make(
    sees=[sees.car(), sees.lidar(), sees.compass()],     # its speed and wheels, distances around it, where the next checkpoint is
    pays=[pays.closer(), pays.finish(10)],               # points for every metre closer to the finish, and 10 for the finish
    ends=[ends.stuck(seconds=5), ends.time_limit(120)],  # a try ends when it gets no closer, or takes too long
    tracks="Stadium B1",
)
recorder = envs.record("mine.ghostpack", tries=1000)     # from now on tries are kept; envs.close() writes them, recorder.save() at any time
```

`tmds_py.Pack("mine.ghostpack")` reads such a file: `pack.rows["finish_time_s"]` are the times, and `pack.ghost(17)` is one of the tries as a `.ghost`.

What there is to know about the cars, such as `cars.steps_in_air`, is [in a table](studio/training.md#3-names-and-units). `help(tmds_py.RaceVectorEnv)` says the rest: other buttons, longer or shorter decisions, a start in the middle of one of your own drives. Without any task, `tmds_py.Sim` is just cars that you can drive, save, copy and put back.

**Any agent can take the same test:** `print(envs.test(policy))`, where `policy` is a function from what the cars see to an action for each.

The environments follow [Gymnasium](https://gymnasium.farama.org/) 1.1 or newer, so other training programs can use them as well: `gym.make_vec("tmds/Beginner-v1", num_envs=256, tracks="Stadium B1", flat=True)`. CleanRL's own files need the older 0.29.1, so they can't run in the same
Python environment. How all of it works: [studio/training.md](studio/training.md).

## Build it yourself

The newest state, straight from the repository:

```powershell
python -m venv tmds
tmds\Scripts\pip install "tmds-py[train] @ git+https://github.com/hmatt1/tmds-toolkit#subdirectory=crates/tmds-py"
```

This needs

- **[Git](https://git-scm.com/)**
- **[Rust](https://rustup.rs/)**
- **a C compiler.** On Windows the [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with *Desktop development with C++* (Rust's installer offers them, too); on Linux `sudo apt install build-essential python3-venv` or the like

and takes a few minutes, once.

**In both ways** 150 MB are fetched on Windows and 750 MB stay in the folder `tmds`, nearly all of it [PyTorch](https://pytorch.org/). Delete the folder, and it is gone.

**On Linux** pip's usual PyTorch brings several gigabytes for graphics cards. Fetch the one for the processor first:

```sh
tmds/bin/pip install torch --index-url https://download.pytorch.org/whl/cpu
```

**The ready-made file** of the newest state, for somebody who has neither Git nor Rust: in a copy of the repository `pip install -r tools/wheel.txt`, then `python tools/wheel.py`. It is in `dist`, 1.2 MB, for Windows or Linux, whichever you are on.

## With an NVIDIA card

**You don't need one,** and for this small network it is hardly quicker. If you have a card of the RTX 20 series or newer, with a driver of version 580 or newer, the network can learn on it. Fetch PyTorch's build for it **before** the rest (about 3 GB). If you have installed it all already, delete the folder `tmds` and begin anew:

```sh
tmds/bin/pip install torch --index-url https://download.pytorch.org/whl/cu132
```

The first line of a training says what runs where. With a card too old for the build PyTorch stops with an error: then add `--no-cuda`.

**The cars on the card, too: an experiment.** It needs an RTX 50 card, Windows, and parts that you have to build yourself: [studio/gpu-experiment.md](studio/gpu-experiment.md). Then there is no `tries.ghostpack`. It is never necessary.

## If something goes wrong

| It says | |
|---|---|
| `it needs your own ROM` | Say where your game is, in the same window: step 2 |
| `there is no track …` | Tracks are called as in the toolkit: `"Stadium B1"`, with quotes |
| `cargo` or `rustc` is not found while installing | Install Rust, and open a new window |
| `link.exe` is not found | The C compiler is missing: [above](#build-it-yourself) |
| `0% finished` until the end | [Many tracks don't work yet](#which-tracks-work). On Stadium B1 try `--seed 2` |
