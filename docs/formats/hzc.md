# Collision mesh `.hzc`

Status: spec for M3, written 2026-12-22 from the decompilation; spec gate passed with fixes (applied 2026-12-22).
Implemented by tmds-core `hzc`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are
the anchor; line numbers are as of 2026-12-22. **(ROM)** marks a fact observed on the supported ROM's 771 files
(SHA-1 `cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code. Everything else is read from the code. All
multi-byte values are little-endian (the DS is little-endian and the loader reads them into native types with no
swapping).

## 1. How the game finds a file

- `CollisionMeshTable::create(name)` (`src/collision/collision_mesh.cpp:41-51`) makes a `CollisionMesh` and calls
  `CollisionMesh::load(name)`; the mesh counts as loaded only if `load` returns TRUE.
- `CollisionMesh::load` (`:313-358`): if the name ends in `"_dup"` it drops the last **five** characters (a single
  digit and `_dup`); the path is `"graphics/" + name + ".hzc"` (`:314-323`), opened through the game's file system
  (`FileSystem::open`, `src/io/file_system.cpp:101`; the VFS, case-insensitive, [vfs.md](vfs.md)). Track pieces ask
  for `"Tracks/<Env>/<model><n>_dup"`, so the file is `graphics/Tracks/<Env>/<model>.hzc`; the `_dup` suffix only
  gives each variant its own resource object ([track-pieces.md](track-pieces.md) 4.2). **(ROM)** There are no
  `*_dup.hzc` files.
- **(ROM)** 771 files, all under `Graphics/Tracks/{sta,des,ral}/` (252, 251, 268).

## 2. Layout

Read in this order by `CollisionMesh::load` (`:327-351`) and `CollisionMesh::loadMaterials` (`:415-445`):

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | `magic` u16 | must be `0x010C`, else load fails (`:327`) |
| 2 | 2 | `nVerts` u16 | |
| 4 | 2 | `nTris` u16 | |
| 6 | 2 | `nMats` u16 | |
| 8 | 12 × nVerts | `vertices[nVerts]`: 3 × s32 fx32 (x, y, z) | `CollisionVertex`, `src/collision/collision_mesh.h:54-68` |
| … | 6 × nTris | `triangles[nTris]`: 3 × u16 vertex indices (v0, v1, v2) | `CollisionTriangle`, `collision_mesh.h:44-48`, 6 bytes, no padding |
| … | 4 | `nCells` s32 | (`:334-335`) |
| | | **if nCells ≠ 0** (`:336-350`): | |
| … | 2 × nCells | `cells[nCells]` u16: first link of the cell, `0xFFFF` = empty | |
| … | 12 | `dims[3]` u32: cell counts x, y, z | |
| … | 12 | `gridMin` 3 × s32 fx32: grid origin | |
| … | 12 | `gridSize` 3 × s32 fx32: grid extent | |
| … | 4 | `nLinks` u32 | |
| … | 4 × nLinks | `links[nLinks]`: u16 `triangle`, u16 `next` (`0xFFFF` = end) | `GridCellLink`, `collision_mesh.h:72-75` |
| | | **if nMats ≠ 0** (`loadMaterials`, `:416-441`): | |
| … | 2 × nTris | `triangleSurfaces[nTris]` s16 | §5 |
| … | per material | u16 `nameLen`, `nameLen` bytes name (no NUL), u16 `valuesLen`, `valuesLen` bytes value string (no NUL) | §6 |

Nothing follows. **(ROM)** All 771 files end exactly after the last field: **zero trailing bytes**, every file has a
grid, `nCells = dims[0]·dims[1]·dims[2]` in every file.

### 2.1 What the loader checks, and what a decoder must check

The loader trusts the file more than a tool may:

| Point | Game | Decoder rule |
|---|---|---|
| header | read must return nonzero, magic `0x010C` | same; error otherwise |
| vertices, triangles | each read must return nonzero (`FileStream::read` returns the byte count, `src/io/file_stream.h:21`), so `nVerts = 0` or `nTris = 0` makes load fail | reject 0 counts (the game would have no collision) |
| triangle indices | not checked | each index < nVerts |
| `nCells` | read unchecked; not compared with `dims`; a negative value is used as an allocation size | require 0 or `dims` product, and every count bounded by the remaining bytes before allocating |
| cells, links | not checked | every non-empty cell and `next` < nLinks; every `triangle` < nTris; **each link in the chain of exactly one cell**: chains that share links could unfold 256 KB to gigabytes |
| materials | the surfaces read must succeed or **all** materials are skipped (`:418`); name/value reads unchecked | lengths within the file |
| end of file | not checked | zero trailing bytes (L1) |

When `nMats = 0` the file ends after the grid; `triangleSurfaces` stays empty.

## 3. Derived data the game computes at load

- **Normals** (`CollisionMesh::computeNormals`, `:706-731`): per triangle, `cross(v1 − v0, v2 − v0)` (NitroSDK
  `VEC_CrossProduct`) kept as `faceNormals`; normalized (`VEC_Normalize`) and stored as three s16 in `normals`; a zero
  cross product gives (0, 0, 1.0). The triangle's normal therefore points along `cross(v1 − v0, v2 − v0)`; a viewer
  should use that order for facing. Normals are recomputed after a piece transforms the mesh (`recomputeNormals`, `:388-413`).
- **Grid scales** (`initCollisionGrid`, `src/collision/collision_grid.cpp:12-30`): `cellSize = FX_Div(size,
  dims << 12)`, `cellsPerUnit = FX_DivFx64c(dims << 12, size)`, `unitsPerCell = FX_InvFx64c(cellsPerUnit >> 20)` per
  axis. These are for queries; a viewer needs only `gridMin`, `gridSize`, `dims`.

## 4. The grid (acceleration structure)

- **Cell index** of (x, y, z) is `x + y·dims[0] + z·dims[0]·dims[1]` (`addTriangleToCell` `:658-672`,
  `collectCellTriangles` `:675-704`, `collisionMeshQueryBox` `:751-889`).
- A cell's triangles are the chain `cells[c]`, `links[k].next`, … until `0xFFFF`; each link names one triangle.
- Grid coordinates are the mesh's own (file) coordinates. When a piece transforms its mesh into the world
  (`transformFromOriginal`, `:372-386`), queries take their points back through the inverse matrix
  (`queryTransform`), so the stored grid stays valid (`queryTrianglesAlongSegment` `:56-113`, `collisionMeshQueryBox`).
- **How the game builds a grid** (`buildGrid`, `:558-653`, used by `createGrid` `:266-277` and `rebuildGrid`
  `:299-308` when a mesh has none): bounds of all vertices, then a margin of `extent × FX_InvFx64c(0x64000)`
  (1/100 of the extent) on each side; every triangle is linked into each cell of its bounding box (in grid units)
  that `triangleOverlapsUnitCube` says it touches, the new link going to the **head** of the cell's chain.
- **(ROM)** Every stored grid's margin is between 0.94 and 1.05 hundredths of the extent on each side, consistent
  with `buildGrid` having produced the files' grids (the deviation is the fx32 rounding of small extents). **Each
  stored grid is what `buildGrid` makes of the same vertices, triangles and `dims`, bit for bit,** in all 771 files
  (`docs/oracle.md`, "M23"). **(ROM)** Every link is reached
  from exactly one cell; 132 282 of 208 008 cells are empty; dims reach 42, 34 and 36 cells on x, y and z (per-axis
  maxima, from different files; the largest grid is 24 × 14 × 30 = 10 080 cells), most often 6 × 2 × 6 (490 files).

## 5. Triangle surfaces

`triangleSurfaces[i]` is an s16 per triangle. **It is not an index into the file's materials.** The car takes it
directly as its `SurfaceType`:

- A segment or sphere hit on a trimesh sets `hit->surface = triangleSurfaces[triangle]`, or −1 when the shape has no
  materials (`TrimeshPrimitive::intersectSegment`, `src/collision/trimesh_primitive.cpp:189-192`, and `:397-400`;
  sphere test `src/collision/collision_tests.cpp:118,146-148`).
- `CarPhysics` stores the first hit's surface per wheel (`src/car/car_physics.cpp:907-912`) and picks the surface
  most wheels are on (`CarPhysics::updateSurface`, `:1508-1539`), which indexes `VehicleConfig::surfaceParams`.
- `SurfaceType` (`src/car/car_params.h:27-43`): 0 Tarmac, 1 Grass, 2 Gravel, 3 Sand, 4 Rumble, 5 Dirt, 6 Wood,
  7 SpeedBoost, 8 SpeedTrap, 9 LoopDeLoop, 10 HalfLoop, 11 Stone; −1 none. Names: overlay 2's unused
  `s_surfaceNames` (`src/overlay2/ov002_track_scene.cpp:142-145`) and the `surfaceParams` keys
  (`VehicleConfig::loadParams`, `src/car/vehicle_config.cpp:218-226`, which only maps 0..6 from the script).
  `updateSurface` gives 4, 7, 8, 9, 10 their special effects (rumble, boost, trap, loop, half loop).

**(ROM)** Values that occur (count of triangles): −1: 636, 0: 32 083, 1: 1 527, 2: 292, 5: 1 307, 6: 2 070,
7: 54, 8: 26, 9: 1 662, 10: 72, 11: 10 279 (no 3 or 4). Of the 50 008 values, 15 548 are ≥ that file's `nMats`
and 636 are −1: 16 184 lie outside `0..nMats−1`, which confirms they are not material indices. Files with
`nMats = 0` (Stadium 98, Desert 1) have no surfaces: every triangle reports −1.

## 6. Materials

Each material is a name and a value string (`loadMaterials`, `:422-440`). Both are used through `c_str()`, so each
ends at its first NUL byte if it has one (`:438-439`). The name becomes a `NameId<CameraNames>`, i.e. it is
normalized first (`NameTable::normalize`, `src/resources/name_tables.cpp:127-141`, with the only options ever set,
`name_table.h:159-163`: `A`–`Z` lower-cased, `/` and `\` become `\`); the values are parsed into typed lists
(`MaterialProperties`, `collision_mesh.h:29-41`). The
materials are copied into the trimesh shape's material list (`TrimeshPrimitive::TrimeshPrimitive`,
`trimesh_primitive.cpp:113-121`), whose only use found is "is the list empty" (§5). No reader of a material's name
or properties was found. A viewer shows them as information and uses `triangleSurfaces` for colouring.

### 6.1 Value-string grammar (`CollisionMesh::parseMaterialValues`, `:501-553`)

The string is a sequence of items, each `type(name)=value`, items separated by `,`. The parser, at each step:

1. `type` = the text up to the next `(`.
2. `name` = the text after `(` up to the next `)`.
3. The value starts **two** characters after `)` (the `)` and one character assumed to be `=`; that character is
   not checked).
4. `value` = the text up to the next `,`, or to the end; the cursor moves past the `,`.
5. By `type` (exact, case-sensitive comparison):
   - `float`: `atof(value) × 4096.0 + 0.5` in `double`, converted to `int` (C truncation toward zero), i.e. fx32
     (`:523`). For a result below −0.5 the truncation goes toward zero, so this is not round-to-nearest for
     negative values; tools reproduce the formula as written ([verification.md](../verification.md), "Exactness").
     `atof` is MSL's (binary-only, `atof` at ARM9 `0x0202212C`, 16 bytes, forwarding to `strtod`/`__strtold`).
     tmds-core models it with the C99 `strtod` prefix rules (C99 7.20.1.3; `tmds_core::hzc::c_strtod`): leading
     `isspace` white space, an optional sign, then the longest of `inf`/`infinity`, `nan`/`nan(`[A-Za-z0-9_]*`)`
     (any case), a hexadecimal float (`0x`/`0X`, hex digits with an optional `.`, an optional `p` exponent taken only
     when digits follow; `0x` with no hex digit after it, nor `.` + hex digit, is just `0`), or a decimal number
     (digits with an optional `.`, at least one digit, an optional `e` exponent taken only when digits follow); no
     valid prefix gives 0, so `none`, `no`, `invalid` or `ice` give 0, while `inf`, `info` and `nan…` are special.
     The value is reported as fx32 unless the game's conversion is undefined: an infinite or NaN value, or a result
     outside `s32` (a decimal or hexadecimal value that overflows `double` is infinite). A hexadecimal significand
     that needs more than 53 bits is not modelled (no value); narrower ones are converted with one rounding.
     Whether MSL's `__strtold` matches C99 on hexadecimal, `inf` and `nan` input is not checked against MSL itself
     (its source is not in the decomp). No ROM file exercises any of this (§6.2).
   - `bool`: TRUE exactly when `value` is `true` (`:533`).
   - `string`: the value text.
   - any other type: the item is ignored.
6. The name becomes a `NameId<CameraNames>` (normalized as in §6: `A`–`Z` lower-cased, `/` and `\` → `\`), and
   names are compared by id (`MaterialProperties::findFloat/findBool/findString`, `:449-488`): a name already
   present in that type's list, after normalization, is overwritten (last wins); otherwise appended.

The loop runs while the cursor is not at the string's NUL (`:506`). Whitespace is not skipped: after `,` the next
item's `type` starts immediately, so `", float(x)=1"` gives the type `" float"` and the item is ignored.

The game misbehaves on three malformed forms (undefined behaviour), all reached from the item being parsed:
- no `(` after the cursor: `strchr` returns NULL and the type's length is computed from it (`:507-508`);
- no `)` after the `(`: the same for the name (`:510-511`);
- the `)` is the **last byte** of the string: the value starts two characters after it (`:512`), one past the NUL,
  so `strchr`/`strlen` read past the end of the string.

A `)` followed by exactly one character (e.g. `bool(x)=` at the end) is fine: the value is empty.

A decoder: parse exactly as above (on the bytes up to the first NUL); on any of the three malformed forms, keep the
raw string, report it as malformed, keep the items parsed before it and parse no further items; never fail the file
for it.

### 6.2 What the ROM has

**(ROM)** `nMats` per file: 0 (99 files), 1 (497), 2 (117), 3 (45), 4 (12), 5 (1). 23 distinct material names,
mostly surface names with export suffixes (`Stone_Col` 228, `tarmac` 166, `Tarmac` 126, `Wood_Col` 73,
`Tarmac_col1` 62, `Grass_Col` 48, `Dirt_Col` 42, …, also `textureBatch`, `HalfLoop`, `loops`, `None_Col`). **Value
strings: 910 are empty, 9 are the 8 bytes `:tarmac ` (no parentheses), so no file has a single typed property**;
the grammar of 6.1 is never exercised by the ROM. The nine files with `:tarmac ` are Desert tunnel pieces that no
layout piece names ([track-pieces.md](track-pieces.md) 4.3), so the game presumably never parses them.

## 7. Census (ROM)

| | |
|---|---|
| Files | 771 (Stadium 252, Desert 251, Rally 268) |
| Sizes | 478 .. 31 841 bytes, 2 735 777 in total |
| Vertices | 4 .. 224 per file, 41 164 in total; every vertex is used by some triangle |
| Triangles | 2 .. 372 per file, 59 944 in total; no degenerate index triple |
| Vertex range | raw −1 048 575 .. 692 531 (−255.99 .. 169.07 world units) |
| Grid | in every file; 208 008 cells, 328 678 links; `nCells` = product of `dims` everywhere |
| Materials | see 6.2 |
| Byte accounting | all bytes belong to a field; 0 trailing bytes in every file |

A decoder can require L1 exactly as stated: header + vertices + triangles + grid + optional materials = file size.
Re-encoding is the concatenation of the fields in the order of §2.

**Two meshes do not match their models.** Stadium piece 0xaa ("Sculpture 1") has a collision mesh twisted about 105°
further than its model by the top (up to about 9 units apart, matching at the base); 0xab ("Sculpture 2") has a milder
case, up to about 2.6 units. This is the original game data, not a decoding error; viewers should show it as it is.

## 8. Open questions

1. **Stored grid vs `buildGrid`: answered on 2026-12-24.** They are equal, cells and order of the links included. `tmds_core::hzc::Grid::build` makes the same.
   - **How the files' `dims` were chosen (ROM):** 6 cells for every 32 units along x and z, 2 for every 16 of height, rounded, at least one such lot: 760 of the 771. The others have more, by one lot in nine files and by two and four in height in one each.
   - **A mesh that is flat along an axis** gets the size 0 there, and all its triangles the first row. **One that is thinner than 51 raw (1.2 cm) but not flat** gets no margin: the
     game would then write behind its last cell. Nothing in the ROM is like that.
2. **Material names.** They look like 3ds Max material names from export; the game ignores them (§6). Nothing in
   code ties a name to a surface number.
3. **Values ≥ 12 or < −1 in `triangleSurfaces`** would index past `surfaceParams[12]`; none occur. A decoder should
   flag them.
4. **Other `.hzc` users.** 210 files are named by no track piece; whether scenery or other code loads them was not
   checked.
