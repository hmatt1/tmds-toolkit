// Host glue for tmds-oracle (written for this project; not game code): the cameras of a race. The four camera classes, their base and
// the manager's blending, switching and field-of-view code are the game's, read from the decompilation at build time; what they reach for is
// made here: the script `config/cameras` (numbers that Rust hands over), the scene's camera (a matrix and a field of view), the frame's time.
#include <map>
#include <string>
#include <string.h>
#include <vector>

#include "cars_sdk.h"

// The game's headers for what is made here stay out: their include guards are set.
#define UNK_020069B8_H          // resources/name_table.h
#define UNK_02053A78_H          // lua/lua_ref.h
#define UNK_02060598_H          // lua/lua_script.h
#define UNK_02060A0C_H          // lua/script_loader.h
#define UNK_020FFC58_H          // race/race_setup.h
#define MATRIX_MATH_H           // collision/matrix_math.h
#define UNK_0203DF5C_H          // core/application.h
#define TMDS_SHIM_TRACKS_APPLICATION_H // shim/tracks/application.h, the track glue's
#define STARTUP_GLOBALS_H       // core/startup_globals.h
#define OV002_CAMERA_MANAGER_DECLS_H
#define NITRO_MI_MEMORY_H_    // nitro/mi/memory.h: shim/tracks/nitro.h has what is needed

// cpp/cameras_math.cpp has the game's.
extern "C" {
void tmdsCameras_mtxBasisFromDirection(MtxFx43*, const VecFx32*, const VecFx32*, const VecFx32*);
void tmdsCameras_mtxInterpolate43(MtxFx43*, const MtxFx43*, const MtxFx43*, fx32);
void tmdsCameras_mtxLookAt(MtxFx43*, const VecFx32*, const VecFx32*, const VecFx32*);
}
#define mtxBasisFromDirection tmdsCameras_mtxBasisFromDirection
#define mtxInterpolate43 tmdsCameras_mtxInterpolate43
#define mtxLookAt tmdsCameras_mtxLookAt

namespace tmds_cameras {

using namespace tmds_m5_sdk;

#include "fx_vec3.h"
#include "fx_vec3_impl.h"

// ---- what the game's code reaches for ----

static fx32 frameTime = 0;

struct SceneCamera {
    MtxFx43 matrix;
    s32 fov;
    void setFov(s32 v) { fov = v; }
};
struct Layer {
    SceneCamera* camera;
};
static SceneCamera sceneCamera;
static Layer layer0 = {&sceneCamera};
struct Application {
    Layer* getLayer(int) { return &layer0; }
};
static Application theApplication;
static Application* application = &theApplication;

// The numbers of the car's entry in config/cameras.
struct Value3 {
    fx32 v[3];
};
static std::map<std::string, Value3> values;

struct LuaRef {
    int type;  // 4: a table, 0: nil
    std::string name;
    LuaRef(int t = 0, const char* n = "") : type(t), name(n) {}
    LuaRef first() { return LuaRef(3, "own"); }
    LuaRef next(const LuaRef&) { return LuaRef(); }
    LuaRef get(const LuaRef&) { return LuaRef(4, "own"); }
    LuaRef get(const char* n) { return LuaRef(4, n); }
    const char* toString() { return name.c_str(); }
    fx32 getNumber(const char* n) {
        std::map<std::string, Value3>::const_iterator i = values.find(n);
        return i == values.end() ? 0 : i->second.v[0];
    }
    FxVec3 getVec3() {
        const Value3& v = values[name];
        return FxVec3(v.v[0], v.v[1], v.v[2]);
    }
};
struct LuaScript {
    LuaRef getGlobal(const char*) { return LuaRef(4, "cameras"); }
};
static LuaScript theScript;
struct LuaScriptPtr {
    LuaScript* operator->() { return &theScript; }
};
struct ScriptName {
    ScriptName(const char*) {}
};
struct ScriptLoader {
    static ScriptLoader* getInstance() {
        static ScriptLoader loader;
        return &loader;
    }
    LuaScriptPtr load(const ScriptName&) { return LuaScriptPtr(); }
};
struct VehicleNameId {
    std::string name;
    VehicleNameId(const char* n) : name(n) {}
    bool operator==(const VehicleNameId& o) const { return name == o.name; }
};
struct RaceSetup;
static RaceSetup* raceSetup = 0;
static const char* raceSetupGetEnvironmentShortName(RaceSetup*) { return "own"; }

struct CameraNames;
template <class T>
struct NameId {
    int id;
    bool operator<(const NameId& o) const { return id < o.id; }
};
struct CollisionVertex {
    fx32 x, y, z;
};

// ---- the game's cameras ----

#include "race/camera_controller.h"
#include "race/camera_controller.cpp"

namespace close {
#include "race/chase1_camera.cpp"
#undef ROW
}
namespace far_behind {
#include "race/chase2_camera.cpp"
#undef ROW
}
namespace finish {
#include "race/pull_back_camera.cpp"
}
namespace bumper {
#include "overlay2/ov002_car_mounted_camera.cpp"
}

// ---- the game's manager ----

#include "overlay2/ov002_camera_manager.h"

void cameraManagerUpdateFov(CameraManager* self, fx32 defaultFov);
void cameraManagerActivate(CameraManager* self, s32 kind, BOOL instant, fx32 speed);
// SELECT is Rust's business.
static void cameraManagerHandleSwitchButton(CameraManager*) {}

#include "cameras_manager.inc"

// As the game's, without the two cameras that no race shows.
CameraManager::CameraManager()
    : mainKind(1), fovKick(0), fovKickRising(0), unk_30(0), fovLerpFrom(0), fovOverride(-4095), fovLerpTo(0), fovLerpDuration(0),
      fovLerpTime(-4095), switchEnabled(0), cycleIndex(0), initialKind(1), activeKind(0) {
    cameras.resize(12);
    cameras[1] = new close::Chase1Camera();
    cameras[2] = new far_behind::Chase2Camera();
    cameras[3] = new bumper::CarMountedCamera(3);
    // Its constructor is the manager's own, inlined there, so the class as read here has none: it is copied from one with the same members.
    struct Blank : CameraController {
        finish::RowMtx43 heldMatrix;
        s32 numbers[5];
        u8 growing;
        Blank() : CameraController(4), numbers(), growing(1) {}
        virtual int vf11() { return 0; }
    };
    static_assert(sizeof(Blank) == sizeof(finish::PullBackCamera), "the same members");
    Blank blank;
    cameras[4] = new finish::PullBackCamera(reinterpret_cast<const finish::PullBackCamera&>(blank));
    cameras[4]->reset();
    cameraManagerActivate(this, 1, TRUE, FX32_ONE);
    cameras[1]->reset();
}

CameraManager::~CameraManager() {
    for (size_t i = 0; i < cameras.size(); i++) {
        delete cameras[i];
    }
}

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

void tmds_cameras_begin(int frame_time) noexcept {
    frameTime = frame_time;
    delete manager;
    manager = new CameraManager();
}

void tmds_cameras_switch(int kind, int reset) noexcept { cameraManagerSwitchTo(manager, kind, reset); }

void tmds_cameras_fade(int kind, int speed) noexcept { cameraManagerFadeTo(manager, kind, speed); }

void tmds_cameras_loop_mode(int on) noexcept {
    static_cast<bumper::CarMountedCamera*>(manager->cameras[3])->loopMode = (u8)on;
}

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
