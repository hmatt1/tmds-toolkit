//! The catalogue: every picture with its files, its colours and how sure each match is
//! (`docs/formats/graphics-2d.md` 3, 6, 7).

use std::borrow::Cow;

use super::names::{MENUS, Row, SCREENS, SHARED_SCREEN_PALETTES, SHARED_SPRITE_PALETTES, SPRITES};
use super::{
    Animations, CellBank, CellImage, Characters, Depth, Graphics2dError, Image, Palette, Screen,
    Sheet, compose_cell, compose_screen, compose_sheet, compose_tiles,
};
use crate::rom::Rom;
use crate::vfs::Vfs;

/// Width of a sprite sheet when nobody asks for another.
const SHEET_WIDTH: u32 = 512;

/// How sure it is that a file belongs to a picture, the surest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Certainty {
    /// The game always takes both by the same name, or the file itself names the other.
    Certain,
    /// The game's code names the file.
    FromCode,
    /// The other pictures of the same folder use it, and the colours look right.
    ByFolder,
    /// A choice by eye: nothing in the game says so.
    Guess,
    /// Nothing is known.
    Unknown,
}

impl Certainty {
    pub const ALL: [Self; 5] = [
        Self::Certain,
        Self::FromCode,
        Self::ByFolder,
        Self::Guess,
        Self::Unknown,
    ];

    /// A few words for a label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Certain => "certain",
            Self::FromCode => "from the game's code",
            Self::ByFolder => "by folder",
            Self::Guess => "a guess",
            Self::Unknown => "unknown",
        }
    }
}

/// Whether the main program uses a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Usage {
    Shown,
    /// Named by the code for a European version. This ROM always runs as the US one.
    EuropeOnly,
    /// Named by the code, but nothing ever switches to it, or opens the screen it belongs to.
    NeverSwitched,
    /// Loaded, or listed in the table of interface sprites, and never drawn.
    NeverDrawn,
    /// Named by no code.
    Unused,
}

impl Usage {
    /// Whether a player ever sees it.
    pub fn is_shown(self) -> bool {
        self == Self::Shown
    }

    /// Whether the game's code or scripts contain its name.
    pub fn is_named(self) -> bool {
        self != Self::Unused
    }

    /// A sentence for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::Shown => "used by the game",
            Self::EuropeOnly => "only for a European version: never seen in this one",
            Self::NeverSwitched => "never seen: the game does not switch to it",
            Self::NeverDrawn => "never seen: the game has it ready but never draws it",
            Self::Unused => "not used by the game",
        }
    }
}

/// Groups to browse by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Startup,
    MenuTop,
    MenuBottom,
    MenuSprites,
    Race,
    Editor,
    BlockIcons,
    Fonts,
    DownloadPlay,
}

impl Group {
    /// In browsing order.
    pub const ALL: [Self; 9] = [
        Self::Startup,
        Self::MenuTop,
        Self::MenuBottom,
        Self::MenuSprites,
        Self::Race,
        Self::Editor,
        Self::BlockIcons,
        Self::Fonts,
        Self::DownloadPlay,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Startup => "Start-up and loading",
            Self::MenuTop => "Menus, top screen",
            Self::MenuBottom => "Menus, bottom screen",
            Self::MenuSprites => "Menu buttons and icons",
            Self::Race => "Race",
            Self::Editor => "Track editor",
            Self::BlockIcons => "Block icons",
            Self::Fonts => "Fonts",
            Self::DownloadPlay => "Download Play",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageKind {
    /// A whole DS screen.
    Screen,
    /// Several pictures, the cells of one file.
    Sprites,
    /// Tiles in reading order: the Download Play icon.
    Icon,
}

impl ImageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Sprites => "sprites",
            Self::Icon => "icon",
        }
    }
}

/// Which of the ROM's two file systems a file is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Store {
    Vfs,
    NitroFs,
}

/// A file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileRef {
    pub store: Store,
    /// Lower case, as in the index.
    pub path: String,
}

impl FileRef {
    fn vfs(path: String) -> Self {
        Self {
            store: Store::Vfs,
            path,
        }
    }

    fn nitro(path: &str) -> Self {
        Self {
            store: Store::NitroFs,
            path: path.to_owned(),
        }
    }

    pub fn read<'a>(&self, rom: &Rom<'a>, vfs: &Vfs<'a>) -> Result<Cow<'a, [u8]>, Graphics2dError> {
        match self.store {
            Store::Vfs => vfs
                .read_path(&self.path)
                .map_err(|source| Graphics2dError::Vfs {
                    path: self.path.clone(),
                    source,
                }),
            Store::NitroFs => rom.file(&self.path).map(Cow::Borrowed).ok_or_else(|| {
                Graphics2dError::MissingRomFile {
                    path: self.path.clone(),
                }
            }),
        }
    }

    fn exists(&self, rom: &Rom<'_>, vfs: &Vfs<'_>) -> bool {
        match self.store {
            Store::Vfs => vfs.find(&self.path).is_some(),
            Store::NitroFs => rom.file(&self.path).is_some(),
        }
    }
}

/// A file of a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatch {
    pub file: FileRef,
    pub certainty: Certainty,
    pub reason: &'static str,
}

/// Where colours come from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PaletteSource {
    File(FileRef),
    /// Grey levels, when no palette is known.
    Grey,
}

/// A palette for a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteMatch {
    pub source: PaletteSource,
    /// Its name for a chooser, as in [`palettes`].
    pub title: &'static str,
    pub certainty: Certainty,
    pub reason: &'static str,
}

/// One picture, or one file of sprites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageEntry {
    /// The game's own name, `FrontEnd/Screen/ConceptTopBG`. Unique, also without regard to case.
    pub name: &'static str,
    /// This tool's title.
    pub title: &'static str,
    pub group: Group,
    pub kind: ImageKind,
    pub usage: Usage,
    pub tiles: FileMatch,
    /// The screen or the cells: what goes where. `None` for the icon.
    pub arrangement: Option<FileMatch>,
    /// An `.NANR` file: every one is an empty default that the game never plays.
    pub animation: Option<FileRef>,
    /// The colours to show it in first, then others the game shows it in. Never empty.
    pub palettes: Vec<PaletteMatch>,
}

/// A palette for a chooser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    pub file: FileRef,
    /// The picture's title if it is that picture's own.
    pub title: &'static str,
    /// For sprites, or for screens.
    pub for_sprites: bool,
    /// Made for several pictures: the ones worth offering.
    pub shared: bool,
    pub usage: Usage,
}

/// The backgrounds of a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuScreens {
    pub title: &'static str,
    /// [`ImageEntry::name`] of the top and bottom screen. Start-up's first page has nothing below.
    pub top: &'static str,
    pub bottom: Option<&'static str>,
}

/// The two trees.
#[derive(Clone, Copy)]
enum Tree {
    Maps,
    Sprites,
}

/// Only the folder `common` exists, so no picture depends on the language.
fn path(tree: Tree, name: &str, extension: &str) -> FileRef {
    let tree = match tree {
        Tree::Maps => "2dmaps",
        Tree::Sprites => "2dsprites",
    };
    FileRef::vfs(format!(
        "graphics/{tree}/common/{}.{extension}",
        name.to_ascii_lowercase()
    ))
}

const SAME_NAME: &str = "the game gives tiles and arrangement one name";

fn same_name(file: FileRef) -> FileMatch {
    FileMatch {
        file,
        certainty: Certainty::Certain,
        reason: SAME_NAME,
    }
}

fn shared_palette(
    tree: Tree,
    name: &'static str,
    certainty: Certainty,
    reason: &'static str,
) -> PaletteMatch {
    let title = SHARED_SCREEN_PALETTES
        .iter()
        .chain(&SHARED_SPRITE_PALETTES)
        .find(|(n, ..)| *n == name)
        .map_or(name, |(_, t, _)| t);
    PaletteMatch {
        source: PaletteSource::File(path(tree, name, "nclr")),
        title,
        certainty,
        reason,
    }
}

const HELP: &str = "Editor/Screen/Help_All";
const HUD: &str = "hud/Screen/HUD_palette";
const HUD_8BIT: &str = "hud/Screen/HUD_palette8bit";
const EDITOR_8BIT: &str = "Editor/Screen/HudBottomScreenBG";

/// The colours of a screen (3.3).
fn screen_palette(name: &'static str, title: &'static str) -> PaletteMatch {
    use Certainty::{FromCode, Guess};
    let same_design = "a guess: the same design as a screen that uses it";
    let (palette, certainty, reason) = match name {
        "Editor/Screen/ContextSensitiveTopBG" => (HELP, FromCode, "named by editorUiBuild"),
        "Editor/Screen/PauseTopBG" | "Editor/Screen/NameEntryBottomBG" => {
            (HELP, FromCode, "named by the save and pause screens")
        }
        "hud/Screen/SoloHUDBottomScreen"
        | "hud/Screen/HotseatHUDBottomScreen"
        | "hud/Screen/MultiHUDBottomScreen"
        | "hud/Screen/BlankTextStrip"
        | "hud/Screen/BlankTextStrip2" => (HUD, FromCode, "named by RaceHud::load"),
        "hud/Screen/PauseBottomScreen" => (
            HUD_8BIT,
            FromCode,
            "named by MenuScreen for every menu in a race",
        ),
        "hud/Screen/SingleMultiCardEndofRaceBottomBG" => {
            (HUD_8BIT, FromCode, "named by the result screens")
        }
        "Editor/Screen/LoadTrackDataTopBG"
        | "Editor/Screen/SaveDataTopBG"
        | "Editor/Screen/SaveDataTop" => (
            EDITOR_8BIT,
            Guess,
            "a guess: looks right, and is the only 8-bit editor palette",
        ),
        "Editor/Screen/ExitEditorTopBG" => (HELP, Guess, "a guess: looks right"),
        "Editor/Screen/SaveTopBG" | "Editor/Screen/GenericBG" | "Editor/Screen/ClearAllTopBG" => {
            (HELP, Guess, same_design)
        }
        "hud/Screen/MultiHUDBottomScreenB"
        | "hud/Screen/HotseatEndofRaceBottomBG"
        | "hud/Screen/SingleMultiCardBottomBG" => (HUD, Guess, same_design),
        "Editor/Screen/BlankTopBG"
        | "Editor/Screen/SaveLoadDataTopBG"
        | "Editor/Screen/EditorBottomBG_1bit"
        | "Editor/Screen/GenericSixButtonBottomBG_1bit"
        | "hud/Screen/GenericSixButtonBottomBG_8bit" => {
            return PaletteMatch {
                source: PaletteSource::Grey,
                title: "Grey levels",
                certainty: Certainty::Unknown,
                reason: "no palette is known, so its tiles are shown in grey",
            };
        }
        _ => {
            return PaletteMatch {
                source: PaletteSource::File(path(Tree::Maps, name, "nclr")),
                title,
                certainty: Certainty::Certain,
                reason: "its own palette, of the same name",
            };
        }
    };
    shared_palette(Tree::Maps, palette, certainty, reason)
}

const MENUS_PALETTE: &str = "FE/Cell/FrontEnd";
const RACE_PALETTE: &str = "HUD/Cell/HUD_UI_palette";
const EDITOR_TOP: &str = "Editor/Cell/EditorTop";

/// The colours of a sprite file (3.4): the sprite palette of the screens it is shown on.
fn sprite_palettes(name: &'static str, title: &'static str) -> Vec<PaletteMatch> {
    use Certainty::{ByFolder, FromCode, Guess};
    let by_editor = "the editor loads the palette of its environment for the touch screen";
    let shared = |p, c, reason| shared_palette(Tree::Sprites, p, c, reason);
    let environment = |p| vec![shared(p, FromCode, by_editor)];
    match name {
        "Frontend/Cell/Loading" => vec![PaletteMatch {
            source: PaletteSource::File(path(Tree::Sprites, name, "nclr")),
            title,
            certainty: Certainty::Certain,
            reason: "its own palette, of the same name (the game tints the ring)",
        }],
        "Editor/Cell/StadiumBlocks" | "Editor/Cell/StadiumFolders" => {
            environment("Editor/Cell/EditorStadium")
        }
        "Editor/Cell/DesertBlocks" | "Editor/Cell/DesertFolders" => {
            environment("Editor/Cell/EditorDesert")
        }
        "Editor/Cell/RallyBlocks" | "Editor/Cell/RallyFolders" => {
            environment("Editor/Cell/EditorRally")
        }
        "Editor/Cell/EditorSprites" | "Editor/Cell/EditorLeftRightButtons" => [
            "Editor/Cell/EditorStadium",
            "Editor/Cell/EditorDesert",
            "Editor/Cell/EditorRally",
        ]
        .map(|p| shared(p, FromCode, by_editor))
        .into(),
        "Editor/Cell/ContextSensitiveSprites" | "Editor/Cell/MemoryUsage" => vec![shared(
            EDITOR_TOP,
            FromCode,
            "shown on the editor's top screen only",
        )],
        "Editor/Cell/A" => vec![shared(
            MENUS_PALETTE,
            FromCode,
            "shown after an editor test drive only, which loads this palette",
        )],
        "Editor/Cell/Coppers" => vec![shared(
            EDITOR_TOP,
            Guess,
            "a guess: the only palette in which the medals look right",
        )],
        "Editor/Cell/Divider" => ["Editor/Cell/EditorStadium", "Editor/Cell/EditorRally"]
            .map(|p| {
                shared(
                    p,
                    Guess,
                    "a guess: the others give the line a coloured edge",
                )
            })
            .into(),
        "FE/Cell/LargeCopperSprites" => vec![shared(
            MENUS_PALETTE,
            Guess,
            "a guess: medals and cars look right, but the background is magenta",
        )],
        "FE/Cell/shopsprites" => vec![shared(
            MENUS_PALETTE,
            ByFolder,
            "the menus' palette; it looks right but for a few magenta pixels",
        )],
        "HUD/Cell/HUD_Small" | "HUD/Cell/SplitTimeSprites" | "HUD/Cell/UpDownSprites" => {
            vec![shared(
                RACE_PALETTE,
                FromCode,
                "named by the race display, and loaded by the race",
            )]
        }
        // They are on the screen with the items, which never has the editor's top palette.
        "FE/Cell/UpDownMenuButtons_1bit" => vec![
            shared(
                MENUS_PALETTE,
                FromCode,
                "loaded by the menus opened from the editor",
            ),
            shared(
                RACE_PALETTE,
                FromCode,
                "loaded by the race, whose menus keep it",
            ),
        ],
        "Fonts/Cell/Font24" => vec![shared(
            MENUS_PALETTE,
            Guess,
            "a guess: no code uses this font; it looks like the others",
        )],
        _ if name.starts_with("Fonts/") => {
            let row = "its colours are the same in every palette but the loading screen's";
            [MENUS_PALETTE, RACE_PALETTE, EDITOR_TOP]
                .map(|p| shared(p, FromCode, row))
                .into()
        }
        _ if name.starts_with("HUD/") => vec![shared(
            RACE_PALETTE,
            ByFolder,
            "the race's palette; the colours look right",
        )],
        _ => vec![shared(
            MENUS_PALETTE,
            ByFolder,
            "the menus' palette; the colours look right",
        )],
    }
}

fn screen_entry(&(name, group, title, usage): &Row) -> ImageEntry {
    let tiles = if name == "Editor/Screen/SaveDataTop" {
        FileMatch {
            file: path(Tree::Maps, "Editor/Screen/SaveDataTopBG", "ncgr"),
            certainty: Certainty::Certain,
            reason: "it has no tiles of its own; the screen file names these",
        }
    } else {
        same_name(path(Tree::Maps, name, "ncgr"))
    };
    ImageEntry {
        name,
        title,
        group,
        kind: ImageKind::Screen,
        usage,
        tiles,
        arrangement: Some(same_name(path(Tree::Maps, name, "nsc"))),
        animation: None,
        palettes: vec![screen_palette(name, title)],
    }
}

fn sprite_entry(&(name, group, title, usage): &Row) -> ImageEntry {
    let tiles = if name == "HUD/Cell/TimeIcon" {
        FileMatch {
            file: path(Tree::Sprites, "HUD/Cell/TimerIcon", "ncgr"),
            certainty: Certainty::Guess,
            reason: "a guess: its own tiles are missing, and TimerIcon has the same cells",
        }
    } else {
        same_name(path(Tree::Sprites, name, "ncgr"))
    };
    ImageEntry {
        name,
        title,
        group,
        kind: ImageKind::Sprites,
        usage,
        tiles,
        arrangement: Some(same_name(path(Tree::Sprites, name, "ncer"))),
        animation: Some(path(Tree::Sprites, name, "nanr")),
        palettes: sprite_palettes(name, title),
    }
}

/// The two files the game hands to Nintendo's Download Play library (6). The ROM's banner icon is the same picture.
fn download_icon() -> ImageEntry {
    let reason = "named by WirelessLayer::setDownloadGameInfo";
    let title = "Download Play icon";
    ImageEntry {
        name: "download",
        title,
        group: Group::DownloadPlay,
        kind: ImageKind::Icon,
        usage: Usage::Shown,
        tiles: FileMatch {
            file: FileRef::nitro("download.char"),
            certainty: Certainty::FromCode,
            reason,
        },
        arrangement: None,
        animation: None,
        palettes: vec![PaletteMatch {
            source: PaletteSource::File(FileRef::nitro("download.plt")),
            title,
            certainty: Certainty::FromCode,
            reason,
        }],
    }
}

/// Every picture of the ROM: 115 screens, 45 files of sprites and the Download Play icon, by group.
pub fn images() -> Vec<ImageEntry> {
    let mut v: Vec<ImageEntry> = SCREENS
        .iter()
        .map(screen_entry)
        .chain(SPRITES.iter().map(sprite_entry))
        .chain([download_icon()])
        .collect();
    // Stable: the order within a group is that of the tables.
    v.sort_by_key(|e| e.group);
    v
}

/// Every palette of the ROM, the shared ones first.
pub fn palettes() -> Vec<PaletteEntry> {
    let shared = |tree, rows: &[(&'static str, &'static str, Usage)], for_sprites| {
        rows.iter()
            .map(|&(name, title, usage)| PaletteEntry {
                file: path(tree, name, "nclr"),
                title,
                for_sprites,
                shared: true,
                usage,
            })
            .collect::<Vec<_>>()
    };
    let mut v = shared(Tree::Maps, &SHARED_SCREEN_PALETTES, false);
    v.extend(shared(Tree::Sprites, &SHARED_SPRITE_PALETTES, true));
    for e in images() {
        if let Some(PaletteMatch {
            source: PaletteSource::File(file),
            title,
            ..
        }) = e.palettes.first()
            && !v.iter().any(|p| p.file == *file)
        {
            v.push(PaletteEntry {
                file: file.clone(),
                title,
                for_sprites: e.kind == ImageKind::Sprites,
                shared: false,
                usage: e.usage,
            });
        }
    }
    v
}

/// The menu screens a player can open, with their backgrounds. Texts, buttons and icons are placed by code and are not
/// here, nor are messages, which change only the bottom screen.
pub fn menus() -> impl Iterator<Item = MenuScreens> {
    MENUS
        .iter()
        .map(|&(title, top, bottom)| MenuScreens { title, top, bottom })
}

/// Every file the catalogue uses, without repeats.
pub fn image_files() -> Vec<FileRef> {
    let mut v: Vec<FileRef> = palettes().into_iter().map(|p| p.file).collect();
    for e in images() {
        v.push(e.tiles.file);
        v.extend(e.arrangement.map(|a| a.file));
        v.extend(e.animation);
    }
    v.sort();
    v.dedup();
    v
}

/// The files of the catalogue that the ROM does not have (none on the supported one).
pub fn missing_files(rom: &Rom<'_>, vfs: &Vfs<'_>) -> Vec<FileRef> {
    let mut v = image_files();
    v.retain(|f| !f.exists(rom, vfs));
    v
}

/// Reads a palette. `depth` is the picture's ([`Artwork::depth`]), which grey levels depend on.
pub fn load_palette(
    rom: &Rom<'_>,
    vfs: &Vfs<'_>,
    source: &PaletteSource,
    depth: Depth,
) -> Result<Palette, Graphics2dError> {
    let file = match source {
        PaletteSource::Grey => return Ok(Palette::grey(depth)),
        PaletteSource::File(file) => file,
    };
    let bytes = file.read(rom, vfs)?;
    let palette = match file.store {
        Store::Vfs => Palette::parse(&bytes),
        Store::NitroFs => Palette::from_raw(Depth::Four, &bytes),
    };
    palette.map_err(|e| e.in_file(&file.path))
}

impl ImageEntry {
    /// The least sure of its matches, in the colours shown first.
    pub fn certainty(&self) -> Certainty {
        let arrangement = self.arrangement.iter().map(|a| a.certainty);
        let palette = self.palettes.iter().take(1).map(|p| p.certainty);
        arrangement
            .chain(palette)
            .fold(self.tiles.certainty, Certainty::max)
    }

    /// The menus with this background ([`menus`]).
    pub fn menus(&self) -> impl Iterator<Item = &'static str> {
        let name = self.name;
        menus()
            .filter(move |m| m.top == name || m.bottom == Some(name))
            .map(|m| m.title)
    }

    /// Reads and decodes the files, the animation too, though it holds nothing.
    pub fn load(&self, rom: &Rom<'_>, vfs: &Vfs<'_>) -> Result<Artwork, Graphics2dError> {
        fn parse<T>(
            file: &FileRef,
            rom: &Rom<'_>,
            vfs: &Vfs<'_>,
            f: impl FnOnce(&[u8]) -> Result<T, Graphics2dError>,
        ) -> Result<T, Graphics2dError> {
            f(&file.read(rom, vfs)?).map_err(|e| e.in_file(&file.path))
        }
        let tiles = &self.tiles.file;
        let Some(arrangement) = &self.arrangement else {
            // The icon: 4 x 4 tiles.
            let chars = parse(tiles, rom, vfs, |b| Characters::from_raw(Depth::Four, b, 4))?;
            return Ok(Artwork::Tiles { chars });
        };
        let chars = parse(tiles, rom, vfs, Characters::parse)?;
        Ok(match self.kind {
            ImageKind::Sprites => {
                let bank = parse(&arrangement.file, rom, vfs, CellBank::parse)?;
                let animations = match &self.animation {
                    Some(file) => {
                        let a = parse(file, rom, vfs, Animations::parse)?;
                        if let Some(cell) = a.max_cell() {
                            bank.cell(usize::from(cell))
                                .map_err(|e| e.in_file(&file.path))?;
                        }
                        Some(a)
                    }
                    None => None,
                };
                Artwork::Sprites {
                    bank,
                    chars,
                    animations,
                }
            }
            ImageKind::Screen | ImageKind::Icon => Artwork::Screen {
                screen: parse(&arrangement.file, rom, vfs, Screen::parse)?,
                chars,
            },
        })
    }
}

/// The decoded files of a picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Artwork {
    Screen {
        screen: Screen,
        chars: Characters,
    },
    Sprites {
        bank: CellBank,
        chars: Characters,
        animations: Option<Animations>,
    },
    Tiles {
        chars: Characters,
    },
}

impl Artwork {
    pub fn chars(&self) -> &Characters {
        match self {
            Self::Screen { chars, .. } | Self::Sprites { chars, .. } | Self::Tiles { chars } => {
                chars
            }
        }
    }

    pub fn depth(&self) -> Depth {
        self.chars().depth()
    }

    /// Number of cells; 0 for a screen or the icon.
    pub fn cell_count(&self) -> usize {
        match self {
            Self::Sprites { bank, .. } => bank.cells().len(),
            _ => 0,
        }
    }

    /// The whole picture. For sprites a sheet of all cells ([`Self::sheet`] tells which is where).
    pub fn compose(&self, palette: &Palette) -> Result<Image, Graphics2dError> {
        match self {
            Self::Screen { screen, chars } => compose_screen(screen, chars, palette),
            Self::Sprites { .. } => Ok(self.sheet(palette, 0, SHEET_WIDTH)?.image),
            Self::Tiles { chars } => {
                let width = chars.size_tiles().map_or(1, |(w, _)| usize::from(w));
                compose_tiles(chars, palette, width, 0)
            }
        }
    }

    /// All cells of a sprite file ([`compose_sheet`]).
    pub fn sheet(
        &self,
        palette: &Palette,
        row_offset: u8,
        max_width: u32,
    ) -> Result<Sheet, Graphics2dError> {
        let (bank, chars) = self.sprites()?;
        compose_sheet(bank, chars, palette, row_offset, max_width)
    }

    /// One cell of a sprite file ([`compose_cell`]).
    pub fn cell(
        &self,
        index: usize,
        palette: &Palette,
        row_offset: u8,
    ) -> Result<CellImage, Graphics2dError> {
        let (bank, chars) = self.sprites()?;
        compose_cell(bank, index, chars, palette, row_offset)
    }

    /// The parts of a sprite file, which [`super::compose_text`] needs of a font.
    pub fn sprites(&self) -> Result<(&CellBank, &Characters), Graphics2dError> {
        match self {
            Self::Sprites { bank, chars, .. } => Ok((bank, chars)),
            _ => Err(Graphics2dError::NotSprites),
        }
    }
}
