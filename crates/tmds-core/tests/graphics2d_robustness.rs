//! 2D graphics on made-up files (no ROM data): pixels and text positions worked out by hand, and hostile input.

mod common;
#[path = "common/g2d.rs"]
mod g2d;

use std::collections::BTreeSet;

use common::Rng;
use g2d::{CellSpec, ScreenFile, container, ncer, ncgr, nclr};
use tmds_core::graphics2d::{
    Animations, CellBank, Certainty, Characters, Depth, Font, FontSet, Frame, Graphics2dError,
    Group, HAlign, ImageKind, MAX_IMAGE_SIDE, MAX_OBJ_PIXELS, MAX_TEXT_BYTES, NO_WRAP, Obj,
    Palette, PaletteSource, PlacedGlyph, PlayMode, Screen, TextBox, TextLayout, Usage, VAlign,
    compose_cell, compose_screen, compose_sheet, compose_text, compose_tiles, encode_latin1,
    images, menus, palettes, widen,
};

// ---- Made-up files. ----

/// Colour i is (i mod 32, i / 32, 31).
fn colours() -> [u16; 256] {
    std::array::from_fn(|i| ((i % 32) | ((i / 32) << 5) | (31 << 10)) as u16)
}

/// The RGBA pixel of colour i.
fn colour(i: u16) -> [u8; 4] {
    [widen(i % 32), widen(i / 32), 255, 255]
}

const CLEAR: [u8; 4] = [0; 4];

fn palette_file() -> Vec<u8> {
    nclr(Depth::Four, &colours())
}

/// 4-bit tiles, each with one pixel: tile t has index t + 1 at (t, 0).
fn dots(count: usize) -> Vec<u8> {
    let mut v = vec![0; 32 * count];
    for t in 0..count {
        let index = (t as u8 % 15) + 1;
        v[32 * t + t % 8 / 2] = if t % 2 == 0 { index } else { index << 4 };
    }
    v
}

fn screen_file(width: u16, height: u16, depth: Depth, entries: Vec<u16>) -> Vec<u8> {
    let tiles = entries.len();
    ScreenFile {
        width,
        height,
        depth,
        entries,
        marks: vec![0xA5; tiles.div_ceil(8)],
        grid: [7; 16],
        link: "..\\Made\\Up.ncg",
    }
    .encode()
}

/// Two cells: two overlapping 8 x 8 objects, and none.
fn cells_file() -> Vec<u8> {
    let cells = [
        CellSpec {
            attributes: 0x0803,
            bounds: [7, 7, -4, -2],
            // Tile 0, row 1, at (-4, -2); tile 1, row 2, at (0, -2).
            objs: vec![[0x00FE, 0x01FC, 0x1000], [0x00FE, 0x0000, 0x2001]],
            tiles: (0, 64),
        },
        CellSpec {
            tiles: (64, 0),
            ..CellSpec::default()
        },
    ];
    ncer(&cells, 0, b"\0\0\0\0name\0")
}

fn animation_file() -> Vec<u8> {
    let mut abnk: Vec<u8> = [1u16, 2].iter().flat_map(|v| v.to_le_bytes()).collect();
    for v in [24u32, 40, 56, 0, 0, 2, 0x1_0000, 2, 0] {
        abnk.extend(v.to_le_bytes());
    }
    // Two frames, results 0 and 2.
    for (result, ticks) in [(0u32, 4u32), (2, 9)] {
        abnk.extend(result.to_le_bytes());
        abnk.extend((ticks | 0xBEEF << 16).to_le_bytes());
    }
    abnk.extend([1, 0, 0, 0]);
    container(
        b"RNAN",
        0x0100,
        &[
            (b"KNBA", abnk),
            (b"LBAL", vec![0; 8]),
            (b"TXEU", vec![0; 4]),
        ],
    )
}

// ---- Decoding and drawing. ----

#[test]
fn colours_and_grey_levels() {
    let p = Palette::parse(&palette_file()).unwrap();
    assert_eq!(p.depth(), Depth::Four);
    assert_eq!(p.colours(), &colours());
    assert_eq!(p.rgb(33), [8, 8, 255]);
    assert_eq!([0, 1, 16, 31].map(widen), [0, 8, 132, 255]);

    // The top bit is not a colour.
    let raw = Palette::from_raw(Depth::Four, &0xFFFFu16.to_le_bytes()).unwrap();
    assert_eq!((raw.rgb(0), raw.rgb(1)), ([255; 3], [0; 3]));
    assert!(Palette::from_raw(Depth::Four, &[0; 3]).is_err());
    assert!(matches!(
        Palette::from_raw(Depth::Eight, &[0; 514]),
        Err(Graphics2dError::Limit { found: 257, .. })
    ));

    let four = Palette::grey(Depth::Four);
    assert_eq!((four.rgb(0), four.rgb(15)), ([0; 3], [255; 3]));
    assert_eq!(four.rgb(5), four.rgb(16 * 9 + 5));
    let eight = Palette::grey(Depth::Eight);
    assert_eq!((eight.rgb(0), eight.rgb(255)), ([0; 3], [255; 3]));
}

/// The left pixel of a byte is its low nibble; index 0 is transparent in every row.
#[test]
fn a_screen_places_flips_and_colours_tiles() {
    // Tile 0 empty; tile 1 with index 1 at (0, 0), 2 at (1, 0) and 3 at (7, 7).
    let mut data = vec![0; 64];
    data[32] = 0x21;
    data[63] = 0x30;
    let chars = Characters::parse(&ncgr(Depth::Four, Some((2, 1)), 0, &data)).unwrap();
    assert_eq!((chars.tile_count(), chars.size_tiles()), (2, Some((2, 1))));
    let p = Palette::parse(&palette_file()).unwrap();

    // Plain in row 0, flipped left-right in row 1, top-bottom in row 2, both in row 15; then the empty tile.
    let entries = vec![1, 0x1401, 0x2801, 0xFC01, 0, 0x5000];
    let file = screen_file(3, 2, Depth::Four, entries);
    let screen = Screen::parse(&file).unwrap();
    assert_eq!(
        (screen.link_name().as_str(), screen.grid()),
        ("Up", &[7; 16])
    );
    let image = compose_screen(&screen, &chars, &p).unwrap();
    assert_eq!((image.width(), image.height()), (24, 16));
    let mut want = BTreeSet::new();
    for (x, y, i) in [
        (0, 0, 1),
        (1, 0, 2),
        (7, 7, 3),
        (15, 0, 17),
        (14, 0, 18),
        (8, 7, 19),
        (16, 7, 33),
        (17, 7, 34),
        (23, 0, 35),
        (7, 15, 241),
        (6, 15, 242),
        (0, 8, 243),
    ] {
        assert_eq!(image.pixel(x, y), Some(colour(i)), "({x}, {y})");
        want.insert((x, y));
    }
    for y in 0..16 {
        for x in 0..24 {
            let there = image.pixel(x, y) != Some(CLEAR);
            assert_eq!(there, want.contains(&(x, y)), "({x}, {y})");
        }
    }
    assert_eq!(image.pixel(24, 0), None);

    // What is behind.
    assert!(image.has_transparency());
    let white = image.clone().over([255; 3]);
    assert!(!white.has_transparency());
    assert_eq!(white.pixel(0, 0), Some(colour(1)));
    assert_eq!(white.pixel(2, 0), Some([255; 4]));
    let board = image.over_checkerboard();
    assert_ne!(board.pixel(3, 0), board.pixel(9, 0));
    assert_eq!(board.pixel(3, 0), board.pixel(9, 9));
}

/// 8-bit tiles use all colours, and the entry's row counts for nothing.
#[test]
fn an_8_bit_screen_ignores_rows() {
    let mut data = vec![0; 64];
    data[9] = 200;
    let chars = Characters::parse(&ncgr(Depth::Eight, Some((1, 1)), 0, &data)).unwrap();
    let p = Palette::parse(&palette_file()).unwrap();
    let screen = Screen::parse(&screen_file(2, 1, Depth::Eight, vec![0, 0x3000])).unwrap();
    let image = compose_screen(&screen, &chars, &p).unwrap();
    assert_eq!(image.pixel(1, 1), Some(colour(200)));
    assert_eq!(image.pixel(9, 1), Some(colour(200)));

    let four = Screen::parse(&screen_file(1, 1, Depth::Four, vec![0])).unwrap();
    assert!(matches!(
        compose_screen(&four, &chars, &p),
        Err(Graphics2dError::DepthMismatch { .. })
    ));
}

#[test]
fn a_cell_draws_its_first_object_in_front() {
    let bank = CellBank::parse(&cells_file()).unwrap();
    // Two full tiles, of index 1 and of index 2, with a hole at the top left of the first.
    let mut data = vec![0x11; 32];
    data.extend([0x22; 32]);
    data[2] = 0x10;
    let chars = Characters::parse(&ncgr(Depth::Four, None, 0x10, &data)).unwrap();
    assert_eq!((chars.size_tiles(), chars.mapping_mode()), (None, 0x10));
    let p = Palette::parse(&palette_file()).unwrap();
    let c = compose_cell(&bank, 0, &chars, &p, 0).unwrap();
    assert_eq!((c.left, c.top), (-4, -2));
    assert_eq!((c.image.width(), c.image.height()), (12, 8));
    // Row 1 in front, row 2 behind it and right of it, and through the hole at (4, 0).
    assert_eq!(c.image.pixel(3, 0), Some(colour(17)));
    assert_eq!(c.image.pixel(4, 0), Some(colour(34)));
    assert_eq!(c.image.pixel(5, 0), Some(colour(17)));
    assert_eq!(c.image.pixel(8, 7), Some(colour(34)));

    // The game recolours by adding to the row, modulo 16.
    let c = compose_cell(&bank, 0, &chars, &p, 14).unwrap();
    assert_eq!(c.image.pixel(3, 0), Some(colour(15 * 16 + 1)));
    assert_eq!(c.image.pixel(8, 7), Some(colour(2)));

    let empty = compose_cell(&bank, 1, &chars, &p, 0).unwrap();
    assert_eq!((empty.image.width(), empty.image.rgba().len()), (0, 0));
    assert!(matches!(
        compose_cell(&bank, 2, &chars, &p, 0),
        Err(Graphics2dError::Cell { cell: 2, count: 2 })
    ));

    // The sheet: the same pixels at the place it tells.
    let sheet = compose_sheet(&bank, &chars, &p, 0, 512).unwrap();
    assert_eq!((sheet.image.width(), sheet.image.height()), (26, 8));
    let at = sheet.cells[0];
    assert_eq!((at.x, at.origin_x, at.origin_y), (0, 4, 2));
    assert_eq!(sheet.image.pixel(8, 7), Some(colour(34)));
    assert_eq!(sheet.cells[1].x, 14);
    let narrow = compose_sheet(&bank, &chars, &p, 0, 1).unwrap();
    assert_eq!((narrow.image.width(), narrow.image.height()), (12, 18));
}

/// Tile numbers count from the cell's own tiles in the bank's unit; tiles run left to right, then down; objects flip as a
/// whole.
#[test]
fn a_cell_finds_and_flips_its_tiles() {
    // One 16 x 8 object, 8-bit, flipped left-right, tile number 1.
    let objs = vec![[0x6000, 0x1000, 1]];
    let cell = |unit: u32, size: usize| {
        let spec = CellSpec {
            objs: objs.clone(),
            tiles: (64, size as u32),
            ..CellSpec::default()
        };
        CellBank::parse(&ncer(&[spec], unit, b"")).unwrap()
    };
    let p = Palette::parse(&palette_file()).unwrap();
    for (mapping, start) in [(0, 32), (3, 256)] {
        let bank = cell(mapping, start + 128);
        assert_eq!(bank.tile_unit_bytes(), start);
        let mut data = vec![0; 64 + start + 128];
        data[64 + start] = 100;
        data[64 + start + 64 + 1] = 101;
        // Whole 8-bit tiles.
        data.resize(data.len().next_multiple_of(64), 0);
        let chars = Characters::parse(&ncgr(Depth::Eight, None, 0, &data)).unwrap();
        let c = compose_cell(&bank, 0, &chars, &p, 5).unwrap();
        assert_eq!(c.image.pixel(15, 0), Some(colour(100)));
        assert_eq!(c.image.pixel(15 - 9, 0), Some(colour(101)));
        let there = c.image.rgba().as_chunks::<4>().0.iter();
        assert_eq!(there.filter(|p| **p != CLEAR).count(), 2);

        // One byte less for the cell, or no tiles there at all.
        let bank = cell(mapping, start + 127);
        assert!(matches!(
            compose_cell(&bank, 0, &chars, &p, 0),
            Err(Graphics2dError::CellTiles { cell: 0, .. })
        ));
        let few = Characters::parse(&ncgr(Depth::Eight, None, 0, &data[..64])).unwrap();
        let e = compose_cell(&cell(mapping, start + 128), 0, &few, &p, 0).unwrap_err();
        assert!(
            matches!(e, Graphics2dError::CellTiles { size: 64, .. }),
            "{e}"
        );
    }
}

#[test]
fn objects() {
    let o = Obj::new([0x8080, 0x4100, 0xABFF]).unwrap();
    assert_eq!((o.x(), o.y(), o.size()), (-256, -128, (8, 32)));
    assert_eq!((o.tile(), o.priority(), o.row()), (0x3FF, 2, 10));
    assert_eq!(
        (o.depth(), o.flip_x(), o.flip_y()),
        (Depth::Four, false, false)
    );
    let o = Obj::new([0x607F, 0xF0FF, 0]).unwrap();
    assert_eq!((o.x(), o.y(), o.size()), (255, 127, (64, 32)));
    assert_eq!(
        (o.depth(), o.flip_x(), o.flip_y()),
        (Depth::Eight, true, true)
    );
    // Shape 3; rotation, hiding, blending, window, mosaic; rotation parameters.
    for bad in [
        [0xC000, 0, 0],
        [0x0100, 0, 0],
        [0x0200, 0, 0],
        [0x0400, 0, 0],
        [0x0800, 0, 0],
        [0x1000, 0, 0],
        [0, 0x0200, 0],
    ] {
        assert!(Obj::new(bad).is_err(), "{bad:04x?}");
    }
}

#[test]
fn an_animation_with_two_frames() {
    let a = Animations::parse(&animation_file()).unwrap();
    assert!(a.moves());
    assert_eq!(a.max_cell(), Some(1));
    let [s] = a.sequences() else {
        panic!("one sequence")
    };
    assert_eq!((s.mode, s.loop_start), (PlayMode::ForwardLoop, 0));
    let frame = |cell, duration_ticks| Frame {
        cell,
        duration_ticks,
        filler: 0xBEEF,
    };
    assert_eq!(s.frames, [frame(1, 4), frame(0, 9)]);
}

#[test]
fn the_icon_has_no_header() {
    let p = Palette::from_raw(Depth::Four, &palette_file()[40..72]).unwrap();
    let c = Characters::from_raw(Depth::Four, &dots(16), 4).unwrap();
    assert_eq!(c.size_tiles(), Some((4, 4)));
    let image = compose_tiles(&c, &p, 4, 0).unwrap();
    assert_eq!((image.width(), image.height()), (32, 32));
    // Tile 6: the third of the second row.
    assert_eq!(image.pixel(16 + 6, 8), Some(colour(7)));
    for (len, width) in [(31, 4), (32 * 3, 4), (64, 0)] {
        assert!(Characters::from_raw(Depth::Four, &vec![0; len], width).is_err());
    }
}

// ---- Hostile files. ----

/// Everything a viewer would do with a file, whatever its type. Returns whether it decoded.
fn use_file(file: &[u8]) -> bool {
    let p = Palette::grey(Depth::Four);
    let mut decoded = false;
    if let Ok(c) = Characters::parse(file) {
        let _ = compose_tiles(&c, &p, 7, 3);
        decoded = true;
    }
    if let Ok(p) = Palette::parse(file) {
        let _ = p.rgb(255);
        decoded = true;
    }
    if let Ok(s) = Screen::parse(file) {
        let chars = Characters::from_raw(s.depth(), &[0x11; 128], 1).unwrap();
        let _ = compose_screen(&s, &chars, &p);
        let _ = s.link_name();
        decoded = true;
    }
    if let Ok(b) = CellBank::parse(file) {
        let chars = Characters::from_raw(Depth::Four, &[0x11; 128], 1).unwrap();
        let _ = compose_sheet(&b, &chars, &p, 1, 100);
        for i in 0..b.cells().len().min(8) {
            let _ = compose_cell(&b, i, &chars, &p, 0);
        }
        decoded = true;
    }
    if let Ok(a) = Animations::parse(file) {
        let _ = (a.moves(), a.max_cell());
        decoded = true;
    }
    decoded
}

fn all_files() -> [Vec<u8>; 6] {
    [
        ncgr(Depth::Four, Some((2, 1)), 0, &dots(2)),
        ncgr(Depth::Eight, None, 0x10, &dots(4)),
        palette_file(),
        screen_file(3, 2, Depth::Four, vec![1, 0x1401, 0x2801, 0xFC01, 0, 0]),
        cells_file(),
        animation_file(),
    ]
}

#[test]
fn truncated_and_longer_files_are_errors() {
    for file in all_files() {
        assert!(use_file(&file));
        for len in 0..file.len() {
            assert!(!use_file(&file[..len]), "{len} of {}", file.len());
        }
        for more in 1..5 {
            let mut longer = file.clone();
            longer.resize(file.len() + more, 0);
            assert!(!use_file(&longer));
        }
    }
}

#[test]
fn corrupted_files_never_panic() {
    let mut rng = Rng::new(0x2D);
    let mut decoded = 0;
    for file in all_files() {
        for _ in 0..4000 {
            let mut f = file.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(f.len());
                f[at] = rng.next_u64() as u8;
            }
            decoded += usize::from(use_file(&f));
        }
        // Every 32-bit word as a huge number, a small one and zero.
        for at in 0..file.len() - 3 {
            for v in [u32::MAX, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF, 1, 0] {
                let mut f = file.clone();
                f[at..at + 4].copy_from_slice(&v.to_le_bytes());
                decoded += usize::from(use_file(&f));
            }
        }
    }
    // Pixels and colours can be anything, so some still decode.
    assert!(decoded > 1000, "{decoded}");
}

/// Declared sizes far beyond the file: refused at once, before anything is allocated for them.
#[test]
fn declared_sizes_are_not_believed() {
    let with = |file: &[u8], at: usize, bytes: &[u8]| {
        let mut f = file.to_vec();
        f[at..at + bytes.len()].copy_from_slice(bytes);
        f
    };
    let [chars, _, _, screen, cells, animation] = all_files();
    // The data size of CHAR, then its shape.
    assert!(Characters::parse(&with(&chars, 24 + 16, &u32::MAX.to_le_bytes())).is_err());
    assert!(Characters::parse(&with(&chars, 24, &[0xFE, 0xFF, 0xFF, 0xFF])).is_err());
    // A screen of 2^32 - 1 by 2^32 - 1, of none, and of 1025 tiles.
    let e = Screen::parse(&with(&screen, 24, &[0xFF; 8])).unwrap_err();
    assert!(matches!(e, Graphics2dError::Limit { .. }), "{e}");
    assert!(Screen::parse(&with(&screen, 24, &[0; 8])).is_err());
    let big = screen_file(41, 25, Depth::Four, vec![0; 1025]);
    let e = Screen::parse(&big).unwrap_err();
    assert!(
        matches!(e, Graphics2dError::Limit { found: 1025, .. }),
        "{e}"
    );
    let full = screen_file(32, 32, Depth::Four, vec![0; 1024]);
    assert!(Screen::parse(&full).is_ok());
    // 65535 cells, 65535 objects, 65535 sequences and frames.
    assert!(CellBank::parse(&with(&cells, 24, &[0xFF, 0xFF])).is_err());
    let e = CellBank::parse(&with(&cells, 48, &[0xFF, 0xFF])).unwrap_err();
    assert!(
        matches!(e, Graphics2dError::Limit { found: 0xFFFF, .. }),
        "{e}"
    );
    assert!(Animations::parse(&with(&animation, 24, &[0xFF; 4])).is_err());
    // Blocks: too many, of size 0, of size 7, past the end.
    let e = Palette::parse(&with(&palette_file(), 14, &[0xFF, 0xFF])).unwrap_err();
    assert!(matches!(e, Graphics2dError::Limit { .. }), "{e}");
    for size in [0u32, 7, 0x1000, u32::MAX] {
        assert!(Palette::parse(&with(&palette_file(), 20, &size.to_le_bytes())).is_err());
    }
}

/// Fields that repeat what others say must agree.
#[test]
fn contradictions_are_errors() {
    let [chars, _, _, screen, ..] = all_files();
    for file in all_files() {
        // The file size, one too small.
        let mut f = file.clone();
        f[8] -= 1;
        assert!(!use_file(&f));
    }
    // The ESCR block after 16 + 8 + 16 bytes and 6 entries of SCRN: its second entry with another tile, row or flip.
    let second = 40 + 12 + 8 + 16 + 4;
    for (byte, bit) in [(0, 2), (2, 1), (3, 8)] {
        let mut f = screen.clone();
        f[second + byte] ^= bit;
        let e = Screen::parse(&f).unwrap_err();
        assert!(
            matches!(
                e,
                Graphics2dError::Unexpected {
                    what: "ESCR entry",
                    ..
                }
            ),
            "{e}"
        );
    }
    // CPOS, the last 8 bytes, with another width.
    let mut f = chars;
    let at = f.len() - 4;
    f[at] += 1;
    assert!(Characters::parse(&f).is_err());
}

#[test]
fn references_out_of_range_are_errors() {
    let p = Palette::grey(Depth::Four);
    let chars = Characters::from_raw(Depth::Four, &dots(2), 1).unwrap();
    let screen = Screen::parse(&screen_file(1, 1, Depth::Four, vec![2])).unwrap();
    assert_eq!(
        compose_screen(&screen, &chars, &p),
        Err(Graphics2dError::Tile { tile: 2, count: 2 })
    );
    // A transfer range at the end of the number space.
    let spec = CellSpec {
        objs: vec![[0, 0, 0x3FF]],
        tiles: (u32::MAX, u32::MAX),
        ..CellSpec::default()
    };
    let bank = CellBank::parse(&ncer(&[spec], 3, b"")).unwrap();
    assert!(matches!(
        compose_cell(&bank, 0, &chars, &p, 0),
        Err(Graphics2dError::CellTiles { .. })
    ));
    // An animation's result past the end.
    let mut a = animation_file();
    a[24 + 48..24 + 52].copy_from_slice(&4u32.to_le_bytes());
    assert!(Animations::parse(&a).is_err());
}

/// Many cells whose objects lie far apart would make a sheet of gigabytes.
#[test]
fn a_huge_sheet_is_refused() {
    let far = CellSpec {
        objs: vec![[0x0080, 0x0100, 0], [0x007F, 0x00FF, 0]],
        tiles: (0, 32),
        ..CellSpec::default()
    };
    let bank = CellBank::parse(&ncer(&vec![far.clone(); 20_000], 0, b"")).unwrap();
    let chars = Characters::from_raw(Depth::Four, &dots(1), 1).unwrap();
    let p = Palette::grey(Depth::Four);
    let e = compose_sheet(&bank, &chars, &p, 0, 4096).unwrap_err();
    assert!(matches!(e, Graphics2dError::ImageTooLong { .. }), "{e}");
    // Both sides within the limit, but too many pixels.
    let fewer = CellBank::parse(&ncer(&vec![far; 150], 0, b"")).unwrap();
    let e = compose_sheet(&fewer, &chars, &p, 0, MAX_IMAGE_SIDE).unwrap_err();
    assert!(matches!(e, Graphics2dError::ImageTooLarge { .. }), "{e}");
    assert!(compose_cell(&bank, 19_999, &chars, &p, 0).is_ok());
    assert!(matches!(
        compose_tiles(&chars, &p, usize::MAX, 0),
        Err(Graphics2dError::ImageTooLong { .. })
    ));
}

/// An image can be a texture: no side is longer than the limit, however few pixels it has.
#[test]
fn no_side_is_too_long() {
    let p = Palette::grey(Depth::Four);
    let longest = MAX_IMAGE_SIDE as usize / 8;
    for (tiles, ok) in [(longest, true), (longest + 1, false)] {
        let chars = Characters::from_raw(Depth::Four, &vec![0x11; 32 * tiles], 1).unwrap();
        for width in [1, tiles] {
            let image = compose_tiles(&chars, &p, width, 0);
            assert_eq!(image.is_ok(), ok, "{tiles} tiles, {width} wide");
            if let Err(e) = image {
                assert!(matches!(e, Graphics2dError::ImageTooLong { .. }), "{e}");
            }
        }
    }
    // A sheet gets more columns than asked for rather than fail: 819 rows of 10 pixels fit.
    let cell = CellSpec {
        objs: vec![[0, 0, 0]],
        tiles: (0, 32),
        ..CellSpec::default()
    };
    let bank = CellBank::parse(&ncer(&vec![cell; 1000], 0, b"")).unwrap();
    let chars = Characters::from_raw(Depth::Four, &dots(1), 1).unwrap();
    let sheet = compose_sheet(&bank, &chars, &p, 0, 1).unwrap();
    assert_eq!((sheet.image.width(), sheet.image.height()), (18, 4998));
    assert_eq!(sheet.cells.len(), 1000);
}

/// Small images can still take for ever when thousands of objects lie on one another.
#[test]
fn stacked_objects_are_limited() {
    // 128 objects of 64 x 64 pixels in one place: 2^19 pixels a cell, so 64 cells are the most.
    let cell = CellSpec {
        objs: vec![[0, 0xC000, 0]; 128],
        tiles: (0, 2048),
        ..CellSpec::default()
    };
    let p = Palette::grey(Depth::Four);
    let chars = Characters::from_raw(Depth::Four, &[0x11; 2048], 1).unwrap();
    let limited = |e: Graphics2dError| {
        assert!(
            matches!(
                e,
                Graphics2dError::Limit {
                    limit: MAX_OBJ_PIXELS,
                    ..
                }
            ),
            "{e}"
        );
    };
    let bank = CellBank::parse(&ncer(&vec![cell; 65], 0, b"")).unwrap();
    limited(compose_sheet(&bank, &chars, &p, 0, 512).unwrap_err());
    let glyph = PlacedGlyph {
        cell: 0,
        x_raw: 0,
        y_raw: 0,
    };
    let mut layout = TextLayout {
        glyphs: vec![glyph; 65],
        width_raw: 0,
        height_raw: 0,
    };
    limited(compose_text(&layout, &bank, &chars, &p, 0).unwrap_err());
    layout.glyphs.truncate(2);
    assert!(compose_text(&layout, &bank, &chars, &p, 0).is_ok());
    assert!(compose_cell(&bank, 64, &chars, &p, 0).is_ok());
}

// ---- Fonts. ----

/// Letters a-z 9 wide (so 10 further on), `1` 4 wide, a space of 5, lines of 16 pixels.
fn font() -> Font {
    let mut glyphs: Vec<(u8, u8)> = (b'a'..=b'z').map(|c| (c, 9)).collect();
    glyphs.push((b'1', 4));
    Font::new("font20", "Made/Up", 16 << 12, 5 << 12, false, &glyphs).unwrap()
}

const ONE: u8 = 26;

/// (character or `1`, x, y) in pixels of each glyph.
fn places(l: &TextLayout) -> Vec<(char, i32, i32)> {
    l.glyphs
        .iter()
        .map(|g| {
            assert_eq!((g.x_raw & 0xFFF, g.y_raw & 0xFFF), (0, 0));
            let c = if g.cell == ONE { b'1' } else { b'a' + g.cell };
            (char::from(c), g.x_raw >> 12, g.y_raw >> 12)
        })
        .collect()
}

fn within(width: i32) -> TextBox {
    TextBox {
        width_raw: width << 12,
        ..TextBox::default()
    }
}

#[test]
fn a_line_of_text() {
    let f = font();
    let l = f.layout(b"ab c", &TextBox::default()).unwrap();
    assert_eq!(places(&l), [('a', 0, 0), ('b', 10, 0), ('c', 25, 0)]);
    assert_eq!((l.width_raw, l.height_raw), (35 << 12, 16 << 12));
    assert_eq!(f.text_width_raw(b"ab c"), 35 << 12);
    // A character without a glyph is drawn as 1 and as wide.
    let l = f.layout(b"a~b", &TextBox::default()).unwrap();
    assert_eq!(places(&l), [('a', 0, 0), ('1', 10, 0), ('b', 15, 0)]);
    assert_eq!(f.text_width_raw(b"a~b"), 25 << 12);
    assert_eq!((f.cell(b'~'), f.cell(b'c')), (None, Some(2)));
    // The text ends at a NUL.
    assert_eq!(
        f.layout(b"a\0b", &TextBox::default()).unwrap().glyphs.len(),
        1
    );
    let nothing = f.layout(b"", &TextBox::default()).unwrap();
    assert_eq!((nothing.width_raw, nothing.height_raw), (0, 16 << 12));
}

#[test]
fn lines_wrap_and_align() {
    let f = font();
    let l = f.layout(b"ab cd", &within(25)).unwrap();
    let left = [('a', 0, 0), ('b', 10, 0), ('c', 0, 16), ('d', 10, 16)];
    assert_eq!(places(&l), left);
    assert_eq!((l.width_raw, l.height_raw), (20 << 12, 32 << 12));
    for (h_align, shift) in [(HAlign::Centre, 10), (HAlign::Right, 20)] {
        let at = TextBox {
            h_align,
            ..within(25)
        };
        let l = f.layout(b"ab cd", &at).unwrap();
        assert_eq!(places(&l), left.map(|(c, x, y)| (c, x - shift, y)));
    }
    // A word longer than a line is cut.
    let l = f.layout(b"abcd", &within(25)).unwrap();
    assert_eq!(
        places(&l),
        [('a', 0, 0), ('b', 10, 0), ('c', 0, 16), ('d', 10, 16)]
    );
    // One, two and three lines, by their middle and by the last.
    for (text, centre, last) in [
        (&b"a"[..], 8, 0),
        (b"ab cd", 0, -16),
        (b"ab cd ef", -8, -32),
    ] {
        for (v_align, y) in [(VAlign::Centre, centre), (VAlign::LastLine, last)] {
            let at = TextBox {
                v_align,
                y_raw: 100 << 12,
                ..within(25)
            };
            let l = f.layout(text, &at).unwrap();
            assert_eq!(places(&l)[0].2, 100 + y, "{v_align:?}");
        }
    }
}

/// 5.2: the game's three quirks.
#[test]
fn the_quirks_are_kept() {
    let f = font();
    // After a line feed the line starts 1 pixel to the right.
    let l = f.layout(b"a\nb", &TextBox::default()).unwrap();
    assert_eq!(places(&l), [('a', 0, 0), ('b', 1, 16)]);
    // In a word carried to the next line, a character without a glyph moves the next one by 1 only.
    let l = f.layout(b"aa ~b", &within(25)).unwrap();
    assert_eq!(
        places(&l),
        [('a', 0, 0), ('a', 10, 0), ('1', 0, 16), ('b', 1, 16)]
    );
    // A word wider than the line right after a line feed: an empty line, and its first two letters overlap.
    let l = f.layout(b"\nabcd", &within(25)).unwrap();
    assert_eq!(
        places(&l),
        [('a', 0, 32), ('b', 1, 32), ('c', 11, 32), ('d', 0, 48)]
    );
}

#[test]
fn capitals_only() {
    let glyphs = [(b'A', 3), (0xC4, 7), (b'z', 5)];
    let f = Font::new("font20", "Made/Up", 0, 0, true, &glyphs).unwrap();
    assert_eq!((f.cell(b'a'), f.advance(b'a')), (Some(0), 4));
    assert_eq!((f.cell(0xE4), f.advance(0xE4)), (Some(1), 8));
    // Z has no glyph, so z loses its own.
    assert_eq!(f.cell(b'z'), None);
    // Not one of the letters the game replaces.
    assert_eq!(f.cell(0xE3), None);
    assert!(f.is_upper_case_only());
}

#[test]
fn typed_text_becomes_latin_1() {
    assert_eq!(encode_latin1("aé\n"), [b'a', 0xE9, b'\n']);
    // Not in Latin-1, and NUL, which would end the text: something no font has.
    let odd = encode_latin1("€\0b");
    assert_eq!((odd.len(), odd[2]), (3, b'b'));
    let l = font().layout(&odd, &TextBox::default()).unwrap();
    assert_eq!(places(&l), [('1', 0, 0), ('1', 5, 0), ('b', 10, 0)]);
    // Every kind of line end is one line feed.
    assert_eq!(encode_latin1("a\r\nb\nc\rd\r\r\n\n"), b"a\nb\nc\nd\n\n\n");
}

/// A page can explain why "€5" looks like "15".
#[test]
fn unsupported_characters_are_named() {
    let f = font();
    let typed = "€a b\r\n1é€\t\0é\u{7F}A";
    let t = f.encode(typed);
    assert_eq!(t.bytes, encode_latin1(typed));
    assert_eq!(t.unsupported, ['€', 'é', '\t', '\0', '\u{7F}', 'A']);
    // Those are the ones drawn as 1: eight times here, besides the 1 itself.
    let drawn = f.layout(&t.bytes, &TextBox::default()).unwrap();
    let ones = drawn.glyphs.iter().filter(|g| g.cell == ONE).count();
    assert_eq!(ones, 8 + 1);
    assert_eq!(f.encode("plain text 11").unsupported, []);
}

/// Glyphs over one another: the earlier one is in front.
#[test]
fn a_text_is_drawn() {
    let cells: Vec<CellSpec> = (0..2)
        .map(|i| CellSpec {
            // Up from the baseline.
            objs: vec![[0x00F8, 0, 0]],
            tiles: (32 * i, 32),
            ..CellSpec::default()
        })
        .collect();
    let bank = CellBank::parse(&ncer(&cells, 0, b"")).unwrap();
    let mut data = vec![0x11; 32];
    data.extend([0x22; 32]);
    let chars = Characters::from_raw(Depth::Four, &data, 1).unwrap();
    let p = Palette::parse(&palette_file()).unwrap();
    let glyph = |cell, x_raw, y_raw| PlacedGlyph { cell, x_raw, y_raw };
    let mut layout = TextLayout {
        // The second half a pixel left of 4: rounded down.
        glyphs: vec![glyph(0, 0, 0), glyph(1, (4 << 12) - 2048, 0)],
        width_raw: 0,
        height_raw: 0,
    };
    let t = compose_text(&layout, &bank, &chars, &p, 1).unwrap();
    assert_eq!((t.left, t.top), (0, -8));
    assert_eq!((t.image.width(), t.image.height()), (11, 8));
    assert_eq!(t.image.pixel(7, 0), Some(colour(17)));
    assert_eq!(t.image.pixel(8, 0), Some(colour(18)));

    // A layout made by hand can say anything.
    layout.glyphs.push(glyph(2, 0, 0));
    assert!(matches!(
        compose_text(&layout, &bank, &chars, &p, 0),
        Err(Graphics2dError::Cell { cell: 2, .. })
    ));
    layout.glyphs = vec![glyph(0, i32::MIN, i32::MAX), glyph(0, i32::MAX, i32::MIN)];
    assert!(matches!(
        compose_text(&layout, &bank, &chars, &p, 0),
        Err(Graphics2dError::ImageTooLong { .. })
    ));
    layout.glyphs.clear();
    let t = compose_text(&layout, &bank, &chars, &p, 0).unwrap();
    assert_eq!(t.image.width(), 0);
}

#[test]
fn any_text_and_metrics_lay_out() {
    let mut rng = Rng::new(0xF0);
    let some = [0, 1, -1, 4096, 100 << 12, NO_WRAP, i32::MAX, i32::MIN];
    for round in 0..3000 {
        let mut pick = || some[rng.below(some.len())];
        let (height, space) = (pick(), pick());
        let at = TextBox {
            x_raw: pick(),
            y_raw: pick(),
            width_raw: pick(),
            h_align: [HAlign::Left, HAlign::Centre, HAlign::Right][round % 3],
            v_align: [VAlign::FirstLine, VAlign::Centre, VAlign::LastLine][round / 3 % 3],
        };
        // Sometimes without a `1`, sometimes with a glyph for the space or the line feed.
        let glyphs: Vec<(u8, u8)> = (0..rng.below(8))
            .map(|_| (b"1 \nabc~"[rng.below(7)], rng.next_u64() as u8))
            .collect();
        let f = Font::new("font20", "Made/Up", height, space, round % 2 == 0, &glyphs).unwrap();
        let text: Vec<u8> = (0..rng.below(60))
            .map(|_| b"ab~1  \nc"[rng.below(8)])
            .collect();
        let l = f.layout(&text, &at).unwrap();
        assert!(l.glyphs.len() <= text.len());
        assert!(l.glyphs.iter().all(|g| usize::from(g.cell) < glyphs.len()));
    }
    let f = font();
    assert!(f.layout(&vec![b'a'; MAX_TEXT_BYTES], &within(1)).is_ok());
    assert!(f.layout(&vec![b' '; MAX_TEXT_BYTES], &within(1)).is_ok());
    assert_eq!(
        f.layout(&vec![b'a'; MAX_TEXT_BYTES + 1], &within(1)),
        Err(Graphics2dError::TextTooLong {
            len: MAX_TEXT_BYTES + 1
        })
    );
    assert!(Font::new("font20", "", 0, 0, false, &[(b'a', 1); 256]).is_err());
    assert!(FontSet::from_chunk(b"not a script").is_err());
}

// ---- The catalogue without a ROM. ----

#[test]
fn the_catalogue_makes_sense() {
    let all = images();
    assert_eq!(all.len(), 161);
    let of = |k: ImageKind| all.iter().filter(|e| e.kind == k).count();
    assert_eq!(
        [ImageKind::Screen, ImageKind::Sprites, ImageKind::Icon].map(of),
        [115, 45, 1]
    );
    let names: BTreeSet<String> = all.iter().map(|e| e.name.to_ascii_lowercase()).collect();
    assert_eq!(names.len(), 161);
    assert!(all.is_sorted_by_key(|e| e.group));
    for g in Group::ALL {
        // Titles tell the pictures of a group apart.
        let titles: Vec<&str> = all
            .iter()
            .filter(|e| e.group == g)
            .map(|e| e.title)
            .collect();
        let distinct: BTreeSet<&&str> = titles.iter().collect();
        assert!(!titles.is_empty());
        assert_eq!(distinct.len(), titles.len(), "{}", g.label());
    }
    for e in &all {
        assert_eq!(e.arrangement.is_none(), e.kind == ImageKind::Icon);
        assert_eq!(e.animation.is_some(), e.kind == ImageKind::Sprites);
        // Grey stands for an unknown palette, and nothing used has one.
        let grey = e.palettes[0].source == PaletteSource::Grey;
        assert!(!grey || e.certainty() == Certainty::Unknown, "{}", e.name);
        if e.usage.is_named() {
            assert!(e.certainty() <= Certainty::ByFolder, "{}", e.name);
        }
        // Every file offered as a palette is in the list for choosers, under the same title.
        for p in &e.palettes {
            if let PaletteSource::File(f) = &p.source {
                let listed = palettes().into_iter().find(|l| l.file == *f).unwrap();
                assert_eq!(listed.title, p.title, "{}", e.name);
                assert_eq!(listed.for_sprites, e.kind == ImageKind::Sprites);
            }
        }
    }
    // 105 files and the icon's.
    assert_eq!(palettes().len(), 106);
}

#[test]
fn menus_show_known_backgrounds() {
    let all = images();
    let find = |name: &str| all.iter().find(|e| e.name == name).unwrap();
    let mut shown = BTreeSet::new();
    for m in menus() {
        for name in [Some(m.top), m.bottom].into_iter().flatten() {
            let e = find(name);
            assert_eq!(e.kind, ImageKind::Screen);
            let european = m.title.ends_with("European version");
            let want = if european && e.usage != Usage::Shown {
                Usage::EuropeOnly
            } else {
                Usage::Shown
            };
            assert_eq!(e.usage, want, "{name}");
            shown.insert(e.name);
        }
    }
    let pairs: BTreeSet<_> = menus().map(|m| m.title).collect();
    assert_eq!((pairs.len(), menus().count()), (47, 47));
    // Every menu picture in use is in some pair, but for the bars drawn over the credits.
    let missing: Vec<&str> = all
        .iter()
        .filter(|e| [Group::MenuTop, Group::MenuBottom].contains(&e.group))
        .filter(|e| matches!(e.usage, Usage::Shown | Usage::EuropeOnly))
        .map(|e| e.name)
        .filter(|n| !shown.contains(n))
        .collect();
    assert_eq!(missing, ["FrontEnd/Screen/TileMapOverlayBG"]);
    let solo: Vec<&str> = find("FrontEnd/Screen/GameModeTopBG").menus().collect();
    assert_eq!(solo, ["Solo"]);
}
