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
| `car` | its speed, spin, tilt, wheels, steering, gear | |
| `lidar` | how far it is to things all around, like a robot vacuum: road, edges, walls | |
| `compass` | in which direction the next checkpoint is, and how far | |
| `pressed` | which buttons it held last | |
| `left` | how far it still is to drive to the finish | *no player knows that* |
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

You need [Rust](https://rustup.rs/) and [uv](https://docs.astral.sh/uv/) (or Python 3.11 or newer with pip), and this repository. In its folder:

```sh
uv venv
uv pip install "./crates/tmds-py[examples]"
```

The second line builds the package and fetches [PyTorch](https://pytorch.org/). It takes some minutes, once. Everything goes into the folder `.venv`.

### With an NVIDIA graphics card

If you have an NVIDIA card of the RTX 20 series or newer, with a driver of version 580 or newer, the network can learn on it. PyTorch comes in several builds, and you need the one for CUDA. Fetch it **before** the package (on Windows and Linux alike, about 3 GB):

```sh
uv venv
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

On a fast desktop computer (Ryzen 9 9950X, 16 cores) this takes about half a minute. A smaller computer takes longer. Every line is a round of 32 768 decisions. Watch **finished** go up, and the metres that were left and the time go down.

For a track of the game, say where your ROM is and which track you want, by its name in the toolkit:

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"        # Windows; elsewhere: export TMDS_ROM="/path/to/..."
uv run --no-project crates/tmds-py/examples/ppo.py --track "Stadium B1"
```

Another set, or your own from a file: `--env tmds/SensorsOnly-v1`, `--env my-school.toml`. With `envs.save("my-school.toml")` you write one.

**Start with Stadium B1.** Many other tracks don't work yet. The toolkit works out by itself how far it is to the finish, over the track's own roads. Where that needs a long jump it may believe in a shortcut that no car can take, and then the agent tries that forever.
You get a warning for such a track.

At the end the finished agent drives 256 tries as a test, without learning from them. Once there is chance in its actions, as in the training. Once it always takes the likeliest action. This is what to expect after 2 million decisions:

| | Tries that finish, with chance | The likeliest action | Best in the test | Gold |
|---|---|---|---|---|
| **Stadium B1,** `Beginner`, ten trainings | **57 to 75 %** | 39 to 75 % | 60.9 to 63.9 s | 62.2 s |
| Stadium B1, `SensorsOnly`, two trainings | 82, 84 % | 67, 86 % | 65.2 and 65.5 s | |
| Stadium B1, `KnowsEverything`, two trainings | 77, 77 % | 73, 82 % | 65.6 and 64.5 s | |
| Rally B2, `Beginner`, three trainings | 73, 83, 66 % | 71, 90, 88 % | 14.5 to 15.0 s | 19.9 s |
| Desert B1, `Beginner`, three trainings | 0, 1, 0 % | 2, 1, 0 % | 29.1 s | 24.6 s |
| Desert B1, one with 4 million decisions | 13 % | 23 % | 26.3 s | |
| Stadium B3, with a loop, and Stadium D1 | 0 % | 0 % | | |
| The made-up track | 100 % | 100 % | 14.9 s | |

So one try in three still fails on Stadium B1: the car gets stuck somewhere. And without chance the agent is quicker but usually fails more often.

## Watch

When it is done, the program names a folder in `runs`. In it is **`best.ghost`**: the fastest drive of the whole training. If it was on a track of the game, open the
[toolkit](https://hmatt1.github.io/tmds-toolkit/) with your game, add the file, and click **Watch it**. You can race against it, too. The file says that a program drove.

Beside it are `environment.toml`, what you picked, and `test.toml`, the table of the test with everything that decides such a result: what the agent saw, how long it learned, on which track.

To see the curves:

```sh
uv run --no-project tensorboard --logdir runs
```

Under **earned** is what each kind of point gave, so you see what the agent really lives on.

## Make it your own

Write a function that gets all cars at once, and put one line above it. Then it is a part like the others.

**A reward of your own:** one number for each car.

```python
@pays.part
def flying(cars):
    # It costs a little to be in the air for more than half a second.
    return -0.05 * (cars.steps_in_air > 30)
```

**A sense of your own:** as many numbers for each car as `shape` says.

```python
@sees.part(shape=(1,))
def slip(cars):
    # How fast the car slides sideways.
    return (cars.velocity_m_per_s * cars.left).sum(1) / 20
```

Then pick them:

```python
envs = make(sees=[sees.car(), sees.lidar(), sees.compass(), slip], pays=[pays.closer(), pays.finish(), flying])
```

To train with it, make a copy of `crates/tmds-py/examples/ppo.py`, put the functions above the line `if __name__ == "__main__":`, and add `sees=` and `pays=` where it says `tmds_py.make(`. The network fits itself to what you picked. An end of your own works in the same way, with `@ends.part` and a yes or no for each car.

`tmds_py.Batch.FIELDS` lists what there is to know about the cars. `help(tmds_py.make)` and `help(tmds_py.RaceVectorEnv)` say the rest: other buttons, longer or shorter decisions, a start in the middle of one of your own drives. Without any task, `tmds_py.Sim` is just cars that you can drive, save, copy and put back.

**Any agent can take the same test:** `print(envs.test(policy))`, where `policy` is a function from what the cars see to an action for each.

The environments follow [Gymnasium](https://gymnasium.farama.org/) 1.1 or newer, so other training programs can use them as well: `gym.make_vec("tmds/Beginner-v1", num_envs=256, tracks="Stadium B1", flat=True)`. CleanRL's own files need the older 0.29.1, so they can't run in the same
Python environment. How all of it works: [studio/training.md](studio/training.md).
