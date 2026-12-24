//! What a whole-track scene adds to the model renderer (`docs/formats/tracks.md` §4): the game's draw orders, the
//! race camera's clip planes, the sky's per-frame placement (§4.3) and the ground plane the game draws in code
//! (§4.4), built here as a [`RenderModel`] so it goes through the same path as every model.
//!
//! The lights that follow the camera (§4.6) are [`crate::presets::race_update_lights`], applied by
//! `Preset::Race(..).update(&mut scene)` after every camera move; the race's colour slots and fog are
//! [`crate::presets::RaceConfig`]. Draw a track with [`crate::Renderer::render_scene`]: one
//! [`crate::DrawInstance`] per visual, in ascending draw order (`Layer::sortVisuals` sorts a layer's visuals by
//! it, ascending and stable, `src/graphics/layer.cpp:70-86`): ground ([`DRAW_ORDER_GROUND`]), sky
//! ([`DRAW_ORDER_SKY`]), surroundings ([`DRAW_ORDER_SURROUNDINGS`]), pieces.
//!
//! **Depth.** The game gives the sky nothing special: it is an ordinary visual on layer 0, depth-tested and
//! depth-writing like the pieces (W-buffer, test "less"), unfogged because its materials keep no fog bit
//! (`nds-3d.md` §10.2 step 2). It hides nothing because it is far away: radius ≈ 1150 after scaling, inside the
//! 1400 far plane, centred under the camera. Its materials also miss the far-plane bit, so on the DS a sky polygon
//! crossing the far plane would be dropped; here it is clipped (`docs/render.md`, clipping). The renderer draws it
//! the same way: an instance with [`sky_transform`], before the track, with the frame's one depth buffer.
//!
//! Citations are function + `path:line` in the decompilation (not public), as of 2026-12-22.

use crate::math::{IDENTITY3, IDENTITY4, rot_y_fx, scale4};
use crate::model::{
    Material, MaterialTexture, Mesh, PolygonMode, Primitive, PrimitiveKind, RenderModel, Rgb5,
    RgbaTexture, TexGen, Vertex,
};
use crate::scene::ModelTransform;

/// fx32 one.
const FX_ONE: f32 = 4096.0;

/// The ground plane's draw order (`trackSceneLoad`, `ov002_track_scene.cpp:260`).
pub const DRAW_ORDER_GROUND: u8 = 4;
/// The sky's draw order (`trackSceneLoad`, `ov002_track_scene.cpp:240`).
pub const DRAW_ORDER_SKY: u8 = 11;
/// The surroundings' draw order (`trackSceneCreateStadiumBackdrop` and its Desert and Rally twins,
/// `ov002_track_scene.cpp:388-456`).
pub const DRAW_ORDER_SURROUNDINGS: u8 = 21;

/// The race camera's near clip, 1.0 (`trackSceneLoad`, `ov002_track_scene.cpp:298`).
pub const RACE_NEAR_CLIP: f32 = 1.0;
/// The race camera's far clip, 0x578000 = 1400.0 (`trackSceneLoad`, `ov002_track_scene.cpp:297`).
pub const RACE_FAR_CLIP: f32 = 1400.0;
/// The race projection's aspect, 0x1555 (4:3) (`tracks.md` §4.6).
pub const RACE_ASPECT: f32 = 4.0 / 3.0;

/// The sky's scale in fx32, (0x1B85, 0x1800, 0x1B85) ≈ (1.72, 1.5, 1.72) (`trackSceneLoad`,
/// `ov002_track_scene.cpp:241`).
pub const SKY_SCALE_FX: [i32; 3] = [0x1B85, 0x1800, 0x1B85];

/// A full turn of the sky angle in fx32 radians, 0x6488 (`trackSceneUpdateSky`, `ov002_track_scene.cpp:376-384`).
pub const SKY_FULL_TURN: i32 = 0x6488;

/// The sky's scale as reals.
#[must_use]
pub fn sky_scale() -> [f32; 3] {
    SKY_SCALE_FX.map(|v| v as f32 / FX_ONE)
}

/// One frame of the sky's turn (`trackSceneUpdateSky`, `ov002_track_scene.cpp:377-380`): `angle + speed`, back
/// to 0 once it reaches [`SKY_FULL_TURN`] (only that test: a negative speed keeps going down, and the sine
/// lookup folds the negative angle, `tracks.md` §3.2). Wrapping arithmetic, so no input panics.
#[must_use]
pub fn advance_sky_angle(angle: i32, speed: i32) -> i32 {
    let a = angle.wrapping_add(speed);
    if a >= SKY_FULL_TURN { 0 } else { a }
}

/// The angle after so many frames of [`advance_sky_angle`], from `start`. A speed below 1 leaves it there.
#[must_use]
pub fn sky_angle_after(start: i32, speed: i32, frames: u32) -> i32 {
    if speed < 1 {
        return start;
    }
    let (speed, frames) = (i64::from(speed), i64::from(frames));
    // Frames until it is back to 0, from an angle below a full turn.
    let turn =
        |from: i32| (i64::from(SKY_FULL_TURN.saturating_sub(from)).max(1) + speed - 1) / speed;
    let first = turn(start);
    let angle = if frames < first {
        i64::from(start) + frames * speed
    } else {
        (frames - first) % turn(0) * speed
    };
    // Below a full turn, or `start` itself.
    angle as i32
}

/// The sky's transform for a frame (`trackSceneUpdateSky`, `ov002_track_scene.cpp:381-383`; `tracks.md` §4.3):
/// scale [`SKY_SCALE_FX`], rotation about Y by the sky angle's table sine and cosine (`sin`, `cos` in fx32, from
/// the NitroSDK table at the angle's index, `tracks.md` §3.2), translation (eye x, 0, eye z): centred under the
/// camera at height 0. Call it after every camera move. A non-finite eye coordinate gives 0 there.
#[must_use]
pub fn sky_transform(camera_eye: [f32; 3], sin: i32, cos: i32) -> ModelTransform {
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    ModelTransform {
        rotation: rot_y_fx(sin, cos),
        translation: [finite(camera_eye[0]), 0.0, finite(camera_eye[2])],
        scale: sky_scale(),
        swap_culling: false,
    }
}

/// A world coordinate as fx32 (rounded to the nearest raw unit, saturating; NaN → 0), for the code that reads
/// the game's raw camera position.
#[must_use]
pub fn fx_from_f32(v: f32) -> i32 {
    // `as` saturates and maps NaN to 0.
    (v * FX_ONE).round() as i32
}

/// Quads per side of the ground plane (`GroundParticles::draw`, `src/graphics/ground_particles.cpp:76-77`).
pub const GROUND_QUADS_PER_SIDE: usize = 5;

/// The ground's per-quad scale in fx32, 0x10002 in x and z, 1.0 in y (`ground_particles.cpp:79`).
const GROUND_SCALE_XZ: i32 = 0x10002;
/// Translation step and origin per quad (`ground_particles.cpp:80`).
const GROUND_STEP: i32 = 0xFFFC;
const GROUND_ORIGIN: i32 = -0xC000;
/// Height before the camera's drop (`ground_particles.cpp:73`).
const GROUND_BASE_Y: i32 = 0xF9A;
/// Corner coordinates as sent, fx16 (`ground_particles.cpp:84-90`).
const GROUND_HALF: i32 = 0x7FFE;
const GROUND_CORNER_Y: i32 = -0xF32;
/// The texture coordinate the code sends, fx32 (`G3_TexCoord(0x900000, …)`, `ground_particles.cpp:83-89`).
const GROUND_TEXCOORD_FX: i32 = 0x90_0000;

/// What `G3_TexCoord` sends for an fx32 coordinate: `(s16)(v >> 8)` in 1.11.4 texels (`GX_FX16ST`,
/// `src/vendor/NitroSDK/include/nitro/gx/g3.h:614`), so 0x900000 (2304.0) wraps to −1792 texels.
#[must_use]
pub fn g3_texcoord(v: i32) -> f32 {
    f32::from((v >> 8) as i16) / 16.0
}

/// How far the ground plane sinks for a camera at raw fx32 height `camera_y` (`GroundParticles::draw`,
/// `ground_particles.cpp:64-73`): clamp((y − 0x2666) >> 2, 0, 0x2000), raw fx32. The plane sits at
/// y = (0x68 − drop) raw: ≈ 0.025 up to a camera height of ≈ 2.4, sinking to ≈ −1.975 at ≈ 10.4 and above.
#[must_use]
pub fn ground_drop_raw(camera_y: i32) -> i32 {
    (camera_y.wrapping_sub(0x2666) >> 2).clamp(0, 0x2000)
}

/// The ground plane's transform for a frame: translation (0, −drop, 0) with [`ground_drop_raw`] of the camera's
/// height (the eye's y, converted with [`fx_from_f32`]). The plane does not follow the camera in x and z. Call it
/// after every camera move.
#[must_use]
pub fn ground_transform(camera_eye_y: f32) -> ModelTransform {
    let drop = ground_drop_raw(fx_from_f32(camera_eye_y));
    ModelTransform {
        rotation: IDENTITY3,
        translation: [0.0, -(drop as f32) / FX_ONE, 0.0],
        scale: [1.0; 3],
        swap_culling: false,
    }
}

/// The ground plane as the game draws it (`GroundParticles::draw`, `ground_particles.cpp:60-95`; `tracks.md`
/// §4.4), at a camera drop of 0 (move it with [`ground_transform`]):
///
/// - 5 × 5 quads, quad (i, j) = the corners (±0x7FFE, −0xF32, ±0x7FFE) translated by
///   (i·0xFFFC − 0xC000, 0xF9A, j·0xFFFC − 0xC000) and then scaled by (0x10002, 1.0, 0x10002) (the scale is the
///   mesh matrix, the translation is in the vertices): each ≈ 256 × 256 world units, the plane ≈ −320..960 in x
///   and z, at y ≈ 0.025;
/// - every vertex coloured `color` (the scene's `groundColor`, `config/tracks` `[13..15]` divided by 132), not
///   lit; texture coordinates (−1792, 0), (−1792, −1792), (0, −1792), (0, 0) texels for the corners (−x, +z),
///   (−x, −z), (+x, −z), (+x, +z) ([`g3_texcoord`]);
/// - one material: no lights, modulate, both faces, polygon ID 0, alpha 31, fog on, colours zeroed, the texture
///   repeated in S and T without flip and with the identity matrix.
///
/// `texture` is the ground model's widest texture (`particleContextFindTexture`,
/// `src/graphics/particle_context.cpp:56-134`), decoded with colour 0 transparent (`particleContextBindTexture`,
/// `:161-177`); the caller picks and decodes it. `None` draws the plane untextured, in `color`. Do not apply a
/// preset's material edits to this model: the game draws it outside `Model::setupMaterials`.
#[must_use]
pub fn ground_model(texture: Option<RgbaTexture>, color: Rgb5) -> RenderModel {
    let fx = |v: i32| v as f32 / FX_ONE;
    let s = g3_texcoord(GROUND_TEXCOORD_FX);
    // (corner x sign, corner z sign, S, T) in the order sent.
    let corners = [
        (-1, 1, s, 0.0),
        (-1, -1, s, s),
        (1, -1, 0.0, s),
        (1, 1, 0.0, 0.0),
    ];
    let n = GROUND_QUADS_PER_SIDE as i32;
    let mut vertices = Vec::with_capacity(GROUND_QUADS_PER_SIDE * GROUND_QUADS_PER_SIDE * 4);
    for i in 0..n {
        for j in 0..n {
            let tx = i * GROUND_STEP + GROUND_ORIGIN;
            let tz = j * GROUND_STEP + GROUND_ORIGIN;
            for &(sx, sz, cs, ct) in &corners {
                vertices.push(Vertex {
                    position: [
                        fx(sx * GROUND_HALF + tx),
                        fx(GROUND_CORNER_Y + GROUND_BASE_Y),
                        fx(sz * GROUND_HALF + tz),
                    ],
                    normal: None,
                    lit: false,
                    color: Some(color),
                    texcoord: Some([cs, ct]),
                });
            }
        }
    }
    let scale = fx(GROUND_SCALE_XZ);
    let texture_binding = texture.as_ref().map(|t| MaterialTexture {
        texture: 0,
        repeat_s: true,
        repeat_t: true,
        flip_s: false,
        flip_t: false,
        texgen: TexGen::None,
        matrix: IDENTITY4,
        envmap: false,
        orig_size: [t.width, t.height],
    });
    let material = Material {
        name: "ground".into(),
        diffuse: Rgb5::BLACK,
        ambient: Rgb5::BLACK,
        specular: Rgb5::BLACK,
        emission: Rgb5::BLACK,
        vertex_color: false,
        shininess_table: false,
        light_mask: 0,
        polygon_mode: PolygonMode::Modulate,
        render_back: true,
        render_front: true,
        translucent_depth_update: false,
        far_plane: false,
        one_dot: false,
        depth_equal: false,
        fog: true,
        alpha: 31,
        polygon_id: 0,
        texture: texture_binding,
    };
    RenderModel {
        meshes: vec![Mesh {
            name: "ground".into(),
            material: 0,
            matrix: scale4([scale, 1.0, scale]),
            normal_matrix: IDENTITY3,
            billboard: false,
            primitives: vec![Primitive {
                kind: PrimitiveKind::Quads,
                vertices,
            }],
        }],
        materials: vec![material],
        textures: texture.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::transform_point;

    #[test]
    fn sky_angle_wraps_like_the_game() {
        assert_eq!(advance_sky_angle(0, 2), 2);
        assert_eq!(advance_sky_angle(SKY_FULL_TURN - 2, 1), SKY_FULL_TURN - 1);
        assert_eq!(advance_sky_angle(SKY_FULL_TURN - 1, 1), 0);
        assert_eq!(
            advance_sky_angle(SKY_FULL_TURN - 1, 2),
            0,
            "not modulo: back to 0"
        );
        assert_eq!(
            advance_sky_angle(0, -1),
            -1,
            "negative speeds are not folded here"
        );
        assert_eq!(
            advance_sky_angle(i32::MAX, 1),
            i32::MIN,
            "no overflow panic"
        );
    }

    #[test]
    fn many_frames_at_once_turn_the_sky_as_far() {
        for (start, speed) in [
            (0, 1),
            (0, 2),
            (25_000, 7),
            (SKY_FULL_TURN - 1, 3),
            (100, 0),
        ] {
            let mut angle = start;
            for frames in 0..60_000 {
                assert_eq!(
                    sky_angle_after(start, speed, frames),
                    angle,
                    "{start} {speed} {frames}"
                );
                angle = advance_sky_angle(angle, speed);
            }
        }
    }

    #[test]
    fn sky_is_centred_under_the_camera() {
        let t = sky_transform([100.0, 37.0, -20.0], 0, 4096);
        assert_eq!(t.translation, [100.0, 0.0, -20.0]);
        assert_eq!(
            t.scale,
            [0x1B85 as f32 / 4096.0, 1.5, 0x1B85 as f32 / 4096.0]
        );
        assert_eq!(t.rotation, IDENTITY3);
        let t = sky_transform([f32::NAN, 0.0, f32::INFINITY], 4096, 6);
        assert_eq!(t.translation, [0.0; 3]);
        // A quarter turn with the table's pair: +X goes to −Z (MTX_RotY43, row 0 = (c, 0, −s)).
        assert_eq!(t.rotation[0], [6.0 / 4096.0, 0.0, -1.0]);
    }

    #[test]
    fn ground_drop_follows_the_camera_height() {
        assert_eq!(ground_drop_raw(0), 0);
        assert_eq!(ground_drop_raw(0x2666), 0);
        assert_eq!(ground_drop_raw(0x2666 + 4), 1);
        assert_eq!(ground_drop_raw(0x2666 + 0x8000), 0x2000);
        assert_eq!(ground_drop_raw(i32::MAX), 0x2000);
        // The s32 subtraction wraps as the ARM's does; no panic.
        assert_eq!(ground_drop_raw(i32::MIN), 0x2000);
        assert_eq!(ground_drop_raw(-0x10000), 0);
        assert_eq!(ground_transform(1.0).translation, [0.0, 0.0, 0.0]);
        assert_eq!(ground_transform(100.0).translation, [0.0, -2.0, 0.0]);
        // Camera 1 unit above the start of the drop: (0x1000 >> 2) = 0x400 raw = 0.25.
        let y = (0x2666 + 0x1000) as f32 / 4096.0;
        assert_eq!(ground_transform(y).translation[1], -0.25);
        assert_eq!(fx_from_f32(f32::NAN), 0);
        assert_eq!(fx_from_f32(f32::INFINITY), i32::MAX);
    }

    #[test]
    fn texcoord_wraps_to_minus_1792() {
        assert_eq!(g3_texcoord(0x90_0000), -1792.0);
        assert_eq!(g3_texcoord(0), 0.0);
        // fx32 1.0 is one texel; 1/16 texel is the finest step.
        assert_eq!(g3_texcoord(0x1000), 1.0);
        assert_eq!(g3_texcoord(0x100), 1.0 / 16.0);
    }

    #[test]
    fn ground_model_matches_the_game_geometry() {
        let tex = RgbaTexture {
            name: "grass".into(),
            width: 128,
            height: 128,
            rgba: vec![255; 128 * 128 * 4],
        };
        let m = ground_model(Some(tex), Rgb5::new(21, 25, 31));
        let stats = crate::validate_model(&m).expect("valid");
        assert_eq!((stats.meshes, stats.polygons, stats.triangles), (1, 25, 50));
        let mesh = &m.meshes[0];
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in &mesh.primitives[0].vertices {
            let p = transform_point(v.position, &mesh.matrix);
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            assert_eq!(v.color, Some(Rgb5::new(21, 25, 31)));
            assert!(!v.lit && v.normal.is_none());
        }
        // ≈ −320..960 on x and z (tracks.md §4.4), y = 0x68 raw.
        for k in [0, 2] {
            assert!((lo[k] + 320.0).abs() < 0.2, "min {k}: {}", lo[k]);
            assert!((hi[k] - 960.0).abs() < 0.2, "max {k}: {}", hi[k]);
        }
        assert_eq!(lo[1], 0x68 as f32 / 4096.0);
        assert_eq!(hi[1], lo[1]);
        // First quad (i = j = 0): centre ≈ (−192, −192), side ≈ 256.
        let q: Vec<[f32; 4]> = mesh.primitives[0].vertices[..4]
            .iter()
            .map(|v| transform_point(v.position, &mesh.matrix))
            .collect();
        assert!(((q[0][0] + q[2][0]) / 2.0 + 192.0).abs() < 0.1);
        assert!((q[2][0] - q[0][0] - 256.0).abs() < 0.1);
        let texcoords: Vec<_> = mesh.primitives[0].vertices[..4]
            .iter()
            .map(|v| v.texcoord)
            .collect();
        assert_eq!(
            texcoords,
            [
                Some([-1792.0, 0.0]),
                Some([-1792.0, -1792.0]),
                Some([0.0, -1792.0]),
                Some([0.0, 0.0])
            ]
        );
        let mat = &m.materials[0];
        assert!(mat.fog && mat.render_back && mat.render_front);
        assert_eq!((mat.light_mask, mat.alpha, mat.polygon_id), (0, 31, 0));
        let t = mat.texture.as_ref().expect("textured");
        assert!(t.repeat_s && t.repeat_t && !t.flip_s && !t.flip_t);
        assert_eq!(t.texgen, TexGen::None);

        let plain = ground_model(None, Rgb5::WHITE);
        assert!(plain.materials[0].texture.is_none() && plain.textures.is_empty());
        assert!(crate::validate_model(&plain).is_ok());
    }
}
