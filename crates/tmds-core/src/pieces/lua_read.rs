//! Reading the catalog chunks the way the game's `LuaRef` helpers do (`docs/formats/track-pieces.md` §1), but
//! failing closed where the game would crash or behave in a way that depends on memory contents.

use crate::lua::{Evaluated, TableId, Value};

/// Most fields (integer keys 1..=n) an entry table may have. The ROM's longest entry has 14 (`PieceData`).
/// Keeps every integer key far below 4096, so `luaH_getnum`'s `k << 24` quirk (lua-chunk.md §5.3) cannot apply.
pub const MAX_FIELDS: usize = 32;

/// Longest string field (model names, text keys, ids) accepted. The ROM's longest is 40 bytes.
pub const MAX_NAME_LEN: usize = 96;

/// An entry table read as fields `[1]..[n]` (holes nil). Fails on any key that is not a whole number in
/// `1..=MAX_FIELDS`.
pub(crate) struct Fields {
    vals: Vec<Value>,
    /// `luaL_getn`: consecutive non-nil fields from `[1]`, or the entry count when that is 0.
    getn: usize,
}

impl Fields {
    pub(crate) fn read(ev: &Evaluated, t: TableId) -> Result<Self, String> {
        let mut vals = Vec::new();
        let mut count = 0usize;
        for (k, v) in ev.entries(t) {
            let index = match k {
                Value::Number(n) if n & 0xFFF == 0 && n > 0 => usize::try_from(n >> 12).ok(),
                _ => None,
            }
            .filter(|&i| i <= MAX_FIELDS)
            .ok_or_else(|| {
                format!(
                    "entry has key {} (only [1]..[{MAX_FIELDS}] are accepted)",
                    key_text(ev, k)
                )
            })?;
            if vals.len() < index {
                vals.resize(index, Value::Nil);
            }
            if let Some(slot) = vals.get_mut(index - 1) {
                *slot = v;
            }
            count += 1;
        }
        let border = vals.iter().take_while(|v| !v.is_nil()).count();
        let getn = if border == 0 { count } else { border };
        Ok(Self { vals, getn })
    }

    /// Field `[i]` (1-based); nil when absent.
    pub(crate) fn get(&self, i: usize) -> Value {
        i.checked_sub(1)
            .and_then(|k| self.vals.get(k))
            .copied()
            .unwrap_or(Value::Nil)
    }

    /// `LuaRef::inRange(i − 1)`: whether Lua position `[i]` is within `luaL_getn`.
    pub(crate) fn in_range(&self, i: usize) -> bool {
        i >= 1 && i - 1 < self.getn
    }

    /// `getNumber`: a number field (raw fx32); nil reads as 0 (`lua_tonumber`). Other types fail (the game would
    /// convert strings, which no ROM entry relies on).
    pub(crate) fn number_or_zero(&self, i: usize) -> Result<i32, String> {
        match self.get(i) {
            Value::Number(n) => Ok(n),
            Value::Nil => Ok(0),
            other => Err(format!(
                "[{i}] is a {}, expected a number",
                other.type_name()
            )),
        }
    }

    /// `getString`: a string field that must be present (the game passes NULL on to `strlen`/`strtod`).
    pub(crate) fn string<'e>(&self, ev: &'e Evaluated, i: usize) -> Result<&'e [u8], String> {
        match self.get(i) {
            Value::String(s) => {
                let b = ev.str(s);
                if b.len() > MAX_NAME_LEN {
                    return Err(format!(
                        "[{i}] is {} bytes long (limit {MAX_NAME_LEN})",
                        b.len()
                    ));
                }
                Ok(b)
            }
            other => Err(format!(
                "[{i}] is a {}, expected a string",
                other.type_name()
            )),
        }
    }
}

/// A key for messages.
pub(crate) fn key_text(ev: &Evaluated, k: Value) -> String {
    match k {
        Value::String(s) => crate::lua::quote_display(ev.str(s)),
        Value::Number(n) => crate::lua::fx32_decimal(n),
        other => other.type_name().to_owned(),
    }
}

/// The C99 `strtod` reading of an id string (§1.3.1), restricted to what the spec allows: optional spaces, then
/// `0x`/`0X` and 1-8 hex digits, or 1-10 decimal digits, then optional spaces. Anything else fails.
pub fn parse_id(s: &[u8]) -> Result<u32, String> {
    let shown = || crate::lua::quote_display(s);
    if s.iter().any(|&c| c.is_ascii_whitespace() && c != b' ') {
        return Err(format!("id {} has white space other than spaces", shown()));
    }
    let t = s.trim_ascii();
    let (digits, radix, max) = match t {
        [b'0', b'x' | b'X', rest @ ..] => (rest, 16, 8),
        _ => (t, 10, 10),
    };
    if digits.is_empty()
        || digits.len() > max
        || !digits.iter().all(|c| char::from(*c).is_digit(radix))
    {
        return Err(format!(
            "id {} is not hex (0x + 1-8 digits) or decimal",
            shown()
        ));
    }
    let text = std::str::from_utf8(digits).map_err(|_| format!("id {} is not ASCII", shown()))?;
    u32::from_str_radix(text, radix).map_err(|_| format!("id {} does not fit 32 bits", shown()))
}

/// A model name: printable ASCII without path separators (it becomes part of a VFS path).
pub(crate) fn model_name(b: &[u8], what: &str) -> Result<String, String> {
    if b.iter()
        .all(|&c| (0x21..0x7F).contains(&c) && c != b'/' && c != b'\\')
    {
        Ok(String::from_utf8_lossy(b).into_owned())
    } else {
        Err(format!(
            "{what} {} is not a plain name",
            crate::lua::quote_display(b)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_restricted_strtod() {
        assert_eq!(parse_id(b"0x73 "), Ok(0x73));
        assert_eq!(parse_id(b"0X1f"), Ok(0x1F));
        assert_eq!(parse_id(b"  42  "), Ok(42));
        assert_eq!(parse_id(b"0xffffffff"), Ok(u32::MAX));
        for bad in [
            &b""[..],
            b" ",
            b"0x",
            b"0x123456789",
            b"-1",
            b"+1",
            b"1.5",
            b"0x1g",
            b"\t1",
            b"1\n",
            b"12345678901",
            b"9999999999",
        ] {
            assert!(parse_id(bad).is_err(), "{bad:?}");
        }
    }
}
