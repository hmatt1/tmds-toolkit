# Game file system: `vfs.dat`, `vfs.bin`, `vfs.zip`

Status: spec for M0, written 2026-12-21 from the decompilation. Decoder: `crates/tmds-core/src/vfs/`
(`dat.rs`, `index.rs`, `zip.rs`, `mod.rs`).

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names
are the anchor; line numbers are as of 2026-12-21. Statements marked **(ROM)** are not in the code: they are
observed on the supported ROM's bytes (SHA-1 `cb3d7bc7…1ade`) and are checked by the corpus tests. Everything
else is read from the code.

## 1. Overview

Almost every file the game loads lives in one zip, `vfs.zip`, in the root of the ROM's NitroFS. The zip's own
directory is not searched by name. Instead a prebuilt index maps a path to the byte offset of the file's record
in the zip's central directory:

| File | Holds | Read by |
|---|---|---|
| `vfs.dat` | three decimal counts (text) | `FileSystem::openZip`, `src/io/file_system.cpp:234-240` |
| `vfs.bin` | the index: a tree of names and a table of central-directory offsets | `FileSystem::openZip`, `src/io/file_system.cpp:243-253` |
| `vfs.zip` | the files, as a zip archive | `unzOpen` (`FileSystem::openZip`, `src/io/file_system.cpp:261`) and `dsPackedFile` |

Startup: `NitroMain` calls `FileSystem::create`, mounts the "HRZ" archive if `Application::getArchive()` gives
one, then turns the zip on with `FileSystem::setUseZip` (argument 1) (`src/core/nitro_main.cpp:323-328`). `FileSystem::setUseZip` keeps the
flag and calls `openZip("vfs.zip", "vfs.dat", "vfs.bin")` (`src/io/file_system.cpp:217-222`). The three names
are opened with `dsRawFile` = `FS_OpenFile` (`src/io/raw_file.cpp:13-16`), relative to the NitroSDK current
directory.

The game never writes any of the three files. There is no writer in the code, so the way the index was built
(entry order, name sharing) is known only from the ROM (§4.5).

## 2. `vfs.dat`

`FileSystem::openZip` (`src/io/file_system.cpp:234-241`) opens `vfs.dat` as a `dsRawFile`, declares a 0x80-byte
`char` buffer on the stack and sets only its first byte to 0 (`:237-238`), reads up to 0x80 bytes of the file
into it (`:239`), parses the buffer with `sscanf` and the format `"%d, %d, %d\n"` into `entryCount`,
`wordCount` and `namesSize` (`:240`), and creates the index with those counts, the names array getting
`namesSize + 2` bytes (`:241`).

- ASCII text: three decimal integers separated by `,` and optional white space. `sscanf` semantics: `%d` skips
  leading white space and accepts a sign; a space in the format matches any run of white space (including
  none); `\n` matches any run of white space. Text after the third number is ignored by the game.
- The fields, in order: `entryCount` (entries in the tree, root excluded), `wordCount` (entries of
  `entryWords` = files in the zip), `namesSize` (bytes in the names block).
- **The buffer is never NUL-terminated after a non-empty read.** The only terminator is the 0 written to the
  first byte before the read (`:238`), and the read overwrites it: `dsRawFile::read` is `FS_ReadFile`, which
  copies the file's bytes and adds nothing (`src/io/raw_file.cpp:53-58`). After the file's last byte the
  buffer holds whatever was on the stack. For a well-formed file this does not change the three counts, but
  `sscanf` keeps reading past the data while the format's trailing `\n` skips white space (the ROM's file ends
  in `\r\n`), until it meets a byte that is not white space; if every remaining byte is white space, it runs
  past the buffer. A file of 0x80 bytes or more fills the buffer, and anything `sscanf` still needs is read past
  it. Only an empty (or unreadable) file leaves the buffer as the empty string. A conforming file is shorter
  than 0x80 bytes.
- No check is made on the counts. Nothing is validated against `vfs.bin`'s size.
- **(ROM)** `vfs.dat` is the 19 bytes `"3716, 3457, 64734\r\n"`.

Decoder rule (stricter than the game, for byte accounting): `^\s*N,\s*N,\s*N\s*$` with each `N` a
non-negative decimal integer that fits the field limits of §3.3; the file must be shorter than 0x80 bytes.
The trailing white space is the only unparsed content and is named here.

## 3. `vfs.bin`

### 3.1 Layout

`FileSystem::openZip` reads, in this order and with no header or padding
(`src/io/file_system.cpp:246-249`):

| Offset | Size | Field | Read at |
|---|---|---|---|
| 0 | 8 | the root entry (`PackedFileEntry`, the index's `root` member) | one entry's worth of bytes, `:246` |
| 8 | `entryCount * 8` | `entryCount` entries (`PackedFileEntry`) | `:247` |
| 8 + 8·E | `wordCount * 4` | `wordCount` words (`u32`), the `entryWords` array | `:248` |
| 8 + 8·E + 4·W | `namesSize` | the names block (`char`) | `:249` |

An entry is 8 bytes and a word 4 (`PackedFileIndex::entryByteSize` and `wordByteSize` return the sizes of
`PackedFileEntry` and `u32`, `src/io/packed_file_index.cpp:114-121`). All integers are little-endian (ARM).
The game does not check the reads' lengths. The names array is allocated with 2 extra bytes (`namesSize + 2`,
`:241`) that are not read from the file.

So `len(vfs.bin) = 8 + 8·entryCount + 4·wordCount + namesSize`; the decoder requires exactly that length.
**(ROM)** 8 + 29 728 + 13 828 + 64 734 = 108 298 = the file's size.

### 3.2 `PackedFileEntry` (8 bytes)

`src/io/file_system.h:53-60`:

| Offset | Type | Field | Meaning |
|---|---|---|---|
| 0 | u16 | `nameOffset` | low 16 bits of the name's offset in `names` |
| 2 | u16 | `nextSibling` | index in `entries` of the next entry at the same level; `0xFFFF` = none |
| 4 | u16 | `firstChild` | index in `entries` of the first entry below this one; `0xFFFF` = none |
| 6 | u16 | `wordIndex` | bits 0-14: index in `entryWords`; bit 15: bit 16 of the name offset |

- **Name offset (17 bits).** `entryName` (`src/io/packed_file_index.cpp:15-17`) locates the name in the names
  block at `nameOffset` as bits 0-15 with bit 15 of `wordIndex` as bit 16. The name is the NUL-terminated
  string there (compared with `strcmp`, `:27`).
- **Word index (15 bits).** `PackedFileIndex::find` returns a pointer into `entryWords` at the low 15 bits of
  the entry's `wordIndex` (`:58`).
- `nextSibling`/`firstChild` index the `entries` array (not `root`): `findEntry` takes its entries from there
  (`:23-26`).
- The constructor's defaults are `nameOffset 0`, the three others `0xFFFF` (`src/io/file_system.h:59`); every
  entry is overwritten by the file read.

### 3.3 Field limits (follow from the widths)

- Entry indices are u16 with `0xFFFF` reserved: at most 0xFFFF entries (indices 0..0xFFFE).
- Word indices are 15 bits: at most 0x8000 words. The decoder reserves 0x7FFF (the directory marker, §3.4), so
  at most 0x7FFF words.
- Name offsets are 17 bits: `namesSize` at most 0x20000.

### 3.4 Directories and files

The game does not mark the kind of an entry. `find` returns the word of whatever entry the path ends on
(`src/io/packed_file_index.cpp:58`); `findEntry` follows `firstChild` of whatever entry it is in
(`:21`).

- An entry with `firstChild != 0xFFFF` has children: a **directory**.
- An entry with `firstChild == 0xFFFF` is a **file**; its word is word number `wordIndex & 0x7FFF` of
  `entryWords`.
- **(ROM)** All 259 directory entries have `wordIndex = 0x7FFF`; all 3457 file entries have
  `wordIndex & 0x7FFF < wordCount` and bit 15 clear; there is no empty directory (259 + 3457 = 3716).
- A path that ends on a directory makes `find` return a pointer to word 0x7FFF, past the end of the
  3457-word array: `dsPackedFile` then reads a heap word as an offset (`src/io/packed_file.cpp:17-27`).
  Opening a directory is therefore undefined in the game. The decoder returns the directory node from `find`
  and refuses to read it as a file.
- **Root.** Read separately at offset 0 (`:246`); `find` and `listDir` start from it
  (`src/io/packed_file_index.cpp:49,78`) and use only its `firstChild`. **(ROM)** root =
  `{nameOffset 0, nextSibling 0xFFFF, firstChild 0, wordIndex 0xFFFF}`. Its name offset would be 0x10000
  (past the names block); the game never reads it.

### 3.5 `entryWords` (u32 each)

What a word is relative to: `dsPackedFile::dsPackedFile` (`src/io/packed_file.cpp:15-27`) gets the word's
address from `FileSystem::findPackedEntry` (= `PackedFileIndex::find`, §4.2) and keeps the word as
`centralDirOffset` (`:23`). It adds `unzGetOffsetCentralDir` of the file system's zip to the word to get a
position (`:24`), takes the word's index in `entryWords` as a file number (`:25`), opens its own copy of the zip
with `unzOpenCopy` (`:26`) and calls `unzLocateFileMy` on that copy with the position and the number (`:27`).

`unzGetOffsetCentralDir` returns `offset_central_dir` from the end-of-central-directory record
(`src/vendor/zlib/minizip/unzip.c:1104-1110`, read at `:432`). `unzLocateFileMy` stores `pos` as
`pos_in_central_dir` and `num` as `num_file` and reads the record (`:737-754`); the read seeks to
`pos_in_central_dir + byte_before_the_zipfile` (`:561`).

So **a word is the byte offset of a central-directory file header, relative to the start of the central
directory** (EOCD field `offset_central_dir`). `num_file` is stored but not used by anything the game calls.

**(ROM)** The words are strictly increasing and word `k` is the offset of the `k`-th central-directory
record, so a file's word index equals its record's position in the central directory.

### 3.6 Names

- NUL-terminated byte strings at the 17-bit offsets of §3.2. The block has no other structure.
- **Case of stored names.** The game lower-cases the query (§5.1) and then compares with `strcmp`
  (`src/io/packed_file_index.cpp:27`), so only lower-case names can ever match.
  **(ROM)** Every stored name is lower-case ASCII (`[-._0-9a-z]`); the zip's own names keep their mixed case
  (e.g. `Graphics/Tracks/sta/ArchCheckpoint.nsbmd` is stored as `graphics`, `tracks`, `sta`,
  `archcheckpoint.nsbmd`).
- **(ROM)** Names are shared: entries with the same name point at one copy (2744 distinct offsets for 3716
  entries; never a suffix of another string). Every byte of the 64 734-byte block belongs to a name that some
  entry points at, so the block is fully accounted.

## 4. The tree

### 4.1 Walk

Children of an entry `d`: start at `i = d.firstChild`; while `i != 0xFFFF`: visit `entries[i]`, then
`i = entries[i].nextSibling` (`findEntry`, `src/io/packed_file_index.cpp:20-34`). There is no hashing and no
sorting: a linear scan in link order; the first name that matches wins.

### 4.2 Lookup: `PackedFileIndex::find` (`src/io/packed_file_index.cpp:36-59`)

1. Copy the (already normalized, §5.1) path to a 0x200-byte stack buffer with `strcpy` (`:39-41`).
2. Replace every `\` by NUL, counting them: `n` separators give `n + 1` components (`:43-48`).
3. From `root`, for each of the `n + 1` components in order: `entry = findEntry(entry, component)`; not found
   → return 0 (`:49-57`).
4. Return a pointer to the word at the low 15 bits of the last entry's `wordIndex` (`:58`).

Consequences, all reproduced by the decoder:
- Empty components are compared like any other name: `""`, a leading or trailing `\`, or `\\` inside a path
  match only an entry whose name is empty (**(ROM)** none, so they are not found).
- A component is matched only among the children of the previous one. Below a file (no children) nothing is
  found.
- Matching is exact byte comparison (`strcmp`); `.` and `..` have no meaning.
- A path that ends on a directory returns the out-of-range word (§3.4).
- The path is a C string: anything after a NUL byte is not seen.
- Paths of 0x200 bytes or more overflow the buffer (undefined); `FileSystem::open` already truncates at 0x80
  (§5.1).

### 4.3 `PackedFileIndex::listDir` (`src/io/packed_file_index.cpp:63-96`)

Walks to the entry as `find` does, then pushes the name pointer of its first child and of each following
sibling. Quirk (`:87-95`): if the entry has no child, it lists the siblings that follow the entry itself.
`FileSystem::listDir` clears the vector and calls it (`src/io/file_system.cpp:287-293`); no caller of
`FileSystem::listDir` is known (`src/io/file_system.h:494`). The decoder's directory listing is the plain
child list; the quirk is not reproduced.

### 4.4 Paths

A file's full path is its components from the root joined by `\` (the game's separator). The decoder displays
paths with `/` and accepts either (they are equivalent after §5.1).

### 4.5 How the index was built (ROM only, no code)

- **(ROM)** Entry `i` is the `i`-th distinct path prefix in order of first appearance when walking the zip's
  central directory in order and splitting each (lower-cased) name at `/`. So directories come before their
  contents and the central-directory order is preserved.
- **(ROM)** Siblings are linked in increasing entry index (all 260 child lists, root included). That is not
  alphabetical order (197 of 260 lists happen to be sorted).
- **(ROM)** Every entry is reachable from the root exactly once; every word is used by exactly one file entry;
  every central-directory record is referenced by exactly one word.

## 5. Opening a file

### 5.1 Path normalization (`FileSystem::open/exists/getFileSize`, `src/io/file_system.cpp:104-192`)

1. If the path starts with `raw:` (case-insensitive, `strnicmp`, `:109`), drop the prefix and use the ROM's
   NitroFS (`dsRawFile`), not the zip. Without the prefix the zip is used when `useZip` is set (always, after
   startup).
2. Copy at most 0x80 bytes into a 0x80-byte stack buffer, then write a NUL after them (`:105-119`). A path of 0x80
   bytes or more is truncated to 0x80 and the NUL is written one byte past the buffer (a game bug, undefined
   behaviour). **(ROM)** The longest zip name is 73 bytes.
3. `normalizePath` (`:55-67`): for each byte up to `strlen`, a `/` becomes `\`, and a byte for which `isupper`
   is true is replaced by its `tolower`. For bytes below 0x80 that is ASCII `A-Z` only (MSL's "C" locale);
   bytes 0x80-0xFF are left unchanged, because `char` is signed in the game's build (§8).
4. A path equal (`strcmp`) to the current memory file's name opens that buffer instead (`:122`); the memory
   file is runtime state (`createMemoryFile`, `:194-203`), not part of the data.
5. Otherwise `dsPackedFile(buf, ...)` (`:126-127`) → `FileSystem::findPackedEntry` → `PackedFileIndex::find`
   (`:271-276`).

`exists` (`:132-162`) and `getFileSize` (`:164-192`) do the same and then build a temporary `dsPackedFile`
(`dsPackedFile::fileExists`/`getFileSize`, `src/io/packed_file.cpp:52-77`). Size = the central record's
`uncompressed_size`, -1 when the file cannot be opened.

### 5.2 Zip: `unzOpen` (`src/vendor/zlib/minizip/unzip.c:361-459`)

The game's minizip is 0.15 from zlib 1.1.3 with changes listed at `:11-22`. What matters for reading:

- **End of central directory (EOCD).** `unzlocal_SearchCentralDir` (`:295-350`) scans backwards from the end of
  the file over at most `min(0xFFFF, fileSize)` bytes, in 0x400-byte steps with 4 bytes of overlap, for the
  signature `50 4B 05 06` **or `53 4D 05 06`** ("SM", a game change, `:337-339`), and takes the one nearest
  the end. Positions run from `fileSize - 4` down to `fileSize - min(0xFFFF, fileSize)`. A signature at file
  offset 0 counts as not found (`uPosFound = 0`, `:302,345`).
- **EOCD fields** (read at `:402-437`, all little-endian):

  | Offset | Size | Field | Check |
  |---|---|---|---|
  | 0 | 4 | signature | (found by the scan) |
  | 4 | 2 | number of this disk | must be 0 (`:421-424`) |
  | 6 | 2 | disk with the central directory | must be 0 |
  | 8 | 2 | entries on this disk (`gi.number_entry`) | must equal the next field |
  | 10 | 2 | total entries | |
  | 12 | 4 | `size_central_dir` | |
  | 16 | 4 | `offset_central_dir` | |
  | 20 | 2 | comment length (`gi.size_comment`) | not checked against the file |

  `central_pos < offset_central_dir + size_central_dir` → bad zip (`:439-441`).
  `byte_before_the_zipfile = central_pos - (offset_central_dir + size_central_dir)` (`:449-450`): bytes before
  the zip's own offset 0. Every seek in the zip adds it (`:561, :781-782, :994-996`).
- `unzOpen` does not go to the first file; it saves its state in `unz_last_opened` (`:457`); each
  `dsPackedFile` reads through its own copy from `unzOpenCopy` (`:466-472`, `src/io/packed_file.cpp:26`).
- **(ROM)** The EOCD is the last 22 bytes (signature `PK`, no comment); disks 0/0; 3457 entries;
  `size_central_dir` 306 464, `offset_central_dir` 26 537 174, so `byte_before_the_zipfile` = 0.

### 5.3 Central-directory record (`unzlocal_GetCurrentFileInfoInternal`, `unzip.c:530-696`)

Read at `pos_in_central_dir + byte_before_the_zipfile`, where `pos_in_central_dir = word +
offset_central_dir` (§3.5). Fixed part 0x2E bytes (`SIZECENTRALDIRITEM`, `:58`):

| Offset | Size | Field | Use by the game |
|---|---|---|---|
| 0 | 4 | signature `0x02014B50` | else bad zip (`:567-570`) |
| 4 | 2 | version made by | read, dropped (`:573`) |
| 6 | 2 | version needed | read, dropped (`:577`) |
| 8 | 2 | flags | kept (`:580`) |
| 10 | 2 | compression method | kept (`:583`) |
| 12 | 4 | DOS time and date | read, dropped (`:587`) |
| 16 | 4 | CRC-32 | read, dropped (`:590`; no CRC is checked, `:15`) |
| 20 | 4 | compressed size | kept (`:592`) |
| 24 | 4 | uncompressed size | kept (`:595`); `getFileSize` returns it |
| 28 | 2 | file name length | (`:598`) |
| 30 | 2 | extra field length | (`:601`) |
| 32 | 2 | comment length | (`:604`) |
| 34 | 2 | disk number start | read, dropped (`:610`) |
| 36 | 2 | internal attributes | read, dropped (`:614`) |
| 38 | 4 | external attributes | read, dropped (`:618`) |
| 42 | 4 | local header offset (`offset_curfile`) | kept (`:621`) |
| 46 | n+e+c | name, extra, comment | not read by `unzLocateFileMy` (NULL buffers, `:749-751`) |

The record's name is never compared with the path: the index alone decides which record a path gets.
**(ROM)** All names use `/`, none ends in `/` (no directory records); flags, extra and comment lengths are 0
in every record.

### 5.4 Local header (`unzlocal_CheckCurrentFileCoherencyHeader`, `unzip.c:764-843`)

Read at `offset_curfile + byte_before_the_zipfile` (`:781-782`). Fixed part 0x1E bytes (`SIZEZIPLOCALHEADER`,
`:59`):

| Offset | Size | Field | Check |
|---|---|---|---|
| 0 | 4 | signature `0x04034B50` | else bad zip (`:787-790`) |
| 4 | 2 | version needed | none (`:792-797`) |
| 6 | 2 | flags | used for the size checks |
| 8 | 2 | method | must equal the central record's (`:801-804`); must be 0 or 8 (`:806-808`) |
| 10 | 4 | DOS time/date | none |
| 14 | 4 | CRC-32 | none |
| 18 | 4 | compressed size | must equal the central record's unless flags bit 3 (`:816-820`) |
| 22 | 4 | uncompressed size | same (`:822-826`) |
| 26 | 2 | name length `n` | |
| 28 | 2 | extra length `e` | |

The data starts at `offset_curfile + 0x1E + n + e` (`unzOpenCurrentFile`, `:923-925`); the local name and
extra are skipped, not read. So `n` may be 0: in melonDS the game runs the same with 3388 of its 3457 local names left out
([own-blocks.md](../studio/own-blocks.md) 7.4).

### 5.5 Data (`unzOpenCurrentFile` `:849-932`, `unzReadCurrentFile` `:945-1065`)

- Reads `compressed_size` bytes from the data start (`rest_read_compressed`, `:917-918`) and produces at most
  `uncompressed_size` bytes (`rest_read_uncompressed`, `:919-920`; `avail_out` capped at `:980-982`).
- Method 0 (stored): bytes copied as they are (`:1010-1030`).
- Method 8 (deflate): raw deflate (`inflateInit2(..., -MAX_WBITS)`, `:906`), `Z_SYNC_FLUSH` (`:1035`).
- Any other method: refused (§5.4).
- **No CRC-32 check** (`:15`), and the game does not check that the stream ends exactly at the declared sizes.

The decoder is stricter: CRC-32 (the zip polynomial, reflected 0xEDB88320) of the output must equal the
central record's; a stored file needs `compressed = uncompressed`; a deflate stream must end (final block)
having produced exactly `uncompressed_size` bytes and consumed exactly `compressed_size` bytes.
**(ROM)** 3450 files are deflated and 7 stored; no file uses flags bit 3.

### 5.6 Byte accounting of `vfs.zip` (ROM)

**(ROM)** The local records (header + name + extra + data) tile `[0, offset_central_dir)` with no gap or
overlap, in the same order as the central directory; the central records tile
`[offset_central_dir, offset_central_dir + size_central_dir)`; the EOCD follows directly and ends the file. So
every byte of `vfs.zip` is accounted.

## 6. Decoder summary (`tmds-core::vfs`)

- `VfsDat::parse`, `VfsIndex::parse(bin, dat)`: §2-3, exact length, all indices and offsets checked, no entry
  reachable twice (prevents cycles), names valid UTF-8, names and full paths at most 0x1FF bytes (§7).
- `VfsIndex::find(path)`: §5.1 step 3 then §4.2. The path is cut at its first NUL (a C string), each `/`
  becomes `\`, and only ASCII `A-Z` are lower-cased: tmds-core **intentionally normalizes ASCII `A-Z` only**.
  For bytes 0x80-0xFF that is exactly the game's result (they are left unchanged, §8); tmds-core takes paths as
  UTF-8 text, so such bytes only reach it inside multi-byte characters, which are left unchanged too. **(ROM)** No
  VFS name has a byte ≥ 0x80, so they can never match anyway. Not reproduced: the 0x80-byte truncation of §5.1
  step 2 (a longer path is looked up whole). `raw:` is not handled (those paths are NitroFS paths). The oracle
  checks this lookup against the game's own `normalizePath` and `find` (`docs/oracle.md`).
- `ZipArchive::parse`: §5.2. `ZipArchive::central_record(word)`, `local_entry`, `read`: §5.3-5.5.
- `Vfs`: index + zip; lists, finds, gives file info (path, zip name, method, sizes, CRC) and reads files.
- `VfsIndex::accounting()` reports unreachable entries, unused or shared words, unused name bytes and
  directories whose word is not 0x7FFF; the corpus tests require all zero.

## 7. Bounds the decoder enforces

- `vfs.dat` counts within §3.3; `vfs.bin` length exact; every `firstChild`/`nextSibling` < `entryCount`; name
  offsets < `namesSize` with a NUL before the end; file word index < `wordCount`.
- **Path length.** Every name (reachable or not) and every reachable entry's full path (names joined by one
  separator) is at most **0x1FF bytes** (`MAX_PATH_LEN`), else `NameTooLong`/`PathTooLong` at parse time. 0x1FF
  is the longest string `PackedFileIndex::find`'s 0x200-byte buffer holds (§4.2), and the game opens at most
  0x80 bytes of a path anyway (§5.1). **(ROM)** The longest path is 73 bytes; the deepest has 6 components. So
  building a path never exceeds 0x1FF bytes and walks at most 512 parents (each level adds at least a
  separator), whatever the input; without the limit, a 65 535-deep chain sharing one 64 KiB name would make
  each path gigabytes long.
- Zip: every offset + length inside the buffer (checked arithmetic); `uncompressed_size` at most 4 MiB (the DS's
  main RAM; **(ROM)** the largest file is 319 004 bytes) and at most `1032 × compressed_size + 1032` (deflate's
  maximum ratio). The output buffer starts at 64 KiB and doubles as the stream produces data, never past the
  declared size, so a corrupt stream that declares much more than it produces costs only what it produced.
- The central-directory walk reserves room for at most `size_central_dir / 0x2E` records, however many the
  EOCD declares.

## 8. Facts not pinned down from the code

- **`isupper`/`tolower` for bytes ≥ 0x80 (pinned down from the build, not the game sources).** `file_system.cpp`
  is compiled with mwcc `-char signed` (`build.ninja`, rule for `build/src/io/file_system.o`; see also
  `docs/oracle.md`), not with ARM's usual unsigned `char`. So `normalizePath` passes a byte ≥ 0x80 to `isupper`
  as a negative `int` (-128..-1). The MSL the file is built against
  (`src/vendor/ARM_EABI_Support_DS1.2/msl/MSL_C/MSL_Common/Include/cctype:83,87`, built C-locale-only by
  `MSL_C/MSL_ARM/Include/ansi_prefix.ARM.h:60-61`) returns 0 from `isupper` for any negative argument, so such
  bytes are never lower-cased;
  for 0x00-0x7F the C locale's upper-case set is `A-Z`. tmds-core implements exactly that rule (§6). The
  oracle runs the game's own `normalizePath` (host-built, with the host C library in its "C" locale, which
  also treats negative arguments as not upper case) on every byte 0x01-0xFF and finds the same rule; MSL's own
  tables (`__ctype_mapC`, `__lower_mapC` in the ARM9 binary) were not read. **(ROM)** No VFS name has a byte
  ≥ 0x80.
- **Current directory for `vfs.*`.** `openZip` opens `"vfs.zip"` etc. relative to the NitroSDK current
  directory. If `Application::getArchive()` returns an archive, `mountArchive` changes it to `HRZ:/`
  (`src/io/file_system.cpp:211-215`). Whether that archive is active on the retail game
  (`hrzArchiveSource.isActive`, `src/core/application.cpp:240-242`) was not traced. The decoder reads the three
  files from the NitroFS root, where they are **(ROM)**.
- **Index builder rules** (entry order, sibling order, name sharing) are only observed (§4.5), since there is no
  writer in the game.
- **How `FS_OpenFile` matches `raw:` paths** (case, `\` separators) is NitroSDK code, not in the decompilation's
  game sources; not needed for the VFS.
