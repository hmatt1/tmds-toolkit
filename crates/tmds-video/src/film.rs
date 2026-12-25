//! Makes a film: draws picture after picture, takes the sound that belongs to them, and gives both to an encoder.
//!
//! It never waits. [`Film::go`] does what can be done now and returns, so it runs on a thread as well as between the frames of a page. How fast
//! the computer is changes when the film is done, and nothing in it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use web_time::{Duration, Instant};

use crate::Error;
use crate::clock::{Clock, Moment};
use crate::colour::{Pixels, to_nv12};
use crate::gpu::Reader;
use crate::settings::Settings;

/// A drawn picture.
pub enum Picture {
    /// Red, green, blue and a fourth byte for each pixel, from the top left, row by row.
    Rgba(Vec<u8>),
    /// On the GPU: `Rgba8Unorm`, with `TEXTURE_BINDING` and `COPY_SRC`. The same one can be drawn into again for the next picture.
    Texture(wgpu::Texture),
    /// Something for it is still being worked out. The same one is asked for again: in a browser nobody may wait.
    NotYet,
}

/// Whether the samples that were asked for are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filled {
    Yes,
    /// Something for them is still being worked out. The same ones are asked for again, and what is in `out` now does not count.
    NotYet,
}

/// Draws the film's pictures.
pub trait PictureSource {
    /// Draws picture `number`, which shows this moment of the race. They are asked for one after the other, from 0 on.
    ///
    /// **Draw the moment, not its step.** Pictures lie between the steps, in slow motion nearly all of them. Whoever draws only
    /// `at.step` shows one step twice about every six seconds at 60 pictures a second, and the race stutters: cars, camera and all that moves have to be moved on by
    /// `at.part / at.of` of the way to the next step.
    ///
    /// # Errors
    /// What went wrong, in words for the visitor. It ends the film.
    fn draw(&mut self, number: u64, at: Moment) -> Result<Picture, String>;
}

/// Makes the film's sound.
pub trait SoundSource {
    /// Fills `out` with the samples from number `first` on, left and right, from -1 to 1. They are asked for one after the other, from 0 on;
    /// [`Clock::sample`] and [`Clock::first_sample_of`] say which belong to which step.
    ///
    /// - **At the film's first moment sounds may already be playing**, such as the engine or a crash of the step before. Whoever makes the sound has
    ///   to lead up to it.
    /// - **It is asked for a little more than the steps of the film**, up to a picture's length ([`Clock::samples`]). `out` is silence at first, so whoever has
    ///   nothing left leaves it as it is.
    ///
    /// # Errors
    /// As for [`PictureSource::draw`].
    fn fill(&mut self, first: u64, out: &mut [[f32; 2]]) -> Result<Filled, String>;
}

/// Takes pictures and sound and makes a film of them. None of this waits.
pub trait Encoder {
    /// What comes out: a file's name, or a file in a browser.
    type Made;

    /// How it wants its pictures.
    fn pixels(&self) -> Pixels;
    /// Whether it can take a picture now.
    fn wants_picture(&self) -> bool;
    /// Whether it can take [`BLOCK`] samples now.
    fn wants_sound(&self) -> bool;
    /// # Errors
    /// The film cannot be made.
    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error>;
    /// The next samples: [`BLOCK`] of them, or fewer at the end.
    ///
    /// # Errors
    /// The film cannot be made.
    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error>;
    /// These were all pictures. There may still be sound to come, and the other way round: an encoder that mixes both waits for whichever is behind,
    /// so it has to know at once that nothing more will come of one.
    ///
    /// # Errors
    /// The film cannot be made.
    fn end_of_pictures(&mut self) -> Result<(), Error>;
    /// That was all the sound, or there is none.
    ///
    /// # Errors
    /// The film cannot be made.
    fn end_of_sound(&mut self) -> Result<(), Error>;
    /// Goes on with what it has. The film, when it is done.
    ///
    /// # Errors
    /// The film cannot be made.
    fn poll(&mut self) -> Result<Option<Self::Made>, Error>;
    /// Somebody has cancelled the film. Whether it can still be stopped: once a film is getting its name it is there, and it would be wrong to say that it is not.
    fn can_stop(&mut self) -> bool {
        true
    }
    /// Gives up, and removes everything it has written so far, if not at once.
    fn stop(&mut self);
    /// While the finished film is put together or read again: how many bytes of how many are done.
    fn saving(&self) -> Option<(u64, u64)> {
        None
    }
    /// Another number whenever it has done something. An encoder whose number stays the same for long is stuck.
    fn pulse(&self) -> u64 {
        0
    }
    /// Whether only the encoder itself can be what it waits for now, and no disk: that may take minutes. Only then a film gives up on it ([`GIVE_UP`]).
    fn is_encoding(&self) -> bool {
        true
    }
    /// For the visitor, while it goes on.
    fn warning(&self) -> Option<String> {
        None
    }
}

/// Samples of sound that are made at once.
pub const BLOCK: usize = 1024;

/// Ends a film from anywhere, also from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What is being done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Pictures are drawn and given to the encoder.
    Pictures,
    /// It has all of them, and works on the last ones.
    Encoding,
    /// The film is put together, or read once more.
    Saving { bytes: u64, of: u64 },
}

/// How far a film is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub stage: Stage,
    /// Pictures the encoder has.
    pub pictures: u64,
    pub of: u64,
    /// For the visitor. The film goes on all the same.
    pub warning: Option<String>,
}

/// After this time without anything done it is said that something may be stuck.
pub const QUIET: Duration = Duration::from_secs(30);
/// After this time an encoder that has not moved never will: nobody has to sit before it, and it is given up ([`Error::Stuck`]).
pub const GIVE_UP: Duration = Duration::from_secs(120);
/// A turn counts for this long at most: a page that sleeps in a hidden tab is no encoder that is stuck.
const LONGEST_TURN: Duration = Duration::from_secs(1);

/// Notices that nothing has been done for a while.
#[derive(Default)]
struct Watch {
    last: Option<Duration>,
    done: [u64; 6],
    quiet: Duration,
}

/// What a film waits for, to say it if that takes long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    Encoder,
    /// Whoever draws or makes the sound says again and again that it is not there yet.
    Source,
    Disk,
}

impl Watch {
    /// `done`: numbers of which one changes with everything that is done.
    fn look(&mut self, now: Duration, done: [u64; 6]) {
        let since = self.last.map_or(Duration::ZERO, |l| now.saturating_sub(l));
        self.last = Some(now);
        if self.done == done {
            self.quiet += since.min(LONGEST_TURN);
        } else {
            self.done = done;
            self.quiet = Duration::ZERO;
        }
    }
}

/// What tells the time.
type Time = Box<dyn Fn() -> Duration + Send>;

/// What a turn came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Turn<T> {
    /// The time was up. There is more to do at once.
    Working,
    /// The GPU or the encoder is busy. Come back a little later.
    Waiting,
    Done(T),
}

/// See the module's text.
pub struct Film<P, S, E: Encoder> {
    clock: Clock,
    size: (u32, u32),
    pictures: P,
    sound: Option<S>,
    encoder: E,
    gpu: Option<(wgpu::Device, wgpu::Queue)>,
    reader: Option<Reader>,
    /// A picture that did not come from the GPU, ready for the encoder.
    held: Option<(u64, Vec<u8>)>,
    drawn: u64,
    given: u64,
    heard: u64,
    /// How often a source has said that it is not there yet.
    not_yet: u64,
    waits_for: For,
    /// The encoder knows that all pictures, all of the sound were there.
    ended: [bool; 2],
    over: bool,
    cancel: Cancel,
    time: Time,
    watch: Watch,
    /// What the encoder has said last about saving.
    saving: Option<(u64, u64)>,
}

impl<P: PictureSource, S: SoundSource, E: Encoder> Film<P, S, E> {
    /// `gpu`: where the textures of the pictures are, if they are textures. Without `sound`, or if the settings want none, the film is silent;
    /// the encoder has to have been opened with the same settings.
    ///
    /// # Errors
    /// [`Error::Invalid`] for settings that no encoder of this kind can take.
    pub fn new(
        settings: &Settings,
        pictures: P,
        sound: Option<S>,
        encoder: E,
        gpu: Option<(wgpu::Device, wgpu::Queue)>,
    ) -> Result<Self, Error> {
        match encoder.pixels() {
            Pixels::Nv12 => settings.check()?,
            Pixels::Rgba => settings.check_pictures()?,
        }
        if settings.sound && sound.is_none() {
            return Err(Error::Source("its sound is missing".into()));
        }
        Ok(Self {
            clock: settings.clock(),
            size: settings.size,
            pictures,
            sound: sound.filter(|_| settings.sound),
            encoder,
            gpu,
            reader: None,
            held: None,
            drawn: 0,
            given: 0,
            heard: 0,
            not_yet: 0,
            waits_for: For::Encoder,
            ended: [false; 2],
            over: false,
            cancel: Cancel::default(),
            time: {
                let start = Instant::now();
                Box::new(move || start.elapsed())
            },
            watch: Watch::default(),
            saving: None,
        })
    }

    /// Another clock on the wall, for tests. It is only used to notice an encoder that is stuck.
    #[must_use]
    pub fn with_time(mut self, time: impl Fn() -> Duration + Send + 'static) -> Self {
        self.time = Box::new(time);
        self
    }

    /// To end it from elsewhere.
    #[must_use]
    pub fn cancel(&self) -> Cancel {
        self.cancel.clone()
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        let quiet = self.quiet();
        let stuck = (quiet >= QUIET).then(|| {
            let s = quiet.as_secs();
            let what = match self.waits_for {
                For::Encoder => "The video encoder has not moved",
                For::Source => "The next picture or its sound has not been ready",
                For::Disk => "The disk has taken nothing",
            };
            format!("{what} for {s} seconds. You can wait or cancel.")
        });
        Progress {
            stage: match self.saving {
                Some((bytes, of)) => Stage::Saving { bytes, of },
                None if self.given == self.clock.pictures() => Stage::Encoding,
                None => Stage::Pictures,
            },
            pictures: self.given,
            of: self.clock.pictures(),
            warning: stuck.or_else(|| self.encoder.warning()),
        }
    }

    /// For how long nothing has been done.
    #[must_use]
    pub fn quiet(&self) -> Duration {
        self.watch.quiet
    }

    /// Goes on for as long as `more` says so and there is something to do.
    ///
    /// # Errors
    /// Why there will be no film, also because the encoder is stuck. Nothing of it is left behind, and every further call says [`Error::Cancelled`].
    pub fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<E::Made>, Error> {
        if self.over {
            return Err(Error::Cancelled);
        }
        let not_yet = self.not_yet;
        let mut turn = self.turn(more);
        self.saving = match &turn {
            // The last piece and the end come at once.
            Ok(Turn::Done(_)) => (self.encoder.saving().or(self.saving)).map(|(_, of)| (of, of)),
            _ => self.encoder.saving(),
        };
        let saved = self.saving.map_or(0, |s| s.0);
        self.waits_for = match self.saving {
            Some(_) => For::Disk,
            None if self.not_yet > not_yet => For::Source,
            None => For::Encoder,
        };
        let done = [
            // Not how often it was not there yet: whoever draws may be stuck as well.
            self.drawn,
            self.given,
            self.heard,
            self.ended.iter().map(|e| u64::from(*e)).sum(),
            saved,
            self.encoder.pulse(),
        ];
        self.watch.look((self.time)(), done);
        let is_stuck = self.quiet() >= GIVE_UP && self.waits_for == For::Encoder;
        if is_stuck && matches!(turn, Ok(Turn::Waiting)) && self.encoder.is_encoding() {
            turn = Err(Error::Stuck);
        }
        match &turn {
            Ok(Turn::Done(_)) => self.over = true,
            Ok(_) => {}
            Err(_) => {
                self.over = true;
                self.reader = None;
                self.encoder.stop();
            }
        }
        turn
    }

    fn turn(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<E::Made>, Error> {
        loop {
            if self.cancel.is_cancelled() && self.encoder.can_stop() {
                return Err(Error::Cancelled);
            }
            let not_yet = self.not_yet;
            // Each of them, or one that is always ready would keep the others from their turn.
            let sound = self.next_sound()?;
            let given = self.give_picture()?;
            let drawn = self.draw_picture()?;
            if !self.ended[0] && self.given == self.clock.pictures() {
                self.ended[0] = true;
                self.encoder.end_of_pictures()?;
            }
            let silent = self.sound.is_none() || self.heard == self.clock.samples();
            if !self.ended[1] && silent {
                self.ended[1] = true;
                self.encoder.end_of_sound()?;
            }
            if let Some(made) = self.encoder.poll()? {
                if self.ended != [true; 2] {
                    return Err(Error::Encoder("it stopped too early".into()));
                }
                return Ok(Turn::Done(made));
            }
            if !(sound || given || drawn || self.not_yet > not_yet) {
                return Ok(Turn::Waiting);
            }
            if !more() {
                return Ok(Turn::Working);
            }
        }
    }

    fn next_sound(&mut self) -> Result<bool, Error> {
        let left = self.clock.samples() - self.heard;
        let Some(sound) = self.sound.as_mut().filter(|_| left > 0) else {
            return Ok(false);
        };
        if !self.encoder.wants_sound() {
            return Ok(false);
        }
        let mut block = [[0.0; 2]; BLOCK];
        let block = &mut block[..left.min(BLOCK as u64) as usize];
        if sound.fill(self.heard, block).map_err(Error::Source)? == Filled::NotYet {
            self.not_yet += 1;
            return Ok(false);
        }
        self.encoder.sound(block)?;
        self.heard += block.len() as u64;
        Ok(true)
    }

    fn give_picture(&mut self) -> Result<bool, Error> {
        if !self.encoder.wants_picture() {
            return Ok(false);
        }
        let encoder = &mut self.encoder;
        // Those on the GPU are older than the one that is held.
        let mut given = false;
        if let Some(r) = &mut self.reader {
            given = r.next(|n, pixels| encoder.picture(n, pixels))?;
            if !given && !r.is_empty() {
                return Ok(false);
            }
        }
        if !given && let Some((n, pixels)) = self.held.take() {
            encoder.picture(n, &pixels)?;
            given = true;
        }
        self.given += u64::from(given);
        Ok(given)
    }

    fn draw_picture(&mut self) -> Result<bool, Error> {
        let room = self.reader.as_ref().is_none_or(Reader::has_room);
        if self.held.is_some() || !room || self.drawn == self.clock.pictures() {
            return Ok(false);
        }
        let n = self.drawn;
        let drawn = self.pictures.draw(n, self.clock.picture(n));
        match drawn.map_err(Error::Source)? {
            Picture::NotYet => {
                self.not_yet += 1;
                return Ok(false);
            }
            Picture::Rgba(rgba) => {
                let pixels = self.encoder.pixels();
                let mut out = Vec::new();
                let fits = match pixels {
                    Pixels::Nv12 => to_nv12(self.size, &rgba, &mut out),
                    Pixels::Rgba => {
                        out = rgba;
                        out.len() == pixels.bytes(self.size)
                    }
                };
                if !fits {
                    let what = "the picture has another size than the video";
                    return Err(Error::Source(what.into()));
                }
                self.held = Some((n, out));
            }
            Picture::Texture(t) => {
                let Some((device, queue)) = &self.gpu else {
                    let what = "nobody has said which graphics card its pictures are on";
                    return Err(Error::Source(what.into()));
                };
                let new = || Reader::new(device, queue, self.size, self.encoder.pixels());
                self.reader.get_or_insert_with(new).send(n, &t)?;
            }
        }
        self.drawn += 1;
        Ok(true)
    }

    /// Goes on until the film is done. For a thread that has nothing else to do.
    ///
    /// # Errors
    /// As [`Film::go`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run(&mut self) -> Result<E::Made, Error> {
        loop {
            match self.go(&mut || true)? {
                Turn::Done(made) => return Ok(made),
                Turn::Working => {}
                Turn::Waiting => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }
}

impl<P, S, E: Encoder> Drop for Film<P, S, E> {
    /// A film that nobody wants any more leaves nothing behind.
    fn drop(&mut self) {
        if !self.over {
            self.encoder.stop();
        }
    }
}
