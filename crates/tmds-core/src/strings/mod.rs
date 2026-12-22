//! The game's texts: `tokens.dat` (names, hash buckets) and the `.str` files (texts per part and language), as
//! `TextTable` reads them. Spec: `docs/formats/strings.md`.
//!
//! - [`Tokens::parse`]: header, bucket sizes and the name records, with every decoder rule of spec §2 checked
//!   (bucket sizes sum to the blob, boundaries on records, parts 0..2, part counts, each record in its hash's
//!   bucket). L1: every byte of the blob belongs to a record.
//! - [`Tokens::find_id`]: the game's `textTableFindId`, with the walk bounded to the bucket (spec §3).
//! - [`parse_str`] / [`TextTable`]: the `.str` texts of a part, assigned to text numbers as `textTableReadPart` does.
//! - [`Language`], [`Part`], [`region_from_sku`], [`default_language`]: paths and the language rules (spec §5).
//! - Texts are bytes; [`latin1`] decodes them (spec §6).
//!
//! ```no_run
//! # fn demo(tokens: &[u8], common: &[u8], front: &[u8]) -> Result<(), tmds_core::strings::StringsError> {
//! use tmds_core::strings::{Part, TextTable, Tokens, latin1};
//! let mut table = TextTable::new(Tokens::parse(tokens)?);
//! table.load_part(Part::Common, common)?;
//! table.load_part(Part::FrontEnd, front)?;
//! println!("{}", latin1(table.get(b"sta_tp_straight")));
//! # Ok(()) }
//! ```

use crate::bytes;

/// The only strings folder the main program uses (`stringsFolder`).
pub const FOLDER: &str = "strings/Main";
/// Size of the `tokens.dat` header: three (u16 count, u32 size) pairs and 256 u16 bucket sizes.
pub const TOKENS_HEADER_SIZE: usize = 0x212;
/// Number of hash buckets.
pub const BUCKETS: usize = 256;
/// The name blob's largest size: the game keeps bucket offsets in `u16`.
pub const MAX_BLOB: usize = 0xFFFF;
/// The region when `raw:sku.bin` does not open (the constructor's value). The supported ROM has no `sku.bin`.
pub const REGION_WITHOUT_SKU: u32 = 1;

/// Errors from `tokens.dat` and `.str` files.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StringsError {
    #[error("{what}: {len} bytes at {offset:#x} are past the end of the data ({size} bytes)")]
    OutOfBounds {
        what: &'static str,
        offset: usize,
        len: usize,
        size: usize,
    },
    #[error("name blob is {len} bytes; the game's u16 offsets allow at most {MAX_BLOB}")]
    BlobTooLarge { len: usize },
    #[error("bucket sizes sum to {sum}, the name blob is {len} bytes")]
    BucketSum { sum: usize, len: usize },
    #[error("record at blob offset {offset:#x} has no NUL before the end of the blob")]
    Unterminated { offset: usize },
    #[error("bucket {bucket} starts at blob offset {offset:#x}, which is not a record boundary")]
    BucketBoundary { bucket: usize, offset: usize },
    #[error("record {id} (blob offset {offset:#x}) has part byte {part}, expected 0..2")]
    BadPart { id: usize, offset: usize, part: u8 },
    #[error("part {part}: {found} records, tokens.dat says {expected}")]
    PartCount {
        part: usize,
        found: usize,
        expected: u16,
    },
    #[error("record {id} hashes to bucket {hash} but is stored in bucket {bucket}")]
    WrongBucket { id: usize, hash: u8, bucket: usize },
    #[error("{what}: {found} entries, expected {expected}")]
    EntryCount {
        what: &'static str,
        found: usize,
        expected: usize,
    },
    #[error("{what}: {trailing} trailing bytes at {offset:#x}")]
    TrailingBytes {
        what: &'static str,
        offset: usize,
        trailing: usize,
    },
    #[error("part {part}: texts need {needed} buffer bytes, tokens.dat reserves {reserved}")]
    BufferOverflow {
        part: usize,
        needed: u64,
        reserved: u32,
    },
}

/// The three parts (`stringPartFolders`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Common,
    FrontEnd,
    BackEnd,
}

impl Part {
    /// All, by number.
    pub const ALL: [Self; 3] = [Self::Common, Self::FrontEnd, Self::BackEnd];

    /// The part byte / number.
    #[must_use]
    pub fn number(self) -> u8 {
        self as u8
    }

    /// From the part byte.
    #[must_use]
    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n)).copied()
    }

    /// The folder under [`FOLDER`].
    #[must_use]
    pub fn folder(self) -> &'static str {
        match self {
            Self::Common => "Common",
            Self::FrontEnd => "FrontEnd",
            Self::BackEnd => "BackEnd",
        }
    }
}

/// The six text languages (`languageCodes`), by number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Language {
    Gb,
    Us,
    Fr,
    It,
    De,
    Es,
}

impl Language {
    /// All, by number.
    pub const ALL: [Self; 6] = [Self::Gb, Self::Us, Self::Fr, Self::It, Self::De, Self::Es];

    /// The file code (`gb`, `us`, ...).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Gb => "gb",
            Self::Us => "us",
            Self::Fr => "fr",
            Self::It => "it",
            Self::De => "de",
            Self::Es => "es",
        }
    }

    /// From a code, ASCII case ignored.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(code))
    }

    /// An English name for menus.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Gb => "English (UK)",
            Self::Us => "English (US)",
            Self::Fr => "French",
            Self::It => "Italian",
            Self::De => "German",
            Self::Es => "Spanish",
        }
    }
}

/// `strings/Main/tokens.dat`.
#[must_use]
pub fn tokens_path() -> String {
    format!("{FOLDER}/tokens.dat")
}

/// `strings/Main/<part>/<lang>.str`.
#[must_use]
pub fn str_path(part: Part, language: Language) -> String {
    format!("{FOLDER}/{}/{}.str", part.folder(), language.code())
}

/// `Application::readRegion`: `None` when `raw:sku.bin` does not open → [`REGION_WITHOUT_SKU`]; otherwise its first
/// (at most 8) bytes as a C string: `eu` → 0, `us` → 1, anything else → 0.
#[must_use]
pub fn region_from_sku(sku: Option<&[u8]>) -> u32 {
    let Some(b) = sku else {
        return REGION_WITHOUT_SKU;
    };
    let b = b.get(..b.len().min(8)).unwrap_or(b);
    match c_str(b) {
        b"us" => 1,
        _ => 0,
    }
}

/// `textTableDefaultLanguage`: the language for the console's language value (the game's numbering from
/// `OwnerInfo`: 0 English/other, 2 French, 3 German, 4 Italian, 5 Spanish, 6 Chinese, 7 Japanese) in a region.
#[must_use]
pub fn default_language(region: u32, console: u32) -> Language {
    match (region, console) {
        (0, 2) | (1, 2) => Language::Fr,
        (0, 3) => Language::De,
        (0, 4) => Language::It,
        (0, 5) | (1, 5) => Language::Es,
        (1, _) => Language::Us,
        _ => Language::Gb,
    }
}

/// `textTableHasConsoleLanguage`: whether the region has texts in the console's language (else the game shows its
/// language select).
#[must_use]
pub fn has_console_language(region: u32, console: u32) -> bool {
    matches!((region, console), (0, 0 | 2 | 3 | 4 | 5) | (1, 0 | 2 | 5))
}

/// `textNameHash`: djb2 over the bytes ANDed with 0xDF, low 8 bits (stops at a NUL).
#[must_use]
pub fn name_hash(name: &[u8]) -> u8 {
    let mut h: u32 = 0x1505;
    for &c in c_str(name) {
        h = u32::from(c & 0xDF).wrapping_add(h.wrapping_add(h << 5));
    }
    (h & 0xFF) as u8
}

/// `textNameEquals`: byte by byte with both sides ANDed with 0xDF, equal when the candidate's NUL is reached. The
/// query is a C string; bytes past its end are taken as NUL. The game reads on past the query's NUL when the
/// candidate has a space there (undefined, strings.md §3); with this model a candidate continuing only with spaces
/// matches (`"ab "` matches `"ab"`) and any other byte does not (`"ab cd"`). No ROM name has a space.
#[must_use]
pub fn names_equal(candidate: &[u8], query: &[u8]) -> bool {
    let q = c_str(query);
    let mut i = 0;
    loop {
        let b = candidate.get(i).copied().unwrap_or(0);
        let a = q.get(i).copied().unwrap_or(0);
        if b & 0xDF != a & 0xDF {
            return false;
        }
        if b == 0 {
            return true;
        }
        i += 1;
    }
}

fn c_str(b: &[u8]) -> &[u8] {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b.get(..end).unwrap_or(b)
}

/// Bytes → text, one code point per byte (Latin-1, spec §6).
#[must_use]
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// One name record of the blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The part byte.
    pub part: Part,
    /// The name bytes (no NUL).
    pub name: Vec<u8>,
    /// Offset of the part byte in the blob.
    pub offset: usize,
    /// The bucket it is stored in (= its name's hash).
    pub bucket: u8,
}

/// A parsed `tokens.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tokens {
    /// Texts per part (`partCounts`).
    pub part_counts: [u16; 3],
    /// Buffer bytes reserved per part (`partSizes`).
    pub part_sizes: [u32; 3],
    /// Byte size of each bucket's records.
    pub bucket_bytes: [u16; BUCKETS],
    /// The records; a record's index is its text number.
    pub records: Vec<Record>,
    bucket_offsets: [u16; BUCKETS],
    bucket_first_ids: [u16; BUCKETS],
    /// For each part, the text numbers of its records in blob order (the `.str` order).
    part_ids: [Vec<usize>; 3],
    blob_len: usize,
}

impl Tokens {
    /// Parses `tokens.dat` and checks the decoder rules of spec §2.
    ///
    /// # Errors
    /// [`StringsError`] for the first rule broken.
    pub fn parse(data: &[u8]) -> Result<Self, StringsError> {
        let oob = |offset: usize, len: usize| StringsError::OutOfBounds {
            what: "tokens.dat header",
            offset,
            len,
            size: data.len(),
        };
        if data.len() < TOKENS_HEADER_SIZE {
            return Err(oob(0, TOKENS_HEADER_SIZE));
        }
        let mut part_counts = [0u16; 3];
        let mut part_sizes = [0u32; 3];
        for p in 0..3 {
            part_counts[p] = bytes::u16_at(data, 6 * p).ok_or_else(|| oob(6 * p, 2))?;
            part_sizes[p] = bytes::u32_at(data, 6 * p + 2).ok_or_else(|| oob(6 * p + 2, 4))?;
        }
        let mut bucket_bytes = [0u16; BUCKETS];
        for (b, v) in bucket_bytes.iter_mut().enumerate() {
            *v = bytes::u16_at(data, 0x12 + 2 * b).ok_or_else(|| oob(0x12 + 2 * b, 2))?;
        }
        let blob = data.get(TOKENS_HEADER_SIZE..).unwrap_or(&[]);
        if blob.len() > MAX_BLOB {
            return Err(StringsError::BlobTooLarge { len: blob.len() });
        }
        let sum: usize = bucket_bytes.iter().map(|&b| usize::from(b)).sum();
        if sum != blob.len() {
            return Err(StringsError::BucketSum {
                sum,
                len: blob.len(),
            });
        }
        // Records: part byte + name + NUL, so at least 2 bytes each.
        let mut records = Vec::with_capacity(blob.len() / 2);
        let mut is_start = vec![false; blob.len() + 1];
        let mut at = 0;
        while at < blob.len() {
            let part_byte = blob[at];
            let nul = blob
                .get(at + 1..)
                .and_then(|r| r.iter().position(|&c| c == 0))
                .ok_or(StringsError::Unterminated { offset: at })?;
            let name = blob.get(at + 1..at + 1 + nul).unwrap_or(&[]).to_vec();
            let id = records.len();
            let part = Part::from_number(part_byte).ok_or(StringsError::BadPart {
                id,
                offset: at,
                part: part_byte,
            })?;
            is_start[at] = true;
            records.push(Record {
                part,
                name,
                offset: at,
                bucket: 0,
            });
            at += nul + 2;
        }
        is_start[blob.len()] = true;
        let mut bucket_offsets = [0u16; BUCKETS];
        let mut bucket_first_ids = [0u16; BUCKETS];
        let mut off = 0usize;
        let mut id = 0usize;
        for b in 0..BUCKETS {
            if !is_start[off] {
                return Err(StringsError::BucketBoundary {
                    bucket: b,
                    offset: off,
                });
            }
            // Both fit u16: off ≤ blob.len() ≤ MAX_BLOB, id ≤ records ≤ blob.len() / 2.
            bucket_offsets[b] = off as u16;
            bucket_first_ids[b] = id as u16;
            let end = off + usize::from(bucket_bytes[b]);
            while let Some(r) = records.get_mut(id).filter(|r| r.offset < end) {
                let hash = name_hash(&r.name);
                if usize::from(hash) != b {
                    return Err(StringsError::WrongBucket {
                        id,
                        hash,
                        bucket: b,
                    });
                }
                r.bucket = hash;
                id += 1;
            }
            off = end;
        }
        let mut part_ids: [Vec<usize>; 3] = Default::default();
        for (i, r) in records.iter().enumerate() {
            part_ids[usize::from(r.part.number())].push(i);
        }
        for p in 0..3 {
            if part_ids[p].len() != usize::from(part_counts[p]) {
                return Err(StringsError::PartCount {
                    part: p,
                    found: part_ids[p].len(),
                    expected: part_counts[p],
                });
            }
        }
        Ok(Self {
            part_counts,
            part_sizes,
            bucket_bytes,
            records,
            bucket_offsets,
            bucket_first_ids,
            part_ids,
            blob_len: blob.len(),
        })
    }

    /// Size of the name blob.
    #[must_use]
    pub fn blob_len(&self) -> usize {
        self.blob_len
    }

    /// The blob offset and first text number of bucket `b`.
    #[must_use]
    pub fn bucket(&self, b: u8) -> (u16, u16) {
        (
            self.bucket_offsets[usize::from(b)],
            self.bucket_first_ids[usize::from(b)],
        )
    }

    /// The text numbers of part `p`'s records in blob order: the k-th entry of a `.str` file of that part is the
    /// text of the k-th of these.
    #[must_use]
    pub fn part_ids(&self, p: Part) -> &[usize] {
        &self.part_ids[usize::from(p.number())]
    }

    /// `textTableFindId` with the walk bounded to the name's bucket (spec §3): the bucket's records, then the one
    /// record starting right after the bucket (the game's extra comparison), if any. `None` for an empty name and
    /// for a miss.
    #[must_use]
    pub fn find_id(&self, name: &[u8]) -> Option<usize> {
        let name = c_str(name);
        if name.is_empty() {
            return None;
        }
        let b = name_hash(name);
        let (off, first) = self.bucket(b);
        let end = usize::from(off) + usize::from(self.bucket_bytes[usize::from(b)]);
        let mut id = usize::from(first);
        while let Some(r) = self.records.get(id) {
            if names_equal(&r.name, name) {
                return Some(id);
            }
            if r.offset >= end || name_hash(&r.name) != b {
                // The record after the bucket (or a misplaced one, which `parse` rejects): the game stops here.
                return None;
            }
            id += 1;
        }
        // No record after the bucket: the game would read past `names`.
        None
    }
}

/// Reads a `.str` file of part `p` as `textTableReadPart` does, with the decoder rules of spec §4: exactly
/// `partCounts[p]` entries, no trailing bytes, `Σ (len + 1) ≤ partSizes[p]`. Returns the texts in file order.
///
/// # Errors
/// [`StringsError`] for the first rule broken.
pub fn parse_str(data: &[u8], tokens: &Tokens, p: Part) -> Result<Vec<Vec<u8>>, StringsError> {
    let pi = usize::from(p.number());
    let expected = usize::from(tokens.part_counts[pi]);
    let mut texts = Vec::with_capacity(expected.min(data.len() / 2));
    let mut at = 0usize;
    let mut needed = 0u64;
    while texts.len() < expected {
        let len = bytes::u16_at(data, at).ok_or(StringsError::EntryCount {
            what: ".str entries",
            found: texts.len(),
            expected,
        })?;
        let text =
            bytes::slice(data, at + 2, usize::from(len)).ok_or(StringsError::OutOfBounds {
                what: ".str text",
                offset: at + 2,
                len: usize::from(len),
                size: data.len(),
            })?;
        needed += u64::from(len) + 1;
        texts.push(text.to_vec());
        at += 2 + usize::from(len);
    }
    if at != data.len() {
        return Err(StringsError::TrailingBytes {
            what: ".str",
            offset: at,
            trailing: data.len() - at,
        });
    }
    let reserved = tokens.part_sizes[pi];
    if needed > u64::from(reserved) {
        return Err(StringsError::BufferOverflow {
            part: pi,
            needed,
            reserved,
        });
    }
    Ok(texts)
}

/// Names and the texts loaded so far, by text number (`TextTable`'s `texts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextTable {
    tokens: Tokens,
    texts: Vec<Option<Vec<u8>>>,
}

impl TextTable {
    /// A table with no texts loaded.
    #[must_use]
    pub fn new(tokens: Tokens) -> Self {
        let n = tokens.records.len();
        Self {
            tokens,
            texts: vec![None; n],
        }
    }

    /// The names.
    #[must_use]
    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// Loads part `p`'s texts from its `.str` bytes (replacing that part's texts). The game loads Common plus one
    /// other part at a time; a viewer may load all three, since each text belongs to one part.
    ///
    /// # Errors
    /// As [`parse_str`].
    pub fn load_part(&mut self, p: Part, data: &[u8]) -> Result<(), StringsError> {
        let texts = parse_str(data, &self.tokens, p)?;
        for (&id, text) in self.tokens.part_ids(p).iter().zip(texts) {
            if let Some(slot) = self.texts.get_mut(id) {
                *slot = Some(text);
            }
        }
        Ok(())
    }

    /// `textTableGetText`: the text of a number, `""` for a number without a loaded text.
    #[must_use]
    pub fn text(&self, id: usize) -> &[u8] {
        self.texts
            .get(id)
            .and_then(Option::as_deref)
            .unwrap_or_default()
    }

    /// Whether text `id` is loaded.
    #[must_use]
    pub fn is_loaded(&self, id: usize) -> bool {
        self.texts.get(id).is_some_and(Option::is_some)
    }

    /// The text of a name (`textTableGetText(textTableFindId(name))`): `""` for a miss.
    #[must_use]
    pub fn get(&self, name: &[u8]) -> &[u8] {
        self.tokens.find_id(name).map_or(&[], |id| self.text(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_not_uppercasing() {
        assert_eq!(name_hash(b"abc"), name_hash(b"ABC"));
        // '0' & 0xDF = 0x10, 'p' & 0xDF = 'P' = 0x50: different from '0'.
        assert_ne!(name_hash(b"0"), name_hash(b"p"));
        assert_eq!(name_hash(b""), 0x05);
        assert_eq!(name_hash(b"a\0junk"), name_hash(b"a"));
    }

    #[test]
    fn equality_quirks() {
        assert!(names_equal(b"ab", b"AB"));
        assert!(names_equal(b"ab", b"ab cd"));
        assert!(!names_equal(b"ab", b"abc"));
        assert!(!names_equal(b"abc", b"ab"));
        // D4: past the query's NUL (undefined in the game) bytes count as NUL: trailing spaces of the candidate
        // match, anything else does not.
        assert!(names_equal(b"ab ", b"ab"));
        assert!(names_equal(b"ab  ", b"ab"));
        assert!(!names_equal(b"ab cd", b"ab"));
        assert!(!names_equal(b"ab c", b"ab\0c"));
    }

    #[test]
    fn language_rules() {
        assert_eq!(region_from_sku(None), 1);
        assert_eq!(region_from_sku(Some(b"us")), 1);
        assert_eq!(region_from_sku(Some(b"eu")), 0);
        assert_eq!(region_from_sku(Some(b"us\0x")), 1);
        assert_eq!(region_from_sku(Some(b"usa")), 0);
        assert_eq!(default_language(1, 0), Language::Us);
        assert_eq!(default_language(1, 3), Language::Us);
        assert_eq!(default_language(0, 3), Language::De);
        assert_eq!(default_language(0, 4), Language::It);
        assert_eq!(default_language(0, 7), Language::Gb);
        assert_eq!(default_language(2, 2), Language::Gb);
        assert!(has_console_language(1, 0));
        assert!(!has_console_language(1, 3));
        assert!(has_console_language(0, 4));
        assert_eq!(
            str_path(Part::FrontEnd, Language::Fr),
            "strings/Main/FrontEnd/fr.str"
        );
        assert_eq!(Language::from_code("US"), Some(Language::Us));
        assert_eq!(latin1(&[0x41, 0xE9]), "Aé");
    }
}
