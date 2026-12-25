//! "Your tracks" with made-up saves: the list and the words without a ROM; and, against the user's own ROM (ignored by default;
//! those fail, never pass, without `TMDS_ROM`), the ROM's 123 tables saved as custom tracks and shown by the real UI.
//! Names are compared with `assert!`, which does not print them.

use std::rc::Rc;

use tmds_core::custom::NO_RETRIES;
use tmds_core::tracks::TrackKind;
use tmds_render::RgbaImage;

use super::super::camera::Mode;
use super::super::order::NoCull;
use super::super::rom_tests::rom_source;
use super::super::view_tests::{assert_no_gpu_errors, picture};
use super::super::{Data, MARKERS, Stage};
use super::*;
use crate::data_source::DataSource;
use crate::test_gpu::gpu;
use crate::test_saves::{
    CHECKPOINT, FINISH, Image, MULTILAP, Packed, ROAD, START, flip, library, name, slot_at,
};
use crate::test_ui::{Files, Window};
use crate::viewers::{OpenSave, SourceContext, SourceView};

fn save_of(image: &Image) -> Rc<SaveFile> {
    Rc::new(SaveFile::parse(&image.build()).expect("a save"))
}

/// These saves, called `save 1` and so on.
fn open(saves: &[&Rc<SaveFile>]) -> Vec<OpenSave> {
    let numbered = (1..).zip(saves);
    numbered
        .map(|(id, save)| OpenSave {
            id,
            call: format!("s{id}"),
            name: format!("save {id}"),
            save: Rc::clone(save),
            bytes: Rc::default(),
            sha1: format!("{:p}", Rc::as_ptr(save)),
            source: None,
            kept: None,
        })
        .collect()
}

impl TracksView {
    /// One save in place of all others, as if it had just been opened.
    pub(crate) fn set_save(&mut self, save: Option<&Rc<SaveFile>>) -> bool {
        // An id is never used twice.
        self.replace_saves(&[], None);
        let mut saves = open(&save.into_iter().collect::<Vec<_>>());
        for s in &mut saves {
            s.id = self.own.current + 1;
        }
        let id = saves.first().map(|s| s.id);
        self.set_saves(&saves, id)
    }
}

fn named(text: &str) -> Packed {
    Packed {
        track_name: name(text),
        ..Packed::race()
    }
}

/// A save with a slot of every kind.
fn every_kind() -> Image {
    let mut i = Image::default();
    i.save(0, &named("GOOD").pack());
    let unfinished = Packed {
        pieces: vec![[START, 0, 1, 0, 1], [ROAD, 0, 1, 0, 2]],
        times: [0; 4],
        ..named("HALF")
    };
    i.save(2, &unfinished.pack());
    // Another slot with the same name.
    i.save(3, &named("GOOD").pack());
    let mut outside = named("OUTSIDE");
    outside.pieces.push([ROAD, 0, 40, 0, 0]);
    i.save(4, &outside.pack());
    let mut unknown = named("UNKNOWN");
    unknown.pieces.push([200, 0, 1, 0, 0]);
    i.save(5, &unknown.pack());
    let nowhere = Packed {
        environment: 3,
        ..named("NOWHERE")
    };
    i.save(6, &nowhere.pack());
    let timeless = Packed {
        time_of_day: 3,
        ..named("TIMELESS")
    };
    i.save(7, &timeless.pack());
    let mut long = named("LONG").pack();
    long.extend([0; 5]);
    i.save(8, &long);
    i.save(9, &named("BROKEN").pack());
    for copy in [1, 2] {
        flip(&mut i.bytes, slot_at(9, copy) + 60);
    }
    i.save(10, &named("SECOND").pack());
    flip(&mut i.bytes, slot_at(10, 1) + 60);
    i.sizes[11] = 30;
    i.save(12, &Packed::roads(0).pack());
    i
}

/// An open save for tests of other parts.
pub fn made_up_save() -> OpenSave {
    open(&[&save_of(&every_kind())]).remove(0)
}

#[test]
fn the_list_has_every_used_slot_and_says_what_is_wrong() {
    let rows = rows(&save_of(&every_kind()), &library().catalog);
    let got: Vec<(u8, &str, Mark)> = rows
        .iter()
        .map(|r| (r.source.number, r.name.as_str(), r.mark))
        .collect();
    use Mark::{Damaged, Ready, Refused, Unfinished};
    let want = [
        (0, "GOOD (slot 0)", Ready),
        (2, "HALF", Unfinished),
        (3, "GOOD (slot 3)", Ready),
        (4, "OUTSIDE", Refused),
        (5, "UNKNOWN", Refused),
        (6, "NOWHERE", Refused),
        (7, "TIMELESS", Ready),
        (8, "LONG", Refused),
        (9, "Slot 9", Damaged),
        (10, "SECOND", Ready),
        (11, "Slot 11", Damaged),
        (12, "INVENTED 1", Unfinished),
    ];
    assert!(got == want, "another list");
    let reason = |slot: u8| {
        let r = rows.iter().find(|r| r.source.number == slot);
        r.and_then(|r| r.reason.clone()).unwrap_or_default()
    };
    for (slot, said) in [
        (0, ""),
        (4, "(40, 0, 0), outside the 20"),
        (5, "a block that this game doesn't have"),
        (6, "none of Stadium, Desert and Rally"),
        (8, "do not fit its 4 pieces"),
        (9, "damaged. The game would drop it"),
        (11, "says 30 bytes"),
    ] {
        assert!(reason(slot).contains(said), "{slot}: {}", reason(slot));
        assert_eq!(reason(slot).is_empty(), said.is_empty(), "{slot}");
    }
}

#[test]
fn what_is_missing_is_said_in_plain_words() {
    let catalog = library().catalog;
    let said = |pieces: &[u8], laps: u8, driven: bool| {
        let p = Packed {
            pieces: (0..).zip(pieces).map(|(x, id)| [*id, 0, x, 0, 3]).collect(),
            laps,
            times: if driven { [9 << 12; 4] } else { [0; 4] },
            ..Packed::race()
        };
        let t = PackedTrack::decode(&p.pack()).expect("a track");
        let all: Vec<String> = missing(&t, &catalog)
            .into_iter()
            .map(missing_text)
            .collect();
        all.join("|")
    };
    assert_eq!(said(&[START, FINISH], 1, true), "");
    assert_eq!(said(&[START, ROAD], 1, true), "It has no finish yet.");
    assert!(said(&[ROAD, FINISH], 1, true).starts_with("It has no start yet"));
    assert!(said(&[START, START, FINISH], 1, true).starts_with("It has 2 starts"));
    assert!(said(&[], 1, true).starts_with("It has no blocks yet."));
    assert!(
        said(&[START, FINISH], 1, false)
            .starts_with("It hasn't been driven to the finish since it was last changed")
    );
    assert!(said(&[MULTILAP, ROAD], 3, true).contains("at least one checkpoint"));
    assert!(said(&[MULTILAP, CHECKPOINT, FINISH], 3, true).contains("another finish"));
    assert!(said(&[MULTILAP, CHECKPOINT], 0, true).contains("0 laps"));
    // The game does let you start a track without a finish: nothing here says otherwise.
    for pieces in [&[START, ROAD][..], &[ROAD], &[]] {
        let all = said(pieces, 1, false).to_lowercase();
        assert!(
            !all.contains("let you") && !all.contains("can't be raced"),
            "{all}"
        );
    }
}

#[test]
fn goals_are_shown_as_stored() {
    let goals = |p: &Packed| {
        let t = PackedTrack::decode(&p.pack()).expect("a track");
        scene::own_goals(&t.header).map(|(_, g)| {
            let all: Vec<String> = g
                .iter()
                .map(|g| format!("{}: {}", g.medal, g.text))
                .collect();
            all.join(", ")
        })
    };
    let race = |times| Packed {
        times,
        ..Packed::race()
    };
    let platform = |retries| Packed {
        platform: true,
        retries,
        ..Packed::race()
    };
    let s = |t: i32| t << 12;
    assert_eq!(
        goals(&race([s(20), s(22), s(25), s(90)])).as_deref(),
        Some("Author: 0:20.00, Gold: 0:22.00, Silver: 0:25.00, Bronze: 1:30.00")
    );
    assert_eq!(goals(&race([0; 4])), None);
    assert_eq!(
        goals(&race([s(20), 0, -5, s(30)])).as_deref(),
        Some("Author: 0:20.00, Gold: not set, Silver: below zero (raw -5), Bronze: 0:30.00")
    );
    assert_eq!(
        goals(&platform([3, 0, 1, 9])).as_deref(),
        Some(
            "Author's best: 3 retries, Gold: no retries, Silver: 1 retry or none, Bronze: 9 retries or fewer"
        )
    );
    // One that is absent beside real ones is no number.
    assert_eq!(
        goals(&platform([NO_RETRIES, 4, NO_RETRIES, 9])).as_deref(),
        Some(
            "Author's best: not set, Gold: 4 retries or fewer, Silver: not set, Bronze: 9 retries or fewer"
        )
    );
    assert_eq!(goals(&platform([NO_RETRIES; 4])), None);
}

#[test]
fn slots_are_asked_for_by_number() {
    assert_eq!(selected_slot("save/3"), Some(Ok((None, 3))));
    assert_eq!(selected_slot("SAVE/59"), Some(Ok((None, 59))));
    for (typed, id, slot) in [("s2/3", "s2", 3), ("S12/0", "s12", 0), ("s1X/5", "s1x", 5)] {
        assert_eq!(selected_slot(typed), Some(Ok((Some(id.into()), slot))));
    }
    for other in [
        "sta/easy/0",
        "säve",
        "s/3",
        "sx/3",
        "s1xx/3",
        "save",
        "s2",
        "",
    ] {
        assert_eq!(selected_slot(other), None, "{other}");
    }
    for bad in ["save/", "save/x", "save/-1", "save/300", "s1/x", "s1/2/3"] {
        assert!(matches!(selected_slot(bad), Some(Err(_))), "{bad}");
    }
}

/// The view with an invented catalog and no ROM: everything but placing works.
fn view_without_rom() -> TracksView {
    let mut v = TracksView::with_source(
        None,
        Rc::new(Files::new(Vec::new())),
        None,
        tmds_session::Shell::default().studio(),
    );
    v.state = DataState::Ready(Box::new(Data {
        library: library().into(),
        no_cull: NoCull([[0; _]; 3]),
        texts: Err("none".into()),
        entries: Vec::new(),
    }));
    v
}

/// On a phone the button for it is in the app's bar.
fn opens_the_list(w: &mut Window, v: &mut TracksView) {
    v.panels = Some(Panels {
        list: true,
        info: false,
    });
    frames(w, v, 2);
}

fn frames(w: &mut Window, v: &mut TracksView, n: usize) {
    for _ in 0..n {
        w.frame(Vec::new(), |ui| v.ui(ui));
    }
}

#[test]
fn without_a_save_it_says_what_to_do() {
    for size in [[1280, 800], [788, 851], [390, 700]] {
        let mut w = Window::new(None, size);
        let mut v = view_without_rom();
        frames(&mut w, &mut v, 3);
        if w.find("Your tracks").is_none() {
            let is_phone = size[0] < 560;
            if is_phone {
                opens_the_list(&mut w, &mut v);
            } else {
                w.click("List", |ui| v.ui(ui));
            }
        }
        w.click("Your tracks", |ui| v.ui(ui));
        for said in [
            "Tracks you built in the game are in its save file.",
            "Battery or Saves",
            "never changed",
        ] {
            assert!(w.find(said).is_some(), "{size:?}: {said}\n{}", w.text);
        }
        assert_eq!(v.save_request(), None);
        w.click("Add a save", |ui| v.ui(ui));
        assert_eq!(v.save_request(), Some(SaveRequest::Open));
        assert_eq!(v.save_request(), None, "once");
        // Back to the built-in ones.
        w.click("Desert", |ui| v.ui(ui));
        assert!(!v.own.listed && v.env == Environment::Desert);
    }
}

#[test]
fn a_save_arrives_on_your_tracks() {
    // On a phone the list is below a part of the picture, and has the tracks built here above those: in a lower window it scrolls.
    for size in [[1280, 800], [390, 1800]] {
        let mut w = Window::new(None, size);
        let mut v = view_without_rom();
        frames(&mut w, &mut v, 3);
        assert!(v.set_save(Some(&save_of(&every_kind()))));
        frames(&mut w, &mut v, 3);
        let all = [
            "GOOD (slot 0)",
            "HALF",
            "not finished yet",
            "damaged",
            "Slot 9",
        ];
        assert!(all.iter().all(|t| w.find(t).is_some()), "{size:?}");
        // The first track that can be shown is chosen.
        let chosen = v.selected.and_then(|s| s.as_custom());
        assert_eq!(chosen, Some(CustomSource::Slot(0)));
        // One save has no heading. Closed, nothing of it is left.
        assert!(w.find("save 1").is_none() && !w.text.contains("in save 1"));
        v.set_save(None);
        frames(&mut w, &mut v, 2);
        assert!(!w.text.contains("GOOD") && !w.text.contains("HALF"));
        assert!(w.find("Add a save").is_some());
        assert!(v.selected.is_none_or(|s| s.as_custom().is_none()));
    }
}

/// Two saves with a track in the same slot: each is listed under its save's name, and the clicked one is meant.
#[test]
fn several_saves_are_listed_under_their_names() {
    let save = |tracks: &[&str]| {
        let mut i = Image::default();
        for (slot, t) in tracks.iter().enumerate() {
            i.save(slot, &named(t).pack());
        }
        save_of(&i)
    };
    let (a, b) = (save(&["ALPHA", "BETA"]), save(&["GAMMA"]));
    for size in [[1280, 900], [390, 1000], [320, 1100]] {
        let mut w = Window::new(None, size);
        let mut v = view_without_rom();
        frames(&mut w, &mut v, 3);
        let both = open(&[&a, &b]);
        assert!(v.set_saves(&both[..1], Some(1)));
        frames(&mut w, &mut v, 2);
        assert!(v.set_saves(&both, Some(2)));
        frames(&mut w, &mut v, 40);
        let order = ["save 1", "ALPHA", "BETA", "save 2", "GAMMA", "Add a save…"];
        let at = order.map(|t| {
            w.find(t)
                .unwrap_or_else(|| panic!("{size:?}: {t}\n{}", w.text))
        });
        assert!(
            at.is_sorted_by(|a, b| a.bottom() <= b.top() + 1.0),
            "{size:?}"
        );
        let chosen = |v: &TracksView| {
            let slot = v.selected.and_then(|s| s.as_custom());
            (v.own.current, slot)
        };
        assert_eq!(chosen(&v), (2, Some(CustomSource::Slot(0))));
        // The same slot of the other save.
        w.click("ALPHA", |ui| v.ui(ui));
        assert_eq!(chosen(&v), (1, Some(CustomSource::Slot(0))));
        if size[0] < 560 {
            // Without a graphics card none is open, whose name the button would have.
            opens_the_list(&mut w, &mut v);
        }
        // A heading closes its list, and only that.
        w.click("save 1", |ui| v.ui(ui));
        frames(&mut w, &mut v, 40);
        let there = ["BETA", "GAMMA"].map(|t| w.find(t).is_some());
        assert_eq!(there, [false, true], "{size:?}\n{}", w.text);
        // Closing the other save leaves the track open; closing its own does not.
        assert!(v.set_saves(&both[..1], None));
        assert_eq!(chosen(&v), (1, Some(CustomSource::Slot(0))));
        assert!(v.set_saves(&both[1..], None));
        assert_eq!(chosen(&v).1, None);
        frames(&mut w, &mut v, 2);
        assert!(w.find("save 2").is_none(), "one save has no heading");
        assert!(w.find("GAMMA").is_some() && !w.text.contains("BETA"));
    }
}

/// What is said about the file is true of this save: whether a copy of it stays here.
#[test]
fn a_save_says_whether_it_is_kept() {
    let mut i = Image::default();
    i.save(0, &named("ALPHA").pack());
    let save = save_of(&i);
    for kept in [false, true] {
        let mut w = Window::new(None, [1280, 900]);
        let mut v = view_without_rom();
        let mut saves = open(&[&save]);
        saves[0].kept = kept.then(|| ("s1".into(), 1));
        v.set_saves(&saves, Some(1));
        frames(&mut w, &mut v, 4);
        w.click("About this save", |ui| v.ui(ui));
        frames(&mut w, &mut v, 40);
        let stays = "A copy is stored on this device until you delete it.";
        let goes = "It is not stored: it is gone from here when you close it or leave.";
        let said = [stays, goes].map(|t| w.text.contains(t));
        assert_eq!(said, [kept, !kept], "{}", w.text);
    }
}

#[test]
fn damaged_and_empty_saves_are_explained() {
    let shown = |save: Rc<SaveFile>| {
        let mut w = Window::new(None, [1280, 800]);
        let mut v = view_without_rom();
        v.set_save(Some(&save));
        frames(&mut w, &mut v, 3);
        w.text.clone()
    };
    let has = |text: &str, said: &str| assert!(text.contains(said), "{said}");
    has(
        &shown(save_of(&Image::default())),
        "This save has no custom tracks.",
    );
    let parse = |bytes: &[u8]| Rc::new(SaveFile::parse(bytes).expect("a save"));
    // A part that has nothing to do with tracks.
    let mut bytes = every_kind().build();
    flip(&mut bytes, 0x20);
    let text = shown(parse(&bytes));
    has(&text, "This save is damaged. The game would reset it");
    has(&text, "HALF");
    // The list itself.
    let mut bytes = every_kind().build();
    flip(&mut bytes, 0xC10);
    let text = shown(parse(&bytes));
    has(
        &text,
        "Your tracks can't be shown: the list of tracks is damaged",
    );
    assert!(!text.contains("HALF"), "a track nobody vouches for");
    // Cut off behind the first tracks.
    let cut = parse(&every_kind().build()[..slot_at(3, 1)]);
    let text = shown(Rc::clone(&cut));
    has(&text, "HALF");
    has(&text, "Slot 4");
    has(&text, "can't be shown");
    // What is not there is not damaged; a size that no track has is.
    for r in rows(&cut, &library().catalog) {
        let want = match r.source.number {
            0 | 2 => continue,
            11 => Mark::Damaged,
            _ => Mark::Refused,
        };
        assert_eq!(r.mark, want, "{}", r.source.number);
    }
}

// --- against the ROM ----------------------------------------------------------------------------------------

fn rom_view(w: &Window) -> TracksView {
    let rom = rom_source();
    let source: Rc<dyn DataSource> = rom.clone();
    let mut v = TracksView::new(&SourceContext {
        rom,
        source,
        render_state: w.render_state.clone(),
        studio: w.host.studio(),
        films: Default::default(),
    });
    v.read_data();
    assert!(matches!(v.state, DataState::Ready(_)));
    v
}

fn built_in(v: &TracksView) -> Vec<TrackSource> {
    match &v.state {
        DataState::Ready(d) => d.entries.iter().map(|e| e.source).collect(),
        _ => panic!("the data is not read"),
    }
}

/// A built-in track as its author would have saved it.
pub fn saved(t: &Track, name_of_it: &str) -> Packed {
    let author = t.table.author_time.unwrap_or(0).max(1 << 12);
    let step = 1 << 12;
    Packed {
        track_name: name(name_of_it),
        platform: t.source.kind == TrackKind::Platform,
        laps: t.table.lap_count,
        environment: t.table.environment.index() as u8,
        time_of_day: t.table.time_of_day.index(),
        times: [author, author + step, author + 2 * step, author + 3 * step],
        retries: [3, 5, 8, 200],
        pieces: t
            .table
            .pieces
            .iter()
            .map(|p| {
                let [x, y, z] = p.cell;
                [p.id, p.rotation, x, y, z]
            })
            .collect(),
        ..Packed::race()
    }
}

/// A Stadium block that is more than one cell long and wide.
fn wide_block(v: &TracksView) -> u8 {
    let DataState::Ready(d) = &v.state else {
        panic!("the data is not read");
    };
    let c = &d.library.catalog;
    let is_wide = |shape: i32| {
        let mut all = c.code.shapes.iter();
        all.any(|s| i32::from(s.id) == shape && s.size[0] > 1 && s.size[2] > 1)
    };
    let mut all = c.env(Environment::Stadium).pieces.values();
    all.find(|p| is_wide(p.shape_id)).expect("a wide block").id
}

/// What is drawn: the models, their places and order, and the colours.
fn drawn(s: &Stage) -> String {
    let p = &s.plan;
    format!(
        "{:?} {:?} {:?} {:?}",
        p.specs, p.draws, p.config, s.time_of_day
    )
}

/// All 123 tables of the ROM as custom tracks through the real UI: each is drawn like the built-in one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_table_is_shown_as_a_custom_track() {
    let mut w = Window::new(None, [1280, 1800]);
    let mut v = rom_view(&w);
    frames(&mut w, &mut v, 1);
    let sources = built_in(&v);
    let (mut shown, mut platforms, mut shops) = (0, 0, 0);
    for chunk in sources.chunks(60) {
        let mut image = Image::default();
        let mut want = Vec::new();
        for (slot, s) in chunk.iter().enumerate() {
            v.select(&s.name()).expect("selects");
            let stage = drawn(v.screen.picture.loading.as_ref().expect("loading"));
            let o = v.opened.as_ref().expect("opened");
            let labels = o.labels.clone();
            image.save(slot, &saved(&o.track, &format!("NUMBER {slot}")).pack());
            want.push((stage, labels, o.track.source.kind, o.track.table.lap_count));
        }
        v.set_save(Some(&save_of(&image)));
        for (slot, (stage, labels, kind, laps)) in want.into_iter().enumerate() {
            let what = format!("{} in slot {slot}", chunk[slot].name());
            v.select(&format!("save/{slot}"))
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            assert!(
                drawn(v.screen.picture.loading.as_ref().expect("loading")) == stage,
                "{what}: drawn otherwise"
            );
            let o = v.opened.as_ref().expect("opened");
            assert!(o.labels == labels, "{what}: other labels");
            let own = o.own.as_ref().expect("one of the visitor's own");
            assert_eq!(own.laps, laps, "{what}");
            w.ctx.memory_mut(|m| m.set_everything_is_visible(true));
            frames(&mut w, &mut v, 2);
            let mut says = vec![
                format!("NUMBER {slot}"),
                "by NOBODY".into(),
                "It has everything that a race to the end needs.".into(),
                "A save doesn't keep any drives".into(),
                format!("{slot} (of 0 to 59)"),
            ];
            if kind == TrackKind::Platform {
                platforms += 1;
                says.extend(
                    ["Author's best", "3 retries", "200 retries or fewer"].map(String::from),
                );
            }
            if !v.stock_names.is_empty() {
                shops += 1;
                says.push(format!("Blocks from the shop ({})", v.stock_names.len()));
                says.push(v.stock_names[0].clone());
            }
            for said in says {
                assert!(w.text.contains(&said), "{what}: {said}\n{}", w.text);
            }
            // It can be driven, and the ghosts of the game's track are not its own.
            assert!(v.playback.has_race(), "{what}: cannot be driven");
            assert!(v.playback.list().is_empty(), "{what}: ghosts");
            assert!(!w.text.contains("cannot be shown") && !w.text.contains("Driven lines"));
            shown += 1;
        }
    }
    println!(
        "{shown} tables shown as custom tracks, {platforms} platform, {shops} with blocks from the shop"
    );
    assert_eq!((shown, platforms), (123, 15));
    assert!(shops > 20);
}

fn settle(w: &mut Window, v: &mut TracksView) -> RgbaImage {
    for i in 0.. {
        frames(w, v, 1);
        if v.screen.picture.shown.is_some() && v.screen.picture.loading.is_none() {
            break;
        }
        assert!(i < 2000, "never finishes loading");
    }
    v.playback.show([false; 3]);
    v.screen.render_needed = true;
    frames(w, v, 2);
    assert_no_gpu_errors(v);
    picture(v)
}

/// The whole view on the GPU: a custom track gives the same picture as the built-in one it was made from, with each camera.
#[test]
#[ignore = "needs TMDS_ROM"]
fn custom_tracks_give_the_same_pictures() {
    let Some(shared) = gpu("custom_tracks_give_the_same_pictures") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1000, 760]);
    let mut v = rom_view(&w);
    let mut same = 0;
    let names = [
        "sta/practice/0",
        "sta/easy/0",
        "des/easy/2",
        "ral/hard/1",
        "pla/easy/1",
        "puz/easy/0",
    ];
    let mut image = Image::default();
    for (slot, n) in names.iter().enumerate() {
        v.select(n).expect("selects");
        let track = &v.opened.as_ref().expect("opened").track;
        image.save(slot, &saved(track, "A").pack());
    }
    let save = save_of(&image);
    for (slot, n) in names.iter().enumerate() {
        for mode in [Mode::Overview, Mode::Start] {
            let mut pictures = Vec::new();
            for own in [false, true] {
                if own {
                    v.set_save(Some(&save));
                    v.select(&format!("save/{slot}")).expect("selects");
                } else {
                    v.select(n).expect("selects");
                }
                // Without its ghosts, and so without their bar, a race has the same room.
                v.playback.open(None);
                v.set_mode(mode);
                v.show[MARKERS] = true;
                pictures.push(settle(&mut w, &mut v));
            }
            assert!(!pictures[0].is_uniform());
            let size = |i: &RgbaImage| (i.width, i.height);
            assert_eq!(size(&pictures[0]), size(&pictures[1]), "{n}");
            assert!(
                pictures[0].rgba == pictures[1].rgba,
                "{n} {mode:?}: another picture"
            );
            same += 1;
        }
    }
    println!("{same} pictures of custom tracks equal the built-in ones");
    assert_eq!(same, 12);
}

/// Every state of a slot, with the ROM's own blocks, opened in the real UI: what can be drawn is, the rest says why.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_kind_of_slot_opens_or_says_why() {
    let mut w = Window::new(None, [1280, 1400]);
    let mut v = rom_view(&w);
    // A finished Stadium race of the ROM's own blocks.
    v.select("sta/practice/1").expect("selects");
    let base = saved(&v.opened.as_ref().expect("opened").track, "BASE");
    let with = |text: &str| Packed {
        track_name: name(text),
        ..base.clone()
    };
    let mut i = Image::default();
    i.save(0, &base.pack());
    let mut no_finish = with("NOFINISH");
    let finish = match &v.state {
        DataState::Ready(d) => d
            .library
            .catalog
            .env(Environment::Stadium)
            .roles
            .finish
            .clone(),
        _ => panic!("ready"),
    };
    no_finish.pieces.retain(|p| !finish.contains(&p[0]));
    assert!(no_finish.pieces.len() < base.pieces.len());
    i.save(1, &no_finish.pack());
    let empty = Packed {
        pieces: Vec::new(),
        times: [0; 4],
        ..with("EMPTY")
    };
    i.save(2, &empty.pack());
    let timeless = Packed {
        time_of_day: 3,
        difficulty: 9,
        date: [0; 6],
        laps: 7,
        ..with("TIMELESS")
    };
    i.save(3, &timeless.pack());
    let mut id = with("BADID");
    id.pieces[1][0] = 0;
    i.save(4, &id.pack());
    let mut unknown = with("UNKNOWN");
    unknown.pieces[1][0] = 255;
    i.save(5, &unknown.pack());
    // A block of more than one cell, at the edge of the grid.
    let wide = wide_block(&v);
    let mut edge = with("EDGE");
    edge.pieces.push([wide, 0, 19, 0, 19]);
    i.save(6, &edge.pack());
    i.save(7, &with("BROKEN").pack());
    for copy in [1, 2] {
        flip(&mut i.bytes, slot_at(7, copy) + 60);
    }
    i.save(8, &with("SECOND").pack());
    flip(&mut i.bytes, slot_at(8, 1) + 60);
    i.save(9, &with("DIFFERS").pack());
    i.write_copy(9, 2, &with("REPLACED").pack());
    v.set_save(Some(&save_of(&i)));
    let cases: [(u8, Option<&str>, &[&str]); 11] = [
        (
            0,
            None,
            &["It has everything that a race to the end needs."],
        ),
        (1, None, &["What it still needs", "It has no finish yet."]),
        (
            2,
            None,
            &[
                "It has no blocks yet.",
                "It hasn't been driven to the finish",
            ],
        ),
        (
            3,
            None,
            &[
                "none that the game has; shown by day",
                "date not set",
                "unknown",
                "It is set to 7 laps",
            ],
        ),
        (4, Some("id 0"), &["This track can't be shown."]),
        (5, Some("255"), &["This track can't be shown."]),
        (6, Some("grid"), &["This track can't be shown."]),
        (7, Some("damaged. The game would drop it"), &["Slot 7"]),
        (
            8,
            None,
            &["read from the second copy, the first is damaged"],
        ),
        (9, None, &["the second copy holds something else"]),
        (10, Some("no track is saved here"), &[]),
    ];
    for (slot, refused, said) in cases {
        let got = v.select(&format!("save/{slot}"));
        match (&got, refused) {
            (Ok(()), None) => {}
            (Err(e), Some(why)) => assert!(e.contains(why), "{slot}: {e}"),
            _ => panic!("{slot}: {got:?}"),
        }
        frames(&mut w, &mut v, 3);
        for s in said {
            assert!(w.text.contains(s), "{slot}: {s}\n{}", w.text);
        }
        if refused.is_some() && slot != 10 {
            assert!(
                v.opened.is_none() && v.screen.picture.shown.is_none(),
                "{slot}: something is drawn"
            );
        }
        assert!(!w.text.contains("REPLACED"), "the other copy");
    }
    // Without goals that is said; and the one that turned out to stick out of the grid is marked now.
    v.select("save/2").expect("selects");
    frames(&mut w, &mut v, 2);
    assert!(w.text.contains("No goals are set."), "{}", w.text);
    let mark = |v: &TracksView, slot: u8| {
        let mut rows = v.own.rows_beside();
        rows.find(|r| r.source.number == slot).map(|r| r.mark)
    };
    assert_eq!(mark(&v, 6), Some(Mark::Refused));
    // The other tracks are not spoken for while more than one is refused.
    v.select("save/7").expect_err("damaged");
    frames(&mut w, &mut v, 2);
    assert!(w.text.contains("Nothing in the save has been changed."));
    assert!(!w.text.contains("not affected"));

    // Another time of day for the one that has none of its own. Its 7 laps are driven as one.
    v.select("save/3").expect("selects");
    frames(&mut w, &mut v, 2);
    let laps = w.places.iter().find(|(t, _)| t == "Laps").expect("shown").1;
    let beside = w
        .places
        .iter()
        .filter(|(_, r)| (r.center().y - laps.center().y).abs() < 3.0);
    let value = beside
        .map(|(t, r)| (r.left() as i32, t.as_str()))
        .filter(|(x, _)| *x > laps.right() as i32);
    assert_eq!(value.min().map(|v| v.1), Some("1"));
    assert_eq!(v.time_of_day, TimeOfDay::Day);
    v.set_time_of_day(TimeOfDay::Rise);
    assert_eq!(v.time_of_day, TimeOfDay::Rise);
    frames(&mut w, &mut v, 2);
    assert!(w.text.contains("none that the game has"), "{}", w.text);
    // From behind a ghost to a track without any: there is a camera, also where no car can stand.
    for (slot, mode, can_drive) in [(0, Mode::Follow, true), (2, Mode::Overview, false)] {
        v.select("sta/practice/0").expect("selects");
        v.set_mode(Mode::Follow);
        v.select(&format!("save/{slot}")).expect("selects");
        assert_eq!((v.mode, v.playback.has_race()), (mode, can_drive), "{slot}");
        frames(&mut w, &mut v, 2);
    }
}

/// A save whose first tracks stick out of the grid, which only placing shows: the next one is opened. With none left a built-in track
/// is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_track_that_can_be_shown_is() {
    let mut w = Window::new(None, [1280, 1000]);
    let mut v = rom_view(&w);
    let wide = wide_block(&v);
    let track = |text: &str, x: u8| Packed {
        track_name: name(text),
        pieces: vec![[wide, 0, x, 0, x]],
        ..Packed::race()
    };
    for (last, opened) in [(5, Some(CustomSource::Slot(9))), (19, None)] {
        let mut i = Image::default();
        i.save(1, &track("OUT ONE", 19).pack());
        i.save(4, &track("OUT TWO", 19).pack());
        i.save(9, &track("LAST", last).pack());
        v.set_save(Some(&save_of(&i)));
        frames(&mut w, &mut v, 3);
        assert_eq!(v.selected.and_then(|s| s.as_custom()), opened);
        assert!(v.opened.is_some() && v.open_error.is_none());
        let rows = v.own.saves[0].rows.iter().flatten();
        let marks: Vec<Mark> = rows.map(|r| r.mark).collect();
        let shown = if opened.is_some() {
            Mark::Unfinished
        } else {
            Mark::Refused
        };
        assert_eq!(marks, [Mark::Refused, Mark::Refused, shown]);
        assert!(w.text.contains("can't be shown") && !w.text.contains("damaged"));
    }
    // The only one that is refused says that the others are fine, unless the save itself is damaged.
    let mut i = Image::default();
    i.save(1, &track("OUT ONE", 19).pack());
    i.save(4, &track("FINE", 5).pack());
    let mut bytes = i.build();
    for sound in [true, false] {
        if !sound {
            flip(&mut bytes, 0x20);
        }
        let save = Rc::new(SaveFile::parse(&bytes).expect("a save"));
        assert_eq!(save.warning().is_none(), sound);
        v.set_save(Some(&save));
        v.select("save/1").expect_err("out of the grid");
        frames(&mut w, &mut v, 2);
        assert_eq!(
            w.text.contains("Your other tracks are not affected."),
            sound
        );
    }
}

/// From a race with its ghost driving to a track of one's own: nothing drives on, and nothing asks for frames.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_own_track_opens_while_a_ghost_drives() {
    let mut w = Window::new(None, [1280, 1000]);
    let mut v = rom_view(&w);
    v.select("sta/practice/0").expect("selects");
    let own = saved(&v.opened.as_ref().expect("opened").track, "MINE");
    let mut i = Image::default();
    i.save(0, &own.pack());
    let idle = |w: &mut Window, v: &mut TracksView| {
        for n in 0.. {
            let delay = w.frame(Vec::new(), |ui| v.ui(ui));
            if v.screen.picture.loading.is_none() && delay == std::time::Duration::MAX {
                break;
            }
            assert!(n < 2000, "never comes to rest");
        }
    };
    for by_click in [false, true] {
        v.set_save(Some(&save_of(&i)));
        v.select("sta/practice/0").expect("selects");
        idle(&mut w, &mut v);
        v.playback.toggle();
        v.set_mode(Mode::Follow);
        frames(&mut w, &mut v, 30);
        assert!(v.playback.playing() && v.playback.ticks() > 20.0);
        if by_click {
            w.click("Your tracks", |ui| v.ui(ui));
            assert!(v.playback.playing(), "looking at the list stops nothing");
            w.click("MINE", |ui| v.ui(ui));
        } else {
            v.select("save/0").expect("selects");
        }
        assert!(!v.playback.playing() && v.playback.list().is_empty());
        assert_eq!((v.mode, v.playback.ticks()), (Mode::Follow, 0.0));
        idle(&mut w, &mut v);
        assert!(w.text.contains("by NOBODY"), "{}", w.text);
        assert!(w.text.contains("Nobody has driven here yet."), "{}", w.text);
        assert!(
            v.screen
                .picture
                .shown
                .as_ref()
                .is_some_and(|s| s.lamp == super::scene::Lamp::Red)
        );
    }
}

/// Writes a made-up save with tracks of the ROM to `TMDS_RENDER_DIR`, which must be outside the repository, to look at the
/// view in a real window: `cargo test -p tmds-app --features review-renders -- --ignored write_review_save`.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_review_save() {
    use std::path::{Path, PathBuf};
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => panic!("TMDS_RENDER_DIR is not set (a directory outside the repository)"),
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    let repo = repo.expect("the repository").canonicalize();
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = dir.canonicalize().expect("TMDS_RENDER_DIR");
    assert!(!dir.starts_with(repo.expect("the repository")));
    let w = Window::new(None, [400, 300]);
    let mut v = rom_view(&w);
    let mut track = |source: &str, text: &str| {
        v.select(source).expect("selects");
        let track = &v.opened.as_ref().expect("opened").track;
        Packed {
            author_name: name("SOMEBODY"),
            ..saved(track, text)
        }
    };
    let mut i = Image::default();
    i.save(0, &track("sta/medium/1", "LOOP ONE").pack());
    i.save(1, &track("pla/easy/1", "DON'T FALL").pack());
    let mut unfinished = track("des/easy/2", "DUNES 3");
    unfinished.pieces.truncate(unfinished.pieces.len() * 2 / 3);
    unfinished.times = [0; 4];
    i.save(3, &unfinished.pack());
    i.save(4, &track("ral/hard/1", "CASTLE RUN").pack());
    i.save(5, &track("ral/easy/1", "LOST").pack());
    for copy in [1, 2] {
        flip(&mut i.bytes, slot_at(5, copy) + 60);
    }
    let build = i.build();
    std::fs::write(dir.join("made_up.sav"), &build).expect("writes");
    std::fs::write(dir.join("empty.sav"), vec![0xFF; 0x10000]).expect("writes");
}
