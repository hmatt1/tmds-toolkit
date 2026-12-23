//! 2D graphics against the user's own ROM: all 468 files, the catalogue and the fonts (`docs/formats/graphics-2d.md` 7,
//! 10). Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test graphics2d_corpus -- --include-ignored` (one test also needs
//! `TMDS_DECOMP_DIR`). When included and a variable is missing they fail, never pass. No value read from the ROM is
//! written here except the counts the spec states; pixels and positions are covered by the SHA-1 of texts generated
//! from the ROM.

#[path = "common/g2d.rs"]
mod g2d;
#[path = "common/sources.rs"]
mod sources;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::OnceLock;

use tmds_core::graphics2d::{
    Animations, Artwork, BlockIcons, CellBank, Certainty, Characters, Depth, FileRef, FontSet,
    Group, HAlign, ImageEntry, ImageKind, Palette, PaletteSource, PlayMode, Screen, Store, TextBox,
    Usage, VAlign, block_icon_cell, block_icon_image, compose_text, compose_tiles, image_files,
    images, load_palette, menus, missing_files, palettes,
};
use tmds_core::pieces::{Catalog, Environment};
use tmds_core::rom::{Rom, sha1_hex};
use tmds_core::strings::{Language, Part, TextTable, Tokens, str_path, tokens_path};
use tmds_core::vfs::Vfs;

/// SHA-1 of [`pixel_text`]. When it was pinned the text was byte for byte what the spec author's separate Python decoder
/// made of the same files.
const PIXELS_SHA1: &str = "f12a61b1c6fa74ed4bfa17d81a80e1fd2c6d4833";
/// SHA-1 of [`layout_text`], checked the same way with a separate Python version of `layoutText`.
const LAYOUTS_SHA1: &str = "02217901e7241b92b658b667ae40908dc79f0e8c";
/// SHA-1 of [`catalogue_text`]: every title and match, so that no change goes unseen.
const CATALOGUE_SHA1: &str = "b4ce65ebb23d836e7615b5f23fd8d20012ee5337";

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    let bytes = BYTES.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {path:?}: {e}"))
    });
    ROM.get_or_init(|| Rom::open(bytes).expect("TMDS_ROM is the supported ROM"))
}

fn vfs() -> &'static Vfs<'static> {
    static VFS: OnceLock<Vfs<'static>> = OnceLock::new();
    VFS.get_or_init(|| Vfs::from_rom(rom()).expect("VFS"))
}

struct Loaded {
    entry: ImageEntry,
    art: Artwork,
    /// In the colours shown first.
    palette: Palette,
}

/// Every picture of the catalogue, loaded.
fn loaded() -> &'static [Loaded] {
    static L: OnceLock<Vec<Loaded>> = OnceLock::new();
    L.get_or_init(|| {
        images()
            .into_iter()
            .map(|entry| {
                let art = entry
                    .load(rom(), vfs())
                    .unwrap_or_else(|e| panic!("{}: {e}", entry.name));
                let palette =
                    load_palette(rom(), vfs(), &entry.palettes[0].source, art.depth()).unwrap();
                Loaded {
                    entry,
                    art,
                    palette,
                }
            })
            .collect()
    })
}

fn find(name: &str) -> &'static Loaded {
    let found = loaded().iter().find(|l| l.entry.name == name);
    found.unwrap_or_else(|| panic!("no image {name}"))
}

/// Fails with the generated text when its SHA-1 is not the pinned one.
fn assert_pinned(what: &str, text: &str, want: &str) {
    if let Some(dir) = std::env::var_os("TMDS_DUMP_DIR") {
        std::fs::write(std::path::Path::new(&dir).join(format!("{what}.txt")), text).unwrap();
    }
    let got = sha1_hex(text.as_bytes());
    let head: String = text.lines().take(20).collect::<Vec<_>>().join("\n");
    assert!(
        got == want,
        "{what}: SHA-1 {got}, pinned {want}. To find the changed line, set TMDS_DUMP_DIR to a folder outside the \
         repository, run this commit and the last passing one, and diff the {what}.txt they write. It starts:\n{head}"
    );
}

/// The files of the two trees, as the index names them.
fn tree_files() -> BTreeSet<String> {
    vfs()
        .files()
        .map(|n| vfs().index().path(n))
        .filter(|p| p.starts_with("graphics/2d"))
        .collect()
}

/// A line per screen and icon (size, SHA-1 of the RGBA pixels) and per cell (place, size, SHA-1).
fn pixel_text() -> String {
    let mut o = String::new();
    for l in loaded() {
        let name = l.entry.name;
        if l.entry.kind == ImageKind::Sprites {
            for i in 0..l.art.cell_count() {
                let c = l.art.cell(i, &l.palette, 0).unwrap();
                let (w, h) = (c.image.width(), c.image.height());
                let sha1 = sha1_hex(c.image.rgba());
                writeln!(o, "{name} {i} {} {} {w} {h} {sha1}", c.left, c.top).unwrap();
            }
        } else {
            let i = l.art.compose(&l.palette).unwrap();
            let (w, h) = (i.width(), i.height());
            writeln!(o, "{name} {w} {h} {}", sha1_hex(i.rgba())).unwrap();
        }
    }
    o
}

fn catalogue_text() -> String {
    let mut o = String::new();
    let file = |f: &FileRef| format!("{:?}:{}", f.store, f.path);
    for e in images() {
        writeln!(
            o,
            "{} | {} | {} | {} | {} | {}",
            e.name,
            e.title,
            e.group.label(),
            e.kind.label(),
            e.usage.label(),
            e.certainty().label()
        )
        .unwrap();
        for m in [Some(&e.tiles), e.arrangement.as_ref()]
            .into_iter()
            .flatten()
        {
            let c = m.certainty.label();
            writeln!(o, "  {} | {c} | {}", file(&m.file), m.reason).unwrap();
        }
        for p in &e.palettes {
            let source = match &p.source {
                PaletteSource::File(f) => file(f),
                PaletteSource::Grey => "grey".to_owned(),
            };
            let c = p.certainty.label();
            writeln!(o, "  {source} | {} | {c} | {}", p.title, p.reason).unwrap();
        }
    }
    for p in palettes() {
        writeln!(
            o,
            "{} | {} | {} {} | {}",
            file(&p.file),
            p.title,
            if p.for_sprites { "sprites" } else { "screens" },
            if p.shared { "shared" } else { "own" },
            p.usage.label()
        )
        .unwrap();
    }
    for m in menus() {
        writeln!(o, "{} | {} | {:?}", m.title, m.top, m.bottom).unwrap();
    }
    o
}

/// Every text of the game, by language and number.
fn texts() -> Vec<Vec<u8>> {
    let read = |p: &str| vfs().read_path(p).unwrap();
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
}

/// Per font, alignment and width: the SHA-1 over the sizes and glyph positions of every text.
fn layout_text() -> String {
    let fonts = FontSet::from_vfs(vfs()).unwrap();
    let texts = texts();
    let mut o = String::new();
    for font in fonts.fonts() {
        for (h, h_align) in [HAlign::Left, HAlign::Centre, HAlign::Right]
            .into_iter()
            .enumerate()
        {
            for (v, v_align) in [VAlign::FirstLine, VAlign::Centre, VAlign::LastLine]
                .into_iter()
                .enumerate()
            {
                for width in [60, 121, 252, 4000] {
                    let at = TextBox {
                        x_raw: 7 << 12,
                        y_raw: 30 << 12,
                        width_raw: width << 12,
                        h_align,
                        v_align,
                    };
                    let mut bytes = Vec::new();
                    for t in &texts {
                        let l = font.layout(t, &at).unwrap();
                        bytes.extend((l.glyphs.len() as i32).to_le_bytes());
                        bytes.extend(l.width_raw.to_le_bytes());
                        bytes.extend(l.height_raw.to_le_bytes());
                        for g in &l.glyphs {
                            bytes.extend(i32::from(g.cell).to_le_bytes());
                            bytes.extend(g.x_raw.to_le_bytes());
                            bytes.extend(g.y_raw.to_le_bytes());
                        }
                    }
                    let sha1 = sha1_hex(&bytes);
                    writeln!(o, "{} {h} {v} {width} {sha1}", font.name()).unwrap();
                }
            }
        }
    }
    o
}

/// 2: every file decodes, and encoding the decoded values gives back every byte.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_byte_is_accounted_for() {
    let mut count = BTreeMap::new();
    let mut bytes = BTreeMap::new();
    let mut depths = BTreeMap::new();
    let mut grids = BTreeSet::new();
    let (mut flips, mut cells, mut objs, mut most, mut empty) = (0, 0, 0, 0, 0);
    let mut animated_cells = Vec::new();
    for path in tree_files() {
        let file = vfs().read_path(&path).unwrap();
        let ext = path.rsplit('.').next().unwrap().to_owned();
        let maps = path.contains("/2dmaps/");
        let fail = |e| panic!("{path}: {e}");
        let again = match ext.as_str() {
            "ncgr" => {
                let c = Characters::parse(&file).unwrap_or_else(fail);
                *depths.entry((maps, c.depth().bits())).or_insert(0) += 1;
                assert_eq!(c.size_tiles().is_some(), maps, "{path}");
                g2d::encode_chars(&c)
            }
            "nclr" => {
                let p = Palette::parse(&file).unwrap_or_else(|e| panic!("{path}: {e}"));
                assert!(p.colours().iter().all(|c| c & 0x8000 == 0), "{path}");
                g2d::encode_palette(&p)
            }
            "nsc" => {
                let s = Screen::parse(&file).unwrap_or_else(|e| panic!("{path}: {e}"));
                assert_eq!((s.width(), s.height()), (32, 24), "{path}");
                flips += usize::from(s.entries().iter().any(|e| e.flip_x() || e.flip_y()));
                if s.depth() == Depth::Eight {
                    assert!(s.entries().iter().all(|e| e.row() == 0), "{path}");
                }
                grids.insert(*s.grid());
                g2d::encode_screen(&s)
            }
            "ncer" => {
                let b = CellBank::parse(&file).unwrap_or_else(|e| panic!("{path}: {e}"));
                cells += b.cells().len();
                for c in b.cells() {
                    objs += c.objs().len();
                    most = most.max(c.objs().len());
                    empty += usize::from(c.objs().is_empty());
                    assert!(c.objs().iter().all(|o| !o.flip_x() && !o.flip_y()));
                    assert!(c.objs().iter().all(|o| o.priority() == 0));
                }
                g2d::encode_cells(&b)
            }
            "nanr" => {
                let a = Animations::parse(&file).unwrap_or_else(|e| panic!("{path}: {e}"));
                assert!(!a.moves(), "{path}");
                let [s] = a.sequences() else {
                    panic!("{path}: not one sequence")
                };
                assert_eq!((s.mode, s.loop_start), (PlayMode::ForwardLoop, 0));
                assert_eq!(s.frames.len(), 1);
                assert_eq!(s.frames[0].duration_ticks, 4);
                if s.frames[0].cell != 0 {
                    assert_eq!(s.frames[0].cell, 1);
                    animated_cells.push(path.clone());
                }
                g2d::encode_animations(&a)
            }
            other => panic!("{path}: unknown type {other}"),
        };
        assert!(again == *file, "{path}: encoding it again differs");
        *count.entry(ext.clone()).or_insert(0) += 1;
        *bytes.entry(ext).or_insert(0) += file.len();
    }
    let of = |m: &BTreeMap<String, usize>| ["ncgr", "nclr", "nsc", "ncer", "nanr"].map(|e| m[e]);
    assert_eq!(of(&count), [158, 105, 115, 45, 45]);
    assert_eq!(of(&bytes), [5_307_776, 57_960, 560_680, 73_335, 4_995]);
    assert_eq!(
        depths,
        BTreeMap::from([
            ((true, 4), 34),
            ((true, 8), 80),
            ((false, 4), 17),
            ((false, 8), 27)
        ])
    );
    assert_eq!((flips, grids.len()), (34, 1));
    assert_eq!((cells, objs, most, empty), (2245, 2556, 16, 156));
    assert_eq!(animated_cells.len(), 2);
}

/// 3, 7: the catalogue has every file of the two trees, and nothing that does not exist.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_catalogue_is_complete() {
    assert_eq!(missing_files(rom(), vfs()), []);
    let files: BTreeSet<String> = image_files()
        .into_iter()
        .filter(|f| f.store == Store::Vfs)
        .map(|f| f.path)
        .collect();
    assert_eq!(files, tree_files());
    assert_eq!(files.len(), 468);
    // The two loose files of the Download Play icon.
    assert_eq!(image_files().len(), 470);
    assert_pinned("catalogue", &catalogue_text(), CATALOGUE_SHA1);

    let by = |c: Certainty| images().iter().filter(|e| e.certainty() == c).count();
    // Certain: 90 screens with a palette of their own and the loading ring. A guess: 10 screens and 5 files
    // of sprites. Unknown: 5 screens.
    assert_eq!(Certainty::ALL.map(by), [91, 31, 19, 15, 5]);
}

/// 3.2, 3.3: the screen files name their own tiles, but for the one without any.
#[test]
#[ignore = "needs TMDS_ROM"]
fn screens_name_their_tiles() {
    let mut other = Vec::new();
    let mut checked = 0;
    for l in loaded() {
        let Artwork::Screen { screen, .. } = &l.art else {
            continue;
        };
        checked += 1;
        let own = l.entry.name.rsplit('/').next().unwrap();
        let link = screen.link_name();
        if !link.eq_ignore_ascii_case(own) {
            other.push((l.entry.name, link));
        }
        // What the catalogue takes is what the file names.
        let tiles = l.entry.tiles.file.path.rsplit('/').next().unwrap();
        assert_eq!(
            tiles,
            format!("{}.ncgr", screen.link_name().to_ascii_lowercase())
        );
    }
    assert_eq!(checked, 115);
    assert_eq!(
        other,
        [("Editor/Screen/SaveDataTop", "SaveDataTopBG".to_owned())]
    );
}

/// Every image composes, in every palette offered, and shows what it should.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_image_composes() {
    assert_pinned("pixels", &pixel_text(), PIXELS_SHA1);
    let (mut screens, mut sheets, mut with_cells) = (0, 0, 0);
    let (mut boxes, mut blank) = (0, 0);
    for l in loaded() {
        assert!(!l.entry.palettes.is_empty(), "{}", l.entry.name);
        for p in &l.entry.palettes {
            let palette = load_palette(rom(), vfs(), &p.source, l.art.depth()).unwrap();
            let image = l.art.compose(&palette).unwrap();
            assert!(image.rgba().iter().any(|b| *b != 0), "{}", l.entry.name);
            assert!(
                image
                    .rgba()
                    .iter()
                    .skip(3)
                    .step_by(4)
                    .all(|a| *a == 0 || *a == 255)
            );
        }
        let image = l.art.compose(&l.palette).unwrap();
        match l.entry.kind {
            ImageKind::Screen => {
                assert_eq!((image.width(), image.height()), (256, 192));
                screens += 1;
            }
            ImageKind::Icon => assert_eq!((image.width(), image.height()), (32, 32)),
            ImageKind::Sprites => {
                let sheet = l.art.sheet(&l.palette, 0, 512).unwrap();
                assert_eq!(sheet.image, image);
                assert_eq!(sheet.cells.len(), l.art.cell_count());
                let (bank, chars) = l.art.sprites().unwrap();
                let mut next = 0;
                for (i, at) in sheet.cells.iter().enumerate() {
                    let cell = &bank.cells()[i];
                    // 7: the cells cover the tiles exactly, one after the other.
                    assert_eq!(cell.tile_range().0, next);
                    next += cell.tile_range().1;

                    // The field of the sheet is the cell alone.
                    let one = l.art.cell(i, &l.palette, 0).unwrap();
                    let mut ink: Option<[i32; 4]> = None;
                    for y in 0..at.height {
                        for x in 0..at.width {
                            let there = image.pixel(at.x + x, at.y + y).unwrap();
                            let (px, py) = (
                                (at.x + x) as i32 - at.origin_x,
                                (at.y + y) as i32 - at.origin_y,
                            );
                            let own = u32::try_from(px - one.left)
                                .ok()
                                .zip(u32::try_from(py - one.top).ok())
                                .and_then(|(x, y)| one.image.pixel(x, y));
                            assert_eq!(there, own.unwrap_or([0; 4]), "{} {i}", l.entry.name);
                            if there[3] != 0 {
                                let b = ink.unwrap_or([px, py, px, py]);
                                ink =
                                    Some([b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)]);
                            }
                        }
                    }
                    // 2.5: the box is the extent of the visible pixels.
                    let b = cell.bounds();
                    match ink {
                        Some(ink) => {
                            let b = [b.min_x, b.min_y, b.max_x, b.max_y].map(i32::from);
                            assert_eq!(b, ink, "{} {i}", l.entry.name);
                            boxes += 1;
                        }
                        None => blank += usize::from(!cell.objs().is_empty()),
                    }
                }
                // Also TimeIcon's, with the tiles of TimerIcon.
                assert_eq!(next as usize, chars.data().len(), "{}", l.entry.name);
                with_cells += sheet.cells.len();
                sheets += 1;
            }
        }
    }
    assert_eq!((screens, sheets, with_cells), (115, 45, 2245));
    // 1903 and 185 in the 44 files with tiles of their own; TimeIcon's cells are counted here with TimerIcon's tiles.
    let time_icon = find("HUD/Cell/TimeIcon").art.cell_count();
    assert_eq!((boxes - time_icon, blank), (1903, 185));
}

/// 3.3, 3.4: colours that several palettes share, on which the catalogue's reasons rest.
#[test]
#[ignore = "needs TMDS_ROM"]
fn palettes_agree_where_the_catalogue_says_so() {
    let read = |name: &str| {
        let tree = if name.contains("/Screen/") {
            "2dmaps"
        } else {
            "2dsprites"
        };
        let path = format!("graphics/{tree}/common/{name}.nclr");
        Palette::parse(&vfs().read_path(&path).unwrap()).unwrap()
    };
    assert_eq!(
        read("hud/Screen/HUD_palette").colours(),
        read("hud/Screen/HUD_palette8bit").colours()
    );
    assert_eq!(
        read("Editor/Cell/FrontEnd").colours(),
        read("FE/Cell/FrontEnd").colours()
    );
    // Colour row 0, the text's.
    let row = |name: &str| read(name).colours()[..16].to_vec();
    let text = row("Fonts/Cell/Font");
    let mut same = 0;
    for p in palettes()
        .iter()
        .filter(|p| p.for_sprites && p.shared && p.usage.is_shown())
    {
        let bytes = p.file.read(rom(), vfs()).unwrap();
        let p = Palette::parse(&bytes).unwrap();
        assert_eq!(p.colours()[..16], text);
        same += 1;
    }
    assert_eq!(same, 7);
    assert_ne!(row("Frontend/Cell/Loading"), text);
}

/// 6: the icon is the one in the ROM's banner.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_download_icon_is_the_banner_icon() {
    let icon = find("download");
    let banner = &rom().data()[rom().header().banner_offset as usize..];
    let chars = Characters::from_raw(Depth::Four, &banner[0x20..0x220], 4).unwrap();
    let palette = Palette::from_raw(Depth::Four, &banner[0x220..0x240]).unwrap();
    assert_eq!(&chars, icon.art.chars());
    assert_eq!(palette, icon.palette);
    let image = compose_tiles(&chars, &palette, 4, 0).unwrap();
    assert_eq!(image, icon.art.compose(&icon.palette).unwrap());
}

/// 3.5: a piece's icon is the cell of its id. 314 of the 402 pieces have one: all but Rally's pillar parts.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_placeable_piece_has_an_icon() {
    let catalog = Catalog::from_rom(rom(), vfs()).unwrap();
    let (mut with, mut blank) = ([0; 3], [0; 3]);
    let mut distinct = BTreeSet::new();
    for env in Environment::ALL {
        let icons = BlockIcons::load(rom(), vfs(), env).unwrap();
        let sheet = find(block_icon_image(env));
        for p in catalog.env(env).pieces_in_walk_order() {
            let icon = icons.icon(p.id).unwrap();
            assert_eq!(icons.has_icon(p.id), icon.is_some());
            let Some(icon) = icon else {
                blank[env.index()] += 1;
                continue;
            };
            with[env.index()] += 1;
            let size = (icon.width(), icon.height());
            assert_eq!(size, (32, 32), "{} {}", env.name(), p.id);
            let cell = block_icon_cell(p.id).unwrap();
            assert_eq!(icon, sheet.art.cell(cell, &sheet.palette, 0).unwrap().image);
            distinct.insert(sha1_hex(icon.rgba()));
        }
        // The number of a folder, not of a piece.
        assert_eq!(icons.icon(255), Ok(None));
    }
    assert_eq!(with.iter().sum::<usize>(), 314);
    assert_eq!(with.iter().chain(&blank).sum::<usize>(), 402);
    // Most pieces have a picture of their own.
    assert!(distinct.len() > 250, "{}", distinct.len());
    assert_eq!(blank, [0, 0, 88]);
}

/// 7: "used" means that the program or a script contains the name; checked by looking for each one.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn used_images_are_named_by_the_program() {
    let dir = std::env::var_os("TMDS_DECOMP_DIR")
        .filter(|v| !v.is_empty())
        .expect("TMDS_DECOMP_DIR is not set: this test needs the extracted program; see docs/development.md");
    let mut program: Vec<Vec<u8>> = [
        "arm9/arm9.bin",
        "arm9/itcm.bin",
        "arm9_overlays/ov002.bin",
        "arm9_overlays/ov003.bin",
    ]
    .iter()
    .map(|f| {
        let path = std::path::Path::new(&dir).join("extract").join(f);
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    })
    .collect();
    let mut scripts = 0;
    for n in vfs().files() {
        if vfs().index().path(n).ends_with(".luac") {
            program.push(vfs().read(n).unwrap().into_owned());
            scripts += 1;
        }
    }
    assert!(scripts > 10, "{scripts}");
    for p in &mut program {
        p.make_ascii_lowercase();
    }
    // The whole name as a C string: nothing of a name before it, a NUL after it.
    let named = |name: &str| {
        let mut want = name.to_ascii_lowercase().into_bytes();
        want.push(0);
        program.iter().any(|p| {
            p.windows(want.len()).enumerate().any(|(i, w)| {
                w == want
                    && !i
                        .checked_sub(1)
                        .is_some_and(|b| p[b].is_ascii_alphanumeric() || b"_/".contains(&p[b]))
            })
        })
    };
    let mut unused = 0;
    for e in images().iter().filter(|e| e.kind != ImageKind::Icon) {
        assert_eq!(named(e.name), e.usage.is_named(), "{}", e.name);
        unused += usize::from(!e.usage.is_named());
    }
    let mut unused_palettes = 0;
    for p in palettes().iter().filter(|p| p.shared) {
        let name = p.file.path.split_once("/common/").unwrap().1;
        let name = name.strip_suffix(".nclr").unwrap();
        assert_eq!(named(name), p.usage.is_named(), "{name}");
        unused_palettes += usize::from(!p.usage.is_named());
    }
    // 50 names in all.
    assert_eq!((unused, unused_palettes), (46, 4));
    let count = |u: Usage| images().iter().filter(|e| e.usage == u).count();
    let all = [
        Usage::Shown,
        Usage::EuropeOnly,
        Usage::NeverSwitched,
        Usage::NeverDrawn,
        Usage::Unused,
    ];
    assert_eq!(all.map(count), [104, 4, 4, 3, 46]);
    // The European pictures: `raw:sku.bin` would choose them.
    assert_eq!(rom().file("sku.bin"), None);
}

/// 3.4: a name in the table of interface sprites says nothing yet: the code must ask for one of its entries. Finds the
/// entry numbers in the calls that make a sprite from the table, and in the variables handed to them.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn used_sprites_are_drawn() {
    /// The parts of `text` after each `start`, up to `end`.
    fn between<'t>(text: &'t str, start: &str, end: char) -> Vec<&'t str> {
        let parts = text.split(start).skip(1);
        parts.map(|p| p.split(end).next().unwrap()).collect()
    }
    /// The number a text begins with, decimal or hexadecimal.
    fn number(s: &str) -> Option<usize> {
        let s = s.trim_start();
        let word = s.split(|c: char| !c.is_ascii_alphanumeric()).next()?;
        match word.strip_prefix("0x") {
            Some(hex) => usize::from_str_radix(hex, 16).ok(),
            None => word.parse().ok(),
        }
    }
    let sources = sources::program_sources();
    // Entry number to sprite file, from the table's own code.
    let table = &sources["ui_sprite_table.cpp"];
    let first_text = |s: &str| s.split('"').nth(1).unwrap().to_owned();
    let mut names = BTreeMap::new();
    for part in between(table, "SpriteNameId ", ';') {
        if let Some((variable, _)) = part.split_once("(\"") {
            names.insert(variable, first_text(part));
        }
    }
    let mut entries = BTreeMap::new();
    for part in between(table, "set(entries[", ';') {
        let name = part.split(',').nth(1).unwrap().trim();
        let name = match name.contains('"') {
            true => first_text(name),
            false => names[name].clone(),
        };
        entries.insert(number(part).unwrap(), name);
    }
    assert_eq!(entries.len(), 162);

    let mut asked = BTreeSet::new();
    for code in sources.values() {
        for call in [
            "makeEntryNode(",
            "makeButton(",
            "makeSilentButton(",
            "getSpriteEntry(",
            "makeAButton(",
            "makeBButton(",
            "makeLButton(",
            "makeRButton(",
            "makeUpButton(",
            "makeDownButton(",
            // The items of the ghost list.
            "addGhostItem(",
        ] {
            let calls = between(code, call, ';').into_iter();
            asked.extend(calls.filter_map(|c| number(c.split(',').nth(1)?)));
        }
        let mut variables = vec![".sprite = "];
        if code.contains("makeEntryNode(") || code.contains("makeButton(") {
            variables.extend([" kind = ", "leftKind = ", "rightKind = "]);
        }
        for v in variables {
            // Also both sides of a choice.
            let values = between(code, v, ';').into_iter();
            asked.extend(values.flat_map(|v| v.split(['?', ':'])).filter_map(number));
        }
    }
    // 0 is the empty entry. The signal icons count up from 3, 7, 11 and 15. (The scan also takes a race mode called
    // `kind`, 8, for an entry, which changes nothing: that file is drawn anyway.)
    let unasked: Vec<usize> = (1..162).filter(|n| !asked.contains(n)).collect();
    let mut want: Vec<usize> = vec![2, 4, 5, 6, 9, 10, 12, 13, 14, 16, 17, 18];
    // ShopButtons, the absent MenuIcons and ShopSprites; a divider; three filters.
    want.extend((30..34).chain(42..100).chain([147, 153, 154, 155]));
    assert_eq!(unasked, want);

    // A file is drawn when an entry of it is. These are drawn by name instead.
    let by_name = [
        "Frontend/Cell/Loading",
        "HUD/Cell/HUD_Small",
        "HUD/Cell/SplitTimeSprites",
        "HUD/Cell/UpDownSprites",
    ];
    let mut from_table = 0;
    for e in images().iter().filter(|e| e.kind == ImageKind::Sprites) {
        let own: Vec<usize> = entries
            .iter()
            .filter(|(_, n)| n.eq_ignore_ascii_case(e.name))
            .map(|(i, _)| *i)
            .collect();
        let shown = if own.is_empty() {
            by_name.contains(&e.name)
                || e.group == Group::BlockIcons
                || e.group == Group::Fonts && e.name != "Fonts/Cell/Font24"
        } else {
            from_table += 1;
            own.iter().any(|n| asked.contains(n))
        };
        assert_eq!(shown, e.usage.is_shown(), "{}", e.name);
    }
    assert_eq!(from_table, 24);
}

/// 5: the fonts and their files.
#[test]
#[ignore = "needs TMDS_ROM"]
fn fonts() {
    let fonts = FontSet::from_vfs(vfs()).unwrap();
    assert_eq!(fonts.fonts().len(), 5);
    let first = fonts.fonts()[0].glyphs().to_vec();
    assert_eq!(first.len(), 148);
    let mut odd = Vec::new();
    for f in fonts.fonts() {
        assert_eq!(f.glyphs(), first);
        assert!(!f.is_upper_case_only());
        let distinct: BTreeSet<u8> = first.iter().copied().collect();
        assert_eq!(distinct.len(), 148);
        let l = loaded()
            .iter()
            .find(|l| l.entry.name.eq_ignore_ascii_case(f.resource()))
            .unwrap();
        assert_eq!((l.entry.group, l.art.cell_count()), (Group::Fonts, 148));
        // The advance is the right edge of the ink, with these exceptions.
        for (cell, &ch) in first.iter().enumerate() {
            assert_eq!(f.cell(ch), Some(cell as u8));
            let (bank, _) = l.art.sprites().unwrap();
            let right = i32::from(bank.cells()[cell].bounds().max_x) + 1;
            if i32::from(f.advance(ch)) != right {
                odd.push((f.name(), char::from(ch)));
            }
        }
        assert_eq!(f.cell(b' '), None);
        // What stands for a character outside Latin-1.
        assert_eq!(f.cell(0x7F), None);
        let euro = f.encode("€5");
        assert_eq!(
            (euro.bytes, euro.unsupported),
            (vec![0x7F, b'5'], vec!['€'])
        );
    }
    odd.sort_unstable();
    assert_eq!(
        odd,
        [
            ("font32", '-'),
            ("font40", '-'),
            ("font40", '/'),
            ("font48", '&'),
            ("font48", '-'),
            ("font48", '2'),
        ]
    );
}

/// 5.2: every text of the game in every font lays out, and draws within its lines.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_text_lays_out() {
    assert_pinned("layouts", &layout_text(), LAYOUTS_SHA1);
    let fonts = FontSet::from_vfs(vfs()).unwrap();
    let texts = texts();
    assert_eq!(texts.len(), 6 * 753);
    let (mut drawn, mut missing) = (0, 0);
    for f in fonts.fonts() {
        let l = loaded()
            .iter()
            .find(|l| l.entry.name.eq_ignore_ascii_case(f.resource()))
            .unwrap();
        let (bank, chars) = l.art.sprites().unwrap();
        for t in &texts {
            let known = |c: &u8| b" \n".contains(c) || f.cell(*c).is_some();
            missing += usize::from(!t.iter().all(known));
            let one_line = f.layout(t, &TextBox::default()).unwrap();
            if !t.contains(&b'\n') {
                assert_eq!(one_line.width_raw, f.text_width_raw(t));
                assert_eq!(one_line.height_raw, f.line_height_raw());
            }
            let wrapped = f
                .layout(
                    t,
                    &TextBox {
                        width_raw: 252 << 12,
                        ..TextBox::default()
                    },
                )
                .unwrap();
            assert_eq!(wrapped.glyphs.len(), one_line.glyphs.len());
            let image = compose_text(&wrapped, bank, chars, &l.palette, 0).unwrap();
            assert_eq!(image.image.width() == 0, wrapped.glyphs.is_empty());
            // 64 pixels: the widest object may reach over the edge, but no glyph starts there.
            assert!(image.left + image.image.width() as i32 <= 252 + 64);
            drawn += 1;
        }
    }
    assert_eq!(drawn, 5 * 6 * 753);
    // 5.2: no text has a character without a glyph.
    assert_eq!(missing, 0);
}
