# Development

## The parts

One Rust codebase builds the website (WebAssembly), the desktop app and the command-line tool.

| Part | What it does |
|---|---|
| `tmds-core` | Reads the game's file formats into plain data. No file access, so it runs the same on the desktop and in the browser |
| `tmds-render` | Draws DS models the way the DS does, using `wgpu` (WebGPU in the browser) |
| `tmds-sim` | The driving: the game's physics, step by step, in whole numbers, without a picture |
| `tmds-session` | Playing, driving, editing, ghosts and undo as commands, without a window |
| `tmds-files` | New files on the disk and copies of a save, for the app and the command line: nothing is ever overwritten or deleted |
| `tmds-rpc` | The same commands for scripts, programs and AI assistants: rights, files, JSON-RPC, MCP |
| `tmds-video` | Videos as .mp4, with the system's or the browser's own encoder |
| `tmds-app` | The viewer app (desktop and web), built with `egui` |
| `tmds-cli` | The `tmds` command-line tool |
| `tmds-oracle` | Test-only: compiles the game's own code from a local decompilation and checks the toolkit against it |

Useful reading: [ROADMAP.md](../ROADMAP.md), [app.md](app.md), [studio/driving.md](studio/driving.md), [render.md](render.md),
[oracle.md](oracle.md).

## Toolchain

`rust-toolchain.toml` pins Rust 1.99.1 with `rustfmt`, `clippy` and the `wasm32-unknown-unknown` target. rustup
installs it the first time you run `cargo` in the repository (or run `rustup toolchain install`).

## Checks (what CI runs)

CI (`.github/workflows/ci.yml`, on every push and pull request) runs exactly these on Linux, and on Windows `cargo check -p tmds-app`
and the tests of `tmds-video`. `macos.yml` does the same check on macOS, weekly and by hand. They need no ROM and no decompilation.

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p tmds-app --target wasm32-unknown-unknown -- -D warnings   # the app's web-only code
PKG_CONFIG_ALLOW_CROSS=1 cargo clippy --workspace --target x86_64-unknown-linux-gnu --all-targets --locked -- -D warnings   # Linux, from any system
cargo clippy -p tmds-video --target wasm32-unknown-unknown -- -D warnings # the browser's video encoder
cargo clippy -p tmds-models -- -D warnings  # alone, so without wgpu
cargo test --workspace
cargo build -p tmds-core --target wasm32-unknown-unknown
```

`tmds-core` must keep building for `wasm32-unknown-unknown`: no I/O, no threads, no native dependencies.

## Corpus tests (your ROM, run locally)

Tests that read the ROM or the decompilation are `#[ignore = "needs TMDS_ROM"]`, so a plain `cargo test` skips
them and says so. Include them with `--include-ignored`. They read:

| Variable | Value |
|---|---|
| `TMDS_ROM` | path to your TrackMania DS (USA) ROM, SHA-1 `cb3d7bc711edd63b3a079375bbab719d8f6f1ade` |
| `TMDS_DECOMP_DIR` | path to a local checkout of the decompilation (uses its `extract/` and `src/`) |
| `TMDS_GLB_DIR` | `.glb` files to look at in the app's viewer, such as the test with Blender leaves in `TMDS_RENDER_DIR`. Without it `files_that_are_there` checks nothing, and says so |
| `TMDS_BLENDER` | Blender's program, or several with `;` between them, for `tmds-models`' test with real files (`tests/blender.rs`). Nothing of it is shown |

When they are included and a variable is missing, they **fail**, they never pass silently.

PowerShell:

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
cargo test --workspace -- --include-ignored
```

bash:

```sh
TMDS_ROM="/path/to/TrackMania DS (U).nds" TMDS_DECOMP_DIR=/path/to/trackmania_ds \
  cargo test --workspace -- --include-ignored
```

Only the core corpus tests: `cargo test -p tmds-core --test corpus -- --include-ignored`.

What `tmds-core`'s corpus tests check (`crates/tmds-core/tests/corpus.rs`):

- the ROM's SHA-1 is accepted; header CRCs are correct;
- header and overlay table equal ds-decomp's `extract/header.yaml`, `arm9/arm9.yaml`, `arm7/arm7.yaml`,
  `arm9_overlays/overlays.yaml`; the ARM7 binary and overlay files equal the extracted ones;
- every NitroFS path and its bytes equal `$TMDS_DECOMP_DIR/extract/files/...` (and no other files exist); the FNT
  is fully accounted;
- `vfs.dat`/`vfs.bin` are fully accounted (every entry reachable once, every word used once, every name byte
  used); `vfs.zip` is fully accounted (local records, central directory and EOCD tile the file);
- every central-directory record is referenced by exactly one index entry, and every zip path resolves through
  the game's lookup to that record;
- all 3457 VFS files decode (sizes, stream end and CRC-32 checked) and equal what the `zip` crate (zlib-rs
  backend, independent of our `miniz_oxide` decoder) reads from the same bytes.

Robustness tests (`crates/tmds-core/tests/robustness.rs`) build a small zip, index and NDS image in the test
(no ROM data) and check that truncation at every length and thousands of random byte mutations give errors,
never panics. They run in CI.

## The Python package

`crates/tmds-py` builds and is tested without Python like the other crates. Its Python side ([training.md](training.md)) has checks of its own, which CI does
not run. The workflow *Python* (`.github/workflows/python.yml`) runs them on Linux and Windows without the game, when files of `tmds-py` or `tmds-sim` change or by hand, trains an agent on
the made-up track as the guide says it, and builds the wheels for both. By hand, in `crates/tmds-py`, with an environment that has `maturin`, `pytest` and `ruff`:

```sh
maturin develop --release
pytest                      # with TMDS_ROM set, a race of the game too
ruff check . && ruff format --check .
cargo clippy -p tmds-py --features python --all-targets -- -D warnings
```

`python tools/wheel.py --try`, from the top, builds the wheel for the system it runs on: with everybody's licences, looked through for paths of this computer, installed elsewhere and tried. It is in `dist`. The workflow keeps its two for 14 days; nothing is published.

`tmds-train` runs `python/tmds_py/example/ppo.py`. That file has a folder of its own: Python looks into the folder of the file it starts first, and our `cuda.py` would hide what PyTorch calls so.

## Parallel builds

When several builds run at once (e.g. one per crate), give each its own target directory:

```powershell
$env:CARGO_TARGET_DIR = "target/tmds-core"
```

## CLI

The `tmds` binary (`crates/tmds-cli`) reads your ROM; it refuses any other image.

```powershell
cargo run -p tmds-cli -- rom info  "C:\path\to\TrackMania DS (U).nds"
cargo run -p tmds-cli -- rom ls    "C:\path\to\TrackMania DS (U).nds"
cargo run -p tmds-cli -- saves show "C:\path\to\save.sav"   # the tracks in a save; it is only read
cargo run -p tmds-cli -- saves add-track --help             # a copy of a save with one more track in it, also one of the builder's (--track)
cargo run -p tmds-cli -- vfs ls    "C:\path\to\TrackMania DS (U).nds" Scripts/config
cargo run -p tmds-cli -- vfs cat   "C:\path\to\TrackMania DS (U).nds" Scripts/config/vehicles.luac > vehicles.luac
cargo run -p tmds-cli -- vfs extract "C:\path\to\TrackMania DS (U).nds" out\vfs   # --force to reuse a non-empty dir
cargo run -p tmds-cli -- models export "C:\path\to\TrackMania DS (U).nds" sta/easy/0 out\track.glb   # for Blender; also a block, a car, a model
cargo run -p tmds-cli -- gbx check Hills.Challenge.Gbx --game "C:\path\to\TrackMania DS (U).nds"   # how much of a track of Nations Forever there is here
cargo run -p tmds-cli -- gbx open Hills.Challenge.Gbx --game "C:\path\to\TrackMania DS (U).nds" -o Hills.tmdstrack   # and a track for the builder out of it
cargo run -p tmds-cli -- models check out\track.glb   # what a .glb is, and what is different here; needs no ROM
```

VFS paths are matched as the game matches them: case-insensitive, `/` or `\` separators. Note that PowerShell 5's
`>` re-encodes binary output; use `cmd /c "... > file"` or `vfs extract` for binary files there.

## Ready-made downloads

`python tools/downloads/pack.py` builds the archive for the system it runs on, with everybody's licences; `.github/workflows/downloads.yml` does the same for a draft of a release, only by hand. A new dependency with a
licence or a font that nobody has looked at stops it. See [studio/downloads.md](studio/downloads.md).

## Rules

- `tmds` never writes over a DS game, a save, or a file that it reads, also not with `--force`. So every command writes through `crates/tmds-cli/src/writing.rs`, and what programs ask for through
  `folders.rs` in `tmds-rpc`; both ask `never_over`. A test looks that no command has a way of its own.
- Never commit game content: no ROM bytes, extracted files, ROM-derived fixtures, or decompilation source.
  Tests read the ROM from `TMDS_ROM`; synthetic test data is built in the test.
- Formats are specified in `docs/formats/` from the game's code before they are implemented
  (`docs/verification.md`).
