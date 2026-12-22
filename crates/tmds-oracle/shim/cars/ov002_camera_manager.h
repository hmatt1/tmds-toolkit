/* Stand-in for src/overlay2/ov002_camera_manager.h (M5 glue, tmds-oracle; not game code): the one field CarPhysics sets. */
#ifndef TMDS_SHIM_CARS_CAMERA_MANAGER_H
#define TMDS_SHIM_CARS_CAMERA_MANAGER_H
struct CameraManager {
    u8 fovKickRising;
};
static CameraManager tmdsCameraManager;
static CameraManager* cameraManager = &tmdsCameraManager;
#endif
