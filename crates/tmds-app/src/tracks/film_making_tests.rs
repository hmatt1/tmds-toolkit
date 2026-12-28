//! Films from the first click to the finished file. Without a ROM they are numbered pictures of made-up ghosts, which need no encoder; against the ROM they
//! are .mp4 files, looked at picture by picture with `ffmpeg`, which knows nothing of us. Without a graphics card they say that they were skipped.

use std::path::{Path, PathBuf};

use eframe::egui;
use serde_json::{Value as Json, json};
use tmds_core::ghosts::Medal;
use tmds_session::{Caller, GhostsFollow, JobState, Kind, PlaybackSeek, Status};

use super::TracksView;
use super::camera::Mode;
use super::film_tests::{draws, gpu};
#[cfg(windows)]
use super::film_tests::{pixels, settle_whole};
#[cfg(windows)]
use super::ghost_tests::rom_view;
use super::ghost_tests::{frame, settle, view};
use crate::films::{Ends, Films, Order, To, Whose, stand_still};
use crate::sounds::output::output;
use crate::sounds::race::RaceSound;
use crate::test_gpu::Gpu;
use crate::test_ui::{Patience, Window};
#[cfg(windows)]
use crate::viewers::SourceView;

/// A folder of its own, which goes at the end.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let n = std::process::id();
        let at = std::env::temp_dir().join(format!("tmds-app-film-{name}-{n}"));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).expect("a folder");
        Self(at)
    }

    /// The names of what is in it.
    fn names(&self) -> Vec<String> {
        names(&self.0)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names(folder: &Path) -> Vec<String> {
    let all = std::fs::read_dir(folder).expect("a folder").flatten();
    let mut all: Vec<String> = all.map(|f| f.file_name().display().to_string()).collect();
    all.sort();
    all
}

/// Prints how long a video of half a minute takes with the tries of a training, at 1920 x 1080 and 60 pictures a second. `PACK`: the file of one that was driven on a
/// track of the game; `CROWDS`: also with so many tries made from it, and 0 for none; `CROWD_PICTURES`: where the videos stay.
#[cfg(windows)]
#[test]
#[ignore = "needs TMDS_ROM and PACK, prints times, checks nothing"]
fn what_a_video_of_a_training_costs() {
    use std::time::Instant;
    use tmds_sim::pack::Pack;

    let Some(gpu) = gpu("what_a_video_of_a_training_costs") else {
        return;
    };
    let Ok(file) = std::env::var("PACK") else {
        println!("no PACK is given");
        return;
    };
    let pack = Pack::read(&std::fs::read(file).expect("the file")).expect("a pack");
    let name = pack.common().track.name.clone().expect("one of the game's");
    let sizes = std::env::var("CROWDS").unwrap_or_default();
    let sizes: Vec<usize> = sizes.split(',').filter_map(|n| n.parse().ok()).collect();
    for n in sizes {
        let mut w = Window::new(Some(&gpu), [1280, 800]);
        w.host = crate::host::Host::new(&w.ctx);
        let mut v = rom_view(&w);
        v.select(&name).expect("selects");
        settle_whole(&mut w, &mut v);
        if n > 0 {
            let world = w.host.shell().world(pack.common().balloon);
            let world = world.expect("its ground");
            let own = match n <= pack.rows().len() {
                true => pack.clone(),
                false => super::walk_tests::times::a_larger_pack(&pack, &world, n),
            };
            let mut s = w.host.shell().session();
            let number = s.open_crowd("A training", own.into()).expect("opens");
            let look = tmds_session::CrowdLook {
                lines: true,
                ..Default::default()
            };
            s.want_tries(number, n);
            s.dress_crowd(number, look);
        }
        // The film is asked for while they still come in.
        v.set_mode(Mode::Overview);
        let films = v.films.clone();
        let place = Place::new("training");
        let to = std::env::var("CROWD_PICTURES").map_or(place.0.clone(), PathBuf::from);
        let to = to.join(format!("training_{n}.mp4"));
        let _ = std::fs::remove_file(&to);
        let with = json!({ "size_px": [1920, 1080], "rate": 60, "from_step": 0, "to_step": 1800, "quality": "good" });
        let start = Instant::now();
        let mut answer = None;
        while answer.is_none() {
            // As soon as the medals are there.
            answer = films
                .export(&w.ctx, &w.host, &v, with.clone(), path(&to))
                .ok();
            w.host.turn_by(&w.ctx, 0.0);
            assert!(start.elapsed().as_secs() < 60, "it begins");
        }
        let (mut longest, mut turns) = (std::time::Duration::ZERO, 0);
        while films.is_busy() {
            let one = Instant::now();
            films.turn(&w.ctx, &w.host);
            w.host.turn_by(&w.ctx, 0.0);
            longest = longest.max(one.elapsed());
            turns += 1;
            assert!(start.elapsed().as_secs() < 400, "it ends");
        }
        let long = start.elapsed();
        println!(
            "video with {n} tries: {long:?} for 1800 steps, {turns} turns, the longest {longest:?}; {:?}; {} bytes",
            films.told(),
            std::fs::metadata(&to).map_or(0, |m| m.len())
        );
    }
}

/// Pictures and a video of a training for showing it to somebody, 1920 x 1080, into `TMDS_RENDER_DIR`: from above in the colours of its course, and behind a car in the
/// middle of the crowd. `PACK`: the file of one that was driven on a track of the game.
#[cfg(windows)]
#[test]
#[ignore = "needs TMDS_ROM, PACK and TMDS_RENDER_DIR"]
fn write_a_training_to_show() {
    let Some(gpu) = gpu("write_a_training_to_show") else {
        return;
    };
    let dir = PathBuf::from(std::env::var_os("TMDS_RENDER_DIR").expect("TMDS_RENDER_DIR"));
    let file = std::env::var_os("PACK").expect("PACK");
    let pack = tmds_sim::pack::Pack::read(&std::fs::read(file).expect("the file"));
    let pack = pack.expect("a pack");
    let name = pack.common().track.name.clone().expect("one of the game's");
    let mut w = Window::new(Some(&gpu), [1280, 800]);
    w.host = crate::host::Host::new(&w.ctx);
    let mut v = rom_view(&w);
    v.select(&name).expect("selects");
    settle_whole(&mut w, &mut v);
    let opened = w
        .host
        .shell()
        .session()
        .open_crowd("A training", pack.into());
    let number = opened.expect("opens");
    let set = json!({ "crowd": number, "colour": "training", "lines": true });
    call(&w, "crowds.set", set);
    let patience = Patience::new();
    while v.playback.state().crowds()[0].count().coming > 0 {
        frame(&mut w, &mut v, Vec::new());
        patience.check("the tries");
    }
    // One from the middle of those that have finished, for the camera.
    let middle = {
        let s = v.playback.state();
        let c = &s.crowds()[0];
        c.best(c.finished() / 2).last().expect("a try").number
    };
    call(
        &w,
        "crowds.keep",
        json!({ "crowd": number, "number": middle }),
    );
    settle_whole(&mut w, &mut v);
    call(&w, "ghosts.follow", json!({ "ghost": "last" }));
    for medal in ["gold", "silver", "bronze"] {
        call(&w, "ghosts.set", json!({ "ghosts": medal, "shown": false }));
    }
    settle_whole(&mut w, &mut v);
    let films = v.films.clone();
    let make = |w: &mut Window, v: &mut TracksView, name: &str, from: i32, to: i32| {
        let is_video = to - from > 1;
        let kind = if is_video { "mp4" } else { "pictures" };
        let place = dir.join(if is_video {
            format!("{name}.mp4")
        } else {
            name.into()
        });
        let with = json!({
            "size_px": [1920, 1080], "rate": 60, "from_step": from, "to_step": to, "quality": "good", "kind": kind, "music": false,
            "without": ["names", "race_display"],
        });
        // What this computer can make is found out first.
        let patience = Patience::new();
        while let Err(e) = films.export(&w.ctx, &w.host, v, with.clone(), path(&place)) {
            assert_eq!(e.kind, Kind::NotReady, "{e}");
            turn(w, v, &films);
            patience.check("the encoder");
        }
        let told = finish(w, v, &films);
        println!("{name}: {told:?}");
        assert!(!told.1);
    };
    v.set_mode(Mode::Overview);
    (v.orbit.distance, v.orbit_untouched) = (v.orbit.distance * 0.74, false);
    v.orbit.pitch = 1.0;
    make(&mut w, &mut v, "above", 1000, 1001);
    v.orbit.pitch = 0.8;
    make(&mut w, &mut v, "training", 0, 900);
    v.set_mode(Mode::Follow);
    make(&mut w, &mut v, "behind", 1000, 1001);
}

/// The view with three made-up ghosts, all there, and with sounds.
fn made_up(gpu: &Gpu) -> (Window, TracksView, Films) {
    let mut w = Window::new(Some(gpu), [1000, 700]);
    let mut v = view(&w);
    v.sound = RaceSound::made_up(output());
    settle(&mut w, &mut v);
    v.set_mode(Mode::Follow);
    let films = v.films.clone();
    (w, v, films)
}

/// Numbered pictures, small and few.
fn small() -> Json {
    json!({ "kind": "pictures", "size_px": [96, 64], "rate": 30, "from_step": 20, "to_step": 40 })
}

fn path(path: &Path) -> To {
    To::Path {
        path: path.into(),
        if_there: tmds_video::IfThere::Refuse,
        folder: None,
    }
}

fn begin(w: &Window, v: &TracksView, films: &Films, with: Json, to: To) -> Json {
    let begun = films.export(&w.ctx, &w.host, v, with, to);
    begun.unwrap_or_else(|e| panic!("{e}"))
}

/// A turn of the app: the film's, then a pass of the UI.
fn turn(w: &mut Window, v: &mut TracksView, films: &Films) {
    films.turn(&w.ctx, &w.host);
    frame(w, v, Vec::new());
}

fn finish(w: &mut Window, v: &mut TracksView, films: &Films) -> (String, bool) {
    let patience = Patience::new();
    while films.is_busy() {
        turn(w, v, films);
        patience.check_steps("the end of the film", films.step());
    }
    films.told().expect("a word about it")
}

/// Threads write and remove the pictures.
fn wait_for_the_files() {
    let most = std::time::Duration::from_secs(60);
    assert!(tmds_video::beside::wait_for_all(most));
}

fn call(w: &Window, name: &str, params: Json) {
    let shell = w.host.shell();
    let done = shell.session().call(Caller::Person, name, params);
    done.unwrap_or_else(|e| panic!("{name}: {e}"));
}

/// Somebody drives, and the race runs.
fn at_the_wheel(w: &mut Window, v: &mut TracksView) {
    call(w, "drive.start", json!({}));
    let patience = Patience::new();
    while v.playback.state().drive.wheel().is_none() {
        w.frame(Vec::new(), |ui| assert!(v.drive_ui(ui)));
        patience.check("the car");
    }
    // Without the card that explains the keys, which waits for a real one.
    call(w, "drive.step", json!({ "steps": 1 }));
    call(w, "drive.resume", json!({}));
    let s = v.playback.state();
    assert!(s.drive.wheel().is_some_and(tmds_session::Wheel::is_running));
}

/// Every file in a folder, with what is in it.
fn all_of(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let read = |n: String| {
        let bytes = std::fs::read(folder.join(&n)).expect("reads");
        (n, bytes)
    };
    names(folder).into_iter().map(read).collect()
}

/// The same race gives the same film, whether the race stands on the screen or the visitor plays, drives and looks elsewhere meanwhile.
#[test]
fn nothing_that_happens_meanwhile_gets_into_a_film() {
    let Some(gpu) = gpu("nothing_that_happens_meanwhile_gets_into_a_film") else {
        return;
    };
    let place = Place::new("meanwhile");
    let (mut w, mut v, films) = made_up(&gpu);
    let to = place.0.join("quiet");
    let answer = begin(&w, &v, &films, small(), path(&to));
    // 20 steps are a third of a second.
    assert_eq!(answer["pictures"], 11);
    assert_eq!(answer["sound"], true);
    let job = answer["job"].as_str().expect("a job").to_owned();
    let (text, is_error) = finish(&mut w, &mut v, &films);
    assert_eq!((text.as_str(), is_error), ("Saved as quiet.", false));
    let got = w
        .host
        .shell()
        .session()
        .call(Caller::Person, "jobs.get", json!({ "job": job }));
    let got = got.expect("known");
    assert_eq!(
        (&got["state"], &got["file"]),
        (&json!("done"), &json!("quiet"))
    );
    let quiet = all_of(&to);
    let mut want: Vec<String> = (0..11).map(|n| format!("picture-{n:06}.png")).collect();
    want.push("sound.wav".into());
    assert_eq!(quiet.iter().map(|f| f.0.clone()).collect::<Vec<_>>(), want);
    // 11 pictures of 1600 samples, each 4 bytes.
    assert_eq!(quiet[11].1.len(), 44 + 11 * 1600 * 4);
    assert!(quiet[11].1[44..].iter().any(|b| *b != 0), "it is heard");

    let to = place.0.join("busy");
    begin(&w, &v, &films, small(), path(&to));
    // The film waits for whoever drives. They begin before its first turn, or a fast computer would be done with it.
    at_the_wheel(&mut w, &mut v);
    for _ in 0..20 {
        turn(&mut w, &mut v, &films);
    }
    let patience = Patience::new();
    while !to.exists() {
        patience.check("the folder");
    }
    assert_eq!(names(&to), Vec::<String>::new());
    w.frame(Vec::new(), |ui| films.line(ui));
    assert!(
        w.text.contains("The video waits while you drive."),
        "{}",
        w.text
    );
    assert!(films.is_busy());
    call(&w, "drive.stop", json!({}));
    // Another ghost, another camera, and in the end no race at all.
    v.playback.run(GhostsFollow::of(Medal::Bronze));
    v.set_mode(Mode::Overview);
    v.playback.play();
    turn(&mut w, &mut v, &films);
    v.playback.open(None);
    assert!(!finish(&mut w, &mut v, &films).1);
    let busy = all_of(&to);
    assert!(quiet == busy, "it is another film");
    if draws(&gpu, "nothing_that_happens_meanwhile_gets_into_a_film") {
        assert!(quiet[0].1 != quiet[10].1, "nothing moves");
    }
}

/// Whoever hunts a time stays at the wheel. The film goes on while the race is paused, and while the car stands behind the line.
#[test]
fn a_film_goes_on_while_the_car_stands() {
    let Some(gpu) = gpu("a_film_goes_on_while_the_car_stands") else {
        return;
    };
    let place = Place::new("stands");
    let (mut w, mut v, films) = made_up(&gpu);
    let status = |v: &TracksView| {
        let s = v.playback.state();
        s.drive.wheel().expect("somebody drives").status()
    };
    // Behind the line with the card, and with the line that is there instead when finished drives are stored by themselves.
    let ways = [Status::Paused, Status::Over, Status::Over];
    for (n, want) in ways.into_iter().enumerate() {
        w.host.shell().session().store_finished(n == 2);
        let to = place.0.join(n.to_string());
        begin(&w, &v, &films, small(), path(&to));
        at_the_wheel(&mut w, &mut v);
        for _ in 0..10 {
            films.turn(&w.ctx, &w.host);
        }
        assert!(films.is_busy(), "it waits while the race runs");
        if want == Status::Paused {
            call(&w, "drive.pause", json!({}));
        } else {
            call(&w, "drive.hold", json!({ "accelerate": true }));
            call(&w, "drive.step", json!({ "steps": 10_800 }));
        }
        assert_eq!(status(&v), want);
        w.frame(Vec::new(), |ui| assert!(v.drive_ui(ui)));
        assert_eq!(v.has_finish_line(), n == 2);
        let patience = Patience::new();
        while films.is_busy() {
            films.turn(&w.ctx, &w.host);
            patience.check_steps("the film", films.step());
        }
        assert!(films.is_saved(), "{:?}", films.told());
        assert_eq!(names(&to).len(), 12);
        assert!(v.playback.state().drive.is_on(), "they are still there");
        call(&w, "drive.stop", json!({}));
        settle(&mut w, &mut v);
    }
}

/// A film may take as long as it does, but one that stands still is noticed. Here it waits for a drive that never ends.
#[test]
fn a_film_that_stands_still_is_noticed() {
    let Some(gpu) = gpu("a_film_that_stands_still_is_noticed") else {
        return;
    };
    let place = Place::new("still");
    let (mut w, mut v, films) = made_up(&gpu);
    begin(&w, &v, &films, small(), path(&place.0.join("a")));
    at_the_wheel(&mut w, &mut v);
    let most = std::time::Duration::from_millis(300);
    let patience = Patience::of(most);
    let waits = std::panic::AssertUnwindSafe(|| {
        while films.is_busy() {
            films.turn(&w.ctx, &w.host);
            patience.check_steps("the film", films.step());
        }
    });
    let why = std::panic::catch_unwind(waits).expect_err("it stands still");
    let why = why.downcast::<String>().expect("words");
    assert!(why.contains("never comes: the film, Pictures 0"), "{why}");
    // The bound begins again with every step, however long all of them take.
    let (patience, start) = (Patience::of(most), std::time::Instant::now());
    for n in 0.. {
        patience.check_steps("steps", n.to_string());
        if start.elapsed() > 2 * most {
            break;
        }
        std::thread::sleep(most / 10);
    }
    call(&w, "drive.stop", json!({}));
    finish(&mut w, &mut v, &films);
}

/// The graphics card goes away before there is any picture. Nobody waits for one then.
#[test]
fn a_film_without_a_card_ends_at_once() {
    let Some(gpu) = gpu("a_film_without_a_card_ends_at_once") else {
        return;
    };
    let place = Place::new("lost");
    let (w, v, films) = made_up(&gpu);
    begin(&w, &v, &films, small(), path(&place.0.join("a")));
    let health = &v.screen.gpu.as_ref().expect("a GPU").shared.health;
    health.simulate_loss();
    films.turn(&w.ctx, &w.host);
    assert!(!films.is_busy(), "in the first turn");
    let (text, is_error) = films.told().expect("a word");
    assert!(
        is_error && text.contains("graphics card was lost"),
        "{text}"
    );
    wait_for_the_files();
    assert_eq!(place.names(), Vec::<String>::new());
    // Nor does another one begin.
    let e = films.export(&w.ctx, &w.host, &v, small(), path(&place.0.join("b")));
    assert_eq!(e.expect_err("no card").why(), Some("no_graphics"));
}

#[test]
fn a_cancelled_film_leaves_nothing() {
    let Some(gpu) = gpu("a_cancelled_film_leaves_nothing") else {
        return;
    };
    let place = Place::new("cancelled");
    let (mut w, mut v, films) = made_up(&gpu);
    let mut long = small();
    // Far more than one turn can make.
    (long["to_step"], long["rate"]) = (300.into(), 240.into());
    long["size_px"] = json!([640, 360]);
    let answer = begin(&w, &v, &films, long.clone(), path(&place.0.join("a")));
    let patience = Patience::new();
    let pictures = |place: &Place| match place.0.join("a") {
        a if a.exists() => names(&a).len(),
        _ => 0,
    };
    while pictures(&place) == 0 {
        turn(&mut w, &mut v, &films);
        patience.check_steps("the first picture", films.step());
    }
    // A second one has to wait.
    let e = films.export(&w.ctx, &w.host, &v, long.clone(), path(&place.0.join("b")));
    assert_eq!(e.expect_err("busy").kind, Kind::Busy);
    w.frame(Vec::new(), |ui| films.line(ui));
    assert!(w.text.contains("Saving a video"), "{}", w.text);
    w.click("Cancel", |ui| films.line(ui));
    let (text, is_error) = finish(&mut w, &mut v, &films);
    assert!(text.contains("cancelled") && !is_error, "{text}");
    wait_for_the_files();
    assert_eq!(place.names(), Vec::<String>::new());
    let job = answer["job"].as_str().and_then(|j| j[1..].parse().ok());
    let session = w.host.shell().session();
    let state = session.job(tmds_session::JobId(job.expect("a job")));
    let Some(JobState::Failed(e)) = state else {
        panic!("{state:?}");
    };
    assert_eq!(e.kind, Kind::Cancelled);
    drop(session);
    // Its line goes when somebody has read it.
    w.frame(Vec::new(), |ui| films.line(ui));
    w.click("OK", |ui| films.line(ui));
    assert_eq!(films.told(), None);

    // One that does not even end is let go.
    begin(&w, &v, &films, long.clone(), path(&place.0.join("d")));
    films.turn(&w.ctx, &w.host);
    films.abandon(&w.host);
    assert!(!films.is_busy() && films.told().expect("a word").1);

    // The window closes in the middle.
    begin(&w, &v, &films, long, path(&place.0.join("c")));
    films.turn(&w.ctx, &w.host);
    assert!(films.is_busy());
    let patience = Patience::new();
    while !place.0.join("c").exists() {
        patience.check("the folder");
    }
    drop((v, films));
    wait_for_the_files();
    assert_eq!(place.names(), Vec::<String>::new());
}

/// What the line at the bottom says of a film that is made again.
const AGAIN: &str = "The video encoder stood still. Making it again. Saving a video: ";

/// What a program or a person is told of a job.
fn job(w: &Window, who: Caller, answer: &Json) -> Json {
    let ask = json!({ "job": answer["job"] });
    let shell = w.host.shell();
    let is = shell.session().call(who, "jobs.get", ask);
    is.expect("known")
}

/// Until the film is made once more, and has some pictures again.
fn until_it_begins_again(w: &mut Window, v: &mut TracksView, films: &Films) {
    let patience = Patience::new();
    while !films.step().ends_with("in try 2") {
        turn(w, v, films);
        patience.check_steps("another try", films.step());
    }
}

/// The encoder stands still in the middle. The film begins again by itself, and is the one that was asked for: whatever is on the screen by then.
#[test]
fn a_film_whose_encoder_stands_still_is_made_again() {
    let Some(gpu) = gpu("a_film_whose_encoder_stands_still_is_made_again") else {
        return;
    };
    let place = Place::new("again");
    let (mut w, mut v, films) = made_up(&gpu);
    let to = place.0.join("one");
    begin(&w, &v, &films, small(), path(&to));
    finish(&mut w, &mut v, &films);
    let want = all_of(&to);
    assert_eq!(want.len(), 12);

    stand_still(&[Some(5), None]);
    let to = place.0.join("two");
    let answer = begin(&w, &v, &films, small(), path(&to));
    let patience = Patience::new();
    while job(&w, Caller::Person, &answer)["done"] != 5 {
        turn(&mut w, &mut v, &films);
        patience.check_steps("some pictures", films.step());
    }
    assert_eq!(job(&w, Caller::Person, &answer)["attempt"], 1);
    // Another ghost, another camera, and then no race at all.
    v.playback.run(GhostsFollow::of(Medal::Bronze));
    v.set_mode(Mode::Overview);
    v.playback.play();
    turn(&mut w, &mut v, &films);
    v.playback.open(None);
    until_it_begins_again(&mut w, &mut v, &films);
    // It counts from the beginning again, and says why.
    let is = job(&w, Caller::Person, &answer);
    assert_eq!(
        [&is["state"], &is["attempt"], &is["of"]],
        [&json!("running"), &json!(2), &json!(11)]
    );
    assert!(is["done"].as_u64() < Some(5), "{is}");
    w.frame(Vec::new(), |ui| films.line(ui));
    assert!(w.text.contains(AGAIN), "{}", w.text);
    let told = finish(&mut w, &mut v, &films);
    assert_eq!(told, ("Saved as two.".into(), false));
    assert!(all_of(&to) == want, "it is another film");
    assert_eq!(place.names(), ["one", "two"]);
    let is = job(&w, Caller::Person, &answer);
    assert_eq!(
        [&is["state"], &is["file"], &is["attempt"]],
        [&json!("done"), &json!("two"), &json!(2)]
    );
}

/// If it stands still once more, that is that: it is said, and nothing is left. And whoever cancels is heard, also while it stands still, and while it is made again.
#[test]
fn a_film_is_made_again_once_and_can_be_cancelled() {
    let Some(gpu) = gpu("a_film_is_made_again_once_and_can_be_cancelled") else {
        return;
    };
    let place = Place::new("twice");
    let (mut w, mut v, films) = made_up(&gpu);
    // The third would go well, but there is none.
    stand_still(&[Some(5), Some(3), None]);
    let answer = begin(&w, &v, &films, small(), path(&place.0.join("a")));
    let (text, is_error) = finish(&mut w, &mut v, &films);
    assert!(is_error, "{text}");
    assert_eq!(
        text,
        "No video was saved. The video encoder stood still for 2 minutes, so the video was given up. Nothing of it is left. Try again."
    );
    let is = job(&w, Caller::Person, &answer);
    assert_eq!(
        [&is["state"], &is["attempt"], &is["error"]["data"]["why"]],
        [&json!("failed"), &json!(2), &json!("encoder")],
        "{is}"
    );
    wait_for_the_files();
    assert_eq!(place.names(), Vec::<String>::new());

    // While it stands still, between the two tries, and in the second.
    for when in 0..3 {
        stand_still(&[Some(5), Some(3)]);
        let answer = begin(&w, &v, &films, small(), path(&place.0.join("b")));
        let patience = Patience::new();
        while job(&w, Caller::Person, &answer)["done"] != 5 {
            turn(&mut w, &mut v, &films);
            patience.check_steps("some pictures", films.step());
        }
        // A disk that takes its time: the second try waits for it, and the window does not.
        let (disk, slow) = std::sync::mpsc::channel::<()>();
        if when == 1 {
            let _ = tmds_video::beside::beside(move || slow.recv()).expect("a thread");
            while films.step() != "before try 2" {
                turn(&mut w, &mut v, &films);
                patience.check_steps("the end of the first try", films.step());
            }
            for _ in 0..5 {
                turn(&mut w, &mut v, &films);
            }
            assert_eq!(films.step(), "before try 2");
            let is = job(&w, Caller::Person, &answer);
            assert_eq!([&is["done"], &is["attempt"]], [&json!(0), &json!(2)]);
        } else if when == 2 {
            until_it_begins_again(&mut w, &mut v, &films);
        }
        w.frame(Vec::new(), |ui| films.line(ui));
        let says = |what: &str| w.text.contains(what);
        assert_eq!(
            [says("Making it again."), says(AGAIN)],
            [when > 0, when == 2],
            "{}",
            w.text
        );
        w.click("Cancel", |ui| films.line(ui));
        turn(&mut w, &mut v, &films);
        assert!(!films.is_busy(), "at once");
        let (text, is_error) = films.told().expect("a word");
        assert!(text.contains("cancelled") && !is_error, "{text}");
        drop(disk);
        wait_for_the_files();
        assert_eq!(place.names(), Vec::<String>::new());
    }
    stand_still(&[]);
}

/// The person's film comes first: a program's waits meanwhile, goes on after it, and can be stopped while it waits.
#[test]
fn the_persons_film_comes_before_a_programs() {
    let Some(gpu) = gpu("the_persons_film_comes_before_a_programs") else {
        return;
    };
    let place = Place::new("first");
    let (mut w, mut v, films) = made_up(&gpu);
    let order = |v: &TracksView, to: i64| Order {
        from: 20,
        to,
        size: (96, 64),
        rate: tmds_video::Ratio { num: 60, den: 1 },
        as_pictures: true,
        ..Order::usual(Ends::of(&v.playback.state()))
    };
    let begin = |w: &Window, v: &TracksView, name: &str, to: i64, program: Option<&str>| {
        let job = w.host.shell().session().begin_film(Caller::Connection(1));
        let whose = Whose::of(job, program.map(str::to_owned));
        let film = |o: &crate::tracks::film::FilmOrder| v.race_film(&w.ctx, o);
        let to_there = path(&place.0.join(name));
        (
            films.begin(&w.ctx, order(v, to), to_there, whose, film),
            job,
        )
    };
    let state = |w: &Window, job| w.host.shell().session().job(job).cloned();
    // The last time the encoder has stood still for theirs, and it is being made again when the person wants one.
    for (stops, stands_still) in [(false, false), (true, false), (false, true), (true, true)] {
        let of = format!("{stops} {stands_still}");
        let [theirs, mine] = [format!("theirs {of}"), format!("mine {of}")];
        stand_still(if stands_still { &[Some(5)] } else { &[] });
        let (begun, theirs_job) = begin(&w, &v, &theirs, 300, Some("a program"));
        begun.expect("begins");
        let patience = Patience::new();
        while !place.0.join(&theirs).exists() {
            turn(&mut w, &mut v, &films);
            patience.check_steps("its first picture", films.step());
        }
        if stands_still {
            until_it_begins_again(&mut w, &mut v, &films);
        }
        assert!(films.is_busy() && !films.is_busy_for_the_person());
        let (busy, _) = begin(&w, &v, "another", 40, Some("another program"));
        assert_eq!(busy.expect_err("one at a time").kind, Kind::Busy);
        let (begun, mine_job) = begin(&w, &v, &mine, 40, None);
        begun.expect("comes first");
        assert!(films.is_busy_for_the_person());
        w.frame(Vec::new(), |ui| films.line(ui));
        assert!(
            w.text
                .contains("a program: This video waits until yours is saved.")
        );
        films.turn(&w.ctx, &w.host);
        let waits_for = |job| w.host.shell().session().film_waits_for(job);
        assert_eq!([theirs_job, mine_job].map(waits_for), [Some("video"), None]);
        if stops {
            w.host
                .shell()
                .session()
                .call_off_film(theirs_job, tmds_session::OffBy::Caller);
        }
        let patience = Patience::new();
        while state(&w, mine_job) == Some(JobState::Running) {
            turn(&mut w, &mut v, &films);
            patience.check_steps("mine", films.step());
        }
        assert_eq!(state(&w, mine_job), Some(JobState::Done));
        if !stops {
            assert_eq!(state(&w, theirs_job), Some(JobState::Running));
        }
        let attempt = |job| w.host.shell().session().film_attempt(job);
        assert_eq!(
            [theirs_job, mine_job].map(attempt),
            [Some(1 + u8::from(stands_still)), Some(1)]
        );
        let (text, _) = finish(&mut w, &mut v, &films);
        wait_for_the_files();
        assert_eq!(
            names(&place.0.join(&mine)).len(),
            22,
            "21 pictures and the sound"
        );
        match state(&w, theirs_job) {
            Some(JobState::Done) if !stops => {
                assert_eq!(text, format!("a program: Saved as {theirs}."));
                assert_eq!(names(&place.0.join(&theirs)).len(), 282);
            }
            Some(JobState::Failed(e)) if stops => {
                assert_eq!(e.kind, Kind::Cancelled);
                assert!(!place.0.join(&theirs).exists());
            }
            other => panic!("{other:?}"),
        }
        // What became of mine is still said beside it.
        w.frame(Vec::new(), |ui| films.line(ui));
        assert!(w.text.contains(&format!("Saved as {mine}.")), "{}", w.text);
    }
}

#[test]
fn what_cannot_be_is_refused_before_anything_is_written() {
    let Some(gpu) = gpu("what_cannot_be_is_refused_before_anything_is_written") else {
        return;
    };
    let place = Place::new("refused");
    let (mut w, mut v, films) = made_up(&gpu);
    let with = |more: Json| {
        let mut p = small();
        for (k, v) in more.as_object().expect("an object") {
            p[k] = v.clone();
        }
        p
    };
    for (more, field) in [
        (json!({ "size_px": [97, 63], "kind": "mp4" }), "size"),
        (json!({ "size_px": [8000, 64] }), "size_px"),
        (json!({ "size_px": [10, 10] }), "size"),
        (json!({ "from_step": -500 }), "from_step"),
        (
            json!({ "from_step": -100, "countdown": false }),
            "from_step",
        ),
        (json!({ "to_step": 20 }), "to_step"),
        (json!({ "to_step": 99_999 }), "to_step"),
        (json!({ "rate": 1000 }), "rate"),
        (json!({ "speed": 0.0 }), "speed"),
        (json!({ "speed": -1.0 }), "speed"),
        (json!({ "speed": 0.5, "sound": true }), "sound"),
        // `a` is not called like a video.
        (json!({ "size_px": [96, 64], "kind": "mp4" }), "to"),
    ] {
        let patience = Patience::new();
        let e = loop {
            let to = path(&place.0.join("a"));
            match films.export(&w.ctx, &w.host, &v, with(more.clone()), to) {
                Ok(_) => panic!("{more}: not refused"),
                Err(e) if e.kind == Kind::NotReady => patience.check("the encoder's answer"),
                // Where there is no encoder nobody gets so far.
                Err(e) if e.kind == Kind::Unavailable && field == "to" => break None,
                Err(e) => break Some(e),
            }
        };
        let Some(e) = e else { continue };
        assert_eq!(e.kind, Kind::Invalid, "{more}: {e}");
        assert!(e.data.contains(&("field", json!(field))), "{more}: {e}");
    }
    // The plan is the same without a file.
    let plan = |more: Json| films.get_plan(&w.ctx, &w.host.studio(), with(more));
    // The limits are those of the schema.
    let schema = tmds_session::spec("video.export").expect("there").schema();
    for (field, step) in [("rate", 1.0), ("speed", 0.01)] {
        let of = &schema["properties"][field];
        let limit = |name: &str| of[name].as_f64().expect("a limit");
        let number = |v: f64| match field {
            "rate" => json!(v as i64),
            _ => json!(v),
        };
        for (inside, outside) in [
            (limit("minimum"), limit("minimum") - step),
            (limit("maximum"), limit("maximum") + step),
        ] {
            plan(json!({ field: number(inside) })).unwrap_or_else(|e| panic!("{field}: {e}"));
            let e = plan(json!({ field: number(outside) })).expect_err("outside");
            assert_eq!(e.kind, Kind::Invalid, "{field} {outside}");
        }
    }
    let p = plan(json!({ "speed": 0.25 })).expect("a plan");
    assert_eq!((&p["pictures"], &p["sound"]), (&json!(41), &json!(false)));
    let p = plan(json!({ "from_step": null, "to_step": null })).expect("a plan");
    // Gold, which is alone, takes 300 steps, and its recording is 50 longer.
    assert_eq!((&p["from_step"], &p["to_step"]), (&json!(0), &json!(350)));
    assert_eq!(
        (&p["possible"], &p["countdown"]),
        (&json!(true), &json!(false))
    );
    // The countdown is there if somebody says so, or begins before everybody.
    let p = plan(json!({ "from_step": null, "countdown": true })).expect("a plan");
    assert_eq!(
        (&p["from_step"], &p["countdown"]),
        (&json!(-181), &json!(true))
    );
    let p = plan(json!({ "from_step": -181 })).expect("a plan");
    assert_eq!(p["countdown"], true);
    // What the person has on the screen makes no difference: whoever calls cannot see it.
    let on_the_screen = |v: &TracksView, on: bool| {
        v.playback.run(tmds_session::PlaybackSet {
            countdown: Some(on),
            ..tmds_session::PlaybackSet::of()
        });
    };
    on_the_screen(&v, true);
    for from in [Json::Null, json!(0), json!(20)] {
        let p = plan(json!({ "from_step": from })).expect("a plan");
        assert_eq!(p["countdown"], false, "from {from}");
    }
    on_the_screen(&v, false);
    // A head start is none.
    let head_start = |v: &TracksView, steps: i32| {
        v.playback.run(tmds_session::GhostsSet {
            offset_steps: steps.into(),
            ..tmds_session::GhostsSet::of(Medal::Gold)
        });
    };
    head_start(&v, -50);
    for from in [Json::Null, json!(-50), json!(-1)] {
        let p = plan(json!({ "from_step": from })).expect("a plan");
        assert_eq!(p["countdown"], false, "from {from}");
    }
    head_start(&v, 0);
    assert!(plan(json!({ "nonsense": 1 })).is_err());

    // A folder that is there is nobody's to fill.
    let there = place.0.join("there");
    std::fs::create_dir(&there).expect("a folder");
    begin(&w, &v, &films, small(), path(&there));
    let (text, is_error) = finish(&mut w, &mut v, &films);
    assert!(
        is_error && text.starts_with("No video was saved."),
        "{text}"
    );
    assert_eq!(names(&there), Vec::<String>::new());
    // Without a ghost there is nothing to see.
    v.playback.show([false; 3]);
    let e = films.export(&w.ctx, &w.host, &v, small(), path(&there));
    assert_eq!(e.expect_err("nobody").why(), Some("no_ghost"));
    v.playback.open(None);
    let e = films.export(&w.ctx, &w.host, &v, small(), path(&there));
    assert_eq!(e.expect_err("no race").why(), Some("no_track"));
}

/// The button, the card, a choice, and the film is there.
#[test]
fn a_film_by_hand() {
    let Some(gpu) = gpu("a_film_by_hand") else {
        return;
    };
    let place = Place::new("by-hand");
    let (mut w, mut v, films) = made_up(&gpu);
    // Then numbered pictures are offered.
    films.take_the_encoder_away();
    films.choose_next(Some(place.0.join("by hand")));
    let show = |ui: &mut egui::Ui, v: &mut TracksView| {
        v.leave_the_film_card(ui.ctx());
        v.ghost_frame(ui);
        let rect = ui.available_rect_before_wrap();
        v.viewport(ui);
        v.film_over(ui, rect);
    };
    v.playback
        .run(PlaybackSeek::of(tmds_session::Moment::Step(330.0)));
    v.playback.play();
    w.click("Save as video", |ui| show(ui, &mut v));
    assert!(!v.playback.playing(), "it stands while somebody chooses");
    for said in [
        "the start",
        "the finish",
        "1920 x 1080",
        "With sound",
        "Close",
    ] {
        assert!(w.text.contains(said), "{said}: {}", w.text);
    }
    // Escape closes an open list, and then the card.
    let escape = || {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    w.click("1920 x 1080", |ui| show(ui, &mut v));
    assert!(w.text.contains("1280 x 720"), "a list: {}", w.text);
    for (list, card) in [(false, true), (false, false)] {
        w.frame(escape(), |ui| show(ui, &mut v));
        for _ in 0..30 {
            w.frame(Vec::new(), |ui| show(ui, &mut v));
        }
        assert_eq!(w.text.contains("1280 x 720"), list, "{}", w.text);
        assert_eq!(w.text.contains("With sound"), card, "{}", w.text);
    }
    w.click("Save as video", |ui| show(ui, &mut v));
    assert!(w.text.contains("no video encoder"), "{}", w.text);
    w.click("Save numbered pictures instead", |ui| show(ui, &mut v));
    // The card has another size now.
    for _ in 0..3 {
        w.frame(Vec::new(), |ui| show(ui, &mut v));
    }
    w.click("the start", |ui| show(ui, &mut v));
    w.click("here, where", |ui| show(ui, &mut v));
    w.click("1920 x 1080", |ui| show(ui, &mut v));
    w.click("1280 x 720", |ui| show(ui, &mut v));
    assert!(
        w.text
            .contains("pictures, seen with the camera you have now"),
        "{}",
        w.text
    );
    assert!(w.text.contains("0:00 long"), "{}", w.text);
    w.click("Save video", |ui| show(ui, &mut v));
    assert!(
        !w.text.contains("With sound"),
        "the card is closed: {}",
        w.text
    );
    let (text, is_error) = finish(&mut w, &mut v, &films);
    assert_eq!((text.as_str(), is_error), ("Saved as by hand.", false));
    // From step 330 or a little later to the end of the recording, at 350.
    let all = names(&place.0.join("by hand"));
    assert!((5..25).contains(&all.len()), "{} files", all.len());
    assert!(all.contains(&"sound.wav".to_owned()));

    // Whoever changes their mind in the dialog gets no film, and no reproach, and the last one is still spoken of.
    films.choose_next(None);
    w.frame(Vec::new(), |ui| show(ui, &mut v));
    w.click("Save as video", |ui| show(ui, &mut v));
    w.click("Save video", |ui| show(ui, &mut v));
    let patience = Patience::new();
    while films.is_busy() {
        turn(&mut w, &mut v, &films);
        patience.check("the dialog's end");
    }
    assert_eq!(films.told(), Some(("Saved as by hand.".into(), false)));
    assert_eq!(place.names(), ["by hand"]);

    // Slow motion is silent, and the card says so without anybody pointing at something.
    w.click("Save as video", |ui| show(ui, &mut v));
    w.click("More", |ui| show(ui, &mut v));
    for _ in 0..30 {
        w.frame(Vec::new(), |ui| show(ui, &mut v));
    }
    assert!(!w.text.contains("will be silent"), "{}", w.text);
    assert!(w.text.contains("With music"), "{}", w.text);
    let speeds = w.places.iter().filter(|(t, _)| t == "1x");
    let at = speeds.map(|(_, r)| r.center()).next_back();
    w.click_at(at.expect("the speed"), |ui| show(ui, &mut v));
    w.click("1/4x", |ui| show(ui, &mut v));
    assert!(w.text.contains("will be silent"), "{}", w.text);
}

/// On a phone the buttons at the bottom can be reached, while a film is made and when it is there, however long its name is.
#[test]
fn the_buttons_are_within_reach_on_a_phone() {
    let Some(gpu) = gpu("the_buttons_are_within_reach_on_a_phone") else {
        return;
    };
    let place = Place::new("phone");
    let (mut w, mut v, films) = made_up(&gpu);
    let to = "a race with a very long name that says when and where and how it was driven";
    begin(&w, &v, &films, small(), path(&place.0.join(to)));
    // It waits for as long as somebody drives.
    at_the_wheel(&mut w, &mut v);
    films.turn(&w.ctx, &w.host);
    w.size = [390, 700];
    // What cannot be seen whole is not found.
    w.frame(Vec::new(), |ui| films.line(ui));
    for said in ["Cancel", "The video waits while you drive."] {
        assert!(w.find(said).is_some(), "{said}: {}", w.text);
    }
    call(&w, "drive.stop", json!({}));
    w.size = [1000, 700];
    let (text, _) = finish(&mut w, &mut v, &films);
    assert!(text.contains(to), "{text}");
    w.size = [390, 700];
    w.frame(Vec::new(), |ui| films.line(ui));
    let show = if cfg!(any(windows, target_os = "macos")) {
        "Show in folder"
    } else {
        "OK"
    };
    for button in [show, "OK"] {
        assert!(w.find(button).is_some(), "{button}: {}", w.text);
    }
    // The words go on in the next line instead of leaving the window.
    let words = w.find("a race with a very long name").expect("the words");
    assert!(words.right() <= 390.0 && words.height() > 20.0, "{words:?}");
}

// --- against the ROM ----------------------------------------------------------------------------------------

/// What `ffmpeg` reads out of a film.
#[cfg(windows)]
fn read_back(film: &Path, args: &[&str]) -> Vec<u8> {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(film)
        .args(args)
        .output()
        .expect("this test needs ffmpeg");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "ffmpeg: {said}");
    out.stdout
}

/// How far apart two pictures are on average, in steps of 255.
#[cfg(windows)]
fn apart(rgba: &[u8], rgb: &[u8]) -> f64 {
    let pairs = rgba.as_chunks::<4>().0.iter().zip(rgb.as_chunks::<3>().0);
    let off = pairs.map(|(a, b)| (0..3).map(|k| u64::from(a[k].abs_diff(b[k]))).sum::<u64>());
    off.sum::<u64>() as f64 / rgb.len() as f64
}

/// A real race as an .mp4 from Windows' own encoder: every picture is the one that belongs there, and the sound begins to the sample. With
/// `TMDS_RENDER_DIR` the film stays there, outside the repository, to be looked at.
#[cfg(windows)]
#[test]
#[ignore = "needs TMDS_ROM and ffmpeg"]
fn a_real_race_as_mp4() {
    use tmds_video::{Clock, Filled, Ratio, SoundSource};

    let Some(gpu) = gpu("a_real_race_as_mp4") else {
        return;
    };
    let place = Place::new("real");
    let mut w = Window::new(Some(&gpu), [1200, 800]);
    let mut v = rom_view(&w);
    v.select("sta/easy/0").expect("a track");
    settle_whole(&mut w, &mut v);
    v.playback.run(tmds_session::LinesSet {
        shown: true.into(),
        ..tmds_session::LinesSet::of()
    });
    v.set_mode(Mode::Follow);
    settle_whole(&mut w, &mut v);
    let films = v.films.clone();
    let size = (1280_u32, 720_u32);
    let (from, to) = (-181_i64, 420_i64);
    let with = json!({ "size_px": [size.0, size.1], "from_step": from, "to_step": to });
    let file = place.0.join("race.mp4");
    let patience = Patience::new();
    let answer = loop {
        match films.export(&w.ctx, &w.host, &v, with.clone(), path(&file)) {
            Ok(a) => break a,
            Err(e) if e.kind == Kind::NotReady => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            Err(e) => panic!("{e}"),
        }
        patience.check("the encoder's answer");
    };
    // The same race again, to compare with.
    let order = super::film::FilmOrder {
        size,
        rate: tmds_video::Ratio { num: 60, den: 1 },
        countdown: true,
        shown: super::film::Shown::default(),
        music: true,
    };
    let again = v.race_film(&w.ctx, &order).expect("a race");
    let start = std::time::Instant::now();
    let patience = Patience::new();
    let mut turns = Vec::new();
    while films.is_busy() {
        let turn = std::time::Instant::now();
        films.turn(&w.ctx, &w.host);
        turns.push(turn.elapsed());
        w.host.turn_by(&w.ctx, 0.0);
        patience.check_steps("the film", films.step());
    }
    let took = start.elapsed();
    // So long nobody can click.
    turns.sort();
    let late = turns.iter().filter(|t| t.as_millis() >= 20).count();
    println!(
        "{} turns, half of them {:.1?} or less, {late} of 20 ms or more, the longest ones {:.0?}",
        turns.len(),
        turns[turns.len() / 2],
        &turns[turns.len().saturating_sub(5)..]
    );
    let told = films.told().expect("a word");
    assert_eq!(told, ("Saved as race.mp4.".into(), false));
    assert_eq!(place.names(), ["race.mp4"], "nothing else is left");
    let rate = Ratio { num: 60, den: 1 };
    let clock = Clock::new(from, to, rate, Ratio::ONE);
    assert_eq!(answer["pictures"], clock.pictures());
    let bytes = std::fs::metadata(&file).expect("the film").len();
    println!(
        "{} pictures in {took:.1?}, {bytes} bytes, {} expected",
        clock.pictures(),
        answer["about_bytes"]
    );

    // Its pictures, one after the other.
    let args = [
        "-vf",
        "scale=in_color_matrix=bt709:in_range=tv,format=rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-",
    ];
    let all = read_back(&file, &args);
    let one = 3 * (size.0 * size.1) as usize;
    assert_eq!(all.len(), one * clock.pictures() as usize);
    let (mut worst, mut nearer, mut told_apart) = ((0.0_f64, 0), Vec::new(), 0);
    let mut sum = 0.0;
    let mut before: Option<Vec<u8>> = None;
    for (n, got) in (0..).zip(all.chunks_exact(one)) {
        let want = pixels(&gpu, &again, n, clock.picture(n));
        let off = apart(&want, got);
        sum += off;
        if off > worst.0 {
            worst = (off, n);
        }
        if let Some(b) = &before {
            let other = apart(b, got);
            // Where nothing moves nobody can tell.
            if apart(b, &drop_alpha(&want)) > 1.0 {
                told_apart += 1;
                if other <= off {
                    nearer.push(n);
                }
            }
        }
        before = Some(want);
    }
    let mean = sum / clock.pictures() as f64;
    println!(
        "off by {mean:.2} of 255, at most by {:.2} in picture {}; {told_apart} pictures differ from the one before",
        worst.0, worst.1
    );
    assert!(worst.0 < 9.0 && mean < 4.0, "{worst:?} {mean}");
    assert!(told_apart > 300, "{told_apart}");
    assert_eq!(
        nearer,
        Vec::<u64>::new(),
        "these look like the picture before"
    );

    // Its sound, against the mixer's own.
    let raw = read_back(&file, &["-map", "0:a", "-f", "f32le", "-"]);
    let got: Vec<f32> = raw
        .as_chunks::<8>()
        .0
        .iter()
        .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .collect();
    let mut sound = again.sound(clock).expect("a sound");
    let mut want = vec![[0.0_f32; 2]; clock.samples() as usize];
    let patience = Patience::new();
    while sound.fill(0, &mut want).expect("a sound") == Filled::NotYet {
        patience.check("the sound");
    }
    let peak = want
        .iter()
        .map(|s| s[0].abs().max(s[1].abs()))
        .fold(0.0, f32::max);
    println!("the loudest sample: {peak:.2}");
    assert!((0.05..0.95).contains(&peak), "{peak}");
    // The first beep, the "go", and a place in the race.
    for step in [-180, 0, 300] {
        let at = clock.first_sample_of(step) as usize;
        let piece: Vec<f32> = want[at..at + 4800].iter().map(|s| s[0]).collect();
        let fits = |shift: isize| -> f32 {
            let pairs = piece.iter().enumerate();
            pairs
                .map(|(i, s)| s * got[(at + i).saturating_add_signed(shift)])
                .sum()
        };
        let best = (-30..=30).max_by(|a, b| fits(*a).total_cmp(&fits(*b)));
        assert_eq!(best, Some(0), "the sound of step {step}");
    }
    if let Some(keep) = std::env::var_os("TMDS_RENDER_DIR") {
        std::fs::copy(&file, Path::new(&keep).join("race.mp4")).expect("a copy");
    }
}

/// A platform track as an .mp4, from before the X in the middle of it to after it: every picture is the one that belongs there, and in the lower left corner the
/// number is another one from the picture on in which the car jumps back.
#[cfg(windows)]
#[test]
#[ignore = "needs TMDS_ROM and ffmpeg"]
fn a_platform_track_as_mp4() {
    const BACK: i64 = 3313;
    let Some(gpu) = gpu("a_platform_track_as_mp4") else {
        return;
    };
    let place = Place::new("platform");
    let mut w = Window::new(Some(&gpu), [1280, 720]);
    let mut v = rom_view(&w);
    super::film_tests::drive_a_platform_track(&mut w, &mut v);
    v.set_mode(Mode::Follow);
    settle_whole(&mut w, &mut v);
    let films = v.films.clone();
    let size = (1280_u32, 720_u32);
    let (from, to) = (BACK - 30, BACK + 30);
    let with = json!({ "size_px": [size.0, size.1], "from_step": from, "to_step": to });
    let file = place.0.join("platform.mp4");
    let patience = Patience::new();
    loop {
        match films.export(&w.ctx, &w.host, &v, with.clone(), path(&file)) {
            Ok(_) => break,
            Err(e) if e.kind == Kind::NotReady => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => panic!("{e}"),
        }
        patience.check("the encoder's answer");
    }
    let rate = tmds_video::Ratio { num: 60, den: 1 };
    let order = super::film::FilmOrder {
        size,
        rate,
        countdown: false,
        shown: super::film::Shown::default(),
        music: true,
    };
    let again = v.race_film(&w.ctx, &order).expect("a race");
    let patience = Patience::new();
    while films.is_busy() {
        films.turn(&w.ctx, &w.host);
        w.host.turn_by(&w.ctx, 0.0);
        patience.check_steps("the film", films.step());
    }
    let told = films.told().expect("a word");
    assert_eq!(told, ("Saved as platform.mp4.".into(), false));
    let args = [
        "-vf",
        "scale=in_color_matrix=bt709:in_range=tv,format=rgb24",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-",
    ];
    let all = read_back(&file, &args);
    let one = 3 * (size.0 * size.1) as usize;
    let clock = tmds_video::Clock::new(from, to, rate, tmds_video::Ratio::ONE);
    assert_eq!(all.len(), one * clock.pictures() as usize);
    let (mut worst, mut seen) = (0.0_f64, std::collections::BTreeSet::new());
    for (n, got) in (0..).zip(all.chunks_exact(one)) {
        let at = clock.picture(n);
        worst = worst.max(apart(&pixels(&gpu, &again, n, at), got));
        // What the display says at that moment, as the window has it.
        let step = at.step as f64;
        v.playback
            .run(PlaybackSeek::of(tmds_session::Moment::Step(step)));
        let now = v.playback.state().race_display(None).expect("shown");
        seen.insert((at.step >= BACK, now.retries));
    }
    println!("off by {worst:.2} of 255 at most");
    assert!(worst < 9.0, "{worst}");
    let seen: Vec<_> = seen.into_iter().collect();
    assert_eq!(seen[0], (false, Some(1)));
    assert!(seen[1..].iter().all(|s| s.0 && s.1 > Some(1)), "{seen:?}");
    if let Some(keep) = std::env::var_os("TMDS_RENDER_DIR") {
        std::fs::copy(&file, Path::new(&keep).join("platform.mp4")).expect("a copy");
    }
}

/// The film that `tests/browser/films.py` compares the browsers' with: what their visitor saves, from Windows' encoder.
#[cfg(windows)]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_the_browsers_film() {
    let to = std::env::var_os("TMDS_RENDER_DIR").expect("TMDS_RENDER_DIR says where it goes");
    let to = PathBuf::from(to).join("native.mp4");
    let gpu = gpu("write_the_browsers_film").expect("a GPU");
    let mut w = Window::new(Some(&gpu), [1200, 800]);
    let mut v = rom_view(&w);
    v.select("sta/practice/0").expect("a track");
    v.set_mode(Mode::Follow);
    settle_whole(&mut w, &mut v);
    let films = v.films.clone();
    let with = json!({ "size_px": [1280, 720] });
    let patience = Patience::new();
    loop {
        let to = To::Path {
            path: to.clone(),
            if_there: tmds_video::IfThere::Replace,
            folder: None,
        };
        match films.export(&w.ctx, &w.host, &v, with.clone(), to) {
            Ok(_) => break,
            Err(e) if e.kind == Kind::NotReady => patience.check("the encoder's answer"),
            Err(e) => panic!("{e}"),
        }
    }
    while films.is_busy() {
        films.turn(&w.ctx, &w.host);
        patience.check_steps("the film", films.step());
    }
    assert_eq!(films.told(), Some(("Saved as native.mp4.".into(), false)));
}

#[cfg(windows)]
fn drop_alpha(rgba: &[u8]) -> Vec<u8> {
    let all = rgba.as_chunks::<4>().0;
    all.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
}
