"""An environment as it is described: ready-made ones by name, one's own changes, and the same as a .toml file."""

from __future__ import annotations

import dataclasses
import hashlib
import json
import os
import sys
import tomllib
import warnings
from collections.abc import Sequence

import numpy as np

from . import _native
from .parts import Part, Start, Tracks, ends, meant, number, pays, sees, starts, whole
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
    #: Which way of working out how far it is to the finish (`_native.DISTANCES`).
    #: A ready-made environment names its own, so that it stays what it is when another version comes.
    distances: int = 1
    flat: bool = False
    seed: int | None = None

    def but(self, *, check: bool = True, **changes) -> Task:
        """The same with these things otherwise. None: as it is."""
        read = {
            # Another track, but the same rule for those that are kept back.
            "tracks": lambda t: t if isinstance(t, Tracks) else Tracks(t, self.tracks.test),
            "sees": lambda p: tuple(sees.read(p)),
            "critic_sees": lambda p: tuple(sees.read(p)),
            "pays": lambda p: tuple(pays.read(p)),
            "ends": lambda p: tuple(ends.read(p)),
            "actions": lambda a: tuple(Buttons(int(b)) for b in a),
            "decision_steps": lambda n: whole(n, "decision_steps"),
            "distances": lambda n: whole(n, "distances"),
            "seed": lambda n: whole(n, "seed"),
            "look_ahead_s": lambda s: float(number(s, "look_ahead_s")),
            "flat": bool,
        }
        changes = {k: read.get(k, lambda v: v)(v) for k, v in changes.items() if v is not None}
        task = dataclasses.replace(self, **changes)
        if not check:
            return task
        if not isinstance(task.starts, Start):
            raise TypeError(f"starts takes starts.countdown() or starts.run(...), not {task.starts!r}")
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
        for button in (Buttons.RESPAWN, Buttons.RESTART):
            if "closer" in paid and any(a & button for a in self.actions):
                out.append(
                    f'with {button.name} among the actions an agent can earn "closer" on the same metres again and again'
                )
        for name, setting in [("time", "per_s"), ("crash", "points")]:
            for p in self.pays:
                if p.name == name and p.function is None and p.settings[setting] > 0:
                    out.append(
                        f'"{name}" with {setting}={p.settings[setting]:g} pays for it: below 0 it costs something'
                    )
        return out

    def native(self, rom, keep_s: float = 0.0) -> dict:
        """For the backends. `keep_s`: seconds of a try whose buttons are kept, if not as long as the time limit."""
        run = self.starts.data
        return {
            "track": self.tracks.name,
            "rom": self.rom(rom),
            "run": None if run is None else (run, self.starts.at_s, self.starts.vary_s),
            "actions": [int(a) for a in self.actions],
            "steps": self.decision_steps,
            "vary_s": self.starts.vary_s if run is None else 0.0,
            "look_ahead_s": self.look_ahead_s,
            "distances": self.distances,
            "keep_s": keep_s,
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
        """Everything, as plain values. A part of one's own only has its name and settings, and that it is `own`."""

        def told(p: Part):
            more = {"last": p.last} if p.last > 1 else {}
            if p.function:
                more |= {"own": True} | ({"shape": list(p.shape)} if p.group == "sees" else {})
            return {"name": p.name, **p.settings, **more}

        start = {"kind": self.starts.kind, "vary_s": self.starts.vary_s}
        if self.starts.kind == "run":
            start |= {"at_s": self.starts.at_s, "run": self.starts.run, "sha256": self.starts.sha256}
        return {
            "preset": self.preset,
            "kit_version": _native.KIT_VERSION,
            "sim_version": _native.SIM_VERSION,
            "distances": self.distances,
            **({} if self.seed is None else {"seed": self.seed}),
            "decision_steps": self.decision_steps,
            "look_ahead_s": self.look_ahead_s,
            "flat": self.flat,
            "actions": [button_names(a) for a in self.actions],
            "tracks": {"test": self.tracks.test, "list": [{"name": self.tracks.name, "fingerprint": fingerprint}]},
            "starts": start,
            "sees": [told(p) for p in self.sees],
            "critic_sees": [told(p) for p in self.critic_sees],
            "pays": [told(p) for p in self.pays],
            "ends": [told(p) for p in self.ends],
        }

    def save(self, path, fingerprint: str) -> None:
        """A run that tries begin in goes beside the file, if it is not there yet."""
        if self.starts.kind == "run":
            beside = os.path.join(os.path.dirname(os.path.abspath(path)), self.starts.run)
            if not os.path.exists(beside):
                with open(beside, "wb") as f:
                    f.write(self.starts.data)
            elif _sha256(beside) != self.starts.sha256:
                raise ValueError(
                    f"beside {path} is another {self.starts.run} than the run that the tries begin in: save it elsewhere"
                )
        head = '# An environment for training agents: make("this file") in tmds_py.\n'
        own = [p.name for p in self.own()]
        if own:
            head += f'# It uses functions that are not in it: make("this file", own=[{", ".join(own)}])\n'
        write_toml(path, head + toml(self.described(fingerprint)))

    def own(self) -> list[Part]:
        return [p for p in (*self.sees, *self.critic_sees, *self.pays, *self.ends) if p.function]


def _sha256(path) -> str:
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def button_names(held: Buttons) -> str:
    return "+".join(b.name for b in Buttons if b & held) or "NONE"


def _key(name) -> str:
    """Names with spaces and the like in quotes."""
    if not isinstance(name, str) or not name:
        raise ValueError(f"a name has to be a text, not {name!r}")
    return name if all(c.isascii() and (c.isalnum() or c in "-_") for c in name) else _text(name)


def _text(text: str) -> str:
    try:
        text.encode("utf-8")
    except UnicodeEncodeError:
        raise ValueError(f"{text!r} is not a text that a file can hold") from None
    # JSON's, but no pairs of surrogates, which TOML does not know, and the one control character that JSON leaves alone.
    return json.dumps(text, ensure_ascii=False).replace("\x7f", "\\u007f")


def _value(v) -> str:
    if isinstance(v, (np.generic, np.ndarray)):
        v = v.tolist()
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (list, tuple)):
        return f"[{', '.join(_value(x) for x in v)}]"
    if isinstance(v, dict):
        return "{ " + ", ".join(f"{_key(k)} = {_value(x)}" for k, x in v.items()) + " }" if v else "{}"
    if isinstance(v, str):
        return _text(v)
    if isinstance(v, (int, float)):
        # As plain numbers, whatever they are called: an IntEnum, for example.
        return repr(int(v) if isinstance(v, int) else float(v))
    raise ValueError(f"a .toml file cannot hold {v!r}: only numbers, texts, yes and no, lists and tables of them")


def toml(what: dict, within: str = "") -> str:
    """Numbers, texts, lists of them, tables and lists of tables: what a description consists of. `within`: goes before the tables' names."""
    is_list = lambda v: isinstance(v, list) and v and all(isinstance(t, dict) for t in v)  # noqa: E731
    lines = [f"{_key(k)} = {_value(v)}" for k, v in what.items() if not isinstance(v, dict) and not is_list(v)]
    for k, v in what.items():
        for table in [v] if isinstance(v, dict) else v if is_list(v) else []:
            lines += ["", f"[{within}{_key(k)}]" if isinstance(v, dict) else f"[[{within}{_key(k)}]]"]
            lines += [f"{_key(n)} = {_value(x)}" for n, x in table.items()]
    return "\n".join(lines) + "\n"


def write_toml(path, text: str) -> None:
    """Read before it is written: a file that nobody can open must not come to be, least of all in the place of one that was good."""
    try:
        tomllib.loads(text)
    except tomllib.TOMLDecodeError as e:
        raise ValueError(f"{path} would not be readable: {e}") from None
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


#: What a file has if it is complete: then it needs no ready-made environment behind it.
_WHOLE = ("decision_steps", "look_ahead_s", "distances", "actions", "starts", "sees", "pays", "ends")
_KNOWN = {"preset", "kit_version", "sim_version", "seed", "flat", "track", "tracks", "critic_sees", *_WHOLE}


def _only(path, where: str, table, known, needed=()) -> dict:
    if not isinstance(table, dict):
        raise ValueError(f"{path}: {where} is a table with {', '.join(known)}, not {table!r}")
    for name in table:
        if name not in known:
            raise ValueError(f'{path}: there is no "{name}" in {where}{meant(name, known)}')
    for name in needed:
        if name not in table:
            raise ValueError(f'{path}: {where} needs a "{name}"')
    return dict(table)


def _tracks(path, told) -> tuple[Tracks | None, str | None]:
    """`track = "Stadium B1"`, `tracks = ["Stadium B1"]`, or a table with a list of tables. And the fingerprint, if there is one."""
    if "track" in told and "tracks" in told:
        raise ValueError(f'{path}: either "track" or "tracks"')
    given = told.get("tracks", told.get("track"))
    if given is None:
        return None, None
    test = 0.0
    if isinstance(given, dict) and ("list" in given or "test" in given and "name" not in given):
        table = _only(path, "tracks", given, ("test", "list"), ("list",))
        given, test = table["list"], table.get("test", 0.0)
    given = given if isinstance(given, list) else [given]
    given = [
        {"name": t} if isinstance(t, str) else _only(path, "a track", t, ("name", "fingerprint"), ("name",))
        for t in given
    ]
    # More than one is an error that says when that comes.
    return Tracks([t["name"] for t in given], test), given[0].get("fingerprint") if given else None


def _starts(path, told) -> Start | None:
    if "starts" not in told:
        return None
    t = _only(path, "starts", told["starts"], ("kind", "vary_s", "at_s", "run", "sha256"))
    kind = t.pop("kind", "countdown")
    if kind == "countdown":
        return starts.countdown(**_only(path, 'starts of the kind "countdown"', t, ("vary_s",)))
    if kind != "run":
        raise ValueError(f'{path}: starts are "countdown" or "run", not "{kind}"')
    t = _only(path, 'starts of the kind "run"', t, ("vary_s", "at_s", "run", "sha256"), ("at_s", "run"))
    name, sha = t.pop("run"), t.pop("sha256", None)
    # A file that somebody has sent must not make this computer look elsewhere, least of all in the network.
    if not isinstance(name, str) or name in ("", ".", "..") or any(c in name for c in "/\\:"):
        raise ValueError(f"{path}: run is the name of a file beside this one, without a folder, not {name!r}")
    beside = os.path.join(os.path.dirname(os.path.abspath(path)), name)
    if not os.path.isfile(beside):
        raise ValueError(f"{path}: the run {name} has to be beside it")
    start = starts.run(beside, **t)
    if sha is not None and sha != start.sha256:
        raise ValueError(f"{path}: the {name} beside it is another run than the one it was written with")
    return start


def _from_file(path, own: Sequence[Part], otherwise) -> tuple[Task, str | None]:
    """`otherwise`: what the caller sets himself, and what is therefore not needed from the file."""
    with open(path, "rb") as f:
        try:
            told = tomllib.load(f)
        except tomllib.TOMLDecodeError as e:
            raise ValueError(f"{path}: {e}") from None
    for name in told.keys() - _KNOWN:
        raise ValueError(f'{path}: there is no "{name}"{meant(name, sorted(_KNOWN))}')
    for name, now in [("kit_version", _native.KIT_VERSION), ("sim_version", _native.SIM_VERSION)]:
        if told.get(name, now) != now:
            warnings.warn(
                f"{path} was written with {name} {told[name]}, this is {now}: the same settings may give other numbers",
                stacklevel=outside(),
            )
    unused = {(p.group, p.name): p for p in own}
    missing = []

    def parts(group, name):
        if name not in told or name in otherwise:
            return None
        out = []
        for t in told[name] if isinstance(told[name], list) else [told[name]]:
            if isinstance(t, str):
                t = {"name": t}
            elif not isinstance(t, dict) or "name" not in t:
                raise ValueError(f'{path}: every part of {name} needs a "name"')
            t = dict(t)
            part, is_own, shape = t.pop("name"), t.pop("own", False), t.pop("shape", None)
            if not is_own:
                out.append(group.read([part])[0](**t))
            elif (group._group, part) in unused | used:
                p = (unused | used)[group._group, part]
                used[group._group, part] = unused.pop((group._group, part), p)
                if shape is not None and tuple(shape) != p.shape:
                    raise ValueError(f"{path}: {part} gave the shape {tuple(shape)}, now it gives {p.shape}")
                out.append(p(**t))
            else:
                missing.append(f"{part} ({group._group})")
        return out

    used: dict = {}
    picked = {
        name: parts(g, name) for name, g in [("sees", sees), ("critic_sees", sees), ("pays", pays), ("ends", ends)]
    }
    if missing:
        names = ", ".join(m.split(" ")[0] for m in missing)
        raise ValueError(f"{path} uses functions of your own, {', '.join(missing)}: give them with own=[{names}]")
    if unused:
        raise ValueError(f"{path} does not use {', '.join(n for _, n in unused)}, which own= gives")

    def button(text):
        held = Buttons.NONE
        for b in text.split("+"):
            if b not in Buttons.__members__:
                raise ValueError(f'{path}: there is no button "{b}"{meant(b, Buttons.__members__)}')
            held |= Buttons[b]
        return held

    name = told.get("preset", BEGINNER)
    lacks = [k for k in _WHOLE if k not in told and k not in otherwise]
    if name in PRESETS or not lacks:
        # A complete file says everything itself, whatever has become of the environment that it once began with.
        base = PRESETS.get(name, Task(name))
    else:
        raise ValueError(
            f'{path}: there is no environment "{name}" (any more), and the file does not say {", ".join(lacks)}'
        )
    if "distances" not in told and "distances" not in otherwise:
        warnings.warn(
            f"{path} does not say which version of the distances it wants, and gets {base.distances}, that of {name}. What is saved always says it",
            stacklevel=outside(),
        )
    tracks, fingerprint = _tracks(path, told)
    task = base.but(
        tracks=tracks,
        **picked,
        # What the caller sets himself is not even read.
        starts=None if "starts" in otherwise else _starts(path, told),
        actions=[button(a) for a in told["actions"]] if "actions" in told else None,
        check=False,
        **{k: told.get(k) for k in ("decision_steps", "look_ahead_s", "distances", "flat", "seed")},
    )
    return task, fingerprint


# ---- ready-made ones ----

BEGINNER = "tmds/Beginner-v2"
_USUAL = {
    "pays": (pays.closer(), pays.finish()),
    "ends": (ends.stuck(), ends.time_limit()),
    # Never "the newest": -v1 is to give the same for ever. Another version comes with other names.
    "distances": 1,
}
#: By their names in Gymnasium. The number goes up when the same name would give something else.
PRESETS = {
    t.preset: t
    for t in [
        # It sees where the road leads, and has time for the longest races.
        Task(
            BEGINNER,
            sees=(sees.car(), sees.lidar(), sees.road()),
            pays=(pays.closer(), pays.finish()),
            ends=(ends.stuck(), ends.time_limit(300)),
            distances=2,
        ),
        # The one before 1.0.0, with a compass that points through walls.
        Task("tmds/Beginner-v1", sees=(sees.car(), sees.compass(), sees.lidar()), **_USUAL),
        Task("tmds/SensorsOnly-v1", sees=(sees.car(last=4), sees.pressed(last=4), sees.lidar(last=4)), **_USUAL),
        Task("tmds/KnowsEverything-v1", sees=(sees.lidar(), sees.everything()), **_USUAL),
    ]
}


def preset(name: str) -> Task:
    if name not in PRESETS:
        raise ValueError(f'there is no environment "{name}"{meant(name, PRESETS)}')
    return PRESETS[name]


def read(what: str | os.PathLike | Task, own: Sequence[Part] = (), otherwise=()) -> tuple[Task, str | None]:
    """A ready-made one or a file; and the track's fingerprint, if the file has one."""
    is_file = not isinstance(what, Task) and os.fspath(what).endswith(".toml")
    if own and not is_file:
        raise ValueError(
            "own= gives a .toml file the functions that it names; elsewhere put them into sees=, pays= or ends="
        )
    if is_file:
        return _from_file(what, own, otherwise)
    return (what if isinstance(what, Task) else preset(os.fspath(what))), None


def outside() -> int:
    """For a warning: how far up the caller of this package is."""
    here, frame, level = os.path.dirname(__file__), sys._getframe(1), 1
    while frame.f_back and os.path.dirname(frame.f_code.co_filename) == here:
        frame, level = frame.f_back, level + 1
    return level


def order(parts: Sequence[Part]) -> list[Part]:
    """Senses in the order in which they are seen: ours as in the catalogue, then a user's own. It never depends on what else was picked."""
    ours = [p.name for p in sees]
    return sorted(parts, key=lambda p: ours.index(p.name) if p.name in ours else len(ours))
