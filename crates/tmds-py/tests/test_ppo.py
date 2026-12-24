"""The example and the guide: what docs/training.md tells a beginner to do is done here, word for word, on the made-up track."""

import importlib.util
import os
import pathlib
import re
import subprocess
import sys
import tomllib

import pytest

torch = pytest.importorskip("torch")
pytest.importorskip("tyro")
pytest.importorskip("tensorboard")

HERE = pathlib.Path(__file__).parent
PPO = HERE.parent / "examples" / "ppo.py"
GUIDE = HERE.parents[2] / "docs" / "training.md"
SHORT = ["--no-cuda", "--total-timesteps", "8192", "--num-envs", "32", "--test-episodes", "8", "--torch-threads", "2"]
SHORT += ["--env-threads", "2"]


def run(script, folder, *more):
    p = subprocess.Popen(
        [sys.executable, str(script), *SHORT, *more],
        cwd=folder,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    return p


def done(p):
    said = p.communicate(timeout=300)[0]
    assert p.returncode == 0, said[-3000:]
    return pathlib.Path(p.args and re.search(r"everything is in (runs/\S+)", said)[1]), said


def test_the_guides_own_parts(tmp_path):
    """The two functions of the guide, put where it says."""
    text = GUIDE.read_text(encoding="utf-8")
    own = text[text.index("## Make it your own") :]
    blocks = re.findall(r"```python\n(.*?)```", own, re.S)
    functions, call = blocks[0], blocks[1]
    assert "def flying" in functions and "def slip" in functions and "import" in functions
    script = PPO.read_text(encoding="utf-8")
    main = 'if __name__ == "__main__":'
    assert script.count(main) == 1 and script.count("tmds_py.make(\n") == 1
    script = script.replace(main, f"{functions}\n\n{main}")
    script = script.replace("tmds_py.make(\n", f"tmds_py.make(\n{call}")
    (tmp_path / "mine.py").write_text(script, encoding="utf-8")
    folder, said = done(run("mine.py", tmp_path))
    told = tomllib.loads((tmp_path / folder / "test.toml").read_text())
    assert [p["name"] for p in told["environment"]["pays"]] == ["closer", "finish", "flying"]
    assert told["own_senses"] == [
        "slip reads left, velocity_m_per_s; what of it no player could know: not said",
    ]
    # The file that was saved names them.
    text = (tmp_path / folder / "environment.toml").read_text()
    assert "own=[slip, flying]" in text


def test_two_runs_at_once_a_seed_from_a_file_and_an_agent_that_is_kept(tmp_path):
    import tmds_py

    envs = tmds_py.make(num_envs=1, seed=5, sees=["car", "compass"], tracks=tmds_py.Tracks("made-up", test=0.01))
    envs.save(tmp_path / "school.toml")
    both = [run(PPO, tmp_path, "--env", "school.toml", "--gamma", "0.98", "--track", "made-up") for _ in range(2)]
    (first, _), (second, _) = done(both[0]), done(both[1])
    assert first != second
    for folder in (first, second):
        assert "__5__" in folder.name and {f.name for f in (tmp_path / folder).iterdir()} >= {"agent.pt", "test.toml"}
        told = tomllib.loads((tmp_path / folder / "test.toml").read_text())
        assert told["seeds"] == [5] and told["gamma"] == 0.98
        # --track names another one, and what was kept back stays so.
        assert told["environment"]["tracks"]["test"] == 0.01
    # The same seed gives the same agent, and its file is of plain values.
    kept, other = (torch.load(tmp_path / f / "agent.pt", weights_only=True) for f in (first, second))
    assert all(torch.equal(kept["weights"][k], other["weights"][k]) for k in kept["weights"])
    assert kept["interface"] == envs.interface() and kept["gamma"] == 0.98
    # Only the test, with the kept agent: the same table again.
    agent = str(tmp_path / first / "agent.pt")
    again, _ = done(run(PPO, tmp_path, "--env", "school.toml", "--load", agent, "--total-timesteps", "0"))
    results = [tomllib.loads((tmp_path / f / "test.toml").read_text())["results"] for f in (first, again)]
    assert str(results[0]) == str(results[1])
    # It does not fit to other senses, and says why.
    p = run(PPO, tmp_path, "--load", agent, "--total-timesteps", "0")
    said = p.communicate(timeout=300)[0]
    assert p.returncode != 0 and "made for another environment. sees: None there, lidar" in said


def the_example():
    spec = importlib.util.spec_from_file_location("ppo_example", PPO)
    module = importlib.util.module_from_spec(spec)
    sys.modules["ppo_example"] = module
    spec.loader.exec_module(module)
    return module


def test_two_runs_of_one_name_get_two_folders(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    ppo = the_example()
    assert [ppo.new_run("a") for _ in range(3)] == ["a", "a-2", "a-3"]
    assert {f.name for f in (tmp_path / "runs").iterdir()} == {"a", "a-2", "a-3"}


def test_an_agent_is_opened_with_care(tmp_path, monkeypatch):
    import tmds_py

    monkeypatch.chdir(tmp_path)
    ppo = the_example()
    envs = tmds_py.make(num_envs=1, flat=True)
    agent = ppo.Agent(envs)
    args = ppo.Args(seed=0, gamma=0.9)
    ppo.save_agent("agent.pt", agent, envs, args)
    kept = ppo.read_agent("agent.pt")
    assert kept["seed"] == 0 and kept["track"] == "made-up"
    ppo.load_agent(kept, agent, envs)
    with pytest.warns(UserWarning, match="has learned on sta/easy/0, and is on made-up now"):
        ppo.load_agent({**kept, "track": "sta/easy/0"}, agent, envs)
    torch.save({**kept, "format": 2}, "other.pt")
    with pytest.raises(SystemExit, match="no agent of this version"):
        ppo.read_agent("other.pt")
    monkeypatch.setattr(torch, "__version__", "2.9.1+cu130")
    with pytest.raises(SystemExit, match="2.10 or newer"):
        ppo.read_agent("agent.pt")


def test_the_seed_and_the_discount_that_are_used(tmp_path):
    folder, _ = done(run(PPO, tmp_path, "--seed", "0", "--total-timesteps", "0"))
    told = tomllib.loads((tmp_path / folder / "environment.toml").read_text())
    assert told["seed"] == 0 and "__0__" in folder.name
    # That file says 0, and 0 it stays.
    again, _ = done(run(PPO, tmp_path, "--env", str(tmp_path / folder / "environment.toml"), "--total-timesteps", "0"))
    assert "__0__" in again.name
    text = (tmp_path / folder / "environment.toml").read_text().replace("shaped = 0.0", "shaped = 1.0")
    (tmp_path / "shaped.toml").write_text(text)
    p = run(PPO, tmp_path, "--env", "shaped.toml", "--gamma", "0.9", "--total-timesteps", "0")
    said = p.communicate(timeout=300)[0]
    assert p.returncode != 0 and "set look_ahead_s there, not --gamma" in said
    done(run(PPO, tmp_path, "--env", "shaped.toml", "--total-timesteps", "0"))


def test_an_agent_of_other_versions_is_warned_of():
    import tmds_py

    envs = tmds_py.make(num_envs=1)
    envs.check_interface(envs.interface())
    with pytest.warns(UserWarning, match="other versions.*distances: 0 there, 1 here"):
        envs.check_interface({**envs.interface(), "distances": 0})
    # The same shape, but another meaning; and other last moments.
    one, other = (tmds_py.make(num_envs=1, sees=[tmds_py.sees.lidar(**{k: 1})]) for k in ("slope", "surface"))
    assert one.layout[0].shape == other.layout[0].shape
    with pytest.raises(ValueError, match="sees: lidar .*'slope': 1.0.*there, lidar"):
        other.check_interface(one.interface())
    with pytest.raises(ValueError, match="another version of the toolkit"):
        envs.check_interface({**envs.interface(), "format": 0})
    with pytest.raises(ValueError, match="decision_steps: 1 there, 4 here"):
        envs.check_interface({**envs.interface(), "decision_steps": 1})


assert os.path.exists(PPO)
