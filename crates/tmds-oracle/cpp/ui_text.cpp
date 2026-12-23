// Host glue for tmds-oracle (written for this project; not game code): the fonts and the text layout (M7). See docs/oracle.md,
// "M7".
//
// Included whole from the user's checkout, in namespace tmds_m7_text: LuaRef, LuaScript, the counted pointers. Cut at build
// time (build.rs, m7_extracts): Font with its constructor, layoutText, getTextWidth, NodeSprite, UiFactory and loadFonts; and of the
// track editor editorUiShowFolder, which puts the pictures of a folder's pieces on its bar.
//
// Stand-ins of ours: ScriptLoader::load over the chunk Rust gives, and Visual2dSprite, which layoutText only touches for a glyph
// that already has one: here none has, as when a text is laid out for the first time.
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <list>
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

#include "cars_sdk.h"
#include "ui_entry.h"

namespace tmds_m7_text {

using namespace tmds_m5_sdk;
using tmds_ui::Refused;

#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "core/vec2.h"
#include "menus/ui_ptr.h"

// ---- Lua ----

#include "m4_lua_ref_h.inc"
#include "lua/lua_ref.cpp"
// The copy constructor the host needs (see build.rs, m4_extracts).
LuaRef::LuaRef(const LuaRef& rhs) : type(6), L(rhs.L), ref(-1) { *this = rhs; }
#include "m4_lua_script_h.inc"
#include "lua/lua_script.cpp"
#include "m4_script_loader_h.inc"

static std::vector<char> g_script;

static int abortOnPanic(lua_State* L) {
    const char* m = lua_tostring(L, -1);
    fprintf(stderr, "tmds-oracle: Lua panic in the text glue: %s\n", m != 0 ? m : "?");
    abort();
    return 0;
}

ScriptLoader* ScriptLoader::s_instance;
ScriptLoader::ScriptLoader() {}
LuaScriptPtr ScriptLoader::load(const ScriptName& path) {
    ScriptName name(path);
    if (strcmp(name.c_str(), "config\\ui") != 0 || g_script.empty()) {
        throw std::runtime_error(std::string("no script ") + name.c_str());
    }
    LuaScriptPtr ret;
    ret = new LuaScript();
    lua_atpanic(ret->L, abortOnPanic);
    LuaChunkView view;
    view.name = name;
    view.data = &g_script[0];
    view.size = (u32)g_script.size();
    if (!ret->run(&view)) {
        throw std::runtime_error(std::string("script did not run: ") + name.c_str());
    }
    ret->collectGarbage();
    return ret;
}

// ---- the fonts and the layout ----

typedef NameId<SpriteNames> SpriteNameId;

struct Visual2dSprite : RefCounted {
    u8 visible, animated;
    u16 cell;
    void setCellsName(const SpriteNameId&) { tmds_ui::notReached("Visual2dSprite::setCellsName"); }
    void setCharsName(const SpriteNameId&) { tmds_ui::notReached("Visual2dSprite::setCharsName"); }
    void setPaletteName(const SpriteNameId&) { tmds_ui::notReached("Visual2dSprite::setPaletteName"); }
    void setCell(u16) { tmds_ui::notReached("Visual2dSprite::setCell"); }
};

static u32 stringLength(const char* str) { return (u32)strlen(str); }

#include "m7_ui_nodes.inc"
#include "m7_font.inc"
#include "m7_load_fonts.inc"

// ---- the editor's bar of pieces ----

#include "m7_node_cell.inc"

// The nodes and the editor's screen, as far as the bar goes.
struct MenuNode : RefCounted {
    std::vector<NodeSprite> sprites;
    NameId<SoundNames> selectSound;
    u8 shown;
    MenuNode() : sprites(1), shown(0) {}
    void setVisible(u8 visible) { shown = visible; }
};
struct TextNode {
    void setVisible(u8) { tmds_ui::notReached("a puzzle's stock"); }
    void setText(const char*) { tmds_ui::notReached("a puzzle's stock"); }
};
struct EditorUi {
    Ptr<MenuNode> pieceCursor, scrollLeftButton, scrollRightButton;
    Ptr<MenuNode> folderButtons[5], pieceButtons[5], lockIcons[5];
    TextNode* stockTexts[5];
};
struct RaceSetup {
    s32 mode, environment;
};
struct Progression;
static RaceSetup* raceSetup;
static Progression* progression;
static UiFactory* uiFactory;
static BOOL isBlockLocked(Progression*, s32, u8) { return FALSE; }
#include "m7_editor_folder.inc"

static UiFactory* g_factory;
static std::vector<int> g_glyphs;

// The five fonts of config/ui are 0 to 4; 5 is one made from Rust's numbers.
enum { FONTS = 5 };
static Ptr<Font> g_made;

static Font* fontOf(int i) {
    Font* f = i == FONTS ? g_made.ptr : g_factory != 0 && i >= 0 && i < FONTS ? g_factory->fonts[i].ptr : 0;
    if (f == 0) {
        throw Refused("no such font");
    }
    return f;
}

static void endText() {
    delete g_factory;
    g_factory = 0;
    g_made = Ptr<Font>();
    g_script.clear();
    g_glyphs.clear();
}

}  // namespace tmds_m7_text

using namespace tmds_m7_text;

extern "C" {

void tmds_ui_text_end(void) noexcept { endText(); }

// loadFonts on this chunk. Precondition (Rust gate): the chunk passed the Lua oracle's gate, and holds what loadFonts reads.
int tmds_ui_text_load(const char* chunk, int len) {
    TMDS_ENTRY_BEGIN
    endText();
    tmds_lua_budget_reset((size_t)64 << 20);
    g_script.assign(chunk, chunk + len);
    g_factory = new UiFactory();
    try {
        loadFonts(g_factory, ScriptName("config/ui"), SpriteNameId("fonts/cell/font"), 0, 0);
    } catch (...) {
        endText();
        throw;
    }
    TMDS_ENTRY_END
}

// Font 5: Font::Font on these numbers (widths and cells: 256 each, as loadFonts fills them).
int tmds_ui_text_font_new(int lineHeight, int space, int upper, const unsigned char* widths, const unsigned char* cells) {
    TMDS_ENTRY_BEGIN
    g_made = new Font(SpriteNameId("made"), SpriteNameId("made"), (u32)lineHeight, space, upper != 0, widths, cells);
    TMDS_ENTRY_END
}

int tmds_ui_text_font(int font, unsigned char* widths, unsigned char* cells, int* lineHeight, const char** resource) {
    TMDS_ENTRY_BEGIN
    Font* f = fontOf(font);
    memcpy(widths, f->widths, 0x100);
    memcpy(cells, f->cells, 0x100);
    *lineHeight = f->lineHeight;
    *resource = f->cellsName.c_str();
    TMDS_ENTRY_END
}

// layoutText into an empty vector. `size2`: width, height; `glyphs`: cell, x, y each. The game trusts that every character
// from a break on has a glyph's place: refused is what would make it write outside its vector (docs/oracle.md, "M7").
int tmds_ui_text_layout(int font, const char* text, int x, int y, int halign, int valign, int width, int* size2,
                        const int** glyphs, int* count) {
    TMDS_ENTRY_BEGIN
    Font* f = fontOf(font);
    size_t len = strlen(text);
    if (len > 4096) {
        throw Refused("the text is too long");
    }
    if (f->cells['\n'] != 0xff) {
        throw Refused("a line feed with a glyph");
    }
    int64_t total = 0;
    bool dropped = false;
    for (size_t i = 0; i < len; i++) {
        u8 ch = (u8)text[i];
        total += (int64_t)f->widths[ch] << 12;
        total += (int64_t)f->widths['1'] << 12;
        dropped |= f->cells[ch] == 0xff && ch != ' ' && ch != '\n' && f->cells['1'] == 0xff;
    }
    int64_t right = (int64_t)x + width;
    if (total + llabs((long long)x) > 0x7fffffff || right != (int32_t)right) {
        throw Refused("the layout leaves 32 bits");
    }
    if (dropped && x + total > right) {
        throw Refused("a character without any glyph in a text that wraps");
    }
    std::vector<NodeSprite> out;
    FxSize2 size;
    layoutText(&size, f, text, out, x, y, halign, valign, width);
    g_glyphs.clear();
    for (size_t i = 0; i < out.size(); i++) {
        const NodeSprite& g = out[i];
        if (g.selectedCell != g.idleCell || g.pressedCell != g.idleCell || g.cellsName != f->cellsName) {
            throw std::runtime_error("a glyph with several cells or another font");
        }
        g_glyphs.push_back(g.idleCell);
        g_glyphs.push_back(g.offset.x);
        g_glyphs.push_back(g.offset.y);
    }
    size2[0] = size.x;
    size2[1] = size.y;
    *count = (int)out.size();
    *glyphs = g_glyphs.empty() ? 0 : &g_glyphs[0];
    TMDS_ENTRY_END
}

// getTextWidth.
int tmds_ui_text_width(int font, const char* text, int* width) {
    TMDS_ENTRY_BEGIN
    *width = getTextWidth(fontOf(font), text);
    TMDS_ENTRY_END
}

// editorUiShowFolder for a folder of these pieces (255: another folder), hidden first as editorUiOpenFolder does. For each of the
// bar's five places: the cell of the piece's picture, -1 for nothing, -2 for a folder's. The files the editor takes the pictures
// and their colours from.
int tmds_ui_text_piece_bar(int environment, const int* pieces, int count, int scroll, int* cells5, const char** pictures,
                           const char** colours) {
    TMDS_ENTRY_BEGIN
    EditorFolder folder;
    const int most = (int)(sizeof(folder.pieceIds) / sizeof(folder.pieceIds[0]));
    if (environment < 0 || environment > 2 || count < 0 || count > most || scroll < 0 || (count > 5 && scroll > count - 3)) {
        throw Refused("no such folder");
    }
    for (int i = 0; i < count; i++) {
        folder.pieceIds[i] = (s16)pieces[i];
    }
    folder.count = count;
    folder.scroll = scroll;
    RaceSetup setup = {0, environment};
    UiFactory factory;
    raceSetup = &setup;
    uiFactory = &factory;
    EditorUi ui;
    memset(ui.stockTexts, 0, sizeof(ui.stockTexts));
    ui.pieceCursor = new MenuNode();
    ui.scrollLeftButton = new MenuNode();
    ui.scrollRightButton = new MenuNode();
    for (int i = 0; i < 5; i++) {
        ui.folderButtons[i] = new MenuNode();
        ui.pieceButtons[i] = new MenuNode();
        ui.lockIcons[i] = new MenuNode();
    }
    editorUiShowFolder(&ui, &folder, 0);
    editorUiShowFolder(&ui, &folder, 1);
    for (int i = 0; i < 5; i++) {
        const NodeSprite& s = ui.pieceButtons[i]->sprites[0];
        cells5[i] = ui.pieceButtons[i]->shown ? s.idleCell : ui.folderButtons[i]->shown ? -2 : -1;
        if (ui.pieceButtons[i]->shown && (s.selectedCell != s.idleCell || s.pressedCell != s.idleCell)) {
            throw std::runtime_error("a piece with several pictures");
        }
    }
    *pictures = editorBlockCellNames[environment];
    *colours = editorPaletteNames[environment];
    raceSetup = 0;
    uiFactory = 0;
    TMDS_ENTRY_END
}

}  // extern "C"
