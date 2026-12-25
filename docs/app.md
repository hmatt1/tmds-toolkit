# tmds-app

The viewer, built with `eframe`/`egui` on the **wgpu** renderer. It runs as a native desktop app and in the
browser. On the web it is **WebGPU only**: there is no WebGL2 fallback.

Files are only ever read locally. The app has no game data of its own and never uploads anything. It keeps copies of the game and
of saves for the next visit, on this device, unless that is not wanted ([Files and the library](#files-and-the-library)).

## Run natively

```powershell
$env:CARGO_TARGET_DIR = "target/w"      # the one build folder
cargo run -p tmds-app                            # the game it has kept, or the start page
cargo run -p tmds-app --release -- <file>        # opens <file> at start (handy for large files)
cargo run -p tmds-app --release -- <file> --view Tracks          # then shows a whole-ROM view by its title
cargo run -p tmds-app --release -- <file> --view Tracks --select sta/easy/0   # ... and one of its items
cargo run -p tmds-app --release -- <file> --view Tracks --select sta/easy/0 --ghosts gold,silver --time 12.5
cargo run -p tmds-app --release -- <file> --view Tracks --select sta/easy/0 --ghosts gold --film race.mp4   # saves a video, and closes
cargo run -p tmds-app --release -- <rom> <save> --view Tracks --select save/3   # a track you built, by its slot (s2/3: of the one with this id)
cargo run -p tmds-app --release -- --view Blocks          # without a file: the options are for the game that is kept
cargo run -p tmds-app --release -- <file> --view Blocks --select sta/0x07
cargo run -p tmds-app --release -- <file> --view Cars --select desert/3
cargo run -p tmds-app --release -- <file> --view Pictures --select "Main menu"
cargo run -p tmds-app --release -- <file> --view Sounds --select "Horn 3"
cargo run -p tmds-app --release -- <file> --view Texts --select "new track"
cargo run -p tmds-app --release -- <file> --open <path> --tab 0  # or selects an entry (case-insensitive) and a tab
```

Files on the command line are open for this run and never kept. `TMDS_LIBRARY_DIR` chooses another folder for what the app keeps (in `tmds-toolkit-library` there); set it for
everything automatic (screenshots, timing), or that uses your own library.

The startup options (native only, `app::Startup`) apply once the file has loaded, or the kept game, and the save, if one is given beside the ROM (in
either order): `--open` selects an entry in the
file list, `--tab N` picks the selected file's tab (0-based; the hex view comes last), and `--view` switches to a
whole-ROM view (`Files` for the game's files). Without options the supported ROM opens on **Home**; `--open` and
`--tab` without `--view` mean the file browser. `--select <name>` (with `--view`) then picks an item of that view
(`SourceView::select`): in **Tracks** a track by its name in the game's files (`sta/easy/0`, `pla/hard/2`,
`puz/easy/1`, `tracks/prebuild0`; a puzzle's `-Layout` shows its puzzle) or a track of an open save by its slot, 0 to 59 (`save/3`: of the save that was given, or else of the first one; `s2/3`: of the one with this id), in **Blocks** a block by environment and id
(`sta/0x07`, `rally/45`), listed in its editor folder, in **Cars** a car and its skin as the view numbers it, from 1 to 16
(`desert/3`; its folder in the files is 2), and if wanted how it is shown: `desert/3/race` (the default), `/others`, `/shop` or
`/choose`, in **Pictures** a title (`Main menu`) or the game's name of a picture (`HUD/Cell/HUD_Small`; with `#3` one picture of a
sprite file; `text#Hello` writes a text), in **Sounds** a title or a name in the files (`driving/countdown_1`), in **Texts** a
text's name or else words to search for. Case does not matter. On a race, `--ghosts <medals>` shows these ghosts
(`gold,silver`; the camera is behind the first) and `--time <seconds>` puts them at a race time, paused (`SourceView::ghosts`).
Anything not found becomes the error line
and is printed to stderr, without repeating what was typed: it can be a path in the wrong place.
They make documentation screenshots reproducible: several in `docs/images/` were captured this way. Those with drives and many ghosts are painted by the app
without a window, as `app_review_renders.rs` does it.

On Windows and Linux the app first tries Vulkan alone, on a real graphics card (`app::start_with`). If there is none, it starts everything there is and lets wgpu choose, as it always did before; on
Windows that is Vulkan, DX12 and OpenGL. Set `WGPU_BACKEND=dx12` (or `vulkan`, `gl`) to force one; then, and with `WGPU_POWER_PREF` or `WGPU_ADAPTER_NAME`, Vulkan is not tried first.
Until the game was open it took 560 to 740 ms with Vulkan, 910 to 1,170 ms with everything at once, and 730 to 910 ms without Vulkan (five starts each in turn, on a computer that was not quite idle).
There is no window before that is done. Normally that is about a second; while another program keeps the graphics card busy (a CUDA experiment, many programs that start at once)
it has taken more than a minute. After 3 s the terminal therefore says "Starting the graphics…". The active backend is shown in **Settings** and printed to stderr at start
(`tmds-app: wgpu backend Vulkan (...)`).

Linux needs no extra dev packages to build: winit loads X11 and Wayland libraries at run time.

`--film <file>` (with `--view Tracks --select`) saves the race that the other options show as a video and closes the app: the exit code is 0 if it is there, 1 if not, with a line that says why, and 3 if it is there under another name, such as `race 2.mp4` because the old one is open in a player. If a track or ghost was not found, nothing is filmed.
`--film-with '{ "size_px": [1280, 720], "rate": 30 }'` takes the parameters of the command `video.get_plan` (`tmds commands video.get_plan`). The file has to end in `.mp4`, or be a new folder with `"kind": "pictures"`. One that is there stays, unless they have `"overwrite": true`.
What does not go on for five minutes is given up. Drives that are kept nowhere are asked about before the window closes, as always.

## Run in the browser

You need the wasm target (already in `rust-toolchain.toml`) and [trunk](https://trunkrs.dev):
`cargo install trunk --locked`. Trunk downloads matching `wasm-bindgen` and `wasm-opt` builds itself.

```powershell
cd crates/tmds-app
$env:CARGO_TARGET_DIR = "../../target/w"   # optional; relative to crates/tmds-app
trunk serve --release                             # http://127.0.0.1:8080/
trunk build --release                             # static site in crates/tmds-app/dist/
```

Neither has a service worker. The published site gets one from `python tools/site/worker.py crates/tmds-app/dist` ([offline.md](studio/offline.md)).

`trunk serve` without `--release` also works (bigger, slower wasm). The page must be served from `localhost`
/`127.0.0.1` or over HTTPS: browsers only expose WebGPU in secure contexts.

### Licences

The website carries other people's libraries and fonts, and nearly all of them want their licence to come along. `licences.html` has them: `tools/licences.py` makes it out of the packages themselves, after the build in `pages.yml`, so it is never
older than the site. It lists what is in the WebAssembly, and not what only the desktop app or the building needs. CI runs the script as well: a new library whose licence nobody has read, or with a font that nobody has looked at, stops there.
A build of one's own has no such page, unless one runs `python tools/licences.py crates/tmds-app/dist`.

A small link on the start page and on *Library* opens it in a tab of its own. The app never loads it, and no service worker stores it: without a network the link leads nowhere.

### Startup and the "no WebGPU" screen

egui itself is drawn through wgpu, so without WebGPU the app cannot draw anything at all. The fallback screen
is therefore plain HTML/CSS in `index.html`, not egui:

1. Trunk's default auto-start loader is replaced (`pattern_script` in `Trunk.toml`). The page only gets a
   `window.tmdsStart()` function, and nothing is preloaded.
2. A script in `index.html` checks `navigator.gpu` and `await navigator.gpu.requestAdapter()`. If either is
   missing or null, it shows the home screen instead and never downloads the wasm. The home screen has the
   project name, what the app is, the "Your browser doesn't support WebGPU" notice, browser suggestions and the
   "bring your own ROM, nothing is uploaded" note.
3. Otherwise it calls `tmdsStart()`. This imports the wasm, then calls the exported `start_app(canvas_id)`
   (`src/main.rs`). If that promise rejects (for example wgpu cannot create a device), the same screen is shown
   with the error inside a "Technical details" element.
4. A panic after startup calls `window.tmdsShowFailure(message)` from the Rust panic hook, which swaps the dead
   canvas for the screen in its crash form: the crash message and its details only, without the browser
   suggestions (WebGPU worked, so another browser is not the fix).

The screen uses no external fonts, scripts or CDNs. It works offline and fits phone widths.

To test it in Chrome, start it with `--disable-features=WebGPU`, or hide `navigator.gpu` from the page.

## Layout

- **Top bar** ([studio/layout.md](studio/layout.md)): the places **Home**, on which a game opens, **Tracks**, **Replays**, **Build**, **Programs and AI**, **Library** and
  **Explore the game**, which leads to the other whole-ROM views (**Blocks**, **Cars**, **Pictures**, **Sounds**, **Texts**) and to **Game files**; then **+ Add file** (the native file
  dialog / the browser's file picker via `rfd`) and **Settings**. On a phone they are at the bottom, some of them behind **More**, and not there while a track is open; on its side they are in a
  column at the left. Files can also be dropped anywhere on the window, a ROM and a save together (at most 4 at a time; more are counted, not read). A new visitor sees no bar yet, only the
  start page.
- **Under the bar,** on every page but Home: the way back, with where it leads, and the name of the page.
- **Below it:** for a single file a line with the way back, and messages, each until it is dismissed: what was done with a file, or why it was not
  opened, with a button for what can be done about it.
- **Left** (in Game files, and for a single file): the entries of the current `DataSource`, as a directory tree. Typing in the filter box switches to
  a flat, virtualized list of matching paths. On a phone (a window under 560 points) the file has the width to itself, and **List**
  above it opens the list in its place; a tap on a file, also on the open one, shows it.
- **Centre:** information about the selected entry (key/value lines from the source), then tabs: the
  format-specific viewers the registry picks for the file (below), and **Hex** for every file. On a
  phone the information lines (which get 30 % of the height at most), long names and the details of a model scroll in their own area,
  and the model viewer's side panel is behind **Details**, in the picture's place.
- **Bottom:** a line only while there is something to say: load progress, a video that is being made, a new version. The **active wgpu backend** (`WebGPU`, `Vulkan`, `DX12`,
  `Metal`, `OpenGL`), the adapter and the timings of the last load are in **Settings**, under *About*. A GPU error nothing
  else caught shows there in one line (hover for the whole text) until it is dismissed.

## Code map (`crates/tmds-app/src`)

| File             | What                                                                                     |
|------------------|------------------------------------------------------------------------------------------|
| `main.rs`        | Native `main`, and the wasm `start_app` export with its panic hook.                      |
| `app.rs`         | `TmdsApp` (the window, startup options, status bar) and the wgpu setup (`wgpu_options`). |
| `files.rs`       | The file browser: tree, filter, information, tabs. One for the game, one for a single file. |
| `library/flow.rs` | A part of `app.rs`: what happens with files that come in, the bars, pages and messages.  |
| `places.rs`      | A part of `app.rs`: the bar with the places, the way back, and the pages *Home*, *Replays*, *Build*, *Programs and AI*, *Explore the game*, *Settings* and *More*. |
| `library/pages.rs` | The start page and the Library page. They draw, and say what was clicked.               |
| `library/bin.rs` | A part of `flow.rs`: the recycle bin. Only the person at the window deletes for good, after a question. |
| `library/on_track.rs` | A part of `flow.rs`: one ghost in two places. Compares the library with the session in every frame, stores what is driven, and puts stored ghosts on their track. |
| `library/mod.rs` | `Library`: gives jobs to the store, away from the UI, and has the last known list.        |
| `library/hunting.rs` | A part of `flow.rs`: finished drives that go into the library by themselves, and the line that says how many are not stored. |
| `library/tries.rs` | A part of `flow.rs`: how often somebody has begun on each track, added to the library's list. |
| `library/best.rs` | A part of `flow.rs`: the person's best drive on the open track, whose the ghosts are, which of them are switched on, and which drives can go when the library is full. |
| `library/remembered.rs` | A part of `flow.rs`: what somebody has chosen comes out of the library, and goes into it shortly after a change. |
| `films/` | The video that is being made while the app goes on: `mod.rs` the turns and the line at the bottom, `making.rs` the encoder and the files, `offers.rs` what this computer can do, `command.rs` the commands, `at_start.rs` `--film`. Design: [studio/video.md](studio/video.md). |
| `tracks/film.rs`, `film_card.rs` | The race on the screen as pictures and sound of a film; the card **Save as video**. |
| `stays.rs` | What a view says of its choices, one line for each; `stays_tests.rs` fails for one that nobody has decided on. |
| `library/index.rs`, `rules.rs` | The list of what is kept, as JSON; names, sizes, and whether a save is a newer version. Pure. |
| `library/bundle.rs` | The library as one file: writes it, and reads it with limits, as it may come from a stranger. Pure. |
| `library/ghost.rs` | What a ghost file is known by, its time, the fingerprint of its track, and which of the game's races it is of or fits. Pure. |
| `library/store.rs`, `folder.rs`, `web.rs` | What a store does; the desktop's folder; the browser's IndexedDB. |
| `library/{folder,pages,flow}_tests.rs` | Interrupted writes, several windows, files of others; the pages at three widths; the whole app. |
| `library/{bundle,ghost,share}_tests.rs` | Hostile library files; what is no ghost; exporting, importing and ghosts in the whole app. |
| `library/on_track_tests.rs` | Drives and ghosts in the whole app: kept, back the next time, undone, renamed and moved to the bin in both places (needs a ROM). |
| `library/{bin,bin_folder}_tests.rs`, `live/` | The recycle bin in the whole app and on the disk, stopped after each write; `live/` is the store of the last version without a bin, frozen for these tests. |
| `library/browser_tests.rs`, `browser_eyes.rs`, `../tests/browser/` | The browser's store, and a visitor's way through the whole app, in real browsers ([below](#the-library-in-real-browsers)). |
| `../build.rs`, `../icon.ico`, `../../../tools/downloads/` | The icon and the version of the `.exe`, and the ready-made downloads ([downloads.md](studio/downloads.md)). |
| `site.rs`, `../web/`, `../../../tools/site/` | A new version of the site and installing it, as the page tells the app; the service worker, its switch, `repair.html`, manifest and icons; what writes them into a build ([offline.md](studio/offline.md)). |
| `intake.rs`      | What an opened file is: the ROM, a save, a single file of the game, or something we don't open, and why. |
| `app_save_tests.rs` | The whole app with made-up saves: any order, wrong files, a phone's width, the marker tests. |
| `data_source.rs` | The `DataSource` seam, and `LoadedFile` (a single file of the game, shown as one entry).    |
| `rom_source.rs`  | `RomSource`: the supported ROM through tmds-core (NitroFS files and the game's VFS files). |
| `loader.rs`      | Reading picked or dropped files off the UI thread, one at a time, and the SHA-1 computed in time slices. |
| `host.rs`        | The session's link to the world: real time, a thread for its jobs, calls from other threads.   |
| `tracks/editor/`  | The input editor under the picture: a ghost's buttons on a timeline ([design](studio/editor.md)). |
| `host/pace.rs`   | Even time out of the trembling moments at which pictures are asked for.                      |
| `host/goes.rs`, `library/left.rs` | Web: a tab that is hidden or closed puts finished drives that are not written yet into `localStorage`; the next visit stores them. |
| `host/leave.rs`  | Web: the browser's question before a page is left with drives that are stored nowhere, or while something is being stored. |
| `drives.rs`      | A part of `app.rs`: drives that are stored nowhere are named before a game is closed or forgotten, and before the desktop's window closes. |
| `host/pads.rs`   | Gamepads: the browser's interface, `gilrs` on Windows and macOS, none on Linux.             |
| `widgets.rs`, `keys.rs` | The widgets and keys of views that have moved to the session: each sends a command. The keys for driving go to the session directly. |
| `hex_view.rs`    | The virtualized hex view.                                                                 |
| `viewers/mod.rs` | The viewer registries: per file (`Viewer`, `REGISTRY`, `viewers_for`) and whole-ROM (`SourceView`, `SOURCE_VIEWS`). |
| `viewers/lua.rs` | The Lua chunk viewer: value tree and disassembly (tmds-core `lua`).                       |
| `model_view/mod.rs` | The model viewer (`.nsbmd`): load context, presets, orbit view, side panel, gallery.   |
| `../../tmds-models/` | tmds-core's models as tmds-render's input (`adapter.rs`), put together as blocks, cars and tracks, and written as `.glb` files ([design](studio/models.md)). Shared with `tmds`. |
| `model_view/save_card.rs` | **Save as 3D model…**: the button and its card. Each view has a `save_model` that says what it shows (`blocks/`, `cars/`, `tracks/save_model.rs`). |
| `model_view/glb_view.rs` | An opened `.glb`: a changed block or car beside its original, or any model beside a car ([design](studio/model-import.md)). |
| `tracks/my_block.rs`, `my_block_ui.rs` | A changed block in the place of the game's on a track: its draws; the line above the picture, and which track has it. Only a matter of drawing ([design](studio/model-import.md) 13). |
| `model_view/library.rs` | The game's files by their names, and a model with the files it is loaded with. No egui. |
| `model_view/camera.rs` | The orbit camera, and the mouse and touch input over a 3D view.                      |
| `model_view/rom_tests.rs` | ROM tests: all models through the adapter, headless renders, review PNGs.        |
| `../../tmds-render/tests/common/mod.rs` | Tests only (`test_gpu`): the one GPU device the GPU tests share.   |
| `test_ui.rs`     | Tests only: runs a view's real UI with made-up input and paints it with egui-wgpu.         |
| `blocks/mod.rs`  | The Blocks view (whole-ROM): browser, piece model with overlays, info panel.               |
| `blocks/scene.rs` | Its view model without a GPU: names, placement transform, footprint/collision/trigger overlays. |
| `blocks/icons.rs` | The editor's small pictures for the list: one texture per environment.                     |
| `blocks/rom_tests.rs` | ROM tests: every piece view built and validated, headless renders, review PNGs.      |
| `tracks/mod.rs`  | The Tracks view (whole-ROM): list, options, cameras and their input, info panel.           |
| `tracks/picture.rs` | Draws a track from a description (cars, lines, overlays, camera) into any target. No egui, no ghosts, no clock, nor in any file it needs. |
| `tracks/held_lines.rs` | The lines a picture holds on the GPU, by their names ([design](studio/lines.md)).      |
| `tracks/fit.rs`  | Sky and clip planes for a free camera, which sees farther than the game's.                 |
| `tracks/stage.rs` | A track's models at one time of day: loading, sharing and their places.                    |
| `tracks/screen.rs` | The picture's place in the window: a target of its size, drawn again only when something changed; how far the clouds have moved. |
| `tracks/scene.rs` | Its view model without a GPU: models and draws, overlays, labels, texts, puzzle stock.     |
| `tracks/order.rs` | The order the pieces are drawn in, which shows where see-through surfaces overlap.          |
| `tracks/camera.rs` | Overview framing, free flight and the start camera.                                       |
| `tracks/pick.rs` | The page *Tracks*: all tracks in one list, with search, medals and the person's best. |
| `tracks/from_above.rs` | The small pictures of tracks there, drawn out of the shapes that cars drive on. |
| `tracks/settings.rs` | What of *Settings* belongs to driving and watching. |
| `tracks/camera_menu.rs` | The list of the game's cameras behind "Behind the car", and what they do by themselves ([formats/cameras.md](formats/cameras.md)). |
| `tracks/ghosts.rs` | What the view reads of the race in the session, and the ghosts' options that are still its own. |
| `tracks/ghost_bar.rs` | The bar: play, the timeline, which ghosts. It only reads the session and sends commands.       |
| `tracks/drive.rs` | Driving: the button, the bar, time and speed over the picture, the cards for keys and results, what can be done with a kept drive. |
| `phone.rs`, `tracks/on_phone.rs` | What a phone is and how large things are for a finger; the layout of Tracks there. |
| `back_web.rs`, `tracks/back.rs` | The phone's *back*, by an entry in the browser's history while something is open. |
| `touch.rs`, `tracks/touch_tests.rs` | The fields for the thumbs: where they are, what the fingers on them hold, what they look like. A whole race driven with them. |
| `tracks/drive_tests.rs` | Whole drives through the real UI with made-up clocks, keys and pads; with a ROM the emulator's six drives by commands, and one of them by keys. |
| `tracks/garage.rs` | Car models and paints on the GPU, shared by all cars and bounded.                          |
| `tracks/ghost_ui.rs` | Handing the race to the session, loading the ghosts' cars, their details, `--ghosts`.   |
| `tracks/ghost_list.rs` | The page **Ghosts and lines** beside the picture (**Ghosts** where there is no room for that): the list, what can be done with those that are selected, the table ([design](studio/ghost-list.md)). Its tests are in `ghost_list_tests.rs`. |
| `tracks/ghost_lines.rs` | The driven lines: whether they are shown, their look, which ones the picture holds, their scale; `ghost_lines/panel.rs` has the choices ([design](studio/lines.md)). |
| `tracks/over.rs` | What lies over the picture: the game's signs of the start, the track's labels and the ghosts' names. |
| `tracks/held_over.rs` | The pictures over the frame that a picture holds on the GPU, by their names.          |
| `tracks/ghost_tests.rs` | Ghosts with made-up files without a ROM; all 270 and the whole UI on the GPU with one; PNGs. |
| `tracks/walk_tests/` | Recorded walks through the ghosts' UI, one file and one text for each area (playback, ghosts, lines, cameras); with a ROM through the whole view, area by area; frame times. |
| `tracks/draw_log.rs` | Tests: every frame that is handed to the renderer, as text.                            |
| `tracks/picture_tests.rs` | The picture without a view or a window: any size, a hundred cars, and what it must not know. |
| `tracks/trial_tests.rs` | What the session's trial had to show: the same frame, hidden windows, two callers, no widget without a command. |
| `host/door.rs`, `host/videos.rs`, `programs.rs` | Programs that have joined: their calls between two frames; the switch, the line at the top, **Stop**, **Put back**; the folder for their videos and how much they may write ([scripting.md](studio/scripting.md) 8). Not on the web. |
| `joined_tests.rs` | A second process joins the app through the real pipe; with a ROM the examples of [scripting.md](scripting.md) as written, with the real `tmds`. |
| `tracks/rom_tests.rs` | ROM tests: every track built and validated, the UI in two languages and on the GPU, renders, PNGs. |
| `tracks/view_tests.rs` | The view's loading, drawing and input on a made-up scene, without a ROM.              |
| `tracks/own.rs`  | "Your tracks": the lists of the open saves, what is said about one of its tracks, damage in plain words. |
| `tracks/own_tests.rs` | Made-up saves in the list; with a ROM its 123 tables as custom tracks, and their pictures. |
| `tracks/build/` | The track builder: the picture and the hand, the list of blocks, the bars, their names, the test drive (`trial.rs`), puzzles (`solving.rs`) ([design](studio/track-builder.md)). |
| `cars/mod.rs`    | The Cars view (whole-ROM): list with small pictures, looks, turntable, info panel.          |
| `cars/draw.rs`   | Drawing cars, without the view: a look's models, a skin's paint, draws for any number of cars. |
| `cars/figures.rs` | The figures that compare the three cars.                                                   |
| `cars/rom_tests.rs` | ROM tests: skins differ only in the paint, all 48 in every look on the GPU, shadow, figures, PNGs. |
| `cars/view_tests.rs` | The view's UI, loading, drawing, errors and input on made-up cars, without a ROM.       |
| `pictures/mod.rs` | The Pictures view (whole-ROM): list, sheets, palettes, writing in the game's fonts, info panel. |
| `pictures/items.rs` | What it lists, in which group, and what it says about each picture; needs no ROM.         |
| `pictures/canvas.rs` | A picture large: zoom in whole steps, moving, the pattern behind transparency.          |
| `pictures/thumbs.rs` | The list's small pictures: a few per frame, only so many kept.                          |
| `sounds/mod.rs`  | The Sounds view (whole-ROM): list, waveform, when the game plays each sound.                |
| `sounds/player.rs` | Playing a recording or a piece of music: Web Audio, `cpal`, or a sentence why not.         |
| `sounds/music.rs` | A piece of music at the device's rate.                                                     |
| `sounds/wav.rs`  | A recording as a WAV file.                                                                 |
| `sounds/mixer.rs`, `feed.rs`, `output.rs`, `race.rs`, `panel.rs`, `tracks/sound.rs` | The sound of a race: [studio/sound.md](studio/sound.md). |
| `texts/mod.rs`   | The Texts view (whole-ROM): the table of all languages, search, copying.                   |
| `{pictures,sounds,texts}/{rom,view}_tests.rs` | Their UI over everything in the ROM, and on made-up files.       |
| `save.rs`        | Saving a file: a dialog on the desktop, a download in the browser.                          |

## The session

The playback of the ghosts, whom to follow, the camera behind the car and undo are in `crates/tmds-session`, which knows no UI, GPU or files
([studio/session.md](studio/session.md)). `TmdsApp` owns a `Host`. It runs in `App::logic`, before every pass of the UI and, in a hidden or minimised
window, without one: there it moves the clock by real time (egui's stands still), runs the jobs that read ghosts, and then answers the calls of programs that have joined (`Host::serve`). A view has a `Studio`: `read()` gives the state, `send(command)` queues a command. The Tracks view's picture applies them just before it
draws, everything else happens at the end of the pass.

Views that have moved use only `widgets.rs` and `keys.rs`. `clippy.toml` forbids egui's own widgets and input there; the views that have not moved
yet are listed in `main.rs`. A new file that uses the session says `#![forbid(clippy::disallowed_methods)]` and is added to the list in `tracks/trial_tests.rs`. After an
update of egui, Clippy may warn that something "does not refer to a reachable function": that part of the fence is gone then, and CI fails.

**Whoever drops the views of a game calls `Host::close_game`**, also when the same file is opened again. Else the old game stays in memory, and the next one starts with
the settings of the last. The jobs run on one thread (on the web between frames). A panic there ends its job, not the app.

**The project's own ghosts** appear in the bar, the details and the picture like the medals: kept drives, and what comes out of the library (`Session::bring_ghost`, which is no step of
anybody, so Ctrl+Z does not take it away). A program that has joined can bring in others with `ghosts.import` ([scripting.md](scripting.md)).

**What a program does is not what the person does** (`tmds-session`, `guests.rs`). Whoever stores something for the person asks the session whose it is: `Session::moved_by_a_program`, `named_by_a_program`, `persons_look_of`, `persons_choices`. A new choice in
`choices.rs` is covered by that; a new choice of a view is not, if a command can change it.

**Storing is the app's matter.** The session only says what was kept (`take_kept`), and is told where each ghost is (`set_stored`: being written, kept, only open). A view asks for more with
a `Wish`. `State::unsaved` names what is stored nowhere and is in no file that we know of.

### Checking what is drawn without a graphics card

wgpu has a backend that accepts everything and draws nothing. With it the views load, upload and draw as always, and `tracks/draw_log.rs` writes down each frame:
the target's size, camera and light, every model with its place, every line. So a change of the code that should not change the picture can be checked on any computer:

```text
WGPU_BACKEND=noop WGPU_NOOP_BACKEND=1 TMDS_WALK_DIR=<folder outside the repository> TMDS_ROM=<rom> \
  cargo test -p tmds-app --features wgpu/noop -- --include-ignored _walk_shows_the_same whole_view_with
```

Run it before and after, and compare all files it has written. They hold texts of the game, so they stay out of the repository. The picture on a car is not in them (only the
graphics card has it), nor is what the shaders make of it all. Tests that look at pixels fail there: 22 of them, before and after. The log is off unless a
test calls `draw_log::start`, since writing it takes longer than the frame.

## The `DataSource` seam

The UI never touches file formats. It only sees:

```rust
pub trait DataSource {
    fn label(&self) -> &str;                                    // e.g. the ROM file name
    fn entries(&self) -> &[Entry];                              // Entry { path, size }, "/"-separated
    fn info(&self, path: &str) -> Vec<(String, String)>;        // info panel lines
    fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, DataSourceError>;
}
```

- `entries()` is called every frame, so build the list once.
- `read()` may borrow (a zero-copy NitroFS slice) or allocate (an inflated zip member). The UI calls it once
  per selection and keeps the bytes.
- Errors come back as `DataSourceError::{NotFound, Read}`. No panics.

Two sources exist, and both can be open at once. When a load finishes, `TmdsApp::open_file` (`library/flow.rs`) gets a `LoadedFile` (name, size, SHA-1, bytes), and
`intake::sort` tells what it is, by its contents:

- **The supported ROM** becomes a `RomSource` (tmds-core): `rom/arm9.bin`, `rom/arm7.bin` and the NitroFS files
  under `rom/`, and the game's 3457 `vfs.zip` files under `vfs/` (their zip names, read through `vfs.bin`). The
  identity check (SHA-1 and size, `tmds_core::rom::identify_with_sha1`) uses the digest the loader already
  computed over the same bytes, so the 32 MiB are hashed once. The ROM and VFS tables are parsed once, when the
  source is built, and kept without lifetimes (`RomLayout`, `VfsIndex`, the zip's EOCD); each `read`/`info`
  re-attaches them to the owned bytes as borrowed views, which parses nothing.
- **A save** of the game (`tmds_core::save`) is no `DataSource`: the views get only the decoded tracks. Its bytes stay in memory while it is
  open, for the library and for **Undo** ([Your tracks](#your-tracks-a-save)).
- **A single file of the game** (a model, a script) that tmds-core parses to the end stays a `LoadedFile`, shown as one entry with
  its hex view. Its ending does not count, nor do its first four bytes alone: other programs' Lua scripts begin like the game's and
  hold the path of their source. They have another header (the game's numbers are 4-byte integers). It opens on top of the game with a
  file browser of its own, closes nothing, and **Back to …** leads to where the visitor was. Another one takes its place.
- **A ghost file** (`library/ghost.rs`) is kept in the library, and put on its track (below). It has no mark at its beginning, so its records have to be
  exactly as the game writes them, up to the size its header names, with a drive in them.
- **An exported library** (`library/bundle.rs`) is known by its first entry, and what is in it is added.
- **Everything else is refused**, whatever is open, and nothing of it is shown: it can be a save in a wrapping that nobody expects, or a
  private file that was dropped by mistake. A message says what the app opens, or, if that can be told, what is wrong: a
  packed file has to be unpacked first, other versions of the ROM and trimmed or changed copies cannot be opened, a save is damaged or
  empty. tmds-core's own text about an unsupported ROM is not repeated, since it has the header's title and the hash in it.

The loader (`loader.rs`) reads one file at a time, in the order of asking, and refuses files over 64 MiB unread: by their metadata,
in a browser by `File.size`. One that begins as an exported library does may have 256 MiB. In a browser it reads the `File` itself, because rfd's reading never returns when the browser fails.
No file's name is in its messages ("Reading the file…", "The file cannot be read"). Requests are numbered: a save that was asked for
before the same one was closed is left out, and so is every file asked for before **Forget everything**. A read that never ends (a network drive, a file that is still in the
cloud) is given up with **Cancel** beside "Reading the file…": the next file is read, and what still comes of the old one is dropped.

The ROM goes to `TmdsApp::show_game`, a single file to `show_single`.

## Files and the library

The design, with its reasons, is in [studio/library.md](studio/library.md); this is what is there today. The game, up to 20 saves and one single
file are open side by side. **The game, saves and ghosts are kept, a single file only with Keep it.**

- **First visit.** The start page has one button, **Add your game…**, and a ticked box, **Keep my game, saves, drives and settings for next time**. It takes any
  file: a save waits there for the game.
- **Next visit.** The list and the game are read while the window is made, and Tracks opens; the saves follow. Until then the window is empty
  rather than showing the start page, which would look as if the game were gone. After 0.7 s it says what it waits for, after 4 s that this takes longer than usual.
  The game is usable a moment before it is kept (about 0.1 s): who leaves the page in that moment has to add it again. The message comes when it is stored: on the desktop it is on the disk then, in a browser the browser has taken it ([library.md](studio/library.md#72-limits-and-clearing)).
- **When something is missing,** the log says what was found: `read the library: 3 things`, `there was none before` (another browser, another profile, `localhost` in place of
  `127.0.0.1`, or cleared by the browser), or `it is empty, although something was stored here`.
- **A save** is stored at once, and a message says so, with **Don't keep it**. One that has the same file name as an open one, and at least as many
  unchanged tracks as different and missing ones, is a newer version and takes its place, with **Undo**; the version before goes into the recycle bin; where only something points to that, the app asks, with
  the numbers (`rules::verdict`).
- **Library** lists what is open and what is stored, ghosts with the newest first; **Add a file…**, **Export my library…** and the box are above the list. **Move to the bin** is for what is stored (with **Undo** for the last action; the game has **Forget**), **Close** and **Keep it** for what is only
  open now, **Rename** for saves and stored files. **Forget everything** asks first, and closes everything. *Where are my files* says where they are and
  for how long. In a browser it can also ask for lasting storage, which is never done without that click.
- **The recycle bin** ([library.md](studio/library.md#15-the-recycle-bin)) has everything but the game that has left the library, whichever way, until the person deletes it: name, looks and place come back with **Put back**. Nothing empties it by itself, and no command can.
- **Ghosts** are listed with their finish time and, with the game open, their race. **Watch** opens that race and plays the ghost. Its race is known by the fingerprint of the track, if the file has
  our block, and else by laps, checkpoints and the starting place; of Stadium E4 and E5, which begin alike, the app asks which. One that fits the open race is put there at once.
- **Kept drives** (`library/on_track.rs`) go into the library as soon as somebody keeps them, by the same box, and the line under the picture says so, with **Don't keep it**. When their track is opened, the newest
  five are there, with name, paint and time; the older ones stay in the library until **Watch**. A new name, Ctrl+Z, **Bring it back** and **Move to the bin** are the same in both places, if the person does it; what a program does stays on the track.
  Finding out whose track it is takes about 30 ms once for a game, and then half a millisecond for each race.
- **Export my library…** makes one zip file of what is stored, the saves only if they are ticked (they are), the game only if it is (it is not). Added like any other file, it
  brings back what is not here already; nothing is replaced. Nothing is stored against the box. Where a ghost is from is in the file, too, and one question for the whole file asks whose its drives are: they can be a friend's. What it may look like is strict ([library.md](studio/library.md#51-export-and-import-r19)).
- **When nothing can be stored** (refused, a folder that cannot be written to, a newer version's library, storage that does not answer for 10 s)
  everything else works. The start page and Library say why. A full disk or quota is said when it happens.
- **The box** is on the Library page, too, and is remembered in a record of its own, which also outlives **Forget everything**. Until it is known, nothing is
  kept without a click.
- **Settings: everything that somebody chooses stays** (`library/remembered.rs`; the list, and what does not stay and why, is in [library.md](studio/library.md#76-what-stays)):
  the open view and track, camera, time of day, speed, panels, languages, checkboxes, keys, sound, the look of the lines, on the desktop the window. They are in the same record, as far as they are not as usual.
  - Each view has one function for it, `SourceView::choices`, with **one line for each choice** (`stays.rs`); what belongs to the session is in `tmds_session::choices`. `stays_tests.rs` counts the checkboxes, sliders and lists in
    each file: whoever adds one is told what to do.
  - Written 0.4 s after the last change, not while a mouse button is down; on the desktop also when the window is closed. What the command line asks for is not written.
  - With the box unticked none is stored, and what was stored goes; until the window is closed they still count. **Forget everything** sets them back, and so does **Usual settings** on the Library page, with **Undo**, without
    touching a file.
  - They are no steps for Ctrl+Z, and stand in the way of none: what **Usual settings** or another window sets is taken out of the steps that were about it.
  - If a view or track of another time stops the app within ten seconds, the next start begins with the first ones and says so (`Note` in `library/store.rs`, and `index.html`).
  - Damaged or unknown values are left out without a word, each by itself, and left where they are. How the line of a single ghost looks is not among them.
- **Checks.** Length and SHA-1 every time something comes out of the store, then the same recognition as for an added file. Only what was read whole
  and is not what it was is called damaged; for the rest there is **Try again**. A damaged thing is repaired by adding it again.
- **One change after the other.** `Library` hands jobs to the store in order; buttons that change something are grey until the last one is done.

| | Desktop | Web |
|---|---|---|
| Where | `%LOCALAPPDATA%\tmds-toolkit\library`, `~/Library/Application Support/tmds-toolkit/library`, `~/.local/share/tmds-toolkit/library` | IndexedDB, database `tmds-toolkit.library` |
| What | `tmds-toolkit.txt` (whose folder it is), `library.json`, `settings.json`, `library.lock`, `files/<sha1>` | stores `lists` (the list, the settings) and `files` |
| All or nothing | written under another name, flushed, renamed; the list last | list and bytes in one transaction |
| Several windows | a lock on `library.lock` for each change | transactions wait for each other |
| Who works | a thread; closing the window waits up to 5 s for a file that is being written | futures on the page's own thread |

Windows notice each other's changes when they get the focus: a save that was updated there is updated here, one that was deleted there is only open
now here. A window only ever changes a thing by its id *and* its hash; if that no longer fits, nothing happens and the window says so.

**Never delete what is not ours.** The site shares its address, and so its storage, with the owner's other pages, and somebody may choose a folder
that has other files in it. So nothing is listed, opened or removed but by our own exact names; see the head of `folder.rs` and `web.rs`.

**Privacy.** The list holds a name for each thing (for the game always "TrackMania DS (USA)", never that of its file), size, hash and dates; for a
save also the first 16 digits of a hash of its file's name, by which a newer version is known. No path, and no names out of saves; but a save's own
bytes hold those, and the app says so. Of a ghost it also has time, laps, checkpoints and starting place. Names of saves and single files are shown on the Library page, beside a save's tracks, over the single file,
and on the button of the question about a newer version. They are never logged, nor in a message. An exported library holds the same list, without the dates, and the files.

**Tests.** They use folders of their own. `Folder::new` panics in a test that would use the real one, and a test makes sure that it does.

### The library in real browsers

`crates/tmds-app/tests/browser/run.py` tries the store in Chrome, Edge and Firefox, as far as they are installed: without windows, muted, with
throwaway profiles and made-up data, from 127.0.0.1. Its head says how to run it. Run it before a release that changes `library/web.rs`. It checks
keeping, reading after a restart, forgetting, the recycle bin, damaged bytes, writing that is interrupted, two tabs, a newer version, refused and full storage, a private
window, settings, and that other databases at the same address survive **Forget everything**. With `--app` and a ROM (and `--save` with a made-up save), it also adds them to
the real app, starts the browser again and measures; it fails if they do not come back. In a private window it adds a library with that save in it, written by
the script itself, and twice: the second time nothing may be added.

With a ROM a visitor also goes the whole way (`walk.js`), with clicks and keys: adds the game, drives, keeps two drives, chooses a key, comes back after the browser was closed, watches one, races against it, saves it as a file, and opens
that file in a browser that has never seen it, where its buttons have to give exactly the same drive. In a third profile drives are undone several times, from another track, and moved to the recycle bin one after the other: each has to come back,
and the page has to ask before it is left whenever one is nowhere else, also while a download has only begun. In a fifth one somebody switches the sound on, colours the lines by speed, drives, edits the drive with the mouse and keeps the edit: when the browser is started again, all of it is there,
the sound too, and no audio device is opened before the first click. In one more somebody listens to a piece of music, holds it, saves it, and hears it in a race. The script finds what to click on by its text: `browser_eyes.rs` tells it what is painted where, and is only in a build with the feature
`browser-tests`, never in the published one. `touch.py` beside it drives with two thumbs in Chrome and Edge as a phone, upright and on its side. `blocks.py` makes a block of one's own there, with a mouse and with fingers, closes the tab before it is stored, gives a track from one browser to another, and builds with a hill of one's own. `films.py` lets a visitor save a race as a video in Chrome and Edge, and compares each picture and the sound with the desktop's film. With `tracks.py` somebody builds a first track, drives it to the finish, leaves the page right after a change, and has to find all of it; and once more with fingers, upright and on its side. Firefox offers no graphics adapter without a window (on the computer this was tried on), so there only the
store is tried.

`offline.py` tries the site without a network, new versions, and the ways to be rid of its worker ([offline.md](studio/offline.md)). Run it before a release that changes `web/`, `index.html` or `tools/site/`. **Read *The order of publishing* there before a revert.**

## Viewers

When an entry is selected, `viewers::viewers_for(&OpenContext { path, bytes, source, render_state })` asks every
`Registration` in `viewers::REGISTRY` whether it `matches` the file (by extension and/or leading bytes) and
collects the tabs its `open` builds. `open` is either `Open::Simple(fn(path, bytes))` or
`Open::WithContext(fn(&OpenContext))`, for viewers that read other files of the source (`Rc<dyn DataSource>`) or
draw with the GPU (egui-wgpu's `RenderState`). The centre panel shows those tabs first (the first one is active), then **Hex**, which every file
has. A viewer implements:

```rust
pub trait Viewer {
    fn title(&self) -> &str;                          // tab label
    fn ui(&mut self, ui: &mut egui::Ui, bytes: &[u8]); // draw; bytes = the selected file
    fn hide(&mut self) {}                             // something else is shown: free what only the picture needs
}
```

`open` runs once per selection and must not panic on bad input: a viewer that cannot decode its file shows the
error in its tab (the hex tab is still there). To add a format, add a module under `viewers/` with `matches` and
`open` and one line in `REGISTRY`.

### Lua chunks (`.luac`, `.dcsc`, or any file starting with `ESC "Lua"`)

Two tabs, built from `tmds_core::lua` (spec `docs/formats/lua-chunk.md`) when the file is selected:

- **Lua values:** the globals the chunk sets, by name, as a tree of rows with `[+]`/`[-]` toggles. Table entries are in the game's
  `lua_next` order (array part, then hash nodes, as the game lays them out). Numbers are fx32: exact decimal, then
  the raw value; integer keys show as Lua indices `[k]` (hover: raw value and the game's 0-based helper index).
  Strings are Latin-1-decoded, quoted, control bytes escaped. Tables are numbered `t1`, `t2`, … like the
  canonical dump. A table referenced from several places (the puzzle and editor layouts share piece tables) is
  expandable only where it is first reached and marked `shared`; every other reference is a `tN (shared)` link
  that opens the path to it and scrolls there, so nothing is expanded twice and cycles cannot recurse.
  Rows are collapsed by default. The visible rows are kept as a flat list (rebuilt with an explicit stack only when
  something is expanded or collapsed, so a deeply nested chunk can't overflow the stack) and drawn virtualized
  (`show_rows`); entry counts and labels are cached, so nothing per frame scales with table size.
- **Disassembly:** one line per instruction (`pc  OPCODE  operands ; meaning with constants inlined`, long strings
  shortened), formatted only for the visible rows (`show_rows`).

A chunk that does not parse shows the error in both tabs; one that parses but cannot be evaluated (an opcode
outside the 8 the ROM uses, a limit) shows the error in **Lua values** and still has its disassembly.

### Models (`.nsbmd`, or any file starting with `BMD0`)

One **Model** tab (spec `docs/formats/nsbmd.md`, `docs/formats/nds-3d.md`; renderer `docs/render.md`):

- **What is drawn.** The model as the game draws it on the screen that shows it: the files of its load context
  are loaded first (`tmds_core::nsbmd::bind::game_load_context`: a track piece after its environment's
  `textureBatch`, a shop car after `lod1` and the wheel...) and the textures bound as the game binds them
  (`resolve_textures`). Textures the game does not find there are drawn untextured and listed under "Textures the
  game does not find here". **Find textures anywhere (not what the game shows)** scans every model of the ROM for
  those names (up to 8 ms per frame, with a progress line; files whose 16-byte header says they have no `TEX0` are
  not parsed; decodes charged to a `DecodeBudget`) and uses what it finds; the materials list marks them.
- **Preset.** *Car viewer* (lights 0 and 1 follow the camera, car colour slot), *Race* (the race's lights, two
  following the camera, fog; the colours of `config/tracks` for the model's environment by day, Stadium's for a model of
  none, stand-ins for a file opened without the ROM), *Neutral* (start-up
  lights, the file's own colours). The preset decides the game's load-time material edits (`setupMaterials`,
  by the model's category: car, track/misc, other), so changing it converts the model again. A model opens with
  the preset of its category (cars: car viewer; tracks and misc: race; anything else: neutral).
- **View.** Drag to rotate, right- or middle-drag to pan, wheel to zoom, double-click or **Reset view** to go back
  to the default angle fitted to the model's bounds. In a view that is higher than wide the model fits the width
  (`Orbit::camera_for`; also in Blocks and Cars, while Tracks frames its overview itself). View modes: shaded, normals, vertex colours, texture
  coordinates, texture only; wireframe off, over the model, or alone.
- **Side panel.** *Model*: names, counts (file and drawn), bounds, the load context, unresolved textures, notes
  on approximations, per-shape errors. *Materials*: each file material with its texture (and where the game found
  it, and the palette), its registers decoded (colours, lights, mode, culling, alpha, ID, texture size and
  wrapping, texgen, flags) and how many draws use it. *Textures*: every decoded texture (bound ones, then the
  file's own unbound `TEX0` textures, e.g. a texture batch's), with a zoom slider, nearest filtering.
- **Cost.** The model is converted when it opens and when the preset or the found textures change; shapes and
  textures are decoded once per model (identical image/palette decodes shared) and a preset change that keeps the
  geometry only replaces the materials on the GPU. Conversion is bounded before the work: `tmds_render::limits`
  (meshes, vertices, triangles, textures, texels; each with the ROM's maximum in its doc comment) and tmds-core's
  `DecodeBudget`; errors are capped at 64 lines plus a count. The 3D view is an offscreen colour + depth target
  (tmds-render), registered with egui-wgpu as a texture with nearest filtering; a frame is rendered into it only
  when the camera, the view options or the view's size change. Nothing per frame scales with the model beyond
  drawing it. Gallery textures are decoded and uploaded to egui only when they scroll into view, up to 4 ms per
  frame, within their own `DecodeBudget` (entries past it say so).
- **One renderer per device.** All model tabs share one `tmds_render::Renderer` (shader, pipelines). Selecting
  another file drops the previous tab's GPU resources before the next tab is built. The source's path index (3457
  entries) is built once per loaded source.
- **GPU failures.** At start the app installs an uncaptured-error handler and a device-lost callback on its
  device (`tmds_render::GpuHealth`): an error no scope caught shows in the status bar (hover for the last few)
  instead of panicking, and a lost device is reported there and in the model tab, which stops drawing; the Tracks view
  also stops loading. Errors from
  the renderer's own scopes are held by the model, lines or target they belong to ([render.md](render.md)), and each view
  asks its own: a model or a set of lines that did not fit is left out wherever it is used by then (also if the next track
  has taken the model over), and what an old target's frame ran into goes with the target. A target that cannot be
  allocated is dropped and its texture taken back from egui before egui paints (on the web as soon as the error arrives),
  since one invalid texture makes egui's whole pass, and so the window, fail. The same size is not tried again until
  something else is shown, and the message stays until another target is known to be good. All these messages are painted
  over the picture and never take room beside it: that would change the picture's size, and so ask for another target. A frame
  whose GPU calls turn out to have failed is drawn once more (`GpuView::prepare`), then left alone until something else is shown.
- **Hidden views.** A view or tab that is not shown is told so in every frame (`SourceView::hide`, `Viewer::hide`) and frees its
  target, 16 bytes per pixel (about 130 MB at 4K). Its models stay, and it draws into a new target when it is shown again.
- **Not shown.** Cars are drawn alone (the game adds wheels and hubs from the car's parameters, not from the model
  file); animations (`.nsbca`/`.nsbta`/`.nsbma`). `CALLDL` draws (none in the ROM) are converted like shapes.

## Whole-ROM views

Some views are about the ROM as a whole rather than one file. `viewers::SOURCE_VIEWS` lists them
(`SourceRegistration { name, open }`, `SourceView { title, select, hide, ui }`, `SourceContext { rom, source, render_state }`).
When the supported ROM loads, `TmdsApp::show_game` builds each one (cheaply: heavy work waits until the view is first
shown); the top bar then has **Game files** (the file browser) and one button per view, which takes the whole window
below the top bar. Closing or forgetting the game drops them (and their GPU resources); a single file or the Library page only hides them. `RomSource::with_views` gives a view
the ROM and VFS (no parsing). To add one: a module with an `open(&SourceContext) -> Box<dyn SourceView>` and a line
in `SOURCE_VIEWS`.

### Tracks (built-in tracks)

All 135 built-in scenes and the editor's three starter tracks (spec `docs/formats/tracks.md`; renderer
`docs/render.md`), placed by `tmds_core::tracks`. The main panels use plain words; names from the files, raw values and
trigger positions are in a collapsed **Technical details** section.

- **List (left).** Environment buttons, **Your tracks** (below), a language for the names, then the races by difficulty, the platform tracks,
  the puzzles and the starter track of that environment (a platform or puzzle track's environment is its file's). The
  name is the game's text and suffix (`getTrackName`), with a space between them. The 15 `-Layout` files are not
  tracks: each is shown with its puzzle, as the blocks the player gets and how many. The first race opens by itself.
- **What is drawn (centre).** Ground, sky, the four surroundings, every block and pillar part with its full model, in
  an order made from the game's (below), with the lights, colours and haze of `config/tracks` for the chosen time of day (default: the
  one set in the track's file, tracks.md §1.2; of the built-in tracks the game uses it only for races in Quick Race, and
  the info panel says so). Only the start block has its lamps lit (§5.4): red, amber in the countdown's last second, and green once
  the ghosts drive (`RaceState::updateCountdown`), which only changes materials. Of the 15 start models 4 have these lamps, one
  has an amber one alone and 10 have none. Other blocks' lamp materials are ordinary, unlike in the model viewer and Blocks, which show any gate as if it were the start.
- **Panels** (the same in Blocks and Cars; `viewers::Panels`). **List** and **Details** open and close them. Where not both fit
  (under 860 points) the two buttons are in a bar above the panels, and opening one closes the other. On a phone (under 560) an
  open panel takes the picture's place, and choosing something from the list shows it; in Tracks it takes only a part of it, and a phone on its side has a
  layout of its own, too ([studio/touch.md](studio/touch.md)). In a small window the
  details, then also the list, start closed, and a window that becomes too small for them closes them.
- **Cameras.** *Overview* orbits the track, framed on the cells its blocks fill and kept above the ground. *Fly
  around* starts where the last camera was: drag to look, W A S D or the arrow keys to move, E and Q up and down,
  Shift for speed, the wheel or the slider to set it. *Start line* is the game's default camera at rest (§5.5), in the
  DS screen's 4:3 shape with black beside it and a ghost in place of the player's car; dragging it flies off from there.
  *Behind the car* and *Above the car* go with a ghost (below).
- **Lines.** *Start, checkpoints, finish*: the game's trigger rectangles, an arrow at the start (the dropped start
  point, §5.3), and labels painted over the picture. Checkpoint labels count from 1 (the game's names, `cp0`..., from
  0) in file order, which is not the driving order. Under **More options**: the grid cells each block fills (cells used
  twice in red), the collision meshes of every block and pillar by surface type, hidden or shown through the track;
  distance haze (off in the overview), moving clouds (only the day skies turn), polygon outlines, the balloon picture.
- **Info (right).** Type, environment, the time of day shown and the one set in the file (hover: when the game uses
  it), laps, checkpoints, blocks; the medal goals: times as the HUD shows them (`HudTime`), "faster than" for races
  and puzzles, "or fewer" retries for platform tracks, as the game compares them; oddities (overlapping blocks, two
  finish lines, a circuit with one lap). Beside a puzzle, **Build the missing blocks** leads into the track builder with its blocks, and **Go on building** back to what is there
  ([studio/more-tracks.md](studio/more-tracks.md) 3.5); where the details are closed, as on a phone, the button is in the line below the picture. One's solutions are on the list below their puzzle.
- **Differences from the game for the free cameras** (the start camera has none of them). The game's sky is an
  ordinary model about 1150 units around the camera, which would hide the far side of the scenery from a camera
  outside the track. So the sky is scaled up about the point under the camera until the whole scene is inside it, and
  the clip planes follow (`tracks/fit.rs`). The clear colour is the haze colour (the start camera keeps the game's
  transparent black, which never showed there on the six tracks the ROM tests render), since from high up a sliver
  between the ground's edge and the sky's lower rim can be uncovered.
- **Draw order.** Of two overlapping see-through pixels the first one drawn stays ([render.md](render.md), deviation 21).
  Ground, sky and surroundings come first, as in the game. Then the pieces the game would show in full detail from here (its
  order value 25: within about two cells of the piece's centre, more for large ones, and less than three cells up or down), then the others from
  near to far by the game's distance (whole cells, at most 15); ties in the order the game creates the pieces, which is
  the file's, and pillar parts with their piece. Free cameras are often farther away than 15 cells from most of a track, so
  for them ties among the far pieces go by the distance itself. The distance is measured from the car's place at the start line for that
  camera, else from the camera, as in the game's editor. The game itself shows far pieces as low models and gives only those
  a distance; its fixed values for the rest (30, 34, 50) and the disorder that builds up while driving are left out, since
  this view shows every piece in full. The order is worked out again only when the camera has moved, in buffers that are
  kept. The "no cull" piece ids it needs are read from the user's ROM (`tracks/order.rs`).
- **Loading and memory.** The catalog, the texts and the 123 track headers are read once, when the view is first
  shown. Opening a track places it at once, then converts and uploads its models for up to 12 ms per frame (at least
  one), each distinct model once however many blocks use it; the picture fills in meanwhile. Models the previous track
  had uploaded with the same colours (same environment and time of day) are kept, all others are freed first: their
  buffers and textures are destroyed when dropped, since in a browser dropping the handles alone frees nothing until
  JavaScript's garbage collector runs. Models that cannot be read or uploaded are left out, counted in a line above
  the picture and tried again with the next load. Another time of day loads beside the shown picture, which is
  replaced when it is complete. The CPU copies are dropped after the upload, and the environment's texture batch is
  parsed once. Collision lines are built when switched on. A frame is rendered only when the camera, an option, the
  size or the loaded models changed (while flying or with moving clouds: every frame).
- **Not shown.** The low-detail models and the pieces' editor arrows.

**Ghosts** (the 90 races; on the 15 platform tracks, in the puzzles and on your own tracks only one's own, since the game has none there; spec `docs/formats/ghosts.md`, from `tmds_core::ghosts`; code `tmds-session` and
`tracks/ghost_bar.rs`, `ghost_ui.rs`, `garage.rs`). Bronze, silver and gold can each be shown; gold is, and waits at the start.

- **Clock.** One clock in ticks for all ghosts, 59.83 per second at 1x (1/4x to 4x). Each car stands exactly where its record
  says, as in the game; only in slow motion does it glide between records, which the list of speeds says is an addition. The race
  time is the HUD's: it stops at the followed ghost's finish while the car rolls out. A long frame moves the clock by at most
  0.25 s, so a hidden browser tab pauses the race; so do another view and a picture that cannot be shown. A frame is drawn only
  when another record is shown.
- **Bar.** Always there: **Play**, **Drive**, **Sound** with an arrow for its card, **Restart**, the speed, which opens a list of the five, the ghosts, and the timeline. Single moments (‹ and ›) only while the race stands. Each medal has a box
  that shows it, and its name with its time: a click on the name follows it, and shows it if it was hidden; the followed one is marked. The timeline has a mark at
  each checkpoint of the followed ghost, and its darker end is the car rolling out. The bar's height and
  the places of its buttons depend on the width alone: what comes and goes keeps its room. On a phone it is another one (`tracks/on_phone.rs`). At the bottom: race time, the game's speedometer (0 once the recording is over), lap, and the last checkpoint with the gap to
  another medal, written and coloured as the HUD does (− and cyan ahead, + and red behind). Play goes behind the car from the
  overview a track opens in, unless a camera was picked or the picture was turned or reset. Two recordings stop up to 16 records
  before their own time with the car across the line: they count as finished, in the official time.
- **Many ghosts** ([studio/ghost-list.md](studio/ghost-list.md)). With more than the medals the bar has one row for all of them, with **Edit** at its end if the followed ghost has buttons, and the page **Ghosts and lines** of the details has the list: show, follow, select one or several, looks, tags,
  lock, start, order, copies, and all of it as a CSV table. A medal selected there has **Steering**. The looks of a medal last until the game is closed, and the page says so; those of other ghosts are kept with them, also of one that is only open. A copy is in no library: once no other ghost and no file has its drive, it is named before it goes. A car that is not wholly solid is drawn after the others, without a shadow.
- **Keys.** Ctrl+Z brings back a ghost that was hidden or shown by mistake, Ctrl+Y or Ctrl+Shift+Z does that again; what `--ghosts` has set at the start stays. Space plays and pauses (once, however long it is held), comma and full stop step one record, everywhere in the view. The arrow keys step too (with
  Shift by a second) while nothing or the timeline has the keyboard; once the picture has been clicked they move the camera.
- **Behind the car** is the camera of the game's replay of your last race: its default camera (`Chase1Camera`) with the
  parameters of `config/cameras`, led along the recording; after a jump on the timeline it is led anew from 300 records earlier,
  so a moment looks the same however it is reached. In that replay the car is a recording too, and the game takes it to be on the
  road all the time. While you drive yourself the camera also hardly turns in the air, rises on long jumps, widens on boost pads and
  goes on board in loops. Dragging and zooming turn the whole view round the car. **Above the car** is an orbit whose middle is
  the car.
- **Cameras.** Each has a button above the picture. In a small window with both panels open there is no room for them in one row, so they are one list there, with the game's own in it. **Reset view** comes at the end of the row once the view has been turned. What the mouse and the keys do is written in the picture until the first drag, and not on a phone. The time of day, the lines at start, checkpoints and finish, and **Physics** are under **More options**.
- **Names.** In the picture each ghost's name is at its car, but moves up or down where it would cover the track's labels or
  another name; one without room is left out.
- **Cars.** `lod1` with its shadow, wheels, suspension and the recorded lean, as the game's replay of your last race shows it; in the skins
  the game's rule allows (always the same for a track), lit by the track's colours and drawn where the game draws other cars: after the
  backdrop, before the pieces. That its wheels roll with the road (`roll_wheels`) is an addition. A recording holds less spring
  travel than the car has, so after hard landings the wheels can sink into the road. Without **Detailed cars** it is `lod3`, which
  the game draws for the ghosts you race against; with more than 200 cars the farther ones are that as well, without shadows.
  Until another look, light or skin is loaded, the cars stay as they were. Of cars in one place one is drawn,
  the followed one or the lower medal, and shadows near the followed car are left out (ghosts.md §5.5); **More options** switches
  that off.
- **Driven lines** ([studio/lines.md](studio/lines.md)): each shown ghost's path through the middle of the car, in the ghost's own colour, or **By speed** with a scale in km/h over the picture. Thickness and colours can be chosen; **More** has the
  rest. Or **Trails**: only the last seconds behind each car, also behind your own.
- **Sound** (beside Drive, and in the bar while driving; [studio/sound.md](studio/sound.md)). Off until somebody clicks it; the choice is there the next time, but then, too, nothing is heard before the first click or key in the window. The followed ghost then sounds like the player's car in the
  game: engine, skids, crashes, boost pads, checkpoints; the nearest other car has its engine. There is sound only while the race plays at 1x. The arrow beside it opens a card over the picture with the
  volume, the presets **As in the game**, **Everything** and **Signals only**, a switch for each sound, and the countdown before the start; its other side, **See**, has the presets **As in the game**, **Everything** and **Nothing extra** and a switch for everything that is seen. The card says which sounds of this
  ghost are exact and which are estimated from its recording. **Sound the horn**, in the card, does that with the followed ghost's. If the sound is on and nothing can be heard,
  the reason is over the picture, also when the computer's sound device does not answer for three seconds.
- **Physics** (on the page **Ghosts and lines**, under **More options**, and in the bar while driving; not on a phone; [studio/physics-lab.md](studio/physics-lab.md)). What happened to the followed ghost's car, or to your own, in the step that led to the picture: arrows for each cause, wheel contacts, a bar for the
  grip, and on wish the collision shapes, surfaces and checkpoint planes; beside the picture in sentences. Behind "What the game works out" are the step's ten parts, their rules, and formulas with this step's numbers. On and back by a step or by a part. Your own drive is only looked into: it waits at its end and goes on from there, unless you press "Drive on from here". Exact for your own drive and for ghosts
  with buttons; of the medals only place, speed and steering are known, and it says so.
- **Drive** (beside Play, on the 90 races, the 15 platform tracks, the 15 puzzles and your own; [studio/driving.md](studio/driving.md), [studio/more-tracks.md](studio/more-tracks.md)). On a platform track the retries count: they are in the display instead of the clock, on the card at the finish, and decide which drive is the best; the game has no ghosts there, so one's own are the first. While somebody drives, the picture has all the room: no list, no details, no lines of the
  track, the camera behind the car, and a small bar with **Pause**, **Restart**, **Back 2 s**, **Stop**, **Keys** and **Sound**. Over the picture are the game's own signs of the countdown and its race display ([formats/race-display.md](formats/race-display.md)): race time and lap in the lower left corner, speed in the lower right one, and
  for two seconds each checkpoint with the gap to the ghost that was followed. With "The game's race display" switched off (on the card beside **Sound**), the app says the same in words instead; never both. While a ghost is watched from behind or above, the game's display shows its numbers, too, against the ghost that is chosen for the comparison.
  A drive goes to white at its end, as in the game, a race that is watched comes from white at its start, the sky turns by day, tyres smoke, brake and reverse lamps light up ([formats/car-effects.md](formats/car-effects.md)); ghosts have the same. Each has its switch on the card beside **Sound**. The shown ghosts start at the same moment; one in the same place as the car is not drawn (the game's rule).
  The race waits until everything is loaded, so nothing is loaded on the way.
  - **Keys:** arrows or A and D steer; Up, W or X accelerates; Down, S or C is the console's B: it brakes and reverses, and in the air it slows the car. V is the console's Down, which slows
    the car in the air only, for landing without braking; nothing the console can do is missing. Backspace goes back to the last checkpoint, R restarts, B goes back 2 seconds, Esc or P
    pauses, H or Space is the horn. They are shown with every drive until a driving key has been used, and each can be changed; the choice is stored on the device, or, if nothing can be stored or the box is unticked, lasts as long as the page or program, and the card says which.
    Steering is left, none or right, as in the game. Letters go by their place, so W, A, S and D lie together on every keyboard; the card shows what is printed on a
    key once it has been pressed. Ctrl, Alt and Cmd cannot be chosen. Ctrl, Alt and Cmd with a key are left alone, and a text field keeps its keys. While the list of cameras or a card is open, Esc closes only that, the list first.
  - **Gamepad:** the left stick (from 40 % on) or the cross steers, A or the right trigger accelerates, B, X or the left trigger brakes, cross down is the air brake, Y the checkpoint, cross up the horn,
    View (Select) the next camera as on the console, RB restarts, LB goes back 2 seconds, Menu (Start) pauses. If the one that is driven with is unplugged or goes to sleep, that pauses, too, and never goes on. In a browser a pad is known once one of its buttons has been pressed. On Windows and macOS [`gilrs`](https://gitlab.com/gilrs-project/gilrs)
    0.11 (Apache-2.0 or MIT). **Not on Linux:** there it needs libudev's development files for every build.
  - **A finished drive is stored by itself** (`tracks/finish_line.rs`, [studio/hunting.md](studio/hunting.md) 3): a line says the time, what it is beside one's own best (*New best, 0:00.42 faster*), and *Stored as Drive 42*, and R goes on at once. **Watch** is in the place of **Pause** then; a click there counts only after half a second, since somebody may have meant the other one. One that can't be stored is tried again after the next finish, and named in one line until then (*1 finished drive is not stored: your library is full.*, with **Make room…**, which offers the 100 oldest drives that nobody has touched for the bin). That line and all messages lie over the picture while somebody drives, which so never changes its size; what can wait comes when the car stands. The switch *Store finished drives* is on the card **Keys**, and by touch in the list *Against*. Without it, with the box unticked, and for a drive that was taken over from a run (*It is also stored as Drive 12*), there is the card:
  - **Against** in the bar, or on the card **Keys** where it is narrow: *My best*, *Gold* or *Nobody*, on every track (`rival.rs` in the session; which of two drives is better, and the words for it, are in `score.rs` alone). Until there is a best it is gold. A ghost of somebody else's that is followed is raced instead, until another is chosen. While somebody drives, only the raced one and those that are ticked are on the track; drives that were stored by themselves come without a tick. **Mine** on a ghost's card says whose it is; older ones are asked about once on each track.
  - **At the end** a card says the time, the medal it would have won (faster than its time, not as fast, as in the game) and what was missing. **Keep it** makes a ghost with its buttons, **Watch** keeps it, too, and
    plays it. A kept drive is in the library from then on and on its track the next time ([above](#files-and-the-library)); the line above the bar says so, or that it is not stored. **Save as a file** is beside it (`.ghost`: the game's format with the buttons behind it, the paint and the
    day in UTC, but no name; the details say so).
  - **The keys are on the buttons**, as somebody has chosen them and as they are printed on their keyboard, or the pad's if that was used last. As many as fit without another row. **Checkpoint** is the game's X (*To the start* until there is one).
    Restart works at any time while a drive is open, also on the card at the finish and in a pause, and the key for it begins a drive while somebody watches a race: not with a run open, under a card that waits for an answer or a list, or while a text is typed.
  - **After a restart there is only the last second of the countdown** ([studio/hunting.md](studio/hunting.md) 2 and 6.2). The two before it are driven at once with the pedals that are held then, and steering counts from the last one on, so it is a drive like any other. **A short countdown after a restart** in **Keys** switches that off. The button **Drive**, and the very first drive on a track, have all of it.
  - **Which try it is** stands above the clock with one's own best (`tracks/tries_line.rs`): *Try 37 · best 0:17.58*. They are counted for each track over all visits. At a new start it also says for a moment how far the last one has got: *Try 36: to checkpoint 2 of 3*, *0:00.15 behind your best*.
  - **A quiet line** says which key helps (`tracks/drive_hint.rs`, with the limits and how often): after 1.5 seconds without getting anywhere, one on the roof, four in the air or off the track. Whoever is stuck tries keys, so those do not take it away: going back to the checkpoint, restarting and going back in time do, and driving on after three seconds. It is not there while the physics lab is open. **Remind me of the keys after a crash** in **Keys**.
  - **Nothing is lost by mistake.** Where drives are not stored by themselves: after R, **Drive again**, another track or **Leave** the last finished drive can still be kept: **Keep the last drive** in both bars, and **Keep the fastest drive** if an earlier one was faster. That holds for each track by itself. The newest finish is always the last one, also after **Leave**; but nobody is asked about one that they have left on purpose. Ctrl+Z takes a kept drive away, once however long it
    is held. All that were undone, of any track, are named until **Bring them back** or **Let them go**, and count as stored nowhere, unless they are in the recycle bin. Before the game is closed or forgotten, drives that are stored nowhere are named; they are back when it is opened again. In a browser the page asks before it is left with such a drive, or while something is being written (on
    the desktop the window stays open and asks, but only for such a drive). A save that is dropped on the window waits until nobody drives.
  - **Above the details**, when such a ghost is followed: whether its buttons give exactly this drive, **Save as a file**, **Rename**, **Don't keep it**, **Move to the bin**, and **Drive from here**, which takes the wheel at the moment shown, if that is before the finish.
  - Where the simulation cannot go on ([studio/driving.md](studio/driving.md) 2), it says so and offers **Go back 2 seconds**.
  - **Edit** (in the bar and beside a kept drive) opens the buttons of a ghost on a timeline, as a copy that can be changed: draw a press by dragging, pull its ends, move it, type its steps, press it for one step with a click, select a stretch, copy, paste, delete, put time in or
    take it out. **New variant** makes another try beside it, each with a name and its finish. The car drives it again at once: the new line is drawn in full, the old one faintly, with a ring where they part, and the time won or lost at every checkpoint and at the finish. **Drive from here** goes on by hand from the
    white line, in the same run. **Keep as a ghost** makes an ordinary ghost of it. Ctrl+Z undoes every change, and Ctrl+Y does it again. A medal has **Steering** instead (on the page **Ghosts and lines**), since the game does not record buttons. The copy itself is in no library: it is named before the game is closed, and comes back with it. As a ghost it is stored like a kept drive, until that is undone. **Sound** with its card is in the editor, too, and what is heard of the copy follows from its buttons, as exactly as of a drive.
  - **Smoother picture** (on the card with the keys; for watching it is *Glide between the recorded moments* under **More options**): pictures between the steps, off at first. Measured with Chrome's own moments over a
    minute: at 60 pictures a second 33 did not have exactly one step, now 11, of which 10 cannot be avoided; at 120 and 240 there were 15 and 38 uneven ones, now none. At 144 each step is shown
    for two or three pictures, which only this option evens out.
  - **Camera:** F, or Select on a pad, goes to the next one: near, on board, far; with **Physics** open only near and far. In a loop and after the finish that does nothing, as in the game. What the camera does by itself is on the card with the keys
    ([formats/cameras.md](formats/cameras.md)).
  - **Differences from the game:** the music stands still while the race does.
  - **With the thumbs** ([studio/touch.md](studio/touch.md)): after a touch there are fields for steering, gas and brake beside or below the picture, and buttons for the rest. They have the window to themselves
    while the race runs. A driving key or a pad takes them away again.
- **Notes** say what is odd, worked out from the data rather than listed: the damaged recording, the 9 (that one
  included) whose clock runs ahead of the car by a sixth of a second or more at the last point they pass, the checkpoint whose time does not fit; and that the medals'
  recordings do not hold the buttons.
- **Loading.** Opening a track reads no ghost. When its models are complete, or nobody looks, the session reads them, the shown ones first: a job
  each, on a thread or, on the web, between frames. Once the shown ones are there, one thing per frame follows: the car's model, the paints, and
  the lines. At most two looks of one environment's car in one light and
  its 13 paints are kept, across tracks; another environment frees them.

#### Your tracks (a save)

The tracks a visitor built in the game, out of their save files (specs `docs/formats/save.md` and `custom-tracks.md`, from
`tmds_core::save` and `custom`; code `tracks/own.rs`). The file is only read.

- **Getting there.** A save can be added, dropped or given on the command line, before or after the ROM. With the ROM open, the
  view goes to **Your tracks** and shows the first track that can be drawn (on a phone the list comes first). Without it, a page
  asks for the ROM, and the save waits. Without a save, the place says in plain words what to add and where emulators keep it.
- **Several saves** are listed together, each under its name, which opens and closes its list; with one save there is no heading. The name is that of
  the file without its ending, or **My save** where that says nothing (emulators name a save after the game). The same file is not opened twice.
  A newer version of an open save changes the open track with it, if that one is different now.
- **List.** Every used slot: name, environment, blocks, and a mark on tracks that are *not finished yet*, *damaged* (the game would drop
  them) or that *can't be shown* for another reason: the file is cut off, or a value or block is none of the game's. A block over the
  edge of the grid shows only when the track is placed; the mark follows then, and a save that has just been opened goes on to its
  next track. Equal names get their slot's number. A slot nothing vouches for is only called by its number.
- **A track** is placed as in a race and shown with everything the built-in ones have: cameras, times of day, markers, collision. One
  without a valid time of day is shown by day, and the details say so. **Details** has the author, what it still needs for a race to
  the end, laps as they are driven, difficulty and date, the goals **as stored** (a missing one is *not set*, and
  without any that is said; a platform author's best is no medal), oddities, how its slot was read ("read from the second copy"), and its blocks from the shop. The game
  has no ghosts there, and that is explained.
- **Driving on it** works as on the game's tracks, with the goals it has. Everything with a start can be driven; what it lacks is said before, in a line above the bar that stays, and in the details (*This track has no finish: you can
  drive, but not arrive*), and where nobody can drive, why. What is driven belongs to the track's **layout** and not to its slot: it is there again after a restart, and in another save that has the same
  track ([studio/more-tracks.md](studio/more-tracks.md) 2).
- **Damage** is explained as save.md §6 says: a damaged save, a damaged or cut off list of tracks (then none is listed), damaged slots,
  and tracks with values that cannot be drawn.
- **Privacy.** Only the track's and author's names of used slots are shown, only here. Names behind a name's end, deleted tracks, the
  other copy, profiles and the file's folder are neither shown nor logged, and no name is logged at all; the log says only that a
  save was opened. Whether it is kept, and how to be rid of it, is in [Files and the library](#files-and-the-library). eframe's `persistence` feature is off, and there is no list of recent files.
  The save's own name (that of its file) is shown over its list, in the details of its tracks when several saves are open, and on the
  Library page, and nowhere else.
  `app_save_tests.rs` looks for pieces of a different word in every place of a save (as tmds-core's own marker test does: letters,
  numbers, hex, any bit shift), in all painted text (hover
  texts too), in the log, in what screen readers are told and in what can be copied, for good, damaged, cut, renamed, shifted and zipped saves, pieces of one and private files, opened in every way, with and
  without a ROM. What the library stores is compared byte for byte with what it should be.

The difficulties and times of day are the game's own words in the chosen language (`difficulty...button`,
`daytime...button`; its key for the bonus tracks says "insane"), in English where a text is missing.

### Blocks (track pieces)

The pieces of the three environments (spec `docs/formats/track-pieces.md`; strings `docs/formats/strings.md`;
collision `docs/formats/hzc.md`; overlays `docs/render.md`). Code: `blocks/mod.rs` (UI), `blocks/scene.rs` (the
view model, no GPU), `blocks/rom_tests.rs`.

The main panels use plain words; ids, names from the files and raw values are in a collapsed **Technical details** section,
and the settings few people need under **More options**.

- **Browsing (left).** From the top: **All blocks**, which it opens on (catalog walk order, `PillarList` parts included, with
  a search by name, which also finds ids and names from the files), or **Folders** (the editor's `TopFolder` tree with a
  breadcrumb; the game shows folders as icons only, so the names are the chunk's); the environment; and a language for the
  names (default: the game's choice without `sku.bin` on an English console, `us`). Each row shows the name (the shop text in the chosen
  language; else the chunk's `TP_` name, else the model name, with its words apart: the game has no name for those) and,
  below, what the block is used as and its price, beside the editor's own small picture of it (`graphics2d::BlockIcons`; 314 of
  the 402 have one, all but Rally's pillar parts). Lists are drawn virtualized (`show_rows`); rows are built when the
  environment or language changes and filtered when the search changes, never per frame. The small pictures of an environment
  are one texture (512 × 512), made when its list is first shown (about 15 ms in a debug build) and freed with the next one's or when
  another view is shown.
- **Model (centre).** The piece's model drawn by tmds-render through the model viewer's adapter, with its load
  context (the environment's `Tracks/<Env>/textureBatch`, which the ROM test asserts for every piece). Controls:
  ground or raised variant (balloon/zeppelin: three), rotation 0°/90°/180°/270° applied as
  the game places pieces (`MTX_RotY43` for the quarter turn plus the shape's model offset, read from the ROM), which
  lines are shown, reset view; under **More options**: the `_low` model (when it exists), race or neutral lighting, view
  mode, wireframe, lines over the model or hidden behind it. Same orbit controls as the model viewer.
- **Overlays**, each toggleable, drawn by tmds-render's overlay pass over the model (or hidden behind it, under
  **More options**):
  - **Space it takes** (footprint): one box per cell of the rotated shape (32 × 8 × 32 units), the piece's own cell in white, the
    other occupied cells (grid bytes 1, 3 and 6 alike) in cyan, empty cells of shapes with holes (`unk_0b` = 1)
    inset in orange-red.
  - **Collision shape**: the `.hzc`'s distinct edges (`collision_file` of the shown model, `_low` or not), coloured by the
    triangle's surface type (legend in the side panel).
  - **Checkpoint or finish line** (triggers, on the blocks that have one): the checkpoint (yellow) and finish/multilap (pink) rectangles of the race (±0.55 along the trigger
    matrix's rows 0 and 1) with a short line along its normal.

  Footprint and triggers are in piece space (P = origin; the game's small ground y offset is left out) and drawn
  with the inverse of the model transform as their overlay matrix; the collision mesh is in model space. The ROM
  test checks that the model transform of each rotation maps the rotation-0 footprint onto the rotated footprint
  (every piece, variant and rotation) and that no ground piece's collision reaches more than 2 units past its
  footprint in x or z.
- **Info (right).** Name, environment, use, size, how to get it, and what the lines show. **Technical details**: id, chunk name, roles (start, finish, multilap,
  checkpoint), cost; shape id, `TPV_` names, size, holes; the footprint at this rotation; the model offset; the
  model file, load context, `_low` and collision files with counts; shop price, unlock bit
  (`ShopLocks.blockLocks[env][i]`) and text key, or "not sold (always available)"; trigger offsets and scales (fx32,
  "defaults" when `PieceData` has no entry) and each trigger's centre and size at this rotation; marker offsets;
  pillar parts (Rally). Two Stadium blocks (0xaa, 0xab) have a note that their collision shape doesn't match their
  model in the game itself ([formats/hzc.md](formats/hzc.md) §7).
- **Cost.** The catalog (`tmds_core::pieces::Catalog::from_rom`: overlay 2 through the ARM interpreter, the layout,
  `PieceData` and `BlockShop` chunks) and `tokens.dat` are read once per ROM, the first time the view is shown (a
  "Reading the blocks…" frame first; 4 ms natively in release, measured by the ROM test); each language's
  texts when first chosen. Selecting a piece converts its model and builds its overlays once; changing rotation
  converts again from the piece's decode cache and rebuilds the overlays, but does not upload the model again;
  changing the variant or `_low` starts a new cache; the previous piece's model and overlay buffers are freed before
  the next upload, on the shared renderer; frames are drawn only when something changed. Errors in the files
  show above the picture, GPU errors over it; nothing panics.
- **Not shown.** Pillars under raised pieces, the editor's arrow and arch markers, the ground y offset.

### Cars (cars and skins)

The three cars and their 16 skins (spec `docs/formats/cars.md`; renderer `docs/render.md`), from `tmds_core::cars`. File names,
raw values and all 60 driving parameters are in a collapsed **Technical details** section.

- **List (left).** The car, then its skins as small pictures with their number and price, or "free" for the six one has from
  the start. The game's skin names are placeholders, so the view calls them "Skin 1" to "Skin 16"; the key is in the details.
- **How the car is shown (above the picture)**, each explained in a sentence:
  - *in a race* (the default): `lod1` with wheels, hubs and shadow, put together by `CarRig::assemble` from the pose of a still
    car (cars.md §2.4), on level ground, with the lamps at rest (Desert's are lit);
  - *as others see it*: `lod3`, whose wheels are part of the body, with the shadow. Desert's sit 0.09 lower in that model than
    the detailed car's, so its tyres go a little into the floor;
  - *in the shop*: `lod0shop`. The windows (Stadium: cockpit, driver and suspension) are drawn without their texture, which the
    game does not find there as far as its code shows (cars.md §3.3; not yet seen in the running game). Shown for all 16 skins; for
    the six free ones, whose `lod0shop` the game never loads, the view says that the shop never shows them;
  - *when choosing a skin*: `lod0` with the room, the stand and the mirror image that are part of it, from the game's camera
    distance and height. Without the stand, its two materials and the polygons wholly below the disc are left out.
- **Picture.** The camera goes round the car at the speed of the game's car screens until the car is dragged or **Turn slowly** is
  switched off; it stands still while there is no picture. Drag, wheel and pinch, or after a click the arrow keys and + and -
  (`Orbit::apply_keys`, also in Tracks' overview). The floor is a plain plate at the height of the tyres, not the game's; it goes together with the shadow, which is
  the game's volume, drawn with the stencil. Light: the race's for the two looks of a race, with the colours of the car's own
  environment by day, and the car screens' for the other two; **More options** has a switch for each pair. The race's haze is off.
- **Move its parts.** For the car in a race: steering, wheels turning at the game's capped rate, and pressing it down until the
  wheels are as far in as the game draws them or the body meets the ground.
- **Info (right).** Price, and top speed, time to 100 and 200 km/h, braking distance from 100 km/h and grip of the three cars, each
  with a sentence on what it means (`cars/figures.rs`, from cars.md §5.6; top speed × 0.9932 without its decimals, as the
  speedometer shows it; 22 of the 270 medal ghosts go faster for a moment, two in each of Desert and Rally by more than a tenth,
  after drops and hard landings, which the text mentions; the braking distance is v² / 2a; grip as a share of the best car's, since its unit says nothing to a player). There is no score for handling.
- **Drawing cars elsewhere.** `cars/draw.rs` knows nothing of the view. `CarModel::load` uploads a look's models once for all
  skins (a ROM test compares all 256 skin files: they differ only in the texture of the material `matt`), `Paint::load` a skin's
  picture (256 × 256, for `lod0` 512 × 512), and `draws` turns any number of `CarDraw { model, paint, parts, materials, shadow }` into draw
  instances with the game's `drawOrder`. `CarModel::materials_with(lamps)` gives one of several cars lamps of its own. The small pictures are drawn that way: 16 cars in one pass into one texture.
- **Cost.** The two config files are read once, when the view is first shown. What is chosen loads in the frame it is chosen in; the
  other skins' pictures follow for up to 12 ms per frame. Models and pictures stay until another car is chosen, which frees them
  first; another light uploads the models again. A frame is rendered only when something changed or moves; a car that does not turn
  costs nothing, and one that does uploads nothing. If small pictures are missing, the list says so.
- **Not shown.** The shop's 2D background, body lean, smoke, sounds, and what a save says about owned skins.

### Pictures (menus, sprites, fonts)

Everything flat (spec `docs/formats/graphics-2d.md`), from `tmds_core::graphics2d`. File names, bit depths and the reason for
each match are in a collapsed **Technical details** section.

- **List (left).** Seven groups with small pictures: *Menus* (both screens of a menu, one above the other), *Buttons and icons*,
  *Race display*, *Track editor*, *Fonts*, *Download icon* and *Never seen in the game*. Each of the 161 pictures is listed
  once: by itself, or as a screen of the menus that show it. What no player ever sees (57 pictures, among them the three
  language menus of a European version) is only in the last group, with the reason.
- **Picture (centre).** Zoom in whole steps (wheel, pinch or buttons), so that every pixel is a sharp square of the same size;
  drag to move, double-click or **Fit** for all of it. Behind transparent pixels is a pattern, white or black. A menu can be shown
  as both screens or one; a sprite file as a sheet, where a click picks one, or one by one. The numbers of the sprites are
  the files', from 0 (for the blocks they are the ids).
- **Colours (right).** How sure they are, in words: certain, almost certain (by folder), a guess, not known (then in
  grey), from core's `Certainty`, with core's reason where they are not certain. The loading ring has only "the file's own": the game
  tints it. The selection arrows and the wireless icons are also offered in the race's palette, where the game shows them, too. The chooser offers the picture's own palettes, the others made for several pictures of its kind, and grey,
  and the view says when the colours are the user's choice.
- **Write a text.** The user's text by the game's layout (`Font::layout`) in one of its five fonts, aligned, broken at the
  screen's width or not, in four colours the game uses. Characters the font does not have are listed; the game draws a `1`
  for each, and so does the page. It also says that the `&` is only a line in the game's files, and that the game draws the end of
  Font 48's `~` wrong.
- **Save as PNG** saves what is shown at its own size, with its transparency (tmds-render's uncompressed writer). On the desktop
  every file is written beside its target and renamed (`save.rs`), so that a full disk does not cost the file that was there.
- **Cost.** What there is comes from tables, without the ROM. The files of the chosen picture are decoded once and kept while it
  is shown; it is composed and uploaded only when the picture, part, palette or text changes. Small pictures are made for the rows in view, up
  to 8 ms per frame, at most 136 × 192 pixels each; 64 are kept besides those in view. When another view is shown, all of it is freed.
- **Not shown.** Texts and buttons on the menus (their places exist only in the game's code), the moving loading ring, and the
  `.NANR` animations, which are all empty.

### Sounds (sound effects and music)

The 47 effects and the 4 pieces of music (spec `docs/formats/sound.md`), from `tmds_core::sound`.

- **List (left):** the music first, then the effects by group, each with a play button and the effects with their length; the four the game never plays are marked.
- **Sound.** Play or stop, repeat (at first as the game does; it can be changed while the sound plays), the waveform with a line where it
  is, and **Save as WAV** (the same file as `tmds sounds export`: the recording's own rate, the loop in a `smpl` chunk).
- **What it says (right).** When the game plays it, and for the 23 it changes while driving "This is the recording, not as heard in a
  race" with what it changes. The descriptions are from the game's code: a crash plays one of four sounds at random, whatever the car hits
  (`LocalPlayer::update`, `src/car/local_player_update.cpp:133`), so the names "metal" and "wood" say nothing about the obstacle;
  "skid on dirt" is for every surface but tarmac (`:110-114`); "Slide" is heard when a secret code is entered as a name
  (`NameEntryScreen::checkName`, `src/overlay3/name_entry.cpp:320`). More in [formats/sound.md](formats/sound.md) 2.
- **Playing.** Nothing plays before a click. In the browser: Web Audio; the context is made by the first click, sleeps between two sounds and is
  closed when the view is left. It runs 0.25 s longer than a sound, whose end is still on its way to the loudspeaker then. A sound stops when
  the tab is hidden (a listener for `visibilitychange`, there while there is a context). If the browser does not let it start
  within 2.5 s, or takes it away later (a phone call), the view says which. On Windows and macOS: [`cpal`](https://github.com/RustAudio/cpal) 0.18 (Apache-2.0, no default
  features) on the default device, which is opened for each sound and closed after it; the recording is fitted to the
  device's rate with straight lines between its samples. For Windows it adds two crates, `cpal` and `dasp_sample`; the `windows` crates are
  there for wgpu. **On Linux the desktop app does not play:** `cpal` needs the ALSA development files there for every build, and
  this app builds without dev packages. It then says so, as it does without a sound device; everything else works.
- **Music.** Play, pause and stop, all notes of the piece as bars (`Song::notes`) with where it is, how long it is and a line where it goes back to, which it does for ever, as in the game. On the right, when the game plays it, and
  that it is played from notes. It is made while it plays (`tmds_core::sound::Synth`, `sounds/music.rs`): on the desktop on the sound device's thread, in the browser in pieces of 0.25 s, at least one second
  ahead, each of which begins on the very sample on which the one before ends. A pause fades in 10 ms on the desktop, and after 10 seconds it lets go of the device, as a race does; in the browser the audio context sleeps, and a hidden tab pauses instead of stopping.
  **Save as WAV** writes two channels of 16 bits at 32 728 Hz, the rate at which the DS mixes: the whole piece, then it goes back once and fades out over 10 seconds, which the view says. That is the same file as
  `tmds sounds export --music` writes, 16 to 18 MB. In the browser that takes 0.7 seconds, in which the page does nothing else; so 10 seconds are handed over before, and what plays has no gap. `--select "Stadium race music"` opens one.
- **Cost.** The archive's names are read once. Only the chosen effect is decoded, and its waveform worked out again only for another
  width. While a sound plays, about 30 frames per second are asked for. When another view is shown, the sound stops and is freed.

### Texts (all languages)

The 753 texts of the main program (spec `docs/formats/strings.md`), read by `blocks::scene::Texts` as in Blocks and Tracks.

- **Table.** Names and the chosen languages side by side, by name; at first as many languages as fit. A click shows a text whole
  in all six, with buttons to copy one, all, or the name, and where the game has it at hand (menus, races and editor,
  everywhere). The second of two texts of one name, which the game can never find, says so.
  Under the languages this version of the game does not offer (German, Italian, British English) a line says so.
- **On a phone** (under 560 points) there is no table: each text has its name and one or two languages, chosen above, below each
  other. A click shows it in all languages, and **Back to all texts** goes back to the same place.
- **Search** in all languages and the names at once, also in languages that are not shown, without regard to case, accents or the
  kind of apostrophe ("demarrer" finds "Démarrer"). Other words start at the top of what they find.
- **Cost.** The 19 files are read once (about 20 ms in a debug build) and the texts are kept. The search runs when its words
  change (under 1 ms over all texts in a debug build), and only the rows in view are drawn. A language that cannot be read is left out and named.
- **Not shown.** The Download Play programs' own set (`strings/download`).

## Measured (M0, Windows 11, RTX 5070 Ti)

| What                                      | Native (release, Vulkan)            | Web (Chrome, WebGPU, `trunk build --release`) |
|-------------------------------------------|-------------------------------------|-----------------------------------------------|
| Load the 32 MiB ROM: read                 | 8 ms (`std::fs::read`, worker thread, warm cache) | 27 ms (dropped `File` read by eframe) |
| SHA-1 of 32 MiB (8 ms slices over frames) | 72 ms                               | 38 ms                                         |
| Longest frame during the load             | n/a (not measured)                  | 21 ms (headless Chrome, `requestAnimationFrame` gaps) |
| wasm size                                 |                                     | 4,391,113 B raw, 1,761,135 B gzip (`wasm-opt -O2`) |

The hex view only formats visible rows, so scrolling a 32 MiB file stays smooth.

M1 (Lua viewer): the largest chunk, `scripts/screens/sta/trackpiecelayout.luac` (index path; 27 379 bytes, 314 globals,
436 tables), takes 3.3 ms to parse, evaluate, disassemble and number (native release; 7 ms in a debug build), once
per selection. wasm after M1: 4,566,091 B raw, 1,861,134 B gzip (`trunk build --release`).

M2 (model viewer, tmds-render): wasm 4,860,442 B raw, 1,987,814 B gzip (.NET `GZipStream`, optimal) with
`trunk build --release --locked --public-url /tmds-toolkit/`; after the M2 review fixes (limits, error scopes,
lazy gallery, shared renderer): 4,910,126 B raw, 2,006,730 B gzip. Converting all 1747 ROM models through the adapter
and the renderer's CPU-side checks, each with two presets, ran within a 9.2 s debug test run (that includes
reading and inflating the ROM's models and the other app tests), i.e. a few milliseconds per conversion; a model
converts once per selection or preset change.

M4 (Tracks view), native release, from the ROM test (no GPU upload in these times): library, texts and all 123 track
headers 12 ms, once; opening a track (placing it and converting every model it uses) 7 ms on average, 20 ms at most.
The largest tracks draw 200 instances (`pla/medium/2`), 599 meshes (`pla/easy/0`) and 27 166 triangles
(`sta/medium/4`). wasm 5,481,884 B raw, 2,244,514 B gzip. Frame times in a browser were not measured.

These maxima are asserted by the ROM test.

M5 (Cars view): wasm 5,667,015 B raw, 2,326,795 B gzip.

M6 (ghosts), native release, from the ROM test: decoding a ghost, checking its path against its track's checkpoints and working out
its notes takes 0.4 ms on average and 1.4 ms at most (270 ghosts); the longest driven line has 10 379 segments. wasm 5,773,771 B
raw, 2,369,713 B gzip.

M7 (Pictures, Sounds, Texts; the ghost and 2D decoders of tmds-core came in between): wasm 5,993,163 B raw, 2,462,588 B gzip.
Checked in Chrome (headless, WebGPU, muted): no audio context before the first click on a play button, asleep after a sound,
closed when the view is left; a PNG and a WAV downloaded; the page requested nothing but its own files.

M8 (your tracks), with M7's views and Files on a phone: wasm 6,175,524 B raw, 2,542,074 B gzip.

M11, trial of the session: wasm 6,275,302 B raw, 2,580,846 B gzip.

M12 and M15, the library and driving, with kept drives: wasm 7,310,231 B raw, 3,015,822 B gzip.

M11, the trial put right after its reviews: wasm 6,302,024 B raw, 2,592,676 B gzip.

M12 (library): wasm 6,639,615 B raw, 2,726,707 B gzip. With the game kept, Chrome and Edge (headless, WebGPU, page from this computer) had it
open 375 to 397 ms after the page began to load; reading, checking and opening it was 32 to 34 ms of that. On the desktop (release, Vulkan, six
starts) wgpu was ready after 540 to 660 ms and the kept game open 40 to 65 ms later. A save followed 8 to 22 ms after it there, and about 110 ms
after it in the browsers.

Session and library together: wasm 6,537,475 B raw, 2,689,847 B gzip. After `TrackPicture` and the ghosts as a list: 6,558,424 B raw, 2,699,642 B gzip. With
the project's own ghosts: 6,633,212 B raw, 2,728,432 B gzip. After what their review
asked for: 6,675,316 B raw, 2,748,957 B gzip.

M12, step 4 and ghosts: wasm 6,730,942 B raw, 2,763,168 B gzip.

The music: wasm 9,554,178 B raw, 3,904,096 B gzip; without it, the same day, 9,503,191 B and 3,880,382 B. So it adds 24 KB to the download. In Chrome and Edge
(headless, WebGPU, muted) a piece played in real time past its end, and its 501 parts lay end to end; the four saved files were byte for byte those of the
native `tmds sounds export`.

M22 (models as files): wasm 10,068,555 B raw, 4,125,170 B gzip; without it, the same day, 9,896,485 B and 4,053,722 B. So it adds 71 KB to the download.

M22 (models in): wasm 10,433,032 B raw, 4,286,968 B gzip; before it, the same day, 10,027,665 B and 4,110,075 B. So it adds 177 KB to the download, 60 KB of them for reading PNG and JPEG. After its review: 10,525,338 B raw, 4,315,511 B gzip, 29 KB more.

## Known limits

- **Web needs WebGPU.** Older browsers, and browsers with WebGPU turned off, get the HTML notice. That is
  intended: there is no WebGL2 path.
- **Hex view pages.** egui lays out in `f32`. A 32 MiB file is ~3.4e7 points tall, where `f32` steps are 2–4
  points, so the rows would jitter. The view therefore scrolls within 4 MiB pages (`< Prev`/`Next >`), and
  "Go to offset" (`0x…`, `…h`, `$…` or decimal) jumps to the right page and row.
- **Memory.** The loaded file is kept once, and the selected entry's bytes once more (for `LoadedFile` that is
  a second copy of the whole file, 64 MiB for a ROM). That is fine at M0 sizes. Revisit if the data source
  hands out large owned buffers.
- **3D views** render into their own offscreen target with depth (tmds-render), shown as an egui image; the M0
  cube spike (a paint callback inside egui's pass) is gone.
- **One single file at a time.** Several can be dropped; the last model or script is the one that stays open.
- **Native file dialog** runs on a worker thread. That is fine on Windows and Linux (xdg-portal). On macOS,
  `rfd` wants the main thread; that is untested.
- The web adapter name is empty: browsers don't expose it.
