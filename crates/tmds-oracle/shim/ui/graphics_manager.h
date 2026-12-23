/* Stand-in for the game's src/graphics/graphics_manager.h for the M7 glue, written for tmds-oracle (not game code). Included
 * inside namespace tmds_m7_pictures. The resources of a 2D map are the game's own classes over a reduced base; the manager
 * hands out what cpp/ui_pictures.cpp set up. */
#ifndef TMDS_SHIM_UI_GRAPHICS_MANAGER_H
#define TMDS_SHIM_UI_GRAPHICS_MANAGER_H

#include "ref_counted.h"

/* The counted resources' bases, reduced to what the game's maps and sprites use. */
template <class Tag>
struct Resource : virtual RefCounted {
    u8 loaded;
    Resource() : loaded(0) {}
};
template <class Tag>
struct FileResource : Resource<Tag> {
    u8 loading;
    FileResource() : loading(1) {}
};

/* A table makes a new object for every request (`create`, the game's own for the maps) and keeps none. */
template <class T>
struct ResourceHandle {
    RefPtr<Resource<typename T::Tag> > p;
};
template <class T>
struct ResourceTable {
    struct Single {
        static ResourceTable* getInstance() {
            static ResourceTable table;
            return &table;
        }
    };
    ResourceHandle<T> get(const NameId<typename T::Tag>& name, BOOL flag) {
        ResourceHandle<T> handle;
        handle.p = T::create(name, flag);
        return handle;
    }
};
#define TMDS_TABLE(table, names)                                                 \
    struct table {                                                               \
        typedef names Tag;                                                       \
        static RefPtr<Resource<names> > create(const NameId<names>& name, BOOL); \
    }
TMDS_TABLE(MapScreenTable, MapNames);
TMDS_TABLE(MapCharTable, MapNames);
TMDS_TABLE(MapPaletteTable, MapNames);
TMDS_TABLE(SpriteCellTable, SpriteNames);
TMDS_TABLE(SpriteCharTable, SpriteNames);
TMDS_TABLE(SpritePaletteTable, SpriteNames);
TMDS_TABLE(SpriteAnimTable, SpriteNames);

#include "map_palette.h"
#include "map_screen.h"
#include "map_characters.h"

struct CharArea;
struct PaletteSlots;
struct ObjVramAllocator;

struct GraphicsManager {
    CharArea* charAreas[8]; /* by BG, the sub screen's from 4 */
    PaletteSlots* bgPalette;
    PaletteSlots* objPalette;
    ObjVramAllocator* objVram;
    u8 extended;
    u8 waitForVBlank;
    uintptr_t queued; /* the map context of the last queueTileMapCopy */
    CharArea* getCharArea(int screen, int bg) { return charAreas[4 * screen + bg]; }
    u8 isExtendedBg(int) { return extended; }
    PaletteSlots* getBgPalette(int) { return bgPalette; }
    PaletteSlots* getObjPalette(int) { return objPalette; }
    ObjVramAllocator* getObjVram(int) { return objVram; }
    void queueTileMapCopy(uintptr_t context) { queued = context; }
};

extern GraphicsManager* graphicsManagerObject;

#endif
