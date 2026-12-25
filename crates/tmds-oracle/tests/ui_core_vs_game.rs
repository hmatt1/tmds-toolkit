//! L2 for M7: tmds-core's `graphics2d` and `sound` against the game's own text layout, screen and cell placement and sound lookup,
//! host-built from the decompilation (`tmds_oracle::ui`), over every file of the ROM and generated ones.
//!
//! Both sides get the files' bytes through tmds-core's `Rom` and `Vfs`, and read them on their own. What is compared, and what is
//! not run, is listed in `docs/oracle.md`, "M7".
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR`, and where it needs the ROM without
//! `TMDS_ROM`. One test reads only the ROM and runs no game code: `the_loop_points_count_words`.

mod common;
/// Encoders for the file types, to make up files. What they write is input to both sides.
#[path = "../../tmds-core/tests/common/g2d.rs"]
mod g2d;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use common::rom_bytes;
use g2d::{CellSpec, ScreenFile};
use tmds_core::graphics2d::{
    BlockIcons, CellBank, Characters, Depth, FONTS_PATH, FileRef, Font, FontSet, HAlign, ImageKind,
    Palette, PaletteSource, Screen, TextBox, VAlign, block_icon_cell, block_icon_image,
    compose_cell, compose_screen, images,
};
use tmds_core::pieces::{Catalog, Environment};
use tmds_core::rom::Rom;
use tmds_core::sound::{
    BASE_CLOCK_HZ, Playback, SOUND_DATA_PATH, SoundArchive, SoundLibrary, WaveFormat,
    engine_sounds, horn_for_skin,
};
use tmds_core::strings::{Language, Part, TextTable, Tokens, str_path, tokens_path};
use tmds_core::vfs::Vfs;
use tmds_oracle::ui::{
    BarPlace, FontNumbers, FontScript, GameBox, GameLayout, GameSound, MADE_FONT, Situation,
    SoundNames, SpriteAt, UiGame,
};
use tmds_oracle::{OracleError, game_code_built};

// ---- inputs ----

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        Rom::open(BYTES.get_or_init(rom_bytes)).unwrap_or_else(|e| panic!("ROM: {e}"))
    })
}

fn vfs() -> &'static Vfs<'static> {
    static VFS: OnceLock<Vfs<'static>> = OnceLock::new();
    VFS.get_or_init(|| Vfs::from_rom(rom()).unwrap_or_else(|e| panic!("VFS: {e}")))
}

fn read(path: &str) -> Vec<u8> {
    let bytes = vfs().read_path(path);
    bytes.unwrap_or_else(|e| panic!("{path}: {e}")).into_owned()
}

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

fn open() -> UiGame {
    UiGame::open().unwrap_or_else(|e| panic!("session: {e}"))
}

/// xorshift64*.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 32) as usize) % n
    }

    /// `lo..=hi`.
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo + 1) as usize) as i32
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

// ---- texts ----

const H: [HAlign; 3] = [HAlign::Left, HAlign::Centre, HAlign::Right];
const V: [VAlign; 3] = [VAlign::FirstLine, VAlign::Centre, VAlign::LastLine];

fn core_layout(font: &Font, text: &[u8], at: &GameBox) -> GameLayout {
    let at = TextBox {
        x_raw: at.x,
        y_raw: at.y,
        width_raw: at.width,
        h_align: H[at.halign as usize],
        v_align: V[at.valign as usize],
    };
    let l = font.layout(text, &at).unwrap_or_else(|e| panic!("{e}"));
    GameLayout {
        width: l.width_raw,
        height: l.height_raw,
        glyphs: l
            .glyphs
            .iter()
            .map(|g| [i32::from(g.cell), g.x_raw, g.y_raw])
            .collect(),
    }
}

fn game_layout(g: &mut UiGame, font: usize, text: &[u8], at: &GameBox) -> GameLayout {
    g.layout(font, text, at)
        .unwrap_or_else(|e| panic!("{:?} at {at:?}: {e}", text.escape_ascii().to_string()))
}

/// Every text of the game, by language and number.
fn texts() -> &'static [Vec<u8>] {
    static T: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    T.get_or_init(|| {
        let tokens = Tokens::parse(&read(&tokens_path())).unwrap();
        let mut out = Vec::new();
        for language in Language::ALL {
            let mut table = TextTable::new(tokens.clone());
            for part in Part::ALL {
                table
                    .load_part(part, &read(&str_path(part, language)))
                    .unwrap();
            }
            out.extend((0..tokens.records.len()).map(|i| table.text(i).to_vec()));
        }
        out
    })
}

/// The same fonts on both sides.
fn fonts() -> (UiGame, FontSet) {
    let script = FontScript::new(&read(FONTS_PATH)).unwrap_or_else(|e| panic!("{e}"));
    let mut g = open();
    g.load_fonts(&script).unwrap_or_else(|e| panic!("{e}"));
    (g, FontSet::from_vfs(vfs()).unwrap())
}

/// How far each character moves the next one, and which cell shows it.
fn assert_font(g: &mut UiGame, number: usize, core: &Font) {
    let game = g.font(number).unwrap();
    assert_eq!(game.line_height, core.line_height_raw());
    for ch in 0..=255u8 {
        let i = usize::from(ch);
        assert_eq!(game.advances[i], core.advance(ch), "{} {ch}", core.name());
        let cell = Some(game.cells[i]).filter(|c| *c != 255);
        assert_eq!(cell, core.cell(ch), "{} {ch}", core.name());
    }
}

/// `loadFonts`: the character tables of the five fonts.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn the_fonts_are_the_games() {
    built();
    let (mut g, set) = fonts();
    assert_eq!(set.fonts().len(), 5);
    let mut glyphs = 0;
    for (i, core) in set.fonts().iter().enumerate() {
        assert_font(&mut g, i, core);
        let game = g.font(i).unwrap();
        glyphs += game.cells.iter().filter(|c| **c != 255).count();
        let name = core.resource().to_ascii_lowercase().replace('/', "\\");
        assert_eq!(game.resource, name.into_bytes());
    }
    assert_eq!(glyphs, 5 * 148);
}

/// `layoutText` and `getTextWidth` on every text of the game: six languages, five fonts, all alignments, six widths.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_text_lands_in_the_same_place() {
    built();
    let (mut g, set) = fonts();
    assert_eq!(texts().len(), 6 * 753);
    let (mut compared, mut glyphs, mut wrapped, mut widths) = (0, 0u64, 0, 0);
    for (i, font) in set.fonts().iter().enumerate() {
        for text in texts() {
            assert_eq!(g.text_width(i, text).unwrap(), font.text_width_raw(text));
            widths += 1;
            let lines = text.iter().filter(|b| **b == b'\n').count() as i32 + 1;
            for (k, width) in [30, 60, 121, 180, 252, 4000].into_iter().enumerate() {
                // All nine alignments over the widths of a text, and all of them for each width over the texts.
                for a in 0..9 {
                    let at = GameBox {
                        x: 7 << 12,
                        y: 30 << 12,
                        width: width << 12,
                        halign: a / 3,
                        valign: a % 3,
                    };
                    // The narrowest and widest only in three of them.
                    if (k == 0 || k == 5) && a % 4 != 0 {
                        continue;
                    }
                    let game = game_layout(&mut g, i, text, &at);
                    let core = core_layout(font, text, &at);
                    assert_eq!(
                        core,
                        game,
                        "{} {:?} {at:?}",
                        font.name(),
                        text.escape_ascii()
                    );
                    compared += 1;
                    glyphs += game.glyphs.len() as u64;
                    wrapped += usize::from(game.height > lines * font.line_height_raw());
                }
            }
        }
    }
    assert_eq!((compared, widths), (948_780, 5 * 6 * 753));
    assert_eq!((glyphs, wrapped), (13_814_640, 406_626));
}

/// A font made of random numbers, as both sides take it.
struct Made {
    numbers: FontNumbers,
    core: Font,
}

fn made_font(r: &mut Rng) -> Made {
    let count = r.range(1, 200) as usize;
    let list: Vec<(u8, u8)> = (0..count)
        .map(|_| {
            // Letters mostly; a character may be listed twice. A line feed never: the game would write outside its list.
            let ch = match r.below(4) {
                0 => r.range(1, 255) as u8,
                1 => r.range(0xC0, 0xFF) as u8,
                _ => r.range(0x21, 0x7E) as u8,
            };
            (if ch == b'\n' { b'1' } else { ch }, r.range(0, 40) as u8)
        })
        .collect();
    // What `loadFonts` makes of such a list.
    let (mut widths, mut cells) = ([0; 256], [255; 256]);
    for (cell, (ch, width)) in list.iter().enumerate() {
        widths[usize::from(*ch)] = *width;
        cells[usize::from(*ch)] = cell as u8;
    }
    let numbers = FontNumbers {
        line_height: r.range(0, 40 << 12),
        space_width: r.range(0, 20 << 12),
        upper_case_only: r.one_in(2),
        widths,
        cells,
    };
    let core = Font::new(
        "made",
        "made",
        numbers.line_height,
        numbers.space_width,
        numbers.upper_case_only,
        &list,
    )
    .unwrap();
    Made { numbers, core }
}

/// Words, gaps and line feeds, now and then with characters no font has.
fn made_text(r: &mut Rng, font: &Font) -> Vec<u8> {
    let known: Vec<u8> = (1..=255).filter(|c| font.cell(*c).is_some()).collect();
    let mut out = Vec::new();
    for _ in 0..r.below(12) {
        for _ in 0..r.range(1, 9) {
            out.push(match r.below(12) {
                0 => r.range(1, 255) as u8,
                _ if known.is_empty() => b'x',
                _ => known[r.below(known.len())],
            });
        }
        match r.below(8) {
            0 => out.push(b'\n'),
            1 => out.extend(b"\n\n"),
            2 => out.extend(b"   "),
            3 => out.extend(b" \n "),
            _ => out.push(b' '),
        }
    }
    out
}

/// The three quirks of the spec (5.2), by the text and the layout.
#[derive(Debug, Default, PartialEq, Eq)]
struct Quirks {
    /// A line feed: the next line starts 1 pixel to the right.
    line_feeds: usize,
    /// A character without a glyph in a text that wraps.
    missing: usize,
    /// A word wider than the line, right after a line feed.
    wide_words: usize,
}

impl Quirks {
    fn count(&mut self, font: &Font, text: &[u8], width: i32, wrapped: bool) {
        self.line_feeds += usize::from(text.contains(&b'\n'));
        let missing = |c: &u8| !b" \n".contains(c) && font.cell(*c).is_none();
        self.missing += usize::from(wrapped && text.iter().any(missing));
        let mut lines = text.split(|b| *b == b'\n');
        lines.next();
        let wide = |line: &[u8]| {
            let word = line.split(|b| *b == b' ').next().unwrap_or_default();
            font.text_width_raw(word) > width
        };
        self.wide_words += usize::from(lines.any(wide));
    }
}

/// `Font::Font` and `layoutText` on made-up fonts and texts, the game's fonts included: any place and width, fractions of pixels.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn made_up_texts_land_in_the_same_place() {
    built();
    let (mut g, set) = fonts();
    let mut r = Rng(0x4D37_7E87);
    let mut quirks = Quirks::default();
    let (mut compared, mut wrapped, mut refused, mut upper) = (0, 0, 0, 0);
    let run = |g: &mut UiGame, r: &mut Rng, i: usize, font: &Font, quirks: &mut Quirks| {
        let text = made_text(r, font);
        let at = GameBox {
            x: r.range(-(300 << 12), 300 << 12),
            y: r.range(-(300 << 12), 300 << 12),
            width: match r.below(8) {
                0 => r.range(-(20 << 12), 20 << 12),
                1 => 1 << 24,
                _ => r.range(10 << 12, 300 << 12),
            },
            halign: r.range(0, 2),
            valign: r.range(0, 2),
        };
        let game = match g.layout(i, &text, &at) {
            Ok(l) => l,
            Err(OracleError::UiRejected(why)) => {
                assert!(why.contains("without any glyph"), "{why}");
                assert_eq!(font.cell(b'1'), None);
                return None;
            }
            Err(e) => panic!("{e}"),
        };
        let core = core_layout(font, &text, &at);
        assert_eq!(core, game, "{:?} {at:?}", text.escape_ascii().to_string());
        assert_eq!(g.text_width(i, &text).unwrap(), font.text_width_raw(&text));
        let lines = text.iter().filter(|b| **b == b'\n').count() as i32 + 1;
        let wraps = game.height > lines * font.line_height_raw();
        quirks.count(font, &text, at.width, wraps);
        Some(wraps)
    };
    for n in 0..60_000 {
        let result = if n % 3 == 0 {
            let i = r.below(5);
            run(&mut g, &mut r, i, &set.fonts()[i], &mut quirks)
        } else {
            let made = made_font(&mut r);
            g.make_font(&made.numbers).unwrap();
            assert_font(&mut g, MADE_FONT, &made.core);
            upper += usize::from(made.numbers.upper_case_only);
            run(&mut g, &mut r, MADE_FONT, &made.core, &mut quirks)
        };
        match result {
            Some(w) => {
                compared += 1;
                wrapped += usize::from(w);
            }
            None => refused += 1,
        }
    }
    assert_eq!((compared, wrapped), (47_797, 27_431));
    // Fonts without a `1`, for texts that wrap: the game loses count of the glyphs and can write before its list.
    assert_eq!(refused, 12_203);
    assert_eq!(upper, 20_053);
    assert_eq!(
        quirks,
        Quirks {
            line_feeds: 35_556,
            missing: 17_453,
            wide_words: 9_657,
        }
    );
}

/// The comparison notices a layout with other rules, or a wrong number in a font.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn wrong_layouts_are_noticed() {
    built();
    let (mut g, set) = fonts();
    let font = &set.fonts()[1];
    let numbers = |g: &mut UiGame| {
        let f = g.font(1).unwrap();
        FontNumbers {
            line_height: f.line_height,
            space_width: i32::from(f.advances[32]) << 12,
            upper_case_only: false,
            widths: f.advances.map(|a| a.wrapping_sub(1)),
            cells: f.cells,
        }
    };
    let base = numbers(&mut g);
    let change = |f: &mut dyn FnMut(&mut FontNumbers)| {
        let mut n = base.clone();
        f(&mut n);
        n
    };
    let cases = [
        ("the same", base.clone()),
        (
            "e one wider",
            change(&mut |n| n.widths[usize::from(b'e')] += 1),
        ),
        ("a wider space", change(&mut |n| n.space_width += 1 << 12)),
        ("a higher line", change(&mut |n| n.line_height += 1)),
        // The first quirk undone: a line feed would not move the next line.
        (
            "no width for a line feed",
            change(&mut |n| n.widths[usize::from(b'\n')] = 255),
        ),
        (
            "two cells changed places",
            change(&mut |n| n.cells.swap(usize::from(b'a'), usize::from(b'b'))),
        ),
    ];
    let at = GameBox {
        x: 0,
        y: 0,
        width: 121 << 12,
        halign: 1,
        valign: 1,
    };
    // No text of the game has a line feed, so each is also tried with one for its first space.
    assert!(texts().iter().all(|t| !t.contains(&b'\n')));
    let mut tried = texts().to_vec();
    tried.extend(texts().iter().filter_map(|t| {
        let space = t.iter().position(|b| *b == b' ')?;
        let mut t = t.clone();
        t[space] = b'\n';
        Some(t)
    }));
    let mut seen = Vec::new();
    for (what, n) in &cases {
        g.make_font(n).unwrap();
        let differ =
            |t: &&Vec<u8>| core_layout(font, t, &at) != g.layout(MADE_FONT, t, &at).unwrap();
        let count = tried.iter().filter(differ).count();
        seen.push((*what, count));
    }
    // Other arguments: one more pixel of width, and the next alignment.
    for (what, other) in [
        (
            "a wider box",
            GameBox {
                width: at.width + (1 << 12),
                ..at
            },
        ),
        ("right-aligned", GameBox { halign: 2, ..at }),
        ("at the bottom", GameBox { valign: 2, ..at }),
    ] {
        let mut count = 0;
        for t in &tried {
            count += usize::from(core_layout(font, t, &at) != game_layout(&mut g, 1, t, &other));
        }
        seen.push((what, count));
    }
    assert_eq!(tried.len(), 6932);
    let expected = [
        ("the same", 0),
        ("e one wider", 4999),
        ("a wider space", 3123),
        ("a higher line", 6932),
        ("no width for a line feed", 2410),
        ("two cells changed places", 4759),
        ("a wider box", 146),
        ("right-aligned", 6932),
        ("at the bottom", 6932),
    ];
    assert_eq!(seen, expected);
}

/// Returns the first difference: tmds-core's value on the left.
macro_rules! same {
    ($core:expr, $game:expr, $($what:tt)+) => {
        let (core, game) = (&$core, &$game);
        if core != game {
            return Err(format!("{}: tmds-core {core:?}, the game {game:?}", format!($($what)+)));
        }
    };
}

// ---- screens ----

/// A palette in which every index has its own colour, so that a picture tells the indices.
fn index_palette(depth: Depth) -> Palette {
    let colours: Vec<u8> = (0..256u16).flat_map(|i| i.to_le_bytes()).collect();
    Palette::from_raw(depth, &colours).unwrap()
}

/// 15-bit colour to the RGBA of tmds-core: each part's five bits, then its upper three again.
fn rgba(pixel: Option<u16>) -> [u8; 4] {
    pixel.map_or([0; 4], |c| {
        let part = |shift: u16| {
            let v = c >> shift & 31;
            (v << 3 | v >> 2) as u8
        };
        [part(0), part(5), part(10), 255]
    })
}

/// A screen file, its tiles and its palette.
type ScreenFiles = [Vec<u8>; 3];

/// Gives the game the three files under one name.
fn give(g: &mut UiGame, folder: &str, name: &str, files: &ScreenFiles) {
    for (ext, data) in ["nsc", "ncgr", "nclr"].iter().zip(files) {
        g.file(&format!("graphics/2dmaps/{folder}/{name}.{ext}"), data)
            .unwrap();
    }
}

/// What the game shows of the files it was given, against tmds-core's reading of `files`: with the map's point (x, y) in the
/// display's corner, first the fields, then the picture. How many fields are flipped, and how many pixels are drawn.
fn compare_screen(
    g: &mut UiGame,
    name: &str,
    files: &ScreenFiles,
    (x, y): (i32, i32),
) -> Result<(usize, usize), String> {
    let screen = Screen::parse(&files[0]).unwrap_or_else(|e| panic!("{name}: {e}"));
    let chars = Characters::parse(&files[1]).unwrap_or_else(|e| panic!("{name}: {e}"));
    let palette = Palette::parse(&files[2]).unwrap_or_else(|e| panic!("{name}: {e}"));
    let game = g
        .screen("us", name, x, y)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let (w, h) = (usize::from(screen.width()), usize::from(screen.height()));
    same!(
        screen.depth() == Depth::Eight,
        game.eight_bit,
        "{name}: depth"
    );
    same!((8 * w as i32, 8 * h as i32), game.size, "{name}: size");
    same!(2 * w * h, game.byte_size as usize, "{name}: bytes");
    let entries: Vec<u16> = screen.entries().iter().map(|e| e.0).collect();
    same!(entries, game.entries, "{name}: entries");

    let (px, py) = ((x >> 12) as usize, (y >> 12) as usize);
    let offset = ((px % 8) as i32, (py % 8) as i32);
    same!(offset, game.offset, "{name}: offset");
    let mut flips = 0;
    for (i, p) in game.places.iter().enumerate() {
        let (col, row) = (i % 32 + px / 8, i / 32 + py / 8);
        if col >= w || row >= h {
            continue;
        }
        let e = screen.entries()[row * w + col];
        // The palette slot the entry's colour row went to; there are none for 256 colours.
        let slot = if game.eight_bit {
            0
        } else {
            game.palette_slots[usize::from(e.row())] & 15
        };
        let core = (e.tile(), e.flip_x(), e.flip_y(), slot);
        let there = (usize::from(p.tile), p.flip_x, p.flip_y, i32::from(p.slot));
        same!(core, there, "{name}: field {col} {row}");
        flips += usize::from(p.flip_x || p.flip_y);
    }
    let core = compose_screen(&screen, &chars, &palette).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut drawn = 0;
    for (i, p) in game.pixels.iter().enumerate() {
        let (col, row) = (i % 256 + px, i / 256 + py);
        let want = core.pixel(col as u32, row as u32).unwrap();
        same!(want, rgba(*p), "{name}: pixel {col} {row}");
        drawn += usize::from(p.is_some());
    }
    Ok((flips, drawn))
}

/// `MapScreen::load`, `placeTiles` and the rest of a map's way to the display, for all 115 screens.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_screen_is_shown_the_same() {
    built();
    let mut g = open();
    let mut seen = BTreeMap::new();
    let (mut flips, mut flipped, mut drawn, mut grey) = (0, 0, 0, 0);
    for entry in images().iter().filter(|e| e.kind == ImageKind::Screen) {
        let screen = &entry.arrangement.as_ref().expect("a screen file").file;
        let read = |f: &FileRef| f.read(rom(), vfs()).unwrap().into_owned();
        // Where nobody knows the palette, one in which every index has its own colour.
        let palette = match &entry.palettes[0].source {
            PaletteSource::File(f) => read(f),
            PaletteSource::Grey => {
                grey += 1;
                g2d::nclr(Depth::Eight, index_palette(Depth::Eight).colours())
            }
        };
        let files = [read(screen), read(&entry.tiles.file), palette];
        let (_, rest) = screen.path.split_once("/2dmaps/").expect("a screen's path");
        let (folder, name) = rest.split_once('/').unwrap();
        let name = name.strip_suffix(".nsc").unwrap();
        // The game takes tiles and palette of the screen's name; where files share one, it is given under that name.
        give(&mut g, folder, name, &files);
        let (f, d) = compare_screen(&mut g, name, &files, (0, 0)).unwrap_or_else(|e| panic!("{e}"));
        let depth = Screen::parse(&files[0]).unwrap().depth().bits();
        *seen.entry((folder.to_owned(), depth)).or_insert(0) += 1;
        flips += f;
        flipped += usize::from(f > 0);
        drawn += d;
    }
    // One folder only; 34 of 16 and 81 of 256 colours.
    let common = |depth| ("common".to_owned(), depth);
    assert_eq!(seen, BTreeMap::from([(common(4), 34), (common(8), 81)]));
    assert_eq!(grey, 5);
    assert_eq!((flipped, flips, drawn), (34, 3183, 5_135_009));
}

fn made_chars(r: &mut Rng, depth: Depth, size: Option<(u16, u16)>, tiles: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..tiles * depth.tile_bytes())
        .map(|_| match r.below(3) {
            0 => 0,
            _ => r.next() as u8,
        })
        .collect();
    g2d::ncgr(depth, size, 0, &data)
}

fn made_palette(r: &mut Rng, depth: Depth) -> Vec<u8> {
    g2d::nclr(depth, &std::array::from_fn(|_| r.next() as u16 & 0x7FFF))
}

fn made_screen(width: u16, height: u16, depth: Depth, entries: Vec<u16>) -> Vec<u8> {
    let fields = usize::from(width * height);
    assert_eq!(entries.len(), fields);
    let file = ScreenFile {
        width,
        height,
        depth,
        entries,
        marks: vec![0; fields.div_ceil(8)],
        grid: [0; 16],
        link: "made",
    };
    file.encode()
}

/// An entry of a screen file that the game takes for an empty place.
const EMPTY: u16 = 0xFFFF;

/// Made-up screens: every tile, flip and colour row, and maps larger than the display at any place.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn made_up_screens_are_shown_the_same() {
    built();
    let mut g = open();
    let mut r = Rng(0x5C4E_E115);
    let (mut flips, mut scrolled) = (0, 0);
    for n in 0..200 {
        let depth = [Depth::Four, Depth::Eight][n % 2];
        // The BG for 256 colours has room for 768 tiles; scrolling needs a file with 1024.
        let (width, height) = [(32, 24), (40, 25), (33, 31), (42, 24)][r.below(4)];
        let whole = (width, height) == (32, 24);
        let tiles = if whole { r.range(1, 768) as u16 } else { 1024 };
        let (used, rows) = match depth {
            Depth::Four => (tiles, 16),
            Depth::Eight => (tiles.min(700), 16),
        };
        let entries = (0..width * height)
            .map(|_| {
                let (flip, row) = (r.below(4) as u16, r.below(rows) as u16);
                let e = r.below(usize::from(used)) as u16 | flip << 10 | row << 12;
                if e == EMPTY { 0 } else { e }
            })
            .collect();
        let files = [
            made_screen(width, height, depth, entries),
            made_chars(&mut r, depth, Some((tiles, 1)), tiles.into()),
            made_palette(&mut r, depth),
        ];
        give(&mut g, "common", "made", &files);
        let most = (i32::from(width) * 8 - 256, i32::from(height) * 8 - 192);
        let at = (r.range(0, most.0 << 12), r.range(0, most.1 << 12));
        scrolled += usize::from(at.0 >> 12 != 0 || at.1 >> 12 != 0);
        flips += compare_screen(&mut g, "made", &files, at)
            .unwrap_or_else(|e| panic!("{e}"))
            .0;
    }
    assert_eq!((scrolled, flips), (152, 115_324));
}

/// **A known difference:** the game marks empty places of a map with 0xFFFF, so it leaves out a file's entry of that value (tile
/// 1023, both flips, colour row 15). tmds-core draws the tile. No file of the ROM has such an entry.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn the_game_leaves_out_one_entry() {
    built();
    let mut g = open();
    let mut entries = vec![EMPTY - 1; 32 * 24];
    entries[33] = EMPTY;
    let files = [
        made_screen(32, 24, Depth::Four, entries),
        g2d::ncgr(Depth::Four, Some((1024, 1)), 0, &[0x11; 1024 * 32]),
        g2d::nclr(Depth::Four, &[0x7FFF; 256]),
    ];
    give(&mut g, "common", "made", &files);
    let game = g.screen("us", "made", 0, 0).unwrap();
    for (i, p) in game.pixels.iter().enumerate() {
        let empty = (i % 256 / 8, i / 256 / 8) == (1, 1);
        assert_eq!(p.is_none(), empty, "pixel {} {}", i % 256, i / 256);
    }
    let why = compare_screen(&mut g, "made", &files, (0, 0)).unwrap_err();
    assert!(why.contains("field 1 1"), "{why}");

    let mut screens = 0;
    for f in vfs().files() {
        let path = vfs().index().path(f);
        if path.ends_with(".nsc") {
            let screen = Screen::parse(&read(&path)).unwrap();
            assert!(screen.entries().iter().all(|e| e.0 != EMPTY), "{path}");
            screens += 1;
        }
    }
    assert_eq!(screens, 115);
}

/// The comparison notices a screen in which one thing is different.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn wrong_screens_are_noticed() {
    built();
    let mut g = open();
    let mut r = Rng(0x0BAD_5C4E);
    let entries: Vec<u16> = (0..32 * 24).map(|i| (i % 700) | ((i % 13) << 12)).collect();
    let chars = made_chars(&mut r, Depth::Four, Some((768, 1)), 768);
    let palette = made_palette(&mut r, Depth::Four);
    let files = [
        made_screen(32, 24, Depth::Four, entries.clone()),
        chars,
        palette,
    ];
    let changed = |bits: u16| {
        let mut e = entries.clone();
        e[100] ^= bits;
        made_screen(32, 24, Depth::Four, e)
    };
    // A flip, a colour row, a tile: the entry; the last tile used and the last colour used: a pixel.
    let mut wrong: Vec<(&str, ScreenFiles)> = Vec::new();
    for bits in [0x400, 0x800, 0x1000, 1] {
        wrong.push((
            "entries",
            [changed(bits), files[1].clone(), files[2].clone()],
        ));
    }
    let mut other = files.clone();
    let tile_699 = other[1].len() - 16 - (768 - 699) * 32;
    other[1][tile_699] ^= 0xFF;
    wrong.push(("pixel", other));
    let mut other = files.clone();
    let last = other[2].len();
    // Row 12, colour 15: the 13 rows in use are 0 to 12.
    other[2][last - 512 + 2 * (12 * 16 + 15)] ^= 1;
    wrong.push(("pixel", other));

    give(&mut g, "common", "made", &files);
    compare_screen(&mut g, "made", &files, (0, 0)).unwrap_or_else(|e| panic!("{e}"));
    for (what, other) in &wrong {
        give(&mut g, "common", "made", other);
        let why = compare_screen(&mut g, "made", &files, (0, 0)).unwrap_err();
        assert!(why.contains(what), "{why}");
    }
    assert_eq!(wrong.len(), 6);
}

// ---- cells ----

/// An OAM entry by the DS's bit fields.
#[derive(Debug, PartialEq, Eq)]
struct Oam {
    x: i32,
    y: i32,
    shape_size: (u16, u16),
    eight_bit: bool,
    flips: (bool, bool),
    priority: u16,
    row: u16,
    /// Rotated, hidden, blended, mosaic.
    other: u16,
}

/// An entry, and its tile number.
fn oam([a, b, c]: [u16; 3]) -> (Oam, i32) {
    let entry = Oam {
        x: i32::from(b & 0x1FF),
        y: i32::from(a & 0xFF),
        shape_size: (a >> 14, b >> 14),
        eight_bit: a & 0x2000 != 0,
        flips: (b & 0x1000 != 0, b & 0x2000 != 0),
        priority: c >> 10 & 3,
        row: c >> 12,
        other: a & 0x1F00 | b & 0x0E00,
    };
    (entry, i32::from(c & 0x3FF))
}

/// Shape and size of an object of these pixels, by the DS's table.
fn shape_size(size: (u8, u8)) -> (u16, u16) {
    const SIZES: [[(u8, u8); 4]; 3] = [
        [(8, 8), (16, 16), (32, 32), (64, 64)],
        [(16, 8), (32, 8), (32, 16), (64, 32)],
        [(8, 16), (8, 32), (16, 32), (32, 64)],
    ];
    (0..12)
        .map(|i| (i / 4, i % 4))
        .find(|(a, b)| SIZES[*a][*b] == size)
        .map(|(a, b)| (a as u16, b as u16))
        .unwrap_or_else(|| panic!("no object of {size:?}"))
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Placed {
    objects: usize,
    /// Of those: put just below the display, because they lie above or below it.
    hidden: usize,
    /// Cells not drawn, because they lie outside the display.
    culled: usize,
    /// Objects whose tiles the game takes from elsewhere than tmds-core.
    other_tiles: usize,
}

/// `drawCell` for one cell at one place: every object of tmds-core's cell, in its order.
fn compare_objects(
    g: &mut UiGame,
    bank: &CellBank,
    i: usize,
    at: &SpriteAt,
    n: &mut Placed,
) -> Result<(), String> {
    let cell = bank.cell(i).unwrap();
    let (x, y) = (at.x >> 12, at.y >> 12);
    let drawn = g.objects(i, at).unwrap_or_else(|e| panic!("cell {i}: {e}"));
    let Some(o) = drawn else {
        // Then no visible pixel (the box holds them all) is on the display.
        let b = cell.bounds();
        let outside = x + i32::from(b.min_x) >= 256
            || x + i32::from(b.max_x) < 0
            || y + i32::from(b.min_y) >= 192
            || y + i32::from(b.max_y) < 0;
        same!(outside, true, "cell {i} left out at {x} {y}, box {b:?}");
        n.culled += 1;
        return Ok(());
    };
    let range = cell.tile_range();
    same!(
        (range.0 as i32, range.1 as i32),
        o.source,
        "cell {i}: tiles"
    );
    same!(cell.objs().len(), o.attributes.len(), "cell {i}: objects");
    assert_eq!(o.vram_offset, i32::from(at.vram_slot) * (32 << at.shift));
    assert_eq!(o.entries as usize, cell.objs().len().max(1));
    for (k, (obj, a)) in cell.objs().iter().zip(&o.attributes).enumerate() {
        let (game, tile) = oam(*a);
        let top = y + obj.y();
        let hidden = top > 192 || top + i32::from(obj.size().1) < 0;
        let core = Oam {
            x: (x + obj.x()) & 0x1FF,
            y: if hidden { 192 } else { top & 0xFF },
            shape_size: shape_size(obj.size()),
            eight_bit: obj.depth() == Depth::Eight,
            flips: (obj.flip_x(), obj.flip_y()),
            // The sprite's, not the file's.
            priority: u16::from(at.depth >> 6),
            row: u16::from(obj.row().wrapping_add(at.palette_offset) & 15),
            other: 0,
        };
        same!(core, game, "cell {i} object {k} at {x} {y}");
        let first_byte = tile * (32 << at.shift) - o.vram_offset;
        let own = usize::from(obj.tile()) * bank.tile_unit_bytes();
        n.other_tiles += usize::from(first_byte != own as i32);
        n.hidden += usize::from(hidden);
        n.objects += 1;
    }
    Ok(())
}

struct SpriteFiles {
    name: &'static str,
    cells: Vec<u8>,
    chars: Vec<u8>,
}

fn sprite_files() -> Vec<SpriteFiles> {
    let all: Vec<SpriteFiles> = images()
        .iter()
        .filter(|e| e.kind == ImageKind::Sprites)
        .map(|e| {
            let read = |f: &FileRef| f.read(rom(), vfs()).unwrap().into_owned();
            SpriteFiles {
                name: e.name,
                cells: read(&e.arrangement.as_ref().expect("a cell file").file),
                chars: read(&e.tiles.file),
            }
        })
        .collect();
    assert_eq!(all.len(), 45);
    all
}

/// The place that puts the top left corner of a cell's objects in the display's.
fn corner(bank: &CellBank, i: usize) -> (i32, i32) {
    let objs = bank.cell(i).unwrap().objs();
    let left = objs.iter().map(|o| o.x()).min().unwrap_or(0);
    let top = objs.iter().map(|o| o.y()).min().unwrap_or(0);
    (-left << 12, -top << 12)
}

/// `drawCell`: the OAM entries of all 2245 cells, whole on the display, and anywhere with fractions of pixels.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_cell_makes_the_same_objects() {
    built();
    let mut g = open();
    let mut r = Rng(0x0A3C_E115);
    let (mut whole, mut anywhere) = (Placed::default(), Placed::default());
    // By the size of the OBJ memory: which files' objects get other tiles, and how many.
    let mut other_tiles: [BTreeMap<&str, usize>; 3] = Default::default();
    let (mut cells, mut empty) = (0, 0);
    for f in sprite_files() {
        let bank = CellBank::parse(&f.cells).unwrap();
        assert_eq!(g.sprites(&f.cells, &f.chars).unwrap(), bank.cells().len());
        for (i, cell) in bank.cells().iter().enumerate() {
            cells += 1;
            empty += usize::from(cell.objs().is_empty());
            let (x, y) = corner(&bank, i);
            for shift in 0..3 {
                let at = SpriteAt {
                    x,
                    y,
                    depth: (shift << 6) as u8,
                    palette_offset: 0,
                    shift,
                    vram_slot: 8,
                };
                let before = whole.other_tiles;
                compare_objects(&mut g, &bank, i, &at, &mut whole)
                    .unwrap_or_else(|e| panic!("{}: {e}", f.name));
                let other = whole.other_tiles - before;
                if other != 0 {
                    *other_tiles[shift as usize].entry(f.name).or_insert(0) += other;
                }
            }
            for _ in 0..8 {
                let at = SpriteAt {
                    x: r.range(-(60 << 12), 300 << 12),
                    y: r.range(-(60 << 12), 240 << 12),
                    depth: r.next() as u8,
                    palette_offset: r.below(16) as u8,
                    shift: 0,
                    vram_slot: r.below(200) as u16,
                };
                compare_objects(&mut g, &bank, i, &at, &mut anywhere)
                    .unwrap_or_else(|e| panic!("{}: {e}", f.name));
            }
        }
    }
    assert_eq!((cells, empty), (2245, 156));
    assert_eq!(
        whole,
        Placed {
            objects: 3 * 2556,
            hidden: 0,
            culled: 0,
            other_tiles: 114,
        }
    );
    assert_eq!(
        anywhere,
        Placed {
            objects: 11_058,
            hidden: 89,
            culled: 8603,
            other_tiles: 97,
        }
    );
    // Two files whose numbers count 256 bytes, which the game takes for 32 (2.6); it never shows them. And numbers that are no
    // multiple of 2 or 4, which larger OBJ memories cannot address (5.3).
    let units = [("Editor/Cell/Coppers", 22), ("Editor/Cell/Divider", 4)];
    let expected = [
        BTreeMap::from(units),
        BTreeMap::from([units[0], units[1], ("Editor/Cell/EditorSprites", 4)]),
        BTreeMap::from([
            units[0],
            units[1],
            ("Editor/Cell/EditorSprites", 26),
            ("Fonts/Cell/Font48", 1),
            ("HUD/Cell/HUD_Small", 3),
            ("HUD/Cell/TimeIcon", 1),
            ("HUD/Cell/TimerIcon", 1),
        ]),
    ];
    assert_eq!(other_tiles, expected);
}

/// Made-up cells: objects of every shape, size, depth, row and flip.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn made_up_cells_make_the_same_objects() {
    built();
    let mut g = open();
    let mut r = Rng(0xCE11_CE11);
    let mut n = Placed::default();
    let mut kinds = BTreeSet::new();
    let (mut cells, mut flips) = (0, 0);
    let chars = made_chars(&mut r, Depth::Four, None, 256);
    for _ in 0..200 {
        let specs: Vec<CellSpec> = (0..r.range(1, 12))
            .map(|_| CellSpec {
                attributes: 0x800,
                // Larger than any cell can be: never left out.
                bounds: [600, 600, -600, -600],
                objs: (0..r.below(17))
                    .map(|_| {
                        let v = r.next();
                        let shape = (r.below(3) as u16) << 14;
                        let a1 = (v >> 16) as u16 & !0x0E00;
                        [v as u16 & 0x20FF | shape, a1, (v >> 32) as u16]
                    })
                    .collect(),
                tiles: (r.below(8) as u32 * 32, r.below(64) as u32 * 32),
            })
            .collect();
        let file = g2d::ncer(&specs, 0, b"");
        let bank = CellBank::parse(&file).unwrap();
        assert_eq!(g.sprites(&file, &chars).unwrap(), specs.len());
        for i in 0..specs.len() {
            cells += 1;
            for o in bank.cell(i).unwrap().objs() {
                kinds.insert((o.size(), o.depth().bits()));
                flips += usize::from(o.flip_x() || o.flip_y());
            }
            let at = SpriteAt {
                x: r.range(0, 256 << 12),
                y: r.range(0, 192 << 12),
                depth: r.next() as u8,
                palette_offset: r.next() as u8,
                shift: 0,
                vram_slot: 0,
            };
            compare_objects(&mut g, &bank, i, &at, &mut n).unwrap_or_else(|e| panic!("{e}"));
        }
    }
    assert_eq!((cells, flips, kinds.len()), (1331, 7886, 24));
    assert_eq!(
        n,
        Placed {
            objects: 10_411,
            hidden: 2814,
            culled: 0,
            other_tiles: 0,
        }
    );
}

/// The comparison notices a cell in which one bit of an object is different.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn wrong_cells_are_noticed() {
    built();
    let mut g = open();
    let spec = CellSpec {
        attributes: 0x800,
        bounds: [600, 600, -600, -600],
        objs: vec![[0x0010, 0x4020, 0x1000], [0x4008, 0x8010, 0x2004]],
        tiles: (0, 1024),
    };
    let file = |s: &CellSpec| g2d::ncer(std::slice::from_ref(s), 0, b"");
    let bank = CellBank::parse(&file(&spec)).unwrap();
    let chars = g2d::ncgr(Depth::Four, None, 0, &[0x11; 2048]);
    let at = SpriteAt {
        x: 0,
        y: 0,
        depth: 0,
        palette_offset: 0,
        shift: 0,
        vram_slot: 0,
    };
    let mut n = Placed::default();
    g.sprites(&file(&spec), &chars).unwrap();
    compare_objects(&mut g, &bank, 0, &at, &mut n).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((n.objects, n.other_tiles), (2, 0));
    let (mut noticed, mut tiles) = (0, 0);
    // Every bit but those refused (rotation, blending, mosaic, the unused ones, shape 3) and the priority, which the game
    // replaces.
    for (attribute, bits) in [(0, 0xE0FF_u16), (1, 0xF1FF), (2, 0xF3FF)] {
        for bit in (0..16).map(|b| 1 << b).filter(|b| bits & b != 0) {
            let mut other = spec.clone();
            other.objs[1][attribute] ^= bit;
            if other.objs[1][0] >> 14 == 3 {
                continue;
            }
            g.sprites(&file(&other), &chars).unwrap();
            let mut n = Placed::default();
            let r = compare_objects(&mut g, &bank, 0, &at, &mut n);
            noticed += usize::from(r.is_err());
            tiles += usize::from(r.is_ok() && n.other_tiles == 1);
        }
    }
    // 10 bits of the tile number, which are counted; 10 of attribute 0, 13 of attribute 1, the colour row.
    assert_eq!((noticed, tiles), (10 + 13 + 4, 10));
    // Another order, and another range of tiles.
    let mut other = spec.clone();
    other.objs.reverse();
    g.sprites(&file(&other), &chars).unwrap();
    assert!(compare_objects(&mut g, &bank, 0, &at, &mut n).is_err());
    let mut other = spec.clone();
    other.tiles.0 = 32;
    g.sprites(&file(&other), &chars).unwrap();
    assert!(compare_objects(&mut g, &bank, 0, &at, &mut n).is_err());
}

/// `bitmapBgDrawSprite`: the pixels of all cells. Drawn object by object, the last first, in the colour rows the game's own OAM
/// entries have; and at once, as the game does it, where one row does for the whole cell.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_cell_has_the_same_pixels() {
    built();
    let mut g = open();
    let (mut cells, mut drawn, mut at_once) = (0, 0u64, 0);
    let (mut order, mut skipped) = (BTreeMap::new(), BTreeMap::new());
    for f in sprite_files() {
        let bank = CellBank::parse(&f.cells).unwrap();
        let chars = Characters::parse(&f.chars).unwrap();
        g.sprites(&f.cells, &f.chars).unwrap();
        for (i, cell) in bank.cells().iter().enumerate() {
            if bank.tile_unit_bytes() != 32 && cell.objs().iter().any(|o| o.tile() != 0) {
                // The game counts these files' tiles in other units than the files do (2.6).
                *skipped.entry(f.name).or_insert(0) += 1;
                continue;
            }
            let at = corner(&bank, i);
            for offset in [0, 1, 7] {
                let depth = cell.objs().first().map_or(Depth::Four, |o| o.depth());
                let palette = index_palette(depth);
                let core = compose_cell(&bank, i, &chars, &palette, offset)
                    .unwrap_or_else(|e| panic!("{} {i}: {e}", f.name));
                let index: BTreeMap<[u8; 3], u8> = (0..=255).map(|c| (palette.rgb(c), c)).collect();
                let (w, h) = (core.image.width(), core.image.height());
                assert!(w <= 256 && h <= 192, "{} {i}: {w} x {h}", f.name);
                assert_eq!((-core.left << 12, -core.top << 12), at);
                let want: Vec<u8> = (0..256 * 192)
                    .map(|p| match core.image.pixel(p % 256, p / 256) {
                        Some([r, g, b, 255]) => index[&[r, g, b]],
                        _ => 0,
                    })
                    .collect();
                let sprite = SpriteAt {
                    x: at.0,
                    y: at.1,
                    depth: 0,
                    palette_offset: offset,
                    shift: 0,
                    vram_slot: 0,
                };
                let objects = g.objects(i, &sprite).unwrap().expect("on the display");
                let rows: Vec<Option<u8>> = (objects.attributes.iter())
                    .map(|a| oam(*a).0)
                    .map(|o| (!o.eight_bit).then_some(o.row as u8))
                    .collect();
                assert_eq!(rows.len(), cell.objs().len(), "{} {i}", f.name);
                if rows.is_empty() {
                    assert_eq!((w, h), (0, 0));
                    continue;
                }
                for (k, row) in rows.iter().enumerate().rev() {
                    let clear = k + 1 == rows.len();
                    g.draw(i, Some(k), at, *row, clear)
                        .unwrap_or_else(|e| panic!("{} {i} {k}: {e}", f.name));
                }
                let got = g.bitmap().unwrap();
                assert!(got == want, "{} {i} in row {offset}: other pixels", f.name);
                drawn += got.iter().filter(|p| **p != 0).count() as u64;
                if offset == 0 && rows.iter().all(|r| *r == rows[0]) {
                    g.draw(i, None, at, rows[0], true).unwrap();
                    at_once += 1;
                    if g.bitmap().unwrap() != want {
                        *order.entry(f.name).or_insert(0) += 1;
                    }
                }
            }
            cells += 1;
        }
    }
    let units = [("Editor/Cell/Coppers", 8), ("Editor/Cell/Divider", 1)];
    assert_eq!(skipped, BTreeMap::from(units));
    assert_eq!((cells, drawn), (2245 - 9, 3_155_250));
    // Of the 12 cells with overlapping objects, 10 look different when the first object is drawn first.
    assert_eq!(at_once, 2079);
    let desert = [
        ("Editor/Cell/DesertBlocks", 7),
        ("Editor/Cell/DesertFolders", 3),
    ];
    assert_eq!(order, BTreeMap::from(desert));
}

/// `editorUiShowFolder`: which picture stands for a piece, and the picture itself, for all 402 pieces. In folders of five, and in
/// longer ones at every place they can be scrolled to.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_piece_has_the_same_icon() {
    built();
    let catalog = Catalog::from_rom(rom(), vfs()).unwrap();
    let mut g = open();
    let (mut pieces, mut blank, mut bars) = ([0; 3], [0; 3], 0);
    for env in Environment::ALL {
        let e = env.index();
        let ids: Vec<i32> = (catalog.env(env).pieces_in_walk_order().iter())
            .map(|p| p.id.into())
            .collect();
        let place = |id: &i32| {
            let cell = block_icon_cell(*id as u8);
            cell.map_or(BarPlace::Folder, |c| BarPlace::Piece(c as u8))
        };
        // The game's cell of every piece, by its place on the bar.
        let mut cells = BTreeMap::new();
        for five in ids.chunks(5) {
            let bar = g.piece_bar(e as u8, five, 0).unwrap();
            let mut want = [BarPlace::Empty; 5];
            for (w, id) in want.iter_mut().zip(five) {
                *w = place(id);
            }
            assert_eq!(bar.places, want, "{} {five:?}", env.name());
            for (id, there) in five.iter().zip(bar.places) {
                let BarPlace::Piece(cell) = there else {
                    panic!("{} {id}: {there:?}", env.name());
                };
                cells.insert(*id, usize::from(cell));
            }
            bars += 1;
        }
        for nine in ids.chunks(9).filter(|c| c.len() > 4) {
            // With another folder at the end.
            let folder = [nine, &[255]].concat();
            for scroll in 0..=folder.len() - 3 {
                let bar = g.piece_bar(e as u8, &folder, scroll as i32).unwrap();
                let shown = [0, 1, 2].map(|i| place(&folder[scroll + i]));
                let want = [
                    BarPlace::Empty,
                    shown[0],
                    shown[1],
                    shown[2],
                    BarPlace::Empty,
                ];
                assert_eq!(bar.places, want, "{} {folder:?} {scroll}", env.name());
                bars += 1;
            }
        }
        // The files, by the program's names.
        let bar = g.piece_bar(e as u8, &[], 0).unwrap();
        assert_eq!(bar.places, [BarPlace::Empty; 5]);
        let name = block_icon_image(env);
        assert!(bar.pictures.eq_ignore_ascii_case(name), "{bar:?}");
        let entry = images().into_iter().find(|i| i.name == name).unwrap();
        let PaletteSource::File(colours) = &entry.palettes[0].source else {
            panic!("{name}: no palette");
        };
        let file = |name: &str| format!("/{}.", name.to_ascii_lowercase());
        let arrangement = &entry.arrangement.as_ref().unwrap().file;
        assert!(arrangement.path.contains(&file(&bar.pictures)));
        assert!(entry.tiles.file.path.contains(&file(&bar.pictures)));
        assert!(colours.path.contains(&file(&bar.colours)), "{colours:?}");

        // The game's drawing of that cell, in the colours of that file (its last 512 bytes).
        let read = |f: &FileRef| f.read(rom(), vfs()).unwrap().into_owned();
        let bank_file = read(arrangement);
        let bank = CellBank::parse(&bank_file).unwrap();
        g.sprites(&bank_file, &read(&entry.tiles.file)).unwrap();
        let palette = read(colours);
        let colours = palette[palette.len() - 512..].as_chunks::<2>().0;
        let icons = BlockIcons::load(rom(), vfs(), env).unwrap();
        for (id, cell) in cells {
            let at = corner(&bank, cell);
            let icon = icons.icon(id as u8).unwrap();
            let rows: Vec<Option<u8>> = (bank.cell(cell).unwrap().objs().iter())
                .map(|o| (o.depth() == Depth::Four).then_some(o.row()))
                .collect();
            for (k, row) in rows.iter().enumerate().rev() {
                g.draw(cell, Some(k), at, *row, k + 1 == rows.len())
                    .unwrap();
            }
            let game = g.bitmap().unwrap();
            let drawn = !rows.is_empty() && game.iter().any(|p| *p != 0);
            pieces[e] += 1;
            assert_eq!(icon.is_some(), drawn, "{} {id}", env.name());
            let Some(icon) = icon else {
                blank[e] += 1;
                continue;
            };
            for (i, p) in game.iter().enumerate() {
                let (x, y) = (i as u32 % 256, i as u32 / 256);
                let there = (*p != 0).then(|| u16::from_le_bytes(colours[usize::from(*p)]));
                let core = icon.pixel(x, y).unwrap_or([0; 4]);
                assert_eq!(core, rgba(there), "{} {id}: pixel {x} {y}", env.name());
            }
        }
    }
    assert_eq!(pieces.iter().sum::<usize>(), 402);
    assert_eq!((blank, bars), ([0, 0, 88], 435));
}

/// Inputs that would send the game outside its tables never reach it.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn what_the_game_would_misread_is_refused() {
    built();
    fn refused<T>(r: Result<T, OracleError>, what: &str) {
        match r {
            Err(OracleError::UiRejected(why)) => assert!(why.contains(what), "{what}: {why}"),
            Err(e) => panic!("{what}: {e}"),
            Ok(_) => panic!("{what}: not refused"),
        }
    }
    // The font script with one of its names misspelt.
    let script = read(FONTS_PATH);
    for (name, why) in [
        ("font20", "no global font20"),
        ("resource", "no resource name"),
        ("height", "height is not a number"),
        ("spaceWidth", "spaceWidth is not a number"),
        ("upperCaseOnly", "upperCaseOnly is not a boolean"),
        ("glyphs", "glyphs is Nil"),
    ] {
        let mut other = script.clone();
        let at = other.windows(name.len()).position(|w| w == name.as_bytes());
        other[at.unwrap()] = b'X';
        refused(FontScript::new(&other), why);
    }
    refused(FontScript::new(&script[..script.len() / 2]), "config/ui");

    let mut g = open();
    let chars = |tiles: u16| {
        let data = vec![0x11; usize::from(tiles) * 32];
        g2d::ncgr(Depth::Four, Some((tiles, 1)), 0, &data)
    };
    let palette = g2d::nclr(Depth::Four, &[1; 256]);
    let mut show = |(w, h): (u16, u16), entry: u16, tiles: u16, x: i32| {
        let screen = made_screen(w, h, Depth::Four, vec![entry; usize::from(w * h)]);
        give(
            &mut g,
            "common",
            "made",
            &[screen, chars(tiles), palette.clone()],
        );
        g.screen("us", "made", x, 0)
    };
    assert!(show((32, 24), 9, 10, 0).is_ok());
    refused(show((32, 24), 10, 10, 0), "a tile that does not exist");
    refused(show((32, 24), 11, 11, 0), "a tile that does not exist");
    refused(show((31, 24), 0, 10, 0), "smaller than the display");
    refused(show((33, 32), 0, 10, 0), "more than 1024 tiles");
    refused(show((40, 24), 0, 1023, 0), "without 1024 tiles");
    assert!(show((40, 24), 0, 1024, 1 << 15).is_ok());
    refused(g.screen("us", "other", 0, 0), "no such screen");

    // Each of the three files cut short, with the size in its header left as it was, made to fit, and made larger than the file.
    let whole = [
        made_screen(32, 24, Depth::Four, vec![9; 32 * 24]),
        chars(10),
        palette.clone(),
    ];
    give(&mut g, "common", "made", &whole);
    assert!(g.screen("us", "made", 0, 0).is_ok());
    let mut cut = 0;
    for (k, file) in whole.iter().enumerate() {
        let n = file.len();
        for len in [0, 8, 12, 16, 20, 24, 40, n / 2, n - 32, n - 2, n - 1] {
            for claimed in [n, len, n + 0x10_0000] {
                let mut files = whole.clone();
                files[k].truncate(len);
                if let Some(size) = files[k].get_mut(8..12) {
                    size.copy_from_slice(&(claimed as u32).to_le_bytes());
                }
                give(&mut g, "common", "made", &files);
                refused(g.screen("us", "made", 0, 0), "");
                cut += 1;
            }
        }
        // Whole, but with a larger size in the header, or in its first block's.
        for at in [8, 20] {
            let mut files = whole.clone();
            files[k][at + 2] += 0x10;
            give(&mut g, "common", "made", &files);
            refused(g.screen("us", "made", 0, 0), "");
            cut += 1;
        }
    }
    assert_eq!(cut, 3 * (11 * 3 + 2));
    give(&mut g, "common", "made", &whole);
    assert!(g.screen("us", "made", 0, 0).is_ok());

    // A cell whose second object needs tiles 4 to 7 of a file with 6.
    let spec = CellSpec {
        attributes: 0x800,
        bounds: [8, 8, 0, 0],
        objs: vec![[0, 0x4000, 0], [0, 0x4000, 4]],
        tiles: (0, 192),
    };
    let file = g2d::ncer(&[spec], 0, b"");
    let six = g2d::ncgr(Depth::Four, None, 0, &[0x11; 192]);
    assert_eq!(g.sprites(&file, &six).unwrap(), 1);
    assert!(g.draw(0, Some(0), (0, 0), Some(0), true).is_ok());
    refused(
        g.draw(0, Some(1), (0, 0), Some(0), true),
        "tiles past the end",
    );
    refused(g.draw(0, None, (0, 0), Some(0), true), "tiles past the end");
    refused(g.draw(0, Some(2), (0, 0), Some(0), true), "no such object");
    refused(g.draw(1, None, (0, 0), Some(0), true), "no such cell");
    refused(g.sprites(&file[..60], &six), "size");

    let archive = sounds().bytes;
    for len in [0, 0x3F, 0x100, 0x900] {
        let r = g.open_sounds(&archive[..len]);
        assert!(matches!(r, Err(OracleError::UiRejected(_))), "{len}: {r:?}");
    }
    // With the names, but without the files inside.
    g.open_sounds(&archive[..0x2000]).unwrap();
    refused(g.load_sounds("SEQARC_DRIVING"), "past the end");
    g.open_sounds(archive).unwrap();
    refused(g.loudness(&[128]), "above 127");
    refused(g.timer(1, 1 << 21), "a pitch of");
}

// ---- sounds ----

struct Sounds {
    bytes: &'static [u8],
    archive: SoundArchive,
    library: SoundLibrary,
}

fn sounds() -> Sounds {
    let bytes = rom().file(SOUND_DATA_PATH).expect("the sound archive");
    let archive = SoundArchive::parse(bytes).unwrap();
    let library = SoundLibrary::from_archive(&archive).unwrap();
    Sounds {
        bytes,
        archive,
        library,
    }
}

impl Sounds {
    /// tmds-core's id of what the game started, by its numbers.
    fn id(&self, archive: i32, sequence: i32) -> String {
        let a = &self.archive.effect_archives[archive as usize];
        let e = a.effects[sequence as usize].as_ref().expect("an effect");
        let set = a.name.strip_prefix("SEQARC_").unwrap();
        format!("{set}/{}", e.name).to_ascii_lowercase()
    }
}

/// `loadArchive`'s lists of names against tmds-core's.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn the_archive_has_the_same_names() {
    built();
    let s = sounds();
    let mut g = open();
    g.open_sounds(s.bytes).unwrap();
    let lower = |names: Vec<&str>| -> Vec<(Vec<u8>, i32)> {
        let names = names.iter().map(|n| n.to_ascii_lowercase().into_bytes());
        names.zip(0..).collect()
    };
    let core = [
        (
            SoundNames::Archives,
            s.archive.effect_archives.iter().map(|a| &*a.name).collect(),
        ),
        (
            SoundNames::Sequences,
            s.archive.sequences.iter().map(|a| &*a.name).collect(),
        ),
        (SoundNames::Streams, Vec::new()),
        (
            SoundNames::WaveArchives,
            s.archive.wave_archives.iter().map(|a| &*a.name).collect(),
        ),
    ];
    let mut counts = Vec::new();
    for (list, names) in core {
        let game = g.sound_names(list).unwrap();
        counts.push(game.len());
        let game: Vec<_> = game.into_iter().map(|n| (n.name, n.number)).collect();
        assert_eq!(game, lower(names), "{list:?}");
    }
    assert_eq!(counts, [21, 4, 0, 25]);
}

/// One effect of tmds-core's, archive `n`, place `k`, found and read by the game in its own archive: from the name to the
/// recording. The volume the game sets.
fn compare_effect(g: &mut UiGame, s: &Sounds, n: usize, k: usize) -> Result<i32, String> {
    let e = s.archive.effect_archives[n].effects[k].as_ref();
    let e = e.expect("no unused numbers");
    let id = s.id(n as i32, k as i32);
    let (mut set, mut record_volume) = (0, 0);
    // The game compares names without regard to case.
    for name in [e.name.clone(), e.name.to_ascii_lowercase()] {
        let Some(GameSound::Effect {
            archive,
            sequence,
            bank,
            volume,
            parameters,
            commands: (at, available),
        }) = g.play(&name, false).unwrap()
        else {
            return Err(format!("{id}: the game does not find it"));
        };
        same!((n as i32, k as i32), (archive, sequence), "{id}: place");
        same!(i32::from(e.bank), bank, "{id}: bank");
        let [channel, player, number] = e.priorities;
        let record = [e.volume, channel, player, number].map(i32::from);
        same!(record, parameters, "{id}: volume and priorities");
        record_volume = parameters[0] as u8;
        let there = &s.bytes[at..at + available.min(e.commands.len())];
        same!(e.commands, there, "{id}: commands");
        set = volume;
    }
    // The commands are read by tmds-core: the driver that would run them is ARM7 code.
    let effect = s.library.effect(&id).expect("an effect");
    let (program, note, velocity) = (e.commands[1], e.commands[2], e.commands[3]);
    let i = g
        .instrument(e.bank, program, note)
        .unwrap()
        .expect("an instrument");
    let wave = &effect.wave;
    same!(wave.offset(), i.offset, "{id}: recording");
    same!(i32::from(wave.timer()), i.timer, "{id}: timer");
    // "As recorded": the note leaves the timer as it is, and no volume takes anything away.
    let pitch = (i32::from(note) - i.root_note) * 64;
    same!(
        wave.timer(),
        g.timer(i.timer as u16, pitch).unwrap(),
        "{id}: pitch"
    );
    let sustain = i.envelope[2] as u8;
    let l = g.loudness(&[velocity, record_volume, sustain]).unwrap();
    same!((0, (127, 0)), (l.decibel, l.register), "{id}: loudness");
    same!(64, i.pan, "{id}: pan");
    Ok(set)
}

/// From a name to a recording: `load`, `play`, the bank, the instrument, the wave; every effect, and the music by name.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_effect_is_found_the_same() {
    built();
    let s = sounds();
    let mut g = open();
    g.open_sounds(s.bytes).unwrap();
    let (mut effects, mut music, mut volumes) = (0, 0, BTreeSet::new());
    for (n, a) in s.archive.effect_archives.iter().enumerate() {
        g.load_sounds(&a.name).unwrap();
        // The banks of the effects, each once.
        let mut banks: Vec<i32> = a.effects.iter().flatten().map(|e| e.bank.into()).collect();
        banks.dedup();
        assert_eq!(g.banks_loaded().unwrap(), banks, "{}", a.name);
        let loaded = g.sound_names(SoundNames::Loaded).unwrap();
        assert_eq!(loaded.len(), a.effects.len());
        for k in 0..a.effects.len() {
            volumes.insert(compare_effect(&mut g, &s, n, k).unwrap_or_else(|e| panic!("{e}")));
            effects += 1;
        }
        // A name of an archive that is not loaded.
        let other = if a.name.contains("HORN") {
            "MENU_MOVE"
        } else {
            "HORN"
        };
        assert_eq!(g.play(other, false).unwrap(), None);
    }
    for (n, m) in s.library.music.iter().enumerate() {
        assert_eq!(g.play(&m.name, true).unwrap(), None, "not loaded yet");
        g.load_sounds(&m.name).unwrap();
        let game = g.play(&m.name, true).unwrap();
        let Some(GameSound::Music { sequence, volume }) = game else {
            panic!("{} was not played", m.name);
        };
        assert_eq!(sequence, n as i32);
        volumes.insert(volume);
        music += 1;
    }
    assert_eq!((effects, music), (47, 4));
    // Full volume, 127, through the game's own volume setting (2.1), and what that takes away: 0.1 dB.
    assert_eq!(volumes, BTreeSet::from([126]));
    let l = g.loudness(&[126]).unwrap();
    assert_eq!((l.decibel, l.register), (-1, (126, 0)));
}

/// The comparison notices an archive in which one thing is different.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn wrong_sounds_are_noticed() {
    built();
    let s = sounds();
    let mut g = open();
    let mut wrong_effects = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = s.bytes.to_vec();
        change(&mut bytes);
        g.open_sounds(&bytes).unwrap();
        let mut wrong = Vec::new();
        for (n, a) in s.archive.effect_archives.iter().enumerate() {
            g.load_sounds(&a.name).unwrap();
            for k in 0..a.effects.len() {
                if let Err(why) = compare_effect(&mut g, &s, n, k) {
                    wrong.push(why);
                }
            }
        }
        wrong
    };
    assert_eq!(wrong_effects(&|_| {}), Vec::<String>::new());
    let find = |b: &[u8], what: &[u8]| b.windows(what.len()).position(|w| w == what).unwrap();
    // Two records of a sequence archive changed places.
    let wrong = wrong_effects(&|b| {
        let mut from = 0;
        let records = loop {
            let at = from + find(&b[from..], b"SSAR");
            if b[at + 0x1C] >= 2 {
                break at + 0x20;
            }
            from = at + 4;
        };
        let (first, second) = b[records..records + 24].split_at_mut(12);
        first.swap_with_slice(second);
    });
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    // A name with another letter.
    let wrong = wrong_effects(&|b| {
        let at = find(b, b"SKID_DIRT\0");
        b[at] = b'X';
    });
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].contains("does not find it"), "{wrong:?}");
    // One bit of a recording's timer.
    let timer = s
        .library
        .effect("driving/countdown_1")
        .unwrap()
        .wave
        .offset()
        + 4;
    let wrong = wrong_effects(&|b| b[timer] ^= 1);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].contains("countdown_1: timer"), "{wrong:?}");
    // The volume in the first effect's record. tmds-core's side keeps the archive as it was.
    let wrong = wrong_effects(&|b| {
        let record = find(b, b"SSAR") + 0x20;
        b[record + 6] -= 1;
    });
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].contains("volume and priorities"), "{wrong:?}");
}

/// `SND_CalcTimer`, `SND_CalcDecibelSquare`, `SND_CalcChannelVolume`: tmds-core has no counterpart (it plays nothing at another
/// pitch or volume), so this only shows that the host build computes what the spec says these functions do (3).
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn pitch_and_loudness_are_the_ones_described() {
    built();
    let mut g = open();
    let mut r = Rng(0x50_4E44);
    for _ in 0..20_000 {
        let timer = r.range(0x10, 0xFFFF);
        let pitch = r.range(-3 * 768, 3 * 768);
        // 64 steps a semitone, 12 semitones an octave: twice the rate, half the timer.
        let exact = f64::from(timer) * 2f64.powf(-f64::from(pitch) / 768.0);
        let game = f64::from(g.timer(timer as u16, pitch).unwrap());
        // The table's 16 bits, and rounding down.
        let close = (exact * (1.0 - 2e-5) - 1.0..=exact * (1.0 + 2e-5)).contains(&game);
        let limits = (exact < 17.0 && game == 16.0) || (exact > 65_534.0 && game == 65_535.0);
        assert!(close || limits, "{timer} by {pitch}: {game}, not {exact}");
    }
    for v in 1..=127u8 {
        let l = g.loudness(&[v]).unwrap();
        // The square of the volume, in tenths of a decibel.
        let exact = 400.0 * (f64::from(v) / 127.0).log10();
        let close = (f64::from(l.decibel) - exact).abs() <= 1.5;
        assert!(v < 4 || close, "{v}: {} not {exact}", l.decibel);
        // What the register lets through: its 0 to 127, divided by 1, 2, 4 or 16; the table is right to one and a half steps.
        let (volume, divisor) = l.register;
        let through = f64::from(volume) / f64::from([1, 2, 4, 16][usize::from(divisor)]) / 127.0;
        let want = 10f64.powf(f64::from(l.decibel) / 200.0);
        assert!(
            (through - want).abs() <= 1.5 / 127.0,
            "{v}: {through}, not {want}"
        );
    }
    assert_eq!(g.loudness(&[0]).unwrap().register, (0, 3));
}

/// That a recording's loop start and length count words, seen without the struct that says so. The SDK has two versions of it: words,
/// in 12 bytes, for the DS, and samples, in 16, for its tools. A wave ends where the next one of its archive starts, by the archive's
/// table, or at the end of the file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_loop_points_count_words() {
    let bytes = sounds().bytes;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let half = |at: usize| usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let archives = (0..bytes.len() - 0x3C)
        .step_by(4)
        .filter(|at| bytes[*at..].starts_with(b"SWAR\xFF\xFE"));
    let (mut found, mut waves, mut words, mut samples) = (0, 0, 0, 0);
    for start in archives {
        found += 1;
        let count = word(start + 0x38);
        let mut ends: Vec<usize> = (0..count).map(|i| word(start + 0x3C + 4 * i)).collect();
        ends.push(word(start + 8));
        for w in ends.windows(2) {
            let (at, size) = (start + w[0], w[1] - w[0]);
            assert_eq!(bytes[at], 2, "ADPCM");
            waves += 1;
            words += usize::from(12 + 4 * (half(at + 6) + word(at + 8)) == size);
            // Eight samples a word, after the word the decoder starts from; to the next whole word.
            let length = word(at + 8).saturating_add(word(at + 12));
            samples += usize::from((16 + 4 + length.div_ceil(8).saturating_mul(4)) == size);
        }
    }
    assert_eq!((found, waves), (25, 146));
    assert_eq!((words, samples), (waves, 0));
}

/// `SND_ReadInstData` and `SND_GetWaveDataAddress`: every instrument and wave, those of the music included.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_instrument_is_read_the_same() {
    built();
    let s = sounds();
    let mut g = open();
    g.open_sounds(s.bytes).unwrap();
    // What tmds-core divides by the timer for the rate (`rate_hz`).
    assert_eq!(g.timer_clock().unwrap(), BASE_CLOCK_HZ as i32);
    let (mut instruments, mut loops) = (0, 0);
    for (b, bank) in s.archive.banks.iter().enumerate() {
        for (p, core) in bank.instruments.iter().enumerate() {
            let i = g.instrument(b as u16, p as u8, 60).unwrap().unwrap();
            assert_eq!(i.kind, 1);
            let slot = usize::from(core.wave_archive_slot);
            assert_eq!(
                i.wave,
                [i32::from(core.wave), i32::from(core.wave_archive_slot)]
            );
            assert_eq!(i.wave_archive, i32::from(bank.wave_archives[slot]));
            let envelope = [core.attack, core.decay, core.sustain, core.release];
            assert_eq!(i.envelope, envelope.map(i32::from));
            assert_eq!(
                (i.root_note, i.pan),
                (core.root_note.into(), core.pan.into())
            );
            let (_, w) = s.archive.wave(b as u16, p as u8).unwrap();
            assert_eq!(i.offset, w.offset());
            assert_eq!((i.format, w.format()), (2, WaveFormat::ImaAdpcm));
            assert_eq!(
                (i.rate, i.timer),
                (w.stored_rate().into(), w.timer().into())
            );
            // Words of 8 samples, the first of which is the decoder's start.
            let samples = (i.loop_start + i.loop_length) * 8 - 8;
            assert_eq!(samples as usize, w.sample_count());
            let start = i.looped.then_some((i.loop_start * 8 - 8) as usize);
            assert_eq!(start, w.loop_start());
            instruments += 1;
            loops += usize::from(i.looped);
        }
        let past = bank.instruments.len() as u8;
        assert_eq!(g.instrument(b as u16, past, 60).unwrap(), None);
    }
    assert_eq!((instruments, loops), (146, 36));
}

/// The audio manager's archives: which effect a name means in the menus, in the editor and in a race with every car and skin.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR and TMDS_ROM"]
fn every_situation_has_the_same_sounds() {
    built();
    let s = sounds();
    let mut g = open();
    g.open_sounds(s.bytes).unwrap();
    let program: Vec<String> = g
        .sound_names(SoundNames::Program)
        .unwrap()
        .into_iter()
        .map(|n| String::from_utf8(n.name).unwrap())
        .collect();
    let names: BTreeSet<String> = (s.library.effects.iter())
        .map(|e| e.name.to_ascii_lowercase())
        .collect();
    assert_eq!(program.iter().cloned().collect::<BTreeSet<_>>(), names);
    // By name, what is played in a situation.
    let mut heard = BTreeSet::new();
    let mut lookup = |g: &mut UiGame, situation| -> BTreeMap<String, String> {
        let first = g.situation(situation).unwrap();
        let mut found = BTreeMap::new();
        for name in &program {
            if let Some(GameSound::Effect {
                archive, sequence, ..
            }) = g.play(name, false).unwrap()
            {
                let id = s.id(archive, sequence);
                assert!(s.library.effect(&id).is_some(), "{id}");
                heard.insert(id.clone());
                found.insert(name.clone(), id);
            }
        }
        // What starts with the loading: the ambience or the race's music.
        match first {
            Some(GameSound::Effect {
                archive, sequence, ..
            }) => {
                found.insert("first".into(), s.id(archive, sequence));
            }
            Some(GameSound::Music { sequence, .. }) => {
                let m = &s.library.music[sequence as usize];
                found.insert("first".into(), m.name.clone());
            }
            None => {}
        }
        found
    };
    let mut counts = Vec::new();
    let menus = lookup(&mut g, Situation::Menus);
    counts.push(menus.len());
    let editor = lookup(&mut g, Situation::Editor);
    counts.push(editor.len());
    for environment in Environment::ALL {
        let index = environment.index() as u8;
        let set = environment.name().to_ascii_lowercase();
        for skin in 0..16 {
            for test_drive in [false, true] {
                let situation = if test_drive {
                    Situation::TestDrive {
                        environment: index,
                        skin,
                    }
                } else {
                    Situation::Race {
                        environment: index,
                        skin,
                    }
                };
                let found = lookup(&mut g, situation);
                assert_eq!(found["horn"], horn_for_skin(skin), "skin {skin}");
                let engine = ["car_idle", "car_low", "car_med"].map(|n| found[n].clone());
                assert_eq!(engine, engine_sounds(environment));
                for name in ["checkpoint", "lap", "speedboost"] {
                    assert_eq!(found[name], format!("{set}/{name}"));
                }
                let first = if test_drive {
                    format!("amb_{set}/ambient")
                } else {
                    format!("SEQARC_{}Music", environment.name())
                };
                assert_eq!(found["first"], first);
                counts.push(found.len());
            }
        }
    }
    let unused = (s.library.effects.iter()).filter(|e| e.playback == Playback::Never);
    let counts: BTreeMap<usize, usize> = counts.iter().fold(BTreeMap::new(), |mut m, c| {
        *m.entry(*c).or_insert(0) += 1;
        m
    });
    // The menus' 3 + 3 names, the editor's 4 more; 48 races and 48 test drives, each with what it starts.
    assert_eq!(
        counts,
        BTreeMap::from([(6, 1), (10, 1), (19, 48), (27, 48)])
    );
    // All 47 can be found by a name the program has. Which of them no code asks for was found by reading (2.1).
    assert_eq!((heard.len(), unused.count()), (47, 4));
}
