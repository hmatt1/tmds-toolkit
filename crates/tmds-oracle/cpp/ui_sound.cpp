// Host glue for tmds-oracle (written for this project; not game code): how the game finds its sounds (M7). See docs/oracle.md,
// "M7".
//
// The game's, in namespace tmds_m7_sound: SoundSystem whole (src/sound/sound_system.cpp, with one pointer cast widened), the tables
// of names, the audio manager's three functions that load the sounds of the menus, the editor and a race. NitroSDK's, as source:
// SND_CalcTimer, SND_CalcChannelVolume and their tables (snd_util.c, whole), SND_ReadInstData and SND_GetWaveDataAddress
// (snd_bank.c).
//
// Stand-ins of ours: NitroSystem's sound archive and heap (binary libraries in the checkout). NNS_SndArcGet* read the archive's
// records and names where the format has them; "loaded" is a set of file numbers per heap level; starting a sequence notes which
// one. Everything that needs the sound processor is not reached or does nothing.
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include <algorithm>
#include <map>
#include <new>
#include <stdexcept>
#include <string>
#include <vector>

#include "name_table.h"

#include "cars_sdk.h"
#include "ui_entry.h"
#include "ui_rename.h"

namespace tmds_ui {
std::string g_fault;
}

namespace tmds_m7_sound {

using namespace tmds_m5_sdk;
using tmds_ui::Refused;

// ---- NitroSDK ----

#include "m7_fx_whole.inc"
#include "vendor/NitroSDK/src/snd/common/src/snd_util.c"

#include "m7_snd_types.inc"
#include "m7_snd_wave.inc"
#include "m7_snd_instruments.inc"
#include "m7_snd_info.inc"
namespace library {  // the game has a shorter one of the same name
#include "m7_snd_record.inc"
}
// The two files whose structs hold pointers on the DS, as far as the code here reads them.
struct SNDWaveArc {
    u8 header[0x38];
    u32 waveCount;
    u32 waveOffset[1];
};
struct SNDBankData {
    SNDBinaryFileHeader fileHeader;
    u8 between[0x28];
    u32 instCount;
    u32 instOffset[1];
};
struct SNDBankDataCallback {  // a tool's bank, which SND_ReadInstData would call back
    BOOL (*readInstDataFunc)(const SNDBankDataCallback*, int, int, SNDInstData*);
};
static_assert(offsetof(SNDBankData, instCount) == 0x38 && sizeof(SNDWaveParam) == 12, "the files' layout");
#include "m7_snd_bank.inc"

static void SND_StopUnlockedChannel(u32, u32) {}
static void OS_Terminate() { throw std::runtime_error("the game stopped: a sequence archive did not load"); }

// ---- the archive, for NitroSystem ----

static std::vector<u32> g_words;  // the archive, on a word boundary
static size_t g_size;
static std::map<u32, int> g_loaded;  // files in the heap, and the level they went to
static int g_level;

static const u8* at(size_t offset, size_t len) {
    if (offset > g_size || len > g_size - offset) {
        throw Refused("a field past the end of the archive");
    }
    return (const u8*)&g_words[0] + offset;
}
static u32 word(size_t offset) {
    u32 v;
    memcpy(&v, at(offset, 4), 4);
    return v;
}
enum { SYMB = 0x10, INFO = 0x18, FAT = 0x20 };
enum { SEQ, SEQARC, BANK, WAVEARC, PLAYER, GROUP, STRM_PLAYER, STRM };

static size_t listOf(int block, int kind) {
    size_t start = word((size_t)block);
    return start + word(start + 8 + 4 * (size_t)kind);
}
static u32 countOf(int kind) { return word(listOf(INFO, kind)); }
static const void* infoOf(int kind, int i, size_t size) {
    size_t list = listOf(INFO, kind);
    if (i < 0 || (u32)i >= word(list)) {
        return 0;
    }
    u32 record = word(list + 4 + 4 * (size_t)i);
    return record == 0 ? 0 : at(word(INFO) + record, size);
}
static const char* nameAt(u32 offset) {
    if (offset == 0) {
        return "";  // the library gives NULL, which the game would follow
    }
    size_t start = word(SYMB) + (size_t)offset;
    for (size_t i = start; *at(i, 1) != 0; i++) {
    }
    return (const char*)at(start, 1);
}
static const char* symbolOf(int kind, int i) {
    size_t list = listOf(SYMB, kind);
    if (i < 0 || (u32)i >= word(list)) {
        return "";
    }
    return nameAt(word(list + 4 + (kind == SEQARC ? 8 : 4) * (size_t)i));
}
static size_t effectNames(int seqArc) {
    size_t list = listOf(SYMB, SEQARC);
    if (seqArc < 0 || (u32)seqArc >= word(list)) {
        throw Refused("no such sequence archive");
    }
    return word(SYMB) + word(list + 4 + 8 * (size_t)seqArc + 4);
}
static size_t fileOffset(u32 file, u32* size) {
    size_t fat = word(FAT);
    if (file >= word(fat + 8)) {
        throw Refused("no such file in the archive");
    }
    *size = word(fat + 12 + 16 * (size_t)file + 4);
    size_t start = word(fat + 12 + 16 * (size_t)file);
    at(start, *size);
    if (start % 4 != 0) {
        throw Refused("a file off a word boundary");
    }
    return start;
}
static const u8* fileData(u32 file, u32* size) { return at(fileOffset(file, size), 0); }
static size_t offsetOf(const void* p) { return (size_t)((const u8*)p - (const u8*)&g_words[0]); }

}  // namespace tmds_m7_sound

namespace tmds_m7_sound {

#include "sound_types.h"
// The audio manager defines it in the game.
SoundSystemBase* soundSystem;
#include "m7_sound_system.inc"

// What was started last.
struct Started {
    int kind;  // 1 a sequence of an archive, 2 a sequence
    int archive, sequence;
    int volume;
};
static Started g_started;
static std::vector<int> g_banksLoaded;

static void load(u32 file) {
    u32 size;
    fileData(file, &size);
    if (g_loaded.count(file) == 0) {
        g_loaded[file] = g_level;
    }
}

extern "C" {
void NNS_SndInit(void) {}
void NNS_SndMain(void) {}
BOOL NNS_SndUpdateDriverInfo(void) { return TRUE; }
NNSSndHeapHandle NNS_SndHeapCreate(void* startAddress, u32) { return (NNSSndHeapHandle)startAddress; }
void NNS_SndHeapDestroy(NNSSndHeapHandle) { g_loaded.clear(); }
void NNS_SndHeapClear(NNSSndHeapHandle) {
    g_loaded.clear();
    g_level = 0;
}
int NNS_SndHeapSaveState(NNSSndHeapHandle) { return ++g_level; }
void NNS_SndHeapLoadState(NNSSndHeapHandle, int level) {
    for (std::map<u32, int>::iterator i = g_loaded.begin(); i != g_loaded.end();) {
        if (i->second >= level) {
            g_loaded.erase(i++);
        } else {
            ++i;
        }
    }
    g_level = level - 1;
}
u32 NNS_SndHeapGetSize(NNSSndHeapHandle) { return 0; }
u32 NNS_SndHeapGetFreeSize(NNSSndHeapHandle) { return 0; }
BOOL NNS_SndCaptureStartOutputEffect(void*, u32, int) { return TRUE; }
void NNS_SndCaptureStopOutputEffect(void) {}
void NNS_SndCaptureChangeOutputEffect(int) {}
void NNS_SndPlayerStopSeq(NNSSndHandle* handle, int) { handle->player = 0; }
void NNS_SndPlayerPause(NNSSndHandle*, BOOL) {}
void NNS_SndPlayerSetTempoRatio(NNSSndHandle*, int) { tmds_ui::notReached("a tempo"); }
void NNS_SndPlayerMoveVolume(NNSSndHandle*, int, int) { tmds_ui::notReached("a fade"); }
void NNS_SndPlayerSetPlayerPriority(NNSSndHandle*, int) {}
void NNS_SndPlayerSetTrackVolume(NNSSndHandle*, u16, int volume) { g_started.volume = volume; }
void NNS_SndPlayerSetTrackPitch(NNSSndHandle*, u16, int) { tmds_ui::notReached("a pitch"); }
void NNS_SndPlayerSetTrackPan(NNSSndHandle*, u16, int) { tmds_ui::notReached("a pan"); }
BOOL NNS_SndPlayerReadDriverPlayerInfo(NNSSndHandle*, SNDPlayerInfo* info) {
    info->activeFlag = FALSE;
    return FALSE;
}
BOOL NNS_SndPlayerReadDriverTrackInfo(NNSSndHandle*, int, SNDTrackInfo*) { return FALSE; }
void NNS_SndHandleInit(NNSSndHandle* handle) { handle->player = 0; }
void NNS_SndHandleReleaseSeq(NNSSndHandle* handle) { handle->player = 0; }
void NNS_SndArcInitOnMemory(NNSSndArc*, void*) { tmds_ui::notReached("an archive in memory"); }
BOOL NNS_SndArcInitWithResult(NNSSndArc*, const char* path, NNSSndHeapHandle, BOOL) {
    return g_size != 0 && strcmp(path, "audio/sound_data.sdat") == 0;
}
const NNSSndSeqParam* NNS_SndArcGetSeqParam(int i) {
    const NNSSndArcSeqInfo* info = NNS_SndArcGetSeqInfo(i);
    return info == 0 ? 0 : (const NNSSndSeqParam*)&info->bankNo;
}
const NNSSndArcSeqInfo* NNS_SndArcGetSeqInfo(int i) { return (const NNSSndArcSeqInfo*)infoOf(SEQ, i, 12); }
const NNSSndArcSeqArcInfo* NNS_SndArcGetSeqArcInfo(int i) { return (const NNSSndArcSeqArcInfo*)infoOf(SEQARC, i, 4); }
const NNSSndArcBankInfo* NNS_SndArcGetBankInfo(int i) {
    const void* info = infoOf(BANK, i, 12);
    if (info == 0) {
        throw Refused("no such bank");  // the game reads it without looking
    }
    return (const NNSSndArcBankInfo*)info;
}
const NNSSndArcWaveArcInfo* NNS_SndArcGetWaveArcInfo(int i) { return (const NNSSndArcWaveArcInfo*)infoOf(WAVEARC, i, 4); }
const NNSSndArcStrmInfo* NNS_SndArcGetStrmInfo(int i) { return (const NNSSndArcStrmInfo*)infoOf(STRM, i, 12); }
const NNSSndArcPlayerInfo* NNS_SndArcGetPlayerInfo(int i) { return (const NNSSndArcPlayerInfo*)infoOf(PLAYER, i, 8); }
const NNSSndArcStrmPlayerInfo* NNS_SndArcGetStrmPlayerInfo(int) {
    tmds_ui::notReached("a stream player");
    return 0;
}
u32 NNS_SndArcGetSeqCount(void) { return countOf(SEQ); }
u32 NNS_SndArcGetSeqArcCount(void) { return countOf(SEQARC); }
u32 NNS_SndArcGetBankCount(void) { return countOf(BANK); }
u32 NNS_SndArcGetWaveArcCount(void) { return countOf(WAVEARC); }
u32 NNS_SndArcGetStrmCount(void) { return countOf(STRM); }
u32 NNS_SndArcGetSeqArcSeqCount(int i) { return word(effectNames(i)); }
u32 NNS_SndArcGetFileSize(u32 file) {
    u32 size;
    fileData(file, &size);
    return size;
}
void* NNS_SndArcGetFileAddress(u32 file) {
    u32 size;
    return g_loaded.count(file) == 0 ? 0 : (void*)fileData(file, &size);
}
const char* NNS_SndArcGetSeqSymbol(int i) { return symbolOf(SEQ, i); }
const char* NNS_SndArcGetSeqArcSymbol(int i) { return symbolOf(SEQARC, i); }
const char* NNS_SndArcGetStrmSymbol(int i) { return symbolOf(STRM, i); }
const char* NNS_SndArcGetWaveArcSymbol(int i) { return symbolOf(WAVEARC, i); }
const char* NNS_SndArcGetSeqArcIdxSymbol(int seqArc, int i) {
    size_t list = effectNames(seqArc);
    return i < 0 || (u32)i >= word(list) ? "" : nameAt(word(list + 4 + 4 * (size_t)i));
}
BOOL NNS_SndArcLoadSeq(int i, NNSSndHeapHandle) {
    load(NNS_SndArcGetSeqInfo(i)->fileId);
    return TRUE;
}
BOOL NNS_SndArcLoadSeqArc(int i, NNSSndHeapHandle) {
    const NNSSndArcSeqArcInfo* info = NNS_SndArcGetSeqArcInfo(i);
    if (info == 0) {
        return FALSE;
    }
    u32 size;
    size_t start = fileOffset(info->fileId, &size);
    // The game reads a record for every name.
    if (size < 0x20 || (size - 0x20) / 12 < NNS_SndArcGetSeqArcSeqCount(i) ||
        word(start + 0x1c) != NNS_SndArcGetSeqArcSeqCount(i)) {
        throw Refused("a sequence archive with other sequences than names");
    }
    load(info->fileId);
    return TRUE;
}
BOOL NNS_SndArcLoadBank(int i, NNSSndHeapHandle) {
    load(NNS_SndArcGetBankInfo(i)->fileId);
    g_banksLoaded.push_back(i);
    return TRUE;
}
BOOL NNS_SndArcPlayerSetup(NNSSndHeapHandle) { return TRUE; }
BOOL NNS_SndArcPlayerStartSeq(NNSSndHandle* handle, int i) {
    handle->player = &g_started;
    Started s = {2, -1, i, -1};
    g_started = s;
    return TRUE;
}
BOOL NNS_SndArcPlayerStartSeqArc(NNSSndHandle* handle, int seqArc, int i) {
    handle->player = &g_started;
    Started s = {1, seqArc, i, -1};
    g_started = s;
    return TRUE;
}
void NNS_SndArcStrmInit(u32, NNSSndHeapHandle) {}
BOOL NNS_SndArcStrmSetupPlayer(NNSSndHeapHandle) { return TRUE; }
BOOL NNS_SndArcStrmStart(NNSSndStrmHandle*, int, u32) {
    tmds_ui::notReached("a stream");
    return FALSE;
}
void NNS_SndArcStrmStop(NNSSndStrmHandle*, int) {}
void NNS_SndArcStrmMoveVolume(NNSSndStrmHandle*, int, int) {}
void NNS_SndArcStrmSetChannelVolume(NNSSndStrmHandle*, int, int) {}
void NNS_SndArcStrmSetChannelPan(NNSSndStrmHandle*, int, int) {}
u32 NNS_SndArcStrmGetCurrentPlayingPos(NNSSndStrmHandle*) { return 0; }
void NNS_SndStrmHandleInit(NNSSndStrmHandle* handle) { handle->player = 0; }
NNSSndWaveOutHandle NNS_SndWaveOutAllocChannel(int) {
    tmds_ui::notReached("a wave out channel");
    return 0;
}
void NNS_SndWaveOutFreeChannel(NNSSndWaveOutHandle) {}
BOOL NNS_SndWaveOutStart(NNSSndWaveOutHandle, int, const void*, BOOL, int, int, int, int, int, int) { return FALSE; }
void NNS_SndWaveOutStop(NNSSndWaveOutHandle) {}
void NNS_SndWaveOutSetVolume(NNSSndWaveOutHandle, int) {}
void NNS_SndWaveOutSetSpeed(NNSSndWaveOutHandle, int) {}
void NNS_SndWaveOutSetPan(NNSSndWaveOutHandle, int) {}
BOOL NNS_SndWaveOutIsPlaying(NNSSndWaveOutHandle) { return FALSE; }
}

static SoundSystem* g_system;

// ---- the audio manager: which archives a situation loads ----
// It declares SoundSystemBase itself, with other argument types; here that is a class that passes the calls on.
namespace manager {

struct RaceSetup;
#include "sound/sound_bank_names.cpp"
#include "sound/sound_effect_names.cpp"

struct SoundSystemBase {
    void stopAll(s32 fade) { g_system->stopAll(fade); }
    void unloadAll() { g_system->unloadAll(); }
    void load(const SoundName* name) { g_system->load(*name); }
    s32 play(void* name) { return (s32)g_system->play(*(const SoundName*)name); }
    s32 playSequence(const SoundName* name, s32 fade) { return (s32)g_system->playSequence(*name, fade); }
    s32 noHandle() { return (s32)g_system->noHandle(); }
    void setSoundMode(s32 mode) { g_system->setSoundMode(mode); }
    void setSfxVolume(s32 volume) { g_system->setSfxVolume(volume); }
    void setMusicVolume(s32 volume) { g_system->setMusicVolume(volume); }
};
static SoundSystemBase g_forward;
static SoundSystemBase* soundSystem = &g_forward;

struct CarAudio {};
static CarAudio* carAudioGetInstance() { return 0; }
static void carAudioLoad(CarAudio*) {}
struct PlayerView {
    void* unk_04;  // the car's name
};
struct PlayerManager {
    PlayerView local;
};
static PlayerManager g_players;
static PlayerManager* playerManager = &g_players;
static PlayerView* playerManagerGetLocalPlayer(PlayerManager* self) { return &self->local; }

#include "m7_audio_manager.inc"
#include "m7_environment_names.inc"

// The one line of InGameMode::enter that makes a horn of the local player's skin.
static s32 hornOf(s32 last) {
#include "m7_horn.inc"
    return horn;
}

static void endNames() {
    delete soundBankNames;
    soundBankNames = 0;
    delete soundEffectNames;
    soundEffectNames = 0;
}

}  // namespace manager

static void endSound() {
    if (g_system != 0) {
        g_system->stopAll(0);
        delete g_system;
        g_system = 0;
    }
    manager::endNames();
    g_words.clear();
    g_size = 0;
    g_loaded.clear();
    g_banksLoaded.clear();
    g_level = 0;
    memset(&g_started, 0, sizeof(g_started));
}

static void opened() {
    if (g_system == 0) {
        throw Refused("no archive is open");
    }
}

}  // namespace tmds_m7_sound

using namespace tmds_m7_sound;

extern "C" {

struct TmdsUiSound {
    int archive, sequence;  // what the game started
    int bank, volume;       // its bank; the volume set after starting it
    int parameters[4];      // of its record: volume, channel and player priority, player
    int commands;           // where its commands are in the archive file
    int available;          // bytes from there to the end of the file inside
};
struct TmdsUiInstrument {
    int type;
    int wave[2];
    int rootNote, attack, decay, sustain, release, pan;
    int waveArchive;  // the number the bank's record gives
    int offset;       // of the wave in the archive file
    int format, loop, rate, timer, loopStart, loopLength;
};

const char* tmds_ui_fault(void) noexcept { return tmds_ui::g_fault.c_str(); }

void tmds_ui_sound_end(void) noexcept { endSound(); }

// SoundSystem's constructor and loadArchive over this file, with the heap size the game gives (its own computation of one
// needs the library's numbers).
int tmds_ui_sound_open(const unsigned char* data, int len) {
    TMDS_ENTRY_BEGIN
    endSound();
    if (len < 0x40) {
        throw Refused("no archive");
    }
    g_words.resize(((size_t)len + 3) / 4);
    memcpy(&g_words[0], data, (size_t)len);
    g_size = (size_t)len;
    try {
        g_system = new SoundSystem();
        if (!g_system->loadArchive("audio/sound_data.sdat", 0x67c28)) {
            throw std::runtime_error("the archive did not load");
        }
    } catch (...) {
        endSound();
        throw;
    }
    TMDS_ENTRY_END
}

// Entry i of a list of names: 0 the sequence archives, 1 the sequences, 2 the streams, 3 the wave archives, 4 the effects loaded
// now (`number`, `sequence`), 5 the names of effects the program has, in the order of its table. 2 past the last.
int tmds_ui_sound_name(int list, int i, const char** name, int* number, int* sequence) {
    TMDS_ENTRY_BEGIN
    opened();
    *number = *sequence = -1;
    if (i < 0) {
        return 2;
    }
    if (list == 4) {
        if ((size_t)i >= g_system->seqArcSeqs.size()) {
            return 2;
        }
        SeqArcSeqEntry& e = g_system->seqArcSeqs[(size_t)i];
        *name = e.sndName.c_str();
        *number = e.info.seqArcNo;
        *sequence = e.info.seqNo;
    } else if (list == 5) {
        manager::SoundEffectNames* all = manager::soundEffectNamesGetInstance();
        static_assert(sizeof(manager::SoundEffectNames) % sizeof(manager::SoundName) == 0, "names only");
        if ((size_t)i >= sizeof(*all) / sizeof(manager::SoundName)) {
            return 2;
        }
        *name = ((manager::SoundName*)all)[i].c_str();
    } else {
        std::vector<SoundNameEntry>* lists[4] = {&g_system->seqArcs, &g_system->seqs, &g_system->streams, &g_system->waveArcs};
        if (list < 0 || list > 3) {
            throw Refused("no such list");
        }
        if ((size_t)i >= lists[list]->size()) {
            return 2;
        }
        *name = (*lists[list])[(size_t)i].sndName.c_str();
        *number = (int)(*lists[list])[(size_t)i].soundNo.no;
    }
    TMDS_ENTRY_END
}

// SoundSystem::unloadAll, then `load` of one archive by name.
int tmds_ui_sound_load(const char* name) {
    TMDS_ENTRY_BEGIN
    opened();
    g_banksLoaded.clear();
    g_system->stopAll(0);
    g_system->unloadAll();
    g_system->load(SoundNameId(name));
    TMDS_ENTRY_END
}

// The archives of a situation: 0 the menus, 1 the editor, 2 a race, 3 the editor's test drive, with this car and skin (the
// environment is the car's).
int tmds_ui_sound_situation(int kind, int environment, int skin) {
    TMDS_ENTRY_BEGIN
    opened();
    if (kind < 0 || kind > 3 || environment < 0 || environment > 2 || skin < 0) {
        throw Refused("no such situation");
    }
    g_banksLoaded.clear();
    g_system->stopAll(0);
    memset(&g_started, 0, sizeof(g_started));
    manager::AudioManagerImpl self;
    memset((void*)&self, 0, sizeof(self));
    self.musicOn = self.ambientOn = 1;
    VehicleNameId car(manager::raceSetupGetEnvironmentName(0, environment));
    manager::g_players.local.unk_04 = &car;
    if (kind == 0) {
        manager::audioManagerLoadMenuSounds(&self);
    } else if (kind == 1) {
        manager::audioManagerLoadEditorSounds(&self);
    } else {
        // InGameMode::enter passes the environments of a test drive as 3 to 5.
        manager::audioManagerLoadRaceSounds(&self, environment + (kind == 3 ? 3 : 0), manager::hornOf(skin), 1);
    }
    manager::g_players.local.unk_04 = 0;
    TMDS_ENTRY_END
}

// What was started last (by a situation, or `tmds_ui_sound_play`): 1 an effect, 2 a piece of music (`out->sequence`), 0 nothing.
int tmds_ui_sound_started(int* kind, TmdsUiSound* out) {
    TMDS_ENTRY_BEGIN
    opened();
    memset(out, 0, sizeof(*out));
    *kind = g_started.kind;
    out->archive = g_started.archive;
    out->sequence = g_started.sequence;
    out->volume = g_started.volume;
    if (g_started.kind == 1) {
        const NNSSndArcSeqArcInfo* info = NNS_SndArcGetSeqArcInfo(g_started.archive);
        const SeqArcFile* file = (const SeqArcFile*)NNS_SndArcGetFileAddress(info->fileId);
        if (file == 0) {
            throw std::runtime_error("the sequence archive is not loaded");
        }
        const SeqArcFileSeq& s = file->seqs[g_started.sequence];
        u32 size;
        size_t start = fileOffset(info->fileId, &size);
        u64 commands = (u64)word(start + 0x18) + s.offset;
        if (commands > size) {
            throw Refused("commands past the end of their file");
        }
        out->bank = s.bankNo;
        const library::NNSSndSeqParam& p = *(const library::NNSSndSeqParam*)&s.bankNo;
        const int parameters[4] = {p.volume, p.channelPrio, p.playerPrio, p.playerNo};
        memcpy(out->parameters, parameters, sizeof(parameters));
        out->commands = (int)(start + (size_t)commands);
        out->available = (int)(size - (u32)commands);
    }
    TMDS_ENTRY_END
}

// SoundSystem::play (music: playSequence) of a name. Nothing is started when the name is not loaded.
int tmds_ui_sound_play(const char* name, int music) {
    TMDS_ENTRY_BEGIN
    opened();
    g_system->stopAll(0);
    memset(&g_started, 0, sizeof(g_started));
    SoundNameId id(name);
    u32 handle = music ? g_system->playSequence(id, 0) : g_system->play(id);
    if ((handle != g_system->noHandle()) != (g_started.kind != 0)) {
        throw std::runtime_error("a handle without a sound, or a sound without a handle");
    }
    TMDS_ENTRY_END
}

// The banks loaded since the last load, in order.
int tmds_ui_sound_banks(const int** banks, int* count) {
    TMDS_ENTRY_BEGIN
    opened();
    *count = (int)g_banksLoaded.size();
    *banks = g_banksLoaded.empty() ? 0 : &g_banksLoaded[0];
    TMDS_ENTRY_END
}

// SND_ReadInstData for a key, and the wave it names, through the bank's record (GetWaveData, which is ARM7 code: the slot's
// archive, then SND_GetWaveDataAddress). 2: there is no such bank or instrument.
int tmds_ui_sound_instrument(int bank, int program, int key, TmdsUiInstrument* out) {
    TMDS_ENTRY_BEGIN
    opened();
    if (bank < 0 || (u32)bank >= countOf(BANK) || program < 0 || key < 0 || key > 127) {
        return 2;
    }
    const NNSSndArcBankInfo* info = NNS_SndArcGetBankInfo(bank);
    u32 size;
    const u8* data = fileData(info->fileId, &size);
    const SNDBankData* b = (const SNDBankData*)data;
    if (size < 0x3c || b->instCount > (size - 0x3c) / 4) {
        throw Refused("a bank cut short");
    }
    if ((u32)program >= b->instCount) {
        return 2;
    }
    u32 entry = b->instOffset[program];
    if ((entry & 0xff) < 1 || (entry & 0xff) > 5 || (entry >> 8) + sizeof(SNDInstParam) > size) {
        throw Refused("an instrument of several samples, or past the end of its bank");
    }
    SNDInstData inst;
    memset((void*)&inst, 0, sizeof(inst));
    if (!SND_ReadInstData(b, program, key, &inst)) {
        return 2;
    }
    memset(out, 0, sizeof(*out));
    out->type = inst.type;
    out->wave[0] = inst.param.wave[0];
    out->wave[1] = inst.param.wave[1];
    out->rootNote = inst.param.original_key;
    out->attack = inst.param.attack;
    out->decay = inst.param.decay;
    out->sustain = inst.param.sustain;
    out->release = inst.param.release;
    out->pan = inst.param.pan;
    if (inst.param.wave[1] > 3 || NNS_SndArcGetWaveArcInfo(info->waveArcNo[inst.param.wave[1]]) == 0) {
        throw Refused("no such wave archive");
    }
    out->waveArchive = info->waveArcNo[inst.param.wave[1]];
    const u8* waves = fileData(NNS_SndArcGetWaveArcInfo(out->waveArchive)->fileId, &size);
    const SNDWaveArc* arc = (const SNDWaveArc*)waves;
    if (size < 0x3c || arc->waveCount > (size - 0x3c) / 4 || inst.param.wave[0] >= arc->waveCount ||
        arc->waveOffset[inst.param.wave[0]] + (u64)12 > size) {
        throw Refused("no such wave");
    }
    const SNDWaveData* wave = SND_GetWaveDataAddress(arc, inst.param.wave[0]);
    if (wave == 0) {
        throw Refused("no such wave");
    }
    out->offset = (int)offsetOf(wave);
    out->format = wave->param.format;
    out->loop = wave->param.loopflag;
    out->rate = wave->param.rate;
    out->timer = wave->param.timer;
    out->loopStart = wave->param.loopstart;
    out->loopLength = (int)wave->param.looplen;
    TMDS_ENTRY_END
}

// The clock a wave's timer divides, by the SDK.
int tmds_ui_sound_clock(void) noexcept { return SND_TIMER_CLOCK; }

// SND_CalcTimer. Precondition (Rust): a pitch the game's loops reach in good time.
int tmds_ui_sound_timer(int timer, int pitch) noexcept { return SND_CalcTimer(timer, pitch); }

// SND_CalcDecibelSquare of each value (0 to 127), added up, then SND_CalcChannelVolume.
int tmds_ui_sound_volume(const unsigned char* values, int count, int* decibel) noexcept {
    *decibel = 0;
    for (int i = 0; i < count; i++) {
        *decibel += SND_CalcDecibelSquare(values[i] & 0x7f);
    }
    return SND_CalcChannelVolume(*decibel);
}

}  // extern "C"
