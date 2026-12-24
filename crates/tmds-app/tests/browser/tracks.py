"""Somebody builds their first track in the real browsers of this computer, drives it, and finds it again.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    python tests/browser/tracks.py ../../target/browser-tests --rom path/to/rom.nds

Without windows, muted, with throwaway profiles, from 127.0.0.1 (`run.py`; the way is `builds` and `found` in `walk.js`). The page goes right after a
change, before that is stored: the next page has to have it, and so has the browser when it is started again. It also measures the longest frame when a
block is picked for the first time, whose model has to be loaded. Nothing leaves this computer.
"""

import argparse
import json
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
import run as app  # noqa: E402

# So that this can run beside the other tests.
app.PORT = 8851


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("store")
    p.add_argument("--rom", required=True)
    p.add_argument("--only", help="one browser")
    a = p.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom)
    failed = 0
    for name, program in app.browsers():
        if a.only and a.only != name:
            continue
        profile = tempfile.mkdtemp(prefix=f"tmds-{name}-")
        try:
            for run in ("builds", "found"):
                got = app.visit(name, program, profile, f"/walk/?run={run}", seconds=200)
                if got and "home" in got:
                    print(f"{name} cannot show the app here, so nobody has built anything")
                    break
                bad = not got or got["failed"] or got["personal"]
                print(f"{name}, {run}:", "NO ANSWER" if not got else got["steps"])
                if bad:
                    failed += 1
                    print("  FAILED", json.dumps(got, indent=1, ensure_ascii=False))
                    break
        finally:
            shutil.rmtree(profile, ignore_errors=True)
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
