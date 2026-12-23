"""The environment on the graphics card against the one on the processor: same seeds, same actions, and after every step everything equal, bit
for bit: observations, rewards, ends, infos, last observations, and all that is in each car.

    python tests/compare_cuda.py [--modes NextStep SameStep Disabled] [--tracks sta/easy/0 ...] [--cars 48] [--steps 800] [--seed 1]

Without --tracks: the made-up track and the 90 races, which need TMDS_ROM. The short version is in test_cuda.py.
"""

import argparse
import collections
import sys
import time

import numpy as np
from gymnasium.vector import AutoresetMode

from tmds_py import ACTIONS, END, Batch, Buttons, RaceVectorEnv

#: The usual ones, and what puts a car back, turns it in the air, or slides.
MORE_ACTIONS = (
    *ACTIONS,
    Buttons.RESPAWN,
    Buttons.RESTART,
    Buttons.ACCELERATE | Buttons.DOWN,
    Buttons.ACCELERATE | Buttons.BRAKE | Buttons.LEFT,
)


def races():
    """The 90 of them, as far as they can be opened: a name that is not a race says so."""
    out = []
    for environment in ["sta", "des", "ral"]:
        for group in ["practice", "easy", "medium", "hard", "extreme", "bonus"]:
            for i in range(20):
                try:
                    RaceVectorEnv(1, track=f"{environment}/{group}/{i}", threads=1)
                except ValueError as e:
                    if "no track" in str(e):
                        break
                    raise
                out.append(f"{environment}/{group}/{i}")
    return out


class Drivers:
    """Actions for all cars from what they see: some follow the line, some of those now and then do anything, some always do."""

    def __init__(self, n, seed):
        self.rng = np.random.default_rng(seed)
        self.wild = np.resize([0.0, 0.0, 0.01, 0.05, 0.3, 1.0], n)
        self.pace = self.rng.uniform(0.8, 2.0, n)
        self.until = np.zeros(n, int)
        self.held = np.zeros(n, int)
        self.step = 0

    def __call__(self, seen):
        n = len(self.wild)
        forward, left = seen[:, 35], seen[:, 36]
        steer = np.where((left > 0.08 * abs(forward)) | (forward < 0), 0, np.where(left < -0.08 * abs(forward), 2, 1))
        wanted = (38.0 - 45.0 * abs(seen[:, 42])) * self.pace
        speed = seen[:, 0] * 50
        sensible = steer + np.where(speed > wanted + 4, 6, np.where(speed > wanted, 3, 0))
        # Something wild is held for a while.
        begins = (self.step >= self.until) & (self.rng.random(n) < self.wild)
        self.until[begins] = self.step + self.rng.integers(1, 20, begins.sum())
        rare = self.rng.random(n) < 0.15
        self.held[begins] = np.where(
            rare,
            self.rng.integers(9, len(MORE_ACTIONS), n),
            self.rng.choice(9, n, p=[0.2, 0.3, 0.2, 0.05, 0.05, 0.05, 0.05, 0.05, 0.05]),
        )[begins]
        self.step += 1
        return np.where(self.step <= self.until, self.held, sensible).astype(np.int64)


def bits(x):
    return x.shape, str(x.dtype), x.tobytes()


def here(x):
    return x.cpu().numpy()


class Different(Exception):
    pass


def compare(track="made-up", mode="SameStep", cars=48, steps=800, seed=1, counts=None, fields=True, hooks=None, **task):
    """Raises `Different` at the first difference. `hooks`: one's own functions for the processor, and the same for the card."""
    counts = collections.Counter() if counts is None else counts
    mode = AutoresetMode(mode)
    kwargs = {"track": track, "random_start": 10, "actions": MORE_ACTIONS, "autoreset_mode": mode, "threads": 8, **task}
    ours, theirs = hooks or ({}, {})
    cpu = RaceVectorEnv(cars, **kwargs, **ours)
    gpu = RaceVectorEnv(cars, backend="cuda", **kwargs, **theirs)
    plain = "observation" not in ours

    def check(what, a, b, only=None):
        a, b = np.asarray(a), here(b)
        if only is not None:
            a, b = a[only], b[only]
        if bits(a) != bits(b):
            places = np.argwhere(np.asarray(a != b)) if a.shape == b.shape else []
            raise Different(
                f"{track}, {mode.value}, step {k}: {what} is different, first at {places[:1]}: {a.dtype} {b.dtype}"
            )
        counts["numbers"] += a.size

    def check_cars():
        a, b = cpu._cars.fingerprints(), gpu._cars.fingerprints()
        counts["states"] += cars
        if not np.array_equal(a, b):
            i = int(np.flatnonzero(a != b)[0])
            pairs = zip(cpu._cars.text(i).splitlines(), gpu._cars.text(i).splitlines(), strict=False)
            lines = [f"{x.strip()} / {y.strip()}" for x, y in pairs if x != y]
            raise Different(f"{track}, {mode.value}, step {k}: car {i} (processor / card): {'; '.join(lines[:4])}")

    k = -1
    seen, other = cpu.reset(seed=seed)[0], gpu.reset(seed=seed)[0]
    check("the first observation", seen, other)
    check_cars()
    drivers = Drivers(cars, seed)
    before = {name: cpu.get(name).astype(int) for name in ["respawns", "step", "checkpoints", "laps_left"]}
    try:
        for k in range(steps):
            actions = drivers(seen if plain else np.zeros((cars, 57)))
            a, b = cpu.step(actions), gpu.step(gpu._arrays.actions(actions))
            for what, x, y in zip(["observation", "reward", "terminated", "truncated"], a, b, strict=False):
                check(what, x, y)
            check_cars()
            over = a[2] | a[3]
            for name in ["end", "progress_m", "finish_time_s"]:
                for x, y in [(a[4], b[4]), (a[4].get("final_info", {}), b[4].get("final_info", {}))]:
                    if name in y:
                        check("_" + name, x.get("_" + name, np.zeros(cars, bool)), y["_" + name])
                    if name in x:
                        check(name, x[name], y[name])
            if "final_obs" in b[4]:
                check("_final_obs", a[4].get("_final_obs", np.zeros(cars, bool)), b[4]["_final_obs"])
            if over.any():
                if mode is AutoresetMode.SAME_STEP:
                    check("final_obs", np.stack(a[4]["final_obs"][over]), b[4]["final_obs"][gpu._arrays.given(over)])
                for e in a[4]["end"][over]:
                    counts[END[e]] += 1
            if fields and k % 40 == 0:
                for name in Batch.FIELDS:
                    check(name, cpu.get(name), gpu.get(name))
            seen = a[0]
            if mode is AutoresetMode.DISABLED and over.any():
                seen, other = (env.reset(options={"reset_mask": over})[0] for env in (cpu, gpu))
                check("the observation after a reset", seen, other)
                check_cars()
            counts["steps"] += cars
            # What was reached: put back to a checkpoint and to the start, checkpoints, laps.
            now = {name: cpu.get(name).astype(int) for name in ["respawns", "step", "checkpoints", "laps_left"]}
            going_on = ~over
            counts["respawns"] += int(((now["respawns"] > before["respawns"]) & going_on).sum())
            counts["restarts"] += int(((now["step"] < before["step"]) & (now["step"] < 0) & going_on).sum())
            counts["checkpoints"] += int(((now["checkpoints"] > before["checkpoints"]) & going_on).sum())
            counts["laps"] += int(((now["laps_left"] < before["laps_left"]) & going_on).sum())
            before = now
        # The buttons on the card, too: the files are byte for byte the same.
        for car in range(min(cars, 12)):
            for which in [{}, {"current": True}, {"fastest": True}]:
                files = []
                for env in (cpu, gpu):
                    try:
                        files.append(env.ghost(car, **which))
                    except ValueError as e:
                        files.append(str(e))
                if files[0] != files[1]:
                    raise Different(f"{track}, {mode.value}: the ghost of car {car}, {which}, is different")
                counts["ghosts"] += isinstance(files[0], bytes)
    finally:
        cpu.close()
        gpu.close()
    return counts


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--modes", nargs="+", default=[m.value for m in AutoresetMode])
    p.add_argument("--tracks", nargs="+")
    p.add_argument("--cars", type=int, default=48)
    p.add_argument("--steps", type=int, default=800)
    p.add_argument("--seed", type=int, default=1)
    args = p.parse_args()
    import torch

    torch.cuda.set_per_process_memory_fraction(0.2)
    tracks = args.tracks or ["made-up", *races()]
    counts, begin, wrong = collections.Counter(), time.time(), 0
    for mode in args.modes:
        for i, track in enumerate(tracks):
            try:
                # Every third track with little time, so that this end is reached as well.
                short = {"time_limit_s": 20.0} if i % 3 == 1 else {}
                compare(track, mode, args.cars, args.steps, args.seed + i, counts, **short)
            except Different as e:
                wrong += 1
                print("DIFFERENT:", e, flush=True)
                if wrong >= 5:
                    sys.exit(1)
    print(f"{len(tracks)} tracks, {', '.join(args.modes)}, {time.time() - begin:.0f} s: {wrong} differences")
    print(", ".join(f"{name} {n:,}" for name, n in counts.items()))
    sys.exit(wrong > 0)


if __name__ == "__main__":
    main()
