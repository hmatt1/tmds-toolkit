"""The environment on the graphics card against the one on the processor: same seeds, same actions, and after every step everything equal, bit
for bit: what is seen, each reward, the ends, infos, the last things seen, and all that is in each car.

    python tests/compare_cuda.py [--modes NextStep SameStep Disabled] [--tracks sta/easy/0 ...] [--cars 48] [--steps 800] [--seed 1]

Without --tracks: the made-up track and the 90 races, which need TMDS_ROM. The short version is in test_cuda.py.
"""

import argparse
import collections
import sys
import time
import warnings

import numpy as np
from gymnasium.vector import AutoresetMode

from tmds_py import ACTIONS, Batch, Buttons, ends, make, pays, sees, starts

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
                    make(num_envs=1, tracks=f"{environment}/{group}/{i}", threads=1)
                except ValueError as e:
                    if "no track" in str(e):
                        break
                    raise
                out.append(f"{environment}/{group}/{i}")
    return out


def follow(cars, pace):
    """The action of a driver who goes by the distances alone: towards the place ahead with the shortest way to go, slower where it bends."""
    place, ahead, left = (cars.get(n) for n in ["position_m", "forward", "left"])
    sides = np.array([0, -2, 2, -5, 5, -9, 9, -14, 14], np.float32)
    there = (place + 14 * ahead)[:, None] + sides[:, None] * left[:, None]
    there[..., 1] = np.maximum(there[..., 1], 0.2)
    best = sides[cars.to_goal_from(there.astype(np.float32)).argmin(1)]
    steer = np.where(best > 1, 0, np.where(best < -1, 2, 1))
    speed = (cars.get("velocity_m_per_s") * ahead).sum(1)
    wanted = np.where(steer == 1, pace, 0.6 * pace)
    return steer + np.where(speed > wanted + 3, 6, np.where(speed > wanted, 3, 0))


class Drivers:
    """Actions for all cars: some go by the distances, some of those now and then do anything, some always do."""

    def __init__(self, n, seed):
        self.rng = np.random.default_rng(seed)
        self.wild = np.resize([0.0, 0.0, 0.01, 0.05, 0.3, 1.0], n)
        self.pace = self.rng.uniform(15, 45, n)
        self.until = np.zeros(n, int)
        self.held = np.zeros(n, int)
        self.step = 0

    def __call__(self, cars):
        n = len(self.wild)
        sensible = follow(cars, self.pace)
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


#: Everything there is, and what is only there when asked for.
EVERYTHING = {
    "sees": [sees.lidar(rays=9, heights=3, slope=1, surface=1), *(p for p in sees if p.name != "lidar")],
    "critic_sees": [sees.lidar(rays=5, level=1, angle_deg=360, last=2), sees.to_finish(last=3)],
    "pays": list(pays),
    "ends": [ends.stuck(4), ends.time_limit(60), ends.off_track(6), ends.upside_down(3)],
}


def bits(x):
    return x.shape, str(x.dtype), x.tobytes()


def here(x):
    return x.cpu().numpy()


class Different(Exception):
    pass


def compare(
    track="made-up",
    mode="SameStep",
    cars=48,
    steps=800,
    seed=1,
    counts=None,
    fields=True,
    own=None,
    what="tmds/Beginner-v1",
    **task,
):
    """Raises `Different` at the first difference. `own`: what is otherwise for the processor, and the same for the card."""
    counts = collections.Counter() if counts is None else counts
    mode = AutoresetMode(mode)
    kwargs = {**EVERYTHING, "tracks": track, "actions": MORE_ACTIONS, "num_envs": cars, "flat": True, **task}
    kwargs |= {"autoreset_mode": mode, "threads": 8}
    ours, theirs = own or ({}, {})
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        cpu = make(what, **{**kwargs, **ours})
        gpu = make(what, **{**kwargs, **theirs}, backend="cuda")

    def check(what, a, b, only=None):
        if isinstance(a, dict):
            for name in a:
                check(f"{what}, {name}", a[name], b[name], only)
            return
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

    def check_infos(a, b, where=""):
        for name, x in a.items():
            if name not in b:
                raise Different(f"{track}, {mode.value}, step {k}: the card's infos have no {where}{name}")
            if isinstance(x, dict):
                check_infos(x, b[name], f"{name}.")
            else:
                check(where + name, x, b[name])

    k = -1
    a, b = cpu.reset(seed=seed), gpu.reset(seed=seed)
    check("the first thing seen", a[0], b[0])
    check_infos(a[1], b[1])
    check_cars()
    drivers = Drivers(cars, seed)
    before = {name: cpu.get(name).astype(int) for name in ["respawns", "step", "checkpoints", "laps_left"]}
    try:
        for k in range(steps):
            actions = drivers(cpu._cars)
            a, b = cpu.step(actions), gpu.step(gpu._xp.given(actions))
            for what, x, y in zip(["seen", "reward", "terminated", "truncated"], a, b, strict=False):
                check(what, x, y)
            check_cars()
            over = a[2] | a[3]
            # The card has all entries in every step, and says for whom they count.
            check("_end", a[4].get("_end", np.zeros(cars, bool)), b[4]["_end"])
            check_infos(a[4], b[4])
            for e in a[4]["end"][over] if over.any() else []:
                counts[cpu.end_name(e)] += 1
            if fields and k % 40 == 0:
                for name in Batch.FIELDS:
                    check(name, cpu.get(name), gpu.get(name))
            if mode is AutoresetMode.DISABLED and over.any():
                a, b = (env.reset(options={"reset_mask": over}) for env in (cpu, gpu))
                check("what is seen after a reset", a[0], b[0])
                check_infos(a[1], b[1])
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
        # Copies, and what they do next: with their own chance and with another. The buttons that led there have to come along: a ghost is
        # only written if they lead to the state that the copy is in.
        rows = np.arange(cars // 2)
        for env in (cpu, gpu):
            env.clone(rows, rows + cars // 2)
            env.put(env.moments(rows), rows[::-1].copy(), new_chance=True)
        check("what is seen after copying", cpu.seen(), gpu.seen())
        check_cars()

        def check_copies(what):
            for car in range(cars // 2 - 6, min(cars, cars // 2 + 6)):
                files = []
                for env in (cpu, gpu):
                    try:
                        files.append(env.ghost(car, current=True))
                    except ValueError as e:
                        files.append(str(e))
                if files[0] != files[1]:
                    raise Different(f"{track}, {mode.value}: the ghost of the copied car {car} {what} is different")
                if isinstance(files[0], bytes):
                    counts["ghosts of copies"] += 1
                elif not any(why in files[0] for why in ["not driven", "ends before the start"]):
                    raise Different(f"{track}, {mode.value}: the copied car {car} {what}: {files[0]}")

        check_copies("at once")
        if mode is AutoresetMode.DISABLED:
            check("over", cpu.core.over, gpu.core.over)
        else:
            for _ in range(5):
                a, b = cpu.step(actions), gpu.step(gpu._xp.given(actions))
                check("what is seen after copying", a[0], b[0])
            check_cars()
            check_copies("some steps later")
    finally:
        cpu.close()
        gpu.close()
    return counts


def a_run(track, seconds=8):
    """A drive of the processor's cars, for tries that begin within it."""
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        one = make(num_envs=1, tracks=track, starts=starts.countdown(0), ends=[ends.time_limit(60)], threads=1)
    one.reset(seed=0)
    for _ in range(int(seconds / one.decision_s) + 1):
        one.step(follow(one._cars, 30.0))
    return one.ghost(0, current=True)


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
    warnings.simplefilter("ignore")
    tracks = args.tracks or ["made-up", *races()]
    counts, begin, wrong = collections.Counter(), time.time(), 0
    for mode in args.modes:
        for i, track in enumerate(tracks):
            try:
                # Every third track with little time, so that this end is reached as well; and decisions of different lengths.
                more = {"ends": [ends.time_limit(20), ends.off_track(2)]} if i % 3 == 1 else {}
                more |= {"decision_steps": [4, 7, 1][i // 3 % 3], "starts": starts.countdown([0.7, 3][i % 2])}
                if i % 4 == 0:
                    more["starts"] = starts.run(a_run(track), at_s=6.5, vary_s=[0, 2][i % 8 // 4])
                    counts["tracks begun within a run"] += 1
                if i % 5 == 0:
                    more["pays"] = [pays.closer(shaped=1), *(p for p in pays if p.name != "closer")]
                compare(track, mode, args.cars, args.steps, args.seed + i, counts, **more)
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
