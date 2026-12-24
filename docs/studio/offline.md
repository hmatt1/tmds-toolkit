# Without a network, and installed (M12)

How the website works without a network, how it is renewed, and how it gets an icon of its own on a phone or a computer. The library is another matter ([library.md](library.md)):
nothing here opens it.

**State:** built. Tested in Chrome and Edge, in Firefox as far as it can go without a window. **No phone, no Safari, and no real installation has been tried.**

## The rules

1. **Nobody stays on an old version.** Whoever reloads the page, or closes it and comes back, has the newest version that their browser has fetched by then. No tab has to be closed for that.
2. **A page and its program are of one version,** or the page does not start.
3. **It never reloads by itself.**
4. **It can be got rid of,** from our side with one word, and by each person for themselves.
5. **It sees nothing of anybody's.** The worker answers for the files of the page and for nothing else.
6. **Without it everything is as before.** A browser that has no workers, a private window, a full disk: then the page needs a network, as it did.

## Parts

| | |
|---|---|
| `web/sw.js` | the worker. By hand, no library |
| `web/sw-off.js` | the worker that ends all workers |
| `web/repair.html` | for a person: puts the page's files away and fetches them anew |
| `web/manifest.webmanifest`, `web/icon-*.png` | for installing. `tools/site/icons.py` draws the icons |
| `tools/site/worker.py` | after a build: writes `sw.js` with the list of the files into it, and the version into the page |
| `index.html` | registers the worker, hears of new versions, and tells the app (`src/site.rs`) |

**Only a build that `worker.py` has gone over has a worker.** It writes the version into `<meta name="tmds-version">`; where that is empty, as with `trunk serve` and in the builds for the other browser tests, nothing is registered.

## What is stored, and when

The page, its script, the WebAssembly, the manifest and the icons: **10 MB**, nearly all of it the WebAssembly, which is stored unpacked (Firefox packs it: 6.5 MB). They are in the cache `tmds-toolkit.site.<version>`. The site shares its address, and so its storage, with other
pages: only caches that begin with `tmds-toolkit.site.` are ever listed for, opened or deleted.

- **After the app has started,** and three seconds later, the worker is registered. So a first visit waits for nothing that it did not wait for before. Seven
  first visits each, from this computer until the app has begun: Chrome 0.98 s without a worker and 1.02 s with one, Edge 1.28 s and 1.38 s, and from one visit to the next it differs by 0.3 s and more.
- **It is not downloaded twice.** The page has just loaded script and WebAssembly, and the browser's own cache still has them (GitHub Pages lets it keep files for ten minutes); the worker asks for them with `force-cache`.
- **Each file is checked.** `worker.py` puts the SHA-256 of each file into the worker, and the browser compares (`integrity`). A page of a hotel's network that answers for everything, half a file, or a file of another version is never stored.
- **All or nothing.** Only when the last file is there the worker is installed. If one is missing, what there is goes away, the old version stays as it is, and the browser tries again with the next visit.
- **Too little storage** is such a case. Nobody is told: the page works as it did without a worker.
- While a new version is fetched there are two, so 20 MB. The version before stays until the next one comes (see below).

## What the worker answers

- **For the page itself** (`/tmds-toolkit/`, with whatever stands behind a `?`): the stored page, whether there is a network or not. So it starts at once, and page and program always fit.
- **For the files of the program and the icons:** the stored ones, of this version or the one before. They have a hash of what is in them in their names, so an old name is never a new file.
- **For everything else nothing:** the browser goes on as if there were no worker. That is so for `repair.html`, too.
- **If something is not there** although it should be, it asks the network. A browser may clear a cache.

The game's file, saves and ghosts are read from the disk or the library, and never fetched, so no worker can see them. It has no other listeners than `install`, `activate`, `fetch`, and one `message` that asks for its version. It sends nothing anywhere.

## A new version

1. The browser fetches `sw.js` anew with every visit of the page, past its own cache (`updateViaCache: 'none'`). The page asks for it as well, every hour in which it is looked at: an installed page may stay open for days.
2. It has another version in it, so other bytes, and the browser installs it beside the old one. It fetches the new files while everything goes on.
3. **As soon as all of them are there it takes over** (`skipWaiting`, `clients.claim`), without waiting for old pages to close. That is what most sites are afraid of, as an old page may want a file that only the old worker has. Ours cannot: a page loads its script
   and its WebAssembly when it starts, and nothing after that. And one that is just starting finds them, as the version before is still stored.
4. The open page asks the worker for its version. If that is not its own, there is a line at the bottom of the window: **A new version is ready. Reload.** The line is not there while somebody drives or edits, or has something that is kept nowhere yet. It
   comes when that is over. Nothing else happens. (`Host::is_at_ease`. The track builder has to be asked there, too, once there is one.)

So the worst that can happen is that somebody sees the version before for one more visit.

If a drive begins in the first seconds after the page was opened, Chrome looks for a new version only when it is over.

**Two tabs.** The old one goes on with its old program, which is in its memory. Reloaded, it is new. That the two share one library is nothing new ([library.md](library.md) 6): an older version leaves alone what it does not know, and says so if the library has become too new for it.

**The site is put back to an older version:** for a browser that is one more new version.

## If something is wrong

| What | Cure |
|---|---|
| A version does not start | the next one does: the browser looks for a new worker by itself with every visit, whatever the page or the old worker do. The page that says that it has stopped offers the new version when it is there |
| The files don't load, although there is a network | the page puts the worker and its files away and loads itself anew, once |
| The worker answers wrongly, or not at all | a new `sw.js` cures it: the browser fetches that without asking the old one. Tested with a worker that refuses everything: Chrome and Edge show nothing until the new one is out and the page has been opened once more; Firefox goes past such a worker by itself |
| Workers should not be there at all | **the switch:** `--off` for `worker.py` in `.github/workflows/pages.yml`, and publish. Then `sw.js` is `sw-off.js`, which deletes our caches and itself, and the page registers none. It has to stay like that until everybody has been there once, so for months: **`sw.js` must never just be missing**, or old workers would stay |
| A single person has a bad copy | `https://hmatt1.github.io/tmds-toolkit/repair.html`, one button. The library stays |

## Installing

The manifest says: name *TrackMania DS toolkit*, short *TMDS toolkit*; `display: fullscreen`, any orientation; our own icons (a road with a bend, drawn by a program of ours; nothing in them is from the game).

- **`fullscreen`** takes away the browser's bars, and on Android also the line with the clock: whoever drives with the thumbs needs the height. An iPhone takes it as `standalone`, which leaves its own line. On a computer it is said to be a window of its own; not tried.
- **Android, Chrome and Edge** tell the page that it can be installed (`beforeinstallprompt`). The page holds that back, so no bar of the browser comes up, and has a button of its own.
- **iPhone and iPad** tell nothing, and no page can open the dialog: *Share*, *Add to Home Screen*.

**An installed page on an iPhone has a library of its own.** WebKit keeps the data of a page on the Home Screen apart from Safari's, [on purpose](https://bugs.webkit.org/show_bug.cgi?id=181849). So whoever has played in Safari finds an empty library there. That has to be said **before**, with the way to take it
along: *Export my library*, and add that file there. It is said a second time where they would look for it: on the start page of the installed one. The other side: such a page is [exempt from the seven days](https://webkit.org/tracking-prevention/) after which Safari clears what pages have stored. On Android and on a computer the installed
page and the browser share one library.

**The hint in the app** is one row on the page *Library*, for as long as the page is not installed and can be. And once, after the first drive by touch, a message says that there is more room to drive without the browser's bars. It is never said again, whatever somebody does with it (`app.install_told`, with the settings).

## Tests

`tests/browser/offline.py`, with a server that answers like GitHub Pages, on real browsers without a window. For each step it knows which files were asked for.

| | |
|---|---|
| First visit | the app starts before anything is registered; then all files are stored; nothing is downloaded twice |
| No network | the page, the game out of the library, a drive, a reload; no file has come from the server |
| A new version | offered in the open page, not while somebody drives, taken with *Reload*. Files of the version before are still there |
| Two tabs | the old one goes on, and is new when it is reloaded |
| Half a download, a wrong answer for each file, no storage | the old version stays whole, and works without a network. The next whole one is taken |
| A worker that refuses everything | the next version cures it |
| The switch, and `repair.html` | no worker, none of our caches; another page's cache and the library are still there |
| A private window | as before |
| The builds for the other tests | have no worker |

In Firefox the app cannot be shown without a window, so there the page and the worker are tested without it. A full disk is a worker whose `put` fails as a full one does.

**Only by hand:** iPhone, Android, an installed window on a computer, a disk that is really full, Safari.

## Not done

- **Asking the browser to keep all of it** is still a button on the page *Library*, and counts for these files as well.
- **An older version on wish.** Whoever wants one can build it.
