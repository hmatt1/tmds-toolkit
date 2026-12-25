"""One test for every finished agent, whatever made it: `envs.test(policy)`. What the test fixes, and what stays the agent's, is said in
docs/studio/training.md 4."""

from __future__ import annotations

import contextlib
import dataclasses
import inspect
import math
import os
import random
import sys
import warnings

import numpy as np
from gymnasium.vector import AutoresetMode

from . import _native
from .core import ENDS
from .parts import starts
from .task import ACTIONS, button_names, toml, write_toml

#: Goes up when the same agent gets another result. 1 is the first that was published.
TEST_VERSION = 1
#: Seeds of tests begin here, so that no training that counts its seeds from 0 has seen these starts.
FIRST_SEED = 2**40
#: Before the agent takes over, buttons are held at random for up to so long, and at least for a moment.
VARY_S = 0.7

_FINISHED, _REFUSED = ENDS.index("finished"), ENDS.index("refused")
#: Fields that come from the distances over the track.
_ROUTE = {"to_finish_m", "gained_m", "unsettled_m", "to_checkpoint_m"}
#: How a try of the test ended, besides those of `ENDS`.
_BACK = -1
_SAID = ("method", "steps", "seeds", "learned_from")


@dataclasses.dataclass
class Table:
    """What came out, and everything that decides it. `print(table)`, `table.save("test.toml")`, `table.save_ghost("best.ghost")`.
    Two tables can be compared if `test_version`, `track`, `tries`, `test_seed` and `limit_s` are the same."""

    #: One for each way to choose: with chance, and without.
    results: list[dict]
    #: What the agent knew, on which track, with which versions.
    about: dict
    #: The environment that the agent has learned in, as in its file.
    task: dict
    #: The best run of all as a `.ghost` file, or None.
    ghost: bytes | None = None

    def save(self, path: str | os.PathLike) -> None:
        # The environment is the same as in its own file, one level down.
        text = toml({**self.about, "results": self.results}) + "\n[environment]\n" + toml(self.task, "environment.")
        write_toml(path, text)

    def save_ghost(self, path: str | os.PathLike) -> None:
        if self.ghost is None:
            raise ValueError("no try has finished, so there is no best run")
        with open(path, "wb") as f:
            f.write(self.ghost)

    def __str__(self):
        out = []
        for r in self.results:
            line = f"{r['actions']}: {r['finished']} of {r['tries']} tries finished ({100 * r['finished'] / r['tries']:.1f} %)"
            if r["finished"]:
                line += f", half of them within {r['median_s']:.2f} s, the best in {r['best_s']:.2f} s"
            line += f"; {r['out_of_time']} did not within {self.about['limit_s']:g} s"
            line += f"; {r['refused']} came to a place that cannot be simulated" if r["refused"] else ""
            if r["back_at_start"]:
                line += (
                    f"; {r['back_at_start']} went back to the start, where all are alike, and do not count as finished"
                )
            out.append(line)
            if r["finished_later"]:
                out.append(
                    f"    of the finished, {r['finished_later']} would have been ended earlier by their own environment"
                )
            if r["own_ends"]:
                ends = ", ".join(f"{name} {n}" for name, n in r["own_ends"].items())
                out.append(f"    its own environment would have ended tries earlier: {ends}")
        for name, value in self.about.items():
            if value not in ("", []):
                out.append(f"{name}: {', '.join(map(str, value)) if isinstance(value, list) else value}")
        return "\n".join(out)


def _here(x) -> np.ndarray:
    return x.cpu().numpy() if hasattr(x, "cpu") else np.asarray(x)


@contextlib.contextmanager
def _same_chance(seed: int):
    """Python's, numpy's and torch's own random numbers from this seed on; afterwards they go on as if nothing had been. A generator that a
    policy has made for itself is its own affair."""
    torch = sys.modules.get("torch")
    kept = random.getstate(), np.random.get_state(), torch and torch.get_rng_state()
    cards = torch and torch.cuda.is_available() and torch.cuda.is_initialized() and torch.cuda.get_rng_state_all()
    random.seed(seed)
    np.random.seed(seed % 2**32)
    if torch:
        torch.manual_seed(seed)
    try:
        yield
    finally:
        random.setstate(kept[0])
        np.random.set_state(kept[1])
        if torch:
            torch.set_rng_state(kept[2])
        if cards:
            torch.cuda.set_rng_state_all(cards)


def _tells(policy) -> bool:
    try:
        return "chance" in inspect.signature(policy).parameters
    except (TypeError, ValueError):
        return False


def _knowledge(task, reads: dict) -> dict:
    """What the agent saw that no player could, and whether and by whom the distances over the track were used."""
    hidden, own, route = [], [], []
    # What our own terms have paid tells the way made good, if `closer` is among them.
    uses = _ROUTE | ({"paid"} if any(p.name == "closer" and not p.function for p in task.pays) else set())
    for who, parts in [("", task.sees), ("the critic: ", task.critic_sees)]:
        for p in parts:
            read = sorted(reads.get(("sees", p.name), ())) if p.function else []
            if p.function:
                says = {None: "not said", "": "nothing, says its author"}.get(p.hidden, f"{p.hidden}, says its author")
                own.append(
                    f"{who}{p.name} reads {', '.join(read) or 'nothing'}; what of it no player could know: {says}"
                )
            elif p.hidden:
                hidden.append(f"{who}{p.name}: {p.hidden}")
            used = uses & set(read)
            if p.name in ("road", "to_finish", "everything") and not p.function:
                route.append(f"seen by {who or 'the agent: '}{p.name}")
            elif p.name == "compass" and not p.function:
                route.append(f"seen by {who or 'the agent: '}compass, for the order of the checkpoints")
            elif used:
                route.append(f"seen by {who or 'the agent: '}{p.name}, which reads {', '.join(sorted(used))}")
    for where, parts, ours in [("reward", task.pays, "closer"), ("ends", task.ends, "stuck")]:
        for p in parts:
            used = uses & set(reads.get((p.group, p.name), ())) if p.function else set()
            if used or (p.name == ours and not p.function):
                route.append(f"in the {where}: {p.name}" + (f", which reads {', '.join(sorted(used))}" if used else ""))
    return {"no_player_could_know": hidden, "own_senses": own, "distances_used": route or ["not at all"]}


def _unusual(task) -> list[str]:
    """What an agent had otherwise than most, and what therefore belongs beside its result."""
    out = []
    if task.starts != starts.countdown(VARY_S):
        out.append(f"in the training tries began with {task.starts}")
    if task.actions != ACTIONS:
        out.append(f"it can press {', '.join(button_names(a) for a in task.actions)}")
    if task.decision_steps != 4:
        out.append(f"it decides every {task.decision_steps} steps of the game, not every 4")
    return out


def fair_test(
    envs,
    policy,
    *,
    tries: int = 256,
    chance: bool | None = None,
    seed: int = 0,
    name: str | None = None,
    about: dict | None = None,
) -> Table:
    """Lets an agent drive `tries` tries from different starts, and nothing is learned from them.

    The same for every agent, whatever its environment says: every try begins at the start of the race, then buttons are held at random for a
    moment, never twice in the same way; and it ends at the finish, or when twice the bronze medal's time is over. An agent that has given up
    earlier in its own environment, for example as `stuck`, may go on. An agent that goes back to the start, with a restart or a respawn
    before the first checkpoint, has ended its try: from there all would be alike. Its senses, its actions and how often it decides stay its own.

    policy      a function from what the cars see, as `envs.step` gives it, to an action for each. If it has a second parameter, `chance`, it is
                told whether to choose with chance (True) or the likeliest action (False), and both are tested
    chance      only this one of the two
    seed        other starts and other chance. Only tables with the same can be compared
    name        the driver's name in the ghost
    about       notes for the table on how the agent came about: {"method": "PPO", "steps": 2_000_000, "seeds": [1],
                "learned_from": "its own tries", ...}. What is not said is there as "not said"
    """
    if tries < 1:
        raise ValueError("tries has to be at least 1")
    notes = dict(about or {})
    task, track = envs.task, envs.track
    limit_s = float(track["test_limit_s"])
    tells = _tells(policy)
    asked = (
        ""
        if chance is None or tells
        else "chance= was given, but the policy has no parameter of that name: it chose as it does"
    )
    if asked:
        warnings.warn(asked, stacklevel=3)
    ways = [None] if not tells else [True, False] if chance is None else [bool(chance)]
    results, best, ghost = [], np.inf, None
    with warnings.catch_warnings():
        # What there is to say was said when `envs` was made.
        warnings.simplefilter("ignore")
        test = type(envs)(
            tries,
            task.but(starts=starts.countdown(VARY_S), critic_sees=[]),
            autoreset_mode=AutoresetMode.DISABLED,
            _keep_s=limit_s + VARY_S + 1,
            **envs._run,
        )
    xp, core = test._xp, test.core
    try:
        test.reset(seed=0)
        chances, different = test._cars.openings(FIRST_SEED + seed * 2**20, tries)
        for way in ways:
            test._begin_with(chances)
            counted, ends = np.zeros(tries, bool), np.zeros(tries, int)
            times, own = np.full(tries, np.nan), np.zeros(tries, int)
            with _same_chance(seed):
                for _ in range(math.ceil(limit_s / test.decision_s) + 1):
                    seen = test.seen()
                    core.actions[...] = xp.given(policy(seen, chance=way) if tells else policy(seen))
                    # Not `step`: the environment's own ends do not count here. They are only noted, and the car drives on.
                    core.decide()
                    test.check()
                    end = _here(core.end).astype(int)
                    own = np.where((own == 0) & ~counted, end, own)
                    # Who goes back to the start has made its beginning like everybody's: 256 such tries are one.
                    back = _here(test._cars.get("back_at_start")) & ~counted
                    ends[back], counted = _BACK, counted | back
                    new = np.isin(end, [_FINISHED, _REFUSED]) & ~counted
                    if new.any():
                        time = _here(core.told["finish_time_s"])
                        # In time by the race's clock, so that it does not matter how long a decision lasts.
                        new &= (end == _REFUSED) | (time <= limit_s)
                        ends[new] = end[new]
                        finished = np.flatnonzero(new & (end == _FINISHED))
                        times[finished] = time[finished]
                        if len(finished) and times[finished].min() < best:
                            first = finished[times[finished].argmin()]
                            best, ghost = float(times[first]), test.ghost(int(first), name=name)
                        counted |= new
                    if counted.all():
                        break
            done = times[np.isfinite(times)]
            others = {
                test.end_name(k): int((own == k).sum()) for k in np.unique(own) if k not in (0, _FINISHED, _REFUSED)
            }
            results.append(
                {
                    "actions": {True: "with chance", False: "the likeliest", None: "as the agent chooses"}[way],
                    "tries": tries,
                    "finished": len(done),
                    "best_s": float(done.min()) if len(done) else math.nan,
                    "median_s": float(np.median(done)) if len(done) else math.nan,
                    "out_of_time": int((ends == 0).sum()),
                    "refused": int((ends == _REFUSED).sum()),
                    "back_at_start": int((ends == _BACK).sum()),
                    "finished_later": int(((ends == _FINISHED) & (own != 0) & (own != _FINISHED)).sum()),
                    "own_ends": others,
                }
            )
        reads = {k: set(v) for k, v in core.reads.items()}
    finally:
        test.close()
    for who, fields in envs.core.reads.items():
        reads.setdefault(who, set()).update(fields)
    table = {
        "test_version": TEST_VERSION,
        "track": track["name"],
        "fingerprint": track["fingerprint"],
        "tries": tries,
        "test_seed": seed,
        "limit_s": round(limit_s, 2),
        "tries_begin": f"at the start of the race, then up to {VARY_S:g} s of buttons at random; {different} of {tries} differently",
        "chance": asked or "python, numpy and torch were seeded with test_seed",
        "backend": envs._run["backend"],
        "unusual": _unusual(task),
        "sees": [str(p) for p in task.sees],
        **_knowledge(task, reads),
        "critic_sees": [str(p) for p in task.critic_sees],
        "distances": task.distances,
        "doubts": track["doubts"],
        "kit_version": _native.KIT_VERSION,
        "sim_version": _native.SIM_VERSION,
        "medals_s": [round(m, 3) for m in track["medals_s"] or []],
    }
    for key in notes:
        if key in table or key == "results":
            raise ValueError(f'about: "{key}" is what the test itself says')
    table |= {key: notes.pop(key, "not said") for key in _SAID} | notes
    return Table(results, table, task.described(track["fingerprint"]), ghost)
