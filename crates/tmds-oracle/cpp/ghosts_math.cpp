// Host glue for tmds-oracle (written for this project; not game code): VEC_Distance (SDK) and the game's mtxInvert43
// (src/collision/matrix_math.cpp), both cut from the decompilation at build time. mtxInvert43 has a unit of its own because its
// file declares the matrix differently from its callers' header.
#include "ghosts_sdk.h"

namespace tmds_m6_sdk {

#include "m6_vec.inc"

#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "m6_invert.inc"

}  // namespace tmds_m6_sdk
