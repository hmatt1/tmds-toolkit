//! The film's loop with a made-up encoder that takes things only when it feels like it.

#[path = "../examples/made_up/mod.rs"]
mod made_up;

use std::cell::RefCell;
use std::rc::Rc;

use made_up::{Beeper, Painter, paint};
use tmds_video::colour::to_nv12;
use tmds_video::{
    BLOCK, Encoder, Error, Film, Moment, Picture, PictureSource, Pixels, Quality, Ratio, Settings,
    Turn,
};

/// What it was given.
#[derive(Default, Debug, PartialEq)]
struct Got {
    pictures: Vec<(u64, Vec<u8>)>,
    sound: Vec<[f32; 2]>,
    ended: u32,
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
}

impl Moody {
    fn new(moody: bool, hasty: bool) -> (Self, Rc<RefCell<Got>>) {
        let got = Rc::new(RefCell::new(Got::default()));
        let new = Self {
            got: Rc::clone(&got),
            moody,
            looks: 0,
            hasty,
        };
        (new, got)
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
        self.yes()
    }

    fn wants_sound(&self) -> bool {
        self.yes()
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

    fn end(&mut self) -> Result<(), Error> {
        self.got.borrow_mut().ended += 1;
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Self::Made>, Error> {
        if self.hasty {
            return Ok(Some("nothing"));
        }
        self.looks += 1;
        let ended = self.got.borrow().ended > 0;
        Ok((ended && self.looks.is_multiple_of(5)).then_some("a film"))
    }

    fn stop(&mut self) {
        self.got.borrow_mut().stopped += 1;
    }
}

fn settings() -> Settings {
    Settings {
        size: (64, 64),
        rate: Ratio { num: 30, den: 1 },
        quality: Quality::Good,
        from_step: -10,
        to_step: 90,
        sound: true,
    }
}

type Made = Film<Painter, Beeper, Moody>;

fn film(s: &Settings, moody: bool) -> (Made, Rc<RefCell<Got>>) {
    let (encoder, got) = Moody::new(moody, false);
    let sound = Some(Beeper { clock: s.clock() });
    let film = Film::new(s, Painter { size: s.size }, sound, encoder, None);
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
        assert_eq!((got.ended, got.stopped), (1, 0));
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
    assert_eq!((got.borrow().stopped, got.borrow().ended), (1, 0));
    // Forgotten.
    let (f, got) = film(&settings(), false);
    drop(f);
    assert_eq!(got.borrow().stopped, 1);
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
    let mut f = Film::new(&s, Painter { size: s.size }, sound(), e, None).expect("a film");
    assert!(matches!(f.go(&mut || true), Err(Error::Encoder(_))));
    // Sound is wanted, and there is none.
    let (e, _) = Moody::new(false, false);
    let f = Film::new(&s, Painter { size: s.size }, None::<Beeper>, e, None);
    assert!(matches!(f, Err(Error::Source(_))));
    let size = (65, 64);
    let odd = Settings { size, ..s.clone() };
    let (e, _) = Moody::new(false, false);
    let f = Film::new(&odd, Painter { size }, sound(), e, None);
    assert!(matches!(f, Err(Error::Invalid { field: "size", .. })));
}
