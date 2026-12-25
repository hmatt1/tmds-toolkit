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
   on boundary and random inputs. Use it for SDK/library code where the question is "what does the
   shipped machine code do" (fixed-point rounding, overflow wrap, or a library that the decompilation has no source for: the sound driver,
   [The music](#the-music)), not for game logic. It has heavier build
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
  purpose). It also builds the game's Lua as a second library (section "Lua" below).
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
| `shim/nitro/types.h` | `file_system.h`, `mutex.h`, `thread.h` include it | `u8`..`s64` from `<stdint.h>`, `BOOL`/`TRUE`/`FALSE`, `fx32`/`fx16`/`fx64`, a size `static_assert` |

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

## Lua: the game's Lua on the host (M1)

`tmds_oracle::lua::game_canonical_dump(chunk)` runs a `.dcsc`/`.luac` chunk in the decompilation's patched Lua
5.0.2 (`src/vendor/lua`) exactly as the game runs a script, then walks the globals the chunk set with the game's
`lua_next` and renders them in the canonical dump format shared with `tmds_core::lua::canonical_dump`
([formats/lua-chunk.md](formats/lua-chunk.md) §9). `game_run` gives the same walk as data (globals in the globals
table's `lua_next` order, every reachable table once with its entries in `lua_next` order). Spec:
[formats/lua-chunk.md](formats/lua-chunk.md).

### Build (`build.rs`, `build_lua`)

- **Sources**: the Lua files that are in the ROM (`docs/2026-11-22_lua_game_changes.md` in the decompilation,
  table "State"): `lapi ldebug ldo lfunc lgc llex lmem lobject lopcodes lstate lstring ltable ltm lundump lvm lzio
  tm_number` and `lib/lauxlib lbaselib lmathlib ltablib`. Left out as in the ROM: `lparser`, `lcode`, `ldblib`,
  `loadlib`, `lstrlib` (and `liolib`, which the game's build skips). `ldump.c` is linked too, only because
  `lapi.c`'s `lua_dump` refers to `luaU_dump`: the game's linker drops both, a host linker wants the reference
  resolved; it is the stock file from the same tree and nothing calls it.
- **Compiled as C** with `cc`, from a mirror in `$OUT_DIR/lua/`: every Lua file used (sources, every header of
  `include/` and `src/`, `tm_prefix.h`) is copied there with a `#line 1` pointing at the checkout's file. The whole
  tree is mirrored, not only the changed files, because a `"..."` include is looked up beside the including file
  first: a game `.c` compiled in place would pick up the untransformed `llimits.h` next to it. Include order is the
  game's (`-i include -i src`); `tm_prefix.h` is force-included as the game's `-prefix` (`/FI`, `-include`). GCC
  and Clang also get `-fsigned-char` (the game's `-char signed`) and `-fwrapv` (signed overflow wraps on the DS,
  e.g. raw fx32 `+`/`-` in `lvm.c`). MSVC gets `/std:c11` for `lmathlib.c`'s `static inline`.
- **Host transformations** (`LUA_TRANSFORMS`), applied to the mirror only. Each must match its text exactly once
  and keeps the line count, or the build stops:

  | File | Change | Why |
  |---|---|---|
  | `tm_prefix.h` | drop `#include "ansi_prefix.ARM.h"` and the four `FILE` declarations | MSL lines: the host C library replaces MSL (MSVC rejects redeclaring its `FILE` functions) |
  | `src/llimits.h` | `typedef unsigned int Instruction` (was `unsigned long`) | `long` is 64-bit on LP64 hosts; instructions are 4 bytes in chunks (header byte 8). No change on Windows |
  | `src/lundump.c` `LoadSize` | read an `unsigned int` (was `size_t`) | `size_t` is 8 bytes on 64-bit hosts; the DS's is 4 |
  | `src/lundump.c` `LoadHeader` | `TESTSIZE(4, "size_t")` (was `sizeof(size_t)`) | the header must still say 4, as the game checks |

  Everything else in `tm_prefix.h` is the game's: `lua_Number` is `int`, `lua_str2number`/`lua_number2str` are the
  game's `tm_number.c`, `l_realloc`/`l_free` call `game_realloc`/`game_free`.

### Shims (ours, `cpp/`)

| File | Gives | Notes |
|---|---|---|
| `cpp/lua_alloc.c` | `game_realloc`, `game_free` (declared by `tm_prefix.h`; in the ROM the game's allocator stubs 0x02077208/0x02077200) | `realloc`/`free` with a size header and a per-run budget (`lua::MEMORY_LIMIT`, 64 MiB). Over budget it returns NULL and Lua raises `LUA_ERRMEM`, the DS's out-of-heap path. ROM chunks peak at 174 108 bytes. |
| `cpp/nitro_fx.c` | `FX_Div`, `FX_Inv`, `FX_Sqrt`, `FX_ModS32`, `FX_SinCosTable_` (declared by `lvm.c` and `lmathlib.c`) | see below |

The FX functions drive the DS's divider and square-root units (I/O registers), which no host has. Each shim computes
what the unit returns, after the register protocol and rounding of the **ROM's code**. These were disassembled from
the ROM's ARM9 (addresses from `dsd-config/arm9/symbols.txt`) and agree with the SDK source in the decompilation
(`src/vendor/NitroSDK/src/fx/src/fx_cp.c`):

- `FX_Div` (0x02004c68 = `FX_DivAsync` 0x02004dcc + `FX_GetDivResult` 0x02004d38): DIVCNT = 1 (64/32), numerator
  `numer << 32`, denominator `denom` (high word 0); result `(q + 0x80000) >> 20`, low 32 bits (the ROM adds with
  carry into the high word and returns `(lo >> 20) | (hi << 12)`).
- `FX_Inv` (0x02004ca4, `FX_InvAsync` 0x02004d70): the same with numerator `0x1000 << 32`.
- `FX_Sqrt` (0x02004ce0, `FX_GetSqrtResult` 0x02004da0): 0 for `x <= 0`; else SQRTCNT = 1 (64-bit), param
  `x << 32`, result `(r + 0x200) >> 10` (logical).
- `FX_ModS32` (0x02004e30): DIVCNT = 0 (32/32), returns the remainder.
- The units' own arithmetic is GBATEK's documented behaviour and **not checked**: signed division truncating toward
  zero, quotient −1/+1 on division by zero (so `FX_Div(x, 0)` = 0 for every x), remainder = numerator on division by
  zero, `INT64_MIN / −1` wraps, floor square root. Running the ROM's code under Unicorn would not check more: Unicorn
  does not emulate the units, so the check would run a unit model of ours that shares these assumptions. The test
  `fx_shims_known_values` pins known values and compares with an `i128` Rust reference.
- `FX_SinCosTable_` (0x020d438c): 4096 `{sin, cos}` pairs of fx16, **computed** by `build.rs`
  (`round(sin(2πi/4096)·4096)`), not copied. `fx_sin_cos_table_matches_rom` compares all 8192 entries with the
  ROM's table: identical.
- **Reach**: no ROM chunk divides or calls a function (spec §4.2), and the input gate below rejects calls, so the
  math library's functions never run. Only `luaopen_math` calls `FX_Div` and `FX_Inv`, once, to set two statics
  nothing reads back, and a chunk's DIV opcode calls `FX_Div`.

### The run (`cpp/lua_harness.c`), in the game's order

1. `LuaScript::LuaScript` (`src/lua/lua_script.cpp:42-51`): `lua_open`, then `luaopen_base`, `luaopen_table`,
   `luaopen_math`, each followed by `lua_settop(L, 0)`.
2. (ours) Snapshot the library globals into a registry table, under `lua_cpcall`.
3. `ScriptFile::load` (`src/resources/script_file.cpp:78-90`): the chunk in a buffer one byte larger; unless the
   first four bytes are the Lua signature, a NUL is appended and counted.
4. `LuaScript::run` (`src/lua/lua_script.cpp:73-85`): `luaL_loadbuffer`, then `lua_pcall(L, 0, 0, 0)`.
5. `ScriptLoader::load` (`src/lua/script_loader.cpp:21-34`) collects garbage: `lua_setgcthreshold(L, 0)`.
6. (ours) The walk, under `lua_cpcall`: `lua_next` over the globals table, keeping each key that is new or whose
   value is not `lua_rawequal` to the snapshot's; then every table reached, breadth-first, each with `lua_next`.
   The glue emits a flat byte stream; Rust (`src/lua.rs`) decodes it, checks it, and renders the canonical dump
   (globals sorted by name bytes, depth-first table numbering), so all formatting is in one place.

Deviations, none visible in the result: the panic function aborts the process (the game's `onLuaPanic` returns, and
its `ldo.c` then carries on, which is undefined; a panic needs an out-of-memory outside `lua_pcall`); it is
installed right after `lua_open` rather than after the libraries. The chunk name passed to `luaL_loadbuffer` is
`"chunk"` (only used in error messages). The snapshot and walk allocate extra tables and strings; table layout
depends only on keys and insertion order (string hash, float hash of numbers), not on addresses, so this cannot
change any `lua_next` order the dump shows. GC timing differs on a 64-bit host (larger structs), with no visible
effect (no weak tables, no finalizers).

**What "the globals the chunk set" misses**: a global set to nil (absent from `lua_next`) and a library global set
to the value it already had. Neither occurs in the ROM: the test checks that the globals found are exactly the
chunk's SETGLOBAL targets for all 163 chunks.

### The input gate (`lua::inspect`)

The game's Lua trusts its chunks. Before running anything, `inspect` reads the chunk as `lundump.c` does
(including the byte-swapped layout when header byte 5 is not 1) and either lets it run unchanged or refuses it with
`OracleError::LuaRejected`. It decides nothing about results; every ROM chunk passes.

- Not binary (first byte not ESC), or a header `LoadHeader` rejects: run as is; the game fails before reading any
  function (parser stub "parser not loaded", or the header error).
- Refused: a count larger than the bytes left (the game allocates first; on Windows `lu_mem` is 32 bits, so a
  wrapped size lets `luaG_checkcode` read past the code); negative counts, constant tags other than 0/3/4, NULL
  string constants, truncation; prototypes nested deeper than 64; a main function with upvalues (`f_parser` makes
  its closure with none); a function with no instructions (`precheck` reads `code[sizecode-1]`, `ldebug.c:279`);
  NULL strings the game would dereference: the main function's source (`LoadChunk` passes no parent source,
  `lundump.c:190,257`; error messages print it), a local variable's name (`luaF_getlocalname`, `lfunc.c:130`), an
  upvalue's name (`lua_getupvalue`, `lapi.c:890`); opcodes ≥ 35 (`luaP_opmodes` is indexed unchecked); CALL,
  TAILCALL, FORLOOP, TFORLOOP, TFORPREP, SETLISTO, POW (calls a global `__pow`), CONCAT (lengths can wrap 32
  bits), backward JMP; NEWTABLE with `B >> 3 ≥ 32` (the `int` shift in `fb2int`, `lobject.h:326`, is undefined even
  when `B & 7` is 0), with `C ≥ 31` (`setnodevector` computes `twoto(C)` before its `C > 24` check,
  `ltable.c:251-252`; C = 25..30 run and fail with "table overflow"), or with an array hint `fb2int(B)` > 2^24;
  chunks over 16 MiB.
- What is left runs each instruction at most once, calls nothing, and allocates a bounded amount, every request far
  below 4 GiB, so `game_realloc`'s `unsigned` size parameter (the game's declaration) never truncates.

One state runs at a time (a lock): the allocator budget and `lmathlib.c`'s two statics are process-global.

### What the Lua oracle established (`tests/lua_oracle.rs`)

- `every_rom_chunk_runs_in_game_lua` (ROM): all 163 chunks (135 `.dcsc`, 28 `.luac`) load and run; two runs give
  identical walks and dumps; the globals found are exactly each chunk's SETGLOBAL targets. Totals: the spec's opcode
  histogram exactly (§4.2); 674 distinct global names, 3211 globals (at most 314 in a chunk); 123 chunks with a
  `Track` table. And, from the game's own `lua_next`, every number marked **(model)** in spec §4.3: 11 763 tables
  reachable, 503 shared in 18 chunks, 70 with string keys, none mixing string and numeric keys, stored values
  41 331 numbers / 15 578 strings / 9 637 tables / 56 booleans / no nil, and in every table the numeric keys are
  exactly 1..n in that order (lists are dense and walked in index order).
- `game_lua_on_synthetic_chunks`: text gives "parser not loaded"; version 0x51 is "too new"; UNM of 1.0 gives raw
  −4095 (the TM patch); DIV 1.0/3.0 gives 0x555 through `FX_Div`; LOADBOOL B = 2 reads as true; SETLIST stores keys
  as `k << 12`; a shared table dumps as `t1` the second time; indexing nil is a run error; a 2^24-slot NEWTABLE
  exceeds the budget (`LUA_ERRMEM`); a CALL is refused by the gate; a chunk not ending in RETURN fails the game's
  `luaG_checkcode`.
- `fx_shims_known_values`, `fx_sin_cos_table_matches_rom`: above.

Not checked: `hashnum`'s int-to-float conversion uses the host's (round to nearest even) where the game calls the
runtime's `_f_itof`/`_fadd`. They agree on every |raw| < 2^24 (both exact). The spec's model says no ROM chunk puts
a number key in a hash part at all (§4.3); the walk cannot see which part a key is in, so that is left to the
core-vs-game comparison.

## g3d: NitroSystem g3d on the host (M2)

`tmds_oracle::g3d` runs NitroSystem g3d as the game ships it (`src/vendor/nns_g3d` in the decompilation, with the
game's changes) on `.nsbmd` files, and `tests/g3d_oracle.rs` compares it with tmds-core's `nsbmd` on all 1747 model
files of the ROM. Spec of the format: [formats/nsbmd.md](formats/nsbmd.md).

### Build (`build.rs`, `build_g3d`)

- **Compiled whole**, as C, into the static library `tmds_oracle_g3d`: `binres/res_struct_accessor.c`
  (dictionaries, block lookup), `kernel.c` (texture/palette binding), `model.c` (material accessors), `cgtool.c` and
  `cgtool/basic.c`, `maya.c`, `3dsmax.c`, `xsi.c` (the joint scale/matrix tables NODEDESC uses and the texture-matrix
  functions; TM's `cgtool.c` disables Si3d, so `si3d.c` is not needed). Each is mirrored into `$OUT_DIR/g3d/` with a
  `#line` back to the checkout and compiled from there.
- **Cut out** (`G3D_EXTRACTS`): `sbc_tm.c` is the game's whole SBC interpreter (geometry engine, global state,
  matrix library), so only `NNSi_G3dFuncSbc_NODEDESC` and its rotation helper `getRotDataByNodeData_` are cut
  verbatim, from their return-type line to the balancing brace, into `$OUT_DIR/g3d/*.inc`, which the glue includes.
  They are located by identifiers only (function name, and the return type alone on the line before); there must be
  exactly one such definition or the build stops. g3d sources are Shift-JIS, so files are read and written byte for
  byte (one char per byte), never re-encoded.
- **Host transformations** (`G3D_UNNAMED_PARAMETERS`, mirror only, line count kept): five definitions leave a
  parameter unnamed. They are type `u8*` in `NNS_G3dRenderObjSetCallBack`, `const u8*` in
  `NNSi_G3dGetJointScaleBasic`, and `const NNSG3dMatAnmResult*` in `texmtxCalc_flagTRS_` of `maya.c`, `3dsmax.c` and
  `xsi.c`. mwcc accepts that in C; MSVC's C refuses it in every mode (C2055); GCC/Clang only as C23. Each is located by
  function name and type tokens only: exactly one definition of the function, and exactly one parameter whose code
  (comments removed) is just that type. ` tmds_unused` is inserted after the type. No source text is used as an anchor
  (an earlier version anchored on a source comment). None of those functions reads the parameter.
- **Headers**: our `shim/g3d/` first, then `shim/`, the extracts, g3d's own `include/`, and **last** the
  decompilation's NitroSDK `include/`, with `SDK_FROM_TOOL` defined. That is the SDK's own switch for host tools: its
  `fx.h`, `fx_const.h`, `gx/g3.h`, `gxcommon.h`, `ioreg_G3.h` then give every type, constant and macro g3d uses
  (`MtxFx43`, `G3OP_*`, `GX_PACK_*`, `REG_G3_POLYGON_ATTR_*_MASK`/`_SHIFT`, `GX_RGB`, ...) without the
  register-writing inline functions. So the bit positions `model.c`'s accessors use are the SDK's, not ours. Every
  SDK header that would pull in hardware code is shadowed by a shim:

  | Shim | Gives |
  |---|---|
  | `shim/g3d/nitro.h` | `<nitro/types.h>` (ours), `<nitro/misc.h>` (ours), the SDK's `fx.h`, `fx_const.h`, `gx/g3.h`; declarations of `FX_Div`, `FX_DivAsync`, `FX_GetDivResult`, `MI_CpuClear32`, `MI_Zero36B`, `GX_*LoadTex*` (signatures as the SDK documents them) |
  | `shim/g3d/nitro/misc.h` | `SDK_ASSERT` family compiled out (as in the game's release build), `SDK_INLINE`, `SDK_DECL_INLINE` |
  | `shim/g3d/nitro/gx.h` | includes `<nitro.h>` (g3d sources include `<nitro/gx.h>`) |
  | `shim/g3d/nitro/{itcm,dtcm}_{begin,end}.h`, `code16.h`, `code32.h`, `codereset.h` | empty: section and ARM/Thumb pragmas |

- **Our C** (`cpp/g3d_shim.c`): `FX_DivAsync`/`FX_GetDivResult` store the operands and return the Lua oracle's
  `FX_Div` on them (the ROM's `FX_Div` is exactly that pair, see the FX shims above); `MI_CpuClear32`, `MI_Zero36B`
  as `memset`; link-only stubs that abort if reached: `GX_*LoadTex*` (VRAM uploads, used by `NNS_G3dTexLoad` /
  `NNS_G3dPlttLoad`, never called), and `anm.c`'s globals `NNS_G3dAnmFmtNum`, `NNS_G3dAnmObjInitFuncArray`,
  `NNS_G3dFuncBlend*Default` (empty/NULL; read only by `NNS_G3dAnmObjInit` and `NNS_G3dRenderObjInit`, never called).
  `cpp/g3d_harness.c` defines `NNS_G3dRS` and `NNS_G3dRSOnGlb` (sbc.c's in the game) and replaces gecom.c's
  `NNS_G3dGeBufferOP_N`, which writes the geometry FIFO, with a recorder of the commands sent.
- **Link order**: `build_g3d` runs before `build_lua`, because `kernel.c` calls `FX_Div` from the Lua library and a
  single-pass linker (GNU ld) resolves a static library's references only from libraries after it.
- MSVC: `/std:clatest` (`inline`, `_Static_assert`). GCC/Clang: `-fsigned-char`, `-fwrapv` (maya.c's texture-matrix
  products overflow and wrap on the DS), `-std=gnu2x` when supported. Checked once with
  `CFLAGS=/we4013 /we4047 /we4024 /we4133 /we4020 /we4029`: no implicit declarations or pointer/integer mismatches.

### Host ABI

- Model data is read through g3d's own structs from the file bytes. None of them holds a pointer, an enum or a
  bitfield (`NNSG3dItemTag` is a `u16`); `_Static_assert`s in the glue pin the layouts the oracle depends on
  (dictionary header and tree node, name, file and block headers, model info 0x2C, `nodeInfo` at 0x40, node data
  header, material data 0x2C, binding entries, TEX0 header 0x3C, texture and palette entries).
- Structs with pointers (`NNSG3dRS`, the draw state) are built on the host by the glue, never from file bytes.
- `u32` is `uint32_t` (`shim/nitro/types.h`), so `long` width does not matter. `char` signedness does not matter: names
  are compared as `u32` words.
- Alignment: g3d reads `u32`/`fx32` fields directly. The file is copied into a `u32` buffer, and the gate requires 4-byte
  alignment of everything g3d reads words from. Every ROM file passes.

### The input gate (`G3dFile::new`)

g3d trusts its data. Before anything runs, the gate follows every path the glue and the g3d functions can take from
the file header and refuses the file (`OracleError::G3dRejected`) unless each read is inside it: header and block
table; every dictionary g3d reaches (model set; per model nodes, materials, shapes, texture->material and
palette->material lists; TEX0 textures and palettes), meaning its header, tree, entry header with the expected
`sizeUnit`, data and names. With 16 entries or more (the only case g3d walks the tree), every link is at most
`numEntry`, every `idxEntry` below it, and every non-root `refBit` below 128. Also: model headers, node data with
every part its flags announce and a pivot index at most 8 (`pivotUtil_` has 9 rows), material data, each binding
list's material indices below the material count (the bind writes those materials), and the TEX0 header. NODEDESC
commands must be NODEDESCs with node and parent indices below the node count and below 64 (the draw state's scale
cache).

**Writes in place.** `NNS_G3dBindMdlTex`/`NNS_G3dBindMdlPltt` write into the model file:

- each bound material's `texImageParam` (+0x14, `|=`), `texPlttBase` (+0x1C), `magW`/`magH` (+0x24..+0x2C);
- each binding entry's `flag` byte (entry +3) (`kernel.c` :800, :804-809, :813, :1066, :1070).

The gate records those bytes as writable for every material and binding entry. It records as protected everything
g3d reads to find its way: file header, block table, block headers, every dictionary's header, tree, entry header,
data and names (for the binding lists: each entry's `offset`/`numIdx`), model headers, node data, material block
headers, binding index lists, and the TEX0 header. It refuses a file where a writable range overlaps a protected one;
otherwise a bind could rewrite an offset, count or index under g3d, and the gate's checks would no longer describe the
file. Writable ranges may overlap each other (shared material data or shared binding entries change only values). The
FFI states this as `g3d_bind`'s additional precondition.

The gate decides nothing about results. All 1747 ROM files pass it. Unit tests (CI):

- every truncation of a synthetic file is refused, and single-byte mutations never panic;
- a pivot index of 9 is refused and 8 accepted;
- overlaps are refused for overlap: material data on the material dictionary, `magW`/`magH` on a binding entry, an
  index list on `texImageParam`, a texture->material dictionary aliasing the material dictionary;
- a palette->material list sharing the texture->material entry is accepted;
- the sweep finds an overlap with a long earlier range.

### What runs, and how the game uses it

- **Dictionaries**: `NNS_G3dGetResDictIdxByName`, `NNS_G3dGetResDataByName`, and the typed lookups on them
  (`NNS_G3dGet{Mdl,Node,Mat,Shp,Tex,Pltt}IdxByName`, `NNS_G3dGet{Tex,Pltt}DataByName`); names and data by index.
- **Texture binding: the game does not call g3d's binding functions.** Its `Model::bindTextures`
  (`model_resource.cpp:434-521`) and `TextureManager` (`texture_manager.cpp`) do the binding themselves. The only g3d
  functions they call are `NNS_G3dGetResDataByName` and `NNS_G3dGetResDictIdxByName` on the TEX0 palette dictionary
  with the texture's `_pl` name (`createTexture` :160, `getPaletteSize` :299, :319) and `NNS_G3dPlttGetRequiredSize`
  (:318). The oracle runs those exactly as called. The game's own classes are not host-built: `Model` derives from
  the resource system (`Resource<GraphicsNames>`, `graphics_manager.h`, ~1000 lines of further dependencies), and
  `createTexture` allocates VRAM. As a second reference for the binding itself, the oracle runs g3d's own
  `NNS_G3dBindMdlTex` + `NNS_G3dBindMdlPltt` (`kernel.c`), offered the TEX0 blocks in the order the game's manager
  searches them (the model's load context, `tmds_core::nsbmd::bind::game_load_context`, then the model's own TEX0).
  g3d binds by name, the game by dictionary position for a model's own TEX0. They agree when the
  texture->material list holds the TEX0 names in TEX0 order, which is true for every ROM model (nsbmd.md §13).
- **Materials**: `model.c`'s `NNS_G3dMdlGetMdl{Diff,Amb,Spec,Emi,LightEnableFlag,PolygonMode,CullMode,PolygonID,
  Alpha,FogEnableFlag,DepthTestCond,1Dot,FarClip,XLDepthUpdate}` and the `NNSG3dResMatData` fields through
  `NNS_G3dGetMatDataByIdx`.
- **Nodes**: the game's NODEDESC (`sbc_tm.c:858-969`) with `getRotDataByNodeData_` (:792-856), in a draw state set up
  as `G3dDrawInternal_` sets it (`sbc_tm.c:220-233`: cleared, `isScaleCacheOne[0] = 1`, the joint scale and matrix
  functions of `cgtool.c`'s tables by the model's scaling rule, `NNS_G3dRS` pointing at it as `drawRenderObj` does).
  The joint-matrix function is wrapped to capture the `NNSG3dJntAnmResult` and still runs, so the commands it sends
  (MULT_4x3, MULT_3x3, TRANS, SCALE) are recorded too.
- **Texture matrix**: `NNSi_G3dSendTexSRTMaya` (`cgtool/maya.c`), called directly as MAT does in TM
  (`sbc_tm.c:654-655`); the recorder captures the packed command and its 18 words.

### Left out: what depends on VRAM

- `texImageParam` bits 0-15. The game writes the texture's VRAM key there (`bindTextures` :469); g3d writes the TEX0
  entry's own offset plus the TEX0's key. Only bits 16-31 are compared.
- `texPlttBase`. The game writes the palette's VRAM key (shifted unless 4-colour, :488-498); g3d writes the palette
  offset plus the TEX0's palette key. With the ROM's keys (0), g3d's value is the palette's own offset (>> 1 unless
  4-colour), so it is checked against **which palette** g3d bound, not against tmds-core's value.
- VRAM allocation (`NNS_GfdDefaultFuncAllocTexVram`/`AllocPlttVram`): when it fails, `createTexture` returns no
  texture and the materials stay untextured. tmds-core assumes it succeeds; not checkable without the VRAM managers
  and the game's state.
- Uploads (`loadQueuedTextures`, the 4x4 palette-index placement) and `NNS_G3dTexLoad`/`NNS_G3dPlttLoad`.

### What the g3d oracle established (`tests/g3d_oracle.rs`, ROM)

All 1747 files pass the gate and tmds-core's parser. Results, all identical between g3d and tmds-core:

- `g3d_dictionary_lookups_match_core`: 10 738 dictionaries (1747 each of models, nodes, materials, shapes,
  texture->material, palette->material; 128 each of TEX0 textures and palettes); 27 482 names. For every name, g3d's
  name and first data word by index equal tmds-core's name and the word at tmds-core's entry offset. Queries: each
  name plus its miss variants (first byte's case flipped, last character dropped, a character appended, a byte past
  the NUL set, all-zero, a 16-character non-name), 180 248 in all, 27 514 found. The typed lookup,
  `NNS_G3dGetResDictIdxByName` and `NNS_G3dGetResDataByName` give tmds-core's `Dict::find` on every one. **Limit**: only
  8 ROM dictionaries have 16 entries or more, so only those exercise the patricia walk (1 material, 1 shape, 3 texture,
  3 palette dictionaries).
- `g3d_palette_lookups_as_the_texture_manager_drives_them_match_core`: 128 TEX0 blocks, 587 textures. The `_pl` palette
  is found for all 587 by g3d and by `Tex0::find_palette`, at the same index through all three g3d lookups. The entry's
  offset and flag halfwords (as `createTexture` reads them) are equal; `NNS_G3dPlttGetRequiredSize` = `sizePltt * 8`.
  The upload size `getPaletteSize` computes from g3d's answers equals `Tex0::game_palette_size` for all 587.
  `getPaletteSize`'s own arithmetic and the `_pl` name rule (`createTexture` :144-159) are game code inside VRAM-allocating
  functions, transcribed in the test, not host-built.
- `g3d_binding_in_the_games_load_order_matches_core`: 1744 non-batch models (3 texture batches are never bound),
  5651 texture->material entries. Every entry gets the same file and texture index from g3d and from
  `resolve_textures`; the 90 unresolved are unresolved in both. All 5715 materials on palette lists get the same file and
  palette (90 unbound in both). For the 5625 materials both bound, `texImageParam` bits 16-31, `magW`, `magH` are
  equal; g3d's `texPlttBase` (key 0) is the bound palette's offset for all 5625. Negative control: dropping the load
  context (own TEX0 only) changes 5084 entries (= tmds-core's 4710 batch + 374 existing, nsbmd.md §13). **The search
  order is not observable in the ROM**: offering the files in reverse order changes nothing (0 entries), because no
  name is in two of the TEX0 blocks a model's context offers.
- `g3d_model_info_and_material_accessors_match_core`: 1747 model headers and infos equal (all scaling rule 0 = basic,
  all texture-matrix mode 0 = Maya). For 5756 materials, the raw `NNSG3dResMatData` fields equal tmds-core's, and
  `model.c`'s 14 accessors equal the bit layout of nds-3d.md §5-6 applied to tmds-core's words. Census: alpha 31 in all;
  cull mode 2 (5729) / 3 (27); light mask 1 (4631) / 8 (1083) / 0 (42); polygon mode 0 (5724) / 1 (32); polygon ID 0.
- `g3d_nodedesc_matches_core_node_srt`: every SBC NODEDESC (1747, in SBC order, length = tmds-core's) and one
  synthetic NODEDESC per node. Result flags, translation, rotation matrix and scale equal tmds-core's decoded node.
  The commands the basic joint function sends (MULT_4x3 with R and T, MULT_3x3, TRANS, SCALE) carry exactly
  tmds-core's values. The ROM's nodes are nearly trivial: 1737 identity, 7 translation only, 2 scale only, 1
  translation + pivot rotation + scale.
- `g3d_nodedesc_matches_core_on_rewritten_rotations`: that one 44-byte node, rewritten in memory (same size, nothing
  saved): all 9 pivot indices × 8 sign combinations × 4 (A, B) pairs (288), and 256 full-rotation variants (no
  translation, `_00` + 8 fx16, scale) with spread values. tmds-core parses each, and NODEDESC's result and commands
  equal tmds-core's node.
- `g3d_texture_matrix_matches_core`: `NNSi_G3dSendTexSRTMaya` against `nsbmd::texmtx::maya`. The 193 ROM materials with
  `TEXMTX_USE` (cases ROTZERO|TRANSZERO 17, all three 176); all 8 cases on every material's values (46 048); 20 000
  stress inputs (edge and spread values, SET and MULT, magnification on and off, sizes 0-1024 including 0 into the
  divider). The packed command (MTX_MODE, LOAD/MULT_4x4, MTX_MODE), the modes (3, 2) and all 16 matrix words are equal.
  Negative controls: the wrong case differs on 19 991, skipping the magnification on 18 392 of the 20 000.

**No mismatch with tmds-core was found.**

### Not run, and why

- The game's own `TextureManager`/`Model::bindTextures` (see above): replaced by the g3d functions they call plus
  g3d's binding as a second reference.
- Maya segment-scale compensation and the Maya/Si3d joint paths. Every ROM model uses scaling rule 0, so NODEDESC runs
  the basic functions only. tmds-core models rule 0 only (`MatrixOp::Node`). The oracle can run Maya (`cgtool.c`'s table
  entry 1) but there is no ROM input and no tmds-core counterpart. Si3d is NULL in TM's tables (`node_descs` returns
  `None`).
- Animation (`anm.c`, `.nsbta`/`.nsbma`), the rest of the SBC interpreter (MAT's result building, SHP, ENVMAP,
  PRJMAP, the material cache), and the global state (`glbstate.c`): not in this oracle.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m2-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test g3d_oracle -- --include-ignored --nocapture
```

## M3: track pieces, collision meshes, texts

L2 for M3: tmds-core `pieces` (read from overlay 2 by its ARM interpreter), `hzc` and `strings`, against the game's
own source code host-built from the decompilation. Module `tmds_oracle::m3` (`pieces`, `hzc`, `strings`); tests
`tests/pieces_core_vs_game.rs`, `tests/hzc_core_vs_game.rs`, `tests/strings_core_vs_game.rs`.

### Build (`build.rs`, `build_m3`)

One static library `tmds_oracle_m3` (C++). Nothing is copied into the repository:

- **Cut out at build time** into `$OUT_DIR/m3/*.inc` (`m3_extracts`, mechanical cut by the first line's prefix,
  `extract_item`; each item behind a `#line` to the game's file):
  - `src/overlay2/ov002_track_piece_catalog.cpp`: the 58 `s_grid_*` lines, `TrackPieceShape0..57` (constructors,
    `getGrid`), `rotatedShapeGrid` + `rotateShapeGrid`, `trackPieceCatalog`, `TrackPieceCatalog::TrackPieceCatalog`,
    `TrackPieceCatalog::getShape`;
  - `src/overlay2/ov002_track_piece.cpp`: `s_off_00..13`, `trackPieceUpdateTransform`, `trackPieceIsStart`,
    `IsFinish`, `IsMultilap`, `IsCheckpoint`;
  - `src/collision/collision_mesh.cpp`: `CollisionMesh`'s constructor and destructor, `load`, `loadMaterials`,
    `MaterialProperties::findFloat/findBool/findString` and their helpers (`propertyCount`, `resizeProperties`,
    `propertyAt`, `assignString`, `copyChars`), `parseMaterialValues`, the four empty virtuals;
  - `src/menus/text_table.cpp`: `stringsFolder`, `stringPartFolders`, `languageCodes`, `TextTable::TextTable`,
    `loadTokens`, `textTableLoad`, `textTableUnload`, `textTableSetLanguage`, `textTableReadPart`, `textNameHash`,
    `textNameEquals`, `textTableFindId`, `textTableGetText`.
- **Compiled whole, in place:** `src/resources/name_tables.cpp` and `src/resources/pooled_string_pool.cpp` (the
  game's `NameId`/`NameTable` and string pool: material and property names go through the game's
  `NameTable::normalize` and are compared by id).
- **Game headers used as they are:** `ov002_track_piece_shape.h`, `ov002_track_piece_catalog.h`, `fx_vec3.h`,
  `fx_vec3_impl.h`, `collision_mesh.h`, `collision_grid.h`, `file_stream.h`, `name_table.h`, `text_table.h`.
- **Host transformations** (applied to the cut text only, exact text once, line count kept):
  - `CollisionMesh::load`: the buffer it reads into is a C99 variable-length array (the game turns on mwcc's C99 mode for that
    function). It becomes a `std::vector<char>` and a pointer into it, because MSVC's C++ has no such arrays.
  - `TextTable::loadTokens`: **host ABI.** The game clears its table of text pointers as if each were 4 bytes, the DS's
    pointer size. The factor becomes `sizeof(char*)`: with 8-byte host pointers half of the table stayed uninitialised and
    `textTableGetText` returned a garbage pointer (found: an access violation on the first run).
- Include order: `shim/game` (M3 only), `shim`, `$OUT_DIR/m3`, then the decompilation's `src/io`, `src/resources`,
  `src/collision`, `src/overlay2`, `src/menus`. MSVC: `/EHsc`; GCC/Clang: `-fsigned-char -fwrapv` (not tried).

### Shims (ours)

- `shim/game/nitro.h`, `shim/game/nitro/fx/{fx,fx_cp,fx_vec}.h`, `shim/game/nitro/{code32,codereset}.h`: fx32
  constants; `VecFx32`, `MtxFx43` (12 and 48 bytes, asserted), `FX_MulInline` and the `VEC_*` prototypes, cut from the SDK's
  `fx.h` and `fx_vec.h` at build time (`m3_extracts`); `MI_CpuClear16`, `MI_CpuCopyFast`,
  `MTX_Identity43`; `MTX_Inverse43` does **not** invert (its only caller writes a matrix nothing compares);
  `VEC_Normalize`/`VEC_CrossProduct`/`FX_Inv` are declared only (named by code that is never called).
- `cpp/m3_shims.h`: `RefCounted`/`RefPtr` (counted, deleted at 0), `FileResource<T>` (empty base), and
  `TmdsFileSystem`/`fileSystem`: what `fileSystem->open` reaches. `cpp/m3_fs.cpp`: an in-memory file table filled
  from Rust; lookup ASCII-case-insensitive (the game's `FileSystem::open` lower-cases); a stream returns at most what
  is left (as the game's streams). Every open (path as asked) and every read (offset, asked, given) is logged.
- `cpp/pieces_harness.cpp`: `TrackPiece` (the fields the compiled functions touch), `RaceSetup` (`environment`),
  `raceSetup`, `Visual3d` (a matrix); `trackPieceUpdateMarkers` and `trackPieceUpdateCentre` count calls only.
- `cpp/hzc_harness.cpp`: `CollisionMesh::computeNormals` counts calls only (tmds-core has no normals);
  `initCollisionGrid` is ours: it keeps the counts, origin and size it is given and leaves the derived scales
  zero.
- `cpp/strings_harness.cpp`: frees what the game allocated (the game never frees its one `TextTable`).

### Input gates (refuse; never decide a result)

- `m3::hzc::check_file`/`check_name`/`check_values` (+ `_with`): a short header, zero vertex/triangle counts, a
  count whose bytes are not all in the file, `nCells` ≠ product of `dims` (product in checked `u64`; overflow is
  refused), a grid with `nLinks` 0, a value string with one of the three malformed forms (`docs/formats/hzc.md` 6.1),
  a `float` value whose `(fx32)(atof(v) * 4096.0 + 0.5)` is not finite or outside `s32` (undefined in C; decided by
  the glue with the host's own `atof`, the one the compiled game code calls, and tmds-core's bounds), names too short
  for the `_dup` test.
- `m3::strings`: `check_tokens` (header, blob ≤ 0xFFFF, terminated records, bucket boundaries on records, part bytes,
  part counts); `load` computes the game's buffer size as the game does (`partSizes[0]`, or `partSizes[0] +
  partSizes[part]` in `u32`), refuses a sum that would wrap and any size above `MAX_TEXT_BUFFER` (64 MiB: no
  `bad_alloc` across `extern "C"`), then texts that would overflow it; `find_id` follows the game's walk record by
  record **with the game's own `textNameEquals` and `textNameHash`** and refuses a query whose walk would run out of
  records (the game reads past `names` there); every query is padded with NULs (the comparison may read past it).
- `m3::pieces`: rotations above 3, indices out of range.

### What the M3 oracle established (ROM, 2026-12-22)

- **(a) pieces:** the 58 shapes in the catalog constructor's order: ids, `(sx, sy, sz)`, `unk_0b`, grids (1 382
  bytes) identical to tmds-core's ARM-interpreter extraction; `rotateShapeGrid` for 58 × 4 rotations identical to
  `Shape::rotate`; `getShape` on 74 ids (−3..64 and extremes) identical to `CodeTables::shape`; the four predicates
  over ids 0..255 in 3 environments, plus −1 and NULL (3 096 calls, 40 true) identical to the role sets; the 14
  `s_off_*` tables identical, and `trackPieceUpdateTransform`'s offset for every shape × rotation (232) identical to
  `CodeTables::model_offset`. No mismatch.
- **(b) hzc:** all 771 files. 762 loaded in full: the opened path (`graphics/<name>.hzc`), every read (11 013, each
  against a tmds-core layout field, offset and size, whole file read), vertices, triangles (59 944 in all files),
  grid (dims, origin, size, cells, links), surfaces, 910 materials (name as the game's `NameId` holds it = tmds-core
  `game_name()`; parsed properties: all empty) identical. 9 files (the `:tarmac ` value strings) are refused by the
  value gate, and tmds-core flags each as malformed; the game's loader was run on a copy with `nMats` 0: geometry,
  grid and reads up to the surfaces identical. `_dup` names (40 files × 3 suffixes) load exactly what the plain name
  loads. `parseMaterialValues` on 5 000 generated strings (8 hand-written among them; floats, bools, strings,
  unknown and space-prefixed types, case and slash variants of names, repeated names, empty values, trailing
  commas, C `atof` edge forms) and one with a NUL: 4 452 run, 7 195 properties identical; 548 refused by the float
  gate, and tmds-core leaves a float unspecified in each. The 35 `atof` edge forms alone (`none`, `no`, `invalid`,
  `ice`, `inf`, `INFINITY`, `nan`, `0x`, `0x1p4`, `0xg`, ` 1.5`, `1e3`, `+.5`, `-0`, empty, the `s32` limits, …):
  25 identical (with tmds-core's C99 `strtod` model, review item D1), 10 refused (inf/nan spellings and 4 values
  outside `s32`), each `None` in tmds-core. The tests assert these counts (762 + 9 files, 40 `_dup` files and 120
  loads, generated strings and properties), so they cannot pass with nothing compared. No mismatch.
- Host note (2026-12-22, `cpp/m3_fs.cpp`): a stream does no `memcpy` for a 0-byte read (an empty file's data pointer
  comes from an empty Rust slice). Every M3 test also passes run alone (`--exact`): the piece entry points create the
  game's global catalog first.
- **(c) strings:** `tokens.dat` header, all 256 bucket offsets and first numbers, and the 753 records' hashes
  identical. 6 languages × 3 loads (Common alone, + FrontEnd, + BackEnd): the files the game opens are exactly
  `str_path`'s; `textTableFindId` + `textTableGetText` for every name (13 554) and every text number (13 554)
  identical. 12 519 variant and miss queries: 12 459 run and identical (780 hits, incl. upper-case and the
  "space" rule), 60 refused by the walk gate, all in bucket 255 (the game would read past its blob; tmds-core
  answers none). No mismatch.

### Not run, and why

- Normals (`computeNormals`, `VEC_*`), the grid's derived scales (`initCollisionGrid`'s `FX_Div`/`FX_DivFx64c`/
  `FX_InvFx64c`): no tmds-core counterpart. (`buildGrid` has one since M23, see there.)
- `atof`: MSL's is not in the decompilation; the host C library's runs in `parseMaterialValues`.
- The `:tarmac ` value strings: undefined behaviour in the game (no `(`).
- `TrackPiece` beyond the shape table (models, markers, the detail centre, the inverse matrix), the catalog's Lua
  readers (`loadLayout`, `loadPieceData`): the latter are covered against the game's Lua by the M1 oracle, not here.
- The region and language choice (`Application::readRegion`, `textTableDefaultLanguage`,
  `textTableHasConsoleLanguage`): they need the cartridge FS and `OwnerInfo`; region 1 is passed in.
  `strings/download`: the main program never reads it.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m3-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test pieces_core_vs_game --test hzc_core_vs_game --test strings_core_vs_game -- --include-ignored --nocapture
```

## M4: tracks

L2 for M4: tmds-core `tracks` against the game's own track code, host-built, over all 123 `Track` tables of the ROM and
over generated tables. Module `tmds_oracle::tracks` (`TrackFiles`, `TrackGame`); test `tests/tracks_core_vs_game.rs`. Spec:
[formats/tracks.md](formats/tracks.md).

Both sides get their file paths and contents through tmds-core's `Rom` and `Vfs`; from there on they are separate. The
game's side runs the scripts in the game's Lua (M1's library), walks them
with the game's `LuaRef`, builds its catalog with `loadLayout`/`loadPieceData`, loads `.hzc` files with
`CollisionMesh::load`, and reads the sine table from the ROM's bytes at run time (a negative control changes one entry and
checks that exactly the pieces of that rotation change).

### What runs, in the game's order

Lines are those of the decompilation at `8a30d68`; the function names are the anchor.

1. `TrackGame::begin`: `TrackScene::TrackScene` (with `trackSceneLoadConfig`, `ov002_track_scene.cpp:460`), then
   `trackSceneLoad` (`:231`): sky, ground, lights, collision plane, catalog, surroundings.
2. Races and platform tracks: `raceTrackLoad` (`ov002_race_track.cpp:460`), which names the script from `RaceSetup`, calls
   `trackLoaderLoadTrack` (`ov002_track_loader.cpp:100`) and `raceTrackFillGrid` (`ov002_race_track.cpp:1139`). Puzzles
   and prebuilds, which `raceTrackLoad` does not load: `trackLoaderLoadTrack`, `editorGridAddPieces`
   (`ov002_editor_grid.cpp:176`), `raceTrackSetPieces(.., TRUE)` (`ov002_race_track.cpp:1099`), in modes 7 and 6 (as
   `TrackEditor::enter`, `track_editor.cpp:457`, and a test drive's start do), so their pillar rule runs against the
   editor's grid.
3. `TrackGame::restart`: `RaceState::restart(TRUE)` whole (`race_state.cpp:226`): finish lines, checkpoints,
   `raceTrackSetCurrentPiece` (`ov002_race_track.cpp:710`; the start piece's and its pillars' collision),
   `setRespawnPoint` (`race_state.cpp:475`), `trackSceneSetStartPoint` (`ov002_track_scene.cpp:528`; the drop).

On their own: `raceSetupReadTrackInfo` (`race_setup.cpp:341`), `trackSceneUpdate` (`ov002_track_scene.cpp:358`),
`castSegment` from any point (`collision_world.cpp:129`), also with the start piece's mesh turned about any axis,
`CarRecording::loadFile` (`car_recording.cpp:421`),
`RaceResultScreen::getRaceMedal` (`race_result_screens.cpp:577`), the `Progression` constructor and its getters,
`TrackInfo::setAuthorTime` (`track_info.cpp:97`), `HudTimer::updateDigits` (`ov002_hud_timer.cpp:325`).

### Build (`build.rs`, `build_m4`)

One static library `tmds_oracle_m4` (C++), built before the others because it uses the game, M3 and Lua libraries (GNU ld
resolves references only from libraries after it). `m4_extracts` is the full list of what is taken; nothing is copied into
the repository.

- **Included whole** from the checkout: `lua_ref.cpp`, `lua_script.cpp`, `ov002_track_piece_catalog.cpp`,
  `collision_shape.cpp`, `collision_grid.cpp`, and the classes' headers. `ov002_track_piece.cpp` is whole too, mirrored into
  `$OUT_DIR/m4/` because a transformation applies to it.
- **Cut out** (as for M3): the named functions of `ov002_track_loader.cpp`, `ov002_race_track.cpp`, `ov002_editor_grid.cpp`,
  `ov002_track_scene.cpp`, `race_state.cpp`, `race_setup.cpp`, `track_info.cpp`, `collision_world.cpp`,
  `collision_mesh.cpp`, `trimesh_primitive.cpp`, `matrix_math.cpp`, `progression.cpp`, `car_recording.cpp`,
  `race_result_screens.cpp`, `ov002_hud_timer.cpp`, `script_file.cpp`, `graphics_manager.cpp` (`modelExists`),
  `visual3d.cpp`; and the NitroSDK's `VEC_*`, `MTX_*`, `FX_*` C functions.
- **One namespace** (`tmds_m4`): M3 compiles some of the same names against reduced stand-ins. C-linkage names ignore
  namespaces, so `shim/tracks/tmds_rename.h` renames those. `name_table.h` stays at global scope: both use M3's compiled
  name tables.
- SDK types come from the SDK's `fx.h` in tool mode, as for g3d.

### Host ABI: what broke on a 64-bit host

Each is a transformation in `m4_extracts` or a stand-in in `cpp/tracks_harness.cpp`. A transformation (`Edit` in `build.rs`)
is located by identifiers and type names, never by quoted statements; it must apply exactly as often as it says, and keeps
the line count:

| Game code | Problem | Handling |
|---|---|---|
| `trackLoaderLoadTrack`, `raceTrackLoad` | the piece list is a `std::vector<u32>` of pointers | `uintptr_t` |
| `trackPieceSetCollision` (`ov002_track_piece.cpp:505`), `transformMeshFromOriginal` (`trimesh_primitive.cpp:197`) | matrix pointers passed as `u32` | `uintptr_t` |
| `raceTrackFillGrid` (`cellAt`, `ov002_race_track.cpp:408`) | `RaceTrack::grid` addressed as byte `0x25c` of the object | `grid[y][x][z]` through a checked function |
| `raceTrackFindNeighboursOfKind` (`ov002_race_track.cpp:1393`) | an empty cell reads `pieces[255]`, past the array | a checked function (below) |
| `LuaRef` (`lua_ref.h:18`), `LuaScriptPtr` (`script_loader.h:11`) | returned by value with a destructor and no copy constructor: right only if the copy is elided, which mwcc always does and MSVC's debug builds do not | copy constructors added |
| `ScriptLoader::load` (`script_loader.cpp:21`), `RaceTrack::RaceTrack` | views with DS byte offsets (`LuaChunkView` on `ScriptFile`; the profile's cameras) | the view filled in by us; a new profile's value |
| `addShapeMaterial` (`trimesh_primitive.cpp:46`) | a `MaterialProperties*` kept as a `CollisionShape*`: needs mwcc's layout of virtual bases | only the material's name is kept |

`race_state.cpp` reads piece kinds through another offset view, which holds on the host; `static_assert`s say so.

### Stand-ins (ours)

- `shim/tracks/*.h`: application, layers, camera, graphics manager and resource tables, recording what the game asks for;
  `cpp/tracks_math.cpp`: the divider and square-root units, `MTX_RotY43` and `MTX_Identity43` (assembly in the SDK). A test
  checks the units against the rules of [GBATEK, "DS Maths"](https://problemkaputt.de/gbatek-ds-maths.htm) (`DIVCNT`
  4000280h to `SQRT_PARAM` 40002B8h): signs, division by zero, the largest negative number over -1, the inverted upper word
  in 32-bit mode. GBATEK leaves two things open, which are our reading: 0 / 0 gives -1, and the square root rounds down.
- `cpp/tracks_harness.cpp`: the file table (paths through the game's `normalizePath`), the collision-mesh table, triggers
  (name, matrix, piece), empty camera, HUD, player, sound and editor-UI functions. Meshes are loaded when a shape is made
  of them, not in the dup pass (the names it gives are compared).

### Input gates and guards (refuse; never decide a result)

`src/tracks/gate.rs` checks every file before any game code reads it: `Track` rows, layouts, `PieceData`, `config/tracks`
and the progression tables on the walk of the game's own Lua; `.hzc` counts, vertex indices and cell lists; ghosts' counts
with the game's `u32` product (a wrap is refused). Two rules come from the game's code: a cell must be a whole number
(`raceTrackGetPieceAt` rounds, so 19.5 would index row 20), and a table that `LuaRef::first` (`lua_ref.cpp:174`) walks must
not be empty (it pops what `lua_next` did not push, and leaves Lua's stack below its start).

A refused file is registered by name only. The game reads a script's globals without a check, so a call that would open a
script that is missing, refused or given without contents returns `TracksRejected` before any game code runs (tested for each
of the six fixed scripts). If one got through, the glue's `ScriptLoader::load` ends the run with an exception. A missing or
refused `.hzc` ends the run as a fault (`CollisionMesh::load` tests `isOpen`); a refused ghost is rejected. Per run: the
table's environment is the run's, and every id is in the catalog the game loaded.

Two guards sit in the glue, where only the game's state can tell. How often each refused:

| Guard | ROM (123 tables) | Generated tables |
|---|---|---|
| a covered cell outside the 20 x 20 x 20 grid, in the race's or the editor's (the game would write next to it) | 0 | 93 of 600, the same 93 that tmds-core refuses |
| `pieces[255]`, when the grid word the DS reads there could be a main-RAM address | 0 of 1 855 610 reads | 0 of 9 565 415 reads |

All other reads of `pieces[255]` match no piece, as on the DS. The gate refuses no ROM file.

**One lock** (`src/lock.rs`) is held around the calls of every reference that keeps state; before M4 the Lua, g3d and M3 references
had one each, and the later ones use their libraries. The VFS index (`vfs_index.rs`) and `lua::fx_shims` do not take it: they
keep no state between calls. A `TrackGame`, `CarGame`, `GhostGame`, `UiGame` or `SaveGame` holds it while it lives, so a test opens
one after the other.

### What the track oracle established (2026-12-22)

**No mismatch with tmds-core on any ROM table, or on any generated table loaded as a race.** Generated Rally tables loaded
as the editor loads them can differ, in two known ways: see "The editor's route" below.

- **Headers, 123 tables:** `raceSetupReadTrackInfo`'s environment, time of day, laps and author time; the loader's
  `TrackInfo`; the race's `lapCount` and `multilap`; all 6478 loader rows in file order (id, rotation, position).
- **Placement, 6478 pieces:** order (57 first in Rally), ids, positions, grid cells, shapes, raised, matrices, model and
  `_low` paths (6051 low models), dup index (1430 not 0) and collision name, the 8000 grid bytes, 1001 pillar parts,
  checkpoint numbers, 502 checkpoint and 126 finish triggers (order, name, piece, matrix), and the number of
  `pieces[255]` reads. Balloon variants 0..2: 87 pieces with another model.
- **Start, 123 tables:** respawn point and direction, dropped point, start matrix, hit (all on the start piece).
- **Sampled drops:** 49 200 segments around the ROM's starts and 27 120 around generated ones: same shape, triangle, distance
  and point, or no hit in both. In these the walk over the mesh's grid (`walkGridSegment`, `collision_grid.cpp:39`) moves
  along y only, because the game turns pieces about the vertical.
- **Turned drops:** 22 140 more through the 15 start meshes turned about arbitrary axes (`trackPieceSetCollision`'s steps with
  a matrix of ours), aimed at triangles and at corners of the mesh's grid. The game's walk took 22 166 steps along x, 28 217
  along y, 27 362 along z, 485 along y and z at once and 138 along all three; 773 different triangles were hit. The code's
  other two ties (x with y, z with x) cannot occur: the plain x or z step takes them first.
- **Generated tables:** 600 dense random ones (507 placed, 26 469 pieces) and 171 Rally columns, a piece 45 at every height
  0..17 over every column of 57s, all loaded as races. The ROM's five 45-on-57 cases all leave no pillars, so only these reach the shortened
  stack (148 pieces).
- **Scene, 9 presets:** the 24 colours, sky spin and angle, light masks and directions, fog, sky, ground and surroundings
  (models, matrices, scale, draw orders), clip planes, the models loaded, and three `trackSceneUpdate` frames.
- **Medals:** finish times of the 270 ghosts; targets and unlock counts of the 30 platform and puzzle tracks; `setAuthorTime` and the HUD's digits on 26 227 values.
- **Grades:** `getRaceMedal` at each limit and one unit either side (1080 cases) follows the rule of tracks.md 2.5, as the test
  writes it out. tmds-core has no grade function, so this checks the spec, not tmds-core.
- **Fact for M6:** `ghosts/sta/practice/0/gold.bin` and `ghosts/sta/practice/4/gold.bin` declare 2500 and 973 bytes more frame
  data than they hold. Nothing is missing: the declared size is too large, and the recordings are complete (M6's ghost spec,
  `docs/formats/ghosts.md` 3.3).

The counts above are pinned in the tests.

### The editor's route: a known limit

tmds-core models a track as it is raced. The game loads puzzles and prebuilds through the editor's grid instead (step 2 above),
and there a table can come out differently. This happens on that route only, and only for a Rally piece 45 above a 57:

1. **Pillar cells.** `editorGridAddPiece` (`ov002_editor_grid.cpp:207`) applies the 45-over-57 rule before
   `raceTrackFillGrid` runs. A 45 it leaves without pillars gets no pillar cells in the race's grid, and collision variants
   that depend on those cells can change with them.
2. **Pillars.** `raceTrackFillGrid` rebuilds shortened pillars by scanning the editor's finished grid
   (`trackPieceCreatePillars`, `ov002_track_piece.cpp:737`), not the race's half-filled one. This also needs overlapping
   pieces: where a later piece has taken the 57's cells, the scan passes them and the 45 gets other pillars. Smallest case: a
   57 at row 1, a 45 at row 6, then piece 1 at rows 1 and 2, all in one column; the pillars start at row 1, as raced at row 3.

What this means for tmds-core:

- **The ROM's tracks are not affected.** All 18 puzzles and prebuilds match on this route. Only `puz/easy/2` has 45s, none above
  a 57.
- **Custom tracks (M8) are shown as raced**, so a test drive in the game's editor can differ from them in these two cases.

`editor_route_differs_only_for_45_over_57` pins the limit. It loads the generated tables and two made by hand in modes 6 and 7,
and compares the game with tmds-core's placement changed by exactly these two rules, in every field; any other difference
fails. In each mode 680 tables are placed and 93 refused by both. Case 1: 227 cells in 52 tables, and 33 collision variants in
16 of them. Case 2: 25 pieces in 19 tables.

By reading the editor's code, case 2 can come from a track built in the game, through the road painter:
[custom-tracks.md](formats/custom-tracks.md) §2.3. It has not been tried in the game.

The tests also pass optimized, and under MSVC's AddressSanitizer (`CFLAGS` and `CXXFLAGS` = `/fsanitize=address`), each
test alone and all together.

### The editor at work (M21)

`tests/build_vs_game.rs` builds at random with the ROM's blocks, in the game's editor and with `tmds_core::build`. What runs is the
game's: `TrackEditor::placeNewPiece` and `commitMove` (`src/editor/track_editor.cpp`), the functions of `EditorGrid` they call, undo and
redo, and `trackPieceMaxHeight`. A run: `TrackGame::open_editor` with a packed track, then `edit` step by step, and `editor` for the
slots and the grid.

- **Stand-ins:** the editor's buttons and sounds (empty); `progression->unlockAll` is 1, so that `editorGridIsFull` goes by the number
  of blocks alone. **The two costs are not compared.**
- **The hand is ours:** a selected block is turned with `trackPieceRotate` and set down with `trackPieceSetPosition`, as the editor's
  buttons do it. `trackPiecePlace` would not do: it leaves the pillars as they were.
- **Compared after each step:** whether the game did it, the blocks and their slots, the block in each cell, full or not. After undo and
  redo only the blocks: the game puts them into other slots.
- **Known difference:** Rally's 45 and 57 in one column, in three forms: the two above, and a 45 put into a 57 or its pillars, which
  `editorGridFindOverlap` does not notice, since a 45 there has no pillars and its own level is taken for one below. The test counts them,
  and fails for any other.

**A puzzle to solve** (`tests/puzzle_vs_game.rs`): the same in mode 7, for all 15. `TrackGame::open_puzzle` opens one as `TrackEditor::enter` does: `editorUiLoadLayout` reads the
stock into the bar, and `editorGridAddPieces` locks the given blocks. The game counts its stock itself (`editorUiOnPiecePlaced`, `editorUiOnPieceRemoved`).

- **Compared after each step** of putting, moving, turning, taking away and *clear all* (`editorGridClear`): the blocks and their slots, the block in each cell, the ten slots of the bar with what is
  left. After undo and redo the blocks and the stock; then both go on from the game's slots.
- **At the end of a round** the game's blocks go to the race's track as `EditorTestDrive::startTestDrive` gives them to it, and are compared with `TrackLibrary::solution`: every block, checkpoint, line and the start.
- **No difference:** 27,557 blocks put, 9,945 moved, 5,828 turned, 5,758 taken away, 2,000 replaced, 425 times all cleared, 70,678 steps undone and 38,559 done again; 5,494 refused for a given block or its
  pillars, 682 for sticking out; 120 test drives begun.
- **Two rules are read, not run,** since they are in the middle of long functions for the stylus: the hand takes no given block (`TrackEditor::handleInput`; the glue looks at the same `TrackPiece::fixed`), and the bar gives
  none at 0 (`editorUiUpdate`). **The second one the real game has shown** in an emulator, in A1 (2026-12-24): with all 8 straights placed it gives no ninth, not for the place of another straight either. There it also
  refused a block on the given finish and on the start, and a straight over a curve gave the curve back.
- **What is meant to differ:** after *clear all* the game has nothing to undo; ours has.

### Not run, and why

- **Read, but not compared** (tmds-core has no such value, or the test does not look): a hit's normal, surface number (pinned for the
  123 starts, not compared) and number of shapes hit; the ground plane's surface number; `lapsLeft`; the number of start pieces; a pillar part's shape and grid
  position.
- **`TriggerPlane` and the trigger classes:** here triggers are compared by name, piece and matrix; crossing them is compared in
  [M6](#m6-ghosts).
- **`GroundParticles::draw`** (`ground_particles.cpp:60`)**:** it writes geometry commands. tmds-core's ground quads have no
  reference here.
- **`Chase1Camera`:** the start camera (tracks.md 5.5) and `config/cameras` are not covered.
- **`raceTrackUpdateDetail`, markers (arrows, arches), start lamps:** a viewer does not use them; the start piece's model
  reaching `trackSceneSetStartModel` is checked for races and platform tracks.
- **`raceSetupSetRace`, `raceSetupNextShuffledTrack`** (`race_setup.cpp:148`, `:228`)**:** they need the profile, the save
  tables and random numbers. The mode rules of tracks.md 1.2 stay read from code.
- **`trackLoaderUnpack`** (`ov002_track_loader.cpp:256`)**, saved tracks:** [M8](#m8-custom-tracks-saves). **Material value strings:** M3.
- **Branches no input reached:** a piece whose neighbours take all nine dup variants (the highest index reached is 6), and a
  drop that hits a pillar (72 sampled starts stand on pillars; no segment hit one).
- `strtod`, `snprintf` and `std::map` are the host's. GCC and Clang builds were not tried.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m4-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test tracks_core_vs_game -- --include-ignored --nocapture
```

## M5: cars

L2 for M5: tmds-core `cars` against the game's own car code, host-built, over the ROM's three cars and 48 skins, generated
numbers and poses, and every record of the 270 medal ghosts. Module `tmds_oracle::cars` (`CarFiles`, `CarGame`); test
`tests/cars_core_vs_game.rs`. Spec: [formats/cars.md](formats/cars.md).

Both sides get the bytes of `config/vehicles` and `config/SkinShop` through tmds-core's `Rom` and `Vfs`. From there on they are
separate: the game's side runs the chunks in the game's Lua and reads the sine table from the ROM's bytes. A pose is the same
numbers for both, made up by the test or read back from the game's physics or recording. The game gets a value from tmds-core in
two places, and neither is circular:

- **The gears of the ROM's three gearboxes** are the ones tmds-core parsed. `vehicle_parameters_agree` compares exactly those
  numbers with the ones the game's `loadParams` read, and what is compared here is what each side computes from them.
- **One of the 82 rest-pose drops** starts at tmds-core's closed form. A start decides nothing: the game's steps move the car from
  it, the result is judged by the same equations as the 81 other drops, and those start at heights of the test's own.

The rest pose's equations also use the cars' numbers and gravity as tmds-core has them; both are compared with the game's
(`vehicle_parameters_agree`, `physics_takes_the_same_car`).

### What is compared, and whose code runs

Lines are those of the decompilation at `8a30d68`; the function names are the anchor.

| tmds-core | The game's code |
|---|---|
| `Vehicles::read`: 60 keys per car, gears, surfaces | `VehicleConfig`'s constructor, `loadParams`, `getCarParams`, `getWheels`, `getSurfaceParams` (`vehicle_config.cpp:84-297`), with `LuaRef` |
| `Vehicles::on_surface` | `CarPhysics::updateSurface` (`car_physics.cpp:1508`), all four wheels on the surface |
| `Gearbox::new`, `torque`, `top_speed` | `Gearbox`'s constructor, `setParams`, `gearboxSetGears`, `gearboxGetTorque`, `getTopSpeed` (`ov002_gearbox.cpp:39-93`, `:218-245`) |
| `spin_step` | `CarWheel::spin` (`car_wheel.cpp:158`) |
| `CarRig::new`, `gravity` | `CarPhysics`' constructor: `loadCarParams`, `createWheels` (`car_physics.cpp:802`, `:996`) |
| `CarRig::assemble`, `PoseSource::Physics` | `CarPhysics::updateWheels` (`car_physics.cpp:882`), then `PlayerCarView::setWheel`, `setHubMatrix` and `playerCarUpdate` (`ov002_player_car.cpp:716`, `:952-968`) |
| `CarRig::assemble`, `PoseSource::Recording`; `CarPose::recorded` | `GhostPlayer::update` (`ov002_ghost_player.cpp:116`), `Player::placeCar`, `playerCarUpdate`; from files also `CarRecording::loadFile`, `begin`, `stepFrame`, `readFrame` |
| `body_matrix`, `shadow_matrix`, `SHADOW_OFFSET` | `playerCarUpdate`; the direction from `PlayerCar`'s constructor (`ov002_player_car.cpp:626-635`) |
| `RestPose::closed_form` | `CarPhysics::reset`, `setMatrix`, and `update` whole, on the ground plane `trackSceneLoad` makes (`CollisionWorld::queueSegment`, `castQueuedSegments`, `PlaneShape::intersectSegment`) |
| `look_parts`, `load_order` for `RaceNear`, `RaceFar` | `PlayerCar`'s constructor (`ov002_player_car.cpp:427`), `playerCarSetLod`, `playerCarSetSkin`: model names, draw orders, order of loading |
| `SkinShop::read`, `is_locked`, `SkinLocks` | `loadSkinShop`, `getSkinShopEntry`, `isSkinLocked` (`progression.cpp:397-417`, `:540`), `ShopLocks::reset` and `load` (`shop_locks.cpp`) |

### Build (`build.rs`, `build_m5`)

One static library `tmds_oracle_m5` (C++), built before the others because it uses their libraries. `m5_extracts` lists what is
cut out; `M5_WHOLE_FILES` what is included whole (`car_physics.cpp`, `car_wheel.cpp`, `ov002_gearbox.cpp`, `shop_locks.cpp`,
`random_generators.cpp`, `collision_shape.cpp`, the Lua wrappers and the classes' headers). It shares M4's extracts of the SDK's
fixed-point code and M4's divider and square-root units. `MTX_RotX43` and `MTX_RotY43` are ARM assembly in the SDK, so ours
(`shim/cars/nitro.h`, `shim/tracks/nitro.h`), written from what that assembly stores.

**Three translation units**, because the game's files declare `PlayerCar`, `PlayerCarView`, `CarParams` and `VehicleConfig`
differently: `cpp/cars_harness.cpp` (vehicles, physics, shop, the entry points), `cars_model.cpp` (the car's visuals),
`cars_ghost.cpp` (recordings). `shim/cars/cars_rename.h` renames their C-linkage names.

### Host ABI: what does not hold on a 64-bit host

| Game code | Problem | Handling |
|---|---|---|
| `PlayerCar`'s constructor, `player` member, `isGhost`, `playerId` | pointers to the player and to the car's name in an `int` or `s32` | `intptr_t`: `Edit::Parameter`, `Edit::Local`, `Edit::Cast` in `m5_extracts` |
| `PlayerCarView` in `car_physics.h`, `PlayerCar` in `ov002_player.h`, `PlayerCarView` in `ov002_ghost_player.cpp` | views of `PlayerCar` with the DS's byte offsets; the real class holds pointers | each view is storage of its own. The glue copies `modelSizeY` in, and the car's matrix, `bodyRoll` and `shownLod` across; `setWheel` and `setHubMatrix` go on to the real car. `static_assert`s on the offsets the two ghost views share |
| `CarParams` in `ov002_player_car.cpp` | a second, partial declaration | the same bytes, no pointers: `static_assert`s in both units |
| `matOf` (a `RefPtr<Visual>` read as `RefPtr<VisualShader>`) | needs both classes to find their virtual base alike | they do with MSVC; the test counts the material's holders through the cast (5 in the Stadium, else 1) |
| `CollisionWorldBase` in `car_physics.cpp` | a reduced copy of the interface, called by virtual slot | the same slots in the same order; renamed so that both declarations can be there |

### Stand-ins (ours)

- `shim/cars/*.h`: a pad with nothing held, silent sound, no rumble, the one camera field `updateSurface` sets.
- `cpp/cars_harness.cpp`: `ScriptLoader::load` over the two chunks; the bit reader under `ShopLocks::load` (the bits come from
  the test); the collision world's functions that a flat ground does not call, which throw.
- `cpp/cars_model.cpp`: the layer and the graphics manager, which record what the car asks for; smoke that does nothing; name tags
  and network, which throw. `getModelSize` gives the height the physics needs, which the test computes by the game's formula from
  the values NitroSystem reads (`g3d::ModelInfo`).
- `cpp/cars_ghost.cpp`: the one file. `GhostPlayer::load` is not run; the glue does its three steps that matter (`loadFile`,
  `begin(1, 0, 0)`, the wheels' places from the game's `getWheels`).

Before each placement the glue fills every matrix with a marker. One the game did not write is an error, so an old matrix cannot
pass.

### Input gates (refuse; never decide a result)

`src/cars/gate.rs`, on the walk of the game's own Lua: tables that `LuaRef::first` walks are not empty; vectors have three numbers;
2 to 7 `Gears` pairs; everything else a car holds is a number (a **missing** one is let through); at most 49 shop rows. Ghosts: the
track gate's header check, and the number of whole records, by the lengths `readFrame` takes. The safe layer refuses with
`CarsRejected`: calls out of order, cars that are not loaded, indices outside the game's arrays, and a lean or wheel angle of
`i32::MIN`, for which the game reads outside its sine table and tmds-core returns `CarError::Angle`. The glue checks gears, skins,
records and order again and throws; `the_glue_refuses_on_its_own` calls it directly.

### What the car oracle established (2026-12-22)

**No mismatch with tmds-core.** The counts are pinned in the test.

- **Parameters:** 3 x 60 keys, loaded together and one car at a time as a race does; 60 generated chunks (10 800 keys, each value
  different within a car, keys in random order, 1 to 6 gears). The 12 surface slots, and the numbers in force on 7 surfaces.
- **Gearbox:** the three cars with 166 736 torques (every rpm from -200 to 10 199, one unit either side of each limit, extremes);
  4000 made-up gearboxes with 791 856, half of them with extreme values.
- **Spin:** 203 780 cases, 90 210 at the cap.
- **Parts:** 120 000 live and 120 000 recorded poses, 6000 more of a car at level 2 (body and shadow only). They include random
  and full-range matrices, compressions around the visual limits, the lean's limits, and extremes; 33 118 of the live ones are
  a leaning Desert car.
- **Medal ghosts:** all 270 files, 817 934 records: every whole record before the declared size and the file's end. After each, the
  game's own read position equals the end the gate computed. That is more than the drives hold, because the game reads two files on into leftovers and one past its damage; those poses agree as well.
- **Rest pose:** below.
- **Models:** 192 looks (48 skins, near and far, each also put on by `playerCarSetSkin`).
- **Shop:** 48 rows; 57 600 lock questions over 200 saves and six cheat settings.
- **Deliberate errors:** one unit in a wheel's place, the visual limit, the car's height, the steering, one wheel's spin, the
  Desert's lean left out, and one sine table entry on the game's side: each shows, and only in the parts it should.

**The rest pose.** The closed form is the balance of the game's springs; the game's own steps stop short of it (cars.md 2.4). The
test puts each car down at 81 heights, from 0x400 below the surface to 0x600 above, and once in the closed form's own pose, lets
it freeze, and checks:

1. **The dead zone.** A car without throttle stays where it is while the square of its speed is below 0x19A, that is up to 1295
   raw. The frozen car's speed never exceeds that, and the mean compression is off by no more than the damping of 1295 raw against
   the springs. There is no slack in this check.
2. **The balance.** In the frozen state gravity, springs and damping cancel in every step. That gives two equations, in the test
   at `balance`, which solve for the compressions without the dead zone's error. Height and pitch are the game's own matrix,
   moved by what the axles still have to move. All four are compared with `RestPose`:

   | Field | Bound, raw | Why |
   |---|---|---|
   | `front`, `rear` | 0.5 | the closed form is rounded to a whole unit |
   | `origin_height`, `pitch` | 2 | that, and the game's own matrix, whose products are truncated in every step (up to 1.8 seen) |

3. **That the test notices.** One unit more or less in `front` or `rear`, and two in `origin_height` or `pitch`, each fail in that field
   and no other. Without the vertical damping term, or without the pitch damping term, the solved compressions miss the
   closed form by more than 10 raw.

| Raw units, front / rear | Stadium | Desert | Rally |
|---|---|---|---|
| Closed form | 123 / 179 | 344 / 424 | 343 / 366 |
| The game's 16 steps from the start matrix | 99 / 178 | 372 / 464 | 345 / 359 |
| Mean compression: worst of 82 drops / hidden by the dead zone | 18 / 18.2 | 51.5 / 51.8 | 35 / 39.8 |

The second and third rows are pinned, and so is the step after which the car is still: 13 in all three.

**The ground is tarmac.** It is the plane `trackSceneLoad` makes, but the game gives that plane grass, or sand in the Desert, whose
entries in `surfaceParams` have a drag of their own. Tarmac is right for a waiting car because it does not stand on that
plane: the game's drop hits the start piece on all 123 tracks, on tarmac on 107 and on dirt or wood on 16 in Rally
(`start_and_drop_agree_on_every_rom_track` pins it). None of the three has an entry, so all give the car's own numbers. The
closed form assumes no drag either. In a trial run on grass and on sand the 16 steps ended within 3 raw of the table.

**Where the two differ on purpose:** a car without one of its numbers is 0 to the game and an error to tmds-core
(`a_missing_number_is_zero_to_the_game_and_an_error_to_core`).

**One oddity outside any race:** at a speed of exactly `i32::MIN` the game does not turn the rear wheels, because `updateWheels`
compares with the negated speed, which wraps. `spin_step` models `CarWheel::spin`, not that choice.

The tests pass alone, in parallel, optimized, and under MSVC's AddressSanitizer; without `TMDS_ROM`, or in a build without the
decompilation, they fail.

### Not run, and why

- **Not compared field by field:** `WheelPart::frame` (for a rear wheel it is the hub's matrix, which is compared; for a front
  wheel only through the products) and `WheelPart::centre` of a leaning Desert car (compared with the lift added, in the hub's place).
- **The wheels' contact, surface and `wheelStep`** that `updateWheels` hands over: tmds-core has none.
- **`Figures`** (top speed in km/h, acceleration, `time_to`, `HUD_SPEED_FACTOR`): their inputs are compared, the formulas are not.
  A driven run would need throttle and steering through `CarPhysics::update`.
- **`steerAndMove`, `applyDriveForce`, corner collisions, air control:** `update` runs them, but only for a car that settles on flat
  ground with no input. tmds-core has no counterpart.
- **Skin select and shop** (`screen_setup`, `Turntable`, `screen_lights`; `look_parts` and `load_order` of `SkinSelect` and `Shop`):
  `VehicleSelectScreen` and `ShopSkinListScreen` are not built.
- **Lamps** (`playerCarSetBrakeLights`, `playerCarSetReverseLights`), **hiding cars that overlap** (cars.md 2.9), the layer's own
  sort (the test sorts by `drawOrder`, stable, as cars.md 2.7 describes it), `keepModel`.
- **The save's bits before the shop's table** (CRC, block markers): [M8](#m8-custom-tracks-saves). Here `ShopLocks::load` gets its 289 bits directly.
- **`CarRecording::writeFrame`** and the validity of ghost records: in [M6](#m6-ghosts).
- `std::map`, `std::vector` and `snprintf` are the host's. GCC and Clang builds were not tried.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m5-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test cars_core_vs_game -- --include-ignored --nocapture
```

## M6: ghosts

L2 for M6: tmds-core `ghosts` against the game's own recordings, triggers, lap rules and HUD, host-built, over the 270 medal
ghosts and generated drives. Module `tmds_oracle::ghosts` (`GhostGame`); test `tests/ghosts_core_vs_game.rs`. Spec:
[formats/ghosts.md](formats/ghosts.md).

Both sides get the files' bytes through tmds-core's `Rom` and `Vfs` and read them on their own. The tracks the game races on
(pieces, triggers, start matrix) come from the track oracle, so from the game's own loader; `run_track` gets tmds-core's. Three
things the game gets come from tmds-core, and none is compared with itself:

- **How many records the game may read** ("Records withheld" below). Their number is pinned per file, so tmds-core cannot shorten
  the comparison unnoticed.
- **The state a generated car is made from** is tmds-core's writer's. The car itself goes to both writers as plain numbers.
- **The points and driven times of the splits between medals** are tmds-core's (`compare_splits`). The time to compare with is the game's own,
  from its table, and so are the sign and the digits.

### What is compared, and whose code runs

Lines are those of the decompilation at `8a30d68`; the function names are the anchor.

| tmds-core | The game's code |
|---|---|
| `Ghost::decode`: header, table, where the frame data starts; `GhostError::Version` | `CarRecording::loadFile` (`car_recording.cpp:421`) |
| `Ghost::checkpoint_time` | `getCheckpointTime` (`:450`) |
| `RawRecord`, `GhostState`, `GhostRecord` | `readFrame` (`:299`), through `GhostPlayer::reset`, `start`, `update` (`ov002_ghost_player.cpp:116-211`) |
| `RecordWriter` | `begin`, `rewind`, `writeFrame` (`car_recording.cpp:67-285`) |
| `Ghost::speed_raw`, `speed_between` | `Player::update` (`ov002_player.cpp:156`) |
| `Ghost::speed_kmh` | `Speedometer::update` (`speedometer.cpp:95`): the three cells |
| `split_difference`, `SplitDifference::digits`, `compare_splits`; `HudTime` | `raceHudShowSplitGhost` (`ov002_race_hud.cpp:369`), `SplitTimeDisplay` (`split_time_display.cpp:222-274`): the nine cells of the time and of the difference |
| `run_track`: which record passes which point | `triggerListUpdate`, `triggerListResetPoint` (`ov002_trigger_list.cpp:384-448`), `TriggerPlane` (`trigger_plane.cpp`), `mtxInvert43`, `CheckpointTrigger`, `FinishLineTrigger` (`ov002_race_track.cpp:161-290`), `RaceState::onCheckpoint`, `onFinishLine` (`race_state.cpp:315-412`) |
| `Crossing::time_raw` (laps, lap ends) | `raceHudOnCheckpoint`, `raceHudOnFinish` against the ghost's own table |
| `TICK` | `Timer::advanceFrames` (`startup_globals.cpp:79`): the race clock at every record |

The HUD draws splits with a class of its own, `SplitTimeDisplay`, not with the `HudTimer` that M4 compares.

**The race.** `triggerListUpdate` tests only the player the race follows, and a medal ghost never is that one. The glue puts the
ghost's player in its place, with the matrix and velocity `Player::update` gave it. Each step has `updateRace`'s order
(`update_race.cpp:161-173`): recording, triggers, HUD, clock. The race also records its checkpoint times, as the local player does
(`localPlayerPassCheckpoint`, `setCheckpointTime`); the test compares that table with `run_track`'s records.

**The live race.** A ghost never returns to a checkpoint, so for returns the local player drives: `LocalPlayer::reset` and `placeAtStart`
(`ov002_local_player.cpp:132-173`), `RecordingManager::stepRecording`, `Player::update`, `triggerListUpdate`, in `updateRace`'s order
(`update_race.cpp:120-173`). The test says where each step of the physics leaves the car. For the step in which it settles after a return, a
third of them take what the game's own physics gives on flat ground; the others go in any direction, as on a slope. `run_track` then gets
the recording the game's writer made of the race.

### Build (`build.rs`, `build_m6`)

The recordings are the car oracle's: one copy of `CarRecording`, in `cpp/cars_ghost.cpp`, which can now also run without a car
model and write. One more static library, `tmds_oracle_m6`, holds the race around it (`cpp/ghosts_race.cpp`) and two functions of
the maths (`cpp/ghosts_math.cpp`). `m6_extracts` lists what is cut out, `M6_WHOLE_FILES` what is included whole. No host
transformation is needed.

| Game code | Problem | Handling |
|---|---|---|
| `TriggerView` in `race_state.cpp`; the views of a player in `ov002_trigger_list.cpp` and of its car in `car_recording.cpp` | read by the DS's byte offsets | a reference to the same byte; storage of its own with `static_assert`s on the offsets |
| `RecordingManager::startRecordingIn` | its buffer is an `int` | not cut: the glue makes its three calls |
| `mtxInvert43` | its own file and its callers' header declare the matrix differently | a unit of its own |

Stand-ins (ours): `shim/ghosts/*.h`; the race's and the HUD's structs with the fields used; sprites that keep their cell; a piece
catalogue of zeros (only the respawn point is made from it, which is not compared); sound. The glue makes the triggers from the
track oracle's matrices, in its order.

### Records withheld

`readFrame` checks only where a record starts. The gate therefore counts the records that end within both the declared size and the
file, and the glue checks each again before it runs. In three files the recording itself ends earlier (ghosts.md 3.3, 3.4). There
the game gets nothing after the last record of the recording:

| File | Records read | Withheld: whole records | Bytes |
|---|---|---|---|
| `sta/practice/0` gold | 1155 | 20 | 206 |
| `sta/practice/4` gold | 1688 | 17 | 307 |
| `ral/extreme/0` silver | 1736 | 2877 | 49 230 |

Bytes are counted up to the declared size or the file's end. In the other 267 files nothing is withheld. The car oracle (M5) still
plays the 2914 whole ones, to compare how the car is assembled.

### What the ghost oracle established (2026-12-22)

**No mismatch on any medal ghost.** One difference outside them, below. The counts are pinned in the test.

- **Files:** 270 headers, tables and data; 25 434 lookups, up to `u32::MAX` for checkpoint and lap. 3000 made-up headers, 1000 of them
  without a table, with 491 370 lookups; five other versions, of which the game reads nothing.
- **Reading:** 815 020 records, 13 755 902 bytes: every raw field against what the record changes in the game's state; the carried state,
  the shown matrix, the read position, the speed and the speedometer.
- **The validity rule:** given what its reader has after each record, the game's writer writes the same 13 755 902 bytes again. So
  the medal ghosts follow the rules `Ghost::decode` checks.
- **Writing:** 300 000 records of generated cars, a tenth without detail: sums of squares 234, 238 and 241, differences around 0x7FFF and
  over the whole range, a y that stays or moves by 1, a lean beyond ±127 (52 505), compressions above the cap (98 409) and below 0, whose
  sign bits spill (87 713), steering that does not fit its byte (38 261). Both sides read all of them back.
- **The threshold:** all 35 937 differences of up to 16 raw per axis, on both rows and the position. The largest sum left out is 238, the
  smallest written 241.
- **Drives a car could make:** 150, with 83 696 records and 3036 jumps, through `Ghost::decode`; 1783 speeds are above 999 km/h, where the
  speedometer's first digit stays at 9.
- **Splits:** 810 pairs of medals, 6138 points, 2043 of them behind; 32 000 made-up times.
- **Races:** all 270: 1633 checkpoints, 134 lap ends, and 198, 9 and 62 finishes with one, two and three laps, each at the same record on
  both sides, 1854 of them at the ghost's own time to the tick. 600 made-up races on turned and scaled triggers, many passed near
  their edge or missed: 1730 checkpoints, 137 lap ends, 141, 36 and 42 finishes, 117 of them on tracks with two finish lines.
- **Record 0:** half the made-up races start next to their start matrix, half on it; nine cases by hand with a checkpoint right beside or in
  front of the car (`record_0_agrees_in_front_of_a_trigger`).
- **Returns:** 600 live races with 8709 returns. `run_track` finds the same 1821 points in the recordings, each at the record after the
  update that passed it: 138 of them in the update of a return, 109 while the car stands after one or at the start. 21 more races are not
  compared: they pass something in the last update before a return, which the recording does not hold (ghosts.md 5.2), and for 19 of them
  `run_track` does find other points.
- **Deliberate errors:** a wrong bit in each of the six fields shows at its record and only in its fields; so does one stored unit
  in the writer. Of the 90 gold ghosts, 69 no longer agree with their triggers a quarter of a unit away, and 64 of the
  65 it can be tried on with another environment's look-ahead. Of the 579 live races compared, 327 change when a return does not reset
  the player, and 144 when the triggers are also tested at the respawn point, before the car's step.

**Where the two differ** (`the_smallest_difference_is_zero_to_the_game`): at a split difference of exactly `i32::MIN` the game negates in 32 bits
and shows 0; tmds-core saturates and shows the HUD's maximum. It takes a ghost whose time is 2^31 raw or more, so a crafted file; a clock
that runs long does not get there.

**Differences by design:** at record 0 the speedometer measures from the start matrix and is not 0 for any of the 270; tmds-core gives 0
(ghosts.md 8), and the test compares the game's value with `speed_between`. The game's writer stops without notice when 0x30 bytes or
fewer are left; `RecordWriter` has no buffer (249 buffer sizes, 22 948 records not written). `run_track` ends at the finish; the game still
counts a checkpoint that the same update passes after it (once in the live races).

The tests pass alone, in parallel, optimized, and under MSVC's AddressSanitizer. In a build without the decompilation all fail;
without `TMDS_ROM`, the nine that read it.

### Not run, and why

- **No counterpart in the game:** `Ghost::end`, `StopReason` and the row test (the game has no validity check), `leftover_bytes`,
  interpolation, `advance_ticks`, `roll_wheels`, distances, `lap_times`, the order of `splits`, `clock_ahead_ticks`, `reaches_finish_time`.
- **What the viewer reads, checked in tmds-core's own tests only:** `finish_record`, `race_time_raw`, `record_at`, `shown_record`, `last_tick`,
  `is_past_end`, `has_detail`, and `pose_at` without interpolation (the poses it picks from are compared, the choice is not).
- **`Ghost::pose` as drawn:** M5 (`parts_agree_on_every_medal_ghost_record`). **The skins** (`raceSetupSetRace`): random in the game.
- **`GhostPlayer::load`:** the glue does its steps, as in M5. The path it makes is compared through M4's ghost files only.
- **`RaceState::restart`, `raceTrackMakeCheckpoints`, `raceTrackMakeFinishLine`:** run in the track oracle, whose results are used here. The
  glue sets the counters they leave.
- **The countdown's other 180 updates:** the live race runs the first, which settles the car. The others test the same point again and again,
  as the first recorded update does.
- **`trackSceneSetStartPoint` for a respawn point** (the track oracle runs it for the start), the car's physics on the track itself, and the rest
  of `LocalPlayer::update`: the glue has its two lines that move the player.
- **The respawn point** `onCheckpoint` stores, **`raceHudUpdateBest`**, the blinking clock, the lap counter, hiding the split after 120
  frames.
- **`CameraTrigger`, box triggers** (platform and puzzle tracks), the debug drawing.
- `std::vector`, `std::string` and `snprintf` are the host's. GCC and Clang builds were not tried.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m6-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test ghosts_core_vs_game -- --include-ignored --nocapture
```

## M7: texts, pictures, sounds

L2 for M7: tmds-core `graphics2d` and `sound` against the game's own text layout, screen and cell placement and sound lookup,
host-built, over every file of the ROM and generated ones. Module `tmds_oracle::ui` (`UiGame`, `FontScript`); test
`tests/ui_core_vs_game.rs`. Specs: [formats/graphics-2d.md](formats/graphics-2d.md), [formats/sound.md](formats/sound.md).

Both sides get the files' bytes through tmds-core's `Rom` and `Vfs` and read them on their own. What the game's side gets from
tmds-core besides, none of it compared with itself: the **texts** (compared with the game's text table in M3), the
**catalogue's** choice of files that belong together, and the **place** a cell is drawn at.

### What is compared, and whose code runs

Lines are those of the decompilation at `8a30d68`; the function names are the anchor.

| tmds-core | The game's code |
|---|---|
| `FontSet::from_chunk`, `Font::new`: advance and cell of all 256 characters | `loadFonts` (`ui_factory.cpp:54`) in the game's Lua, `Font::Font` (`font.cpp:11`) |
| `Font::layout`: every glyph's cell, x and y, the size | `layoutText` (`font.cpp:65`) |
| `Font::text_width_raw` | `getTextWidth` (`font.cpp:212`) |
| `Screen::parse`: size, depth, entries | `MapScreen::load` (`map_screen.cpp:62`) |
| `ScreenEntry`: tile, flips and colour row of each field; `compose_screen`: every pixel | `MapCharacters::load`, `MapPalette::load`, then one frame of the map: `initTileMap`, `updateTileMap`, `flushTileMap`, `placeTiles` (`visual2d_tile_map_context.cpp:94-754`), `charAreaAdd` (`char_area.cpp:63`), `paletteSlotsAcquire` (`palette_slots.cpp:52`) |
| `Obj`: x, y, size, depth, flips, colour row; `Cell::tile_range`; the order of the objects | `drawCell` (`visual2d_sprite_context_fast.cpp:949`), `isOffScreen` (`:394`): the OAM entries |
| `compose_cell`: every pixel | `bitmapBgDrawSprite` (`visual2d_tile_map_context_extended.cpp:178`), `getCellChars` |
| `block_icon_cell`, `block_icon_image`; `BlockIcons::icon`: every pixel, in the real colours | `editorUiShowFolder` (`ov002_editor_ui.cpp:1256`), `setNodeSpriteCell` (`ui_factory.cpp:225`), `editorBlockCellNames`, `editorPaletteNames`; `bitmapBgDrawSprite` |
| `SoundArchive`: names and their numbers | `SoundSystem::loadArchive`, `readNames` (`sound_system.cpp:261,332`): which lists, in which order, in small letters. **The names and the counts come out of the file by our code** |
| `EffectRecord`: place, bank, volume, priorities, player | `load`, `loadSeqArc`, `play` (`:401,365,477`), `playSequence` for the music (`:517`); the record by the game's `SeqArcFileSeq` and NitroSystem's `NNSSndSeqParam` |
| `EffectRecord`: where the commands start | The offset is the record's; **that it counts from the address at 0x18 of the file is our reading** |
| `horn_for_skin`, `engine_sounds`, the archives' titles by environment | `audioManagerLoadMenuSounds`, `-EditorSounds`, `-RaceSounds` (`audio_manager.cpp:328-495`), the horn's line of `InGameMode::enter` (`in_game_mode.cpp:253`), `SoundEffectNames` |
| `Instrument`; `Wave::offset` | NitroSDK's `SND_ReadInstData`, `SND_GetWaveDataAddress` (`snd_bank.c:336,677`) |
| `Wave`: format, rate, timer, length, loop | **No code of the game's:** our glue reads the fields, by the SDK's `SNDWaveParam`. `BASE_CLOCK_HZ` is its `SND_TIMER_CLOCK` |
| "Played as recorded": this note leaves the timer alone; velocity, the record's volume and sustain take nothing away; the volume the game sets | `SND_CalcTimer`, `SND_CalcDecibelSquare`, `SND_CalcChannelVolume` (`snd_util.c:402,473`), `applyVolume` (`sound_system.cpp:725`). **That these numbers go into these functions, and no others, is our reading** of the driver (below, "Not run") |

**Written by us, so not the game's word:** what the DS's display makes of the memory (`showBackground` in `cpp/ui_pictures.cpp`,
`oam` in the test), 5-bit colours to 8 bits, and NitroSystem's part (below). For the pixels of a cell the test draws its objects one
by one, **the last first, because the DS shows the first OAM entry in front**, each in the colour row the game's own OAM entry has.

**Flips of cells are compared as bits only,** in the OAM entries: `bitmapBgDrawSprite` ignores them, and so do its pixels. No cell of
the ROM has a flipped object. Flips of screens are compared in the pixels too, as `showBackground` draws them.

**Loop points in words.** The SDK declares `SNDWaveParam` twice: for the DS with loop start and length in words (12 bytes), for its
tools in samples (16 bytes). We compile like a tool, but cut out the DS's. What shows that it is right does not use either struct
(`the_loop_points_count_words`): by the offsets in the wave archives' tables, all 146 waves have exactly the size that the first
version gives them, and none that of the second.

### Build (`build.rs`, `build_m7`)

One more static library, `tmds_oracle_m7`, of three units: `cpp/ui_text.cpp`, `ui_pictures.cpp`, `ui_sound.cpp`. `m7_extracts` lists
what is cut out, `M7_WHOLE_FILES` what is included whole. The SDK's structs without pointers are cut out of its headers too; of
`SNDBankData` and `SNDWaveArc`, which hold pointers, the glue declares the members it reads, and padding. The fixed-point library, the name tables and Lua are the ones built before.
Host transformations: the pointers kept in a `u32` in `updateTileMap`, `drawCell`, `getCellChars` and `setSoundMode`.

`flushTileMap` finds its rectangles at the byte offset 0x68 of the map's context, which is their place with pointers of 4 bytes. The
cut text gets the member's own offset instead.

Stand-ins (ours):

- **NitroSystem** is in the checkout only as binary libraries. Its unpacking of `.NCGR`, `.NCLR` and `.NCER` and its access to the
  sound archive (`NNS_SndArc*`) are written here from the formats. So is the heap, as far as "which files are loaded" goes.
- Video memory, palettes, OAM and the BG registers: plain arrays. The two BG set-ups are those `setDisplayMode` makes
  (`graphics_manager.cpp:1593-1614`): 16 colours with 1023 free tiles, or 256 colours and an extended palette with 768.
- The files, the language, the graphics manager and its tables of resources, the editor's nodes, no locked piece, sprites, the OBJ memory's allocator, the player's car.

### Input gates (refuse; never decide a result)

- `config/ui`: the walk of the game's Lua holds what `loadFonts` reads (`src/ui/gate.rs`).
- Texts of more than 4096 bytes or beyond 32 bits; a font with a glyph for the line feed; a font without a `1`, for a text with
  characters it lacks that would wrap. In the last two `layoutText` loses count of its glyphs and writes outside its list. The game's
  fonts are not like that.
- Screens: all three files are looked at before the game sees them, by their real size: the size in the header is the file's, the
  blocks fill it, the tiles and 256 colours are there; at most 1024 fields, at least the display's 32 x 24; every tile exists. For a scrolled one the
  file has 1024 tiles, since the game then also places a row of fields from behind the last one, out of sight.
- Cells: at most 126 objects; tiles within the file.
- Sounds: every offset within the archive, as many names as sequences, one sample per instrument.

### What the oracle established (2026-12-22)

**No mismatch in any text, screen, cell or sound of the ROM.** One difference outside them, below. The counts are pinned in the test.

- **Fonts:** five, 256 characters each, and 40 000 made-up ones, half of them with small letters shown as capitals.
- **Texts:** all 753 in six languages and five fonts, six widths and all nine alignments (three of them at the narrowest and widest):
  948 780 layouts with 13 814 640 glyphs, 406 626 of them wrapped; 22 590 widths.
- **Made-up texts:** 47 797, with places and widths in fractions of pixels, some of them negative; 27 431 wrapped. The spec's three
  quirks (5.2) are the game's: 35 556 texts have line feeds, 17 453 wrap with characters the font lacks, 9 657 have a word wider than
  the line right after a line feed. **No text of the ROM has a line feed**, so the first and third only occur in texts that the
  program puts together.
- **Screens:** all 115: 88 320 fields, 3183 of them flipped, and every pixel. 200 made-up ones, 152 of them scrolled, with all 16
  colour rows in both depths. With 256 colours the game drops the row (`visual2d_tile_map_context.cpp:523`), as tmds-core does.
- **Pictures of the pieces:** all 402, in 435 views of the editor's bar, scrolled ones and links to other folders included. The
  picture is the cell with the piece's number, in the files tmds-core takes; 314 have one, Rally's 88 pillar parts do not.
- **Cells:** all 2245 with their 2556 objects, whole on the display with each size of OBJ memory, and eight times each anywhere on
  or beside it; 1331 made-up cells with 10 411 objects of all 24 kinds, 7886 flipped.
- **Pixels:** 2236 cells in three colour rows. The other 9 are in `Editor/Coppers` and `Editor/Divider`, whose tile numbers the game
  would misread (2.6); it never shows them. Drawn the way `bitmapBgDrawSprite` does it, the first object first, 10 of the 12 cells
  with overlapping objects look different.
- **Sounds:** the lists of names; all 47 effects from the name to the recording, in two spellings, and 4 pieces of music; 146
  instruments with their waves, 36 loops; the menus, the editor, and 48 races and 48 test drives with every car and skin.
- **Refused:** 105 screens with one of their three files cut short or with a wrong size in it.
- **Volume:** the game sets 126 of 127, which takes 0.1 dB away (sound.md 2.1). Nothing else does.
- **Deliberate errors:** a pixel of width, a cell exchanged, another alignment; a flip, a row, a tile, a pixel, a colour of a screen;
  each bit of an object's attributes, the objects' order; two effects exchanged, a letter of a name, a bit of a timer, a volume. All are noticed.

**Where the two differ** (`the_game_leaves_out_one_entry`): the game marks an empty field of a map with 0xFFFF
(`visual2d_tile_map_context.cpp:142`) and places a field only where the file's entry differs from it (`:507`). A file's entry 0xFFFF
(tile 1023, both flips, row 15) is therefore left out; tmds-core draws it. No file of the ROM has one.

**Tiles a larger OBJ memory cannot address.** With 128 KiB the game drops the last two bits of a tile number, with 64 KiB the last
one. Besides `~` in Font48 (graphics-2d.md 5.3) this would hit 26 objects in 22 cells of `Editor/EditorSprites`, 3 objects of cells
10 and 13 of `HUD/HUD_Small`, and one each of `TimerIcon` and `TimeIcon`. By the code none of them shows: the editor's tools and the
race's digits are on the main screen, which has 16 KiB in those modes (`ov002_editor_ui.cpp:692`, `ov002_race_hud.cpp:573-575`,
`graphics_manager.cpp:1324`), and the other two are never drawn.

**An empty cell** (156 in the ROM) takes an OAM entry and leaves in it what was there (`visual2d_sprite_context_fast.cpp:1081`). In
the game that could show a leftover object of an earlier frame; whether it ever does was not looked into.

The tests pass alone, in parallel, optimized, and under MSVC's AddressSanitizer. In a build without the decompilation all
fail but `the_loop_points_count_words`, which runs no game code; without `TMDS_ROM`, the 16 that read it.

### Not run, and why

- **ADPCM:** the sound hardware decodes it; the game has no code for it. tmds-core's `sound_corpus.rs` pins the samples' hash, which a
  separate decoder confirmed.
- **Running an effect's sequence:** the driver is an ARM7 program without source. That the four commands mean "this instrument, this note" is
  tmds-core's reading; what they lead to is compared. `GetWaveData`, two lines of ARM7 code, is in the glue. The music's sequences do run in the
  driver itself: [The music](#the-music).
- **The envelope:** attack and decay of 127 and "no release before the end" are taken for "no change" by reading; the code that
  applies them is the driver's. Only sustain goes into the loudness compared.
- **Loop start and length in samples** (words x 8 - 8): the test and tmds-core both compute it our way. So are **`rate_hz` and the
  durations**, from a timer, a clock and a length that are compared.
- **Pitch and loudness at other notes:** only the music has them ([The music](#the-music)). One test here shows that the host build
  computes what the spec describes.
- **Sounds while driving** (engine, skids, distance): not in tmds-core, which only labels them. **Which effects no code asks for:** by
  reading (sound.md 2.1).
- **Too much hardware for what it would show:** `setLoadingSprites` (waits for the display, reads and writes palette memory; tmds-core
  does not tint), `Visual2dTileMapContextAffine`, the banner icon.
- **Not in tmds-core, or never used by the game:** animations (`drawAnimation`), rotated, scaled or flipped sprites, mirrored and
  wrapping maps, the `ESCR` block of screens above 1024 fields, which tmds-core refuses.
- **The palette rules and titles of the catalogue**, its `Usage` and `Certainty`, and which two screens make a menu (`menus`) are names
  in code: by reading (graphics-2d.md 3). The pieces' pictures are the exception.
- **The real colours of the other cells:** `every_cell_has_the_same_pixels` gives every index its own colour. The way from an index to a
  colour is compared for the screens and the pieces' pictures.
- **`compose_text`:** its two parts are compared, the layout and the cells at places with fractions of pixels. That earlier letters
  lie in front rests on the order in which the menus add their sprites, which is not run.
- **`compose_sheet`, `Palette::grey`, `encode_latin1`, `peaks`** and the like are the viewer's own.
- `std::vector`, `std::string` and `snprintf` are the host's. GCC and Clang builds were not tried.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m7-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test ui_core_vs_game -- --include-ignored
```

## M8: custom tracks, saves

L2 for M8: tmds-core `custom`, `save`, and `place` on custom tracks, against the game's own packer, unpacker, race loader, track
check, save writer and save loader, host-built. Modules `tmds_oracle::tracks` (packed tracks, on the M4 library) and
`tmds_oracle::saves` (`SaveGame`); tests `tests/custom_core_vs_game.rs`, `tests/saves_core_vs_game.rs`. Specs:
[formats/custom-tracks.md](formats/custom-tracks.md), [formats/save.md](formats/save.md).

**The game writes the data.** tmds-core's own tests read what an encoder of ours wrote. Here `trackLoaderPack` packs the tracks and
the save tables' own code writes the chips; none of that encoder is used. What the tests put into packed bytes themselves is said
below.

**Privacy.** Names are invented, profiles random, and no save file was looked for or read. No assertion prints a name or a byte:
comparisons say which field, slot or table differs. `GameTrackInfo` and `GameSavedTrack` leave names and bytes out of `Debug`.

### What is compared, and whose code runs

Lines are those of the decompilation at `8a30d68`; the function names are the anchor.

| tmds-core | The game's code |
|---|---|
| `TrackHeader::decode`: every field, the cut names, the mark for leftover bytes | `trackLoaderUnpackInfo` (`ov002_track_loader.cpp:283`), `SavedTracks::parseInfo` (`saved_tracks.cpp:228`) |
| `PackedTrack::decode`: pieces, order, size | `trackLoaderPack` (`ov002_track_loader.cpp:196`) wrote them, `trackLoaderUnpack` (`:256`) reads them |
| `CustomTrack::load`: placement, triggers, start, laps | `raceTrackLoad` with difficulty 6 (`ov002_race_track.cpp:460`), then as in [M4](#m4-tracks) |
| `missing` | `TrackCheckScreen::enter` (`track_check_screen.cpp:68`) after the steps of `TrackEditor::checkTrack` |
| `TrackHeader::has_author_run`, `custom_medal_times` | `TrackInfo::isValidated`, `setAuthorTime` (`track_info.cpp:79,97`) |
| `TrackHeader::medals`: which goals there are | `getRaceMedal`, `getPlatformMedal` (`race_result_screens.cpp:577,620`) at each goal and one step to either side |
| `SaveFile::tables`: place, check value, wrong markers | each table's `load` (`profile.cpp`, `shop_locks.cpp`, `profile_progress.cpp`, `saved_track_slots.cpp`) through `SaveReader`, called one by one by our glue; `SaveTables::load` confirms the places, and of the check values only whether all ten are right |
| `Slot`: free, both copies' checks, copies that differ, the track | `SavedTracks::readCopy`, `readTrack`, `getInfo` (`saved_tracks.cpp:98-154`) |
| `is_damaged`, `NotASave`, `Empty`, `Damaged` | `SaveTables::load` (`save_tables_load.cpp:169`) with `loadHeaders` (`saved_tracks.cpp:43`): what it resets, repairs and drops |

**Written by us, so not the game's word:** the chip, whose power can fail after any byte (`Chip` in `cpp/saves_harness.cpp`); the
order of the save screen's calls (`SaveScreen::update`: `writeTrack`, then `save`); the loop that runs each table on its own and its
verdict on each (`checkTables`, `Buffered::good`: the comparison `SaveTables::load` makes, whose result per table it does not tell); the
count of wrong markers in a track, for which the glue reads each copy a second time, with the game's `SaveReader` but at addresses of its
own (`tmds_saves_probe`), since `readCopy` keeps its count to itself; that a name shows a visible sign for a control character. The rule that both sides are held to in `the_check_value` is save.md §2.2, written
out in the test.

**In packed bytes the tests set themselves:** random headers for the two header readers; goals and the platform flag for the medals;
cells 20 to 63, which the packer is not given; damage.

### Build (`build.rs`, `build_m8`, `build_m4`)

`tmds_oracle_m8` has one unit, `cpp/saves_harness.cpp`. `save_tables_load.cpp`, `save_tables_save_check.cpp`,
`saved_track_slots.cpp`, `profile.cpp` and `shop_locks.cpp` are included whole, the rest is cut out (`m8_extracts`). No type is
retyped: `save_tables.h` is the game's. Packer, unpacker, check and medals are new cuts in `m4_extracts`; the M4 glue now has the
game's `SavedTracks` class and holds one packed track in it.

| Game code | Problem | Handling |
|---|---|---|
| `saved_tracks.cpp:15-22` | declares the slot functions with other types than they are defined with: `u32` for `u8`, the base class for the class | the functions are cut out without the declarations; overloads of ours cast the pointer and keep the `u8` |
| `ProfileProgress::getMedals` | a `case` jumps over an initialisation, which C++ forbids | cut out without it |
| `trackLoaderUnpack` | the piece list is a `std::vector<u32>` of pointers | `uintptr_t` |
| `SavedTracks`' two buffers | start as what the heap held | zeroed, so that no run depends on it |

**Names need room.** `Application::start` reserves places in the name tables. Without that a table grows while a track is loaded, and
copies all names within the pool of 0x4000 bytes they share. With many different blocks the pool was then full, and the game read
through an unset offset: an access violation, found with 100 random blocks. It was the glue's omission, not the game's fault: the glue
now runs those ten lines of the game's (`m4_reserve_names.inc`).

### Input gates (refuse; never decide a result)

- **Packed tracks** (`tracks::gate::packed`), by their real size: exactly the bytes their piece count needs; environment and time of
  day 0 to 2; the environment is the run's; every id in the catalog the game loaded; for a load, cells 0 to 19 and at most 126 pieces
  in the editor's grid. Only the two header readers get arbitrary bytes, at least 52.
- **Chips:** 64 KiB exactly. A good list with a track above 0x21C bytes would overrun the game's buffer. `storeTrack` gets 1 to 0x21C
  bytes, in a buffer of 0x21C, since `parseInfo` reads 52 whatever the size says.

### What the oracle established (2026-12-22)

**No mismatch between tmds-core and the game.** The counts are pinned in the tests.

- **Headers:** 40 000 random ones, every bit alone, in both of the game's readers; 402 more, each with one bit of one field, written by
  the packer. The "second" is the hour again, as the spec says.
- **The 123 tables,** 6478 pieces, packed twice: through the editor's grid (in 6 Rally tables the pieces 57 move to the front), and in
  the loader's order. The first are placed as `CustomTrack::load` places them, the second also exactly as tmds-core's **built-in**
  tracks. So both of the game's routes agree, too.
- **Made-up tracks:** 900, with every number of pieces and all 402 ids. 453 placed alike (12 889 pieces), 139 without a start. 308
  have a piece that covers a cell outside the grid: tmds-core refuses them. **The game refuses nothing,** it would write next to its grid;
  there our guard `checkedCell` (`cpp/tracks_harness.cpp`) stops it, for the same 308. 3054 pieces in cells 20 to 63 are unpacked alike.
- **The check:** 972 mixes of start, multilap, finish and checkpoint blocks, and the 123 tables. The game names one thing that is
  missing, `missing` names all: the game's is always among them, and nothing is missing for one side only.
- **Goals:** 65 706 graded runs, on platform tracks with 255 and 256 retries each time; author's runs over all 256 numbers of retries.
- **Chips the game wrote:** 9 with 0 to 60 tracks, all tables and sizes among them, and 900 states of three saves in which tracks are
  saved, overwritten and deleted. **Every byte the game wrote is one that tmds-core counts to a table or a track, and the other way
  round.**
- **Interrupted savings:** 6296 chips, the power failing after every byte of six savings (a new track, a larger, a smaller and one of
  the same size over an old one, a deletion, all tables).
- **Interrupted repairs:** 1084 chips, the power failing after every byte of the repair at the game's start (in the right place, in a free
  slot's, over another track, over another track's only good copy). It never does more harm than the whole repair, but as much from the
  first byte on.
- **Damage:** 1215 chips with one wrong bit, 400 with much more, one without any marker, 306 without a save.
- **Deliberate errors:** one bit in 415 places of a chip: all noticed but two in a marker of a second copy that nobody reads; each bit
  of a header and of nine pieces.

**Known differences,** both intended:

- `sizes_no_track_has`: the game reads a track of any size; tmds-core only of 52 to 496 bytes, and only when the size fits the pieces.
  Of the sizes 1 to 500 the game keeps all, tmds-core shows 128. The game writes no others.
- **0 laps on a multilap track:** the check sets 2 and lets it pass; `missing` says `Laps`, because a race with 0 never ends.

**What the oracle found that the specs did not have** (they do now):

- **A saving interrupted while a table is written resets the whole save** (save.md §3.3). That is so for 77
  to 79 bytes of every saving, those of the list of tracks, and for all others when they are written too: their check value is then
  wrong, and one wrong table resets all ten (§5.3).
- **A misplaced repair can lose another track** (save.md §3.3): when it goes over the first copy of a track whose second copy is bad.
  That track was readable before the game's start and is gone after it. 29 cases among the 400 chips.
- **"No goal" counts for the game on platform tracks:** a stored 255 is met by up to 255 retries, since the test is "less or
  equal", and not by 256: the race counts them in an `s32` without a limit (`RaceTrack::respawnCount`). So a track without goals gives gold
  to everyone who needs no more than 255. (For times 0 is never met.)
- **Checkpoints in a finish's plane** (custom-tracks.md §2.6): these 13 pairs are all there are, each in all
  rotations, turned either way:

  | Finish or multilap block | Checkpoint two rows above | Two rows below |
  |---|---|---|
  | Stadium 23 | 25 | |
  | Desert 7 | 17, 24, 51, 107 | |
  | Desert 16 | 24 | 24 |
  | Rally 18 | 19 | |
  | Rally 60 | 19, 24 | 19, 33, 44, only with block 60 in row 16 or higher |

  Below row 16 the pillars of block 60 fill the place below it;
  `trackPieceCreatePillars` makes none above row 15. **How they were found:** by comparing the areas (`TriggerPlane` counts up to 0.55 of
  the sides) of 1 861 024 pairs, the finish in every row, the checkpoint in every free place up to two columns and four rows away. The
  planes are then exactly the same, the next ones 7 units apart (the longest step of a medal ghost is 2.34), and the areas share 0.5 to
  5.8 units of height. The game's own race passes both in one update for each of them, driven through the middle of what they share.
  Driving without that comparison, 25 lines through each finish in four rows at one speed, finds the same but for Desert 16 and 24, which
  share only half a unit.
- **What then happens** is as the spec has it for an ordinary start: the finish is judged first, and the car has to cross again. On a
  multilap track nothing is lost: the first crossing is the ignored one, and from then on each counts the lap and passes the checkpoint
  for the next.

**Triggers near a start** (custom-tracks.md §2.6), in the game's race loop, from every start block in all rotations, in rows 0, 5, 14
and 16. The car makes a small movement, or none, and the game looks at a point 2 to 3.5 units ahead of that.

- **Straight movements:** none, forwards, back, up and down, with 1 055 104 free places for checkpoints and finishes up to two columns
  and four rows away. The only hit is Desert's finish 7 two rows below multilap block 16.
- **Two of these in turn:** Rally's checkpoint 19 is passed too, two rows above the starts 31 and 42, and above 60 when that is raised,
  not on the ground. The second movement is always **up**. The first is rest, in all 154 places, and depending on the rotation forwards or
  back: it takes the test point to the other side of the plane, below the checkpoint. So a car that rests and then rises a little is
  enough.
- **One slanted movement,** in 4058 directions spread over the whole sphere, with 2 715 072 free places up to two columns away, in all
  rows. Only triggers whose area is within the look-ahead were put into the race, since no other can be reached. Besides Desert's 16 and
  finish 7 these 12 are passed, exactly those that S-core had calculated from tmds-core's matrices:

  | Start | Passed | Directions of 4058 |
  |---|---|---|
  | Stadium 4, raised | checkpoint 123 one row below, in the column behind it, turned at right angles | 13 |
  | Stadium 4, raised | 126 or 127 two rows below, in the same column and turned so | 54 |
  | Stadium 4, raised | 128 one, two or three rows below, in the same column and turned so | 124 to 143 |
  | Stadium 23, raised | 128 four rows below | 86 to 96 |
  | Desert 4, raised | **finish** 7 two rows below | 383 to 1748 |
  | Desert 16, raised | 24 two rows below | 100 to 112 |
  | Rally 31, 42 | 19 two rows above | 1096 to 1140 |
  | Rally 60, raised | 19 two rows above | 398 to 420 |

  Another 32 ways to place a checkpoint behind Stadium's start 4 are within the look-ahead, but none of these movements passes them. Nor
  did two in turn, any of 27 and then any of 1353, tried once from row 5; that is not part of the tests.

Whether a settling car moves like this in the countdown is not known.
**The line of a multilap start,** the ROM's 25: at rest the line is crossed in the countdown on all of them, which uses up the
crossing the race ignores. Driving off crosses it again for rotations 0 and 1 (14 tracks), not for 2 and 3 (11). Both numbers are the
spec's.

The tests pass alone, in parallel, optimized, and under MSVC's AddressSanitizer. In a build without the decompilation all fail; without
`TMDS_ROM`, the 18 that read it.

### Not run, and why

- **How a waiting car really moves:** the M8 tests put it where they want. Its physics is in [M5](#m5-cars).
- **Checkpoints at right angles to a finish,** and Stadium's checkpoint 129, which lies flat: left out; there it takes a coincidence.
- **`TrackEditor::saveTrack`:** its parts run, but not the copy of twelve bytes from an eleven-byte profile name (custom-tracks.md §4)
  nor the date. A twelfth byte is packed, cut and marked alike.
- **A track's way in from outside** (Send Track, network race): the packed bytes are the same; the messages are not run.
- **The real chip** (`game_card_backup.cpp`): it writes pages, and what a page holds when the power fails inside it is not known.
- **A chip that fails:** ours never refuses a read or a write. So the game's results 1 (`ErrorSaveFailed`) and 2 (`ErrorLoadFailed`,
  after which it has reset all tables in memory) never come up. tmds-core has no counterpart: it reads a file.
- **Containers** (DeSmuME's footer, longer and shorter files), **`CutOff`**, the sentences for the visitor: no code of the game's.
- **The contents of the profiles' tables:** tmds-core does not read them. Only their places and check values are compared.
- **`SaveTables::erase`, `copyProfile`, the save screen's messages, cheats** (which turn saving off).
- `std::vector` and `strcpy` are the host's. GCC and Clang builds were not tried.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/m8-oracle"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test -p tmds-oracle --test custom_core_vs_game --test saves_core_vs_game -- --include-ignored
```

## M21: tracks into a copy of a save

L2 for `NewTrack::pack` and `SaveCopy` ([studio/into-the-game.md](studio/into-the-game.md)), on the libraries of M4 and M8; nothing new is built for it. Tests:
`tests/into_the_game.rs`.

| tmds-core | The game's code |
|---|---|
| `NewTrack::pack`: all bytes | `trackLoaderPack`, for the 123 tables through `editorGridAddPieces` |
| `SaveCopy::add`, `replace`, `remove`: **the whole chip**, 65 536 bytes, and the place | `storeTrack`, `deleteTrack`, `writeTrack`, `SaveTables::save` |
| what comes out is a good save | `SaveTables::load` resets and repairs nothing, `readTrack` gives every track |

**What it established (2026-12-24): no difference.** 123 tables with 6478 pieces, 9000 made-up tracks with all 402 ids, 7560 tracks at every place in every size, 1200
changes in any order with 55 400 tracks read back.

**Not the game's word:** the letters of its keyboard and the 10 characters are read from its source, not run. The bit "a track has been saved" is set by the editor, not by
the code that runs here, and we leave it alone.

## M10: driving

**Bit for bit, as far as tested.** `tmds-sim` was compared with the game without any tolerance, in two ways, and no difference was found:
with the game's own code, rebuilt for the PC from a decompilation, on all 90 races, the 33 other built-in tracks, every block of the editor and
550 made-up layouts; with the original game in an emulator: 206 recorded runs, all 90 races, all 15 platform tracks and 7 puzzles as they are given to the finish, one puzzle with the missing blocks placed, and 19 tracks that are not in the game (one built in its editor, 18 made up),
681,387 steps, with loops, half loops, a speed trap, several laps, crashes and respawns. No real Nintendo DS was compared. Where the game would write outside its own memory (a sixth nearby piece), the simulation stops.

L2 for M10: `tmds-sim`, a race update computed exactly, against the game's own `RaceModeRace::update`, host-built, and in it
`updateRace` with everything that can influence the drive. Module `tmds_oracle::sim` (`SimGame`); tests
`tests/sim_vs_game.rs` and, for traces of the real game, `tests/sim_vs_emulator.rs`. Specs: [formats/physics.md](formats/physics.md),
[formats/collision.md](formats/collision.md).

Every number is compared as it is; there is no tolerance. **What the game's side is given, and does not work out itself.** A mistake in one of
these would be the same on both sides:

| Given | From | Compared on its own |
|---|---|---|
| Per piece: id, cell, position, rotation, raised, checkpoint number, matrix, name of its collision mesh; the same for its pillars | tmds-core's placement | M4; for your own tracks M8 |
| Per piece: ground offset, raised offset, direction | tmds-core's catalogue | M4 |
| The grid; the triggers' matrices, pieces and order; the number of checkpoints | tmds-core's placement | M4 |
| Environment, laps | the track's table, tmds-core | M4 |
| The files of the collision meshes, as bytes | tmds-core's file system (M2) | read by the game's own `CollisionMesh::load` here |
| The cars' numbers | the M5 reference: the game's own reader of `config/vehicles` | M5 |
| The height of the car's model | `tmds_sim::model_height` | **no** |
| Which rules apply (race, platform, puzzle, ...) | the kind of track | no: chosen by the test |

The kind of the ground (grass, or sand in the Desert) was given too, by `tmds-sim` itself. Now the glue takes it from the environment as the
game does (`ov002_track_scene.cpp:269-277`).

### What is compared, and whose code runs

| tmds-sim | The game's code |
|---|---|
| `math` | `FX_*`, `VEC_*`, `MTX_*` as host-built for M2 to M6, `FxVec3` (`src/collision/fx_vec3.h`) |
| `cast_rays` | `queueSegment`, `castQueuedSegments`, `collisionMeshQueryBox`, `TrimeshPrimitive::intersectQueuedSegments`, `PlaneShape` |
| `NearPieces` | `raceTrackUpdate`, `raceTrackSetCurrentPiece`, `raceTrackIsPieceNear`, `trackPieceSetCollision`, `addShape`, `removeShape`, `CollisionMesh::transformFromOriginal` |
| `step_car` | `CarPhysics::update` and its stages, `CarWheel`, `Gearbox`, `VehicleConfig::getSurfaceParams` |
| `Buttons::from_pad` | `PadTouchInput::update` |
| `World::start`, `step` | `RaceModeRace::enter`, `update`, `updateRace`, `RaceState`, `LocalPlayer`, `triggerListUpdate`, `CheckpointTrigger`, `FinishLineTrigger`, `HudTimer` |
| `Trace::record` with `RecordWriter` | `RecordingManager::stepRecording`, `CarRecording::writeFrame` |

After each update the test compares: 80 words of the car; the five near slots, `current`, and the shape list in order with the place
of each shape's mesh; the shown matrix and 17 values of the race; side, inside and armed of every trigger; the cleaned buttons;
the steering and lean a ghost records. At the end of a race, every byte of the recording.

**Left out of the comparison:** the sides, step and start velocity of an air turn while none is active (the game keeps old values and
does not read them); `lastCheckpointPiece` before the first checkpoint (not set, not read). At the end of a race the game sets
`fadingOut` and leaves; `RaceState::over` stands for it.

### Build (`build.rs`, `build_sim`)

`tmds_oracle_sim` has one unit, `cpp/sim_race.cpp`, in a namespace of its own, because M5 and M6 build some of the same classes with
other stand-ins. `sim_extracts` lists what is cut out, `SIM_WHOLE_FILES` what is included whole. Names with C linkage would still
meet: `shim/sim/sim_rename.h` renames them.

| Game code | Problem on the host | Handling |
|---|---|---|
| `race_state.cpp` finds a checkpoint's `armed` by the DS's byte offset | another layout | the same byte by reference (`TriggerView`) |
| One car seen through three views | the DS's offsets | the same bytes, `static_assert`s |
| The game writes a sixth near piece outside its object | would destroy the host's memory | the slot is checked; the run ends (`GameEnd::SixthPiece`) |
| `getPlayerCarMatrix` is declared with another type in each file | does not compile in one unit | one function for each type |

Stand-ins (ours): `shim/sim/*.h`, the HUD's panels, cameras, sound, rumble, particles, screen fades, save tables, network. None gives
back anything the update uses. The clock and the countdown are the game's own.

**Gates** (refuse; never decide a result): the M3 gate on every mesh file; indices of pieces, pillars, triggers and grid cells; the
gears and the piece of the last checkpoint in a state set by hand, which the game looks up without a check.

### What the comparison established (2026-12-22)

**No difference.** No line of the simulation had to change after the first comparison. What failed at first were the tests' own
expectations: that some mesh has surface 4, that a random flight meets a sixth piece, and that nothing of the ghost menu is left at
the start. In the order they were made:

| Test | What | How much |
|---|---|---|
| `arithmetic_agrees` | products, quotients, wide inverse, dot, cross, length, unit, matrix times vector, turn about an axis, inverse; numbers of 1 to 32 bits | 400 000 sets, 36 570 divisions by zero |
| `rays_agree` | bundles of 1 to 10 rays, all hits in order, on all 123 tables and the 8 tracks with the other balloon | 117 900 bundles; 232 899 hits, 25 930 on a mesh another piece holds, 1117 on the two flat meshes, 74 986 behind the start |
| `near_pieces_agree`, `sixth_near_pieces_agree` | random flights; every place with a sixth piece | 314 400 updates, up to 5 slots; 4440 places on 97 tables |
| `single_steps_agree_stage_by_stage` | cars in made-up states, after each of the 11 stages; the game's stages one by one against its own `update` | 314 400 steps |
| `starts_agree` | the game's way from loading to the race, after 0, 1 and 200 updates in the ghost menu | 131 tables each |
| `whole_races_agree`, `the_other_tables_agree` | drives from the start, along a medal ghost's line or wild, with respawns and restarts | 605 085 and about 99 000 updates; 6.3 MB of ghosts |
| `made_up_moments_agree` | short drives from made-up moments of a race | 3920 moments, 505 020 updates, some for 2 to 4 pictures |
| `the_other_rules_agree` | the same for `QuickRace`, `PlatformRace`, `PuzzleTestDrive` and `EditorTestDrive`, on their own tracks and on all races | 2 448 858 updates, 431 finishes, 425 ends |
| `an_old_piece_ahead_after_a_restart_agrees` | every start and checkpoint, with the `current` that matters there | 1342 times |
| `own_tracks_agree` (2026-12-23) | 160 made-up layouts, as a save holds them: tables of the game moved in the grid, with holes, pieces of other tracks and other lap counts; 108 races, 52 platform tracks. Two drives and 12 made-up moments on each | 1 200 494 updates; 687 checkpoints, 69 finishes, 14 laps, 2791 respawns, 3336 restarts |
| `platform_tracks_agree_to_the_finish`, `puzzles_as_given_agree_to_the_finish` (`drives_vs_game.rs`, 2026-12-24) | whole drives to the finish that a search has found (`tmds-sim/examples/find_drive.rs`): all 15 platform tracks, and 7 puzzles without a block placed | 220 514 and 39 528 updates; 14 with respawns |
| `x_at_the_first_ring_begins_again` (the same) | X at a ring that is the only checkpoint so far, on StadiumC2, and then to the finish; and `pla-practice-0-y`: Y after two respawns, and two more that count | 3788 and 9169 updates |
| `every_block_agrees` (`blocks_vs_game.rs`, 2026-12-24) | all 469 collision shapes that the editor offers, turned each way: 1876, each touched at least 10 times by a wheel and once by a corner of the body, or the test fails | 22 560 moments and more, 2 928 939 updates |
| `blocks_that_no_track_has_agree`, `odd_tracks_agree`, `which_blocks_no_track_has` (`blocks_vs_game.rs`, 2026-12-24) | the 71 collision shapes that can be built with and are on none of the 123 tables; 240 layouts of any blocks anywhere, also in each other, without a finish or a checkpoint | 2 213 358 and 1 347 988 updates, from the defined start on |
| `odd_tracks_with_laps_agree` (the same) | 150 more of them that begin with a multilap block: 119 with a finish of its own beside it, 79 without a checkpoint, 28 with 0 laps, some with a second such start | 1 138 716 updates; 1891 laps ended at a start and 1710 at a finish |
| `blocks_in_no_track_are_driven_over_in_one_go` (the same) | the 24 blocks that no table has in any form, on three tracks of ours, each touched | 19 201 updates; the same in the emulator |
| `a_track_with_0_laps_never_ends` (`sim_vs_game.rs`, 2026-12-24) | the 26 tables with laps, set to 0 laps | 818 913 updates, 108 laps, no finish |
| `saved_states_go_on_exactly` | the state put into a race just begun: now and then, and after every single update | 290 642 updates with 1975 restores; 24 500 updates with one each |
| `long_random_runs_agree` | 20 000 updates per drive, any driver | 1 129 620 updates in 20 s; longer runs on demand. 2026-12-23: **1 443 801 923 updates** (6700 hours of driving) in 103 423 drives, 46 853 finishes, 105 sixth pieces |

Each of these fails when it reaches less than a fixed number of updates, checkpoints, finishes, respawns and so on, for every track where
that makes sense: a test that drives nowhere proves nothing.

**Branches reached** in the single steps and the drives, by count: corner hits 0 to 4 at once (226 994, 30 125, 42 031, 8118, 7132);
0 to 4 springs; surfaces -1 to 11, each as the counted one at least 16 672 times; boost 55 319, trap 80 660, loop 55 240, half
loop 55 168; change between forward and reverse 19 654; all gears; the roof's floor 30 005; lifted out of the ground 12 443; the
Desert's hop 558; the spin of a corner hit in the air 16 867; the nose's drop 25 316; the speed limit in a loop 4050, of the spin
4426; the world's edge 5332. In the drives: 1500 and more checkpoints, about 200 finishes, 63 laps.

**The trace:** in every single step the changes of velocity and spin it reports add up to the whole change, and its speeds, revolutions,
pull, brakes, surface numbers and corner sums are the game's own. The step gives the same with and without a trace.

Every update of these drives is also compared where the emulator's tool stops (below).

**Deliberate mistakes:** 69, one at a time, in arithmetic, collision, each stage and the race's rules (rounding, order of tests, limits
off by one, a forgotten value). 68 are caught. One cannot be: whether x / 0 is 1 or -1. The quotient only goes on into products that
round both to 0, for every number but the most negative one.

**What the game does that the spec did not say**

- An old `current` does leave pieces out on built-in tables (collision.md 7).
- Behind the ghost menu the car already uses up the first crossing of a line that ends laps on 27 tables, and on `des/hard/0` a second
  piece is on. After the first update of the race nothing of that is left, unless X or Y is pressed in just that update: then the piece
  stays on `des/hard/0` until about update 346. The car is the same all the time (`a_reset_in_the_first_update_after_the_menu`, 12 drives on
  each of 131 tables; found by the long random runs). So on every built-in track the defined start (physics.md 9.4) gives the same drive as
  the game's own way through the menu.
- An own track is led past the ghost menu (`RaceModeRace::enter`), so none of this is there. The host build does the same since 2026-12-24 (`GameRaceTrack::is_own`); before that it led them through the menu, and on 10 of 240
  odd layouts the car then stood a few raw units elsewhere.

### Traces from an emulator

The second witness is the real game in an emulator ([emulator-trace.md](studio/emulator-trace.md)). `tests/sim_vs_emulator.rs`
reads the tool's files as they are (`tmds-emulator-trace`, version 1): exactly those in `tests/emulator_traces.txt`, all of which have to be there, unchanged. A new one is compared once it is in that list.

**Result (2026-12-24): 206 traces, 681 387 steps, no difference**, with all 15 platform tracks to the finish (220 514 steps, 14 of them with retries), 7 puzzles as they are given (39 294), one with ten blocks placed in the game's own editor (930) and 19 own tracks out of made-up saves (one built in the game's editor and driven to its finish, 18 made up by a program, among them the 24 blocks that no track of the game has, one without a finish and one with 0 laps; 44 941; their files are in the folder `own`, with the track itself in the header). In the 25 new ones the game's counts of retries, laps
left and checkpoints are compared, too, in 268 588 steps. The numbers that follow are those of the 162 traces of 2026-12-23. In each step 139 numbers that the simulation works out, 136 of which change somewhere
in the traces; the car's 127 constants; and the 5 numbers of the input. All three cars, all 90 races, each to the finish at least once; about
320 000 different steps. In them: 46 492 steps in the air, 30 172 with air control, 2102 with a crash (781 with several corners), 6596 on a boost, 2599 on
a loop, 3153 on a half loop, 561 under a speed trap, 970 upside down, 2229 at the world's edge, 45 813 with lost grip, 1588 in reverse, 15 that put the car
back, 65 for more than one picture, 9798 of the run-out after a finish. The balloon comes from the trace's header; the 40 older traces do not
have it, and both meshes are tried. In the 1584 steps of the
replay after a finish the game's physics does not run. They are compared too: the game has put the car to the start while the pieces'
collision was off, or, after an X, to the checkpoint where that has put it last, so it lies on the bare ground, and that is, number for number, 16 settling steps without a piece.

**Which traces.** `tests/emulator_traces.txt` lists every trace with its steps and its SHA-1. The test fails when one is missing, changed or cut
short, or when a step is missing. A new trace is added there.

**Where the tool stops.** At the beginning of `LocalPlayer::update`: after the car's step (W4), **before** `applyControls` hands this
update's buttons to the car (W5, `ov002_local_player.cpp:185-215`). So the car at stop n has the pedals of update n - 1, and race and near
pieces are those after W1. In the simulation that is the car after `Stage::UpdateWheels` and the state after
`Stage::StepRecording`: `AtStop` in `tests/common/sim.rs`.

*The mistake in the first version of this test:* it compared the car at the **end** of the update. Until the countdown ended the
two are equal, because the pedals are 0. In the update after the one that sets `started` (`race_state.cpp:464`, from W9) W5
hands over the gas, so the test saw it one step early: "accelerator: sim 4096 game 0" at step 162 to 164, in all 40 traces there were then. Simulation, spec and glue
were right. The reader's own test did not notice, because its made-up traces had the same mistake.

*What would have caught it, and now does:* the host build writes down car and race at just that place, in a player of ours that then
calls the game's `LocalPlayer::update` (`StopPlayer`, `cpp/sim_race.cpp`), and every update of every drive compares it with the same
`AtStop`. With the old mistake put back, five host tests fail with the same message.

**What is compared in each step**

| | Numbers |
|---|---|
| The car's state (`car_row`) | 80 |
| What the step worked out: speeds, rpm, pull, brakes, surface numbers, corner hits with their sums, landed, crashed, at the edge, step counter, time | 49 |
| The car's constants, as they lie in its memory | 127 |
| Started, finish time, clock, clock running, near pieces, current piece | 10 |
| Buttons now and before; the pad's gas, brake and steering | 5 |

`frames` goes into `step_frames`. The track is found by its pieces. The updates before the trace follow from the car's own step counter,
without the 16 settling steps; no buttons are assumed in them. A trace that begins after the countdown is refused.

**Not compared, though in the traces:** 391 of the car's 1020 bytes, 44 of the gearbox's 120, 11 of each wheel's 72. Most never change:
pointers, padding, `loaded` flags, the random generator (unused), the vehicle's name. These do change, and nothing in the car's step reads them:

- for drawing: the turns of the wheels (car 0x23C, 0x240, wheel 0x38), the front wheels' angle (0x2F8);
- for sound: the last crash's place (0x148) and strength (0x32C);
- times nothing uses (0x11C, 0x280, 0x284); the direction when air control began (0x35C);
- a wheel's compression before it is limited (wheel 0x2C); the ends of the hit lists (0x158 to 0x17C).

**The six drives** (`the_six_drives_end_as_in_the_real_game`) need no trace: the button files of `tools/emulator-trace/cases`, with
the respawns, restarts, checkpoints and the finish of the real game, and a SHA-1 over the 80 words of the real car after every step. Wherever a
trace of a case is there, `emulator_traces_agree` checks the pinned numbers and the buttons against it. After a restart the real game
misses a few pictures of the button file; how many is pinned too.

| Case | Steps | Outcome |
|---|---|---|
| `stadium-straight` | 900 | under way |
| `stadium-steer-brake-restart` | 983 | 2 restarts |
| `stadium-loop` | 2400 | 2 checkpoints |
| `stadium-respawn` | 1602 | 1 checkpoint, 1 respawn |
| `desert-landing` | 2600 | 1 checkpoint |
| `rally-finish` | 1997 | 1 checkpoint, finish in step 1897 at 28.797 s, end 99 steps later |

**Not reached by any trace:** the free editor's own test drive.

### Not run, and why

- **Wireless and hot seat:** later rounds. **A test drive from a placed piece** (physics.md 8.4).
- **Your own tracks in the emulator.** With the host build they are compared (`own_tracks_agree`), but the layouts are made of the game's
  tables; of tracks that were built by hand one was driven, in an emulator as well. Puzzle and test drive get the race's placement; the editor's grid can place pieces 57 and 45 otherwise ("The editor's route").
- **After a sixth near piece:** the game's behaviour is undefined, both sides stop.
- **The model's height:** see above. **Surface 4** is on no mesh of the game; only made-up wheels stand on it.
- **`castSegment`, box and sphere shapes, debug drawing:** no part of an update in a race.
- **The console's divider and root units** are the shims of the Lua oracle, as documented; the emulator's traces are the test of them.

### Commands

```powershell
$env:CARGO_TARGET_DIR = "target/sim"
$env:TMDS_DECOMP_DIR = "C:\path\to\trackmania_ds"
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
cargo test --release -p tmds-oracle --test sim_vs_game -- --include-ignored --nocapture
# As long as wanted, and other drives:
$env:TMDS_SIM_SECONDS = 540; $env:TMDS_SIM_SEED = 2
# Only from one drive on, by the seed a run printed: $env:TMDS_SIM_DRIVE = 2000017
cargo test --release -p tmds-oracle --test sim_vs_game -- --ignored --nocapture long_random
# Traces of the real game:
$env:TMDS_EMULATOR_TRACES = "C:\path\to\folder"
cargo test --release -p tmds-oracle --test sim_vs_emulator -- --ignored --nocapture
# Speed:
cargo run --release -p tmds-sim --example speed -- $env:TMDS_ROM
# How often a sixth near piece ends a drive (needs no decompilation):
$env:TMDS_SIM_DRIVES = 3000
cargo test --release -p tmds-oracle --test sim_census -- --ignored --nocapture
```

## M23: blocks of one's own

What [own-blocks.md](studio/own-blocks.md) rests on (2026-12-24).

**The grid of a `.hzc`** (`tests/hzc_core_vs_game.rs`): the game's own `createGrid` with `buildGrid`, `triangleOverlapsUnitCube` and `clipPolygonToPlane`, cut from the decompilation into the track reference, which has its real
`initCollisionGrid` and the divider (`tracks::game_build_grid`). It is asked for a mesh only if no triangle can come to lie in a cell outside: the game has no check there.

- All 771 files: the 328 678 links and 208 008 cells are the same from the game's code, from `Grid::build`, and in the file. Each file is written again byte for byte.
- 4000 made-up meshes, 2847 of them flat along an axis: 1 556 237 links, no difference.

**Own kinds beside the game's blocks** (`tests/own_kinds_vs_game.rs`). In a copy of the catalog's script, in memory, spare blocks of the same footprint get other models, and in Rally the pillars of the block that they are to stand beside. So the game's own `raceTrackLoad` has blocks with numbers and shapes of
their own, as if they had been added; or one with other shapes, as if it had been replaced.

- One replaced number, 63 blocks in the three environments, among them every start, finish and checkpoint: 3494 tracks, 145 631 pieces, 23 140 pillar parts. Places, variants, names of the shapes, whose mesh each pillar has, and the grid are the same. Only the block's own shapes are others there, as in a real copy.
- **Rally's numbers with common pillars,** each of the six and 0x39 replaced, close together: 1013 tracks, 12 365 pillar parts, 2292 times an own kind and another number with one pillar's mesh, the same.
- **On the game's own tracks,** at all 29 pairs of such blocks within two cells (10 tracks), one of the two replaced and then the other: 55 tracks placed the same, and 3480 drives from made-up moments with both of them near, 417 600 updates, no difference. In 343 543 of them a pillar was where another block's is. **983 of the 3480 drives would come out otherwise if
  the replaced block had pillars for itself.**
- One and two added numbers beside the block they stand for, 24 blocks: 4800 tracks, 199 475 pieces, 24 507 pillar parts, the same, names of all meshes included. **Counted by the number of the game's block alone, 3913 of these tracks would come out otherwise,** and 4602 times an own kind without a shape of its
  own would share its mesh with the game's block beside it. No mesh of a block is ever shared by two kinds of one number; those of pillars are, on both sides.
- 300 such tracks driven in the game's race code and in `tmds-sim`, on shapes made from seeds: 2 249 491 updates, 509 036 of them on an own kind, 7248 on two kinds at once, and 24 727 with a pillar that stands where another kind of the same number has it, no difference in any number.
- **Own shapes under starts and checkpoints:** 360 tracks, 32 blocks with such a role. The first place of the car after the game's own drop, 174 times onto an own shape, and 1189 returns onto one, each followed by a drive: 702 000 updates, no difference.
- **The drop through ever smaller cells** (`tracks_core_vs_game.rs`, `drops_through_tiny_cells_agree`): the same place in the game's code and here, from cells of 1 m down to a sixth of 1/4096 m. Above 65 536 cells on the way `VEC_Normalize` gives no direction, and the shape is missed on both sides.
- **Not compared:** Rally's 0x39 and 0x2d, where the game goes by the number (the 0x39 first, and pillars of a 0x2d that stop above one), as added blocks; and the balloons.

**The real game in an emulator** (`own_blocks_agree_with_the_real_game`): the 34 drives over nine changed copies of [real-ds.md](studio/real-ds.md) 2, and six over two more: Rally A4 with 0x2d replaced beside the game's 0x4c, and the other way round, where the car runs into the pillars that both have. And three over a copy made by `tmds blocks into-game` with two blocks at once ([own-blocks.md](studio/own-blocks.md) 7.4). Now the simulation has the unchanged game with the same shapes laid over the track. 61 955 steps, 16 789 805 numbers, no difference. **On the game's own blocks
each of the 43 is another drive,** also those in Desert and Rally; and each of the six with common pillars is another one if the replaced block has pillars for itself.

**A block added to the real game** (`added_blocks_agree_with_the_real_game`, [own-blocks.md](studio/own-blocks.md) 7.7): the hill as 0xc6 beside Stadium's 0x02, on a track where the two touch and on one with the hill only. The simulation has the unchanged game and an own kind: 6 drives, 7314 steps, no difference. And which pieces and pillars share a mesh, read from the running game's
memory: the same on both, and on three tracks of Rally with a raised 0x4C added as 0x7F beside 0x2D, beside the old 0x4C, and beside itself. The list is `tests/added_block_traces.txt`.

**Lifted blocks in the real game** (`lifted_blocks_agree_with_the_real_game`, [studio/block-editor.md](studio/block-editor.md) 2.3): 13 copies with blocks that were changed by the block editor's three rules. In eleven it is the plain straight: five are lifted, three in Stadium, one in Desert, one in Rally; and in each environment one has a hill with the engine off, grass, gravel, sand and a boost on it, and one is level with gravel and sand. Two more have five kinds of blocks changed at once, on a track made for them, with dips, holes, a block of two cells and an end 8 m up; the test makes those out of their `recipe.json`. The test makes the shapes anew out of the game's own by the rule, holds them against
the files in the copies byte for byte, and drives the 31 drives on them: 28 254 steps, 7 656 834 numbers, no difference, among them 146 steps with a crash, 1015 on a boost, 578 with the engine off, and with most wheels on grass, gravel and sand 6506, 432 and 2044. On the game's own straight each is another drive. Traces and shapes are in `lifted` in the folder below; the list is `tests/lifted_block_traces.txt`.

```powershell
cargo test --release -p tmds-oracle --test hzc_core_vs_game --test own_kinds_vs_game -- --include-ignored --nocapture   # TMDS_ROM, TMDS_DECOMP_DIR
$env:TMDS_OWN_BLOCK_TRACES = "C:\path\to\folder"   # with `traces` and `shapes`; the list is tests/own_block_traces.txt
cargo test --release -p tmds-oracle --test sim_vs_emulator -- --ignored --nocapture own_blocks lifted_blocks
```

## M14: the sounds of a race

L2 for M14: [formats/race-sound.md](formats/race-sound.md), implemented in `tmds-session` (`heard`, `listener`). The reference is the real game in an
emulator: `sound_log.py` ([emulator-trace.md](studio/emulator-trace.md)) writes down every call the game makes to its sound library.

**Result (2026-12-23): five drives, 268 sounds, 125 268 numbers, no difference.** For each sound of each drive: the step in which it begins and in which it ends, and after every step its volume, pan and pitch. The
drive itself is driven again by `tmds-sim` from the buttons, the medal ghosts beside it come from the ROM, and the ears are at our copy of the game's camera, so that is compared too, through distance and side.

| Drive | Steps | Sounds | Numbers |
|---|---|---|---|
| DesertC3 | 2091 | 62 | 24 087 |
| DesertD4 | 1926 | 50 | 23 871 |
| RallyB5 | 2596 | 81 | 29 118 |
| StadiumA1 | 1272 | 21 | 13 530 |
| StadiumC2 | 3096 | 54 | 34 662 |

**What the comparison allows**

- Which of the four crash sounds it is comes from the log: the game rolls a die.
- The boost sound begins in the car's physics, where the log still counts the step before.
- The first beep is not in the logs. They learn of a sound that began before them only when it is changed, and a beep never is.
- The last step, in which the race is left and everything stops, is not compared.

**The end of a sound** is compared from both sides. The game's calls are walked through as well as ours: one that repeats has to go on until the game stops it, any other at least until the game's last call for it. The first version
looked only at our sounds, and did not see that crashes ended 1 to 4 steps early. If they went on too long, their numbers would differ from the last ones in the log.

**What it found:** a fifth car at the start (the ghost of the race before, without a recording), which is the nearest one in the first second; the camera's extra move in the
reset; that a ghost has speed in its first record; and that the sound library counts a recording as playing 3 to 4 steps longer than it is. Each showed as a few numbers that were off by 1 or 2.

**Not in the logs:** the horn, respawn and restart, loops on surface 9, driving backwards for more than a second, a car on its roof in the air. Nor are the samples
compared that the DS makes of it; its volume and pan are measured at the sound channels ([race-sound.md](formats/race-sound.md) 7).

`guesses_against_the_truth` measures what can be worked out of a recording without buttons, on drives of all 90 races, and fails when it gets worse.

```powershell
$env:TMDS_ROM = "C:\path\to\TrackMania DS (U).nds"
$env:TMDS_EMULATOR_TRACES = "C:\path\to\folder"   # the traces, and in it the folder `sounds`
cargo test --release -p tmds-session --test heard_vs_game -- --ignored --nocapture
# Whole races from the session to the samples; with TMDS_LISTEN, a folder outside the repository, also as WAV files:
cargo test --release -p tmds-app sounds::race_tests -- --include-ignored --nocapture
```

## M17: the explained step

`tmds_sim::record` takes a step apart into the game's rules and works each of them out once more. `tests/record_vs_game.rs` of tmds-session does that in every step of all traces of the real game: 206 traces, 684 445 steps, 46 068 038 equations of 105 rules,
no difference (2026-12-24). The formulas that people read are worked out from their text beside it, with the same numbers and with every input changed, and agree within the game's rounding. The two rules that never come up are the spring steering, which no car of the game has; `tmds-sim/tests/record.rs` has them with a changed car. That the simulation's numbers are the game's is M10's comparison.

```powershell
cargo test --release -p tmds-session --test record_vs_game -- --ignored --nocapture   # TMDS_ROM, TMDS_EMULATOR_TRACES
```

## M15: ghosts made of buttons

L2 for M15: [formats/studio-ghost.md](formats/studio-ghost.md), implemented in `tmds_core::ghosts` and `tmds_sim` (`Drive`, `ghost`,
`Driver`).

**No difference (2026-12-23).**

| Test | What | How much |
|---|---|---|
| `ghost_files_are_the_games_own` (`sim_vs_game.rs`) | Both sides drive the same buttons. Our file against the game's `RecordingManager`: every byte of the records, finish time, table. Then each file is read back, driven again from its buttons, and compared with the first drive | 213 drives on all 131 tables: 12.5 MB of records, 60 finishes, 18 with respawns, 81 after a restart, 15 with several laps, 36 longer than the game's buffer |
| the same, second half | The game's own `loadFile` and `readFrame` on every file: header, table, the car of every record; nothing after the last one, so it never sees our block | 213 files, 877 026 records |
| `the_six_drives_as_ghost_files` (`sim_vs_emulator.rs`) | The six button files: written, read, driven again; finish, checkpoints and respawns of the real game | 6 |
| `emulator_traces_agree` | The buttons of every trace as a ghost file: driven again, and each record within 15 raw of the real car | 206 |
| `medal_ghosts_have_no_block` | None of the ROM's ghosts is taken for one of ours, not for a damaged one either | 270, 259 of them with leftover bytes |
| `own_tracks_agree`, ghosts | A ghost that brings its layout is driven again on the track made of the file alone: same places, meshes, car and drive | 160 made-up layouts |
| the same, fingerprints | Every built-in table, and the same one with its pieces in the order in which the game's editor saves them (M8), have one fingerprint; no two tables have the same | 131 tables, 9 of them with another order |
| every comparison of a drive | The horn: how often the game's update calls `carAudioPlayHorn`, against `Events::horn` | every update |
| `a_modified_car_is_changed_in_every_place` | `CarModel::modified` against a car read from a changed `config/vehicles` | 3 cars |
| `tmds-sim`'s own tests, without a ROM | damaged, cut and hostile files; a changed button, record or time is found, and where | |
| `tmds-cli`, `tests/ghosts.rs` | both commands as a visitor runs them | |

**Where the file is not the game's memory, on purpose:**

- After a restart the game leaves the times of earlier attempts in its table. We write 0 for what this attempt did not reach (17 of the 213
  drives).
- When its buffer of 0x1E000 bytes is full, the game stops recording. We go on; up to there the bytes are equal.

**Not run:** the way through the game's own save: whether it would load such a file from a card. A drive from a file in the real game in an
emulator. Our files hold no hot-seat or network drives.

## Unicorn (ROM ARM code)

- Crate `unicorn-engine` 2.1.5, features `arch_arm` only. **License GPL-2.0.** It is an optional dependency of a
  `publish = false` test crate behind the off-by-default feature `unicorn`. Nothing that is distributed (CLI,
  app, web build) depends on it. A test program that was built with it is under that license as a whole: nobody hands one out.
- **FX_Mul is not in the ROM**: in the NitroSDK it is an inline function in the headers, so there is no code to
  run. `FX_Div`, `FX_Sqrt` and friends drive the DS's divider and square-root units (I/O registers), which
  Unicorn does not emulate. Writing our own divider model would make the oracle share our assumptions. The pure
  leaf functions are `VEC_DotProduct` (0x02004e6c, ARM, 0x3c bytes) and `VEC_CrossProduct` (0x02004ea8, 0x84
  bytes), so those are what the spike runs.
- `RomArm9::from_rom` maps 4 MiB of main RAM at 0x02000000, loads the ARM9 binary from the ROM header (offset
  0x20, RAM address 0x28, size 0x2c). In this ROM the binary is uncompressed, so its bytes come straight from the
  user's ROM, and the test checks the ROM's SHA-1 first. `call` sets r0-r3, SP and LR to a stop address, with a
  100,000-instruction cap.
- `RomSound` (`rom_sound.rs`) does the same with the ARM7 program ([The music](#the-music)).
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
# Host-compiled game code (find, Lua): needs the decompilation at build time and the ROM at run time.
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

## The music

L2 and L3 for the music: [formats/sound.md](formats/sound.md) 5, implemented in `tmds_core::sound` (`Song`, `Synth`, `Hardware`). It is compared twice: with the driver's machine code, and with the original game.

### With the game's own driver

The decompilation has the driver's sequencer and channels as headers only, so nothing can be compiled for the host. But the ROM has the whole driver, as machine code of its ARM7 program. `tmds_oracle::rom_sound`
runs that under Unicorn, and `tests/music_vs_driver.rs` compares it with ours.

**No difference (2026-12-24),** given the same start and the same moments at which recordings end. After every period, for each of the 16 sound channels: control register (busy bit, format, repeat mode, pan, divider,
volume), timer, source, loop start, length, and how often it has been started.

| Test | What | How much |
|---|---|---|
| `the_games_music_is_the_drivers` | the four pieces, until each has gone back twice, with the two channels locked that the output effect has; the menus' piece also with all eight | 229 343 periods, 26 140 notes, 13 473 of them on a channel that still played; 12 220 recordings that came to their end |
| `made_up_pieces_are_the_drivers` | 60 pieces of everything the reader takes, by chance: 1 to 16 tracks, some of which open later, changing tempos up to 1023, every bend and range, calls three deep, notes that are their own rests; with other releases, pans and root notes in the game's banks, a third of the recordings each taken for 8 bits, 16 bits and ADPCM; with other priorities; on channels 0 to 7, 8 to 15, all, and any | 460 740 periods, 116 994 notes, 57 872 on a channel that still played; 57 163 recordings that came to their end; up to 16 notes at once |
| `the_tables_are_the_drivers` | our formulas against `SND_CalcTimer`, `SND_CalcChannelVolume` and `SNDi_DecibelSquareTable` | 20 000 timers, 1100 volumes, 128 decibels |
| `a_wrong_volume_is_seen` | the control: a tenth of a decibel too much is found in the first note | |

**How.** The program's parts are put where its own start code puts them. The sound thread's loop is ours: `SND_UpdateExChannel`, `SND_SeqMain`, `SND_ExChannelMain`, in the order of `SndThread` in
`snd_main.c`, without the rounds between two periods. A piece is started with the driver's functions for the ARM9's commands (`SND_LockChannel`, `SND_PrepareSeq`, `SND_SetTrackAllocatableChannel`, `SNDi_SetPlayerParam`,
`SNDi_SetTrackParam`, `SND_StartPreparedSeq`), with the values of the archive and the game's volume. The addresses were found by the driver's tables and the thread's calls, and hold for the supported ROM only.

**What is not the driver's in it:** the hardware, which is plain memory with our model of when a recording ends, for both sides; two tables of the console's BIOS, for pitch and volume, which the cartridge does not have and which are
read at run time from the SDK's source; and what the ARM9 sends. **That the test first gave the driver eight channels, as ours had, was such a mistake: both sides were the same, and both wrong for a race.** The comparison below
found it, and is the reason why there are two.

### With the original game

`tests/music_vs_emulator.rs`, against recordings of the game in melonDS that are not in the repository: every write to the sound registers with the sample before which it came, and what came out of the mixer. The four pieces
from the first note through one pass and three seconds more, 8 minutes in all; and three logs of half a minute.

| Test | What | Result (2026-12-24) |
|---|---|---|
| `the_notes_are_the_games` | our driver against the game's writes: each note's channel, moment, recording, timer, volume and pan; in every period the registers of all channels that sound; and in every sample which of them sound | 10 651 notes, 529 000 times a channel's registers: no difference, if 17 looks at the busy bits come 2 or 3 samples earlier than ours do. Without that 626 notes are on another channel, and 2 are missing |
| `the_mixer_is_the_emulators` | our channels and mixer, led by the game's writes, against the recorded sound | 15 791 619 samples on two sides, no difference. What is cut off is the same as well |
| `the_channels_are_the_games` | how many notes each channel gets in half a minute | the menus, switched on just now: the same, 65, 64, 47, 48, 101, 100, 132 and 63. A Stadium race: none on 1 and 3; the menus after a race: none there either |

**The 17 looks.** At these places melonDS has decided otherwise than ours whether a recording had ended already. That says something about its clock and the time its ARM7 takes, and not about the game: a real DS may decide otherwise again, and in other
places. The test starts from ours, and where a note is on another channel it tries the few recordings that end within 3 samples of a look. There are 439 of these in all: 82 in the menus' piece, 315 in the Stadium's, 1 in the Desert's and 41 in the Rally's. It
also tries which channels still had the volume of what was heard before, as nobody has recorded that. **All it finds is pinned:** which looks, by the number of the period, how many close cases there are, which channels, and in how many ways these could be chosen
as well (2 or 3 with the race pieces). So a new difference is not taken for one of these.

| Piece | Periods whose look comes earlier: after 6 samples, and after 5 |
|---|---|
| Menus | 1298 |
| Stadium | 3970, 4930, 8770, 9730, 12610, 13570, 14530, 17410, 18370, 19330; 6239, 9119, 10079, 14879, 19679, 20639 |

```powershell
# Needs the requirements for Unicorn, above. About a minute.
cargo test --release -p tmds-oracle --features unicorn --test music_vs_driver -- --include-ignored --nocapture
# Needs TMDS_ROM, and TMDS_EMULATOR_TRACES with `listen/music` in it.
cargo test --release -p tmds-oracle --test music_vs_emulator -- --include-ignored --nocapture
```

## The cameras of a race

L2 for R2.11: [formats/cameras.md](formats/cameras.md), implemented in `tmds-session` (`cameras.rs`). `tmds_oracle::cameras` runs the game's camera classes and
the parts of `CameraManager` a race needs (`cpp/cameras_harness.cpp`, `cameras_game.h`, `cameras_math.cpp`): each class is a unit of its own, as in the game, included whole from the checkout;
the manager's code, constructor and all, is cut out at build time. Made here: the script's numbers (Rust hands over the entry of `config/cameras`), the scene's camera and the step's time.
SELECT and the loop's beginning and end are the test's. What is compared: section 9 there.

```
cargo test --release -p tmds-oracle --test cameras_vs_game -- --include-ignored --nocapture
```
