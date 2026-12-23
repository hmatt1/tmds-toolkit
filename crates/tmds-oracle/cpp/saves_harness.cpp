// Host glue for tmds-oracle (written for this project; not game code): the game's save chip, tables and saved tracks (M8). See
// docs/oracle.md, "M8".
//
// The game's, in namespace tmds_m8: save_tables_load.cpp, save_tables_save_check.cpp, saved_track_slots.cpp, profile.cpp and
// shop_locks.cpp whole; cut at build time (build.rs, m8_extracts) the functions of SavedTracks, those of ProfileProgress and TrackInfo
// that these need, and three string helpers.
//
// Stand-ins of ours: the chip (`Chip`, 64 KiB of memory, whose power can fail after any byte written), a Progression without
// cheats, and the order of calls of the save screen (SaveScreen::update, src/menus/save_screen.cpp).
//
// Saves hold personal data: no fault text here has contents in it, only places and numbers.
#include <nitro/types.h>

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <algorithm>
#include <new>
#include <stdexcept>
#include <string>

#include "saves_rename.h"
#include "track_info_abi.h"
#include "ui_entry.h"

namespace tmds_m8 {

using tmds_ui::Refused;

#include "save_tables_load.cpp"
#include "save_tables_save_check.cpp"
#include "saved_track_slots.cpp"
#include "shop_locks.cpp"
#include "menus/string_helpers.h"
#include "m8_strings.inc"
#include "profile.cpp"
#include "m8_profile_progress.inc"
#include "m8_track_info.inc"

// saved_tracks.cpp declares the slot functions with the base class and u32 results, saved_track_slots.cpp defines them with the class
// itself and u8. C linkage hides that on the DS, whose compiler clears the upper bits; a host's need not. So the calls go through
// overloads, and a u8 stays one.
#define SLOTS(table) static_cast<SavedTrackSlots*>(table)
static u8 savedTrackSlotsFind(SaveTable* t, int n) { return savedTrackSlotsFind(SLOTS(t), (u8)n); }
static u16 savedTrackSlotsGetSize(SaveTable* t, int n) { return savedTrackSlotsGetSize(SLOTS(t), (u8)n); }
static void savedTrackSlotsClear(SaveTable* t, int n) { savedTrackSlotsClear(SLOTS(t), (u8)n); }
static u8 savedTrackSlotsSet(SaveTable* t, int n, u32 size) { return savedTrackSlotsSet(SLOTS(t), (u8)n, (u16)size); }
static u8 savedTrackSlotsCount(SaveTable* t) { return savedTrackSlotsCount(SLOTS(t)); }
#include "m8_saved_tracks.inc"

// ---- the chip ----

// The base's functions, which the game's class declares and only its own chip defines: none is called.
CardBackupBase::~CardBackupBase() {}
u32 CardBackupBase::getSize() { return 0; }
u32 CardBackupBase::read(u32, void*, u32) { return 0; }
int CardBackupBase::write(u32, void*, u32) { return 0; }
void CardBackupBase::setBusy(u8) {}

enum { CHIP_SIZE = 0x10000 };
struct Chip : CardBackupBase {
    u8 bytes[CHIP_SIZE];
    u8 touched[CHIP_SIZE];  // written since the chip was put in
    int left;               // bytes until the power fails, -1: it does not
    int count;              // bytes the game asked to write
    virtual u32 getSize() { return CHIP_SIZE; }
    virtual u32 read(u32 from, void* to, u32 len) {
        u32 n = from >= CHIP_SIZE ? 0 : std::min<u32>(len, CHIP_SIZE - from);
        memcpy(to, bytes + std::min<u32>(from, CHIP_SIZE), n);
        return n;
    }
    // Without power the rest is lost. The game goes on, but nothing of what it then thinks is looked at.
    virtual int write(u32 at, void* from, u32 len) {
        if (at > CHIP_SIZE || len > CHIP_SIZE - at) {
            throw std::runtime_error("the game wrote past the end of the chip");
        }
        for (u32 i = 0; i < len; i++) {
            count++;
            if (left == 0) {
                continue;
            }
            left -= left > 0;
            bytes[at + i] = ((const u8*)from)[i];
            touched[at + i] = 1;
        }
        return 1;
    }
    virtual void setBusy(u8) {}
};
static Chip g_chip;
static Chip g_scratch;
CardBackupBase* cardBackup = &g_chip;

alignas(Progression) static u8 g_noCheats[sizeof(Progression)];
Progression* progression = reinterpret_cast<Progression*>(g_noCheats);

// ---- the run ----

enum { BUFFER = sizeof(((SavedTracks*)0)->trackBuffer) };

static void powerOff() {
    delete saveTables;
    saveTables = 0;
    delete savedTracks;
    savedTracks = 0;
}

// The objects as Application::start makes them. The game's two track buffers start as what the heap held; here as zeros, so that a
// run does not depend on it.
static void powerOn() {
    powerOff();
    void* place = ::operator new(sizeof(SavedTracks));
    memset(place, 0, sizeof(SavedTracks));
    savedTracks = new (place) SavedTracks();
    saveTables = new SaveTables();
}

static void running() {
    if (saveTables == 0) {
        throw Refused("no save is loaded");
    }
}

struct Buffered {  // a SaveReader that frees its buffer
    SaveReader r;
    explicit Buffered(u32 at) { r.init(0x200, 0x3a44, 0x100, at, CHIP_SIZE - at); }
    ~Buffered() { delete[] r.buffer; }
    // The check value behind what was read.
    bool good() {
        const u32 payload = r.crc;
        return r.readBits(32) == payload && !r.failed;
    }
};

// Where each table lies and whether its check value is right, by the tables' own `load`, into the current objects.
struct TableCheck {
    int offset, size, good, markers, goodMarkers;
};
static void checkTables(TableCheck* out) {
    int at = 0;
    for (int i = 0; i < 10; i++) {
        Buffered b((u32)at);
        saveTables->tables[i].table->load(&b.r);
        TableCheck& t = out[i];
        t.offset = at;
        t.good = b.good();
        t.size = (int)((b.r.bitsRead + 7) / 8);
        t.markers = (int)b.r.blockCount;
        t.goodMarkers = (int)b.r.goodBlocks;
        at += t.size;
    }
}

static const SavedTrackSlots* slots() { return static_cast<SavedTrackSlots*>(saveTables->tables[9].table); }

// The game reads as many bytes as the list says into a buffer of BUFFER.
static void sizesFit() {
    if (*std::max_element(slots()->sizes, slots()->sizes + 60) > BUFFER) {
        throw Refused("a track larger than the game's buffer");
    }
}

static int trackNumber(int n, int most) {
    if (n < 0 || n >= most) {
        throw Refused("no such track number");
    }
    return n;
}

}  // namespace tmds_m8

using namespace tmds_m8;

extern "C" {

struct TmdsSaveSlot {
    int size;
    int error[2];  // readCopy of each: 0 good, 2 unreadable, 3 a wrong check value
    int same;      // both hold the same bytes
    int wrongMarkers[2];
};
struct TmdsSaveProbe {
    TableCheck tables[10];
    TmdsSaveSlot slots[60];  // only when the list's check value is right
};

void tmds_saves_end(void) noexcept { powerOff(); }

// Another chip, 64 KiB, which is copied, and the power off.
void tmds_saves_chip(const unsigned char* bytes) noexcept {
    powerOff();
    memcpy(g_chip.bytes, bytes, CHIP_SIZE);
    memset(g_chip.touched, 0, CHIP_SIZE);
    g_chip.left = -1;
    g_chip.count = 0;
}

void tmds_saves_chip_read(unsigned char* bytes, unsigned char* touched) noexcept {
    memcpy(bytes, g_chip.bytes, CHIP_SIZE);
    memcpy(touched, g_chip.touched, CHIP_SIZE);
}

// The power fails after this many more bytes written (-1: it does not). Returns how many the game asked to write since the last call.
int tmds_saves_power(int left) noexcept {
    const int count = g_chip.count;
    g_chip.left = left;
    g_chip.count = 0;
    return count;
}

// Each table by itself, and both copies of each used slot by SavedTracks::readCopy. Changes nothing; the power is off afterwards.
int tmds_saves_probe(TmdsSaveProbe* out) {
    TMDS_ENTRY_BEGIN
    memset(out, 0, sizeof(*out));
    powerOn();
    checkTables(out->tables);
    if (out->tables[9].good) {
        sizesFit();
        for (int n = 0; n < savedTracks->savedCount(); n++) {
            TmdsSaveSlot& s = out->slots[savedTrackSlotsFind(saveTables->tables[9].table, n)];
            u8 first[BUFFER];
            u16 size;
            s32 error;
            u8* data = savedTracks->readCopy(n, &size, &error, FALSE);
            s.size = size;
            s.error[0] = error;
            memcpy(first, data, BUFFER);
            data = savedTracks->readCopy(n, &size, &error, TRUE);
            s.error[1] = error;
            s.same = memcmp(first, data, size) == 0;
            // readCopy keeps its reader to itself: the same reading once more, for the markers.
            for (int k = 0; k < 2; k++) {
                Buffered b((u32)((k == 0 ? 0xd00 : 0x8500) + (&s - out->slots) * 0x1fc));
                b.r.readBytes(size, first);
                b.good();
                s.wrongMarkers[k] = (int)(b.r.blockCount - b.r.goodBlocks);
            }
        }
    }
    powerOff();
    TMDS_ENTRY_END
}

// SaveTables::load, as the game does at its start. `result`: its own, 0 good, 2 unreadable, 3 damaged; it also gives 0 when it takes the
// chip for a new one. `reset`: the tables have their defaults, all to be written again.
int tmds_saves_load(int* result, int* reset) {
    TMDS_ENTRY_BEGIN
    powerOn();
    TableCheck checks[10];
    checkTables(checks);
    bool all = true;
    for (int i = 0; i < 10; i++) {
        all = all && checks[i].good;
    }
    if (all) {
        sizesFit();
    }
    powerOn();
    *result = saveTables->load();
    *reset = saveTables->tables[0].table->dirty;
    TMDS_ENTRY_END
}

// The list as the game holds it now, and where SaveTables::load found each table.
int tmds_saves_state(int* sizes60, int* tables20, int* count) {
    TMDS_ENTRY_BEGIN
    running();
    std::copy(slots()->sizes, slots()->sizes + 60, sizes60);
    for (int i = 0; i < 10; i++) {
        tables20[2 * i] = (int)saveTables->tables[i].offset;
        tables20[2 * i + 1] = (int)saveTables->tables[i].size;
    }
    *count = savedTracks->savedCount();
    TMDS_ENTRY_END
}

// Random contents for the nine tables of the profiles: their `load` on these bytes.
int tmds_saves_fill(const unsigned char* bytes) {
    TMDS_ENTRY_BEGIN
    running();
    memcpy(g_scratch.bytes, bytes, CHIP_SIZE);
    cardBackup = &g_scratch;
    for (int i = 0; i < 9; i++) {
        SaveTable* t = saveTables->tables[i].table;
        Buffered b((u32)i * 0x400);
        t->load(&b.r);
        t->dirty = 1;
    }
    cardBackup = &g_chip;
    TMDS_ENTRY_END
}

// A profile's name and its eight players', by the functions of the menus.
int tmds_saves_names(int profile, const char* name, const char* player) {
    TMDS_ENTRY_BEGIN
    running();
    if (profile < 0 || profile > 2) {
        throw Refused("no such profile");
    }
    Profile* p = static_cast<Profile*>(saveTables->tables[3 * profile].table);
    profileSetName(p, name);
    profileSetInUse(p, 1);
    for (u32 i = 0; i < 8; i++) {
        profileSetHotSeatName(p, i, player);
    }
    TMDS_ENTRY_END
}

// SavedTracks::storeTrack for track number n; n = the number of tracks: a new one. `slot`: where it goes.
int tmds_saves_store(int n, const unsigned char* data, int len, int* slot) {
    TMDS_ENTRY_BEGIN
    running();
    trackNumber(n, std::min(savedTracks->savedCount() + 1, 60));
    if (len < 1 || len > BUFFER) {
        throw Refused("a track larger than the game's buffer, or none");
    }
    // parseInfo reads the header whatever the size is.
    u8 whole[BUFFER] = {0};
    memcpy(whole, data, (size_t)len);
    savedTracks->storeTrack(n, (u32)len, whole);
    *slot = (int)savedTracks->pendingIndex;
    TMDS_ENTRY_END
}

int tmds_saves_delete(int n) {
    TMDS_ENTRY_BEGIN
    running();
    savedTracks->deleteTrack(trackNumber(n, savedTracks->savedCount()));
    TMDS_ENTRY_END
}

// The save screen's work: job 2 (SavedTracks::writeTrack, then SaveTables::save) after a track was stored, else job 1 (the tables alone).
int tmds_saves_save(int track, int* result) {
    TMDS_ENTRY_BEGIN
    running();
    *result = track ? savedTracks->writeTrack() : 0;
    if (*result == 0) {
        *result = saveTables->save();
    }
    TMDS_ENTRY_END
}

// Track number n as a race gets it: SavedTracks::readTrack and getInfo. `error` as TmdsSaveSlot's; then there is no data.
int tmds_saves_track(int n, unsigned char* data540, int* len, int* slot, int* error, TmdsTrackInfo* info) {
    TMDS_ENTRY_BEGIN
    running();
    trackNumber(n, savedTracks->savedCount());
    *slot = savedTrackSlotsFind(saveTables->tables[9].table, n);
    TrackInfo t;
    savedTracks->getInfo(n, &t);
    infoOut(t, info);
    u16 size = 0;
    s32 e = 0;
    const u8* data = savedTracks->readTrack(n, &size, &e);
    *error = e;
    *len = size;
    memcpy(data540, data, BUFFER);
    TMDS_ENTRY_END
}

// The register SaveReader::readBits keeps, after these bits (one a byte) as a record at offset `at`. Markers are left out.
int tmds_saves_register(const unsigned char* image, int at, int bits, unsigned* value) {
    TMDS_ENTRY_BEGIN
    // The reader looks at the next marker only when it needs a bit behind it.
    if (at < 0 || bits < 0 || at > CHIP_SIZE || bits / 8 > CHIP_SIZE / 2 - at) {
        throw Refused("a record past the end of the chip");
    }
    memcpy(g_scratch.bytes, image, CHIP_SIZE);
    cardBackup = &g_scratch;
    Buffered b((u32)at);
    for (int i = 0; i < bits; i++) {
        b.r.readBits(1);
    }
    *value = b.r.crc;
    cardBackup = &g_chip;
    TMDS_ENTRY_END
}

// SavedTracks::parseInfo. Precondition (Rust): at least the header's 52 bytes.
int tmds_saves_parse_info(const unsigned char* data, TmdsTrackInfo* info) {
    TMDS_ENTRY_BEGIN
    SavedTracks reader;
    TrackInfo t;
    reader.parseInfo(data, &t);
    infoOut(t, info);
    TMDS_ENTRY_END
}

// TrackInfo::setAuthorTime and setAuthorRetries on a new one, and isValidated of it.
int tmds_saves_author_run(int platform, int time, int retries, TmdsTrackInfo* info, int* validated) {
    TMDS_ENTRY_BEGIN
    TrackInfo t;
    t.isPlatform = (u8)platform;
    t.setAuthorTime(time);
    t.setAuthorRetries((u8)retries);
    infoOut(t, info);
    *validated = t.isValidated();
    TMDS_ENTRY_END
}

}  // extern "C"