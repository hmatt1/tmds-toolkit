//! Lua chunk viewer (`.luac`, `.dcsc`): the evaluated globals as a collapsible value tree in the game's
//! `lua_next` order, and the disassembly. Spec: `docs/formats/lua-chunk.md`.
//!
//! The value graph can share tables (the puzzle layouts put one piece table into several folders). Each table is
//! expandable at one place only, its **home**: where the canonical walk first reaches it (globals by name, depth
//! first, `lua_next` order), which is also where its `t<id>` number comes from. Every other reference is a link
//! that opens the path to the home and scrolls to it, so nothing is expanded twice and a cycle (none occur, but
//! the model allows them) cannot recurse.
//!
//! Cost: the tree is a flat list of rows (depth for indentation), rebuilt without recursion only when the
//! expansion changes, and drawn with `ScrollArea::show_rows`, so a frame draws the visible rows only. Labels and
//! entry counts are computed once. The disassembly keeps the parsed functions and formats only the visible lines.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use eframe::egui;
use tmds_core::lua::{self, Chunk, Evaluated, Proto, TableId, Value};

use super::{Viewer, extension};

/// Indentation stops growing at this depth (deeper rows show their depth as a number).
const MAX_INDENT_LEVELS: usize = 40;
/// Pixels per indentation level.
const INDENT_PX: f32 = 14.0;

pub fn matches(path: &str, bytes: &[u8]) -> bool {
    matches!(extension(path).as_str(), "luac" | "dcsc") || bytes.starts_with(b"\x1bLua")
}

pub fn open(_path: &str, bytes: &[u8]) -> super::Tabs {
    let model = Rc::new(Model::build(bytes));
    vec![
        Box::new(ValuesView::new(Rc::clone(&model))),
        Box::new(DisassemblyView { model }),
    ]
}

/// Where a table is expanded: under a global (by its position in name order) or under a table entry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Global(usize),
    Entry(TableId, Value),
}

/// One function of the disassembly, its nested functions moved out (they follow it in `Model::functions`).
struct Function {
    /// The header lines (with the function's name, `main/0/1`), made before the nested functions were moved out (they count them).
    header: [String; 2],
    proto: Proto,
    /// The function's first disassembly row.
    first_row: usize,
}

struct Model {
    error: Option<String>,
    ev: Option<Evaluated>,
    summary: String,
    /// Global names for display (control bytes escaped, long names cut), in the evaluator's name order.
    global_names: Vec<String>,
    /// `t<n>` numbers, as in the canonical dump.
    number: HashMap<TableId, usize>,
    home: HashMap<TableId, Place>,
    /// References to each table (from globals and table values).
    refs: HashMap<TableId, usize>,
    /// Entries per reachable table.
    entry_count: HashMap<TableId, usize>,
    /// The functions in disassembly order (`main`, `main/0`, `main/0/0`, ...).
    functions: Vec<Function>,
    disasm_rows: usize,
}

impl Model {
    fn build(bytes: &[u8]) -> Model {
        let mut m = Model {
            error: None,
            ev: None,
            summary: String::new(),
            global_names: Vec::new(),
            number: HashMap::new(),
            home: HashMap::new(),
            refs: HashMap::new(),
            entry_count: HashMap::new(),
            functions: Vec::new(),
            disasm_rows: 0,
        };
        let chunk = match Chunk::parse(bytes) {
            Ok(c) => c,
            Err(e) => {
                m.error = Some(format!("Not a valid chunk: {e}"));
                return m;
            }
        };
        let (code_len, const_len) = (chunk.main.code.len(), chunk.main.constants.len());
        let evaluated = lua::evaluate(&chunk);
        m.set_functions(chunk);
        let ev = match evaluated {
            Ok(ev) => ev,
            Err(e) => {
                m.error = Some(format!(
                    "Not evaluated: {e}. The Disassembly tab still shows the code."
                ));
                return m;
            }
        };
        // Homes and numbers: the canonical first-reach walk (iterative).
        m.global_names = ev
            .globals()
            .map(|(n, _)| lua::display_name_short(n))
            .collect();
        let globals: Vec<Value> = ev.globals().map(|(_, v)| v).collect();
        for (i, &v) in globals.iter().enumerate() {
            let mut stack = vec![(v, Place::Global(i))];
            while let Some((v, place)) = stack.pop() {
                let Value::Table(t) = v else { continue };
                *m.refs.entry(t).or_default() += 1;
                if m.number.contains_key(&t) {
                    continue;
                }
                m.number.insert(t, m.number.len() + 1);
                m.home.insert(t, place);
                let entries: Vec<(Value, Value)> = ev.entries(t).collect();
                m.entry_count.insert(t, entries.len());
                for (k, v) in entries.into_iter().rev() {
                    stack.push((v, Place::Entry(t, k)));
                }
            }
        }
        let shared = m.refs.values().filter(|&&n| n > 1).count();
        m.summary = format!(
            "{} globals, {} tables ({} reachable, {} shared), {} instructions, {} constants",
            ev.global_count(),
            ev.tables().len(),
            m.number.len(),
            shared,
            code_len,
            const_len
        );
        m.ev = Some(ev);
        m
    }

    /// Flattens the prototypes in `Chunk::disassemble` order (pre-order, without recursion) and numbers rows:
    /// per function a blank row (except the first), two header rows and one row per instruction.
    fn set_functions(&mut self, chunk: Chunk) {
        let mut stack = vec![("main".to_owned(), chunk.main)];
        let mut row = 0usize;
        while let Some((name, mut proto)) = stack.pop() {
            let header = lua::header_lines(&proto, &name);
            let children = std::mem::take(&mut proto.protos);
            for (i, c) in children.into_iter().enumerate().rev() {
                stack.push((format!("{name}/{i}"), c));
            }
            if !self.functions.is_empty() {
                row += 1;
            }
            let first_row = row;
            row += 2 + proto.code.len();
            self.functions.push(Function {
                header,
                proto,
                first_row,
            });
        }
        self.disasm_rows = row;
    }

    /// Disassembly row `row` (the same text as line `row` of `Chunk::disassemble`, when that is not truncated).
    fn disasm_line(&self, row: usize) -> String {
        let j = self
            .functions
            .partition_point(|f| f.first_row <= row)
            .saturating_sub(1);
        let Some(f) = self.functions.get(j) else {
            return String::new();
        };
        let Some(mut local) = row.checked_sub(f.first_row) else {
            // The blank row before function j + 1 belongs to no function's range here.
            return String::new();
        };
        if let Some(line) = f.header.get(local) {
            return line.clone();
        }
        local -= 2;
        if local < f.proto.code.len() {
            lua::instruction_line(&f.proto, local)
        } else {
            String::new()
        }
    }
}

/// `[k]` for whole numbers (the Lua index), bare identifiers, quoted other strings (long strings cut).
fn key_label(ev: &Evaluated, key: Value) -> String {
    match key {
        Value::String(s) => {
            let b = ev.str(s);
            let ident = b.first().is_some_and(|c| !c.is_ascii_digit())
                && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
            if ident {
                lua::display_name_short(b)
            } else {
                format!("[{}]", lua::quote_display_short(b))
            }
        }
        Value::Number(n) if n & 0xFFF == 0 => format!("[{}]", n >> 12),
        Value::Number(n) => format!("[{}]", lua::fx32_decimal(n)),
        Value::Boolean(b) => format!("[{b}]"),
        Value::Nil => "[nil]".to_owned(),
        Value::Table(t) => format!("[table #{}]", t.0),
    }
}

/// The hover text of a number key; the game's 0-based helper index only for whole keys ≥ 1.
fn key_hover(key: Value) -> Option<String> {
    match key {
        Value::Number(n) if n & 0xFFF == 0 && (n >> 12) >= 1 => Some(format!(
            "number key, raw {n} (fx32 {}); the game's 0-based helper index is {}",
            lua::fx32_decimal(n),
            (n >> 12) - 1
        )),
        Value::Number(n) => Some(format!(
            "number key, raw {n} (fx32 {})",
            lua::fx32_decimal(n)
        )),
        _ => None,
    }
}

enum RowKind {
    /// A table at its home: expandable.
    Home {
        table: TableId,
        text: String,
        expanded: bool,
    },
    /// Another reference to a table: a link to its home.
    Link {
        table: TableId,
        text: String,
    },
    Scalar {
        text: String,
        raw: Option<String>,
    },
}

struct Row {
    depth: usize,
    /// `name =` or `[key] =`.
    label: String,
    key: Option<Value>,
    kind: RowKind,
}

struct ValuesView {
    model: Rc<Model>,
    expanded: HashSet<TableId>,
    rows: Vec<Row>,
    /// The rows must be rebuilt (first draw, or the expansion changed).
    dirty: bool,
    /// After the next rebuild, scroll to this table's home row.
    scroll_to: Option<TableId>,
    /// Scroll to this row on the next draw.
    pending_row: Option<usize>,
    highlight: Option<TableId>,
}

impl ValuesView {
    fn new(model: Rc<Model>) -> ValuesView {
        ValuesView {
            model,
            expanded: HashSet::new(),
            rows: Vec::new(),
            dirty: true,
            scroll_to: None,
            pending_row: None,
            highlight: None,
        }
    }

    /// Opens `t` and every table on the path to its home, and scrolls there.
    fn reveal(&mut self, t: TableId) {
        let mut cur = Some(t);
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > self.model.home.len() + 1 {
                break;
            }
            self.expanded.insert(c);
            cur = match self.model.home.get(&c) {
                Some(Place::Entry(parent, _)) => Some(*parent),
                _ => None,
            };
        }
        self.scroll_to = Some(t);
        self.highlight = Some(t);
        self.dirty = true;
    }

    fn toggle(&mut self, t: TableId) {
        if !self.expanded.remove(&t) {
            self.expanded.insert(t);
        }
        self.highlight = None;
        self.dirty = true;
    }

    /// Rebuilds the flat row list from the expansion state, depth first, with an explicit stack.
    fn rebuild(&mut self) {
        self.dirty = false;
        self.rows.clear();
        let m = Rc::clone(&self.model);
        let Some(ev) = &m.ev else { return };
        let mut stack: Vec<(usize, Place, Value)> = ev
            .globals()
            .enumerate()
            .map(|(i, (_, v))| (0, Place::Global(i), v))
            .collect();
        stack.reverse();
        while let Some((depth, place, v)) = stack.pop() {
            let (label, key) = match place {
                Place::Global(i) => (m.global_names.get(i).cloned().unwrap_or_default(), None),
                Place::Entry(_, k) => (key_label(ev, k), Some(k)),
            };
            let kind = match v {
                Value::Table(t) => {
                    let n = m.number.get(&t).copied().unwrap_or(0);
                    if m.home.get(&t) == Some(&place) {
                        let expanded = self.expanded.contains(&t);
                        let len = m.entry_count.get(&t).copied().unwrap_or(0);
                        let shared = m.refs.get(&t).copied().unwrap_or(0) > 1;
                        let text = format!(
                            "t{n}  {{{len} entries}}{}",
                            if shared { "  shared" } else { "" }
                        );
                        if expanded {
                            let entries: Vec<(Value, Value)> = ev.entries(t).collect();
                            for (k, v) in entries.into_iter().rev() {
                                stack.push((depth + 1, Place::Entry(t, k), v));
                            }
                        }
                        RowKind::Home {
                            table: t,
                            text,
                            expanded,
                        }
                    } else {
                        RowKind::Link {
                            table: t,
                            text: format!("t{n} (shared)"),
                        }
                    }
                }
                Value::Number(n) => RowKind::Scalar {
                    text: lua::fx32_decimal(n),
                    raw: Some(format!("raw {n}")),
                },
                Value::String(s) => RowKind::Scalar {
                    text: lua::quote_display_short(ev.str(s)),
                    raw: None,
                },
                Value::Boolean(b) => RowKind::Scalar {
                    text: b.to_string(),
                    raw: None,
                },
                Value::Nil => RowKind::Scalar {
                    text: "nil".to_owned(),
                    raw: None,
                },
            };
            self.rows.push(Row {
                depth,
                label,
                key,
                kind,
            });
        }
        if let Some(t) = self.scroll_to.take() {
            self.pending_row = self
                .rows
                .iter()
                .position(|r| matches!(r.kind, RowKind::Home { table, .. } if table == t));
        }
    }
}

/// What a click in a row asks for.
enum Action {
    Toggle(TableId),
    Reveal(TableId),
}

fn draw_row(
    ui: &mut egui::Ui,
    row: &Row,
    row_height: f32,
    highlight: Option<TableId>,
) -> Option<Action> {
    let mut action = None;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), row_height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(row.depth.min(MAX_INDENT_LEVELS) as f32 * INDENT_PX);
            if row.depth > MAX_INDENT_LEVELS {
                ui.weak(format!("(depth {})", row.depth));
            }
            let hover = row.key.and_then(key_hover);
            match &row.kind {
                RowKind::Home {
                    table,
                    text,
                    expanded,
                } => {
                    let sign = if *expanded { "[-]" } else { "[+]" };
                    let mut rt =
                        egui::RichText::new(format!("{sign} {} = {text}", row.label)).monospace();
                    if highlight == Some(*table) {
                        rt = rt.background_color(ui.visuals().selection.bg_fill);
                    }
                    let mut r = ui.add(egui::Label::new(rt).sense(egui::Sense::click()));
                    if let Some(h) = hover {
                        r = r.on_hover_text(h);
                    }
                    if r.clicked() {
                        action = Some(Action::Toggle(*table));
                    }
                }
                RowKind::Link { table, text } => {
                    let r = ui.monospace(format!("    {} =", row.label));
                    if let Some(h) = hover {
                        r.on_hover_text(h);
                    }
                    if ui
                        .link(text.as_str())
                        .on_hover_text("Shared table: open it where it is first reached")
                        .clicked()
                    {
                        action = Some(Action::Reveal(*table));
                    }
                }
                RowKind::Scalar { text, raw } => {
                    let r = ui.monospace(format!("    {} =", row.label));
                    if let Some(h) = hover {
                        r.on_hover_text(h);
                    }
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).monospace()).selectable(true),
                    );
                    if let Some(raw) = raw {
                        ui.weak(raw.as_str());
                    }
                }
            }
        },
    );
    action
}

impl Viewer for ValuesView {
    fn title(&self) -> &str {
        "Lua values"
    }

    fn ui(&mut self, ui: &mut egui::Ui, _bytes: &[u8]) {
        if let Some(err) = &self.model.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
            return;
        }
        if self.model.ev.is_none() {
            return;
        }
        if self.dirty {
            self.rebuild();
        }
        ui.label(&self.model.summary).on_hover_text(
            "Tables are listed in the game's lua_next order; click [+] to open one. Numbers are fx32: \
             decimal, then the raw value.",
        );
        ui.separator();
        let row_height = ui.spacing().interact_size.y;
        let mut area = egui::ScrollArea::both()
            .id_salt("lua_values")
            .auto_shrink([false, false]);
        if let Some(idx) = self.pending_row.take() {
            let step = row_height + ui.spacing().item_spacing.y;
            let offset = idx as f32 * step - ui.available_height() / 3.0;
            area = area.vertical_scroll_offset(offset.max(0.0));
        }
        let highlight = self.highlight;
        let rows = &self.rows;
        let action = area
            .show_rows(ui, row_height, rows.len(), |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let mut action = None;
                for row in rows.get(range).unwrap_or(&[]) {
                    if let Some(a) = draw_row(ui, row, row_height, highlight) {
                        action = Some(a);
                    }
                }
                action
            })
            .inner;
        // The rows drawn this frame are the old ones; ask for another frame so the change shows even when nothing
        // else is repainting (no animation, no pointer movement).
        match action {
            Some(Action::Toggle(t)) => {
                self.toggle(t);
                ui.ctx().request_repaint();
            }
            Some(Action::Reveal(t)) => {
                self.reveal(t);
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }
}

struct DisassemblyView {
    model: Rc<Model>,
}

impl Viewer for DisassemblyView {
    fn title(&self) -> &str {
        "Disassembly"
    }

    fn ui(&mut self, ui: &mut egui::Ui, _bytes: &[u8]) {
        let m = &self.model;
        if m.disasm_rows == 0 {
            let msg = m.error.as_deref().unwrap_or("No code.");
            ui.colored_label(ui.visuals().error_fg_color, msg);
            return;
        }
        let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
        egui::ScrollArea::both()
            .id_salt("lua_disasm")
            .auto_shrink([false, false])
            .show_rows(ui, row_height, m.disasm_rows, |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for row in range {
                    ui.monospace(m.disasm_line(row));
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    /// A stripped main function with string constants `strs`, then number constants `nums`, and `code`.
    fn build(max_stack: u8, strs: &[&[u8]], nums: &[i32], code: &[u32]) -> Vec<u8> {
        let mut b = lua::HEADER.to_vec();
        put(&mut b, 0);
        put(&mut b, 0);
        b.extend_from_slice(&[0, 0, 0, max_stack]);
        for _ in 0..3 {
            put(&mut b, 0);
        }
        put(&mut b, (strs.len() + nums.len()) as u32);
        for s in strs {
            b.push(4);
            put(&mut b, s.len() as u32 + 1);
            b.extend_from_slice(s);
            b.push(0);
        }
        for &n in nums {
            b.push(3);
            put(&mut b, n as u32);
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

    const RETURN: u32 = 27 | (1 << 15);

    /// `A = { 1.0 }; B = A` built by hand (no ROM bytes).
    fn chunk() -> Vec<u8> {
        let code = [
            abc(10, 0, 1, 0), // NEWTABLE 0 1 0
            abx(1, 1, 2),     // LOADK 1 K2
            abx(31, 0, 0),    // SETLIST 0 0
            abx(7, 0, 0),     // SETGLOBAL 0 "A"
            abx(7, 0, 1),     // SETGLOBAL 0 "B"
            RETURN,
        ];
        build(2, &[b"A", b"B"], &[0x1000], &code)
    }

    /// Global `A` holds a chain of `depth` tables `{a = inner}`; the innermost holds `{}` (the target), which
    /// global `Z` also holds: the target's home is at the bottom of the chain, `Z` is a link to it.
    fn deep_chain(depth: u32) -> Vec<u8> {
        // R0 = target; Z = R0; then alternate R1/R0 = {a = previous}; A = last.
        let mut code = vec![abc(10, 0, 0, 0), abx(7, 0, 2)];
        for i in 0..depth {
            let (x, y) = if i % 2 == 0 { (1, 0) } else { (0, 1) };
            code.push(abc(10, x, 0, 1));
            code.push(abc(9, x, 250, y));
        }
        code.push(abx(7, depth % 2, 1));
        code.push(RETURN);
        build(2, &[b"a", b"A", b"Z"], &[], &code)
    }

    #[test]
    fn model_finds_homes_and_sharing() {
        let m = Model::build(&chunk());
        assert!(m.error.is_none(), "{:?}", m.error);
        assert_eq!(m.number.len(), 1);
        let (&t, _) = m.number.iter().next().unwrap();
        assert_eq!(m.home.get(&t), Some(&Place::Global(0)));
        assert_eq!(m.refs.get(&t), Some(&2));
        assert_eq!(m.entry_count.get(&t), Some(&1));
        assert_eq!(m.disasm_rows, 2 + 6);
        let mut v = ValuesView::new(Rc::new(m));
        v.rebuild();
        assert_eq!(v.rows.len(), 2);
        assert!(matches!(
            v.rows[0].kind,
            RowKind::Home {
                expanded: false,
                ..
            }
        ));
        assert!(matches!(v.rows[1].kind, RowKind::Link { .. }));
        v.toggle(t);
        v.rebuild();
        assert_eq!(v.rows.len(), 3);
        assert_eq!(v.rows[1].depth, 1);
        assert_eq!(v.rows[1].label, "[1]");
    }

    #[test]
    fn deep_chain_expands_iteratively_and_reveals_a_deep_home() {
        let depth = 3000;
        let m = Rc::new(Model::build(&deep_chain(depth)));
        assert!(m.error.is_none(), "{:?}", m.error);
        let mut v = ValuesView::new(Rc::clone(&m));
        v.rebuild();
        // A (collapsed) and the link Z.
        assert_eq!(v.rows.len(), 2);
        let RowKind::Link { table: target, .. } = v.rows[1].kind else {
            panic!("Z is not a link");
        };
        // Following the link opens the whole chain down to the target's home.
        v.reveal(target);
        v.rebuild();
        assert_eq!(v.rows.len(), depth as usize + 2);
        let idx = v.pending_row.expect("scroll target");
        assert_eq!(idx, depth as usize);
        assert_eq!(v.rows[idx].depth, depth as usize);
        assert!(matches!(v.rows[idx].kind, RowKind::Home { table, .. } if table == target));
        // Expanding every table at once is also fine.
        v.expanded.extend(m.home.keys().copied());
        v.rebuild();
        assert_eq!(v.rows.len(), depth as usize + 2);
    }

    #[test]
    fn disassembly_rows_match_the_text_including_nested_functions() {
        let leaf = |source: Option<&[u8]>| Proto {
            source: source.map(<[u8]>::to_vec),
            line_defined: 0,
            nups: 0,
            num_params: 0,
            is_vararg: 0,
            max_stack_size: 1,
            line_info: vec![],
            loc_vars: vec![],
            upvalue_names: vec![],
            constants: vec![lua::Constant::String(vec![b'x'; 300])],
            protos: vec![],
            code: vec![abx(1, 0, 0), RETURN],
        };
        let mut child = leaf(None);
        child.protos = vec![leaf(None), leaf(None)];
        let mut main = leaf(Some(b"=(test)"));
        main.protos = vec![child, leaf(None)];
        let bytes = Chunk { main }.to_bytes();
        let chunk = Chunk::parse(&bytes).unwrap();
        let text = chunk.disassemble();
        let m = Model::build(&bytes);
        let names: Vec<&str> = m
            .functions
            .iter()
            .map(|f| f.header[0].split(':').next().unwrap_or(""))
            .collect();
        assert_eq!(
            names,
            [
                "; function main",
                "; function main/0",
                "; function main/0/0",
                "; function main/0/1",
                "; function main/1"
            ]
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(m.disasm_rows, lines.len());
        for (row, line) in lines.iter().enumerate() {
            assert_eq!(m.disasm_line(row), *line, "row {row}");
        }
        // The 300-byte string constant is cut.
        assert!(text.contains("… (300 bytes)"), "{text}");
    }

    #[test]
    fn key_hover_gives_the_helper_index_only_for_whole_keys_from_1() {
        assert!(
            key_hover(Value::Number(0x1000))
                .unwrap()
                .contains("index is 0")
        );
        assert!(!key_hover(Value::Number(0)).unwrap().contains("index"));
        assert!(!key_hover(Value::Number(-0x1000)).unwrap().contains("index"));
        assert!(!key_hover(Value::Number(0x1800)).unwrap().contains("index"));
    }

    #[test]
    fn bad_bytes_give_an_error_not_a_panic() {
        let m = Model::build(b"\x1bLua junk");
        assert!(m.error.is_some());
        let mut c = chunk();
        c[30] ^= 0xFF;
        let _ = Model::build(&c);
    }
}
