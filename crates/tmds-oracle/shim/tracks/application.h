/* Stand-in for the game's src/core/application.h for the M4 glue, written for tmds-oracle (not game code). Included
 * inside namespace tmds_m4. The layers keep no visuals (nothing compared depends on them) but hold the camera whose
 * clip planes trackSceneLoad sets; `random` gives the value Rust chose (it only picks the balloon variant). */
#ifndef TMDS_SHIM_TRACKS_APPLICATION_H
#define TMDS_SHIM_TRACKS_APPLICATION_H

#include "ref_counted.h"

struct Visual;

struct Camera : virtual RefCounted {
    MtxFx43 matrix;
    fx32 farClip;
    fx32 nearClip;
    Camera() : farClip(0), nearClip(0) { MTX_Identity43(&matrix); }
};

struct Layer : virtual RefCounted {
    RefPtr<Camera> camera;
    void addVisual(Visual*) {}
    void removeVisual(Visual*) {}
    void sortVisuals() {}
};

struct SmallRandom {
    s32 value;
    s32 calls;
    SmallRandom() : value(0), calls(0) {}
    s32 next() {
        calls++;
        return value;
    }
};

struct Application {
    RefPtr<Layer> layer0;
    RefPtr<Layer> layer1;
    SmallRandom random;
    RefPtr<Layer> getLayer(s32 idx) { return idx == 0 ? layer0 : layer1; }
};

extern Application* application;

#endif