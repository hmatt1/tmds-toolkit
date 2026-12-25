# NitroSystem model files: `.nsbmd` (+ `.nsbta`, `.nsbma`, `.nsbca`)

Status: spec for M2, written 2026-12-21 from the decompilation; decoder in `tmds-core::nsbmd` (Phase B), whose
corpus tests (`crates/tmds-core/tests/nsbmd_corpus.rs`) check every **(ROM)** statement below. Rendering semantics
(geometry commands, lighting, polygon attributes, texturing, fog, what the game enables) are in
[nds-3d.md](nds-3d.md); this document is the file format and the game's loading.

Citations:
- `src/...:line` + function name: the TrackMania DS (USA) decompilation (not public). Function names are the anchor;
  line numbers are as of 2026-12-21.
- `g3d/...`: NitroSystem G3D as rebuilt in the decompilation, `src/vendor/nns_g3d/` (`include/nnsys/g3d/...` or
  `src/...`). The game links its **own copy** of the SBC interpreter, `g3d/src/sbc_tm.c`, not `sbc.c`; differences
  are listed in `g3d/TM_CHANGES.diff` and marked `TM:` in the source. Where they differ, `sbc_tm.c` is the
  specification.
- `sdk/...`: NitroSDK, `src/vendor/NitroSDK/include/nitro/...`.
- **(hw)**: taken from general DS hardware documentation (GBATEK), not stated by the SDK headers. To be confirmed by
  L3 (melonDS) comparison.
- **(ROM)**: observed on the supported ROM (SHA-1 `cb3d7bc7…1ade`) by the census of §16, not stated by the code.
  A decoder may require it (stricter than the game) but must say so.

No SDK, NitroSystem or decompilation code is reproduced here; layouts are given as tables.

## 1. Overview

A `.nsbmd` is a NitroSystem binary resource: a file header, a table of block offsets, and blocks. The game's files
have one block `MDL0` (a model set) and, in 128 of 1747 files, a second block `TEX0` (textures and palettes)
**(ROM)**. Model files without `TEX0` take their textures by name from other loaded models (§13).

The game reads these files itself (`Model::loadModelFile`, `src/resources/model_resource.cpp:283-346`), keeps the
`MDL0` block and the `TEX0` block in two separate buffers, and hands them to NitroSystem's accessors and to its own
copy of the SBC interpreter. Only the first model of the set is used (`Model::setupModel`,
`src/resources/model_resource.cpp:552-570`; `Model::bindTextures`, `:440`).

Sibling animation files `.nsbta` (texture SRT) and `.nsbma` (material colour) are read whole when they exist
(`Model::load`, `:240-241`); `.nsbca` (joint) files are read by a separate table (`Animation::load`,
`src/resources/animation.cpp:73-99`). **The ROM has none of the three (ROM)** (§15).

## 2. Conventions

| Item | Rule | Source |
|---|---|---|
| Byte order | Little-endian (ARM9). The header's `byteOrder` is `0xFEFF` read as a little-endian u16 | `g3d/include/nnsys/g3d/binres/res_struct.h:184-189` (comment); (ROM) all files |
| `fx32` | signed 32-bit, 12 fraction bits (1.0 = `0x1000`) | `sdk/fx/fx.h` (`FX32_SHIFT` 12) |
| `fx16` | signed 16-bit, 12 fraction bits (1.3.12) | same |
| `GXRgb` | u16, red bits 0-4, green 5-9, blue 10-14, bit 15 unused | `sdk/gx/gxcommon.h:94-104` |
| Name | 16 bytes, NUL-padded; a 16-character name has no NUL. Compared as four little-endian u32 words | `NNSG3dResName`, `res_struct.h:277-285`; `NNS_G3dGetResDataByName`, `g3d/src/binres/res_struct_accessor.c:66-125` |

The reader does no alignment of its own. Every block, dictionary, model, node data, material data, shape data,
display list and `TEX0` region starts at a multiple of 4 in all ROM files **(ROM)** (the SBC and the material index
lists are byte arrays, padded with zeros to the next multiple of 4, §6, §8.1), and the ARM9 needs 4-byte alignment
for its word reads, so a decoder should require it.

### 2.1 Offset bases

Every offset is relative to a specific structure. Getting these right is the main pitfall.

| Offset | Relative to | Source |
|---|---|---|
| block offsets in the file header table | file start | `NNS_G3dGetDataBlockHeaderByIdx`, `res_struct_accessor.c:209-220` |
| dictionary `ofsEntry` | the dictionary itself | `NNS_G3dGetResNameByIdx` / `NNS_G3dGetResDataByIdx`, `g3d/include/nnsys/g3d/binres/res_struct_accessor_inline.h:46-68` |
| dictionary entry header `ofsName` | the entry header | same |
| model-set dictionary data (model offset) | the `MDL0` block start | `NNS_G3dGetMdlByIdx`, `res_struct_accessor_inline.h:233-241` |
| `ofsSbc`, `ofsMat`, `ofsShp`, `ofsEvpMtx` | the model (`NNSG3dResMdl`) | `NNS_G3dGetSbc`/`GetMat`/`GetShp`, `:203-227`; `NNSi_G3dFuncSbc_NODEMIX`, `sbc_tm.c:1480-1482` |
| node dictionary data | the node dictionary (`NNSG3dResNodeInfo`, model + 0x40) | `NNS_G3dGetNodeDataByIdx`, `:311-319` |
| material dictionary data, `ofsDictTexToMatList`, `ofsDictPlttToMatList`, binding `offset` | the material block (`NNSG3dResMat`, model + `ofsMat`) | `NNS_G3dGetMatDataByIdx`, `:322-330`; `res_struct.h:625-635, 540-560` |
| shape dictionary data | the shape block (`NNSG3dResShp`, model + `ofsShp`) | `NNS_G3dGetShpDataByIdx`, `:333-341` |
| shape `ofsDL` | the shape's own `NNSG3dResShpData` | `NNSi_G3dFuncSbc_SHP`, `sbc_tm.c:755` |
| SBC `CALLDL` relative address | the `CALLDL` opcode byte | `NNSi_G3dFuncSbc_CALLDL`, `sbc_tm.c:1709-1719` |
| everything in `TEX0` (dictionaries, data regions) | the `TEX0` block start | `NNSG3dResTex` comment, `res_struct.h:492-497`; `NNS_G3dGetPlttDataByName`, `res_struct_accessor_inline.h:362-371` |
| texture image offset (`texImageParam` bits 0-15, ×8) | the texture data region (`ofsTex`, or `ofsTex` of the 4x4 info for format 5) | `loadQueuedTextures`, `src/graphics/texture_manager.cpp:384-402` |
| 4x4 palette-index offset (`texImageParam` bits 0-15, ×4, i.e. half the image offset) | the 4x4 palette-index region (`tex4x4Info.ofsTexPlttIdx`) | `loadQueuedTextures`, `texture_manager.cpp:384-391` |
| palette offset (palette dictionary, ×8) | the palette data region (`ofsPlttData`) | `loadQueuedTextures`, `texture_manager.cpp:413-419` |

## 3. File header and block table

`NNSG3dResFileHeader` (`res_struct.h:193-206`), 16 bytes:

| Offset | Type | Field | Value in ROM | Notes |
|---|---|---|---|---|
| 0x00 | char[4] | `signature` | `"BMD0"` | `NNS_G3D_SIGNATURE_NSBMD` (`res_struct.h:140`) |
| 0x04 | u16 | `byteOrder` | 0xFEFF | |
| 0x06 | u16 | `version` | 0x0002 | `NNS_G3dGetMdlSet` asserts `version == 0x0002`, written `2 \| (0 << 8)` (major in the low byte, minor in the high byte) (`res_struct_accessor.c:229`; an assertion; the game's own loader checks nothing, below) |
| 0x08 | u32 | `fileSize` | = file length | |
| 0x0C | u16 | `headerSize` | 16 | the block table starts at `headerSize` (`res_struct_accessor.c:217`) |
| 0x0E | u16 | `dataBlocks` | 1 or 2 | |
| 0x10 | u32[dataBlocks] | block offsets | 0x14 / 0x18 | from file start |

Block header `NNSG3dResDataBlockHeader` (`res_struct.h:217-226`): `char kind[4]`, `u32 size` (includes the 8-byte
header). Kinds: `"MDL0"` (`NNS_G3D_DATABLK_MDLSET`), `"TEX0"` (`NNS_G3D_DATABLK_TEX`) (`res_struct.h:153-154`).
NitroSystem takes block 0 as the model set and block 1 as the textures when there are two
(`NNS_G3dGetMdlSet`, `NNS_G3dGetTex`, `res_struct_accessor.c:223-261`).

**How the game reads it** (`Model::loadModelFile`, `model_resource.cpp:283-346`): it reads the 16-byte header, then
reads (and discards) `dataBlocks` u32 offsets, then reads the next 8 bytes as the first block header and
`size - 8` more bytes as that block; if `dataBlocks > 1` it reads the next 8 bytes as the second block's header and
`size - 8` more bytes. **The offsets in the table are never used, and nothing is checked**: not the signature, byte
order, version, `fileSize`, `headerSize` (the read assumes 16) or block kinds. The first block is taken to be the
model set and the second the textures; blocks beyond the second are not read. A file is therefore only loadable as
the game does if the blocks follow the table immediately, in order, with no gaps. All ROM files satisfy this
**(ROM)**: block 0 at `0x10 + 4·dataBlocks`, block 1 at block 0 + its `size`, the last block ending at the file's
end.

Decoder rule: require `"BMD0"`, `0xFEFF`, version 2, `fileSize` = length, `headerSize` = 16, 1 or 2 blocks, kinds
`MDL0` then `TEX0`, offsets as above, block sizes summing exactly to the file.

## 4. Dictionary (`NNSG3dResDict`)

Every named list (models, nodes, materials, shapes, texture→material, palette→material, textures, palettes) is a
dictionary: a header, a patricia tree for lookup by name, then an entry table with fixed-size data per entry and the
names. Structures: `NNSG3dResDict`, `NNSG3dResDictTreeNode`, `NNSG3dResDictEntryHeader` (`res_struct.h:241-300`).

| Offset (from dict) | Type | Field | Notes |
|---|---|---|---|
| 0x00 | u8 | `revision` | 0 in all ROM dicts **(ROM)** |
| 0x01 | u8 | `numEntry` | entries (not tree nodes); at most 255 |
| 0x02 | u16 | `sizeDictBlk` | byte size of the whole dictionary |
| 0x04 | u16 | `dummy_` | not read by the code; **8 in every ROM dictionary (ROM)** |
| 0x06 | u16 | `ofsEntry` | entry header offset, from the dictionary |
| 0x08 | node[numEntry + 1] | tree nodes, 4 bytes each: `refBit`, `idxLeft`, `idxRight`, `idxEntry` (u8 each) | node 0 is the root |
| `ofsEntry` | u16 | `sizeUnit` | bytes of data per entry |
| `ofsEntry`+2 | u16 | `ofsName` | names offset, from the entry header |
| `ofsEntry`+4 | u8[numEntry·sizeUnit] | entry data | entry *i* at `+4 + sizeUnit·i` |
| `ofsEntry`+`ofsName` | Name[numEntry] | names, 16 bytes each | name *i* at `+16·i` |

Accessors: name *i* and data *i* (`res_struct_accessor_inline.h:46-68`). **(ROM)** in every dictionary:
`ofsEntry = 8 + 4·(numEntry+1)`, `ofsName = 4 + sizeUnit·numEntry`, and
`sizeDictBlk = ofsEntry + 4 + sizeUnit·numEntry + 16·numEntry` (no padding inside or after a dictionary).

**Lookup by name** (`NNS_G3dGetResDataByName`, `NNS_G3dGetResDictIdxByName`, `res_struct_accessor.c:66-194`):
- `numEntry < 16`: linear scan comparing the four name words; first match wins.
- otherwise, a patricia walk: start with *p* = root; if the root's `idxLeft` is 0 the name is not found; else
  *x* = node[root.`idxLeft`]; while *p*.`refBit` > *x*.`refBit`: *p* = *x*, *x* = node[*x*.`idxLeft`] if bit
  *x*.`refBit` of the name is 0 else node[*x*.`idxRight`]. Bit *b* is bit `b & 31` of name word `b >> 5`
  (words little-endian). Then compare the name of entry *x*.`idxEntry` with the key (all four words); mismatch =
  not found.
- The game itself mostly compares names linearly (`Model::bindTextures`, `TextureManager::findTexture`,
  `createTexture`), but `TextureManager::createTexture` and `getPaletteSize` look palettes up with
  `NNS_G3dGetResDataByName` / `NNS_G3dGetResDictIdxByName` (`texture_manager.cpp:160, 299, 319`), and three ROM
  palette dictionaries have 33-40 entries, so **the tree path is exercised (ROM)**.
- **(ROM)** the root node is always `refBit` 127, `idxEntry` 0, and the patricia walk finds every entry by its own
  name in every dictionary (also those with fewer than 16 entries). A decoder should verify this, so that an edited
  file still resolves in the game. (`tmds-core` reports entries the walk misses, `Dict::tree_misses`, rather than
  rejecting the file: below 16 entries the game never walks the tree.)

Entry data per dictionary:

| Dictionary | `sizeUnit` | Entry data | Source |
|---|---|---|---|
| model set | 4 | u32 model offset (from the `MDL0` block) | `NNSG3dResDictMdlSetData`, `res_struct.h:930-934` |
| nodes | 4 | u32 node data offset (from the node dictionary) | `NNSG3dResDictNodeData`, `:815-819` |
| materials | 4 | u32 material data offset (from the material block) | `NNSG3dResDictMatData`, `:528-532` |
| shapes | 4 | u32 shape data offset (from the shape block) | `NNSG3dResDictShpData`, `:651-655` |
| texture → materials | 4 | u16 offset of an index list (from the material block), u8 `numIdx`, u8 `flag` | `NNSG3dResDictTexToMatIdxData`, `:540-546` |
| palette → materials | 4 | same | `NNSG3dResDictPlttToMatIdxData`, `:554-560` |
| textures (`TEX0`) | 8 | u32 `texImageParam`, u32 `extraParam` | `NNSG3dResDictTexData`, `:361-371` |
| palettes (`TEX0`) | 4 | u16 offset (×8, from the palette data), u16 `flag` | `NNSG3dResDictPlttData`, `:448-453` |

All ROM dictionaries have these `sizeUnit`s **(ROM)**.

## 5. `MDL0` block (model set)

`NNSG3dResMdlSet` (`res_struct.h:942-948`): block header (8 bytes), then the model dictionary at block + 8, then
the models. **(ROM)** one model per file; the first model starts right after the dictionary; models are contiguous
and the last ends at the block's end; each model's `size` equals its span. Decoder rule (stricter than the game,
which only uses model 0): models may not overlap, so dictionary entries aliasing one model are rejected before any
model is parsed.

### 5.1 Decoder limits (`tmds_core::nsbmd`)

Crafted files can make a naive decoder do unbounded work (255 dictionary entries aliasing one model or one
1024×1024 texture, SBC programs of NOPs, display lists of zero words). The decoder enforces documented limits
before the work they guard and fails with `LimitExceeded`; each is at least 10× the ROM's maximum (asserted by
`tests/nsbmd_corpus.rs`, `limits_are_far_above_the_rom_maxima`):

| Limit | Value | ROM maximum |
|---|---|---|
| `MAX_SBC_COMMANDS` (per file) | 16 384 | 39 |
| `MAX_STRUCTURES` (dictionary entries per file) | 16 384 | 84 |
| `MAX_DRAWS` (per draw list) | 4096 | 17 |
| `MAX_MATRIX_OPS` (per draw's matrix chain) | 64 | 2 |
| `MAX_DL_COMMANDS` (per display list) | 262 144 | 12 844 |
| `MAX_DECODED_TEXTURES` (per `DecodeBudget`) | 512 | 40 textures in one `TEX0` |
| `MAX_DECODED_TEXELS` (per `DecodeBudget`) | 4 194 304 (32 MiB decoded) | 364 608 texels in one `TEX0` |
| texels per texture | 1024 × 1024 | 512 × 512 |

## 6. Model (`NNSG3dResMdl`)

`NNSG3dResMdl` (`res_struct.h:901-915`) and `NNSG3dResMdlInfo` (`:769-799`):

| Offset (from model) | Type | Field | Notes / ROM values |
|---|---|---|---|
| 0x00 | u32 | `size` | bytes of the model |
| 0x04 | u32 | `ofsSbc` | structure byte code |
| 0x08 | u32 | `ofsMat` | material block |
| 0x0C | u32 | `ofsShp` | shape block |
| 0x10 | u32 | `ofsEvpMtx` | envelope matrices; **= `size` in every ROM model, i.e. none (ROM)** |
| 0x14 | u8 | `sbcType` | 0 = `NNS_G3D_SBCTYPE_NORMAL` (`:726-730`); never read by the game's draw |
| 0x15 | u8 | `scalingRule` | index into the joint-scale / joint-send function tables (`sbc_tm.c:230-231`): 0 basic, 1 Maya; **2 (Softimage 3D) is a NULL entry in the game** (`g3d/src/cgtool.c:42-87`), so a model with rule 2 would crash it. ROM: 0 in all |
| 0x16 | u8 | `texMtxMode` | 0 Maya, 1 SI3D, 2 3ds Max, 3 XSI (`:754-761`). **Ignored by the game**: its MAT always uses the Maya texture-matrix function (`sbc_tm.c:654-655`). ROM: 0 in all |
| 0x17 | u8 | `numNode` | ROM: 1 in all |
| 0x18 | u8 | `numMat` | ROM: 1-17 |
| 0x19 | u8 | `numShp` | ROM: = `numMat` |
| 0x1A | u8 | `firstUnusedMtxStackID` | ROM: 1 |
| 0x1B | u8 | `dummy_` | ROM: 0 |
| 0x1C | fx32 | `posScale` | vertex scale applied by `POSSCALE` (§8); ROM: powers of two, 1.0-256.0 |
| 0x20 | fx32 | `invPosScale` | its inverse (ROM: product = 1.0) |
| 0x24 | u16 ×4 | `numVertex`, `numPolygon`, `numTriangle`, `numQuad` | statistics from the converter; not used for drawing |
| 0x2C | fx16 ×3 | `boxX`, `boxY`, `boxZ` | bounding box corner, in units of `boxPosScale`. In all 1076 block models with an unmoved node it is the smallest x and y and the **largest** z, with the size right in all three **(ROM)** |
| 0x32 | fx16 ×3 | `boxW`, `boxH`, `boxD` | bounding box size, same units |
| 0x38 | fx32 | `boxPosScale` | |
| 0x3C | fx32 | `boxInvPosScale` | |
| 0x40 | dict | node dictionary (`NNSG3dResNodeInfo`, `:881-886`) | then the node data |

The game uses the box only for its culling sphere (`Model::bindTextures`, `model_resource.cpp:502-518`): centre =
corner × `boxPosScale` (not the box's centre), radius = |size × `boxPosScale`| × 0x10CD/0x1000 (≈1.05); see
[nds-3d.md](nds-3d.md) §11.

**(ROM)** order inside a model: header and info (0x40 bytes), node dictionary, node data (contiguous), SBC, 0-3
zero bytes to a multiple of 4, material block (ending exactly at `ofsShp`), shape block (ending exactly at `size`).

### 6.1 Node data (packed SRT)

Node data (`NNSG3dResNodeData`, `res_struct.h:856-873`; flags `NNSG3dSRTFlag`, `:829-848`) is read by the game's
`NNSi_G3dFuncSbc_NODEDESC` (`sbc_tm.c:858-969`) and `getRotDataByNodeData_` (`:792-856`):

| Offset | Type | Present when | Field |
|---|---|---|---|
| 0x00 | u16 | always | `flag` |
| 0x02 | fx16 | always | `_00`: rotation matrix element (0,0) when a full matrix follows; otherwise unused (ROM: 1.0) |
| next | fx32 ×3 | `TRANS_ZERO` (bit 0) clear | translation Tx, Ty, Tz |
| next | fx16 ×8 | `ROT_ZERO` (bit 1) clear and `PIVOT_EXIST` (bit 3) clear | rotation elements 01, 02, 10, 11, 12, 20, 21, 22 (row-major, with `_00` above) |
| next | fx16 ×2 | `ROT_ZERO` clear and `PIVOT_EXIST` set | A, B (compressed rotation) |
| next | fx32 ×3, fx32 ×3 | `SCALE_ONE` (bit 2) clear | Sx, Sy, Sz, then 1/Sx, 1/Sy, 1/Sz |

Flag bits: 0 `TRANS_ZERO`, 1 `ROT_ZERO`, 2 `SCALE_ONE`, 3 `PIVOT_EXIST`, 4-7 `IDXPIVOT` (0-8: index of the ±1
element in the row-major 3×3), 8 `PIVOT_MINUS` (the element is −1), 9 `SIGN_REVC`, 10 `SIGN_REVD`, 11-15
`IDXMTXSTACK` (not read by the game's interpreter).

Compressed rotation: the matrix is zero except the pivot element (±1); removing the pivot's row and column leaves a
2×2 whose elements in row-major order are A, B, C, D with C = B (−B if `SIGN_REVC`) and D = A (−A if `SIGN_REVD`)
(`res_struct.h:1552-1562` comment; `getRotDataByNodeData_`, `sbc_tm.c:814-838`).

Scale: with scaling rule 0 only Sx, Sy, Sz are used (`NNSi_G3dGetJointScaleBasic`, `g3d/src/cgtool/basic.c:111-138`);
the inverses are read by the Maya rule's segment-scale compensation (`NNSi_G3dGetJointScaleMaya`,
`g3d/src/cgtool/maya.c:147-211`). What the node does to the matrix is in [nds-3d.md](nds-3d.md) §4.

**(ROM)** 1747 nodes: 1737 identity (flag 7), 7 translation only (flag 6, Tracks/sta pieces), 2 scale only (flag 3,
`EnvMaps/windowHi*`), 1 with pivot rotation + translation + scale (flag 0x288, `hud/backing`). `IDXMTXSTACK` 0.

## 7. Structure byte code (SBC)

The SBC is a byte program that walks the model: it sets matrices, materials and draws shapes. The game runs it with
`G3dDrawInternal_` (`sbc_tm.c:212-246`): dispatch on `byte & 0x1F` through `NNS_G3dFuncSbcTable`
(`sbc_tm.c:2133-2150`), passing `byte & 0xE0` as the option flags, until `RET`. The table has handlers for opcodes
0x00-0x0D only; **entries 0x0E-0x1F are NULL** (the 32-entry array is only partly initialised), so any other opcode
crashes the game. A decoder must reject them.

Operands are single bytes unless stated. Opcode byte = command | flags (`NNS_G3D_SBCFLG_000..111` = 0x00..0xE0,
`res_struct.h:963-993`). Behaviour is the game's (`sbc_tm.c`), which drops the stock interpreter's callback timing,
visibility animation, recorded material animation and the wireframe flag, and no longer clears the material
result's flags (`sbc_tm.c:144-148` and the `TM:` notes; §7 MAT details).

| Op | Name | Length | Operands | Game behaviour (`sbc_tm.c`) |
|---|---|---|---|---|
| 0x00 | NOP | 1 | — | nothing (`:351-367`) |
| 0x01 | RET | 1 | — | ends the program (`:385-401`) |
| 0x02 | NODE | 3 | node, visible (bit 0) | **ignored**: skipped without looking at visibility (`:429-434`) |
| 0x03 | MTX | 2 | stack index | `MTX_RESTORE` index (`:457-468`) |
| 0x04 | MAT | 2 | material index | if it is not the current material, build and send the material state (`:697-713`, `:471-663`); flags 001/010 read the material cache on a hit, 010 also writes it on a miss (`:504-519`) |
| 0x05 | SHP | 2 | shape index | send the shape's display list unless the current material is "transparent" (alpha 0) (`:737-759`) |
| 0x06 | NODEDESC | 4-6 | node, parent node, flags, [dest], [src] | [010]/[011]: `MTX_RESTORE` src; multiply by the node's SRT; [001]/[011]: `MTX_STORE` dest (`:858-969`) |
| 0x07 | BB | 2-4 | node, [dest], [src] | billboard: replace the current matrix's rotation (`:998-1206`) |
| 0x08 | BBY | 2-4 | node, [dest], [src] | Y-axis billboard (`:1235-1454`) |
| 0x09 | NODEMIX | 3 + 3n | dest, n, then n × (stack index, envelope index, weight) | envelope blend into stack slot dest (`:1476-1681`) |
| 0x0A | CALLDL | 9 | u32 relative address, u32 size (little-endian, unaligned) | send a display list at opcode address + rel (`:1703-1722`) |
| 0x0B | POSSCALE | 1 | — | [000] `MTX_SCALE` by `posScale`, [001] by `invPosScale` (`:1745-1765`) |
| 0x0C | ENVMAP | 3 | material index, flags (reserved) | environment-map texture matrix (`:1784-1924`): multiplies scale, effect matrix and vector 3×3 onto the current texture matrix (no load), so two ENVMAPs without a MAT load in between compound (never in the ROM) |
| 0x0D | PRJMAP | 3 | material index, flags | projection-map texture matrix (`:1942-2114`) |

Operand positions:
- NODEDESC: byte 1 node, 2 parent, 3 flags (`NNSG3dSbcNodeDescFlag`: 0x01 Maya SSC apply, 0x02 Maya SSC parent,
  `res_struct.h:996-1001`; read only by the Maya scale rule); flags [000] length 4; [001] dest at byte 4, length 5;
  [010] src at byte 4, length 5; [011] dest at 4, src at 5, length 6 (`sbc_tm.c:863-968`). Indices 0-30.
- BB/BBY: byte 1 node; [001] dest at 2; [010] src at 2; [011] dest at 2, src at 3 (`sbc_tm.c:1034-1205`).
- NODEMIX: the weight byte is multiplied by 16 to an fx32 (255 → ≈1.0) (`:1638`); the envelope index selects an
  `NNSG3dResEvpMtx` (§10).

MAT details the format depends on: the material is rebuilt only when its index differs from the current one
(`:704-711`), so two MATs of the same index in a row send nothing the second time. The cache
(`NNSi_G3dFuncSbc_MAT_InternalDefault`, `:504-519`): with flag 001 or 010, if the material's bit in
`rs->isMatCached` is set, the cached result in `NNS_G3dRSOnGlb.matCache` is used as is (nothing is recomputed);
on a miss, 010 sets the bit and computes into the cache entry, 001 computes into the per-draw temporary result
(it never writes the cache); 000 always computes into the temporary. The cache bits live in the per-draw state,
which `G3dDrawInternal_` clears (`:220`), so a cache hit can only happen for a second MAT of the same index in one
draw. The cache entries themselves are global (`NNS_G3dRSOnGlb`) and, like the temporary, never have their flag
word cleared (below), so with 010 an entry also inherits flags from earlier draws of any model that used the same
material index. The ROM never uses flags 001/010 (§16), so a viewer can ignore the cache.

**Result flags persist between materials (TM).** Unlike the stock `sbc.c`, which clears the result's flag word
and sets `WIREFRAME` from the material for every material (`sbc.c:685-689`), the game's MAT never clears
`pResult->flag` (`sbc_tm.c:499-500`): it only ORs in `TEXMTX_SCALEONE`/`ROTZERO`/`TRANSZERO` and `TEXMTX_SET`
(`:561-598`). The temporary result is shared by all uncached MATs of one draw and is zeroed only at the draw's
start (`:220`). Consequences within one draw, in SBC order:
- once any material with `TEXMTX_USE` has been built, **every later material also sends a texture matrix**
  (`:651-656`), computed from the scale/rotation/translation values left in the result by whichever material last
  wrote them, with that material's own `origWidth`/`origHeight`/`magW`/`magH` (`:607-614`);
- the `SCALEONE`/`ROTZERO`/`TRANSZERO` result bits are never cleared, so once one material had (say) no scale,
  a later material's scale is **ignored** (the Maya function is chosen by the three bits, `maya.c:489-491`).

The `WIREFRAME` material flag is dropped: the game never sets the wireframe result flag, so a material with alpha 0
is always "transparent" (not drawn) and wireframe never happens (`sbc_tm.c:499-500, 632-661`; stock:
`sbc.c:685-689, 797-801`).

**(ROM)** effect of the persistence on the 5756 draws: no texture-matrix component is ever dropped (no material
with `TEXMTX_USE` and an identity component precedes one of the 17 scale materials in the same model); 428 draws of
materials without `TEXMTX_USE` still load a texture matrix left by an earlier material (identity or a scale), which
has no visible effect because all of them have texgen 0. So for the ROM a viewer may use each material's own
texture matrix; `Model::draw_list` reproduces the persistence for other files.

**(ROM)** opcodes used: NODEDESC[001] (always node 0, parent 0, flags 0, dest 0), NODE (node 0, visible 1), MAT[000],
SHP, POSSCALE[000] and [001] (1515 models: right after NODE and right before RET), ENVMAP (176 times, between a MAT
and its SHP, operand flags 0), BB[000] (2 models, `EnvMaps/windowHi*`), RET. Never: NOP, MTX, BBY, NODEMIX, CALLDL,
PRJMAP, MAT cache flags. Typical program: `NODEDESC[001] 0 0 0 0`, `NODE 0 1`, `POSSCALE`, then MAT/SHP pairs (one
per shape; the material index often differs from the shape index), `POSSCALE[001]`, `RET`, zero padding. Every
material and shape is referenced.

## 8. Materials

### 8.1 Material block (`NNSG3dResMat`, `res_struct.h:625-635`)

| Offset (from block) | Type | Field |
|---|---|---|
| 0x00 | u16 | `ofsDictTexToMatList` |
| 0x02 | u16 | `ofsDictPlttToMatList` |
| 0x04 | dict | material dictionary |
| `ofsDictTexToMatList` | dict | texture name → material index list |
| `ofsDictPlttToMatList` | dict | palette name → material index list |
| … | u8[] | index lists (material indices), referenced by the two binding dictionaries |
| … | MatData[] | material data |

**(ROM)** the three dictionaries are contiguous in this order; the index lists follow (texture lists then palette
lists); then 0 or 2 zero bytes to a multiple of 4; then the material data, contiguous, ending at `ofsShp`. Binding
entries: `numIdx` 1-3, `flag` 0 (the "bound" flag NitroSystem sets at run time, `kernel.c:813`).

### 8.2 Material data (`NNSG3dResMatData`, `res_struct.h:597-617`)

| Offset | Type | Field | Meaning |
|---|---|---|---|
| 0x00 | u16 | `itemTag` | 0 = standard (`:173-175`); the game's helpers skip others (`visual3d_context.cpp:947`) |
| 0x02 | u16 | `size` | bytes of this material, including the optional data |
| 0x04 | u32 | `diffAmb` | `DIF_AMB` command parameter (diffuse bits 0-14, vertex-colour flag 15, ambient 16-30) |
| 0x08 | u32 | `specEmi` | `SPE_EMI` parameter (specular 0-14, shininess-table flag 15, emission 16-30) |
| 0x0C | u32 | `polyAttr` | `POLYGON_ATTR` parameter |
| 0x10 | u32 | `polyAttrMask` | bits of `polyAttr` the material defines; the rest come from the global state |
| 0x14 | u32 | `texImageParam` | `TEXIMAGE_PARAM`; in the file only texgen/repeat/flip; completed by texture binding (§12) |
| 0x18 | u32 | `texImageParamMask` | not read by the game's MAT |
| 0x1C | u16 | `texPlttBase` | `TEXPLTT_BASE`; set by palette binding |
| 0x1E | u16 | `flag` | `NNSG3dMatFlag` (below) |
| 0x20 | u16 | `origWidth` | texture size the texture matrix was authored for |
| 0x22 | u16 | `origHeight` | |
| 0x24 | fx32 | `magW` | bound texture width / `origWidth` (set by binding) |
| 0x28 | fx32 | `magH` | |
| 0x2C | fx32 ×2 | scaleS, scaleT | if `TEXMTX_USE` and not `TEXMTX_SCALEONE` |
| next | fx16 ×2 | sin, cos of rotation | if `TEXMTX_USE` and not `TEXMTX_ROTZERO` |
| next | fx32 ×2 | transS, transT | if `TEXMTX_USE` and not `TEXMTX_TRANSZERO` |
| next | fx32 ×16 | effect matrix (4×4) | if `EFFECTMTX` |

The optional fields are read by `NNSi_G3dFuncSbc_MAT_InternalDefault` (`sbc_tm.c:561-598`) and skipped the same way
by ENVMAP/PRJMAP to reach the effect matrix (`:1856-1878`, `:2025-2047`). Note the effect-matrix skip does not test
`TEXMTX_USE`: the three texture-matrix parts are skipped according to their own flags. **(ROM)** `size` =
0x2C + the optional parts in every material.

`NNSG3dMatFlag` (`res_struct.h:570-587`): 0x0001 `TEXMTX_USE`, 0x0002 `TEXMTX_SCALEONE`, 0x0004 `TEXMTX_ROTZERO`,
0x0008 `TEXMTX_TRANSZERO`, 0x0010 `ORIGWH_SAME`, 0x0020 `WIREFRAME`, 0x0040 `DIFFUSE`, 0x0080 `AMBIENT`,
0x0100 `VTXCOLOR`, 0x0200 `SPECULAR`, 0x0400 `EMISSION`, 0x0800 `SHININESS`, 0x1000 `TEXPLTTBASE`,
0x2000 `EFFECTMTX`.

How MAT combines the material with the global state (`sbc_tm.c:521-559`):
- colour 0 = (global `prmMatColor0` & ~m) | (`diffAmb` & m), where m is built from flag bits 6-8: `DIFFUSE` →
  0x00007FFF, `AMBIENT` → 0x7FFF0000, `VTXCOLOR` → 0x00008000 (`matColorMask_`, `:479-489`);
- colour 1 likewise from flag bits 9-11 (`SPECULAR`, `EMISSION`, `SHININESS`) with the same masks;
- polygon attributes = (global & ~`polyAttrMask`) | (`polyAttr` & `polyAttrMask`), then the game's cull swap
  (`:538-556`, [nds-3d.md](nds-3d.md) §11);
- `texImageParam` and `texPlttBase` are taken whole.

If the resulting alpha (bits 16-20) is 0, the material is marked transparent and its shapes are not drawn
(`:632-661`); `WIREFRAME` is ignored (§7). Otherwise the game sends `DIF_AMB`, `SPE_EMI`, `POLYGON_ATTR`,
`TEXIMAGE_PARAM`, `TEXPLTT_BASE`, and the texture matrix if the result's `TEXMTX_SET` flag is set (Maya formula,
scaled by `magW`/`magH`; `g3d/src/cgtool/maya.c:225-499`). That flag and the `SCALEONE`/`ROTZERO`/`TRANSZERO`
result flags are **not reset between materials** (`sbc_tm.c:499-500`): see §7 for the consequences (a material
without `TEXMTX_USE` after one with it still sends a texture matrix; a component dropped by an earlier material
stays dropped).

**(ROM)** 5756 materials: `flag` 0x1FCE (5563), 0x1FCD (17, texture-matrix scale present), 0x3FCF (176, effect
matrix, the ENVMAP materials). So `DIFFUSE`, `AMBIENT`, `VTXCOLOR`, `SPECULAR`, `EMISSION`, `SHININESS` are set in
all: every colour bit comes from the material and the global material colours never show. `polyAttrMask`
0x3F1FF8FF and `texImageParamMask` 0xFFFFFFFF in all; `polyAttr` has no bits outside its mask. `magW`/`magH` 1.0,
`texPlttBase` 0, `WIREFRAME` never. Feature counts are in §16.

## 9. Shapes

Shape block `NNSG3dResShp` (`res_struct.h:695-701`): the shape dictionary, then shape data, then display lists.
`NNSG3dResShpData` (`:679-687`), 16 bytes:

| Offset | Type | Field |
|---|---|---|
| 0x00 | u16 | `itemTag` (0 standard) |
| 0x02 | u16 | `size` (16) |
| 0x04 | u32 | `flag`: 0x1 `USE_NORMAL`, 0x2 `USE_COLOR`, 0x4 `USE_TEXCOORD`, 0x8 `USE_RESTOREMTX` (`:663-670`) |
| 0x08 | u32 | `ofsDL`, from this shape data |
| 0x0C | u32 | `sizeDL`, bytes |

The display list is a geometry-command stream in packed format, sent as is (`NNS_G3dGeSendDL`, `g3d/src/gecom.c:292-328`:
by CPU word writes below 256 bytes, by DMA otherwise; same effect). Its format and every command are in
[nds-3d.md](nds-3d.md) §2-3.

**(ROM)** shape data contiguous right after the dictionary; display lists contiguous right after the last shape
data, 4-byte aligned, ending at the model's end; each list parses to exactly `sizeDL` and ends with one all-zero
word. The flags agree with the list contents (`USE_NORMAL` ⇔ NORMAL commands, `USE_COLOR` ⇔ COLOR,
`USE_TEXCOORD` ⇔ TEXCOORD); `USE_RESTOREMTX` and matrix commands never occur.

## 10. Envelope matrices

`NNSG3dResEvpMtx` (`res_struct.h:705-710`): an `MtxFx43` (inverse bind position matrix, 12 fx32) and an `MtxFx33`
(inverse bind normal matrix, 9 fx32), 84 bytes, at model + `ofsEvpMtx`, indexed by the NODEMIX envelope index
(`sbc_tm.c:1480-1482, 1509-1519`). Count is not stored. **(ROM)** absent from every model (`ofsEvpMtx = size`);
no NODEMIX. Skinning does not occur.

## 11. `TEX0` block

`NNSG3dResTex` (`res_struct.h:498-512`); field names in the game's own view: `texture_manager.cpp:32-55`.

| Offset (from block) | Type | Field | Notes |
|---|---|---|---|
| 0x00 | 8 | block header `"TEX0"`, size | |
| 0x08 | u32 | `texInfo.vramKey` | run-time; 0 in file |
| 0x0C | u16 | `texInfo.sizeTex` | texture data size / 8 (formats other than 4x4) |
| 0x0E | u16 | `texInfo.ofsDict` | = 0x3C (ROM); the code uses the fixed dictionary at 0x3C (`NNS_G3dGetTexNameByIdx`) |
| 0x10 | u16 | `texInfo.flag` | run-time "loaded" flag; 0 |
| 0x12 | u16 | `dummy_` | 0 |
| 0x14 | u32 | `texInfo.ofsTex` | texture data |
| 0x18 | u32 | `tex4x4Info.vramKey` | 0 |
| 0x1C | u16 | `tex4x4Info.sizeTex` | 4x4 texel data size / 8; the palette-index data is half as big |
| 0x1E | u16 | `tex4x4Info.ofsDict` | = 0x3C (ROM) |
| 0x20 | u16 | `tex4x4Info.flag` | 0 |
| 0x22 | u16 | `dummy_` | 0 |
| 0x24 | u32 | `tex4x4Info.ofsTex` | 4x4 texel data |
| 0x28 | u32 | `tex4x4Info.ofsTexPlttIdx` | 4x4 palette-index data |
| 0x2C | u32 | `plttInfo.vramKey` | 0 |
| 0x30 | u16 | `plttInfo.sizePltt` | palette data size / 8 (`NNS_G3dPlttGetRequiredSize`, `g3d/src/kernel.c:677-682`) |
| 0x32 | u16 | `plttInfo.flag` | 0x8000 `USEPLTT4`: the block has 4-colour palettes (`res_struct.h:464-469`); not read by the game. ROM: set in exactly the 52 blocks with a 4-colour texture, else 0 |
| 0x34 | u16 | `plttInfo.ofsDict` | palette dictionary |
| 0x36 | u16 | `dummy_` | 0 |
| 0x38 | u32 | `plttInfo.ofsPlttData` | palette data |
| 0x3C | dict | texture dictionary | |

**(ROM)** order and sizes are exact in every file: texture dictionary at 0x3C, palette dictionary right after it,
then texture data (`ofsTex`, `sizeTex`·8 bytes), 4x4 texel data (`sizeTex`·8 bytes, starting right after),
4x4 index data (4x4 `sizeTex`·4 bytes), palette data (`sizePltt`·8 bytes) ending at the block's (and file's) end.
Textures tile their region exactly, except that two textures may share the same image data (`glass` and `white` in
34 car models); two palettes share data once (`Tracks/sta/textureBatch`). Palettes are 16-byte aligned: each of the
87 4-colour palettes (8 bytes) is followed by 8 zero bytes. For 467 palettes the game's upload size (§11.2) is exactly
the stored span (to the next palette or the end of the data); 33 are stored shorter than the game uploads (29
256-colour palettes of 32-496 bytes, uploaded as 512; 3 A3I5 of 32 bytes, uploaded as 64; 1 16-colour of 16 bytes,
uploaded as 32): the upload then also copies the following palettes' bytes (for a palette stored last, bytes after
the palette data), but every texel indexes only the stored colours (checked by decoding with the palette cut at its
span).
Byte accounting therefore counts a palette as its upload size cut at the next palette.

### 11.1 Texture entry (`NNSG3dResDictTexData`)

`texImageParam` (`NNSG3dTexImageParam`, `res_struct.h:317-331`; register layout `sdk/hw/ARM9/ioreg_G3.h:891-928`):

| Bits | Field | Notes |
|---|---|---|
| 0-15 | image offset / 8 | from `ofsTex`, or from the 4x4 `ofsTex` for format 5 |
| 16-19 | repeat/flip | 0 in the dictionary (the material supplies them) |
| 20-22 | S size | width = 8 << n (`GXTexSizeS`, `sdk/gx/g3.h:416-427`) |
| 23-25 | T size | height = 8 << n |
| 26-28 | format | `GXTexFmt` (`sdk/gx/g3.h:450-461`): 1 A3I5, 2 4-colour, 3 16-colour, 4 256-colour, 5 4x4 compressed, 6 A5I3, 7 direct |
| 29 | colour 0 transparent | `GX_TEXPLTTCOLOR0_TRNS` (`g3.h:469-474`), for palette formats 2-4 (hw) |
| 30-31 | texgen | 0 in the dictionary |

`extraParam` (`NNSG3dTexImageParamEx`, `res_struct.h:341-351`): bits 0-10 original width, 11-21 original height,
31 "same as the S/T size". **(ROM)** all 587 textures: original size = S/T size, bit 31 set, other bits 0.

The game sizes a texture from `extraParam`'s width and height, not from S/T (`TextureManager::createTexture`,
`texture_manager.cpp:125-143`): bytes = w·h·2 (format 7), w·h/4 (formats 2 and 5), w·h/2 (format 3), w·h (others).
For format 5 the index data at `ofsTexPlttIdx` + image offset / 2 is (bytes / 2) long (`loadQueuedTextures`,
`texture_manager.cpp:384-394`; the VRAM address mapping matches `GX_COMP4x4_PLTT_IDX`, `sdk/gx/g3.h:622-623`).

### 11.2 Palette entry (`NNSG3dResDictPlttData`)

u16 offset of the palette in 8-byte units from `ofsPlttData`, u16 flag (bit 0: 4-colour palette, whose base
register is in 8-byte rather than 16-byte units, `bindMdlPltt_Internal_`, `kernel.c:1053-1060`). **(ROM)** bit 0
is set exactly for the 87 palettes of 4-colour textures.

Palette length is not stored. The game uploads (`TextureManager::getPaletteSize`, `texture_manager.cpp:297-334`):
format 4 → 0x200 bytes, 1 → 0x40, 3 → 0x20, 6 → 0x10, 2 → 8; for formats 5 and 7 (and any other) the distance to the
next palette in dictionary order, or to the end of the palette data for the last entry. (If the next entry's offset
is not greater, it uses "end of data − offset".) Colours are `GXRgb`.

### 11.3 Texel formats (hw)

The SDK headers give the format numbers only; the texel layouts are hardware facts (GBATEK). Rows are stored top to
bottom, texels left to right, little-endian, low bits first.

| Format | Bits/texel | Texel | Colour |
|---|---|---|---|
| 1 A3I5 | 8 | bits 0-4 palette index (32 colours), bits 5-7 alpha (3 bits; expanded to 5 bits as a·4 + a/2) | translucent |
| 2 4-colour | 2 | palette index | index 0 transparent if bit 29 |
| 3 16-colour | 4 | palette index | idem |
| 4 256-colour | 8 | palette index | idem |
| 5 4x4 compressed | 2 per texel + 16 per block | see below | |
| 6 A5I3 | 8 | bits 0-2 palette index (8 colours), bits 3-7 alpha (5 bits) | translucent |
| 7 direct | 16 | `GXRgb` + bit 15 alpha (0 transparent) | |

4x4 compressed: the image is 4×4-texel blocks in row-major block order; each block is one u32 in the texel data
(four bytes, one per row, 2 bits per texel, leftmost texel in the low bits) and one u16 in the index data at the
block's index: bits 0-13 palette offset in 4-byte units (2 colours) from the texture's palette base, bits 14-15
mode. With colours P0-P3 from that offset: mode 0: texel 0-2 = P0-P2, 3 = transparent; mode 1: 0 = P0, 1 = P1,
2 = (P0+P1)/2, 3 = transparent; mode 2: 0-3 = P0-P3; mode 3: 0 = P0, 1 = P1, 2 = (5·P0+3·P1)/8, 3 = (3·P0+5·P1)/8.
(hw; the exact per-channel rounding is to be checked against melonDS in L3.)

## 12. Material–texture–palette binding

NitroSystem's own binding (`bindMdlTex_Internal_`, `kernel.c:767-814`; `bindMdlPltt_Internal_`, `:1038-1071`) goes
through the model's texture→material and palette→material dictionaries: for each texture name, every listed material
gets the texture's dictionary `texImageParam` ORed in (plus the VRAM address) and `magW`/`magH` = actual size /
`origWidth`,`origHeight` (1.0 when equal); for each palette name, every listed material gets `texPlttBase` = the
palette's VRAM address in 16-byte units (8-byte for 4-colour palettes).

**The game does not call these.** `Model::bindTextures` (`model_resource.cpp:434-521`) does the same thing with its
own texture objects:
1. For each entry of the model's texture→material dictionary (in order), get a `Texture`: from this model's `TEX0`
   if it has one (`createTexture(this, textureData, i)` — note: by the *binding* dictionary's index *i*, used as an
   index into the `TEX0` texture dictionary, which is correct only when both list the same names in the same order;
   **(ROM)** they do in all 125 non-batch files with a `TEX0`, and the 3 batches have empty binding dictionaries),
   otherwise by name from other models (`findTexture`, §13). Missing textures are skipped. A decoder should check
   the order and report a file where it differs, since the game would then bind by position, not by name.
2. For each texture→material entry, find the `Texture` with that name; each listed material gets
   `texImageParam` = (material's bits 16-31) | ((texture's bits 16-31) + VRAM offset / 8), and
   `magW`/`magH` as above (from `extraParam`).
3. For each palette→material entry, find the `Texture` whose palette name equals it; each listed material gets
   `texPlttBase` = the texture's palette VRAM address / 16 (/ 8 for a 4-colour palette).

A texture's palette is **not** taken from the palette dictionary entry the model names: `createTexture` names the
palette after the texture: the texture name with `"_pl"` appended in the remaining space of the 16 bytes
(truncated; a 16-character texture name gets no suffix and its palette has the texture's own name)
(`texture_manager.cpp:144-159`), and looks that name up in the same `TEX0`'s palette dictionary.

For a viewer the result is simple: a material's texture is the texture its texture→material entry names, its
palette is that texture's `"_pl"` palette from the same `TEX0`, its repeat/flip/texgen come from the material and
format/size/colour-0 from the texture. **(ROM)** every palette→material name equals the game's palette name of the
texture bound to the same materials (5651 of 5651), and every palette in every `TEX0` is named after a texture by
this rule. 41 materials have no texture binding (untextured; `texImageParam` format 0).

## 13. The game's model loading (`src/resources/model_resource.cpp`)

- **Names.** Model names are lower-cased and `/` becomes `\` before anything sees them
  (`NameTable::normalize`, `src/resources/name_tables.cpp:127-141`; options `src/resources/name_table.h:159-163`).
  The file is `"graphics/" + name + ".nsbmd"` (`Model::load`, `:229-238`); the file system's lookup is
  case-insensitive (see [vfs.md](vfs.md)). Names: track pieces `Tracks/<env>/<piece>`, cars
  `Cars/<Env>/<skin>/lod<n>` and `Cars/<Env>/{lwheel,rwheel,shadow}`, sky `Sky/<env>/sky_<tod>`, texture batches
  `Tracks/<env>/textureBatch` (`src/overlay2/ov002_track_scene.cpp:246, 288`; `src/overlay2/ov002_player_car.cpp:247-255`).
- **Flags from the name** (`Model::load`, `:232-237`; `ModelTable::create`, `:210-223`): `isCar` if it contains
  `"cars"`, `isTrackOrMisc` if `"tracks"` or `"misc"`, `isTextureBatch` if `"texturebatch"` (the `"textureBatch"`
  test never matches after lower-casing).
- **Blocks.** §3. Then `.nsbta` and `.nsbma` are read whole if they exist and are non-empty (`Model::readWholeFile`,
  `:264-281`).
- **Material edits at load** (`Model::setupMaterials`, `:370-432`). They change the material data in memory, once,
  using the graphics manager's material colours *at load time* (a model stays cached, so later colour changes do
  not reach it). The details, which a faithful viewer reproduces, are in [nds-3d.md](nds-3d.md) §10.2.
- **Texture batches.** A batch model is registered with the texture manager, which creates a `Texture` (VRAM
  upload) for every texture of its `TEX0` (`TextureManager::registerModel`, `texture_manager.cpp:281-295`); the
  batch never binds its own materials (`bindTextures` returns at once, `:435-437`). Outside the canvas mode the
  batch's file data is then freed (`Model::load`, `:243-257`).
- **Texture lookup by name** (`TextureManager::findTexture`, `texture_manager.cpp:251-279`): first every registered
  (batch) model's `TEX0`, in registration order, creating the `Texture` on first use; then the manager's table of
  existing `Texture`s (up to 0x60), i.e. **textures created by any other model that has already bound its own
  `TEX0`**. Otherwise none (the material stays untextured).
- **Shop skin models.** `ShopSkinListScreen::loadSkinModel` (`src/overlay3/shop_skin_viewer.cpp:262-288`) builds
  `cars/<car>/<skin>/lod<lod>shop` (`:272`) and, if it exists, first keeps `cars/<car>/<skin>/lod1` and
  `cars/<car>/lwheel` loaded (`:273-274, 282-283`; `GraphicsManager::keepModel`,
  `src/graphics/graphics_manager.cpp:788-798`, loads the model and binds its textures with `modelAcquireTextures`,
  keeping its texture data since the argument is 1) and only then loads the `lod<n>shop` model
  (`:284`): this is how a `lod0shop` (no `TEX0`) finds its textures in the same skin's `lod1` and in the wheel model
  through the existing-texture table. Textures that only `lod0` has (`envmap`, `glass`, `CarDetails_s`) are **not**
  found: `lod0` is not loaded there (the screen first releases every model, `:267-268`).
- **Car viewer and race.** The car viewer releases every model and loads `cars/<car>/<skin>/lod<n>` alone
  (`CarViewerScreen::loadCarModel`, `src/overlay3/car_viewer.cpp:121-144`). A race car keeps `lod1` first, then each
  wheel (`lwheel`, `rwheel`) and, for the car named like environment 0 (`raceSetupGetEnvironmentName(raceSetup, 0)`,
  `:563`), its hub (`fl`, `fr`, `rl`, `rr`), then
  `shadow`; `lod3` is loaded but bound only when first shown (`PlayerCar::PlayerCar`,
  `src/overlay2/ov002_player_car.cpp:495-616`). The track's texture batch is registered before the cars.
- **When binding happens.** On the first user of the model (`modelAcquireTextures`, `:359-364`, called by
  `Visual3dContext::loadModelSlot`, `src/graphics/visual3d_context.cpp:518`); textures are released with the last
  user (`modelReleaseTextures`, `:350-355`). The bounding sphere is computed at the first binding (`:502-518`).
- **`_low` variants.** A track piece also loads `"<model>_low"` if that model exists
  (`trackPieceSetPosition`, `src/overlay2/ov002_track_piece.cpp:398-403`), and the race picks by distance: detail
  level 0 shows the full model, 1 and 2 the low model (1 keeps the full model when there is no low model), 3 neither
  (`trackPieceSetDetailLevel`, `:651-678`). Low models of the farthest pieces may be drawn with alpha 30
  (`trackPieceSetLowModelTranslucent`, `:684-693`). Nothing else distinguishes a `_low` file: it is an ordinary
  model.
- **Paint material.** For a material named `matt` (case-insensitive) on a visual with a shader, the game asks for the size
  of the model's `"custom_pl"` palette (`Model::getCustomPaletteSize`, `:531-542`) and makes a palette slot **only if it is
  not 0** (`Visual3dContext::loadModelSlot`, `src/graphics/visual3d_context.cpp:586-593`); the slot would then replace
  `texPlttBase` at draw (`PaletteMaterial::applyMaterial`, `src/graphics/palette_material.cpp:59`). **(ROM)** No model has a
  `custom_pl` palette, so no slot is made and `matt` is drawn with its texture's own palette. (The code that would fill a
  slot, `Model::fillPaletteVariant`, `:546`, is an empty stub.)

Texture resolution observed **(ROM)** (5651 texture→material entries), each model bound after the models the
screen that shows it has loaded before it (`tmds_core::nsbmd::bind::game_load_context`: the environment's batch for
track pieces; nothing for car `lod0` (car viewer) and `lod1`; `lod1` + `lwheel` for `lod<n>shop` (shop); `lod1` +
both wheels for `lod3` and hubs (race); the wheels for `rwheel`/`shadow`): 477 from the model's own `TEX0`; 4710
from the batch of the same `Tracks/<env>` directory; 374 existing textures of an earlier model (car `lod3`/hubs/
`lod0shop` from the skin's `lod1` and the wheels, including the stadium `tread32x64` from `Cars/Stadium/lwheel`);
**90 not found**: 8 `SpeedRailPattern` (desert sign pieces; in no file), 2 `StaRoadRaceD` (`testarrow` of the
desert and rally directories; only the stadium batch has it), and 80 in `lod0shop` models (16 skins each: desert
and rally `envmap` and `glass`, stadium `CarDetails_s`), which only the skin's `lod0` has. These are drawn
untextured unless something else left a texture of that name in the table (an open question for L3). (An earlier
count of 438 sibling textures assumed `lod0shop` could use `lod0`; the shop code does not load it.)

## 14. Model selection rules a viewer needs

- Use model 0 of the set (the game never uses another; the ROM has only one).
- Resolve textures by name with the order of §13, scoped to what the game would have loaded on the screen that
  shows the model (§13; `bind::game_load_context` + `bind::resolve_textures`). A viewer may offer a "find anywhere"
  fallback for the 90 entries the game leaves untextured, but should mark it as not what the game shows.
- Material colours, light masks and polygon attributes as edited at load ([nds-3d.md](nds-3d.md) §10.2), for a
  chosen scene preset.

## 15. Animation files (`.nsbta`, `.nsbma`, `.nsbca`)

- `.nsbta`/`.nsbma`: read whole next to the model (`Model::load`, `model_resource.cpp:240-241`); the animation count
  is the first block's dictionary `numEntry` (`Model::getAnimationCount`, `:523-528`); each animation is attached to
  the render object (`Visual3dContext::loadModelSlot`, `visual3d_context.cpp:531-557`) and advanced one frame per
  draw, wrapping (`drawVisual3dContext`, `:845-865`).
- `.nsbca`: `"graphics/" + name + ".nsbca"`, first animation of the file (`Animation::load`,
  `src/resources/animation.cpp:73-99`; `NNS_G3dGetAnmByIdx`, `g3d/src/binres/res_struct_accessor_anm.c:165-188`:
  block 0 at `headerSize`'s offset table entry 0, its dictionary gives each animation's offset from the block).
- Containers: same file header; block kinds `"SRT0"`/`"MAT0"`/`"JNT0"` with signatures `BTA0`/`BMA0`/`BCA0`
  (`res_struct.h:140-159`); animation structures `res_struct.h:1020-1682`.
- **(ROM)** no file with these extensions exists, in the VFS or in NitroFS. They are out of scope for M2; the game's
  NitroSystem build also has the `.nsbtp`/`.nsbva` handlers set to NULL (`g3d/TM_CHANGES.diff`, `anm.c` hunks).

## 16. Census (ROM)

All 1747 `.nsbmd` in `vfs.zip`, parsed with the layout above (`tmds-core::nsbmd`; asserted by
`crates/tmds-core/tests/nsbmd_corpus.rs`). Every file parses; every byte is accounted for by the structures and
zero padding (after the SBC to a multiple of 4: 1999 bytes; after the binding index lists: 2134 bytes; after the
4-colour palettes: 87 × 8 bytes); 35 regions are shared (34 `glass`/`white` image pairs, one palette).

| Item | Result |
|---|---|
| Files | 1747: Tracks 1455 (651 `_low`), Cars 265, Sky 9, Misc 9, EnvMaps 4, Particles 3, hud 1, Network 1 |
| Blocks | 1619 `MDL0` only; 128 `MDL0`+`TEX0`: car `lod0` ×48, car `lod1` ×48, `lwheel` ×3, sky ×9, texture batches ×3, Misc ×8, EnvMaps ×4, Particles ×3, hud ×1, Network ×1 |
| Models per file / nodes per model | 1 / 1 |
| Materials, shapes | 5756 each; per model 1-17 (median 3); `numShp` = `numMat` |
| Vertices / polygons (info) | 886 149 / 354 456; largest model 8382 / 2714; files 480 B - 312 KiB |
| Scaling rule, tex-matrix mode, SBC type | 0, 0, 0 everywhere |
| `posScale` | 1.0 (232 models), 2.0, 4.0 (791), 8.0, 16.0, 32.0, 128.0, 256.0 |
| SBC opcodes | NODEDESC[001] 1747, NODE 1747, MAT 5756, SHP 5756, POSSCALE 1515+1515, ENVMAP 176, BB 2, RET 1747 |
| Display-list commands | TEXCOORD 853 944, NORMAL 472 240, VTX_16 355 573, VTX_DIFF 173 623, VTX_XY 165 990, VTX_XZ 115 124, VTX_YZ 69 366, VTX_10 6473, COLOR 2272, BEGIN/END 80 782 each, NOP 104 063 (packet padding) |
| Primitives | triangle strips 52 614, quad strips 22 372, quads 3871, triangles 1925 |
| Not present | matrix commands in lists, `MTX_RESTORE`, envelopes, NODEMIX, BBY, CALLDL, PRJMAP, skinning, animations |
| Textures | 587 in 128 `TEX0` (197 distinct names): 4x4 217, A5I3 103, 256-colour 96 (35 with colour 0 transparent), 4-colour 87, 16-colour 76, A3I5 8, direct 0 |
| Texture sizes | 8×8 to 512×512 (48 at 512×512, 97 at 256×256, 114 at 64×64); non-square common |
| Palettes | 587, one per texture, named `<texture>_pl` |
| Light mask (file) | light 0 only: 4631; light 3 only: 1083; none: 42 |
| Polygon mode | modulate 5724; decal 32 (car `lights`, with depth test "equal") |
| Culling | back faces culled 5729; none 27 (car `blight`, RoadGrid, particles, cowboy) |
| Alpha / polygon ID / fog bit (file) | 31 / 0 / 0 in all (the game edits these, [nds-3d.md](nds-3d.md) §10.2) |
| Texgen | none 5563; texcoord with matrix 17 (scale 2 or 6: speed traps, StadiumScreen); normal (ENVMAP) 176, effect matrix identity |
| Repeat / flip | repeat S and T in all 5715 textured materials; flip never |
| Vertex-colour flag in `diffAmb` | set in all; shininess flag in `specEmi` clear in all |
| Shape flags | normal 5714, colour 2247, texcoord 5539, restore-matrix 0 |
| Draws (SBC run as the game does) | 5756; texture matrix at the draw: ENVMAP 176, loaded identity 352, loaded scale 93 (17 own + 76 left over from an earlier material, texgen 0), never set 5135 |
| Texture binding | own `TEX0` 477, batch 4710, existing 374, not found 90 (§13) |

## 17. Open questions

1. `StaRoadRaceD` (desert and rally `testarrow`), `SpeedRailPattern` (8 desert pieces) and the `lod0shop`
   textures only `lod0` has (`envmap`, `glass`, `CarDetails_s`) resolve to no texture where the game shows them
   (§13). Confirm in melonDS that they render untextured (or with a texture left in the table by an earlier
   screen); the viewer should show them untextured.
2. The car `matt` paint palette: settled (§13). A palette slot is made only for a model with a `custom_pl` palette, and no
   ROM model has one, so the texture's own palette is what the game shows.
3. Texel decoding details marked (hw) (A3I5 alpha expansion, 4x4 interpolation rounding) need an L3 check.
