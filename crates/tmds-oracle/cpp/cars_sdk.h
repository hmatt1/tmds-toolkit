// The fixed-point library under the M5 (car) glue: the track oracle's (cpp/tracks_sdk.h), the two matrix products and the
// 64-bit product the car code adds (the SDK's text, cut at build time), and the sine table. Written for tmds-oracle.
#ifndef TMDS_CARS_SDK_H
#define TMDS_CARS_SDK_H

#include <nitro.h>

#include "cars_rename.h"
#include "tracks_sdk.h"

#include "m5_math_abs.inc"
#include "m5_fx_mul64_macro.inc"

namespace tmds_m5_sdk {

using namespace tmds_m4;

#include "m5_fx_mul64.inc"
#include "m5_mtx33_decls.inc"
#include "m5_mtx43_decls.inc"

extern fx16 sinCosTable[4096 * 2];  // cpp/cars_math.cpp, filled from the ROM's bytes by Rust (tmds_cars_set_sine)
#define FX_SinCosTable_ tmds_m5_sdk::sinCosTable
#include "m4_fx_trig.inc"

}  // namespace tmds_m5_sdk

#endif
