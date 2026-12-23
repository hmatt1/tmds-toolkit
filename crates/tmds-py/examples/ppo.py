# CleanRL's ppo.py (https://docs.cleanrl.dev/rl-algorithms/ppo/#ppopy), copyright (c) 2019 CleanRL developers, under the MIT licence in
# LICENSE-CleanRL beside this file, with these changes:
#   - all cars in one environment, `gym.make_vec`, in the mode "SameStep" that this loop expects
#   - with a graphics card the cars drive there as well, if the kernels were built (docs/training.md). Then nothing goes to the processor
#     before the end of an iteration: no `if any car ...`, the shuffling as in CleanRL's ppo_continuous_action_isaacgym.py
#   - an episode that only ran out of time is worth what its last observation still promises; CleanRL's counts nothing after it
#   - the statistics of the episodes are kept where the network is, and with them how many finish; also as a table, progress.csv
#   - at the end the best finished episode as a ghost, which the app plays, the agent itself, and a test of it: test.csv
#   - no Weights and Biases, no video; the numbers under "Algorithm specific arguments" fit many cars on a processor
#
#   python examples/ppo.py                                                      the made-up track, no game needed
#   python examples/ppo.py --env-id tmds/Race-v1 --track sta/easy/0             a race of your own ROM, named by TMDS_ROM
import csv
import os
import random
import time
from dataclasses import dataclass
from typing import Literal, Optional

import gymnasium as gym
import numpy as np
import torch
import torch.nn as nn
import torch.optim as optim
import tyro
from torch.distributions.categorical import Categorical
from torch.utils.tensorboard import SummaryWriter

import tmds_py  # noqa: F401  (registers the environments)


@dataclass
class Args:
    exp_name: str = os.path.basename(__file__)[: -len(".py")]
    """the name of this experiment"""
    seed: int = 1
    """seed of the experiment"""
    torch_deterministic: bool = True
    """if toggled, `torch.backends.cudnn.deterministic=False`"""
    cuda: bool = True
    """if toggled, everything runs on the graphics card, if there is one that can"""
    backend: Optional[Literal["cuda", "cpu"]] = None
    """where the cars drive, if not chosen by --cuda and what there is"""
    torch_threads: int = 8
    """threads for the network, on the processor"""
    env_threads: int = 8
    """threads for the cars, on the processor"""

    # Algorithm specific arguments
    env_id: str = "tmds/MadeUp-v1"
    """the id of the environment"""
    track: Optional[str] = None
    """the track, for tmds/Race-v1"""
    total_timesteps: int = 2_000_000
    """total timesteps of the experiments"""
    learning_rate: float = 1e-3
    """the learning rate of the optimizer"""
    num_envs: int = 256
    """the number of cars"""
    num_steps: int = 128
    """the number of steps to run in each environment per policy rollout"""
    random_start: int = 10
    """up to so many random decisions at the start of an episode"""
    test_episodes: int = 256
    """episodes that the finished agent drives as a test, once with chance in its actions and once without"""
    anneal_lr: bool = True
    """Toggle learning rate annealing for policy and value networks"""
    gamma: float = 0.99
    """the discount factor gamma"""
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


class Agent(nn.Module):
    def __init__(self, envs):
        super().__init__()
        self.critic = nn.Sequential(
            layer_init(nn.Linear(np.array(envs.single_observation_space.shape).prod(), 64)),
            nn.Tanh(),
            layer_init(nn.Linear(64, 64)),
            nn.Tanh(),
            layer_init(nn.Linear(64, 1), std=1.0),
        )
        self.actor = nn.Sequential(
            layer_init(nn.Linear(np.array(envs.single_observation_space.shape).prod(), 64)),
            nn.Tanh(),
            layer_init(nn.Linear(64, 64)),
            nn.Tanh(),
            layer_init(nn.Linear(64, envs.single_action_space.n), std=0.01),
        )

    def get_value(self, x):
        return self.critic(x)

    def get_action_and_value(self, x, action=None):
        logits = self.actor(x)
        # The check of the numbers would wait for the card each time.
        probs = Categorical(logits=logits, validate_args=False)
        if action is None:
            action = probs.sample()
        return action, probs.log_prob(action), probs.entropy(), self.critic(x)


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


def test(agent, args, env_kwargs, greedy):
    """One episode of each car, which nothing is learned from: whether it finished, and its time. The starts are others than in the training."""
    envs = gym.make_vec(args.env_id, num_envs=args.test_episodes, **env_kwargs)
    device = next(agent.parameters()).device
    times = torch.full((args.test_episodes,), torch.nan, device=device)
    over = torch.zeros(args.test_episodes, dtype=torch.bool, device=device)
    seen, _ = envs.reset(seed=2**40 + args.seed * args.test_episodes)
    while not over.all():
        with torch.no_grad():
            logits = agent.actor(torch.as_tensor(seen, device=device))
        action = logits.argmax(1) if greedy else Categorical(logits=logits).sample()
        seen, _, terminations, truncations, infos = envs.step(for_the_cars(action, env_kwargs["backend"]))
        ends = torch.as_tensor(terminations | truncations, device=device)
        if "finish_time_s" in infos:
            times = torch.where(ends & ~over, torch.as_tensor(infos["finish_time_s"], device=device), times)
        over |= ends
    envs.close()
    return times.cpu().numpy()


def for_the_cars(action, backend):
    return action if backend == "cuda" else action.cpu().numpy()


if __name__ == "__main__":
    args = tyro.cli(Args)
    args.batch_size = int(args.num_envs * args.num_steps)
    args.minibatch_size = int(args.batch_size // args.num_minibatches)
    args.num_iterations = args.total_timesteps // args.batch_size
    where = f"{args.env_id}-{args.track or ''}".strip("-").replace("/", "-")
    run_name = f"{where}__{args.exp_name}__{args.seed}__{int(time.time())}"
    writer = SummaryWriter(f"runs/{run_name}")
    writer.add_text(
        "hyperparameters",
        "|param|value|\n|-|-|\n%s" % ("\n".join([f"|{key}|{value}|" for key, value in vars(args).items()])),
    )

    # TRY NOT TO MODIFY: seeding
    random.seed(args.seed)
    np.random.seed(args.seed)
    torch.manual_seed(args.seed)
    torch.backends.cudnn.deterministic = args.torch_deterministic
    torch.set_num_threads(args.torch_threads)

    device = torch.device("cuda" if torch.cuda.is_available() and args.cuda else "cpu")

    backend, why = where_the_cars_drive(args, device)
    card = torch.cuda.get_device_name(device) if device.type == "cuda" else ""
    if backend == "cuda":
        print(
            f"everything runs on the graphics card, {card}: the cars, what they see and earn, the network and the learning"
        )
    elif card:
        print(f"the network and the learning run on the graphics card, {card}; the cars on the processor ({why})")
    else:
        print("everything runs on the processor")

    # env setup
    env_kwargs = {"random_start": args.random_start, "threads": args.env_threads, "backend": backend}
    if args.track:
        env_kwargs["track"] = args.track
    envs = gym.make_vec(args.env_id, num_envs=args.num_envs, autoreset_mode="SameStep", **env_kwargs)
    cars = envs.unwrapped
    assert isinstance(envs.single_action_space, gym.spaces.Discrete), "only discrete action space is supported"

    agent = Agent(envs).to(device)
    optimizer = optim.Adam(agent.parameters(), lr=args.learning_rate, eps=1e-5)

    # ALGO Logic: Storage setup
    obs = torch.zeros((args.num_steps, args.num_envs) + envs.single_observation_space.shape).to(device)
    actions = torch.zeros((args.num_steps, args.num_envs) + envs.single_action_space.shape).to(device)
    logprobs = torch.zeros((args.num_steps, args.num_envs)).to(device)
    rewards = torch.zeros((args.num_steps, args.num_envs)).to(device)
    dones = torch.zeros((args.num_steps, args.num_envs)).to(device)
    values = torch.zeros((args.num_steps, args.num_envs)).to(device)
    # Of the episodes that end: their reward, progress and finish time (NaN: none).
    ended = torch.zeros((args.num_steps, args.num_envs), dtype=torch.bool).to(device)
    told = torch.zeros((args.num_steps, args.num_envs, 3)).to(device)
    episode_return = torch.zeros(args.num_envs).to(device)

    table = open(f"runs/{run_name}/progress.csv", "w", newline="")
    rows = csv.writer(table)
    rows.writerow(["global_step", "seconds", "episodes", "finished", "episodic_return", "progress_m", "finish_time_s"])
    best_time_s = float("inf")

    # TRY NOT TO MODIFY: start the game
    global_step = 0
    start_time = time.time()
    # Car i begins with the seed + i, so the seeds of two runs must lie further apart than there are cars.
    next_obs, _ = envs.reset(seed=args.seed * args.num_envs)
    next_obs = torch.as_tensor(next_obs, device=device)
    next_done = torch.zeros(args.num_envs).to(device)

    for iteration in range(1, args.num_iterations + 1):
        # Annealing the rate if instructed to do so.
        if args.anneal_lr:
            frac = 1.0 - (iteration - 1.0) / args.num_iterations
            lrnow = frac * args.learning_rate
            optimizer.param_groups[0]["lr"] = lrnow

        for step in range(0, args.num_steps):
            global_step += args.num_envs
            obs[step] = next_obs
            dones[step] = next_done

            # ALGO LOGIC: action logic
            with torch.no_grad():
                action, logprob, _, value = agent.get_action_and_value(next_obs)
                values[step] = value.flatten()
            actions[step] = action
            logprobs[step] = logprob

            # TRY NOT TO MODIFY: execute the game and log data.
            next_obs, reward, terminations, truncations, infos = envs.step(for_the_cars(action, backend))
            next_obs, reward = torch.as_tensor(next_obs, device=device), torch.as_tensor(reward, device=device)
            over = torch.as_tensor(terminations | truncations, device=device)
            next_done = over.float()
            rewards[step] = reward
            # Out of time (truncated) is not the end of the task: the car could have driven on, and what that is worth, the critic says from
            # the last observation, not from next_obs, which is the next episode's. After finished, lost or stuck (terminated) comes nothing.
            cut = truncations & ~terminations
            if backend == "cuda":
                # Of all cars, and only those count that were cut: to ask whether there are any would mean waiting for the card.
                with torch.no_grad():
                    last_value = agent.get_value(infos["final_obs"]).flatten()
                rewards[step] += torch.where(cut, args.gamma * last_value, 0.0)
            elif cut.any():
                with torch.no_grad():
                    last_value = agent.get_value(torch.Tensor(np.stack(infos["final_obs"][cut])).to(device)).flatten()
                rewards[step, torch.tensor(cut).to(device)] += args.gamma * last_value

            episode_return += reward
            ended[step], told[step, :, 0] = over, episode_return
            if "progress_m" in infos:
                told[step, :, 1] = torch.as_tensor(infos["progress_m"], device=device)
                told[step, :, 2] = torch.as_tensor(infos["finish_time_s"], device=device)
            episode_return *= 1.0 - next_done

        # bootstrap value if not done
        with torch.no_grad():
            next_value = agent.get_value(next_obs).reshape(1, -1)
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

                _, newlogprob, entropy, newvalue = agent.get_action_and_value(b_obs[mb_inds], b_actions.long()[mb_inds])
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
        best_times = torch.as_tensor(cars.get("best_time_s")).cpu().numpy()
        if np.nanmin(best_times, initial=np.inf) < best_time_s:
            best_time_s = np.nanmin(best_times)
            cars.save_ghost(f"runs/{run_name}/best.ghost", int(np.nanargmin(best_times)), fastest=True, name="PPO")

        # TRY NOT TO MODIFY: record rewards for plotting purposes
        writer.add_scalar("charts/learning_rate", optimizer.param_groups[0]["lr"], global_step)
        writer.add_scalar("losses/value_loss", v_loss.item(), global_step)
        writer.add_scalar("losses/policy_loss", pg_loss.item(), global_step)
        writer.add_scalar("losses/entropy", entropy_loss.item(), global_step)
        writer.add_scalar("losses/old_approx_kl", old_approx_kl.item(), global_step)
        writer.add_scalar("losses/approx_kl", approx_kl.item(), global_step)
        writer.add_scalar("losses/clipfrac", torch.stack(clipfracs).mean().item(), global_step)
        writer.add_scalar("losses/explained_variance", explained_var, global_step)
        writer.add_scalar("charts/SPS", int(global_step / (time.time() - start_time)), global_step)
        if len(episodes):
            gained, progress, times = episodes.T
            finished = np.isfinite(times)
            middle = float(np.median(times[finished])) if finished.any() else float("nan")
            seconds = time.time() - start_time
            line = [len(episodes), finished.mean(), gained.mean(), progress.mean(), middle]
            rows.writerow([global_step, f"{seconds:.1f}", line[0], *(f"{v:.3f}" for v in line[1:])])
            table.flush()
            writer.add_scalar("charts/episodic_return", gained.mean(), global_step)
            writer.add_scalar("charts/finished", finished.mean(), global_step)
            if finished.any():
                writer.add_scalar("charts/finish_time_s", middle, global_step)
            within = f", half of the finished within {middle:.2f} s" if finished.any() else ""
            print(
                f"step {global_step:>9,}  {seconds:4.0f} s  {len(episodes):4} episodes, {finished.mean():4.0%} finished, "
                f"{progress.mean():5.0f} m on average{within}"
            )

    torch.save(agent.state_dict(), f"runs/{run_name}/agent.pt")
    best = f"the fastest took {best_time_s:.2f} s" if best_time_s < float("inf") else "no car has finished yet"
    print(f"training, all episodes: {best}")
    if args.test_episodes > 0:
        with open(f"runs/{run_name}/test.csv", "w", newline="") as f:
            results = csv.writer(f)
            results.writerow(["actions", "episodes", "finished", "median_s", "best_s"])
            for name, greedy in [("with chance", False), ("the likeliest", True)]:
                times = test(agent, args, env_kwargs, greedy)
                done = times[np.isfinite(times)]
                middle, fastest = (np.median(done), done.min()) if len(done) else (np.nan, np.nan)
                results.writerow([name, len(times), len(done), f"{middle:.3f}", f"{fastest:.3f}"])
                within = f", half of them within {middle:.2f} s, the fastest in {fastest:.2f} s" if len(done) else ""
                print(f"test, actions {name}: {len(done)} of {len(times)} finished{within}")
    print(f"everything is in runs/{run_name}")
    table.close()
    envs.close()
    writer.close()
