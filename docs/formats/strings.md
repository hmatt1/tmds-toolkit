# Strings: `tokens.dat` and `.str`

Status: spec for M3, written 2026-12-22 from the decompilation; spec gate passed with fixes (applied 2026-12-22).
Implemented by tmds-core `strings`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are
the anchor; line numbers are as of 2026-12-22. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code. Everything else is read from the code. Multi-byte
values are little-endian.

## 1. Files

`TextTable` (`src/menus/text_table.cpp`, struct in `src/menus/text_table.h:15-33`) reads, through the VFS
(case-insensitive, [vfs.md](vfs.md)):

- `strings/Main/tokens.dat`: the names of all texts (`stringsFolder`, `:24`; `TextTable::loadTokens`, `:53-88`);
- `strings/Main/<part>/<lang>.str`: the texts of one part in one language, `<part>` one of `Common`, `FrontEnd`,
  `BackEnd` (parts 0, 1, 2; `stringPartFolders`, `:27`), `<lang>` one of `gb`, `us`, `fr`, `it`, `de`, `es`
  (languages 0..5; `languageCodes`, `:30`).

**(ROM)** The VFS has `strings/main/tokens.dat` and 18 `.str` files under it, and a second set under
`strings/download/` (1 + 18 files). The main program only ever builds paths under `strings/Main` (`stringsFolder`
has one entry); `strings/download` belongs to the Download Play programs, which name
`strings/Download` and carry their own copy ([inventory.md](inventory.md) §8). Both sets have the same layout and pass the same checks (§6).

## 2. `tokens.dat`

`TextTable::loadTokens` (`:53-88`):

| Offset | Size | Field |
|---|---|---|
| 0x000 | 2 | `partCounts[0]` u16: number of texts in part 0 (Common) |
| 0x002 | 4 | `partSizes[0]` u32: buffer bytes reserved for part 0's texts |
| 0x006 | 2 + 4 | part 1 (FrontEnd): count, size |
| 0x00C | 2 + 4 | part 2 (BackEnd): count, size |
| 0x012 | 2 × 256 | `bucketBytes[256]` u16: the byte size of each hash bucket's records in the name blob |
| 0x212 | file size − 0x212 | name blob |

The pairs are packed (no alignment padding): the loader reads 2 then 4 bytes three times (`:60-65`), then 512 bytes
(`:66`), and takes the blob as everything after `0x212` (`:67-69`).

**Name blob.** A sequence of records, each **one byte `part`** (0, 1 or 2) followed by the **name, NUL-terminated**.
The records are grouped by bucket: bucket b's records fill the `bucketBytes[b]` bytes that start at
`bucketBytes[0] + … + bucketBytes[b−1]`. `loadTokens` keeps each bucket's byte offset (as `u16`, so the blob must be
at most 65 535 bytes) and the number of its first record, found by walking the records (`:74-86`).

**Text number.** A text's number is the index of its record in the blob, counting from 0 across all buckets and all
parts (`bucketFirstIds`, `:79-85`). `texts[number]` holds its text once loaded.

Decoder rules (the game assumes them): the bucket sizes sum to the blob size; every bucket boundary falls on a
record boundary (the game's walk overruns otherwise); every part byte is 0..2; the count of records with part p
equals `partCounts[p]`. One more rule makes the bounded lookup of §3 give the game's answer: every record lies in the
bucket of its own name's hash (otherwise the game's lookup stops early at a misplaced record, or walks on past the
bucket's end through one). **(ROM)** Both sets satisfy all of them.

## 3. Name hash and lookup

**Hash** (`textNameHash`, `:180-186`): start with 0x1505; for each byte c of the name, h = (c AND 0xDF) + 33·h,
in 32-bit unsigned arithmetic; the bucket is h AND 0xFF. The AND clears bit 5 of every byte: it folds `a-z` onto
`A-Z`, but it also changes digits (`'0'` 0x30 becomes 0x10), turns space (0x20) into 0 and folds 0x40..0x5F with
0x60..0x7F. It is **not** an upper-casing.

**Lookup** (`textTableFindId`, `:210-226`):

1. An empty name gives −1.
2. Start at the first record of the name's bucket.
3. Compare with `textNameEquals` (`:189-207`): byte by byte with both sides ANDed with 0xDF; equal when the
   candidate's NUL is reached with every earlier byte equal.
4. On a mismatch, if the candidate's own bucket (its hash) differs from the name's bucket, give −1; otherwise move to
   the next record and repeat.
5. On a match, the result is the bucket's first number plus the records walked.

Consequences: lookups ignore case for letters; the first of two names equal under the AND wins; because the AND of
space is 0, a query that continues with a space after a full candidate (`"ab cd"` against `"ab"`) matches it.
**(ROM)** All 753 main names are ASCII `a-z`, `0-9`, `_` in lower case; none contains a space.
The reverse case reads past the query. When the query has ended and the candidate has a space there (candidate
`"ab "` or `"ab cd"` against the query `"ab"`), the space passes against the query's NUL (both AND to 0), the
candidate's byte is not NUL, so the loop advances and compares the candidate's next byte with the byte **after the
query's NUL** (`textNameEquals`, `:194-205`): what the game does then depends on memory past the query (undefined).
tmds-core (`strings::names_equal`) takes every byte past the query's end as NUL, so a candidate that continues only
with spaces matches (`"ab "` and `"ab  "` match the query `"ab"`) and one with any other byte there does not
(`"ab cd"` does not). No ROM name has a space, so it cannot arise there.

**Where the walk ends.** The equality test (step 3) comes before the bucket test (step 4), so the game's walk always
tests one record past the name's bucket: after the bucket's last record (or at once, for an empty bucket) it
compares the next record in the blob, which belongs to a later bucket, and only then gives −1 on its hash. That
record can match only through the space rule above (`"ab cd"` finds `"ab"` there although `"ab"` hashes to another
bucket). When no record follows, i.e. the name's bucket is the last non-empty one or lies after it, the game's
`candidate` points at or past the end of `names` and it reads past the buffer (undefined behaviour).

**A safe lookup bounds its walk to the bucket's byte range** `[bucketOffsets[b], bucketOffsets[b] + bucketBytes[b])`
(after checking the decoder rules of §2, every record in it has hash b): it returns the matching record's number,
otherwise it tests the one record that starts exactly at the end of that range if that record lies inside the blob
(the game's extra comparison, same result), and gives −1 when there is none (where the game reads past `names`).

**Text** (`textTableGetText`, `:229-238`): `texts[number]`, or `""` for −1 or for a text not loaded.

## 4. `.str`

`textTableReadPart(path, p)` (`:153-177`) reads the file as a sequence of

| Size | Field |
|---|---|
| 2 | `len` u16 |
| `len` | text bytes, no NUL |

for at most `partCounts[p]` entries, stopping early on a short read. The k-th entry is the text of the k-th record
whose part byte is p, in blob order (`:162-165`). The game copies each text into one buffer with a NUL added, so the
part needs `Σ (len + 1)` bytes; the buffer is `partSizes[0] + partSizes[p]` bytes (`textTableLoad`, `:94-107`) and
the game does not check it.

Decoder rules: exactly `partCounts[p]` entries, no trailing bytes, `Σ (len + 1) ≤ partSizes[p]`.

**When parts are loaded.** `textTableLoad(part)` always reads part 0 (`Common`) and then the given part: FrontEnd (1)
when the front end starts (`src/core/front_end_mode.cpp:98`), BackEnd (2) in game (`src/core/in_game_mode.cpp:200`).
A text of the part not loaded resolves to `""`.

## 5. Language and region

- **Region** (`Application::readRegion`, `src/core/application.cpp:395-419`): reads `raw:sku.bin` (the cartridge
  file system, not the VFS): `"eu"` → 0, `"us"` → 1, anything else → 0; when the file does not open, the
  constructor's value stays, which is **1** (`src/core/application.h:149`). The region is passed to `loadTokens`
  (`application.cpp:142-148`). **(ROM)** The NitroFS has no `sku.bin` ([nds-rom.md](nds-rom.md)), so the region is 1.
- **Language** (`textTableDefaultLanguage`, `text_table.cpp:338-366`), from the console's language
  (`ownerInfo->getLanguage()`). That value is the game's own numbering, not NitroSDK's `OS_LANGUAGE_*`:
  `OwnerInfo::OwnerInfo` (`src/core/owner_info.cpp:37-62`) reads `OS_GetOwnerInfo` once and remaps French → 2,
  German → 3, Italian → 4, Spanish → 5, Chinese → 6, Japanese → 7, and everything else (English included) → 0;
  `OwnerInfo::getLanguage` (`:90`) returns it. So 1 never occurs, and an English console is 0:

  | Console language value | Region 0 | Region 1 |
  |---|---|---|
  | 0 (English, and any other) | gb | us |
  | 2 (French) | fr | fr |
  | 3 (German) | de | us |
  | 4 (Italian) | it | us |
  | 5 (Spanish) | es | es |
  | 6, 7 (Chinese, Japanese) | gb | us |

  `textTableHasConsoleLanguage` (`:370-398`) is TRUE for 0, 2, 3, 4, 5 in region 0 and 0, 2, 5 in region 1;
  otherwise the game shows its language select. The player's choice and the profile's language override it
  (`textTableSetLanguage` from `src/overlay3/language_select.cpp:222`, `src/overlay3/profile_management.cpp:126`,
  `src/core/boot_state.cpp:35`).
- **Viewer default**: all six languages are in the ROM; show `us` by default and let the user switch.

## 6. Encoding

The game handles text as bytes. Fonts (`loadFonts`, `src/menus/ui_factory.cpp:54-80`) read `config/ui`'s five
font tables (`font20` … `font48`); each glyph entry's string gives one byte, and that byte's sprite cell is the
entry's position in walk order (`cells[ch] = n++`, `:73`).

**(ROM)**:
- Each of the five fonts has 148 glyphs: all 94 printable ASCII bytes 0x21..0x7E and 54 bytes in 0xA1..0xFC
  (Latin-1 accented letters, `¡`, `©`, `®`, `°`, `¿`, `ß`). Space has no glyph (the font's `spaceWidth`).
  `upperCaseOnly` is false for all five.
- Every byte used in the 18 `.str` files under `strings/main` (and the 18 under `strings/download`) is either
  space or a byte with a glyph. No byte 0x80..0x9F and no control byte occurs.
- So Latin-1 and Windows-1252 decode these files identically. **Decode as Latin-1** (byte value = code point). The
  game's `toUpperLatin1Char` (`text_table.cpp:241-298`) also maps 0x9C to 0x8C (Windows-1252 `œ`/`Œ`), but no font
  has a glyph for either, and no `.str` uses them.

## 7. Names of blocks

- **Shop**: a `BlockShop` row's name column is a text key, resolved by `textTableFindId` in the FrontEnd part
  ([track-pieces.md](track-pieces.md) §7; `ShopListScreen::addShopItem`, `src/overlay3/shop_lists_base.cpp:105-148`;
  `FrontEndMenuItem::FrontEndMenuItem`, `src/overlay3/front_end_menu_screen.cpp:49-52,67-69`). **(ROM)** All 106
  keys resolve, all to part 1; they have the form `<env>_tp_<piece name>`.
- **Editor**: no text; pieces are icons ([track-pieces.md](track-pieces.md) 1.7).
- Display rule for the viewer: [track-pieces.md](track-pieces.md) §7.

## 8. Census (ROM)

| | `strings/main` | `strings/download` |
|---|---|---|
| `tokens.dat` size | 15 896 | 6 024 |
| Records (Common / FrontEnd / BackEnd) | 753 (16 / 557 / 180) | 329 (16 / 207 / 106) |
| `partSizes` | 718 / 9 253 / 4 561 | 718 / 2 884 / 2 166 |
| Name blob | 15 366 bytes | 5 494 bytes |
| Records in the wrong bucket | 0 | 0 |
| Empty buckets; largest bucket | 16; 195 bytes | 66; 92 bytes |
| Names equal under the 0xDF fold | 2 pairs (exact duplicates `platformmode`, `puzzlemode`, both BackEnd; the second of each is unreachable by name) | 0 |
| `.str` files | 18; entry counts equal `partCounts`; 0 trailing bytes; Σ(len+1) ≤ `partSizes`; no empty text | same |

## 9. Open questions

1. **`strings/download`.** Read by the Download Play programs (§1); whether their region/language logic is the same is
   not checked.
2. **Duplicate names** (§8): whether the unreachable second copies are ever addressed by number. Not needed by the
   viewer.
