//! The recycle bin in the whole app: how things get there and back, who may delete, two windows, storage that fails, and that nothing is left behind.

use tmds_session::made_up::{Drive, file as ghost};

use super::super::flow_tests::with_tracks;
use super::*;
use crate::library::index::{
    Index, LOOKED_THROUGH, MAX_ITEMS, MAX_KEPT, Meant, NewItem, bin_name, by, how,
};
use crate::library::rules;

const SCRIPT: Caller = Caller::Connection(7);
const FOREVER: &str = "Nobody can bring it back after that.";
const FOREVER_ALL: &str = "Nobody can bring them back after that.";

/// Everything that is stored: the list and the names of all files with their bytes.
type Stored_ = (Vec<Item>, Vec<(String, Vec<u8>)>);

fn stored(memory: &Memory) -> Stored_ {
    let kept = memory.0.lock().expect("the memory");
    let items = kept.index.as_ref().map(|i| i.items.clone());
    let files = kept.files.iter().map(|(n, b)| (n.clone(), b.clone()));
    (items.unwrap_or_default(), files.collect())
}

impl App {
    fn index(&self) -> &Index {
        self.app.desk.library.index().expect("a list")
    }

    /// The names of what is in the bin.
    fn binned(&self) -> Vec<String> {
        self.index().binned().map(|i| i.name.clone()).collect()
    }

    fn kept_names(&self) -> Vec<String> {
        self.index().kept().map(|i| i.name.clone()).collect()
    }

    fn page_of(&mut self, act: &pages::Act) {
        self.app.desk.notices.clear();
        self.app.act(act, &self.w.ctx);
        self.frames(3);
    }

    fn move_named(&mut self, name: &str) {
        let item = self.index().kept().find(|i| i.name == name);
        let id = item.unwrap_or_else(|| panic!("no {name}")).id.clone();
        self.app.remove(&pages::Thing::Stored(id));
        self.load();
    }

    fn frame_with(&mut self, events: Vec<egui::Event>) {
        let app = &mut self.app;
        self.w.frame(events, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn key(&mut self, key: egui::Key, pressed: bool) {
        self.frame_with(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    fn place(&self, text: &str) -> egui::Rect {
        let place = self.w.places.iter().rfind(|p| p.0 == text);
        place
            .unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text))
            .1
    }

    fn has_focus(&self, text: &str) -> bool {
        let focused = self.w.ctx.memory(egui::Memory::focused);
        let response = focused.and_then(|id| self.w.ctx.read_response(id));
        response.is_some_and(|r| r.rect.contains(self.place(text).center()))
    }

    /// With the Tab key, as somebody without a mouse gets there.
    fn go_with_tab_to(&mut self, text: &str) {
        for _ in 0..100 {
            if self.has_focus(text) {
                return;
            }
            self.key(egui::Key::Tab, true);
            self.key(egui::Key::Tab, false);
        }
        panic!("Tab does not lead to {text}");
    }

    /// At once, wherever it is by now: without waiting as [`App::press`] does.
    fn click_now(&mut self, at: egui::Pos2) {
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn buttons(&self, text: &str) -> usize {
        self.w.places.iter().filter(|(t, _)| t == text).count()
    }
}

/// Two ghosts, a save and a model, all kept.
fn some(store: Box<dyn Store>, size: [u32; 2], dir: &Folder) -> App {
    let mut a = App::with(size, store);
    a.open(&dir.file("Lap.bin", &ghost(Drive::Circle, 300)));
    a.open(&dir.file("Dash.bin", &ghost(Drive::Straight, 200)));
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.open(&dir.file("car.nsbmd", &synth::Spec::new(1).build()));
    a.press("Keep it");
    a.load();
    a.app.desk.notices.clear();
    assert_eq!(a.kept_names(), ["Lap", "Dash", "Summer", "car.nsbmd"]);
    a
}

/// Into the bin, looked at there, and back, at every width: as it was, and where it was. Deleted only after the question.
#[test]
fn the_bin_has_a_page() {
    let dir = Folder::new("bin-page");
    for size in [[1280, 900], [390, 1400], [320, 1600]] {
        let memory = Memory::default();
        let mut a = some(Box::new(memory.clone()), size, &dir);
        let before = stored(&memory);
        a.page_of(&pages::Act::OpenLibrary);
        assert_eq!(a.buttons("Open the bin"), 0, "nothing is in it");
        for (n, name) in ["Lap", "Summer", "car.nsbmd"].into_iter().enumerate() {
            a.move_named(name);
            a.says("in the recycle bin.");
            assert_eq!(a.binned().len(), n + 1);
        }
        a.says("\"car.nsbmd\" is in the recycle bin.");
        assert!(!a.w.text.contains("Summer"), "each of them was one action");
        assert!(a.saves().is_empty() && a.app.desk.single.is_none());
        // Its line in the library, and its page.
        a.page_of(&pages::Act::OpenLibrary);
        a.says("1 save, 1 ghost and 1 file, ");
        a.press("Open the bin");
        a.frames(3);
        a.says("They stay here until you delete them.");
        a.says("moved here just now");
        a.says("holds player names");
        assert_eq!(
            (a.buttons("Put back"), a.buttons("Delete for good…")),
            (3, 3)
        );
        for r in a.w.places.iter().filter(|p| p.0 == "Delete for good…") {
            assert!(
                r.1.left() >= 0.0 && r.1.right() <= size[0] as f32,
                "{size:?}: {r:?}"
            );
        }
        // Back, one and then all.
        a.press("Put back");
        a.load();
        assert_eq!(a.binned().len(), 2);
        a.press("Put all back");
        a.load();
        let now: Vec<Item> = stored(&memory).0.iter().map(Item::unmarked).collect();
        assert!(now == before.0, "just as they were, and in their places");
        assert!(stored(&memory).1 == before.1);
        assert_eq!(a.saves(), ["s3 Summer kept"]);
        a.says("Nothing is in it.");
        // Deleted: one, after a question that says what it is and that it is for ever.
        a.move_named("Dash");
        let before = stored(&memory);
        a.press("Delete for good…");
        a.frames(2);
        a.says(&format!("Delete \"Dash\" for good? 0:03.32. {FOREVER}"));
        assert!(a.buttons("Delete it for good") == 1 && a.buttons("Not now") == 1);
        a.press("Not now");
        a.load();
        assert!(!a.w.text.contains(FOREVER) && stored(&memory) == before);
        a.press("Delete for good…");
        a.frames(2);
        a.press("Delete it for good");
        a.load();
        a.says("\"Dash\" is deleted.");
        assert_eq!((a.binned().len(), stored(&memory).1.len()), (0, 3));
        a.move_named("Lap");
        a.press("Back to the library");
        a.frames(2);
        assert_eq!(a.buttons("Open the bin"), 1);
    }
}

/// How many there are, and of what, is in the question before the bin is emptied; and nothing happens before it is answered.
#[test]
fn emptying_says_how_many() {
    let dir = Folder::new("bin-empty");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    for name in ["Lap", "Dash", "Summer"] {
        a.move_named(name);
    }
    a.page_of(&pages::Act::OpenBin);
    let before = stored(&memory);
    a.press("Empty the bin…");
    a.load();
    a.says(&format!(
        "Delete 1 save and 2 ghosts for good? {FOREVER_ALL}"
    ));
    // Asked twice, it is one question; and other buttons go on asking, too.
    a.press("Empty the bin…");
    a.frames(3);
    assert_eq!(a.w.text.matches(FOREVER_ALL).count(), 1);
    let items: Vec<Meant> = a.index().items.iter().map(Item::meant).collect();
    let save = items[2].clone();
    for act in [
        pages::Act::AskDelete(items),
        pages::Act::AskDelete(vec![save]),
        pages::Act::Delete(pages::Thing::Stored("f4".into())),
    ] {
        a.app.act(&act, &a.w.ctx);
        a.load();
        assert!(stored(&memory) == before, "{act:?}");
        assert_eq!(a.w.text.matches("for good? ").count(), 1);
    }
    a.app.desk.notices.clear();
    a.empty_the_bin();
    a.says("The recycle bin is empty.");
    assert_eq!(a.kept_names(), ["car.nsbmd"]);
    assert_eq!(stored(&memory).1.len(), 1);
}

/// "Delete for good…" in a message, where a save has been moved or something could not be: it asks as well, and nothing happens before the answer.
#[test]
fn a_message_asks_as_well() {
    let dir = Folder::new("bin-message");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    a.move_named("Summer");
    let before = stored(&memory);
    a.press("Delete for good…");
    a.load();
    a.says(&format!("Delete \"Summer\" for good? {FOREVER}"));
    assert!(stored(&memory) == before);
    a.press("Not now");
    a.app.desk.notices.clear();
    a.frames(2);
    memory.0.lock().expect("the memory").on_forget = Some(Trouble::Full);
    a.move_named("Lap");
    memory.0.lock().expect("the memory").on_forget = None;
    a.press("Delete for good…");
    a.load();
    a.says("Delete \"Lap\" for good?");
    assert!(stored(&memory) == before);
    a.press("Delete it for good");
    a.load();
    assert_eq!(a.kept_names(), ["Dash", "car.nsbmd"]);
    assert_eq!(a.binned(), ["Summer"]);
}

/// Nobody says yes by accident: with Enter held on the button before, with a second click, or because another message has pushed the button under the
/// pointer.
#[test]
fn nobody_says_yes_by_accident() {
    let dir = Folder::new("bin-accident");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    let before = stored(&memory);
    let yes = "Delete it for good";
    // The button of this message is where the first one of the question will be.
    let fails = |why| memory.0.lock().expect("the memory").on_forget = why;
    fails(Some(Trouble::Damaged));
    a.move_named("Lap");
    fails(None);
    a.go_with_tab_to("Delete for good…");
    // Enter, held for two seconds: egui takes each repetition for a click.
    for _ in 0..120 {
        a.key(egui::Key::Enter, true);
    }
    a.says("Delete \"Lap\" for good?");
    assert!(stored(&memory) == before && a.has_focus("Not now"));
    a.key(egui::Key::Enter, false);
    a.load();
    assert!(stored(&memory) == before && a.buttons(yes) == 1);
    // Pressed anew it is an answer, and the harmless one.
    a.key(egui::Key::Enter, true);
    a.key(egui::Key::Enter, false);
    a.load();
    assert!(stored(&memory) == before && a.buttons(yes) == 0);

    // Clicked, and at once again where the button has come up.
    a.move_named("Lap");
    let before = stored(&memory);
    a.page_of(&pages::Act::OpenBin);
    let ask = a.place("Delete for good…").center();
    a.click_now(ask);
    let at = a.place(yes).center();
    a.click_now(at);
    a.load();
    assert!(stored(&memory) == before && a.buttons(yes) == 1, "too soon");
    // With the button held down it does not get ready either.
    a.frame_with(vec![egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    a.frames(60);
    a.frame_with(vec![egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    a.load();
    assert!(stored(&memory) == before && a.buttons(yes) == 1, "held");
    // It is ready. Then another message comes above it, and it is somewhere else.
    a.frames(35);
    a.app
        .notice("Something else has happened.".into(), true, None);
    a.app.desk.notices.rotate_right(1);
    a.frames(2);
    let moved = a.place(yes).center();
    assert!((moved - at).length() > 5.0);
    a.click_now(moved);
    a.load();
    assert!(stored(&memory) == before && a.buttons(yes) == 1, "moved");
    // Whoever means it waits half a second, with the mouse or with the keys.
    a.go_with_tab_to("Not now");
    a.frames(35);
    a.go_with_tab_to(yes);
    a.key(egui::Key::Enter, true);
    a.key(egui::Key::Enter, false);
    a.load();
    assert_eq!((a.binned().len(), stored(&memory).1.len()), (0, 3));
}

/// Enter held on "OK" is for that message, and not for the one that takes its place.
#[test]
fn a_held_key_presses_one_button() {
    let mut a = App::new([1280, 900]);
    a.load();
    for text in ["The first.", "The second."] {
        a.app.notice(text.into(), false, None);
    }
    a.frames(2);
    a.key(egui::Key::Tab, true);
    a.key(egui::Key::Tab, false);
    let first = a.w.places.iter().find(|p| p.0 == "OK").expect("a button").1;
    for _ in 0..100 {
        let focused = a.w.ctx.memory(egui::Memory::focused);
        let at = focused.and_then(|id| a.w.ctx.read_response(id));
        if at.is_some_and(|r| r.rect.contains(first.center())) {
            break;
        }
        a.key(egui::Key::Tab, true);
        a.key(egui::Key::Tab, false);
    }
    for _ in 0..60 {
        a.key(egui::Key::Enter, true);
    }
    assert!(!a.w.text.contains("The first."), "{}", a.w.text);
    a.says("The second.");
}

/// Three removed one after the other are three actions: Undo takes back the last, and the message shows the way to the rest. Many at once are one.
#[test]
fn undo_takes_back_the_last_action() {
    let dir = Folder::new("bin-last");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    a.move_named("Lap");
    assert_eq!(
        a.buttons("Open the recycle bin"),
        0,
        "there is nothing else"
    );
    a.move_named("Dash");
    a.move_named("Summer");
    a.says("\"Summer\" is in the recycle bin. It still holds player names there.");
    assert_eq!(
        (a.buttons("Undo"), a.buttons("Open the recycle bin")),
        (1, 1)
    );
    a.press("Undo");
    a.load();
    assert_eq!(a.binned(), ["Lap", "Dash"]);
    a.move_named("Summer");
    a.press("Open the recycle bin");
    a.frames(2);
    assert_eq!(a.app.desk.page, Page::Bin);
    a.app.desk.notices.clear();
    a.frames(2);
    // All of them back, and that can be undone as well.
    a.press("Put all back");
    a.load();
    a.says("1 save and 2 ghosts are back.");
    assert!(a.binned().is_empty());
    a.press("Undo");
    a.load();
    a.says("1 save and 2 ghosts are in the recycle bin.");
    assert_eq!(a.binned(), ["Lap", "Dash", "Summer"]);
    assert_eq!(a.buttons("Open the recycle bin"), 0, "these are all");
    a.press("Undo");
    a.load();
    assert_eq!(a.kept_names(), ["Lap", "Dash", "Summer", "car.nsbmd"]);
}

/// A newer version takes the old one's place, and that goes into the bin: also when the message has long gone, it can be put back.
#[test]
fn what_an_update_replaces_is_in_the_bin() {
    let dir = Folder::new("bin-update");
    let memory = Memory::default();
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    let open = |a: &mut App, tracks: &[&str]| {
        a.open(&dir.file("Summer.sav", &with_tracks(tracks)));
    };
    open(&mut a, &["ONE", "TWO"]);
    open(&mut a, &["ONE", "", "NEW"]);
    a.says("Your save was updated: 1 new track, 1 is gone. The version before it is in the recycle bin");
    a.page_of(&pages::Act::OpenBin);
    a.says("Summer");
    a.says("holds player names · an older version, replaced by a newer one just now");
    a.press("Put back");
    a.load();
    // Both are there now, each with its own tracks.
    assert_eq!(a.saves(), ["s1 Summer kept", "s2 Summer kept"]);
    assert_eq!(
        (a.tracks("s1"), a.tracks("s2")),
        (
            vec!["ONE".into(), "NEW".into()],
            vec!["ONE".into(), "TWO".into()]
        )
    );
    // Undone at once, it is the other way round: nothing that was stored is gone.
    let memory = Memory::default();
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    open(&mut a, &["ONE"]);
    open(&mut a, &["ONE", "TWO"]);
    a.press("Undo");
    a.load();
    a.says("Your save is as it was before. The newer version is in the recycle bin.");
    a.page_of(&pages::Act::OpenBin);
    a.says("a newer version, taken back just now");
    assert_eq!((a.kept_names().len(), a.binned().len()), (1, 1));
    // Deleted there, no message brings it back.
    open(&mut a, &["ONE", "TWO", "MORE"]);
    assert_eq!(a.buttons("Undo"), 1);
    a.empty_the_bin();
    a.says("Your save was updated");
    assert_eq!(a.buttons("Undo"), 0, "{}", a.w.text);
    assert_eq!(stored(&memory).1.len(), 1);
}

/// The store says no although it has done it: after another look at the list that is what counts, and nothing false is said.
#[test]
fn what_has_happened_all_the_same_is_said() {
    let dir = Folder::new("bin-all-the-same");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    memory.0.lock().expect("the memory").does_and_says = Some(Trouble::Busy);
    let is_true = |a: &App, said: &str| {
        a.says(said);
        for never in [
            "was not",
            "still in your library",
            "still in the recycle bin",
        ] {
            assert!(!a.w.text.contains(never), "{never}\n{}", a.w.text);
        }
    };
    a.move_named("Lap");
    is_true(&a, "\"Lap\" is in the recycle bin.");
    a.press("Undo");
    a.load();
    is_true(&a, "\"Lap\" is back.");
    a.move_named("Lap");
    a.page_of(&pages::Act::OpenBin);
    a.press("Delete for good…");
    a.frames(2);
    a.press("Delete it for good");
    a.load();
    is_true(&a, "\"Lap\" is deleted.");
}

/// Something has been deleted by another window, or all of it has gone: then it is not "still in your library".
#[test]
fn what_is_not_there_any_more_is_said_to_be_gone() {
    let place = Place::new("bin-gone");
    let dir = Folder::new("bin-gone-files");
    let mut a = some(place.open(), [1280, 900], &dir);
    let mut b = App::with([1280, 900], place.open());
    b.load();
    let delete = |a: &mut App, name: &str| {
        let item = a.index().kept().find(|i| i.name == name).expect("kept");
        let ask = pages::Act::AskDelete(vec![item.meant()]);
        a.app.act(&ask, &a.w.ctx);
        a.frames(2);
        a.press("Delete it for good");
        a.load();
    };
    delete(&mut a, "Dash");
    b.move_named("Dash");
    b.says("\"Dash\" is not there any more: another window has deleted it for good.");
    assert!(!b.w.text.contains("still in your library"));

    // A browser has cleared our storage, or another window has forgotten everything.
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    {
        let mut kept = memory.0.lock().expect("the memory");
        (kept.index, kept.files) = Default::default();
    }
    a.move_named("Lap");
    a.says("What you had stored is not on this computer any more");
    assert!(!a.w.text.contains("still in your library"), "{}", a.w.text);
    // What was open is so still, and can be kept anew.
    assert_eq!(a.saves(), ["s1x Summer open"]);
}

/// An old tab, and a later version of the toolkit has the library by now: nothing was changed, nothing is gone, and only the way to that version is offered.
/// The same if the list cannot be read just then.
#[test]
fn what_nobody_could_read_is_not_called_gone() {
    let dir = Folder::new("bin-newer");
    for why in [Trouble::Newer, Trouble::Busy] {
        for what in ["move", "put back", "delete"] {
            let memory = Memory::default();
            let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
            a.move_named("Dash");
            a.app.desk.notices.clear();
            let before = stored(&memory);
            let dash = a.index().binned().map(Item::meant).collect::<Vec<_>>();
            memory.0.lock().expect("the memory").always = Some(why);
            match what {
                "move" => a.move_named("Lap"),
                "put back" => a.app.act(&pages::Act::PutBack(dash), &a.w.ctx),
                _ => {
                    a.app.act(&pages::Act::AskDelete(dash), &a.w.ctx);
                    a.frames(2);
                    a.press("Delete it for good");
                }
            }
            a.load();
            let text = &a.w.text;
            for never in [
                "not there any more",
                "is deleted",
                "had stored is not",
                "is back",
            ] {
                assert!(!text.contains(never), "{what}, {why:?}: {never}\n{text}");
            }
            assert!(stored(&memory) == before);
            if why == Trouble::Newer {
                a.says("last used by a newer version of the toolkit");
                assert!(!text.contains("was not"), "{text}");
                // In a browser that message has "Reload", which no other one may take away.
                for other in ["Open the library", "Open the recycle bin"] {
                    assert_eq!(a.buttons(other), 0, "{text}");
                }
            } else {
                a.says("because another window is using the library. Try again.");
                assert!(!text.contains("still in"), "nobody knows that: {text}");
            }
        }
    }
}

/// The storage is cleared while the window is open, and what comes next is something new, or another look of a ghost: that works, and it is said what is not
/// there any more. In a library that somebody has emptied by hand nothing is said.
#[test]
fn a_cleared_storage_is_noticed_by_what_comes_next() {
    let dir = Folder::new("bin-cleared");
    let gone = "What you had stored is not on this computer any more";
    for (is_cleared, is_look) in [(true, false), (true, true), (false, false), (false, true)] {
        let memory = Memory::default();
        let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
        let mut kept = memory.0.lock().expect("the memory");
        if is_cleared {
            (kept.index, kept.files) = Default::default();
        } else {
            let index = kept.index.as_mut().expect("a list");
            let all = index.items.iter().map(Item::meant).collect();
            index.apply(&Edit::Delete(all), 1).expect("deletes");
        }
        drop(kept);
        if is_look {
            let edit = Edit::Look(vec![("a".repeat(40), Some(json!({ "skin": 3 })))]);
            a.app.desk.library.change(edit, None);
        } else {
            a.app
                .loader
                .load_path(&a.w.ctx, dir.file("More.bin", &ghost(Drive::Circle, 500)));
        }
        a.load();
        assert_eq!(
            a.w.text.contains(gone),
            is_cleared,
            "{is_look}\n{}",
            a.w.text
        );
        if !is_look {
            assert_eq!(a.kept_names(), ["More"]);
        }
    }
}

/// "Put all back" does not fill the library with older versions of saves that are there. One by itself comes, as somebody wants just that.
#[test]
fn older_versions_stay_when_all_is_put_back() {
    let dir = Folder::new("bin-versions");
    let mut a = App::with([1280, 900], Box::new(Memory::default()));
    for tracks in [&["ONE"][..], &["ONE", "TWO"], &["ONE", "TWO", "MORE"]] {
        a.open(&dir.file("Summer.sav", &with_tracks(tracks)));
    }
    a.open(&dir.file("Lap.bin", &ghost(Drive::Circle, 300)));
    a.move_named("Lap");
    a.page_of(&pages::Act::OpenBin);
    a.press("Put all back");
    a.load();
    a.says("\"Lap\" is back. 2 other versions of saves stay in the recycle bin.");
    assert_eq!((a.saves().len(), a.binned().len()), (1, 2));
    // The save is there itself, and comes back with the rest: the versions stay all the same.
    a.move_named("Lap");
    a.bin_save(1);
    a.page_of(&pages::Act::OpenBin);
    a.press("Put all back");
    a.load();
    a.says("1 save and 1 ghost are back. 2 other versions of saves stay in the recycle bin.");
    // One by itself.
    let one = a.index().binned().next().expect("in the bin").meant();
    a.app.act(&pages::Act::PutBack(vec![one]), &a.w.ctx);
    a.load();
    a.says("\"Summer\" is back.");
    assert_eq!((a.saves().len(), a.binned().len()), (2, 1));
    // Without the save, all that is left of it comes.
    let of_it = a.index().kept().filter(|i| i.kind == "save");
    let of_it = of_it.map(Item::meant).collect();
    a.app.desk.library.change(Edit::Delete(of_it), None);
    a.load();
    a.move_named("Lap");
    a.page_of(&pages::Act::OpenBin);
    a.press("Put all back");
    a.load();
    a.says("1 save and 1 ghost are back.");
    assert!(a.binned().is_empty());
}

/// Of several, one is damaged: the others go and come all the same, and its name is said.
#[test]
fn a_damaged_one_is_named() {
    let dir = Folder::new("bin-damaged");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    for name in ["Lap", "Dash", "Summer"] {
        a.move_named(name);
    }
    let file = a.index().binned().nth(1).expect("in the bin").file.clone();
    memory
        .0
        .lock()
        .expect("the memory")
        .files
        .insert(file, b"something else".to_vec());
    a.page_of(&pages::Act::OpenBin);
    a.press("Put all back");
    a.load();
    a.says("1 save and 1 ghost are back. \"Dash\" is damaged and stays in the recycle bin.");
    assert_eq!((a.binned().len(), a.kept_names().len()), (1, 3));
    a.press("Delete for good…");
    a.frames(2);
    a.says("Delete \"Dash\" for good?");
}

/// "Put all back" stops where the library is full, and says of which things.
#[test]
fn putting_back_stops_where_it_is_full() {
    let dir = Folder::new("bin-put-full");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    a.move_named("Lap");
    a.move_named("Dash");
    {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        let more = many(MAX_KEPT - 3, 0).items.into_iter();
        for mut i in more {
            i.id = format!("x{}", i.id);
            index.items.push(i);
        }
    }
    a.app.desk.library.load();
    a.load();
    a.page_of(&pages::Act::OpenBin);
    a.press("Put all back");
    a.load();
    assert_eq!(a.binned().len(), 1);
    let left = a.binned()[0].clone();
    a.says(&format!(
        "\"{left}\" stays in the recycle bin: your library is full, with 1000 things."
    ));
}

/// Deleted out of the bin while it is still open: that is said, and nothing goes on saying that it is in the bin.
#[test]
fn a_deleted_save_can_still_be_open() {
    let dir = Folder::new("bin-still-open");
    let mut a = App::with([1280, 900], Box::new(Memory::default()));
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
    a.app.desk.library.choose(false);
    a.load();
    a.open(&dir.file("Summer.sav", &with_tracks(&["ONE", "TWO"])));
    a.press("Don't keep it");
    a.load();
    a.says("Your save is in the recycle bin, and open until you close this window.");
    let newest = a.index().binned().find(|i| i.how() == how::NOT_KEPT);
    let newest = newest.expect("in the bin").meant();
    a.app.act(&pages::Act::AskDelete(vec![newest]), &a.w.ctx);
    a.frames(2);
    a.press("Delete it for good");
    a.load();
    a.says("\"Summer\" is deleted. It is still open until you close this window.");
    assert!(
        !a.w.text.contains("is in the recycle bin, and open"),
        "{}",
        a.w.text
    );
    assert_eq!(a.saves(), ["s1x Summer open"]);
}

/// Ghosts that are only open are closed when somebody takes them off their track, with the message and the way back that Close has. The list of ghosts speaks
/// of the bin only where something goes there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ghosts_that_are_only_open_come_back_from_the_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    a.drive(130);
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(140);
    let look = json!({ "ghosts": "g3", "skin": 5, "colour": "#40c0ff", "name": "Mine" });
    a.call("ghosts.set", look);
    a.rest();
    a.go_to_ghosts();
    let say = |a: &mut App, ghosts: Json, words: &str| {
        a.call("ghosts.select", json!({ "ghosts": ghosts }));
        a.rest();
        assert_eq!(a.buttons(words), 1, "{words}\n{}", a.w.text);
    };
    say(&mut a, json!(["g1", "g2"]), "Move to the bin");
    say(
        &mut a,
        json!(["g1", "g2", "gold"]),
        "Move 2 of them to the bin",
    );
    say(
        &mut a,
        json!(["g1", "g2", "g3"]),
        "Move 2 to the bin, remove 1",
    );
    // Both kinds at once are one removal: one message, and one way back for all of it.
    let looks = |a: &App| [1, 2, 3].map(|n| a.app.host.studio().read().look_of(n));
    let was = looks(&a);
    let all = ["Drive 1", "Drive 2", "Mine"];
    a.press("Move 2 to the bin, remove 1");
    a.rest();
    a.says("2 ghosts are in the recycle bin, and 1 ghost that was not stored is closed.");
    assert_eq!((a.app.desk.notices.len(), a.buttons("Undo")), (1, 1));
    assert!(a.on_track().is_empty() && a.app.desk.ghosts.is_empty());
    assert_eq!(a.binned(), ["Drive 1", "Drive 2"]);
    a.press("Undo");
    a.rest();
    assert!(
        a.names_there() == all && looks(&a) == was,
        "{:?}",
        a.on_track()
    );
    assert_eq!((a.binned().len(), a.unsaved()), (0, vec!["Mine".into()]));
    assert!(a.app.desk.notices.is_empty(), "{}", a.w.text);
    // Something else is removed after that: the message is about the last action, and still nobody loses the one that is in no bin.
    a.call("ghosts.remove", json!({ "ghosts": ["g1", "g3"] }));
    a.rest();
    a.says("\"Drive 1\" is in the recycle bin, and 1 ghost that was not stored is closed.");
    a.call("ghosts.remove", json!({ "ghosts": "g2" }));
    a.rest();
    a.says("\"Drive 2\" is in the recycle bin.");
    a.says("Closed. It was not stored.");
    for _ in 0..2 {
        a.press("Undo");
        a.rest();
    }
    assert_eq!(
        (a.names_there(), a.binned()),
        (
            vec!["Drive 2".into(), "Mine".into()],
            vec!["Drive 1".into()]
        )
    );
    // The library says no: what is kept is said to be there, and the other one can still come back.
    let bin = a.index().binned().map(Item::meant).collect();
    a.app.act(&pages::Act::PutBack(bin), &a.w.ctx);
    a.rest();
    a.app.desk.notices.clear();
    assert_eq!(a.names_there(), all);
    memory.0.lock().expect("the memory").on_forget = Some(Trouble::Busy);
    a.call("ghosts.remove", json!({ "ghosts": "own" }));
    a.rest();
    a.says("They are still in your library.");
    a.says("Closed. It was not stored.");
    memory.0.lock().expect("the memory").on_forget = None;
    a.app.desk.library.load();
    a.rest();
    a.undo_key();
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2", "Mine"]);
    assert!(!a.w.text.contains("Closed.") && a.binned().is_empty());

    // Alone, and with the message's own Undo, while its track is not open any more: as it was, with its looks.
    let was = a.app.host.studio().read().look_of(3);
    a.call("ghosts.remove", json!({ "ghosts": "g3" }));
    a.rest();
    a.says("Closed. It was not stored.");
    assert!(!a.w.text.contains("in the recycle bin."), "{}", a.w.text);
    a.track("des/easy/1");
    a.press("Undo");
    a.rest();
    a.track("sta/practice/0");
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2", "Mine"]);
    let number = a.on_track()[2].0;
    assert_eq!(a.app.host.studio().read().look_of(number), was);
    assert_eq!(a.unsaved(), ["Mine"]);
}

/// A removal fails, and before the list is read again somebody removes more: those of the first that were only open still have a message.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_removals_do_not_forget_each_others_ghosts() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    a.drive(130);
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(140);
    a.drive(150);
    memory.0.lock().expect("the memory").on_forget = Some(Trouble::Busy);
    a.call("ghosts.remove", json!({ "ghosts": ["g1", "g3"] }));
    a.frames(1);
    // The store has said no by now, and nobody has heard it yet.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let shut = memory.shut();
    memory.0.lock().expect("the memory").on_forget = None;
    a.frames(2);
    a.call("ghosts.remove", json!({ "ghosts": ["g2", "g4"] }));
    a.frames(2);
    assert!(a.on_track().is_empty() && a.app.desk.ghosts.is_empty());
    drop(shut);
    a.rest();
    assert_eq!(a.binned(), ["Drive 2"], "the first one has failed");
    for _ in 0..4 {
        if a.buttons("Undo") > 0 {
            a.press("Undo");
            a.rest();
        }
    }
    let there = a.names_there();
    for name in ["Drive 2", "Drive 3", "Drive 4"] {
        assert!(there.iter().any(|n| n == name), "{name}: {there:?}");
    }
}

/// A program keeps a run of the person's, and undoes that, or keeps it once more with other buttons: what is stored stays as it is, each time.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_program_that_keeps_a_run_takes_nothing_away() {
    let mut a = with_game(&Memory::default());
    a.drive(300);
    a.call("runs.add", json!({ "of": "g1", "open": true }));
    a.rest();
    let press = |from: i32| {
        json!({ "run": "g2", "from_step": 0, "to_step": 200, "buttons": ["left"],
            "presses": [{ "button": "left", "from_step": from, "to_step": from + 20 }] })
    };
    a.call("runs.set_presses", press(60));
    a.rest();
    let by = |a: &App, who: Caller, name: &str, params: Json| {
        let done = a.app.host.shell().session().call(who, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    let keep = || json!({ "run": "g2" });
    // Undone, changed and kept again, all before the library has a turn: then it has to do with two files at once.
    let again = |a: &mut App, who: Caller, from: i32| {
        by(a, who, "edit.undo", json!({}));
        by(a, who, "runs.set_presses", press(from));
        by(a, who, "runs.keep", keep());
        a.rest();
    };
    by(&a, SCRIPT, "runs.keep", keep());
    a.rest();
    assert_eq!((a.names_kept().len(), a.binned().len()), (2, 0));
    let first = a.items()[1].file.clone();
    let has = |a: &App, file: &str| a.items().iter().any(|i| i.file == file);
    by(&a, SCRIPT, "edit.undo", json!({}));
    a.rest();
    assert!(has(&a, &first) && a.binned().is_empty(), "undone");
    by(&a, SCRIPT, "edit.redo", json!({}));
    a.rest();
    again(&mut a, SCRIPT, 100);
    assert!(has(&a, &first) && a.binned().is_empty(), "stored again");
    // The person does the same: then the one before goes into the bin, which says why.
    by(&a, SCRIPT, "edit.undo", json!({}));
    a.rest();
    by(&a, Caller::Person, "runs.keep", keep());
    a.rest();
    let kept = a.items().len();
    again(&mut a, Caller::Person, 140);
    let how: Vec<&str> = a.index().binned().map(Item::how).collect();
    assert_eq!((how, a.items().len()), (vec![how::REPLACED], kept));
    assert!(has(&a, &first), "that was not the one before");
}

/// Ctrl+Z, and the library says no to the way into the bin: the drive is kept there still, so nobody warns that it is lost.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_could_not_be_moved_is_not_called_lost() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    memory.0.lock().expect("the memory").on_forget = Some(Trouble::Busy);
    a.undo_key();
    a.says("Drive 1 was undone. Still in your library.");
    assert_eq!(
        (a.names_kept(), a.unsaved()),
        (vec!["Drive 1".into()], vec![])
    );
    assert_eq!(
        a.app.host.unsaved(),
        Vec::<String>::new(),
        "closing the window asks nothing"
    );
    // The same for one that a program has undone, which goes nowhere.
    memory.0.lock().expect("the memory").on_forget = None;
    a.press("Bring it back");
    a.rest();
    assert_eq!(
        (a.names_kept(), a.names_there()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
}

/// With thousands of things nobody goes through the list in every picture, neither on a track nor on the page of the bin.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_long_list_is_not_gone_through_in_every_frame() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for i in 0..4 {
        a.drive(80 + i);
    }
    a.undo_key();
    a.app.desk.notices.clear();
    a.app.desk.page = Page::Views;
    a.rest();
    let count = |a: &mut App| {
        a.turns(3);
        LOOKED_THROUGH.with(|n| n.set(0));
        a.turns(20);
        LOOKED_THROUGH.with(std::cell::Cell::get)
    };
    assert_eq!(count(&mut a), 0, "on the track");
    a.app.act(&pages::Act::OpenBin, &a.w.ctx);
    assert_eq!(count(&mut a), 0, "on the page of the bin");
    let lists = a.app.desk.library.lists;
    a.turns(20);
    assert_eq!(a.app.desk.library.lists, lists, "nor is it read again");
}

/// Out of the library at once, without the bin: also only after the question. The save is closed with it.
#[test]
fn deleting_without_the_bin_asks_as_well() {
    let dir = Folder::new("bin-beside");
    for ticked in [true, false] {
        let memory = Memory::default();
        let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
        a.app.desk.library.choose(ticked);
        a.load();
        a.page_of(&pages::Act::OpenLibrary);
        if ticked {
            a.press("More");
            a.frames(2);
        }
        // The last row is the model's.
        a.press("Delete for good…");
        a.frames(2);
        a.says(&format!("Delete \"car.nsbmd\" for good? {FOREVER}"));
        assert_eq!(a.kept_names().len(), 4);
        a.press("Delete it for good");
        a.load();
        let id = a.app.desk.saves[0].id;
        a.app
            .act(&pages::Act::Delete(pages::Thing::Save(id)), &a.w.ctx);
        a.frames(2);
        a.press("Delete it for good");
        a.load();
        a.says("\"Summer\" is deleted.");
        assert!(a.saves().is_empty() && a.app.desk.single.is_none() && a.binned().is_empty());
        assert_eq!(a.kept_names(), ["Lap", "Dash"]);
        // The bin works without the box, and what comes back is kept.
        a.move_named("Lap");
        assert_eq!(a.binned(), ["Lap"]);
        a.press("Undo");
        a.load();
        a.says("\"Lap\" is back.");
        assert_eq!(a.kept_names(), ["Lap", "Dash"]);
        assert_eq!(a.app.desk.library.keeps(), ticked);
    }
}

/// What a program does with ghosts on their track changes nothing that is stored, and takes nothing away that is not. What the person does, does.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_program_changes_nothing_that_is_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.drive(120);
    a.drive(140);
    let before = stored(&memory);
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2"]);
    let by = |a: &App, who: Caller, name: &str, params: Json| {
        let mut session = a.app.host.shell().session();
        session.call(who, name, params).map(drop)
    };
    let own = || json!({ "ghosts": ["g1", "g2"] });
    let calls = [
        ("ghosts.set", json!({ "ghosts": "g1", "name": "Mine now" })),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
        ("ghosts.remove", own()),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
        ("edit.undo", json!({})),
        ("ghosts.remove", json!({ "ghosts": "own" })),
    ];
    for (name, params) in calls {
        by(&a, SCRIPT, name, params).unwrap_or_else(|e| panic!("{name}: {e}"));
        a.rest();
        assert!(stored(&memory) == before, "{name}");
        assert!(!a.w.text.contains("in the recycle bin"), "{name}");
        // They are not brought back against its will either, and nobody warns: they are kept.
        assert_eq!(a.unsaved(), Vec::<String>::new(), "{name}");
    }
    assert!(a.on_track().is_empty() && a.names_kept().len() == 2);
    // There again in the library, for the person.
    a.go_to_library();
    a.press("Watch it");
    a.rest();
    assert_eq!(a.on_track().len(), 1);
    drop(a);
    // The next time both are there, by their own names.
    let mut a = with_game(&memory);
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2"]);
    // A name of the program's is not the library's; the person's next one is.
    by(
        &a,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "Again" }),
    )
    .expect("renames");
    a.rest();
    assert_eq!(
        (a.names_there()[0].as_str(), a.names_kept()[0].as_str()),
        ("Again", "Drive 1")
    );
    a.call("ghosts.set", json!({ "ghosts": "g1", "name": "Sunday" }));
    a.rest();
    assert_eq!(a.names_kept()[0], "Sunday");

    // A drive that is only open is not lost with its place on the track.
    a.app.desk.library.choose(false);
    a.rest();
    a.drive(160);
    assert_eq!(a.unsaved(), ["Drive 3"]);
    by(&a, SCRIPT, "ghosts.remove", json!({ "ghosts": "g3" })).expect("removes");
    a.rest();
    assert_eq!((a.on_track().len(), a.app.desk.ghosts.len()), (2, 1));
    assert_eq!(a.app.host.unsaved(), ["Drive 3"], "closing the window asks");
    // The person removes one: it goes into the bin, and only that.
    a.call("ghosts.remove", json!({ "ghosts": "g2" }));
    a.rest();
    assert_eq!(
        (a.names_kept(), a.binned()),
        (vec!["Sunday".into()], vec!["Drive 2".into()])
    );
    // Nor does a program bring it back out of the bin.
    let _ = by(&a, SCRIPT, "edit.undo", json!({}));
    a.rest();
    assert_eq!(a.binned(), ["Drive 2"]);
    // Not even one that it has taken off the track itself, and that the person has moved there since: that is on the track again, and in the bin.
    by(&a, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" })).expect("removes");
    a.rest();
    a.move_named("Sunday");
    a.rest();
    by(&a, SCRIPT, "edit.undo", json!({})).expect("undoes");
    a.rest();
    // Its own Drive 3 has come back the same way before.
    assert_eq!(a.names_there(), ["Sunday", "Drive 3"]);
    assert_eq!(a.binned(), ["Sunday", "Drive 2"]);
    assert!(a.names_kept().is_empty());
    a.call("ghosts.follow", json!({ "ghost": "g1" }));
    a.rest();
    a.press("Ghosts (5)");
    a.rest();
    a.press("Put it back");
    a.rest();
    assert_eq!(a.names_kept(), ["Sunday"], "the person does");
    // There is no command that would reach the library.
    let changes = tmds_session::specs().filter(|s| s.name.starts_with("library."));
    let changes: Vec<_> = changes.collect();
    assert!(!changes.is_empty());
    for s in changes {
        assert_eq!(s.changes(), "nothing", "{}", s.name);
    }
}

/// Deleted for good, neither Ctrl+Z nor doing again nor "Bring it back" brings it. Before that, each of them does.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_brings_back_what_is_deleted() {
    for undone in [false, true] {
        let memory = Memory::default();
        let mut a = with_game(&memory);
        a.drive(120);
        a.drive(140);
        let take = |a: &mut App| {
            if undone {
                a.undo_key();
                a.says("Drive 2 was undone. In the recycle bin.");
            } else {
                a.call("ghosts.remove", json!({ "ghosts": "g2" }));
                a.rest();
                a.says("\"Drive 2\" is in the recycle bin.");
            }
            assert_eq!(
                (a.names_kept(), a.binned()),
                (vec!["Drive 1".into()], vec!["Drive 2".into()])
            );
        };
        take(&mut a);
        a.call(if undone { "edit.redo" } else { "edit.undo" }, json!({}));
        a.rest();
        assert_eq!(
            (a.names_kept(), a.names_there()),
            (a.names_there(), a.names_kept())
        );
        assert!(a.binned().is_empty() && a.names_kept().len() == 2);
        take(&mut a);
        a.empty_the_bin();
        assert_eq!(stored(&memory).1.len(), 2, "the game and one ghost");
        a.app.desk.page = Page::Views;
        a.rest();
        assert!(!a.w.text.contains("was undone"), "{}", a.w.text);
        for _ in 0..4 {
            a.call("edit.undo", json!({}));
            a.rest();
            assert!(!a.names_there().contains(&"Drive 2".to_owned()));
        }
        for _ in 0..6 {
            a.call("edit.redo", json!({}));
        }
        a.rest();
        assert_eq!(
            (a.names_there(), a.names_kept()),
            (vec!["Drive 1".into()], vec!["Drive 1".into()])
        );
        assert_eq!(stored(&memory).1.len(), 2);
    }
}

/// One that is on its track without being kept stays there when its entry in the bin is deleted. From then on it is only here, and that is said.
#[test]
#[ignore = "needs TMDS_ROM"]
fn deleting_does_not_reach_what_is_still_open() {
    let mut a = with_game(&Memory::default());
    a.drive(120);
    a.press("Don't keep it");
    a.rest();
    a.says("Drive 1 is in the recycle bin.");
    assert_eq!(a.unsaved(), Vec::<String>::new());
    a.empty_the_bin();
    a.app.desk.page = Page::Views;
    a.rest();
    a.says("Drive 1 is a ghost now, and not stored on this device.");
    assert_eq!(
        (a.names_there(), a.unsaved()),
        (vec!["Drive 1".into()], vec!["Drive 1".into()])
    );
    a.press("Keep it on this device");
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1"]);
}

/// The box is unticked, and the drives were kept before: off the track they go into the bin, and Ctrl+Z brings them back into the library.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_box_does_not_change_the_bin() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    for i in 0..3 {
        a.drive(80 + i);
    }
    let before = a.items();
    a.app.desk.library.choose(false);
    a.rest();
    // All at once is one step, one message, and one change of the list.
    let changes = || memory.0.lock().expect("the memory").changes;
    let so_far = changes();
    a.call("ghosts.remove", json!({ "ghosts": "own" }));
    a.rest();
    a.says("3 ghosts are in the recycle bin.");
    assert!(a.items().is_empty());
    assert_eq!(changes(), so_far + 1);
    assert_eq!(a.unsaved(), Vec::<String>::new());
    a.undo_key();
    let now: Vec<Item> = a.items().iter().map(Item::unmarked).collect();
    assert!(now == before && a.on_track().len() == 3);
    assert!(!a.w.text.contains("in the recycle bin"));
    // Tidied away, another track, and back out of the bin: they are there when their track is opened.
    a.call("ghosts.remove", json!({ "ghosts": "own" }));
    a.rest();
    a.track("des/easy/1");
    a.press("Undo");
    a.rest();
    a.says("3 ghosts are back.");
    a.track("sta/practice/0");
    assert_eq!(a.names_there(), ["Drive 1", "Drive 2", "Drive 3"]);
}

/// Its track, and whether it was the fastest there, are in the message and in the question.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_fastest_is_spoken_of() {
    let dir = Folder::new("bin-fastest");
    let mut a = with_game(&Memory::default());
    for (name, m) in [("Slow.bin", Medal::Silver), ("Fast.bin", Medal::Gold)] {
        a.open(&dir.file(name, &medal("sta/practice/0", m)));
        a.rest();
    }
    // As long as they are somebody's, neither is "your fastest".
    let fast = a.items().into_iter().find(|i| i.name == "Fast");
    a.app.remove(&pages::Thing::Stored(fast.expect("kept").id));
    a.rest();
    a.says("\"Fast\" is in the recycle bin.");
    assert!(!a.w.text.contains("your fastest"));
    a.press("Undo");
    a.rest();
    for (number, ..) in a.on_track() {
        a.app
            .host
            .studio()
            .wish(tmds_session::Wish::Mine(number, true));
    }
    a.rest();
    a.app.desk.notices.clear();
    let bin = |a: &mut App, name: &str| {
        let id = a
            .items()
            .into_iter()
            .find(|i| i.name == name)
            .expect("kept")
            .id;
        a.app.remove(&pages::Thing::Stored(id));
        a.rest();
    };
    bin(&mut a, "Slow");
    assert!(!a.w.text.contains("your fastest"));
    a.app.desk.notices.clear();
    a.app.act(&pages::Act::OpenBin, &a.w.ctx);
    a.turns(2);
    a.press("Put back");
    a.rest();
    bin(&mut a, "Fast");
    a.says("\"Fast\" is in the recycle bin. It was your fastest on Stadium A1.");
    a.app.desk.notices.clear();
    a.turns(2);
    a.press("Delete for good…");
    a.turns(2);
    a.says(
        "on Stadium A1. None that you have stored there is faster. Nobody can bring it back after that.",
    );
    // A faster one is there again: then that is not so any more, and nobody says it.
    a.app.desk.notices.clear();
    let fast = a.index().binned().next().expect("in the bin").meant();
    a.app
        .act(&pages::Act::PutBack(vec![fast.clone()]), &a.w.ctx);
    a.rest();
    bin(&mut a, "Slow");
    a.app.desk.notices.clear();
    let slow = a.index().binned().next().expect("in the bin").meant();
    a.app.act(&pages::Act::AskDelete(vec![slow]), &a.w.ctx);
    a.turns(2);
    a.says("Delete \"Slow\" for good? 0:18.44 on Stadium A1. Nobody can bring it back after that.");
    let fast = a.items()[0].id.clone();
    let how = crate::library::index::how::MOVED;
    let by = crate::library::index::by::PERSON;
    let items = vec![(fast, a.items()[0].file.clone())];
    a.app
        .desk
        .library
        .change(Edit::Move { items, how, by }, None);
    a.rest();
    a.says("Delete \"Slow\" for good? 0:18.44 on Stadium A1. None that you have stored there is faster.");
    a.app.desk.notices.clear();
    a.turns(2);
    a.press("Empty the bin…");
    a.turns(2);
    a.says("Delete 2 ghosts for good? Ghosts of Stadium A1. Your fastest on Stadium A1, ");
}

/// One window has the question open while the other one puts things back and moves others in: only what was in the question goes, and is still there.
#[test]
fn two_windows_at_the_bin() {
    let place = Place::new("bin-windows");
    let dir = Folder::new("bin-windows-files");
    let mut a = some(place.open(), [1280, 900], &dir);
    a.move_named("Lap");
    a.move_named("Dash");
    let mut b = App::with([1280, 900], place.open());
    b.load();
    assert_eq!(b.binned(), ["Lap", "Dash"]);
    a.page_of(&pages::Act::OpenBin);
    a.press("Empty the bin…");
    a.frames(2);
    a.says("Delete 2 ghosts for good?");
    b.page_of(&pages::Act::OpenBin);
    let lap = b.index().items[0].meant();
    b.app.act(&pages::Act::PutBack(vec![lap]), &b.w.ctx);
    b.load();
    b.move_named("car.nsbmd");
    a.press("Delete them for good");
    a.load();
    a.says("\"Dash\" is deleted. 1 had been put back by another window, and is still there.");
    assert_eq!(
        (a.kept_names(), a.binned()),
        (
            vec!["Lap".into(), "Summer".into()],
            vec!["car.nsbmd".into()]
        )
    );
    // The other one has a question about something that is gone by now, and a message that offers it.
    b.move_named("Lap");
    b.page_of(&pages::Act::OpenBin);
    b.app.act(
        &pages::Act::AskDelete(vec![b.index().items[0].meant()]),
        &b.w.ctx,
    );
    b.frames(2);
    b.says("Delete \"Lap\" for good?");
    a.comes_back();
    a.empty_the_bin();
    b.comes_back();
    assert!(!b.w.text.contains("for good?"), "{}", b.w.text);
    b.says("Nothing is in it.");
    // Something is put back that another window has just deleted.
    a.move_named("Summer");
    b.comes_back();
    assert_eq!(b.binned(), ["Summer"]);
    a.empty_the_bin();
    b.press("Put back");
    b.load();
    b.says("\"Summer\" is not there any more: another window has deleted it for good.");
    assert!(b.binned().is_empty() && b.kept_names().is_empty());
}

/// Whatever the storage says no to, nothing is lost, and it is said what has not happened and where the thing still is.
#[test]
fn storage_that_fails_loses_nothing() {
    let dir = Folder::new("bin-fails");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 900], &dir);
    a.move_named("Dash");
    let fails = |why| memory.0.lock().expect("the memory").on_forget = why;
    let before = stored(&memory);
    for (why, said) in [
        (Trouble::Full, "this device has no room left at all"),
        (Trouble::TooMany, "as long as it can be"),
        (Trouble::Busy, "another window is using the library"),
        (Trouble::Damaged, "it was damaged"),
        (Trouble::Refused, "may not change its folder"),
    ] {
        a.app.desk.notices.clear();
        a.app.desk.library.load();
        a.load();
        fails(Some(why));
        a.move_named("Lap");
        a.says(said);
        a.says("It was not moved to the recycle bin");
        a.says("It is still in your library.");
        // Where moving cannot work, deleting is offered; first comes the question.
        let offers = matches!(why, Trouble::Full | Trouble::TooMany | Trouble::Damaged);
        assert_eq!(a.buttons("Delete for good…") > 0, offers, "{why:?}");
        a.app.desk.notices.clear();
        let bin = a.index().binned().map(Item::meant).collect::<Vec<_>>();
        a.app.act(&pages::Act::PutBack(bin.clone()), &a.w.ctx);
        a.load();
        a.says("It is still in the recycle bin.");
        a.app.desk.notices.clear();
        a.app.act(&pages::Act::AskDelete(bin), &a.w.ctx);
        a.frames(2);
        a.press("Delete it for good");
        a.load();
        a.says("It was not deleted");
        assert!(stored(&memory) == before, "{why:?}");
        fails(None);
    }
    // And afterwards all of it works.
    a.app.desk.library.load();
    a.load();
    a.move_named("Lap");
    assert_eq!(a.binned(), ["Lap", "Dash"]);
    // It is off the list, but its bytes could not be removed yet: that is said, and nothing brings it back.
    fails(Some(Trouble::Left));
    a.page_of(&pages::Act::OpenBin);
    a.press("Delete for good…");
    a.frames(2);
    a.press("Delete it for good");
    a.load();
    a.says("the copy is still on this device");
    fails(None);
    // No room for a new one: what the bin holds is said, and nobody touches it.
    memory.0.lock().expect("the memory").on_keep = Some(Trouble::Full);
    a.open(&dir.file("More.bin", &ghost(Drive::Circle, 500)));
    a.says("There is no room to keep this file on this device.");
    a.says("The recycle bin holds ");
    assert_eq!(a.binned().len(), 2);
    a.press("Open the recycle bin");
    a.frames(2);
    assert_eq!(a.app.desk.page, Page::Bin);
}

/// What is not to be kept any more is open, and in the bin. The page says both, and closing it leaves it there.
#[test]
fn something_can_be_open_and_in_the_bin() {
    let dir = Folder::new("bin-open");
    let memory = Memory::default();
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.open(&dir.file("Lap.bin", &ghost(Drive::Circle, 300)));
    a.press("Don't keep it");
    a.load();
    a.says("Your ghost is in the recycle bin now. It is open until you close this window.");
    a.page_of(&pages::Act::OpenLibrary);
    a.says("open, and in the recycle bin");
    assert!(!a.w.text.contains("not stored"));
    a.press("Close");
    a.load();
    a.says("\"Lap\" is in the recycle bin.");
    assert!(a.app.desk.ghosts.is_empty() && a.binned() == ["Lap"]);
    a.press("Undo");
    a.load();
    assert_eq!(a.kept_names(), ["Lap"]);
    // The bin is emptied: then it is only open.
    let id = a.index().items[0].id.clone();
    a.page_of(&pages::Act::OpenLibrary);
    a.app.want(id, flow::Want::LetGo);
    a.load();
    a.app.desk.notices.clear();
    a.empty_the_bin();
    a.page_of(&pages::Act::OpenLibrary);
    a.says("not stored");
    a.press("Close");
    a.load();
    a.says("Closed. It was not stored.");
    assert!(stored(&memory).1.is_empty());
}

fn many(kept: usize, binned: usize) -> Index {
    let new = |n: usize| NewItem {
        kind: GHOST,
        name: format!("Ghost {n}"),
        file: bin_name(&n.to_string()),
        len: 1000,
        source: None,
        ghost: None,
        on: None,
        look: None,
        from: None,
        by_itself: false,
    };
    let mut index = Index::of((0..kept + binned).map(new), 1);
    let items = index.items[..binned].iter().map(Item::meant).collect();
    let (how, by) = (how::MOVED, by::PERSON);
    let edit = Edit::Move { items, how, by };
    index.apply(&edit, 2).expect("moves");
    index.gone.clear();
    index
}

/// A full library says so, and what helps: moving things to the bin, or emptying that. The new one stays open and is offered as a file.
#[test]
fn a_full_library_says_what_helps() {
    let dir = Folder::new("bin-full");
    let file = dir.file("More.bin", &ghost(Drive::Circle, 500));
    for (index, said) in [
        (
            many(MAX_KEPT, 3),
            "Your library is full: it has 1000 things. Move some to the recycle bin, and there is room again.",
        ),
        (
            many(500, MAX_ITEMS - 500),
            "4500 of its 5000 things are in the recycle bin, and only emptying that makes room.",
        ),
    ] {
        let memory = Memory::default();
        memory.0.lock().expect("the memory").index = Some(index);
        let mut a = App::with([1280, 900], Box::new(memory.clone()));
        a.load();
        a.open(&file);
        a.says(said);
        assert!(a.app.desk.ghosts.len() == 1 && stored(&memory).1.is_empty());
        assert_eq!(a.buttons("Keep it"), 0);
    }
    // One less, and it fits.
    let memory = Memory::default();
    memory.0.lock().expect("the memory").index = Some(many(MAX_KEPT - 1, 3));
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.load();
    a.open(&file);
    a.says("Your ghost is stored on this device.");
}

/// Each row costs time in every picture, so not all are there at once; but the buttons at the top mean all of them.
#[test]
fn a_long_bin_is_shown_in_parts() {
    let memory = Memory::default();
    memory.0.lock().expect("the memory").index = Some(many(1, 250));
    let mut a = App::with([1280, 20_000], Box::new(memory.clone()));
    a.load();
    a.page_of(&pages::Act::OpenBin);
    a.says("250 ghosts, 245 KB.");
    a.says("150 more are not shown.");
    assert_eq!(a.buttons("Put back"), 100);
    a.press("Show more");
    a.frames(2);
    assert_eq!(a.buttons("Put back"), 200);
    a.press("Empty the bin…");
    a.frames(2);
    a.says("Delete 250 ghosts for good?");
}

/// "Don't keep it" in the message that has just added a save deletes it: it was never meant to be there. One that was here before is not deleted by that,
/// and neither is one that came out of the bin.
#[test]
fn only_what_has_just_come_is_deleted_at_once() {
    let dir = Folder::new("bin-just");
    let save = dir.file("Summer.sav", &with_tracks(&["ONE"]));
    let memory = Memory::default();
    let mut a = App::with([1280, 900], Box::new(memory.clone()));
    a.open(&save);
    a.press("Don't keep it");
    a.load();
    a.says("Your save is no longer stored.");
    assert!(stored(&memory).1.is_empty() && a.binned().is_empty());
    a.press("Keep it");
    a.load();
    a.move_named("Summer");
    a.app.desk.notices.clear();
    a.open(&save);
    a.says("Your save is open, and stored on this device.");
    assert_eq!(
        (a.kept_names(), a.binned()),
        (vec!["Summer".into()], vec![])
    );
    a.press("Don't keep it");
    a.load();
    a.says("Your save is in the recycle bin, and open until you close this window. It holds player names there, too.");
    assert_eq!(
        (a.binned(), stored(&memory).1.len()),
        (vec!["Summer".into()], 1)
    );
}

/// An exported library does not have the bin, and says so. Added again, it brings back what is in the bin as it was there.
#[test]
fn an_exported_library_and_the_bin() {
    let dir = Folder::new("bin-export");
    let memory = Memory::default();
    let mut a = some(Box::new(memory.clone()), [1280, 1200], &dir);
    let export = |a: &mut App| {
        a.page_of(&pages::Act::OpenLibrary);
        a.press("Export my library…");
        a.frames(2);
        let says = a.w.text.contains("Nor is what is in the recycle bin");
        a.press("Save the file…");
        a.load();
        (a.app.desk.saver.saved.pop().expect("a file").1, says)
    };
    let (whole, says) = export(&mut a);
    assert!(!says);
    a.move_named("Lap");
    let (part, says) = export(&mut a);
    assert!(says);
    let kinds = |zip: Vec<u8>| {
        let things = crate::library::bundle::Bundle::read(zip);
        let things = things.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(things.left_out, 0);
        let mut all: Vec<&str> = things.things.iter().map(|t| t.new.kind).collect();
        all.sort_unstable();
        all.join(" ")
    };
    assert_eq!(kinds(part), "ghost model save");
    let zip = dir.file("whole.zip", &whole);
    a.app.desk.notices.clear();
    a.open(&zip);
    a.says("Added from the library: 1 ghost. 3 things were here already.");
    assert_eq!((a.kept_names().len(), a.binned().len()), (4, 0));
    assert_eq!(a.kept_names()[0], "Lap", "in its place");
}

/// "Forget everything" names what is in the bin, and takes it along; and after emptying the bin neither a name nor a hash is left.
#[test]
fn nothing_is_left_of_what_is_deleted() {
    start_logging();
    let read = logged().len();
    let dir = Folder::new("bin-left");
    let bytes = ghost(Drive::Circle, 700);
    let own = sha1_smol::Sha1::from(&bytes).digest().to_string();
    let words = [
        FILE.to_owned(),
        own.clone(),
        bin_name(&own),
        rules::source(FILE),
    ];
    for everything in [false, true] {
        let place = Place::new("bin-left-library");
        let mut a = App::with([1280, 900], place.open());
        a.open(&dir.file(&format!("{FILE}.bin"), &bytes));
        a.open(&dir.file("Summer.sav", &with_tracks(&["ONE"])));
        let name = a.kept_names()[0].clone();
        assert!(name.contains(FILE));
        a.move_named(&name);
        a.says("in the recycle bin.");
        let list = String::from_utf8(
            place
                .files()
                .into_iter()
                .find(|f| f.0 == "library.json")
                .expect("a list")
                .1,
        );
        assert!(list.expect("text").contains("\"was\""));
        a.page_of(&pages::Act::OpenLibrary);
        if everything {
            a.press("Forget everything…");
            a.frames(2);
            a.says("Forget 1 save, delete 1 ghost in the recycle bin for good, and close everything? Drives that you have not saved as files are gone for good then.");
            assert_eq!(a.binned().len(), 1, "not before the answer");
            a.press("Yes, forget everything");
            a.load();
            let names: Vec<String> = place.files().into_iter().map(|f| f.0).collect();
            assert_eq!(names.len(), 2, "{names:?}");
        } else {
            a.press("Open the bin");
            a.frames(2);
            a.press("Delete for good…");
            a.frames(2);
            a.press("Delete it for good");
            a.load();
            a.app.desk.notices.clear();
            a.frames(2);
        }
        for (file, bytes) in place.files() {
            let text = format!("{file} {}", String::from_utf8_lossy(&bytes));
            for word in &words {
                assert!(!text.contains(word.as_str()), "it is in {file}");
            }
        }
        assert!(!a.w.text.contains(FILE), "nor on the screen");
    }
    let log = logged();
    assert!(!log[read..].contains(FILE), "nor in the log");
}

/// On a platform track the drive with fewer retries is the best, also if it takes longer.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_best_on_a_platform_track_is_spoken_of() {
    use crate::tracks::drive_tests::platform::drive_of;
    let memory = Memory::default();
    let mut a = with_game(&memory);
    a.track("pla/practice/0");
    let all = drive_of("pla/practice/0");
    let has_x = |(_, b): &(usize, Vec<String>)| b.iter().any(|b| b == "x");
    let last = all.iter().rposition(has_x).expect("it goes back");
    // Whatever is before X, behind it the car stands at the checkpoint: one drive waits there for ten seconds, the other one presses X once more.
    // In real time, as somebody drives: what is driven step by step is nobody's best.
    let waits = vec![(600, vec![])];
    let again = vec![(1, vec!["x".to_owned()]), (1, vec![])];
    for before in [waits, again] {
        a.call("drive.start", json!({}));
        a.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        let whole = [&all[..last], &before, &all[last..]].concat();
        let held = crate::test_drive::buttons(&whole);
        let mut session = a.app.host.shell().session();
        assert!(crate::test_drive::follow(&mut session, &held, None));
        drop(session);
        a.call("drive.stop", json!({}));
        a.rest();
    }
    let facts: Vec<_> = a
        .items()
        .iter()
        .map(|i| i.ghost.clone().expect("read"))
        .collect();
    let retries: Vec<_> = facts.iter().map(|f| f.retries).collect();
    assert_eq!(retries, [Some(2), Some(3)]);
    assert!(facts[1].time > 0 && facts[0].time > facts[1].time);
    let ids: Vec<String> = a.items().into_iter().map(|i| i.id).collect();
    a.app.desk.notices.clear();
    a.app.remove(&pages::Thing::Stored(ids[1].clone()));
    a.rest();
    a.says("\"Drive 2\" is in the recycle bin.");
    assert!(!a.w.text.contains("It was your"), "{}", a.w.text);
    let back = a.index().binned().next().expect("there").meant();
    a.app.act(&pages::Act::PutBack(vec![back]), &a.w.ctx);
    a.rest();
    a.app.desk.notices.clear();
    a.app.remove(&pages::Thing::Stored(ids[0].clone()));
    a.rest();
    a.says("\"Drive 1\" is in the recycle bin. It was your best on Platform A1.");
    let best = a.index().binned().next().expect("there").meant();
    a.app.act(&pages::Act::AskDelete(vec![best]), &a.w.ctx);
    a.turns(2);
    a.says("Delete \"Drive 1\" for good? 2 retries, ");
    a.says("on Platform A1. None that you have stored there is better.");

    // The version that is on the site has written the list since, and does not know retries. Whoever opens it now reads the files once, that in the bin,
    // too, and the list has them again.
    let of = |memory: &Memory| -> Vec<Option<u32>> {
        let kept = memory.0.lock().expect("the memory");
        let items = kept.index.iter().flat_map(|i| &i.items);
        let ghosts = items.filter(|i| i.own_kind() == GHOST);
        ghosts.map(|i| i.ghost.as_ref()?.retries).collect()
    };
    let strip = |memory: &Memory| {
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        index.generation += 1;
        for i in &mut index.items {
            if let Some(facts) = &mut i.ghost {
                facts.retries = None;
            }
        }
    };
    let both = [Some(2), Some(3)];
    assert_eq!(of(&memory), both);
    drop(a);
    strip(&memory);
    assert_eq!(of(&memory), [None, None]);
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(of(&memory), both);
    let best = a.index().binned().next().expect("there").meant();
    a.app.act(&pages::Act::AskDelete(vec![best]), &a.w.ctx);
    a.turns(2);
    a.says("Delete \"Drive 1\" for good? 2 retries, ");
    a.says("None that you have stored there is better.");
    // An old tab does it again, beside this window. Its files are not needed any more: they are gone from the store, and it knows all the same.
    let files = std::mem::take(&mut memory.0.lock().expect("the memory").files);
    strip(&memory);
    a.app.desk.library.load();
    a.rest();
    assert_eq!(of(&memory), both);
    memory.0.lock().expect("the memory").files = files;
    assert!(a.app.desk.unread.is_empty());
}
