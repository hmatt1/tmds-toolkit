//! The sound archive (`.sdat`): names, records and the files inside (`docs/formats/sound.md` 4.1, 4.2).

use super::{SoundError, Wave};
use crate::bytes;

/// Longest name accepted. The ROM's longest has 22 bytes.
pub const MAX_NAME: usize = 64;
/// Most entries in a list, and most files. The ROM has at most 75.
pub const MAX_LIST: usize = 1024;

const HEADER: usize = 0x40;
/// The record kinds in the order of the lists.
const SEQUENCE: usize = 0;
const EFFECT_ARCHIVE: usize = 1;
const BANK: usize = 2;
const WAVE_ARCHIVE: usize = 3;
const PLAYER: usize = 4;
const KINDS: usize = 8;

fn expect(what: &'static str, found: u64, expected: u64) -> Result<(), SoundError> {
    if found == expected {
        Ok(())
    } else {
        Err(SoundError::Unexpected {
            what,
            found,
            expected,
        })
    }
}

fn limited(what: &'static str, found: usize, limit: usize) -> Result<usize, SoundError> {
    if found <= limit {
        Ok(found)
    } else {
        Err(SoundError::Limit {
            what,
            found: found as u64,
            limit: limit as u64,
        })
    }
}

/// A part of the archive. Offsets are from its own start; what is read is noted as accounted for.
struct Part<'a, 'c> {
    what: &'static str,
    archive: &'a [u8],
    start: usize,
    size: usize,
    claims: &'c std::cell::RefCell<Vec<(usize, usize)>>,
}

impl<'a> Part<'a, '_> {
    fn slice(&self, offset: usize, len: usize) -> Result<&'a [u8], SoundError> {
        let inside = offset.checked_add(len).is_some_and(|end| end <= self.size);
        let found = inside
            .then(|| bytes::slice(self.archive, self.start.checked_add(offset)?, len))
            .flatten();
        let found = found.ok_or(SoundError::OutOfBounds {
            what: self.what,
            offset,
            len,
            size: self.size,
        })?;
        if len > 0 {
            self.claims.borrow_mut().push((self.start + offset, len));
        }
        Ok(found)
    }

    fn array<const N: usize>(&self, offset: usize) -> Result<[u8; N], SoundError> {
        let mut out = [0; N];
        out.copy_from_slice(self.slice(offset, N)?);
        Ok(out)
    }

    fn u16(&self, offset: usize) -> Result<u16, SoundError> {
        self.array(offset).map(u16::from_le_bytes)
    }

    fn u32(&self, offset: usize) -> Result<u32, SoundError> {
        self.array(offset).map(u32::from_le_bytes)
    }

    /// An offset or a count.
    fn size(&self, offset: usize) -> Result<usize, SoundError> {
        self.u32(offset).map(bytes::usize_from)
    }

    fn zeros(&self, what: &'static str, offset: usize, len: usize) -> Result<(), SoundError> {
        let sum: u64 = self.slice(offset, len)?.iter().map(|b| u64::from(*b)).sum();
        expect(what, sum, 0)
    }

    /// A list: its count, then the words of its entries, `words` each.
    fn list(&self, offset: usize, words: usize) -> Result<Vec<usize>, SoundError> {
        let count = limited(self.what, self.size(offset)?, MAX_LIST)?;
        // At most 8 KiB: the count is limited.
        let raw = self.slice(offset.saturating_add(4), 4 * words * count)?;
        let words = raw.as_chunks::<4>().0.iter();
        Ok(words
            .map(|b| bytes::usize_from(u32::from_le_bytes(*b)))
            .collect())
    }

    /// A NUL-terminated name; offset 0 means none.
    fn name(&self, offset: usize) -> Result<String, SoundError> {
        if offset == 0 {
            return Ok(String::new());
        }
        let bad = || SoundError::Name {
            offset: self.start.saturating_add(offset),
        };
        let rest = self.size.checked_sub(offset).ok_or_else(bad)?;
        let start = self.start.checked_add(offset).ok_or_else(bad)?;
        let longest = bytes::slice(self.archive, start, rest.min(MAX_NAME + 1)).ok_or_else(bad)?;
        let len = longest.iter().position(|b| *b == 0).ok_or_else(bad)?;
        let name = self.slice(offset, len + 1)?.get(..len).ok_or_else(bad)?;
        if !name.iter().all(u8::is_ascii_graphic) {
            return Err(bad());
        }
        Ok(String::from_utf8_lossy(name).into_owned())
    }
}

/// A piece of music's record. Its notes are read by [`super::Song`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceRecord {
    pub name: String,
    pub bank: u16,
    pub volume: u8,
    /// Of its notes, when channels are short.
    pub priority: u8,
    /// The channels that its player may use, a bit each.
    pub channels: u16,
    /// Where its notes are in the archive, and how many bytes.
    pub notes: (usize, usize),
}

/// One effect of an [`EffectArchive`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectRecord {
    pub name: String,
    pub bank: u16,
    pub volume: u8,
    /// Channel priority, player priority and player.
    pub priorities: [u8; 3],
    /// The note data up to and including the end command.
    pub commands: Vec<u8>,
}

/// Effects that are loaded together (`SEQARC_...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectArchive {
    pub name: String,
    /// `None` for an unused number.
    pub effects: Vec<Option<EffectRecord>>,
}

/// A recorded instrument: one wave and how to play it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instrument {
    pub wave: u16,
    /// Which of the bank's four wave archives.
    pub wave_archive_slot: u16,
    pub root_note: u8,
    pub attack: u8,
    pub decay: u8,
    pub sustain: u8,
    pub release: u8,
    pub pan: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bank {
    pub name: String,
    /// 0xFFFF for none.
    pub wave_archives: [u16; 4],
    pub instruments: Vec<Instrument>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaveArchive {
    pub name: String,
    pub waves: Vec<Wave>,
}

/// A decoded archive: names and places, no samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundArchive {
    pub sequences: Vec<SequenceRecord>,
    pub effect_archives: Vec<EffectArchive>,
    pub banks: Vec<Bank>,
    pub wave_archives: Vec<WaveArchive>,
    /// Names of the players, the groups of voices.
    pub players: Vec<String>,
    claims: Vec<(usize, usize)>,
    size: usize,
}

/// A file's record: number of the file, and the rest of the record.
struct Record<'a> {
    file: usize,
    rest: &'a [u8],
}

impl SoundArchive {
    /// Parses an `.sdat` file. Groups, streams and their players must be absent, as in the ROM.
    pub fn parse(archive: &[u8]) -> Result<Self, SoundError> {
        let claims = std::cell::RefCell::new(Vec::new());
        let part = |what, start, size| Part {
            what,
            archive,
            start,
            size,
            claims: &claims,
        };
        let h = part("sound archive", 0, archive.len());
        expect_magic(&h, 0, "SDAT")?;
        expect("byte order mark", h.u16(4)?.into(), 0xFEFF)?;
        expect("version", h.u16(6)?.into(), 0x0100)?;
        expect("archive size", h.u32(8)?.into(), archive.len() as u64)?;
        expect("header size", h.u16(12)?.into(), HEADER as u64)?;
        expect("block count", h.u16(14)?.into(), 4)?;
        let block = |i: usize, magic: &'static str| -> Result<Part<'_, '_>, SoundError> {
            let (start, size) = (h.size(16 + 8 * i)?, h.size(20 + 8 * i)?);
            let b = part(magic, start, size);
            expect_magic(&b, 0, magic)?;
            // The block's own size counts its padding to 4 bytes, the header's does not.
            let own = b.size(4)?;
            if own != size {
                expect("block size", own as u64, (size as u64).next_multiple_of(4))?;
            }
            Ok(b)
        };
        let symbols = block(0, "SYMB")?;
        let info = block(1, "INFO")?;
        let fat = block(2, "FAT ")?;
        let data = block(3, "FILE")?;
        h.zeros("reserved header bytes", 0x30, 0x10)?;

        let count = limited("files", fat.size(8)?, MAX_LIST)?;
        expect("file count", data.u32(8)?.into(), count as u64)?;
        let mut files = Vec::with_capacity(count);
        for i in 0..count {
            let at = 12 + 16 * i;
            files.push((fat.size(at)?, fat.size(at + 4)?));
            fat.zeros("reserved file bytes", at + 8, 8)?;
        }
        // A file inside: its header, and one DATA block at 0x10.
        let file = |what: &'static str, number: usize| -> Result<Part<'_, '_>, SoundError> {
            let &(start, size) = files.get(number).ok_or(SoundError::Missing {
                what: "file",
                number,
                count: files.len(),
            })?;
            let f = part(what, start, size);
            expect_magic(&f, 0, what)?;
            expect("byte order mark", f.u16(4)?.into(), 0xFEFF)?;
            expect("version", f.u16(6)?.into(), 0x0100)?;
            // The table's size includes padding, the file's own does not.
            let own = limited("file size", f.size(8)?, size)?;
            expect("header size", f.u16(12)?.into(), 16)?;
            expect("block count", f.u16(14)?.into(), 1)?;
            expect_magic(&f, 16, "DATA")?;
            expect(
                "DATA size",
                f.u32(20)?.into(),
                own.saturating_sub(16) as u64,
            )?;
            Ok(Part { size: own, ..f })
        };

        // The names and records of one kind.
        let records = |kind: usize, len: usize| -> Result<Vec<(usize, Record<'_>)>, SoundError> {
            let words = if kind == EFFECT_ARCHIVE { 2 } else { 1 };
            let names = symbols.list(symbols.size(8 + 4 * kind)?, words)?;
            let list = info.list(info.size(8 + 4 * kind)?, 1)?;
            expect("names", (names.len() / words) as u64, list.len() as u64)?;
            let names = names.chunks(words).map(|n| n[0]);
            names
                .zip(list)
                .map(|(name, at)| {
                    if at == 0 {
                        return Err(SoundError::Unexpected {
                            what: "record offset",
                            found: 0,
                            expected: 1,
                        });
                    }
                    let rest = info.slice(at, len)?;
                    let file = bytes::u32_at(rest, 0).map_or(0, bytes::usize_from);
                    Ok((name, Record { file, rest }))
                })
                .collect()
        };

        let mut players = Vec::new();
        let mut channels = Vec::new();
        for (name, r) in records(PLAYER, 8)? {
            players.push(symbols.name(name)?);
            // None at all stands for all of them.
            let mask = bytes::u16_at(r.rest, 2).filter(|m| *m != 0);
            channels.push(mask.unwrap_or(u16::MAX));
        }

        let mut sequences = Vec::new();
        for (name, r) in records(SEQUENCE, 12)? {
            let f = file("SSEQ", r.file)?;
            // The notes are not decoded: noted as music data.
            let start = f.size(0x18)?;
            let len = f.size.saturating_sub(start);
            f.slice(start, len)?;
            let field = |at: usize| r.rest.get(at).copied().unwrap_or(0);
            let player = usize::from(field(9));
            sequences.push(SequenceRecord {
                name: symbols.name(name)?,
                bank: bytes::u16_at(r.rest, 4).unwrap_or(0),
                volume: field(6),
                priority: field(7),
                channels: *channels.get(player).ok_or(SoundError::Missing {
                    what: "player",
                    number: player,
                    count: channels.len(),
                })?,
                notes: (f.start + start, len),
            });
        }

        let mut effect_archives = Vec::new();
        let mut total = 0;
        let name_lists = symbols.list(symbols.size(8 + 4 * EFFECT_ARCHIVE)?, 2)?;
        for (i, (name, r)) in records(EFFECT_ARCHIVE, 4)?.into_iter().enumerate() {
            let f = file("SSAR", r.file)?;
            let names = name_lists.get(2 * i + 1).copied().unwrap_or(0);
            let names = symbols.list(names, 1)?;
            total += names.len();
            limited("effects", total, MAX_LIST)?;
            effect_archives.push(EffectArchive {
                name: symbols.name(name)?,
                effects: effects(&f, &symbols, &names)?,
            });
        }

        let mut banks = Vec::new();
        total = 0;
        for (name, r) in records(BANK, 12)? {
            let f = file("SBNK", r.file)?;
            f.zeros("reserved bank bytes", 0x18, 0x20)?;
            let list = f.list(0x38, 1)?;
            total += list.len();
            limited("instruments", total, MAX_LIST)?;
            banks.push(Bank {
                name: symbols.name(name)?,
                wave_archives: [4, 6, 8, 10].map(|k| bytes::u16_at(r.rest, k).unwrap_or(0xFFFF)),
                instruments: list
                    .into_iter()
                    .map(|word| instrument(&f, word))
                    .collect::<Result<_, _>>()?,
            });
        }

        let mut wave_archives = Vec::new();
        total = 0;
        for (name, r) in records(WAVE_ARCHIVE, 4)? {
            // The high 8 bits are flags.
            let f = file("SWAR", r.file & 0xFF_FFFF)?;
            f.zeros("reserved wave bytes", 0x18, 0x20)?;
            let list = f.list(0x38, 1)?;
            total += list.len();
            limited("waves", total, MAX_LIST)?;
            let mut waves = Vec::with_capacity(list.len());
            for at in list {
                let start = f.start.saturating_add(at);
                let wave = Wave::parse(archive, start)?;
                // Inside this file, too.
                f.slice(at, wave.len_bytes())?;
                waves.push(wave);
            }
            wave_archives.push(WaveArchive {
                name: symbols.name(name)?,
                waves,
            });
        }

        for kind in PLAYER + 1..KINDS {
            for b in [&symbols, &info] {
                let count = b.list(b.size(8 + 4 * kind)?, 1)?.len();
                expect("groups and streams", count as u64, 0)?;
            }
        }

        let mut claims = claims.into_inner();
        claims.sort_unstable();
        claims.dedup();
        Ok(Self {
            sequences,
            effect_archives,
            banks,
            wave_archives,
            players,
            claims,
            size: archive.len(),
        })
    }

    /// The bytes no field was read from, as (offset, size): padding in the ROM's archives. The notes of the music count
    /// as read.
    pub fn unread(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut end = 0;
        for &(start, len) in &self.claims {
            if start > end {
                out.push((end, start - end));
            }
            end = end.max(start + len);
        }
        if end < self.size {
            out.push((end, self.size - end));
        }
        out
    }

    /// An instrument's wave: through the bank's record to its wave archive.
    pub fn wave(&self, bank: u16, instrument: u8) -> Result<(Instrument, Wave), SoundError> {
        fn get<'v, T>(what: &'static str, v: &'v [T], number: usize) -> Result<&'v T, SoundError> {
            v.get(number).ok_or(SoundError::Missing {
                what,
                number,
                count: v.len(),
            })
        }
        let bank = get("bank", &self.banks, bank.into())?;
        let i = *get("instrument", &bank.instruments, instrument.into())?;
        let slot = usize::from(i.wave_archive_slot);
        let archive = *get("wave archive slot", &bank.wave_archives, slot)?;
        let archive = get("wave archive", &self.wave_archives, archive.into())?;
        Ok((i, *get("wave", &archive.waves, i.wave.into())?))
    }
}

fn expect_magic(p: &Part<'_, '_>, offset: usize, magic: &'static str) -> Result<(), SoundError> {
    let mut want = [0; 4];
    for (w, b) in want.iter_mut().zip(magic.bytes()) {
        *w = b;
    }
    expect(
        magic,
        p.u32(offset)?.into(),
        u32::from_le_bytes(want).into(),
    )
}

/// The effects of a sequence archive, read as `loadSeqArc` does.
fn effects(
    f: &Part<'_, '_>,
    symbols: &Part<'_, '_>,
    names: &[usize],
) -> Result<Vec<Option<EffectRecord>>, SoundError> {
    /// The end command.
    const END: u8 = 0xFF;
    /// Longest note data looked at; the ROM's have 8 bytes.
    const LONGEST: usize = 64;
    expect("effects", f.u32(0x1C)?.into(), names.len() as u64)?;
    let notes = f.size(0x18)?;
    expect(
        "note data offset",
        notes as u64,
        (0x20 + 12 * names.len()) as u64,
    )?;
    let mut out = Vec::with_capacity(names.len());
    for (i, &name) in names.iter().enumerate() {
        let r: [u8; 12] = f.array(0x20 + 12 * i)?;
        let offset = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
        if offset == u32::MAX {
            out.push(None);
            continue;
        }
        expect(
            "reserved effect bytes",
            u16::from_le_bytes([r[10], r[11]]).into(),
            0,
        )?;
        let start = notes.saturating_add(bytes::usize_from(offset));
        let mut len = 0;
        while len < LONGEST {
            len += 1;
            if f.slice(start.saturating_add(len - 1), 1)? == [END] {
                break;
            }
        }
        out.push(Some(EffectRecord {
            name: symbols.name(name)?,
            bank: u16::from_le_bytes([r[4], r[5]]),
            volume: r[6],
            priorities: [r[7], r[8], r[9]],
            commands: f.slice(start, len)?.to_vec(),
        }));
    }
    Ok(out)
}

/// An instrument from its word in the bank's list: type in the low 8 bits, offset in the high 24.
fn instrument(f: &Part<'_, '_>, word: usize) -> Result<Instrument, SoundError> {
    expect("instrument type", (word & 0xFF) as u64, 1)?;
    let r: [u8; 10] = f.array(word >> 8)?;
    Ok(Instrument {
        wave: u16::from_le_bytes([r[0], r[1]]),
        wave_archive_slot: u16::from_le_bytes([r[2], r[3]]),
        root_note: r[4],
        attack: r[5],
        decay: r[6],
        sustain: r[7],
        release: r[8],
        pan: r[9],
    })
}
