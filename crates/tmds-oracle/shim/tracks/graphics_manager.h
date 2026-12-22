/* Stand-in for the game's src/graphics/graphics_manager.h for the M4 glue, written for tmds-oracle (not game code).
 * Included inside namespace tmds_m4. FxColor and GraphicsManager::modelExists are the game's (cut at build time);
 * the rest records what the game code asks for (cpp/tracks_harness.cpp). */
#ifndef TMDS_SHIM_TRACKS_GRAPHICS_MANAGER_H
#define TMDS_SHIM_TRACKS_GRAPHICS_MANAGER_H

#include "ref_counted.h"
#include "object_pool.h"
#include "m4_fx_color.inc"

struct Visual3d;
struct CollisionMesh;

/* The counted resources' bases, reduced to what CollisionMesh and ScriptFile use. */
template <class Tag>
struct FileResource : virtual RefCounted {
    u8 loading;
    u8 loaded;
    FileResource() : loading(1), loaded(0) {}
};

template <class T>
struct Singleton {
    static T* getInstance() {
        static T instance;
        return &instance;
    }
};

/* A resource table: only the collision meshes' is ever asked for an object (`get`, in cpp/tracks_harness.cpp). Nothing
 * is loaded as far as modelExists can tell, so it always looks at the files. */
template <class T>
struct ResourceTable {
    typedef Singleton<ResourceTable<T> > Single;
    typedef NameId<typename T::Tag> Id;
    struct Handle {
        RefPtr<CollisionMesh> p;
    };
    Handle get(const Id& name, BOOL flag);
    static BOOL isEntryLoaded(const Id&) { return FALSE; }
    static void release(const Id&) {}
};

/* The game's headers declare their tables with this: here only which names a table's keys are. */
#define UNK_0204C114_TABLE(table, names) \
    struct table {                       \
        using Tag = names;               \
    };

UNK_0204C114_TABLE(ModelTable, GraphicsNames)

struct GraphicsManagerBase {
    virtual BOOL modelExists(const NameId<GraphicsNames>& name) = 0;
    void loadModel(const NameId<GraphicsNames>& name, BOOL flag);
    void keepModel(const NameId<GraphicsNames>& name, BOOL flag);
    void makeVisual3dContext(Visual3d*) {}
    void setLight(int i, const VecFx32* dir, const FxColor* color);
    void setMaterialColors(int slot, int lightMask, const FxColor& ambient, const FxColor& diffuse, const FxColor& specular);
    void setFog(int on, const FxColor& color, int slope, int offset);
};

struct GraphicsManager : GraphicsManagerBase {
    virtual BOOL modelExists(const NameId<GraphicsNames>& name);
};

extern "C" GraphicsManagerBase* graphicsManager;

#endif