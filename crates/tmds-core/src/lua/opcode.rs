//! Instruction encoding (spec §3): fields, opcodes and their modes (`lopcodes.h`, `lopcodes.c:64-101`).

/// `MAXSTACK` (`llimits.h:143`): registers per function, and the RK split point.
pub const MAXSTACK: u32 = 250;
/// `LFIELDS_PER_FLUSH` (`lopcodes.h:235`).
pub const LFIELDS_PER_FLUSH: u32 = 32;
/// `MAXARG_sBx` (`lopcodes.h:57`).
pub const MAXARG_SBX: i32 = 131_071;
/// `NUM_OPCODES` (`lopcodes.h:189`).
pub const NUM_OPCODES: u8 = 35;

/// The 35 opcodes of Lua 5.0, in encoding order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OpCode {
    Move,
    LoadK,
    LoadBool,
    LoadNil,
    GetUpval,
    GetGlobal,
    GetTable,
    SetGlobal,
    SetUpval,
    SetTable,
    NewTable,
    SelfOp,
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Unm,
    Not,
    Concat,
    Jmp,
    Eq,
    Lt,
    Le,
    Test,
    Call,
    TailCall,
    Return,
    ForLoop,
    TForLoop,
    TForPrep,
    SetList,
    SetListO,
    Close,
    Closure,
}

/// Instruction format (`enum OpMode`, `lopcodes.h:32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    ABC,
    ABx,
    AsBx,
}

/// One row of `luaP_opmodes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpMode {
    /// `OpModeT`: a test, followed by a JMP.
    pub test: bool,
    /// `OpModeBreg`: B is a register.
    pub b_reg: bool,
    /// `OpModeBrk`: B is RK.
    pub b_rk: bool,
    /// `OpModeCrk`: C is RK.
    pub c_rk: bool,
    /// `OpModesetA`: the instruction sets register A.
    pub set_a: bool,
    /// `OpModeK`: Bx is a constant index.
    pub k: bool,
    pub format: Format,
}

const fn m(test: u8, b: u8, bk: u8, ck: u8, sa: u8, k: u8, format: Format) -> OpMode {
    OpMode {
        test: test != 0,
        b_reg: b != 0,
        b_rk: bk != 0,
        c_rk: ck != 0,
        set_a: sa != 0,
        k: k != 0,
        format,
    }
}

use Format::{ABC, ABx, AsBx};

/// `luaP_opmodes` (`lopcodes.c:64-101`), indexed by opcode number.
const OPMODES: [OpMode; NUM_OPCODES as usize] = [
    m(0, 1, 0, 0, 1, 0, ABC),  // MOVE
    m(0, 0, 0, 0, 1, 1, ABx),  // LOADK
    m(0, 0, 0, 0, 1, 0, ABC),  // LOADBOOL
    m(0, 1, 0, 0, 1, 0, ABC),  // LOADNIL
    m(0, 0, 0, 0, 1, 0, ABC),  // GETUPVAL
    m(0, 0, 0, 0, 1, 1, ABx),  // GETGLOBAL
    m(0, 1, 0, 1, 1, 0, ABC),  // GETTABLE
    m(0, 0, 0, 0, 0, 1, ABx),  // SETGLOBAL
    m(0, 0, 0, 0, 0, 0, ABC),  // SETUPVAL
    m(0, 0, 1, 1, 0, 0, ABC),  // SETTABLE
    m(0, 0, 0, 0, 1, 0, ABC),  // NEWTABLE
    m(0, 1, 0, 1, 1, 0, ABC),  // SELF
    m(0, 0, 1, 1, 1, 0, ABC),  // ADD
    m(0, 0, 1, 1, 1, 0, ABC),  // SUB
    m(0, 0, 1, 1, 1, 0, ABC),  // MUL
    m(0, 0, 1, 1, 1, 0, ABC),  // DIV
    m(0, 0, 1, 1, 1, 0, ABC),  // POW
    m(0, 1, 0, 0, 1, 0, ABC),  // UNM
    m(0, 1, 0, 0, 1, 0, ABC),  // NOT
    m(0, 1, 0, 1, 1, 0, ABC),  // CONCAT
    m(0, 0, 0, 0, 0, 0, AsBx), // JMP
    m(1, 0, 1, 1, 0, 0, ABC),  // EQ
    m(1, 0, 1, 1, 0, 0, ABC),  // LT
    m(1, 0, 1, 1, 0, 0, ABC),  // LE
    m(1, 1, 0, 0, 1, 0, ABC),  // TEST
    m(0, 0, 0, 0, 0, 0, ABC),  // CALL
    m(0, 0, 0, 0, 0, 0, ABC),  // TAILCALL
    m(0, 0, 0, 0, 0, 0, ABC),  // RETURN
    m(0, 0, 0, 0, 0, 0, AsBx), // FORLOOP
    m(1, 0, 0, 0, 0, 0, ABC),  // TFORLOOP
    m(0, 0, 0, 0, 0, 0, AsBx), // TFORPREP
    m(0, 0, 0, 0, 0, 0, ABx),  // SETLIST
    m(0, 0, 0, 0, 0, 0, ABx),  // SETLISTO
    m(0, 0, 0, 0, 0, 0, ABC),  // CLOSE
    m(0, 0, 0, 0, 1, 0, ABx),  // CLOSURE
];

const ALL: [OpCode; NUM_OPCODES as usize] = [
    OpCode::Move,
    OpCode::LoadK,
    OpCode::LoadBool,
    OpCode::LoadNil,
    OpCode::GetUpval,
    OpCode::GetGlobal,
    OpCode::GetTable,
    OpCode::SetGlobal,
    OpCode::SetUpval,
    OpCode::SetTable,
    OpCode::NewTable,
    OpCode::SelfOp,
    OpCode::Add,
    OpCode::Sub,
    OpCode::Mul,
    OpCode::Div,
    OpCode::Pow,
    OpCode::Unm,
    OpCode::Not,
    OpCode::Concat,
    OpCode::Jmp,
    OpCode::Eq,
    OpCode::Lt,
    OpCode::Le,
    OpCode::Test,
    OpCode::Call,
    OpCode::TailCall,
    OpCode::Return,
    OpCode::ForLoop,
    OpCode::TForLoop,
    OpCode::TForPrep,
    OpCode::SetList,
    OpCode::SetListO,
    OpCode::Close,
    OpCode::Closure,
];

const NAMES: [&str; NUM_OPCODES as usize] = [
    "MOVE",
    "LOADK",
    "LOADBOOL",
    "LOADNIL",
    "GETUPVAL",
    "GETGLOBAL",
    "GETTABLE",
    "SETGLOBAL",
    "SETUPVAL",
    "SETTABLE",
    "NEWTABLE",
    "SELF",
    "ADD",
    "SUB",
    "MUL",
    "DIV",
    "POW",
    "UNM",
    "NOT",
    "CONCAT",
    "JMP",
    "EQ",
    "LT",
    "LE",
    "TEST",
    "CALL",
    "TAILCALL",
    "RETURN",
    "FORLOOP",
    "TFORLOOP",
    "TFORPREP",
    "SETLIST",
    "SETLISTO",
    "CLOSE",
    "CLOSURE",
];

impl OpCode {
    /// Every opcode, in encoding order.
    pub fn all() -> &'static [OpCode] {
        &ALL
    }

    /// The opcode with this number, or `None` for 35..=63 (the game would index `luaP_opmodes` out of bounds).
    pub fn from_u8(op: u8) -> Option<OpCode> {
        ALL.get(usize::from(op)).copied()
    }

    pub fn number(self) -> u8 {
        self as u8
    }

    /// The name `luaP_opnames` gives it (`lopcodes.c:19-55`).
    pub fn name(self) -> &'static str {
        NAMES
            .get(usize::from(self.number()))
            .copied()
            .unwrap_or("?")
    }

    pub fn mode(self) -> OpMode {
        OPMODES
            .get(usize::from(self.number()))
            .copied()
            .unwrap_or(m(0, 0, 0, 0, 0, 0, ABC))
    }
}

/// A decoded 32-bit instruction (`lopcodes.h:37-98`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction(pub u32);

impl Instruction {
    /// Bits 0-5: the raw opcode number (0..63).
    pub fn op_raw(self) -> u8 {
        (self.0 & 0x3F) as u8
    }

    pub fn op(self) -> Option<OpCode> {
        OpCode::from_u8(self.op_raw())
    }

    /// Bits 24-31.
    pub fn a(self) -> u32 {
        self.0 >> 24
    }

    /// Bits 15-23.
    pub fn b(self) -> u32 {
        (self.0 >> 15) & 0x1FF
    }

    /// Bits 6-14.
    pub fn c(self) -> u32 {
        (self.0 >> 6) & 0x1FF
    }

    /// Bits 6-23.
    pub fn bx(self) -> u32 {
        (self.0 >> 6) & 0x3_FFFF
    }

    /// `Bx - MAXARG_sBx`.
    pub fn sbx(self) -> i32 {
        // Bx < 2^18, so this cannot overflow.
        (self.bx() as i32) - MAXARG_SBX
    }
}

/// `fb2int(x) = (x & 7) << (x >> 3)` (`lobject.h:326`), computed without overflow: `None` when the game's 32-bit
/// `int` shift overflows or is undefined (shift count ≥ 32 with a non-zero mantissa, or a result ≥ 2^31).
pub fn fb2int(x: u32) -> Option<u32> {
    let mant = x & 7;
    let shift = x >> 3;
    if mant == 0 {
        return Some(0);
    }
    if shift >= 32 {
        return None;
    }
    let v = u64::from(mant) << shift;
    if v > i32::MAX as u64 {
        None
    } else {
        u32::try_from(v).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_decode() {
        // A=3, B=0x1AB, C=0x0CD, op=9 (SETTABLE).
        let i = Instruction((3 << 24) | (0x1AB << 15) | (0x0CD << 6) | 9);
        assert_eq!(i.op(), Some(OpCode::SetTable));
        assert_eq!((i.a(), i.b(), i.c()), (3, 0x1AB, 0x0CD));
        assert_eq!(i.bx(), (0x1AB << 9) | 0x0CD);
        let j = Instruction((MAXARG_SBX as u32) << 6 | 20);
        assert_eq!(j.sbx(), 0);
        assert_eq!(Instruction(35).op(), None);
    }

    #[test]
    fn names_and_modes_line_up() {
        assert_eq!(OpCode::all().len(), 35);
        for (n, op) in OpCode::all().iter().enumerate() {
            assert_eq!(usize::from(op.number()), n);
        }
        assert_eq!(OpCode::Closure.name(), "CLOSURE");
        assert!(OpCode::TForLoop.mode().test);
        assert_eq!(OpCode::SetList.mode().format, Format::ABx);
    }

    #[test]
    fn fb2int_guards_overflow() {
        assert_eq!(fb2int(0), Some(0));
        assert_eq!(fb2int(7), Some(7));
        assert_eq!(fb2int(47), Some(7 << 5)); // 224, the ROM's maximum
        assert_eq!(fb2int(235), Some(3 << 29));
        assert_eq!(fb2int(236), None); // 4 << 29 = 2^31
        assert_eq!(fb2int(248), Some(0));
        assert_eq!(fb2int(511), None);
    }
}
