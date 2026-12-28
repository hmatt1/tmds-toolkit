//! The whole app on a desktop and on a phone, for looking at: `cargo test -p tmds-app --features review-renders -- --ignored write_app_review_renders`,
//! into `TMDS_RENDER_DIR`, which must be outside the repository. With an empty library of its own.

use std::time::{Duration, Instant};

use serde_json::json;
use tmds_session::Caller;

use super::*;
use crate::library::store::Memory;
use crate::test_gpu::{Gpu, gpu};
use crate::test_ui::{Patience, Window};
use crate::tracks::ghost_lines::renders::{folder, shoot};

/// Those in README and guide.
#[path = "guide_pictures.rs"]
mod guide_pictures;

const DESKTOP: [u32; 2] = [1280, 800];
const LAPTOP: [u32; 2] = [1000, 700];
const PHONE: [u32; 2] = [390, 844];
/// The same one on its side.
const LYING: [u32; 2] = [844, 390];
const SMALL_PHONE: [u32; 2] = [360, 640];
const TABLET: [u32; 2] = [820, 1180];
const SMALL_TABLET: [u32; 2] = [960, 520];
/// The lowest one, with all bars of the browser.
const LOWEST: [u32; 2] = [640, 300];

struct App<'g> {
    app: TmdsApp,
    w: Window,
    gpu: &'g Gpu,
    dir: std::path::PathBuf,
}

impl<'g> App<'g> {
    /// An app that has just begun.
    fn new(gpu: &'g Gpu, size: [u32; 2], dir: &std::path::Path) -> Self {
        let w = Window::new(Some(gpu), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu,
            dir: dir.into(),
        };
        a.settle();
        a
    }

    fn add_the_game(&mut self) {
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        self.app.loader.load_path(&self.w.ctx, rom.into());
        let patience = Patience::new();
        while self.app.source_views.is_empty() || self.app.loader.is_busy() {
            self.frame();
            patience.check("the game");
        }
        self.settle();
    }

    fn with_the_game(gpu: &'g Gpu, size: [u32; 2], dir: &std::path::Path) -> Self {
        let mut a = Self::new(gpu, size, dir);
        a.add_the_game();
        a
    }

    /// As with the options at the start of the program (`docs/app.md`).
    fn show(&mut self, view: &str, select: &str, ghosts: Option<(&str, f64)>) {
        let startup = Startup {
            view: Some(view.to_owned()),
            select: Some(select.to_owned()),
            ghosts: ghosts.map(|g| g.0.to_owned()),
            time: ghosts.map(|g| g.1),
            ..Startup::default()
        };
        self.app.apply_startup(&startup);
        assert_eq!(self.app.error, None, "{view}, {select}");
        self.settle();
    }

    /// The app opens on **Home**. Whoever builds or plays has opened a track first.
    fn on_a_track(&mut self) {
        self.show("Tracks", "sta/practice/0", None);
    }

    /// Out of the list of all tracks, as somebody does it.
    fn opens_from_the_list(&mut self, track: &str) {
        self.go(Page::Tracks);
        if self.w.find(track).is_none() {
            self.reach_in_list(track);
        }
        self.press_last(track);
    }

    fn frame(&mut self) -> Duration {
        self.app.host.turn_by(&self.w.ctx, 1.0 / 60.0);
        self.app.films.turn(&self.w.ctx, &self.app.host);
        let app = &mut self.app;
        self.w.frame(Vec::new(), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        })
    }

    /// Until nothing moves, or for so long that it does not matter: these pictures are for looking at.
    fn settle(&mut self) {
        let (start, mut calm) = (Instant::now(), 0);
        while calm < 6 {
            let next = self.frame();
            let is_busy = self.app.host.shell().session().is_busy();
            let rests = next > Duration::from_millis(40) && !is_busy && self.app.is_settled();
            calm = if rests { calm + 1 } else { 0 };
            if start.elapsed() > Duration::from_secs(20) {
                println!("no rest: next in {next:?}, busy {is_busy}");
                return;
            }
        }
    }

    fn click(&mut self, text: &str) {
        let app = &mut self.app;
        self.w.click(text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// Clicks, and does not wait until nothing moves.
    fn press_only(&mut self, text: &str) {
        let app = &mut self.app;
        self.w.click(text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn hold(&mut self, key: eframe::egui::Key, pressed: bool) {
        let event = eframe::egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: eframe::egui::Modifiers::NONE,
        };
        let app = &mut self.app;
        self.w.frame(vec![event], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    /// A finger comes down in the middle of this text, or is lifted there.
    fn finger(&mut self, text: &str, down: bool) {
        use eframe::egui::{Event, TouchDeviceId, TouchId, TouchPhase};
        let at = self.w.find(text).map(|r| r.center());
        let event = Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase: if down {
                TouchPhase::Start
            } else {
                TouchPhase::End
            },
            pos: at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text)),
            force: None,
        };
        let app = &mut self.app;
        self.w.frame(vec![event], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    /// The step of whoever drives, once the race has begun.
    fn step(&self) -> Option<i64> {
        let session = self.app.host.shell().session();
        let w = session.state().drive.wheel()?;
        w.has_begun().then(|| w.step_now())
    }

    fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
        let patience = Patience::new();
        while !is_so(self) {
            self.frame();
            patience.check("what is waited for");
        }
    }

    /// Unfolds the card's **More**, and not the options beside the picture.
    fn more(&mut self) {
        let all = self.w.places.iter().rev();
        let at = all
            .filter(|(t, _)| t == "More")
            .map(|(_, r)| r.center())
            .next();
        let app = &mut self.app;
        self.w.click_at(at.expect("more"), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// If it is there: in a narrow window some buttons are elsewhere.
    fn click_if_there(&mut self, text: &str) {
        if self.w.find(text).is_some() {
            self.click(text);
        }
    }

    fn click_at(&mut self, at: eframe::egui::Pos2) {
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// Puts the block down that is in the hand.
    fn put(&mut self, is_phone: bool) {
        for _ in 0..25 {
            self.frame();
        }
        if is_phone {
            return self.click("Put it here");
        }
        // Not far from where the road goes on, which is about the middle.
        let [w, h] = self.w.size.map(|v| v as f32);
        self.click_at(eframe::egui::pos2(334.0 + (w - 334.0) / 2.0, h / 2.0));
    }

    /// Builds on by itself: `which` of the blocks that fit, for each step.
    fn grow(&mut self, steps: usize, which: impl Fn(usize, &[serde_json::Value]) -> usize) {
        self.settle();
        for i in 0..steps {
            let ask = |a: &Self, name: &str, params| {
                let mut session = a.app.host.shell().session();
                session
                    .call(Caller::Person, name, params)
                    .unwrap_or_else(|e| panic!("{name}: {e}"))
            };
            let ends = ask(self, "build.ends", json!({}));
            let Some(end) = ends["ends"].as_array().and_then(|e| e.last()) else {
                return;
            };
            let end = json!({ "cell": end["cell"], "side": end["side"] });
            let fits = ask(self, "build.fits", json!({ "end": end, "limit": 60 }));
            let fits = fits["fits"].as_array().cloned().unwrap_or_default();
            let Some(f) = fits.get(which(i, &fits)) else {
                return;
            };
            let way = &f["ways"][0];
            let block =
                json!({ "block": f["block"], "cell": way["cell"], "rotation": way["rotation"] });
            self.call("build.place", json!({ "blocks": [block] }));
            self.frame();
        }
    }

    /// Drags the view around from there.
    fn look_from_the_side(&mut self, from: eframe::egui::Pos2) {
        use eframe::egui::{Event, Modifiers, PointerButton, vec2};
        let to = |i: i32| from + vec2(14.0, -5.0) * i as f32;
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let moves = (1..=12).map(|i| Event::PointerMoved(to(i)));
        let all = [Event::PointerMoved(from), press(from, true)].into_iter();
        for event in all.chain(moves).chain([press(to(12), false)]) {
            let app = &mut self.app;
            self.w.frame(vec![event], |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        self.settle();
    }

    /// Opens and closes the card beside **Sound**.
    fn sound_card(&mut self) {
        let at = self.w.sound_arrow().expect("an arrow");
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    fn call(&mut self, name: &str, params: serde_json::Value) {
        let mut session = self.app.host.shell().session();
        let done = session.call(Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
        drop(session);
    }

    fn save(&mut self, name: &str) {
        let name = format!("app_{name}_{}", self.w.size[0]);
        self.picture(&name);
    }

    /// The window as it is now, as a file of this name.
    fn picture(&mut self, name: &str) {
        // Nothing is under the pointer, or it would be marked.
        let app = &mut self.app;
        let away = eframe::egui::Event::PointerMoved(eframe::egui::pos2(2.0, 2.0));
        self.w.frame(vec![away], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        let file = self.dir.join(format!("{name}.png"));
        let app = &mut self.app;
        shoot(&self.w, self.gpu, &file, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        println!("{}", file.display());
    }

    /// Which of these texts can be seen, in reading order: to count the buttons.
    fn tell(&self, name: &str) {
        let all = self.w.places.iter().map(|(t, _)| t.replace('\n', " / "));
        println!(
            "{name} {}: {}",
            self.w.size[0],
            all.collect::<Vec<_>>().join(" | ")
        );
    }

    fn at_the_wheel(&mut self) {
        self.call("drive.start", json!({}));
        let patience = Patience::new();
        while self
            .app
            .host
            .shell()
            .session()
            .state()
            .drive
            .wheel()
            .is_none()
        {
            self.frame();
            patience.check("the wheel");
        }
    }
}

/// The card for a video, and the line at the bottom until it is saved.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_film_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_film_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE] {
        let mut a = App::with_the_game(&shared, size, &dir);
        a.click_if_there("OK");
        a.on_a_track();
        a.call("lines.set", json!({ "shown": true }));
        a.call("playback.play", json!({ "go_behind": true }));
        for _ in 0..400 {
            a.frame();
        }
        a.call("playback.pause", json!({}));
        a.settle();
        a.save("film_1_button");
        if size == PHONE {
            a.press_last("More");
        }
        a.click("Save as video");
        a.save("film_2_card");
        a.more();
        a.save("film_3_more");
        a.tell("film_3_more");
        a.more();
        a.click("1920 x 1080");
        a.click("(4K)");
        a.save("film_3_size");
        let film = dir.join("app_film.mp4");
        a.app.films.choose_next(Some(film.clone()));
        let app = &mut a.app;
        // Without waiting for it: it would be done.
        a.w.click("Save video", |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        let patience = Patience::new();
        while !a.w.text.contains("seconds left") {
            a.frame();
            patience.check("some pictures");
        }
        a.save("film_4_saving");
        while a.app.films.is_busy() {
            a.frame();
            patience.check("the film");
        }
        a.settle();
        a.save("film_5_saved");
        a.tell("film_5_saved");
        std::fs::remove_file(&film).expect("the film");
    }
}

/// The card of *Programs and AI* while a program saves a video, and after one was refused.
#[cfg(windows)]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_programs_video_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_programs_video_review_renders") else {
        return;
    };
    let videos = dir.join("Videos of programs");
    std::fs::create_dir_all(&videos).expect("a folder");
    for size in [DESKTOP, PHONE] {
        let mut a = App::with_the_game(&shared, size, &dir);
        a.click_if_there("OK");
        a.on_a_track();
        // As it is chosen in a dialog, without the long form of a path.
        let shown = videos
            .to_str()
            .expect("plain")
            .trim_start_matches(r"\\?\")
            .to_owned();
        let chosen = tmds_rpc::VideosFolder::choose(shown.as_ref()).expect("a good one");
        a.app.choose_videos_folder(Some(&chosen));
        a.app.host.door.folder = Some(dir.join("join"));
        a.app.host.door.let_in().expect("on");
        let mut program = a.app.host.caller();
        let film = json!({ "to": { "app": "race" }, "size_px": [1280, 720], "speed": 0.25 });
        let asks = |mut p: crate::host::door::Remote, film: serde_json::Value| {
            std::thread::spawn(move || (p.ask("video.export", film).map(drop), p))
        };
        let hello = std::thread::spawn(move || {
            let name = json!({ "name": "Film maker" });
            program.ask("app.hello", name).expect("hello");
            program
        });
        let turn = |a: &mut App<'_>| {
            let ctx = a.w.ctx.clone();
            a.app.serve_programs(&ctx);
            a.frame();
        };
        let patience = Patience::new();
        while !hello.is_finished() {
            turn(&mut a);
            patience.check("hello");
        }
        let work = asks(hello.join().expect("no panic"), film.clone());
        let is_at = |a: &App<'_>| {
            let all = a.app.host.door.guests(&a.app.host.shell().session());
            all.first().and_then(|g| g.films)
        };
        while is_at(&a) < Some(12) {
            turn(&mut a);
            patience.check("a part of it");
        }
        let app = &mut a.app;
        a.w.click("More\u{2026}", |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        for _ in 0..40 {
            turn(&mut a);
        }
        a.save("programs_1_video");
        a.tell("programs_1_video");
        a.press_only("Cancel the video");
        while !work.is_finished() {
            turn(&mut a);
            patience.check("the end of it");
        }
        a.app.host.door.videos().has_written(19_999_000_000);
        let work = asks(work.join().expect("no panic").1, film);
        while !work.is_finished() {
            turn(&mut a);
            patience.check("the refusal");
        }
        for _ in 0..5 {
            turn(&mut a);
        }
        a.save("programs_2_refused");
        a.tell("programs_2_refused");
        a.app.stop_programs();
    }
    let _ = std::fs::remove_dir_all(&videos);
    let _ = std::fs::remove_dir_all(dir.join("join"));
}

/// The way to a race on a phone, upright and on its side, and on a tablet: from the first page to the finish and what comes after it. What can be pressed
/// there and is smaller than a finger is written down.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_phone_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_phone_review_renders") else {
        return;
    };
    let only = std::env::var("TMDS_RENDER_ONLY").unwrap_or_default();
    for size in [SMALL_PHONE, PHONE, LYING, TABLET, SMALL_TABLET, LOWEST] {
        if !only.is_empty() && only != size[0].to_string() {
            continue;
        }
        let mut a = App::new(&shared, size, &dir);
        crate::phone::has_no_mouse(&a.w.ctx);
        a.settle();
        a.look("01_start");
        a.add_the_game();
        a.look("02_game");
        a.click_if_there("OK");
        a.look("03_home");
        a.go(Page::Tracks);
        a.look("04_list");
        a.opens_from_the_list("Stadium A2");
        a.look("05_chosen");
        a.press_last("Overview");
        a.look("06_cameras");
        a.close();
        a.press_if_there("More");
        a.look("07_more");
        a.close();
        a.press_last("Details");
        a.look("08_details");
        a.press_ghosts();
        a.look("09_ghosts");
        a.press_last("Details");
        a.go(Page::More);
        a.look("10_more");
        a.go(Page::Library);
        a.look("11_library");
        a.app.desk.page = crate::app::Page::Views;
        a.settle();
        a.call("playback.play", json!({ "go_behind": true }));
        for _ in 0..300 {
            a.frame();
        }
        a.look("12_playing");
        a.call("playback.pause", json!({}));
        a.settle();
        if a.w.sound_arrow().is_some() {
            a.sound_card();
            a.look("13_sound");
            a.sound_card();
        }
        crate::touch::set_used(&a.w.ctx, true);
        a.at_the_wheel();
        a.call("drive.hold", json!({ "accelerate": true }));
        a.call("drive.step", json!({ "steps": 420 }));
        a.settle();
        a.look("14_paused");
        a.press_last("Stop");
        a.look("15_stopped");
        a.call("drive.stop", json!({ "keep": true, "name": "Mine" }));
        a.settle();
        a.look("16_kept");
        a.click_if_there("OK");
        a.look("17_after");
        if a.press_if_there("Edit") {
            a.look("18_edit");
            a.press_last("Close");
        }
        if a.w.find("Save as video\u{2026}").is_none() {
            a.press_last("More");
        }
        a.press_last("Save as video\u{2026}");
        a.look("19_video");
        a.press_last("Close");
        a.press_last("Details");
        a.press_ghosts();
        a.look("20_against");
        // It is called after whoever is raced.
        let mut all = a.w.places.iter().map(|(t, _)| t.trim().to_owned());
        let against = all.find(|t| t.starts_with("Against"));
        if against.is_some_and(|text| a.press_if_there(&text)) {
            a.look("21_rivals");
            a.close();
        }
        a.press_if_there("Close");
        a.opens_from_the_list("Stadium A1");
        a.hunt(1, 0);
        a.look("22_finish_rolls");
        for _ in 0..200 {
            a.frame();
        }
        a.look("23_finish_stored");
        a.press_last("Watch");
        a.look("24_watched");
        if a.w.find("Checkpoints").is_none() && a.w.ghosts_tab().is_none() {
            a.press_last("Details");
        }
        a.press_last("Track");
        a.reach("More options");
        a.press_last("More options");
        a.save_model();
    }
}

/// The block editor: from the page *Blocks* into it, a hill, one that is too steep, a point that is pulled, one level up, and the test drive.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_block_editor_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_block_editor_renders") else {
        return;
    };
    let only = std::env::var("TMDS_RENDER_ONLY").unwrap_or_default();
    for size in [DESKTOP, PHONE, LYING] {
        if !only.is_empty() && only != size[0].to_string() {
            continue;
        }
        let is_phone = size != DESKTOP;
        let mut a = App::new(&shared, size, &dir);
        if is_phone {
            crate::phone::has_no_mouse(&a.w.ctx);
            crate::touch::set_used(&a.w.ctx, true);
            a.settle();
        }
        a.add_the_game();
        a.click_if_there("OK");
        let page = |a: &mut App| {
            let titles: Vec<&str> = a.app.source_views.iter().map(|v| v.title()).collect();
            let blocks = view_named(&titles, "Blocks").expect("the page");
            a.app.mode = Some(blocks);
            a.app.desk.page = Page::Views;
            a.settle();
            a.app.source_views[blocks]
                .select("sta/0x02")
                .expect("a block");
            a.settle();
        };
        page(&mut a);
        a.save("60_page");
        a.click("Change this block");
        a.settle();
        a.save("61_new");
        a.click("Hill");
        a.save("62_hill");
        // A second later it is stored.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        a.settle();
        a.save("62_just_stored");
        a.click_if_there("OK");
        a.settle();
        a.save("62_stored");
        a.call("own.shape", json!({ "kind": "hill", "height_m": 3 }));
        a.settle();
        a.save("63_steep");
        a.click("Make it 1 m");
        a.call("own.lift", json!({ "points": [[5, 3]], "by_m": 2 }));
        a.settle();
        a.save("64_pulled");
        a.click("Jump");
        a.click("One level up");
        a.save("65_raised");
        let short = json!({ "kind": "hill", "height_m": 3, "length_m": 8 });
        a.call("own.shape", short);
        a.settle();
        a.save("65_short");
        a.call("own.shape", json!({ "kind": "dip", "height_m": 5 }));
        a.settle();
        a.save("65_serious");
        a.click("Waves");
        a.click("On the ground");
        a.press_only("Test drive");
        a.until(|a| a.step().is_some());
        for _ in 0..40 {
            a.frame();
        }
        a.save("66_test_drive");
        a.hold(eframe::egui::Key::ArrowUp, true);
        for _ in 0..75 {
            a.frame();
        }
        a.hold(eframe::egui::Key::ArrowUp, false);
        a.save("67_over_it");
        a.call("drive.stop", json!({}));
        a.settle();
        a.save("68_back");
        a.tell("68_back");

        // Its ground: a strip of grass, and a boost behind it.
        a.call("own.shape", json!({ "kind": "hill" }));
        a.settle();
        a.click("Ground");
        a.settle();
        a.save("68_ground");
        let row = |x: i32| (0..8).map(move |z| [x, z]);
        let grass: Vec<[i32; 2]> = row(2).chain(row(3)).collect();
        a.call("own.ground", json!({ "ground": "grass", "fields": grass }));
        a.settle();
        a.save("69_grass");
        let boost: Vec<[i32; 2]> = row(5).collect();
        a.call("own.ground", json!({ "ground": "boost", "fields": boost }));
        a.settle();
        a.save("69_boost");
        // Stored with its look: what a copy of the game would have.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        a.settle();
        for text in ["Real DS: fine", "Real DS: may stutter", "Real DS: not yet"] {
            a.click_if_there(text);
        }
        a.save("69_real_ds");
        eframe::egui::Popup::close_all(&a.w.ctx);
        a.settle();
        a.click("Shape");
        a.settle();
        // It is in the library, with a page of its own. Another day, the same block of the game: go on, or begin anew.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        a.settle();
        a.call("own.delete", json!({}));
        a.settle();
        let id = {
            let index = a.app.desk.library.index().expect("a list");
            let block = index.kept().find(|i| i.block.is_some());
            block.expect("the block").id.clone()
        };
        let ctx = a.w.ctx.clone();
        let thing = crate::library::pages::Thing::Stored(id);
        let show = crate::library::pages::Act::Show(thing);
        a.app.act(&show, &ctx);
        a.settle();
        a.save("70_its_page");
        page(&mut a);
        a.click("Change this block");
        a.settle();
        a.save("71_question");
        page(&mut a);
        let titles: Vec<&str> = a.app.source_views.iter().map(|v| v.title()).collect();
        let blocks = view_named(&titles, "Blocks").expect("the page");
        a.app.source_views[blocks]
            .select("sta/0x04")
            .expect("a start");
        a.settle();
        a.save("72_grey");
    }
}

/// What the builder, the puzzles and hunting have beside a race, on phones: building, a puzzle, the tries, a changed block, a new version.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_phone_building_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_phone_building_renders") else {
        return;
    };
    let only = std::env::var("TMDS_RENDER_ONLY").unwrap_or_default();
    for size in [SMALL_PHONE, LYING, LOWEST] {
        if !only.is_empty() && only != size[0].to_string() {
            continue;
        }
        let mut a = App::new(&shared, size, &dir);
        crate::phone::has_no_mouse(&a.w.ctx);
        crate::touch::set_used(&a.w.ctx, true);
        a.settle();
        a.add_the_game();
        a.click_if_there("OK");
        a.go(Page::Tracks);
        a.look("30_list");
        a.go(Page::Build);
        a.look("31_your_tracks");
        a.press_last("Stadium");
        a.look("32_new");
        a.put(true);
        a.put(true);
        a.look("33_two");
        a.press_last("Put back");
        a.click_at(eframe::egui::pos2(
            size[0] as f32 * 0.6,
            size[1] as f32 * 0.45,
        ));
        a.settle();
        a.look("34_a_block");
        a.press_last("More");
        a.look("35_more");
        a.close();
        a.press_last("View");
        a.look("36_view");
        a.close();
        a.press_last("All blocks");
        a.look("37_all");
        a.press_last("Fits here");
        a.press_last("Show finish blocks");
        a.put(true);
        a.look("38_ready");
        a.call("build.close", json!({}));
        a.settle();
        a.look("39_closed");
        // The first puzzle.
        a.show("Tracks", "puz/easy/0", None);
        a.look("40_puzzle");
        a.press_last("Details");
        a.look("41_puzzle_details");
        a.press_last("Close");
        a.look("41b_puzzle_alone");
        a.press_last("Build the missing blocks");
        a.look("42_solving");
        a.call("build.close", json!({}));
        a.settle();
        // A race that somebody has tried three times.
        a.on_a_track();
        a.hunt(1, 0);
        for _ in 0..200 {
            a.frame();
        }
        a.look("43_tries_at_the_wheel");
        a.press_last("Stop");
        a.look("44_after");
        // *Gas by itself*: the switch, both thumbs' fields, and a thumb on each.
        a.click_if_there("Close");
        a.settle();
        a.press_last("More");
        a.reach_in_list("Gas by itself");
        a.look("50_gas_by_itself");
        a.press_last("Gas by itself");
        a.close();
        a.at_the_wheel();
        for _ in 0..260 {
            a.frame();
        }
        a.look("51_at_the_wheel");
        a.call("drive.stop", json!({ "keep": false }));
        a.settle();
        a.press_last("More");
        a.reach_in_list("Gas by itself");
        a.press_last("Gas by itself");
        a.close();
        // All of it, as it opens to be changed.
        a.call(
            "build.copy",
            json!({ "of": "sta/practice/0", "open": true }),
        );
        a.settle();
        a.look("49_all_of_it");
        a.call("build.close", json!({}));
        a.on_a_track();
        a.press_last("Details");
        a.press_last("Track");
        a.look("45_tries_in_details");
        a.press_last("Close");
        let news = crate::site::Site {
            news: News::Ready,
            ..Default::default()
        };
        crate::site::tell(&a.w.ctx, news);
        a.settle();
        a.look("46_new_version");
        crate::site::tell(&a.w.ctx, crate::site::Site::default());
        // A changed block.
        let rom = a.app.desk.game.clone().expect("the game");
        let t = crate::model_view::glb_view_tests::thing(&rom, "sta/0x07");
        let bytes = t.write(tmds_models::Light::Game, t.first_look());
        let file = dir.join("changed.glb");
        std::fs::write(&file, bytes.expect("saved").bytes).expect("a file");
        a.app.loader.load_path(&a.w.ctx, file);
        let patience = Patience::new();
        while a.app.loader.is_busy() {
            a.frame();
            patience.check("the block");
        }
        a.settle();
        a.look("47_changed_block");
        a.press_last("Show it on the track");
        a.look("48_on_the_track");
    }
}

impl App<'_> {
    /// Drives to the finish by thumbs, as far as the app knows.
    fn hunt(&mut self, n: usize, lifts: usize) {
        crate::touch::set_used(&self.w.ctx, true);
        self.at_the_wheel();
        let done = {
            let shell = self.app.host.shell();
            let mut s = shell.session();
            crate::test_drive::to_the_line(&mut s, n, lifts)
        };
        assert!(done, "gets there");
        for _ in 0..3 {
            self.frame();
        }
    }

    fn reach(&mut self, text: &str) {
        let app = &mut self.app;
        let tab = self.w.ghosts_tab().expect("the tabs").1.center();
        self.w.scroll_at(tab + egui::vec2(0.0, 90.0), text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    /// In a list that has opened.
    fn reach_in_list(&mut self, text: &str) {
        let app = &mut self.app;
        self.w.scroll_until(text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn save_model(&mut self) {
        self.reach("Save as 3D model\u{2026}");
        self.press_last("Save as 3D model\u{2026}");
        self.look("25_3d_model");
        self.press_last("Save\u{2026}");
        self.settle();
        self.look("26_3d_saved");
        self.press_last("Close");
        let saved = crate::model_view::save_card::take_saved().pop();
        let Some((name, bytes)) = saved else {
            println!("no file");
            return;
        };
        let file = folder().join(name);
        std::fs::write(&file, bytes).expect("a file");
        self.app.loader.load_path(&self.w.ctx, file);
        let patience = Patience::new();
        while self.app.loader.is_busy() {
            self.frame();
            patience.check("the model");
        }
        self.settle();
        self.look("27_glb");
    }
}

impl App<'_> {
    /// Presses the last of these: what lies on top is painted last.
    fn press_ghosts(&mut self) {
        let (_, tab) = self.w.ghosts_tab().expect("the tabs");
        self.click_at(tab.center());
        self.settle();
    }

    fn press_last(&mut self, text: &str) {
        let all = self.w.places.iter().rev();
        let is_it = |t: &str| t.lines().next() == Some(text);
        let at = all
            .filter(|(t, _)| is_it(t.trim()))
            .map(|(_, r)| r.center());
        let Some(at) = at.clone().next() else {
            println!("no {text} at {}", self.w.size[0]);
            return;
        };
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// The same for a button that not every size of window has: a phone on its side cannot edit, and a tablet has no *More*. Whether it was there.
    fn press_if_there(&mut self, text: &str) -> bool {
        let is_it = |t: &str| t.trim().lines().next() == Some(text);
        let is_there = self.w.places.iter().any(|(t, _)| is_it(t));
        if is_there {
            self.press_last(text);
        }
        is_there
    }

    /// Closes what has opened over the rest.
    fn close(&mut self) {
        let app = &mut self.app;
        egui::Popup::close_all(&self.w.ctx);
        self.w.frame(Vec::new(), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// A picture, and what is too small for a finger in it.
    fn look(&mut self, name: &str) {
        self.save(&format!("phone_{name}"));
        let window = egui::vec2(self.w.size[0] as f32, self.w.size[1] as f32);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, window);
        let mut small: Vec<String> = Vec::new();
        self.w.ctx.viewport(|v| {
            for (_, all) in v.prev_pass.widgets.layers() {
                for w in all {
                    let at = w.interact_rect.intersect(window);
                    let is_seen = w.enabled
                        && w.sense.is_focusable()
                        && w.sense.senses_click()
                        && at.is_positive();
                    let least = at.width().min(at.height());
                    if is_seen && least < crate::phone::FINGER - 0.5 {
                        let mut texts = self.w.places.iter();
                        let text = texts.find(|(_, r)| at.expand(1.0).contains(r.center()));
                        let text = text.map_or("?", |(t, _)| t.lines().next().unwrap_or("?"));
                        small.push(format!("{text} {:.0}x{:.0}", at.width(), at.height()));
                    }
                }
            }
        });
        println!("SMALL {name} {}: {}", self.w.size[0], small.join(" | "));
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_app_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_app_review_renders") else {
        return;
    };
    // Phones have a walk of their own, above.
    for size in [DESKTOP, LAPTOP] {
        let mut a = App::new(&shared, size, &dir);
        a.save("1_start");
        a.add_the_game();
        a.save("2_game");
        a.tell("2_game");
        a.click_if_there("OK");
        a.on_a_track();
        a.call(
            "ghosts.set",
            json!({ "ghosts": ["silver", "bronze"], "shown": true }),
        );
        a.call("playback.play", json!({ "go_behind": true }));
        for _ in 0..500 {
            a.frame();
        }
        a.save("3_playing");
        a.tell("3_playing");
        a.call("playback.pause", json!({}));
        a.settle();
        a.save("3_race");
        a.tell("3_race");
        a.click("1x");
        a.save("3_speeds");
        a.click("1x");
        a.sound_card();
        a.save("4_hear");
        a.click("See");
        a.save("4_see");
        a.sound_card();
        a.call(
            "lines.set",
            json!({ "shown": true, "part": "trail", "colour": { "by": "speed" } }),
        );
        a.settle();
        a.save("5_trails");
        a.at_the_wheel();
        a.call("drive.hold", json!({ "accelerate": true }));
        a.call("drive.step", json!({ "steps": 420 }));
        a.settle();
        // The keys come by themselves with the first drive.
        a.click_if_there("Close");
        a.save("6_drive");
        a.tell("6_drive");
        a.click("Keys");
        a.save("6_keys");
        a.click("Keys");
        a.call("physics.open", json!({}));
        a.call("physics.step", json!({ "steps": -30 }));
        a.settle();
        a.save("7_lab");
        a.call("physics.close", json!({}));
        a.call("drive.stop", json!({ "keep": true, "name": "Mine" }));
        a.settle();
        a.save("8_kept");
        a.tell("8_kept");
        a.click_if_there("OK");
        a.call("ghosts.set", json!({ "ghosts": "g1", "opacity": 0.5 }));
        if a.w.ghosts_tab().is_none() {
            a.click("Details");
        }
        a.press_ghosts();
        a.save("9_list");
        a.call("playback.play", json!({}));
        for _ in 0..200 {
            a.frame();
        }
        a.save("9_own_playing");
        a.call("playback.pause", json!({}));
        a.go(Page::Library);
        a.save("10_library");
        a.show("Sounds", "Stadium race music", None);
        a.save("11_music");
    }
}

/// The places (`docs/studio/layout.md`): with a drive that is stored, on a computer and on a phone.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_layout_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_layout_renders") else {
        return;
    };
    let only = std::env::var("TMDS_RENDER_ONLY").unwrap_or_default();
    for size in [DESKTOP, PHONE, LYING] {
        if !only.is_empty() && size[0].to_string() != only {
            continue;
        }
        let is_phone = size != DESKTOP;
        let mut a = App::new(&shared, size, &dir);
        if is_phone {
            crate::phone::has_no_mouse(&a.w.ctx);
        }
        a.add_the_game();
        a.click_if_there("OK");
        a.save("80_home_first");
        a.go(Page::Tracks);
        a.save("81_tracks_first");
        a.tell("81_tracks_first");
        a.click("Stadium A1");
        assert_eq!(a.app.desk.page, Page::Views);
        a.save("82_track");
        a.hunt(1, 0);
        a.call("drive.stop", json!({}));
        a.settle();
        a.go(Page::Tracks);
        a.save("83_tracks");
        a.go(Page::Home);
        a.save("84_home");
        a.tell("84_home");
        a.go(Page::Explore);
        a.save("85_explore");
        a.go(Page::More);
        a.save("86_more");
        let world = a.app.host.shell().world(0).expect("its ground");
        let pack = tmds_session::made_up::pack_file(&world, 12);
        let file = dir.join("night.ghostpack");
        std::fs::write(&file, pack).expect("writes");
        a.app.loader.load_path(&a.w.ctx, file);
        let patience = Patience::new();
        while a
            .app
            .desk
            .library
            .index()
            .is_none_or(|i| !i.items.iter().any(|i| i.own_kind() == "pack"))
        {
            a.frame();
            patience.check("the training");
        }
        a.app.desk.notices.clear();
        a.go(Page::Replays);
        a.save("87_replays");
        a.go(Page::Build);
        a.save("88_build");
        a.go(Page::Ai);
        a.save("89_ai");
        a.go(Page::Settings);
        a.save("90_settings");
        // A training on its track, and a message that comes late: over the picture, here and in the builder.
        a.go(Page::Views);
        let late = "\"Hill climb\" is in your library now, among the tracks you have built.";
        a.app.tell(late.into(), None);
        a.settle();
        a.save("91_training");
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        a.settle();
        a.save("92_builder");
        a.app.desk.notices.clear();
        a.settle();
        a.save("92_builder_after");
        a.click("More");
        a.save("93_builder_more");
        // Messages over the lower edge of a page: one that goes by itself, and one that stays.
        a.close();
        a.go(Page::Build);
        a.app.tell("Saved as night.ghostpack.".into(), None);
        a.app.only_confirms();
        a.settle();
        a.save("94_build_message");
        a.app.notice(
            "There is no room left on this device.".into(),
            true,
            Some(super::flow::Do::OpenLibrary),
        );
        a.go(Page::Library);
        a.save("95_library_messages");
    }
}

impl App<'_> {
    fn go(&mut self, page: Page) {
        self.app.desk.page = page;
        self.settle();
    }
}

/// The switch for programs, and how it looks while one works here: joined, at the wheel, and after it has gone.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_programs_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_programs_review_renders") else {
        return;
    };
    for size in [DESKTOP, LAPTOP] {
        let w = Window::new(Some(&shared), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu: &shared,
            dir: dir.clone(),
        };
        let places = dir.join(format!("join-{}", size[0]));
        a.app.host.door.folder = Some(places.clone());
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
        a.click_if_there("OK");
        a.save("programs_1_as_ever");
        a.click("Programs and AI");
        a.save("programs_2_off");
        a.click("Let programs join");
        a.save("programs_3_on");
        let joins = std::thread::spawn(move || {
            tmds_rpc::join::Joined::new(&places, None, "Claude Code").expect("joins")
        });
        let patience = Patience::new();
        while !joins.is_finished() {
            a.frame();
            let ctx = a.w.ctx.clone();
            a.app.serve_programs(&ctx);
            patience.check("the program");
        }
        let mut program = joins.join().expect("no panic");
        let mut ask = |a: &mut App, name: &str, params: serde_json::Value| {
            use tmds_rpc::Calls;
            std::thread::scope(|threads| {
                let program = &mut program;
                let options = tmds_session::Options::default();
                let call = move || program.call(name, params, &options, &tmds_rpc::never);
                let answer = threads.spawn(call);
                let patience = Patience::new();
                while !answer.is_finished() {
                    a.frame();
                    let ctx = a.w.ctx.clone();
                    a.app.serve_programs(&ctx);
                    patience.check(name);
                }
                let answer = answer.join().expect("no panic");
                answer.unwrap_or_else(|e| panic!("{name}: {e}"));
            });
        };
        ask(&mut a, "tracks.open", json!({ "track": "sta/easy/0" }));
        ask(
            &mut a,
            "ghosts.set",
            json!({ "ghosts": "silver", "shown": true }),
        );
        ask(&mut a, "playback.set", json!({ "speed": 0.5 }));
        ask(&mut a, "lines.set", json!({ "shown": true }));
        a.settle();
        a.save("programs_4_joined");
        a.click("Programs and AI");
        a.save("programs_5_line");
        ask(&mut a, "drive.start", json!({}));
        ask(&mut a, "drive.hold", json!({ "accelerate": true }));
        ask(&mut a, "drive.step", json!({ "steps": 420 }));
        a.settle();
        a.save("programs_6_drives");
        ask(
            &mut a,
            "drive.stop",
            json!({ "keep": true, "name": "By an assistant" }),
        );
        a.settle();
        a.save("programs_7_kept");
        // The person's own, which nobody else has, and a program takes it away.
        for (name, params) in [
            ("ghosts.set", json!({ "ghosts": "g1", "name": "My best" })),
            ("runs.add", json!({ "of": "g1" })),
        ] {
            let shell = a.app.host.shell();
            let done = shell
                .session()
                .call(tmds_session::Caller::Person, name, params);
            done.expect(name);
        }
        a.app.host.shell().session().take_on(1);
        ask(&mut a, "ghosts.remove", json!({ "ghosts": "g1" }));
        a.settle();
        a.save("programs_8_taken");
        a.click("Leave it so");
        a.save("programs_9_asked");
        a.click("Not now");
        ask(&mut a, "playback.play", json!({}));
        a.app.desk.page = Page::Library;
        // Not until everything is calm: it plays, and that would be its end.
        for _ in 0..4 {
            a.frame();
        }
        a.save("programs_10_unseen");
        a.click("Stop");
        a.save("programs_11_stopped");
        a.tell("programs_11_stopped");
    }
}

/// Building and driving with fingers, upright and on its side.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_builder_touch_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_builder_touch_review_renders") else {
        return;
    };
    for (size, name) in [(PHONE, "upright"), ([844, 390], "lying")] {
        let w = Window::new(Some(&shared), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu: &shared,
            dir: dir.clone(),
        };
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
        a.click_if_there("OK");
        a.on_a_track();
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        a.settle();
        a.finger("Fits here", true);
        a.finger("Fits here", false);
        a.settle();
        a.save(&format!("f0_{name}_building"));
        a.grow(3, |_, fits| {
            let is_straight = |f: &serde_json::Value| f["block"] == "sta/0x02";
            fits.iter().position(is_straight).unwrap_or(0)
        });
        a.grow(1, |_, fits| {
            let is_finish = |f: &serde_json::Value| f["block"] == "sta/0x07";
            fits.iter().position(is_finish).unwrap_or(0)
        });
        a.settle();
        a.finger("Test drive", true);
        a.finger("Test drive", false);
        a.press_only("Test drive");
        a.until(|a| a.step() >= Some(-100));
        a.finger("Gas", true);
        a.until(|a| a.step() >= Some(60));
        a.save(&format!("f1_{name}_driving"));
        a.until(|a| a.w.text.contains("Drive again"));
        a.finger("Gas", false);
        for _ in 0..40 {
            a.frame();
        }
        a.save(&format!("f2_{name}_finish"));
        // From the middle of it: what counts there and what leads back, without the keys.
        a.press_only("Back to building");
        a.settle();
        a.click_at(eframe::egui::pos2(
            size[0] as f32 * 0.5,
            size[1] as f32 * 0.45,
        ));
        a.settle();
        a.tell("f3");
        if a.w.find("Drive from here").is_some() {
            a.finger("Drive from here", true);
            a.finger("Drive from here", false);
            a.press_only("Drive from here");
            a.until(|a| a.step() >= Some(40));
            a.finger("Gas", true);
            a.finger("Gas", false);
            a.save(&format!("f3_{name}_from_here"));
        }
    }
}

/// What makes things easier to find (`docs/studio/finding-things.md`): the ways to the guide, the page with ghosts and lines, the way from a test drive to a race, and the card for
/// programs.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_finding_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_finding_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE, SMALL_TABLET] {
        let is_phone = size == PHONE;
        let mut a = App::new(&shared, size, &dir);
        if size != DESKTOP {
            crate::phone::has_no_mouse(&a.w.ctx);
            a.settle();
        }
        a.save("find_1_start");
        a.add_the_game();
        a.click_if_there("OK");
        a.on_a_track();
        a.save("find_2_race");
        if a.w.ghosts_tab().is_none() {
            a.press_last("Details");
        }
        a.press_ghosts();
        a.save("find_3_ghosts");
        a.tell("find_3_ghosts");
        if size != DESKTOP {
            a.press_last("Close");
        } else {
            a.click("Programs and AI");
            a.save("find_4_programs");
            a.on_a_track();
        }
        if size == SMALL_TABLET {
            continue;
        }
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        a.settle();
        a.put(is_phone);
        a.put(is_phone);
        a.click("Show finish blocks");
        a.put(is_phone);
        a.press_only("Test drive");
        a.until(|a| a.step() >= Some(-100));
        a.hold(eframe::egui::Key::ArrowUp, true);
        a.until(|a| a.w.text.contains("Drive again") || a.step() >= Some(1500));
        a.hold(eframe::egui::Key::ArrowUp, false);
        // Its card comes up slowly.
        for _ in 0..60 {
            a.frame();
        }
        a.save("find_5_test_drive");
        a.click("Race it");
        a.save("find_6_race_it");
        a.go(Page::Library);
        a.save("find_7_library");
        // The ways to the guide are under *About*.
        a.go(Page::Settings);
        let middle = eframe::egui::vec2(size[0] as f32 / 2.0, size[1] as f32 / 2.0);
        let app = &mut a.app;
        a.w.scroll_at(middle.to_pos2(), "How to use it", |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        a.save("find_8_settings_below");
    }
}

/// Building with a hill of one's own: from a straight on the track into the block editor and back, out of the list, into the hand, and the newer one.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_hill_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_hill_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE, LYING] {
        let mut a = App::new(&shared, size, &dir);
        if size != DESKTOP {
            crate::phone::has_no_mouse(&a.w.ctx);
        }
        a.add_the_game();
        a.click_if_there("OK");
        a.on_a_track();
        let new = json!({ "environment": "stadium", "open": true });
        a.call("build.new", new);
        a.settle();
        a.click("All blocks");
        a.save("h0_none_yet");
        a.tell("h0_none_yet");
        if size != DESKTOP {
            a.finger("Fits here", true);
            a.finger("Fits here", false);
        }
        a.click("Fits here");
        a.grow(5, |_, fits| {
            let is_straight = |f: &serde_json::Value| f["block"] == "sta/0x02";
            fits.iter().position(is_straight).unwrap_or(0)
        });
        a.settle();
        let empty = if size == DESKTOP {
            None
        } else {
            Some("Put back")
        };
        match empty {
            Some(text) => a.click(text),
            None => {
                for pressed in [true, false] {
                    a.hold(eframe::egui::Key::Escape, pressed);
                }
                a.settle();
            }
        }
        // Somewhere on the road.
        let [w, h] = size.map(|v| v as f32);
        let left = match size {
            DESKTOP => 334.0,
            LYING => 300.0,
            _ => 0.0,
        };
        // Upright the picture is only the upper part of the window.
        let downs = match size {
            PHONE => [0.32, 0.35, 0.3, 0.38, 0.42],
            _ => [0.42, 0.46, 0.5, 0.54, 0.38],
        };
        for down in downs {
            if a.w.find("Change this block").is_none() {
                a.click_at(eframe::egui::pos2(left + (w - left) / 2.0, h * down));
            }
        }
        a.save("h1_chosen");
        a.click("Change this block");
        a.click("Hill");
        // High enough to be seen from afar.
        a.call("own.shape", json!({ "kind": "hill", "height_m": 3 }));
        a.settle();
        a.save("h2_editor");
        a.tell("h2_editor");
        a.click(if size == DESKTOP { "< Track" } else { "<" });
        a.settle();
        a.look_from_the_side(eframe::egui::pos2(left + (w - left) * 0.3, h * 0.3));
        a.save("h3_back");
        a.tell("h3_back");
        a.click("Everywhere on this track");
        a.save("h4_everywhere");
        a.click("Undo");
        a.click("All blocks");
        a.save("h5_yours");
        a.tell("h5_yours");
        let hill = {
            let session = a.app.host.shell().session();
            let s = session.state();
            let own = s.doc.own_blocks().last().map(|(n, _)| n);
            own.expect("a hill")
        };
        let name = {
            let session = a.app.host.shell().session();
            session
                .state()
                .block_name(hill)
                .expect("a name")
                .to_string()
        };
        a.click(&name);
        a.save("h6_in_the_hand");
        a.call("own.open", json!({ "block": format!("b{hill}") }));
        a.settle();
        a.click("Jump");
        a.click(if size == DESKTOP { "< Track" } else { "<" });
        a.settle();
        a.save("h7_newer");
        a.tell("h7_newer");
        a.click("Use it here");
        a.save("h8_used");
        a.press_only("Test drive");
        a.until(|a| a.step() >= Some(-60));
        a.save("h9_test_drive");
    }
}

/// Giving away a track with hills on it: the page of whoever gives, and that of the friend.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_shared_hills_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_shared_hills_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE] {
        let start = || {
            let mut a = App::new(&shared, size, &dir);
            if size != DESKTOP {
                crate::phone::has_no_mouse(&a.w.ctx);
            }
            a.add_the_game();
            a.click_if_there("OK");
            a.on_a_track();
            a
        };
        let mut a = start();
        let of = json!({ "of": "sta/practice/0", "name": "Hill climb", "open": true });
        a.call("build.copy", of);
        a.settle();
        let list = {
            let ask = |name: &str, params| {
                let mut session = a.app.host.shell().session();
                session
                    .call(Caller::Person, name, params)
                    .expect("an answer")
            };
            let got = ask("build.get", json!({ "track": "t1" }));
            let list = got["list"].as_array().expect("a list").clone();
            ask("own.new", json!({ "of": "sta/0x02", "open": true }));
            list
        };
        a.settle();
        a.click("Hill");
        a.call("own.shape", json!({ "kind": "hill", "height_m": 3 }));
        a.call("own.set", json!({ "name": "Small hill" }));
        a.settle();
        let own = {
            let session = a.app.host.shell().session();
            let s = session.state();
            let kit = s.building.kit().expect("a game").clone();
            let (_, block) = s.doc.own_blocks().last().expect("a block");
            let rom = a.app.desk.game.clone().expect("a game");
            let made = rom.with_views(|_, vfs| block.made_for_a_file(&kit.library().catalog, vfs));
            let made = made.expect("the game").expect("a hill");
            let id = tmds_core::blocks::BlockId([7; 8]);
            let (file, _) = block.next_file(None, &made, [1; 3], (id, None));
            let own = tmds_core::build::Carried::of(&file).expect("a recipe");
            own.json().clone()
        };
        a.call("own.close", json!({}));
        a.settle();
        let all = list.iter().filter(|b| b["block"] == "sta/0x02").take(6);
        let all: Vec<_> = all
            .map(|b| json!({ "block": b["block"], "cell": b["cell"] }))
            .collect();
        a.call("build.wear", json!({ "blocks": all, "own": own }));
        a.settle();
        a.click("More");
        a.click("Share it");
        a.click("What this block is called");
        a.click("Its name");
        a.save("g1_give");
        a.tell("g1_give");
        if a.w.find("Save the file").is_none() {
            a.reach_in_list("Save the file");
        }
        a.click("Save the file");
        let (name, bytes) = a.app.desk.saver.saved.pop().expect("a file");
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("writes");
        drop(a);
        let mut b = start();
        b.app.loader.load_path(&b.w.ctx, path);
        b.until(|a| a.app.desk.page == Page::Single);
        b.settle();
        b.save("g2_take");
        b.tell("g2_take");
        b.click("Keep this block");
        b.save("g3_kept");
        b.click("Open this track");
        b.settle();
        b.save("g4_open");
    }
}

/// *Into the real game*: a track with hills in some places, on every step of its way, a plain one, and a block.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_into_game_review_renders() {
    use crate::app::save_tests::flow_tests::with_tracks;
    use crate::app::save_tests::on_track_tests::own_block_tests::hill;
    let dir = folder();
    let Some(shared) = gpu("write_into_game_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE] {
        let mut a = App::new(&shared, size, &dir);
        if size != DESKTOP {
            crate::phone::has_no_mouse(&a.w.ctx);
        }
        a.add_the_game();
        a.click_if_there("OK");
        let saves = dir.join(format!("roms {}", size[0]));
        let _ = std::fs::remove_dir_all(&saves);
        std::fs::create_dir_all(&saves).expect("a folder");
        let mine = saves.join("TrackMania.sav");
        std::fs::write(&mine, with_tracks(&["SUMMER", "HILL CLIMB"])).expect("writes");
        // Nobody builds on a track that is not open.
        a.go(Page::Tracks);
        a.click("Stadium A1");
        let of = json!({ "of": "sta/practice/0", "name": "Hill climb", "open": true });
        a.call("build.copy", of);
        a.settle();
        let page = |a: &mut App| {
            a.app
                .desk
                .into_game
                .as_mut()
                .expect("the page")
                .files
                .picked(&mine)
        };
        a.click("More");
        if a.w.find("Into the real game").is_none() {
            a.reach_in_list("Into the real game");
        }
        a.save("i1_more");
        if a.w.find("Into the real game").is_none() {
            a.reach_in_list("Into the real game");
        }
        a.click("Into the real game");
        a.save("i2_plain");
        page(&mut a);
        a.settle();
        if a.w.find("Put the new one in its place").is_none() {
            a.reach_in_list("Put the new one in its place");
        }
        a.click("Put the new one in its place");
        a.save("i3_plain_ready");
        a.tell("i3_plain_ready");
        if a.w.find("Make the copy").is_none() {
            a.reach_in_list("Make the copy");
        }
        a.click("Make the copy");
        a.until(|a| {
            !a.app
                .desk
                .into_game
                .as_ref()
                .expect("the page")
                .files
                .is_busy
        });
        a.settle();
        a.save("i4_plain_made");
        a.tell("i4_plain_made");
        a.click("    The builder");

        let list = {
            let mut session = a.app.host.shell().session();
            let got = session.call(Caller::Person, "build.get", json!({ "track": "t1" }));
            let list = got.expect("an answer")["list"]
                .as_array()
                .expect("a list")
                .clone();
            list.into_iter().filter(|b| b["block"] == "sta/0x02")
        };
        let all: Vec<_> = list
            .map(|b| json!({ "block": b["block"], "cell": b["cell"] }))
            .collect();
        let own = |file| {
            tmds_core::build::Carried::of(&file)
                .expect("a recipe")
                .json()
                .clone()
        };
        let (low, high) = (
            own(hill("Small hill", 1, 80)),
            own(hill("Large hill", 2, 200)),
        );
        a.call("build.wear", json!({ "blocks": all[..3], "own": low }));
        a.call("build.wear", json!({ "blocks": all[3..4], "own": high }));
        a.settle();
        a.click("More");
        if a.w.find("Into the real game").is_none() {
            a.reach_in_list("Into the real game");
        }
        a.click("Into the real game");
        page(&mut a);
        a.settle();
        a.save("i5_hills_asked");
        if a.w.find("\"Small hill\", now in 3 places").is_none() {
            a.reach_in_list("\"Small hill\", now in 3 places");
        }
        a.click("\"Small hill\", now in 3 places");
        a.settle();
        if a.w
            .find("Keep both: the new one is called HILL CLI 2")
            .is_none()
        {
            a.reach_in_list("Keep both: the new one is called HILL CLI 2");
        }
        a.click("Keep both: the new one is called HILL CLI 2");
        a.save("i6_hills_ready");
        if a.w.find("Make both copies").is_none() {
            a.reach_in_list("Make both copies");
        }
        a.save("i7_hills_ready_below");
        a.click("Make both copies");
        a.until(|a| {
            !a.app
                .desk
                .into_game
                .as_ref()
                .expect("the page")
                .files
                .is_busy
        });
        a.settle();
        a.save("i8_hills_made");
        a.click("    The builder");
        let file = saves.join("hill.tmdsblock");
        std::fs::write(&file, hill("Small hill", 1, 80).write().expect("a file")).expect("writes");
        a.app.loader.load_path(&a.w.ctx, file);
        a.until(|a| a.app.desk.page == Page::Single);
        a.settle();
        a.save("i9_block");
        if a.w.find("Into the real game").is_none() {
            a.reach_in_list("Into the real game");
        }
        a.click("Into the real game");
        a.save("i10_block_page");
        drop(a);
        std::fs::remove_dir_all(&saves).expect("removed");
    }
}

/// A track of TrackMania Nations Forever: its page, whole, with gaps and too large; the builder with a gap, and with what was put there.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_nations_review_renders() {
    use crate::viewers::nations_made_up::theirs;
    let dir = folder();
    let Some(shared) = gpu("write_nations_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE] {
        let start = || {
            let mut a = App::new(&shared, size, &dir);
            if size != DESKTOP {
                crate::phone::has_no_mouse(&a.w.ctx);
            }
            a.add_the_game();
            a.click_if_there("OK");
            a
        };
        let mut a = start();
        for v in &mut a.app.source_views {
            v.open_track(tmds_core::tracks::TrackSource::parse("sta/practice/2").expect("a track"));
        }
        a.settle();
        let (got, kit) = {
            let mut session = a.app.host.shell().session();
            let mut ask = |name: &str, params| {
                session
                    .call(Caller::Person, name, params)
                    .expect("an answer")
            };
            ask("build.copy", json!({ "of": "sta/practice/2" }));
            let got = ask("build.get", json!({ "track": "t1" }));
            let kit = session.state().building.kit().expect("a game").clone();
            (got, kit)
        };
        let mut made = theirs(&got, &kit, |i, id| match id {
            0x02 if i % 3 == 0 => Some("StadiumRoadDirt"),
            0x01 if i % 7 == 0 => Some("StadiumTrenchCorner"),
            _ => None,
        });
        drop(a);
        let show = |bytes: Vec<u8>, name: &str| {
            let mut b = start();
            let path = dir.join("Hill climb.Challenge.Gbx");
            std::fs::write(&path, bytes).expect("writes");
            b.app.loader.load_path(&b.w.ctx, path);
            b.until(|a| a.app.desk.page == Page::Single);
            b.settle();
            b.save(name);
            b.tell(name);
            b
        };
        let mut b = show(made.file(), "n1_page");
        b.click("Open what fits");
        b.settle();
        b.click_if_there("OK");
        b.save("n2_builder");
        b.click("Show the first gap");
        b.settle();
        b.save("n3_gap");
        b.tell("n3_gap");
        b.click_if_there("OK");
        b.settle();
        b.click("Put plain road here");
        b.settle();
        b.save("n4_put");
        b.tell("n4_put");
        drop(b);
        let more: Vec<_> = made
            .blocks
            .iter()
            .filter(|b| !b.0.contains("Start"))
            .cloned()
            .collect();
        made.blocks.extend(more.into_iter().map(|mut b| {
            b.2[2] += 22;
            b
        }));
        show(made.file(), "n5_too_large");
    }
}

/// The builder: from nothing to a track with a start, a curve and a finish, and what is seen on the way.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_builder_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_builder_review_renders") else {
        return;
    };
    for size in [DESKTOP, LAPTOP, PHONE] {
        let w = Window::new(Some(&shared), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu: &shared,
            dir: dir.clone(),
        };
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
        a.click_if_there("OK");
        let is_phone = size == PHONE;
        a.go(Page::Build);
        a.save("b0_list");
        a.click("Stadium");
        a.save("b1_new");
        a.tell("b1_new");
        a.put(is_phone);
        a.put(is_phone);
        a.save("b2_two");
        a.click("Tight curve");
        a.save("b3_other");
        a.put(is_phone);
        a.put(is_phone);
        a.save("b4_curve");
        a.click("Show finish blocks");
        a.save("b5_finish");
        a.put(is_phone);
        a.save("b6_done");
        a.tell("b6_done");
        a.press_only("Test drive");
        a.until(|a| a.step() >= Some(-100));
        a.save("d0_countdown");
        a.hold(eframe::egui::Key::ArrowUp, true);
        a.until(|a| a.step() >= Some(60));
        a.save("d1_driving");
        // It may need somebody who steers: then there is only the way back.
        a.until(|a| a.w.text.contains("Drive again") || a.step() >= Some(1500));
        a.save("d2_finish");
        a.hold(eframe::egui::Key::ArrowUp, false);
        a.click("Back to building");
        a.settle();
        a.save("d3_back");
        a.click("View");
        a.save("b7_view");
        a.click("Show all of it");
        a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
        a.save("b8_all");
        a.click("More");
        a.save("b9_more");
        a.click("More");
        for (env, name) in [("desert", "c1_desert"), ("rally", "c2_rally")] {
            a.call("build.new", json!({ "environment": env, "open": true }));
            a.grow(7, |i, fits| if i % 3 == 1 { fits.len() / 2 } else { 1 });
            a.settle();
            a.click("View");
            a.click("Show all of it");
            a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
            a.save(name);
        }
        // As high as it goes.
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        let top = |f: &serde_json::Value| f["ways"][0]["cell"][1].as_u64().unwrap_or(0);
        a.grow(24, |_, fits| {
            let highest = fits.iter().map(top).max();
            let steep = fits.iter().position(|f| f["block"] == "sta/0x05");
            let up = fits.iter().position(|f| Some(top(f)) == highest);
            steep.or(up).unwrap_or(0)
        });
        a.settle();
        a.click("View");
        a.click("Show all of it");
        a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
        a.save("c3_tall");
        // Over the end of the road.
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        a.grow(4, |_, fits| {
            let is_straight = |f: &serde_json::Value| f["block"] == "sta/0x02";
            fits.iter().position(is_straight).unwrap_or(0)
        });
        a.settle();
        a.press_only("Test drive");
        a.hold(eframe::egui::Key::ArrowUp, true);
        a.until(|a| a.step() >= Some(330));
        a.hold(eframe::egui::Key::ArrowUp, false);
        a.click("Back to building");
        a.settle();
        a.save("d4_left_the_road");
        a.call("build.close", json!({}));
        a.settle();
        a.go(Page::Build);
        a.save("c4_your_tracks");
        // Beside two from a save, which is made up.
        let mut image = crate::test_saves::Image::default();
        for (slot, name) in [(0, "BIG JUMP"), (4, "NIGHT RUN")] {
            let mut p = crate::test_saves::Packed::roads(6 + slot);
            p.track_name = crate::test_saves::name(name);
            image.save(slot.into(), &p.pack());
        }
        let file = a.dir.join("made up.sav");
        std::fs::write(&file, image.build()).expect("writes");
        a.app.loader.load_path(&a.w.ctx, file);
        a.settle();
        a.go(Page::Build);
        a.save("c5_with_a_save");
        let layout = {
            let session = a.app.host.shell().session();
            let s = session.state();
            let kit = s.building.kit().expect("the game");
            let (number, track) = s.doc.all_built().last().expect("a track");
            let record = s.building.record(number).expect("its record");
            kit.packed(track, record).expect("packs").identity()
        };
        for v in &mut a.app.source_views {
            v.open_track(layout.expect("a layout"));
        }
        a.go(Page::Views);
        a.save("c6_shown");
        if size == PHONE {
            a.click("Details");
            a.save("c7_shown_info");
        }
        // A track of the game, a copy of it, and a block of that which is being moved.
        let race = tmds_core::tracks::TrackSource::parse("des/practice/2").expect("a race");
        for v in &mut a.app.source_views {
            v.open_track(race);
        }
        a.settle();
        if a.w.find("Build on this track").is_none() {
            a.click("Details");
        }
        a.save("g0_of_the_game");
        a.click("Build on this track");
        a.settle();
        a.save("g1_copy");
        let middle = eframe::egui::pos2(size[0] as f32 * 0.5, size[1] as f32 * 0.45);
        a.click_at(middle);
        a.settle();
        a.save("g2_chosen");
        if a.w.find("Drive from here").is_some() {
            a.press_only("Drive from here");
            a.until(|a| a.step() >= Some(40));
            a.save("g5_from_here");
            a.press_only("Back to building");
            a.settle();
        }
        if a.w.find("Move").is_some() {
            a.click("Move");
            let app = &mut a.app;
            let to = middle + eframe::egui::vec2(60.0, 50.0);
            for _ in 0..3 {
                let there = eframe::egui::Event::PointerMoved(to);
                a.w.frame(vec![there], |ui| {
                    eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
                });
            }
            a.settle();
            a.save("g3_moved");
        }
        a.click("More");
        a.save("g4_more");
        a.click("More");
        if size != DESKTOP {
            continue;
        }
        // A longer one, and the card beside *Sound*.
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true, "name": "My first track" }),
        );
        let way = [0x02, 0x0c, 0x02, 0x18, 0x0f, 0x02, 0x0c, 0x08, 0x02];
        a.grow(way.len(), |i, fits| {
            let is_it = |f: &serde_json::Value| f["block"] == format!("sta/0x{:02x}", way[i]);
            fits.iter().position(is_it).unwrap_or(0)
        });
        a.settle();
        a.click("View");
        a.click("Show all of it");
        a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
        let middle = eframe::egui::pos2(1150.0, 380.0);
        for _ in 0..3 {
            let wheel = eframe::egui::Event::MouseWheel {
                unit: eframe::egui::MouseWheelUnit::Point,
                delta: eframe::egui::vec2(0.0, 60.0),
                phase: eframe::egui::TouchPhase::Move,
                source: eframe::egui::MouseWheelSource::Wheel,
                modifiers: eframe::egui::Modifiers::NONE,
            };
            let events = vec![eframe::egui::Event::PointerMoved(middle), wheel];
            let app = &mut a.app;
            a.w.frame(events, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        a.settle();
        a.save("e0_longer");
        let arrow = a.w.sound_arrow().expect("the arrow");
        a.click_at(arrow);
        a.save("e1_sound");
    }
}

/// Giving a track away, and what a friend sees of it: the page with what goes along, and the page of the file.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_sharing_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_sharing_review_renders") else {
        return;
    };
    let mut file = None;
    for size in [DESKTOP, PHONE] {
        let mut a = App::with_the_game(&shared, size, &dir);
        a.click_if_there("OK");
        a.on_a_track();
        let of = json!({ "of": "sta/practice/0", "name": "Evening round", "open": true });
        a.call("build.copy", of);
        a.settle();
        a.click("More");
        a.save("s0_more");
        a.click("Share it");
        a.save("s1_still_the_games");
        a.click("    The builder");
        for z in 0..6 {
            let block = json!({ "block": "sta/0x02", "cell": [19, 0, z] });
            a.call("build.place", json!({ "blocks": [block], "replace": true }));
        }
        a.settle();
        a.click("More");
        a.click("Race it");
        a.settle();
        a.at_the_wheel();
        a.hold(eframe::egui::Key::ArrowUp, true);
        a.until(|a| a.step() >= Some(240));
        a.hold(eframe::egui::Key::ArrowUp, false);
        a.call("drive.stop", json!({ "keep": true }));
        a.settle();
        a.call("build.open", json!({ "track": "t1" }));
        a.settle();
        a.click("More");
        a.click("Share it");
        a.save("s2_share");
        a.tell("s2_share");
        a.click("Its name");
        a.click("Who has built it");
        a.save("s3_ticked");
        a.click("Who has built it");
        a.click("not finished, \"Drive 1\"");
        a.click("Save the file");
        a.save("s4_saved");
        a.go(Page::Library);
        let export = "Export my library\u{2026}";
        if a.w.find(export).is_none() {
            a.reach_in_list(export);
        }
        a.click(export);
        a.save("s5_export");
        file = a.app.desk.saver.saved.pop().or(file);
    }
    let (name, bytes) = file.expect("a file");
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("writes");
    for size in [DESKTOP, PHONE] {
        for has_game in [false, true] {
            let mut a = App::new(&shared, size, &dir);
            if has_game {
                a.add_the_game();
            }
            a.app.loader.load_path(&a.w.ctx, path.clone());
            a.until(|a| a.app.desk.page == Page::Single);
            a.settle();
            let name = if has_game { "t1_a_track" } else { "t0_no_game" };
            a.save(name);
            a.tell(name);
            if has_game {
                a.click("Open this track");
                a.settle();
                a.save("t2_open");
            }
        }
    }
}

/// A screen as many people have it.
const LARGE: [u32; 2] = [1920, 1080];

/// A training on its track, on a desktop and on phones: the row, its card, colours and lines, and its row in the library. `PACK`: the file of one that was driven on a track of the game.
#[test]
#[ignore = "needs TMDS_ROM and PACK, writes PNGs into TMDS_RENDER_DIR"]
fn write_training_review_renders() {
    let Some(shared) = gpu("write_training_review_renders") else {
        return;
    };
    let Some(file) = std::env::var_os("PACK") else {
        println!("no PACK is given");
        return;
    };
    let dir = folder();
    for size in [LARGE, DESKTOP, PHONE, LYING] {
        let mut a = App::new(&shared, size, &dir);
        if size == PHONE || size == LYING {
            crate::phone::has_no_mouse(&a.w.ctx);
        }
        a.add_the_game();
        a.app.loader.load_path(&a.w.ctx, file.clone().into());
        let patience = Patience::new();
        let there = |a: &App<'_>| {
            let session = a.app.host.shell().session();
            let all = session.state().crowds();
            all.first().map(|c| c.count())
        };
        while there(&a).is_none_or(|c| c.coming > 0) {
            a.click_if_there("Watch them");
            a.frame();
            patience.check("the tries");
        }
        a.settle();
        a.save("t0_opened");
        a.tell("t0_opened");
        a.click_if_there("OK");
        if a.w.ghosts_tab().is_none() {
            a.press_last("Details");
        }
        a.press_ghosts();
        a.save("t1_row");
        a.tell("t1_row");
        a.call("crowds.set", json!({ "crowd": 1, "lines": true }));
        let name = {
            let session = a.app.host.shell().session();
            session.state().crowds()[0].name.to_string()
        };
        a.click(&name);
        if size == LARGE {
            a.call(
                "crowds.set",
                json!({ "crowd": 1, "colour": "training", "part": [0, 1] }),
            );
            a.call("playback.seek", json!({ "at": { "step": 1000 } }));
            a.settle();
        }
        a.save("t2_card");
        a.tell("t2_card");
        a.call(
            "crowds.set",
            json!({ "crowd": 1, "colour": "training", "part": [0, 0.2] }),
        );
        a.call("playback.seek", json!({ "at": { "step": 700 } }));
        a.settle();
        a.save("t3_early");
        a.app.desk.page = Page::Library;
        a.settle();
        a.save("t4_library");
    }
}
