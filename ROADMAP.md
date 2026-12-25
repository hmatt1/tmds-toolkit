# Roadmap

Read-only viewing and rendering first. Each milestone ships something you can open in the desktop app and in the
browser. Every format goes through a spec gate first: its spec is written from the game's code and reviewed
against that code before any decoder is written (see [docs/verification.md](docs/verification.md)).

**Status, December 2026:** M0 to M9 are done, and so is a good part of [TMDS Studio](#m10-to-m20-tmds-studio): driving, keeping and
sharing drives, many ghosts at once, the race as the game shows and sounds it, editing a drive, the physics lab, videos, and scripts and AI assistants, also in the desktop app that is open. So is a good part of [your own tracks and blocks](#m21-to-m25-build-your-own-tracks-and-blocks). You can try nearly all of it [in your browser](https://hmatt1.github.io/tmds-toolkit/).
What is still open:

- **Side-by-side comparison of the pictures** with the game running in an emulator. The driving has been compared that way, with 206 recorded
  drives; what is drawn, only in part.
- **A save from a real console:** the code that reads your tracks agrees with the game's own save code, and a track built in the game's editor, in an
  emulator, was read and drives the same. Saves that somebody has filled over the years have not been tried.
- **The music on a real DS:** it is compared with recordings of the game in an emulator, note by note and sample by sample, but not with the console.

## M0: Project and app shell
- Cargo workspace, CI (format, lint, unit tests, WebAssembly build).
- Open a ROM (file picker or drag-and-drop), check its SHA-1, read the NDS header and file system.
- Game file system: `vfs.dat`, the `vfs.bin` index, and the files inside `vfs.zip`.
- App: browse every file, with file info and a hex view.
- Web: WebGPU only. Browsers without it get a friendly "not supported" page instead of the app.
- Experiment: building one game function from the decompilation as a test reference.

## M1: Data viewer (Lua)
- Reader for the game's compiled Lua 5.0 scripts, which use fixed-point numbers and a patched table layout.
- App: any `.luac` or `.dcsc` as a table tree, numbers shown both raw and as decimals.
- Unlocks the block catalog, shops, progression, vehicle parameters and the built-in track lists.

## M2: Model viewer
- NSBMD models: geometry, materials, every DS texture format (including 4×4 compressed), palettes, shared
  texture batches; texture and material animations later in the milestone.
- Renderer covering what matters visually on DS: vertex colours, translucency, culling, and fog/toon shading if
  the game uses them.
- App: open any model, orbit camera, wireframe, texture list.

## M3: Block viewer
- Per environment (Stadium, Desert, Rally): the editor's catalog folders, block names, ground and raised models.
- Footprint on the editor grid, collision mesh (`.hzc`) overlay with surface materials, trigger boxes.
- Shop price and unlock information.

## M4: Track viewer
- All 135 built-in tracks (campaign, platform, puzzle) and the editor's starting templates.
- Block placement exactly as the game does it, sky and time of day, start, checkpoints and finish.
- Track info: laps, author time, medal times. Fly and orbit cameras.

## M5: Car and skin viewer
- Each environment's car with all 16 skins, levels of detail, wheels and shadow.
- Shop names, prices and unlock data; vehicle physics parameters.

## M6: Ghost viewer
- The 270 medal ghosts (bronze, silver, gold) played back on their track with a car.
- Timeline scrubbing, playback speed, checkpoint splits, the three medals side by side.
- Player replays only ever exist in the console's memory, so there is no replay file to read. Capturing one from
  an emulator is a possible later addition.

## M7: Asset browser extras
- 2D graphics: tiles, palettes, screens, sprite cells and animations.
- Strings in every language. Sound effects, and the music, played from the game's notes. (Visibility data, `.pvs`: the game can read it, but contains none.)

## M8: Custom tracks (read-only)
- Read custom tracks from a save file or a shared-track blob and show them in the track viewer.

## M9: Hosting
- Publish the web build as a static site (GitHub Pages).

## M10 to M20: TMDS Studio
**There today:**
- Driving on the 90 races, the 15 platform tracks, the 15 puzzles and your own tracks with the game's physics, by keyboard, gamepad and touch, and drives that are kept as ghosts, with their buttons (M10, M15).
- A library that remembers the game, saves, drives and settings, and can save your files as one (M12). What is removed goes to a recycle bin, and only you can empty that.
- The website works without a network after the first visit (M12).
- As many ghosts as you like, with looks, offsets, tags and a table; driven lines and trails, coloured by speed and other values (M13).
- The race as in the game: its sound and music, countdown, display, smoke, lights and cameras, each with a switch (M14).
- The input editor: change a button press and see at once how the rest of the drive changes (M16).
- The physics lab: one step of the race, in arrows, sentences and numbers (M17).
- Save a race as a video, with its sound, on Windows and in the browser (M19).
- Hunt for a time: every finished drive is stored by itself, and you race your own best.
- Scripts, programs and AI assistants can drive, compare and edit ghosts with the command-line tool, or join the desktop app that is open and work there while you watch (M18; tried on Windows).
- Training an AI in Python: a kit to pick what it sees and is paid for, one fair test, and an example that learns a race by itself (the first part of M20).

**Still plans:** AI drivers that you can watch while they learn, on any track ([the plan](docs/studio/training-plan.md)). What each step contains and in which order: [docs/studio/requirements.md](docs/studio/requirements.md).

## M21 to M25: build your own tracks and blocks
A track builder, 3D models out and in, a block editor, a converter for tracks from other TrackMania games, and all of it on a real DS.
**There today:** the track builder, with test drives, copies of the game's tracks and the missing blocks of its puzzles ([docs/studio/track-builder.md](docs/studio/track-builder.md)), and a track into a copy of your save for the real game, with the
command-line tool ([docs/studio/into-the-game.md](docs/studio/into-the-game.md)); 3D models of blocks, cars and tracks for Blender, and back to look at; and blocks of your own, made with the command-line tool, to drive on
and to put into a copy of the game ([docs/studio/own-blocks.md](docs/studio/own-blocks.md)). For tracks of TrackMania Nations Forever `tmds gbx check` counts how much of them there is here ([docs/studio/tmnf-import.md](docs/studio/tmnf-import.md)); it doesn't convert them yet. The rest is planned: [docs/studio/tracks-and-blocks.md](docs/studio/tracks-and-blocks.md).

## Later
Tools that write: track export and editing, save editing, conversions. These come with their own safety rules
(never edit in place, refuse rather than clamp, keep every unknown byte) and an in-game check of everything they
produce.
