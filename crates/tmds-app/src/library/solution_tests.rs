//! Solutions of puzzles that are built here, for the library (`docs/studio/more-tracks.md` 3.7): it knows them by their name, whoever has built them, tells them from
//! the puzzle and from races with the same blocks, and says which puzzle a ghost belongs to whose solution is not here.

use super::*;
use crate::library::ghost::Facts;
use crate::test_drive::BUILT;

const PUZZLE: &str = "puz/practice/0";

impl App {
    /// Ten blocks from the start to the finish, by whoever it is. The solution's name.
    fn solve(&mut self, who: Caller) -> TrackSource {
        let call = |name: &str, params: Json| {
            let done = self.app.host.shell().session().call(who, name, params);
            done.unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        let track = call("build.solve", json!({ "puzzle": PUZZLE }))["track"].clone();
        let one = |b: &tmds_core::build::Block| json!({ "block": format!("sta/0x{:02x}", b.id), "cell": b.cell, "rotation": b.turn });
        let blocks: Vec<Json> = crate::test_drive::blocks_of(BUILT)
            .iter()
            .map(one)
            .collect();
        call("build.place", json!({ "track": track, "blocks": blocks }));
        self.rest();
        let session = self.app.host.shell().session();
        let s = session.state();
        let kit = s.building.kit().expect("the game");
        let number = track
            .as_str()
            .and_then(|t| t[1..].parse().ok())
            .expect("a number");
        let record = s.building.record(number).expect("its record");
        kit.source(s.doc.built(number).expect("it"), record)
    }

    fn drive_the_solution(&mut self) {
        self.take_the_wheel();
        let held = crate::test_drive::buttons_of(BUILT);
        let is_there = crate::test_drive::follow(&mut self.app.host.shell().session(), &held, None);
        assert!(is_there, "it does not get to the finish");
        self.roll_out();
    }
}

impl App {
    /// *Drive* in the builder, to the finish and until the car has rolled out.
    fn drive_in_the_builder(&mut self) {
        self.press("Drive");
        self.turn_until("the wheel", |a| {
            a.app.host.studio().read().drive.wheel().is_some()
        });
        self.turns(2);
        let held = crate::test_drive::buttons_of(BUILT);
        let is_there = crate::test_drive::follow(&mut self.app.host.shell().session(), &held, None);
        assert!(is_there, "it does not get to the finish");
        self.roll_out();
        self.says("Puzzle solved");
    }

    /// One more block somewhere beside the road: another layout, on which the same drive gets to the finish.
    fn another_layout(&mut self, x: usize) {
        let block = json!({ "block": "sta/0x01", "cell": [x, 0, 2], "rotation": 0 });
        self.call("build.place", json!({ "track": "t1", "blocks": [block] }));
        self.rest();
    }

    fn generation(&self) -> u64 {
        let index = self.app.desk.library.index();
        index.expect("a list").generation
    }
}

/// In the builder, too: in the game that drive is the puzzle. It has its card, and nobody is raced; each layout has its own, and what is written is written once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_builders_drive_on_a_solution_is_stored() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.solve(Caller::Person);
    a.call("build.open", json!({ "track": "t1" }));
    a.rest();
    a.drive_in_the_builder();
    a.says("Stored as Drive 1");
    a.says("Next puzzle");
    for never in ["Against", "Watch it", "your best", "Keep it"] {
        assert!(!a.w.text.contains(never), "{never}: {}", a.w.text);
    }
    a.press("Back to building");
    a.rest();
    a.says("Solved in 0:10.75");
    let item = a.items().remove(0);
    let facts = item.ghost.as_ref().expect("a ghost");
    assert_eq!(item.on.as_deref(), Some(track.name().as_str()));
    assert_eq!((facts.kind, facts.going), (Some(RaceKind::Puzzle), Some(0)));
    assert!(item.is_untouched_drive() && a.app.host.unsaved().is_empty());

    // Nothing goes on being written, and it is no try.
    a.app.store_the_last();
    a.rest();
    let before = a.generation();
    a.seconds(3.0);
    a.rest();
    assert_eq!(a.generation(), before);
    let index = a.app.desk.library.index().expect("a list");
    assert_eq!(index.tries(&track.name()), 0);

    // With another block it is another track, and the first drive is still there.
    a.another_layout(2);
    a.drive_in_the_builder();
    a.says("Stored as Drive 2");
    a.press("Back to building");
    a.rest();
    let on: Vec<Option<String>> = a.items().into_iter().map(|i| i.on).collect();
    assert_eq!(on[0].as_deref(), Some(track.name().as_str()));
    assert!(
        on[1]
            .as_ref()
            .is_some_and(|t| t.starts_with("puz/practice/0/"))
            && on[1] != on[0]
    );

    // Without the storing it is as it was: only the time stays, and nobody is asked.
    a.app.host.studio().want_finished_stored(false);
    a.another_layout(4);
    a.drive_in_the_builder();
    assert!(!a.w.text.contains("tored as"), "{}", a.w.text);
    a.says("Your best time stays with this solution.");
    a.press("Back to building");
    a.rest();
    assert_eq!(a.names_kept(), ["Drive 1", "Drive 2"]);
    assert_eq!(a.app.host.unsaved(), Vec::<String>::new());
}

fn puzzle_drive(n: usize, print: u8, time: u32, facts: &Facts) -> NewItem {
    let print = [print; 20];
    let hex: String = print.iter().map(|b| format!("{b:02x}")).collect();
    let bytes = format!("a solution's drive {n}");
    NewItem {
        kind: GHOST,
        name: format!("Drive {n}"),
        file: sha1_smol::Sha1::from(&bytes).digest().to_string(),
        len: bytes.len() as u64,
        source: None,
        block: None,
        pack: None,
        ghost: Some(Facts {
            time,
            track: Some(crate::library::ghost::Print(print)),
            ..facts.clone()
        }),
        on: Some(format!("{PUZZLE}/{hex}")),
        look: None,
        from: Some(DRIVE),
        by_itself: true,
    }
}

/// All solutions of a puzzle are one track when room is made, also those that are laid out otherwise by now: else each would keep its ten best, and nobody could
/// clear them away. The puzzle's best never goes, nor what was the best once, nor the first; nor any drive on the puzzle as it is given. What goes is in the bin,
/// with its file, and comes back with one click.
#[test]
#[ignore = "needs TMDS_ROM"]
fn all_solutions_of_a_puzzle_make_room_as_one_track() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    // As it is given: slower than all that follow.
    a.track(PUZZLE);
    a.take_the_wheel();
    let all = crate::tracks::drive_tests::platform::drive_of(PUZZLE);
    let held = crate::test_drive::buttons(&all);
    let is_there = crate::test_drive::follow(&mut a.app.host.shell().session(), &held, None);
    assert!(is_there);
    a.roll_out();
    a.call("drive.stop", json!({}));
    a.rest();
    let given = a.items().remove(0);
    assert_eq!(given.on.as_deref(), Some(PUZZLE));
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let index = kept.index.as_mut().expect("a list");
        let facts = given.ghost.expect("a ghost");
        let mut keep = |new: NewItem| {
            let n = new.name.trim_start_matches("Drive ").to_owned();
            let bytes = format!("a solution's drive {n}").into_bytes();
            kept.files.insert(new.file.clone(), bytes);
            index.apply(&Edit::Keep(new), 1).expect("keeps");
        };
        // The first, one that was the best then, the best, and then each a little slower. Every one of them on a layout that is gone.
        for (n, time) in [(2, 90_000), (3, 70_000), (4, 50_000)] {
            keep(puzzle_drive(n, n as u8, time, &facts));
        }
        for n in 5..=20 {
            keep(puzzle_drive(n, n as u8, 60_000 + n as u32, &facts));
        }
        // One that a version has written which does not know the kind, and one without a name, that the start tells.
        let mut no_kind = puzzle_drive(21, 21, 61_000, &facts);
        no_kind.ghost.as_mut().expect("a ghost").kind = None;
        keep(no_kind);
        let no_name = puzzle_drive(22, 22, 61_001, &facts);
        keep(NewItem {
            on: None,
            ..no_name
        });
        // The fastest, but with going back: it takes no place from the best.
        let mut went_back = puzzle_drive(23, 23, 40_000, &facts);
        went_back.ghost.as_mut().expect("a ghost").going = Some(1);
        keep(went_back);
        // And one of another puzzle, the only one there.
        let mut other = puzzle_drive(24, 24, 99_000, &facts);
        other.on = other.on.map(|t| t.replace(PUZZLE, "puz/easy/0"));
        keep(other);
    }
    let mut a = with_game(&memory);
    a.track("des/easy/1");
    let names = a.names_kept();
    assert_eq!(names.len(), 24);
    // The ten best are 4 to 13. 1 is on the puzzle as it is given.
    let goes: Vec<String> = (14..=23).map(|n| format!("Drive {n}")).collect();
    let can_go = |a: &App| -> Vec<String> {
        let all = a.app.untouched_drives().into_iter();
        all.map(|i| i.name).collect()
    };
    assert_eq!(can_go(&a), goes);
    a.app.offer_room();
    a.turns(3);
    a.says("Move your 10 oldest untouched drives to the recycle bin?");
    a.says("All your solutions of one puzzle count as one track.");
    a.says("Drive 14 \u{b7} 0:14.65 \u{b7} a solution of Puzzle A1");
    assert!(!a.w.text.contains("more stay"), "{}", a.w.text);
    a.press("Move them to the bin");
    a.rest();
    let now = a.names_kept();
    assert_eq!(now.len(), 14);
    assert!(goes.iter().all(|n| !now.contains(n)));
    let index = a.app.desk.library.index().expect("a list");
    assert_eq!(index.binned().count(), 10);
    // Nothing is deleted: each still has its bytes, under the name that it has in the bin.
    {
        let kept = memory.0.lock().expect("the memory");
        let items = &kept.index.as_ref().expect("a list").items;
        assert!(items.iter().all(|i| kept.files.contains_key(&i.file)));
    }
    let before = a.generation();
    a.seconds(1.0);
    a.rest();
    assert_eq!((can_go(&a), a.generation()), (Vec::new(), before));
    a.press("Undo");
    a.rest();
    let mut back = a.names_kept();
    let mut names = names;
    back.sort();
    names.sort();
    assert_eq!(back, names);
}

/// Raced, it is hunted like any other track, by its own name; and neither the puzzle nor a race with the same blocks has any of it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_on_a_solution_is_the_solutions() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.solve(Caller::Person);
    assert!(
        track.name().starts_with("puz/practice/0/"),
        "{}",
        track.name()
    );
    // The free copy of it: the same blocks and the same fingerprint.
    a.on_built(track);
    a.call("build.copy", json!({ "of": track.name() }));
    a.rest();
    a.drive_the_solution();
    a.says("Your first time here: 0:10.75");
    a.says("Stored as Drive 1");
    a.call("drive.stop", json!({}));
    a.rest();
    let item = a.items().remove(0);
    let kind = item.ghost.as_ref().and_then(|g| g.kind);
    assert_eq!(
        (item.on.as_deref(), kind),
        (Some(track.name().as_str()), Some(RaceKind::Puzzle))
    );
    assert_eq!(
        (a.names_there(), a.best_here().1),
        (vec!["Drive 1".to_owned()], true)
    );
    a.go_to_library();
    a.says("your solution of Puzzle A1");
    a.says("Solution of Puzzle A1 \u{b7}");
    a.track(PUZZLE);
    assert_eq!((a.names_there(), a.best_here().1), (Vec::new(), false));
    let race = TrackSource::custom(
        tmds_core::tracks::CustomSource::Layout(track.layout.expect("a layout")),
        tmds_core::pieces::Environment::Stadium,
        false,
    );
    a.on_built(race);
    assert_eq!((a.names_there(), a.best_here().1), (Vec::new(), false));
    drop(a);

    // The next time, out of the library onto it.
    let mut a = with_game(&memory);
    a.app.watch(&item.file);
    a.rest();
    assert_eq!(
        (a.open_race(), a.watched()),
        (track.name(), Some("Drive 1".to_owned()))
    );

    // Its time is in the solution as well, as if it had been driven in the builder.
    let time = |a: &App| {
        let session = a.app.host.shell().session();
        let s = session.state();
        let record = s.building.record(1).expect("t1");
        record
            .best(track.layout.expect("a layout"))
            .map(|b| b.time_raw)
    };
    assert_eq!(time(&a), item.ghost.as_ref().map(|g| g.time));

    // With another block it is another one: this ghost is on an earlier state of it.
    let last = json!({ "block": "sta/0x02", "cell": [12, 0, 9] });
    a.call("build.remove", json!({ "track": "t1", "blocks": [last] }));
    a.track(PUZZLE);
    a.app.watch(&item.file);
    a.turns(3);
    a.rest();
    // It has the layout in its own file, so it can be watched all the same, and by whatever else was driven there.
    assert_eq!(
        (a.open_race(), a.watched()),
        (track.name(), Some("Drive 1".to_owned()))
    );
    a.says("As it was laid out when this was driven.");
    a.says("Go on building");
    a.go_to_library();
    a.says("an earlier state of your solution of Puzzle A1");
    drop(a);

    // An older version has written the list and dropped what it does not know. The file is read once, and it goes on like that.
    {
        let mut kept = memory.0.lock().expect("the memory");
        let items = &mut kept.index.as_mut().expect("a list").items;
        for facts in items.iter_mut().filter_map(|i| i.ghost.as_mut()) {
            assert!(crate::library::laid_out::given_away(facts).is_some());
            facts.more.clear();
            facts.kind = None;
        }
    }
    let mut a = with_game(&memory);
    a.app.watch(&item.file);
    a.rest();
    assert_eq!(
        (a.open_race(), a.watched()),
        (track.name(), Some("Drive 1".to_owned()))
    );
    drop(a);

    // Without a layout anywhere it is said what it is, also where the list does not know the kind any more.
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let items = &mut kept.index.as_mut().expect("a list").items;
        let i = items.iter_mut().find(|i| i.file == item.file).expect("it");
        let bare = tmds_sim::ghost::to_give_away(&kept.files[&i.file]).expect("a layout");
        let facts = i.ghost.as_mut().expect("a ghost");
        facts.more.clear();
        facts.kind = None;
        i.file = sha1_smol::Sha1::from(&bare).digest().to_string();
        i.len = bare.len() as u64;
        kept.files.insert(i.file.clone(), bare);
    }
    let mut a = with_game(&memory);
    let file = a.items()[0].file.clone();
    a.app.watch(&file);
    a.turns(3);
    a.says("It was driven on a solution of yours as that was before you changed it.");
    a.go_to_library();
    a.says("on an earlier state of your solution \"Puzzle A1, my solution\"");
}

/// The layout is for the person's own library: the blocks that a puzzle gives are the game's. A file and a whole library go out without it, and a program gets
/// none either. What was given away and comes back is known. The version that is live reads the file with the layout like any other.
#[test]
#[ignore = "needs TMDS_ROM"]
fn no_layout_of_a_solution_leaves_the_library() {
    use crate::library::laid_out::{is_read_by_the_live_version, layout_in};
    let dir = Folder::new("solution-out");
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.solve(Caller::Person);
    a.on_built(track);
    a.drive_the_solution();
    a.call("drive.stop", json!({}));
    a.rest();
    let item = a.items().remove(0);
    let stored = memory.0.lock().expect("the memory").files[&item.file].clone();
    let layout = layout_in(&stored).expect("the layout");
    assert_eq!(Some(layout.fingerprint()), track.layout);
    let facts = item.ghost.as_ref().expect("a ghost");
    assert!(is_read_by_the_live_version(&stored, facts));
    let has_it = |bytes: &[u8]| {
        bytes
            .windows(layout.bytes().len())
            .any(|w| w == layout.bytes())
    };
    assert!(has_it(&stored));

    let number = a.on_track()[0].0;
    let file = a.app.host.studio().read().file_of(number).expect("a file");
    assert!(!has_it(&file) && layout_in(&file).is_none());
    let got = a.call(
        "ghosts.export",
        json!({ "ghost": format!("g{number}"), "to": "return" }),
    );
    let got = got["bytes"].as_str().and_then(tmds_session::from_base64);
    assert_eq!(got.expect("a file"), file);
    // Its buttons are in it as before.
    let ghost = tmds_core::ghosts::Ghost::decode(&file).expect("a ghost");
    let tmds_sim::ghost::Extra::Good(block) = tmds_sim::ghost::read_extra(&file, &ghost) else {
        panic!("our part is gone");
    };
    assert!(!block.buttons.is_empty() && block.not_in_one_go() == Some(0));

    a.open(&dir.file("Again.ghost", &file));
    a.rest();
    a.says("You already have this file.");
    assert_eq!(a.items().len(), 1);

    a.go_to_library();
    a.press("Export my library\u{2026}");
    a.turns(2);
    a.press("Save the file\u{2026}");
    a.rest();
    let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
    assert!(!has_it(&zip));
    // Here nothing of it is new, and nothing has changed.
    a.open(&dir.file("all.zip", &zip));
    a.rest();
    assert_eq!(a.items().len(), 1);
    assert_eq!(a.items()[0].file, item.file);
    // The first published version of the library renames it, and drops that there is a layout. The next visit reads it once, and the drive is known again when it comes back.
    drop(a);
    {
        use crate::library::live::index as old;
        let mut kept = memory.0.lock().expect("the memory");
        let index = kept.index.as_mut().expect("a list");
        let list = old::Index::parse(&index.to_json());
        let mut list = list.unwrap_or_else(|e| panic!("{e:?}"));
        let (id, file) = item.meant();
        let name = "Mine".into();
        list.apply(&old::Edit::Rename { id, file, name }, 3)
            .unwrap_or_else(|e| panic!("{e:?}"));
        *index = Index::parse(&list.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
    }
    let mut a = with_game(&memory);
    a.rest();
    assert_eq!(a.items()[0].ghost, item.ghost, "with all that it had");
    a.open(&dir.file("Once more.ghost", &file));
    a.rest();
    a.says("You already have this file.");
    assert_eq!(a.items().len(), 1);
    // Elsewhere the drive is there with all but that.
    let mut b = with_game(&Memory::default());
    b.open(&dir.file("all.zip", &zip));
    b.rest();
    let there = b.items().remove(0);
    let facts = there.ghost.as_ref().expect("a ghost");
    assert_eq!(there.on.as_deref(), Some(track.name().as_str()));
    assert!(crate::library::laid_out::given_away(facts).is_none() && there.file != item.file);
    b.app.watch(&there.file);
    b.rest();
    assert_eq!(
        (b.open_race(), b.watched()),
        (track.name(), Some("Drive 1".to_owned())),
        "the solution has come along"
    );
}

/// Ten better ones on older layouts: the best on the solution as it is now stays all the same, since that is the one to race.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_best_on_the_present_layout_makes_no_room() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.solve(Caller::Person);
    let print = track.layout.expect("a layout");
    a.on_built(track);
    a.drive_the_solution();
    a.call("drive.stop", json!({}));
    a.rest();
    a.app.store_the_last();
    a.rest();
    let real = a.items().remove(0);
    drop(a);
    {
        let mut kept = memory.0.lock().expect("the memory");
        let kept = &mut *kept;
        let index = kept.index.as_mut().expect("a list");
        let facts = real.ghost.expect("a ghost");
        let mut keep = |new: NewItem| {
            let n = new.name.trim_start_matches("Drive ").to_owned();
            let bytes = format!("a solution's drive {n}").into_bytes();
            kept.files.insert(new.file.clone(), bytes);
            index.apply(&Edit::Keep(new), 1).expect("keeps");
        };
        // The real one, 0:10.75, is the first. Ten faster ones on layouts that are gone, and then three on the present one.
        for n in 2..=11 {
            keep(puzzle_drive(n, n as u8, 40_000 - n as u32, &facts));
        }
        for (n, time) in [(12, 47_000), (13, 45_500), (14, 46_000)] {
            let mut new = puzzle_drive(n, 0, time, &facts);
            new.on = Some(track.name());
            let facts = new.ghost.as_mut().expect("a ghost");
            facts.track = Some(crate::library::ghost::Print(print));
            keep(new);
        }
        // The first one was slower: it stays as the first, and is not the best here.
        let first = index.items.iter_mut().find(|i| i.file == real.file);
        let facts = first.and_then(|i| i.ghost.as_mut()).expect("the first");
        facts.time = 60_000;
    }
    let mut a = with_game(&memory);
    a.track("des/easy/1");
    let all = a.app.untouched_drives().into_iter();
    let goes: Vec<String> = all.map(|i| i.name).collect();
    assert_eq!(goes, ["Drive 12", "Drive 14"]);
}

/// Somebody else has only the ghost: they are told which puzzle it is, by the place where the car starts. With the solution it can be watched.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_ghost_without_its_solution_says_which_puzzle() {
    let dir = Folder::new("solution");
    let mut a = with_game(&Memory::default());
    let track = a.solve(Caller::Person);
    a.on_built(track);
    a.drive_the_solution();
    a.call("drive.stop", json!({}));
    a.rest();
    let number = a.on_track()[0].0;
    // As it is given away: without the layout.
    let ghost = a.app.host.studio().read().file_of(number).expect("a file");
    let solution = a.app.host.shell().session().track_file(1).expect("a file");

    let mut b = with_game(&Memory::default());
    b.open(&dir.file("Anna.ghost", &ghost));
    b.rest();
    b.says("It was driven on a solution of Puzzle A1 that isn't here.");
    assert!(!b.sees("Watch it"));
    b.go_to_library();
    b.says("on a solution of Puzzle A1 that isn't here");
    // As with a library in a file.
    let brought = b.app.host.shell().session().bring_track(&solution);
    brought.expect("a track");
    b.rest();
    let items = b.items();
    b.app.watch(&items[0].file);
    b.rest();
    assert_eq!(
        (b.open_race(), b.watched()),
        (track.name(), Some("Anna".to_owned()))
    );
}

/// What a program builds in the app is one as well, for the library and on the list.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_programs_solution_is_one() {
    let memory = Memory::default();
    let mut a = with_game(&memory);
    let track = a.solve(Caller::Connection(3));
    assert!(track.layout.is_some() && track.puzzle().is_some());
    a.go_to_library();
    a.says("Solution of Puzzle A1 \u{b7}");
    a.on_built(track);
    a.press("Tracks");
    // The list glides there.
    a.seconds(1.0);
    // On the list below its puzzle, and nobody takes it for the person's own.
    a.says("A program's solution\n10 blocks \u{b7} not driven yet");
    a.drive_the_solution();
    a.call("drive.stop", json!({}));
    a.rest();
    assert_eq!(a.items()[0].on.as_deref(), Some(track.name().as_str()));
    assert_eq!(a.names_there(), ["Drive 1"]);
    drop(a);
    let mut a = with_game(&memory);
    a.on_built(track);
    assert_eq!(a.names_there(), ["Drive 1"]);
}

/// Each puzzle can be told by where a ghost's car starts, and by nothing else in its file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_puzzle_is_known_by_its_start() {
    let mut a = with_game(&Memory::default());
    let all = TrackSource::with_track_table().into_iter();
    let all: Vec<TrackSource> = all.filter(|t| t.puzzle().is_some()).collect();
    assert_eq!(all.len(), 15);
    for (i, t) in all.iter().enumerate() {
        a.track(&t.name());
        a.drive(90);
        let number = u32::try_from(i + 1).expect("few");
        let file = a.app.host.studio().read().file_of(number).expect("a file");
        let crate::library::ghost::Look::Ghost(mut facts) = crate::library::ghost::look(&file)
        else {
            panic!("no ghost");
        };
        // As if something had been built there.
        facts.track = Some(crate::library::ghost::Print([7; 20]));
        let said = a.app.solution_of(&facts, None);
        let title = tmds_session::track_title(t);
        assert_eq!(said, Some(format!("a solution of {title}")));
        assert_eq!(
            a.app.why_not_here(&facts, None),
            format!(
                "It was driven on a solution of {title} that isn't here. It can be watched as soon as that solution is in your library."
            )
        );
    }
}
