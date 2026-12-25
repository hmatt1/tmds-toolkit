// Host glue for tmds-oracle (written for this project; not game code): the track reference (M4). See docs/oracle.md, "M4".
//
// Everything game-side is compiled here, in namespace tmds_m4, from the user's checkout: files included whole (LuaRef,
// LuaScript, the piece catalog, the collision shapes and grid) and extracts cut at build time into $OUT_DIR/m4
// (build.rs, m4_extracts, which lists every item and every host transformation with its reason).
//
// The glue drives the game's own entry points in the game's order and keeps no logic of its own:
//   begin   RaceSetup, the counted singletons, TrackScene (its constructor reads config/tracks), trackSceneLoad
//           (sky, lights, ground plane, piece catalog, surroundings), as InGameMode::enter does;
//   load    raceTrackLoad (races, platform), or TrackEditor::enter's trackLoaderLoadTrack + editorGridAddPieces and
//           EditorTestDrive::startTestDrive's raceTrackSetPieces(.., TRUE) (puzzles, prebuilds);
//   custom  a packed track (M8): trackLoaderPack of a table's or of given pieces; trackLoaderUnpack alone; raceTrackLoad with
//           difficulty 6, or TrackEditor::loadTrack's way; TrackEditor::checkTrack with TrackCheckScreen::enter;
//   restart RaceState::restart(TRUE): finish lines, checkpoints, the start piece's collision, the respawn point, the drop.
//
// Stand-ins of ours: shim/tracks/*.h, and below: the file table, ScriptLoader::load (the game's reads a ScriptFile
// through a view with DS offsets), the collision-mesh table, triggers (name and matrix only), the HUD, camera, player,
// sound and editor-UI functions (empty). Guards of ours never choose a result: they record a fault, and the Rust side
// refuses the whole run (tmds_tracks_fault). A script that is missing or withheld ends the run at once (an exception):
// the game would go on with a nil global. The Rust side refuses such a run before it starts, so this is a second line.
#include <nitro.h>

#include <math.h>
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
#include <utility>
#include <vector>

extern "C" {
#include "vendor/lua/include/lua.h"
#include "vendor/lua/include/lualib.h"
#include "vendor/lua/include/lauxlib.h"
void tmds_lua_budget_reset(size_t limit);     // cpp/lua_alloc.c
void tmds_oracle_normalize_path(char* path);  // cpp/normalize_path_harness.cpp: the game's normalizePath
}

// At global scope: M3's library defines the game's NameTable and string pool (src/resources/name_tables.cpp,
// pooled_string_pool.cpp, compiled whole), and this glue uses that one copy.
#include "name_table.h"

// Room in the name tables, as Application::start makes it. Without it a table grows while a track is loaded, and copies every name into
// the pool they all share (0x4000 bytes, src/resources/pooled_string_pool.cpp), which can then be full: the game does not look.
static void reserveNames() {
#include "m4_reserve_names.inc"
}

#include "tmds_rename.h"
#include "track_info_abi.h"
#include "tracks_sdk.h"

namespace tmds_m4 {
struct ObjectPool;
extern "C" {
#include "m4_object_pool.inc"
}
}  // namespace tmds_m4

// `new (pool) T`: the game's, over our pools (plain heap blocks). Placement forms must be global.
inline void* operator new(size_t size, tmds_m4::ObjectPool& pool) {
    return tmds_m4::poolAlloc(&pool, (u32)size, (u32)size);
}
inline void operator delete(void* p, tmds_m4::ObjectPool& pool) { tmds_m4::poolFree(&pool, p, 0, 0); }

namespace tmds_m4 {

// The sine table, filled from the ROM's bytes by Rust (tmds_tracks_set_sine).
static fx16 tmdsRomSinCosTable[4096 * 2];
static bool tmdsSineSet;
#define FX_SinCosTable_ tmdsRomSinCosTable
#include "m4_fx_trig.inc"

#include "file_stream.h"
#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"

// ---- faults and records ----

struct Faults {
    std::string first;
    int cellsOutside;  // writes or reads of a grid cell outside 0..19, diverted
    int phantomReads;  // reads of pieces[255]
    int phantomAlias;  // of those, with a grid word that would be a main-RAM address on the DS
    Faults() : cellsOutside(0), phantomReads(0), phantomAlias(0) {}
    void set(const std::string& what) {
        if (first.empty()) {
            first = what;
        }
    }
};
static Faults g_faults;

// ---- the file table ----

struct TmdsFile {
    const u8* data;  // NULL: the file exists, but its contents were not given (or were refused by the Rust gate)
    s32 len;
};
static std::map<std::string, TmdsFile> g_files;

static std::string normalized(const char* path) {
    std::string s(path);
    s.push_back('\0');
    tmds_oracle_normalize_path(&s[0]);
    s.resize(strlen(s.c_str()));
    return s;
}

struct MemoryFile : FileStream {
    const TmdsFile* file;
    s32 pos;
    explicit MemoryFile(const TmdsFile* f) : file(f), pos(0) {}
    virtual BOOL isOpen() { return file != 0; }
    virtual s32 read(void* buf, s32 size) {
        if (file == 0 || size <= 0) {
            return 0;
        }
        s32 n = file->len - pos;
        n = n > size ? size : n;
        if (n > 0) {
            memcpy(buf, file->data + pos, (size_t)n);
            pos += n;
        }
        return n;
    }
    virtual s32 write(const void*, u32) { return -1; }
    virtual void close() { pos = 0; }
    virtual s32 getSize() { return file != 0 ? file->len : 0; }
};

struct TmdsFileSystem {
    BOOL exists(const char* path) { return g_files.count(normalized(path)) != 0; }
    FileStream* open(const char* path, int) {
        std::map<std::string, TmdsFile>::const_iterator it = g_files.find(normalized(path));
        if (it == g_files.end()) {
            return new MemoryFile(0);
        }
        if (it->second.data == 0) {
            g_faults.set("the game opened a file the oracle withholds: " + it->first);
            return new MemoryFile(0);
        }
        return new MemoryFile(&it->second);
    }
};
static TmdsFileSystem tmdsFileSystem;
static TmdsFileSystem* fileSystem = &tmdsFileSystem;

// ---- pools ----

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

// ---- Lua: the game's LuaRef and LuaScript ----

#include "m4_lua_ref_h.inc"
#include "lua/lua_ref.cpp"

// The copy constructor the host needs (see build.rs): the copy holds a registry reference of its own, as operator= does.
LuaRef::LuaRef(const LuaRef& rhs) : type(6), L(rhs.L), ref(-1) { *this = rhs; }

#include "m4_lua_script_h.inc"
#include "lua/lua_script.cpp"
#include "m4_script_loader_h.inc"

struct ScriptFile {
    s32 fileSize = 0;
    char* fileData = nullptr;
    BOOL load(const char* name_);
    ~ScriptFile() { delete[] fileData; }
};
#include "m4_script_file.inc"

ScriptLoader* ScriptLoader::s_instance;
ScriptLoader::ScriptLoader() {}

static int abortOnPanic(lua_State* L) {
    const char* m = lua_tostring(L, -1);
    fprintf(stderr, "tmds-oracle: Lua panic in the track glue: %s\n", m != 0 ? m : "?");
    abort();
    return 0;
}

// ScriptLoader::load (src/lua/script_loader.cpp) with the resource table's part done directly: ScriptFile::load, then the
// game's LuaScript::run and collectGarbage. The game hands run its ScriptFile through LuaChunkView, a view with the DS's
// offsets; here the view is filled in.
LuaScriptPtr ScriptLoader::load(const ScriptName& path) {
    ScriptName name(path);
    ScriptFile file;
    if (!file.load(name.c_str())) {
        throw std::runtime_error(std::string("script not found or withheld: ") + name.c_str());
    }
    LuaScriptPtr ret;
    ret = new LuaScript();
    lua_atpanic(ret->L, abortOnPanic);
    LuaChunkView view;
    view.name = name;
    view.data = file.fileData;
    view.size = (u32)file.fileSize;
    if (!ret->run(&view)) {
        throw std::runtime_error(std::string("script did not run: ") + name.c_str());
    }
    ret->collectGarbage();
    return ret;
}

// ---- the race setup, the track's header ----

#include "application.h"
#include "graphics_manager.h"
#include "save_tables.h"
#include "race_setup.h"
extern "C" void raceSetupShuffleTracks(RaceSetup*) {}  // the Quick Race order: not used
#include "m4_race_setup.inc"
#include "m4_track_info.inc"

Application* application;
GraphicsManagerBase* graphicsManager;
// The one saved track (M8), whatever its number: packed bytes from Rust, in a buffer as long as the game's, zeros behind them.
struct PackedTrack {
    u8 bytes[sizeof(((SavedTracks*)0)->trackBuffer)];
    u16 size;  // 0: none
};
static PackedTrack g_packed;
static SavedTracks tmdsSavedTracks;
SavedTracks* savedTracks = &tmdsSavedTracks;
u8* SavedTracks::readTrack(int, u16* size, s32* error) {
    if (g_packed.size == 0) {
        g_faults.set("a saved track was asked for");
        *error = 1;
        return 0;
    }
    *error = 0;
    *size = g_packed.size;
    return g_packed.bytes;
}
#include "m4_parse_info.inc"
// The game parses the headers when it loads the save, and copies one here.
void SavedTracks::getInfo(int, TrackInfo* out) {
    if (g_packed.size == 0) {
        g_faults.set("a saved track's header was asked for");
        return;
    }
    parseInfo(g_packed.bytes, out);
}

// ---- visuals ----

#include "visual.h"
#include "visual3d.h"
ObjectPool visual3dPool(1, "tmds");
#include "m4_visual.inc"
Visual::~Visual() {}  // the game also deletes `context`, which nothing here sets
#include "m4_visual3d.inc"
#include "m4_visual3d_next.inc"

struct ShopBlockListScreen {
#include "m4_set_model_name.inc"
};
// The name overlay 2 calls it by, with mwcc's mangling (src/menus/set_model_name.h).
extern "C" void _ZN19ShopBlockListScreen12setModelNameEP8Visual3d6NameIdI13GraphicsNamesE(
    Visual3d* v, const NameId<GraphicsNames>& key) {
    ShopBlockListScreen::setModelName(v, key);
}

struct Visual3dView : virtual RefCounted {};

struct ParticleSystem : virtual RefCounted {};
struct GroundParticles : ParticleSystem {
    GroundParticles(const char*) {}
};
struct VisualParticle : Visual {
    RefPtr<ParticleSystem> system;
    NameId<GraphicsNames> textureName;
    fx32 scaleX, scaleY, scaleZ;
    u8 drawImmediately;
    VisualParticle() : scaleX(0), scaleY(0), scaleZ(0), drawImmediately(0) {}
};
#include "m4_particle_system.inc"
#include "m4_particle_texture.inc"

// ---- collision ----

#include "collision_shape.h"
#include "collision/collision_shape.cpp"
#include "m4_collision_world_h.inc"
#include "collision_grid.h"
#include "collision/collision_grid.cpp"
#include "collision_mesh.h"

ObjectPool spherePrimitivePool(1, "tmds");
ObjectPool box3dPrimitivePool(1, "tmds");
ObjectPool plane3dPrimitivePool(1, "tmds");
ObjectPool trimeshPrimitivePool(1, "tmds");

// Material values are the M3 oracle's (m3::hzc); no query here reads them, only that the materials exist.
void CollisionMesh::parseMaterialValues(MaterialProperties*, const char*) {}

// The segment query's walk over the mesh's grid, observed: the game's walkGridSegment runs with a callback that notes which
// axes each step moved along and passes the cell on to the game's own callback.
struct WalkRecord {
    BOOL (*inner)(u32* cell, CollisionMesh* mesh);
    bool started;
    u32 last[3];
    int steps[8];  // by axes moved: 1 x, 2 y, 4 z, added up when several move at once
};
static WalkRecord g_walk;
static BOOL noteWalkStep(u32* cell, CollisionMesh* mesh) {
    int axes = 0;
    for (int i = 0; i < 3; i++) {
        axes |= g_walk.started && cell[i] != g_walk.last[i] ? 1 << i : 0;
        g_walk.last[i] = cell[i];
    }
    g_walk.steps[axes] += g_walk.started;
    g_walk.started = true;
    return g_walk.inner(cell, mesh);
}
static BOOL observedWalk(const VecFx32* from, const VecFx32* to, BOOL (*inner)(u32*, CollisionMesh*), CollisionMesh* mesh) {
    g_walk.inner = inner;
    g_walk.started = false;
    return walkGridSegment(from, to, noteWalkStep, mesh);
}
#define walkGridSegment observedWalk
#include "m4_collision_mesh.inc"
#undef walkGridSegment
// How the game makes the grid of a mesh without one: no track needs it, writers of .hzc files are compared with it.
#include "m4_unit_cube.inc"
#include "m4_build_grid.inc"

// The game's helper stores the material's MaterialProperties in a counted pointer to CollisionShape through a void* cast,
// which works only because mwcc lays both classes' virtual base out alike; MSVC does not. Nothing here reads the
// properties, so only the name is kept (the surface of a hit asks only whether the shape has materials).
static inline void addShapeMaterial(CollisionShape* self, const CameraNameId& id, MaterialProperties*) {
    self->materials.push_back(ShapeMaterial());
    self->materials.back().name = id;
}
#include "m4_trimesh.inc"

static void notReached(const char* what) {
    fprintf(stderr, "tmds-oracle: %s is not part of the track oracle\n", what);
    abort();
}
// The virtual slots of the shapes and the world that nothing here calls.
void TrimeshPrimitive::transform(u32, u32) { notReached("TrimeshPrimitive::transform"); }
void TrimeshPrimitive::vf4(u32, u32) { notReached("TrimeshPrimitive::vf4"); }
void TrimeshPrimitive::rebuildGrid(u32, u32, u32) { notReached("TrimeshPrimitive::rebuildGrid"); }
void TrimeshPrimitive::drawDebug(u32, u32) { notReached("TrimeshPrimitive::drawDebug"); }
BOOL TrimeshPrimitive::intersectQueuedSegments(std::vector<QueuedSegment>*, VecFx32*, VecFx32*) {
    notReached("TrimeshPrimitive::intersectQueuedSegments");
    return FALSE;
}
CollisionWorld::CollisionWorld() : queryMask(0), queryExclude(0), unk_3C(0), unk_40(0) {}
CollisionWorld::~CollisionWorld() {}
CollisionShape* CollisionWorld::createSphere(fx32, u32) {
    notReached("createSphere");
    return 0;
}
CollisionShape* CollisionWorld::createBox(const VecFx32*, u32) {
    notReached("createBox");
    return 0;
}
CollisionShape* CollisionWorld::createTrimeshWithGrid(const NameId<GraphicsNames>&, u32, u32, u32, u32) {
    notReached("createTrimeshWithGrid");
    return 0;
}
BOOL CollisionWorld::collideShapes(CollisionShape*, CollisionShape*, CollisionHit*) {
    notReached("collideShapes");
    return FALSE;
}
void CollisionWorld::setQueryMasks(u32, u32) { notReached("setQueryMasks"); }
void CollisionWorld::queueSegment(const CollisionSegment*, std::vector<CollisionHit>*) { notReached("queueSegment"); }
BOOL CollisionWorld::castQueuedSegments() {
    notReached("castQueuedSegments");
    return FALSE;
}
BOOL CollisionWorld::collideShape(CollisionShape*, CollisionHit*, u32, u32) {
    notReached("collideShape");
    return FALSE;
}
void CollisionWorld::removeAllShapes() { notReached("removeAllShapes"); }
void CollisionWorld::releaseMeshes() {}
void CollisionWorld::drawDebug(u32, u32) { notReached("CollisionWorld::drawDebug"); }
#include "m4_collision_world.inc"

// CollisionMeshTable: one mesh per name, loaded with the game's CollisionMesh::load when a shape is made of it (as
// CollisionMeshTable::create does). While the dup pass only names the variants, nothing is loaded.
struct MeshEntry {
    NameId<GraphicsNames> name;
    RefPtr<CollisionMesh> mesh;
};
static std::vector<MeshEntry> g_meshes;
static bool g_meshesLazy;

template <>
ResourceTable<CollisionMeshTable>::Handle ResourceTable<CollisionMeshTable>::get(const NameId<GraphicsNames>& name,
                                                                                 BOOL) {
    Handle h;
    if (g_meshesLazy) {
        return h;
    }
    for (size_t i = 0; i < g_meshes.size(); i++) {
        if (g_meshes[i].name == name) {
            h.p = g_meshes[i].mesh;
            return h;
        }
    }
    MeshEntry e;
    e.name = name;
    e.mesh = new CollisionMesh();
    const char* text = e.name.c_str();
    BOOL ok = text != 0 && strlen(text) > 5 && e.mesh->load(text);
    e.mesh->loading = 0;
    e.mesh->loaded = ok ? 1 : 0;
    if (!ok) {
        g_faults.set(std::string("collision mesh not loaded: ") + (text != 0 ? text : "(no name)"));
    }
    g_meshes.push_back(e);
    h.p = e.mesh;
    return h;
}

// ---- the piece catalog, the pieces ----

#include "m4_track_piece_decls_h.inc"
#include "overlay2/ov002_track_piece_catalog.cpp"
#include "ov002_track_scene.h"
#include "m4_track_piece.inc"
#include "m4_piece_model.inc"

#include "m4_model_exists.inc"

#include "m4_track_loader_struct.inc"
static TrackLoader tmdsTrackLoader;
static TrackLoader* trackLoader = &tmdsTrackLoader;
extern "C" {
#include "m4_track_loader_decls.inc"
}
#include "m4_track_loader.inc"

// ---- the race ----

#include "ov002_race_track.h"
#include "ov002_editor_grid.h"

struct CameraManager;
static CameraManager* cameraManager;
static void cameraManagerSetChosenKind(CameraManager*, int) {}
static void cameraManagerSetSwitchEnabled(CameraManager*, int) {}
static int cameraManagerGetCycleKind(CameraManager*) { return 1; }
static void cameraManagerSwitchTo(CameraManager*, int, int) {}
// A new profile's cameras[] (Profile::reset, src/io/profile.cpp): 0. The game reads it at a DS byte offset.
static s32 profileCameraValue(s32) { return 0; }

struct NetworkGame {
    u8 inNetworkGame;
    u16 trackDataSize;
    u8* trackData;
};
static NetworkGame* networkGame;

extern "C" void trackSceneSetStartModel(TrackScene* self, Visual3d* startModel);
static Visual3d* g_startModel;
void trackSceneSetStartModel(TrackScene*, Visual3d* startModel) { g_startModel = startModel; }

// Triggers: the name and the matrix they are made with.
struct Trigger {
    std::string name;
    MtxFx43 matrix;
    int kind;  // 0 finish, 1 checkpoint
    Trigger(int kind_, const char* name_, const MtxFx43* m) : name(name_), matrix(*m), kind(kind_) {}
    virtual ~Trigger() {}
    void setDebugDrawn(u8) {}
};
struct CheckpointTriggerPart {
    s32 pieceIndex;
};
struct CheckpointTrigger : Trigger {
    CheckpointTriggerPart part;
    CheckpointTrigger(const char* name_, const MtxFx43* m) : Trigger(1, name_, m) { part.pieceIndex = -1; }
};
struct FinishLineTrigger : Trigger {
    FinishLineTrigger(const char* name_, const MtxFx43* m) : Trigger(0, name_, m) {}
};
struct TriggerList {
    std::vector<Trigger*> items;
};
static TriggerList tmdsTriggerList;
static TriggerList* triggerList = &tmdsTriggerList;
static void triggerListAdd(TriggerList* list, Trigger* t) { list->items.push_back(t); }
static void triggerListClear(TriggerList* list) {
    for (size_t i = 0; i < list->items.size(); i++) {
        delete list->items[i];
    }
    list->items.clear();
}

// grid[y][x][z], refusing a cell outside the grid: the game has no check and would write next to it. A refused cell reads
// as empty.
static u8& checkedCell(u8 (*grid)[20][20], s32 x, s32 y, s32 z, u8 empty) {
    static u8 outside;
    if (x < 0 || x >= 20 || y < 0 || y >= 20 || z < 0 || z >= 20) {
        g_faults.cellsOutside++;
        g_faults.set("a piece covers a cell outside the 20 x 20 x 20 grid");
        outside = empty;
        return outside;
    }
    return grid[y][x][z];
}
static u8& tmdsGridCell(RaceTrack* self, s32 x, s32 y, s32 z) { return checkedCell(self->grid, x, y, z, 0xff); }
static u8& tmdsEditorCell(EditorGrid* self, s32 y, s32 x, s32 z) { return checkedCell(self->grid, x, y, z, 0); }
// The game's cellAt adds the DS's byte offset of RaceTrack::grid to the object's address; raceTrackFillGrid gets ours.
#define cellAt tmdsGridCell

// pieces[idx] for the neighbour search. For an empty cell (0xff) the DS reads 128 words past the array: RaceTrack::pieces
// is at 0x60 and grid at 0x25c there, so pieces[255] is the grid word at byte 0x200. It equals a piece's address only if
// it is a main-RAM address; then the oracle refuses the run, else no piece matches (NULL, and no piece here is NULL).
static TrackPiece* tmdsPieceInSlot(RaceTrack* self, u8 idx) {
    if (idx < 127) {
        return self->pieces[idx];
    }
    g_faults.phantomReads++;
    const u8* w = (const u8*)self->grid + (0x60 + 255 * 4 - 0x25c);
    u32 word = w[0] | (w[1] << 8) | (w[2] << 16) | ((u32)w[3] << 24);
    if (idx != 0xff || (word >= 0x02000000 && word < 0x02400000)) {
        g_faults.phantomAlias++;
        g_faults.set("pieces[255] could be a piece's address on the DS");
    }
    return 0;
}

#include "m4_race_track.inc"
#undef cellAt

// ---- the editor's grid (puzzles and prebuilds) ----

#include "m4_editor_folder.inc"
// The fields of the game's class (src/overlay2/ov002_editor_ui.h) that its functions here use.
struct EditorUi {
    u8 trackValid;
    std::vector<EditorFolder*> folders;
    EditorFolder* currentFolder;
};
static EditorUi tmdsEditorUi;
static EditorUi* editorUi = &tmdsEditorUi;
static void editorUiEnableRedo(EditorUi*, int) {}
static void editorUiEnableUndo(EditorUi*, int) {}
static void editorUiShowFolder(EditorUi*, EditorFolder*, int) {}
// In a puzzle that somebody solves, as the game does after each change: TrackEditor::syncRaceTrack.
static bool g_solving;
static void editorUiUpdateMeter(EditorUi*) {
    if (g_solving) {
        raceTrackSetPieces(raceTrack, editorGrid->pieces, 0);
    }
}
static void dropFolders() {
    for (size_t i = 0; i < editorUi->folders.size(); i++) {
        delete editorUi->folders[i];
    }
    editorUi->folders.clear();
    editorUi->currentFolder = 0;
}
#include "m4_editor_grid.inc"
EditorGrid::~EditorGrid() {
    for (size_t i = 0; i < undoPool.size(); i++) {
        delete undoPool[i];
    }
}

// ---- the scene ----

#include "m4_track_scene.inc"

// ---- the race state ----

struct PlayerView {
    void reset() {}
};
// Only what loadFile fills in.
struct CarRecording : RefCounted {
    u32 finishTime = 0, lapCount = 0, checkpointCount = 0;
    std::vector<u32> checkpointTimes;
    u32 dataSize = 0, position = 0;
    u8* buffer = nullptr;
    u8 fromFile = 0;
    void loadFile(const char* path);
    virtual ~CarRecording() { delete[] buffer; }
};
#include "m4_car_recording.inc"
struct GhostPlayer {
    RefPtr<CarRecording> recording;
};
struct PlayerManager {
    PlayerView local;
    u32 ghostCount;
    GhostPlayer ghosts[3];
    PlayerManager() : ghostCount(0) {}
};
static PlayerManager* playerManager;
static void playerManagerResetAll(PlayerManager*) {}
static void playerManagerStartAll(PlayerManager*) {}
static PlayerView* playerManagerGetLocalPlayer(PlayerManager* self) { return &self->local; }
static GhostPlayer* playerManagerGetGhost(PlayerManager* self, s32 i) { return &self->ghosts[i]; }

struct RaceHud;
static RaceHud* raceHud;
static void raceHudRestart(RaceHud*, int) {}
struct CarRumble;
static CarRumble* carRumbleGetInstance() { return 0; }
static void carRumbleApplyOption(CarRumble*) {}
struct BrightnessFade;
static BrightnessFade* brightnessFade;
static void brightnessFadeToNormal(BrightnessFade*, int, int, int) {}

// The fields of the game's class (src/race/race_state.h) that restart and setRespawnPoint use.
struct RaceState {
    VecFx32 respawnPosition, respawnDirection;
    s32 respawnCheckpoint, lapsLeft, countdownStep;
    u32 checkpointsPassed;
    u8 countdownRunning, finished, skipFinishLine;
    RaceState() { memset(this, 0, sizeof(*this)); }
    void setRespawnPoint(const VecFx32*, int, TrackPiece*);
    void restart(BOOL);
};
#include "m4_race_state.inc"

// race_state.cpp reads the piece kinds through this view, by offset: before the two name pointers the host's layout is the
// DS's.
static_assert(offsetof(TrackPieceInfoView, groundOffset) == offsetof(TrackPieceInfo, groundOffsetX), "view layout");
static_assert(offsetof(TrackPieceInfoView, raisedOffset) == offsetof(TrackPieceInfo, raisedOffsetX), "view layout");
static_assert(offsetof(TrackPieceInfoView, direction) == offsetof(TrackPieceInfo, directionX), "view layout");

// ---- the editor's track check ----

struct StateMachine {
    int next;
    void setNextState(int state) { next = state; }
};
static StateMachine tmdsStateMachine;
static StateMachine* stateMachine = &tmdsStateMachine;
static void editorUiShowHelp(EditorUi*, int, int) {}
struct MenuScreen {
    void enter(int) {}  // shows the message for `result`
};
struct TrackCheckScreen : MenuScreen {
    s32 result;
    void enter(int prevState);
};
#include "m4_track_check.inc"

// ---- medals and times ----

extern "C" {
#include "m4_progression_decls.inc"
// The shops' tables: not read.
void loadBlockShop(Progression*) {}
void loadTrackShop(Progression*) {}
void loadSkinShop(Progression*) {}
}
#include "m4_progression.inc"

// ---- the editor at work (M21) ----

#include "m4_editor_bar.inc"
static void editorUiShowPieceMoveButtons(EditorUi*, int) {}
// The one field editorGridIsFull reads: everything is unlocked, so that only the number of blocks counts.
struct Unlocked {
    u8 unlockAll;
};
static Unlocked tmdsUnlocked = {1};
#define progression (&tmdsUnlocked)
#include "m4_editor_edits.inc"
#undef progression

#include "m4_author_retries.inc"
struct SoundEffectNames {
    int editorStamp;
};
static SoundEffectNames* soundEffectNamesGetInstance() {
    static SoundEffectNames names;
    return &names;
}
struct AudioManager {
    void playSound(const int*) {}
};
static AudioManager* audioManager;
// The fields of the game's class (src/editor/track_editor.h) that its two functions use.
struct TrackEditor {
    u8 isPuzzle, modified, selectedFromRot;
    TrackPiece* selectedPiece;
    VecFx32 selectedFromPos;
    FxVec3 cursor;
    void setEditMode(int) {}
    BOOL placeNewPiece(TrackPiece* piece);
    BOOL commitMove();
};
#include "m4_editor_hand.inc"
// race_state.cpp has a getPiece of its own, above.
namespace heights {
#include "m4_editor_heights.inc"
}

struct RaceResultScreen {
    s32 raceTime;
    u32 retries;
    s32 getRaceMedal();
    s32 getPlatformMedal();
};
#include "m4_race_medal.inc"

struct DigitSprite {
    int cell;
    s32 paletteOffset;
    void setCell(int c) { cell = c; }
};
struct HudTimer {
    DigitSprite* digits[8];
    struct {
        fx32 seconds;
    } time;
    s32 digitCell;
    s32 separatorCell;
    s32 palette;
    u8 dashes;
    void updateDigits();
};
#include "m4_hud_timer.inc"

// ---- what trackSceneLoad and trackSceneUpdate give the renderer ----

struct LightCall {
    int set;
    int dir[3];
    int color[4];
};
struct SceneRecord {
    LightCall lights[4];
    int lightMask[2];
    int slotColors[2][3][4];
    int fogOn, fogSlope, fogOffset;
    int fogColor[4];
    std::vector<std::string> loaded;
    std::vector<std::string> kept;
};
static SceneRecord g_scene;

static void colorOut(const FxColor& c, int* out) {
    out[0] = c.r;
    out[1] = c.g;
    out[2] = c.b;
    out[3] = c.a;
}
static std::string nameText(const NameId<GraphicsNames>& name) {
    NameId<GraphicsNames> copy(name);
    const char* s = copy.c_str();
    return s != 0 ? s : "";
}

void GraphicsManagerBase::loadModel(const NameId<GraphicsNames>& name, BOOL) { g_scene.loaded.push_back(nameText(name)); }
void GraphicsManagerBase::keepModel(const NameId<GraphicsNames>& name, BOOL) { g_scene.kept.push_back(nameText(name)); }
void GraphicsManagerBase::setLight(int i, const VecFx32* dir, const FxColor* color) {
    LightCall& l = g_scene.lights[i & 3];
    l.set++;
    l.dir[0] = dir->x;
    l.dir[1] = dir->y;
    l.dir[2] = dir->z;
    colorOut(*color, l.color);
}
void GraphicsManagerBase::setMaterialColors(int slot, int lightMask, const FxColor& ambient, const FxColor& diffuse,
                                            const FxColor& specular) {
    g_scene.lightMask[slot & 1] = lightMask;
    colorOut(ambient, g_scene.slotColors[slot & 1][0]);
    colorOut(diffuse, g_scene.slotColors[slot & 1][1]);
    colorOut(specular, g_scene.slotColors[slot & 1][2]);
}
void GraphicsManagerBase::setFog(int on, const FxColor& color, int slope, int offset) {
    g_scene.fogOn = on;
    g_scene.fogSlope = slope;
    g_scene.fogOffset = offset;
    colorOut(color, g_scene.fogColor);
}

// ---- the run ----

static RaceState* g_state;
static std::string g_text;

static void endRun() {
    triggerListClear(triggerList);
    g_solving = false;
    dropFolders();
    if (raceTrack != 0) {
        if (editorGrid != 0) {
            // Modes 6 and 7: the editor's grid owns the pieces, and ~RaceTrack leaves them.
            for (int i = 0; i < 127; i++) {
                delete editorGrid->pieces[i];
                editorGrid->pieces[i] = 0;
            }
        }
        delete raceTrack;
        raceTrack = 0;
    }
    delete editorGrid;
    editorGrid = 0;
    delete g_state;
    g_state = 0;
    delete trackScene;
    trackScene = 0;
    delete CollisionWorldBase::s_instance;
    CollisionWorldBase::s_instance = 0;
    g_meshes.clear();
    delete trackPieceCatalog;
    trackPieceCatalog = 0;
    delete application;
    application = 0;
    delete (GraphicsManager*)graphicsManager;
    graphicsManager = 0;
    delete raceSetup;
    raceSetup = 0;
    delete playerManager;
    playerManager = 0;
    delete networkGame;
    networkGame = 0;
    g_startModel = 0;
}

static void startRun() {
    endRun();
    g_faults = Faults();
    g_scene = SceneRecord();
    g_walk = WalkRecord();
    g_meshesLazy = false;
    showPieceMarkers = 0;
    // No Lua state is alive between runs: the budget starts afresh (cpp/lua_alloc.c).
    tmds_lua_budget_reset((size_t)64 << 20);
}

// Pieces on their own, while the race's track and the editor's grid are there and empty: a TrackPiece looks at both.
struct LoosePieces {
    std::vector<uintptr_t> list;
    LoosePieces() {
        g_meshesLazy = true;
        raceTrack = new RaceTrack();
        editorGrid = new EditorGrid();
    }
    // Also the pieces the editor's grid was given: it only points to them. ~RaceTrack finds none.
    ~LoosePieces() {
        for (size_t i = 0; i < list.size(); i++) {
            delete (TrackPiece*)list[i];
        }
        delete raceTrack;
        raceTrack = 0;
        delete editorGrid;
        editorGrid = 0;
    }
    void rows(int* out5, int cap) const {
        for (size_t i = 0; i < list.size() && (int)i < cap; i++) {
            const TrackPiece* p = (const TrackPiece*)list[i];
            const int row[5] = {(int)p->id, p->rotation, p->position.x, p->position.y, p->position.z};
            memcpy(out5 + i * 5, row, sizeof(row));
        }
    }
    std::vector<TrackPiece*> pieces() const {
        std::vector<TrackPiece*> out;
        for (size_t i = 0; i < list.size(); i++) {
            out.push_back((TrackPiece*)list[i]);
        }
        return out;
    }
};

static TrackPiece* pieceAt(int i, int pillar) {
    if (raceTrack == 0 || i < 0 || i >= 127 || raceTrack->pieces[i] == 0) {
        return 0;
    }
    TrackPiece* p = raceTrack->pieces[i];
    if (pillar < 0) {
        return p;
    }
    return pillar < 4 ? p->pillars[pillar] : 0;
}

static void mtxOut(const MtxFx43& m, int* out) {
    for (int i = 0; i < 12; i++) {
        out[i] = m.a[i];
    }
}

}  // namespace tmds_m4

using namespace tmds_m4;

// An entry between these two returns 0 on success, 1 on a fault (tmds_tracks_fault says which), 2 out of order, and catches
// every C++ exception. The other entries run no script and are noexcept: an exception there (only out of memory) ends the
// process. So none ever unwinds into Rust.
#define TMDS_ENTRY_BEGIN try {
#define TMDS_ENTRY_END                                           \
    return g_faults.first.empty() ? 0 : 1;                       \
    }                                                            \
    catch (const std::exception& e) {                            \
        g_faults.set(std::string("C++ exception: ") + e.what()); \
        return 1;                                                \
    }                                                            \
    catch (...) {                                                \
        g_faults.set("C++ exception");                           \
        return 1;                                                \
    }

extern "C" {

struct TmdsTrackPieceOut {
    int id, shapeId, dupIndex, checkpointNumber;
    int position[3];
    int gridPos[3];
    int rotation, raised, hasLowModel, fixed, pillarCount;
    int matrix[12];
    int hasLow;
    int lowMatrix[12];
};

struct TmdsTrackStateOut {
    int pieceCount;
    int infoLapCount, infoEnvironment, infoTimeOfDay, infoAuthorTime, infoGold, infoSilver, infoBronze, infoHasAuthorName;
    int lapCount, multilap;
    int startPiece;
    int starts, finishes, checkpointCount;
    int startModelIsStartPiece;
    int phantomReads, phantomAlias, cellsOutside;
    int triggers;
    int lapsLeft;
};

struct TmdsTrackHitOut {
    int hits;
    int what;  // -1 none, 0 the ground plane, 1 the start piece, 2 + k its pillar k
    int distance;
    int point[3];
    int normal[3];
    int surface;
    int triangle;  // of the shape's mesh, in file order; -1 for the ground plane
};

struct TmdsTrackStartOut {
    int respawnPosition[3];
    int respawnDirection[3];
    int respawnCheckpoint;
    int startMatrix[12];
    int shapes;
};

struct TmdsTrackSceneOut {
    int fogColor[4], material0[3][4], groundColor[4], material1[3][4];
    int skySpinSpeed, skyAngle, balloonVariant, randomCalls;
    int skyDrawOrder, skyScale[3], skyMatrix[12];
    int groundDrawOrder;
    int lights[4][3], lightColors[4][4], lightSets[4];
    int lightMask[2], slotColors[2][3][4];
    int fogOn, fogSlope, fogOffset, fogCallColor[4];
    int backdropDrawOrder[4], backdropMatrix[4][12];
    int farClip, nearClip;
    int groundNormal[3], groundSurface;
    int loadedModels, keptModels;
};

void tmds_tracks_files_reset(void) noexcept {
    endRun();
    reserveNames();
    memset(&g_packed, 0, sizeof(g_packed));
    g_files.clear();
}

// Registers a file; data NULL: only that it exists. The bytes must stay valid until the next reset.
int tmds_tracks_file_add(const char* path, const unsigned char* data, int len) {
    TMDS_ENTRY_BEGIN
    TmdsFile f = {data, len};
    g_files[normalized(path)] = f;
    return 0;
    TMDS_ENTRY_END
}

void tmds_tracks_set_sine(const short* pairs) noexcept {
    memcpy(tmdsRomSinCosTable, pairs, sizeof(tmdsRomSinCosTable));
    tmdsSineSet = true;
}

const char* tmds_tracks_fault(void) noexcept { return g_faults.first.c_str(); }

void tmds_tracks_end(void) noexcept { endRun(); }

// raceSetupReadTrackInfo(path), the outputs preset as raceSetupSetRace presets them (environment = its argument, 3 for
// platform and puzzle; timeOfDay 1; time 0) and lap to -1 (uninitialised in the game).
int tmds_tracks_read_info(const char* path, int* env_tod_lap_time) {
    TMDS_ENTRY_BEGIN
    startRun();
    raceSetup = new RaceSetup();
    s32 v[4] = {3, 1, -1, 0};
    raceSetupReadTrackInfo(raceSetup, path, &v[0], &v[1], &v[2], &v[3]);
    for (int i = 0; i < 4; i++) {
        env_tod_lap_time[i] = v[i];
    }
    endRun();
    TMDS_ENTRY_END
}

// Preconditions: the sine table is set; environment and time of day in 0..2; difficulty in 0..5.
int tmds_tracks_begin(int mode, int difficulty, int track_number, int environment, int time_of_day, int random) {
    TMDS_ENTRY_BEGIN
    startRun();
    if (!tmdsSineSet) {
        return 2;
    }
    application = new Application();
    application->layer0 = new Layer();
    application->layer1 = new Layer();
    application->layer0->camera = new Camera();
    application->layer1->camera = application->layer0->camera;
    application->random.value = random;
    graphicsManager = new GraphicsManager();
    playerManager = new PlayerManager();
    networkGame = new NetworkGame();
    memset(networkGame, 0, sizeof(*networkGame));
    raceSetup = new RaceSetup();
    raceSetup->mode = mode;
    raceSetup->difficulty = difficulty;
    raceSetup->trackNumber = track_number;
    raceSetup->environment = environment;
    raceSetup->timeOfDay = time_of_day;
    new CollisionWorld();  // sets CollisionWorldBase::s_instance
    trackPieceCatalog = new TrackPieceCatalog();
    trackScene = new TrackScene();
    trackSceneLoad(trackScene);
    TMDS_ENTRY_END
}

// Whether the catalog has the piece (the game dereferences what it finds, or NULL). Precondition: begin succeeded.
int tmds_tracks_catalog_has(int id) noexcept {
    return trackPieceCatalog != 0 && trackPieceCatalog->pieces.find(id) != trackPieceCatalog->pieces.end();
}

// trackLoaderLoadTrack on its own into a fresh TrackInfo, the race's grid empty: the pieces in the loader's order, five
// ints each (id, rotation, x, y, z), at most `cap` of them; *count how many there were. After begin, before load.
int tmds_tracks_load_rows(const char* name, int* out5, int cap, int* count) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0) {
        return 2;
    }
    g_meshesLazy = true;
    raceTrack = new RaceTrack();
    EditorGrid* grid = new EditorGrid();
    editorGrid = grid;
    TrackInfo info;
    std::vector<uintptr_t> list;
    trackLoaderLoadTrack(trackLoader, &info, name, &list);
    *count = (int)list.size();
    for (size_t i = 0; i < list.size(); i++) {
        TrackPiece* p = (TrackPiece*)list[i];
        if ((int)i < cap) {
            int* o = out5 + i * 5;
            o[0] = p->id;
            o[1] = p->rotation;
            o[2] = p->position.x;
            o[3] = p->position.y;
            o[4] = p->position.z;
        }
        delete p;
    }
    delete raceTrack;
    raceTrack = 0;
    delete editorGrid;
    editorGrid = 0;
    TMDS_ENTRY_END
}

// Loads the track. name NULL: raceTrackLoad, which makes the name from the race setup (modes 1, 3, 8). Otherwise the
// editor's way (modes 6 and 7): trackLoaderLoadTrack(name), editorGridAddPieces(locked for puzzles), then
// raceTrackSetPieces(raceTrack, editorGrid->pieces, TRUE), as TrackEditor::enter and a test drive's start do.
// Preconditions (Rust gate): the table's rows are well formed, at most 127 pieces (126 in the editor's grid, whose slot
// 0 is unused), rotations 0..3, cells 0..19, every id in the catalog.
int tmds_tracks_load(const char* name) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0) {
        return 2;
    }
    g_meshesLazy = true;
    raceTrack = new RaceTrack();
    if (name == 0) {
        if (!raceTrackLoad(raceTrack)) {
            g_faults.set("raceTrackLoad failed");
        }
    } else {
        editorGrid = new EditorGrid();
        std::vector<uintptr_t> list;
        trackLoaderLoadTrack(trackLoader, &raceTrack->trackInfo, name, &list);
        std::vector<TrackPiece*> pieces;
        for (size_t i = 0; i < list.size(); i++) {
            pieces.push_back((TrackPiece*)list[i]);
        }
        editorGridAddPieces(editorGrid, &pieces, raceSetup->mode == 7);
        raceTrackSetPieces(raceTrack, editorGrid->pieces, TRUE);
    }
    g_meshesLazy = false;
    TMDS_ENTRY_END
}

// ---- packed tracks (M8) ----

// The track the entries below read; copied. Preconditions (Rust gate, before each of them): the size is the one its piece count
// needs; its environment is the run's, its time of day 0..2; every id is in the catalog; for tmds_tracks_load_packed also cells 0..19.
int tmds_tracks_packed(const unsigned char* bytes, int len) {
    TMDS_ENTRY_BEGIN
    g_faults = Faults();
    memset(&g_packed, 0, sizeof(g_packed));
    if (len < 0 || (size_t)len > sizeof(g_packed.bytes)) {
        throw std::runtime_error("a packed track larger than the game's buffer");
    }
    memcpy(g_packed.bytes, bytes, (size_t)len);
    g_packed.size = (u16)len;
    TMDS_ENTRY_END
}

// trackLoaderUnpackInfo on its own. Precondition (Rust): at least the header's 52 bytes.
int tmds_tracks_unpack_info(const unsigned char* bytes, TmdsTrackInfo* out) {
    TMDS_ENTRY_BEGIN
    g_faults = Faults();
    TrackInfo info;
    trackLoaderUnpackInfo(trackLoader, &info, bytes);
    infoOut(info, out);
    TMDS_ENTRY_END
}

// trackLoaderUnpack into a new TrackInfo: the header, and the pieces as tmds_tracks_load_rows gives them. After begin, before load.
int tmds_tracks_unpack(TmdsTrackInfo* out, int* out5, int cap, int* count) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0 || g_packed.size == 0) {
        return 2;
    }
    LoosePieces loose;
    TrackInfo info;
    trackLoaderUnpack(trackLoader, &info, g_packed.bytes, g_packed.size, &loose.list);
    infoOut(info, out);
    *count = (int)loose.list.size();
    loose.rows(out5, cap);
    TMDS_ENTRY_END
}

// trackLoaderPack with TrackEditor::saveTrack's buffer. The pieces: those of a script (`name`, whose header then replaces that of
// `info` as far as trackLoaderLoadTrack sets it), then `rows5`: id, rotation, cell each. `grid`: through the editor's grid, as
// saveTrack has them; else in this order from entry 0 on, which takes 127. `out` has 0x250 bytes. Preconditions as for
// tmds_tracks_load.
int tmds_tracks_pack(const char* name, const int* rows5, int rows, int grid, TmdsTrackInfo* info, unsigned char* out, int* len) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0) {
        return 2;
    }
    LoosePieces loose;
    TrackInfo t;
    infoIn(*info, &t);
    if (name != 0) {
        trackLoaderLoadTrack(trackLoader, &t, name, &loose.list);
    }
    for (int i = 0; i < rows; i++) {
        const int* r = rows5 + 5 * i;
        // Whole cells of 32 x 8 x 32 units. Written here, not by a loader: a wrong place would come back as another cell.
        VecFx32 at = {r[2] * 0x20000, r[3] * 0x8000 + 0x59a + pieceYOffsetByEnvironment[raceSetup->environment], r[4] * 0x20000};
        loose.list.push_back((uintptr_t) new TrackPiece((u32)r[0], &at, r[1]));
    }
    if (loose.list.size() > (grid ? 126u : 127u)) {
        throw std::runtime_error("more pieces than slots");
    }
    std::vector<TrackPiece*> pieces = loose.pieces();
    TrackPiece* array[127] = {0};
    std::copy(pieces.begin(), pieces.end(), array);
    if (grid) {
        editorGridAddPieces(editorGrid, &pieces, 0);
    }
    *len = trackLoaderPack(trackLoader, &t, grid ? editorGrid->pieces : array, out, 0x250);
    infoOut(t, info);
    TMDS_ENTRY_END
}

// Loads the packed track: raceTrackLoad (the race setup's difficulty is 6), or, `editor`, TrackEditor::loadTrack's way (mode 6), and
// a test drive's raceTrackSetPieces(.., TRUE).
int tmds_tracks_load_packed(int editor) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0 || g_packed.size == 0) {
        return 2;
    }
    g_meshesLazy = true;
    raceTrack = new RaceTrack();
    if (!editor) {
        if (!raceTrackLoad(raceTrack)) {
            g_faults.set("raceTrackLoad failed");
        }
    } else {
        editorGrid = new EditorGrid();
        std::vector<uintptr_t> list;
        trackLoaderUnpack(trackLoader, &raceTrack->trackInfo, g_packed.bytes, g_packed.size, &list);
        std::vector<TrackPiece*> pieces;
        for (size_t i = 0; i < list.size(); i++) {
            pieces.push_back((TrackPiece*)list[i]);
        }
        editorGridAddPieces(editorGrid, &pieces, 0);
        raceTrackSetPieces(raceTrack, editorGrid->pieces, TRUE);
    }
    g_meshesLazy = false;
    TMDS_ENTRY_END
}

// ---- the editor at work (M21) ----

// TrackEditor::loadTrack's way (mode 6) with the packed track, as a start for tmds_tracks_edit. Preconditions as for
// tmds_tracks_load_packed.
int tmds_tracks_edit_begin(void) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0 || g_packed.size == 0) {
        return 2;
    }
    g_meshesLazy = true;
    raceTrack = new RaceTrack();
    editorGrid = new EditorGrid();
    std::vector<uintptr_t> list;
    trackLoaderUnpack(trackLoader, &raceTrack->trackInfo, g_packed.bytes, g_packed.size, &list);
    std::vector<TrackPiece*> pieces;
    for (size_t i = 0; i < list.size(); i++) {
        pieces.push_back((TrackPiece*)list[i]);
    }
    editorGridAddPieces(editorGrid, &pieces, 0);
    TMDS_ENTRY_END
}

// A puzzle to solve, as TrackEditor::enter opens it (mode 7): editorUiBuild's editorUiLoadLayout, trackLoaderLoadTrack,
// editorGridAddPieces with the blocks locked. For tmds_tracks_edit. Preconditions (Rust gate): both scripts of the race setup's puzzle
// passed; at most 126 pieces, each in the catalog.
int tmds_tracks_solve_begin(void) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || raceTrack != 0 || raceSetup->mode != 7) {
        return 2;
    }
    g_meshesLazy = true;
    raceTrack = new RaceTrack();
    editorGrid = new EditorGrid();
    editorUiLoadLayout(editorUi);
    char name[200];
    snprintf(name, 200, "puz/%s/%d", raceSetupGetDifficultyName(raceSetup), raceSetup->trackNumber);
    std::vector<uintptr_t> list;
    trackLoaderLoadTrack(trackLoader, &raceTrack->trackInfo, name, &list);
    std::vector<TrackPiece*> pieces;
    for (size_t i = 0; i < list.size(); i++) {
        pieces.push_back((TrackPiece*)list[i]);
    }
    g_solving = true;
    editorGridAddPieces(editorGrid, &pieces, 1);
    TMDS_ENTRY_END
}

// The bar: ten slots, two ints each (EditorFolder::pieceIds, stock). A puzzle has one folder.
int tmds_tracks_edit_stock(int* out20) {
    TMDS_ENTRY_BEGIN
    if (editorUi->folders.size() != 1) {
        return 2;
    }
    for (int i = 0; i < 10; i++) {
        out20[2 * i] = editorUi->folders[0]->pieceIds[i];
        out20[2 * i + 1] = editorUi->folders[0]->stock[i];
    }
    TMDS_ENTRY_END
}

// The blocks go to the race's track as EditorTestDrive::startTestDrive gives them to it, for tmds_tracks_restart.
int tmds_tracks_edit_drive(void) {
    TMDS_ENTRY_BEGIN
    if (raceTrack == 0 || editorGrid == 0) {
        return 2;
    }
    raceTrackSetPieces(raceTrack, editorGrid->pieces, TRUE);
    g_meshesLazy = false;
    TMDS_ENTRY_END
}

// The selected block in the hand: turned and set down as TrackEditor::rotatePiece and liftSelectedPiece do it, which also makes its
// pillars anew (trackPiecePlace does not).
static void carry(TrackPiece* piece, int rotation, VecFx32 at) {
    while (piece->rotation != rotation) {
        trackPieceRotate(piece, 0);
    }
    trackPieceSetPosition(piece, &at);
}

// One step in the editor. `op`: 0 a new block (TrackEditor::placeNewPiece), 1 the one in `slot` moved (commitMove), 2 that one taken
// away, 3 undo, 4 redo, 5 all taken away (editorGridClear, TrackEditor::restart). In a puzzle the hand gets hold of no given block:
// TrackEditor::handleInput looks at TrackPiece::fixed before 1 and 2, and tells the bar before 2. `block5`: id, rotation, cell, for 0 and 1. `done`: whether the game did it. After tmds_tracks_edit_begin.
// Preconditions (Rust gate): the id is in the catalog, rotation 0..3, cell 0..19; a moved block keeps its id.
int tmds_tracks_edit(int op, const int* block5, int slot, int* done) {
    TMDS_ENTRY_BEGIN
    *done = 0;
    if (raceTrack == 0 || editorGrid == 0) {
        return 2;
    }
    const int* b = block5;
    VecFx32 at = {b[2] * 0x20000, b[3] * 0x8000 + 0x59a + pieceYOffsetByEnvironment[raceSetup->environment], b[4] * 0x20000};
    TrackEditor editor = TrackEditor();
    editor.isPuzzle = raceSetup->mode == 7;
    TrackPiece* there = slot > 0 && slot < 127 ? editorGrid->pieces[slot] : 0;
    if (there != 0 && there->fixed) {
        there = 0;
    }
    if (op == 0) {
        TrackPiece* piece = new TrackPiece((u32)b[0], &at, b[1]);
        *done = editor.placeNewPiece(piece);
        if (!*done) {
            delete piece;
        }
    } else if (op == 1 && there != 0) {
        // The selected block follows the hand before it is let go.
        editor.selectedPiece = there;
        editor.selectedFromPos = there->position;
        editor.selectedFromRot = there->rotation;
        carry(there, b[1], at);
        *done = editor.commitMove();
        if (!*done) {
            carry(there, editor.selectedFromRot, editor.selectedFromPos);
        }
    } else if (op == 2 && there != 0) {
        editorUiOnPieceRemoved(editorUi, there);
        *done = editorGridRemovePiece(editorGrid, there, 1, 0);
    } else if (op == 3) {
        *done = !editorGrid->undoStack.empty();
        editorGridUndo(editorGrid);
    } else if (op == 4) {
        *done = !editorGrid->redoStack.empty();
        editorGridRedo(editorGrid);
    } else if (op == 5) {
        *done = 1;
        editorGridClear(editorGrid, 0);
    }
    TMDS_ENTRY_END
}

// The editor's 127 slots (five ints each: id, rotation, cell; id 0 for an empty one), its grid[y][x][z], and editorGridIsFull.
int tmds_tracks_edit_state(int* rows635, unsigned char* grid8000, int* full) {
    TMDS_ENTRY_BEGIN
    if (raceTrack == 0 || editorGrid == 0) {
        return 2;
    }
    memset(rows635, 0, 635 * sizeof(int));
    for (int i = 0; i < 127; i++) {
        TrackPiece* p = editorGrid->pieces[i];
        if (p != 0) {
            int* o = rows635 + 5 * i;
            o[0] = (int)p->id;
            o[1] = p->rotation;
            editorGridToCell(editorGrid, &p->position, &o[2], &o[3], &o[4]);
        }
    }
    memcpy(grid8000, editorGrid->grid, sizeof(editorGrid->grid));
    *full = editorGridIsFull(editorGrid);
    TMDS_ENTRY_END
}

// How high the editor lets a block go: trackPieceMaxHeight, in rows. Precondition: the id is in the catalog.
int tmds_tracks_top_row(int id, int* row) {
    TMDS_ENTRY_BEGIN
    if (raceTrack == 0 || editorGrid == 0) {
        return 2;
    }
    VecFx32 at = {0, 0x59a, 0};
    TrackPiece piece((u32)id, &at, 0);
    *row = heights::trackPieceMaxHeight(&piece) / 0x8000;
    TMDS_ENTRY_END
}

// TrackEditor::checkTrack and TrackCheckScreen::enter on the track the editor's way loaded. `result`: the screen's own, 1 for
// nothing missing; `valid`: whether it goes on to the test drive; `laps`: the track's laps afterwards.
int tmds_tracks_check(int* result, int* valid, int* laps) {
    TMDS_ENTRY_BEGIN
    if (raceTrack == 0 || editorGrid == 0) {
        return 2;
    }
    triggerListClear(triggerList);
    raceTrackSetPieces(raceTrack, editorGrid->pieces, 0);
    raceTrackMakeFinishLines(raceTrack);
    raceTrackMakeCheckpoints(raceTrack);
    stateMachine->next = 0;
    editorUi->trackValid = 0;
    TrackCheckScreen screen;
    screen.enter(0x56);
    *result = screen.result;
    *valid = stateMachine->next == 0x56 && editorUi->trackValid;
    *laps = raceTrack->trackInfo.lapCount;
    TMDS_ENTRY_END
}

// The medal for a race time, or for a number of retries, on the packed track: RaceResultScreen::getRaceMedal, getPlatformMedal.
// Ends any run.
int tmds_tracks_custom_medal(int platform, int value, int* medal) {
    TMDS_ENTRY_BEGIN
    startRun();
    raceSetup = new RaceSetup();
    raceSetup->mode = platform ? 8 : 1;
    raceSetup->difficulty = 6;
    playerManager = new PlayerManager();
    raceTrack = new RaceTrack();
    savedTracks->getInfo(0, &raceTrack->trackInfo);
    RaceResultScreen screen;
    screen.raceTime = value;
    screen.retries = (u32)value;
    *medal = platform ? screen.getPlatformMedal() : screen.getRaceMedal();
    endRun();
    TMDS_ENTRY_END
}

// RaceState::restart(TRUE) on a new state.
int tmds_tracks_restart(void) {
    TMDS_ENTRY_BEGIN
    if (raceTrack == 0 || g_state != 0) {
        return 2;
    }
    g_state = new RaceState();
    g_state->restart(TRUE);
    TMDS_ENTRY_END
}

int tmds_tracks_state(TmdsTrackStateOut* o) {
    TMDS_ENTRY_BEGIN
    memset(o, 0, sizeof(*o));
    if (raceTrack == 0) {
        return 2;
    }
    const TrackInfo& info = raceTrack->trackInfo;
    o->pieceCount = (int)raceTrack->pieceCount;
    o->infoLapCount = info.lapCount;
    o->infoEnvironment = info.environment;
    o->infoTimeOfDay = info.timeOfDay;
    o->infoAuthorTime = info.authorTime;
    o->infoGold = info.goldTime;
    o->infoSilver = info.silverTime;
    o->infoBronze = info.bronzeTime;
    o->infoHasAuthorName = info.authorName[0] != 0;
    o->lapCount = raceTrack->lapCount;
    o->multilap = raceTrack->multilap;
    TrackPiece* start = raceTrackGetStart(raceTrack);
    o->startPiece = start != 0 ? raceTrackIndexOf(raceTrack, start) : -1;
    o->starts = (int)raceTrackCountStarts(raceTrack);
    o->finishes = raceTrackCountFinishes(raceTrack);
    o->checkpointCount = raceTrack->checkpointCount;
    o->startModelIsStartPiece = start != 0 && g_startModel == start->model.ptr;
    o->phantomReads = g_faults.phantomReads;
    o->phantomAlias = g_faults.phantomAlias;
    o->cellsOutside = g_faults.cellsOutside;
    o->triggers = (int)triggerList->items.size();
    o->lapsLeft = g_state != 0 ? g_state->lapsLeft : -1;
    TMDS_ENTRY_END
}

// Piece i of the race's track, or its pillar 0..3 (pillar -1: the piece). 2 when there is none.
int tmds_tracks_piece(int i, int pillar, TmdsTrackPieceOut* o) noexcept {
    TrackPiece* p = pieceAt(i, pillar);
    if (p == 0) {
        return 2;
    }
    memset(o, 0, sizeof(*o));
    o->id = p->id;
    o->shapeId = (int)p->shapeId;
    o->dupIndex = p->dupIndex;
    o->checkpointNumber = p->checkpointNumber;
    o->position[0] = p->position.x;
    o->position[1] = p->position.y;
    o->position[2] = p->position.z;
    o->gridPos[0] = p->gridPos.x;
    o->gridPos[1] = p->gridPos.y;
    o->gridPos[2] = p->gridPos.z;
    o->rotation = p->rotation;
    o->raised = p->raised;
    o->hasLowModel = p->hasLowModel;
    o->fixed = p->fixed;
    for (int k = 0; k < 4; k++) {
        o->pillarCount += p->pillars[k] != 0;
    }
    mtxOut(p->model.ptr->matrix, o->matrix);
    if (p->lowModel.ptr != 0) {
        o->hasLow = 1;
        mtxOut(p->lowModel.ptr->matrix, o->lowMatrix);
    }
    return 0;
}

// which: 0 modelPath, 1 lowModelPath, 2 dupCollisionName, 3 the model's name, 4 the low model's name. NULL for none.
const char* tmds_tracks_piece_text(int i, int pillar, int which) noexcept {
    TrackPiece* p = pieceAt(i, pillar);
    if (p == 0) {
        return 0;
    }
    switch (which) {
    case 0:
        return p->modelPath.c_str();
    case 1:
        return p->lowModelPath.c_str();
    case 2:
        return p->dupCollisionName.c_str();
    case 3:
        return p->model.ptr->modelName.c_str();
    default:
        return p->lowModel.ptr != 0 ? p->lowModel.ptr->modelName.c_str() : 0;
    }
}

// The 8000 grid bytes, [y][x][z].
const unsigned char* tmds_tracks_grid(void) noexcept { return raceTrack != 0 ? &raceTrack->grid[0][0][0] : 0; }

// Trigger i in the order they were made: its name; kind 0 finish, 1 checkpoint; the checkpoint's piece, or -1.
const char* tmds_tracks_trigger(int i, int* kind, int* piece, int* matrix12) noexcept {
    if (i < 0 || (size_t)i >= triggerList->items.size()) {
        return 0;
    }
    Trigger* t = triggerList->items[i];
    *kind = t->kind;
    *piece = t->kind == 1 ? static_cast<CheckpointTrigger*>(t)->part.pieceIndex : -1;
    mtxOut(t->matrix, matrix12);
    return t->name.c_str();
}

int tmds_tracks_start(TmdsTrackStartOut* o) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    memset(o, 0, sizeof(*o));
    memcpy(o->respawnPosition, &g_state->respawnPosition, 12);
    memcpy(o->respawnDirection, &g_state->respawnDirection, 12);
    o->respawnCheckpoint = g_state->respawnCheckpoint;
    mtxOut(trackScene->startMatrix, o->startMatrix);
    o->shapes = (int)static_cast<CollisionWorld*>(CollisionWorldBase::s_instance)->shapes.size();
    TMDS_ENTRY_END
}

// Turns the start piece's collision mesh to another matrix, as trackPieceUpdateTransform and trackPieceSetCollision make it:
// the model's matrix, its inverse, transformMeshFromOriginal. Only for casts; the piece, its pillars and the start point stay.
// Preconditions: a rotation (entries within 1.0) and a translation inside the world's range. After restart.
int tmds_tracks_turn_start(const int* matrix12) {
    TMDS_ENTRY_BEGIN
    TrackPiece* start = g_state != 0 ? raceTrackGetStart(raceTrack) : 0;
    if (start == 0 || start->collision == 0) {
        return 2;
    }
    MtxFx43 matrix, inverse;
    memcpy(&matrix, matrix12, sizeof(matrix));
    if (MTX_Inverse43(&matrix, &inverse) != 0) {
        g_faults.set("a matrix without an inverse");
    } else {
        start->model.ptr->matrix = matrix;
        start->inverseMatrix = inverse;
        start->collision->transformMeshFromOriginal((uintptr_t)&start->model.ptr->matrix, (uintptr_t)&start->inverseMatrix);
    }
    TMDS_ENTRY_END
}

// Steps of the game's grid walk since begin, by the axes that moved (WalkRecord::steps).
void tmds_tracks_walk_steps(int* out8) noexcept { memcpy(out8, g_walk.steps, sizeof(g_walk.steps)); }

// The triangle of hits[0], which the game does not keep: it reports the triangle's entry of triangleSurfaces, so the same
// cast runs again with every entry set to its own index. That run is ours, so it is not counted in the walk's steps.
static int hitTriangle(const CollisionSegment& seg, CollisionShape* shape) {
    TrimeshPrimitive* trimesh = static_cast<TrimeshPrimitive*>(shape);
    CollisionMesh* mesh = static_cast<CollisionMesh*>(trimesh->mesh.p.ptr);
    std::vector<s16> surfaces(mesh->triangles.size());
    for (size_t i = 0; i < surfaces.size(); i++) {
        surfaces[i] = (s16)(u16)i;
    }
    // Without materials the game reports -1 and no entry.
    bool bare = shape->materials.empty();
    if (bare) {
        shape->materials.push_back(ShapeMaterial());
    }
    mesh->triangleSurfaces.swap(surfaces);
    const WalkRecord walked = g_walk;
    CollisionHit hit;
    BOOL found = shape->intersectSegment(&seg, &hit);
    g_walk = walked;
    mesh->triangleSurfaces.swap(surfaces);
    if (bare) {
        shape->materials.pop_back();
    }
    return found ? (u16)hit.surface : -1;
}

// The game's castSegment, with the segment trackSceneSetStartPoint casts, from any point: hits[0]. After restart.
int tmds_tracks_drop(const int* from3, TmdsTrackHitOut* o) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    memset(o, 0, sizeof(*o));
    o->what = -1;
    o->triangle = -1;
    // Start, direction, length: straight down, 10 units.
    const int words[7] = {from3[0], from3[1], from3[2], 0, -0xfff, 0, 0xa000};
    CollisionSegment seg;
    static_assert(sizeof(seg) == sizeof(words), "seven words");
    memcpy((void*)&seg, words, sizeof(seg));
    std::vector<CollisionHit> hits;
    CollisionWorldBase::s_instance->castSegment(&seg, &hits, 1, 0);
    o->hits = (int)hits.size();
    if (!hits.empty()) {
        const CollisionHit& h = hits[0];
        o->distance = h.distance;
        memcpy(o->point, &h.point, 12);
        memcpy(o->normal, &h.normal, 12);
        o->surface = h.surface;
        o->what = 0;
        TrackPiece* start = raceTrackGetStart(raceTrack);
        if (start != 0 && h.shape.ptr != 0) {
            if (h.shape.ptr == start->collision) {
                o->what = 1;
            }
            for (int k = 0; k < 4; k++) {
                if (start->pillars[k] != 0 && h.shape.ptr == start->pillars[k]->collision) {
                    o->what = 2 + k;
                }
            }
        }
        if (o->what > 0) {
            o->triangle = hitTriangle(seg, h.shape.ptr);
        }
    }
    TMDS_ENTRY_END
}

// trackSceneUpdate with this camera matrix (lights 1 and 2, the sky's turn and place).
int tmds_tracks_scene_update(const int* camera12) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0) {
        return 2;
    }
    memcpy(&application->layer0->camera->matrix, camera12, sizeof(MtxFx43));
    trackSceneUpdate(trackScene);
    TMDS_ENTRY_END
}

int tmds_tracks_scene(TmdsTrackSceneOut* o) {
    TMDS_ENTRY_BEGIN
    if (trackScene == 0 || trackScene->sky.ptr == 0) {
        return 2;
    }
    memset(o, 0, sizeof(*o));
    TrackScene* s = trackScene;
    colorOut(s->fogColor, o->fogColor);
    colorOut(s->material0Ambient, o->material0[0]);
    colorOut(s->material0Diffuse, o->material0[1]);
    colorOut(s->material0Specular, o->material0[2]);
    colorOut(s->groundColor, o->groundColor);
    colorOut(s->material1Ambient, o->material1[0]);
    colorOut(s->material1Diffuse, o->material1[1]);
    colorOut(s->material1Specular, o->material1[2]);
    o->skySpinSpeed = s->skySpinSpeed;
    o->skyAngle = s->skyAngle;
    o->balloonVariant = (int)s->balloonVariant;
    o->randomCalls = application->random.calls;
    o->skyDrawOrder = s->sky->drawOrder;
    o->skyScale[0] = s->sky->scaleX;
    o->skyScale[1] = s->sky->scaleY;
    o->skyScale[2] = s->sky->scaleZ;
    mtxOut(s->sky->matrix, o->skyMatrix);
    o->groundDrawOrder = s->groundParticles->drawOrder;
    for (int i = 0; i < 4; i++) {
        memcpy(o->lights[i], g_scene.lights[i].dir, 12);
        memcpy(o->lightColors[i], g_scene.lights[i].color, 16);
        o->lightSets[i] = g_scene.lights[i].set;
        o->backdropDrawOrder[i] = s->backdrop[i]->drawOrder;
        mtxOut(s->backdrop[i]->matrix, o->backdropMatrix[i]);
    }
    memcpy(o->lightMask, g_scene.lightMask, sizeof(o->lightMask));
    memcpy(o->slotColors, g_scene.slotColors, sizeof(o->slotColors));
    o->fogOn = g_scene.fogOn;
    o->fogSlope = g_scene.fogSlope;
    o->fogOffset = g_scene.fogOffset;
    memcpy(o->fogCallColor, g_scene.fogColor, 16);
    o->farClip = application->layer0->camera->farClip;
    o->nearClip = application->layer0->camera->nearClip;
    PlaneShape* plane = static_cast<PlaneShape*>(s->groundCollision.ptr);
    memcpy(o->groundNormal, &plane->normal, 12);
    o->groundSurface = plane->surface;
    o->loadedModels = (int)g_scene.loaded.size();
    o->keptModels = (int)g_scene.kept.size();
    TMDS_ENTRY_END
}

// which: 0 the sky's model, 1 the ground's texture model, 2 + i surrounding i, 100 + i loaded model i, 10000 + i kept
// model i. The names as the game's NameId holds them (lower case, '\').
const char* tmds_tracks_scene_text(int which) noexcept {
    if (trackScene == 0) {
        return 0;
    }
    if (which >= 10000) {
        size_t i = (size_t)(which - 10000);
        return i < g_scene.kept.size() ? g_scene.kept[i].c_str() : 0;
    }
    if (which >= 100) {
        size_t i = (size_t)(which - 100);
        return i < g_scene.loaded.size() ? g_scene.loaded[i].c_str() : 0;
    }
    if (which == 0) {
        g_text = nameText(trackScene->sky->modelName);
    } else if (which == 1) {
        g_text = nameText(trackScene->groundParticles->textureName);
    } else if (which >= 2 && which < 6) {
        g_text = nameText(trackScene->backdrop[which - 2]->modelName);
    } else {
        return 0;
    }
    return g_text.c_str();
}

// The game's Progression constructor (platform, race and puzzle tables), then its getters for one challenge: the medals
// required and the targets (mode 8 retries, 7 times; mode 1 has none). Preconditions (Rust gate): the three tables are
// well formed and fill every index.
int tmds_tracks_progression(int mode, int difficulty, int challenge, int environment, int* required3, int* targets3) {
    TMDS_ENTRY_BEGIN
    startRun();
    progression = new Progression();
    u32 g = 0, s = 0, b = 0;
    if (g_faults.first.empty()) {
        getRequiredMedals(progression, &g, &s, &b, mode, difficulty, challenge, environment);
        required3[0] = (int)g;
        required3[1] = (int)s;
        required3[2] = (int)b;
        targets3[0] = targets3[1] = targets3[2] = 0;
        if (mode == 8) {
            getPlatformMedalTargets(progression, &g, &s, &b, mode, difficulty, challenge);
            targets3[0] = (int)g;
            targets3[1] = (int)s;
            targets3[2] = (int)b;
        } else if (mode == 7) {
            s32 t[3] = {0, 0, 0};
            getPuzzleMedalTargets(progression, &t[0], &t[1], &t[2], mode, difficulty, challenge);
            targets3[0] = t[0];
            targets3[1] = t[1];
            targets3[2] = t[2];
        }
    }
    for (int i = 0; i < 15; i++) {
        delete progression->platforms[i];
        delete progression->puzzles[i];
    }
    for (int i = 0; i < 90; i++) {
        delete progression->races[i];
    }
    delete progression;
    progression = 0;
    TMDS_ENTRY_END
}

// CarRecording::loadFile(path): [read, finishTime, lapCount, checkpointCount, dataSize]. Precondition (Rust gate): the
// file is absent, has another version, or holds everything its header counts.
int tmds_tracks_ghost(const char* path, unsigned* out5) {
    TMDS_ENTRY_BEGIN
    g_faults = Faults();
    CarRecording r;
    r.loadFile(path);
    out5[0] = r.fromFile;
    out5[1] = r.finishTime;
    out5[2] = r.lapCount;
    out5[3] = r.checkpointCount;
    out5[4] = r.dataSize;
    TMDS_ENTRY_END
}

// RaceResultScreen::getRaceMedal for a built-in race: the author time through TrackInfo::setAuthorTime, ghosts 0..2 with
// these finish times, and the time driven. *medal: 4 author, 3 gold, 2 silver, 1 bronze, 0 none.
int tmds_tracks_race_medal(int author, const unsigned* ghosts3, int race_time, int* medal) {
    TMDS_ENTRY_BEGIN
    startRun();
    raceSetup = new RaceSetup();
    raceSetup->mode = 1;
    playerManager = new PlayerManager();
    raceTrack = new RaceTrack();
    raceTrack->trackInfo.setAuthorTime(author);
    playerManager->ghostCount = 3;
    for (int i = 0; i < 3; i++) {
        playerManager->ghosts[i].recording = new CarRecording();
        playerManager->ghosts[i].recording->finishTime = ghosts3[i];
    }
    RaceResultScreen screen;
    screen.raceTime = race_time;
    *medal = screen.getRaceMedal();
    endRun();
    TMDS_ENTRY_END
}

// CollisionMesh::createGrid, which runs buildGrid, on a fresh mesh of these vertices and triangles. Precondition (Rust gate): the
// triangles' corners exist; along each axis the mesh is flat or thick enough to get a margin, so that no triangle lies in a cell
// outside; dims are not 0; and there is room in 16 bits for every link.
int tmds_tracks_build_grid(const int* vertices3, int vertexCount, const unsigned short* triangles3, int triangleCount,
                           const unsigned* dims3, unsigned short* cells, int* min3size3, unsigned short* links2, int linkRoom,
                           int* linkCount) {
    TMDS_ENTRY_BEGIN
    CollisionMesh mesh;
    mesh.vertices.resize(vertexCount);
    for (int i = 0; i < vertexCount; i++) {
        mesh.vertices[i].x = vertices3[3 * i];
        mesh.vertices[i].y = vertices3[3 * i + 1];
        mesh.vertices[i].z = vertices3[3 * i + 2];
    }
    mesh.triangles.resize(triangleCount);
    for (int i = 0; i < triangleCount; i++) {
        mesh.triangles[i].v0 = triangles3[3 * i];
        mesh.triangles[i].v1 = triangles3[3 * i + 1];
        mesh.triangles[i].v2 = triangles3[3 * i + 2];
    }
    mesh.createGrid(dims3[0], dims3[1], dims3[2]);
    memcpy(cells, mesh.cells, (size_t)dims3[0] * dims3[1] * dims3[2] * 2);
    const VecFx32* v[2] = {&mesh.grid.origin, &mesh.grid.size};
    for (int i = 0; i < 2; i++) {
        min3size3[3 * i] = v[i]->x;
        min3size3[3 * i + 1] = v[i]->y;
        min3size3[3 * i + 2] = v[i]->z;
    }
    *linkCount = (int)mesh.cellLinks.size();
    for (int i = 0; i < *linkCount && i < linkRoom; i++) {
        links2[2 * i] = mesh.cellLinks[i].triangle;
        links2[2 * i + 1] = mesh.cellLinks[i].next;
    }
    TMDS_ENTRY_END
}

// TrackInfo::setAuthorTime on a fresh TrackInfo: gold, silver, bronze.
void tmds_tracks_author_time(int author, int* out3) noexcept {
    TrackInfo info;
    info.setAuthorTime(author);
    out3[0] = info.goldTime;
    out3[1] = info.silverTime;
    out3[2] = info.bronzeTime;
}

// HudTimer::updateDigits: the eight cells, with the game's first digit cell 15 and separator cell 25.
void tmds_tracks_hud_digits(int seconds, int* out8) noexcept {
    DigitSprite sprites[8];
    HudTimer t;
    for (int i = 0; i < 8; i++) {
        t.digits[i] = &sprites[i];
    }
    t.time.seconds = seconds;
    t.digitCell = 15;
    t.separatorCell = 25;
    t.palette = 0;
    t.dashes = 0;
    t.updateDigits();
    for (int i = 0; i < 8; i++) {
        out8[i] = sprites[i].cell;
    }
}

}  // extern "C"
