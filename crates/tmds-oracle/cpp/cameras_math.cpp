// Host glue for tmds-oracle (written for this project; not game code): the game's matrix helpers for its cameras, whole, under names of
// their own. Apart from cpp/cameras_harness.cpp because the game declares them with other parameter types there.
#include <string.h>

#include "cars_sdk.h"

#define mtxBasisFromDirection tmdsCameras_mtxBasisFromDirection
#define mtxInvert43 tmdsCameras_mtxInvert43
#define mtxInterpolate43 tmdsCameras_mtxInterpolate43
#define mtxLookAt tmdsCameras_mtxLookAt

namespace tmds_cameras_math {

using namespace tmds_m5_sdk;

#include "collision/matrix_math.cpp"

}  // namespace tmds_cameras_math
