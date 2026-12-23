/* Stand-in for src/overlay2/ov002_camera_manager.h (M10 glue, tmds-oracle; not game code): cameras that do nothing. The main
 * camera is a race camera, as while driving. */
#ifndef TMDS_SHIM_SIM_CAMERA_MANAGER_H
#define TMDS_SHIM_SIM_CAMERA_MANAGER_H
struct CameraManager {
    u8 fovKickRising;
    s32 fovKick;
};
static CameraManager tmdsCameraManager;
static CameraManager* cameraManager = &tmdsCameraManager;
// The rows of a car's matrix, as src/race/camera_controller.h names them.
struct CameraTarget {
    VecFx32 side, up, forward, position;
};
struct TmdsCamera {
    u8 loopMode;
    void reset() {}
    fx32 getWeight() { return 0; }
    MtxFx43* getMatrix() {
        static MtxFx43 none;
        return &none;
    }
};
typedef TmdsCamera CameraController;
static TmdsCamera* cameraManagerGetCamera(CameraManager*, int) {
    static TmdsCamera camera;
    return &camera;
}
static s32 cameraManagerGetMainKind(CameraManager*) { return 1; }
static s32 cameraManagerGetCycleKind(CameraManager*) { return 1; }
static void cameraManagerSetSwitchEnabled(CameraManager*, int) {}
static void cameraManagerSwitchTo(CameraManager*, s32, int) {}
static void cameraManagerFadeTo(CameraManager*, s32, fx32) {}
#endif
