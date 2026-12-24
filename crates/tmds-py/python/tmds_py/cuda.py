"""`backend="cuda"`: the cars on a graphics card. How it works: docs/studio/training.md 12; how to build it: docs/studio/gpu-experiment.md.

All memory on the card is torch's, also that of the cars. The kernels (`_cuda`) get addresses, and run on torch's current stream, so they come
after what torch has put there and before what it puts there next.
"""

from __future__ import annotations

import signal
import threading

import numpy as np

from .arrays import Numpy

try:
    import torch
except ImportError as e:
    raise ValueError('backend="cuda" needs PyTorch, in a build for CUDA') from e

try:
    from . import _cuda, _native
except ImportError as e:
    raise ValueError(
        'backend="cuda" needs the kernels, which are built separately (cuda/, docs/studio/gpu-experiment.md): '
        f"{e}. Without them the cars drive on the processor"
    ) from e

DEVICE = torch.device("cuda:0")
KINDS = {"f": torch.float32, "b": torch.bool, "u": torch.uint8, "i": torch.int32, "l": torch.int64}


def available() -> bool:
    """Whether torch finds a card that the kernels were built for."""
    if not torch.cuda.is_available():
        return False
    major, minor = torch.cuda.get_device_capability(DEVICE)
    built = _cuda.CudaCars.arch().removeprefix("sm_")
    # "120a" runs on 12.0 alone, "80" on 8.0 and everything newer.
    return built == f"{major}{minor}a" if built.endswith("a") else int(built) <= major * 10 + minor


class Torch:
    """What the environments do with arrays, for tensors on the card. Nothing here waits for the card."""

    @staticmethod
    def zeros(shape, kind: str):
        return torch.zeros(shape, dtype=KINDS[kind], device=DEVICE)

    @staticmethod
    def copy(x):
        return x.clone()

    @staticmethod
    def given(x):
        return torch.as_tensor(x, device=DEVICE)

    @staticmethod
    def is_mask(x) -> bool:
        return x.dtype == torch.bool

    @staticmethod
    def index(x, count: int):
        if not isinstance(x, torch.Tensor):
            return torch.from_numpy(Numpy.index(x, count)).to(DEVICE)
        x = x.to(DEVICE)
        x = (x.nonzero()[:, 0] if x.dtype == torch.bool else x.to(torch.int64)).reshape(-1)
        # This waits for the card. But a number that does not exist would end the whole program there, not only this call.
        if x.numel() and bool(((x < 0) | (x >= count)).any()):
            raise IndexError(f"there are only 0 to {count - 1}, not all of {x.tolist()[:8]}")
        return x

    @staticmethod
    def own(x, kind: str, what: str):
        if not isinstance(x, torch.Tensor) or x.device != DEVICE:
            is_ = f"a tensor on {x.device}" if isinstance(x, torch.Tensor) else type(x).__name__
            raise TypeError(f'with backend="cuda" {what} must give torch tensors on {DEVICE}, not {is_}')
        return x.to(KINDS[kind], copy=True)

    @staticmethod
    def where(mask, yes, no):
        kind = yes.dtype if isinstance(yes, torch.Tensor) else no.dtype
        return torch.where(mask, yes, no).to(kind)

    @staticmethod
    def some(mask) -> bool:
        # To know it, the processor would have to wait for the card in every step.
        return True


def _end_in_order():
    """Ctrl+Break on Windows raises what Ctrl+C does, unless the program has a use for it. By itself Windows ends the program in the middle of a
    call of the driver, and about one in five then stayed, with its memory on the card, until it was killed."""
    key = getattr(signal, "SIGBREAK", None)
    if key and threading.current_thread() is threading.main_thread() and signal.getsignal(key) is signal.SIG_DFL:
        signal.signal(key, signal.default_int_handler)


class CudaCars:
    """`_native.NativeCars` for the card."""

    arrays = Torch

    def __init__(self, *, cars: int, threads: int = 0, **task):
        if not available():
            card = torch.cuda.get_device_name(DEVICE) if torch.cuda.is_available() else "no card that torch can use"
            raise ValueError(f'backend="cuda" was built for {_cuda.CudaCars.arch()}; here is {card}')
        if not 0 < cars < 2**20:
            raise ValueError("num_envs must be between 1 and a million")
        torch.cuda.init()
        _end_in_order()
        self._native = native = _cuda.CudaCars(cars=cars, **task)
        self._n = cars
        self._stream = torch.cuda.current_stream(DEVICE)

        def place(size):
            self._placed = torch.zeros(size, dtype=torch.uint8, device=DEVICE)
            return self._placed.data_ptr()

        image = native.image(place)
        self._placed.copy_(self._bytes(image))
        self._check_layout()
        # Whole numbers of 8 bytes: a car begins at a multiple of 8.
        self._cars = self._bytes(native.first_car()).to(DEVICE).repeat(cars, 1)
        self._held = torch.zeros((cars, _cuda.ROWS, native.row), dtype=torch.int32, device=DEVICE)
        # Set by a kernel; brought here without waiting, and looked at in the next steps.
        self._trouble = torch.zeros(1, dtype=torch.int32, device=DEVICE)
        self._noticed = torch.zeros(1, dtype=torch.int32, pin_memory=True)
        self.seed(0)

    @staticmethod
    def _bytes(x: bytes) -> torch.Tensor:
        return torch.from_numpy(np.frombuffer(x, np.uint8).copy())

    def follow(self) -> None:
        """When torch's current stream is another one than last time, it waits for what we have put on that."""
        now = torch.cuda.current_stream(DEVICE)
        if now != self._stream:
            now.wait_stream(self._stream)
            self._stream = now

    def check(self) -> None:
        """What the processor has to do between decisions, and what a recorded graph cannot: `follow`, and see whether an action did not exist."""
        if self._noticed.item():
            raise ValueError(
                "an action of an earlier step did not exist: that car stood still in it, while the others drove on. reset() begins again; "
                "until then ghosts and fields can still be read"
            )
        self.follow()

    def forgive(self, wait: bool) -> None:
        """After a reset an earlier forbidden action is no error any more. `wait`: also one that the processor has not heard of yet."""
        self._trouble.zero_()
        if wait or self._noticed.item():
            self._stream.synchronize()
            self._noticed.zero_()

    def close(self) -> None:
        """Torch may give memory to others as soon as we let go of it, so what we have started has to be over: on the last stream, and on the
        current one, where a recorded graph may have been played."""
        for stream in (self._stream, torch.cuda.current_stream(DEVICE)):
            stream.synchronize()

    @staticmethod
    def _on() -> int:
        return torch.cuda.current_stream(DEVICE).cuda_stream

    def _check_layout(self):
        there = torch.zeros(_cuda.LAYOUT, dtype=torch.int64, device=DEVICE)
        here = self._native.layout(self._on(), there.data_ptr())
        if there.tolist() != here:
            raise RuntimeError(
                "the kernels are not of the same source as this module: build both anew (cuda/build.ps1, then build-python.ps1)"
            )

    # ---- as NativeCars ----

    def seed(self, seed: int) -> None:
        self._native.seed(self._on(), self._cars.data_ptr(), seed)

    def parts(self, critic: bool):
        return self._native.parts(critic)

    def openings(self, seed: int, tries: int):
        return self._native.openings(seed, tries)

    def set_chances(self, chances) -> None:
        given = torch.from_numpy(np.asarray(chances, dtype=np.uint64).view(np.int64)).to(DEVICE)
        self._cars.view(torch.int64)[:, _cuda.CHANCE_AT // 8] = given

    def decide(self, actions, begin, seen, critic, paid, ends) -> None:
        tensors = [self._placed, self._cars, self._held, actions, begin, seen, critic, paid, ends, self._trouble]
        self._native.decide(self._on(), *(t.data_ptr() for t in tensors))
        self._noticed.copy_(self._trouble, non_blocking=True)

    def reset(self, which, seen, critic) -> None:
        tensors = [self._placed, self._cars, self._held, which, seen, critic]
        self._native.reset(self._on(), *(t.data_ptr() for t in tensors))

    def moments(self, cars):
        return self._cars[cars], self._held[cars]

    def put(self, moments, rows, cars) -> None:
        for to, kept in zip((self._cars, self._held), moments, strict=True):
            to[cars] = kept if rows is None else kept[rows]

    def stir(self, cars) -> None:
        chance = self._cars.view(torch.int64)[:, _cuda.CHANCE_AT // 8]
        # As `Car::stir`, and wrapping as there.
        chance[cars] += (cars + 1) * (0xD1B54A32D192ED03 - 2**64)

    def get(self, name: str):
        kind, width = self._native.field(name)
        to = torch.zeros((self._n, width) if width > 1 else self._n, dtype=KINDS[kind], device=DEVICE)
        self._native.get(self._on(), self._placed.data_ptr(), self._cars.data_ptr(), name, to.data_ptr())
        return to

    def ghost(self, car: int, *, which: str, **about) -> bytes:
        told = self._cars[car].cpu().numpy().tobytes()
        row, entries = self._native.told(told, which)
        held = self._held[car, row, :entries].cpu().numpy().astype(np.uint32)
        return self._native.ghost(told, held.tolist(), which=which, **about)

    def fingerprints(self):
        """A number for all that is in each car, as numpy's uint64: for the comparison with the processor."""
        return np.frombuffer(self._native.fingerprints(self._cars.cpu().numpy().tobytes()), np.uint64)

    def text(self, car: int) -> str:
        return self._native.text(self._cars[car].cpu().numpy().tobytes())


if _cuda.SOURCE != _native.SOURCE or _cuda.SIM_VERSION != _native.SIM_VERSION:
    raise ValueError(
        "the kernels were built from another state of the source than this module: build them anew (cuda/build.ps1, then build-python.ps1)"
    )
