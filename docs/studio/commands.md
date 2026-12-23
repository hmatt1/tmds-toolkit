# The command catalogue

Every command of the studio: what today's app and `tmds` do (§2), and the planned groups for R1 to R11 (§3). How commands work is in
[session.md](session.md). This page is the design. Once the code exists, the exact parameters are generated from it into `docs/studio/api/`.

## 1. Style

- **Names** are `group.verb` or `group.verb_object`, in small letters: `ghosts.set`, `ghosts.set_options`. The group is what the person thinks of. No
  name begins with `rpc.`, which JSON-RPC reserves.
- **The same verbs everywhere:** `list` and `get` read, `set` changes fields, `open` and `close`, `add` and `remove`, `import` and `export` (files), `start` (long
  work). No `toggle`.
- **`set` takes only what changes.** A field that is left out stays. `null` puts a field back to its default. An unknown field is an error.
- **Parameters** are always an object, by name. Units are in the names: `_steps`, `_s`, `_deg`, `_m`, `_kmh`, `_px`, `_raw`.
- **A moment** is one of `step`, `race_s` or `mark` (`"start"`, `"finish"`, `"checkpoint 2"`). Two at once are an error.
- **`ghosts`** takes one or several of: an id (`"g12"`), a medal (`"gold"`), a tag (`"tag:night"`), or `"all"`, `"shown"`, `"selected"`, `"followed"`.
- **`from`** says where a file comes from: `{ "path": ... }` in an allowed folder, `{ "stored": ... }` in the library, `{ "bytes": ... }` as base64, or `"ask"`, which opens
  the person's file dialog. **`to`** is the same for writing, and `"return"` gives the bytes back in the result (up to 1 MiB).
- **Results** are objects, so that fields can be added.

**Kinds and marks**

| | Meaning |
|---|---|
| **E** | Edit: can be undone, `dry_run` always works |
| **V** | View command: takes effect at once, is not undone |
| **J** | Job: gives a job id; progress, cancel, result |
| **Q** | Query: changes nothing |
| ⚠ | Deletes or overwrites for good. Says so in its description, has `dry_run`, and needs the right to do it |
| ⌂ | Needs something of the host (a GPU, a dialog, sound, an encoder) and may answer `unavailable` |

## 2. What the app does today

The last column says where it is now: a button of the app, or a command of `tmds`.

### The studio itself

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `app.hello` | Q | `api`, `client` | versions, what this host can do, what this caller may do | |
| `app.state` | Q | | open files, view, track, playback, jobs, revisions, graphics in use | status bar |
| `commands.list` | Q | `group`? | names, kinds, one sentence each | |
| `commands.get` | Q | `name` | documentation, schemas, example | |
| `events.subscribe` | V | `events` | §4 | |
| `events.unsubscribe` | V | `events`? | | |
| `notices.list` | Q | | what the app has to say: refused files, GPU errors | lines under the bar |
| `notices.dismiss` | V | `notice`? | one, or all | **OK**, **Dismiss** |
| `jobs.list`, `jobs.get` | Q | `job` | state, progress, result or error | |
| `jobs.wait` | Q | `job`, `timeout_s`? | its result; holds up only the caller | |
| `jobs.cancel` | V | `job` | | **Cancel** |

### Files

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `files.open` | J | `from` | `file`, `kind` (`game`, `save`, `model`, `script`), what was done with it. Recognised by its contents | **Open file…**, dropping, **Open a save…**, command line |
| `files.close` | V | `file` | forgets it; the file itself stays | **Close it**, **Back to your save** |
| `files.list` | Q | | open files with kind, size, SHA-1; no paths | |
| `files.entries` | Q | `file`?, `under`?, `filter`? | the files inside the game | list in Files; `rom ls`, `vfs ls` |
| `files.get_entry` | Q | `entry` | the information lines | Files; `rom info` |
| `files.read_entry` | Q | `entry`, `offset`?, `length`? | bytes, at most 1 MiB per call | Hex; `vfs cat` |
| `files.export_entries` | J ⚠ | `entries` or `under`, `to`, `overwrite`? | | `vfs extract` |

### Views and pictures of them

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `view.show` | V | `view`: `tracks`, `blocks`, `cars`, `pictures`, `sounds`, `texts`, `files` | | top bar, `--view` |
| `view.get` | Q | | the shown view and its settings | |
| `view.export_picture` | J ⚠ ⌂ | `to`, `size_px`?, `over`? (names and race display), `overwrite`? | waits until the track is loaded; works in a hidden window | *new, but everything it needs exists* |

### Files view, models and scripts

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `browser.select` | V | `entry` | | click, `--open` |
| `browser.set` | V | `tab`?, `filter`?, `hex_offset`? | | tabs, `--tab`, filter, **Go**, **< Prev**, **Next >** |
| `browser.expand` | V | `value`, `open`? | a row of **Lua values**; opens the way to it | `[+]`, link to a shared table |
| `models.get` | Q | `entry` | names, materials, textures, what is missing | **Details**; `model info` |
| `models.set` | V | `light`? (`race`, `car_viewer`, `neutral`), `show`? (`shaded`, `normals`, `vertex_colours`, `texture_coordinates`, `texture`), `outlines`?, `find_textures_anywhere`?, `side`?, `texture_zoom`? | | menus above and beside the model |
| `models.export_textures` | J ⚠ | `entry`, `to`, `overwrite`? | | `model textures` |
| `scripts.get_values` | Q | `entry` | the evaluated values | `lua eval` |
| `scripts.get_code` | Q | `entry` | the instructions | Disassembly; `lua dis` |
| `collision.get` | Q | `entry` | counts, surfaces, materials | `hzc info` |

### Tracks

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `tracks.list` | Q | `environment`?, `kind`?, `save`?, `language`?, `names`? | names of a save's tracks only with `names: true` | list; `tracks list`, `saves show` |
| `tracks.browse` | V | `environment` or `save`, `language`? | what the list shows | Stadium, Desert, Rally, **Your tracks**, **Names in** |
| `tracks.open` | J | `track`, `time_of_day`? | done when it is placed and its ghosts are read; the picture may still be loading | click, `--select` |
| `tracks.get` | Q | `track`?, `language`?, `names`? | medals, laps, checkpoints, blocks, oddities, what it still needs | details; `tracks show`, `saves track` |
| `tracks.set_options` | V | `time_of_day`?, `haze`?, `moving_sky`?, `markers`?, `grid`?, `collision`?, `lines_in_front`?, `outlines`?, `balloon`? | `haze` is for the camera in use, as today | **Time of day**, **More options** |
| `tracks.get_packed` | Q | `from` | a track that was cut out of a save | `saves packed` |
| `saves.get` | Q | `save` | kind, damage, notes; no names | **About this save** |

### Camera

One camera for Tracks, one each for Blocks, Cars and models. `of` says which; without it, that of the shown view.

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `camera.get` | Q | `of`? | mode, place, direction | |
| `camera.set` | V | `of`?, `mode`? (`overview`, `fly`, `start`, `behind`, `above`), `yaw_deg`?, `pitch_deg`?, `distance`?, `target_m`?, `position_m`?, `speed_m_per_s`? | kept above the ground and in range, as now; the result is what it became | buttons, dragging, wheel, pinch, arrow keys |
| `camera.move` | V | `right_m`?, `up_m`?, `forward_m`? | along the view; for `fly` | W A S D, E, Q |
| `camera.reset` | V | `of`? | | **Reset view**, double-click |

### Playback

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `playback.play` | V | `when_hidden`? (`run`, `wait`), `go_behind`? | from the start if it was at the end. `go_behind`: from an untouched overview the camera goes behind the car (default `true`) | **Play**, Space |
| `playback.pause` | V | | | **Pause**, Space |
| `playback.seek` | V | a moment, `play`? | **Restart** is `step: 0` | timeline, **Restart**, `--time` |
| `playback.step` | V | `steps` | whole steps, then pauses | **‹ ›**, comma, full stop, arrow keys |
| `playback.advance` | V | `steps` | as if that time had passed; for scripts and tests | |
| `playback.set` | V | `speed`? | 0.25 to 4 | **1/4x** to **4x** |
| `playback.get` | Q | | step, race time, length, playing, what it waits for; the followed ghost's speed, lap, last checkpoint, gap | bar |

### Ghosts

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `ghosts.list` | Q | `track`?, `filter`?, `sort`? | id, source, name, time, shown, offset, look, notes, `buttons` (yes, or why not) | bar; `ghosts list` |
| `ghosts.get` | Q | `ghost`, `against`? | splits, gaps, notes, file details | details; `ghosts show` |
| `ghosts.get_path` | Q | `ghost`, `from`?, `to`? | place, speed, steering, lean per step | `ghosts show --path` |
| `ghosts.set` | E | `ghosts`, `shown`? | more fields in §3 | **Gold**, **Silver**, **Bronze**, `--ghosts` |
| `ghosts.follow` | V | `ghost` | shows it if it is hidden; that part is an edit of its own | **Follow** |
| `ghosts.compare` | V | `ghost` | | *Gold against* |
| `ghosts.set_options` | V | `lines`?, `names`?, `detailed_cars`?, `hide_overlaps`? | for all | **Driven lines**, **Names over the ghosts**, **Detailed cars**, **Hide ghosts that overlap** |

### Blocks, cars, pictures, sounds, texts

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `blocks.list` | Q | `environment`?, `folder`?, `search`?, `language`? | | list; `pieces list` |
| `blocks.get` | Q | `block`, `rotation`? | | details; `pieces show` |
| `blocks.show` | V | `block` | `sta/0x07`, as `--select` | click |
| `blocks.set` | V | `browse`?, `folder`?, `environment`?, `search`?, `language`?, `variant`?, `rotation`?, `footprint`?, `collision`?, `triggers`?, `lines_in_front`?, `simple_model`?, `light`?, `show`?, `outlines`? | | everything around the block |
| `cars.list` | Q | `language`? | cars, skins, prices, figures | list; `cars list` |
| `cars.get` | Q | `car`, `skin`? | all parameters | details; `cars show` |
| `cars.show` | V | `car`, `skin`?, `look`? | `desert/3/race` | click, menu |
| `cars.set` | V | `turning`?, `ground`?, `stand`?, `race_light`?, `outlines`?, `steer`?, `press`?, `wheels_turning`? | `null` for the last three is **Back to rest** | controls |
| `pictures.list` | Q | `group`? | | list; `images list` |
| `pictures.show` | V | `picture`, `screen`?, `cell`? | | click, **One by one** |
| `pictures.set` | V | `group`?, `palette`?, `background`?, `zoom`? (number or `fit`), `offset_px`? | | menus, **-**, **+**, **Fit**, dragging |
| `pictures.write_text` | V | `text`, `font`?, `align`?, `colour`?, `wrap`? | says which letters the font lacks | **Write a text** |
| `pictures.export` | J ⚠ | `pictures`?, `palette`?, `cells`?, `to`, `overwrite`? | without `pictures`: what is shown | **Save as PNG**; `images export` |
| `sounds.list` | Q | | with when the game plays them | list; `sounds list` |
| `sounds.show` | V | `sound` | | click |
| `sounds.play` | V ⌂ | `sound`?, `repeat`? | a browser may refuse before the first click | play button |
| `sounds.stop` | V | | | **Stop** |
| `sounds.set` | V | `repeat` | | **Repeat** |
| `sounds.export` | J ⚠ | `sounds`?, `to`, `overwrite`? | WAV | **Save as WAV**; `sounds export` |
| `texts.find` | Q | `search`?, `languages`?, `part`? | also one text by its name | table; `strings get`, `strings list` |
| `texts.show` | V | `text` | `null`: **Back to all texts** | click |
| `texts.set` | V | `search`?, `languages`? | | search, **Clear**, language buttons |
| `texts.copy` | V ⌂ | `text`, `what` (`name`, `all`, or a language) | to the clipboard | **Copy** buttons |

**Window layout, not commands** (the written list of R6.2): **List** and **Details**, the width of panels, scrolling, opening *More options*, *Technical details* and
other headers, menus, focus, tooltips, and typing before Enter.

## 3. Planned groups

Parameters here are the plan, not yet the promise. Each milestone's own design settles them.

### Editing and projects (M11)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `edit.undo`, `edit.redo` | V | `whose`? (`mine`, `anyone`, a name), `all`? | not steps themselves. Return what was undone; `conflict` if somebody built on it |
| `edit.history` | Q | `last`? | steps with words, who, and track |
| `edit.apply` | E | `edits`: list of `{ name, params }`, `label`? | all or none, one step. Edits only |
| `project.new` | V ⚠ | | `unsaved_changes` unless `discard: true` |
| `project.open` | J ⚠ | `from`, `discard`? | says what is missing; opens nothing else |
| `project.save` | J ⚠ | `to`?, `overwrite`?, `include_own_tracks`? | waits for runs that are still being simulated |
| `project.get` | Q | | name, unsaved changes, what is missing |
| `prefs.get`, `prefs.set`, `prefs.reset` | Q, V, V | the preferences | |

### R1 Library (M12)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `library.list` | Q | | game, saves, ghosts, projects, files: size, when, and where it is stored |
| `library.keep` | J ⌂ | `file` | a save only when asked (R1.8) |
| `library.rename` | V | `item`, `name` | |
| `library.replace` | J ⚠ | `item`, `from` | |
| `library.forget` | V ⚠ | `items` or `"everything"` | only what is ours |
| `library.export`, `library.import` | J ⚠ | `to` / `from` | R1.9 |

### R2 Sound and effects (M14)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `effects.get` | Q | | each effect: on, whose, and `exact`, `worked_out` or `ours` for the followed ghost |
| `effects.set` | E | one field per effect of R2, each `{ on, whose }`; `effects_on` | |
| `effects.use_preset` | E | `preset`: `as_in_the_game`, `everything`, `quiet` | |
| `sound.set` | V ⌂ | `on`?, `volume`? | a preference; a project never switches sound on |
| `ghosts.add_horn`, `ghosts.remove_horn` | E | `ghost`, `from`, `to` | for ghosts without buttons; else it is a press |
| `camera.set` | V | more modes: `bumper`, `near`, `far`, `finish`, `on_board` | `behaviours`? for each part of R2.11 |

### R3 Driving and recording (M15)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `drive.start` | V | `car`?, `skin`?, `against`?: ghosts, `countdown`? | the clock now follows the simulation |
| `drive.hold` | V | any of `left`, `right`, `accelerate`, `brake`, `down`, `respawn`, `horn`: true or false | held until changed |
| `drive.step` | V | `steps`, `buttons`? | without real time, for scripts |
| `drive.restart`, `drive.pause`, `drive.resume` | V | | |
| `drive.stop` | V | `keep`?, `name`? | keeps the run as a ghost, finished or not; that part is an edit of its own |
| `drive.take_over` | V | `ghost`, a moment | `needs_buttons` |
| `ghosts.check` | J | `ghosts` | drives the buttons again: `same`, `differs` from a step on, `not_checked` |

### R4 Many ghosts (M13)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `ghosts.set` | E | also `name`?, `skin`?, `car_opacity`?, `name_tag`?, `offset_steps`? or `offset_by_steps`?, `tags`?, `add_tags`?, `locked`? | for any number at once |
| `ghosts.select` | V | `ghosts` | what `"selected"` means |
| `ghosts.duplicate`, `ghosts.remove` | E | `ghosts` | a medal cannot be removed, only hidden |
| `ghosts.move` | E | `ghosts`, `before` or `after` | order in the list |
| `ghosts.import` | J | `from`, `track`?, `tags`? | one edit. `needs_track` with fitting tracks if the file does not say |
| `ghosts.export` | J ⚠ | `ghosts`, `to`, `overwrite`? | the game's format. `not_the_games_physics` for changed physics |
| `ghosts.export_csv` | J ⚠ | `ghosts`?, `to`, `overwrite`? | |
| `ghosts.preview_csv` | J | `from` | messages per row; changes nothing |
| `ghosts.import_csv` | J | `from` | one edit; none if a row is wrong |
| `ghosts.get_gaps` | Q | `ghost`, `against`, `by` (`race`, `timeline`) | at every checkpoint |

### R5 Input editor (M16)

All need buttons, else `needs_buttons`. `run` is the version being edited.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `runs.new` | E | `ghost`? or `beside`?, `name`? | `beside` a medal ghost starts an empty run |
| `runs.get_presses` | Q | `run`, `from`?, `to`? | button, step down, step up |
| `runs.set_presses` | E | `run`, `from`, `to`, `presses` | replaces this stretch |
| `runs.press`, `runs.release` | E | `run`, `button`, `from`, `to` | |
| `runs.shift` | E | `run`, `presses`, `by_steps`, `stretch_to`? | move and stretch |
| `runs.insert_steps`, `runs.delete_steps` | E | `run`, `at`, `steps` | everything behind it moves |
| `runs.copy` | Q | `run`, `from`, `to`, `buttons`? | the presses as data; pasting is `set_presses` or `press` |
| `runs.branch` | E | `run`, `name`? | |
| `runs.use_branch`, `runs.remove_branch`, `runs.rename_branch` | E | `run`, `branch` | |
| `runs.get_result` | Q | `run`, `against`? | time, splits, differences, how far it is simulated |

### R6 and R11 Scripting (M18)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `script.run` | J | `from`, `stop_on_error`? | a list of commands, one JSON object per line |
| `connections.list` | Q | | who is connected, what each may do |
| `connections.set` | V | `on`?, `read_folders`?, `write_folders`?, `may_overwrite`? | **only the person** |
| `connections.stop` | V | `connection` | |

### R7 Video (M19)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `video.get_plan` | Q ⌂ | as `video.export` | length, size in bytes about, whether sound is included, which encoder |
| `video.export` | J ⚠ ⌂ | `to`, `size_px`, `rate`, `quality`?, `from`?, `until`?, `speed`?, `over`?, `sound`?, `as`? (`mp4`, `pictures`), `overwrite`? | works on a copy of the project |

### R8 Lines (M13)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `lines.set` | E | `ghosts`? (without: the default for all), `shown`?, `width`?, `width_in`? (`world`, `screen`), `opacity`?, `part`? (`behind`, `ahead`, `both`), `colour`? | a colour, or `{ by, stops, range }` |
| `lines.use_preset` | E | `preset`, `ghosts`? | among them those for colour-blind people |
| `lines.get_legend` | Q | `ghost`? | colours and values |

`by` is `speed`, `acceleration`, `slide`, `height` or `gap`.

### R9 Physics lab (M17)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `physics.step` | V | `steps`? or `stages`? | forwards or backwards. `needs_buttons` |
| `physics.get_step` | Q | `ghost`, a moment, `stage`? | the car's whole state; `exact` or `worked_out` |
| `physics.explain` | Q | `ghost`, a moment, `value`? | equations, numbers, units, sentences, and what each value was made from |
| `physics.set_overlays` | V | `forces`?, `speed`?, `contact`?, `collision`?, `surface`?, `grip`?, `checkpoints`? | |
| `physics.get_graph` | Q | `ghosts`, `values`, `from`?, `to`? | |
| `physics.try` | E | `run`, `grip`?, `gravity`?, `engine`? | a run of its own, marked *not the game's physics* for good |
| `lessons.list`, `lessons.start` | Q, V | `lesson` | |

### R10 Training (M20)

Training itself runs in Python with `tmds-py`, straight on `tmds-sim`. The studio watches.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `training.open` | J | `from`: a log, or `"live"` | |
| `training.set` | V | `at`?, `colour_by`?, `highlight`? | the slider over the training |
| `training.get` | Q | | progress, rewards |
| `training.add_ghosts` | E | `episodes` | from here on ordinary ghosts |

## 4. Events

An event says that something changed, not what everything is now. Each has the revision.

| Event | When | Data |
|---|---|---|
| `document.changed` | after an edit, undo or redo | which parts, ids, who |
| `view.changed`, `camera.changed` | | |
| `track.opened`, `track.closed` | | track |
| `playback.changed` | play, pause, seek, speed, end reached, begins or ends waiting | state, step |
| `playback.position` | while playing, at most ten per second | step, race time |
| `files.changed`, `library.changed`, `project.changed` | | ids |
| `jobs.progress`, `jobs.finished` | at most ten per second and job | job, share done, words; result or error |
| `notices.added` | | notice |
| `drive.checkpoint`, `drive.finished` | M15 | step, race time |
| `events.missed` | the reader was too slow | how many |

## 5. Errors

`data.kind` is what a script goes by. The number is for clients that want one, and the exit code for the command line.

| `kind` | Code | Exit | Meaning, and what is in `data` |
|---|---:|---:|---|
| (JSON-RPC's own) | -32700, -32600 to -32603 | 2 | broken JSON, no such method, wrong parameters (`field`, `why`), our own mistake |
| `not_found` | 1001 | 3 | no such ghost, track, file, job |
| `not_now` | 1002 | 4 | something is missing first: `needs` is `game`, `track`, `save`, `ghost` |
| `needs_buttons` | 1003 | 5 | `ghost`, `why`: `medal`, `plain_file`, `damaged`, `newer`; `instead` |
| `needs_track` | 1004 | 5 | `fitting`: tracks to choose from |
| `refused_file` | 1005 | 6 | not one of ours, damaged, packed, or too new; `why` |
| `too_large` | 1006 | 6 | `limit`, `what` |
| `not_the_games_physics` | 1007 | 5 | such a run cannot be a ghost file |
| `conflict` | 1008 | 7 | `parts`, `by`, `revision` |
| `unsaved_changes` | 1009 | 7 | |
| `exists` | 1010 | 7 | the target is there and `overwrite` was not given |
| `not_allowed` | 1011 | 8 | this caller, folder or address may not |
| `unavailable` | 1012 | 9 | this computer or browser cannot; `why` |
| `cancelled` | 1013 | 10 | |
| `busy` | 1014 | 11 | too many waiting calls |
| `failed` | 1015 | 1 | the system said no: disk full, GPU lost |

Exit code 0 is success. Codes and kinds are never used again for something else.

## 6. The commands of `tmds` today

They stay, with their output and options: people have scripts that use them. Inside, each becomes one of the queries or exports above as soon as
its group exists (last column of §2). New ones come through `tmds do <name>`, `tmds run <script>`, `tmds rpc` and `tmds mcp`, not as more hand-written
subcommands. `--json` of the old ones keeps its form; that of the new ones is the command's result.
