"""The parts that an environment is put together from: `sees`, `pays`, `ends`, `starts` and `Tracks`. Ours are listed in
crates/tmds-py/src/kit.rs, and only there; `help(sees.lidar)` or `print(sees)` tells them. What they mean: docs/studio/training.md."""

from __future__ import annotations

import dataclasses
import difflib
import hashlib
import importlib
import os
import pickle
import re
from collections.abc import Callable

import numpy as np

from . import _native

#: How many of a sense's last moments can be stacked.
MOST_STACKED = 64


def meant(name: str, names) -> str:
    """A hint for a name that does not exist."""
    near = difflib.get_close_matches(str(name), list(names), 1, 0.5)
    return f'; did you mean "{near[0]}"?' if near else f"; there are {', '.join(names)}"


def number(value, what: str):
    """A plain number of Python's, also from one of numpy's."""
    if isinstance(value, (np.generic, np.ndarray)) and np.ndim(value) == 0:
        value = value.item()
    if not isinstance(value, (int, float)):
        raise ValueError(f"{what} is a number, not {value!r}")
    return value


def whole(value, what: str) -> int:
    value = number(value, what)
    if value != int(value):
        raise ValueError(f"{what} is a whole number, not {value!r}")
    return int(value)


def _find(module: str, name: str, settings: dict, last: int) -> Part:
    """An own part in another process: by the name it has in its file, as Python does with functions."""
    part = importlib.import_module(module)
    for step in name.split("."):
        part = getattr(part, step)
    return dataclasses.replace(part, settings=settings, last=last)


@dataclasses.dataclass(frozen=True)
class Part:
    """A part with its settings. Called, it gives the same part set otherwise: `sees.lidar(rays=32)`. The first setting needs no name:
    `pays.finish(10)`."""

    group: str
    name: str
    what: str = ""
    settings: dict = dataclasses.field(default_factory=dict)
    #: Of a sense: what of it no player could know from the screen, "" if there is nothing. None: its author has not said.
    hidden: str | None = ""
    #: How many of its last moments are seen, the newest first.
    last: int = 1
    # Only of a user's own part.
    function: Callable | None = None
    shape: tuple = ()
    low: float = -float("inf")
    high: float = float("inf")
    cut: bool = False
    #: The function is a factory: called without anything, it gives the function, which may remember something. Every environment gets its own.
    remembers: bool = False

    def fresh(self) -> Callable:
        """The function for one environment."""
        function = self.function() if self.remembers else self.function
        if not callable(function):
            raise TypeError(
                f"{self.group}.{self.name}: with remembers=True the function has to give another one, which gets the cars; it gave {function!r}"
            )
        return function

    def __reduce__(self):
        if self.function is None:
            return super().__reduce__()
        module, name = self.function.__module__, self.function.__qualname__
        try:
            # The decorator has put the part in the place of the function, so it is found by the function's name.
            if _find(module, name, self.settings, self.last) == self:
                return _find, (module, name, self.settings, self.last)
        except (AttributeError, ImportError, TypeError):
            pass
        raise pickle.PicklingError(
            f"{self.group}.{name} cannot go to another process: put @{self.group}.part above a function at the top of a file, not within another function"
        )

    def __call__(self, *first, **settings) -> Part:
        if len(first) > 1 or (first and not self.settings):
            raise TypeError(
                f"{self.group}.{self.name}: settings are given by name: {', '.join(self.settings) or 'it has none'}"
            )
        if first:
            settings = {next(iter(self.settings)): first[0], **settings}
        last = self.last
        # `pressed` has a setting of its own for it.
        if self.group == "sees" and "last" not in self.settings:
            last = number(settings.pop("last", last), f"sees.{self.name}: last")
            if last != int(last) or not 1 <= last <= MOST_STACKED:
                raise ValueError(
                    f"sees.{self.name}: last is a whole number of decisions from 1 to {MOST_STACKED}, not {last!r}"
                )
        for name, value in settings.items():
            if name not in self.settings:
                raise ValueError(f'{self.group}.{self.name} has no setting "{name}"{meant(name, self.settings)}')
            settings[name] = number(value, f"{self.group}.{self.name}: {name}")
        return dataclasses.replace(self, settings={**self.settings, **settings}, last=int(last))

    def __str__(self):
        said = [f"{k}={v:g}" for k, v in self.settings.items()] + ([f"last={self.last}"] if self.last > 1 else [])
        return f"{self.name}({', '.join(said)})"

    @property
    def native(self) -> tuple[str, list[float]]:
        return self.name, [float(v) for v in self.settings.values()]


class Group:
    """All parts of a kind, by their names."""

    def __init__(self, group: str, one: str):
        self._group, self._one = group, one
        self._parts = {}
        for kind, name, what, hidden, settings in _native.catalogue():
            if kind == group:
                part = Part(group, name, what, {s[0]: s[1] for s in settings}, hidden)
                object.__setattr__(
                    part, "__doc__", "\n".join([what, "", *(f"{n} = {v:g}: {w}" for n, v, w in settings)])
                )
                self._parts[name] = part

    def __getattr__(self, name: str) -> Part:
        if name.startswith("_"):
            raise AttributeError(name)
        if name not in self._parts:
            raise AttributeError(f'there is no {self._one} "{name}"{meant(name, self._parts)}')
        return self._parts[name]

    def __dir__(self):
        return [*self._parts, "part"]

    def __iter__(self):
        return iter(self._parts.values())

    def __str__(self):
        lines = []
        for p in self:
            lines.append(f"{p.name}: {p.what}" + (f". No player could know: {p.hidden}" if p.hidden else ""))
            lines += [f"    {line}" for line in p.__doc__.splitlines()[2:]]
        return "\n".join(lines)

    def read(self, given) -> list[Part]:
        """What a user has written: parts, their names, or names with settings as `print` shows them: "lidar(rays=32, far_m=80)"."""
        if isinstance(given, (str, Part)) or not hasattr(given, "__iter__"):
            given = [given]
        out = []
        for p in given:
            if isinstance(p, str):
                p = self._said(p)
            if not isinstance(p, Part):
                raise TypeError(
                    f"{self._group} takes parts such as {self._group}.{next(iter(self._parts))}(), not {p!r}; for a function of your own put @{self._group}.part above it"
                )
            if p.group != self._group:
                raise ValueError(f'"{p.name}" belongs to {p.group}, not to {self._group}')
            if any(p.name == q.name for q in out):
                raise ValueError(f'{self._group}: "{p.name}" is there twice')
            out.append(p)
        return out

    def _said(self, text: str) -> Part:
        """A part from a text."""
        said = re.fullmatch(r"\s*([^\s()]+)\s*(?:\((.*)\))?\s*", text)
        name, settings = said.groups() if said else (text, None)
        if name not in self._parts:
            raise ValueError(f'there is no {self._one} "{name}"{meant(name, self._parts)}')
        first, named = [], {}
        for one in filter(None, (s.strip() for s in (settings or "").split(","))):
            key, equals, value = (s.strip() for s in one.rpartition("="))
            try:
                value = float(value)
            except ValueError:
                raise ValueError(f'"{text}": {value!r} is no number') from None
            if equals:
                named[key] = value
            elif named or first:
                raise ValueError(f'"{text}": only the first setting can do without its name')
            else:
                first.append(value)
        return self._parts[name](*first, **named) if first or named else self._parts[name]

    def _own(self, function, **about) -> Part:
        name = function.__name__
        if name in self._parts:
            raise ValueError(f'{self._group} has a "{name}" already: call the function otherwise')
        return Part(self._group, name, (function.__doc__ or "").strip(), function=function, **about)


class Sees(Group):
    def __init__(self):
        super().__init__("sees", "sense")

    def part(self, *, shape=(1,), low=-float("inf"), high=float("inf"), honest: bool | None = None, remembers=False):
        """Makes a sense of a function: it gets all cars at once (`Batch`) and gives an array (cars, *shape).

        `honest`: whether a player could know it from the screen. Unless you say it, the table of the test says "not said".
        `remembers`: the function is a factory without parameters that gives the function. Needed if it keeps something from step to step:
        every environment, that of the test too, then has a memory of its own."""
        shape = (shape,) if isinstance(shape, int) else tuple(shape)
        hidden = {None: None, True: "", False: "all of it"}[honest]
        return lambda f: self._own(f, shape=shape, low=low, high=high, hidden=hidden, remembers=remembers)


class Pays(Group):
    def __init__(self):
        super().__init__("pays", "reward")

    def part(self, function=None, *, weight: float = 1.0, remembers=False):
        """Makes a reward of a function: it gets all cars at once (`Batch`) and gives a number for each. `remembers`: as in `sees.part`."""
        settings = {"weight": number(weight, "weight")}
        make = lambda f: self._own(f, settings=settings, remembers=remembers)  # noqa: E731
        return make if function is None else make(function)


class Ends(Group):
    def __init__(self):
        super().__init__("ends", "end")

    def part(self, function=None, *, cut: bool = False, remembers=False):
        """Makes an end of a function: it gets all cars at once (`Batch`) and gives a yes or no for each. `cut`: the task has not ended, the
        car could have gone on, as when time is up. `remembers`: as in `sees.part`."""
        make = lambda f: self._own(f, cut=cut, remembers=remembers)  # noqa: E731
        return make if function is None else make(function)


sees, pays, ends = Sees(), Pays(), Ends()


@dataclasses.dataclass(frozen=True)
class Start:
    """How a try begins."""

    kind: str
    vary_s: float = 0.0
    at_s: float = 0.0
    #: Of a run: the name of its file without the way there, and its checksum. The file is read once, when this is made.
    run: str | None = None
    sha256: str | None = None
    data: bytes | None = dataclasses.field(default=None, compare=False, repr=False)

    def __str__(self):
        if self.kind == "run":
            return f"run({self.run}, at_s={self.at_s:g}, vary_s={self.vary_s:g})"
        return f"countdown(vary_s={self.vary_s:g})"


class starts:  # noqa: N801  (read like `sees` and the others)
    """How a try can begin. What it was is kept with it: `infos["began"]`."""

    @staticmethod
    def countdown(vary_s: float = 0.7) -> Start:
        """At the start, after the countdown; then up to `vary_s` seconds are driven at random, so that tries
        differ. What is pressed then does not depend on what the agent can do. Two cars may still begin alike now and then."""
        return Start("countdown", float(number(vary_s, "vary_s")))

    @staticmethod
    def run(run: str | os.PathLike | bytes, at_s: float, vary_s: float = 0.0) -> Start:
        """At a moment of a run that has its buttons: a `.ghost` made with this toolkit or by an agent. The last `vary_s` seconds before that
        moment are driven each time, with some of the buttons changed. The tries can become ghosts: the run's buttons belong to them."""
        if isinstance(run, bytes):
            data, name = run, None
        else:
            name = os.path.basename(os.fspath(run))
            with open(run, "rb") as f:
                data = f.read()
        sha = hashlib.sha256(data).hexdigest()
        return Start(
            "run",
            float(number(vary_s, "vary_s")),
            float(number(at_s, "at_s")),
            name or f"run-{sha[:8]}.ghost",
            sha,
            data,
        )

    @staticmethod
    def anywhere() -> Start:
        raise NotImplementedError(
            "putting cars anywhere on the road comes with milestone A7 (docs/studio/training-plan.md); until then starts.run begins within a run"
        )


@dataclasses.dataclass(frozen=True)
class Tracks:
    """Where the cars drive: one track for now, as in the app, "Stadium B1", or as on the command line, "sta/easy/0"; "made-up" needs no game.

    `test`: this share of all tracks is kept back for tests, by a rule that looks at each track alone. Such a track is refused here."""

    name: str
    test: float = 0.0

    def __post_init__(self):
        if not isinstance(self.name, str):
            names = list(self.name)
            if len(names) != 1 or not isinstance(names[0], str):
                raise ValueError(_SEVERAL)
            object.__setattr__(self, "name", names[0])
        if "*" in self.name or "," in self.name:
            raise ValueError(_SEVERAL)
        if not 0 <= number(self.test, "test") < 1:
            raise ValueError(f"test is a share from 0 to below 1, not {self.test}")
        object.__setattr__(self, "name", _native.track_name(self.name))
        object.__setattr__(self, "test", float(number(self.test, "test")))


_SEVERAL = 'several tracks at once come with milestone A7 (docs/studio/training-plan.md); for now name one, such as "Stadium B1"'
