"""The Gymnasium environments. What everything means: docs/studio/training.md."""

from __future__ import annotations

import collections
import datetime
import itertools
import operator
import os
import warnings
from collections.abc import Callable

import gymnasium as gym
import numpy as np
from gymnasium.vector import AutoresetMode
from gymnasium.vector.utils import batch_space

from . import _native
from .arrays import Numpy
from .core import ENDS, OWN_ENDS, TOLD, Batch, Core, Layout
from .pack import Recorder
from .parts import Part, Start, Tracks
from .task import BEGINNER, Task, button_names, outside, read

#: What the numbers in `infos["began"]` mean.
BEGAN = ("countdown", "run", "placed")


def _on_the_card(**task):
    from .cuda import CudaCars

    return CudaCars(**task)


#: What drives the cars, by the name for `backend=`. Another one has the methods of `_native.NativeCars`, and `arrays`, the kind of arrays
#: that go in and come out, if they are not numpy's.
BACKENDS: dict[str, Callable] = {"cpu": _native.NativeCars, "cuda": _on_the_card}


class Moments:
    """Some cars as they were, with everything that belongs to their tries: the exact state, what they have earned, their clocks, their chance,
    how they began, and the buttons that led there. From `RaceVectorEnv.moments`; `moments[rows]` are some of them."""

    def __init__(self, task, native, tables, rows=None):
        # `rows`: which of them these are; None: all.
        self._task, self._native, self._tables, self._rows = task, native, tables, rows

    def __len__(self):
        return len(self._tables[0]) if self._rows is None else len(self._rows)

    def __getitem__(self, rows) -> Moments:
        mine = np.arange(len(self)) if self._rows is None else self._rows
        return Moments(self._task, self._native, self._tables, np.atleast_1d(mine[rows]))


class RaceVectorEnv(gym.vector.VectorEnv):
    """`num_envs` cars, each alone on the track. `make(...)` and `gym.make_vec("tmds/Beginner-v1", ...)` give one.

    preset          a ready-made environment by its name (`PRESETS`), or a `.toml` file. All that follows changes it
    tracks          "Stadium B1", "sta/easy/0", "made-up", or `Tracks(...)`
    sees            what an agent sees, a list of `sees.…`
    critic_sees     what a critic sees instead of the agent's senses, in `infos["critic"]`: only needed while learning. Without it, the same
    pays            what it is paid for, a list of `pays.…`
    ends            when a try ends, a list of `ends.…`. Besides, it ends at the finish, always
    starts          `starts.countdown(vary_s)` or `starts.run(file, at_s, vary_s)`
    actions         what each action holds, a list of `Buttons`
    decision_steps  steps of the game that a decision lasts, 59.83 a second
    look_ahead_s    how far an agent should look ahead, in seconds. `envs.gamma` is the discount for a decision that follows from it
    distances       which version of how far it is to the finish, for results that stay comparable; without it the newest (`DISTANCES`)
    flat            True: what is seen is one vector of 32-bit floats, not a dictionary of parts. `envs.layout` says what is where. For senses that
                    are numbers, as all are today
    seed            for the first `reset`, if that gets none
    own             for a file that uses functions of your own: a list of them

    These say how it runs, and never change a result:

    rom             your ROM, if not named by TMDS_ROM
    autoreset_mode  Gymnasium's; "SameStep" is what CleanRL's loop expects
    copy            False: what is seen is the environment's own memory, which the next step overwrites
    threads         0 for as many as the computer has. They do not survive a fork: with several processes, make the environment inside the
                    process that uses it
    backend         "cpu", or "cuda": all of it on an NVIDIA graphics card. Then everything that goes in or comes out, also in one's own
                    functions, is a torch tensor there; actions that do not exist are an error a few steps later; and `infos` has all its
                    entries in every step

    `infos` has in every step `paid`, what each term of the reward gave, and `took_s`, how long the decision was. For the cars whose try ends
    (`infos["_end"]`): `end` (`envs.end_name`), `to_finish_m`, `finish_time_s`, `try_s`, `began` (`BEGAN`), `earned`, the sums of each term, and
    `final_obs`, in every mode.
    """

    metadata = {"render_modes": [], "autoreset_mode": AutoresetMode.NEXT_STEP}

    # So that closing works also when making it has failed.
    _cars = core = _recorder = None

    def __init__(
        self,
        num_envs: int = 256,
        preset: str | os.PathLike | Task = BEGINNER,
        *,
        tracks: str | Tracks | None = None,
        sees: list[Part | str] | None = None,
        critic_sees: list[Part | str] | None = None,
        pays: list[Part | str] | None = None,
        ends: list[Part | str] | None = None,
        starts: Start | None = None,
        actions=None,
        decision_steps: int | None = None,
        look_ahead_s: float | None = None,
        distances: int | None = None,
        flat: bool | None = None,
        seed: int | None = None,
        own: list[Part] = (),
        rom: str | os.PathLike | None = None,
        autoreset_mode: AutoresetMode | str = AutoresetMode.NEXT_STEP,
        copy: bool = True,
        threads: int = 0,
        backend: str = "cpu",
        render_mode: None = None,
        _keep_s: float = 0.0,
    ):
        if backend not in BACKENDS:
            raise ValueError(f"there is no backend {backend!r}, only {', '.join(BACKENDS)}")
        changes = {
            "tracks": tracks,
            "sees": sees,
            "critic_sees": critic_sees,
            "pays": pays,
            "ends": ends,
            "starts": starts,
            "actions": actions,
            "decision_steps": decision_steps,
            "look_ahead_s": look_ahead_s,
            "distances": distances,
            "flat": flat,
            "seed": seed,
        }
        task, fingerprint = read(preset, own, [name for name, value in changes.items() if value is not None])
        self.task = task = task.but(**changes)
        self.num_envs, self.render_mode = num_envs, render_mode
        self.mode = AutoresetMode(autoreset_mode)
        self.metadata = {**self.metadata, "autoreset_mode": self.mode}
        self._run = {"rom": rom, "threads": threads, "backend": backend}
        self._cars = BACKENDS[backend](**task.native(rom, _keep_s), cars=num_envs, threads=threads)
        #: What is known of the track: its name, fingerprint, laps, metres, the medals' times, and what is doubtful about its distances.
        self.track = _native.track_report(task.tracks.name, task.rom(rom), task.distances)
        self._check_track(fingerprint if tracks is None else None)
        self._xp = getattr(self._cars, "arrays", Numpy)
        self._copy, self._flat = copy, task.flat
        #: The decision itself, in fixed memory.
        self.core = Core(self._cars, self._xp, num_envs, self.mode, task)
        #: Of what is seen, and of what the critic sees: which numbers are what.
        self.layout, self.critic_layout = self.core.view.layout, self.core.more.layout
        self.decision_s = task.decision_steps / _native.UPDATES_PER_S
        self.gamma = 1.0 - self.decision_s / task.look_ahead_s
        self.actions = task.actions
        self.single_observation_space = _space(self.layout, task.flat)
        self.single_action_space = gym.spaces.Discrete(len(self.actions))
        self.observation_space = batch_space(self.single_observation_space, num_envs)
        self.action_space = batch_space(self.single_action_space, num_envs)
        self._begun = False

    def _check_track(self, fingerprint):
        track, share = self.track, self.task.tracks.test
        if fingerprint and fingerprint != track["fingerprint"]:
            raise ValueError(
                f"the file was made for another {track['name']}: its fingerprint is {fingerprint}, here it is {track['fingerprint']}. "
                "Name the track with tracks= to drive on it all the same"
            )
        if share and _native.is_kept_back(track["name"], self.task.rom(self._run["rom"]), share):
            raise ValueError(
                f"{track['name']} is one of the {share:.0%} of tracks that are kept back for tests: train on another one, or leave out test="
            )
        doubts = [f'{track["name"]}: {d}: "closer" and "to_finish" may lead astray' for d in track["doubts"]]
        for text in doubts + self.task.advice():
            warnings.warn(text, stacklevel=outside())

    # ---- Gymnasium ----

    def reset(self, *, seed: int | None = None, options: dict | None = None):
        if seed is None and not self._begun:
            seed = self.task.seed
        super().reset(seed=seed)
        mask = (options or {}).get("reset_mask")
        if mask is not None:
            mask = self._xp.given(mask)
            if not self._xp.is_mask(mask) or tuple(mask.shape) != (self.num_envs,):
                raise ValueError(
                    f"reset_mask must be {self.num_envs} booleans, one for each car, not {mask.dtype} of shape {tuple(mask.shape)}"
                )
        self._follow()
        if mask is None and hasattr(self._cars, "forgive"):
            self._cars.forgive()
        if seed is not None or not self._begun:
            # Without a seed it is another one each time.
            self._cars.seed(seed if seed is not None else int(self.np_random.integers(2**63)))
        if mask is None or not self._begun:
            mask = self._xp.zeros(self.num_envs, "b") == 0
        self.core.begin(self._xp.copy(mask))
        self._begun = True
        infos = {} if not self.critic_layout else {"critic": self._shown(self.core.critic, self.critic_layout)}
        return self._shown(self.core.seen, self.layout, self._copy), infos

    def step(self, actions):
        core, xp = self.core, self._xp
        if not self._begun:
            raise gym.error.ResetNeeded("call reset before step")
        if self.mode is AutoresetMode.DISABLED and bool(core.over.any()):
            over = ", ".join(str(i) for i, ended in enumerate(core.over.tolist()) if ended)[:60]
            raise gym.error.ResetNeeded(f"the try has ended (car {over}): reset before the next step")
        self.check()
        actions = xp.given(actions)
        if tuple(actions.shape) != (self.num_envs,):
            raise ValueError(f"an action is needed for each of {self.num_envs} cars, not {tuple(actions.shape)}")
        core.actions[...] = actions
        some = core.decide()
        if self._recorder is not None:
            self._recorder._step(core, core.terminated | core.truncated, self.mode is not AutoresetMode.SAME_STEP)
        # New ones in every step, so what was handed out stays as it is.
        terminated, truncated = xp.copy(core.terminated), xp.copy(core.truncated)
        infos = {"paid": self._terms(core.paid), "took_s": xp.copy(core.took_s)}
        if self.critic_layout:
            infos["critic"] = self._shown(core.critic, self.critic_layout)
        if some:
            over = terminated | truncated
            tries = {"end": xp.where(over, core.end, 0)}
            for name in TOLD:
                tries[name] = xp.where(over, core.told[name], np.nan if name == "finish_time_s" else 0)
            tries["earned"] = self._terms(xp.where(over[:, None], core.told_earned, 0.0))
            if self.mode is AutoresetMode.SAME_STEP:
                infos["final_info"] = {k: v for name in tries for k, v in [(name, tries[name]), (f"_{name}", over)]}
            tries["final_obs"] = self._shown(core.final_obs, self.layout)
            if self.critic_layout:
                tries["final_critic"] = self._shown(core.final_critic, self.critic_layout)
            if "final_info" in infos:
                infos["_final_info"] = xp.copy(over)
            for name, value in tries.items():
                infos[name], infos[f"_{name}"] = value, xp.copy(over)
        return self._shown(core.seen, self.layout, self._copy), xp.copy(core.reward), terminated, truncated, infos

    def close_extras(self, **kwargs):
        if self._recorder is not None:
            self._recorder.save()
            self._recorder = None
        if hasattr(self._cars, "close"):
            self._cars.close()
        self._cars = self.core = None

    # ---- ours ----

    def check(self) -> None:
        """What the processor has to look at between decisions; `step` does it. Only with a recorded graph of `core.decide()` it is yours to do."""
        if hasattr(self._cars, "check"):
            self._cars.check()

    def _follow(self) -> None:
        """What is needed before anything is read from the cars, also after a forbidden action."""
        if hasattr(self._cars, "follow"):
            self._cars.follow()

    def end_name(self, code: int) -> str:
        """What a number in `infos["end"]` means: one of `ENDS`, or the name of your own function."""
        code = int(code)
        return self.core.own_ends[code - OWN_ENDS][0].name if code >= OWN_ENDS else ENDS[code]

    def interface(self) -> dict:
        """What an agent has to fit to, as plain values: keep it with the agent's weights, and ask `check_interface` before you use them again."""

        def senses(layout, parts):
            # All settings: `lidar(slope=1)` and `lidar(surface=1)` have the same shape, and mean something else.
            by_name = {p.name: p for p in parts}
            return [
                {
                    "name": s.name,
                    "at": s.at,
                    "shape": list(s.shape),
                    "last": by_name[s.name].last,
                    "settings": {k: float(x) for k, x in by_name[s.name].settings.items()},
                    "own": by_name[s.name].function is not None,
                }
                for s in layout
            ]

        return {
            "format": 1,
            "sees": senses(self.layout, self.task.sees),
            "critic_sees": senses(self.critic_layout, self.task.critic_sees),
            "actions": [button_names(a) for a in self.actions],
            "decision_steps": self.task.decision_steps,
            "distances": self.task.distances,
            "kit_version": _native.KIT_VERSION,
            "sim_version": _native.SIM_VERSION,
        }

    def check_interface(self, kept: dict) -> None:
        """An error if an agent with this `interface()` cannot drive here, a warning if it can but may find other numbers."""
        now = self.interface()
        if not isinstance(kept, dict) or kept.get("format") != now["format"]:
            raise ValueError(
                "this agent was kept by another version of the toolkit, and cannot be compared: it has to be trained again"
            )
        other = [name for name in now if kept.get(name) != now[name]]
        wrong = [n for n in other if n in ("sees", "critic_sees", "actions", "decision_steps")]
        if wrong:
            says = "; ".join(_differs(n, kept.get(n), now[n]) for n in wrong)
            raise ValueError(f"this agent was made for another environment. {says}")
        if other:
            says = "; ".join(f"{n}: {kept.get(n)} there, {now[n]} here" for n in other)
            warnings.warn(
                f"this agent has learned with other versions, and may see other numbers here. {says}", stacklevel=2
            )

    def get(self, name: str):
        """A field of every car, one of `Batch.FIELDS`: a new array."""
        self._follow()
        return self._cars.get(name)

    def save(self, path: str | os.PathLike) -> None:
        """Writes the environment into a `.toml` file; `make(path)` is the same again."""
        self.task.save(path, self.track["fingerprint"])

    def test(self, policy, **about):
        """How good an agent is, the same way for all: see `tmds_py.fair_test`."""
        from .fairtest import fair_test

        return fair_test(self, policy, **about)

    def clone(self, source, to, *, new_chance: bool = False) -> None:
        """Car `source[i]` into car `to[i]`, with everything that belongs to its try, the buttons that led there included. Both then go on
        alike, and so do their next tries, unless `new_chance`."""
        self.put(self.moments(source), to, new_chance=new_chance)

    def moments(self, cars=None) -> Moments:
        """These cars (numbers, or a mask; None: all) as they are now, to go back to with `put`, any number of times. Numbers that are on the
        graphics card are looked at first, which waits for it once."""
        self._follow()
        n = self.num_envs
        rows = self._xp.index(np.arange(n) if cars is None else cars, n)
        tables = [t[rows] for t in self.core.tables]
        return Moments(self._key(), self._cars.moments(rows), tables)

    def put(self, moments: Moments, cars, *, new_chance: bool = False) -> None:
        """Moments into these cars, one for each."""
        if moments._task != self._key():
            raise ValueError(
                "these moments are of another environment: what is seen, paid, and the track have to be the same"
            )
        self._follow()
        to = self._xp.index(cars, self.num_envs)
        if len(to) != len(moments):
            raise ValueError(f"{len(moments)} moments for {len(to)} cars")
        rows = None if moments._rows is None else self._xp.index(moments._rows, 2**62)
        self._cars.put(moments._native, rows, to)
        for table, kept in zip(self.core.tables, moments._tables, strict=True):
            table[to] = kept if rows is None else kept[rows]
        if new_chance:
            self._cars.stir(to)
        self._begun = True

    def seen(self):
        """What the cars see now, as `step` gives it: after `put` and `clone`."""
        return self._shown(self.core.seen, self.layout)

    def ghost(
        self,
        car: int = 0,
        *,
        current: bool = False,
        fastest: bool = False,
        name: str | None = None,
        skin: int | None = None,
    ) -> bytes:
        """The last try of a car that has ended, as a `.ghost` file, marked as a program's. `current`: the one it is in, as far as it is.
        `fastest`: of all it has finished so far, the one with the best time, which is `get("best_time_s")`."""
        car = operator.index(car)
        if not 0 <= car < self.num_envs:
            raise IndexError(f"there are only the cars 0 to {self.num_envs - 1}, not {car}")
        self._follow()
        today = (datetime.datetime.now(datetime.UTC).date() - datetime.date(1970, 1, 1)).days
        which = "fastest" if fastest else "current" if current or bool(self.core.over[car]) else "ended"
        return bytes(self._cars.ghost(car, which=which, name=name, skin=skin, date_utc=today))

    def save_ghost(self, path: str | os.PathLike, car: int = 0, **about) -> None:
        """Writes `ghost()` into a file. The app plays it: drop it there."""
        with open(path, "wb") as f:
            f.write(self.ghost(car, **about))

    def record(
        self,
        path: str | os.PathLike,
        *,
        tries: int = 1000,
        mb: float = 4.0,
        name: str | None = None,
        driver: str | None = None,
        go_on: bool = False,
        decisions: int = 0,
    ) -> Recorder:
        """From now on tries are kept in one file, a ghost pack, which the app shows together: buttons only, about 0.5 kB for a minute of driving.

        tries, mb   at most so many, in at most so many MB. When it is full some go, so that the rest lie evenly over the training; the first, the
                    last and the best ones stay
        name        what you call this training, at most 40 characters. It is in the file, and so is a random number, but nothing of your computer
        driver      who drives, as the app shows it
        go_on       True: if the file is there, it is added to. `decisions`: how many the training had made before

        `step` hands over the tries that end. Call `save()` on what you get now and then; `close` does it as well."""
        if type(self._cars) is not _native.NativeCars:
            raise ValueError('only cars on the processor can be recorded: backend="cpu"')
        if self._recorder is not None:
            self._recorder.save()
        self._recorder = Recorder(
            self._cars, path, tries=tries, mb=mb, name=name, driver=driver, go_on=go_on, decisions=decisions
        )
        return self._recorder

    def _key(self):
        return self.task.but(seed=0), self.track["fingerprint"], self.mode

    def _begin_with(self, chances) -> None:
        """New tries for all cars, whose chances are these: for the test."""
        self._follow()
        self._cars.set_chances(chances)
        self.core.begin(self._xp.zeros(self.num_envs, "b") == 0)
        self._begun = True

    def _shown(self, rows, layout: Layout, copy: bool = True):
        rows = self._xp.copy(rows) if copy else rows
        return rows if self._flat else layout.split(rows)

    def _terms(self, table) -> dict:
        table = self._xp.copy(table)
        return {name: table[:, k] for k, name in enumerate(self.core.terms)}


def _space(layout: Layout, flat: bool) -> gym.Space:
    if flat:
        low, high = (
            np.concatenate([np.full(s.width, getattr(s, k), np.float32) for s in layout]) for k in ("low", "high")
        )
        return gym.spaces.Box(low, high, dtype=np.float32)
    # An OrderedDict, or Gymnasium sorts the names.
    return gym.spaces.Dict(
        collections.OrderedDict((s.name, gym.spaces.Box(s.low, s.high, s.shape, np.float32)) for s in layout)
    )


def _differs(what: str, there, here) -> str:
    """The first sense that is not the same, rather than all of them."""
    if isinstance(there, list) and what.endswith("sees"):
        short = lambda s: s and f"{s['name']} {s['settings'] or ''} {s['shape']}".replace("  ", " ")  # noqa: E731
        for a, b in itertools.zip_longest(there, here):
            if a != b:
                return f"{what}: {short(a)} there, {short(b)} here"
    return f"{what}: {there} there, {here} here"


def _of_one(value):
    """What a batch of one holds, for a single car."""
    if isinstance(value, dict):
        return {k: _of_one(v) for k, v in value.items() if not k.startswith("_")}
    return value[0]


class RaceEnv(gym.Env):
    """One car. The same arguments as `RaceVectorEnv`, but for those about the batch; own functions get a batch of one."""

    metadata = {"render_modes": []}

    one = None

    def __init__(self, preset: str | os.PathLike | Task = BEGINNER, **kwargs):
        if kwargs.get("backend", "cpu") != "cpu":
            raise ValueError("a single car drives on the processor; another backend is for RaceVectorEnv")
        self.one = RaceVectorEnv(1, preset, **{"threads": 1, **kwargs, "autoreset_mode": AutoresetMode.DISABLED})
        self.render_mode = self.one.render_mode
        self.observation_space = self.one.single_observation_space
        self.action_space = self.one.single_action_space

    def reset(self, *, seed: int | None = None, options: dict | None = None):
        super().reset(seed=seed)
        seen, infos = self.one.reset(seed=seed)
        return _of_one(seen), _of_one(infos)

    def step(self, action):
        seen, reward, terminated, truncated, infos = self.one.step(np.array([action]))
        return _of_one(seen), float(reward[0]), bool(terminated[0]), bool(truncated[0]), _of_one(infos)

    def get(self, name: str):
        return self.one.get(name)[0]

    def ghost(self, **about) -> bytes:
        return self.one.ghost(0, **about)

    def save_ghost(self, path: str | os.PathLike, **about) -> None:
        self.one.save_ghost(path, 0, **about)

    def close(self):
        if self.one is not None:
            self.one.close()


def make(what: str | os.PathLike | Task = BEGINNER, *, num_envs: int = 256, **otherwise) -> RaceVectorEnv:
    """An environment: a ready-made one by its name, or a `.toml` file, with whatever you want otherwise. See `RaceVectorEnv`.

    make("tmds/Beginner-v1", tracks="Stadium B1")
    make(sees=[sees.car(), sees.lidar(rays=32)], pays=[pays.closer(), pays.finish(10), pays.crash(-0.5)])
    """
    return RaceVectorEnv(num_envs, what, **otherwise)


__all__ = ["BACKENDS", "BEGAN", "ENDS", "Batch", "Moments", "RaceEnv", "RaceVectorEnv", "make"]
