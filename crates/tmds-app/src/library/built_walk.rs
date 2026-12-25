//! The first track of somebody who has never built one, in the whole app and with nothing but clicks and one key: a start, a curve and a finish; driven;
//! the app closed; found again (`docs/studio/track-builder.md` 6). At desktop size and on a phone.
//!
//! What is painted after each step is in `built_walk.txt`, as the difference to the step before, like the walks in `tracks/walk_tests`. The names in the
//! list of blocks are left out: some are the game's. With `TMDS_WALK_DIR` the text as it is now is written there.

use std::fmt::Write as _;

use eframe::egui::{self, Event, Key, Modifiers, pos2};

use super::*;
use crate::test_gpu::gpu;
use crate::test_ui::Patience;

struct Walk {
    a: App,
    texts: String,
    before: Vec<String>,
    is_phone: bool,
}

impl Walk {
    fn frame(&mut self, events: Vec<Event>) {
        self.a.app.host.turn_by(&self.a.w.ctx, 1.0 / 60.0);
        let app = &mut self.a.app;
        self.a.w.frame(events, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame(Vec::new()));
    }

    /// Long enough for a second click to be one of its own, and until everything is loaded.
    fn settle(&mut self) {
        self.frames(30);
        self.a.load();
    }

    fn click_at(&mut self, at: egui::Pos2) {
        let app = &mut self.a.app;
        self.a.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        // Away, so that nothing is marked, and no words come up beside it.
        self.frame(vec![Event::PointerMoved(pos2(2.0, 2.0))]);
    }

    /// Clicks on the last text that is exactly this.
    fn click(&mut self, text: &str) {
        let mut all = self.a.w.places.iter().rev();
        let at = all.find(|(t, _)| t.trim() == text).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.a.w.text));
        self.click_at(at);
    }

    fn hold(&mut self, key: Key, pressed: bool) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// Puts the block down: a click about where the road goes on, or on a phone the button.
    fn put(&mut self) {
        self.settle();
        if self.is_phone {
            return self.click("Put it here");
        }
        let [w, h] = self.a.w.size.map(|v| v as f32);
        self.click_at(pos2(334.0 + (w - 334.0) / 2.0, h / 2.0));
    }

    /// What is painted now, without the blocks to choose from and without what is another time each time.
    fn painted(&self) -> Vec<String> {
        let places = &self.a.w.places;
        let of = |text: &str| places.iter().find(|(t, _)| t.trim() == text);
        let is_ready = of("Your track is ready.").is_some();
        let list = of("All blocks").filter(|_| !is_ready).map(|(_, r)| r);
        let line = places.iter().find(|(t, _)| t.contains(" of 126"));
        // On a phone the sentence with what is still missing stands above that line, which has a button as high as a finger.
        let above = if self.is_phone { 36.0 } else { 12.0 };
        let bottom = line.map_or(f32::MAX, |(_, r)| r.top() - above);
        let is_block = |r: &egui::Rect| {
            list.is_some_and(|l| {
                let is_beside = self.is_phone || r.left() < 334.0;
                is_beside && r.top() > l.bottom() && r.top() < bottom
            })
        };
        let shown = places.iter().filter(|(_, r)| !is_block(r));
        let texts = shown.flat_map(|(t, _)| t.lines().map(|l| l.trim().to_owned()));
        let is_words = |t: &String| {
            let changes = [
                "Renderer:",
                "Last load:",
                "Your game came out of the library",
            ];
            !t.is_empty() && !changes.iter().any(|c| t.starts_with(c))
        };
        texts.filter(is_words).collect()
    }

    fn note(&mut self, what: &str) {
        let now = self.painted();
        writeln!(self.texts, "# {what}").expect("writes");
        for (sign, a, b) in [("-", &self.before, &now), ("+", &now, &self.before)] {
            let mut left = b.clone();
            for l in a {
                match left.iter().position(|x| x == l) {
                    Some(i) => drop(left.swap_remove(i)),
                    None => writeln!(self.texts, "{sign}{l}").expect("writes"),
                }
            }
        }
        self.before = now;
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&App) -> bool) {
        let patience = Patience::new();
        while !is_so(&self.a) {
            self.frames(1);
            patience.check(what);
        }
    }

    /// A track is stored by itself, a second after a change. A slow computer needs longer than that for a step, and then the line that says so came a step early: so each step waits for it.
    fn settle_and_store(&mut self) {
        self.settle();
        let is_stored = |a: &App| a.app.host.shell().session().unsaved().is_empty();
        // A phone has no room for the line.
        let is_phone = self.is_phone;
        self.until("the storing", |a| {
            is_stored(a) && (is_phone || a.w.text.contains("Stored on this device"))
        });
        self.settle();
    }

    fn step(a: &App) -> Option<i64> {
        let session = a.app.host.shell().session();
        let w = session.state().drive.wheel()?;
        w.has_begun().then(|| w.step_now())
    }
}

fn walk(size: [u32; 2], shared: &crate::test_gpu::Gpu, is_phone: bool) -> String {
    let memory = Memory::default();
    let mut a = App::on(Some(shared), size, Box::new(memory.clone()));
    a.open(&rom_path());
    a.app.desk.notices.clear();
    let mut w = Walk {
        a,
        texts: String::new(),
        before: Vec::new(),
        is_phone,
    };
    w.settle();
    if is_phone {
        // The button with the name of the open track leads to the others, and to building.
        w.click("Stadium A1");
        w.settle();
    }
    w.click("Build a track");
    w.settle();
    w.note("Build a track");
    w.put();
    w.put();
    w.settle_and_store();
    w.note("two clicks");
    w.click("Tight curve");
    w.put();
    w.put();
    w.settle_and_store();
    w.note("a curve, and another");
    w.click("Show finish blocks");
    w.settle();
    w.note("Show finish blocks");
    w.put();
    w.settle_and_store();
    w.note("a click");

    w.click("Test drive");
    w.until("the countdown", |a| Walk::step(a) >= Some(-120));
    w.note("Test drive");
    w.hold(Key::ArrowUp, true);
    w.until("the finish", |a| a.w.text.contains("Drive again"));
    w.hold(Key::ArrowUp, false);
    // The card comes slowly.
    w.frames(30);
    w.note("the gas held until the finish");
    w.click("Back to building");
    // The best time is stored as well.
    w.settle_and_store();
    w.note("Back to building");
    assert_eq!(
        w.a.app.host.shell().session().unsaved(),
        Vec::<String>::new()
    );

    // Closed right after a change.
    w.click("Undo");
    w.frames(3);
    w.click("Redo");
    w.frames(3);
    w.a.app.store_the_last();
    let Walk { a, texts, .. } = w;
    drop(a);
    let mut a = App::on(Some(shared), size, Box::new(memory));
    a.until_the_game();
    a.app.desk.notices.clear();
    let mut w = Walk {
        a,
        texts,
        before: Vec::new(),
        is_phone,
    };
    w.settle_and_store();
    w.note("the next time");
    // Out of it, and in again.
    w.click(if is_phone { "<" } else { "< Tracks" });
    w.settle();
    w.click("Your tracks (1)");
    w.settle();
    let own =
        w.a.w
            .places
            .iter()
            .find(|(t, _)| t.starts_with("My track\n"));
    let own = own.unwrap_or_else(|| panic!("it is not there:\n{}", w.a.w.text));
    writeln!(
        w.texts,
        "# out of it, in Your tracks\n+{}",
        own.0.replace('\n', "\n+")
    )
    .expect("writes");
    let at = own.1.center();
    w.click_at(at);
    w.settle();
    w.note("a click on it");
    w.texts
}

#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn the_first_track_of_somebody() {
    let Some(shared) = gpu("the_first_track_of_somebody") else {
        return;
    };
    let mut now = String::new();
    for (name, size) in [("desktop", [1280, 800]), ("phone", [390, 844])] {
        writeln!(now, "## {name}").expect("writes");
        now.push_str(&walk(size, &shared, name == "phone"));
    }
    if let Some(dir) = std::env::var_os("TMDS_WALK_DIR") {
        std::fs::write(PathBuf::from(dir).join("built_walk.txt"), &now).expect("writes");
    }
    let recorded = include_str!("built_walk.txt").replace("\r\n", "\n");
    for (n, (is, was)) in now.lines().zip(recorded.lines()).enumerate() {
        assert_eq!(is, was, "line {} of built_walk.txt", n + 1);
    }
    assert_eq!(now.lines().count(), recorded.lines().count());
}
