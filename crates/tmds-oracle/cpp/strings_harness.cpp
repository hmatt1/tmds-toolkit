// Host glue for tmds-oracle (written for this project; not game code): the text-table reference.
//
// Compiled with the game's own code, cut verbatim at build time out of src/menus/text_table.cpp into $OUT_DIR/m3
// (build.rs, m3_extracts): stringsFolder, stringPartFolders, languageCodes, TextTable's constructor and loadTokens,
// textTableLoad, textTableUnload, textTableSetLanguage, textTableReadPart, textNameHash, textNameEquals,
// textTableFindId and textTableGetText. The game's header (src/menus/text_table.h) is used for TextTable. The files
// come from the in-memory file table (cpp/m3_fs.cpp). Not compiled: the region and language choice
// (textTableDefaultLanguage, textTableHasConsoleLanguage: they need OwnerInfo), the string helpers.
#include <nitro.h>
#include <stdio.h>
#include <string.h>

#include <new>

#include "m3_shims.h"
#include "file_stream.h"
#include "text_table.h"

// ---- the game's code (verbatim extracts, see the header comment) ----
#include "m3_text_table.inc"
extern "C" {
#include "m3_text_table_c.inc"
}
// ---- end of the game's code ----

extern "C" {

struct TmdsTextHeader {
    int region;
    int language;
    int loadedPart;
    int loadedLanguage;
    unsigned partSizes[3];
    unsigned partCounts[3];
    unsigned short bucketOffsets[0x100];
    unsigned short bucketFirstIds[0x100];
};

// A TextTable as Application::start makes it (the game's constructor), then the game's loadTokens(region), which
// reads strings/Main/tokens.dat through fileSystem.
TextTable* tmds_text_new(int region) {
    TextTable* t = new TextTable();
    t->loadTokens(region);
    return t;
}

// Frees what the game allocated (the game never frees its one TextTable).
void tmds_text_free(TextTable* t) {
    if (t->buffer != 0) {
        textTableUnload(t);
    }
    delete[] t->names;
    delete[] t->texts;
    delete t;
}

void tmds_text_header(TextTable* t, TmdsTextHeader* out) {
    out->region = t->region;
    out->language = t->language;
    out->loadedPart = t->loadedPart;
    out->loadedLanguage = t->loadedLanguage;
    for (int i = 0; i < 3; i++) {
        out->partSizes[i] = t->partSizes[i];
        out->partCounts[i] = t->partCounts[i];
    }
    for (int i = 0; i < 0x100; i++) {
        out->bucketOffsets[i] = t->bucketOffsets[i];
        out->bucketFirstIds[i] = t->bucketFirstIds[i];
    }
}

// textTableSetLanguage then textTableLoad (which reads Common and the part's .str for that language).
void tmds_text_load(TextTable* t, int language, int part) {
    textTableSetLanguage(t, language);
    textTableLoad(t, part);
}

void tmds_text_unload(TextTable* t) { textTableUnload(t); }

int tmds_text_find_id(TextTable* t, const char* name) { return textTableFindId(t, name); }

const char* tmds_text_get_text(TextTable* t, int id) { return textTableGetText(t, id); }

unsigned tmds_text_name_hash(const char* name) { return textNameHash(name); }

// textNameEquals(candidate, name, &len): the game's comparison on its own (the oracle's walk gate uses it).
int tmds_text_name_equals(const char* candidate, const char* name) {
    int len;
    return textNameEquals(candidate, name, &len);
}

}  // extern "C"
