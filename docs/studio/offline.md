# Without a network, and installed (M12)

How the website works without a network, how it is renewed, and how it gets an icon of its own on a phone or a computer. The library is another matter ([library.md](library.md)):
nothing here opens it.

**State:** built. Tested in Chrome and Edge, in Firefox as far as it can go without a window. **No phone, no Safari, and no real installation has been tried.**

## The rules

1. **Nobody stays on an old version.** Whoever reloads the page, or closes it and comes back, has the newest version that their browser has fetched by then. No tab has to be closed for that.
   If it cannot be fetched or stored, the page says so, and has a button that does without.
2. **A page and its program are of one version,** or the page does not start.
3. **It never reloads by itself.**
4. **It can be got rid of,** from our side with one word, and by each person for themselves, inside of the page.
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
| `tools/site/published.py` | after publishing: fetches `sw.js` and every file that is listed in it, and compares the hashes |
| `index.html` | registers the worker, hears of new versions, and tells the app (`src/site.rs`) |

**Only a build that `worker.py` has gone over has a worker.** It writes the version into `<meta name="tmds-version">`; where that is empty, as with `trunk serve` and in the builds for the other browser tests, nothing is registered.

## What is stored, and when

The page, its script, the WebAssembly, the manifest and the icons: **10 MB**, nearly all of it the WebAssembly, which is stored unpacked (Firefox packs it: 6.5 MB). They are in the cache `tmds-toolkit.site./tmds-toolkit/.<version>`. The site shares its address, and so its storage, with other
pages, among them perhaps a copy of itself in another folder: only caches that begin with `tmds-toolkit.site.`, the own folder and a point are ever opened or deleted. **The other way round nothing protects ours:** any page under `hmatt1.github.io` can read, change
and delete them, as it can the library. They are all by the same author. An address of our own would end that (below).

- **After the app has started,** and three seconds later, the worker is registered. So a first visit waits for nothing that it did not wait for before. Seven
  first visits each, from this computer until the app has begun: Chrome 0.98 s without a worker and 1.02 s with one, Edge 1.28 s and 1.38 s, and from one visit to the next it differs by 0.3 s and more.
- **It is not downloaded twice.** The page has just loaded script and WebAssembly, and the browser's own cache still has them (GitHub Pages lets it keep files for ten minutes); the worker asks for them with `force-cache`.
- **Each file is checked.** `worker.py` puts the SHA-256 of each file into the worker, and the browser compares (`integrity`). A page of a hotel's network that answers for everything, half a file, or a file of another version is never stored.
- **All or nothing.** Only when the last file is there the worker is installed. If one is missing, what there is goes away, the old version stays as it is, and the browser tries again with the next visit.
- **Too little storage** is such a case. On a first visit nobody is told: the page works as it did without a worker. Later see "If it does not come".
- **While a new version is fetched there are two,** so 20 MB. The version before goes as soon as a page of the new one has run for three seconds.
- **What the browser has cleared is stored again.** Each page asks its worker, three seconds after the start, to look whether all of its files are there.
- ***Forget everything* does not touch them:** they are nothing of anybody's. *Where are my files, and for how long?* says that there are 10 MB of the toolkit, too.

## What the worker answers

- **For the page itself** (`/tmds-toolkit/`, with whatever stands behind a `?`): the stored page, whether there is a network or not. So it starts at once, and page and program always fit.
- **For any other file in our folder:** the stored one, of this version or else of another one that is still there, whatever it is called. The program's files have a hash of what is in them in their names, so an old name is never a new file. What is not stored comes from the network.
- **The page with the licences** (`licences.html`, and Rust's beside it) is not among the stored files: it is 1.6 MB that nearly nobody opens. So its link needs the network. The same goes for `version.txt`, which says which version and which commit the server has now.
- **For `sw.js` and `repair.html` nothing,** nor when a page asks for the page itself: that is the question what the server has now.

The game's file, saves and ghosts are read from the disk or the library, and never fetched, so no worker can see them. It has no other listeners than `install`, `activate`, `fetch` and `message`, and knows two messages: `version` and `started`. It sends nothing anywhere.

## A new version

1. The browser fetches `sw.js` anew with every visit of the page, past its own cache (`updateViaCache: 'none'`). The page asks for it as well, every hour in which it is looked at: an installed page may stay open for days.
2. It has another version in it, so other bytes, and the browser installs it beside the old one. It fetches the new files while everything goes on.
3. **As soon as all of them are there it takes over** (`skipWaiting`, `clients.claim`), without waiting for old pages to close. That is what most sites are afraid of, as an old page may want a file that only the old worker has. Ours cannot: a page loads its script
   and its WebAssembly when it starts, and nothing after that. (The workers that drive a training's tries get both from the page, which has kept them in memory.) And one that is just starting finds them, as the version before is still stored.
4. The open page asks the worker for its version. If that is not its own, there is a line at the bottom of the window: **A new version is ready. Reload.** The line is not there while somebody drives or edits, or has something that is kept nowhere yet. It
   comes when that is over. Nothing else happens. (`Host::is_at_ease`. The track builder has to be asked there, too, once there is one.)

So as a rule the worst that can happen is that somebody sees the version before for one more visit.

**If it does not come.** The disk is full; a program on the way changes the files; the line is so slow that no visit is long enough; the site has been put back and has no `sw.js`. The browser tells nobody, and the old version would stay for ever. So a page that came out of the store asks the server itself
which version there is, at its start and every hour (9 KB). If that is another one, it writes down when it has seen that first. If it is still the old one at a later look, a quarter of an hour or more after that, it lets the browser fetch the new one at once, waits until that is there or has failed, however long it takes, and only if it has failed says: **A new version can't be stored here. Fetch it anew.** Whoever has left three times before the download was over hears it after 20 seconds, whether it is still coming or not: they would never hear it else. The button ends our worker, deletes our caches and loads the page,
which then comes from the network, each time, until storing works again. What the server says counts only if it is a page of ours: a hotel's page is no version, and nothing is deleted because of it. Without a network the button says so, and nothing goes away. (It does not matter in which way the worker has failed, so the page does not listen for that.)

**With the box unticked** the game is not kept, and the line says so before: whoever reloads has to add it again.

**A browser that has just been started** may let all of this wait: its own look, and that of the page, which begins to count its hour only then. Edge does so until it has come to rest, but for three minutes at most (measured: 180 s). That happens when a drive begins at once, and now and then although nobody does anything. So the word of a new version comes up to three minutes later, and nothing else is different. In a browser that has been open for longer nothing waits.

Chrome and Edge change the worker only when the old one has had nothing to do for a moment.

**Two tabs.** The old one goes on with its old program, which is in its memory. Reloaded, it is new. That the two share one library is nothing new ([library.md](library.md) 6): an older version leaves alone what it does not know, and says so if the library has become too new for it.

**The site is put back to an older version:** for a browser that is one more new version, if that has a worker or the switch. See the order of publishing.

**A link** to something in the toolkit will be `/tmds-toolkit/#...`: what stands behind a `#` is never sent to a server, and the worker need not know it. This version knows none, and says "This link needs a newer version of the toolkit" for each.

## If something is wrong

| What | Cure |
|---|---|
| A version stops, at its start or later | the page that says so has *Reload* and *Fetch the toolkit anew*, and offers the next version when it is there: the browser looks for a new worker by itself with every visit, whatever the page or the old worker do |
| A version hangs while it starts | nobody can click on anything then. So there is a note (`...starting` in `localStorage`) until it has run for three seconds. If it is still there the next time, and older than ten seconds, both buttons come before the program is loaded; a start in between does not make it younger, so whoever is impatient gets there, too. A browser that is killed soon after a good start may have forgotten that the note is gone; that costs one click on *Reload* |
| The files don't load, although there is a network | the page puts the worker and its files away and loads itself anew, once |
| A new version cannot be stored | "If it does not come", above |
| The worker answers wrongly, or not at all | a new `sw.js` cures it: the browser fetches that without asking the old one. Tested with a worker that refuses everything: Chrome and Edge show nothing until the new one is out and the page has been opened once more; Firefox goes past such a worker by itself |
| Workers should not be there at all | **the switch:** `--off` for `worker.py` in `.github/workflows/pages.yml`, and publish. Then `sw.js` is `sw-off.js`, which deletes our caches and itself, and the page registers none. It has to stay like that until everybody has been there once, so for months: **`sw.js` must never just be missing**, or old workers would stay |
| A single person has a bad copy | the same button: on every page that says that something is wrong, and under *Library*, *Where are my files, and for how long?*, which leads to `repair.html`. An app on an iPhone's Home Screen has a storage of its own, so it can only be cured from inside: a link in Safari does not help it |

All of these end only the worker of our own folder, and leave the library alone.

## For good

Old pages and old workers are out there for months, and these are all that they know of us. They stay as they are:

- **`sw.js`** in the folder of the page. It may change, but never be missing.
- **`repair.html`,** and that no worker answers for it.
- **The manifest's `id`, `/tmds-toolkit/`,** and its file name. With another one an installed app would be another app. (`./` would count from the root of the address, and could not be put right later.)
- **The message `version`,** and that its answer is the version alone.
- **`<meta name="tmds-version" content="...">`** and `id="tmds_canvas"` in the page: by these an old page knows what the server has.

## The order of publishing

A revert, or an older run of the workflow that is started again, would publish a site **without `sw.js`**, and everybody would keep the version that they have (only the page's own look at the server would tell them, later). So:

1. **The switch alone,** as a commit of its own before all the rest: `pages.yml` publishes `sw-off.js` as `sw.js`. For now it ends nothing, as there is no worker. But whatever is taken back later, that is where it lands.
2. **The feature,** on a quiet day.
3. **A second, tiny version** a day or so later, to see it arrive: the line in an open page, in Chrome, on a phone.
4. **The words about installing:** `SPEAKS_OF_INSTALLING` in `index.html` becomes `true`, and README and ROADMAP say it. Until then the app does not speak of it. (A browser may offer it by itself.) README: *After the first visit it also works without a network, and most browsers can put it on your phone or computer like an app. Where that can be done, **Library** says how.*

Never start an older run of *Pages* again from before step 1; revert instead. `pages.yml` fails if there is no `sw.js`, and after publishing `published.py` fetches everything and compares it. CI builds the site in the same way, with the worker and with the switch.

**When the check after publishing fails,** the site is out already: `published.py` only looks at it. It names the file.

- **The server is slow,** and the file is right when you open it a little later: *Re-run failed jobs*. **Only if nothing newer has been published since,** as that publishes this version again.
- **The file is really wrong, or not there:** publish a fix, or the switch. Cancel the run that is still checking: publishing is one at a time, and it can hold the queue for 15 minutes.

Nobody is harmed meanwhile: a version whose files are not right is never installed, and the one before goes on.

## If the address ever changes

An address of our own, or another name for the repository: the library, the worker and an installed app belong to the old address, and no page at the new one gets at them. A redirect would lock people out of their files. So:

1. **A last version at the old address** that says "We have moved. Take your library along", with *Export my library* and the new address. For months.
2. Only then the move. At the old address stay, for good, that last version with its worker, or a page with the switch as `sw.js`.

It costs least before many people have a library, so it is worth deciding early.

## Installing

The manifest says: name *TrackMania DS toolkit*, short *TMDS toolkit*; `display: fullscreen`, any orientation; our own icons (a road with a bend, drawn by a program of ours; nothing in them is from the game).

- **`fullscreen`** takes away the browser's bars, and on Android also the line with the clock: whoever drives with the thumbs needs the height. An iPhone takes it as `standalone`, which leaves its own line. On a computer it is said to be a window of its own; not tried.
- **Android, Chrome and Edge** tell the page that it can be installed (`beforeinstallprompt`). The page holds that back, so no bar of the browser comes up, and has a button of its own.
- **iPhone and iPad** tell nothing, and no page can open the dialog: *Share*, *Add to Home Screen*.

**An installed page on an iPhone has a library of its own.** WebKit keeps the data of a page on the Home Screen apart from Safari's, [on purpose](https://bugs.webkit.org/show_bug.cgi?id=181849). So whoever has played in Safari finds an empty library there. That has to be said **before**, with the way to take it
along: *Export my library*, and add that file there. It is said a second time where they would look for it: on the start page of the installed one. The other side: such a page is [exempt from the seven days](https://webkit.org/tracking-prevention/) after which Safari clears what pages have stored. On Android and on a computer the installed
page and the browser share one library.

Safari may clear the library that stays behind after a week without a visit. So the row says: take it along now.

**The hint in the app** (once `SPEAKS_OF_INSTALLING` is `true`) is one row on the page *Library*, for as long as the page is not installed and can be. And once, after the first drive by touch, a message says that there is more room to drive without the browser's bars. On an iPhone it also says that the library begins empty there. It is never said again, whatever somebody does with it (`app.install_told`, with the settings), and not at all with the box unticked, as nothing would remember it.

## Tests

`tests/browser/offline.py`, with a server that answers like GitHub Pages, on real browsers without a window. For each step it knows which files were asked for.

| | |
|---|---|
| First visit | the app starts before anything is registered; then all files are stored; nothing is downloaded twice |
| No network | the page, the game out of the library, a drive, a reload; no file has come from the server |
| A new version | offered in the open page, not while somebody drives, taken with *Reload*. The version before stays until the new one runs |
| Two tabs | the old one goes on, and is new when it is reloaded |
| Half a download, a wrong answer for each file, no storage | the old version stays whole, and works without a network. The next whole one is taken |
| A slow line | nothing is said while the new version is being stored; after three visits that were too short it is |
| Nobody stays: no room, a site without `sw.js` and `repair.html`, an `sw.js` that is no script | nothing is said at the first look; at a later one the line, and its button brings the new version; without a network, or in a hotel's, it says so and deletes nothing. A hotel's page is no version |
| Two versions with a mistake, one that stops and one that hangs (`while (true)`) | both buttons, for the second one before any program; a good version after each is taken from there |
| Stored files are gone, all or one | from the network, and stored again. A damaged one: fetched anew by itself |
| A worker that refuses everything | the next version cures it |
| The switch, and `repair.html` | no worker, none of our caches; another page's cache, that of a copy in another folder and the library are still there |
| A private window | has a worker as long as it is open, and nothing is left of it |
| The builds for the other tests | have no worker |

The browsers are started again and again here, so the check waits up to 200 s for the worker each time (see "A browser that has just been started"). In Firefox the app cannot be shown without a window, so there the page and the worker are tested without it. A full disk is a worker whose `put` fails as a full one does.

**Only by hand:** iPhone, Android, an installed window on a computer, a disk that is really full, Safari.

## Not done

- **Asking the browser to keep all of it** is still a button on the page *Library*, and counts for these files as well.
- **An older version on wish.** Whoever wants one can build it.
