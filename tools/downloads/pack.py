"""Builds the download for the system it runs on (docs/studio/downloads.md): the app, `tmds`, a text for people, and everybody's licences, in one archive.

    python tools/downloads/pack.py [--out FOLDER] [--version 0.1.0] [--practice]

With `--practice` it does everything, keeps nothing, and only says what would still be in the way. With `--version` it stops unless that is the number in Cargo.toml. The workflow `downloads.yml` calls the same script, so what is tried here is what is published.
It stops if a program holds a path of this computer, needs something that not every computer has, or comes with a package whose licence is not settled (tools/licences.py).
Only Python's own library is needed. Windows (x64) and Linux (x86_64).
"""

import argparse
import datetime
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools"))
import licences  # noqa: E402

WINDOWS = sys.platform == "win32"
TARGET = "x86_64-pc-windows-msvc" if WINDOWS else "x86_64-unknown-linux-gnu"
SYSTEM = "windows-x64" if WINDOWS else "linux-x86_64"
# What people see, and what it is built as.
PROGRAMS = {"TMDS toolkit.exe": "tmds-app.exe", "tmds.exe": "tmds.exe"} if WINDOWS else {"tmds-toolkit": "tmds-app", "tmds": "tmds"}
# The oldest glibc that the Linux programs may ask for: that of AlmaLinux 8, on which the workflow builds.
GLIBC = (2, 28)
LINUX_LIBRARIES = {"libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "librt.so.1", "libgcc_s.so.1", "ld-linux-x86-64.so.2"}

def run(*command, **how):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf-8", **how).stdout


def read(path):
    with open(path, "rb") as f:
        return f.read()


# --- building ---


def without_paths(target_dir):
    """What the compiler has to be told so that no path of this computer gets into what it builds, and these paths."""
    home = os.path.expanduser("~")
    cargo = os.environ.get("CARGO_HOME") or os.path.join(home, ".cargo")
    rustup = os.environ.get("RUSTUP_HOME") or os.path.join(home, ".rustup")
    # The last one that fits counts, so the longest come last.
    places = [(home, "home"), (rustup, "rustup"), (cargo, "cargo"), (ROOT, "toolkit"), (target_dir, "target")]
    registry = os.path.join(cargo, "registry", "src")
    places += [(os.path.join(registry, d), "packages") for d in (os.listdir(registry) if os.path.isdir(registry) else [])]
    flags = [f"--remap-path-prefix={was}={now}" for was, now in places]
    if WINDOWS:
        # Else it would need Microsoft's Visual C++ files, which many computers do not have.
        flags += ["-C", "target-feature=+crt-static"]
    return flags, [was for was, _ in places]


def build(commit):
    """The folder with the programs."""
    target_dir = os.path.join(ROOT, "target", "downloads")
    flags, places = without_paths(target_dir)
    env = {**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags), "CARGO_PROFILE_RELEASE_STRIP": "true", "TMDS_COMMIT": commit}
    env.pop("RUSTFLAGS", None)
    command = ["cargo", "build", "--release", "--locked", "--target", TARGET, "--target-dir", target_dir, "-p", "tmds-app", "-p", "tmds-cli", "--features", "tmds-app/no-console"]
    start = time.time()
    subprocess.run(command, cwd=ROOT, check=True, env=env)
    print(f"built in {time.time() - start:.0f} s", flush=True)
    return os.path.join(target_dir, TARGET, "release"), places


def look_into(name, data, places):
    """No path of this computer, and nothing that a computer may not have."""
    low = data.lower()
    for place in {*places, os.path.join("C:\\", "Users") + "\\"}:
        for way in {place, place.replace("\\", "/")}:
            for coded in (way.lower().encode(), way.lower().encode("utf-16-le")):
                at = low.find(coded)
                if at >= 0:
                    sys.exit(f"{name}: there is a path of this computer in it: {data[max(0, at - 60):at + 160]!r}")
    if WINDOWS:
        found = re.search(rb"(?i)(vcruntime|msvcp|ucrtbase|api-ms-win-crt)[\w-]*\.dll", data)
        if found:
            sys.exit(f"{name}: it needs {found[0].decode()}, which not every computer has")
        return
    versions = {tuple(map(int, v.split(b"."))) for v in re.findall(rb"GLIBC_(\d+\.\d+)", data)}
    if max(versions, default=(0,)) > GLIBC:
        sys.exit(f"{name}: it needs glibc {max(versions)}, newer than {GLIBC}. Build it on an older system")


def linux_libraries(path):
    needed = set(re.findall(r"\(NEEDED\).*\[(.+?)\]", run("readelf", "-d", path)))
    if needed - LINUX_LIBRARIES:
        sys.exit(f"{path}: it needs {sorted(needed - LINUX_LIBRARIES)}")


# --- licences ---


def licences_text(practice):
    return written(*licences.collect(TARGET, ["tmds-app", "tmds-cli"], practice))


def written(listed, texts):
    """What `licences.collect` has found, as a text for people."""
    lines = []
    for p, chosen, numbers in listed:
        choice = "" if all(len(part) == 1 for part in licences.offers(p["license"])) else f", chosen out of {p['license']}"
        lines.append(f"{p['name']} {p['version']}: {' and '.join(chosen)}{choice} (text {', '.join(map(str, numbers))})\n    {p['repository'] or ''}")
    head = (
        "The toolkit is made with these libraries, and the fonts that some of them bring. Thank you to everybody who has made them.\n"
        "Their licences are below, each once, with the numbers that are named here. Many can be used under one licence or another: then it says which one we have chosen.\n"
        "Rust's own library is in \"Rust.html\".\n"
    )
    body = "\n\n".join(f"{'=' * 100}\n{n}\n{'=' * 100}\n\n{t}" for n, t in enumerate(texts, 1))
    print(f"licences: {len(listed)} libraries, {len(texts)} texts")
    return head + "\n" + "\n".join(lines) + "\n\n" + body + "\n"


# --- the archive ---


def pack(name, files, out, when):
    """All of it in one folder. The same files give the same archive."""
    if WINDOWS:
        path = os.path.join(out, name + ".zip")
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for file, (data, _) in files.items():
                info = zipfile.ZipInfo(f"{name}/{file}", when.timetuple()[:6])
                info.compress_type = zipfile.ZIP_DEFLATED
                z.writestr(info, data, compresslevel=9)
        return path
    path = os.path.join(out, name + ".tar.gz")
    import gzip

    with open(path, "wb") as f, gzip.GzipFile("", "wb", 9, f, mtime=0) as g, tarfile.open(fileobj=g, mode="w") as t:
        for file, (data, runs) in files.items():
            info = tarfile.TarInfo(f"{name}/{file}")
            info.size, info.mtime, info.mode = len(data), int(when.timestamp()), 0o755 if runs else 0o644
            t.addfile(info, io.BytesIO(data))
    return path


def try_it(path, version):
    """Unpacks it somewhere else, and asks both programs who they are. No window is opened."""
    with tempfile.TemporaryDirectory() as somewhere:
        if WINDOWS:
            shutil.unpack_archive(path, somewhere)
        else:
            with tarfile.open(path) as t:
                t.extractall(somewhere)
        folder = os.path.join(somewhere, os.listdir(somewhere)[0])
        for name, built in PROGRAMS.items():
            said = subprocess.run([os.path.join(folder, name), "--version"], capture_output=True, text=True, timeout=60)
            wanted = f"{'tmds-app' if 'app' in built else 'tmds'} {version}"
            if said.returncode or said.stdout.strip() != wanted:
                sys.exit(f"{name} --version: {said}, and not {wanted}")
        if WINDOWS:
            # As by a double click: from another folder, and on a computer that does not look into the open one.
            env = {**os.environ, "NoDefaultCurrentDirectoryInExePath": "1"}
            said = subprocess.run(["cmd", "/c", os.path.join(folder, "Command line.cmd")], cwd=somewhere, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
            if "Usage: tmds" not in said.stdout or said.stderr.strip():
                sys.exit(f"Command line.cmd: {said}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", default=os.path.join(ROOT, "dist"))
    p.add_argument("--version", help="stops unless this is the number in Cargo.toml")
    p.add_argument("--practice", action="store_true", help="keeps nothing of it")
    a = p.parse_args()
    number = re.search(r'^\[workspace\.package\]\nversion = "(.+?)"', read(os.path.join(ROOT, "Cargo.toml")).decode().replace("\r\n", "\n"), re.M)[1]
    if a.version and a.version != number:
        sys.exit(f"Cargo.toml says {number}, and not {a.version}. Change it there first, and in Cargo.lock (cargo check does that)")
    commit = run("git", "rev-parse", "--short=7", "HEAD").strip()
    when = datetime.datetime.fromtimestamp(int(run("git", "log", "-1", "--format=%ct")), datetime.timezone.utc)
    if run("git", "status", "--porcelain").strip():
        commit += ", changed"
    version = f"{number} ({commit})"
    print(f"{version}, {TARGET}", flush=True)

    others = licences_text(a.practice)
    folder, places = build(commit)
    files = {}
    for name, built in PROGRAMS.items():
        data = read(os.path.join(folder, built))
        look_into(name, data, places)
        if not WINDOWS:
            linux_libraries(os.path.join(folder, built))
        files[name] = (data, True)

    def text(data):
        data = data.replace("\r\n", "\n")
        return (data.replace("\n", "\r\n") if WINDOWS else data).encode()

    about = read(os.path.join(HERE, f"read-me-{'windows' if WINDOWS else 'linux'}.txt")).decode()
    files["READ ME.txt"] = (text(about.replace("{VERSION}", version)), False)
    if WINDOWS:
        files["Command line.cmd"] = (text(read(os.path.join(HERE, "command-line.cmd")).decode()), False)
    files["Licences/The toolkit.txt"] = (text(read(os.path.join(ROOT, "LICENSE")).decode()), False)
    files["Licences/Libraries and fonts.txt"] = (text(others), False)
    rust = os.path.join(run("rustc", "--print", "sysroot").strip(), "share", "doc", "rust", "COPYRIGHT-library.html")
    files["Licences/Rust.html"] = (read(rust), False)

    with tempfile.TemporaryDirectory() as nowhere:
        out = nowhere if a.practice else a.out
        os.makedirs(out, exist_ok=True)
        path = pack(f"tmds-toolkit-{number}-{SYSTEM}", files, out, when)
        try_it(path, version)
        for name, (data, _) in files.items():
            print(f"  {len(data):>10}  {name}")
        print(f"{hashlib.sha256(read(path)).hexdigest()}  {os.path.basename(path)}  {os.path.getsize(path)} bytes")
    if a.practice:
        print("For practice: nothing of it was kept.")


if __name__ == "__main__":
    main()
