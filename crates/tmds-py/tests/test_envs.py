"""The package as Gymnasium and a user's script see it. Without the game; with TMDS_ROM set, a race too. Run with gymnasium 1.4.0."""

import dataclasses
import hashlib
import multiprocessing
import os
import pathlib
import pickle
import subprocess
import sys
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
        "critic_sees": ["to_finish"],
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
    same(
        a[1]["critic"] if flat else a[1]["critic"]["to_finish"], b[1]["critic"] if flat else b[1]["critic"]["to_finish"]
    )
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
            for name in ["end", "to_finish_m", "finish_time_s", "try_s", "began"]:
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
    assert sees.everything.hidden and sees.to_finish.hidden and sees.lidar.hidden == "" == sees.pressed.hidden
    # What looks honest and is not quite.
    assert "lost grip" in sees.car.hidden and "which checkpoint" in sees.compass.hidden
    assert "No player could know: lost grip" in str(sees)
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
        (lambda: make("tmds/Beginer-v2"), ValueError, 'did you mean "tmds/Beginner-v2"'),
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
        ({"actions": [*ACTIONS, Buttons.RESTART]}, "RESTART"),
        ({"pays": ["closer", pays.time(0.1)]}, "pays for it"),
        ({"pays": ["closer", pays.crash(0.5)]}, "pays for it"),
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
    assert told["tracks"] == {"test": 0.0, "list": [{"name": "made-up", "fingerprint": envs.track["fingerprint"]}]}
    assert told["distances"] == 1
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


def test_a_file_with_own_functions(tmp_path):
    @pays.part(weight=2)
    def fast(cars):
        return cars.speed_m_per_s

    @ends.part(cut=True)
    def far(cars):
        return cars.position_m[:, 2] > 130

    own = [slides, fast, far]
    envs = make(num_envs=2, sees=["car", slides(last=2)], pays=["closer", fast(weight=3)], ends=["stuck", far])
    path = tmp_path / "own.toml"
    envs.save(path)
    assert tomllib.loads(path.read_text())["sees"][1] == {"name": "slides", "last": 2, "own": True, "shape": [2]}
    # It names what it needs; with it, it is the same again, settings included.
    with pytest.raises(
        ValueError, match=r"slides \(sees\), fast \(pays\), far \(ends\): give them with own=\[slides, fast, far\]"
    ):
        make(path)
    again = make(path, num_envs=2, own=own)
    assert again.task == envs.task
    assert make(path, num_envs=1, own=[slides, far], pays=["finish"]).task.pays == (pays.finish(),)
    with pytest.raises(ValueError, match="does not use"):
        make(path, own=[*own, sees.part()(lambda cars: cars.speed_m_per_s)])
    with pytest.raises(ValueError, match=r"gave the shape \(2,\), now it gives \(3,\)"):
        make(path, own=[sees.part(shape=(3,))(slides.function), fast, far])
    with pytest.raises(ValueError, match="own= gives a .toml file"):
        make(own=own)


def test_a_file_in_few_words(tmp_path):
    path = tmp_path / "s.toml"
    path.write_text(
        'track = "made-up"\nsees = ["car", {name = "lidar", rays = 5}]\npays = "closer"\nends = ["stuck"]\n'
    )
    task = make(path, num_envs=1).task
    assert task.sees == (sees.car(), sees.lidar(rays=5)) and task.pays == (pays.closer(),)
    assert task.tracks == Tracks("made-up")
    path.write_text('tracks = ["made-up"]\n')
    assert make(path, num_envs=1).task.tracks == Tracks("made-up")
    for text, says in [
        ("[tracks]\ntest = 0.2\n", 'tracks needs a "list"'),
        ('[tracks]\nlist = ["made-up"]\ntset = 0.2\n', 'did you mean "test"'),
        ('[track]\nfingerprint = "00"\n', 'a track needs a "name"'),
        ('[track]\nname = "made-up"\nfingerprnt = "00"\n', 'did you mean "fingerprint"'),
        ('tracks = ["Stadium B1", "Stadium B2"]\n', "milestone A7"),
        ('track = "made-up"\ntracks = ["made-up"]\n', "either"),
        ("[starts]\nvary = 0.2\n", 'did you mean "vary_s"'),
        ('[starts]\nkind = "countdown"\nat_s = 3\n', 'no "at_s"'),
        ('[starts]\nkind = "run"\nat_s = 3\n', 'needs a "run"'),
        ("distances = 9\n", "no version 9 of the distances"),
        ("[[sees]]\nrays = 3\n", 'needs a "name"'),
        ('decision_steps = "four"\n', "decision_steps is a number"),
    ]:
        path.write_text(text)
        with pytest.raises(ValueError, match=says):
            make(path)


def test_a_name_with_a_version_stays_what_it_is(tmp_path, monkeypatch):
    """Another version of the distances changes neither a ready-made environment nor a file that does not speak of them."""
    from tmds_py import _native

    monkeypatch.setattr(_native, "DISTANCES", [1, 2, 3])
    source = pathlib.Path(tmds_py.task.__file__).read_text(encoding="utf-8")
    assert "max(_native.DISTANCES)" not in source
    for name, task in PRESETS.items():
        assert task.distances == (2 if name == "tmds/Beginner-v2" else 1)
    assert [p.name for p in PRESETS["tmds/Beginner-v1"].sees] == ["car", "compass", "lidar"]
    path = tmp_path / "s.toml"
    path.write_text('sees = ["car"]\n')
    with pytest.warns(
        UserWarning, match="does not say which version of the distances it wants, and gets 2, that of tmds/Beginner-v2"
    ):
        envs = make(path, num_envs=1)
    envs.save(tmp_path / "t.toml")
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        assert make(tmp_path / "t.toml", num_envs=1).task.distances == 2


def test_a_failed_beginning_says_one_thing_only():
    for what in ['make(sees=["lidr"])', 'RaceEnv(sees=["lidr"])']:
        code = f"import gc\nfrom tmds_py import RaceEnv, make\ntry:\n    {what}\nexcept ValueError as e:\n    print(e)\ngc.collect()"
        p = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True)
        assert "did you mean" in p.stdout and p.stderr == ""
    # Older versions of Gymnasium close by themselves what was never finished.
    for kind in (RaceVectorEnv, tmds_py.RaceEnv):
        kind.__new__(kind).close()


def test_a_complete_file_outlives_the_environment_it_began_with(tmp_path):
    make("tmds/SensorsOnly-v1", num_envs=1).save(tmp_path / "a.toml")
    text = (tmp_path / "a.toml").read_text().replace("SensorsOnly-v1", "Forgotten-v1")
    (tmp_path / "a.toml").write_text(text)
    task = make(tmp_path / "a.toml", num_envs=1).task
    assert dataclasses.replace(task, preset="tmds/SensorsOnly-v1") == PRESETS["tmds/SensorsOnly-v1"]
    (tmp_path / "a.toml").write_text('preset = "tmds/Forgotten-v1"\nsees = ["car"]\n')
    with pytest.raises(ValueError, match="does not say decision_steps, .*pays, ends"):
        make(tmp_path / "a.toml")


def test_numbers_of_numpy_are_numbers():
    task = make(
        num_envs=1,
        sees=[sees.lidar(rays=np.int64(5), far_m=np.float32(40)), sees.car(last=np.int32(2))],
        pays=[pays.closer(np.float64(0.2))],
        ends=[ends.stuck(np.int64(3))],
        decision_steps=np.int64(3),
        look_ahead_s=np.float32(5),
        starts=starts.countdown(np.float32(0.5)),
        seed=np.int64(4),
    ).task
    values = [v for p in (*task.sees, *task.pays, *task.ends) for v in (*p.settings.values(), p.last)]
    assert all(type(v) in (int, float) for v in [*values, task.decision_steps, task.look_ahead_s, task.seed])
    with pytest.raises(ValueError, match="decision_steps is a whole number"):
        make(decision_steps=2.5)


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
            # Each by its own name, not only as "own".
            assert envs.end_name(infos["end"][i]) == ("enough" if i < 2 else "far")
            kinds.append((int(i) < 2, bool(terminated[i]), bool(truncated[i])))
    assert set(kinds) == {(True, False, True), (False, True, False)}
    # Once for each step, for all cars together.
    assert calls == [(4,)] * 60
    np.testing.assert_allclose(envs.get("speed_m_per_s")[2:] * 2, infos["paid"]["fast"][2:], atol=1e-4)
    # Such a try is a ghost, too.
    assert len(envs.ghost(0)) > 300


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


def test_what_a_function_gets_is_its_own():
    """Whatever it does to it, the reward and the ends stay what they are."""

    @pays.part
    def spoils(cars):
        for x in [cars.paid["closer"], cars.end, cars.just_begun, cars.just_driven, cars.to_finish_m]:
            x[...] = 1
        return cars.speed_m_per_s * 0

    @ends.part
    def spoils_too(cars):
        cars.end[...] = 1
        return cars.speed_m_per_s < 0

    for mode in MODES:
        plain, spoiled = (
            make(num_envs=3, sees=[sees.car(last=3)], pays=p, ends=e, autoreset_mode=mode)
            for p, e in [(["closer"], ["stuck"]), (["closer", spoils], ["stuck", spoils_too])]
        )
        same(plain.reset(seed=0)[0], spoiled.reset(seed=0)[0])
        for _ in range(100):
            a, b = plain.step([1, 1, 4]), spoiled.step([1, 1, 4])
            same(a[0], b[0])
            for x, y in zip(a[1:4], b[1:4], strict=True):
                np.testing.assert_array_equal(x, y)
            if (a[2] | a[3]).any():
                np.testing.assert_array_equal(a[4]["end"], b[4]["end"])
                np.testing.assert_array_equal(a[4]["earned"]["closer"], b[4]["earned"]["closer"])
                break


def test_every_environment_has_a_memory_of_its_own():
    made = []

    @sees.part(shape=(1,), remembers=True)
    def longest_drive():
        most = {}
        made.append(most)

        def look(cars):
            now = cars.try_s
            most["s"] = np.maximum(most.get("s", now), now)
            most["s"] = np.where(cars.just_begun, now, most["s"])
            return most["s"]

        return look

    envs = make(num_envs=3, sees=["car", longest_drive], critic_sees=[longest_drive])
    envs.reset(seed=0)
    for _ in range(5):
        envs.step([1, 1, 1])
    before = made[0]["s"].copy()
    # The test has seven cars and its own memory; that of the training stays.
    envs.test(lambda seen: np.ones(7, int), tries=7)
    assert len(made) == 3 and len({id(m) for m in made}) == 3
    np.testing.assert_array_equal(made[0]["s"], before)
    with pytest.raises(TypeError, match="has to give another one"):
        make(num_envs=1, sees=[sees.part(remembers=True)(lambda: 3)])


def test_an_own_end_settles_what_is_open():
    """The sum of `closer` is the way made good, also if a user's own end ends the try in the decision in which much is lost."""

    @ends.part
    def lost(cars):
        return cars.unsettled_m < -5

    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        envs = make(
            num_envs=1, pays=["closer"], ends=[lost], actions=[*ACTIONS, Buttons.RESTART], starts=starts.countdown(0)
        )
    envs.reset(seed=0)
    begin = envs.get("to_finish_m")[0]
    total, over, k = 0.0, False, 0
    while not over:
        action = 9 if k == 120 else int(follow(envs._cars, 18.0)[0])
        _, reward, terminated, _, infos = envs.step([action])
        total, over, k = total + reward[0], terminated[0], k + 1
    assert k == 121 and envs.end_name(infos["end"][0]) == "lost"
    np.testing.assert_allclose(total, (begin - infos["to_finish_m"][0]) * 0.1, atol=0.02)
    np.testing.assert_allclose(infos["earned"]["closer"][0], total, rtol=1e-4)


def test_an_own_end_does_not_pay_what_was_won_too_fast():
    @ends.part
    def now(cars):
        return cars.decisions >= 3

    class Jumped:
        """The cars, but for 30 m that they have won at once and that were not paid yet; or lost."""

        def __init__(self, cars, open_m):
            self.cars, self.open_m = cars, open_m

        def __getattr__(self, name):
            return getattr(self.cars, name)

        def get(self, name):
            return np.full(1, self.open_m, np.float32) if name == "unsettled_m" else self.cars.get(name)

    paid = []
    for open_m in (0, 30, -30):
        envs = make(num_envs=1, pays=["closer"], ends=[now], starts=starts.countdown(0))
        envs.reset(seed=0)
        envs.core.cars = Jumped(envs.core.cars, open_m)
        paid.append([envs.step([1])[1][0] for _ in range(3)][-1])
    np.testing.assert_allclose(paid, [paid[0], paid[0], paid[0] - 3], atol=1e-5)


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
    with pytest.raises(ValueError, match="cannot be 99"):
        make(starts=starts.run(file, at_s=99))


def changed(ghost, at, to):
    """A ghost whose block says something else, with a checksum that fits: docs/formats/studio-ghost.md 2.3."""
    begin = ghost.index(b"\xffTMDSg\r\n")
    file = bytearray(ghost)
    file[begin + at : begin + at + len(to)] = to
    file[-20:] = hashlib.sha1(file[:-20]).digest()
    return bytes(file)


def test_a_run_has_to_be_of_this_track_and_simulation(tmp_path):
    envs = make(num_envs=1, starts=starts.countdown(0))
    envs.reset(seed=0)
    for _ in range(80):
        envs.step([1])
    run = envs.ghost(0, current=True)
    make(num_envs=1, starts=starts.run(changed(run, 10, run[:0]), at_s=2))
    with pytest.raises(ValueError, match="version 999 of the simulation"):
        make(starts=starts.run(changed(run, 10, (999).to_bytes(2, "little")), at_s=2))
    with pytest.raises(ValueError, match="driven on another track"):
        make(starts=starts.run(changed(run, 16, bytes(20)), at_s=2))

    # Read once: afterwards the file may go, and copying cars needs it no more.
    path = tmp_path / "mine.ghost"
    path.write_bytes(run)
    envs = make(num_envs=2, starts=starts.run(path, at_s=2))
    path.unlink()
    envs.reset(seed=0)
    envs.clone(0, 1)
    envs.test(lambda seen: np.full(2, 4), tries=2)

    # A file of an environment has the run beside it, by its name alone.
    folder = tmp_path / "school"
    folder.mkdir()
    envs.save(folder / "s.toml")
    text = (folder / "s.toml").read_text()
    assert (folder / "mine.ghost").read_bytes() == run
    assert 'run = "mine.ghost"' in text and str(tmp_path) not in text and "tmp" not in text.lower()
    assert make(folder / "s.toml", num_envs=1).task == envs.task
    for name in [
        "../mine.ghost",
        "..\\\\mine.ghost",
        "//server/share/mine.ghost",
        "C:mine.ghost",
        "\\\\\\\\server\\\\x",
    ]:
        (folder / "t.toml").write_text(text.replace('"mine.ghost"', f'"{name}"'))
        with pytest.raises(ValueError, match="without a folder"):
            make(folder / "t.toml")
    envs.step([0, 0])
    (folder / "mine.ghost").write_bytes(envs.ghost(0, current=True))
    with pytest.raises(ValueError, match="another run than the one it was written with"):
        make(folder / "s.toml")
    with pytest.raises(ValueError, match="another mine.ghost"):
        envs.save(folder / "u.toml")
    (folder / "mine.ghost").unlink()
    with pytest.raises(ValueError, match="has to be beside it"):
        make(folder / "s.toml")


# ---- the test for every agent ----


def test_the_fair_test(tmp_path):
    # An environment that would let nobody finish: it cuts everybody off after five seconds.
    envs = make(num_envs=3, sees=["car", advice], ends=[ends.time_limit(5), "stuck"])
    told = []

    def policy(seen, chance):
        told.append(chance)
        # Some do nothing.
        return np.where(np.arange(20) < 15, seen["advice"], 4).astype(int)

    before = envs.reset(seed=1)[0]
    table = envs.test(policy, tries=20, name="Me", about={"method": "a rule", "seeds": [1, 2], "thought": 3})
    # Both ways to choose, from the same starts: this one does not care.
    chance, likeliest = table.results
    assert (chance["actions"], likeliest["actions"]) == ("with chance", "the likeliest") and set(told) == {True, False}
    assert {**chance, "actions": 0} == {**likeliest, "actions": 0}
    # The ends of the environment do not count, but it is said what they would have done.
    assert (chance["tries"], chance["finished"], chance["out_of_time"], chance["refused"]) == (20, 15, 5, 0)
    assert chance["own_ends"] == {"time_limit": 20}
    assert 15 < chance["best_s"] <= chance["median_s"] < 60 and b"Me" in table.ghost
    # The best run is a ghost with that time.
    assert np.frombuffer(table.ghost[4:8], "<u4")[0] / 4096 == chance["best_s"]
    # The training's own cars have not moved.
    same(envs.seen(), before)
    about = table.about
    assert about["method"] == "a rule" and about["steps"] == "not said" and about["thought"] == 3
    assert (about["test_version"], about["limit_s"], about["backend"], about["tries"]) == (1, 60, "cpu", 20)
    assert "20 of 20 differently" in about["tries_begin"] and about["unusual"] == []
    table.save(tmp_path / "t.toml")
    read = tomllib.loads((tmp_path / "t.toml").read_text())
    assert read["results"][0]["own_ends"] == {"time_limit": 20} and read["environment"]["sees"][1]["name"] == "advice"
    assert "15 of 20 tries finished (75.0 %)" in str(table)
    # Those that finished had been cut off by their own environment before.
    assert (
        chance["finished_later"] == 15
        and "of the finished, 15 would have been ended earlier" in str(table)
        and "5 did not within 60 s" in str(table)
    )
    nobody = make(num_envs=1).test(lambda seen: np.full(4, 4), tries=4)
    assert len(nobody.results) == 1 and nobody.ghost is None
    with pytest.raises(ValueError, match="no try has finished"):
        nobody.save_ghost(tmp_path / "x")


def test_the_test_is_the_same_for_every_agent():
    """Where a try begins and when it ends is not the environment's to say, whatever that is."""
    begun = []

    @sees.part(shape=(3,))
    def begins(cars):
        if cars.just_begun.all():
            begun.append(np.column_stack([cars.position_m, cars.velocity_m_per_s, cars.steering, cars.race_time_s]))
        return cars.position_m

    envs = make(num_envs=1, starts=starts.countdown(0))
    envs.reset(seed=0)
    for _ in range(200):
        envs.step([1])
    run = envs.ghost(0, current=True)
    still = lambda seen: np.zeros(120, int)  # noqa: E731
    tables = [
        make(num_envs=2, sees=[begins], **k).test(still, tries=120)
        for k in [
            {},
            {"starts": starts.run(run, at_s=3), "decision_steps": 2, "actions": [Buttons.NONE, Buttons.ACCELERATE]},
            {"starts": starts.countdown(0), "ends": [ends.stuck(1)], "seed": 5},
        ]
    ]
    # `reset` before the test begins, then the test's own beginning.
    firsts = begun[1::2]
    assert len(firsts) == 3
    # They are the ones that were drawn so that no two are alike (tests/kit.rs), not any.
    drawn = make(num_envs=120)
    chances, different = drawn._cars.openings(2**40, 120)
    drawn._begin_with(chances)
    assert different == 120
    np.testing.assert_array_equal(drawn.get("position_m"), firsts[0][:, :3])
    for other in firsts[1:]:
        np.testing.assert_array_equal(other, firsts[0])
    usual, within, _ = tables
    assert usual.about["unusual"] == []
    said = " ".join(within.about["unusual"])
    # Who began to learn just before the finish does not begin there in the test, and it is said.
    assert "began with run(run-" in said and "at_s=3" in said and "it can press NONE, ACCELERATE" in said
    assert "every 2 steps" in said
    for t in tables:
        assert t.about["limit_s"] == 60 and t.results[0]["out_of_time"] == 120


def test_nobody_makes_the_beginnings_alike_again():
    """An agent that begins with a restart would drive the same run 256 times, and could finish it 256 times."""

    @sees.part(shape=(2,))
    def when(cars):
        return np.stack([cars.decisions, advice.function(cars)], 1)

    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        envs = make(num_envs=1, sees=[when], actions=[*ACTIONS, Buttons.RESPAWN, Buttons.RESTART])
    for button in (9, 10):

        def policy(seen, button=button):
            now, sensible = seen["when"].T.astype(int)
            # Half of them go back.
            return np.where((now == 0) & (np.arange(10) % 2 == 0), button, sensible)

        table = envs.test(policy, tries=10)
        assert (table.results[0]["finished"], table.results[0]["back_at_start"]) == (5, 5)
        assert "5 went back to the start, where all are alike" in str(table)


def test_a_table_can_always_be_read(tmp_path):
    envs = make(num_envs=1)
    still = lambda seen: np.full(2, 4)  # noqa: E731
    notes = {
        "learning rate": np.float32(0.5),
        "steps": np.int64(7),
        "seeds": np.arange(3),
        "who": 'K\u00e4the \U0001f697 \x7f "quoted"\n',
        "tuned": np.bool_(True),
        "more": {"with a space": [1, 2.5]},
    }
    table = envs.test(still, tries=2, about=notes)
    table.save(tmp_path / "t.toml")
    read = tomllib.loads((tmp_path / "t.toml").read_text(encoding="utf-8"))
    assert (read["learning rate"], read["steps"], read["seeds"], read["tuned"]) == (0.5, 7, [0, 1, 2], True)
    assert read["who"] == notes["who"] and read["more"] == notes["more"]
    before = (tmp_path / "t.toml").read_bytes()
    for wrong in [None, "\ud83d", object()]:
        table = envs.test(still, tries=2, about={"note": wrong})
        with pytest.raises(ValueError, match="cannot hold|a file can hold"):
            table.save(tmp_path / "t.toml")
    # What was there is still there.
    assert (tmp_path / "t.toml").read_bytes() == before


def test_a_test_with_chance_can_be_repeated():
    envs = make(num_envs=1, sees=["car"])

    def policy(seen, chance):
        steps.append(np.random.random(8))
        return (steps[-1] * 9).astype(int)

    runs = []
    for _ in range(2):
        steps = []
        np.random.random(7)
        envs.test(policy, tries=8, chance=True)
        runs.append(np.array(steps))
    np.testing.assert_array_equal(*runs)
    # Afterwards the caller's own random numbers go on as if there had been no test.
    np.random.seed(3)
    wanted = np.random.random(3)
    np.random.seed(3)
    envs.test(policy, tries=8, chance=True)
    np.testing.assert_array_equal(np.random.random(3), wanted)


def test_what_is_wrong_with_a_test_is_said():
    envs = make(num_envs=1)
    still = lambda seen: np.full(4, 4)  # noqa: E731
    with pytest.raises(TypeError, match="trys"):
        envs.test(still, trys=4)
    with pytest.raises(TypeError, match="method"):
        envs.test(still, tries=4, method="PPO")
    with pytest.raises(ValueError, match='"track" is what the test itself says'):
        envs.test(still, tries=4, about={"track": "easier"})
    with pytest.warns(UserWarning, match="no parameter of that name"):
        table = envs.test(still, tries=4, chance=True)
    assert "no parameter of that name" in table.about["chance"]
    assert table.results[0]["actions"] == "as the agent chooses"


def test_the_table_says_what_an_agent_knew():
    @sees.part()
    def closer_now(cars):
        return cars.gained_m

    @sees.part(honest=True)
    def speed(cars):
        return cars.speed_m_per_s

    @pays.part
    def near(cars):
        # What another function has read is noted for this one as well.
        return -cars.gained_m * 0 - cars.to_finish_m

    envs = make(num_envs=1, sees=["compass", closer_now, speed, "to_finish"], pays=[near], ends=["time_limit"])
    about = envs.test(lambda seen: np.full(3, 4), tries=3).about
    assert about["no_player_could_know"] == [
        "compass: which checkpoint to take next, where several count",
        "to_finish: how far it is to the finish",
    ]
    assert about["own_senses"] == [
        "closer_now reads gained_m; what of it no player could know: not said",
        "speed reads speed_m_per_s; what of it no player could know: nothing, says its author",
    ]
    assert about["distances_used"] == [
        "seen by the agent: compass, for the order of the checkpoints",
        "seen by the agent: closer_now, which reads gained_m",
        "seen by the agent: to_finish",
        "in the reward: near, which reads gained_m, to_finish_m",
    ]
    assert about["distances"] == 2
    about = make(num_envs=1).test(lambda seen: np.full(3, 4), tries=3).about
    assert about["distances_used"][0] == "seen by the agent: road"
    assert "road: where the road leads, behind bends as well" in about["no_player_could_know"]

    @pays.part
    def twice(cars):
        return sum(cars.paid.values())

    # What `closer` has paid tells the way made good as well, but not what the finish has.
    for ours, wanted in [
        (["closer", "finish"], ["in the reward: closer", "in the reward: twice, which reads paid"]),
        (["finish"], ["not at all"]),
    ]:
        envs = make(num_envs=1, sees=["lidar"], pays=[*ours, twice], ends=["time_limit"])
        assert envs.test(lambda seen: np.full(3, 4), tries=3).about["distances_used"] == wanted
    blind = make(num_envs=1, sees=["lidar"], pays=["finish"], ends=["time_limit"])
    about = blind.test(lambda seen: np.full(3, 4), tries=3).about
    assert about["distances_used"] == ["not at all"] and about["no_player_could_know"] == []


# ---- what is worth learning ----


@pytest.mark.parametrize("preset", PRESETS)
def test_no_bad_habit_pays_more_than_finishing(preset):
    """Scripts for bad habits against one that finishes: by the plain sum, and by the discounted one that agents learn from."""
    actions = [*ACTIONS, Buttons.RESPAWN, Buttons.RESTART]
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        envs = make(preset, num_envs=8, actions=actions, starts=starts.countdown(0), autoreset_mode="Disabled")
    envs.reset(seed=0)
    n, plain, discounted = 0, np.zeros(8), np.zeros(8)
    ended = np.zeros(8, bool)
    while not ended.all():
        good = follow(envs._cars, 18.0)
        to_go = envs.get("to_finish_m")
        do = np.array(
            [
                good[0],
                4,  # stands
                0,  # drives in a circle
                1 if n // 40 % 2 == 0 else 7,  # to and fro
                9 if n % 60 == 59 else good[4],  # drives, and lets itself be put back every four seconds
                10 if n % 150 == 149 else good[5],  # drives, and begins again every ten seconds
                good[6] if to_go[6] > 60 else 4,  # stands still just before the finish
                good[7] if to_go[7] > 60 else 0,  # leaves the road just before the finish
            ]
        )
        envs.core.actions[...] = do
        envs.core.decide()
        paid = np.where(ended, 0, envs.core.reward)
        plain += paid
        discounted += paid * envs.gamma**n
        ended |= envs.core.terminated | envs.core.truncated
        n += 1
    assert envs.get("finished")[0]
    assert (plain[0] > plain[1:] + 5).all(), plain.round(1)
    # From the start the finish itself is far away and counts little, but nothing counts more.
    assert (discounted[0] > discounted[1:]).all(), discounted.round(2)


def test_parts_from_the_command_line():
    """What `print` shows can be written again."""
    a = make(num_envs=1, sees=["car", "lidar(rays=5, far_m=80)", " compass ( last=2 ) "], pays=["closer", "finish(20)"])
    b = make(
        num_envs=1,
        sees=[sees.car(), sees.lidar(rays=5, far_m=80), sees.compass(last=2)],
        pays=["closer", pays.finish(20)],
    )
    assert a.task == b.task
    assert make(num_envs=1, sees=[str(p) for p in a.task.sees], pays=[str(p) for p in a.task.pays]).task == a.task
    for text, says in [
        ("lidr(rays=5)", 'no sense "lidr"; did you mean "lidar"'),
        ("lidar(ray=5)", 'no setting "ray"; did you mean "rays"'),
        ("lidar(rays=many)", "'many' is no number"),
        ("lidar(rays=5, 80)", "only the first setting"),
        ("lidar(", "there is no sense"),
    ]:
        with pytest.raises(ValueError, match=says):
            make(num_envs=1, sees=[text])


# ---- ghost packs ----


def some_tries(envs, steps, seed=0):
    """Drives for a while: some go by the distances, the others hold something for a moment."""
    envs.reset(seed=seed)
    rng, n = np.random.default_rng(seed), envs.num_envs
    held, told = np.zeros(n, int), []
    for _ in range(steps):
        held = np.where(rng.random(n) < 0.2, rng.integers(0, 9, n), held)
        actions = np.where(np.arange(n) % 2, held, follow(envs._cars, 18.0))
        _, _, terminated, truncated, infos = envs.step(actions)
        over = terminated | truncated
        for i in np.flatnonzero(over):
            told.append(tuple(float(infos[k][i]) for k in ("finish_time_s", "to_finish_m", "end")))
        if envs.mode is AutoresetMode.DISABLED and over.any():
            envs.reset(options={"reset_mask": over})
    return told


@ends.part
def slow(cars):
    return (cars.try_s > 6) & (cars.speed_m_per_s < 3)


@pytest.mark.parametrize("mode", MODES)
def test_a_training_becomes_a_pack(tmp_path, mode):
    path = tmp_path / "all.ghostpack"
    envs = make(num_envs=16, autoreset_mode=mode, ends=[ends.stuck(3), ends.time_limit(30), slow])
    recorder = envs.record(path, name="Kim's first", driver="PPO")
    assert not recorder.save() and not path.exists(), "nothing has ended yet"
    told = some_tries(envs, 700)
    assert recorder.kept == recorder.ended == len(told) > 30
    assert str(recorder) == f"{len(told)} of {len(told)} tries"
    envs.close()
    pack = tmds_py.Pack(path)
    assert (pack.name, pack.driver, pack.track, len(pack)) == ("Kim's first", "PPO", None, len(told))
    assert pack.fingerprint == tmds_py.track_report("made-up", None, 1)["fingerprint"]
    got = pack.rows
    np.testing.assert_array_equal(got["finish_time_s"], np.float32([t[0] for t in told]))
    np.testing.assert_array_equal(got["to_finish_m"], np.float32([t[1] for t in told]))
    np.testing.assert_array_equal(got["end"], [t[2] for t in told])
    assert {1, 3, 100} <= set(got["end"].tolist())
    assert (np.diff(got["decisions"].astype(int)) >= 0).all() and got["decisions"][-1] <= 700 * 16
    # Whoever has finished has the points of the whole way and ten more.
    done = np.isfinite(got["finish_time_s"])
    assert got["points"][done].min() > got["points"][~done].max()
    # They all come out the same, and one of them is a ghost like any other.
    assert pack.check() == len(pack)
    best = int(np.nanargmin(got["finish_time_s"]))
    (tmp_path / "best.ghost").write_bytes(pack.ghost(best))
    again = make(num_envs=1, starts=starts.run(tmp_path / "best.ghost", at_s=1.0))
    again.close()
    with pytest.raises(IndexError):
        pack.ghost(len(pack))


def test_a_pack_has_limits_and_goes_on(tmp_path):
    path = tmp_path / "p.ghostpack"
    envs = make(num_envs=32, ends=[ends.stuck(1), ends.time_limit(6)])
    recorder = envs.record(path, tries=60)
    all_ = len(some_tries(envs, 500))
    assert 30 <= recorder.kept <= 60 < all_ == recorder.ended
    assert recorder.save() and not recorder.save(), "nothing new the second time"
    first = tmds_py.Pack(path)
    envs.close()
    assert not list(tmp_path.glob("*.new"))

    # The same training again, in another program, say.
    envs = make(num_envs=32, ends=[ends.stuck(1), ends.time_limit(6)])
    with pytest.raises(FileExistsError, match="go_on=True"):
        envs.record(path)
    recorder = envs.record(path, tries=60, go_on=True, decisions=500 * 32)
    more = len(some_tries(envs, 500, seed=99))
    assert recorder.ended == all_ + more
    # A smaller file, too.
    recorder = envs.record(path, tries=60, mb=0.003, go_on=True)
    some_tries(envs, 200, seed=7)
    envs.close()
    pack = tmds_py.Pack(path)
    assert path.stat().st_size <= 0.003 * 2**20
    assert pack.training == first.training and pack.rows["number"][0] == 1
    assert pack.rows["number"][-1] > all_ + more and pack.check() == len(pack)

    other = make(num_envs=1, starts=starts.countdown(), tracks="made-up")
    for wrong, says in [
        ({"tries": 5}, "from 10 to 20000 tries"),
        ({"mb": 9}, "at most 8 MB"),
        ({"name": "C:\\me"}, "no / or"),
        ({"name": "x" * 41}, "1 to 40 characters"),
    ]:
        with pytest.raises(ValueError, match=says):
            other.record(tmp_path / "other.ghostpack", **wrong)
    # Another beginning is another pack.
    ghost = tmp_path / "g.ghost"
    ghost.write_bytes(pack.ghost(0))
    within = make(num_envs=1, starts=starts.run(ghost, at_s=0.5))
    with pytest.raises(ValueError, match="another start"):
        within.record(path, go_on=True)
    (tmp_path / "bad.ghostpack").write_bytes(path.read_bytes()[:-1])
    with pytest.raises(ValueError, match="damaged"):
        tmds_py.Pack(tmp_path / "bad.ghostpack")


def test_kept_back_tracks():
    share = next(k / 100 for k in range(1, 100) if tmds_py.is_kept_back("made-up", None, k / 100))
    # Another track by its name alone does not get round the rule.
    keeps = tmds_py.PRESETS["tmds/Beginner-v1"].but(tracks=Tracks("Stadium B1", test=share))
    with pytest.raises(ValueError, match="kept back for tests"):
        make(keeps, tracks="made-up")
    with pytest.raises(ValueError, match="kept back for tests"):
        make(tracks=Tracks("made-up", test=share))
    make(tracks=Tracks("made-up", test=share - 0.01), num_envs=1)


# ---- in other processes ----


@sees.part(shape=(2,), honest=True)
def slides(cars):
    return cars.velocity_m_per_s[:, :2]


def _drives(task, out):
    envs = make(task, num_envs=2)
    envs.reset(seed=0)
    out.put(envs.step([1, 1])[0]["slides"])


def test_own_parts_go_to_other_processes():
    task = PRESETS["tmds/Beginner-v1"].but(sees=["car", slides(last=2)])
    assert pickle.loads(pickle.dumps(task)) == task
    context = multiprocessing.get_context("spawn")
    out = context.Queue()
    p = context.Process(target=_drives, args=(task, out))
    p.start()
    there = out.get(timeout=60)
    p.join()
    envs = make(task, num_envs=2)
    envs.reset(seed=0)
    np.testing.assert_array_equal(there, envs.step([1, 1])[0]["slides"])

    @sees.part()
    def within(cars):
        return cars.speed_m_per_s

    with pytest.raises(pickle.PicklingError, match="top of a file"):
        pickle.dumps(within)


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
        envs = make(tracks="Stadium B1", num_envs=8)
    assert envs.track["name"] == "sta/easy/0" and envs.track["laps"] == 3
    assert abs(envs.track["medals_s"][2] - 62.19) < 0.01
    envs.reset(seed=0)
    begin = envs.get("to_finish_m")
    for _ in range(60):
        envs.step(np.ones(8, int))
    assert (envs.get("to_finish_m") < begin - 40).all()
    # The loop's distances believe in a shortcut, and it says so.
    with pytest.warns(UserWarning, match="nobody has proven"):
        make("tmds/Beginner-v1", tracks="sta/easy/2", num_envs=1)
    # A platform track has no medals, but cars can drive there.
    assert Sim("pla/easy/0", 2).get("position_m").shape == (2, 3)
