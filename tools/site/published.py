"""After the site has been published: is what the server gives out what was built? (docs/studio/offline.md)

    python tools/site/published.py https://hmatt1.github.io/tmds-toolkit/ SHA256-OF-SW.JS

Fetches `sw.js` until it is that one (the server may give out old files for ten minutes), and then every file that is listed in it, and compares the hashes.
A worker whose files are not there is never installed, and a site without `sw.js` keeps its visitors on an old version. Only Python's own library is needed.

**When this fails, the site is out already.** What to do then is said at the end, and in offline.md, "When the check after publishing fails".
"""

import argparse
import base64
import hashlib
import http.client
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request


OFF = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "tmds-app", "web", "sw-off.js")
WHAT_NOW = """
The site is out already: this only looks at it. The file that is named above is not there, or not the one that was built.
- The server is slow, and the file comes when you open it a little later: "Re-run failed jobs". Only if nothing newer has been published since, as it publishes this version again.
- The file is really wrong: publish a fix, or the switch (docs/studio/offline.md). Cancel a run that is still checking: it holds the queue for up to 15 minutes."""


def fail(why):
    sys.exit(f"{why}\n{WHAT_NOW}")


def fetch(url):
    # Past every cache on the way.
    request = urllib.request.Request(f"{url}?look={time.time_ns()}", headers={"Cache-Control": "no-cache"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def until(end, url, is_right):
    while True:
        try:
            data = fetch(url)
            what = None if is_right(data) else "is another file"
        except (urllib.error.URLError, http.client.HTTPException, OSError) as e:
            what = str(e) or type(e).__name__
        if what is None:
            print("ok   ", url, len(data), flush=True)
            return data
        if time.time() > end:
            fail(f"{url}: {what}")
        time.sleep(15)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("url", help="with a / at its end")
    p.add_argument("sha256", help="of the sw.js that was built")
    p.add_argument("--minutes", type=float, default=15)
    a = p.parse_args()
    end = time.time() + 60 * a.minutes
    worker = until(end, a.url + "sw.js", lambda d: hashlib.sha256(d).hexdigest() == a.sha256.lower())
    files = re.search(rb"^const FILES = (\{.*?^\});$", worker, re.M | re.S)
    if not files:
        with open(OFF, "rb") as f:
            if worker.replace(b"\r\n", b"\n") != f.read().replace(b"\r\n", b"\n"):
                fail(f"{a.url}sw.js: it lists no files, and it is not the switch either (web/sw-off.js)")
        print("The switch is on.")
        return
    for name, how in json.loads(files[1]).items():
        until(end, a.url + name, lambda d: "sha256-" + base64.b64encode(hashlib.sha256(d).digest()).decode() == how["integrity"])
    until(end, a.url + "repair.html", lambda d: b'id="repair"' in d)


if __name__ == "__main__":
    main()
