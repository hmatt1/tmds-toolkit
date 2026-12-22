/* Glue between the Rust oracle (src/g3d.rs) and NitroSystem g3d as the game ships it, host-built from the
 * decompilation (build.rs, build_g3d). Written for tmds-oracle; not NitroSystem code.
 *
 * The glue stays dumb: it locates structures only through g3d's own accessors (NNS_G3dGetMdlSet,
 * NNS_G3dGetMdlByIdx, NNS_G3dGetMat, ..., res_struct_accessor*.h), calls the g3d function under test and copies
 * the result into flat structs. The Rust side has checked (g3d::G3dFile::new) that every structure these calls
 * reach is inside the buffer, so g3d's unchecked reads stay in bounds. See docs/oracle.md, "g3d".
 *
 * g3d functions run here (all compiled from the checkout, none rewritten):
 * - dictionaries: NNS_G3dGetResDictIdxByName, NNS_G3dGetResDataByName (binres/res_struct_accessor.c) and the
 *   typed lookups built on them (NNS_G3dGet{Mdl,Node,Mat,Shp,Tex,Pltt}IdxByName, NNS_G3dGet{Tex,Pltt}DataByName);
 * - binding: NNS_G3dBindMdlTex, NNS_G3dBindMdlPltt, NNS_G3dPlttGetRequiredSize (kernel.c);
 * - materials: the NNS_G3dMdlGetMdl* accessors (model.c);
 * - nodes: the game's NNSi_G3dFuncSbc_NODEDESC and getRotDataByNodeData_ (sbc_tm.c, cut out at build time) with
 *   the joint scale/matrix functions of cgtool.c's tables (cgtool/basic.c, cgtool/maya.c);
 * - texture matrix: NNSi_G3dSendTexSRTMaya (cgtool/maya.c).
 */
#include <stddef.h>
#include <string.h>

#include <nitro.h>
#include <nnsys/g3d/binres/res_struct.h>
#include <nnsys/g3d/binres/res_struct_accessor.h>
#include <nnsys/g3d/kernel.h>
#include <nnsys/g3d/anm.h>
#include <nnsys/g3d/sbc.h>
#include <nnsys/g3d/cgtool.h>
#include <nnsys/g3d/cgtool/maya.h>
#include <nnsys/g3d/gecom.h>
#include <nnsys/g3d/model.h>
#include <nnsys/g3d/util.h>

/* The structures read from model files must keep the DS layout on the host. */
_Static_assert(sizeof(NNSG3dResDictTreeNode) == 4, "dictionary tree node");
_Static_assert(offsetof(NNSG3dResDict, node) == 8, "dictionary header");
_Static_assert(sizeof(NNSG3dResName) == 16, "resource name");
_Static_assert(sizeof(NNSG3dResFileHeader) == 16, "file header");
_Static_assert(sizeof(NNSG3dResDataBlockHeader) == 8, "block header");
_Static_assert(offsetof(NNSG3dResMdlSet, dict) == 8, "model set");
_Static_assert(sizeof(NNSG3dResMdlInfo) == 0x2C, "model info");
_Static_assert(offsetof(NNSG3dResMdl, nodeInfo) == 0x40, "model header");
_Static_assert(sizeof(NNSG3dResNodeData) == 4, "node data header");
_Static_assert(offsetof(NNSG3dResMat, dict) == 4, "material block");
_Static_assert(sizeof(NNSG3dResMatData) == 0x2C, "material data");
_Static_assert(sizeof(NNSG3dResDictTexToMatIdxData) == 4, "texture->material entry");
_Static_assert(sizeof(NNSG3dResDictPlttToMatIdxData) == 4, "palette->material entry");
_Static_assert(offsetof(NNSG3dResTex, dict) == 0x3C, "TEX0 header");
_Static_assert(sizeof(NNSG3dResDictTexData) == 8, "texture entry");
_Static_assert(sizeof(NNSG3dResDictPlttData) == 4, "palette entry");

/* ------------------------------------------------------------------------------------------------------------
 * The geometry-command buffer: NNS_G3dGeBufferOP_N (gecom.c, which writes the geometry FIFO) is replaced by a
 * recorder. g3d's inline NNS_G3dGeBufferData_N (gecom_inline.h) calls it with the packed command word as `op`.
 * ------------------------------------------------------------------------------------------------------------ */
#define TMDS_G3D_MAX_OPS 8
#define TMDS_G3D_MAX_PARAMS 32

typedef struct {
    u32 op;
    u32 num;
    u32 params[TMDS_G3D_MAX_PARAMS];
} TmdsG3dOp;

static TmdsG3dOp recorded[TMDS_G3D_MAX_OPS];
static u32 recorded_count;
static u32 recorded_overflow;

void NNS_G3dGeBufferOP_N(u32 op, const u32* args, u32 num) {
    if (recorded_count >= TMDS_G3D_MAX_OPS || num > TMDS_G3D_MAX_PARAMS) {
        recorded_overflow = 1;
        return;
    }
    TmdsG3dOp* r = &recorded[recorded_count++];
    r->op = op;
    r->num = num;
    memset(r->params, 0, sizeof(r->params));
    if (args != NULL && num > 0) {
        memcpy(r->params, args, num * sizeof(u32));
    }
}

static void record_reset(void) {
    recorded_count = 0;
    recorded_overflow = 0;
}

/* sbc.c defines these in the game (sbc_tm.c:2124); sbc.c is not compiled here. */
NNSG3dRS* NNS_G3dRS;
NNSG3dRSOnGlb NNS_G3dRSOnGlb;

/* The game's NODEDESC and its rotation helper, cut verbatim out of sbc_tm.c by build.rs. */
#include "g3d_get_rot_data.inc"
#include "g3d_sbc_nodedesc.inc"

/* ------------------------------------------------------------------------------------------------------------
 * Locating dictionaries, through g3d's accessors only.
 * ------------------------------------------------------------------------------------------------------------ */
enum {
    TMDS_G3D_DICT_MODELS = 0,
    TMDS_G3D_DICT_NODES = 1,
    TMDS_G3D_DICT_MATERIALS = 2,
    TMDS_G3D_DICT_SHAPES = 3,
    TMDS_G3D_DICT_TEX_TO_MAT = 4,
    TMDS_G3D_DICT_PLTT_TO_MAT = 5,
    TMDS_G3D_DICT_TEXTURES = 6,
    TMDS_G3D_DICT_PALETTES = 7
};

static NNSG3dResMdl* model_of(const u8* file, u32 mdl) {
    NNSG3dResMdlSet* set = NNS_G3dGetMdlSet((const NNSG3dResFileHeader*)file);
    return NNS_G3dGetMdlByIdx(set, mdl);
}

static const NNSG3dResDict* dict_of(const u8* file, int kind, u32 mdl) {
    const NNSG3dResFileHeader* header = (const NNSG3dResFileHeader*)file;
    switch (kind) {
    case TMDS_G3D_DICT_MODELS:
        return &NNS_G3dGetMdlSet(header)->dict;
    case TMDS_G3D_DICT_NODES:
        return &NNS_G3dGetNodeInfo(model_of(file, mdl))->dict;
    case TMDS_G3D_DICT_MATERIALS:
        return &NNS_G3dGetMat(model_of(file, mdl))->dict;
    case TMDS_G3D_DICT_SHAPES:
        return &NNS_G3dGetShp(model_of(file, mdl))->dict;
    case TMDS_G3D_DICT_TEX_TO_MAT: {
        /* As NNS_G3dBindMdlTex (kernel.c:856-857). */
        NNSG3dResMat* mat = NNS_G3dGetMat(model_of(file, mdl));
        return (const NNSG3dResDict*)((u8*)mat + mat->ofsDictTexToMatList);
    }
    case TMDS_G3D_DICT_PLTT_TO_MAT: {
        /* As NNS_G3dBindMdlPltt (kernel.c:1091-1092). */
        NNSG3dResMat* mat = NNS_G3dGetMat(model_of(file, mdl));
        return (const NNSG3dResDict*)((u8*)mat + mat->ofsDictPlttToMatList);
    }
    case TMDS_G3D_DICT_TEXTURES: {
        NNSG3dResTex* tex = NNS_G3dGetTex(header);
        return tex != NULL ? &tex->dict : NULL;
    }
    case TMDS_G3D_DICT_PALETTES: {
        /* As NNS_G3dGetPlttDataByName (res_struct_accessor_inline.h:369). */
        NNSG3dResTex* tex = NNS_G3dGetTex(header);
        return tex != NULL ? (const NNSG3dResDict*)((u8*)tex + tex->plttInfo.ofsDict) : NULL;
    }
    default:
        return NULL;
    }
}

/* numEntry, or -1 when the dictionary does not exist (no TEX0). */
int tmds_g3d_dict_count(const u8* file, int kind, u32 mdl) {
    const NNSG3dResDict* d = dict_of(file, kind, mdl);
    return d != NULL ? d->numEntry : -1;
}

/* Entry idx's name and first data word (NNS_G3dGetResNameByIdx / NNS_G3dGetResDataByIdx). */
void tmds_g3d_dict_entry(const u8* file, int kind, u32 mdl, u32 idx, u8 name[16], u32* data_word) {
    const NNSG3dResDict* d = dict_of(file, kind, mdl);
    memcpy(name, NNS_G3dGetResNameByIdx(d, idx), 16);
    memcpy(data_word, NNS_G3dGetResDataByIdx(d, idx), 4);
}

typedef struct {
    /* The typed lookup g3d has for this dictionary (NNS_G3dGetMdlIdxByName, ...), else NNS_G3dGetResDictIdxByName. */
    s32 typed;
    /* NNS_G3dGetResDictIdxByName. */
    s32 dict_idx;
    /* NNS_G3dGetResDataByName (or the typed data lookup): the entry its pointer points at, -1 for NULL; and that
       entry's first data word. */
    s32 data_idx;
    u32 data_word;
} TmdsG3dFind;

void tmds_g3d_find(const u8* file, int kind, u32 mdl, const u8 name_bytes[16], TmdsG3dFind* out) {
    const NNSG3dResFileHeader* header = (const NNSG3dResFileHeader*)file;
    const NNSG3dResDict* d = dict_of(file, kind, mdl);
    NNSG3dResName name;
    const void* data;
    memcpy(&name, name_bytes, 16);

    out->dict_idx = NNS_G3dGetResDictIdxByName(d, &name);
    switch (kind) {
    case TMDS_G3D_DICT_MODELS:
        out->typed = NNS_G3dGetMdlIdxByName(NNS_G3dGetMdlSet(header), &name);
        break;
    case TMDS_G3D_DICT_NODES:
        out->typed = NNS_G3dGetNodeIdxByName(NNS_G3dGetNodeInfo(model_of(file, mdl)), &name);
        break;
    case TMDS_G3D_DICT_MATERIALS:
        out->typed = NNS_G3dGetMatIdxByName(NNS_G3dGetMat(model_of(file, mdl)), &name);
        break;
    case TMDS_G3D_DICT_SHAPES:
        out->typed = NNS_G3dGetShpIdxByName(NNS_G3dGetShp(model_of(file, mdl)), &name);
        break;
    case TMDS_G3D_DICT_TEXTURES:
        out->typed = NNS_G3dGetTexIdxByName(NNS_G3dGetTex(header), &name);
        break;
    case TMDS_G3D_DICT_PALETTES:
        out->typed = NNS_G3dGetPlttIdxByName(NNS_G3dGetTex(header), &name);
        break;
    default:
        out->typed = out->dict_idx;
        break;
    }

    switch (kind) {
    case TMDS_G3D_DICT_TEXTURES:
        data = NNS_G3dGetTexDataByName(NNS_G3dGetTex(header), &name);
        break;
    case TMDS_G3D_DICT_PALETTES:
        data = NNS_G3dGetPlttDataByName(NNS_G3dGetTex(header), &name);
        break;
    default:
        data = NNS_G3dGetResDataByName(d, &name);
        break;
    }
    if (data == NULL) {
        out->data_idx = -1;
        out->data_word = 0;
    } else {
        const NNSG3dResDictEntryHeader* hdr = (const NNSG3dResDictEntryHeader*)((const u8*)d + d->ofsEntry);
        ptrdiff_t at = (const u8*)data - (const u8*)NNS_G3dGetResDataByIdx(d, 0);
        out->data_idx = hdr->sizeUnit != 0 ? (s32)(at / hdr->sizeUnit) : -2;
        memcpy(&out->data_word, data, 4);
    }
}

/* ------------------------------------------------------------------------------------------------------------
 * Model info and materials.
 * ------------------------------------------------------------------------------------------------------------ */
typedef struct {
    u32 sbc_type, scaling_rule, tex_mtx_mode, num_node, num_mat, num_shp, first_unused_mtx_stack_id;
    s32 pos_scale, inv_pos_scale;
    u32 num_vertex, num_polygon, num_triangle, num_quad;
    s32 box[6];
    s32 box_pos_scale, box_inv_pos_scale;
    u32 ofs_sbc, ofs_mat, ofs_shp, ofs_evp_mtx, size;
} TmdsG3dMdlInfo;

void tmds_g3d_model_info(const u8* file, u32 mdl, TmdsG3dMdlInfo* out) {
    const NNSG3dResMdl* m = model_of(file, mdl);
    const NNSG3dResMdlInfo* i = NNS_G3dGetMdlInfo(m);
    out->sbc_type = i->sbcType;
    out->scaling_rule = i->scalingRule;
    out->tex_mtx_mode = i->texMtxMode;
    out->num_node = i->numNode;
    out->num_mat = i->numMat;
    out->num_shp = i->numShp;
    out->first_unused_mtx_stack_id = i->firstUnusedMtxStackID;
    out->pos_scale = i->posScale;
    out->inv_pos_scale = i->invPosScale;
    out->num_vertex = i->numVertex;
    out->num_polygon = i->numPolygon;
    out->num_triangle = i->numTriangle;
    out->num_quad = i->numQuad;
    out->box[0] = i->boxX;
    out->box[1] = i->boxY;
    out->box[2] = i->boxZ;
    out->box[3] = i->boxW;
    out->box[4] = i->boxH;
    out->box[5] = i->boxD;
    out->box_pos_scale = i->boxPosScale;
    out->box_inv_pos_scale = i->boxInvPosScale;
    out->ofs_sbc = m->ofsSbc;
    out->ofs_mat = m->ofsMat;
    out->ofs_shp = m->ofsShp;
    out->ofs_evp_mtx = m->ofsEvpMtx;
    out->size = m->size;
}

typedef struct {
    /* model.c's accessors. */
    u32 diff, amb, spec, emi, light, polygon_mode, cull_mode, polygon_id, alpha;
    u32 fog, depth_test_cond, one_dot, far_clip, xl_depth_update;
    /* NNSG3dResMatData through NNS_G3dGetMatDataByIdx (res_struct.h:597-616). */
    u32 item_tag, size, diff_amb, spec_emi, poly_attr, poly_attr_mask, tex_image_param, tex_image_param_mask;
    u32 tex_pltt_base, flag, orig_width, orig_height;
    s32 mag_w, mag_h;
} TmdsG3dMat;

void tmds_g3d_material(const u8* file, u32 mdl, u32 idx, TmdsG3dMat* out) {
    const NNSG3dResMdl* m = model_of(file, mdl);
    const NNSG3dResMatData* d = NNS_G3dGetMatDataByIdx(NNS_G3dGetMat(m), idx);
    out->diff = NNS_G3dMdlGetMdlDiff(m, idx);
    out->amb = NNS_G3dMdlGetMdlAmb(m, idx);
    out->spec = NNS_G3dMdlGetMdlSpec(m, idx);
    out->emi = NNS_G3dMdlGetMdlEmi(m, idx);
    out->light = NNS_G3dMdlGetMdlLightEnableFlag(m, idx);
    out->polygon_mode = (u32)NNS_G3dMdlGetMdlPolygonMode(m, idx);
    out->cull_mode = (u32)NNS_G3dMdlGetMdlCullMode(m, idx);
    out->polygon_id = (u32)NNS_G3dMdlGetMdlPolygonID(m, idx);
    out->alpha = (u32)NNS_G3dMdlGetMdlAlpha(m, idx);
    out->fog = (u32)NNS_G3dMdlGetMdlFogEnableFlag(m, idx);
    out->depth_test_cond = (u32)NNS_G3dMdlGetMdlDepthTestCond(m, idx);
    out->one_dot = (u32)NNS_G3dMdlGetMdl1Dot(m, idx);
    out->far_clip = (u32)NNS_G3dMdlGetMdlFarClip(m, idx);
    out->xl_depth_update = (u32)NNS_G3dMdlGetMdlXLDepthUpdate(m, idx);
    out->item_tag = d->itemTag;
    out->size = d->size;
    out->diff_amb = d->diffAmb;
    out->spec_emi = d->specEmi;
    out->poly_attr = d->polyAttr;
    out->poly_attr_mask = d->polyAttrMask;
    out->tex_image_param = d->texImageParam;
    out->tex_image_param_mask = d->texImageParamMask;
    out->tex_pltt_base = d->texPlttBase;
    out->flag = d->flag;
    out->orig_width = d->origWidth;
    out->orig_height = d->origHeight;
    out->mag_w = d->magW;
    out->mag_h = d->magH;
}

/* ------------------------------------------------------------------------------------------------------------
 * Binding (kernel.c). The model's file buffer is modified (materials and binding flags), as in the game.
 * ------------------------------------------------------------------------------------------------------------ */

/* NNS_G3dBindMdlTex then NNS_G3dBindMdlPltt of model `mdl` with the TEX0 of `tex_file`. Returns -1 when that file
   has no TEX0 (nothing called), else bit 0 = BindMdlTex's result, bit 1 = BindMdlPltt's. */
int tmds_g3d_bind(u8* mdl_file, u32 mdl, const u8* tex_file) {
    const NNSG3dResTex* tex = NNS_G3dGetTex((const NNSG3dResFileHeader*)tex_file);
    NNSG3dResMdl* m;
    int r;
    if (tex == NULL) {
        return -1;
    }
    m = model_of(mdl_file, mdl);
    r = NNS_G3dBindMdlTex(m, tex) ? 1 : 0;
    r |= NNS_G3dBindMdlPltt(m, tex) ? 2 : 0;
    return r;
}

/* NNS_G3dPlttGetRequiredSize of the file's TEX0; -1 without one. */
s64 tmds_g3d_pltt_required_size(const u8* file) {
    const NNSG3dResTex* tex = NNS_G3dGetTex((const NNSG3dResFileHeader*)file);
    return tex != NULL ? (s64)NNS_G3dPlttGetRequiredSize(tex) : -1;
}

/* ------------------------------------------------------------------------------------------------------------
 * Nodes: the game's NODEDESC on a list of commands, in one draw state.
 * ------------------------------------------------------------------------------------------------------------ */
typedef struct {
    u32 flag;
    s32 scale[3], scale_ex0[3], scale_ex1[3];
    s32 rot[9];
    s32 trans[3];
    /* Bytes NODEDESC advanced rs->c. */
    u32 cmd_len;
    /* What the joint-matrix function (cgtool.c's NNS_G3dSendJointSRT_FuncArray) sent, and what NODEDESC itself sent
       (MTX_RESTORE / MTX_STORE), in order; `overflow` if more than fit. */
    u32 op_count;
    u32 overflow;
    TmdsG3dOp ops[TMDS_G3D_MAX_OPS];
} TmdsG3dJnt;

static NNSG3dRS nodes_rs;
static NNSG3dSendJointSRT real_send_joint;
static NNSG3dJntAnmResult captured;

static void capture_joint(const NNSG3dJntAnmResult* result) {
    captured = *result;
    real_send_joint(result);
}

/* Runs NODEDESC on the commands at `cmds + offsets[i]` (in the file or in a buffer of the caller's), for model
   `mdl` of `file`, in one draw state set up as G3dDrawInternal_ sets it (sbc_tm.c:220-233). Returns 0, or 1 when
   the model's scaling rule has no joint function in the game's tables (TM disables Si3d: cgtool.c). */
int tmds_g3d_nodedescs(const u8* file, u32 mdl, const u8* cmds, const u32* offsets, u32 n, TmdsG3dJnt* out) {
    NNSG3dResMdl* m = model_of(file, mdl);
    u32 rule = m->info.scalingRule;
    u32 i;
    if (rule >= NNS_G3D_FUNC_SENDJOINTSRT_MAX || NNS_G3dGetJointScale_FuncArray[rule] == NULL ||
        NNS_G3dSendJointSRT_FuncArray[rule] == NULL) {
        return 1;
    }
    /* G3dDrawInternal_ (sbc_tm.c:220-233), the parts NODEDESC reads. */
    memset(&nodes_rs, 0, sizeof(nodes_rs));
    nodes_rs.isScaleCacheOne[0] = 1;
    nodes_rs.pResNodeInfo = NNS_G3dGetNodeInfo(m);
    nodes_rs.pResMat = NNS_G3dGetMat(m);
    nodes_rs.pResShp = NNS_G3dGetShp(m);
    nodes_rs.funcJntScale = NNS_G3dGetJointScale_FuncArray[rule];
    nodes_rs.funcJntMtx = capture_joint;
    nodes_rs.posScale = m->info.posScale;
    nodes_rs.invPosScale = m->info.invPosScale;
    real_send_joint = NNS_G3dSendJointSRT_FuncArray[rule];
    /* drawRenderObj (sbc_tm.c:320). */
    NNS_G3dRS = &nodes_rs;

    for (i = 0; i < n; i++) {
        const u8* c = cmds + offsets[i];
        TmdsG3dJnt* o = &out[i];
        record_reset();
        memset(&captured, 0, sizeof(captured));
        nodes_rs.c = (u8*)c;
        NNSi_G3dFuncSbc_NODEDESC(&nodes_rs, (u32)(*c & NNS_G3D_SBCFLG_MASK));
        o->cmd_len = (u32)(nodes_rs.c - c);
        o->flag = (u32)captured.flag;
        o->scale[0] = captured.scale.x;
        o->scale[1] = captured.scale.y;
        o->scale[2] = captured.scale.z;
        o->scale_ex0[0] = captured.scaleEx0.x;
        o->scale_ex0[1] = captured.scaleEx0.y;
        o->scale_ex0[2] = captured.scaleEx0.z;
        o->scale_ex1[0] = captured.scaleEx1.x;
        o->scale_ex1[1] = captured.scaleEx1.y;
        o->scale_ex1[2] = captured.scaleEx1.z;
        memcpy(o->rot, captured.rot.a, sizeof(o->rot));
        o->trans[0] = captured.trans.x;
        o->trans[1] = captured.trans.y;
        o->trans[2] = captured.trans.z;
        o->op_count = recorded_count;
        o->overflow = recorded_overflow;
        memcpy(o->ops, recorded, sizeof(o->ops));
    }
    NNS_G3dRS = NULL;
    return 0;
}

/* ------------------------------------------------------------------------------------------------------------
 * Texture matrix: NNSi_G3dSendTexSRTMaya, as MAT calls it (sbc_tm.c:654-655).
 * ------------------------------------------------------------------------------------------------------------ */
typedef struct {
    u32 flag;
    s32 scale_s, scale_t;
    s32 sin_r, cos_r;
    s32 trans_s, trans_t;
    u32 orig_width, orig_height;
    s32 mag_w, mag_h;
} TmdsG3dMatAnm;

/* Returns 0 with the sent command recorded in *out, 1 if nothing (or more than one command) was sent. */
int tmds_g3d_send_tex_srt_maya(const TmdsG3dMatAnm* in, TmdsG3dOp* out) {
    NNSG3dMatAnmResult r;
    memset(&r, 0, sizeof(r));
    r.flag = (NNSG3dMatAnmResultFlag)in->flag;
    r.scaleS = in->scale_s;
    r.scaleT = in->scale_t;
    r.sinR = (fx16)in->sin_r;
    r.cosR = (fx16)in->cos_r;
    r.transS = in->trans_s;
    r.transT = in->trans_t;
    r.origWidth = (u16)in->orig_width;
    r.origHeight = (u16)in->orig_height;
    r.magW = in->mag_w;
    r.magH = in->mag_h;
    record_reset();
    NNSi_G3dSendTexSRTMaya(&r);
    if (recorded_count != 1 || recorded_overflow) {
        return 1;
    }
    *out = recorded[0];
    return 0;
}
