//! Sounds view test against the user's own ROM (ignored by default; it fails, never passes, without `TMDS_ROM`): the real
//! UI over all 47 effects, each chosen, played on a player that only takes notes, and saved. Nobody hears anything.
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app sounds::rom_tests -- --include-ignored --nocapture`

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use tmds_core::sound::Playback;

use super::player::tests::{Fake, Heard};
use super::{SoundsView, loops, played_when, used_for};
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

/// The page with a piece that plays, on a desktop and on a phone, for looking at: into `TMDS_RENDER_DIR`, outside the repository. Nobody hears it.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_music_review_renders() {
    use crate::tracks::ghost_lines::renders::{folder, shoot};
    let dir = folder();
    let Some(shared) = crate::test_gpu::gpu("write_music_review_renders") else {
        return;
    };
    for size in [[1280, 800], [390, 844]] {
        for (piece, name) in [("stadiummusic", "stadium"), ("frontendmusic", "menu")] {
            let heard = Rc::new(RefCell::new(Heard::default()));
            let mut w = Window::new(Some(&shared), size);
            let mut v = view(&heard);
            v.select(piece).expect("a piece");
            v.play();
            heard.borrow_mut().at = 42.0;
            for _ in 0..20 {
                w.frame(Vec::new(), |ui| v.ui(ui));
            }
            let file = dir.join(format!("music_{name}_{}.png", size[0]));
            shoot(&w, &shared, &file, |ui| v.ui(ui));
            println!("{}", file.display());
        }
    }
}

/// The four pieces: chosen, played, followed to where they go back, and saved.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_ui_over_the_music() {
    let heard = Rc::new(RefCell::new(Heard::default()));
    let mut w = Window::new(None, [1280, 1800]);
    let mut v = view(&heard);
    w.frame(Vec::new(), |ui| v.ui(ui));
    let all: Vec<_> = v.music().to_vec();
    assert_eq!(all.len(), 4);
    for m in &all {
        let start = std::time::Instant::now();
        v.select(&m.title).unwrap_or_else(|e| panic!("{e}"));
        println!("{}: read in {:?}", m.title, start.elapsed());
        v.play();
        let song = heard.borrow().music.clone().expect("it plays");
        heard.borrow_mut().at = song.duration_s() + 3.0;
        w.frame(Vec::new(), |ui| v.ui(ui));
        assert!(w.text.contains(&played_when(m)), "{}", w.text);
        assert!(!w.text.contains("It is not known"));
        for word in ["SEQARC", "SSEQ", "sdat", "/"] {
            assert!(!w.text.contains(word), "{word} in:\n{}", w.text);
        }
        let back = super::minutes(song.loop_start_s() + 3.0);
        assert!(w.text.contains(&format!("{back} of ")), "{}", w.text);
        let start = std::time::Instant::now();
        v.save(&eframe::egui::Context::default());
        println!("saved in {:?}", start.elapsed());
    }
    let names: Vec<&str> = v.saver.saved.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names.len(), 4);
    assert!(names.iter().all(|n| n.ends_with("music.wav")), "{names:?}");
    // The same file as the one of `tmds sounds export`: as long as the piece and its fade.
    assert!(v.saver.saved.iter().all(|s| s.1.len() > 15_000_000));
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
