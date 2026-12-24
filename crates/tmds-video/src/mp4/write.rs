//! Writes the index of an .mp4 (ISO/IEC 14496-12, -14 and -15).
//!
//! The index holds no pictures. Whoever encodes keeps those in the order in which they were told to [`Index`], and writes them behind
//! [`Index::head`]. So a long film is never in memory as a whole.

use crate::Error;
use crate::clock::{Ratio, SAMPLE_RATE};

/// Samples of sound in a packet of AAC.
pub const PACKET: u32 = 1024;
/// The unit of the whole film's length, in parts of a second.
const MOVIE: u32 = SAMPLE_RATE;

#[derive(Clone, Copy, Debug)]
struct Picture {
    bytes: u32,
    /// Can be shown without any other. Players jump to these.
    key: bool,
    /// When it is shown, in any unit and from any beginning.
    time: i64,
}

#[derive(Clone, Copy, Debug)]
struct Run {
    sound: bool,
    count: u32,
    /// From the beginning of the data.
    at: u64,
}

/// See the module's text.
#[derive(Clone, Debug)]
pub struct Index {
    size: (u32, u32),
    rate: Ratio,
    pictures: Vec<Picture>,
    packets: Vec<u32>,
    runs: Vec<Run>,
    /// Bytes of data so far.
    data: u64,
    /// The encoder's description of its pictures (`avcC`).
    pub avc: Vec<u8>,
    /// The encoder's description of its sound (`AudioSpecificConfig`). Empty: there is no sound.
    pub aac: Vec<u8>,
    /// Samples at the beginning of the sound that are not part of the film. Every encoder of AAC adds some.
    pub delay: u32,
    /// Samples of the film.
    pub samples: u64,
}

/// A run is at most this many pictures or packets, so that sound and pictures of one moment lie near each other.
const LONGEST_RUN: u32 = 30;

impl Index {
    #[must_use]
    pub fn new(size: (u32, u32), rate: Ratio) -> Self {
        Self {
            size,
            rate,
            pictures: Vec::new(),
            packets: Vec::new(),
            runs: Vec::new(),
            data: 0,
            avc: Vec::new(),
            aac: Vec::new(),
            delay: 0,
            samples: 0,
        }
    }

    fn add(&mut self, sound: bool, bytes: u32) {
        match self.runs.last_mut() {
            Some(r) if r.sound == sound && r.count < LONGEST_RUN => r.count += 1,
            _ => self.runs.push(Run {
                sound,
                count: 1,
                at: self.data,
            }),
        }
        self.data += u64::from(bytes);
    }

    /// The next bytes of the data are a picture that is shown at `time`. Encoders may give a later picture first, when others are described by it. Only
    /// the order of the times counts: some encoders move all of them by a picture.
    pub fn picture(&mut self, bytes: u32, key: bool, time: i64) {
        self.add(false, bytes);
        self.pictures.push(Picture { bytes, key, time });
    }

    /// The next bytes of the data are the next packet of sound.
    pub fn packet(&mut self, bytes: u32) {
        self.add(true, bytes);
        self.packets.push(bytes);
    }

    #[must_use]
    pub fn pictures(&self) -> usize {
        self.pictures.len()
    }

    /// Everything that comes before the data.
    ///
    /// # Errors
    /// A picture is there twice, there is none, or the encoder never described them. Whether all have come is for the caller to see.
    pub fn head(&self) -> Result<Vec<u8>, Error> {
        let wrong = |what: &str| Err(Error::Encoder(what.into()));
        if self.pictures.is_empty() || self.avc.is_empty() {
            return wrong("it gave no pictures");
        }
        // Which picture of the film each of them is.
        let mut order: Vec<usize> = (0..self.pictures.len()).collect();
        order.sort_by_key(|i| self.pictures[*i].time);
        let same = |w: &[usize]| self.pictures[w[0]].time == self.pictures[w[1]].time;
        if order.windows(2).any(same) {
            return wrong("a picture is there twice");
        }
        let mut numbers = vec![0; order.len()];
        for (number, i) in (0..).zip(order) {
            numbers[i] = number;
        }
        if !self.pictures[0].key {
            return wrong("it does not begin with a whole picture");
        }
        if self.packets.is_empty() != self.aac.is_empty() {
            return wrong("it gave sound without saying what it is, or none");
        }
        let there = self.packets.len() as u64 * u64::from(PACKET);
        if !self.packets.is_empty() && there < self.samples + u64::from(self.delay) {
            return wrong("the end of the sound is missing");
        }
        // How long the index is does not depend on the places in it, only on how wide they are written.
        let wide = self.data > u64::from(u32::MAX) - (64 << 20);
        let before = self.boxes(&numbers, 0, wide).len() as u64;
        Ok(self.boxes(&numbers, before, wide))
    }

    fn boxes(&self, numbers: &[u32], start: u64, wide: bool) -> Vec<u8> {
        let mut o = Out(Vec::new());
        o.boxed(b"ftyp", |o| {
            o.raw(b"isom");
            o.u32(512);
            o.raw(b"isomiso2avc1mp41");
        });
        o.boxed(b"moov", |o| {
            let video = self.film_time();
            let length = if self.packets.is_empty() {
                video
            } else {
                video.max(self.samples)
            };
            let v = version(&[length]);
            o.full(b"mvhd", v, 0, |o| {
                o.times(v);
                o.u32(MOVIE);
                o.long(v, length);
                o.u32(0x1_0000); // ordinary speed
                o.u16(0x100); // full volume
                o.zeros(10);
                o.matrix();
                o.zeros(24);
                o.u32(if self.packets.is_empty() { 2 } else { 3 }); // the next free number
            });
            self.video(o, numbers, start, wide);
            if !self.packets.is_empty() {
                self.sound(o, start, wide);
            }
        });
        // The data follows; only its length is written here.
        if wide {
            o.u32(1);
            o.raw(b"mdat");
            o.u64(self.data + 16);
        } else {
            o.u32(self.data as u32 + 8);
            o.raw(b"mdat");
        }
        o.0
    }

    /// The length of the pictures in [`MOVIE`]'s unit, to the nearest.
    fn film_time(&self) -> u64 {
        let all = self.pictures.len() as u128 * u128::from(self.rate.den) * u128::from(MOVIE);
        let num = u128::from(self.rate.num);
        ((2 * all + num) / (2 * num)) as u64
    }

    /// The unit of the pictures' times, and how many of them a picture lasts: whole numbers, so every picture is on its exact time. Some
    /// programs round to thousandths if the unit is a coarse one.
    fn unit(&self) -> (u32, u32) {
        let k = 10_000_u32.div_ceil(self.rate.num);
        (self.rate.num * k, self.rate.den * k)
    }

    fn video(&self, o: &mut Out, numbers: &[u32], start: u64, wide: bool) {
        let (w, h) = self.size;
        let (unit, lasts) = self.unit();
        // Pictures are decoded one per tick, and shown when it is their turn. If one is needed before its turn, all are shown later by as
        // much, and the edit list says that the film begins there.
        let ahead = |(i, n): (usize, &u32)| i as i64 - i64::from(*n);
        let late = numbers.iter().enumerate().map(ahead).max();
        let late = late.unwrap_or(0).max(0);
        o.boxed(b"trak", |o| {
            o.track(1, self.film_time(), 0, (w, h));
            o.edit(self.film_time(), late as u64 * u64::from(lasts));
            o.boxed(b"mdia", |o| {
                o.media(
                    unit,
                    self.pictures.len() as u64 * u64::from(lasts),
                    b"vide",
                    b"Video\0",
                );
                o.boxed(b"minf", |o| {
                    o.full(b"vmhd", 0, 1, |o| o.zeros(8));
                    o.data_here();
                    o.boxed(b"stbl", |o| {
                        o.full(b"stsd", 0, 0, |o| {
                            o.u32(1);
                            o.boxed(b"avc1", |o| self.avc1(o));
                        });
                        o.full(b"stts", 0, 0, |o| {
                            o.u32(1);
                            o.u32(self.pictures.len() as u32);
                            o.u32(lasts);
                        });
                        let later = |i: usize, n: u32| {
                            ((i64::from(n) - i as i64 + late) * i64::from(lasts)) as u32
                        };
                        let mut waits: Vec<(u32, u32)> = Vec::new();
                        for (i, n) in numbers.iter().enumerate() {
                            let wait = later(i, *n);
                            match waits.last_mut() {
                                Some(l) if l.1 == wait => l.0 += 1,
                                _ => waits.push((1, wait)),
                            }
                        }
                        if waits.iter().any(|w| w.1 != 0) {
                            o.full(b"ctts", 0, 0, |o| {
                                o.u32(waits.len() as u32);
                                for (count, wait) in &waits {
                                    o.u32(*count);
                                    o.u32(*wait);
                                }
                            });
                        }
                        let keys = (1u32..).zip(&self.pictures).filter(|(_, p)| p.key);
                        let keys: Vec<u32> = keys.map(|(i, _)| i).collect();
                        o.full(b"stss", 0, 0, |o| o.list(&keys));
                        let sizes: Vec<u32> = self.pictures.iter().map(|p| p.bytes).collect();
                        self.places(o, false, &sizes, start, wide);
                    });
                });
            });
        });
    }

    fn avc1(&self, o: &mut Out) {
        o.zeros(6);
        o.u16(1); // where the data is: here
        o.zeros(16);
        o.u16(self.size.0 as u16);
        o.u16(self.size.1 as u16);
        o.u32(0x48_0000); // 72 dots an inch, which nobody looks at
        o.u32(0x48_0000);
        o.zeros(4);
        o.u16(1); // one picture in each
        o.zeros(32);
        o.u16(24); // without transparency
        o.u16(0xffff);
        o.boxed(b"avcC", |o| o.raw(&self.avc));
        // `colour.rs`: the primaries and the factors of BT.709, brightness as on screens (sRGB), 16 to 235.
        o.boxed(b"colr", |o| {
            o.raw(b"nclx");
            for v in crate::avc::COLOURS {
                o.u16(v.into());
            }
            o.raw(&[0]);
        });
    }

    fn sound(&self, o: &mut Out, start: u64, wide: bool) {
        o.boxed(b"trak", |o| {
            o.track(2, self.samples, 0x100, (0, 0));
            o.edit(self.samples, self.delay.into());
            o.boxed(b"mdia", |o| {
                let all = self.packets.len() as u64 * u64::from(PACKET);
                o.media(SAMPLE_RATE, all, b"soun", b"Sound\0");
                o.boxed(b"minf", |o| {
                    o.full(b"smhd", 0, 0, |o| o.zeros(4));
                    o.data_here();
                    o.boxed(b"stbl", |o| {
                        o.full(b"stsd", 0, 0, |o| {
                            o.u32(1);
                            o.boxed(b"mp4a", |o| self.mp4a(o));
                        });
                        o.full(b"stts", 0, 0, |o| {
                            o.u32(1);
                            o.u32(self.packets.len() as u32);
                            o.u32(PACKET);
                        });
                        self.places(o, true, &self.packets, start, wide);
                    });
                });
            });
        });
    }

    fn mp4a(&self, o: &mut Out) {
        o.zeros(6);
        o.u16(1);
        o.zeros(8);
        o.u16(2); // channels
        o.u16(16); // bits of a sample, before it was encoded
        o.zeros(4);
        o.u32(SAMPLE_RATE << 16);
        // How long each part is fits into a byte: the encoder's description has 2 to 5 bytes.
        let aac = &self.aac[..self.aac.len().min(64)];
        let n = aac.len() as u8;
        o.full(b"esds", 0, 0, |o| {
            o.raw(&[3, 23 + n, 0, 0, 0]);
            o.raw(&[4, 15 + n, 0x40, 0x15, 0, 0, 0]);
            o.u32(crate::settings::SOUND_BITS); // at most
            o.u32(crate::settings::SOUND_BITS); // on average
            o.raw(&[5, n]);
            o.raw(aac);
            o.raw(&[6, 1, 2]);
        });
    }

    /// How many are in each run, how big each is, and where the runs are.
    fn places(&self, o: &mut Out, sound: bool, sizes: &[u32], start: u64, wide: bool) {
        let runs: Vec<&Run> = self.runs.iter().filter(|r| r.sound == sound).collect();
        let mut counts: Vec<(u32, u32)> = Vec::new();
        for (i, r) in (1u32..).zip(&runs) {
            if counts.last().is_none_or(|c| c.1 != r.count) {
                counts.push((i, r.count));
            }
        }
        o.full(b"stsc", 0, 0, |o| {
            o.u32(counts.len() as u32);
            for (first, count) in counts {
                o.u32(first);
                o.u32(count);
                o.u32(1);
            }
        });
        o.full(b"stsz", 0, 0, |o| {
            o.u32(0);
            o.list(sizes);
        });
        o.full(if wide { b"co64" } else { b"stco" }, 0, 0, |o| {
            o.u32(runs.len() as u32);
            for r in runs {
                if wide {
                    o.u64(start + r.at);
                } else {
                    o.u32((start + r.at) as u32);
                }
            }
        });
    }
}

/// Boxes with times are there with short numbers (0) and with long ones (1). The short form is what nearly every program writes, and so what every player has met.
fn version(times: &[u64]) -> u8 {
    // The highest bit is a sign in some boxes, and all bits together say "not known".
    u8::from(times.iter().any(|t| *t > i32::MAX as u64))
}

/// Bytes of boxes. Numbers have their highest byte first.
struct Out(Vec<u8>);

impl Out {
    fn raw(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }

    fn zeros(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0);
    }

    fn u16(&mut self, v: u16) {
        self.raw(&v.to_be_bytes());
    }

    fn u32(&mut self, v: u32) {
        self.raw(&v.to_be_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.raw(&v.to_be_bytes());
    }

    /// A time in a box of this [`version`].
    fn long(&mut self, version: u8, v: u64) {
        match version {
            0 => self.u32(v as u32),
            _ => self.u64(v),
        }
    }

    fn list(&mut self, all: &[u32]) {
        self.u32(all.len() as u32);
        all.iter().for_each(|v| self.u32(*v));
    }

    fn boxed(&mut self, name: &[u8; 4], inside: impl FnOnce(&mut Self)) {
        let at = self.0.len();
        self.u32(0);
        self.raw(name);
        inside(self);
        let bytes = (self.0.len() - at) as u32;
        self.0[at..at + 4].copy_from_slice(&bytes.to_be_bytes());
    }

    fn full(&mut self, name: &[u8; 4], version: u8, flags: u32, inside: impl FnOnce(&mut Self)) {
        self.boxed(name, |o| {
            o.u32(u32::from(version) << 24 | flags);
            inside(o);
        });
    }

    /// When it was made and changed: not said, as nobody asked for it.
    fn times(&mut self, version: u8) {
        self.zeros(if version == 0 { 8 } else { 16 });
    }

    /// Neither turned nor stretched.
    fn matrix(&mut self) {
        for v in [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000] {
            self.u32(v);
        }
    }

    fn track(&mut self, number: u32, length: u64, volume: u16, (w, h): (u32, u32)) {
        // 3: it is switched on, and part of the film.
        let v = version(&[length]);
        self.full(b"tkhd", v, 3, |o| {
            o.times(v);
            o.u32(number);
            o.zeros(4);
            o.long(v, length);
            o.zeros(12);
            o.u16(volume);
            o.zeros(2);
            o.matrix();
            o.u32(w << 16);
            o.u32(h << 16);
        });
    }

    /// The film shows `length` of this track, from `begin` in its own time.
    fn edit(&mut self, length: u64, begin: u64) {
        self.boxed(b"edts", |o| {
            let v = version(&[length, begin]);
            o.full(b"elst", v, 0, |o| {
                o.u32(1);
                o.long(v, length);
                o.long(v, begin);
                o.u32(0x1_0000);
            });
        });
    }

    fn media(&mut self, unit: u32, length: u64, kind: &[u8; 4], name: &[u8]) {
        let v = version(&[length]);
        self.full(b"mdhd", v, 0, |o| {
            o.times(v);
            o.u32(unit);
            o.long(v, length);
            o.u16(0x55c4); // no language
            o.zeros(2);
        });
        self.full(b"hdlr", 0, 0, |o| {
            o.zeros(4);
            o.raw(kind);
            o.zeros(12);
            o.raw(name);
        });
    }

    /// The data is in this file.
    fn data_here(&mut self) {
        self.boxed(b"dinf", |o| {
            o.full(b"dref", 0, 0, |o| {
                o.u32(1);
                o.full(b"url ", 0, 1, |_| {});
            });
        });
    }
}
