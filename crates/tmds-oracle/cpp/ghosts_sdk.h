// The fixed-point library under the M6 (ghost race) glue: the car oracle's (cpp/cars_sdk.h) and the one SDK function the triggers
// add, cut from the decompilation at build time (cpp/ghosts_math.cpp). Written for tmds-oracle.
#ifndef TMDS_GHOSTS_SDK_H
#define TMDS_GHOSTS_SDK_H

#include "cars_sdk.h"
#include "ghosts_rename.h"

namespace tmds_m6_sdk {

using namespace tmds_m5_sdk;

#include "m6_vec_decls.inc"

}  // namespace tmds_m6_sdk

#endif
