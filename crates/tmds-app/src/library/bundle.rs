//! The library as one file, to put it away or to carry it elsewhere (`docs/studio/library.md` 5.1): an ordinary zip file, not squeezed, with
//! `library.json` first and then `files/<sha1>`. Pure.
//!
//! **Reading is strict,** as the file may come from a stranger. It has to be laid out exactly as it is written here: entries one behind the
//! other without gaps or overlaps, nothing squeezed, only the names above, each once. So nothing in it can be larger than the file, nothing
//! can be hidden in it, and no name of it is ever used as a path. What is in an entry is told by its contents, not by what the list says.

use std::collections::HashMap;
use std::ops::Range;

use super::index::{GAME, GHOST, Index, MAX_INDEX_LEN, NewItem, OTHER, Unusable, is_hash};
use super::rules;

/// The largest file that is read, and so the largest that is written.
pub const MAX_LEN: u64 = 256 << 20;
pub const MAX_THINGS: usize = 1000;
const LIST: &str = "library.json";
const FILES: &str = "files/";

const LOCAL: u32 = 0x0403_4B50;
const LOCAL_LEN: usize = 30;
const CENTRAL: u32 = 0x0201_4B50;
const CENTRAL_LEN: usize = 46;
const END: u32 = 0x0605_4B50;
const END_LEN: usize = 22;
/// 1980-01-01, the first day there is: when things were added is nobody else's business ([`Index::only`]).
const DATE: u16 = 0x21;

/// How many bytes of a file it takes to tell ([`is_one`]).
pub const HEAD: usize = LOCAL_LEN + LIST.len();

/// Whether a file begins as a library does.
pub fn is_one(file: &[u8]) -> bool {
    u32_at(file, 0) == Some(LOCAL)
        && u16_at(file, 26).map(usize::from) == Some(LIST.len())
        && file.get(LOCAL_LEN..HEAD) == Some(LIST.as_bytes())
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let two = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(two.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let four = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(four.try_into().ok()?))
}

// --- writing ------------------------------------------------------------------------------------------------

/// What both headers of an entry have in common: version, flags, method, time, date, check value, two lengths, length of the name.
fn fields(name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let len = u32::try_from(bytes.len()).ok()?.to_le_bytes();
    let mut out = Vec::new();
    for v in [10, 0, 0, 0, DATE] {
        out.extend(v.to_le_bytes());
    }
    out.extend(crc32fast::hash(bytes).to_le_bytes());
    out.extend([len, len].concat());
    out.extend(u16::try_from(name.len()).ok()?.to_le_bytes());
    Some(out)
}

/// The file. `files`: the bytes of every item in the list, by their hash. `None`: it would be larger than what is read again.
pub fn write(index: &Index, files: &[(String, Vec<u8>)]) -> Option<Vec<u8>> {
    let sum: usize = files.iter().map(|f| f.1.len() + 256).sum();
    if sum as u64 > MAX_LEN || files.len() > MAX_THINGS {
        return None;
    }
    let list = index.to_json();
    let named = files
        .iter()
        .map(|(hash, bytes)| (format!("{FILES}{hash}"), bytes.as_slice()));
    let all: Vec<(String, &[u8])> = std::iter::once((LIST.to_owned(), list.as_slice()))
        .chain(named)
        .collect();
    let zip = pack(&all, sum + list.len())?;
    (zip.len() as u64 <= MAX_LEN).then_some(zip)
}

/// A zip file with these entries. `room`: about as many bytes as it will have.
fn pack(all: &[(String, &[u8])], room: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(room);
    let mut central = Vec::new();
    for (name, bytes) in all {
        let fields = fields(name, bytes)?;
        let at = u32::try_from(out.len()).ok()?;
        out.extend(LOCAL.to_le_bytes());
        out.extend(&fields);
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(*bytes);

        central.extend(CENTRAL.to_le_bytes());
        central.extend(10u16.to_le_bytes());
        central.extend(&fields);
        // No extra field, no comment, the first disk, no attributes.
        central.extend([0; 12]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let count = u16::try_from(all.len()).ok()?.to_le_bytes();
    let at = u32::try_from(out.len()).ok()?;
    let len = u32::try_from(central.len()).ok()?;
    out.extend(central);
    out.extend(END.to_le_bytes());
    out.extend([0; 4]);
    out.extend([count, count].concat());
    out.extend(len.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    Some(out)
}

/// `TMDS library 2026-12-23`, by the day in Greenwich.
pub fn file_name(now: u64) -> String {
    // Howard Hinnant's `civil_from_days`.
    let z = now / 86_400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("TMDS library {year}-{month:02}-{day:02}")
}

// --- reading ------------------------------------------------------------------------------------------------

/// Why a library cannot be read at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Not as it was written: damaged, cut off, or made by another program.
    Layout,
    /// Written by a newer version of the toolkit.
    Newer,
    TooMany,
}

/// Something in it that can be added.
pub struct Thing {
    /// What it is by its contents. Its name is a wish; its place in the library is not decided yet.
    pub new: NewItem,
    /// Where its bytes are in the file.
    at: Range<usize>,
}

/// A library that has been read, with the file it is in.
pub struct Bundle {
    zip: Vec<u8>,
    pub things: Vec<Thing>,
    /// Things that this version does not know, or that are not what they were.
    pub left_out: usize,
}

impl Bundle {
    pub fn bytes(&self, thing: &Thing) -> &[u8] {
        self.zip.get(thing.at.clone()).unwrap_or(&[])
    }

    /// Reads the whole file. Everything is checked before anything of it is used.
    pub fn read(zip: Vec<u8>) -> Result<Self, Bad> {
        if zip.len() as u64 > MAX_LEN {
            return Err(Bad::Layout);
        }
        let entries = entries(&zip)?;
        let Some((first, rest)) = entries.split_first() else {
            return Err(Bad::Layout);
        };
        if first.0 != LIST || first.1.len() as u64 > MAX_INDEX_LEN {
            return Err(Bad::Layout);
        }
        let index = Index::parse(&zip[first.1.clone()]).map_err(|e| match e {
            Unusable::Newer => Bad::Newer,
            Unusable::Damaged => Bad::Layout,
        })?;
        let mut files: HashMap<&str, Range<usize>> = HashMap::new();
        for (name, at) in rest {
            let hash = name.strip_prefix(FILES).filter(|h| is_hash(h));
            let hash = hash.ok_or(Bad::Layout)?;
            if files.insert(hash, at.clone()).is_some() {
                return Err(Bad::Layout);
            }
        }
        let mut things = Vec::new();
        let mut left_out = 0;
        for item in &index.items {
            // Taken out, so that two items never share their bytes.
            let Some(at) = files.remove(item.file.as_str()) else {
                left_out += 1;
                continue;
            };
            let bytes = &zip[at.clone()];
            if sha1_smol::Sha1::from(bytes).digest().to_string() != item.file {
                left_out += 1;
                continue;
            }
            let mut new = rules::recognise(&item.file, bytes);
            if new.kind == OTHER {
                left_out += 1;
                continue;
            }
            if new.kind != GAME {
                new.name = rules::accepted(&item.name, &[]).unwrap_or(new.name);
                new.source = item.source.clone().filter(|s| rules::is_source(s));
                // Nothing but the name of a race.
                let on = item.on.as_deref().filter(|_| new.kind == GHOST);
                new.on = on
                    .and_then(|n| {
                        super::ghost::race(n)
                            .or_else(|| tmds_core::tracks::TrackSource::parse_own(n))
                    })
                    .map(|t| t.name());
                // Whoever reads it decides what that is worth.
                let from = item.from.as_deref().filter(|_| new.kind == GHOST);
                new.from = from.and_then(super::index::whence);
            }
            things.push(Thing { new, at });
        }
        // Files that the list does not know.
        left_out += files.len();
        Ok(Self {
            zip,
            things,
            left_out,
        })
    }
}

/// The names of all entries, and where their bytes are.
fn entries(zip: &[u8]) -> Result<Vec<(String, Range<usize>)>, Bad> {
    // The end first: it says how many there are.
    let end = zip.len().checked_sub(END_LEN).ok_or(Bad::Layout)?;
    let tail = &zip[end..];
    let word = |at| u32_at(tail, at).map(|v| v as usize);
    let (count, both) = (u16_at(tail, 10), u16_at(tail, 8));
    let (Some(count), Some(size), Some(start)) = (count, word(12), word(16)) else {
        return Err(Bad::Layout);
    };
    let is_plain = u32_at(tail, 0) == Some(END)
        && u32_at(tail, 4) == Some(0)
        && both == Some(count)
        && u16_at(tail, 20) == Some(0)
        && start.checked_add(size) == Some(end);
    if !is_plain {
        return Err(Bad::Layout);
    }
    let count = usize::from(count);
    if count > MAX_THINGS + 1 {
        return Err(Bad::TooMany);
    }
    if count * CENTRAL_LEN > size {
        return Err(Bad::Layout);
    }
    let mut all = Vec::with_capacity(count);
    // Where the next local header has to be, and the next entry of the directory.
    let (mut local, mut at) = (0, start);
    for _ in 0..count {
        let (name, bytes) = entry(zip, local, at).ok_or(Bad::Layout)?;
        local = bytes.end;
        at += CENTRAL_LEN + name.len();
        all.push((name, bytes));
    }
    if local != start || at != end {
        return Err(Bad::Layout);
    }
    Ok(all)
}

/// One entry, whose two headers are at these places and say the same. Both are written again and compared, so nothing in them is
/// overlooked.
fn entry(zip: &[u8], local: usize, central: usize) -> Option<(String, Range<usize>)> {
    let name_len = usize::from(u16_at(zip, local.checked_add(26)?)?);
    let len = u32_at(zip, local + 18)? as usize;
    let from = local.checked_add(LOCAL_LEN)?;
    let bytes = from.checked_add(name_len)?..from.checked_add(name_len)?.checked_add(len)?;
    let name = std::str::from_utf8(zip.get(from..bytes.start)?).ok()?;
    let fields = fields(name, zip.get(bytes.clone())?)?;

    let mut want = LOCAL.to_le_bytes().to_vec();
    want.extend(&fields);
    want.extend([0, 0]);
    if zip.get(local..from)? != want {
        return None;
    }
    let mut want = CENTRAL.to_le_bytes().to_vec();
    want.extend(10u16.to_le_bytes());
    want.extend(&fields);
    want.extend([0; 12]);
    want.extend(u32::try_from(local).ok()?.to_le_bytes());
    want.extend(name.as_bytes());
    if zip.get(central..central.checked_add(want.len())?)? != want {
        return None;
    }
    Some((name.to_owned(), bytes))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "bundle_tests.rs"]
mod tests;
