//! A record of a save image: a bit stream with markers in it and a check value behind it (`docs/formats/save.md` §2).

/// Two marker bytes stand at every multiple of this offset.
const MARKER_SPACING: usize = 0x100;
const MARKER: [u8; 2] = [0x44, 0x3A];
const POLYNOMIAL: u32 = 0x04C1_1DB7;

/// What the check value says about a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Good,
    Bad,
    /// Not right, and the file ends before the record does.
    CutOff,
}

/// `SaveReader`: reads a record from a byte offset of the image on. Bytes the file does not have read as 0xFF, like an
/// unwritten chip.
pub(super) struct Record<'a> {
    image: &'a [u8],
    at: usize,
    bit: u32,
    register: u32,
    wrong_markers: u32,
}

/// Where a record ended, and how it did.
pub(super) struct End {
    pub check: Check,
    /// The offset of the next whole byte.
    pub at: usize,
    pub wrong_markers: u32,
}

impl<'a> Record<'a> {
    pub(super) fn new(image: &'a [u8], at: usize) -> Self {
        Self {
            image,
            at,
            bit: 0,
            register: 1,
            wrong_markers: 0,
        }
    }

    fn byte_at(&self, at: usize) -> u8 {
        self.image.get(at).copied().unwrap_or(0xFF)
    }

    fn take(&mut self) -> u32 {
        // After the marker the offset is no multiple any more, so it is skipped once.
        if self.bit == 0 && self.at.is_multiple_of(MARKER_SPACING) {
            if [self.byte_at(self.at), self.byte_at(self.at + 1)] != MARKER {
                self.wrong_markers += 1;
            }
            self.at += 2;
        }
        let bit = u32::from(self.byte_at(self.at) >> self.bit & 1);
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.at += 1;
        }
        self.register = self.register << 1 | bit;
        if self.register >> 31 != 0 {
            self.register ^= POLYNOMIAL;
        }
        bit
    }

    /// A field of at most 32 bits, its lowest bit first.
    pub(super) fn bits(&mut self, count: u32) -> u32 {
        (0..count.min(32)).fold(0, |v, i| v | self.take() << i)
    }

    /// Runs over bits without looking at them.
    pub(super) fn skip(&mut self, count: u32) {
        for _ in 0..count {
            self.take();
        }
    }

    /// Reads the check value and compares it with the payload's.
    pub(super) fn end(mut self) -> End {
        let payload = self.register;
        let good = self.bits(32) == payload;
        let at = self.at + usize::from(self.bit != 0);
        End {
            check: if good {
                Check::Good
            } else if at > self.image.len() {
                Check::CutOff
            } else {
                Check::Bad
            },
            at,
            wrong_markers: self.wrong_markers,
        }
    }
}

/// `SaveWriter`: writes a record at an offset of the image, with its markers and check value. Gives the offset of the next whole byte. The image
/// has to reach that far.
pub(super) fn write_record(
    image: &mut [u8],
    start: usize,
    payload: impl Iterator<Item = bool>,
) -> usize {
    let mut w = Writer {
        image,
        at: start,
        bit: 0,
        register: 1,
    };
    for bit in payload {
        w.put(bit);
    }
    let check = w.register;
    for i in 0..32 {
        w.put(check >> i & 1 != 0);
    }
    w.at + usize::from(w.bit != 0)
}

/// Whether every marker within the bytes that were `written` is one. A record never begins behind the first byte of a marker.
pub(super) fn markers_are_right(image: &[u8], written: &[bool]) -> bool {
    let places = (0..image.len().min(written.len())).step_by(MARKER_SPACING);
    places
        .filter(|at| written[*at])
        .all(|at| image[at..].starts_with(&MARKER))
}

struct Writer<'a> {
    image: &'a mut [u8],
    at: usize,
    bit: u32,
    register: u32,
}

impl Writer<'_> {
    fn put(&mut self, bit: bool) {
        if self.bit == 0 {
            if self.at.is_multiple_of(MARKER_SPACING) {
                self.image[self.at..self.at + 2].copy_from_slice(&MARKER);
                self.at += 2;
            }
            // Bits behind the last one of a record are 0.
            self.image[self.at] = 0;
        }
        self.image[self.at] |= u8::from(bit) << self.bit;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.at += 1;
        }
        self.register = self.register << 1 | u32::from(bit);
        if self.register >> 31 != 0 {
            self.register ^= POLYNOMIAL;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Worked out by hand from the rule (§2.2): the 1 the register starts with reaches bit 31 after 31 bits of 0, where
    /// the polynomial goes in once; the next shift drops bit 31.
    #[test]
    fn the_register() {
        let zeros = [0u8; 8];
        let mut r = Record::new(&zeros, 1);
        r.skip(30);
        assert_eq!(r.register, 0x4000_0000);
        r.skip(1);
        assert_eq!(r.register, 0x84C1_1DB7);
        r.skip(1);
        assert_eq!(r.register, 0x0982_3B6E);
        // A 1 goes in at the bottom.
        let ones = [0xFFu8; 8];
        let mut r = Record::new(&ones, 1);
        assert_eq!(r.bits(3), 7);
        assert_eq!(r.register, 0xF);
    }

    #[test]
    fn markers_are_skipped_and_counted() {
        let mut image = vec![0u8; 0x203];
        image[0x100..0x103].copy_from_slice(&[0x44, 0x3A, 0x81]);
        image[0x202] = 0x5A;
        let mut r = Record::new(&image, 0x100);
        assert_eq!((r.bits(8), r.wrong_markers), (0x81, 0));
        r.skip(8 * (0x200 - 0x103));
        // The next two bytes are zeros instead of a marker.
        assert_eq!((r.bits(8), r.wrong_markers), (0x5A, 1));
        // Behind the end: 0xFF.
        assert_eq!(r.bits(4), 0xF);
    }
}
