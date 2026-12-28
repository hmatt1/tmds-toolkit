//! Films from Windows' own encoder, looked at with `ffprobe` and `ffmpeg`. Those are only on some computers, so the tests are ignored unless they
//! are asked for: `cargo test -p tmds-video --release -- --include-ignored`.
#![cfg(windows)]

#[path = "judge/mod.rs"]
mod judge;
#[path = "../examples/made_up/mod.rs"]
mod made_up;
#[path = "place/mod.rs"]
mod place;

use std::sync::OnceLock;

use judge::judge;
use made_up::{Beeper, GpuPainter, Painter};
use place::{Place, film, settings};
use tmds_render::HeadlessGpu;
use tmds_video::media_foundation::MediaFoundation;
use tmds_video::{Error, Film, IfThere, Quality, Ratio, Settings, UPDATES};

/// One device for all tests of this program, never destroyed: a graphics driver can fall over when two are made or go at the same moment (`tmds-render/tests/common/mod.rs`).
fn gpu() -> &'static HeadlessGpu {
    static GPU: OnceLock<HeadlessGpu> = OnceLock::new();
    GPU.get_or_init(|| pollster::block_on(tmds_render::create_gpu()).expect("a GPU"))
}

fn make_and_judge(name: &str, s: &Settings) {
    let place = Place::new(name);
    let to = place.0.join("film.mp4");
    let made = film(s, &to, IfThere::Refuse).run().expect("the film");
    assert_eq!((made.path, made.why), (to.clone(), None));
    assert_eq!(place.files(), ["film.mp4"], "nothing else is left");
    judge(&to, s);
    let (size, about) = (
        std::fs::metadata(&to).expect("the film").len(),
        s.about_bytes(),
    );
    println!("{name}: {size} bytes, about {about} expected");
}

#[test]
#[ignore = "needs ffmpeg"]
fn ten_seconds_at_1080p60() {
    make_and_judge("ten", &settings((1920, 1080), 60, 0..599));
}

/// The largest size in the app, at the highest level of H.264 that is asked for.
#[test]
#[ignore = "needs ffmpeg"]
fn four_k() {
    for rate in [30, 60] {
        let s = settings((3840, 2160), rate, 0..180);
        assert_eq!(s.level(), Some(if rate == 30 { 51 } else { 52 }));
        let start = std::time::Instant::now();
        make_and_judge(&format!("4k{rate}"), &s);
        let took = start.elapsed().as_secs_f64();
        println!(
            "{} pictures, {took:.1} s with the looking",
            s.clock().pictures()
        );
    }
}

/// 18 000 pictures: nothing drifts.
#[test]
#[ignore = "needs ffmpeg"]
fn five_minutes() {
    make_and_judge("five", &settings((640, 360), 60, 0..17_948));
}

#[test]
#[ignore = "needs ffmpeg"]
fn from_the_countdown_on_and_other_rates() {
    make_and_judge("countdown", &settings((1280, 720), 30, -181..300));
    let mut own = settings((854, 480), 60, -10..400);
    own.rate = UPDATES;
    make_and_judge("own", &own);
    own.rate = Ratio {
        num: 30_000,
        den: 1001,
    };
    make_and_judge("ntsc", &own);
}

#[test]
#[ignore = "needs ffmpeg"]
fn sizes_that_are_no_whole_blocks() {
    for size in [(1366, 768), (642, 362), (1080, 1920), (98, 66)] {
        make_and_judge(&format!("{size:?}"), &settings(size, 60, 0..130));
    }
}

#[test]
#[ignore = "needs ffmpeg"]
fn a_silent_film() {
    let mut s = settings((640, 360), 30, 0..130);
    s.sound = false;
    make_and_judge("silent", &s);
}

/// The last beep is cut by the end of the film, a hundredth to a twentieth of a second after it has begun.
#[test]
#[ignore = "needs ffmpeg"]
fn a_beep_at_the_very_end() {
    for steps in [421, 422, 423] {
        make_and_judge(&format!("late{steps}"), &settings((640, 360), 60, 0..steps));
    }
}

#[test]
#[ignore = "needs ffmpeg"]
fn slow_and_fast_motion() {
    for (num, den) in [(1, 4), (2, 1), (3, 7)] {
        let mut s = settings((640, 360), 60, -20..130);
        (s.speed, s.sound) = (Ratio { num, den }, false);
        make_and_judge(&format!("speed{num}-{den}"), &s);
    }
}

/// `fs::canonicalize` gives paths in Windows' long form, and so do other programs.
#[test]
#[ignore = "needs ffmpeg"]
fn a_path_in_the_long_form() {
    let place = Place::new("long form");
    let long = std::fs::canonicalize(&place.0).expect("the folder");
    assert!(long.to_str().is_some_and(|p| p.starts_with(r"\\?\")));
    let s = settings((640, 360), 30, 0..60);
    let made = film(&s, &long.join("film.mp4"), IfThere::Refuse).run();
    assert_eq!(made.expect("the film").why, None);
    assert_eq!(place.files(), ["film.mp4"]);
    judge(&place.0.join("film.mp4"), &s);
    // What Windows does not take is said in words that help, and leaves nothing.
    let name = "a".repeat(200);
    let deep = place.0.join(&name).join(&name);
    if std::fs::create_dir_all(&deep).is_ok() {
        let to = deep.join("film.mp4");
        let made = film(&s, &to, IfThere::Refuse).run();
        let said = made.err().map(|e| e.to_string());
        println!("{said:?}");
        assert!(said.is_none_or(|e| e.contains("shorter")));
        assert!(tmds_video::beside::wait_for_all(
            std::time::Duration::from_secs(60)
        ));
        assert_eq!(std::fs::read_dir(&deep).expect("there").count(), 0);
    }
}

#[test]
#[ignore = "needs ffmpeg"]
fn one_picture() {
    make_and_judge("one", &settings((640, 360), 30, 0..1));
}

#[test]
#[ignore = "needs ffmpeg and a GPU"]
fn pictures_from_the_gpu() {
    let g = gpu();
    for size in [(1920, 1080), (1366, 768)] {
        let s = settings(size, 60, 0..200);
        let place = Place::new(&format!("gpu{size:?}"));
        let to = place.0.join("film.mp4");
        let encoder = MediaFoundation::new(&s, &to, IfThere::Refuse).expect("an encoder");
        let pictures = GpuPainter::new(&g.device, &g.queue, size);
        let sound = Some(Beeper { clock: s.clock() });
        let gpu = Some((g.device.clone(), g.queue.clone()));
        let mut film = Film::new(&s, pictures, sound, encoder, gpu).expect("a film");
        film.run().expect("the film");
        judge(&to, &s);
    }
}

/// Beyond 4 GB places in a file need more digits, in Windows' file and in ours. With so many pictures Windows' encoder now and then gets stuck when others are at work as well.
/// Then the film has to give up, leave nothing, and can be made again.
#[test]
#[ignore = "needs ffmpeg, 10 GB of room and 10 minutes"]
fn more_than_four_gigabytes() {
    let place = Place::new("big");
    let to = place.0.join("film.mp4");
    // Few pictures a second get many bytes each.
    let mut s = settings((1920, 1080), 2, 0..0);
    s.quality = Quality::Best;
    s.to_step = 540_000;
    let g = gpu();
    let start = std::time::Instant::now();
    let make = || {
        let pictures = GpuPainter::of(&g.device, &g.queue, Painter::hard_to_pack(s.size));
        let encoder = MediaFoundation::new(&s, &to, IfThere::Refuse).expect("an encoder");
        let sound = Some(Beeper { clock: s.clock() });
        let gpu = Some((g.device.clone(), g.queue.clone()));
        let film = Film::new(&s, pictures, sound, encoder, gpu);
        film.expect("a film").run()
    };
    let mut made = make();
    for again in 1..=3 {
        if !matches!(made, Err(Error::Stuck)) {
            break;
        }
        println!("Windows' encoder got stuck, try {again} again");
        assert_eq!(place.files(), [""; 0]);
        made = make();
    }
    made.expect("the film");
    let bytes = std::fs::metadata(&to).expect("the film").len();
    println!(
        "{} pictures, {bytes} bytes, about {} expected, {:.0} s",
        s.clock().pictures(),
        s.about_bytes(),
        start.elapsed().as_secs_f64()
    );
    assert!(bytes > u64::from(u32::MAX), "{bytes}");
    judge(&to, &s);
}
