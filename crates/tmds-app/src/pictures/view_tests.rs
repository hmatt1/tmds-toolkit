//! The Pictures view without a ROM: its real UI on the real catalogue with made-up files, painted through egui.
//! `rom_tests` runs it over the real pictures.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use eframe::egui;
use tmds_core::graphics2d::{
    Artwork, CellBank, Characters, Depth, Font, HAlign, ImageEntry, ImageKind, Palette,
    PaletteSource, Screen,
};

use super::items::{Item, Part, Section};
use super::{Key, PicturesView, Shelf, TextColour};
use crate::test_gpu::gpu;
use crate::test_ui::Window;
use crate::viewers::SourceView;

#[path = "../../../tmds-core/tests/common/g2d.rs"]
mod g2d;
use g2d::{CellSpec, ScreenFile};

/// Made-up files for every name of the catalogue.
#[derive(Default)]
pub struct Made {
    /// Names whose files are broken; `*` for all.
    broken: RefCell<HashSet<&'static str>>,
    no_fonts: Cell<bool>,
    reads: Cell<usize>,
}

/// A colour of its own for each name, never the transparent one.
fn index_of(name: &str) -> u8 {
    let sum = name
        .bytes()
        .fold(7u32, |h, b| h * 31 % 65_521 + u32::from(b));
    (sum % 15) as u8 + 1
}

/// 4-bit tiles: an empty one, then full ones of the index.
fn tiles(count: usize, index: u8) -> Vec<u8> {
    let mut data = vec![0; 32];
    data.resize(32 * count, index << 4 | index);
    data
}

impl Shelf for Made {
    fn art(&self, e: &ImageEntry) -> Result<Artwork, String> {
        self.reads.set(self.reads.get() + 1);
        let broken = self.broken.borrow();
        if broken.contains(e.name) || broken.contains("*") {
            return Err(format!("{}: made-up fault", e.name));
        }
        let index = index_of(e.name);
        let text = |e: tmds_core::graphics2d::Graphics2dError| e.to_string();
        Ok(match e.kind {
            ImageKind::Icon => Artwork::Tiles {
                chars: Characters::from_raw(Depth::Four, &tiles(16, index), 4).map_err(text)?,
            },
            ImageKind::Screen => {
                // The first tile is transparent.
                let mut entries = vec![1u16; 32 * 24];
                entries[0] = 0;
                let screen = ScreenFile {
                    width: 32,
                    height: 24,
                    depth: Depth::Four,
                    entries,
                    marks: vec![0; 32 * 24 / 8],
                    grid: [0; 16],
                    link: "x\\made.ncg",
                };
                let data = tiles(2, index);
                let chars = g2d::ncgr(Depth::Four, Some((2, 1)), 0, &data);
                Artwork::Screen {
                    screen: Screen::parse(&screen.encode()).map_err(text)?,
                    chars: Characters::parse(&chars).map_err(text)?,
                }
            }
            ImageKind::Sprites => {
                // Two full 8 x 8 pictures and an empty one.
                let cell = CellSpec {
                    bounds: [7, 7, 0, 0],
                    objs: vec![[0, 0, 0]],
                    tiles: (32, 32),
                    ..CellSpec::default()
                };
                let bank = g2d::ncer(&[cell.clone(), cell, CellSpec::default()], 0, b"");
                let chars = g2d::ncgr(Depth::Four, None, 0, &tiles(2, index));
                Artwork::Sprites {
                    bank: CellBank::parse(&bank).map_err(text)?,
                    chars: Characters::parse(&chars).map_err(text)?,
                    animations: None,
                }
            }
        })
    }

    fn palette(&self, source: &PaletteSource, depth: Depth) -> Result<Palette, String> {
        let PaletteSource::File(f) = source else {
            return Ok(Palette::grey(depth));
        };
        // Colours that differ from palette to palette.
        let shade = f
            .path
            .bytes()
            .fold(0u16, |h, b| (h * 7 + u16::from(b)) % 1000);
        let colours: Vec<u8> = (0..256u16)
            .flat_map(|i| ((i * 97 + shade * 31 + 1) & 0x7FFF).to_le_bytes())
            .collect();
        Palette::from_raw(depth, &colours).map_err(|e| e.to_string())
    }

    fn fonts(&self) -> Result<Vec<Font>, String> {
        if self.no_fonts.get() {
            return Err("made-up fault".into());
        }
        let glyphs = [(b'1', 8), (b'A', 8)];
        tmds_core::graphics2d::FONT_NAMES
            .into_iter()
            .map(|name| {
                let resource = name.replace("font", "Fonts/Cell/Font");
                Font::new(name, &resource, 12 << 12, 4 << 12, false, &glyphs)
                    .map_err(|e| e.to_string())
            })
            .collect()
    }
}

fn view() -> (Rc<Made>, PicturesView) {
    let made = Rc::new(Made::default());
    let v = PicturesView::new(Rc::clone(&made) as Rc<dyn Shelf>);
    (made, v)
}

pub fn frame(w: &mut Window, v: &mut PicturesView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| v.ui(ui))
}

/// Runs the UI until nothing is loading any more.
pub fn settle(w: &mut Window, v: &mut PicturesView) {
    for i in 0.. {
        if frame(w, v, Vec::new()) == Duration::MAX && i > 1 {
            break;
        }
        assert!(i < 400, "never calm");
    }
}

fn shown(v: &PicturesView) -> &super::Picture {
    match &v.picture {
        Some((_, Ok(p))) => p,
        Some((k, Err(e))) => panic!("{k:?}: {e:?}"),
        None => panic!("nothing shown"),
    }
}

/// Every item of every section through the whole UI, also what is collapsed.
#[test]
fn every_item_is_shown() {
    let Some(shared) = gpu("pictures: every_item_is_shown") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let (_, mut v) = view();
    settle(&mut w, &mut v);
    assert!(w.text.contains("Main menu"), "{}", w.text);
    assert_eq!((shown(&v).image.width, shown(&v).image.height), (256, 384));
    let mut count = 0;
    for s in Section::ALL {
        v.section = s;
        for item in v.catalogue.items(s).to_vec() {
            v.choose(item);
            frame(&mut w, &mut v, Vec::new());
            assert!(shown(&v).texture.is_some(), "{item:?}");
            let title = v.catalogue.title(item);
            assert!(w.text.contains(title), "{title}: {}", w.text);
            if item != Item::Text {
                let sure = w.text.contains("How sure: ") || w.text.contains("tints the ring");
                assert!(sure, "{}", w.text);
            }
            count += 1;
        }
        settle(&mut w, &mut v);
        assert_eq!(v.thumbs.count().1, 0, "small pictures missing in {s:?}");
    }
    assert_eq!(count, 47 + 161 + 1 - pictures_of_menus(&v));
    w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
    for item in [v.catalogue.items(Section::Menus)[0], v.item, Item::Text] {
        v.choose(item);
        frame(&mut w, &mut v, Vec::new());
        assert!(w.text.contains("Name in the files"));
    }
}

/// How many pictures are listed as a menu's only.
fn pictures_of_menus(v: &PicturesView) -> usize {
    let menus = v.catalogue.menus.iter();
    let names = menus.flat_map(|m| [Some(m.top), m.bottom]).flatten();
    names.collect::<HashSet<_>>().len()
}

/// Nothing is read, made or asked for while nothing changes, and another view leaves nothing behind.
#[test]
fn an_idle_view_does_nothing_and_a_hidden_one_keeps_nothing() {
    let mut w = Window::new(None, [1280, 800]);
    let (made, mut v) = view();
    settle(&mut w, &mut v);
    let reads = made.reads.get();
    let texture = shown(&v).texture.as_ref().expect("a texture").id();
    for _ in 0..5 {
        assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX);
    }
    assert_eq!(made.reads.get(), reads);
    assert_eq!(shown(&v).texture.as_ref().map(|t| t.id()), Some(texture));
    // One whose decoded files are kept while it is shown.
    v.select("HUD/Cell/HUD_Small").expect("selects");
    settle(&mut w, &mut v);
    assert!(v.art.is_some());
    let textures = w.ctx.tex_manager().read().num_allocated();
    v.hide();
    assert!(v.picture.is_none() && v.art.is_none());
    assert_eq!(v.thumbs.count().0, 0);
    let left = w.ctx.tex_manager().read().num_allocated();
    assert!(left < textures && left <= 1, "only egui's own: {left}");
    settle(&mut w, &mut v);
    assert!(shown(&v).texture.is_some(), "and it comes back");
}

/// The parts of a menu and the pictures of a sprite file; each other choice makes another picture.
#[test]
fn parts_sprites_and_colours() {
    let mut w = Window::new(None, [1280, 800]);
    let (made, mut v) = view();
    settle(&mut w, &mut v);
    let both = shown(&v).image.clone();
    v.choose_part(Part::Bottom);
    frame(&mut w, &mut v, Vec::new());
    let bottom = shown(&v).image.clone();
    assert_eq!((bottom.width, bottom.height), (256, 192));
    assert_eq!(both.rgba[both.rgba.len() / 2..], bottom.rgba);
    assert!(w.text.contains("The background of: "), "{}", w.text);

    // A sheet, one of its pictures, and one with nothing in it.
    v.select("HUD/Cell/HUD_Small").expect("selects");
    settle(&mut w, &mut v);
    assert!(
        w.text.contains("3 pictures in one file, 1 of them empty."),
        "{}",
        w.text
    );
    assert_eq!((v.section, shown(&v).cells.len()), (Section::Race, 3));
    let reads = made.reads.get();
    v.changed_cell(Some(1));
    frame(&mut w, &mut v, Vec::new());
    assert_eq!((shown(&v).image.width, shown(&v).image.height), (8, 8));
    assert!(w.text.contains("Picture 1 of 0 to 2"), "{}", w.text);
    v.changed_cell(Some(2));
    frame(&mut w, &mut v, Vec::new());
    frame(&mut w, &mut v, Vec::new());
    assert!(
        w.text.contains("There is nothing in this one."),
        "{}",
        w.text
    );
    assert_eq!(made.reads.get(), reads, "the files are read once");

    // Other colours, and back.
    v.changed_cell(None);
    frame(&mut w, &mut v, Vec::new());
    let own = shown(&v).image.clone();
    v.palette = Some(PaletteSource::Grey);
    settle(&mut w, &mut v);
    assert_ne!(shown(&v).image.rgba, own.rgba);
    assert!(w.text.contains("You chose these colours."), "{}", w.text);
    assert!(w.text.contains("Only grey"), "{}", w.text);
    // They are forgotten with the next picture.
    v.choose(Item::Text);
    v.select("HUD/Cell/HUD_Small").expect("selects");
    settle(&mut w, &mut v);
    assert_eq!(shown(&v).image, own);

    // What is not known is not called certain.
    for (name, said) in [
        ("Editor/Screen/HelpTopMockUp", "How sure: certain."),
        ("Editor/Screen/SaveTopBG", "How sure: a guess."),
        ("Editor/Screen/BlankTopBG", "How sure: not known."),
        ("HUD/Cell/AB", "How sure: almost certain."),
        ("HUD/Cell/TimeIcon", "The picture itself is a guess"),
    ] {
        v.select(name).expect("selects");
        frame(&mut w, &mut v, Vec::new());
        assert!(w.text.contains(said), "{name}: {}", w.text);
    }
}

/// A click on a sheet shows the picture under the pointer alone.
#[test]
fn a_click_on_a_sheet_picks_one() {
    let mut w = Window::new(None, [1280, 800]);
    let (_, mut v) = view();
    v.select("HUD/Cell/HUD_Small").expect("selects");
    settle(&mut w, &mut v);
    // 28 x 8 pixels, as large as goes: its middle is in the second field.
    let mut hit = None;
    for x in (320..960).step_by(8) {
        let at = egui::pos2(x as f32, 450.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut w, &mut v, vec![egui::Event::PointerMoved(at)]);
        frame(&mut w, &mut v, vec![button(true)]);
        frame(&mut w, &mut v, vec![button(false)]);
        if v.cell.is_some() {
            hit = v.cell;
            break;
        }
    }
    assert_eq!(hit, Some(0), "the first field from the left");
}

#[test]
fn saving() {
    let mut w = Window::new(None, [1280, 800]);
    let (_, mut v) = view();
    settle(&mut w, &mut v);
    let mut names = Vec::new();
    for (select, name) in [
        ("Shop: confirm a track", "shop-confirm-a-track.png"),
        ("Main menu", "main-menu.png"),
        ("HUD/Cell/HUD_Small#1", "HUD_Cell_HUD_Small_001.png"),
        ("download", "download.png"),
        ("text#A", "write-a-text.png"),
    ] {
        v.select(select).expect(select);
        settle(&mut w, &mut v);
        let at = position_of(&mut w, &mut v, "Save as PNG…");
        click(&mut w, &mut v, at);
        frame(&mut w, &mut v, Vec::new());
        names.push(name);
        let saved: Vec<&str> = v.saver.saved.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(saved, names);
        let png = &v.saver.saved.last().expect("a file").1;
        assert_eq!(png[..8], *b"\x89PNG\r\n\x1a\n");
        // The size in the file is the picture's own, not the screen's.
        let size: Vec<u32> = png[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_be_bytes(*b))
            .collect();
        assert_eq!(size, [shown(&v).image.width, shown(&v).image.height]);
        // The app says it, once, and nothing in the view moves for it.
        frame(&mut w, &mut v, Vec::new());
        let told = crate::save::take_told(&w.ctx);
        assert_eq!(told, [Ok(format!("Saved as {name}."))]);
        assert!(!w.text.contains("Saved as"), "{}", w.text);
    }
}

/// Where a text is painted.
fn position_of(w: &mut Window, v: &mut PicturesView, text: &str) -> egui::Pos2 {
    frame(w, v, Vec::new());
    w.middle_of(text)
        .unwrap_or_else(|| panic!("no {text}: {}", w.text))
}

fn click(w: &mut Window, v: &mut PicturesView, pos: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(w, v, vec![egui::Event::PointerMoved(pos)]);
    frame(w, v, vec![button(true)]);
    frame(w, v, vec![button(false)]);
}

#[test]
fn a_text_in_the_games_font() {
    let mut w = Window::new(None, [1280, 800]);
    let (_, mut v) = view();
    v.select("text#A1").expect("selects");
    settle(&mut w, &mut v);
    assert_eq!(v.section, Section::Fonts);
    let two = shown(&v).image.clone();
    // Two letters of 8 pixels with one between.
    assert_eq!((two.width, two.height), (17, 8));
    assert!(!w.text.contains("does not have"), "{}", w.text);

    // What the font does not have is drawn as 1, and said.
    v.writing.text = "A€".into();
    settle(&mut w, &mut v);
    assert_eq!(shown(&v).image, two);
    let said = "The game's font does not have: €  The game draws a 1 instead of it";
    assert!(w.text.contains(said), "{}", w.text);
    v.writing.text = "€Aü".into();
    settle(&mut w, &mut v);
    assert!(
        w.text
            .contains("have: €  ü  The game draws a 1 instead of them")
    );

    // Each colour comes from its own row, those of a race from the race's palette.
    let pixel = |v: &PicturesView| shown(v).image.pixel(16, 0).expect("inside the last letter");
    let font = v
        .catalogue
        .image_named("Fonts/Cell/Font28")
        .expect("listed");
    let palettes = v.catalogue.images[font].palettes.clone();
    for (colour, palette, row) in [
        (TextColour::Normal, 0, 0),
        (TextColour::Disabled, 0, 1),
        (TextColour::OwnName, 1, 4),
        (TextColour::Message, 1, 7),
    ] {
        v.writing.colour = colour;
        settle(&mut w, &mut v);
        let p = v.shelf.palette(&palettes[palette].source, Depth::Four);
        let [r, g, b] = p
            .expect("a palette")
            .rgb(row << 4 | index_of("Fonts/Cell/Font28"));
        assert_eq!(pixel(&v), [r, g, b, 255], "{colour:?}");
    }
    v.writing.colour = TextColour::Normal;
    settle(&mut w, &mut v);

    // Another colour, alignment and font each make another picture.
    let before = shown(&v).image.clone();
    v.writing.colour = TextColour::Disabled;
    settle(&mut w, &mut v);
    assert_ne!(shown(&v).image.rgba, before.rgba);
    v.writing.text = "A A A\nA".into();
    settle(&mut w, &mut v);
    let left = shown(&v).image.clone();
    v.writing.align = HAlign::Right;
    settle(&mut w, &mut v);
    assert_ne!(shown(&v).image.rgba, left.rgba);
    v.writing.font = 4;
    settle(&mut w, &mut v);
    assert!(matches!(&v.picture, Some((Key::Text(t), _)) if t.font == 4));

    // Lines break at the screen's edge, unless switched off; then a long text may be too wide.
    v.writing.text = "A".repeat(100);
    settle(&mut w, &mut v);
    assert!(shown(&v).image.width <= 256);
    v.writing.wrap = false;
    settle(&mut w, &mut v);
    assert_eq!(shown(&v).image.width, 100 * 9 - 1);
    v.writing.text = "A".repeat(500);
    settle(&mut w, &mut v);
    assert!(
        w.text.contains("This is too large for one picture."),
        "{}",
        w.text
    );
    v.writing.text = String::new();
    settle(&mut w, &mut v);
    assert!(w.text.contains("Type a text above."), "{}", w.text);
    v.writing.text = "Q & A".into();
    settle(&mut w, &mut v);
    assert!(w.text.contains("The & is only a thin line"));
    // The ~ is wrong in the largest font only.
    v.writing.text = "~".into();
    for font in 0..5 {
        v.writing.font = font;
        settle(&mut w, &mut v);
        let said = w.text.contains("the right end of the ~");
        assert_eq!(said, font == 4, "{font}: {}", w.text);
    }
}

/// The logos at the start have no texts and buttons on them; menus do.
#[test]
fn start_up_pages_are_no_menus() {
    let mut w = Window::new(None, [1280, 800]);
    let (_, mut v) = view();
    for title in [
        "Start-up: Nintendo",
        "Start-up: Focus and Nadeo",
        "Start-up: Atlus",
        "Start-up: Firebrand Games",
        "Main menu",
    ] {
        v.select(title).expect(title);
        settle(&mut w, &mut v);
        let menu = title == "Main menu";
        assert_eq!(w.text.contains("about two seconds"), !menu, "{title}");
        assert_eq!(w.text.contains("puts its buttons on top."), menu, "{title}");
    }
}

/// Broken files: said in plain words, the reason in the details, and everything else goes on.
#[test]
fn broken_files_are_said() {
    let mut w = Window::new(None, [1280, 800]);
    let (made, mut v) = view();
    made.broken
        .borrow_mut()
        .insert("FrontEnd/Screen/ConceptTopBG");
    settle(&mut w, &mut v);
    let said = "This picture could not be shown.";
    assert!(w.text.contains(said), "{}", w.text);
    assert!(!w.text.contains("made-up fault"), "{}", w.text);
    assert_eq!(v.thumbs.count().1, 1);
    assert!(w.text.contains("not readable"), "in the list, too");
    w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
    frame(&mut w, &mut v, Vec::new());
    assert!(
        w.text
            .contains("FrontEnd/Screen/ConceptTopBG: made-up fault")
    );
    w.ctx.memory_mut(|m| m.set_everything_is_visible(false));
    let e = v.select("Main menu").expect_err("cannot be shown");
    assert!(e.contains("made-up fault"), "{e}");
    v.choose_part(Part::Bottom);
    settle(&mut w, &mut v);
    assert!(!w.text.contains(said), "the other screen is fine");

    made.no_fonts.set(true);
    v.hide();
    v.fonts = None;
    v.choose(Item::Text);
    v.section = Section::Fonts;
    settle(&mut w, &mut v);
    assert!(w.text.contains(said), "{}", w.text);

    // Nothing at all can be read.
    made.broken.borrow_mut().insert("*");
    for s in Section::ALL {
        v.section = s;
        v.choose(v.catalogue.items(s)[0]);
        settle(&mut w, &mut v);
        assert!(w.text.contains(said), "{s:?}: {}", w.text);
    }
}

/// A picture larger than the graphics device takes is an error, not a crash.
#[test]
fn a_picture_too_large_for_the_device_is_said() {
    let mut w = Window::new(None, [1280, 800]);
    let (_, mut v) = view();
    w.max_texture_side = Some(1024);
    v.select("text#A").expect("selects");
    v.writing.wrap = false;
    for (letters, fits) in [(100, true), (200, false)] {
        v.writing.text = "A".repeat(letters);
        settle(&mut w, &mut v);
        let said = w.text.contains("This is too large for one picture.");
        assert_eq!(said, !fits, "{letters}: {}", w.text);
    }
}
/// On a phone every button stays within reach, and a picture chosen in the list is shown at once.
#[test]
fn side_panels_in_a_small_window() {
    let mut w = Window::new(None, [390, 700]);
    let (_, mut v) = view();
    let texts = ["Buttons and icons", "How sure: ", "Zoom"];
    w.check_side_panels(&mut v, |v, p| v.panels = Some(p), texts);
    w.size = [390, 700];
    v.panels = None;
    settle(&mut w, &mut v);
    w.click("List", |ui| v.ui(ui));
    // Another group is only looked at.
    w.click("Buttons and icons", |ui| v.ui(ui));
    settle(&mut w, &mut v);
    assert!(
        w.find("Medals").is_some() && w.find("Zoom").is_none(),
        "{}",
        w.text
    );
    // Left like this, the list's small pictures are freed, too.
    v.hide();
    settle(&mut w, &mut v);
    assert!(v.picture.is_none() && v.thumbs.count().0 > 0);
    v.hide();
    assert_eq!(v.thumbs.count().0, 0);
    // The one that is chosen already counts as well.
    for title in ["Medals", "Medals"] {
        settle(&mut w, &mut v);
        w.click(title, |ui| v.ui(ui));
        settle(&mut w, &mut v);
        assert_eq!(v.catalogue.title(v.item), title);
        assert!(w.find("Zoom").is_some() && shown(&v).texture.is_some());
        assert!(w.find(title).is_some(), "says what it is: {}", w.text);
        w.click("List", |ui| v.ui(ui));
    }
}

#[test]
fn small_windows_keep_the_picture() {
    let mut w = Window::new(None, [400, 700]);
    let (_, mut v) = view();
    settle(&mut w, &mut v);
    assert!(!w.text.contains("Never seen in the game"), "no list");
    assert!(shown(&v).texture.is_some());
    assert!(w.text.contains("Both screens"));
}
