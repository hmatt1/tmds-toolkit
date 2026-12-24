//! A car without the display stand that is part of its most detailed model.

use tmds_core::cars::STAND_MATERIALS;
use tmds_render::math::transform_point;
use tmds_render::{self as tr, formula};

use crate::place::Bounds;

/// The stand's floor disc: the car's reflection is below it.
const DISC_MATERIAL: &str = STAND_MATERIALS[1];

/// The box around a model.
pub fn bounds(model: &tr::RenderModel) -> Option<Bounds> {
    let mut out: Option<Bounds> = None;
    for m in &model.meshes {
        for v in m.primitives.iter().flat_map(|p| &p.vertices) {
            let [x, y, z, _] = transform_point(v.position, &m.matrix);
            let p = [x, y, z];
            let (lo, hi) = out.get_or_insert((p, p));
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    out
}

/// Takes the display stand out of a `lod0` (cars.md §3.2): its two materials' meshes, and the polygons wholly below the
/// disc, which are the car's reflection.
pub fn remove_stand(model: &mut tr::RenderModel) {
    let name = |m: &tr::Mesh| {
        let material = model.materials.get(m.material);
        material.map_or("", |m| m.name.as_str())
    };
    let is = |m: &tr::Mesh, what: &str| name(m).eq_ignore_ascii_case(what);
    let y = |m: &tr::Mesh, v: &tr::Vertex| transform_point(v.position, &m.matrix)[1];
    let floor = model
        .meshes
        .iter()
        .filter(|m| is(m, DISC_MATERIAL))
        .flat_map(|m| m.primitives.iter().map(move |p| (m, p)))
        .flat_map(|(m, p)| p.vertices.iter().map(move |v| y(m, v)))
        .fold(f32::NEG_INFINITY, f32::max);
    let mut meshes = Vec::with_capacity(model.meshes.len());
    for m in &model.meshes {
        if STAND_MATERIALS.iter().any(|s| is(m, s)) {
            continue;
        }
        let mut kept = [
            (tr::PrimitiveKind::Triangles, Vec::new()),
            (tr::PrimitiveKind::Quads, Vec::new()),
        ];
        for p in &m.primitives {
            for poly in formula::polygon_iter(p.kind, p.vertices.len()) {
                let corners = || poly.indices().iter().map(|&i| p.vertices[i]);
                if corners().any(|v| y(m, &v) >= floor) {
                    kept[poly.indices().len() - 3].1.extend(corners());
                }
            }
        }
        let primitives = kept
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(kind, vertices)| tr::Primitive { kind, vertices })
            .collect();
        meshes.push(tr::Mesh {
            primitives,
            ..m.clone()
        });
    }
    model.meshes = meshes;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(material: usize, quads: &[[[f32; 3]; 4]]) -> tr::Mesh {
        let vertices = quads.iter().flatten().map(|p| tr::Vertex {
            position: *p,
            ..Default::default()
        });
        tr::Mesh {
            material,
            primitives: vec![tr::Primitive {
                kind: tr::PrimitiveKind::Quads,
                vertices: vertices.collect(),
            }],
            ..Default::default()
        }
    }

    fn wall(lo: f32, hi: f32) -> [[f32; 3]; 4] {
        [
            [0.0, lo, 0.0],
            [1.0, lo, 0.0],
            [1.0, hi, 0.0],
            [0.0, hi, 0.0],
        ]
    }

    #[test]
    fn the_stand_and_the_reflection_are_taken_out() {
        let material = |n: &str| tr::Material {
            name: n.into(),
            ..Default::default()
        };
        let disc = [
            [-3.0, 0.25, 3.0],
            [3.0, 0.25, 3.0],
            [3.0, 0.25, -3.0],
            [-3.0, 0.25, -3.0],
        ];
        let mut m = tr::RenderModel {
            materials: vec![
                material("White"),
                material("podiumshadow"),
                material("matt"),
            ],
            meshes: vec![
                mesh(0, &[wall(-1.0, 6.0)]),
                mesh(1, &[disc]),
                // The car, a part that reaches below the disc, and the reflection.
                mesh(2, &[wall(0.25, 1.0), wall(0.2, 0.5), wall(-0.5, 0.2)]),
            ],
            textures: Vec::new(),
        };
        remove_stand(&mut m);
        assert_eq!(m.meshes.len(), 1);
        assert_eq!(m.meshes[0].material, 2);
        assert_eq!(m.meshes[0].primitives.len(), 1);
        assert_eq!(m.meshes[0].primitives[0].vertices.len(), 8);
        assert_eq!(bounds(&m), Some(([0.0, 0.2, 0.0], [1.0, 1.0, 0.0])));
    }
}
