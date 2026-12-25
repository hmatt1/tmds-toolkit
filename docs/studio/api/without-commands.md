# What the app can do without a command

The written list of R6.2. A test compares it with the catalogue ([commands.md](../commands.md) 2, and the library in 3) and with the commands there are: whoever builds one takes it out here, and whoever finds something in the app that has none adds it to the catalogue.

**62 commands of the catalogue are not built**, because their views have not moved onto the session yet (session.md 17, step 4). The words beside them are how the app does it today.

## The studio itself

| Planned command | In the app today |
|---|---|
| `app.state` | status bar |
| `notices.list` | lines under the bar |
| `notices.dismiss` | **OK**, **Dismiss** |
| `jobs.list` |  |

## Files

| Planned command | In the app today |
|---|---|
| `files.open` | **Open file…**, dropping, **Open a save…**, command line |
| `files.close` | **Close it**, **Back to your save** |
| `files.list` |  |
| `files.entries` | list in Files; `rom ls`, `vfs ls` |
| `files.get_entry` | Files; `rom info` |
| `files.read_entry` | Hex; `vfs cat` |
| `files.export_entries` | `vfs extract` |

## Views and pictures of them

| Planned command | In the app today |
|---|---|
| `view.show` | top bar, `--view` |
| `view.get` |  |
| `view.export_picture` |  |

## Files view, models and scripts

| Planned command | In the app today |
|---|---|
| `browser.select` | click, `--open` |
| `browser.set` | tabs, `--tab`, filter, **Go**, **< Prev**, **Next >** |
| `browser.expand` | `[+]`, link to a shared table |
| `models.get` | **Details**; `model info` |
| `models.set` | menus above and beside the model |
| `models.export_textures` | `model textures` |
| `scripts.get_values` | `lua eval` |
| `scripts.get_code` | Disassembly; `lua dis` |
| `collision.get` | `hzc info` |

## Tracks

| Planned command | In the app today |
|---|---|
| `tracks.browse` | Stadium, Desert, Rally, **Your tracks**, **Names in** |
| `tracks.set_options` | **Time of day**, **More options** |
| `tracks.get_packed` | `saves packed` |
| `saves.get` | **About this save** |

## Library

Only the person, for now: a program can look at the stored ghosts (`library.list`) and put them on a track. Every one of these is to have a right of its own.

| Planned command | In the app today |
|---|---|
| `library.keep` | **Keep it**; saves and ghosts by themselves |
| `library.rename` | **Rename** |
| `library.replace` | adding a newer version of a save |
| `library.forget` | **Forget**, **Forget it**, **Forget everything** |
| `library.undo` | **Undo** |
| `library.export`, `library.import` | **Export my library**; adding the zip file |

## Camera

| Planned command | In the app today |
|---|---|
| `camera.get` |  |
| `camera.move` | W A S D, E, Q |
| `camera.reset` | **Reset view**, double-click |

## Ghosts

| Planned command | In the app today |
|---|---|
| `ghosts.compare` | *Gold against* |
| `ghosts.set_options` | **Names over the ghosts**, **Detailed cars**, **Hide ghosts that overlap** |

## Blocks, cars, pictures, sounds, texts

| Planned command | In the app today |
|---|---|
| `blocks.list` | list; `pieces list` |
| `blocks.get` | details; `pieces show` |
| `blocks.show` | click |
| `blocks.set` | everything around the block |
| `cars.list` | list; `cars list` |
| `cars.get` | details; `cars show` |
| `cars.show` | click, menu |
| `cars.set` | controls |
| `pictures.list` | list; `images list` |
| `pictures.show` | click, **One by one** |
| `pictures.set` | menus, **-**, **+**, **Fit**, dragging |
| `pictures.write_text` | **Write a text** |
| `pictures.export` | **Save as PNG**; `images export` |
| `sounds.list` | list; `sounds list` |
| `sounds.show` | click |
| `sounds.play` | play button |
| `sounds.stop` | **Stop** |
| `sounds.set` | **Repeat** |
| `sounds.export` | **Save as WAV**; `sounds export` |
| `texts.find` | table; `strings get`, `strings list` |
| `texts.show` | click |
| `texts.set` | search, **Clear**, language buttons |
| `texts.copy` | **Copy** buttons |

## Otherwise in the app

`library.list`, and everything that names a file or a stored ghost, is done by the program `tmds` with the rights that it was started with, also when it has joined the app ([scripting.md](../scripting.md) 8.2). `playback.advance` and `drive.step` work in
both; without a window they are the only way in which time goes by. What is built, solved or saved as a 3D model works in `tmds` only: in the app it is the person's for now, and a program that has joined hears that (`the_persons`).

## Only in the app

`video.get_plan` and `video.export` need whatever draws the picture. `tmds` says `unavailable` (`needs_app`). A program that has joined the app can do both, if the person has chosen a folder for videos there ([scripting.md](../scripting.md) 8.7); `tmds-app --film` does it from the command line ([app.md](../../app.md)).

## Never commands

**Window layout** (R6.2): **List** and **Details**, the width of panels, scrolling, opening *More options*, *Technical details* and other headers, menus, focus, tooltips, and typing before Enter. The same for *Find and sort* and *More* in the list of
ghosts, which only choose what of it is seen.

**Only the person:** letting programs join, **Stop**, **Put back** and **Leave it so**. And (R1.11): emptying the recycle bin, and everything else that deletes a stored ghost for good. Also what is remembered from visit to visit ([library.md](../library.md) 7.6): the box **Keep my game, saves, drives and settings**, and **Usual settings**. The choices
themselves have commands where they are the session's (`sound.set`, `effects.set`, `lines.set`, `playback.set`, `camera.set`, `physics.set_overlays`, medals by `ghosts.set`; the keys are the person's).
