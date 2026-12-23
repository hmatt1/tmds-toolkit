//! Films from Windows' own encoder, looked at with `ffprobe` and `ffmpeg`. Those are only on some computers, so the tests are ignored unless they
//! are asked for: `cargo test -p tmds-video --release -- --include-ignored`.
#![cfg(windows)]

#[path = "judge/mod.rs"]
mod judge;
#[path = "../examples/made_up/mod.rs"]
mod made_up;
#[path = "place/mod.rs"]
mod place;

use judge::judge;
use made_up::{Beeper, GpuPainter, Painter};
use place::{Place, film, settings};
use tmds_video::media_foundation::MediaFoundation;
use tmds_video::{Film, Quality, Ratio, Settings, UPDATES};

fn make_and_judge(name: &str, s: &Settings) {
    let place = Place::new(name);
    let to = place.0.join("film.mp4");
    let made = film(s, &to, false).run().expect("the film");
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

#[test]
#[ignore = "needs ffmpeg"]
fn one_picture() {
    make_and_judge("one", &settings((640, 360), 30, 0..1));
}

#[test]
#[ignore = "needs ffmpeg and a GPU"]
fn pictures_from_the_gpu() {
    let g = pollster::block_on(tmds_render::create_gpu()).expect("a GPU");
    for size in [(1920, 1080), (1366, 768)] {
        let s = settings(size, 60, 0..200);
        let place = Place::new(&format!("gpu{size:?}"));
        let to = place.0.join("film.mp4");
        let encoder = MediaFoundation::new(&s, &to, false).expect("an encoder");
        let pictures = GpuPainter::new(&g.device, &g.queue, size);
        let sound = Some(Beeper { clock: s.clock() });
        let gpu = Some((g.device.clone(), g.queue.clone()));
        let mut film = Film::new(&s, pictures, sound, encoder, gpu).expect("a film");
        film.run().expect("the film");
        judge(&to, &s);
    }
}

/// Beyond 4 GB places in a file need more digits, in Windows' file and in ours.
#[test]
#[ignore = "needs ffmpeg, 10 GB of room and 10 minutes"]
fn more_than_four_gigabytes() {
    let place = Place::new("big");
    let to = place.0.join("film.mp4");
    // Few pictures a second get many bytes each.
    let mut s = settings((1920, 1080), 2, 0..0);
    s.quality = Quality::Best;
    s.to_step = 540_000;
    let g = pollster::block_on(tmds_render::create_gpu()).expect("a GPU");
    let pictures = GpuPainter::of(&g.device, &g.queue, Painter::hard_to_pack(s.size));
    let encoder = MediaFoundation::new(&s, &to, false).expect("an encoder");
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, pictures, sound, encoder, Some((g.device, g.queue)));
    let start = std::time::Instant::now();
    film.expect("a film").run().expect("the film");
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
