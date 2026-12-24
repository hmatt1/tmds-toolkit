//! The notes of a piece of music (`SSEQ`), as a list of [`Event`]s (`docs/formats/sound.md` 5.1).
//!
//! Read are the commands that the game's four pieces use. Everything else is an error that says what it is.

use std::collections::BTreeMap;

use super::SoundError;
use crate::bytes;

/// Tracks a piece can have.
pub(super) const TRACKS: usize = 16;
/// Calls inside of calls that the game's driver remembers.
pub(super) const DEPTH: usize = 3;
/// The driver's fastest tempo.
const MAX_TEMPO: u16 = 1023;

/// One command. Places are numbers of events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Event {
    Note {
        key: u8,
        velocity: u8,
        /// In ticks, never 0.
        length: u32,
    },
    /// In ticks.
    Rest(u32),
    Instrument(u8),
    Open {
        track: u8,
        to: usize,
    },
    Jump(usize),
    Call(usize),
    Return,
    /// 64 is the middle.
    Pan(u8),
    Volume(u8),
    Bend(i8),
    /// In semitones.
    BendRange(u8),
    /// Whether a note is its own rest.
    NoteWait(bool),
    /// In beats per minute.
    Tempo(u16),
}

/// What a command that is not read does, for the message.
fn meaning(command: u8) -> &'static str {
    match command {
        0xA0 => "a value by chance",
        0xA1 | 0xB0..=0xBD | 0xD6 => "variables",
        0xA2 => "a condition",
        0xC2 => "the volume of the whole piece",
        0xC3 => "transposing",
        0xC6 => "priority",
        0xC8 => "ties",
        0xC9 | 0xCE | 0xCF => "portamento",
        0xCA..=0xCD | 0xE0 => "modulation",
        0xD0..=0xD3 => "an envelope",
        0xD4 | 0xFC => "a counted loop",
        0xD5 => "a second volume",
        0xD7 => "mute",
        0xE3 => "a sweep",
        0xFE => "a list of tracks in the middle of the notes",
        0xFF => "the end of a track; the game's music has none",
        _ => "not a command",
    }
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn bad(&self, reason: &'static str) -> SoundError {
        SoundError::Notes {
            offset: self.at,
            reason,
        }
    }

    fn byte(&mut self) -> Result<u8, SoundError> {
        let b = self.data.get(self.at).copied();
        let b = b.ok_or_else(|| self.bad("the notes are cut off"))?;
        self.at += 1;
        Ok(b)
    }

    fn up_to(&mut self, most: u8) -> Result<u8, SoundError> {
        let b = self.byte()?;
        if b > most {
            return Err(self.bad("a value is too high"));
        }
        Ok(b)
    }

    fn u16(&mut self) -> Result<u16, SoundError> {
        Ok(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn place(&mut self) -> Result<usize, SoundError> {
        let b = [self.byte()?, self.byte()?, self.byte()?, 0];
        Ok(bytes::usize_from(u32::from_le_bytes(b)))
    }

    /// Seven bits in each byte, the highest first; the eighth says that another one follows.
    fn long(&mut self) -> Result<u32, SoundError> {
        let mut v = 0;
        for _ in 0..4 {
            let b = self.byte()?;
            v = v << 7 | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(self.bad("a number is too long"))
    }

    /// The next command. Places are still offsets.
    fn event(&mut self) -> Result<Event, SoundError> {
        let offset = self.at;
        Ok(match self.byte()? {
            key @ 0..=0x7F => {
                let velocity = self.up_to(127)?;
                let length = self.long()?;
                if length == 0 {
                    return Err(self.bad("a note without a length"));
                }
                Event::Note {
                    key,
                    velocity,
                    length,
                }
            }
            0x80 => Event::Rest(self.long()?),
            0x81 => {
                let n = self.long()?;
                Event::Instrument(
                    u8::try_from(n).map_err(|_| self.bad("the instrument's number is too high"))?,
                )
            }
            0x93 => Event::Open {
                track: self.up_to(TRACKS as u8 - 1)?,
                to: self.place()?,
            },
            0x94 => Event::Jump(self.place()?),
            0x95 => Event::Call(self.place()?),
            0xC0 => Event::Pan(self.up_to(127)?),
            0xC1 => Event::Volume(self.up_to(127)?),
            0xC4 => Event::Bend(self.byte()?.cast_signed()),
            0xC5 => Event::BendRange(self.byte()?),
            0xC7 => Event::NoteWait(self.up_to(1)? == 1),
            0xE1 => match self.u16()? {
                t @ 1..=MAX_TEMPO => Event::Tempo(t),
                _ => return Err(self.bad("the tempo is not from 1 to 1023")),
            },
            0xFD => Event::Return,
            command => {
                return Err(SoundError::Command {
                    offset,
                    command,
                    meaning: meaning(command),
                });
            }
        })
    }
}

/// Reads everything that can be reached from the beginning. The first track begins at event 0.
pub(super) fn read(data: &[u8]) -> Result<Vec<Event>, SoundError> {
    let mut r = Reader { data, at: 0 };
    // Every piece begins with a list of its tracks, one bit each.
    if r.byte()? != 0xFE {
        return Err(SoundError::Notes {
            offset: 0,
            reason: "the notes do not begin with the list of tracks",
        });
    }
    let tracks = r.u16()?;
    let first = r.at;
    let mut found: BTreeMap<usize, (Event, usize)> = BTreeMap::new();
    let mut todo = vec![first];
    while let Some(start) = todo.pop() {
        r.at = start;
        while !found.contains_key(&r.at) {
            let offset = r.at;
            let e = r.event()?;
            found.insert(offset, (e, r.at));
            match e {
                Event::Open { track, .. } if track == 0 || tracks & 1 << track == 0 => {
                    return Err(SoundError::Notes {
                        offset,
                        reason: "it opens a track that is not on its list",
                    });
                }
                Event::Open { to, .. } | Event::Call(to) => todo.push(to),
                Event::Jump(to) => {
                    todo.push(to);
                    break;
                }
                Event::Return => break,
                _ => {}
            }
        }
    }
    // What follows an event has to be the next one in the list.
    let mut end = first;
    for (&offset, (_, after)) in &found {
        if offset < end {
            return Err(SoundError::Notes {
                offset,
                reason: "two commands lie over each other",
            });
        }
        end = *after;
    }
    let numbers: BTreeMap<usize, usize> = found.keys().copied().zip(0..).collect();
    // All of them have been read.
    let number = |offset| numbers.get(&offset).copied().unwrap_or(0);
    let all = found.into_values().map(|(e, _)| match e {
        Event::Open { track, to } => Event::Open {
            track,
            to: number(to),
        },
        Event::Jump(to) => Event::Jump(number(to)),
        Event::Call(to) => Event::Call(number(to)),
        e => e,
    });
    let all: Vec<Event> = all.collect();
    if number(first) != 0 {
        return Err(SoundError::Notes {
            offset: first,
            reason: "a command lies before the beginning",
        });
    }
    Ok(all)
}
