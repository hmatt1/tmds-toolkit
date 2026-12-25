//! The library as one file, to put it away or to carry it elsewhere (`docs/studio/library.md` 5.1): an ordinary zip file, not squeezed, with
//! `library.json` first and then `files/<sha1>`. Pure.
//!
//! **Reading is strict,** as the file may come from a stranger. It has to be laid out exactly as it is written ([`tmds_core::plain_zip`]): entries one behind the
//! other without gaps or overlaps, nothing squeezed, only the names above, each once. So nothing in it can be larger than the file, nothing
//! can be hidden in it, and no name of it is ever used as a path. What is in an entry is told by its contents, not by what the list says.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use tmds_core::plain_zip::{self, Unreadable, entries, pack};

use super::index::{GAME, GHOST, Index, MAX_INDEX_LEN, NewItem, OTHER, Unusable, is_hash};
use super::rules;

/// The largest file that is read, and so the largest that is written.
pub const MAX_LEN: u64 = 256 << 20;
pub const MAX_THINGS: usize = 1000;
const LIST: &str = "library.json";
const FILES: &str = "files/";

/// How many bytes of a file it takes to tell ([`is_one`]).
pub const HEAD: usize = plain_zip::LOCAL_LEN + LIST.len();

/// Whether a file begins as a library does.
pub fn is_one(file: &[u8]) -> bool {
    plain_zip::begins_with(file, LIST)
}

// --- writing ------------------------------------------------------------------------------------------------

/// A file's hash and its bytes.
type Packed<'a> = (String, Cow<'a, [u8]>);

/// The list and the files as they can be given to somebody else: no drive on the solution of a puzzle has its layout in it ([`super::laid_out`]), nor has a pack
/// of such drives. A pack that this version can't read is not among them: whoever makes the file leaves it out, and says so.
fn to_give_away<'a>(index: &Index, files: &'a [(String, Vec<u8>)]) -> (Index, Vec<Packed<'a>>) {
    let mut index = index.clone();
    let mut out = Vec::with_capacity(files.len());
    for (hash, bytes) in files {
        let other = tmds_sim::ghost::to_give_away(bytes);
        let Some(other) = other.or_else(|| tmds_sim::pack::to_give_away(bytes)) else {
            // The game is among them: it is not copied for this.
            out.push((hash.clone(), Cow::Borrowed(&bytes[..])));
            continue;
        };
        let new = sha1_smol::Sha1::from(&other).digest().to_string();
        for i in index.items.iter_mut().filter(|i| i.file == *hash) {
            (i.file, i.len) = (new.clone(), other.len() as u64);
            i.ghost.iter_mut().for_each(super::laid_out::forget);
        }
        out.push((new, Cow::Owned(other)));
    }
    (index, out)
}

/// The file. `files`: the bytes of every item in the list, by their hash. `None`: it would be larger than what is read again.
pub fn write(index: &Index, files: &[(String, Vec<u8>)]) -> Option<Vec<u8>> {
    let (index, files) = &to_give_away(index, files);
    let sum: usize = files.iter().map(|f| f.1.len() + 256).sum();
    if sum as u64 > MAX_LEN || files.len() > MAX_THINGS {
        return None;
    }
    let list = index.to_json();
    let names: Vec<String> = files.iter().map(|f| format!("{FILES}{}", f.0)).collect();
    let named = names.iter().zip(files).map(|(n, f)| (n.as_str(), &f.1[..]));
    let all: Vec<(&str, &[u8])> = std::iter::once((LIST, list.as_slice()))
        .chain(named)
        .collect();
    let zip = pack(&all)?;
    (zip.len() as u64 <= MAX_LEN).then_some(zip)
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
        let entries = entries(&zip, MAX_THINGS + 1).map_err(|e| match e {
            Unreadable::Layout => Bad::Layout,
            Unreadable::TooMany => Bad::TooMany,
        })?;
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
                // Nothing but the name of a race. That of a pack is in its file.
                if new.kind == GHOST {
                    let on = item.on.as_deref();
                    new.on = on
                        .and_then(|n| {
                            super::ghost::race(n)
                                .or_else(|| tmds_core::tracks::TrackSource::parse_own(n))
                        })
                        .map(|t| t.name());
                }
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

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "bundle_tests.rs"]
mod tests;
