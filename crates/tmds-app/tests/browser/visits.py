"""Visits for what somebody brings along, in real Chrome and Edge: the tries of a training, and a track of TrackMania Nations Forever.

    TMDS_ROM=path/to/rom.nds TMDS_RENDER_DIR=out cargo test -p tmds-app write_files_for_browser_visits -- --ignored
    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    python crates/tmds-app/tests/browser/visits.py target/browser-tests --rom path/to/rom.nds --files out

Both files are made up by that test. Each visit has a profile of its own, and comes back once: what was stored has to be there then. Whatever a page writes into
its console must not name a file. Without windows, muted, from 127.0.0.1. `--keep` keeps pictures in a folder. Nothing leaves this computer.

**What is called how, and which way leads there, is only in `NAMES` and `WAYS`:** when the app is arranged in another way, nothing else has to change here.
"""

import argparse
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


WAYS = {"library": to_the_library, "ghosts": to_the_ghosts, "training": to_the_training}

# What the page writes into its console, from its first line on.
LISTEN = """window.tmdsSaid = [];
for (const kind of ['info', 'log', 'warn', 'error', 'debug']) {
  const before = console[kind].bind(console);
  console[kind] = (...a) => { window.tmdsSaid.push(a.join(' ')); before(...a); };
}"""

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


VISITS = {"training": training, "nations": nations}


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("store")
    a.add_argument("--rom", required=True)
    a.add_argument("--files", required=True, help="the folder that the test has written into")
    a.add_argument("--only", help="one browser")
    a.add_argument("--visit", choices=VISITS, help="only this one")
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
                page.ask("Page.enable")
                page.ask("Page.addScriptToEvaluateOnNewDocument", source=LISTEN)
                visit(page, a.files, lambda n: page.shot(a.keep, f"{name}_{what}_{n}"))
                print(f"{name}, {what}: ok, {time.time() - start:.0f} s", flush=True)
            except Exception as e:  # noqa: BLE001
                failed += 1
                print(f"{name}, {what}: FAILED: {e}", flush=True)
                if page:
                    try:
                        page.shot(a.keep, f"{name}_{what}_failed")
                    except Exception:  # noqa: BLE001
                        pass
            finally:
                app.stop(process, profile)
                shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
