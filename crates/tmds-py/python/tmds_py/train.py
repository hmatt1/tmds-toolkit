"""`tmds-train`: teaches an agent to drive. It runs `example/ppo.py`: one file with everything in it, made to be copied and changed.

It has a folder of its own, because Python looks into the folder of the file that it starts first: our `cuda.py` would hide what PyTorch calls so."""

import importlib.util
import pathlib
import runpy
import shutil
import sys

PPO = pathlib.Path(__file__).with_name("example") / "ppo.py"
#: What ppo.py needs besides the package itself, as `pip install "tmds-py[train]"` brings it.
NEEDS = ("torch", "tyro")


def main() -> None:
    if sys.argv[1:2] == ["--copy"]:
        if len(sys.argv) != 3:
            raise SystemExit(
                "tmds-train --copy mine.py: the example as a file of your own, to change and to run with python"
            )
        to = pathlib.Path(sys.argv[2])
        if to.exists():
            raise SystemExit(f"{to} is there already")
        shutil.copyfile(PPO, to)
        print(f"{to} is yours now. Run it with: python {to}")
        return
    missing = [name for name in NEEDS if importlib.util.find_spec(name) is None]
    if missing:
        raise SystemExit(f'to train, {", ".join(missing)} is needed as well: pip install "tmds-py[train]" brings it')
    sys.argv[0] = "tmds-train"
    runpy.run_path(str(PPO), run_name="__main__")


if __name__ == "__main__":
    main()
