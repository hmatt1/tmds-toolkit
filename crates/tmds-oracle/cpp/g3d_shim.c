/* Host stand-ins for the SDK functions and NitroSystem globals the host-built g3d sources refer to (written for
 * tmds-oracle; not SDK or NitroSystem code). See docs/oracle.md, "g3d".
 *
 * - FX_DivAsync / FX_GetDivResult: the ROM's FX_Div is exactly FX_DivAsync followed by FX_GetDivResult
 *   (docs/oracle.md, "Lua", the FX shims), so the pair is the Lua oracle's FX_Div (cpp/nitro_fx.c, linked from the
 *   Lua library) on the operands the last FX_DivAsync stored. g3d's maya.c starts the division, computes, then reads
 *   the result; nothing else uses the divider in between.
 * - MI_CpuClear32 / MI_Zero36B: memory clears (no hardware involved).
 * - GX_*Load*: VRAM uploads. The oracle never calls the g3d functions that use them (NNS_G3dTexLoad,
 *   NNS_G3dPlttLoad); they are linked only because kernel.c is compiled whole. Each aborts if reached.
 * - NNS_G3dAnmFmtNum / NNS_G3dAnmObjInitFuncArray / NNS_G3dFuncBlend*Default: anm.c's animation-format table and
 *   blend functions, which kernel.c's NNS_G3dAnmObjInit and NNS_G3dRenderObjInit read. anm.c is not compiled (the
 *   oracle runs no animation and makes no render object), so they are empty here and those functions are never
 *   called. */
#include <stdlib.h>
#include <string.h>

#include <nitro.h>
#include <nnsys/g3d/anm.h>

static fx32 pending_numer;
static fx32 pending_denom;

void FX_DivAsync(fx32 numer, fx32 denom) {
    pending_numer = numer;
    pending_denom = denom;
}

fx32 FX_GetDivResult(void) { return FX_Div(pending_numer, pending_denom); }

void MI_CpuClear32(void* dest, u32 size) { memset(dest, 0, size); }

void MI_Zero36B(void* pDest) { memset(pDest, 0, 36); }

/* Link-only stubs: never reached by the oracle. */
void GX_BeginLoadTex(void) { abort(); }
void GX_LoadTex(const void* pSrc, u32 destSlotAddr, u32 szByte) {
    (void)pSrc;
    (void)destSlotAddr;
    (void)szByte;
    abort();
}
void GX_EndLoadTex(void) { abort(); }
void GX_BeginLoadTexPltt(void) { abort(); }
void GX_LoadTexPltt(const void* pSrc, u32 destSlotAddr, u32 szByte) {
    (void)pSrc;
    (void)destSlotAddr;
    (void)szByte;
    abort();
}
void GX_EndLoadTexPltt(void) { abort(); }

u32 NNS_G3dAnmFmtNum = 0;
NNSG3dAnmObjInitFunc NNS_G3dAnmObjInitFuncArray[NNS_G3D_ANMFMT_MAX];

/* anm.c's default animation-blend function pointers, which kernel.c's NNS_G3dRenderObjInit copies into a render
   object; the oracle makes no render object. NULL here. */
NNSG3dFuncAnmBlendMat NNS_G3dFuncBlendMatDefault;
NNSG3dFuncAnmBlendJnt NNS_G3dFuncBlendJntDefault;
NNSG3dFuncAnmBlendVis NNS_G3dFuncBlendVisDefault;
