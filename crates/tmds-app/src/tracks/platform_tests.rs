//! Platform tracks in the real window: driven to the finish with the drives of `tmds-oracle/tests/drives`, which go the same way in the game's own code
//! (`docs/studio/more-tracks.md` 1). With `TMDS_PICTURES_OUT`, a folder, the windows are written there. They show the game: not for the repository.

use eframe::egui::{self, TouchPhase, pos2};
use tmds_session::{Grade, Wheel};
use tmds_sim::ghost::Kind;

use super::super::physics::rom_tests::window_png;
use super::*;
use crate::test_gpu::Gpu;
use crate::touch::{Layout, Part, has_the_window};

/// What is held in each update from the first of the countdown on: how often, and what.
pub(crate) fn drive_of(track: &str) -> Vec<(usize, Vec<String>)> {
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

/// What `drive.hold` gets for these buttons.
pub(crate) fn held(now: &[String]) -> Json {
    let on = |b: &str| now.iter().any(|k| k == b);
    json!({
        "accelerate": on("a"), "brake": on("b"), "left": on("left"),
        "right": on("right"), "respawn": on("x"), "restart": on("y"),
    })
}

impl Hall {
    /// Somebody sits down at the wheel, and the car is there.
    pub(super) fn sit_down(&mut self) {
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
            self.call_person("drive.hold", held(now));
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
    // What a program is told, also once another track is open.
    let good = json!({ "ghosts": { "retries_at_most": 2 }, "tags": ["good"] });
    assert_eq!(h.call("ghosts.set", good)["count"], 1);
    let none = json!({ "ghosts": { "retries_at_most": 1 }, "tags": ["better"] });
    assert_eq!(h.call("ghosts.set", none)["count"], 0);
    for all_tracks in [false, true] {
        if all_tracks {
            h.select("sta/practice/0");
        }
        let all = h.call("ghosts.list", json!({ "all_tracks": all_tracks }));
        let all = all["ghosts"].as_array().expect("ghosts");
        let mine = all.iter().find(|g| g["ghost"] == "g1").expect("g1");
        assert_eq!(mine["retries"], 2, "{mine}");
        for g in all.iter().filter(|g| g["ghost"] != "g1") {
            assert!(g["retries"].is_null(), "a race: {g}");
        }
        let table = json!({ "to": "return", "all_tracks": all_tracks });
        let table = h.call("ghosts.export_csv", table);
        let table = table["text"].as_str().expect("a table");
        let row = table.lines().find(|l| l.starts_with("g1,")).expect("g1");
        assert!(row.contains(",drive,1:28.02,2,"), "{row}");
        assert!(table.contains(",kind,time,retries,shown,"));
    }
    h.select(track);
    h.v.set_mode(Mode::Follow);
    h.v.playback.seek(end);
    h.frames(3);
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

pub(super) fn touch(id: u64, phase: egui::TouchPhase, pos: egui::Pos2) -> Event {
    Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(id),
        phase,
        pos,
        force: None,
    }
}

/// Somebody drives by touch in a window of this size. Where the middles of the fields and buttons are.
pub(super) fn by_touch(
    shared: &Gpu,
    size: [u32; 2],
    track: &str,
) -> (Hall, impl Fn(Part) -> egui::Pos2 + use<>) {
    let mut h = rom_hall(Some(shared));
    h.w.size = size;
    h.select(track);
    h.frames(20);
    let [w, high] = size.map(|v| v as f32);
    // Anywhere: from then on the fields are there.
    let middle = pos2(w / 2.0, high / 2.0);
    h.frame(vec![touch(1, TouchPhase::Start, middle)]);
    h.frame(vec![touch(1, TouchPhase::End, middle)]);
    h.call_person("drive.start", json!({}));
    h.wait("the car", |h| {
        let s = h.v.playback.state();
        s.drive.wheel().is_some_and(Wheel::has_begun)
    });
    h.frames(3);
    assert_eq!(has_the_window(&h.w.ctx), Some(false));
    let all = egui::Rect::from_min_max(pos2(8.0, 8.0), pos2(w - 8.0, high - 8.0));
    let parts = Layout::of(all).parts;
    let at = move |part| {
        let mut parts = parts.iter();
        parts.find(|(p, _)| *p == part).expect("there").1.center()
    };
    (h, at)
}

pub(super) const HELD: [([u32; 2], &str); 2] = [([390, 844], "upright"), ([844, 390], "lying")];

/// By touch, on a phone in both ways it is held: the retries are in the picture, *Checkpoint* counts one, and *Restart* begins with none.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_platform_track_by_touch() {
    let Some(shared) = gpu("a_platform_track_by_touch") else {
        return;
    };
    for (size, name) in HELD {
        let (mut h, at) = by_touch(&shared, size, "pla/practice/0");
        let tap = |h: &mut Hall, d| {
            let at = at(Part::Button(d));
            h.frame(vec![touch(7, TouchPhase::Start, at)]);
            h.frame(vec![touch(7, TouchPhase::End, at)]);
            h.frames(2);
        };
        let track = "pla/practice/0";
        // Up to the first X of a drive that is known to go through a checkpoint before it.
        let all = drive_of(track);
        let x = all.iter().position(|(_, b)| b.iter().any(|b| b == "x"));
        h.follow(&all[..x.expect("it goes back")]);
        h.frames(2);
        assert_eq!(h.display().retries, Some(0), "{name}");
        assert!(h.w.find("Checkpoint").is_some(), "{name}: {}", h.w.text);

        // The race goes on under a thumb, and the button counts, each time it is pressed.
        h.frame(vec![touch(3, TouchPhase::Start, at(Part::Gas))]);
        for n in 1..=2 {
            tap(&mut h, Does::Respawn);
            h.frames(60);
            assert_eq!(h.display().retries, Some(n), "{name}");
        }
        assert_eq!(h.wheel(|w| w.held()), Buttons::ACCELERATE);
        h.write(&format!("platform-touch-{name}-two"));

        // In a pause it is paler and counts nothing.
        tap(&mut h, Does::Pause);
        tap(&mut h, Does::Respawn);
        assert_eq!(h.display().retries, Some(2), "{name}");
        h.write(&format!("platform-touch-{name}-paused"));
        tap(&mut h, Does::Restart);
        h.frames(3);
        assert_eq!(h.display().retries, Some(0), "{name}: from the countdown");
        assert!(h.wheel(|w| w.step_now()) < 0);
        assert!(h.w.find("To the start").is_some(), "{name}: {}", h.w.text);
        h.write(&format!("platform-touch-{name}-again"));
        h.no_problems();
    }
}

/// Somebody has driven and stands, and is not told which key helps, as there is none: the button is lit.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_button_that_helps_is_lit() {
    let Some(shared) = gpu("the_button_that_helps_is_lit") else {
        return;
    };
    for (size, name) in HELD {
        let (mut h, at) = by_touch(&shared, size, "pla/practice/0");
        h.frame(vec![touch(3, TouchPhase::Start, at(Part::Gas))]);
        h.wait("some speed", |h| h.wheel(|w| w.kmh()) > 60);
        h.frame(vec![touch(3, TouchPhase::Move, at(Part::Brake))]);
        h.wait("standing", |h| h.wheel(|w| w.kmh()) < 5);
        h.frame(vec![touch(3, TouchPhase::End, at(Part::Brake))]);
        h.wait("the light", |h| h.v.driving.hint.is_there());
        h.frames(2);
        h.write(&format!("platform-touch-{name}-lit"));
        h.no_problems();
    }
}

/// Watched, a drive has at every step as many retries as it had when it was driven: also where X was pressed twice, and the car stood where it stood
/// already, which the recording does not show.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_watched_drive_counts_as_it_was_driven() {
    let mut h = rom_hall(None);
    let track = "pla/practice/0";
    h.select(track);
    let mut all = drive_of(track);
    let x = all.iter().rposition(|(_, b)| b.iter().any(|b| b == "x"));
    let x = x.expect("it goes back");
    all.splice(x..x, [(1, vec!["x".to_owned()]), (1, vec![])]);
    h.sit_down();
    let mut driven = Vec::new();
    for (n, now) in &all {
        for _ in 0..*n {
            h.call_person("drive.hold", held(now));
            h.call_person("drive.step", json!({ "steps": 1 }));
            driven.push(h.wheel(|w| (w.step_now(), w.respawns())));
        }
    }
    h.call_person("drive.stop", json!({ "keep": true }));
    h.wait("the ghost", |h| {
        h.v.playback.state().score_of(GhostKey::Number(1)).is_some()
    });
    assert_eq!(driven.last().expect("driven").1, 3);
    let one = GhostKey::Number(1);
    let mut seen = std::collections::BTreeSet::new();
    for (step, respawns) in driven.into_iter().filter(|d| d.0 >= 1) {
        // What a drive calls step 1 is record 0.
        h.v.playback.seek(step as f64 - 1.0);
        let s = h.v.playback.state();
        assert_eq!(s.retries_now(one), Some(respawns), "{step}");
        seen.insert(respawns);
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [0, 1, 2, 3]);
    // The number goes up in the picture in which the car jumps, and once in none.
    let d = h.v.playback.driver(one).expect("read");
    let jumps = (1..d.ghost.records().len()).filter(|r| d.ghost.is_jump(*r));
    let jumps: Vec<f64> = jumps.map(|r| r as f64).collect();
    assert_eq!(jumps.len(), 2);
    for (i, at) in jumps.into_iter().enumerate() {
        let i = i as u32;
        for (t, retries) in [(at - 1.0, i), (at, i + 1)] {
            h.v.playback.seek(t);
            assert_eq!(h.v.playback.state().retries_now(one), Some(retries), "{t}");
        }
    }
}

/// The game's music goes on through X, through the game's own way back to the start, and through our **Restart**.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_music_goes_on_through_every_retry() {
    use crate::sounds::output::tests::{Fake, Told};
    use tmds_session::heard::Sound;
    use tmds_session::{EffectsSet, Preset};
    // Without a picture there is no sound.
    let Some(shared) = gpu("the_music_goes_on_through_every_retry") else {
        return;
    };
    let mut h = rom_hall(Some(&shared));
    h.select("pla/practice/0");
    let told = std::rc::Rc::new(std::cell::RefCell::new(Told::default()));
    h.v.sound = crate::sounds::race::RaceSound::on(Box::new(Fake(std::rc::Rc::clone(&told))));
    h.v.playback.run(EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    });
    h.call_person("effects.set", json!({ "music": { "on": true } }));
    h.sit_down();
    // By a click: nothing sounds before one.
    h.click("Sound");
    let go = |h: &mut Hall, held: Json, n: usize| {
        h.call_person("drive.hold", held);
        for _ in 0..n {
            h.frame(Vec::new());
            told.borrow_mut().run(1.0);
        }
    };
    h.tap(Key::ArrowUp);
    // The countdown, and a second of driving.
    go(&mut h, json!({ "accelerate": true }), 250);
    let now = |h: &Hall| h.wheel(|w| (w.step_now(), w.kmh()));
    assert!(now(&h).0 > 30, "{:?}", now(&h));
    let silences = told.borrow().silences;
    told.borrow_mut().steps.clear();
    for button in ["respawn", "restart"] {
        let before = now(&h).1;
        go(&mut h, json!({ button: true }), 5);
        let stands = now(&h).1;
        assert!(stands < before / 2, "{button}: {stands} after {before}");
        // From the start the countdown runs once more.
        let patience = Patience::new();
        while now(&h).1 < 20 {
            go(&mut h, json!({ "accelerate": true }), 1);
            patience.check("the car drives again");
        }
    }
    h.call_person("drive.restart", json!({}));
    go(&mut h, json!({}), 40);
    assert!(now(&h).0 < 0, "from the countdown");
    let told = told.borrow();
    assert_eq!((told.silences, told.opened), (silences, 1));
    assert!(told.steps.len() > 120, "{}", told.steps.len());
    let is_music = |h: &tmds_session::heard::Heard| matches!(h.sound, Sound::Music(_));
    assert!(told.steps.iter().all(|s| s.iter().any(is_music)));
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
    let score = |d: Option<&tmds_session::LastDrive>| d.and_then(|d| d.score()?.retries.known());
    assert_eq!((score(last), score(best)), (Some(3), Some(2)));
    assert_eq!(best.and_then(|d| d.won), Some(Grade::Silver));
    drop(s);
    h.frames(3);
    h.says("Your last drive, 3 retries, ");
    h.says("and your best, 2 retries, ");
    h.no_problems();
}

/// A file that says more retries than its buttons and its jumps show: before the finish nobody can say how many there were, so the clock is there, and from the
/// finish on what the file says. Nothing is made up between.
#[test]
#[ignore = "needs TMDS_ROM"]
fn retries_that_fit_nothing_are_said_at_the_finish() {
    let mut h = rom_hall(None);
    h.select("pla/practice/0");
    h.sit_down();
    h.follow(&drive_of("pla/practice/0"));
    h.call_person("drive.stop", json!({ "keep": true }));
    h.wait("the ghost", |h| {
        h.v.playback.state().score_of(GhostKey::Number(1)).is_some()
    });
    let mut file = h.file(1);
    let g = Ghost::decode(&file).expect("a ghost");
    // `docs/formats/studio-ghost.md` 2.2: the respawns; and at the end the check over everything before it.
    let at = g.stream_offset() + g.stream_len() + 44;
    assert_eq!(file[at..at + 4], [2, 0, 0, 0]);
    file[at] = 5;
    let end = file.len() - 20;
    let check = sha1_smol::Sha1::from(&file[..end]).digest().bytes();
    file[end..].copy_from_slice(&check);
    let brought = h.w.host.shell().session().bring_ghost("Odd", &file);
    assert_eq!(brought.expect("a ghost"), 2);
    let two = GhostKey::Number(2);
    h.wait("it", |h| h.v.playback.state().score_of(two).is_some());
    h.v.playback.run(tmds_session::GhostsFollow::of(two));
    h.v.set_mode(Mode::Follow);
    let finish = {
        let s = h.v.playback.state();
        assert_eq!(
            s.score_of(two).expect("a finish").text(),
            "5 retries, 1:28.02"
        );
        let (_, d) = s.focus().expect("followed");
        d.tick_of(d.splits.last().expect("a finish"))
    };
    for (t, retries) in [
        (100.0, None),
        (2000.0, None),
        (finish - 1.0, None),
        (finish, Some(5)),
        (finish + 30.0, Some(5)),
    ] {
        h.v.playback.seek(t);
        let now = h.display();
        assert_eq!(now.retries, retries, "{t}");
        assert!(now.clock.is_some());
        assert_eq!(h.v.playback.state().retries_now(two), retries, "{t}");
    }
}

/// The real game's lower screen at the finish of the same drive: as many retries as the game has in its memory, and there and away when ours are. The car
/// rolls back over the line 26 steps after its finish; from then on the game blinks anew, and we do not (`docs/formats/race-display.md` 5.2).
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_retries_are_the_games() {
    const OVER_THE_LINE_AGAIN: i64 = 26;
    let traces = std::env::var_os("TMDS_EMULATOR_TRACES").filter(|v| !v.is_empty());
    let traces = traces.expect("TMDS_EMULATOR_TRACES is not set; see docs/development.md");
    let folder = std::path::Path::new(&traces).join("pictures/PlatformA1-finish");
    let table = std::fs::read_to_string(folder.join("moments.csv")).expect("the moments");
    let mut lines = table.lines();
    let names: Vec<&str> = lines.next().expect("names").split(',').collect();
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect()).collect();
    let column = |name: &str| names.iter().position(|n| *n == name).expect(name);
    let [frame, step, finish, retries, what] = [
        "frame",
        "last_step",
        "finish_time_raw",
        "retries_in_memory",
        "what",
    ]
    .map(column);
    let number = |row: &[&str], c: usize| row[c].parse::<i64>().expect("a number");
    // Whether the number is there, in black on white.
    let is_there = |n: i64| {
        let file = folder.join(format!("frame{n:05}_bottom.png"));
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let image = eframe::icon_data::from_png_bytes(&bytes).expect("a picture");
        assert_eq!((image.width, image.height), (256, 192));
        let all = image.rgba.as_chunks::<4>().0;
        // The retries, and below them the word and the number of the best drive: this one is it.
        [84..106, 150..170, 170..190]
            .map(|mut rows| rows.any(|y| (100..156).any(|x| all[y * 256 + x][0] < 60)))
    };
    let mut h = rom_hall(None);
    h.select("pla/practice/0");
    h.sit_down();
    let all = drive_of("pla/practice/0");
    let all: Vec<&Vec<String>> = all
        .iter()
        .flat_map(|(n, b)| std::iter::repeat_n(b, *n))
        .collect();
    let none = Vec::new();
    let (mut at, mut finished_at) = (0, None);
    let mut seen = [0; 3];
    for row in rows
        .iter()
        .filter(|r| ["drive", "after the finish"].contains(&r[what]))
    {
        // The run-out is over: the results, and then the replay.
        if finished_at.is_some_and(|f| number(row, step) - f >= 98) {
            break;
        }
        while at < number(row, step) {
            let now = all.get(at as usize).copied().unwrap_or(&none);
            h.call_person("drive.hold", held(now));
            h.call_person("drive.step", json!({ "steps": 1 }));
            at += 1;
        }
        let now = h.display();
        assert_eq!(
            now.retries.map(i64::from),
            Some(number(row, retries)),
            "{at}"
        );
        let is_finished = h.wheel(|w| w.finish_raw()).is_some();
        assert_eq!(is_finished, number(row, finish) != 0, "{at}");
        if is_finished {
            finished_at.get_or_insert(at);
        }
        seen[0] += 1;
        let since = finished_at.map_or(0, |f| at - f);
        if since < OVER_THE_LINE_AGAIN {
            // A picture shows the frame before it.
            let there = is_there(number(row, frame) + 1);
            let ours = now.is_clock_seen;
            assert_eq!(there, [ours; 3], "{at}, {since} after the finish");
            seen[1 + usize::from(ours)] += 1;
        }
    }
    println!("{seen:?} moments, without the number, with it");
    assert!(seen[0] > 150 && seen[1] >= 10 && seen[2] > 60, "{seen:?}");
}
