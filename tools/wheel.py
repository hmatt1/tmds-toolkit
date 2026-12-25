"""Builds the wheel of tmds-py for the system it runs on (docs/training.md): one file for `pip install`, for every Python from 3.11 on, with everybody's licences.

    python tools/wheel.py [--out FOLDER] [--try]

`--try` installs it into a Python environment of its own, elsewhere, and drives a few cars. The workflow `python.yml` calls the same script, so what is tried here is
what is built there. It stops if there is a path of this computer in it, or if it needs something that not every computer has.
It needs Rust and maturin (`pip install maturin`), and otherwise only Python's own library. Windows (x64) and Linux (x86_64). The card's kernels are not in it.
"""

import argparse
import glob
import os
import shutil
import subprocess
import sys
import tempfile
import venv
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "tools"), os.path.join(ROOT, "tools", "downloads")]
import licences  # noqa: E402
import pack  # noqa: E402

CRATE = os.path.join(ROOT, "crates", "tmds-py")
#: Only there while the wheel is built.
TEXTS = os.path.join(CRATE, "python", "tmds_py", "licences")

TRY = """
import numpy as np, tmds_py
envs = tmds_py.make(num_envs=8, ends=[tmds_py.ends.time_limit(2)])
recorder = envs.record("try.ghostpack")
envs.reset(seed=1)
for k in range(40):
    envs.step(np.full(8, 1))
envs.close()
pack = tmds_py.Pack("try.ghostpack")
assert len(pack) == 8 and pack.check() == 8, len(pack)
print("it drives:", tmds_py.__file__)
"""


def write_licences():
    listed, texts = licences.collect(pack.TARGET, ["tmds-py"], features=["tmds-py/python"])
    os.makedirs(TEXTS)
    with open(os.path.join(TEXTS, "Libraries.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(pack.written(listed, texts))
    shutil.copyfile(os.path.join(ROOT, "LICENSE"), os.path.join(TEXTS, "The toolkit.txt"))
    rust = os.path.join(pack.run("rustc", "--print", "sysroot").strip(), "share", "doc", "rust", "COPYRIGHT-library.html")
    shutil.copyfile(rust, os.path.join(TEXTS, "Rust.html"))


def build(out):
    """The wheel, alone in `out`."""
    target_dir = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "target", "w")
    flags, places = pack.without_paths(target_dir)
    env = {**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags), "CARGO_TARGET_DIR": target_dir}
    env.pop("RUSTFLAGS", None)
    command = [sys.executable, "-m", "maturin", "build", "--release", "--strip", "--locked", "--target", pack.TARGET, "--interpreter", sys.executable, "--out", out]
    subprocess.run(command, cwd=CRATE, check=True, env=env)
    (path,) = glob.glob(os.path.join(out, "*.whl"))
    return path, places


def look_into(path, places):
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        for name in names:
            pack.look_into(name, z.read(name), places)
        native = [n for n in names if n.endswith((".pyd", ".so"))]
        if len(native) != 1 or any(n.endswith((".pdb", ".pyc")) or "/runs/" in n for n in names):
            sys.exit(f"something is in the wheel that does not belong there, or missing: {names}")
        for needed in ("tmds_py/licences/Libraries.txt", "tmds_py/example/ppo.py", "tmds_py/example/LICENSE-CleanRL"):
            if needed not in names:
                sys.exit(f"{needed} is not in the wheel")
        if not pack.WINDOWS:
            with tempfile.TemporaryDirectory() as somewhere:
                pack.linux_libraries(z.extract(native[0], somewhere))


def try_it(path):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as somewhere:
        venv.create(os.path.join(somewhere, "venv"), with_pip=True)
        python = os.path.join(somewhere, "venv", "Scripts" if pack.WINDOWS else "bin", "python")
        subprocess.run([python, "-m", "pip", "install", "--quiet", "--disable-pip-version-check", path], cwd=somewhere, check=True)
        env = {k: v for k, v in os.environ.items() if k not in ("PYTHONPATH", "TMDS_ROM")}
        subprocess.run([python, "-c", TRY], cwd=somewhere, check=True, env=env)
        # Without PyTorch it says what is missing.
        said = subprocess.run([python, "-m", "tmds_py.train"], cwd=somewhere, env=env, capture_output=True, text=True)
        if 'pip install "tmds-py[train]"' not in said.stderr:
            sys.exit(f"tmds-train without PyTorch: {said}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", default=os.path.join(ROOT, "dist"))
    p.add_argument("--try", dest="tries", action="store_true", help="installs it elsewhere and drives")
    a = p.parse_args()
    shutil.rmtree(TEXTS, ignore_errors=True)
    with tempfile.TemporaryDirectory() as fresh:
        try:
            write_licences()
            path, places = build(fresh)
        finally:
            shutil.rmtree(TEXTS, ignore_errors=True)
        look_into(path, places)
        if a.tries:
            try_it(path)
        os.makedirs(a.out, exist_ok=True)
        done = shutil.copy(path, a.out)
    print(f"{done}  {os.path.getsize(done) / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
