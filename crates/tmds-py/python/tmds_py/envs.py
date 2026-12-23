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
from .arrays import Numpy
from .sim import Buttons, rom_path

_A, _B, _L, _R = Buttons.ACCELERATE, Buttons.BRAKE, Buttons.LEFT, Buttons.RIGHT
#: What each action holds, unless told otherwise: gas, nothing or brake, each with left, straight or right.
ACTIONS = (_A | _L, _A, _A | _R, _L, Buttons.NONE, _R, _B | _L, _B, _B | _R)

#: What the numbers in `infos["end"]` mean.
END = ("none", "finished", "lost", "time limit", "stuck", "refused")
_FINISHED, _LOST, _TIME_LIMIT, _STUCK, _REFUSED = 1, 2, 3, 4, 5


def _on_the_card(**task):
    from .cuda import CudaCars

    return CudaCars(**task)


#: What drives the cars, by the name for `backend=`. Another one has the methods of `_native.NativeCars`, and `arrays`, the kind of arrays
#: that go in and come out, if they are not numpy's.
BACKENDS: dict[str, Callable] = {"cpu": _native.NativeCars, "cuda": _on_the_card}

_MEDALS = ("bronze", "silver", "gold")


class Batch:
    """All cars after a decision, before any of them begins anew: what `observation=`, `reward=` and `end=` get.

    Every field is an array over the cars, a torch tensor on the graphics card with `backend="cuda"`, by its name with its unit: `batch.position_m`, `batch.progress_m`, ... (`Batch.FIELDS`). It is only read when it
    is asked for, and only until the step is over: then the cars drive on, and asking for a field that was not read is an error. What was read stays as it
    was. `reward`, `terminated` and `truncated` are the environment's own, `observation` its table of numbers. `just_begun` says which cars have begun an
    episode since the function was last called, `just_driven` which have driven a decision; a car can be neither.
    """

    FIELDS = tuple(_native.FIELDS) + tuple(_native.TASK_FIELDS)

    def __init__(self, cars, arrays, seen, just_begun, just_driven, reward, terminated, truncated, end):
        self._cars, self._arrays, self._seen = cars, arrays, seen
        self.just_begun, self.just_driven, self.reward = just_begun, just_driven, reward
        self.terminated, self.truncated, self.end = terminated, truncated, end

    def __getattr__(self, name):
        if name != "observation" and name not in Batch.FIELDS:
            raise AttributeError(f"a batch has no field {name!r}; it has observation, {', '.join(Batch.FIELDS)}")
        if self._cars is None:
            raise RuntimeError(
                f"the step of this batch is over, and {name} was not read in it: the cars have driven on"
            )
        value = self._arrays.copy(self._seen) if name == "observation" else self._cars.get(name)
        setattr(self, name, value)
        return value

    def _close(self):
        self._cars = self._seen = None


class RaceVectorEnv(gym.vector.VectorEnv):
    """`num_envs` cars, each alone on the track.

    track           "made-up", or a race of the game such as "sta/easy/0"
    rom             your ROM, if not named by TMDS_ROM
    line            the way that progress is measured along: "gold", "silver" or "bronze" for that ghost's, or points in metres, (n, 3).
                    The made-up track has its own
    actions         what each action holds, a list of `Buttons`. With `Buttons.RESPAWN` an agent that discounts can earn by going back to a
                    checkpoint and driving the same metres again and again (docs/studio/training.md 4)
    updates         updates of the game in a decision, 59.83 a second
    time_limit_s    None: 2.5 times what the ghost took, and 10 s
    stuck_s         ends an episode after so long without 2 m of new progress
    lost_m          ends an episode so far from the line
    reward_per_m, reward_finish
    random_start    up to so many random decisions before the agent takes over; the seed decides
    autoreset_mode  Gymnasium's; "SameStep" is what CleanRL's loop expects
    observation     instead of the environment's: a function that makes an array (num_envs, ...) of a `Batch`; with `observation_space`, that of one car.
                    In "SameStep" it is called twice in a step in which episodes end: for the last observations, and again when those cars have begun
                    anew. The second time `batch.just_begun` is true for them, and only their rows are used. A function that remembers something of
                    each car, such as its last observations, starts afresh for `batch.just_begun` and goes on for `batch.just_driven`: that
                    is right in every mode. With "cuda" every step in "SameStep" has the second call
    reward          instead of the environment's: a function that makes num_envs numbers of a `Batch`
    end             instead of the environment's: a function that makes (terminated, truncated) of a `Batch`. A car that has finished or cannot go on
                    ends all the same
    copy            False: observations are the environment's own memory, which the next step overwrites
    threads         0 for as many as the computer has. They do not survive a fork: with several processes, make the environment inside the
                    process that uses it
    backend         "cpu", or "cuda": all of it on an NVIDIA graphics card. Then everything that goes in or comes out, also in one's own
                    functions, is a torch tensor there; actions that do not exist are an error a few steps later; and `infos` has all its
                    entries in every step, `final_obs` as one tensor (docs/studio/training.md 12)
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
        self._arrays = getattr(self._cars, "arrays", Numpy)
        self._observation, self._reward, self._end, self._copy = observation, reward, end, copy
        own = gym.spaces.Box(-_native.LIMIT, _native.LIMIT, (_native.OBSERVATION,), np.float32)
        self.single_observation_space = observation_space or own
        self.single_action_space = gym.spaces.Discrete(len(self.actions))
        self.observation_space = batch_space(self.single_observation_space, num_envs)
        self.action_space = batch_space(self.single_action_space, num_envs)
        # What `copy=False` hands out again and again.
        self._own = self._arrays.zeros((num_envs, _native.OBSERVATION), "f")
        self._none = self._arrays.zeros(num_envs, "b")
        # Cars whose episode has ended and that have not begun another.
        self._over = self._arrays.zeros(num_envs, "b")
        self._begun = False

    # ---- Gymnasium ----

    def reset(self, *, seed: int | None = None, options: dict | None = None):
        super().reset(seed=seed)
        mask = (options or {}).get("reset_mask")
        if mask is not None:
            mask = self._arrays.given(mask)
            if not self._arrays.is_mask(mask) or tuple(mask.shape) != (self.num_envs,):
                raise ValueError(
                    f"reset_mask must be {self.num_envs} booleans, one for each car, not {mask.dtype} of shape {tuple(mask.shape)}"
                )
        if seed is not None or not self._begun:
            # Without a seed it is another one each time.
            self._cars.seed(seed if seed is not None else int(self.np_random.integers(2**63)))
        if mask is None or not self._begun:
            mask = ~self._none
        seen = self._room()
        self._cars.reset(mask, seen)
        self._over = self._over & ~mask
        self._begun = True
        batch = self._batch(seen, mask)
        seen = self._observe(batch)
        batch._close()
        return seen, {}

    def step(self, actions):
        if not self._begun:
            raise gym.error.ResetNeeded("call reset before step")
        xp = self._arrays
        if self.mode is AutoresetMode.DISABLED and bool(self._over.any()):
            over = ", ".join(str(i) for i, ended in enumerate(self._over.tolist()) if ended)[:60]
            raise gym.error.ResetNeeded(f"the episode has ended (car {over}): reset before the next step")
        actions = xp.actions(actions)
        skip = self._over if self.mode is AutoresetMode.NEXT_STEP else self._none
        # New ones in every step, so what was handed out stays as it is.
        room, ends = self._room(), xp.zeros(self.num_envs, "u")
        self._cars.decide(actions, skip, room, reward := xp.zeros(self.num_envs, "f"), ends)
        # Out of time is not an end of the task: what would have come after it counts (docs/studio/training.md 4).
        batch = self._batch(
            room,
            xp.copy(skip),
            ~skip,
            reward,
            (ends == _FINISHED) | (ends == _LOST) | (ends == _STUCK),
            (ends == _TIME_LIMIT) | (ends == _REFUSED),
            ends,
        )
        rewards, terminated, truncated = batch.reward, batch.terminated, batch.truncated
        if self._reward is not None:
            rewards = xp.where(skip, 0.0, xp.own(self._reward(batch), "f", "reward").reshape(self.num_envs))
        if self._end is not None:
            terminated, truncated = (xp.own(e, "b", "end").reshape(self.num_envs) for e in self._end(batch))
            terminated = (terminated | (ends == _FINISHED)) & ~skip
            truncated = (truncated | (ends == _REFUSED)) & ~skip
        over = terminated | truncated
        infos = {}
        some = xp.some(over)
        if some:
            infos = self._episodes(batch, over)
        seen = self._observe(batch)
        if self.mode is AutoresetMode.SAME_STEP and some:
            infos["final_obs"], infos["_final_obs"] = xp.final(seen, over), xp.copy(over)
            infos["final_info"], infos["_final_info"] = self._episodes(batch, over), xp.copy(over)
            batch._close()
            room = self._room()
            self._cars.reset(over, room)
            batch = self._batch(room, xp.copy(over))
            anew = self._observe(batch)
            seen = anew if self._observation is None else xp.where(over.reshape(xp.rows(anew)), anew, seen)
            over = self._none
        batch._close()
        self._over = over
        return seen, rewards, terminated, truncated, infos

    def close_extras(self, **kwargs):
        self._cars = self._own = self._none = self._over = None

    # ---- ours ----

    def get(self, name: str):
        """A field of every car, one of `Batch.FIELDS`: a new array."""
        return self._cars.get(name)

    def line(self) -> tuple[np.ndarray, list[tuple[float, int, str]]]:
        """The points of the line in metres, one at every metre, and where the race counts something: metres from the start, lap, and what."""
        return self._cars.line()

    def ghost(
        self,
        car: int = 0,
        *,
        current: bool = False,
        fastest: bool = False,
        name: str | None = None,
        skin: int | None = None,
    ) -> bytes:
        """The last episode of a car that has ended, as a `.ghost` file. `current`: the one it is in, as far as it is. `fastest`: of all it has
        finished so far, the one with the best time, which is `get("best_time_s")`."""
        today = (datetime.datetime.now(datetime.timezone.utc).date() - datetime.date(1970, 1, 1)).days
        which = "fastest" if fastest else "current" if current or bool(self._over[car]) else "ended"
        return bytes(self._cars.ghost(car, which=which, name=name, skin=skin, date_utc=today))

    def save_ghost(self, path: str | os.PathLike, car: int = 0, **about) -> None:
        """Writes `ghost()` into a file. The app plays it: drop it there."""
        with open(path, "wb") as f:
            f.write(self.ghost(car, **about))

    def _room(self):
        """For the observations of all cars."""
        return self._arrays.zeros((self.num_envs, _native.OBSERVATION), "f") if self._copy else self._own

    def _batch(self, seen, just_begun, *results) -> Batch:
        if not results:
            # Nobody has driven, earned or ended anything.
            results = [self._arrays.zeros(self.num_envs, kind) for kind in "bfbbu"]
        return Batch(self._cars, self._arrays, seen, just_begun, *results)

    def _observe(self, batch: Batch):
        if self._observation is not None:
            seen = self._arrays.own(self._observation(batch), self.single_observation_space.dtype, "observation")
            if tuple(seen.shape) != self.observation_space.shape:
                raise ValueError(
                    f"observation gave the shape {tuple(seen.shape)}, but by observation_space it is {self.observation_space.shape}"
                )
            return seen
        return batch._seen

    def _episodes(self, batch: Batch, over) -> dict:
        """What the episodes were that end now; `_name` says for which cars a value counts."""
        xp = self._arrays
        infos = {
            "end": xp.where(over, batch.end, 0),
            "progress_m": xp.where(over, batch.progress_m, 0.0),
            "finish_time_s": xp.where(over, batch.finish_time_s, np.nan),
        }
        return infos | {f"_{name}": xp.copy(over) for name in infos}


class RaceEnv(gym.Env):
    """One car. The same arguments as `RaceVectorEnv`, but for those about the batch; own functions get a batch of one."""

    metadata = {"render_modes": []}

    def __init__(self, **kwargs):
        if kwargs.get("backend", "cpu") != "cpu":
            raise ValueError("a single car drives on the processor; another backend is for RaceVectorEnv")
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
