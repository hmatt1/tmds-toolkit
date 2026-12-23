"""The package as Gymnasium and a user's script see it. Without the game; with TMDS_ROM set, a race too. Run with gymnasium 1.4.0."""

import os

import gymnasium as gym
import numpy as np
import pytest
from gymnasium.utils.env_checker import check_env, data_equivalence
from gymnasium.vector import AutoresetMode, SyncVectorEnv

import tmds_py
from tmds_py import ACTIONS, END, Buttons, RaceVectorEnv, Sim

needs_rom = pytest.mark.skipif(not os.environ.get("TMDS_ROM"), reason="needs TMDS_ROM")
TRACKS = ["tmds/MadeUp-v1", pytest.param("tmds/Race-v1", marks=needs_rom)]


def follow(seen):
    """Steers towards the line 20 m ahead, slower where it bends: as in tests/task.rs."""
    forward, left = seen[:, 35], seen[:, 36]
    steer = np.where((left > 0.08 * abs(forward)) | (forward < 0), 0, np.where(left < -0.08 * abs(forward), 2, 1))
    wanted = 38.0 - 45.0 * abs(seen[:, 42])
    speed = seen[:, 0] * 50
    return steer + np.where(speed > wanted + 4, 6, np.where(speed > wanted, 3, 0))


# ---- Gymnasium's own checks ----


@pytest.mark.parametrize("name", TRACKS)
@pytest.mark.filterwarnings("error::UserWarning")
def test_gymnasium_accepts_the_single_environment(name):
    env = gym.make(name)
    check_env(env.unwrapped)
    env.close()


@pytest.mark.parametrize("name", TRACKS)
@pytest.mark.parametrize("mode", list(AutoresetMode))
def test_the_vector_is_that_many_single_environments(name, mode):
    """Against Gymnasium's own vector of single environments: spaces, metadata, and everything that comes out of 700 steps."""
    n = 7
    ours = gym.make_vec(name, num_envs=n, random_start=5, autoreset_mode=mode)
    theirs = SyncVectorEnv([lambda: gym.make(name, random_start=5)] * n, autoreset_mode=mode)
    assert type(ours.unwrapped) is RaceVectorEnv
    assert ours.metadata["autoreset_mode"] == theirs.metadata["autoreset_mode"]
    for space in ["observation_space", "action_space", "single_observation_space", "single_action_space"]:
        assert getattr(ours, space) == getattr(theirs, space)
    a, b = ours.reset(seed=3)[0], theirs.reset(seed=3)[0]
    np.testing.assert_array_equal(a, b)
    rng = np.random.default_rng(1)
    ended = 0
    for _ in range(700):
        actions = np.where(np.arange(n) < 4, follow(a), rng.integers(0, 9, n))
        x, y = ours.step(actions), theirs.step(actions)
        for mine, other in zip(x[:4], y[:4], strict=True):
            np.testing.assert_array_equal(mine, other)
            assert mine.dtype == other.dtype or mine.dtype == np.float32
        over = x[2] | x[3]
        if mode is AutoresetMode.SAME_STEP and over.any():
            for i in np.flatnonzero(over):
                np.testing.assert_array_equal(x[4]["final_obs"][i], y[4]["final_obs"][i])
            assert data_equivalence(x[4]["final_info"]["end"][over], y[4]["final_info"]["end"][over])
        a = x[0]
        ended += over.sum()
        if mode is AutoresetMode.DISABLED and over.any():
            a = ours.reset(options={"reset_mask": over})[0]
            np.testing.assert_array_equal(a, theirs.reset(options={"reset_mask": over})[0])
    assert ended >= 7
    ours.close()
    theirs.close()


@pytest.mark.parametrize("mode", list(AutoresetMode))
def test_gymnasiums_wrappers_work(mode):
    envs = gym.make_vec("tmds/MadeUp-v1", num_envs=4, autoreset_mode=mode)
    envs = gym.wrappers.vector.RecordEpisodeStatistics(envs)
    seen, _ = envs.reset(seed=1)
    lengths, returns = [], []
    for _ in range(900):
        seen, _, terminated, truncated, infos = envs.step(follow(seen))
        if "episode" in infos:
            lengths += list(infos["episode"]["l"][infos["_episode"]])
            returns += list(infos["episode"]["r"][infos["_episode"]])
        if mode is AutoresetMode.DISABLED and (terminated | truncated).any():
            seen, _ = envs.reset(options={"reset_mask": terminated | truncated})
    # All drive alike, and all finish: the way made good, and 10.
    assert len(lengths) >= 4 and len(set(lengths)) == 1
    finish = envs.unwrapped.line()[1][-1][0]
    np.testing.assert_allclose(returns, finish * 0.1 + 10, atol=0.2)


# ---- seeds, arrays ----


def test_seeds():
    def drive(seed):
        envs = RaceVectorEnv(5, random_start=10)
        first = envs.reset(seed=seed)[0]
        return first, envs.step(np.ones(5, int))[0]

    for a, b in zip(drive(1), drive(1), strict=True):
        np.testing.assert_array_equal(a, b)
    assert not np.array_equal(drive(1)[0], drive(9)[0])
    assert not np.array_equal(drive(None)[0], drive(None)[0])


def test_arrays_are_copies_unless_asked_otherwise():
    for copy in [True, False]:
        envs = RaceVectorEnv(3, copy=copy)
        a = envs.reset(seed=0)[0]
        before = a.copy()
        b = envs.step([1, 1, 1])[0]
        assert np.shares_memory(a, b) != copy
        assert np.array_equal(a, before) == copy


# ---- one's own task ----


def test_ones_own_observation_reward_and_end():
    calls = []

    def observation(batch):
        return np.column_stack([batch.speed_m_per_s, batch.position_m])

    def reward(batch):
        calls.append(batch.gained_m.shape)
        return batch.speed_m_per_s * 2 + batch.reward

    def end(batch):
        return batch.progress_m > 60, batch.step >= 400

    space = gym.spaces.Box(-np.inf, np.inf, (4,), np.float32)
    envs = RaceVectorEnv(
        6, observation=observation, observation_space=space, reward=reward, end=end, autoreset_mode="SameStep"
    )
    seen, _ = envs.reset(seed=0)
    assert seen.shape == (6, 4) and envs.observation_space.contains(seen)
    steps = 0
    while steps < 400:
        steps += 1
        seen, rewards, terminated, truncated, infos = envs.step([1, 1, 1, 4, 4, 4])
        if terminated.any():
            break
        np.testing.assert_allclose(rewards, seen[:, 0] * 2 + envs.get("gained_m") * 0.1, rtol=1e-5)
    # Once for each step, for all cars together.
    assert calls == [(6,)] * steps
    assert list(terminated) == [True] * 3 + [False] * 3 and not truncated.any()
    assert (infos["progress_m"][:3] > 60).all() and infos["final_obs"][0][0] > 5 > seen[0][0]
    # Such an episode is a ghost, too.
    assert len(envs.ghost(0)) > 1000
    with pytest.raises(AttributeError, match="position_m"):
        _ = envs._batch().position


def test_ones_own_actions():
    envs = RaceVectorEnv(1, actions=[Buttons.ACCELERATE, Buttons.ACCELERATE | Buttons.BRAKE, Buttons.RESPAWN])
    assert envs.single_action_space == gym.spaces.Discrete(3)
    envs.reset(seed=0)
    envs.step([0])
    with pytest.raises(ValueError, match="action 3"):
        envs.step([3])
    with pytest.raises(ValueError, match="together"):
        RaceVectorEnv(1, actions=[Buttons.LEFT | Buttons.RIGHT])


def test_what_is_wrong_is_said(monkeypatch):
    monkeypatch.delenv("TMDS_ROM", raising=False)
    for match, kwargs in {
        "your own ROM": {"track": "sta/easy/0"},
        'no track "x"': {"track": "x", "rom": __file__},
        "backend": {"backend": "gpu"},
        "belong together": {"observation": len},
        "none of bronze": {"line": "platinum"},
        "does not reach the finish": {"line": [[160, 0, 96], [160, 0, 160]]},
    }.items():
        with pytest.raises(ValueError, match=match):
            RaceVectorEnv(1, **kwargs)
    with pytest.raises(gym.error.ResetNeeded):
        RaceVectorEnv(1).step([0])


# ---- ghosts ----


def test_a_ghost_of_an_episode(tmp_path):
    envs = RaceVectorEnv(2, autoreset_mode="SameStep")
    seen, _ = envs.reset(seed=0)
    with pytest.raises(ValueError, match="not ended an episode"):
        envs.ghost(0)
    terminated = np.zeros(2, bool)
    while not terminated.any():
        seen, _, terminated, _, infos = envs.step(follow(seen))
    assert END[infos["end"][0]] == "finished"
    envs.step([0, 0])
    envs.save_ghost(tmp_path / "a.ghost", 0, name="Agent", skin=3)
    file = (tmp_path / "a.ghost").read_bytes()
    # The game's header: version 4 and the finish time, seconds x 4096.
    version, time = np.frombuffer(file[:8], "<u4")
    assert version == 4 and time / 4096 == infos["finish_time_s"][0]
    assert b"\xffTMDSg\r\n" in file and b"Agent" in file


# ---- plain cars ----


def test_sim():
    sim = Sim("made-up", 50)
    np.testing.assert_array_equal(sim.get("race_time_s"), 3)
    held = np.where(np.arange(50) % 2, Buttons.ACCELERATE, Buttons.NONE)
    # The countdown takes 181 updates.
    sim.step(held, 181)
    assert sim.get("started").all() and not sim.get("speed_m_per_s").max() > 0.1
    saved, other, words = sim.save(), sim.copy(), sim.state()
    first = sim.step(held, 120)
    assert (sim.get("kmh")[1::2] > 50).all() and set(first) >= {"checkpoints", "put_back", "finish_time_s"}
    after = sim.state()
    # Three ways back, and each goes on alike.
    sim.restore(saved)
    np.testing.assert_array_equal(sim.state(), words)
    other.step(held, 120)
    np.testing.assert_array_equal(other.state(), after)
    sim.reset()
    sim.set_state(words[::-1], np.arange(50)[::-1])
    for _ in range(120):
        sim.step(held)
    np.testing.assert_array_equal(sim.state(), after)
    # One car for itself.
    sim.set_state(words[0], 7)
    sim.reset([3, 4])
    assert sim.get("race_time_s")[3] == 3 and sim.get("speed_m_per_s")[7] < 0.1 < sim.get("speed_m_per_s")[5]


def test_sim_refuses_what_cannot_be():
    sim = Sim("made-up", 2)
    before = sim.state()
    with pytest.raises(ValueError, match="car 1: buttons"):
        sim.step([0, 0x30])
    broken = before.copy()
    # The row to repair is 0 to 3.
    broken[1, 22] = 5
    with pytest.raises(ValueError, match="car 1"):
        sim.set_state(broken)
    with pytest.raises(IndexError):
        sim.set_state(before[0], 2)
    with pytest.raises(ValueError, match="saved from"):
        sim.restore(Sim("made-up", 2).save())
    np.testing.assert_array_equal(sim.state(), before)


def test_every_field_can_be_read():
    envs = RaceVectorEnv(4)
    envs.reset(seed=0)
    for name in tmds_py.Batch.FIELDS:
        assert len(envs.get(name)) == 4, name
    assert envs.get("position_m").shape == (4, 3) and envs.get("wheels_touch").dtype == bool
    assert len(ACTIONS) == 9


@needs_rom
def test_the_visitors_own_race():
    envs = gym.make_vec("tmds/Race-v1", num_envs=8, track="ral/easy/1", autoreset_mode="SameStep")
    points, counts = envs.unwrapped.line()
    assert counts[-1][2] == "finish" and len(points) > counts[-1][0]
    envs.reset(seed=0)
    for _ in range(100):
        envs.step(np.ones(8, int))
    assert (envs.unwrapped.get("progress_m") > 10).all()
    # A platform track has no medals, but cars can drive there.
    assert Sim("pla/easy/0", 2).get("position_m").shape == (2, 3)
