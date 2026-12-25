//! The way to a race on phones of many sizes, with the game but without a graphics card: how much is left for the picture, that everything can be hit by a
//! finger, and that a list never takes all of the picture.

use eframe::egui::{self, Rect, vec2};

use super::TracksView;
use super::ghost_tests::rom_view;
use crate::phone::{Held, held};
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

/// With the bars of a browser and, as an installed app, without them.
const UPRIGHT: [[u32; 2]; 4] = [[360, 560], [360, 640], [390, 664], [430, 932]];
const LYING: [[u32; 2]; 4] = [[640, 300], [667, 320], [844, 340], [932, 430]];
/// How wide the app's menu is there. Upright the same ways are in the app's row at the top.
const MENU: f32 = 112.0;

struct Phone {
    w: Window,
    v: TracksView,
}

fn draw(v: &mut TracksView, ui: &mut egui::Ui) {
    if held(ui.ctx()) == Held::Lying {
        let menu = egui::Panel::left("menu").exact_size(MENU).resizable(false);
        menu.show(ui, |ui| {
            ui.with_layout(
                egui::Layout::top_down_justified(egui::Align::Center),
                |ui| v.beside(ui),
            );
        });
    } else if held(ui.ctx()) == Held::Upright {
        egui::Panel::top("head").show(ui, |ui| ui.horizontal(|ui| v.beside(ui)));
    }
    v.ui(ui);
}

impl Phone {
    fn new(size: [u32; 2]) -> Self {
        let w = Window::new(None, size);
        if size[0] < 1000 {
            crate::phone::has_no_mouse(&w.ctx);
        }
        let mut v = rom_view(&w);
        v.select("sta/practice/0").expect("a race");
        let mut p = Self { w, v };
        p.settle();
        p
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let v = &mut self.v;
            self.w.frame(Vec::new(), |ui| draw(v, ui));
        }
    }

    /// Until the track and its ghosts are there: how much of them is loaded in a frame depends on how much time it has.
    fn settle(&mut self) {
        self.frames(8);
        let patience = Patience::new();
        loop {
            let studio = self.w.host.studio();
            let is_there = studio.read().race.is_none() || studio.read().is_ready();
            if is_there && self.v.screen.picture.loading.is_none() {
                break;
            }
            self.frames(1);
            patience.check("the track");
        }
        self.frames(2);
    }

    fn press(&mut self, text: &str) {
        let at = self.w.places.iter().rev();
        let at = at.filter(|(t, _)| t.lines().next().is_some_and(|t| t.trim() == text));
        let at = at.map(|(_, r)| r.center()).next();
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        let v = &mut self.v;
        self.w.click_at(at, |ui| draw(v, ui));
        self.settle();
    }

    fn press_ghosts(&mut self) {
        let (name, _) = self.w.ghosts_tab().expect("the tabs");
        self.press(name.trim());
    }

    fn picture(&self) -> Rect {
        let id = self.v.view_id.expect("a picture");
        self.w.ctx.viewport(|v| {
            let place = v.prev_pass.widgets.get(id).map(|w| w.rect);
            place.expect("it is there")
        })
    }

    fn is_for_fingers(&self, when: &str) {
        self.w.is_for_fingers(when);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn from_the_list_to_the_race() {
    for size in UPRIGHT.into_iter().chain(LYING) {
        let mut p = Phone::new(size);
        let [w, h] = size.map(|v| v as f32);
        let is_lying = held(&p.w.ctx) == Held::Lying;
        assert_eq!(is_lying, w > h, "{size:?}");
        // The picture has most of it, and on its side almost all of the height.
        let alone = p.picture();
        let least = if is_lying { h - 110.0 } else { h * 0.4 };
        assert!(alone.height() > least, "{size:?}: {alone:?}");
        assert!(alone.width() > if is_lying { w * 0.5 } else { w - 40.0 });
        for said in ["Play", "Drive", "Stadium A1", "Details", "More"] {
            assert!(p.w.text.contains(said), "{size:?}: {said}: {}", p.w.text);
        }
        p.is_for_fingers("a race");

        // Nothing moves when it plays: what is pressed twice is still there.
        let drive = p.w.find("Drive");
        p.press("Play");
        p.is_for_fingers("playing");
        assert!(p.w.text.contains("Pause") && p.w.text.contains("More"));
        assert_eq!(p.w.find("Drive"), drive, "{size:?}");
        p.press("Pause");

        p.press("Stadium A1");
        p.is_for_fingers("the list");
        let beside = p.picture();
        assert!(
            beside.height() > 130.0 && beside.width() > 140.0,
            "{size:?}: {beside:?}"
        );
        // Another one is chosen, and its race is there.
        p.press("Stadium A2");
        assert_eq!(p.picture(), alone, "{size:?}");
        assert!(p.w.text.contains("Stadium A2") && p.w.text.contains("Drive"));

        p.press("Details");
        p.is_for_fingers("the details");
        p.press_ghosts();
        p.is_for_fingers("the ghosts");
        assert!(p.picture().height() > 130.0, "{size:?}");
        p.press("Details");
        assert_eq!(p.picture(), alone, "{size:?}");
        p.press("More");
        p.is_for_fingers("more");
        assert_eq!(p.w.problems, Vec::<String>::new());
    }
}

/// The page is called by its longer name wherever that fits, and by the shorter one elsewhere: the buttons above it stay in one row. Neither takes anything from the picture,
/// nor do the links to the guide, which are on other pages.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_name_of_the_ghosts_page_fits() {
    let small = [[320, 568], [1024, 560], [1024, 1366], [1280, 800]];
    let mut long = Vec::new();
    for size in UPRIGHT.into_iter().chain(LYING).chain(small) {
        let mut p = Phone::new(size);
        if p.w.ghosts_tab().is_none() {
            p.press("Details");
        }
        let (name, at) = p.w.ghosts_tab().expect("the tabs");
        let row = |p: &Phone, text: &str| {
            let mut all = p.w.places.iter().rev();
            all.find(|(t, _)| t.trim() == text).map(|(_, r)| *r)
        };
        let track = row(&p, "Track").expect("the other page");
        assert!((track.center().y - at.center().y).abs() < 2.0, "{size:?}");
        assert!(at.right() < size[0] as f32, "{size:?}: {at:?}");
        if held(&p.w.ctx) != Held::No {
            let close = row(&p, "Close").expect("the way out");
            assert!((close.center().y - at.center().y).abs() < 2.0, "{size:?}");
            assert!(close.right() < size[0] as f32, "{size:?}: {close:?}");
            p.is_for_fingers("the tabs");
        }
        if name.contains("and lines") {
            long.push(size);
        }
        assert!(!p.w.text.contains("How to use it"));
        let before = p.picture();
        p.press_ghosts();
        assert_eq!(p.picture(), before, "{size:?}");
        // Where there is room for the lab its button is on this page, further down in a low window.
        if p.v.lab.has_room() {
            let below = at.center() + vec2(0.0, 90.0);
            let v = &mut p.v;
            p.w.scroll_at(below, "Physics", |ui| draw(v, ui));
        } else {
            assert!(!p.w.text.contains("Physics"), "{size:?}");
        }
    }
    println!("the longer name: {long:?}");
    for size in [[390, 664], [1024, 1366], [1280, 800]] {
        assert!(long.contains(&size), "{size:?} has room for it");
    }
}

/// The list of the ghosts and what can be done with one are one page, which moves as a whole: in a low window nothing is out of reach.
#[test]
#[ignore = "needs TMDS_ROM"]
fn all_of_the_ghosts_page_can_be_reached() {
    for size in UPRIGHT.into_iter().chain(LYING) {
        let mut p = Phone::new(size);
        let copy = serde_json::json!({ "ghosts": ["gold", "silver", "bronze"] });
        let done = p.w.host.shell().session();
        let mut session = done;
        let caller = tmds_session::Caller::Person;
        session
            .call(caller, "ghosts.duplicate", copy)
            .expect("copies");
        drop(session);
        p.settle();
        p.press("Details");
        p.press_ghosts();
        p.is_for_fingers("six ghosts");
        assert!(p.picture().height() > 130.0, "{size:?}: {:?}", p.picture());
        let [w, h] = size.map(|v| v as f32);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..40 {
            seen.extend(p.w.places.iter().map(|(t, _)| t.clone()));
            let down = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -40.0),
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            };
            let at = egui::Event::PointerMoved(egui::pos2(w - 60.0, h - 40.0));
            let v = &mut p.v;
            p.w.frame(vec![at, down], |ui| draw(v, ui));
            p.settle();
        }
        for said in [
            "Gold",
            "Bronze, copy",
            "Lines, cars and times",
            "Detailed cars",
            "As a table",
        ] {
            assert!(seen.contains(said), "{size:?}: {said}\n{seen:?}");
        }
        p.is_for_fingers("at the end");
    }
}

/// Turned with a list open, and in a window that becomes large: nothing is lost, and a large one is as it always was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_phone_is_turned() {
    let mut p = Phone::new(UPRIGHT[2]);
    p.press("Stadium A1");
    p.w.size = LYING[2];
    p.settle();
    assert!(p.w.find("Desert").is_some(), "the list is still open");
    p.press("Stadium A1");
    assert!(p.w.find("Desert").is_none());
    p.w.size = [1280, 800];
    p.settle();
    let usual = |p: &Phone| {
        let texts = p.w.places.iter().map(|(t, r)| (t.clone(), *r));
        texts.collect::<Vec<_>>()
    };
    let mut other = Phone::new([1280, 800]);
    // As the first one: no window makes a mouse.
    crate::phone::has_no_mouse(&other.w.ctx);
    other.settle();
    for (a, b) in usual(&p).iter().zip(&usual(&other)) {
        assert_eq!(a, b);
    }
    assert_eq!(usual(&p).len(), usual(&other).len());
    // And small again: what was open where there was room is closed.
    p.w.size = UPRIGHT[2];
    p.settle();
    assert!(p.w.find("Desert").is_none() && p.w.text.contains("Drive"));
}

/// It has room for all that a desktop has, but nobody has a mouse there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_tablet_has_large_buttons() {
    for size in [[820, 1180], [1180, 820]] {
        let mut p = Phone::new(size);
        crate::phone::has_no_mouse(&p.w.ctx);
        p.settle();
        assert_eq!(held(&p.w.ctx), Held::No);
        p.is_for_fingers("a race");
        assert!(!p.w.text.contains("right-drag"), "{}", p.w.text);
    }
}
