# Sound: `sound_data.sdat`

How the race's sounds are mixed, number by number: [race-sound.md](race-sound.md). This page is about the recordings.

Status: spec for M7, written 2026-12-22 from the decompilation and checked on the supported ROM with a scratch decoder;
spec gate passed with fixes (applied 2026-12-22). **Decision: M7 includes the sound effects, not the music.** The
effects are implemented in `tmds-core` (`sound`) and `tmds sounds`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the
anchor; line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`). Multi-byte values are little-endian.

The game passes the whole archive to NitroSystem's sound library, and the notes are played by Nintendo's driver on the
second processor (ARM7). The decompilation has only parts of that driver (3). The layout below follows public
documentation: **GBATEK** ("DS Sound", IMA-ADPCM) and the community's SDAT, SSEQ and SBNK write-ups. All of it was
checked on the bytes.

## 0. Recommendation

**Do the sound effects. Leave the music for later, as an optional extra.**

- **47 effects** (engines, horns, skids, crashes, menu clicks, ambience): each is stored as one recorded sample with
  nothing else to apply. A browser can play **the exact recording as stored**, sample for sample, with a small decoder.
  That is also what the game plays for menu, editor and signal sounds. In a race it changes the volume, pan and
  sometimes the pitch of the car sounds all the time (2.1); label those "the recording, not as heard in a race".
- **4 pieces of music**: note data for 8 tracks, played on short recorded instruments. They need a small synthesiser.
  It would sound right, but **we could not prove it exact** (3).
- There are **no streams**, so there is no finished recording of the music to play instead.

## 1. What exists

### 1.1 Files (ROM)

| | `audio/sound_data.sdat` | `audio/sound_dataNetwork.sdat` |
|---|---|---|
| Size | 1 595 872 | 352 832 |
| Sequences (music) | 4 | 1 (Stadium) |
| Sequence archives; effects in them | 21; 47 | 6; 20 |
| Banks; instruments | 25; 146 | 7; 45 |
| Wave archives; waves | 25; 146 | 7; 45 |
| Streams, groups | **0** | 0 |
| Players | 2: `PLAYER_BGM` (1 at a time), `PLAYER_SFX` (15) | the same |
| All waves played once | 105 s: effects 78 s, music instruments 27 s | 23 s |

Both are in NitroFS, not in the VFS.

**`sound_dataNetwork.sdat` is never loaded** by the main program: no code names it, and `loadArchiveFromMemory`
(`src/sound/sound_system.cpp:293`) has no caller. It is the reduced set (Stadium only, shorter skids) of **Download
Play**: `download.srl` and `downloadus.srl` each carry a byte-identical copy inside their program, which names it
`audio/sound_data.sdat` **(ROM)**. List the loose file as "the Download Play sound set; this copy is not used".

### 1.2 Music (ROM)

| Sequence | Plays | Beats per minute | Length of one pass | Loops back to | Notes |
|---|---|---|---|---|---|
| `SEQARC_FrontendMusic` | in the menus | 122 | 110 s | the start | 2 287 |
| `SEQARC_StadiumMusic` | Stadium races | 132 | 124 s | 7.3 s | 3 078 |
| `SEQARC_DesertMusic` | Desert races | 124 | 124 s | the start | 2 323 |
| `SEQARC_RallyMusic` | Rally races | 112 | 121 s | 1.1 s | 2 955 |

About 8 minutes in all. Lengths are nominal (48 ticks per beat). Despite their names, these four are plain sequences,
not sequence archives.

### 1.3 Effects (ROM)

| Archive | Effects | Seconds |
|---|---|---|
| `DRIVING` | `COUNTDOWN_1`, `COUNTDOWN_2`, `SKID_TARMAC` (loop), `SKID_DIRT` (loop), `COLLISION_METAL_1` to `_3`, `COLLISION_WOOD_1` | 0.6-5.3 |
| `MENU_BASIC`, `MENU` | `MENU_MOVE`, `MENU_SELECT`, `MENU_BACK`; `MENU_ERROR`, `MENU_SLIDE`, `MENU_KEYPRESS` | 0.2-0.5 |
| `EDITOR` | `EDITOR_STAMP`, `EDITOR_DELETE`, `EDITOR_ROTATE`, `EDITOR_PIECE_SELECT` | 0.1-0.4 |
| `STADIUM`, `DESERT`, `RALLY` | `CHECKPOINT`, `LAP`, `SPEEDBOOST` each | 0.4-1.2 |
| `CAR_STADIUM`, `CAR_DESERT`, `CAR_RALLY` | `CAR_IDLE`, `CAR_LOW`, `CAR_MED` each (loops) | 0.3-1.3 |
| `HORN_00` to `HORN_07` | `HORN` each | 0.4-2.2 |
| `AMB_STADIUM`, `AMB_DESERT`, `AMB_RALLY` | `AMBIENT` each (loops) | 12.0 |

All archive names start with `SEQARC_`. The same effect name exists in several archives; which one plays depends on
what is loaded.

**Never played by the main program:** `LAP` (all three) and `EDITOR_PIECE_SELECT`. The name table holds them
(`SoundEffectNames`, `src/sound/sound_effect_names.cpp:32,34`), but no code reads those two fields, the names occur
nowhere else in the program, and no Lua chunk has them **(ROM)**. Mark these 4 of the 47 recordings "not used by the
game".

## 2. How the game picks sounds

- **By name.** `loadArchive` reads the archive's own names into lists (`sound_system.cpp:261-291`), and `play` looks a
  name up among the loaded effects (`:477`). Names are compared without regard to case.
- **By situation** (`src/sound/audio_manager.cpp`): menus load `MENU_BASIC` and `MENU` (`audioManagerLoadMenuSounds`,
  `:328`); the editor adds `EDITOR` (`:356`); a race loads `MENU_BASIC`, `DRIVING`, the environment's archive, one
  horn, the environment's music, and `SEQARC_CAR_<car>` (`audioManagerLoadRaceSounds`, `:385-495`). The track editor is
  mode 6 of the race setup (`src/overlay3/race_starter.cpp:121-123`), for which `InGameMode::enter` passes 3-5 for the
  environment (`src/core/in_game_mode.cpp:253-267`): this loads `EDITOR`, `MENU` and, if the profile's `ambient` is set,
  the environment's ambience, which then plays **instead of music all through the editor and its test drive** (`:441-457`).
- **Puzzles** are played with the editor's tools but are not mode 6, so by the code neither `EDITOR` nor `MENU` is loaded and
  `EDITOR_STAMP`, `EDITOR_DELETE` and `EDITOR_ROTATE` are not found. Read from code, not heard.
- **Crashes.** `LocalPlayer::update` picks one of the four `COLLISION_*` at random, whatever the car hits
  (`src/car/local_player_update.cpp:133`): "metal" and "wood" say nothing about the obstacle. Driving against the edge of
  the world always plays `COLLISION_METAL_1` (`:121-125`; `carAudioPlayBoundsHit`, `src/overlay2/ov002_car_audio.cpp:860`).
  In the editor `COLLISION_WOOD_1` means that a block has no room to turn (`src/editor/track_editor.cpp:1495-1497`).
- **Skids.** `SKID_TARMAC` is for a rear wheel on surface 0, `SKID_DIRT` for one on **any other surface**, not only dirt; both
  can sound together (`src/car/local_player_update.cpp:108-114`).
- **`MENU_SLIDE`** plays in one place only: when a secret code is entered as a name (`NameEntryScreen::checkName`,
  `src/overlay3/name_entry.cpp:317-320`).
- **`EDITOR_STAMP`** is also the sound of undo and redo (`TrackEditor::onUndo`, `onRedo`,
  `src/editor/track_editor.cpp:1863,1879`).
- **Horn** = skin number modulo 8 (`InGameMode::enter`, `src/core/in_game_mode.cpp:253`; [cars.md](cars.md) 4.1). A
  car page can therefore offer "play this skin's horn".
- **Engine.** The player's car plays `CAR_IDLE`, `CAR_LOW` and `CAR_MED` together. `Scripts/config/caraudio` gives
  each a volume and a range of rpm in which it fades in, holds and fades out, per gear (`carAudioLoadParams`,
  `src/overlay2/ov002_car_audio.cpp:208-312`; [cars.md](cars.md) 5.7), and `carAudioUpdateEngine` (`:652`) sets volume
  and pitch each frame.
- **Sound mode.** Stereo, surround and headphones are effects applied by the library to the final output
  (`setSoundMode`, `sound_system.cpp:214`). The samples themselves are mono.
- **Track objects.** A track could place a looping sound in the world: the `SoundSource` handler reads `Sample` and
  `MinDistance` (`SoundSourceHandler::create`, `src/overlay2/ov002_sound_source_handler.cpp:42-51`). **(ROM)** None of
  the 135 built-in tracks or 28 scripts contains the word, so it is never used.
- `playStream` and `playWave` exist, but no screen or race code plays anything through them.

### 2.1 As stored, or changed while playing

| Effects | Played through | What the game changes |
|---|---|---|
| `MENU_*`, `EDITOR_STAMP`, `EDITOR_DELETE`, `EDITOR_ROTATE`, `COUNTDOWN_*`, `CHECKPOINT`, `SPEEDBOOST`, `AMBIENT`; `COLLISION_WOOD_1` in the editor (`src/editor/track_editor.cpp:1497`) | `SoundSystem::play`, `sound_system.cpp:477` | nothing |
| Player's engine: `CAR_IDLE`, `CAR_LOW`, `CAR_MED` | the world | every frame: volume by rpm, and pitch raised with that volume by up to about 6 semitones, without Doppler (`carAudioUpdateEngine`, `ov002_car_audio.cpp:677-712`) |
| Nearest other car: `CAR_IDLE`, `CAR_MED` | the world | every frame: volume by driving or idling, pitch by speed and Doppler (`carAudioUpdateCar`, `:728-789`) |
| `SKID_TARMAC`, `SKID_DIRT` | the world | volume fades in and out in steps of 18; dirt reaches only a quarter of the volume setting (`carAudioUpdateSkids`, `:556-606`) |
| `COLLISION_*` | the world | volume by speed and angle, at least 32 of 127 (`carAudioPlayCollision`, `:820-856`). A pitch is requested too, but before the sound has started, so by the code it has no effect (`WorldSounds::setPitch`, `src/sound/world_sounds.cpp:548-557`; `startAudible`, `:322-337`) |
| `HORN` | the world, at the player's own car only | nothing of its own (`carAudioPlayHorn`, `:881-892`) |

"The world" (`WorldSounds::updateVolumes` and `startAudible`, `world_sounds.cpp:230-362`) sets **volume and pan of
every such sound each frame** from its position relative to the camera: it gets quieter between 5 and 100 u, where it
falls silent, and also depends on the direction. At most 8 play at once. So none of the last five rows sounds in a
race exactly as recorded.

Every sound also passes through the game's volume setting, which turns the full 127 into **126** (`setVolume`,
`applyVolume`, `sound_system.cpp:685-733`): about 0.1 dB, which nobody can hear. Ignore it, but do not claim "full
volume".

## 3. What a browser can play, and how exactly

| Part | Needs | Accuracy |
|---|---|---|
| **47 effects** | ADPCM decoder (4.3), a sample rate, a loop point | **The exact recording as stored.** As heard in the game only for the first row of 2.1. The browser resamples to its own rate, so the output differs slightly from the DS's, which repeats samples without smoothing |
| 99 instrument samples | the same | the same; of interest only to the curious |
| **4 pieces of music** | a sequencer for 14 kinds of command, up to 16 voices, pitch and volume tables, release | notes, order, loops and instruments right; pitch and loudness of a steady note can be checked; timing and fading close, **not provable** |
| Engine sound by rpm | effects + `caraudio` + car physics | possible, but it belongs to a driving simulation, not to a viewer |

**Why nothing needs synthesising (ROM).** All 47 sequences consist of the same four commands: choose instrument, one note,
priority, end. The note is 60, which is also every instrument's root note, so nothing is transposed. Velocity, volume,
attack, decay and sustain are all at their maximum (127) and pan is centred (64). The note has length 0, which means
"until the sample ends", or for ever if it loops. Nothing is left to synthesise.

**Why the music would only be "very close".** The four sequences use a small, simple set of commands (4.5): no
vibrato, slides, random values or variables. All instruments are recordings; the DS's square-wave and noise generators
are not used. So the synthesiser is modest. Part of Nintendo's driver is available as a reference:

- **Loudness:** `SND_CalcChannelVolume` and both decibel tables are in the game's ARM9 program
  (`src/vendor/NitroSDK/src/snd/common/src/snd_util.c:332-385,473`), so the oracle can check them.
- **Pitch:** `SND_CalcTimer` and its table are in the vendored SDK source (the same file, `:137,402`), which the oracle
  can build.
- **Missing:** the sequencer (`SND_SeqMain`) and the envelope (`SND_ExChannelMain`). The source only calls them
  (`snd_main.c:452-453`); the ROM has them only as an ARM7 program.

So the length of a tick, the order of events within it and the fading of released notes rest on public descriptions
from reverse engineering, and could only be tested by ear or against an emulator's recording
([verification.md](../verification.md), L3).

A hint for comparison: this is what existing DS music players do, and their results are generally accepted as
faithful. If music is added, call it "re-created from the game's note data".

## 4. Layout of the recommended part

### 4.1 Archive

Header (0x40 bytes): `SDAT`, byte order mark u16, version u16 (0x0100), file size u32, header size u16, block count
u16 (4), then offset and size (u32 each) of `SYMB`, `INFO`, `FAT ` and `FILE`; the rest is 0. Each block starts with
its name and size (4 + 4). **(ROM)** The `SYMB` block's own size counts its padding to 4 bytes, the one in the header
does not (2392 and 2391 in the game's archive); the other three agree.

| Block | After the first 8 bytes |
|---|---|
| `SYMB` | 8 offsets u32 (from the block's start) to name lists, in the order: sequences, sequence archives, banks, wave archives, players, groups, stream players, streams. A list is a count u32 and one name offset each. Sequence archives have **two** offsets each: the name, and a list of its effects' names. Names end with NUL; offset 0 = no name |
| `INFO` | 8 offsets in the same order to lists of record offsets; 0 = unused number |
| `FAT ` | count u32, then 16 bytes per file: offset u32 (from the start of the archive), size u32, 8 zero bytes |
| `FILE` | count u32, then the files |

| `INFO` record | Fields |
|---|---|
| Sequence (12 bytes) | file u32, bank u16, volume, channel priority, player priority, player (u8 each), u16 0 |
| Sequence archive (4) | file u32 |
| Bank (12) | file u32, four wave archive numbers u16 (0xFFFF = none) |
| Wave archive (4) | file number in the low 24 bits, flags in the high 8 |
| Player (8) | most sequences at once u8, u8, channel mask u16, heap size u32 |

Files inside the archive have the same kind of 16-byte header as the 2D formats ([graphics-2d.md](graphics-2d.md) 2.1)
and one `DATA` block at 0x10. **Their own size field can be up to 28 bytes smaller than the size in `FAT `**, which
includes padding **(ROM)**.

### 4.2 From an effect's name to its sample

1. Find the archive and the effect's position in it by name (`SYMB`).
2. **Sequence archive** (`SSAR`): at 0x18 the offset of the note data u32 and the number of effects u32; from 0x20, 12
   bytes per effect: offset u32 into the note data (0xFFFFFFFF = unused), bank u16, volume, channel priority, player
   priority, player (u8 each), u16 0 (read the same way by `loadSeqArc`, `sound_system.cpp:365-399`).
3. **Commands**, always in this order, 8 bytes in all: `0x81` + instrument number; note, velocity, length; `0xC6` +
   priority; `0xFF`. A decoder should accept exactly these four and report anything else as "needs a synthesiser".
4. **Bank** (`SBNK`): instrument count u32 at 0x38, then per instrument a u32: type in the low 8 bits, offset from the
   start of the file in the high 24. **(ROM)** Every instrument is **type 1**, one recorded sample, 10 bytes: wave
   number u16, which of the bank's four wave archives u16, root note, attack, decay, sustain, release, pan (u8 each).
5. **Wave archive** (`SWAR`): 32 reserved bytes at 0x18, wave count u32 at 0x38, then a u32 offset per wave from the
   start of the file.

**(ROM)** Every bank uses one wave archive, the one with its own number.

### 4.3 Wave

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | format: 0 = PCM8, 1 = PCM16, 2 = IMA-ADPCM. **(ROM)** always 2 |
| 1 | 1 | loop: 0 or 1 |
| 2 | 2 | sample rate in Hz, **modulo 65536** |
| 4 | 2 | timer |
| 6 | 2 | loop start, in 4-byte words |
| 8 | 4 | length after the loop start, in 4-byte words |
| 12 | (loop start + length) x 4 | data |

**Use the timer, not the rate:** true rate = 16 756 991 / timer Hz. 46 of the 146 waves (all of them music
instruments) have a rate above 65 535 that does not fit the field: a stored 1 368 means 66 904 Hz. In every wave the
timer is 16 756 991 / true rate, rounded down **(ROM)**.

**IMA-ADPCM** (GBATEK). The first word is a header: starting sample s16, starting table index u16 (0-88). Each further
byte is two samples, **low nibble first**. For a nibble *n* with step *s* from the standard 89-entry table:

- difference = s/8, plus s/4 if bit 0, plus s/2 if bit 1, plus s if bit 2 (each division rounded down);
- bit 3 set: subtract it, but not below -0x7FFF; else add it, but not above +0x7FFF;
- the index then moves by -1, -1, -1, -1, 2, 4, 6, 8 for *n* & 7, and stays within 0-88.

Samples = words x 8 - 8. Loop start in samples = loop start x 8 - 8. A loop repeats the decoded samples from there to
the end; the hardware restores the decoder's state at the loop start, so decoding once is enough.

### 4.4 Census (ROM)

- **Every byte of both archives belongs to a field or is padding.** Padding is zero, except that each sequence archive
  and each sequence has one extra `0xFF` after its last command.
- 146 waves decode to 3 011 568 samples; 45 to 671 560 in the network archive. No starting index is above 88. Every
  looping wave has a loop start above 0 (in words; the first word of a wave is the decoder's starting state).
- 14 of the 47 effects loop: 2 skids, 9 engine sounds, 3 ambiences. All 14 repeat from their first sample.
- True rates of the effects: about 11 kHz (countdown, skids, crashes, one menu click), 16 kHz (Stadium ambience), 44
  kHz (horn 0), 22 kHz (all others). `STADIUM`, `DESERT` and `RALLY` have their own checkpoint, lap and boost samples.
- The code names every archive and all four pieces of music; the unused effects are in 1.3.

### 4.5 If music is added later

A sequence (`SSEQ`) has its data offset at 0x18. The commands that occur, and nothing else **(ROM)**: note, rest,
instrument, open track, jump, call, return, tempo, pan, volume, pitch bend and its range, note-wait mode, and the list
of tracks. Each piece has 8 tracks and at most 8 notes sounding at once, not counting releases. All notes except 75 in
the Desert piece are transposed from the root note, so the pitch table matters. Attack, decay and sustain are at
maximum; release is 123 for all 99 music instruments.

## 5. What a viewer can show

- **Effects:** a list by group with friendly names ("Horn 3", "Stadium: checkpoint"), a waveform, play and loop
  buttons, and "save as WAV" from the user's own ROM. Car sounds carry the label of section 0, unused ones their mark.
- **Links:** the horn on each skin's page, the three engine samples on each car's page.
- **Music:** titles, lengths and tempo, with "not playable yet".
- Start sounds only on a click: browsers block sound before the first one, and nobody likes surprises.

## 6. Open questions

1. **Smoothing.** Browsers smooth when resampling; the DS does not, which adds a little brightness. *Default: the
   browser's smoothing; raw samples in the WAV.*
2. **Music through an outside library.** *Default: no. If wanted, write a small sequencer for the commands in 4.5 and
   compare with an emulator recording.*

Settled:

- **Sound in M7:** the effects (4.1-4.3), not the music.
- **Stopping an effect:** at once, without fading. `SoundSystem::stop` silences the channels directly
  (`sound_system.cpp:576-587`), so the instruments' release of 255 never matters. A stop within 8 frames of the start
  waits until the 8 frames are over (`:567-570,852`).
- **Who uses `sound_dataNetwork.sdat`:** Download Play, from its own copy (1.1).

## 7. Checks for Phase B

- **Corpus (L1):** all bytes accounted for; every statement marked (ROM) in 3 and 4; each of the 47 effects has the
  four-command form and reaches exactly one wave; timer = 16 756 991 / true rate.
- **Against the game's code (L2):** `loadSeqArc`'s reading of a sequence archive (offset, bank) and the name lookup.
  The ADPCM step has **no counterpart in the game's code**, because the sound hardware does it: test it against a
  second, independent decoder and hand-made samples, and say so.
- **By ear (L3):** against melonDS, a menu click, the countdown and the ambience, which must sound the same. For a horn,
  an engine loop and a skid check only that the recording is right and the loop has no click.
- **Robustness:** bound all counts and offsets by the block or file size; reject a timer of 0, an unknown format, a
  starting index above 88, and a loop start past the end.
