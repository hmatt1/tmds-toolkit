"""Ghost packs: thousands of tries of a training in one file, which the app shows together. `RaceVectorEnv.record` writes one while the cars drive,
`Pack` reads one. The format: docs/formats/ghost-pack.md."""

from __future__ import annotations

import datetime
import os
import time

import numpy as np

from . import _native

#: The most that the format holds.
MOST_TRIES, MOST_MB = _native.PACK_TRIES, _native.PACK_BYTES / 2**20


def write_whole(path: str | os.PathLike, data: bytes) -> bool:
    """Writes a file so that nobody ever sees half of it: under another name first, then renamed. False: another program holds the old one, which stays."""
    path = os.fspath(path)
    new = f"{path}.new"
    with open(new, "wb") as f:
        f.write(data)
    for _ in range(10):
        try:
            os.replace(new, path)
            return True
        except PermissionError:
            # On Windows a program that reads the old one may keep it from being replaced.
            time.sleep(0.05)
    os.remove(new)
    return False


class Recorder:
    """What `RaceVectorEnv.record` gives: it keeps tries as they end. `save` writes the file; closing the environment does, too."""

    def __init__(self, cars, path, *, tries, mb, name, driver, go_on, decisions):
        if not _native.PACK_FEWEST <= tries <= MOST_TRIES:
            raise ValueError(f"a pack holds from {_native.PACK_FEWEST} to {MOST_TRIES} tries, not {tries}")
        if not 0 < mb <= MOST_MB:
            raise ValueError(f"a pack has at most {MOST_MB:g} MB, not {mb:g}")
        if name is not None and not _native.is_name_of_training(name):
            raise ValueError("the name of a training has 1 to 40 characters, and no / or \\")
        self.path = os.fspath(path)
        old = None
        if os.path.exists(self.path):
            if not go_on:
                raise FileExistsError(f"{self.path} is there already; go_on=True adds to it")
            with open(self.path, "rb") as f:
                old = f.read()
        today = (datetime.datetime.now(datetime.UTC).date() - datetime.date(1970, 1, 1)).days
        self._keeper = _native.NativeKeeper(
            cars,
            most=tries,
            most_bytes=int(mb * 2**20),
            # Which training it is: a number that says nothing about the computer or the person.
            number=int.from_bytes(os.urandom(8), "little"),
            name=name,
            driver=driver,
            date_utc=today,
            file=old,
        )
        self._cars = cars
        #: Decisions of the whole training, those before a stop included.
        self.decisions = decisions
        self._is_new = False

    @property
    def kept(self) -> int:
        """Tries that are in the pack."""
        return self._keeper.count()[0]

    @property
    def ended(self) -> int:
        """All tries that have ended, kept or not."""
        return self._keeper.count()[1]

    def _step(self, core, over, is_current: bool) -> None:
        """After a decision of all cars. `over`: whose try has ended in it."""
        self.decisions += core.n
        cars = np.flatnonzero(over)
        if len(cars):
            self._cars.keep(
                self._keeper,
                cars.tolist(),
                [is_current] * len(cars),
                self.decisions,
                core.told_earned[cars].sum(1).tolist(),
                core.told["to_finish_m"][cars].tolist(),
                core.end[cars].tolist(),
            )
            self._is_new = True

    def save(self) -> bool:
        """Writes the pack as it is now. False if there is nothing new, or if another program holds the file: then the next time does it."""
        if not self._is_new:
            return False
        done = write_whole(self.path, self._keeper.file())
        self._is_new = not done
        return done

    def __str__(self):
        return f"{self.kept:,} of {self.ended:,} tries"


class Pack:
    """A ghost pack, read from a file. `rows` has a number for each try by name:

    number          of the try in the training, from 1; some are missing, as not every try is kept
    decisions       how far the training was when it ended
    finish_time_s   NaN if it has not finished
    to_finish_m     metres that were left
    points          what it has earned
    end             why it ended (`ENDS`); from 100 on an end of one's own
    respawns        how often it went back to a checkpoint
    updates         how long it was, in steps of the game, 59.83 a second
    """

    def __init__(self, path: str | os.PathLike):
        with open(path, "rb") as f:
            self._native = _native.NativePack(f.read())
        #: The track's name if it is one of the game's, its fingerprint, the training's number and name, and who drove.
        self.track, self.fingerprint, self.training, self.name, self.driver = self._native.about()
        self.rows: dict[str, np.ndarray] = self._native.rows()

    def __len__(self):
        return len(self.rows["number"])

    def _where(self, rom):
        return self.track or "made-up", os.fspath(rom) if rom else os.environ.get("TMDS_ROM")

    def ghost(self, i: int, *, rom: str | os.PathLike | None = None) -> bytes:
        """The i-th try as a `.ghost` file. It is driven again for that, and has to come out the same."""
        return bytes(self._native.ghost(range(len(self))[i], *self._where(rom)))

    def check(self, *, rom: str | os.PathLike | None = None) -> int:
        """How many tries come out the same when they are driven again: all of them, unless the file was changed."""
        return self._native.check(*self._where(rom))
