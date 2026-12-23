"""What the environments do with arrays, for numpy's. `cuda.py` has the same for torch's."""

import numpy as np

KINDS = {"f": np.float32, "b": np.bool_, "u": np.uint8, "i": np.int32}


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
    def actions(x):
        return np.ascontiguousarray(x, dtype=np.int64)

    @staticmethod
    def own(x, kind, what: str):
        """What a user's function gives, as an array that nobody else has. `kind`: a letter, or numpy's dtype."""
        return np.array(x, dtype=KINDS.get(kind, kind) if isinstance(kind, str) else kind)

    @staticmethod
    def where(mask, yes, no):
        """`yes` or `no` is an array, whose kind the result has; the other one may be a number."""
        kind = getattr(yes, "dtype", None) or no.dtype
        return np.where(mask, yes, no).astype(kind, copy=False)

    @staticmethod
    def rows(x) -> tuple:
        """The shape of a mask for the rows of `x`."""
        return (-1,) + (1,) * (x.ndim - 1)

    @staticmethod
    def some(mask) -> bool:
        """Whether anything has to be done for the cars of a mask."""
        return bool(mask.any())

    @staticmethod
    def final(seen, over):
        """The last observations of those that end; the others' places stay empty, as in Gymnasium."""
        final = np.full(len(over), None, dtype=object)
        for i in np.flatnonzero(over):
            final[i] = np.array(seen[i])
        return final
