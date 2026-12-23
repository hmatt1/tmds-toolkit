"""Many cars driven by torch, with their states never leaving the GPU.

    ./build.ps1; ./build-python.ps1; python python/example.py   (with TMDS_ROM set)

`states` and `buttons` are ordinary torch tensors, but their memory is the simulation's own (DLPack). The "policy" is only a rule, to
show that torch can read the states and write the buttons. Each step is also driven on the CPU, and every state compared.
"""
import ctypes
import os
import pathlib
import sys

import torch

HERE = pathlib.Path(__file__).resolve().parent.parent
ACCELERATE, RIGHT, LEFT = 0x001, 0x010, 0x020


class Sim:
    def __init__(self, track, cars):
        dll = self.dll = ctypes.CDLL(str(HERE / "target/release/gpu_sim_python.dll"))
        for name, result, arguments in [
            ("sim_open", ctypes.c_void_p, [ctypes.c_char_p] * 3 + [ctypes.c_uint32]),
            ("sim_states", ctypes.c_void_p, [ctypes.c_void_p]),
            ("sim_buttons", ctypes.c_void_p, [ctypes.c_void_p]),
            ("sim_column", ctypes.c_int32, [ctypes.c_char_p]),
            ("sim_step", ctypes.c_int64, [ctypes.c_void_p, ctypes.c_bool]),
            ("sim_close", None, [ctypes.c_void_p]),
        ]:
            getattr(dll, name).restype = result
            getattr(dll, name).argtypes = arguments
        self.sim = dll.sim_open(os.environ["TMDS_ROM"].encode(), track.encode(), str(HERE / "gpu_sim.ptx").encode(), cars)
        if not self.sim:
            raise RuntimeError("the simulation did not open")
        self.states = self._tensor(dll.sim_states)
        self.buttons = self._tensor(dll.sim_buttons)[:, 0]

    def _tensor(self, lend):
        new = ctypes.pythonapi.PyCapsule_New
        new.restype, new.argtypes = ctypes.py_object, [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_void_p]
        return torch.utils.dlpack.from_dlpack(new(lend(self.sim), b"dltensor", None))

    def field(self, name, size=1):
        """A view of a field of every car, fx32: 4096 is 1."""
        at = self.dll.sim_column(name.encode())
        if at < 0:
            raise KeyError(name)
        return self.states[:, at:at + size]

    def step(self, check=False):
        different = self.dll.sim_step(self.sim, check)
        if different:
            raise RuntimeError(f"{different} cars are not where the CPU's are" if different > 0 else "the step failed")

    def close(self):
        self.states = self.buttons = None
        self.dll.sim_close(self.sim)


def main():
    cars, steps = 1024, 900
    torch.manual_seed(1)
    sim = Sim("sta/easy/2", cars)
    try:
        # Views, made once: they show each new state by themselves.
        speed, position = sim.field("speed")[:, 0], sim.field("position", 3)
        memory = sim.states.data_ptr()
        print(f"{tuple(sim.states.shape)} {sim.states.dtype} on {sim.states.device}")
        taste = torch.rand(cars, device="cuda") * 0.3
        for k in range(steps):
            dice = torch.rand(cars, device="cuda")
            turn = torch.where(dice < taste, LEFT, torch.where(dice > 1 - taste, RIGHT, 0))
            gas = torch.where(speed < 30 * 4096, ACCELERATE, 0)
            sim.buttons.copy_(turn + gas)
            sim.step(check=True)
        assert sim.states.data_ptr() == memory
        print(f"{steps} steps, {cars * steps} states compared with the CPU's: all the same")
        print(f"speed: {speed.float().mean().item() / 4096:.1f} u/s on average, {speed.max().item() / 4096:.1f} at most")
        print(f"spread of the cars: {position.float().std(dim=0).div(4096).tolist()} u")
        del speed, position
    finally:
        sim.close()


if __name__ == "__main__":
    sys.exit(main())
