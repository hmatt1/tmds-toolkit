# Teach a computer to drive

You can let a program learn to drive TrackMania DS by itself. It starts by pressing buttons at random, and after a minute or two it finishes the
track. Then you watch its best drive in the toolkit, like any other ghost.

You don't need the game to begin: there is a small made-up track. For the real tracks you need your own copy of the game.

## The words

- **Agent:** the driver that learns. It is a small neural network: numbers about the car go in (how fast, where the road goes), and out comes which
  buttons to hold.
- **Decision:** 15 times a second the agent picks one of nine things to do: gas, nothing or brake, each with left, straight or right.
- **Episode:** one try, from the start until the car finishes, gets lost, gets stuck, or runs out of time. Then the next one begins.
- **Reward:** points for what it did. Here it is one point for every 10 metres made good along the track, and 10 more at the finish. Driving back costs
  what driving there gave. Skipping a checkpoint earns nothing until the car goes back for it.
- **Training:** the agent drives, sees which decisions led to more points, and does those a little more often. Again and again, with 256 cars at once.

The way along the track comes from the gold ghost of your game. So the agent knows where the road goes, but not how anybody drove it.

## Set it up

You need [Rust](https://rustup.rs/) and [uv](https://docs.astral.sh/uv/) (or Python 3.10 or newer with pip), and this repository. In its folder:

```sh
uv venv
uv pip install "./crates/tmds-py[examples]"
```

The second line builds the package and fetches [PyTorch](https://pytorch.org/). It takes some minutes, once. Everything goes into the folder `.venv`.

## Train

```sh
uv run --no-project crates/tmds-py/examples/ppo.py
```

Every line is a round of 32 768 decisions. Watch **finished** go up and the time go down:

```text
step   229,376     2 s   105 episodes,   0% finished,    87 m on average
step   819,200     8 s   123 episodes,  33% finished,   440 m on average, half of the finished within 18.63 s
step 1,179,648    12 s   118 episodes, 100% finished,   505 m on average, half of the finished within 17.26 s
```

For a track of the game, say where your ROM is and which track you want:

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"        # Windows; elsewhere: export TMDS_ROM="/path/to/..."
uv run --no-project crates/tmds-py/examples/ppo.py --env-id tmds/Race-v1 --track sta/easy/0 --total-timesteps 4000000
```

Tracks are called by environment (`sta`, `des`, `ral`), group (`practice`, `easy`, `medium`, `hard`, `extreme`, `bonus`) and number from 0. `sta/easy/0` is the
first of the easy Stadium tracks. Start with that one: harder tracks may need more decisions, or not work at all yet.

## Watch

When it is done, the program names a folder in `runs`. In it is **`best.ghost`**: the fastest drive of the whole training. Open the
[toolkit](https://hmatt1.github.io/tmds-toolkit/), add the file, and click **Watch it**. You can race against it, too. (Drives on the made-up track can't be shown:
the toolkit doesn't have that track.)

`tensorboard --logdir runs` shows the curves.

## Make it your own

The reward is the most interesting thing to change. Give a function that gets all cars at once and gives back one number for each:

```python
import gymnasium as gym
import tmds_py

def reward(cars):
    # As before, but every crash into the air costs a little.
    return cars.reward - 0.05 * (cars.steps_in_air > 30)

envs = gym.make_vec("tmds/MadeUp-v1", num_envs=256, reward=reward)
```

The same goes for what the agent sees (`observation=`), when an episode ends (`end=`) and which buttons there are (`actions=`). `help(tmds_py.RaceVectorEnv)` lists
everything. Without any task, `tmds_py.Sim` is just cars that you can drive, save, copy and put back.

The environments follow [Gymnasium](https://gymnasium.farama.org/), so other training programs can use them as well. How all of it works, and how fast it is:
[studio/training.md](studio/training.md).
