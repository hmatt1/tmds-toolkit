//! The film's loop with a made-up encoder that takes things only when it feels like it.

#[path = "../examples/made_up/mod.rs"]
mod made_up;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use made_up::{Beeper, Painter, paint};
use tmds_video::colour::to_nv12;
use tmds_video::{
    BLOCK, Clock, Encoder, Error, Filled, Film, Moment, Picture, PictureSource, Pixels, Quality,
    Ratio, Settings, SoundSource, Stage, Turn,
};

/// What it was given.
#[derive(Default, Debug, PartialEq)]
struct Got {
    pictures: Vec<(u64, Vec<u8>)>,
    sound: Vec<[f32; 2]>,
    /// How often it was told that all pictures, all of the sound were there.
    ended: [u32; 2],
    stopped: u32,
}

struct Moody {
    got: Rc<RefCell<Got>>,
    /// It often says no.
    moody: bool,
    /// How often it was looked at.
    looks: u32,
    /// Says that it is done before it was given everything.
    hasty: bool,
    /// It takes only so many pictures.
    most: usize,
    /// It mixes both: it takes none that is ahead of the other by more than this, unless the other has ended.
    mixes: Option<(Clock, f64)>,
    /// It takes nothing more, but it works.
    beats: bool,
    /// It is too late to stop it.
    is_named: bool,
    /// It waits for a disk.
    has_slow_disk: bool,
}

impl Moody {
    fn new(moody: bool, hasty: bool) -> (Self, Rc<RefCell<Got>>) {
        let got = Rc::new(RefCell::new(Got::default()));
        let new = Self {
            got: Rc::clone(&got),
            moody,
            looks: 0,
            hasty,
            most: usize::MAX,
            mixes: None,
            beats: false,
            is_named: false,
            has_slow_disk: false,
        };
        (new, got)
    }

    /// Whether the sound, the pictures are too far ahead.
    fn ahead(&self) -> (bool, bool) {
        let Some((clock, most)) = self.mixes else {
            return (false, false);
        };
        let got = self.got.borrow();
        let sound = got.sound.len() as f64 / 48_000.0;
        // How long the last one is seen it learns from the next one, or from the end.
        let pictures = got.pictures.len().saturating_sub(1) as f64 / clock.rate().as_f64();
        (
            sound > pictures + most && got.ended[0] == 0,
            pictures > sound + most && got.ended[1] == 0,
        )
    }

    fn yes(&self) -> bool {
        !self.moody || self.looks.wrapping_mul(2_654_435_761) >> 30 == 0
    }
}

impl Encoder for Moody {
    type Made = &'static str;

    fn pixels(&self) -> Pixels {
        Pixels::Nv12
    }

    fn wants_picture(&self) -> bool {
        let (_, ahead) = self.ahead();
        self.yes() && self.got.borrow().pictures.len() < self.most && !ahead
    }

    fn wants_sound(&self) -> bool {
        let (ahead, _) = self.ahead();
        self.yes() && !ahead
    }

    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
        self.got.borrow_mut().pictures.push((number, pixels.into()));
        Ok(())
    }

    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
        assert!(samples.len() <= BLOCK);
        self.got.borrow_mut().sound.extend(samples);
        Ok(())
    }

    fn end_of_pictures(&mut self) -> Result<(), Error> {
        self.got.borrow_mut().ended[0] += 1;
        Ok(())
    }

    fn end_of_sound(&mut self) -> Result<(), Error> {
        self.got.borrow_mut().ended[1] += 1;
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Self::Made>, Error> {
        if self.hasty {
            return Ok(Some("nothing"));
        }
        self.looks += 1;
        let ended = self.got.borrow().ended == [1; 2];
        Ok((ended && self.looks.is_multiple_of(5)).then_some("a film"))
    }

    fn can_stop(&mut self) -> bool {
        !self.is_named
    }

    fn stop(&mut self) {
        self.got.borrow_mut().stopped += 1;
    }

    fn is_encoding(&self) -> bool {
        !self.has_slow_disk
    }

    fn pulse(&self) -> u64 {
        if self.beats { self.looks.into() } else { 0 }
    }
}

fn settings() -> Settings {
    Settings {
        size: (64, 64),
        rate: Ratio { num: 30, den: 1 },
        quality: Quality::Good,
        from_step: -10,
        to_step: 90,
        speed: Ratio::ONE,
        sound: true,
    }
}

type Made = Film<Painter, Beeper, Moody>;

fn film(s: &Settings, moody: bool) -> (Made, Rc<RefCell<Got>>) {
    let (encoder, got) = Moody::new(moody, false);
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(s, Painter::new(s.size), sound, encoder, None);
    (film.expect("a film"), got)
}

/// To the end, with `turns` things done at once.
fn finish(film: &mut Made, turns: u32) {
    for _ in 0..100_000 {
        let mut left = turns;
        let mut more = || {
            left -= 1;
            left > 0
        };
        if let Turn::Done(made) = film.go(&mut more).expect("it goes on") {
            assert_eq!(made, "a film");
            return;
        }
    }
    panic!("it never ends");
}

#[test]
fn the_encoder_gets_everything_once_and_in_order() {
    let s = settings();
    let clock = s.clock();
    let (mut one, got) = film(&s, false);
    finish(&mut one, u32::MAX);
    {
        let got = got.borrow();
        assert_eq!(got.pictures.len() as u64, clock.pictures());
        for (want, (n, pixels)) in (0..).zip(&got.pictures) {
            assert_eq!(*n, want);
            let rgba = paint(s.size, want, clock.picture(want));
            let mut nv12 = Vec::new();
            assert!(to_nv12(s.size, &rgba, &mut nv12));
            assert!(pixels == &nv12, "picture {n}");
        }
        assert_eq!(got.sound.len() as u64, clock.samples());
        // The beep of step 0 begins with its first sample; before it there is silence.
        let begin = clock.first_sample_of(0) as usize;
        assert!(begin > 8000);
        assert!(got.sound[..=begin].iter().all(|v| v == &[0.0; 2]));
        assert!(got.sound[begin + 1..begin + 20].iter().all(|v| v[0] > 0.0));
        assert_eq!((got.ended, got.stopped), ([1, 1], 0));
    }
    let p = one.progress();
    assert_eq!((p.pictures, p.of), (clock.pictures(), clock.pictures()));
    // Neither how much is done at once nor the encoder's moods change what it gets.
    for (turns, moody) in [(1, false), (3, true), (u32::MAX, true)] {
        let (mut other, others) = film(&s, moody);
        finish(&mut other, turns);
        assert!(*others.borrow() == *got.borrow(), "{turns} {moody}");
    }
    drop(one);
    assert_eq!(got.borrow().stopped, 0, "a finished film is not removed");
}

#[test]
fn a_film_without_sound_ends_too() {
    let s = Settings {
        sound: false,
        ..settings()
    };
    let (mut f, got) = film(&s, true);
    finish(&mut f, 2);
    assert_eq!(got.borrow().sound.len(), 0);
    assert_eq!(got.borrow().pictures.len() as u64, s.clock().pictures());
}

#[test]
fn whatever_ends_a_film_removes_it_once() {
    // Cancelled.
    let (mut f, got) = film(&settings(), false);
    f.go(&mut || false).expect("it goes on");
    f.cancel().cancel();
    assert!(matches!(f.go(&mut || true), Err(Error::Cancelled)));
    assert!(matches!(f.go(&mut || true), Err(Error::Cancelled)));
    drop(f);
    assert_eq!((got.borrow().stopped, got.borrow().ended), (1, [0, 0]));
    // Forgotten.
    let (f, got) = film(&settings(), false);
    drop(f);
    assert_eq!(got.borrow().stopped, 1);
}

/// Whoever cancels a film that is as good as there gets it, and is not told that it is gone.
#[test]
fn a_film_that_has_its_name_is_not_cancelled() {
    let s = settings();
    let (mut encoder, got) = Moody::new(false, false);
    encoder.is_named = true;
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, Painter::new(s.size), sound, encoder, None);
    let mut film = film.expect("a film");
    film.cancel().cancel();
    finish(&mut film, u32::MAX);
    assert_eq!(got.borrow().stopped, 0);
}

/// Fails at the fourth picture, or draws another size.
struct Bad {
    small: bool,
}

impl PictureSource for Bad {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        if self.small {
            return Ok(Picture::Rgba(paint((64, 62), number, at)));
        }
        if number == 3 {
            return Err("the track is gone".into());
        }
        Ok(Picture::Rgba(paint((64, 64), number, at)))
    }
}

#[test]
fn what_goes_wrong_is_said() {
    let s = settings();
    let sound = || Some(Beeper { clock: s.clock() });
    for (small, words) in [(false, "the track is gone"), (true, "another size")] {
        let (e, got) = Moody::new(false, false);
        let mut f = Film::new(&s, Bad { small }, sound(), e, None).expect("a film");
        let e = f.go(&mut || true).expect_err("it cannot go on");
        assert!(e.to_string().contains(words), "{e}");
        assert_eq!(got.borrow().stopped, 1);
    }
    let (e, _) = Moody::new(false, true);
    let mut f = Film::new(&s, Painter::new(s.size), sound(), e, None).expect("a film");
    assert!(matches!(f.go(&mut || true), Err(Error::Encoder(_))));
    // Sound is wanted, and there is none.
    let (e, _) = Moody::new(false, false);
    let f = Film::new(&s, Painter::new(s.size), None::<Beeper>, e, None);
    assert!(matches!(f, Err(Error::Source(_))));
    let size = (65, 64);
    let odd = Settings { size, ..s.clone() };
    let (e, _) = Moody::new(false, false);
    let f = Film::new(&odd, Painter::new(size), sound(), e, None);
    assert!(matches!(f, Err(Error::Invalid { field: "size", .. })));
}

/// Is ready only the third time it is asked for the same.
struct Slow<T>(T, u32);

impl<T> Slow<T> {
    fn is_ready(&mut self) -> bool {
        self.1 += 1;
        self.1.is_multiple_of(3)
    }
}

impl PictureSource for Slow<Painter> {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        if self.is_ready() {
            self.0.draw(number, at)
        } else {
            Ok(Picture::NotYet)
        }
    }
}

impl SoundSource for Slow<Beeper> {
    fn fill(&mut self, first: u64, out: &mut [[f32; 2]]) -> Result<Filled, String> {
        if self.is_ready() {
            return self.0.fill(first, out);
        }
        out.fill([1.0; 2]);
        Ok(Filled::NotYet)
    }
}

/// Pictures and sound that take their time come out the same, and nobody blames the encoder.
#[test]
fn what_is_not_there_yet_is_asked_for_again() {
    let s = settings();
    let (mut plain, want) = film(&s, false);
    finish(&mut plain, u32::MAX);
    let (encoder, got) = Moody::new(false, false);
    let sound = Slow(Beeper { clock: s.clock() }, 0);
    let film = Film::new(
        &s,
        Slow(Painter::new(s.size), 0),
        Some(sound),
        encoder,
        None,
    );
    let mut now = 0;
    let time = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&time);
    let time_of = move || Duration::from_secs(clock.load(Ordering::Relaxed));
    let mut film = film.expect("a film").with_time(time_of);
    loop {
        now += 1;
        time.store(now, Ordering::Relaxed);
        match film.go(&mut || false).expect("it goes on") {
            Turn::Done(_) => break,
            Turn::Working | Turn::Waiting => {}
        }
        assert_eq!(film.progress().warning, None);
    }
    assert!(*got.borrow() == *want.borrow());
}

/// Is never ready after so many pictures.
struct Never(Painter, u64);

impl PictureSource for Never {
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String> {
        if number < self.1 {
            self.0.draw(number, at)
        } else {
            Ok(Picture::NotYet)
        }
    }
}

/// Whoever draws can be stuck as well as the encoder. It is said which of them it is.
#[test]
fn a_picture_that_never_comes_is_said() {
    let s = settings();
    let (encoder, _) = Moody::new(false, false);
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, Never(Painter::new(s.size), 5), sound, encoder, None);
    let now = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&now);
    let time = move || Duration::from_secs(clock.load(Ordering::Relaxed));
    let mut film = film.expect("a film").with_time(time);
    let mut wait = || {
        now.fetch_add(1, Ordering::Relaxed);
        let mut left = 200;
        let mut more = || {
            left -= 1;
            left > 0
        };
        assert_eq!(film.go(&mut more).expect("it goes on"), Turn::Working);
        (film.progress().warning, film.quiet())
    };
    assert_eq!(wait().0, None);
    for second in 1..30 {
        assert_eq!(wait(), (None, Duration::from_secs(second)));
    }
    let said = wait().0.expect("a word");
    assert!(said.starts_with("The next picture"), "{said}");
    assert!(said.contains("30 seconds"), "{said}");
}

/// Has sound for the film's steps and nothing after them, and notes for which moments it was asked.
struct Ends {
    clock: Clock,
    end: i64,
    last: Rc<RefCell<f64>>,
}

impl SoundSource for Ends {
    fn fill(&mut self, first: u64, out: &mut [[f32; 2]]) -> Result<Filled, String> {
        for (k, o) in (first..).zip(out) {
            let at = self.clock.sample(k);
            *self.last.borrow_mut() = at.steps();
            if at.step < self.end {
                *o = [0.5, -0.5];
            }
        }
        Ok(Filled::Yes)
    }
}

#[test]
fn sound_that_ends_with_the_last_step_is_followed_by_silence() {
    for (rate, most) in [(30, 2.0), (60, 1.0)] {
        let s = Settings {
            rate: Ratio { num: rate, den: 1 },
            ..settings()
        };
        let clock = s.clock();
        let (encoder, got) = Moody::new(false, false);
        let last = Rc::new(RefCell::new(0.0));
        let sound = Ends {
            clock,
            end: s.to_step,
            last: Rc::clone(&last),
        };
        let film = Film::new(&s, Painter::new(s.size), Some(sound), encoder, None);
        let mut film = film.expect("a film");
        while !matches!(film.go(&mut || true).expect("it goes on"), Turn::Done(_)) {}
        let later = *last.borrow() - s.to_step as f64;
        assert!(later > 0.0 && later < most, "{later} steps after the end");
        let end = clock.first_sample_of(s.to_step) as usize;
        let sound = &got.borrow().sound;
        assert!(sound[..end].iter().all(|v| *v == [0.5, -0.5]));
        assert!(sound.len() > end && sound[end..].iter().all(|v| *v == [0.0; 2]));
    }
}

/// An encoder that takes no more is noticed after 30 seconds, and nothing is given up yet.
#[test]
fn an_encoder_that_is_stuck_is_said() {
    let s = settings();
    let (mut encoder, got) = Moody::new(false, false);
    encoder.most = 10;
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, Painter::new(s.size), sound, encoder, None);
    let now = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&now);
    let time = move || Duration::from_millis(clock.load(Ordering::Relaxed));
    let mut film = film.expect("a film").with_time(time);
    let wait = |film: &mut Film<_, _, _>, ms: u64| {
        now.fetch_add(ms, Ordering::Relaxed);
        film.go(&mut || true).expect("it goes on");
        film.progress().warning
    };
    // Slow, but it moves until it has ten pictures.
    assert_eq!(wait(&mut film, 60_000), None);
    assert_eq!(film.progress().pictures, 10);
    for _ in 0..299 {
        assert_eq!(wait(&mut film, 100), None);
    }
    let said = wait(&mut film, 100).expect("a word");
    assert!(said.contains("30 seconds"), "{said}");
    assert_eq!(film.progress().stage, Stage::Pictures);
    assert_eq!(got.borrow().stopped, 0);
}

/// After two minutes it is given up: it is stopped, once, and that is said in words. A disk may take longer, and so may whoever draws.
#[test]
fn a_stuck_encoder_is_given_up() {
    let s = settings();
    for (has_slow_disk, never_drawn) in [(false, false), (true, false), (false, true)] {
        let (mut encoder, got) = Moody::new(false, false);
        (encoder.most, encoder.has_slow_disk) = (10, has_slow_disk);
        let sound = Some(Beeper { clock: s.clock() });
        let pictures = Never(Painter::new(s.size), if never_drawn { 5 } else { u64::MAX });
        let film = Film::new(&s, pictures, sound, encoder, None);
        let now = Arc::new(AtomicU64::new(0));
        let clock = Arc::clone(&now);
        let time = move || Duration::from_secs(clock.load(Ordering::Relaxed));
        let mut film = film.expect("a film").with_time(time);
        let mut turn = || {
            now.fetch_add(1, Ordering::Relaxed);
            let mut left = 200;
            film.go(&mut || {
                left -= 1;
                left > 0
            })
        };
        // The first one moves.
        for second in 0..120 {
            assert!(turn().is_ok(), "after {second} seconds");
        }
        if has_slow_disk || never_drawn {
            assert!((0..1000).all(|_| turn().is_ok()));
            assert_eq!(got.borrow().stopped, 0);
            continue;
        }
        let e = turn().expect_err("it is given up");
        assert!(matches!(e, Error::Stuck), "{e:?}");
        assert!(e.to_string().contains("stood still for 2 minutes"), "{e}");
        assert_eq!(got.borrow().stopped, 1);
        assert!(matches!(turn(), Err(Error::Cancelled)));
        drop(film);
        assert_eq!(got.borrow().stopped, 1);
    }
}

/// Nobody has to wait for that: cancelling works while it is stuck.
#[test]
fn a_stuck_encoder_can_be_cancelled() {
    let s = settings();
    let (mut encoder, got) = Moody::new(false, false);
    encoder.most = 10;
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, Painter::new(s.size), sound, encoder, None);
    let mut film = film.expect("a film");
    for _ in 0..5 {
        film.go(&mut || true).expect("it goes on");
    }
    assert_eq!(film.progress().pictures, 10);
    film.cancel().cancel();
    assert!(matches!(film.go(&mut || true), Err(Error::Cancelled)));
    assert_eq!(got.borrow().stopped, 1);
}

/// One that only takes its time is left alone.
#[test]
fn an_encoder_that_works_is_not_stuck() {
    let s = settings();
    let (mut encoder, _) = Moody::new(false, false);
    (encoder.most, encoder.beats) = (10, true);
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, Painter::new(s.size), sound, encoder, None);
    let now = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&now);
    let time = move || Duration::from_secs(clock.load(Ordering::Relaxed));
    let mut film = film.expect("a film").with_time(time);
    for _ in 0..500 {
        now.fetch_add(1, Ordering::Relaxed);
        film.go(&mut || true).expect("it goes on");
        assert_eq!(film.progress().warning, None);
    }
}

/// A page in a hidden tab sleeps for minutes. That is not the encoder's fault.
#[test]
fn a_sleeping_page_is_no_stuck_encoder() {
    let s = settings();
    let (mut encoder, _) = Moody::new(false, false);
    encoder.most = 10;
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(&s, Painter::new(s.size), sound, encoder, None);
    let now = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&now);
    let time = move || Duration::from_secs(clock.load(Ordering::Relaxed));
    let mut film = film.expect("a film").with_time(time);
    for _ in 0..20 {
        now.fetch_add(60, Ordering::Relaxed);
        film.go(&mut || true).expect("it goes on");
        assert_eq!(film.progress().warning, None);
    }
}

/// Windows mixes pictures and sound and waits for whichever is behind. With few pictures a second the last sound comes long after the last picture:
/// it has to be told that there are no more.
#[test]
fn an_encoder_that_mixes_gets_to_the_end() {
    for rate in [1, 2, 60] {
        for steps in [30, 61, 200] {
            let s = Settings {
                rate: Ratio { num: rate, den: 1 },
                from_step: 0,
                to_step: steps,
                ..settings()
            };
            for most in [0.03, 0.1, 0.9] {
                let (mut encoder, got) = Moody::new(false, false);
                encoder.mixes = Some((s.clock(), most));
                let sound = Some(Beeper { clock: s.clock() });
                let film = Film::new(&s, Painter::new(s.size), sound, encoder, None);
                finish(&mut film.expect("a film"), u32::MAX);
                let got = got.borrow();
                assert_eq!(got.pictures.len() as u64, s.clock().pictures());
                assert_eq!(got.sound.len() as u64, s.clock().samples());
            }
        }
    }
}
