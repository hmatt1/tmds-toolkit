//! The look of a changed block as a model for the picture: the game's own model, whose pieces went through the lifting rule.

use tmds_core::blocks::Ground;
use tmds_core::blocks::lift::{self, Corner, GroundPicture, LookPiece};
use tmds_render::{
    MaterialTexture, Mesh, Primitive, PrimitiveKind, RenderModel, Rgb5, RgbaTexture, Vertex,
};

/// For a ground its picture, cut out.
pub type Paint<'a> = &'a dyn Fn(Ground) -> (GroundPicture, RgbaTexture);

/// The model anew, of such pieces. Without `paint` each field looks as it did, whatever its ground is.
pub fn model(from: &RenderModel, all: &[LookPiece], paint: Option<Paint<'_>>) -> RenderModel {
    let (mut materials, mut textures) = (from.materials.clone(), from.textures.clone());
    let mut painted: Vec<(Ground, usize, GroundPicture)> = Vec::new();
    let same = |m: &Mesh| Mesh {
        material: m.material,
        billboard: m.billboard,
        ..Mesh::default()
    };
    let mut meshes: Vec<Mesh> = from.meshes.iter().map(same).collect();
    for p in all {
        let has = |what: usize| p.of & what != 0;
        let vertex = |c: &Corner<{ lift::NUMBERS }>| {
            let w = |k: usize| c.with[k] as f32;
            Vertex {
                position: c.at.map(|v| v as f32 / 4096.0),
                normal: has(lift::HAS_DIRECTION)
                    .then(|| std::array::from_fn(|k| w(lift::DIRECTION + k) / 512.0)),
                lit: has(lift::IS_LIT),
                color: has(lift::HAS_COLOUR).then(|| {
                    let c = |k: usize| ((c.with[lift::COLOUR + k] + 8) / 16) as u8;
                    Rgb5::new(c(0), c(1), c(2))
                }),
                texcoord: has(lift::IS_ON_THE_PICTURE)
                    .then(|| [w(lift::ON) / 16.0, w(lift::ON + 1) / 16.0]),
            }
        };
        let mut v: Vec<Vertex> = p.corners.iter().map(vertex).collect();
        let mut mesh = p.of / 16;
        if let Some((ground, paint)) = p.ground.zip(paint) {
            let known = painted.iter().find(|q| q.0 == ground).map(|q| (q.1, q.2));
            let (own, picture) = known.unwrap_or_else(|| {
                let (picture, texture) = paint(ground);
                let mut material = materials[meshes[mesh].material].clone();
                material.texture = Some(MaterialTexture {
                    texture: textures.len(),
                    repeat_s: true,
                    repeat_t: true,
                    flip_s: false,
                    flip_t: picture.is_mirrored,
                    texgen: tmds_render::TexGen::TexCoord,
                    matrix: tmds_render::math::IDENTITY4,
                    envmap: false,
                    orig_size: [texture.width, texture.height],
                });
                textures.push(texture);
                materials.push(material);
                meshes.push(Mesh {
                    material: materials.len() - 1,
                    ..Mesh::default()
                });
                painted.push((ground, meshes.len() - 1, picture));
                (meshes.len() - 1, picture)
            });
            mesh = own;
            for (v, c) in v.iter_mut().zip(&p.corners) {
                v.texcoord = Some(picture.place(c.at, 1).map(|t| t as f32 / 16.0));
            }
        }
        let (kind, vertices) = match v.len() {
            4 => (PrimitiveKind::Quads, v),
            n => (
                PrimitiveKind::Triangles,
                (1..n.saturating_sub(1))
                    .flat_map(|k| [v[0], v[k], v[k + 1]])
                    .collect(),
            ),
        };
        meshes[mesh].primitives.push(Primitive { kind, vertices });
    }
    RenderModel {
        meshes,
        materials,
        textures,
    }
}
