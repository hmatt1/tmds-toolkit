# File formats of TrackMania DS (2026-12-21)

> Source paths (`src/...`) and function names refer to the TrackMania DS (USA) decompilation, which is not
> public. This inventory is a map, not a spec: each format gets its own spec, written from the game code and
> reviewed against it, before it is implemented.

Every format the game reads, writes or sends, as the base for tools (ghosts, tracks, blocks, skins, saves).
Read from `src/`, then checked against the bytes of `extract/files/` and `rom/TrackMania DS (U).sav` where a
sample exists. Confidence: **high** = read from the code that parses it (and, where marked, confirmed on the
bytes); **medium** = inferred.

## Overview

| # | Format | Where | Count | Custom? | Reader (writer) | Confidence |
|---|---|---|---|---|---|---|
| 1 | VFS: `vfs.zip` + `vfs.bin` + `vfs.dat` | ROM FS root | 1 set, 3457 files | index custom, zip standard | `src/io/file_system.cpp`, `src/io/packed_file_index.cpp` (none) | high, bytes checked |
| 2 | Track script `.dcsc` | `Scenes/<env>/<difficulty>/<n>.dcsc` | 135 | Lua 5.0 bytecode, fx32 numbers | `src/overlay2/ov002_track_loader.cpp:122` (none) | high, header checked |
| 3 | Config/screen scripts `.luac` | `Scripts/{config,screens,tracks}/` | 28 | same | `src/resources/script_file.cpp:60` (none) | high |
| 4 | **Packed track** (bitstream) | save slots, wireless share, network race | 60 save slots | yes | `trackLoaderUnpack` (`trackLoaderPack`), `src/overlay2/ov002_track_loader.cpp:196-314` | high |
| 5 | **Ghost** `.bin` | `Ghosts/<Env>/<difficulty>/<n>/{bronze,silver,gold}.bin` | 270 | yes | `CarRecording::loadFile`, `src/race/car_recording.cpp:421` (frames: `writeFrame` :145, no file writer) | high, all 270 decoded |
| 6 | **Save image** `.sav` | card EEPROM, 64 KiB | 1 | yes | `src/io/save_tables_load.cpp`, `saved_tracks.cpp` (both) | high, markers checked |
| 7 | **Collision mesh** `.hzc` | `Graphics/Tracks/<env>/` | 771 | yes | `CollisionMesh::load`, `src/collision/collision_mesh.cpp:313` (none) | high, header checked |
| 8 | Strings `.str` + `tokens.dat` | `strings/main/...` | 36 + 2 | yes | `src/menus/text_table.cpp:53-210` (none) | high, checked |
| 9 | PVS XML `.pvs` | `graphics/<name>.pvs` | 0 (none in the ROM) | XML | `PvsData::load`, `src/resources/pvs_data.cpp:132` | high |
| 10 | Nitro 3D `.nsbmd` (+`.nsbta/.nsbma/.nsbca`) | `Graphics/...` | 1747 | standard | `src/resources/model_resource.cpp:229`, `animation.cpp:73` | high |
| 11 | Nitro 2D NCGR/NCLR/NCER/NANR, and `.nsc` (`NCSC`) | `Graphics/2dMaps`, `2dSprites` | 468 | standard, except `.nsc` | `src/resources/map_*.cpp`, `sprite_*.cpp` | high |
| 12 | Sound `.sdat` | `audio/sound_data.sdat`, `sound_dataNetwork.sdat` | 2 | standard | `src/sound/sound_system.cpp:261` | high |
| 13 | Download Play child | `download.srl`, `downloadus.srl`, `.char`, `.plt` | 4 | standard (MB) | `src/network/wireless_layer.cpp:2717,2877` | high |
| 14 | Wireless messages | WM ports 4/14/15 | — | yes | `src/network/*`, `src/overlay3/send_track_*.cpp` | high |
| 15 | `sku.bin`, `buildname.bin` | ROM FS (`raw:`) | 0 (neither is in the supported ROM) | tiny | `src/core/application.cpp:397`, `build_name.cpp:56` | high |

**There is no replay format and no skin format of their own** (below). Environments: `sta`/stadium,
`des`/desert, `ral`/rally (env 0, 1, 2). Difficulties: practice, easy, medium, hard, extreme, bonus; platform
(`pla`) and puzzle (`puz`) tracks have their own scene folders.

## 1. VFS (`vfs.zip`, `vfs.bin`, `vfs.dat`)

- `vfs.dat`: ASCII `"3716, 3457, 64734"` = tree entries, file count (= zip entries), size of the name blob
  (`src/io/file_system.cpp:240`).
- `vfs.bin` (sizes sum to its 108,298 bytes, checked):
  ```
  +0      PackedFileEntry root
  +8      PackedFileEntry entries[3716]      { u16 nameOffset; u16 nextSibling; u16 firstChild; u16 wordIndex }
          u32 entryWords[3457]               offset of each file's record in the zip's central directory
          char names[64734]                  NUL-terminated path components
  ```
  `nameOffset` has a 17th bit, taken from `wordIndex & 0x8000` (`packed_file_index.cpp:16`); `0xFFFF` = none.
  Lookup walks the tree one component at a time with `strcmp`, with no hashing. Paths are lower-cased and `/`
  becomes `\` (`file_system.cpp:55`).
- `vfs.zip`: plain zip, 3450 entries deflated and 7 stored, opened through the game's minizip changes
  (`unzLocateFileMy` jumps straight to a central-directory offset from `entryWords`; a reader then follows
  that record to the local header, `PK\x03\x04`, and skips its variable-length name and extra fields). Lookups are
  case-insensitive, but the zip's names keep their mixed case.
- **Tool note:** a repacker must rebuild all three files together: the tree order, central-directory offsets and
  the 17-bit name offsets. No writer exists in the game.

## 2–3. Lua bytecode (`.dcsc`, `.luac`)

- Spec: [lua-chunk.md](lua-chunk.md) (chunk format, opcode census, evaluation semantics, iteration order).
- Built-in tracks: [tracks.md](tracks.md) (the `Track` table, placement, scene, start and checkpoints, census).
- Lua **5.0.2**. Header (checked): `1b 4c 75 61 50 01 04 04 04 06 08 09 09 04` = version 0x50, little-endian,
  int/size_t/Instruction 4, field widths OP 6 / A 8 / B 9 / C 9, **sizeof(lua_Number) = 4**. Numbers are s32
  fx32 (`src/vendor/lua/tm_prefix.h:9`).
- **unluac (stock release 2023-12-24) decompiles them** (checked 2026-12-21 on all 28 `.luac` and on
  `Scenes/sta/easy/0.dcsc`): it reads the 4-byte number size from the header and prints the constants as raw
  integers, i.e. fx32 (`4096` = 1.0). The output is register form (`L3_1 = 4096; L1_1[2] = L3_1`), not table
  literals.
- These are plain data chunks. The game's Lua state opens only `base`, `table` and the fx32 `math` library, and
  registers **no game-specific bindings**. C++ reads the globals through `LuaRef` (`src/lua/lua_ref.cpp`).
- **`.dcsc` = built-in track** (`Scenes/...`, also used for platform and puzzle tracks). It holds a global
  `Track` table of rows, where `[1]` is the type:
  - `TrackPiece`: id, rotation, then gx, gy, gz (fx32; `>>12` for the integer);
  - `Environment`, `TimeOfDay`, `LapCount`;
  - `AuthorTime` (raw), `AuthorName` (string; the loader copies it into a 10-byte buffer with a terminating NUL, so
    it keeps **9** chars,
    `ov002_track_loader.cpp:154`).

  Medal times are not stored. `TrackInfo::setAuthorTime` (`src/race/track_info.cpp:97-108`) works them out
  **cumulatively**: gold = author + 0x2000, silver = gold + 0x3000, bronze = silver + 0x5000 (i.e. author +
  0x2000 / + 0x5000 / + 0xA000); all 0 when AuthorTime is 0. Loader: `trackLoaderLoadTrack`,
  `ov002_track_loader.cpp:122-163`. Grid positions become world positions at `:134-146`, using `double`
  `+ 0.5` truncation to s32 (which rounds negative values toward zero).
- **The game's Lua is patched beyond the number type** (`TM_CHANGES.diff`): array keys are stored shifted by
  12 (`ltable.c:54,124,158,442-445,477,506`), number keys hash as `float` (`:86`), and `lvm.c` does fx32 maths
  (`FX_MUL`, `FX_Div`) with a quirk in `OP_UNM`. Stock Lua (any version) therefore can't be the reference for
  how these chunks evaluate. The reference is the decomp's own `src/vendor/lua/src/`. Stock 5.0.2 also rejects
  the chunks on a 64-bit host (`lundump.c:242` checks `sizeof(size_t)` = 4).
- **`.luac`** (28 files, each listed here):
  - `Scripts/tracks/prebuild{0,1,2}`: the editor's blank track per environment (same `Track` table).
  - `Scripts/screens/{Sta,Des,Ral}/TrackPieceLayout` + `PieceData`: **the block catalog** (§ Blocks).
  - `Scripts/config/`: `BlockShop`, `SkinShop`, `TrackShop`, `rewardShop`, `RaceProgression`,
    `PlatformProgression`, `PuzzleProgression`, `challenges`, `tracks`, `vehicles` (car physics),
    `caraudio`, `cameras`, `credits`, `ui`.
  - `Scripts/screens/*Menu*`: menu layouts.

## 4. Packed track (custom tracks: save, share, network race)

- Spec: [custom-tracks.md](custom-tracks.md) (supersedes this section).

One format, three uses:
- **Editor save:** `TrackEditor::saveTrack`, `src/editor/track_editor.cpp:2035-2059`, 0x250-byte buffer.
- **Send/Receive Track** over local wireless: `src/overlay3/send_track_send.cpp`, `send_track_recv.cpp:263`.
- **Network race track:** `src/network/saved_track_transfer.cpp:82-118`, unpacked at
  `src/overlay2/ov002_race_track.cpp:473-490`.

In every case the bytes on the wire are the save-slot payload, without the save's markers and check value. Bytes of a piece
beyond the track's size are not track data.

LSB-first bitstream (`ov002_track_loader.cpp:65-83`). Bit offsets:

| bit | width | field |
|---|---|---|
| 0 | 12×(8+8) | `trackName[12]` and `authorName[12]`, **interleaved** byte by byte; 11 usable characters (`parseInfo` forces `[11] = 0`; `trackLoaderUnpackInfo` does not) |
| 192 | 8 | lapCount |
| 200 | 1 | isPlatform |
| 201 | 8 | authorRetries |
| 209 | 2 | environment |
| 211 | 2 | timeOfDay (rise/day/set) |
| 213 | 4 | difficulty |
| 217 | 7+4+5+5+6 | year, month, day, hour, minute |
| 244 | 6 | "second": **`trackLoaderPack` writes `hour` again** (`:218`), unpack reads it as second (`:303`) |
| 250 | 4×32 | authorTime, goldTime, silverTime, bronzeTime: u32 written in big-endian byte order (`:350-364`) |
| 378 | 3×8 | gold, silver, bronze retries (platform tracks) |
| 402 | 7 | pieceCount (≤127; the editor stops at 126) |
| 409 | 28 each | piece: **id 8, rotation 2 (quarter-turns), gx 6, gy 6, gz 6** |

There is no variant field: the raised/balloon model and the collision dup index are worked out again on load.
Grid 20×20×20, cell 32×8×32 (`ov002_race_track.h:22-24`, `trackPieceGetGridPos`, `ov002_track_piece.cpp:962-967`). Checkpoints are
not stored: each checkpoint-type piece gets a `cp<n>` trigger in piece order (`ov002_race_track.cpp:1285-1352`).
In-memory struct: `TrackInfo`, `src/io/save_tables.h:229-270`.

## 5. Ghost `.bin`

- Spec: [ghosts.md](ghosts.md) (supersedes this section).

```
u32 version = 4      (anything else: not loaded)
u32 finishTime
u32 frameDataSize
u32 lapCount
u32 checkpointCount
u32 checkpointTimes[lapCount * checkpointCount]   index lap*cp + checkpoint, except the last checkpoint of a lap
                                                  after the first, which uses lap-1 (getCheckpointTime, car_recording.cpp:451-455)
u8  frames[frameDataSize]
```
Frames (`writeFrame` `car_recording.cpp:145-285`, `readFrame` `:299-417`): one flags byte, then only the
fields whose bit is set, in this order:

| flag | data |
|---|---|
| 0x01 | up vector (matrix row 1): delta, 3×s16 |
| 0x02 | forward vector (row 2): delta, 3×s16 |
| 0x08 | position delta X,Z, 2×s16 (when Y did not change) |
| 0x10 | position delta, 3×s16 |
| 0x20 | position absolute, 3×s32 fx32 |
| 0x40 | steering s8 (`>>6`) |
| 0x04 | body roll s8 (`>>3`, ±0x7f) |
| 0x80 | wheel compressions, 4×u8 (`>>1`) |

- Row 0 is `cross(row1, row2)`, normalized. Wheel spin is not stored. The starting matrix is identity.
- Deltas accumulate in a separate, **un-normalized** matrix (`packedMatrix`). Only the output pose is
  normalized each tick, so a reader must keep the two apart or the pose drifts.
- `readFrame` doesn't check bounds. On the 2 ROM ghosts shorter than `frameDataSize`, the game reads past the
  data. Their recordings are complete and only the declared size is wrong, so a reader must check the records and
  stop early (ghosts.md §3.3, §3.5) rather than refuse the file.
- One record per race update tick (`src/race/recording_manager.cpp:93-98`).
- **No driver inputs, no car/skin id.** A ghost is a pose stream; the ghost's skin is picked at random per race
  (`src/race/race_setup.cpp:194-210`, Quick Race `:268-284`).
- No zlib.

**Size anomaly: settled** (ghosts.md §3). All 270 are version 4. Only 11 have exactly `frameDataSize` bytes after the
header: 257 have more (up to 1578), which are leftovers of older recordings, and 2 have fewer, because their
`frameDataSize` is wrong. One more file, `ral/extreme/0/silver.bin`, is damaged in the middle.

**Replays:** not a format. A replay is the last `CarRecording` played back from RAM (shared 0x1e000-byte
buffer, `recording_manager.cpp:22-43`; `src/menus/race_result_screens.cpp:886-917`). Player ghosts are never
written to the card. `src/menus/save_ghost_screen.cpp` exists, but no card writer for ghosts was found
(medium).

## 6. Save image (`.sav`, 64 KiB EEPROM)

- Spec: [save.md](save.md) (supersedes this section where they differ).

`CARD_IdentifyBackup` type EEPROM 512 kbit (`src/io/game_card_backup.cpp:162`). There is no magic and no
version: the layout is fixed and read in order (`src/io/save_tables_load.cpp:32-44,169-198`).

- **Framing:** LSB-first bitstream (`SaveWriter`/`SaveReader`, `src/io/save_tables.h:129-192`).
  - The u16 `0x3A44` is inserted at every card offset that is a multiple of 0x100, and it is not payload.
    Confirmed: `44 3a` at 0x000..0xC00 in the sample.
  - Every table and every track ends with a 32-bit check value, written LSB-first. **It is not a standard CRC
    (not CRC-32/MPEG-2)**, so a CRC crate can't be used. For each payload bit (`SaveReader::readBits` and
    `SaveWriter::writeByteBits` in `save_tables_load.cpp`), the register is first shifted left by one (the old
    bit 31 is dropped), the new bit goes in at bit 0, and only then is bit 31 tested: if it is set, the register
    is XORed with the polynomial. Initial value and polynomial come from `SaveReader`/`SaveWriter`'s setup; take
    them from the code, not from this doc.
  - A bad check value in one table resets **every** table to defaults (`save_tables_load.cpp:199-237`). A bad track copy does not.

| offset | length | table |
|---|---|---|
| 0x000 / 0x3F8 / 0x7F0 | 0x6B | `Profile` ×3 (`src/io/profile.cpp:115-202`) |
| 0x06B / 0x463 / 0x85B | 0x29 | `ShopLocks` ×3 (`shop_locks.cpp:32-58`): 192 block + 48 track + 49 skin lock bits |
| 0x094 / 0x48C / 0x884 | 0x364 | `ProfileProgress` ×3 (`profile_progress.cpp:92-189`) |
| 0xBE8 | 0x51 | `SavedTrackSlots`: 60 × 10-bit packed size (0 = free) |
| 0xD00 + s×0x1FC | ≤0x1FC | saved track s, copy 1 (packed track + CRC) |
| 0x8500 + s×0x1FC | ≤0x1FC | saved track s, copy 2 (read only when copy 1 fails its CRC, then repaired) |

- **Slot size:** a slot is 0x1FC bytes, and that has to hold the payload + 4-byte check + a 2-byte marker for
  every 0x100 boundary the slot crosses. The largest packed track (127 pieces) is 0x1F0 bytes, 0x1F8 framed, so it always
  fits (computed for all 120 places).
- **Game bug, `SavedTracks::repairCopy`** (`saved_tracks.cpp:113,200`): when copy 1 fails its check and copy 2
  is good, the game rewrites copy 1 at `repairSlot * 0x1FC + 0xD00`. `repairSlot` is the *logical* index, while
  `readCopy` maps logical to physical (`:128`). With a gap from a deleted track before it, the game overwrites
  a different track's copy 1. Tools must never leave a bad copy 1 behind for the game to "repair".
- **Profile** (803 bits): settings (language, handedness, rumble, screens, cameras, sound), name (4-bit length
  + **10** chars; a writer giving 11 shifts every later bit), hot-seat names ×8, `carSkins[3]` (4 bits per environment), next time of day, a few flags still
  `unk`.
- **ProfileProgress** (6861 bits): coppers ×5 (20 bits each), medal counts, play time; then per race ×90
  (`index = difficulty*15 + env*5 + n`): bestTime 32, medals 4 (1 author, 2 gold, 4 silver, 8 bronze),
  finishes 11, `unk3A8` 11; platform ×15 and puzzle ×15; network counters.
- Offsets come from simulating the writer; the code records them at load rather than using constants.
  Confirmed on the sample by an independent reader: all ten check values and all 13 markers are right.

## 7. Collision mesh `.hzc`

```
u16 magic = 0x010C, u16 nVerts, u16 nTris, u16 nMats      (sample: 268, 115, 206, 1)
VecFx32 verts[nVerts]                     3×s32 fx32
u16 tris[nTris][3]
s32 nCells; if nCells: u16 cells[nCells] (0xFFFF empty), u32 dims[3], VecFx32 gridMin, VecFx32 gridSize,
                       u32 nLinks, {u16 tri; u16 next} links[nLinks]
if nMats: s16 triSurface[nTris]; per material: u16 len + name, u16 len + "float(x)=1.5,bool(y)=true,..."
```
- Spec: [hzc.md](hzc.md) (supersedes this section).
- Reader: `src/collision/collision_mesh.cpp:313,415,501`.
- `CollisionMesh::load` computes the normals (`computeNormals`); it does not build a grid. A grid is built only by
  `createGrid`/`rebuildGrid` (`buildGrid`); every ROM file has one.
- `triSurface` is not a material index: it is the car's `SurfaceType` (0 Tarmac … 11 Stone, −1 none), taken
  directly by the wheel hit (hzc.md §5).
- There are **no `*_dup.hzc` files**: `<n>_dup` is a name suffix that gives each placed piece's collision its own
  resource; the loader strips the 5 chars (`<digit>_dup`) from the name before building the path (`:317-318`).
- Material values support `float(...)`, `bool(...)` and `string(...)` (`:501`). `float` goes through `double`
  `+ 0.5` truncation (`:523`). No ROM file has a typed property (hzc.md §6.2).

## 8. Strings (`.str`, `tokens.dat`)

- `tokens.dat`: `3×{u16 count, u32 size}` per part (Common, FrontEnd, BackEnd), then `u16 bucketBytes[256]`,
  the **byte size** of each bucket's records (`TextTable::loadTokens`, `text_table.cpp:78`, which advances its
  offset by each value). Header = 0x212. Then
  the records, grouped by bucket, each `u8 part` + NUL-terminated name.
- Hash (`textNameHash`, `:180-186`): djb2 (start 0x1505, multiply by 33 and add per char), but each char is
  first ANDed with 0xDF; bucket = low 8 bits. The AND is **not** upper-casing: digits and punctuation change too
  (`'0'` → `0x10`).
- `.str`: `u16 len` + text (no NUL), repeated (checked: `08 00 "Continue"`). The order is the record order in
  `tokens.dat`'s name blob (bucket-grouped), keeping only records whose part byte matches
  (`textTableReadPart`, `:153-177`).
- Spec: [strings.md](strings.md) (supersedes this section).
- Encoding: 8-bit Latin-1, not UTF-8 (checked against the fonts' glyph tables). No byte 0x80–0x9F occurs in any
  `.str` file, so Latin-1 and Windows-1252 read them identically.
- Files: `strings/main/{common,frontend,backend}/{gb,us,fr,it,de,es}.str`.
- The region comes from `raw:sku.bin`, and the language from the console or profile (`text_table.cpp:126,338`).
  The supported ROM has **no `sku.bin`**, so the region keeps its default, 1 (strings.md §5).
- `strings/download/`: no reader in the main program. It belongs to the Download Play programs: they name
  `strings/Download` and carry their own copy (three `us.str` files differ in `download.srl`).

## 9–13. Standard Nitro formats

No game header around any of them. Whole files go to the NitroSystem unpackers.

- Spec: [nsbmd.md](nsbmd.md) (format, game loading, census) and [nds-3d.md](nds-3d.md) (rendering semantics).
- `.nsbmd`: textures and palettes are **inside** the model (block 1). No `.nsbtx` is read.
  - Models without textures resolve them by name from shared texture-batch models
    (`model_resource.cpp:447`).
  - `_low` variants, plus `.nsbta`/`.nsbma`/`.nsbca` animations, when present.
  - Model path of a track piece: `Tracks/<env>/<name>`.
- 2D graphics: spec [graphics-2d.md](graphics-2d.md) (formats, which files belong together, fonts, timing, census).
- `.nsc`: the file type is `NCSC`, not the usual `NSCR`, and the game walks the blocks itself (`map_screen.cpp:62`):
  `SCRN` 16-bit, or `ESCR` 32-bit when there are more than 0x400 tiles (never in the ROM).
- `.NANR`: all 45 are empty defaults and the game never plays one (graphics-2d.md 2.7).
- `.pvs`: the reader exists, but the ROM has no such file, neither in the VFS nor in NitroFS.
- Sound: spec [sound.md](sound.md) (contents, what can be played exactly, layout, census).
- `.sdat`: `sound_dataNetwork.sdat` has no path string in `src/`, and `loadArchiveFromMemory`
  (`sound_system.cpp:293`) has no caller: the main program never loads it. `download.srl` and `downloadus.srl` each
  contain a byte-identical copy.
- `download.srl` and `downloadus.srl` have an empty NitroFS, but their compressed ARM9 program contains an archive with
  that sound set and a packed file system (195 and 201 files: 2D graphics, `.luac`, strings).
- Existing tools should cover most of these (model viewers/converters for NSBMD, Nitro 2D editors, SDAT extractors).
  Exceptions: `.nsc` (above), and the palettes of `Editor` and `hud` screens and of all sprites, which only the code
  assigns (graphics-2d.md 3).

## Blocks (track pieces): defined by data, not a format of their own

- Specs: [track-pieces.md](track-pieces.md), [hzc.md](hzc.md) (§7), [strings.md](strings.md) (§8); they supersede this section where they differ.
- Catalog: `Scripts/screens/<Env>/TrackPieceLayout.luac` (folders, pieces: id, shapeId, editor cost, `name1`
  ground model, `name2` raised model) and `PieceData.luac` (combo parts, marker offsets, direction, trigger
  offset and scale). Read by `TrackPieceCatalog::loadLayout` and its `loadFolder`
  (`src/overlay2/ov002_track_piece_catalog.cpp:585-655`) and `TrackPieceCatalog::loadPieceData` with
  `readMarkerData` (`:504-584`).
- Footprints are **code, not a data table**: `TrackPieceShape0..57` are 58 constructors whose sizes are
  instruction immediates, plus raw `s_grid_*` byte arrays (`ov002_track_piece_catalog.cpp:22-330`).
- Start, checkpoint, finish and multilap are `if`/`switch` branches per environment
  (`trackPieceIsStart` … `trackPieceIsCheckpoint`, `ov002_track_piece.cpp:971-1071`).
- So neither is plain data. Tools **read them from the user's ROM** (overlay 2: the shape constructors, `s_grid_*`
  and the predicates run by a tiny ARM interpreter pinned to the supported ROM's SHA-1; track-pieces.md §3), not
  from definitions in the repo; the game's own functions check them in tests.
- No connection data: pieces join through grid occupancy only (medium).
- Models: `Graphics/Tracks/<env>/<name>.nsbmd`. Collision: `.hzc` of the same name (requested as
  `<name><n>_dup`, a resource-name suffix the loader strips; no `_dup` file exists).
- Price and unlocking: `Scripts/config/BlockShop.luac` (price, pieceId, name, scale) + `ShopLocks.blockLocks` in
  the save.

## Skins: an index, not a format

- Spec: [cars.md](cars.md) (supersedes this section; skins differ only in the body texture).
- A skin is an index (0–15) per environment that picks a prebuilt model set
  `Graphics/Cars/<Stadium|Desert|Rally>/<skin>/{lod1,lod3,lod<n>shop,...}.nsbmd`
  (`src/overlay2/ov002_player_car.cpp:997-1034`).
- Prices: `Scripts/config/SkinShop.luac`. Unlocks: `ShopLocks` skin bits (`lock = skin + car*16`). Selection:
  `Profile.carSkins[env]`.
- No skin editor. Over wireless only the index travels, except in Download Play, which sends the car models
  (§14).
- Variants differ only in the body texture; the geometry is identical ([cars.md](cars.md) §7).

## 14. Wireless messages (for completeness)

- **Race state:** `NetworkGameSettings` 0x14 B and `PackedPlayerState` 0x20 B (`src/network/network_game.h:27-57`).
  Lobby: `{type 3, id, name[11], u32 carSkins}`.
- **Track transfer** (messages 0x14/0x15, `saved_track_transfer.cpp`, `send_track_*.cpp`): the packed track
  (§4) in 0x100-byte pieces, with an acknowledgement bitmask.
- **Download Play asset streaming** (messages 17/18/19, `src/network/network_file_transfer.cpp:122-561`): whole
  VFS files (track `.dcsc`, piece `.nsbmd`/`.hzc`, car models, HUD `.ncgr`) in 0x1F0-byte pieces, loaded into
  memory files.
- No Nintendo WFC: `WifiBackend` is stubs (`src/network/wifi_backend_stub.cpp:71-87`), and there are no `DWC_`
  calls.

## Suggested tool order

1. **Lua bytecode → data (JSON).** An undumper of our own plus a restricted evaluator that follows the game's
   patched table and number rules (§2–3). The reference is the decomp's patched Lua built for the host; unluac is a
   cross-check of structure and constants only. fx32 is converted per field: most numbers are fx32, but
   `AuthorTime` is raw. This opens the built-in tracks (135), the block catalog, shops, progression and vehicle
   physics.
2. **Packed track codec**, plus `.dcsc` → packed and back. Edit custom tracks outside the game; turn built-in
   tracks into shareable ones. Small and fully specified.
3. **Save codec** (`.sav`): markers, CRC, the four tables and track slots. Lets (2) inject tracks and edit
   progress and unlocks. Needs a save with tracks to test.
4. **Ghost reader/exporter** (to CSV or glTF animation, or an overlay on a track render): [ghosts.md](ghosts.md).
   A writer is possible because the frame encoder is known.
5. **`.hzc` ↔ OBJ** and a track renderer (pieces + `.nsbmd` via an existing converter): a track viewer.
6. **VFS repacker** (`vfs.zip`/`vfs.bin`/`vfs.dat`): needed only for mods that change ROM assets.
7. **Strings** `.str`/`tokens.dat`: small; for translations.
