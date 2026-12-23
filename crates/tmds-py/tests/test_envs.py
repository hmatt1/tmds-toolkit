"""The package as Gymnasium and a user's script see it. Without the game; with TMDS_ROM set, a race too. Run with gymnasium 1.4.0."""

import os
import tomllib
import warnings

import gymnasium as gym
import numpy as np
import pytest
from compare_cuda import follow
from gymnasium.utils.env_checker import check_env
from gymnasium.vector import AutoresetMode, SyncVectorEnv

import tmds_py
from tmds_py import ACTIONS, ENDS, PRESETS, Batch, Buttons, RaceVectorEnv, Sim, Tracks, ends, make, pays, sees, starts

needs_rom = pytest.mark.skipif(not os.environ.get("TMDS_ROM"), reason="needs TMDS_ROM")
MODES = list(AutoresetMode)


@sees.part(shape=())
def advice(cars):
    """The action of a driver who goes by the distances: he finishes the made-up track."""
    return follow(cars._cars, 18.0)


def same(a, b):
    """Dictionaries of arrays, or arrays, bit for bit."""
    if isinstance(a, dict):
        assert list(a) == list(b)
        for name in a:
            same(a[name], b[name])
    else:
        np.testing.assert_array_equal(a, b)


def rows(seen, which):
    return {name: rows(v, which) for name, v in seen.items()} if isinstance(seen, dict) else seen[which]


# ---- Gymnasium's own checks ----


@pytest.mark.parametrize("name", PRESETS)
@pytest.mark.filterwarnings("error::UserWarning")
def test_gymnasium_accepts_the_single_environment(name):
    env = gym.make(name)
    check_env(env.unwrapped)
    env.close()


@pytest.mark.parametrize("flat", [False, True])
@pytest.mark.parametrize("mode", MODES)
def test_the_vector_is_that_many_single_environments(flat, mode):
    """Against Gymnasium's own vector of single environments: spaces, metadata, and everything that comes out of 500 steps."""
    n = 6
    kwargs = {
        "sees": [sees.car(last=3), sees.compass(), sees.lidar(rays=5), sees.pressed()],
        "critic_sees": ["left"],
        "ends": [ends.stuck(3), ends.time_limit(9)],
        "flat": flat,
    }
    ours = gym.make_vec("tmds/Beginner-v1", num_envs=n, autoreset_mode=mode, **kwargs)
    theirs = SyncVectorEnv([lambda: gym.make("tmds/Beginner-v1", **kwargs)] * n, autoreset_mode=mode)
    assert type(ours.unwrapped) is RaceVectorEnv
    assert ours.metadata["autoreset_mode"] == theirs.metadata["autoreset_mode"]
    for space in ["observation_space", "action_space", "single_observation_space", "single_action_space"]:
        assert getattr(ours, space) == getattr(theirs, space)
    a, b = ours.reset(seed=3), theirs.reset(seed=3)
    same(a[0], b[0])
    same(a[1]["critic"] if flat else a[1]["critic"]["left"], b[1]["critic"] if flat else b[1]["critic"]["left"])
    rng = np.random.default_rng(1)
    held = np.zeros(n, int)
    ended = 0
    for k in range(500):
        held = np.where(rng.random(n) < 0.1, rng.integers(0, 9, n), held)
        actions = np.where(np.arange(n) < 2, 1, np.where(np.arange(n) < 4, held, 4))
        x, y = ours.step(actions), theirs.step(actions)
        for mine, other in zip(x[:4], y[:4], strict=True):
            same(mine, other)
        assert x[1].dtype == np.float32
        over = x[2] | x[3]
        if mode is not AutoresetMode.NEXT_STEP or k == 0:
            same(x[4]["paid"]["closer"][~over], y[4]["paid"]["closer"][~over])
        if over.any():
            infos = (x[4]["final_info"], y[4]["final_info"]) if mode is AutoresetMode.SAME_STEP else (x[4], y[4])
            for name in ["end", "left_m", "finish_time_s", "try_s", "began"]:
                same(infos[0][name][over], infos[1][name][over].astype(infos[0][name].dtype))
            same(infos[0]["earned"]["closer"][over], infos[1]["earned"]["closer"][over].astype(np.float32))
        if mode is AutoresetMode.SAME_STEP:
            for i in np.flatnonzero(over):
                same(rows(x[4]["final_obs"], i), y[4]["final_obs"][i])
        ended += over.sum()
        if mode is AutoresetMode.DISABLED and over.any():
            same(
                ours.reset(options={"reset_mask": over})[0],
                theirs.reset(options={"reset_mask": over})[0],
            )
    assert ended >= 7
    ours.close()
    theirs.close()


@pytest.mark.parametrize("mode", MODES)
def test_gymnasiums_wrappers_work(mode):
    envs = gym.make_vec("tmds/Beginner-v1", num_envs=4, autoreset_mode=mode, starts=starts.countdown(0))
    envs = gym.wrappers.vector.RecordEpisodeStatistics(envs)
    seen, _ = envs.reset(seed=1)
    lengths, returns = [], []
    for _ in range(300):
        seen, _, terminated, truncated, infos = envs.step(np.ones(4, int))
        if "episode" in infos:
            over = infos["_episode"]
            lengths += list(infos["episode"]["l"][over])
            returns += list(infos["episode"]["r"][over])
            # Our own sums say the same.
            earned = infos["earned"]
            np.testing.assert_allclose(returns[-1], earned["closer"][over][0] + earned["finish"][over][0], rtol=1e-3)
        if mode is AutoresetMode.DISABLED and (terminated | truncated).any():
            seen, _ = envs.reset(options={"reset_mask": terminated | truncated})
    # All drive alike.
    assert len(lengths) >= 4 and len(set(lengths)) == 1 and len(set(returns)) == 1
    listed = gym.wrappers.vector.DictInfoToList(gym.make_vec("tmds/Beginner-v1", num_envs=2))
    listed.reset(seed=0)
    assert listed.step(np.ones(2, int))[4][1]["paid"]["closer"] != 0


# ---- what is picked ----


def test_the_parts_are_what_was_picked():
    envs = make(num_envs=5, sees=["lidar", sees.car(last=2), "compass"], critic_sees=[sees.everything()])
    seen, infos = envs.reset(seed=0)
    # In the catalogue's order, whatever was written first.
    assert {k: v.shape for k, v in seen.items()} == {"car": (5, 2, 20), "compass": (5, 4), "lidar": (5, 4, 16, 1)}
    assert envs.observation_space.contains(seen) and list(infos["critic"]) == ["everything"]
    before = seen["car"]
    seen = envs.step([1] * 5)[0]
    # The newest first; at the begin of a try all are the first one.
    np.testing.assert_array_equal(before[:, 0], before[:, 1])
    np.testing.assert_array_equal(seen["car"][:, 1], before[:, 0])
    assert not np.array_equal(seen["car"][:, 0], before[:, 0])

    flat = make(num_envs=5, sees=["lidar", sees.car(last=2), "compass"], flat=True)
    row = flat.reset(seed=0)[0]
    assert row.shape == (5, 40 + 4 + 64) and [s.name for s in flat.layout] == ["car", "compass", "lidar"]
    same(flat.layout.split(flat.step([1] * 5)[0]), seen)


def test_every_part_is_there_and_tells_what_it_is():
    for group in [sees, pays, ends]:
        assert all(p.what and p.name in str(group) for p in group)
        for p in group:
            assert getattr(group, p.name) == p and p() == p
    assert not sees.everything.honest and not sees.left.honest and sees.lidar.honest
    envs = make(num_envs=3, sees=list(sees), pays=list(pays), ends=list(ends))
    seen, _ = envs.reset(seed=0)
    for _ in range(50):
        seen, reward, _, _, infos = envs.step([1, 0, 4])
        assert envs.observation_space.contains(seen)
        total = np.zeros(3, np.float32)
        for given in infos["paid"].values():
            total += given
        np.testing.assert_array_equal(reward, total)
    assert list(infos["paid"]) == [p.name for p in pays]
    assert infos["paid"]["time"][0] < 0 < infos["paid"]["speed"][0]


def test_more_from_the_lidar():
    envs = make(num_envs=2, sees=[sees.lidar(rays=7, heights=1, slope=1, surface=1, low=-1, high=-1)])
    seen = envs.reset(seed=0)[0]["lidar"]
    assert seen.shape == (2, 1, 7, 3)
    # Straight down in front: the road, near, and flat.
    assert (seen[:, 0, 3, 0] > 0.9).all() and (seen[:, 0, 3, 1] > 0.99).all()


def test_a_decision_can_be_one_step_and_time_is_in_seconds():
    short, long = make(num_envs=2, decision_steps=1), make(num_envs=2, decision_steps=8)
    for envs, steps in [(short, 1), (long, 8)]:
        envs.reset(seed=0)
        infos = envs.step([1, 1])[4]
        np.testing.assert_allclose(infos["took_s"], steps / 59.826, rtol=1e-4)
    # The same seconds, so other discounts.
    assert short.gamma > long.gamma
    np.testing.assert_allclose(short.decision_s / (1 - short.gamma), 7)
    np.testing.assert_allclose(long.decision_s / (1 - long.gamma), 7)


@pytest.mark.parametrize(
    ("what", "error", "says"),
    [
        (lambda: make("tmds/Beginer-v1"), ValueError, 'did you mean "tmds/Beginner-v1"'),
        (lambda: make(sees=["lidr"]), ValueError, 'no sense "lidr"; did you mean "lidar"'),
        (lambda: sees.ladar(), AttributeError, 'did you mean "lidar"'),
        (lambda: sees.lidar(ray=3), ValueError, 'did you mean "rays"'),
        (lambda: make(sees=[sees.lidar(rays=2.5)]), ValueError, "whole number from 1 to 256"),
        (lambda: make(sees=[pays.closer()]), ValueError, "belongs to pays"),
        (lambda: make(sees=["car", "car"]), ValueError, "twice"),
        (lambda: make(sees=[]), ValueError, "has to see something"),
        (lambda: make(sees=[len]), TypeError, "@sees.part"),
        (lambda: sees.car(last=0), ValueError, "from 1 to 64"),
        (lambda: make(ends=[ends.stuck(-1)]), ValueError, "above 0"),
        (lambda: make(actions=[Buttons.LEFT | Buttons.RIGHT]), ValueError, "together"),
        (lambda: make(look_ahead_s=0.01), ValueError, "longer than a decision"),
        (lambda: make(tracks="Stadium *"), ValueError, "milestone A7"),
        (lambda: make(tracks=["Stadium B1", "Stadium B2"]), ValueError, "milestone A7"),
        (lambda: make(tracks="Stadium B1"), ValueError, "your own ROM"),
        (lambda: make(tracks="x", rom=__file__), ValueError, 'no track "x"'),
        (lambda: make(backend="gpu"), ValueError, "no backend"),
        (lambda: make(starts=0.7), TypeError, "starts.countdown"),
        (lambda: starts.anywhere(), NotImplementedError, "A7"),
    ],
)
def test_an_error_says_what_to_do(monkeypatch, what, error, says):
    monkeypatch.delenv("TMDS_ROM", raising=False)
    with pytest.raises(error, match=says.replace("*", r"\*").replace("(", r"\(")):
        what()


def test_advice():
    for kwargs, says in [
        ({"pays": ["speed"]}, "circles"),
        ({"pays": ["time"]}, "end the try quickly"),
        ({"actions": [*ACTIONS, Buttons.RESPAWN]}, "RESPAWN"),
    ]:
        with pytest.warns(UserWarning, match=says):
            make(num_envs=1, **kwargs)


# ---- as a file ----


def test_a_file_is_the_same_again(tmp_path):
    envs = make(
        "tmds/SensorsOnly-v1",
        num_envs=6,
        sees=[sees.lidar(rays=9, last=2), sees.car()],
        pays=[pays.closer(per_m=0.05), pays.crash(-0.25)],
        starts=starts.countdown(0.4),
        actions=[*ACTIONS, Buttons.ACCELERATE | Buttons.DOWN],
        decision_steps=3,
        seed=11,
    )
    envs.save(tmp_path / "a.toml")
    again = make(tmp_path / "a.toml", num_envs=6)
    assert again.task == envs.task
    same(envs.reset()[0], again.reset()[0])
    for a in [0, 1, 9, 9]:
        same(envs.step([a] * 6)[:2][1], again.step([a] * 6)[:2][1])
    # All settings are in it, also those left alone, the versions, and the track's fingerprint.
    told = tomllib.loads((tmp_path / "a.toml").read_text())
    assert told["sees"][0]["far_m"] == 80 and told["kit_version"] == tmds_py.KIT_VERSION
    assert told["track"] == {"name": "made-up", "fingerprint": envs.track["fingerprint"], "test": 0.0}
    # Written with other words, or for another track.
    text = (tmp_path / "a.toml").read_text()
    for old, new, says in [
        ('name = "lidar"', 'name = "lidr"', 'did you mean "lidar"'),
        ("rays = 9", "ray = 9", 'did you mean "rays"'),
        ("flat =", "flatt =", 'did you mean "flat"'),
        ('"ACCELERATE"', '"GAS"', "no button"),
        (envs.track["fingerprint"], "00", "another made-up"),
        ("decision_steps = 3", "decision_steps = ", "line"),
    ]:
        assert old in text
        (tmp_path / "b.toml").write_text(text.replace(old, new))
        with pytest.raises(ValueError, match=says):
            make(tmp_path / "b.toml")
    (tmp_path / "b.toml").write_text(text.replace("kit_version = 1", "kit_version = 0"))
    with pytest.warns(UserWarning, match="may give other numbers"):
        make(tmp_path / "b.toml")
    # Little is enough.
    (tmp_path / "c.toml").write_text('preset = "tmds/KnowsEverything-v1"\n[[pays]]\nname = "finish"\npoints = 3\n')
    c = make(tmp_path / "c.toml", num_envs=1).task
    assert c.sees == PRESETS["tmds/KnowsEverything-v1"].sees and c.pays == (pays.finish(3),)


# ---- seeds, arrays ----


def test_seeds():
    def drive(seed, own=None):
        envs = make(num_envs=5, flat=True, seed=own)
        first = envs.reset(seed=seed)[0]
        return first, envs.step(np.ones(5, int))[0]

    for a, b in zip(drive(1), drive(1), strict=True):
        np.testing.assert_array_equal(a, b)
    assert not np.array_equal(drive(1)[0], drive(9)[0])
    assert not np.array_equal(drive(None)[0], drive(None)[0])
    np.testing.assert_array_equal(drive(None, own=1)[0], drive(1)[0])


def test_arrays_are_copies_unless_asked_otherwise():
    for copy in [True, False]:
        envs = make(num_envs=3, copy=copy)
        a = envs.reset(seed=0)[0]["car"]
        before = a.copy()
        b = envs.step([1, 1, 1])[0]["car"]
        assert np.shares_memory(a, b) != copy
        assert np.array_equal(a, before) == copy


def test_an_ended_car_must_be_reset():
    """Going on would earn the finish again and again."""
    envs = make(num_envs=3, autoreset_mode="Disabled", ends=[ends.stuck(3)])
    envs.reset(seed=0)
    over = np.zeros(3, bool)
    while not over.any():
        _, _, terminated, truncated, _ = envs.step([1, 4, 4])
        over = terminated | truncated
    before = envs.get("position_m")
    with pytest.raises(gym.error.ResetNeeded, match="car"):
        envs.step([1, 1, 1])
    np.testing.assert_array_equal(envs.get("position_m"), before)
    envs.reset(options={"reset_mask": over})
    envs.step([1, 1, 1])
    with pytest.raises(gym.error.ResetNeeded):
        make(num_envs=1).step([0])


def test_a_mask_is_booleans():
    envs = make(num_envs=3, autoreset_mode="Disabled")
    envs.reset(seed=0)
    for mask in [[0, 1, 1], [1, 2], [True, False], [[True, False, True]]]:
        with pytest.raises(ValueError, match="3 booleans"):
            envs.reset(options={"reset_mask": np.array(mask)})
    before = envs.step([1, 1, 1])[0]
    after = envs.reset(options={"reset_mask": np.array([True, False, False])})[0]
    same(rows(before, slice(1, 3)), rows(after, slice(1, 3)))
    assert not np.array_equal(before["car"][0], after["car"][0])


@pytest.mark.parametrize("mode", MODES)
def test_which_ends_are_the_tasks(mode):
    """Out of time could have gone on; the others are failures. The last thing seen is there in every mode."""
    for end, action, wanted in [
        (ends.stuck(2), 4, (True, False)),
        (ends.off_track(1), 1, (True, False)),
        (ends.time_limit(1), 1, (False, True)),
    ]:
        envs = make(num_envs=1, ends=[end], autoreset_mode=mode)
        envs.reset(seed=0)
        terminated = truncated = np.zeros(1, bool)
        while not (terminated | truncated).any():
            seen, _, terminated, truncated, infos = envs.step([action])
        assert ENDS[infos["end"][0]] == end.name and infos["began"][0] == 0
        assert (terminated[0], truncated[0]) == wanted
        assert infos["_final_obs"][0]
        again = np.array_equal(infos["final_obs"]["car"], seen["car"])
        # Standing still a new try looks like the old one.
        assert again == (mode is not AutoresetMode.SAME_STEP) or action == 4


# ---- one's own parts ----


def test_ones_own_parts():
    calls = []

    @sees.part(shape=(2,), low=-9, high=9, honest=False)
    def slip(cars):
        return np.stack([(cars.velocity_m_per_s * cars.left).sum(1) / 20, cars.just_begun], 1)

    @pays.part(weight=2)
    def fast(cars):
        """Speed."""
        calls.append(cars.paid["closer"].shape)
        return cars.speed_m_per_s

    @ends.part
    def far(cars):
        return cars.try_s > 1.5

    @ends.part(cut=True)
    def enough(cars):
        return cars.position_m[:, 2] > 100

    envs = make(
        num_envs=4,
        sees=[slip(last=3), "car"],
        pays=["closer", fast],
        ends=[far, enough],
        starts=starts.countdown(0),
        autoreset_mode="SameStep",
    )
    seen, _ = envs.reset(seed=0)
    # Ours come first, then one's own.
    assert {k: v.shape for k, v in seen.items()} == {"car": (4, 20), "slip": (4, 3, 2)}
    assert (seen["slip"][:, :, 1] == 1).all() and envs.observation_space.contains(seen)
    kinds = []
    for k in range(60):
        seen, reward, terminated, truncated, infos = envs.step([1, 1, 4, 4])
        np.testing.assert_allclose(reward, infos["paid"]["closer"] + infos["paid"]["fast"], rtol=1e-6)
        if k == 0:
            assert (seen["slip"][:, :, 1] == [0, 1, 1]).all()
        for i in np.flatnonzero(terminated | truncated):
            assert ENDS[infos["end"][i]] == "own"
            kinds.append((int(i) < 2, bool(terminated[i]), bool(truncated[i])))
    assert set(kinds) == {(True, False, True), (False, True, False)}
    # Once for each step, for all cars together.
    assert calls == [(4,)] * 60
    np.testing.assert_allclose(envs.get("speed_m_per_s")[2:] * 2, infos["paid"]["fast"][2:], atol=1e-4)
    # Such a try is a ghost, too.
    assert len(envs.ghost(0)) > 300
    with pytest.raises(ValueError, match="your own functions.*fast"):
        envs.save("nothing.toml")
    assert "slip" in envs.test(lambda seen: np.ones(5, int), tries=5).about["sees_what_no_player_knows"]


def test_a_batch_does_not_change_after_its_step():
    kept = []

    @pays.part
    def watch(cars):
        kept.append((cars, cars.position_m, cars.position_m.copy()))
        return np.zeros(2)

    envs = make(num_envs=2, pays=[watch], copy=False)
    envs.reset(seed=0)
    for _ in range(20):
        envs.step([1, 1])
    for cars, place, then in kept:
        np.testing.assert_array_equal(place, then)
        # What was read is still there, the rest is not that of another moment.
        assert cars.position_m is place
        with pytest.raises(RuntimeError, match="velocity_m_per_s was not read"):
            _ = cars.velocity_m_per_s
        with pytest.raises(AttributeError, match="position_m"):
            _ = cars.position


def test_ones_own_mistakes_are_said():
    wrong_shape = sees.part(shape=(3,))(lambda cars: cars.speed_m_per_s)
    envs = make(num_envs=4, sees=[wrong_shape])
    with pytest.raises(ValueError, match=r"gave the shape \(4,\), but it was said to be \(4, 3\)"):
        envs.reset(seed=0)

    def car(cars):
        return cars.speed_m_per_s

    with pytest.raises(ValueError, match='has a "car" already'):
        sees.part()(car)


@pytest.mark.parametrize("mode", MODES)
def test_the_last_moments_begin_anew_with_each_try(mode):
    """Against a list that is kept beside it."""
    n = 6
    envs = make(num_envs=n, sees=[sees.car(last=3)], ends=[ends.time_limit(1.5)], autoreset_mode=mode)
    seen = envs.reset(seed=0)[0]["car"]
    wanted = seen.copy()
    over, ended = np.zeros(n, bool), 0
    for _ in range(90):
        if mode is AutoresetMode.DISABLED and over.any():
            seen = envs.reset(options={"reset_mask": over})[0]["car"]
            wanted = np.where(over[:, None, None], seen[:, :1], wanted)
            np.testing.assert_array_equal(seen, wanted)
        before = over
        seen, _, terminated, truncated, infos = envs.step(np.ones(n, int))
        seen, over = seen["car"], terminated | truncated
        ended += over.sum()
        begun = {AutoresetMode.NEXT_STEP: before, AutoresetMode.SAME_STEP: over}.get(mode, np.zeros(n, bool))
        driven = np.concatenate([seen[:, :1], wanted[:, :2]], 1)
        if mode is AutoresetMode.SAME_STEP and over.any():
            last = infos["final_obs"]["car"]
            np.testing.assert_array_equal(last[over][:, 1:], wanted[over][:, :2])
        wanted = np.where(begun[:, None, None], seen[:, :1], driven)
        np.testing.assert_array_equal(seen, wanted)
    assert ended > n


# ---- moments ----


@pytest.mark.parametrize("mode", MODES)
def test_a_copy_goes_on_like_its_original(mode):
    kwargs = {"sees": [sees.car(last=2), sees.lidar()], "ends": [ends.time_limit(6)], "autoreset_mode": mode}
    envs = make(num_envs=6, **kwargs)
    envs.reset(seed=2)
    rng = np.random.default_rng(0)
    for _ in range(40):
        envs.step(rng.integers(0, 3, 6))
    kept = envs.moments([0, 1])
    envs.clone([0, 1], [3, 5])
    same(rows(envs.seen(), [0, 1]), rows(envs.seen(), [3, 5]))
    drives = []

    def go_on(into, steps=80):
        out = []
        over = np.zeros(6, bool)
        for k in range(steps):
            if mode is AutoresetMode.DISABLED and over.any():
                envs.reset(options={"reset_mask": over})
            actions = np.full(6, 1)
            actions[into] = [k // 7 % 3, k // 5 % 3]
            seen, reward, terminated, truncated, infos = envs.step(actions)
            over = terminated | truncated
            earned = infos["earned"]["closer"][into] * over[into] if "earned" in infos else np.zeros(2)
            out.append([seen["car"][into], seen["lidar"][into], reward[into], over[into], earned])
        return out

    a = go_on([0, 1])
    drives.append(envs.ghost(0))
    # Back again, into other cars, as often as one likes; and only one of them.
    for into in [[3, 5], [5, 2]]:
        envs.put(kept, into)
        for x, y in zip(a, go_on(into), strict=True):
            for p, q in zip(x, y, strict=True):
                np.testing.assert_array_equal(p, q)
        drives.append(envs.ghost(into[0]))
    # The buttons that led there came along.
    assert drives[0] == drives[1] == drives[2]
    envs.put(kept[1], 4)
    envs.put(kept[[1, 0]], [2, 3])
    np.testing.assert_array_equal(envs.get("position_m")[[4, 3]], envs.get("position_m")[[2, 3]])


def test_a_copy_can_have_another_chance():
    envs = make(num_envs=3)
    envs.reset(seed=2)
    for new_chance in [False, True]:
        envs.clone([0, 0], [1, 2], new_chance=new_chance)
        place = envs.reset()[0]["car"]
        assert (np.array_equal(place[0], place[1]) and np.array_equal(place[0], place[2])) != new_chance


def test_what_moments_cannot_do():
    envs = make(num_envs=3)
    envs.reset(seed=0)
    kept = envs.moments([0, 1])
    with pytest.raises(ValueError, match="another environment"):
        make(num_envs=3, sees=["car"]).put(kept, [0, 1])
    with pytest.raises(ValueError, match="2 moments for 1 cars"):
        envs.put(kept, [0])
    with pytest.raises(IndexError, match="0 to 2, not 3"):
        envs.clone(3, 0)
    # The same kind of environment takes them.
    other = make(num_envs=2)
    other.put(kept, [1, 0])
    np.testing.assert_array_equal(other.get("position_m")[1], envs.get("position_m")[0])
    other.step([1, 1])


# ---- ghosts, and where a try begins ----


def test_a_ghost_and_a_try_that_begins_within_it(tmp_path):
    envs = make(num_envs=2, autoreset_mode="SameStep", ends=[ends.stuck(4)], starts=starts.countdown(0))
    envs.reset(seed=0)
    with pytest.raises(ValueError, match="not ended a try"):
        envs.ghost(0)
    terminated = np.zeros(2, bool)
    while not terminated.any():
        _, _, terminated, _, infos = envs.step([1, 1])
    envs.save_ghost(tmp_path / "a.ghost", 0, name="Agent", skin=3)
    file = (tmp_path / "a.ghost").read_bytes()
    # The game's header, and the block that says who drove (docs/formats/studio-ghost.md).
    assert np.frombuffer(file[:4], "<u4")[0] == 4 and b"\xffTMDSg\r\n" in file and b"Agent" in file

    within = make(num_envs=8, starts=starts.run(tmp_path / "a.ghost", at_s=2.0))
    within.reset(seed=0)
    assert (within.get("began") == 1).all() and len(np.unique(within.get("position_m"), axis=0)) == 1
    np.testing.assert_allclose(within.get("race_time_s"), 2, atol=0.02)
    varied = make(num_envs=8, starts=starts.run(file, at_s=2.0, vary_s=1.5))
    varied.reset(seed=0)
    assert len(np.unique(varied.get("position_m"), axis=0)) > 4
    np.testing.assert_allclose(varied.get("race_time_s"), 2, atol=0.02)
    varied.step([1] * 8)
    assert len(varied.ghost(3, current=True)) > 300
    # The file says where the run is, not the run itself.
    within.save(tmp_path / "w.toml")
    assert make(tmp_path / "w.toml", num_envs=1).task == within.task
    with pytest.raises(ValueError, match="path of a .ghost"):
        varied.save(tmp_path / "v.toml")
    with pytest.raises(ValueError, match="cannot be 99"):
        make(starts=starts.run(file, at_s=99))


# ---- the test for every agent ----


def test_the_fair_test(tmp_path):
    envs = make(num_envs=3, sees=["car", advice])
    told = []

    def policy(seen, chance):
        told.append(chance)
        # Some do nothing.
        return np.where(np.arange(20) < 15, seen["advice"], 4).astype(int)

    before = envs.reset(seed=1)[0]
    table = envs.test(policy, tries=20, name="Me", method="a rule", seeds=[1, 2], learned_from="nothing", thought=3)
    # Both ways to choose, from the same starts: this one does not care.
    chance, likeliest = table.results
    assert (chance["actions"], likeliest["actions"]) == ("with chance", "the likeliest") and set(told) == {True, False}
    assert {**chance, "actions": 0, "others": 0} == {**likeliest, "actions": 0, "others": 0}
    assert (chance["tries"], chance["finished"], chance["others"]) == (20, 15, {"stuck": 5})
    assert 15 < chance["best_s"] <= chance["median_s"] < 60 and b"Me" in table.ghost
    # The best run is a ghost with that time.
    assert np.frombuffer(table.ghost[4:8], "<u4")[0] / 4096 == chance["best_s"]
    # The training's own cars have not moved.
    same(envs.seen(), before)
    about = table.about
    assert about["method"] == "a rule" and about["steps"] == "not said" and about["thought"] == 3
    assert about["route"] == "in the reward (closer), in the ends (stuck)" and about["vary_s"] == 0.7
    table.save(tmp_path / "t.toml")
    read = tomllib.loads((tmp_path / "t.toml").read_text())
    assert read["results"][0]["tries"] == 20 and read["environment"]["sees"][1]["name"] == "advice"
    assert "15 of 20 tries finished (75%)" in str(table)
    # Seen by the agent, it is said so.
    knows = make("tmds/KnowsEverything-v1", num_envs=1).test(lambda seen: np.full(4, 4), tries=4)
    assert knows.about["route"].startswith("seen (everything)") and len(knows.results) == 1
    assert knows.about["sees_what_no_player_knows"] == ["everything"] and knows.ghost is None
    with pytest.raises(ValueError, match="no try has finished"):
        knows.save_ghost(tmp_path / "x")


def test_kept_back_tracks():
    share = next(k / 100 for k in range(1, 100) if tmds_py.is_kept_back("made-up", None, k / 100))
    with pytest.raises(ValueError, match="kept back for tests"):
        make(tracks=Tracks("made-up", test=share))
    make(tracks=Tracks("made-up", test=share - 0.01), num_envs=1)


# ---- plain cars ----


def test_sim():
    sim = Sim("made-up", 50)
    np.testing.assert_array_equal(sim.get("race_time_s"), 3)
    held = np.where(np.arange(50) % 2, Buttons.ACCELERATE, Buttons.NONE)
    # The countdown takes 181 updates.
    sim.step(held, 181)
    assert sim.get("started").all() and not sim.get("speed_m_per_s").max() > 0.1
    assert (sim.get("kmh") == 0).all()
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
    envs = make(num_envs=4)
    envs.reset(seed=0)
    for name in Batch.FIELDS:
        assert len(envs.get(name)) == 4, name
    assert envs.get("position_m").shape == (4, 3) and envs.get("wheels_touch").dtype == bool
    with pytest.raises(ValueError, match="action 9"):
        envs.step([0, 0, 0, 9])


@needs_rom
def test_the_visitors_own_race():
    with warnings.catch_warnings():
        # Its distances are as good as they get.
        warnings.simplefilter("error")
        envs = make("tmds/Beginner-v1", tracks="Stadium B1", num_envs=8)
    assert envs.track["name"] == "sta/easy/0" and envs.track["laps"] == 3
    assert abs(envs.track["medals_s"][2] - 62.19) < 0.01
    envs.reset(seed=0)
    begin = envs.get("left_m")
    for _ in range(60):
        envs.step(np.ones(8, int))
    assert (envs.get("left_m") < begin - 40).all()
    # The loop's distances believe in a shortcut, and it says so.
    with pytest.warns(UserWarning, match="nobody has proven"):
        make(tracks="sta/easy/2", num_envs=1)
    # A platform track has no medals, but cars can drive there.
    assert Sim("pla/easy/0", 2).get("position_m").shape == (2, 3)
