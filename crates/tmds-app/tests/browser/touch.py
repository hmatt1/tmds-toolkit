"""A visitor drives a race with two thumbs, in real Chrome and Edge as a phone, upright and on its side (`docs/studio/touch.md`).

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    python crates/tmds-app/tests/browser/touch.py target/browser-tests --rom path/to/rom.nds

The touches are the browser's own (`Input.dispatchTouchEvent` of its developer protocol), so they go the whole way that a finger's go, with everything a
browser does with them besides. Without windows, muted, with throwaway profiles, from 127.0.0.1. `--keep` keeps pictures in a folder.
Only Python's own library is needed. Nothing leaves this computer.
"""

import argparse
import base64
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request

sys.dont_write_bytecode = True
import run as app  # noqa: E402

# So that this can run beside the other tests.
PORT = 8824
# Pixels in a point. Said to the browser itself: one that is only emulated does not reach the size of the canvas.
SHARP = 2
SIZES = {"small": (360, 640), "upright": (390, 844), "lying": (844, 390), "tablet": (820, 1180), "fold": (960, 520)}

ADD = """(async () => {
  const game = await (await fetch('/rom')).blob();
  const data = new DataTransfer();
  data.items.add(new File([game], 'PERSONAL NAME.nds'));
  for (const type of ['dragenter', 'dragover', 'drop'])
    document.getElementById('tmds_canvas').dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
})()"""


class Page:
    """A page, by the browser's developer protocol: a WebSocket with JSON in it."""

    def __init__(self, profile, tab=None):
        """`tab`: the one with this id, and not the first one."""
        end = time.time() + 30
        while True:
            try:
                # The browser takes a free port, and writes down which.
                with open(os.path.join(profile, "DevToolsActivePort"), encoding="utf-8") as f:
                    port = int(f.readline())
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=2) as r:
                    pages = [p for p in json.load(r) if p["type"] == "page" and tab in (None, p["id"])]
                if pages:
                    break
            except (OSError, ValueError):
                pass
            if time.time() > end:
                raise RuntimeError("the browser does not answer")
            time.sleep(0.2)
        self.port, self.id = port, pages[0]["id"]
        path = pages[0]["webSocketDebuggerUrl"].split(str(port), 1)[1]
        self.s = socket.create_connection(("127.0.0.1", port), timeout=60)
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall(f"GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode())
        self.f = self.s.makefile("rb")
        while self.f.readline().strip():
            pass
        self.n = 0
        self.fingers = {}
        # What the browser has said without being asked.
        self.events = []

    def read(self):
        whole = b""
        while True:
            a, b = self.f.read(2)
            n = b & 127
            if n > 125:
                n = struct.unpack(">H" if n == 126 else ">Q", self.f.read(2 if n == 126 else 8))[0]
            part = self.f.read(n)
            if a & 15 < 3:
                whole += part
                if a & 128:
                    return json.loads(whole)

    def ask(self, method, **params):
        self.n += 1
        text = json.dumps({"id": self.n, "method": method, "params": params}).encode()
        mask = os.urandom(4)
        n = len(text)
        head = bytes([129, 128 | n]) if n < 126 else bytes([129, 254]) + struct.pack(">H", n) if n < 65536 else bytes([129, 255]) + struct.pack(">Q", n)
        self.s.sendall(head + mask + bytes(c ^ mask[i % 4] for i, c in enumerate(text)))
        while True:
            got = self.read()
            if "method" in got:
                self.events.append(got)
            if got.get("id") == self.n:
                if "error" in got:
                    raise RuntimeError(f"{method}: {got['error']}")
                return got["result"]

    def run(self, code):
        got = self.ask("Runtime.evaluate", expression=code, awaitPromise=True, returnByValue=True)
        if "exceptionDetails" in got:
            raise RuntimeError(json.dumps(got["exceptionDetails"])[:600])
        return got["result"].get("value")

    def seen(self):
        return json.loads(self.run("window.tmdsSeen ? window.tmdsSeen() : '[]'"))

    def until(self, what, seconds=40):
        end = time.time() + seconds
        while time.time() < end:
            texts = [t for t, _ in self.seen()]
            if what(texts) if callable(what) else any(what in t for t in texts):
                return texts
            time.sleep(0.05)
        raise RuntimeError(f"never seen: {what}\n" + "\n".join(t for t, _ in self.seen())[:1500])

    def place(self, text):
        found = [at for t, at in self.seen() if t == text or t.startswith(text + "\n")]
        if not found:
            raise RuntimeError(f"there is no {text}")
        return found[-1]

    def touch(self, kind, fingers=None):
        points = [{"x": x, "y": y, "id": i} for i, (x, y) in (fingers or self.fingers).items()]
        self.ask("Input.dispatchTouchEvent", type=kind, touchPoints=points)

    def down(self, finger, at):
        self.fingers[finger] = at
        self.touch("touchStart")

    def move(self, finger, at):
        self.fingers[finger] = at
        self.touch("touchMove")

    def up(self, finger):
        """Here the browser wants to know who is lifted, not who is still there."""
        self.touch("touchEnd", {finger: self.fingers.pop(finger)})

    def touch_at(self, at):
        self.down(9, at)
        time.sleep(0.06)
        self.up(9)
        time.sleep(0.25)

    def tap(self, text):
        self.until(lambda all: any(t == text or t.startswith(text + "\n") for t in all))
        time.sleep(0.15)
        self.down(9, self.place(text))
        time.sleep(0.06)
        self.up(9)
        time.sleep(0.25)

    def tabs(self, what, method="GET"):
        with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{self.port}/json/{what}", method=method), timeout=5) as r:
            return r.read()

    def turn(self, w, h):
        self.ask("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=0, mobile=True)

    def is_lit(self, at):
        """Whether a field is painted as held here. The app paints what the drive holds, not where fingers are."""
        shot = self.ask("Page.captureScreenshot", format="png")["data"]
        gray = self.run("""(async () => {
          const picture = await createImageBitmap(await (await fetch('data:image/png;base64,%s')).blob());
          const c = new OffscreenCanvas(picture.width, picture.height).getContext('2d');
          c.drawImage(picture, 0, 0);
          return c.getImageData(%d * picture.width / innerWidth, %d * picture.height / innerHeight, 1, 1).data[0];
        })()""" % (shot, *at))
        return gray > 65

    def shot(self, keep, name):
        if keep:
            with open(os.path.join(keep, name + ".png"), "wb") as f:
                f.write(base64.b64decode(self.ask("Page.captureScreenshot", format="png")["data"]))


def reach(p, what, beside):
    """Moves a page with the thumb, from beside this text, until another one is seen. `what`: that text, or what says of all that is seen whether it is there."""
    is_there = what if callable(what) else lambda all: any(what in t for t in all)
    for _ in range(40):
        if is_there([t for t, _ in p.seen()]):
            return
        x, y = p.place(beside) if any(t.startswith(beside) for t, _ in p.seen()) else at
        at = (x, y)
        p.down(4, at)
        for i in range(6):
            p.move(4, (x, y - 12 * (i + 1)))
            time.sleep(0.02)
        time.sleep(0.15)
        p.up(4)
        time.sleep(0.2)


PARTS = ("Blocks", "Cars", "Pictures", "Sounds", "Texts", "Game files")


def go(p, name):
    """To one of the places, or to a part of the game, by what is on the screen: on a computer all are in the bar; a phone has *More* for some, and an open track has only the way back."""
    if name in PARTS:
        go(p, "Explore the game")
    for _ in range(6):
        # An open track has none of the bar but the word on the way back, and the builder only its arrow.
        is_bar = "Replays" in p.until(lambda all: any(t in ("Home", "Details") or t.startswith("<") for t in all))
        if is_bar and any(t == name for t, _ in p.seen()):
            p.tap(name)
            return
        if is_bar:
            # The bar's, right behind *Build*. A thing in the library has one as well.
            names = [t for t, _ in p.seen()]
            p.touch_at([at for _, at in p.seen()][names.index("Build") + 1])
        else:
            # The button with the arrow is at the top left.
            p.down(9, min(p.seen(), key=lambda s: s[1][0] + s[1][1])[1])
            time.sleep(0.06)
            p.up(9)
        time.sleep(0.4)
    raise RuntimeError(f"no way to {name}\n" + "\n".join(t for t, _ in p.seen())[:1500])


def go_on(p):
    """From Home to what somebody was at the last time."""
    said = ("Go on with", "Go on building")
    texts = p.until(lambda all: any(t in said for t in all), 90)
    p.tap(next(t for t in texts if t in said))


def back(p, what):
    """The phone's "back", as far as a page can press it. It must not leave the page."""
    before = p.run("[location.href, history.state !== null]")
    if not before[1]:
        raise RuntimeError(f"{what}: there is no entry for it, and it would leave the page")
    p.run("history.back()")
    time.sleep(0.5)
    if p.run("location.href") != before[0]:
        raise RuntimeError(f"{what}: it has left the page")


def choose(p, size, keep, name):
    """Another race: the list opens, moves with the thumb and not with a tap, and what is tapped is there."""
    # The way back to Home.
    left = p.run("JSON.stringify(history.state)")
    if not any(t.startswith("Stadium A3") for t, _ in p.seen()):
        p.tap("Stadium A1")
    at = p.until(lambda all: any(t.startswith("Stadium A3") for t in all)) and p.place("Stadium A3")
    p.shot(keep, f"{name}_list")
    p.down(4, at)
    for y in range(12):
        p.move(4, (at[0], at[1] - 15 * (y + 1)))
        time.sleep(0.02)
    # It stays where it is let go, and nothing was chosen.
    time.sleep(0.2)
    p.up(4)
    time.sleep(0.4)
    moved = [xy for t, xy in p.seen() if t.startswith("Stadium A3\n")]
    if moved and at[1] - moved[0][1] < 100:
        raise RuntimeError(f"the list does not move: {at}, {moved}")
    if size[0] < 560 or size[1] < 700:
        # "Back" closes the list, and the entry for it is used up. It opens again, where somebody was in it, and *Close* takes the entry along.
        there = lambda all: any(t.startswith("Stadium B1\n") for t in all)
        back(p, "the list")
        p.until(lambda all: not there(all))
        for _ in range(2):
            p.tap("Stadium A1")
            p.until(there)
            p.tap("Close")
            p.until(lambda all: not there(all))
        time.sleep(0.5)
        if p.run("JSON.stringify(history.state)") != left:
            raise RuntimeError("nothing is open, and somebody who wants to leave is held back")
        # Two "backs" without a touch in between: each closes one, the list of cameras and then the sheet below it.
        p.tap("Stadium A1")
        p.until(there)
        p.tap("Overview")
        p.until("Above the car")
        page = p.run("location.href")
        p.run("history.back(); setTimeout(() => history.back(), 120)")
        p.until(lambda all: not there(all) and "Above the car" not in all)
        time.sleep(0.5)
        if p.run("[location.href, JSON.stringify(history.state)]") != [page, left]:
            raise RuntimeError("two quick backs have left the page, or an entry is left over")
        p.tap("Stadium A1")
        p.until(there)
    p.tap("Stadium B1")
    p.until(lambda all: "Drive" in all and any("0:52.84" in t or t == "Stadium B1" for t in all))


def interrupt(p, size, gas):
    """With a thumb on the gas: the system takes it away, the phone is turned, another tab comes to the front. Never is anything held afterwards."""
    spot = (gas[0], gas[1] + 25)

    def gas_is(want, what):
        end = time.time() + 5
        while p.is_lit(spot) != want:
            if time.time() > end:
                raise RuntimeError(f"{what}: the gas is {'not ' if want else ''}held")

    def is_paused():
        return any(t == "Paused" for t, _ in p.seen())

    gas_is(True, "at first")
    p.fingers.clear()
    p.ask("Input.dispatchTouchEvent", type="touchCancel", touchPoints=[])
    gas_is(False, "cancelled")
    if is_paused():
        raise RuntimeError("a cancelled touch is no pause")
    p.down(1, gas)
    gas_is(True, "after that")

    p.turn(*size[::-1])
    time.sleep(0.5)
    p.move(1, (gas[0] % size[1], min(gas[1], size[0]) - 5))
    time.sleep(0.2)
    p.turn(*size)
    time.sleep(0.5)
    gas_is(False, "turned")
    p.up(1)
    p.down(1, gas)
    gas_is(True, "after turning")

    # Another tab, for real. The finger's end is never told: its page is not the one in front.
    other = json.loads(p.tabs("new?about:blank", "PUT"))["id"]
    p.tabs(f"activate/{other}")
    time.sleep(1.5)
    if not p.run("document.hidden"):
        raise RuntimeError("the page is not hidden")
    p.tabs(f"activate/{p.id}")
    p.tabs(f"close/{other}")
    p.until("Paused")
    gas_is(False, "back again")
    p.up(1)
    p.down(1, gas)
    gas_is(True, "before going back")
    p.until(lambda all: "Paused" not in all)
    # The race runs: "back" pauses it, and the drive is still there.
    back(p, "the race")
    p.until("Paused")
    p.up(1)
    p.down(1, gas)
    gas_is(True, "and on")
    p.until(lambda all: "Paused" not in all)


def drive(p, size, keep, name):
    w, h = size
    p.ask("Page.enable")
    # What the page has asked the browser not to do, and what reached it nevertheless.
    p.ask("Page.addScriptToEvaluateOnNewDocument", source="""window.tmdsTouches = []; window.tmdsStood = 0;
      let last = 0;
      document.addEventListener('visibilitychange', () => { last = 0; });
      const see = (t) => { if (last) window.tmdsStood = Math.max(window.tmdsStood, t - last); last = document.hidden ? 0 : t; requestAnimationFrame(see); };
      requestAnimationFrame(see);
      for (const t of ['touchstart', 'touchmove', 'touchend', 'touchcancel'])
        window.addEventListener(t, (e) => window.tmdsTouches.push([t, e.isTrusted, e.touches.length]), { capture: true, passive: true });""")
    p.turn(w, h)
    p.ask("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    p.ask("Page.navigate", url=f"http://127.0.0.1:{app.PORT}/store/index.html")
    p.until("Add your game")
    inside = p.run("[innerWidth, innerHeight, visualViewport.scale]")
    if inside != [w, h, 1]:
        raise RuntimeError(f"the page is {inside}")
    canvas = p.run("(() => { const c = document.getElementById('tmds_canvas'); return [c.width, c.height]; })()")
    if canvas != [w * SHARP, h * SHARP]:
        raise RuntimeError(f"the canvas is {canvas}")
    p.run(ADD)
    p.until("It is stored in this browser")
    p.tap("OK")
    p.shot(keep, f"{name}_home")
    go_on(p)
    p.until("Drive")
    time.sleep(0.5)
    p.shot(keep, f"{name}_race")
    choose(p, size, keep, name)
    p.run("window.tmdsStood = 0")
    p.tap("Drive")
    # In the picture in which it begins the app's bars are still there.
    p.until("Gas")
    texts = p.until(lambda all: "Gas" in all and "Details" not in all)
    if any("How to drive" in t for t in texts):
        raise RuntimeError(f"it is not alone: {texts}")
    gas, brake = p.place("Gas"), p.place("Brake")
    # The arrows have no text. The field is on the other side of the window, as high as the pedals.
    middle = (w * 0.25 + 6, brake[1] + 30) if h > w else (w - gas[0], brake[1] + 30)
    left, right = (middle[0] - 40, middle[1]), (middle[0] + 40, middle[1])
    # Below the field: a thumb that has just missed it.
    p.down(1, (gas[0], h - 3))
    p.shot(keep, f"{name}_countdown")
    time.sleep(3.2)
    def steers(want):
        end = time.time() + 5
        while (is_so := (p.is_lit(left), p.is_lit(right))) != want:
            if time.time() > end:
                raise RuntimeError(f"left and right are {is_so}, not {want}")

    steers((False, False))
    p.down(2, left)
    steers((True, False))
    p.move(2, right)
    steers((False, True))
    if not p.is_lit((gas[0], gas[1] + 25)):
        raise RuntimeError("the gas is not held")
    p.up(2)
    steers((False, False))
    # In the middle of a race nobody leaves by mistake.
    if not p.run("(() => { const e = new Event('beforeunload', { cancelable: true }); window.dispatchEvent(e); return e.defaultPrevented; })()"):
        raise RuntimeError("the page would be left without a question, and the drive with it")
    interrupt(p, size, gas)
    # Both thumbs: left, over to right without being lifted, up; and once from the gas to the brake.
    for i in range(6):
        p.down(2, left)
        time.sleep(0.12)
        for x in range(4):
            p.move(2, (left[0] + 20 * (x + 1), left[1]))
            time.sleep(0.02)
        if i == 2:
            p.shot(keep, f"{name}_driving")
        time.sleep(0.1)
        p.up(2)
        time.sleep(0.25)
        if i == 3:
            p.move(1, brake)
            time.sleep(0.15)
            p.move(1, gas)
    # A double tap and a pull downwards on the picture: a browser would zoom, or load the page again.
    for _ in range(2):
        p.down(3, (w / 2, h * 0.3))
        p.up(3)
    p.down(3, (w / 2, h * 0.15))
    for y in range(8):
        p.move(3, (w / 2, h * (0.15 + 0.05 * y)))
    p.up(3)
    p.tap("Pause")
    p.until("Paused")
    p.shot(keep, f"{name}_paused")
    if p.run("[visualViewport.scale, scrollX, scrollY]") != [1, 0, 0]:
        raise RuntimeError("the browser has zoomed or scrolled")
    # The thumb is still on the gas. Until it is lifted, a card that has come up under it does nothing.
    p.tap("Stop")
    p.until("Stopped before the finish")
    p.tap("Keep it")
    p.until("Stopped before the finish")
    p.up(1)
    p.shot(keep, f"{name}_stopped")
    p.tap("Keep it")
    p.until("Drive 1 is stored on this device.")
    p.until("Details")
    p.shot(keep, f"{name}_kept")
    p.tap("Details")
    # The longer name is there where it fits.
    names = ("Ghosts and lines (", "Ghosts (")
    ghosts = p.until(lambda all: any(t.startswith(names) for t in all))
    p.tap(next(t for t in ghosts if t.startswith(names)))
    reach(p, "Checked: its buttons give exactly this drive.", "Drive 1")
    p.until("Checked: its buttons give exactly this drive.")
    p.shot(keep, f"{name}_checked")
    touches = p.run("window.tmdsTouches")
    most = max(n for _, _, n in touches)
    kinds = {k: sum(t == k for t, _, _ in touches) for k in ("touchstart", "touchmove", "touchend", "touchcancel")}
    all_lifted = kinds["touchstart"] == kinds["touchend"] + kinds["touchcancel"] and touches[-1][2] == 0
    if not all(trusted for _, trusted, _ in touches) or most != 2 or not all_lifted:
        raise RuntimeError(f"{kinds}, up to {most} fingers")
    lose_the_card(p, keep, name)
    if name.endswith("_small"):
        no_answer(p)
    return f"{kinds}, up to {most} fingers"


def lose_the_card(p, keep, name):
    """As phones do to a page in the background. The canvas is empty then, so the page itself has to say it, with a way back."""
    p.ask("Browser.crashGpuProcess")
    end = time.time() + 20
    while p.run("document.getElementById('home_reload').offsetParent === null"):
        if time.time() > end:
            raise RuntimeError("nobody says that the graphics card is gone")
        time.sleep(0.2)
    said = p.run("document.getElementById('home').innerText")
    if "The graphics card has stopped" not in said or "Try one of these" in said:
        raise RuntimeError(f"it says: {said}")
    p.shot(keep, f"{name}_lost")
    p.run("document.getElementById('home_reload').click()")
    time.sleep(1)
    # Whoever wants to leave can.
    p.until("Go on with")
    if p.run("history.state") is not None:
        raise RuntimeError("an entry is left over")
    # The game and the drive are still there.
    go_on(p)
    p.until("Drive")
    p.until("of 4")


def no_answer(p):
    """A card that says nothing any more, not even that it is gone: the page has asked it for a while then."""
    p.run("""window.tmdsAnswers = [];
      window.tmdsAsked = GPUQueue.prototype.onSubmittedWorkDone;
      GPUQueue.prototype.onSubmittedWorkDone = () => new Promise((yes) => window.tmdsAnswers.push(yes))""")
    gone = "document.getElementById('home_reload').offsetParent !== null"
    time.sleep(12)
    if p.run(gone):
        raise RuntimeError("the page gives up too soon")
    end = time.time() + 40
    while not p.run(gone):
        if time.time() > end:
            raise RuntimeError("nobody says that the graphics card doesn't answer")
        time.sleep(0.5)
    # It was only very busy: all is as it was, and can be touched.
    p.run("GPUQueue.prototype.onSubmittedWorkDone = window.tmdsAsked; window.tmdsAnswers.forEach((yes) => yes())")
    time.sleep(1)
    if p.run(gone) or p.run("document.getElementById('tmds_canvas').offsetParent === null"):
        raise RuntimeError("it has answered, and the page still says that it doesn't")
    go(p, "Library")
    p.until("Your game")


# The app holds the race if no picture came for so long (`AWAY` in tmds-session's drive.rs), and lets go of everything. On a machine that is so busy
# nothing is learnt of the fingers.
AWAY = 1000


def stood_still(page):
    """How long the page had no picture, in ms, if that is why a visit has failed."""
    try:
        stood = page.run("window.tmdsStood")
    except Exception:  # noqa: BLE001
        return None
    return round(stood) if stood and stood > AWAY else None


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("store")
    a.add_argument("--rom", required=True)
    a.add_argument("--only", help="one browser")
    a.add_argument("--keep", help="a folder for pictures, outside the repository")
    a.add_argument("--port", type=int, default=PORT, help="where the pages come from; a free one if it is taken")
    a = a.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom, port=a.port)
    failed = 0
    for name, program in app.browsers():
        if name == "Firefox" or a.only and a.only != name:
            continue
        for which, size in SIZES.items():
            for again in (2, 1, 0):
                profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
                command = app.command(name, program, profile, "about:blank", False)
                command[1:1] = ["--remote-debugging-port=0", f"--force-device-scale-factor={SHARP}", "--remote-allow-origins=*"]
                process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                page = None
                try:
                    page = Page(profile)
                    print(f"{name}, {which}: ok.", drive(page, size, a.keep, f"{name}_{which}"), flush=True)
                    break
                except Exception as e:  # noqa: BLE001
                    stood = page and stood_still(page)
                    if again and stood:
                        print(f"{name}, {which}: once more, this computer is too busy: no picture for {stood} ms. {str(e)[:100]!r}", flush=True)
                        continue
                    failed += 1
                    print(f"{name}, {which}: FAILED: {e}", flush=True)
                    if page and a.keep:
                        try:
                            page.shot(a.keep, f"{name}_{which}_failed")
                        except Exception:  # noqa: BLE001
                            pass
                    break
                finally:
                    app.stop(process, profile)
                    shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
