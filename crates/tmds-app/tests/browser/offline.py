"""Tries the web version without a network, and how it is renewed (docs/studio/offline.md), in the real browsers of this computer: without windows,
with throwaway profiles, from 127.0.0.1.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/offline-tests --public-url /tmds-toolkit/
    python tests/browser/offline.py ../../target/offline-tests [--rom path/to/rom.nds] [--only Chrome]

The server answers like GitHub Pages: files may be kept for ten minutes, and have an ETag. It can go away, cut a file off, or give a wrong one, and it knows what
it was asked for. Three versions of the site are made out of the one build: the same program under other names, with a number in it, and
tools/site/worker.py has gone over each. With `--rom`, the game is added, and somebody drives while a new version comes and while there is no network.

 first visits instead, with a build as it is published (no feature, the same address), with a worker and without one.

Only Python's own library is needed. Nothing leaves this computer.
"""

import argparse
import hashlib
import http.server
import json
import os
import queue
import re
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from urllib.parse import parse_qs, urlsplit

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path[:0] = [HERE, os.path.join(HERE, "..", "..", "..", "..", "tools", "site")]
import run  # noqa: E402
import worker  # noqa: E402

BASE = "/tmds-toolkit/"
KINDS = {"js": "text/javascript", "wasm": "application/wasm", "html": "text/html; charset=utf-8", "png": "image/png", "webmanifest": "application/manifest+json"}
PROGRAM = re.compile(r"tmds-app-([0-9a-f]+)(_bg\.wasm|\.js)")

# So many seconds a slow file takes.
SLOW = 35
# Edge, just started, does nothing for workers (no `register`, no `update`, no look of its own) until it has come to rest, or for three minutes. So long, and
# a little more, is waited for that.
LATE = 200
# Refuses everything but what offline.js asks for, and takes over at once.
BROKEN = b"""self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));
self.addEventListener('fetch', (e) => { if (!e.request.url.includes('/test/')) e.respondWith(Response.error()); });
"""
# As a browser whose disk is full.
FULL = b"Cache.prototype.put = async () => { throw new DOMException('full', 'QuotaExceededError'); };\n"


class Site:
    """What is published now, and what is wrong with it."""

    def __init__(self):
        self.files, self.faults, self.log, self.is_up, self.rom = {}, {}, [], True, None
        self.pages, self.tabs, self.answers, self.numbers = {}, {}, {}, iter(range(1, 1 << 30))
        self.changed = threading.Condition()

    def publish(self, files, **faults):
        self.files, self.faults, self.is_up = files, faults.get("faults", {}), True

    def asked(self):
        """What the server was asked for since the last time, as (name, how it was answered)."""
        log, self.log = self.log, []
        return log

    # --- what the pages are told ---

    def page(self, tab, after=None, seconds=60):
        """The page that is in this tab, another one than `after`."""
        end = time.time() + seconds
        with self.changed:
            while self.tabs.get(tab) in (None, after):
                if not self.changed.wait(max(0.0, end - time.time())):
                    raise TimeoutError(f"no page in tab {tab}")
            return self.tabs[tab]

    def do(self, code, tab="a", seconds=LATE + 40):
        page, n = self.page(tab), next(self.numbers)
        self.answers[n] = queue.Queue()
        self.pages[page].put({"n": n, "code": code})
        try:
            said = self.answers[n].get(timeout=seconds)
        except queue.Empty:
            raise TimeoutError(f"no answer to: {code}") from None
        if "error" in said:
            raise RuntimeError(f"{code}\n    {said['error']}")
        return said["is"]

    def goes(self, code="location.reload()", tab="a"):
        """Something after which there is another page in the tab."""
        page = self.page(tab)
        self.do(f"setTimeout(() => {{ {code} }}, 100)", tab)
        return self.page(tab, after=page)

    def closed(self):
        self.tabs.clear()


site = Site()


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def send(self, status, body=b"", kind="text/plain", cut=False, **headers):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body[: len(body) // 2] if cut else body)
        if cut:
            self.gone()

    def gone(self):
        self.close_connection = True
        self.wfile.flush()
        self.connection.shutdown(socket.SHUT_RDWR)

    def do_GET(self):
        at = urlsplit(self.path)
        if at.path == "/test/next":
            return self.next(parse_qs(at.query))
        if at.path == "/test/rom" and site.rom:
            return self.send(200, site.rom, Cache_Control="no-store")
        if at.path == "/other/":
            return self.send(200, agent(b"<!DOCTYPE html><head></head>"), KINDS["html"], Cache_Control="no-store")
        if not at.path.startswith(BASE):
            return self.send(404)
        name = at.path[len(BASE):] or "index.html"
        if not site.is_up:
            site.log.append((name, "no network"))
            return self.gone()
        fault, body = site.faults.get(name), site.files.get(name)
        if fault == "missing" or body is None:
            site.log.append((name, "missing"))
            return self.send(404, b"<!DOCTYPE html>Not found", KINDS["html"], Cache_Control="max-age=600")
        kind = KINDS[name.rsplit(".", 1)[1]]
        if fault == "wrong":
            site.log.append((name, "wrong"))
            return self.send(200, b"<!DOCTYPE html>Welcome to our hotel", KINDS["html"], Cache_Control="no-store")
        if fault == "cut":
            site.log.append((name, "cut"))
            return self.send(200, body, kind, cut=True, Cache_Control="max-age=600")
        if fault == "slow":
            time.sleep(SLOW)
        if name == "repair.html":
            body = agent(body)
        etag = '"' + hashlib.sha1(body).hexdigest() + '"'
        if self.headers["If-None-Match"] == etag:
            site.log.append((name, "same"))
            return self.send(304, ETag=etag, Cache_Control="max-age=600")
        site.log.append((name, "sent"))
        self.send(200, body, kind, ETag=etag, Cache_Control="max-age=600")

    def next(self, asked):
        page, tab = asked["page"][0], asked["tab"][0]
        with site.changed:
            if page not in site.pages:
                site.pages[page], site.tabs[tab] = queue.Queue(), page
                site.changed.notify_all()
        try:
            self.send(200, json.dumps(site.pages[page].get(timeout=10)).encode(), "application/json", Cache_Control="no-store")
        except queue.Empty:
            self.send(204, Cache_Control="no-store")

    def do_POST(self):
        said = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if said["n"] in site.answers:
            site.answers[said["n"]].put(said)
        self.send(204)


class Server(http.server.ThreadingHTTPServer):
    allow_reuse_address = sys.platform != "win32"
    daemon_threads = True

    def server_bind(self):
        if sys.platform == "win32":
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()

    def handle_error(self, *_):
        """A browser that is stopped drops its connections."""


def agent(page):
    script = run_file("offline.js")
    return page.replace(b"<head>", b"<head><script>(() => {" + script + b"})()</script>", 1)


def run_file(name):
    with open(os.path.join(HERE, name), "rb") as f:
        return f.read()


def version(build, number, off=False, begins=""):
    """The files of one version of the site: the program under names of its own, with its number in it, and the page with what tests need. `begins`: what
    the program does first, for a version with a mistake."""
    with tempfile.TemporaryDirectory() as dist:
        names = {}
        for name in os.listdir(build):
            m = PROGRAM.fullmatch(name)
            if m:
                names[name] = f"tmds-app-{hashlib.sha1(f'{m[1]} {number}'.encode()).hexdigest()[:16]}{m[2]}"
        for name in os.listdir(build):
            if name.startswith("."):
                continue
            with open(os.path.join(build, name), "rb") as f:
                data = f.read()
            if name == "index.html":
                data = agent(data)
                data = data.replace(b"<head>", f"<head><script>window.PAGE = {number};</script>".encode(), 1)
                for old, new in names.items():
                    data = data.replace(old.encode(), new.encode())
            elif name.endswith(".js"):
                # Workers have the same program, and no `window`.
                data = f"globalThis.PROGRAM = {number};\n{begins}\n".encode() + data
            with open(os.path.join(dist, names.get(name, name)), "wb") as f:
                f.write(data)
        worker.give(dist, off)
        files = {}
        for name in os.listdir(dist):
            with open(os.path.join(dist, name), "rb") as f:
                files[name] = f.read()
        return files


def program(files, end):
    return next(n for n in files if n.endswith(end) and PROGRAM.fullmatch(n))


class Browser:
    """One profile of a browser, which is opened and closed."""

    def __init__(self, name, path):
        self.name, self.path, self.process = name, path, None
        self.profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
        if name == "Firefox":
            prefs = {"browser.sessionstore.resume_from_crash": False, "toolkit.startup.max_resumed_crashes": -1, "browser.aboutwelcome.enabled": False,
                     "datareporting.policy.dataSubmissionEnabled": False, "app.update.enabled": False, "media.volume_scale": "0.0", "dom.webgpu.enabled": True,
                     "dom.disable_open_during_load": False}
            with open(os.path.join(self.profile, "user.js"), "w") as f:
                for pref, value in prefs.items():
                    f.write(f"user_pref({json.dumps(pref)}, {json.dumps(value)});\n")

    def open(self, private=False, path=BASE, waits=True):
        site.closed()
        url = f"http://127.0.0.1:{run.PORT}{path}"
        command = run.command(self.name, self.path, self.profile, url, private, ["--disable-popup-blocking"])
        self.process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if waits:
            site.page("a")

    def close(self):
        if self.process:
            # A browser brings some of its books to the disk only after a while.
            time.sleep(3)
            run.stop(self.process, self.profile)
            self.process = None
        site.closed()

    def forget_cache(self):
        """The browser's own cache of files, so that only the worker can have them."""
        for way, folders, _ in os.walk(self.profile):
            for folder in list(folders):
                if folder in ("Cache", "cache2", "Code Cache"):
                    shutil.rmtree(os.path.join(way, folder), ignore_errors=True)

    def end(self):
        self.close()
        shutil.rmtree(self.profile, ignore_errors=True)


class Checks:
    def __init__(self, name):
        self.name, self.failed, self.n = name, 0, 0

    def is_so(self, what, yes, more=""):
        self.n += 1
        if not yes:
            self.failed += 1
        print(f"  {'ok    ' if yes else 'FAILED'} {what}" + ("" if yes else f": {more}"), flush=True)

    def same(self, what, got, wanted):
        self.is_so(what, got == wanted, f"{got!r}, not {wanted!r}")


COPY = "tmds-toolkit.site./tmds-toolkit/old/.1"
# What a page is: which version, whether page and program fit, which worker answers.
STATE = "return [window.PAGE, window.PROGRAM ?? null, meta() === await worker_version()]"
# As `src/host/team.rs` begins its workers, for the tries of a training: which program they have.
TEAM = """await until(() => window.tmdsProgram);
const code = 'onmessage = async ({ data }) => { const app = await import(data); postMessage([globalThis.PROGRAM, typeof app.tries_drive]); }';
const mate = new Worker(URL.createObjectURL(new Blob([code], { type: 'text/javascript' })), { type: 'module' });
let got = null;
mate.onmessage = (e) => { got = e.data; };
mate.onerror = () => { got = 'failed'; };
mate.postMessage(window.tmdsProgram);
await until(() => got !== null);
mate.terminate();
return got;"""
KEPT = f"await until(async () => navigator.serviceWorker.controller && (await registration())?.active?.state === 'activated', {LATE}); await wait(300);"
# In Firefox the app cannot begin, so the page does not register its worker.
REGISTER = "await navigator.serviceWorker.register('sw.js', { updateViaCache: 'none' });"
UPDATE = "await (await registration()).update().catch((e) => String(e));"


def past_the_note(tab="a"):
    """These browsers are killed, and may then not have written down that a start went well."""
    if site.do("await until(() => document.getElementById('loading').hidden, 60); return document.getElementById('home_title').textContent.includes('may not have finished')", tab):
        site.goes("document.getElementById('home_reload').click()", tab)


def ready(b, tab="a"):
    """Until the page stands, whichever way it can in this browser."""
    if b.shows:
        past_the_note(tab)
        site.do("await started()", tab)
    else:
        site.do("await until(() => !document.getElementById('home').hidden)", tab)


def looks(b):
    """Until the page has registered its worker, and looks every hour. An hour cannot be over before."""
    # In Firefox the page does not get that far, and is told to ask.
    site.do(f"await until(() => is_registered, {LATE})" if b.shows else "await wait(4500)")


def newer(b, files):
    """The new version is there, and the open page asks for it as it does every hour."""
    looks(b)
    site.publish(files)
    site.do("an_hour_later()" if b.shows else UPDATE)


def offered(b, tab="a"):
    """Until the open page says that there is a new version."""
    if b.shows:
        site.do("await until('A new version is ready.')", tab)
    else:
        site.do("await until(() => !document.getElementById('home_reload').hidden && document.getElementById('home_reload').textContent.includes('new version'))", tab)


def first_visit(b, c, one):
    print(f"{b.name}: the first visit, and no network")
    site.publish(one)
    site.asked()
    b.open()
    site.do("await until(() => !document.getElementById('home').hidden || (window.tmdsSeen && seen().length > 0), 60)")
    b.shows = site.do("return document.getElementById('home').hidden")
    if b.shows:
        ready(b)
        c.is_so("nothing is registered before the app has begun", not site.do("return !!(await registration())"))
        c.is_so("and the server was not asked for the worker", all(n != "sw.js" for n, _ in site.log), site.log)
    else:
        print(f"  {b.name} cannot show the app here, so only the page and the worker are tried")
        site.do(REGISTER)
    site.do(KEPT)
    c.same("page, program and worker are of one version", site.do(STATE), [1, 1 if b.shows else None, True])
    c.is_so("no word of a new version", "new version" not in site.do("return texts() + document.getElementById('home_reload').textContent"))
    if b.shows:
        c.is_so("it says which version it is", site.do("return new RegExp(`Version [0-9.]+ .${meta().slice(0, 8)}.`).test(texts())"), site.do("return texts()"))
    asked = site.asked()
    if b.shows:
        for end in (".js", ".wasm"):
            n = sum(name == program(one, end) and how != "same" for name, how in asked)
            c.same(f"the {end[1:]} is downloaded once", n, 1)
    kept = site.do("const k = await site_caches(); return [k.length, (await (await caches.open(k[0])).keys()).length]")
    c.same("one version is stored, with all its files", kept, [1, len(one) - 2])
    print("  stored:", site.do("return (await navigator.storage.estimate()).usage"), "bytes")
    # Of somebody else at the same address, and of a copy of this site in a folder of its own.
    site.do(f"for (const name of ['somebody.else', '{COPY}']) await (await caches.open(name)).put('/other/x', new Response('theirs'))")
    if b.shows and site.rom:
        site.do("await add_game()")


def no_network(b, c, number, drives=False):
    b.close()
    b.forget_cache()
    site.is_up = False
    site.asked()
    b.open()
    ready(b)
    c.same("without a network the page and its program are there", site.do(STATE), [number, number if b.shows else None, True])
    if b.shows:
        c.same("workers for a training's tries begin there", site.do(TEAM), [number, "function"])
    if drives and b.shows and site.rom:
        site.do("await click('Go on with'); await until('Restart'); await click('Drive'); key('keydown', 'ArrowUp'); await until(() => !texts().includes('How to drive') && texts().includes('Restart')); await wait(4500); await end_drive(); await click('Keep it'); await until('is stored on this device.')")
        c.is_so("somebody drives, and keeps it", True)
        site.goes()
        site.do("await started(); await until('Drive 1')")
        c.is_so("and it is there after a reload", True)
    else:
        site.goes()
        ready(b)
        c.same("and after a reload", site.do(STATE), [number, number if b.shows else None, True])
    c.is_so("nothing of the site came from elsewhere", all(how == "no network" for _, how in site.log), site.log)
    # Some browsers ask for the page beside the worker, and take the worker's answer.
    c.is_so("and nobody asked for the program", not any(PROGRAM.fullmatch(n) for n, _ in site.log), site.log)
    site.is_up = True


def new_version(b, c, two):
    print(f"{b.name}: a new version comes")
    b.close()
    b.open()
    ready(b)
    if b.shows and site.rom:
        # A drive can put off `register` (see LATE). Here it is to be done before.
        looks(b)
        site.do("await begin_drive()")
        newer(b, two)
        site.do("await until(() => changes > 0); await wait(1500)")
        c.is_so("no word of it while somebody drives", "new version" not in site.do("return texts()"))
        site.do("await end_drive(); await wait(800)")
        c.is_so("nor while the drive is kept nowhere", "new version" not in site.do("return texts()"))
        site.do("await click('Keep it')")
    else:
        newer(b, two)
    offered(b)
    c.same("the open page is the old one, and says that there is a new one", site.do("return [window.PAGE, meta() === await worker_version()]"), [1, False])
    time.sleep(2)
    c.same("it does not reload by itself", site.do("return window.PAGE"), 1)
    c.same("both versions are stored", site.do("return (await site_caches()).length"), 2)
    site.do("window.open(location.href, 'b', 'width=900,height=700')")
    site.page("b")
    ready(b, "b")
    c.same("another tab has the new one", site.do(STATE, "b"), [2, 2 if b.shows else None, True])
    c.same("while this one goes on", site.do("return window.PAGE"), 1)
    if b.shows:
        c.same("its workers have its own program, and not the new one", site.do(TEAM), [1, "function"])
    site.do("setTimeout(() => window.close(), 100)", "b")
    if b.shows:
        site.goes("click('Reload')")
    else:
        site.goes("document.getElementById('home_reload').click()")
    ready(b)
    c.same("Reload brings the new one", site.do(STATE), [2, 2 if b.shows else None, True])
    if b.shows:
        site.do("await until(async () => (await site_caches()).length === 1)")
        c.is_so("and the version before goes once it runs", True)
    time.sleep(1)
    c.is_so("and nothing is offered any more", "new version" not in site.do("return texts() + document.getElementById('home_reload').textContent"))
    if b.shows and site.rom:
        site.do("await until('Drive 2')")
        c.is_so("the library is as it was", True)


def half(b, c, build, three):
    n = 1 if b.shows else 2
    print(f"{b.name}: a version that does not come whole")
    b.close()
    b.open()
    ready(b)
    cases = [(what, fault) for what in (".wasm", ".js", "index.html", "icon-512.png") for fault in ("cut", "wrong", "missing")]
    for i, (what, fault) in enumerate(cases):
        # Each time another version: what has come whole of one, the browser has, and does not ask for again.
        files = version(build, 10 + i)
        name = program(files, what) if what.startswith(".") else what
        site.publish(files, faults={name: fault})
        site.asked()
        site.do(UPDATE)
        # Until the new worker has given up.
        site.do("await until(async () => { const r = await registration(); return !r.installing && !r.waiting; }); await wait(200)")
        tried = [n for n, how in site.asked() if how == fault]
        got = site.do("return [(await site_caches()).length, window.PAGE, meta() === await worker_version()]")
        c.is_so(f"{what} is {fault}: the old version stays whole", got == [n, 2, True] and name in tried, f"{got}, {tried}")
    site.goes()
    ready(b)
    c.same("a visit then has the old one, page and program", site.do(STATE), [2, 2 if b.shows else None, True])
    files = version(build, 30)
    site.publish({**files, "sw.js": FULL + files["sw.js"]})
    site.do(UPDATE)
    site.do("await until(async () => { const r = await registration(); return !r.installing && !r.waiting; }); await wait(200)")
    got = site.do("return [(await site_caches()).length, window.PAGE, meta() === await worker_version()]")
    c.same("the disk is full: the same at first", got, [n, 2, True])
    c.is_so("and nothing is said yet", "stored here" not in site.do("return texts() + document.getElementById('home_anew').textContent"))
    no_network(b, c, 2)
    site.publish(three)
    site.do(UPDATE)
    offered(b)
    site.goes()
    ready(b)
    c.same("the next whole one is taken", site.do(STATE), [3, 3 if b.shows else None, True])


def stuck(b):
    """Until the page says that a new version never gets stored."""
    if b.shows:
        site.do("await until(\"A new version can't be stored here.\")")
    else:
        site.do("await until(() => is_there('home_anew') && document.getElementById('home_anew').textContent.includes('fetch it anew'))")


def slowly(b, c, build, three):
    """A slow line: as long as the new version is coming, nobody says that it cannot be stored."""
    print(f"{b.name}: a new version that takes its time")
    said = "return (texts() + document.getElementById('home_anew').textContent).includes('stored here')"
    files = version(build, 34)
    slow = {program(files, ".wasm"): "slow"}
    site.publish(files, faults=slow)
    site.do("long_known()")
    site.goes()
    ready(b)
    start = time.time()
    site.do("await until(async () => (await registration()).installing)")
    # Longer than the 20 seconds after which it used to be said.
    while time.time() < start + 28:
        if site.do(said):
            break
        time.sleep(1)
    c.is_so("nothing is said while it is being stored", not site.do(said) and site.do("return !!(await registration()).installing"))
    offered(b)
    c.is_so("then it is ready", not site.do(said))
    site.goes()
    ready(b)
    site.do(KEPT)
    # Three visits were too short for it.
    files = version(build, 35)
    site.publish(files, faults={program(files, ".wasm"): "slow"})
    site.do("long_known(3)")
    site.goes()
    ready(b)
    stuck(b)
    c.is_so("whoever never stays until it is there hears of it", True)
    site.publish(files)
    site.goes("click('Fetch it anew')" if b.shows else "document.getElementById('home_anew').click()")
    ready(b)
    c.same("and gets it", site.do("return window.PAGE"), 35)
    site.publish(three)
    site.goes()
    ready(b)
    site.do("" if b.shows else REGISTER)
    site.do(KEPT)


def nobody_stays(b, c, build, three):
    """However a new version fails to come: with a network it is said, and there is a way."""
    print(f"{b.name}: nobody stays on an old version without a word")
    full, plain = version(build, 31), version(build, 32, off=True)
    del plain["sw.js"], plain["repair.html"]
    # As an older version of the page, from before there was a worker.
    plain["index.html"] = plain["index.html"].replace(b'<meta name="tmds-version" content="">', b"")
    broken = {**version(build, 33), "sw.js": b"no script at all {"}
    for what, files, number, keeps in (
        ("no room for it", {**full, "sw.js": FULL + full["sw.js"]}, 31, False),
        ("a site that was put back and has no sw.js", plain, 32, False),
        ("a worker that is no script", broken, 33, False),
    ):
        site.publish(files)
        site.goes()
        ready(b)
        # The page asks what the server has, and writes it down.
        site.do("await until(() => localStorage.getItem(`${SITE}old`))")
        c.is_so(f"{what}: at the first look nothing is said", "stored here" not in site.do("return texts() + document.getElementById('home_anew').textContent"))
        site.do("long_known()")
        site.goes()
        ready(b)
        stuck(b)
        # Without a network, and in a hotel's, nothing goes away.
        for how in ("down", "hotel"):
            before = site.do("return (await site_caches()).length")
            site.is_up, site.faults = how != "down", {"index.html": "wrong"}
            if b.shows:
                site.do("await click('Fetch it anew'); await until('That did not work. Is there a network?')")
            else:
                site.do("document.getElementById('home_anew').click(); await until(() => document.getElementById('home_said').textContent.includes('Is there a network?'))")
            c.same(f"{how}: that is said, and everything stays", site.do("return [(await site_caches()).length, !!(await registration())]"), [before, True])
            site.publish(files)
            site.do("document.getElementById('home_said').textContent = ''")
        site.goes("click('Fetch it anew')" if b.shows else "document.getElementById('home_anew').click()")
        ready(b)
        got = site.do("return [window.PAGE, !!navigator.serviceWorker.controller, (await site_caches()).length, localStorage.getItem(`${SITE}old`)]")
        c.same("fetched anew it is there, from the network", got, [number, False, 0, None])
        site.publish(three)
        site.goes()
        ready(b)
        site.do("" if b.shows else REGISTER)
        site.do(KEPT)
    # The page is asked for in the same way in a hotel's network: that says nothing about versions.
    site.publish(three, faults={"index.html": "wrong"})
    site.do("localStorage.removeItem(`${SITE}old`)")
    site.goes()
    ready(b)
    time.sleep(2)
    c.same("a hotel's page is no new version", site.do("return [window.PAGE, localStorage.getItem(`${SITE}old`)]"), [3, None])
    site.publish(three)


def mistakes(b, c, build, three):
    """Versions whose program does not start: it stops, or it hangs."""
    if not b.shows:
        return
    print(f"{b.name}: two versions with a mistake")
    buttons = "return [is_there('home_reload'), is_there('home_anew'), is_there('home_cure')]"
    newer(b, version(build, 41, begins="throw new Error('a mistake');"))
    offered(b)
    page = site.page("a")
    site.do("setTimeout(() => click('Reload'), 100)")
    page = site.page("a", after=page)
    # Once it tries by itself to fetch everything anew.
    site.page("a", after=page)
    site.do("await until(() => !document.getElementById('home').hidden)")
    c.same("it stops at its start: the page says so, with both buttons", site.do(buttons), [True, True, True])
    site.publish(three)
    site.goes("document.getElementById('home_reload').click()")
    ready(b)
    site.do(KEPT)
    c.same("a good one after it is there", site.do(STATE), [3, 3, True])

    # A panic or an error after the start, in a page that a worker has stored.
    site.do("window.tmdsShowFailure('a mistake')")
    c.same("it stops while it runs: both buttons", site.do(buttons), [True, True, True])
    newer(b, version(build, 42))
    site.do("await until(() => document.getElementById('home_reload').textContent.includes('new version'))")
    site.goes("document.getElementById('home_reload').click()")
    ready(b)
    site.do(KEPT)
    c.same("and the next version is offered there", site.do(STATE), [42, 42, True])

    newer(b, version(build, 43, begins="while (true) {}"))
    offered(b)
    site.do("setTimeout(() => click('Reload'), 100)")
    # This ends the whole browser, and not only the tab. It may not have written the note down by then, so somebody may have to come back more than once.
    for n in range(1, 5):
        time.sleep(14 if n == 1 else 60)
        b.close()
        b.open()
        try:
            site.do("await until(() => !document.getElementById('home').hidden)", seconds=20)
            break
        except TimeoutError:
            pass
    print("  it was opened again", n, "times")
    c.same("it hangs: the next time both buttons are there, and no program", site.do(buttons + ".concat(window.PROGRAM ?? null, window.PAGE)"), [True, True, True, None, 43])
    site.publish(three)
    site.do(UPDATE)
    site.do("await until(() => document.getElementById('home_reload').textContent.includes('new version'))")
    site.goes("document.getElementById('home_reload').click()")
    ready(b)
    site.do(KEPT)
    c.same("a good one after it is taken from there", site.do(STATE), [3, 3, True])
    site.do("await wait(4000)")
    c.same("no note is left of a good start", site.do("return localStorage.getItem(`${SITE}starting`)"), None)
    # Somebody comes back after a few seconds, again and again: the note stays as old as it is.
    was = site.do("const at = String(Date.now() - 1000); localStorage.setItem(`${SITE}starting`, at); return at")
    site.goes()
    site.do("await until(() => document.body.classList.contains('app-running') || is_there('home_anew'))")
    now = site.do("return is_there('home_anew') ? 'the buttons' : localStorage.getItem(`${SITE}starting`)")
    # On a computer that is very busy the ten seconds may be over already.
    c.is_so("whoever is impatient gets to the buttons as well", now in (was, "the buttons"), f"{now}, {was}")
    ready(b)
    site.do("await wait(4000)")


def links(b, c):
    if b.shows:
        site.do("location.hash = '#track=1'; await until('This link needs a newer version of the toolkit.')")
        c.is_so("a link that this version does not know", True)
        site.do("history.replaceState(null, '', location.pathname)")


def damaged(b, c, three):
    print(f"{b.name}: what is stored is damaged")
    if b.shows:
        site.do("""const cache = await caches.open((await site_caches()).find((k) => k.endsWith(meta())));
            for (const r of await cache.keys()) if (r.url.endsWith('.js')) await cache.put(r, new Response('throw 1', { headers: { 'content-type': 'text/javascript' } }));""")
        # Started anew, as a browser that runs still has the script in its memory.
        b.close()
        b.forget_cache()
        site.asked()
        b.open()
        came_anew = lambda: any(PROGRAM.fullmatch(n) for n, _ in site.log)
        end = time.time() + 90
        while not came_anew() and time.time() < end:
            time.sleep(3)
            try:
                # As `past_the_note`, but this page may go away at any moment.
                site.do("const el = (id) => document.getElementById(id); if (!el('home').hidden && el('home_title').textContent.includes('may not have finished')) setTimeout(() => el('home_reload').click(), 100)", seconds=5)
            except TimeoutError:
                pass
        c.is_so("the page notices it", came_anew(), site.log)
        ready(b)
        site.do(KEPT)
        c.same("the page fetches itself anew", site.do(STATE), [3, 3, True])
    site.do("for (const k of await site_caches()) await caches.delete(k)")
    site.goes()
    ready(b)
    c.same("the browser has cleared the files: they come from the network", site.do("return window.PAGE"), 3)
    if b.shows:
        whole = "await until(async () => { const k = await site_caches(); return k.length === 1 && (await (await caches.open(k[0])).keys()).length === %d; })"
        site.do(whole % (len(three) - 2))
        c.is_so("and are stored again", True)
        site.do("const cache = await caches.open((await site_caches())[0]); for (const r of await cache.keys()) if (r.url.endsWith('.wasm')) await cache.delete(r)")
        site.goes()
        ready(b)
        site.do(whole % (len(three) - 2))
        c.is_so("also if only one is gone", True)


def cures(b, c, one, three, off):
    print(f"{b.name}: a worker that refuses everything, repair.html, and the switch")
    site.publish({**one, "sw.js": BROKEN})
    site.do(UPDATE + "await until(async () => { const r = await registration(); return !r.installing && !r.waiting; }); await wait(300)")
    c.is_so("the broken worker has this page", site.do("return await fetch('icon-192.png').then(() => false, () => true)"))
    b.close()
    b.open(waits=False)
    time.sleep(6)
    # Firefox goes past a worker that fails like that.
    c.is_so("nothing can be seen any more, but in Firefox", bool(site.tabs) == (b.name == "Firefox"), site.tabs)
    b.close()
    site.publish(three)
    site.asked()
    b.open(waits=False)
    # No page can say when the browser has looked, but the server can.
    end = time.time() + LATE
    while time.time() < end and all(n != "sw.js" for n, _ in site.log):
        time.sleep(0.5)
    time.sleep(8)
    b.close()
    b.open()
    ready(b)
    c.same("one visit after the next version it is cured", site.do("return [window.PAGE, meta() === await worker_version()]"), [3, True])

    site.goes("location.href = 'repair.html'")
    site.goes("document.getElementById('repair').click()")
    ready(b)
    c.same("repair.html: nothing of ours is stored", site.do("return [(await site_caches()).length, window.PAGE, navigator.serviceWorker.controller]"), [0, 3, None])
    site.do("" if b.shows else REGISTER)
    site.do(KEPT)
    c.same("and the page is stored anew", site.do(STATE), [3, 3 if b.shows else None, True])

    # Without a network it leaves everything as it is.
    site.goes("location.href = 'repair.html'")
    site.is_up = False
    refused = "document.getElementById('said').textContent = ''; document.getElementById('repair').click(); await until(() => document.getElementById('said').textContent.includes('did not work')); return [(await site_caches()).length > 0, !!(await registration())]"
    c.same("repair.html without a network changes nothing", site.do(refused), [True, True])
    site.publish(three, faults={"index.html": "wrong"})
    c.same("nor in a hotel's", site.do(refused), [True, True])

    site.publish(off)
    site.goes("location.href = './'")
    ready(b)
    # The browser looks for it by itself.
    site.do("await until(async () => !(await registration()) && !(await site_caches()).length)")
    c.is_so("the switch: no worker, and nothing of ours stored", True)
    c.is_so("no word of a new version", "new version" not in site.do("return texts() + document.getElementById('home_reload').textContent"))
    site.goes()
    ready(b)
    time.sleep(5)
    got = site.do("return [window.PAGE, meta(), !!(await registration()), (await site_caches()).length]")
    c.same("the next page comes from the network, and registers none", got, [4, "", False, 0])
    theirs = "const all = []; for (const name of ['somebody.else', '%s']) all.push(await (await (await caches.open(name)).match('/other/x'))?.text()); return all"
    c.same("somebody else's cache is still there, and that of a copy", site.do(theirs % COPY), ["theirs", "theirs"])
    if b.shows and site.rom:
        site.do("await until('Drive 2')")
        c.is_so("and so is the library", True)
    # And on again.
    site.publish(three)
    b.close()
    b.forget_cache()
    b.open()
    ready(b)
    site.do("" if b.shows else REGISTER)
    site.do(KEPT)
    c.same("switched on again it is as before", site.do(STATE), [3, 3 if b.shows else None, True])
    b.close()


def private(b, c, one, plain):
    print(f"{b.name}: a private window, and a build for other tests")
    site.publish(one)
    b.open(private=True)
    ready(b)
    if not b.shows:
        site.do("await navigator.serviceWorker?.register('sw.js').catch(() => {})")
    site.do(KEPT)
    c.same("a private window has the page, and a worker of its own", site.do(STATE), [1, 1 if b.shows else None, True])
    site.is_up = False
    site.goes()
    ready(b)
    c.same("it works without a network as long as it is open", site.do(STATE), [1, 1 if b.shows else None, True])
    b.close()
    site.publish(one)
    b.open(private=True)
    c.same("and nothing is left of it", site.do("return [(await site_caches()).length, !!(await registration()), localStorage.length]"), [0, False, 0])
    b.close()
    site.publish(plain)
    site.asked()
    b.open()
    ready(b)
    time.sleep(6)
    c.is_so("a build that worker.py has not seen has no worker", not site.do("return !!(await registration())") and all(n != "sw.js" for n, _ in site.log), site.log)
    b.close()


def try_all(name, path, build):
    one, two, three = (version(build, n) for n in (1, 2, 3))
    off = version(build, 4, off=True)
    plain = {}
    for file in os.listdir(build):
        if not file.startswith("."):
            with open(os.path.join(build, file), "rb") as f:
                plain[file] = agent(f.read()) if file == "index.html" else f.read()
    c, b, other = Checks(name), Browser(name, path), Browser(name, path)
    try:
        first_visit(b, c, one)
        no_network(b, c, 1, drives=True)
        new_version(b, c, two)
        half(b, c, build, three)
        links(b, c)
        slowly(b, c, build, three)
        nobody_stays(b, c, build, three)
        mistakes(b, c, build, three)
        damaged(b, c, three)
        cures(b, c, one, three, off)
        other.shows = b.shows
        private(other, c, one, plain)
    except Exception:
        c.is_so("it goes on", False, f"{traceback.format_exc()}\nasked for last: {site.log[-14:]}")
        try:
            print("  the worker:", site.do("""const r = await registration(), all = {}; for (const k of await site_caches()) all[k] = (await (await caches.open(k)).keys()).length;
                return [r?.installing?.state, r?.waiting?.state, r?.active?.state, await worker_version(), meta(), all]""", seconds=10))
            print("  the page:", site.do("return [document.getElementById('home').hidden, document.getElementById('home_title').textContent, {...localStorage}]", seconds=10))
        except Exception as e:
            print("  no page answers:", type(e).__name__)
    finally:
        b.end()
        other.end()
    print(f"{name}: {c.n - c.failed} of {c.n}", flush=True)
    return c.failed


def times(name, path, build):
    """The first visit until the app has begun, with a worker and without one, in turns."""
    watch = b"<head><script>window.name ||= 'a'; new MutationObserver(() => { const l = document.getElementById('loading'); if (l?.hidden && !window.BEGAN) window.BEGAN = performance.now(); }).observe(document, { subtree: true, attributes: true, childList: true });</script>"
    took = {"without": [], "with": []}
    with tempfile.TemporaryDirectory() as dist:
        for file in os.listdir(build):
            if not file.startswith("."):
                with open(os.path.join(build, file), "rb") as f, open(os.path.join(dist, file), "wb") as to:
                    to.write(agent(f.read()).replace(b"<head>", watch, 1) if file == "index.html" else f.read())
        read = lambda: {n: open(os.path.join(dist, n), "rb").read() for n in os.listdir(dist)}
        kinds = {"without": read()}
        worker.give(dist)
        kinds["with"] = read()
    for _ in range(7):
        for kind, files in kinds.items():
            site.publish(files)
            b = Browser(name, path)
            try:
                b.open()
                took[kind].append(site.do("await until(() => window.BEGAN); return window.BEGAN"))
            finally:
                b.end()
    for kind, all_ in took.items():
        print(f"{name}, {kind} a worker: {statistics.median(all_):.0f} ms, {min(all_):.0f} to {max(all_):.0f}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("build")
    p.add_argument("--rom")
    p.add_argument("--only", help="one browser")
    p.add_argument("--times", action="store_true", help="measures first visits instead; `build` is one as it is published")
    p.add_argument("--port", type=int, default=8841)
    a = p.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    if a.rom:
        with open(a.rom, "rb") as f:
            site.rom = f.read()
    run.PORT = a.port
    threading.Thread(target=Server(("127.0.0.1", a.port), Handler).serve_forever, daemon=True).start()
    failed = 0
    for name, path in run.browsers():
        if a.only and a.only != name:
            continue
        if a.times:
            if name != "Firefox":
                times(name, path, a.build)
        else:
            failed += try_all(name, path, a.build)
    if not a.times:
        print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
