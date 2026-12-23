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

import tmds_py
from tmds_py import RaceEnv, ends, make, pays, sees, starts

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
    counts = compare("made-up", mode, cars=30, steps=500, seed=5)
    assert min(counts[end] for end in ["finished", "stuck", "off_track"]) > 0 and counts["ghosts"] > 20
    counts = compare("made-up", mode, cars=30, steps=200, seed=6, ends=[ends.time_limit(5)], decision_steps=3)
    assert counts["time_limit"] > 20


@pytest.mark.parametrize("preset", ["tmds/Beginner-v1", "tmds/SensorsOnly-v1", "tmds/KnowsEverything-v1"])
def test_the_ready_made_ones_are_the_same(preset):
    usual = tmds_py.PRESETS[preset]
    task = {k: getattr(usual, k) for k in ["sees", "critic_sees", "pays", "ends", "starts"]}
    compare("made-up", "SameStep", cars=20, steps=200, seed=4, flat=False, what=preset, **task)


def test_within_a_run_it_is_the_same():
    envs = make(num_envs=1, starts=starts.countdown(0))
    envs.reset(seed=0)
    for _ in range(60):
        envs.step([1])
    run = starts.run(envs.ghost(0, current=True), at_s=3, vary_s=2)
    assert compare("made-up", "SameStep", cars=20, steps=150, seed=3, starts=run)["ghosts"] > 5


@needs_rom
def test_a_race_too():
    assert compare("sta/easy/2", "SameStep", cars=30, steps=300, seed=7)["states"] > 9000


def own_parts(xp):
    """The same for numpy and for torch."""

    @sees.part(shape=(3,))
    def slip(cars):
        # Not the sum of the three: numpy and torch round sums differently.
        sideways = cars.velocity_m_per_s[:, 0] * cars.left[:, 0]
        return xp.stack([sideways, cars.speed_m_per_s, cars.just_begun * cars.speed_m_per_s], 1)

    @pays.part(weight=0.5)
    def flies(cars):
        # Not `0.5 * (cars.steps_in_air > 30)`: numpy makes 64 bits of that, torch 32.
        return (cars.steps_in_air > 30) * cars.speed_m_per_s + cars.paid["closer"]

    @ends.part
    def far(cars):
        return cars.left_m < 250

    @ends.part(cut=True)
    def enough(cars):
        return cars.try_s > 20

    return {"sees": [slip(last=2), "car"], "pays": ["closer", flies], "ends": ["stuck", far, enough]}


@pytest.mark.parametrize("mode", MODES)
def test_ones_own_parts(mode):
    counts = compare("made-up", mode, cars=30, steps=400, seed=8, own=(own_parts(np), own_parts(torch)))
    assert counts["own"] > 10 and counts["stuck"] > 0


def test_the_fair_test_is_the_same():
    from test_envs import same

    tables = []
    for backend in ["cpu", "cuda"]:
        envs = make(num_envs=2, backend=backend, ends=[ends.time_limit(12), ends.stuck(3)])
        table = envs.test(
            lambda seen: 1 - (seen["compass"][:, 1] > 0.1) * 1 + (seen["compass"][:, 1] < -0.1) * 1, tries=30
        )
        tables.append({**table.results[0], **table.results[0]["others"], "ghost": table.ghost or b""})
    del tables[0]["others"], tables[1]["others"]
    same(*tables)


# ---- a recorded graph ----


@pytest.mark.parametrize("mode", ["NextStep", "SameStep"])
def test_a_decision_can_be_recorded(mode):
    """`core.decide()` with a network and a choice at random before it, recorded once and played again, against an ordinary environment that
    gets the same actions."""
    n = 64
    task = {
        "num_envs": n,
        "backend": "cuda",
        "flat": True,
        "autoreset_mode": mode,
        "sees": [sees.car(last=2), sees.compass(), sees.lidar(rays=5), own_parts(torch)["sees"][0]],
        "critic_sees": ["left"],
        "ends": [ends.time_limit(8), ends.off_track(2)],
    }
    recorded, plain = make(**task), make(**task)
    core = recorded.core
    recorded.reset(seed=3)
    plain.reset(seed=3)
    net = torch.nn.Linear(core.seen.shape[1], 9).to("cuda")

    def decision():
        with torch.no_grad():
            core.actions.copy_(torch.multinomial(torch.softmax(net(core.seen), 1), 1)[:, 0])
        core.decide()

    # PyTorch's own libraries start when they are first used, and that must not be while recording.
    with torch.no_grad():
        torch.multinomial(torch.softmax(net(core.seen), 1), 1)
    recorded.check()
    torch.cuda.synchronize()
    graph = torch.cuda.CUDAGraph()
    with torch.cuda.graph(graph):
        decision()
    ended = 0
    for k in range(400):
        graph.replay()
        seen, reward, terminated, truncated, infos = plain.step(core.actions)
        for what, a, b in [
            ("seen", core.seen, seen),
            ("reward", core.reward, reward),
            ("terminated", core.terminated, terminated),
            ("truncated", core.truncated, truncated),
            ("last seen", core.final_obs, infos["final_obs"]),
            ("critic", core.critic, infos["critic"]),
            ("paid", core.paid[:, 0], infos["paid"]["closer"]),
        ]:
            assert torch.equal(a, b), (k, what)
        ended += int((terminated | truncated).sum())
    assert ended > n and (recorded._cars.fingerprints() == plain._cars.fingerprints()).all()
    assert len(recorded.ghost(0)) > 300
    # An action that does not exist is noted while playing, and said by `check`.
    fixed = torch.cuda.CUDAGraph()
    with torch.cuda.graph(fixed):
        core.decide()
    core.actions[...] = 1
    fixed.replay()
    torch.cuda.synchronize()
    recorded.check()
    core.actions[7] = 9
    fixed.replay()
    torch.cuda.synchronize()
    with pytest.raises(ValueError, match="does not exist"):
        recorded.check()


# ---- tensors ----


def test_what_is_handed_out_stays_as_it_is():
    envs = make(num_envs=4, backend="cuda", flat=True, autoreset_mode="SameStep", ends=[ends.time_limit(2)])
    kept = [(x := envs.reset(seed=0)[0], x.clone())]
    for _ in range(60):
        seen, reward, terminated, truncated, infos = envs.step(torch.ones(4, dtype=torch.int64, device="cuda"))
        for x in [seen, reward, terminated, truncated, *(infos[k] for k in ["final_obs", "end", "_end", "took_s"])]:
            assert x.device.type == "cuda"
            kept.append((x, x.clone()))
        kept.append((x := envs.get("position_m"), x.clone()))
    for x, before in kept:
        assert torch.equal(x, before)
    # With copy=False it is the environment's own memory.
    envs = make(num_envs=4, backend="cuda", flat=True, copy=False)
    first = envs.reset(seed=0)[0]
    before = first.clone()
    second = envs.step([1, 1, 1, 1])[0]
    assert first.data_ptr() == second.data_ptr() and not torch.equal(first, before)


def test_a_batch_is_of_one_step():
    kept = []

    @pays.part
    def watch(cars):
        kept.append((cars, cars.position_m, cars.position_m.clone()))
        return cars.speed_m_per_s

    envs = make(num_envs=2, backend="cuda", pays=[watch])
    envs.reset(seed=0)
    for _ in range(9):
        envs.step([1, 1])
    for batch, place, then in kept:
        assert torch.equal(place, then) and batch.position_m is place
        with pytest.raises(RuntimeError, match="velocity_m_per_s was not read"):
            _ = batch.velocity_m_per_s


def test_what_is_wrong_is_said():
    @pays.part
    def lost(cars):
        return np.zeros(3)

    envs = make(num_envs=3, backend="cuda", pays=[lost])
    envs.reset(seed=0)
    with pytest.raises(TypeError, match="pays.lost must give torch tensors on cuda:0, not ndarray"):
        envs.step([1, 1, 1])
    envs = make(num_envs=3, backend="cuda", sees=[sees.part(shape=(2,))(lambda cars: cars.speed_m_per_s)])
    with pytest.raises(ValueError, match=r"the shape \(3,\), but it was said to be \(3, 2\)"):
        envs.reset(seed=0)
    envs = make(
        num_envs=3, backend="cuda", autoreset_mode="Disabled", ends=[ends.time_limit(0.5)], starts=starts.countdown(0)
    )
    envs.reset(seed=0)
    with pytest.raises(ValueError, match="for each of 3 cars"):
        envs.step([1, 1])
    with pytest.raises(ValueError, match="3 booleans"):
        envs.reset(options={"reset_mask": torch.tensor([0, 1, 1])})
    with pytest.raises(gym.error.ResetNeeded, match="car 0, 1, 2"):
        for _ in range(20):
            envs.step([1, 1, 1])
    with pytest.raises(ValueError, match="not driven|not ended|not finished"):
        make(num_envs=1, backend="cuda").ghost(0)
    with pytest.raises(ValueError, match="a single car"):
        RaceEnv(backend="cuda")


@pytest.mark.parametrize("action", [9, -1, 2**40])
def test_an_action_that_does_not_exist_is_an_error_soon(action):
    envs = make(num_envs=3, backend="cuda")
    envs.reset(seed=0)
    place = envs.get("position_m")
    envs.step([4, action, 4])
    torch.cuda.synchronize()
    # That car has not moved.
    now = envs._cars.get
    assert now("decisions").tolist() == [1, 0, 1] and torch.equal(now("position_m")[1], place[1])
    with pytest.raises(ValueError, match="does not exist"):
        envs.step([4, 4, 4])


def test_a_try_longer_than_its_row_has_no_ghost():
    envs = make(num_envs=1, backend="cuda", ends=[ends.time_limit(1)], starts=starts.countdown(0))
    envs.reset(seed=0)
    for k in range(40):
        # Past `step`, which would begin anew.
        envs.core.actions[...] = k % 2
        envs.core.over[...] = False
        envs.core.decide()
        if k == 10:
            assert len(envs.ghost(0, current=True)) > 200
    with pytest.raises(ValueError, match="longer than its time limit"):
        envs.ghost(0, current=True)


# ---- order ----


@pytest.mark.parametrize("mode", ["NextStep", "SameStep"])
def test_the_processor_never_waits(mode, waits_are_errors):
    envs = make(
        num_envs=16,
        backend="cuda",
        autoreset_mode=mode,
        sees=list(sees),
        critic_sees=[sees.car(last=3)],
        pays=list(pays),
        ends=list(ends),
    )
    actions = torch.randint(0, 9, (50, 16), device="cuda")
    rows = torch.tensor([[0, 1], [2, 3]], device="cuda")
    waits_are_errors.begin()
    envs.reset(seed=0)
    for a in actions:
        envs.step(a)
    envs.clone(*rows, new_chance=True)
    waits_are_errors.end()
    assert envs.get("position_m").isfinite().all()


def test_every_stream_has_its_turn():
    """Actions that are ready late, on changing streams: each step has to wait for them, and for the step before on the other stream."""
    n, steps = 512, 60
    cpu = make(num_envs=n, flat=True)
    gpu = make(num_envs=n, flat=True, backend="cuda")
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
from tmds_py import make
envs = make(num_envs=4096, backend="cuda", autoreset_mode="SameStep")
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
    envs = make(num_envs=1000, backend="cuda")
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
