// Host glue for tmds-oracle (written for this project; not game code): what cpp/cars_sdk.h declares. The matrix products are
// the SDK's text, cut from the decompilation at build time.
#include "cars_sdk.h"

namespace tmds_m5_sdk {

fx16 sinCosTable[4096 * 2];

#include "m5_fx_mtx33.inc"
#include "m5_fx_mtx43.inc"

}  // namespace tmds_m5_sdk

extern "C" void tmds_cars_set_sine(const short* pairs) noexcept {
    memcpy(tmds_m5_sdk::sinCosTable, pairs, sizeof(tmds_m5_sdk::sinCosTable));
}
