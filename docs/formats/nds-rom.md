# Nintendo DS ROM image: header, NitroFS, overlay tables

Status: spec for M0, written 2026-12-21. Decoder: `crates/tmds-core/src/rom.rs`.

The cartridge image layout is the standard Nintendo DS one. The game's own code does not parse it: the
firmware/BIOS loads the ARM9/ARM7 binaries, and the NitroSDK's `FS_*` functions (called by the game, e.g.
`FS_Init(2)` in `NitroMain`, `src/core/nitro_main.cpp:317`; `FS_OpenFile` in `dsRawFile::dsRawFile`,
`src/io/raw_file.cpp:13-16`) read the file name and allocation tables. Field offsets follow GBATEK ("DS
Cartridge Header", "DS Cartridge NitroROM and NitroARC File Systems"). Values marked **(ROM)** are the supported
ROM's, cross-checked against ds-decomp's extraction in the decompilation (`extract/header.yaml`,
`extract/config.yaml`, `extract/arm9/arm9.yaml`, `extract/arm7/arm7.yaml`, `extract/arm9_overlays/overlays.yaml`,
`extract/files/`).

All integers are little-endian.

## 1. Identification

The tools accept exactly one image: TrackMania DS (USA), SHA-1 of the whole file
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`, size 33 554 432 bytes (32 MiB). Anything else is refused, with the
computed SHA-1 and, if the header parses, its game code and title in the message. Parsing the structure is a
separate step (`Rom::parse_unverified`) so it can be tested on synthetic images. A caller that has already
hashed the bytes (the app, which hashes in time slices) passes its digest to `identify_with_sha1` /
`Rom::open_with_sha1`: the same SHA-1 and size check without hashing again.

## 2. Header (first 0x200 bytes are used)

The decoder requires the image to be at least 0x200 bytes long.

| Offset | Size | Field | Decoder use | (ROM) value | header.yaml / arm*.yaml |
|---|---|---|---|---|---|
| 0x000 | 12 | game title, ASCII, NUL-padded | shown | `TRACKMANIA` | `title: TRACKMANIA` |
| 0x00C | 4 | game code | shown, in errors | `CTRE` | `gamecode: CTRE` |
| 0x010 | 2 | maker code | shown | `EB` | `makercode: EB` |
| 0x012 | 1 | unit code (0 = NDS) | shown | 0 | `unitcode: 0` |
| 0x013 | 1 | encryption seed select | kept | 0 | `seed_select: 0` |
| 0x014 | 1 | device capacity, `128 KiB << n` | shown | 8 (32 MiB) | — |
| 0x015 | 9 | reserved (DSi: 0x1C/0x1D flags) | kept raw | 0 | — |
| 0x01E | 1 | ROM version | shown | 0 | `rom_version: 0` |
| 0x01F | 1 | autostart flags | kept | 0 | `autostart: 0` |
| 0x020 | 4 | ARM9 ROM offset | binary region | 0x4000 | — |
| 0x024 | 4 | ARM9 entry address | shown | 0x02000800 | `entry_function: 33556480` |
| 0x028 | 4 | ARM9 RAM address | shown | 0x02000000 | `base_address: 33554432` |
| 0x02C | 4 | ARM9 size | binary region | 0xED7D8 | — (see §6) |
| 0x030 | 4 | ARM7 ROM offset | binary region | 0x147400 | — |
| 0x034 | 4 | ARM7 entry address | shown | 0x02380000 | `entry_function: 37224448` |
| 0x038 | 4 | ARM7 RAM address | shown | 0x02380000 | `base_address: 37224448` |
| 0x03C | 4 | ARM7 size | binary region | 0x26DD8 (159 192) | `arm7.bin` is 159 192 bytes |
| 0x040 | 4 | FNT offset | §3 | 0x16E200 | — |
| 0x044 | 4 | FNT size | §3 | 0x90 | — |
| 0x048 | 4 | FAT offset | §4 | 0x16E400 | — |
| 0x04C | 4 | FAT size | §4 | 0x68 (13 entries) | — |
| 0x050 | 4 | ARM9 overlay table offset | §5 | 0xF1800 | — |
| 0x054 | 4 | ARM9 overlay table size | §5 | 0x80 (4 entries) | 4 overlays |
| 0x058 | 4 | ARM7 overlay table offset | §5 | 0 | — (`extract/config.yaml`: `arm7_overlays: null`) |
| 0x05C | 4 | ARM7 overlay table size | §5 | 0 | |
| 0x060 | 4 | port 0x40001A4 setting, normal commands | kept | 0x00416657 | `normal_cmd_setting: 4286039` |
| 0x064 | 4 | port 0x40001A4 setting, KEY1 commands | kept | 0x081808F8 | `key1_cmd_setting: 135792888` |
| 0x068 | 4 | icon/title (banner) offset | shown | 0x16E600 | — |
| 0x06C | 2 | secure area CRC-16 | kept | 0x6D75 | — |
| 0x06E | 2 | secure area delay | kept | 3454 | `secure_area_delay: 3454` |
| 0x070 | 4 | ARM9 autoload hook RAM address | kept | 0x02000AAC | `autoload_callback: 33557164` |
| 0x074 | 4 | ARM7 autoload hook RAM address | kept | 0x02380188 | `autoload_callback: 37224840` |
| 0x078 | 8 | secure area disable | kept | 0 | — |
| 0x080 | 4 | total used ROM size | shown | 0x1FDF60C | — |
| 0x084 | 4 | ROM header size | kept | 0x4000 | — |
| 0x088 | 56 | reserved; 0x88 holds the ARM9 build-info offset on SDK 4+ images | kept raw | `a0 4b 00 00`… | `has_arm9_build_info_offset: true` |
| 0x0C0 | 0x9C | Nintendo logo | not stored | | `header_logo.png` |
| 0x15C | 2 | Nintendo logo CRC-16 | computed and reported, not checked by the parser | 0xCF56 | — |
| 0x15E | 2 | header CRC-16 of 0x000-0x15D | checked by `Header::parse` (error if wrong) | 0x890F | — |
| 0x160 | 32 | debug ROM fields | not used | 0 | — |
| 0x180 | 0x80 | DSi extended fields | not used | non-zero (`ds_post_dsi`) | — |

CRC-16 is the "MODBUS" variant: initial 0xFFFF, reflected polynomial 0xA001, no final XOR. The decoder computes
both CRCs and keeps both stored values (`Header::{header_crc, computed_header_crc, logo_crc,
computed_logo_crc}`; `tmds rom info` prints both with ok/MISMATCH).

- **Header CRC (0x15E): checked at parse time.** `Header::parse` returns `RomError::HeaderCrc` when the stored
  and computed values differ, so `Rom::parse_unverified` and `Rom::open` refuse such an image.
  `Header::parse_unchecked` skips only that check (diagnostics).
- **Logo CRC (0x15C): not checked at parse time.** It is a constant of every retail cartridge (0xCF56), checked
  by the console's firmware, and says nothing about the structures the decoder reads; synthetic test images
  leave the logo zeroed. For the supported ROM the SHA-1 identity already fixes the header, and the corpus test
  `sha1_is_accepted` asserts stored = computed (0xCF56).

Region rule for every `(offset, size)` pair above: `offset + size` must not exceed the file (checked, no
overflow); a size of 0 means "absent".

## 3. File name table (FNT)

At `fnt_offset`, `fnt_size` bytes.

**Main table**: one 8-byte entry per directory, directory `i` has ID `0xF000 + i`:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | offset of the directory's sub-table, relative to the FNT start |
| 4 | 2 | file ID of the first file in the sub-table |
| 6 | 2 | parent directory ID; **for the root (entry 0): the total number of directories** |

The number of directories `D` comes from the root entry and is bounded by `fnt_size / 8` and by 4096 (IDs
0xF000-0xFFFF).

**Sub-table**: a sequence of entries, ended by a 0x00 byte:

| First byte `t` | Meaning | Followed by |
|---|---|---|
| 0x00 | end of sub-table | — |
| 0x01-0x7F | file, name length `t` | `t` name bytes |
| 0x80 | reserved | (decoder: error) |
| 0x81-0xFF | directory, name length `t & 0x7F` | name bytes, then u16 directory ID (0xF001-0xFFFF) |

Files in a sub-table take consecutive IDs starting at the main-table entry's first file ID. Names are not
NUL-terminated.

Decoder rules: each directory is entered once (a second visit is an error: no cycles); a subdirectory's ID must
be in range; names must be printable ASCII without `/`, `\`, NUL, and not `.`/`..` (needed for safe extraction);
file IDs must be < the FAT's entry count. Paths are names joined with `/`, without a leading slash.
**Path length**: every file and directory path is at most **256 bytes** (`MAX_FS_PATH_LEN`), checked before the
path string is built (`RomError::FntPathTooLong`). That bounds the memory spent on paths (at most ~70 000 named
entries × 256 bytes) and the directory depth (≤ 128). **(ROM)** The longest path is 28 bytes
(`audio/sound_dataNetwork.sdat`), at depth 1. Without the limit, a 4096-deep chain of 127-byte names would build
paths of up to 512 KiB each (~2 GiB in total).
Byte accounting: the decoder counts how often each FNT byte is read as part of the main table (`8·D` bytes) or a
reachable sub-table (each through its terminating 0x00). Bytes never read are `fnt_unaccounted_bytes`; bytes read
more than once (sub-tables that overlap each other or lie inside the main table) are `fnt_overlapping_bytes`.
The corpus test requires both to be 0.
**(ROM)** `D` = 2; main table 16 bytes; root sub-table
`[16, 104)`, `audio` `[104, 144)`; 144 = `fnt_size`.

**(ROM)** First file ID 4; the tree:

```
download.char   (4)      vfs.bin  (8)      audio/sound_data.sdat         (11)
download.plt    (5)      vfs.dat  (9)      audio/sound_dataNetwork.sdat  (12)
download.srl    (6)      vfs.zip  (10)
downloadus.srl  (7)
```

These are the 9 files in `extract/files/`, byte-identical.

## 4. File allocation table (FAT)

At `fat_offset`, `fat_size / 8` entries (the size must be a multiple of 8). Entry `id`:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | start offset in the image |
| 4 | 4 | end offset (exclusive) |

`start ≤ end ≤ file length` is required for every entry. Files are returned as zero-copy sub-slices of the
image. File IDs not named by the FNT are the overlays' (§5). **(ROM)** 13 entries: 0-3 overlays, 4-12 named.

## 5. Overlay tables

At `arm9_overlay_offset` (`arm9_overlay_size` bytes, a multiple of 32) and likewise for ARM7. Each entry:

| Offset | Size | Field |
|---|---|---|
| 0x00 | 4 | overlay ID |
| 0x04 | 4 | RAM address |
| 0x08 | 4 | RAM size (code + data, loaded from the file) |
| 0x0C | 4 | BSS size |
| 0x10 | 4 | static initializer table start |
| 0x14 | 4 | static initializer table end |
| 0x18 | 4 | file ID (index into the FAT) |
| 0x1C | 4 | bits 0-23: compressed size; bit 24: compressed; bit 25: authenticated (signed) |

The file ID must be < the FAT's entry count. **(ROM)** ARM9, matching `overlays.yaml`:

| ID | RAM | size | BSS | sinit | file | flags |
|---|---|---|---|---|---|---|
| 0 | 0x020FFDE0 | 32 | 0 | 0x020FFDE0-0x020FFDE4 | 0 | 0 |
| 1 | 0x020FFDE0 | 32 | 0 | 0x020FFDE0-0x020FFDE4 | 1 | 0 |
| 2 | 0x020FFE00 | 189 504 | 1344 | 0x0212C718-0x0212C73C | 2 | 0 |
| 3 | 0x020FFE00 | 159 712 | 288 | 0x02121C14-0x02121C50 | 3 | 0 |

No ARM7 overlays.

## 6. Notes and facts not pinned down

- **ARM9 size.** The header's ARM9 size is 0xED7D8 (972 760); ds-decomp's `extract/arm9/arm9.bin` is 939 200
  bytes because ds-decomp splits the ITCM/DTCM autoload blocks into `itcm.bin` (32 544) and `dtcm.bin` (992):
  939 200 + 32 544 + 992 = 972 736, 24 bytes short of the header size. The 24 bytes are presumably the autoload
  table / module parameters that ds-decomp regenerates; not checked. The decoder only exposes the header
  region and does not split it.
- The banner (icon/title) block is located but not decoded in M0.
- The secure area CRC and the DSi fields (0x180+) are kept or ignored, not verified.
- NitroSDK's `FS_OpenFile` path matching rules (case sensitivity, `\` separators) are SDK code, not in the
  decompilation's game sources. The decoder's NitroFS lookup is exact (case-sensitive, `/`-separated).
