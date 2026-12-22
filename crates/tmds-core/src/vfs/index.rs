//! `vfs.bin`: the tree index of `vfs.zip`. Spec: `docs/formats/vfs.md` §3-4.

use super::VfsError;
use super::dat::VfsDat;
use crate::bytes::{slice, u16_at, u32_at, usize_from};

/// "No entry" in `nextSibling`/`firstChild`.
pub const NONE: u16 = 0xFFFF;
/// The word index directories carry in the ROM.
pub const DIR_WORD: u16 = 0x7FFF;

/// Longest name and longest full path (bytes, components joined by one separator) the decoder accepts: 0x1FF,
/// the longest string `PackedFileIndex::find`'s 0x200-byte stack buffer holds. The game opens at most 0x80
/// bytes of a path anyway (`FileSystem::open`); the supported ROM's longest path is 73 bytes, the deepest 6
/// components. Enforced by [`VfsIndex::parse`], so [`VfsIndex::path`] never builds more than this, from at most
/// 512 components (each level below the root adds at least its separator).
pub const MAX_PATH_LEN: usize = 0x1FF;

/// A `PackedFileEntry` as stored (8 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawEntry {
    pub name_offset: u16,
    pub next_sibling: u16,
    pub first_child: u16,
    pub word_index: u16,
}

impl RawEntry {
    fn read(data: &[u8], at: usize) -> Option<Self> {
        Some(Self {
            name_offset: u16_at(data, at)?,
            next_sibling: u16_at(data, at + 2)?,
            first_child: u16_at(data, at + 4)?,
            word_index: u16_at(data, at + 6)?,
        })
    }

    /// The 17-bit name offset: `nameOffset | ((wordIndex & 0x8000) << 1)` (`entryName`).
    pub fn name_offset17(&self) -> u32 {
        u32::from(self.name_offset) | (u32::from(self.word_index & 0x8000) << 1)
    }

    /// The 15-bit word index: `wordIndex & 0x7FFF`.
    pub fn word(&self) -> u16 {
        self.word_index & 0x7FFF
    }

    /// An entry with children is a directory (`firstChild != 0xFFFF`).
    pub fn is_dir(&self) -> bool {
        self.first_child != NONE
    }
}

/// Index of an entry in `entries` (not the root).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u16);

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Dir,
    /// A file; `word` indexes `entryWords`.
    File {
        word: u16,
    },
}

/// What [`VfsIndex::accounting`] found. All zero for a fully accounted index.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndexAccounting {
    /// Entries not reachable from the root.
    pub unreachable_entries: usize,
    /// Words no reachable file uses.
    pub unused_words: usize,
    /// Words used by more than one reachable file.
    pub shared_words: usize,
    /// Bytes of the names block no entry's name covers (name + NUL).
    pub unused_name_bytes: usize,
    /// Reachable directories whose word index is not 0x7FFF.
    pub dirs_without_dir_word: usize,
}

/// The parsed index: root, entries, words, names, plus each entry's parent.
#[derive(Debug, Clone)]
pub struct VfsIndex {
    dat: VfsDat,
    root: RawEntry,
    entries: Vec<RawEntry>,
    words: Vec<u32>,
    names: Vec<u8>,
    /// Name byte range of each entry (without the NUL).
    name_ranges: Vec<(u32, u32)>,
    /// Parent entry of each reachable entry (`None`: child of the root, or unreachable).
    parents: Vec<Option<u16>>,
    reachable: Vec<bool>,
}

impl VfsIndex {
    /// Parses `vfs.bin` with the counts from `vfs.dat`. The length must be exact.
    pub fn parse(bin: &[u8], dat: VfsDat) -> Result<Self, VfsError> {
        let expected = dat.expected_bin_len();
        if u64::try_from(bin.len()).ok() != Some(expected) {
            return Err(VfsError::BinSize {
                expected,
                actual: bin.len(),
            });
        }
        let e_count = usize_from(dat.entry_count);
        let w_count = usize_from(dat.word_count);
        let n_size = usize_from(dat.names_size);
        let short = || VfsError::BinSize {
            expected,
            actual: bin.len(),
        };

        let root = RawEntry::read(bin, 0).ok_or_else(short)?;
        let entries_at = 8;
        let words_at = entries_at + 8 * e_count;
        let names_at = words_at + 4 * w_count;
        let entries = (0..e_count)
            .map(|i| RawEntry::read(bin, entries_at + 8 * i))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(short)?;
        let words = (0..w_count)
            .map(|i| u32_at(bin, words_at + 4 * i))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(short)?;
        let names = slice(bin, names_at, n_size).ok_or_else(short)?.to_vec();

        let mut name_ranges = Vec::with_capacity(e_count);
        for (i, e) in entries.iter().enumerate() {
            let entry = u16::try_from(i).unwrap_or(NONE);
            let offset = e.name_offset17();
            let start = usize_from(offset);
            if start >= names.len() {
                return Err(VfsError::NameOffsetOutOfRange {
                    entry,
                    offset,
                    size: dat.names_size,
                });
            }
            let tail = names.get(start..).unwrap_or(&[]);
            let len = tail
                .iter()
                .position(|&b| b == 0)
                .ok_or(VfsError::NameNotTerminated { entry, offset })?;
            if len > MAX_PATH_LEN {
                return Err(VfsError::NameTooLong { entry, len });
            }
            let name = tail.get(..len).unwrap_or(&[]);
            if std::str::from_utf8(name).is_err() {
                return Err(VfsError::NameNotUtf8 { entry, offset });
            }
            name_ranges.push((offset, offset + u32::try_from(len).unwrap_or(u32::MAX)));
        }

        let check_link = |entry: Option<u16>, field: &'static str, value: u16| {
            if value == NONE || usize::from(value) < e_count {
                Ok(())
            } else {
                Err(VfsError::EntryIndexOutOfRange {
                    entry,
                    field,
                    value,
                    count: dat.entry_count,
                })
            }
        };
        check_link(None, "firstChild", root.first_child)?;
        for (i, e) in entries.iter().enumerate() {
            let id = u16::try_from(i).ok();
            check_link(id, "firstChild", e.first_child)?;
            check_link(id, "nextSibling", e.next_sibling)?;
            if !e.is_dir() && usize::from(e.word()) >= w_count {
                return Err(VfsError::WordIndexOutOfRange {
                    entry: id.unwrap_or(NONE),
                    word: e.word(),
                    count: dat.word_count,
                });
            }
        }

        // Walk from the root; every entry may be reached once only (this also rules out cycles). Each reachable
        // entry's full path length is its parent's + 1 + its name's, bounded by MAX_PATH_LEN.
        let mut parents = vec![None; e_count];
        let mut reachable = vec![false; e_count];
        let mut path_lens = vec![0usize; e_count];
        let mut stack: Vec<(u16, Option<u16>)> = vec![(root.first_child, None)];
        while let Some((first, parent)) = stack.pop() {
            let prefix_len = match parent {
                Some(p) => path_lens.get(usize::from(p)).copied().unwrap_or(0) + 1,
                None => 0,
            };
            let mut i = first;
            while i != NONE {
                let seen =
                    reachable
                        .get_mut(usize::from(i))
                        .ok_or(VfsError::EntryIndexOutOfRange {
                            entry: parent,
                            field: "nextSibling",
                            value: i,
                            count: dat.entry_count,
                        })?;
                if *seen {
                    return Err(VfsError::EntryReachedTwice { entry: i });
                }
                *seen = true;
                if let Some(p) = parents.get_mut(usize::from(i)) {
                    *p = parent;
                }
                let name_len = name_ranges
                    .get(usize::from(i))
                    .map_or(0, |&(s, e)| usize_from(e.saturating_sub(s)));
                let len = prefix_len + name_len;
                if len > MAX_PATH_LEN {
                    return Err(VfsError::PathTooLong { entry: i, len });
                }
                if let Some(l) = path_lens.get_mut(usize::from(i)) {
                    *l = len;
                }
                let e = entries.get(usize::from(i)).copied().unwrap_or(RawEntry {
                    name_offset: 0,
                    next_sibling: NONE,
                    first_child: NONE,
                    word_index: 0,
                });
                if e.is_dir() {
                    stack.push((e.first_child, Some(i)));
                }
                i = e.next_sibling;
            }
        }

        Ok(Self {
            dat,
            root,
            entries,
            words,
            names,
            name_ranges,
            parents,
            reachable,
        })
    }

    pub fn dat(&self) -> &VfsDat {
        &self.dat
    }

    pub fn root(&self) -> &RawEntry {
        &self.root
    }

    /// All entries as stored.
    pub fn entries(&self) -> &[RawEntry] {
        &self.entries
    }

    /// `entryWords`: central-directory offsets, relative to the start of the central directory.
    pub fn words(&self) -> &[u32] {
        &self.words
    }

    /// The names block.
    pub fn names(&self) -> &[u8] {
        &self.names
    }

    pub fn entry(&self, id: NodeId) -> Option<&RawEntry> {
        self.entries.get(usize::from(id.0))
    }

    /// The entry's name (validated UTF-8 when parsed).
    pub fn name(&self, id: NodeId) -> &str {
        self.name_bytes(id)
            .and_then(|b| std::str::from_utf8(b).ok())
            .unwrap_or("")
    }

    fn name_bytes(&self, id: NodeId) -> Option<&[u8]> {
        let &(start, end) = self.name_ranges.get(usize::from(id.0))?;
        self.names.get(usize_from(start)..usize_from(end))
    }

    pub fn kind(&self, id: NodeId) -> Option<NodeKind> {
        let e = self.entry(id)?;
        Some(if e.is_dir() {
            NodeKind::Dir
        } else {
            NodeKind::File { word: e.word() }
        })
    }

    pub fn is_dir(&self, id: NodeId) -> bool {
        matches!(self.kind(id), Some(NodeKind::Dir))
    }

    /// The parent directory (`None` for children of the root and for unreachable entries).
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.parents
            .get(usize::from(id.0))
            .copied()
            .flatten()
            .map(NodeId)
    }

    pub fn is_reachable(&self, id: NodeId) -> bool {
        self.reachable
            .get(usize::from(id.0))
            .copied()
            .unwrap_or(false)
    }

    /// Full path from the root, components joined with `/`: at most [`MAX_PATH_LEN`] bytes (checked when parsed).
    pub fn path(&self, id: NodeId) -> String {
        let mut parts = vec![self.name(id)];
        let mut cur = id;
        // Parents were set by a walk that visits each entry once, so this ends within `entries.len()` steps; the
        // parse-time path limit makes it at most 512.
        for _ in 0..self.entries.len() {
            match self.parent(cur) {
                Some(p) => {
                    parts.push(self.name(p));
                    cur = p;
                }
                None => break,
            }
        }
        parts.reverse();
        parts.join("/")
    }

    /// The children of `dir` (`None` = the root), in link order.
    pub fn children(&self, dir: Option<NodeId>) -> Children<'_> {
        let first = match dir {
            None => self.root.first_child,
            Some(id) => self.entry(id).map_or(NONE, |e| e.first_child),
        };
        Children {
            index: self,
            next: first,
            budget: self.entries.len(),
        }
    }

    /// Reachable file entries, in entry order.
    pub fn files(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.entries.iter().enumerate().filter_map(move |(i, e)| {
            let id = NodeId(u16::try_from(i).ok()?);
            (!e.is_dir() && self.is_reachable(id)).then_some(id)
        })
    }

    /// The word of a file entry: its central-directory offset relative to the start of the central directory.
    pub fn file_word(&self, id: NodeId) -> Option<u32> {
        match self.kind(id)? {
            NodeKind::File { word } => self.words.get(usize::from(word)).copied(),
            NodeKind::Dir => None,
        }
    }

    /// `PackedFileIndex::find` after the game's `normalizePath`: the entry the path ends on, file or directory.
    ///
    /// The path is cut at the first NUL, `/` becomes `\`, ASCII `A-Z` become lower case; it is split at every
    /// `\` (empty components included) and each component is matched exactly against the children of the
    /// previous one, first match in link order.
    pub fn find(&self, path: &str) -> Option<NodeId> {
        let bytes = path.as_bytes();
        let bytes = bytes.split(|&b| b == 0).next().unwrap_or(&[]);
        let normalized: Vec<u8> = bytes
            .iter()
            .map(|&b| {
                if b == b'/' {
                    b'\\'
                } else {
                    b.to_ascii_lowercase()
                }
            })
            .collect();
        let mut current: Option<NodeId> = None;
        for component in normalized.split(|&b| b == b'\\') {
            let found = self
                .children(current)
                .find(|&c| self.name_bytes(c) == Some(component))?;
            current = Some(found);
        }
        current
    }

    /// Byte accounting of the index (`docs/formats/vfs.md` §4.5): all zero for the ROM's index.
    pub fn accounting(&self) -> IndexAccounting {
        let mut word_uses = vec![0u32; self.words.len()];
        let mut name_used = vec![false; self.names.len()];
        let mut acc = IndexAccounting::default();
        for (i, e) in self.entries.iter().enumerate() {
            if !self.reachable.get(i).copied().unwrap_or(false) {
                acc.unreachable_entries += 1;
                continue;
            }
            if let Some(&(start, end)) = self.name_ranges.get(i)
                && let Some(r) = name_used.get_mut(usize_from(start)..=usize_from(end))
            {
                r.iter_mut().for_each(|b| *b = true);
            }
            if e.is_dir() {
                if e.word_index & 0x7FFF != DIR_WORD {
                    acc.dirs_without_dir_word += 1;
                }
            } else if let Some(u) = word_uses.get_mut(usize::from(e.word())) {
                *u += 1;
            }
        }
        acc.unused_words = word_uses.iter().filter(|&&u| u == 0).count();
        acc.shared_words = word_uses.iter().filter(|&&u| u > 1).count();
        acc.unused_name_bytes = name_used.iter().filter(|&&b| !b).count();
        acc
    }
}

/// Iterator over a directory's children (bounded by the entry count).
pub struct Children<'a> {
    index: &'a VfsIndex,
    next: u16,
    budget: usize,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        if self.next == NONE || self.budget == 0 {
            return None;
        }
        self.budget -= 1;
        let id = NodeId(self.next);
        self.next = self.index.entry(id).map_or(NONE, |e| e.next_sibling);
        Some(id)
    }
}
