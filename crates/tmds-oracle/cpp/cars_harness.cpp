// Host glue for tmds-oracle (written for this project; not game code): the car reference (M5), its entry points and the parts
// that need the vehicles' numbers. See docs/oracle.md, "M5".
//
// Included whole from the user's checkout, in namespace tmds_m5: CarPhysics, CarWheel, Gearbox, ShopLocks, LuaRef, LuaScript,
// the collision shapes, the random generators. Cut at build time (build.rs, m5_extracts): VehicleConfig, RaceSetup, the skin
// shop, the collision world's queued segments. The car's visuals are cpp/cars_model.cpp, the ghosts cpp/cars_ghost.cpp.
//
// The glue sets up what an entry of the game reads, calls it, and copies the result out. Stand-ins of ours:
// ScriptLoader::load over two chunks from Rust; shim/cars/*.h (pad, sound, rumble, camera); the save's bit reader; the
// collision world's functions that nothing here calls.
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <list>
#include <map>
#include <new>
#include <stdexcept>
#include <string>
#include <vector>

extern "C" {
#include "vendor/lua/include/lua.h"
#include "vendor/lua/include/lualib.h"
#include "vendor/lua/include/lauxlib.h"
void tmds_lua_budget_reset(size_t limit);  // cpp/lua_alloc.c
}

#include "name_table.h"

#include "cars_internal.h"
#include "cars_sdk.h"

namespace tmds_m5 {
struct ObjectPool;
extern "C" {
#include "m4_object_pool.inc"
}
}  // namespace tmds_m5

inline void* operator new(size_t size, tmds_m5::ObjectPool& pool) {
    return tmds_m5::poolAlloc(&pool, (u32)size, (u32)size);
}
inline void operator delete(void* p, tmds_m5::ObjectPool& pool) { tmds_m5::poolFree(&pool, p, 0, 0); }

namespace tmds_m5 {

using namespace tmds_m5_sdk;

#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"

static std::string g_fault;

void* poolAlloc(ObjectPool*, u32 size, u32) { return ::operator new(size); }
void poolFree(ObjectPool*, void* block, u32, u32) { ::operator delete(block); }

extern "C" int stricmp(const char* a, const char* b) {
    for (;; a++, b++) {
        int x = (unsigned char)*a, y = (unsigned char)*b;
        x = x >= 'A' && x <= 'Z' ? x + 0x20 : x;
        y = y >= 'A' && y <= 'Z' ? y + 0x20 : y;
        if (x != y || x == 0) {
            return x - y;
        }
    }
}

// ---- Lua ----

#include "m4_lua_ref_h.inc"
#include "lua/lua_ref.cpp"
// The copy constructor the host needs (see build.rs, m4_extracts).
LuaRef::LuaRef(const LuaRef& rhs) : type(6), L(rhs.L), ref(-1) { *this = rhs; }
#include "m4_lua_script_h.inc"
#include "lua/lua_script.cpp"
#include "m4_script_loader_h.inc"

// The two chunks, by the names the game's ScriptName makes of "config/vehicles" and "config/SkinShop".
static const char* const scriptNames[2] = {"config\\vehicles", "config\\skinshop"};
static std::vector<char> g_scripts[2];

static int abortOnPanic(lua_State* L) {
    const char* m = lua_tostring(L, -1);
    fprintf(stderr, "tmds-oracle: Lua panic in the car glue: %s\n", m != 0 ? m : "?");
    abort();
    return 0;
}

ScriptLoader* ScriptLoader::s_instance;
ScriptLoader::ScriptLoader() {}
LuaScriptPtr ScriptLoader::load(const ScriptName& path) {
    ScriptName name(path);
    int which = strcmp(name.c_str(), scriptNames[0]) == 0 ? 0 : strcmp(name.c_str(), scriptNames[1]) == 0 ? 1 : -1;
    if (which < 0 || g_scripts[which].empty()) {
        throw std::runtime_error(std::string("no script ") + name.c_str());
    }
    LuaScriptPtr ret;
    ret = new LuaScript();
    lua_atpanic(ret->L, abortOnPanic);
    LuaChunkView view;
    view.name = name;
    view.data = &g_scripts[which][0];
    view.size = (u32)g_scripts[which].size();
    if (!ret->run(&view)) {
        throw std::runtime_error(std::string("script did not run: ") + name.c_str());
    }
    ret->collectGarbage();
    return ret;
}

// ---- the race setup ----

#include "race_setup.h"
extern "C" void raceSetupShuffleTracks(RaceSetup*) {}  // the Quick Race order: not used
#include "m5_race_setup.inc"

// ---- the collision world: the ground plane, and segments queued and cast ----

#include "graphics_manager.h"
#include "visual.h"
#include "collision_shape.h"
#include "collision/collision_shape.cpp"
#include "m4_collision_world_h.inc"

ObjectPool spherePrimitivePool(1, "tmds");
ObjectPool box3dPrimitivePool(1, "tmds");
ObjectPool plane3dPrimitivePool(1, "tmds");
ObjectPool trimeshPrimitivePool(1, "tmds");

CollisionWorld::CollisionWorld() : queryMask(0), queryExclude(0), unk_3C(0), unk_40(0) {}
CollisionWorld::~CollisionWorld() {}
CollisionShape* CollisionWorld::createSphere(fx32, u32) {
    tmdsNotReached("createSphere");
    return 0;
}
CollisionShape* CollisionWorld::createBox(const VecFx32*, u32) {
    tmdsNotReached("createBox");
    return 0;
}
CollisionShape* CollisionWorld::createTrimesh(const NameId<GraphicsNames>&, u32) {
    tmdsNotReached("createTrimesh");
    return 0;
}
CollisionShape* CollisionWorld::createTrimeshWithGrid(const NameId<GraphicsNames>&, u32, u32, u32, u32) {
    tmdsNotReached("createTrimeshWithGrid");
    return 0;
}
BOOL CollisionWorld::collideShapes(CollisionShape*, CollisionShape*, CollisionHit*) {
    tmdsNotReached("collideShapes");
    return FALSE;
}
BOOL CollisionWorld::castSegment(const CollisionSegment*, std::vector<CollisionHit>*, u32, u32) {
    tmdsNotReached("castSegment");
    return FALSE;
}
BOOL CollisionWorld::collideShape(CollisionShape*, CollisionHit*, u32, u32) {
    tmdsNotReached("collideShape");
    return FALSE;
}
void CollisionWorld::removeShape(CollisionShape*) { tmdsNotReached("removeShape"); }
void CollisionWorld::removeAllShapes() { tmdsNotReached("removeAllShapes"); }
void CollisionWorld::releaseMeshes() {}
void CollisionWorld::drawDebug(u32, u32) { tmdsNotReached("CollisionWorld::drawDebug"); }
#include "m5_collision_world.inc"

// ---- the vehicles and their physics ----

#include "core/random_generators.cpp"
#include "startup_globals.h"
#include "m5_frame_time.inc"

// car_physics.cpp declares its own reduced CollisionWorldBase, with the same virtual slots; it gets a name of its own here, and
// its instance pointer is set to the real world.
#define CollisionWorldBase CarWorldView
#define CollisionWorldHolder CarWorldHolder
#include "car/car_physics.cpp"
#undef CollisionWorldBase
#undef CollisionWorldHolder
template <class T>
T* CarWorldHolder<T>::s_instance;
#include "car/car_wheel.cpp"
#include "overlay2/ov002_gearbox.cpp"

struct NetworkGame {
    u8 inNetworkGame;
};
static NetworkGame tmdsNetworkGame;
static NetworkGame* networkGame = &tmdsNetworkGame;
#include "m5_vehicle_config.inc"

// Two declarations of CarParams describe these bytes (cpp/cars_model.cpp).
static_assert(offsetof(CarParams, frontWheel) == 0x5c && offsetof(CarParams, rearWheel) == 0x68 &&
                  offsetof(CarParams, rpmMin) == 0xa8 && offsetof(CarParams, rpmMax) == 0xac && sizeof(CarParams) == 0x14c,
              "CarParams has the DS's layout");

// The physics' view of the car: storage of its own; what the physics hands over goes on to the car.
static PlayerCarView g_view;
void PlayerCarView::setWheel(int i, const MtxFx43* m, u8 contact, s32 surface, s32 compression) {
    tmdsModelSetWheel(i, m, contact, surface, compression);
}
void PlayerCarView::setHubMatrix(int i, const MtxFx43* m) { tmdsModelSetHub(i, m); }

// ---- the skin shop ----

#include "io/save_tables.h"
#include "io/shop_locks.cpp"
extern "C" {
SaveTables* saveTables;
void loadPlatformProgression(Progression*) {}
void loadRaceProgression(Progression*) {}
void loadPuzzleProgression(Progression*) {}
void loadBlockShop(Progression*) {}
void loadTrackShop(Progression*) {}
void loadSkinShop(Progression* self);
}
#include "m5_progression.inc"
extern "C" {
#include "m5_skin_shop.inc"
}
// The save's bits as Rust gives them, one byte each, in place of the reader over the save chip.
static const u8* g_bits;
static int g_bitCount;
u32 SaveReader::readBits(u32 count) {
    if (count != 1 || g_bitCount <= 0) {
        throw std::runtime_error("ShopLocks::load asked for bits that were not given");
    }
    g_bitCount--;
    return *g_bits++ != 0;
}
void SaveWriter::writeByteBits(u8, u32) { tmdsNotReached("SaveWriter::writeByteBits"); }
SaveTables::SaveTables() {}
SaveTables::~SaveTables() {}

static Progression* g_progression;
static ShopLocks* g_locks;

// ---- the run ----

static CarPhysics* g_physics;  // owned by vehicleConfig
static Gearbox* g_gearbox;
static CollisionWorld* g_world;

static void endCar() {
    tmdsGhostDelete();
    tmdsModelDelete();
    g_physics = 0;
    if (vehicleConfig != 0) {
        for (size_t i = 0; i < vehicleConfig->cars.size(); i++) {
            delete vehicleConfig->cars[i];
        }
        vehicleConfig->cars.clear();
    }
}

static void endShop() {
    if (g_progression != 0) {
        for (u32 i = 0; i < g_progression->skinCount; i++) {
            delete[] g_progression->skins[i]->name;
            delete g_progression->skins[i];
        }
        delete g_progression;
        g_progression = 0;
    }
    delete g_locks;
    g_locks = 0;
    delete saveTables;
    saveTables = 0;
}

static void endAll() {
    endCar();
    endShop();
    delete g_gearbox;
    g_gearbox = 0;
    delete vehicleConfig;
    vehicleConfig = 0;
    CarWorldHolder<CarWorldView>::s_instance = 0;
    delete g_world;
    g_world = 0;
    delete raceSetup;
    raceSetup = 0;
}

static VehicleNameId carName(int environment) {
    return VehicleNameId(raceSetupGetEnvironmentName(raceSetup, environment));
}

static const CarParams* loadedParams(int car) {
    if (car < 0 || car > 2) {
        throw std::runtime_error("no such car");
    }
    const CarParams* p = vehicleConfig->getCarParams(carName(car));
    if (p == &vehicleConfig->defaultCarParams) {
        throw std::runtime_error("the car was not loaded");
    }
    return p;
}

// VehicleConfig::getWheels: front, rear, the two radii.
static void wheelsOf(int car, int* out8) {
    FxVec3 front(0, 0, 0), rear(0, 0, 0);
    vehicleConfig->getWheels(carName(car), &front, &rear, &out8[6], &out8[7]);
    memcpy(out8, &front, 12);
    memcpy(out8 + 3, &rear, 12);
}

}  // namespace tmds_m5

const void* tmdsCarParams(int nameId) {
    using namespace tmds_m5;
    for (size_t i = 0; i < vehicleConfig->carNames.size(); i++) {
        if (vehicleConfig->carNames[i].id == nameId) {
            return vehicleConfig->getCarParams(vehicleConfig->carNames[i]);
        }
    }
    throw std::runtime_error("the car was not loaded");
}

using namespace tmds_m5;

// An entry between these two returns 0 on success, 1 on a fault (tmds_cars_fault says which), 2 out of order, and catches
// every C++ exception. The other entries are noexcept. So none ever unwinds into Rust.
#define TMDS_ENTRY_BEGIN \
    g_fault.clear();     \
    try {
#define TMDS_ENTRY_END                \
    return 0;                         \
    }                                 \
    catch (const std::exception& e) { \
        g_fault = e.what();           \
        return 1;                     \
    }                                 \
    catch (...) {                     \
        g_fault = "C++ exception";    \
        return 1;                     \
    }

extern "C" {

struct TmdsCarsGears {
    int numGears, speed[6], time[6], reverseSpeed, reverseTime;
    int rpmMax, rpmFullEngineBraking, rpmAutoUpshift, torqueEngineBraking;
};
struct TmdsCarsGearbox {
    int gears;
    int ratio[7], torque[7], startRpm[7], downshiftRpm[7];  // [6]: reverse
    int topSpeed;
};
struct TmdsCarsPhysics {
    int gravity, topSpeed;
    int wheelPos[4][3], radius[4], visualMin[4], visualMax[4], travel[4];
};
struct TmdsCarsState {
    int matrix[12];
    int bodyRoll, steering;
    int rotation[4], compression[4];
    int velocity[3], angularVelocity[3];
    int touching, collisions;
};

const char* tmds_cars_fault(void) noexcept { return g_fault.c_str(); }

// Deletes everything, and forgets the scripts.
void tmds_cars_end(void) noexcept {
    endAll();
    g_scripts[0].clear();
    g_scripts[1].clear();
}

int tmds_cars_set_script(int which, const char* data, int len) {
    TMDS_ENTRY_BEGIN
    if (which < 0 || which > 1 || len <= 0) {
        return 2;
    }
    g_scripts[which].assign(data, data + len);
    TMDS_ENTRY_END
}

// VehicleConfig's constructor, with the cars of `mask` (bit = environment) as the race's players; and a flat world: the plane
// trackSceneLoad makes (y = 0, mask -1), of this surface.
int tmds_cars_begin(int mask, int surface) {
    TMDS_ENTRY_BEGIN
    endAll();
    tmds_lua_budget_reset((size_t)64 << 20);
    raceSetup = new RaceSetup();
    for (int e = 0; e < 3; e++) {
        if (mask & (1 << e)) {
            raceSetupAddPlayer(raceSetup, 0, e, 0, -1);
        }
    }
    networkGame->inNetworkGame = 0;
    vehicleConfig = new VehicleConfig();
    g_world = new CollisionWorld();
    CarWorldHolder<CarWorldView>::s_instance = (CarWorldView*)(void*)static_cast<CollisionWorldBase*>(g_world);
    VecFx32 up = {0, FX32_ONE, 0};
    g_world->addShape(g_world->createPlane(&up, 0, (u32)-1, surface));
    TMDS_ENTRY_END
}

// How many cars loadParams kept.
int tmds_cars_count(void) noexcept { return vehicleConfig != 0 ? (int)vehicleConfig->carParams.size() : 0; }

// Number i of a car's CarParams: its field's name in the game's struct, and its value. 2 past the last.
int tmds_cars_number(int car, int i, const char** name, int* value) {
    TMDS_ENTRY_BEGIN
    if (vehicleConfig == 0) {
        return 2;
    }
    const CarParams* p = loadedParams(car);
#define TMDS_NUMBER(field) {#field, p->field}
    const struct {
        const char* name;
        int value;
    } all[] = {
        TMDS_NUMBER(frontRadius), TMDS_NUMBER(rearRadius), TMDS_NUMBER(sideFriction),
        TMDS_NUMBER(steerEffectSpeedFraction1), TMDS_NUMBER(steerEffectSpeedFraction2), TMDS_NUMBER(steerWhenSlow),
        TMDS_NUMBER(steerWhenFast), TMDS_NUMBER(steerSpeedMultiplier), TMDS_NUMBER(suspensionForceLinearY),
        TMDS_NUMBER(suspensionForceLinearXZ), TMDS_NUMBER(suspensionFrictionLinear), TMDS_NUMBER(suspensionForceRoll),
        TMDS_NUMBER(suspensionForcePitch), TMDS_NUMBER(angularFrictionYAir), TMDS_NUMBER(angularFrictionYGround),
        TMDS_NUMBER(angularFrictionYHandbrake), TMDS_NUMBER(angularFrictionXZAir), TMDS_NUMBER(angularFrictionXZGround),
        TMDS_NUMBER(collisionElasticity), TMDS_NUMBER(selfRightingTorque), TMDS_NUMBER(handbrakeFriction),
        TMDS_NUMBER(brakeFriction), TMDS_NUMBER(normalDrivingFriction), TMDS_NUMBER(wheelTravelPhys),
        TMDS_NUMBER(wheelTravelVisualMin), TMDS_NUMBER(wheelTravelVisualMax), TMDS_NUMBER(steerRate),
        TMDS_NUMBER(steerSpring), TMDS_NUMBER(steerFriction), TMDS_NUMBER(steerBrakeFriction),
        TMDS_NUMBER(steerBrakeFrictionLow), TMDS_NUMBER(steerBrakeFrictionHigh), TMDS_NUMBER(steerBrakeRamp),
        TMDS_NUMBER(torqueEngineBraking), TMDS_NUMBER(rpmMin), TMDS_NUMBER(rpmMax), TMDS_NUMBER(rpmFullEngineBraking),
        TMDS_NUMBER(rpmAutoUpshift), TMDS_NUMBER(gearUpShiftDelay), TMDS_NUMBER(fallingRpmFriction),
        TMDS_NUMBER(slipstreamBoost), TMDS_NUMBER(bodyRollMultiplier), TMDS_NUMBER(bodyRollMax),
        TMDS_NUMBER(centreOfGravityInZ), TMDS_NUMBER(speedBoostTorque), TMDS_NUMBER(speedTrapTorque),
        TMDS_NUMBER(airBrakeFactor), TMDS_NUMBER(airDragFactor), TMDS_NUMBER(airTurnFactor), TMDS_NUMBER(airTurnDecay),
        TMDS_NUMBER(driftForwardMultiplier), TMDS_NUMBER(driftEnergyDecay), TMDS_NUMBER(powerSlideIncrement),
        TMDS_NUMBER(powerSlideDecrement),
    };
#undef TMDS_NUMBER
    if (i < 0 || i >= (int)(sizeof(all) / sizeof(all[0]))) {
        return 2;
    }
    *name = all[i].name;
    *value = all[i].value;
    TMDS_ENTRY_END
}

// The rest of CarParams: 12 ints of vectors (front wheel, rear wheel, front and rear chassis corner), spring steering, the
// gears; and VehicleConfig::getWheels (front, rear, radii).
int tmds_cars_rest(int car, int* vectors12, int* spring, TmdsCarsGears* gears, int* wheels8) {
    TMDS_ENTRY_BEGIN
    if (vehicleConfig == 0) {
        return 2;
    }
    const CarParams* p = loadedParams(car);
    memcpy(vectors12, &p->frontWheel, 12);
    memcpy(vectors12 + 3, &p->rearWheel, 12);
    memcpy(vectors12 + 6, &p->chassisExtentRightFront, 12);
    memcpy(vectors12 + 9, &p->chassisExtentRightRear, 12);
    *spring = p->useSpringSteering;
    memset(gears, 0, sizeof(*gears));
    gears->numGears = p->numGears;
    for (int i = 0; i < 6 && i < p->numGears; i++) {
        gears->speed[i] = p->gearSpeed[i];
        gears->time[i] = p->gearTime[i];
    }
    gears->reverseSpeed = p->reverseSpeed;
    gears->reverseTime = p->reverseTime;
    gears->rpmMax = p->rpmMax;
    gears->rpmFullEngineBraking = p->rpmFullEngineBraking;
    gears->rpmAutoUpshift = p->rpmAutoUpshift;
    gears->torqueEngineBraking = p->torqueEngineBraking;
    wheelsOf(car, wheels8);
    TMDS_ENTRY_END
}

// VehicleConfig::getSurfaceParams: its result, then the five numbers.
int tmds_cars_surface(int surface, int* out6) {
    TMDS_ENTRY_BEGIN
    if (vehicleConfig == 0 || surface < 0 || surface > 11) {
        return 2;
    }
    SurfaceParams s;
    out6[0] = vehicleConfig->getSurfaceParams(surface, &s);
    out6[1] = s.sideFriction;
    out6[2] = s.steerWhenFast;
    out6[3] = s.steerWhenSlow;
    out6[4] = s.angularFrictionYGround;
    out6[5] = s.normalDrivingFriction;
    TMDS_ENTRY_END
}

// Gearbox::Gearbox (setParams, gearboxSetGears) on these numbers, and getTopSpeed. Precondition (Rust): 1..6 gears.
int tmds_cars_gearbox(const TmdsCarsGears* in, TmdsCarsGearbox* out) {
    TMDS_ENTRY_BEGIN
    if (in->numGears < 1 || in->numGears > 6) {
        throw std::runtime_error("1 to 6 forward gears");
    }
    CarParams p;
    memset((void*)&p, 0, sizeof(p));
    p.numGears = in->numGears;
    memcpy(p.gearSpeed, in->speed, sizeof(p.gearSpeed));
    memcpy(p.gearTime, in->time, sizeof(p.gearTime));
    p.reverseSpeed = in->reverseSpeed;
    p.reverseTime = in->reverseTime;
    p.rpmMax = in->rpmMax;
    p.rpmFullEngineBraking = in->rpmFullEngineBraking;
    p.rpmAutoUpshift = in->rpmAutoUpshift;
    p.torqueEngineBraking = in->torqueEngineBraking;
    delete g_gearbox;
    g_gearbox = 0;
    g_gearbox = new Gearbox(&p);
    memset(out, 0, sizeof(*out));
    out->gears = (int)g_gearbox->gears.size();
    for (int i = 0; i < 7; i++) {
        if (i < 6 && i >= out->gears) {
            continue;
        }
        const GearboxGear& g = i == 6 ? g_gearbox->reverseGear : g_gearbox->gears[i];
        out->ratio[i] = g.ratio;
        out->torque[i] = g.torque;
        out->startRpm[i] = g.startRpm;
        out->downshiftRpm[i] = g.downshiftRpm;
    }
    out->topSpeed = g_gearbox->getTopSpeed();
    TMDS_ENTRY_END
}

// gearboxGetTorque of the last tmds_cars_gearbox, in gear -1, 0 or 1..n.
int tmds_cars_torque(int gear, const int* rpms, int n, int* out) {
    TMDS_ENTRY_BEGIN
    if (g_gearbox == 0) {
        return 2;
    }
    if (gear < -1 || gear > (int)g_gearbox->gears.size()) {
        throw std::runtime_error("no such gear");
    }
    g_gearbox->gear = gear;
    for (int i = 0; i < n; i++) {
        out[i] = gearboxGetTorque(g_gearbox, rpms[i]);
    }
    TMDS_ENTRY_END
}

// CarWheel::spin on a wheel of this radius and rotation; n cases of (rotation, speed, radius).
int tmds_cars_spin(const int* cases3, int n, int* out) {
    TMDS_ENTRY_BEGIN
    for (int i = 0; i < n; i++) {
        const FxVec3 zero(0, 0, 0);
        CarWheel w(zero, zero, 0, cases3[3 * i + 2], 0, 0);
        w.rotation = cases3[3 * i];
        w.spin(cases3[3 * i + 1]);
        out[i] = w.rotation;
    }
    TMDS_ENTRY_END
}

// A car: VehicleConfig::createCar (CarPhysics, Gearbox) with the PlayerCar cars_model.cpp makes.
int tmds_cars_car(int environment, int skin, int far_, const int* modelSize3, TmdsCarsPhysics* o) {
    TMDS_ENTRY_BEGIN
    if (vehicleConfig == 0) {
        return 2;
    }
    endCar();
    loadedParams(environment);
    if (saveTables == 0) {  // PlayerCar's constructor takes the profile's address from it
        saveTables = new SaveTables();
        saveTables->profile = 0;
    }
    tmdsModelNew(environment, skin, far_, modelSize3);
    g_physics = vehicleConfig->createCar(carName(environment));
    memset((void*)&g_view, 0, sizeof(g_view));
    g_view.modelSizeY = tmdsModelSizeY();
    g_physics->playerCar = &g_view;
    int wheels8[8] = {0};
    wheelsOf(environment, wheels8);
    tmdsGhostReset(wheels8);
    o->gravity = g_physics->gravity;
    o->topSpeed = g_physics->topSpeed;
    for (int i = 0; i < 4; i++) {
        CarWheel* w = g_physics->wheels[i];
        memcpy(o->wheelPos[i], &w->visualPos, 12);
        o->radius[i] = w->radius;
        o->visualMin[i] = w->visualTravelMin;
        o->visualMax[i] = w->visualTravelMax;
        o->travel[i] = w->travel;
    }
    TMDS_ENTRY_END
}

// playerCarSetSkin.
int tmds_cars_set_skin(int skin) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    tmdsModelSetSkin(skin);
    TMDS_ENTRY_END
}

// CarPhysics::updateSurface with all four wheels on `surface`: the five numbers in force.
int tmds_cars_on_surface(int surface, int* out5) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    for (int i = 0; i < 4; i++) {
        g_physics->wheels[i]->surface = surface;
    }
    g_physics->updateSurface();
    const SurfaceParams& s = g_physics->surfaceParams;
    out5[0] = s.sideFriction;
    out5[1] = s.steerWhenFast;
    out5[2] = s.steerWhenSlow;
    out5[3] = s.angularFrictionYGround;
    out5[4] = s.normalDrivingFriction;
    TMDS_ENTRY_END
}

static void stateOut(TmdsCarsState* o) {
    CarPhysics* p = g_physics;
    memcpy(o->matrix, &p->matrix, 48);
    o->bodyRoll = p->bodyRoll;
    o->steering = p->steering;
    o->touching = 0;
    for (int i = 0; i < 4; i++) {
        o->rotation[i] = p->wheels[i]->rotation;
        o->compression[i] = p->wheels[i]->compression;
        o->touching += p->wheels[i]->touching != 0;
    }
    memcpy(o->velocity, &p->velocityX, 12);
    memcpy(o->angularVelocity, &p->angularVelocityX, 12);
    o->collisions = p->collisionCount;
}

// The live car: CarPhysics::updateWheels on this state (each wheel's rotation is first turned by CarWheel::spin at `speed`),
// then the car placed as LocalPlayer::update and PlayerCarList::update do. *state: the physics afterwards.
int tmds_cars_live(const int* matrix12, int bodyRoll, int steering, const int* rotation4, const int* compression4, int speed,
                   TmdsCarsState* state, TmdsCarsParts* parts) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    CarPhysics* p = g_physics;
    memcpy((void*)&p->matrix, matrix12, 48);
    p->bodyRoll = bodyRoll;
    p->steering = steering;
    p->forwardSpeed = speed;
    for (int i = 0; i < 4; i++) {
        p->wheels[i]->rotation = rotation4[i];
        p->wheels[i]->compression = compression4[i];
    }
    tmdsModelBegin(parts);
    p->updateWheels();
    // In a race applySuspension hands the lean over; it is not run here.
    tmdsModelPlace((const MtxFx43*)&p->matrix, bodyRoll);
    stateOut(state);
    TMDS_ENTRY_END
}

// The car put down as LocalPlayer::reset and placeAtStart do: CarPhysics::reset, setMatrix(matrix, TRUE).
int tmds_cars_put_down(const int* matrix12, TmdsCarsState* state) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    g_physics->reset();
    g_physics->setMatrix((const MtxFx43*)matrix12, TRUE);
    stateOut(state);
    TMDS_ENTRY_END
}

// One CarPhysics::update, and the car placed from it.
int tmds_cars_step(TmdsCarsState* state, TmdsCarsParts* parts) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    tmdsModelBegin(parts);
    g_physics->update();
    tmdsModelPlace((const MtxFx43*)&g_physics->matrix, g_view.bodyRoll);
    stateOut(state);
    TMDS_ENTRY_END
}

// GhostPlayer::update with a recording in this state.
int tmds_cars_recorded(const int* matrix12, int bodyRoll, int steering, int wheelAngle, unsigned packed, int* recorded18,
                       TmdsCarsParts* parts) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    tmdsGhostPose(matrix12, bodyRoll, steering, wheelAngle, packed);
    tmdsModelBegin(parts);
    tmdsGhostUpdate(recorded18);
    TMDS_ENTRY_END
}

// A ghost file: CarRecording::loadFile and begin(1, 0, 0). The bytes are read in this call only.
int tmds_cars_ghost_open(const unsigned char* data, int len) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    tmdsGhostOpen(data, len);
    TMDS_ENTRY_END
}

// GhostPlayer::update: the recording's next record, and the car placed from it.
int tmds_cars_ghost_step(int* recorded18, TmdsCarsParts* parts) {
    TMDS_ENTRY_BEGIN
    if (g_physics == 0) {
        return 2;
    }
    tmdsModelBegin(parts);
    tmdsGhostUpdate(recorded18);
    TMDS_ENTRY_END
}

// Progression's constructor with loadSkinShop, and a new save's ShopLocks (its constructor); *rows: how many. Precondition
// (Rust gate): 1..49 rows of four numbers and a string.
int tmds_cars_shop(int* rows) {
    TMDS_ENTRY_BEGIN
    endShop();
    tmds_lua_budget_reset((size_t)64 << 20);
    saveTables = new SaveTables();
    saveTables->profile = 0;
    g_locks = new ShopLocks();
    saveTables->tables[1].table = g_locks;
    g_progression = new Progression();
    *rows = (int)g_progression->skinCount;
    TMDS_ENTRY_END
}

// Row i through getSkinShopEntry: unk_00, price, car, notInShop, owned.
int tmds_cars_shop_row(int i, int* out5, const char** name) {
    TMDS_ENTRY_BEGIN
    if (g_progression == 0 || i < 0 || i >= (int)g_progression->skinCount) {
        return 2;
    }
    const SkinShopEntry* e = getSkinShopEntry(g_progression, i);
    out5[0] = e->unk_00;
    out5[1] = e->price;
    out5[2] = e->car;
    out5[3] = e->notInShop;
    out5[4] = e->owned;
    *name = e->name;
    TMDS_ENTRY_END
}

// ShopLocks::load from a save table's bits (one byte each): 192 of the blocks, 48 of the tracks, 49 of the skins. NULL:
// ShopLocks::reset, a new save's.
int tmds_cars_shop_locks(const unsigned char* bits289) {
    TMDS_ENTRY_BEGIN
    if (g_progression == 0) {  // made last: without it the shop did not load
        return 2;
    }
    if (bits289 == 0) {
        g_locks->reset();
    } else {
        g_bits = bits289;
        g_bitCount = 289;
        SaveReader reader;
        g_locks->load(&reader);
        if (g_bitCount != 0) {
            throw std::runtime_error("ShopLocks::load left bits unread");
        }
    }
    TMDS_ENTRY_END
}

// isSkinLocked with these cheats (Progression::cheats).
int tmds_cars_skin_locked(int car, int skin, unsigned cheats, int* locked) {
    TMDS_ENTRY_BEGIN
    if (g_progression == 0) {
        return 2;
    }
    if (car < 0 || car > 2 || skin < 0 || skin > 15 || skin + car * 16 >= (int)g_progression->skinCount) {
        throw std::runtime_error("no such skin");
    }
    g_progression->cheats = cheats;
    *locked = isSkinLocked(g_progression, car, skin);
    TMDS_ENTRY_END
}

}  // extern "C"
