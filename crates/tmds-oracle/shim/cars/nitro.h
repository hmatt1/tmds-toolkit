/* Stand-in for the NitroSDK's <nitro.h> for the M5 glue (cars), written for tmds-oracle (not SDK code): the track
 * oracle's, plus the one matrix setter the car code adds whose SDK version is ARM assembly. */
#ifndef TMDS_SHIM_CARS_NITRO_H
#define TMDS_SHIM_CARS_NITRO_H

#include "../tracks/nitro.h"

/* MTX_RotX43: rows (1, 0, 0), (0, cos, sin), (0, -sin, cos), (0, 0, 0): what the ROM's assembly (MTX_RotX43_,
 * src/vendor/NitroSDK/src/fx/src/fx_mtx43.c) stores. */
static inline void MTX_RotX43(MtxFx43* m, fx32 sinVal, fx32 cosVal) {
    memset(m, 0, sizeof(*m));
    m->_00 = FX32_ONE;
    m->_11 = cosVal;
    m->_12 = sinVal;
    m->_21 = -sinVal;
    m->_22 = cosVal;
}

#endif
