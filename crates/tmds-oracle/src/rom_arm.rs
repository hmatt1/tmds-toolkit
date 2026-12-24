//! The ROM's own ARM9 code run under Unicorn (cargo feature `unicorn`; GPL-2.0, test-only, never distributed).
//!
//! For small leaf functions only: code that touches no I/O registers (so not `FX_Div`/`FX_Sqrt`, which use the
//! DS's divider and square-root units) and calls nothing outside the ARM9 binary. The ARM9 binary is loaded from
//! the user's ROM at the address its header gives, and functions are called at addresses from
//! `$TMDS_DECOMP_DIR/dsd-config/arm9/symbols.txt`, which are pinned to the supported ROM (SHA-1
//! `cb3d7bc711edd63b3a079375bbab719d8f6f1ade`). Callers check the SHA-1 before using this.

use std::fmt;

use unicorn_engine::{Arch, ArmCpuModel, Mode, Prot, RegisterARM, Unicorn};

/// `VEC_DotProduct` (NitroSDK fx_vec.c; ARM code, 0x3c bytes).
pub const VEC_DOT_PRODUCT: u32 = 0x0200_4e6c;
/// `VEC_CrossProduct` (NitroSDK fx_vec.c; ARM code, 0x84 bytes).
pub const VEC_CROSS_PRODUCT: u32 = 0x0200_4ea8;

/// DS main RAM, where the ARM9 binary is loaded (4 MiB from 0x02000000).
const MAIN_RAM: u64 = 0x0200_0000;
const MAIN_RAM_SIZE: u64 = 0x40_0000;
/// Scratch memory for arguments (inside main RAM, above the ARM9 binary).
const SCRATCH: u64 = 0x0230_0000;
/// Initial stack pointer (top of main RAM, full-descending stack).
const STACK_TOP: u64 = 0x023f_f000;
/// The return address handed to every call: emulation stops when execution reaches it. A page outside main RAM
/// that holds no code of the game.
pub(crate) const RETURN_ADDR: u64 = 0x0100_0000;
/// Upper bound on executed instructions per call, so a wrong address cannot hang a test.
const MAX_INSTRUCTIONS: usize = 100_000;

/// Why the emulator could not run a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RomArmError {
    /// The ROM's header does not describe an ARM9 binary that fits main RAM.
    BadHeader(String),
    /// Unicorn reported an error.
    Emulator(String),
}

impl fmt::Display for RomArmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadHeader(why) => write!(f, "ROM header: {why}"),
            Self::Emulator(why) => write!(f, "unicorn: {why}"),
        }
    }
}

impl std::error::Error for RomArmError {}

pub(crate) fn emu_err(e: unicorn_engine::uc_error) -> RomArmError {
    RomArmError::Emulator(format!("{e:?}"))
}

/// The register arguments of a call.
const ARG_REGS: [RegisterARM; 4] = [
    RegisterARM::R0,
    RegisterARM::R1,
    RegisterARM::R2,
    RegisterARM::R3,
];

/// Calls the ARM-mode function at `addr` with up to four word arguments (r0-r3) and returns r0. `stack`: where the stack ends.
pub(crate) fn call<D>(
    emu: &mut Unicorn<'static, D>,
    stack: u64,
    addr: u32,
    args: &[u32],
) -> Result<u32, RomArmError> {
    if args.len() > ARG_REGS.len() {
        return Err(RomArmError::Emulator("more than four arguments".into()));
    }
    for (reg, &value) in ARG_REGS.iter().zip(args) {
        emu.reg_write(*reg, u64::from(value)).map_err(emu_err)?;
    }
    emu.reg_write(RegisterARM::SP, stack).map_err(emu_err)?;
    emu.reg_write(RegisterARM::LR, RETURN_ADDR)
        .map_err(emu_err)?;
    emu.emu_start(u64::from(addr), RETURN_ADDR, 0, MAX_INSTRUCTIONS)
        .map_err(emu_err)?;
    let pc = emu.reg_read(RegisterARM::PC).map_err(emu_err)?;
    if pc != RETURN_ADDR {
        return Err(RomArmError::Emulator(format!(
            "stopped at {pc:#x} after {MAX_INSTRUCTIONS} instructions, not at the return address"
        )));
    }
    let r0 = emu.reg_read(RegisterARM::R0).map_err(emu_err)?;
    Ok(r0 as u32)
}

/// An ARM946E-S with the ROM's ARM9 binary in main RAM.
pub struct RomArm9 {
    emu: Unicorn<'static, ()>,
}

impl RomArm9 {
    /// Loads the ARM9 binary from `rom` (NDS header: ROM offset at 0x20, RAM address at 0x28, size at 0x2c).
    pub fn from_rom(rom: &[u8]) -> Result<Self, RomArmError> {
        let word = |at: usize| -> Result<u32, RomArmError> {
            rom.get(at..at + 4)
                .and_then(|b| b.try_into().ok())
                .map(u32::from_le_bytes)
                .ok_or_else(|| RomArmError::BadHeader("shorter than the header".into()))
        };
        let (offset, ram, size) = (
            word(0x20)? as usize,
            u64::from(word(0x28)?),
            word(0x2c)? as usize,
        );
        let code = offset
            .checked_add(size)
            .and_then(|end| rom.get(offset..end))
            .ok_or_else(|| {
                RomArmError::BadHeader(format!("ARM9 binary {offset:#x}+{size:#x} is past the ROM"))
            })?;
        if ram < MAIN_RAM || ram + size as u64 > SCRATCH {
            return Err(RomArmError::BadHeader(format!(
                "ARM9 binary at {ram:#x}+{size:#x} is not in main RAM"
            )));
        }

        let mut emu = Unicorn::new(Arch::ARM, Mode::ARM).map_err(emu_err)?;
        emu.ctl_set_cpu_model(ArmCpuModel::Model_946 as i32)
            .map_err(emu_err)?;
        emu.mem_map(MAIN_RAM, MAIN_RAM_SIZE, Prot::ALL)
            .map_err(emu_err)?;
        emu.mem_map(RETURN_ADDR, 0x1000, Prot::ALL)
            .map_err(emu_err)?;
        emu.mem_write(ram, code).map_err(emu_err)?;
        Ok(Self { emu })
    }

    /// Calls the ARM-mode function at `addr` with up to four word arguments (r0-r3) and returns r0.
    pub fn call(&mut self, addr: u32, args: &[u32]) -> Result<u32, RomArmError> {
        call(&mut self.emu, STACK_TOP, addr, args)
    }

    fn write_words(&mut self, addr: u64, words: &[i32]) -> Result<(), RomArmError> {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        self.emu.mem_write(addr, &bytes).map_err(emu_err)
    }

    fn read_words<const N: usize>(&self, addr: u64) -> Result<[i32; N], RomArmError> {
        let mut bytes = vec![0u8; 4 * N];
        self.emu.mem_read(addr, &mut bytes).map_err(emu_err)?;
        let mut out = [0i32; N];
        let (words, _) = bytes.as_chunks::<4>();
        for (w, b) in out.iter_mut().zip(words) {
            *w = i32::from_le_bytes(*b);
        }
        Ok(out)
    }

    /// The ROM's `VEC_DotProduct(&a, &b)` on two `VecFx32`s.
    pub fn vec_dot_product(&mut self, a: [i32; 3], b: [i32; 3]) -> Result<i32, RomArmError> {
        self.write_words(SCRATCH, &a)?;
        self.write_words(SCRATCH + 12, &b)?;
        let r0 = self.call(VEC_DOT_PRODUCT, &[SCRATCH as u32, SCRATCH as u32 + 12])?;
        Ok(r0 as i32)
    }

    /// The ROM's `VEC_CrossProduct(&a, &b, &axb)` on `VecFx32`s.
    pub fn vec_cross_product(&mut self, a: [i32; 3], b: [i32; 3]) -> Result<[i32; 3], RomArmError> {
        self.write_words(SCRATCH, &a)?;
        self.write_words(SCRATCH + 12, &b)?;
        self.write_words(SCRATCH + 24, &[0; 3])?;
        self.call(
            VEC_CROSS_PRODUCT,
            &[SCRATCH as u32, SCRATCH as u32 + 12, SCRATCH as u32 + 24],
        )?;
        self.read_words::<3>(SCRATCH + 24)
    }
}
