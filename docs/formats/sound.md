# Sound: `sound_data.sdat`

How the race's sounds are mixed, number by number: [race-sound.md](race-sound.md). This page is about the recordings and the music.

Status: spec for M7, written 2026-12-22 from the decompilation and checked on the supported ROM with a scratch decoder;
spec gate passed with fixes (applied 2026-12-22). The music (5) was added on 2026-12-24. Both are implemented in `tmds-core`
(`sound`) and `tmds sounds`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the
anchor; line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`). Multi-byte values are little-endian.

The game passes the whole archive to NitroSystem's sound library, and the notes are played by Nintendo's driver on the
second processor (ARM7). The decompilation has only parts of that driver as source; the rest is in the ROM as machine code, and was read
there (5). The layout below follows public documentation: **GBATEK** ("DS Sound", IMA-ADPCM) and the community's SDAT, SSEQ and SBNK
write-ups. All of it was checked on the bytes.

## 0. What there is to play

- **47 effects** (engines, horns, skids, crashes, menu clicks, ambience): each is stored as one recorded sample with
  nothing else to apply. A browser can play **the exact recording as stored**, sample for sample, with a small decoder.
  That is also what the game plays for menu, editor and signal sounds. In a race it changes the volume, pan and
  sometimes the pitch of the car sounds all the time (2.1); label those "the recording, not as heard in a race".
- **4 pieces of music**: note data for 8 tracks, played on short recorded instruments by a small synthesiser (5). What it does
  with the notes is compared with the driver's own code and with recordings of the original game in an emulator (5.8).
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
- **At the finish of a puzzle all sounds of the car fade away** (`carAudioFadeOut(30)`, `src/race/puzzle_test_drive.cpp:130`): what they are capped at falls by 4 of 127 in each update, so nothing is left after 32. After a race they go on
  until its end. Read from code, not compared with a log of the running game; `heard.rs` does the same.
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
- **Sound mode.** Stereo (as a new profile has it), surround and headphones are effects applied by the library to the final output
  (`setSoundMode`, `sound_system.cpp:214`). The samples themselves are mono. All three take two channels away from the music (5.4).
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
| **4 pieces of music** | the driver's sequencer and channels, and the hardware's mixer (5) | **every note, pitch, volume, pan and moment as the game's driver sets them**; what the hardware makes of that follows GBATEK (5.8) |
| Engine sound by rpm | effects + `caraudio` + car physics | possible, but it belongs to a driving simulation, not to a viewer |

**Why nothing needs synthesising (ROM).** All 47 sequences consist of the same four commands: choose instrument, one note,
priority, end. The note is 60, which is also every instrument's root note, so nothing is transposed. Velocity, volume,
attack, decay and sustain are all at their maximum (127) and pan is centred (64). The note has length 0, which means
"until the sample ends", or for ever if it loops. Nothing is left to synthesise.

## 4. Layout of the archive and the effects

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

## 5. Music

Read from the ROM's ARM7 program, whose addresses are given as `0x037Fxxxx` and `0x0380xxxx`, and from the SDK's source and headers where the
decompilation has them (`src/vendor/NitroSDK/.../snd/common`). The names of the machine code's functions are the SDK's.

### 5.1 Notes (`SSEQ`)

The data begins at the offset at 0x18 of the file. First comes `0xFE` with a u16, a bit for each track that may be opened; then the first
track's commands. Places are u24, counted from the beginning of the data. A *long* number has 7 bits in each byte, the highest first, and the
eighth bit says that another byte follows.

**All commands that the four pieces have, and nothing else (ROM):**

| Command | Then | What it does | Frontend | Stadium | Desert | Rally |
|---|---|---|---|---|---|---|
| `0x00` to `0x7F` | velocity u8, length long | plays this note; 60 is the C in the middle | 579 | 774 | 587 | 960 |
| `0x80` | ticks, long | rests | 3461 | 1970 | 5101 | 3352 |
| `0x81` | number, long | instrument of the bank | 439 | 357 | 120 | 498 |
| `0x93` | track u8, place | opens a track there | 7 | 7 | 7 | 7 |
| `0x94` | place | jumps; once in each track, at its end | 8 | 8 | 8 | 8 |
| `0x95` | place | calls; up to 3 inside of each other | 303 | 363 | 374 | 340 |
| `0xFD` | | returns | 53 | 58 | 60 | 77 |
| `0xC0` | u8 | pan, 0 to 127; 64 is the middle | 1207 | 277 | 1580 | 1396 |
| `0xC1` | u8 | volume, 0 to 127 | 1961 | 1135 | 2608 | 730 |
| `0xC4` | s8 | pitch bend | 933 | 218 | 1338 | 957 |
| `0xC5` | u8 | its range, in semitones; always 24, and 2 where it is not set | 2 | 8 | 0 | 8 |
| `0xC7` | u8 | whether a note is its own rest; always 0, once in each track | 8 | 8 | 8 | 8 |
| `0xE1` | u16 | tempo; once in each piece | 1 | 1 | 1 | 1 |

The numbers count commands as they are written. What is called is played many times, so a pass has 2 287 to 3 078 notes (1.2).

**Not in the game's music:** ties, portamento, sweep, modulation, envelopes set by a track, a second or a main volume, transposing, priority,
counted loops, mute, variables, conditions, random values, notes without a length, and the end of a track: all tracks go on for ever. The
reader refuses each of these by name and place. It also refuses what it could only play wrongly or not at all: commands that lie over each other,
instruments that are not there, a circle without a rest, and pieces that never come back to where they were.

### 5.2 Instruments

All 99 instruments of the four banks are of type 1 (4.2): one recording each. **There are no key splits, no drum sets, no square waves and no
noise (ROM).** Attack, decay and sustain are 127, release is 123, pan 64, and every recording is meant for note 60. The reader takes any
release, pan and note, and refuses another attack, decay or sustain. Some recordings repeat, the others end by themselves.

### 5.3 Time

The driver's thread works once in **0xAA8 ticks of the system's clock** (`SND_PROC_INTERVAL`), which are 174 592 of the processor's 33 513 982 per second:
**191.96 periods a second**, or 170.5 samples of the mixer. In each period, in this order (`SndThread`, `snd_main.c`):

1. The registers of the sound channels get what the period before has decided (`SND_UpdateExChannel`, `0x037FF18C`). So everything is heard one period late.
2. The notes go on (`SND_SeqMain`, `0x037FFF20`). A counter that begins at 240 loses 240 for each tick, as long as it has them; then the tempo is added
   to it. A quarter note has 48 ticks, so a tempo of 120 gives 119.97 beats per minute.
3. In each tick the open tracks have their turn in the order of their numbers (`0x03800CBC`): their notes lose a tick of their length, then their rest does,
   and when that is over, commands are carried out up to the next rest.
4. After the ticks each track hands volume, pan and bend to its notes (`0x03800B64`), and a note without any ticks left begins to fade.
5. Every channel works out its volume, timer and pan for the next period (`SND_ExChannelMain`, `0x037FF378`).

### 5.4 Which channel a note gets

The music's player may only use **channels 0 to 7** (`INFO`, 4.1); the effects' has 8 to 15. So neither ever takes a channel from the other. **And in a race the music has only six
of its eight: 0, 2, 4, 5, 6 and 7.** The game starts NitroSystem's output effect there, whatever the sound mode (`InGameMode::enter`, `src/core/in_game_mode.cpp:269`;
`setSoundMode`, `sound_system.cpp:230`). That records the sum of all channels and plays it through 1 and 3, which it locks first (`NNSi_SndCaptureStart`). In the menus the music has
all eight after the console has been switched on, and six after the first race. Ours has eight for the menus' piece and six for the three others.

For a new note the channels are looked at in the order 4, 5, 6, 7, 2, 0, 3, 1 (`SND_AllocExChannel`, `0x037FF91C`): the one with the lowest
priority is taken, and among equals the quietest one, the first of them. A free channel has priority 0, a fading note 1, a sounding one 128 (64 of the piece and 64 of
the track). As all notes are equal, one more takes the quietest of the others away. Two thirds of all notes in the Stadium piece begin on a channel on which another one still sounds or
fades.

A free channel counts as quiet as it was when its sound was stopped, or as silent, if that came to its end. So the first notes of a piece depend on what was heard before. Ours begins with
channels in which nothing has ever been.

### 5.5 Volume, pitch and pan

| | |
|---|---|
| Decibels | in tenths. A volume *v* of 0 to 127 counts as `400 log10(v / 127)`, rounded, but at least -722; 0 is silence (`SNDi_DecibelSquareTable`) |
| Volume of a note | the sum of: velocity, the track's volume, the envelope, and the game's volume. The game sets 126 of 127 (2.1) with `NNS_SndPlayerSetTrackVolume`, which counts singly: -1 |
| Envelope | silence at first, 0 from the first period on; that is what an attack of 127 does. When a note fades, each period takes `0x1E00 / (126 - release)` 128ths of a tenth away: 2 dB for a release of 123, so it is gone after 37 periods, 0.19 s. At -723 the channel is stopped |
| The register's volume | a factor and a divider of 1, 2, 4 or 16, from 0, -6, -12 and -24 dB on. The factor is `128 x 10^(dB / 20) x divider`, rounded; as the hardware takes 127 for 128, 127 becomes 126 and 128 becomes 127 (`SND_CalcChannelVolume`) |
| Pitch | in 64ths of a semitone: `(note - 60) x 64 + bend x range x 64 / 128`, rounded down |
| Timer | the recording's timer, longer by `2^(-pitch / 768)`: a table of 768 steps of `65536 x (2^(i / 768) - 1)`, rounded, then shifts, all rounded down; 16 to 65535 (`SND_CalcTimer`) |
| Pan | the track's plus the instrument's, less 64, within 0 to 127 |

A fading note keeps the volume, bend and pan it had. The code works the tables out by these formulas; they have been compared with the driver's, entry by entry.

### 5.6 What the hardware makes of it

After GBATEK, and the same as an emulator, sample for sample (5.8).

- **Channels.** A sample of a recording lasts *timer* ticks of a clock of 16 756 991 Hz and is held until the next one. A recording in ADPCM begins 11 of its
  samples after its start bit: 3, and 8 for the header. One that does not repeat clears its busy bit when its last sample is over, and by that the driver knows
  that the channel is free. A new timer counts from the next sample on.
- **When the driver looks at that bit: estimated.** It does so after it has read the notes, 5 to 9 samples of the mixer after it has written the registers, and not always equally late. We take 8. If a
  recording ends in just these samples, the next note can get another channel than in the game (5.8).
- **Mixer.** One sample in 512 ticks, 32 728.5 per second. Each channel's sample is divided and multiplied by its volume, shared between left and right in a straight line
  (`128 - pan` and `pan`, with 127 for 128), and cut to 8 bits after the point.
- **What is too loud is cut off** at 16 bits. **That is the DS's, not ours.** In the emulator's recordings of the music alone, one pass and three seconds more, it happens on one side or both in 2116 of the
  Stadium's 3.9 million samples (0.054 %), in 891 of the Desert's (0.021 %), 139 of the Rally's (0.003 %) and 172 of the menus' (0.005 %), and ours are the same ones. The sum is up to 4 dB too loud. In a race the DS cuts off the sum of music and effects. In the
  Sounds view and in saved files we cut off as it does. A race of ours adds the music before anything is cut off, and bends what is too loud instead ([race-sound.md](race-sound.md) 7).
- **The output effect** (5.4) plays all of it about 1025 samples later, 31 ms. In the mode "Stereo" it changes nothing else (measured). We leave the delay out.
- The DS gives its loudspeakers 10 bits of that. We keep 16.

### 5.7 When the game plays it

| Piece | When | Code |
|---|---|---|
| `SEQARC_FrontendMusic` | in every menu; it goes on from one to the next | `FrontEndScreen::enter`, `src/overlay3/front_end_screen.cpp:102`; `musicTrack` is 1 for all of them |
| `SEQARC_StadiumMusic`, `SEQARC_DesertMusic`, `SEQARC_RallyMusic` | on a track of that environment, in all modes but the track editor | `audioManagerLoadRaceSounds`, `src/sound/audio_manager.cpp:459-473` |

**While driving there is music**, then. It begins from its beginning while the track is loaded, before the countdown, and is not touched by a restart (`carAudioReset` stops only the car's sounds),
by the pause menu (nothing in the program calls `pauseAll`), by the finish or by the replay after it. If one race follows on another without a menu between them, the music goes on into the next track:
what is loaded stays loaded (`audioManagerLoadRaceSounds` and `audioManagerUnloadSounds`, `:386` and `:499`). Ours goes on into another track of the same environment, too, as long as the sound device is open; another
environment has its own piece, from the beginning. It stops when the race is left for a menu. The profile has a
switch for the music of the menus and one for that of the races (`menuMusic`, `raceMusic`, `src/io/profile.cpp:57-59`), both on at first.

### 5.8 How sure this is

- **All but 2 of 10 651 notes are where the original game has them.** All four pieces were recorded in an emulator, melonDS, from the first note through one pass and three seconds more, with every write to the sound registers. The
  same are: the moment (at most 5 samples of the mixer apart, 0.15 ms), the recording, its timer, volume and pan.
- **626 of them are on another channel,** 625 in the Stadium piece and one in the menus'. Then another old note may be cut off for a new one, and the 2 are missing because another one takes their place at once. The reason is **17 places,** 16 in the Stadium
  piece and one in the menus', at which a recording ends in the very samples in which the driver looks for a free channel (5.6). melonDS decides otherwise there than ours. It does not always decide in the same way itself: the same bar of the music, which comes
  again and again, has both in one recording. **A real DS may decide otherwise again, and in other places:** in all there are 439 such close cases, in which a recording ends within 3 samples of a look.
- **If ours decides as melonDS did in these 17 places, there is no difference:** not in a note, not in a register of any sounding channel in any period, and the same channels sound and are silent in every sample, but for the 5 by which the writes can be late.
- **The driver:** the same as the game's own machine code, given the same start and the same moments at which recordings end: in the four pieces, with eight and with six channels, and in 60 made-up ones with everything the reader takes: 8 and 16 bits as well as
  ADPCM, all sixteen channels, other priorities, any bend, three calls inside of each other, tracks that open later. Numbers in [oracle.md](../oracle.md), "The music".
- **The hardware:** the same as in the emulator. Led by the recorded writes, our channels and mixer make each of the 15.8 million recorded samples, on both sides, to the last bit. **Nobody has compared it with a real DS.**
  Two more recordings, 2:20 of the Stadium and 2:10 of the menus, are the same as well: 8.8 million samples (tried by hand, not in a test).
- **When the busy bit is cleared does not decide the 17 places.** Those two recordings also say when melonDS clears it: in all 2896 cases in the same sample of the mixer as ours. If ours clears it one sample of the recording later, which
  a real DS may do, 0 to 2 samples of the mixer, the same 17 places are left, and the same 626 notes on another channel. What differs is when the driver looks. No moment from 5 to 9 samples fits all of them: the best one, 6, leaves 13 places.
- **Not modelled:** the driver's thread is also woken between two periods when the ARM9 has sent it something. It then writes the registers early, but no note goes on (`SndThread`, `snd_main.c:430`). No trace of it is in the recordings.
- **Not the same:** the start of a piece after another one (5.4), the output effect's delay, and the modes "surround" and "headphones" (2): ours is the plain mix.
- **Ours:** fitting it to the rate of the computer's sound device, with a curve through four samples, and the fade at the end of a saved file.

## 6. What a viewer can show

- **Effects:** a list by group with friendly names ("Horn 3", "Stadium: checkpoint"), a waveform, play and loop
  buttons, and "save as WAV" from the user's own ROM. Car sounds carry the label of section 0, unused ones their mark.
- **Links:** the horn on each skin's page, the three engine samples on each car's page.
- **Music:** play, pause, where it is and where it goes back to, and "save as WAV".
- Start sounds only on a click: browsers block sound before the first one, and nobody likes surprises.

## 7. Open questions

1. **Smoothing.** Browsers smooth when resampling; the DS does not, which adds a little brightness. *Default: the
   browser's smoothing; raw samples in the WAV.*
Settled:

- **Music:** a synthesiser of our own for just the commands in 5.1, not an outside library.
- **Stopping an effect:** at once, without fading. `SoundSystem::stop` silences the channels directly
  (`sound_system.cpp:576-587`), so the instruments' release of 255 never matters. A stop within 8 frames of the start
  waits until the 8 frames are over (`:567-570,852`).
- **Who uses `sound_dataNetwork.sdat`:** Download Play, from its own copy (1.1).

## 8. Checks for Phase B

- **Corpus (L1):** all bytes accounted for; every statement marked (ROM) in 3 and 4; each of the 47 effects has the
  four-command form and reaches exactly one wave; timer = 16 756 991 / true rate.
- **Against the game's code (L2):** `loadSeqArc`'s reading of a sequence archive (offset, bank) and the name lookup.
  The ADPCM step has **no counterpart in the game's code**, because the sound hardware does it: test it against a
  second, independent decoder and hand-made samples, and say so.
- **Music:** 5.8; the lengths and loops of 1.2 (`sound_corpus.rs`); every command that is refused, and notes of any bytes (`sound_robustness.rs`).
- **By ear (L3):** against melonDS, a menu click, the countdown and the ambience, which must sound the same. For a horn,
  an engine loop and a skid check only that the recording is right and the loop has no click.
- **Robustness:** bound all counts and offsets by the block or file size; reject a timer of 0, an unknown format, a
  starting index above 88, and a loop start past the end.
