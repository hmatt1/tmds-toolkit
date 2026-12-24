# Teach a computer to drive

You can let a program learn to drive TrackMania DS by itself. It starts by pressing buttons at random, and after a while it finishes the
track. Nobody shows it how: no ghost, no line to follow. Then you watch its best drive in the toolkit, like any other ghost.

**To watch it you need your own copy of the game,** in the toolkit too. Without the game you can still train, on a small made-up track, and see the numbers get better. But a drive on that track
can't be shown: the toolkit doesn't have it.

## Pick what it sees, what it is paid for, and when a try ends

You put a driving school together. That is all there is to it:

```python
from tmds_py import make, sees, pays, ends

envs = make(
    sees=[sees.car(), sees.lidar(), sees.compass()],     # its speed and wheels, distances around it, where the next checkpoint is
    pays=[pays.closer(), pays.finish(10)],               # points for every metre closer to the finish, and 10 for the finish
    ends=[ends.stuck(seconds=5), ends.time_limit(120)],  # a try ends when it gets no closer, or takes too long
    tracks="Stadium B1",
)
```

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

`print(sees)`, `print(pays)` and `print(ends)` list everything that can be set, such as `sees.lidar(rays=32, far_m=120)`. A wrong name gives an error that says what you may have meant.

**Three sets are ready to use:**

| Name | It sees | |
|---|---|---|
| `tmds/Beginner-v1` | car, lidar, compass | the usual one |
| `tmds/SensorsOnly-v1` | car, lidar, its last buttons, and what was a moment ago | no hint where to go: it needs walls or edges to follow |
| `tmds/KnowsEverything-v1` | everything, lidar | more than a player could know |

## The words

- **Agent:** the driver that learns. It is a small neural network: what it sees goes in as numbers, and out comes which buttons to hold.
- **Decision:** 15 times a second the agent picks one of nine things to do: gas, nothing or brake, each with left, straight or right.
- **Try** (also called episode): from the start until one of the ends. Then the next one begins, a little differently each time.
- **Reward:** the points above.
- **Training:** the agent drives, sees which decisions led to more points, and does those a little more often. Again and again, with 256 cars at once.

## Set it up

You need:

- **[Git](https://git-scm.com/)**, to get this repository
- **[Rust](https://rustup.rs/)**
- **a C compiler.** On Windows the [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with *Desktop development with C++* (Rust's installer offers them, too); on Linux `sudo apt install build-essential` or the like
- **[uv](https://docs.astral.sh/uv/)**, which also fetches Python. Or Python 3.11 or newer with pip

```sh
git clone https://github.com/hmatt1/tmds-toolkit
cd tmds-toolkit
uv venv --python 3.12
uv pip install "./crates/tmds-py[examples]"
```

The last line builds the package and fetches [PyTorch](https://pytorch.org/). It takes some minutes, once. Everything goes into the folder `.venv`.

### With an NVIDIA graphics card

If you have an NVIDIA card of the RTX 20 series or newer, with a driver of version 580 or newer, the network can learn on it. PyTorch comes in several builds, and you need the one for CUDA. Fetch it **before** the package (on Windows and Linux alike, about 3 GB). If you have done the steps above already, this begins anew:

```sh
uv venv --clear --python 3.12
uv pip install torch --index-url https://download.pytorch.org/whl/cu132
uv pip install "./crates/tmds-py[examples]"
```

With pip it is the same without `uv`: `pip install torch --index-url https://download.pytorch.org/whl/cu132`.

The program says in its first line what runs where. Without a card, or with PyTorch's build for the processor, everything runs on the processor. With a card too old for the build PyTorch stops with an error: then add `--no-cuda`.

**The cars, too,** can drive on the card, so that everything stays there. That needs an RTX 50 card, Windows, and parts that you have to build yourself: [studio/gpu-experiment.md](studio/gpu-experiment.md). It is never necessary.

## Train

```sh
uv run --no-project crates/tmds-py/examples/ppo.py
```

On a fast desktop computer (Ryzen 9 9950X, 16 cores) this takes about half a minute. A smaller computer takes longer. Every line is a round of 32 768 decisions. Watch **finished** go up, and the time and how many metres short of the finish the cars were go down.

For a track of the game, say where your ROM is and which track you want, by its name in the toolkit:

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"        # Windows; elsewhere: export TMDS_ROM="/path/to/..."
uv run --no-project crates/tmds-py/examples/ppo.py --track "Stadium B1"
```

Another set, or your own from a file: `--env tmds/SensorsOnly-v1`, `--env my-school.toml`. With `envs.save("my-school.toml")` you write one.

**Start with Stadium B1.** Many other tracks don't work yet. The toolkit works out by itself how far it is to the finish, over the track's own roads. Where that needs a long jump it may believe in a shortcut that no car can take, and then the agent tries that forever.
For most such tracks you get a warning, but **not for four whose distances are wrong:** Rally B1, Stadium C3, Desert C5 and Desert E3. And of the 61 tracks with a warning about half are fine.

At the end the finished agent drives 256 tries as a test, without learning from them. It is the same test for every agent: each try begins a little differently, and has twice the bronze medal's time. Once there is chance in its actions, as in the training. Once it always takes the likeliest action. This is what to expect after 2 million decisions:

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

## Watch

When it is done, the program names a folder in `runs`. In it is **`best.ghost`**: the fastest drive of the whole training. If it was on a track of the game, open the
[toolkit](https://hmatt1.github.io/tmds-toolkit/) with your game, add the file, and click **Watch it**. You can race against it, too. The file says that a program drove.

Beside it are `environment.toml`, what you picked, and `test.toml`, the table of the test with everything that decides such a result: what the agent saw, how long it learned, on which track.

**`agent.pt` is the agent itself.** Let it take the test again, or learn on from there, with the environment that lies beside it:

```sh
uv run --no-project crates/tmds-py/examples/ppo.py --env runs/NAME/environment.toml --load runs/NAME/agent.pt --total-timesteps 0
```

With `--total-timesteps 2000000` it learns on. An agent only fits to an environment with the same senses and actions; otherwise you are told what is different. Only open agents of people you trust: a file made with bad intent could do harm to your computer. The program guards against it as far as PyTorch can, and wants PyTorch 2.10 or newer for it.

To see the curves:

```sh
uv run --no-project tensorboard --logdir runs
```

Under **earned** is what each kind of point gave, so you see what the agent really lives on.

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

1. Make a copy of `crates/tmds-py/examples/ppo.py`.
2. Put the block above right before the line `if __name__ == "__main__":`.
3. Further down is a line `envs = tmds_py.make(`. Put this right below it:

```python
        sees=[sees.car(), sees.lidar(), sees.compass(), slip],
        pays=[pays.closer(), pays.finish(), flying],
```

4. Run your copy as before. The network fits itself to what you picked.

An end of your own works in the same way, with `@ends.part` and a yes or no for each car.

- **If your function has to remember something** from one step to the next, write `@sees.part(remembers=True)`, and let the function give another one that gets the cars. So the test at the end has a memory of its own: [an example](studio/training.md#parts-of-ones-own).
- **The file** `environment.toml` names your functions, but can't hold them. To use it again: `make("environment.toml", own=[slip, flying])`.

What there is to know about the cars, such as `cars.steps_in_air`, is [in a table](studio/training.md#3-names-and-units). `help(tmds_py.RaceVectorEnv)` says the rest: other buttons, longer or shorter decisions, a start in the middle of one of your own drives. Without any task, `tmds_py.Sim` is just cars that you can drive, save, copy and put back.

**Any agent can take the same test:** `print(envs.test(policy))`, where `policy` is a function from what the cars see to an action for each.

The environments follow [Gymnasium](https://gymnasium.farama.org/) 1.1 or newer, so other training programs can use them as well: `gym.make_vec("tmds/Beginner-v1", num_envs=256, tracks="Stadium B1", flat=True)`. CleanRL's own files need the older 0.29.1, so they can't run in the same
Python environment. How all of it works: [studio/training.md](studio/training.md).
