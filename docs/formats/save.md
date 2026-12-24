# Save files: finding and checking the custom tracks

Status: spec for M8, written 2026-12-22 from the decompilation; spec gate passed; read by `tmds_core::save`; the oracle
has run: the game's own code wrote and read the same saves ([../oracle.md](../oracle.md), M8). It specifies what a tool needs to
find and check the 60 track slots, and maps the rest. **Written are only the slots and their list, and only into a new copy**
(`SaveCopy`, 2026-12-24): [../studio/into-the-game.md](../studio/into-the-game.md). It is no base for repairing saves or for changing
anything else in them.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the anchor;
line numbers are as of 2026-12-22 and will drift. **(save)** marks a fact checked on one real save file, whose contents are not
described here. **(inferred)** marks a conclusion.

The contents of a slot, the packed track: [custom-tracks.md](custom-tracks.md).

**A save holds personal data:** profile and player names, records, custom track names. Tools read it locally, send nothing
anywhere, and show only what the visitor asked for (§6).

## 0. Summary for implementers

- 64 KiB, no magic, no version. Ten tables at fixed places, then 60 track slots, each stored twice.
- Two bytes `44 3A` stand at every offset that is a multiple of 0x100 and used by data. **They are not data:** a reader skips
  them.
- Each table and each track ends with a 32-bit check value of the game's own kind (§2.2).
- **The ten check values together identify the file.** No other test is needed, and no guess (§5.2).
- **(save)** An independent reader with the rules of this document found all ten check values and all 13 markers right, at the
  offsets below.

## 1. The image

The chip is an EEPROM of 512 kbit, 0x10000 bytes (`CardBackup::identify(2)`, `src/io/game_card_backup.cpp:151-178`, called at
`src/core/nitro_main.cpp:337`).

| Offset | Length | Contents |
|---|---|---|
| 0x0000 | 0x3F8 | profile 1: `Profile` (0x6B bytes), `ShopLocks` (0x29), `ProfileProgress` (0x364) |
| 0x03F8 | 0x3F8 | profile 2: the same |
| 0x07F0 | 0x3F8 | profile 3: the same |
| 0x0BE8 | 0x51 | `SavedTrackSlots`: the size of each track |
| 0x0C39 | 0xC7 | not used |
| 0x0D00 | 60 × 0x1FC | track slots 0..59, **copy 1**; ends at 0x8410 |
| 0x8410 | 0xF0 | not used |
| 0x8500 | 60 × 0x1FC | track slots 0..59, **copy 2**; ends at 0xFC10 |
| 0xFC10 | 0x3F0 | not used |

The table offsets are not constants in the game: it reads the tables one after another, each starting at the next whole byte
(`SaveTables::load`, `src/io/save_tables_load.cpp:169-198`). Since all fields have fixed widths, the offsets are always these. The
slot offsets are constants (`SavedTracks::readCopy`, `src/io/saved_tracks.cpp:125-154`). Lengths include markers and check values.

Only the tracks have a second copy. The tables have none.

## 2. Framing

One table or one track is a **record**: a bit stream that starts at a byte offset of the image.

### 2.1 Bits and markers

- Bits are taken lowest first within a byte, and a field's first bit is its lowest (`SaveReader::readBits`,
  `save_tables_load.cpp:144-163`).
- **Before a bit is taken at an image offset that is a multiple of 0x100, two bytes are skipped** (`readBlockHeader`, `:115-142`;
  written by `writeByteBits`, `:254-259`). The offset counts from the start of the image, not of the record.
- The two bytes should be the u16 0x3A44. The game only counts how many are right; it goes on either way.
- Skipped bytes are not part of the check value.
- After its last field a record has 32 bits of check value, lowest bit first. The next table starts at the next whole byte.

### 2.2 The check value

A 32-bit register, starting at **1** for each record, with the polynomial **0x04C11DB7** (`SaveReader::init`, `:83-113`;
`src/io/save_tables.h:142-155,186`). For every payload bit, in stream order:

1. shift the register left by one, dropping bit 31;
2. put the payload bit into bit 0;
3. if bit 31 is now set, XOR the polynomial into the register.

The value after the last payload bit must equal the 32 bits that follow. This is **not a standard CRC**: the bit goes in at the
bottom, the test comes after the shift, and nothing is appended or inverted.

- The polynomial has no bit 31, so step 3 leaves that bit set, and the next shift drops it. In effect the register has 31 bits,
  and bit 31 repeats what the others and the last payload bit already say. A chance match is still 1 in 2^32.
- Payload bits of 0 alone never bring the register to 0, so a record of zeros fails. No table passes in an image filled with 0x00
  or with 0xFF (both tried).

## 3. The track slots

### 3.1 The slot table

`SavedTrackSlots` at 0xBE8: 60 numbers of 10 bits, then the check value (`src/io/saved_track_slots.cpp:43-53`). Number s is the
**size in bytes** of the packed track in slot s; **0 means free**.

The game numbers tracks differently from slots: its track n is the n-th slot whose size is not 0 (`savedTrackSlotsFind`,
`:85-99`). After a deletion there can be gaps. A tool should use the slot number, 0..59, throughout.

### 3.2 Reading a slot

For slot s with size n ≠ 0:

1. n must be the size of a packed track: 52 to 496 bytes ([custom-tracks.md](custom-tracks.md) §1.3). The game does not test this;
   above 540 it overruns its buffer (`trackBuffer`, `src/io/save_tables.h:317`).
2. Read a record at `0xD00 + s × 0x1FC`: n bytes of 8 bits, then the check value.
3. If the check fails, read the same at `0x8500 + s × 0x1FC`.
4. Check the content: the size must match the piece count in the header.

The largest record is 0x1F8 bytes (496 + 4 + two markers), over all 120 places and all piece counts. It always fits into a slot.

**Known difference: sizes no track can have.** The game reads a track of any size (`readCopy`, `saved_tracks.cpp:125-154`, takes the
size from the list as it is). tmds-core refuses it: it wants 52 to 496 bytes, and the size its piece count needs. The game never
writes another size: the packer gives the size it has packed (`ov002_track_loader.cpp:251`, `track_editor.cpp:2052-2055`), and a
received track is stored with the size its sender gave (`src/overlay3/send_track_recv.cpp:237`).

### 3.3 Which copy the game trusts

`SavedTracks::readTrack` (`saved_tracks.cpp:106-121`): **copy 1 if its check value is right, else copy 2.** It never compares the
two.

| Copy 1 | Copy 2 | The game |
|---|---|---|
| good | any | uses copy 1; copy 2 is not read |
| bad | good | uses copy 2 and rewrites "copy 1" (`repairCopy`, `:195-210`), not always in the right place: below |
| bad | bad | **marks the slot as free**; the track disappears from the list, and from the save at the next saving |

- **`repairCopy` has a bug:** it writes to the place of track **number** n, not of its slot s (§3.1). `readTrack` keeps the number it
  was called with (`saved_tracks.cpp:113`), and `repairCopy` takes it for a slot (`:200`). Without a free slot before s the two are
  equal. With one, slot s keeps its bad copy 1, and what happens depends on slot n:
  - **Slot n is free:** nothing is lost. The repair is repeated at every start.
  - **Slot n is in use, and its copy 2 is good:** its copy 1 is overwritten. If the two tracks differ in size, its check then fails
    and the game reads its copy 2. **If they have the same size, the wrong track passes** and appears twice, while the right one is
    left only in slot n's copy 2. A tool that finds two good but different copies should therefore say so.
  - **Slot n is in use, and its copy 2 is bad: its track is lost,** though it could be read until then. With another size neither
    copy passes any more, and the game drops the track the next time it reads it. With the same size only the wrong track is left.
  - **A track dropped at the same start is enough to cause this.** `loadHeaders` frees the slot of a track without a good copy and
    counts on without it (`:53-56`, `:117`). Every later track then has a number below its slot, also in a save that had no gaps.
- **Interrupted saving.** The game writes copy 1, then copy 2, then the tables with the new size (`SaveScreen::update`,
  `src/menus/save_screen.cpp:138-142`; `writeTrack`, `saved_tracks.cpp:167-192`). When an existing track is overwritten by one of
  another size and the power fails:
  - after copy 1: copy 1 fails against the old size, copy 2 still holds the old track;
  - **after copy 2, before the size is saved: both copies fail against the old size, and the game drops the track.** The new one
    lies there complete, but nothing says so.
- **If the power fails while a table is being written, the game resets the whole save, not just the track.** `SaveTables::save` writes the
  changed tables over the old ones (`src/io/save_tables_save_check.cpp:24-37`), and tables have no second copy (§1). A table written
  in part has a wrong check value, and at the next start one wrong table resets all ten (`save_tables_load.cpp:212-236`, §5.3).
  - **Every saving or deleting of a track writes the list of tracks.** In the simulation the save is at risk for 77 to 79 bytes of it.
  - **The first track a profile ever saves** also changes its progress table (`ProfileProgress::setTrackSaved`,
    `src/io/profile_progress.cpp:620-625`, called at `track_editor.cpp:2053`). That is 867 bytes more, written before the list. The
    same goes for any other change to that table since the last saving.
  - **Any other saving carries the same risk,** such as the one after a race with a new record
    (`race_result_screens.cpp:794`, `src/menus/menu_screen.cpp:317-319`, `save_screen.cpp:134-137`).
  - The numbers of bytes are the oracle's, whose chip can lose power after any byte. The real chip is written in pages of up to 128
    bytes (NitroSDK, `CARDi_ProgramBackupCore`, `src/vendor/NitroSDK/src/card/common/src/card_spi.c:600-601`, `:743-765`). What a page
    holds when the power fails in the middle of it is not known.

### 3.4 Free slots and deleted tracks

Deleting a track only sets its size to 0 (`savedTrackSlotsClear`, `saved_track_slots.cpp:72-75`). **The track's bytes stay in the
file** until the slot is used again. The visitor believes them deleted: a viewer does not look for them and does not mention
contents.

**The same holds for the rest of a used slot.** Saving writes only as many bytes as the new track needs. Behind a short track, the
end of a longer one that was there before can remain, in both copies. It is not part of any track. A viewer reads nothing past the
check value; a tool that accounts for every byte counts these as "slot remainder" and never prints them.

## 4. The other tables (map only)

Needed to compute the check values: a reader must run over every bit, but need not interpret any. Bit positions are payload bits
within the table, without markers.

**`Profile`**, 803 bits (`src/io/profile.cpp:98-133`). Contains names.

| Bits | Contents |
|---|---|
| 0..23 | language, hand, rumble, screens, three camera choices, sound switches; bit 23: the profile is in use |
| 24..107 | profile name: 4-bit length, 10 characters |
| 108 | flag, meaning not known |
| 109..780 | eight hot-seat player names, coded alike |
| 781..787 | not known |
| 788..799 | car skin per environment, 3 × 4 |
| 800..802 | next time of day |

**`ShopLocks`**, 289 bits (`src/io/shop_locks.cpp:32-44`): 3 × 64 blocks, 48 tracks, 49 skins; 1 = locked.

**`ProfileProgress`**, 6861 bits (`src/io/profile_progress.cpp:92-134`). Personal records.

| Bits | Contents |
|---|---|
| 0..99 | coppers: total, race, platform, puzzle, network; 5 × 20 |
| 100..219 | medal counts for race, puzzle, platform: bronze, silver, gold, author; 12 × 10 |
| 220 | a custom track has been saved |
| 221..380 | play time by mode, 5 × 32 |
| 381..490 | numbers of starts, resets and finishes |
| 491..5710 | 90 races × 58: best time 32, medals 4, finishes 11, not used 11; index as tracks.md §1.3 |
| 5711..6055 | 15 platform tracks × 23: fewest retries 8, medals 4, finishes 11 |
| 6056..6760 | 15 puzzles × 47: best time 32, medals 4, finishes 11 |
| 6761..6860 | network: 3 mode counts, races won, races lost; 5 × 20 |

Custom tracks leave no records here.

## 5. Files a visitor can have

### 5.1 Variants

The behaviour of other programs is from their public sources or, where noted, from forum posts, as of 2026-12-22.

| Variant | How to recognise it | What to do |
|---|---|---|
| **Raw, 0x10000 bytes** (melonDS, cartridge dumps) | the size | use as it is |
| **Raw, larger** (many flash carts always write 512 KiB; medium, forum posts) | size above 0x10000, no footer | use the first 0x10000 bytes. If the rest is not one repeated value, say so |
| **DeSmuME `.dsv`** | the last 16 bytes are the text of its cookie, `\|-DESMUME SAVE-\|` | remove the footer, then as raw |
| **Raw or `.dsv`, smaller** | size below 0x10000 | read missing bytes as 0xFF; needs at least 0xC39 bytes. A slot whose record would run past the end is "the file is cut off", not "damaged" |
| **no$gba** | begins with `NocashGbaBackupMediaSavDataFile`, 0x1A | name it, ask for a raw save |
| **Action Replay `.duc`** | begins with `ARDS000000000001` (an older kind has other marks) | the same |
| Save states, zip files | not raw saves | "not a save file"; no attempt |

**The `.dsv` footer** is 122 bytes (DeSmuME, `desmume/src/mc.cpp`, `readFooter`, `ensure`): 82 characters of explanation
(`|<--Snip above here to create a raw sav ...`), then six u32, then the 16-byte cookie. The numbers: bytes written, padded size,
chip type, address size, chip size, footer version (0). Accept it if the version is 0 and **the padded size equals the file size −
122**.

**Why smaller files are possible:** DeSmuME lets a file grow with the highest address used, to the next chip size it knows.
Without a custom track the game stays below 0x2000, so such a save may have 8 KiB (inferred). It then has no tracks to show, but
it is a good save.

A record that runs past the end of the file can still pass, if all the missing bytes were 0xFF. Its check value decides: such a
record is good. "Cut off" is for one that fails and runs past the end.

The file name's ending proves nothing. Decide by content.

### 5.2 Is it a save of this game?

After §5.1, compute the ten table check values at the offsets of §1:

| Tables that pass | Verdict |
|---|---|
| 10 | **a save of this game**, certainly |
| 1 to 9 | a **damaged** save of this game: one right value at a fixed place is a chance of 1 in 2^32 |
| 0, and **the first 64 KiB** (or all there is) hold one repeated byte, whatever its value | an **empty** save: never used, or cleared by another program |
| 0 otherwise | **not a save of this game**, or damaged beyond use |

No repeated byte passes any table (all 256 tried). The game itself never clears a save: `SaveTables::erase` exists, but nothing
asks for it, and "delete data" only writes default tables.

Do not go by the size, the file name or the markers. Markers alone say little, and the game itself does not insist on them.

A ROM is not needed for any of this. Drawing a track needs the visitor's ROM.

### 5.3 What the game does with a damaged save

`SaveTables::load` (`save_tables_load.cpp:199-244`), then `SaveScreen` (`save_screen.cpp:165-206`):

- **One wrong check value in any table resets all ten**, the list of tracks included. The game then says that the save is damaged
  and, once the visitor goes on, **writes the defaults over it**.
- If also fewer than 40 % of the markers are right, it treats the chip as new and resets without a message.
- In both cases the bytes of the tracks remain, but the game no longer knows them.

So **a visitor with a damaged save should not start the game with it** before making a copy. Say this; it is the most useful thing
a viewer can do here.

## 6. How a viewer treats a save

| Finding | Show | Refuse |
|---|---|---|
| Ten tables good | the list of tracks | |
| Only the slot table good, others damaged | the tracks, with "This save is damaged. The game would reset it. Keep a copy." | |
| **Slot table damaged** | "The list of tracks is damaged", with the same warning | the list: sizes are unknown, and a search would also bring up deleted tracks |
| No track saved | "This save has no custom tracks" | |
| Copy 1 bad, copy 2 good | the track; in the details: "read from the second copy" | |
| Copies good but different | copy 1, as the game does, with "the second copy holds something else" | the other copy's name or contents: it may be a track the visitor deleted or replaced |
| Both copies bad | the slot as "damaged. The game would drop it" | any of its contents, the name included: nothing vouches for them |
| Neither copy good, and the file ends inside or before one of them | the slot as "missing: the file is cut off", with the file's size and the 65 536 bytes it should have | the same |
| Good check value, bad content | the slot with the reason (custom-tracks.md §1.4) | drawing it |
| Wrong marker, good check value | as normal; note it in the details | |
| Empty save, other file | one plain sentence | |

- A new file with other tracks in it is another matter: [into-the-game.md](../studio/into-the-game.md).
- **Never:** write to the file, offer a "repaired" copy, or show profile names, player names, records or statistics. M8 is about
  tracks.
- **What is not recognised is not shown.** A save can come in a wrapping nobody expects: zipped, inside an emulator's state or a
  backup, or as a piece. A viewer that shows the bytes of any unknown file would show all that is in it. Open only what is recognised
  by its contents, and say for the rest what can be opened.
- Open the file for reading only. In the browser it stays on the visitor's machine; say so beside the button.
- Log and report slot numbers and verdicts, never names or bytes.
- **The file's path can contain the visitor's name.** So can its name. Messages, logs and JSON say "the save
  file": "The file cannot be read". (The browser's or system's own file dialog is not ours.)
  A command line parser repeats what it did not expect, so its messages need the same care.
- **A save can be given in the ROM's place.** The message about an unsupported ROM must not quote its header or its SHA-1 then.
- JSON holds names only with an explicit option (custom-tracks.md §4).
- A save may be kept for the next visit, as a copy on the visitor's own device. Then say so at once, say that it holds player names and who can see it, and offer beside it
  not to keep it; whoever forgets it later is rid of all of it ([library.md](../studio/library.md) §4 and §6). Otherwise forget the file when it is
  closed.
- A name for it (the file's own name, if nothing better is known) may be shown to the person who opened it, where they choose between their saves.
  It stays out of logs, messages and titles.

## 7. Test data without a real save

The game's own code can write a complete image at test time, with packed tracks made as in [custom-tracks.md](custom-tracks.md)
§7.

**Host build:** `save_tables_load.cpp`, `save_tables_save_check.cpp`, `saved_tracks.cpp`, `saved_track_slots.cpp`, `profile.cpp`,
`shop_locks.cpp`, `profile_progress.cpp` and `track_info.cpp`, whole where possible. Ours: a `CardBackupBase` over a buffer of
0x10000 bytes, a `Progression` with `cheats` 0, and the few string helpers.

**Procedure:** fill the buffer with 0xFF; `SaveTables::load` (fails, resets, marks all tables as changed, but sets the table
offsets); then per track `storeTrack` and `writeTrack`; then `SaveTables::save`.

What to watch on a 64-bit host:

- `saved_tracks.cpp:15-22` declares `savedTrackSlotsFind`, `...Set` and `...Count` as returning `u32`, but they are defined as
  returning `u8`. The DS compiler clears the upper bits; a host compiler need not. The declarations must be changed for the build.
- The same functions take a `SaveTable*` there and a `SavedTrackSlots*` in their definitions, which C linkage hides.
- `SaveReader` leaves some fields unset until `init`; that is harmless here.

| Check | Proves | Does not prove |
|---|---|---|
| Read a game-written image: all tables and tracks, 0 to 60 of them, every piece count | framing, markers, check value, offsets, sizes | how other programs wrap a save (§5.1) |
| The same with gaps after `deleteTrack` | slot numbers against track numbers | |
| Change one bit anywhere; compare verdicts with `SaveTables::load` and `readTrack` | §3.3, §5.3 | that §6 is friendly |
| Damage copy 1 behind a gap and let the game load it, with slot n free, in use with another size, and in use with the same size | the three outcomes of §3.3, and that a reader copes | |
| Overwrite a track with one of another size and stop after copy 1, and after copy 2 | the interrupted savings of §3.3 | |
| Byte accounting of the whole image (L1) | every byte is a table, a marker, a track, a slot remainder or unused | |
| The check value alone against the game's register, random bits | §2.2 | |
| One private real save, result "pass" or "fail" only | the layout **(save: passes for the ten tables)** | the track slots |

A game-written image proves agreement with the game's code. It cannot show what years of real use leave in a file. The images
contain tracks from the ROM, so they are made at test time and never stored in the repository. CI uses small images from a writer
inside the tests, with invented names.

## 8. Checks for Phase B

- The table of §7, and the four verdicts of §5.2.
- **Containers:** raw 64 KiB; 512 KiB filled with 0xFF, with 0x00, and with other data; `.dsv` with 64 and 8 KiB; a footer with
  wrong version or size; a file cut at every table's and slot's edge.
- **Robustness:** random files of all sizes, slot sizes 0..1023, files of many megabytes. Interpret at most 0x10000 bytes plus the
  footer. What lies behind them is only tested for being one repeated value (§5.1), and files over 64 MiB are refused unread.
- **Privacy, the marker test.** One image with a **different** invented word in each place, so that a leak shows its source:
  profile name, hot-seat name, author, track name, the tail after a name, a deleted track, a differing copy 2, a slot remainder,
  and a folder in the file's path. Run every command and view, with good and damaged saves, and search all output, errors, logs
  and `Debug` texts. Only author and track name may appear, and in JSON only with the option. A leak need not be a whole word: search
  for pieces of a few letters, as text and as byte lists and hex, at all eight bit shifts (the profile's names are not
  byte-aligned), and with other bytes between (a packed track's names).
- **The person's file is only read.** `SaveCopy` makes a new one, checked before it is given out ([into-the-game.md](../studio/into-the-game.md)); the encoder of the
  tests stays another one, so that both check each other.

## 9. Open questions

1. **Slot table damaged, tracks intact.** They could be found by their headers and check values, but deleted tracks cannot be told
   apart. *Decided: do not search.*
2. **no$gba and Action Replay files.** *Default: recognise and explain, do not unpack. Both are rare today, and other tools
   convert them.*
3. **Two good but different copies.** *Default: copy 1, with a note.*
4. **Saves of other regions' cartridges.** Probably the same layout, but only the USA version was read. *Default: accept whatever
   passes §5.2.*
5. **Larger raw files with data after 64 KiB.** *Default: use the first 64 KiB if they pass, with a note.*
6. **Flash cart sizes** are known from forum posts only. *Default: rely on §5.2, never on a list of sizes.*
7. **The unknown bits** (`Profile` 0, 5, 6, 15, 16, 108, 781..787; 11 bits per race) have no reader in the game's code. *Default:
   leave them unnamed; M8 does not need them.*
