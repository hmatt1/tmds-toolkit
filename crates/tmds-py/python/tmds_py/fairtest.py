"""One test for every finished agent, whatever made it: `envs.test(policy)`. Two tables with the same settings can be compared."""

from __future__ import annotations

import dataclasses
import inspect
import os
import warnings

import numpy as np
from gymnasium.vector import AutoresetMode

from . import _native
from .core import ENDS
from .task import toml

#: Seeds of tests begin here, so that no training that counts its seeds from 0 has seen these starts.
FIRST_SEED = 2**40
#: No try of a test goes on for longer, whatever the environment's ends say.
LONGEST_S = 600.0


@dataclasses.dataclass
class Table:
    """What came out, and everything that decides it. `print(table)`, `table.save("test.toml")`, `table.save_ghost("best.ghost")`."""

    #: One for each way to choose: with chance, and without.
    results: list[dict]
    #: What the agent knew, on which track, with which versions.
    about: dict
    #: The whole environment, as in its file.
    task: dict
    #: The best run of all as a `.ghost` file, or None.
    ghost: bytes | None = None

    def save(self, path: str | os.PathLike) -> None:
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(toml({**self.about, "results": self.results}))
            # The same as in the environment's own file, one level down.
            f.write("\n[environment]\n" + toml(self.task, "environment."))

    def save_ghost(self, path: str | os.PathLike) -> None:
        if self.ghost is None:
            raise ValueError("no try has finished, so there is no best run")
        with open(path, "wb") as f:
            f.write(self.ghost)

    def __str__(self):
        out = []
        for r in self.results:
            line = f"{r['actions']}: {r['finished']} of {r['tries']} tries finished ({r['finished'] / r['tries']:.0%})"
            if r["finished"]:
                line += f", half of them within {r['median_s']:.2f} s, the best in {r['best_s']:.2f} s"
            others = ", ".join(f"{n} {name}" for name, n in r["others"].items())
            out.append(line + (f"; the others: {others}" if others else ""))
        out += [f"{k}: {', '.join(map(str, v)) if isinstance(v, list) else v}" for k, v in self.about.items()]
        return "\n".join(out)


def _here(x) -> np.ndarray:
    return x.cpu().numpy() if hasattr(x, "cpu") else np.asarray(x)


def _route(task) -> str:
    """Whether the way over the track was used, and by whom."""
    seen = [p.name for p in task.sees if p.name in ("left", "everything")]
    critic = [p.name for p in task.critic_sees if p.name in ("left", "everything")]
    out = [f"seen ({', '.join(seen)})"] if seen else []
    out += [f"seen by the critic ({', '.join(critic)})"] if critic else []
    paid = [p.name for p in task.pays if p.name == "closer"]
    ended = [p.name for p in task.ends if p.name == "stuck"]
    out += [f"in the reward ({paid[0]})"] if paid else []
    out += [f"in the ends ({ended[0]})"] if ended else []
    return ", ".join(out) or "not used"


def fair_test(
    envs,
    policy,
    *,
    tries: int = 256,
    chance=None,
    seed: int = 0,
    vary_s: float | None = None,
    name: str | None = None,
    **made,
) -> Table:
    """Lets an agent drive `tries` tries from slightly different starts, and nothing is learned from them.

    policy      a function from what the cars see, as `envs.step` gives it, to an action for each. If it has a second parameter, `chance`, it is
                told whether to choose with chance (True) or the likeliest action (False), and both are tested
    chance      only this one of the two
    seed        other starts. They are never those of a training
    vary_s      how different the starts are; the environment's own if it varies them, or 0.7 s
    name        the driver's name in the ghost
    made        how the agent came about, for the table: method="PPO", steps=2_000_000, seeds=[1], learned_from="its own tries", ...
    """
    task = envs.task
    varied = vary_s if vary_s is not None else task.starts.vary_s or 0.7
    task = task.but(starts=dataclasses.replace(task.starts, vary_s=float(varied)))
    tells = "chance" in inspect.signature(policy).parameters
    ways = [None] if not tells else [True, False] if chance is None else [bool(chance)]
    results, best, ghost = [], np.inf, None
    with warnings.catch_warnings():
        # What there is to say was said when `envs` was made.
        warnings.simplefilter("ignore")
        test = type(envs)(tries, task, autoreset_mode=AutoresetMode.DISABLED, **envs._run)
    xp = test._xp
    try:
        for way in ways:
            seen, _ = test.reset(seed=FIRST_SEED + seed * tries)
            core = test.core
            counted, ends, times = np.zeros(tries, bool), np.zeros(tries, int), np.full(tries, np.nan)
            for _ in range(int(LONGEST_S / test.decision_s)):
                test.check()
                core.actions[...] = xp.given(policy(seen, chance=way) if tells else policy(seen))
                # Not `step`: that wants those that have ended put back first. Here they go on, and only their first end counts.
                core.decide()
                new = _here(core.over) & ~counted
                if new.any():
                    ends[new] = _here(core.end)[new]
                    finished = np.flatnonzero(new & (ends == 1))
                    times[finished] = _here(core.told["finish_time_s"])[finished]
                    if len(finished) and times[finished].min() < best:
                        first = finished[times[finished].argmin()]
                        best, ghost = float(times[first]), test.ghost(int(first), name=name)
                    counted |= new
                    if counted.all():
                        break
                seen = test.seen()
            done = times[np.isfinite(times)]
            results.append(
                {
                    "actions": {True: "with chance", False: "the likeliest", None: "as the agent chooses"}[way],
                    "tries": tries,
                    "finished": len(done),
                    "best_s": float(done.min()) if len(done) else float("nan"),
                    "median_s": float(np.median(done)) if len(done) else float("nan"),
                    "others": {n: int((ends == k).sum()) for k, n in enumerate(ENDS) if k != 1 and (ends == k).any()},
                }
            )
    finally:
        test.close()
    track = envs.track
    about = {
        "track": track["name"],
        "fingerprint": track["fingerprint"],
        "doubts": track["doubts"],
        "sees": [str(p) for p in task.sees],
        "sees_what_no_player_knows": [p.name for p in task.sees if not p.honest],
        "critic_sees": [str(p) for p in task.critic_sees],
        "route": _route(task),
        "vary_s": float(varied),
        "test_seed": seed,
        "kit_version": _native.KIT_VERSION,
        "sim_version": _native.SIM_VERSION,
        "medals_s": [round(m, 3) for m in track["medals_s"] or []],
        **{k: made.pop(k, "not said") for k in ("method", "steps", "seeds", "learned_from")},
        **made,
    }
    return Table(results, about, task.described(track["fingerprint"]), ghost)
