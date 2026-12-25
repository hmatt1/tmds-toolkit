"""Visits for what somebody brings along and takes away, in real Chrome and Edge: the tries of a training, a track of TrackMania Nations Forever, and a track with a
hill that goes *Into the real game*.

    TMDS_ROM=path/to/rom.nds TMDS_RENDER_DIR=out cargo test -p tmds-app write_files_for_browser_visits -- --ignored
    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    python crates/tmds-app/tests/browser/visits.py target/browser-tests --rom path/to/rom.nds --files out

All files are made up by those tests, and the copies for the real game are made there by the desktop app as well: what the browser downloads has to be the same. Of
the copy of the game, which is as large as the game, it is printed how long the page stands still and what becomes of the memory. **It is a copy of your game:** the
folder of `--files` is for yourself, and each download goes as soon as it has been compared.

Each visit has a profile of its own, and comes back once: what was stored has to be there then. Whatever a page writes into its console must not name a file. It is
made at a computer, with a mouse, and with a phone upright, a small one, and one on its side, with a finger: who does not see a button scrolls until it is there.
Without windows, muted, from 127.0.0.1. `--keep` keeps pictures in a folder. Nothing leaves this computer.

**What is called how, and which way leads there, is only in `NAMES` and `WAYS`:** when the app is arranged in another way, nothing else has to change here.
"""

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import run as app  # noqa: E402
import touch  # noqa: E402
from touch import ADD, Page  # noqa: E402

# So that this can run beside the other tests.
PORT = 8828

NAMES = {
    # The first page, without a game.
    "start": "Add your game",
    "game is stored": "It is stored in this browser",
    # The places.
    "library": "Library",
    # On Home: what somebody was at the last time.
    "go on": "Go on with",
    "go on building": "Go on building",
    # Of a track that is open. On a phone the panel beside the picture has to be opened first.
    "open track": "Overview",
    "panel": "Details",
    # Behind it is how many ghosts there are.
    "ghosts": "Ghosts and lines (",
    # The message about a training that was opened, and its row in the library.
    "watch them": "Watch them",
    "trainings": "Trainings",
    "watch": "Watch",
    "to the bin": "Move to the bin",
    "undo": "Undo",
    # Its card.
    "keep a try": "Keep this one",
    "lines of a training": "Driven lines",
    # The page of a track of Nations Forever, and its gaps in the builder.
    "open theirs": "Open what fits",
    "first gap": "Show the first gap",
    "fill it": "Put plain road here",
    "stored": "Stored on this device",
    # The page of a track that somebody has given away, that track, and the builder's menu.
    "open a track": "Open this track",
    "build on it": "Build on it",
    "builder": "Test drive",
    "more": "More",
    "in the menu": "Share it",
    # Its page, and what is on it.
    "real game": "Into the real game",
    "pick a save": "Pick your save",
    "pick another save": "Pick another one",
    "new game": "Download the new game",
    "new save": "Download the new save",
}

SIZES = {"computer": (1600, 1000), "upright": (390, 844), "small": (360, 640), "lying": (844, 390)}


class Visitor(Page):
    """Somebody at a computer or with a phone."""

    def __init__(self, profile, size):
        super().__init__(profile)
        self.size, self.is_phone = size, min(size) < 560
        self.ask("Page.enable")
        if self.is_phone:
            self.turn(*size)
            self.ask("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)

    def press_at(self, at):
        if self.is_phone:
            return self.touch_at(at)
        for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
            self.ask("Input.dispatchMouseEvent", type=kind, x=at[0], y=at[1], button="none" if kind == "mouseMoved" else "left", clickCount=1)
            time.sleep(0.05)
        time.sleep(0.2)

    def scroll(self, down=True):
        """What is under the thumb: the page, a menu, or the panel, which is below the picture or at its right."""
        w, h = self.size
        x, way = w * 0.72, (-1 if down else 1) * min(150, h * 0.3)
        # A menu may end not far below the middle; on a small phone the panel begins there.
        y = h * (0.58 if h > 700 else 0.72) - (0 if down else abs(way))
        if not self.is_phone:
            self.ask("Input.dispatchMouseEvent", type="mouseWheel", x=w - 150, y=h * 0.6, deltaX=0, deltaY=-2 * way)
        else:
            self.down(4, (x, y))
            for i in range(6):
                self.move(4, (x, y + way * (i + 1) / 6))
                time.sleep(0.02)
            time.sleep(0.15)
            self.up(4)
        time.sleep(0.25)

    def find(self, what, seconds=60):
        """Waits until this is there, and looks further down for it, and up again. `what` as for `until`."""
        is_there = what if callable(what) else lambda all_of: any(what in t for t in all_of)
        end, turn = time.time() + seconds, 0
        # Most things come by themselves.
        while time.time() < end:
            for _ in range(20):
                texts = [t for t, _ in self.seen()]
                if is_there(texts):
                    return texts
                time.sleep(0.05)
            for _ in range(4):
                self.scroll(down=turn % 40 < 20)
                turn += 1
                if is_there([t for t, _ in self.seen()]):
                    # It may still be moving.
                    time.sleep(0.3)
                    break
        raise RuntimeError(f"never seen: {what}\n" + "\n".join(t for t, _ in self.seen())[:1500])

    def press(self, text, exact=True, which=-1):
        """The last one that is called so, or that begins so."""
        fits = (lambda t: t == text or t.startswith(text + "\n")) if exact else (lambda t: t.startswith(text))
        self.find(lambda all_of: any(fits(t) for t in all_of))
        time.sleep(0.2)
        there = [at for t, at in self.seen() if fits(t)]
        self.press_at(there[min(which, len(there) - 1)])

    def tap(self, text):
        """For the ways of `touch.py`."""
        self.press(text)


def to_the_library(p):
    touch.go(p, NAMES["library"])
    p.until("stored in this browser")


def open_the_panel(p):
    """Beside the picture of an open track. A computer has it there; on a phone it stays as somebody has left it."""
    p.until(NAMES["open track"])
    time.sleep(0.5)
    if not any(t.startswith(NAMES["ghosts"]) for t, _ in p.seen()):
        p.press(NAMES["panel"])


def to_the_ghosts(p):
    """From an open track."""
    open_the_panel(p)
    p.press(NAMES["ghosts"], exact=False)


def to_the_training(p):
    """From anywhere to the tries on their track."""
    to_the_library(p)
    p.find(NAMES["trainings"])
    p.press(NAMES["watch"])
    to_the_ghosts(p)


def to_the_real_game(p):
    """From a track of one's own that is open: over the builder."""
    open_the_panel(p)
    p.press(NAMES["build on it"])
    p.until(NAMES["builder"])
    p.press(NAMES["more"], exact=False)
    if p.is_phone:
        # It is further down in the menu than a phone is high.
        p.until(NAMES["in the menu"])
        touch.reach(p, NAMES["real game"], NAMES["in the menu"])
        time.sleep(0.3)
    p.press(NAMES["real game"])


def to_what_was_built(p):
    """The next time, from Home."""
    p.press(NAMES["go on building"])
    p.until(NAMES["builder"])


WAYS = {"library": to_the_library, "ghosts": to_the_ghosts, "training": to_the_training, "real game": to_the_real_game, "built": to_what_was_built}

# What the page writes into its console, from its first line on.
LISTEN = """window.tmdsSaid = [];
for (const kind of ['info', 'log', 'warn', 'error', 'debug']) {
  const before = console[kind].bind(console);
  console[kind] = (...a) => { window.tmdsSaid.push(a.join(' ')); before(...a); };
}
// The program's own memory, and the longest time between two pictures.
for (const way of ['instantiate', 'instantiateStreaming']) {
  const before = WebAssembly[way].bind(WebAssembly);
  WebAssembly[way] = async (...a) => {
    const made = await before(...a);
    window.tmdsMemory = (made.instance ?? made).exports.memory;
    return made;
  };
}
let last = performance.now();
window.tmdsStill = 0;
const picture = () => {
  const now = performance.now();
  window.tmdsStill = Math.max(window.tmdsStill, now - last);
  last = now;
  requestAnimationFrame(picture);
};
requestAnimationFrame(picture);"""

DROP = """(async () => {
  const file = await (await fetch('/ghost')).blob();
  const data = new DataTransfer();
  data.items.add(new File([file], '%s'));
  for (const type of ['dragenter', 'dragover', 'drop'])
    document.getElementById('tmds_canvas').dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
})()"""


def never(p, text):
    if any(text in t for t, _ in p.seen()):
        raise RuntimeError(f"there is: {text}")


def bring(p, file, name):
    """Drops a file onto the page, under a name that must not turn up in the console."""
    with open(file, "rb") as f:
        app.ghosts.append(f.read())
    p.run(DROP % name)


def read_the_message(p):
    """It comes a moment after the track, and moves what is below it: whoever presses something just then misses it."""
    p.until("is in your library now")
    p.press("OK")


def until_it_is_stored(p):
    """Until the page could be left without a question. A phone says only if something is not stored."""
    asks = "(() => { const e = new Event('beforeunload', { cancelable: true }); window.dispatchEvent(e); return e.defaultPrevented; })()"
    end = time.time() + 20
    while p.run(asks):
        if time.time() > end:
            raise RuntimeError("it is not stored")
        time.sleep(0.1)
    if not p.is_phone:
        p.until(NAMES["stored"])


def come(p):
    p.ask("Page.navigate", url=f"http://127.0.0.1:{app.PORT}/store/index.html")
    # Not what the page before had in it.
    p.until(lambda all: all, seconds=60)


def with_the_game(p):
    come(p)
    p.find(NAMES["start"], seconds=60)
    p.run(ADD)
    p.find(NAMES["game is stored"], seconds=60)
    p.press("OK")


def nothing_personal(p):
    said = [t for t in p.run("window.tmdsSaid") if "PERSONAL" in t]
    if said:
        raise RuntimeError(f"the console names a file: {said[0]}")


def training(p, files, shot):
    """The tries of a training: opened, seen, one of them kept; and the next time out of the library, into the bin and back."""
    with_the_game(p)
    bring(p, os.path.join(files, "training.ghostpack"), "PERSONAL NAME.ghostpack")
    p.find("This training has 30 tries on Stadium A1.")
    p.find("It is stored on this device.")
    shot("opened")
    p.press(NAMES["watch them"])
    WAYS["ghosts"](p)
    # One in ten did not come out as in the training, says the file.
    p.find("27 of 30", seconds=60)
    p.press("Made up")
    p.find("27 of 30 tries are shown. 3 tries did not come out as in the training, and are left out.")
    p.press(NAMES["lines of a training"], which=0)
    # The name of its page stays in sight, whatever is scrolled below it.
    ghosts = lambda: next(int(re.search(r"\((\d+)\)", t)[1]) for t, _ in p.seen() if t.startswith(NAMES["ghosts"]))
    before = ghosts()
    # Not the first one: that can be half under the edge.
    p.press(NAMES["keep a try"], which=1)
    p.find(lambda _: ghosts() == before + 1)
    shot("card")
    WAYS["library"](p)
    p.find("Training, 30 tries on Stadium A1")
    nothing_personal(p)

    # The next visit. None is open by itself; one click shows it, as it was chosen the last time.
    come(p)
    p.until(lambda all_of: any(t in (NAMES["go on"], NAMES["go on building"]) for t in all_of), seconds=60)
    WAYS["training"](p)
    p.find("27 of 30", seconds=60)
    WAYS["library"](p)
    p.press(NAMES["to the bin"], which=-1)
    p.find("is in the recycle bin")
    p.press(NAMES["undo"])
    WAYS["training"](p)
    p.find("27 of 30", seconds=60)
    shot("again")
    nothing_personal(p)


def nations(p, files, shot):
    """A track of Nations Forever: its page, what fits of it in the builder, one gap filled; and it is there the next time."""
    with_the_game(p)
    bring(p, os.path.join(files, "theirs.Challenge.Gbx"), "PERSONAL NAME.Challenge.Gbx")
    p.find("for TrackMania Nations Forever.")
    texts = p.find(" blocks fit.")
    fit, all_of = map(int, next(re.search(r"(\d+) of (\d+) blocks fit", t) for t in texts if " blocks fit." in t).groups())
    never(p, "the.account")
    shot("page")
    p.press(NAMES["open theirs"])
    read_the_message(p)
    missing = all_of - fit
    p.find(f"{missing} gaps:")
    p.press(NAMES["first gap"])
    p.find(f"Gap 1 of {missing}:")
    shot("gap")
    p.press(NAMES["fill it"])
    p.find(f"{missing - 1} gaps:")
    until_it_is_stored(p)
    built = next(m[0] for t, _ in p.seen() if (m := re.search(r"\d+ of 126", t)))
    nothing_personal(p)

    # Whoever was building goes on there, from Home.
    come(p)
    WAYS["built"](p)
    p.find(built, seconds=60)
    p.find(f"{missing - 1} gaps:")
    shot("again")
    nothing_personal(p)


def pick(p, file, how="pick a save"):
    """Picks a file from the disk. The browser gives us the system's dialog, which would else open now."""
    p.ask("Page.setInterceptFileChooserDialog", enabled=True)
    p.events.clear()
    p.press(NAMES[how])
    end = time.time() + 10
    while not (opened := [e for e in p.events if e["method"] == "Page.fileChooserOpened"]):
        if time.time() > end:
            raise RuntimeError("no dialog opens")
        time.sleep(0.05)
        p.seen()
    p.ask("DOM.setFileInputFiles", files=[file], backendNodeId=opened[0]["params"]["backendNodeId"])
    p.find("It has 1 track of your own, and room for 59 more.")


def begun(p):
    """The downloads since somebody has last looked, by what the browser says of them."""
    p.seen()
    return [e["params"] for e in p.events if e["method"] == "Browser.downloadWillBegin"]


def arrives(p, folder, name):
    """The only download that has begun, once it is whole."""
    end = time.time() + 60
    while time.time() < end:
        states = [e["params"] for e in p.events if e["method"] == "Browser.downloadProgress"]
        if any(s["state"] == "completed" for s in states):
            break
        if any(s["state"] == "canceled" for s in states):
            raise RuntimeError(f"the browser has stopped the download of {name}")
        begun(p)
        time.sleep(0.05)
    all_of = begun(p)
    if [d["suggestedFilename"] for d in all_of] != [name]:
        raise RuntimeError(f"not {name} has come, but {all_of}")
    file = os.path.join(folder, all_of[0]["guid"])
    with open(file, "rb") as f:
        whole = f.read()
    os.remove(file)
    p.events.clear()
    return whole


def of_the_browser(p):
    """What all of this browser's processes have for themselves, in MB. None where nobody tells."""
    if sys.platform != "win32":
        return None
    find = """$all = Get-CimInstance Win32_Process; $own = @(%d); do { $n = $own.Count; $own = @($all | Where-Object { $own -contains $_.ProcessId -or $own -contains $_.ParentProcessId } | ForEach-Object ProcessId) } while ($own.Count -ne $n)
      ($all | Where-Object { $own -contains $_.ProcessId } | Measure-Object PrivatePageCount -Sum).Sum / 1MB"""
    out = subprocess.run(["powershell", "-NoProfile", "-Command", find % p.process], capture_output=True, text=True).stdout
    return round(float(out.strip().replace(",", ".")))


def memory(p):
    """The program's own, and all of the browser's, in MB, after the browser has tidied up."""
    p.ask("HeapProfiler.collectGarbage")
    time.sleep(1.5)
    return p.run("Math.round(window.tmdsMemory.buffer.byteLength / 1048576)"), of_the_browser(p)


def facts(file):
    with open(file, "rb") as f:
        return hashlib.sha1(f.read()).hexdigest(), os.stat(file).st_mtime_ns


def to_the_game(p, files, shot):
    """A track with a hill goes into copies of a save and of the game. Without a save, with one that is gone, and without the game nothing comes, and it is said why."""
    theirs = {}
    for ending in ("nds", "sav"):
        with open(os.path.join(files, f"as-on-the-desktop.{ending}"), "rb") as f:
            theirs[ending] = f.read()
    down, own = os.path.join(p.folder, "downloads"), os.path.join(p.folder, "PERSONAL NAME.sav")
    os.makedirs(down)
    shutil.copy(os.path.join(files, "made-up.sav"), own)
    # An hour ago, or the page wonders whether the game is still running.
    os.utime(own, (time.time() - 3600,) * 2)
    before = facts(own)
    p.ask("Browser.setDownloadBehavior", behavior="allowAndName", downloadPath=down, eventsEnabled=True)
    name = "trackmania-ds with my track"

    # Without the game there is no way there: neither from a track nor from a block.
    come(p)
    p.find(NAMES["start"], seconds=60)
    bring(p, os.path.join(files, "hills.tmdstrack"), "PERSONAL NAME.tmdstrack")
    p.find("Add your game, and you can open it: the blocks come from there.")
    never(p, NAMES["real game"])
    bring(p, os.path.join(files, "hill.tmdsblock"), "PERSONAL NAME.tmdsblock")
    p.find("Add your game, and you can use this block on its tracks.")
    p.press(NAMES["real game"])
    time.sleep(0.5)
    never(p, "Here you make a copy")
    shot("no_game")

    p.run(ADD)
    p.find(NAMES["game is stored"], seconds=60)
    p.press("OK")
    bring(p, os.path.join(files, "hills.tmdstrack"), "PERSONAL NAME.tmdstrack")
    p.press(NAMES["open a track"])
    read_the_message(p)
    WAYS["real game"](p)
    p.find("So you get two new files")
    p.press('"Low one", now in 3 places')
    # Without a save neither button does anything.
    p.find("Pick your save first.")
    for button in ("new game", "new save"):
        p.press(NAMES[button])
    time.sleep(0.5)
    if begun(p):
        raise RuntimeError(f"without a save there is {begun(p)}")
    shot("no_save")
    pick(p, own)
    p.find("It goes into the first free place of your save.")
    shot("ready")

    # The copy of the game, three times: what the first one takes may stay, but the others must not add to it.
    took, sizes = [], [memory(p)]
    p.events.clear()
    for _ in range(3):
        p.run("window.tmdsStill = 0")
        p.press(NAMES["new game"])
        copy = arrives(p, down, name + ".nds")
        time.sleep(0.5)
        took.append(round(p.run("window.tmdsStill")))
        if copy != theirs["nds"]:
            raise RuntimeError(f"the copy of the game has {len(copy)} bytes, and is not the desktop's")
        sizes.append(memory(p))
    p.find("One of the two files is on its way. The other one is still missing.")
    words = f"{len(copy) >> 20} MB, the page stands still for {took} ms; the program has {[a for a, _ in sizes]} MB, the browser {[b for _, b in sizes]} MB"
    if sizes[-1][0] > sizes[1][0]:
        raise RuntimeError(f"each copy takes more memory: {words}")

    # The save is gone from the disk before it is wanted: nothing comes, and the page says why.
    away = own + ".away"
    os.rename(own, away)
    p.press(NAMES["new save"])
    p.find("There is no copy. Your browser can't read the file any more.")
    p.find("Your own files were not changed.")
    shot("save_gone")
    if begun(p):
        raise RuntimeError("a copy of a save that is gone")
    os.rename(away, own)
    pick(p, own, "pick another save")
    p.press(NAMES["new save"])
    save = arrives(p, down, name + ".sav")
    p.find("Your browser is downloading both copies")
    shot("both")
    # The day in it is the browser's, by the person's own clock. So that and its check values may differ, and nothing else.
    other = [i for i, (a, b) in enumerate(zip(save, theirs["sav"])) if a != b]
    if len(save) != len(theirs["sav"]) or len(other) > 32:
        raise RuntimeError(f"the copy of the save has {len(save)} bytes, and {len(other)} are not the desktop's")
    if facts(own) != before:
        raise RuntimeError("somebody has touched the person's own save")
    with open(own, "rb") as f:
        if f.read() == save:
            raise RuntimeError("the copy has nothing new in it")
    nothing_personal(p)
    # The game in the library is what it was: it opens the next time, and is checked there.
    come(p)
    WAYS["built"](p)
    nothing_personal(p)
    return f"{words}. {len(other)} bytes of the save are of another day"


VISITS = {"training": training, "nations": nations, "real game": to_the_game}


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("store")
    a.add_argument("--rom", required=True)
    a.add_argument("--files", required=True, help="the folder that the test has written into")
    a.add_argument("--only", help="one browser")
    a.add_argument("--visit", choices=VISITS, help="only this one")
    a.add_argument("--size", choices=SIZES, help="only this one")
    a.add_argument("--slow", type=float, default=1, help="the browser slows its processor down so many times")
    a.add_argument("--keep", help="a folder for pictures, outside the repository")
    a.add_argument("--port", type=int, default=PORT, help="where the pages come from; a free one if it is taken")
    a = a.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom, port=a.port)
    failed = 0
    for name, program in app.browsers():
        # Firefox offers no graphics card without a window.
        if name == "Firefox" or a.only and a.only != name:
            continue
        for (which, size), (what, visit) in ((s, v) for s in SIZES.items() for v in VISITS.items()):
            if a.visit and a.visit != what or a.size and a.size != which:
                continue
            profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
            command = app.command(name, program, profile, "about:blank", False)
            command = [c for c in command if not c.startswith("--window-size")]
            command[1:1] = ["--remote-debugging-port=0", "--remote-allow-origins=*", "--window-size=%d,%d" % SIZES["computer"]]
            if min(size) < 560:
                command[1:1] = [f"--force-device-scale-factor={touch.SHARP}"]
            process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            page, start = None, time.time()
            shot = lambda n: page.shot(a.keep, f"{name}_{which}_{what}_{n}".replace(" ", "_"))
            try:
                page = Visitor(profile, size)
                page.process, page.folder = process.pid, profile
                page.ask("Page.addScriptToEvaluateOnNewDocument", source=LISTEN)
                page.ask("Emulation.setCPUThrottlingRate", rate=a.slow)
                said = visit(page, a.files, shot)
                print(f"{name}, {which}, {what}: ok, {time.time() - start:.0f} s", f"\n  {said}" if said else "", flush=True)
            except Exception as e:  # noqa: BLE001
                failed += 1
                print(f"{name}, {which}, {what}: FAILED: {e}", flush=True)
                if page:
                    try:
                        shot("failed")
                    except Exception:  # noqa: BLE001
                        pass
            finally:
                app.stop(process, profile)
                shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
