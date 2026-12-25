"""Visits for what somebody brings along and takes away, in real Chrome and Edge: the tries of a training, a track of TrackMania Nations Forever, and a track with a
hill that goes *Into the real game*.

    TMDS_ROM=path/to/rom.nds TMDS_RENDER_DIR=out cargo test -p tmds-app write_files_for_browser_visits -- --ignored
    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    python crates/tmds-app/tests/browser/visits.py target/browser-tests --rom path/to/rom.nds --files out

All files are made up by those tests, and the copies for the real game are made there by the desktop app as well: what the browser downloads has to be the same. Of
the copy of the game, which is as large as the game, it is printed how long the page stands still and what becomes of the memory. **It is a copy of your game:** the
folder of `--files` is for yourself, and each download goes as soon as it has been compared. Each visit has a profile of its own, and comes back once: what was stored has to be there then. Whatever a page writes into
its console must not name a file. Without windows, muted, from 127.0.0.1. `--keep` keeps pictures in a folder. Nothing leaves this computer.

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
from crowds import click  # noqa: E402
from touch import ADD, Page  # noqa: E402

# So that this can run beside the other tests.
PORT = 8828

NAMES = {
    # The first page, without a game.
    "start": "Add your game",
    "game is stored": "It is stored in this browser",
    # Something of a track that is open.
    "open track": "Overview",
    "library": "Library",
    "trainings": "Trainings",
    # In a training's row on the page Library.
    "watch": "Watch it",
    "to the bin": "Move to the bin",
    "undo": "Undo",
    # Beside the picture of an open track. Behind it is how many ghosts there are.
    "ghosts": "Ghosts and lines (",
    "keep a try": "Keep this one",
    "lines of a training": "Driven lines",
    # The page of a track of Nations Forever, and its gaps in the builder.
    "open theirs": "Open what fits",
    "first gap": "Show the first gap",
    "fill it": "Put plain road here",
    "stored": "Stored on this device",
    # The page of a track that somebody has given away, and the builder's menu.
    "open a track": "Open this track",
    "build on it": "Build on it",
    "builder": "Test drive",
    "more": "More",
    # Its page, and what is on it.
    "real game": "Into the real game",
    "pick a save": "Pick your save",
    "pick another save": "Pick another one",
    "new game": "Download the new game",
    "new save": "Download the new save",
}


def to_the_library(p):
    click(p, NAMES["library"])
    p.until("stored in this browser")


def to_the_ghosts(p):
    """From an open track."""
    p.until(NAMES["open track"])
    click(p, NAMES["ghosts"], exact=False)


def to_the_training(p):
    """From anywhere to the tries on their track."""
    to_the_library(p)
    p.until(NAMES["trainings"])
    click(p, NAMES["watch"])
    to_the_ghosts(p)


def to_the_real_game(p):
    """From a track of one's own that is open: over the builder."""
    click(p, NAMES["build on it"])
    p.until(NAMES["builder"])
    click(p, NAMES["more"], exact=False)
    click(p, NAMES["real game"])


WAYS = {"library": to_the_library, "ghosts": to_the_ghosts, "training": to_the_training, "real game": to_the_real_game}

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


def come(p):
    p.ask("Page.navigate", url=f"http://127.0.0.1:{app.PORT}/store/index.html")
    # Not what the page before had in it.
    p.until(lambda all: all, seconds=60)


def with_the_game(p):
    come(p)
    p.until(NAMES["start"], seconds=60)
    p.run(ADD)
    p.until(NAMES["game is stored"], seconds=60)
    click(p, "OK")


def nothing_personal(p):
    said = [t for t in p.run("window.tmdsSaid") if "PERSONAL" in t]
    if said:
        raise RuntimeError(f"the console names a file: {said[0]}")


def training(p, files, shot):
    """The tries of a training: opened, seen, one of them kept; and the next time out of the library, into the bin and back."""
    with_the_game(p)
    bring(p, os.path.join(files, "training.ghostpack"), "PERSONAL NAME.ghostpack")
    p.until("This training has 30 tries on the open track.")
    p.until("It is stored on this device.")
    shot("opened")
    click(p, "OK")
    WAYS["ghosts"](p)
    # One in ten did not come out as in the training, says the file.
    p.until("27 of 30", seconds=60)
    click(p, "Made up")
    p.until("27 of 30 tries are shown. 3 tries did not come out as in the training, and are left out.")
    click(p, NAMES["lines of a training"], which=0)
    ghosts = lambda: next(int(re.search(r"\((\d+)\)", t)[1]) for t, _ in p.seen() if t.startswith(NAMES["ghosts"]))
    before = ghosts()
    click(p, NAMES["keep a try"], which=0)
    p.until(lambda _: ghosts() == before + 1)
    shot("card")
    WAYS["library"](p)
    p.until("Training, 30 tries on Stadium A1")
    nothing_personal(p)

    # The next visit. None is open by itself; one click shows it, as it was chosen the last time.
    come(p)
    p.until(NAMES["open track"], seconds=60)
    WAYS["training"](p)
    p.until("27 of 30", seconds=60)
    WAYS["library"](p)
    click(p, NAMES["to the bin"], which=-1)
    p.until("is in the recycle bin")
    click(p, NAMES["undo"])
    WAYS["training"](p)
    p.until("27 of 30", seconds=60)
    shot("again")
    nothing_personal(p)


def nations(p, files, shot):
    """A track of Nations Forever: its page, what fits of it in the builder, one gap filled; and it is there the next time."""
    with_the_game(p)
    bring(p, os.path.join(files, "theirs.Challenge.Gbx"), "PERSONAL NAME.Challenge.Gbx")
    p.until("for TrackMania Nations Forever.")
    texts = p.until(" blocks fit.")
    fit, all_of = map(int, next(re.search(r"(\d+) of (\d+) blocks fit", t) for t in texts if " blocks fit." in t).groups())
    never(p, "the.account")
    shot("page")
    click(p, NAMES["open theirs"])
    missing = all_of - fit
    p.until(f"{missing} gaps:")
    click(p, NAMES["first gap"])
    p.until(f"Gap 1 of {missing}:")
    shot("gap")
    click(p, NAMES["fill it"])
    p.until(f"{missing - 1} gaps:")
    p.until(NAMES["stored"])
    built = next(t for t, _ in p.seen() if re.search(r"\d+ of 126 blocks", t))
    built = re.search(r"\d+ of 126 blocks", built)[0]
    nothing_personal(p)

    # Whoever was building goes on there.
    come(p)
    p.until(built, seconds=60)
    p.until(f"{missing - 1} gaps:")
    shot("again")
    nothing_personal(p)


def pick(p, file, how="pick a save"):
    """Picks a file from the disk. The browser gives us the system's dialog, which would else open now."""
    p.ask("Page.setInterceptFileChooserDialog", enabled=True)
    p.events.clear()
    click(p, NAMES[how])
    end = time.time() + 10
    while not (opened := [e for e in p.events if e["method"] == "Page.fileChooserOpened"]):
        if time.time() > end:
            raise RuntimeError("no dialog opens")
        time.sleep(0.05)
        p.seen()
    p.ask("DOM.setFileInputFiles", files=[file], backendNodeId=opened[0]["params"]["backendNodeId"])
    p.until("It has 1 track of your own, and room for 59 more.")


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
    p.until(NAMES["start"], seconds=60)
    bring(p, os.path.join(files, "hills.tmdstrack"), "PERSONAL NAME.tmdstrack")
    p.until("Add your game, and you can open it: the blocks come from there.")
    never(p, NAMES["real game"])
    bring(p, os.path.join(files, "hill.tmdsblock"), "PERSONAL NAME.tmdsblock")
    p.until("Add your game, and you can use this block on its tracks.")
    click(p, NAMES["real game"])
    time.sleep(0.5)
    never(p, "Here you make a copy")
    shot("no_game")

    p.run(ADD)
    p.until(NAMES["game is stored"], seconds=60)
    click(p, "OK")
    bring(p, os.path.join(files, "hills.tmdstrack"), "PERSONAL NAME.tmdstrack")
    click(p, NAMES["open a track"])
    WAYS["real game"](p)
    p.until("So you get two new files")
    click(p, '"Low one", now in 3 places')
    # Without a save neither button does anything.
    p.until("Pick your save first.")
    for button in ("new game", "new save"):
        click(p, NAMES[button])
    time.sleep(0.5)
    if begun(p):
        raise RuntimeError(f"without a save there is {begun(p)}")
    shot("no_save")
    pick(p, own)
    p.until("It goes into the first free place of your save.")
    shot("ready")

    # The copy of the game, three times: what the first one takes may stay, but the others must not add to it.
    took, sizes = [], [memory(p)]
    p.events.clear()
    for _ in range(3):
        p.run("window.tmdsStill = 0")
        click(p, NAMES["new game"])
        copy = arrives(p, down, name + ".nds")
        time.sleep(0.5)
        took.append(round(p.run("window.tmdsStill")))
        if copy != theirs["nds"]:
            raise RuntimeError(f"the copy of the game has {len(copy)} bytes, and is not the desktop's")
        sizes.append(memory(p))
    p.until("One of the two files is on its way. The other one is still missing.")
    words = f"{len(copy) >> 20} MB, the page stands still for {took} ms; the program has {[a for a, _ in sizes]} MB, the browser {[b for _, b in sizes]} MB"
    if sizes[-1][0] > sizes[1][0]:
        raise RuntimeError(f"each copy takes more memory: {words}")

    # The save is gone from the disk before it is wanted: nothing comes, and the page says why.
    away = own + ".away"
    os.rename(own, away)
    click(p, NAMES["new save"])
    p.until("There is no copy. Your browser can't read the file any more.")
    p.until("Your own files were not changed.")
    shot("save_gone")
    if begun(p):
        raise RuntimeError("a copy of a save that is gone")
    os.rename(away, own)
    pick(p, own, "pick another save")
    click(p, NAMES["new save"])
    save = arrives(p, down, name + ".sav")
    p.until("Your browser is downloading both copies")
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
    p.until(NAMES["builder"], seconds=60)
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
        for what, visit in VISITS.items():
            if a.visit and a.visit != what:
                continue
            profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
            command = app.command(name, program, profile, "about:blank", False)
            command = [c for c in command if not c.startswith("--window-size")]
            command[1:1] = ["--remote-debugging-port=0", "--remote-allow-origins=*", "--window-size=1600,1000"]
            process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            page, start = None, time.time()
            try:
                page = Page(profile)
                page.process, page.folder = process.pid, profile
                page.ask("Page.enable")
                page.ask("Page.addScriptToEvaluateOnNewDocument", source=LISTEN)
                page.ask("Emulation.setCPUThrottlingRate", rate=a.slow)
                said = visit(page, a.files, lambda n: page.shot(a.keep, f"{name}_{what}_{n}".replace(" ", "_")))
                print(f"{name}, {what}: ok, {time.time() - start:.0f} s", f"\n  {said}" if said else "", flush=True)
            except Exception as e:  # noqa: BLE001
                failed += 1
                print(f"{name}, {what}: FAILED: {e}", flush=True)
                if page:
                    try:
                        page.shot(a.keep, f"{name}_{what}_failed".replace(" ", "_"))
                    except Exception:  # noqa: BLE001
                        pass
            finally:
                app.stop(process, profile)
                shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
