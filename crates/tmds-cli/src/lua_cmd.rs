//! `tmds lua dis|eval`: text renderings of a chunk and of what it evaluates to.
//!
//! Size: every rendering here is linear in the evaluation (each table body once, indentation capped at
//! [`MAX_INDENT_LEVELS`]), and `tmds_core::lua::evaluate` fails closed when that could exceed
//! `tmds_core::lua::MAX_OUTPUT_BYTES`, so neither function can produce more. Both are iterative (no recursion on
//! nesting depth).

use std::collections::HashMap;
use std::fmt::Write as _;

use tmds_core::lua::{
    self, Evaluated, TableId, Value, display_name, fx32_decimal, latin1, quote_display,
};

/// Indentation stops growing at this depth; deeper lines show their depth as `(depth N)` instead.
pub const MAX_INDENT_LEVELS: usize = 32;

/// A key as a tree label: identifiers bare, other strings quoted, whole numbers as Lua indices `[k]`.
pub fn key_label(ev: &Evaluated, key: Value) -> String {
    match key {
        Value::String(s) => {
            let b = ev.str(s);
            let ident = !b.is_empty()
                && !b[0].is_ascii_digit()
                && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
            if ident {
                latin1(b)
            } else {
                format!("[{}]", quote_display(b))
            }
        }
        Value::Number(n) if n & 0xFFF == 0 => format!("[{}]", n >> 12),
        Value::Number(n) => format!("[{}]", fx32_decimal(n)),
        other => format!("[{}]", scalar_text(ev, other)),
    }
}

/// A non-table value as text: numbers `1.5 (raw 6144)`, strings quoted Latin-1.
pub fn scalar_text(ev: &Evaluated, v: Value) -> String {
    match v {
        Value::Nil => "nil".to_owned(),
        Value::Boolean(b) => b.to_string(),
        Value::Number(n) => format!("{} (raw {n})", fx32_decimal(n)),
        Value::String(s) => quote_display(ev.str(s)),
        Value::Table(t) => format!("table #{}", t.0),
    }
}

/// The indented tree of `tmds lua eval`.
pub fn tree_text(ev: &Evaluated) -> String {
    enum Task {
        Entry {
            indent: usize,
            label: String,
            value: Value,
        },
        Close {
            indent: usize,
        },
    }
    /// Indentation of a line at `indent` levels: capped, with the depth spelled out past the cap.
    fn pad(out: &mut String, indent: usize) {
        let levels = indent.min(MAX_INDENT_LEVELS);
        let _ = write!(out, "{:w$}", "", w = levels * 2);
        if indent > MAX_INDENT_LEVELS {
            let _ = write!(out, "(depth {indent}) ");
        }
    }
    let mut out = String::new();
    let mut ids: HashMap<TableId, usize> = HashMap::new();
    let mut stack: Vec<Task> = ev
        .globals()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|(name, value)| Task::Entry {
            indent: 0,
            label: display_name(name),
            value,
        })
        .collect();
    while let Some(task) = stack.pop() {
        match task {
            Task::Close { indent } => {
                pad(&mut out, indent);
                out.push_str("}\n");
            }
            Task::Entry {
                indent,
                label,
                value,
            } => {
                pad(&mut out, indent);
                match value {
                    Value::Table(id) => {
                        if let Some(n) = ids.get(&id) {
                            let _ = writeln!(out, "{label} = t{n} (shared)");
                            continue;
                        }
                        let n = ids.len() + 1;
                        ids.insert(id, n);
                        let entries: Vec<(Value, Value)> = ev.entries(id).collect();
                        if entries.is_empty() {
                            let _ = writeln!(out, "{label} = t{n} {{}}");
                            continue;
                        }
                        let _ = writeln!(out, "{label} = t{n} {{");
                        stack.push(Task::Close { indent });
                        for (k, v) in entries.into_iter().rev() {
                            stack.push(Task::Entry {
                                indent: indent + 1,
                                label: key_label(ev, k),
                                value: v,
                            });
                        }
                    }
                    scalar => {
                        let _ = writeln!(out, "{label} = {}", scalar_text(ev, scalar));
                    }
                }
            }
        }
    }
    out
}

fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn json_value(out: &mut String, ev: &Evaluated, ids: &HashMap<TableId, usize>, v: Value) {
    match v {
        Value::Nil => out.push_str("null"),
        Value::Boolean(b) => out.push_str(if b { "true" } else { "false" }),
        Value::Number(n) => {
            let _ = write!(out, "{{\"raw\": {n}, \"fx\": \"{}\"}}", fx32_decimal(n));
        }
        Value::String(s) => json_string(out, &latin1(ev.str(s))),
        Value::Table(t) => {
            let _ = write!(out, "{{\"table\": {}}}", ids.get(&t).copied().unwrap_or(0));
        }
    }
}

/// The JSON of `tmds lua eval --json` (shape documented on the command).
pub fn json_text(ev: &Evaluated) -> String {
    let order = lua::first_reach_order(ev);
    let ids: HashMap<TableId, usize> = order.iter().enumerate().map(|(i, &t)| (t, i + 1)).collect();
    let mut out = String::from("{\n  \"globals\": [");
    for (i, (name, v)) in ev.globals().enumerate() {
        out.push_str(if i == 0 { "\n    " } else { ",\n    " });
        out.push_str("{\"name\": ");
        json_string(&mut out, &latin1(name));
        out.push_str(", \"value\": ");
        json_value(&mut out, ev, &ids, v);
        out.push('}');
    }
    out.push_str("\n  ],\n  \"tables\": [");
    for (i, &t) in order.iter().enumerate() {
        let (asize, nodes) = ev
            .table(t)
            .map_or((0, 0), |t| (t.array_size(), t.node_count()));
        out.push_str(if i == 0 { "\n    " } else { ",\n    " });
        let _ = write!(
            out,
            "{{\"id\": {}, \"array_size\": {asize}, \"node_count\": {nodes}, \"entries\": [",
            i + 1
        );
        for (j, (k, v)) in ev.entries(t).enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            out.push_str("{\"key\": ");
            json_value(&mut out, ev, &ids, k);
            out.push_str(", \"value\": ");
            json_value(&mut out, ev, &ids, v);
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push_str("\n  ]\n}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_chunk() -> Vec<u8> {
        // T = { 1.5, "a\"b" }; U = T
        let put = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
        let mut b = lua::HEADER.to_vec();
        put(&mut b, 0); // NULL source
        put(&mut b, 0);
        b.extend_from_slice(&[0, 0, 0, 3]);
        for _ in 0..3 {
            put(&mut b, 0);
        }
        put(&mut b, 4); // constants
        b.push(3);
        put(&mut b, 0x1800);
        for s in [&b"a\"b"[..], b"T", b"U"] {
            b.push(4);
            put(&mut b, s.len() as u32 + 1);
            b.extend_from_slice(s);
            b.push(0);
        }
        put(&mut b, 0); // protos
        let code = [
            10 | (2 << 15),           // NEWTABLE 0 2 0
            1 | (1 << 24),            // LOADK 1 0
            1 | (1 << 6) | (2 << 24), // LOADK 2 1
            31 | (1 << 6),            // SETLIST 0 1
            7 | (2 << 6),             // SETGLOBAL 0 "T"
            7 | (3 << 6),             // SETGLOBAL 0 "U"
            27 | (1 << 15),           // RETURN 0 1
        ];
        put(&mut b, code.len() as u32);
        for i in code {
            put(&mut b, i);
        }
        b
    }

    /// A chunk with string constants `consts` and `code` (our own bytes).
    fn build(max_stack: u8, consts: &[&[u8]], code: &[u32]) -> Vec<u8> {
        let put = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
        let mut b = lua::HEADER.to_vec();
        put(&mut b, 0);
        put(&mut b, 0);
        b.extend_from_slice(&[0, 0, 0, max_stack]);
        for _ in 0..3 {
            put(&mut b, 0);
        }
        put(&mut b, consts.len() as u32);
        for s in consts {
            b.push(4);
            put(&mut b, s.len() as u32 + 1);
            b.extend_from_slice(s);
            b.push(0);
        }
        put(&mut b, 0);
        put(&mut b, code.len() as u32);
        for &i in code {
            put(&mut b, i);
        }
        b
    }

    fn abc(op: u32, a: u32, b: u32, c: u32) -> u32 {
        op | (c << 6) | (b << 15) | (a << 24)
    }

    fn abx(op: u32, a: u32, bx: u32) -> u32 {
        op | (bx << 6) | (a << 24)
    }

    /// `A = {}`, then a chain of `depth` tables `{a = previous}` ending in global `G`; the innermost link points
    /// back at `A`'s table.
    fn deep_chain(depth: u32) -> Vec<u8> {
        let mut code = vec![abc(10, 0, 0, 1), abx(7, 0, 2)];
        for i in 0..depth {
            let (x, y) = if i % 2 == 0 { (1, 0) } else { (0, 1) };
            code.push(abc(10, x, 0, 1));
            code.push(abc(9, x, 250, y));
        }
        code.push(abx(7, depth % 2, 1));
        code.push(27 | (1 << 15));
        build(2, &[b"a", b"G", b"A"], &code)
    }

    #[test]
    fn deep_nesting_is_rendered_without_recursion_and_with_capped_indentation() {
        let chunk = lua::Chunk::parse(&deep_chain(5000)).unwrap();
        let ev = lua::evaluate(&chunk).unwrap();
        let tree = tree_text(&ev);
        assert!(
            tree.starts_with("A = t1 {}\nG = t2 {\n  a = t3 {\n"),
            "{}",
            &tree[..200]
        );
        assert!(tree.contains("(depth 5000) a = t1 (shared)\n"));
        let widest = tree.lines().map(str::len).max().unwrap_or(0);
        assert!(widest < 2 * MAX_INDENT_LEVELS + 40, "{widest}");
        let json = json_text(&ev);
        assert!(json.contains("{\"key\": \"a\", \"value\": {\"table\": 1}}"));
        let dump = lua::canonical_dump_evaluated(&ev);
        assert!(dump.ends_with(&format!("{}\n", "}".repeat(5000))));
    }

    #[test]
    fn global_names_are_escaped() {
        let code = [abc(10, 0, 0, 0), abx(7, 0, 0), 27 | (1 << 15)];
        let chunk = lua::Chunk::parse(&build(1, &[b"x\x01\x85\\"], &code)).unwrap();
        let ev = lua::evaluate(&chunk).unwrap();
        assert_eq!(tree_text(&ev), "x\\x01\\x85\\\\ = t1 {}\n");
    }

    #[test]
    fn tree_and_json() {
        let chunk = lua::Chunk::parse(&sample_chunk()).unwrap();
        let ev = lua::evaluate(&chunk).unwrap();
        let tree = tree_text(&ev);
        assert_eq!(
            tree,
            "T = t1 {\n  [1] = 1.5 (raw 6144)\n  [2] = \"a\\\"b\"\n}\nU = t1 (shared)\n"
        );
        let json = json_text(&ev);
        assert!(
            json.contains("{\"name\": \"T\", \"value\": {\"table\": 1}}"),
            "{json}"
        );
        assert!(
            json.contains("{\"key\": {\"raw\": 4096, \"fx\": \"1\"}, \"value\": {\"raw\": 6144, \"fx\": \"1.5\"}}"),
            "{json}"
        );
        assert!(json.contains("\"value\": \"a\\\"b\""), "{json}");
    }
}
