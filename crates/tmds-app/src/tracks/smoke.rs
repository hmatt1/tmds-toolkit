//! Puffs of tyre smoke: squares with the game's texture that face the camera (`docs/formats/car-effects.md` 2). When and where they are is told by
//! whoever fills the frame; here is only how they are drawn. All of them share one square on the GPU.

use tmds_core::nsbmd::Nsbmd;
use tmds_render::presets::RaceConfig;
use tmds_render::{
    Camera, DrawInstance, GpuModel, Material, MaterialTexture, Mesh, ModelTransform, Primitive,
    PrimitiveKind, RenderModel, Renderer, Rgb5, RgbaTexture, TexGen, Vertex, math,
};

use crate::cars::draw::Read;

const PATH: &str = "graphics/particles/finesmoke.nsbmd";
/// The most opaque one there is.
const MOST_ALPHA: usize = 21;
/// Puffs of a wheel, each with a polygon ID of its own: those of different wheels with the same one do not add up.
const PLACES: usize = 4;
const FIRST_ID: u8 = 10;
/// After the cars (24), before every piece of the track.
pub const ORDER: u8 = 25;

/// A puff in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PuffDraw {
    /// Its middle, in u.
    pub at: [f32; 3],
    /// The side of its square, in u.
    pub size: f32,
    /// 1 to 21, of 31.
    pub alpha: u8,
    /// Which of its wheel's four it is.
    pub place: usize,
}

#[derive(Default)]
enum Square {
    #[default]
    NotRead,
    Ready(GpuModel),
    /// Without the game's texture there is no smoke. That is no reason to tell anybody that a car is broken.
    Missing,
}

#[derive(Default)]
pub struct Smoke {
    square: Square,
    /// The light that the colours are for.
    light: Option<RaceConfig>,
    /// By alpha, then by place.
    materials: Vec<[Material; 1]>,
}

/// The cars' light, made so bright that its largest part is 1, and a little darker: the game rolls dice for that, from 0.93 to 0.99.
fn colour(light: &RaceConfig) -> Rgb5 {
    let c = light.car_slot.diffuse;
    let up = 31 - c.r.max(c.g).max(c.b);
    let dim = |v: u8| (f32::from(v + up) * 0.96) as u8;
    Rgb5::new(dim(c.r), dim(c.g), dim(c.b))
}

fn square(read: Read<'_>) -> Option<RenderModel> {
    let model = Nsbmd::parse(&read(PATH)?).ok()?;
    let t = model.tex0.as_ref()?.decode(0, Some(0)).ok()?;
    let (width, height) = (t.width as u32, t.height as u32);
    let corner = |x: f32, y: f32| Vertex {
        position: [x, y, 0.0],
        texcoord: Some([(0.5 - x) * width as f32, (0.5 - y) * height as f32]),
        ..Vertex::default()
    };
    let vertices = vec![
        corner(-0.5, 0.5),
        corner(0.5, 0.5),
        corner(0.5, -0.5),
        corner(-0.5, -0.5),
    ];
    Some(RenderModel {
        meshes: vec![Mesh {
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices,
            }],
            ..Mesh::default()
        }],
        materials: vec![Material {
            name: "smoke".into(),
            vertex_color: true,
            light_mask: 0,
            render_back: true,
            render_front: true,
            fog: false,
            texture: Some(MaterialTexture {
                texture: 0,
                repeat_s: true,
                repeat_t: true,
                flip_s: false,
                flip_t: false,
                texgen: TexGen::None,
                matrix: math::IDENTITY4,
                envmap: false,
                orig_size: [width, height],
            }),
            ..Material::default()
        }],
        textures: vec![RgbaTexture {
            name: "smoke".into(),
            width,
            height,
            rgba: t.rgba,
        }],
    })
}

impl Smoke {
    /// Loads the square, if nobody has tried yet, and makes its colours for a light. It is so little that it comes with whatever else is loaded.
    pub fn step(&mut self, light: RaceConfig, read: Read<'_>, renderer: Option<&mut Renderer>) {
        if matches!(self.square, Square::NotRead) {
            let made = square(read)
                .zip(renderer)
                .and_then(|(m, r)| r.upload(&m).ok());
            self.square = made.map_or(Square::Missing, Square::Ready);
        }
        if let Square::Ready(m) = &self.square
            && self.light != Some(light)
            && let [one] = m.materials()
        {
            self.light = Some(light);
            let all =
                (1..=MOST_ALPHA).flat_map(|alpha| (0..PLACES).map(move |place| (alpha, place)));
            self.materials = all
                .map(|(alpha, place)| {
                    [Material {
                        diffuse: colour(&light),
                        alpha: alpha as u8,
                        polygon_id: FIRST_ID + place as u8,
                        ..one.clone()
                    }]
                })
                .collect();
        }
    }

    /// The draws of the puffs, each with its `drawOrder`.
    pub fn draws(&self, camera: &Camera, puffs: &[PuffDraw]) -> Vec<(u8, DrawInstance<'_>)> {
        let Square::Ready(model) = &self.square else {
            return Vec::new();
        };
        let look = math::normalize(math::sub(camera.target, camera.eye));
        let right = math::normalize(math::cross(look, camera.up));
        let up = math::cross(right, look);
        let one = |p: &PuffDraw| {
            let i = usize::from(p.alpha).checked_sub(1)? * PLACES + p.place;
            let transform = ModelTransform {
                rotation: [right, up, look.map(|v| -v)],
                translation: p.at,
                scale: [p.size; 3],
                swap_culling: false,
            };
            let materials = self.materials.get(i).map(<[Material; 1]>::as_slice);
            Some((
                ORDER,
                DrawInstance {
                    materials: Some(materials?),
                    ..DrawInstance::new(model, transform)
                },
            ))
        };
        puffs.iter().filter_map(one).collect()
    }

    /// Leaves it out if it turned out not to fit. Whether that was so.
    pub fn drop_failed(&mut self) -> bool {
        let failed = matches!(&self.square, Square::Ready(m) if m.work().error().is_some());
        if failed {
            self.square = Square::Missing;
        }
        failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_is_as_bright_as_the_light_allows() {
        let mut light = RaceConfig::default();
        light.car_slot.diffuse = Rgb5::new(10, 20, 15);
        assert_eq!(colour(&light), Rgb5::new(20, 29, 24));
        light.car_slot.diffuse = Rgb5::WHITE;
        assert_eq!(colour(&light), Rgb5::gray(29));
    }
}
