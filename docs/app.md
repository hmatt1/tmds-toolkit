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
- **Centre:** information about the selected entry (key/value lines from the source) and the hex view.
- **Right:** the 3D viewport spike (a lit, rotating cube; drag to spin it, untick "Rotate" to stop it).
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
| `cube.rs`        | Render-path spike: our own wgpu pipeline drawn through an `egui_wgpu` paint callback.    |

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

## Measured (M0, Windows 11, RTX 5070 Ti)

| What                                      | Native (release, Vulkan)            | Web (Chrome, WebGPU, `trunk build --release`) |
|-------------------------------------------|-------------------------------------|-----------------------------------------------|
| Load the 32 MiB ROM: read                 | 8 ms (`std::fs::read`, worker thread, warm cache) | 27 ms (dropped `File` read by eframe) |
| SHA-1 of 32 MiB (8 ms slices over frames) | 72 ms                               | 38 ms                                         |
| Longest frame during the load             | n/a (not measured)                  | 21 ms (headless Chrome, `requestAnimationFrame` gaps) |
| wasm size                                 |                                     | 4,391,113 B raw, 1,761,135 B gzip (`wasm-opt -O2`) |

The hex view only formats visible rows, so scrolling a 32 MiB file stays smooth.

## Known limits

- **Web needs WebGPU.** Older browsers, and browsers with WebGPU turned off, get the HTML notice. That is
  intended: there is no WebGL2 path.
- **Hex view pages.** egui lays out in `f32`. A 32 MiB file is ~3.4e7 points tall, where `f32` steps are 2–4
  points, so the rows would jitter. The view therefore scrolls within 4 MiB pages (`< Prev`/`Next >`), and
  "Go to offset" (`0x…`, `…h`, `$…` or decimal) jumps to the right page and row.
- **Memory.** The loaded file is kept once, and the selected entry's bytes once more (for `LoadedFile` that is
  a second copy of the whole file, 64 MiB for a ROM). That is fine at M0 sizes. Revisit if the data source
  hands out large owned buffers.
- **3D viewport.** The cube draws inside egui's render pass, which has no depth buffer. The convex cube uses
  back-face culling instead. Real model/track viewers will render to their own texture with depth (and MSAA),
  then show it as an egui image. Only one cube viewport per frame is supported (one uniform buffer).
- **One file at a time.** Dropping several files opens the first.
- **Native file dialog** runs on a worker thread. That is fine on Windows and Linux (xdg-portal). On macOS,
  `rfd` wants the main thread; that is untested.
- The web adapter name is empty: browsers don't expose it.
