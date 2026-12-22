//! Display lists: the geometry engine's packed command format (nds-3d.md §2-3) decoded to typed commands, and
//! the vertex commands assembled into primitives as the DS has them. Values stay fixed-point.

use super::{MAX_DL_COMMANDS, NsbmdError};
use crate::bytes;

/// A geometry command with its parameters. Units:
/// - positions: fx16 (1.3.12), in model units before POSSCALE;
/// - normals: signed 0.9 (value / 512), as the hardware's 10-bit fields;
/// - texture coordinates: signed 1.11.4 texels (value / 16);
/// - colours: `GXRgb` (5 bits per channel);
/// - matrices: fx32, row-major `_00..`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GxCommand {
    Nop,
    MtxMode(u32),
    MtxPush,
    MtxPop(u32),
    MtxStore(u32),
    MtxRestore(u32),
    MtxIdentity,
    // Matrix payloads are boxed so that the enum stays 16 bytes (a list is mostly NOPs and vertices).
    MtxLoad4x4(Box<[i32; 16]>),
    MtxLoad4x3(Box<[i32; 12]>),
    MtxMult4x4(Box<[i32; 16]>),
    MtxMult4x3(Box<[i32; 12]>),
    MtxMult3x3(Box<[i32; 9]>),
    MtxScale(Box<[i32; 3]>),
    MtxTrans(Box<[i32; 3]>),
    /// `GXRgb` (bits 0-14 of the parameter).
    Color(u16),
    /// Signed 0.9 x, y, z.
    Normal([i16; 3]),
    /// 1.11.4 s, t.
    TexCoord([i16; 2]),
    /// fx16 x, y, z.
    Vtx16([i16; 3]),
    /// Signed 3.6 per axis, already converted to fx16 (value × 64).
    Vtx10([i16; 3]),
    /// fx16 x, y (z kept).
    VtxXY([i16; 2]),
    /// fx16 x, z (y kept).
    VtxXZ([i16; 2]),
    /// fx16 y, z (x kept).
    VtxYZ([i16; 2]),
    /// Signed 10-bit differences in fx16 units (1/4096), added to the previous vertex.
    VtxDiff([i16; 3]),
    PolygonAttr(u32),
    TexImageParam(u32),
    TexPlttBase(u32),
    DifAmb(u32),
    SpeEmi(u32),
    LightVector(u32),
    LightColor(u32),
    Shininess(Box<[u32; 32]>),
    /// Primitive type (parameter bits 0-1).
    BeginVtxs(u8),
    EndVtxs,
    SwapBuffers(u32),
    Viewport(u32),
    BoxTest(Box<[u32; 3]>),
    PosTest([u32; 2]),
    VecTest(u32),
}

/// Parameter word count of a geometry opcode (`sdk/gx/g3.h:140-236`), `None` if the opcode is invalid.
pub fn param_count(op: u8) -> Option<usize> {
    Some(match op {
        0x00 => 0,
        0x10 => 1,
        0x11 => 0,
        0x12..=0x14 => 1,
        0x15 => 0,
        0x16 => 16,
        0x17 => 12,
        0x18 => 16,
        0x19 => 12,
        0x1A => 9,
        0x1B | 0x1C => 3,
        0x20..=0x22 => 1,
        0x23 => 2,
        0x24..=0x28 => 1,
        0x29..=0x2B => 1,
        0x30..=0x33 => 1,
        0x34 => 32,
        0x40 => 1,
        0x41 => 0,
        0x50 | 0x60 => 1,
        0x70 => 3,
        0x71 => 2,
        0x72 => 1,
        _ => return None,
    })
}

/// The command name (as in `G3OP_*`).
pub fn op_name(op: u8) -> &'static str {
    match op {
        0x00 => "NOP",
        0x10 => "MTX_MODE",
        0x11 => "MTX_PUSH",
        0x12 => "MTX_POP",
        0x13 => "MTX_STORE",
        0x14 => "MTX_RESTORE",
        0x15 => "MTX_IDENTITY",
        0x16 => "MTX_LOAD_4x4",
        0x17 => "MTX_LOAD_4x3",
        0x18 => "MTX_MULT_4x4",
        0x19 => "MTX_MULT_4x3",
        0x1A => "MTX_MULT_3x3",
        0x1B => "MTX_SCALE",
        0x1C => "MTX_TRANS",
        0x20 => "COLOR",
        0x21 => "NORMAL",
        0x22 => "TEXCOORD",
        0x23 => "VTX_16",
        0x24 => "VTX_10",
        0x25 => "VTX_XY",
        0x26 => "VTX_XZ",
        0x27 => "VTX_YZ",
        0x28 => "VTX_DIFF",
        0x29 => "POLYGON_ATTR",
        0x2A => "TEXIMAGE_PARAM",
        0x2B => "TEXPLTT_BASE",
        0x30 => "DIF_AMB",
        0x31 => "SPE_EMI",
        0x32 => "LIGHT_VECTOR",
        0x33 => "LIGHT_COLOR",
        0x34 => "SHININESS",
        0x40 => "BEGIN_VTXS",
        0x41 => "END_VTXS",
        0x50 => "SWAP_BUFFERS",
        0x60 => "VIEWPORT",
        0x70 => "BOX_TEST",
        0x71 => "POS_TEST",
        0x72 => "VEC_TEST",
        _ => "?",
    }
}

impl GxCommand {
    /// The opcode.
    pub fn opcode(&self) -> u8 {
        match self {
            Self::Nop => 0x00,
            Self::MtxMode(_) => 0x10,
            Self::MtxPush => 0x11,
            Self::MtxPop(_) => 0x12,
            Self::MtxStore(_) => 0x13,
            Self::MtxRestore(_) => 0x14,
            Self::MtxIdentity => 0x15,
            Self::MtxLoad4x4(_) => 0x16,
            Self::MtxLoad4x3(_) => 0x17,
            Self::MtxMult4x4(_) => 0x18,
            Self::MtxMult4x3(_) => 0x19,
            Self::MtxMult3x3(_) => 0x1A,
            Self::MtxScale(_) => 0x1B,
            Self::MtxTrans(_) => 0x1C,
            Self::Color(_) => 0x20,
            Self::Normal(_) => 0x21,
            Self::TexCoord(_) => 0x22,
            Self::Vtx16(_) => 0x23,
            Self::Vtx10(_) => 0x24,
            Self::VtxXY(_) => 0x25,
            Self::VtxXZ(_) => 0x26,
            Self::VtxYZ(_) => 0x27,
            Self::VtxDiff(_) => 0x28,
            Self::PolygonAttr(_) => 0x29,
            Self::TexImageParam(_) => 0x2A,
            Self::TexPlttBase(_) => 0x2B,
            Self::DifAmb(_) => 0x30,
            Self::SpeEmi(_) => 0x31,
            Self::LightVector(_) => 0x32,
            Self::LightColor(_) => 0x33,
            Self::Shininess(_) => 0x34,
            Self::BeginVtxs(_) => 0x40,
            Self::EndVtxs => 0x41,
            Self::SwapBuffers(_) => 0x50,
            Self::Viewport(_) => 0x60,
            Self::BoxTest(_) => 0x70,
            Self::PosTest(_) => 0x71,
            Self::VecTest(_) => 0x72,
        }
    }

    pub fn name(&self) -> &'static str {
        op_name(self.opcode())
    }
}

/// Sign-extends the low `bits` bits of `v`.
fn sext(v: u32, bits: u32) -> i16 {
    let shift = 32 - bits;
    (((v << shift) as i32) >> shift) as i16
}

fn lo16(v: u32) -> i16 {
    v as u16 as i16
}

fn hi16(v: u32) -> i16 {
    (v >> 16) as u16 as i16
}

fn arr<const N: usize>(p: &[u32]) -> Box<[i32; N]> {
    let mut out = Box::new([0i32; N]);
    for (o, &v) in out.iter_mut().zip(p) {
        *o = v as i32;
    }
    out
}

fn build(op: u8, p: &[u32]) -> GxCommand {
    let w = |i: usize| p.get(i).copied().unwrap_or(0);
    match op {
        0x10 => GxCommand::MtxMode(w(0)),
        0x11 => GxCommand::MtxPush,
        0x12 => GxCommand::MtxPop(w(0)),
        0x13 => GxCommand::MtxStore(w(0)),
        0x14 => GxCommand::MtxRestore(w(0)),
        0x15 => GxCommand::MtxIdentity,
        0x16 => GxCommand::MtxLoad4x4(arr(p)),
        0x17 => GxCommand::MtxLoad4x3(arr(p)),
        0x18 => GxCommand::MtxMult4x4(arr(p)),
        0x19 => GxCommand::MtxMult4x3(arr(p)),
        0x1A => GxCommand::MtxMult3x3(arr(p)),
        0x1B => GxCommand::MtxScale(arr(p)),
        0x1C => GxCommand::MtxTrans(arr(p)),
        0x20 => GxCommand::Color((w(0) & 0x7FFF) as u16),
        0x21 => GxCommand::Normal([sext(w(0), 10), sext(w(0) >> 10, 10), sext(w(0) >> 20, 10)]),
        0x22 => GxCommand::TexCoord([lo16(w(0)), hi16(w(0))]),
        0x23 => GxCommand::Vtx16([lo16(w(0)), hi16(w(0)), lo16(w(1))]),
        0x24 => GxCommand::Vtx10([
            sext(w(0), 10).wrapping_shl(6),
            sext(w(0) >> 10, 10).wrapping_shl(6),
            sext(w(0) >> 20, 10).wrapping_shl(6),
        ]),
        0x25 => GxCommand::VtxXY([lo16(w(0)), hi16(w(0))]),
        0x26 => GxCommand::VtxXZ([lo16(w(0)), hi16(w(0))]),
        0x27 => GxCommand::VtxYZ([lo16(w(0)), hi16(w(0))]),
        0x28 => GxCommand::VtxDiff([sext(w(0), 10), sext(w(0) >> 10, 10), sext(w(0) >> 20, 10)]),
        0x29 => GxCommand::PolygonAttr(w(0)),
        0x2A => GxCommand::TexImageParam(w(0)),
        0x2B => GxCommand::TexPlttBase(w(0)),
        0x30 => GxCommand::DifAmb(w(0)),
        0x31 => GxCommand::SpeEmi(w(0)),
        0x32 => GxCommand::LightVector(w(0)),
        0x33 => GxCommand::LightColor(w(0)),
        0x34 => {
            let mut t = [0u32; 32];
            for (o, &v) in t.iter_mut().zip(p) {
                *o = v;
            }
            GxCommand::Shininess(Box::new(t))
        }
        0x40 => GxCommand::BeginVtxs((w(0) & 3) as u8),
        0x41 => GxCommand::EndVtxs,
        0x50 => GxCommand::SwapBuffers(w(0)),
        0x60 => GxCommand::Viewport(w(0)),
        0x70 => GxCommand::BoxTest(Box::new([w(0), w(1), w(2)])),
        0x71 => GxCommand::PosTest([w(0), w(1)]),
        0x72 => GxCommand::VecTest(w(0)),
        _ => GxCommand::Nop,
    }
}

/// A command with the absolute offset of its packed opcode word and its slot (0-3) in it. 24 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GxInstr {
    pub word_offset: u32,
    pub slot: u8,
    pub cmd: GxCommand,
}

/// Streams a packed display list one command at a time (no allocation per command beyond boxed matrix
/// payloads). Stops after the first error. At most [`MAX_DL_COMMANDS`] commands.
pub struct GxReader<'a> {
    dl: &'a [u8],
    base: usize,
    words: usize,
    /// Next word to read.
    i: usize,
    ops: u32,
    /// Next slot of `ops`; 4 = read a new opcode word.
    slot: u8,
    word_offset: u32,
    count: usize,
    packets: usize,
    done: bool,
}

impl<'a> GxReader<'a> {
    /// `dl` is the list's bytes, `base` its absolute offset (for messages and [`GxInstr::word_offset`]). The
    /// list must be a whole number of words.
    pub fn new(dl: &'a [u8], base: usize) -> Result<Self, NsbmdError> {
        if !dl.len().is_multiple_of(4) {
            return Err(NsbmdError::Invalid {
                what: "display list",
                reason: format!("length {} at {base:#x} is not a multiple of 4", dl.len()),
            });
        }
        Ok(Self {
            dl,
            base,
            words: dl.len() / 4,
            i: 0,
            ops: 0,
            slot: 4,
            word_offset: 0,
            count: 0,
            packets: 0,
            done: false,
        })
    }

    /// Packed opcode words read so far.
    pub fn packets(&self) -> usize {
        self.packets
    }

    fn word(&self, i: usize) -> u32 {
        bytes::u32_at(self.dl, 4 * i).unwrap_or(0)
    }

    fn step(&mut self) -> Option<Result<GxInstr, NsbmdError>> {
        if self.slot >= 4 {
            if self.i >= self.words {
                return None;
            }
            self.ops = self.word(self.i);
            let offset = self
                .i
                .checked_mul(4)
                .and_then(|o| o.checked_add(self.base))
                .and_then(|o| u32::try_from(o).ok());
            let Some(offset) = offset else {
                return Some(Err(NsbmdError::Invalid {
                    what: "display list",
                    reason: format!(
                        "offset of word {} past {:#x} does not fit 32 bits",
                        self.i, self.base
                    ),
                }));
            };
            self.word_offset = offset;
            self.i += 1;
            self.packets += 1;
            self.slot = 0;
        }
        let slot = self.slot;
        self.slot += 1;
        let op = (self.ops >> (8 * u32::from(slot))) as u8;
        let offset = self.word_offset as usize;
        let Some(n) = param_count(op) else {
            return Some(Err(NsbmdError::BadGxOpcode { offset, opcode: op }));
        };
        let left = self.words - self.i;
        if n > left {
            return Some(Err(NsbmdError::GxTruncated {
                offset,
                opcode: op,
                needed: n,
                left,
            }));
        }
        if self.count >= MAX_DL_COMMANDS {
            return Some(Err(NsbmdError::LimitExceeded {
                what: "display-list commands",
                limit: MAX_DL_COMMANDS,
            }));
        }
        self.count += 1;
        let mut params = [0u32; 32];
        for (k, p) in params.iter_mut().take(n).enumerate() {
            *p = self.word(self.i + k);
        }
        self.i += n;
        Some(Ok(GxInstr {
            word_offset: self.word_offset,
            slot,
            cmd: build(op, &params[..n]),
        }))
    }
}

impl Iterator for GxReader<'_> {
    type Item = Result<GxInstr, NsbmdError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let r = self.step();
        if !matches!(r, Some(Ok(_))) {
            self.done = true;
        }
        r
    }
}

/// A decoded display list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayList {
    pub commands: Vec<GxInstr>,
    /// Packed opcode words read.
    pub packets: usize,
    /// Bytes consumed (= the list's length: decoding stops only at its end).
    pub len: usize,
    /// Whether the last word of the list is an all-zero opcode word (the ROM's lists all end so).
    pub ends_with_zero_word: bool,
}

/// Decodes a packed display list (`dl` is the list's bytes; `base` its absolute offset, for messages).
/// Every opcode word is followed by the parameters of its opcodes in order (nds-3d.md §2). The list must
/// be a whole number of words and every parameter must be inside it.
pub fn decode(dl: &[u8], base: usize) -> Result<DisplayList, NsbmdError> {
    let mut reader = GxReader::new(dl, base)?;
    let mut commands = Vec::new();
    for c in reader.by_ref() {
        commands.push(c?);
    }
    let words = dl.len() / 4;
    let ends_with_zero_word = words > 0 && bytes::u32_at(dl, 4 * (words - 1)).unwrap_or(1) == 0;
    Ok(DisplayList {
        commands,
        packets: reader.packets(),
        len: dl.len(),
        ends_with_zero_word,
    })
}

/// Primitive type (`GXBegin`, `sdk/gx/g3.h:277-284`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PrimitiveKind {
    Triangles,
    Quads,
    TriangleStrip,
    QuadStrip,
}

impl PrimitiveKind {
    pub fn from_raw(v: u8) -> Self {
        match v & 3 {
            0 => Self::Triangles,
            1 => Self::Quads,
            2 => Self::TriangleStrip,
            _ => Self::QuadStrip,
        }
    }
}

/// Which command last set the vertex colour (hw: COLOR sets it, NORMAL computes it from the lights).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSource {
    /// Neither in this list so far: the colour from before the list (DIF_AMB with the vertex-colour flag, or an
    /// earlier list).
    Inherited,
    Color,
    Normal,
}

/// A vertex as the engine receives it. Position in fx16 model units (before POSSCALE and the matrices).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vertex {
    /// fx16 x, y, z.
    pub position: [i16; 3],
    /// Last NORMAL in this list (signed 0.9), if any.
    pub normal: Option<[i16; 3]>,
    /// Last COLOR in this list (`GXRgb`), if any.
    pub color: Option<u16>,
    /// Which of the two determines the vertex colour.
    pub color_source: ColorSource,
    /// Last TEXCOORD (1.11.4) in this list, if any.
    pub texcoord: Option<[i16; 2]>,
}

/// A primitive as the display list sends it: the vertices between one BEGIN_VTXS and the next (END_VTXS has
/// no effect, hw).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Primitive {
    pub kind: PrimitiveKind,
    pub vertices: Vec<Vertex>,
}

impl Primitive {
    /// Triangles as vertex-index triples with the DS's facing (nds-3d.md §3): triangle lists by 3; quads by 4
    /// split (0,1,2), (0,2,3); triangle strips with the first two swapped for odd triangles; quad strips as
    /// (v0,v1,v3,v2), (v2,v3,v5,v4), … then split. Incomplete trailing vertices are dropped (hw ignores them).
    pub fn triangles(&self) -> Vec<[usize; 3]> {
        let n = self.vertices.len();
        let mut out = Vec::new();
        match self.kind {
            PrimitiveKind::Triangles => {
                for k in 0..n / 3 {
                    out.push([3 * k, 3 * k + 1, 3 * k + 2]);
                }
            }
            PrimitiveKind::Quads => {
                for k in 0..n / 4 {
                    let b = 4 * k;
                    out.push([b, b + 1, b + 2]);
                    out.push([b, b + 2, b + 3]);
                }
            }
            PrimitiveKind::TriangleStrip => {
                for k in 0..n.saturating_sub(2) {
                    if k % 2 == 0 {
                        out.push([k, k + 1, k + 2]);
                    } else {
                        out.push([k + 1, k, k + 2]);
                    }
                }
            }
            PrimitiveKind::QuadStrip => {
                let mut k = 0;
                while k + 3 < n {
                    // quad (k, k+1, k+3, k+2)
                    out.push([k, k + 1, k + 3]);
                    out.push([k, k + 3, k + 2]);
                    k += 2;
                }
            }
        }
        out
    }
}

/// A display list's primitives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Primitives {
    pub primitives: Vec<Primitive>,
    /// Vertex commands before the first BEGIN_VTXS (not part of any primitive).
    pub vertices_outside: usize,
    /// Commands that change state the primitives do not record (material, light commands), by opcode.
    pub other_commands: Vec<u8>,
}

/// Assembles the vertex commands into primitives. Matrix commands are rejected
/// ([`NsbmdError::GxUnsupported`]): their effect on vertices needs the renderer's matrix state (the ROM's
/// lists have none). "Previous vertex" for VTX_XY/XZ/YZ/DIFF starts at (0, 0, 0) at the list's start.
pub fn assemble(dl: &DisplayList) -> Result<Primitives, NsbmdError> {
    assemble_commands(dl.commands.iter().map(|c| Ok(&c.cmd)))
}

/// [`assemble`] straight from a list's bytes, streaming the commands through a [`GxReader`] (nothing per
/// command is kept; at most [`MAX_DL_COMMANDS`]).
pub fn assemble_bytes(dl: &[u8], base: usize) -> Result<Primitives, NsbmdError> {
    assemble_commands(GxReader::new(dl, base)?.map(|r| r.map(|i| i.cmd)))
}

fn assemble_commands<C: std::borrow::Borrow<GxCommand>>(
    commands: impl Iterator<Item = Result<C, NsbmdError>>,
) -> Result<Primitives, NsbmdError> {
    let mut out = Primitives::default();
    let mut pos = [0i16; 3];
    let mut normal = None;
    let mut color = None;
    let mut source = ColorSource::Inherited;
    let mut texcoord = None;
    let mut current: Option<Primitive> = None;
    for cmd in commands {
        let cmd = cmd?;
        let cmd: &GxCommand = cmd.borrow();
        let new_pos = match cmd {
            GxCommand::Vtx16(v) | GxCommand::Vtx10(v) => Some(*v),
            GxCommand::VtxXY([x, y]) => Some([*x, *y, pos[2]]),
            GxCommand::VtxXZ([x, z]) => Some([*x, pos[1], *z]),
            GxCommand::VtxYZ([y, z]) => Some([pos[0], *y, *z]),
            GxCommand::VtxDiff([dx, dy, dz]) => Some([
                pos[0].wrapping_add(*dx),
                pos[1].wrapping_add(*dy),
                pos[2].wrapping_add(*dz),
            ]),
            GxCommand::Nop | GxCommand::EndVtxs => None,
            GxCommand::Color(c) => {
                color = Some(*c);
                source = ColorSource::Color;
                None
            }
            GxCommand::Normal(n) => {
                normal = Some(*n);
                source = ColorSource::Normal;
                None
            }
            GxCommand::TexCoord(t) => {
                texcoord = Some(*t);
                None
            }
            GxCommand::BeginVtxs(k) => {
                if let Some(p) = current.take() {
                    out.primitives.push(p);
                }
                current = Some(Primitive {
                    kind: PrimitiveKind::from_raw(*k),
                    vertices: Vec::new(),
                });
                None
            }
            GxCommand::MtxMode(_)
            | GxCommand::MtxPush
            | GxCommand::MtxPop(_)
            | GxCommand::MtxStore(_)
            | GxCommand::MtxRestore(_)
            | GxCommand::MtxIdentity
            | GxCommand::MtxLoad4x4(_)
            | GxCommand::MtxLoad4x3(_)
            | GxCommand::MtxMult4x4(_)
            | GxCommand::MtxMult4x3(_)
            | GxCommand::MtxMult3x3(_)
            | GxCommand::MtxScale(_)
            | GxCommand::MtxTrans(_) => return Err(NsbmdError::GxUnsupported(cmd.name())),
            other => {
                out.other_commands.push(other.opcode());
                None
            }
        };
        if let Some(p) = new_pos {
            pos = p;
            let v = Vertex {
                position: p,
                normal,
                color,
                color_source: source,
                texcoord,
            };
            match current.as_mut() {
                Some(prim) => prim.vertices.push(v),
                None => out.vertices_outside += 1,
            }
        }
    }
    if let Some(p) = current.take() {
        out.primitives.push(p);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn packed_decode_and_assemble() {
        // BEGIN(tri strip), TEXCOORD, VTX_16, VTX_XY | VTX_DIFF, NORMAL, VTX_10, END
        let dl = le(&[
            0x2322_2240,
            2,           // BEGIN param: strip
            0x0010_0020, // TEXCOORD s=0x20 t=0x10
            0x0010_0020, // second TEXCOORD
            0x2000_1000, // VTX_16 x=0x1000 y=0x2000
            0x0000_F000, // z=-0x1000
            0x4124_2128,
            (1 & 0x3FF) | ((0x3FF & 0x3FF) << 10), // VTX_DIFF dx=1 dy=-1 dz=0
            0x1FF,                                 // NORMAL x=511
            (1 << 20) | 2,                         // VTX_10 x=2 z=1
        ]);
        let d = decode(&dl, 0x100).unwrap();
        assert_eq!(d.packets, 2);
        let names: Vec<_> = d.commands.iter().map(|c| c.cmd.name()).collect();
        assert_eq!(
            names,
            [
                "BEGIN_VTXS",
                "TEXCOORD",
                "TEXCOORD",
                "VTX_16",
                "VTX_DIFF",
                "NORMAL",
                "VTX_10",
                "END_VTXS"
            ]
        );
        let p = assemble(&d).unwrap();
        assert_eq!(p.primitives.len(), 1);
        let v = &p.primitives[0].vertices;
        assert_eq!(v[0].position, [0x1000, 0x2000, -0x1000]);
        assert_eq!(v[0].texcoord, Some([0x20, 0x10]));
        assert_eq!(v[1].position, [0x1001, 0x1FFF, -0x1000]);
        assert_eq!(v[2].position, [2 << 6, 0, 1 << 6]);
        assert_eq!(v[2].normal, Some([511, 0, 0]));
        assert_eq!(v[2].color_source, ColorSource::Normal);
        assert_eq!(p.primitives[0].triangles(), vec![[0, 1, 2]]);
    }

    #[test]
    fn rejects_bad_opcode_and_truncation() {
        assert!(matches!(
            decode(&le(&[0x0000_0001]), 0),
            Err(NsbmdError::BadGxOpcode { opcode: 1, .. })
        ));
        assert!(matches!(
            decode(&le(&[0x0000_0016, 1, 2]), 0),
            Err(NsbmdError::GxTruncated { .. })
        ));
        assert!(decode(&[0, 0, 0], 0).is_err());
    }

    #[test]
    fn strip_winding() {
        let v = Vertex {
            position: [0; 3],
            normal: None,
            color: None,
            color_source: ColorSource::Inherited,
            texcoord: None,
        };
        let p = Primitive {
            kind: PrimitiveKind::TriangleStrip,
            vertices: vec![v; 5],
        };
        assert_eq!(p.triangles(), vec![[0, 1, 2], [2, 1, 3], [2, 3, 4]]);
        let q = Primitive {
            kind: PrimitiveKind::QuadStrip,
            vertices: vec![v; 6],
        };
        assert_eq!(
            q.triangles(),
            vec![[0, 1, 3], [0, 3, 2], [2, 3, 5], [2, 5, 4]]
        );
    }
}
