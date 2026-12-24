"""Builds the download for the system it runs on (docs/studio/downloads.md): the app, `tmds`, a text for people, and everybody's licences, in one archive.

    python tools/downloads/pack.py [--out FOLDER] [--version 0.1.0]

With `--version` it stops unless that is the number in Cargo.toml. The workflow `downloads.yml` calls the same script, so what is tried here is what is published.
It stops if a program holds a path of this computer, needs something that not every computer has, or comes with a package whose licence nobody has looked at.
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
WINDOWS = sys.platform == "win32"
TARGET = "x86_64-pc-windows-msvc" if WINDOWS else "x86_64-unknown-linux-gnu"
SYSTEM = "windows-x64" if WINDOWS else "linux-x86_64"
# What people see, and what it is built as.
PROGRAMS = {"TMDS toolkit.exe": "tmds-app.exe", "tmds.exe": "tmds.exe"} if WINDOWS else {"tmds-toolkit": "tmds-app", "tmds": "tmds"}
# The oldest glibc that the Linux programs may ask for: that of AlmaLinux 8, on which the workflow builds.
GLIBC = (2, 28)
LINUX_LIBRARIES = {"libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "librt.so.1", "libgcc_s.so.1", "ld-linux-x86-64.so.2"}

# All of these allow passing the programs on, if their text comes along. Another one has to be read by somebody before it is added here.
FINE = {
    "MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "Zlib", "BSL-1.0", "Unicode-3.0",
    "Unlicense", "CC0-1.0", "OFL-1.1", "Ubuntu-font-1.0",
}
# Packages that bring fonts, with the names of the texts about them. Their own licence need not say it: sctk-adwaita only says MIT.
FONTS = {
    "epaint_default_fonts": r"fonts[\\/].*\.txt",
    "sctk-adwaita": None,
}
CANTARELL = """The font Cantarell in it:
Copyright (c) 2009-2011, Understanding Limited (dave@understandinglimited.com),
Copyright (c) 2010-2011, Jakub Steiner (jimmac@gmail.com).
This Font Software is licensed under the SIL Open Font License, Version 1.1: the text that begins with "SIL OPEN FONT LICENSE" below."""


def run(*command, **how):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf-8", **how).stdout


def read(path):
    with open(path, "rb") as f:
        return f.read()


# --- building ---


def build(commit):
    """The folder with the programs."""
    target_dir = os.path.join(ROOT, "target", "downloads")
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
    env = {**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags), "CARGO_PROFILE_RELEASE_STRIP": "true", "TMDS_COMMIT": commit}
    env.pop("RUSTFLAGS", None)
    command = ["cargo", "build", "--release", "--locked", "--target", TARGET, "--target-dir", target_dir, "-p", "tmds-app", "-p", "tmds-cli", "--features", "tmds-app/no-console"]
    start = time.time()
    subprocess.run(command, cwd=ROOT, check=True, env=env)
    print(f"built in {time.time() - start:.0f} s", flush=True)
    return os.path.join(target_dir, TARGET, "release"), [was for was, _ in places]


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
    if max(versions) > GLIBC:
        sys.exit(f"{name}: it needs glibc {max(versions)}, newer than {GLIBC}. Build it on an older system")


def linux_libraries(path):
    needed = set(re.findall(r"\(NEEDED\).*\[(.+?)\]", run("readelf", "-d", path)))
    if needed - LINUX_LIBRARIES:
        sys.exit(f"{path}: it needs {sorted(needed - LINUX_LIBRARIES)}")


# --- licences ---


def is_fine(expression):
    """Whether everything that has to be kept can be: of `A OR B` one is enough."""
    parts = re.sub(r"[()]", "", expression.replace("/", " OR ")).split(" AND ")
    return all(any(one.strip() in FINE for one in part.split(" OR ")) for part in parts)


def packages():
    """Everything that is in the programs, with where its files are."""
    listed = run("cargo", "tree", "--locked", "--target", TARGET, "-p", "tmds-app", "-p", "tmds-cli", "-e", "normal", "--prefix", "none", "-f", "{p}")
    names = {tuple(line.split(" ")[:2]) for line in listed.splitlines() if line.strip()}
    all_ = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))["packages"]
    ours = [p for p in all_ if (p["name"], "v" + p["version"]) in names and p["source"]]
    return sorted(ours, key=lambda p: (p["name"], p["version"]))


def texts_of(package):
    folder = os.path.dirname(package["manifest_path"])
    files = [os.path.relpath(os.path.join(way, n), folder) for way, _, names in os.walk(folder) for n in names]
    # What is only there for tests and examples is not in the program.
    files = [f for f in files if not re.match(r"(?i)(tests?|examples?|docs?|benches)[\\/]", f)]
    has_fonts = any(re.search(r"(?i)\.(ttf|otf|ttc|woff2?)$", f) for f in files)
    if has_fonts and package["name"] not in FONTS:
        sys.exit(f"{package['name']} brings a font: find its licence, and add it to FONTS")
    about = r"(?i)(licen[cs]e|copying|notice|copyright|unlicense)"
    fonts = FONTS.get(package["name"])
    found = [f for f in files if re.match(about, os.path.basename(f)) or (fonts and re.fullmatch(fonts, f))]
    texts = []
    for f in sorted(found):
        with open(os.path.join(folder, f), encoding="utf-8", errors="replace") as t:
            texts.append(t.read().replace("\r\n", "\n").strip("\n"))
    if package["name"] == "sctk-adwaita":
        texts.append(CANTARELL)
    return texts


STANDARD = {"Apache-2.0": "apache license\nversion 2.0", "BSL-1.0": "boost software license - version 1.0", "OFL-1.1": "sil open font license version 1.1"}


def licences():
    all_ = packages()
    unknown = [f"{p['name']} {p['version']}: {p['license']}" for p in all_ if not is_fine(p["license"] or "?")]
    if unknown:
        sys.exit("licences that nobody has looked at yet:\n" + "\n".join(unknown))
    texts = {p["id"]: texts_of(p) for p in all_}
    numbers, order = {}, []

    def number(text):
        key = re.sub(r"\s+", " ", text)
        if key not in numbers:
            order.append(text)
            numbers[key] = len(order)
        return numbers[key]

    def standard(name):
        """The licence itself, out of a package that has it."""
        for text in (t for all_texts in texts.values() for t in all_texts):
            if STANDARD[name] in re.sub(r"[ \t]+", " ", re.sub(r"\n\s+", "\n", text.lower())):
                return text
        sys.exit(f"no package has the text of {name}")

    lines, without = [], []
    for p in all_:
        mine = texts[p["id"]]
        if not mine:
            # Some packages forget their texts. Those of today all allow one of these two, which need no name beside them.
            fits = [n for n in ("Apache-2.0", "BSL-1.0") if n in re.split(r" OR |/", p["license"])]
            if not fits:
                sys.exit(f"{p['name']}: there is no licence text in it")
            without.append(p["name"])
            mine = [standard(fits[0])]
        if p["name"] == "sctk-adwaita":
            number(standard("OFL-1.1"))
        at = ", ".join(str(number(t)) for t in mine)
        lines.append(f"{p['name']} {p['version']}: {p['license']} (text {at})\n    {p['repository'] or ''}")
    head = (
        "The toolkit is made with these libraries and fonts. Thank you to everybody who has made them.\n"
        "Their licences are below, each once, with the numbers that are named here. Where there is a choice (OR), all texts are here.\n"
        "Rust's own library is in \"Rust.html\".\n"
    )
    body = "\n\n".join(f"{'=' * 100}\n{n}\n{'=' * 100}\n\n{t}" for n, t in enumerate(order, 1))
    print(f"licences: {len(all_)} packages, {len(order)} texts; without a text of their own: {', '.join(without)}")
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

    others = licences()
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

    os.makedirs(a.out, exist_ok=True)
    path = pack(f"tmds-toolkit-{number}-{SYSTEM}", files, a.out, when)
    try_it(path, version)
    for name, (data, _) in files.items():
        print(f"  {len(data):>10}  {name}")
    print(f"{hashlib.sha256(read(path)).hexdigest()}  {os.path.basename(path)}  {os.path.getsize(path)} bytes")


if __name__ == "__main__":
    main()
