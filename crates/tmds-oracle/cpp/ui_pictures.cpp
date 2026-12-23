// Host glue for tmds-oracle (written for this project; not game code): screens and cells (M7). See docs/oracle.md, "M7".
//
// Included whole from the user's checkout, in namespace tmds_m7_pictures: CharArea, PaletteSlots, the headers of MapScreen,
// MapCharacters and MapPalette. Cut at build time (build.rs, m7_extracts): those three's functions, Visual2dTileMapContext,
// Visual2dSpriteContextFast up to drawCell, bitmapBgDrawSprite, and the SDK's structs for a BG control register and the OAM.
//
// Stand-ins of ours: NitroSystem's unpacking of a file (its library is not in the checkout as source), the BG registers, video
// and palette memory (plain arrays), the files, the graphics manager and the resource tables (shim/ui/graphics_manager.h), the maps and
// sprites the contexts draw. What the DS's display then does with that memory is ours too: it is written out in
// `showBackground`.
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <map>
#include <new>
#include <stdexcept>
#include <string>
#include <vector>

#include "name_table.h"

#include "cars_sdk.h"
#include "ui_entry.h"

namespace tmds_m7_pictures {

using namespace tmds_m5_sdk;
using tmds_ui::Refused;

#include "ref_counted.h"
#include "file_stream.h"
#include "core/vec2.h"
#include "graphics_manager.h"
#include "resources/char_area.cpp"
#include "resources/palette_slots.cpp"

// ---- files ----

typedef std::vector<u8> Bytes;

static u16 u16At(const Bytes& b, size_t at) {
    if (at + 2 > b.size()) {
        throw Refused("a field past the end of the file");
    }
    return (u16)(b[at] | b[at + 1] << 8);
}
static u32 u32At(const Bytes& b, size_t at) { return u16At(b, at) | (u32)u16At(b, at + 2) << 16; }

// The data of the block of this kind (its first eight bytes, kind and size, left out). Refuses a file whose blocks do not fill it:
// the game walks them without looking.
static size_t blockOf(const Bytes& b, const char* kind, size_t* size) {
    if (u32At(b, 8) != b.size()) {
        throw Refused("the file's size is not what it says");
    }
    size_t at = u16At(b, 12);
    size_t found = 0;
    for (int i = 0, n = u16At(b, 14); i < n; i++) {
        u32 len = u32At(b, at + 4);
        if (len < 8 || len > b.size() - at) {
            throw Refused("a block past the end of the file");
        }
        if (found == 0 && memcmp(&b[at], kind, 4) == 0) {
            found = at + 8;
            *size = len - 8;
        }
        at += len;
    }
    if (found == 0 || at != b.size()) {
        throw Refused(std::string("no block ") + kind + ", or bytes after the last one");
    }
    return found;
}

// By lower-cased path.
static std::map<std::string, Bytes> g_files;
static std::string lower(const char* p) {
    std::string s(p);
    for (size_t i = 0; i < s.size(); i++) {
        s[i] = s[i] >= 'A' && s[i] <= 'Z' ? (char)(s[i] + 0x20) : s[i] == '\\' ? '/' : s[i];
    }
    return s;
}

// The last read of the game: where to, and how many bytes.
static const void* g_readTo;
static size_t g_readSize;

struct MemoryFile : FileStream {
    const Bytes* bytes;
    s32 pos;
    explicit MemoryFile(const Bytes* b) : bytes(b), pos(0) {}
    virtual BOOL isOpen() { return bytes != 0; }
    virtual s32 read(void* buf, s32 size) {
        s32 left = bytes != 0 ? (s32)bytes->size() - pos : 0;
        s32 n = size < left ? size : left;
        if (n > 0) {
            memcpy(buf, &(*bytes)[(size_t)pos], (size_t)n);
            pos += n;
        }
        g_readTo = buf;
        g_readSize = n > 0 ? (size_t)n : 0;
        return n;
    }
    virtual s32 write(const void*, u32) { return -1; }
    virtual void close() { pos = 0; }
    virtual s32 getSize() { return bytes != 0 ? (s32)bytes->size() : 0; }
};
struct FileSystem {
    BOOL exists(const char* path) { return g_files.count(lower(path)) != 0; }
    FileStream* open(const char* path, int) {
        std::map<std::string, Bytes>::const_iterator it = g_files.find(lower(path));
        return new MemoryFile(it == g_files.end() ? 0 : &it->second);
    }
};
static FileSystem g_fileSystem;
static FileSystem* fileSystem = &g_fileSystem;

struct TextTable {
    std::string language;
};
static TextTable g_textTable;
static TextTable* textTable = &g_textTable;
static const char* textTableGetLanguageCode(TextTable* t) { return t->language.c_str(); }

// ---- NitroSystem: a file's data, unpacked ----
// The library turns the offsets inside the file into pointers in place; here they go into structs of the host's.

static CharacterDataView g_characterData;
static PaletteDataView g_paletteData;

// The file the game has just read, by the bytes it got and not by the size in its header. It passed checkScreen before.
static Bytes fileBytes(const void* file) {
    if (file != g_readTo) {
        throw std::runtime_error("unpacking something else than the file just read");
    }
    return Bytes((const u8*)file, (const u8*)file + g_readSize);
}

static void characterDataOf(const Bytes& b, CharacterDataView* out, size_t* raw, u32* rawSize) {
    size_t size = 0;
    size_t at = blockOf(b, "RAHC", &size);
    out->H = u16At(b, at);
    out->W = u16At(b, at + 2);
    out->pixelFmt = u32At(b, at + 4);
    *rawSize = u32At(b, at + 16);
    u32 offset = u32At(b, at + 20);
    if (offset > size || *rawSize > size - offset || (out->pixelFmt != 3 && out->pixelFmt != 4)) {
        throw Refused("character data past the end of its block");
    }
    *raw = at + offset;
}
// Where the 256 colours are.
static size_t coloursOf(const Bytes& b) {
    size_t size = 0;
    size_t at = blockOf(b, "TTLP", &size);
    u32 offset = u32At(b, at + 12);
    if (offset > size || size - offset < 0x200) {
        throw Refused("fewer than 256 colours");
    }
    return at + offset;
}
extern "C" BOOL NNS_G2dGetUnpackedBGCharacterData(void* file, CharacterDataView** data) {
    size_t raw = 0;
    u32 size = 0;
    characterDataOf(fileBytes(file), &g_characterData, &raw, &size);
    g_characterData.pRawData = (u8*)file + raw;
    *data = &g_characterData;
    return TRUE;
}
extern "C" BOOL NNS_G2dGetUnpackedCharacterPosInfo(void*, void** info) {
    *info = 0;  // nothing reads it
    return FALSE;
}
extern "C" BOOL NNS_G2dGetUnpackedPaletteData(void* file, PaletteDataView** data) {
    g_paletteData.pRawData = (u16*)((u8*)file + coloursOf(fileBytes(file)));
    *data = &g_paletteData;
    return TRUE;
}
extern "C" BOOL NNS_G2dGetUnpackedPaletteCompressInfo(void*, void** info) {
    *info = 0;
    return FALSE;
}

#include "m7_map_screen.inc"
#include "m7_map_characters.inc"
#include "m7_map_palette.inc"

// ---- the map's context ----

struct Visual2dMap {
    u32 visualType;
    u8 visible;
    FxVec2 position;
    s32 wrapX, wrapY;
    s32 scrollX, scrollY;
    u32 bgLayer;
    u8 unk_6C;
    u8 unk_6D_0, fullScreen, wasVisible, flipped;
    u8 hasScreen, hasChars, hasPalette;
    NameId<MapNames> screenName, charsName, paletteName;
};

#include "graphics/visual_context.h"

// The pools of the contexts, which here live on the stack.
struct ObjectPool {};
static ObjectPool mapContextPool, spriteContextPool;
static void poolFree(ObjectPool*, void*, u32, u32) { tmds_ui::notReached("a pool"); }

#include "m7_map_rect.inc"

GraphicsManager* graphicsManagerObject;

// The main screen's BG registers and video memory, in place of the hardware.
#include "m7_bg_control.inc"
static u16 g_bgControl[8];
static u32 g_bgOffset[8];
static u8 g_bgVram[0x80000];
static u16 g_bgPaletteMemory[0x100];
static u16 g_bgExtPalette[4 * 0x1000];
static u32 g_visiblePlanes;
#define reg_G2_BG0CNT g_bgControl[0]
#define reg_G2S_DB_BG0CNT g_bgControl[4]
#define reg_G2_BG0OFS g_bgOffset[0]
#define reg_G2S_DB_BG0OFS g_bgOffset[4]
#define HW_BG_VRAM ((uintptr_t)g_bgVram)
#define HW_DB_BG_VRAM ((uintptr_t)(tmds_ui::notReached("the sub screen"), g_bgVram))

static int GX_GetVCount() { return 200; }
static void OS_WaitVBlankIntr() {}
static void GX_BeginLoadBGExtPltt() {}
static void GX_EndLoadBGExtPltt() {}
static void GX_LoadBGExtPltt(const void* src, u32 offset, u32 size) {
    if (offset + size > sizeof(g_bgExtPalette)) {
        throw std::runtime_error("past the extended palettes");
    }
    memcpy((u8*)g_bgExtPalette + offset, src, size);
}
static void GXS_BeginLoadBGExtPltt() { tmds_ui::notReached("the sub screen"); }
static void GXS_EndLoadBGExtPltt() {}
static void GXS_LoadBGExtPltt(const void*, u32, u32) {}
static u32 GX_GetVisiblePlane() { return g_visiblePlanes; }
static void GX_SetVisiblePlane(u32 planes) { g_visiblePlanes = planes; }
static u32 GXS_GetVisiblePlane() { return 0; }
static void GXS_SetVisiblePlane(u32) { tmds_ui::notReached("the sub screen"); }

#include "m7_tile_map.inc"

// Which of the game's BG set-ups a map gets, as GraphicsManager::setDisplayMode makes them (src/graphics/graphics_manager.cpp):
// one of 16-colour tiles, whose first slot stays empty, or one of 256-colour tiles with an extended palette.
struct Setup {
    int bg;
    u32 charBase, areaSize, slotSize;
    int firstFree;
};
static const Setup sixteen = {1, 0, 0x8000, 32, 1};
static const Setup extended = {3, 4, 0xc000, 64, 0};
enum { SCREEN_BASE = 16 };

struct TmdsUiScreen {
    int eightBit;
    int width, height, byteSize, wordEntries;  // MapScreenData, in pixels and bytes
    int entryCount;
    unsigned short entries[0x400];
    int offsetX, offsetY;            // the BG offset register
    int places[24 * 32][3];          // of the tile map: the tile's number in the file, its flip bits, its palette slot
    int paletteSlots[16];            // the slot of each colour row, -1 for none
    unsigned short pixels[192 * 256];  // colour | 0x8000, 0 where nothing is drawn
};

// The DS's text BG of 512 x 256 pixels: a map entry (tile, flips, palette) per 8 x 8 field, the second half of the columns in
// the second block; two pixels a byte, the low nibble first, or one; colour 0 is transparent.
static void showBackground(const Setup& s, TmdsUiScreen* out) {
    const u16* map = (const u16*)(g_bgVram + SCREEN_BASE * 0x800);
    const u8* tiles = g_bgVram + s.charBase * 0x4000;
    u32 offset = g_bgOffset[s.bg];
    out->offsetX = (int)(offset & 0x1ff);
    out->offsetY = (int)(offset >> 16 & 0x1ff);
    for (int y = 0; y < 192; y++) {
        for (int x = 0; x < 256; x++) {
            int bx = (x + out->offsetX) & 511, by = (y + out->offsetY) & 255;
            u16 e = map[(by >> 3) * 32 + (bx >> 3 & 31) + (bx >= 256 ? 0x400 : 0)];
            int tx = bx & 7, ty = by & 7;
            tx = e & 0x400 ? 7 - tx : tx;
            ty = e & 0x800 ? 7 - ty : ty;
            const u8* tile = tiles + (e & 0x3ff) * s.slotSize;
            u32 c;
            u16 colour;
            if (s.slotSize == 64) {
                c = tile[ty * 8 + tx];
                colour = g_bgExtPalette[(s.bg << 12) + (e >> 12 << 8) + c];
            } else {
                c = tile[ty * 4 + tx / 2] >> (tx & 1 ? 4 : 0) & 0xf;
                colour = g_bgPaletteMemory[(e >> 12 << 4) + c];
            }
            out->pixels[y * 256 + x] = c != 0 ? (u16)(colour | 0x8000) : 0;
        }
    }
}

// The file the game's `load`s take: the language's, else the common one.
static const Bytes& chosen(const char* language, const char* name, const char* extension) {
    const char* const folders[2] = {language, "common"};
    for (int i = 0; i < 2; i++) {
        std::string path = std::string("graphics/2dmaps/") + folders[i] + "/" + name + "." + extension;
        std::map<std::string, Bytes>::const_iterator it = g_files.find(lower(path.c_str()));
        if (it != g_files.end()) {
            return it->second;
        }
    }
    throw Refused(std::string("no such screen: .") + extension);
}

// Everything the game trusts in the three files, before it sees them. Whether the tiles have 256 colours.
static bool checkScreen(const char* language, const char* name, int x, int y) {
    const Bytes& screen = chosen(language, name, "nsc");
    const Bytes& chars = chosen(language, name, "ncgr");
    size_t size = 0;
    size_t at = blockOf(screen, "SCRN", &size);
    u32 w = u32At(screen, at), h = u32At(screen, at + 4);
    u64 fields = (u64)w * h;
    if (fields == 0 || fields > 0x400 || size < 16 + 2 * fields) {
        throw Refused("a screen of no or more than 1024 tiles, or cut short");
    }
    if (w < 32 || h < 24) {
        throw Refused("a screen smaller than the display");
    }
    CharacterDataView view;
    size_t raw = 0;
    u32 rawSize = 0;
    characterDataOf(chars, &view, &raw, &rawSize);
    // By the file: the game rounds an odd number of tiles up (charCount).
    u32 tiles = (u32)view.W * view.H;
    if ((u64)tiles * (view.pixelFmt == 4 ? 64 : 32) > rawSize) {
        throw Refused("fewer tiles than the file says");
    }
    coloursOf(chosen(language, name, "nclr"));
    // A scrolled map reads fields past the map's edge for the row it does not show; their tiles exist when there are 1024.
    bool whole = w == 32 && h == 24 && x == 0 && y == 0;
    if (!whole && tiles < 0x400) {
        throw Refused("a scrolled screen without 1024 tiles");
    }
    for (size_t i = 0; i < fields; i++) {
        if ((u16At(screen, at + 16 + 2 * i) & 0x3ffu) >= tiles) {
            throw Refused("a tile that does not exist");
        }
    }
    return view.pixelFmt == 4;
}

// A screen shown: the map's context made by the game's constructor, which loads the three resources, then one frame as the
// graphics manager draws it (updateTileMap, flushTileMap), then the context's destructor.
static void showScreen(const char* name, bool eightBit, int x, int y, TmdsUiScreen* out) {
    memset(out, 0, sizeof(*out));
    out->eightBit = eightBit;
    const Setup& s = eightBit ? extended : sixteen;
    memset(g_bgVram, 0, sizeof(g_bgVram));
    memset(g_bgPaletteMemory, 0, sizeof(g_bgPaletteMemory));
    memset(g_bgExtPalette, 0, sizeof(g_bgExtPalette));
    memset(g_bgOffset, 0, sizeof(g_bgOffset));
    memset(g_bgControl, 0, sizeof(g_bgControl));
    g_visiblePlanes = 0;
    ((GXBg01Control*)g_bgControl)[s.bg].charBase = (u16)s.charBase;
    ((GXBg01Control*)g_bgControl)[s.bg].screenBase = SCREEN_BASE;
    CharArea area;
    charAreaInit(&area, 0, g_bgVram + s.charBase * 0x4000, s.areaSize, s.slotSize, s.firstFree);
    PaletteSlots slots;
    paletteSlotsInit(&slots, g_bgPaletteMemory);
    GraphicsManager manager;
    memset(&manager, 0, sizeof(manager));
    manager.charAreas[s.bg] = &area;
    manager.bgPalette = &slots;
    manager.extended = eightBit;
    graphicsManagerObject = &manager;

    Visual2dMap map = Visual2dMap();
    map.visualType = 3;
    map.visible = 1;
    map.position = FxVec2(x, y);
    map.wrapX = map.wrapY = 2;  // Visual2dMap's constructor
    map.unk_6C = 0xff;          // the same
    map.bgLayer = (u32)s.bg;
    map.hasScreen = map.hasChars = map.hasPalette = 1;
    map.screenName = map.charsName = map.paletteName = NameId<MapNames>(name);
    Visual2dTileMapContext context(0, &map);
    if (context.screen == 0 || context.chars == 0 || context.palette == 0 || context.placed == 0) {
        throw std::runtime_error("a file did not load");
    }
    updateTileMap(&context);
    if (manager.queued != (uintptr_t)&context) {
        throw std::runtime_error("the map was not queued for drawing");
    }
    flushTileMap(&context);
    if (g_visiblePlanes != 1u << s.bg) {
        throw std::runtime_error("the BG was not switched on");
    }
    const MapScreenData& d = context.screen->screenData;
    out->width = d.width;
    out->height = d.height;
    out->byteSize = (int)d.byteSize;
    out->wordEntries = (int)d.wordEntries;
    out->entryCount = (d.width >> 3) * (d.height >> 3);
    if (d.wordEntries != 0 || out->entryCount > 0x400) {
        throw std::runtime_error("the game read the screen as one of more than 1024 tiles");
    }
    memcpy(out->entries, d.entries, (size_t)out->entryCount * 2);
    showBackground(s, out);
    for (int i = 0; i < 24 * 32; i++) {
        u16 e = context.vramScreen[i];
        out->places[i][0] = context.chars->slotChars[0][e & 0x3ff];
        out->places[i][1] = e & 0xc00;
        out->places[i][2] = e >> 12;
    }
    for (int i = 0; i < 16; i++) {
        out->paletteSlots[i] = context.palette->paletteSlots[0][i];
    }
}

// ---- cells ----

#include "m7_oam.inc"
static fx16 FX_SinIdx(int) { return 0; }
static fx16 FX_CosIdx(int) { return 0; }
static void MTX_ScaleApply22(const MtxFx22*, MtxFx22*, fx32, fx32) { tmds_ui::notReached("a rotated or scaled sprite"); }
static void G2_SetOBJAffine(GXOamAffine*, const MtxFx22*) { tmds_ui::notReached("a rotated or scaled sprite"); }

#include "m7_cell_types.inc"

// The loaded files of a sprite, the parts drawCell reads.
struct SpriteCellBank : Resource<SpriteNames> {
    u32 transferTiles;
    NNSG2dCellDataBank* cellBank;
};
struct SpriteCharacters : Resource<SpriteNames> {
    NNSG2dCharacterData* characterData;
};
struct SpritePalette : Resource<SpriteNames> {
    NNSG2dPaletteData* paletteData;
};
static const NNSG2dCellData* NNS_G2dGetCellDataByIdx(const NNSG2dCellDataBank* bank, u16 i) {
    return i < bank->numCells ? &bank->pCellDataArrayHead[i].cellData : 0;
}

struct Visual2dSprite {
    fx32 scaleX, scaleY;
    s32 x, y;
    u16 rotation;
    s32 width, height;
    u16 sequence, cell, cellCount;
    u8 depth, flip, screen, paletteOffset;
    u8 unk_4E_4, unk_4E_5, animated;
    u8 hasCells, hasChars, hasPalette;
    NameId<SpriteNames> cellsName, charsName, paletteName;
};

// The OBJ memory is one block at the place Rust chose.
static u16 g_objSlot;
static u16 objVramAlloc(ObjVramAllocator*, u32) { return g_objSlot; }
static void objVramFree(ObjVramAllocator*, u16) {}

struct NNSG2dCellAnimation;
#include "m7_sprite_context.inc"
void Visual2dSpriteContextFast::loadAnimation() { tmds_ui::notReached("an animated sprite"); }
void Visual2dSpriteContextFast::reportMissing(const char* what) {
    throw std::runtime_error(std::string("a sprite without its ") + what);
}

static GXOamAttr oamBufferSub[128];
static GXOamAttr oamBufferMain[128];
#include "m7_cells.inc"

// A file of cells and its tiles, unpacked.
struct Sprites {
    Bytes cellFile, charFile;
    std::vector<NNSG2dCellDataWithBR> cells;
    std::vector<u16> attributes;
    std::vector<NNSG2dCellVramTransferData> transfers;
    NNSG2dVramTransferData transfer;
    NNSG2dCellDataBank bank;
    NNSG2dCharacterData characters;
    u32 rawSize;
};
static Sprites* g_sprites;
static u16 g_objPaletteMemory[0x100];

static Sprites* unpackSprites(const Bytes& cellFile, const Bytes& charFile) {
    Sprites* s = new Sprites();
    try {
        s->cellFile = cellFile;
        s->charFile = charFile;
        const Bytes& b = s->cellFile;
        size_t size = 0;
        size_t at = blockOf(b, "KBEC", &size);
        u16 n = u16At(b, at);
        if ((u16At(b, at + 2) & 1) == 0 || u32At(b, at + 12) == 0) {
            throw Refused("cells without boxes or without a transfer table");
        }
        size_t head = at + u32At(b, at + 4), objects = head + 16 * (size_t)n;
        size_t table = at + u32At(b, at + 12);
        size_t entries = table + u32At(b, table + 4);
        s->attributes.reserve(b.size() / 2);
        std::vector<size_t> first;
        for (u16 i = 0; i < n; i++) {
            size_t c = head + 16 * (size_t)i;
            NNSG2dCellDataWithBR cell;
            memset((void*)&cell, 0, sizeof(cell));
            cell.cellData.numOAMAttrs = u16At(b, c);
            cell.cellData.cellAttr = u16At(b, c + 2);
            cell.boundingRect.maxX = (s16)u16At(b, c + 8);
            cell.boundingRect.maxY = (s16)u16At(b, c + 10);
            cell.boundingRect.minX = (s16)u16At(b, c + 12);
            cell.boundingRect.minY = (s16)u16At(b, c + 14);
            if (cell.cellData.numOAMAttrs > 126) {
                throw Refused("more objects than the OAM takes");
            }
            first.push_back(s->attributes.size());
            for (int k = 0; k < 3 * cell.cellData.numOAMAttrs; k++) {
                s->attributes.push_back(u16At(b, objects + u32At(b, c + 4) + 2 * (size_t)k));
            }
            s->cells.push_back(cell);
            NNSG2dCellVramTransferData t = {u32At(b, entries + 8 * (size_t)i), u32At(b, entries + 8 * (size_t)i + 4)};
            s->transfers.push_back(t);
        }
        s->attributes.push_back(0);  // so that an empty last cell has an address
        for (u16 i = 0; i < n; i++) {
            s->cells[i].cellData.pOamAttrArray = &s->attributes[first[i]];
        }
        s->transfer.szByteMax = u32At(b, table);
        s->transfer.pCellTransferDataArray = s->transfers.empty() ? 0 : &s->transfers[0];
        s->bank.numCells = n;
        s->bank.cellBankAttr = u16At(b, at + 2);
        s->bank.pCellDataArrayHead = s->cells.empty() ? 0 : &s->cells[0];
        s->bank.mappingMode = u32At(b, at + 8);
        s->bank.pVramTransferData = &s->transfer;
        CharacterDataView view;
        size_t raw = 0;
        characterDataOf(s->charFile, &view, &raw, &s->rawSize);
        memset((void*)&s->characters, 0, sizeof(s->characters));
        s->characters.pRawData = s->charFile.data() + raw;
    } catch (...) {
        delete s;
        throw;
    }
    return s;
}

static const NNSG2dCellDataWithBR& cellOf(int cell) {
    if (cell < 0 || cell >= g_sprites->bank.numCells) {
        throw Refused("no such cell");
    }
    return g_sprites->cells[(size_t)cell];
}

// The sprite's resources are the unpacked files, and 256 colours that nothing looks at.
template <class T>
static RefPtr<Resource<SpriteNames> > loadedResource(T* resource) {
    resource->loaded = 1;
    return RefPtr<Resource<SpriteNames> >(resource);
}
RefPtr<Resource<SpriteNames> > SpriteCellTable::create(const NameId<SpriteNames>&, BOOL) {
    SpriteCellBank* r = new SpriteCellBank();
    r->transferTiles = g_sprites->transfer.szByteMax >> 5;
    r->cellBank = &g_sprites->bank;
    return loadedResource(r);
}
RefPtr<Resource<SpriteNames> > SpriteCharTable::create(const NameId<SpriteNames>&, BOOL) {
    SpriteCharacters* r = new SpriteCharacters();
    r->characterData = &g_sprites->characters;
    return loadedResource(r);
}
RefPtr<Resource<SpriteNames> > SpritePaletteTable::create(const NameId<SpriteNames>&, BOOL) {
    static u8 colours[512];
    static NNSG2dPaletteData data;
    data.pRawData = colours;
    SpritePalette* r = new SpritePalette();
    r->paletteData = &data;
    return loadedResource(r);
}

static Visual2dSprite spriteOf(int cell) {
    Visual2dSprite sprite = Visual2dSprite();
    sprite.scaleX = sprite.scaleY = FX32_ONE;
    sprite.sequence = 0xffff;
    sprite.cell = (u16)cell;
    sprite.hasCells = sprite.hasChars = sprite.hasPalette = 1;
    return sprite;
}

struct TmdsUiObjects {
    int culled;      // isOffScreen: nothing was drawn
    int count;       // objects written to the OAM
    int entries;     // OAM entries taken
    int vramOffset;  // where the cell's tiles go
    int source, size;  // the copy of its tiles: from where in the character data, how many bytes
    unsigned short attributes[128][3];
};

// ---- a cell drawn into a bitmap (Visual2dTileMapContextExtended) ----

struct Visual2dTileMapContextExtended {
    u8* bitmap;
    u16* palette;
    u8 bitmapDirty, paletteDirty, show;
};
// The sprite context as bitmapBgDrawSprite sees it. `one`: a cell of one of the objects, to draw them one by one.
struct SpritePaletteView {
    NNSG2dPaletteData* nnsPaletteData;
};
struct SpriteContextFast {
    Visual2dSpriteContextFast* real;
    NNSG2dCellData* one;
    SpritePaletteView* palette;
    NNSG2dCellData* getCell() { return one != 0 ? one : &real->getCell()->cellData; }
    void getCellChars(u8** chr, u32* size) { real->getCellChars(chr, size); }
};
#include "m7_bitmap.inc"

static u8 g_bitmap[0xc000];

static void endPictures() {
    g_files.clear();
    delete g_sprites;
    g_sprites = 0;
}

}  // namespace tmds_m7_pictures

using namespace tmds_m7_pictures;

extern "C" {

void tmds_ui_pictures_end(void) noexcept { endPictures(); }

// A file the game's `load`s may open. Copied.
int tmds_ui_pictures_file(const char* path, const unsigned char* data, int len) {
    TMDS_ENTRY_BEGIN
    g_files[lower(path)] = Bytes(data, data + len);
    TMDS_ENTRY_END
}

// Shows graphics/2dmaps/<language or common>/<name>, with the map's position (x, y) in fx32 at the display's top left corner.
int tmds_ui_pictures_screen(const char* language, const char* name, int x, int y, TmdsUiScreen* out) {
    TMDS_ENTRY_BEGIN
    if (strlen(language) > 16 || strlen(name) > 200) {
        throw Refused("the path does not fit the game's buffer");
    }
    bool eightBit = checkScreen(language, name, x, y);
    textTable->language = language;
    showScreen(name, eightBit, x, y, out);
    TMDS_ENTRY_END
}

// A file of cells with its tiles. Copied.
int tmds_ui_pictures_sprites(const unsigned char* cells, int cellsLen, const unsigned char* chars, int charsLen, int* count) {
    TMDS_ENTRY_BEGIN
    delete g_sprites;
    g_sprites = 0;
    g_sprites = unpackSprites(Bytes(cells, cells + cellsLen), Bytes(chars, chars + charsLen));
    *count = g_sprites->bank.numCells;
    TMDS_ENTRY_END
}

// drawCell for a sprite of that cell at (x, y) in fx32, as the first of the frame. `shift`: objCharShift, 0 to 2 for 32, 64 and
// 128 KiB of OBJ memory; `slot`: what the allocator gives.
int tmds_ui_pictures_objects(int cell, int x, int y, int depth, int paletteOffset, int shift, int slot, TmdsUiObjects* out) {
    TMDS_ENTRY_BEGIN
    if (g_sprites == 0) {
        return 2;
    }
    const NNSG2dCellDataWithBR& c = cellOf(cell);
    if (shift < 0 || shift > 2 || slot < 0 || slot > 0x3ff) {
        throw Refused("no such OBJ memory");
    }
    memset(out, 0, sizeof(*out));
    PaletteSlots slots;
    paletteSlotsInit(&slots, g_objPaletteMemory);
    GraphicsManager manager;
    memset(&manager, 0, sizeof(manager));
    manager.objPalette = &slots;
    graphicsManagerObject = &manager;
    mainObjPaletteState = subObjPaletteState = 0;
    Visual2dSprite sprite = spriteOf(cell);
    sprite.x = x;
    sprite.y = y;
    sprite.depth = (u8)depth;
    sprite.paletteOffset = (u8)paletteOffset;
    objCharShift[0] = objCharShift[1] = (u32)shift;
    g_objSlot = (u16)slot;
    oamCountMain = oamCountSub = affineCountMain = affineCountSub = 0;  // beginOamFrame
    vramTransfers.clear();
    memset(oamBufferMain, 0x5a, sizeof(oamBufferMain));
    Visual2dSpriteContextFast context(0, &sprite);
    context.drawCell();
    graphicsManagerObject = 0;
    out->culled = vramTransfers.empty();
    out->entries = (int)oamCountMain;
    if (!out->culled) {
        if (vramTransfers.size() != 1) {
            throw std::runtime_error("more than one copy of tiles");
        }
        out->source = (int)((u8*)vramTransfers[0].src - g_sprites->characters.pRawData);
        out->size = (int)vramTransfers[0].size;
        out->vramOffset = (int)context.vramOffset;
        if ((uintptr_t)vramTransfers[0].dst != 0x6400000 + (uintptr_t)context.vramOffset) {
            throw std::runtime_error("the tiles go elsewhere than their offset says");
        }
        for (int i = 0; i < 128; i++) {
            const GXOamAttr& a = oamBufferMain[i];
            if (a.attr0 == 0x5a5a && a.attr1 == 0x5a5a && a.attr2 == 0x5a5a) {
                break;
            }
            out->attributes[i][0] = a.attr0;
            out->attributes[i][1] = a.attr1;
            out->attributes[i][2] = a.attr2;
            out->count++;
        }
        if (out->count != c.cellData.numOAMAttrs) {
            throw std::runtime_error("not one OAM entry an object");
        }
    }
    vramTransfers.clear();
    TMDS_ENTRY_END
}

// bitmapBgDrawSprite: object `object` of the cell alone, or the whole cell (-1), at (x, y) in fx32, in colour row `row` or as
// 256 colours (-1). `clear`: into an empty bitmap.
int tmds_ui_pictures_draw(int cell, int object, int x, int y, int row, int clear) {
    TMDS_ENTRY_BEGIN
    if (g_sprites == 0) {
        return 2;
    }
    const NNSG2dCellDataWithBR& c = cellOf(cell);
    if (object < -1 || object >= c.cellData.numOAMAttrs || row < -1 || row > 15) {
        throw Refused("no such object or colour row");
    }
    // The game reads the tiles without looking.
    u32 from = g_sprites->transfers[(size_t)cell].srcDataOffset;
    const u16* attributes = (const u16*)c.cellData.pOamAttrArray;
    for (int i = object < 0 ? 0 : object, end = object < 0 ? c.cellData.numOAMAttrs : object + 1; i < end; i++) {
        const u16* a = attributes + 3 * i;
        int k = a[1] >> 14 | (a[0] & 0xc000) >> 12;
        u32 tiles = (u32)(objWidths[k] * objHeights[k]) >> 6, tile = a[2] & 0x3ff;
        u64 last = row < 0 ? ((u64)(tile >> 1) + tiles) * 64 : ((u64)tile + tiles) * 32;
        if (from + last > g_sprites->rawSize) {
            throw Refused("tiles past the end of the file");
        }
    }
    Visual2dSprite sprite = spriteOf(cell);
    Visual2dSpriteContextFast context(0, &sprite);
    NNSG2dCellData one = c.cellData;
    if (object >= 0) {
        one.numOAMAttrs = 1;
        one.pOamAttrArray = (u16*)c.cellData.pOamAttrArray + 3 * object;
    }
    SpriteContextFast view = {&context, object >= 0 ? &one : 0, 0};
    Visual2dTileMapContextExtended bitmap;
    memset((void*)&bitmap, 0, sizeof(bitmap));
    bitmap.bitmap = g_bitmap;
    if (clear) {
        memset(g_bitmap, 0, sizeof(g_bitmap));
    }
    FxVec2 pos(x, y);
    bitmapBgDrawSprite(&bitmap, &view, &pos, row);
    TMDS_ENTRY_END
}

// bitmapBgGetPixel over the whole bitmap, row by row.
void tmds_ui_pictures_bitmap(unsigned char* pixels) noexcept {
    Visual2dTileMapContextExtended bitmap;
    memset((void*)&bitmap, 0, sizeof(bitmap));
    bitmap.bitmap = g_bitmap;
    for (int y = 0; y < 192; y++) {
        for (int x = 0; x < 256; x++) {
            pixels[y * 256 + x] = bitmapBgGetPixel(&bitmap, x, y);
        }
    }
}

}  // extern "C"
