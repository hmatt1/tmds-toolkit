"""Many TrackMania DS cars at once, for training agents.

`make` puts an environment for Gymnasium together from parts: what an agent sees, what it is paid for, when a try ends, where it drives.
Ready-made ones are also there by name, for `gym.make` and `gym.make_vec`: `tmds/Beginner-v1` and the others in `PRESETS`. They drive on a
made-up track, which needs no game, or on yours: `tracks="Stadium B1"`, and your own ROM (`rom=`, or the variable TMDS_ROM). `Sim` is plain
cars without a task.

How to begin: docs/training.md. What everything means: docs/studio/training.md.
"""

import gymnasium

from ._native import DISTANCES, KIT_VERSION, SIM_VERSION, is_kept_back, track_name, track_report
from .core import ENDS, Batch, Layout
from .envs import BACKENDS, BEGAN, Moments, RaceEnv, RaceVectorEnv, make
from .fairtest import TEST_VERSION, Table, fair_test
from .pack import Pack, Recorder
from .parts import Tracks, ends, pays, sees, starts
from .sim import Buttons, Sim
from .task import ACTIONS, PRESETS, Task

__all__ = [
    "ACTIONS",
    "BACKENDS",
    "BEGAN",
    "DISTANCES",
    "ENDS",
    "KIT_VERSION",
    "PRESETS",
    "SIM_VERSION",
    "TEST_VERSION",
    "Batch",
    "Buttons",
    "Layout",
    "Moments",
    "Pack",
    "RaceEnv",
    "RaceVectorEnv",
    "Recorder",
    "Sim",
    "Table",
    "Task",
    "Tracks",
    "ends",
    "fair_test",
    "is_kept_back",
    "make",
    "pays",
    "sees",
    "starts",
    "track_name",
    "track_report",
]

for _name in PRESETS:
    if _name not in gymnasium.registry:
        gymnasium.register(
            _name,
            entry_point="tmds_py:RaceEnv",
            vector_entry_point="tmds_py:RaceVectorEnv",
            kwargs={"preset": _name},
        )
