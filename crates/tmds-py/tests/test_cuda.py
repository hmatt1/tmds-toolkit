"""`backend="cuda"`. Skipped without the kernels or a card for them. The long comparison is compare_cuda.py."""

import os
import signal
import subprocess
import sys
import time

import gymnasium as gym
import numpy as np
import pytest
from gymnasium.vector import AutoresetMode

from tmds_py import RaceEnv, RaceVectorEnv

torch = pytest.importorskip("torch")
try:
    from tmds_py.cuda import available

    if not available():
        pytest.skip("no card for these kernels", allow_module_level=True)
except ValueError as e:
    pytest.skip(str(e)[:80], allow_module_level=True)

from compare_cuda import Different, compare  # noqa: E402

MODES = [m.value for m in AutoresetMode]
needs_rom = pytest.mark.skipif(not os.environ.get("TMDS_ROM"), reason="needs TMDS_ROM")


@pytest.fixture
def waits_are_errors():
    """What makes the processor wait for the card is an error between `begin` and `end`."""

    class Waits:
        def begin(self):
            torch.cuda.set_sync_debug_mode("error")

        def end(self):
            torch.cuda.set_sync_debug_mode("default")

    waits = Waits()
    yield waits
    waits.end()


# ---- the same as on the processor ----


@pytest.mark.parametrize("mode", MODES)
def test_all_is_the_same_as_on_the_processor(mode):
    counts = compare("made-up", mode, cars=30, steps=600, seed=5)
    assert min(counts[end] for end in ["finished", "lost", "stuck"]) > 0 and counts["ghosts"] > 20
    counts = compare("made-up", mode, cars=30, steps=200, seed=6, time_limit_s=5.0, updates=3)
    assert counts["time limit"] > 20


@needs_rom
def test_a_race_too():
    assert compare("sta/easy/2", "SameStep", cars=30, steps=300, seed=7)["states"] > 9000


def own_functions(xp, stack, zeros):
    """The same task for numpy and for torch. The last three speeds of each car are remembered."""
    memory = zeros((30, 3))

    def observation(batch):
        now = batch.speed_m_per_s
        begun, driven = batch.just_begun[:, None], batch.just_driven[:, None]
        memory[:] = xp.where(driven, stack([memory[:, 1], memory[:, 2], now]), memory)
        memory[:] = xp.where(begun, now[:, None], memory)
        return memory

    def reward(batch):
        # Not `0.5 * (batch.steps_in_air > 30)`: numpy makes 64 bits of that, torch 32.
        in_air = (batch.steps_in_air > 30) * batch.speed_m_per_s
        return batch.gained_m * 2 - in_air + batch.observation[:, 0] + batch.reward

    def end(batch):
        return batch.progress_m > 150, batch.step >= 500

    space = gym.spaces.Box(-np.inf, np.inf, (3,), np.float32)
    return {"observation": observation, "observation_space": space, "reward": reward, "end": end}


@pytest.mark.parametrize("mode", MODES)
def test_ones_own_functions(mode):
    ours = own_functions(np, np.column_stack, lambda s: np.zeros(s, np.float32))
    theirs = own_functions(torch, torch.column_stack, lambda s: torch.zeros(s, device="cuda"))
    # Straight on, mostly.
    counts = compare("made-up", mode, cars=30, steps=500, seed=8, hooks=(ours, theirs))
    assert counts["steps"] == 15000


# ---- tensors ----


def test_what_is_handed_out_stays_as_it_is():
    envs = RaceVectorEnv(4, backend="cuda", autoreset_mode="SameStep", time_limit_s=2.0)
    kept = [(x := envs.reset(seed=0)[0], x.clone())]
    for _ in range(60):
        seen, reward, terminated, truncated, infos = envs.step(torch.ones(4, dtype=torch.int64, device="cuda"))
        for x in [seen, reward, terminated, truncated, infos["final_obs"], infos["end"], infos["_end"]]:
            assert x.device.type == "cuda"
            kept.append((x, x.clone()))
        kept.append((x := envs.get("position_m"), x.clone()))
    for x, before in kept:
        assert torch.equal(x, before)
    # With copy=False it is the environment's own memory.
    envs = RaceVectorEnv(4, backend="cuda", copy=False)
    first = envs.reset(seed=0)[0]
    before = first.clone()
    second = envs.step([1, 1, 1, 1])[0]
    assert first.data_ptr() == second.data_ptr() and not torch.equal(first, before)


def test_a_batch_is_of_one_step():
    kept = []

    def reward(batch):
        kept.append((batch, batch.position_m, batch.position_m.clone()))
        return batch.reward

    envs = RaceVectorEnv(2, backend="cuda", reward=reward)
    envs.reset(seed=0)
    for _ in range(9):
        envs.step([1, 1])
    for batch, place, then in kept:
        assert torch.equal(place, then) and batch.position_m is place
        with pytest.raises(RuntimeError, match="speed_m_per_s was not read"):
            _ = batch.speed_m_per_s


def test_what_is_wrong_is_said():
    envs = RaceVectorEnv(3, backend="cuda", reward=lambda batch: np.zeros(3))
    envs.reset(seed=0)
    with pytest.raises(TypeError, match="reward must give torch tensors on cuda:0, not ndarray"):
        envs.step([1, 1, 1])
    space = gym.spaces.Box(-1, 1, (2,), np.float32)
    envs = RaceVectorEnv(3, backend="cuda", observation=lambda b: b.speed_m_per_s, observation_space=space)
    with pytest.raises(ValueError, match=r"the shape \(3,\), but by observation_space it is \(3, 2\)"):
        envs.reset(seed=0)
    envs = RaceVectorEnv(3, backend="cuda", autoreset_mode="Disabled", time_limit_s=0.5)
    envs.reset(seed=0)
    with pytest.raises(ValueError, match="one of everything"):
        envs.step([1, 1])
    with pytest.raises(ValueError, match="3 booleans"):
        envs.reset(options={"reset_mask": torch.tensor([0, 1, 1])})
    with pytest.raises(gym.error.ResetNeeded, match="car 0, 1, 2"):
        for _ in range(20):
            envs.step([1, 1, 1])
    with pytest.raises(ValueError, match="not driven|not ended|not finished"):
        RaceVectorEnv(1, backend="cuda").ghost(0)
    with pytest.raises(ValueError, match="a single car"):
        RaceEnv(backend="cuda")


@pytest.mark.parametrize("action", [9, -1, 2**40])
def test_an_action_that_does_not_exist_is_an_error_soon(action):
    envs = RaceVectorEnv(3, backend="cuda")
    envs.reset(seed=0)
    place = envs.get("position_m")
    envs.step([4, action, 4])
    torch.cuda.synchronize()
    # That car has not moved.
    assert envs.get("episode_decisions").tolist() == [1, 0, 1] and torch.equal(envs.get("position_m")[1], place[1])
    with pytest.raises(ValueError, match="does not exist"):
        envs.step([4, 4, 4])


def test_an_episode_longer_than_its_row_has_no_ghost():
    never = lambda batch: (torch.zeros_like(batch.terminated), torch.zeros_like(batch.truncated))  # noqa: E731
    envs = RaceVectorEnv(1, backend="cuda", end=never, time_limit_s=1.0, stuck_s=1e6)
    envs.reset(seed=0)
    for k in range(40):
        envs.step([4])
        if k == 10:
            assert len(envs.ghost(0, current=True)) > 200
    with pytest.raises(ValueError, match="40 decisions, more than time_limit_s allows"):
        envs.ghost(0, current=True)


# ---- order ----


@pytest.mark.parametrize("mode", ["NextStep", "SameStep"])
def test_the_processor_never_waits(mode, waits_are_errors):
    envs = RaceVectorEnv(16, backend="cuda", autoreset_mode=mode, random_start=5)
    actions = torch.randint(0, 9, (50, 16), device="cuda")
    waits_are_errors.begin()
    envs.reset(seed=0)
    for a in actions:
        envs.step(a)
    waits_are_errors.end()
    assert envs.get("position_m").isfinite().all()


def test_every_stream_has_its_turn():
    """Actions that are ready late, on changing streams: each step has to wait for them, and for the step before on the other stream."""
    n, steps = 512, 60
    cpu = RaceVectorEnv(n, random_start=5)
    gpu = RaceVectorEnv(n, backend="cuda", random_start=5)
    a, b = cpu.reset(seed=1)[0], gpu.reset(seed=1)[0]
    actions = np.random.default_rng(0).integers(0, 9, (steps, n))
    there = torch.as_tensor(actions, device="cuda")
    heavy = torch.rand(1500, 1500, device="cuda")
    streams = [torch.cuda.default_stream(), torch.cuda.Stream(), torch.cuda.Stream()]
    for k in range(steps):
        stream = streams[k // 2 % 3]
        with torch.cuda.stream(stream):
            # Some milliseconds of work before the actions exist.
            late = heavy
            for _ in range(4):
                late = late @ heavy / 750
            late = there[k] + (late.sum() * 0).long()
            b = gpu.step(late)[0]
            del late
        a = cpu.step(actions[k])[0]
        if k % 10 == 9:
            torch.cuda.synchronize()
            np.testing.assert_array_equal(b.cpu().numpy(), a)
    assert (gpu._cars.fingerprints() == cpu._cars.fingerprints()).all()


# ---- the end of a program ----

DRIVES = """
import sys, time, torch, os
from tmds_py import RaceVectorEnv
envs = RaceVectorEnv(4096, backend="cuda", autoreset_mode="SameStep")
envs.reset(seed=0)
a = torch.ones(4096, dtype=torch.int64, device="cuda")
for _ in range(20): envs.step(a)
print("ready", flush=True)
"""


# As the keyboard does it: to everybody in the console, which is this program's own.
CTRL_C = """
import ctypes, threading
# A program that was started by one that ignores Ctrl+C ignores it as well, until it says otherwise.
ctypes.windll.kernel32.SetConsoleCtrlHandler(None, False)
threading.Timer(0.5, lambda: ctypes.windll.kernel32.GenerateConsoleCtrlEvent(0, 0)).start()
"""


@pytest.mark.parametrize("how", ["ends", "raises", "os._exit", "Ctrl+C", "Ctrl+Break", "killed"])
def test_a_program_that_ends_is_gone_at_once(how):
    """Managed memory once took Windows up to 110 s to clear away. There is none any more."""
    windows = sys.platform == "win32"
    if how == "Ctrl+Break" and not windows:
        pytest.skip("a key of Windows")
    last = {
        "ends": "",
        "raises": "raise RuntimeError('as asked')",
        "os._exit": "os._exit(3)",
        "Ctrl+C": (CTRL_C if windows else "") + "while True: envs.step(a)",
    }.get(how, "while True: envs.step(a)")
    flags = 0
    if windows:
        flags = subprocess.CREATE_NEW_PROCESS_GROUP if how == "Ctrl+Break" else subprocess.CREATE_NO_WINDOW
    p = subprocess.Popen(
        [sys.executable, "-c", DRIVES + last], stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=flags
    )
    try:
        if p.stdout.readline().strip() != b"ready":
            p.kill()
            pytest.fail(p.stderr.read().decode(errors="replace")[-2000:])
        if how in ["Ctrl+C", "Ctrl+Break", "killed"]:
            time.sleep(0.5)
        begin = time.time()
        if how == "Ctrl+Break":
            p.send_signal(signal.CTRL_BREAK_EVENT)
        elif how == "Ctrl+C" and not windows:
            p.send_signal(signal.SIGINT)
        elif how == "killed":
            p.kill()
        said = p.communicate(timeout=30)[1]
    finally:
        p.kill()
    assert time.time() - begin < 8
    assert (b"KeyboardInterrupt" in said) == how.startswith("Ctrl")


def test_closing_gives_the_memory_back():
    torch.cuda.synchronize()
    before = torch.cuda.memory_allocated()
    envs = RaceVectorEnv(1000, backend="cuda")
    envs.reset(seed=0)
    assert torch.cuda.memory_allocated() > before + 2_000_000
    envs.close()
    assert torch.cuda.memory_allocated() <= before


def test_a_difference_is_found(monkeypatch):
    """The comparison itself: one bit of one car, and one reward."""
    from tmds_py.cuda import CudaCars

    decide, calls = CudaCars.decide, []

    def spoiled(self, *args):
        decide(self, *args)
        calls.append(0)
        if len(calls) == 50:
            self._cars[3, 40] ^= 1

    monkeypatch.setattr(CudaCars, "decide", spoiled)
    with pytest.raises(Different, match="step 49: car 3"):
        compare("made-up", "SameStep", cars=10, steps=60)
