"""Many TrackMania DS cars at once, for training agents.

`Sim` is plain cars. `RaceEnv` and `RaceVectorEnv` are Gymnasium environments, also by name: `tmds/MadeUp-v1`, which needs no game, and
`tmds/Race-v1` with `track="sta/easy/0"` and your own ROM (`rom=`, or the variable TMDS_ROM).

How to begin: docs/training.md. What everything means: docs/studio/training.md.
"""

import gymnasium

from ._native import SIM_VERSION
from .envs import ACTIONS, BACKENDS, END, Batch, RaceEnv, RaceVectorEnv
from .sim import Buttons, Sim

__all__ = [
    "ACTIONS",
    "BACKENDS",
    "END",
    "SIM_VERSION",
    "Batch",
    "Buttons",
    "RaceEnv",
    "RaceVectorEnv",
    "Sim",
]

for _name, _kwargs in {"tmds/MadeUp-v1": {"track": "made-up"}, "tmds/Race-v1": {"track": "sta/easy/0"}}.items():
    if _name not in gymnasium.registry:
        gymnasium.register(
            _name, entry_point="tmds_py:RaceEnv", vector_entry_point="tmds_py:RaceVectorEnv", kwargs=_kwargs
        )
