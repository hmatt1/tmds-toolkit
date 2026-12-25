//! Puzzles as they are given, in the real window: driven over the grass to the finish with the drives of `tmds-oracle/tests/drives`, which go the same way in the
//! game's own code and in the game itself (`docs/studio/more-tracks.md` 3). With `TMDS_PICTURES_OUT`, a folder, the windows are written there. They show the game:
//! not for the repository.

use tmds_core::ghosts::TICK;
use tmds_core::lua::{Evaluated, TableId, Value};
use tmds_core::tracks::{PUZZLE_PROGRESSION_PATH, TrackSource, evaluate_chunk};
use tmds_session::heard::{Heard, Sound};
use tmds_session::{Grade, Retries, Score};
use tmds_sim::ghost::Kind;

use super::platform::{drive_of, held};
use super::*;

const SENTENCE: &str = "The game lets you build the missing blocks first. That comes with the track builder. Without them you may not get to the finish.";

impl Hall {
    fn picture(&mut self, name: &str) {
        assert_no_gpu_errors(&self.v);
        let Some(folder) = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty()) else {
            return;
        };
        let png = super::super::physics::rom_tests::window_png(&mut self.w, &mut self.v);
        let path = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(path, png).expect("written");
    }
}

/// From a puzzle that nobody has driven to a ghost on it: the sentence before the drive, the game's goals, no times at the checkpoints, the finish and its card.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_as_it_is_given_to_the_finish() {
    let Some(shared) = gpu("a_puzzle_as_it_is_given_to_the_finish") else {
        return;
    };
    let mut h = rom_hall(Some(&shared));
    // It has four checkpoints.
    let track = "puz/easy/0";
    h.select(track);
    h.frames(20);
    h.says("Nobody has driven here yet.");
    h.says(SENTENCE);
    h.says("Blocks you get to build with");
    h.picture("puzzle-1-open");

    h.sit_down();
    let mut splits = 0;
    let mut last = None;
    let mut clocks = Vec::new();
    for (n, now) in drive_of(track) {
        h.call_person("drive.hold", held(&now));
        for _ in 0..n {
            h.call_person("drive.step", json!({ "steps": 1 }));
            let d = h.v.playback.state().race_display(None).expect("shown");
            assert_eq!(
                (d.split, d.retries),
                (None, None),
                "the game has none there"
            );
            clocks.push(d.clock);
            let passed = h.wheel(|w| w.last_split().map(|s| s.0.point));
            splits += usize::from(passed != last);
            last = passed;
        }
    }
    let is = h.call("drive.get", json!({}));
    let time = is["finish_time_raw"].as_i64().expect("a finish");
    assert_eq!(
        (&is["won"], &is["counts_respawns"]),
        (&Json::Null, &json!(false))
    );
    assert!(splits >= 5, "four checkpoints and the finish: {splits}");
    // From the "go" on the clock goes on by one step each time until the car is over the line, and then stands.
    let go = clocks.iter().position(Option::is_some).expect("a start");
    let clocks: Vec<i32> = clocks[go..].iter().map(|c| c.expect("a clock")).collect();
    let over = clocks.iter().position(|c| i64::from(*c) == time);
    let over = over.expect("the finish");
    let mut steps = clocks[..=over].windows(2).map(|c| c[1] - c[0]);
    assert!(clocks[0] <= TICK && steps.all(|s| s == TICK), "{clocks:?}");
    let stands = &clocks[over..];
    assert!(
        stands.len() > 1 && stands.iter().all(|c| i64::from(*c) == time),
        "{stands:?}"
    );
    // In the step behind the clock's, as on a race: that in which the line was crossed, though a puzzle notes it one update later.
    let (split, at) = h.wheel(|w| w.last_split()).expect("the finish");
    let clock = i64::from(split.time_raw) / i64::from(tmds_core::ghosts::TICK);
    assert_eq!(
        (split.point, at),
        (tmds_core::ghosts::SplitPoint::Finish, clock + 1)
    );
    // The run-out.
    h.call_person("drive.step", json!({ "steps": 120 }));
    h.frames(3);
    h.says("No medal this time");
    h.says("slower than bronze");
    h.picture("puzzle-2-card");
    let ground = h.ground();
    h.click("Keep it");
    h.wait("the check", Hall::is_checked);
    h.frames(3);
    let file = h.file(1);
    assert_eq!(verdict(&file, ground), Verdict::Same);
    let g = Ghost::decode(&file).expect("a ghost");
    let Extra::Good(b) = read_extra(&file, &g) else {
        panic!("our part is missing");
    };
    assert_eq!(
        (b.kind, b.track.name.as_deref()),
        (Kind::Puzzle, Some(track))
    );
    assert_eq!(i64::from(g.header().finish_time), time);

    // Watched, with the sentence still there, and what is heard belongs to the picture.
    h.v.set_mode(Mode::Follow);
    let end = h.v.playback.ends().1;
    h.v.playback.seek(end * 0.5);
    h.frames(20);
    h.says(SENTENCE);
    h.picture("puzzle-3-watched");
    // None at any place where the time is taken, the finish included.
    let places: Vec<f64> = {
        let s = h.v.playback.state();
        let (_, d) = s.focus().expect("the ghost");
        d.splits.iter().map(|s| d.tick_of(s)).collect()
    };
    assert_eq!(places.len(), 5);
    for at in places {
        for since in [-1.0, 0.0, 1.0, 60.0] {
            h.v.playback.seek(at + since);
            let s = h.v.playback.state();
            let d = s.race_display(None).expect("shown");
            assert_eq!((d.split, d.clock.is_some()), (None, true), "{at} {since}");
        }
    }
    h.no_problems();
}

/// The loudest of the engine in a step.
fn engine(step: &[Heard]) -> u8 {
    let all = step.iter().filter(|h| matches!(h.sound, Sound::Engine(..)));
    all.map(|h| h.volume).max().unwrap_or(0)
}

/// The engine fades away once the game has noted the finish of a puzzle: at the wheel and for whoever watches the drive, also after a jump.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_engine_fades_at_a_puzzles_finish() {
    use crate::sounds::output::tests::{Fake, Told};
    let Some(shared) = gpu("the_engine_fades_at_a_puzzles_finish") else {
        return;
    };
    let mut h = rom_hall(Some(&shared));
    let told = std::rc::Rc::new(std::cell::RefCell::new(Told::default()));
    h.v.sound = crate::sounds::race::RaceSound::on(Box::new(Fake(std::rc::Rc::clone(&told))));
    let go = |h: &mut Hall, frames: usize| {
        for _ in 0..frames {
            h.frame(Vec::new());
            told.borrow_mut().run(1.0);
        }
    };
    let track = "puz/practice/0";
    h.select(track);
    h.sit_down();
    // By a click: nothing sounds before one.
    h.click("Sound");
    // As far as some steps before the finish, and from there by the clock, so that it is heard.
    let all = drive_of(track);
    let mut held_in = all.iter().flat_map(|(n, now)| std::iter::repeat_n(now, *n));
    let whole = all.iter().map(|a| a.0).sum::<usize>();
    let rest = whole.saturating_sub(160);
    for now in held_in.by_ref().take(rest) {
        h.call_person("drive.hold", held(now));
        h.call_person("drive.step", json!({ "steps": 1 }));
    }
    assert!(h.wheel(|w| w.finish_raw().is_none()), "still on its way");
    h.call_person("drive.hold", json!({ "accelerate": true }));
    h.call_person("drive.resume", json!({}));
    let patience = Patience::new();
    while h.wheel(|w| w.finish_raw().is_none()) {
        go(&mut h, 1);
        patience.check("the finish");
    }
    let before = told
        .borrow()
        .steps
        .iter()
        .rev()
        .take(20)
        .map(|s| engine(s))
        .max();
    assert!(before > Some(40), "{before:?}");
    told.borrow_mut().steps.clear();
    go(&mut h, 60);
    let after: Vec<u8> = told.borrow().steps.iter().map(|s| engine(s)).collect();
    let gone = after.iter().position(|v| *v == 0).expect("silence");
    assert!((20..=36).contains(&gone), "{after:?}");
    assert!(after[gone..].iter().all(|v| *v == 0), "{after:?}");
    h.call_person("drive.pause", json!({}));
    h.call_person("drive.step", json!({ "steps": 120 }));
    h.frames(3);
    h.click("Keep it");
    h.wait("the check", Hall::is_checked);

    // Watched: from some steps before the finish on, and from a place where it is silent already.
    let finish = {
        let s = h.v.playback.state();
        let (_, d) = s.focus().expect("the ghost");
        d.tick_of(d.splits.last().expect("the finish"))
    };
    for from in [-20.0, 45.0] {
        h.v.playback.seek(finish + from);
        go(&mut h, 30);
        told.borrow_mut().steps.clear();
        h.call_person("playback.play", json!({}));
        let patience = Patience::new();
        while h.v.playback.ticks() < finish + 60.0 {
            go(&mut h, 1);
            patience.check("the end");
        }
        h.call_person("playback.pause", json!({}));
        let all: Vec<u8> = told.borrow().steps.iter().map(|s| engine(s)).collect();
        assert!(all.len() > 10, "{from}: {all:?}");
        let gone = all.iter().position(|v| *v == 0).expect("silence");
        assert!(all[gone..].iter().all(|v| *v == 0), "{from}: {all:?}");
        if from < 0.0 {
            assert!((48..=56).contains(&gone), "{gone}: {all:?}");
            assert!(all[gone - 1] < 10, "not at once: {all:?}");
        } else {
            assert_eq!(gone, 0, "{all:?}");
        }
    }
    h.no_problems();
}

/// By touch, on a phone in both ways it is held, with the race's music of the environment, which the game plays in its puzzles as well. It goes on when the
/// button for the checkpoint puts the car back to the start.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_by_touch_with_its_music() {
    use super::platform::{HELD, by_touch, touch};
    use crate::sounds::output::tests::{Fake, Told};
    use crate::touch::Part;
    use eframe::egui::TouchPhase::{End, Start};
    let Some(shared) = gpu("a_puzzle_by_touch_with_its_music") else {
        return;
    };
    for (size, name) in HELD {
        // One of the Desert.
        let (mut h, at) = by_touch(&shared, size, "puz/practice/1");
        let told = std::rc::Rc::new(std::cell::RefCell::new(Told::default()));
        let device = Box::new(Fake(std::rc::Rc::clone(&told)));
        h.v.sound = crate::sounds::race::RaceSound::on(device);
        h.call_person("effects.set", json!({ "music": { "on": true } }));
        h.call_person("sound.set", json!({ "on": true }));
        let go = |h: &mut Hall, frames: usize| {
            for _ in 0..frames {
                h.frame(Vec::new());
                told.borrow_mut().run(1.0);
            }
        };
        h.frame(vec![touch(3, Start, at(Part::Gas))]);
        go(&mut h, 260);
        let now = |h: &Hall| h.wheel(|w| (w.step_now(), w.kmh()));
        let (step, fast) = now(&h);
        assert!(step > 30 && fast > 20, "{name}: {step} {fast}");
        told.borrow_mut().steps.clear();
        let x = at(Part::Button(Does::Respawn));
        h.frame(vec![touch(7, Start, x)]);
        h.frame(vec![touch(7, End, x)]);
        go(&mut h, 30);
        // There is no checkpoint, so it begins anew, as in the game.
        assert!(now(&h).1 < fast, "{name}");
        h.picture(&format!("puzzle-touch-{name}"));
        let told = told.borrow();
        let music = Sound::Music(tmds_core::pieces::Environment::Desert);
        let has_music = |s: &Vec<Heard>| s.iter().any(|h| h.sound == music);
        assert!(told.steps.len() > 20, "{name}: {}", told.steps.len());
        assert!(told.steps.iter().all(has_music), "{name}");
        h.no_problems();
    }
}

/// The goals out of the game's own file, by the names and numbers in its rows. The app has them from the track, which has them by their place in a table.
fn goals_in_the_file(ev: &Evaluated, track: &TrackSource) -> [i32; 3] {
    let field = |t: TableId, i: i32| {
        let mut all = ev.entries(t);
        let is_it = all.find(|(k, _)| *k == Value::Number(i << 12));
        is_it.map(|(_, v)| v)
    };
    let Some(Value::Table(rows)) = ev.global(b"PuzzleProgression") else {
        panic!("no rows");
    };
    let group = track.difficulty.expect("a group");
    // The number goes on from group to group.
    let number = i32::from(track.number) + 3 * i32::from(group.index()) + 1;
    let mut found = Vec::new();
    for (_, row) in ev.entries(rows) {
        let Value::Table(row) = row else { continue };
        let Some(Value::String(name)) = field(row, 1) else {
            continue;
        };
        let is_group = ev.str(name).eq_ignore_ascii_case(group.name().as_bytes());
        if is_group && field(row, 2) == Some(Value::Number(number << 12)) {
            found.push([6, 7, 8].map(|i| match field(row, i) {
                Some(Value::Number(n)) => n,
                _ => panic!("no time"),
            }));
        }
    }
    assert_eq!(found.len(), 1, "{}", track.name());
    found[0]
}

/// The game's goals for each puzzle: the time has to be less.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_is_rated_by_its_goals() {
    let mut h = rom_hall(None);
    let mut all = TrackSource::with_track_table();
    all.retain(|t| t.kind == tmds_core::tracks::TrackKind::Puzzle);
    assert_eq!(all.len(), 15);
    let rom = h.v.rom.clone().expect("the game");
    let file = rom.with_views(|_, vfs| {
        let bytes = vfs.read_path(PUZZLE_PROGRESSION_PATH).expect("the goals");
        evaluate_chunk(PUZZLE_PROGRESSION_PATH, &bytes).expect("rows")
    });
    let file = file.expect("the ROM");
    for t in all {
        h.select(&t.name());
        h.says(SENTENCE);
        let race = h.v.playback.race().expect("a race");
        let [gold, silver, bronze] = goals_in_the_file(&file, &t);
        assert!(0 < gold && gold < silver && silver < bronze, "{}", t.name());
        let won = |time_raw| {
            race.grade_of(Score {
                time_raw,
                retries: Retries::DontCount,
            })
        };
        for (goal, below, at) in [
            (gold, Some(Grade::Gold), Some(Grade::Silver)),
            (silver, Some(Grade::Silver), Some(Grade::Bronze)),
            (bronze, Some(Grade::Bronze), None),
        ] {
            assert_eq!((won(goal - 1), won(goal)), (below, at), "{}", t.name());
        }
        drop(race);
        // Somebody can sit down on each of them.
        h.call_person("drive.start", json!({ "skin": 0 }));
        h.wait("the car", |h| h.v.playback.state().drive.wheel().is_some());
        h.call_person("drive.hold", json!({ "accelerate": true }));
        h.call_person("drive.step", json!({ "steps": 300 }));
        assert!(h.wheel(|w| w.kmh()) > 0, "{}", t.name());
        h.call_person("drive.stop", json!({}));
        h.frames(2);
    }
    h.no_problems();
}

/// A try from any block of a puzzle, in any direction, also over its finish: it has a test drive's rules and not the puzzle's, and nothing of it counts or stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn from_the_middle_of_a_puzzle_nothing_counts() {
    let mut h = rom_hall(None);
    h.select("puz/easy/0");
    let cells: Vec<[u8; 3]> = {
        let track = &h.v.opened.as_ref().expect("a puzzle").track;
        track.table.pieces.iter().map(|p| p.cell).collect()
    };
    let mut furthest = 0;
    for cell in cells {
        for turn in 0..4 {
            let place = json!({ "cell": cell, "rotation": turn });
            h.call_person("drive.start", json!({ "place": place }));
            h.wait("the car", |h| h.v.playback.state().drive.wheel().is_some());
            h.call_person("drive.hold", json!({ "accelerate": true }));
            h.call_person("drive.step", json!({ "steps": 200 }));
            let nothing = h.wheel(|w| {
                assert!(w.is_from_here());
                assert_eq!(w.world().rules, tmds_sim::Rules::TestDrive);
                (w.finish_raw(), w.score(), w.last_split())
            });
            assert_eq!(nothing, (None, None, None), "{cell:?} {turn}");
            furthest = furthest.max(h.wheel(|w| w.kmh()));
            h.call_person("drive.stop", json!({}));
            h.frames(1);
            let s = h.v.playback.state();
            assert_eq!(s.held(), (None, None), "{cell:?} {turn}");
            assert_eq!(s.unsaved(), Vec::<String>::new());
        }
    }
    assert!(furthest > 50, "they do drive: {furthest}");
    h.no_problems();
}
