//! Safe wrapper over the game's `PackedFileIndex::find` (`src/io/packed_file_index.cpp`), host-compiled by
//! `build.rs`.
//!
//! The game's code trusts its data: it walks `firstChild`/`nextSibling` links and `strcmp`s names with no bounds
//! checks, and copies the query into a 0x200-byte stack buffer. [`validate_vfs_index`] and the path check make
//! sure the inputs cannot make that code read out of bounds or loop forever. They decide nothing about the lookup
//! itself: on a valid index the result is whatever the game's code returns.

use std::ffi::CString;

use crate::OracleError;
#[cfg(tmds_oracle_game)]
use crate::ffi;

/// Longest path, in bytes, that fits `find`'s `char buf[0x200]` with its terminating NUL.
pub const FIND_PATH_MAX: usize = 0x1ff;

/// Size of a `PackedFileEntry` (`src/io/file_system.h`): four `u16`s.
const ENTRY_SIZE: usize = 8;
/// The "no entry" link value of `nextSibling` / `firstChild`.
const NO_ENTRY: u16 = 0xffff;

/// The three counts of `vfs.dat`: tree entries (without the root), `entryWords`, bytes of names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfsCounts {
    pub entries: u32,
    pub words: u32,
    pub names: u32,
}

impl VfsCounts {
    /// Range-checks the counts as `vfs.dat` gives them (C `int`s).
    fn from_ints([e, w, n]: [i32; 3]) -> Result<Self, OracleError> {
        // Entries are addressed by u16 links with 0xffff meaning none; words by the 15 bits of wordIndex; names
        // by a 17-bit offset. At least one name byte is needed for the terminating NUL.
        let check = |what: &'static str, value: i32, min: u32, max: u32| {
            u32::try_from(value)
                .ok()
                .filter(|v| (min..=max).contains(v))
                .ok_or(OracleError::CountOutOfRange {
                    what,
                    value,
                    min,
                    max,
                })
        };
        Ok(Self {
            entries: check("entry count", e, 0, 0xffff)?,
            words: check("word count", w, 0, 0x8000)?,
            names: check("names size", n, 1, 0x2_0000)?,
        })
    }

    /// The bytes `FileSystem::openZip` reads from `vfs.bin` for these counts: root, entries, words, names.
    pub fn vfs_bin_len(self) -> usize {
        ENTRY_SIZE
            + ENTRY_SIZE * self.entries as usize
            + 4 * self.words as usize
            + self.names as usize
    }
}

/// Checks that `vfs_bin` is safe to hand to the game's unchecked lookup code for `counts`:
/// exact length; every entry reachable from the root through `firstChild`/`nextSibling` exists, is reached once
/// (so every walk ends), and has its name offset (with bit 16 from `wordIndex & 0x8000`) inside the names; the
/// names end with a NUL so every `strcmp` stops inside them.
pub fn validate_vfs_index(vfs_bin: &[u8], counts: VfsCounts) -> Result<(), OracleError> {
    let expected = counts.vfs_bin_len();
    if vfs_bin.len() != expected {
        return Err(OracleError::VfsBinLength {
            expected,
            actual: vfs_bin.len(),
        });
    }
    if vfs_bin.last() != Some(&0) {
        return Err(OracleError::MalformedIndex(
            "the names block does not end with a NUL".into(),
        ));
    }
    let field = |entry: usize, i: usize| -> u16 {
        let at = entry * ENTRY_SIZE + 2 * i;
        u16::from_le_bytes([vfs_bin[at], vfs_bin[at + 1]])
    };
    let entries = counts.entries as usize;
    // Entry slot 0 is the root; entries[i] is slot i + 1.
    let mut reached = vec![false; entries];
    let mut chains = vec![(field(0, 2), "the root")];
    while let Some((first, parent)) = chains.pop() {
        let mut link = first;
        while link != NO_ENTRY {
            let i = usize::from(link);
            if i >= entries {
                return Err(OracleError::MalformedIndex(format!(
                    "link {i} below {parent} is past the {entries} entries"
                )));
            }
            if reached[i] {
                return Err(OracleError::MalformedIndex(format!(
                    "entry {i} is reached twice (a cycle or shared tail)"
                )));
            }
            reached[i] = true;
            let name = usize::from(field(i + 1, 0)) | (usize::from(field(i + 1, 3) & 0x8000) << 1);
            if name >= counts.names as usize {
                return Err(OracleError::MalformedIndex(format!(
                    "entry {i}'s name offset {name:#x} is past the {:#x} name bytes",
                    counts.names
                )));
            }
            let child = field(i + 1, 2);
            if child != NO_ENTRY {
                chains.push((child, "an entry"));
            }
            link = field(i + 1, 1);
        }
    }
    Ok(())
}

/// The path as the C string `find` receives, if it fits its buffer.
fn find_path(path: &[u8]) -> Result<CString, OracleError> {
    if path.len() > FIND_PATH_MAX {
        return Err(OracleError::BadPath(format!(
            "{} bytes is longer than find's buffer allows ({FIND_PATH_MAX})",
            path.len()
        )));
    }
    CString::new(path).map_err(|_| OracleError::BadPath("contains a NUL byte".into()))
}

#[cfg(tmds_oracle_game)]
type Inner = ffi::Index;
/// Uninhabited without the game code: a [`GameIndex`] cannot exist then.
#[cfg(not(tmds_oracle_game))]
enum Inner {}

/// The game's `PackedFileIndex`, loaded from `vfs.bin`/`vfs.dat` the way `FileSystem::openZip` loads it.
pub struct GameIndex {
    inner: Inner,
    counts: VfsCounts,
}

impl GameIndex {
    /// Parses `vfs.dat` with the game's `sscanf("%d, %d, %d\n")`, checks `vfs_bin` with [`validate_vfs_index`],
    /// then fills the game's index in `openZip`'s order.
    pub fn load(vfs_bin: &[u8], vfs_dat: &[u8]) -> Result<Self, OracleError> {
        #[cfg(tmds_oracle_game)]
        {
            let (fields, ints) = ffi::vfs_dat_counts(vfs_dat);
            if fields != 3 {
                return Err(OracleError::BadVfsDat { fields });
            }
            let counts = VfsCounts::from_ints(ints)?;
            validate_vfs_index(vfs_bin, counts)?;
            let inner = ffi::Index::load(vfs_bin, ints).ok_or_else(|| {
                OracleError::MalformedIndex("the game's index could not be allocated".into())
            })?;
            Ok(Self { inner, counts })
        }
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = (vfs_bin, vfs_dat, VfsCounts::from_ints);
            Err(OracleError::NotBuilt)
        }
    }

    /// The counts read from `vfs.dat`.
    pub fn counts(&self) -> VfsCounts {
        self.counts
    }

    /// The game's `PackedFileIndex::find(path)`: the index into `entryWords` of the word it returns, or `None`
    /// when it returns null. `find` does no normalisation: the game's callers lower-case the path and turn `/`
    /// into `\` first (`FileSystem::open` and friends, `src/io/file_system.cpp`).
    ///
    /// For a directory the game returns `&entryWords[0x7fff]` (directories store `wordIndex` 0x7fff), which is
    /// past the table: that is reported as `Some(0x7fff)`, and [`entry_word`](Self::entry_word) gives `None` for it.
    pub fn find(&self, path: &str) -> Result<Option<u32>, OracleError> {
        self.find_bytes(path.as_bytes())
    }

    /// [`find`](Self::find) for a path given as bytes.
    pub fn find_bytes(&self, path: &[u8]) -> Result<Option<u32>, OracleError> {
        let path = find_path(path)?;
        #[cfg(tmds_oracle_game)]
        {
            Ok(self.inner.find(&path))
        }
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = path;
            match self.inner {}
        }
    }

    /// `entryWords[word_index]` as the game stores it (the entry's central directory offset, relative to the
    /// start of the zip's central directory), or `None` past the table.
    pub fn entry_word(&self, word_index: u32) -> Option<u32> {
        if word_index >= self.counts.words {
            return None;
        }
        #[cfg(tmds_oracle_game)]
        {
            Some(self.inner.word(word_index))
        }
        #[cfg(not(tmds_oracle_game))]
        {
            match self.inner {}
        }
    }
}

/// The game's own `normalizePath` (`src/io/file_system.cpp`) applied to `path`: what `FileSystem::open`, `exists`
/// and `getFileSize` do to a path after copying it and before `find`. The copy into their `char buf[0x80]` (which
/// truncates at 0x80 bytes) is theirs, not `normalizePath`'s, and is not run here.
///
/// `path` is a C string for the game: an interior NUL is rejected ([`OracleError::BadPath`]).
pub fn game_normalize_path(path: &[u8]) -> Result<Vec<u8>, OracleError> {
    let c = CString::new(path).map_err(|_| OracleError::BadPath("contains a NUL byte".into()))?;
    #[cfg(tmds_oracle_game)]
    {
        let mut buf = c.into_bytes_with_nul();
        ffi::normalize_path(&mut buf);
        buf.pop();
        Ok(buf)
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = c;
        Err(OracleError::NotBuilt)
    }
}

/// One-shot form of [`GameIndex::find`]: loads the index from `vfs.bin`/`vfs.dat`, then looks up `path`.
pub fn game_find(vfs_bin: &[u8], vfs_dat: &str, path: &str) -> Result<Option<u32>, OracleError> {
    GameIndex::load(vfs_bin, vfs_dat.as_bytes())?.find(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic index (our own bytes): root -> "a" (dir) -> "b" (file, word 0); root -> "c" (file, word 1).
    fn synthetic() -> (Vec<u8>, VfsCounts) {
        let names = b"a\0b\0c\0";
        let entries: [[u16; 4]; 3] = [
            [0, 2, 1, 0x7fff],          // 0: "a", next "c", child "b"
            [2, NO_ENTRY, NO_ENTRY, 0], // 1: "b"
            [4, NO_ENTRY, NO_ENTRY, 1], // 2: "c"
        ];
        let mut bin = Vec::new();
        for v in [0u16, NO_ENTRY, 0, NO_ENTRY] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        for e in entries {
            for v in e {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        bin.extend_from_slice(&10u32.to_le_bytes());
        bin.extend_from_slice(&20u32.to_le_bytes());
        bin.extend_from_slice(names);
        (
            bin,
            VfsCounts {
                entries: 3,
                words: 2,
                names: names.len() as u32,
            },
        )
    }

    fn set_u16(bin: &mut [u8], at: usize, v: u16) {
        bin[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn synthetic_index_is_valid() {
        let (bin, counts) = synthetic();
        assert_eq!(validate_vfs_index(&bin, counts), Ok(()));
    }

    #[test]
    fn rejects_wrong_length() {
        let (bin, counts) = synthetic();
        for len in 0..bin.len() {
            assert!(matches!(
                validate_vfs_index(&bin[..len], counts),
                Err(OracleError::VfsBinLength { .. })
            ));
        }
    }

    #[test]
    fn rejects_out_of_range_link() {
        let (mut bin, counts) = synthetic();
        set_u16(&mut bin, 8 + 2, 3); // entry 0's nextSibling -> 3 (only 0..3 exist)
        assert!(matches!(
            validate_vfs_index(&bin, counts),
            Err(OracleError::MalformedIndex(_))
        ));
    }

    #[test]
    fn rejects_cycle() {
        let (mut bin, counts) = synthetic();
        set_u16(&mut bin, 8 + 8 + 2, 1); // entry 1's nextSibling -> itself
        assert!(matches!(
            validate_vfs_index(&bin, counts),
            Err(OracleError::MalformedIndex(_))
        ));
    }

    #[test]
    fn rejects_name_offset_past_names() {
        let (mut bin, counts) = synthetic();
        set_u16(&mut bin, 8 + 16, 6); // entry 2's name at offset 6 (names are 6 bytes)
        assert!(matches!(
            validate_vfs_index(&bin, counts),
            Err(OracleError::MalformedIndex(_))
        ));
        let (mut bin, counts) = synthetic();
        set_u16(&mut bin, 8 + 16 + 6, 0x8001); // entry 2's bit 16 of the name offset set
        assert!(matches!(
            validate_vfs_index(&bin, counts),
            Err(OracleError::MalformedIndex(_))
        ));
    }

    #[test]
    fn rejects_unterminated_names() {
        let (mut bin, counts) = synthetic();
        let last = bin.len() - 1;
        bin[last] = b'x';
        assert!(matches!(
            validate_vfs_index(&bin, counts),
            Err(OracleError::MalformedIndex(_))
        ));
    }

    #[test]
    fn count_ranges() {
        assert!(VfsCounts::from_ints([3716, 3457, 64734]).is_ok());
        assert!(VfsCounts::from_ints([-1, 1, 1]).is_err());
        assert!(VfsCounts::from_ints([0x1_0000, 1, 1]).is_err());
        assert!(VfsCounts::from_ints([1, 0x8001, 1]).is_err());
        assert!(VfsCounts::from_ints([1, 1, 0]).is_err());
        assert!(VfsCounts::from_ints([1, 1, 0x2_0001]).is_err());
    }

    #[test]
    fn path_limits() {
        assert!(find_path(&[b'a'; FIND_PATH_MAX]).is_ok());
        assert!(matches!(
            find_path(&[b'a'; FIND_PATH_MAX + 1]),
            Err(OracleError::BadPath(_))
        ));
        assert!(matches!(find_path(b"a\0b"), Err(OracleError::BadPath(_))));
    }

    #[test]
    fn normalize_rejects_nul_and_reports_not_built() {
        assert!(matches!(
            game_normalize_path(b"a\0b"),
            Err(OracleError::BadPath(_))
        ));
        let result = game_normalize_path(b"A/b");
        if crate::game_code_built() {
            assert_eq!(result, Ok(b"a\\b".to_vec()));
        } else {
            assert_eq!(result, Err(OracleError::NotBuilt));
        }
    }

    #[test]
    fn not_built_is_an_error() {
        let (bin, _) = synthetic();
        let result = game_find(&bin, "3, 2, 6", "c");
        if crate::game_code_built() {
            assert_eq!(result, Ok(Some(1)));
        } else {
            assert_eq!(result, Err(OracleError::NotBuilt));
        }
    }
}
