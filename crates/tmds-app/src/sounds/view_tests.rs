//! The Sounds view without a ROM and without a sound: its real UI on made-up recordings, with a player that only takes
//! notes. `rom_tests` runs it over the real ones.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use tmds_core::sound::{Music, Playback, Song, SoundEffect, SoundGroup, SoundLibrary, Wave};

use super::player::tests::{Fake, Heard};
use super::{Piece, SoundsView, State, archive_path, not_as_heard, used_for};
use crate::data_source::DataSource;
use crate::test_ui::{Files, Window};
use crate::viewers::SourceView;

/// A 16-bit recording of `samples` at about 10 kHz.
fn wave(samples: &[i16], looped: bool) -> Vec<u8> {
    let mut w = vec![1, u8::from(looped), 0, 0];
    w.extend(1676u16.to_le_bytes());
    w.extend(0u16.to_le_bytes());
    w.extend((samples.len() as u32 / 2).to_le_bytes());
    w.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    w
}

/// The view on three effects: one that plays once, one that repeats, and one the game never plays.
fn view(broken: bool) -> (Rc<RefCell<Heard>>, SoundsView) {
    let made = [
        (
            "menu_basic/menu_move",
            "Move",
            SoundGroup::Menus,
            Playback::AsRecorded,
        ),
        (
            "car_rally/car_low",
            "Rally car: low revs",
            SoundGroup::Engines,
            Playback::Engine,
        ),
        ("horn_02/horn", "Horn 3", SoundGroup::Horns, Playback::Never),
    ];
    let mut archive = Vec::new();
    let mut effects = Vec::new();
    for (i, (id, title, group, playback)) in made.into_iter().enumerate() {
        let at = archive.len();
        let samples: Vec<i16> = (0..5000).map(|s| (s * (i as i16 + 3)) % 9000).collect();
        archive.extend(wave(&samples, playback == Playback::Engine));
        effects.push(SoundEffect {
            id: id.to_owned(),
            archive: "SEQARC_X".to_owned(),
            name: "Y".to_owned(),
            title: title.to_owned(),
            group,
            playback,
            wave: Wave::parse(&archive, at).expect("a wave"),
        });
    }
    if broken {
        // The names are there, the recordings are not.
        archive.truncate(100);
    }
    let path = archive_path();
    let files: Rc<dyn DataSource> = Rc::new(Files::new(vec![(path.as_str(), archive)]));
    let heard = Rc::new(RefCell::new(Heard::default()));
    let mut v = SoundsView::new(files, Box::new(Fake(Rc::clone(&heard))));
    v.state = State::Ready(SoundLibrary {
        effects,
        music: Vec::new(),
    });
    (heard, v)
}

fn frame(w: &mut Window, v: &mut SoundsView, events: Vec<egui::Event>) -> Duration {
    w.frame(events, |ui| v.ui(ui))
}

/// Runs the UI until it asks for no more frames at once.
fn settle(w: &mut Window, v: &mut SoundsView) {
    for i in 0.. {
        if frame(w, v, Vec::new()) > Duration::from_millis(20) && i > 1 {
            break;
        }
        assert!(i < 100, "never calm");
    }
}

fn click(w: &mut Window, v: &mut SoundsView, text: &str) {
    let pos = w.middle_of(text);
    let pos = pos.unwrap_or_else(|| panic!("no {text}: {}", w.text));
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(w, v, vec![egui::Event::PointerMoved(pos)]);
    frame(w, v, vec![button(true)]);
    frame(w, v, vec![button(false)]);
    frame(w, v, Vec::new());
}

/// Nothing plays before a click; then the chosen recording does, to its end.
#[test]
fn a_sound_plays_after_a_click_only() {
    let mut w = Window::new(None, [1280, 800]);
    let (heard, mut v) = view(false);
    settle(&mut w, &mut v);
    assert_eq!(heard.borrow().plays, 0, "nothing by itself");
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX, "idle");
    assert!(w.text.contains("When you go to another item of a menu."));

    click(&mut w, &mut v, "Play");
    assert_eq!(heard.borrow().plays, 1);
    {
        let h = heard.borrow();
        let (clip, repeat) = h.playing.as_ref().expect("plays");
        assert_eq!((clip.samples.len(), *repeat), (5000, false));
        assert!((clip.rate_hz - 9998.2).abs() < 0.1);
        assert!((clip.samples[10] - 30.0 / 32768.0).abs() < 1e-7);
    }
    let triangles = w.polygons;
    // The line moves, without a frame more than needed.
    heard.borrow_mut().at = 2500.0;
    let delay = frame(&mut w, &mut v, Vec::new());
    assert!(delay > Duration::from_millis(20) && delay < Duration::from_millis(50));
    assert!(w.text.contains("0.25 s of 0.50 s"), "{}", w.text);
    // It ends by itself.
    heard.borrow_mut().at = 5000.0;
    // The frame that notices it may be the last one: the list's button must know, too.
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(v.playing, None);
    assert_eq!(w.polygons, triangles + 1, "a triangle again in the list");
    assert!(w.middle_of("Play").is_some() && !w.text.contains(" of 0.50 s"));
    assert_eq!(
        frame(&mut w, &mut v, Vec::new()),
        Duration::MAX,
        "idle again"
    );

    // Stopped by the button, by choosing another, and by leaving the view.
    click(&mut w, &mut v, "Play");
    click(&mut w, &mut v, "Stop");
    assert!(heard.borrow().playing.is_none() && v.playing.is_none());
    click(&mut w, &mut v, "Play");
    click(&mut w, &mut v, "Horn 3");
    assert!(heard.borrow().playing.is_none(), "another one is chosen");
    assert_eq!(heard.borrow().plays, 3, "which does not play by itself");
    click(&mut w, &mut v, "Play");
    v.hide();
    v.hide();
    assert!(heard.borrow().playing.is_none() && v.decoded.is_none());
    assert_eq!(heard.borrow().released, 1, "the device is let go of, once");
    settle(&mut w, &mut v);
    assert_eq!(heard.borrow().plays, 4);
}

/// What the game repeats is repeated, unless switched off, also while it plays.
#[test]
fn repeating() {
    let mut w = Window::new(None, [1280, 800]);
    let (heard, mut v) = view(false);
    settle(&mut w, &mut v);
    click(&mut w, &mut v, "Rally car: low revs");
    assert!(v.repeat);
    assert!(w.text.contains("goes on and on until it is stopped"));
    click(&mut w, &mut v, "Play");
    let repeats = || heard.borrow().playing.as_ref().map(|p| p.1);
    assert_eq!(repeats(), Some(true));
    click(&mut w, &mut v, "Repeat");
    assert_eq!(repeats(), Some(false));
    assert_eq!(heard.borrow().plays, 1, "it goes on");
    // The next one has its own setting.
    click(&mut w, &mut v, "Move");
    assert!(!v.repeat);
    click(&mut w, &mut v, "Repeat");
    click(&mut w, &mut v, "Play");
    assert_eq!(repeats(), Some(true));
}

/// The same with a made-up piece of music, which has been read already.
fn view_with_music() -> (Rc<RefCell<Heard>>, SoundsView) {
    let (heard, mut v) = view(false);
    if let State::Ready(l) = &mut v.state {
        l.music = vec![Music {
            id: "stadiummusic".to_owned(),
            name: "SEQARC_StadiumMusic".to_owned(),
            title: "Stadium race music".to_owned(),
        }];
    }
    let song = Song::made_up();
    let notes = song.notes();
    assert_eq!((notes.len(), notes[0].start_s, notes[0].key), (1, 0.0, 60));
    assert!((notes[0].length_s - song.duration_s()).abs() < 0.01);
    let song = Arc::new(song);
    v.opened = Some((3, Ok(Piece { song, notes })));
    (heard, v)
}

/// A piece plays, is held where it is, goes on, goes back at its end, and is stopped.
#[test]
fn music_plays_and_pauses() {
    let mut w = Window::new(None, [1280, 800]);
    let (heard, mut v) = view_with_music();
    settle(&mut w, &mut v);
    let list = [w.find("Music"), w.find("Menus")].map(|r| r.expect("a group").top());
    assert!(list[0] < list[1], "nobody has to look for it");
    click(&mut w, &mut v, "Stadium race music");
    assert_eq!((heard.borrow().plays, v.selected), (0, 3));
    assert!(w.text.contains("On every Stadium track that you drive"));
    assert!(w.text.contains("Played from the game's notes"));
    assert!(
        w.text
            .contains("goes back to the beginning, as in the game")
    );
    assert!(w.middle_of("Repeat").is_none(), "it always does");
    let whole = v.song().expect("a piece").duration_s();
    assert_eq!(whole.round(), 21.0);

    click(&mut w, &mut v, "Play");
    assert!(heard.borrow().music.is_some() && heard.borrow().plays == 1);
    heard.borrow_mut().at = 12.4;
    let delay = frame(&mut w, &mut v, Vec::new());
    assert!(delay < Duration::from_millis(50));
    assert!(w.text.contains("0:12 of 0:20"), "{}", w.text);
    click(&mut w, &mut v, "Pause");
    assert!(heard.borrow().paused && v.playing == Some(3));
    settle(&mut w, &mut v);
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::MAX, "idle");
    assert!(w.text.contains("0:12 of 0:20"), "it stands there");
    // A real one lets go of the device after a while. For that it has to be asked, though nothing moves.
    heard.borrow_mut().lets_go = Some(Duration::from_secs(9));
    assert_eq!(frame(&mut w, &mut v, Vec::new()), Duration::from_secs(9));
    click(&mut w, &mut v, "Play");
    assert!(!heard.borrow().paused);
    assert_eq!(
        heard.borrow().plays,
        1,
        "it goes on, and does not begin anew"
    );
    heard.borrow_mut().at = whole * 3.0 + 5.1;
    frame(&mut w, &mut v, Vec::new());
    assert!(w.text.contains("0:05 of 0:20"), "{}", w.text);

    // The list's button holds it, too.
    let name = w.find("Stadium race music").expect("in the list");
    let button = egui::pos2(name.left() - 26.0, name.center().y);
    w.click_at(button, |ui| v.ui(ui));
    assert!(heard.borrow().paused);
    w.click_at(button, |ui| v.ui(ui));
    assert!(!heard.borrow().paused && heard.borrow().plays == 1);

    click(&mut w, &mut v, "Stop");
    assert!(heard.borrow().music.is_none() && v.playing.is_none());
    click(&mut w, &mut v, "Play");
    assert_eq!(heard.borrow().plays, 2);
    // Another sound, and another view.
    click(&mut w, &mut v, "Horn 3");
    assert!(heard.borrow().music.is_none());
    v.select("stadiummusic").expect("by its name in the files");
    assert_eq!(v.selected, 3);
    v.hide();
    assert!(v.opened.is_none());
    assert_eq!(heard.borrow().released, 1);
}

#[test]
fn music_is_saved_and_faults_are_said() {
    let mut w = Window::new(None, [1280, 800]);
    let (heard, mut v) = view_with_music();
    settle(&mut w, &mut v);
    click(&mut w, &mut v, "Stadium race music");
    assert!(
        w.text
            .contains("plays once, goes back as in the game, and fades out over 10 seconds")
    );
    click(&mut w, &mut v, "Save as WAV…");
    assert_eq!(heard.borrow().busy, 1, "what plays gets no gap");
    let (name, bytes) = v.saver.saved.last().expect("a file");
    assert_eq!(
        (name.as_str(), &bytes[..4]),
        ("stadiummusic.wav", &b"RIFF"[..])
    );
    heard.borrow_mut().fault = Some("No sound device was found.".into());
    click(&mut w, &mut v, "Play");
    assert!(w.text.contains("No sound device was found."));
    heard.borrow_mut().fault = None;
    click(&mut w, &mut v, "Play");
    heard.borrow_mut().error = Some("The sound stopped: unplugged".into());
    settle(&mut w, &mut v);
    assert!(w.text.contains("unplugged") && v.playing.is_none());

    // The file under it is no archive, so the piece cannot be read.
    v.opened = None;
    settle(&mut w, &mut v);
    assert!(
        w.text.contains("This piece could not be read."),
        "{}",
        w.text
    );
    let plays = heard.borrow().plays;
    click(&mut w, &mut v, "Play");
    assert_eq!(heard.borrow().plays, plays);
    assert!(v.select("Stadium race music").is_err());
}

/// Without a sound device everything but the sound works.
#[test]
fn no_sound_device() {
    let mut w = Window::new(None, [1280, 800]);
    let (heard, mut v) = view(false);
    heard.borrow_mut().fault = Some("No sound device was found.".into());
    settle(&mut w, &mut v);
    click(&mut w, &mut v, "Play");
    assert!(w.text.contains("No sound device was found."), "{}", w.text);
    assert!(v.playing.is_none() && w.middle_of("Play").is_some());
    click(&mut w, &mut v, "Save as WAV…");
    assert_eq!(v.saver.saved.len(), 1);
    click(&mut w, &mut v, "Horn 3");
    assert!(!w.text.contains("No sound device"), "a new choice");

    // One that is unplugged while a sound plays.
    heard.borrow_mut().fault = None;
    click(&mut w, &mut v, "Play");
    heard.borrow_mut().error = Some("The sound stopped: unplugged".into());
    settle(&mut w, &mut v);
    assert!(
        w.text.contains("The sound stopped: unplugged"),
        "{}",
        w.text
    );
    assert_eq!(v.playing, None);
    click(&mut w, &mut v, "Play");
    assert!(!w.text.contains("unplugged"));
}

#[test]
fn saving() {
    let mut w = Window::new(None, [1280, 800]);
    let (_, mut v) = view(false);
    v.select("horn 3").expect("by its title");
    settle(&mut w, &mut v);
    click(&mut w, &mut v, "Save as WAV…");
    let (name, bytes) = v.saver.saved.last().expect("a file");
    assert_eq!(name, "horn_02_horn.wav");
    assert_eq!((&bytes[..4], bytes.len()), (&b"RIFF"[..], 44 + 2 * 5000));
    let told = crate::save::take_told(&w.ctx);
    assert_eq!(told, [Ok("Saved as horn_02_horn.wav.".to_owned())]);
}

#[test]
fn broken_files_are_said() {
    // One recording.
    let mut w = Window::new(None, [1280, 800]);
    let (heard, mut v) = view(true);
    settle(&mut w, &mut v);
    assert!(
        w.text.contains("This sound could not be read."),
        "{}",
        w.text
    );
    click(&mut w, &mut v, "Play");
    click(&mut w, &mut v, "Save as WAV…");
    assert_eq!((heard.borrow().plays, v.saver.saved.len()), (0, 0));
    assert!(v.select("Move").is_err());
    w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
    frame(&mut w, &mut v, Vec::new());
    assert!(w.text.contains("past the end"), "{}", w.text);

    // The whole archive, or none.
    let path = archive_path();
    for files in [vec![(path.as_str(), b"SDAT junk".to_vec())], Vec::new()] {
        let mut w = Window::new(None, [1280, 800]);
        let files: Rc<dyn DataSource> = Rc::new(Files::new(files));
        let mut v = SoundsView::new(files, Box::new(Fake(Rc::default())));
        settle(&mut w, &mut v);
        assert!(w.text.contains("The sounds cannot be read: "), "{}", w.text);
        assert!(v.select("Move").is_err());
        v.hide();
    }
}

/// On a phone every button stays within reach. One can listen from the list, and a sound chosen there is shown.
#[test]
fn side_panels_in_a_small_window() {
    let mut w = Window::new(None, [390, 700]);
    let (heard, mut v) = view(false);
    let texts = [
        "Rally car: low revs",
        "When you go to another item",
        "Save as WAV",
    ];
    w.check_side_panels(&mut v, |v, p| v.panels = Some(p), texts);
    w.size = [390, 700];
    v.panels = None;
    settle(&mut w, &mut v);
    w.click("List", |ui| v.ui(ui));
    // The play button is left of the name.
    let name = w.find("Move").expect("in the list");
    let button = egui::pos2(name.left() - 26.0, name.center().y);
    w.click_at(button, |ui| v.ui(ui));
    assert_eq!((heard.borrow().plays, v.playing), (1, Some(0)));
    assert!(w.find("Save as WAV").is_none(), "still the list");
    // It moves on without the waveform, and notices the end.
    let mut delay = Duration::ZERO;
    for _ in 0..40 {
        // Until the button's own animation is over.
        delay = frame(&mut w, &mut v, Vec::new());
    }
    assert!(delay < Duration::from_millis(50), "{delay:?}");
    heard.borrow_mut().at = 5000.0;
    frame(&mut w, &mut v, Vec::new());
    assert_eq!(v.playing, None);
    // Why there is no sound is said here, too.
    heard.borrow_mut().fault = Some("No sound device was found.".into());
    w.click_at(button, |ui| v.ui(ui));
    assert!(w.find("No sound device was found.").is_some(), "{}", w.text);
    w.click("Horn 3", |ui| v.ui(ui));
    assert_eq!(v.selected, 2);
    assert!(w.find("Save as WAV").is_some(), "{}", w.text);
    assert!(w.find("Horn 3").is_some(), "says what it is: {}", w.text);

    let (_, mut v) = view(true);
    settle(&mut w, &mut v);
    w.click("List", |ui| v.ui(ui));
    w.click_at(button, |ui| v.ui(ui));
    assert!(
        w.find("This sound could not be read.").is_some(),
        "{}",
        w.text
    );
}

#[test]
fn small_windows_keep_the_sound() {
    let mut w = Window::new(None, [400, 700]);
    let (_, mut v) = view(false);
    settle(&mut w, &mut v);
    assert!(!w.text.contains("Horn 3"), "no list");
    assert!(w.middle_of("Play").is_some());
}

/// The label goes with what core knows about each way of playing.
#[test]
fn the_honest_label() {
    let (_, v) = view(false);
    let mut e = v.effects()[0].clone();
    let crash = |also_in_editor| Playback::Crash { also_in_editor };
    for p in [
        Playback::AsRecorded,
        Playback::Engine,
        Playback::Skid,
        crash(false),
        crash(true),
        Playback::Horn,
        Playback::Never,
        Playback::Unknown,
    ] {
        e.playback = p;
        assert_eq!(
            not_as_heard(&e).is_some(),
            p.changes_while_driving(),
            "{p:?}"
        );
    }
    e.playback = Playback::Skid;
    assert!(!not_as_heard(&e).expect("a label").contains("quarter"));
    e.name = "SKID_DIRT".into();
    assert!(not_as_heard(&e).expect("a label").contains("quarter"));
    let mut horn = v.effects()[2].clone();
    assert!(used_for(&horn).contains("never plays it"));
    horn.playback = Playback::Horn;
    assert_eq!(
        used_for(&horn),
        "When you press R in a race with skin 3 or 11 of any car."
    );
    assert_eq!(tmds_core::sound::horn_for_skin(2), horn.id);
    assert_eq!(tmds_core::sound::horn_for_skin(10), horn.id);
    // What the game's code says, not the names.
    for (id, said) in [
        ("editor/editor_stamp", "undo and redo"),
        ("editor/editor_delete", "not in puzzles"),
        ("driving/collision_metal_1", "edge of the world"),
        ("driving/collision_metal_2", "one of four sounds at random"),
        ("driving/skid_dirt", "anything but tarmac"),
        ("menu/menu_slide", "secret codes"),
        (
            "amb_rally/ambient",
            "in the track editor and when you try out",
        ),
    ] {
        let mut e = v.effects()[0].clone();
        e.id = id.to_owned();
        if id.starts_with("amb") {
            e.group = SoundGroup::Ambience;
        }
        assert!(used_for(&e).contains(said), "{id}: {}", used_for(&e));
    }
}
