//! Structure byte code (SBC): spec `docs/formats/nsbmd.md` §7. Decoded with the operand lengths of the game's
//! interpreter (`g3d/src/sbc_tm.c`), up to and including the first `RET` (where the game stops).

use super::{Budget, NsbmdError};
use crate::bytes;

/// Option flags (`byte & 0xE0`, `NNS_G3D_SBCFLG_000..111`).
pub const FLG_000: u8 = 0x00;
pub const FLG_001: u8 = 0x20;
pub const FLG_010: u8 = 0x40;
pub const FLG_011: u8 = 0x60;

/// One `NODEMIX` source: matrix-stack index, envelope index, weight (× 16 → fx32).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeMixEntry {
    pub stack: u8,
    pub evp: u8,
    pub weight: u8,
}

/// A decoded SBC command. `flags` is the opcode byte's bits 5-7 (`0x00`, `0x20`, ..., `0xE0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SbcCommand {
    /// 0x00.
    Nop,
    /// 0x01: ends the program.
    Ret,
    /// 0x02: ignored by the game (`sbc_tm.c:429-434`).
    Node { node: u8, visible: u8 },
    /// 0x03: `MTX_RESTORE`.
    Mtx { index: u8 },
    /// 0x04.
    Mat { flags: u8, material: u8 },
    /// 0x05.
    Shp { shape: u8 },
    /// 0x06: `[010]`/`[011]` restore `src`; multiply by the node's SRT; `[001]`/`[011]` store to `dest`.
    NodeDesc {
        flags: u8,
        node: u8,
        parent: u8,
        /// `NNSG3dSbcNodeDescFlag` (Maya segment-scale bits).
        desc_flags: u8,
        dest: Option<u8>,
        src: Option<u8>,
    },
    /// 0x07: billboard.
    Bb {
        flags: u8,
        node: u8,
        dest: Option<u8>,
        src: Option<u8>,
    },
    /// 0x08: Y-axis billboard.
    Bby {
        flags: u8,
        node: u8,
        dest: Option<u8>,
        src: Option<u8>,
    },
    /// 0x09: envelope blend into stack slot `dest`.
    NodeMix {
        dest: u8,
        entries: Vec<NodeMixEntry>,
    },
    /// 0x0A: a display list at (opcode address + `rel`), `size` bytes.
    CallDl { rel: u32, size: u32 },
    /// 0x0B: `[000]` scale by `posScale`, anything else by `invPosScale` (`sbc_tm.c:1751-1759`).
    PosScale { inverse: bool },
    /// 0x0C.
    EnvMap { material: u8, flags: u8 },
    /// 0x0D.
    PrjMap { material: u8, flags: u8 },
}

impl SbcCommand {
    /// The mnemonic.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Nop => "NOP",
            Self::Ret => "RET",
            Self::Node { .. } => "NODE",
            Self::Mtx { .. } => "MTX",
            Self::Mat { .. } => "MAT",
            Self::Shp { .. } => "SHP",
            Self::NodeDesc { .. } => "NODEDESC",
            Self::Bb { .. } => "BB",
            Self::Bby { .. } => "BBY",
            Self::NodeMix { .. } => "NODEMIX",
            Self::CallDl { .. } => "CALLDL",
            Self::PosScale { .. } => "POSSCALE",
            Self::EnvMap { .. } => "ENVMAP",
            Self::PrjMap { .. } => "PRJMAP",
        }
    }
}

/// A command with its absolute offset, opcode byte and length in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbcInstr {
    pub offset: usize,
    pub byte: u8,
    pub len: usize,
    pub cmd: SbcCommand,
}

impl std::fmt::Display for SbcInstr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let flg = self.byte >> 5;
        write!(f, "{:06x}  {}", self.offset, self.cmd.name())?;
        if flg != 0 {
            write!(f, "[{:03b}]", flg)?;
        }
        let opt = |o: Option<u8>| o.map(|v| v.to_string()).unwrap_or_else(|| "-".into());
        match &self.cmd {
            SbcCommand::Nop | SbcCommand::Ret | SbcCommand::PosScale { .. } => Ok(()),
            SbcCommand::Node { node, visible } => write!(f, " node={node} visible={visible}"),
            SbcCommand::Mtx { index } => write!(f, " index={index}"),
            SbcCommand::Mat { material, .. } => write!(f, " mat={material}"),
            SbcCommand::Shp { shape } => write!(f, " shp={shape}"),
            SbcCommand::NodeDesc {
                node,
                parent,
                desc_flags,
                dest,
                src,
                ..
            } => write!(
                f,
                " node={node} parent={parent} flags={desc_flags:#x} dest={} src={}",
                opt(*dest),
                opt(*src)
            ),
            SbcCommand::Bb {
                node, dest, src, ..
            }
            | SbcCommand::Bby {
                node, dest, src, ..
            } => write!(f, " node={node} dest={} src={}", opt(*dest), opt(*src)),
            SbcCommand::NodeMix { dest, entries } => {
                write!(f, " dest={dest}")?;
                for e in entries {
                    write!(f, " ({},{},{})", e.stack, e.evp, e.weight)?;
                }
                Ok(())
            }
            SbcCommand::CallDl { rel, size } => write!(f, " rel={rel:#x} size={size}"),
            SbcCommand::EnvMap { material, flags } | SbcCommand::PrjMap { material, flags } => {
                write!(f, " mat={material} flags={flags:#x}")
            }
        }
    }
}

/// Decodes the SBC at absolute `at` in `data` up to and including the first `RET`. Returns the commands and the
/// byte length. Bounded by `data` (the caller passes the bytes up to the model's end); each command consumes at
/// least one byte, so the command count is bounded by the length, and at most [`super::MAX_SBC_COMMANDS`]
/// are decoded.
pub fn decode(data: &[u8], at: usize) -> Result<(Vec<SbcInstr>, usize), NsbmdError> {
    decode_budgeted(data, at, &mut Budget::default())
}

/// [`decode`] charging the file-wide budget (one command at a time, before it is stored).
pub(crate) fn decode_budgeted(
    data: &[u8],
    at: usize,
    budget: &mut Budget,
) -> Result<(Vec<SbcInstr>, usize), NsbmdError> {
    let mut out = Vec::new();
    let mut p = at;
    loop {
        budget.sbc_command()?;
        let byte = bytes::u8_at(data, p).ok_or(NsbmdError::SbcNoRet { offset: at })?;
        let op = byte & 0x1F;
        let flags = byte & 0xE0;
        let b = |k: usize| bytes::u8_at(data, p + k).ok_or(NsbmdError::SbcNoRet { offset: at });
        let (cmd, len) = match op {
            0x00 => (SbcCommand::Nop, 1),
            0x01 => (SbcCommand::Ret, 1),
            0x02 => (
                SbcCommand::Node {
                    node: b(1)?,
                    visible: b(2)?,
                },
                3,
            ),
            0x03 => (SbcCommand::Mtx { index: b(1)? }, 2),
            0x04 => (
                SbcCommand::Mat {
                    flags,
                    material: b(1)?,
                },
                2,
            ),
            0x05 => (SbcCommand::Shp { shape: b(1)? }, 2),
            0x06 => {
                // `NNSi_G3dFuncSbc_NODEDESC`, `sbc_tm.c:863-968`.
                let has_src = flags == FLG_010 || flags == FLG_011;
                let has_dest = flags == FLG_001 || flags == FLG_011;
                let src = if flags == FLG_010 {
                    Some(b(4)?)
                } else if flags == FLG_011 {
                    Some(b(5)?)
                } else {
                    None
                };
                let dest = if has_dest { Some(b(4)?) } else { None };
                (
                    SbcCommand::NodeDesc {
                        flags,
                        node: b(1)?,
                        parent: b(2)?,
                        desc_flags: b(3)?,
                        dest,
                        src,
                    },
                    4 + usize::from(has_src) + usize::from(has_dest),
                )
            }
            0x07 | 0x08 => {
                // `sbc_tm.c:1004-1205` / `:1238-1453`.
                let has_src = flags == FLG_010 || flags == FLG_011;
                let has_dest = flags == FLG_001 || flags == FLG_011;
                let src = if flags == FLG_010 {
                    Some(b(2)?)
                } else if flags == FLG_011 {
                    Some(b(3)?)
                } else {
                    None
                };
                let dest = if has_dest { Some(b(2)?) } else { None };
                let node = b(1)?;
                let len = 2 + usize::from(has_src) + usize::from(has_dest);
                let cmd = if op == 0x07 {
                    SbcCommand::Bb {
                        flags,
                        node,
                        dest,
                        src,
                    }
                } else {
                    SbcCommand::Bby {
                        flags,
                        node,
                        dest,
                        src,
                    }
                };
                (cmd, len)
            }
            0x09 => {
                // `sbc_tm.c:1483-1484, 1680`.
                let dest = b(1)?;
                let n = usize::from(b(2)?);
                let mut entries = Vec::with_capacity(n);
                for k in 0..n {
                    entries.push(NodeMixEntry {
                        stack: b(3 + 3 * k)?,
                        evp: b(4 + 3 * k)?,
                        weight: b(5 + 3 * k)?,
                    });
                }
                (SbcCommand::NodeMix { dest, entries }, 3 + 3 * n)
            }
            0x0A => {
                // `sbc_tm.c:1709-1721`: two little-endian u32, unaligned.
                let w = |k: usize| -> Result<u32, NsbmdError> {
                    Ok(u32::from_le_bytes([b(k)?, b(k + 1)?, b(k + 2)?, b(k + 3)?]))
                };
                (
                    SbcCommand::CallDl {
                        rel: w(1)?,
                        size: w(5)?,
                    },
                    9,
                )
            }
            0x0B => (
                SbcCommand::PosScale {
                    inverse: flags != FLG_000,
                },
                1,
            ),
            0x0C => (
                SbcCommand::EnvMap {
                    material: b(1)?,
                    flags: b(2)?,
                },
                3,
            ),
            0x0D => (
                SbcCommand::PrjMap {
                    material: b(1)?,
                    flags: b(2)?,
                },
                3,
            ),
            _ => return Err(NsbmdError::BadSbcOpcode { offset: p, byte }),
        };
        let done = matches!(cmd, SbcCommand::Ret);
        out.push(SbcInstr {
            offset: p,
            byte,
            len,
            cmd,
        });
        p += len;
        if done {
            return Ok((out, p - at));
        }
    }
}
