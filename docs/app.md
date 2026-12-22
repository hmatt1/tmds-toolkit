# tmds-app

The viewer, built with `eframe`/`egui` on the **wgpu** renderer. It runs as a native desktop app and in the
browser. On the web it is **WebGPU only**: there is no WebGL2 fallback.

Files are only ever read locally. The app has no game data of its own and never uploads anything.

## Run natively

```powershell
$env:CARGO_TARGET_DIR = "target/tmds-app"      # optional, any target dir works
cargo run -p tmds-app                            # empty window: "Open file…" or drop a file
cargo run -p tmds-app --release -- <file>        # opens <file> at start (handy for large files)
```

wgpu uses egui-wgpu's default backend choice (on Windows: Vulkan, or DX12). Set `WGPU_BACKEND=dx12` (or
`vulkan`, `gl`) to force one. The active backend is shown in the status bar and printed to stderr at start
(`tmds-app: wgpu backend Vulkan (...)`).

Linux needs no extra dev packages to build: winit loads X11 and Wayland libraries at run time.

## Run in the browser

You need the wasm target (already in `rust-toolchain.toml`) and [trunk](https://trunkrs.dev):
`cargo install trunk --locked`. Trunk downloads matching `wasm-bindgen` and `wasm-opt` builds itself.

```powershell
cd crates/tmds-app
$env:CARGO_TARGET_DIR = "../../target/tmds-app"   # optional; relative to crates/tmds-app
trunk serve --release                             # http://127.0.0.1:8080/
trunk build --release                             # static site in crates/tmds-app/dist/
```

`trunk serve` without `--release` also works (bigger, slower wasm). The page must be served from `localhost`
/`127.0.0.1` or over HTTPS: browsers only expose WebGPU in secure contexts.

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

- **Top bar:** "Open file…" (native file dialog / the browser's file picker via `rfd`). Files can also be
  dropped anywhere on the window.
- **Left:** the entries of the current `DataSource`, as a directory tree. Typing in the filter box switches to
  a flat, virtualized list of matching paths.
- **Centre:** information about the selected entry (key/value lines from the source), then tabs: the
  format-specific viewers the registry picks for the file (below), and **Hex** for every file.
- **Bottom:** the status bar shows the renderer and the **active wgpu backend** (`WebGPU`, `Vulkan`, `DX12`,
  `Metal`, `OpenGL`; hover for the adapter name), plus load progress and the timings of the last load.

## Code map (`crates/tmds-app/src`)

| File             | What                                                                                     |
|------------------|------------------------------------------------------------------------------------------|
| `main.rs`        | Native `main`, and the wasm `start_app` export with its panic hook.                      |
| `app.rs`         | `TmdsApp` (panels, tree, selection) and the wgpu setup (`wgpu_options`).                 |
| `data_source.rs` | The `DataSource` seam, and `LoadedFile` (any file, shown as one entry).                  |
| `rom_source.rs`  | `RomSource`: the supported ROM through tmds-core (NitroFS files and the game's VFS files). |
| `loader.rs`      | Reading picked or dropped files off the UI thread, and the SHA-1 computed in time slices. |
| `hex_view.rs`    | The virtualized hex view.                                                                 |
| `viewers/mod.rs` | The viewer registry (`Viewer` trait, `REGISTRY`, `OpenContext`, `viewers_for`).            |
| `viewers/lua.rs` | The Lua chunk viewer: value tree and disassembly (tmds-core `lua`).                       |
| `model_view/mod.rs` | The model viewer (`.nsbmd`): load context, presets, orbit view, side panel, gallery.   |
| `model_view/adapter.rs` | tmds-core `nsbmd` → tmds-render input (draw list, materials, textures, game edits). |
| `model_view/camera.rs` | The orbit camera.                                                                   |
| `model_view/rom_tests.rs` | ROM tests: all models through the adapter, headless renders, review PNGs.        |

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

Two sources exist. When a load finishes, `TmdsApp::handle_input` gets a `LoadedFile` (name, size, SHA-1, bytes)
and tries `RomSource::try_new` on it:

- **The supported ROM** becomes a `RomSource` (tmds-core): `rom/arm9.bin`, `rom/arm7.bin` and the NitroFS files
  under `rom/`, and the game's 3457 `vfs.zip` files under `vfs/` (their zip names, read through `vfs.bin`). The
  identity check (SHA-1 and size, `tmds_core::rom::identify_with_sha1`) uses the digest the loader already
  computed over the same bytes, so the 32 MiB are hashed once. The ROM and VFS tables are parsed once, when the
  source is built, and kept without lifetimes (`RomLayout`, `VfsIndex`, the zip's EOCD); each `read`/`info`
  re-attaches them to the owned bytes as borrowed views, which parses nothing.
- **Anything else** stays a `LoadedFile`, shown as one entry, with the reason it is not the supported ROM in the
  status bar.

Either is passed to `TmdsApp::set_source`.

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
  following the camera, fog; colour slots are placeholders until `config/tracks` is decoded), *Neutral* (start-up
  lights, the file's own colours). The preset decides the game's load-time material edits (`setupMaterials`,
  by the model's category: car, track/misc, other), so changing it converts the model again. A model opens with
  the preset of its category (cars: car viewer; tracks and misc: race; anything else: neutral).
- **View.** Drag to rotate, right- or middle-drag to pan, wheel to zoom, double-click or **Reset view** to go back
  to the default angle fitted to the model's bounds. View modes: shaded, normals, vertex colours, texture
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
  instead of panicking, and a lost device is reported there and in the model tab, which stops drawing. Errors from
  the renderer's own scopes (upload, render) show in the model tab.
- **Not shown.** Cars are drawn alone (the game adds wheels and hubs from the car's parameters, not from the model
  file); animations (`.nsbca`/`.nsbta`/`.nsbma`). `CALLDL` draws (none in the ROM) are converted like shapes.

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
- **One file at a time.** Dropping several files opens the first.
- **Native file dialog** runs on a worker thread. That is fine on Windows and Linux (xdg-portal). On macOS,
  `rfd` wants the main thread; that is untested.
- The web adapter name is empty: browsers don't expose it.
