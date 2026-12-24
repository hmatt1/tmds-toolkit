"""After `trunk build`: gives the web version its service worker (docs/studio/offline.md).

    python tools/site/worker.py crates/tmds-app/dist          # the site works without a network
    python tools/site/worker.py crates/tmds-app/dist --off    # the switch: ends all workers that are out there

With `--commit` it also writes `version.txt`: which version this is, and which commit it was built from. That one is not stored, and no part of the version: a commit
that changes nothing of the site makes no new version of it.
Writes the version into index.html, and `sw.js` with the list of the files and their hashes. A build that this has not gone over has no worker.
Only Python's own library is needed.
"""

import argparse
import base64
import hashlib
import json
import os
import re
import sys

WEB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "tmds-app", "web")
VERSION = re.compile(rb'(<meta name="tmds-version" content=")[0-9a-f]*(">)')
PROGRAM = re.compile(r"tmds-app-[0-9a-f]+(_bg\.wasm|\.js)")
# Not stored: the worker itself, and the page that is there for when something is wrong with what is stored.
NOT_STORED = {"sw.js", "repair.html", "version.txt", "licences.html", "licences-rust.html"}
OTHERS = {"manifest.webmanifest", "icon-180.png", "icon-192.png", "icon-512.png", "icon-maskable-512.png"}


def read(*path):
    with open(os.path.join(*path), "rb") as f:
        return f.read()


def write(data, *path):
    with open(os.path.join(*path), "wb") as f:
        f.write(data)


def give(dist, off=False, commit=None):
    """Says what it has done."""
    page = read(dist, "index.html")
    page, places = VERSION.subn(rb"\g<1>\g<2>", page)
    if places != 1:
        sys.exit("index.html has no place for its version")
    if off:
        write(page, dist, "index.html")
        write(read(WEB, "sw-off.js"), dist, "sw.js")
        if commit:
            write(f"without a version\n{commit}\n".encode(), dist, "version.txt")
        return "the switch: every worker ends"
    there = {n for n in os.listdir(dist) if not n.startswith(".")} - NOT_STORED - {"index.html"}
    program = {n for n in there if PROGRAM.fullmatch(n)}
    # A file that nobody has thought of would be missing without a network, or stored for ever under a name that stays.
    if there != program | OTHERS:
        sys.exit(f"these files are not what the site is made of: {sorted(there ^ (program | OTHERS))}")
    if sorted(n.rsplit(".", 1)[1] for n in program) != ["js", "wasm"]:
        sys.exit(f"there is not one script and one WebAssembly: {sorted(program)}")
    for n in program:
        if n.encode() not in page:
            sys.exit(f"index.html does not load {n}")
    files = {n: read(dist, n) for n in sorted(there)}
    # Whatever changes, the worker included, is another version.
    worker = read(WEB, "sw.js")
    whole = hashlib.sha256()
    for name, data in [("", page), ("sw.js", worker), *files.items()]:
        whole.update(f"{name}\0{len(data)}\0".encode() + data)
    version = whole.hexdigest()[:16]
    page = VERSION.sub(rb"\g<1>" + version.encode() + rb"\g<2>", page)
    listed = {}
    for name, data in [("", page), *files.items()]:
        listed[name] = {"integrity": "sha256-" + base64.b64encode(hashlib.sha256(data).digest()).decode(), "lasts": name in program}
    for place, text in ((b"{VERSION}", version), (b"{FILES}", json.dumps(listed, indent=2))):
        if worker.count(place) != 1:
            sys.exit(f"web/sw.js has no place for {place.decode()}")
        worker = worker.replace(place, text.encode())
    write(page, dist, "index.html")
    write(worker, dist, "sw.js")
    if commit:
        write(f"{version}\n{commit}\n".encode(), dist, "version.txt")
    return f"version {version}: {len(listed)} files, {sum(map(len, files.values())) + len(page)} bytes"


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("dist")
    p.add_argument("--off", action="store_true")
    p.add_argument("--commit")
    a = p.parse_args()
    print(give(a.dist, a.off, a.commit))
