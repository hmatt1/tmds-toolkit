"""Somebody makes a block of their own in the real Chrome and Edge of this computer, and gives a track of theirs to a friend.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    python crates/tmds-app/tests/browser/blocks.py target/browser-tests --rom path/to/rom.nds

Without windows, muted, with throwaway profiles, from 127.0.0.1 (`run.py`). On a computer's size with a mouse and keys, on those of phones and tablets with fingers
(`touch.py`): all of it is the browser's own input, by its developer protocol, so it goes the whole way.

`block`: a straight of the page *Blocks* gets a hill, half a metre more, a test drive, grass and a boost. The page is loaded again, and the same block goes on. A point is
pulled, and the tab is closed before that is stored: the next one has it, and there is still one block. Then it is on a track. `share`: a small track is built and made into a
file, which another browser opens that has never seen it, with a game of its own: it is driven there, and all of it is stored. `hill`: somebody builds with a hill of their own.
A straight on the track becomes one, a second one is put down, both are driven over and are there after the page was loaded again. The block is changed in the library, the
track takes the new one when it is asked, and keeps it when the block is deleted.

`--keep` keeps pictures in a folder. Only Python's own library is needed. Nothing leaves this computer.
"""

import argparse
import base64
import json
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import run as app  # noqa: E402
import touch  # noqa: E402

# So that this can run beside the other tests.
PORT = 8868
COMPUTER = (1280, 800)
SIZES = {"computer": COMPUTER, **touch.SIZES}
NOT_STORED = "Not stored"

# Before anything of the page runs: what it logs, and the files that it hands to the browser.
WATCH = """window.tmdsSaid = []; window.tmdsFiles = [];
for (const kind of ['info', 'log', 'warn', 'error', 'debug']) {
  const before = console[kind].bind(console);
  console[kind] = (...a) => { window.tmdsSaid.push(a.join(' ')); before(...a); };
}
{
  const blobs = new Map();
  const make = URL.createObjectURL.bind(URL);
  URL.createObjectURL = (b) => { const url = make(b); blobs.set(url, b); return url; };
  const click = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    if (!this.download) return click.call(this);
    const name = this.download;
    blobs.get(this.href).arrayBuffer().then((b) => {
      let text = '';
      for (const one of new Uint8Array(b)) text += String.fromCharCode(one);
      window.tmdsFiles.push([name, btoa(text)]);
    });
  };
}"""
# As the browser asks when somebody closes the tab.
ASKS = "(() => { const e = new Event('beforeunload', { cancelable: true }); window.dispatchEvent(e); return e.defaultPrevented; })()"
DROP = """(() => {
  const bytes = Uint8Array.from(atob('%s'), (c) => c.charCodeAt(0));
  const data = new DataTransfer();
  data.items.add(new File([bytes], %s));
  for (const type of ['dragenter', 'dragover', 'drop'])
    document.getElementById('tmds_canvas').dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
})()"""
KEYS = {"ArrowUp": 38, "Space": 32, "Escape": 27}


class Person:
    """What somebody does here, with a mouse or with a finger, whatever stands behind it."""

    size = COMPUTER

    @property
    def by_finger(self):
        return self.size != COMPUTER

    def all(self, text):
        return [at for t, at in self.seen() if t == text or t.startswith(text + "\n")]

    def says(self, text):
        return any(text in t for t, _ in self.seen())

    def press(self, at):
        """A tap, or a click."""
        if self.by_finger:
            self.down(9, at)
            time.sleep(0.06)
            self.up(9)
            time.sleep(0.25)
            return
        self.mouse("mouseMoved", at)
        time.sleep(0.08)
        self.mouse("mousePressed", at)
        time.sleep(0.06)
        self.mouse("mouseReleased", at)
        time.sleep(0.08)
        # Away from it, or its explanation lies over what comes next.
        self.mouse("mouseMoved", (3, self.size[1] - 3))
        time.sleep(0.2)

    def tap(self, text, which=-1):
        """The last one that is exactly this, or begins with this line. `which`: another one of them."""
        end = time.time() + 40
        while len(self.all(text)) <= max(which, 0):
            if time.time() > end:
                raise RuntimeError(f"nobody can tap {text!r}\n" + "\n".join(t for t, _ in self.seen())[:1500])
            time.sleep(0.05)
        time.sleep(0.15)
        self.press(self.all(text)[which])

    def beside(self, text, row):
        """What stands in the same row as this text: the nearest one to its right."""
        x, y = self.all(row)[-1]
        found = [at for t, at in self.seen() if re.fullmatch(text, t) and abs(at[1] - y) < 12 and at[0] > x]
        return min(found, default=None, key=lambda at: at[0])

    def value(self, row):
        """The number in this row, as `1.5 m`. `None`: there is none, as for a shape of one's own."""
        at = self.beside(r"-?[\d.]+ m", row) if self.all(row) else None
        return next((t for t, p in self.seen() if p == at), None)

    def drag(self, way):
        """With the button down. A finger drags the picture."""
        self.mouse("mouseMoved", way[0])
        time.sleep(0.15)
        self.mouse("mousePressed", way[0])
        for at in way[1:]:
            time.sleep(0.06)
            self.mouse("mouseMoved", at, held=True)
        time.sleep(0.1)
        self.mouse("mouseReleased", way[-1])
        time.sleep(0.15)

    def fine(self, what):
        """Everything is stored, and the browser would not ask before the page is left."""
        end = time.time() + 15
        while self.asks():
            if time.time() > end:
                raise RuntimeError(f"it asks before the page is left: {what}")
            time.sleep(0.05)

    def without(self, text, what):
        if self.says(text):
            raise RuntimeError(f"{what}: there is {text}\n" + "\n".join(t for t, _ in self.seen())[:1200])

    def ok(self):
        """Closes the message, if there is one: it would lie over something."""
        time.sleep(0.4)
        for _ in range(3):
            if not self.all("OK"):
                return
            self.press(self.all("OK")[-1])

    def pedal(self, down):
        if not self.by_finger:
            return self.key("ArrowUp", down)
        if down:
            self.down(1, self.place("Gas"))
        elif 1 in self.fingers:
            self.up(1)


class Page(Person, touch.Page):
    """A page in a real browser."""

    def begin(self, size):
        """Before the first page of this tab."""
        self.size = size
        self.ask("Page.enable")
        self.ask("Page.addScriptToEvaluateOnNewDocument", source=WATCH)
        self.ask("Emulation.setDeviceMetricsOverride", width=size[0], height=size[1], deviceScaleFactor=0, mobile=self.by_finger)
        if self.by_finger:
            self.ask("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
        self.ask("Page.navigate", url=f"http://127.0.0.1:{app.PORT}/store/index.html")

    def mouse(self, kind, at, held=False):
        pressed = kind == "mousePressed"
        self.ask(
            "Input.dispatchMouseEvent",
            type=kind,
            x=at[0],
            y=at[1],
            button="left" if kind != "mouseMoved" or held else "none",
            buttons=1 if pressed or held else 0,
            clickCount=0 if kind == "mouseMoved" else 1,
        )

    def wheel(self, at, by):
        self.ask("Input.dispatchMouseEvent", type="mouseWheel", x=at[0], y=at[1], deltaX=0, deltaY=by)

    def key(self, key, down):
        code = KEYS[key]
        name = " " if key == "Space" else key
        self.ask("Input.dispatchKeyEvent", type="rawKeyDown" if down else "keyUp", key=name, code=key, windowsVirtualKeyCode=code, nativeVirtualKeyCode=code)

    def asks(self):
        return self.run(ASKS)

    def add_the_game(self):
        self.run(touch.ADD)

    def add(self, name, file):
        self.run(DROP % (file, json.dumps(name)))

    def files(self):
        return self.run("window.tmdsFiles")

    def load_again(self):
        self.check_the_log()
        self.run("window.tmdsSeen = undefined")
        self.ask("Page.reload")
        self.until(lambda all: all)

    def open_another_tab(self):
        """An empty one behind this one: a browser goes with its last tab, and to open one takes longer than a block needs to be stored."""
        self.check_the_log()
        self.other = json.loads(self.tabs("new?about:blank", "PUT"))["id"]
        self.tabs(f"activate/{self.id}")
        end = time.time() + 10
        while self.run("document.hidden"):
            if time.time() > end:
                raise RuntimeError("the page is still behind the empty tab")
            time.sleep(0.05)
        time.sleep(0.3)

    def close_the_tab(self):
        """At once, as with the cross on it: the page is not asked. Then somebody comes back in the other one."""
        self.tabs(f"close/{self.id}")
        end = time.time() + 10
        while any(t["id"] == self.id for t in json.loads(self.tabs("list"))):
            if time.time() > end:
                raise RuntimeError("the tab does not close")
            time.sleep(0.05)
        self.s.close()
        other = Page(self.profile, self.other)
        self.tabs(f"activate/{self.other}")
        self.__dict__.update(other.__dict__, size=self.size)
        self.begin(self.size)
        self.until(lambda all: all)

    def __init__(self, profile, tab=None):
        super().__init__(profile, tab)
        self.profile = profile

    def back(self, what):
        touch.back(self, what)

    def check_the_log(self):
        """What is somebody's own is in no log: neither the name of their file, nor that of their track or block."""
        said = self.run("window.tmdsSaid") or []
        bad = [t for t in said if "PERSONAL" in t or "My track" in t or "My_track" in t or "My block" in t]
        if bad:
            raise RuntimeError(f"it is in the log: {bad[:3]}")


def with_the_game(p):
    p.until("Add your game", 90)
    p.add_the_game()
    p.until("Your game is ready", 90)
    p.ok()


def go_to(p, view):
    """Another view: on a computer they are beside each other, on a phone in a list whose button has the name of the open one."""
    if not p.all(view):
        now = next(v for v in ("Tracks", "Blocks", "Go to") if p.all(v))
        p.tap(now, 0)
    p.tap(view, 0)


def straight(p):
    """The page *Blocks* with a plain straight."""
    go_to(p, "Blocks")
    p.until(lambda all: "List" in all or "All blocks" in all)
    if not p.all("All blocks"):
        p.tap("List")
    p.tap("All blocks")
    p.tap("Standard Basic Straight", 0)
    p.until("Change this block")


def picture(p):
    """The middle of the picture in which somebody builds or changes a block, as long as its hint is there: that stands 10 points above the lower edge, in the middle."""
    hints = ("Tap a point", "Drag a point", "Tap a field", "Drag over the block to", "Tap a block", "Click on a block")
    p.until(lambda all: any(t.startswith(hints) for t in all))
    hint = next(at for t, at in p.seen() if t.startswith(hints))
    # The button is as high as a finger, and 8 points below the upper edge.
    top = p.all("View")[-1][1] - (30 if p.by_finger else 18)
    return (hint[0], (top + hint[1] + 22) / 2)


def choose_a_point(p, near):
    """One near the middle, wherever the hill has it by now."""
    for up in range(0, 90, 10):
        p.press((near[0], near[1] - up))
        if p.all("This point"):
            return (near[0], near[1] - up)
    raise RuntimeError(f"no point is hit near {near}\n" + "\n".join(t for t, _ in p.seen())[:1200])


def painted(p, yes):
    """There is a hint until somebody has painted something."""
    hint = "Tap a field to paint it" if p.by_finger else "Drag over the block to paint"
    p.until(lambda all: "Grass" in all and any(hint in t for t in all) != yes)


def stored(p):
    """`Stored` alone, or `Stored on this device`: which of them has room."""
    p.until(lambda all: any(t.startswith("Stored") for t in all) and NOT_STORED not in all)


def test_drive(p, keep, name):
    p.tap("Test drive")
    if p.by_finger:
        p.until(lambda all: "Gas" in all and "Library" not in all)
    else:
        p.until("Esc: back to the block")
    p.until("At full speed")
    p.pedal(True)
    # The line goes as soon as somebody is on the way.
    p.until(lambda all: not any("At full speed" in t for t in all))
    time.sleep(1.2)
    p.shot(keep, f"{name}_drives")
    p.pedal(False)


def block(p, keep, name):
    with_the_game(p)
    straight(p)
    p.shot(keep, f"{name}_page")
    p.tap("Change this block")
    p.until("Still as the game has it")
    p.until("View")
    p.without("Stored", "nothing was changed")
    p.fine("nothing was changed")
    p.shot(keep, f"{name}_new")
    middle = picture(p)

    # A hill, and half a metre more.
    p.tap("Hill")
    p.until("All three cars get over it well")
    if (now := p.value("Height")) != "1 m":
        raise RuntimeError(f"a hill is {now} high")
    p.press(p.beside(r"\+", "Height"))
    p.until(lambda _: p.value("Height") == "1.5 m")
    stored(p)
    p.fine("the hill is stored")
    p.shot(keep, f"{name}_hill")

    # Over it, and back.
    test_drive(p, keep, name)
    if p.by_finger:
        p.tap("Back to\nthe block")
        p.until("Hill")
        # The phone's own "back" leads there as well.
        test_drive(p, keep, name)
        p.back("the test drive")
    else:
        p.tap("Back to the block")
        p.until("Hill")
        test_drive(p, keep, name)
        p.key("Escape", True)
        p.key("Escape", False)
    p.until("Hill")
    p.until(lambda _: p.value("Height") == "1.5 m")

    # Grass, and a boost beside it: two steps, which go one after the other.
    p.tap("Ground")
    p.until("Grass")
    painted(p, False)
    x, y = picture(p)
    by = 10 if p.by_finger else 16
    p.tap("Grass")
    p.press((x + by, y + by))
    painted(p, True)
    p.tap("Boost")
    p.press((x - by, y - by))
    time.sleep(0.4)
    p.shot(keep, f"{name}_painted")
    p.tap("Undo")
    time.sleep(0.4)
    painted(p, True)
    p.tap("Undo")
    painted(p, False)
    p.tap("Redo")
    p.tap("Redo")
    painted(p, True)
    stored(p)
    p.fine("the paint is stored")

    # The page is loaded again: this block of the game was changed before, and that one goes on.
    p.load_again()
    p.until(lambda all: any(v in all for v in ("Tracks", "Blocks")), 90)
    p.ok()
    straight(p)
    p.tap("Change this block")
    p.until("You have changed this block before.")
    p.shot(keep, f"{name}_before")
    p.tap('Go on with "My block"')
    p.until(lambda all: not any("You have changed this block before." in t for t in all))
    p.until(lambda _: p.value("Height") == "1.5 m")
    p.tap("Ground")
    painted(p, True)
    p.tap("Shape")
    p.fine("only opened")

    # A point is pulled, and the tab goes before that is stored.
    at = choose_a_point(p, middle)
    was = p.value("This point")
    p.open_another_tab()
    for n in range(6):
        higher(p, at, down=n % 2 == 1)
        now = p.value("This point")
        # It is stored a second after the change. On a busy computer that can be over by now: then once more.
        if p.asks():
            break
    else:
        raise RuntimeError("it was stored already each time: this tries nothing")
    if now == was:
        raise RuntimeError(f"the point is still {now} high")
    p.close_the_tab()
    p.until(lambda all: any(v in all for v in ("Tracks", "Blocks")), 90)
    p.ok()
    p.fine("the tab before has left it, and it is stored now")
    straight(p)
    p.tap("Change this block")
    p.until("You have changed this block before.")
    if (n := sum(t.startswith("Go on with") for t, _ in p.seen())) != 1:
        raise RuntimeError(f"there are {n} blocks, and somebody has made one")
    p.tap('Go on with "My block"')
    p.until("A shape of your own" if not p.by_finger else "Shape")
    choose_a_point(p, at)
    if (then := p.value("This point")) != now:
        raise RuntimeError(f"the point was {now} high when the tab was closed, and is {then}")
    p.shot(keep, f"{name}_found")

    # From its page in the library onto a track.
    if p.by_finger:
        # Out of the point, and out of the editor.
        p.back("a chosen point")
        p.back("the editor")
    else:
        p.tap("< Back")
    p.until("Change this block")
    p.tap("Library")
    show_in_the_library(p, "My block")
    p.until("Use it on a track")
    p.shot(keep, f"{name}_its_page")
    p.tap("Use it on a track")
    p.until('"My block" is here')
    p.until("Take it away")
    p.shot(keep, f"{name}_on_a_track")
    p.fine("nothing is left")
    p.check_the_log()
    return "a block was made, painted, closed, found and used"


def higher(p, at, down=False):
    """The chosen point, by about half a metre: with a finger by a button, with a mouse by pulling at it."""
    if p.by_finger:
        p.tap("Lower" if down else "Higher")
    else:
        by = 1 if down else -1
        p.drag([at, (at[0], at[1] + 6 * by), (at[0], at[1] + 14 * by)])


def show_in_the_library(p, name):
    in_the_library(p, name, "Open")


def in_the_library(p, name, does):
    """Presses this button of a thing in the library."""
    p.until("Your game")
    if p.by_finger:
        touch.reach(p, name, "Your game")
    else:
        for _ in range(20):
            if p.all(name):
                break
            p.wheel((p.size[0] / 2, p.size[1] / 2), 200)
            time.sleep(0.15)
    # Its button is in its row, or on a phone below it.
    def button():
        y = p.all(name)[-1][1] if p.all(name) else 0
        return min((at for at in p.all(does) if at[1] > y - 16), default=None, key=lambda at: at[1])

    if not button():
        touch.reach(p, lambda _: button(), name)
    p.press(button())


def begin_a_track(p):
    if not p.all("Build a track"):
        p.tap("Stadium A1")
    p.tap("Build a track")
    p.until("1 of 126")


def put(p, n, by_key=False):
    """What is in the hand, where the road goes on. The track has so many blocks then. `by_key`: wherever that is in the picture by now."""
    # A second tap right after one is none of its own.
    time.sleep(0.6)
    if p.by_finger:
        p.tap("Put it here")
    elif by_key:
        p.key("Space", True)
        p.key("Space", False)
    else:
        # Beside the list of blocks, 334 points wide.
        p.press((334 + (p.size[0] - 334) / 2, p.size[1] / 2))
    p.until(f"{n} of 126")


def build(p):
    """A start, a straight and a finish."""
    begin_a_track(p)
    put(p, 2)
    p.tap("Show finish blocks")
    put(p, 3)
    p.fine("the track is stored by itself")


def empty_the_hand(p):
    if p.by_finger:
        if p.all("Put back"):
            p.tap("Put back")
    else:
        p.key("Escape", True)
        p.key("Escape", False)
    time.sleep(0.3)


def choose_a_block(p, is_it):
    """Along the road, which goes up the middle of the picture, until this is true of the chosen one."""
    empty_the_hand(p)
    p.tap("View")
    p.tap("Show all of it")
    time.sleep(0.3)
    # The first tap beside a menu only closes it.
    x, y = picture(p)
    p.press((x, y))
    if p.all("Move"):
        empty_the_hand(p)
    # In a large picture the blocks are larger, too.
    step = 14 if p.size[1] < 500 else 20 if p.by_finger else 32
    places = [(x + a * step, y + b * step) for b in range(-6, 7) for a in range(-6, 7)]
    # From the middle outwards: seen as a whole the road goes across the picture.
    for at in sorted(places, key=lambda q: (q[0] - x) ** 2 + (q[1] - y) ** 2)[:90]:
        p.press(at)
        if p.all("Put back"):
            # It was the chosen one once more, and is in the hand now.
            empty_the_hand(p)
            continue
        if p.all("Move") and is_it():
            return at
    raise RuntimeError("no such block is hit\n" + "\n".join(t for t, _ in p.seen())[:1200])


def is_own(p):
    """Whether the chosen one is a hill: only those have this button, as long as there are plain straights beside them."""
    return bool(p.all("Everywhere on this track"))


def out_of_the_editor(p):
    p.tap(next(t for t in ("< Track", "< Back", "<") if p.all(t)))


def over_the_track(p, keep, name):
    """A test drive from the start over the finish."""
    p.tap("Test drive")
    if p.by_finger:
        p.until(lambda all: "Gas" in all and "Library" not in all)
    else:
        p.until("Back to building")
    p.pedal(True)
    p.shot(keep, name)
    until_the_finish(p, name, "Drive again")
    p.pedal(False)
    p.tap("Back to building")
    p.until("Your best time: ")


def until_the_finish(p, name, text):
    """A browser that gets no turn for a second pauses the drive, as for a tab that was hidden, and what is still held does not go on with it."""
    for _ in range(5):
        if any(text in t for t in p.until(lambda all: "Paused" in all or any(text in t for t in all), 60)):
            break
        print(f"{name}: the browser had no turn, a pause", flush=True)
        p.pedal(False)
        p.pedal(True)
        time.sleep(0.5)
    p.until(text)


def hill(p, keep, name):
    with_the_game(p)
    begin_a_track(p)
    for n in (2, 3, 4):
        put(p, n)

    # A straight of the track becomes a hill, there and nowhere else.
    def opens():
        if p.all("Change this block"):
            p.tap("Change this block")
            time.sleep(0.4)
        return bool(p.all("Hill"))

    choose_a_block(p, opens)
    p.until("Still as the game has it")
    p.tap("Hill")
    p.until("All three cars get over it well")
    out_of_the_editor(p)
    p.until("4 of 126")
    p.until("Everywhere on this track")
    p.shot(keep, f"{name}_there")
    # That was one step. The one before it is the last straight.
    p.tap("Undo")
    p.until(lambda all: "Everywhere on this track" not in all)
    p.until("4 of 126")
    p.tap("Undo")
    p.until("3 of 126")
    p.tap("Redo")
    p.until("4 of 126")
    p.without("Everywhere on this track", "it is a plain straight still")
    p.tap("Redo")
    p.until("Everywhere on this track")
    p.fine("the hill and the track are stored")

    # Another one out of the list, at the end of the road, and a finish behind it.
    p.tap("All blocks")
    p.until("Yours" if not p.by_finger else "My block")
    p.without("You have none yet", "there is one")
    p.shot(keep, f"{name}_list")
    p.tap("My block")
    put(p, 5, by_key=True)
    p.tap("Fits here")
    p.tap("Show finish blocks")
    put(p, 6, by_key=True)
    over_the_track(p, keep, f"{name}_drives")
    p.fine("the time is stored")

    # The next day somebody goes on there, and the hills are on the track.
    p.load_again()
    p.until("6 of 126", 90)
    p.ok()
    p.without("has changed since", "nobody has changed it")
    choose_a_block(p, lambda: is_own(p))
    p.shot(keep, f"{name}_the_next_day")

    # In the library it becomes another one. The track asks.
    empty_the_hand(p)
    p.tap("< Tracks" if p.all("< Tracks") else "<")
    p.until(lambda all: not any("of 126" in t for t in all))
    p.tap("Library")
    show_in_the_library(p, "My block")
    p.tap("Change this block")
    p.until("Hill")
    p.tap("Jump")
    p.until(lambda _: p.value("Height") != "1 m")
    stored(p)
    out_of_the_editor(p)
    p.until("Your game")
    p.fine("the jump is stored")
    go_to(p, "Tracks")
    open_my_track(p)
    p.until("My block has changed since. Use the new one here? It is in 2 places.")
    p.shot(keep, f"{name}_asks")
    p.tap("Use it here")
    p.until(lambda all: not any("has changed since" in t for t in all))
    p.tap("Undo")
    p.until("has changed since")
    p.tap("Redo")
    p.until(lambda all: not any("has changed since" in t for t in all))
    p.fine("the track is stored with it")
    over_the_track(p, keep, f"{name}_drives_again")

    # It is deleted, and the track keeps it, also on the next day.
    p.tap("Library")
    in_the_library(p, "My block", "Move to the bin")
    p.until("recycle bin")
    p.ok()
    p.fine("it is in the bin")
    go_to(p, "Tracks")
    p.until("6 of 126")
    p.tap("All blocks")
    p.until("You have none yet.")
    p.load_again()
    p.until("6 of 126", 90)
    p.ok()
    choose_a_block(p, lambda: is_own(p))
    p.without("has changed since", "there is no newer one")
    p.shot(keep, f"{name}_kept")
    p.fine("nothing is left")
    p.check_the_log()
    return "a hill was built with, driven over, changed and deleted, and the track has it"


def open_my_track(p):
    """From the list of the tracks that somebody has built."""
    if not p.says("Your tracks ("):
        p.tap(next(t for t, at in p.seen() if t.startswith("Stadium A1")))
    if not p.all("My track"):
        p.tap("Your tracks (1)")
    p.tap("My track")
    p.until("6 of 126")


def give(p, keep, name):
    """Builds a small track, and makes it into a file: its name and its bytes."""
    with_the_game(p)
    build(p)
    p.tap("More")
    p.tap("Share it")
    p.until("Share this track")
    p.tap("Its name")
    p.shot(keep, f"{name}_share")
    if p.by_finger and not p.all("Save the file"):
        touch.reach(p, lambda all: "Save the file" in all, "Its name")
    p.tap("Save the file")
    p.until("My_track.tmdstrack")
    end = time.time() + 10
    while not (files := p.files()):
        if time.time() > end:
            raise RuntimeError("no file came")
        time.sleep(0.05)
    if len(files) != 1 or files[0][0] != "My_track.tmdstrack":
        raise RuntimeError(f"files: {[f[0] for f in files]}")
    text = base64.b64decode(files[0][1])
    if b"PERSONAL" in text:
        raise RuntimeError("the name of the game's file is in it")
    p.check_the_log()
    return files[0]


def take(p, file, keep, name):
    """A friend opens it, who has never been here."""
    p.until("Add your game", 90)
    if p.by_finger:
        with_the_game(p)
        p.add(*file)
    else:
        # The file first: its page says what is missing, and goes on by itself.
        p.add(*file)
        p.until("Add your game, and you can open it")
        p.add_the_game()
    p.until("Open this track", 90)
    p.until("My track")
    p.until("Not said")
    p.shot(keep, f"{name}_file")
    p.tap("Open this track")
    p.until('"My track" is in your library now, among the tracks you have built.', 60)
    p.fine("the track is stored")
    p.ok()
    p.shot(keep, f"{name}_open")

    p.tap("Drive")
    if p.by_finger:
        p.until(lambda all: "Gas" in all and "Library" not in all)
    else:
        p.until("How to drive")
        p.pedal(True)
        p.pedal(False)
        p.until(lambda all: "How to drive" not in all and "Restart" in all)
    p.pedal(True)
    until_the_finish(p, name, "Stored as Drive 1")
    p.pedal(False)
    p.shot(keep, f"{name}_driven")
    p.fine("the drive is stored")
    # The next day both are there.
    p.load_again()
    p.until(lambda all: "Library" in all, 90)
    p.ok()
    p.tap("Library")
    p.until("Your game")
    if p.by_finger:
        touch.reach(p, "Drive 1", "Your game")
    p.until("Drive 1")
    p.check_the_log()


def share(new, keep, name):
    """`new`: another browser that has never been here."""
    with new() as p:
        file = give(p, keep, name)
    with new() as p:
        take(p, file, keep, name)
    return f"a track went from one browser to another, {len(base64.b64decode(file[1]))} bytes"


class Browser:
    """One with a new profile, for as long as this lasts. If something goes wrong in it, there is a picture of that."""

    def __init__(self, name, program, size, keep, label):
        self.all = (name, program, size, keep, label)

    def __enter__(self):
        name, program, size, *_ = self.all
        self.profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
        command = app.command(name, program, self.profile, "about:blank", False)
        command[1:1] = ["--remote-debugging-port=0", "--remote-allow-origins=*"]
        if size != COMPUTER:
            command.insert(1, f"--force-device-scale-factor={touch.SHARP}")
        self.process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            self.page = Page(self.profile)
            self.page.begin(size)
        except BaseException:
            self.close()
            raise
        return self.page

    def close(self):
        app.stop(self.process, self.profile)
        shutil.rmtree(self.profile, ignore_errors=True)

    def __exit__(self, kind, *_):
        *_, keep, label = self.all
        if kind:
            try:
                self.page.shot(keep, f"{label}_failed")
            except Exception:  # noqa: BLE001
                pass
        self.close()


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("store")
    a.add_argument("--rom", required=True)
    a.add_argument("--only", help="one browser")
    a.add_argument("--size", choices=SIZES, help="one size")
    a.add_argument("--what", choices=("block", "share", "hill"), help="one of the three")
    a.add_argument("--keep", help="a folder for pictures, outside the repository")
    a.add_argument("--port", type=int, default=PORT, help="where the pages come from; a free one if it is taken")
    a = a.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom, port=a.port)
    failed = 0
    for name, program in app.browsers():
        # Firefox has another protocol.
        if name == "Firefox" or a.only and a.only != name:
            continue
        for which, size in SIZES.items():
            if a.size and a.size != which:
                continue
            for what in ("block", "share", "hill"):
                if a.what and a.what != what:
                    continue
                label = f"{name}_{which}_{what}"

                def new():
                    return Browser(name, program, size, a.keep, label)  # noqa: B023

                try:
                    if what == "share":
                        done = share(new, a.keep, label)
                    else:
                        with new() as p:
                            done = {"block": block, "hill": hill}[what](p, a.keep, label)
                    print(f"{name}, {which}, {what}: ok. {done}", flush=True)
                except Exception as e:  # noqa: BLE001
                    failed += 1
                    print(f"{name}, {which}, {what}: FAILED: {e}", flush=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
