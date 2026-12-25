//! Puzzles in the builder, with the game's own blocks and somebody's mouse, keys and fingers (`docs/studio/more-tracks.md` 3.5). A part of `builder_tests.rs`.
//! With `TMDS_PICTURES_OUT`, a folder, the windows are written there. They show the game: not for the repository.

use tmds_core::build::Block;
use tmds_core::pieces::Role;
use tmds_core::tracks::{TrackKind, TrackSource};
use tmds_session::heard::BuildSound as Cue;

use super::*;
use crate::test_drive::{BUILT, blocks_of, buttons_of};
use crate::tracks::build::words;

const A1: &str = "puz/practice/0";

fn all_puzzles() -> Vec<TrackSource> {
    let all = TrackSource::with_track_table().into_iter();
    all.filter(|t| t.kind == TrackKind::Puzzle).collect()
}

impl Site {
    /// Beside a puzzle.
    fn beside(w: Window, puzzle: &str) -> Self {
        let mut s = Self { v: rom_view(&w), w };
        s.frames(2);
        s.v.select(puzzle).expect("a puzzle");
        s.frames(30);
        s
    }

    fn solving(w: Window, puzzle: &str) -> Self {
        let mut s = Self::beside(w, puzzle);
        s.press(words::SOLVE);
        s.frames(3);
        s.wait();
        s
    }

    fn given(&self) -> Vec<Block> {
        self.work().puzzle().expect("a puzzle").given.clone()
    }

    /// How many are left of each block, in the order of the bar.
    fn left(&self) -> Vec<(u8, usize, usize)> {
        let w = self.work();
        let left = |id| w.solves.as_ref().expect("a puzzle").left_of(id);
        let stock = &w.puzzle().expect("a puzzle").stock;
        stock
            .iter()
            .map(|s| (s.id, left(s.id), usize::from(s.count)))
            .collect()
    }

    fn name_of(&self, id: u8) -> String {
        let found = self.v.builder.names.iter().find(|n| n.id == id);
        found.expect("a block").name.clone()
    }

    /// The middle of a block, on the ground.
    fn at_block(&self, b: Block) -> egui::Pos2 {
        let c = b.cell.map(f32::from);
        self.place([c[0] * 32.0, c[1] * 8.0 + 1.0, c[2] * 32.0])
    }

    /// Those of the file, by command.
    fn build(&mut self, blocks: &[Block]) {
        let one = |b: &Block| json!({ "block": format!("sta/0x{:02x}", b.id), "cell": b.cell, "rotation": b.turn });
        let all: Vec<_> = blocks.iter().map(one).collect();
        self.call("build.place", json!({ "blocks": all }));
        self.frames(3);
    }

    fn drive_to_the_finish(&mut self, held: &[tmds_session::Buttons], goes_back: Option<usize>) {
        self.frames(3);
        assert!(self.drives(), "{}", self.w.text);
        for _ in 0..2000 {
            if self.v.playback.state().drive.wheel().is_some() {
                break;
            }
            self.frames(1);
        }
        let mut session = self.w.host.shell().session();
        assert!(crate::test_drive::follow(&mut session, held, goes_back));
        drop(session);
        for _ in 0..600 {
            if self.says("Drive again") {
                return;
            }
            self.frames(1);
        }
        panic!("no card:\n{}", self.w.text);
    }

    fn picture(&mut self, name: &str) {
        let Some(folder) = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty()) else {
            return;
        };
        if self.w.render_state.is_none() {
            return;
        }
        self.frames(12);
        let png = crate::tracks::physics::rom_tests::window_png(&mut self.w, &mut self.v);
        let path = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(path, png).expect("written");
    }
}

/// Every one of them: the road begins at the start, only what the puzzle gives is offered, and what stands there counts as nothing of one's own.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_puzzle_opens_in_the_builder() {
    let mut s = Site::beside(Window::new(None, DESKTOP), A1);
    s.w.ctx.enable_accesskit();
    for t in all_puzzles() {
        let name = t.name();
        s.call("build.solve", json!({ "puzzle": name, "open": true }));
        s.frames(3);
        let given = s.given();
        assert_eq!(s.blocks().len(), given.len(), "{name}");
        assert!(s.left().iter().all(|(_, left, all)| left == all), "{name}");
        let w = s.work();
        let end = w.end.expect("an open end");
        let is_start = |b: &Block| w.catalog().roles_of(b.id).contains(&Role::Start);
        let start = given.iter().find(|b| is_start(b)).expect("a start");
        // On from the start, or from what goes on there already.
        let own = w
            .ends
            .iter()
            .any(|e| w.track.layout.get(e.place) == Some(*start));
        if own {
            assert_eq!(w.track.layout.get(end.place), Some(*start), "{name}");
            const WAYS: [[i32; 2]; 4] = [[0, -1], [-1, 0], [0, 1], [1, 0]];
            assert_eq!(end.onwards(), WAYS[usize::from(start.turn)], "{name}");
        }
        let stock = &w.puzzle().expect("a puzzle").stock;
        assert!(
            w.offers.iter().all(|o| stock.iter().any(|x| x.id == o.id)),
            "{name}"
        );
        assert_eq!(w.hand.is_some(), !w.offers.is_empty(), "{name}");
        for x in stock.clone() {
            let text = format!(
                "{}, {}",
                s.name_of(x.id),
                words::left(x.count.into(), x.count.into())
            );
            assert!(s.w.spoken.contains(&text), "{name}: {text}");
        }
        for never in ["Fits here", "All blocks", "In the real game", "of 126"] {
            assert!(!s.says(never), "{name}: {never}");
        }
    }
    assert_eq!(s.w.problems, Vec::<String>::new());
}

/// From the page beside it to the finish, and to the next one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_is_built_and_driven() {
    let gpu = crate::test_gpu::gpu("a_puzzle_is_built_and_driven");
    let mut s = Site::beside(Window::new(gpu.as_ref(), DESKTOP), A1);
    assert!(
        s.says(words::SOLVE) && !s.says(words::GO_ON_SOLVING),
        "{}",
        s.w.text
    );
    s.picture("solve-1-beside");
    s.press(words::SOLVE);
    s.frames(3);
    s.wait();
    assert!(
        s.says("To solve it, drive from the start to the finish."),
        "{}",
        s.w.text
    );
    assert_eq!(s.left(), [(2, 8, 8), (1, 8, 8)]);
    assert!(s.says("16 of 16 left"));
    s.picture("solve-2-begun");
    // A click puts the first one down, at the start.
    let at = s.on_the_road();
    s.click(at);
    s.wait();
    assert_eq!(s.blocks().len(), 3);
    assert!(s.says("15 of 16 left"), "{}", s.w.text);
    s.picture("solve-3-first");
    s.key(Key::Z, Modifiers::COMMAND);
    s.frames(2);
    assert!(s.says("16 of 16 left"));

    s.build(&blocks_of(BUILT));
    assert!(s.says("6 of 16 left"), "{}", s.w.text);
    s.key(Key::F, Modifiers::NONE);
    s.picture("solve-4-built");
    s.press("Drive");
    let held = buttons_of(BUILT);
    // With going back it counts for nothing.
    s.drive_to_the_finish(&held, Some(400));
    assert!(
        s.says("Not solved yet") && s.says(words::NOT_IN_ONE_GO),
        "{}",
        s.w.text
    );
    s.press("Back to building");
    s.frames(3);
    assert!(s.says("but not in one go"), "{}", s.w.text);
    s.press("Drive");
    s.drive_to_the_finish(&held, None);
    for text in [
        "Puzzle solved",
        "0:10.75",
        "0:00.75 slower than bronze",
        "Next puzzle",
    ] {
        assert!(s.says(text), "{text}:\n{}", s.w.text);
    }
    assert!(!s.says("Keep it"));
    s.picture("solve-5-card");
    s.press("Back to building");
    s.frames(3);
    assert!(
        s.says("Solved in 0:10.75, without a medal."),
        "{}",
        s.w.text
    );
    s.picture("solve-6-solved");

    // On to the next one from the card.
    s.press("Drive");
    s.drive_to_the_finish(&held, None);
    s.press("Next puzzle");
    s.frames(5);
    assert!(!s.drives());
    assert!(s.says("Puzzle A2, my solution"), "{}", s.w.text);
    assert_eq!(
        s.work().puzzle().map(|p| p.source.name()).as_deref(),
        Some("puz/practice/1")
    );
    assert_eq!(s.blocks().len(), s.given().len());

    // Beside the first one there is something to go on with, on the list as well, and nowhere else.
    s.press("< Tracks");
    s.frames(3);
    s.v.select(A1).expect("a puzzle");
    s.frames(20);
    assert!(s.says(words::GO_ON_SOLVING), "{}", s.w.text);
    assert!(
        s.says("Your solution") && s.says("10 blocks \u{b7} 0:10.75, no medal"),
        "{}",
        s.w.text
    );
    assert!(!s.says("Your tracks ("), "{}", s.w.text);
    s.picture("solve-7-again");
    s.press("Your tracks");
    assert!(
        s.says("None yet.") && !s.says("my solution"),
        "{}",
        s.w.text
    );
    s.press("Stadium");
    s.press(words::GO_ON_SOLVING);
    s.frames(3);
    assert_eq!(s.blocks().len(), 12);
    assert_eq!(s.w.problems, Vec::<String>::new());
}

/// It is raced like any other track, with the puzzle's goals, and never as a race with the same blocks.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_solution_is_raced_as_the_puzzle() {
    let mut s = Site::solving(Window::new(None, DESKTOP), A1);
    // With nothing placed that is the puzzle itself.
    s.press("More");
    s.press("Race it");
    s.frames(5);
    let race = |s: &Site| s.v.playback.race().map(|r| r.source.name());
    assert_eq!(race(&s).as_deref(), Some(A1));
    s.press(words::SOLVE);
    s.frames(3);
    s.build(&blocks_of(BUILT));
    s.press("More");
    s.press("Race it");
    s.frames(5);
    let on = race(&s).expect("a race");
    assert!(on.starts_with("puz/practice/0/"), "{on}");
    assert_eq!(s.v.shown_built(), Some(1));
    assert!(
        s.says("Your solution of Puzzle A1") && s.says("Bronze"),
        "{}",
        s.w.text
    );
    assert!(!s.says("Built here"));
    s.press("Build on it");
    s.frames(3);
    assert_eq!(s.blocks().len(), 12);
}

/// What belongs to the puzzle stays, whatever somebody tries; and nobody gets more blocks than there are.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_given_stays_where_it_is() {
    let mut s = Site::solving(Window::new(None, DESKTOP), A1);
    let given = s.given();
    let start = given[0];
    s.key(Key::Escape, Modifiers::NONE);
    s.key(Key::F, Modifiers::NONE);
    s.wait();
    let at = s.at_block(start);
    for _ in 0..2 {
        s.click(at);
        s.wait();
        assert_eq!(s.work().chosen, Some(start));
        assert!(s.work().hand.is_none());
        assert!(s.says(words::GIVEN), "{}", s.w.text);
        assert!(
            !s.says("Remove") && s.says("Drive from here"),
            "{}",
            s.w.text
        );
    }
    s.v.builder.heard.clear();
    s.key(Key::Delete, Modifiers::NONE);
    s.frames(2);
    assert_eq!(s.v.builder.heard, [Cue::NotPossible]);
    assert_eq!(s.blocks().len(), given.len());
    // Another one over it.
    let name = s.name_of(1);
    s.press(&name);
    s.wait();
    s.frame(vec![Event::PointerMoved(at)]);
    s.key(Key::PageUp, Modifiers::NONE);
    s.key(Key::PageDown, Modifiers::NONE);
    s.frames(2);
    assert!(
        s.says("It can't stand on a block that belongs to the puzzle."),
        "{}",
        s.w.text
    );
    s.click(at);
    s.frames(2);
    assert_eq!(s.blocks().len(), given.len());

    // All of one kind are used: it is not in the hand any more, and nobody gets it there.
    s.key(Key::Escape, Modifiers::NONE);
    let row: Vec<Block> = (0..8)
        .map(|i| Block {
            id: 1,
            cell: [2 + i, 0, 2],
            turn: 0,
            own: None,
        })
        .collect();
    s.build(&row[..7]);
    s.press(&name);
    let far = Block {
        cell: [10, 0, 13],
        ..row[0]
    };
    s.key(Key::F, Modifiers::NONE);
    s.wait();
    let at = s.at_block(far);
    s.frame(vec![Event::PointerMoved(at)]);
    s.click(at);
    s.frames(2);
    assert_eq!(s.left()[1], (1, 0, 8));
    assert_ne!(s.work().hand.map(|h| h.id), Some(1));
    s.wait();
    s.press(&name);
    assert!(s.says(words::USED_UP), "{}", s.w.text);
    assert_ne!(s.work().hand.map(|h| h.id), Some(1));
    // Another one is there still, and nothing is said of the first any more.
    s.wait();
    let other = s.name_of(2);
    s.press(&other);
    assert!(!s.says(words::USED_UP), "{}", s.w.text);
    // All of them away, and back.
    s.press(words::CLEAR);
    s.frames(2);
    assert_eq!(s.blocks().len(), given.len());
    assert!(s.says("16 of 16 left"));
    s.key(Key::Z, Modifiers::COMMAND);
    s.frames(2);
    assert_eq!(s.left()[1], (1, 0, 8));
    assert_eq!(s.w.problems, Vec::<String>::new());
}

/// A try from a block of the puzzle has no finish, no time and no medal, and leaves nothing.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_try_from_here_counts_for_nothing() {
    let mut s = Site::solving(Window::new(None, DESKTOP), "puz/easy/0");
    s.key(Key::Escape, Modifiers::NONE);
    s.key(Key::F, Modifiers::NONE);
    s.wait();
    let checkpoint = {
        let w = s.work();
        let is_it = |b: &&Block| w.catalog().roles_of(b.id).contains(&Role::Checkpoint);
        *w.puzzle()
            .expect("a puzzle")
            .given
            .iter()
            .find(is_it)
            .expect("one")
    };
    let at = s.at_block(checkpoint);
    s.click(at);
    s.wait();
    assert_eq!(s.work().chosen, Some(checkpoint));
    s.press("Drive from here");
    s.until_step(30);
    assert!(s.says("Just a try from here."), "{}", s.w.text);
    {
        let state = s.v.playback.state();
        let w = state.drive.wheel().expect("at the wheel");
        assert!(w.is_from_here() && w.score().is_none());
    }
    s.press("Back to building");
    s.frames(3);
    s.key(Key::Escape, Modifiers::NONE);
    assert!(
        s.says("To solve it, drive from the start through every checkpoint"),
        "{}",
        s.w.text
    );
    let state = s.v.playback.state();
    assert!(state.building.record(1).expect("it").times.is_empty());
}

/// On a phone, by finger, held upright and on its side.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_with_a_finger() {
    let gpu = crate::test_gpu::gpu("a_puzzle_with_a_finger");
    for (size, how) in [(PHONE, "upright"), ([844, 390], "aside")] {
        let mut s = Site::beside(Window::new(gpu.as_ref(), size), A1);
        // Below the picture, where nothing has to be opened first.
        s.picture(&format!("solve-phone-{how}-1-beside"));
        s.tap_on(words::SOLVE);
        s.frames(3);
        s.wait();
        assert!(s.says("16 of 16 left"), "{}", s.w.text);
        s.picture(&format!("solve-phone-{how}-2-begun"));
        s.tap_on("Put it here");
        s.wait();
        assert!(s.says("15 of 16 left"), "{}", s.w.text);
        s.tap_on("Put back");
        s.wait();
        let given = s.given()[0];
        s.key(Key::F, Modifiers::NONE);
        s.wait();
        let at = s.at_block(given);
        s.tap(at);
        s.wait();
        assert!(s.says(words::GIVEN), "{}", s.w.text);
        assert!(
            !s.says("Remove") && s.says("Drive from here"),
            "{}",
            s.w.text
        );
        s.picture(&format!("solve-phone-{how}-3-given"));
        s.tap_on("More");
        s.tap_on(words::CLEAR);
        s.frames(2);
        assert!(s.says("16 of 16 left"), "{}", s.w.text);
        s.key(Key::Escape, Modifiers::NONE);
        s.build(&blocks_of(BUILT));
        s.picture(&format!("solve-phone-{how}-4-built"));
        s.tap_on("Drive");
        s.drive_to_the_finish(&buttons_of(BUILT), None);
        assert!(s.says("Next puzzle"));
        s.picture(&format!("solve-phone-{how}-5-card"));
        s.tap_on("Next puzzle");
        s.frames(5);
        assert_eq!(
            s.work().puzzle().map(|p| p.source.name()).as_deref(),
            Some("puz/practice/1")
        );
        assert_eq!(s.w.problems, Vec::<String>::new(), "{how}");
    }
}

/// Whoever leaves a puzzle in the middle of it is back at the puzzle, with the way to go on: their own tracks don't have it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_that_was_left_goes_on() {
    for size in [PHONE, [844, 390], DESKTOP] {
        let mut s = Site::beside(Window::new(None, size), A1);
        if size != DESKTOP {
            crate::phone::has_no_mouse(&s.w.ctx);
            s.frames(3);
        }
        s.tap_on(words::SOLVE);
        s.wait();
        s.v.put_it_down();
        s.wait();
        assert!(s.says("15 of 16 left"), "{}", s.w.text);
        s.call("build.close", json!({}));
        s.frames(5);
        assert!(s.v.builder.work.is_none() && !s.v.own.listed, "{size:?}");
        s.tap_on("Go on building");
        s.wait();
        assert!(s.says("15 of 16 left"), "{size:?}: {}", s.w.text);
    }
}

/// What stands there is told from the rest at a glance, also where it is much. For the pictures, and that the device takes the lines.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn what_is_given_has_its_edges() {
    let gpu = crate::test_gpu::gpu("what_is_given_has_its_edges");
    let mut s = Site::beside(Window::new(gpu.as_ref(), DESKTOP), A1);
    for name in [
        "puz/practice/2",
        "puz/easy/2",
        "puz/medium/1",
        "puz/extreme/2",
    ] {
        s.call("build.solve", json!({ "puzzle": name, "open": true }));
        s.frames(60);
        assert!(s.work().has_edges);
        assert_eq!(s.v.screen.picture.lines.is_empty(), gpu.is_none());
        s.picture(&format!("solve-edges-{}", name.replace('/', "-")));
    }
}

/// Where finished drives are stored, the card says what this one is called, and that it is not stored if that is so.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_card_says_what_the_drive_is_called() {
    use tmds_session::Fate;
    let gpu = crate::test_gpu::gpu("the_card_says_what_the_drive_is_called");
    for (size, how) in [(DESKTOP, "desktop"), (PHONE, "phone")] {
        let mut s = Site::solving(Window::new(gpu.as_ref(), size), A1);
        s.w.host.shell().session().store_finished(true);
        s.build(&blocks_of(BUILT));
        s.press("Drive");
        s.drive_to_the_finish(&buttons_of(BUILT), None);
        let id = {
            let mut session = s.w.host.shell().session();
            let all = session.take_finished();
            assert_eq!(all.len(), 1);
            all[0].id()
        };
        let tell = |s: &mut Site, fate| {
            let mut session = s.w.host.shell().session();
            session.tell_finish(id, "Drive 12", fate);
            drop(session);
            s.frames(3);
        };
        tell(&mut s, Fate::OnlyHere);
        assert!(s.says("Drive 12 is not stored"), "{}", s.w.text);
        tell(&mut s, Fate::Stored);
        assert!(s.says("Stored as Drive 12"), "{}", s.w.text);
        s.picture(&format!("solve-stored-{how}"));
        assert_eq!(s.w.problems, Vec::<String>::new(), "{how}");
    }
}
