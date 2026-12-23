// Host glue for tmds-oracle (written for this project; not game code): the cameras of a race, as Rust calls them. The camera classes and the
// manager's constructor, destructor, switching, blending and field of view are the game's, read from the decompilation at build time.
#include <algorithm>

#include "cameras_game.h"

namespace tmds_cameras {

fx32 frameTime = 0;
static SceneCamera sceneCamera;
Layer layer0 = {&sceneCamera};
static Application theApplication;
Application* application = &theApplication;
std::map<std::string, Value3> values;
LuaScript theScript;
RaceSetup* raceSetup = 0;

#include "overlay2/ov002_camera_manager.h"

void cameraManagerUpdateFov(CameraManager* self, fx32 defaultFov);
void cameraManagerActivate(CameraManager* self, s32 kind, BOOL instant, fx32 speed);
// SELECT is Rust's business.
static void cameraManagerHandleSwitchButton(CameraManager*) {}

#include "cameras_manager.inc"

// The classes as the manager sees them have to be as large as they are.
unsigned sizeOfChase1Camera();
unsigned sizeOfChase2Camera();
unsigned sizeOfCarMountedCamera();
unsigned sizeOfPullBackCamera();
unsigned sizeOfSpringCamera();
unsigned sizeOfStaticCamera();
// In the bumper camera's unit: only there its members have names.
void setLoopMode(CameraController* camera, int on);

static CameraManager* manager = 0;

}  // namespace tmds_cameras

using namespace tmds_cameras;

extern "C" {

void tmds_cameras_end() noexcept {
    delete manager;
    manager = 0;
    values.clear();
}

// A number of the script, or three.
void tmds_cameras_value(const char* name, const int* v3) noexcept {
    Value3 v = {{v3[0], v3[1], v3[2]}};
    values[name] = v;
}

// 0 if a class is of another size here than in its own unit.
int tmds_cameras_begin(int frame_time) noexcept {
    if (sizeof(Chase1Camera) != sizeOfChase1Camera() || sizeof(Chase2Camera) != sizeOfChase2Camera() ||
        sizeof(CarMountedCamera) != sizeOfCarMountedCamera() || sizeof(PullBackCamera) != sizeOfPullBackCamera() ||
        sizeof(SpringCamera) != sizeOfSpringCamera() || sizeof(StaticCamera) != sizeOfStaticCamera()) {
        return 0;
    }
    frameTime = frame_time;
    delete manager;
    manager = new CameraManager();
    return 1;
}

void tmds_cameras_switch(int kind, int reset) noexcept { cameraManagerSwitchTo(manager, kind, reset); }

void tmds_cameras_fade(int kind, int speed) noexcept { cameraManagerFadeTo(manager, kind, speed); }

void tmds_cameras_loop_mode(int on) noexcept { setLoopMode(manager->cameras[3], on); }

// What CarPhysics does on a boost pad.
void tmds_cameras_kick() noexcept { manager->fovKickRising = 1; }

// The cameras' part of raceTrackRestart, before the switch.
void tmds_cameras_restart() noexcept {
    manager->cameras[1]->reset();
    manager->cameras[2]->reset();
    manager->fovKickRising = 0;
    manager->fovKick = 0;
}

int tmds_cameras_cycle(int i) noexcept { return cameraSwitchCycle[i]; }

// out14: the scene camera's matrix, its field of view, and the kind that counts most.
void tmds_cameras_update(const int* car12, const int* velocity3, int in_air, int* out14) noexcept {
    CameraTarget target;
    memcpy(&target, car12, sizeof(target));
    VecFx32 velocity = {velocity3[0], velocity3[1], velocity3[2]};
    cameraManagerUpdate(manager, &target, &velocity, in_air);
    memcpy(out14, &sceneCamera.matrix, 48);
    out14[12] = sceneCamera.fov;
    out14[13] = manager->mainKind;
}

}  // extern "C"
