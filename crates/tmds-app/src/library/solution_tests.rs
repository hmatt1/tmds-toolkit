//! Solutions of puzzles that are built here, for the library (`docs/studio/more-tracks.md` 3.7): it knows them by their name, whoever has built them, tells them from
//! the puzzle and from races with the same blocks, and says which puzzle a ghost belongs to whose solution is not here.

use super::*;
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

    // With another block it is another one: this ghost is on an earlier state of it.
    let last = json!({ "block": "sta/0x02", "cell": [12, 0, 9] });
    a.call("build.remove", json!({ "track": "t1", "blocks": [last] }));
    a.track(PUZZLE);
    a.app.watch(&item.file);
    a.turns(3);
    a.says("It was driven on a solution of yours as that was before you changed it.");
    a.go_to_library();
    a.says("on an earlier state of your solution \"Puzzle A1, my solution\"");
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
