//! The renderer's input: a model as the DS geometry engine receives it, in plain types (no
//! dependency on the file decoders). Semantics and section numbers are those of
//! `docs/formats/nds-3d.md`.

use crate::math::{IDENTITY3, IDENTITY4, Mat3, Mat4};

/// A 5-bit-per-channel colour (`GXRgb`, 0-31 each).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb5 {
    /// Red, 0-31.
    pub r: u8,
    /// Green, 0-31.
    pub g: u8,
    /// Blue, 0-31.
    pub b: u8,
}

impl Rgb5 {
    /// White (31, 31, 31).
    pub const WHITE: Self = Self::gray(31);
    /// Black.
    pub const BLACK: Self = Self::gray(0);

    /// A colour from three 5-bit values (each masked to 0-31).
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r & 31,
            g: g & 31,
            b: b & 31,
        }
    }

    /// Grey level `v` on all channels.
    #[must_use]
    pub const fn gray(v: u8) -> Self {
        Self::new(v, v, v)
    }

    /// From a `GXRgb` (bits 0-4 red, 5-9 green, 10-14 blue; bit 15 ignored).
    #[must_use]
    pub const fn from_gx(v: u16) -> Self {
        Self::new(
            (v & 31) as u8,
            ((v >> 5) & 31) as u8,
            ((v >> 10) & 31) as u8,
        )
    }

    /// To a `GXRgb` (bit 15 clear).
    #[must_use]
    pub const fn to_gx(self) -> u16 {
        (self.r as u16) | ((self.g as u16) << 5) | ((self.b as u16) << 10)
    }

    /// From an `FxColor` (fx32 per channel, 1.0 = 0x1000) the way the game converts it:
    /// integer division by 0x84 = 132 (`nds-3d.md` §5, "Colour conversions in the game").
    #[must_use]
    pub fn from_fx(r: i32, g: i32, b: i32) -> Self {
        let c = |v: i32| (v / 132).clamp(0, 31) as u8;
        Self::new(c(r), c(g), c(b))
    }

    /// As `[r, g, b]`.
    #[must_use]
    pub const fn to_array(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }
}

/// `BEGIN_VTXS` primitive type (`nds-3d.md` §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrimitiveKind {
    /// Separate triangles, 3 vertices each.
    Triangles,
    /// Separate quads, 4 vertices each.
    Quads,
    /// Triangle strip.
    TriangleStrip,
    /// Quad strip.
    QuadStrip,
}

impl PrimitiveKind {
    /// From the `BEGIN_VTXS` parameter bits 0-1.
    #[must_use]
    pub const fn from_begin_param(v: u32) -> Self {
        match v & 3 {
            0 => Self::Triangles,
            1 => Self::Quads,
            2 => Self::TriangleStrip,
            _ => Self::QuadStrip,
        }
    }
}

/// One vertex as the geometry engine sees it when a vertex command is issued.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// Position as sent by the vertex command (fx16 as a real value, i.e. before posScale and
    /// the node matrix; those are in [`Mesh::matrix`]).
    pub position: [f32; 3],
    /// The normal of the last `NORMAL` command, as sent (signed 0.9 as a real value): the texgen-2
    /// input, and the lighting input when `lit`.
    pub normal: Option<[f32; 3]>,
    /// The vertex colour comes from lighting `normal` (§5): `NORMAL` is the last command that set
    /// it, no `COLOR` came after. Ignored without a normal.
    pub lit: bool,
    /// The colour of the last `COLOR` command when it is the one that set the vertex colour
    /// (ignored when lit). Neither → the material's diffuse if its vertex-colour flag is set,
    /// else white (the engine state before the shape is unknown).
    pub color: Option<Rgb5>,
    /// The last `TEXCOORD` in texels (1.11.4 as a real value). `None` → none sent in this shape:
    /// the material's default (ENVMAP's (w/2, h/2), else (0, 0)).
    pub texcoord: Option<[f32; 2]>,
}

/// A `BEGIN_VTXS` … `END_VTXS` group with its vertices in command order.
#[derive(Clone, Debug, PartialEq)]
pub struct Primitive {
    /// Primitive type.
    pub kind: PrimitiveKind,
    /// Vertices in command order. Incomplete trailing polygons are ignored.
    pub vertices: Vec<Vertex>,
}

/// A shape drawn with one material under one node matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// The shape's name, for files; the renderer does not look at it.
    pub name: String,
    /// Index into [`RenderModel::materials`].
    pub material: usize,
    /// Position matrix from the vertex's command space to the model root: `Scale(posScale) ·
    /// NodeSRT` (`nds-3d.md` §4.2), row-vector convention.
    pub matrix: Mat4,
    /// Vector matrix for normals: the node rotation only, no scales (§4.2).
    pub normal_matrix: Mat3,
    /// The node is a billboard (`BB`, §4.2): drawn facing the camera with the node's position
    /// and scale.
    pub billboard: bool,
    /// The geometry.
    pub primitives: Vec<Primitive>,
}

impl Default for Mesh {
    fn default() -> Self {
        Self {
            name: String::new(),
            material: 0,
            matrix: IDENTITY4,
            normal_matrix: IDENTITY3,
            billboard: false,
            primitives: Vec::new(),
        }
    }
}

/// Polygon mode, `POLYGON_ATTR` bits 4-5 (§6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PolygonMode {
    /// Texture × vertex colour.
    #[default]
    Modulate,
    /// Texture over vertex colour by texel alpha.
    Decal,
    /// Toon / highlight (by the scene's [`crate::ToonShading`]).
    Toon,
    /// Shadow volume polygon (not drawn by this renderer, see `docs/render.md`).
    Shadow,
}

/// Texture coordinate generation, `TEXIMAGE_PARAM` bits 30-31 (§7.1, §7.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TexGen {
    /// Coordinates as given.
    #[default]
    None,
    /// `(S, T, 1/16, 1/16) · M`.
    TexCoord,
    /// `(N · M3x3) / 16 + (S, T)`.
    Normal,
    /// `(V · M3x3) / 16 + (S, T)`.
    Vertex,
}

impl TexGen {
    /// From `TEXIMAGE_PARAM` bits 30-31.
    #[must_use]
    pub const fn from_bits(v: u32) -> Self {
        match v & 3 {
            0 => Self::None,
            1 => Self::TexCoord,
            2 => Self::Normal,
            _ => Self::Vertex,
        }
    }
}

/// A material's texture binding and texture parameters (§7).
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialTexture {
    /// Index into [`RenderModel::textures`].
    pub texture: usize,
    /// Repeat in S (else clamp to the edge texel).
    pub repeat_s: bool,
    /// Repeat in T.
    pub repeat_t: bool,
    /// Mirror every other repeat in S (only with `repeat_s`).
    pub flip_s: bool,
    /// Mirror every other repeat in T (only with `repeat_t`).
    pub flip_t: bool,
    /// Texgen mode.
    pub texgen: TexGen,
    /// The texture matrix loaded into the engine by the material (`TEXMTX_USE`, computed by the
    /// Maya formula), as real values (fx32 / 4096); identity when the material has none.
    pub matrix: Mat4,
    /// The shape is drawn under the SBC's `ENVMAP` (§7.3): the renderer forces texgen 2,
    /// multiplies Scale(8w, −8h, 16) and the current vector matrix into the texture matrix, and
    /// uses (w/2, h/2) as the default texcoord, with w, h = [`Self::orig_size`].
    pub envmap: bool,
    /// `origWidth`, `origHeight` of the material (the ENVMAP scale); usually the texture's size.
    pub orig_size: [u32; 2],
}

/// A material after the game's edits, as `MAT` sends it (§5, §6, §7).
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Name (used by the presets' material edits, §10.2).
    pub name: String,
    /// `DIF_AMB` diffuse.
    pub diffuse: Rgb5,
    /// `DIF_AMB` ambient.
    pub ambient: Rgb5,
    /// `SPE_EMI` specular.
    pub specular: Rgb5,
    /// `SPE_EMI` emission.
    pub emission: Rgb5,
    /// `DIF_AMB` bit 15: the diffuse is also the vertex colour.
    pub vertex_color: bool,
    /// `SPE_EMI` bit 15: use the shininess table.
    pub shininess_table: bool,
    /// `POLYGON_ATTR` bits 0-3.
    pub light_mask: u8,
    /// `POLYGON_ATTR` bits 4-5.
    pub polygon_mode: PolygonMode,
    /// `POLYGON_ATTR` bit 6.
    pub render_back: bool,
    /// `POLYGON_ATTR` bit 7.
    pub render_front: bool,
    /// `POLYGON_ATTR` bit 11: translucent pixels write depth.
    pub translucent_depth_update: bool,
    /// `POLYGON_ATTR` bit 12 (stored; see `docs/render.md`).
    pub far_plane: bool,
    /// `POLYGON_ATTR` bit 13 (stored; see `docs/render.md`).
    pub one_dot: bool,
    /// `POLYGON_ATTR` bit 14: depth test "equal".
    pub depth_equal: bool,
    /// `POLYGON_ATTR` bit 15: fogged.
    pub fog: bool,
    /// `POLYGON_ATTR` bits 16-20: 31 opaque, 1-30 translucent, 0 not drawn.
    pub alpha: u8,
    /// `POLYGON_ATTR` bits 24-29.
    pub polygon_id: u8,
    /// Texture, `None` = untextured (format 0).
    pub texture: Option<MaterialTexture>,
}

impl Default for Material {
    /// `NNS_G3dGlbInit`'s defaults (§4.1): colours 16, vertex-colour and shininess flags, all
    /// lights, modulate, back faces culled, alpha 31.
    fn default() -> Self {
        Self {
            name: String::new(),
            diffuse: Rgb5::gray(16),
            ambient: Rgb5::gray(16),
            specular: Rgb5::gray(16),
            emission: Rgb5::gray(16),
            vertex_color: true,
            shininess_table: true,
            light_mask: 0xF,
            polygon_mode: PolygonMode::Modulate,
            render_back: false,
            render_front: true,
            translucent_depth_update: false,
            far_plane: false,
            one_dot: false,
            depth_equal: false,
            fog: false,
            alpha: 31,
            polygon_id: 0,
            texture: None,
        }
    }
}

impl Material {
    /// Sets the `DIF_AMB` fields from the register value.
    pub fn set_dif_amb(&mut self, v: u32) {
        self.diffuse = Rgb5::from_gx(v as u16);
        self.vertex_color = v & 0x8000 != 0;
        self.ambient = Rgb5::from_gx((v >> 16) as u16);
    }

    /// Sets the `SPE_EMI` fields from the register value.
    pub fn set_spe_emi(&mut self, v: u32) {
        self.specular = Rgb5::from_gx(v as u16);
        self.shininess_table = v & 0x8000 != 0;
        self.emission = Rgb5::from_gx((v >> 16) as u16);
    }

    /// Sets the `POLYGON_ATTR` fields from the register value (§6).
    pub fn set_polygon_attr(&mut self, v: u32) {
        self.light_mask = (v & 0xF) as u8;
        self.polygon_mode = match (v >> 4) & 3 {
            0 => PolygonMode::Modulate,
            1 => PolygonMode::Decal,
            2 => PolygonMode::Toon,
            _ => PolygonMode::Shadow,
        };
        self.render_back = v & (1 << 6) != 0;
        self.render_front = v & (1 << 7) != 0;
        self.translucent_depth_update = v & (1 << 11) != 0;
        self.far_plane = v & (1 << 12) != 0;
        self.one_dot = v & (1 << 13) != 0;
        self.depth_equal = v & (1 << 14) != 0;
        self.fog = v & (1 << 15) != 0;
        self.alpha = ((v >> 16) & 31) as u8;
        self.polygon_id = ((v >> 24) & 63) as u8;
    }

    /// The `DIF_AMB` value these fields encode (bit 31 clear).
    #[must_use]
    pub fn dif_amb(&self) -> u32 {
        u32::from(self.diffuse.to_gx())
            | (u32::from(self.vertex_color) << 15)
            | (u32::from(self.ambient.to_gx()) << 16)
    }

    /// The `SPE_EMI` value these fields encode (bit 31 clear).
    #[must_use]
    pub fn spe_emi(&self) -> u32 {
        u32::from(self.specular.to_gx())
            | (u32::from(self.shininess_table) << 15)
            | (u32::from(self.emission.to_gx()) << 16)
    }

    /// The `POLYGON_ATTR` value these fields encode.
    #[must_use]
    pub fn polygon_attr(&self) -> u32 {
        let mode = match self.polygon_mode {
            PolygonMode::Modulate => 0,
            PolygonMode::Decal => 1,
            PolygonMode::Toon => 2,
            PolygonMode::Shadow => 3,
        };
        u32::from(self.light_mask & 0xF)
            | (mode << 4)
            | (u32::from(self.render_back) << 6)
            | (u32::from(self.render_front) << 7)
            | (u32::from(self.translucent_depth_update) << 11)
            | (u32::from(self.far_plane) << 12)
            | (u32::from(self.one_dot) << 13)
            | (u32::from(self.depth_equal) << 14)
            | (u32::from(self.fog) << 15)
            | (u32::from(self.alpha & 31) << 16)
            | (u32::from(self.polygon_id & 63) << 24)
    }
}

/// A decoded texture, RGBA8, row-major from the top-left texel. Alpha is the texel alpha scaled
/// to 0-255 (0 = transparent; 5-bit alpha a₅ as `round(a₅ · 255 / 31)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaTexture {
    /// Name (for the viewer's texture list).
    pub name: String,
    /// Width in texels (8-1024 on the DS).
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// `width · height · 4` bytes.
    pub rgba: Vec<u8>,
}

/// A whole model: meshes, materials, textures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderModel {
    /// Shapes with their material and node matrix, in draw order.
    pub meshes: Vec<Mesh>,
    /// Materials.
    pub materials: Vec<Material>,
    /// Textures.
    pub textures: Vec<RgbaTexture>,
}

/// Limits checked before anything is allocated (CPU or GPU). Each sits far above the ROM's maximum
/// (in brackets: the maximum over all 1747 models and the viewer's presets, from tmds-app's corpus test
/// `every_model_converts_and_validates`, which asserts a margin of at least 8×) and keeps the GPU buffers
/// inside WebGPU's default `maxBufferSize` (256 MiB) on their own.
pub mod limits {
    /// Largest texture side the DS has [ROM: 512].
    pub const MAX_TEXTURE_SIDE: u32 = 1024;
    /// Most triangles a model may expand to, quads split [ROM: 4 760, `cars/stadium/0/lod0`]. The
    /// triangle buffer takes 144 bytes per triangle (36 MiB here), the wireframe up to 288 (72 MiB).
    pub const MAX_TRIANGLES: usize = 1 << 18;
    /// Most vertices sent by a model's primitives [ROM: 8 382, `cars/stadium/0/lod0`].
    pub const MAX_VERTICES: usize = 1 << 19;
    /// Most primitives (`BEGIN_VTXS` runs) over all of a model's meshes, empty ones included [ROM: far fewer than
    /// its vertices]. A primitive that forms no polygon still costs memory, so the vertex limit alone doesn't
    /// bound them; tmds-app's adapter also drops such primitives before they get here.
    pub const MAX_PRIMITIVES: usize = 1 << 18;
    /// Most meshes (draws) per model, = tmds-core's `MAX_DRAWS` [ROM: 17, `tracks/sta/startdonut`].
    /// Two 512-byte uniform slots each: 4 MiB.
    pub const MAX_MESHES: usize = 1 << 12;
    /// The ROM's largest mesh count per model (above), for deriving scene limits; checked by tmds-app's corpus
    /// tests.
    pub const ROM_MAX_MESHES: usize = 17;
    /// Most textures per model after deduplication [ROM: 15, `tracks/sta/startdonut`].
    pub const MAX_TEXTURES: usize = 256;
    /// Most texels over all of a model's textures, = tmds-core's `MAX_DECODED_TEXELS` [ROM: 364 608,
    /// `cars/stadium/0/lod0`]: 16 MiB of RGBA8.
    pub const MAX_TOTAL_TEXELS: usize = 1 << 22;
    /// Most instances in one scene ([`crate::Renderer::render_scene`]). A track has at most 127 pieces
    /// (`docs/formats/tracks.md` §2.4), each with at most four pillar parts (§3.2), plus the sky, the ground and
    /// four surroundings (§4): 641. The rest is for cars: one in detail is up to 10 (tmds-app's
    /// `a_picture_holds_all_ghosts_that_can_be_shown`).
    pub const MAX_INSTANCES: usize = 1 << 13;
    /// Most meshes over all instances of a scene. Each takes one or two uniform slots of 256-512 bytes, so the
    /// per-frame uniform buffer stays at most 32 MiB, inside WebGPU's default `maxBufferSize` (256 MiB). The
    /// bound for a track is 641 instances × 17 meshes ([`ROM_MAX_MESHES`]) = 10 897
    /// (derived in `scene_limits_cover_the_largest_valid_track`).
    pub const MAX_SCENE_MESHES: usize = 1 << 15;
    /// Most places over all crowds of a scene ([`crate::Crowd`]): 3.3 MiB.
    pub const MAX_CROWD_PLACES: usize = 1 << 16;
}
