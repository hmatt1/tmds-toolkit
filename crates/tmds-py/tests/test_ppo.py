"""The example and the guide: what docs/training.md tells a beginner to do is done here, word for word, on the made-up track."""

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
    assert p.returncode != 0 and "made for another environment. sees: [['car', 0, 20, [20]]" in said


def test_an_agent_of_other_versions_is_warned_of():
    import tmds_py

    envs = tmds_py.make(num_envs=1)
    envs.check_interface(envs.interface())
    with pytest.warns(UserWarning, match="other versions.*distances: 0 there, 1 here"):
        envs.check_interface({**envs.interface(), "distances": 0})
    with pytest.raises(ValueError, match="decision_steps: 1 there, 4 here"):
        envs.check_interface({**envs.interface(), "decision_steps": 1})


assert os.path.exists(PPO)
