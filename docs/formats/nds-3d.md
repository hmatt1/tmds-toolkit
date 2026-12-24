# DS 3D engine semantics for the model viewer

Status: spec for M2 (Phase A), written 2026-12-21; revised the same day after the spec gate (texgen units §7.3,
blend widths §7.4, car-viewer lights §10.3, lamps §11, lighting units §5, citations). Companion to [nsbmd.md](nsbmd.md): that document is the file
format; this one is what the commands and attributes in it *do*, and what TrackMania DS actually turns on. It is
the reference for a faithful renderer and for the L3 comparisons with melonDS.

Citation conventions are those of [nsbmd.md](nsbmd.md): `src/...` (game), `g3d/...` (NitroSystem in
`src/vendor/nns_g3d/`), `sdk/...` (`src/vendor/NitroSDK/include/nitro/...`, or `sdk-src/...` for
`src/vendor/NitroSDK/src/...`), **(hw)** for DS hardware behaviour taken from GBATEK because the SDK headers give
only names and bit positions, **(ROM)** for facts observed on the supported ROM. Statements marked (hw) are the
first things to check in L3.

## 1. Pipeline in one paragraph

The game's draw of a model (`drawRenderObj`, `g3d/src/sbc_tm.c:256-325`) loads the projection and camera
matrices, light vectors and colours, default material state and the visual's base matrix and scale into the geometry
engine (§4.1), then runs the model's SBC (`G3dDrawInternal_`, `sbc_tm.c:212-246`; [nsbmd.md](nsbmd.md) §7). The
SBC multiplies node transforms into the current matrix, sends each material's colours, polygon attributes and texture
parameters, and sends each shape's display list. Display lists are geometry-engine command streams (§2-3) that
define vertices with normals or colours and texture coordinates. The engine lights each vertex (§5), assembles
primitives, clips and culls them (§6), and the rendering engine rasterises with texturing (§7), alpha blending,
fog (§9) and the other global effects.

## 2. Geometry command stream

Display lists and the game's own command buffers use the **packed** format (hw; the SDK builds it with
`GX_PACK_OP`, `sdk/gx/g3.h:629-630`): one u32 holding up to four 8-bit opcodes (bits 0-7 = first), followed by
the parameter words of the first opcode, then of the second, and so on. Opcode 0x00 (NOP) has no parameters.
`NNS_G3dGeSendDL` writes such a list to the geometry FIFO unchanged (`g3d/src/gecom.c:292-328`).

Opcodes and parameter counts (`sdk/gx/g3.h:140-236`):

| Op | Name | Params | Op | Name | Params |
|---|---|---|---|---|---|
| 0x00 | NOP | 0 | 0x29 | POLYGON_ATTR | 1 |
| 0x10 | MTX_MODE | 1 | 0x2A | TEXIMAGE_PARAM | 1 |
| 0x11 | MTX_PUSH | 0 | 0x2B | TEXPLTT_BASE | 1 |
| 0x12 | MTX_POP | 1 | 0x30 | DIF_AMB | 1 |
| 0x13 | MTX_STORE | 1 | 0x31 | SPE_EMI | 1 |
| 0x14 | MTX_RESTORE | 1 | 0x32 | LIGHT_VECTOR | 1 |
| 0x15 | MTX_IDENTITY | 0 | 0x33 | LIGHT_COLOR | 1 |
| 0x16 | MTX_LOAD_4x4 | 16 | 0x34 | SHININESS | 32 |
| 0x17 | MTX_LOAD_4x3 | 12 | 0x40 | BEGIN_VTXS | 1 |
| 0x18 | MTX_MULT_4x4 | 16 | 0x41 | END_VTXS | 0 |
| 0x19 | MTX_MULT_4x3 | 12 | 0x50 | SWAP_BUFFERS | 1 |
| 0x1A | MTX_MULT_3x3 | 9 | 0x60 | VIEWPORT | 1 |
| 0x1B | MTX_SCALE | 3 | 0x70 | BOX_TEST | 3 |
| 0x1C | MTX_TRANS | 3 | 0x71 | POS_TEST | 2 |
| 0x20 | COLOR | 1 | 0x72 | VEC_TEST | 1 |
| 0x21 | NORMAL | 1 | 0x23 | VTX_16 | 2 |
| 0x22 | TEXCOORD | 1 | 0x24-0x28 | VTX_10, VTX_XY, VTX_XZ, VTX_YZ, VTX_DIFF | 1 each |

Any other opcode byte is invalid; a decoder rejects it. **(ROM)** Shape display lists contain only NOP, BEGIN_VTXS,
END_VTXS, NORMAL, COLOR, TEXCOORD and the six vertex commands; NOPs only fill the tail of a packet, and every list
ends with one all-zero word ([nsbmd.md](nsbmd.md) §9, §16). A viewer may still support the matrix commands
(MTX_RESTORE, MTX_SCALE …) for non-ROM files, but rejecting them is acceptable for M2.

## 3. Display-list commands

Field layouts are from the register definitions (`sdk/hw/ARM9/ioreg_G3.h`, named below) and the SDK packing
macros (`sdk/gx/g3.h:560-682`, `sdk/gx/gxcommon.h:132-135`).

| Command | Parameter layout | Value |
|---|---|---|
| VTX_16 | word 0: X bits 0-15, Y bits 16-31; word 1: Z bits 0-15 (`REG_G3_VTX_16_*`) | fx16 (1.3.12) each |
| VTX_10 | X bits 0-9, Y 10-19, Z 20-29 (`ioreg_G3.h:623-656`; `GX_VECVTX10`, `g3.h:586-589`) | signed 3.6 each, i.e. value × 64 = fx16 |
| VTX_XY | X bits 0-15, Y 16-31 (`ioreg_G3.h:676-697`; `GX_PACK_VTXXY_PARAM`, `g3.h:664`) | fx16; Z kept from the previous vertex (hw) |
| VTX_XZ | X bits 0-15, Z 16-31 (`REG_G3_VTX_XZ_*`; `g3.h:665`) | fx16; Y kept (hw) |
| VTX_YZ | Y bits 0-15, Z 16-31 (`REG_G3_VTX_YZ_*`; `g3.h:666`) | fx16; X kept (hw) |
| VTX_DIFF | dX bits 0-9, dY 10-19, dZ 20-29, signed (`ioreg_G3.h:790-811`) | units of 1/4096 (the SDK packs fx values masked, without shifting, range −0x200..0x1FF: `GX_VECVTXDIFF`, `g3.h:595-608`); added to the previous vertex (hw) |
| NORMAL | X bits 0-9, Y 10-19, Z 20-29, signed (`ioreg_G3.h:509-530`) | signed 0.9 (value / 512); `GX_VECFX10` takes fx >> 3 |
| COLOR | `GXRgb` in bits 0-14 (`ioreg_G3.h:486-495`) | sets the vertex colour directly |
| TEXCOORD | S bits 0-15, T bits 16-31, signed (`ioreg_G3.h:547-568`) | 1.11.4 texels (`GX_ST`: fx32 >> 8, `g3.h:614-616`) |
| BEGIN_VTXS | bits 0-1 primitive (`ioreg_G3.h:1147-1148`) | 0 triangles, 1 quads, 2 triangle strip, 3 quad strip (`GXBegin`, `g3.h:277-284`) |
| END_VTXS | — | no effect on drawing (hw) |

Vertex state (hw): a vertex command emits a vertex with the current colour, texture coordinate and (transformed)
position; "previous vertex" for VTX_XY/XZ/YZ/DIFF is the last vertex *coordinates sent* (before transformation).
Primitive assembly (hw): triangles take vertices 3 at a time, quads 4 at a time; in a triangle strip, triangle *k*
uses vertices *k*, *k*+1, *k*+2 with the first two swapped for odd *k*, so all triangles keep the strip's facing (as
in OpenGL); a quad strip forms (v0,v1,v3,v2), (v2,v3,v5,v4), … (as OpenGL quad strips).
Quads are planar-assumed and split by the hardware; a viewer can split each quad into two triangles along one
diagonal (L3 to confirm visual equivalence on the ROM's quads).

Positions are fx16 in the model's units *before* the POSSCALE scale (§4.2): the SBC multiplies by `posScale`
(1-256 in the ROM) so that fx16's ±8 range covers the model.

## 4. Matrices

### 4.1 Engine model (hw) and what the game loads

The engine keeps a projection matrix, a position matrix, a directional ("vector") matrix used for normals and light
vectors, and a texture matrix; `MTX_MODE` selects which commands affect (`GXMtxMode`, `sdk/gx/g3.h:244-251`: 0
projection, 1 position, 2 position and vector, 3 texture). In mode 2, loads and multiplies affect both position and
vector matrices, but `MTX_SCALE` affects only the position matrix (hw). Matrices act on row vectors: a point is
`v · M` with translation in the fourth row (the SDK's `MtxFx43` layout `_30.._32`), and a multiply command makes the
new matrix apply *first*: C ← N · C (hw). The position/vector stack has 31 slots (store/restore index 0-30,
`sdk/gx/g3.h:261-272`).

Before each model, `drawRenderObj` copies the visual's 4×3 matrix (rotation and translation) and scale into
NitroSystem's global state (`sbc_tm.c:308-317`) and sends the global command block with `NNS_G3dGlbFlushP_TM`
(`g3d/src/glbstate.c:236-240`; block layout `g3d/include/nnsys/g3d/glbstate.h:105-131`, filled by
`NNS_G3dGlbInit`, `glbstate.c:85-167`, and by the game). In order:

1. `MTX_MODE` projection, `MTX_LOAD_4x4` projection matrix (the layer camera's `NNS_G3dGlbPerspectiveW`,
   `src/graphics/graphics_manager.cpp:1132`; orthographic for the HUD backing, `src/graphics/hud_backing.cpp:77-79`);
2. `MTX_MODE` position+vector, `MTX_LOAD_4x3` camera matrix (`NNS_G3dGlbLookAt`, `:1153`);
3. four `LIGHT_VECTOR` (the light directions are therefore transformed by the camera rotation: given in world
   space, used in view space) (hw for the transformation);
4. `DIF_AMB`, `SPE_EMI`, `POLYGON_ATTR` (the global defaults below), `VIEWPORT`;
5. four `LIGHT_COLOR`;
6. `MTX_MULT_4x3` base rotation+translation (the visual's matrix), `MTX_SCALE` base scale (the visual's scale),
   `TEXIMAGE_PARAM` 0.

Global defaults (`NNS_G3dGlbInit`, `glbstate.c:126-141`): colour 0 = diffuse and ambient RGB(16,16,16) with the
vertex-colour flag; colour 1 = specular and emission RGB(16,16,16) with the shininess flag; polygon attributes =
all four lights, modulate, cull back faces, ID 0, alpha 31. Every ROM material overrides all of these bits
([nsbmd.md](nsbmd.md) §8.2), so they never show.

### 4.2 What the SBC adds

- `NODEDESC` (`sbc_tm.c:858-969`; scaling rule 0, `g3d/src/cgtool/basic.c:59-103`): with translation and rotation,
  `MTX_MULT_4x3` [R | T]; translation only, `MTX_TRANS`; rotation only, `MTX_MULT_3x3`; then `MTX_SCALE` (Sx, Sy,
  Sz) unless the scale is one. Then `MTX_STORE` to the destination slot ([001]). Scaling rule 1 (Maya,
  `g3d/src/cgtool/maya.c:71-136`) adds the parent's inverse scale first; not used in the ROM.
- `POSSCALE` [000] `MTX_SCALE` (posScale ×3) before the shapes, [001] `MTX_SCALE` (invPosScale ×3) after
  (`sbc_tm.c:1745-1765`).
- `BB` (`sbc_tm.c:998-1206`): under the game's flush (neither the "VP" nor "WVP" variants), it pushes the
  projection matrix, sets it to identity, reads back the clip matrix (= the current position matrix including the
  camera), and replaces the current matrix by one with an identity rotation (X axis negated when the game's mirror
  flag is set, `:1108-1112`), that matrix's translation, and a scale equal to the lengths of its three rows; then
  pops the projection. The model is thus drawn facing the camera with the node's position and scale. `BBY`
  (`:1235-1454`) keeps the Y axis instead; not in the ROM.
- `ENVMAP`: texture matrix, §7.3.

So, for the ROM's models, a vertex is transformed (row-vector order) as

`clip = v · Scale(posScale) · NodeSRT · Scale(visual) · [VisualRot | VisualTrans] · Camera · Projection`

and a normal as `n · NodeRot · VisualRot · CameraRot` (no scales, hw). For the two billboard models, the part up to
`Camera` is replaced as described for `BB`.

## 5. Lighting

**Inputs.** Light *i* (0-3): direction from `LIGHT_VECTOR` (bits 0-29 three signed 0.9 values, bits 30-31 the light
number, `sdk/hw/ARM9/ioreg_G3.h:1048-1073`) and colour from `LIGHT_COLOR` (`GXRgb` + light number,
`GX_PACK_LIGHTCOLOR_PARAM`, `sdk/gx/g3.h:641-643`). Material: `DIF_AMB` (diffuse bits 0-14, bit 15 "set vertex
colour", ambient 16-30, `ioreg_G3.h:962-987`) and `SPE_EMI` (specular 0-14, bit 15 "use shininess table", emission
16-30, `ioreg_G3.h:1005-1030`). Enabled lights: polygon attribute bits 0-3.

**When colour is computed (hw).** `DIF_AMB` with bit 15 set also sets the current vertex colour to the diffuse
colour. `COLOR` sets the vertex colour. `NORMAL` computes the vertex colour from the lights enabled in the polygon
attributes, the material colours and the normal transformed by the vector matrix; with no light enabled the result
is the emission colour only. Shapes without normals keep the colour from `DIF_AMB`/`COLOR`.

**Formula (hw, as GBATEK gives it; the exact fixed-point steps are to be matched against melonDS in L3).** One unit
domain throughout:

- colours are the 5-bit integers 0-31 of the `GXRgb` values: light colour *Lc*, material diffuse *D*, ambient *A*,
  specular *S*, emission *E* (per channel);
- vectors are real values: N = the normal sent with `NORMAL` (signed 0.9, value / 512) transformed by the vector
  matrix, L*i* = the light direction sent with `LIGHT_VECTOR` (signed 0.9) transformed by the vector matrix at the
  time it was sent (§4.1), both treated as given (the hardware does not renormalise them);
- levels are fractions in [0, 1]: diffuse level *d* = clamp(−L·N, 0, 1); half vector H = (L + (0, 0, −1)) / 2;
  shininess level *s* = clamp((−H·N)², 0, 1) where −H·N < 0 counts as 0;
- with `SPE_EMI` bit 15 set, *s* is replaced by `table[i] / 256` with i = clamp(floor(*s*·128), 0, 127) (the table
  has 128 bytes, indexed by the hardware's 8-bit level halved (hw); entries 0-255, so the output is in [0, 1));
- a material colour times a light colour is normalised by 32 (the product of two 5-bit values, hw).

Per channel: vertex colour = min(31, *E* + Σ over enabled lights (*Lc*·*S*·*s* + *Lc*·*D*·*d* + *Lc*·*A*) / 32).
The result is a 5-bit colour (the vertex colour, §7.4). The exact truncation points (per term or on the sum, /32 vs
/31) are the L3 question of §13.

**The game's shininess table** (`GraphicsManager::initialize`, `src/graphics/graphics_manager.cpp:427-438`,
loaded with `G3_Shininess`, `sdk-src/gx/src/g3imm.c:234`): 128 bytes; entry *i* < 127 starts from x = 2*i* + 1 and
is multiplied by x and shifted right by 8, eight times, truncating to 16 bits at each step (≈ 256·(x/256)⁹); entry
127 is 255. It applies only to materials with `SPE_EMI` bit 15 set: the game sets that bit on every car material
(`Model::setupMaterials`, `src/resources/model_resource.cpp:392`), and it is clear in every ROM file **(ROM)**.

**Colour conversions in the game.** Light and material colours are given as `FxColor` (fx32 per channel, 1.0 =
0x1000) and converted to 5 bits by integer division by 0x84 (132): `GraphicsManager::setLight`
(`graphics_manager.cpp:1187-1190`), `Model::setupMaterials`' `toRgb` (`model_resource.cpp:366-368`),
`setClearColor` (`graphics_manager.cpp:765-768`), `setFog` (`:1696-1701`). Light directions are fx32 vectors
truncated to fx16 (`setLight`, `:1188`) and packed to signed 0.9 by dropping 3 bits (`NNS_G3dGlbLightVector`,
`glbstate.c:443-456`; `GX_PACK_LIGHTVECTOR_PARAM`, `g3.h:638-640`).

## 6. Polygon attributes and visibility

`POLYGON_ATTR` (`sdk/hw/ARM9/ioreg_G3.h:828-869`; enums `sdk/gx/g3.h:326-385`):

| Bits | Field | Meaning |
|---|---|---|
| 0-3 | light enable | lights 0-3 (`GXLightMask`) |
| 4-5 | polygon mode | 0 modulate, 1 decal, 2 toon/highlight, 3 shadow (`GXPolygonMode`) |
| 6 | render back faces | `GXCull` values: 0 = show neither, 1 "cull front" = bit 6 only, 2 "cull back" = bit 7 only, 3 both |
| 7 | render front faces | |
| 11 | translucent depth update | translucent pixels write depth (hw) |
| 12 | far-plane intersecting | polygons crossing the far plane are clipped and drawn instead of removed (hw) |
| 13 | 1-dot polygons | draw polygons smaller than one dot (hw: subject to the 1-dot depth register) |
| 14 | depth test equal | pass when depths are equal (within a small tolerance, hw) instead of "less" |
| 15 | fog | the pixel is fogged (§9) |
| 16-20 | alpha | 31 opaque, 1-30 translucent, 0 wireframe (hw); NitroSystem never draws a shape whose material alpha is 0 (`sbc_tm.c:632-661`) |
| 24-29 | polygon ID | used for translucency, shadows and edge marking |

Facing (hw): a polygon's front side is determined by the winding of its vertices on screen; see §13 (open question
on the exact convention). The game swaps bits 6 and 7 when it draws a visual whose `swapCulling` flag is set (only
when exactly one is set, `sbc_tm.c:538-556`), and flips billboards for its mirror mode (§4.2).

Translucency and sorting (hw): what decides is the pixel's **combined** alpha after texture blending (§7.4), not
the texel's or the polygon's alone. A pixel whose combined alpha is 0 is not drawn; 31 is opaque; 1-30 is
translucent. In modulate (and toon) mode the combined alpha is `((At+1)(Av+1) − 1)/32`, so a texel with alpha 0
(palette index 0 with the colour-0 flag, 4x4 index 3 in modes 0 and 1, a direct texel with bit 15 clear, A3I5/A5I3
alpha 0) is never drawn, whatever the polygon alpha (`((0+1)(Av+1) − 1)/32 = 0` for every `Av` in 0..31), and a
texel or polygon alpha of 1-30 makes the pixel translucent. In decal mode the combined alpha is the polygon alpha `Av` whatever the texel's: a transparent texel
shows the vertex colour (§7.4), and only the polygon alpha makes the pixel translucent or invisible. Untextured
pixels have the polygon alpha. Translucent polygons are drawn after opaque ones and alpha-blended (the game enables
blending, §10.1), either sorted by screen Y (automatic sort mode) or in command order (manual sort mode). **The game always
uses manual mode:** `drawFrame` passes `manualSort` to `G3_SwapBuffers` every frame (`graphics_manager.cpp:1048`); the
constructor clears it, but `setManualSort(1)` is called at start-up (`src/core/application.cpp:138`) and on entering a race
(`src/core/in_game_mode.cpp:171`), and nothing clears it again. So translucent polygons blend in the order the game draws its
models ([cars.md](cars.md) §2.7 for races). A translucent pixel is not drawn over a
translucent pixel with the same polygon ID. Without bit 11, translucent pixels do not update depth.

The game renders with W-buffering (`GX_BUFFERMODE_W`, `graphics_manager.cpp:471, 1059`) and clears depth to 0x7FFF
with clear polygon ID 63 (`setClearColor`, `:765-768`).

## 7. Texturing

### 7.1 `TEXIMAGE_PARAM` and `TEXPLTT_BASE`

`TEXIMAGE_PARAM` (`ioreg_G3.h:891-928`; enums `g3.h:390-491`): bits 0-15 VRAM address / 8; 16 repeat S; 17 repeat
T; 18 flip S; 19 flip T; 20-22 width 8 << n; 23-25 height 8 << n; 26-28 format; 29 colour 0 transparent; 30-31
texgen (0 none, 1 texcoord, 2 normal, 3 vertex). `TEXPLTT_BASE` (`ioreg_G3.h:949-950`): palette VRAM address / 16,
or / 8 for 4-colour textures (`G3_MakeTexPlttBaseParam`, `g3.h:774-791`). A viewer does not need VRAM addresses: a
material's texture and palette are the ones bound by name ([nsbmd.md](nsbmd.md) §12). Format 0 means untextured.

### 7.2 Coordinates, wrapping

Texture coordinates are in texels with 4 fraction bits (§3); a viewer divides by the texture size. Wrapping per axis
(hw): repeat off clamps to the edge texel; repeat on wraps; flip with repeat mirrors every other repeat (flip
without repeat has no effect). **(ROM)** every textured material repeats in S and T and never flips.

### 7.3 Texgen and the texture matrix

(hw) With texgen 0 the coordinates are used as given. With texgen 1 the texture matrix transforms
(S, T, 1/16, 1/16). With texgen 2 (normal) the coordinates, in texels, are `(N · M3x3) / 16 + (S, T)`: N is the
normal as sent with `NORMAL` (in the command's input space, value / 512), M3x3 the texture matrix's upper-left 3×3
(columns 0 and 1) as real values (fx32 / 4096), and (S, T) the last `TEXCOORD` in texels; the product is thus in
1/16-texel units. Texgen 3 (vertex) is the same with the vertex position: `(V · M3x3) / 16 + (S, T)`. The 1/16 is
what NitroSystem assumes: ENVMAP loads Scale(8·w, −8·h, 16) and `TEXCOORD` (w/2, h/2) so that a unit normal spans
half the texture (`sbc_tm.c:1839-1840`), and PRJMAP loads 8·w, −8·h with the translation divided by 16 into
`TEXCOORD` (`sbc_tm.c:2000-2003`, `:2106`).

The texture matrix comes from:
- **Material texture matrix** (`TEXMTX_USE`): MAT sends `MTX_MODE` texture, `MTX_LOAD_4x4` the matrix computed by
  `NNSi_G3dSendTexSRTMaya` (`g3d/src/cgtool/maya.c:460-499`; the eight cases at `:225-420` by which of scale,
  rotation and translation are identity), then scaled by `magW`/`magH` (`texmtxScale_`, `:436-451`), and returns to
  position+vector mode. The game always uses the Maya formula (`sbc_tm.c:654-655`). **(ROM)** only two cases occur:
  identity (all three flags set; the 176 ENVMAP materials) and scale only (17 materials, scale 2 or 6), for which
  the result is S′ = S·scaleS and T′ = T·scaleT + (1 − scaleT)·origHeight (in texels; derived from `texmtxCalc_flagTR_`,
  `maya.c:381-393`). A decoder should reproduce `maya.c`'s integer arithmetic exactly for the other cases (L2 against
  the host-built function).
- **ENVMAP** (`sbc_tm.c:1784-1924`), after the material's MAT (which already loaded the identity texture matrix in
  the ROM): forces texgen 2 (re-sending `TEXIMAGE_PARAM` if needed); in texture mode multiplies by
  Scale(8·w, −8·h, 16) and sets `TEXCOORD` (w/2, h/2), with w, h = the material's `origWidth`, `origHeight`; multiplies
  by the material's effect matrix if present (identity in all 176 ROM materials); multiplies by the current vector
  matrix's 3×3 (read back from the engine; under the game's flush it maps joint space to view space); returns to
  position+vector mode. Derived result for the ROM: s = w/2 + w/2·N*x*, t = h/2 − h/2·N*y*, with N the view-space
  normal: a sphere map that puts the texture's centre where the normal faces the viewer. Used by car bodies/windows
  and some stadium pieces ([nsbmd.md](nsbmd.md) §16).
- `PRJMAP` (`sbc_tm.c:1942-2114`) is not in the ROM.

### 7.4 Combining texture and vertex colour (hw)

RGB and alpha have different widths. RGB channels are expanded to 6 bits (c₆ = 2c₅ + 1 if c₅ > 0 else 0);
alpha stays 5 bits (0-31). Cₜ, Aₜ are the texel's colour and alpha, Cᵥ the vertex colour (§5), Aᵥ the polygon
alpha (§6).

- Modulate: C = ((Cₜ+1)(Cᵥ+1) − 1)/64 per RGB channel (6-bit result); A = ((Aₜ+1)(Aᵥ+1) − 1)/32 (5-bit result).
- Decal: C = (Cₜ·Aₜ + Cᵥ·(31 − Aₜ))/32 per RGB channel, except Aₜ = 0 gives Cᵥ and Aₜ = 31 gives Cₜ exactly;
  A = Aᵥ.
- Untextured polygons use the vertex colour and the polygon alpha.

Texel alpha: A3I5 and A5I3 give it per texel (A3I5's 3 bits expanded to 5 as in [nsbmd.md](nsbmd.md) §11.3); direct and the
transparent indices give 0 or 31; others 31.
(**ROM**) the decal materials are the 32 car `lights` materials, drawn with depth test "equal" over the body.

Texel formats and 4x4 decoding: [nsbmd.md](nsbmd.md) §11.3.

## 8. Toon, highlight and shadow polygons

Polygon mode 2 uses the toon table (32 `GXRgb` entries) indexed by the vertex colour's red component: in toon
shading mode the table colour replaces the vertex colour, in highlight mode it is added after modulation (hw). The
game selects **toon** shading (`G3X_SetShading(GX_SHADING_TOON)`, `graphics_manager.cpp:413`; DISP3DCNT bit 1,
`sdk/hw/ARM9/ioreg_G3X.h:856`) but never sets the toon table: `G3X_InitTable` clears 96 bytes from the fog table at
0x360 (`sdk-src/gx/src/g3x.c:629-641`), which also covers the toon table at 0x380 (`ioreg_G3X.h:156, 306`), and no
game code writes it. **(ROM)** no material uses mode 2, so the toon table never shows.

Shadow polygons (mode 3) implement shadow volumes (hw: polygon ID 0 marks the mask, other IDs draw where the mask
is set and IDs differ). The game draws them only through `drawShadowVolume` (§11) and for materials named
`shadowback`/`shadowfront` (§10.2), none of which exist in the ROM.

## 9. Fog, edge marking, anti-aliasing, alpha test, clear colour

- **Fog** (hw): for pixels whose polygon has attribute bit 15 (or the clear plane with its fog bit), a density is
  read from the 32-entry fog table by the pixel's depth relative to `FOG_OFFSET`, with each entry spanning a depth
  step set by the fog shift, interpolated between entries; density 0-127 blends the pixel towards the fog colour
  and fog alpha (colour+alpha mode) or the alpha only. Game settings: table entries 4·*i* for *i* = 0..31 (a linear
  ramp 0..124, `graphics_manager.cpp:439-443`); colour from `config/tracks` (numbers 0-2) with fog alpha 0
  (`setFog`, `:1696-1701`; `trackSceneLoadConfig`, `src/overlay2/ov002_track_scene.cpp:481-483`); each frame
  `G3X_SetFog(enabled, colour+alpha, slope, offset)` (`drawFrame`, `graphics_manager.cpp:886`;
  `sdk-src/gx/src/g3x.c:392-416`). Defaults: disabled, slope 3, offset 0x400 (constructor, `:355-356`). The race
  enables it with slope 1 (`GX_FOGSLOPE_0x4000`, `sdk/gx/g3x.h:153-163`) and offset 0x60 (`trackSceneSetLights`,
  `ov002_track_scene.cpp:327`). The fog bit is set at load on every material except sky materials (§10.2); the
  clear plane is not fogged (`setClearColor` passes fog FALSE, `graphics_manager.cpp:766-767`).
- **Edge marking**: off (`graphics_manager.cpp:415, 884`). The edge colour table is cleared and never set.
- **Anti-aliasing**: on (`:414`). (hw: polygon edges are blended with what is behind.)
- **Alpha test**: off (`:417, 882`). **Alpha blending**: on (`:418, 883`).
- **Clear colour**: `setClearColor` (`:765-768`): colour (each component / 132), alpha a·31/0x1000, depth 0x7FFF,
  polygon ID 63. Black, alpha 0 at start (`:444-445`) and in races; white with alpha 31 in the car viewer
  (`src/overlay3/car_viewer.cpp:66`), white with alpha 0 in the skin and block shops
  (`src/overlay3/shop_skin_viewer.cpp:199`, `src/menus/shop_block_list_screen.cpp:187`).

## 10. What the game enables

### 10.1 Global state

Set once in `GraphicsManager::initialize` (`graphics_manager.cpp:399-471`) after `NNS_G3dInit` (`G3X_Init` +
`NNS_G3dGlbInit`, `g3d/src/util.c:249-264`; `G3X_Init`, `sdk-src/gx/src/g3x.c:154-220`), and partly every frame in
`drawFrame` (`:881-887`):

| State | Value |
|---|---|
| Shading mode | toon (no effect, §8) |
| Anti-aliasing / edge marking / alpha test / alpha blend | on / off / off / on |
| Buffering, sorting | W-buffer, **manual** translucent sort: command order (passed every frame, `:1048`; §6) |
| Shininess table | §5 |
| Fog | §9 |
| Lights at start | 0: direction (−1,−1,−1)/√3 (fx −0x93D each), colour 31 (white); 1: (1,1,1)/√3, colour 12; 2: (0,−1,0), colour 3; 3: (0, 0x0FFF/0x1000, 0), colour 3 (`:446-469`) |
| Material colour slots | four slots (ambient, diffuse, specular `FxColor`, light mask); start as white (`FxColor` default, `src/graphics/graphics_manager.h:70`) with light mask 1 (`graphics_manager.cpp:372-374`); set by `setMaterialColors` (`:1677-1684`) |

### 10.2 Material edits at load (`Model::setupMaterials`, `src/resources/model_resource.cpp:370-432`)

Applied once per model, when it is loaded, to its materials in memory, using the colour slots **as they are at that
moment** (slot 0 for every model's light mask and for cars; slot 1 for track and misc models). For each material
*i* with name *n* (comparisons case-insensitive except the sky prefix):

1. If its light mask is non-zero, it becomes slot 0's light mask (`:377-379`).
2. Unless *n* starts with `sky0`, `Sky0` or `SKY0`: set fog (bit 15) and far-plane (bit 12) (`:380-384`). **(ROM)**
   the sky materials are `sky01` and `sky02`; both bits are inside every ROM material's `polyAttrMask`, so they take
   effect.
3. Car models (name contains `cars`): polygon ID 2; ambient, specular, diffuse = slot 0's colours; `SPE_EMI` bit 15
   (shininess table) on (`:385-392`). `lights`/`light`: alpha 4. `underside`: ambient 0x0842, specular 0, diffuse
   0x0842 (`:393-399`).
4. Otherwise, track and misc models (name contains `tracks` or `misc`): ambient, specular, diffuse = slot 1's colours,
   with specular 0 for `Cliff`, `DirtRoad_LOD`, `DirtRoad`, `RallyGrass`, `RallyTroncs`, `Trunk2`, `Trunk`,
   `WoodToDirt`, `Foliage`, `GrassBorder1`, `GrassBorder2`, and specular halved (each component >> 1) for `dunes`;
   light mask 0xC (lights 2 and 3) **unconditionally**, also for materials whose file mask is 0 (unlike step 1, which
   only rewrites non-zero masks; `:418` vs `:377-379`), and regardless of slot 1's own mask (`:400-419`).
5. Any model: `tracklight`: `diffAmb` = 0x7FFF7FFF (white diffuse and ambient, no vertex-colour flag);
   `shadowback`: shadow mode, alpha 12, both faces, polygon ID 3, no lights; `shadowfront`: shadow mode, alpha 12,
   back faces only, ID 0, no lights (`:421-430`; values from the two masks written there).

The colour setters change only the colour bits (`NNS_G3dMdlSetMdlDiff`/`Amb`/`Spec`, `g3d/src/model.c:98-152`),
the light setter bits 0-3 (`:182-194`), ID and alpha their fields (`:245-278`). They write the material data and
do not touch the material's flag, so an edit reaches the engine only where MAT's masks let the material's value
through (colour masks from flag bits 6-11, `polyAttrMask`; [nsbmd.md](nsbmd.md) §7, §8.2): a renderer should apply the
edits to the material data and then run MAT (the viewer's adapter does), not edit the registers MAT produced. Emission is never changed (it stays
as in the file). Other models (Sky, EnvMaps, Particles, hud, Network) keep their file colours.

**(ROM)** of these names, `lights` (64 car materials), `Cliff` 65, `DirtRoad_LOD` 41, `DirtRoad` 45,
`RallyGrass` 113, `RallyTroncs` 23, `Trunk2` 4, `Trunk` 4, `WoodToDirt` 2, `Foliage` 23, `GrassBorder1` 70,
`GrassBorder2` 87 and `dunes` 2 occur; `light`, `underside`, `tracklight`, `shadowback`, `shadowfront` do not.

### 10.3 Scene presets

What each screen sets before loading its models (colours shown as the 5-bit values after division by 132). Lights
and slots a screen does not set keep whatever the previous screen left (§13).

| Screen | Light setup | Colour slots | Other |
|---|---|---|---|
| Race (`trackSceneSetLights`, `ov002_track_scene.cpp:312-328`; per frame `trackSceneUpdate`, `:367-382`) | 0 and 1: direction normalize(−0x0FFF, −0x13FF, 0), white; 2 and 3: normalize(0x800, −0x1A65, 0x800), white. Each frame: light 1 = normalize(f*x*, −0x2665, f*z*) colour 6, light 2 = normalize(f*x*, −0x0665, f*z*) colour 12, with f = the camera's forward row (x, z) normalised | slot 0 (cars): `config/tracks` entry `<env>_<tod>` numbers 3-11, mask 3; slot 1 (tracks/misc): numbers 15-23, mask 0xC (`trackSceneLoadConfig`, `:469-513`) | fog on (§9); sky scaled (0x1B85, 0x1800, 0x1B85) and turned by number 24 × 0x29 per frame (`:250, 384-393, 505`) |
| Car viewer (`CarViewerScreen::enter`, `src/overlay3/car_viewer.cpp:60-93`; per frame `VehicleSelectScreen::updateCarView`, `src/overlay3/vehicle_select.cpp:359-398`) | enter: light 0 normalize(0, −0x17FF, −0x0FFF), white. **Every frame** lights 0 and 1 are overwritten from the camera's horizontal forward f = normalize(cam.`_20`, 0, cam.`_22`) (the camera matrix's row 2 = eye → target, `mtxLookAt`, `src/collision/matrix_math.cpp:190-198`): light 0 = normalize(f*x*, −0x1665, f*z*), colour `FxColor`(0xFD7, 0xFAE, 0xFAE) = (30, 30, 30); light 1 = normalize(f*z*, −0x2CCC, f*x*) (note x and z swapped), colour `FxColor`(0x59A, 0x59A, 0x59A) = (10, 10, 10) (`:388-397`) | slot 0: ambient 2, diffuse 16, specular 31, mask 3 | clear white, alpha 31; no `VisualShader` (§11) |
| Skin shop (`ShopSkinListScreen::enter`, `src/overlay3/shop_skin_viewer.cpp:186-223`; per frame `updateSkinView`, `:292-338`) | as the car viewer: light 0 at enter, then lights 0 and 1 every frame with the same formulas and colours (`:328-337`) | slot 0 as the car viewer | clear white, alpha 0; no `VisualShader` |
| Block shop (`ShopBlockListScreen::enter`, `src/menus/shop_block_list_screen.cpp:174-223`) | light 2: normalize(0, −0x17FF, −0x0FFF), white | slot 1: ambient 8, diffuse 16, specular 31, mask 0xC | clear white, alpha 0; loads the environment's `textureBatch` |
| "Editor" (`EditorMode::enter`, `src/core/editor_mode.cpp:57-70`) | — | slot 0: ambient 1, diffuse 19, specular 31, mask 15 | `EditorMode` is game mode 2, the mode that loads the editor's sound banks; it is **unproven** that the track editor runs in it (the track editor is entered with mode 1, `editor_mode.cpp:38-45`). Track pieces use slot 1, which it does not set |

Because car materials take slot 0's mask 3 (§10.2), only lights 0 and 1 light a car in the car viewer and skin shop,
and both are set every frame there; lights 2 and 3 are irrelevant to them.

## 11. The game's draw path

- **Culling sphere** (`drawRenderObj`, `sbc_tm.c:262-306`): unless disabled, the model's sphere (centre = the box
  corner × `boxPosScale` from [nsbmd.md](nsbmd.md) §6, radius from the box size × ≈1.05) is moved by the visual's
  matrix and tested against the camera's forward axis and two side planes; small spheres (radius < 10.0) are also
  dropped beyond ≈109.5 units (the squared distance, in fx32, is compared with `0x02EE0000`, i.e. 12 000 units²).
  A viewer can skip this.
- **Base matrix and scale** from the visual (§4.1). The sky is drawn with scale (1.72, 1.5, 1.72).
- **Cull swap** for visuals with `swapCulling` (§6); **mirror** flag for billboards (§4.2), set each frame from the
  manager's mirror mode (`graphics_manager.cpp:891`).
- **Visual overrides** (`drawVisual3dContext`, `src/graphics/visual3d_context.cpp:940-981`): when the visual asks,
  the ambient and/or diffuse of the first 16 standard materials are replaced by the visual's colours and/or the alpha
  by the visual's alpha for this draw, then restored. Used for fades and for the translucent low models (alpha 30,
  [nsbmd.md](nsbmd.md) §13).
- **Lamp materials** (`Visual3dContext::loadModelSlot`, `visual3d_context.cpp:558-601`; `LampMaterial`,
  `src/graphics/lamp_material.cpp:91-114`), only for visuals with a `VisualShader` (the material handlers are created
  only when the visual has one, `visual3d_context.cpp:558-559`): `blight`, `rlight`, `hlight`, `StartRed`,
  `StartAmber`, `StartGreen` (kind 0, 1, 2, 0, 1, 2) get polygon ID 49 − kind, alpha from the shader's lamp byte
  `lampAlpha[kind]`, and all four material colours = the lamp colour (`GXRgb` 0x001F red for `blight`/`StartRed`,
  0x7FFF white for `rlight`/`hlight`, 0x03EF amber, 0x03E0 green). Because the colour is written into both halves of
  both colour words (`lamp_material.cpp:91`, `:104-105`), the `DIF_AMB` vertex-colour bit (15) and the `SPE_EMI` shininess-table bit
  (15) are **cleared**. Their shapes are drawn only while the lamp byte is non-zero (`:108-112`).
  The lamp colour reaches the picture only through lighting, i.e. on shapes with normals. A shape with its own `COLOR` and no
  normals keeps that colour (§5): **(ROM)** the only one is the Stadium car's `blight`, whose colour is white, so its brake
  light shows its texture's colours and the red has no effect.
  Who has a shader, and the lamp bytes:
  - **Car viewer, skin shop, block shop**: none of these screens attaches a `VisualShader` to its visual, so lamp and
    `matt` materials render as ordinary materials with their file attributes after §10.2.
  - **Race cars** (`PlayerCar::PlayerCar`, `src/overlay2/ov002_player_car.cpp:514-517`, `:590-595`): a new shader with
    lamps (0, 0, 0); for the Desert car (environment 1, `raceSetupGetEnvironmentName`, `src/race/race_setup.cpp:119-122`)
    then `lampAlpha0` = 10 (the brake-light minimum) and `lampAlpha2` = 19, `lampAlpha1` stays 0; Stadium and Rally
    cars keep (0, 0, 0) at rest. Braking and reversing move `lampAlpha0`/`lampAlpha1` by ±3 per frame within their
    limits (`:704-733`).
  - **Start gates** (`trackSceneSetStartModel`, `src/overlay2/ov002_track_scene.cpp:517-532`): a shader with lamps
    (13, 0, 0) unless replaying (`:527-529`); the countdown then lights exactly one lamp at 13: red, red, amber, green
    (`src/race/race_state.cpp:439-478`).
- **A car's own shadow darkens its lamps** to 17/32, since their polygon IDs are not 2 like the body's. Proven with the running game
  ([car-effects.md](car-effects.md) 1, 5).
- **Paint material** `matt`: no effect in the ROM, drawn as an ordinary material ([nsbmd.md](nsbmd.md) §13).
- **Shadow volume** (`drawShadowVolume`, `visual3d_context.cpp:994-1010`): for visuals flagged as shadow volumes, the
  first material's first shape is drawn twice in shadow mode with alpha 14: back faces with ID 0, then both faces with
  ID 2.

## 12. Viewer guidance

Reproduce exactly (these change the picture): the display-list decode (§3) and transform chain (§4), posScale, the
node SRT and billboards, ENVMAP mapping (§7.3), the scale-only texture matrix, material colours, light masks, alpha
and IDs after §10.2 for a chosen preset (§10.3), the lighting formula (§5), texel decoding and colour-0
transparency, modulate/decal, repeat/flip, back-face culling and its swap, decal-with-equal-depth (§6), translucency
from polygon and texel alpha, and fog in the race preset.

Acceptable approximations for L3 (state them in the viewer): 5-bit colour quantisation and 6-bit blending
arithmetic, edge anti-aliasing, the exact translucent sort, W-buffer precision and the depth-equal tolerance, 1-dot
and far-plane handling, quad splitting.

Presets the viewer should offer: "file colours" (no §10.2 edits), race (environment × time of day from
`config/tracks`), car viewer, block shop.

## 13. Open questions

1. **Facing convention.** Which screen-space winding the DS treats as front (hw). Check on a track piece with back
   faces culled in melonDS; recommended default: counter-clockwise front (OpenGL), flip if L3 disagrees.
2. **Fog units.** How slope 1 and offset 0x60 map to depth under W-buffering, and whether `fogEnabled` stays on in
   menus after a race (nothing resets it; the car viewer's car materials have the fog bit). Measure in melonDS.
3. **`NNS_G3dGlbFlushP_TM` sends 124 words** from the command block (`glbstate.c:239`), while the block as declared is
   63 words (`glbstate.h:105-131`); the extra 61 words (the flags and cached inverse matrices) reach the FIFO as
   commands. Either the game's structure differs from the header or the hardware ignores them. Only matters for
   bit-exact emulation of the engine state; check the ROM's code if a discrepancy appears.
4. **State carried between screens.** Narrowed: the car viewer and skin shop set lights 0 and 1 every frame and their
   car materials use only those (§10.3), so nothing carried over shows on a car there. What remains: lights 0, 1 and
   3 in the block shop (its track pieces use lights 2 and 3, so light 3 matters), and slot 1 in `EditorMode`. A
   viewer needs a choice; recommended: the start-up values (§10.1).
5. **Lamp defaults** (§11): settled. The car viewer and shops attach no shader (lamps render as ordinary materials);
   race cars start with lamps (0, 0, 0), the Desert car with (10, 0, 19); start gates light one lamp at 13. Remaining:
   none for M2.
6. **Lighting arithmetic** (§5) and texture blending (§7.4) are given from GBATEK; confirm the rounding on a lit,
   textured car in melonDS.
