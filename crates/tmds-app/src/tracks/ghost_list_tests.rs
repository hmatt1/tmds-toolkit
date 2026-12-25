//! The list of ghosts through the real UI: clicks, keys, one undo step for many, the table, five hundred of them; and what all of it costs on a
//! real track (ignored by default).

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};
use serde_json::{Value as Json, json};
use tmds_core::ghosts::Medal;
use tmds_session::{Caller, GhostKey, Whose, made_up};

use super::TracksView;
use super::camera::Mode;
use super::ghost_list::id;
use super::ghost_tests::{rom_view, view};
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

struct Desk {
    w: Window,
    v: TracksView,
}

fn ui(v: &mut TracksView, ui: &mut egui::Ui) {
    v.screen.load(super::LOAD_BUDGET);
    egui::Panel::right("details")
        .exact_size(300.0)
        .show(ui, |ui| v.ghosts_page(ui));
    v.ghost_frame(ui);
    v.viewport(ui);
}

impl Desk {
    fn new(own: u32) -> Self {
        let w = Window::new(None, [1280, 1400]);
        // A field that is typed in asks for a new picture forever.
        w.ctx
            .all_styles_mut(|s| s.visuals.text_cursor.blink = false);
        let v = view(&w);
        if own > 0 {
            made_up::open_crowd(&mut w.host.shell().session(), own);
        }
        let mut d = Self { w, v };
        d.rest();
        d
    }

    fn frame(&mut self, events: Vec<Event>) -> Duration {
        let v = &mut self.v;
        self.w.frame(events, |u| ui(v, u))
    }

    fn rest(&mut self) {
        let patience = Patience::new();
        let mut calm = 0;
        while calm < 4 {
            let rests = self.frame(Vec::new()) == Duration::MAX;
            calm = if rests { calm + 1 } else { 0 };
            patience.check("rest");
        }
        assert_eq!(self.w.problems, Vec::<String>::new());
    }

    fn click_at(&mut self, pos: Pos2, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Event::ModifiersChanged(modifiers)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            }]);
        }
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        self.frame(vec![Event::PointerMoved(egui::pos2(300.0, 2.0))]);
        self.rest();
    }

    fn click(&mut self, text: &str) {
        let mut all = self.w.places.iter();
        let at = all.find(|(t, _)| t.trim() == text).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text} to click on:\n{}", self.w.text));
        self.click_at(at, Modifiers::NONE);
    }

    fn place(&self, what: &str, n: u32) -> Pos2 {
        let r = self.w.ctx.read_response(id(what, GhostKey::Number(n)));
        r.unwrap_or_else(|| panic!("no {what} of g{n}"))
            .rect
            .center()
    }

    fn row(&mut self, n: u32, modifiers: Modifiers) {
        let at = self.place("row", n);
        self.click_at(at, modifiers);
    }

    fn call(&self, name: &str, params: Json) -> Json {
        let r = self
            .w
            .host
            .shell()
            .session()
            .call(Caller::Person, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn selected(&self) -> Vec<String> {
        let s = self.v.playback.state();
        s.stage.selected.iter().map(|k| k.to_string()).collect()
    }

    fn steps(&self) -> usize {
        self.w.host.shell().session().history().len()
    }

    fn says(&self, text: &str) {
        assert!(
            self.w.text.contains(text),
            "no {text:?} in\n{}",
            self.w.text
        );
    }

    /// The names in the list, from the top.
    fn names(&self) -> Vec<String> {
        let list = self.v.playback.list();
        let mut rows: Vec<(f32, String)> = list
            .into_iter()
            .filter_map(|k| {
                let r = self.w.ctx.read_response(id("row", k))?.rect;
                Some((r.top(), k.to_string()))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|r| r.1).collect()
    }

    fn offsets(&self) -> Vec<i32> {
        let s = self.v.playback.state();
        (1..=5).map(|n| s.doc.offset(Whose::Own(n))).collect()
    }
}

/// The tries of a training: one row above the ghosts, and a card with all that can be done with them. Undo knows nothing of it.
#[test]
fn a_training_is_one_row() {
    use tmds_session::CrowdBy;
    let mut d = Desk::new(0);
    let pack = made_up::pack(&made_up::ground(), 130);
    let opened =
        d.w.host
            .shell()
            .session()
            .open_crowd("Night run", pack.into());
    assert_eq!(opened, Ok(1));
    d.rest();
    let crowd = |d: &Desk| d.v.playback.state().crowds()[0].clone();
    // One in ten is not what the pack says of it.
    d.says("Night run");
    d.says("117 of 130");
    d.says("training, ");
    assert_eq!(
        d.v.playback.list().len(),
        3,
        "they are no ghosts of the list"
    );
    let steps = d.steps();
    d.click("Night run");
    d.says("117 of 130 tries are shown. 13 tries did not come out as in the training, and are left out.");
    d.says("Best to worst");
    d.click("Best to worst");
    d.click("Early to late");
    assert_eq!(crowd(&d).look().by, CrowdBy::Training);
    d.says("first");
    d.click("Driven lines");
    assert!(crowd(&d).look().lines);
    d.click("100");
    assert_eq!(crowd(&d).most(), 100);
    d.click("All 130");
    assert_eq!(crowd(&d).count().shown, 117);
    // The best one becomes a ghost like any other.
    d.says("The best tries");
    let best = crowd(&d).best(1)[0].number;
    d.says(&format!("(try {best})"));
    d.click("Keep this one");
    assert_eq!(d.v.playback.list().len(), 4);
    d.says(&format!("Night run, try {best}"));
    assert_eq!(d.steps(), steps + 1, "only that is a step");
    // Off and on again, and away.
    let switch = egui::Id::unique(("tracks_crowd", 1_u32));
    let at =
        d.w.ctx
            .read_response(switch)
            .expect("a switch")
            .rect
            .center();
    d.click_at(at, Modifiers::NONE);
    assert!(!crowd(&d).on);
    d.says("0 of 130");
    d.says("training, switched off");
    d.click("Take it off this track");
    assert!(d.v.playback.state().crowds().is_empty());
    assert!(!d.w.text.contains("(try "), "its card is gone");
}

/// With the medals alone there is a name, a time and a switch for each, and nothing that has to be understood first.
#[test]
fn it_begins_simply() {
    let mut d = Desk::new(0);
    for text in ["Gold", "Silver", "Bronze", "Show", "Follow", "Click a name"] {
        d.says(text);
    }
    for text in [
        "Find and sort",
        "Select several",
        "Paint",
        "As a table",
        "Tags",
        "Lock",
    ] {
        assert!(!d.w.text.contains(text), "{text}:\n{}", d.w.text);
    }
    let medal = |d: &Desk, what: &str, m: Medal| {
        let r = d.w.ctx.read_response(id(what, m.into())).expect("a row");
        r.rect.center()
    };
    d.click_at(medal(&d, "shown", Medal::Silver), Modifiers::NONE);
    assert!(d.v.playback.is_on(Medal::Silver));
    d.click_at(medal(&d, "followed", Medal::Bronze), Modifiers::NONE);
    let followed = d.v.playback.focus().map(|f| f.0);
    assert_eq!(followed, Some(Medal::Bronze.into()));
    assert!(
        d.v.playback.is_on(Medal::Bronze),
        "whoever is followed is shown"
    );
    // A medal can be painted, too.
    d.click_at(medal(&d, "row", Medal::Gold), Modifiers::NONE);
    d.says("Looks");
    assert!(!d.w.text.contains("Remove"), "{}", d.w.text);
}

/// A list that is sorted as the last time says so: what it is sorted by is unfolded. What somebody had looked for is not there again.
#[test]
fn a_kept_order_is_seen() {
    use crate::stays::Stays;
    let mut d = Desk::new(4);
    let told = |d: &mut Desk| {
        let mut s = Stays::default();
        d.v.list.choices(&mut s);
        s.told
    };
    assert!(told(&mut d).is_empty());
    let new = [("tracks.ghost_sort".to_owned(), Some(json!("time")))].into();
    d.v.list.choices(&mut Stays::take(&new));
    d.rest();
    d.says("Own order");
    assert_eq!(told(&mut d).len(), 1);
    // Folded, it is the ghosts' own order again.
    d.click("Find and sort");
    d.rest();
    assert!(told(&mut d).is_empty());
}

#[test]
fn many_are_selected_and_changed_in_one_step() {
    let mut d = Desk::new(5);
    d.row(2, Modifiers::NONE);
    assert_eq!(d.selected(), ["g2"]);
    d.row(4, Modifiers::SHIFT);
    assert_eq!(d.selected(), ["g2", "g3", "g4"]);
    d.row(3, Modifiers::COMMAND);
    assert_eq!(d.selected(), ["g2", "g4"]);
    d.row(5, Modifiers::COMMAND);
    d.says("3 ghosts");
    d.click("More");
    let steps = d.steps();
    d.click("+10");
    assert_eq!(
        (d.offsets(), d.steps()),
        (vec![0, 10, 0, 10, 10], steps + 1)
    );
    d.click("Start in a row");
    assert_eq!(
        (d.offsets(), d.steps()),
        (vec![0, 10, 0, 20, 30], steps + 2)
    );
    d.says("10 steps later");
    d.click("Looks");
    d.click("7");
    assert_eq!(
        [2, 3, 4].map(|n| d.v.playback.skin(GhostKey::Number(n))),
        [6, 0, 6]
    );
    // A slider: one step, however many frames.
    let name = d.w.find("See-through").expect("the slider");
    let at = |x: f32| egui::pos2(name.right() + x, name.center().y);
    d.frame(vec![Event::PointerMoved(at(12.0))]);
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let steps = d.steps();
    d.frame(vec![press(at(12.0), true)]);
    for x in [30.0, 45.0, 60.0] {
        d.frame(vec![Event::PointerMoved(at(x))]);
    }
    d.frame(vec![press(at(60.0), false)]);
    d.rest();
    let solid = |d: &Desk, n| d.v.playback.state().doc.solid(Whose::Own(n));
    assert!(solid(&d, 2) < 80 && solid(&d, 2) == solid(&d, 5) && solid(&d, 3) == 100);
    assert_eq!(d.steps(), steps + 1);
    // Tags, typed and taken away.
    d.click("Tags");
    let field = egui::Id::unique("tracks_new_tag");
    let at =
        d.w.ctx
            .read_response(field)
            .expect("the field")
            .rect
            .center();
    d.click_at(at, Modifiers::NONE);
    d.frame(vec![Event::Text("wet late".into())]);
    d.frame(vec![Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    d.rest();
    let tags = |d: &Desk, n| d.v.playback.state().doc.tags(Whose::Own(n)).len();
    assert_eq!([2, 3, 4].map(|n| tags(&d, n)), [2, 0, 2]);
    d.click("#wet  x");
    assert_eq!(tags(&d, 4), 1);
    // Locked, there is nothing to change any more.
    d.click("Lock");
    d.says("3 of 3 are locked");
    assert!(d.w.find("Paint").is_none() && d.w.find("+10").is_none());
    d.click("Unlock");
    // All of them away, and all of them back.
    d.click("More");
    d.click("Remove");
    assert_eq!(d.v.playback.list().len(), 5);
    d.call("edit.undo", json!({}));
    d.rest();
    assert_eq!(d.v.playback.list().len(), 8);
    // Without a keyboard.
    d.click("Select several");
    d.row(1, Modifiers::NONE);
    d.row(3, Modifiers::NONE);
    assert_eq!(d.selected().len(), 2);
    d.click("Select none");
    assert!(d.selected().is_empty());
}

#[test]
fn it_is_sorted_and_searched_without_changing_anything() {
    let mut d = Desk::new(5);
    for (n, name, tag) in [(1, "Berta", "b"), (2, "Anna", "a"), (3, "Clara", "a")] {
        let set = json!({ "ghosts": format!("g{n}"), "name": name, "tags": [tag] });
        d.call("ghosts.set", set);
    }
    d.rest();
    let own = "gold silver bronze g1 g2 g3 g4 g5";
    assert_eq!(d.names().join(" "), own);
    let (steps, doc) = (d.steps(), d.v.playback.state().doc.clone());
    d.click("Find and sort");
    d.click("Name");
    assert_eq!(d.names().join(" "), "g2 g1 bronze g3 g4 g5 gold silver");
    d.click("#a");
    assert_eq!(d.names().join(" "), "g2 g3");
    d.click("Select these 2");
    assert_eq!(d.selected(), ["g2", "g3"]);
    d.click("#a");
    let field = egui::Id::unique("tracks_find_ghost");
    let at =
        d.w.ctx
            .read_response(field)
            .expect("the field")
            .rect
            .center();
    d.click_at(at, Modifiers::NONE);
    d.frame(vec![Event::Text("ERT".into())]);
    d.rest();
    assert_eq!(d.names(), ["g1"]);
    assert_eq!((d.steps(), d.v.playback.state().doc.clone()), (steps, doc));
    // Closed, all of them are back in their own order.
    d.click("Find and sort");
    assert_eq!(d.names().join(" "), own);
    // Until somebody makes another one theirs.
    d.click("Find and sort");
    d.click("Name");
    d.click("Keep this order");
    d.click("Find and sort");
    assert_eq!(d.names().join(" "), "g2 g1 bronze g3 g4 g5 gold silver");
    assert_eq!(d.steps(), steps + 1);
    // In groups, each with its number.
    d.click("Find and sort");
    d.click("Tag");
    for text in ["a (2)", "b (1)", "Without a tag (5)"] {
        d.says(text);
    }
}

/// Two that do not start together are compared in two ways, and it is said which one it is.
#[test]
fn a_difference_says_what_it_means() {
    let mut d = Desk::new(2);
    d.v.playback.show([true; 3]);
    d.v.playback.seek(340.0);
    d.rest();
    assert!(!d.w.text.contains("On the timeline"));
    let said = |d: &Desk| {
        let mut all = d.w.text.lines().filter(|l| l.starts_with("to "));
        all.next().map(str::to_owned)
    };
    assert_eq!(said(&d).as_deref(), Some("to silver"));
    d.call(
        "ghosts.set",
        json!({ "ghosts": "silver", "offset_steps": -60 }),
    );
    d.rest();
    assert_eq!(said(&d).as_deref(), Some("to silver, in race time"));
    let gaps = |d: &Desk| {
        let all =
            d.w.text
                .lines()
                .filter(|l| l.starts_with(['-', '+']) && l.contains(':'));
        all.map(str::to_owned).collect::<Vec<_>>()
    };
    let race = gaps(&d);
    d.click("On the timeline");
    assert_eq!(said(&d).as_deref(), Some("to silver, on the timeline"));
    assert_ne!(gaps(&d), race);
}

/// Out, changed, and in again: first it says what would change, and only then it does.
#[test]
fn a_table_goes_out_and_comes_in() {
    let mut d = Desk::new(3);
    d.click("As a table");
    d.click("Save as CSV");
    let (name, bytes) = d.v.list_saved().expect("a file");
    assert_eq!(name, "ghosts.csv");
    let text = String::from_utf8(bytes).expect("UTF-8");
    let dir = std::env::temp_dir().join(format!("tmds-app-csv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let open = |d: &mut Desk, text: &str| {
        let path = dir.join("table.csv");
        std::fs::write(&path, text).expect("writes");
        let ctx = d.w.ctx.clone();
        d.v.open_table(&ctx, path);
        let patience = Patience::new();
        while !d.w.text.contains("What this table changes") {
            d.frame(Vec::new());
            patience.check("the table");
        }
        d.rest();
    };
    let steps = d.steps();
    open(
        &mut d,
        &text
            .replace(",g2,file,", ",Anna,file,")
            .replace(",g3,file,", ",,file,"),
    );
    d.says("1 ghost of 6 would change.");
    d.says("Line 6, g2: name \"Anna\" (now \"g2\")");
    assert!(!d.w.text.contains("does not say which"), "{}", d.w.text);
    assert_eq!(d.steps(), steps, "not yet");
    d.click("Make these changes");
    assert_eq!(d.v.playback.name(GhostKey::Number(2)), "Anna");
    assert_eq!(d.steps(), steps + 1);
    d.says("As a table");
    // One bad row, and there is nothing to press.
    open(&mut d, "ghost,skin\ng1,3\ng2,99\n");
    d.says("Line 3, Anna, skin: a skin is a number from 0 to 15.");
    d.click("Make these changes");
    assert_eq!(d.steps(), steps + 1);
    d.click("Not now");
    // One by hand, one of another track, and one from another day with a ghost that is gone.
    open(&mut d, "ghost,skin\ngold,3\n");
    d.says("This table does not say which drives or which track it means.");
    d.click("Not now");
    open(&mut d, &text.replace("sta/practice/0", "des/easy/1"));
    d.says("This table is of another track: Desert B2.");
    d.click("Not now");
    let id = text
        .lines()
        .nth(4)
        .and_then(|l| l.split(',').nth(2))
        .expect("an id");
    open(&mut d, &text.replace(id, "x0123456789"));
    d.says("delete this row");
    d.click("Not now");
    open(&mut d, "no table of ours");
    d.says("Column 1 is none of ours");
    d.click("Not now");
    std::fs::remove_dir_all(&dir).expect("removes");
    assert_eq!(d.w.problems, Vec::<String>::new());
}

/// Nothing of egui's own is used, and nothing on the page reacts without sending something or being the window's own.
#[test]
fn the_fence_stands_round_the_list() {
    let mut d = Desk::new(5);
    d.click("Find and sort");
    d.row(2, Modifiers::NONE);
    d.click("Looks");
    d.click("Tags");
    let row =
        d.w.ctx
            .read_response(id("row", GhostKey::Number(2)))
            .expect("a row")
            .rect;
    let card = d.w.find("Lines, cars and times").expect("the rest").top();
    let place =
        egui::Rect::from_min_max(egui::pos2(row.left(), 0.0), egui::pos2(row.right(), card));
    let found = crate::widgets::check::strangers(&d.w.ctx, place, &d.w.painted);
    // Moving the two lists is what a finger does with them.
    let found: Vec<&String> = found.iter().filter(|f| !f.contains("DRAG")).collect();
    assert!(found.is_empty(), "without a command: {found:#?}");
}

/// Before anything has been clicked there is little to press, also with one's own ghost; what is seldom wanted is behind one more click.
#[test]
fn ones_own_ghost_does_not_begin_with_everything() {
    let mut d = Desk::new(1);
    d.call("ghosts.follow", json!({ "ghost": "g1" }));
    d.rest();
    let seldom = ["Copy", "Lock", "Up", "Down", "+1", "-60", "With the clock"];
    for text in seldom {
        assert!(d.w.find(text).is_none(), "{text}:\n{}", d.w.text);
    }
    for text in ["Rename", "Remove", "Looks", "Tags", "More"] {
        assert!(d.w.find(text).is_some(), "{text}:\n{}", d.w.text);
    }
    d.click("More");
    for text in seldom {
        assert!(d.w.find(text).is_some(), "{text}:\n{}", d.w.text);
    }
    // Whoever has locked it finds the way back without looking for it.
    d.click("Lock");
    d.click("More");
    assert!(d.w.find("Copy").is_none());
    d.click("Unlock");
    assert!(!d.v.playback.state().doc.locked(Whose::Own(1)));
}

/// What the list does not show is not removed with the rest, and medals stay.
#[test]
fn only_what_is_seen_is_removed() {
    let mut d = Desk::new(4);
    for (n, name) in [(1, "Anna"), (2, "Berta"), (3, "Anton")] {
        let set = json!({ "ghosts": format!("g{n}"), "name": name });
        d.call("ghosts.set", set);
    }
    d.call(
        "ghosts.select",
        json!({ "ghosts": ["gold", "g1", "g2", "g3"] }),
    );
    d.rest();
    d.says("4 ghosts");
    assert!(!d.w.text.contains("not in view"));
    assert!(d.w.find("Remove 3 of them").is_some(), "{}", d.w.text);
    d.click("Find and sort");
    let field = egui::Id::unique("tracks_find_ghost");
    let at =
        d.w.ctx
            .read_response(field)
            .expect("the field")
            .rect
            .center();
    d.click_at(at, Modifiers::NONE);
    d.frame(vec![Event::Text("an".into())]);
    d.rest();
    assert_eq!(d.names(), ["g1", "g3"]);
    d.says("4 ghosts, 2 not in view");
    d.click("Remove 2 of them");
    assert_eq!(d.w.problems, Vec::<String>::new());
    let list: Vec<String> = d.v.playback.list().iter().map(|k| k.to_string()).collect();
    assert_eq!(list, ["gold", "silver", "bronze", "g2", "g4"]);
    d.call("edit.undo", json!({}));
    d.rest();
    assert_eq!(d.v.playback.list().len(), 7);
    // Medals alone: there is nothing to press.
    d.click("Find and sort");
    d.call("ghosts.select", json!({ "ghosts": ["gold", "silver"] }));
    d.rest();
    d.click("Remove");
    assert_eq!((d.v.playback.list().len(), d.w.problems.len()), (7, 0));
}

/// Several ghosts can look different: then no value is shown as if it were everybody's.
#[test]
fn it_is_said_where_they_differ() {
    let mut d = Desk::new(3);
    let set = json!({ "ghosts": "g2", "skin": 5, "opacity": 0.5, "name_tag": false, "colour": "#ff0000" });
    d.call("ghosts.set", set);
    d.call("lines.set", json!({ "ghosts": "g2", "shown": true }));
    d.call("ghosts.select", json!({ "ghosts": ["g1", "g2"] }));
    d.rest();
    d.click("Looks");
    let all = [
        "Paint",
        "Colour",
        "See-through",
        "Name over the car",
        "Its driven line",
    ];
    for text in all {
        d.says(&format!("{text} (different)"));
    }
    // One click, and they are the same.
    d.click("Name over the car (different)");
    let on = |n| d.v.playback.state().doc.name_tag(Whose::Own(n));
    assert_eq!([on(1), on(2)], [true, true]);
    d.click("9");
    d.says("Paint\n");
    assert!(!d.w.text.contains("Paint (different)"));
    d.row(3, Modifiers::NONE);
    assert!(!d.w.text.contains("(different)"), "{}", d.w.text);
}

/// A medal's steering is here, and what happens to its looks is said. A ghost with buttons has **Edit** in the bar.
#[test]
fn a_medal_has_its_steering_here() {
    let mut d = Desk::new(1);
    assert!(d.w.find("Steering").is_none(), "{}", d.w.text);
    d.call("ghosts.select", json!({ "ghosts": "silver" }));
    d.rest();
    d.click("Looks");
    let until = "A medal looks like this until the game is closed.";
    d.says(until);
    d.click("Steering");
    let open = d.v.playback.state().stage.timeline;
    assert_eq!(open, Some(Medal::Silver.into()));
    d.call("timeline.close", json!({}));
    d.call("ghosts.select", json!({ "ghosts": "g1" }));
    d.rest();
    assert!(!d.w.text.contains(until));
}

/// Whoever is followed or selected elsewhere, the list shows them; whoever moves it themselves is left alone.
#[test]
fn the_list_goes_to_whom_it_is_about() {
    let mut d = Desk::new(200);
    assert_eq!(d.names()[0], "gold");
    let sees = |d: &Desk, name: &str| d.names().iter().any(|n| n == name);
    d.call("ghosts.follow", json!({ "ghost": "g150" }));
    d.rest();
    assert!(sees(&d, "g150") && !sees(&d, "gold"), "{:?}", d.names());
    d.call("ghosts.select", json!({ "ghosts": "g20" }));
    d.rest();
    assert!(sees(&d, "g20"), "{:?}", d.names());
    // One that can be seen is no reason to move.
    let before = d.names();
    d.row(21, Modifiers::NONE);
    assert_eq!(d.names(), before);
    let at = d.place("row", 21);
    d.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..30 {
        d.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
    }
    d.rest();
    assert!(!sees(&d, "g21"), "{:?}", d.names());
    d.call("ghosts.set", json!({ "ghosts": "g21", "skin": 4 }));
    d.rest();
    assert!(!sees(&d, "g21"));
}

/// People are told names, not numbers.
#[test]
fn a_refusal_names_the_ghost() {
    let mut d = Desk::new(1);
    let set = json!({ "ghosts": "g1", "name": "Sunday", "locked": true });
    d.call("ghosts.set", set);
    d.v.playback
        .studio
        .send(tmds_session::GhostsRemove::of(GhostKey::Number(1)));
    for _ in 0..3 {
        d.frame(Vec::new());
    }
    assert_eq!(d.w.problems, ["Sunday is locked: unlock it first"]);
}

/// Of five hundred only those are painted that can be seen, and every one can be reached.
#[test]
fn five_hundred_are_no_trouble() {
    let mut d = Desk::new(500);
    let rows = d.names();
    assert!((5..60).contains(&rows.len()), "{}", rows.len());
    assert_eq!(rows[0], "gold");
    d.click("Find and sort");
    let field = egui::Id::unique("tracks_find_ghost");
    let at =
        d.w.ctx
            .read_response(field)
            .expect("the field")
            .rect
            .center();
    d.click_at(at, Modifiers::NONE);
    d.frame(vec![Event::Text("g499".into())]);
    d.rest();
    assert_eq!(d.names(), ["g499"]);
    d.row(499, Modifiers::NONE);
    d.click("More");
    d.click("+1");
    d.click("More");
    assert_eq!(d.v.playback.state().doc.offset(Whose::Own(499)), 1);
    // Wherever one of all is chosen, there are only a few.
    d.click("Driven lines");
    let more = d.w.places.iter().rfind(|(t, _)| t.trim() == "More");
    let more = more.map(|(_, r)| r.center()).expect("of the lines");
    d.click_at(more, Modifiers::NONE);
    assert!(d.w.text.lines().count() < 500, "{}", d.w.text);
}

// --- against the ROM ----------------------------------------------------------------------------------------

/// On a phone the bar's button opens the list below a part of the picture, and *Details* closes it again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn on_a_phone_the_list_is_below_the_picture() {
    // So high that nothing has to be scrolled.
    let w = Window::new(None, [390, 2400]);
    let v = rom_view(&w);
    let mut d = Desk { w, v };
    d.v.select("sta/easy/0").expect("a race");
    let settle = |d: &mut Desk| {
        for _ in 0..8 {
            let v = &mut d.v;
            d.w.frame(Vec::new(), |u| crate::test_ui::with_its_ways(v, u));
        }
    };
    settle(&mut d);
    let click = |d: &mut Desk, text: &str| {
        let v = &mut d.v;
        d.w.click(text, |u| crate::test_ui::with_its_ways(v, u));
        settle(d);
    };
    d.call("ghosts.duplicate", json!({ "ghosts": ["gold", "silver"] }));
    settle(&mut d);
    let button = "Ghosts: 2 of 5 shown";
    click(&mut d, button);
    assert!(d.w.ghosts_tab().is_some(), "no tabs:\n{}", d.w.text);
    for text in ["Gold, copy", "Show all", "Follow"] {
        assert!(d.w.find(text).is_some(), "no {text}:\n{}", d.w.text);
    }
    let mut all = d.w.places.iter();
    assert!(
        !all.any(|(t, _)| t.trim() == "Drive"),
        "only the picture is above it"
    );
    click(&mut d, "Gold, copy");
    click(&mut d, "Looks");
    click(&mut d, "More");
    for text in ["Copy", "Lock", "+10", "See-through", "Usual colour"] {
        assert!(d.w.find(text).is_some(), "no {text}:\n{}", d.w.text);
    }
    let outside = d.w.painted.iter().filter(|r| r.right() > 391.0).count();
    assert_eq!(outside, 0, "nothing beyond the edge");
    click(&mut d, "Details");
    assert!(d.w.find(button).is_some());
    assert_eq!(d.w.problems, Vec::<String>::new());
}

/// How long a frame of 1920 x 1080 takes with all of the UI and the list beside the picture (R4.5), until the graphics card has drawn it. In a quiet
/// moment, with `--release -- --ignored --nocapture a_crowd_with_its_list_takes`.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn a_crowd_with_its_list_takes() {
    let Some(shared) = gpu("a_crowd_with_its_list_takes") else {
        return;
    };
    let crowds = if cfg!(debug_assertions) {
        &[0, 100][..]
    } else {
        &[0, 100, 500]
    };
    for own in crowds.iter().copied() {
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        let mut v = rom_view(&w);
        v.select("sta/easy/0").expect("selects");
        let mut frame = |v: &mut TracksView| {
            w.frame(Vec::new(), |u| v.ui(u));
        };
        for _ in 0..20 {
            frame(&mut v);
        }
        v.list.asked.set(true);
        let call = |v: &TracksView, name: &str, params: Json| {
            v.playback.studio.call_for_tests(name, params);
        };
        if own > 0 {
            for _ in 0..own / 100 {
                call(&v, "ghosts.duplicate", json!({ "ghosts": vec!["gold"; 1] }));
            }
            // Copies of copies: twice as many each time.
            while v.playback.list().len() < own + 3 {
                let more = (own + 3 - v.playback.list().len()).min(v.playback.list().len() - 3);
                let some: Vec<String> = v.playback.list()[3..3 + more]
                    .iter()
                    .map(|k| k.to_string())
                    .collect();
                call(&v, "ghosts.duplicate", json!({ "ghosts": some }));
            }
            call(
                &v,
                "ghosts.set",
                json!({ "ghosts": "own", "offset_steps": 8, "offset_each_steps": 8, "shown": true }),
            );
            for i in 1..=own {
                call(
                    &v,
                    "ghosts.set",
                    json!({ "ghosts": format!("g{i}"), "skin": i % 13 }),
                );
            }
        }
        v.set_mode(Mode::Follow);
        for (lines, solid) in [(false, 1.0), (true, 1.0), (false, 0.5)] {
            call(
                &v,
                "ghosts.set",
                json!({ "ghosts": "all", "opacity": solid }),
            );
            call(&v, "lines.set", json!({ "shown": lines }));
            let patience = Patience::new();
            while v.screen.picture.loading.is_some()
                || !v.playback.state().is_ready()
                || lines && v.screen.picture.lines.len() < own
            {
                frame(&mut v);
                patience.check("all of it");
            }
            v.playback.seek(900.0);
            v.playback.play();
            for _ in 0..30 {
                frame(&mut v);
            }
            let (mut handed, mut drawn) = (Vec::new(), Vec::new());
            for _ in 0..300 {
                let start = Instant::now();
                frame(&mut v);
                handed.push(start.elapsed());
                let all = wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                };
                shared.device.poll(all).expect("the device");
                drawn.push(start.elapsed());
            }
            assert!(v.playback.playing(), "to the last frame");
            assert_eq!(v.screen.picture.errors.render, None);
            handed.sort();
            drawn.sort();
            println!(
                "{:3} cars, lines {lines}, solid {solid}: handed over median {:?}, 95 % under {:?}; drawn median {:?}, 95 % under {:?}",
                v.ghost_cars().len(),
                handed[150],
                handed[285],
                drawn[150],
                drawn[285]
            );
            v.playback.toggle();
        }
        // Something about all of them in every frame, as a slider does.
        let mut pulled = Vec::new();
        for i in 0..100 {
            let start = Instant::now();
            let solid = 0.3 + f64::from(i % 50) * 0.01;
            call(
                &v,
                "ghosts.set",
                json!({ "ghosts": "all", "opacity": solid }),
            );
            frame(&mut v);
            let all = wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            };
            shared.device.poll(all).expect("the device");
            pulled.push(start.elapsed());
        }
        pulled.sort();
        println!(
            "{own} changed in every frame: median {:?}, 95 % under {:?}",
            pulled[50], pulled[95]
        );
    }
}

/// All older ghosts come with one click, but from twenty on that is asked first.
#[test]
fn many_older_ghosts_are_asked_about() {
    let mut d = Desk::new(2);
    let wishes = |d: &Desk| {
        let shell = d.w.host.shell();
        shell.take_wishes()
    };
    let older = |d: &mut Desk, n: usize| {
        d.w.host.shell().session().set_older(n);
        d.rest();
    };
    older(&mut d, 19);
    d.click("Bring all here");
    assert_eq!(wishes(&d), [tmds_session::Wish::Older]);
    older(&mut d, 20);
    d.click("Bring all here");
    assert!(d.w.text.contains("Put all 20 into this list?") && wishes(&d).is_empty());
    d.click("No");
    assert!(d.w.text.contains("Bring all here") && wishes(&d).is_empty());
    d.click("Bring all here");
    d.click("Yes, all");
    assert_eq!(wishes(&d), [tmds_session::Wish::Older]);
}

/// Whoever reads what a table would change does not mean to drive: the key for a restart does nothing until that is decided.
#[test]
fn nobody_drives_under_a_table() {
    let mut d = Desk::new(3);
    let r = |pressed| Event::Key {
        key: Key::R,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let is_driving = |d: &Desk| d.v.playback.state().drive.is_on();
    let dir = std::env::temp_dir().join(format!("tmds-app-csv-r-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("table.csv");
    std::fs::write(&path, "no table").expect("writes");
    let ctx = d.w.ctx.clone();
    d.v.open_table(&ctx, path);
    let patience = Patience::new();
    while !d.w.text.contains("What this table changes") {
        d.frame(Vec::new());
        patience.check("the table");
    }
    for _ in 0..3 {
        d.frame(vec![r(true)]);
        d.frame(vec![r(false)]);
    }
    assert!(!is_driving(&d));
    d.click("Not now");
    assert!(!is_driving(&d));
    d.frame(vec![r(true)]);
    d.frame(vec![r(false)]);
    assert!(is_driving(&d));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whoever compares lines and times finds the lab there, too, and it does the same as under *More options*.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_lab_is_where_times_are_compared() {
    let w = Window::new(None, [1280, 800]);
    let v = rom_view(&w);
    let mut d = Desk { w, v };
    d.v.select("sta/easy/0").expect("a race");
    let settle = |d: &mut Desk| {
        for _ in 0..8 {
            let v = &mut d.v;
            d.w.frame(Vec::new(), |u| v.ui(u));
        }
    };
    settle(&mut d);
    assert!(!d.w.text.contains("Physics"), "{}", d.w.text);
    let is_open = |d: &Desk| d.v.playback.state().stage.lab.is_open;
    for text in ["Ghosts and lines (3)", "Physics"] {
        assert!(!is_open(&d));
        let v = &mut d.v;
        d.w.click(text, |u| v.ui(u));
        settle(&mut d);
    }
    assert!(
        is_open(&d) && d.w.text.contains("This step"),
        "{}",
        d.w.text
    );
    assert_eq!(d.w.problems, Vec::<String>::new());
}
