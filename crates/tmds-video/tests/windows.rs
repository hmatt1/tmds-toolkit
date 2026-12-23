//! Films from Windows' own encoder, looked at with `ffprobe` and `ffmpeg`. Those are only on some computers, so the tests are ignored unless they
//! are asked for: `cargo test -p tmds-video --release -- --include-ignored`.
#![cfg(windows)]

#[path = "judge/mod.rs"]
mod judge;
#[path = "../examples/made_up/mod.rs"]
mod made_up;

use std::path::{Path, PathBuf};

use judge::judge;
use made_up::{Beeper, GpuPainter, Painter};
use tmds_video::media_foundation::{MediaFoundation, look};
use tmds_video::{Error, Film, Quality, Ratio, Settings, Turn, UPDATES};

/// An empty folder, gone afterwards.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tmds-video-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn files(&self) -> Vec<String> {
        let all = std::fs::read_dir(&self.0).expect("the folder");
        let name = |f: std::io::Result<std::fs::DirEntry>| {
            f.expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned()
        };
        all.map(name).collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settings(size: (u32, u32), rate: u32, steps: std::ops::Range<i64>) -> Settings {
    Settings {
        size,
        rate: Ratio { num: rate, den: 1 },
        quality: Quality::Good,
        from_step: steps.start,
        to_step: steps.end,
        sound: true,
    }
}

fn film(s: &Settings, to: &Path) -> Film<Painter, Beeper, MediaFoundation> {
    let encoder = MediaFoundation::new(s, to, false).expect("an encoder");
    let sound = s.sound.then(|| Beeper { clock: s.clock() });
    Film::new(s, Painter { size: s.size }, sound, encoder, None).expect("a film")
}

fn make_and_judge(name: &str, s: &Settings) {
    let place = Place::new(name);
    let to = place.0.join("film.mp4");
    let made = film(s, &to).run().expect("the film");
    assert_eq!(made, to);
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

#[test]
#[ignore = "needs Windows' encoder"]
fn windows_says_what_it_can_do() {
    let offer = look(&settings((1920, 1080), 60, 0..600));
    assert!(offer.video && offer.sound, "{offer:?}");
    assert_eq!(offer.why, None);
}

/// However far it has come, a cancelled film leaves nothing behind, and neither does one that is dropped.
#[test]
#[ignore = "needs Windows' encoder"]
fn a_cancelled_film_leaves_nothing() {
    for pictures in [0, 1, 20, 119] {
        let place = Place::new(&format!("cancel{pictures}"));
        let s = settings((640, 360), 60, 0..119);
        let to = place.0.join("film.mp4");
        let mut film = film(&s, &to);
        while film.progress().pictures < pictures {
            if film.go(&mut || false).expect("it goes on") == Turn::Waiting {
                std::thread::yield_now();
            }
        }
        if pictures == 1 {
            drop(film);
        } else {
            film.cancel().cancel();
            assert!(matches!(film.go(&mut || true), Err(Error::Cancelled)));
        }
        assert_eq!(place.files(), [""; 0], "after {pictures}");
    }
}

/// An encoder that no film was made with, and a film that was refused.
#[test]
#[ignore = "needs Windows' encoder"]
fn an_unused_encoder_leaves_nothing() {
    let place = Place::new("unused");
    let s = settings((640, 360), 60, 0..119);
    let encoder = || MediaFoundation::new(&s, &place.0.join("film.mp4"), false);
    let one = encoder().expect("an encoder");
    assert_eq!(place.files().len(), 1, "Windows' own file");
    drop(one);
    assert_eq!(place.files(), [""; 0]);
    let one = encoder().expect("an encoder");
    let film = Film::new(&s, Painter { size: s.size }, None::<Beeper>, one, None);
    assert!(film.is_err());
    assert_eq!(place.files(), [""; 0]);
}

#[test]
#[ignore = "needs Windows' encoder"]
fn a_file_that_is_there_is_not_touched() {
    let place = Place::new("there");
    let to = place.0.join("film.mp4");
    std::fs::write(&to, "mine").expect("a file");
    let s = settings((640, 360), 30, 0..10);
    assert!(matches!(
        MediaFoundation::new(&s, &to, false),
        Err(Error::File(_))
    ));
    assert_eq!(std::fs::read(&to).expect("the file"), b"mine");
    // Unless that is wanted, and then not before the film is done.
    let encoder = MediaFoundation::new(&s, &to, true).expect("an encoder");
    let sound = Some(Beeper { clock: s.clock() });
    let mut film = Film::new(&s, Painter { size: s.size }, sound, encoder, None).expect("a film");
    assert_eq!(std::fs::read(&to).expect("the file"), b"mine");
    film.run().expect("the film");
    assert_eq!(place.files(), ["film.mp4"]);
    assert!(std::fs::metadata(&to).expect("the film").len() > 1000);
}
