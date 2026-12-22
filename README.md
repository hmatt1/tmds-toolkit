# tmds-toolkit

Viewers and tools for the data of **TrackMania DS** (Nintendo DS, USA release): blocks, tracks, cars and skins,
ghosts, and the rest of the game's assets. One Rust codebase builds a desktop app, a command-line tool, and a
static website (WebAssembly) that runs entirely in your browser.

> **Status:** planning. Nothing is usable yet. See [ROADMAP.md](ROADMAP.md).

## You bring the game

This project contains **no game data**. The tools read everything (models, tracks, ghosts, scripts) from your
own copy of the ROM, on your own machine. The website never uploads your files anywhere.

Supported ROM: TrackMania DS (USA), game code `CTRE`, SHA-1 `cb3d7bc711edd63b3a079375bbab719d8f6f1ade`. Other
releases are refused until they are checked.

## How correctness is approached

The formats were worked out from a byte-matching decompilation of the game, so the game's own code is the
specification. Every format is checked three ways before it counts as done:

1. **Byte accounting:** decoding every sample in the ROM accounts for every byte.
2. **Agreement with the game:** decoded values and derived maths equal what the game's own functions produce.
3. **Visual agreement:** rendering is compared side by side with the game running in an emulator.

Details: [docs/verification.md](docs/verification.md). Format notes: [docs/formats/inventory.md](docs/formats/inventory.md).

Read-only viewing comes first. Tools that write data (track export, save editing) come later, with their own
safety rules.

## Planned layout

| Crate | Purpose |
|---|---|
| `tmds-core` | File formats: bytes to typed data. No I/O; runs natively and in WebAssembly |
| `tmds-scene` | Scene assembly: piece placement, catalog, ghost playback |
| `tmds-render` | DS models to meshes and textures; `wgpu` renderer (WebGPU, WebGL2 fallback) |
| `tmds-app` | `egui` app for desktop and web |
| `tmds-cli` | Inspect, extract, verify |
| `tmds-oracle` | Test-only: checks against the game's own code (needs a local decompilation checkout) |

## Licence

[MIT](LICENSE). This is an unofficial fan project, not affiliated with or endorsed by the developers or
publishers of TrackMania DS, or by Nintendo. TrackMania and Nintendo DS are trademarks of their respective owners.
