//! The whole app on phones and small tablets, with its menu and whatever opens over the rest. What belongs to a race alone is in `tracks/on_phone_tests.rs`.

use super::*;
use crate::phone::{self, Held, held};
use std::time::Duration;

/// With the bars of a browser and, as an installed app, without them.
const UPRIGHT: [[u32; 2]; 3] = [[360, 560], [360, 640], [430, 932]];
const LYING: [[u32; 2]; 4] = [[640, 300], [667, 320], [844, 340], [932, 430]];
/// Small tablets and phones that unfold.
const SMALL_TABLETS: [[u32; 2]; 3] = [[960, 520], [1024, 560], [884, 640]];

impl crate::test_ui::Window {
    /// Everything that can be pressed and is seen whole is as large as a finger, and nothing lies beyond the window: neither a text, nor a list or a card
    /// that has opened. What does not fit has to scroll.
    pub fn is_for_fingers(&self, when: &str) {
        self.is_large_enough(when);
        let w = self.size[0] as f32;
        let outside = self.painted.iter().filter(|r| r.right() > w + 1.0);
        assert_eq!(
            outside.count(),
            0,
            "{:?}, {when}: beyond the edge",
            self.size
        );
    }

    /// The same where a row is moved sideways, as that of the blocks in the builder.
    pub fn is_large_enough(&self, when: &str) {
        let [w, h] = self.size.map(|v| v as f32);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h)).expand(1.0);
        let layers: Vec<egui::LayerId> = self.ctx.viewport(|v| {
            for (_, all) in v.prev_pass.widgets.layers() {
                for one in all {
                    let is_whole = (one.interact_rect.size() - one.rect.size()).length() < 1.0;
                    let is_pressed = one.enabled && one.sense.senses_click();
                    let size = one.rect.size();
                    // The edge of a panel can only be pulled with a mouse.
                    let is_edge = size.x < 7.0 && size.y > 200.0;
                    if is_pressed && one.sense.is_focusable() && is_whole && !is_edge {
                        let is_large = size.min_elem() > crate::phone::FINGER - 0.5;
                        assert!(is_large, "{w} x {h}, {when}: {:?}", one.rect);
                    }
                }
            }
            // One that has closed is still there, without anything in it.
            let all = v.prev_pass.widgets.layers();
            let all = all.filter(|(_, widgets)| !widgets.is_empty());
            all.map(|(id, _)| *id).collect()
        });
        for layer in layers {
            let at = self.ctx.memory(|m| m.area_rect(layer.id));
            let fits = at.is_none_or(|r| window.contains_rect(r));
            assert!(fits, "{w} x {h}, {when}: what has opened is at {at:?}");
        }
    }
}

impl App {
    fn on_a_phone(size: [u32; 2]) -> Self {
        let mut a = Self::new(size);
        phone::has_no_mouse(&a.w.ctx);
        a.frames(3);
        a
    }

    /// Presses the last one that begins with this: what lies on top is painted last.
    fn tap(&mut self, text: &str) {
        let all = self.w.places.iter().rev();
        let mut all = all.filter(|(t, _)| t.lines().next().is_some_and(|t| t.trim() == text));
        let at = all.next().map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.frames(8);
    }

    /// Where the race is seen: the largest thing that can be dragged.
    fn picture(&self) -> egui::Rect {
        self.w.ctx.viewport(|v| {
            let all = v.prev_pass.widgets.layers().flat_map(|(_, all)| all);
            let all = all.filter(|w| w.sense.senses_drag() && w.sense.senses_click());
            let all = all.map(|w| w.interact_rect);
            all.max_by(|a, b| a.area().total_cmp(&b.area()))
                .expect("a picture")
        })
    }

    /// With the session's clock, which stands else.
    fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.app.host.turn_by(&self.w.ctx, 1.0 / 60.0);
            self.frames(1);
        }
    }

    /// How often this is to be read, whole.
    fn count(&self, text: &str) -> usize {
        let all = self.w.places.iter();
        all.filter(|(t, _)| t.trim() == text).count()
    }

    fn at_the_wheel(&mut self) {
        let patience = crate::test_ui::Patience::new();
        loop {
            self.run(1);
            let shell = self.app.host.shell();
            if shell
                .session()
                .state()
                .drive
                .wheel()
                .is_some_and(tmds_session::Wheel::has_begun)
            {
                break;
            }
            patience.check("the car");
        }
    }

    fn close_lists(&mut self) {
        egui::Popup::close_all(&self.w.ctx);
        self.frames(3);
    }
}

/// Each list that opens fits into the window, however low that is, and leads to all that is in it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_list_can_be_reached() {
    for size in UPRIGHT.into_iter().chain(LYING).chain(SMALL_TABLETS) {
        let mut a = App::on_a_phone(size);
        a.open(&rom_path());
        a.says("Your game is ready.");
        assert_ne!(held(&a.w.ctx), Held::No, "{size:?}");
        // With the message, which takes some of the height, and without it.
        for has_message in [true, false] {
            if !has_message {
                a.tap("OK");
            }
            let what = |list: &str| format!("{list}, message: {has_message}");
            a.w.is_for_fingers(&what("the race"));
            for (list, last) in [("Overview", "Above the car"), ("More", "on")] {
                a.tap(list);
                a.w.is_for_fingers(&what(list));
                a.w.scroll_until(last, |ui| {
                    eframe::App::ui(&mut a.app, ui, &mut eframe::Frame::_new_kittest());
                });
                a.close_lists();
            }
        }
        // Every place and each part of the game can be got to, by what is seen there.
        for part in [
            "Blocks",
            "Cars",
            "Pictures",
            "Sounds",
            "Texts",
            "Game files",
        ] {
            a.visit(part);
            assert_eq!(a.view(), part, "{size:?}");
        }
        for (name, page) in [
            ("Tracks", Page::Tracks),
            ("Replays", Page::Replays),
            ("Build", Page::Build),
            ("Programs and AI", Page::Ai),
            ("Library", Page::Library),
            ("Explore the game", Page::Explore),
            ("Settings", Page::Settings),
            ("Home", Page::Home),
        ] {
            a.visit(name);
            assert_eq!(a.app.desk.page, page, "{size:?}");
            if page != Page::Library {
                a.w.is_for_fingers(name);
            }
        }
    }
}

/// A phone's "back" closes what is open, one after the other, and then nothing is left that would hold somebody back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn back_closes_what_is_open() {
    for size in [UPRIGHT[1], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.frames(8);
        let ctx = a.w.ctx.clone();
        let back = |a: &mut App| {
            let did = a.app.back(&ctx, true);
            a.run(4);
            did
        };
        // Only the way out of the track is left.
        let is_bare = |a: &mut App| a.view() == "Tracks" && a.app.back_deep(&ctx) == 1;
        assert!(is_bare(&mut a), "{size:?}: nothing is open");
        // A list over the rest, on a sheet, on another page: the last one first.
        a.tap("Stadium A1");
        a.tap("Overview");
        assert!(egui::Popup::is_any_open(&ctx) && a.w.text.contains("Desert"));
        assert!(back(&mut a));
        assert!(!egui::Popup::is_any_open(&ctx) && a.w.text.contains("Desert"));
        assert!(back(&mut a));
        assert!(!a.w.text.contains("Desert") && is_bare(&mut a), "{size:?}");
        assert!(back(&mut a) && a.app.desk.page == Page::Home);
        a.tap("More");
        a.tap("Library");
        assert_eq!(a.app.back_deep(&ctx), 2);
        // The recycle bin was opened from there: one more.
        a.app.desk.page = Page::Bin;
        assert_eq!(a.app.back_deep(&ctx), 3);
        for to in [Page::Library, Page::More, Page::Home] {
            assert!(back(&mut a) && a.app.desk.page == to, "{size:?}: {to:?}");
        }
        assert!(!back(&mut a) && a.app.back_deep(&ctx) == 0);
        // A track leads back to the place where it was opened.
        a.visit("Tracks");
        a.tap("Stadium A2");
        assert!(a.view() == "Tracks" && a.app.back_deep(&ctx) == 2);
        assert!(back(&mut a) && a.app.desk.page == Page::Tracks);
        assert!(back(&mut a) && a.app.desk.page == Page::Home);
        a.opens_the_track();
        // A card.
        a.tap("More");
        a.tap("Save as video\u{2026}");
        assert!(a.w.text.contains("Save video"), "{}", a.w.text);
        assert!(back(&mut a));
        assert!(!a.w.text.contains("Save video") && is_bare(&mut a));
        // A race that runs is paused, and then one can leave.
        crate::touch::set_used(&ctx, true);
        a.tap("Drive");
        let patience = crate::test_ui::Patience::new();
        while a.app.back_deep(&ctx) == 1 {
            a.run(1);
            patience.check("the race");
        }
        assert!(back(&mut a));
        assert!(
            a.w.text.contains("Resume") && is_bare(&mut a),
            "{}",
            a.w.text
        );
        // Stop asks what becomes of the drive: "back" takes the question away.
        a.tap("Stop");
        assert!(a.w.text.contains("Leave") && back(&mut a));
        assert!(!a.w.text.contains("Leave") && is_bare(&mut a));
    }
    // With a mouse there is a button for each of these, and "back" is the browser's.
    let mut a = App::new([1280, 800]);
    a.game();
    a.frames(8);
    a.visit("Library");
    let ctx = a.w.ctx.clone();
    assert!(!a.app.back(&ctx, true));
}

/// Somebody hunts by thumbs. Behind the line nothing has to be decided and nothing is said twice, and "back" leaves the wheel, also while the car still rolls:
/// the drive is stored all the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_finish_on_a_phone() {
    for size in [UPRIGHT[0], UPRIGHT[1], LYING[0], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        let ctx = a.w.ctx.clone();
        crate::touch::set_used(&ctx, true);
        for (n, rolls_out) in [(1, false), (2, true)] {
            a.tap("Drive");
            let patience = crate::test_ui::Patience::new();
            loop {
                a.run(1);
                let shell = a.app.host.shell();
                if shell.session().state().drive.wheel().is_some() {
                    break;
                }
                patience.check("the car");
            }
            let there = {
                let shell = a.app.host.shell();
                let mut s = shell.session();
                crate::test_drive::to_the_line(&mut s, n, 0)
            };
            assert!(there);
            a.run(3);
            a.says(crate::test_drive::TIME);
            if rolls_out {
                let name = format!("Stored as Drive {n}");
                let patience = crate::test_ui::Patience::new();
                while !a.w.text.contains(&name) {
                    a.run(1);
                    patience.check("the end of the drive");
                }
                a.w.is_for_fingers("behind the finish");
                assert!(a.count("Restart") == 2 && a.w.text.contains("Watch"));
            } else {
                a.says("It is stored in a moment");
            }
            assert!(a.picture().height() > 90.0, "{size:?}: {:?}", a.picture());
            assert!(a.app.back(&ctx, true), "{size:?}: leaves the wheel");
            a.run(6);
            assert!(
                !a.w.text.contains("Watch") && a.count("OK") <= 1,
                "{}",
                a.w.text
            );
            let name = format!("Drive {n}");
            let patience = crate::test_ui::Patience::new();
            while !a
                .app
                .desk
                .library
                .index()
                .is_some_and(|i| i.items.iter().any(|i| i.name == name))
            {
                a.run(1);
                patience.check("the library has it");
            }
            // Only the way out of the track is left.
            assert_eq!(
                a.app.back_deep(&ctx),
                1,
                "{size:?}: nothing holds somebody back"
            );
        }
    }
}

/// The app's message and what became of a drive, one after the other: together they would leave nothing of the picture.
#[test]
#[ignore = "needs TMDS_ROM"]
fn one_line_at_a_time() {
    for size in UPRIGHT.into_iter().chain(LYING) {
        let mut a = App::on_a_phone(size);
        a.open(&rom_path());
        a.says("Your game is ready.");
        let call = |a: &mut App, name: &str, params: serde_json::Value| {
            let shell = a.app.host.shell();
            let done = shell
                .session()
                .call(tmds_session::Caller::Person, name, params);
            done.unwrap_or_else(|e| panic!("{name}: {e}"));
        };
        call(&mut a, "drive.start", serde_json::json!({}));
        let patience = crate::test_ui::Patience::new();
        loop {
            a.run(1);
            let shell = a.app.host.shell();
            if shell.session().state().drive.wheel().is_some() {
                break;
            }
            patience.check("the car");
        }
        call(
            &mut a,
            "drive.hold",
            serde_json::json!({ "accelerate": true }),
        );
        call(&mut a, "drive.step", serde_json::json!({ "steps": 300 }));
        call(&mut a, "drive.stop", serde_json::json!({ "keep": true }));
        a.run(60);
        // Before it is stored nobody says that it is.
        let patience = crate::test_ui::Patience::new();
        while !a.w.text.contains("Drive 1 is stored on this device")
            && !a.w.text.contains("Your game is ready")
            || !a.is_idle()
        {
            a.run(1);
            patience.check("what became of the drive");
        }
        a.run(4);
        let mut said = 0;
        while a.count("OK") > 0 {
            assert_eq!(a.count("OK"), 1, "{size:?}:\n{}", a.w.text);
            assert!(
                a.picture().height() > 90.0,
                "{size:?}, {said}: {:?}",
                a.picture()
            );
            a.w.is_for_fingers("a line");
            let is_games = a.w.text.contains("Your game is ready");
            assert_ne!(
                is_games,
                a.w.text.contains("Drive 1 is stored on this device")
            );
            a.tap("OK");
            a.run(4);
            said += 1;
        }
        assert!(said >= 2, "{size:?}: {said}");
    }
}

/// Which message comes first where only one has room: a question, what did not work, what is not stored, and then the newest.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_matters_most_comes_first() {
    for size in [UPRIGHT[1], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        a.app.desk.notices.clear();
        let is_first = |a: &App, text: &str| {
            let all = [
                "It worked.",
                "It worked, too.",
                "It did not.",
                "is not stored",
            ];
            let shown: Vec<&str> = all.into_iter().filter(|t| a.w.text.contains(t)).collect();
            assert_eq!(shown, [text], "{size:?}:\n{}", a.w.text);
        };
        a.app.notice("It did not.".into(), true, None);
        a.app.notice("It worked.".into(), false, None);
        a.app.notice("It worked, too.".into(), false, None);
        a.run(3);
        is_first(&a, "It did not.");
        a.says("1 of 3");
        // Somebody adds a file. Only what they have seen goes.
        a.app.clear_notices();
        a.run(3);
        is_first(&a, "It worked, too.");
        a.says("1 of 2");
        // A finished drive that is stored nowhere, and that the view tells of.
        a.app.host.studio().want_finished_stored(false);
        crate::touch::set_used(&a.w.ctx, true);
        a.tap("Drive");
        a.at_the_wheel();
        assert!(
            !a.app.host.shell().session().state().is_on_the_way(),
            "nothing is lost yet"
        );
        let is_there = {
            let shell = a.app.host.shell();
            let mut s = shell.session();
            crate::test_drive::to_the_line(&mut s, 1, 0)
        };
        assert!(is_there);
        let shell_asks = |a: &App| {
            let shell = a.app.host.shell();
            let s = shell.session();
            s.has_unsaved() || s.state().is_on_the_way()
        };
        assert!(shell_asks(&a), "behind the line");
        for _ in 0..400 {
            a.run(1);
            assert!(shell_asks(&a), "while it rolls out");
        }
        a.tap("Leave");
        a.run(4);
        is_first(&a, "is not stored");
        a.tap("OK");
        a.run(4);
        is_first(&a, "It worked, too.");
    }
}

/// Building: each button is what it says and nothing lies over it, there is a picture to build in, and "back" leads out step by step.
#[test]
#[ignore = "needs TMDS_ROM"]
fn building_on_a_phone() {
    const TABLET: [u32; 2] = [820, 1180];
    for size in [
        UPRIGHT[0],
        UPRIGHT[1],
        LYING[0],
        LYING[2],
        SMALL_TABLETS[0],
        TABLET,
    ] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        let ctx = a.w.ctx.clone();
        crate::touch::set_used(&ctx, true);
        // From the list, which is open below the builder then. A tablet has it beside the track from the beginning.
        if !a.w.text.contains("Build a track") {
            a.tap("Stadium A1");
        }
        let below = a.app.back_deep(&ctx);
        // The list, and the way out of the track.
        assert_eq!(below, 2, "{size:?}");
        a.tap("Build a track");
        a.run(40);
        assert_eq!(a.app.back_deep(&ctx), below + 1, "{size:?}");
        a.w.is_large_enough("building");
        let is_building = |a: &App| a.w.text.contains("Fits here");
        assert!(is_building(&a), "{size:?}:\n{}", a.w.text);
        assert!(a.picture().height() > 90.0, "{size:?}: {:?}", a.picture());
        // The arrow beside *Sound* has lain over it.
        a.tap("More");
        a.says("Make a copy");
        assert!(!a.w.text.contains("What you hear and see"), "{size:?}");
        assert!(a.app.back(&ctx, true));
        a.run(4);
        assert!(!a.w.text.contains("Make a copy") && is_building(&a));
        a.tap("View");
        a.says("Show all of it");
        a.w.is_large_enough("what the camera does");
        assert!(a.app.back(&ctx, true));
        a.run(30);
        a.tap("Put it here");
        a.run(30);
        // A drive to try it, and back to building: nothing counts there, so nothing is asked.
        a.tap("Test drive");
        a.at_the_wheel();
        a.run(4);
        assert!(!is_building(&a));
        // Whoever goes back twice quickly is not away from the page: each step has its entry.
        assert_eq!(a.app.back_deep(&ctx), below + 2, "{size:?}");
        assert!(a.app.back(&ctx, true));
        a.run(10);
        assert!(is_building(&a), "{size:?}: back at building\n{}", a.w.text);
        assert_eq!(a.app.back_deep(&ctx), below + 1, "{size:?}");
        assert!(a.app.back(&ctx, true));
        a.run(10);
        assert_eq!(a.app.back_deep(&ctx), below, "{size:?}");
        assert!(
            !is_building(&a) && a.view() == "Tracks",
            "{size:?}\n{}",
            a.w.text
        );
    }
}

/// Out of the block editor "back" leads step by step as well, and each step has its entry: out of the test drive, off the grounds, to where somebody came from.
#[test]
#[ignore = "needs TMDS_ROM"]
fn changing_a_block_on_a_phone() {
    for size in [UPRIGHT[1], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        let ctx = a.w.ctx.clone();
        crate::touch::set_used(&ctx, true);
        a.visit("Blocks");
        let blocks = a.app.mode.expect("a view");
        a.app.source_views[blocks]
            .select("sta/0x02")
            .expect("a block");
        a.run(10);
        a.tap("Change this block");
        a.run(20);
        assert_eq!(a.view(), "Tracks", "{size:?}");
        // Out of the editor, and then as many steps as from the blocks.
        let around = a.app.back_deep(&ctx) - 1;
        a.w.is_large_enough("a block in the editor");
        a.tap("Ground");
        a.run(4);
        a.w.is_large_enough("its grounds");
        assert!(a.picture().height() > 90.0, "{size:?}: {:?}", a.picture());
        assert_eq!(a.app.back_deep(&ctx), 2 + around, "{size:?}");
        a.tap("Test drive");
        a.at_the_wheel();
        a.run(4);
        // All of it, or nobody knows that the car waits for them.
        let how = "At full speed: steer, accelerate or brake, and it is yours";
        assert!(a.w.find(how).is_some(), "{size:?}: cut off\n{}", a.w.text);
        for left in [2, 1, 0] {
            assert_eq!(a.app.back_deep(&ctx), left + 1 + around, "{size:?}");
            assert!(a.app.back(&ctx, true));
            a.run(10);
        }
        assert_eq!(a.app.back_deep(&ctx), around, "{size:?}");
        assert_eq!(a.view(), "Blocks", "{size:?}");
        // From a page of the library it goes on through that.
        a.tap("Change this block");
        a.run(20);
        a.app.block_from = Some((CameFrom::Page(Page::Library), true));
        a.app.desk.by_more = false;
        assert_eq!(a.app.back_deep(&ctx), 2, "{size:?}");
        assert!(a.app.back(&ctx, true));
        a.run(10);
        assert!(a.app.desk.page == Page::Library && a.app.back_deep(&ctx) == 1);
    }
}

/// *Gas by itself* is off until somebody switches it on, with the reason beside the switch. Then there is no pedal for it, and the next time it is as it was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_switch_for_the_gas() {
    const WHY: &str = "Off at first: it is easier, but slower, because fast drives let go of the gas again and again.";
    for size in [UPRIGHT[0], UPRIGHT[2], LYING[0], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        let ctx = a.w.ctx.clone();
        crate::touch::set_used(&ctx, true);
        let told = |a: &mut App| {
            let mut s = crate::stays::Stays::default();
            a.app.source_views[0].choices(&mut s);
            s.told
        };
        assert!(!told(&mut a).contains_key("tracks.gas_by_itself"));
        a.tap("Drive");
        a.at_the_wheel();
        a.run(2);
        assert_eq!((a.count("Gas"), a.count("Brake")), (1, 1), "{size:?}");
        {
            let shell = a.app.host.shell();
            let away = serde_json::json!({ "keep": false });
            let mut s = shell.session();
            s.call(tmds_session::Caller::Person, "drive.stop", away)
                .expect("stopped");
        }
        a.run(4);
        a.tap("More");
        a.w.is_for_fingers("the switch");
        for text in ["Gas by itself", WHY] {
            a.w.scroll_until(text, |ui| {
                eframe::App::ui(&mut a.app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        a.says(WHY);
        a.tap("Gas by itself");
        a.close_lists();
        let stored = told(&mut a);
        assert_eq!(stored.get("tracks.gas_by_itself"), Some(&true.into()));
        a.tap("Drive");
        a.at_the_wheel();
        a.run(2);
        assert_eq!((a.count("Gas"), a.count("Brake")), (0, 2), "{size:?}");
        // Another visit.
        let mut b = App::on_a_phone(size);
        b.game();
        assert!(!told(&mut b).contains_key("tracks.gas_by_itself"));
        let new = stored.into_iter().map(|(k, v)| (k, Some(v))).collect();
        b.app.source_views[0].choices(&mut crate::stays::Stays::take(&new));
        assert!(told(&mut b).contains_key("tracks.gas_by_itself"));
    }
}

/// Where nothing moves no picture is painted, which keeps a phone cool; and between two steps of a race there is none on phones, however many their screen has.
/// With a mouse there is one whenever the screen has one, as before.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_is_painted_while_nothing_moves() {
    let next = |a: &mut App, seconds: f64| {
        a.app.host.turn_by(&a.w.ctx, seconds);
        let app = &mut a.app;
        a.w.frame(Vec::new(), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        })
    };
    let call = |a: &App, name: &str, params: serde_json::Value| {
        let shell = a.app.host.shell();
        let done = shell
            .session()
            .call(tmds_session::Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    for size in [UPRIGHT[0], LYING[2], [1280, 800]] {
        let is_phone = size[0] < 1000;
        let mut a = App::new(size);
        if is_phone {
            phone::has_no_mouse(&a.w.ctx);
        }
        a.game();
        a.run(60);
        let rests = |a: &mut App, what: &str| {
            a.run(30);
            for _ in 0..10 {
                let rest = next(a, 1.0 / 60.0);
                assert!(rest > Duration::from_secs(1), "{size:?} {what}: {rest:?}");
            }
        };
        rests(&mut a, "the whole track");
        // A screen with 120 pictures a second.
        let runs = |a: &mut App, what: &str| {
            let all: Vec<_> = (0..240).map(|_| next(a, 1.0 / 120.0)).collect();
            let rested = all.iter().filter(|r| !r.is_zero()).count();
            let longest = all.iter().max().expect("some");
            assert!(*longest < Duration::from_millis(17), "{what}: {longest:?}");
            let is_right = if is_phone { rested > 200 } else { rested == 0 };
            assert!(is_right, "{size:?} {what}: {rested}");
        };
        call(&a, "playback.play", serde_json::json!({}));
        a.run(10);
        runs(&mut a, "a race that somebody watches");
        call(&a, "playback.pause", serde_json::json!({}));
        rests(&mut a, "one that stands");
        if !is_phone {
            // The card with the keys comes first.
            continue;
        }
        crate::touch::set_used(&a.w.ctx, true);
        call(&a, "drive.start", serde_json::json!({}));
        a.at_the_wheel();
        a.run(10);
        runs(&mut a, "a drive");
        call(&a, "drive.pause", serde_json::json!({}));
        rests(&mut a, "a drive that waits");
        call(&a, "drive.resume", serde_json::json!({}));
        assert!(
            next(&mut a, 1.0 / 60.0) < Duration::from_millis(17),
            "at once"
        );
        call(&a, "drive.stop", serde_json::json!({ "keep": false }));
        rests(&mut a, "after the drive");
    }
}

/// On its side a line of its own for a new version would take a third of the picture: there it is in the menu.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_new_version_on_a_phone() {
    for size in [UPRIGHT[0], LYING[0], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        let before = a.picture().height();
        let site = crate::site::Site {
            news: News::Ready,
            ..Default::default()
        };
        crate::site::tell(&a.w.ctx, site);
        a.run(4);
        a.says("ew version");
        a.w.is_for_fingers("a new version");
        let window =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let reload = a.w.find("Reload").expect("the way to it");
        assert!(window.contains_rect(reload), "{size:?}: {reload:?}");
        let now = a.picture().height();
        assert!(
            now > 90.0 && (size[0] < 560 || now == before),
            "{size:?}: {before} {now}"
        );
    }
}

/// The card for a 3D model, and the page of one that was opened: both fit, and "back" leaves them.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_3d_model_on_a_phone() {
    let dir = Folder::new("model-on-a-phone");
    let glb = dir.file("mine.glb", &crate::model_view::made_up_glb());
    for size in [UPRIGHT[0], LYING[0], LYING[2]] {
        let mut a = App::on_a_phone(size);
        a.game();
        a.run(8);
        let ctx = a.w.ctx.clone();
        a.tap("Details");
        a.tap("Track");
        for text in ["More options", "Save as 3D model\u{2026}"] {
            // In the sheet, below its tabs.
            let tab = a.w.ghosts_tab().expect("the tabs").1.center();
            a.w.scroll_at(tab + egui::vec2(0.0, 90.0), text, |ui| {
                eframe::App::ui(&mut a.app, ui, &mut eframe::Frame::_new_kittest());
            });
            a.tap(text);
        }
        a.says("Light as in the game");
        a.w.is_for_fingers("the card for a 3D model");
        let window =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let close = a.w.places.iter().rev().find(|(t, _)| t == "Close");
        assert!(
            close.is_some_and(|(_, r)| window.contains_rect(*r)),
            "{size:?}: {close:?}"
        );
        assert!(a.app.back(&ctx, true));
        a.run(3);
        // The sheet below it is still there.
        assert!(!a.w.text.contains("Light as in the game") && a.count("Close") == 1);
        assert!(a.app.back(&ctx, true));
        a.run(3);
        assert_eq!(a.app.back_deep(&ctx), 1);

        a.open(&glb);
        assert!(a.app.desk.page == Page::Single);
        a.says("    Stadium A1");
        assert!(a.app.back(&ctx, true));
        a.run(3);
        assert_eq!(a.view(), "Tracks");
        a.open(&glb);
        a.goes_back("Stadium A1");
        assert_eq!(a.view(), "Tracks");
    }
}

/// Somebody edits and turns the phone: what they have done is still there when it is upright again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn turning_the_phone_loses_no_edit() {
    let mut a = App::on_a_phone(UPRIGHT[2]);
    a.game();
    a.frames(8);
    let call = |a: &mut App, name: &str, params: serde_json::Value| {
        let mut session = a.app.host.shell().session();
        let done = session.call(tmds_session::Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let patience = crate::test_ui::Patience::new();
    let at_the_wheel = |a: &App| {
        let shell = a.app.host.shell();
        let s = shell.session();
        s.state().drive.wheel().is_some()
    };
    call(&mut a, "drive.start", serde_json::json!({}));
    while !at_the_wheel(&a) {
        a.run(1);
        patience.check("the car");
    }
    call(
        &mut a,
        "drive.hold",
        serde_json::json!({ "accelerate": true }),
    );
    call(&mut a, "drive.step", serde_json::json!({ "steps": 300 }));
    call(&mut a, "drive.stop", serde_json::json!({ "keep": true }));
    a.run(60);
    // What became of the drive is said above the bar. Also where there is least room, all of it can be pressed.
    for size in [UPRIGHT[0], LYING[0], LYING[1], UPRIGHT[2]] {
        a.w.size = size;
        a.run(6);
        a.w.is_for_fingers("a drive is kept");
        for said in ["Drive 1 is ", "Watch", "Save as a file", "Drive again"] {
            assert!(a.w.text.contains(said), "{size:?}: {said}\n{}", a.w.text);
        }
        let picture = a.picture();
        assert!(picture.height() > 90.0, "{size:?}: {picture:?}");
    }
    call(
        &mut a,
        "runs.add",
        serde_json::json!({ "of": "g1", "open": true }),
    );
    // The gas is let go for a while.
    let edit = serde_json::json!({ "run": "g2", "from_step": 50, "to_step": 90, "buttons": ["accelerate"], "presses": [] });
    call(&mut a, "runs.set_presses", edit);
    a.run(60);
    assert!(a.w.text.contains("New variant"), "{}", a.w.text);
    let upright = a.w.text.clone();
    let revision = |a: &App| {
        let shell = a.app.host.shell();
        let s = shell.session();
        s.state().revision
    };
    let before = revision(&a);
    a.w.size = LYING[1];
    a.frames(6);
    a.says("Turn the phone upright to edit.");
    assert!(!a.w.text.contains("New variant"));
    a.w.is_for_fingers("turned while editing");
    a.w.size = UPRIGHT[2];
    a.frames(6);
    assert!(a.w.text.contains("New variant"), "{}", a.w.text);
    assert_eq!((revision(&a), a.w.text == upright), (before, true));
    // Some small tablets have the height for it on their side, with a picture above it.
    a.w.size = SMALL_TABLETS[2];
    a.run(6);
    let below = a.w.find("New variant").expect("the editor");
    assert!(below.top() > 200.0, "{below:?}");
    a.tap("Close");
    a.run(6);
    a.w.is_for_fingers("a way to the editor");
    a.tap("Edit");
    a.run(6);
    assert!(a.w.text.contains("New variant"), "{}", a.w.text);
    // And *Close* closes it.
    a.w.size = LYING[1];
    a.frames(6);
    a.tap("Close");
    assert!(!a.w.text.contains("Turn the phone") && a.w.text.contains("Drive"));
}

/// A slow device takes long between two pictures. A tap that begins before such a gap and ends after it is still a tap.
#[test]
fn a_tap_counts_however_slow_it_is() {
    let mut a = App::new([1280, 800]);
    let patience = crate::test_ui::Patience::new();
    let at = loop {
        a.frames(1);
        if let Some(at) = a.w.find("Keep my game, saves, drives and settings") {
            break at.center();
        }
        patience.check("the box");
    };
    assert!(a.app.desk.library.keeps());
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let app = &mut a.app;
    let mut ui = |ui: &mut egui::Ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
    };
    a.w.frame(vec![egui::Event::PointerMoved(at)], &mut ui);
    a.w.frame(vec![button(true)], &mut ui);
    a.w.seconds = 3.0;
    a.w.frame(vec![button(false)], &mut ui);
    a.w.seconds = 1.0 / 60.0;
    a.frames(2);
    assert!(!a.app.desk.library.keeps(), "the tap was lost");
}
