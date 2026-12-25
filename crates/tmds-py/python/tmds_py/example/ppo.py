# CleanRL's ppo.py (https://docs.cleanrl.dev/rl-algorithms/ppo/#ppopy), copyright (c) 2019 CleanRL developers, under the MIT licence in
# LICENSE-CleanRL beside this file, with these changes:
#   - all cars in one environment, `gym.make_vec`, in the mode "SameStep" that this loop expects
#   - with a graphics card the cars drive there as well, if the kernels were built (docs/training.md). Then nothing goes to the processor
#     before the end of an iteration: no `if any car ...`, the shuffling as in CleanRL's ppo_continuous_action_isaacgym.py
#   - an episode that only ran out of time is worth what its last observation still promises; CleanRL's counts nothing after it
#   - the network builds itself from what the environment shows, `envs.layout`; the critic has its own senses if the environment has them
#   - the discount follows from how many seconds ahead the environment wants an agent to look, `envs.gamma`
#   - the statistics of the episodes are kept where the network is, and with them how many finish and what each term of the reward gave;
#     as a table, progress.csv, and with `--tensorboard` as curves, too
#   - at the end the best finished episode as a ghost, which the app plays, the agent itself, the environment as a file, and the test that
#     all agents take, `envs.test`: test.toml
#   - the tries of the training in one file, a ghost pack, which the app shows together
#   - Ctrl+C ends it after the round it is in, and `--resume` goes on; what it writes has a limit, which is said at the beginning
#   - no Weights and Biases, no video; the numbers under "Algorithm specific arguments" fit many cars on a processor
#
#   tmds-train                                              the made-up track, no game needed
#   tmds-train --track "Stadium B1"                         a race of your own ROM, named by TMDS_ROM
#   tmds-train --sees car "lidar(rays=32)" --pays closer    what it sees, is paid for (--pays) and when a try ends (--ends)
#   tmds-train --env my-school.toml                         an environment of your own, written by envs.save
#   tmds-train --resume runs/NAME                           goes on with a training that was stopped
#
# A copy of your own: tmds-train --copy mine.py, then python mine.py with the same switches.
import csv
import dataclasses
import io
import os
import random
import signal
import socket
import sys
import time
import warnings
from dataclasses import dataclass
from typing import List, Literal, Optional

import numpy as np
import torch
import torch.nn as nn
import torch.optim as optim
import tyro
from torch.distributions.categorical import Categorical

import tmds_py
from tmds_py.pack import MOST_MB, MOST_TRIES, write_whole


@dataclass
class Args:
    exp_name: str = os.path.basename(__file__)[: -len(".py")]
    """the name of this experiment"""
    seed: Optional[int] = None
    """seed of the experiment; without it that of the environment's file, or 1"""
    torch_deterministic: bool = True
    """if toggled, `torch.backends.cudnn.deterministic=False`"""
    cuda: bool = True
    """if toggled, everything runs on the graphics card, if there is one that can"""
    backend: Optional[Literal["cuda", "cpu"]] = None
    """where the cars drive, if not chosen by --cuda and what there is"""
    torch_threads: int = min(8, os.cpu_count() or 1)
    """threads for the network, on the processor"""
    env_threads: int = min(8, os.cpu_count() or 1)
    """threads for the cars, on the processor"""

    # What is kept
    name: Optional[str] = None
    """what you call this training, at most 40 characters: the app shows it"""
    ghosts: int = 1000
    """how many tries of the training go into tries.ghostpack at most, up to 20000; 0 for none"""
    ghosts_mb: float = 4.0
    """how large that file gets at most, up to 8"""
    save_every_s: float = 60.0
    """how often everything is saved that it takes to go on after a crash, in seconds"""
    tensorboard: bool = False
    """write curves for TensorBoard as well: pip install tensorboard"""
    resume: Optional[str] = None
    """the folder of a training that was stopped, such as runs/NAME: it goes on. More --total-timesteps make it longer"""

    # Algorithm specific arguments
    env: str = tmds_py.PRESETS["tmds/Beginner-v2"].preset
    """the environment: tmds/Beginner-v2, tmds/SensorsOnly-v1, tmds/KnowsEverything-v1, or a .toml file"""
    track: Optional[str] = None
    """the track, such as "Stadium B1"; without it the environment's own, which is a made-up one"""
    sees: Optional[List[str]] = None
    """what the agent sees, instead of the environment's own: names, also with settings, such as car "lidar(rays=32)"; tmds-train --list tells them"""
    pays: Optional[List[str]] = None
    """what it is paid for, such as closer "finish(10)" "time(-0.2)" """
    ends: Optional[List[str]] = None
    """when a try ends besides at the finish, such as "stuck(seconds=5)" "time_limit(120)" """
    load: Optional[str] = None
    """the agent.pt of an earlier run to begin with; with --total-timesteps 0 it only takes the test"""
    total_timesteps: int = 6_000_000
    """total timesteps of the experiments"""
    learning_rate: float = 1e-3
    """the learning rate of the optimizer"""
    num_envs: int = 256
    """the number of cars"""
    num_steps: int = 128
    """the number of steps to run in each environment per policy rollout"""
    test_episodes: int = 256
    """episodes that the finished agent drives as a test, once with chance in its actions and once without"""
    anneal_lr: bool = True
    """Toggle learning rate annealing for policy and value networks"""
    gamma: Optional[float] = None
    """the discount factor gamma, if not the environment's"""
    gae_lambda: float = 0.95
    """the lambda for the general advantage estimation"""
    num_minibatches: int = 8
    """the number of mini-batches"""
    update_epochs: int = 4
    """the K epochs to update the policy"""
    norm_adv: bool = True
    """Toggles advantages normalization"""
    clip_coef: float = 0.2
    """the surrogate clipping coefficient"""
    clip_vloss: bool = True
    """Toggles whether or not to use a clipped loss for the value function, as per the paper."""
    ent_coef: float = 0.01
    """coefficient of the entropy"""
    vf_coef: float = 0.5
    """coefficient of the value function"""
    max_grad_norm: float = 0.5
    """the maximum norm for the gradient clipping"""
    target_kl: Optional[float] = None
    """the target KL divergence threshold"""

    # to be filled in runtime
    batch_size: int = 0
    """the batch size (computed in runtime)"""
    minibatch_size: int = 0
    """the mini-batch size (computed in runtime)"""
    num_iterations: int = 0
    """the number of iterations (computed in runtime)"""


def layer_init(layer, std=np.sqrt(2), bias_const=0.0):
    torch.nn.init.orthogonal_(layer.weight, std)
    torch.nn.init.constant_(layer.bias, bias_const)
    return layer


class Encoder(nn.Module):
    """From a row of numbers to one for the layers behind it. Parts with few numbers go through as they are; one with many, such as a lidar with
    its last moments, gets a layer of its own, so that it does not drown the others."""

    MANY = 128

    def __init__(self, layout):
        super().__init__()
        self.layout = layout
        large = {s.name: s.width for s in layout if s.width > self.MANY}
        self.own = nn.ModuleDict(
            {name: nn.Sequential(layer_init(nn.Linear(n, 64)), nn.Tanh()) for name, n in large.items()}
        )
        self.width = sum(64 if s.name in large else s.width for s in layout)

    def forward(self, x):
        if not self.own:
            return x
        parts = {name: part.flatten(1) for name, part in self.layout.split(x).items()}
        return torch.cat([self.own[name](x) if name in self.own else x for name, x in parts.items()], 1)


def network(layout, out, std):
    encoder = Encoder(layout)
    return nn.Sequential(
        encoder,
        layer_init(nn.Linear(encoder.width, 64)),
        nn.Tanh(),
        layer_init(nn.Linear(64, 64)),
        nn.Tanh(),
        layer_init(nn.Linear(64, out), std=std),
    )


class Agent(nn.Module):
    def __init__(self, envs):
        super().__init__()
        self.critic = network(envs.critic_layout or envs.layout, 1, std=1.0)
        self.actor = network(envs.layout, int(envs.single_action_space.n), std=0.01)

    def get_value(self, more):
        """`more`: what the critic sees, which is what the actor sees unless the environment says otherwise."""
        return self.critic(more)

    def get_action_and_value(self, x, more, action=None):
        logits = self.actor(x)
        # The check of the numbers would wait for the card each time.
        probs = Categorical(logits=logits, validate_args=False)
        if action is None:
            action = probs.sample()
        return action, probs.log_prob(action), probs.entropy(), self.critic(more)

    def policy(self, backend):
        """The finished agent as `envs.test` takes it: from what the cars see to actions."""
        device = next(self.parameters()).device

        def choose(seen, chance):
            with torch.no_grad():
                logits = self.actor(torch.as_tensor(seen, device=device))
            return for_the_cars(Categorical(logits=logits).sample() if chance else logits.argmax(1), backend)

        return choose


def where_the_cars_drive(args, device):
    """The backend of the environment, and why it is not the card's, if it is not."""
    if device.type == "cpu":
        if args.backend == "cuda":
            raise SystemExit("--backend cuda needs --cuda, and a graphics card that PyTorch can use")
        return "cpu", ""
    if args.backend == "cpu":
        return "cpu", "as asked"
    try:
        from tmds_py.cuda import available

        why = "" if available() else "the kernels were built for another card"
    except ValueError as e:
        why = str(e)
    if why and args.backend == "cuda":
        raise SystemExit(why)
    return "cpu" if why else "cuda", why


def for_the_cars(action, backend):
    return action if backend == "cuda" else action.cpu().numpy()


#: Of agent.pt: goes up when what is in it means something else.
FORMAT = 1


def new_run(name):
    """A folder of its own, also for the second of two trainings that begin in the same second."""
    os.makedirs("runs", exist_ok=True)
    for k in range(1, 1000):
        run = name if k == 1 else f"{name}-{k}"
        try:
            os.mkdir(f"runs/{run}")
            return run
        except FileExistsError:
            pass
    raise SystemExit(f"there are too many runs called {name}")


def save_agent(path, agent, envs, args, **more):
    """The weights, and what they belong to: plain values, so that nobody has to trust the file to open it. `more`: what it takes to go on."""
    save_whole(
        {
            "format": FORMAT,
            "interface": envs.interface(),
            "track": envs.track["name"],
            "gamma": args.gamma,
            "seed": args.seed,
            "weights": agent.state_dict(),
            **more,
        },
        path,
    )


#: What a training that goes on can't have otherwise than before. The rest can be said anew with --resume.
FIXED = ("exp_name", "seed", "env", "track", "sees", "pays", "ends", "load", "gamma", "num_envs", "num_steps")
#: So many rounds are written into the curves at most; of a longer training only every n-th.
MOST_ROUNDS = 5000
#: What a round takes there, and a ghost of the longest usual try. Measured, and rounded up.
ROUND_BYTES, GHOST_BYTES = 2000, 200_000


def save_whole(what, path):
    """`torch.save`, but nobody ever finds half a file, also after a crash."""
    kept = io.BytesIO()
    torch.save(what, kept)
    write_whole(path, kept.getvalue())


def hint(told, all_m, test_finished, go_on):
    """What to do about a training in which fewer than half of the tries finish; None if more do. `told`: of each round the share that finished, and the metres that
    were left. `test_finished`: the better share of the test, if there was one. Tried on 17 tracks: longer helps where cars get better, another seed did not help anywhere."""
    if len(told) < 8:
        return None
    share, left = np.array(told).T
    quarter = len(left) // 4
    if max(share[-quarter:].mean(), test_finished or 0.0) >= 0.5:
        return None
    what = "few cars finish yet" if test_finished or share.max() > 0 else "no car has finished yet"
    farther = left[quarter : 2 * quarter].mean() - left[-quarter:].mean()
    oftener = share[-quarter:].mean() - share[quarter : 2 * quarter].mean()
    if farther > 0.05 * all_m or oftener > 0.02:
        return f"{what}, but they are getting better. Let them go on for longer:\n  {go_on}"
    return (
        f"{what}, and they have stopped getting better. Some tracks can't be learned yet, such as many with loops or steep walls, and platform tracks.\n"
        "  What works: https://github.com/hmatt1/tmds-toolkit/blob/main/docs/training.md#which-tracks-work"
    )


class NoCurves:
    """In the place of TensorBoard's writer when nobody has asked for it."""

    def add_scalar(self, *_):
        pass

    add_text = close = add_scalar


def curves(folder, wanted, purge_step):
    if not wanted:
        return NoCurves()
    try:
        from torch.utils.tensorboard import SummaryWriter
    except ImportError as e:
        raise SystemExit("--tensorboard needs it: pip install tensorboard") from e
    # It asks for the computer's name once, to put it into the name of its file. That is nobody's business who gets the folder.
    real = socket.gethostname
    socket.gethostname = lambda: "training"
    try:
        return SummaryWriter(folder, purge_step=purge_step)
    finally:
        socket.gethostname = real


def switches(args):
    """What was asked for, to be kept: of files only their names, not the folders where they lie."""
    told = {k: v for k, v in dataclasses.asdict(args).items() if k != "resume"}
    return {**told, **{k: os.path.basename(told[k]) for k in ("load",) if told[k]}, "env": env_name(args.env)}


def env_name(env):
    return os.path.basename(env) if env.endswith(".toml") else env


class Stop:
    """Ctrl+C: the round that is running is finished and everything is saved. The second time it ends at once."""

    def __init__(self):
        self.asked = False
        self.before = {}
        for name in ("SIGINT", "SIGTERM", "SIGBREAK"):
            if hasattr(signal, name):
                self.before[name] = signal.signal(getattr(signal, name), self)

    def __call__(self, number, frame):
        if self.asked:
            raise KeyboardInterrupt
        self.asked = True
        print("stopping after this round, then everything is saved. Once more ends it at once", flush=True)

    def over(self):
        """From here on Ctrl+C does what it always does."""
        for name, handler in self.before.items():
            signal.signal(getattr(signal, name), handler)


def arguments():
    """The switches. With --resume those of the training that goes on, unless they are said anew."""
    args = tyro.cli(Args)
    if args.resume is None:
        return args, None
    folder = args.resume
    path = os.path.join(folder, "training.pt")
    if not os.path.exists(path):
        raise SystemExit(
            f"{path} is not there: --resume wants the folder of a training that was stopped, such as runs/NAME"
        )
    kept = read_agent(path)
    known = {f.name for f in dataclasses.fields(Args)}
    before = {k: v for k, v in kept["switches"].items() if k in known}
    args = tyro.cli(Args, default=Args(**before))
    other = [f"--{k.replace('_', '-')}" for k in FIXED if getattr(args, k) != before[k]]
    if other:
        raise SystemExit(
            f"a training goes on as it was: {', '.join(other)} can't be changed. For a new one with the same agent: --load {folder}/agent.pt"
        )
    args.resume = folder
    return args, kept


def read_agent(path):
    """What `save_agent` has kept. `weights_only=True` lets nothing but plain values in; in versions of PyTorch before 2.10.0 that has known holes
    (CVE-2025-32434, CVE-2026-24747). It is a guard, no guarantee: open agents of people you trust."""
    if tuple(int(n) for n in torch.__version__.split("+")[0].split(".")[:2]) < (2, 10):
        raise SystemExit(
            f"--load and --resume need PyTorch 2.10 or newer: in {torch.__version__} opening somebody's file is not safe"
        )
    kept = torch.load(path, map_location="cpu", weights_only=True)
    if not isinstance(kept, dict) or kept.get("format") != FORMAT:
        raise SystemExit(f"{path} is no agent of this version of ppo.py")
    return kept


def load_agent(kept, agent, envs):
    """An error if the agent was made for other senses, settings or actions, a warning if for other versions or another track."""
    envs.check_interface(kept["interface"])
    if kept["track"] != envs.track["name"]:
        warnings.warn(f"this agent has learned on {kept['track']}, and is on {envs.track['name']} now", stacklevel=2)
    agent.load_state_dict(kept["weights"])


if __name__ == "__main__":
    if sys.argv[1:] == ["--list"]:
        for title, group in (("--sees", tmds_py.sees), ("--pays", tmds_py.pays), ("--ends", tmds_py.ends)):
            print(f"{title}\n{group}\n")
        raise SystemExit
    args, before = arguments()
    if args.ghosts and not 10 <= args.ghosts <= MOST_TRIES or not 0 < args.ghosts_mb <= MOST_MB:
        raise SystemExit(f"--ghosts is 0, or from 10 to {MOST_TRIES}; --ghosts-mb at most {MOST_MB:g}")
    args.batch_size = int(args.num_envs * args.num_steps)
    args.minibatch_size = int(args.batch_size // args.num_minibatches)
    args.num_iterations = args.total_timesteps // args.batch_size
    device = torch.device("cuda" if torch.cuda.is_available() and args.cuda else "cpu")

    backend, why = where_the_cars_drive(args, device)
    card = torch.cuda.get_device_name(device) if device.type == "cuda" else ""
    if backend == "cuda":
        print(
            f"everything runs on the graphics card, {card}: the cars, what they see and earn, the network and the learning"
        )
    elif card:
        print(f"the network and the learning run on the graphics card, {card}; the cars on the processor")
    else:
        print("everything runs on the processor")

    # env setup
    kept = before or (read_agent(args.load) if args.load else None)
    if kept and not args.track and not args.env.endswith(".toml"):
        # Where it has learned, unless somebody says otherwise.
        args.track = kept["track"]
    try:
        envs = tmds_py.make(
            what=os.path.join(args.resume, "environment.toml") if args.resume else args.env,
            # The file of a training that goes on knows its track, and whether it is still the same.
            tracks=None if args.resume else args.track,
            **{k: v for k in ("sees", "pays", "ends") if (v := getattr(args, k)) is not None and not args.resume},
            num_envs=args.num_envs,
            # One row of numbers for each car, which fits the storage below; the network takes it apart again.
            flat=True,
            autoreset_mode="SameStep",
            threads=args.env_threads,
            backend=backend,
        )
    except ValueError as e:
        # A track, a part or a game file that is not there: one sentence, not where in the program it was noticed.
        raise SystemExit(f"{e}") from None
    # Without --seed: what the environment's file says, or 1.
    args.seed = args.seed if args.seed is not None else envs.task.seed
    args.seed = args.seed if args.seed is not None else 1
    where = (
        f"{os.path.basename(args.env).removesuffix('.toml')}-{args.track or ''}".strip("-")
        .replace("/", "-")
        .replace(" ", "")
    )
    if args.resume:
        run = args.resume.replace("\\", "/").rstrip("/")
    else:
        run = "runs/" + new_run(f"{where}__{args.exp_name}__{args.seed}__{int(time.time())}")
    # How many times it was stopped: every part has chances of its own.
    part = before["part"] + 1 if before else 0

    # TRY NOT TO MODIFY: seeding
    random.seed(args.seed + 1_000_003 * part)
    np.random.seed((args.seed + 1_000_003 * part) % 2**32)
    torch.manual_seed(args.seed + 1_000_003 * part)
    torch.backends.cudnn.deterministic = args.torch_deterministic
    torch.set_num_threads(args.torch_threads)

    # With the seed that is used, whoever has named it.
    if not args.resume:
        envs.task.but(seed=args.seed).save(f"{run}/environment.toml", envs.track["fingerprint"])
    if args.gamma is not None and any(p.name == "closer" and p.settings.get("shaped") for p in envs.task.pays):
        raise SystemExit(
            "closer(shaped=1) has the discount in it, which is the environment's: set look_ahead_s there, not --gamma"
        )
    args.gamma = args.gamma if args.gamma is not None else envs.gamma
    # Here and not earlier, so that the seed and the discount are the ones that are used.
    global_step = before["global_step"] if before else 0
    # Everything from this step on is driven again, and forgotten there.
    writer = curves(run, args.tensorboard, global_step + 1 if before else None)
    writer.add_text(
        "hyperparameters",
        "|param|value|\n|-|-|\n%s" % ("\n".join([f"|{key}|{value}|" for key, value in switches(args).items()])),
    )
    # Whether the critic has senses of its own, instead of the actor's.
    critic = bool(envs.critic_layout)

    agent = Agent(envs).to(device)
    if kept:
        load_agent(kept, agent, envs)
    optimizer = optim.Adam(agent.parameters(), lr=args.learning_rate, eps=1e-5)
    if before:
        optimizer.load_state_dict(before["optimizer"])

    # What it writes, and no more than that.
    every = 1 + (args.num_iterations - 1) // MOST_ROUNDS
    weights = sum(p.numel() * p.element_size() for p in agent.parameters())
    pack = None
    if args.ghosts and backend == "cuda":
        print("no tries.ghostpack: only cars on the processor can be recorded (--backend cpu)")
    elif args.ghosts:
        pack = envs.record(
            f"{run}/tries.ghostpack",
            tries=args.ghosts,
            mb=args.ghosts_mb,
            name=args.name,
            driver="PPO",
            go_on=bool(before),
            decisions=global_step,
        )
    most_bytes = min(args.num_iterations, MOST_ROUNDS) * ROUND_BYTES + 5 * weights + 2 * GHOST_BYTES + 100_000
    most_mb = most_bytes / 2**20 + (args.ghosts_mb if pack else 0)
    print(f"it writes at most {most_mb:.0f} MB, all of it into {run}", flush=True)

    # ALGO Logic: Storage setup
    obs = torch.zeros((args.num_steps, args.num_envs) + envs.single_observation_space.shape).to(device)
    more = torch.zeros((args.num_steps, args.num_envs, envs.critic_layout.width)).to(device) if critic else obs
    actions = torch.zeros((args.num_steps, args.num_envs) + envs.single_action_space.shape).to(device)
    logprobs = torch.zeros((args.num_steps, args.num_envs)).to(device)
    rewards = torch.zeros((args.num_steps, args.num_envs)).to(device)
    dones = torch.zeros((args.num_steps, args.num_envs)).to(device)
    values = torch.zeros((args.num_steps, args.num_envs)).to(device)
    # Of the episodes that end: the metres to the finish, the finish time (NaN: none), and what each term of the reward gave.
    terms = envs.core.terms
    ended = torch.zeros((args.num_steps, args.num_envs), dtype=torch.bool).to(device)
    told = torch.zeros((args.num_steps, args.num_envs, 2 + len(terms))).to(device)

    head = ["global_step", "seconds", "episodes", "finished", "episodic_return", "to_finish_m", "finish_time_s", *terms]
    old = []
    if before and os.path.exists(f"{run}/progress.csv"):
        # After a crash it may have rounds that are driven again.
        with open(f"{run}/progress.csv", newline="") as f:
            old = [row for row in list(csv.reader(f))[1:] if row and int(row[0]) <= global_step]
    table = open(f"{run}/progress.csv", "w", newline="")
    rows = csv.writer(table)
    rows.writerows([head, *old])
    table.flush()
    best_time_s = before["best_time_s"] if before else float("inf")
    # Of every round, for the hint at the end.
    told_rounds = []

    def save():
        """The agent, and all that it takes to go on. The pack first: it may know more than the rest, but not less."""
        if pack:
            pack.save()
        save_agent(f"{run}/agent.pt", agent, envs, args)
        save_agent(
            f"{run}/training.pt",
            agent,
            envs,
            args,
            switches=switches(args),
            optimizer=optimizer.state_dict(),
            global_step=global_step,
            seconds=before_s + time.time() - start_time,
            best_time_s=float(best_time_s),
            part=part,
        )

    # TRY NOT TO MODIFY: start the game
    before_s = before["seconds"] if before else 0.0
    start_time = saved_at = time.time()
    begun_at = global_step
    stop = Stop()
    # Car i begins with the seed + i, so the seeds of two runs must lie further apart than there are cars.
    next_obs, infos = envs.reset(seed=args.seed * args.num_envs + part * 2**32)
    all_m = float(torch.as_tensor(envs.get("to_finish_m")).max())
    next_obs = torch.as_tensor(next_obs, device=device)
    next_more = torch.as_tensor(infos["critic"], device=device) if critic else next_obs
    next_done = torch.zeros(args.num_envs).to(device)

    for iteration in range(global_step // args.batch_size + 1, args.num_iterations + 1):
        # Annealing the rate if instructed to do so.
        if args.anneal_lr:
            frac = 1.0 - (iteration - 1.0) / args.num_iterations
            lrnow = frac * args.learning_rate
            optimizer.param_groups[0]["lr"] = lrnow

        for step in range(0, args.num_steps):
            global_step += args.num_envs
            obs[step] = next_obs
            if critic:
                more[step] = next_more
            dones[step] = next_done

            # ALGO LOGIC: action logic
            with torch.no_grad():
                action, logprob, _, value = agent.get_action_and_value(next_obs, next_more)
                values[step] = value.flatten()
            actions[step] = action
            logprobs[step] = logprob

            # TRY NOT TO MODIFY: execute the game and log data.
            next_obs, reward, terminations, truncations, infos = envs.step(for_the_cars(action, backend))
            next_obs, reward = torch.as_tensor(next_obs, device=device), torch.as_tensor(reward, device=device)
            next_more = torch.as_tensor(infos["critic"], device=device) if critic else next_obs
            over = torch.as_tensor(terminations | truncations, device=device)
            next_done = over.float()
            rewards[step] = reward
            # Out of time (truncated) is not the end of the task: the car could have driven on, and what that is worth, the critic says from
            # the last observation, not from next_obs, which is the next episode's. After finished or stuck (terminated) comes nothing.
            # With the cars on the card `infos` has it in every step: to ask whether any car was cut would mean waiting for the card.
            if "final_obs" in infos:
                cut = torch.as_tensor(truncations & ~terminations, device=device)
                last = torch.as_tensor(infos["final_critic" if critic else "final_obs"], device=device)
                with torch.no_grad():
                    rewards[step] += torch.where(cut, args.gamma * agent.get_value(last).flatten(), 0.0)
                told[step] = torch.stack(
                    [
                        torch.as_tensor(x, device=device)
                        for x in [infos["to_finish_m"], infos["finish_time_s"], *(infos["earned"][t] for t in terms)]
                    ],
                    1,
                )
            ended[step] = over

        # bootstrap value if not done
        with torch.no_grad():
            next_value = agent.get_value(next_more).reshape(1, -1)
            advantages = torch.zeros_like(rewards).to(device)
            lastgaelam = 0
            for t in reversed(range(args.num_steps)):
                if t == args.num_steps - 1:
                    nextnonterminal = 1.0 - next_done
                    nextvalues = next_value
                else:
                    nextnonterminal = 1.0 - dones[t + 1]
                    nextvalues = values[t + 1]
                delta = rewards[t] + args.gamma * nextvalues * nextnonterminal - values[t]
                advantages[t] = lastgaelam = delta + args.gamma * args.gae_lambda * nextnonterminal * lastgaelam
            returns = advantages + values

        # flatten the batch
        b_obs = obs.reshape((-1,) + envs.single_observation_space.shape)
        b_more = more.reshape(-1, more.shape[-1])
        b_logprobs = logprobs.reshape(-1)
        b_actions = actions.reshape((-1,) + envs.single_action_space.shape)
        b_advantages = advantages.reshape(-1)
        b_returns = returns.reshape(-1)
        b_values = values.reshape(-1)

        # Optimizing the policy and value network
        b_inds = np.arange(args.batch_size)
        clipfracs = []
        for epoch in range(args.update_epochs):
            if device.type == "cuda":
                b_inds = torch.randperm(args.batch_size, device=device)
            else:
                np.random.shuffle(b_inds)
            for start in range(0, args.batch_size, args.minibatch_size):
                end = start + args.minibatch_size
                mb_inds = b_inds[start:end]

                _, newlogprob, entropy, newvalue = agent.get_action_and_value(
                    b_obs[mb_inds], b_more[mb_inds], b_actions.long()[mb_inds]
                )
                logratio = newlogprob - b_logprobs[mb_inds]
                ratio = logratio.exp()

                with torch.no_grad():
                    # calculate approx_kl http://joschu.net/blog/kl-approx.html
                    old_approx_kl = (-logratio).mean()
                    approx_kl = ((ratio - 1) - logratio).mean()
                    clipfracs += [((ratio - 1.0).abs() > args.clip_coef).float().mean()]

                mb_advantages = b_advantages[mb_inds]
                if args.norm_adv:
                    mb_advantages = (mb_advantages - mb_advantages.mean()) / (mb_advantages.std() + 1e-8)

                # Policy loss
                pg_loss1 = -mb_advantages * ratio
                pg_loss2 = -mb_advantages * torch.clamp(ratio, 1 - args.clip_coef, 1 + args.clip_coef)
                pg_loss = torch.max(pg_loss1, pg_loss2).mean()

                # Value loss
                newvalue = newvalue.view(-1)
                if args.clip_vloss:
                    v_loss_unclipped = (newvalue - b_returns[mb_inds]) ** 2
                    v_clipped = b_values[mb_inds] + torch.clamp(
                        newvalue - b_values[mb_inds],
                        -args.clip_coef,
                        args.clip_coef,
                    )
                    v_loss_clipped = (v_clipped - b_returns[mb_inds]) ** 2
                    v_loss_max = torch.max(v_loss_unclipped, v_loss_clipped)
                    v_loss = 0.5 * v_loss_max.mean()
                else:
                    v_loss = 0.5 * ((newvalue - b_returns[mb_inds]) ** 2).mean()

                entropy_loss = entropy.mean()
                loss = pg_loss - args.ent_coef * entropy_loss + v_loss * args.vf_coef

                optimizer.zero_grad()
                loss.backward()
                nn.utils.clip_grad_norm_(agent.parameters(), args.max_grad_norm)
                optimizer.step()

            if args.target_kl is not None and approx_kl > args.target_kl:
                break

        # From here on numbers come to the processor, once in an iteration.
        var_y = b_returns.var(correction=0).item()
        explained_var = np.nan if var_y == 0 else 1 - (b_returns - b_values).var(correction=0).item() / var_y
        episodes = told[ended].cpu().numpy()
        best_times = torch.as_tensor(envs.get("best_time_s")).cpu().numpy()
        if np.nanmin(best_times, initial=np.inf) < best_time_s:
            best_time_s = np.nanmin(best_times)
            write_whole(f"{run}/best.ghost", envs.ghost(int(np.nanargmin(best_times)), fastest=True, name="PPO"))

        # TRY NOT TO MODIFY: record rewards for plotting purposes
        is_logged = iteration % every == 0 or iteration == args.num_iterations
        if is_logged:
            writer.add_scalar("charts/learning_rate", optimizer.param_groups[0]["lr"], global_step)
            writer.add_scalar("losses/value_loss", v_loss.item(), global_step)
            writer.add_scalar("losses/policy_loss", pg_loss.item(), global_step)
            writer.add_scalar("losses/entropy", entropy_loss.item(), global_step)
            writer.add_scalar("losses/old_approx_kl", old_approx_kl.item(), global_step)
            writer.add_scalar("losses/approx_kl", approx_kl.item(), global_step)
            writer.add_scalar("losses/clipfrac", torch.stack(clipfracs).mean().item(), global_step)
            writer.add_scalar("losses/explained_variance", explained_var, global_step)
            writer.add_scalar("charts/SPS", int((global_step - begun_at) / (time.time() - start_time)), global_step)
        if len(episodes):
            to_go, times, earned = episodes[:, 0], episodes[:, 1], episodes[:, 2:].mean(0)
            finished = np.isfinite(times)
            middle = float(np.median(times[finished])) if finished.any() else float("nan")
            seconds = before_s + time.time() - start_time
            told_rounds.append((finished.mean(), to_go.mean()))
            line = [len(episodes), finished.mean(), earned.sum(), to_go.mean(), middle, *earned]
            if is_logged:
                rows.writerow([global_step, f"{seconds:.1f}", line[0], *(f"{v:.3f}" for v in line[1:])])
                table.flush()
                writer.add_scalar("charts/episodic_return", earned.sum(), global_step)
                for term, points in zip(terms, earned):
                    writer.add_scalar(f"earned/{term}", points, global_step)
                writer.add_scalar("charts/finished", finished.mean(), global_step)
                if finished.any():
                    writer.add_scalar("charts/finish_time_s", middle, global_step)
            within = f", half of the finished within {middle:.2f} s" if finished.any() else ""
            print(
                f"step {global_step:>9,} {iteration / args.num_iterations:4.0%}  {seconds:4.0f} s  {len(episodes):4} episodes, "
                f"{finished.mean():4.0%} finished, {to_go.mean():5.0f} m short of the finish on average{within}",
                flush=True,
            )
        if stop.asked:
            break
        if time.time() - saved_at >= args.save_every_s:
            save()
            saved_at = time.time()

    save()
    stop.over()
    best = f"the fastest took {best_time_s:.2f} s" if best_time_s < float("inf") else "no car has finished yet"
    print(f"training, all episodes: {best}")
    if pack:
        print(f"{run}/tries.ghostpack has {pack}: open it in the toolkit to see them drive together")
    program = "tmds-train" if sys.argv[0] == "tmds-train" else f"python {sys.argv[0]}"
    test_finished = None
    if stop.asked:
        print(f"stopped at step {global_step:,} of {args.total_timesteps:,}. To go on: {program} --resume {run}")
    elif args.test_episodes > 0:
        table_of_test = envs.test(
            agent.policy(backend),
            tries=args.test_episodes,
            name="PPO",
            # The starts and the time are the test's own, the same for every agent and every seed.
            about={
                "method": f"PPO ({os.path.basename(__file__)})",
                "steps": global_step,
                "seeds": [args.seed],
                "learned_from": "its own tries" + (f", after {os.path.basename(args.load)}" if args.load else ""),
                "gamma": round(args.gamma, 6),
            },
        )
        table_of_test.save(f"{run}/test.toml")
        if table_of_test.ghost:
            table_of_test.save_ghost(f"{run}/test.ghost")
        print(f"test, nothing learned from it:\n{table_of_test}")
        test_finished = max(r["finished"] / r["tries"] for r in table_of_test.results)
    longer = f"{program} --resume {run} --total-timesteps {2 * args.total_timesteps}"
    advice = None if stop.asked else hint(told_rounds, all_m, test_finished, longer)
    if advice:
        print(f"\n{advice}\n")
    print(f"everything is in {run}")
    table.close()
    envs.close()
    writer.close()
