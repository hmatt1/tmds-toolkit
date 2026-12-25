"""Plain cars, without any idea of a task."""

from __future__ import annotations

import enum
import os

import numpy as np

from . import _native


class Buttons(enum.IntFlag):
    """The console's buttons, by what they do. Left and right, and up and down, are never held together.

    `RESPAWN` goes back to the last checkpoint. As an action of an agent it can be farmed: see `actions` of `RaceVectorEnv`.
    """

    NONE = 0
    ACCELERATE = 0x001
    BRAKE = 0x002
    RIGHT = 0x010
    LEFT = 0x020
    UP = 0x040
    DOWN = 0x080
    HORN = 0x100
    RESPAWN = 0x400
    RESTART = 0x800


def rom_path(rom: str | os.PathLike | None) -> str | None:
    """The ROM to read: this one, or the one that TMDS_ROM names."""
    return os.fspath(rom) if rom is not None else os.environ.get("TMDS_ROM") or None


def which(cars, count: int) -> np.ndarray:
    """A yes or no for each car, from None (all), a mask, or numbers."""
    if cars is None:
        return np.ones(count, dtype=bool)
    cars = np.asarray(cars)
    if cars.dtype == bool:
        return np.ascontiguousarray(cars)
    mask = np.zeros(count, dtype=bool)
    mask[cars] = True
    return mask


class Sim:
    """`cars` cars on one track, each alone on it, all at the start before the countdown.

    `track`: "made-up", or one of the game's, such as "sta/easy/0", read from your own ROM.
    `threads`: 0 for as many as the computer has. They never change a result.
    """

    FIELDS = tuple(_native.FIELDS)

    def __init__(self, track: str = "made-up", cars: int = 1, *, rom=None, threads: int = 0, _native_sim=None):
        self.track, self.cars = track, cars
        self._native = _native_sim or _native.NativeSim(track, rom_path(rom), cars, threads)

    def step(self, buttons, updates: int = 1) -> dict[str, np.ndarray]:
        """Drives every car with its buttons (`Buttons`, one for each car or one for all) for so many updates, 59.83 of which are a second.

        Gives what happened meanwhile, one of each for every car: `checkpoints` and `laps` counted, `put_back` (0 no, 1 to the start, 2 to a
        checkpoint), `finish_time_s` (NaN: no finish), `corner_hits` (corners of the car that hit something).
        """
        held = np.broadcast_to(np.asarray(buttons, dtype=np.uint16), (self.cars,))
        return self._native.step(np.ascontiguousarray(held), updates)

    def get(self, name: str) -> np.ndarray:
        """A field of every car, one of `Sim.FIELDS`. The unit is in the name."""
        return self._native.get(name)

    def state(self) -> np.ndarray:
        """Everything that decides what happens next: a row of int32 for each car, in the order of docs/formats/studio-ghost.md 2.7."""
        return self._native.state()

    def set_state(self, words, cars=None) -> None:
        """Puts rows of `state()` into these cars (numbers; None: all). A row that cannot be on this track is refused, and then nothing is changed."""
        cars = np.arange(self.cars) if cars is None else np.atleast_1d(np.asarray(cars))
        words = np.atleast_2d(np.asarray(words, dtype=np.int32))
        self._native.set_state(np.ascontiguousarray(words), np.ascontiguousarray(cars, dtype=np.int64))

    def save(self):
        """All cars as they are, for `restore`. Much quicker than `state()`."""
        return self._native.save()

    def restore(self, saved) -> None:
        self._native.restore(saved)

    def copy(self) -> Sim:
        """Another simulation that goes on from here by itself. The track is shared."""
        return Sim(self.track, self.cars, _native_sim=self._native.copy())

    def reset(self, cars=None) -> None:
        """Back to the start, before the countdown: all cars, those of a mask, or these numbers."""
        self._native.reset(which(cars, self.cars))
