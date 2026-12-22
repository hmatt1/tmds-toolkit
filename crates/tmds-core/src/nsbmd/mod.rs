//! NitroSystem model files (`.nsbmd`) as TrackMania DS loads and draws them. Spec: `docs/formats/nsbmd.md`
//! (format, the game's loading) and `docs/formats/nds-3d.md` (what the commands do).
//!
//! - [`Nsbmd::parse`]: file header, `MDL0` (models, nodes, SBC, materials, shapes) and `TEX0` (textures,
//!   palettes), every offset and count bounds-checked.
//! - [`sbc`]: the structure byte code as typed commands, and [`Model::draw_list`], which runs it with the
//!   game's `sbc_tm.c` semantics (MAT skipping, transparent materials, texture-matrix flag persistence).
//! - [`gx`]: display lists as typed geometry commands and as primitives (fixed-point vertices).
//! - [`tex`]: texel formats decoded to RGBA8.
//! - [`bind`]: material → texture/palette binding as the game does it, as a pure function over loaded files.
//! - [`Nsbmd::accounting`]: L1 byte accounting (every byte is a structure or zero padding).
//! - [`float`]: the only place where fixed-point values become `f32` (for renderers).
//!
//! All positions, normals, texture coordinates, colours and matrices stay in the DS's fixed-point formats; see
//! the field docs for each format.
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), tmds_core::nsbmd::NsbmdError> {
//! let file = tmds_core::nsbmd::Nsbmd::parse(bytes)?;
//! let model = file.model()?;
//! for item in model.draw_list()? {
//!     let Some(shape) = item.shape() else { continue };
//!     let prims = model.shape_primitives(&file, shape)?;
//!     println!("shape {shape} material {:?}: {} primitives", item.material, prims.primitives.len());
//! }
//! # Ok(()) }
//! ```

mod account;
pub mod bind;
mod dict;
pub mod float;
pub mod gx;
mod model;
pub mod sbc;
pub mod tex;
pub mod texmtx;

pub use account::{Accounting, Region, RegionKind};
pub use dict::{Dict, ResName, TreeNode};
pub use model::{
    BindingEntry, DrawItem, DrawSource, EnvMapInfo, EvpMtx, MatFlag, Material, MaterialBlock,
    MatrixOp, Model, ModelInfo, Node, NodeRotation, Shape, ShapeBlock, ShapeFlag, SrtFlag,
    TexMtxState,
};
pub use tex::{PaletteEntry, Tex0, TexFormat, TextureEntry};

use crate::bytes;

/// `"BMD0"` (`NNS_G3D_SIGNATURE_NSBMD`).
pub const SIGNATURE: [u8; 4] = *b"BMD0";
/// The only version `NNS_G3dGetMdlSet` accepts: `2 | (0 << 8)`.
pub const VERSION: u16 = 0x0002;
// Limits. Each is a documented constant far above the ROM's maximum (in brackets: the maximum over all 1747
// ROM files, asserted by `tests/nsbmd_corpus.rs`), enforced before the work or allocation it guards, and
// reported as `NsbmdError::LimitExceeded`.

/// Commands (opcodes, NOPs included) decoded from one display list [ROM: 12 844].
pub const MAX_DL_COMMANDS: usize = 1 << 18;
/// SBC commands decoded per file, over all models [ROM: 39].
pub const MAX_SBC_COMMANDS: usize = 16_384;
/// Dictionary entries (models, nodes, materials, shapes, bindings, textures, palettes) per file: every parsed
/// structure hangs off one [ROM: 84].
pub const MAX_STRUCTURES: usize = 16_384;
/// Draws in one [`Model::draw_list`] [ROM: 17].
pub const MAX_DRAWS: usize = 4096;
/// Matrix operations in one draw's [`DrawItem::matrix`] chain [ROM: 2].
pub const MAX_MATRIX_OPS: usize = 64;
/// Textures one viewer/converter may decode for one model (own `TEX0`, bound textures and a gallery
/// together) through a [`tex::DecodeBudget`] [ROM: 40 in one `TEX0`].
pub const MAX_DECODED_TEXTURES: usize = 512;
/// Texels (width × height) decoded through one [`tex::DecodeBudget`] [ROM: 364 608 in one `TEX0`]. A decoded
/// texel costs 8 bytes ([`tex::DecodedTexture`]: RGBA8 + [`tex::Texel5`]), so this is 32 MiB.
pub const MAX_DECODED_TEXELS: usize = 4 * 1024 * 1024;

/// The file-wide parse budget (dictionary entries and SBC commands), charged before allocating.
#[derive(Debug, Default)]
pub(crate) struct Budget {
    structures: usize,
    sbc: usize,
}

impl Budget {
    pub fn structures(&mut self, n: usize) -> Result<(), NsbmdError> {
        self.structures = self.structures.saturating_add(n);
        if self.structures > MAX_STRUCTURES {
            return Err(NsbmdError::LimitExceeded {
                what: "dictionary entries in one file",
                limit: MAX_STRUCTURES,
            });
        }
        Ok(())
    }

    pub fn sbc_command(&mut self) -> Result<(), NsbmdError> {
        self.sbc += 1;
        if self.sbc > MAX_SBC_COMMANDS {
            return Err(NsbmdError::LimitExceeded {
                what: "SBC commands in one file",
                limit: MAX_SBC_COMMANDS,
            });
        }
        Ok(())
    }
}

/// Errors from parsing or decoding a model file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NsbmdError {
    #[error("{what}: {len} bytes at {offset:#x} are past the end of the data ({size} bytes)")]
    OutOfBounds {
        what: &'static str,
        offset: usize,
        len: usize,
        size: usize,
    },
    #[error("{what}: offset {offset:#x} is not a multiple of {align}")]
    Misaligned {
        what: &'static str,
        offset: usize,
        align: usize,
    },
    #[error("{what}: {field} at {offset:#x} is {found:#x}, expected {expected:#x}")]
    BadValue {
        what: &'static str,
        field: &'static str,
        offset: usize,
        found: u64,
        expected: u64,
    },
    #[error("{what}: {reason}")]
    Invalid { what: &'static str, reason: String },
    #[error("{what}: index {index} is out of range ({count} entries)")]
    IndexOutOfRange {
        what: &'static str,
        index: usize,
        count: usize,
    },
    #[error(
        "SBC at {offset:#x}: opcode byte {byte:#04x} has no handler in the game (only 0x00-0x0D)"
    )]
    BadSbcOpcode { offset: usize, byte: u8 },
    #[error("SBC at {offset:#x}: no RET before the end of the model")]
    SbcNoRet { offset: usize },
    #[error("display list at {offset:#x}: opcode {opcode:#04x} is not a geometry command")]
    BadGxOpcode { offset: usize, opcode: u8 },
    #[error(
        "display list at {offset:#x}: {opcode:#04x} needs {needed} parameter words, {left} left"
    )]
    GxTruncated {
        offset: usize,
        opcode: u8,
        needed: usize,
        left: usize,
    },
    #[error(
        "display list: {0} cannot be turned into primitives (matrix commands are not supported)"
    )]
    GxUnsupported(&'static str),
    #[error("limit exceeded: more than {limit} {what}")]
    LimitExceeded { what: &'static str, limit: usize },
}

/// Bounds-checked reads over a byte slice with absolute offsets and typed errors.
#[derive(Clone, Copy)]
pub(crate) struct Reader<'a> {
    pub data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    fn oob(&self, what: &'static str, offset: usize, len: usize) -> NsbmdError {
        NsbmdError::OutOfBounds {
            what,
            offset,
            len,
            size: self.data.len(),
        }
    }

    pub fn bytes(
        &self,
        offset: usize,
        len: usize,
        what: &'static str,
    ) -> Result<&'a [u8], NsbmdError> {
        bytes::slice(self.data, offset, len).ok_or_else(|| self.oob(what, offset, len))
    }

    pub fn array<const N: usize>(
        &self,
        offset: usize,
        what: &'static str,
    ) -> Result<[u8; N], NsbmdError> {
        bytes::array::<N>(self.data, offset).ok_or_else(|| self.oob(what, offset, N))
    }

    pub fn u8(&self, offset: usize, what: &'static str) -> Result<u8, NsbmdError> {
        bytes::u8_at(self.data, offset).ok_or_else(|| self.oob(what, offset, 1))
    }

    pub fn u16(&self, offset: usize, what: &'static str) -> Result<u16, NsbmdError> {
        bytes::u16_at(self.data, offset).ok_or_else(|| self.oob(what, offset, 2))
    }

    pub fn i16(&self, offset: usize, what: &'static str) -> Result<i16, NsbmdError> {
        self.u16(offset, what).map(|v| v as i16)
    }

    pub fn u32(&self, offset: usize, what: &'static str) -> Result<u32, NsbmdError> {
        bytes::u32_at(self.data, offset).ok_or_else(|| self.oob(what, offset, 4))
    }

    pub fn i32(&self, offset: usize, what: &'static str) -> Result<i32, NsbmdError> {
        self.u32(offset, what).map(|v| v as i32)
    }

    pub fn aligned(
        &self,
        offset: usize,
        align: usize,
        what: &'static str,
    ) -> Result<(), NsbmdError> {
        if offset.is_multiple_of(align) {
            Ok(())
        } else {
            Err(NsbmdError::Misaligned {
                what,
                offset,
                align,
            })
        }
    }
}

/// `offset + add` without overflow.
pub(crate) fn add(offset: usize, add: u32, what: &'static str) -> Result<usize, NsbmdError> {
    offset
        .checked_add(bytes::usize_from(add))
        .ok_or(NsbmdError::Invalid {
            what,
            reason: format!("offset {offset:#x} + {add:#x} overflows"),
        })
}

/// The file header (`NNSG3dResFileHeader`, spec §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHeader {
    pub signature: [u8; 4],
    pub byte_order: u16,
    pub version: u16,
    pub file_size: u32,
    pub header_size: u16,
    pub data_blocks: u16,
    /// Block offsets, from the file start.
    pub block_offsets: Vec<u32>,
}

/// A data block header (`NNSG3dResDataBlockHeader`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockHeader {
    pub kind: [u8; 4],
    /// Bytes, including the 8-byte header.
    pub size: u32,
    /// Absolute offset.
    pub offset: usize,
}

/// A parsed `.nsbmd` file. Owns its bytes, so display lists and texels can be decoded later.
#[derive(Debug, Clone)]
pub struct Nsbmd {
    data: Vec<u8>,
    pub header: FileHeader,
    /// `MDL0` block header.
    pub mdl0: BlockHeader,
    /// The model-set dictionary (`NNSG3dResMdlSet.dict`); entry data = model offset from the `MDL0` block.
    pub model_dict: Dict,
    /// Models in dictionary order.
    pub models: Vec<Model>,
    /// The `TEX0` block, if the file has one.
    pub tex0: Option<Tex0>,
}

impl Nsbmd {
    /// Parses a whole file. Checks the decoder rules of spec §3 (signature, byte order, version, file size,
    /// header size, 1 or 2 blocks `MDL0` then `TEX0` following the table back to back, ending at the file's end)
    /// and every offset and count it follows. The game itself checks none of the header fields but reads the
    /// blocks exactly in this layout, so a file rejected here would not load correctly in the game either.
    pub fn parse(bytes: &[u8]) -> Result<Self, NsbmdError> {
        let r = Reader::new(bytes);
        let what = "file header";
        let signature = r.array::<4>(0, what)?;
        if signature != SIGNATURE {
            return Err(NsbmdError::BadValue {
                what,
                field: "signature",
                offset: 0,
                found: u64::from(u32::from_le_bytes(signature)),
                expected: u64::from(u32::from_le_bytes(SIGNATURE)),
            });
        }
        let byte_order = r.u16(4, what)?;
        let version = r.u16(6, what)?;
        let file_size = r.u32(8, what)?;
        let header_size = r.u16(12, what)?;
        let data_blocks = r.u16(14, what)?;
        let check = |field, offset, found: u64, expected: u64| {
            if found == expected {
                Ok(())
            } else {
                Err(NsbmdError::BadValue {
                    what,
                    field,
                    offset,
                    found,
                    expected,
                })
            }
        };
        check("byteOrder", 4, byte_order.into(), 0xFEFF)?;
        check("version", 6, version.into(), VERSION.into())?;
        check("fileSize", 8, file_size.into(), bytes.len() as u64)?;
        check("headerSize", 12, header_size.into(), 16)?;
        if !(1..=2).contains(&data_blocks) {
            return Err(NsbmdError::BadValue {
                what,
                field: "dataBlocks",
                offset: 14,
                found: data_blocks.into(),
                expected: 2,
            });
        }
        let mut block_offsets = Vec::with_capacity(usize::from(data_blocks));
        for i in 0..usize::from(data_blocks) {
            block_offsets.push(r.u32(16 + 4 * i, "block offset table")?);
        }
        let header = FileHeader {
            signature,
            byte_order,
            version,
            file_size,
            header_size,
            data_blocks,
            block_offsets,
        };

        // The game reads the blocks right after the table, one after the other (spec §3).
        let mut blocks = Vec::new();
        let mut at = 16 + 4 * usize::from(data_blocks);
        for (i, &ofs) in header.block_offsets.iter().enumerate() {
            let what = "block";
            check("block offset", 16 + 4 * i, ofs.into(), at as u64)?;
            r.aligned(at, 4, what)?;
            let kind = r.array::<4>(at, what)?;
            let size = r.u32(at + 4, what)?;
            let expected: &[u8; 4] = if i == 0 { b"MDL0" } else { b"TEX0" };
            if &kind != expected {
                return Err(NsbmdError::BadValue {
                    what,
                    field: "kind",
                    offset: at,
                    found: u64::from(u32::from_le_bytes(kind)),
                    expected: u64::from(u32::from_le_bytes(*expected)),
                });
            }
            if size < 8 {
                return Err(NsbmdError::Invalid {
                    what,
                    reason: format!("block at {at:#x} has size {size} (< 8)"),
                });
            }
            r.bytes(at, bytes::usize_from(size), what)?;
            blocks.push(BlockHeader {
                kind,
                size,
                offset: at,
            });
            at = add(at, size, what)?;
        }
        if at != bytes.len() {
            return Err(NsbmdError::Invalid {
                what: "blocks",
                reason: format!("blocks end at {at:#x}, the file at {:#x}", bytes.len()),
            });
        }
        let mut blocks = blocks.into_iter();
        let mdl0 = blocks.next().ok_or(NsbmdError::Invalid {
            what: "blocks",
            reason: "no MDL0 block".into(),
        })?;
        let tex_block = blocks.next();

        // Block-relative readers: everything inside a block must stay inside it.
        let mdl_end = mdl0.offset + bytes::usize_from(mdl0.size);
        let mr = Reader::new(r.bytes(0, mdl_end, "MDL0")?);
        let mut budget = Budget::default();
        let model_dict = Dict::parse(&mr, mdl0.offset + 8, "model dictionary", 4, &mut budget)?;
        // Models may not overlap (decoder rule, stricter than the game, which only ever uses model 0; the ROM
        // has one model per file). Checked before any model is parsed, so dictionary entries aliasing one
        // model cannot multiply the work.
        let mut spans = Vec::with_capacity(model_dict.len());
        for i in 0..model_dict.len() {
            let rel = mr.u32(model_dict.entry_data_offset(i), "model dictionary")?;
            let at = add(mdl0.offset, rel, "model offset")?;
            let size = mr.u32(at, "model")?;
            let end = add(at, size, "model size")?;
            spans.push((at, end, i));
        }
        let mut sorted = spans.clone();
        sorted.sort_unstable();
        for w in sorted.windows(2) {
            if let [(a_at, a_end, a), (b_at, _, b)] = *w
                && b_at < a_end.max(a_at.saturating_add(1))
            {
                return Err(NsbmdError::Invalid {
                    what: "models",
                    reason: format!(
                        "models {a} and {b} overlap (at {a_at:#x}..{a_end:#x} and {b_at:#x})"
                    ),
                });
            }
        }
        let mut models = Vec::with_capacity(model_dict.len());
        for (at, _, i) in spans {
            let name = model_dict.names[i];
            models.push(Model::parse(&mr, at, name, &mut budget)?);
        }
        let tex0 = match tex_block {
            Some(b) => Some(Tex0::parse(&r, b.offset, b.size, &mut budget)?),
            None => None,
        };
        Ok(Self {
            data: bytes.to_vec(),
            header,
            mdl0,
            model_dict,
            models,
            tex0,
        })
    }

    /// The file's bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// Model 0, the only one the game uses (spec §14).
    pub fn model(&self) -> Result<&Model, NsbmdError> {
        self.models.first().ok_or(NsbmdError::IndexOutOfRange {
            what: "models",
            index: 0,
            count: 0,
        })
    }

    /// L1 byte accounting (see [`Accounting`]).
    pub fn accounting(&self) -> Accounting {
        account::account(self)
    }
}
