//! The index with more files in it, **and as long as before**: `vfs.bin` lies outside of the archive, and a longer one would move what is behind it and change the ROM's table of files.
//!
//! A new file needs 12 bytes, 8 for its entry and 4 for its word. They come from the names: one that is the end of another (`road.hzc` of `myroad.hzc`) is stored within that one. The
//! game takes a name from any place in the block up to its 0 (`docs/formats/vfs.md` 3.6).

use std::collections::BTreeMap;

use super::{MAX_ENTRIES, MAX_WORDS, NONE, RawEntry, VfsIndex};
use crate::bytes::usize_from;

/// Why there is no such index.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GrowError {
    #[error("there is no folder for {0}")]
    NoFolder(String),
    #[error("there is a file {0} already")]
    Exists(String),
    #[error(
        "the game's list of files has no room for so many new ones: {missing} bytes are missing"
    )]
    Full { missing: usize },
}

impl VfsIndex {
    /// `vfs.bin` and `vfs.dat` with these files behind the old ones, each with its word ([`VfsIndex::words`]), and both as long as they are. Entries and words that are there keep
    /// their numbers.
    ///
    /// # Errors
    /// [`GrowError`].
    pub fn with_files(&self, new: &[(&str, u32)]) -> Result<(Vec<u8>, Vec<u8>), GrowError> {
        let mut entries = self.entries().to_vec();
        let mut words = self.words().to_vec();
        let mut names: Vec<Vec<u8>> = (0..entries.len())
            .map(|i| self.name(super::NodeId(i as u16)).as_bytes().to_vec())
            .collect();
        for (path, word) in new {
            let path = path.to_ascii_lowercase();
            let (folder, name) = path
                .rsplit_once('/')
                .ok_or_else(|| GrowError::NoFolder(path.clone()))?;
            let folder = self.find(folder).filter(|n| self.is_dir(*n));
            let folder = folder.ok_or_else(|| GrowError::NoFolder(path.clone()))?;
            // The last one of the folder, among the new ones, too.
            let mut last = entries[usize::from(folder.0)].first_child;
            loop {
                if names[usize::from(last)] == name.as_bytes() {
                    return Err(GrowError::Exists(path));
                }
                match entries[usize::from(last)].next_sibling {
                    NONE => break,
                    next => last = next,
                }
            }
            let full = GrowError::Full { missing: 1 };
            if entries.len() as u32 >= MAX_ENTRIES || words.len() as u32 >= MAX_WORDS {
                return Err(full);
            }
            entries[usize::from(last)].next_sibling = entries.len() as u16;
            entries.push(RawEntry {
                name_offset: 0,
                next_sibling: NONE,
                first_child: NONE,
                word_index: words.len() as u16,
            });
            names.push(name.as_bytes().to_vec());
            words.push(*word);
        }

        // Each name by its letters from the end on: one that is the end of others stands right in front of them.
        let mut sorted: BTreeMap<Vec<u8>, u32> = BTreeMap::new();
        for n in &names {
            sorted.insert(n.iter().rev().copied().collect(), 0);
        }
        let mut block = Vec::new();
        let mut behind: Option<(Vec<u8>, u32)> = None;
        for (letters, place) in sorted.iter_mut().rev() {
            *place = match &behind {
                Some((longer, at)) if longer.starts_with(letters) => {
                    at + (longer.len() - letters.len()) as u32
                }
                _ => {
                    let at = block.len() as u32;
                    block.extend(letters.iter().rev());
                    block.push(0);
                    at
                }
            };
            behind = Some((letters.clone(), *place));
        }
        let length = usize_from(self.dat().expected_bin_len() as u32);
        let room = length.saturating_sub(8 + 8 * entries.len() + 4 * words.len());
        if block.len() > room {
            return Err(GrowError::Full {
                missing: block.len() - room,
            });
        }
        block.resize(room, 0);

        let mut bin = Vec::with_capacity(length);
        let mut put = |e: &RawEntry| {
            for v in [e.name_offset, e.next_sibling, e.first_child, e.word_index] {
                bin.extend(v.to_le_bytes());
            }
        };
        put(self.root());
        for (e, name) in entries.iter_mut().zip(&names) {
            let letters: Vec<u8> = name.iter().rev().copied().collect();
            let place = sorted[&letters];
            e.name_offset = place as u16;
            e.word_index = e.word() | ((place >> 16) as u16) << 15;
            put(e);
        }
        words.iter().for_each(|w| bin.extend(w.to_le_bytes()));
        bin.extend(&block);
        let was = self.dat();
        let number = |e: u32, w: u32, n: u32| format!("{e}, {w}, {n}");
        let old = number(was.entry_count, was.word_count, was.names_size).len();
        let mut dat = number(entries.len() as u32, words.len() as u32, room as u32);
        // White space is what the game skips there. In the game all three numbers keep their digits.
        if dat.len() > old {
            return Err(GrowError::Full {
                missing: dat.len() - old,
            });
        }
        let end = old - dat.len();
        dat.push_str(&" ".repeat(end));
        dat.push_str("\r\n");
        Ok((bin, dat.into_bytes()))
    }
}
