//! Reads the index of an .mp4 that a system's encoder has written: where its pictures and its sound lie, and in which order they are shown.
//!
//! It knows what such files have, not all that an .mp4 can have. Every number is checked against the file, so a damaged one is an error.

use std::io::{Read, Seek, SeekFrom};

use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Sound,
}

/// A picture, or a packet of sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Where it is in the file.
    pub at: u64,
    pub bytes: u32,
    /// When it is shown or heard, in the track's unit, without the edit list.
    pub time: i64,
    /// Whether players can begin here.
    pub key: bool,
}

/// A track of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    /// Parts of a second in which times are given.
    pub unit: u32,
    /// `avcC`, or the `AudioSpecificConfig`.
    pub config: Vec<u8>,
    /// Where the film begins in this track's time, from the edit list.
    pub begin: i64,
    /// In the order of decoding.
    pub samples: Vec<Sample>,
}

fn damaged() -> Error {
    Error::Encoder("the file it wrote cannot be read".into())
}

/// More than any index of a film we make. A damaged file could ask for all of the memory.
const MAX_INDEX: u64 = 256 << 20;

/// Finds the index (`moov`) in a file, wherever it is, and returns what is in it.
///
/// # Errors
/// [`Error::File`] if it cannot be read, [`Error::Encoder`] if there is none.
pub fn find_index(file: &mut (impl Read + Seek)) -> Result<Vec<u8>, Error> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        file.read_exact(&mut head[..8])?;
        let mut bytes = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let mut skip = 8;
        if bytes == 1 {
            file.read_exact(&mut head[8..])?;
            bytes = head[8..].iter().fold(0, |v, b| v << 8 | u64::from(*b));
            skip = 16;
        }
        let inside = bytes.checked_sub(skip).ok_or_else(damaged)?;
        let next = at.checked_add(bytes).filter(|n| *n <= end);
        let next = next.ok_or_else(damaged)?;
        if &head[4..8] == b"moov" {
            if inside > MAX_INDEX {
                return Err(damaged());
            }
            let mut moov = vec![0; inside as usize];
            file.read_exact(&mut moov)?;
            return Ok(moov);
        }
        at = next;
    }
    Err(damaged())
}

/// Whether a file of ours has everything in it that its boxes promise: a film whose writing was cut off is shorter.
#[must_use]
pub fn is_whole(file: &mut (impl Read + Seek)) -> bool {
    let mut go = || -> Option<bool> {
        let end = file.seek(SeekFrom::End(0)).ok()?;
        let (mut at, mut names) = (0, Vec::new());
        while at < end {
            file.seek(SeekFrom::Start(at)).ok()?;
            let mut head = [0; 16];
            file.read_exact(&mut head[..8]).ok()?;
            let mut bytes = u64::from(u32_at(&head, 0)?);
            if bytes == 1 {
                file.read_exact(&mut head[8..]).ok()?;
                bytes = u64_at(&head, 8)?;
            }
            names.push(*head[4..].first_chunk::<4>()?);
            at = at.checked_add(bytes).filter(|_| bytes >= 8)?;
        }
        Some(at == end && names == [*b"ftyp", *b"moov", *b"mdat"])
    };
    go().unwrap_or(false)
}

/// What is in an index: its pictures and its sound. Tracks of other kinds are left out.
///
/// # Errors
/// [`Error::Encoder`] if it is damaged.
pub fn read_index(moov: &[u8]) -> Result<Vec<Found>, Error> {
    let mut all = Vec::new();
    for (name, trak) in boxes(moov) {
        if name == *b"trak"
            && let Some(found) = track(trak).ok_or_else(damaged)?
        {
            all.push(found);
        }
    }
    Ok(all)
}

/// The boxes in `b`. Ends with the first that does not fit.
fn boxes(mut b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let bytes = u32_at(b, 0)? as usize;
        let name = *b.get(4..)?.first_chunk()?;
        let inside = b.get(8..bytes)?;
        b = &b[bytes..];
        Some((name, inside))
    })
}

fn inside<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter()
        .try_fold(b, |b, name| boxes(b).find(|(n, _)| n == *name).map(|f| f.1))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*b.get(at..)?.first_chunk()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(*b.get(at..)?.first_chunk()?))
}

/// A table: 4 bytes of version, `before` more, how many there are, and then `N` numbers for each.
fn table<const N: usize>(b: &[u8], before: usize) -> Option<Vec<[u32; N]>> {
    let n = u32_at(b, 4 + before)? as usize;
    let rows = b.get(8 + before..)?;
    let rows = rows.get(..n.checked_mul(4 * N)?)?;
    let row = |r: &[u8]| std::array::from_fn(|i| u32_at(r, 4 * i).unwrap_or(0));
    Some(rows.chunks_exact(4 * N).map(row).collect())
}

/// `None`: damaged. `Some(None)`: neither pictures nor sound.
fn track(trak: &[u8]) -> Option<Option<Found>> {
    let mdia = inside(trak, &[b"mdia"])?;
    let kind = match inside(mdia, &[b"hdlr"])?.get(8..12)? {
        b"vide" => Kind::Video,
        b"soun" => Kind::Sound,
        _ => return Some(None),
    };
    let mdhd = inside(mdia, &[b"mdhd"])?;
    let unit = u32_at(mdhd, if mdhd.first()? == &1 { 20 } else { 12 })?;
    let stbl = inside(mdia, &[b"minf", b"stbl"])?;
    let entry = inside(stbl, &[b"stsd"])?.get(8..)?;
    let config = match kind {
        Kind::Video => {
            let avc1 = inside(entry, &[b"avc1"])?;
            inside(avc1.get(78..)?, &[b"avcC"])?.to_vec()
        }
        Kind::Sound => {
            let mp4a = inside(entry, &[b"mp4a"])?;
            aac_config(inside(mp4a.get(28..)?, &[b"esds"])?.get(4..)?)?
        }
    };
    let begin = match inside(trak, &[b"edts", b"elst"]) {
        None => 0,
        Some(e) if e.first()? == &1 => u64_at(e, 16)? as i64,
        Some(e) => i64::from(u32_at(e, 12)? as i32),
    };
    Some(Some(Found {
        kind,
        unit,
        config,
        begin,
        samples: samples(stbl)?,
    }))
}

/// The part with number 5 in the nested descriptions of `esds`.
fn aac_config(mut b: &[u8]) -> Option<Vec<u8>> {
    loop {
        let (tag, mut rest) = b.split_first()?;
        let mut bytes = 0_usize;
        // Seven bits in each byte; the highest says that another one follows.
        for _ in 0..4 {
            let (v, r) = rest.split_first()?;
            rest = r;
            bytes = bytes << 7 | usize::from(v & 0x7f);
            if v & 0x80 == 0 {
                break;
            }
        }
        b = match tag {
            3 => rest.get(3..)?,
            4 => rest.get(13..)?,
            5 => return rest.get(..bytes).map(<[u8]>::to_vec),
            _ => rest.get(bytes..)?,
        };
    }
}

fn samples(stbl: &[u8]) -> Option<Vec<Sample>> {
    let stsz = inside(stbl, &[b"stsz"])?;
    let sizes: Vec<u32> = match u32_at(stsz, 4)? {
        0 => table::<1>(stsz, 4)?.into_iter().map(|[s]| s).collect(),
        // All of one size: no film of ours, and the number of them would be unchecked.
        _ => return None,
    };
    let runs: Vec<u64> = match (inside(stbl, &[b"stco"]), inside(stbl, &[b"co64"])) {
        (Some(b), _) => {
            let all = table::<1>(b, 0)?;
            all.into_iter().map(|[at]| at.into()).collect()
        }
        (None, b) => {
            let all = table::<2>(b?, 0)?;
            let wide = |[a, b]: [u32; 2]| u64::from(a) << 32 | u64::from(b);
            all.into_iter().map(wide).collect()
        }
    };
    let counts = table::<3>(inside(stbl, &[b"stsc"])?, 0)?;
    let keys = inside(stbl, &[b"stss"]).map(|b| table::<1>(b, 0));
    let keys = match keys {
        None => None,
        Some(k) => Some(k?),
    };

    let mut all = Vec::with_capacity(sizes.len());
    let mut next = sizes.iter();
    let mut row = 0;
    for (i, start) in (1u32..).zip(runs) {
        while counts.get(row + 1).is_some_and(|c| c[0] <= i) {
            row += 1;
        }
        let mut at = start;
        for bytes in next.by_ref().take(counts.get(row)?[1] as usize) {
            all.push(Sample {
                at,
                bytes: *bytes,
                time: 0,
                key: keys.is_none(),
            });
            at = at.checked_add(u64::from(*bytes))?;
        }
    }
    if all.len() != sizes.len() {
        return None;
    }
    for [number] in keys.into_iter().flatten() {
        all.get_mut((number as usize).checked_sub(1)?)?.key = true;
    }
    let mut left = all.iter_mut();
    let mut time = 0_i64;
    for [count, lasts] in table::<2>(inside(stbl, &[b"stts"])?, 0)? {
        for s in left.by_ref().take(count as usize) {
            s.time = time;
            time = time.checked_add(lasts.into())?;
        }
    }
    if left.next().is_some() {
        return None;
    }
    if let Some(b) = inside(stbl, &[b"ctts"]) {
        let mut left = all.iter_mut();
        for [count, wait] in table::<2>(b, 0)? {
            for s in left.by_ref().take(count as usize) {
                // Below 0 only in version 1; nobody waits for 2^31 in version 0.
                s.time += i64::from(wait as i32);
            }
        }
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::clock::Ratio;
    use crate::mp4::Index;

    /// A film of 100 pictures, of which every third is described by the one after it, with sound between them.
    fn film() -> (Index, Vec<u8>) {
        let mut index = Index::new((640, 360), Ratio { num: 60, den: 1 });
        index.avc = vec![1, 0x64, 0, 30, 9, 9];
        index.aac = vec![0x11, 0x90];
        index.delay = 1024;
        index.samples = 80_000;
        let mut data = Vec::new();
        let order = (0..100).map(|i| match i % 3 {
            1 if i < 98 => i + 1,
            2 => i - 1,
            _ => i,
        });
        for (i, number) in order.enumerate() {
            let bytes = 5 + i % 7;
            data.extend(vec![number as u8; bytes]);
            // Moved, and not in the film's own unit.
            index.picture(bytes as u32, i % 30 == 0, 700 + 16_667 * i64::from(number));
            if i % 2 == 0 {
                data.extend([200, i as u8]);
                index.packet(2);
            }
        }
        for _ in 0..40 {
            data.extend([200, 0]);
            index.packet(2);
        }
        let mut file = index.head().expect("an index");
        file.extend(data);
        (index, file)
    }

    #[test]
    fn what_is_written_is_read_again() {
        let (index, file) = film();
        assert_eq!(&file[4..12], b"ftypisom");
        assert_eq!(&file[36..40], b"moov", "the index is in front");
        let moov = find_index(&mut Cursor::new(&file)).expect("an index");
        let all = read_index(&moov).expect("tracks");
        let [video, sound] = &all[..] else {
            panic!("{all:?}")
        };
        assert_eq!((video.kind, sound.kind), (Kind::Video, Kind::Sound));
        assert_eq!((video.unit, sound.unit), (10_020, 48_000));
        assert_eq!((&video.config, &sound.config), (&index.avc, &index.aac));
        assert_eq!((video.samples.len(), sound.samples.len()), (100, 90));
        assert_eq!((video.begin, sound.begin), (167, 1024));
        for s in &video.samples {
            let b = &file[s.at as usize..][..s.bytes as usize];
            // Shown on its exact time, from 0 on.
            let number = (s.time - video.begin) / 167;
            assert_eq!((s.time - video.begin) % 167, 0);
            assert!(b.iter().all(|v| i64::from(*v) == number), "{number}: {b:?}");
        }
        let keys = video.samples.iter().enumerate().filter(|(_, s)| s.key);
        assert_eq!(keys.map(|(i, _)| i).collect::<Vec<_>>(), [0, 30, 60, 90]);
        for (i, s) in sound.samples.iter().enumerate() {
            assert_eq!(file[s.at as usize], 200);
            assert_eq!((s.bytes, s.time), (2, 1024 * i as i64));
        }
        // To the last byte.
        let last = sound.samples[89];
        assert_eq!(last.at as usize + 2, file.len());
    }

    #[test]
    fn a_film_that_was_cut_off_is_not_whole() {
        let (_, file) = film();
        assert!(is_whole(&mut Cursor::new(&file)));
        for n in 0..file.len() {
            assert!(!is_whole(&mut Cursor::new(&file[..n])), "{n}");
        }
        let longer = [&file[..], &[0; 9]].concat();
        assert!(!is_whole(&mut Cursor::new(longer)));
    }

    #[test]
    fn a_film_with_holes_is_refused() {
        let (good, _) = film();
        good.head().expect("a film");
        let broken = |change: &dyn Fn(&mut Index)| {
            let mut index = film().0;
            change(&mut index);
            assert!(index.head().is_err());
        };
        broken(&|i| i.picture(3, false, 700));
        broken(&|i| i.avc.clear());
        broken(&|i| i.aac.clear());
        broken(&|i| i.samples = 200_000);
        assert!(Index::new((64, 64), good_rate()).head().is_err());
        let mut no_key = Index::new((64, 64), good_rate());
        no_key.avc = vec![1];
        no_key.picture(3, false, 0);
        assert!(no_key.head().is_err());
    }

    fn good_rate() -> Ratio {
        Ratio { num: 60, den: 1 }
    }

    /// Times have 4 bytes where they fit, which every player knows, and 8 in a film of days.
    #[test]
    fn times_are_as_short_as_they_can_be() {
        for (rate, wide) in [
            (good_rate(), 0),
            (
                Ratio {
                    num: 1,
                    den: 60_000,
                },
                1,
            ),
        ] {
            let mut index = Index::new((64, 64), rate);
            index.avc = vec![1];
            (0..5).for_each(|i| index.picture(9, i == 0, i));
            let head = index.head().expect("an index");
            let moov = inside(&head, &[b"moov"]).expect("an index");
            for path in [
                &[b"mvhd"][..],
                &[b"trak", b"tkhd"],
                &[b"trak", b"edts", b"elst"],
                &[b"trak", b"mdia", b"mdhd"],
            ] {
                let version = inside(moov, path).expect("the box")[0];
                assert_eq!(version, wide, "{path:?}");
            }
            let video = &read_index(moov).expect("tracks")[0];
            assert_eq!((video.begin, video.samples.len()), (0, 5));
        }
    }

    /// Beyond 4 GB places need 8 bytes. Only the index is made here.
    #[test]
    fn a_long_film_has_wide_places() {
        let mut index = Index::new((64, 64), good_rate());
        index.avc = vec![1];
        for i in 0..100 {
            index.picture(100_000_000, i == 0, i);
        }
        let head = index.head().expect("an index");
        let tail = &head[head.len() - 16..];
        assert_eq!((u32_at(tail, 0), &tail[4..8]), (Some(1), &b"mdat"[..]));
        assert_eq!(u64_at(tail, 8), Some(10_000_000_016));
        let moov = &head[40..head.len() - 16];
        let video = &read_index(moov).expect("tracks")[0];
        let last = video.samples[99];
        assert_eq!(last.at, head.len() as u64 + 9_900_000_000);
    }

    #[test]
    fn damaged_files_are_errors() {
        let (_, file) = film();
        let moov = find_index(&mut Cursor::new(&file)).expect("an index");
        let mut seed = 1_u32;
        for _ in 0..20_000 {
            let mut bad = moov.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = seed as usize % bad.len();
                bad[at] = (seed >> 24) as u8;
            }
            // An error or not, but no panic and no endless work.
            let _ = read_index(&bad);
        }
        for n in 0..file.len().min(3000) {
            assert!(find_index(&mut Cursor::new(&file[..n])).is_err());
        }
    }
}
