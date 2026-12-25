//! What needs Windows' encoder and nothing else. CI runs these if its computer has one, and says so either way:
//! `cargo test -p tmds-video --test encoder -- --ignored`.
#![cfg(windows)]

#[path = "../examples/made_up/mod.rs"]
mod made_up;
#[path = "place/mod.rs"]
mod place;

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;

use made_up::{Beeper, Painter};
use place::{Place, film, settings};
use tmds_video::media_foundation::MediaFoundation;
use tmds_video::mp4::{Kind, find_index, is_whole, read_index};
use tmds_video::working::Saved;
use tmds_video::working::leftovers;
use tmds_video::{Encoder, Error, Film, IfThere, Pixels, Ratio, Stage, Turn, look};

#[test]
#[ignore = "needs Windows' encoder"]
fn windows_says_what_it_can_do() {
    let s = settings((1920, 1080), 60, 0..600);
    let offer = look(&s);
    assert!(offer.video && offer.sound, "{offer:?}");
    assert_eq!(offer.why, None);
    // In slow motion it is silent, and that is said, also to somebody who asks for sound.
    let mut slow = s.clone();
    slow.speed = Ratio { num: 1, den: 4 };
    let offer = look(&slow);
    assert!(offer.video && !offer.sound, "{offer:?}");
    assert!(offer.why.expect("a word").contains("normal speed"));
}

/// However far it has come, a cancelled film leaves nothing behind, and neither does one that is dropped.
#[test]
#[ignore = "needs Windows' encoder"]
fn a_cancelled_film_leaves_nothing() {
    for pictures in [0, 1, 20, 120] {
        let place = Place::new(&format!("cancel{pictures}"));
        let s = settings((640, 360), 60, 0..119);
        assert_eq!(s.clock().pictures(), 120);
        let mut film = film(&s, &place.0.join("film.mp4"), IfThere::Refuse);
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

/// Windows' encoder, which gets no more after so many pictures and is not told. From outside that is the same as one that is stuck: it stands still in the middle of a film, with
/// its file open.
struct Starved(MediaFoundation, u64);

impl Encoder for Starved {
    type Made = Saved;

    fn pixels(&self) -> Pixels {
        self.0.pixels()
    }
    fn wants_picture(&self) -> bool {
        self.0.wants_picture()
    }
    fn wants_sound(&self) -> bool {
        self.0.wants_sound()
    }
    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
        if number < self.1 {
            self.0.picture(number, pixels)?;
        }
        Ok(())
    }
    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
        self.0.sound(samples)
    }
    fn end_of_pictures(&mut self) -> Result<(), Error> {
        Ok(())
    }
    fn end_of_sound(&mut self) -> Result<(), Error> {
        self.0.end_of_sound()
    }
    fn poll(&mut self) -> Result<Option<Saved>, Error> {
        self.0.poll()
    }
    fn can_stop(&mut self) -> bool {
        self.0.can_stop()
    }
    fn stop(&mut self) {
        self.0.stop();
    }
    fn saving(&self) -> Option<(u64, u64)> {
        self.0.saving()
    }
    fn pulse(&self) -> u64 {
        self.0.pulse()
    }
    fn is_encoding(&self) -> bool {
        self.0.is_encoding()
    }
}

/// A film gives up on it, or somebody cancels it before that: its working file goes at once, although Windows still waits.
#[test]
#[ignore = "needs Windows' encoder"]
fn a_stuck_encoder_leaves_nothing() {
    for is_cancelled in [false, true] {
        let place = Place::new(&format!("stuck{is_cancelled}"));
        let s = settings((640, 360), 60, 0..599);
        let to = place.0.join("film.mp4");
        let encoder = MediaFoundation::new(&s, &to, IfThere::Refuse).expect("an encoder");
        let sound = Some(Beeper { clock: s.clock() });
        let film = Film::new(&s, Painter::new(s.size), sound, Starved(encoder, 100), None);
        // Twenty times as fast as it is, but only from when it stands still: until then Windows may take its time.
        let start = std::time::Instant::now();
        let still = std::sync::Arc::new(std::sync::OnceLock::new());
        let since = std::sync::Arc::clone(&still);
        let time = move || {
            let since = since.get();
            since.map_or_else(Default::default, |s: &std::time::Instant| 20 * s.elapsed())
        };
        let mut film = film.expect("a film").with_time(time);
        let e = loop {
            match film.go(&mut || true) {
                Ok(Turn::Done(_)) => panic!("a film without its pictures"),
                Ok(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
                Err(e) => break e,
            }
            if film.progress().pictures == s.clock().pictures() {
                still.get_or_init(std::time::Instant::now);
            }
            if is_cancelled && film.progress().warning.is_some() {
                film.cancel().cancel();
            }
            assert!(start.elapsed().as_secs() < 120, "it waits for ever");
        };
        match e {
            Error::Cancelled => assert!(is_cancelled),
            Error::Stuck => assert!(!is_cancelled),
            e => panic!("{e:?}"),
        }
        assert_eq!(film.progress().pictures, s.clock().pictures());
        assert_eq!(place.files(), [""; 0], "cancelled: {is_cancelled}");
    }
}

/// While the film is put together somebody cancels it. Then it is either gone or there, and what is said is so.
#[test]
#[ignore = "needs Windows' encoder"]
fn a_film_that_is_cancelled_late_is_gone_or_there() {
    let mut there = Vec::new();
    for turns in [0, 1, 2, 5, 20, 100, 1000] {
        let place = Place::new(&format!("late{turns}"));
        let s = settings((640, 360), 60, 0..119);
        let mut film = film(&s, &place.0.join("film.mp4"), IfThere::Refuse);
        while !matches!(film.progress().stage, Stage::Saving { .. }) {
            assert!(!matches!(film.go(&mut || true), Ok(Turn::Done(_))));
            std::thread::yield_now();
        }
        let mut end = None;
        for _ in 0..turns {
            if let Turn::Done(saved) = film.go(&mut || false).expect("it goes on") {
                end = Some(saved);
                break;
            }
            std::thread::yield_now();
        }
        film.cancel().cancel();
        while end.is_none() {
            match film.go(&mut || true) {
                Ok(Turn::Done(saved)) => end = Some(saved),
                Ok(_) => std::thread::yield_now(),
                Err(Error::Cancelled) => break,
                Err(e) => panic!("{e}"),
            }
        }
        let files: &[&str] = if end.is_some() { &["film.mp4"] } else { &[] };
        assert_eq!(place.files(), files, "after {turns}");
        there.push(end.is_some());
    }
    println!("saved all the same: {there:?}");
}

/// An encoder that no film was made with, and a film that was refused.
#[test]
#[ignore = "needs Windows' encoder"]
fn an_unused_encoder_leaves_nothing() {
    let place = Place::new("unused");
    let s = settings((640, 360), 60, 0..119);
    let encoder = || MediaFoundation::new(&s, &place.0.join("film.mp4"), IfThere::Refuse);
    let one = encoder().expect("an encoder");
    assert_eq!(place.files().len(), 1, "Windows' own file");
    assert_eq!(leftovers(&place.0).expect("the folder"), [], "it is in use");
    drop(one);
    assert_eq!(place.files(), [""; 0]);
    let one = encoder().expect("an encoder");
    let film = Film::new(&s, Painter::new(s.size), None::<Beeper>, one, None);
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
    let refused = film(&s, &to, IfThere::Refuse).run();
    assert!(matches!(refused, Err(Error::File(_))), "{refused:?}");
    assert_eq!(std::fs::read(&to).expect("the file"), b"mine");
    assert_eq!(place.files(), ["film.mp4"]);
    // Or the film goes beside it.
    let beside = film(&s, &to, IfThere::TakeNext).run().expect("the film");
    assert_eq!(beside.path, place.0.join("film 2.mp4"));
    assert_eq!(std::fs::read(&to).expect("the file"), b"mine");
    std::fs::remove_file(&beside.path).expect("removes");
    // Unless that is wanted, and then not before the film is done.
    let mut replacing = film(&s, &to, IfThere::Replace);
    assert_eq!(std::fs::read(&to).expect("the file"), b"mine");
    let saved = replacing.run().expect("the film");
    assert_eq!((saved.path, saved.why), (to.clone(), None));
    assert_eq!(place.files(), ["film.mp4"]);
    // While a player has it open, the new one gets another name.
    let player = OpenOptions::new().read(true).share_mode(1).open(&to);
    let player = player.expect("open");
    let saved = film(&s, &to, IfThere::Replace).run().expect("the film");
    assert_eq!(saved.path, place.0.join("film 2.mp4"));
    assert!(saved.why.expect("a word").contains("film 2.mp4"));
    drop(player);
    // And so it does if somebody makes one in the meantime.
    let place = Place::new("meantime");
    let to = place.0.join("film.mp4");
    let mut late = film(&s, &to, IfThere::Refuse);
    // It has looked by now.
    assert_eq!(place.files().len(), 1);
    std::fs::write(&to, "mine").expect("a file");
    let saved = late.run().expect("the film");
    assert_eq!(saved.path, place.0.join("film 2.mp4"));
    assert_eq!(std::fs::read(&to).expect("the file"), b"mine");
    assert_eq!(place.files(), ["film 2.mp4", "film.mp4"]);
    assert!(is_whole(&mut File::open(&saved.path).expect("the film")));
}

#[test]
#[ignore = "needs Windows' encoder"]
fn a_film_of_one_picture() {
    for sound in [true, false] {
        let place = Place::new(&format!("one{sound}"));
        let to = place.0.join("film.mp4");
        let mut s = settings((640, 360), 30, 5..6);
        s.sound = sound;
        assert_eq!(s.clock().pictures(), 1);
        film(&s, &to, IfThere::Refuse).run().expect("the film");
        let mut file = File::open(&to).expect("the film");
        let tracks = read_index(&find_index(&mut file).expect("an index")).expect("tracks");
        assert_eq!(tracks.len(), 1 + usize::from(sound));
        assert_eq!(tracks[0].samples.len(), 1);
        assert!(tracks[0].samples[0].key);
    }
}

/// Windows waits for whichever of pictures and sound is behind, and with one picture a second that is a long time.
#[test]
#[ignore = "needs Windows' encoder"]
fn few_pictures_a_second_get_to_the_end() {
    for (rate, steps) in [(1, 1795), (2, 1800), (1, 30)] {
        let place = Place::new(&format!("few{rate}-{steps}"));
        let to = place.0.join("film.mp4");
        let s = settings((640, 360), rate, 0..steps);
        let mut film = film(&s, &to, IfThere::Refuse);
        loop {
            match film.go(&mut || true).expect("it goes on") {
                Turn::Done(_) => break,
                _ => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
            assert_eq!(film.progress().warning, None, "{rate} {steps}");
        }
    }
}

/// How far it is, is told to the end: also after the last picture.
#[test]
#[ignore = "needs Windows' encoder"]
fn progress_goes_on_after_the_last_picture() {
    let place = Place::new("progress");
    let to = place.0.join("film.mp4");
    let s = settings((640, 360), 60, 0..119);
    let mut film = film(&s, &to, IfThere::Refuse);
    let mut seen = Vec::new();
    loop {
        let turn = film.go(&mut || false).expect("it goes on");
        let p = film.progress();
        assert_eq!(p.warning, None);
        if seen.last() != Some(&p) {
            seen.push(p);
        }
        match turn {
            Turn::Done(_) => break,
            Turn::Waiting => std::thread::yield_now(),
            Turn::Working => {}
        }
    }
    let kind = |s: &Stage| match s {
        Stage::Pictures => 0,
        Stage::Encoding => 1,
        Stage::Saving { .. } => 2,
    };
    let kinds: Vec<_> = seen.iter().map(|p| kind(&p.stage)).collect();
    assert!(kinds.is_sorted());
    assert!([0, 1, 2].iter().all(|k| kinds.contains(k)), "{kinds:?}");
    let mut bytes = seen.iter().filter_map(|p| match p.stage {
        Stage::Saving { bytes, of } => Some((bytes, of)),
        _ => None,
    });
    let (done, of) = bytes.next_back().expect("it was saved");
    assert_eq!(done, of);
    let size = std::fs::metadata(&to).expect("the film").len();
    assert!(of > 0 && of < size && size < of + 10_000, "{of} of {size}");
}

/// Also where the film was put together before anybody has looked: the last word is not "0 of 0".
#[test]
#[ignore = "needs Windows' encoder"]
fn a_film_that_is_saved_quickly_has_its_numbers() {
    let place = Place::new("quickly");
    let s = settings((640, 360), 60, 0..119);
    let mut film = film(&s, &place.0.join("film.mp4"), IfThere::Refuse);
    while !matches!(film.progress().stage, Stage::Saving { .. }) {
        assert!(!matches!(film.go(&mut || true), Ok(Turn::Done(_))));
        std::thread::yield_now();
    }
    assert!(tmds_video::beside::wait_for_all(
        std::time::Duration::from_secs(60)
    ));
    assert!(matches!(film.go(&mut || true), Ok(Turn::Done(_))));
    let Stage::Saving { bytes, of } = film.progress().stage else {
        panic!("{:?}", film.progress());
    };
    assert!(bytes == of && of > 0, "{bytes} of {of}");
}

/// Firefox puts its description into the pictures, and we take it out there. Windows does not: nothing has to be taken out here.
#[test]
#[ignore = "needs Windows' encoder"]
fn windows_does_not_repeat_its_description_in_the_pictures() {
    let place = Place::new("described");
    let to = place.0.join("film.mp4");
    // Long enough for several whole pictures.
    let s = settings((640, 360), 60, 0..400);
    film(&s, &to, IfThere::Refuse).run().expect("the film");
    let mut file = File::open(&to).expect("the film");
    let tracks = read_index(&find_index(&mut file).expect("an index")).expect("tracks");
    let video = tracks.iter().find(|t| t.kind == Kind::Video);
    let pictures = &video.expect("pictures").samples;
    assert!(pictures.iter().filter(|p| p.key).count() > 3);
    for p in pictures {
        let mut bytes = vec![0; p.bytes as usize];
        file.seek(SeekFrom::Start(p.at)).expect("there");
        file.read_exact(&mut bytes).expect("a picture");
        let mut rest = &bytes[..];
        while let Some(long) = rest.first_chunk() {
            let kind = rest[4] & 31;
            assert!(kind != 7 && kind != 8, "a description");
            rest = &rest[4 + u32::from_be_bytes(*long) as usize..];
        }
        assert!(rest.is_empty());
    }
}
