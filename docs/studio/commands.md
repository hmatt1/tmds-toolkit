# The command catalogue

What today's app and `tmds` do, as commands (§2), and the planned groups for R1 to R11 (§3). How commands work is in
[session.md](session.md). **This page is a map, not a list of work:** a command is built with the milestone that needs it, and not before.

What is built is what `tmds commands` lists; the tables say it as well. How programs call them is in [scripting.md](scripting.md).

## 1. Style

- **Names** are `group.verb` or `group.verb_object`, in small letters: `ghosts.set`, `ghosts.set_options`. The group is what the person thinks of. No
  name begins with `rpc.`, which JSON-RPC reserves.
- **The same verbs everywhere:** `list` and `get` read, `set` changes fields, `open` and `close`, `add` and `remove`, `import` and `export` (files), `start` (long
  work). No `toggle`.
- **`set` takes only what changes.** Three states: a field that is left out stays, `null` puts it back to its default, a value sets it. An unknown field
  is an error.
- **A stretch** is `from_step` and `to_step`, the end excluded: `0` and `60` are 60 steps.
- **A query never starts work.** If something is still being worked out, the answer is the error `not_ready` with the job.
- **A number outside its limits** is the error `invalid`, which names them (`min`, `max`). It is not cut to fit. Moving *by* something (`playback.step`, `camera.move`)
  stops at the ends.
- **Defaults are quiet.** What only the person at the app would expect, such as a camera that jumps or a file that is kept, happens if it is asked for. The app's own
  buttons ask.
- **Parameters** are always an object, by name. Whole numbers may be written as `-60.0`. An error about a value names its `field`. Units are in the names: `_steps`, `_s`, `_deg`, `_m`, `_kmh`, `_px`, `_raw`.
  Every `*_raw` has its `*_s` beside it, and both are exact. `at` is always a moment; `first_step` and `last_step` are both included.
- **A moment** is an object with one field. Of the timeline: `at: { "step": 753 }`, or `{ "race_s": 12.5 }`, the same in the game's seconds, which is the race time of every ghost without an offset.
  Of one ghost's own drive, wherever its offset has moved it: `{ "of": { "ghost": "g12", "race_s": 12.5 } }`, or with `step`. Later also `{ "mark": { "kind": "checkpoint", "number": 2, "lap": 1 } }`.
- **A place where a time is taken** is written the same way everywhere: `kind` is `checkpoint` (with `number` and `lap`), `lap_end` (with `lap`) or `finish`. Both count
  from 1; the number is the one on the track's markers. Never a text to be taken apart.
- **`ghosts`** takes one or several of: an id (`"g12"`), a medal (`"gold"`, or `"sta/easy/0:gold"` for one of another track), a tag (`"tag:night"`), or `"all"`, `"own"` (the project's own, so without the medals), `"shown"`, `"selected"`, `"followed"`. They mean ghosts of the open track; an id also works for others where that makes sense.
- **`last`** is the ghost or run that the caller has made last, wherever a ghost is named.
- **Beside the parameters** any call can have `options`: `dry_run`, `if_revision`, `names`, `wait`.
- **`from`** says where a file comes from: `{ "path": ... }` in an allowed folder, `{ "stored": ... }` in the library, `{ "bytes": ... }` as base64, or `"ask"`, which opens
  the person's file dialog. **`to`** is the same for writing, and `"return"` gives the bytes back in the result (up to 1 MiB).
- **Results** are objects, so that fields can be added. A value a script does not know can appear in them later.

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
| `app.hello` | Q | `api`?, `name`? | **Built.** versions, what this host can do, what this caller may do, who drives, and `changes_by_others`: how many changes of the project were not the caller's. `name` is what the person at the app sees | |
| `app.state` | Q | | open files, view, track, playback, jobs, revisions, graphics in use | status bar |
| `commands.list` | Q | `group`?, `find`? | **Built.** names, what each `changes` (`nothing`, `view`, `project`), whether `edit.undo` takes it back, one sentence each | |
| `commands.get` | Q | `method` | **Built.** documentation, schemas, example | |
| `events.subscribe` | V | `events` | **Built** for six of them (§4). In place of those chosen before; an empty list ends it | |
| `calls.cancel` | V | `id`, `batch`? | **Built.** Asks calls to stop, `asked_to_stop`: how many. One that has not begun does not run; one that is running may be done before it notices | |
| `notices.list` | Q | | what the app has to say: refused files, GPU errors | lines under the bar |
| `notices.dismiss` | V | `notice`? | one, or all | **OK**, **Dismiss** |
| `jobs.list`, `jobs.get` | Q | `job` | state, progress, result or error | |
| `jobs.wait` | Q | `job`? | **Built.** its result; without `job` waits for everything that the caller has begun. Holds up only the caller | |
| `jobs.cancel` | V | `job` | **Built** for programs: a job of the caller's own, an import or a video, also while the person drives. Answers with its `state` then. Of others' jobs `not_allowed` (`not_yours`) | **Cancel** |

### Files

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `files.open` | J ⚠ | `from`; `keep`?: `no`, `yes`, `ask`; `replaces`?: an id | `file`, `kind` (`game`, `save`, `model`, `script`), and `did`: `opened`, `kept`, `updated`, `already_here`, or `question` with the possible ids, which only `ask` can bring. Recognised by its contents. ⚠ only with `replaces` | **Open file…**, dropping, **Open a save…**, command line |
| `files.close` | V | `file` | what is kept stays kept | **Close it**, **Back to your save** |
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
| `models.export` | Q | `what`, `to`, `light`? (`game`, `program`), `collision`?, `distance`?, `landscape`?, `raised`?, `time_of_day`? (`rise`, `day`, `set`), `overwrite`? | **Built** without a window ([models.md](models.md) 5): a model, block, car or track (also as `Stadium B1`; one that is built here as `t4`, or by its name while it is open, `own/race/stadium/...`) as `.glb`, at a path or in base64. `not_found` for what the game has not. In the app *Save as 3D model…* does it, and the command is `unavailable` until its views follow the session | `model export` |
| `scripts.get_values` | Q | `entry` | the evaluated values | `lua eval` |
| `scripts.get_code` | Q | `entry` | the instructions | Disassembly; `lua dis` |
| `collision.get` | Q | `entry` | counts, surfaces, materials | `hzc info` |

### Tracks

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `tracks.list` | Q | `environment`?, `with_ghosts`?; later `save`? | **Built** without a window. Each with its `name` in the app, `Stadium A1`, which works wherever a track is named, and `can_drive`. Names of a save's tracks only with `names: true` | list; `tracks list`, `saves show` |
| `tracks.browse` | V | `environment` or `save`, `language`? | what the list shows | Stadium, Desert, Rally, **Your tracks**, **Names in** |
| `tracks.open` | J | `track`, `balloon`?; later `time_of_day`? | **Built**, for the 90 races, the 15 platform tracks and the 15 puzzles as they are given. A track that somebody has built is called `own/race/stadium/` and its fingerprint (40 hex digits) wherever a command names a track; without a window it cannot be opened yet (`unavailable`, `why`: `own_track`). Done when it is placed and its ghosts are read; the picture may still be loading. In the app the balloons are the person's choice, and a program that has joined it gets no puzzles yet (`the_persons`) | click, `--select` |
| `tracks.look` | Q | `at`?, `centre_m`?, `radius_m`?, `size_px`? | **Built.** The open track from above as a PNG, with the lines of the shown ghosts, and in numbers what is where. No name is ever in it | the tool `look` for assistants |
| `tracks.get` | Q | `track`? | **Built.** Medals, laps, checkpoints, blocks, what a puzzle gives to build with, oddities, what it still needs | details; `tracks show`, `saves track` |
| `tracks.set_options` | V | `time_of_day`?, `haze`?, `moving_sky`?, `markers`?, `grid`?, `collision`?, `lines_in_front`?, `outlines`?, `balloon`? | `haze` is for the camera in use, as today | **Time of day**, **More options** |
| `tracks.get_packed` | Q | `from` | a track that was cut out of a save | `saves packed` |
| `saves.get` | Q | `save` | kind, damage, notes; no names | **About this save** |

### Camera

`of` says **which camera**: `overview`, `fly`, `start`, `behind` or `above` in Tracks, or `block`, `car`, `model`. Without it, the one in use. Setting a camera does not switch to it;
`mode` does that.

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `camera.get` | Q | `of`? | mode, place, direction | |
| `camera.set` | V | `of`?, `yaw_deg`?, `pitch_deg`?, `distance`?, `target_m`?, `position_m`?, `speed_m_per_s`?, `mode`? (the one Tracks looks through from now on) | the result is how it stands now. Built for `of: "behind"`, which has to be given until there are others: pitch -89 to 89, distance 0.5 to 8 | buttons, dragging, wheel, pinch, arrow keys |
| `camera.move` | V | `right_m`?, `up_m`?, `forward_m`? | along the view; for `fly` | W A S D, E, Q |
| `camera.reset` | V | `of`? | | **Reset view**, double-click |

### Playback

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `playback.play` | V | `when_hidden`? (`run`, `wait`), `go_behind`? | from the start if it was at the end. `go_behind`: from an untouched overview the camera goes behind the car. `false` if left out; the button sends `true`. Answers with `shown`, whether the race is on the screen, and `waiting`, as `playback.get` has it | **Play**, Space |
| `playback.pause` | V | | | **Pause**, Space |
| `playback.seek` | V | `at`: a moment | **Restart** is `step: 0`. Outside the race: `invalid`. While its ghosts are being read, a moment after the end becomes the end | timeline, **Restart**, `--time` |
| `playback.step` | V | `steps` | then pauses. Whoever drives has `drive.step`; to look only: `physics.step` | **‹ ›**, comma, full stop, arrow keys |
| `playback.advance` | V | `steps` | **Built**: as if that time had passed; for whoever has no window | |
| `playback.set` | V | `speed`?, `smooth`? | 0.25 to 4. `smooth`: pictures between the steps at every speed; whoever drives then sees each step one later | **1/4x** to **4x** |
| `playback.get` | Q | | `step`, `first_step`, `last_step`, `speed`, `playing`, `waiting`; of the followed ghost `race_time_s`, `kmh`, `lap`, `laps`, `finished`, `ended`, and `last_split` with the `gaps` to all others | bar |

### Ghosts

| Command | Kind | Parameters | Result, notes | Today |
|---|---|---|---|---|
| `ghosts.list` | Q | `all_tracks`?; later `filter`?, `sort`? | id, track, name, `finish_time_s`, `retries` (only on a platform track, `null` if nobody knows them), shown, skin, offset, `state` (`elsewhere` while its track is not open). With `all_tracks` the project's ghosts of all others, too. `buttons_state`: what is known of them, as in `ghosts.get` | bar; `ghosts list` |
| `ghosts.get` | Q | `ghost`; later `against`? | all that the list has, splits, notes (`null` for a ghost whose track is not open: nobody knows), `buttons`: `state` is `medal`, `plain_file`, `damaged` or `newer` without any, else `not_yet`, `checking` (with its `job`), `same`, `differs` or `not_checked`, with `why`; for `differs` also `first_step`, `last_step` and `what` (`state`, `place`, `times`, `header`, `respawns`, `stopped`, `back_to_start`). `sim_version` and `sim_version_here` are the physics of the file and of this toolkit; later gaps, file details | details; `ghosts show` |
| `ghosts.get_path` | Q | `ghost`, `from_step`?, `to_step`?, `every_steps`?, `along`? | **Built**: place, distance, speed, steering, lean per step; `progress_m` along another ghost | `ghosts show --path` |
| `ghosts.set` | E | `ghosts`, `shown`? | more fields in §3 | **Gold**, **Silver**, **Bronze**, `--ghosts` |
| `ghosts.follow` | V | `ghost` | shows it if it is hidden; that part is an edit of its own | A click on a medal's name, the circle in the list |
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
| `edit.undo`, `edit.redo` | V | with M18: `with_later`?, `skip`? | the caller's own. Not steps themselves. **Both are built**; `edit.redo` does again what was undone last, until the caller's next edit. Return what was undone, or `why` there was nothing; `conflict` if somebody built on it. `with_later` takes that back, too; `skip` leaves the step out of the caller's list. |
| `edit.history` | Q | `last`? | steps with words, who, and track |
| `edit.apply` | E | `edits`: list of `{ name, params }`, `label`? | all or none, one step. Edits only |
| `project.new` | V ⚠ | | `unsaved_changes` if there are any. Only the person can discard them |
| `project.open` | J ⚠ | `from` | the same; says what is missing; opens nothing else; clears the history |
| `project.save` | J ⚠ | `to`?, `overwrite`?, `include_own_tracks`? | waits for runs that are still being simulated |
| `project.get` | Q | | name, unsaved changes, what is missing |
| `prefs.get`, `prefs.set`, `prefs.reset` | Q, V, V | the preferences | |

### The track builder (M21)

Designed in [track-builder.md](track-builder.md) 5.3, which has the rules. **All of it is built.** A track is named `t4`, or `last`; without `track` the one in the builder is meant.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `build.new`, `build.copy` | R | `environment` / `track`? or `of`?, `name`?, `open`? | the track's name. No step: undo never makes a track vanish |
| `build.solve` | R | `puzzle`, `name`?, `open`? | begins a solution of a puzzle, or gives the one that is there: `track`, `is_new` ([more-tracks.md](more-tracks.md) 3) |
| `build.open`, `build.close` | V | `track` | |
| `build.export` | Q | `to`, `track`?, `name`?, `author`?, `block_names`?, `ghosts`?, `ghosts_of_others`?, `overwrite`? | a track for others, without what is the game's ([track-builder.md](track-builder.md) 4.6, 9.6). A copy with fewer than 5 changes is refused: `the_games`; one with a block whose maker wants to be asked: `block_stays` |
| `build.import` | R | `from`, `name`?, `open`?, `with_ghosts`? | takes such a file: `track`, `is_new`. No step |
| `build.list`, `build.get` | Q | `track`?, `names`? | the name only with `names: true`: it can be personal |
| `build.place` | E | `blocks`, `replace`? | all or none. `occupied` without `replace` |
| `build.wear` | E | `blocks`, `own`? | a block of your own in place of the game's, in all of these places or in none; without `own` the game's again ([track-builder.md](track-builder.md) 9) |
| `build.move` | E | `block`, `cell`?, `rotation`?, `replace`? | |
| `build.clear` | E | | all blocks in one step; in a puzzle its own stay |
| `build.preview_nations` | Q | `from` | what becomes of a `.Challenge.Gbx` of TrackMania Nations Forever: what fits, what is missing, how far the road goes, and its `parts` ([tmnf-import.md](tmnf-import.md) 8) |
| `build.import_nations` | R | `from`, `part`?, `name`?, `open`? | a track of one's own out of it: `track`, `gaps`. No step, and never shared: `build.export` refuses it as `converted` |
| `build.gaps` | Q | `track`? | the places where a block is still missing, each with the `nearest` one that would go on there, and in `with` the cells before it that have to be closed in the same call, if no road leads there yet |
| `build.close_gaps` | E | `blocks`, `cells`?, `track`? | puts the nearest ones there, for the kinds that are named. `nothing_goes_on` if no road leads there |
| `build.remove` | E | `blocks` | a block is meant by what it is and its cell: `{ "block": "sta/0x07", "cell": [12, 0, 6] }` |
| `build.set` | E | `name`?, `laps`? | |
| `build.go_back` | E | `when` | a state from before an earlier visit |
| `build.ends`, `build.fits` | Q | `end`, `limit`? | open ends, and what goes on there |

### The block editor (M23)

Designed in [block-editor.md](block-editor.md) 9. **All of it is built;** what is there has no ground, holes or paint yet. A block is named `b2`, or `last`; without `block` the one in the editor is meant. It goes with the project: nothing stores it yet. In the app all of them are the person's, as those of the builder.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `own.new` | R | `of`, `name`?, `open`? | a block of the game to change: the block's name. No step, as `build.new` |
| `own.open`, `own.close` | V | `block` | |
| `own.shape` | E | `kind`, `height_m`?, `length_m`?, `turn`? | a ready shape in place of the one that is there. `below_the_ground` for a dip where there can be none |
| `own.lift` | E | `points` with `by_m` or `to_m`, `width_m`?; or `heights_cm` | points and their neighbours, or all heights at once. `end_is_shut` where a road ends |
| `own.ground` | E | `ground`, `fields`? | `grass`, `boost` or `as_it_was` for these fields of 4 x 4 m, or for all of them |
| `own.set` | E | `name`? | |
| `own.delete` | R | `block`? | out of the project; undo brings it back. What the app has stored of it stays |
| `own.get` | Q | `names`? | heights, ready shape, the points that stay, the grounds if anything is painted |
| `own.try` | Q | `raised`? | three trial cars. In the app only the editor has them: `unavailable` (`no_trial`) |

### R1 Library (M12)

Designed in M12's `library.md` §9. It and this page agree on names and kinds.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `library.list` | Q | | **Built** without a window for its ghosts, and only to read. In the app later the items: id, kind, name, size, dates, damaged or not; and `storage`: works, refused, full or newer, how much, never the path. `not_ready` until the list has been read |
| `library.keep` | J ⌂ | `file` | the lasting id. A save only when asked (R1.8) |
| `library.rename` | J ⌂ | `item`, `name` | the name as it was accepted |
| `library.replace` | J ⚠ ⌂ | `item`, `from` | the same as `files.open` with `replaces`, without showing it |
| `library.forget` | J ⚠ ⌂ | `items` or `"everything"` | only what is ours. **A ghost goes to the recycle bin, and a program can neither empty that nor get past it** (R1.11) |
| `library.undo` | J ⌂ | | the caller's own last replacing or forgetting of this visit |
| `library.export`, `library.import` | J ⚠ | `to`, `saves`?, `game`? / `from` | R1.9 |

**How the two fit together**

- **Renaming and forgetting are jobs.** Right, and this page was wrong. A view command has taken effect when it answers. These wait for a disk or a database, which can say no.
- **`keep` and `replaces`** are needed, or a script could meet a question that only a person can answer. `keep` is `no` when it is left out, as for files on the command line: keeping
  somebody's save is never a side effect. The app's button sends `ask` or `yes`. A `question` is a result, not an error.
- **`replaces` overwrites**, so with it `files.open` needs that right and has `dry_run`, as `library.replace` has.
- **`library.undo` stays apart from `edit.undo`.** Ctrl+Z never touches the library: undoing a camera shot must not bring back a forgotten save. It follows the same rule, though:
  everybody takes back their own. The page's **Undo** is for what the person did there.
- **`failed` gets a `why`** (§5). When another window holds the library, the kind is `busy`, as its meaning is *try again later*, and not `failed`.
- **Two numbers must not meet.** Things that are only open and things that are kept share the letters `s` and `f`. Taking both from the library's counter is not enough: two windows open at once have
  each their own idea of it until one of them keeps something. So what is only open is `s1x`, `f2x` (settled with M12); `library.keep` answers with the lasting id anyway.
- **Events** carry the session's id, like all others; `library.changed` adds the library's generation.

### R2 Sound and effects (M14)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `effects.get` | Q | | each effect: on, whose, how sure it is for the followed ghost (`exact`, `worked_out`, `partly_ours`, `ours`), and whether the game itself has it there (`in_the_game`); the presets `preset` and `seen` |
| `effects.set` | E | one field per effect of R2, each `{ on, whose }`; `preset` for what is heard, `seen` for what is seen; `effects_on` | so far the sounds: `music`, `engine`, `nearest_engine`, `checkpoint`, `skid`, `crash`, `horn`, `boost_sound`, `countdown_beeps`; and what is seen: `countdown_pictures`, `start_lamps`, `race_display`, `fades`, `turning_sky`, `tyre_smoke`, `car_lights`, `guessed_braking` |
| `sound.set` | V ⌂ | `on`?, `volume`? | a preference; a project never switches sound on |
| `sound.horn` | V ⌂ | | the followed ghost's horn, now and once |
| `playback.set` | V | `countdown`? | the timeline begins with it, at step -181. A preference |
| `ghosts.add_horn`, `ghosts.remove_horn` | E | `ghost`, `from_step`, `to_step` | for ghosts without buttons; else it is a press |
| `camera.choose` | V | `camera`? (`near`, `bumper`, `far`, `next`), `when`? (`driving`, `watching`), and for that one `loops`?, `jumps`?, `boosts`?, `finish`?, `reversing`? | which of the game's cameras goes with the car, and what it does by itself (R2.11). A preference. It does not switch the view to it. The answer is how all of it stands. The widening on boost pads is `boosts` here, and nothing of `effects.set` |

### R3 Driving and recording (M15)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `drive.start` | V | `skin`?, `against`?, `short`?, `place`? (a try from any cell, in which nothing counts), `run_up_steps`? (a try at full speed: so many steps are driven before with the accelerator held; nothing counts, and a restart leads back there) | **All of this group but `ghosts.check` is built**, for the 90 races, the 15 platform tracks, the 15 puzzles as they are given and, in the app, tracks that somebody has built. The track's own car at the countdown; the shown ghosts drive along. Answers with the `job` that makes the ground. A person's drive begins when the picture is there; a program's waits, paused, for `drive.resume` or `drive.step`. Until the job is done the caller's other calls are `not_ready`. Meanwhile others' `playback.play`, `.seek`, `.step` and `drive.*` are `busy` (`why`: `driving`), the driver's own `.play` and `.seek` `not_now`. The person at the app can always take the wheel or stop. `skin`: one that no ghost here wears, if left out. `short`: as in `drive.restart` |
| `drive.hold` | V | any of `left`, `right`, `accelerate`, `brake`, `down`, `up`, `respawn`, `restart`, `horn`: true or false | held until changed, for one step at least |
| `drive.step` | V | `steps` | exactly so many updates with the buttons that are held, or back; at most 10 800. It counts from the drive's end, also while the physics lab looks back. Going back over the finish holds the person's drive, as `drive.back` does. The answer has `driven`, which can be fewer, and `state` as in `drive.get` |
| `drive.pause`, `drive.resume` | V | | |
| `drive.back` | V | `steps` | back in time; what was driven since is gone. It undoes the console's restart, too |
| `drive.from_here` | V | | the same to the step that the physics lab looks at (`physics.step`); then it waits. `not_now` if the end is shown |
| `drive.restart` | V | `keep`?, `short`? | from the countdown, also after the finish. The clock runs on if it was running, else it stands. `short`: from its last second. The two before it are driven at once with the pedals that are held, and are in the drive like any other; steering that is held counts from then on |
| `drive.stop` | V | `keep`?, `name`? | keeps the run as a ghost, finished or not; that part is an edit of its own. What cannot be kept is an error, and driving goes on |
| `drive.keep_last` | V | `name`?, `fastest`? | **The person's**: `not_allowed` for programs in the app ([scripting.md](scripting.md) 8). Makes a ghost of the person's last finished drive that they have not kept, whatever took it away: a restart, going back, another track. Or with `fastest` of their best one, on a platform track the one with the fewest retries: of each track the last and the best are held, of two that are as good the earlier, also one that was left on purpose; the last is always the newest. `drive.get` has them as `last` and `fastest`. In the app there are none as long as finished drives are stored by themselves ([hunting.md](hunting.md) 3) |
| `drive.bring_back` | V | | **The person's**: `not_allowed` for programs in the app ([scripting.md](scripting.md) 8). Brings back the kept drive that was undone last, with its number and name |
| `drive.take_over` | V | `ghost`, `at` | everything before that moment is the ghost's; it has to be before the finish. It waits paused. `needs_buttons` unless they are `same`; `not_ready` while they are tried |
| `drive.set_keys` | V | `does`, `keys` | the person's keys for `left`, `right`, `accelerate`, `brake`, `air_brake`, `respawn`, `horn`, `restart`, `back`, `pause`. `null`: the usual ones. Keys are named by their place, as on an American keyboard. **Only the person can:** `not_allowed` for everybody else. Kept with their other choices ([library.md](library.md) 7.6) |
| `drive.get` | Q | | `state` (`nobody`, `preparing`, `waiting`, `driving`, `paused`, `refused`, `over`, `full`), who, against, step, `waits_at_step` while the lab looks back, `position_m`, race time, km/h, lap, respawns and whether they count (`counts_respawns`: a platform track), last split with gaps, finish, `won`, `refused_piece`, `late_steps`, and `events` of this attempt: `started`, `split`, `put_back`. Afterwards `kept`; `last` and `fastest` that are held |
| `ghosts.get_buttons` | Q | `ghost`, `from_step`?, `to_step`? | `presses`: `button`, `from_step`, `to_step`; the countdown is below 0 |
| `ghosts.check` | J | `ghosts` | not needed so far: it happens by itself, once for each ghost with buttons, while nobody drives; `ghosts.get` tells |

### R4 Many ghosts (M13)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `ghosts.set` | E | also `name`?, `skin`?, `colour`?, `opacity`?, `name_tag`?, `offset_steps`? or `offset_by_steps`?, `offset_each_steps`?, `tags`? or `add_tags`? and `remove_tags`?, `locked`? | **Built**, for any number at once; `null` puts a part back. A locked one takes no edit but `shown`, `locked` and `ghosts.move`. `name`: 1 to 64 letters, not for medals; `skin`: 0 to 15; `colour`: `#ff8800`; `opacity`: 0.05 to 1; offsets: -108000 to 108000; at most 8 tags of 24 letters. What a medal has is for the open track. At most 500 of the project's can be shown on one track, else `too_large` |
| `ghosts.select` | V | `ghosts`?, `how`? (`set`, `add`, `remove`) | **Built.** What `"selected"` means; without `ghosts` nobody |
| `ghosts.duplicate`, `ghosts.remove` | E | `ghosts` | **Built.** A medal cannot be removed, only hidden: a list with one in it fails as a whole, `"own"` does not. Its duplicate is a reference |
| `ghosts.move` | E | `ghosts`, `before` or `after` | **Built.** The order in the list. Several come in the order in which they are named |
| `ghosts.import` | J | `from`, `name`?, `track`?, `while_you_are_here`?, `tags`? | one edit. `while_you_are_here`: in the app it leaves the track with whoever has brought it, unless the person has worked on it or kept it, or a run was made of it (`--ghost` with `--join`). Answers at once with `job` and `ghost`, the number it will have; until it is there, asking for that is `not_ready`. `edit.undo` right after it calls it off. Built for `from: { "bytes" }` in base64, up to 4 MiB, and the open track; with our block it has its buttons and its paint, and is refused on another track by the track's layout (`another_track`, with `track` if it is one of the game's). Later `needs_track` with fitting tracks if the file does not say |
| `ghosts.export` | Q | `ghost`, `to`, `overwrite`? | the game's format. `not_the_games_physics` for changed physics. **Built** for one `ghost`: the file in base64 or at a path, with its buttons and the paint it wears now |
| `ghosts.export_csv` | Q | `to`, `ghosts`?, `all_tracks`?, `overwrite`? | **Built**: the text of the table ([ghost-list.md](ghost-list.md) 4), or a file |
| `ghosts.preview_csv` | Q | `from` | **Built**: per row the ghost, its `name`, and `changes` with `column`, `from` and `to`, or a `problem`; `unsure`: how many are named by nothing but their number; `elsewhere`: rows of other tracks. Changes nothing |
| `ghosts.import_csv` | E | `from` | **Built**: one edit; none if a row is wrong. Ghosts are found by the lasting `id` in the table; `refused_file` with `why`: `another_track` |
| `ghosts.get_gaps` | Q | `ghost`, `against`, `by` (`race`, `timeline`) | **Built**: at every checkpoint, and what was lost in the section before it |
| `crowds.open` | R | `from`, `name`? | **Built.** A ghost pack ([crowds.md](crowds.md)) of up to 8 MiB onto the open track: `refused_file` with `why`: `another_track`, `damaged`, `newer`, `not_recognised`. Not undone |
| `crowds.set` | R | `crowd`, `shown`?, `most`?, `part`?, `colour`? (`rank`, `training`, `time`, `points`, `paint`), `lines`? | **Built.** Not undone. If one of them is wrong, nothing changes |
| `crowds.list` | Q | `best`? | **Built.** How many of how many are seen, what is still to come and what is left out, and the best tries |
| `crowds.keep` | R | `crowd`, `number`, `name`? | **Built.** One try as an ordinary ghost, with its buttons and the word that a program drove it. Its step is that of `ghosts.import` |
| `crowds.remove` | R | `crowd` | **Built.** Off the track; no file is touched |

**How many were meant:** `ghosts.set`, `.move`, `.remove`, `.import_csv` and `lines.set` answer with `count`. A filter may find nobody: that is 0, and no error.

**Ghosts by a filter:** wherever `ghosts` are named, `{ "kind"?, "tag"?, "name"?, "shown"?, "locked"?, "finished"?, "faster_than_s"?, "retries_at_most"? }` is possible instead of a list.

### R5 Input editor (M16)

Designed in [editor.md](editor.md). A run is a ghost whose buttons can change, with a number like `g13`: `ghosts.*`, `lines.*` and `drive.take_over` work for it, and `ghosts.get_buttons` tells its presses. **All of this group is
built.** Steps are the run's own, with the countdown from -181 on.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `timeline.open` | V | `ghost` | its buttons, or the steering of one without. The clock, the camera and the details follow it; with buttons the race begins with its countdown |
| `timeline.close` | R | | a run in which nothing was changed goes with it, without a step, unless somebody can still do something again with it |
| `runs.add` | R | `of`, `name`?, `open`? | makes a run beside a ghost, or a variant beside a run, and answers with `run`. Without `open` the window stays as it is. Y behind the beginning is left out. `needs_buttons` unless they are `same`, `not_ready` while they are tried. At most 20 |
| `runs.set_presses` | E | `run`, `from_step`, `to_step`, `presses`, `buttons`? | replaces what these buttons do in this stretch, and says how the run ends now. Drawing, stretching, deleting and pasting are all this. A press is `{ button, from_step, to_step }`. No `restart`: a run begins once. `too_large` if the presses are together longer than all buttons held for the whole stretch |
| `runs.move_presses` | E | `run`, `from_step`, `to_step`, `by_steps`, `buttons`? | to a later or an earlier time, in place of what they did there |
| `runs.insert_steps` | E | `run`, `at_step`, `steps` | what is behind it happens later |
| `runs.delete_steps` | E | `run`, `from_step`, `to_step` | what is behind it happens earlier |
| `runs.hold_last` | R | `run` | the buttons of the last step stay held until the finish; `not_now` if it is not reached within 10 s |
| `runs.keep` | R | `run`, `name`? | an ordinary ghost with the same number, with the buttons up to where the drive ends. Undo makes it a run again |
| `runs.discard` | R | `run` | undo brings it back |
| `runs.get` | Q | `run`, `at_step`? | `state` (`driving`, `finished`, `no_more_buttons`, `too_many_pieces`, `back_to_start`, `waiting`), `changed_from_step` (the buttons), `differs_from_step` (the car), finish and splits with gaps to the original, `retries` up to there (on a platform track, else `null`), `missed`, `driven_to_step`; with `at_step` also `car`: `position_m`, `velocity_m_per_s`, `kmh` and `direction` before that step |
| `runs.try` | Q | `run`, `variants`, `until_step`?, `at_step`?, `along`?, `most_steps`? | drives variants without touching the document: `tried`, `best` (the number of the best one, from 0 on: by the finish as the app rates it, on a platform track fewest retries, then time; without a finish by `progress_m`) and, for each, state, finish, `retries` (on a platform track, else `null`), splits, `progress_m` along the way of another ghost, and the car at `at_step`. 10 000 steps in a call beside a window, 100 000 without one, or `most_steps`: at most 100 000, and 20 000 beside a window (editor.md 6) |

`R`: a step that is undone like an edit, but needs more than the document to be made. `drive.stop { keep }` after taking over a run puts the drive into that run.

### R6 and R11 Scripting (M18)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `connections.list` | Q | | Not built, and perhaps never: who has joined is shown in the app, to the person |
| `connections.set` | V | `on`? | **only the person**: the switch in the card of **Programs and AI** |
| `connections.stop` | V | `connection` | **only the person**: the button **Stop** |

### R7 Video (M19)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `video.get_plan` | Q  | as `video.export`, without `to` | **Built** in the app ([video.md](video.md)). Length, pictures, about how many bytes (mostly fewer, and at times a little more), whether it is possible here and has sound. A program waits while the encoder is tried; with `wait: false` it is `not_ready`. `busy` while the person drives |
| `video.export` | J  | `to`: `{ "app": NAME }`, `from_step`?, `to_step`?, `countdown`?, `size_px`?, `rate`?, `quality`?, `speed`?, `sound`?, `music`?, `without`? (`race_display`, `names`, `lines`, `markers`), `kind`? (`mp4`) | **Built** in the app, for programs that have joined ([scripting.md](scripting.md) 8.7). A copy of the race on the screen, so whatever changes meanwhile is not in it. It goes into the folder that the person has chosen, under a name that is free: `file` has the real one. 20 GB each time joining is switched on. When it is there `sound` says whether that is `inside`, a `file` beside it or `none`, and `warning` what of it is not as it was wanted. Without a window `unavailable` (`needs_app`) |

### R8 Lines (M13)

Built and described in [lines.md](lines.md): what a look is made of, what the colours stand for, where a line runs.

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `lines.set` | E | `ghosts`? (without: for all that have no choice of their own), `shown`?, `width`?, `width_in`? (`screen`, `world`), `opacity`?, `through`? (`hidden`, `faint`, `full`), `part`? (`whole`, `driven`, `next`, `trail`), `next_s`?, `trail_s`?, `colour`?, `legend`?, `as_all_others`? | `colour`: `own`, one like `#ff8800`, or `{ by, stops, range }` |
| `lines.get` | Q | `ghost`? | as `lines.set` takes it |
| `lines.get_legend` | Q | `ghost`? | what the colours stand for, and their unit |

`by` is `speed`, `acceleration`, `slide` or `height`; `gap` comes later.

### R9 Physics lab (M17)

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `physics.open`, `physics.close` | V | | the lab of the followed ghost, or of whoever drives. Built |
| `physics.set_overlays` | V | `forces`?, `speed`?, `contacts`?, `grip`?, `collision`?, `surface`?, `checkpoints`?, `hit_lines`? | `null`: as at first. A preference. Built |
| `physics.step` | V | `steps` | another whole step; then pauses. The caller's own drive is only looked into: it stays whole and waits at its end (`waits_at_step`), and `drive.resume` goes on from there. Built |
| `physics.step_stages` | V | `stages` | the same by so many of the ten stages of a step, and on into the next one. Built |
| `physics.get_step` | Q | `ghost`?, `at`? | the car after a step: place, speeds, gear, wheels and what they touch, grip, forces as accelerations. `how`: `exact`, or `estimated` with `why` and what is `unknown`. Built |
| `physics.explain` | Q | `ghost`?, `at`?, `stage`? | sentences, and each stage's equations: formula, numbers, units, and where each value is from. Built |
| `physics.get_graph` | Q | `ghosts`, `values`, `from_step`?, `to_step`? | |
| `physics.try` | E | `run`, `grip`?, `gravity`?, `engine`? | a run of its own, marked *not the game's physics* for good |

How all of this works: [physics-lab.md](physics-lab.md). Lessons (R9.7) are scripts of commands and need none of their own until one is written.

### R10 Training (M20)

Training itself runs in Python with `tmds-py`, straight on `tmds-sim`. The studio watches. Its commands are designed with M20.

**Left out until somebody needs them:** presets of effects and lines as commands (the app's buttons can send `effects.set` and `lines.set` with the
values), undoing for others.

## 4. Events

An event says that something changed, not what everything is now. Each has the session's id and the revision.

| Event | When | Data |
|---|---|---|
| `document.changed` | after an edit, undo or redo | which parts, ids, who |
| `view.changed`, `camera.changed` | | |
| `track.opened`, `track.closed` | | track |
| `playback.changed` | play, pause, seek, speed, end reached, begins or ends waiting | state, step |
| `playback.position` | while playing, at most ten per second | step, race time |
| `files.changed`, `library.changed`, `project.changed` | | ids |
| `jobs.changed`, `jobs.finished` | **Built.** the first for videos, at most four times a second, and at once when something holds it back or does not any more, or when it is made again | `job`, `done`, `of`, `waits_for`, `attempt`; `job`, `state`, `ghost` |
| `rights.changed` | **Built.** the person has allowed something in the app, or taken it back | `app`, as in `app.hello` |
| `notices.added` | | notice |
| `drive.checkpoint`, `drive.finished` | M15 | step, race time |
| `events.missed` | the reader was too slow | how many |

## 5. Errors

`data.kind` is what a script goes by. The number is for clients that want one, and the exit code for the command line. **An error looks the same wherever it is told**, as the answer to a
call or inside `jobs.get`:

```json
{ "code": 1008, "message": "\"Hide silver\" cannot be undone: ...", "data": { "kind": "conflict", "by": "c3" } }
```

| `kind` | Code | Exit | Meaning, and what is in `data` |
|---|---:|---:|---|
| (JSON-RPC's own) | -32700, -32600 | 2 | broken JSON |
| `no_such_command` | -32601 | 2 | |
| `invalid` | -32602 | 2 | wrong parameters; `field`, and `min` and `max` for a number outside its limits |
| `internal` | -32603 | 12 | our own mistake |
| `not_found` | 1001 | 3 | no such ghost, track, file, job |
| `not_now` | 1002 | 4 | not in this moment. `why` always, like `no_track`, `you_drive`, `locked`; and if something is missing first, `needs`: `game`, `track`, `ghost`, `run` |
| `not_ready` | 1016 | 4 | still being worked out, also a ghost that is being imported: `job` |
| `needs_buttons` | 1003 | 5 | `ghost`, `why`: `medal`, `plain_file`, `damaged`, `newer`, or `differs` and `not_checked` for buttons that do not give the ghost's drive; later `instead` |
| `needs_track` | 1004 | 5 | `fitting`: tracks to choose from |
| `refused_file` | 1005 | 6 | not one of ours, damaged, packed, or too new; `why`: for ghosts `not_recognised`, `empty`, `another_track`, `damaged` and `newer` (our own part of the file cannot be read, so nobody can tell the track) |
| `too_large` | 1006 | 6 | more than a limit allows: `limit`, `what` |
| `not_the_games_physics` | 1007 | 5 | such a run cannot be a ghost file |
| `conflict` | 1008 | 7 | somebody has changed it since (`by`: `person`, `c3`), or what a job was for is gone |
| `unsaved_changes` | 1009 | 7 | |
| `exists` | 1010 | 7 | the target is there and `overwrite` was not given (built) |
| `occupied` | 1017 | 7 | another block is there and `replace` was not given; `by` lists what is there (built) |
| `not_allowed` | 1011 | 8 | this caller, folder or address may not. `why`: `no_right` with `right`, `folder`, `link`, `game`, `tool`, `persons_track` |
| `unavailable` | 1012 | 9 | this host, computer or browser cannot; `why`, such as `no_window` (with `instead`), `no_files`, `not_here`, `no_dry_run`, `other_version`, `only_in_the_cloud`, `storage_refused`, `newer_version`, `no_gpu`, `no_encoder` |
| `cancelled` | 1013 | 10 | a job was called off (built for imports) |
| `busy` | 1014 | 11 | try again later: too many waiting calls, somebody is driving, or another window holds the library (`why`: `library_in_use`) |
| `failed` | 1015 | 1 | the system said no; `why`: `storage_full`, `cannot_read`, `cannot_write`, `gpu_lost` |

Exit code 0 is success. Codes and kinds are never used again for something else.

## 6. The commands of `tmds` today

They stay, with their output and options: people have scripts that use them. Inside, each becomes one of the queries or exports above as soon as
its group exists (last column of 2). New ones come through `tmds call <method>`, `tmds run <script>`, `tmds rpc` and `tmds mcp`, not as more hand-written
subcommands. `--json` of the old ones keeps its form; that of the new ones is the command's result.
