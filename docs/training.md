# Teach a computer to drive

You can let a program learn to drive TrackMania DS by itself. It starts by pressing buttons at random, and after a while it finishes the
track. Then you watch its best drive in the toolkit, like any other ghost.

**To watch it you need your own copy of the game,** in the toolkit too. Without the game you can still train, on a small made-up track, and see the numbers get better. But a drive on that track
can't be shown: the toolkit doesn't have it.

## The words

- **Agent:** the driver that learns. It is a small neural network: numbers about the car go in (how fast, where the road goes), and out comes which
  buttons to hold.
- **Decision:** 15 times a second the agent picks one of nine things to do: gas, nothing or brake, each with left, straight or right.
- **Episode:** one try, from the start until the car finishes, gets lost, gets stuck, or runs out of time. Then the next one begins. Finished, lost and stuck are real ends.
  Running out of time isn't: the car could have gone on, and the training takes that into account.
- **Reward:** points for what it did. Here it is one point for every 10 metres made good along the track, and 10 more at the finish. Driving back costs
  what driving there gave. Skipping a checkpoint earns nothing until the car goes back for it.
- **Training:** the agent drives, sees which decisions led to more points, and does those a little more often. Again and again, with 256 cars at once.

On the game's tracks the way comes from the gold ghost of your game. The agent sees the path the gold ghost drove, but not its speed or buttons. So beating gold's time is not the same as finding the way alone. "Best" is the fastest of all
tries on the track it trained on.

## Set it up

You need [Rust](https://rustup.rs/) and [uv](https://docs.astral.sh/uv/) (or Python 3.10 or newer with pip), and this repository. In its folder:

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

On a fast desktop computer (Ryzen 9 9950X, 16 cores) this takes about half a minute, and the first cars finish after about ten seconds. A smaller computer takes longer.

Every line is a round of 32 768 decisions. Watch **finished** go up and the time go down:

```text
step   229,376     4 s   124 episodes,   0% finished,    89 m on average
step   819,200    11 s   119 episodes,  24% finished,   433 m on average, half of the finished within 19.76 s
step 1,179,648    14 s   122 episodes,  99% finished,   504 m on average, half of the finished within 17.63 s
```

For a track of the game, say where your ROM is and which track you want:

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"        # Windows; elsewhere: export TMDS_ROM="/path/to/..."
uv run --no-project crates/tmds-py/examples/ppo.py --env-id tmds/Race-v1 --track sta/easy/0 --total-timesteps 4000000
```

Tracks are called by environment (`sta`, `des`, `ral`), group (`practice`, `easy`, `medium`, `hard`, `extreme`, `bonus`) and number from 0. `sta/easy/0` is the
first of the easy Stadium tracks. Start with that one: harder tracks may need more decisions, or not work at all yet. On the computer above it takes about a minute.

At the end the finished agent drives 256 tries as a test, without learning from them. Once there is chance in its actions, as in the training. Once it always takes the likeliest action.
This is what to expect on `sta/easy/0`, from five trainings with different seeds. The gold medal's time is 62.18 s:

| | Finish | The middle one of those that finish | The best |
|---|---|---|---|
| All tries of the training | 83 to 93 % at its end | 59.9 to 61.8 s at its end | 56.5 to 57.2 s |
| Test, with chance | 84 to 96 % | 60.3 to 61.5 s | 57.0 to 58.5 s |
| Test, the likeliest action | 52 to 77 % | 57.5 to 59.2 s | 55.9 to 56.7 s |

So a usual try is about a second faster than gold, not five. And without chance the agent is quicker but fails more often. Probably chance got it out of some mistakes in the training, so it didn't learn to do that itself.

## Watch

When it is done, the program names a folder in `runs`. In it is **`best.ghost`**: the fastest drive of the whole training. If it was on a track of the game, open the
[toolkit](https://hmatt1.github.io/tmds-toolkit/) with your game, add the file, and click **Watch it**. You can race against it, too. The file says that a program drove.

To see the curves:

```sh
uv run --no-project tensorboard --logdir runs
```

## Make it your own

The reward is the most interesting thing to change. Give a function that gets all cars at once and gives back one number for each:

```python
def reward(cars):
    # As before, but it costs a little to be in the air for more than half a second.
    return cars.reward - 0.05 * (cars.steps_in_air > 30)
```

To train with it, make a copy of `crates/tmds-py/examples/ppo.py`. Put the function above the line `if __name__ == "__main__":`, and give it to the environment further down:

```python
    env_kwargs = {"random_start": args.random_start, "threads": args.env_threads, "reward": reward}
```

Then run your copy as before.

The same goes for what the agent sees (`observation=`), when an episode ends (`end=`) and which buttons there are (`actions=`; an agent that may press **Respawn** can learn to go back again and again for the same points). `help(tmds_py.RaceVectorEnv)` lists
everything. Without any task, `tmds_py.Sim` is just cars that you can drive, save, copy and put back.

The environments follow [Gymnasium](https://gymnasium.farama.org/) 1.1 or newer, so other training programs can use them as well. CleanRL's own files need the older 0.29.1, so they can't run in the same
Python environment. How all of it works, and how fast it is:
[studio/training.md](studio/training.md).
