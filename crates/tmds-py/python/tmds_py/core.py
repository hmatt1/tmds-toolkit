"""A decision of all cars in memory that stays where it is: what `RaceVectorEnv.step` does between its checks and its copies. The same code for
numpy and torch; on a graphics card it only starts kernels and may be recorded as a CUDA graph (docs/studio/training.md 12)."""

from __future__ import annotations

import dataclasses

from gymnasium.vector import AutoresetMode

from . import _native
from .task import Task, order

ENDS = tuple(_native.ENDS)
#: From this number on they are the user's own, in the order they were picked: `RaceVectorEnv.end_name`.
OWN_ENDS = _native.OWN_ENDS
#: What is told of a try when it ends.
TOLD = ("to_finish_m", "finish_time_s", "try_s", "began")


@dataclasses.dataclass(frozen=True)
class Slot:
    """A sense among the numbers that an agent sees."""

    name: str
    at: int
    width: int
    #: With the last moments in front, if there are several.
    shape: tuple[int, ...]
    #: What of it no player could know; None: not said.
    hidden: str | None
    low: float
    high: float


class Layout(tuple):
    """The slots of a row in their order. A row is of 32-bit floats and holds senses that are numbers; pictures, when there are any, will not be in it."""

    @property
    def width(self) -> int:
        return sum(s.width for s in self)

    def split(self, rows) -> dict:
        """Rows of numbers, (..., width), as a dictionary of named parts: views, for numpy and torch alike."""
        return {s.name: rows[..., s.at : s.at + s.width].reshape(*rows.shape[:-1], *s.shape) for s in self}


class Batch:
    """All cars after a decision, before any of them begins anew: what a user's own parts get.

    Every field is an array over the cars, a torch tensor on the graphics card with `backend="cuda"`, by its name with its unit:
    `cars.position_m`, `cars.to_finish_m`, ... (`Batch.FIELDS`). It is only read when it is asked for, and only until the step is over: then the
    cars drive on, and asking for a field that was not read is an error. What was read stays as it was, and is yours: changing it changes nothing else. `paid` is what our own terms gave, by
    name; `end` says why a try ended (`ENDS`). `just_begun` says which cars have begun a try since the function was last called, `just_driven`
    which have driven a decision; a car can be neither.
    """

    FIELDS = tuple(_native.FIELDS) + tuple(_native.TASK_FIELDS)

    def __init__(self, cars, xp, just_begun, just_driven, end, paid):
        self._cars, self._xp = cars, xp
        self._live = {"just_begun": just_begun, "just_driven": just_driven, "end": end, "paid": paid}
        self._values = {}
        #: Where it is noted what is read, while a user's own function runs.
        self._reads = None

    def __getattr__(self, name):
        if name.startswith("_") or name not in Batch.FIELDS and name not in self._live:
            raise AttributeError(f"cars have no field {name!r}; they have {', '.join((*Batch.FIELDS, 'paid', 'end'))}")
        if self._reads is not None:
            self._reads.add(name)
        if self._cars is None:
            if name not in self._values:
                raise RuntimeError(f"this step is over, and {name} was not read in it: the cars have driven on")
        elif name in self._live:
            # A copy: the environment itself goes on with these, and `end` changes while the ends are asked.
            live = self._live[name]
            copy = self._xp.copy
            self._values[name] = {k: copy(v) for k, v in live.items()} if isinstance(live, dict) else copy(live)
        elif name not in self._values:
            self._values[name] = self._cars.get(name)
        return self._values[name]

    def close(self):
        self._cars = None


class View:
    """What an agent or a critic sees: ours, a user's own, and the last moments of either, put together into one row for each car."""

    def __init__(self, xp, n: int, parts, native, reads: dict):
        self.xp, self.n, self.reads = xp, n, reads
        ours = {name: (at, tuple(shape)) for name, at, shape in native}
        slots, self.sources, at = [], [], 0
        for p in order(parts):
            begin, shape = ours.get(p.name, (None, p.shape))
            one = 1
            for k in shape:
                one *= k
            limit = (-_native.LIMIT, _native.LIMIT) if p.function is None else (p.low, p.high)
            slots.append(Slot(p.name, at, one * p.last, (p.last, *shape) if p.last > 1 else shape, p.hidden, *limit))
            memory = xp.zeros((n, p.last, one), "f") if p.last > 1 else None
            self.sources.append((p, p.function and p.fresh(), begin, one, memory))
            at += one * p.last
        self.layout = Layout(slots)
        #: Whether what the cars write is what is seen.
        self.is_plain = all(p.function is None and p.last == 1 for p in parts)
        self.raw = xp.zeros((n, sum(w for _, _, begin, w, _ in self.sources if begin is not None)), "f")

    def table(self):
        return self.xp.zeros((self.n, self.layout.width), "f")

    def room(self, out):
        """Where the cars write."""
        return out if self.is_plain else self.raw

    def finish(self, batch: Batch, out, kept=None):
        """Fills `out` from what the cars have written into `room(out)`. With `kept`, a table: only the cars that have just begun change."""
        if self.is_plain:
            return
        xp, begun, driven = self.xp, batch._live["just_begun"], batch._live["just_driven"]
        for slot, (part, function, begin, one, memory) in zip(self.layout, self.sources, strict=True):
            if function is None:
                now = self.raw[:, begin : begin + one]
            else:
                now = xp.own(ask(batch, self.reads, part, function), "f", f"sees.{part.name}")
                if tuple(now.shape) != (self.n, *part.shape) and tuple(now.shape) != (self.n,) * (one == 1):
                    raise ValueError(
                        f"sees.{part.name} gave the shape {tuple(now.shape)}, but it was said to be {(self.n, *part.shape)}"
                    )
                now = now.reshape(self.n, one)
            if memory is not None:
                older = xp.where(driven[:, None, None], xp.copy(memory[:, :-1]), memory[:, 1:])
                memory[:, 1:] = xp.where(begun[:, None, None], now[:, None], older)
                memory[:, 0] = xp.where((begun | driven)[:, None], now, memory[:, 0])
                now = memory.reshape(self.n, -1)
            place = slice(slot.at, slot.at + slot.width)
            out[:, place] = now if kept is None else xp.where(begun[:, None], now, kept[:, place])


def ask(batch: Batch, reads: dict, part, function):
    """What a user's own function says, and note what it reads for that."""
    batch._reads = reads.setdefault((part.group, part.name), set())
    try:
        return function(batch)
    finally:
        batch._reads = None


class Core:
    """The fixed arrays, and `decide()`.

    actions                     to be written before `decide`, int64
    seen, critic                rows for the next decision (`Layout`)
    final_obs, final_critic     rows after the decision, before anybody begins anew
    reward, terminated, truncated, end
    paid, earned                each term by itself (`terms`): of this decision, and of the try so far
    told, told_earned           of the tries that have just ended
    over                        cars that have ended and not begun anew
    reads                       which fields each of the user's own functions has read, by (group, name)
    """

    def __init__(self, cars, xp, n: int, mode: AutoresetMode, task: Task):
        self.cars, self.xp, self.n, self.mode = cars, xp, n, mode
        self.reads = {}
        self.view = View(xp, n, task.sees, cars.parts(False), self.reads)
        self.more = View(xp, n, task.critic_sees, cars.parts(True), self.reads)
        self.actions = xp.zeros(n, "l")
        self.final_obs, self.final_critic = self.view.table(), self.more.table()
        same = mode is AutoresetMode.SAME_STEP
        self.seen = self.view.table() if same else self.final_obs
        self.critic = self.more.table() if same else self.final_critic
        # Fresh ones: what they remember is of these cars alone.
        self.own_pays = [(p, p.fresh()) for p in task.pays if p.function]
        self.own_ends = [(p, p.fresh()) for p in task.ends if p.function]
        ours = [p.name for p in task.pays if not p.function]
        #: The terms of the reward: ours, then one's own.
        self.terms = tuple(ours + [p.name for p, _ in self.own_pays])
        self.paid, self.earned, self.told_earned = (xp.zeros((n, len(self.terms)), "f") for _ in range(3))
        self._ours = len(ours)
        # Where what a car has lost or won too fast is settled, and at which price, when a try ends by a user's own end.
        plain = [p for p in task.pays if p.function is None and p.name == "closer" and not p.settings["shaped"]]
        self._settles = [(ours.index("closer"), p.settings["per_m"]) for p in plain if self.own_ends]
        self._paid = xp.zeros((n, len(ours)), "f") if self.own_pays else self.paid
        self.reward, self.took_s = xp.zeros(n, "f"), xp.zeros(n, "f")
        self.end = xp.zeros(n, "u")
        self.terminated, self.truncated, self.over, self._none = (xp.zeros(n, "b") for _ in range(4))
        self.told = {name: xp.copy(cars.get(name)) for name in TOLD}

    @property
    def tables(self) -> list:
        """All that belongs to a car and is not in it: a row for each."""
        views = [self.view, self.more]
        memories = [m for v in views for *_, m in v.sources if m is not None]
        rows = [v.raw for v in views] + [self.final_obs, self.final_critic]
        if self.mode is AutoresetMode.SAME_STEP:
            rows += [self.seen, self.critic]
        return memories + rows + [self.earned, self.over]

    def _is_one_of(self, codes):
        found = self.end == codes[0]
        for code in codes[1:]:
            found = found | (self.end == code)
        return found

    def _look(self, batch, kept=None):
        self.view.finish(batch, self.seen if kept else self.final_obs, kept and kept[0])
        self.more.finish(batch, self.critic if kept else self.final_critic, kept and kept[1])

    def begin(self, mask):
        """A new try for the cars of `mask`. The rows of the others stay."""
        self.cars.reset(mask, self.view.room(self.seen), self.more.room(self.critic))
        self.earned[...] = self.xp.where(mask[:, None], 0.0, self.earned)
        self.over[...] = self.over & ~mask
        batch = Batch(self.cars, self.xp, mask, self._none, self._none, {})
        self._look(batch, (self.seen, self.critic))
        batch.close()

    def decide(self):
        xp = self.xp
        begun = xp.copy(self.over if self.mode is AutoresetMode.NEXT_STEP else self._none)
        driven = ~begun
        self.cars.decide(
            self.actions, begun, self.view.room(self.final_obs), self.more.room(self.final_critic), self._paid, self.end
        )
        ours = {name: self._paid[:, k] for k, name in enumerate(self.terms[: self._ours])}
        batch = Batch(self.cars, xp, begun, driven, self.end, ours)
        # Out of time is not an end of the task: what would have come after it counts (docs/studio/training.md 4).
        self.terminated[...] = self._is_one_of(_native.ENDED)
        self.truncated[...] = self._is_one_of(_native.CUT)
        for k, (p, function) in enumerate(self.own_ends):
            says = xp.own(ask(batch, self.reads, p, function), "b", f"ends.{p.name}").reshape(self.n)
            says = says & driven & ~(self.terminated | self.truncated)
            self.end[...] = xp.where(says, OWN_ENDS + k, self.end)
            to = self.truncated if p.cut else self.terminated
            to[...] = to | says
        for k, per_m in self._settles:
            # Losses only, as with our own ends.
            open_m = self.cars.get("unsettled_m")
            open_m = xp.where(open_m < 0, open_m, 0.0)
            self._paid[:, k] += xp.where(self.end >= OWN_ENDS, open_m * per_m, 0.0)
        if self.own_pays:
            self.paid[:, : self._ours] = self._paid
            for k, (p, function) in enumerate(self.own_pays):
                gave = xp.own(ask(batch, self.reads, p, function), "f", f"pays.{p.name}").reshape(self.n)
                self.paid[:, self._ours + k] = xp.where(driven, gave * p.settings["weight"], 0.0)
        # One after the other: a sum over the rows would be rounded otherwise on a graphics card.
        self.reward[...] = 0.0
        for k in range(len(self.terms)):
            self.reward += self.paid[:, k]
        self.earned[...] = xp.where(begun[:, None], 0.0, self.earned) + self.paid
        self.took_s[...] = self.cars.get("took_s")
        self._look(batch)
        ended = self.terminated | self.truncated
        some = xp.some(ended)
        if some:
            for name in TOLD:
                self.told[name][...] = self.cars.get(name)
            self.told_earned[...] = self.earned
        batch.close()
        if self.mode is AutoresetMode.SAME_STEP:
            self.seen[...] = self.final_obs
            self.critic[...] = self.final_critic
            if some:
                self.begin(ended)
        else:
            # Written into, not replaced: a recorded graph goes on reading the same place.
            self.over[...] = ended if self.mode is AutoresetMode.NEXT_STEP else self.over | ended
        return some
