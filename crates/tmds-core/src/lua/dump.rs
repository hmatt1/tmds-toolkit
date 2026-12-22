//! Text renderings of values: the canonical dump (shared contract with the oracle), fx32 decimals, escapes.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::eval::Evaluated;
use super::table::{TableId, Value};

/// fx32 raw value as an exact decimal: `4096` → `"1"`, `6144` → `"1.5"`, `-1` → `"-0.000244140625"`.
pub fn fx32_decimal(raw: i32) -> String {
    let neg = raw < 0;
    let abs = i64::from(raw).unsigned_abs();
    let int = abs >> 12;
    let frac = abs & 0xFFF;
    let sign = if neg { "-" } else { "" };
    if frac == 0 {
        return format!("{sign}{int}");
    }
    // frac / 4096 = frac * 244 140 625 / 10^12, exactly.
    let digits = format!("{:012}", frac * 244_140_625);
    format!("{sign}{int}.{}", digits.trim_end_matches('0'))
}

/// The canonical string escape: bytes 0x20..=0x7E except `"` and `\` as themselves, everything else `\xHH`.
pub fn escape_bytes_into(out: &mut String, bytes: &[u8]) {
    for &b in bytes {
        if (0x20..=0x7E).contains(&b) && b != b'"' && b != b'\\' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "\\x{b:02X}");
        }
    }
}

/// Latin-1 decoding (every byte is the code point of the same value; lossless).
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// A display form of a string: Latin-1, with control characters, `"` and `\` escaped Lua-style, in quotes.
pub fn quote_display(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() + 2);
    s.push('"');
    for &b in bytes {
        match b {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            b'\t' => s.push_str("\\t"),
            0x00..=0x1F | 0x7F..=0x9F => {
                let _ = write!(s, "\\x{b:02X}");
            }
            _ => s.push(char::from(b)),
        }
    }
    s.push('"');
    s
}

/// Bytes of a string that [`quote_display_short`] and [`display_name_short`] show.
pub const DISPLAY_PREFIX: usize = 120;

/// [`quote_display`] of at most the first [`DISPLAY_PREFIX`] bytes; a longer string gets `… (N bytes)` after
/// the closing quote. At most `4 * DISPLAY_PREFIX + 32` bytes, whatever the input.
pub fn quote_display_short(bytes: &[u8]) -> String {
    match bytes.get(..DISPLAY_PREFIX) {
        Some(head) if head.len() < bytes.len() => {
            format!("{}… ({} bytes)", quote_display(head), bytes.len())
        }
        _ => quote_display(bytes),
    }
}

/// A name (global or identifier) for display, without quotes: Latin-1, with `\` as `\\` and the control bytes
/// 0x00-0x1F and 0x7F-0x9F as `\xHH`.
pub fn display_name(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'\\' => s.push_str("\\\\"),
            0x00..=0x1F | 0x7F..=0x9F => {
                let _ = write!(s, "\\x{b:02X}");
            }
            _ => s.push(char::from(b)),
        }
    }
    s
}

/// [`display_name`] of at most the first [`DISPLAY_PREFIX`] bytes, with `… (N bytes)` when cut.
pub fn display_name_short(bytes: &[u8]) -> String {
    match bytes.get(..DISPLAY_PREFIX) {
        Some(head) if head.len() < bytes.len() => {
            format!("{}… ({} bytes)", display_name(head), bytes.len())
        }
        _ => display_name(bytes),
    }
}

enum Task {
    Value(Value),
    Text(&'static str),
}

/// Tables numbered by first reach in the canonical walk: globals in name order, depth-first, inside a table key
/// before value. Returns the tables in that order (index + 1 = the dump's `t<id>`).
pub fn first_reach_order(ev: &Evaluated) -> Vec<TableId> {
    let mut ids: HashMap<TableId, u32> = HashMap::new();
    let mut order = Vec::new();
    for (_, v) in ev.globals() {
        let mut stack = vec![v];
        while let Some(v) = stack.pop() {
            if let Value::Table(id) = v
                && !ids.contains_key(&id)
            {
                ids.insert(id, u32::try_from(order.len() + 1).unwrap_or(u32::MAX));
                order.push(id);
                let entries: Vec<(Value, Value)> = ev.entries(id).collect();
                for (k, v) in entries.into_iter().rev() {
                    stack.push(v);
                    stack.push(k);
                }
            }
        }
    }
    order
}

fn write_value(ev: &Evaluated, root: Value, out: &mut String, ids: &mut HashMap<TableId, usize>) {
    let mut stack = vec![Task::Value(root)];
    while let Some(task) = stack.pop() {
        let v = match task {
            Task::Text(s) => {
                out.push_str(s);
                continue;
            }
            Task::Value(v) => v,
        };
        match v {
            Value::Nil => out.push_str("nil"),
            Value::Boolean(true) => out.push_str("true"),
            Value::Boolean(false) => out.push_str("false"),
            Value::Number(n) => {
                let _ = write!(out, "n:{n}");
            }
            Value::String(s) => {
                out.push_str("s:\"");
                escape_bytes_into(out, ev.str(s));
                out.push('"');
            }
            Value::Table(id) => {
                if let Some(n) = ids.get(&id) {
                    let _ = write!(out, "t{n}");
                    continue;
                }
                let n = ids.len() + 1;
                ids.insert(id, n);
                let _ = write!(out, "t{n}{{");
                stack.push(Task::Text("}"));
                let entries: Vec<(Value, Value)> = ev.entries(id).collect();
                for (idx, (k, v)) in entries.into_iter().enumerate().rev() {
                    stack.push(Task::Value(v));
                    stack.push(Task::Text("="));
                    stack.push(Task::Value(k));
                    if idx > 0 {
                        stack.push(Task::Text(","));
                    }
                }
            }
        }
    }
}

/// The canonical dump of an evaluation (see [`super::canonical_dump`]). Its size is at most
/// [`super::MAX_OUTPUT_BYTES`]: [`super::evaluate`] fails closed on evaluations whose rendering could be larger.
pub fn canonical_dump_evaluated(ev: &Evaluated) -> String {
    let mut out = String::new();
    let mut ids = HashMap::new();
    for (name, v) in ev.globals() {
        escape_bytes_into(&mut out, name);
        out.push('=');
        write_value(ev, v, &mut out, &mut ids);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fx32_decimals_are_exact() {
        assert_eq!(fx32_decimal(0), "0");
        assert_eq!(fx32_decimal(4096), "1");
        assert_eq!(fx32_decimal(6144), "1.5");
        assert_eq!(fx32_decimal(-4096), "-1");
        assert_eq!(fx32_decimal(1), "0.000244140625");
        assert_eq!(fx32_decimal(-1), "-0.000244140625");
        assert_eq!(fx32_decimal(i32::MIN), "-524288");
        assert_eq!(fx32_decimal(i32::MAX), "524287.999755859375");
    }

    #[test]
    fn escapes() {
        let mut s = String::new();
        escape_bytes_into(&mut s, b"a\"b\\c\x00\xE9~ ");
        assert_eq!(s, "a\\x22b\\x5Cc\\x00\\xE9~ ");
        assert_eq!(quote_display(b"caf\xE9\n"), "\"caf\u{e9}\\n\"");
        assert_eq!(display_name(b"a\x01\\\x85\xE9"), "a\\x01\\\\\\x85\u{e9}");
    }

    #[test]
    fn short_displays_are_bounded() {
        let long = vec![0u8; 500_000];
        let q = quote_display_short(&long);
        assert!(q.len() <= 4 * DISPLAY_PREFIX + 32, "{}", q.len());
        assert!(q.ends_with("\"… (500000 bytes)"), "{q}");
        assert_eq!(quote_display_short(b"ab"), "\"ab\"");
        let n = display_name_short(&[b'x'; 121]);
        assert!(n.ends_with("x… (121 bytes)"), "{n}");
        assert_eq!(display_name_short(&[b'x'; 120]), "x".repeat(120));
    }
}
