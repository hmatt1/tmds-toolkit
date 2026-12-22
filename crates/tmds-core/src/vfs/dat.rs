//! `vfs.dat`: three decimal counts. Spec: `docs/formats/vfs.md` §2.

use super::VfsError;

/// The game reads at most this many bytes of `vfs.dat` (`FileSystem::openZip`).
pub const DAT_MAX_LEN: usize = 0x80;
/// Entry indices are u16 with 0xFFFF reserved.
pub const MAX_ENTRIES: u32 = 0xFFFF;
/// Word indices are 15 bits with 0x7FFF reserved for directories.
pub const MAX_WORDS: u32 = 0x7FFF;
/// Name offsets are 17 bits.
pub const MAX_NAMES_SIZE: u32 = 0x2_0000;

/// The three counts of `vfs.dat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfsDat {
    /// Tree entries, root excluded.
    pub entry_count: u32,
    /// Words in `entryWords` (= files in the zip).
    pub word_count: u32,
    /// Bytes of the names block.
    pub names_size: u32,
    /// White-space bytes after the third number (the only unparsed content; `\r\n` in the ROM).
    pub trailing_whitespace: usize,
}

impl VfsDat {
    /// Parses `N, N, N` followed by white space only (stricter than the game's `sscanf`).
    pub fn parse(bytes: &[u8]) -> Result<Self, VfsError> {
        if bytes.len() >= DAT_MAX_LEN {
            return Err(VfsError::DatTooLong { len: bytes.len() });
        }
        let mut p = Parser { bytes, pos: 0 };
        p.skip_ws();
        let entry_count = p.number("entryCount", MAX_ENTRIES)?;
        p.expect_comma()?;
        p.skip_ws();
        let word_count = p.number("wordCount", MAX_WORDS)?;
        p.expect_comma()?;
        p.skip_ws();
        let names_size = p.number("namesSize", MAX_NAMES_SIZE)?;
        let after = p.pos;
        p.skip_ws();
        if p.pos != bytes.len() {
            return Err(VfsError::DatSyntax {
                offset: p.pos,
                expected: "end of file or white space",
            });
        }
        Ok(Self {
            entry_count,
            word_count,
            names_size,
            trailing_whitespace: bytes.len() - after,
        })
    }

    /// The exact size `vfs.bin` must have: root + entries + words + names.
    pub fn expected_bin_len(&self) -> u64 {
        8 + 8 * u64::from(self.entry_count)
            + 4 * u64::from(self.word_count)
            + u64::from(self.names_size)
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    /// C `isspace`: space, \t, \n, \v, \f, \r.
    fn skip_ws(&mut self) {
        while matches!(
            self.peek(),
            Some(b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
        ) {
            self.pos += 1;
        }
    }

    fn expect_comma(&mut self) -> Result<(), VfsError> {
        if self.peek() == Some(b',') {
            self.pos += 1;
            Ok(())
        } else {
            Err(VfsError::DatSyntax {
                offset: self.pos,
                expected: "','",
            })
        }
    }

    fn number(&mut self, field: &'static str, max: u32) -> Result<u32, VfsError> {
        let start = self.pos;
        let mut value: u64 = 0;
        while let Some(c @ b'0'..=b'9') = self.peek() {
            value = value.saturating_mul(10).saturating_add(u64::from(c - b'0'));
            self.pos += 1;
        }
        if self.pos == start {
            return Err(VfsError::DatSyntax {
                offset: start,
                expected: "a decimal number",
            });
        }
        u32::try_from(value)
            .ok()
            .filter(|&v| v <= max)
            .ok_or(VfsError::DatCountTooLarge { field, value, max })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rom_form() {
        let d = VfsDat::parse(b"3716, 3457, 64734\r\n").unwrap();
        assert_eq!(
            (
                d.entry_count,
                d.word_count,
                d.names_size,
                d.trailing_whitespace
            ),
            (3716, 3457, 64734, 2)
        );
        assert_eq!(d.expected_bin_len(), 108_298);
    }

    #[test]
    fn whitespace_rules_follow_sscanf() {
        assert!(VfsDat::parse(b" 1,2,\t3").is_ok());
        // No white space allowed between a number and its comma ("%d," in the format).
        assert!(VfsDat::parse(b"1 ,2,3").is_err());
        assert!(VfsDat::parse(b"1,2,3x").is_err());
        assert!(VfsDat::parse(b"-1,2,3").is_err());
        assert!(VfsDat::parse(b"1,2").is_err());
        assert!(VfsDat::parse(b"").is_err());
    }

    #[test]
    fn limits() {
        assert!(VfsDat::parse(b"65535,32767,131072").is_ok());
        assert!(VfsDat::parse(b"65536,1,1").is_err());
        assert!(VfsDat::parse(b"1,32768,1").is_err());
        assert!(VfsDat::parse(b"1,1,131073").is_err());
        assert!(VfsDat::parse(b"99999999999999999999999,1,1").is_err());
        assert!(VfsDat::parse(&[b' '; DAT_MAX_LEN]).is_err());
    }
}
