# Track pieces (blocks): catalog, footprints, roles, models, shop

Status: spec for M3, written 2026-12-22 from the decompilation; spec-gate fixes applied in Phase B (trigger scales,
interpreter invariants, texture batch, minors). Implemented by tmds-core `arm` (the interpreter of §3.3) and `pieces`
(everything else), CLI `tmds pieces list|show`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are
the anchor. Line numbers are as of 2026-12-22, and the checkout had uncommitted edits in progress that day (for
example `TrackPieceInfo` moved to `src/overlay2/ov002_track_piece_info.h` and `TrackPieceShape` to
`src/overlay2/ov002_track_piece_shape.h`), so expect drift. **(ROM)** marks a fact observed on the supported ROM
(SHA-1 `cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code. Everything else is read from the code.
Lua indices are written `[n]` (1-based, as in the chunk). The game's `LuaRef` helpers take 0-based indices and add 1
(`LuaRef::getNumber`/`getString`/`getType`, `src/lua/lua_ref.cpp:92,109,128`). So "helper index 0" is `[1]`.

This document deliberately does **not** list the footprint shapes, their occupancy grids, the role-predicate id lists
or the model-offset tables. Those exist only in overlay 2's code and data, and §3 says how a tool reads them from
the user's ROM.

## 0. Where each piece of information lives

| Information | Source | Readable as plain data? |
|---|---|---|
| Catalog: ids, shape ids, costs, model names, editor folders | `Scripts/screens/<Env>/TrackPieceLayout.luac` | yes (Lua chunk, [lua-chunk.md](lua-chunk.md)) |
| Marker offsets, arrow direction, trigger offset/scale, pillar parts | `Scripts/screens/<Env>/PieceData.luac` | yes (Lua chunk) |
| Shop price, name key, preview scale/offsets | `Scripts/config/BlockShop.luac` | yes (Lua chunk) |
| Unlock state | save file, `ShopLocks.blockLocks` | yes (save, inventory §6) |
| Footprint size (`sx`, `sy`, `sz`, `unk_0b`) | constructors `TrackPieceShape0..57` in overlay 2 | **no**: instruction immediates (§3) |
| Footprint occupancy grids | `s_grid_*`, overlay 2 `.rodata` | bytes in the overlay; which grid belongs to which shape is code (§3) |
| Model offset by footprint size and rotation | `s_off_00..13`, overlay 2 `.bss`, filled by a static initializer | **no**: written by code at overlay load (§3) |
| Start / finish / multilap / checkpoint roles | `trackPieceIsStart/IsFinish/IsMultilap/IsCheckpoint` | **no**: compare-and-branch code (§3) |
| Models, collision | `Graphics/Tracks/<env>/<name>.nsbmd`, `.hzc` | files ([nsbmd.md](nsbmd.md), [hzc.md](hzc.md)) |
| Display names | `strings/Main/FrontEnd/<lang>.str` (shop pieces only) | files ([strings.md](strings.md)) |

`<Env>` is the environment's short name `Sta`, `Des`, `Ral` (environments 0, 1, 2); the VFS lookup is
case-insensitive ([vfs.md](vfs.md)).

## 1. The catalog chunks

### 1.1 Who reads them

| Reader | Reads | Result | Code |
|---|---|---|---|
| `TrackPieceCatalog::loadLayout` | `screens/<Env>/TrackPieceLayout`: walks `TopFolder`, then `PillarList` | the piece map used by every `TrackPiece` | `src/overlay2/ov002_track_piece_catalog.cpp:585-594` |
| `TrackPieceCatalog::loadPieceData` | `screens/<Env>/PieceData` | combo parts, marker vectors, trigger numbers added to existing pieces | `:504-546` |
| `editorUiLoadLayout` / `editorUiReadFolder` | `TopFolder` of the same layout, or `puz/<difficulty>/<n>-Layout` in puzzle mode | the editor's folder tree, and `addPiece` calls | `src/overlay2/ov002_editor_ui.cpp:1172-1283` |
| `ShopBlockListScreen::readLayoutFolder` | `TopFolder` of the layout | id to preview model name | `src/menus/shop_block_list_screen.cpp:278-285,332-363` |

`trackSceneLoad` calls `loadLayout` then `loadPieceData` for the race's environment
(`src/overlay2/ov002_track_scene.cpp:231,284-286`). It runs in `InGameMode::enter`
(`src/core/in_game_mode.cpp:299`) before the overlay's states are loaded (`:320`). The track editor runs under
the same mode, so its `editorUiReadFolder` runs later and every `addPiece` it makes hits an id that is already
in the map and is dropped (first wins, 1.4). **The catalog a piece sees is therefore `loadLayout`'s, plus
`loadPieceData`'s additions.** (Medium-high: the order is read from the mode's `enter`, not traced at run time.)
`loadLayout` empties the map first (`clearPieces`, `:585-594`).

### 1.2 `TrackPieceLayout`: globals and folder tables

`loadFolder` (`:596-655`) takes a global's name, looks the global up and, if it is nil, returns. Otherwise it walks
the table with `LuaRef::first/next`, i.e. in `lua_next` order ([lua-chunk.md](lua-chunk.md) 6.1). Each value
(a **folder entry**) is a table:

| Field | Type | Meaning | Read by |
|---|---|---|---|
| `[1]` | number | slot in the editor's 5-button bar (fx32 integer) | `loadFolder` reads and ignores it (`:606`); `editorUiReadFolder` uses `>> 12` (`ov002_editor_ui.cpp:1219`) |
| `[2]` | string | **sub-folder**: the name of another global, walked recursively (`:607-608`) | |
| `[2]` | table | **piece table** (below) (`:609-653`) | |
| `[3]` | string | for a sub-folder: the folder icon's sprite cell, a number in a string (`"0x34"`), parsed with `strtod` (`ov002_editor_ui.cpp:1226`) | editor only |
| `[3]` | number | for a piece in a puzzle layout: the stock (how many may be placed), `>> 12` (`ov002_editor_ui.cpp:1238`) | editor, puzzle mode only |

Any other type at `[2]` is skipped. A nil entry ends the walk of that folder (`:603-605`); `lua_next` never yields
a nil value, so this does not happen with a well-formed chunk. There is no cycle check; a folder that names an
ancestor recurses forever (**(ROM)** no cycles). Recursion is depth-first in walk order.

### 1.3 The piece table

`loadFolder` (`:609-653`) reads it with a moving index. Using Lua positions:

| Position | Type | Field | Rule |
|---|---|---|---|
| `[1]` | string | piece **id** | `strtod` of the string (1.3.1), cast to `s32`, stored as `u8` (`:611`, `:651-652`) |
| `[2]` | number | **shapeId** | fx32 `>> 12` (`:618`); not range-checked (2.1 for the fallback) |
| `[3]` | number, optional | **cost** | taken only if `[3]` is a number; then the index moves on; default 1; `>> 12`, stored as `u8` (`:619-622`) |
| next | number, optional | **envCost** | same rule at the next position; default 1 (`:623-626`) |
| next | string | **name1** (ground model) | required: read with `getString`; an empty string becomes "no name1" (`:627,638-642`) |
| next | string, optional | **name2** (raised model) | read only if that position is within `luaL_getn` (`LuaRef::inRange`, `src/lua/lua_ref.cpp:74-86`); an empty string becomes "no name2" (`:629-634`) |

So the accepted shapes are `{id, shape, [cost, [envCost,]] name1 [, name2]}`. A missing or non-string `name1`
makes `getString` return NULL and the game calls `strlen` on it (crash); a decoder must reject it.

**(ROM)** Forms that occur: `{id, shape, cost, envCost, name1, name2}` (236), `{id, shape, cost, envCost, name1}`
(78), `{id, shape, cost, name1}` (88, all in Rally's `PillarList`). Every id is a string; every other field has the
type shown.

#### 1.3.1 Ids are hexadecimal strings

Ids are stored as strings such as `"0x73 "` (mostly with one or two trailing spaces) and read with the C
library's `strtod`, then `(s32)`, then `(u8)`. `strtod` is MSL's (`strtod`/`__strtold` at ARM9 `0x0202213C` /
`0x02022228`, `dsd-config/arm9/symbols.txt`); its source is not in the decompilation. The reading this spec
requires is C99's: skip leading white space, optional sign, then `0x`/`0X` and hex digits, or decimal digits;
stop at the first other character. Evidence **(ROM)**: under that reading every piece id used by the 123 `Track`
tables (120 tracks, 3 prebuilds) and every `BlockShop` id resolves to a catalog piece of its environment, while a
C89 `strtod` (no hex) would turn every id into 0. A decoder should accept exactly hex (`0x` or `0X` + 1-8 hex
digits, C99's hex form, which `__strtold` must implement) or 1-10 decimal digits, optionally surrounded by spaces
(no other white space, no sign, no fraction), and reject anything else rather than guess. Ids in the ROM are
1..215. tmds-core also rejects an id above 255 rather than reproduce the `(u8)` truncation (no ROM id needs it),
and requires every field to have its documented type where the game would convert (`lua_tonumber` of a string,
`lua_tostring` of a number): no ROM entry relies on a conversion.

The same `strtod` reading applies to the `PieceData` ids, the `PieceDataCombo` base (1.5) and the folder icon cell
(1.2). `PieceData` lookups use the `s32` value as the map key **without** the `u8` truncation
(`ov002_track_piece_catalog.cpp:513,550`).

### 1.4 Order, duplicates, defaults

- `addPiece` keeps the **first** piece of an id and deletes any later one (`TrackPieceCatalog::addPiece`,
  `:486-493`). Since `TopFolder` is walked before `PillarList`, and each depth-first, "first" means first in
  that walk. **(ROM)** No id appears twice in any environment's walk.
- The map is `std::map<s32, TrackPieceInfo*>`. `getPiece` and `getShapeId` use `operator[]` (`:473-484`), so asking
  for an id that is not there inserts a NULL entry and the caller then dereferences it. A tool must treat an
  unknown id as an error. `getShapeId(-1)` is 0 (`:473-479`), for the editor's test arrow.
- `TrackPieceInfo` defaults (`TrackPieceInfo::TrackPieceInfo`, `src/overlay2/ov002_track_piece_info.h:36-43`):
  marker offsets 0, **direction (0, 0, −0xFFF)** (raw −4095, not −4096), trigger offsets 0, trigger scale
  **X 0x20000 (32.0), Y 0x18000 (24.0)** (fx32; the header's field comments "2.0 by default" / "1.5 by default"
  are stale: they read the raw values as if `>> 16`), combo parts all 0xFF (none).

The three readers differ (all on the same table; the catalog's is the one that matters, 1.1):

| | `loadFolder` (catalog) | `editorUiReadFolder` | `readLayoutFolder` (shop) |
|---|---|---|---|
| Globals walked | `TopFolder`, then `PillarList` | `TopFolder` (or the puzzle layout's) | `TopFolder` |
| name1 `""` | no name1 (NULL) | kept as `""` | used as is |
| name2 `""` | no name2 | kept as `""`: the test compares the first byte with the multi-character constant `'/0'`, which never matches (`ov002_editor_ui.cpp:1262`) | treated as none |
| Field positions | moving index (1.3) | moving index | **fixed**: name1 at `[5]`, name2 at `[6]` (`shop_block_list_screen.cpp:348-351`) |
| Repeated id | first wins | first wins (in `addPiece`) | last wins (`blockModelNames[id] =`) |

**(ROM)** Every shop piece uses a 5- or 6-field form, so the shop's fixed positions read the right fields.

### 1.5 `PieceData`

`loadPieceData` (`:504-546`) walks four globals, each guarded by `LuaRef::count() != 0`:

| Global | Entry | Effect |
|---|---|---|
| `PieceDataCombo` | `{id string, base string}` | `comboParts[i] = (u8)(base + i)` for i = 0..3 (`:509-519`) |
| `PieceDataStart` | marker entry | `readMarkerData` (`:521-527`) |
| `PieceDataCheckpoint` | marker entry | same (`:529-535`) |
| `PieceDataFinish` | marker entry | same (`:537-543`) |

The three marker tables are read identically; the first argument `readMarkerData` gets (4, 2, 3) is unused
(`readMarkerData`, `:549-582`). Which table an entry is in does not decide the piece's role: roles are code (§5).
A marker entry:

| Position | Field (all fx32 raw unless noted) | Used by |
|---|---|---|
| `[1]` | piece id (string, 1.3.1) | |
| `[2..4]` | `groundOffset` x, y, z | arrow and arch position, respawn point, when not raised (§5) |
| `[5..7]` | `raisedOffset` x, y, z | the same when raised |
| `[8..10]` | `direction` x, y, z | arrow direction, respawn direction |
| `[11]` optional | `triggerOffsetZ` | trigger placement (§5) |
| `[12]` optional | `triggerOffsetY` | |
| `[13]` optional | `triggerScaleX` | |
| `[14]` optional | `triggerScaleY` | |

`[2..10]` are always read (a missing value reads as 0 through `lua_tonumber`). The optional four are read in a
chain: each only if its position is within `luaL_getn` and all earlier ones were (`:570-581`); missing ones keep
the defaults of 1.4. Repeated ids: last wins. An id not in the catalog crashes the game (1.4).

**(ROM)** Every **catalog** role piece (§5) of each environment has exactly one marker entry and no other piece has
one (Stadium 16, Desert 7, Rally 15). Stadium's checkpoint ids 55 and 56 are true for `trackPieceIsCheckpoint` but
are not catalog pieces, so they have no entry (an entry for them would crash `readMarkerData`). Entry lengths 14, 13, 12 and 10 occur. `PieceDataCombo` is empty in Stadium and
Desert; Rally has 27 entries, and their parts are exactly the 88 `PillarList` pieces. Negative constants appear as raw
`−(N × 4096) + 1` (for example `−0.999755859375` for "−1"), the chunk compiler's habit
([lua-chunk.md](lua-chunk.md) 5.6); tools must keep the raw value.

### 1.6 In-memory piece (`TrackPieceInfo`)

`src/overlay2/ov002_track_piece_info.h:14-43`: `id` (u8), `shapeId` (s32), `cost` (u8), `envCost` (u8),
`groundOffset`, `raisedOffset`, `direction` (3 × fx32 each), `comboParts[4]` (u8, 0xFF none), `name1`, `name2`
(owned strings or NULL), `triggerOffsetZ`, `triggerOffsetY`, `triggerScaleX`, `triggerScaleY` (fx32).
`hasCombo` tests `comboParts[0] != 0xFF` (`:495-501`).

`cost` and `envCost` are the editor's budget meters: `editorGridAddPiece`/`RemovePiece` and `raceTrackFillGrid`
accumulate them, with limits per environment (`envCostLimits`, `src/overlay2/ov002_editor_grid.cpp:150`, and
`editorGridIsFull`). The accumulation rules are M4/editor concerns; a viewer shows both numbers as is.

### 1.7 Editor folders

`editorUiReadFolder` (`ov002_editor_ui.cpp:1189-1283`) builds one `EditorFolder` per folder global: up to 10 slots
(`folderCells[10]`, `pieceIds[10]`, `stock[10]`, `EditorFolder`, `:54-68`). A sub-folder slot gets `pieceIds = 255` and its icon
cell from `[3]`; a piece slot gets the piece id. The bar shows 5 buttons; with more than 5 entries it scrolls
(`editorUiShowFolder`, `:1287-1335`). **A piece's editor icon is the sprite cell whose number is the piece id**
(`setNodeSpriteCell(..., (u8)piece)`, `:1326`), and the lock icon is shown when `isBlockLocked` says so
(`:1330`, §6). Folder names are `NameId<GeneralNames>` of the global's name, not texts.

**(ROM)** Folder trees: Stadium 54 folders, Desert 46, Rally 42, `TopFolder` included, each folder global reached
once (plus `PillarList`, not in the editor); at most
three levels below `TopFolder`; 1 to 5 entries per folder, so no folder scrolls; slots are exactly 0..n−1 in walk
order; no folder mixes sub-folders and pieces.

### 1.8 Names in the chunk that the game does not read

The layout chunks also bind every piece table to a global `TP_<Name>` and define `TPV_<sx>x<sy>x<sz>[a-z]` number
globals. No code reads them by those names. **(ROM)** Each piece reachable from `TopFolder` is bound to exactly one
`TP_` global; some `TP_` tables are reachable from no folder and so never loaded (Stadium 78, Desert 4, Rally 9).
The 58 `TPV_` globals of each environment map a shape id to a name whose three numbers equal that shape's
`sx`, `sy`, `sz` as extracted from code (§3): a useful **independent check** of the extraction, and a display name
for shapes. `PillarList` pieces have no `TP_` name.

## 2. Footprint shapes

### 2.1 `TrackPieceShape`

`src/overlay2/ov002_track_piece_shape.h:12-22`; the 58 subclasses `TrackPieceShape0..57` are in
`src/overlay2/ov002_track_piece_catalog.cpp:89-321`. Object layout (12 bytes):

| Offset | Size | Field | Meaning |
|---|---|---|---|
| 0x0 | 4 | vtable pointer | one virtual: `getGrid()` returns the shape's occupancy grid |
| 0x4 | 4 | `id` (s32) | the shape id that `shapeId` refers to |
| 0x8 | 1 | `sx` | size in cells along x |
| 0x9 | 1 | `sy` | size in cells along y (height) |
| 0xA | 1 | `sz` | size in cells along z |
| 0xB | 1 | `unk_0b` | 1 when the grid has empty cells (below), else 0 |

`TrackPieceCatalog::TrackPieceCatalog` (`:380-439`) creates the 58 shapes in id order into a vector.
`getShape(shapeId)` (`:462-471`) returns the first shape whose `id` equals `shapeId` and **shape 0 when none does**.
A `TrackPiece` takes its `shapeId` from the catalog when it is made (`TrackPiece::TrackPiece`,
`src/overlay2/ov002_track_piece.cpp:228-251`).

**`unk_0b`.** Its only reader is `editorGridFindUndoPiece` (`ov002_editor_grid.cpp:976-1005`): with 0 it takes the
piece in the entry's own cell; with 1 it searches the shape's occupied cells, because the origin cell may be empty.
**(ROM)** `unk_0b` is 1 for exactly the 6 shapes whose grid contains a 0. A tool can show it as "has holes" and
check that equivalence.

### 2.2 Occupancy grid

`getGrid()` returns `sx × sy × sz` bytes. Cell `(i, y, z)` (i = 0..sx−1, y = 0..sy−1, z = 0..sz−1) is byte
`(y × sz + z) × sx + i`: layers bottom to top, rows along z, x fastest. Every consumer tests only "nonzero means
occupied" (`editorGridAddPiece` `:316-374`, `editorGridFindOverlap` `:718-758`, `raceTrackFillGrid`
`src/overlay2/ov002_race_track.cpp:1137-1231`). **(ROM)** Byte values 0, 1, 3 and 6 occur; 3 and 6 appear only in
four single-column shapes; no code found gives them a meaning beyond "occupied". **(ROM)** The largest grid is 168
bytes; `rotateShapeGrid`'s buffer is 0xFC bytes (`rotatedShapeGrid`, `:323`).

### 2.3 Grid units and a piece's cells

- The track grid is 20 × 20 × 20 cells (`RaceTrack::grid[20][20][20]`, indexed `[y][x][z]`, 0xFF empty,
  `src/overlay2/ov002_race_track.h:24`; the editor's grid holds slot numbers 1..126, 0 empty).
- A cell is **32 × 8 × 32** world units (fx32 32.0, 8.0, 32.0). A piece's cell is its position divided by those,
  `FX_Div` then `>> 12` (`trackPieceGetGridPos`, `ov002_track_piece.cpp:963-967`; `editorGridToCell`,
  `ov002_editor_grid.cpp:959-971`, which also rejects negative positions and cells ≥ 20).
- With the rotated sizes `sx' = sz, sz' = sx` for rotations 1 and 3 (else unchanged), a piece at cell
  (gx, gy, gz) covers **x = gx−sx'+1 .. gx, y = gy .. gy+sy−1, z = gz .. gz+sz'−1**. The rotated grid is walked
  y, then z, then x from low to high, matching 2.2's layout with the rotated sizes
  (`editorGridAddPiece` `:364-374`, `raceTrackFillGrid` `:1173-1183`).
- `editorGridFits` (`:692-714`) accepts a placement when gy + sy ≤ 20, 0 ≤ gz and gz + sz' − 1 < 20, and
  sx' − 1 ≤ gx < 20.
- **Cell origin (for overlays).** Relative to the piece position P (x = gx·32, z = gz·32; y = gy·8 plus the small
  offset of 2.5), the piece's own cell spans x ∈ [−16, +16], z ∈ [−16, +16] and y ∈ [0, 8] above gy·8; the cell
  at offset (dx, dy, dz) of 2.3's footprint (dx = i − (sx' − 1) ≤ 0, dy = y, dz = z) spans
  [32·dx − 16, 32·dx + 16] × [8·dy, 8·dy + 8] × [32·dz − 16, 32·dz + 16]. So multi-cell footprints extend toward
  −X, +Y and +Z. At rotation 0 the model origin is P (every `s_off` entry 0 is zero), so the same boxes hold around
  the model origin. This holds for every rotation: rotating the model about its origin (2.5's `MTX_RotY43`) and
  adding `s_off_NN[rot]` maps the model's rotation-0 cells onto `rotateShapeGrid`'s rotated cells, checked
  algebraically for 2.4's four formulas against the offset pattern of 2.5 (rot 1: x −32(sz−1); rot 2: x
  −32(sx−1), z +32(sz−1); rot 3: z +32(sx−1), each within one raw unit). **(ROM)** Collision bounds agree:
  `StraightGround` (1 × 1) spans x −16.16..16.16, z −15.0..15.0; `GTCurve2Ground` (2 × 2) x −46.1..16.2,
  z −14.1..48.2; `GTDiag3x2Ground` (3 × 2) x −80.2..16.2, z −15.0..47.0 (`tmds hzc info`).
- Raised pieces with pillars also mark the cells of every layer below them, from y = 0 to gy − 1, with the
  rotated grid's first layer (`editorGridAddPiece` `:340-362`, `raceTrackFillGrid`), with a Rally-only exception
  for the piece with combo parts that stops at another specific piece below (2.6).

### 2.4 Rotation (`rotateShapeGrid`)

`rotateShapeGrid(rot, shape)` (`ov002_track_piece_catalog.cpp:327-378`) writes the turned grid into the shared
`rotatedShapeGrid` buffer and returns it. With `src(i, y, z)` the source cell (2.2) and `out(i', y, z')` the output
cell in the rotated sizes (2.3):

| `rot` | Rotated sizes | `out(i', y, z')` = |
|---|---|---|
| any, when sx = 1 and sz = 1 | same | plain copy |
| 0 | sx, sz | `src(i', y, z')` |
| 1 | sz, sx | `src(sx−1−z', y, i')` |
| 2 | sx, sz | `src(sx−1−i', y, sz−1−z')` (each layer reversed) |
| 3 | sz, sx | `src(z', y, sz−1−i')` |

Other `rot` values write nothing and return the buffer's previous contents. A piece's rotation is set from 2 bits in
the packed track format, but from `(u8)(value >> 12)` without a mask in `.dcsc` tracks
(`trackLoaderLoadTrack`, `src/overlay2/ov002_track_loader.cpp:104-124`); a tool should reject rotations > 3.

### 2.5 Model placement relative to the cell

The model's translation is the piece position plus an offset chosen by the shape's **unrotated** `(sx, sz)` and
the rotation (`trackPieceUpdateTransform`, `ov002_track_piece.cpp:661-705`). There are 14 four-entry tables of fx32
vectors, `s_off_00..s_off_13` (`:116-213`), one per `(sx, sz)` pair; for `sx = sz = 1` and for any pair without a
table the offset is zero. The tables live in `.bss` and are filled by the overlay's static initializer (§3).
The values are close to whole multiples of 32 with one raw unit off in some (for example raw −131071 rather than
−131072), so they must be read, not derived. **(ROM)** Exactly one shape has an `(sx, sz)` pair without a table, and
no piece uses it.

The model's rotation is about Y by `s_unk_0212b654[rotation]`, four fx32 angles in radians for the quarter turns
0, π/2, π, 3π/2 (a `.rodata` table, `:108`, read from the ROM like §3.2's), converted to a sine/cosine index by the
inline helpers at `:59-97` (`trackPiecePlace`, `:425-456`; `trackPieceLoadModel`, `:544-586`).
`MTX_RotY43(m, s, c)` (NitroSDK `fx_mtx43.c`, `MTX_RotY43_`) writes row 0 = (c, 0, −s), row 1 = (0, 1, 0),
row 2 = (s, 0, c); with the row-vector convention of [nds-3d.md](nds-3d.md) (a point is `v × M`) a point (x, z)
becomes (x·c + z·s, −x·s + z·c): rotation 1 (π/2) maps +X to −Z and +Z to +X. The arrow marker is oriented with
`mtxBasisFromDirection(dst, pos, dir, up)` (`src/collision/matrix_math.cpp:44-51`): row 2 = normalised `dir`,
row 0 = normalise(up × row 2), row 1 = row 2 × row 0, row 3 = `pos`, with up = (0, 1, 0)
(`trackPieceUpdateMarkers`, `ov002_track_piece.cpp:882`). Position of a piece
from a `.dcsc` row: x = floor(gx × 32), y = floor(gy × 8) + 0x59A + a per-environment offset
(`pieceYOffsetByEnvironment`, `.rodata` `0x0212BD60`, 3 × fx32), z = floor(gz × 32), each through `double` `+ 0.5`
truncation (`trackLoaderLoadTrack`, `ov002_track_loader.cpp:37,119-124`); this is M4's concern and is only noted
here.

`trackPieceUpdateCentre` (`:460-501`) derives the detail-pass centre and size from the shape; it has a special
case that forces size 10 for pieces 101 and 106 on Desert practice track 1 (environment 1, difficulty 0 =
practice, track 1: `des/practice/1`; `:498-500`).

### 2.6 Raised pieces and pillars

- **Raised** means: position y > fx32 1.0 **and** the piece has a `name2` (`trackPieceSetPosition`,
  `ov002_track_piece.cpp:330`). Since ground pieces sit at y = 0x59A plus a small per-environment offset (2.5),
  "raised" is "grid y ≥ 1 and has name2".
- Pillars exist only when the catalog piece has combo parts (`hasCombo` in `trackPieceSetPosition`, `:374-383`). For grid y in 1..15, one
  `TrackPiece` of combo part i is stacked for each set bit i of y (heights 1, 2, 4, 8 cells, `s_unk_0212b64c`),
  from the ground up, each at y = base × 8.0 + 0x59A (`trackPieceCreatePillars`, `:737-795`). A Rally-only special
  case (piece 45 standing on piece 57) shortens the stack (`:744-779`).
- **(ROM)** Only Rally has combo parts (27 pieces).

## 3. Reading the code-only tables from the user's ROM

### 3.1 Overlay 2

All the code-only tables are in ARM9 overlay 2. **(ROM)** Its overlay-table entry ([nds-rom.md](nds-rom.md) §5):
RAM `0x020FFE00`, size 189 504 (0x2E440), BSS 0x540, static initializers `0x0212C718..0x0212C73C`, file id 2,
flags word 0. Its FAT entry starts at ROM offset `0x000F1E00`; the file is exactly 189 504 bytes; SHA-1 of the
overlay file `2fc6ea210190f8222cb01a47168ce218e0fc1ace`.

**Compression.** Bit 24 of the flags word is clear and the file size equals the RAM size, so overlay 2 is
**stored uncompressed**: RAM address A is file byte `A − 0x020FFE00`, ROM offset `0xF1E00 + (A − 0x020FFE00)`. No
BLZ ("backward LZ") decoder is needed for the supported ROM, and none is specified here (the SDK's decompressor is
not in the decompilation). **A reader must check, and refuse otherwise:** flags bit 24 clear; `ram_addr ==
0x020FFE00`; `ram_size == 0x2E440` and the FAT length of the overlay's file equal to `ram_size`; the overlay's
static-initializer range contains `0x0212C718`; the file's SHA-1 equals the one above.

Pin both the ROM SHA-1 (already checked by `tmds_core::rom`) and the overlay file's SHA-1 above, so a mismatch is
reported precisely.

### 3.2 What has to be read, and how it is stored

| Table | Storage | Function(s) to read |
|---|---|---|
| Shape id, sx, sy, sz, unk_0b | ARM constructor per shape: `mov` immediates stored with `str`/`strb` into the object | `TrackPieceShapeN::TrackPieceShapeN` |
| Which grid belongs to shape N | the shape's vtable → `getGrid`: `ldr r0, [pc]`; `bx lr`; literal word = grid address | `TrackPieceShapeN::getGrid` |
| Grid bytes | plain bytes in `.rodata` `0x0212B7D0..0x0212BD60` | none (read `sx·sy·sz` bytes at the address) |
| Model offsets `s_off_00..13` | `.bss` `0x0212E248..0x0212E4E8`, zero in the file, written by `__sinit_ov002_track_piece` | the static initializer |
| Roles | compare chains; `IsCheckpoint` also a jump table | `trackPieceIsStart/IsFinish/IsMultilap/IsCheckpoint` |
| Rotation angles, pillar heights, draw orders, "no cull" ids | plain `.rodata` arrays `s_unk_0212b654` (4 × fx32), `s_unk_0212b664` (4 × fx32, the arrow's turn), `s_unk_0212b64c` (4 × u8), `s_unk_0212b650` (4 × u8), `s_unk_0212b674` (3 × 6 u8) | none |

### 3.3 Recommended route: a whitelisted ARM interpreter

Decoding the immediates by pattern-matching is possible for the constructors but brittle: register allocation
differs between constructors (shape 0 stores one register three times), the static initializer mixes `mov` with
rotated immediates, literal-pool loads and `rsb` negation, and `trackPieceIsCheckpoint` compiles to a binary search
plus a jump table. **Recommended: run each function with a tiny ARM (A32) interpreter that implements only the
instruction forms these functions use, against fake objects, and fail on anything else.** All of these functions
are ARM, none Thumb (`kind:function(arm,...)` in `dsd-config/arm9/overlays/ov002/symbols.txt`).

Instruction forms needed (checked: these and nothing else occur in the 58 constructors, 58 `getGrid`, the four
predicates and the static initializer):

| Form | Where |
|---|---|
| `MOV`/`MOV<cond>` Rd, #imm (8-bit rotated immediate) | everywhere |
| `LDR` Rd, [PC, #±imm12] (literal pool, word) | everywhere: vtable pointers, grid address, `raceSetup` address, large constants |
| `LDR` Rd, [Rn, #imm12] (word) | predicates: piece id at [r0], `raceSetup` pointer, environment at +0x20 |
| `STR` / `STRB` Rd, [Rn, #imm12] | constructors (object fields), static initializer (`.bss` tables) |
| `CMP` Rn, #imm | predicates |
| `B<cond>` (no link) | predicates |
| `BX<cond> LR` | function return |
| `SUB` Rd, Rn, #imm; `RSB` Rd, Rn, #imm; `ADD` Rd, Rn, #imm | predicates (`sub`), static initializer (`rsb` negation, `sub/add sp`) |
| `ADD<cond> PC, PC, Rm, LSL #2` | `trackPieceIsCheckpoint`'s jump table |
| `STMDB SP!, {...}` / `LDMIA SP!, {...}` (push/pop; the pop loads PC and is the return) | static initializer |

**Interpreter invariants (normative).** All must hold or extraction fails; there is no fallback:
- **Conditions**: exactly AL, EQ, NE, LS, GE, LT, GT occur and are implemented; every other condition code, and
  `cond = 0xF`, is rejected. Encoding checks apply whether or not the condition passes. A conditional instruction
  before any `CMP` is an error (flags undefined).
- **`CMP Rn, #imm`** sets the ARM CPSR flags exactly: N = bit 31 of `Rn − imm`, Z = result zero, **C = `Rn ≥ imm`
  unsigned** (ARM's non-inverted borrow), **V = signed overflow** of `Rn − imm` (`((Rn ^ imm) & (Rn ^ result)) >>
  31`). LS (`!C || Z`) is what `trackPieceIsCheckpoint`'s `ADDLS PC, PC, Rm, LSL #2` depends on (an unsigned range
  check of `id − 112` against 17); GT/GE/LT use N, V and Z (`GT = !Z && N == V`, `GE = N == V`, `LT = N != V`).
  `CMP` with a register operand, a nonzero Rd field or Rn = PC is rejected.
- **Data processing**: `MOV Rd, #imm` and `ADD`/`SUB`/`RSB Rd, Rn, #imm` only, with rotated 8-bit immediates;
  **`S = 1` is rejected** on all four; Rd = PC is rejected; Rn = PC is rejected; SP may be written only by
  `ADD`/`SUB SP, SP, #imm`. The only register-operand form is `ADD<cond> PC, PC, Rm, LSL #2` exactly (no other
  shift, no register-specified shift); its target must lie inside the function.
- **Loads and stores**: `LDR` (word), `STR`, `STRB`, immediate offset ±imm12, pre-indexed. **Reject `P = 0`
  (post-indexed), `W = 1` (writeback), `I = 1` (register offset)**, `LDRB`, loads into PC or SP, stores of PC and
  stores with base PC. Base PC (read as the instruction + 8) must address an aligned word inside the function's own
  range (its literal pool). Every other access must hit a region the caller declared, aligned to its size; loads
  from a writable region must read bytes the function wrote.
- **Branches**: `B<cond>` only (**`L = 1`, i.e. `BL`, is rejected**); execution must stay inside the function's
  byte range (start and size from 3.4). **`BX` to any register but LR is rejected.**
- **Push/pop**: `STMDB SP!, {list}` without SP or PC, and `LDMIA SP!, {list}` with PC; nothing else.
- **Termination**: LR starts as an out-of-range sentinel (outside every function and region). A call ends only by
  returning to it, via a taken `BX<cond> LR` or an `LDMIA SP!, {…, PC}`; a return to anything else is an error. At
  the return **SP must equal its start value** and r4-r11 their entry values. r0-r3 hold the arguments (or are
  undefined), r4-r12 and LR hold caller values that may be pushed and popped but not computed with; reading an
  undefined register is an error.
- A step limit of 10 000 instructions (the longest run, the initializer, is 242 straight-line instructions).

Procedures:
- **Shape N**: r0 = a 12-byte fake object **poison-filled** (0xA5); run the constructor. Require **r0 preserved**
  (the constructor returns `this`), **all 12 bytes written**, id (+4) = N, **`unk_0b` (+0xB) ∈ {0, 1}**, the final
  vtable pointer (+0) = vtable(N) + 8 and the word there = getGrid(N)'s address. Run getGrid(N) (no inputs, no
  memory); its r0 must equal the grid column of 3.4 and lie in `.rodata` `0x0212B7D0..0x0212BD60` with
  `sx·sy·sz` (1..0xFC) bytes, and no two grids may overlap. Read the bytes there.
- **Predicate P, environment e, id k**: the literal pool holds `raceSetup`'s address (ARM9 `.bss` `0x020FFC58`);
  declare 4 read-only bytes there holding a pointer to a fake `RaceSetup`, and only that object's 4 bytes at +0x20
  (= e); r0 = a fake `TrackPiece` whose word at +0 is k (4 read-only bytes). No stack. The result r0 must be 0
  or 1. Run for e = 0, 1, 2 and k = 0..255 (ids are `u8` in the catalog), plus k = −1 (the editor's arrow) and
  r0 = 0, which must both return 0.
- **Model offsets**: the first word of the overlay's static-initializer table (`0x0212C718`) must equal the
  initializer's address. Declare exactly `.bss` `0x0212E248..0x0212E4E8` as writable (poison-filled) and a 256-byte
  stack; set SP; run the initializer; **all 672 bytes must be written** (a write outside the range hits no region
  and fails); read the 14 tables (4 × 3 × s32 each) at the addresses in 3.4.

Implemented in tmds-core `arm` (interpreter) and `pieces::code` (procedures, address tables). On the supported ROM
all 58 shapes, the four predicates over 3 × 258 inputs plus NULL, and the 14 offset tables extract under these
invariants, and reproduce this document's census (`crates/tmds-core/tests/pieces_corpus.rs`); the oracle compares
them with the decompilation's source values (`docs/oracle.md`). Robustness tests build synthetic overlays in-test
with each forbidden form (`crates/tmds-core/tests/arm_robustness.rs`).

### 3.4 Addresses (from `dsd-config/arm9/overlays/ov002/symbols.txt`)

Regular layouts (verified for all 58): `getGrid` of shape N at `0x021286A8 + 12·N` (12 bytes each: `ldr`, `bx lr`,
literal); vtable of shape N at `0x0212DD60 + 12·(57 − N)` (words: 0, 0, getGrid; an object points at +8).
Constructors and grids, per shape (ctor size in bytes):

| N | ctor | size | grid | N | ctor | size | grid |
|---|---|---|---|---|---|---|---|
| 0 | 0x02128490 | 0x38 | 0x0212B7D0 | 1 | 0x0212840C | 0x3C | 0x0212B7D4 |
| 2 | 0x021283D0 | 0x3C | 0x0212B7F0 | 3 | 0x02128390 | 0x40 | 0x0212B8C0 |
| 4 | 0x02128350 | 0x40 | 0x0212B848 | 5 | 0x02128310 | 0x40 | 0x0212BA10 |
| 6 | 0x021282D0 | 0x40 | 0x0212B9B8 | 7 | 0x0212828C | 0x44 | 0x0212B86C |
| 8 | 0x02128244 | 0x48 | 0x0212B8F0 | 9 | 0x021281FC | 0x48 | 0x0212BA30 |
| 10 | 0x021281C0 | 0x3C | 0x0212B81C | 11 | 0x02128180 | 0x40 | 0x0212B7EC |
| 12 | 0x02128140 | 0x40 | 0x0212B878 | 13 | 0x021280FC | 0x44 | 0x0212B80C |
| 14 | 0x021280B8 | 0x44 | 0x0212B854 | 15 | 0x02128074 | 0x44 | 0x0212BBC0 |
| 16 | 0x02128030 | 0x44 | 0x0212B970 | 17 | 0x02127FEC | 0x44 | 0x0212BB84 |
| 18 | 0x02127FA8 | 0x44 | 0x0212B988 | 19 | 0x02127F64 | 0x44 | 0x0212B7FC |
| 20 | 0x02127F24 | 0x40 | 0x0212B7E0 | 21 | 0x02127EE4 | 0x40 | 0x0212B7E8 |
| 22 | 0x02127EA4 | 0x40 | 0x0212B92C | 23 | 0x02127E64 | 0x40 | 0x0212B7E4 |
| 24 | 0x02127E24 | 0x40 | 0x0212B918 | 25 | 0x02127DE4 | 0x40 | 0x0212B8A8 |
| 26 | 0x02127DA4 | 0x40 | 0x0212B8B4 | 27 | 0x02127D64 | 0x40 | 0x0212BB18 |
| 28 | 0x02127D20 | 0x44 | 0x0212B814 | 29 | 0x02127CE0 | 0x40 | 0x0212B9F0 |
| 30 | 0x02127C98 | 0x48 | 0x0212B940 | 31 | 0x02127C50 | 0x48 | 0x0212B958 |
| 32 | 0x02127C10 | 0x40 | 0x0212B860 | 33 | 0x02127BD0 | 0x40 | 0x0212B83C |
| 34 | 0x02127B90 | 0x40 | 0x0212B7F4 | 35 | 0x02127B50 | 0x40 | 0x0212B824 |
| 36 | 0x02127B0C | 0x44 | 0x0212B904 | 37 | 0x02127AD0 | 0x3C | 0x0212B9D4 |
| 38 | 0x02127A90 | 0x40 | 0x0212BA70 | 39 | 0x02127A4C | 0x44 | 0x0212B834 |
| 40 | 0x02127A08 | 0x44 | 0x0212B89C | 41 | 0x021279C8 | 0x40 | 0x0212BA94 |
| 42 | 0x02127988 | 0x40 | 0x0212BC4C | 43 | 0x02127940 | 0x48 | 0x0212B890 |
| 44 | 0x021278F4 | 0x4C | 0x0212BCB8 | 45 | 0x021278B0 | 0x44 | 0x0212B804 |
| 46 | 0x0212786C | 0x44 | 0x0212B82C | 47 | 0x0212782C | 0x40 | 0x0212BB4C |
| 48 | 0x021277EC | 0x40 | 0x0212B8E0 | 49 | 0x021277AC | 0x40 | 0x0212BA50 |
| 50 | 0x02127768 | 0x44 | 0x0212BAB8 | 51 | 0x02127724 | 0x44 | 0x0212BAE8 |
| 52 | 0x021276E4 | 0x40 | 0x0212BC04 | 53 | 0x021276A0 | 0x44 | 0x0212B8D0 |
| 54 | 0x0212765C | 0x44 | 0x0212B884 | 55 | 0x02127618 | 0x44 | 0x0212B9A0 |
| 56 | 0x021275D8 | 0x40 | 0x0212B7D8 | 57 | 0x02127598 | 0x40 | 0x0212B7DC |

The grid column is what `getGrid` must return; the reader takes the address from `getGrid` and checks it against
this column (and that all 58 grids lie in `.rodata` without overlapping).

| Function / data | Address | Size | Inputs |
|---|---|---|---|
| `trackPieceIsCheckpoint` | 0x02106A20 | 0x1A0 | r0 = piece; `raceSetup->environment` |
| `trackPieceIsMultilap` | 0x02106BC0 | 0x74 | same |
| `trackPieceIsFinish` | 0x02106C34 | 0x5C | same |
| `trackPieceIsStart` | 0x02106C90 | 0x5C | same |
| `raceSetup` (ARM9 `.bss`, pointer) | 0x020FFC58 | 4 | `RaceSetup::environment` at +0x20 (`src/race/race_setup.h:41`) |
| `__sinit_ov002_track_piece` | 0x0212BD6C | 0x4C0 | none |
| `s_off_12, 06, 05, 04, 07, 13, 08, 09, 00, 01, 10, 02, 03, 11` | 0x0212E248 + 0x30·k in that order | 0x30 each | |
| `s_unk_0212b64c` / `b650` / `b654` / `b664` / `b674` | 0x0212B64C / 0x0212B650 / 0x0212B654 / 0x0212B664 / 0x0212B674 | 4 / 4 / 16 / 16 / 18 | |

`s_off_NN` is used for `(sx, sz)`: 00 (1,2), 01 (1,3), 02 (1,6), 03 (2,1), 04 (2,2), 05 (2,3), 08 (3,1), 07 (3,2),
06 (3,3), 09 (4,2), 10 (4,3), 11 (4,4), 12 (5,5), 13 (7,4) (`trackPieceUpdateTransform`, `:661-705`).

### 3.5 Verification (L2) and risks

- **Against the game's code** (`docs/oracle.md`): build `ov002_track_piece_catalog.cpp`'s shapes and
  `rotateShapeGrid`, and the four predicates, for the host, with a shim `raceSetup`; compare sizes, grids, rotated
  grids for all 4 rotations, and predicates over e × k with the ROM extraction. The source holds the values as
  literals, so this checks the extraction route itself.
- **Against the ROM's own code under Unicorn** (optional `unicorn` feature): run the same functions under Unicorn
  and compare with the interpreter; this checks the interpreter, not the data.
- **Data cross-check**: the `TPV_` names (1.8) give every shape's sizes independently. **(ROM)** All 58 agree in all
  three environments.
- Risks: (1) the interpreter could share a mistake with a hand reading of the instructions; the oracle comparison
  covers that. (2) The route is pinned to one ROM; any other image must be refused before extraction, not
  "best-effort" decoded. (3) The predicates read the environment from a global, so their meaning is "in
  environment e"; a tool must evaluate per environment.

Alternatives considered: matching each function's bytes against fixed patterns (works for the constructors and
`getGrid`, fragile for the initializer and the checkpoint jump table); carrying the values in Rust (forbidden by
the no-game-content rule).

## 4. Models and collision

### 4.1 Model path

`trackPieceSetPosition` (`ov002_track_piece.cpp:304-384`) builds `modelPath = "Tracks/" + <Env> + "/" + name`:

- not raised (2.6): `name1`, or `name2` when there is no `name1`;
- raised, `name2` equal (case-insensitively, `stricmp`) to `balloon` or `zeppelin`: that word plus `""`, `"F"` or
  `"FB"` by `TrackScene::balloonVariant` 0 / 1 / 2 (`:339-357`);
- raised otherwise: `name2`.

A piece with neither `name1` nor `name2` would build its path from NULL (`std::string(NULL)`); a decoder must
reject it (**(ROM)** none).

The model file is `graphics/<modelPath>.nsbmd` ([nsbmd.md](nsbmd.md), `Model::load`). Track-piece models carry no
TEX0 of their own: their textures resolve against **`Graphics/Tracks/<Env>/textureBatch.nsbmd`**, which the game
preloads and keeps before any piece model is drawn (`trackSceneLoad`, `src/overlay2/ov002_track_scene.cpp:279`;
`ShopBlockListScreen::enter`, `src/menus/shop_block_list_screen.cpp:208-211`), so a viewer must load it into the
model's load context (texture resolution: [nsbmd.md](nsbmd.md)). If
`<modelPath>_low` exists it is loaded as the low-detail model (`:362-368`). The editor's arrow uses
`Tracks/<Env>/TestArrow` (`:321`). `trackLoaderAddPieceFiles` (`ov002_track_loader.cpp:318-347`) lists model files
for Download Play with the same ground/raised choice, using "grid y < 1" for "not raised" (`:322`), but it appends
`name2` **verbatim** (`:329`): no `balloon`/`zeppelin` suffixing by `balloonVariant`, so for those two pieces it
lists `<dir>balloon.nsbmd` / `<dir>zeppelin.nsbmd` (as spelled in the chunk) whatever variant the race loads. It adds
`<dir><name>_low.nsbmd` when `Graphics/<dir><name>_low.nsbmd` exists (`:335-339`), and recurses into the combo parts with
y = 0 (`:342-346`).

The shop preview uses `Tracks/<Env>/<name>` with `name2` when non-empty, else `name1`, regardless of height
(`ShopBlockListScreen::readLayoutFolder`, `shop_block_list_screen.cpp:332-363`, `loadBlockModel` `:249-276`).

### 4.2 Collision name and `_dup`

`trackPieceSetDupCollision(piece, n)` (`:590-608`) names the collision mesh `"<modelPath><n>_dup"` and
`raceTrackFillGrid` (`ov002_race_track.cpp:1137-1231`) gives n = 0 to a piece whose id occurs once, and otherwise
the lowest n (0..8) not used by a same-id piece within one cell on the same grid layer
(`raceTrackFindNeighboursOfKind`, `:1391-1430`). `CollisionMesh::load` drops the last five characters (`<digit>_dup`)
of a name ending in `_dup` before building the path (`src/collision/collision_mesh.cpp:313-323`). So **every
variant loads the same file `graphics/Tracks/<Env>/<name>.hzc`**; the suffix only makes the resource table keep a
separate mesh object per variant, because each piece transforms its mesh's vertices in place
(`transformFromOriginal`, `:372-386`). **(ROM)** There are no `*_dup.hzc` files (the inventory's claim that such
files exist is wrong). The raised/balloon model name decides the collision file too, since `modelPath` is used.

### 4.3 What the ROM has

**(ROM)** For every catalog piece of every environment the ground model, every raised variant (including the six
balloon/zeppelin variants) and the matching `.hzc` exist. `_low` models exist for 361 of 402 ground models and
238 of 240 raised variants. 210 `.hzc` and 243 non-`_low` `.nsbmd` files under `Graphics/Tracks` are named by no
layout piece (other users, if any, are outside this spec).

## 5. Roles, markers, triggers

### 5.1 Roles

The roles come only from the four predicates (§3); the environment is the current race's
(`raceSetup->environment`), not the catalog's. They decide:

- **Markers**: `trackPieceUpdateMarkers` (`ov002_track_piece.cpp:840-960`) gives a piece with any role an arrow and
  an arch model `Tracks/<Env>/Arrow<Role>` and `.../Arch<Role>`, Role chosen in the order Start, Finish, Multilap,
  Checkpoint; only while `showPieceMarkers` is set (the editor).
- **Counting**: starts are pieces that are start or multilap; finishes are finish or multilap
  (`raceTrackCountStarts`, `raceTrackCountFinishes`, `ov002_race_track.cpp:1241-1261`).
- **Triggers**: each checkpoint piece gets a `"cp<n>"` trigger numbered in piece order; finish and multilap pieces
  get a `"finish"` trigger (`raceTrackMakeCheckpoints` `:1283-1350`, `raceTrackMakeFinishLines` `:1266-1272`). If
  the start piece is a multilap piece it takes the next checkpoint number.

**(ROM)** Predicate sizes (ids for which the predicate is true): Start 1 / 1 / 4 (Stadium / Desert / Rally),
Finish 1 / 1 / 4, Multilap 1 / 1 / 2, Checkpoint 15 / 4 / 5. Two of Stadium's 15 checkpoint ids are not catalog
pieces; every other role id is.

### 5.2 Marker placement

Arrow: oriented along `direction` turned by `s_unk_0212b664[rotation]` (`.rodata`), placed at the piece position
plus `groundOffset` or `raisedOffset` turned by the model matrix. Arch: turned by the model rotation, same offset.
Stadium piece 129 overrides both with a fixed tilt of 0x1922 radians about −X and +8.0 on z (`:896-901,945-950`).

### 5.3 Trigger boxes

Both triggers start from the model matrix with its translation (`raceTrackMakeCheckpoints`, `:1283-1350`;
`raceTrackMakeFinishLine`, `:1354-1386`):

1. Stadium piece 0x81 (checkpoint only): the rotation is replaced by the same fixed tilt as 5.2.
2. Row 0 is scaled by `triggerScaleX`, row 1 by `triggerScaleY` (`FX_Mul`).
3. v = (0, 0, `triggerOffsetZ`) times the 3×3 part. Translation x += v.x, y += `triggerOffsetY`; z += v.z for the
   finish line, but **z += `triggerOffsetZ` unrotated for checkpoints** (`:1337` vs `:1380`).

`TriggerPlane::setFromMatrix` (`src/collision/trigger_plane.cpp:73-99`) turns that matrix into a plane through the
translation with normal row 2; `crossedInside` (`:39-63`) fires when a point changes side within a radius and lies
within ±0.55 on the matrix's local x and y. So a viewer draws the trigger as a rectangle of 1.1·|row 0| by
1.1·|row 1| in the plane spanned by rows 0 and 1, centred on the translation. **(ROM)** Trigger values over the 38
marker entries, after the defaults of 1.4 for short entries: offset Z about −7.0..12.0 (the minimum is raw
−28671, the chunk compiler's −7·4096 + 1), offset Y 0..16.0 (the 16.0 is Stadium checkpoint 0x80), scale X
16.0..32.0, scale Y 8.0..24.0 (the explicit values are 8.0..20.0, spec Phase A; 24.0 is the default).

## 6. Shop and unlocks

### 6.1 `Scripts/config/BlockShop`

`loadBlockShop` (`src/io/progression.cpp:486-513`) walks global `BlockShop` in `lua_next` order. Each row:

| Position | Type | Field (`BlockShopEntry`, `src/io/save_tables.h:64-74`) | Rule |
|---|---|---|---|
| `[1]` | string | `pieceId` (u8) | `strtod` (1.3.1) |
| `[2]` | number | `price` (s16) | `>> 12` |
| `[3]` | number | environment list (0, 1, 2) | `>> 12`; chooses `blocks[env]` |
| `[4]` | number | `unk_02` (u8) | `>> 12`; not read elsewhere |
| `[5]` | string | `name`: a **text key** (§7) | copied |
| `[6]` | number | `modelScale` | `>> 12`, thousandths |
| `[7]` | number | `offsetZ` | `>> 12`, thousandths |
| `[8]` | number | `offsetY` | `>> 12`, thousandths |
| `[9]` | number | `offsetX` | `>> 12`, thousandths |

Rows are appended to `blocks[env][blockCounts[env]++]` with no bound check against 64 (`:510-511`). **The shop list
of an environment is the rows of that environment in walk order; a block's lock bit is its position in that list.**

`loadBlockModel` (`src/menus/shop_block_list_screen.cpp:249-276`) converts each thousandths value v to fx32 as
`(int)((double)(v << 12) + 0.5) / 1000` (C `int` truncation, then integer division toward zero), so for negative
v the result is not exactly `v × 4096 / 1000` (for example v = −2500 gives −10239, not −10240). The preview model
is scaled uniformly and offset by (offsetX, offsetY, offsetZ) turned with the preview's spin (`updateBlockModel`,
`:289-315`).

**(ROM)** 106 rows (Stadium 45, Desert 34, Rally 27); all 9 fields present and of the types above; `[4]` always 0;
prices 10..100; scale 20..180; negative offsets stored as raw `−(N × 4096) + 1`, which `>> 12` floors back to −N.
No row names a piece missing from its environment's catalog; no id repeats within an environment.

### 6.2 Locks

- `ShopLocks::blockLocks[3][64]` (u8, 1 = locked), 192 bits in the save in environment-major order
  (`ShopLocks::load`, `src/io/shop_locks.cpp:32-45`); reset to all 1 (`:18-30`).
- `getBlockShopEntry(env, i)` sets `owned = !blockLocks[env][i]` (`src/io/progression.cpp:352-356`).
- `isBlockLocked(env, pieceId)` (`:360-370`): 0 when the "blocks" cheat bit (4) is set; else the lock bit of the
  **first** shop entry of that environment with that piece id; **0 for a piece not in the shop** (always
  available). The editor shows a lock icon and refuses locked pieces (`ov002_editor_ui.cpp:1330`).
- A viewer that has a save shows "owned / locked"; without a save, "in shop (price) / always available".

## 7. Display names

- **Shop pieces**: `name` is looked up as a text key, as the chunk's raw bytes (a tool must not re-encode it, e.g.
  as UTF-8, before the lookup; tmds-core keeps them as `ShopEntry::key`) (`addShopItem`, `src/overlay3/shop_lists_base.cpp:105-148`,
  builds a `FrontEndMenuItem` whose `const char*` constructor calls `textTableGetText(textTableFindId(name))`,
  `src/overlay3/front_end_menu_screen.cpp:49-52,67-69`). See [strings.md](strings.md). **(ROM)** All 106 keys exist
  in the FrontEnd part. Keys have the form `<ENV>_<TP name>`, and each equals `<ENV>_` + the piece's `TP_` global
  (1.8), case-insensitively.
- **Other pieces**: the game shows no name (the editor shows icons, 1.7).
- **Recommendation for the viewer**: the shop text in the chosen language when the piece is in the shop; else the
  piece's `TP_` global name without the prefix, marked as a chunk name; else (Rally `PillarList` parts) the model
  name. Shapes: `TPV_` name.

## 8. Census (ROM)

| | Stadium | Desert | Rally |
|---|---|---|---|
| Catalog pieces | 124 | 104 | 174 (86 in `TopFolder`, 88 in `PillarList`) |
| Id range | 1..202 | 1..107 | 1..215 |
| Editor folders (incl. `TopFolder`) | 54 | 46 | 42 |
| Shapes used | 23 | 23 | 35 |
| Pieces with combo parts | 0 | 0 | 27 |
| Pieces with name2 | 120 | 77 | 39 |
| balloon / zeppelin | 1 zeppelin | 0 | 1 balloon |
| Missing model or `.hzc` | 0 | 0 | 0 |
| Ground `_low` present | 124 / 124 | 98 / 104 | 139 / 174 |
| Marker entries in `PieceData` | 16 | 7 | 15 |
| Shop entries | 45 | 34 | 27 |
| Pieces not in the shop | 79 | 70 | 147 |
| Price range | 25..100 | 25..100 | 10..100 |
| Distinct piece ids used by built-in tracks | 117 | 91 | 82 |

Across environments 55 of the 58 shapes are used; three are never used. All ids used by the 123 `Track` tables
exist in their environment's catalog. Scripts: `scripts/` in the scratch folder of this phase (not in the repo).
Every number in this table, and the census statements marked **(ROM)** in §1-§6, are asserted by
`crates/tmds-core/tests/pieces_corpus.rs` (Phase B).

**Decoder limits (tmds-core `pieces`, fail closed above them; ROM maxima in brackets):** folder nesting 8 below
`TopFolder` [3]; folder walks per environment and reader 512 [54]; folder entries visited 4096 [215]; fields per
entry table 32, integer keys `[1]..[32]` only [14]; string fields 96 bytes [40]; shop entries per environment 64
(the save's lock bits) [45]; editor slots 0..9 [0..4]. Interpreter: 10 000 steps [242].

## 9. Open questions

1. **`strtod`.** The hex reading of ids is inferred (1.3.1); MSL's `__strtold` is binary-only. Confirm by running
   the ROM's `strtod` under Unicorn on the ROM's id strings and edge cases (spaces, `0X`, 8+ digits), or accept the
   inference: the alternative reading makes the game unplayable.
2. **Grid bytes 3 and 6.** No consumer found distinguishes them from 1 (2.2). If one exists (e.g. in the road
   painter, `roadPieceJoins`/`defaultRoadPieceIds` at `0x0212B688`/`0x0212B698`), the viewer should show them.
3. **Special-case ids in code.** Besides the role predicates, code compares fixed ids: Stadium 129 / 0x81
   (marker and trigger tilt), Desert 101 and 106 (detail size on one track), Rally 45 and 57 (pillar stop), and the
   per-environment "no cull" list `s_unk_0212b674`. This spec names the single ids as behaviour; if the lead
   prefers, they can be read from the ROM like the predicates (the immediates are `cmp` operands in the same
   functions).
4. **Editor order** (1.1) is read from `InGameMode::enter`, not traced. It matters only for the editor UI's
   `""`-name2 bug, which would change models if the editor's reader ran first.
5. **Puzzle layouts.** `Scenes/puz/<difficulty>/<n>-Layout.dcsc` (15 files) only supply folder trees and stock; not
   censused here.
6. **Download Play `_dup` names.** `trackLoaderListFiles` lists `"<dir><name1><n>_dup.hzc"` files
   (`ov002_track_loader.cpp:182`) that do not exist; how the file transfer resolves them was not checked.
