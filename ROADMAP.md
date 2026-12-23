# Roadmap

Read-only viewing and rendering first. Each milestone ships something you can open in the desktop app and in the
browser. Every format goes through a spec gate first: its spec is written from the game's code and reviewed
against that code before any decoder is written (see [docs/verification.md](docs/verification.md)).

**Status, December 2026:** M0 to M9 are done. You can try all of it [in your browser](https://hmatt1.github.io/tmds-toolkit/).
What is still open:

- **Side-by-side comparison with the game** running in an emulator. So far the toolkit is checked against the game's own
  code and by eye.
- **A real save:** the code that reads your tracks agrees with the game's own save code, but it has not been tried on tracks
  somebody built in the game.
- **Music:** the game stores its four pieces as notes for its own instruments, so playing them needs a small synthesizer.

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
- Strings in every language. Sound effects. (Visibility data, `.pvs`: the game can read it, but contains none.)

## M8: Custom tracks (read-only)
- Read custom tracks from a save file or a shared-track blob and show them in the track viewer.

## M9: Hosting
- Publish the web build as a static site (GitHub Pages).

## M10 to M20: TMDS Studio
Drive and record ghosts, direct replays with sound and effects, edit inputs, look inside the physics, export videos,
script everything, and train AI drivers. What each step contains and in which order: [docs/studio/requirements.md](docs/studio/requirements.md).

## M21 to M25: build your own tracks and blocks
A track builder, 3D models out and in, a block editor, a converter for tracks from other TrackMania games, and all of it on a real DS.
Nothing of it is built yet: [docs/studio/tracks-and-blocks.md](docs/studio/tracks-and-blocks.md).

## Later
Tools that write: track export and editing, save editing, conversions. These come with their own safety rules
(never edit in place, refuse rather than clamp, keep every unknown byte) and an in-game check of everything they
produce.
