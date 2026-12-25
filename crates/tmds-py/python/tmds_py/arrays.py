"""What the environments do with arrays, for numpy's. `cuda.py` has the same for torch's."""

import numpy as np

KINDS = {"f": np.float32, "b": np.bool_, "u": np.uint8, "i": np.int32, "l": np.int64}


class Numpy:
    @staticmethod
    def zeros(shape, kind: str):
        return np.zeros(shape, KINDS[kind])

    @staticmethod
    def copy(x):
        return x.copy()

    @staticmethod
    def given(x):
        """What a user passes, unchanged."""
        return np.asarray(x)

    @staticmethod
    def is_mask(x) -> bool:
        return x.dtype == bool

    @staticmethod
    def index(x, count: int):
        """Numbers of rows, from a number, a list, an array or a mask."""
        x = np.atleast_1d(np.asarray(x))
        x = np.flatnonzero(x) if x.dtype == bool else x.astype(np.int64)
        if x.size and not (0 <= x.min() and x.max() < count):
            raise IndexError(f"there are only 0 to {count - 1}, not {x.min() if x.min() < 0 else x.max()}")
        return x

    @staticmethod
    def own(x, kind: str, what: str):
        """What a user's function gives, as an array that nobody else has."""
        return np.array(x, dtype=KINDS[kind])

    @staticmethod
    def where(mask, yes, no):
        """`yes` or `no` is an array, whose kind the result has; the other one may be a number."""
        kind = getattr(yes, "dtype", None) or no.dtype
        return np.where(mask, yes, no).astype(kind, copy=False)

    @staticmethod
    def some(mask) -> bool:
        """Whether anything has to be done for the cars of a mask."""
        return bool(mask.any())
