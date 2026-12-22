# Reference oracles: running the game's own code in tests

Decision record for the M0 experiment "building one game function from the decompilation as a test reference"
(see [verification.md](verification.md), level L2). Crate: `crates/tmds-oracle` (test-only, `publish = false`).

## Decision

1. **Host-compiled decompilation code is the default oracle.** It works: the game's `PackedFileIndex::find`
   (`src/io/packed_file_index.cpp`) and its path normalisation `normalizePath` (`src/io/file_system.cpp`) are
   compiled for the host from a local decompilation checkout, called from Rust, and agree with the ROM's zip on
   all 3457 files and with tmds-core's lookup on 31 382 queries (details below). Use it for any game function
   whose source the decompilation has, which is all of the game's own code.
2. **ROM ARM code under Unicorn is a working second option**, behind the off-by-default cargo feature `unicorn`.
   The ROM's own `VEC_DotProduct` and `VEC_CrossProduct` run under Unicorn and agree with small Rust references
   on boundary and random inputs. Use it for SDK/library leaf functions where the question is "what does the
   shipped machine code do" (fixed-point rounding, overflow wrap), not for game logic. It has heavier build
   requirements (below) and is GPL-2.0, so it stays optional and test-only.
3. Neither oracle runs in CI (no ROM, no decompilation there). CI builds the crate without them and runs its unit
   tests; the reference tests are `#[ignore]`d and run locally with `-- --include-ignored`. When included without
   their inputs they **fail**, they never pass.

## How it is built

`crates/tmds-oracle/build.rs`:

- `TMDS_DECOMP_DIR` unset: compiles nothing, prints a `cargo:warning`, and every oracle call returns
  `OracleError::NotBuilt` (`tmds_oracle::game_code_built()` is `false`).
- `TMDS_DECOMP_DIR` set: compiles the listed game sources (`GAME_SOURCES`, now only `io/packed_file_index.cpp`)
  plus our glue (`cpp/vfs_index_harness.cpp`, `cpp/normalize_path_harness.cpp`) with the `cc` crate into a
  static library, and sets the `tmds_oracle_game` cfg. A set but wrong path fails the build (it was set on
  purpose).
- Functions with internal linkage (`GAME_EXTRACTS`): `normalizePath` is `static inline` in
  `src/io/file_system.cpp`, so no other translation unit can call it, and compiling that whole file would need
  the FileSystem thread, the zip reader, `dsRawFile`/`dsPackedFile` and the SDK's file, archive and message
  APIs. `build.rs` instead cuts the one definition, verbatim, out of the checkout's `file_system.cpp` at build
  time (from the line that starts it to its balancing `}`), writes it to `$OUT_DIR/game_normalize_path.inc`
  with a `#line` pointing back at the game's file, and the glue `#include`s it. The generated file lives in
  Cargo's build directory only; if the definition is renamed or its first line changes, the build fails with a
  message, it never falls back to anything of ours.
- Include path, in order: our `shim/`, then `$TMDS_DECOMP_DIR/src/io` and `src/core` for the game's own headers.
  The decompilation's SDK and MSL include directories are **not** used: the host's C/C++ library replaces MSL,
  and `shim/` replaces the NitroSDK.

Nothing from the decompilation is copied into this repository. `shim/` and `cpp/` are written for this project;
the decompiled sources are read from the user's checkout at build time.

### Shims that were needed

| Header | Why | What it gives |
|---|---|---|
| `shim/nitro.h` | `packed_file_index.cpp` includes `<nitro.h>` | includes `<nitro/types.h>` only |
| `shim/nitro/types.h` | `file_system.h`, `mutex.h`, `thread.h` include it | `u8`..`s64` from `<stdint.h>`, `vu*`/`vs*`, `BOOL`/`TRUE`/`FALSE`, `fx32`/`fx16`/`fx64`, a size `static_assert` |

`normalizePath` uses `u32` (from `shim/nitro.h`), `strlen` from the host's `<string.h>`, and `isupper`/`tolower`,
which the glue replaces with MSL's C-locale rule (below), because the host's versions are undefined for the
negative arguments the game passes.

That was all. The game's `file_system.h` declares `FileSystem`, `Mutex` and `Thread` with methods defined elsewhere
(`file_system.cpp` and others). They are declared but never called, so nothing else has to be linked. One more
include had to go in the glue: `file_system.h` uses placement `new` without including `<new>`. The game's own file
gets it through `<vector>`, but the glue has to include it first.

### Host ABI pitfalls (checked for this function)

- **`sizeof(long)`**: the SDK's `u32` is `unsigned long`, which is 64-bit on Linux/macOS. The shim uses
  `uint32_t`; a `static_assert` in the shim and one in the glue (`sizeof(PackedFileEntry) == 8`) catch layout
  changes.
- **`char` signedness**: the game is built with mwcc `-char signed` (`build.ninja`), not ARM's usual unsigned
  `char`. MSVC's `char` is signed. On GCC/Clang, `build.rs` passes `-fsigned-char`, which matters on AArch64 hosts.
  `find` compares names with `strcmp`, which compares as `unsigned char` whatever the signedness of `char` is, and
  every stored name is ASCII, so `char` signedness does not affect `find`. It does affect `normalizePath`: a
  byte ≥ 0x80 reaches `isupper` as a negative `int`. The game's MSL returns 0 for any negative argument
  (`src/vendor/ARM_EABI_Support_DS1.2/msl/MSL_C/MSL_Common/Include/cctype:83`), so those bytes stay as they are.
  The host C library can't stand in for MSL here: ISO C makes `isupper`/`tolower` undefined for negative arguments
  other than `EOF` (MSVC's debug CRT asserts, UBSan reports). So `cpp/normalize_path_harness.cpp` defines both as
  MSL's C-locale rule, defined for every `int`: exactly `'A'..'Z'` are upper case, everything else (negative ints
  included) is returned unchanged. This is a transcription of MSL's rule, not MSL's code or the ROM's
  `__ctype_mapC` table; `normalizePath` itself (its loop and separator rule) is the game's. The oracle test
  `game_normalize_path_byte_rule` runs it on every byte 0x01-0xFF and finds `/` → `\`, `A-Z` → `a-z`, everything
  else unchanged.
- **Struct layout / packing**: `PackedFileEntry` is four `u16`s (8 bytes, no padding, little-endian like the DS).
  The harness only copies raw bytes into the entry arrays and the root entry. Structs that hold pointers
  (`PackedFileIndex`, `PackedFileArray`) are built by the game's constructor on the host, never copied from ROM
  bytes, so 64-bit pointers are harmless here.
- **32-bit pointers stored as integers**: `PackedFileIndex::listDir` casts `char*` to `u32` (pointers are 32-bit
  on the DS). MSVC compiles that with a warning; GCC needs `-fpermissive` (`build.rs` adds it); Clang has no such
  switch and refuses, so the oracle does not build with Clang as the C++ compiler today. The oracle never calls
  `listDir`, and on 64-bit hosts it would truncate pointers. To use `listDir` (or any code with such casts) we
  would need a 32-bit host build (`i686`), or a shim that maps a 32-bit arena.
- **Pointer past an array**: `find` returns a pointer to the word at the low 15 bits of the entry's `wordIndex`.
  Directories store `wordIndex` 0x7fff, so for a directory path the pointer points 32767 words into a 3457-word
  table. On the DS that is
  harmless until `dsPackedFile` reads through it. In host C++ even forming the pointer is undefined behaviour, so
  the glue gives the table room for 0x8000 words (the real count is still set, as `openZip` sets it). The Rust
  wrapper reports such a result as word index 0x7fff, and `entry_word` gives `None` for it.
- **Trusting input**: the game's code does no bounds checks. `validate_vfs_index` checks that the input cannot
  make the game code read out of bounds or loop forever: exact `vfs.bin` length, reachable links in range, each
  entry reached once, name offsets inside the names block, and a final NUL. The path check rejects interior
  NULs and paths over 0x1ff bytes (`find` copies the path into a 0x200-byte stack buffer). These checks decide nothing
  about the lookup itself.

### The harness stays dumb

`cpp/vfs_index_harness.cpp` fills a `PackedFileIndex` from flat byte buffers in `FileSystem::openZip`'s order
(`src/io/file_system.cpp`): it parses `vfs.dat` with the same `sscanf` format the game uses, allocates
`names` with the same `+ 2` bytes, and reads root, entries, words and names. Then it calls the game's `find`. It
has no lookup logic of its own. `cpp/normalize_path_harness.cpp` only calls the game's `normalizePath` on a
NUL-terminated copy of the caller's bytes (`tmds_oracle::game_normalize_path`; interior NULs are rejected,
since a C caller could not pass them). The Rust side (`src/vfs_index.rs`) does only the safety checks above.
All `unsafe` code is in `src/ffi.rs`.

## What the find oracle established

Run over the ROM: `vfs.dat` = 3716 entries, 3457 words, 64734 name bytes. Every one of the 3457 zip central
directory names, normalised by the game's own `normalizePath` (host-built, as the game's callers apply it),
resolves to a distinct word whose value plus the central directory's offset is exactly that record's offset (as
`dsPackedFile` uses it: `packed_file.cpp`, constructor). Facts for `tmds-core`'s VFS lookup:

- `find` itself does **no** normalisation: mixed case, `/`, leading, trailing or doubled `\` all return null. The
  stored names are all lower case.
- A directory path returns word index 0x7fff (out of the table), not null. All 259 directories do this. A file
  path with a further component (`file\x`) returns null.
- The empty path and `\` return null.
- With two siblings of the same name, the first in the sibling chain wins (synthetic test; the ROM has none).
- Bit 16 of a name offset comes from `wordIndex & 0x8000` (synthetic test with names past 0x10000; the ROM's
  names block is 64734 bytes, so the ROM never sets it).

## tmds-core's lookup against the game's (`tests/core_vs_game.rs`)

tmds-core's `VfsIndex::find` is "the game's `normalizePath`, then `PackedFileIndex::find`". The oracle runs
**both game functions**, so nothing in the comparison is a transcription of ours (an earlier version normalised
the queries with a Rust copy of the rule, which shared tmds-core's assumption; that is gone).

- `core_find_agrees_with_game_find` (ROM): 31 382 queries (every zip name as stored, every directory, upper
  case, `\` separators, leading/trailing/doubled separators, truncated and extended names, names with a
  non-ASCII character) give the same entry in both; 10 632 of them resolve.
- `game_normalize_path_byte_rule`: the game's `normalizePath` on every byte 0x01-0xFF: `/` → `\`, `A-Z` →
  `a-z`, everything else (0x80-0xFF included) unchanged.
- `core_find_agrees_with_game_on_every_ascii_byte` (synthetic): an index with a one-character name for every
  ASCII byte (upper case included) plus non-ASCII names; core and game agree on every one-character query and
  on mixed-separator paths.
- `intentional_divergences` pins down where tmds-core deliberately differs from what the oracle runs:
  - **Embedded NUL**: tmds-core cuts the path at the first NUL (a C string); `game_normalize_path` rejects
    such a path, because a C caller could not pass those bytes.
  - **Bytes ≥ 0x80**: the game leaves them unchanged, as tmds-core does. tmds-core takes paths as UTF-8 `&str`,
    so a lone byte ≥ 0x80 (not UTF-8) can be given only to the game's side.
  - **Paths of 0x80 bytes or more**: `FileSystem::open`/`exists`/`getFileSize` copy at most 0x80 bytes before
    `normalizePath` (and write the terminating NUL one byte past their buffer), so the game would open a file
    whose path is the first 0x80 bytes of a longer query. tmds-core looks the whole path up; the oracle does
    not run that copy (it is the body of `open`, tied to `dsPackedFile` and the memory file), so both sides find
    nothing for the longer path. This truncation is the one part of the game's lookup not checked against the
    game's code. **(ROM)** The longest path is 73 bytes, so it never matters for the ROM's data.

## Unicorn (ROM ARM code)

- Crate `unicorn-engine` 2.1.5, features `arch_arm` only. **License GPL-2.0.** It is an optional dependency of a
  `publish = false` test crate behind the off-by-default feature `unicorn`. Nothing that is distributed (CLI,
  app, web build) depends on it.
- **FX_Mul is not in the ROM**: in the NitroSDK it is an inline function in the headers, so there is no code to
  run. `FX_Div`, `FX_Sqrt` and friends drive the DS's divider and square-root units (I/O registers), which
  Unicorn does not emulate. Writing our own divider model would make the oracle share our assumptions. The pure
  leaf functions are `VEC_DotProduct` (0x02004e6c, ARM, 0x3c bytes) and `VEC_CrossProduct` (0x02004ea8, 0x84
  bytes), so those are what the spike runs.
- `RomArm9::from_rom` maps 4 MiB of main RAM at 0x02000000, loads the ARM9 binary from the ROM header (offset
  0x20, RAM address 0x28, size 0x2c). In this ROM the binary is uncompressed, so its bytes come straight from the
  user's ROM, and the test checks the ROM's SHA-1 first. `call` sets r0-r3, SP and LR to a stop address, with a
  100,000-instruction cap.
- Test `tests/rom_arm.rs`: 1024 boundary combinations (rounding edges ±0x7ff/0x800/0x801, ±0x1000, `i32::MIN`,
  `i32::MAX`, ...) plus 20,000 random vectors of mixed magnitude, compared with a Rust reference for each
  function. All 21,024 cases agree for both functions.
- Negative controls in the dot-product test: a reference without the `+ 0x800` rounding would differ on 10,380
  cases, and one that saturates to `i32` instead of keeping the low 32 bits would differ on 7,708. So the cases
  reach both edges and the comparison can fail. The control also corrected an assumption of ours: wrapping the
  64-bit sum (three `i32*i32` products can exceed `i64`) never changes the result, because only bits 12..43 of
  the sum survive. The reference uses `wrapping_add` only to avoid Rust's overflow panic.

### Build requirements for `--features unicorn` (Windows, verified)

`unicorn-engine-sys` builds Unicorn's C sources with CMake and runs bindgen at build time:

1. **libclang** for bindgen: install LLVM, or for a throwaway setup `pip install --target <dir> libclang`, then
   set `LIBCLANG_PATH` to the folder that holds `libclang.dll`.
2. **A native CMake.** An MSYS/devkitPro `cmake` on `PATH` turns `C:\...` into `/home/...` and fails. Point the
   `CMAKE` variable at a native one, for example Visual Studio's:
   `C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe`.
3. **A short target directory.** The build fails with MSVC `C1083: Cannot open compiler generated file: ''` when
   the path gets too long. `target/tmds-oracle` inside the repository is fine; a deep temp folder is not.
4. Ninja and MSVC (found by `cc`/`cmake`).

Linux/macOS need cmake, a C compiler and libclang from the package manager (not verified here).

### Alternatives if Unicorn becomes a burden

- melonDS, headless (or its core as a library): emulates the divider, square-root unit and the 3D engine, and it is
  also our L3 visual reference. Heavier to drive per function.
- Host-compiling the NitroSDK's C source for such functions from the decompilation. That tests the SDK source,
  not the shipped code, so it adds little over a Rust reference.

## Commands

```powershell
$env:CARGO_TARGET_DIR = "target/tmds-oracle"
# CI case: builds, unit tests only.
cargo test -p tmds-oracle
# Host-compiled game code (find): needs the decompilation at build time and the ROM at run time.
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle -- --include-ignored
# ROM code under Unicorn (needs the requirements above).
$env:LIBCLANG_PATH = "C:\path\to\folder\with\libclang.dll"
$env:CMAKE = "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe"
cargo test -p tmds-oracle --features unicorn -- --include-ignored
```

## Adding a new reference function

Host-compiled game code (the default):

1. Find the function's file in `$TMDS_DECOMP_DIR/src` and list what it includes. Add the `.cpp` to
   `GAME_SOURCES` in `build.rs`, its headers to `GAME_HEADERS`, and any new game include directory to
   `GAME_INCLUDE_DIRS`.
2. Build with `TMDS_DECOMP_DIR` set. For each missing SDK declaration, add the smallest declaration to `shim/`
   (types, macros, `extern` declarations). Write shims from the SDK's documented interface; never copy SDK or
   decompilation code. If the file defines more than you need and pulls in a large dependency graph, link-time
   errors for functions you never call can be fixed with an empty stub in `cpp/` that says it is a stub.
   A `static`/`static inline` function in a large file can instead go in `GAME_EXTRACTS` (file, its first line,
   include name): `build.rs` cuts it out at build time and a glue file includes it, as for `normalizePath`.
3. Check the ABI pitfalls above for the structs involved: pointers stored in game structs, `long`, packing,
   `char` signedness, and casts between pointers and `u32`.
4. Add a C ABI function to a glue file in `cpp/` that only marshals flat buffers in and out, mirroring how the
   game itself feeds the function (cite the caller). Declare it in `src/ffi.rs` (the only module allowed
   `unsafe`, with a `SAFETY:` comment per call), and wrap it in a safe function that validates whatever the game's
   code trusts.
5. Write tests that are `#[ignore = "needs ..."]`, fail when the oracle is not built or the input is missing, and
   compare `tmds-core`'s implementation with the oracle over the ROM's samples and generated inputs.

ROM code under Unicorn (leaf functions only):

1. Take the address from `$TMDS_DECOMP_DIR/dsd-config/arm9/symbols.txt` (ARM or Thumb; for Thumb, call
   `addr | 1`) and check that it reads no I/O registers and calls nothing outside the loaded binary.
2. Add a constant and a typed wrapper to `src/rom_arm.rs` that writes arguments to scratch memory and calls it.
3. Test it against a small Rust reference on boundary values and random inputs, and check the ROM's SHA-1 first
   (the addresses are pinned to the supported ROM). Overlay code also needs that overlay loaded at its address.
