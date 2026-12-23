//! Texts view test against the user's own ROM (ignored by default; it fails, never passes, without `TMDS_ROM`): the real UI
//! over all 753 texts, each chosen by the search for its own words in every language.
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app texts::rom_tests -- --include-ignored --nocapture`

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use tmds_core::strings::Part;

use super::{State, TextsView};
use crate::data_source::{DataSource, LoadedFile};
use crate::rom_source::RomSource;
use crate::test_ui::Window;
use crate::viewers::SourceView;

fn view() -> TextsView {
    let path = match std::env::var_os("TMDS_ROM") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    let rom = RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1))
        .map_err(|(_, r)| r)
        .expect("the supported ROM opens");
    let source: Rc<dyn DataSource> = Rc::new(rom);
    TextsView::new(source)
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_ui_over_every_text() {
    let mut w = Window::new(None, [1600, 1200]);
    let mut v = view();
    let start = Instant::now();
    v.read();
    let read = start.elapsed();
    // The first frame measures the panels.
    for _ in 0..2 {
        w.frame(Vec::new(), |ui| v.ui(ui));
    }
    let count = w.text.lines().find(|l| l.contains(" texts. "));
    assert!(
        count.is_some_and(|l| l.starts_with("753 of 753 ")),
        "{count:?}"
    );
    let State::Ready(d) = &v.state else {
        panic!("not read")
    };
    assert_eq!(d.errors.len(), 0);
    let mut parts = HashMap::new();
    for r in &d.rows {
        *parts.entry(r.part).or_insert(0) += 1;
        assert!(r.texts.iter().all(|t| !t.is_empty()), "{}", r.name);
    }
    let count = [Part::Common, Part::FrontEnd, Part::BackEnd].map(|p| parts[&p]);
    assert_eq!(count, [16, 557, 180]);
    // The second of each pair of names (strings.md 8).
    let hidden = d.rows.iter().filter(|r| r.hidden);
    let mut hidden: Vec<&str> = hidden.map(|r| r.name.as_str()).collect();
    hidden.sort_unstable();
    assert_eq!(hidden, ["platformmode", "puzzlemode"]);

    let all: Vec<(String, [String; 6])> = d
        .rows
        .iter()
        .map(|r| (r.name.clone(), r.texts.clone()))
        .collect();
    let (mut searches, mut slowest) = (0, Duration::ZERO);
    for (i, (name, texts)) in all.iter().enumerate() {
        for text in texts {
            v.search.clone_from(text);
            let start = Instant::now();
            v.find();
            slowest = slowest.max(start.elapsed());
            assert!(v.found.contains(&i), "{name}: {text:?} is not found");
            searches += 1;
        }
        v.choose(i);
        w.frame(Vec::new(), |ui| v.ui(ui));
        assert!(w.text.contains(name), "{name}");
        // In the details, whole.
        for text in texts {
            assert!(w.text.contains(text), "{name}: {text}");
        }
    }
    println!(
        "{} texts, {searches} searches, the slowest {slowest:?}, read in {read:?}",
        all.len()
    );
    assert_eq!((all.len(), searches), (753, 6 * 753));
}
