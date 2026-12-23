//! Sounds view test against the user's own ROM (ignored by default; it fails, never passes, without `TMDS_ROM`): the real
//! UI over all 47 effects, each chosen, played on a player that only takes notes, and saved. Nobody hears anything.
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app sounds::rom_tests -- --include-ignored --nocapture`

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use tmds_core::sound::Playback;

use super::player::tests::{Fake, Heard};
use super::{SoundsView, loops, used_for};
use crate::data_source::{DataSource, LoadedFile};
use crate::rom_source::RomSource;
use crate::test_ui::Window;
use crate::viewers::SourceView;

fn view(heard: &Rc<RefCell<Heard>>) -> SoundsView {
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
    SoundsView::new(source, Box::new(Fake(Rc::clone(heard))))
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_ui_over_every_sound() {
    let heard = Rc::new(RefCell::new(Heard::default()));
    let mut w = Window::new(None, [1280, 1800]);
    let mut v = view(&heard);
    let mut frame = |v: &mut SoundsView| {
        w.frame(Vec::new(), |ui| v.ui(ui));
        // Nothing meant for people who know the files is in front.
        for word in ["SEQARC", "ADPCM", "_1", "sdat", "/"] {
            assert!(!w.text.contains(word), "{word} in:\n{}", w.text);
        }
        w.text.clone()
    };
    let list = frame(&mut v);
    assert_eq!(list.matches("never played").count(), 4);
    let (mut looping, mut changed, mut never, mut samples) = (0, 0, 0, 0);
    let mut uses = HashSet::new();
    let ids: Vec<String> = v.effects().iter().map(|e| e.id.clone()).collect();
    for id in &ids {
        v.select(id).unwrap_or_else(|e| panic!("{id}: {e}"));
        let text = frame(&mut v);
        let e = v.effect().expect("chosen").clone();
        assert_eq!(&e.id, id);
        assert!(text.contains(&used_for(&e)), "{id}: {text}");
        assert!(!text.contains("It is not known"), "{id}");
        let label = "This is the recording, not as heard in a race";
        assert_eq!(text.contains(label), e.playback.changes_while_driving());
        changed += usize::from(text.contains(label));
        never += usize::from(e.playback == Playback::Never);
        uses.insert(used_for(&e));

        v.play();
        {
            let h = heard.borrow();
            let (clip, repeat) = h
                .playing
                .as_ref()
                .unwrap_or_else(|| panic!("{id} is silent"));
            assert_eq!(clip.samples.len(), e.wave.sample_count(), "{id}");
            assert!(
                clip.samples.iter().any(|s| s.abs() > 0.01),
                "{id} is silence"
            );
            // What a browser takes.
            assert!((8_000.0..=96_000.0).contains(&clip.rate_hz), "{id}");
            assert_eq!(*repeat, loops(&e), "{id}");
            looping += usize::from(*repeat);
            samples += clip.samples.len();
        }
        let d = v.decoded.as_ref().expect("decoded");
        assert!(d.peaks.iter().any(|(lo, hi)| lo < hi), "{id}: a flat line");
        v.save(&eframe::egui::Context::default());
    }
    assert_eq!(v.saver.saved.len(), 47);
    let names: HashSet<&str> = v.saver.saved.iter().map(|s| s.0.as_str()).collect();
    println!(
        "{} sounds, {looping} repeat, {changed} changed in a race, {never} never played, {samples} samples, {} uses",
        ids.len(),
        uses.len()
    );
    assert_eq!((ids.len(), names.len(), heard.borrow().plays), (47, 47, 47));
    // 14 loop; 9 engines, 2 skids, 4 crashes and 8 horns are changed.
    assert_eq!((looping, changed, never), (14, 23, 4));
}
