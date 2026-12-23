"""The Gymnasium environments. What progress, reward and the ends are: docs/studio/training.md 4."""

from __future__ import annotations

import datetime
import os
from collections.abc import Callable, Sequence

import gymnasium as gym
import numpy as np
from gymnasium.vector import AutoresetMode
from gymnasium.vector.utils import batch_space

from . import _native
from .sim import Buttons, rom_path, which

_A, _B, _L, _R = Buttons.ACCELERATE, Buttons.BRAKE, Buttons.LEFT, Buttons.RIGHT
#: What each action holds, unless told otherwise: gas, nothing or brake, each with left, straight or right.
ACTIONS = (_A | _L, _A, _A | _R, _L, Buttons.NONE, _R, _B | _L, _B, _B | _R)

#: What the numbers in `infos["end"]` mean.
END = ("none", "finished", "lost", "time limit", "stuck", "refused")
_FINISHED, _LOST, _REFUSED = 1, 2, 5

#: What drives the cars, by the name for `backend=`. Another one has the methods of `_native.NativeCars`.
BACKENDS: dict[str, Callable] = {"cpu": _native.NativeCars}

_MEDALS = ("bronze", "silver", "gold")


class Batch:
    """All cars after a decision, before any of them begins anew: what `observation=`, `reward=` and `end=` get.

    Every field is an array over the cars, by its name with its unit: `batch.position_m`, `batch.progress_m`, ... (`Batch.FIELDS`). It is only read when it
    is asked for. `reward`, `terminated` and `truncated` are the environment's own, `observation` its table of numbers.
    """

    FIELDS = tuple(_native.FIELDS) + tuple(_native.TASK_FIELDS)

    def __init__(self, cars, observation, reward, terminated, truncated, end):
        self._cars = cars
        self.observation, self.reward = observation, reward
        self.terminated, self.truncated, self.end = terminated, truncated, end

    def __getattr__(self, name):
        if name.startswith("_") or name not in Batch.FIELDS:
            raise AttributeError(f"a batch has no field {name!r}; it has {', '.join(Batch.FIELDS)}")
        value = self._cars.get(name)
        setattr(self, name, value)
        return value


class RaceVectorEnv(gym.vector.VectorEnv):
    """`num_envs` cars, each alone on the track.

    track           "made-up", or a race of the game such as "sta/easy/0"
    rom             your ROM, if not named by TMDS_ROM
    line            the way that progress is measured along: "gold", "silver" or "bronze" for that ghost's, or points in metres, (n, 3).
                    The made-up track has its own
    actions         what each action holds, a list of `Buttons`
    updates         updates of the game in a decision, 59.83 a second
    time_limit_s    None: 2.5 times what the ghost took, and 10 s
    stuck_s         ends an episode after so long without 2 m of new progress
    lost_m          ends an episode so far from the line
    reward_per_m, reward_finish
    random_start    up to so many random decisions before the agent takes over; the seed decides
    autoreset_mode  Gymnasium's; "SameStep" is what CleanRL's loop expects
    observation     instead of the environment's: a function that makes an array (num_envs, ...) of a `Batch`; with `observation_space`, that of one car
    reward          instead of the environment's: a function that makes num_envs numbers of a `Batch`
    end             instead of the environment's: a function that makes (terminated, truncated) of a `Batch`. A car that has finished or cannot go on
                    ends all the same
    copy            False: observations are the environment's own memory, which the next step overwrites
    threads         0 for as many as the computer has
    backend         "cpu"
    """

    metadata = {"render_modes": [], "autoreset_mode": AutoresetMode.NEXT_STEP}

    def __init__(
        self,
        num_envs: int = 1,
        *,
        track: str = "made-up",
        rom: str | os.PathLike | None = None,
        line: str | np.ndarray = "gold",
        actions: Sequence[int] = ACTIONS,
        updates: int = 4,
        time_limit_s: float | None = None,
        stuck_s: float = 5.0,
        lost_m: float = 40.0,
        reward_per_m: float = 0.1,
        reward_finish: float = 10.0,
        random_start: int = 0,
        autoreset_mode: AutoresetMode | str = AutoresetMode.NEXT_STEP,
        observation: Callable[[Batch], np.ndarray] | None = None,
        observation_space: gym.Space | None = None,
        reward: Callable[[Batch], np.ndarray] | None = None,
        end: Callable[[Batch], tuple[np.ndarray, np.ndarray]] | None = None,
        copy: bool = True,
        threads: int = 0,
        backend: str = "cpu",
        render_mode: None = None,
    ):
        if backend not in BACKENDS:
            raise ValueError(f"there is no backend {backend!r}, only {', '.join(BACKENDS)}")
        if (observation is None) != (observation_space is None):
            raise ValueError("observation and observation_space belong together")
        if isinstance(line, str) and line not in _MEDALS:
            raise ValueError(f"the line {line!r} is none of {', '.join(_MEDALS)}; or give points")
        self.num_envs, self.render_mode = num_envs, render_mode
        self.mode = AutoresetMode(autoreset_mode)
        self.metadata = {**self.metadata, "autoreset_mode": self.mode}
        self.actions = tuple(Buttons(a) for a in actions)
        self._cars = BACKENDS[backend](
            track=track,
            rom=None if track == "made-up" else rom_path(rom),
            medal=_MEDALS.index(line) if isinstance(line, str) else 0,
            points=None if isinstance(line, str) else np.asarray(line, dtype=np.float64).tolist(),
            cars=num_envs,
            actions=[int(a) for a in self.actions],
            updates=updates,
            time_limit_s=time_limit_s,
            stuck_s=stuck_s,
            lost_m=lost_m,
            reward_per_m=reward_per_m,
            reward_finish=reward_finish,
            random_start=random_start,
            threads=threads,
        )
        self.time_limit_s = self._cars.time_limit_s
        self._observation, self._reward, self._end, self._copy = observation, reward, end, copy
        own = gym.spaces.Box(-_native.LIMIT, _native.LIMIT, (_native.OBSERVATION,), np.float32)
        self.single_observation_space = observation_space or own
        self.single_action_space = gym.spaces.Discrete(len(self.actions))
        self.observation_space = batch_space(self.single_observation_space, num_envs)
        self.action_space = batch_space(self.single_action_space, num_envs)
        # Allocated once.
        self._seen = np.zeros((num_envs, _native.OBSERVATION), dtype=np.float32)
        self._rewards = np.zeros(num_envs, dtype=np.float32)
        self._ends = np.zeros(num_envs, dtype=np.uint8)
        self._none = np.zeros(num_envs, dtype=bool)
        # Cars whose episode has ended and that have not begun another.
        self._over = np.zeros(num_envs, dtype=bool)
        self._begun = False

    # ---- Gymnasium ----

    def reset(self, *, seed: int | None = None, options: dict | None = None):
        super().reset(seed=seed)
        mask = (options or {}).get("reset_mask")
        if seed is not None or not self._begun:
            # Without a seed it is another one each time.
            self._cars.seed(seed if seed is not None else int(self.np_random.integers(2**63)))
        mask = which(mask if self._begun else None, self.num_envs)
        self._cars.reset(mask, self._seen)
        self._over &= ~mask
        self._begun = True
        return self._observe(self._batch()), {}

    def step(self, actions):
        if not self._begun:
            raise gym.error.ResetNeeded("call reset before step")
        actions = np.ascontiguousarray(actions, dtype=np.int64)
        skip = self._over if self.mode is AutoresetMode.NEXT_STEP else self._none
        self._cars.decide(actions, skip, self._seen, self._rewards, self._ends)
        ends = self._ends.copy()
        batch = self._batch(
            self._rewards.copy(),
            (ends == _FINISHED) | (ends == _LOST),
            ends > _LOST,
            ends,
        )
        rewards, terminated, truncated = batch.reward, batch.terminated, batch.truncated
        if self._reward is not None:
            rewards = np.array(self._reward(batch), dtype=np.float32).reshape(self.num_envs)
            rewards[skip] = 0.0
        if self._end is not None:
            terminated, truncated = (np.array(e, dtype=bool).reshape(self.num_envs) for e in self._end(batch))
            terminated |= ends == _FINISHED
            truncated |= ends == _REFUSED
            terminated[skip], truncated[skip] = False, False
        over = terminated | truncated
        infos = {}
        if over.any():
            infos = self._episodes(batch, over)
        seen = self._observe(batch)
        if self.mode is AutoresetMode.SAME_STEP and over.any():
            # The last observations of those that end; the others' places stay empty, as in Gymnasium.
            final = np.full(self.num_envs, None, dtype=object)
            for i in np.flatnonzero(over):
                final[i] = np.array(seen[i])
            infos["final_obs"], infos["_final_obs"] = final, over.copy()
            infos["final_info"], infos["_final_info"] = self._episodes(batch, over), over.copy()
            self._cars.reset(over, self._seen)
            seen = self._observe(self._batch())
            over = self._none.copy()
        self._over = over
        return seen, rewards, terminated, truncated, infos

    def close_extras(self, **kwargs):
        self._cars = None

    # ---- ours ----

    def get(self, name: str) -> np.ndarray:
        """A field of every car, one of `Batch.FIELDS`."""
        return self._cars.get(name)

    def line(self) -> tuple[np.ndarray, list[tuple[float, int, str]]]:
        """The points of the line in metres, one at every metre, and where the race counts something: metres from the start, lap, and what."""
        return self._cars.line()

    def ghost(self, car: int = 0, *, current: bool = False, name: str | None = None, skin: int | None = None) -> bytes:
        """The last episode of a car that has ended, as a `.ghost` file; `current`: the one it is in, as far as it is."""
        today = (datetime.datetime.now(datetime.timezone.utc).date() - datetime.date(1970, 1, 1)).days
        current = current or bool(self._over[car])
        return bytes(self._cars.ghost(car, current=current, name=name, skin=skin, date_utc=today))

    def save_ghost(self, path: str | os.PathLike, car: int = 0, **about) -> None:
        """Writes `ghost()` into a file. The app plays it: drop it there."""
        with open(path, "wb") as f:
            f.write(self.ghost(car, **about))

    def _batch(self, *results) -> Batch:
        if not results:
            results = (np.zeros(self.num_envs, np.float32), self._none, self._none, np.zeros(self.num_envs, np.uint8))
        return Batch(self._cars, self._seen, *results)

    def _observe(self, batch: Batch) -> np.ndarray:
        if self._observation is not None:
            return np.array(self._observation(batch), dtype=self.single_observation_space.dtype)
        return self._seen.copy() if self._copy else self._seen

    def _episodes(self, batch: Batch, over: np.ndarray) -> dict:
        """What the episodes were that end now; `_name` says for which cars a value counts."""
        infos = {
            "end": np.where(over, batch.end, 0),
            "progress_m": np.where(over, batch.progress_m, 0.0).astype(np.float32),
            "finish_time_s": np.where(over, batch.finish_time_s, np.nan).astype(np.float32),
        }
        return infos | {f"_{name}": over.copy() for name in infos}


class RaceEnv(gym.Env):
    """One car. The same arguments as `RaceVectorEnv`, but for those about the batch; own functions get a batch of one."""

    metadata = {"render_modes": []}

    def __init__(self, **kwargs):
        self._one = RaceVectorEnv(1, **{"threads": 1, **kwargs, "autoreset_mode": AutoresetMode.DISABLED})
        self.render_mode = self._one.render_mode
        self.observation_space = self._one.single_observation_space
        self.action_space = self._one.single_action_space

    def reset(self, *, seed: int | None = None, options: dict | None = None):
        super().reset(seed=seed)
        seen, _ = self._one.reset(seed=seed)
        return np.array(seen[0]), {}

    def step(self, action):
        seen, reward, terminated, truncated, infos = self._one.step(np.array([action]))
        info = {name: value[0] for name, value in infos.items() if not name.startswith("_")}
        return np.array(seen[0]), float(reward[0]), bool(terminated[0]), bool(truncated[0]), info

    def get(self, name: str):
        return self._one.get(name)[0]

    def line(self):
        return self._one.line()

    def ghost(self, **about) -> bytes:
        return self._one.ghost(0, **about)

    def save_ghost(self, path: str | os.PathLike, **about) -> None:
        self._one.save_ghost(path, 0, **about)

    def close(self):
        self._one.close()
