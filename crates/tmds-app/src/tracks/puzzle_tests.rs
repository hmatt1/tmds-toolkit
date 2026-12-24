//! Puzzles as they are given, in the real window: driven over the grass to the finish with the drives of `tmds-oracle/tests/drives`, which go the same way in the
//! game's own code and in the game itself (`docs/studio/more-tracks.md` 3). With `TMDS_PICTURES_OUT`, a folder, the windows are written there. They show the game:
//! not for the repository.

use tmds_core::tracks::{Medals, TrackSource};
use tmds_session::{Grade, Retries, Score};
use tmds_sim::ghost::Kind;

use super::platform::{drive_of, held};
use super::*;

const SENTENCE: &str =
    "The game lets you build the missing blocks first. That comes with the track builder.";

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
            // The clock goes on by one step each time until the car is over the line, and then stands.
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
    let s = h.v.playback.state();
    assert_eq!(s.race_display(None).expect("shown").split, None);
    drop(s);
    h.no_problems();
}

/// The game's goals for each puzzle: the time has to be less.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_is_rated_by_its_goals() {
    let mut h = rom_hall(None);
    let mut all = TrackSource::with_track_table();
    all.retain(|t| t.kind == tmds_core::tracks::TrackKind::Puzzle);
    assert_eq!(all.len(), 15);
    for t in all {
        h.select(&t.name());
        h.says(SENTENCE);
        let race = h.v.playback.race().expect("a race");
        let Medals::Puzzle {
            gold,
            silver,
            bronze,
        } = h.v.opened.as_ref().expect("open").track.medals
        else {
            panic!("{}: other goals", t.name());
        };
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
