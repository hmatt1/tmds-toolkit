//! A `.glb` from anywhere: its description and its numbers. Every number in it can be a lie, so nothing here takes memory by what the file says: corners are
//! read one by one, where they are needed.

use serde_json::Value;

use super::{Result, bad};
use crate::glb;

/// The largest file that is opened.
pub const MAX_FILE: usize = 64 << 20;
/// The largest description. In memory it is many times as large.
const MAX_DESCRIPTION: usize = 4 << 20;

pub struct File<'a> {
    pub json: Value,
    bin: &'a [u8],
}

impl<'a> File<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        if bytes.len() > MAX_FILE {
            return bad("it is larger than 64 MB");
        }
        let word = |at: usize| -> Option<[u8; 4]> { bytes.get(at..at + 4)?.try_into().ok() };
        let number = |at: usize| word(at).map(|w| u32::from_le_bytes(w) as usize);
        if word(0) != Some(glb::MAGIC) {
            return bad("it is no .glb file");
        }
        if number(4) != Some(2) {
            return bad("it is of a glTF version other than 2");
        }
        // Some programs write something behind the end.
        let all = number(8).and_then(|n| bytes.get(..n));
        let Some(all) = all else {
            return bad("it is cut off");
        };
        let (mut at, mut text, mut bin) = (12, None, None);
        while let (Some(long), Some(kind)) = (number(at), word(at + 4)) {
            let end = (at + 8).checked_add(long);
            let Some(data) = end.and_then(|end| all.get(at + 8..end)) else {
                return bad("it is cut off");
            };
            match kind {
                glb::JSON if text.is_none() => text = Some(data),
                glb::BIN if bin.is_none() => bin = Some(data),
                // What the format does not know yet is to be passed over.
                _ => {}
            }
            at += 8 + long.next_multiple_of(4);
        }
        let Some(text) = text else {
            return bad("it has no description");
        };
        if text.len() > MAX_DESCRIPTION {
            return bad("its description is larger than 4 MB");
        }
        // Deeply nested ones are refused by serde_json itself.
        let Ok(json) = serde_json::from_slice::<Value>(text) else {
            return bad("its description is damaged");
        };
        let version = json["asset"]["version"].as_str().unwrap_or_default();
        if !version.starts_with("2.") {
            return bad("it is of a glTF version other than 2");
        }
        Ok(Self {
            json,
            bin: bin.unwrap_or_default(),
        })
    }

    pub fn list(&self, key: &str) -> &[Value] {
        self.json[key].as_array().map_or(&[], Vec::as_slice)
    }

    pub fn item(&self, key: &str, i: usize) -> Result<&Value> {
        match self.list(key).get(i) {
            Some(v) => Ok(v),
            None => bad(format!("something in it is missing ({key} {i})")),
        }
    }

    /// The bytes of a view, and how far one thing in it is from the next, if it says so.
    pub fn view(&self, i: usize) -> Result<(&'a [u8], Option<usize>)> {
        let v = self.item("bufferViews", i)?;
        let buffer = index(v, "buffer")?.unwrap_or(0);
        if buffer != 0 || self.item("buffers", 0)?.get("uri").is_some() {
            return bad("parts of it are in other files. Save it as one .glb file");
        }
        let from = index(v, "byteOffset")?.unwrap_or(0);
        let long = needed(v, "byteLength")?;
        let bytes = from.checked_add(long).and_then(|to| self.bin.get(from..to));
        match bytes {
            Some(b) => Ok((b, index(v, "byteStride")?)),
            None => bad("it is cut off"),
        }
    }

    /// Numbers that are looked at one by one.
    pub fn numbers(&self, i: usize, width: usize) -> Result<Numbers<'a>> {
        let a = self.item("accessors", i)?;
        let has = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            _ => 0,
        };
        if has < width {
            return bad("it has numbers of a wrong kind");
        }
        let kind = Kind::of(needed(a, "componentType")?)?;
        let count = needed(a, "count")?;
        let size = kind.size() * has;
        let mut out = Numbers {
            width: has,
            kind,
            is_share: a["normalized"] == true,
            count,
            bytes: &[],
            stride: size,
            // None: all of them are 0.
            is_there: false,
            others: None,
        };
        if let Some(view) = index(a, "bufferView")? {
            let (bytes, stride) = self.view(view)?;
            let from = index(a, "byteOffset")?.unwrap_or(0);
            let bytes = bytes.get(from..).unwrap_or_default();
            out.stride = stride.unwrap_or(size);
            out.is_there = true;
            out.bytes = bytes;
            check(bytes, count, out.stride, size)?;
        }
        if let Some(s) = a.get("sparse") {
            let count = needed(s, "count")?;
            let part = |key: &str| -> Result<&'a [u8]> {
                let (bytes, _) = self.view(needed(&s[key], "bufferView")?)?;
                let from = index(&s[key], "byteOffset")?.unwrap_or(0);
                Ok(bytes.get(from..).unwrap_or_default())
            };
            let which = Kind::of(needed(&s["indices"], "componentType")?)?;
            let (places, values) = (part("indices")?, part("values")?);
            check(places, count, which.size(), which.size())?;
            check(values, count, size, size)?;
            out.others = Some(Others {
                count,
                which,
                places,
                values,
                size,
            });
        }
        Ok(out)
    }
}

/// `count` things of this size fit, each so far from the one before.
fn check(bytes: &[u8], count: usize, stride: usize, size: usize) -> Result<()> {
    let last = count.checked_sub(1).and_then(|n| n.checked_mul(stride));
    let end = last.and_then(|n| n.checked_add(size));
    match end {
        Some(end) if end <= bytes.len() && stride >= size => Ok(()),
        None if count == 0 => Ok(()),
        _ => bad("it is cut off"),
    }
}

/// A whole number that may be missing. Some programs write `12.0`.
pub fn index(v: &Value, key: &str) -> Result<Option<usize>> {
    let Some(n) = v.get(key).filter(|n| !n.is_null()) else {
        return Ok(None);
    };
    let whole = |n: f64| (n >= 0.0 && n <= f64::from(u32::MAX) && n.fract() == 0.0).then_some(n);
    match n.as_f64().and_then(whole) {
        Some(n) => Ok(Some(n as usize)),
        None => bad(format!("a number in it makes no sense ({key})")),
    }
}

/// One that has to be there.
pub fn needed(v: &Value, key: &str) -> Result<usize> {
    match index(v, key)? {
        Some(n) => Ok(n),
        None => bad(format!("a number in it is missing ({key})")),
    }
}

/// So many numbers, or `None` if there are none.
pub fn floats<const N: usize>(v: &Value, key: &str) -> Result<Option<[f64; N]>> {
    let Some(v) = v.get(key).filter(|n| !n.is_null()) else {
        return Ok(None);
    };
    let all = v.as_array().and_then(|l| {
        let all = l.iter().map(|n| n.as_f64().filter(|n| n.is_finite()));
        all.collect::<Option<Vec<_>>>()?.try_into().ok()
    });
    match all {
        Some(all) => Ok(Some(all)),
        None => bad(format!("a number in it makes no sense ({key})")),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    U32,
    F32,
}

impl Kind {
    fn of(n: usize) -> Result<Self> {
        Ok(match n {
            5120 => Self::I8,
            5121 => Self::U8,
            5122 => Self::I16,
            5123 => Self::U16,
            5125 => Self::U32,
            5126 => Self::F32,
            _ => return bad("it has numbers of a wrong kind"),
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
        }
    }

    /// 0 outside of the bytes, which [`check`] has excluded.
    fn read(self, bytes: &[u8], at: usize) -> f64 {
        let two = || {
            let b = bytes.get(at..at + 2);
            b.map_or([0; 2], |b| [b[0], b[1]])
        };
        let four = || {
            let b = bytes.get(at..at + 4);
            b.map_or([0; 4], |b| [b[0], b[1], b[2], b[3]])
        };
        let one = bytes.get(at).copied().unwrap_or_default();
        match self {
            Self::I8 => f64::from(one as i8),
            Self::U8 => f64::from(one),
            Self::I16 => f64::from(i16::from_le_bytes(two())),
            Self::U16 => f64::from(u16::from_le_bytes(two())),
            Self::U32 => f64::from(u32::from_le_bytes(four())),
            Self::F32 => f64::from(f32::from_le_bytes(four())),
        }
    }

    /// The largest one, for numbers that are shares of it.
    fn whole(self) -> f64 {
        match self {
            Self::I8 => 127.0,
            Self::U8 => 255.0,
            Self::I16 => 32767.0,
            Self::U16 => 65535.0,
            Self::U32 => f64::from(u32::MAX),
            Self::F32 => 1.0,
        }
    }
}

/// Numbers in the file: of several kinds in one stretch, small whole ones, or a list with exceptions.
pub struct Numbers<'a> {
    /// How many belong together.
    pub width: usize,
    kind: Kind,
    is_share: bool,
    pub count: usize,
    bytes: &'a [u8],
    stride: usize,
    is_there: bool,
    others: Option<Others<'a>>,
}

/// Those that are not as in the list, by their place in rising order.
struct Others<'a> {
    count: usize,
    which: Kind,
    places: &'a [u8],
    values: &'a [u8],
    size: usize,
}

impl Numbers<'_> {
    /// The first `N` of the thing with this number. 0 if there is no such thing.
    pub fn get<const N: usize>(&self, i: usize) -> [f64; N] {
        let mut from = (self.is_there && i < self.count).then_some((self.bytes, i * self.stride));
        if let Some(o) = &self.others {
            let place = |k: usize| o.which.read(o.places, k * o.which.size()) as usize;
            let (mut low, mut high) = (0, o.count);
            while low < high {
                let middle = (low + high) / 2;
                if place(middle) < i {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            if low < o.count && place(low) == i {
                from = Some((o.values, low * o.size));
            }
        }
        let Some((bytes, at)) = from else {
            return [0.0; N];
        };
        std::array::from_fn(|k| {
            let v = self.kind.read(bytes, at + k * self.kind.size());
            if self.is_share {
                (v / self.kind.whole()).max(-1.0)
            } else {
                v
            }
        })
    }
}
