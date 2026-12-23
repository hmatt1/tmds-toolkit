# 2D graphics: characters, palettes, screens, cells, animations, fonts

Status: spec for M7, written 2026-12-22 from the decompilation and checked on the supported ROM with a scratch decoder;
spec gate passed with fixes (applied 2026-12-22). Implemented in `tmds-core` (`graphics2d`) and `tmds images`.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the
anchor; line numbers are as of 2026-12-22 and will drift. **(ROM)** marks a fact observed on the supported ROM (SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`), not read from code. Multi-byte values are little-endian.

The game hands four of the five formats to NitroSystem's 2D library and reads the results through its structures. For
those, the layout below follows public documentation: **GBATEK** (tiles, BG maps, OBJ attributes, palettes) and the
community write-ups of the Nitro formats (NCGR, NCLR, NCER, NANR). Every field was then checked by decoding all files (7).

Builds on: [vfs.md](vfs.md) (paths), [strings.md](strings.md) (text encoding), [track-pieces.md](track-pieces.md) (block
icons), [lua-chunk.md](lua-chunk.md) (`config/ui`).

## 1. What exists and who loads it

### 1.1 Files (ROM)

468 files in two trees, plus three small sources elsewhere.

| Type | Holds | `Graphics/2dMaps` | `Graphics/2dSprites` | Loader |
|---|---|---|---|---|
| `.NCGR` | characters (8 x 8 tiles) | 114 | 44 | `MapCharacters::load`, `src/resources/map_characters.cpp:45`; `SpriteCharacters::load`, `src/resources/sprite_characters.cpp:37` |
| `.NCLR` | 256 colours | 94 | 11 | `MapPalette::load`, `src/resources/map_palette.cpp:70`; `SpritePalette::load`, `src/resources/sprite_palette.cpp:37` |
| `.nsc` | screen: which tile goes where | 115 | - | `MapScreen::load`, `src/resources/map_screen.cpp:62` |
| `.NCER` | cells: sprites built from hardware objects | - | 45 | `SpriteCellBank::load`, `src/resources/sprite_cell_bank.cpp:41` |
| `.NANR` | animations | - | 45 | `SpriteAnimBank::load`, `src/resources/sprite_anim_bank.cpp:38` |

| Folder under `2dMaps/common` | `.NCGR` / `.NCLR` / `.nsc` | Folder under `2dSprites/common` | `.NCGR` / `.NCLR` / `.NCER` + `.NANR` |
|---|---|---|---|
| `FrontEnd/Screen` | 82 / 82 / 82 | `Editor/Cell` | 13 / 7 / 13 + 13 |
| `Editor/Screen` | 16 / 5 / 17 | `FE/Cell` | 17 / 1 / 17 + 17 |
| `hud/Screen` | 11 / 2 / 11 | `HUD/Cell` | 7 / 1 / 8 + 8 |
| `Firebrand/Screen`, `Focus/Screen` | 2 / 2 / 2 each | `Fonts/Cell` | 6 / 1 / 6 + 6 |
| `LBNintendo/screen` | 1 / 1 / 1 | `Frontend/Cell` | 1 / 1 / 1 + 1 |

Elsewhere: `download.char` and `download.plt` in NitroFS and the ROM's banner icon (6); one debug font built into the
ARM9 program (5.4). The panel behind the race HUD (`HUD/Backing`) is a 3D model, not a 2D file.

### 1.2 Paths

A resource name such as `FrontEnd/Screen/ConceptTopBG` becomes `graphics/2dmaps/<lang>/<name>.<ext>`, and when that
file does not exist `graphics/2dmaps/common/<name>.<ext>`; sprites use `graphics/2dsprites/` the same way (all loaders
above). `<lang>` is the text language's code ([strings.md](strings.md) 1). **(ROM)** Only `common` exists, so **no
image depends on the language**. Names are matched without regard to case.

### 1.3 No visibility data

No `.pvs` file exists in the VFS or in NitroFS **(ROM)**, although the game has a reader (`PvsData::load`,
`src/resources/pvs_data.cpp:131`) and asks for one with every model (`GraphicsManager::modelExists`,
`src/graphics/graphics_manager.cpp:618`): there is nothing to view.

## 2. The formats

### 2.1 Common container

`.NCGR`, `.NCLR`, `.NCER`, `.NANR` and `.nsc` share one header:

| Offset | Size | Field |
|---|---|---|
| 0x00 | 4 | file type |
| 0x04 | 2 | byte order mark 0xFEFF |
| 0x06 | 2 | version |
| 0x08 | 4 | file size |
| 0x0C | 2 | header size, 16 |
| 0x0E | 2 | number of blocks |

Blocks follow, each `kind` (4), `size` (4, including these 8 bytes), then data. Offsets below are from the start of a
block's **data**. Type and kind are stored **reversed** in the four library formats (an `.NCGR` begins with the bytes
`RGCN`, its block with `RAHC`) and **in reading order** in `.nsc`.

**Compression: none** inside any of these files; the VFS's own zip compression is all there is. **(ROM)** File size,
header size and block sizes agree in all 468.

### 2.2 Characters: `.NCGR`

Block `CHAR`:

| Offset | Size | Field | Values (ROM) |
|---|---|---|---|
| 0x00 | 2 | height in tiles | maps 1-24; sprites 0xFFFF (no fixed shape) |
| 0x02 | 2 | width in tiles | maps 32 (`DebugFont`: 1); sprites 0xFFFF |
| 0x04 | 4 | pixel format | 3 = 4-bit, 4 = 8-bit |
| 0x08 | 4 | OBJ mapping mode | 0 (maps), 0x10 (39 sprite files), 0x300010 (5 sprite files); 2.6 |
| 0x0C | 4 | kind | 0 (maps); 0x100 (sprites: each cell's tiles are copied to VRAM when shown) |
| 0x10 | 4 | data size in bytes | maps: height x width x tile size |
| 0x14 | 4 | data offset | 24 |

The game reads height, width, format and data (`MapCharacters::load`, `map_characters.cpp:73-94`). Block `CPOS` (maps
only, 8 bytes: x, y, width, height) repeats the size; the game fetches it and never uses it.

**Tiles** are always 8 x 8, row by row, never "bitmap" order:

- **4-bit**, 32 bytes: two pixels per byte, the **left one in the low nibble**. A pixel is an index 0-15 into one of 16
  *rows* of 16 colours.
- **8-bit**, 64 bytes: one pixel per byte, an index 0-255 into all 256 colours.

**Never trust the file name for the depth (ROM):** `FrontEnd/Screen/GenericBlankBottom_1Bit` is 8-bit, every other
`_1Bit` map is 4-bit, `hud/Screen/GenericSixButtonBottomBG_8bit` is 4-bit, and `DataFilters_1Bit` and
`UpDownMenuButtons_1bit` are 8-bit.

### 2.3 Palettes: `.NCLR`

Block `PLTT`: format u32 (3 or 4, as above), extended flag u32 (0), size u32 (512), offset u32 (16), then colours.
**(ROM)** All 105 hold exactly **256 colours** of 2 bytes, also those marked 4-bit (16 rows of 16).

A colour is 5 bits each of red (bits 0-4), green (5-9) and blue (10-14); bit 15 is never set **(ROM)**. To show it,
widen each part with `(c << 3) | (c >> 2)`.

**Transparency: index 0 of a tile's row (4-bit) or of the palette (8-bit) is transparent**, for screens and sprites
(GBATEK). Its stored colour is only a filler, often magenta. There is no alpha.

### 2.4 Screens: `.nsc`

This is **not** the `NSCR` format that common tools read. The file type is `NCSC`, which looks like the drawing tool's own
format (it records the tool's grid and a relative path), and the game walks the blocks itself (`MapScreen::load`,
`map_screen.cpp:84-130`). **(ROM)** All 115 files have version 0x0102 and the same seven blocks:

| Block | Data | Read by the game |
|---|---|---|
| `SCRN` | width, height in tiles (u32 each), two u32, then width x height **u16 entries** | yes |
| `ESCR` | the same header, then **u32 entries** | only when the screen has more than 0x400 tiles (`:109`): never **(ROM)** |
| `CLRF` | width, height, one bit per tile | no |
| `CLRC` | u32, 0 | no |
| `GRID` | 16 bytes, the same in every file | no |
| `LINK` | path of the character file it was drawn with, ending in a zero byte and zero-padded to 4 bytes | no; useful for checking (3.2) |
| `CMNT` | u32, 0 | no |

**(ROM)** Every screen is 32 x 24 tiles, 256 x 192 pixels: exactly one DS screen. The first extra `SCRN` word is
always 0; the second is 1 for 8-bit tiles and 0 for 4-bit ones.

`SCRN` entry (`placeTiles`, `src/graphics/visual2d_tile_map_context.cpp:473-571`):

| Bits | Field |
|---|---|
| 0-9 | tile number in the character file |
| 10 | flip left-right |
| 11 | flip top-bottom |
| 12-15 | colour row (4-bit tiles). For 8-bit tiles the game ignores it (`:523`); always 0 **(ROM)** |

The entry 0xFFFF is an empty field: the game skips it (`visual2d_tile_map_context.cpp:142,507`). None occurs **(ROM)**;
`tmds-core` draws the tile it names.

`ESCR` entry: tile number in bits 0-15, colour row in 16-19, flips in 26 and 27 (`:527-557`). **(ROM)** In all 115
files it describes the same picture as `SCRN`. A decoder should read `SCRN`, and check `ESCR` against it.

### 2.5 Cells: `.NCER`

A **cell** is one picture made of one or more hardware objects (OBJ). Block `CEBK`:

| Offset | Size | Field | (ROM) |
|---|---|---|---|
| 0x00 | 2 | number of cells | 1-256 |
| 0x02 | 2 | bit 0: cells have a bounding box | always 1 |
| 0x04 | 4 | offset of the cells | 24 |
| 0x08 | 4 | mapping: unit of a tile number is `32 << n` bytes | 0 (40 files) or 3 (5 files) |
| 0x0C | 4 | offset of the transfer table | never 0 |
| 0x10, 0x14 | 4 + 4 | string and user data, 0 | 0 |

- **Cell**, 16 bytes: OBJ count u16, attributes u16, offset u32 of its first OBJ, then the box as four s16: **max x,
  max y, min x, min y**. The offset counts from the end of the cell array.
- **OBJ**, 6 bytes: three u16, the DS's OBJ attributes 0-2 (below).
- **Transfer table:** largest size u32, offset u32 (8), then per cell offset u32 and size u32: **which bytes of the
  `.NCGR` data belong to this cell**. Tile numbers count from there, not from the start of the file
  (`Visual2dSpriteContextFast::getCellChars`, `src/graphics/visual2d_sprite_context_fast.cpp:854-871`; `drawCell`,
  `:949-1214`).

| Attribute | Bits | Meaning |
|---|---|---|
| 0 | 0-7 | y, signed (-128..127) |
| 0 | 13 | 1 = 8-bit tiles, 0 = 4-bit |
| 0 | 14-15 | shape |
| 1 | 0-8 | x, signed (-256..255) |
| 1 | 12, 13 | flip left-right, top-bottom |
| 1 | 14-15 | size |
| 2 | 0-9 | tile number |
| 2 | 10-11 | priority: **replaced by the game** with the sprite's own (`:1163`) |
| 2 | 12-15 | colour row (4-bit only) |

Shape and size give the pixels (`objWidths`, `objHeights`, `:151-153`): shape 0: 8x8, 16x16, 32x32, 64x64; shape 1
(wide): 16x8, 32x8, 32x16, 64x32; shape 2 (tall): 8x16, 8x32, 16x32, 32x64.

**Drawing a cell.** x and y are relative to the sprite's position. Tiles run left to right, then down, within each OBJ (1D
mapping). **The first OBJ is in front**, so draw them last to first; 12 cells have overlapping OBJs **(ROM)**.

**(ROM)** No OBJ in any file is flipped, mosaic, semi-transparent, rotated or scaled, and no code sets the sprite's
own flip or rotate/scale flags, so no sprite in the game is ever flipped, scaled or rotated. The box is exactly the
extent of the visible pixels, maximum included, in all 1903 cells that show any. The two other blocks, `LABL` and
`UEXT`, hold one unused label and a zero.

### 2.6 The five files with 256-byte units (ROM)

`Editor/Coppers`, `Editor/Divider`, `FE/DataFilters_1Bit`, `FE/WifiConnectionFrames` and `HUD/SplitTimeSprites` have
mapping 3. Their tile numbers count 256-byte units, and a viewer must use `number x 256`. The game always counts
32-byte units (`:1140`). That is harmless: the three files it uses have only one OBJ per cell, always with number 0;
the other two are unused.

### 2.7 Animations: `.NANR`

Block `ABNK`: sequence count u16, frame count u16, then offsets u32 of sequences, frames and results, and two u32 (0).
A sequence is 16 bytes: frame count u16, loop start u16, type u32, play mode u32 (2 = loop forward), offset u32. A
frame is 8 bytes: result offset u32, duration u16 in 1/60 s, u16 filler. A result is the cell number u16.

**(ROM) All 45 are the drawing tool's empty default:** one sequence of one frame, 4/60 s long, showing cell 0 (cell 1 in
`FE/ShopSprites` and `HUD/HUD_Small`).

**And the game never plays them.** An animation is loaded only for a sprite marked animated
(`Visual2dSpriteContextFast` constructor, `:214-227`). A button's sprite gets its mark from the UI sprite table
(`createNodeSpriteVisual`, `src/menus/ui_factory.cpp:186-195`), where it is 0 in all 162 entries
(`UiSpriteTable::fillUiSprites`, `src/menus/ui_sprite_table.cpp:118-307`). The functions that switch a button between
its states also set the mark, from the same zero flag (`MenuNode`, `src/menus/menu_node.cpp:38-58`), and every other
sprite sets a fixed cell. All movement in the game comes from code (4).

## 3. How files belong together

### 3.1 In short

| To draw | Tiles | Arrangement | Colours |
|---|---|---|---|
| A screen from `FrontEnd`, `Firebrand`, `Focus`, `LBNintendo` | `<name>.NCGR` | `<name>.nsc` | `<name>.NCLR` |
| A screen from `Editor` or `hud` | `<name>.NCGR` | `<name>.nsc` | a **shared** palette, named by the code (3.3) |
| A sprite | `<name>.NCGR` | `<name>.NCER` | the **screen's** sprite palette (3.4) |

### 3.2 Tiles, screens, cells: always the same name

- `Visual2dMap`'s constructor gives one name to all three parts (`src/graphics/visual2d_map.cpp:22-28`). The front
  end's `showBackground` and `fadeToBackground` do the same (`src/overlay3/background_crossfader.cpp:77,148`), and so
  does the editor (`editorUiBuild`, `src/overlay2/ov002_editor_ui.cpp:653`). Only the palette is ever replaced
  (`setMapPalette`, `src/menus/menu_screen.cpp:209`).
- Every sprite takes cells and characters from one name (`src/graphics/visual2d_sprite.cpp:23-29`; `layoutText`,
  `src/menus/font.cpp:108-109`; the HUD parts set both to the same name).

**Certain.** An independent check **(ROM)**: the path in the `LINK` block names the screen's own character file in 114
of 115 files. The exception is `Editor/Screen/SaveDataTop.nsc`, a copy of `SaveDataTopBG.nsc` without tiles of its
own; use `SaveDataTopBG.NCGR`. No screen refers to a tile its file lacks, and no cell needs more bytes than its
transfer entry has.

### 3.3 Palettes of screens

**Own palette.** All 87 `FrontEnd`, `Firebrand`, `Focus` and `LBNintendo` screens, `Editor/EditorBottomBG`
(`ov002_editor_ui.cpp:749-754`), and the unused `Editor/HelpTopMockUp` and `Editor/tm_top_logo`.

**Shared palette, from code:**

| Screen | Palette | Where |
|---|---|---|
| `Editor/ContextSensitiveTopBG` | `Editor/Help_All` | `editorUiBuild`, `ov002_editor_ui.cpp:660-670` |
| `Editor/PauseTopBG`, `Editor/NameEntryBottomBG` | `Editor/Help_All` | `src/menus/file_name_entry_screen.cpp:67-70` and the other save screens; `RaceHud::load`, `src/overlay2/ov002_race_hud.cpp:620-623` |
| `hud/SoloHUDBottomScreen`, `HotseatHUDBottomScreen`, `MultiHUDBottomScreen`, `BlankTextStrip`, `BlankTextStrip2` | `hud/HUD_palette` | `RaceHud::load`, `:624-676` |
| `hud/PauseBottomScreen` | `hud/HUD_palette8bit` | `MenuScreen::bottomScreenPalette`, `src/menus/menu_screen.h:204-205` |
| `hud/SingleMultiCardEndofRaceBottomBG` | `hud/HUD_palette8bit` | `src/menus/race_result_screens.cpp:249-250` |

`HUD_palette` and `HUD_palette8bit` are identical, and both are 4-bit **(ROM)**.

**Not determined by code.** These 15 screens are named by no code, not even in the Download Play programs (7), and have
no palette of their own. "Looks right" is a
judgement by eye:

| Screen | Suggested palette | Confidence |
|---|---|---|
| `Editor/LoadTrackDataTopBG`, `SaveDataTopBG`, `SaveDataTop` (8-bit) | `Editor/HudBottomScreenBG` | looks right; it is the only 8-bit editor palette, and nothing else claims it |
| `Editor/ExitEditorTopBG` | `Editor/Help_All` | looks right |
| `Editor/SaveTopBG`, `GenericBG`, `ClearAllTopBG` | `Editor/Help_All` | plausible: the same design as `ContextSensitiveTopBG` |
| `hud/MultiHUDBottomScreenB`, `HotseatEndofRaceBottomBG`, `SingleMultiCardBottomBG` | `hud/HUD_palette` | plausible: the same design as the used ones |
| `Editor/BlankTopBG`, `SaveLoadDataTopBG`, `EditorBottomBG_1bit`, `GenericSixButtonBottomBG_1bit`, `hud/GenericSixButtonBottomBG_8bit` | none | unknown; `EditorBottomBG` and `HUD_palette` are visibly wrong for the third and the last |

A viewer should show these with the suggestion (grey levels for "none"), say that the palette is a guess, and let the
user choose another.

### 3.4 Palettes of sprites

**The rule.** Each DS screen has one 256-colour sprite palette, and every sprite on that screen uses it. A screen's
code loads it with `setSpritePalette` (`src/graphics/graphics_manager.cpp:2604-2618`). The palette name stored in the
sprite itself is used only if nothing has loaded one yet (`drawCell`, `visual2d_sprite_context_fast.cpp:1047-1053`).
So the name `fonts/cell/font`, which all interface sprites carry, normally has **no effect**.

| Where | Main screen | Sub screen | Code |
|---|---|---|---|
| Front end | `FE/Cell/FrontEnd` | `FE/Cell/FrontEnd` | `FrontEndScreen::enter`, `src/overlay3/front_end_screen.cpp:129-130`; `src/overlay3/vehicle_select.cpp:170-171`; `src/overlay3/scrolling_text_base.cpp:83-84` |
| Race and its menus; editor test drive | `HUD/Cell/HUD_UI_palette` | `HUD/Cell/HUD_UI_palette` | `raceHudLoadPalette`, `ov002_race_hud.cpp:310-314`, called again whenever the lower HUD is shown (`:958-959`) |
| Track editor | `Editor/Cell/EditorStadium`, `EditorDesert` or `EditorRally` | `Editor/Cell/EditorTop` | `editorUiBuild`, `ov002_editor_ui.cpp:658,691` |
| Editor menus, seven of them (below) | `FE/Cell/FrontEnd` | `Editor/Cell/EditorTop` | `MenuScreen::enter`, `src/menus/menu_screen.cpp:148-151` |
| Every other menu opened from the editor; pause in a puzzle or an editor test drive; editor test result | `FE/Cell/FrontEnd` | `FE/Cell/FrontEnd` | the same, with the base class's names (`menu_screen.h:206-207`); `ov002_editor_test_drive.cpp:211,239-244`; `ov002_pause_screen.cpp:166-168` |
| Puzzle result | `FE/Cell/FrontEnd` | `HUD/Cell/HUD_UI_palette` | `PuzzleResultScreen`, `src/menus/race_result_screens.cpp:169-173,958-960` |
| Loading screen | `Frontend/Cell/Loading`, partly recoloured (4) | unchanged | `Application::showLoadingScreen`, `src/core/application.cpp:310-350` |

`MenuScreen::enter` loads palettes only when the menu is opened from the editor (state 86), which includes its test
drives, or when the menu asks for it; otherwise it keeps what is there, so menus in an ordinary race keep the HUD's. The
seven menus with `EditorTop` override `topScreenCells`: clear all, editor message, load confirm, quit, quit and save,
track check and track settings.

**Which one for a given file:**

| Sprites | Palette | Certainty |
|---|---|---|
| `Frontend/Loading` | its own | certain |
| `HUD/HUD_Small`, `SplitTimeSprites`, `UpDownSprites` | `HUD_UI_palette` | certain: the HUD parts name it (`src/hud/*.cpp`) and the race loads it |
| `Editor/<Env>Blocks`, `<Env>Folders` | `Editor<Env>` | certain (`ov002_editor_ui.cpp:94-113`) |
| `Editor/ContextSensitiveSprites`, `MemoryUsage` | `EditorTop` | certain: only on the sub screen (`:674-687`) |
| `Editor/EditorSprites`, `EditorLeftRightButtons` | `Editor<Env>` | certain: only on the main screen (`:692-800`) |
| `Editor/A` | `FE/FrontEnd` | certain: only the result of an editor test drive shows it (`src/menus/race_result_screens.cpp:1035`; `MenuScreen::makeABButtons`, `menu_screen.cpp:574-583`), and coming from the editor loads that palette (`:148-150`) |
| other `HUD/*` | `HUD_UI_palette` | by folder; the colours look right for all |
| other `FE/*` | `FE/FrontEnd` | by folder; the colours look right for all used ones. `arrows_cursor`, `Wireless` and `WifiConnectionFrames` are identical with `HUD_UI_palette` **(ROM)**. `UpDownMenuButtons_1bit` (the list arrows of the menus in a race and in the editor, `menu_screen.cpp:546-557`) takes the palette of the screen with the items: `HUD_UI_palette` in a race, `FE/FrontEnd` in the menus opened from the editor, never `EditorTop`, which only their other screen has (`MenuScreen::enter`, `:149-166`) |
| `Editor/Coppers` (unused) | `EditorTop` | a guess by eye: medals in bronze, silver and gold; wrong with every other palette |
| `Editor/Divider` (unused) | `EditorStadium` or `EditorRally` | a guess by eye: the others give the line a coloured edge |
| `FE/LargeCopperSprites` (unused) | `FE/FrontEnd` | a guess by eye: medals and cars look right, but the background is magenta |
| `Fonts/Font24` (unused) | as the other fonts | a guess: nothing shows it |
| `Fonts/*` | any of them | certain: **row 0 is the same in every palette above except `Loading`** **(ROM)** |

`HUD_UI_palette` and `EditorTop` repeat some of `FrontEnd`'s 16 rows (0, 1, 3-6 and 0, 1, 3-5) **(ROM)**, so text looks
the same in the race. Most 8-bit sprites need all rows and come out garbled with another palette. Unused palettes:
`Editor/FrontEnd` (identical to `FE/FrontEnd`), and `EditorDesert4bit` and `EditorRally4bit` (the same colours as the
ones without `4bit`).

**The table of interface sprites** (`UiSpriteTable`, 162 entries: file, size, cells). A name in it does not mean that the
sprite is seen: some code must ask for the entry by its number (`makeEntryNode`, `makeButton`, `makeSilentButton`,
`getSpriteEntry`, the button functions of `ui_sprite_table.cpp:320-363`, or a menu item's `sprite`; a menu item's
`sprite2` is always 0). A test looks for all of them.

| File | Entries asked for | Never asked for |
|---|---|---|
| `FE/Wireless` | 1; 3, 7, 11, 15, from which the link level counts up (`FrontEndScreen::update`, `front_end_screen.cpp:148-160`) | - |
| `FE/arrows_cursor` | 19-22, 130, 131 | - |
| `FE/AB`, `Editor/A`, `FE/LR` | 23, 25; 24; 26, 27 | - |
| `FE/BottomBarSprite`, `FE/TopBarSprite` | 28, 29: the credits only (`ScrollingTextScreen::enter`, `src/overlay3/scrolling_text_base.cpp:63-74`) | - |
| **`FE/ShopButtons`** | - | **30-33** |
| `FE/UpDownMenuButtons`, `_1bit` | 34-37; 38-41 | - |
| `FE/MenuIcons` (does not exist) | - | 42-96 |
| **`FE/ShopSprites`** | - | **97-99** |
| `Editor/EditorSprites`, `EditorLeftRightButtons`, `ContextSensitiveSprites`, `MemoryUsage` | 100-116, 120-124; 118, 119; 125; 117 | - |
| `FE/NameEntryBGSprites`, `FE/LanguageSelectHighlight` | 126-129; 132 | - |
| `FE/Coppers`: **medals**, not coins | 133-138 (`drawMedalCounts`, `front_end_screen.cpp:319-339`; `ChallengeSelectScreen::makeMedalNodes`, `challenge_select.cpp:738-768`) | - |
| `HUD/Coppers`: medals and a stopwatch | 139 (stopwatch), 142-146 (`RaceResultScreen::addMedalIcon`, `race_result_screens.cpp:488-505`; the ghost choice) | - |
| `HUD/AB`, `HUD/PauseDividers` | 140, 141; 148 | 147 |
| `FE/DataFilters_1Bit` | 149-152, 156-159 | 153-155 |
| `FE/PlayerIcon`, `FE/WifiConnectionFrames` | 160; 161 | - |

The game's money, the Coppers, has no picture: it is always text (`RaceResultScreen::addCoppersText`). The medal with a
green ring is the author's, which the texts call the Firebrand medal.

**Colour offset.** Code can add 0-15 to an OBJ's colour row (`paletteOffset`, `drawCell`, `:1139`). For 4-bit sprites
this recolours them; for 8-bit ones it does nothing. Text uses it (5.3), and so does the selected row's bar in hot
seat (offset 2, `src/hud/hot_seat_panel.cpp:497,508`).

### 3.5 Block and folder icons

The cell number in `Editor/<Env>Blocks` **is the piece id** ([track-pieces.md](track-pieces.md) 1.7;
`ov002_editor_ui.cpp:1295`), and a folder's icon is a cell of `Editor/<Env>Folders` (`:1292`). **(ROM)** Every Stadium
and Desert piece has a visible icon. 88 Rally pieces have a blank or empty cell: they are all pillar parts
(`PillarList`), which the game places by itself. So 314 of the 402 pieces have an icon **(ROM)**. The number 255 stands
for a folder in the folders' lists (`editorUiShowFolder`, `:1290-1296`).

### 3.6 Whole menu screens

A full screen is a **background** (certain, below) plus **texts, buttons and icons placed by each screen's own code**.
No file describes that layout. The backgrounds in pairs, top and bottom (names from `FrontEnd/Screen`):

| Screen | Top | Bottom |
|---|---|---|
| Main menu | `ConceptTopBG` | Six |
| Language | `EnglishUSTopBG`, `EnglishUKTopBG`, `FrenchTopBG`, `GermanTopBG`, `ItalianTopBG`, `SpanishTopBG` | `LanguageSelectUSBottomBG` in the US, else `LanguageSelectBottomBG` |
| Profile | `ProfileTopBG` | `GenericThreeButtonBottomBG` to choose, then Six |
| Name entry | `NameEntryTopBG` | `NameEntryBottomBG` |
| Solo | `GameModeTopBG` | Six |
| Difficulty: race, puzzle, platform | `RaceTopBG`, `PuzzleTopBG_B`, `PlatformTopBG_B` | Six |
| Environment | `EnvironmentTopBG` | Six |
| Track choice | `StadiumTopBG`, `DesertTopBG`, `RallyTopBG`; `PuzzleTopBG`; `PlatformTopBG` | Six |
| Editor menu, time of day | `EditorTopBG`, `SunsetTopBG` | Six |
| Load a track | `SaveLoadChallengeTopBG` | `ShopFourButtonBottomBG` |
| Options; sound, display, controls | `OptionsTopScreenBG`; `SoundTopBG`, `DisplayTopBG`, `ControlsTopBG` | Six; Blank |
| Delete data | `DeleteGameDataTopBG` | `GenericBlankBottom_1Bit` |
| Statistics; its pages | `ResultsTopBG`; `GenericBlankTopBG_B` | Six; `GenericBlankBottomBG_B` |
| Shop; confirm a track; not enough Coppers for one | `ShopTopScreenBG` | Six; `GenericBlankBottom_1Bit`; Blank |
| Shop with a 3D view | `BlankTopBG_1Bit` behind the model | `GenericSixButtonBottomBG_1Bit`; `BlankConfirmScreen_1Bit`; `GenericBlankButtonBG_1Bit` |
| Vehicle select | `VehicleSelectTopBG` | `VehicleSelectBackground` over the 3D view |
| Multiplayer; hot seat | `MultiplayerTopBG`; `HotSeatTopBG` | Six or Blank; Blank |
| Sharing: choose a track; send or receive | `NetworkTopBG`; `SendTrackTopBG` | `ShopFourButtonBottomBG`; Blank |
| Credits | `CreditsTopBG` under `TileMapOverlayBG` | `CreditsBottomBG` |

"Multiplayer" with Blank is a network game being joined or set up (`NetworkLobbyScreen` and four more). A message changes
only the bottom screen, to Blank (`MessageScreen`).

**Screens nothing opens**, so their pictures are never seen:

- `DataShareConfirmScreen` (0x49) with `DataShareTopBG` and `GenericBlankTopBG`. Only the items of `ShareHostScreen` could
  lead there, when it was not opened by `SendTrackScreen` (`ShareHostScreen::itemScreen`,
  `src/overlay3/share_host_menu.cpp:92-94`), but nothing else opens it (`SendTrackScreen::enter`,
  `src/overlay3/send_track_send.cpp:94-99`). `GenericBlankTopBG` has one more user, `QuickRaceDoneScreen`, behind the flag
  `frontEndBackgrounds`, which is only ever set to 0 (`src/overlay2/ov002_quick_race_done_screen.cpp:62,101`).
- `DeleteDataMenuScreen` (0xc): the options go straight to the question (`src/overlay3/options_menu.cpp:95`).
- `MultiplayerRecordsScreen` (0x4b), whose pictures do not exist (7).

**Only for a European version:** `EnglishUKTopBG`, `GermanTopBG`, `ItalianTopBG` and `LanguageSelectBottomBG`. The code
picks them when the region is not 1 (`LanguageSelectScreen::topScreenBackground` and `bottomScreenBackground`,
`src/overlay3/language_select.cpp:159-191`; in region 1 the only flags are English, French and Spanish, `:116-121`), and
this ROM's region is always 1 ([strings.md](strings.md) 5). So they are named by code and never seen.

"Six" is `GenericSixButtonBottomBG` and "Blank" is `GenericBlankButtonBG`. Each pair comes from the class's
`topScreenBackground` and `bottomScreenBackground` in `src/overlay3/`. Start-up shows, in the US, `LBNintendo`;
`FocusSplash` + `Nadeo`; `AtlusLogoBG` + `LegalBottomBG`; `Firebrand` + `OctaneEngine`, 2 s each (`SplashScreen`,
`src/overlay3/splash_screens.cpp:65-86,123`).

**Transparent areas** show what lies behind: in the 3D modes the scene or another layer, else one plain colour. That
colour is white on the sub screen (`setupTextLayer`, `graphics_manager.cpp:1733`) until a 3D-mode screen loads its
palette over it, which makes it that palette's colour 0. Of the front end's 8-bit backgrounds in use, only six have
transparent pixels **(ROM)**: `ControlsTopBG`, `SoundTopBG`, `SendTrackTopBG`, `ShopTopScreenBG` (one pixel) and the
never shown `MainMenuTop2BG` and `MainMenuTop3BG`; `TileMapOverlayBG` is meant to be one. Default for a viewer: a
checkerboard, with white as an option.

### 3.7 4-bit or 8-bit: the display mode

| Mode (`setDisplayMode`, `graphics_manager.cpp:1204`) | Used by | Backgrounds | Sprites |
|---|---|---|---|
| 4 | front end (`src/core/front_end_mode.cpp:89`) | 8-bit, one **extended palette** of 256 colours per layer (`flushTileMap`, `visual2d_tile_map_context.cpp:652-690`) | both depths, ordinary palette |
| 1 | race, editor, 3D shop and vehicle screens | 4-bit, 16 rows shared by the whole screen | both depths, ordinary palette |

**(ROM)** Each file's depth fits the mode it is shown in. A viewer can ignore modes: an extended palette only avoids
clashes between layers, and the colours are the file's own. Sprites never use extended palettes. In mode 1 the game
may move a map's rows to free places (`showTileMap`, `:148-172`); the picture does not change.

## 4. Movement and timing

The display runs at **59.83 frames per second** (GBATEK). "Update" below is one pass of the game's loop: one frame,
unless the game falls behind.

| What | Rule | Code |
|---|---|---|
| **Loading ring** | `Frontend/Loading` cells 0-5, a new one every 4 display frames, looping: 24 frames, 0.40 s | `vblankHandler`, `src/core/nitro_main.cpp:260-283` |
| ... its colour | row 0 to 14 and back, one step per frame; the rows are computed as a fade between two tints of the file's row 0, chosen by environment, network or saving. Colours 0-2 stay | the same; `setLoadingSprites`, `graphics_manager.cpp:2045-2182` |
| Waiting icon | `FE/WifiConnectionFrames` cells 0-2, 13 updates each, looping | `FrontEndScreen::update`, `front_end_screen.cpp:161-174` |
| Signal icon | a base cell of `FE/Wireless` + link level (0-3): not a timed animation | `:148-160` |
| Selection arrows | **lower (touch) screen only:** sprite colours 109, 110 and 111 run through a 16-step cycle between blue and cyan, one step every 4 updates (64 in all). Only cells 0, 3, 4 and 5 of `FE/arrows_cursor` use them among `FE` sprites **(ROM)** | `frontEndCyclePalette`, `:347-370`; `cyclePalette`, `menu_screen.cpp:722-745` |
| Background change | cross-fade in 9 updates (6 for languages, 19 at start-up) | `fadeToBackground` callers |
| Buttons | a cell each for idle, selected, pressed and disabled; 255 = hidden | `SpriteEntry`, `ui_sprite_table.cpp:31-46` |

`FrontEndScreen::cycleTopBackground` (`:294`) would swap the main menu's top picture every 1000 updates, but nothing
turns it on.

## 5. Fonts

### 5.1 Files and lookup

`loadFonts` (`src/menus/ui_factory.cpp:54-80`) reads five tables from `Scripts/config/ui`: `font20`, `font28`,
`font32`, `font40`, `font48`. Each has `resource` (the sprite name, `Fonts/Cell/Font<n>`), `height`, `spaceWidth`,
`upperCaseOnly`, and `glyphs`, a list of {character, width}.

- The character is one byte, **Latin-1** ([strings.md](strings.md) 6).
- **A glyph's cell number is its position in the list**, in the table's walk order. **(ROM)** All five list the same
  148 characters in the same order, and each file has exactly 148 cells.
- Advance = the listed width **+ 1** (`Font::Font`, `src/menus/font.cpp:14-16`). A space advances by `spaceWidth` alone.
- `upperCaseOnly` would draw small letters as capitals; it is false in all five **(ROM)**.

| (ROM) | Line height | Space | Widest | Rises above / drops below the baseline |
|---|---|---|---|---|
| Font20 | 12 | 4 | 13 | 12 / 3 |
| Font28 | 16 | 8 | 19 | 22 / 4 |
| Font32 | 18 | 10 | 23 | 20 / 4 |
| Font40 | 24 | 10 | 30 | 26 / 14 |
| Font48 | 26 | 10 | 36 | 31 / 8 |

The number in the name is not the pixel height. `Font24` (159 cells) is not in the script and not used, so **its
characters are unknown**.

### 5.2 Laying out text

`layoutText` (`src/menus/font.cpp:65-209`):

1. A glyph's cell is placed at (x, y), where **y is the baseline**; then x grows by the advance.
2. A character without a glyph is drawn as **`1`**. A line feed starts a new line.
3. When x passes the right edge, the line breaks after the last space; a word too long for a line is cut. The next
   line is `height` lower.
4. Each line is moved left by half its width (centred) or all of it (right-aligned).
5. The block's height is the line height times the number of lines. All glyphs then move vertically (`:196-208`):
   alignment 0: not at all, so y is the first baseline; 1: down by line height - height / 2; 2: up by height - line
   height, so y is the **last** baseline.

Three quirks, all because a character without a glyph has a listed width of 0 and so an advance of 1. No text in the
`.str` files has a character without a glyph (the second quirk) **(ROM)**; the others depend on line feeds and widths.
No text of the ROM has a line feed, so the quirks after one occur only in texts the program builds itself.

- After a line feed the next line starts 1 pixel to the right.
- When a line breaks, the word carried to the next line is laid out again with each character's own advance (`:168-174`).
  A character without a glyph then advances by 1 instead of by the width of the `1` drawn for it, so the next one
  overlaps it.
- **A word wider than the line, straight after a line feed**, leaves an empty line. On the next one its second letter is
  drawn 1 pixel from the first, and the others a letter too far left. The search for the last space also stops at the
  line feed (`:120-124`), so the word is carried over with the line feed in front, and laying it out again gives the
  line feed a letter's place (`:168-174`).

### 5.3 Colours

The glyphs are 4-bit in row 0. The offset picks another row of the **screen's** palette (3.4): 0 normal, 1 disabled
(`menu_screen.cpp:667,712`), 4 the local player's name (`src/hud/network_panel.cpp:150`), 7 HUD messages
(`src/hud/hud_messages.cpp:68`).

**There are no icons inside texts.** `layoutText` has no escape codes, and `[%uc]` in the profile screen is ordinary
text. Medals and buttons are separate sprites. The race clock draws its digits with cells of `Font40` or
`Font28` directly (`src/overlay2/ov002_hud_timer.cpp:33-35`).

**(ROM) Glyph defects**, to be shown as they are: `&` is only a line one pixel high at the baseline **in all five
fonts**, and `]` in Font40 sits about a third of a line too low. In Font48, `~` has a second OBJ at tile number 2, but a
screen with 128 KiB of sprite memory can address only multiples of 4 (`:1140`; `graphics_manager.cpp:1625-1626`). By the
code, its right end is drawn from the wrong tile on both screens of the front end and on the sub screen in the race,
editor and 3D shop modes.

### 5.4 Built-in debug font

`fontNcgr` and `fontNclr` (`src/graphics/embedded_font_data.cpp`) are an ordinary `.NCGR` and `.NCLR` inside the ARM9
program, 128 tiles of 8 x 8, for a debug text layer (`loadFont`, `graphics_manager.cpp:1692`; `charToGlyph`, `:276`).
No screen prints with it. Leave it out.

## 6. Download Play icon and banner

- `download.char`: 512 bytes, 16 tiles of 4-bit, 4 x 4 tiles = **32 x 32 pixels**. `download.plt`: 16 colours. Neither
  has a header. The game passes both names to Nintendo's Download Play library (`WirelessLayer::setDownloadGameInfo`,
  `src/network/wireless_layer.cpp:2675,2716-2717`).
- **(ROM)** Both are identical to the icon in the ROM's own banner and to those in `download.srl` and
  `downloadus.srl`: the "TM" logo.
- **There is no title bitmap.** The title is text: `NetDownloadTitle` and `NetDownloadDesc` in the string tables, and
  the banner's title. The banner (offset at 0x068 of the header, [nds-rom.md](nds-rom.md)) is version 1: CRC, the same
  512 + 32 bytes at +0x20, then six titles of 128 UTF-16 units from +0x240 (GBATEK). Its CRC is correct **(ROM)**.

## 7. Census (ROM)

**All 468 files decoded; every byte belongs to a field, or is padding of a known value.** No overlaps, no trailing bytes.

| Type | Files | Bytes | Depth 4 / 8 | Notes |
|---|---|---|---|---|
| `.NCGR` | 158 | 5 307 776 | 51 / 107 | maps 34 / 80, sprites 17 / 27 |
| `.NCLR` | 105 | 57 960 | 20 / 85 | 552 bytes each |
| `.nsc` | 115 | 560 680 | - | 34 use flips; `ESCR` equals `SCRN` in all |
| `.NCER` | 45 | 73 335 | - | 2 245 cells, 2 556 OBJs, at most 16 in a cell |
| `.NANR` | 45 | 4 995 | - | 111 bytes each, all empty defaults |

- **Padding:** 2 zero bytes after the OBJs in 12 `.NCER`; 2 bytes 0xCC after the result in every `.NANR`.
- **Cells:** 156 have no OBJ (the last 52 of each `<Env>Blocks`); 185 have OBJs but no visible pixel (blank icons in
  `Rally*` and `Stadium*`).
- **Characters:** the cells of each sprite file cover its data exactly, one after the other.
- **Missing partner:** `HUD/TimeIcon` has no `.NCGR`. Its `.NCER` is identical to `HUD/TimerIcon`'s, so that file's
  characters fit it.
- **Identical files:** 7 palettes shared by `MultiplayerTopBG` and others; `BlankBottomBG` = `BlankTopBG`;
  `FrenchTopBG` = `ItalianTopBG` (tiles); `BlankTextStrip` = `BlankTextStrip2` (tiles); a few pairs of palettes.
- **Named by no code:** 50 names, 125 files, 1.49 MB: drafts such as `HelpTopMockUp`, `ConceptBottomBG`, `Shop3DTopBG`
  and `SunriseTopBG`, the logo screen `tm_top_logo`, `LicenceAtlusBG`, `Editor/Coppers`, `Editor/Divider`,
  `FE/LargeCopperSprites`, `Fonts/Font24`. Found by searching the ARM9 program, both game overlays and all Lua chunks
  for each name, and the unpacked programs of `download.srl` and `downloadus.srl`, which name none of them either.
- **In Download Play:** each of the two programs carries its own packed file system with 156 and 162 of these 2D files.
  All are identical to the ones here, except `LicenceAtlusBG` (tiles and palette) in the US one. 13 and 14 of the 50
  unused names are packed there too, still unused.
- **Named but never seen:** `MainMenuTop2BG` and `MainMenuTop3BG` (4); the four pictures of a European version (3.6);
  `DataShareTopBG` and `GenericBlankTopBG` (3.6); `HUD/TimerIcon` (loaded, never drawn); `FE/ShopSprites` and
  `FE/ShopButtons` (in the table of sprites, never asked for, 3.4). So 104 of the 161 pictures are seen, 11 are named but
  never seen, and 46 are named by no code.
- **Named but absent:** `FE/Cell/MenuIcons` (55 entries of the UI table), `FE/Screen/ReputationRecordsTopBG` and
  `GenericBottomBG` (the multiplayer records screen), `HUD/Screen/Background`.

## 8. What a viewer can show

| View | Certainty |
|---|---|
| Every screen in colour, at 256 x 192, with a list by menu | certain, except the 15 of 3.3 |
| **Menu backgrounds as pairs**, top above bottom, titled by menu (3.6) | certain |
| Sprite sheets: every cell with its number, plus one cell enlarged with its OBJ outlines | certain; colours as in 3.4 |
| Button states side by side; medals, signal levels, HUD digits | certain |
| Loading ring, waiting icon and glowing arrows, moving as in the game | certain; the ring's tints come from code |
| Block icons in the block catalogue (3.5) | certain |
| **Type a text and see it in any of the five fonts**, or show any game text in its font | certain |
| Tile sheet and palette with colour values | certain |
| Whole menus with texts and buttons in place | **not recommended**: positions exist only in the code of about 80 screen classes |

Hide the `.NANR` files or say "no animation": playing them shows a still picture. Mark unused files, since visitors
enjoy them.

## 9. Open questions

1. **Palettes of 15 unused screens** (3.3). *Default: the suggestion, marked as a guess, with a palette chooser; grey
   levels for the last five.*
2. **Sprites assigned by folder or by eye** (3.4). *Default: as listed there, with a chooser listing the seven loaded
   palettes.*
3. **Colour behind transparent pixels** (3.6), and what the main screen shows there in the front end, was read from
   code and not compared with the running game. *Default: checkerboard, switchable to white.*
4. **Colour widening.** The DS's screen and emulators differ slightly. *Default: `(c << 3) | (c >> 2)`, as in the rest
   of the toolkit's images.*
5. **`Font24`**: which character each cell stands for. *Default: show it as a sprite sheet only.*
6. **Extra `SCRN` words, `CLRF`, `GRID`**: meaning unknown and unused by the game. *Default: check for the known
   values, show them as raw data.*
7. **Loading ring tints**: worth reproducing? *Default: the file's own colours first; tints later, tested against
   `setLoadingSprites`.*
8. **`~` in Font48** (5.3) follows from the code and has not been seen. *Default: draw the file's glyph correctly.*

## 10. Checks for Phase B

**Corpus (L1):** every count and "all" statement in 2 and 7; tile numbers within range; `ESCR` = `SCRN`; `LINK` = own
name but for the one exception; cell boxes = visible extent; 148 glyphs and cells in five fonts, advance = right edge
of the ink (known exceptions: `-` in Font32; `-` and `/` in Font40; `&`, `-` and `2` in Font48); banner icon =
`download.char`.

**Against the game's code (L2), all small, and without hardware except the last:**

| Function | Compare |
|---|---|
| `MapScreen::load` | size and entries of all 115 screens |
| `bitmapBgDrawSprite` (`src/graphics/visual2d_tile_map_context_extended.cpp:178`) | **the best one: it draws a cell into a plain 8-bit bitmap in ordinary memory.** Compare every cell of all files with mapping 0. It takes the colour row as an argument instead of from the OBJ, ignores flips (none occur), and draws OBJs first to last, so 10 of the 12 overlapping cells look different |
| `placeTiles` with stand-in memory | the finished 256 x 192 picture of every screen, flips and rows included |
| `Font::Font`, `layoutText`, `getTextWidth` | positions and sizes for all 753 texts in 6 languages and 5 fonts, all alignments, several widths |
| `loadFonts` | the character-to-cell table |
| `setLoadingSprites` | the 15 colour rows for each tint, if implemented. It waits for the display, draws sprites and reads and writes palette memory directly (`graphics_manager.cpp:2022-2049,2147`), so it needs stand-ins and a buffer in place of that memory |

The palette rules (3) are names in code, so a reviewer checks them by reading. **Visual (L3)** in melonDS: main menu,
vehicle select, solo HUD, pause menu, editor, loading screen of each environment.

**Robustness:** bound cell, OBJ, frame and block counts by the file size before allocating; OBJ shape 3 is invalid; a
transfer range past the data, a tile number past the end, or a block of size 0 is an error, not a panic.
