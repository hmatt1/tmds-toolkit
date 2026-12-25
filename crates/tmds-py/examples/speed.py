# How fast the cars are through Python, and what part of the time is Python's own:
#
#   python examples/speed.py [track]          and the same in Rust: cargo run --release -p tmds-py --example training_speed -- [track]
import sys
import time

import numpy as np

from tmds_py import Sim, make, pays, starts

UPDATES = 4


def rate(cars, once, seconds=1.5):
    """Updates of the game in a second, all cars together: the best of ten tries, because other programs only ever make it slower."""
    tries = []
    for _ in range(10):
        n, begin = 0, time.perf_counter()
        while time.perf_counter() - begin < seconds / 10:
            for _ in range(8):
                once()
            n += 8
        tries.append(n * cars * UPDATES / (time.perf_counter() - begin))
    return max(tries)


@pays.part
def own(cars):
    return cars.speed_m_per_s


def main():
    track = sys.argv[1] if len(sys.argv) > 1 else "made-up"
    print(f"{track}; millions of updates a second, {UPDATES} in a decision")
    print(f"{'cars':>6} {'threads':>8} {'environment':>12} {'own reward':>11} {'plain Sim':>10}   Python's part")
    for cars in [1, 256, 4096]:
        for threads in [1, 8, 16, 0]:
            if cars == 1 and threads != 1:
                continue
            rng = np.random.default_rng(1)
            actions = rng.integers(0, 3, (64, cars))
            row = []
            for more in [[], [own]]:
                paid = [pays.closer(), pays.finish(), *more]
                envs = make(num_envs=cars, tracks=track, threads=threads, pays=paid, starts=starts.countdown(3))
                envs.reset(seed=1)
                k = [0]

                def once(envs=envs, k=k, actions=actions):
                    k[0] += 1
                    # The same buttons for a while, as a driver would.
                    envs.step(actions[k[0] // 8 % 64])

                rate(cars, once, 0.5)
                row.append(rate(cars, once))
                if not more:
                    # The same step without the call into Rust.
                    native, envs.core.cars = envs.core.cars, Nothing(envs.core.cars)
                    begin = time.perf_counter()
                    for _ in range(2000):
                        envs.step(actions[0])
                    python = (time.perf_counter() - begin) / 2000
                    envs.core.cars = native
            sim = Sim(track, cars, threads=threads)
            sim.step(0, 181)
            held = np.where(actions[0] == 0, 0x21, np.where(actions[0] == 1, 1, 0x11)).astype(np.uint16)
            row.append(rate(cars, lambda sim=sim, held=held: sim.step(held, UPDATES)))
            part = python / (cars * UPDATES / row[0])
            print(
                f"{cars:>6} {threads or 'all':>8} {row[0] / 1e6:>12.2f} {row[1] / 1e6:>11.2f} {row[2] / 1e6:>10.2f}"
                f"   {python * 1e6:.0f} us a step, {part:.0%}"
            )


class Nothing:
    """In the place of the cars: every call comes back at once."""

    def __init__(self, cars):
        self._cars = cars

    def decide(self, *_):
        pass

    reset = decide

    def __getattr__(self, name):
        return getattr(self._cars, name)


if __name__ == "__main__":
    main()
