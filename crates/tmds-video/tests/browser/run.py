"""Makes the made-up film in the real browsers of this computer: without windows, muted, with throwaway profiles, from 127.0.0.1.

    cargo build -p tmds-video --release --example made_up_page --target wasm32-unknown-unknown
    wasm-bindgen --target web --no-typescript --out-dir target/film-page --out-name page \\
        target/wasm32-unknown-unknown/release/examples/made_up_page.wasm
    python crates/tmds-video/tests/browser/run.py target/film-page

`wasm-bindgen` has to be of the version in Cargo.lock; Trunk keeps one in its cache. The browser plays each film as well, and the colours have to be
those that were drawn. Then `ffprobe` and `ffmpeg` look at it, by the test `a_film_from_elsewhere` (see `tests/judge/mod.rs`).

`--long` adds five minutes, and 1080p at 60 for the speed; `--film big` alone makes one of nearly 5 GB, which takes 10 GB of room for a while
and is more than Firefox can hand on; `--film limit` one of just under the 2 GB that are allowed.
`--only Chrome` leaves out the others. Nothing leaves this computer.
"""

import argparse
import http.server
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "..", "..", "..")
# The browsers of this computer and how to run them are known there already.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(ROOT, "crates", "tmds-app", "tests", "browser"))
import run as app  # noqa: E402

PORT = 8793

FILMS = [
    {"name": "hd", "width": 1920, "height": 1080, "rate": 60, "from": 0, "to": 599},
    {"name": "small", "width": 642, "height": 362, "rate": 30, "from": -181, "to": 200},
    {"name": "memory", "width": 1366, "height": 768, "rate": 60, "from": 0, "to": 200, "gpu": False},
    {"name": "tall", "width": 720, "height": 1280, "rate": 60, "from": -10, "to": 200},
    {"name": "own", "width": 854, "height": 480, "rate": 33513982, "rate_den": 560190, "from": 0, "to": 200},
    {"name": "slow", "width": 640, "height": 360, "rate": 60, "from": -10, "to": 130, "speed": 1, "speed_den": 4},
    {"name": "4k30", "width": 3840, "height": 2160, "rate": 30, "from": 0, "to": 120},
    {"name": "4k60", "width": 3840, "height": 2160, "rate": 60, "from": 0, "to": 120},
    {"name": "one", "width": 640, "height": 360, "rate": 30, "from": 0, "to": 1},
    {"name": "late", "width": 640, "height": 360, "rate": 60, "from": 0, "to": 421},
    {"name": "huge", "width": 1920, "height": 1080, "rate": 60, "from": 0, "to": 800000, "refused": "2.0 GB"},
    {"name": "cancelled", "width": 640, "height": 360, "rate": 60, "from": 0, "to": 600, "cancel": 20},
    {"name": "pictures", "width": 321, "height": 181, "rate": 30, "from": 0, "to": 60, "zipped": True},
]
LONG = [
    {"name": "five", "width": 640, "height": 360, "rate": 60, "from": 0, "to": 17948},
    {"name": "minute", "width": 1920, "height": 1080, "rate": 60, "from": 0, "to": 3590},
]

BIG = [{"name": "big", "width": 1920, "height": 1080, "rate": 30, "from": 0, "to": 117000, "hard": True, "beyond": True},
       {"name": "limit", "width": 1920, "height": 1080, "rate": 30, "from": 0, "to": 47000, "hard": True}]


class Visit:
    def __init__(self, page, films, to):
        self.page, self.films, self.to = page, films, to
        self.results, self.done = [], threading.Event()


def server(visit):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_):
            pass

        def send(self, body, kind):
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            v = visit[0]
            files = {
                "/": (os.path.join(HERE, "page.html"), "text/html; charset=utf-8"),
                "/page.js": (os.path.join(v.page, "page.js"), "text/javascript"),
                "/page_bg.wasm": (os.path.join(v.page, "page_bg.wasm"), "application/wasm"),
            }
            if self.path == "/films":
                return self.send(json.dumps(v.films).encode(), "application/json")
            if self.path in files:
                name, kind = files[self.path]
                with open(name, "rb") as f:
                    return self.send(f.read(), kind)
            self.send_error(404)

        def do_POST(self):
            v = visit[0]
            left = int(self.headers["Content-Length"])
            path, _, name = self.path.partition("?")
            # Only the names that were asked for become files.
            if path == "/film" and name in [f["name"] for f in v.films]:
                with open(os.path.join(v.to, name), "wb") as f:
                    while left:
                        part = self.rfile.read(min(left, 1 << 20))
                        if not part:
                            break
                        f.write(part)
                        left -= len(part)
            else:
                body = self.rfile.read(left)
                if path == "/result":
                    v.results.append(json.loads(body))
                elif path == "/done":
                    v.done.set()
            self.send_response(204)
            self.end_headers()

    class Server(http.server.ThreadingHTTPServer):
        def handle_error(self, *_):
            """A browser that is stopped drops its connections."""

    s = Server(("127.0.0.1", PORT), Handler)
    threading.Thread(target=s.serve_forever, daemon=True).start()


def judge(film, f, sound):
    """What ffprobe and ffmpeg say of it, by the Rust test. None: nothing wrong."""
    words = [f["width"], f["height"], f["rate"], f.get("rate_den", 1), f["from"], f["to"], f.get("speed", 1), f.get("speed_den", 1), int(sound), int(f.get("hard", False))]
    env = dict(os.environ, TMDS_FILM=film, TMDS_FILM_SETTINGS=" ".join(map(str, words)))
    command = ["cargo", "test", "-p", "tmds-video", "--release", "--test", "elsewhere", "--", "--ignored", "--nocapture"]
    r = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if r.returncode == 0 and "1 passed" in r.stdout:
        return None
    lines = (r.stdout + r.stderr).splitlines()
    at = next((i for i, s in enumerate(lines) if "panicked" in s), max(0, len(lines) - 5))
    return " ".join(lines[at : at + 5])


def look(name, r, f, to):
    """What is wrong with a film."""
    # Firefox plays every film like this, whoever made it and whatever it says of its colours: grey is exact, blue is off by up to 12, and a jump may end
    # one picture later. The wrong factors would be off by 23 and more.
    colours, pictures = (15, 1) if name == "Firefox" else (4, 0)
    # Noise beside them takes the colours' room.
    colours += 6 if f.get("hard") else 0
    if not r:
        return "NO ANSWER"
    if "refused" in f:
        return None if f["refused"] in r.get("error", "") else f"it was not refused: {r}"
    if "error" in r:
        return r["error"]
    if "cancel" in f:
        return None if r["bytes"] is None else "there is a film although it was cancelled"
    file = os.path.join(to, f["name"])
    if f.get("zipped"):
        with zipfile.ZipFile(file) as z:
            names = sorted(z.namelist())
            want = [f"picture-{n:06}.png" for n in range(int(r["pictures"]))] + ["sound.wav"]
            return z.testzip() or (None if names == want else f"these files: {names}")
    p = r["played"]
    # The middle picture, as this browser plays it.
    if p["off"] > colours or not 0 <= p["number"] - r["picture"] <= pictures or p["size"] != [f["width"], f["height"]]:
        return f"picture {r['picture']} is played as {p}"
    if name == "Firefox" and f.get("hard"):
        # Its encoder gives the noise all the room, and copies every other picture from its neighbours: their numbers cannot be read. Their order is
        # right, as in the other films.
        return None
    film = file + ".mp4"
    os.replace(file, film)
    return judge(film, f, r["sound"])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("page")
    p.add_argument("--long", action="store_true")
    p.add_argument("--only", help="one browser")
    p.add_argument("--film", help="one film")
    a = p.parse_args()
    films = FILMS + (LONG if a.long else [])
    films = [f for f in FILMS + LONG + BIG if f["name"] == a.film] if a.film else films
    current, failed = [None], 0
    server(current)
    for name, program in app.browsers():
        if a.only and a.only != name:
            continue
        profile, to = tempfile.mkdtemp(prefix=f"tmds-{name}-"), tempfile.mkdtemp(prefix="tmds-films-")
        if name == "Firefox":
            with open(os.path.join(profile, "user.js"), "w") as f:
                for pref in ('"browser.aboutwelcome.enabled", false', '"datareporting.policy.dataSubmissionEnabled", false', '"app.update.enabled", false', '"media.volume_scale", "0.0"', '"dom.webgpu.enabled", true'):
                    f.write(f"user_pref({pref});\n")
        v = current[0] = Visit(a.page, films, to)
        process = subprocess.Popen(app.command(name, program, profile, f"http://127.0.0.1:{PORT}/", False), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            v.done.wait(1800 if a.film in ("big", "limit") else 420)
        finally:
            app.stop(process, profile)
        try:
            if v.results and "name" not in v.results[0]:
                print(f"{name}: {v.results[0]['error']}")
                failed += 1
                continue
            for f in films:
                r = next((r for r in v.results if r["name"] == f["name"]), None)
                wrong = look(name, r, f, to)
                failed += wrong is not None
                print(f"{name}, {f['name']}:", "ok" if wrong is None else f"FAILED: {wrong}")
                if r and "offer" in r:
                    speed = f"{r['pictures'] / r['seconds']:.0f} a second"
                    print(f"  {int(r['pictures'])} pictures, {speed}, {r['bytes']} bytes, {r['megabytes']:.0f} MB, {r['offer']}, {r.get('played')}")
        finally:
            for d in (profile, to):
                shutil.rmtree(d, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
