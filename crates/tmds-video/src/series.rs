//! Where there is no encoder: every picture as a numbered PNG, and the sound as a WAV file. Any program that cuts films takes them.

use crate::clock::SAMPLE_RATE;
use crate::{Encoder, Error, Pixels, Settings};

/// Where the files go.
pub trait Shelf {
    /// What there is in the end.
    type Made;
    /// # Errors
    /// It cannot be written.
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), Error>;
    /// # Errors
    /// It cannot be written.
    fn finish(&mut self) -> Result<Self::Made, Error>;
    /// Removes what was put.
    fn remove(&mut self);
}

/// See the module's text.
pub struct Series<S> {
    size: (u32, u32),
    shelf: S,
    /// The samples so far: 11 MB a minute.
    sound: Option<Vec<u8>>,
    ended: bool,
}

impl<S: Shelf> Series<S> {
    pub fn new(settings: &Settings, shelf: S) -> Self {
        Self {
            size: settings.size,
            shelf,
            sound: settings.sound.then(Vec::new),
            ended: false,
        }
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
        self.shelf.put(&name, &png(self.size, pixels))
    }

    fn sound(&mut self, samples: &[[f32; 2]]) -> Result<(), Error> {
        let whole = |v: &f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        if let Some(s) = &mut self.sound {
            let all = samples.as_flattened().iter();
            s.extend(all.flat_map(|v| whole(v).to_le_bytes()));
        }
        Ok(())
    }

    fn end(&mut self) -> Result<(), Error> {
        self.ended = true;
        if let Some(s) = self.sound.take() {
            let head = wav_head(s.len())
                .ok_or_else(|| Error::Encoder("the sound is too long for one file".into()))?;
            self.shelf.put("sound.wav", &[&head[..], &s].concat())?;
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<S::Made>, Error> {
        self.ended.then(|| self.shelf.finish()).transpose()
    }

    fn stop(&mut self) {
        self.sound = None;
        self.shelf.remove();
    }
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
}

#[cfg(not(target_arch = "wasm32"))]
impl Folder {
    /// Makes the folder.
    ///
    /// # Errors
    /// It cannot be made, or is there already: nobody wants thousands of pictures among their files.
    pub fn new(path: &std::path::Path) -> Result<Self, Error> {
        std::fs::create_dir(path)?;
        Ok(Self {
            path: path.to_owned(),
            made: Vec::new(),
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

    fn finish(&mut self) -> Result<Self::Made, Error> {
        Ok(self.path.clone())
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
                "the pictures are more than 4 GB together. Choose a shorter film or a smaller size"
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
