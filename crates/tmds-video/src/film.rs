//! Makes a film: draws picture after picture, takes the sound that belongs to them, and gives both to an encoder.
//!
//! It never waits. [`Film::go`] does what can be done now and returns, so it runs on a thread as well as between the frames of a page. How fast
//! the computer is changes when the film is done, and nothing in it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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
}

/// Draws the film's pictures.
pub trait PictureSource {
    /// Draws picture `number`, which shows this moment of the race. They are asked for one after the other, from 0 on.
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
    /// # Errors
    /// As for [`PictureSource::draw`].
    fn fill(&mut self, first: u64, out: &mut [[f32; 2]]) -> Result<(), String>;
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
    /// That was all.
    ///
    /// # Errors
    /// The film cannot be made.
    fn end(&mut self) -> Result<(), Error>;
    /// Goes on with what it has. The film, when it is done.
    ///
    /// # Errors
    /// The film cannot be made.
    fn poll(&mut self) -> Result<Option<Self::Made>, Error>;
    /// Gives up, and removes everything it has written so far.
    fn stop(&mut self);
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

/// How far a film is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Pictures the encoder has.
    pub pictures: u64,
    pub of: u64,
}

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
    ended: bool,
    over: bool,
    cancel: Cancel,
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
            return Err(Error::Source("the film's sound is missing".into()));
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
            ended: false,
            over: false,
            cancel: Cancel::default(),
        })
    }

    /// To end it from elsewhere.
    #[must_use]
    pub fn cancel(&self) -> Cancel {
        self.cancel.clone()
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        Progress {
            pictures: self.given,
            of: self.clock.pictures(),
        }
    }

    /// Goes on for as long as `more` says so and there is something to do.
    ///
    /// # Errors
    /// Why there will be no film. Nothing of it is left behind, and every further call says [`Error::Cancelled`].
    pub fn go(&mut self, more: &mut dyn FnMut() -> bool) -> Result<Turn<E::Made>, Error> {
        if self.over {
            return Err(Error::Cancelled);
        }
        let turn = self.turn(more);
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
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            // Each of them, or one that is always ready would keep the others from their turn.
            let sound = self.next_sound()?;
            let given = self.give_picture()?;
            let drawn = self.draw_picture()?;
            let all = self.clock.pictures();
            let silent = self.sound.is_none() || self.heard == self.clock.samples();
            if !self.ended && self.given == all && silent {
                self.ended = true;
                self.encoder.end()?;
            }
            if let Some(made) = self.encoder.poll()? {
                if !self.ended {
                    return Err(Error::Encoder("it stopped too early".into()));
                }
                return Ok(Turn::Done(made));
            }
            if !(sound || given || drawn) {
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
        sound.fill(self.heard, block).map_err(Error::Source)?;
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
                    let what = "the picture has another size than the film";
                    return Err(Error::Source(what.into()));
                }
                self.held = Some((n, out));
            }
            Picture::Texture(t) => {
                let Some((device, queue)) = &self.gpu else {
                    let what = "the film was not told which GPU its pictures are on";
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
