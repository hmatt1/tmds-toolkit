# What separates us from "complete"

Every point of [requirements.md](requirements.md), [tracks-and-blocks.md](tracks-and-blocks.md) and [ROADMAP.md](../../ROADMAP.md), held against the code of `blocks` (4517ad9) on 2026-12-25, not against what other pages say. *There* means: in the code, with tests; it was not all tried again for this page.

**1.0 is:** somebody who drives, watches, builds or trains finds what they need, nothing on the screen is untrue, and it is out there. What is only nice is *later*. What we don't want any more is *dropped*, so that nobody waits for it. **Decided by the owner on 2026-12-25:** version 1.0.0, for Windows only and unsigned, and everything that is *dropped* here is. *Later* and *dropped* in one list for everybody: [backlog.md](../backlog.md).

## 1. Needed for 1.0

Small first. **S:** words or a few lines. **M:** a new piece with its tests. **Owner:** nobody else can do it.

| | What | Size | Whose |
|---|---|---|---|
| 1 | **The window says things that are no longer so:** *That isn't possible yet*, of a block from Blender in the real game | S | done with this page |
| 2 | **ROADMAP, guide and README** call things plans that are there: tracks of Nations Forever, watching a training, making a block in the window | S | done with this page |
| 3 | **The Windows download still builds** with all that was merged since it was tried: yes, 19.4 MB, and both programs answer | S | done with this page |
| 4 | **One real track of Nations Forever.** Everything about them was tried with made-up files only | S | does not hold up 1.0: the page says so, with a link to tell us |
| 5 | **The newest things in a real browser:** the copies for the real game (32 MB), a track of Nations Forever, a training of 1000 tries. They compile for the web; no browser has shown them | M | who runs the browser visits |
| 6 | **The Python package beside the download,** so that a beginner needs neither Git nor Rust. The workflow puts both wheels into the draft now (4603d01); it has not run yet | M | done by the training kit |
| 7 | **New pictures** in README and guide, after the new layout: one command takes them all, `tools/pictures.py` | S | done |
| 8 | **`main` gets all of this.** The website is made from `main`, which is 80 commits behind: visitors have no block editor, no copies for the real game, no Nations Forever | S | owner |
| 9 | **That is also the second version** that has to be seen arriving in the offline app ([offline.md](offline.md), "The order of publishing", 3). Then `SPEAKS_OF_INSTALLING` becomes `true` | S | owner looks, then us |
| 10 | **An iPhone and an Android phone, by hand:** the list in [touch.md](touch.md), "To try on a phone" | S | does not hold up 1.0: in the backlog, as *please try* |
| 11 | **The first run of *Downloads*:** the environment `downloads`, the number, trying the draft, *Publish* ([downloads.md](downloads.md), "What the owner decides"). The workflow has never run, so something may have to be mended | M | owner, then us |

**In work by others, and part of 1.0:** the new layout (block editor's author), trainings stored in the library (m11), the training kit (m10), the fast checks (models).

**Not needed, though it may look so:** a signature (Windows warns, the page says what to do, and the browser needs none), Linux and Mac downloads (the browser runs there), a real DS (nobody has tried one, and the app says so).

## 2. The studio: R1 to R11

| | | What is missing | Then |
|---|---|---|---|
| **R1** library | there | | |
| **R2** effects | there | R2.7: a horn on the timeline of a medal ghost | dropped: with buttons it is a press like any other, and the game has none |
| **R3** driving | there | gamepads and sound in the Linux program | later; the browser has both |
| **R4** many ghosts | partly | R4.7: a project file | **dropped:** the library keeps ghosts, looks, starts, tracks and settings by itself, and *Export my library* is the file |
| **R5** input editor | there | R5.5: branches are variants with names | |
| **R6** JSON-RPC | partly | R6.1: 62 commands of the catalogue, all for looking at blocks, cars, pictures, sounds, texts and files, or for the library ([list](api/without-commands.md)) | later, one by one, if somebody asks; `tmds` has most of the looking up |
| | | R6.4: the same from the page's own JavaScript | dropped: programs join the desktop app |
| | | tried only on Windows | later |
| **R7** video | there | `.mp4` in the Linux and Mac programs | later; there it saves pictures and sound, and the browser makes `.mp4` |
| **R8** lines | partly | R8.3: coloured by time won or lost against another ghost | later; the checkpoints say it |
| **R9** physics lab | partly | R9.5: graphs over time | later |
| | | R9.6: other grip, gravity or power | **dropped:** the toolkit's word is *as in the game*, and a second physics would have to be kept out of every time, ghost and export |
| | | R9.7: lessons | dropped: *Explain this step* does it at any moment of one's own drives |
| **R10** training | partly | R10.5: a second algorithm. R10.6: watching while it still trains; a finished one is there. R10.4: pixels. R10.9 | later: each is a step of [training-plan.md](training-plan.md), which is research and has no end |
| **R11** command line | there | R11.1: videos need the app's program (`--film`), not `tmds` | stays so |

## 3. Tracks and blocks: M21 to M25

| | | What is missing | Then |
|---|---|---|---|
| **M21** track builder | there | copying or mirroring a part of a track | later |
| | | T1.4: the switch *Must work on a DS*; larger tracks for the studio only | **dropped:** every track built here fits the game. That was decided with M21 |
| **M22** 3D models | partly | a model as scenery on a track | dropped: the game has none either, and it could not go there |
| | | a model from Blender becomes a block of one's own only with `tmds blocks make`; the window shows it on a track and keeps nothing | later: whoever has Blender manages a command |
| | | T2.3: simpler models for the distance, made by the program | later; one's own is taken, or else the near one |
| **M23** block editor | there | blocks of several cells, starts and checkpoints, and shapes from Blender in the track builder | later. The window says which can't be used, and why |
| **M24** Nations Forever | partly | a real track (1, number 4) | *please try* |
| | | T4.3: many tracks at once into files; counting many is there. T4.1: a table that people correct. T4.4: an AI that tries each one | later; dropped; dropped: nobody has asked, and each gap is mended in the builder |
| | | other TrackMania games | dropped |
| **M25** on a real DS | there | tried in emulators, not on a console | later, when somebody has one with a card |
| | | adding blocks beside the game's; a patch out of the window | later ([own-blocks.md](own-blocks.md) 7.8) |

## 4. M0 to M9: looking at the game

All there. From ROADMAP's own list of what is open:

- **Pictures side by side with the emulator:** partly. Later: it finds differences in single pixels, and drives are compared to the last bit.
- **A save that somebody has filled over the years:** not tried. Later: a save that is not understood is refused, and never changed.
- **The music against a real DS:** not tried. Later.
