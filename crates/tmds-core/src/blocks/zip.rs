//! An ordinary zip file, not squeezed, in the one way in which it is written here (`docs/studio/own-blocks.md` 1), as the exported library is: entries one behind the
//! other without gaps or overlaps, every field the same as it would be written again. So nothing in it can be larger than the file, and nothing can be hidden between the entries.

use std::ops::Range;

const LOCAL: u32 = 0x0403_4B50;
const LOCAL_LEN: usize = 30;
const CENTRAL: u32 = 0x0201_4B50;
const CENTRAL_LEN: usize = 46;
const END: u32 = 0x0605_4B50;
const END_LEN: usize = 22;
/// 1980-01-01, the first day there is: when something was made is nobody else's business.
const DATE: u16 = 0x21;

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
pub(super) fn pack(all: &[(&str, &[u8])]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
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

/// The names of all entries, and where their bytes are. `None`: it is not laid out as [`pack`] does it, or has more than `most` entries.
pub(super) fn entries(zip: &[u8], most: usize) -> Option<Vec<(&str, Range<usize>)>> {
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
    if !is_plain || usize::from(count) > most {
        return None;
    }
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
