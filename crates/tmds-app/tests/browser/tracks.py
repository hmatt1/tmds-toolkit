"""Somebody builds their first track in the real browsers of this computer, drives it, and finds it again.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    python tests/browser/tracks.py ../../target/browser-tests --rom path/to/rom.nds

Without windows, muted, with throwaway profiles, from 127.0.0.1 (`run.py`; the way is `builds`, `found` and `unticked` in `walk.js`). The page goes right
after a change, before that is stored: the next page has to have it, and so has the browser when it is started again, twice, and always as one track. With
the box unticked three visits leave nothing behind. A test drive and a try from the middle are stored nowhere, a race on the same track is, and a storage
that gives no answer holds up a change and loses nothing. Then the same with fingers, as a phone upright and on its side (`touch.py`), with both thumbs' fields.
It also measures the longest frame when a block is picked for the first time, whose model has to be loaded. `--keep` keeps pictures of the phone in a
folder. Nothing leaves this computer.
"""

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import run as app  # noqa: E402
import touch  # noqa: E402

# So that this can run beside the other tests.
PORT = 8851


def with_fingers(p, size, keep, name):
    """From the first page to a track that was driven, with nothing but taps."""
    p.ask("Page.enable")
    p.turn(*size)
    p.ask("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    p.ask("Page.navigate", url=f"http://127.0.0.1:{app.PORT}/store/index.html")
    p.until("Add your game")
    p.run(touch.ADD)
    p.until("It is stored in this browser")
    p.tap("OK")
    if not any(t == "Build a track" for t, _ in p.seen()):
        p.tap("List")
    p.tap("Build a track")
    for n in (2, 3):
        time.sleep(0.6)
        p.tap("Put it here")
        p.until(f"{n} of 126")
    p.tap("Show finish blocks")
    p.shot(keep, f"{name}_building")
    time.sleep(0.6)
    p.tap("Put it here")
    p.until("4 of 126")
    p.tap("Test drive")
    # While the car is got ready the rest of the window is still there.
    texts = p.until(lambda all: "Gas" in all and "Getting the car ready." not in all)
    if any("keyboard" in t or "accelerate" in t for t in texts) or "Library" in texts:
        raise RuntimeError(f"it is not alone: {texts}")
    p.down(1, p.place("Gas"))
    # A browser that gets no turn for a second pauses the drive, as for a tab that was hidden, and a finger that is still there does not go on with it.
    for _ in range(5):
        if "Drive again" in "\n".join(p.until(lambda all: "Paused" in all or any("Drive again" in t for t in all))):
            break
        print(f"{name}: the browser had no turn, a pause", flush=True)
        p.up(1)
        p.down(1, p.place("Gas"))
        time.sleep(0.5)
    texts = p.until("Drive again")
    if any("Stored as" in t or "Against" in t or t == "Watch it" for t in texts):
        raise RuntimeError(f"a test drive is no hunt: {texts}")
    p.up(1)
    p.shot(keep, f"{name}_finish")
    p.tap("Back to building")
    p.until("Your best time: ")
    # In the middle of a drive the way back is there as well.
    p.tap("Test drive")
    p.until("Gas")
    p.down(1, p.place("Gas"))
    time.sleep(3.5)
    p.shot(keep, f"{name}_driving")
    p.tap("Back to\nbuilding")
    p.until("Fits here")
    p.up(1)
    p.until("4 of 126")
    return "built and driven with fingers"


def phones(name, program, keep):
    failed = 0
    for which, size in touch.SIZES.items():
        profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
        command = app.command(name, program, profile, "about:blank", False)
        command[1:1] = ["--remote-debugging-port=0", f"--force-device-scale-factor={touch.SHARP}", "--remote-allow-origins=*"]
        process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        page = None
        try:
            page = touch.Page(profile)
            print(f"{name}, {which}: ok.", with_fingers(page, size, keep, f"{name}_{which}_tracks"), flush=True)
        except Exception as e:  # noqa: BLE001
            failed += 1
            print(f"{name}, {which}: FAILED: {e}", flush=True)
            if page:
                try:
                    page.shot(keep, f"{name}_{which}_tracks_failed")
                except Exception:  # noqa: BLE001
                    pass
        finally:
            app.stop(process, profile)
            shutil.rmtree(profile, ignore_errors=True)
    return failed


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("store")
    p.add_argument("--rom", required=True)
    p.add_argument("--only", help="one browser")
    p.add_argument("--keep", help="a folder for pictures, outside the repository")
    p.add_argument("--port", type=int, default=PORT, help="where the pages come from; a free one if it is taken")
    a = p.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom, port=a.port)
    failed = 0
    for name, program in app.browsers():
        if a.only and a.only != name:
            continue
        shown = True
        for runs in (("builds", "found", "found"), ("unticked",)):
            profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
            try:
                for run in runs:
                    got = app.visit(name, program, profile, f"/walk/?run={run}", seconds=200)
                    if got and "home" in got:
                        shown = False
                        print(f"{name} cannot show the app here, so nobody has built anything")
                        break
                    bad = not got or got["failed"] or got["personal"]
                    print(f"{name}, {run}:", "NO ANSWER" if not got else got["steps"], flush=True)
                    if bad:
                        failed += 1
                        print("  FAILED", json.dumps(got, indent=1, ensure_ascii=False))
                        break
            finally:
                shutil.rmtree(profile, ignore_errors=True)
            if not shown:
                break
        if shown:
            failed += phones(name, program, a.keep)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
