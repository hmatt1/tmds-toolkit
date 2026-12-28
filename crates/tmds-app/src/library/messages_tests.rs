//! Messages: they move nothing on any page, and those that only confirm something go by themselves (`docs/studio/layout.md` 4).

use std::collections::BTreeMap;

use super::*;

const PARTS: [&str; 6] = [
    "Blocks",
    "Cars",
    "Pictures",
    "Sounds",
    "Texts",
    "Game files",
];
const DONE: &str = "It is done.";

/// Everything that is written once on the page, and where. What a view says in the middle of its picture, or at its lower edge, is no button.
fn written_once(a: &App) -> BTreeMap<String, egui::Rect> {
    let mut all: BTreeMap<String, Vec<egui::Rect>> = BTreeMap::new();
    let places = a.w.places.iter();
    let is_in_a_picture = |t: &str| t.starts_with("No graphics device") || t.ends_with(" s");
    for (text, at) in places.filter(|(t, _)| !is_in_a_picture(t)) {
        all.entry(text.clone()).or_default().push(*at);
    }
    let once = all.into_iter().filter(|(_, at)| at.len() == 1);
    once.map(|(text, at)| (text, at[0])).collect()
}

/// Whatever is still there is where it was. What a message lies over may be gone.
fn is_as_before(a: &App, before: &BTreeMap<String, egui::Rect>, when: &str) {
    let now = written_once(a);
    let both = before
        .iter()
        .filter_map(|(t, at)| Some((t, at, now.get(t)?)));
    let mut n = 0;
    for (text, was, is) in both {
        assert_eq!(was, is, "{when}: {text:?} has moved\n{}", a.w.text);
        n += 1;
    }
    assert!(n >= before.len().min(12) / 2, "{when}: only {n} are left");
}

/// Each kind of message comes and goes on the page that is open.
fn nothing_moves(a: &mut App, page: &str) {
    a.app.desk.notices.clear();
    let known = std::mem::take(&mut a.app.desk.links.have_files);
    let waiting: Vec<String> = a.app.names_not_stored();
    assert_eq!(waiting.len(), 1);
    a.app.desk.links.have_files = known.clone();
    a.frames(8);
    let before = written_once(a);
    let wide = a.w.size[0];
    let look = |a: &mut App, what: &str, says: Option<&str>| {
        for i in 0..6 {
            a.frames(1);
            is_as_before(a, &before, &format!("{page}, {wide}, {what}, frame {i}"));
        }
        if let Some(says) = says {
            a.says(says);
        }
    };
    a.app.tell(DONE.into(), None);
    a.app.only_confirms();
    look(a, "a confirmation", Some(DONE));
    a.app.notice("It did not work.".into(), true, None);
    look(a, "a second one", Some("It did not work."));
    a.app.desk.notices.clear();
    look(a, "none", None);
    a.app.desk.links.have_files.clear();
    look(a, "not stored", Some("1 finished drive is not stored"));
    a.app.desk.links.have_files = known;
    look(a, "none again", None);
    // The status line is not on a phone that is on its side, nor does anybody press what is below it.
    a.app.error = Some("Something went wrong.".into());
    look(a, "an error", Some("Something went wrong."));
    a.app.error = None;
    look(a, "no error", None);
}

/// With one drive that is stored nowhere but in a file.
fn with_one_that_waits(size: [u32; 2]) -> App {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    trouble(&memory, Some(Trouble::Busy));
    a.finish(1, 0);
    a.call("drive.stop", json!({}));
    a.rest();
    trouble(&memory, None);
    a.app.desk.library.choose(false);
    a.rest();
    a.says("1 finished drive is not stored");
    let waiting: Vec<String> = {
        let open = a.app.desk.ghosts.iter();
        open.map(|g| g.held.file.sha1.clone()).collect()
    };
    a.app.desk.links.have_files.extend(waiting);
    a.w.size = size;
    if size[0] < 600 {
        crate::phone::has_no_mouse(&a.w.ctx);
    }
    a.frames(4);
    a
}

/// The buttons of every page are at the same place before and after a message, however it comes and goes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn no_message_moves_anything() {
    for size in [[1280, 800], [390, 844]] {
        let mut a = with_one_that_waits(size);
        for (page, name) in [
            (Page::Home, "Home"),
            (Page::Tracks, "Tracks"),
            (Page::Replays, "Replays"),
            (Page::Build, "Build"),
            (Page::Ai, "Programs and AI"),
            (Page::Library, "Library"),
            (Page::Bin, "The recycle bin"),
            (Page::Explore, "Explore the game"),
            (Page::Settings, "Settings"),
            (Page::More, "More"),
        ] {
            a.app.desk.page = page;
            nothing_moves(&mut a, name);
        }
        for part in PARTS {
            a.app.explore(part);
            nothing_moves(&mut a, part);
        }
        a.app.explore("Tracks");
        a.frames(4);
        nothing_moves(&mut a, "an open track");
        // One's own track: in the builder, given away, and on its way into the real game.
        a.call("build.new", json!({ "environment": "stadium" }));
        a.rest();
        let number = {
            let studio = a.app.host.studio();
            let s = studio.read();
            s.doc.all_built().next().expect("the new track").0
        };
        let share = tmds_session::Wish::ShareTrack(number);
        a.app.host.studio().wish(share);
        a.turns(3);
        assert_eq!(a.app.desk.page, Page::Share);
        nothing_moves(&mut a, "Share it");
        a.app.desk.page = Page::Build;
        let into = tmds_session::Wish::TrackIntoGame(number);
        a.app.host.studio().wish(into);
        a.turns(3);
        assert_eq!(a.app.desk.page, Page::IntoGame);
        nothing_moves(&mut a, "Into the real game");
        let open = tmds_session::BuildOpen::of(tmds_session::build::TrackRef::Number(number));
        a.app.host.studio().send(open);
        a.app.explore("Tracks");
        a.frames(10);
        nothing_moves(&mut a, "the builder");
        let dir = Folder::new("single-message");
        let model = crate::model_view::synth::Spec::new(1).build();
        a.app.desk.page = Page::Library;
        a.open(&dir.file("car.nsbmd", &model));
        assert_eq!(a.app.desk.page, Page::Single);
        nothing_moves(&mut a, "a single file");
    }
}

/// The last line of a page can be reached although a message stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_message_that_stays_has_its_own_room() {
    let mut a = with_one_that_waits([390, 560]);
    a.app.desk.links.have_files.clear();
    a.app.desk.page = Page::Settings;
    a.frames(6);
    a.says("1 finished drive is not stored");
    let app = &mut a.app;
    let at = egui::pos2(100.0, 150.0);
    a.w.scroll_at(at, "What is stored, and for how long", |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    let last = a.w.find("What is stored, and for how long");
    let message = a.w.find("1 finished drive is not stored");
    let (last, message) = (last.expect("the button"), message.expect("the line"));
    assert!(last.bottom() < message.top(), "{last:?} {message:?}");
}

/// What only confirms something goes when somebody has had the time to read it: not under the pointer, and nothing else goes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn confirmations_go_by_themselves() {
    let mut a = with_game(&Memory::default());
    for page in [Page::Home, Page::Views] {
        a.app.desk.page = page;
        a.frames(3);
        a.app.tell(DONE.into(), None);
        a.app.only_confirms();
        a.app.tell("It is stored nowhere.".into(), None);
        a.app.notice("It did not work.".into(), true, None);
        a.app.only_confirms();
        let undo = Do::Settings(Default::default());
        a.app.tell("Moved.".into(), Some(undo));
        a.app.only_confirms();
        a.frames(3);
        a.w.seconds = 0.1;
        a.frames(50);
        a.says(DONE);
        // Somebody is about to press OK.
        let at = a.w.find(DONE).expect("the message").center();
        let app = &mut a.app;
        a.w.frame(vec![egui::Event::PointerMoved(at)], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        a.frames(200);
        a.says(DONE);
        let app = &mut a.app;
        a.w.frame(vec![egui::Event::PointerGone], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        a.frames(12);
        assert!(!a.w.text.contains(DONE), "{}", a.w.text);
        // The others for as long as somebody lets them.
        a.frames(600);
        for stays in ["It is stored nowhere.", "It did not work.", "Moved."] {
            a.says(stays);
        }
        a.w.seconds = 1.0 / 60.0;
        a.app.desk.notices.clear();
    }
}

/// Many at once do not cover the page: a mistake is among those that are shown, and the others come after them.
#[test]
#[ignore = "needs TMDS_ROM"]
fn many_messages_come_one_after_the_other() {
    let mut a = with_game(&Memory::default());
    for page in [Page::Library, Page::Views] {
        a.app.desk.page = page;
        a.app.notice("It did not work.".into(), true, None);
        for i in 1..=8 {
            a.app.tell(format!("Message {i}."), None);
        }
        a.frames(4);
        for there in ["It did not work.", "Message 8.", "Message 6.", "and 5 more"] {
            a.says(there);
        }
        assert!(!a.w.text.contains("Message 5."), "{}", a.w.text);
        while !a.app.desk.notices.is_empty() {
            let left = a.app.desk.notices.len();
            a.press("OK");
            a.frames(3);
            assert_eq!(a.app.desk.notices.len(), left - 1);
        }
        assert!(!a.w.text.contains(" more"), "{}", a.w.text);
    }
}

/// Over a picture the line about drives that are stored nowhere can be made small, and never goes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn not_stored_folds_over_a_picture() {
    let mut a = with_one_that_waits([1280, 800]);
    a.app.desk.links.have_files.clear();
    a.app.explore("Tracks");
    a.frames(6);
    a.says("1 finished drive is not stored: you have chosen to store no files.");
    a.press("OK");
    a.frames(3);
    a.says("1 drive is not stored");
    assert!(!a.w.text.contains("you have chosen"), "{}", a.w.text);
    a.w.seconds = 0.5;
    a.frames(100);
    a.press("1 drive is not stored");
    a.frames(3);
    a.says("you have chosen to store no files.");
}
