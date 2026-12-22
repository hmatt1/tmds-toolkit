//! `vfs.zip` as the game's minizip reads it. Spec: `docs/formats/vfs.md` §5.2-5.6.

use std::borrow::Cow;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

use crate::bytes::{slice, u16_at, u32_at, usize_from};

/// Largest declared uncompressed size the decoder accepts: 4 MiB, the DS's main RAM (a larger file could not be
/// loaded by the game). The supported ROM's largest VFS file is 319 004 bytes.
pub const MAX_UNCOMPRESSED: u32 = 4 << 20;
/// Deflate cannot expand more than about 1032:1.
const MAX_DEFLATE_RATIO: u64 = 1032;
/// First output buffer of an inflate, and the least it grows by; it never grows past the declared size.
const INFLATE_CHUNK: usize = 64 << 10;

const EOCD_LEN: usize = 22;
const CENTRAL_LEN: usize = 0x2E;
const LOCAL_LEN: usize = 0x1E;
const SIG_CENTRAL: u32 = 0x0201_4B50;
const SIG_LOCAL: u32 = 0x0403_4B50;

/// Errors reading `vfs.zip`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ZipError {
    #[error("end of central directory record not found")]
    EocdNotFound,
    #[error("end of central directory record at {offset:#x} is truncated")]
    EocdTruncated { offset: usize },
    #[error("multi-disk zip (disk {disk}, central directory disk {cd_disk})")]
    MultiDisk { disk: u16, cd_disk: u16 },
    #[error("entry counts differ: {this_disk} on this disk, {total} in total")]
    EntryCountMismatch { this_disk: u16, total: u16 },
    #[error("central directory {offset:#x}+{size:#x} does not end before the EOCD at {eocd:#x}")]
    CentralDirectoryPastEocd { offset: u32, size: u32, eocd: usize },
    #[error("central record at {offset:#x} is outside the zip")]
    CentralRecordOutOfBounds { offset: u64 },
    #[error("bad central record signature {found:#010x} at {offset:#x}")]
    BadCentralSignature { offset: usize, found: u32 },
    #[error("central directory walk: record at {offset:#x} runs past the directory's end")]
    CentralDirectoryOverrun { offset: usize },
    #[error("central directory holds {found} records, the EOCD declares {declared}")]
    CentralDirectoryCount { declared: u16, found: usize },
    #[error("local header at {offset:#x} is outside the zip")]
    LocalHeaderOutOfBounds { offset: u64 },
    #[error("bad local header signature {found:#010x} at {offset:#x}")]
    BadLocalSignature { offset: usize, found: u32 },
    #[error("compression method differs: central {central}, local {local}")]
    MethodMismatch { central: u16, local: u16 },
    #[error("unsupported compression method {0} (only 0 and 8)")]
    UnsupportedMethod(u16),
    #[error("{field} differs: central {central}, local {local}")]
    LocalSizeMismatch {
        field: &'static str,
        central: u32,
        local: u32,
    },
    #[error("file data {offset:#x}+{len:#x} is outside the zip")]
    DataOutOfBounds { offset: u64, len: u32 },
    #[error("declared uncompressed size {size} exceeds the limit {max}")]
    DeclaredSizeTooLarge { size: u32, max: u64 },
    #[error("stored file: compressed size {compressed} != uncompressed size {uncompressed}")]
    StoredSizeMismatch { compressed: u32, uncompressed: u32 },
    #[error("deflate stream is corrupt ({0})")]
    Inflate(&'static str),
    #[error("deflate stream produces more than the declared {declared} bytes")]
    OutputLargerThanDeclared { declared: u32 },
    #[error("deflate stream ends after {actual} bytes, {declared} declared")]
    OutputShorterThanDeclared { declared: u32, actual: usize },
    #[error("deflate stream ends after {consumed} of {size} compressed bytes")]
    TrailingCompressedData { consumed: usize, size: u32 },
    #[error("CRC-32 mismatch: declared {declared:#010x}, computed {computed:#010x}")]
    CrcMismatch { declared: u32, computed: u32 },
}

/// The zip's end of central directory, as `unzOpen` reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eocd {
    /// File offset of the EOCD signature (`central_pos`).
    pub offset: usize,
    /// True when the signature is the game's `SM\x05\x06` variant.
    pub sm_signature: bool,
    pub entry_count: u16,
    pub cd_size: u32,
    /// `offset_central_dir`: the base the index's words are relative to.
    pub cd_offset: u32,
    pub comment_len: u16,
    /// `central_pos - (cd_offset + cd_size)`: added to every offset in the zip.
    pub byte_before: u32,
}

/// A central-directory file header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CentralRecord<'a> {
    /// Offset relative to the start of the central directory (what the index's words hold).
    pub cd_relative_offset: u32,
    /// File offset of the record.
    pub offset: usize,
    pub version_made_by: u16,
    pub version_needed: u16,
    pub flags: u16,
    pub method: u16,
    pub dos_time: u16,
    pub dos_date: u16,
    pub crc32: u32,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub name: &'a [u8],
    pub extra: &'a [u8],
    pub comment: &'a [u8],
    pub disk_start: u16,
    pub internal_attributes: u16,
    pub external_attributes: u32,
    pub local_header_offset: u32,
}

impl CentralRecord<'_> {
    /// Total bytes of the record (fixed part + name + extra + comment).
    pub fn record_len(&self) -> usize {
        CENTRAL_LEN + self.name.len() + self.extra.len() + self.comment.len()
    }

    /// The name as text (the ROM's names are ASCII); invalid UTF-8 is replaced.
    pub fn name_str(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(self.name)
    }
}

/// Where a file's local header and data are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalEntry {
    /// File offset of the local header.
    pub header_offset: usize,
    /// Header length: 0x1E + name + extra.
    pub header_len: usize,
    /// File offset of the compressed data.
    pub data_offset: usize,
    /// Compressed data length (the central record's compressed size).
    pub data_len: usize,
}

/// What [`ZipArchive::accounting`] found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ZipAccounting {
    pub records: usize,
    /// Bytes covered by no local record, central record or the EOCD (with its comment).
    pub unaccounted_bytes: u64,
    /// Bytes covered more than once.
    pub overlapping_bytes: u64,
}

/// The parsed EOCD of a zip and the length of the bytes it came from. Opaque: only [`ZipArchive::layout`] makes
/// one, so it always describes an EOCD that passed [`ZipArchive::parse`]'s checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipLayout {
    len: usize,
    eocd: Eocd,
}

impl ZipLayout {
    pub fn eocd(&self) -> &Eocd {
        &self.eocd
    }
}

/// `vfs.zip`, borrowed.
#[derive(Debug, Clone, Copy)]
pub struct ZipArchive<'a> {
    data: &'a [u8],
    eocd: Eocd,
}

impl<'a> ZipArchive<'a> {
    /// `unzOpen`: finds the EOCD as `unzlocal_SearchCentralDir` does and checks it.
    pub fn parse(data: &'a [u8]) -> Result<Self, ZipError> {
        let offset = find_eocd(data).ok_or(ZipError::EocdNotFound)?;
        let rec = slice(data, offset, EOCD_LEN).ok_or(ZipError::EocdTruncated { offset })?;
        let field16 = |at| u16_at(rec, at).unwrap_or(0);
        let field32 = |at| u32_at(rec, at).unwrap_or(0);
        let disk = field16(4);
        let cd_disk = field16(6);
        let this_disk = field16(8);
        let total = field16(10);
        let cd_size = field32(12);
        let cd_offset = field32(16);
        let comment_len = field16(20);
        if disk != 0 || cd_disk != 0 {
            return Err(ZipError::MultiDisk { disk, cd_disk });
        }
        if this_disk != total {
            return Err(ZipError::EntryCountMismatch { this_disk, total });
        }
        let cd_end = u64::from(cd_offset) + u64::from(cd_size);
        let byte_before = u64::try_from(offset)
            .ok()
            .and_then(|o| o.checked_sub(cd_end))
            .and_then(|b| u32::try_from(b).ok())
            .ok_or(ZipError::CentralDirectoryPastEocd {
                offset: cd_offset,
                size: cd_size,
                eocd: offset,
            })?;
        let sm_signature = rec.first() == Some(&b'S');
        let eocd = Eocd {
            offset,
            sm_signature,
            entry_count: total,
            cd_size,
            cd_offset,
            comment_len,
            byte_before,
        };
        Ok(Self { data, eocd })
    }

    /// What [`ZipArchive::parse`] found, without the bytes, to re-attach later with [`ZipArchive::with_layout`].
    pub fn layout(&self) -> ZipLayout {
        ZipLayout {
            len: self.data.len(),
            eocd: self.eocd,
        }
    }

    /// Re-attaches a layout from an earlier [`ZipArchive::parse`] of the same bytes, without searching again.
    /// `None` if the length differs. A [`ZipLayout`] can only come from a successful parse, so its EOCD satisfies
    /// every check `parse` makes; but only the length is re-checked here, so different bytes of the same length
    /// give wrong results (every access stays bounds-checked and never panics).
    pub fn with_layout(data: &'a [u8], layout: &ZipLayout) -> Option<Self> {
        (data.len() == layout.len).then_some(Self {
            data,
            eocd: layout.eocd,
        })
    }

    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    pub fn eocd(&self) -> &Eocd {
        &self.eocd
    }

    /// The central record at `cd_relative_offset` (an index word), as `unzLocateFileMy` reads it.
    pub fn central_record(&self, cd_relative_offset: u32) -> Result<CentralRecord<'a>, ZipError> {
        let abs = u64::from(cd_relative_offset)
            + u64::from(self.eocd.cd_offset)
            + u64::from(self.eocd.byte_before);
        let oob = ZipError::CentralRecordOutOfBounds { offset: abs };
        let offset = usize::try_from(abs).map_err(|_| oob.clone())?;
        let fixed = slice(self.data, offset, CENTRAL_LEN).ok_or(oob.clone())?;
        let r16 = |at| u16_at(fixed, at).unwrap_or(0);
        let r32 = |at| u32_at(fixed, at).unwrap_or(0);
        let sig = r32(0);
        if sig != SIG_CENTRAL {
            return Err(ZipError::BadCentralSignature { offset, found: sig });
        }
        let name_len = usize::from(r16(28));
        let extra_len = usize::from(r16(30));
        let comment_len = usize::from(r16(32));
        let var_at = offset + CENTRAL_LEN;
        let name = slice(self.data, var_at, name_len).ok_or(oob.clone())?;
        let extra = slice(self.data, var_at + name_len, extra_len).ok_or(oob.clone())?;
        let comment = slice(self.data, var_at + name_len + extra_len, comment_len).ok_or(oob)?;
        Ok(CentralRecord {
            cd_relative_offset,
            offset,
            version_made_by: r16(4),
            version_needed: r16(6),
            flags: r16(8),
            method: r16(10),
            dos_time: r16(12),
            dos_date: r16(14),
            crc32: r32(16),
            compressed_size: r32(20),
            uncompressed_size: r32(24),
            name,
            extra,
            comment,
            disk_start: r16(34),
            internal_attributes: r16(36),
            external_attributes: r32(38),
            local_header_offset: r32(42),
        })
    }

    /// Every central record, walking the central directory in order. Must find exactly the declared count.
    pub fn central_records(&self) -> Result<Vec<CentralRecord<'a>>, ZipError> {
        // At most as many records as the directory's size, and the bytes themselves, can hold (each is at least
        // CENTRAL_LEN bytes).
        let fit = usize_from(self.eocd.cd_size).min(self.data.len()) / CENTRAL_LEN;
        let mut out = Vec::with_capacity(usize::from(self.eocd.entry_count).min(fit));
        let mut rel: u32 = 0;
        while rel < self.eocd.cd_size {
            let rec = self.central_record(rel)?;
            let len = u32::try_from(rec.record_len()).unwrap_or(u32::MAX);
            rel = rel.saturating_add(len);
            if rel > self.eocd.cd_size {
                return Err(ZipError::CentralDirectoryOverrun { offset: rec.offset });
            }
            out.push(rec);
            if out.len() > usize::from(self.eocd.entry_count) {
                break;
            }
        }
        if out.len() != usize::from(self.eocd.entry_count) {
            return Err(ZipError::CentralDirectoryCount {
                declared: self.eocd.entry_count,
                found: out.len(),
            });
        }
        Ok(out)
    }

    /// `unzlocal_CheckCurrentFileCoherencyHeader`: checks the local header against the central record and
    /// locates the data.
    pub fn local_entry(&self, rec: &CentralRecord<'_>) -> Result<LocalEntry, ZipError> {
        let abs = u64::from(rec.local_header_offset) + u64::from(self.eocd.byte_before);
        let oob = ZipError::LocalHeaderOutOfBounds { offset: abs };
        let header_offset = usize::try_from(abs).map_err(|_| oob.clone())?;
        let fixed = slice(self.data, header_offset, LOCAL_LEN).ok_or(oob)?;
        let r16 = |at| u16_at(fixed, at).unwrap_or(0);
        let r32 = |at| u32_at(fixed, at).unwrap_or(0);
        let sig = r32(0);
        if sig != SIG_LOCAL {
            return Err(ZipError::BadLocalSignature {
                offset: header_offset,
                found: sig,
            });
        }
        let flags = r16(6);
        let method = r16(8);
        if method != rec.method {
            return Err(ZipError::MethodMismatch {
                central: rec.method,
                local: method,
            });
        }
        if method != 0 && method != 8 {
            return Err(ZipError::UnsupportedMethod(method));
        }
        if flags & 8 == 0 {
            for (field, central, local) in [
                ("compressed size", rec.compressed_size, r32(18)),
                ("uncompressed size", rec.uncompressed_size, r32(22)),
            ] {
                if central != local {
                    return Err(ZipError::LocalSizeMismatch {
                        field,
                        central,
                        local,
                    });
                }
            }
        }
        let header_len = LOCAL_LEN + usize::from(r16(26)) + usize::from(r16(28));
        let data_offset = header_offset + header_len;
        let data_len = usize_from(rec.compressed_size);
        if slice(self.data, data_offset, data_len).is_none() {
            return Err(ZipError::DataOutOfBounds {
                offset: data_offset as u64,
                len: rec.compressed_size,
            });
        }
        Ok(LocalEntry {
            header_offset,
            header_len,
            data_offset,
            data_len,
        })
    }

    /// Reads and checks a file: stored files are borrowed, deflated ones inflated into a buffer of exactly the
    /// declared size. Sizes, stream end and CRC-32 must all agree.
    pub fn read(&self, rec: &CentralRecord<'_>) -> Result<Cow<'a, [u8]>, ZipError> {
        let local = self.local_entry(rec)?;
        let input = slice(self.data, local.data_offset, local.data_len).ok_or(
            ZipError::DataOutOfBounds {
                offset: local.data_offset as u64,
                len: rec.compressed_size,
            },
        )?;
        let out: Cow<'a, [u8]> = match rec.method {
            0 => {
                if rec.compressed_size != rec.uncompressed_size {
                    return Err(ZipError::StoredSizeMismatch {
                        compressed: rec.compressed_size,
                        uncompressed: rec.uncompressed_size,
                    });
                }
                Cow::Borrowed(input)
            }
            8 => Cow::Owned(inflate_exact(
                input,
                rec.compressed_size,
                rec.uncompressed_size,
            )?),
            m => return Err(ZipError::UnsupportedMethod(m)),
        };
        let computed = crc32fast::hash(&out);
        if computed != rec.crc32 {
            return Err(ZipError::CrcMismatch {
                declared: rec.crc32,
                computed,
            });
        }
        Ok(out)
    }

    /// Byte accounting: local records, central records and the EOCD (+ comment) must tile the file.
    pub fn accounting(&self) -> Result<ZipAccounting, ZipError> {
        let records = self.central_records()?;
        let mut spans: Vec<(u64, u64)> = Vec::with_capacity(records.len() * 2 + 1);
        for rec in &records {
            let local = self.local_entry(rec)?;
            let start = local.header_offset as u64;
            spans.push((
                start,
                start + local.header_len as u64 + local.data_len as u64,
            ));
            let c = rec.offset as u64;
            spans.push((c, c + rec.record_len() as u64));
        }
        let e = self.eocd.offset as u64;
        spans.push((e, e + EOCD_LEN as u64 + u64::from(self.eocd.comment_len)));
        spans.sort_unstable();
        let mut acc = ZipAccounting {
            records: records.len(),
            ..ZipAccounting::default()
        };
        let mut covered_to = 0u64;
        for (start, end) in spans {
            if start > covered_to {
                acc.unaccounted_bytes += start - covered_to;
            } else {
                acc.overlapping_bytes += covered_to.min(end) - start;
            }
            covered_to = covered_to.max(end);
        }
        let len = self.data.len() as u64;
        if len > covered_to {
            acc.unaccounted_bytes += len - covered_to;
        } else {
            // Spans past the end of the data (cannot happen for parsed records; counted defensively).
            acc.overlapping_bytes += covered_to - len;
        }
        Ok(acc)
    }
}

/// `unzlocal_SearchCentralDir`: the last `PK\5\6` or `SM\5\6` at a position in
/// `[len - min(0xFFFF, len), len - 4]`; position 0 counts as not found.
fn find_eocd(data: &[u8]) -> Option<usize> {
    let len = data.len();
    let max_back = len.min(0xFFFF);
    if len < 4 {
        return None;
    }
    let lowest = len - max_back;
    (lowest..=len - 4).rev().find(|&p| {
        p != 0
            && matches!(
                slice(data, p, 4),
                Some([b'P', b'K', 5, 6] | [b'S', b'M', 5, 6])
            )
    })
}

/// Raw deflate producing exactly `declared` bytes; the stream must end there and use all input.
///
/// The output grows as the stream produces data (first [`INFLATE_CHUNK`], then doubling), capped at `declared`,
/// so a corrupt stream that stops early never costs the full declared size up front.
fn inflate_exact(input: &[u8], compressed: u32, declared: u32) -> Result<Vec<u8>, ZipError> {
    let ratio_cap = u64::from(compressed)
        .saturating_mul(MAX_DEFLATE_RATIO)
        .saturating_add(MAX_DEFLATE_RATIO);
    let max = ratio_cap.min(u64::from(MAX_UNCOMPRESSED));
    if u64::from(declared) > max {
        return Err(ZipError::DeclaredSizeTooLarge {
            size: declared,
            max,
        });
    }
    let declared_len = usize_from(declared);
    let mut out = vec![0u8; declared_len.min(INFLATE_CHUNK)];
    let mut state = Box::<DecompressorOxide>::default();
    // The whole output so far stays in `out` (non-wrapping), so back-references reach it across calls.
    let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let (mut consumed, mut written) = (0usize, 0usize);
    loop {
        let rest = input.get(consumed..).unwrap_or(&[]);
        let (status, used, produced) = decompress(&mut state, rest, &mut out, written, flags);
        consumed += used;
        written += produced;
        match status {
            TINFLStatus::Done => break,
            TINFLStatus::HasMoreOutput => {
                if out.len() >= declared_len {
                    return Err(ZipError::OutputLargerThanDeclared { declared });
                }
                let grown = out
                    .len()
                    .saturating_mul(2)
                    .max(INFLATE_CHUNK)
                    .min(declared_len);
                out.resize(grown, 0);
            }
            TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
                return Err(ZipError::Inflate("stream truncated"));
            }
            TINFLStatus::BadParam => return Err(ZipError::Inflate("bad parameter")),
            TINFLStatus::Adler32Mismatch => return Err(ZipError::Inflate("checksum")),
            TINFLStatus::Failed => return Err(ZipError::Inflate("invalid data")),
            _ => return Err(ZipError::Inflate("unknown decompressor status")),
        }
    }
    if written != declared_len {
        return Err(ZipError::OutputShorterThanDeclared {
            declared,
            actual: written,
        });
    }
    if consumed != input.len() {
        return Err(ZipError::TrailingCompressedData {
            consumed,
            size: compressed,
        });
    }
    out.truncate(written);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eocd_search_matches_game_rules() {
        let mut z = vec![0u8; 30];
        z[8..12].copy_from_slice(b"PK\x05\x06");
        assert_eq!(find_eocd(&z), Some(8));
        z[20..24].copy_from_slice(b"SM\x05\x06");
        assert_eq!(find_eocd(&z), Some(20), "the one nearest the end wins");
        let mut at0 = vec![0u8; 30];
        at0[0..4].copy_from_slice(b"PK\x05\x06");
        assert_eq!(find_eocd(&at0), None, "offset 0 counts as not found");
        assert_eq!(find_eocd(b"PK\x05"), None);
    }

    #[test]
    fn inflate_exact_checks_sizes() {
        let data = b"hello hello hello hello";
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let c = u32::try_from(packed.len()).unwrap();
        let n = u32::try_from(data.len()).unwrap();
        assert_eq!(inflate_exact(&packed, c, n).unwrap(), data);
        assert!(matches!(
            inflate_exact(&packed, c, n - 1),
            Err(ZipError::OutputLargerThanDeclared { .. })
        ));
        assert!(matches!(
            inflate_exact(&packed, c, n + 1),
            Err(ZipError::OutputShorterThanDeclared { .. })
        ));
        let mut trailing = packed.clone();
        trailing.push(0);
        assert!(matches!(
            inflate_exact(&trailing, c + 1, n),
            Err(ZipError::TrailingCompressedData { .. })
        ));
        assert!(matches!(
            inflate_exact(&packed, 1, u32::MAX),
            Err(ZipError::DeclaredSizeTooLarge { .. })
        ));
    }

    #[test]
    fn inflate_grows_across_chunks() {
        // Several chunks of output with long back-references, so references cross buffer growth.
        let data: Vec<u8> = (0..INFLATE_CHUNK * 5 + 123)
            .map(|i| u8::try_from((i * 7 + i / 1000) % 251).unwrap())
            .collect();
        let packed = miniz_oxide::deflate::compress_to_vec(&data, 9);
        let c = u32::try_from(packed.len()).unwrap();
        let n = u32::try_from(data.len()).unwrap();
        assert_eq!(inflate_exact(&packed, c, n).unwrap(), data);
        assert!(matches!(
            inflate_exact(&packed, c, n - 1),
            Err(ZipError::OutputLargerThanDeclared { .. })
        ));
        // A short stream declaring the maximum: refused as short, with only what it produced allocated.
        let small = miniz_oxide::deflate::compress_to_vec(b"tiny", 6);
        let cs = u32::try_from(small.len()).unwrap();
        assert!(matches!(
            inflate_exact(&small, cs, 4096),
            Err(ZipError::OutputShorterThanDeclared { actual: 4, .. })
        ));
    }
}
