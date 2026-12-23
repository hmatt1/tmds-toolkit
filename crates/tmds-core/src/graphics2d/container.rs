//! The header and blocks all five file types share (`docs/formats/graphics-2d.md` 2.1), and checked reads.

use super::Graphics2dError;
use crate::bytes;

/// Size of the file header, and of a block's own header.
const HEADER: usize = 16;
const BLOCK_HEADER: usize = 8;
/// No file type has more blocks (`.nsc`).
const MAX_BLOCKS: u16 = 7;

/// A block: its kind as stored, and its data without the 8-byte header.
pub(super) type Block<'a> = (&'a [u8; 4], &'a [u8]);

/// Splits a file into its blocks. The file size, header size and block sizes must agree and cover every byte.
pub(super) fn blocks<'a>(
    data: &'a [u8],
    what: &'static str,
    magic: [u8; 4],
    version: u16,
) -> Result<Vec<Block<'a>>, Graphics2dError> {
    let r = Reader { what, data };
    expect(
        "file type",
        u32::from_le_bytes(r.array(0)?),
        u32::from_le_bytes(magic),
    )?;
    expect("byte order mark", r.u16(4)?, 0xFEFFu16)?;
    expect("version", r.u16(6)?, version)?;
    expect("file size", u64::from(r.u32(8)?), data.len() as u64)?;
    expect("header size", r.u16(12)?, HEADER as u16)?;
    let count = r.u16(14)?;
    if count > MAX_BLOCKS {
        return Err(limit("blocks", count, MAX_BLOCKS));
    }
    let mut out = Vec::with_capacity(usize::from(count));
    let mut at = HEADER;
    for _ in 0..count {
        let kind = r.kind(at)?;
        let size = bytes::usize_from(r.u32(at + 4)?);
        let len = size
            .checked_sub(BLOCK_HEADER)
            .ok_or(Graphics2dError::Unexpected {
                what: "block size",
                found: size as u64,
                expected: BLOCK_HEADER as u64,
            })?;
        out.push((kind, r.slice(at + BLOCK_HEADER, len)?));
        at += size;
    }
    all_used(what, at, data.len())?;
    Ok(out)
}

/// The error for a file with the wrong blocks.
pub(super) fn wrong_blocks(
    what: &'static str,
    found: &[Block<'_>],
    expected: &'static str,
) -> Graphics2dError {
    let names: Vec<String> = found
        .iter()
        .map(|(k, _)| k.escape_ascii().to_string())
        .collect();
    Graphics2dError::Blocks {
        what,
        found: names.join(" "),
        expected,
    }
}

pub(super) fn expect<T: Into<u64> + Copy + PartialEq>(
    what: &'static str,
    found: T,
    expected: T,
) -> Result<(), Graphics2dError> {
    if found == expected {
        Ok(())
    } else {
        Err(Graphics2dError::Unexpected {
            what,
            found: found.into(),
            expected: expected.into(),
        })
    }
}

pub(super) fn limit(
    what: &'static str,
    found: impl Into<u64>,
    limit: impl Into<u64>,
) -> Graphics2dError {
    Graphics2dError::Limit {
        what,
        found: found.into(),
        limit: limit.into(),
    }
}

/// Fails unless the fields end where the data ends.
pub(super) fn all_used(what: &'static str, end: usize, size: usize) -> Result<(), Graphics2dError> {
    if end == size {
        Ok(())
    } else {
        Err(Graphics2dError::Unaccounted {
            what,
            offset: end,
            len: size.saturating_sub(end),
        })
    }
}

/// Bounds-checked reads that name what they read.
#[derive(Clone, Copy)]
pub(super) struct Reader<'a> {
    pub what: &'static str,
    pub data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn slice(&self, offset: usize, len: usize) -> Result<&'a [u8], Graphics2dError> {
        bytes::slice(self.data, offset, len).ok_or(Graphics2dError::OutOfBounds {
            what: self.what,
            offset,
            len,
            size: self.data.len(),
        })
    }

    pub fn array<const N: usize>(&self, offset: usize) -> Result<[u8; N], Graphics2dError> {
        let mut out = [0; N];
        out.copy_from_slice(self.slice(offset, N)?);
        Ok(out)
    }

    /// A block's kind.
    fn kind(&self, offset: usize) -> Result<&'a [u8; 4], Graphics2dError> {
        let found = self.slice(offset, 4)?.first_chunk();
        found.ok_or(Graphics2dError::OutOfBounds {
            what: self.what,
            offset,
            len: 4,
            size: self.data.len(),
        })
    }

    pub fn u16(&self, offset: usize) -> Result<u16, Graphics2dError> {
        self.array(offset).map(u16::from_le_bytes)
    }

    pub fn i16(&self, offset: usize) -> Result<i16, Graphics2dError> {
        self.array(offset).map(i16::from_le_bytes)
    }

    pub fn u32(&self, offset: usize) -> Result<u32, Graphics2dError> {
        self.array(offset).map(u32::from_le_bytes)
    }

    /// Checks that `offset..end` holds only `byte`.
    pub fn padding(&self, offset: usize, end: usize, byte: u8) -> Result<(), Graphics2dError> {
        let len = end.saturating_sub(offset);
        if self.slice(offset, len)?.iter().all(|b| *b == byte) {
            Ok(())
        } else {
            Err(Graphics2dError::Unaccounted {
                what: self.what,
                offset,
                len,
            })
        }
    }
}
