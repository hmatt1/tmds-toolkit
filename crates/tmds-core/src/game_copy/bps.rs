//! BPS, the form of a patch: `BPS1`, the lengths of source, target and remark, then actions, then the CRC-32 of source, target and of the patch itself. Written after
//! byuu's description of it. Many programs take it, and refuse a wrong game by themselves.

use super::Stretch;

const MAGIC: &[u8] = b"BPS1";
const SUMS: usize = 12;
/// Larger targets are not made: twice the largest DS game.
const MAX_TARGET: u64 = 1 << 30;

/// Why a patch cannot be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BpsError {
    #[error("this is not a BPS patch, or it is damaged")]
    Damaged,
    #[error("the patch is made for another file")]
    OtherSource,
}

fn number(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let low = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(low | 0x80);
            return;
        }
        out.push(low);
        v -= 1;
    }
}

fn action(out: &mut Vec<u8>, kind: u64, len: usize) {
    number(out, (len as u64 - 1) << 2 | kind);
}

/// How far to go from `at` to `to`.
fn way(out: &mut Vec<u8>, at: usize, to: usize) {
    number(out, (at.abs_diff(to) as u64) << 1 | u64::from(to < at));
}

/// `remark`: whatever people should know. The description wants XML there.
pub(super) fn write(source: &[u8], target: &[u8], stretches: &[Stretch], remark: &str) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    number(&mut out, source.len() as u64);
    number(&mut out, target.len() as u64);
    number(&mut out, remark.len() as u64);
    out.extend(remark.as_bytes());
    // Where the target is, and where the last copy from the source and from the target ended.
    let (mut at, mut from_source, mut from_target) = (0, 0, 0);
    for s in stretches {
        match s {
            Stretch::Same { from, len } if *from == at => action(&mut out, 0, *len),
            Stretch::Same { from, len } => {
                action(&mut out, 2, *len);
                way(&mut out, from_source, *from);
                from_source = from + len;
            }
            Stretch::New(bytes) => {
                action(&mut out, 1, bytes.len());
                out.extend_from_slice(bytes);
            }
            Stretch::Empty(len) => {
                // A zero, and then each one from the one before.
                action(&mut out, 1, 1);
                out.push(0);
                if *len > 1 {
                    action(&mut out, 3, len - 1);
                    way(&mut out, from_target, at);
                    from_target = at + len - 1;
                }
            }
        }
        at += s.len();
    }
    for sum in [crc32fast::hash(source), crc32fast::hash(target)] {
        out.extend(sum.to_le_bytes());
    }
    let own = crc32fast::hash(&out);
    out.extend(own.to_le_bytes());
    out
}

/// The target. Written from the description, for files from anywhere, and not out of what [`write`] does.
///
/// # Errors
/// [`BpsError`]. A patch that gives anything but what it promises is damaged.
pub fn apply(source: &[u8], patch: &[u8]) -> Result<Vec<u8>, BpsError> {
    use BpsError::Damaged;
    let end = patch.len().checked_sub(SUMS).ok_or(Damaged)?;
    let sum = |at: usize| {
        patch
            .get(at..at + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
    };
    if !patch.starts_with(MAGIC) || sum(end + 8) != Some(crc32fast::hash(&patch[..end + 8])) {
        return Err(Damaged);
    }
    if sum(end) != Some(crc32fast::hash(source)) {
        return Err(BpsError::OtherSource);
    }
    let body = &patch[..end];
    let mut at = MAGIC.len();
    let read = |at: &mut usize| -> Result<u64, BpsError> {
        let (mut value, mut unit) = (0u64, 1u64);
        loop {
            let b = *body.get(*at).ok_or(Damaged)?;
            *at += 1;
            let part = u64::from(b & 0x7F).checked_mul(unit);
            value = part.and_then(|p| value.checked_add(p)).ok_or(Damaged)?;
            if b & 0x80 != 0 {
                return Ok(value);
            }
            unit = unit.checked_mul(128).ok_or(Damaged)?;
            value = value.checked_add(unit).ok_or(Damaged)?;
        }
    };
    if read(&mut at)? != source.len() as u64 {
        return Err(BpsError::OtherSource);
    }
    let size = read(&mut at)?;
    let remark = usize::try_from(read(&mut at)?).map_err(|_| Damaged)?;
    at = at
        .checked_add(remark)
        .filter(|a| *a <= end)
        .ok_or(Damaged)?;
    if size > MAX_TARGET {
        return Err(Damaged);
    }
    let size = size as usize;
    let mut out: Vec<u8> = Vec::new();
    let moved = |from: usize, way: u64| -> Result<usize, BpsError> {
        let far = usize::try_from(way >> 1).map_err(|_| Damaged)?;
        let to = if way & 1 == 1 {
            from.checked_sub(far)
        } else {
            from.checked_add(far)
        };
        to.ok_or(Damaged)
    };
    let (mut from_source, mut from_target) = (0usize, 0usize);
    while at < end {
        let a = read(&mut at)?;
        let len = usize::try_from(a >> 2).map_err(|_| Damaged)? + 1;
        if len > size - out.len() {
            return Err(Damaged);
        }
        let here = out.len();
        match a & 3 {
            0 => out.extend_from_slice(source.get(here..here + len).ok_or(Damaged)?),
            1 => {
                out.extend_from_slice(body.get(at..at + len).ok_or(Damaged)?);
                at += len;
            }
            2 => {
                from_source = moved(from_source, read(&mut at)?)?;
                let to = from_source.checked_add(len).ok_or(Damaged)?;
                out.extend_from_slice(source.get(from_source..to).ok_or(Damaged)?);
                from_source = to;
            }
            _ => {
                from_target = moved(from_target, read(&mut at)?)?;
                // It may run into what it writes itself.
                for _ in 0..len {
                    let b = *out.get(from_target).ok_or(Damaged)?;
                    out.push(b);
                    from_target += 1;
                }
            }
        }
    }
    if out.len() != size || sum(end + 4) != Some(crc32fast::hash(&out)) {
        return Err(Damaged);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_stretch_comes_back() {
        let source: Vec<u8> = (0..2000u32).map(|i| ((i * i) >> 3) as u8).collect();
        let stretches = [
            Stretch::Same { from: 0, len: 300 },
            Stretch::New(b"new".to_vec()),
            Stretch::Same {
                from: 700,
                len: 200,
            },
            Stretch::Empty(1),
            Stretch::Same { from: 100, len: 1 },
            Stretch::Empty(400),
            Stretch::New(vec![7; 200]),
            Stretch::Empty(2),
            Stretch::Same {
                from: 1107,
                len: 893,
            },
        ];
        let mut target = Vec::new();
        for s in &stretches {
            match s {
                Stretch::Same { from, len } => target.extend(&source[*from..from + len]),
                Stretch::New(b) => target.extend(b),
                Stretch::Empty(n) => target.resize(target.len() + n, 0),
            }
        }
        let patch = write(&source, &target, &stretches, "a remark");
        assert_eq!(apply(&source, &patch), Ok(target));
        assert_eq!(apply(&source[1..], &patch), Err(BpsError::OtherSource));
        // By hand: "ab" becomes "abc".
        let mut small = b"BPS1\x82\x83\x80\x84\x81c".to_vec();
        for part in [&b"ab"[..], b"abc"] {
            small.extend(crc32fast::hash(part).to_le_bytes());
        }
        small.extend(crc32fast::hash(&small).to_le_bytes());
        assert_eq!(apply(b"ab", &small), Ok(b"abc".to_vec()));

        // The same with every kind, forwards and backwards, and one that runs into what it writes itself. Another program made and applied it.
        let fixed: &[u8] = &[
            0x42, 0x50, 0x53, 0x31, 0x8a, 0x91, 0x82, 0x6f, 0x6b, 0x88, 0x81, 0x58, 0x8a, 0x8e,
            0x8a, 0x91, 0x85, 0x58, 0x59, 0x93, 0x94, 0x3a, 0x70, 0x81, 0x39, 0x29, 0x15, 0xc3,
            0xdd, 0xa5, 0xd3, 0xee, 0x5d,
        ];
        assert_eq!(
            apply(b"abcdefghij", fixed),
            Ok(b"abcXhijcdeXYXYXYX".to_vec())
        );

        // Whatever is changed, with a good check value: refused, or it is what it promises. Never a panic.
        let mut seed = 5u64;
        for _ in 0..50_000 {
            let mut p = patch[..patch.len() - 4].to_vec();
            for _ in 0..2 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let at = (seed >> 33) as usize % p.len();
                p[at] = (seed >> 24) as u8;
            }
            p.extend(crc32fast::hash(&p).to_le_bytes());
            let _ = apply(&source, &p);
        }
        for n in 0..patch.len() {
            assert!(apply(&source, &patch[..n]).is_err());
        }
    }
}
