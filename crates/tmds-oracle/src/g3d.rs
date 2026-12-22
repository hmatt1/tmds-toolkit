//! NitroSystem g3d as TrackMania DS ships it (`src/vendor/nns_g3d` in the decompilation), host-built by
//! `build.rs` and run on model files. See `docs/oracle.md`, "g3d".
//!
//! [`G3dFile`] holds an aligned copy of a `.nsbmd` file that passed the input gate ([`G3dFile::new`]): every
//! structure g3d's unchecked accessors can reach is inside the buffer. On it, g3d's own code answers:
//! - dictionary lookups ([`G3dFile::find`]: `NNS_G3dGetResDictIdxByName`, `NNS_G3dGetResDataByName` and the typed
//!   lookups built on them), and names/data by index ([`G3dFile::dict_entry`]);
//! - model info and material values through `model.c`'s accessors ([`G3dFile::model_info`],
//!   [`G3dFile::material`]);
//! - texture/palette binding (`NNS_G3dBindMdlTex`, `NNS_G3dBindMdlPltt`: [`G3dFile::bind`]) and
//!   `NNS_G3dPlttGetRequiredSize`;
//! - node SRT decoding by the game's own `NODEDESC` (`sbc_tm.c`) with the joint functions of the game's tables
//!   ([`G3dFile::node_descs`]);
//! - the game's texture matrix (`NNSi_G3dSendTexSRTMaya`: [`send_tex_srt_maya`]).
//!
//! Without the decompilation at build time every call returns [`OracleError::NotBuilt`]; the gate itself is plain
//! Rust and always runs.

use std::sync::Mutex;

use crate::OracleError;

/// One g3d call at a time: the glue's command recorder, draw state (`NNS_G3dRS`) and divider shim are global.
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
static LOCK: Mutex<()> = Mutex::new(());

/// `NNS_G3D_SIZE_JNT_MAX` (`nnsys/g3d/config.h`): the size of the draw state's per-node scale cache.
pub const JNT_MAX: usize = 64;

/// A dictionary of a model file, as the glue locates it through g3d's accessors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DictKind {
    /// The model set (`NNSG3dResMdlSet.dict`).
    Models = 0,
    /// A model's nodes (`NNSG3dResNodeInfo.dict`).
    Nodes = 1,
    /// A model's materials (`NNSG3dResMat.dict`).
    Materials = 2,
    /// A model's shapes (`NNSG3dResShp.dict`).
    Shapes = 3,
    /// A model's texture → material list (`ofsDictTexToMatList`).
    TexToMat = 4,
    /// A model's palette → material list (`ofsDictPlttToMatList`).
    PlttToMat = 5,
    /// The TEX0 texture dictionary (`NNSG3dResTex.dict`).
    Textures = 6,
    /// The TEX0 palette dictionary (`plttInfo.ofsDict`).
    Palettes = 7,
}

impl DictKind {
    pub const ALL: [DictKind; 8] = [
        Self::Models,
        Self::Nodes,
        Self::Materials,
        Self::Shapes,
        Self::TexToMat,
        Self::PlttToMat,
        Self::Textures,
        Self::Palettes,
    ];

    /// Whether the dictionary belongs to a model (the `model` argument matters).
    pub fn per_model(self) -> bool {
        !matches!(self, Self::Models | Self::Textures | Self::Palettes)
    }

    /// `sizeUnit` of the entries.
    fn unit(self) -> u16 {
        if self == Self::Textures { 8 } else { 4 }
    }
}

/// What g3d's lookups of one name returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Find {
    /// The typed lookup g3d has for this dictionary (`NNS_G3dGetMdlIdxByName`, `NNS_G3dGetNodeIdxByName`,
    /// `NNS_G3dGetMatIdxByName`, `NNS_G3dGetShpIdxByName`, `NNS_G3dGetTexIdxByName`, `NNS_G3dGetPlttIdxByName`;
    /// `NNS_G3dGetResDictIdxByName` for the binding lists). `None` = not found (-1).
    pub typed: Option<usize>,
    /// `NNS_G3dGetResDictIdxByName`.
    pub dict_idx: Option<usize>,
    /// The entry `NNS_G3dGetResDataByName` (`NNS_G3dGetTexDataByName` / `NNS_G3dGetPlttDataByName` for TEX0)
    /// points at, `None` for NULL.
    pub data_idx: Option<usize>,
    /// That entry's first data word (0 for NULL).
    pub data_word: u32,
}

/// `NNSG3dResMdlInfo` and the model header as g3d reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub sbc_type: u8,
    pub scaling_rule: u8,
    pub tex_mtx_mode: u8,
    pub num_node: u8,
    pub num_mat: u8,
    pub num_shp: u8,
    pub first_unused_mtx_stack_id: u8,
    pub pos_scale: i32,
    pub inv_pos_scale: i32,
    pub num_vertex: u16,
    pub num_polygon: u16,
    pub num_triangle: u16,
    pub num_quad: u16,
    /// boxX, boxY, boxZ, boxW, boxH, boxD (fx16).
    pub box_: [i16; 6],
    pub box_pos_scale: i32,
    pub box_inv_pos_scale: i32,
    pub ofs_sbc: u32,
    pub ofs_mat: u32,
    pub ofs_shp: u32,
    pub ofs_evp_mtx: u32,
    pub size: u32,
}

/// One material through g3d: `model.c`'s accessors and the raw `NNSG3dResMatData` fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialValues {
    /// `NNS_G3dMdlGetMdlDiff` etc. (GXRgb, 15 bits).
    pub diff: u16,
    pub amb: u16,
    pub spec: u16,
    pub emi: u16,
    /// `NNS_G3dMdlGetMdlLightEnableFlag` (light mask, 4 bits).
    pub light: u32,
    /// `NNS_G3dMdlGetMdlPolygonMode` (GXPolygonMode).
    pub polygon_mode: u32,
    /// `NNS_G3dMdlGetMdlCullMode` (GXCull).
    pub cull_mode: u32,
    pub polygon_id: u32,
    pub alpha: u32,
    pub fog: bool,
    pub depth_test_cond: bool,
    pub one_dot: bool,
    pub far_clip: bool,
    pub xl_depth_update: bool,
    pub item_tag: u16,
    pub size: u16,
    pub diff_amb: u32,
    pub spec_emi: u32,
    pub poly_attr: u32,
    pub poly_attr_mask: u32,
    pub tex_image_param: u32,
    pub tex_image_param_mask: u32,
    pub tex_pltt_base: u16,
    pub flag: u16,
    pub orig_width: u16,
    pub orig_height: u16,
    pub mag_w: i32,
    pub mag_h: i32,
}

/// A geometry command as g3d sent it (`NNS_G3dGeBufferOP_N`; a packed command word from
/// `NNS_G3dGeBufferData_N` arrives whole as `op`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeCommand {
    pub op: u32,
    pub params: Vec<u32>,
}

/// The matrix command numbers g3d sends here (`G3OP_*`, SDK `nitro/gx/g3.h`; GBATEK's numbers). For reading
/// [`GeCommand::op`]; the glue itself uses the SDK's constants.
pub mod g3op {
    pub const MTX_MODE: u32 = 0x10;
    pub const MTX_STORE: u32 = 0x13;
    pub const MTX_RESTORE: u32 = 0x14;
    pub const MTX_LOAD_4X4: u32 = 0x16;
    pub const MTX_MULT_4X4: u32 = 0x18;
    pub const MTX_MULT_4X3: u32 = 0x19;
    pub const MTX_MULT_3X3: u32 = 0x1A;
    pub const MTX_SCALE: u32 = 0x1B;
    pub const MTX_TRANS: u32 = 0x1C;
}

/// `NNSG3dJntAnmResult` after the game's NODEDESC, and what was sent for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointResult {
    /// `NNSG3dJntAnmResultFlag`: 0x01 SCALE_ONE, 0x02 ROT_ZERO, 0x04 TRANS_ZERO, 0x08 SCALEEX0_ONE, 0x10
    /// SCALEEX1_ONE, 0x20 MAYA_SSC.
    pub flag: u32,
    pub scale: [i32; 3],
    pub scale_ex0: [i32; 3],
    pub scale_ex1: [i32; 3],
    /// fx32, row-major `_00.._22`.
    pub rot: [i32; 9],
    pub trans: [i32; 3],
    /// Bytes NODEDESC advanced the SBC pointer.
    pub cmd_len: u32,
    /// MTX_RESTORE (flag 010/011), the joint function's matrix commands, MTX_STORE (001/011), in order.
    pub commands: Vec<GeCommand>,
}

pub const JNT_SCALE_ONE: u32 = 0x01;
pub const JNT_ROT_ZERO: u32 = 0x02;
pub const JNT_TRANS_ZERO: u32 = 0x04;
pub const JNT_SCALEEX0_ONE: u32 = 0x08;
pub const JNT_SCALEEX1_ONE: u32 = 0x10;
pub const JNT_MAYA_SSC: u32 = 0x20;

/// A NODEDESC command for [`G3dFile::node_descs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeDescCmd {
    /// The command at this absolute offset of the file (the model's SBC).
    InFile(usize),
    /// A command of the caller's: opcode (`0x06 | flags`), node, parent, flags, then up to two stack indices.
    Synthetic([u8; 6]),
}

/// The inputs of `NNSi_G3dSendTexSRTMaya` (the fields of `NNSG3dMatAnmResult` it reads).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MatAnmInput {
    /// `NNSG3dMatAnmResultFlag`: 0x01 SCALEONE, 0x02 ROTZERO, 0x04 TRANSZERO, 0x08 SET, 0x10 MULT.
    pub flag: u32,
    pub scale_s: i32,
    pub scale_t: i32,
    pub sin_r: i16,
    pub cos_r: i16,
    pub trans_s: i32,
    pub trans_t: i32,
    pub orig_width: u16,
    pub orig_height: u16,
    pub mag_w: i32,
    pub mag_h: i32,
}

/// What `NNSi_G3dSendTexSRTMaya` sent: one packed command (MTX_MODE, LOAD_4x4 or MULT_4x4, MTX_MODE) and its 18
/// parameter words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexMtxCommand {
    pub packed_op: u32,
    pub mode_before: u32,
    /// fx32 4×4, row-major `_00.._33`.
    pub matrix: [i32; 16],
    pub mode_after: u32,
}

/// What the gate found, for the checks of later calls.
#[derive(Debug, Clone, Default)]
struct Layout {
    /// Per model: node count, material count.
    models: Vec<(usize, usize)>,
    /// Per dictionary present: entry count, keyed by (kind, model; 0 for file-level dictionaries).
    dicts: std::collections::BTreeMap<(DictKind, usize), usize>,
    has_tex0: bool,
}

/// A model file that passed the input gate, in a 4-byte-aligned buffer of its own.
#[derive(Debug, Clone)]
pub struct G3dFile {
    words: Vec<u32>,
    len: usize,
    layout: Layout,
}

impl G3dFile {
    /// Copies `bytes` into an aligned buffer and checks that g3d's accessors cannot read outside it (the input
    /// gate, described above `gate` in this module's source and in docs/oracle.md). The check decides nothing about
    /// what g3d returns.
    pub fn new(bytes: &[u8]) -> Result<Self, OracleError> {
        let layout = gate(bytes)?;
        let mut words = vec![0u32; bytes.len().div_ceil(4)];
        for (w, chunk) in words.iter_mut().zip(bytes.chunks(4)) {
            let mut b = [0u8; 4];
            b[..chunk.len()].copy_from_slice(chunk);
            *w = u32::from_le_bytes(b);
        }
        Ok(Self {
            words,
            len: bytes.len(),
            layout,
        })
    }

    /// The file's bytes (as modified by [`G3dFile::bind`]).
    pub fn bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.words.iter().flat_map(|w| w.to_le_bytes()).collect();
        out.truncate(self.len);
        out
    }

    /// Models in the model set.
    pub fn model_count(&self) -> usize {
        self.layout.models.len()
    }

    /// Whether the file has a TEX0 block.
    pub fn has_tex0(&self) -> bool {
        self.layout.has_tex0
    }

    /// Entry count of a dictionary as the gate read it (`None`: no such dictionary).
    pub fn gate_dict_len(&self, kind: DictKind, model: usize) -> Option<usize> {
        let key = (kind, if kind.per_model() { model } else { 0 });
        self.layout.dicts.get(&key).copied()
    }

    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    fn check_dict(&self, kind: DictKind, model: usize) -> Result<usize, OracleError> {
        if kind.per_model() && model >= self.model_count() {
            return Err(OracleError::G3dIndex(format!(
                "model {model} of {}",
                self.model_count()
            )));
        }
        self.gate_dict_len(kind, model)
            .ok_or_else(|| OracleError::G3dIndex(format!("{kind:?}: no such dictionary")))
    }
}

#[cfg(tmds_oracle_game)]
impl G3dFile {
    fn buf(&self) -> &[u8] {
        // The words reinterpreted as bytes: same memory, 4-byte aligned, `len` bytes plus up to 3 of padding.
        let all: &[u8] = bytemuck_like::as_bytes(&self.words);
        &all[..self.len]
    }

    fn buf_mut(&mut self) -> &mut [u8] {
        let len = self.len;
        let all: &mut [u8] = bytemuck_like::as_bytes_mut(&mut self.words);
        &mut all[..len]
    }

    /// g3d's entry count of a dictionary (`None`: the file has no such dictionary).
    pub fn dict_len(&self, kind: DictKind, model: usize) -> Result<Option<usize>, OracleError> {
        if kind.per_model() && model >= self.model_count() {
            return Err(OracleError::G3dIndex(format!("model {model}")));
        }
        let _g = lock();
        Ok(crate::ffi::g3d_dict_count(
            self.buf(),
            kind as i32,
            model as u32,
        ))
    }

    /// Entry `idx`'s name (`NNS_G3dGetResNameByIdx`) and first data word (`NNS_G3dGetResDataByIdx`).
    pub fn dict_entry(
        &self,
        kind: DictKind,
        model: usize,
        idx: usize,
    ) -> Result<([u8; 16], u32), OracleError> {
        let n = self.check_dict(kind, model)?;
        if idx >= n {
            return Err(OracleError::G3dIndex(format!(
                "{kind:?} entry {idx} of {n}"
            )));
        }
        let _g = lock();
        Ok(crate::ffi::g3d_dict_entry(
            self.buf(),
            kind as i32,
            model as u32,
            idx as u32,
        ))
    }

    /// g3d's lookups of `name` (16 bytes, as `NNSG3dResName`) in a dictionary.
    pub fn find(&self, kind: DictKind, model: usize, name: &[u8; 16]) -> Result<Find, OracleError> {
        self.check_dict(kind, model)?;
        let _g = lock();
        let r = crate::ffi::g3d_find(self.buf(), kind as i32, model as u32, name);
        let idx = |v: i32| usize::try_from(v).ok();
        Ok(Find {
            typed: idx(r.typed),
            dict_idx: idx(r.dict_idx),
            data_idx: idx(r.data_idx),
            data_word: r.data_word,
        })
    }

    /// The model header and `NNSG3dResMdlInfo` through `NNS_G3dGetMdlInfo`.
    pub fn model_info(&self, model: usize) -> Result<ModelInfo, OracleError> {
        if model >= self.model_count() {
            return Err(OracleError::G3dIndex(format!("model {model}")));
        }
        let _g = lock();
        let r = crate::ffi::g3d_model_info(self.buf(), model as u32);
        Ok(ModelInfo {
            sbc_type: r.sbc_type as u8,
            scaling_rule: r.scaling_rule as u8,
            tex_mtx_mode: r.tex_mtx_mode as u8,
            num_node: r.num_node as u8,
            num_mat: r.num_mat as u8,
            num_shp: r.num_shp as u8,
            first_unused_mtx_stack_id: r.first_unused_mtx_stack_id as u8,
            pos_scale: r.pos_scale,
            inv_pos_scale: r.inv_pos_scale,
            num_vertex: r.num_vertex as u16,
            num_polygon: r.num_polygon as u16,
            num_triangle: r.num_triangle as u16,
            num_quad: r.num_quad as u16,
            box_: r.box_.map(|v| v as i16),
            box_pos_scale: r.box_pos_scale,
            box_inv_pos_scale: r.box_inv_pos_scale,
            ofs_sbc: r.ofs_sbc,
            ofs_mat: r.ofs_mat,
            ofs_shp: r.ofs_shp,
            ofs_evp_mtx: r.ofs_evp_mtx,
            size: r.size,
        })
    }

    /// Material `idx` of `model` through `model.c`'s accessors and `NNS_G3dGetMatDataByIdx`.
    pub fn material(&self, model: usize, idx: usize) -> Result<MaterialValues, OracleError> {
        let n = self.check_dict(DictKind::Materials, model)?;
        if idx >= n {
            return Err(OracleError::G3dIndex(format!("material {idx} of {n}")));
        }
        let _g = lock();
        let r = crate::ffi::g3d_material(self.buf(), model as u32, idx as u32);
        Ok(MaterialValues {
            diff: r.diff as u16,
            amb: r.amb as u16,
            spec: r.spec as u16,
            emi: r.emi as u16,
            light: r.light,
            polygon_mode: r.polygon_mode,
            cull_mode: r.cull_mode,
            polygon_id: r.polygon_id,
            alpha: r.alpha,
            fog: r.fog != 0,
            depth_test_cond: r.depth_test_cond != 0,
            one_dot: r.one_dot != 0,
            far_clip: r.far_clip != 0,
            xl_depth_update: r.xl_depth_update != 0,
            item_tag: r.item_tag as u16,
            size: r.size as u16,
            diff_amb: r.diff_amb,
            spec_emi: r.spec_emi,
            poly_attr: r.poly_attr,
            poly_attr_mask: r.poly_attr_mask,
            tex_image_param: r.tex_image_param,
            tex_image_param_mask: r.tex_image_param_mask,
            tex_pltt_base: r.tex_pltt_base as u16,
            flag: r.flag as u16,
            orig_width: r.orig_width as u16,
            orig_height: r.orig_height as u16,
            mag_w: r.mag_w,
            mag_h: r.mag_h,
        })
    }

    /// `NNS_G3dPlttGetRequiredSize` of the TEX0 (`None`: no TEX0).
    pub fn pltt_required_size(&self) -> Result<Option<u32>, OracleError> {
        let _g = lock();
        Ok(crate::ffi::g3d_pltt_required_size(self.buf()))
    }

    /// `NNS_G3dBindMdlTex` then `NNS_G3dBindMdlPltt` of `model` with `tex`'s TEX0, writing into this file's
    /// materials and binding flags as g3d does. `None` when `tex` has no TEX0; else the two `BOOL` results.
    /// The TEX0's VRAM keys are whatever the file holds (the gate does not require them; the ROM's are 0).
    /// The gate refused any file in which these writes could reach a byte g3d navigates by, so every later call
    /// on this file still reads structures the gate checked.
    pub fn bind(
        &mut self,
        model: usize,
        tex: &G3dFile,
    ) -> Result<Option<(bool, bool)>, OracleError> {
        if model >= self.model_count() {
            return Err(OracleError::G3dIndex(format!("model {model}")));
        }
        let _g = lock();
        let r = crate::ffi::g3d_bind(self.buf_mut(), model as u32, tex.buf());
        Ok((r >= 0).then_some((r & 1 != 0, r & 2 != 0)))
    }

    /// Runs the game's NODEDESC (`sbc_tm.c`) on each command in order, in one draw state set up as
    /// `G3dDrawInternal_` sets it for `model`. `None` when the model's scaling rule has no joint function in the
    /// game's tables (Si3d is disabled in TM's `cgtool.c`).
    pub fn node_descs(
        &self,
        model: usize,
        cmds: &[NodeDescCmd],
    ) -> Result<Option<Vec<JointResult>>, OracleError> {
        let nodes = self
            .layout
            .models
            .get(model)
            .map(|m| m.0)
            .ok_or_else(|| OracleError::G3dIndex(format!("model {model}")))?;
        // Synthetic commands go after the file's bytes in one buffer, each with 6 bytes.
        let mut buf = self.buf().to_vec();
        let mut offsets = Vec::with_capacity(cmds.len());
        for c in cmds {
            let at = match *c {
                NodeDescCmd::InFile(at) => at,
                NodeDescCmd::Synthetic(bytes) => {
                    let at = buf.len();
                    buf.extend_from_slice(&bytes);
                    at
                }
            };
            let cmd = buf
                .get(at..at.saturating_add(6))
                .filter(|s| s.len() == 6)
                .ok_or_else(|| {
                    OracleError::G3dIndex(format!("NODEDESC at {at:#x}: past the end"))
                })?;
            if cmd[0] & 0x1F != 0x06 {
                return Err(OracleError::G3dIndex(format!(
                    "command at {at:#x} is {:#04x}, not NODEDESC",
                    cmd[0]
                )));
            }
            let (node, parent) = (usize::from(cmd[1]), usize::from(cmd[2]));
            if node >= nodes || node >= JNT_MAX || parent >= JNT_MAX {
                return Err(OracleError::G3dIndex(format!(
                    "NODEDESC at {at:#x}: node {node} / parent {parent} (nodes {nodes}, max {JNT_MAX})"
                )));
            }
            offsets.push(
                u32::try_from(at).map_err(|_| OracleError::G3dIndex("offset too large".into()))?,
            );
        }
        let _g = lock();
        // The draw state reads the model through `file`, the commands through `cmds`: the same bytes here.
        let file = self.buf();
        let Some(raw) = crate::ffi::g3d_nodedescs(file, model as u32, &buf, &offsets) else {
            return Ok(None);
        };
        Ok(Some(
            raw.into_iter()
                .map(|r| {
                    let n = (r.op_count as usize).min(r.ops.len());
                    let commands = r.ops[..n]
                        .iter()
                        .map(|o| GeCommand {
                            op: o.op,
                            params: o.params[..(o.num as usize).min(o.params.len())].to_vec(),
                        })
                        .collect();
                    JointResult {
                        flag: r.flag,
                        scale: r.scale,
                        scale_ex0: r.scale_ex0,
                        scale_ex1: r.scale_ex1,
                        rot: r.rot,
                        trans: r.trans,
                        cmd_len: r.cmd_len,
                        commands,
                    }
                })
                .collect(),
        ))
    }
}

#[cfg(not(tmds_oracle_game))]
impl G3dFile {
    pub fn dict_len(&self, _: DictKind, _: usize) -> Result<Option<usize>, OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn dict_entry(
        &self,
        _: DictKind,
        _: usize,
        _: usize,
    ) -> Result<([u8; 16], u32), OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn find(&self, _: DictKind, _: usize, _: &[u8; 16]) -> Result<Find, OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn model_info(&self, _: usize) -> Result<ModelInfo, OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn material(&self, _: usize, _: usize) -> Result<MaterialValues, OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn pltt_required_size(&self) -> Result<Option<u32>, OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn bind(&mut self, _: usize, _: &G3dFile) -> Result<Option<(bool, bool)>, OracleError> {
        Err(OracleError::NotBuilt)
    }
    pub fn node_descs(
        &self,
        _: usize,
        _: &[NodeDescCmd],
    ) -> Result<Option<Vec<JointResult>>, OracleError> {
        Err(OracleError::NotBuilt)
    }
}

/// `NNSi_G3dSendTexSRTMaya` (the game's texture matrix, `cgtool/maya.c`) on `input`, as MAT calls it.
#[cfg(tmds_oracle_game)]
pub fn send_tex_srt_maya(input: &MatAnmInput) -> Result<TexMtxCommand, OracleError> {
    let raw = crate::ffi::G3dRawMatAnm {
        flag: input.flag,
        scale_s: input.scale_s,
        scale_t: input.scale_t,
        sin_r: i32::from(input.sin_r),
        cos_r: i32::from(input.cos_r),
        trans_s: input.trans_s,
        trans_t: input.trans_t,
        orig_width: u32::from(input.orig_width),
        orig_height: u32::from(input.orig_height),
        mag_w: input.mag_w,
        mag_h: input.mag_h,
    };
    let _g = lock();
    let op = crate::ffi::g3d_send_tex_srt_maya(&raw).ok_or_else(|| {
        OracleError::G3dIndex("NNSi_G3dSendTexSRTMaya did not send one command".into())
    })?;
    if op.num != 18 {
        return Err(OracleError::G3dIndex(format!(
            "NNSi_G3dSendTexSRTMaya sent {} parameter words, expected 18",
            op.num
        )));
    }
    let mut matrix = [0i32; 16];
    for (m, p) in matrix.iter_mut().zip(&op.params[1..17]) {
        *m = *p as i32;
    }
    Ok(TexMtxCommand {
        packed_op: op.op,
        mode_before: op.params[0],
        matrix,
        mode_after: op.params[17],
    })
}

#[cfg(not(tmds_oracle_game))]
pub fn send_tex_srt_maya(_: &MatAnmInput) -> Result<TexMtxCommand, OracleError> {
    Err(OracleError::NotBuilt)
}

#[cfg(tmds_oracle_game)]
fn lock() -> std::sync::MutexGuard<'static, ()> {
    // A panic while holding the lock leaves no partial state the next call depends on (each call sets up what it
    // reads), so a poisoned lock is still usable.
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Byte views of a `u32` buffer; the `unsafe` reinterpretation lives in `ffi.rs` (`u32` has no padding and every
/// byte pattern is valid both ways).
#[cfg(tmds_oracle_game)]
mod bytemuck_like {
    pub fn as_bytes(words: &[u32]) -> &[u8] {
        crate::ffi::words_as_bytes(words)
    }
    pub fn as_bytes_mut(words: &mut [u32]) -> &mut [u8] {
        crate::ffi::words_as_bytes_mut(words)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The input gate.
//
// g3d trusts its data. Before anything runs, `gate` follows every path the glue and the g3d functions it calls can
// take from the file header, and refuses the file (`OracleError::G3dRejected`) unless each read stays inside it:
// - header: 16 bytes; the block table at `headerSize` (4-byte aligned), each block offset inside the file;
// - every dictionary g3d reaches (model set, per model: nodes, materials, shapes, texture->material and
//   palette->material lists; TEX0 textures and palettes): 4-byte aligned; header and `numEntry + 1` tree nodes;
//   entry header (aligned) with the expected `sizeUnit` and `numEntry` entries of data; names (aligned, 16 bytes
//   each). With 16 entries or more (the only case g3d walks the tree): every node's links at most `numEntry`,
//   every `idxEntry` below it, every non-root `refBit` below 128 (the walk indexes the name's four words with
//   `refBit >> 5`); the walk ends because it continues only while `refBit` decreases;
// - models: 4-byte aligned, header + info (0x40 bytes); node data (aligned) with every part its flags announce
//   (translation 12, rotation 4 or 16, scale 24 bytes: Maya reads the inverse scale too), pivot index at most 8;
//   material block header, each material's 0x2C bytes (aligned); each binding list's material indices inside the
//   file and below the material count (the bind writes those materials);
// - TEX0 (when the file has two blocks or more, as NNS_G3dGetTex takes it): its 0x3C-byte header;
// - no overlap between what `bind` writes and what g3d navigates by. `NNS_G3dBindMdlTex` / `NNS_G3dBindMdlPltt`
//   write in place (kernel.c): each bound material's `texImageParam` (+0x14, `|=`, :800), `texPlttBase` (+0x1C,
//   :1066), `magW`/`magH` (+0x24..+0x2C, :804-809), and each binding entry's `flag` byte (entry +3, :813, :1070).
//   The gate records those as writable ranges (for every material and every binding entry, whether or not a bind
//   reaches it) and every structure read to find things as protected ranges: file header, block table, the block
//   headers used, every dictionary's header + tree, entry header, data and names (for the binding lists, each
//   entry's `offset`/`numIdx` bytes; the `flag` byte is the writable one), model headers (0x40), node data,
//   material block headers, binding index lists, the TEX0 header. A file in which a writable range overlaps a
//   protected one is refused: a bind could otherwise rewrite offsets, counts or indices under g3d (and the gate's
//   checks would no longer describe the file). Writable ranges may overlap each other (two materials sharing data:
//   values only). With these checks, every later call on the file, bound or not, reads what the gate checked.
// The gate decides nothing about lookups or values: a file that passes is run unchanged.
// ---------------------------------------------------------------------------------------------------------------

/// Byte ranges `[start, end)` the gate collects for the overlap check, with what each is (for the message).
#[derive(Default)]
struct Spans {
    protected: Vec<(usize, usize, String)>,
    writable: Vec<(usize, usize, String)>,
}

impl Spans {
    fn protect(&mut self, at: usize, len: usize, what: impl Into<String>) {
        if len > 0 {
            self.protected.push((at, at + len, what.into()));
        }
    }

    fn write(&mut self, at: usize, len: usize, what: impl Into<String>) {
        if len > 0 {
            self.writable.push((at, at + len, what.into()));
        }
    }

    /// Refuses the file if any writable range overlaps any protected range. Sorted sweep: O((W + P) log P).
    fn check(mut self) -> Result<(), OracleError> {
        self.protected.sort_by_key(|p| p.0);
        // max_end[i] = the index of the range with the largest end among protected[..=i].
        let mut max_end: Vec<usize> = Vec::with_capacity(self.protected.len());
        for (i, p) in self.protected.iter().enumerate() {
            let b = match max_end.last() {
                Some(&b) if self.protected[b].1 >= p.1 => b,
                _ => i,
            };
            max_end.push(b);
        }
        for (s, e, what) in &self.writable {
            // Protected ranges starting before `e`; the one among them reaching furthest must end at or before `s`.
            let n = self.protected.partition_point(|p| p.0 < *e);
            if n == 0 {
                continue;
            }
            let (ps, pe, pwhat) = &self.protected[max_end[n - 1]];
            if pe > s {
                return Err(reject(format!(
                    "{what} ({s:#x}..{e:#x}), which a bind writes, overlaps {pwhat} ({ps:#x}..{pe:#x})"
                )));
            }
        }
        Ok(())
    }
}

struct Reader<'a> {
    b: &'a [u8],
}

fn reject(why: String) -> OracleError {
    OracleError::G3dRejected(why)
}

impl Reader<'_> {
    fn need(&self, at: usize, len: usize, what: &str) -> Result<(), OracleError> {
        match at.checked_add(len) {
            Some(end) if end <= self.b.len() => Ok(()),
            _ => Err(reject(format!(
                "{what}: {len} bytes at {at:#x} are past the end ({:#x})",
                self.b.len()
            ))),
        }
    }

    fn aligned(&self, at: usize, what: &str) -> Result<(), OracleError> {
        if at.is_multiple_of(4) {
            Ok(())
        } else {
            Err(reject(format!("{what} at {at:#x} is not 4-byte aligned")))
        }
    }

    fn u8(&self, at: usize, what: &str) -> Result<u8, OracleError> {
        self.need(at, 1, what)?;
        Ok(self.b[at])
    }

    fn u16(&self, at: usize, what: &str) -> Result<u16, OracleError> {
        self.need(at, 2, what)?;
        Ok(u16::from_le_bytes([self.b[at], self.b[at + 1]]))
    }

    fn u32(&self, at: usize, what: &str) -> Result<u32, OracleError> {
        self.need(at, 4, what)?;
        Ok(u32::from_le_bytes([
            self.b[at],
            self.b[at + 1],
            self.b[at + 2],
            self.b[at + 3],
        ]))
    }

    fn add(at: usize, rel: u32, what: &str) -> Result<usize, OracleError> {
        at.checked_add(rel as usize)
            .ok_or_else(|| reject(format!("{what}: offset overflows")))
    }

    /// Checks a dictionary and records its parts as protected (its data too unless `data_protected` is false: the
    /// binding lists, whose entries the caller records byte by byte); returns (entry count, absolute offset of
    /// entry 0's data).
    fn dict(
        &self,
        at: usize,
        unit: u16,
        what: &str,
        spans: &mut Spans,
        data_protected: bool,
    ) -> Result<(usize, usize), OracleError> {
        self.aligned(at, what)?;
        let num = usize::from(self.u8(at + 1, what)?);
        self.need(at, 8 + 4 * (num + 1), what)?;
        spans.protect(at, 8 + 4 * (num + 1), format!("{what} header and tree"));
        if num >= 16 {
            for k in 0..=num {
                let n = at + 8 + 4 * k;
                let (ref_bit, left, right, entry) = (
                    self.b[n],
                    usize::from(self.b[n + 1]),
                    usize::from(self.b[n + 2]),
                    usize::from(self.b[n + 3]),
                );
                if left > num || right > num || entry >= num || (k > 0 && ref_bit >= 128) {
                    return Err(reject(format!(
                        "{what}: tree node {k} (refBit {ref_bit}, left {left}, right {right}, entry {entry}) \
                         is out of range for {num} entries"
                    )));
                }
            }
        }
        let eh = Self::add(at, u32::from(self.u16(at + 6, what)?), what)?;
        self.aligned(eh, what)?;
        let size_unit = self.u16(eh, what)?;
        if size_unit != unit {
            return Err(reject(format!(
                "{what}: sizeUnit {size_unit}, expected {unit}"
            )));
        }
        self.need(eh + 4, usize::from(unit) * num, what)?;
        spans.protect(eh, 4, format!("{what} entry header"));
        if data_protected {
            spans.protect(eh + 4, usize::from(unit) * num, format!("{what} data"));
        }
        let names = Self::add(eh, u32::from(self.u16(eh + 2, what)?), what)?;
        self.aligned(names, what)?;
        self.need(names, 16 * num, what)?;
        spans.protect(names, 16 * num, format!("{what} names"));
        Ok((num, eh + 4))
    }
}

fn gate(bytes: &[u8]) -> Result<Layout, OracleError> {
    let r = Reader { b: bytes };
    let mut layout = Layout::default();
    let mut spans = Spans::default();
    r.need(0, 16, "file header")?;
    spans.protect(0, 16, "file header");
    let header_size = usize::from(r.u16(12, "headerSize")?);
    let blocks = usize::from(r.u16(14, "dataBlocks")?);
    if blocks == 0 {
        return Err(reject("no data blocks".into()));
    }
    r.aligned(header_size, "block table")?;
    r.need(header_size, 4 * blocks, "block table")?;
    spans.protect(header_size, 4 * blocks, "block table");
    let block = |i: usize, spans: &mut Spans| -> Result<usize, OracleError> {
        let at = r.u32(header_size + 4 * i, "block table")? as usize;
        r.aligned(at, "block")?;
        r.need(at, 8, "block header")?;
        spans.protect(at, 8, format!("block {i} header"));
        Ok(at)
    };

    // Model set.
    let set = block(0, &mut spans)?;
    let (num_models, set_data) = r.dict(set + 8, 4, "model set dictionary", &mut spans, true)?;
    layout.dicts.insert((DictKind::Models, 0), num_models);
    for m in 0..num_models {
        let mdl = Reader::add(set, r.u32(set_data + 4 * m, "model offset")?, "model")?;
        let what = format!("model {m}");
        r.aligned(mdl, &what)?;
        r.need(mdl, 0x40, &what)?;
        spans.protect(mdl, 0x40, format!("model {m} header"));

        // Nodes (data offsets from the node dictionary, as NNS_G3dGetNodeDataByIdx).
        let node_info = mdl + 0x40;
        let (num_nodes, node_data) = r.dict(node_info, 4, "node dictionary", &mut spans, true)?;
        layout.dicts.insert((DictKind::Nodes, m), num_nodes);
        for k in 0..num_nodes {
            let nd = Reader::add(node_info, r.u32(node_data + 4 * k, "node")?, "node data")?;
            r.aligned(nd, "node data")?;
            let flag = r.u16(nd, "node data")?;
            let mut len = 4usize;
            if flag & 0x0001 == 0 {
                len += 12;
            }
            if flag & 0x0002 == 0 {
                if flag & 0x0008 != 0 {
                    len += 4;
                    let pivot = (flag & 0x00F0) >> 4;
                    if pivot > 8 {
                        return Err(reject(format!("node {k}: pivot index {pivot}")));
                    }
                } else {
                    len += 16;
                }
            }
            if flag & 0x0004 == 0 {
                len += 24;
            }
            r.need(nd, len, "node data")?;
            spans.protect(nd, len, format!("model {m} node {k} data"));
        }

        // Materials (NNS_G3dGetMat, NNS_G3dGetMatDataByIdx).
        let mat = Reader::add(mdl, r.u32(mdl + 8, "ofsMat")?, "material block")?;
        r.aligned(mat, "material block")?;
        r.need(mat, 4, "material block")?;
        spans.protect(mat, 4, format!("model {m} material block header"));
        let (num_mats, mat_data) = r.dict(mat + 4, 4, "material dictionary", &mut spans, true)?;
        layout.dicts.insert((DictKind::Materials, m), num_mats);
        for k in 0..num_mats {
            let md = Reader::add(mat, r.u32(mat_data + 4 * k, "material")?, "material data")?;
            r.aligned(md, "material data")?;
            r.need(md, 0x2C, "material data")?;
            // What a bind writes (kernel.c :800, :804-809, :1066).
            let w = format!("model {m} material {k}");
            spans.write(md + 0x14, 4, format!("{w} texImageParam"));
            spans.write(md + 0x1C, 2, format!("{w} texPlttBase"));
            spans.write(md + 0x24, 8, format!("{w} magW/magH"));
        }
        for (kind, ofs_at) in [(DictKind::TexToMat, mat), (DictKind::PlttToMat, mat + 2)] {
            let what = format!("{kind:?} dictionary");
            let d = Reader::add(mat, u32::from(r.u16(ofs_at, &what)?), &what)?;
            let (n, data) = r.dict(d, 4, &what, &mut spans, false)?;
            layout.dicts.insert((kind, m), n);
            for k in 0..n {
                let e = data + 4 * k;
                // offset (u16) and numIdx (u8) are read to find the materials; flag (u8) is written (:813, :1070).
                spans.protect(e, 3, format!("model {m} {kind:?} entry {k}"));
                spans.write(e + 3, 1, format!("model {m} {kind:?} entry {k} flag"));
                let list = Reader::add(mat, u32::from(r.u16(e, &what)?), &what)?;
                let count = usize::from(r.u8(e + 2, &what)?);
                r.need(list, count, &what)?;
                spans.protect(
                    list,
                    count,
                    format!("model {m} {kind:?} entry {k} material list"),
                );
                if let Some(&bad) = bytes[list..list + count]
                    .iter()
                    .find(|&&i| usize::from(i) >= num_mats)
                {
                    return Err(reject(format!(
                        "{what} entry {k}: material {bad} of {num_mats}"
                    )));
                }
            }
        }

        // Shapes (NNS_G3dGetShp): only the dictionary is read.
        let shp = Reader::add(mdl, r.u32(mdl + 12, "ofsShp")?, "shape block")?;
        let (num_shps, _) = r.dict(shp, 4, "shape dictionary", &mut spans, true)?;
        layout.dicts.insert((DictKind::Shapes, m), num_shps);

        layout.models.push((num_nodes, num_mats));
    }

    // TEX0, as NNS_G3dGetTex takes it: the second block (one block: none, for a model file).
    if blocks >= 2 {
        let tex = block(1, &mut spans)?;
        r.need(tex, 0x3C, "TEX0 header")?;
        spans.protect(tex, 0x3C, "TEX0 header");
        let (n, _) = r.dict(
            tex + 0x3C,
            DictKind::Textures.unit(),
            "texture dictionary",
            &mut spans,
            true,
        )?;
        layout.dicts.insert((DictKind::Textures, 0), n);
        let pd = Reader::add(
            tex,
            u32::from(r.u16(tex + 0x34, "plttInfo.ofsDict")?),
            "palettes",
        )?;
        let (n, _) = r.dict(
            pd,
            DictKind::Palettes.unit(),
            "palette dictionary",
            &mut spans,
            true,
        )?;
        layout.dicts.insert((DictKind::Palettes, 0), n);
        layout.has_tex0 = true;
    } else if r.u32(0, "signature")? == u32::from_le_bytes(*b"BTX0") {
        // NNS_G3dGetTex would take block 0 as a TEX0; the oracle runs model files only.
        return Err(reject("a one-block BTX0 file is not a model file".into()));
    }
    spans.check()?;
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_model() -> Vec<u8> {
        tiny().file
    }

    fn tiny_model_with_node() -> (Vec<u8>, usize) {
        let t = tiny();
        (t.file, t.node_data)
    }

    /// Absolute offsets in [`tiny`]'s file.
    struct Tiny {
        file: Vec<u8>,
        node_data: usize,
        /// The material block.
        mat: usize,
        /// The material dictionary's data word of material 0 (its offset from the material block).
        mat_entry: usize,
        /// Material 0's data.
        mat_data: usize,
        /// The texture->material dictionary and its entry 0 (offset u16, numIdx u8, flag u8).
        tex_to_mat: usize,
        tex_entry: usize,
        /// Entry 0's material index list.
        list: usize,
    }

    /// A tiny synthetic model file (our own bytes): one model, one node, one material, one texture->material entry
    /// "t" listing material 0, one shape, no TEX0.
    fn tiny() -> Tiny {
        let (file, node_data, mat) = tiny_parts();
        let rd16 = |at: usize| usize::from(u16::from_le_bytes([file[at], file[at + 1]]));
        let rd32 = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        // Material dictionary at mat + 4: entry header at + ofsEntry, data after the 4-byte entry header.
        let mat_entry = mat + 4 + rd16(mat + 4 + 6) + 4;
        let mat_data = mat + rd32(mat_entry);
        let tex_to_mat = mat + rd16(mat);
        let tex_entry = tex_to_mat + rd16(tex_to_mat + 6) + 4;
        let list = mat + rd16(tex_entry);
        Tiny {
            file,
            node_data,
            mat,
            mat_entry,
            mat_data,
            tex_to_mat,
            tex_entry,
            list,
        }
    }

    /// The file, the node data's and the material block's absolute offsets.
    fn tiny_parts() -> (Vec<u8>, usize, usize) {
        fn dict(names: &[&str], data: &[u32]) -> Vec<u8> {
            let n = names.len();
            let mut d = vec![0u8, n as u8];
            let ofs_entry = 8 + 4 * (n + 1);
            let size = ofs_entry + 4 + 4 * n + 16 * n;
            d.extend_from_slice(&(size as u16).to_le_bytes());
            d.extend_from_slice(&8u16.to_le_bytes());
            d.extend_from_slice(&(ofs_entry as u16).to_le_bytes());
            d.extend(std::iter::repeat_n(0u8, 4 * (n + 1)));
            d.extend_from_slice(&4u16.to_le_bytes());
            d.extend_from_slice(&((4 + 4 * n) as u16).to_le_bytes());
            for w in data {
                d.extend_from_slice(&w.to_le_bytes());
            }
            for name in names {
                let mut b = [0u8; 16];
                b[..name.len()].copy_from_slice(name.as_bytes());
                d.extend_from_slice(&b);
            }
            d
        }
        // Model layout (offsets from the model): header 0x40, node dict at 0x40, node data, material block, shape
        // block.
        let node_dict_len = dict(&["n"], &[0]).len();
        let node_data_at = 0x40 + node_dict_len; // node data offset from the node info (0x40)
        let node = 7u16.to_le_bytes(); // TRANS_ZERO | ROT_ZERO | SCALE_ONE
        let mut model = vec![0u8; 0x40];
        model.extend(dict(&["n"], &[(node_data_at - 0x40) as u32]));
        model.extend_from_slice(&node);
        model.extend_from_slice(&0x1000u16.to_le_bytes());
        let mat_at = model.len();
        // Material block: two u16 offsets, the dictionary, the texture->material dictionary (one entry), an empty
        // palette->material dictionary, one material, the entry's index list (material 0, padded to 4 bytes).
        let mat_dict_len = dict(&["m"], &[0]).len();
        let empty = dict(&[], &[]);
        let tex_to_mat = 4 + mat_dict_len;
        let pltt_to_mat = tex_to_mat + dict(&["t"], &[0]).len();
        let mat_data = pltt_to_mat + empty.len();
        let list = mat_data + 0x2C;
        let mut mat = Vec::new();
        mat.extend_from_slice(&(tex_to_mat as u16).to_le_bytes());
        mat.extend_from_slice(&(pltt_to_mat as u16).to_le_bytes());
        mat.extend(dict(&["m"], &[mat_data as u32]));
        mat.extend(dict(&["t"], &[list as u32 | (1 << 16)]));
        mat.extend(&empty);
        mat.extend(vec![0u8; 0x2C]);
        mat.extend([0u8; 4]);
        model.extend(&mat);
        let shp_at = model.len();
        model.extend(dict(&["s"], &[0]));
        model[8..12].copy_from_slice(&(mat_at as u32).to_le_bytes());
        model[12..16].copy_from_slice(&(shp_at as u32).to_le_bytes());
        let model_len = model.len() as u32;
        model[0..4].copy_from_slice(&model_len.to_le_bytes());

        let set_dict = dict(&["model"], &[0]);
        let model_at = 8 + set_dict.len();
        let mut set = b"MDL0".to_vec();
        set.extend_from_slice(&0u32.to_le_bytes());
        let mut sd = set_dict;
        let e = sd.len() - 16 - 4;
        sd[e..e + 4].copy_from_slice(&(model_at as u32).to_le_bytes());
        set.extend(sd);
        set.extend(model);
        let set_len = set.len() as u32;
        set[4..8].copy_from_slice(&set_len.to_le_bytes());

        let mut file = b"BMD0".to_vec();
        file.extend_from_slice(&0xFEFFu16.to_le_bytes());
        file.extend_from_slice(&2u16.to_le_bytes());
        file.extend_from_slice(&((20 + set.len()) as u32).to_le_bytes());
        file.extend_from_slice(&16u16.to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&20u32.to_le_bytes());
        file.extend(set);
        (file, 20 + model_at + node_data_at, 20 + model_at + mat_at)
    }

    #[test]
    fn gate_accepts_a_well_formed_file() {
        let f = G3dFile::new(&tiny_model()).expect("gate");
        assert_eq!(f.model_count(), 1);
        assert!(!f.has_tex0());
        assert_eq!(f.gate_dict_len(DictKind::Materials, 0), Some(1));
        assert_eq!(f.gate_dict_len(DictKind::Textures, 0), None);
        assert_eq!(f.bytes(), tiny_model());
    }

    fn put32(f: &mut [u8], at: usize, v: usize) {
        f[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
    }

    fn put16(f: &mut [u8], at: usize, v: usize) {
        f[at..at + 2].copy_from_slice(&(v as u16).to_le_bytes());
    }

    fn rejected_for_overlap(f: &[u8]) -> bool {
        matches!(G3dFile::new(f), Err(OracleError::G3dRejected(why)) if why.contains("overlaps"))
    }

    #[test]
    fn tiny_model_has_a_binding_entry() {
        let t = tiny();
        let f = G3dFile::new(&t.file).expect("gate");
        assert_eq!(f.gate_dict_len(DictKind::TexToMat, 0), Some(1));
        assert_eq!(f.gate_dict_len(DictKind::PlttToMat, 0), Some(0));
        assert_eq!(t.file[t.tex_entry + 2], 1, "numIdx");
        assert_eq!(t.file[t.list], 0, "lists material 0");
        assert_eq!(t.list, t.mat_data + 0x2C);
        // Material block header (4), then the one-entry material dictionary (8 + 2 tree nodes + 4 + 4 + 16 = 40).
        assert_eq!(t.tex_to_mat, t.mat + 44);
    }

    /// C1: a bind writes material fields and binding flags in place, so the gate refuses files where those bytes
    /// overlap anything g3d navigates by.
    #[test]
    fn gate_rejects_writable_ranges_over_navigation_data() {
        let t = tiny();
        assert!(G3dFile::new(&t.file).is_ok());

        // Material 0's data placed on the material dictionary (its texImageParam would rewrite the tree/entry
        // header).
        let mut f = t.file.clone();
        put32(&mut f, t.mat_entry, 4);
        assert!(
            rejected_for_overlap(&f),
            "material data over the material dictionary"
        );

        // Material 0's magW/magH placed on the binding entry's offset/numIdx.
        let mut f = t.file.clone();
        put32(&mut f, t.mat_entry, t.tex_entry - 0x24 - t.mat);
        assert!(rejected_for_overlap(&f), "magW/magH over a binding entry");

        // The binding entry's index list placed on material 0's texImageParam.
        let mut f = t.file.clone();
        put16(&mut f, t.tex_entry, t.mat_data + 0x14 - t.mat);
        assert!(rejected_for_overlap(&f), "index list over texImageParam");

        // The texture->material dictionary aliasing the material dictionary: the entry's flag byte (written) is the
        // top byte of material 0's offset word (read).
        let mut f = t.file.clone();
        put16(&mut f, t.mat, 4);
        assert!(
            rejected_for_overlap(&f),
            "binding flags over material offsets"
        );

        // Control: writable ranges may overlap each other. The palette->material dictionary aliasing the
        // texture->material one shares its entry (same flag byte, same list): accepted.
        let mut f = t.file.clone();
        put16(&mut f, t.mat + 2, t.tex_to_mat - t.mat);
        let g = G3dFile::new(&f).expect("two binding lists sharing entries");
        assert_eq!(g.gate_dict_len(DictKind::PlttToMat, 0), Some(1));
    }

    #[test]
    fn overlap_check_sees_a_long_earlier_range() {
        let mut s = Spans::default();
        s.protect(0, 100, "long");
        s.protect(10, 10, "short");
        s.write(50, 4, "inside the long one, after the short one");
        assert!(s.check().is_err());
        let mut s = Spans::default();
        s.protect(0, 10, "a");
        s.protect(20, 10, "b");
        s.write(10, 10, "between");
        s.write(30, 4, "after");
        s.write(0, 0, "empty");
        assert!(s.check().is_ok());
    }

    #[test]
    fn gate_rejects_every_truncation_and_never_panics() {
        let file = tiny_model();
        for len in 0..file.len() {
            assert!(
                G3dFile::new(&file[..len]).is_err(),
                "a file cut to {len} of {} bytes passed",
                file.len()
            );
        }
        // Single-byte mutations: never a panic (the result may be either).
        for i in 0..file.len() {
            for v in [0x00, 0x01, 0x7F, 0x80, 0xFF] {
                let mut m = file.clone();
                m[i] = v;
                let _ = G3dFile::new(&m);
            }
        }
    }

    #[test]
    fn gate_rejects_a_pivot_index_past_the_table() {
        let (mut f, nd) = tiny_model_with_node();
        assert_eq!(u16::from_le_bytes([f[nd], f[nd + 1]]), 7, "node flag");
        // TRANS_ZERO | SCALE_ONE | PIVOT_EXIST, pivot index 9 (pivotUtil_ has 9 rows); 4 bytes of A, B follow
        // (the file's last bytes are the shape dictionary, so the length check alone would pass).
        f[nd..nd + 2].copy_from_slice(&(0x0001u16 | 0x0004 | 0x0008 | 0x0090).to_le_bytes());
        assert!(matches!(G3dFile::new(&f), Err(OracleError::G3dRejected(_))));
        // Index 8 is the last valid one.
        f[nd..nd + 2].copy_from_slice(&(0x0001u16 | 0x0004 | 0x0008 | 0x0080).to_le_bytes());
        assert!(G3dFile::new(&f).is_ok());
    }

    #[test]
    fn calls_without_the_oracle_report_not_built() {
        if cfg!(tmds_oracle_game) {
            return;
        }
        let f = G3dFile::new(&tiny_model()).unwrap();
        assert_eq!(
            f.find(DictKind::Models, 0, &[0; 16]),
            Err(OracleError::NotBuilt)
        );
        assert_eq!(
            send_tex_srt_maya(&MatAnmInput::default()),
            Err(OracleError::NotBuilt)
        );
    }
}
