// Host glue for tmds-oracle (written for this project; not game code): what the game's cameras of a race reach for. The script `config/cameras`
// is made here (numbers that Rust hands over), and so are the scene's camera (a matrix and a field of view) and the frame's time.
//
// As in the game every camera class is a unit of its own (build.rs writes them), and the manager another (cpp/cameras_harness.cpp).
#ifndef TMDS_CAMERAS_GAME_H
#define TMDS_CAMERAS_GAME_H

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

extern fx32 frameTime;

struct SceneCamera {
    MtxFx43 matrix;
    s32 fov;
    void setFov(s32 v) { fov = v; }
};
struct Layer {
    SceneCamera* camera;
};
extern Layer layer0;
struct Application {
    Layer* getLayer(int) { return &layer0; }
};
extern Application* application;

// The numbers of the car's entry in config/cameras.
struct Value3 {
    fx32 v[3];
};
extern std::map<std::string, Value3> values;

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
extern LuaScript theScript;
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
extern RaceSetup* raceSetup;
inline const char* raceSetupGetEnvironmentShortName(RaceSetup*) { return "own"; }

struct CameraNames;
template <class T>
struct NameId {
    int id;
    bool operator<(const NameId& o) const { return id < o.id; }
};
struct CollisionVertex {
    fx32 x, y, z;
};

#include "race/camera_controller.h"

}  // namespace tmds_cameras

#endif
