"""Measures how many tries of a training a browser can show (`docs/studio/crowds.md` 4), in real Chrome and Edge.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    python crates/tmds-app/tests/browser/crowds.py target/browser-tests --rom path/to/rom.nds --pack path/to/some.ghostpack

The pack has to be of a track of the game. For each number of tries that the card offers it prints how long it takes until they are all there, and what a picture costs
while the race plays: the time of our own code in it, and how far the pictures are apart. `--slow 4` has the browser slow its processor down so many times; that holds only for
the page, so the workers that drive the tries (`src/host/team.rs`) wait after each answer for as long as they would have needed more. `--cores 4`: the browser says that the
computer has so many. `--workers` makes them fail: `refused`, `broken` (a script that doesn't run) and `dead` (each ends after three answers, without a word). Then all tries have to come
nevertheless, and this ends with an error if they don't. `--drive`: somebody drives while they come in. Then no worker may be left, and all tries have to come afterwards; best
with `--slow 4 --cores 4`, or they are there before.
Without windows, muted, with throwaway profiles, from 127.0.0.1. Nothing leaves this computer.
"""

import argparse
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import run as app  # noqa: E402
from touch import ADD, Page  # noqa: E402

PORT = 8826

# Before the page's own code: what each picture has cost, and, from `tmdsBegin` on, in which one how many tries were there ("n of m" in the row).
WATCH = """(() => {
  const ask = window.requestAnimationFrame.bind(window);
  window.tmdsFrames = [];
  window.requestAnimationFrame = (f) => ask((t) => {
    const start = performance.now();
    f(t);
    window.tmdsFrames.push([start, performance.now() - start]);
    if (!window.tmdsBegun || !window.tmdsSeen) return;
    for (const [text] of JSON.parse(window.tmdsSeen())) {
      const n = /^([0-9,]+) of ([0-9,]+)$/.exec(text)?.slice(1).map((n) => +n.replaceAll(',', ''));
      if (n && n[1] > 50 && n[0] !== window.tmdsCame.at(-1)?.[1]) window.tmdsCame.push([performance.now(), n[0]]);
    }
  });
  window.tmdsBegin = () => { window.tmdsCame = []; window.tmdsBegun = performance.now(); };
})()"""

# Before the page's own code as well: other workers than those that it asks for.
WORKERS = """(() => {
  const [how, slow] = ['%s', %f], Own = window.Worker;
  window.tmdsWorkers = window.tmdsLive = 0;
  const first = `
    { const [how, slow] = ['${how}', ${slow}], say = self.postMessage.bind(self), came = [];
      let last = 0, answers = 0;
      if (how === 'broken') throw new Error('for the test');
      addEventListener('message', (e) => { if (e.data[0] !== 'open') came.push(performance.now()); });
      self.postMessage = (...a) => {
        const took = performance.now() - Math.max(came.shift() ?? 0, last);
        for (const end = performance.now() + took * (slow - 1); performance.now() < end;);
        last = performance.now();
        say(...a);
        if (how === 'dead' && ++answers > 3) self.close();
      }; }`;
  window.Worker = class extends Own {
    constructor(from, options) {
      if (how === 'refused') throw new DOMException('for the test', 'SecurityError');
      const ask = new XMLHttpRequest();
      ask.open('GET', from, false);
      ask.send();
      super(URL.createObjectURL(new Blob([first, ask.responseText], { type: 'text/javascript' })), options);
      window.tmdsWorkers++;
      window.tmdsLive++;
    }
    terminate() {
      super.terminate();
      window.tmdsLive--;
    }
  };
})()"""

DROP = """(async () => {
  const pack = await (await fetch('/ghost')).blob();
  const data = new DataTransfer();
  data.items.add(new File([pack], 'training.ghostpack'));
  for (const type of ['dragenter', 'dragover', 'drop'])
    document.getElementById('tmds_canvas').dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
})()"""


def click(p, text, exact=True, which=-1):
    fits = (lambda t: t == text) if exact else (lambda t: t.startswith(text))
    p.until(lambda all: any(fits(t) for t in all), seconds=60)
    time.sleep(0.2)
    x, y = [at for t, at in p.seen() if fits(t)][which]
    for kind in ("mouseMoved", "mousePressed", "mouseReleased"):
        p.ask("Input.dispatchMouseEvent", type=kind, x=x, y=y, button="none" if kind == "mouseMoved" else "left", clickCount=1)
        time.sleep(0.05)


def there(p):
    """"n of m", as the row says it."""
    for t, _ in p.seen():
        parts = t.replace(",", "").split(" of ")
        if len(parts) == 2 and all(n.isdigit() for n in parts) and int(parts[1]) > 50:
            return tuple(map(int, parts))
    return None


def wait_for(p, wanted, seconds):
    start = time.time()
    while time.time() - start < seconds:
        now = there(p)
        if now and now[0] >= wanted:
            return time.time() - start
        time.sleep(0.1)
    return None


def came(p, wanted):
    """After how many seconds so many were there, as the page has noted it: this program's own clicks and pauses are not in it."""
    after = p.run(f"((window.tmdsCame.find(([, n]) => n >= {wanted}) ?? [NaN])[0] - window.tmdsBegun) / 1000")
    return f"{after:.1f} s" if after else "?"


def pictures(p, seconds=4):
    p.run("window.tmdsFrames.length = 0")
    time.sleep(seconds)
    all_of = p.run("window.tmdsFrames.slice()")
    own = sorted(cost for _, cost in all_of)
    apart = sorted(b[0] - a[0] for a, b in zip(all_of, all_of[1:]))
    if not apart:
        return "no pictures"
    at = lambda of, share: of[min(len(of) - 1, int(len(of) * share))]
    return f"{len(all_of) / seconds:.0f} a second, ours {at(own, 0.5):.1f} ms (95 %: {at(own, 0.95):.1f}), apart {at(apart, 0.5):.1f} ms (95 %: {at(apart, 0.95):.1f})"


def somebody_drives(p, wanted):
    up = lambda kind: p.ask("Input.dispatchKeyEvent", type=kind, key="ArrowUp", code="ArrowUp", windowsVirtualKeyCode=38)
    p.until(lambda _: p.run("window.tmdsLive") > 0 and there(p)[0] > 50)
    before = there(p)[0]
    click(p, "Drive")
    up("rawKeyDown")
    p.until("Stop")
    # The countdown, and a little of the drive.
    time.sleep(10)
    live = p.run("window.tmdsLive")
    up("keyUp")
    click(p, "Stop")
    p.until("Stopped before the finish")
    click(p, "Leave")
    print(f"  somebody drove when {before} were there: {live} workers were left meanwhile", flush=True)
    if live or before >= wanted:
        raise RuntimeError("workers go on while somebody drives, or all tries were there before")
    if wait_for(p, wanted, 400) is None:
        raise RuntimeError("the others never come")
    print(f"  and then {wanted} came in", flush=True)


def memory(p):
    return p.run("Math.round((window.tmdsMemory ? window.tmdsMemory() : performance.memory.usedJSHeapSize) / 1048576)")


def measure(p, port, sizes, slow, keep, name, how="", cores=None, drives=False):
    p.ask("Page.enable")
    p.ask("Page.addScriptToEvaluateOnNewDocument", source=WATCH)
    p.ask("Page.addScriptToEvaluateOnNewDocument", source=WORKERS % (how, slow))
    if cores:
        p.ask("Emulation.setHardwareConcurrencyOverride", hardwareConcurrency=cores)
    p.ask("Page.navigate", url=f"http://127.0.0.1:{port}/store/index.html")
    p.until("Add your game", seconds=60)
    p.run(ADD)
    p.until("Stadium A1", seconds=60)
    time.sleep(2)
    if slow > 1:
        p.ask("Emulation.setCPUThrottlingRate", rate=slow)
    p.run(DROP)
    p.run("window.tmdsBegin()")
    click(p, "Watch them")
    start = time.time()
    click(p, "Ghosts and lines (", exact=False)
    p.until(lambda _: there(p) is not None, seconds=60)
    all_of = there(p)[1]
    while there(p)[0] == 0 and time.time() - start < 60:
        time.sleep(0.05)
    print(f"  the first one after {came(p, 1)}, counted from before the click", flush=True)
    if drives:
        return somebody_drives(p, min(all_of, sizes[0]))
    row = next(t for t, _ in p.seen() if t.startswith("training, "))
    print(f"  {row}")
    title = [t for t, at in p.seen()]
    # The row's name is right before its count.
    count = next(i for i, t in enumerate(title) if " of " in t and there(p) and t.replace(",", "").split(" of ")[-1] == str(all_of))
    names = [t for t in title[max(0, count - 3):count + 3] if t and " of " not in t and not t.startswith("training")]
    for n in names:
        click(p, n)
        time.sleep(0.5)
        if any(t == "How many" for t, _ in p.seen()):
            break
    p.shot(keep, f"{name}_card")
    for i, size in enumerate(sizes):
        if size > all_of:
            continue
        text = f"All {all_of:,}" if size == all_of else f"{size:,}"
        if not any(t == text for t, _ in p.seen()):
            print(f"  {text} is not offered")
            continue
        # The first size is counted from "Watch them", as the usual number comes in from then on.
        if i > 0:
            p.run("window.tmdsBegin()")
        click(p, text)
        if wait_for(p, size, 400) is None:
            raise RuntimeError(f"{size} tries never come")
        print(f"  {size} tries: 100 there after {came(p, 100)}, all after {came(p, size)}", flush=True)
        p.run("window.tmdsBegun = 0")
        for lines in (False, True):
            if lines:
                click(p, "Driven lines", which=0)
                time.sleep(3)
            click(p, "Play", exact=False)
            # That goes behind the car. From here all of them are seen.
            click(p, "Overview")
            time.sleep(1)
            print(f"    {'with' if lines else 'without'} lines: {pictures(p)}", flush=True)
            click(p, "Pause", exact=False)
            if lines:
                p.shot(keep, f"{name}_{size}")
                # The first one is the card's, the other one is for the lines of ghosts.
                click(p, "Driven lines", which=0)
                time.sleep(0.5)
        print(f"    {p.run('window.tmdsWorkers')} workers have begun so far; JavaScript has {memory(p)} MB")


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("store")
    a.add_argument("--rom", required=True)
    a.add_argument("--pack", required=True)
    a.add_argument("--only", help="one browser")
    a.add_argument("--slow", type=float, default=1)
    a.add_argument("--cores", type=int)
    a.add_argument("--drive", action="store_true", help="somebody drives meanwhile")
    a.add_argument("--workers", choices=["refused", "broken", "dead"], default="", help="makes them fail")
    a.add_argument("--sizes", default="500,1000,2000,5000,10000", help="and always all of the pack, if that is among what is offered")
    a.add_argument("--keep", help="a folder for pictures, outside the repository")
    a.add_argument("--port", type=int, default=PORT)
    a = a.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom, port=a.port)
    with open(a.pack, "rb") as f:
        app.ghosts.append(f.read())
    failed = 0
    for name, program in app.browsers():
        if name == "Firefox" or a.only and a.only != name:
            continue
        print(f"{name}, slowed down {a.slow:g} times:", flush=True)
        profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
        command = app.command(name, program, profile, "about:blank", False)
        command = [c for c in command if not c.startswith("--window-size")]
        command[1:1] = ["--remote-debugging-port=0", "--remote-allow-origins=*", "--window-size=1920,1080"]
        process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            page = Page(profile)
            try:
                measure(page, app.PORT, [int(n) for n in a.sizes.split(",")], a.slow, a.keep, name, a.workers, a.cores, a.drive)
            except RuntimeError as e:
                failed += 1
                print("  FAILED:", str(e)[:1500])
                page.shot(a.keep, f"{name}_failed")
        finally:
            app.stop(process, profile)
            shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
