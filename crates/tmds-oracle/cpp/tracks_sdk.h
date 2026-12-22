// The NitroSDK functions the M4 glue's game code calls, as cpp/tracks_math.cpp defines them: with C++ linkage in namespace
// tmds_m4, so that they do not clash with the Lua and g3d references' FX shims. Written for tmds-oracle; the
// declarations and the bodies are the SDK's, cut from the decompilation at build time.
#ifndef TMDS_TRACKS_SDK_H
#define TMDS_TRACKS_SDK_H

#include <nitro.h>

namespace tmds_m4 {

#include "m4_fx_inline.inc"
#include "m4_vec_set.inc"

#include "m4_fx_decls.inc"
#include "m4_vec_decls.inc"
#include "m4_mtx33_decls.inc"
#include "m4_mtx43_decls.inc"

// The divider and square-root units (I/O registers on the DS): the last operands set, the result computed on read.
void CP_SetDiv64_64(u64 numer, u64 denom);
void CP_SetDiv64_32(u64 numer, u32 denom);
void CP_SetDiv32_32(u32 numer, u32 denom);
s64 CP_GetDivResult64();
s32 CP_GetDivRemainder32();
void CP_SetSqrt64(u64 param);
u32 CP_GetSqrtResult32();
inline void CP_WaitSqrt() {}

}  // namespace tmds_m4

#endif