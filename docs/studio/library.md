# Library: opening files, and finding them again

Design for R1 ([requirements](requirements.md)), milestone M12.

**Built so far: steps 1 to 4 of §12, and ghosts.** The game, saves and a single file are open side by side. The game, saves and ghosts are remembered,
single files with **Keep it**. All of it can be exported to one file and added again. Kept drives are ghosts in the library, and ghosts are watched on their track. What differs from the first design is in §14. How the code works today is in
[app.md](../app.md#files-and-the-library). The recycle bin (§15) is built up to its first step.

## 1. In short

- **Add your game once.** After that the toolkit opens straight into Tracks.
- **One button, + Add file, takes every file** (only `+` on a phone), and so does dropping it anywhere. The toolkit says what it did with the file.
- **Library** is one page: your game, your saves, your ghosts, single files, how much room they take, and the way into the recycle bin.
- **There is no "active save".** *Your tracks* lists the tracks of every save under that save's name.
- **A single file opens on top** of the game, with **Back**. It never closes anything.
- **The game, saves, drives and settings are kept** (a ticked box says so), without a question. A message says at once that a save is kept and holds player names,
  with **Don't keep it** beside it. A single file is kept with **Keep it**.
- **Web:** IndexedDB. **Desktop:** a folder of our own. The same index and rules for both, no new service, one new dependency.

### What changes in the rules

Until now nothing was stored between visits. These stay: nothing leaves the device; the user's own files are never changed; no name in a
log or an error text. New: the game, saves, drives and settings are there next time, unless the box is unticked, and what they are called is shown where it belongs (§6.2).

## 2. Three ways to do it

| | A. Home first | **B. Straight in** | C. Tabs |
|---|---|---|---|
| Idea | Every visit starts at a page with a card for each thing | The game opens by itself; the library is a page beside the views | Everything that is open is a tab, as in a browser |
| Always on the screen | 1 button | 2 buttons | a tab for each file, and `+` |
| Good | Very clear what there is; easy to explain | Nothing between you and the tracks; fits a phone | Familiar; what is open is always in sight |
| Bad | One more step on every visit, for people who nearly always want the same thing | What is kept is one click away, so a message has to say it once | Two bars on top of each other; no room at 390 points; a save is no place of its own, it only has tracks |

Actions for common cases. Choosing a file in the system's dialog counts as one. Dropping a file is one action
in place of two, the button and the dialog.

| Case | Today | A | **B** | C |
|---|---|---|---|---|
| First visit until the game is open | 2 | 3 | **2** | 2 |
| Next visit until Tracks | 2 | 1 | **0** | 0 |
| Add a save and keep it | 2, never kept | 3 | **2** | 2 |
| From a track of one save to a track of another | 3 | 3 | **1** (2 if that save's list is closed) | 2 |
| Look at a model from outside, and go back | 4 (the game has to be opened again) | 5 | **3** | 3 |
| Newer version of a save, dropped | 1, never kept | 1 | **1** | 1 |
| Forget one thing | not needed | 2 | **2** | 3 |

**Recommendation: B.** It is the only one that meets R1.10 (two actions for a new user, none for a returning one) and still fits a phone.
From A it takes the page with everything on it, but as a place to go to, not one to pass through. The honest weak point of B is that
people may not notice that something is kept. The ticked box before, and the message after adding the game, are there for that.

## 3. The flow

### 3.1 What is where

```
Library  + Add file  |  Tracks  Blocks  Cars  Pictures  Sounds  Texts  Game files   always
Back to Tracks   car.nsbmd   a single model   [Keep it]                    only with a single file open
A message, until it is dismissed   [its buttons]                           only when there is one
```

- **+ Add file** replaces "Open file…". On a phone (under 560 points) it is only `+`. For screen readers it is always called **Add a file**.
- At 390 points the bar has two lines, as today.
- The hint "or drop a file on the window" moves to the start page and the Library page.
- Without a game there are no views, so the bar has only **Library** and **+ Add file**. On the very first page there is no bar at all.

### 3.2 Step by step

1. **First visit.** One big button, **Add your game…**, and below it a ticked box, **Keep my game, saves, drives and settings for next time**. The button
   takes any file: somebody who starts with a save or a model is not sent away.
2. **Game added.** Tracks opens, with one message (§8). With the box unticked, the message says that the game is open for now.
3. **Next visit.** Tracks. No message, no question.
4. **A save.** It is kept at once, and *Your tracks* opens on its first track. One message says so: *Your save is open, and kept on this
   device. It holds player names; anyone who uses this browser can see it.* **Don't keep it** in that message removes it from the storage at once, later it leads into the recycle bin (§15.8); it stays open until the window is closed.
   What was refused is not kept because the same file is added again in the same visit.
   With the box unticked nothing is kept, and the message has **Keep it**. The box is on the Library page, too, and is remembered (§7.4). Saves that are dropped together get one message.
5. **A second save.** The same. *Your tracks* now has two headings with the saves' names. With one save there is no heading, as today.
6. **The same save again, newer.** It replaces the old version, which goes into the recycle bin, and the message says what changed, with **Undo** (§4.3).
7. **A single model or script.** It opens on top. **Back to …** names the view it came from, and choosing any view does the same.
   A model inside the game is still opened in **Game files**; nothing changes there.
8. **A wrong file.** A message says why. Whatever was open stays open.
9. **Move to the bin, and Close.** **Move to the bin** is only on things that are kept: one click, at once, with **Undo** as long as the message is there and **Put back** in the bin
   after that (§15). Only the game has **Forget**, with **Undo**. Something that is only open now has **Close** instead. **Forget everything** and everything that deletes for good ask first, in the same
   line, and name how much; *Forget everything* closes everything as well.
10. **Several files dropped together** are taken in order, up to four, as today.

A save without the game waits, with one button: **Add your game…**.

### 3.3 When storage doesn't work

| What happens | What the user sees |
|---|---|
| Refused by the browser, or no folder to write to | Everything works. Things are marked *not stored*, with **Close** and without **Keep it** or **Move to the bin**. Library says why, and so does the start page, in place of the box, which could not keep its word. No message pops up |
| Full | The file is open anyway. A message says that it could not be stored. A newer version of a save is then open beside the old one, which is still kept. Deleting works all the same: the bytes go first. Moving to the bin never does that: if the list can't be written, nothing has moved (§15.3) |
| It never answers | In a browser each single answer has 8 s, and one more for each 2 MB, or 30 s for the first look at the list: then the change counts as not done, and is tried again later ([7.2](#72-limits-and-clearing)). Whatever takes longer than 10 s in all counts as refused, and a message says so. If it does answer after all, what is still open is kept, and that is said; what was closed since is forgotten again |
| Something has failed, and everything that was kept is gone | "What you had stored is not in this browser any more: another tab has forgotten everything, or the browser has cleared its storage." What is open stays open. It is said as well if the next thing works, because it finds a list as new as on a first visit |
| Another window holds it (desktop) | "What you have kept can't be read just now", with **Try again**. Never "nothing is kept" |
| Something can't be read this time | "Your game couldn't be opened just now", with **Try again**. Only bytes that were read whole and are not what they were are called damaged |
| Something can't be removed | "It is deleted from your library, but the copy is still on this device". Never only "deleted". The next start, or the next look at the window, tries again |
| Our database is gone, and other things of the address are not | The start page says **You have stored files in this browser before, and they are not here any more.** A small mark beside the database (`tmds-toolkit.library-kept` in `localStorage`, there as long as something is kept) tells |
| Slow | From 0.7 s on the window says what it waits for, after 4 s that it takes longer than usual. The start page is never shown before it is known that no game will come: it would look as if that were gone |
| Cleared by the browser | **We can't know that.** A browser clears a whole address at once, the mark included, so it looks like a first visit. The start page therefore always has a small link, **Been here before, and your files are gone?**, which explains it and mentions an exported library |
| A kept file is damaged | Its row says so, with **Delete for good…** (the game: **Forget**): nobody could put it back out of the bin. Adding the file again repairs it |
| What was looked at last stops the app | The next start begins with the first view and the first track, and says so in a line. Otherwise every reload would do the same again. A note (`tmds-toolkit.opening` in `localStorage`, on the desktop the empty file `opening`) is there for the first ten seconds of a view or track of another time. It goes when somebody leaves the page or closes the window, so coming back quickly is no crash; a page that was killed counts as one after 15 s, a program at once, by the file's lock. The place is given up then, so even a wrong guess happens once. Everything else that was chosen stays |
| A choice can't be stored | It counts until the window is closed, and is tried again with the next change, the next look at the window, and when it is closed. Files and drives are kept all the same |
| A private window | Storage works there, until the window is closed. A page can't reliably tell, so *Where are my files* mentions it |

## 4. Saves

### 4.1 Names

- Suggested: **the file's name without its ending**. That is acceptable now: the message says that the save is kept, and the name is shown only where
  the user looks for it.
- But emulators name a save after the game's file, so most would be called "TrackMania DS (U)". A name that contains "trackmania", or that is
  taken, or empty, becomes **My save**, **My save 2** and so on.
- No question about it. **Rename** is beside the name in Library. At most 40 characters; control characters are removed; a name that is taken gets a number.
- Not used: player names out of the save. They are never shown ([save.md](../formats/save.md) §6).

### 4.2 No "active save"

Only *Your tracks* uses saves. So all of them are listed there, each under its name, and the headings open and close. That is the switch
(R1.3), and it always shows which save a track is from. What is open is remembered. With an active save, people would have to learn a
second idea, and they would look for a track in the wrong one.

- Up to 20 saves. They are read one after the other, after the game (64 KiB each).
- The game opens on its own tracks. Only a save that has just been added, or has waited for the game, is shown by itself.
- A track's address becomes `s2/5`: the save's id and the slot. One that is only open now is called `s1x`, so that it can never be taken for one in the
  library. `save/5` keeps working and means the save given on the command line, or else the first one.

### 4.3 Is it a newer version?

Emulators write the same file again and again. Two signs are compared, in memory only:

- **File:** the file has the same name as the one that was added before.
- **Tracks:** at least one slot holds exactly the same track as the slot with the same number. Any slot would be too weak, because the game can
  send a track to somebody else's cartridge.

| File | Track | What we do |
|---|---|---|
| the same bytes | | Say that it is already here, and show it |
| yes | at least as many are the same as are different or missing | **Update it**, say what changed, offer **Undo** |
| yes | fewer are the same, or none | Ask: it can be another person's save, since many files have the same name and tracks are copied, or an old copy of one's own |
| no | one or more | Ask, too: probably a copy with another name |
| no | none | A new save |

- The question has the numbers it takes to decide: *Is this a newer version of a save you have? 1 track is the same, 6 are different.*
- If several saves fit, ask, with a button for each (at most three), its numbers on it, and **No, it's another one**.
- An update keeps the save's name and whether it is kept. It is not asked again. Where the box says that nothing is to be kept, the message says that this one
  is, as the old version was, and has **Don't keep it**.
- The question has no **OK**, and stays when other files are added: until it is answered, the new save is open nowhere.
- A newer version that another window has kept is taken over, and that is said. The open track stays, changes or closes with it.
- **The version before goes into the recycle bin** as a thing of its own, with the save's name: *an older version, replaced by a newer one*. It can be put back when the message has long gone, and is a second save then. **Undo** is the same the
  other way round: the old one takes its place again, and the newer one is in the bin. A save that is only open has its older version in memory only, until the window is closed.
- Later, desktop only: **Follow this file**, a switch for each save that remembers where the emulator keeps it, and updates by itself.
  It is off by default, because a path often contains the user's name.

## 5. The Library page

```
Library
Recycle bin    1 save and 3 ghosts, 122 KB                                  [Open the bin]
Your game      TrackMania DS (USA)          32 MB · kept                 [Show tracks] [Forget]
Your saves     My save                      4 tracks · kept              [Show tracks] [Rename] [Move to the bin] [More]
               Old cartridge                2 tracks · only open now     [Show tracks] [Rename] [Keep it] [Close]
Single files   car.nsbmd                    Model · 38 KB · kept         [Open] [Rename] [Move to the bin] [More]
[Add a file…]  or drop files anywhere
33 MB kept in this browser, on this device only.   [Export my library…] [Forget everything…]
> Where are my files, and for how long?
```

- While the library is changing something, the buttons that change it are grey. Reading alone does not do that: the click that brings a window back
  would hit a grey button.
- Sections without anything are left out. So is the recycle bin, which is at the top when it has something: below hundreds of ghosts nobody would find it. **More** has **Delete for good…**; with the box unticked that is beside **Move to the bin**, and before it. *Your ghosts* comes after the saves (5.2). Projects get their own later, in the same form.
- The size is the sum of our own files. The browser's figure counts all pages of the address, so it is not shown.
- *Where are my files* also has the button **Ask my browser to keep them** (§7.2). On the desktop it has **Open the folder**.

### 5.1 Export and import (R1.9)

- **Export my library…** opens two boxes in place: *Saves*, ticked, with the note that they hold names and leftovers of deleted tracks; and *The
  game, too (32 MB)*, not ticked, with the note that it must not be passed on. Ghosts and single files are always included, and it is said that tracks one has built are in it whole, also copies of the game's, so that the file is meant for oneself, and that a ghost holds
  its buttons and the day of the drive, can hold its driver's name, and that the names given to things are in the file. **Save the file…** makes it. What is only open is not in it, nor what is in the recycle bin, nor what a newer version has added (both are said). Blocks with something of the game in them are left out unless somebody ticks them, too ([own-blocks.md](own-blocks.md) 8.4).
- The result is an ordinary **zip** file, `TMDS library 2026-12-22.zip`, uncompressed: `library.json` (the index of §7.4) and a folder
  `files`. So people can get at their files without us. The list in it has no dates and no fields that we don't know: a file that is passed on says no more than it has to.
- **Import** is **+ Add file**, or dropping the file. It is recognised by its first entry, `library.json`. Other zip files are refused as before.
- Import **adds**. What is already here is skipped, a taken name gets a number, nothing is replaced or deleted. Afterwards one message says
  how many things came back, how many were here already, and how many were left out and why. Saves in it are kept without asking again: that was the point of the file.
- **The box still decides.** With *Keep my game, saves, drives and settings* unticked, where nothing can be kept, and for a file on the command line, the things are only opened until the window is
  closed. Models and scripts are left out then, as only one can be open, and that is said.
- **It may come from a stranger**, so reading is strict (`library/bundle.rs`; the zip file itself: `tmds_core::plain_zip`, the same as for blocks). The file has to be laid out exactly as we write it: entries one behind the other without gaps or
  overlaps, nothing compressed, both headers of an entry the same, check values right, no name but `library.json` and `files/<sha1>`, each once. Anything else is
  refused as a whole, so a library that another program has packed anew is refused, too. At most 1,000 things and 256 MiB. The number is checked first, and nothing in it can become larger than the file itself.
- **A thing is what its bytes are**, not what the list says. Each goes through the same recognition as a dropped file, after its SHA-1 was compared. From the list come
  only its name (cleaned: 40 letters, nothing invisible, nothing that turns the direction of the text round) and a save's `source`. A library in a library, or anything unknown, is left out. No name in the zip is ever used as a path.
- **Forget everything** in the middle of an import ends it, and nothing comes in behind it.

### 5.2 Ghosts

- A **ghost file** of the game ([ghosts.md](../formats/ghosts.md)) is a kind of its own. It is kept like a save, by the same box, with **Don't keep it**. Ghosts that come together
  get one message. The whole file is kept, also what lies behind the game's part, which is not looked at: that is where our own block is (`docs/formats/studio-ghost.md`).
- *Your ghosts* lists them with name, finish time (or *not finished*), size, and, if the game is open, their race: *0:42.10 · fits Desert B2 · 31 KB*. Without *fits* it is sure. If its buttons
  were tried, the line says what came of it: *its buttons give exactly this drive*. **Watch** opens the race, puts the ghost there and plays it.
- **Which race** is told by the fingerprint of the track, if our block is behind the ghost ([studio-ghost.md](../formats/studio-ghost.md) §2.5), and nothing else counts then. Without one it is told by laps, checkpoints and the place where the car stands at the start, compared with the game's own gold ghosts (27 ms for all 90, once).
  Medal ghosts of one track begin less than 0.01 u apart, and other tracks with as many laps and checkpoints at least 1 u away, except for Stadium E4 and E5, which begin alike: both are named
  then, **Watch** asks which, and the answer is remembered (`on`, 7.4). A platform track or a puzzle has no ghosts of the game to compare with, so a drive there is known by its fingerprint alone. So is one on a track that somebody has built, among those in the open saves: *a track of your own in "My save"*. If none of them has it: *It was driven on a track that somebody has built. Open the save which has that track to watch it.* A drive on a solution of a puzzle is told from both by its `kind`, and if the solution is not here, the car's start says which puzzle it is: *It was driven on a solution of Puzzle B1 that isn't here. It can be watched as soon as that solution is in your library.* The list has the track's fingerprint, never its name ([more-tracks.md](more-tracks.md) 2). "Fits none of the game's races, platform tracks and puzzles" means a ghost without our block that is on none of the 90 races.
- **A ghost has no mark at its beginning**, so everything has to fit: version 4; at most 255 laps and checkpoints; times that the game's clock can show; every record exactly as the game would
  have written it, up to the size the header names; and a drive in it, which means at least 60 records, 30 of them with a movement, and a first one with a place on the map. A shorter drive, given up right after the start, is only told by our own block behind it: its mark, its length and its SHA-1 of the whole file have to be right.
  Zeros alone are valid records in which
  nothing happens, so a header and zeros pass the game's own check, but not this one. A ghost whose drive breaks off before the finish is refused as damaged.
- The format has no check value. A wrong byte in the middle can leave a ghost that is as good as any, with a car a little beside its way.
- **A ghost file that fits the open race** goes there at once. For another race there is **Watch**: nobody is taken away from a track unasked.

**Finished drives are stored by themselves** (`library/hunting.rs`, [hunting.md](hunting.md) 3), unless *Store finished drives* or the box is switched off. No message says so but the line under the finish; and as long as some can't be stored, one line in every view: *2 finished drives are only here: there is no room left on this device.* **Save them as a file** · **Empty the bin (38 MB)**.

**Kept drives** (`library/on_track.rs`). A drive that somebody keeps is a ghost like the others:

- It is stored at once, by the box and with the same words as a save, but under the picture and not in the bar above, so that it is said once. **Don't keep it** moves it to the recycle bin, and it stays on
  its track until the window is closed. **Keep it on this device** is there when the box is unticked.
- **One ghost, one truth.** Whatever is done in one place counts in the other: a new name, **Move to the bin** in the library and on the track, Ctrl+Z and **Bring it back**, as long as the person does it (§15.1). Moving it to the bin in the library is a step on
  the track; its **Undo** takes that step back if nothing was done since, and else brings the ghost back as a new one.
- **When its track is opened,** the newest five ghosts of it are there and shown. The others stay in the library, a line in the details says how many, and **Watch** brings one. Which ones were switched off is not remembered.
- **Names.** "Drive 7" goes on from the highest number that is in the library or on a track. Two ghosts may have one name.
- **Nothing goes for good unasked.** All drives that Ctrl+Z has taken away wait in the session, whatever track is open: *Drive 3 and Drive 2 were undone*, with **Bring them back** and **Let them go**. Those that were stored are in the recycle bin; that is said, and **OK** is in place of **Let them go**. Where no race is open, in other views and without the game a bar above says it. One that comes as a file, or in an
  exported library, is no longer undone. The message about ghosts that were
  moved to the bin is about the last action, and its **Undo** takes back that one. Those that were closed, in the library or on their track, have no other place: they wait together in one message with **Undo**, which only **OK** ends: another file or the dialog for one does not.
  Several removed at once, some kept and some only open, are one action: one message, and its **Undo** brings all of them back. If another action takes its place, or the others are deleted for good, those that were only open keep a message of their own.
- **With the game closed** the kept drives that are nowhere else wait for it, and the library shows them: **Keep it**, **Close**, **Move to the bin** and **Undo** there decide whether they come back with the game.
- **Warnings** name only drives that are stored nowhere, not even in the bin, and that nobody has saved as a file: open ones, undone ones, and those that wait for a closed game. They come before the page is left, before the desktop window
  closes, and before *Forget everything*. In a browser a download that has begun is no proof of a file, so there the warning stays.
- Another window: what is kept there comes here at the next look. What is moved to the bin there stays on the track here, and the line about it says so; what is deleted there stays as only open.

## 6. Privacy

### 6.1 Kept, and not kept

| | Kept |
|---|---|
| Game | yes, unless the box is unticked |
| Drives, and ghost files | yes, unless the box is unticked or **Don't keep it** is clicked. A drive holds its buttons, its paint and the day, and no name of anybody |
| Save | yes, unless the box is unticked or **Don't keep it** is clicked. As the whole file, because it is checked and read again by the same code. It holds player names and what is left of deleted tracks |
| Single file | only after **Keep it** |
| Name given to a thing | with the thing |
| The file's name, for §4.3 | only the first 16 digits of its SHA-1. Enough to recognise it, without a second name that nobody sees |
| Folder or path | never (later only with **Follow this file**) |
| Track or player names in the index | never |

**Whatever leaves the library goes into the recycle bin and stays on the device** until somebody deletes it there (§15). Then the bytes and the entry go at once, and so they do with *Forget everything*, **Forget** on the game, and **Don't keep it** in the
message that has just added a save. It is an ordinary deletion, not a secure one, and we don't claim more.

### 6.2 Where a name may appear

- On the Library page and the pages that list the same things (*Home*, *Tracks*, *Replays*, *Build*, [layout.md](layout.md)), as a heading in *Your tracks* and in the details of a track there, in the line above a single file, and on a button that acts on that thing (*Yes, update "My save"*). On the page of the recycle bin, and in the messages about moving, putting back and deleting; these are not logged as they are.
- **Never** in the log, on the terminal, in an error text, in an event for subscribers, or in the window's title.
- Commands that ask for the list get the names, because they asked. Their documentation says so.

### 6.3 The shared address

The site is at `hmatt1.github.io/tmds-toolkit`, and a browser's storage belongs to the whole of `hmatt1.github.io`
([MDN](https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria): quota and clearing "apply to an entire
origin, even if this origin is used to run several websites"). That is settled, and means:

- Every name starts with `tmds-toolkit`: one database, `tmds-toolkit.library`. Later caches start with `tmds-toolkit.` too.
- We open, read and delete by exact name. Never `localStorage.clear()`, `indexedDB.databases()`, or a loop over all caches.
- **Forget everything** means everything of ours. Our database is emptied. The empty one stays: deleting it could take along what another tab has just put there.
- The owner's other pages could read ours, and filling or clearing their storage affects ours. The page says it in one sentence (§8).
- `navigator.storage.persist()` and `estimate()` speak for the whole address, not for us alone. Another reason not to call the first by ourselves.

## 7. Storage

### 7.1 Web: IndexedDB or the origin private file system?

Measured on this project's Windows computer: 32 MiB of random bytes, median of five, browsers without a window, on the main thread, writes with
`durability: "strict"`. *Next visit* is a read after the browser was started again.

| | Chrome 159 | Edge 159 | Firefox 162 | Firefox, private |
|---|---|---|---|---|
| IndexedDB, `Blob`: write / read | 43 / 10 ms | 52 / 13 ms | 51 / 30 ms | 74 / 44 ms |
| IndexedDB, bytes: write / read | 46 / 18 ms | 49 / 19 ms | 130 / 97 ms | 166 / 120 ms |
| Private file system: write / read | 63 / 24 ms | 70 / 25 ms | 33 / 28 ms | **refused** (`SecurityError`) |
| Next visit: IndexedDB / file system | 15 / 35 ms | 12 / 38 ms | 33 / 39 ms | nothing left |
| Longest pause of the page, `Blob` | under 1 ms | 3 ms | 1 ms | 1 ms |
| SHA-1 by the browser (`crypto.subtle`) | 17 ms | 18 ms | 29 ms | 29 ms |

Safari could not be measured here. A [published benchmark](https://asset.plus/guides/opfs-vs-indexeddb-benchmark) found the file system 5 to 10 times
faster at *saving* 50 MB, but of many small records, not of one file; reading was level in Safari.

| | IndexedDB | Origin private file system |
|---|---|---|
| Index and bytes change together | **yes, in one transaction** | no: two files, so there are half-finished states |
| Private windows | work until closed | refused in Firefox (measured), and in others ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/StorageManager/getDirectory)) |
| Several tabs | transactions queue up | the last writer wins, or a lock ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/FileSystemFileHandle/createWritable)) |
| Writing without a worker | always there | since September 2025, Safari 26 (enough for us: WebGPU needs that, too) |
| Limits and clearing | the same | the same |

**IndexedDB, with the bytes as `Blob`.** The file system's advantage, writing and reading parts of large files, is one we don't need.

### 7.2 Limits and clearing

| | Room for one address | Clears by itself |
|---|---|---|
| Chrome, Edge | 60 % of the disk | when the device runs out of room, longest unused address first |
| Firefox | 10 % of the disk, at most 10 GiB | the same |
| Safari 17 and later | about 60 % of the disk | the same, and **after seven days of using Safari without a click or tap on the page** |

Sources: [MDN](https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria),
[WebKit on storage](https://webkit.org/blog/14403/updates-to-storage-policy/),
[WebKit on the seven days](https://webkit.org/tracking-prevention/). Room is no problem for 33 MB. The figure is no promise either: a full disk still refuses.

- **`persist()`** asks the browser to spare us. Chrome decides silently, by bookmarks, notifications and how much the page is used
  ([web.dev](https://web.dev/articles/persistent-storage)); it said no in our test on a fresh profile. Firefox asks the user. Safari goes by whether the page is
  on the Home Screen, among other things.
  So we never rely on it and never ask unprompted. The button in *Where are my files* does, and says what came of it.
- A page on Safari's Home Screen is exempt from the seven days but has **its own storage**: the game has to be added there once more.
- Clearing by the browser is rare according to Chrome's team (web.dev, same page), and costs the user two actions. That is why export is a
  button and not a reminder.

**What "stored" means in a browser: it is on the disk,** as far as a browser can say that. We ask it to wait for the disk before it says so (`durability: "strict"`), as **Move to the bin**, **Put back** and **Undo** write the bytes anew under another name and delete the old ones in the same change: otherwise a power
cut within the next seconds could take an older drive or save with it, and not only the newest. What was half on the disk all the same is noticed by its SHA-1, and said to be damaged. On the desktop a file is on the disk before anything is said, too (7.3).

**Chrome's and Edge's storage can stop for good.** Seen in the tests (`store.html`), in Chrome in up to one of four visits and in Edge in one of twenty, more or fewer with how busy the computer is; in those visits never in Firefox. Always at the same place. (On a computer that was nearly full, Firefox did not answer either, in 6 of 10 visits: there it was the opening of a database after it had been deleted. That has not been looked into.) Measured in December 2026:

- A page was closed in the middle of writing a file, some time later the database was deleted under the open page and made again, and then a file is stored. All requests of that transaction are answered, `complete` and `abort` never come, and `abort()` is refused (`InvalidStateError`): the browser is
  writing already, and does not come to an end.
- **From then on nothing at this address gets an answer:** no new connection, no other database, no other tab, and not after a reload either. It works again as soon as the whole browser was closed and opened (each time that was tried).
- **The pages that are closed in the middle are what it takes:** without them it hung in none of 45 visits in Chrome and none of 40 in Edge.
- **How we store makes no difference.** `strict` hung in 24 of 90 visits in Chrome and 8 of 90 in Edge, `relaxed` in 23 and 4; without any word about it it hangs as well. Nor does it help to pause before storing, not to empty the database before, or to ask for the databases' names instead of making one to see whether there is one.
  A first count had none of 100 without `strict`. That was chance and timing: it needs many visits, side by side and on a quiet computer.
- The same steps without any of our code have not brought it about in some thousand rounds, so there is no small page for a report to the browser's makers yet.

So nobody waits for ever (`in_time` in `web.rs`). What gets no answer is taken back if that is still possible, counts as not stored, and is tried again on the usual occasions, each time with a new connection; one that opens too late is closed. If the first try was done after all, the next one finds it: the same bytes
are never on the list twice. The line says what helps, and that a reload does not. A finished drive that only waits for the storage is in `localStorage` when the browser is closed ([hunting.md](hunting.md) 3.1), and the next visit stores it.

### 7.3 Desktop: a copy in our folder

| System | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\tmds-toolkit\library` (not `Roaming`: 32 MB should not travel with a company profile) |
| macOS | `~/Library/Application Support/tmds-toolkit/library` |
| Linux | `$XDG_DATA_HOME/tmds-toolkit/library`, else `~/.local/share/…`, for the user only (0700) |

- **A copy, not the path.** A path breaks when the file is moved or its drive is away, and it often contains the user's name. A copy costs 32 MB and gives
  desktop and web the same behaviour.
- `TMDS_LIBRARY_DIR` chooses another place, for tests and portable use. The library is in a folder of its own there, `tmds-toolkit-library`: the chosen one may
  hold anything, even files named after their contents, as ours are. Files on the command line are opened for this run and never kept.
- **Interrupted writes:** first the bytes, into a new file that is flushed and then renamed (`save.rs` already does exactly this); then the index in
  the same way. [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) replaces the old one in one go. Deleting goes the other way round: first the index,
  which lists the file under `gone` from then on, then the bytes, then the index without `gone`. So the next start can finish what was
  interrupted, or what another program held open. A file that the index doesn't know at all comes from an interrupted *Keep*, and is removed
  if its name is the SHA-1 of its contents. Moving to the bin and back is in §15.3.
- **Whose folder it is** says a small text file in it, `tmds-toolkit.txt`, which comes first and tells people what the folder is. Without it, only a valid index of
  ours proves the same. In any other folder that is not empty nothing is read, written or removed, and storage counts as refused. A lost index is
  built again only where that text is.
- **Only what is ours is removed:** files the index names, files in `files` that are named after their own contents, and our own half-written ones. The last
  two only with a real lock: some network folders have none, and another window may be in the middle of something.
- **Forget everything** also removes what has a hash for a name in `files` and is on no list, whatever is in it: it is most likely something of ours that was damaged, and can hold names. Nothing else does that. One that another program holds open is written down under `gone`, and the next start removes it.
- Files and folders are for this user only (0600 and 0700 on Unix).
- **Several windows:** every change takes a lock on `library.lock` ([`File::lock`](https://doc.rust-lang.org/std/fs/struct.File.html#method.lock), in Rust since
  1.89; we use 1.99), reads the index again, changes it and writes it. The lock file is empty and stays after *Forget everything*: if it were
  removed while another window waits for it, two windows could hold "the" lock at once. A window that waits longer than 5 s gives up and says so.

### 7.4 The index

The same JSON on both sides, as `library.json` or as one record in the database:

```json
{ "format": "tmds-library", "version": 1, "generation": 17, "next": 4,
  "items": [
    { "id": "game1", "kind": "game", "name": "TrackMania DS (USA)", "file": "cb3d…f1ade", "len": 33554432, "added": 1797997000 },
    { "id": "s2", "kind": "save", "name": "My save", "file": "77e0…12ab", "len": 65536, "added": 1797997100,
      "updated": 1797999000, "source": "a41f09c2d3e4b566" } ] }
```

- **`file`** is the SHA-1 of the bytes, and also the name they are stored under (`files/<sha1>`). The same bytes are never stored twice, and a stored file never
  changes. SHA-1 finds damage here; it is no protection against an attacker.
- **`source`**: the first 16 digits of the SHA-1 of the file's name (§6.1). **`updated`**: when a newer version came.
- **`id`** is never used again, but after *Forget everything* they begin anew. Windows therefore compare `added` as well. Commands use it, so renaming breaks nothing. The letters are those of [session.md](session.md): `s` for a save, `f` for
  a single file; `gf` for a ghost file, since `g1` is a ghost of an open project; and `game`, since there is one.
- **`gone`** (only while it is not empty): files that are forgotten and still have to be removed (§7.3).
- **`tries`** (only if there are some): how often the person has begun on each track, `{ "sta/practice/0": 137 }` ([hunting.md](hunting.md) 6.2). A change only ever adds to it. Older versions leave it as it is, *Forget everything* takes it along, and an exported library does not have it.
- **`generation`** goes up with each change, and is never below the clock in milliseconds, so that an index made anew is not taken for an old one. Windows and tabs compare it when they get the focus, and read the index again. No messages between
  tabs are needed.
- **`pack`** is the kind of a `.ghostpack`, the tries of a training ([crowds.md](crowds.md)), with ids like `pf4`. The field `pack` says how many tries it has and how many have finished, and `on` its track, if that is one of the game's: both are read from the file whenever it comes in. One can have 8 MB, all together 64, with those in the bin; blocks have as much for themselves. Versions that don't know it leave it alone and say that there is something they can't show. One that has made the list anew files it under `other`, and this version finds it there (`Edit::RecognisePack`).
- **`track`** is the kind of a track that is built here, with ids like `tf4` ([track-builder.md](track-builder.md) 4.2). Its `name` here is only what it is, like *A Stadium track, 12 blocks*: the name somebody has given it is in its file. It is the one thing that changes while it is kept: `Edit::Rewrite` stores the new bytes, then the list, and then the old bytes go, all under the same id. If another window has changed it meanwhile, that is refused (`Changed`), and both are kept. Versions that don't know it leave it alone; one that somebody opens there is filed under `other`, and this version finds it there.
- **`ghost`** (only for ghosts): finish time, laps, checkpoints, where the car starts, the fingerprint of its track if it has one (`track`), and on a platform track its retries (`retries`), which decide there what the best one is: so the page need not read them all; and by which rules it was driven (`kind`: `race`, `platform`, `puzzle`), since a race that somebody has built can have a puzzle's fingerprint ([more-tracks.md](more-tracks.md) 3.7). It is read from the file again whenever that comes in. Fields in it that a version does not know stay, from 2026-12-24 on. Versions before that drop them, and with them `retries`: where a
  drive on a platform track has none on the list, its file is read once, and the list gets them back (`Edit::Know`, which brings back how it was driven, by which rules and on which blocks as well, and `given_away`: a drive with `track` and without `kind` is read once for that). If that can't be stored, it waits until something else has changed the list.
- **`on`** (only for ghosts): the race it was driven on (`sta/extreme/4`), or that somebody has said it is of. It only decides between races that fit. On a track that is built here it is that one's name, and on a solution of a puzzle `puz/easy/0/` with the solution's fingerprint: that also says which puzzle it was once the solution has been changed. Versions that don't know such a name leave it as it is.
- **`given_away`** in `ghost` (only for a drive on a solution of a puzzle): its file has the solution's layout, so that it can always be watched, and this is the SHA-1 of the same file without, as it leaves the library ([hunting.md](hunting.md) 3.2). An exported library has neither. If a version that doesn't know it has dropped it, the file is read once in each visit.
- **`look`** (only for ghosts, and only if somebody has chosen anything): paint, colour, how solid, name tag, start, tags, lock, and whether its line is shown and its one colour ([ghost-list.md](ghost-list.md) 5). Each field is checked by itself when it is
  used, and what a newer version has written there stays. An exported library does not have it.
- **`from`** (only for ghosts): `drive` if the person has driven it here, `file` if somebody has added it, `program` if a program has made it. Without it nobody knows: so it is with everything that was kept before there was this. `asked`: somebody was asked, and wants to say it one by one (a version before this one leaves it as it is). **Mine** on a ghost's card changes it. An exported library has it, too; whoever adds one is asked once for the whole file whose the drives in it are (`hunting.md` 6.1); until that is answered they are `asked`.
- **`by_itself`** (only for ghosts): `true` as long as nobody has done anything with a drive that was stored by itself. Only those go when somebody makes room, and all solutions of one puzzle count as one track then ([hunting.md](hunting.md) 3.2). In `ghost`, **`going`** is part 3 of the ghost's file: why it was not driven in one go, 0 if it was. Without it the file does not say, or an older version has written the list.
- **`bin`** (only for things in the recycle bin, whose kind begins with `deleted_`): §15.2. **`put_back`**: when something came out of it.
- **Kinds** later: `project`. Kinds and fields that this version doesn't know are kept as they are and not shown. At most 1,000 things are kept, and 5,000 with those in the bin (§15.5). Drives that are stored by themselves stop at 950 things that are no tracks ([hunting.md](hunting.md) 3.1).
- **Settings** are a record of their own (`settings.json`, or the entry `settings` beside the list), so that a damaged setting never costs a file. In it:
  - **`keep`**, whether anything is kept, written when somebody changes the box. It says nothing of anybody, so it is stored even if nothing else is, and outlives *Forget everything*: on a shared computer the box stays unticked. As long as it is
    not known, or if it is damaged, nothing is kept without a click.
  - **What somebody has chosen for themselves,** whatever game is open: `sound { on, volume }`, `tracks { markers, language, … }` and so on. All of them, and what does not stay, are in 7.6. Only what is not as usual is there.
  - **With the box unticked none of it is stored.** It says nothing that is secret, but on a shared computer the next person wants their own, and nobody wants to be remembered there by halves. The box names the settings. Unticking it takes out what was there; in the window it counts until that is closed, and ticking the box again stores it. *Forget everything* sets everything back, in other windows as soon as they are looked at.
  - **Each choice is read by itself** and has to pass the command that sets it; one that does not is as usual, without a word. Width and its unit go together, and so do the part that is shown and its seconds.
  - **Only what has changed is written,** field by field. So what a newer version has put there stays, also a value that this one does not understand, until somebody chooses that very thing. Two windows that change two things keep both.
  - If storing fails, nothing is said (3.3).
  - An older version, which knows `keys` and `smooth`, leaves the rest as it is. It stores those two whatever the box says; what it has stored so is read once, and goes with the next change of the box.
    When somebody unticks the box there, it leaves everything else behind: with the box unticked only `keys` and `smooth` count, and the rest is removed at the next start.
- **What every later version has to keep to,** as soon as there are downloads: the first archive is the oldest version for ever, and somebody may start it beside a newer one, on the same library. It removes files in `files` that are named after their own contents and
  are on no list that it knows (7.3). So **whatever a later version stores there has to be in `items`**, under a kind of its own if need be, as those are left alone; **or `version` goes up**, and then an older one touches nothing at all. A second list beside `items` would cost people their files.
- **Newer `version`:** we read nothing and change nothing, and ask for a reload (web) or an update (desktop). Older ones are converted when read.
- **Unreadable index,** or none although there are files: built again from the stored files, which are recognised by their contents. If one of them can't be read just then, no
  index is made, and the page offers **Try again**: without it that file would be missing for good, and on the desktop tidied away. Only the names are lost, and that is said. In a browser the files
  are read first; then one transaction looks whether the index is still damaged and the files are the same, and writes it.
- **Two tabs, two versions of the site:** the database is opened for each job and closed again, so an older tab never blocks a newer one that wants
  to change its form. The older tab then finds a newer version, leaves it alone, and asks for a reload.

### 7.5 Checks when loading

Length and SHA-1 before anything is parsed, each time a file is opened from storage; then the same recognition as for a dropped file. The game is read
at the start, then the saves; a single file when it is wanted.

**Start with the game remembered:**

| | Desktop, six starts | Web, Chrome and Edge, two visits each |
|---|---|---|
| Ready: wgpu / the page has read the index | 540 to 660 ms | 337 to 359 ms |
| **The game is open** | **580 to 730 ms** | **375 to 397 ms** |
| Of that, reading, checking and opening the game | 34 to 50 ms | 32 to 34 ms |
| The first save is open | 600 to 740 ms | 482 to 504 ms |

Counted from the start of the program, or from when the page began to load, on the same computer, so without the download of the page. The
browsers ran without a window and were started again before each visit. With other work on the computer, Chrome once took up to 664 ms. That is small enough to check everything every time.

### 7.6 What stays

Everything that somebody chooses is as it was the next time, unless there is a reason against it. It is stored with the settings (7.4), so with the box unticked nothing of it is, and the box says so. **Usual settings** on the Library page sets all of it back, with **Undo**; where
somebody was (the open view and track, the window) stays then.

Each view has one function, `choices`, with one line for each choice; the session has `tmds_session::choices`. What is stored has the names of this table: `tracks.markers` is `markers` in the object `tracks`. A change is written 0.4 seconds after the last one, not while a mouse button
is down, and on the desktop also when the window is closed. `stays_tests.rs` counts the checkboxes, sliders and lists of choices in every file, and fails until a new one has been decided on; another test compares this table with what the views tell.

| Choice | Name | Stays? |
|---|---|---|
| **Everywhere** | | |
| The open view | `app.view` | yes. The app begins on *Home*, and *Go on* there leads to it ([layout.md](layout.md)) |
| The open place; on *Tracks* and *Replays* which are listed, and what is searched for | | no: a list that begins with a filter from last week hides what somebody looks for |
| The window's size, and whether it fills the screen (desktop) | `window.size`, `window.maximized` | yes |
| The window's place (desktop) | `window.place` | yes, if it was on the main screen. Of another one the app cannot tell whether it is still there, and a window that nobody can see is worse than one in the usual place |
| List and Details | `tracks.list`, `tracks.details`, `blocks.list`, `blocks.details`, `cars.list`, `cars.details`, `pictures.list`, `pictures.details`, `sounds.list`, `sounds.details`, `texts.details` | yes, as they are where both fit beside the picture. On a phone one is opened for a moment |
| How wide a panel is, which sections are unfolded ("More options"), how far a list is scrolled | | no: it goes with what is shown just now |
| Let programs join (desktop) | | no: it is off at each start, so that nobody is let in by a choice of long ago. Nor does anything stay that a program has chosen, until the person chooses it ([scripting.md](scripting.md) 8.1) |
| Where programs that have joined may save videos (desktop) | `programs.videos` | yes, but it counts only while joining is on. It is a permission and no taste: *Usual settings* leaves it, and another open window does not take it over. *Forget everything* takes it away ([scripting.md](scripting.md) 8.7) |
| **Tracks and ghosts** | | |
| The open track | `tracks.track` | yes, a built-in one. One of your own out of a save depends on that, and it may be gone |
| The track in the track builder, if the app is closed while somebody builds | `tracks.built` | yes, by its random id: the next time they go on there. Whoever has left the builder before finds the open track |
| The language of the names | `tracks.language` | yes |
| The time of day | `tracks.time_of_day` | yes, for every track, once it is another than the track's own. Choosing the track's own time again lets every track have its own |
| The camera | `tracks.camera` | yes, one that somebody has picked. Without that, a track opens in the overview, and Play goes behind the car |
| Which of the game's cameras goes with the car: near, on board, far | `camera.which` | yes |
| What it does by itself while one drives, and while one watches: loops, jumps, boost pads, the finish, reversing | `camera.driving.*`, `camera.watching.*` | yes |
| How the camera behind the car is turned | `camera.yaw_deg`, `camera.pitch_deg`, `camera.distance` | yes |
| How the camera above the car is turned | `tracks.above_*` | yes |
| How the overview is turned, where somebody has flown to | | no: every track is framed anew when it is opened |
| That somebody has dragged in the picture, which ends the help written there | | no: it is said once in every visit |
| How fast one flies | `tracks.fly_speed` | yes |
| Start, checkpoints, finish; Building grid; Collision shapes; Show lines through the track; Outline every polygon | `tracks.markers`, `tracks.grid`, `tracks.collision`, `tracks.lines_on_top`, `tracks.outlines` | yes |
| Distance haze, for each camera; Moving clouds | `tracks.haze_*`, `tracks.moving_clouds` | yes |
| The balloon's picture | | no: the game picks one at random, and on some tracks it decides what a car drives into |
| Detailed cars; Hide ghosts that overlap; Names over the ghosts | `tracks.detailed_cars`, `tracks.hide_overlaps`, `tracks.names` | yes |
| Remind me of the keys after a crash | `tracks.drive_hints` | yes |
| In the track builder: Follow the road | `tracks.build_follow` | yes |
| What somebody has done there once, so that its hint goes | `tracks.build_knows_*` | yes: a hint that comes back is in the way |
| Its list (Fits here, All blocks, one kind, Only blocks in use), the search, the block in the hand, the camera | | no: that is what somebody is doing |
| In the block editor: at which height the block stands, how far points take their neighbours along, the tool and the ground that is painted next, the trial car whose place somebody takes | | no: that belongs to the block they are at ([block-editor.md](block-editor.md)) |
| One's own solution, in the list below its puzzle | `tracks.built` | yes: it opens something, as a track does: what was open last comes back, also in the builder |
| Store finished drives | `tracks.store_finished` | yes |
| Gas by itself, for whoever drives with fingers | `tracks.gas_by_itself` | yes |
| Fewer pixels when it is slow | `tracks.fewer_pixels` | yes. Whether it is slow is found out anew each time |
| A short countdown after a restart | `tracks.short_countdown` | yes |
| Which medals' ghosts are shown | `medals.*` | yes |
| Whom one races: my best, gold or nobody | `tracks.race` | yes. A followed ghost of somebody else's is raced besides, but not kept in mind |
| Mine, on the card of a ghost | | yes, but with the ghost: `from` in the list (7.4) |
| The medal that is compared with | `tracks.against` | yes. A ghost of one's own is another one on every track |
| The ghost that is followed | | no: it is one of this race. Which one it is to be at first comes with hunting a track |
| The gaps in race time, or on the timeline | `tracks.gaps_on_timeline` | yes |
| The page beside the picture: Track or Ghosts | `tracks.page` | yes, as the panel itself |
| How the list of ghosts is sorted and grouped | `tracks.ghost_sort`, `tracks.ghost_groups` | yes. **Find and sort** is unfolded then, so that nobody wonders about the order |
| What somebody has looked for in the list (a part of a name, a kind, a tag); Select several; who is selected; the parts of the card below the list; As a table | | no: a search that stays would hide ghosts, and the rest is what somebody is doing |
| Paint, colour, strength, name and line of a ghost of one's own | | yes, but with the ghost: they are kept with it in the library, not here. Those of a medal are the project's, and end with the game: the page says so |
| Which of one's own ghosts are shown | | no: the newest five of a track are, or the one that is watched |
| The speed of playback; Smoother picture; Begin with the countdown | `speed`, `smooth`, `countdown` | yes |
| Playing, the moment that is shown, a drive, a stretch or tool of the editor, an open card or question | | no: that is what somebody is doing, not how they like it |
| The keys for driving | `keys.*` | yes |
| What is printed on them, where that is another letter than on an American keyboard | `keyboard.printed` | yes: no system tells before a key is pressed. *Usual settings* leaves it, as it is no choice |
| That somebody has been told once that the page can be installed | `app.install_told` | yes, so that it is never said again. *Usual settings* leaves it |
| The version whose news somebody has seen on *Home* | `app.news_seen` | yes, so that the line is there in one visit only. A newcomer has it from the start. *Usual settings* leaves it |
| Sound, how loud, which sounds, the music among them, signs and lamps, what is seen (the race display, fades, sky, smoke, lights), and whose | `sound.*`, `effects.*` | yes. Nothing is heard before the first click. Whoever had only signals or no sound before there was music has none ([sound.md](sound.md)) |
| Which side of the card Sound is open: Hear or See | | no: it goes with an open card |
| How the lines and trails of all ghosts look | `lines.*` | yes. A line and a trail each have their own thickness and strength (`lines.width`, `lines.trail_width` and so on), and `next_s` and `trail_s` their own length, whichever is shown: `lines.get` tells only those in use |
| Save as video: size, pictures a second, quality, sound, the music in it, and what over the picture is in it | `tracks.video_*` | yes. The music only if it was chosen otherwise there than for listening |
| Which part of the race the video has, its speed, the countdown in it, numbered pictures instead | | no: that is about one video |
| Save as 3D model, in every view: the light, the collision shape, the simple models, the landscape | | no, only until the app is closed: with a choice from weeks ago somebody would get a dark file, and not know why |
| An opened `.glb`: a car for its size, leave its colours as they are | | no: they belong to that file, which isn't kept either |
| A changed block on the track, and whether it or the game's is shown | | no: the file isn't kept either |
| The physics lab: whether it is open, and what it draws into the picture | `physics.*` | yes. On a phone there is no room for it, and it stays as it was chosen elsewhere |
| Whether its parts, its formulas and *How the car feels the track* are unfolded | `tracks.physics_*` | yes: whoever wants them wants them for every step |
| How the line of one ghost looks | | no: it is the project's |
| What the colours of a training stand for, its driven lines, and how many of its tries are shown | `crowds.colour`, `crowds.lines`, `crowds.most` | yes, for the next training that is opened; one that is open stays as it is. *All* of a small training is as usual, or a large one would show only so few |
| From where to where in a training its tries are; whether a training is shown; whose card is open | | no: that is about one training, and in the next one it would hide tries without anybody knowing why |
| **Blocks** | | |
| All blocks or Folders; the environment; the language | `blocks.browse`, `blocks.environment`, `blocks.language` | yes |
| The space it takes, collision shape, checkpoint line; lines through the block | `blocks.space`, `blocks.collision`, `blocks.triggers`, `blocks.lines_on_top` | yes |
| The light; what the picture shows; outlines | `blocks.light`, `blocks.picture`, `blocks.outlines` | yes |
| The block, its form and turn, Simple model, the search | | no: that is what is looked at |
| **Cars** | | |
| The car, its skin, and how it is shown | `cars.car`, `cars.skin`, `cars.look` | yes |
| Turn slowly; Ground and shadow; Stand and mirror image; Outline every polygon | `cars.turning`, `cars.ground`, `cars.stand`, `cars.outlines` | yes |
| Light as in a race, for the looks of a race and for the others | `cars.race_light_*` | yes |
| Move its parts | | no: that is trying something out |
| **Pictures** | | |
| The ground behind a picture | `pictures.background` | yes |
| Write a text: font, place, colour, broken lines | `pictures.text_*` | yes |
| The text that was typed | | no: it can be personal |
| The group, the picture, its screen, part and colours | | no: that is what is looked at |
| **Texts** | | |
| The languages of the table, and the two on a phone | `texts.languages`, `texts.first`, `texts.second` | yes |
| The search | | no: it can be personal, and it would hide texts |
| **Sounds** | | |
| The chosen sound or piece of music | | no: the list begins at its top |
| Repeat | | no: each sound begins as the game plays it. Music always goes on |
| **Game files and single files** | | |
| The file, its tab, the model's light, picture, outlines, side panel, switched-off materials, the size of its textures | | no: a model opens as the game shows it, and what is chosen is about this one |
| **Library** | | |
| The box | `keep` | yes, also after *Forget everything* |
| What is to be exported | | no: that is asked every time |
| Which part of a track of Nations Forever that is too large | | no: it belongs to that one file |
| What goes along with a track for a friend: its name, who has built it, drives, blocks, and what its blocks are called | | no: nothing of the person goes along because they have once said so for another file |
| *Into the real game*: which block all of a kind become, whether a track of the same name is replaced, and the save | | no: it belongs to this one track and this one copy |
| *Blocks with something of the game in them*, for an export | | no, like *The game, too*: nobody is to pass them on by accident, because of a tick from weeks ago |

What the command line asks for (`--view`, `--select`, `--ghosts`, `--time`) is for this one start: it is stored only when somebody changes it.

## 8. Words

One sentence says what happened, a second what it means or what to do. "Game", not "ROM"; "keep", not "store". *Forgotten* and *deleted* are only said when it is gone; the words of the recycle bin are in §15.6.

| When | Text | Buttons |
|---|---|---|
| Start | **Add your game…** · or drop the file anywhere on this page · ☑ Keep my game, saves, drives and settings for next time · Untick this on a shared computer. · You need the game file of TrackMania DS (USA). It usually ends in .nds. Everything stays on this device: nothing is uploaded. | |
| Files gone | Browsers sometimes clear what pages have kept. Add your game and your saves again, or a library that you have exported: the button above takes all of them. | |
| Game added | Your game is ready. It is stored in this browser and opens by itself next time. *(Desktop: on this computer)* | OK |
| …not kept | Your game is ready. It is open until you close this tab. | Keep it · OK |
| Save added | Your save is open, and stored on this device. It holds player names; anyone who uses this browser can see it. *(Desktop: this computer account)* | Don't keep it · OK |
| …several | Your 3 saves are open, and stored on this device. They hold player names; anyone who uses this browser can see them. | Don't keep them · OK |
| …with the box unticked | Your save is open until you close this tab. | Keep it · OK |
| Don't keep it, in the message that has just added it | Your save is no longer stored. It is open until you close this tab. | Keep it · OK |
| …later | Your save is in the recycle bin, and open until you close this tab. It holds player names there, too. | Keep it · OK |
| …a ghost | Your ghost is in the recycle bin now. It is open until you close this tab. | Keep it · OK |
| Save without the game | **Now add your game** · Your tracks are built from the blocks in it. | Add your game… |
| Save updated | Your save was updated: 2 new tracks, 1 is different, 1 is gone. The version before it is in the recycle bin, with its player names. | Undo · OK |
| …with the box unticked | … The new one is stored on this device, as the old one was. | Undo · Don't keep it · OK |
| …only open | Your save was updated: 1 new track. | Undo · OK |
| …undone | Your save is as it was before. The newer version is in the recycle bin. | OK |
| …too late | This can't be undone any more: another window has changed the save since. | OK |
| …by another window | Another window has added a newer version of your save. | OK |
| …without room | There is no room to keep the newer version of your save. It is open beside the old one until you close this tab. | Open the library · OK |
| Single file kept | This file is stored. You find it again on the page Library. | OK |
| Unsure | Is this a newer version of a save you have? 1 track is the same, 6 are different. | Yes, update "My save" · No, it's another one |
| Already here | You already have this file. | OK |
| Another version of the game | This isn't the right game file. The toolkit works with TrackMania DS (USA) only, not with other versions or changed copies. | Which file do I need? · OK |
| Packed | This file is packed (zip). Unpack it first, then add the file that is inside. | OK |
| Something else | The toolkit can't open this file. It takes your game, saves and ghosts of it, and single models and scripts from it. It also takes 3D models as .glb files, blocks as .tmdsblock files, and tracks as .tmdstrack files or, from TrackMania Nations Forever, as .Challenge.Gbx files. | OK |
| A track from a friend (`.tmdstrack`) | its page opens, with **Open this track** ([track-builder.md](track-builder.md) 4.6) | |
| The same, from a newer version | This track was made with a newer version of TMDS Studio, which this one can't read. | OK |
| A 3D model in another form (`.blend`, `.obj`, `.fbx` and others) | The toolkit takes 3D models as .glb files. Open this one in Blender, and save it there with File, Export, glTF 2.0. | OK |
| Refused | Your browser doesn't let this page keep files. Everything works until you close this tab. Its privacy settings may be the reason. | |
| Full | There is no room to keep this file on this device. You can use it until you close this tab. | Open the library · OK |
| Damaged | This file was damaged while it was stored. Delete it, or add it again. *(The game: Forget it, …)* | Delete for good… |
| Not readable now | Your game couldn't be opened just now. | Try again · OK |
| In use | What you have stored can't be read just now. Another window or program may be using it. | Try again |
| In use, in a browser | What you have stored can't be read just now: your browser's storage doesn't answer. If trying again doesn't help, close the whole browser and open it again. Loading the page again is not enough. | Try again |
| No answer | This browser's storage doesn't answer, so nothing can be stored now. Everything works until you close this tab. If it stays so, save what you need as files, close the whole browser and open it again: loading the page again is not enough. | OK |
| Not wholly deleted | It is deleted from your library, but the copy is still on this device, because another program is using it. The toolkit removes it as soon as it can. *(Or the other reasons: changed by another window, no room at all, library in use, not allowed.)* | Open the library · OK |
| Forgotten, the game | Forgotten. Your own file is still where it was. | Undo · OK |
| Closed, a ghost | Closed. It was not stored. *(Several: 2 ghosts are closed. They were not stored.)* | Undo · OK |
| Forget everything | Forget the game, 1 save and 1 file, delete 2 ghosts in the recycle bin for good, and close everything? *(With kept ghosts also: Drives that you have not saved as files are gone for good then.)* | Yes, forget everything · Keep them |
| Ghost added | Your ghost is stored on this device. It fits Stadium A1. *(Or: It was driven on Stadium A1. Or: It fits Stadium E4 or Stadium E5.)* | Don't keep it · Watch · Open the library · OK |
| …several | Your 3 ghosts are stored on this device. | Don't keep them · Open the library · OK |
| …not kept | Your ghost is open until you close this tab. It fits Stadium A1. | Keep it · Watch · OK |
| …which one | This ghost fits more than one track: they begin alike. On which one was it driven? | Stadium E4 · Stadium E5 · OK |
| Drive kept | **Drive 1 is stored on this device.** You find it on this track the next time, and in the library. *(In a browser also: But your browser may clear what it keeps: save a drive that you care about as a file.)* *(Under the picture)* | Watch · Drive again · Save as a file · Don't keep it · OK |
| …undone | **Drive 3 and Drive 2 were undone.** In the recycle bin. *(Under the picture. With the track, if it is another one)* | Bring them back · OK |
| …undone, never stored | **Drive 3 was undone.** | Bring it back · Let it go |
| …the window closes | Drive 1 is not stored on this device. It goes for good. *(Desktop; a browser asks in its own words)* | Close anyway · OK |
| …not kept | **Drive 1 is a ghost now, and not stored on this device.** It stays until you close this page. Save it as a file: "Add file" opens it again. | Watch · Drive again · Save as a file · Keep it on this device · OK |
| Half a ghost | This ghost is damaged: its drive breaks off in the middle. | OK |
| Exported | Saved as TMDS library 2026-12-22.zip. It has your saves in it, with the player names: give it only to people who may see them. | OK |
| Imported | Your library is back: the game, 2 saves and 1 file. Saves hold player names; anyone who uses this browser can see them. | Open the library · OK |
| …into one that has something | Added from the library: 1 save and 1 ghost. 2 things were here already. | Open the library · OK |
| …nothing new | Nothing new is in this library. 4 things were here already. | Open the library · OK |
| …not to be kept | Out of the library: 2 saves and 1 ghost. Open until you close this tab. | Open the library · OK |
| …not all of it | … 1 thing was left out: damaged, or unknown to this version of the toolkit. *(Or: more than 20 saves; no room; nowhere to keep a model.)* | Open the library · OK |
| …not at all | This library can't be read. It is damaged, or another program has packed it anew: take the file as the toolkit made it. *(Or: made by a newer version; too many things.)* | OK |
| Stopped | This page stopped the last time, soon after it had opened what you were looking at. So "Go on" leads to the first track now. *(Desktop: The toolkit stopped …)* | OK |
| Newer library | Your library was last used by a newer version of the toolkit. Reload this page to use it. | Reload |

**Where are my files, and for how long?** In this browser's own storage, on this device. Nothing is uploaded, and your original files are never changed. Saves hold player names and what is
left of deleted tracks.
Your browser may clear that storage: when the device runs out of room, when you clear your browsing data, in Safari after a week without a visit, and in
a private window when you close it. So keep your original files, or export your library. A drive that you have made here has no original elsewhere: save the drives that you care about as files. The other pages at hmatt1.github.io, by the same author, share
this storage and could technically read it. **Ask my browser to keep them** · The answer counts for all pages at hmatt1.github.io, not only for this one.

## 9. Commands

Form and names are those of the session (M11): [session.md](session.md) and [commands.md](commands.md), whose kinds and marks are used here
(V at once, J job, Q query, ⚠ deletes for good). None of these is part of a project's undo: undoing a camera move must never bring back a
forgotten save.

| Command | Kind | Takes | Gives |
|---|---|---|---|
| `files.open` | J | `from`; `keep`: `yes`, `no`; `replaces`: an id, or `none` | `file` (its id), `kind`, and what was done: `opened`, `kept`, `updated`, `already_here`, or `question` with the possible ids |
| `files.close` | V | `file` | only what is open now; something kept stays kept |
| `files.list` | Q | | what is open |
| `library.list` | Q | | the items with id, kind, name, size, dates, damaged or not; and `storage`: `works`, `refused`, `full` or `newer`, bytes, *browser* or *folder* (never the path), whether the browser promised to keep it |
| `library.keep` | J | `file` | the lasting id |
| `library.rename` | J | `item`, `name` | the name as it was accepted |
| `library.replace` | J ⚠ | `item`, `from` | how many tracks are new, changed, gone |
| `library.forget` | J ⚠ | `items` or `"everything"` | what was, or would be, forgotten, and its size |
| `library.undo` | J | | takes back the last replace or forget of this window |
| `library.export`, `library.import` | J ⚠ | `to`, `saves`, `game` / `from` | size and number of items / what was added and skipped |

- **Taken over from M11:** `files.open` and `files.close` in place of our `library.add`, `library.open` and `library.close`, so that there is one way
  to open a file, whether it is kept or not (`from: { "stored": "s2" }` opens a kept one); `items` or `"everything"` for forgetting; and the state of the storage
  as part of `library.list` in place of a `library.status`.
- **Where ours is better, and M11 should follow:**
  - `library.rename` and `library.forget` are **jobs**, not view commands. They wait for a disk or a database, and can fail there; a view
    command takes effect at once.
  - `files.open` needs `keep`, which replaces the box, and `replaces`. Without the second one, a script could meet the question whether a save is a
    newer version, which only a person can answer. An answer of `question` is no error; with `replaces` there is never one.
  - `library.undo` is missing there. Without it, the page's **Undo** would be a button that no command can press.
- **Event** `library.changed`: the generation and ids, no names.
- **Errors** are M11's kinds, with our reason in `why`:

| `kind` | `why` |
|---|---|
| `refused_file` | `not_recognised`, `wrong_game`, `packed`, `damaged` |
| `too_large` | |
| `not_found` | no such item |
| `unavailable` | `storage_refused`, `newer_version` |
| `busy` | another window holds the library, longer than 5 s |
| `conflict` | another window has changed the item since |
| `failed` | `storage_full`, `cannot_read`, `not_removed` (forgotten, but a copy could not be removed yet) |

  A script has to tell a full disk from a lost GPU, so `failed` needs a `why` in M11's table, too. Texts hold no name and no path.
- **Ids:** what is kept has the library's (`s2`, `f3`, `game1`). What is only open now has one with an `x` (`s1x`), so the two never collide. When it is kept, it
  gets the library's; the answer of `library.keep` says which.
- The box *Keep my game, saves, drives and settings* is the `keep` of the next `files.open`, not a hidden setting.

## 10. Code

```
library/index.rs    the index: read, write, apply one change. Pure
library/rules.rs    names, sizes, what a stored file is, and what an added save means: new, newer, a question. Pure
library/bundle.rs   the exported zip: write, read with limits. Pure
library/ghost.rs    what a ghost file is known by, and which race it fits. Pure
library/store.rs    what every store answers, and the stores without storage: Nowhere, and Memory for tests
library/folder.rs   the desktop's store
library/web.rs      the browser's store
library/mod.rs      Library: sends jobs to the store, one after the other and off the UI's way, and has the last known index
library/pages.rs    the start page and the Library page: they draw, and say what was clicked
library/flow.rs     what happens with a file, the bars and the messages. A part of app.rs
library/on_track.rs one ghost in the library and on its track. A part of flow.rs
library/bin.rs      the recycle bin: what goes there and comes back, questions and messages. A part of flow.rs
files.rs            the file browser: one for the game, one for a single file
```

- The pure files know neither egui nor a browser, so they can move to `tmds-session` when it is there.
- **The app holds three things instead of one source:** `game`, `saves` (a list) and `single`. A single file gets its own entry list and viewers, and the views stay as they are behind it.
- `intake::sort` and the loader stay. New: a zip with our `library.json` first is a library, and only that may be larger than 64 MiB.
- The store works on one job at a time, and its answers name the item. A late one, for something forgotten since, is dropped, as are files that were asked for before *Close* or
  *Forget everything*.
- `eframe`'s own persistence stays off: it would write window state and egui's memory, which can hold typed text.

**Dependencies:** `serde` with `serde_json` (MIT or Apache-2.0), which M11 needs as well. Measured in a small test program for the web: 69 KB, 28 KB compressed, about
1 % of the app. `serde` itself was in the tree already; its `derive` is new. IndexedDB, `crypto.subtle` and the storage manager come from `web-sys`, which we have, with more of its features
switched on. Folders, locks and atomic files are in Rust's standard library. The zip is written and read by us: it is uncompressed, and `tmds-core` already reads zip
files. Not needed: `dirs`, a database wrapper, a zip crate.

### Working offline

Built, with an icon of its own on a phone or computer: [offline.md](offline.md). The service worker stores the page's files, in caches that begin with `tmds-toolkit.site.`, and never opens
the library. On an iPhone the page on the Home Screen has a library of its own, and is free of Safari's seven days.

## 11. Tests

**Automatic**

- **Rules and index:** every row of the table in §4.3; names; conversion; unknown kinds and fields survive; ids are never used again; damaged and newer indexes.
- **One set of tests for `Folder` and `Memory`:** add, open, replace, forget, undo, refused, full, damaged bytes, wrong length.
- **Interrupted writes:** the store stops after each single step (bytes written, renamed, index written). After every one the library opens, and holds either the old or
  the new state.
- **Two windows:** two stores on one folder change things in turn and at the same time (threads and a second process). Nothing is lost.
- **Whole app** at 1280, 390 and 320 points: each step of §3.2 through the real UI, with the actions counted (R1.10); a single file never closes the game or a save;
  every button of the Library page is within reach; *Forget everything* leaves the folder empty but for files that are not ours.
- **Strangers' zip files:** too many entries, false lengths, `..` and absolute paths, two entries with one name, a library in a library, cut off anywhere.

**The privacy marker test under the new rule**

- Today's test with a marked save stays: screen, screen readers, clipboard and log, for all broken and private files.
- New places to look: the index, the names of stored files, the export, events, and each command's errors.
- **Nothing without the choice:** with the box unticked the folder holds only that choice. With it, the folder holds the save's own bytes and an index that is
  compared byte for byte with what it should be. After **Don't keep it** the index is an empty one, compared the same way.
- **Nothing after Forget:** no marker, name or hash is left in the folder, nor in the database of a real browser.
- A version of these tests runs without the game, so that the public checks run it, too.
- The name given to a save is a marker of its own: allowed in the four places of §6.2, nowhere else.
- Planted mistakes, one at a time, must be caught: the file's name in the index, a path in an error, a kept save without the choice, a name in an event.

**Tests of the old rule.** No test states "nothing is stored" by itself; `docs/app.md` ("Nothing is stored between visits") and [save.md](../formats/save.md) §6 do. They are
rewritten with the first step that stores something. These tests are rewritten for what they protect: `outdated_saves_are_left_out` (a closed or forgotten save doesn't come back,
now also not from storage), `a_save_without_a_rom_asks_for_the_rom` and `a_single_file_on_a_phone` (*Back to your save* becomes the general way back), and both marker tests.

**In real browsers, by a script** (`crates/tmds-app/tests/browser/run.py`), with made-up data, run before each release: write, close the browser, read again; two tabs; a private window; a database of
another project at the same address, which must survive *Forget everything*; a refused and a full storage (the browser's functions replaced by failing ones); an older tab beside
a newer version.

**Only by hand:** Safari on a Mac and an iPhone, its seven days and Home Screen; Firefox's question after **Ask my browser to keep them**; a phone that is really full; choosing files on
Android and iOS, where the dialog may hide files with unknown endings.

## 12. Steps

1. **Side by side.** Game, saves and single file apart; `Library` and `+`; saves under their names; *Back*. Still nothing stored. Useful by itself: opening a model no
   longer closes the game.
2. **The game is remembered.** Index, stores for desktop and web, the start page, refused and full, Forget, *Where are my files*. This is what the owner asked for
   most, so **steps 1 and 2 go live together first.** The rule in the documentation changes here.
3. **Saves are kept.** Without a question (the owner's decision, R1.8), with **Don't keep it**; names, updates with Undo. Single files with **Keep it**.
   All three steps go live together.
4. **Export and import.** Built, with ghosts as a kind of their own. After it the **recycle bin**, whose steps are in §15.9.
5. **Commands**, when M11 is there: the page's buttons already call the functions behind them, one for each command of §9.
6. Later, each on its own: *Follow this file* on the desktop; projects. Watching ghosts and keeping drives is built (5.2).

## 13. Open questions

| Question | Default |
|---|---|
| Is the box ticked for the game? And for saves? | Yes, for both, with a message afterwards (decided by the owner). Unticked suits shared computers |
| All saves listed together instead of one active save? | Yes |
| Are single files kept without asking? | No. "Have a look" is the usual case, and the list would fill up |
| Is the game part of the export? | Only if ticked. An exported file is easily passed on, and the game must not be |
| Ask the browser for lasting storage by ourselves? | No, only by the button: Firefox would show a question out of nowhere, and the answer counts for all pages of the address |
| May a model from outside take missing textures from the open game? | Not in this milestone. The model viewer can already search the game's own models, so it would be small |
| "TrackMania DS toolkit" or "TMDS Studio" on the start page? | Toolkit, until the owner renames it. The storage names stay `tmds-toolkit` either way |

## 14. What came out differently

| Design | Built, and why |
|---|---|
| Ids `game-1`, `save-2` | `game1`, `s2`, `f3`, as in the session design, and `s1x` for what is not stored |
| A save is kept after a question | At once, with **Don't keep it** (R1.8 has changed) |
| The view **Files** | **Game files**, since the visitor's own files are in Library. `--view Files` still works |
| Our database is deleted by *Forget everything* | Emptied only (§6.3) |
| *Forget everything* leaves an empty folder | The empty `library.lock` and `tmds-toolkit.txt`, which says whose folder it is, stay (§7.3) |
| Leftovers are known by the form of their name | By their contents, or because the index lists them as `gone`. A name alone could be somebody else's |
| An old tab closes the database when asked | The database is only open during a job (§7.4) |
| Storage refused: no word at the start | The start page says it in place of the box |
| The empty window until the game is there | As long as the game or the list is being read; from 0.7 s on it says **Opening your game…**, after 4 s **Your game is still being opened**. A storage that does not answer is given up after 10 s |
| The box decides | Files on the command line are never kept, whatever the box says |
| *Forget everything* forgets | It closes saves and single files as well: afterwards the window is as on a first visit |
| *Forget* undoes itself in the library alone | For a ghost that is on its track, too (5.2) |
| An import keeps what is in the file | Only if the box is ticked and the file was not given on the command line; else it is only opened |
| Import with the reader of `tmds-core` | With one of our own that only takes what we write: the other one is made for the game's zip, and takes compressed entries and searches for the directory |
| Bytes read as `Blob` | Written as `Blob`, read into our memory at once: they are checked and parsed there |

**Browsers.** The store itself passes in Chrome, Edge and Firefox, private windows included. The whole app was tried in Chrome and Edge only:
Firefox without a window offers no graphics adapter here, so the page shows its notice instead of the app. Safari was not tried.

## 15. The recycle bin

Whatever leaves the library goes to the bin and stays there until somebody empties it. Until it was built, *Forget* deleted at once, and only a message could bring a thing back.

**Built: step 1 of 15.9.** What is not built yet is marked with *(step 2)* or *(later)*. Where it came out differently from the design is in 15.11. "Today's site" and "the old version" mean `dbd3a66`, the last one without a bin.

### 15.1 States

Things are ghosts, saves and single files. The game is no thing of the bin: it has 32 MB, everybody has the file it came from, and it is not to lie around. *Forget* on it stays as it is, with **Undo** out of memory.

| State | Where it is | What one sees |
|---|---|---|
| **kept** | in the list, as today | its row; a ghost also on its track |
| **only open** | in this window | its row, *not stored*; a warning before it goes |
| **undone** | in this window: a drive that was never stored, taken away by Ctrl+Z | *Drive 3 was undone*, **Bring it back** |
| **in the bin** | in the list, as another kind | the line *Recycle bin*, and its row there |
| **gone** | nowhere | nothing |

| From → to | By what | Who may |
|---|---|---|
| kept → in the bin | **Move to the bin** (in the library, on the track, several at once); **Don't keep it**; Ctrl+Z of keeping it; tidying up ([hunting.md](hunting.md)); something that was closed before its slow write came through; a run that is stored again with other buttons; the version of a save that a newer one replaces, and the newer one if that is undone | the person. *(Later: a program, with `library.forget` only)* |
| in the bin → kept | **Put back** (one, several, all); **Undo** in the message; Ctrl+Z right after; **Put it back** or **Bring it back** on the track; adding the same file again | the person. *(Later: a program, with `library.put_back`)* |
| in the bin → gone | **Delete for good** on a row, **Empty the bin**, *Forget everything* | **only the person** |
| kept → gone | **Delete for good** beside *Move to the bin*; *Forget everything*; **Don't keep it** on a save in the very message that has just added it | **only the person** |
| only open → kept | **Keep it** | the person |
| only open → undone or gone | Ctrl+Z; **Close**; **Remove** on the track, which is the same; **Let it go**, closing the window after a warning | the person; Ctrl+Z also a program, for its own steps |

- **Nothing empties the bin by itself:** no age, no limit, no full storage, no new version.
- **The bin works whatever the box says** (15.7).
- **A program that takes a ghost off a track, or renames it there, changes nothing in the library.** `on_track.rs` compares states, and asks the session who it was (`Session::hands`): who has made a ghost, or its recording, come or go. So a program that keeps a person's run and undoes that leaves the stored ghost alone, too.
  A drive that is only open, and that a program has taken off its track, stays open in the library, and closing the window asks. Looks and names that a program changes do not reach the library before the person says so ([scripting.md](scripting.md) 8.1).
- **Put back** gives exactly what was there: id, name, looks, tags, lock, day, race, and its place in the list, since the newest five of a track go by that. Fields that this version does not know come back, too. The name is not cleaned or numbered again.
  If its track is open, it is there at once, with the same number if nothing has been done since.
- **After Delete for good nothing in this window brings it back,** Ctrl+Z on the track neither: the steps that were about it are taken out (`Session::is_gone_for_good`). One that is still on its track stays there, as only open. Before that, Ctrl+Z of moving it is **Put back**.
  **Another window** that has taken the same ghost off its track before still has it in its steps: Ctrl+Z there brings it back and keeps it anew. That is the safe side, and stays so.
- **Put back leaves a mark** (`put_back`, the time), so that whatever tidies up by itself one day leaves it alone.

### 15.2 How it is stored

```json
{ "id": "gf7", "kind": "deleted_ghost", "name": "Drive 7", "file": "9c1e…", "len": 20480, "added": 1797997000, "ghost": { … }, "on": "sta/easy/0",
  "bin": { "since": 1798120000, "how": "moved", "by": "person", "was": "77e0…" } }
```

- **A kind of its own:** `deleted_` before the old one, also for kinds that come later (`deleted_track`). The entry stays where it is in the list.
- **Its bytes have another name:** the SHA-1 of `tmds-toolkit bin ` and the old name. The bytes themselves are the same. When they are read, their SHA-1 has to give this name.
- `how`: `moved`, `not_kept`, `undone`, `tidied` *(later)*, `closed`, `replaced`, `found` for one whose entry was lost (15.3), and for versions of a save `updated` and `taken_back`; those also have `of`, the id of the save. `by`: `person` or `program`, never a name. So far nobody but the person moves anything there.
- `was` is the old name. So putting back needs no look at the bytes. It counts only if it gives the new name, so a forged one leads nowhere.

**Two entries can have the same bytes.** An old tab, an import or somebody who adds the file again keeps a ghost that is in the bin already, and later that one is moved, too. Then:

- **Both rows stay,** each with its own name, looks, tags and day. Nothing is merged: nobody could say which name was meant. The bytes are there once.
- **Bytes only go when no entry names them any more,** in the library or in the bin. That is one rule in one place, for every change that takes a name out of the list. It is `Index::lets_go`.
- **Put back** one of two: the bytes get their old name again, and keep the other one for the row that stays. If the same ghost is in the library, nothing happens, and it is said; both stay as they are.
- In the library itself there is still one entry for the same bytes.

**Why the other name.** The site of today knows a stored ghost by its bytes, whatever its kind is. Tried with it (`0528106`) and with the versions after it (`4ef4352`, `a9c77b8`, `dbd3a66`), which behave the same; the lines with \* also in Chrome with the real site:

| In an old tab that has the ghost on its track | Only another kind | **Another kind and name** |
|---|---|---|
| It shows, before it looks at the list again \* | *stored on this device* | *stored on this device* |
| …and after | still *stored on this device* | *not stored on this device*, **Keep it on this device**, **Remove it** |
| **Forget it** on the track \* | **gone for good** | off its track there; still in the bin. If the tab had not looked yet: *Something in your library was damaged…*, once |
| **Forget** on the page | **gone for good** | that message, once; still in the bin |
| Ctrl+Z of keeping it \* | **gone for good** | *Drive 1 was undone*; still in the bin |
| A new name | renames the one in the bin | only there |
| Other looks | changes those of the one in the bin | only there |
| The same file added again | *You already have this file*, and it is nowhere to be seen | kept as a new ghost, beside the one in the bin |
| Its next start | not shown, not lost | the same |
| It makes a damaged list again | the ghosts of the bin are back as *A ghost* | not in its list; the bytes stay, and the new version finds them (15.3) |
| *Forget everything* \* | all gone | all gone, the bin, too |

A record or a folder of its own for the bin would be safe from the old **Forget** as well. But an old *Forget everything* does not know it: ghosts and their names would stay behind, after it was said that everything is forgotten.
So the bin is in the list. The old version counts it into *34 MB kept* and into its limit of 1,000 things, and calls it *other things* in its question.

### 15.3 Order of writes

**In a browser** all of it is one transaction: bytes under the new name, the old name out, the list. It happens or it does not.

**In the folder**, with the lock held; putting back is the same with the names exchanged:

| Step | Killed after it, there is |
|---|---|
| 1. The bytes get their second name: a hard link, which takes no room; where there are none, a copy that is flushed and renamed. The folder is flushed, and **the new name is read once** and compared | the ghost in the library, and a name too many. The next start removes that |
| 2. The new list takes the place of the old one, with the old name under `gone` | the ghost in the bin, and the old name too many. The next start, also of an old version, removes that |
| 3. The old name is removed | the ghost in the bin |
| 4. The list without `gone` | the same |

So it is at each moment in the library or in the bin. Several things together are one change: step 1 for all, then one list.
**Emptying** is what *Forget* was: the list first, with the names under `gone` that nobody needs any more, then the bytes.

- Step 2 on a full disk must not do what forgetting does there, which is to remove what is `gone` **before** the list is written. Nothing goes before the list knows it. Whatever says no before the list is written, the new names are taken away again, but only with a real lock: without one another window may need them by now, and a later start sees to it. **After the list is written it has happened,** whatever fails then: that is only not tidied up yet.
- **Deleting takes both names,** the old one and that of the bin, if no entry has them. Else a window that was closed in the middle of moving something leaves a second name, and the next start would bring back what somebody has deleted for good.
- **Damaged things stay where they are,** and don't stop the others: nobody could put them back. In a browser only a file that is missing is noticed, as a transaction doesn't wait for a hash.
- **A stored file that no list knows,** and whose name is that of the bin: if its ghost is in the library, step 1 was interrupted, and it goes; else an old version has made the list again, and it comes back into the bin as *A ghost*.
  Known limit: if that old version then also forgets everything on the desktop, these files are left and come back. In a browser they are not.
- A list that this version makes again tells both apart by the names of the files.

### 15.4 Two windows

- A change means a thing by its id **and** the name of its bytes, as today. If the other window was faster, the answer is *changed*, and nothing happens.
- **After every failure the list is read again before anything is said.** What has happened all the same is said as done; *It is still in your library* only if it is; what another window has deleted is called that; and if everything is gone, that is said (3.3).
- **Nothing is called deleted that nobody could look up.** If the list can't be read, nobody knows, and only the reason is said. In an old tab, when a newer version has the library by now, that is the message with **Reload** and nothing else.
- **Emptying deletes the ids that were in the question,** and nothing that has come in since. That stays, and the message says how many.
- A ghost that another window has moved to the bin stays on its track here. The line about it says: *It is in the recycle bin.* **Put back**. That is no loss, so nothing warns.
- If the bin is emptied elsewhere, such a ghost is **only open** here from then on: the line says so, with **Keep it on this device**, and a warning comes before the window is closed.
- One window empties while another puts back: whoever has the lock first. The other one is told that the bin has changed.

### 15.5 How much it holds

- A ghost has about 1.2 KB for each second of its drive, so 1,000 drives of 30 seconds have as much as the game.
- **Full is a library with 5,000 things, or with a list of 3.5 MB,** whichever comes first, the bin included. **Outside the bin the limit stays 1,000 until step 2:** no exported file can hold more, and a library that can't be exported whole is worse than one that is full. So until then moving something to the bin makes room there, and the message says so. Above 4 MB both versions take a list for damaged, and make it again without its names. So nothing that **adds** is written beyond 3.5 MB.
  Moving to the bin makes an entry about 115 bytes longer, 0.1 MB for the 1,000 there can be (0.6 MB for 5,000: step 2 has to look at the two limits again), and is written up to 3.9 MB: a full library must not refuse the way out of it. Beyond that only deleting is left.
- **At the limit only emptying the bin makes room,** since what is in it counts as well. The message says that.
- With 5,000 things a new ghost takes about 60 ms on the disk (between the measured 3,000 and 8,000 of [hunting.md](hunting.md) 7) and 10 ms in Chrome. An old version that finds more than 1,000 only opens what is new, and loses nothing.
- **No room on the device:** the message says how much the bin holds and offers to empty it. Nothing is emptied for that. A new drive that does not fit is said at once and can be saved as a file.
- If there is not even room for the list, or a file is damaged, nothing moves, and **Delete for good** is offered instead: that makes room, as today.

### 15.6 Words

*Recycle bin* on the page, *the bin* on buttons. *Forget* is only left for the game and in *Forget everything*.

| When | Text | Buttons |
|---|---|---|
| Library, only if something is in it | **Recycle bin** 1 save and 12 ghosts, 340 KB | Open the bin |
| Its page | 1 save and 12 ghosts, 340 KB. They stay here until you delete them. *(100 rows, then:* 150 more are not shown. **Show more***)* | Put all back · Empty the bin… |
| A row | **Drive 7** · 0:41.90 · Desert C3 · 20 KB · by Ctrl+Z 2 hours ago *(or: moved here · not stored · closed before it was stored · stored again with other buttons · an older version, replaced by a newer one · a newer version, taken back · found again, without its name · tidied up · by a program)* | Put back · Delete for good… |
| A thing in the library | | Move to the bin · *and in its menu* Delete for good… |
| Moved | "Drive 7" is in the recycle bin. *(30 ghosts are in the recycle bin.)* Always about the last action; many at once are one | Undo · Open the recycle bin *(if there is more in it)* · OK |
| …some of them only open | 2 ghosts are in the recycle bin, and 1 ghost that was not stored is closed. | Undo · OK |
| Removed on the track, only open | Closed. It was not stored. | Undo · OK |
| …the fastest of several, or on a platform track the best | "Drive 7" is in the recycle bin. It was your fastest on Desert C3. *(It was your best on Platform A1.)* | Undo · OK |
| …a save | "Summer" is in the recycle bin. **It still holds player names there.** | Undo · Delete for good… · OK |
| On the track, off the library | **Drive 7 is in the recycle bin.** | Put it back |
| Put back | "Drive 7" is back. | Watch · OK |
| …several | 12 ghosts are back. | Undo · OK |
| …damaged | … "Dash" is damaged and stays in the recycle bin. | Delete for good… |
| …no room | … "Lap" stays in the recycle bin: your library is full, with 1000 things. *(Or: there can't be more than 20 saves.)* | |
| …older versions, with **Put all back** | … 2 other versions of saves stay in the recycle bin. *(As long as their save is in the library. By itself each can be put back.)* | |
| …there already | It is in your library already, so the one in the recycle bin stays there. | OK |
| Empty the bin… | **Delete 1 save and 12 ghosts for good?** Ghosts of Stadium A1, Stadium B2 and Desert C3. *(From four on: Ghosts of 7 tracks.)* Your fastest on Desert C3, 0:41.90, is one of them. Nobody can bring them back after that. | Delete them for good · Not now *(step 2: Save them as a file first…)* |
| …Save them first *(step 2)*, with a save in it | The file will hold player names, too: give it only to people who may see them. | Save the file… · Not now |
| Delete for good… | **Delete "Drive 7" for good?** 0:41.90 on Desert C3. None that you keep there is faster. Nobody can bring it back after that. | Delete it for good · Not now |
| Emptied | The recycle bin is empty. *(Or: "Drive 7" is deleted. Or: Deleted: 1 save and 12 ghosts. 2 are still in the recycle bin.)* | OK |
| …still open | "Summer" is deleted. It is still open until you close this tab. | OK |
| …another window was faster | … 1 had been put back by another window, and is still there. | OK |
| Not all of it | It is off the list, but a copy is still on this device, because another program is using it. *(As in 8)* | OK |
| No room for something new | *As in 8, and:* The recycle bin holds 38 MB. | Open the recycle bin · OK |
| Full | Your library is full: it has 1000 things. Move some to the recycle bin, and there is room again. | Open the library · OK |
| …with the bin | Your library is full. 4500 of its 5000 things are in the recycle bin, and only emptying that makes room. | Open the recycle bin · OK |
| Not moved | It was not moved to the recycle bin, because this device has no room left at all. Make some room, and try again. It is still in your library. *(Or the other reasons)* | Delete for good… · OK |
| …damaged | "Lap" is damaged, so it was not moved to the recycle bin: nobody could put it back. | Delete for good… · OK |
| Deleted meanwhile | "Summer" is not there any more: another window has deleted it for good. | Open the library · OK |
| Export *(step 2)* | ☐ The recycle bin, too (12 ghosts and 1 save) | |
| Forget everything | Forget the game, 1 save and 34 ghosts, **delete 1 save and 12 ghosts in the recycle bin for good,** and close everything? Drives that you have not saved as files are gone for good then. *(Settings as in 8)* | Yes, forget everything · Keep them |
| Beside the box | Untick this on a shared computer. What you have set … Files that are kept already stay until you delete them, **and so does what is in the recycle bin.** | |

- Times are relative: on a desktop nobody tells the app its time zone.
- **The button on the track** says what happens: **Move to the bin** for what is kept, **Remove** for what is only open, and *Move 2 to the bin, remove 1* for both, for one ghost as for several.
- **Nobody says yes by accident** (`pages::answers`). The question may come up under a second click, be pushed under the pointer by another message, or get the Enter that is still held from the button before: egui takes each repetition of a key for a click. So **Delete for good** can only be
  chosen when nothing has been touched for half a second, again whenever it moves; the focus is on **Not now**, which waits for the key to be let go; and no message takes over the place of another. *Forget everything* is asked the same way.
- What a message says of the fastest ghost is said anew when the library changes.
- **Save them as a file first…** *(step 2)* makes a library file with only the bin in it, and comes back to the question. In a browser nobody knows whether the download arrived, so the question stays as it is.

**Export and import** *(step 2; until then what is in the bin is not in the file, and that is said):*

- An exported library keeps each ghost's name, looks, tags, lock and where it comes from (`from`, [hunting.md](hunting.md) 6). When it is read, each of them is checked like anything from a stranger, and what does not pass is left out, not the ghost. What is in a ghost's own block needs no field.
- **More than 1,000 things or 256 MB become several files,** *TMDS library 2026-12-22, 1 of 3*. Each is a whole library by itself, and older versions, which take no more than that, can read each.
- **The bin in a file** has the same kinds and names, and comes back into the bin. An old version leaves these things out and says how many. With their old names it would take them for ghosts like any other, since it goes by the bytes.

### 15.7 Forget everything, and the box

- **Forget everything** is the one exception: it deletes at once, the bin included, and says so with the numbers. No program may do it, and there is no command for it.
- **The box says whether something new is stored. It does not change the bin.** With it unticked, a ghost that is on the device already still goes there: by **Move to the bin**, **Don't keep it**, Ctrl+Z, tidying or a program. It was stored before, so nothing is stored that was not. **Delete for good** is
  beside it, and with the box unticked it comes first.
- What was never stored does not go into the bin: it is only open, or undone, as today.
- Unticking the box leaves what is kept, and so the bin, with its line in sight.

### 15.8 Privacy

1. After **Move to the bin** a save still holds player names on the device. The message says exactly that, with **Delete for good…** beside it; nothing says *forgotten* or *deleted* any more unless it is.
2. **Don't keep it** on a save deletes at once **only in the message that has just added it**: it was never meant to be there. Later, and on a ghost, it leads into the bin.
3. An older version of a save that was updated is in the bin, too, until somebody deletes it: with its player names, and with tracks that have been deleted since. The message says so (4.3).
4. New in the list: when something was moved, how, and whether a program did it. In an exported file only if the bin is ticked.
5. On a shared computer the bin, the list of ghosts and *My best* show other people's drives. The box says so (15.6), and *Forget everything* is the way to leave nothing.
6. *Where are my files*, 6.1, the README and the box say that what is in the bin is still on the device.
7. The marker tests have the bin: no name or hash is left after emptying, after *Forget everything*, and after an old version's *Forget everything*.
8. Names stay as they are: `rules::clean` is not touched here.

### 15.9 Commands, code, tests

- **There is no command that changes the library,** so none can delete or empty. *(Later:)* `library.forget` moves to the bin and is no longer ⚠. New: `library.put_back { items }`; `library.delete { items | "bin" }` ⚠, refused with `not_allowed` for anybody but the person, like `"everything"`. `library.list` has what is in the bin apart, under `bin`.
- **From the session:** who has moved or renamed a ghost last (`hands`), a way to take a ghost out of the steps (`is_gone_for_good`), and which undone drives are in the bin and so not lost (`set_binned`). *(For hunting:)* a way to take a ghost off the track that is no step.
- **What every frame asks of the list** (where a file is, whether it is full, what the bin has) is found out once for each list that comes (`Listed` in `library/mod.rs`): with 5,000 things the page of the bin takes 0.6 ms.
- `Edit::Move`, `PutBack` and `Delete` for several things at once, by id and file; the kinds in one place, so that nothing asks for `GHOST` and forgets the bin. `with_file` of a deleted thing finds nothing.

**Tests against today's site,** from its own sources: `library/live/` has those of its desktop store, frozen, for `bin_folder_tests.rs`; `run.py --live` takes a build of it in a browser. 5 comes with step 2.

1. An old tab with a ghost on its track that is in the bin: it forgets it, undoes it, renames it, and adds it again. Then the new version moves that one, too, and **deletes one of the two: the other is whole**, in both orders, and after a restart.
2. Lists with 1,001 and 5,000 things, and of 3.4, 3.6, 3.9 and 4.1 MB, each opened, changed and written by the old version and then by the new one: nothing is lost, and nothing is called damaged that is not.
3. A damaged list made again by the old version, with a full bin; then the new version.
4. *Forget everything* in the old version with a full bin: not a name, not a hash is left.
5. Exports both ways: old into new, new into old, with and without the bin, in several files.
6. The old desktop version after a kill at each step of 15.3, there and back; then the new one.

**And of our own** (`bin_tests.rs`, `bin_folder_tests.rs`, `store.html`): each row of 15.1; a stop after each single write, on the desktop and in the browser's transaction; two windows at each point, one of them emptying while something comes in; full at each point; hard links and none; no row, count or list shows a thing from the bin.

**Steps:** (1), **built:** storage with the rule for shared bytes, the page, every way there is leads into it, the limit of the list, the slow write, who removed a ghost. (2) Several at once, *Save them first*, export and import. Storing drives by itself comes
after (2), and tidying up last.

### 15.10 Decided, until the owner says otherwise

| Question | Answer |
|---|---|
| Do saves and single files go into the bin, too? | Yes, both; the game does not |
| Does **Don't keep it** on a save delete at once? | Only in the message that has just added it, else it goes into the bin |
| Unticking the box: does the bin stay? | Yes, and it goes on working |
| Is it asked before each **Delete for good**? | Yes, once |

**Where this differs from the review:** its limit of 3.5 MB holds for everything that adds; moving to the bin may go to 3.9 MB, or a full library could not be tidied. Everything else is as it asked.

### 15.11 What came out differently

| Design | Built, and why |
|---|---|
| 5,000 things | 1,000 outside the bin until an export can be several files (15.5) |
| The entry has `since`, `how`, `by` | And `was`, the old name: putting back is certain without reading (15.2) |
| Six ways into the bin | And `found`, for bytes of the bin that an old version's list has lost |
| Day and time in a row | How long ago (15.6) |
| `library.forget`, `put_back`, `delete` | No commands yet: `library.*` only reads. They come with the desktop connection, and their author decides on them |
| Ctrl+Z of a stored drive says nothing new | *In the recycle bin.* with **OK** in place of **Let it go**, and no warning when the window is closed: it is not lost |
| Something that is in the bin while it is open | Has a state of its own, *open, and in the recycle bin*; closing it leaves it there |
| A damaged file | Can't be moved to the bin, only deleted: nobody could put it back |
| *Drive 7 is in the recycle bin* | With the name in quotation marks, since a name can be a whole sentence |
| Several that go one after the other have one message | Undo takes back the last action: with one message for all of them, nobody could tell what it would bring back |
| Kept ghosts and some that were only open, removed at once, have a message each | One, with one **Undo** for all: it was one action (15.6) |
| The older version of a save is only in memory | In the bin: with the message it was lost |
| The question has two buttons | And waits for somebody to mean it (15.6) |
| All of it is put back, or nothing | What is damaged, or has no room, stays and is named. Older versions of a save that is there stay as well, and are counted |
