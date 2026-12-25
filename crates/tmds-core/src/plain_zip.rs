//! An ordinary zip file, not squeezed, in the one way in which our own files are written: a block (`docs/studio/own-blocks.md` 1) and an exported library (`docs/studio/library.md` 5.1).
//! Entries stand one behind the other without gaps or overlaps, and every field is the same as it would be written again. So nothing in it can be larger than the file, and nothing can
//! be hidden between the entries. What the names may be is up to whoever reads it. The game's own archive is read by [`crate::vfs::ZipArchive`].
//!
//! **What is written may never change by a byte:** versions that are out there read it just as strictly.

use std::ops::Range;

const LOCAL: u32 = 0x0403_4B50;
/// How long the header before an entry's name is.
pub const LOCAL_LEN: usize = 30;
const CENTRAL: u32 = 0x0201_4B50;
const CENTRAL_LEN: usize = 46;
const END: u32 = 0x0605_4B50;
const END_LEN: usize = 22;
/// 1980-01-01, the first day there is: when something was made is nobody else's business.
const DATE: u16 = 0x21;

/// Why a file cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// Not laid out as [`pack`] does it.
    Layout,
    /// It has more entries than were asked for.
    TooMany,
}

/// Whether a file begins as one whose first entry has this name. Its first [`LOCAL_LEN`] bytes and those of the name are enough to tell.
pub fn begins_with(file: &[u8], name: &str) -> bool {
    u32_at(file, 0) == Some(LOCAL)
        && u16_at(file, 26).map(usize::from) == Some(name.len())
        && file.get(LOCAL_LEN..LOCAL_LEN + name.len()) == Some(name.as_bytes())
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let two = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(two.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let four = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(four.try_into().ok()?))
}

/// What both headers of an entry have in common: version, flags, method, time, date, check value, two lengths, length of the name.
fn fields(name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let len = u32::try_from(bytes.len()).ok()?.to_le_bytes();
    let mut out = Vec::new();
    for v in [10, 0, 0, 0, DATE] {
        out.extend(v.to_le_bytes());
    }
    out.extend(crc32fast::hash(bytes).to_le_bytes());
    out.extend([len, len].concat());
    out.extend(u16::try_from(name.len()).ok()?.to_le_bytes());
    Some(out)
}

/// The headers of an entry that begins at `at`, with the name.
fn headers(name: &str, bytes: &[u8], at: usize) -> Option<[Vec<u8>; 2]> {
    let fields = fields(name, bytes)?;
    let mut local = LOCAL.to_le_bytes().to_vec();
    local.extend(&fields);
    local.extend([0, 0]);
    local.extend(name.as_bytes());

    let mut central = CENTRAL.to_le_bytes().to_vec();
    central.extend(10u16.to_le_bytes());
    central.extend(&fields);
    // No extra field, no comment, the first disk, no attributes.
    central.extend([0; 12]);
    central.extend(u32::try_from(at).ok()?.to_le_bytes());
    central.extend(name.as_bytes());
    Some([local, central])
}

/// A zip file with these entries. `None`: too large for one.
pub fn pack(all: &[(&str, &[u8])]) -> Option<Vec<u8>> {
    // An exported library can have 256 MB: made at once in its full size.
    let len =
        |(name, bytes): &(&str, &[u8])| LOCAL_LEN + CENTRAL_LEN + 2 * name.len() + bytes.len();
    let mut out = Vec::with_capacity(all.iter().map(len).sum::<usize>() + END_LEN);
    let mut directory = Vec::new();
    for (name, bytes) in all {
        let [local, central] = headers(name, bytes, out.len())?;
        out.extend(local);
        out.extend(*bytes);
        directory.extend(central);
    }
    let count = u16::try_from(all.len()).ok()?.to_le_bytes();
    let at = u32::try_from(out.len()).ok()?;
    let len = u32::try_from(directory.len()).ok()?;
    out.extend(directory);
    out.extend(END.to_le_bytes());
    out.extend([0; 4]);
    out.extend([count, count].concat());
    out.extend(len.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    Some(out)
}

/// The names of all entries, and where their bytes are. `most`: so many entries it may have.
pub fn entries(zip: &[u8], most: usize) -> Result<Vec<(&str, Range<usize>)>, Unreadable> {
    let (count, start, end) = directory(zip).ok_or(Unreadable::Layout)?;
    if count > most {
        return Err(Unreadable::TooMany);
    }
    all(zip, count, start, end).ok_or(Unreadable::Layout)
}

/// How many entries there are, and from where to where their directory goes.
fn directory(zip: &[u8]) -> Option<(usize, usize, usize)> {
    // The end first: it says how many there are.
    let end = zip.len().checked_sub(END_LEN)?;
    let tail = &zip[end..];
    let count = u16_at(tail, 10)?;
    let (size, start) = (u32_at(tail, 12)? as usize, u32_at(tail, 16)? as usize);
    let is_plain = u32_at(tail, 0) == Some(END)
        && u32_at(tail, 4) == Some(0)
        && u16_at(tail, 8) == Some(count)
        && u16_at(tail, 20) == Some(0)
        && start.checked_add(size) == Some(end);
    is_plain.then_some((count.into(), start, end))
}

fn all(zip: &[u8], count: usize, start: usize, end: usize) -> Option<Vec<(&str, Range<usize>)>> {
    let mut all = Vec::new();
    // Where the next local header has to be, and the next entry of the directory.
    let (mut local, mut at) = (0, start);
    for _ in 0..count {
        let name_len = usize::from(u16_at(zip, local + 26)?);
        let len = u32_at(zip, local + 18)? as usize;
        let from = local + LOCAL_LEN;
        let bytes = from + name_len..(from + name_len).checked_add(len)?;
        let name = std::str::from_utf8(zip.get(from..bytes.start)?).ok()?;
        // Both headers are written again and compared, so nothing in them is overlooked.
        let [is_local, is_central] = headers(name, zip.get(bytes.clone())?, local)?;
        let central = at..at + CENTRAL_LEN + name_len;
        if zip.get(local..bytes.start)? != is_local || zip.get(central.clone())? != is_central {
            return None;
        }
        (local, at) = (bytes.end, central.end);
        all.push((name, bytes));
    }
    (local == start && at == end).then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both checksums are of what the two writers made that were here before this one: the library's and the blocks'.
    #[test]
    fn not_a_byte_is_written_differently() {
        let bytes: Vec<u8> = (0..=255).collect();
        let these: [(&str, &[u8]); 4] = [
            ("library.json", b"{}"),
            ("Anna \u{1F3C1}", &bytes),
            ("empty", b""),
            ("files/a", b"PK\x05\x06"),
        ];
        let zip = pack(&these).unwrap();
        let sum: String = crate::rom::sha1(&zip)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(sum, "af3e6b98ee065f43525817c63635a6827d6424ba");
        assert_eq!(zip.capacity(), zip.len());

        let back = entries(&zip, 4).unwrap();
        let back: Vec<(&str, &[u8])> = back.into_iter().map(|(n, at)| (n, &zip[at])).collect();
        assert_eq!(back, these);
        assert_eq!(entries(&zip, 3), Err(Unreadable::TooMany));
        // How many there are counts for nothing in a file that is none.
        assert_eq!(entries(&zip[1..], 3), Err(Unreadable::Layout));
        assert_eq!(entries(&pack(&[]).unwrap(), 0), Ok(Vec::new()));

        let head = LOCAL_LEN + these[0].0.len();
        assert!(begins_with(&zip[..head], "library.json"));
        assert!(!begins_with(&zip[..head - 1], "library.json"));
        assert!(!begins_with(&zip, "library.jso") && !begins_with(&zip, "library.jsoN"));
    }
}
