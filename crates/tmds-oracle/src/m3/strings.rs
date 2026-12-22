//! The game's text table on the host (see [`crate::m3`]): `TextTable::loadTokens`, `textTableLoad`,
//! `textTableFindId`, `textTableGetText`, `textNameHash`, on registered `strings/Main` files.
//!
//! # The input gate
//!
//! The game's code trusts its files. [`check_tokens`] refuses a `tokens.dat` the game's walks would run off
//! (shorter than its header, a blob over 0xFFFF bytes, a record without its NUL, a bucket boundary inside a record,
//! a part byte above 2, a part whose record count is not its `partCounts`). [`GameTextTable::load`] refuses a load
//! whose buffer size the game's `u32` sum would wrap or that exceeds [`MAX_TEXT_BUFFER`] ([`text_buffer_size`]), and
//! one whose texts would not fit that buffer. [`GameTextTable::find_id`] first follows the game's
//! walk record by record with the game's own `textNameEquals` and `textNameHash` and refuses a query whose walk
//! would run out of records before it stops at a match or at a record of another hash (the game then reads past
//! `names`, `docs/formats/strings.md` 3); it pads every query with NUL bytes (the game's comparison may read past
//! the query's NUL). The gate decides nothing about a result: what it lets through runs unchanged.

use crate::error::OracleError;

/// `tokens.dat`'s header size.
pub const TOKENS_HEADER: usize = 0x212;

/// One record of the name blob, as the gate reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRecord {
    /// Offset of the part byte in the blob.
    pub offset: usize,
    /// The part byte.
    pub part: u8,
    /// The name (no NUL).
    pub name: Vec<u8>,
}

/// What the game's `TextTable` holds after `loadTokens` (and a load).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextHeader {
    pub region: i32,
    pub language: i32,
    pub loaded_part: i32,
    pub loaded_language: i32,
    pub part_sizes: [u32; 3],
    pub part_counts: [u32; 3],
    pub bucket_offsets: [u16; 256],
    pub bucket_first_ids: [u16; 256],
}

fn reject(why: String) -> OracleError {
    OracleError::StringsRejected(why)
}

/// The records of a `tokens.dat` the game can read safely (see the module documentation), in blob order.
pub fn check_tokens(data: &[u8]) -> Result<Vec<GateRecord>, String> {
    let blob = data
        .get(TOKENS_HEADER..)
        .ok_or_else(|| format!("{} bytes, shorter than the 0x212-byte header", data.len()))?;
    if blob.len() > 0xFFFF {
        return Err(format!(
            "blob of {} bytes: the game's offsets are u16",
            blob.len()
        ));
    }
    let u16_at = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
    let counts: [u16; 3] = std::array::from_fn(|p| u16_at(6 * p));
    let mut records = Vec::new();
    let mut starts = vec![false; blob.len() + 1];
    let mut at = 0;
    while at < blob.len() {
        let nul = blob[at + 1..]
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| format!("record at {at:#x} has no NUL"))?;
        let part = blob[at];
        if part > 2 {
            return Err(format!("record at {at:#x} has part byte {part}"));
        }
        starts[at] = true;
        records.push(GateRecord {
            offset: at,
            part,
            name: blob[at + 1..at + 1 + nul].to_vec(),
        });
        at += nul + 2;
    }
    starts[blob.len()] = true;
    let mut off = 0usize;
    for b in 0..256 {
        if !starts.get(off).copied().unwrap_or(false) {
            return Err(format!(
                "bucket {b} starts at {off:#x}, not a record boundary"
            ));
        }
        off += usize::from(u16_at(0x12 + 2 * b));
    }
    if !starts.get(off).copied().unwrap_or(false) {
        return Err(format!(
            "the last bucket ends at {off:#x}, not a record boundary of the {}-byte blob",
            blob.len()
        ));
    }
    for p in 0..3u8 {
        let n = records.iter().filter(|r| r.part == p).count();
        if n != usize::from(counts[usize::from(p)]) {
            return Err(format!(
                "part {p}: {n} records, partCounts says {}",
                counts[usize::from(p)]
            ));
        }
    }
    Ok(records)
}

/// The largest text buffer the oracle lets the game allocate (the ROM's largest is 718 + 9 253 bytes): a larger
/// `new char[]` could throw `bad_alloc`, which must not cross the glue's `extern "C"` functions.
pub const MAX_TEXT_BUFFER: u32 = 64 << 20;

/// The size of the buffer `textTableLoad(part)` allocates, computed as the game does: `partSizes[0]` for part 0,
/// else `partSizes[0] + partSizes[part]` in `u32` (where the game's sum wraps, the oracle refuses), capped at
/// [`MAX_TEXT_BUFFER`].
pub fn text_buffer_size(part_sizes: [u32; 3], part: usize) -> Result<u32, String> {
    let other = match part {
        0 => 0,
        1 | 2 => part_sizes[part],
        _ => return Err(format!("part {part}")),
    };
    let size = part_sizes[0].checked_add(other).ok_or_else(|| {
        format!(
            "partSizes[0] {} + partSizes[{part}] {other} wraps in the game's u32 sum",
            part_sizes[0]
        )
    })?;
    if size > MAX_TEXT_BUFFER {
        return Err(format!(
            "the game would allocate {size} bytes; the oracle allows at most {MAX_TEXT_BUFFER}"
        ));
    }
    Ok(size)
}

/// The bytes `textTableReadPart` writes into the buffer for one `.str` file of a part with `count` texts: each text
/// plus its NUL, the last one possibly cut short (a short read writes what it got and stops).
pub fn str_buffer_bytes(data: Option<&[u8]>, count: u32) -> u64 {
    let Some(data) = data else { return 0 };
    let (mut at, mut total) = (0usize, 0u64);
    for _ in 0..count {
        let Some(l) = data.get(at..at + 2) else { break };
        let len = usize::from(u16::from_le_bytes([l[0], l[1]]));
        at += 2;
        let got = len.min(data.len() - at);
        if got != len {
            total += got as u64;
            break;
        }
        total += len as u64 + 1;
        at += len;
    }
    total
}

/// A game `TextTable` over a set of files (all under one lock per call).
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
pub struct GameTextTable<'a> {
    files: Vec<(String, &'a [u8])>,
    records: Vec<GateRecord>,
    record_hash: Vec<u32>,
    longest_name: usize,
    loaded: bool,
    #[cfg(tmds_oracle_game)]
    record_c: Vec<std::ffi::CString>,
    #[cfg(tmds_oracle_game)]
    text: Option<crate::ffi::Text>,
}

/// `strings/Main/<part>/<language>.str` for the gate's bound (the test checks the game opened exactly these).
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
const PART_FOLDERS: [&str; 3] = ["common", "frontend", "backend"];
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
const LANGUAGE_CODES: [&str; 6] = ["gb", "us", "fr", "it", "de", "es"];

impl<'a> GameTextTable<'a> {
    /// The game's `TextTable` constructor and `loadTokens(region)` with `files` (paths compared ASCII
    /// case-insensitively, as the game's file system does) as the only files.
    pub fn new(files: &[(&str, &'a [u8])], region: i32) -> Result<Self, OracleError> {
        let tokens = files
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case("strings/main/tokens.dat"))
            .ok_or_else(|| reject("no strings/main/tokens.dat".into()))?;
        let records = check_tokens(tokens.1).map_err(|why| reject(format!("tokens.dat: {why}")))?;
        let longest_name = records.iter().map(|r| r.name.len()).max().unwrap_or(0);
        #[cfg(tmds_oracle_game)]
        {
            let _g = super::lock();
            let text = {
                let _files = super::Files::register(files)?;
                crate::ffi::Text::new(region)
                    .ok_or_else(|| OracleError::M3Input("no TextTable".into()))?
            };
            // Record names have no NUL: the gate cut them at their NUL.
            let record_c = records
                .iter()
                .map(|r| {
                    std::ffi::CString::new(r.name.clone())
                        .map_err(|_| reject("NUL in a record name".into()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let record_hash = record_c
                .iter()
                .map(|c| crate::ffi::text_name_hash(c))
                .collect();
            Ok(Self {
                files: files.iter().map(|(p, b)| ((*p).to_owned(), *b)).collect(),
                records,
                record_hash,
                longest_name,
                loaded: false,
                record_c,
                text: Some(text),
            })
        }
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = (region, longest_name);
            Err(OracleError::NotBuilt)
        }
    }

    /// The records the gate read (blob order = text numbers).
    pub fn records(&self) -> &[GateRecord] {
        &self.records
    }

    /// `textNameHash` of each record's name, by the game's code.
    pub fn record_hashes(&self) -> &[u32] {
        &self.record_hash
    }

    #[cfg(tmds_oracle_game)]
    fn text(&self) -> Result<&crate::ffi::Text, OracleError> {
        self.text
            .as_ref()
            .ok_or_else(|| OracleError::M3Input("no TextTable".into()))
    }

    /// The game's table fields.
    pub fn header(&self) -> Result<TextHeader, OracleError> {
        #[cfg(tmds_oracle_game)]
        {
            let _g = super::lock();
            let h = self.text()?.header();
            Ok(TextHeader {
                region: h.region,
                language: h.language,
                loaded_part: h.loaded_part,
                loaded_language: h.loaded_language,
                part_sizes: h.part_sizes,
                part_counts: h.part_counts,
                bucket_offsets: h.bucket_offsets,
                bucket_first_ids: h.bucket_first_ids,
            })
        }
        #[cfg(not(tmds_oracle_game))]
        Err(OracleError::NotBuilt)
    }

    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    fn file(&self, part: usize, language: usize) -> Option<&'a [u8]> {
        let want = format!(
            "strings/main/{}/{}.str",
            PART_FOLDERS[part], LANGUAGE_CODES[language]
        );
        self.files
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(&want))
            .map(|(_, b)| *b)
    }

    /// `textTableSetLanguage(language)` + `textTableLoad(part)`; returns the paths the game opened.
    pub fn load(&mut self, language: u8, part: u8) -> Result<Vec<Vec<u8>>, OracleError> {
        if self.loaded {
            return Err(OracleError::M3Input(
                "a part is already loaded; unload first".into(),
            ));
        }
        if language > 5 || part > 2 {
            return Err(OracleError::M3Input(format!(
                "language {language}, part {part}"
            )));
        }
        let (l, p) = (usize::from(language), usize::from(part));
        #[cfg(tmds_oracle_game)]
        {
            let h = self.header()?;
            let common = str_buffer_bytes(self.file(0, l), h.part_counts[0]);
            let other = if p == 0 {
                0
            } else {
                str_buffer_bytes(self.file(p, l), h.part_counts[p])
            };
            let alloc = u64::from(
                text_buffer_size(h.part_sizes, p)
                    .map_err(|why| reject(format!("language {language} part {part}: {why}")))?,
            );
            if common + other > alloc {
                return Err(reject(format!(
                    "language {language} part {part}: the texts need {} buffer bytes, the game allocates {alloc}",
                    common + other
                )));
            }
            let _g = super::lock();
            let files: Vec<(&str, &[u8])> =
                self.files.iter().map(|(p, b)| (p.as_str(), *b)).collect();
            let _files = super::Files::register(&files)?;
            self.text()?.load(i32::from(language), i32::from(part));
            self.loaded = true;
            Ok(super::opens().into_iter().map(|(p, _)| p).collect())
        }
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = (l, p);
            Err(OracleError::NotBuilt)
        }
    }

    /// `textTableUnload`.
    pub fn unload(&mut self) -> Result<(), OracleError> {
        if !self.loaded {
            return Err(OracleError::M3Input("nothing is loaded".into()));
        }
        #[cfg(tmds_oracle_game)]
        {
            let _g = super::lock();
            self.text()?.unload();
            self.loaded = false;
            Ok(())
        }
        #[cfg(not(tmds_oracle_game))]
        Err(OracleError::NotBuilt)
    }

    /// The game's `textNameHash(name)`.
    pub fn name_hash(&self, name: &[u8]) -> Result<u32, OracleError> {
        let c = std::ffi::CString::new(name).map_err(|_| reject("NUL in the name".into()))?;
        #[cfg(tmds_oracle_game)]
        {
            let _g = super::lock();
            Ok(crate::ffi::text_name_hash(&c))
        }
        #[cfg(not(tmds_oracle_game))]
        {
            let _ = c;
            Err(OracleError::NotBuilt)
        }
    }

    /// The game's `textTableFindId(name)` (−1 for none), gated (see the module documentation).
    pub fn find_id(&self, name: &[u8]) -> Result<i32, OracleError> {
        if name.contains(&0) {
            return Err(reject("NUL in the name".into()));
        }
        #[cfg(tmds_oracle_game)]
        {
            let mut padded = name.to_vec();
            padded.resize(name.len() + self.longest_name + 2, 0);
            let walk_from = if name.is_empty() {
                None
            } else {
                let b = self.name_hash(name)?;
                Some((
                    b,
                    usize::from(self.header()?.bucket_first_ids[(b & 0xFF) as usize]),
                ))
            };
            let _g = super::lock();
            if let Some((b, first)) = walk_from {
                // The game's walk, with its own comparison and hash, record by record: it stops at a match or at a
                // record of another hash; it must stop before running out of records.
                let mut k = first;
                loop {
                    let Some(c) = self.record_c.get(k) else {
                        return Err(reject(format!(
                            "{:?}: the game's walk from bucket {b} would pass the end of the name blob",
                            String::from_utf8_lossy(name)
                        )));
                    };
                    if crate::ffi::text_name_equals(c, &padded) || self.record_hash[k] != b {
                        break;
                    }
                    k += 1;
                }
            }
            Ok(self.text()?.find_id(&padded))
        }
        #[cfg(not(tmds_oracle_game))]
        Err(OracleError::NotBuilt)
    }

    /// The game's `textTableGetText(id)`; `id` must be −1 or a text number.
    pub fn text_of(&self, id: i32) -> Result<Vec<u8>, OracleError> {
        let valid = id == -1 || usize::try_from(id).is_ok_and(|i| i < self.records.len());
        if !valid {
            return Err(OracleError::M3Input(format!("no text number {id}")));
        }
        #[cfg(tmds_oracle_game)]
        {
            let _g = super::lock();
            Ok(self.text()?.get_text(id))
        }
        #[cfg(not(tmds_oracle_game))]
        Err(OracleError::NotBuilt)
    }
}

impl Drop for GameTextTable<'_> {
    fn drop(&mut self) {
        #[cfg(tmds_oracle_game)]
        {
            let _g = super::lock();
            self.text = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(records: &[(u8, &str)], buckets: &[(usize, u16)]) -> Vec<u8> {
        let mut d = vec![0u8; TOKENS_HEADER];
        for (p, _) in records {
            let at = 6 * usize::from(*p);
            let n = u16::from_le_bytes([d[at], d[at + 1]]) + 1;
            d[at..at + 2].copy_from_slice(&n.to_le_bytes());
        }
        for (b, size) in buckets {
            d[0x12 + 2 * b..0x14 + 2 * b].copy_from_slice(&size.to_le_bytes());
        }
        for (p, name) in records {
            d.push(*p);
            d.extend_from_slice(name.as_bytes());
            d.push(0);
        }
        d
    }

    #[test]
    fn tokens_gate() {
        let ok = tokens(&[(0, "ab"), (1, "c")], &[(3, 4), (7, 3)]);
        assert_eq!(check_tokens(&ok).unwrap().len(), 2);
        // A boundary inside the first record.
        assert!(check_tokens(&tokens(&[(0, "ab"), (1, "c")], &[(3, 2), (7, 5)])).is_err());
        // Unterminated.
        let mut bad = ok.clone();
        bad.pop();
        assert!(check_tokens(&bad).is_err());
        assert!(check_tokens(&ok[..0x100]).is_err());
    }

    /// An empty `.str` file: the game's first read gets 0 bytes from a file whose data is an empty Rust slice (the
    /// glue must not memcpy from its pointer), and the texts stay unloaded.
    #[cfg(tmds_oracle_game)]
    #[test]
    fn an_empty_str_file_reads_nothing() {
        let tok = tokens(&[(0, "ab"), (1, "c")], &[(3, 4), (7, 3)]);
        let empty: &[u8] = &[];
        let files = [
            ("strings/Main/tokens.dat", tok.as_slice()),
            ("strings/Main/Common/gb.str", empty),
        ];
        let mut t = GameTextTable::new(&files, 1).unwrap();
        let opened = t.load(0, 0).unwrap();
        assert_eq!(opened, [b"strings/Main/Common/gb.str".to_vec()]);
        assert_eq!(t.text_of(0).unwrap(), b"");
        assert_eq!(t.text_of(1).unwrap(), b"");
        t.unload().unwrap();
        // A load whose buffer the game's u32 sum would wrap is refused before the game runs.
        let mut big = tok.clone();
        big[2..6].copy_from_slice(&u32::MAX.to_le_bytes());
        big[8..12].copy_from_slice(&1u32.to_le_bytes());
        let mut t = GameTextTable::new(&[("strings/Main/tokens.dat", big.as_slice())], 1).unwrap();
        assert!(matches!(t.load(0, 1), Err(OracleError::StringsRejected(_))));
        assert!(matches!(t.load(0, 0), Err(OracleError::StringsRejected(_))));
    }

    #[test]
    fn buffer_size_is_the_games_u32_sum_capped() {
        assert_eq!(text_buffer_size([718, 9253, 4561], 0), Ok(718));
        assert_eq!(text_buffer_size([718, 9253, 4561], 1), Ok(718 + 9253));
        assert_eq!(text_buffer_size([718, 9253, 4561], 2), Ok(718 + 4561));
        // The game's u32 sum would wrap to 3: refused, not taken as 2^32 + 3.
        assert!(text_buffer_size([u32::MAX, 4, 0], 1).is_err());
        assert!(text_buffer_size([0x8000_0000, 0, 0x8000_0000], 2).is_err());
        // Each alone too large to allocate safely.
        assert!(text_buffer_size([MAX_TEXT_BUFFER + 1, 0, 0], 0).is_err());
        assert!(text_buffer_size([MAX_TEXT_BUFFER, 1, 0], 1).is_err());
        assert_eq!(
            text_buffer_size([MAX_TEXT_BUFFER, 1, 0], 2),
            Ok(MAX_TEXT_BUFFER)
        );
        assert!(text_buffer_size([0, 0, 0], 3).is_err());
    }

    #[test]
    fn str_bound_counts_short_reads() {
        let f = [2u8, 0, b'a', b'b', 3, 0, b'c'];
        assert_eq!(str_buffer_bytes(Some(&f), 1), 3);
        assert_eq!(str_buffer_bytes(Some(&f), 2), 4);
        assert_eq!(str_buffer_bytes(Some(&f), 5), 4);
        assert_eq!(str_buffer_bytes(None, 5), 0);
    }
}
