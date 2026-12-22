//! A tiny, fail-closed ARM (A32) interpreter for reading tables that exist only as code in overlay 2
//! (`docs/formats/track-pieces.md` §3.3).
//!
//! It runs one function against memory regions the caller declares and implements only the instruction forms
//! those functions use. Anything else is an error, never a guess:
//!
//! - Conditions: only AL, EQ, NE, LS, GE, LT, GT (condition `0xF` and every other code are rejected). A
//!   conditional instruction before any `CMP` is an error (flags undefined).
//! - `MOV Rd, #imm`; `ADD`/`SUB`/`RSB Rd, Rn, #imm` (rotated 8-bit immediates), all with `S = 0`; `CMP Rn, #imm`
//!   with ARM's flags (`C = Rn >= imm` unsigned, the non-inverted borrow; exact signed `V`).
//! - `ADD<cond> PC, PC, Rm, LSL #2` (a jump table) is the only register-operand form and the only write to PC by a
//!   data-processing instruction.
//! - `LDR Rd, [Rn, #±imm12]` (word), `STR`/`STRB Rd, [Rn, #±imm12]`: pre-indexed (`P = 1`), no writeback
//!   (`W = 0`), immediate offset (`I = 0`). `LDR` with base PC must hit the function's own bytes (its literal pool);
//!   every other access must hit a declared region, aligned to its size. Loads from a writable region must hit
//!   bytes the function wrote.
//! - `B<cond>` without link (`L = 1`, i.e. `BL`, is rejected); targets must stay inside the function.
//! - `STMDB SP!, {..}` (push, without SP or PC) and `LDMIA SP!, {.., PC}` (pop, the return).
//! - `BX<cond> LR` only.
//!
//! A run ends only by returning to [`LR_SENTINEL`] (a taken `BX LR`, or a pop into PC), with SP back at its start
//! value and r4-r11 holding their entry values. Registers must be written before they are read (r0-r3 are written
//! by the caller's arguments; r4-r12 and LR hold caller values that may only be saved and restored). At most
//! [`MAX_STEPS`] instructions run.

use std::collections::BTreeMap;

/// Instructions executed per call, at most. The longest function used (the overlay's static initializer) is
/// straight-line code of 242 instructions.
pub const MAX_STEPS: usize = 10_000;

/// The return address every call starts with. Outside every function and region; returning anywhere else is an
/// error.
pub const LR_SENTINEL: u32 = 0xFFFF_FFF0;

/// Bytes of one instruction.
const INSN: u32 = 4;

/// Errors from running a function. `pc` is the address of the instruction that failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ArmError {
    #[error(
        "function {start:#010x} (+{size:#x}) is not inside the {len:#x}-byte code image at {base:#010x}"
    )]
    FunctionOutsideImage {
        start: u32,
        size: u32,
        base: u32,
        len: usize,
    },
    #[error("function {start:#010x} (+{size:#x}) contains the LR sentinel {LR_SENTINEL:#010x}")]
    FunctionCoversSentinel { start: u32, size: u32 },
    #[error("pc {pc:#010x} is outside the function {start:#010x}..{end:#010x} or misaligned")]
    PcOutOfRange { pc: u32, start: u32, end: u32 },
    #[error("at {pc:#010x}: instruction {word:#010x} is not supported: {reason}")]
    Unsupported {
        pc: u32,
        word: u32,
        reason: &'static str,
    },
    #[error("at {pc:#010x}: condition code {cond:#x} is not supported")]
    BadCondition { pc: u32, cond: u32 },
    #[error("at {pc:#010x}: conditional instruction before any CMP (flags undefined)")]
    FlagsUndefined { pc: u32 },
    #[error("at {pc:#010x}: r{reg} is read before it is written")]
    UndefinedRegister { pc: u32, reg: u8 },
    #[error("at {pc:#010x}: literal load at {addr:#010x} is outside the function or misaligned")]
    LiteralOutOfRange { pc: u32, addr: u32 },
    #[error("at {pc:#010x}: {} of {size} bytes at {addr:#010x} hits no declared {}region", if *write { "store" } else { "load" }, if *write { "writable " } else { "" })]
    BadAccess {
        pc: u32,
        addr: u32,
        size: u32,
        write: bool,
    },
    #[error("at {pc:#010x}: {size}-byte access at {addr:#010x} is misaligned")]
    Misaligned { pc: u32, addr: u32, size: u32 },
    #[error(
        "at {pc:#010x}: load at {addr:#010x} reads bytes of region {region:?} that were never written"
    )]
    UnwrittenRead {
        pc: u32,
        addr: u32,
        region: &'static str,
    },
    #[error("at {pc:#010x}: return to {target:#010x}, not the LR sentinel")]
    BadReturn { pc: u32, target: u32 },
    #[error("at {pc:#010x}: SP is {sp:#010x} at return, expected {expected:#010x}")]
    StackImbalance { pc: u32, sp: u32, expected: u32 },
    #[error("at {pc:#010x}: r{reg} not restored at return")]
    CalleeSavedClobbered { pc: u32, reg: u8 },
    #[error("more than {limit} instructions")]
    StepLimit { limit: usize },
    #[error("region {name:?} at {base:#010x} (+{len:#x}) overlaps another region or wraps")]
    RegionOverlap {
        name: &'static str,
        base: u32,
        len: usize,
    },
}

/// One function: its address and exactly its bytes (code and literal pool).
#[derive(Debug, Clone, Copy)]
pub struct Function<'a> {
    start: u32,
    code: &'a [u8],
}

impl<'a> Function<'a> {
    /// The function `start..start + size` inside a code image loaded at `base`. `start` and `size` must be
    /// word-aligned.
    pub fn new(image: &'a [u8], base: u32, start: u32, size: u32) -> Result<Self, ArmError> {
        let err = ArmError::FunctionOutsideImage {
            start,
            size,
            base,
            len: image.len(),
        };
        if !start.is_multiple_of(INSN) || !size.is_multiple_of(INSN) || size == 0 {
            return Err(err);
        }
        // `start..start + size` must fit the 32-bit address space with its end still a `u32` (no wrap, so
        // [`Function::end`] is exact) and must not contain the return sentinel, which has to stay outside every
        // function.
        let end = u64::from(start) + u64::from(size);
        if end >= 1u64 << 32 {
            return Err(err);
        }
        if (u64::from(start)..end).contains(&u64::from(LR_SENTINEL)) {
            return Err(ArmError::FunctionCoversSentinel { start, size });
        }
        let off = start.checked_sub(base).ok_or(err.clone())?;
        let from = usize::try_from(off).map_err(|_| err.clone())?;
        let len = usize::try_from(size).map_err(|_| err.clone())?;
        let code = from
            .checked_add(len)
            .and_then(|end| image.get(from..end))
            .ok_or(err)?;
        Ok(Self { start, code })
    }

    pub fn start(&self) -> u32 {
        self.start
    }

    /// One past the last byte.
    pub fn end(&self) -> u32 {
        self.start
            .wrapping_add(u32::try_from(self.code.len()).unwrap_or(0))
    }

    /// The aligned word at `addr`, if inside the function.
    fn word(&self, addr: u32) -> Option<u32> {
        if !addr.is_multiple_of(INSN) {
            return None;
        }
        let off = usize::try_from(addr.checked_sub(self.start)?).ok()?;
        let b = self.code.get(off..off.checked_add(4)?)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// A block of memory the function may access.
#[derive(Debug, Clone)]
pub struct Region {
    name: &'static str,
    base: u32,
    data: Vec<u8>,
    writable: bool,
    written: Vec<bool>,
}

impl Region {
    /// A region the function may only read, holding `data`.
    pub fn read_only(name: &'static str, base: u32, data: Vec<u8>) -> Self {
        let n = data.len();
        Self {
            name,
            base,
            data,
            writable: false,
            written: vec![false; n],
        }
    }

    /// A writable region of `len` bytes, each `poison` until written. Loads may read only written bytes.
    pub fn writable(name: &'static str, base: u32, len: usize, poison: u8) -> Self {
        Self {
            name,
            base,
            data: vec![poison; len],
            writable: true,
            written: vec![false; len],
        }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn base(&self) -> u32 {
        self.base
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Whether byte `i` was written by a store.
    pub fn written(&self, i: usize) -> bool {
        self.written.get(i).copied().unwrap_or(false)
    }

    /// Number of bytes never written by a store.
    pub fn unwritten(&self) -> usize {
        self.written.iter().filter(|w| !**w).count()
    }

    fn end(&self) -> u64 {
        u64::from(self.base) + self.data.len() as u64
    }

    /// Offset of `addr..addr + size` inside this region.
    fn offset(&self, addr: u32, size: u32) -> Option<usize> {
        let end = u64::from(addr) + u64::from(size);
        if addr >= self.base && end <= self.end() {
            usize::try_from(addr - self.base).ok()
        } else {
            None
        }
    }
}

/// The declared regions (non-overlapping).
#[derive(Debug, Clone, Default)]
pub struct Memory {
    regions: Vec<Region>,
}

impl Memory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a region; fails if it overlaps one already declared or wraps past 2^32.
    pub fn add(&mut self, region: Region) -> Result<(), ArmError> {
        let overlap = region.end() > 1u64 << 32
            || self
                .regions
                .iter()
                .any(|r| u64::from(region.base) < r.end() && u64::from(r.base) < region.end());
        if overlap {
            return Err(ArmError::RegionOverlap {
                name: region.name,
                base: region.base,
                len: region.data.len(),
            });
        }
        self.regions.push(region);
        Ok(())
    }

    pub fn region(&self, name: &str) -> Option<&Region> {
        self.regions.iter().find(|r| r.name == name)
    }

    fn find(&self, addr: u32, size: u32) -> Option<(usize, usize)> {
        self.regions
            .iter()
            .enumerate()
            .find_map(|(i, r)| r.offset(addr, size).map(|o| (i, o)))
    }
}

/// What a returned call left in the registers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Return {
    /// r0-r12 as left by the function (`None`: never written and not an argument).
    pub regs: [Option<u32>; 13],
    /// Instructions executed.
    pub steps: usize,
}

impl Return {
    /// r0, if defined.
    pub fn r0(&self) -> Option<u32> {
        self.regs[0]
    }
}

/// Where a register value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reg {
    /// Never written: reading it is an error.
    Undefined,
    /// The caller's value (r4-r12, LR at entry): may be saved and restored, not computed with.
    Caller(u32),
    /// A value the function may use.
    Value(u32),
}

impl Reg {
    fn raw(self) -> Option<u32> {
        match self {
            Reg::Undefined => None,
            Reg::Caller(v) | Reg::Value(v) => Some(v),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Flags {
    n: bool,
    z: bool,
    c: bool,
    v: bool,
}

/// Data-processing operations the interpreter knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DpOp {
    Mov,
    Add,
    Sub,
    Rsb,
}

/// A decoded, whitelisted instruction.
#[derive(Debug, Clone, Copy)]
enum Insn {
    /// `MOV/ADD/SUB/RSB Rd, Rn, #imm`.
    DpImm { op: DpOp, rd: u8, rn: u8, imm: u32 },
    /// `ADD PC, PC, Rm, LSL #2`.
    JumpTable { rm: u8 },
    /// `CMP Rn, #imm`.
    Cmp { rn: u8, imm: u32 },
    /// `LDR`/`STR`/`STRB Rd, [Rn, #off]`.
    Transfer {
        load: bool,
        byte: bool,
        rd: u8,
        rn: u8,
        off: i32,
    },
    /// `B target`.
    Branch { target: u32 },
    /// `BX LR`.
    BxLr,
    /// `STMDB SP!, {list}`.
    Push { list: u16 },
    /// `LDMIA SP!, {list}` (list contains PC).
    Pop { list: u16 },
}

const SP: u8 = 13;
const LR: u8 = 14;
const PC: u8 = 15;

/// Value a caller-saved scratch register (r4-r12) holds at entry: distinct per register, never a valid address
/// in a declared region the callers use.
fn caller_value(reg: u8) -> u32 {
    0xC0DE_0000 | u32::from(reg)
}

fn unsupported(pc: u32, word: u32, reason: &'static str) -> ArmError {
    ArmError::Unsupported { pc, word, reason }
}

fn bit(word: u32, n: u32) -> bool {
    (word >> n) & 1 != 0
}

fn reg_field(word: u32, shift: u32) -> u8 {
    ((word >> shift) & 0xF) as u8
}

/// Decodes `word` at `pc` into a whitelisted form, or fails. Encoding checks apply whether or not the condition
/// passes.
fn decode(pc: u32, word: u32) -> Result<Insn, ArmError> {
    let u = |reason| unsupported(pc, word, reason);
    // BX Rm: cond 0001 0010 1111 1111 1111 0001 Rm.
    if word & 0x0FFF_FFF0 == 0x012F_FF10 {
        return if reg_field(word, 0) == LR {
            Ok(Insn::BxLr)
        } else {
            Err(u("BX to a register other than LR"))
        };
    }
    match (word >> 25) & 7 {
        0b101 => {
            if bit(word, 24) {
                return Err(u("BL (branch with link)"));
            }
            let imm24 = word & 0x00FF_FFFF;
            let off = ((imm24 << 8) as i32) >> 6; // sign-extend, × 4
            let target = pc.wrapping_add(8).wrapping_add(off as u32);
            Ok(Insn::Branch { target })
        }
        0b100 => {
            let (p, up, s, w, l) = (
                bit(word, 24),
                bit(word, 23),
                bit(word, 22),
                bit(word, 21),
                bit(word, 20),
            );
            let rn = reg_field(word, 16);
            let list = (word & 0xFFFF) as u16;
            if rn != SP || !w || s || list == 0 || list & (1 << SP) != 0 {
                return Err(u("block transfer other than STMDB SP! / LDMIA SP!"));
            }
            match (l, p, up) {
                (false, true, false) if list & (1 << PC) == 0 => Ok(Insn::Push { list }),
                (true, false, true) if list & (1 << PC) != 0 => Ok(Insn::Pop { list }),
                _ => Err(u(
                    "block transfer other than STMDB SP! (no PC) / LDMIA SP! (with PC)",
                )),
            }
        }
        0b010 => {
            // Single data transfer, immediate offset (I = 0).
            let (p, up, b, w, l) = (
                bit(word, 24),
                bit(word, 23),
                bit(word, 22),
                bit(word, 21),
                bit(word, 20),
            );
            if !p {
                return Err(u("post-indexed load/store (P = 0)"));
            }
            if w {
                return Err(u("load/store with writeback (W = 1)"));
            }
            if l && b {
                return Err(u("LDRB"));
            }
            let rd = reg_field(word, 12);
            let rn = reg_field(word, 16);
            if rd == PC || (l && rd == SP) {
                return Err(u("load/store of PC, or load into SP"));
            }
            if rn == PC && !l {
                return Err(u("store with base PC"));
            }
            let imm = (word & 0xFFF) as i32;
            Ok(Insn::Transfer {
                load: l,
                byte: b,
                rd,
                rn,
                off: if up { imm } else { -imm },
            })
        }
        0b011 => Err(u("load/store with register offset (I = 1)")),
        0b000 | 0b001 => decode_dp(pc, word),
        _ => Err(u("coprocessor, SWI or undefined space")),
    }
}

fn decode_dp(pc: u32, word: u32) -> Result<Insn, ArmError> {
    let u = |reason| unsupported(pc, word, reason);
    let imm_form = bit(word, 25);
    let opcode = (word >> 21) & 0xF;
    let s = bit(word, 20);
    let rn = reg_field(word, 16);
    let rd = reg_field(word, 12);
    if !imm_form && bit(word, 4) && bit(word, 7) {
        return Err(u("multiply or extra load/store"));
    }
    let imm = {
        let imm8 = word & 0xFF;
        let rot = ((word >> 8) & 0xF) * 2;
        imm8.rotate_right(rot)
    };
    let op = match opcode {
        0b1101 => DpOp::Mov,
        0b0100 => DpOp::Add,
        0b0010 => DpOp::Sub,
        0b0011 => DpOp::Rsb,
        0b1010 => {
            if !s {
                return Err(u("MRS/MSR or other miscellaneous instruction"));
            }
            if !imm_form {
                return Err(u("CMP with a register operand"));
            }
            if rd != 0 || rn == PC {
                return Err(u("CMP with Rd field set or Rn = PC"));
            }
            return Ok(Insn::Cmp { rn, imm });
        }
        _ => return Err(u("data-processing operation outside MOV/ADD/SUB/RSB/CMP")),
    };
    if s {
        return Err(u("flag-setting MOV/ADD/SUB/RSB (S = 1)"));
    }
    if !imm_form {
        // Only `ADD PC, PC, Rm, LSL #2`: shift amount 2 (bits 11-7), LSL (bits 6-5 = 0), immediate shift (bit 4 = 0).
        let rm = reg_field(word, 0);
        let shift_ok = (word >> 4) & 0xFF == 2 << 3;
        if op == DpOp::Add && rd == PC && rn == PC && shift_ok && rm != PC && rm != SP {
            return Ok(Insn::JumpTable { rm });
        }
        return Err(u(
            "register operand other than ADD PC, PC, Rm, LSL #2 (jump table)",
        ));
    }
    if rd == PC {
        return Err(u("data-processing write to PC"));
    }
    if op == DpOp::Mov {
        if rn != 0 {
            return Err(u("MOV with Rn field set"));
        }
    } else if rn == PC {
        return Err(u("data processing with Rn = PC"));
    }
    if rd == SP && !(rn == SP && matches!(op, DpOp::Add | DpOp::Sub)) {
        return Err(u("write to SP other than ADD/SUB SP, SP, #imm"));
    }
    Ok(Insn::DpImm { op, rd, rn, imm })
}

/// Per-word tags of what the function pushed (so a pop restores caller values as caller values). Every store
/// removes the tag of the word it writes; a pop uses a tag only when it equals the loaded value.
type StackTags = BTreeMap<u32, Reg>;

struct Cpu<'f, 'm> {
    func: &'f Function<'f>,
    mem: &'m mut Memory,
    regs: [Reg; 15],
    flags: Option<Flags>,
    tags: StackTags,
    pc: u32,
}

impl Cpu<'_, '_> {
    fn read(&self, r: u8) -> Result<u32, ArmError> {
        match self.regs.get(usize::from(r)).copied() {
            Some(Reg::Value(v)) => Ok(v),
            _ => Err(ArmError::UndefinedRegister {
                pc: self.pc,
                reg: r,
            }),
        }
    }

    fn set(&mut self, r: u8, v: Reg) {
        if let Some(slot) = self.regs.get_mut(usize::from(r)) {
            *slot = v;
        }
    }

    fn cond(&self, word: u32) -> Result<bool, ArmError> {
        let cond = word >> 28;
        if cond == 0xE {
            return Ok(true);
        }
        if !matches!(cond, 0x0 | 0x1 | 0x9 | 0xA | 0xB | 0xC) {
            return Err(ArmError::BadCondition { pc: self.pc, cond });
        }
        let f = self.flags.ok_or(ArmError::FlagsUndefined { pc: self.pc })?;
        Ok(match cond {
            0x0 => f.z,
            0x1 => !f.z,
            0x9 => !f.c || f.z,
            0xA => f.n == f.v,
            0xB => f.n != f.v,
            _ => !f.z && f.n == f.v,
        })
    }

    fn load(&self, addr: u32) -> Result<u32, ArmError> {
        let pc = self.pc;
        if !addr.is_multiple_of(4) {
            return Err(ArmError::Misaligned { pc, addr, size: 4 });
        }
        let (i, off) = self.mem.find(addr, 4).ok_or(ArmError::BadAccess {
            pc,
            addr,
            size: 4,
            write: false,
        })?;
        let r = &self.mem.regions[i];
        if r.writable && !(off..off + 4).all(|k| r.written(k)) {
            return Err(ArmError::UnwrittenRead {
                pc,
                addr,
                region: r.name,
            });
        }
        let b = &r.data[off..off + 4];
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn store(&mut self, addr: u32, bytes: &[u8]) -> Result<(), ArmError> {
        let pc = self.pc;
        let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        if !addr.is_multiple_of(size) {
            return Err(ArmError::Misaligned { pc, addr, size });
        }
        let bad = ArmError::BadAccess {
            pc,
            addr,
            size,
            write: true,
        };
        let (i, off) = self.mem.find(addr, size).ok_or(bad.clone())?;
        let r = &mut self.mem.regions[i];
        if !r.writable {
            return Err(bad);
        }
        for (k, &b) in bytes.iter().enumerate() {
            r.data[off + k] = b;
            r.written[off + k] = true;
        }
        // Whatever a push recorded for this word no longer describes memory (a push re-tags after its store).
        self.tags.remove(&(addr & !3));
        Ok(())
    }

    /// Executes one instruction whose condition passed. `Some(target)` ends the call.
    fn exec(&mut self, insn: Insn) -> Result<Option<u32>, ArmError> {
        let pc = self.pc;
        let mut next = pc.wrapping_add(INSN);
        match insn {
            Insn::DpImm { op, rd, rn, imm } => {
                let v = match op {
                    DpOp::Mov => imm,
                    DpOp::Add => self.read(rn)?.wrapping_add(imm),
                    DpOp::Sub => self.read(rn)?.wrapping_sub(imm),
                    DpOp::Rsb => imm.wrapping_sub(self.read(rn)?),
                };
                self.set(rd, Reg::Value(v));
            }
            Insn::JumpTable { rm } => {
                let m = self.read(rm)?;
                next = pc.wrapping_add(8).wrapping_add(m.wrapping_shl(2));
            }
            Insn::Cmp { rn, imm } => {
                let a = self.read(rn)?;
                let r = a.wrapping_sub(imm);
                self.flags = Some(Flags {
                    n: r >> 31 != 0,
                    z: r == 0,
                    c: a >= imm,
                    v: ((a ^ imm) & (a ^ r)) >> 31 != 0,
                });
            }
            Insn::Transfer {
                load,
                byte,
                rd,
                rn,
                off,
            } => {
                if rn == PC {
                    let addr = pc.wrapping_add(8).wrapping_add(off as u32);
                    let v = self
                        .func
                        .word(addr)
                        .ok_or(ArmError::LiteralOutOfRange { pc, addr })?;
                    self.set(rd, Reg::Value(v));
                } else {
                    let addr = self.read(rn)?.wrapping_add(off as u32);
                    if load {
                        let v = self.load(addr)?;
                        self.set(rd, Reg::Value(v));
                    } else {
                        let v = self.read(rd)?;
                        if byte {
                            self.store(addr, &[v as u8])?;
                        } else {
                            self.store(addr, &v.to_le_bytes())?;
                        }
                    }
                }
            }
            Insn::Branch { target } => next = target,
            Insn::BxLr => {
                let target = self.regs[usize::from(LR)].raw().unwrap_or(0);
                return self.ret(target).map(Some);
            }
            Insn::Push { list } => {
                let n = list.count_ones();
                let sp = self.read(SP)?;
                let base = sp.wrapping_sub(4 * n);
                let mut addr = base;
                for r in 0..15u8 {
                    if list & (1 << r) != 0 {
                        let reg = self.regs[usize::from(r)];
                        let v = reg
                            .raw()
                            .ok_or(ArmError::UndefinedRegister { pc, reg: r })?;
                        self.store(addr, &v.to_le_bytes())?;
                        self.tags.insert(addr, reg);
                        addr = addr.wrapping_add(4);
                    }
                }
                self.set(SP, Reg::Value(base));
            }
            Insn::Pop { list } => {
                let mut addr = self.read(SP)?;
                let mut target = None;
                for r in 0..16u8 {
                    if list & (1 << r) != 0 {
                        let v = self.load(addr)?;
                        // Memory decides the value; a push's tag only says whether that value is still the
                        // caller's (it is ignored unless it holds exactly the loaded value).
                        let tag = match self.tags.get(&addr).copied() {
                            Some(t) if t.raw() == Some(v) => t,
                            _ => Reg::Value(v),
                        };
                        if r == PC {
                            target = Some(v);
                        } else {
                            self.set(r, tag);
                        }
                        addr = addr.wrapping_add(4);
                    }
                }
                self.set(SP, Reg::Value(addr));
                if let Some(t) = target {
                    return self.ret(t).map(Some);
                }
            }
        }
        self.pc = next;
        Ok(None)
    }

    fn ret(&self, target: u32) -> Result<u32, ArmError> {
        if target != LR_SENTINEL {
            return Err(ArmError::BadReturn {
                pc: self.pc,
                target,
            });
        }
        Ok(target)
    }
}

/// Calls `func` with `args` in r0.. (at most 4) and SP = `sp` (none: SP is undefined, and any use of it fails).
/// Returns when the function returns to [`LR_SENTINEL`]; checks SP and r4-r11 are restored.
pub fn call(
    func: &Function<'_>,
    args: &[u32],
    sp: Option<u32>,
    mem: &mut Memory,
) -> Result<Return, ArmError> {
    let mut regs = [Reg::Undefined; 15];
    for (r, slot) in regs.iter_mut().enumerate().skip(4).take(9) {
        *slot = Reg::Caller(caller_value(r as u8));
    }
    for (slot, &a) in regs.iter_mut().zip(args.iter().take(4)) {
        *slot = Reg::Value(a);
    }
    if let Some(sp) = sp {
        regs[usize::from(SP)] = Reg::Value(sp);
    }
    regs[usize::from(LR)] = Reg::Caller(LR_SENTINEL);
    let mut cpu = Cpu {
        func,
        mem,
        regs,
        flags: None,
        tags: StackTags::new(),
        pc: func.start(),
    };
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > MAX_STEPS {
            return Err(ArmError::StepLimit { limit: MAX_STEPS });
        }
        let pc = cpu.pc;
        let word = func.word(pc).ok_or(ArmError::PcOutOfRange {
            pc,
            start: func.start(),
            end: func.end(),
        })?;
        let insn = decode(pc, word)?;
        let pass = cpu.cond(word)?;
        if !pass {
            cpu.pc = pc.wrapping_add(INSN);
            continue;
        }
        if cpu.exec(insn)?.is_some() {
            break;
        }
    }
    let pc = cpu.pc;
    if let Some(expected) = sp {
        let now = cpu.regs[usize::from(SP)].raw().unwrap_or(0);
        if now != expected {
            return Err(ArmError::StackImbalance {
                pc,
                sp: now,
                expected,
            });
        }
    }
    for r in 4..12u8 {
        if cpu.regs[usize::from(r)].raw() != Some(caller_value(r)) {
            return Err(ArmError::CalleeSavedClobbered { pc, reg: r });
        }
    }
    let mut out = [None; 13];
    for (o, r) in out.iter_mut().zip(cpu.regs.iter()) {
        *o = match r {
            Reg::Value(v) => Some(*v),
            _ => None,
        };
    }
    Ok(Return { regs: out, steps })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn func_of(words: &[u32]) -> (Vec<u8>, u32) {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        (bytes, 0x0200_0000)
    }

    fn run(words: &[u32], args: &[u32]) -> Result<Return, ArmError> {
        let (bytes, base) = func_of(words);
        let f = Function::new(&bytes, base, base, u32::try_from(bytes.len()).unwrap())?;
        call(&f, args, None, &mut Memory::new())
    }

    #[test]
    fn cmp_flags_follow_arm() {
        // cmp r0, #1 ; movls r0, #1 ; movhi?? -> use GT/LT/GE/LS.
        // r0 = a: returns (a <= 1 unsigned) via LS.
        let code = [
            0xE350_0001, // cmp r0, #1
            0x93A0_0001, // movls r0, #1
            0x83A0_0000, // movhi r0, #0  (HI is not allowed)
            0xE12F_FF1E,
        ];
        assert!(matches!(
            run(&code, &[0]),
            Err(ArmError::BadCondition { cond: 8, .. })
        ));
        let code = [
            0xE350_0001, // cmp r0, #1
            0x93A0_0007, // movls r0, #7
            0xE12F_FF1E, // bx lr
        ];
        assert_eq!(run(&code, &[0]).unwrap().r0(), Some(7));
        assert_eq!(run(&code, &[1]).unwrap().r0(), Some(7));
        assert_eq!(run(&code, &[2]).unwrap().r0(), Some(2));
        // Unsigned: 0xFFFF_FFFF > 1, so LS fails.
        assert_eq!(run(&code, &[u32::MAX]).unwrap().r0(), Some(u32::MAX));
        // Signed GT with overflow: 0x8000_0000 - 1 overflows; GT is false (MIN > 1 is false).
        let gt = [0xE350_0001, 0xC3A0_0007, 0xE12F_FF1E];
        assert_eq!(run(&gt, &[0x8000_0000]).unwrap().r0(), Some(0x8000_0000));
        assert_eq!(run(&gt, &[0x7FFF_FFFF]).unwrap().r0(), Some(7));
        // LT on 0x7FFF_FFFF vs 0xFF000000 imm (cmp r0, #0xFF000000): 0x7FFF_FFFF - (-16777216) overflows.
        let lt = [0xE350_04FF, 0xB3A0_0007, 0xE12F_FF1E];
        assert_eq!(run(&lt, &[0x7FFF_FFFF]).unwrap().r0(), Some(0x7FFF_FFFF));
        assert_eq!(run(&lt, &[0x8000_0000]).unwrap().r0(), Some(7));
    }

    #[test]
    fn conditional_before_cmp_fails() {
        assert!(matches!(
            run(&[0x03A0_0001, 0xE12F_FF1E], &[0]),
            Err(ArmError::FlagsUndefined { .. })
        ));
    }

    #[test]
    fn jump_table() {
        // cmp r0, #1 ; addls pc, pc, r0, lsl #2 ; b out ; b one ; b two(=one+?)
        let code = [
            0xE350_0001, // 0: cmp r0, #1
            0x908F_F100, // 4: addls pc, pc, r0, lsl #2
            0xEA00_0003, // 8: b 0x1C (out)
            0xEA00_0000, // C: b 0x14
            0xEA00_0001, // 10: b 0x1C
            0xE3A0_0005, // 14: mov r0, #5
            0xE12F_FF1E, // 18: bx lr
            0xE3A0_0009, // 1C: mov r0, #9
            0xE12F_FF1E, // 20: bx lr
        ];
        assert_eq!(run(&code, &[0]).unwrap().r0(), Some(5));
        assert_eq!(run(&code, &[1]).unwrap().r0(), Some(9));
        assert_eq!(run(&code, &[2]).unwrap().r0(), Some(9));
    }

    #[test]
    fn no_return_hits_the_end_or_step_limit() {
        assert!(matches!(
            run(&[0xE3A0_0001], &[]),
            Err(ArmError::PcOutOfRange { .. })
        ));
        // b . (branch to self)
        assert!(matches!(
            run(&[0xEAFF_FFFE], &[]),
            Err(ArmError::StepLimit { .. })
        ));
    }
}
