//! Where there is no encoder: every picture as a numbered PNG, and the sound as a WAV file. Any program that cuts films takes them.

use crate::clock::SAMPLE_RATE;
use crate::{BLOCK, Clock, Encoder, Error, Filled, Pixels, Settings, SoundSource, in_words};

/// Where the files go.
pub trait Shelf {
    /// What there is in the end.
    type Made;
    /// # Errors
    /// It cannot be written.
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error>;
    /// That was all. Asked again and again until it is ready.
    ///
    /// # Errors
    /// It cannot be written.
    fn finish(&mut self) -> Result<Option<Self::Made>, Error>;
    /// Removes what was put.
    fn remove(&mut self);
    /// The most bytes it can hold, as far as that is known.
    fn most(&self) -> u64 {
        u64::MAX
    }
    /// See [`Encoder::saving`].
    fn saving(&self) -> Option<(u64, u64)> {
        None
    }
}

/// How many pictures tell how big all of them get.
const FIRST: u64 = 5;

/// See the module's text.
pub struct Series<S> {
    size: (u32, u32),
    shelf: S,
    /// The samples so far: 11 MB a minute.
    sound: Option<Vec<u8>>,
    /// Whether all pictures and all of the sound are there.
    ended: [bool; 2],
    clock: Clock,
    /// Pictures so far, and their bytes.
    put: (u64, u64),
}

impl<S: Shelf> Series<S> {
    pub fn new(settings: &Settings, shelf: S) -> Self {
        Self {
            size: settings.size,
            shelf,
            sound: settings.sound.then(Vec::new),
            ended: [false; 2],
            clock: settings.clock(),
            put: (0, 0),
        }
    }

    /// About how many bytes there will be in the end, once a few pictures have told.
    #[must_use]
    pub fn about_bytes(&self) -> Option<u64> {
        let (pictures, bytes) = self.put;
        let sound = self.sound.as_ref().map_or(0, |_| 4 * self.clock.samples());
        let all = u128::from(bytes) * u128::from(self.clock.pictures());
        (pictures >= FIRST).then(|| (all / u128::from(pictures)) as u64 + sound)
    }
}

impl<S: Shelf> Encoder for Series<S> {
    type Made = S::Made;

    fn pixels(&self) -> Pixels {
        Pixels::Rgba
    }

    fn wants_picture(&self) -> bool {
        true
    }

    fn wants_sound(&self) -> bool {
        true
    }

    fn picture(&mut self, number: u64, pixels: &[u8]) -> Result<(), Error> {
        // Six digits are more than an hour at 240 a second, and programs sort by name.
        let name = format!("picture-{number:06}.png");
        let png = png(self.size, pixels);
        self.put.0 += 1;
        self.put.1 += png.len() as u64;
        self.shelf.put(&name, &png)
    }

    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
        if let Some(s) = &mut self.sound {
            add_whole(s, samples);
        }
        Ok(())
    }

    fn end_of_pictures(&mut self) -> Result<(), Error> {
        self.ended[0] = true;
        Ok(())
    }

    fn end_of_sound(&mut self) -> Result<(), Error> {
        self.ended[1] = true;
        if let Some(s) = self.sound.take() {
            self.shelf.put("sound.wav", &wav_file(&s)?)?;
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<S::Made>, Error> {
        if self.ended == [true; 2] {
            return self.shelf.finish();
        }
        Ok(None)
    }

    fn saving(&self) -> Option<(u64, u64)> {
        self.shelf.saving()
    }

    fn warning(&self) -> Option<String> {
        let most = self.shelf.most();
        let about = self.about_bytes().filter(|b| *b > most)?;
        Some(format!(
            "These pictures may come to about {}, and there is room for {}. Choose a shorter video or a smaller size, or it will stop before the end.",
            in_words(about),
            in_words(most)
        ))
    }

    fn stop(&mut self) {
        self.sound = None;
        self.shelf.remove();
    }
}

/// The film's sound alone, as a WAV file: to go beside a film that has to be silent.
pub struct Wav {
    /// How many samples there will be.
    of: u64,
    first: u64,
    samples: Vec<u8>,
}

impl Wav {
    #[must_use]
    pub fn new(clock: &Clock) -> Self {
        Self {
            of: clock.samples(),
            first: 0,
            samples: Vec::new(),
        }
    }

    /// Goes on for as long as `more` says so. The file, when it is done.
    ///
    /// # Errors
    /// What the source says, or it is longer than a WAV file can be (6 hours).
    pub fn go(
        &mut self,
        sound: &mut impl SoundSource,
        more: &mut dyn FnMut() -> bool,
    ) -> Result<Option<Vec<u8>>, Error> {
        while self.first < self.of {
            let mut block = [[0.0; 2]; BLOCK];
            let left = self.of - self.first;
            let block = &mut block[..left.min(BLOCK as u64) as usize];
            if sound.fill(self.first, block).map_err(Error::Source)? == Filled::Yes {
                add_whole(&mut self.samples, block);
                self.first += block.len() as u64;
            }
            if self.first < self.of && !more() {
                return Ok(None);
            }
        }
        wav_file(&self.samples).map(Some)
    }
}

/// Samples in 16 bits.
fn add_whole(to: &mut Vec<u8>, samples: &[[f32; 2]]) {
    let whole = |v: &f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
    let all = samples.as_flattened().iter();
    to.extend(all.flat_map(|v| whole(v).to_le_bytes()));
}

fn wav_file(samples: &[u8]) -> Result<Vec<u8>, Error> {
    let head = wav_head(samples.len());
    let head = head.ok_or_else(|| Error::Encoder("the sound is too long for one file".into()))?;
    Ok([&head[..], samples].concat())
}

/// What stands before 16-bit samples, left and right.
fn wav_head(bytes: usize) -> Option<Vec<u8>> {
    let bytes = u32::try_from(bytes).ok()?;
    let mut o = b"RIFF".to_vec();
    o.extend(bytes.checked_add(36)?.to_le_bytes());
    o.extend(b"WAVEfmt ");
    // PCM with two channels; bytes a second; 4 bytes for both samples, of 16 bits.
    for v in [16, 1 | 2 << 16, SAMPLE_RATE, SAMPLE_RATE * 4, 4 | 16 << 16] {
        o.extend(v.to_le_bytes());
    }
    o.extend(b"data");
    o.extend(bytes.to_le_bytes());
    Some(o)
}

/// A picture as PNG, without its fourth byte.
fn png((w, h): (u32, u32), rgba: &[u8]) -> Vec<u8> {
    let row = 3 * w as usize;
    let mut plain = Vec::with_capacity((row + 1) * h as usize);
    let mut above = vec![0_u8; row];
    let mut line = Vec::with_capacity(row);
    for pixels in rgba.chunks_exact(4 * w as usize) {
        line.clear();
        for p in pixels.as_chunks::<4>().0 {
            line.extend_from_slice(&p[..3]);
        }
        // Each byte less the one above it: mostly zeros, which pack well.
        plain.push(2);
        plain.extend(line.iter().zip(&above).map(|(a, b)| a.wrapping_sub(*b)));
        std::mem::swap(&mut above, &mut line);
    }
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], bytes: &[u8]| {
        o.extend((bytes.len() as u32).to_be_bytes());
        let from = o.len();
        o.extend(name);
        o.extend(bytes);
        let check = crc32fast::hash(&o[from..]);
        o.extend(check.to_be_bytes());
    };
    let mut head = [w.to_be_bytes(), h.to_be_bytes()].concat();
    head.extend([8, 2, 0, 0, 0]); // 8 bits each of red, green and blue
    chunk(b"IHDR", &head);
    chunk(b"sRGB", &[0]);
    chunk(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&plain, 3),
    );
    chunk(b"IEND", &[]);
    o
}

/// A folder of its own.
#[cfg(not(target_arch = "wasm32"))]
pub struct Folder {
    path: std::path::PathBuf,
    /// Only what we made is removed again.
    made: Vec<std::path::PathBuf>,
    /// The room on its disk when it was made, once somebody has found out.
    room: std::sync::Arc<std::sync::OnceLock<u64>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Folder {
    /// Makes the folder.
    ///
    /// # Errors
    /// It cannot be made, or is there already: nobody wants thousands of pictures among their files.
    pub fn new(path: &std::path::Path) -> Result<Self, Error> {
        std::fs::create_dir(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => crate::there_already(),
            _ => e.into(),
        })?;
        let room: std::sync::Arc<std::sync::OnceLock<u64>> = std::sync::Arc::default();
        #[cfg(windows)]
        {
            let (path, to) = (path.to_owned(), std::sync::Arc::clone(&room));
            // Without an answer it is tried.
            let _ = crate::beside::beside(move || {
                let path = crate::working::plain(std::path::absolute(path).ok()?);
                to.set(crate::working::free_room(&path)?).ok()
            });
        }
        Ok(Self {
            path: path.to_owned(),
            made: Vec::new(),
            room,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Shelf for Folder {
    type Made = std::path::PathBuf;

    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error> {
        let path = self.path.join(name);
        self.made.push(path.clone());
        Ok(std::fs::write(path, bytes)?)
    }

    fn finish(&mut self) -> Result<Option<Self::Made>, Error> {
        Ok(Some(self.path.clone()))
    }

    fn most(&self) -> u64 {
        self.room.get().copied().unwrap_or(u64::MAX)
    }

    fn remove(&mut self) {
        for f in self.made.drain(..) {
            let _ = std::fs::remove_file(f);
        }
        // Stays if somebody has put something into it.
        let _ = std::fs::remove_dir(&self.path);
    }
}

/// The words of a zip file around files that are put into it as they are: a browser cannot save a thousand files, but one.
#[derive(Default)]
pub struct Zip {
    at: u64,
    files: u16,
    directory: Vec<u8>,
}

impl Zip {
    /// What stands before this file.
    ///
    /// # Errors
    /// A zip of this simple kind holds 65 535 files and 4 GB.
    pub fn file(&mut self, name: &str, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let full = || {
            Error::Encoder(
                "the pictures are more than 4 GB together. Choose a shorter video or a smaller size"
                    .into(),
            )
        };
        let len = u32::try_from(bytes.len()).map_err(|_| full())?;
        let at = u32::try_from(self.at).map_err(|_| full())?;
        self.files = self.files.checked_add(1).ok_or_else(full)?;
        let mut fields = Vec::new();
        // Version 1.0, no marks, stored as it is, at midnight on 1 January 1980.
        for v in [10_u16, 0, 0, 0, 0x21] {
            fields.extend(v.to_le_bytes());
        }
        for v in [crc32fast::hash(bytes), len, len, name.len() as u32] {
            fields.extend(v.to_le_bytes());
        }
        let head = [&b"PK\x03\x04"[..], &fields, name.as_bytes()].concat();
        self.directory.extend(b"PK\x01\x02\x0a\x00");
        self.directory.extend(fields);
        self.directory.extend([0; 10]);
        self.directory.extend(at.to_le_bytes());
        self.directory.extend(name.as_bytes());
        self.at += head.len() as u64 + u64::from(len);
        if self.at + self.directory.len() as u64 > u64::from(u32::MAX) {
            return Err(full());
        }
        Ok(head)
    }

    /// What stands at the end.
    #[must_use]
    pub fn end(&self) -> Vec<u8> {
        let mut o = self.directory.clone();
        o.extend(b"PK\x05\x06\0\0\0\0");
        o.extend(self.files.to_le_bytes());
        o.extend(self.files.to_le_bytes());
        o.extend((self.directory.len() as u32).to_le_bytes());
        o.extend((self.at as u32).to_le_bytes());
        o.extend([0, 0]);
        o
    }
}
