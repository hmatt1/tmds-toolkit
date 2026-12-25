"""Tries the web version's library in the real browsers of this computer: without windows, with throwaway profiles, from 127.0.0.1.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    python tests/browser/run.py ../../target/browser-tests

calls the store's own code (`src/library/web.rs`) with made-up data: `store.html` says what is checked. Two visits, with the browser
started again in between, and a private window. With the published form of the site and the game,

    trunk build --release --locked --public-url /app/
    python tests/browser/run.py ../../target/browser-tests --app dist --rom path/to/rom.nds

it also adds the game to the real app, starts the browser again, and measures how long the game takes to come back. `--save` does the
same with a made-up save, and adds a library with that save in it, in a private window.

With `--live path`, a build for tests of the version that is on the site now (from its own sources, `--public-url /live/`), that version and this one use the
same library in turns: nothing of the recycle bin may be lost by it. To be done before each release that changes how the library is stored.

With `--rom`, a visitor goes the whole way, with clicks and keys (`walk.js`, in the build for tests): adds the game, drives, keeps it, comes back, races
against it, saves it as a file, and opens that in a browser that has never seen it. In another profile everything that takes a drive away is tried: undone, from
another track, forgotten, and a download that nobody can vouch for. In a last one somebody hears the race, colours the lines by speed and edits a drive, and
finds all of it again after the browser was started anew. Somebody listens to the music, holds it, saves it, and hears it while they drive; and saves a track as a 3D model. Then the app stops soon after it has opened what was looked at last,
which must happen only once. At the end somebody hunts: finish after finish, with a storage that is full for a while, and a page that goes right behind the line.

Only Python's own library is needed. Nothing leaves this computer.
"""

import argparse
import hashlib
import http.server
import json
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
# Where the pages come from. `--port` says another one, and `server` takes a free one if that is taken.
PORT = 8791
results = []
# Files that a visitor has saved.
ghosts = []


def library(save):
    """A library with this save in it, as the app exports it (src/library/bundle.rs)."""
    name = hashlib.sha1(save).hexdigest()
    item = {"id": "s1", "kind": "save", "name": "PERSONAL NAME", "file": name, "len": len(save), "added": 0}
    listed = json.dumps({"format": "tmds-library", "version": 1, "generation": 0, "next": 2, "items": [item]}).encode()
    out, directory = b"", b""
    for name, data in (("library.json", listed), ("files/" + name, save)):
        fields = struct.pack("<5H3I2H", 10, 0, 0, 0, 0x21, zlib.crc32(data), len(data), len(data), len(name), 0)
        directory += b"PK\1\2" + struct.pack("<H", 10) + fields + struct.pack("<3HII", 0, 0, 0, 0, len(out)) + name.encode()
        out += b"PK\3\4" + fields + name.encode() + data
    return out + directory + b"PK\5\6" + struct.pack("<4H2IH", 0, 0, 2, 2, len(directory), len(out), 0)


def server(store, app, rom, save=None, live=None, port=PORT):
    def names(dist):
        files = os.listdir(dist)
        js = next(f for f in files if re.fullmatch(r"tmds-app-[0-9a-f]+\.js", f))
        return js, next(f for f in files if f.endswith(".wasm"))

    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_):
            pass

        def send(self, body, kind="application/octet-stream", to_all=False):
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            # The page without an address of its own has to load the code as well. Nothing else is for other pages, least of all the game.
            if to_all:
                self.send_header("Access-Control-Allow-Origin", "*")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = self.path.split("?")[0]
            if path == "/store.html":
                js, wasm = names(store)
                with open(os.path.join(HERE, "store.html"), encoding="utf-8") as f:
                    page = f.read().replace("{JS}", js).replace("{WASM}", wasm)
                if live:
                    js, wasm = names(live)
                    page = page.replace("{LIVE_JS}", js).replace("{LIVE_WASM}", wasm)
                return self.send(page.encode(), "text/html; charset=utf-8")
            for name, file in (("/rom", rom), ("/save", save)):
                if path == name and file:
                    with open(file, "rb") as f:
                        return self.send(f.read())
            if path == "/ghost" and ghosts:
                return self.send(ghosts[-1])
            if path == "/walk/":
                with open(os.path.join(store, "index.html"), encoding="utf-8") as f, open(os.path.join(HERE, "walk.js"), encoding="utf-8") as s:
                    page = f.read().replace("<head>", "<head><script>(() => {" + s.read() + "})()</script>", 1)
                    return self.send(page.encode(), "text/html; charset=utf-8")
            if path == "/library" and save:
                with open(save, "rb") as f:
                    return self.send(library(f.read()))
            if path == "/app/" and app:
                with open(os.path.join(app, "index.html"), encoding="utf-8") as f, open(os.path.join(HERE, "app.js"), encoding="utf-8") as s:
                    page = f.read().replace("<head>", "<head><script>(() => {" + s.read() + "})()</script>", 1)
                    return self.send(page.encode(), "text/html; charset=utf-8")
            for prefix, dist in (("/store/", store), ("/app/", app), ("/live/", live)):
                name = path[len(prefix):]
                if dist and path.startswith(prefix) and name in os.listdir(dist):
                    kind = "text/javascript" if name.endswith(".js") else "application/wasm" if name.endswith(".wasm") else "text/html"
                    with open(os.path.join(dist, name), "rb") as f:
                        return self.send(f.read(), kind, to_all=prefix == "/store/")
            self.send_error(404)

        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path == "/ghost":
                ghosts.append(body)
            else:
                results.append(json.loads(body))
            self.send_response(204)
            self.end_headers()

    class Server(http.server.ThreadingHTTPServer):
        # On Windows two servers could else have the same port, and each would get some of the other's answers.
        allow_reuse_address = sys.platform != "win32"

        def server_bind(self):
            if sys.platform == "win32":
                self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            super().server_bind()

        def handle_error(self, *_):
            """A browser that is stopped drops its connections."""

    global PORT
    try:
        s = Server(("127.0.0.1", port), Handler)
    except OSError:
        s = Server(("127.0.0.1", 0), Handler)
        print(f"Port {port} is taken, so this uses {s.server_address[1]}.", flush=True)
    PORT = s.server_address[1]
    threading.Thread(target=s.serve_forever, daemon=True).start()


def browsers():
    if sys.platform == "win32":
        roots = [os.environ.get(v, "") for v in ("ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA")]
        paths = {
            "Chrome": r"Google\Chrome\Application\chrome.exe",
            "Edge": r"Microsoft\Edge\Application\msedge.exe",
            "Firefox": r"Mozilla Firefox\firefox.exe",
        }
        for name, path in paths.items():
            found = [os.path.join(r, path) for r in roots if r and os.path.exists(os.path.join(r, path))]
            if found:
                yield name, found[0]
    else:
        for name, programs in {"Chrome": ["google-chrome", "chromium"], "Edge": ["microsoft-edge"], "Firefox": ["firefox"]}.items():
            found = next(filter(None, map(shutil.which, programs)), None)
            if found:
                yield name, found


def command(name, program, profile, url, private, more=()):
    if name == "Firefox":
        return [program, "--headless", "--no-remote", "-profile", profile] + (["-private-window", url] if private else [url])
    window = {"Chrome": "--incognito", "Edge": "--inprivate"}[name]
    return [program, "--headless=new", "--user-data-dir=" + profile, "--no-first-run", "--mute-audio", "--enable-unsafe-webgpu", "--window-size=1280,800", *more] + ([window] if private else []) + [url]


def stop(process, profile):
    """This browser, and what it has started: only browsers that have our profile on their command line."""
    if sys.platform == "win32":
        # Once it has ended, its number may be somebody else's.
        if process.poll() is None:
            subprocess.run(["taskkill", "/T", "/PID", str(process.pid)], capture_output=True)
            time.sleep(1)
        if process.poll() is None:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
        find = "Get-CimInstance Win32_Process -Filter \"Name='%s'\" | Where-Object { $_.CommandLine -like '*%s*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"
        subprocess.run(["powershell", "-NoProfile", "-Command", find % (os.path.basename(process.args[0]), os.path.basename(profile))], capture_output=True)
    else:
        process.terminate()
    time.sleep(2)


def visit(name, program, profile, path, private=False, seconds=150, more=()):
    before = len(results)
    url = f"http://127.0.0.1:{PORT}{path}"
    process = subprocess.Popen(command(name, program, profile, url, private, more), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    end = time.time() + seconds
    while len(results) == before and time.time() < end:
        time.sleep(0.2)
    # What was written is on the disk already; a browser that is killed at once may still lose its own books about it.
    time.sleep(3)
    stop(process, profile)
    return results[-1] if len(results) > before else None


def walk(name, program):
    """The way of a visitor, in profiles of its own. How many steps have failed."""
    failed = 0
    profiles = [tempfile.mkdtemp(prefix=f"tmds-{name}-") for _ in range(9)]
    mine, other, third, fourth, fifth, sixth, seventh, eighth, ninth = profiles
    try:
        # "runs" has a profile without "stops" before it: that one writes its note several times, the browser brings notes to the disk only now and
        # then, and it is killed at the end of a visit. An older note is then still there, and counts as left.
        for run, profile in (("first", mine), ("back", mine), ("other", other), ("gone", third), ("after", third), ("closed", fourth), ("evening", fifth), ("morning", fifth), ("place", sixth), ("stops", sixth), ("place", seventh), ("runs", seventh), ("music", eighth), ("model", eighth), ("hunt", ninth), ("leaves", ninth)):
            # A script's click is nobody's, so a browser would hold the sound back.
            more = ["--autoplay-policy=no-user-gesture-required"] if run == "music" else []
            got = visit(name, program, profile, f"/walk/?run={run}", seconds=120, more=more)
            if got and "home" in got:
                print(f"{name} cannot show the app here, so nobody has walked through it")
                return 0
            bad = not got or got["failed"] or got["personal"]
            print(f"{name}, a visitor, {run}:", "NO ANSWER" if not got else got["steps"])
            if bad:
                failed += 1
                print("  FAILED", json.dumps(got, indent=1, ensure_ascii=False))
                break
    finally:
        for profile in profiles:
            shutil.rmtree(profile, ignore_errors=True)
    return failed


def again_in(name, profile):
    """Another profile like this one, which goes."""
    new = tempfile.mkdtemp(prefix=f"tmds-{name}-")
    if name == "Firefox":
        shutil.copy(os.path.join(profile, "user.js"), new)
    shutil.rmtree(profile, ignore_errors=True)
    return new


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("store")
    p.add_argument("--app")
    p.add_argument("--rom")
    p.add_argument("--save", help="a made-up save, never a real one")
    p.add_argument("--live", help="a build for tests of the version on the site")
    p.add_argument("--only", help="one browser")
    p.add_argument("--port", type=int, default=PORT, help="where the pages come from; a free one if it is taken")
    a = p.parse_args()
    there = dict(browsers())
    if a.only and a.only not in there:
        # Else nobody is visited, and nothing has failed.
        p.error(f"--only {a.only}: no such browser here, only {', '.join(there) or 'none'}")
    # What the app has painted holds characters that a Windows console does not know.
    sys.stdout.reconfigure(encoding="utf-8")
    server(a.store, a.app, a.rom, a.save, a.live, a.port)
    failed = 0
    for name, program in there.items():
        if a.only and a.only != name:
            continue
        profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
        if name == "Firefox":
            with open(os.path.join(profile, "user.js"), "w") as f:
                for pref in ('"browser.sessionstore.resume_from_crash", false', '"toolkit.startup.max_resumed_crashes", -1', '"browser.aboutwelcome.enabled", false', '"datareporting.policy.dataSubmissionEnabled", false', '"app.update.enabled", false', '"media.volume_scale", "0.0"', '"dom.webgpu.enabled", true'):
                    f.write(f"user_pref({pref});\n")
        try:
            runs = ["first", "second", "private"] + (["live"] if a.live else [])
            has_hung = False
            while runs:
                run = runs.pop(0)
                got = visit(name, program, profile, f"/store.html?run={run}", private=run == "private")
                if not got or got.get("hangs"):
                    where = got["hangs"] if got else "NO ANSWER"
                    # Seen a few times in Chrome, with every version of the app: its database does not answer, right after pages were closed in the middle
                    # of their work. Once may be the browser. What was checked before it hung counts all the same.
                    again = run == "first" and not has_hung
                    print(f"{name}, {run}: IT HANGS: {where}." + (" Once more, from the beginning." if again else ""), flush=True)
                    if got:
                        bad = {k: v for k, v in got["out"].items() if v is not True}
                        failed += len(bad)
                        for k, v in bad.items():
                            print(f"  FAILED {k}: {v}")
                    if not again:
                        failed += 1
                        if run == "first":
                            runs.remove("second")
                            print(f"{name}, second: not tried, as there is nothing from the first visit")
                        continue
                    has_hung = True
                    profile = again_in(name, profile)
                    runs.insert(0, run)
                    continue
                bad = {k: v for k, v in got["out"].items() if v is not True}
                failed += len(bad)
                print(f"{name}, {run}: {len(got['out']) - len(bad)} of {len(got['out'])} checks. {got['times']}")
                for k, v in bad.items():
                    print(f"  FAILED {k}: {v}")
            if a.rom:
                failed += walk(name, program)
            if a.app:
                for run in ["without"] + (["library"] if a.save else []) + (["add", "next", "next"] if a.rom else []):
                    got = visit(name, program, profile, f"/app/?run={run}", private=run == "library", seconds=70)
                    print(f"{name}, the app, {run}:", json.dumps(got, indent=1, ensure_ascii=False) if got else "NO ANSWER")
                    # What did not come in time is null.
                    wanted = {"add": ["open_ms", "kept_ms"], "next": ["game_ms"], "library": ["import_ms", "again_ms"]}.get(run, [])
                    if a.save:
                        wanted += ["save_ms"] if wanted else []
                    home = got and "home" in got
                    missing = [] if home else [w for w in wanted if not got or got.get(w) is None]
                    if missing:
                        print("  FAILED, it never came:", ", ".join(missing))
                    # Here only the pages before have forgotten something.
                    lost = got and any("although something was stored" in s for s in got.get("said", []))
                    if lost:
                        print("  FAILED: it says that something was lost")
                    failed += not got or bool(missing) or got.get("personal", False) or lost
                    if home:
                        print(f"{name} cannot show the app here, so it was not tried")
                        break
        finally:
            shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
