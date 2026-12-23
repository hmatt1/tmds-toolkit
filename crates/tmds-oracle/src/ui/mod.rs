//! M7 reference: the game's text layout, its screens and cells, and how it finds its sounds, host-built from the decompilation
//! (see `docs/oracle.md`, "M7").
//!
//! [`UiGame`] is a session (it holds the one lock around game code while it lives):
//!
//! - **Texts:** [`UiGame::load_fonts`] (`loadFonts`, `Font::Font`), [`UiGame::make_font`] (`Font::Font` alone),
//!   [`UiGame::layout`] (`layoutText`), [`UiGame::text_width`] (`getTextWidth`).
//! - **The editor's pieces:** [`UiGame::piece_bar`] (`editorUiShowFolder`).
//! - **Screens:** [`UiGame::screen`]: `MapScreen::load`, `MapCharacters::load`, `MapPalette::load`, then one frame of the map's
//!   context (`initTileMap`, `updateTileMap`, `flushTileMap` with `placeTiles`, `CharArea`, `PaletteSlots`), and what the display
//!   shows of the memory it wrote.
//! - **Cells:** [`UiGame::objects`] (`drawCell`: the OAM entries), [`UiGame::draw`] (`bitmapBgDrawSprite`: the pixels).
//! - **Sounds:** [`UiGame::open_sounds`] (`SoundSystem::loadArchive`), [`UiGame::load_sounds`] (`load`), [`UiGame::situation`]
//!   (`audioManagerLoadMenuSounds`, `-EditorSounds`, `-RaceSounds`), [`UiGame::play`] (`play`, `playSequence`),
//!   [`UiGame::instrument`] (`SND_ReadInstData`, `SND_GetWaveDataAddress`), [`UiGame::timer`] (`SND_CalcTimer`),
//!   [`UiGame::loudness`] (`SND_CalcDecibelSquare`, `SND_CalcChannelVolume`).
//!
//! An input the oracle does not hand to game code is [`OracleError::UiRejected`]. Without the decompilation at build time
//! [`UiGame::open`] and [`FontScript::new`] return [`OracleError::NotBuilt`].

use crate::error::OracleError;

mod gate;

fn rejected(why: impl Into<String>) -> OracleError {
    OracleError::UiRejected(why.into())
}

/// `Scripts/config/ui.luac`, checked. Make it before a [`UiGame`] is open: the check runs the game's Lua, which takes the lock.
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
pub struct FontScript(Vec<u8>);

impl FontScript {
    pub fn new(chunk: &[u8]) -> Result<Self, OracleError> {
        let globals = match crate::lua::game_run(chunk) {
            Err(OracleError::NotBuilt) => return Err(OracleError::NotBuilt),
            Err(e) => return Err(rejected(format!("config/ui: {e}"))),
            Ok(g) => g,
        };
        gate::fonts(&globals).map_err(rejected)?;
        Ok(Self(chunk.to_vec()))
    }
}

/// The font [`UiGame::make_font`] makes. The game's own are 0 to 4.
pub const MADE_FONT: usize = 5;

/// What `loadFonts` passes to `Font::Font`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontNumbers {
    pub line_height: i32,
    pub space_width: i32,
    pub upper_case_only: bool,
    /// The listed width of each character, 0 for one that is not listed.
    pub widths: [u8; 256],
    /// The cell of each character, 255 for none.
    pub cells: [u8; 256],
}

/// A font as the game holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameFont {
    pub line_height: i32,
    /// `Font::widths`: how far each character moves the next one.
    pub advances: [u8; 256],
    pub cells: [u8; 256],
    /// In the game's lower case, with backslashes.
    pub resource: Vec<u8>,
}

/// The five places of the editor's bar of pieces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceBar {
    pub places: [BarPlace; 5],
    /// The files of the pictures and of their colours, as the program spells them.
    pub pictures: String,
    pub colours: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarPlace {
    Empty,
    Folder,
    /// The cell that shows the piece.
    Piece(u8),
}

/// `layoutText`'s arguments besides the font and the text, lengths in fx32.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameBox {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    /// 0 left, 1 centre, 2 right.
    pub halign: i32,
    /// 0 top, 1 centre, 2 bottom.
    pub valign: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameLayout {
    pub width: i32,
    pub height: i32,
    /// Cell, x, y.
    pub glyphs: Vec<[i32; 3]>,
}

/// One 8 x 8 field of the tile map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GamePlace {
    /// The tile's number in the character file.
    pub tile: u16,
    pub flip_x: bool,
    pub flip_y: bool,
    /// The palette slot its colours are in.
    pub slot: u8,
}

/// A screen, shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameScreen {
    pub eight_bit: bool,
    /// In pixels.
    pub size: (i32, i32),
    pub byte_size: i32,
    /// As `MapScreen::load` found them.
    pub entries: Vec<u16>,
    /// The BG offset register.
    pub offset: (i32, i32),
    /// The display's 32 x 24 fields, before the offset, row by row.
    pub places: Vec<GamePlace>,
    /// The slot of each colour row, −1 for none.
    pub palette_slots: [i32; 16],
    /// 256 x 192 colours of 15 bits, `None` where nothing is drawn.
    pub pixels: Vec<Option<u16>>,
}

/// Where a sprite is, and in which memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteAt {
    pub x: i32,
    pub y: i32,
    pub depth: u8,
    pub palette_offset: u8,
    /// `objCharShift`: 0, 1, 2 for up to 32, 64, 128 KiB of OBJ memory.
    pub shift: u32,
    /// What the allocator of that memory gives.
    pub vram_slot: u16,
}

/// What `drawCell` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObjects {
    /// The OAM entries it took: one even for a cell without objects.
    pub entries: i32,
    /// Where the cell's tiles go in the OBJ memory, in bytes.
    pub vram_offset: i32,
    /// The bytes of the character file that go there.
    pub source: (i32, i32),
    /// OAM attributes 0 to 2.
    pub attributes: Vec<[u16; 3]>,
}

/// A list of names of the sound system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundNames {
    /// Archives of effects.
    Archives,
    /// Music.
    Sequences,
    Streams,
    WaveArchives,
    /// The effects that can be played now.
    Loaded,
    /// The names of effects in the program, `SoundEffectNames`.
    Program,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSoundName {
    /// In the game's lower case.
    pub name: Vec<u8>,
    /// The number of the archive or the piece; −1 in [`SoundNames::Program`].
    pub number: i32,
    /// The effect's place in its archive, for [`SoundNames::Loaded`].
    pub sequence: i32,
}

/// When the game loads sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Situation {
    Menus,
    Editor,
    /// `environment`: 0 Stadium, 1 Desert, 2 Rally; the car is of the same one.
    Race {
        environment: u8,
        skin: u8,
    },
    TestDrive {
        environment: u8,
        skin: u8,
    },
}

/// What the sound system started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameSound {
    Effect {
        archive: i32,
        sequence: i32,
        bank: i32,
        /// The track volume set after the start.
        volume: i32,
        /// Of its record: volume, channel priority, player priority, player.
        parameters: [i32; 4],
        /// Where its commands are in the archive file, and how many bytes the file inside has from there.
        commands: (usize, usize),
    },
    Music {
        sequence: i32,
        volume: i32,
    },
}

/// An instrument of a bank with its wave's header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameInstrument {
    pub kind: i32,
    /// Number in its archive, and the bank's slot for that archive.
    pub wave: [i32; 2],
    pub root_note: i32,
    /// Attack, decay, sustain, release.
    pub envelope: [i32; 4],
    pub pan: i32,
    pub wave_archive: i32,
    /// Of the wave's header in the archive file.
    pub offset: usize,
    pub format: i32,
    pub looped: bool,
    pub rate: i32,
    pub timer: i32,
    /// In 4-byte words.
    pub loop_start: i32,
    pub loop_length: i32,
}

/// What a sum of volumes comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loudness {
    /// In tenths of a decibel, 0 for full.
    pub decibel: i32,
    /// The channel's volume register: 0 to 127, and the divisor's code (0: none).
    pub register: (u8, u8),
}

#[cfg(tmds_oracle_game)]
pub use session::UiGame;
#[cfg(not(tmds_oracle_game))]
pub use stub::UiGame;

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;
    use std::convert::Infallible;

    /// Not built: [`UiGame::open`] always fails, so no value exists and the other methods cannot be reached.
    #[derive(Debug)]
    pub struct UiGame {
        never: Infallible,
    }

    macro_rules! unreachable_methods {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
            impl UiGame {
                $(pub fn $name(&mut self $(, _: $arg)*) -> Result<$ret, OracleError> {
                    match self.never {}
                })*
            }
        };
    }

    impl UiGame {
        pub fn open() -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }
    }

    unreachable_methods! {
        load_fonts(&FontScript) -> ();
        make_font(&FontNumbers) -> ();
        font(usize) -> GameFont;
        layout(usize, &[u8], &GameBox) -> GameLayout;
        text_width(usize, &[u8]) -> i32;
        piece_bar(u8, &[i32], i32) -> PieceBar;
        file(&str, &[u8]) -> ();
        screen(&str, &str, i32, i32) -> GameScreen;
        sprites(&[u8], &[u8]) -> usize;
        objects(usize, &SpriteAt) -> Option<GameObjects>;
        draw(usize, Option<usize>, (i32, i32), Option<u8>, bool) -> ();
        bitmap() -> Vec<u8>;
        open_sounds(&[u8]) -> ();
        sound_names(SoundNames) -> Vec<GameSoundName>;
        load_sounds(&str) -> ();
        situation(Situation) -> Option<GameSound>;
        banks_loaded() -> Vec<i32>;
        play(&str, bool) -> Option<GameSound>;
        instrument(u16, u8, u8) -> Option<GameInstrument>;
        timer(u16, i32) -> u16;
        timer_clock() -> i32;
        loudness(&[u8]) -> Loudness;
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use super::*;
    use crate::ffi::{self, UiFailure};
    use std::ffi::CString;
    use std::sync::MutexGuard;

    /// A session with the game's texts, pictures and sounds. Holds the lock; dropping it frees everything the game made.
    pub struct UiGame {
        _guard: MutexGuard<'static, ()>,
    }

    fn failed(f: UiFailure) -> OracleError {
        match f {
            UiFailure::Refused(why) => OracleError::UiRejected(why),
            UiFailure::Fault(why) => OracleError::UiFault(why),
        }
    }

    fn c_string(what: &str, s: &[u8]) -> Result<CString, OracleError> {
        CString::new(s).map_err(|_| rejected(format!("{what} has a NUL")))
    }

    /// The text up to a NUL, where the game's ends.
    fn text(s: &[u8]) -> CString {
        let end = s.iter().position(|b| *b == 0).unwrap_or(s.len());
        CString::new(&s[..end]).unwrap_or_default()
    }

    fn end() {
        ffi::ui_text_end();
        ffi::ui_pictures_end();
        ffi::ui_sound_end();
    }

    impl UiGame {
        /// Takes the lock.
        pub fn open() -> Result<Self, OracleError> {
            let guard = crate::lock::game();
            end();
            Ok(Self { _guard: guard })
        }

        // ---- texts ----

        /// `loadFonts`: the five fonts, numbers 0 to 4.
        pub fn load_fonts(&mut self, script: &FontScript) -> Result<(), OracleError> {
            ffi::ui_text_load(&script.0).map_err(failed)
        }

        /// `Font::Font` on these numbers: font [`MADE_FONT`].
        pub fn make_font(&mut self, f: &FontNumbers) -> Result<(), OracleError> {
            ffi::ui_text_font_new(
                f.line_height,
                f.space_width,
                f.upper_case_only,
                &f.widths,
                &f.cells,
            )
            .map_err(failed)
        }

        pub fn font(&mut self, font: usize) -> Result<GameFont, OracleError> {
            let (line_height, advances, cells, resource) =
                ffi::ui_text_font(font).map_err(failed)?;
            Ok(GameFont {
                line_height,
                advances,
                cells,
                resource,
            })
        }

        /// `layoutText`.
        pub fn layout(
            &mut self,
            font: usize,
            s: &[u8],
            at: &GameBox,
        ) -> Result<GameLayout, OracleError> {
            if !(0..=2).contains(&at.halign) || !(0..=2).contains(&at.valign) {
                return Err(rejected("no such alignment"));
            }
            let ([width, height], glyphs) =
                ffi::ui_text_layout(font, &text(s), [at.x, at.y, at.halign, at.valign, at.width])
                    .map_err(failed)?;
            Ok(GameLayout {
                width,
                height,
                glyphs,
            })
        }

        /// `getTextWidth`.
        pub fn text_width(&mut self, font: usize, s: &[u8]) -> Result<i32, OracleError> {
            ffi::ui_text_width(font, &text(s)).map_err(failed)
        }

        /// `editorUiShowFolder` in an environment (0 Stadium, 1 Desert, 2 Rally) for a folder with these pieces (255: another
        /// folder), at most ten; with more than five, `scroll` is the first one shown.
        pub fn piece_bar(
            &mut self,
            environment: u8,
            pieces: &[i32],
            scroll: i32,
        ) -> Result<PieceBar, OracleError> {
            let (cells, pictures, colours) =
                ffi::ui_text_piece_bar(environment.into(), pieces, scroll).map_err(failed)?;
            let name = |n: Vec<u8>| String::from_utf8_lossy(&n).into_owned();
            Ok(PieceBar {
                places: cells.map(|c| match u8::try_from(c) {
                    Ok(cell) => BarPlace::Piece(cell),
                    Err(_) if c == -2 => BarPlace::Folder,
                    Err(_) => BarPlace::Empty,
                }),
                pictures: name(pictures),
                colours: name(colours),
            })
        }

        // ---- pictures ----

        /// Gives the game a file to open, by its path in the VFS.
        pub fn file(&mut self, path: &str, data: &[u8]) -> Result<(), OracleError> {
            ffi::ui_pictures_file(&c_string("the path", path.as_bytes())?, data).map_err(failed)
        }

        /// The screen `name` of a language ("us"), with its tiles and palette of the same name, as the display shows it with the
        /// map's point (x, y), fx32, in its top left corner.
        pub fn screen(
            &mut self,
            language: &str,
            name: &str,
            x: i32,
            y: i32,
        ) -> Result<GameScreen, OracleError> {
            let s = ffi::ui_pictures_screen(
                &c_string("the language", language.as_bytes())?,
                &c_string("the name", name.as_bytes())?,
                x,
                y,
            )
            .map_err(failed)?;
            let entries = usize::try_from(s.entry_count).unwrap_or(0);
            if s.word_entries != 0 {
                return Err(OracleError::UiFault("the ESCR block was read".into()));
            }
            Ok(GameScreen {
                eight_bit: s.eight_bit != 0,
                size: (s.width, s.height),
                byte_size: s.byte_size,
                entries: s.entries[..entries.min(s.entries.len())].to_vec(),
                offset: (s.offset_x, s.offset_y),
                places: s
                    .places
                    .iter()
                    .map(|[tile, flips, slot]| GamePlace {
                        tile: *tile as u16,
                        flip_x: flips & 0x400 != 0,
                        flip_y: flips & 0x800 != 0,
                        slot: *slot as u8,
                    })
                    .collect(),
                palette_slots: s.palette_slots,
                pixels: s
                    .pixels
                    .iter()
                    .map(|p| (p & 0x8000 != 0).then_some(p & 0x7FFF))
                    .collect(),
            })
        }

        /// A file of cells and the file with its tiles: how many cells.
        pub fn sprites(&mut self, cells: &[u8], chars: &[u8]) -> Result<usize, OracleError> {
            ffi::ui_pictures_sprites(cells, chars).map_err(failed)
        }

        /// `drawCell`. `None`: the game found the cell outside the screen.
        pub fn objects(
            &mut self,
            cell: usize,
            at: &SpriteAt,
        ) -> Result<Option<GameObjects>, OracleError> {
            let o = ffi::ui_pictures_objects(
                cell,
                [
                    at.x,
                    at.y,
                    at.depth.into(),
                    at.palette_offset.into(),
                    at.shift as i32,
                    at.vram_slot.into(),
                ],
            )
            .map_err(failed)?;
            let count = usize::try_from(o.count)
                .unwrap_or(0)
                .min(o.attributes.len());
            Ok((o.culled == 0).then(|| GameObjects {
                entries: o.entries,
                vram_offset: o.vram_offset,
                source: (o.source, o.size),
                attributes: o.attributes[..count].to_vec(),
            }))
        }

        /// `bitmapBgDrawSprite` at a point in fx32: the whole cell, or one of its objects alone; in a colour row, or with 256
        /// colours. `clear`: into an empty bitmap.
        pub fn draw(
            &mut self,
            cell: usize,
            object: Option<usize>,
            at: (i32, i32),
            row: Option<u8>,
            clear: bool,
        ) -> Result<(), OracleError> {
            ffi::ui_pictures_draw(cell, object, at, row.map_or(-1, i32::from), clear)
                .map_err(failed)
        }

        /// `bitmapBgGetPixel` of all 256 x 192 pixels.
        pub fn bitmap(&mut self) -> Result<Vec<u8>, OracleError> {
            Ok(ffi::ui_pictures_bitmap())
        }

        // ---- sounds ----

        /// `SoundSystem::loadArchive` over this file.
        pub fn open_sounds(&mut self, archive: &[u8]) -> Result<(), OracleError> {
            ffi::ui_sound_open(archive).map_err(failed)
        }

        pub fn sound_names(&mut self, list: SoundNames) -> Result<Vec<GameSoundName>, OracleError> {
            let list = match list {
                SoundNames::Archives => 0,
                SoundNames::Sequences => 1,
                SoundNames::Streams => 2,
                SoundNames::WaveArchives => 3,
                SoundNames::Loaded => 4,
                SoundNames::Program => 5,
            };
            Ok(ffi::ui_sound_names(list)
                .map_err(failed)?
                .into_iter()
                .map(|(name, number, sequence)| GameSoundName {
                    name,
                    number,
                    sequence,
                })
                .collect())
        }

        /// `unloadAll`, then `load` of one archive or piece of music.
        pub fn load_sounds(&mut self, name: &str) -> Result<(), OracleError> {
            ffi::ui_sound_load(&c_string("the name", name.as_bytes())?).map_err(failed)
        }

        /// What the game loads for a situation, and what it starts to play with it.
        pub fn situation(&mut self, s: Situation) -> Result<Option<GameSound>, OracleError> {
            let (kind, environment, skin) = match s {
                Situation::Menus => (0, 0, 0),
                Situation::Editor => (1, 0, 0),
                Situation::Race { environment, skin } => (2, environment, skin),
                Situation::TestDrive { environment, skin } => (3, environment, skin),
            };
            ffi::ui_sound_situation(kind, environment.into(), skin.into()).map_err(failed)?;
            self.started()
        }

        fn started(&mut self) -> Result<Option<GameSound>, OracleError> {
            let (kind, s) = ffi::ui_sound_started().map_err(failed)?;
            let size = |n: i32| usize::try_from(n).unwrap_or(0);
            Ok(match kind {
                1 => Some(GameSound::Effect {
                    archive: s.archive,
                    sequence: s.sequence,
                    bank: s.bank,
                    volume: s.volume,
                    parameters: s.parameters,
                    commands: (size(s.commands), size(s.available)),
                }),
                2 => Some(GameSound::Music {
                    sequence: s.sequence,
                    volume: s.volume,
                }),
                _ => None,
            })
        }

        /// The banks loaded with the last archives, in order.
        pub fn banks_loaded(&mut self) -> Result<Vec<i32>, OracleError> {
            ffi::ui_sound_banks().map_err(failed)
        }

        /// `play`, or `playSequence` for `music`. `None`: no such name is loaded.
        pub fn play(&mut self, name: &str, music: bool) -> Result<Option<GameSound>, OracleError> {
            ffi::ui_sound_play(&c_string("the name", name.as_bytes())?, music).map_err(failed)?;
            self.started()
        }

        /// An instrument and its wave, for a key. `None`: the bank has no such instrument.
        pub fn instrument(
            &mut self,
            bank: u16,
            program: u8,
            key: u8,
        ) -> Result<Option<GameInstrument>, OracleError> {
            let i = ffi::ui_sound_instrument(bank.into(), program.into(), key.into())
                .map_err(failed)?;
            Ok(i.map(|i| GameInstrument {
                kind: i.kind,
                wave: i.wave,
                root_note: i.root_note,
                envelope: i.envelope,
                pan: i.pan,
                wave_archive: i.wave_archive,
                offset: usize::try_from(i.offset).unwrap_or(0),
                format: i.format,
                looped: i.looped != 0,
                rate: i.rate,
                timer: i.timer,
                loop_start: i.loop_start,
                loop_length: i.loop_length,
            }))
        }

        /// The SDK's `SND_TIMER_CLOCK`: a wave's rate times its timer.
        pub fn timer_clock(&mut self) -> Result<i32, OracleError> {
            Ok(ffi::ui_sound_clock())
        }

        /// `SND_CalcTimer`: a wave's timer for a note `pitch` / 64 semitones above its own.
        pub fn timer(&mut self, timer: u16, pitch: i32) -> Result<u16, OracleError> {
            // Its loops go down by one octave a turn.
            if pitch.unsigned_abs() > 1 << 20 {
                return Err(rejected(format!("a pitch of {pitch}")));
            }
            Ok(ffi::ui_sound_timer(timer.into(), pitch))
        }

        /// The volumes (0 to 127) turned into decibels, added up, and turned into the channel's register.
        pub fn loudness(&mut self, volumes: &[u8]) -> Result<Loudness, OracleError> {
            if volumes.len() > 16 || volumes.iter().any(|v| *v > 127) {
                return Err(rejected("a volume above 127, or more than 16 of them"));
            }
            let (decibel, register) = ffi::ui_sound_volume(volumes);
            Ok(Loudness {
                decibel,
                register: (register as u8, (register >> 8) as u8),
            })
        }
    }

    impl Drop for UiGame {
        fn drop(&mut self) {
            end();
        }
    }
}

#[cfg(all(test, tmds_oracle_game))]
mod tests {
    use crate::ffi::{self, UiFailure};

    /// The glue's own checks, called directly.
    #[test]
    fn the_glue_refuses_on_its_own() {
        let _g = crate::lock::game();
        ffi::ui_text_end();
        ffi::ui_pictures_end();
        ffi::ui_sound_end();
        fn refuses<T>(r: Result<T, UiFailure>, what: &str) {
            match r {
                Err(UiFailure::Refused(why)) => assert!(why.contains(what), "{why}"),
                Err(UiFailure::Fault(why)) => panic!("{what}: a fault: {why}"),
                Ok(_) => panic!("{what}: not refused"),
            }
        }
        refuses(ffi::ui_text_font(0), "no such font");
        refuses(ffi::ui_text_font(5), "no such font");
        refuses(ffi::ui_text_width(6, c"a"), "no such font");
        // A line feed with a glyph; then a font without a `1` and a text that wraps.
        let mut cells = [255u8; 256];
        cells[usize::from(b'\n')] = 0;
        ffi::ui_text_font_new(4096, 4096, false, &[1; 256], &cells).unwrap();
        refuses(
            ffi::ui_text_layout(5, c"a", [0; 5]),
            "a line feed with a glyph",
        );
        ffi::ui_text_font_new(4096, 4096, false, &[1; 256], &[255; 256]).unwrap();
        refuses(
            ffi::ui_text_layout(5, c"a", [0; 5]),
            "a character without any glyph",
        );
        refuses(
            ffi::ui_text_layout(5, c"a", [i32::MAX, 0, 0, 0, 0]),
            "leaves 32 bits",
        );
        assert_eq!(
            ffi::ui_text_layout(5, c"a", [0, 0, 0, 0, 1 << 20]).map_err(|_| ()),
            Ok(([0, 4096], Vec::new()))
        );
        // The bar of pieces: a fourth environment, more pieces than a folder holds, scrolled past the last ones.
        refuses(ffi::ui_text_piece_bar(3, &[1], 0), "no such folder");
        refuses(ffi::ui_text_piece_bar(0, &[1; 11], 0), "no such folder");
        refuses(ffi::ui_text_piece_bar(0, &[1; 10], 8), "no such folder");
        refuses(ffi::ui_text_piece_bar(0, &[1; 10], -1), "no such folder");
        ffi::ui_text_end();

        refuses(ffi::ui_pictures_screen(c"us", c"x", 0, 0), "no such screen");
        ffi::ui_pictures_file(c"graphics/2dmaps/common/x.nsc", &[0; 16]).unwrap();
        refuses(ffi::ui_pictures_screen(c"us", c"x", 0, 0), "no such screen");
        ffi::ui_pictures_file(c"graphics/2dmaps/common/x.ncgr", &[0; 16]).unwrap();
        ffi::ui_pictures_file(c"graphics/2dmaps/common/x.nclr", &[0; 16]).unwrap();
        refuses(ffi::ui_pictures_screen(c"us", c"x", 0, 0), "size");
        refuses(ffi::ui_pictures_sprites(&[0; 4], &[0; 4]), "past the end");
        assert!(matches!(
            ffi::ui_pictures_objects(0, [0; 6]),
            Err(UiFailure::Fault(why)) if why.contains("out of order")
        ));
        assert!(matches!(
            ffi::ui_pictures_draw(0, None, (0, 0), 0, true),
            Err(UiFailure::Fault(why)) if why.contains("out of order")
        ));
        ffi::ui_pictures_end();

        refuses(ffi::ui_sound_open(&[0; 16]), "no archive");
        // Offsets of 0: the lists are looked for in the header, and lead past the end.
        refuses(ffi::ui_sound_open(&[0xFF; 64]), "past the end");
        refuses(ffi::ui_sound_names(0), "no archive is open");
        refuses(ffi::ui_sound_play(c"x", false), "no archive is open");
        refuses(ffi::ui_sound_situation(0, 0, 0), "no archive is open");
        ffi::ui_sound_end();
    }
}
