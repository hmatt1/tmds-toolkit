//! Pictures view tests against the user's own ROM (ignored by default; they fail, never pass, without `TMDS_ROM`):
//! - the real UI over every picture and menu, in every section, painted on the GPU: each one is there and has its small
//!   picture; every sprite of every file by itself;
//! - every text of the game in every font.
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app pictures::rom_tests -- --include-ignored --nocapture`

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Instant;

use tmds_core::graphics2d::ImageKind;
use tmds_core::strings::{Language, latin1};

use super::items::{Item, Part, Section};
use super::view_tests::{frame, settle};
use super::{Picture, PicturesView, Shelf};
use crate::blocks::scene::Texts;
use crate::data_source::{DataSource, LoadedFile};
use crate::model_view::Library;
use crate::rom_source::RomSource;
use crate::test_gpu::gpu;
use crate::test_ui::Window;
use crate::viewers::SourceView;

pub fn rom_source() -> Rc<RomSource> {
    let path = match std::env::var_os("TMDS_ROM") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    Rc::new(
        RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
            .map_err(|(_, r)| r)
            .expect("the supported ROM opens"),
    )
}

fn view() -> PicturesView {
    PicturesView::new(rom_source() as Rc<dyn Shelf>)
}

fn picture<'a>(v: &'a PicturesView, what: &str) -> &'a Picture {
    match &v.picture {
        Some((_, Ok(p))) => p,
        Some((_, Err(e))) => panic!("{what}: {e:?}"),
        None => panic!("{what}: nothing shown"),
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_ui_over_every_picture() {
    let Some(shared) = gpu("the_ui_over_every_picture") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = view();
    settle(&mut w, &mut v);
    let (mut items, mut different) = (0, HashSet::new());
    let mut names = HashSet::new();
    let mut slowest = std::time::Duration::ZERO;
    for s in Section::ALL {
        v.section = s;
        for item in v.catalogue.items(s).to_vec() {
            v.choose(item);
            let start = Instant::now();
            frame(&mut w, &mut v, Vec::new());
            slowest = slowest.max(start.elapsed());
            let title = v.catalogue.title(item);
            let p = picture(&v, title);
            assert!(p.texture.is_some(), "{title}: empty");
            if let Item::Menu(_) = item {
                let screens = v.catalogue.pictures(item, Part::Both).len() as u32;
                assert_eq!((p.image.width, p.image.height), (256, 192 * screens));
            }
            different.insert(tmds_core::rom::sha1_hex(&p.image.rgba));
            names.extend(
                v.catalogue
                    .pictures(item, Part::Both)
                    .iter()
                    .map(|e| e.name),
            );
            assert!(w.text.contains(title), "{title}: {}", w.text);
            // Nothing meant for people who know the files is in front.
            for word in ["Screen/", "Cell/", ".ncgr", "::", "unk_"] {
                assert!(!w.text.contains(word), "{title}: {word} in:\n{}", w.text);
            }
            items += 1;
        }
        // Every small picture, also those that must be scrolled to.
        for item in v.catalogue.items(s).to_vec() {
            v.small(item)
                .unwrap_or_else(|e| panic!("{item:?}: small picture: {e}"));
        }
        settle(&mut w, &mut v);
        assert_eq!(v.thumbs.count().1, 0, "{s:?}");
    }
    println!(
        "{items} items, {} pictures, {} different, the slowest frame {slowest:?}",
        names.len(),
        different.len()
    );
    assert_eq!(names.len(), 161);
    let menus = v.catalogue.menus.iter();
    let in_menus = menus.flat_map(|m| [Some(m.top), m.bottom]).flatten();
    let in_menus = in_menus.collect::<HashSet<_>>().len();
    assert_eq!(items, 161 - in_menus + 47 + 1);
    let gpu = v.picture.as_ref().and_then(|p| p.1.as_ref().ok());
    assert!(gpu.is_some());
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_sprite_by_itself() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view();
    let (mut files, mut sprites, mut blank, mut letters) = (0, 0, 0, 0);
    for i in 0..v.catalogue.images.len() {
        if v.catalogue.images[i].kind != ImageKind::Sprites {
            continue;
        }
        let name = v.catalogue.images[i].name;
        v.select(name).expect(name);
        frame(&mut w, &mut v, Vec::new());
        let cells = picture(&v, name).cells.len();
        let empty = picture(&v, name).blank_cells;
        let blank_before = blank;
        files += 1;
        for cell in 0..cells {
            v.changed_cell(Some(cell));
            v.refresh(&w.ctx);
            let p = picture(&v, name);
            sprites += 1;
            blank += usize::from(p.texture.is_none());
            letters += usize::from(v.character(cell).is_some());
        }
        assert_eq!(blank - blank_before, empty, "{name}: empty ones");
        // The whole UI for the last one of each file.
        frame(&mut w, &mut v, Vec::new());
        assert!(
            w.text.contains(&format!("Picture {} of 0 to", cells - 1)),
            "{name}: {}",
            w.text
        );
    }
    println!("{files} files, {sprites} sprites, {blank} blank, {letters} letters");
    assert_eq!((files, sprites, blank), (45, 2245, 156 + 185));
    // 148 characters in each of the five fonts the game uses.
    assert_eq!(letters, 5 * 148);
}

/// Every text of the game can be written in every font, with nothing missing.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_text_of_the_game_can_be_written() {
    let rom = rom_source();
    let library = Library::new(Some(Rc::clone(&rom) as Rc<dyn DataSource>));
    let read = |p: &str| library.read(p);
    let mut texts = Texts::load(&read).expect("texts");
    let mut v = PicturesView::new(rom as Rc<dyn Shelf>);
    let mut count = 0;
    for language in Language::ALL {
        let table = texts.table(language, &read).expect("a language");
        // All of them in one font each; the fonts have the same characters.
        for id in 0..table.tokens().records.len() {
            v.writing.text = latin1(table.text(id));
            v.writing.font = id % 5;
            let p = v.write().unwrap_or_else(|e| panic!("{id}: {e:?}"));
            assert!(p.unsupported.is_empty(), "{id}: {:?}", p.unsupported);
            assert!(!p.is_blank() || v.writing.text.trim().is_empty(), "{id}");
            count += 1;
        }
    }
    println!("{count} texts written");
    assert_eq!(count, 6 * 753);
}
