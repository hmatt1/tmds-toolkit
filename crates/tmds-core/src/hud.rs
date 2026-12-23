//! What the game's race display has in its program and not in a file (`docs/formats/race-display.md` 5).

use crate::rom::{Rom, sha1_hex};

/// How many pixels each digit of the lap counter takes (`lapDigitWidths`, `src/hud/lap_counter.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LapDigits(pub [i32; 10]);

impl LapDigits {
    /// Where they are in the ARM9 program of the supported ROM, and the SHA-1 of their 40 bytes.
    const OFFSET: usize = 0xD_B52C;
    const SHA1: &'static str = "3fdc6be8494330ce98c1c8ca8fc1c4abe87140cd";

    /// `None` if they are not there: then it is another ROM.
    pub fn from_rom(rom: &Rom<'_>) -> Option<Self> {
        Self::from_program(rom.arm9()?)
    }

    fn from_program(arm9: &[u8]) -> Option<Self> {
        let bytes = arm9.get(Self::OFFSET..Self::OFFSET + 40)?;
        if sha1_hex(bytes) != Self::SHA1 {
            return None;
        }
        let (words, _) = bytes.as_chunks::<4>();
        Some(Self(std::array::from_fn(|i| i32::from_le_bytes(words[i]))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_program_has_none() {
        assert_eq!(LapDigits::from_program(&[]), None);
        assert_eq!(LapDigits::from_program(&vec![0; 0xE_0000]), None);
    }
}
