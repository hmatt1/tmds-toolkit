//! Compiled chunks: undump (`lundump.c`), dump (`ldump.c`) and the code check (`luaG_checkcode`). Spec §2.

use super::LuaError;
use super::opcode::{Format, Instruction, LFIELDS_PER_FLUSH, MAXSTACK, OpCode};

/// The only header the decoder accepts (spec §2.2): signature, version 5.0, little-endian, `int`/`size_t`/
/// `Instruction` 4 bytes, field widths 6/8/9/9, `lua_Number` 4 bytes, test number 31 415 926.
pub const HEADER: [u8; 18] = [
    0x1B, 0x4C, 0x75, 0x61, 0x50, 0x01, 4, 4, 4, 6, 8, 9, 9, 4, 0x76, 0x5E, 0xDF, 0x01,
];

/// Prototypes may nest at most this deep (the game has no limit but the C stack; the ROM's maximum is 0).
pub const MAX_PROTO_DEPTH: usize = 64;

/// A constant (`LoadConstants`, `lundump.c:155-180`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Constant {
    /// Tag 0.
    Nil,
    /// Tag 3: the fx32 raw value.
    Number(i32),
    /// Tag 4: the bytes without the trailing NUL.
    String(Vec<u8>),
}

/// A local variable's debug record (`LoadLocals`, `lundump.c:119-131`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocVar {
    pub name: Vec<u8>,
    pub start_pc: i32,
    pub end_pc: i32,
}

/// One function prototype (`LoadFunction`, `lundump.c:187-205`), fields in file order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proto {
    /// `None` = a NULL string in the file (inherits the parent's source). Bytes without the NUL.
    pub source: Option<Vec<u8>>,
    pub line_defined: i32,
    pub nups: u8,
    pub num_params: u8,
    pub is_vararg: u8,
    pub max_stack_size: u8,
    /// Raw line numbers (any sign: read with `LoadVector`, not `LoadInt`).
    pub line_info: Vec<i32>,
    pub loc_vars: Vec<LocVar>,
    pub upvalue_names: Vec<Vec<u8>>,
    pub constants: Vec<Constant>,
    pub protos: Vec<Proto>,
    pub code: Vec<u32>,
}

/// A compiled chunk: the fixed header and the main function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub main: Proto,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], LuaError> {
        let s = crate::bytes::slice(self.data, self.pos, n).ok_or(LuaError::UnexpectedEof {
            offset: self.pos,
            what,
        })?;
        self.pos += n;
        Ok(s)
    }

    fn byte(&mut self, what: &'static str) -> Result<u8, LuaError> {
        Ok(self.take(1, what)?.first().copied().unwrap_or(0))
    }

    fn u32(&mut self, what: &'static str) -> Result<u32, LuaError> {
        let at = self.pos;
        crate::bytes::u32_at(self.data, at)
            .inspect(|_| self.pos += 4)
            .ok_or(LuaError::UnexpectedEof { offset: at, what })
    }

    fn i32_raw(&mut self, what: &'static str) -> Result<i32, LuaError> {
        Ok(self.u32(what)? as i32)
    }

    /// `LoadInt`: negative → `"bad integer"` (`lundump.c:76-82`).
    fn int(&mut self, what: &'static str) -> Result<i32, LuaError> {
        let offset = self.pos;
        let v = self.i32_raw(what)?;
        if v < 0 {
            return Err(LuaError::BadInteger {
                offset,
                value: v,
                what,
            });
        }
        Ok(v)
    }

    /// A `LoadInt` count, bounded by the bytes left: every item takes at least `min_item` bytes.
    fn count(&mut self, what: &'static str, min_item: usize) -> Result<usize, LuaError> {
        let offset = self.pos;
        let n = self.int(what)?;
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        if n.saturating_mul(min_item.max(1)) > self.left() {
            return Err(LuaError::CountTooLarge {
                offset,
                what,
                count: n,
                left: self.left(),
            });
        }
        Ok(n)
    }

    /// `LoadString` (`lundump.c:98-109`): size 0 = NULL. The decoder also requires the trailing NUL (§2.8).
    fn string(&mut self, what: &'static str) -> Result<Option<Vec<u8>>, LuaError> {
        let offset = self.pos;
        let size = crate::bytes::usize_from(self.u32(what)?);
        if size == 0 {
            return Ok(None);
        }
        if size > self.left() {
            return Err(LuaError::CountTooLarge {
                offset,
                what,
                count: size,
                left: self.left(),
            });
        }
        let bytes = self.take(size, what)?;
        match bytes.split_last() {
            Some((0, body)) => Ok(Some(body.to_vec())),
            _ => Err(LuaError::StringNotTerminated { offset, what }),
        }
    }

    fn non_null_string(&mut self, what: &'static str) -> Result<Vec<u8>, LuaError> {
        let offset = self.pos;
        self.string(what)?
            .ok_or(LuaError::NullString { offset, what })
    }
}

impl Chunk {
    /// Undumps a chunk with every check of spec §2.8 (stricter than the game). Every byte must belong to the
    /// header or the main function.
    pub fn parse(data: &[u8]) -> Result<Chunk, LuaError> {
        let mut r = Reader { data, pos: 0 };
        let header = r.take(HEADER.len(), "header")?;
        if let Some(i) = header.iter().zip(HEADER.iter()).position(|(a, b)| a != b) {
            return Err(LuaError::BadHeader {
                offset: i,
                found: header.get(i).copied().unwrap_or(0),
                expected: HEADER.get(i).copied().unwrap_or(0),
            });
        }
        let mut path = Vec::new();
        let main = load_function(&mut r, &mut path)?;
        if r.left() != 0 {
            return Err(LuaError::TrailingBytes {
                offset: r.pos,
                count: r.left(),
            });
        }
        Ok(Chunk { main })
    }

    /// Dumps the chunk (`ldump.c`): `Chunk::parse(x)?.to_bytes() == x` for every accepted `x`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        out.extend_from_slice(&HEADER);
        dump_function(&mut out, &self.main);
        out
    }

    /// Re-runs the structural checks [`Chunk::parse`] applies (useful after editing the model).
    pub fn validate(&self) -> Result<(), LuaError> {
        fn walk(p: &Proto, path: &mut Vec<usize>) -> Result<(), LuaError> {
            if path.len() > MAX_PROTO_DEPTH {
                return Err(LuaError::TooDeep {
                    limit: MAX_PROTO_DEPTH,
                });
            }
            if !p.upvalue_names.is_empty() && p.upvalue_names.len() != usize::from(p.nups) {
                return Err(LuaError::BadUpvalueCount {
                    count: p.upvalue_names.len(),
                    nups: p.nups,
                });
            }
            let negative = |v: i32, what: &'static str| {
                if v < 0 {
                    Err(LuaError::BadInteger {
                        offset: 0,
                        value: v,
                        what,
                    })
                } else {
                    Ok(())
                }
            };
            negative(p.line_defined, "lineDefined")?;
            for l in &p.loc_vars {
                negative(l.start_pc, "local startpc")?;
                negative(l.end_pc, "local endpc")?;
            }
            for (i, c) in p.protos.iter().enumerate() {
                path.push(i);
                walk(c, path)?;
                path.pop();
            }
            check_code(p, path)
        }
        walk(&self.main, &mut Vec::new())
    }
}

fn load_function(r: &mut Reader<'_>, path: &mut Vec<usize>) -> Result<Proto, LuaError> {
    if path.len() > MAX_PROTO_DEPTH {
        return Err(LuaError::TooDeep {
            limit: MAX_PROTO_DEPTH,
        });
    }
    let source = r.string("source")?;
    let line_defined = r.int("lineDefined")?;
    let nups = r.byte("nups")?;
    let num_params = r.byte("numparams")?;
    let is_vararg = r.byte("is_vararg")?;
    let max_stack_size = r.byte("maxstacksize")?;

    let n = r.count("line info count", 4)?;
    let mut line_info = Vec::with_capacity(n);
    for _ in 0..n {
        line_info.push(r.i32_raw("line info")?);
    }

    let n = r.count("local variable count", 12)?;
    let mut loc_vars = Vec::with_capacity(n);
    for _ in 0..n {
        let name = r.non_null_string("local variable name")?;
        let start_pc = r.int("local startpc")?;
        let end_pc = r.int("local endpc")?;
        loc_vars.push(LocVar {
            name,
            start_pc,
            end_pc,
        });
    }

    let n = r.count("upvalue name count", 4)?;
    if n != 0 && n != usize::from(nups) {
        return Err(LuaError::BadUpvalueCount { count: n, nups });
    }
    let mut upvalue_names = Vec::with_capacity(n);
    for _ in 0..n {
        upvalue_names.push(r.non_null_string("upvalue name")?);
    }

    let n = r.count("constant count", 1)?;
    let mut constants = Vec::with_capacity(n);
    for _ in 0..n {
        let offset = r.pos;
        let tag = r.byte("constant type")?;
        constants.push(match tag {
            0 => Constant::Nil,
            3 => Constant::Number(r.i32_raw("number constant")?),
            4 => Constant::String(r.non_null_string("string constant")?),
            _ => return Err(LuaError::BadConstantType { offset, tag }),
        });
    }

    // A prototype takes at least 40 bytes (eight 4-byte counts/sizes, four bytes, one instruction).
    let n = r.count("prototype count", 40)?;
    let mut protos = Vec::with_capacity(n);
    for i in 0..n {
        path.push(i);
        protos.push(load_function(r, path)?);
        path.pop();
    }

    let n = r.count("instruction count", 4)?;
    let mut code = Vec::with_capacity(n);
    for _ in 0..n {
        code.push(r.u32("instruction")?);
    }

    let p = Proto {
        source,
        line_defined,
        nups,
        num_params,
        is_vararg,
        max_stack_size,
        line_info,
        loc_vars,
        upvalue_names,
        constants,
        protos,
        code,
    };
    check_code(&p, path)?;
    Ok(p)
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_len(out: &mut Vec<u8>, n: usize) {
    put_u32(out, u32::try_from(n).unwrap_or(u32::MAX));
}

fn put_string(out: &mut Vec<u8>, s: Option<&[u8]>) {
    match s {
        None => put_u32(out, 0),
        Some(b) => {
            put_len(out, b.len() + 1);
            out.extend_from_slice(b);
            out.push(0);
        }
    }
}

/// `DumpFunction` without recursion: a prototype's nested functions sit between its constants and its code, so
/// each prototype is written in two parts (no depth limit: a hand-built model may nest arbitrarily deep).
fn dump_function(out: &mut Vec<u8>, main: &Proto) {
    enum Part<'a> {
        Head(&'a Proto),
        Code(&'a Proto),
    }
    let mut stack = vec![Part::Head(main)];
    while let Some(part) = stack.pop() {
        match part {
            Part::Head(p) => {
                dump_head(out, p);
                stack.push(Part::Code(p));
                for c in p.protos.iter().rev() {
                    stack.push(Part::Head(c));
                }
            }
            Part::Code(p) => {
                put_len(out, p.code.len());
                for &i in &p.code {
                    put_u32(out, i);
                }
            }
        }
    }
}

/// Everything of a prototype up to and including its prototype count.
fn dump_head(out: &mut Vec<u8>, p: &Proto) {
    put_string(out, p.source.as_deref());
    put_u32(out, p.line_defined as u32);
    out.extend_from_slice(&[p.nups, p.num_params, p.is_vararg, p.max_stack_size]);
    put_len(out, p.line_info.len());
    for &l in &p.line_info {
        put_u32(out, l as u32);
    }
    put_len(out, p.loc_vars.len());
    for l in &p.loc_vars {
        put_string(out, Some(&l.name));
        put_u32(out, l.start_pc as u32);
        put_u32(out, l.end_pc as u32);
    }
    put_len(out, p.upvalue_names.len());
    for u in &p.upvalue_names {
        put_string(out, Some(u));
    }
    put_len(out, p.constants.len());
    for c in &p.constants {
        match c {
            Constant::Nil => out.push(0),
            Constant::Number(n) => {
                out.push(3);
                put_u32(out, *n as u32);
            }
            Constant::String(s) => {
                out.push(4);
                put_string(out, Some(s));
            }
        }
    }
    put_len(out, p.protos.len());
}

fn path_name(path: &[usize]) -> String {
    let mut s = String::from("main");
    for i in path {
        s.push('/');
        s.push_str(&i.to_string());
    }
    s
}

/// `luaG_checkcode` (`ldebug.c:438-440` → `luaG_symbexec` `:304-429`), spec §2.6, plus the decoder's stricter
/// rules: `op < 35` and CONCAT's `C < maxstacksize`.
pub(crate) fn check_code(p: &Proto, path: &[usize]) -> Result<(), LuaError> {
    let bad = |pc: Option<usize>, reason: String| LuaError::BadCode {
        function: path_name(path),
        pc,
        reason,
    };
    let maxstack = u32::from(p.max_stack_size);
    let sizecode = p.code.len();
    let sizek = p.constants.len();
    // precheck (`:275-281`).
    if maxstack > MAXSTACK {
        return Err(bad(None, format!("maxstacksize {maxstack} > {MAXSTACK}")));
    }
    if !p.line_info.is_empty() && p.line_info.len() != sizecode {
        return Err(bad(
            None,
            format!(
                "line info size {} is neither 0 nor the code size {sizecode}",
                p.line_info.len()
            ),
        ));
    }
    match p.code.last().map(|&i| Instruction(i).op()) {
        Some(Some(OpCode::Return)) => {}
        _ => return Err(bad(None, "the last instruction is not RETURN".to_owned())),
    }
    let reg = |r: u32| r < maxstack;
    let rk = |r: u32| r < maxstack || (r >= MAXSTACK && ((r - MAXSTACK) as usize) < sizek);
    let op_at = |pc: usize| p.code.get(pc).and_then(|&i| Instruction(i).op());

    for (pc, &raw) in p.code.iter().enumerate() {
        let i = Instruction(raw);
        let Some(op) = i.op() else {
            return Err(bad(
                Some(pc),
                format!("opcode {} is not below 35", i.op_raw()),
            ));
        };
        let err = |what: &str| Err(bad(Some(pc), format!("{}: {what}", op.name())));
        let a = i.a();
        if !reg(a) {
            return err(&format!("register A={a} >= maxstacksize {maxstack}"));
        }
        let mode = op.mode();
        let (b, c) = (i.b(), i.c());
        match mode.format {
            Format::ABC => {
                if mode.b_reg {
                    if !reg(b) {
                        return err(&format!("register B={b} >= maxstacksize {maxstack}"));
                    }
                } else if mode.b_rk && !rk(b) {
                    return err(&format!("RK B={b} out of range"));
                }
                if mode.c_rk && !rk(c) {
                    return err(&format!("RK C={c} out of range"));
                }
            }
            Format::ABx => {
                if mode.k && (i.bx() as usize) >= sizek {
                    return err(&format!("constant Bx={} >= {sizek}", i.bx()));
                }
            }
            Format::AsBx => {}
        }
        if mode.test && !(pc + 2 < sizecode && op_at(pc + 1) == Some(OpCode::Jmp)) {
            return err("a test must be followed by JMP and not be among the last two");
        }
        // The jump check, shared by JMP, FORLOOP and TFORLOOP (`:383-390`).
        let jump = |offset: i64| -> bool {
            let dest = pc as i64 + 1 + offset;
            dest >= 0 && dest < sizecode as i64
        };
        match op {
            OpCode::LoadBool => {
                if c != 0 && pc + 2 >= sizecode {
                    return err("skip past the end");
                }
            }
            OpCode::GetUpval | OpCode::SetUpval => {
                if b >= u32::from(p.nups) {
                    return err(&format!("upvalue {b} >= nups {}", p.nups));
                }
            }
            OpCode::GetGlobal | OpCode::SetGlobal => {
                if !matches!(p.constants.get(i.bx() as usize), Some(Constant::String(_))) {
                    return err("the global's name is not a string constant");
                }
            }
            OpCode::SelfOp => {
                if !reg(a + 1) {
                    return err("register A+1 out of range");
                }
            }
            OpCode::Concat => {
                // Game: `c < MAXSTACK && b < c`; the decoder also requires `c < maxstacksize`.
                if !(b < c && reg(c)) {
                    return err("needs B < C < maxstacksize");
                }
            }
            OpCode::TForLoop => {
                if !reg(a + c + 5) {
                    return err("register A+C+5 out of range");
                }
                if !reg(a + 2) {
                    return err("register A+2 out of range");
                }
                // Falls through to JMP's check with the unsigned B field.
                if !jump(i64::from(b)) {
                    return err("jump target outside the code");
                }
            }
            OpCode::ForLoop => {
                if !reg(a + 2) {
                    return err("register A+2 out of range");
                }
                if !jump(i64::from(i.sbx())) {
                    return err("jump target outside the code");
                }
            }
            OpCode::Jmp => {
                if !jump(i64::from(i.sbx())) {
                    return err("jump target outside the code");
                }
            }
            OpCode::Call | OpCode::TailCall => {
                if b != 0 && !reg(a + b - 1) {
                    return err("argument registers out of range");
                }
                if c == 0 {
                    let next = p.code.get(pc + 1).map(|&n| Instruction(n));
                    let ok = match next.and_then(|n| n.op().map(|o| (o, n))) {
                        Some((OpCode::Call | OpCode::TailCall | OpCode::Return, n)) => n.b() == 0,
                        Some((OpCode::SetListO, _)) => true,
                        _ => false,
                    };
                    if !ok {
                        return err("open results not followed by an open instruction");
                    }
                } else if c >= 2 && !reg(a + c - 2) {
                    return err("result registers out of range");
                }
            }
            OpCode::Return => {
                if b > 1 && !reg(a + b - 2) {
                    return err("result registers out of range");
                }
            }
            OpCode::SetList => {
                if !reg(a + (i.bx() & (LFIELDS_PER_FLUSH - 1)) + 1) {
                    return err("list registers out of range");
                }
            }
            OpCode::Closure => {
                let Some(child) = p.protos.get(i.bx() as usize) else {
                    return err(&format!("prototype {} >= {}", i.bx(), p.protos.len()));
                };
                let nup = usize::from(child.nups);
                if pc + nup >= sizecode {
                    return err("upvalue pseudo-instructions past the end");
                }
                for k in 1..=nup {
                    if !matches!(op_at(pc + k), Some(OpCode::GetUpval | OpCode::Move)) {
                        return err("upvalue pseudo-instruction is not GETUPVAL or MOVE");
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}
