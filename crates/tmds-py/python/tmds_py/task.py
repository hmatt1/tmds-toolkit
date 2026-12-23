"""An environment as it is described: ready-made ones by name, one's own changes, and the same as a .toml file."""

from __future__ import annotations

import dataclasses
import json
import os
import tomllib
import warnings
from collections.abc import Sequence

from . import _native
from .parts import Part, Start, Tracks, ends, meant, pays, sees, starts
from .sim import Buttons, rom_path

_A, _B, _L, _R = Buttons.ACCELERATE, Buttons.BRAKE, Buttons.LEFT, Buttons.RIGHT
#: What each action holds, unless told otherwise: gas, nothing or brake, each with left, straight or right.
ACTIONS = (_A | _L, _A, _A | _R, _L, Buttons.NONE, _R, _B | _L, _B, _B | _R)


@dataclasses.dataclass(frozen=True)
class Task:
    """All that decides what an agent learns. Not in it: how many cars, and what drives them."""

    preset: str
    tracks: Tracks = Tracks("made-up")
    sees: tuple[Part, ...] = ()
    critic_sees: tuple[Part, ...] = ()
    pays: tuple[Part, ...] = ()
    ends: tuple[Part, ...] = ()
    starts: Start = starts.countdown()
    actions: tuple[Buttons, ...] = ACTIONS
    decision_steps: int = 4
    look_ahead_s: float = 7.0
    flat: bool = False
    seed: int | None = None

    def but(self, **changes) -> Task:
        """The same with these things otherwise. None: as it is."""
        read = {
            "tracks": lambda t: t if isinstance(t, Tracks) else Tracks(t),
            "sees": lambda p: tuple(sees.read(p)),
            "critic_sees": lambda p: tuple(sees.read(p)),
            "pays": lambda p: tuple(pays.read(p)),
            "ends": lambda p: tuple(ends.read(p)),
            "actions": lambda a: tuple(Buttons(int(b)) for b in a),
            "look_ahead_s": float,
            "flat": bool,
        }
        changes = {k: read.get(k, lambda v: v)(v) for k, v in changes.items() if v is not None}
        task = dataclasses.replace(self, **changes)
        if not isinstance(task.starts, Start):
            raise TypeError(f"starts takes starts.countdown() or starts.run(...), not {task.starts!r}")
        if not isinstance(task.decision_steps, int):
            raise ValueError(f"decision_steps is a whole number of the game's steps, not {task.decision_steps!r}")
        if not task.sees:
            raise ValueError("sees is empty: an agent has to see something")
        if not task.pays:
            raise ValueError("pays is empty: without any reward there is nothing to learn")
        return task

    def advice(self) -> list[str]:
        """What is allowed, but teaches something else than one may think."""
        paid, over = {p.name for p in self.pays}, {p.name for p in self.ends}
        out = []
        if "speed" in paid and "closer" not in paid:
            out.append('"speed" without "closer" pays for driving in circles')
        if "time" in paid and not paid & {"closer", "finish"} and over & {"stuck", "off_track", "upside_down"}:
            out.append('"time" without "closer" or "finish" teaches to end the try quickly, however')
        if "closer" in paid and any(a & Buttons.RESPAWN for a in self.actions):
            out.append('with RESPAWN among the actions an agent can earn "closer" on the same metres again and again')
        return out

    def native(self, rom) -> dict:
        """For the backends."""
        run = self.starts.file()
        return {
            "track": self.tracks.name,
            "rom": self.rom(rom),
            "run": None if run is None else (run, self.starts.at_s, self.starts.vary_s),
            "actions": [int(a) for a in self.actions],
            "steps": self.decision_steps,
            "vary_s": self.starts.vary_s if run is None else 0.0,
            "look_ahead_s": self.look_ahead_s,
            **{
                name: [p.native for p in parts if p.function is None]
                for name, parts in [
                    ("sees", self.sees),
                    ("critic", self.critic_sees),
                    ("pays", self.pays),
                    ("ends", self.ends),
                ]
            },
        }

    def rom(self, rom) -> str | None:
        return None if self.tracks.name == "made-up" else rom_path(rom)

    # ---- as a file ----

    def described(self, fingerprint: str) -> dict:
        """Everything, as plain values. A part of one's own only has its name."""

        def told(p: Part):
            more = {"last": p.last} if p.last > 1 else {}
            return {"name": p.name, **p.settings, **more, **({"own": True} if p.function else {})}

        start = {"kind": self.starts.kind, "vary_s": self.starts.vary_s}
        if self.starts.kind == "run":
            run = self.starts.run if isinstance(self.starts.run, str) else "(bytes)"
            start |= {"run": run, "at_s": self.starts.at_s}
        return {
            "preset": self.preset,
            "kit_version": _native.KIT_VERSION,
            "sim_version": _native.SIM_VERSION,
            **({} if self.seed is None else {"seed": self.seed}),
            "decision_steps": self.decision_steps,
            "look_ahead_s": self.look_ahead_s,
            "flat": self.flat,
            "actions": ["+".join(b.name for b in Buttons if b & a) or "NONE" for a in self.actions],
            "track": {"name": self.tracks.name, "fingerprint": fingerprint, "test": self.tracks.test},
            "starts": start,
            "sees": [told(p) for p in self.sees],
            "critic_sees": [told(p) for p in self.critic_sees],
            "pays": [told(p) for p in self.pays],
            "ends": [told(p) for p in self.ends],
        }

    def save(self, path, fingerprint: str) -> None:
        own = [p.name for p in (*self.sees, *self.critic_sees, *self.pays, *self.ends) if p.function]
        if own:
            raise ValueError(
                f"a file cannot hold your own functions ({', '.join(own)}): save it without them, and give them to make(...) beside the file"
            )
        if isinstance(self.starts.run, bytes):
            raise ValueError("a file cannot hold the run itself: give starts.run the path of a .ghost file")
        head = '# An environment for training agents: make("this file") in tmds_py. Everything it leaves out is as usual.\n'
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(head + toml(self.described(fingerprint)))


def toml(what: dict, within: str = "") -> str:
    """Numbers, texts, lists of them, tables and lists of tables: what a description consists of. `within`: goes before the tables' names."""

    def value(v):
        if isinstance(v, bool):
            return "true" if v else "false"
        if isinstance(v, (list, tuple)):
            return f"[{', '.join(value(x) for x in v)}]"
        if isinstance(v, dict):
            return f"{{ {', '.join(f'{k} = {value(x)}' for k, x in v.items())} }}" if v else "{}"
        # A text of JSON is one of TOML, too.
        return json.dumps(v) if isinstance(v, str) else repr(v)

    is_list = lambda v: isinstance(v, list) and v and isinstance(v[0], dict)  # noqa: E731
    lines = [f"{k} = {value(v)}" for k, v in what.items() if not isinstance(v, dict) and not is_list(v)]
    for k, v in what.items():
        for table in [v] if isinstance(v, dict) else v if is_list(v) else []:
            lines += ["", f"[{within}{k}]" if isinstance(v, dict) else f"[[{within}{k}]]"]
            lines += [f"{n} = {value(x)}" for n, x in table.items()]
    return "\n".join(lines) + "\n"


def _from_file(path) -> tuple[Task, str | None]:
    with open(path, "rb") as f:
        try:
            told = tomllib.load(f)
        except tomllib.TOMLDecodeError as e:
            raise ValueError(f"{path}: {e}") from None
    known = {
        "preset",
        "kit_version",
        "sim_version",
        "seed",
        "decision_steps",
        "look_ahead_s",
        "flat",
        "actions",
        "track",
        "starts",
        "sees",
    }
    known |= {"critic_sees", "pays", "ends"}
    for name in told.keys() - known:
        raise ValueError(f'{path}: there is no "{name}"{meant(name, sorted(known))}')
    for name, now in [("kit_version", _native.KIT_VERSION), ("sim_version", _native.SIM_VERSION)]:
        if told.get(name, now) != now:
            warnings.warn(
                f"{path} was written with {name} {told[name]}, this is {now}: the same settings may give other numbers",
                stacklevel=4,
            )

    def parts(group, name):
        if name not in told:
            return None
        out = []
        for t in told[name]:
            t = dict(t)
            t.pop("own", None)
            out.append(group.read([t.pop("name", "")])[0](**t))
        return out

    def button(text):
        held = Buttons.NONE
        for b in text.split("+"):
            if b not in Buttons.__members__:
                raise ValueError(f'{path}: there is no button "{b}"{meant(b, Buttons.__members__)}')
            held |= Buttons[b]
        return held

    start = None
    if "starts" in told:
        t = dict(told["starts"])
        kind = t.pop("kind", "countdown")
        if kind not in ("countdown", "run"):
            raise ValueError(f'{path}: starts are "countdown" or "run", not "{kind}"')
        start = getattr(starts, kind)(**t)
    track = told.get("track", {})
    task = preset(told.get("preset", BEGINNER)).but(
        tracks=Tracks(track.get("name", "made-up"), track.get("test", 0.0)),
        sees=parts(sees, "sees"),
        critic_sees=parts(sees, "critic_sees"),
        pays=parts(pays, "pays"),
        ends=parts(ends, "ends"),
        starts=start,
        actions=[button(a) for a in told["actions"]] if "actions" in told else None,
        **{k: told.get(k) for k in ("decision_steps", "look_ahead_s", "flat", "seed")},
    )
    return task, track.get("fingerprint")


# ---- ready-made ones ----

BEGINNER = "tmds/Beginner-v1"
_USUAL = {
    "pays": (pays.closer(), pays.finish()),
    "ends": (ends.stuck(), ends.time_limit()),
}
#: By their names in Gymnasium. The number goes up when the same name would give something else.
PRESETS = {
    t.preset: t
    for t in [
        Task(BEGINNER, sees=(sees.car(), sees.compass(), sees.lidar()), **_USUAL),
        Task("tmds/SensorsOnly-v1", sees=(sees.car(last=4), sees.pressed(last=4), sees.lidar(last=4)), **_USUAL),
        Task("tmds/KnowsEverything-v1", sees=(sees.lidar(), sees.everything()), **_USUAL),
    ]
}


def preset(name: str) -> Task:
    if name not in PRESETS:
        raise ValueError(f'there is no environment "{name}"{meant(name, PRESETS)}')
    return PRESETS[name]


def read(what: str | os.PathLike | Task) -> tuple[Task, str | None]:
    """A ready-made one or a file; and the track's fingerprint, if the file has one."""
    if isinstance(what, Task):
        return what, None
    if os.fspath(what).endswith(".toml"):
        return _from_file(what)
    return preset(os.fspath(what)), None


def order(parts: Sequence[Part]) -> list[Part]:
    """Senses in the order in which they are seen: ours as in the catalogue, then a user's own. It never depends on what else was picked."""
    ours = [p.name for p in sees]
    return sorted(parts, key=lambda p: ours.index(p.name) if p.name in ours else len(ours))
