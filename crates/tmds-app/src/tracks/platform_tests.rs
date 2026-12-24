//! Platform tracks in the real window: driven to the finish with the drives of `tmds-oracle/tests/drives`, which go the same way in the game's own code
//! (`docs/studio/more-tracks.md` 1). With `TMDS_PICTURES_OUT`, a folder, the windows are written there. They show the game: not for the repository.

use tmds_session::Grade;
use tmds_sim::ghost::Kind;

use super::super::physics::rom_tests::window_png;
use super::*;

/// What is held in each update from the first of the countdown on: how often, and what.
fn drive_of(track: &str) -> Vec<(usize, Vec<String>)> {
    let root = env!("CARGO_MANIFEST_DIR");
    let name = track.replace('/', "-");
    let path = format!("{root}/../tmds-oracle/tests/drives/{name}.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let words = text.lines().filter(|l| !l.starts_with('#'));
    let part = |p: &str| {
        let (names, n) = p.split_once(':').expect("buttons:updates");
        let names = names.split('+').map(str::to_owned).collect();
        (n.parse().expect("a number"), names)
    };
    words.flat_map(str::split_whitespace).map(part).collect()
}

impl Hall {
    /// Somebody sits down at the wheel, and the car is there.
    fn sit_down(&mut self) {
        self.call_person("drive.start", json!({}));
        self.wait("the car", |h| h.v.playback.state().drive.wheel().is_some());
        self.frames(2);
        // The first time the keys are shown. Whoever has pressed one is not shown them again.
        if self.w.text.contains("How to drive") {
            self.tap(Key::ArrowUp);
            self.frames(3);
            self.call_person("drive.stop", json!({}));
            self.frames(2);
            self.sit_down();
        }
    }

    /// Holds these buttons, one after the other, as whoever sits at the wheel.
    fn follow(&mut self, all: &[(usize, Vec<String>)]) {
        for (n, now) in all {
            let on = |b: &str| now.iter().any(|k| k == b);
            let held = json!({
                "accelerate": on("a"), "brake": on("b"), "left": on("left"),
                "right": on("right"), "respawn": on("x"), "restart": on("y"),
            });
            self.call_person("drive.hold", held);
            self.call_person("drive.step", json!({ "steps": n }));
        }
    }

    fn write(&mut self, name: &str) {
        assert_no_gpu_errors(&self.v);
        let Some(folder) = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty()) else {
            return;
        };
        let png = window_png(&mut self.w, &mut self.v);
        let path = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(path, png).expect("written");
    }

    fn display(&self) -> tmds_session::RaceDisplay {
        let s = self.v.playback.state();
        s.race_display(None).expect("shown")
    }
}

/// From an empty track to a ghost of one's own: nobody has driven there, the display counts the retries, the card says what they are worth, the file says
/// them again, and of two drives the one with fewer retries is the best.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_platform_track_to_the_finish() {
    let Some(shared) = gpu("a_platform_track_to_the_finish") else {
        return;
    };
    let mut h = rom_hall(Some(&shared));
    let track = "pla/practice/0";
    h.select(track);
    h.frames(20);
    h.says("Nobody has driven here yet.");
    h.write("platform-1-open");

    // Slowly at first: a drive that does nothing but go back is no retry before the first checkpoint.
    let all = drive_of(track);
    h.sit_down();
    let first_x = all.iter().position(|(_, b)| b.iter().any(|b| b == "x"));
    let first_x = first_x.expect("it goes back");
    h.follow(&all[..first_x]);
    assert_eq!(h.display().retries, Some(0));
    let is = h.call("drive.get", json!({}));
    assert_eq!(
        (&is["counts_respawns"], &is["respawns"]),
        (&json!(true), &json!(0))
    );
    h.follow(&all[first_x..first_x + 3]);
    h.frames(3);
    assert_eq!(h.display().retries, Some(1));
    assert_eq!(h.display().split, None, "the game has none there");
    h.write("platform-2-one-retry");
    h.follow(&all[first_x + 3..]);
    h.frames(3);
    let is = h.call("drive.get", json!({}));
    assert_eq!(is["respawns"], 2, "{is}");
    assert_eq!(is["won"], "silver", "{is}");
    assert!(is["finish_time_raw"].as_i64().is_some_and(|t| t > 0));
    h.write("platform-3-finish");
    // The run-out.
    h.call_person("drive.step", json!({ "steps": 120 }));
    h.frames(3);
    h.says("Silver medal!");
    h.says("2 retries");
    h.says("2 retries fewer is gold");
    h.says("Time: ");
    h.write("platform-4-card");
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
    assert_eq!((b.kind, b.respawns), (Kind::Platform, 2));

    // Watched: the retries go up where the car jumps back.
    h.v.set_mode(Mode::Follow);
    let end = h.v.playback.ends().1;
    let seen: Vec<Option<u32>> = [0.0, end * 0.5, end]
        .into_iter()
        .map(|t| {
            h.v.playback.seek(t);
            h.frames(2);
            h.display().retries
        })
        .collect();
    assert_eq!((seen[0], seen[2]), (Some(0), Some(2)), "{seen:?}");
    h.write("platform-5-watched");

    // The lab looks into it, and the editor makes a run of it.
    h.call_person("physics.open", json!({}));
    h.call_person("physics.step", json!({ "steps": -200 }));
    h.frames(3);
    assert!(h.v.playback.state().look_into().is_ok());
    h.write("platform-6-lab");
    h.call_person("physics.close", json!({}));
    h.click("Edit");
    h.wait("the run", |h| {
        let s = h.v.playback.state();
        h.v.is_editing() && s.score_of(GhostKey::Number(2)).is_some()
    });
    h.frames(20);
    h.write("platform-7-editor");
    h.says("Finish with 2 retries, 1:28.02");
    let of = |h: &Hall, n| h.v.playback.state().retries_of(GhostKey::Number(n));
    let score = |h: &Hall, n| h.v.playback.state().score_of(GhostKey::Number(n));
    assert_eq!(score(&h, 2), score(&h, 1), "the same buttons");
    assert_eq!(of(&h, 2), Some(2));
    // Without X the run has no retries, wherever it leads then; the drive that it was made of keeps its own.
    let steps = h.v.playback.ends().1 as i32;
    let without = json!({ "run": "g2", "from_step": -181, "to_step": steps, "buttons": ["respawn"], "presses": [] });
    h.call_person("runs.set_presses", without);
    h.wait("the run again", |h| of(h, 2) == Some(0));
    h.frames(3);
    assert_eq!(of(&h, 1), Some(2));
    h.no_problems();
}

/// Fewer retries are better than less time.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_best_has_the_fewest_retries() {
    let mut h = rom_hall(None);
    let track = "pla/practice/0";
    h.select(track);
    let all = drive_of(track);
    let mut ids = Vec::new();
    // The second one waits before it begins, and goes back once more.
    for more in [false, true] {
        h.sit_down();
        let x = all.iter().rposition(|(_, b)| b.iter().any(|b| b == "x"));
        let x = x.expect("it goes back");
        h.follow(&all[..=x]);
        if more {
            h.follow(&[(1, vec![]), (1, vec!["x".into()])]);
        }
        h.follow(&all[x + 1..]);
        h.call_person("drive.step", json!({ "steps": 120 }));
        let is = h.call("drive.get", json!({}));
        ids.push((is["respawns"].clone(), is["finish_time_raw"].clone()));
        h.call_person("drive.stop", json!({}));
        h.frame(Vec::new());
    }
    assert_eq!((&ids[0].0, &ids[1].0), (&json!(2), &json!(3)), "{ids:?}");
    let s = h.v.playback.state();
    let (last, best) = s.held();
    let score = |d: Option<&tmds_session::LastDrive>| d.and_then(|d| d.score()?.retries);
    assert_eq!((score(last), score(best)), (Some(3), Some(2)));
    assert_eq!(best.and_then(|d| d.won), Some(Grade::Silver));
    drop(s);
    h.frames(3);
    h.says("Your last drive, 3 retries, ");
    h.says("and your best, 2 retries, ");
    h.no_problems();
}
