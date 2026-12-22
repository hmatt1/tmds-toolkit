//! `MDL0` models: info, nodes, SBC, materials, shapes (spec `docs/formats/nsbmd.md` §5-10), and the game's
//! draw walk over the SBC (`sbc_tm.c`).

use super::sbc::{self, SbcCommand, SbcInstr};
use super::texmtx::{self, MatResult};
use super::{Budget, Dict, MAX_DRAWS, MAX_MATRIX_OPS, NsbmdError, Reader, ResName, add, gx};
use crate::bytes;
use std::sync::Arc;

/// `NNSG3dSRTFlag` bits (`res_struct.h:829-848`).
pub struct SrtFlag;
impl SrtFlag {
    pub const TRANS_ZERO: u16 = 0x0001;
    pub const ROT_ZERO: u16 = 0x0002;
    pub const SCALE_ONE: u16 = 0x0004;
    pub const PIVOT_EXIST: u16 = 0x0008;
    pub const IDXPIVOT_SHIFT: u16 = 4;
    pub const IDXPIVOT_MASK: u16 = 0x00F0;
    pub const PIVOT_MINUS: u16 = 0x0100;
    pub const SIGN_REVC: u16 = 0x0200;
    pub const SIGN_REVD: u16 = 0x0400;
    pub const IDXMTXSTACK_SHIFT: u16 = 11;
}

/// `NNSG3dMatFlag` bits (`res_struct.h:570-587`).
pub struct MatFlag;
impl MatFlag {
    pub const TEXMTX_USE: u16 = 0x0001;
    pub const TEXMTX_SCALEONE: u16 = 0x0002;
    pub const TEXMTX_ROTZERO: u16 = 0x0004;
    pub const TEXMTX_TRANSZERO: u16 = 0x0008;
    pub const ORIGWH_SAME: u16 = 0x0010;
    pub const WIREFRAME: u16 = 0x0020;
    pub const DIFFUSE: u16 = 0x0040;
    pub const AMBIENT: u16 = 0x0080;
    pub const VTXCOLOR: u16 = 0x0100;
    pub const SPECULAR: u16 = 0x0200;
    pub const EMISSION: u16 = 0x0400;
    pub const SHININESS: u16 = 0x0800;
    pub const TEXPLTTBASE: u16 = 0x1000;
    pub const EFFECTMTX: u16 = 0x2000;
}

/// `NNSG3dShpFlag` bits (`res_struct.h:663-670`).
pub struct ShapeFlag;
impl ShapeFlag {
    pub const USE_NORMAL: u32 = 0x1;
    pub const USE_COLOR: u32 = 0x2;
    pub const USE_TEXCOORD: u32 = 0x4;
    pub const USE_RESTOREMTX: u32 = 0x8;
}

/// `NNSG3dResMdlInfo` (`res_struct.h:769-799`). Fixed-point fields are raw: `fx32` = 1.19.12, `fx16` = 1.3.12.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub sbc_type: u8,
    /// Joint scaling rule: 0 basic, 1 Maya, 2 Softimage 3D (a NULL handler in the game).
    pub scaling_rule: u8,
    /// Texture-matrix mode (ignored by the game, which always uses the Maya formula).
    pub tex_mtx_mode: u8,
    pub num_node: u8,
    pub num_mat: u8,
    pub num_shp: u8,
    pub first_unused_mtx_stack_id: u8,
    pub dummy: u8,
    /// fx32.
    pub pos_scale: i32,
    /// fx32.
    pub inv_pos_scale: i32,
    pub num_vertex: u16,
    pub num_polygon: u16,
    pub num_triangle: u16,
    pub num_quad: u16,
    /// Bounding box corner X, Y, Z (fx16, in units of `box_pos_scale`).
    pub box_xyz: [i16; 3],
    /// Bounding box size W, H, D (fx16, same units).
    pub box_whd: [i16; 3],
    /// fx32.
    pub box_pos_scale: i32,
    /// fx32.
    pub box_inv_pos_scale: i32,
}

/// A node's rotation (spec §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRotation {
    /// `ROT_ZERO`.
    Identity,
    /// Nine fx16 elements, row-major (`_00` from the node header, then eight from the data).
    Full([i16; 9]),
    /// Compressed: `pivot` (0-8) is the ±1 element, A and B the remaining 2×2's first row (fx16).
    Pivot {
        pivot: u8,
        minus: bool,
        rev_c: bool,
        rev_d: bool,
        a: i16,
        b: i16,
    },
}

impl NodeRotation {
    /// The 3×3 matrix as fx32 values, row-major, exactly as `getRotDataByNodeData_` builds it
    /// (`sbc_tm.c:792-856`).
    pub fn matrix(&self) -> [i32; 9] {
        const PIVOT_UTIL: [[usize; 4]; 9] = [
            [4, 5, 7, 8],
            [3, 5, 6, 8],
            [3, 4, 6, 7],
            [1, 2, 7, 8],
            [0, 2, 6, 8],
            [0, 1, 6, 7],
            [1, 2, 4, 5],
            [0, 2, 3, 5],
            [0, 1, 3, 4],
        ];
        match *self {
            Self::Identity => [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
            Self::Full(m) => m.map(i32::from),
            Self::Pivot {
                pivot,
                minus,
                rev_c,
                rev_d,
                a,
                b,
            } => {
                let mut m = [0i32; 9];
                // `pivot` is checked to be 0-8 at parse time; fall back to identity otherwise.
                let Some(u) = PIVOT_UTIL.get(usize::from(pivot)) else {
                    return Self::Identity.matrix();
                };
                let (a, b) = (i32::from(a), i32::from(b));
                m[usize::from(pivot)] = if minus { -0x1000 } else { 0x1000 };
                m[u[0]] = a;
                m[u[1]] = b;
                m[u[2]] = if rev_c { -b } else { b };
                m[u[3]] = if rev_d { -a } else { a };
                m
            }
        }
    }
}

/// Node data (`NNSG3dResNodeData`, spec §6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub name: ResName,
    /// Absolute offset.
    pub offset: usize,
    /// Bytes of node data (header + the fields present).
    pub size: usize,
    pub flag: u16,
    /// fx16 `_00`.
    pub m00: i16,
    /// fx32 Tx, Ty, Tz (`TRANS_ZERO` clear).
    pub trans: Option<[i32; 3]>,
    pub rot: NodeRotation,
    /// fx32 Sx, Sy, Sz and 1/Sx, 1/Sy, 1/Sz (`SCALE_ONE` clear).
    pub scale: Option<([i32; 3], [i32; 3])>,
}

/// A texture→material or palette→material binding entry (spec §4, §8.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingEntry {
    pub name: ResName,
    /// Offset of the index list, from the material block.
    pub list_offset: u16,
    pub num_idx: u8,
    /// Run-time "bound" flag; 0 in files.
    pub flag: u8,
    /// The material indices.
    pub materials: Vec<u8>,
}

/// Material data (`NNSG3dResMatData`, spec §8.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    pub name: ResName,
    /// Absolute offset.
    pub offset: usize,
    pub item_tag: u16,
    pub size: u16,
    /// `DIF_AMB` parameter: diffuse bits 0-14, vertex-colour flag 15, ambient 16-30.
    pub dif_amb: u32,
    /// `SPE_EMI` parameter: specular 0-14, shininess-table flag 15, emission 16-30.
    pub spe_emi: u32,
    pub poly_attr: u32,
    pub poly_attr_mask: u32,
    pub tex_image_param: u32,
    pub tex_image_param_mask: u32,
    pub tex_pltt_base: u16,
    pub flag: u16,
    pub orig_width: u16,
    pub orig_height: u16,
    /// fx32.
    pub mag_w: i32,
    /// fx32.
    pub mag_h: i32,
    /// fx32 scaleS, scaleT (present when `TEXMTX_SCALEONE` is clear).
    pub tex_scale: Option<[i32; 2]>,
    /// fx16 sin, cos (present when `TEXMTX_ROTZERO` is clear).
    pub tex_rot: Option<[i16; 2]>,
    /// fx32 transS, transT (present when `TEXMTX_TRANSZERO` is clear).
    pub tex_trans: Option<[i32; 2]>,
    /// fx32 4×4 effect matrix, row-major `_00.._33` (`EFFECTMTX`).
    pub effect_mtx: Option<[i32; 16]>,
}

impl Material {
    /// Bytes the fixed part and the optional parts occupy (the ROM's `size` equals this).
    pub fn parts_len(&self) -> usize {
        0x2C + if self.tex_scale.is_some() { 8 } else { 0 }
            + if self.tex_rot.is_some() { 4 } else { 0 }
            + if self.tex_trans.is_some() { 8 } else { 0 }
            + if self.effect_mtx.is_some() { 64 } else { 0 }
    }

    /// Texture format in `texImageParam` bits 26-28 (0 = untextured until bound).
    pub fn tex_format(&self) -> u8 {
        ((self.tex_image_param >> 26) & 7) as u8
    }
}

/// The material block (`NNSG3dResMat`, spec §8.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialBlock {
    /// Absolute offset.
    pub offset: usize,
    pub ofs_dict_tex_to_mat: u16,
    pub ofs_dict_pltt_to_mat: u16,
    pub dict: Dict,
    pub tex_to_mat_dict: Dict,
    pub pltt_to_mat_dict: Dict,
    pub tex_to_mat: Vec<BindingEntry>,
    pub pltt_to_mat: Vec<BindingEntry>,
    pub materials: Vec<Material>,
}

/// Shape data (`NNSG3dResShpData`, spec §9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub name: ResName,
    /// Absolute offset.
    pub offset: usize,
    pub item_tag: u16,
    pub size: u16,
    pub flag: u32,
    pub ofs_dl: u32,
    pub size_dl: u32,
    /// Absolute offset of the display list.
    pub dl_offset: usize,
}

/// The shape block (`NNSG3dResShp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeBlock {
    pub offset: usize,
    pub dict: Dict,
    pub shapes: Vec<Shape>,
}

/// An envelope matrix (`NNSG3dResEvpMtx`, spec §10): fx32, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvpMtx {
    /// Inverse bind position matrix (4×3).
    pub pos: [i32; 12],
    /// Inverse bind normal matrix (3×3).
    pub nrm: [i32; 9],
}

/// A model (`NNSG3dResMdl`, spec §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub name: ResName,
    /// Absolute offset.
    pub offset: usize,
    pub size: u32,
    pub ofs_sbc: u32,
    pub ofs_mat: u32,
    pub ofs_shp: u32,
    pub ofs_evp_mtx: u32,
    pub info: ModelInfo,
    pub node_dict: Dict,
    pub nodes: Vec<Node>,
    /// The SBC up to and including the first `RET`.
    pub sbc: Vec<SbcInstr>,
    /// Bytes of SBC (through the `RET`).
    pub sbc_len: usize,
    pub materials: MaterialBlock,
    pub shapes: ShapeBlock,
    /// Envelope matrices referenced by `NODEMIX` (indices 0..=max used; none in the ROM).
    pub evp_mtx: Vec<EvpMtx>,
}

const EVP_MTX_SIZE: usize = 84;

impl Model {
    pub(crate) fn parse(
        r: &Reader<'_>,
        at: usize,
        name: ResName,
        budget: &mut Budget,
    ) -> Result<Self, NsbmdError> {
        let what = "model";
        r.aligned(at, 4, what)?;
        let size = r.u32(at, what)?;
        let ofs_sbc = r.u32(at + 4, what)?;
        let ofs_mat = r.u32(at + 8, what)?;
        let ofs_shp = r.u32(at + 12, what)?;
        let ofs_evp_mtx = r.u32(at + 16, what)?;
        // The model must lie inside the block; every part must lie inside the model.
        let model_bytes = r.bytes(at, bytes::usize_from(size), what)?;
        let mr = Reader::new(r.bytes(0, at + model_bytes.len(), what)?);
        let info_at = at + 0x14;
        let b = mr.bytes(info_at, 0x2C, "model info")?;
        let i16_at = |o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
        let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
        let i32_at = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let info = ModelInfo {
            sbc_type: b[0],
            scaling_rule: b[1],
            tex_mtx_mode: b[2],
            num_node: b[3],
            num_mat: b[4],
            num_shp: b[5],
            first_unused_mtx_stack_id: b[6],
            dummy: b[7],
            pos_scale: i32_at(8),
            inv_pos_scale: i32_at(12),
            num_vertex: u16_at(16),
            num_polygon: u16_at(18),
            num_triangle: u16_at(20),
            num_quad: u16_at(22),
            box_xyz: [i16_at(24), i16_at(26), i16_at(28)],
            box_whd: [i16_at(30), i16_at(32), i16_at(34)],
            box_pos_scale: i32_at(36),
            box_inv_pos_scale: i32_at(40),
        };

        // Nodes.
        let node_dict = Dict::parse(&mr, at + 0x40, "node dictionary", 4, budget)?;
        let mut nodes = Vec::with_capacity(node_dict.len());
        for i in 0..node_dict.len() {
            let rel = mr.u32(node_dict.entry_data_offset(i), "node dictionary")?;
            let p = add(node_dict.offset, rel, "node data")?;
            nodes.push(parse_node(&mr, p, node_dict.names[i])?);
        }

        // Materials and shapes.
        let mat_at = add(at, ofs_mat, "ofsMat")?;
        let materials = parse_materials(&mr, mat_at, budget)?;
        let shp_at = add(at, ofs_shp, "ofsShp")?;
        let shapes = parse_shapes(&mr, shp_at, budget)?;

        // SBC.
        let sbc_at = add(at, ofs_sbc, "ofsSbc")?;
        let (sbc, sbc_len) = sbc::decode_budgeted(mr.data, sbc_at, budget)?;

        // Envelope matrices: as many as NODEMIX references.
        let mut evp_count = 0usize;
        for i in &sbc {
            if let SbcCommand::NodeMix { entries, .. } = &i.cmd {
                for e in entries {
                    evp_count = evp_count.max(usize::from(e.evp) + 1);
                }
            }
        }
        let mut evp_mtx = Vec::with_capacity(evp_count);
        if evp_count > 0 {
            let evp_at = add(at, ofs_evp_mtx, "ofsEvpMtx")?;
            mr.aligned(evp_at, 4, "envelope matrices")?;
            for k in 0..evp_count {
                let p = evp_at + EVP_MTX_SIZE * k;
                let mut pos = [0i32; 12];
                for (j, v) in pos.iter_mut().enumerate() {
                    *v = mr.i32(p + 4 * j, "envelope matrices")?;
                }
                let mut nrm = [0i32; 9];
                for (j, v) in nrm.iter_mut().enumerate() {
                    *v = mr.i32(p + 48 + 4 * j, "envelope matrices")?;
                }
                evp_mtx.push(EvpMtx { pos, nrm });
            }
        }

        let model = Self {
            name,
            offset: at,
            size,
            ofs_sbc,
            ofs_mat,
            ofs_shp,
            ofs_evp_mtx,
            info,
            node_dict,
            nodes,
            sbc,
            sbc_len,
            materials,
            shapes,
            evp_mtx,
        };
        model.check_sbc_indices()?;
        Ok(model)
    }

    /// Every node, material, shape and stack index the SBC uses must exist (the game would read past the
    /// tables otherwise).
    fn check_sbc_indices(&self) -> Result<(), NsbmdError> {
        let n_node = self.nodes.len();
        let n_mat = self.materials.materials.len();
        let n_shp = self.shapes.shapes.len();
        let check = |what, index: u8, count: usize| {
            if usize::from(index) < count {
                Ok(())
            } else {
                Err(NsbmdError::IndexOutOfRange {
                    what,
                    index: index.into(),
                    count,
                })
            }
        };
        for i in &self.sbc {
            match &i.cmd {
                SbcCommand::Node { node, .. } => check("SBC NODE node", *node, n_node)?,
                SbcCommand::Mtx { index } => check("SBC MTX stack index", *index, 31)?,
                SbcCommand::Mat { material, .. } => check("SBC MAT material", *material, n_mat)?,
                SbcCommand::Shp { shape } => check("SBC SHP shape", *shape, n_shp)?,
                SbcCommand::NodeDesc {
                    node, dest, src, ..
                } => {
                    check("SBC NODEDESC node", *node, n_node)?;
                    if let Some(d) = dest {
                        check("SBC NODEDESC dest", *d, 31)?;
                    }
                    if let Some(s) = src {
                        check("SBC NODEDESC src", *s, 31)?;
                    }
                }
                SbcCommand::Bb { dest, src, .. } | SbcCommand::Bby { dest, src, .. } => {
                    if let Some(d) = dest {
                        check("SBC BB dest", *d, 31)?;
                    }
                    if let Some(s) = src {
                        check("SBC BB src", *s, 31)?;
                    }
                }
                SbcCommand::NodeMix { dest, entries } => {
                    check("SBC NODEMIX dest", *dest, 31)?;
                    for e in entries {
                        check("SBC NODEMIX stack index", e.stack, 31)?;
                    }
                }
                SbcCommand::EnvMap { material, .. } | SbcCommand::PrjMap { material, .. } => {
                    check("SBC ENVMAP/PRJMAP material", *material, n_mat)?
                }
                SbcCommand::CallDl { .. }
                | SbcCommand::PosScale { .. }
                | SbcCommand::Nop
                | SbcCommand::Ret => {}
            }
        }
        Ok(())
    }

    /// Absolute end of the model.
    pub fn end(&self) -> usize {
        self.offset.saturating_add(bytes::usize_from(self.size))
    }

    /// A shape's display list bytes.
    pub fn display_list<'f>(
        &self,
        file: &'f super::Nsbmd,
        shape: u8,
    ) -> Result<&'f [u8], NsbmdError> {
        let s = self.shape(shape)?;
        Reader::new(file.bytes()).bytes(s.dl_offset, bytes::usize_from(s.size_dl), "display list")
    }

    pub fn shape(&self, shape: u8) -> Result<&Shape, NsbmdError> {
        self.shapes
            .shapes
            .get(usize::from(shape))
            .ok_or(NsbmdError::IndexOutOfRange {
                what: "shapes",
                index: shape.into(),
                count: self.shapes.shapes.len(),
            })
    }

    pub fn material(&self, material: u8) -> Result<&Material, NsbmdError> {
        self.materials
            .materials
            .get(usize::from(material))
            .ok_or(NsbmdError::IndexOutOfRange {
                what: "materials",
                index: material.into(),
                count: self.materials.materials.len(),
            })
    }

    /// A shape's display list as typed geometry commands.
    pub fn shape_commands(
        &self,
        file: &super::Nsbmd,
        shape: u8,
    ) -> Result<gx::DisplayList, NsbmdError> {
        let s = self.shape(shape)?;
        gx::decode(self.display_list(file, shape)?, s.dl_offset)
    }

    /// A shape's display list as primitives (fixed-point vertices).
    pub fn shape_primitives(
        &self,
        file: &super::Nsbmd,
        shape: u8,
    ) -> Result<gx::Primitives, NsbmdError> {
        let s = self.shape(shape)?;
        gx::assemble_bytes(self.display_list(file, shape)?, s.dl_offset)
    }

    /// Runs the SBC as the game does (see [`Model::draw_list_with`]) with the visual's `swapCulling` clear.
    pub fn draw_list(&self) -> Result<Vec<DrawItem>, NsbmdError> {
        self.draw_list_with(false)
    }

    /// Runs the SBC as the game's `G3dDrawInternal_` does (`sbc_tm.c:212-246`) and lists what is drawn, in
    /// order, with the geometry-engine state each draw sees. `swap_culling` is the drawn visual's flag
    /// (`drawRenderObj`, `sbc_tm.c:308`): MAT then swaps the two cull bits.
    ///
    /// Semantics reproduced: NODE ignored; MAT rebuilt only for a new index, the material cache for flags
    /// 001/010 (per draw), result flags that are never cleared (texture matrix sent for every later material
    /// once one had `TEXMTX_USE`, identity components that stay identity), alpha 0 = transparent (SHP skipped),
    /// no wireframe; ENVMAP/PRJMAP forcing texgen; CALLDL lists. The global material defaults are
    /// `NNS_G3dGlbInit`'s (`glbstate.c:126-139`).
    pub fn draw_list_with(&self, swap_culling: bool) -> Result<Vec<DrawItem>, NsbmdError> {
        let mut st = DrawState::new(self.materials.materials.len());
        let mut out = Vec::new();
        for instr in &self.sbc {
            match &instr.cmd {
                SbcCommand::Nop | SbcCommand::Node { .. } => {}
                SbcCommand::Ret => break,
                SbcCommand::Mtx { index } => st.restore(*index),
                SbcCommand::Mat { flags, material } => {
                    st.mat(self, *flags, *material, swap_culling)?;
                }
                SbcCommand::Shp { shape } => {
                    if !st.transparent {
                        push_draw(&mut out, st.item(instr.offset, DrawSource::Shape(*shape)))?;
                    }
                }
                SbcCommand::NodeDesc {
                    node, dest, src, ..
                } => {
                    if let Some(s) = src {
                        st.restore(*s);
                    }
                    st.push(MatrixOp::Node(*node))?;
                    if let Some(d) = dest {
                        st.store(*d);
                    }
                }
                SbcCommand::Bb {
                    node, dest, src, ..
                }
                | SbcCommand::Bby {
                    node, dest, src, ..
                } => {
                    if let Some(s) = src {
                        st.restore(*s);
                    }
                    let y_axis = matches!(instr.cmd, SbcCommand::Bby { .. });
                    st.push(MatrixOp::Billboard {
                        node: *node,
                        y_axis,
                    })?;
                    if let Some(d) = dest {
                        st.store(*d);
                    }
                }
                SbcCommand::NodeMix { dest, .. } => {
                    st.matrix = Arc::from([MatrixOp::NodeMix {
                        sbc_offset: instr.offset,
                    }]);
                    st.store(*dest);
                }
                SbcCommand::CallDl { rel, size } => {
                    let offset = instr.offset.checked_add(bytes::usize_from(*rel));
                    push_draw(
                        &mut out,
                        st.item(
                            instr.offset,
                            DrawSource::CallDl {
                                offset: offset.unwrap_or(usize::MAX),
                                size: *size,
                            },
                        ),
                    )?;
                }
                SbcCommand::PosScale { inverse } => {
                    let s = if *inverse {
                        self.info.inv_pos_scale
                    } else {
                        self.info.pos_scale
                    };
                    st.push(MatrixOp::Scale(s))?;
                }
                SbcCommand::EnvMap { material, .. } => st.env_map(self, *material)?,
                SbcCommand::PrjMap { material, .. } => st.prj_map(*material),
            }
        }
        Ok(out)
    }
}

/// One operation on the current position/vector matrix since the start of the draw (row-vector order: each
/// operation applies before the ones listed earlier, `C ← N · C`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatrixOp {
    /// `MTX_RESTORE` of a slot the SBC did not store in this draw: whatever the slot held before.
    RestoreUnknown(u8),
    /// Multiply by node `n`'s SRT (scaling rule 0: `[R|T]` then `Scale(S)`, nds-3d.md §4.2).
    Node(u8),
    /// `MTX_SCALE` by an fx32 factor on all three axes (POSSCALE).
    Scale(i32),
    /// BB / BBY: replace the rotation by a camera-facing one (nds-3d.md §4.2).
    Billboard { node: u8, y_axis: bool },
    /// NODEMIX: the envelope blend computed by the SBC command at `sbc_offset` replaces the matrix.
    NodeMix { sbc_offset: usize },
}

/// What a draw sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawSource {
    /// SHP: the shape's display list.
    Shape(u8),
    /// CALLDL: `size` bytes at absolute `offset`.
    CallDl { offset: usize, size: u32 },
}

/// The texture-matrix register's state at a draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TexMtxState {
    /// Not set by this draw's SBC: whatever the engine held before (texgen 0 ignores it).
    Unknown,
    /// Loaded by MAT (`NNSi_G3dSendTexSRTMaya`): fx32 4×4, row-major `_00.._33`.
    Loaded([i32; 16]),
    /// ENVMAP applied on top of the previous state. Never nested: [`EnvMapInfo::base`] is never `EnvMap`
    /// (earlier ENVMAPs are counted in [`EnvMapInfo::earlier`]), so cloning and dropping are O(1).
    EnvMap(Box<EnvMapInfo>),
    /// PRJMAP (needs the camera; not in the ROM).
    PrjMap { material: u8 },
}

/// What ENVMAP multiplies into the texture matrix (`sbc_tm.c:1784-1924`, nds-3d.md §7.3). ENVMAP does not load
/// the texture matrix: in texture mode it multiplies `MTX_SCALE`, the effect matrix (`MTX_MULT_4x4`) and the
/// current vector matrix's 3×3 (`MTX_MULT_3x3`) into whatever the register holds (`:1817-1918`). The result is
/// `VectorRot3x3 · Effect · Scale · base` in the engine's `C ← N · C` order; the vector matrix depends on the
/// camera, so it is left to the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvMapInfo {
    /// The ENVMAP command's material operand.
    pub material: u8,
    /// The texture matrix the factors multiply: the last one loaded (`Loaded`, by MAT), `PrjMap`, or
    /// `Unknown`. Never `EnvMap`.
    pub base: TexMtxState,
    /// ENVMAPs applied to `base` before this one without a load in between (each multiplied its own factor,
    /// with the vector matrix of its time, which is not recorded). 0 in every ROM draw; a renderer that sees
    /// more than 0 can only approximate.
    pub earlier: u32,
    /// `MTX_SCALE` fx32: (origWidth << 15, −origHeight << 15, 1 << 16), from the current material result.
    pub scale: [i32; 3],
    /// `TEXCOORD` sent (1.11.4 texels): (origWidth · 8, origHeight · 8).
    pub texcoord: [i16; 2],
    /// The material's effect matrix if `EFFECTMTX` (fx32 4×4).
    pub effect_mtx: Option<[i32; 16]>,
}

/// One draw in SBC order, with the geometry-engine state it sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawItem {
    /// Absolute offset of the SBC command.
    pub sbc_offset: usize,
    pub source: DrawSource,
    /// The current material index (the last MAT; `None` before any MAT: global defaults).
    pub material: Option<u8>,
    /// `DIF_AMB` as last sent.
    pub dif_amb: u32,
    /// `SPE_EMI` as last sent.
    pub spe_emi: u32,
    /// `POLYGON_ATTR` as last sent (after the cull swap).
    pub poly_attr: u32,
    /// `TEXIMAGE_PARAM` as last sent (texgen forced by ENVMAP/PRJMAP); bits 0-15 are the file's (VRAM address
    /// before binding). Texture binding ([`super::bind`]) supplies the texture itself.
    pub tex_image_param: u32,
    /// `TEXPLTT_BASE` as last sent.
    pub tex_pltt_base: u32,
    pub tex_mtx: TexMtxState,
    /// The current matrix as operations since the draw's start (after the global flush's base matrix), at
    /// most [`super::MAX_MATRIX_OPS`]. Shared (`Arc`) between the draws, stores and restores that see the same
    /// chain, so a draw costs O(1) whatever the chain's length.
    pub matrix: Arc<[MatrixOp]>,
}

impl DrawItem {
    /// The shape index of a SHP draw.
    pub fn shape(&self) -> Option<u8> {
        match self.source {
            DrawSource::Shape(s) => Some(s),
            DrawSource::CallDl { .. } => None,
        }
    }
}

struct DrawState {
    current_mat: Option<u8>,
    transparent: bool,
    tmp: MatResult,
    cache: Vec<MatResult>,
    cached: Vec<bool>,
    /// Which result is current: `None` = tmp, `Some(i)` = cache entry i.
    current_result: Option<usize>,
    dif_amb: u32,
    spe_emi: u32,
    poly_attr: u32,
    tex_image: u32,
    tex_pltt: u32,
    tex_mtx: TexMtxState,
    matrix: Arc<[MatrixOp]>,
    slots: Vec<Option<Arc<[MatrixOp]>>>,
}

/// Appends a draw, enforcing [`MAX_DRAWS`] first.
fn push_draw(out: &mut Vec<DrawItem>, item: DrawItem) -> Result<(), NsbmdError> {
    if out.len() >= MAX_DRAWS {
        return Err(NsbmdError::LimitExceeded {
            what: "draws in one draw list",
            limit: MAX_DRAWS,
        });
    }
    out.push(item);
    Ok(())
}

/// `NNS_G3dGlbInit` defaults (`glbstate.c:126-139`).
const GLB_MAT_COLOR0: u32 = 0x4210_C210;
const GLB_MAT_COLOR1: u32 = 0x4210_C210;
const GLB_POLY_ATTR: u32 = 0x001F_008F;
const MAT_COLOR_MASK: [u32; 8] = [
    0x0000_0000,
    0x0000_7FFF,
    0x7FFF_0000,
    0x7FFF_7FFF,
    0x0000_8000,
    0x0000_FFFF,
    0x7FFF_8000,
    0x7FFF_FFFF,
];

impl DrawState {
    fn new(num_mat: usize) -> Self {
        Self {
            current_mat: None,
            transparent: false,
            tmp: MatResult::default(),
            cache: vec![MatResult::default(); num_mat],
            cached: vec![false; num_mat],
            current_result: None,
            dif_amb: GLB_MAT_COLOR0,
            spe_emi: GLB_MAT_COLOR1,
            poly_attr: GLB_POLY_ATTR,
            tex_image: 0,
            tex_pltt: 0,
            tex_mtx: TexMtxState::Unknown,
            matrix: Arc::from([]),
            slots: vec![None; 31],
        }
    }

    fn restore(&mut self, idx: u8) {
        self.matrix = match self.slots.get(usize::from(idx)) {
            Some(Some(m)) => Arc::clone(m),
            _ => Arc::from([MatrixOp::RestoreUnknown(idx)]),
        };
    }

    /// Multiplies one more operation into the current matrix ([`MAX_MATRIX_OPS`] checked first; the new chain
    /// is at most that long, so building it is bounded).
    fn push(&mut self, op: MatrixOp) -> Result<(), NsbmdError> {
        if self.matrix.len() >= MAX_MATRIX_OPS {
            return Err(NsbmdError::LimitExceeded {
                what: "matrix operations in one draw's chain",
                limit: MAX_MATRIX_OPS,
            });
        }
        let mut v = Vec::with_capacity(self.matrix.len() + 1);
        v.extend_from_slice(&self.matrix);
        v.push(op);
        self.matrix = Arc::from(v);
        Ok(())
    }

    fn store(&mut self, idx: u8) {
        if let Some(s) = self.slots.get_mut(usize::from(idx)) {
            *s = Some(Arc::clone(&self.matrix));
        }
    }

    fn result_mut(&mut self) -> &mut MatResult {
        match self.current_result {
            Some(i) if i < self.cache.len() => &mut self.cache[i],
            _ => &mut self.tmp,
        }
    }

    /// `NNSi_G3dFuncSbc_MAT` + `_MAT_InternalDefault` (`sbc_tm.c:471-713`).
    fn mat(&mut self, model: &Model, opt: u8, idx: u8, swap: bool) -> Result<(), NsbmdError> {
        if self.current_mat == Some(idx) {
            return Ok(());
        }
        let mat = model.material(idx)?;
        let i = usize::from(idx);
        self.current_mat = Some(idx);
        let use_cache = opt == sbc::FLG_001 || opt == sbc::FLG_010;
        if use_cache && self.cached.get(i).copied().unwrap_or(false) {
            self.current_result = Some(i);
        } else {
            if opt == sbc::FLG_010 && i < self.cached.len() {
                self.cached[i] = true;
                self.current_result = Some(i);
            } else {
                self.current_result = None;
            }
            let res = self.result_mut();
            let m0 = MAT_COLOR_MASK[usize::from((mat.flag >> 6) & 7)];
            res.color0 = (GLB_MAT_COLOR0 & !m0) | (mat.dif_amb & m0);
            let m1 = MAT_COLOR_MASK[usize::from((mat.flag >> 9) & 7)];
            res.color1 = (GLB_MAT_COLOR1 & !m1) | (mat.spe_emi & m1);
            let mut pa =
                (GLB_POLY_ATTR & !mat.poly_attr_mask) | (mat.poly_attr & mat.poly_attr_mask);
            if swap {
                pa = match pa & 0xC0 {
                    0x80 => (pa & !0xC0) | 0x40,
                    0x40 => (pa & !0xC0) | 0x80,
                    _ => pa,
                };
            }
            res.poly_attr = pa;
            res.tex_image = mat.tex_image_param;
            res.tex_pltt = u32::from(mat.tex_pltt_base);
            if mat.flag & MatFlag::TEXMTX_USE != 0 {
                match mat.tex_scale {
                    Some([s, t]) if mat.flag & MatFlag::TEXMTX_SCALEONE == 0 => {
                        res.scale_s = s;
                        res.scale_t = t;
                    }
                    _ => res.flag |= texmtx::RESULT_SCALEONE,
                }
                match mat.tex_rot {
                    Some([s, c]) if mat.flag & MatFlag::TEXMTX_ROTZERO == 0 => {
                        res.sin_r = s;
                        res.cos_r = c;
                    }
                    _ => res.flag |= texmtx::RESULT_ROTZERO,
                }
                match mat.tex_trans {
                    Some([s, t]) if mat.flag & MatFlag::TEXMTX_TRANSZERO == 0 => {
                        res.trans_s = s;
                        res.trans_t = t;
                    }
                    _ => res.flag |= texmtx::RESULT_TRANSZERO,
                }
                res.flag |= texmtx::RESULT_SET;
            }
            if res.flag & texmtx::RESULT_SET != 0 {
                res.orig_width = mat.orig_width;
                res.orig_height = mat.orig_height;
                res.mag_w = mat.mag_w;
                res.mag_h = mat.mag_h;
            }
        }
        let res = *self.result_mut();
        if res.poly_attr & 0x001F_0000 != 0 {
            self.transparent = false;
            self.dif_amb = res.color0;
            self.spe_emi = res.color1;
            self.poly_attr = res.poly_attr;
            self.tex_image = res.tex_image;
            self.tex_pltt = res.tex_pltt;
            if res.flag & texmtx::RESULT_SET != 0 {
                self.tex_mtx = TexMtxState::Loaded(texmtx::maya(&res));
            }
        } else {
            self.transparent = true;
        }
        Ok(())
    }

    /// `NNSi_G3dFuncSbc_ENVMAP` (`sbc_tm.c:1784-1924`).
    fn env_map(&mut self, model: &Model, material: u8) -> Result<(), NsbmdError> {
        let res = self.result_mut();
        if (res.tex_image >> 30) != 2 {
            res.tex_image = (res.tex_image & 0x3FFF_FFFF) | (2 << 30);
            let t = res.tex_image;
            self.tex_image = t;
        }
        let res = *self.result_mut();
        let (w, h) = (i32::from(res.orig_width), i32::from(res.orig_height));
        let mat = model.material(material)?;
        let effect_mtx = if mat.flag & MatFlag::EFFECTMTX != 0 {
            mat.effect_mtx
        } else {
            None
        };
        // Flat: an earlier ENVMAP's base becomes this one's, and the earlier factor is counted.
        let (base, earlier) = match std::mem::replace(&mut self.tex_mtx, TexMtxState::Unknown) {
            TexMtxState::EnvMap(prev) => {
                let prev = *prev;
                (prev.base, prev.earlier.saturating_add(1))
            }
            other => (other, 0),
        };
        self.tex_mtx = TexMtxState::EnvMap(Box::new(EnvMapInfo {
            material,
            base,
            earlier,
            scale: [w << 15, h.wrapping_neg() << 15, 1 << 16],
            // GX_ST(fx32 w/2, h/2) = (w << 11) >> 8.
            texcoord: [(w << 3) as i16, (h << 3) as i16],
            effect_mtx,
        }));
        Ok(())
    }

    /// `NNSi_G3dFuncSbc_PRJMAP` (`sbc_tm.c:1942-2114`): texgen forced to vertex; the matrix needs the camera.
    fn prj_map(&mut self, material: u8) {
        let res = self.result_mut();
        if (res.tex_image >> 30) != 3 {
            res.tex_image = (res.tex_image & 0x3FFF_FFFF) | (3 << 30);
            let t = res.tex_image;
            self.tex_image = t;
        }
        self.tex_mtx = TexMtxState::PrjMap { material };
    }

    fn item(&self, sbc_offset: usize, source: DrawSource) -> DrawItem {
        DrawItem {
            sbc_offset,
            source,
            material: self.current_mat,
            dif_amb: self.dif_amb,
            spe_emi: self.spe_emi,
            poly_attr: self.poly_attr,
            tex_image_param: self.tex_image,
            tex_pltt_base: self.tex_pltt,
            tex_mtx: self.tex_mtx.clone(),
            matrix: self.matrix.clone(),
        }
    }
}

fn parse_node(r: &Reader<'_>, at: usize, name: ResName) -> Result<Node, NsbmdError> {
    let what = "node data";
    r.aligned(at, 4, what)?;
    let flag = r.u16(at, what)?;
    let m00 = r.i16(at + 2, what)?;
    let mut p = at + 4;
    let trans = if flag & SrtFlag::TRANS_ZERO == 0 {
        let t = [r.i32(p, what)?, r.i32(p + 4, what)?, r.i32(p + 8, what)?];
        p += 12;
        Some(t)
    } else {
        None
    };
    let rot = if flag & SrtFlag::ROT_ZERO != 0 {
        NodeRotation::Identity
    } else if flag & SrtFlag::PIVOT_EXIST != 0 {
        let pivot = ((flag & SrtFlag::IDXPIVOT_MASK) >> SrtFlag::IDXPIVOT_SHIFT) as u8;
        if pivot > 8 {
            return Err(NsbmdError::Invalid {
                what,
                reason: format!("pivot index {pivot} at {at:#x} (0-8 allowed)"),
            });
        }
        let a = r.i16(p, what)?;
        let b = r.i16(p + 2, what)?;
        p += 4;
        NodeRotation::Pivot {
            pivot,
            minus: flag & SrtFlag::PIVOT_MINUS != 0,
            rev_c: flag & SrtFlag::SIGN_REVC != 0,
            rev_d: flag & SrtFlag::SIGN_REVD != 0,
            a,
            b,
        }
    } else {
        let mut m = [0i16; 9];
        m[0] = m00;
        for (k, v) in m.iter_mut().enumerate().skip(1) {
            *v = r.i16(p + 2 * (k - 1), what)?;
        }
        p += 16;
        NodeRotation::Full(m)
    };
    let scale = if flag & SrtFlag::SCALE_ONE == 0 {
        let mut v = [0i32; 6];
        for (k, x) in v.iter_mut().enumerate() {
            *x = r.i32(p + 4 * k, what)?;
        }
        p += 24;
        Some(([v[0], v[1], v[2]], [v[3], v[4], v[5]]))
    } else {
        None
    };
    Ok(Node {
        name,
        offset: at,
        size: p - at,
        flag,
        m00,
        trans,
        rot,
        scale,
    })
}

fn parse_bindings(
    r: &Reader<'_>,
    block: usize,
    dict: &Dict,
    what: &'static str,
) -> Result<Vec<BindingEntry>, NsbmdError> {
    let mut out = Vec::with_capacity(dict.len());
    for i in 0..dict.len() {
        let p = dict.entry_data_offset(i);
        let list_offset = r.u16(p, what)?;
        let num_idx = r.u8(p + 2, what)?;
        let flag = r.u8(p + 3, what)?;
        let list = r.bytes(block + usize::from(list_offset), usize::from(num_idx), what)?;
        out.push(BindingEntry {
            name: dict.names[i],
            list_offset,
            num_idx,
            flag,
            materials: list.to_vec(),
        });
    }
    Ok(out)
}

fn parse_materials(
    r: &Reader<'_>,
    at: usize,
    budget: &mut Budget,
) -> Result<MaterialBlock, NsbmdError> {
    let what = "material block";
    r.aligned(at, 4, what)?;
    let ofs_t = r.u16(at, what)?;
    let ofs_p = r.u16(at + 2, what)?;
    let dict = Dict::parse(r, at + 4, "material dictionary", 4, budget)?;
    let tex_to_mat_dict = Dict::parse(
        r,
        at + usize::from(ofs_t),
        "texture-to-material dictionary",
        4,
        budget,
    )?;
    let pltt_to_mat_dict = Dict::parse(
        r,
        at + usize::from(ofs_p),
        "palette-to-material dictionary",
        4,
        budget,
    )?;
    let tex_to_mat = parse_bindings(r, at, &tex_to_mat_dict, "texture-to-material list")?;
    let pltt_to_mat = parse_bindings(r, at, &pltt_to_mat_dict, "palette-to-material list")?;
    let mut materials = Vec::with_capacity(dict.len());
    for i in 0..dict.len() {
        let rel = r.u32(dict.entry_data_offset(i), "material dictionary")?;
        let p = add(at, rel, "material data")?;
        materials.push(parse_material(r, p, dict.names[i])?);
    }
    for e in tex_to_mat.iter().chain(&pltt_to_mat) {
        for &m in &e.materials {
            if usize::from(m) >= materials.len() {
                return Err(NsbmdError::IndexOutOfRange {
                    what: "binding list material",
                    index: m.into(),
                    count: materials.len(),
                });
            }
        }
    }
    Ok(MaterialBlock {
        offset: at,
        ofs_dict_tex_to_mat: ofs_t,
        ofs_dict_pltt_to_mat: ofs_p,
        dict,
        tex_to_mat_dict,
        pltt_to_mat_dict,
        tex_to_mat,
        pltt_to_mat,
        materials,
    })
}

fn parse_material(r: &Reader<'_>, at: usize, name: ResName) -> Result<Material, NsbmdError> {
    let what = "material data";
    r.aligned(at, 4, what)?;
    let b = r.bytes(at, 0x2C, what)?;
    let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let flag = u16_at(0x1E);
    // Optional parts in the order ENVMAP/PRJMAP skip them (`sbc_tm.c:1856-1878`): each by its own flag.
    let mut p = at + 0x2C;
    let tex_scale = if flag & MatFlag::TEXMTX_SCALEONE == 0 {
        let v = [r.i32(p, what)?, r.i32(p + 4, what)?];
        p += 8;
        Some(v)
    } else {
        None
    };
    let tex_rot = if flag & MatFlag::TEXMTX_ROTZERO == 0 {
        let v = [r.i16(p, what)?, r.i16(p + 2, what)?];
        p += 4;
        Some(v)
    } else {
        None
    };
    let tex_trans = if flag & MatFlag::TEXMTX_TRANSZERO == 0 {
        let v = [r.i32(p, what)?, r.i32(p + 4, what)?];
        p += 8;
        Some(v)
    } else {
        None
    };
    let effect_mtx = if flag & MatFlag::EFFECTMTX != 0 {
        let mut m = [0i32; 16];
        for (k, v) in m.iter_mut().enumerate() {
            *v = r.i32(p + 4 * k, what)?;
        }
        Some(m)
    } else {
        None
    };
    Ok(Material {
        name,
        offset: at,
        item_tag: u16_at(0),
        size: u16_at(2),
        dif_amb: u32_at(4),
        spe_emi: u32_at(8),
        poly_attr: u32_at(0xC),
        poly_attr_mask: u32_at(0x10),
        tex_image_param: u32_at(0x14),
        tex_image_param_mask: u32_at(0x18),
        tex_pltt_base: u16_at(0x1C),
        flag,
        orig_width: u16_at(0x20),
        orig_height: u16_at(0x22),
        mag_w: u32_at(0x24) as i32,
        mag_h: u32_at(0x28) as i32,
        tex_scale,
        tex_rot,
        tex_trans,
        effect_mtx,
    })
}

fn parse_shapes(r: &Reader<'_>, at: usize, budget: &mut Budget) -> Result<ShapeBlock, NsbmdError> {
    let dict = Dict::parse(r, at, "shape dictionary", 4, budget)?;
    let mut shapes = Vec::with_capacity(dict.len());
    for i in 0..dict.len() {
        let what = "shape data";
        let rel = r.u32(dict.entry_data_offset(i), "shape dictionary")?;
        let p = add(at, rel, what)?;
        r.aligned(p, 4, what)?;
        let item_tag = r.u16(p, what)?;
        let size = r.u16(p + 2, what)?;
        let flag = r.u32(p + 4, what)?;
        let ofs_dl = r.u32(p + 8, what)?;
        let size_dl = r.u32(p + 12, what)?;
        let dl_offset = add(p, ofs_dl, "display list")?;
        r.aligned(dl_offset, 4, "display list")?;
        r.bytes(dl_offset, bytes::usize_from(size_dl), "display list")?;
        shapes.push(Shape {
            name: dict.names[i],
            offset: p,
            item_tag,
            size,
            flag,
            ofs_dl,
            size_dl,
            dl_offset,
        });
    }
    Ok(ShapeBlock {
        offset: at,
        dict,
        shapes,
    })
}
