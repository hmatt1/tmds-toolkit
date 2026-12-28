//! The places of the app, and the ways between them (`docs/studio/layout.md`), with a mouse. For fingers they are in `app_phone_tests.rs`.

use super::*;

impl App {
    /// With the game, on Home, as somebody finds it.
    fn at_home(store: Box<dyn Store>) -> Self {
        let mut a = Self::with([1280, 800], store);
        a.stays_home = true;
        a.load();
        if a.app.desk.game.is_none() {
            a.open(&rom_path());
        }
        a.app.desk.notices.clear();
        a.frames(3);
        a
    }

    fn page(&self) -> Page {
        self.app.desk.page
    }

    /// The race that is open.
    fn race(&self) -> Option<String> {
        let shell = self.app.host.shell();
        let session = shell.session();
        session.state().race.as_ref().map(|r| r.source.name())
    }
}

/// The game opens on Home, whose main button leads to what was there the last time; and that is remembered.
#[test]
#[ignore = "needs TMDS_ROM"]
fn home_leads_on_to_where_somebody_was() {
    let memory = Memory::default();
    let mut a = App::at_home(Box::new(memory.clone()));
    assert_eq!(a.page(), Page::Home);
    a.says("Go on with");
    a.click("Stadium A1");
    a.frames(4);
    assert_eq!(
        (a.view(), a.race().as_deref()),
        ("Tracks", Some("sta/practice/0"))
    );
    a.goes_back("Home");
    // Another track, from the tile that says what one does there.
    a.click("Drive");
    a.frames(3);
    assert_eq!(a.page(), Page::Tracks);
    a.click("Stadium A3");
    a.frames(4);
    assert_eq!(a.race().as_deref(), Some("sta/practice/2"));
    a.goes_back("Tracks");
    assert_eq!(a.page(), Page::Tracks);
    a.goes_back("Home");
    a.says("Stadium A3");
    a.visit("Cars");
    for _ in 0..60 {
        a.app.host.turn_by(&a.w.ctx, 0.0);
        a.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    drop(a);
    // The next day.
    let mut a = App::at_home(Box::new(memory));
    assert_eq!(a.page(), Page::Home);
    a.says("Go on with");
    a.click("Cars");
    a.frames(3);
    assert_eq!(a.view(), "Cars");
}

/// What is typed finds a track, and the filters leave out what they say.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_is_found_and_opened() {
    let mut a = App::at_home(Box::new(Memory::default()));
    a.visit("Tracks");
    a.frames(2);
    a.press("Rally");
    a.frames(2);
    assert!(a.sees("Rally A1") && !a.sees("Stadium A1"), "{}", a.w.text);
    a.press("Platform");
    a.frames(2);
    a.says("Platform tracks");
    assert!(!a.sees("Rally A1"), "{}", a.w.text);
    a.press("Yours");
    a.press("Everywhere");
    a.frames(2);
    a.says("Tracks that you build are here");
    a.press("All");
    a.click("Search");
    let app = &mut a.app;
    a.w.frame(vec![egui::Event::Text("desert easy b2".into())], |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    });
    a.frames(2);
    assert!(!a.sees("Desert B1") && a.sees("Desert B2"), "{}", a.w.text);
    a.click("Desert B2");
    a.frames(4);
    assert_eq!(a.race().as_deref(), Some("des/easy/1"));
}

/// A medal's ghost drives as soon as somebody has picked its track among the replays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn medal_ghosts_can_be_watched() {
    let mut a = App::at_home(Box::new(Memory::default()));
    a.click("Watch ghosts");
    a.frames(2);
    a.says("Your drives are stored here by themselves");
    a.press("Medal ghosts");
    a.frames(3);
    assert!(!a.sees("Platform"), "they have none:\n{}", a.w.text);
    a.click("Stadium A2");
    let patience = crate::test_ui::Patience::new();
    while !a.app.host.studio().read().stage.transport.playing {
        a.app.host.turn_by(&a.w.ctx, 1.0 / 60.0);
        a.frames(1);
        patience.check("the race");
    }
    assert_eq!(a.race().as_deref(), Some("sta/practice/1"));
    a.goes_back("Replays");
    assert_eq!(a.page(), Page::Replays);
}

/// What is new is told once, and only to whoever was here before.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_new_is_told_once() {
    const NEWS: &str = "What is new in 1.0.0";
    let memory = Memory::default();
    let visit = |is_told: bool, what: &str| {
        let mut a = App::at_home(Box::new(memory.clone()));
        assert_eq!(a.sees(NEWS), is_told, "{what}:\n{}", a.w.text);
        if is_told {
            a.click(NEWS);
            let opened = a.w.opened.take().expect("a page");
            assert!(opened.ends_with("/CHANGELOG.md"), "{opened}");
        }
        for _ in 0..60 {
            a.app.host.turn_by(&a.w.ctx, 0.0);
            a.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        a.load();
    };
    visit(false, "a newcomer");
    visit(false, "the day after");
    // As the version before has left it.
    {
        let mut kept = memory.0.lock().expect("the memory");
        let settings = kept.settings.as_mut().expect("settings");
        let text = String::from_utf8(settings.clone()).expect("text");
        assert!(text.contains("news_seen"), "{text}");
        let old = text.replace("news_seen", "news_of_old");
        *settings = old.into_bytes();
    }
    visit(true, "from the version before");
    visit(false, "and not again");
}

/// A training is among the replays and under *Programs and AI*, and the way to teaching one is there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn trainings_have_their_places() {
    let dir = Folder::new("trainings-places");
    let mut a = App::at_home(Box::new(Memory::default()));
    let pack = tmds_session::made_up::pack_file(&tmds_session::made_up::ground(), 12);
    a.open(&dir.file("night.ghostpack", &pack));
    a.app.desk.notices.clear();
    a.visit("Replays");
    a.frames(2);
    a.says("Made up");
    a.press("Yours");
    a.frames(2);
    assert!(!a.sees("Made up"));
    a.press("Trainings");
    a.frames(2);
    a.says("Training, 12 tries");
    a.press("All");
    a.frames(2);
    a.press("Watch the medal ghosts");
    a.frames(3);
    a.says("Stadium A1");
    a.visit("Programs and AI");
    a.frames(2);
    a.says("Teach a computer to drive");
    a.click("How to teach one");
    let opened = a.w.opened.take().expect("a page");
    assert!(opened.ends_with("/docs/training.md"), "{opened}");
}

/// Out of the builder it goes to the place from which somebody went there, and the track is on the list.
#[test]
#[ignore = "needs TMDS_ROM"]
fn building_leads_back_to_build() {
    let mut a = App::at_home(Box::new(Memory::default()));
    a.visit("Build");
    a.frames(2);
    a.says("None yet. A track that you build is stored here by itself.");
    a.press("Desert");
    a.frames(10);
    a.says("Fits here");
    // What belongs to the track lies over the builder, and leads back into it. Then it is still known from where somebody came.
    for (does, page) in [
        ("Share it", Page::Share),
        ("Into the real game", Page::IntoGame),
    ] {
        a.press("More   ");
        a.frames(2);
        a.press(does);
        a.frames(3);
        assert_eq!(a.page(), page);
        assert_eq!(a.app.place_now(), Page::Build);
        a.goes_back("The builder");
        a.frames(3);
        a.says("Fits here");
    }
    a.press("< Build");
    a.frames(4);
    assert_eq!(a.page(), Page::Build);
    a.says("My track");
    // From there it is one click into the real game, and back.
    a.press("Into the real game");
    a.frames(3);
    assert_eq!((a.page(), a.app.place_now()), (Page::IntoGame, Page::Build));
    a.goes_back("Build");
    a.frames(3);
    assert_eq!(a.page(), Page::Build);
    // It is new in the library as soon as it is stored there, a second after the last change.
    a.visit("Home");
    let patience = crate::test_ui::Patience::new();
    while !a.sees("My track") {
        a.frames(1);
        patience.check("the track");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // It is what one goes on with, and not with the track that was open before.
    a.press("Go on building");
    a.frames(10);
    a.says("Fits here");
    a.press("< Home");
    a.frames(4);
    a.says("Go on building");
    // From an open track the way out leads to that.
    a.visit("Tracks");
    a.frames(2);
    a.click("Stadium A1");
    a.frames(4);
    a.click("Build on this track");
    a.frames(10);
    a.says("Fits here");
    a.press("< Tracks");
    a.frames(4);
    assert_eq!(a.view(), "Tracks");
    a.press("    Tracks");
    a.frames(2);
    assert_eq!(a.page(), Page::Tracks);
}

/// Whoever had no track open before the builder goes back to the place, and the place that is marked is never Home.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_builder_leads_back_home() {
    let mut a = App::at_home(Box::new(Memory::default()));
    a.call(
        "build.new",
        serde_json::json!({ "environment": "stadium", "open": true }),
    );
    a.app.explore("Tracks");
    a.frames(10);
    a.says("Fits here");
    assert_eq!(a.app.place_now(), Page::Tracks);
    a.press("More   ");
    a.frames(2);
    a.press("Into the real game");
    a.frames(3);
    assert_eq!(
        (a.page(), a.app.place_now()),
        (Page::IntoGame, Page::Tracks)
    );
    a.goes_back("The builder");
    a.frames(3);
    a.press("< Home");
    a.frames(4);
    assert_eq!(a.page(), Page::Home);
}

/// A message that comes late lies over the picture: what somebody is about to press stays where it is, in the builder and on a track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_message_moves_nothing() {
    let mut a = App::at_home(Box::new(Memory::default()));
    a.visit("Build");
    a.frames(2);
    a.press("Desert");
    a.frames(10);
    for button in ["Test drive", "Restart"] {
        if button != "Test drive" {
            a.press("< Build");
            a.frames(4);
            a.visit("Tracks");
            a.frames(2);
            a.click("Stadium A1");
            a.frames(6);
        }
        let before = a.w.find(button).expect("the button");
        a.app.tell("It is in your library now.".into(), None);
        a.frames(3);
        a.says("It is in your library now.");
        assert_eq!(a.w.find(button), Some(before), "{button}");
        a.press("OK");
        a.frames(2);
        assert!(!a.sees("It is in your library now."));
    }
}

/// A drive goes into a file from its row, without its track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ghost_is_given_away_from_the_replays() {
    let dir = Folder::new("replays");
    let medal = tmds_core::ghosts::MedalGhost {
        source: tmds_core::tracks::TrackSource::parse("sta/easy/0").expect("a race"),
        medal: tmds_core::ghosts::Medal::Silver,
    };
    let path = medal.path().expect("a path");
    let read = rom().with_views(|_, vfs| vfs.read_path(&path).expect("reads").into_owned());
    let bytes = read.expect("its files");
    let mut a = App::at_home(Box::new(Memory::default()));
    a.open(&dir.file("friend.ghost", &bytes));
    a.app.desk.notices.clear();
    a.visit("Replays");
    a.frames(2);
    a.press("From others");
    a.frames(2);
    a.says("Stadium B1");
    a.press("Save as a file");
    a.load();
    let saved = a.app.desk.ghost_saver.saved.pop().expect("a file");
    assert_eq!(saved, ("friend.ghost".to_owned(), bytes));
    a.says("Saved as friend.ghost.");
    // Its track is beside it, from above.
    let rows = a.app.ghost_rows(|_| true);
    let tracks: Vec<_> = rows.into_iter().map(|(_, track)| track).collect();
    assert!(matches!(a.app.pictures_of(&tracks)[..], [Some(_)]));
    // One of a friend's is none of one's own.
    a.press("Yours");
    a.frames(2);
    assert!(!a.sees("Save as a file"));
}
