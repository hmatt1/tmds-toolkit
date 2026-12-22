//! Disassembler: one instruction per line, operands decoded, constants inlined.

use std::fmt::Write as _;

use super::chunk::{Constant, Proto};
use super::dump::{display_name_short, fx32_decimal, quote_display_short};
use super::opcode::{Format, Instruction, LFIELDS_PER_FLUSH, MAXSTACK, OpCode, fb2int};

/// [`disassemble_proto`] stops after this many bytes, with a truncation line. Every line is short (strings are
/// cut to their first [`super::dump::DISPLAY_PREFIX`] bytes), so the cap bounds memory as well.
pub const MAX_DISASM_BYTES: usize = 1 << 24;

/// A constant as the disassembler shows it: numbers as fx32 decimal with the raw value, strings quoted (Latin-1,
/// at most the first 120 bytes, then `… (N bytes)`).
pub fn constant_text(c: &Constant) -> String {
    match c {
        Constant::Nil => "nil".to_owned(),
        Constant::Number(n) => format!("{} (raw {n})", fx32_decimal(*n)),
        Constant::String(s) => quote_display_short(s),
    }
}

fn k(p: &Proto, i: u32) -> String {
    p.constants
        .get(i as usize)
        .map_or_else(|| format!("K{i}?"), constant_text)
}

fn rk(p: &Proto, x: u32) -> String {
    if x < MAXSTACK {
        format!("R{x}")
    } else {
        k(p, x - MAXSTACK)
    }
}

fn global_name(p: &Proto, i: u32) -> String {
    match p.constants.get(i as usize) {
        Some(Constant::String(s)) => display_name_short(s),
        _ => format!("K{i}?"),
    }
}

/// One line for instruction `pc` of `p` (without a trailing newline).
pub fn instruction_line(p: &Proto, pc: usize) -> String {
    let raw = p.code.get(pc).copied().unwrap_or(0);
    let i = Instruction(raw);
    let Some(op) = i.op() else {
        return format!("{pc:>6}  {raw:08X}  ??? (opcode {})", i.op_raw());
    };
    let (a, b, c, bx, sbx) = (i.a(), i.b(), i.c(), i.bx(), i.sbx());
    let target = |off: i64| pc as i64 + 1 + off;
    let operands = match op.mode().format {
        Format::ABC => format!("{a} {b} {c}"),
        Format::ABx => format!("{a} {bx}"),
        Format::AsBx => format!("{a} {sbx}"),
    };
    let comment = match op {
        OpCode::Move => format!("R{a} := R{b}"),
        OpCode::LoadK => format!("R{a} := {}", k(p, bx)),
        OpCode::LoadBool => {
            let v = match b {
                0 => "false".to_owned(),
                1 => "true".to_owned(),
                n => format!("boolean {n}"),
            };
            if c != 0 {
                format!("R{a} := {v}; skip to {}", pc + 2)
            } else {
                format!("R{a} := {v}")
            }
        }
        OpCode::LoadNil => format!("R{a}..R{b} := nil"),
        OpCode::GetUpval => format!("R{a} := U{b}"),
        OpCode::GetGlobal => format!("R{a} := {}", global_name(p, bx)),
        OpCode::GetTable => format!("R{a} := R{b}[{}]", rk(p, c)),
        OpCode::SetGlobal => format!("{} := R{a}", global_name(p, bx)),
        OpCode::SetUpval => format!("U{b} := R{a}"),
        OpCode::SetTable => format!("R{a}[{}] := {}", rk(p, b), rk(p, c)),
        OpCode::NewTable => match fb2int(b) {
            Some(n) => format!("R{a} := {{}} (array {n}, hash 2^{c})"),
            None => format!("R{a} := {{}} (array size overflows, hash 2^{c})"),
        },
        OpCode::SelfOp => format!("R{} := R{b}; R{a} := R{b}[{}]", a + 1, rk(p, c)),
        OpCode::Add => format!("R{a} := {} + {}", rk(p, b), rk(p, c)),
        OpCode::Sub => format!("R{a} := {} - {}", rk(p, b), rk(p, c)),
        OpCode::Mul => format!("R{a} := {} * {}", rk(p, b), rk(p, c)),
        OpCode::Div => format!("R{a} := {} / {}", rk(p, b), rk(p, c)),
        OpCode::Pow => format!("R{a} := {} ^ {}", rk(p, b), rk(p, c)),
        OpCode::Unm => format!("R{a} := -R{b}"),
        OpCode::Not => format!("R{a} := not R{b}"),
        OpCode::Concat => format!("R{a} := R{b} .. ... .. R{c}"),
        OpCode::Jmp => format!("to {}", target(i64::from(sbx))),
        OpCode::Eq | OpCode::Lt | OpCode::Le => {
            let sym = match op {
                OpCode::Eq => "==",
                OpCode::Lt => "<",
                _ => "<=",
            };
            format!("if ({} {sym} {}) ~= {a} then skip", rk(p, b), rk(p, c))
        }
        OpCode::Test => format!("if R{b} <=> {c} then R{a} := R{b} else skip"),
        OpCode::Call => format!("call R{a} (B={b} args+1, C={c} results+1)"),
        OpCode::TailCall => format!("return R{a}(...) (B={b})"),
        OpCode::Return => match b {
            0 => format!("return R{a}..top"),
            1 => "return".to_owned(),
            n => format!("return R{a}..R{}", a + n - 2),
        },
        OpCode::ForLoop => format!("for step R{a}; loop to {}", target(i64::from(sbx))),
        OpCode::TForLoop => format!("generic for R{a}, {} results", c + 1),
        OpCode::TForPrep => format!("generic for prep R{a}; to {}", target(i64::from(sbx))),
        OpCode::SetList => {
            let n = (bx & (LFIELDS_PER_FLUSH - 1)) + 1;
            let base = bx & !(LFIELDS_PER_FLUSH - 1);
            format!("R{a}[{}..{}] := R{}..R{}", base + 1, base + n, a + 1, a + n)
        }
        OpCode::SetListO => format!("R{a}[{}..] := R{}..top", (bx & !31) + 1, a + 1),
        OpCode::Close => format!("close upvalues >= R{a}"),
        OpCode::Closure => format!("R{a} := closure(F{bx})"),
    };
    format!("{pc:>6}  {:<10} {operands:<14} ; {comment}", op.name())
}

/// The two header lines of function `name` (without newlines).
pub fn header_lines(p: &Proto, name: &str) -> [String; 2] {
    let source = match &p.source {
        Some(s) => quote_display_short(s),
        None => "(inherited)".to_owned(),
    };
    [
        format!(
            "; function {name}: source {source}, line {}, {} upvalues, {} params, vararg {}, {} registers",
            p.line_defined, p.nups, p.num_params, p.is_vararg, p.max_stack_size
        ),
        format!(
            "; {} instructions, {} constants, {} functions, {} line info, {} locals, {} upvalue names",
            p.code.len(),
            p.constants.len(),
            p.protos.len(),
            p.line_info.len(),
            p.loc_vars.len(),
            p.upvalue_names.len()
        ),
    ]
}

/// Disassembles `p` and its nested functions (`main`, `main/0`, ...): per function a blank line (except before
/// the first), the [`header_lines`], then one [`instruction_line`] per instruction. Past [`MAX_DISASM_BYTES`] the
/// output ends with a line `; ... truncated ...` saying how many lines were left out.
pub fn disassemble_proto(p: &Proto) -> String {
    let mut out = String::new();
    let mut stack: Vec<(String, &Proto)> = vec![("main".to_owned(), p)];
    let mut first = true;
    let mut shown = 0usize;
    // Lines not written: `pending` of the current function's instructions, its nested functions (not on the stack
    // yet), and every function still on the stack with all its nested ones (3 header-ish lines each).
    let truncate = |out: &mut String,
                    pending: usize,
                    nested: &[Proto],
                    stack: &[(String, &Proto)],
                    shown| {
        let mut left = pending;
        let mut rest: Vec<&Proto> = stack.iter().map(|(_, q)| *q).collect();
        rest.extend(nested.iter());
        while let Some(q) = rest.pop() {
            left = left.saturating_add(q.code.len() + 3);
            rest.extend(q.protos.iter());
        }
        let _ = writeln!(
            out,
            "; ... truncated: the disassembly exceeds {MAX_DISASM_BYTES} bytes; {left} more lines \
             ({shown} instructions shown)"
        );
    };
    while let Some((name, p)) = stack.pop() {
        // Also checked per function, so functions without instructions (possible in a hand-built Proto) can't
        // bypass the cap.
        if out.len() > MAX_DISASM_BYTES {
            truncate(&mut out, p.code.len() + 3, &p.protos, &stack, shown);
            return out;
        }
        if !first {
            out.push('\n');
        }
        first = false;
        for line in header_lines(p, &name) {
            out.push_str(&line);
            out.push('\n');
        }
        for pc in 0..p.code.len() {
            if out.len() > MAX_DISASM_BYTES {
                truncate(&mut out, p.code.len() - pc, &p.protos, &stack, shown);
                return out;
            }
            out.push_str(&instruction_line(p, pc));
            out.push('\n');
            shown += 1;
        }
        for (i, c) in p.protos.iter().enumerate().rev() {
            stack.push((format!("{name}/{i}"), c));
        }
    }
    out
}
