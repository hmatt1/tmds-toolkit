"""The whole check of the toolkit on this computer, at two levels (docs/development.md, *Checks*).

    python tools/check.py quick     some minutes: before every commit
    python tools/check.py full      everything there is: before a merge

It builds once into one folder and runs the programs with the tests side by side, those of the app split over several processes. At the end there is
one short summary; what failed is named there with its last words, and all that was said is in `check/` in the build folder.

The paths come from the environment (TMDS_ROM and so on). `full` does not begin without them. `quick` leaves out what needs a missing one, and says so.
"""

import argparse
import concurrent.futures as futures
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = os.name == "nt"
GB = 1 << 30

# Less free room than this, and nothing begins: other builds on this disk need some, too.
FREE_GB = 60
# A build folder that is larger is emptied before the next build.
MOST_GB = 25

# What `full` needs, and what `quick` leaves out what needs it.
INPUTS = ["TMDS_ROM", "TMDS_DECOMP_DIR", "TMDS_EMULATOR_TRACES", "TMDS_OWN_BLOCK_TRACES", "TMDS_BLENDER"]

# In neither level, with the reason. The table in docs/development.md has them as well.
LEFT_OUT = {
    "a_film_from_elsewhere": "looks at a film that somebody names",
    "tracks::film_making_tests::write_the_browsers_film": "writes the film that tests/browser/films.py compares with",
    "app::save_tests::on_track_tests::hunting_tests::on_built::nations_tests::write_files_for_browser_visits": "writes the files that tests/browser/visits.py brings along",
    "app::save_tests::on_track_tests::hunting_tests::on_built::own_on_built_tests::into_game_tests::write_files_for_browser_visits_into_the_game": "writes the files that tests/browser/visits.py brings along",
    "tracks::film_making_tests::write_a_training_to_show": "writes a film of a training to look at",
    "tracks::walk_tests::times::write_larger_packs": "writes packs for measuring",
}

# Only in `full`: `program test`, where the test may end with *.
SLOW = Path(__file__).with_name("check_slow.txt")

# Tests that share the graphics card wait for each other within a process. So these programs run in so many processes, each with one test at a time.
SPLIT = {"tmds-app:tmds-app": 16}
# No longer than this for one of these processes.
PATIENCE = 20 * 60
# So long may a line of a command be on Windows.
LINE = 30_000


def words(seconds):
    return f"{int(seconds) // 60} min {int(seconds) % 60:02} s" if seconds >= 60 else f"{seconds:.1f} s"


def end(p):
    """Ends a program with all that it has started: what is left of them would hold our line to it open."""
    if WINDOWS:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
    else:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


class Check:
    def __init__(self, args):
        self.level = args.level
        self.jobs, self.threads, self.only = args.jobs, args.threads, args.only
        self.target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target" / "w").absolute()
        self.out = self.target / "check"
        self.failed = []  # (what, last words)
        self.lines = []
        self.said = threading.Lock()
        self.running = set()
        self.is_over = False
        self.env = dict(os.environ, CARGO_TARGET_DIR=str(self.target), CARGO_TERM_COLOR="never", NO_COLOR="1")
        if self.level == "full":
            # A test that finds no graphics card fails, and does not only say so.
            self.env["TMDS_REQUIRE_GPU"] = "1"

    def say(self, text):
        with self.said:
            print(text, flush=True)

    def note(self, what, seconds, bad, more=""):
        line = f"{'FAILED' if bad else 'ok':7}{what:42}{words(seconds):>13}  {more}".rstrip()
        self.lines.append(line)
        self.say(line)

    def run(self, command, cwd=ROOT, env=None, patience=PATIENCE, both=True):
        """Runs a program at low priority; its exit code and what it has said. It ends with us."""
        how = {"creationflags": subprocess.BELOW_NORMAL_PRIORITY_CLASS | subprocess.CREATE_NO_WINDOW} if WINDOWS else {"start_new_session": True}
        errors = subprocess.STDOUT if both else subprocess.DEVNULL
        with subprocess.Popen(command, cwd=cwd, env=env or self.env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=errors, **how) as p:
            with self.said:
                self.running.add(p)
                if self.is_over:
                    end(p)
            try:
                said, _ = p.communicate(timeout=patience)
                code = p.returncode
            except subprocess.TimeoutExpired:
                end(p)
                said, code = p.communicate()[0], "it took too long"
            finally:
                with self.said:
                    self.running.discard(p)
        return code, said.decode("utf-8", "replace").replace("\r\n", "\n")

    def stop(self):
        with self.said:
            self.is_over = True
            for p in self.running:
                end(p)

    def step(self, name, command, env=None, forbidden=None):
        """One command that has to work. `forbidden`: words that it must not say."""
        begin = time.time()
        try:
            env = dict(self.env, **(env or {}))
            code, said = self.run(command, env={k: v for k, v in env.items() if v is not None})
        except OSError as e:
            code, said = "it can't be started", str(e)
        (self.out / f"{re.sub('[^a-z0-9]+', '-', name.lower()).strip('-')}.txt").write_text(said, encoding="utf-8")
        bad = code != 0 or (forbidden is not None and forbidden in said)
        self.note(name, time.time() - begin, bad)
        if bad:
            lines = said.splitlines()
            first = next((i for i, l in enumerate(lines) if re.match(r"error|warning|Diff in", l) or (forbidden or "\0") in l), max(0, len(lines) - 12))
            self.failed.append((name, "\n".join(lines[first:first + 12])))
        return not bad

    # The room on the disk

    def make_room(self):
        self.target.mkdir(parents=True, exist_ok=True)
        free = shutil.disk_usage(self.target).free / GB
        if free < FREE_GB:
            sys.exit(f"Only {free:.0f} GB are free on the disk of the build folder, and the check begins with {FREE_GB} GB or more. Nothing was done.")
        size = size_of(self.target)
        # What only makes the next build quicker goes first.
        for what in ["incremental", None]:
            if size <= MOST_GB * GB:
                break
            # The first is only there if cargo has made the folder itself, and not if this check has.
            if not any((self.target / name).is_file() for name in ["CACHEDIR.TAG", ".rustc_info.json"]):
                sys.exit(f"The build folder has {size / GB:.0f} GB, more than {MOST_GB}, and does not look like one of cargo's. Nothing was deleted.")
            self.say(f"The build folder has {size / GB:.1f} GB, more than {MOST_GB}: {'what speeds up the next build' if what else 'everything in it'} is deleted.")
            gone = self.target.glob(f"**/{what}") if what else self.target.iterdir()
            for folder in [g for g in gone if g.is_dir()]:
                shutil.rmtree(folder, ignore_errors=True)
            size = size_of(self.target)
        self.out.mkdir(parents=True, exist_ok=True)
        for old in self.out.glob("*.txt"):
            old.unlink()

    # The tests

    def build(self):
        """The programs with the tests: name, file and folder of the package."""
        begin = time.time()
        code, said = self.run(["cargo", "test", "--workspace", "--locked", "--no-run", "--message-format=json-render-diagnostics"], both=False)
        programs = []
        for line in said.splitlines():
            m = json.loads(line) if line.startswith("{") else {}
            if m.get("executable") and m["profile"]["test"]:
                package = Path(m["manifest_path"]).parent
                programs.append((f"{package.name}:{m['target']['name']}", m["executable"], package))
        self.note("Build of the tests", time.time() - begin, code != 0)
        if code != 0:
            _, said = self.run(["cargo", "test", "--workspace", "--locked", "--no-run"])
            (self.out / "build-of-the-tests.txt").write_text(said, encoding="utf-8")
            at = re.search(r"^error", said, re.M)
            self.failed.append(("Build of the tests", said[at.start() if at else -1500:][:1500]))
        return sorted(p for p in programs if not self.only or self.only in p[0]) if code == 0 else []

    def tests_env(self, package, threads=1):
        return dict(self.env, CARGO_MANIFEST_DIR=str(package), RUSTC_BOOTSTRAP="1", RUST_TEST_THREADS=str(threads), TMP=self.temp, TEMP=self.temp, TMPDIR=self.temp)

    def choose(self, program, exe, package, slow):
        """Which of its tests run at this level."""
        code, said = self.run([exe, "--list", "--format", "json", "-Z", "unstable-options"], cwd=package, env=self.tests_env(package))
        found = [json.loads(l) for l in said.splitlines() if l.startswith("{")]
        found = [m for m in found if m.get("type") == "test" and m.get("event") == "discovered"]
        if code != 0:
            self.failed.append((program, f"its tests can't be listed: {said[-800:]}"))
        for s in slow:
            if s[0] == program and code == 0 and not any(slow_one(s, program, m["name"]) for m in found):
                self.failed.append((SLOW.name, f"no test is called so: {' '.join(s)}"))
        chosen = []
        for m in found:
            name, why = m["name"], m.get("ignore_message") or ""
            missing = [v for v in self.missing if re.search(rf"\b{v}\b", why)]
            if name in LEFT_OUT or "checks nothing" in why:
                self.count["in neither level"] += 1
            elif missing or (self.no_ffmpeg and "ffmpeg" in why):
                self.count["without what they need"] += 1
            elif self.level == "quick" and any(slow_one(s, program, name) for s in slow):
                self.count["only in full"] += 1
            else:
                chosen.append(name)
        return chosen

    def parts(self, program, tests, times):
        """The tests of a program for one process each: about the same time for all, and none with a line that is too long."""
        n = SPLIT.get(program, 1)
        parts = [[0.0, 0, []] for _ in range(n)]
        known = times.get(program, {})
        for t in sorted(tests, key=lambda t: -known.get(t, 0.1)):
            fits = [p for p in parts if p[1] + len(t) + 3 < LINE]
            if not fits:
                parts.append([0.0, 0, []])
                fits = parts[-1:]
            p = min(fits, key=lambda p: p[0])
            p[0] += known.get(t, 0.1)
            p[1] += len(t) + 3
            p[2].append(t)
        return [(p[0], p[2]) for p in parts if p[2]]

    def run_part(self, program, exe, package, tests):
        begin = time.time()
        command = [exe, "--include-ignored", "--exact", "-Z", "unstable-options", "--report-time", "--format", "json", *tests]
        threads = 1 if program in SPLIT else self.threads
        code, said = self.run(command, cwd=package, env=self.tests_env(package, threads))
        seen = {}
        for line in said.splitlines():
            try:
                m = json.loads(line) if line.startswith("{") else {}
            except ValueError:
                continue
            if m.get("type") == "test" and m.get("event") in ("ok", "failed"):
                seen[m["name"]] = (m["event"] == "ok", m.get("exec_time", 0.0), m.get("stdout") or "")
        return code, seen, said, time.time() - begin

    def tests(self, programs):
        begin = time.time()
        at = self.out / "times.json"
        times = json.loads(at.read_text(encoding="utf-8")) if at.is_file() else {}
        slow = [l.split("#")[0].split() for l in SLOW.read_text(encoding="utf-8").splitlines()]
        slow = [s for s in slow if s]
        with futures.ThreadPoolExecutor(16) as pool:
            chosen = list(pool.map(lambda p: self.choose(*p, slow), programs))
        work = []
        for (program, exe, package), tests in zip(programs, chosen):
            work += [(guess, program, exe, package, part) for guess, part in self.parts(program, tests, times)]
        # The longest first, so that nothing long is left at the end.
        longest = lambda w: max([times.get(w[1], {}).get(t, 0) for t in w[4]] + [w[0] / (1 if w[1] in SPLIT else self.threads)])
        work.sort(key=lambda w: -longest(w))
        good, bad, no_word = 0, [], False
        times["processes"] = {}
        with futures.ThreadPoolExecutor(self.jobs) as pool:
            done = {pool.submit(self.run_part, *w[1:]): w for w in work}
            for f in futures.as_completed(done):
                _, program, exe, package, tests = done[f]
                code, seen, said, took = f.result()
                times.setdefault(program, {}).update({t: round(s[1], 2) for t, s in seen.items()})
                times["processes"][f"{program} {tests[0]}"] = round(took, 1)
                good += sum(s[0] for s in seen.values())
                bad += [(program, exe, package, t, s[2]) for t, s in seen.items() if not s[0]]
                silent = [t for t in tests if t not in seen]
                if silent or (code != 0 and all(s[0] for s in seen.values())):
                    no_word = True
                    self.failed.append((program, f"ended with \"{code}\", without a word about {len(silent)} tests, such as {', '.join(silent[:5])}\n{said[-300:]}"))
        # Alone and once more: that does not make it good, but it says where to look.
        for program, exe, package, test, said in sorted(bad, key=lambda b: b[:1] + b[3:4]):
            (self.out / f"{re.sub('[^A-Za-z0-9_]+', '-', f'{program} {test}')[-120:]}.txt").write_text(said, encoding="utf-8")
            _, again, _, _ = self.run_part(program, exe, package, [test])
            alone = "alone it works: it depends on time or on others" if again.get(test, (False,))[0] else "alone it fails as well"
            panic = said.find("panicked at")
            self.failed.append((f"{program} {test}", f"({alone})\n{said[max(0, panic):][:900].strip()}"))
        at.write_text(json.dumps(times, indent=0), encoding="utf-8")
        self.note(f"{good} tests, {len(work)} processes", time.time() - begin, bool(bad) or no_word, ", ".join(f"{n} {what}" for what, n in self.count.items() if n))

    # All of it

    def lints(self):
        clippy = lambda *a: ["cargo", "clippy", *a, "--locked", "--", "-D", "warnings"]
        wasm = ["--target", "wasm32-unknown-unknown"]
        # A function in crates/tmds-app/clippy.toml that egui no longer has is only a warning, and forbids nothing any more.
        gone = "does not refer to a reachable function"
        self.step("Clippy", clippy("--workspace", "--all-targets"), forbidden=gone)
        self.step("Clippy (app, WebAssembly)", clippy("-p", "tmds-app", *wasm), forbidden=gone)
        self.step("Clippy (video, WebAssembly)", clippy("-p", "tmds-video", *wasm))
        self.step("Clippy (models, without graphics)", clippy("-p", "tmds-models"))
        if self.level == "full":
            self.step("Clippy (app, review renders)", clippy("-p", "tmds-app", "--features", "review-renders", "--all-targets"))
            self.step("Clippy (app, tests in the browser)", clippy("-p", "tmds-app", *wasm, "--features", "browser-tests"))
            # Without the game's own code, which only a C++ compiler for Linux could build.
            linux = {"PKG_CONFIG_ALLOW_CROSS": "1", "TMDS_DECOMP_DIR": None}
            self.step("Clippy (Linux)", clippy("--workspace", "--target", "x86_64-unknown-linux-gnu", "--all-targets"), env=linux)
            self.step("Tests in the documentation", ["cargo", "test", "--workspace", "--locked", "--doc"])
            self.step("WebAssembly build of tmds-core", ["cargo", "build", "-p", "tmds-core", *wasm, "--locked"])
            for package, example in [("tmds-core", "lifted_shapes"), ("tmds-sim", "made_up_drive")]:
                if self.step(f"WebAssembly build of {example}", ["cargo", "build", "-p", package, "--example", example, *wasm, "--release", "--locked"]):
                    made = self.target / "wasm32-unknown-unknown" / "release" / "examples" / f"{example}.wasm"
                    self.step(f"WebAssembly run of {example}", ["node", "crates/tmds-sim/tests/run_wasm.mjs", str(made)])

    def everything(self):
        begin = time.time()
        self.missing = [v for v in INPUTS if not os.environ.get(v)]
        self.no_ffmpeg = shutil.which("ffmpeg") is None or shutil.which("ffprobe") is None
        self.count = {"only in full": 0, "in neither level": 0, "without what they need": 0}
        absent = self.missing + ["ffmpeg and ffprobe"] * self.no_ffmpeg
        if absent and self.level == "full":
            sys.exit(f"The full check needs {', '.join(absent)}: see docs/development.md. Nothing was done.")
        self.make_room()
        self.temp = tempfile.mkdtemp(prefix="tmds-check-")
        try:
            if not self.only:
                self.step("Format", ["cargo", "fmt", "--all", "--check"])
                self.step("Licences", [sys.executable, "tools/licences.py"])
            programs = self.build()
            # cargo builds one thing at a time in a folder, and the tests need no cargo: both at once.
            with futures.ThreadPoolExecutor(2) as pool:
                both = [] if self.only else [pool.submit(self.lints)]
                if programs:
                    both.append(pool.submit(self.tests, programs))
                try:
                    for f in futures.as_completed(both):
                        f.result()
                except BaseException:
                    self.stop()
                    raise
        finally:
            self.stop()
            shutil.rmtree(self.temp, ignore_errors=True)
        print(f"\n{self.level}: {words(time.time() - begin)}, the build folder has {size_of(self.target) / GB:.1f} GB")
        if absent:
            print(f"Not set, so what needs it did not run: {', '.join(absent)}")
        if not self.failed:
            print("Everything is good.")
            return 0
        print(f"{len(self.failed)} FAILED, all their words are in {self.out}:")
        for what, last in self.failed:
            print(f"\n- {what}\n    " + last.replace("\n", "\n    "))
        return 1


def slow_one(line, program, test):
    where, what = line[0], line[1]
    return where == program and (test.startswith(what[:-1]) if what.endswith("*") else test == what)


def size_of(folder):
    size, left = 0, [folder]
    while left:
        try:
            with os.scandir(left.pop()) as all_:
                for e in all_:
                    if e.is_dir(follow_symlinks=False):
                        left.append(e.path)
                    else:
                        size += e.stat(follow_symlinks=False).st_size
        except OSError:
            # Somebody has deleted it meanwhile.
            continue
    return size


def main():
    a = argparse.ArgumentParser(description="The whole check: see docs/development.md.")
    a.add_argument("level", choices=["quick", "full"])
    cores = os.cpu_count() or 4
    a.add_argument("--jobs", type=int, default=max(2, cores // 3), help="how many programs with tests run at once")
    a.add_argument("--threads", type=int, default=max(2, cores // 4), help="how many tests run at once in each of them")
    a.add_argument("--only", help="only the tests of programs with this in their name, such as tmds-app or tmds-core:corpus, and no lints")
    for out in (sys.stdout, sys.stderr):
        out.reconfigure(encoding="utf-8", errors="replace")
    return Check(a.parse_args()).everything()


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit("Stopped.")
