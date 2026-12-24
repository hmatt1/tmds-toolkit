//! Says in the H.264 stream itself which colours it has.
//!
//! The file says it as well (`colr`), but some players look only here, and encoders differ: Windows writes nothing, and some browsers what they
//! always write. Only the description at the beginning is changed (7.3.2.1 and E.1.1 of the standard), no picture.

/// The primaries of BT.709, brightness as screens have it (sRGB), and the factors of BT.709: what [`crate::colour`] makes.
pub const COLOURS: [u8; 3] = [1, 13, 1];

/// The encoder's description (`avcC`) with our colours in it. As it was, if it has something in it that we don't know.
#[must_use]
pub fn with_colours(avc: &[u8]) -> Vec<u8> {
    changed(avc).unwrap_or_else(|| avc.to_vec())
}

fn changed(avc: &[u8]) -> Option<Vec<u8>> {
    let (head, mut rest) = avc.split_at_checked(6)?;
    let mut out = head.to_vec();
    for _ in 0..head[5] & 31 {
        let bytes = usize::from(u16::from_be_bytes(*rest.first_chunk()?));
        let sps = with_colours_in(rest.get(2..2 + bytes)?)?;
        out.extend(u16::try_from(sps.len()).ok()?.to_be_bytes());
        out.extend(sps);
        rest = &rest[2 + bytes..];
    }
    out.extend(rest);
    Some(out)
}

/// A picture without the descriptions that Firefox puts before some of them. They have no place in this kind of file, and players would take
/// them for newer than ours. The picture has to be as WebCodecs gives it: parts, each behind its length in 4 bytes.
#[must_use]
pub fn only_picture(picture: Vec<u8>) -> Vec<u8> {
    let described = |part: &[u8]| part.get(4).is_some_and(|b| [7, 8].contains(&(b & 31)));
    let mut parts = Vec::new();
    let mut rest = &picture[..];
    while let Some(long) = rest.first_chunk() {
        let long = u32::from_be_bytes(*long) as usize;
        let Some((part, after)) = long.checked_add(4).and_then(|n| rest.split_at_checked(n)) else {
            return picture;
        };
        parts.push(part);
        rest = after;
    }
    if !rest.is_empty() || !parts.iter().any(|p| described(p)) {
        return picture;
    }
    parts.retain(|p| !described(p));
    parts.concat()
}

struct Bits<'a> {
    from: &'a [u8],
    at: usize,
    /// What was read, bit by bit, is written here again.
    to: Vec<bool>,
}

impl Bits<'_> {
    fn look(&self, at: usize) -> Option<bool> {
        Some(self.from.get(at / 8)? >> (7 - at % 8) & 1 == 1)
    }

    fn skip(&mut self) -> Option<bool> {
        let b = self.look(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn bit(&mut self) -> Option<bool> {
        let b = self.skip()?;
        self.to.push(b);
        Some(b)
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |v, _| Some(v << 1 | u32::from(self.bit()?)))
    }

    /// A number as the standard packs small ones: as many zeros as there are bits behind the first 1.
    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.bit()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }

    fn put(&mut self, v: u32, n: u32) {
        self.to.extend((0..n).rev().map(|i| v >> i & 1 == 1));
    }
}

/// Three bytes 0 0 1 begin a part of a stream, so a 3 is put in wherever they would come about by chance. Here it is taken out, and put in again
/// at the end.
fn with_colours_in(sps: &[u8]) -> Option<Vec<u8>> {
    let mut plain = Vec::with_capacity(sps.len());
    let mut zeros = 0;
    for &b in sps {
        if zeros == 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        plain.push(b);
    }
    rebuilt(&plain)
}

fn rebuilt(plain: &[u8]) -> Option<Vec<u8>> {
    let mut b = Bits {
        from: plain,
        at: 0,
        to: Vec::new(),
    };
    if b.bits(8)? & 31 != 7 {
        return None;
    }
    let profile = b.bits(8)?;
    b.bits(16)?;
    b.number()?;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        if b.number()? == 3 {
            b.bit()?;
        }
        b.number()?;
        b.number()?;
        b.bit()?;
        if b.bit()? {
            return None; // tables of its own, which no encoder here has
        }
    }
    b.number()?;
    match b.number()? {
        0 => {
            b.number()?;
        }
        1 => {
            b.bit()?;
            b.number()?;
            b.number()?;
            for _ in 0..b.number()?.min(255) {
                b.number()?;
            }
        }
        _ => {}
    }
    b.number()?;
    b.bit()?;
    b.number()?;
    b.number()?;
    if !b.bit()? {
        b.bit()?;
    }
    b.bit()?;
    if b.bit()? {
        for _ in 0..4 {
            b.number()?;
        }
    }
    // From here on it is about how to show the pictures.
    let more = b.skip()?;
    b.put(1, 1);
    if more {
        if b.bit()? && b.bits(8)? == 255 {
            b.bits(32)?;
        }
        if b.bit()? {
            b.bit()?;
        }
        // What it says of colours is left out.
        if b.skip()? {
            b.at += 4;
            if b.skip()? {
                b.at += 24;
            }
        }
    } else {
        b.put(0, 2);
    }
    // Something about the signal: of no television system (5), not in the full range, and the colours are these.
    b.put(1, 1);
    b.put(5, 3);
    b.put(0b01, 2);
    for c in COLOURS {
        b.put(c.into(), 8);
    }
    let end = plain.len() * 8;
    let last = (b.at..end).rev().find(|i| b.look(*i) == Some(true))?;
    if more {
        while b.at < last {
            b.bit()?;
        }
    } else {
        // Nothing about the place of colours, times, buffers and the order of pictures.
        b.put(0, 6);
    }
    b.put(1, 1);
    let bytes = b.to.chunks(8).map(|c| {
        let v = c.iter().fold(0_u8, |v, b| v << 1 | u8::from(*b));
        v << (8 - c.len())
    });
    let mut out = Vec::new();
    let mut zeros = 0;
    for v in bytes {
        if zeros == 2 && v <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if v == 0 { zeros + 1 } else { 0 };
        out.push(v);
    }
    Some(out)
}

#[cfg(test)]
#[path = "avc_tests.rs"]
mod tests;
