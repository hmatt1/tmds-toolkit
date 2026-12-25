# Finding things

What the toolkit can do, how somebody with only their game file finds it today, and the smallest changes that help. **State: decided. Built: the first step (5), that is the README, the [guide](../guide.md), and numbers 1, 2, 3, 5 and 8 of section 2.** Sections 1 and 3 say how it was before. **Since then the app is arranged by what people want to do, with places of their own for each: [layout.md](layout.md).** Number 4 of section 2 is built with it. All of it comes from reading the views, the docs, the README and `help.rs` at `645e24a`; nobody has watched a newcomer yet.

**In short:** driving, building and videos are found at once. Three things are not: what helps after a drive (lines, physics, sending it to a friend), everything about blocks of one's own, and the instructions themselves, since **no page of the app links to them.**

## 1. What there is

**Seen**: on the screen as soon as one is where one would look for it. **One click**: behind a button that says so. **Hidden**: behind a button that does not say so, or further away. **Command**: only with `tmds`. For a desktop window 1280 wide with a race open.

| I want to... | Where | Found |
|---|---|---|
| **Race** | | |
| drive a race, platform track or puzzle; watch the medal ghosts | *Tracks*: **Drive**, **Play** | seen |
| race against myself; have my drives stored | by itself; **Against** in the bar while driving | seen |
| compare times at the checkpoints | page **Ghosts** | one click |
| see where I lose speed | **Ghosts**, *Lines*, *By speed* | hidden |
| know why the car slid | **Physics**: in the bar while driving, else under *More options* | seen / hidden |
| change a drive afterwards | **Edit** in the bar, when a drive of mine is followed | seen |
| take the wheel in the middle of a drive; send one to a friend | **Ghosts**, *Drive from here*, *Save as a file* | hidden |
| open a friend's drive | **+ Add file**, or drop it | one click |
| have many ghosts: looks, tags, start in a row, a table | **Ghosts**, a name | hidden, and rightly |
| **Make a video** | | |
| save a race as .mp4; choose the camera | **Save as video** in the bar; above the picture | seen |
| switch the game's display, smoke and lights | the arrow beside *Sound*, its side *See* | hidden |
| **Build a track** | | |
| a new one, or on one of the game's | **Build a track**, **Build on this track** | seen |
| build the missing blocks of a puzzle | a puzzle's details | one click |
| race on my track, with ghosts and videos | in the builder: *More*, *Race it* | hidden |
| see the tracks from my save | **Your tracks** | one click |
| give my track to somebody | only inside *Export my library* | hidden |
| **Put my own things into the game** | | |
| make a block: a hill, a ramp, a jump | `tmds blocks lift`, `make`, `check` | command |
| drive on it here | drop the `.tmdsblock`, *Use it on a track* | hidden |
| put it into the real game | `tmds blocks into-game`: a copy of the game, or a patch | command |
| put a track from a save into another save | `tmds saves add-track`: a copy of the save | command |
| put a track **built here** into the real game | **not possible yet:** `add-track` does not take the builder's file | - |
| **Look inside, and take out** | | |
| blocks, cars, pictures, sounds, texts, files; save one | the buttons at the top | one click |
| save a whole track as a 3D model | *More options*, at the end | hidden |
| see my Blender model in the game's light, and on the track | drop the `.glb` | hidden |
| another time of day, the shapes cars drive on; my own words in the game's letters | *More options*; *Pictures*, *Fonts* | hidden |
| **Let a script or an AI drive** | | |
| beside me, in the open app (desktop) | **Programs** at the bottom | seen, but the word does not say it |
| without a window | `tmds call`, `run`, `rpc`, `mcp`; `tmds commands` lists all | command |
| **Keep my things** | | |
| library, recycle bin, export | **Library** | one click |

On a phone *Physics*, *Fly around* and *Programs* are not there. *Programs* is not in the browser either.

## 2. Ten that are worth finding, and the smallest change

**S**: words, or a button that exists already in a second place. **M**: a little new code behind it.

| | Hidden today | Smallest change | |
|---|---|---|---|
| 1 | **The instructions, and where to report a mistake.** The app links to neither | Two links beside the version, on the start page and the Library page: *How to use it*, *Something wrong?* (`library/pages.rs`) | S |
| 2 | **Lines by speed, and the times at the checkpoints** | The tab *Ghosts (3)* is called *Ghosts and lines (3)*; on a phone it stays as it is (`ghost_list.rs`) | S |
| 3 | **Physics** while one watches | The same button also on the page *Ghosts*, under *Lines, cars and times* (`ghost_list.rs`) | S |
| 4 | **Sending a drive to a friend** | *Save as a file* on each ghost's row in the library, beside *Watch* (`library/pages.rs`) | M |
| 5 | **Racing on a track of one's own.** The test drive keeps only the best time, so there are no ghosts and no video | *Race it* on the card after a test drive, beside *Only your best time stays* (`build/trial.rs`) | S |
| 6 | **What is seen: display, smoke, lights** | *What you see* under *More options* opens the card that the arrow opens (`tracks/mod.rs`) | S |
| 7 | **A track as a 3D model, and the way back from Blender** | The button moves from *More options* to below *Build on this track*. One line on its card: *Changed a block or a car? Drop the file here to see it in the game's light* (`save_card.rs`) | S |
| 8 | **Scripts and AI assistants** | The button is called *Programs and AI*. On its card `docs/scripting.md` is a link and no longer only a name (`programs.rs`) | S |
| 9 | **A block of one's own** | **Settled otherwise:** *Change this block* on the page *Blocks* opens the block editor (block-editor.md) | |
| 10 | **That block in the real game** | On the page of a `.tmdsblock`, a line *For an emulator*: the `tmds blocks into-game` command, with *Copy* (`viewers/block.rs`) | S |

- **10 needs `tmds`,** which today one has to build. It is worth it for people only with the [ready-made downloads](downloads.md), or a button in place of the command.
- **A track built here in the real game** is what people will ask for first after building. Words don't help there: the step is missing ([into-the-game.md](into-the-game.md) 6.2 and 8).

## 3. The README

It has 335 lines, and blocks of one's own are not in it. **Proposal: about 80 lines, and the rest moves as it is into `docs/guide.md`,** which is also where the app's link leads.

1. **The first screen:** the name; one sentence (*Drive TrackMania DS in your browser, build your own tracks, and look inside the game*); **the link to the live version**; the picture `drive.png`; one line: *You need your own game file (USA). It never leaves your computer.*
2. **Three things to try,** two sentences each:
   - **Beat the gold ghost.** *Tracks*, a race, **Drive**. From then on you race your own best.
   - **Build a track.** **Build a track**, a few clicks, **Test drive**. Picture: `build.png`.
   - **Mend one bad corner.** Follow your drive, **Edit**, pull at a press. Picture: `editor.png`.
3. **What else it can do:** the groups of section 1, a line each, with links into the guide, and *with the command line* where that is so.
4. **For scripts and AI agents:** three lines. Install `tmds`; `tmds commands` lists everything and `tmds commands NAME` explains one; `tmds mcp` for assistants; the link to [scripting.md](../scripting.md).
5. **Links:** guide, what is exact and what is not, for developers, roadmap, licence.

**Pictures.** Only these three, all of them there already, so nothing of the game is shown that the README does not show today. They are older than some buttons, and should be taken again from the same scenes. The others go into the guide, but for `pictures.png`: it is the game's own menu art and says least about the toolkit. **Never in a picture:** a page of *Pictures*, *Texts* or *Game files*, a real save (names of players), a folder's path.

**To put right on the way:** `ROADMAP.md` calls scripts that join the app a plan; they are built.

## 4. A help page in the app?

**No. The app explains itself where one is, and has one link to the guide** (number 1 above).

- It does so already: the start page says what to do, the keys come with the first drive, empty lists say what belongs there, and most buttons have a sentence under the pointer. A page would say it a second time, and grow old.
- **A finger sees no such sentences,** so what matters has to be in the word on the button.

## 5. The first step

At most a day for one author, words and existing buttons only:

1. **The README and `docs/guide.md`** (3), with the pictures as they are, and the line in the roadmap.
2. **Numbers 1, 2, 3, 5 and 8 of section 2.** A test for each: the word is there, and the button does what it does elsewhere. Tests that look for *Programs* or *Ghosts (* by name have to follow.

**The guide must be on `main` before the app that links to it is published.** After that 4, 6 and 7; then 10 with the downloads.

**Decided by the owner** (2026-12-25): the names *Ghosts and lines* and *Programs and AI*, and the short README. Where a phone has no room for the longer name of the tab, it is *Ghosts*.
