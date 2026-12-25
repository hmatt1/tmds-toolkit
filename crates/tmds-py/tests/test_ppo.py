"""The example and the guide: what docs/training.md tells a beginner to do is done here, word for word, on the made-up track."""

import dataclasses
import importlib.util
import os
import pathlib
import re
import signal
import socket
import subprocess
import sys
import tomllib

import pytest

torch = pytest.importorskip("torch")
pytest.importorskip("tyro")

HERE = pathlib.Path(__file__).parent
PPO = HERE.parent / "python" / "tmds_py" / "example" / "ppo.py"
GUIDE = HERE.parents[2] / "docs" / "training.md"
SHORT = ["--no-cuda", "--total-timesteps", "8192", "--num-envs", "32", "--test-episodes", "8", "--torch-threads", "2"]
SHORT += ["--env-threads", "2"]


def run(script, folder, *more):
    p = subprocess.Popen(
        [sys.executable, str(script), *SHORT, *more],
        cwd=folder,
        # So that it can be stopped without stopping the tests.
        creationflags=getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0),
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
    assert p.returncode != 0 and "made for another environment. sees: compass" in said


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
    with pytest.warns(UserWarning, match="other versions.*distances: 0 there, 2 here"):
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


def table(folder):
    import csv

    return list(csv.DictReader((folder / "progress.csv").open()))


def test_a_training_can_be_stopped_and_goes_on(tmp_path):
    """Ctrl+C in the middle: everything is saved, and `--resume` finishes it. One pack holds the tries of both parts."""
    import tmds_py

    long = ["--total-timesteps", "4000000", "--name", "My first", "--sees", "car", "lidar(rays=8)", "compass"]
    p = run(PPO, tmp_path, *long, "--ghosts", "200")
    said = ""
    for line in p.stdout:
        said += line
        if line.startswith("step") and "0 episodes" not in line:
            break
    p.send_signal(getattr(signal, "CTRL_BREAK_EVENT", signal.SIGINT))
    said += p.communicate(timeout=300)[0]
    assert p.returncode == 0, said[-3000:]
    assert "stopping after this round" in said and "it writes at most" in said and "test, nothing learned" not in said
    stopped_at = int(re.search(r"stopped at step ([\d,]+) of 4,000,000", said)[1].replace(",", ""))
    name = re.search(r"--resume (runs/\S+)", said)[1]
    folder = tmp_path / name
    files = {f.name for f in folder.iterdir()}
    assert files >= {"agent.pt", "training.pt", "environment.toml", "tries.ghostpack"} and "test.toml" not in files
    first, rounds = tmds_py.Pack(folder / "tries.ghostpack"), table(folder)
    assert int(rounds[-1]["global_step"]) == stopped_at and first.check() == len(first)
    # As after a crash: the table is farther than what was saved.
    with (folder / "progress.csv").open("a") as f:
        f.write(f"{stopped_at + 4096},9,1,0,0,0,nan,0,0\n")

    # What it is can't be changed.
    p = run(PPO, tmp_path, "--resume", name, "--num-envs", "64")
    said = p.communicate(timeout=300)[0]
    assert p.returncode != 0 and "--num-envs can't be changed" in said and "--load" in said

    more = stopped_at + 3 * 4096
    p = subprocess.run(
        [sys.executable, str(PPO), "--resume", name, "--total-timesteps", str(more)],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        timeout=300,
    )
    assert p.returncode == 0, p.stderr[-3000:]
    assert f"everything is in {name}" in p.stdout and "test, nothing learned" in p.stdout
    steps = [int(row["global_step"]) for row in table(folder)]
    assert steps[: len(rounds)] == [int(row["global_step"]) for row in rounds] and sorted(set(steps)) == steps
    assert stopped_at < steps[-1] <= more
    second = tmds_py.Pack(folder / "tries.ghostpack")
    assert (second.training, second.name) == (first.training, "My first")
    assert second.rows["number"][-1] > first.rows["number"][-1] and second.check() == len(second)
    told = tomllib.loads((folder / "test.toml").read_text())
    assert told["steps"] == more and told["seeds"] == [1]
    assert [s["name"] for s in told["environment"]["sees"]] == ["car", "lidar", "compass"]
    kept = torch.load(folder / "training.pt", weights_only=True)
    assert kept["global_step"] == more and kept["part"] == 1
    assert not list(folder.glob("*.new"))

    p = run(PPO, tmp_path, "--resume", "runs/nothing")
    said = p.communicate(timeout=300)[0]
    assert p.returncode != 0 and "wants the folder of a training" in said


def test_what_is_written_has_a_limit(tmp_path):
    """The limit that is said at the beginning holds."""
    folder, said = done(run(PPO, tmp_path, "--ghosts", "0"))
    most = int(re.search(r"it writes at most (\d+) MB", said)[1])
    files = list((tmp_path / folder).iterdir())
    assert not [f for f in files if "tfevents" in f.name], "only if somebody asks for it"
    assert sum(f.stat().st_size for f in files) <= max(most, 1) * 2**20 and "tries.ghostpack" not in {
        f.name for f in files
    }
    for wrong in (["--ghosts", "3"], ["--ghosts", "30000"], ["--ghosts-mb", "9"]):
        p = run(PPO, tmp_path, *wrong)
        assert p.communicate(timeout=300)[0].strip().endswith("--ghosts-mb at most 8") and p.returncode != 0


def test_what_the_guide_says_can_be_typed(tmp_path):
    """Its longest command, on the made-up track, and every switch that it names."""
    import shlex

    text = GUIDE.read_text(encoding="utf-8")
    ppo = the_example()
    known = {f"--{f.name.replace('_', '-')}" for f in dataclasses.fields(ppo.Args)} | {"--copy", "--list"}
    said = [
        c
        for c in re.findall(r"`([^`\n]*)`|^(tmds.*)$", text, re.M)
        for c in c
        if "tmds-train" in c or c.startswith("--")
    ]
    named = {word for c in said for word in re.findall(r"(?<!\S)--[a-z-]+", c)}
    assert len(named) > 12 and {n.replace("--no-", "--") for n in named} <= known, named - known
    (long,) = [c for c in said if "--sees" in c]
    words = shlex.split(long)[1:]
    words[words.index("--track") + 1] = "made-up"
    folder, _ = done(run(PPO, tmp_path, *words))
    told = tomllib.loads((tmp_path / folder / "environment.toml").read_text())
    assert [p["name"] for p in told["sees"]] == ["car", "road", "lidar"] and told["sees"][2]["far_m"] == 120
    # The first page is one: as long as a screen.
    assert text.index("\n---\n") and len(text.split("\n---\n")[0].splitlines()) < 32


@pytest.mark.parametrize("wrong", [["--track", "Stadium Z9"], ["--track", "Stadium B1"], ["--sees", "lidr"]])
def test_a_mistake_is_one_sentence(tmp_path, wrong):
    env = {k: v for k, v in os.environ.items() if k != "TMDS_ROM"}
    p = subprocess.run(
        [sys.executable, str(PPO), *SHORT, *wrong], cwd=tmp_path, env=env, capture_output=True, text=True
    )
    assert p.returncode != 0 and "Traceback" not in p.stderr and len(p.stderr.strip().splitlines()) == 1, p.stderr
    assert not (tmp_path / "runs").exists()


def test_nothing_of_the_computer_is_in_what_is_kept(tmp_path):
    """Neither its name nor a folder, in no file and no file's name, with TensorBoard's curves as well."""
    pytest.importorskip("tensorboard")
    from tensorboard.backend.event_processing.event_accumulator import EventAccumulator

    import tmds_py

    private = tmp_path / "Private folder"
    private.mkdir()
    tmds_py.make(num_envs=1).save(private / "school.toml")
    folder, _ = done(run(PPO, tmp_path, "--tensorboard", "--env", str(private / "school.toml")))
    folder = tmp_path / folder
    assert sum("tfevents" in f.name for f in folder.iterdir()) == 1
    for f in folder.iterdir():
        for data in (f.name.encode(), f.read_bytes()):
            for word in (socket.gethostname(), "Private folder", str(tmp_path)):
                assert word.lower().encode() not in data.lower(), f"{word} in {f.name}"
    # It can be read, and goes on as one curve.
    once = [str(PPO), "--resume", folder.relative_to(tmp_path).as_posix(), "--total-timesteps", "16384"]
    subprocess.run([sys.executable, *once], cwd=tmp_path, check=True, capture_output=True, timeout=300)
    read = EventAccumulator(str(folder))
    read.Reload()
    assert [e.step for e in read.Scalars("losses/entropy")] == [4096, 8192, 12288, 16384]


def test_who_does_not_finish_gets_a_hint(tmp_path):
    ppo = the_example()
    stuck = [(0.0, 900.0 - i * 0.1) for i in range(60)]
    farther = [(0.0, 900.0 - i * 8) for i in range(60)]
    oftener = [(0.0, 900.0)] * 40 + [(0.05, 890.0)] * 20
    by_chance = [(0.0, 900.0)] * 20 + [(0.01, 890.0)] * 40
    go_on = "tmds-train --resume runs/x --total-timesteps 12000000"
    said = [ppo.hint(told, 1000.0, 0.0, go_on) for told in (stuck, farther, oftener, by_chance)]
    assert "no car has finished yet, and they have stopped" in said[0]
    assert "no car has finished yet, but" in said[1] and said[1].endswith(go_on)
    assert "few cars finish yet, but" in said[2] and "few cars finish yet, and they have stopped" in said[3]
    good = [(0.0, 900.0)] * 30 + [(0.6, 300.0)] * 30
    assert ppo.hint(good, 1000.0, 0.5, go_on) is None and ppo.hint(stuck, 1000.0, 0.9, go_on) is None
    assert ppo.hint(stuck[:5], 1000.0, None, go_on) is None
    # The place that it sends people to is there.
    assert "## Which tracks work" in GUIDE.read_text(encoding="utf-8")
    # And in a real run, too short to learn anything.
    _, said = done(run(PPO, tmp_path, "--total-timesteps", "49152", "--test-episodes", "0"))
    assert "no car has finished yet" in said


def test_the_command(tmp_path):
    """`tmds-train`: the same file, a copy of it to change, and the list of what can be picked."""

    def tmds_train(*more):
        return subprocess.run(
            [sys.executable, "-m", "tmds_py.train", *more], cwd=tmp_path, capture_output=True, text=True, timeout=300
        )

    p = tmds_train("--copy", "mine.py")
    assert p.returncode == 0 and (tmp_path / "mine.py").read_bytes() == PPO.read_bytes()
    assert "there already" in tmds_train("--copy", "mine.py").stderr
    said = tmds_train("--list").stdout
    assert all(word in said for word in ("--sees", "lidar:", "--pays", "closer:", "--ends", "stuck:"))
    p = tmds_train(*SHORT, "--pays", "closer", "time(-0.2)", "--ends", "stuck(3)")
    assert p.returncode == 0, p.stderr[-3000:]
    told = tomllib.loads(next(tmp_path.glob("runs/*/test.toml")).read_text())["environment"]
    assert [x["name"] for x in told["pays"]] == ["closer", "time"] and [x["name"] for x in told["ends"]] == ["stuck"]


assert os.path.exists(PPO)
