//! Made-up models out and in again: what our own reading gives back, what every other program gets, damaged files, and pictures of
//! both beside the original.

use serde_json::{Value, json};
use tmds_render::formula::{light_vertex, polygon_iter};
use tmds_render::math::{IDENTITY3, look_at, rot_y_fx, rot_y3, transform_dir, upper3};
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{
    Camera, Material, MaterialTexture, Mesh, ModelTransform, PolygonMode, Primitive, PrimitiveKind,
    RenderModel, Rgb5, RgbaTexture, Scene, TexGen, Vertex,
};

use crate::write::{Export, Part, write};
use crate::{Layer, Light, Reading, WriteError, Written, read};

#[path = "../../tmds-render/tests/common/mod.rs"]
mod common;

fn picture(name: &str, alpha: impl Fn(u32, u32) -> u8) -> RgbaTexture {
    let texels = (0..16 * 8).map(|i| (i % 16, i / 16));
    RgbaTexture {
        name: name.into(),
        width: 16,
        height: 8,
        rgba: texels
            .flat_map(|(x, y)| [(x * 255 / 31 * 2) as u8, (y * 32) as u8, 99, alpha(x, y)])
            .collect(),
    }
}

fn on(texture: usize) -> MaterialTexture {
    MaterialTexture {
        texture,
        repeat_s: true,
        repeat_t: true,
        flip_s: false,
        flip_t: false,
        texgen: TexGen::None,
        matrix: tmds_render::math::IDENTITY4,
        envmap: false,
        orig_size: [0, 0],
    }
}

/// A strip of four corners that stands at `x` and faces +Z.
fn wall(x: f32, kind: PrimitiveKind, change: impl Fn(&mut Vertex)) -> Primitive {
    let places = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
    let order: [usize; 4] = match kind {
        PrimitiveKind::Quads => [0, 1, 3, 2],
        _ => [0, 1, 2, 3],
    };
    let vertices = order.map(|i| {
        let [u, v] = places[i];
        let mut c = Vertex {
            position: [x + u, v, 0.0],
            normal: Some([0.0, 0.0, 511.0 / 512.0]),
            lit: true,
            color: None,
            texcoord: Some([u * 24.0, v * -8.0]),
        };
        change(&mut c);
        c
    });
    Primitive {
        kind,
        vertices: vertices.to_vec(),
    }
}

/// One wall for each thing that a file has to carry.
pub fn model() -> RenderModel {
    let plain = Material {
        light_mask: 0xF,
        shininess_table: false,
        emission: Rgb5::BLACK,
        ..Material::default()
    };
    let named = |name: &str, texture: Option<MaterialTexture>| Material {
        name: name.into(),
        texture,
        ..plain.clone()
    };
    let mut reflecting = on(0);
    (reflecting.envmap, reflecting.texgen) = (true, TexGen::Normal);
    reflecting.orig_size = [16, 8];
    let mut doubled = on(0);
    doubled.texgen = TexGen::TexCoord;
    (doubled.matrix[0][0], doubled.matrix[1][1]) = (2.0, 2.0);
    let materials = vec![
        named("lit", None),
        named("own", None),
        named("road", Some(on(0))),
        named("fence", Some(on(1))),
        Material {
            alpha: 13,
            emission: Rgb5::new(31, 0, 0),
            ..named("lamp", Some(on(2)))
        },
        Material {
            render_back: true,
            ..named(
                "both",
                Some(MaterialTexture {
                    flip_s: true,
                    ..on(0)
                }),
            )
        },
        Material {
            render_back: true,
            render_front: false,
            ..named("back", None)
        },
        named("window", Some(reflecting)),
        named("twice", Some(doubled)),
        Material {
            alpha: 4,
            polygon_mode: PolygonMode::Decal,
            depth_equal: true,
            ..named("sheen", Some(on(0)))
        },
        Material {
            alpha: 0,
            ..named("lamp that is off", None)
        },
    ];
    let strip = PrimitiveKind::TriangleStrip;
    let mut meshes: Vec<Mesh> = (0..materials.len())
        .map(|i| Mesh {
            name: format!("{} shape", materials[i].name),
            material: i,
            primitives: vec![wall(i as f32 * 1.25, strip, |v| match i {
                1 => (v.lit, v.normal, v.color) = (false, None, Some(Rgb5::new(31, 9, 2))),
                // On the first wall.
                9 => v.position[0] -= 9.0 * 1.25,
                7 => v.texcoord = None,
                _ => {}
            })],
            ..Mesh::default()
        })
        .collect();
    // The console's own way to write large models down, and quads.
    meshes[0].matrix[1][1] = 2.0;
    meshes[2].primitives = vec![wall(2.5, PrimitiveKind::Quads, |_| {})];
    // Seen from behind only.
    meshes[6].primitives[0].vertices.swap(0, 1);
    meshes[6].primitives[0].vertices.swap(2, 3);
    RenderModel {
        meshes,
        materials,
        textures: vec![
            picture("road", |_, _| 255),
            picture("fence", |x, y| if (x + y) % 4 == 0 { 0 } else { 255 }),
            picture("lamp", |x, _| (x * 255 / 15) as u8),
        ],
    }
}

fn scene() -> Scene {
    let camera = Camera {
        eye: [3.0, 3.0, 11.0],
        target: [6.5, 0.8, 0.0],
        ..Camera::default()
    };
    let mut s = Preset::Race(RaceConfig::default()).scene(camera);
    s.fog.enabled = false;
    s.clear_alpha = 31;
    s
}

/// One of ours, with the game's light in its colours.
pub fn a_file() -> Vec<u8> {
    save(&model(), Light::Game, ModelTransform::default()).bytes
}

fn save(m: &RenderModel, light: Light, transform: ModelTransform) -> Written {
    let scene = scene();
    let parts = vec![Part {
        name: "walls".into(),
        model: Some(("walls", m)),
        transform,
        group: "",
        layer: Layer::Seen,
        note: Value::Null,
    }];
    let e = Export {
        name: "Walls",
        parts,
        light,
        scene: &scene,
        lit_as: "race",
        note: Value::Null,
    };
    write(&e).expect("it can be saved")
}

/// A mesh's triangles, whatever it is made of.
fn triangles(m: &Mesh) -> Vec<[Vertex; 3]> {
    let all = m.primitives.iter().flat_map(|p| {
        polygon_iter(p.kind, p.vertices.len())
            .flat_map(|q| q.triangles().collect::<Vec<_>>())
            .map(|t| t.map(|i| p.vertices[i]))
    });
    all.map(|t| {
        t.map(|mut v| {
            let [x, y, z, _] = tmds_render::math::transform_point(v.position, &m.matrix);
            v.position = [x, y, z];
            v
        })
    })
    .collect()
}

#[test]
fn our_own_reading_gives_back_what_was_saved() {
    let m = model();
    let w = save(&m, Light::Game, ModelTransform::default());
    let d = read(&w.bytes, Reading::Ours).expect("our own file");
    assert_eq!((d.name.as_str(), d.nodes.len()), ("Walls", 1));
    assert_eq!(d.nodes[0].transform, ModelTransform::default());
    let back = &d.models[d.nodes[0].model.expect("a model")];
    // All but the lamp that is off.
    let drawn = m.meshes.len() - 1;
    assert_eq!((back.meshes.len(), w.triangles), (drawn, 2 * drawn));
    assert_eq!(back.meshes[3].name, "fence shape");
    assert_eq!(back.textures, m.textures);
    for (i, (a, b)) in m.meshes.iter().zip(&back.meshes).enumerate() {
        let (old, new) = (&m.materials[i], &back.materials[b.material]);
        let without = |m: &Material| Material {
            texture: None,
            ..m.clone()
        };
        assert_eq!(without(old), without(new));
        let wrap = |t: &MaterialTexture| (t.repeat_s, t.repeat_t, t.flip_s, t.flip_t, t.envmap);
        assert_eq!(
            old.texture.as_ref().map(wrap),
            new.texture.as_ref().map(wrap)
        );
        for (a, b) in triangles(a)
            .iter()
            .flatten()
            .zip(triangles(b).iter().flatten())
        {
            let mut a = *a;
            if old.texture.is_none() {
                // Where it would be on a picture that it does not have.
                a.texcoord = None;
            }
            if i == 8 {
                // The matrix for its picture is worked in.
                a.texcoord = a.texcoord.map(|t| t.map(|v| v * 2.0));
            }
            let near = (0..3).all(|k| (a.position[k] - b.position[k]).abs() < 1e-5);
            assert!(near, "{}: {a:?} {b:?}", old.name);
            a.position = b.position;
            assert_eq!(a, *b, "{}", old.name);
        }
    }
    let lost = w.lost.join("\n");
    assert!(
        lost.contains("Reflections") && lost.contains("2 mm"),
        "{lost}"
    );
    assert_eq!(w.lost.len(), 2, "{lost}");
}

#[test]
fn others_see_the_games_light_in_the_colours() {
    let m = model();
    let turned = ModelTransform {
        rotation: rot_y3(0.7),
        translation: [1.0, 2.0, 3.0],
        ..ModelTransform::default()
    };
    let w = save(&m, Light::Game, turned);
    let d = read(&w.bytes, Reading::Others).expect("our own file");
    assert_eq!(d.nodes[0].name, "Walls");
    assert_eq!(d.nodes[0].transform.translation, [1.0, 2.0, 3.0]);
    let s = scene();
    let view = upper3(&look_at(s.camera.eye, s.camera.target, s.camera.up));
    let lights = s
        .lights
        .map(|l| (transform_dir(l.direction, &view), l.color));
    let n = transform_dir([0.0, 0.0, 511.0 / 512.0], &rot_y3(0.7));
    let lighting = tmds_render::formula::LightingMaterial {
        diffuse: Rgb5::gray(16),
        ambient: Rgb5::gray(16),
        specular: Rgb5::gray(16),
        emission: Rgb5::BLACK,
        light_mask: 0xF,
        shininess_table: false,
    };
    let lit = light_vertex(
        transform_dir(n, &view),
        &lights,
        &lighting,
        &s.shininess_table,
    );
    let back = &d.models[0];
    let first = |i: usize| back.meshes[i].primitives[0].vertices[0];
    assert_eq!(first(0).color, Some(lit));
    assert_eq!(first(1).color, Some(Rgb5::new(31, 9, 2)));
    // Transparency: solid, with holes, partly, and as solid as the material.
    let alpha = |i: usize| {
        let m = &back.materials[i];
        let t = m.texture.as_ref().map(|t| &back.textures[t.texture].rgba);
        (m.alpha, t.map(|t| (t[3], t[4 + 3])))
    };
    assert_eq!(alpha(2), (31, Some((255, 255))));
    assert_eq!(alpha(3), (31, Some((0, 255))));
    assert_eq!(alpha(4), (13, Some((0, 17))));
    assert!(back.materials[5].render_back);
    // What only its back could be seen of has been turned around.
    assert!(back.materials[6].render_front);
}

#[test]
fn a_program_can_light_it_instead() {
    let w = save(&model(), Light::Program, ModelTransform::default());
    let text = String::from_utf8_lossy(&w.bytes).into_owned();
    // Only the wall with colours of its own has them, and the lamp.
    assert_eq!(text.matches("COLOR_0").count(), 2);
    assert_eq!(text.matches("\"KHR_materials_unlit\":{}").count(), 2);
    let d = read(&w.bytes, Reading::Ours).expect("our own file");
    assert!(d.models[0].meshes[0].primitives[0].vertices[0].lit);
}

#[test]
fn parts_with_the_same_model_share_it() {
    let m = model();
    let scene = scene();
    // The game's quarter turn is a little off.
    let turns = [IDENTITY3, IDENTITY3, rot_y_fx(4096, 6)];
    let parts = turns.iter().enumerate().map(|(i, r)| Part {
        name: format!("part {i}"),
        model: Some(("walls", &m)),
        group: "",
        layer: Layer::Seen,
        note: Value::Null,
        transform: ModelTransform {
            rotation: *r,
            translation: [i as f32 * 32.0, 8.0, 0.0],
            ..ModelTransform::default()
        },
    });
    let mut e = Export {
        name: "Track",
        parts: parts.collect(),
        light: Light::Game,
        scene: &scene,
        lit_as: "race",
        note: Value::Null,
    };
    let w = write(&e).expect("saved");
    let d = read(&w.bytes, Reading::Ours).expect("read");
    let models: Vec<usize> = d.nodes.iter().filter_map(|n| n.model).collect();
    assert_eq!(models, [0, 0, 1], "turned, the light falls otherwise");
    assert_eq!(d.nodes[2].transform.translation, [64.0, 8.0, 0.0]);
    let r = d.nodes[2].transform.rotation;
    assert!(
        (r[0][2] + 1.0).abs() < 1e-3 && (r[2][0] - 1.0).abs() < 1e-3,
        "{r:?}"
    );
    // The pictures are there once.
    let text = String::from_utf8_lossy(&w.bytes).into_owned();
    assert_eq!(text.matches("image/png").count(), 3);

    e.parts[1].transform.rotation[0][0] = -1.0;
    assert!(matches!(write(&e), Err(WriteError::Transform(p)) if p == "part 1"));
    e.parts.clear();
    assert!(matches!(write(&e), Err(WriteError::Empty)));
}

/// A place with only a name, groups, notes, and what is not shown at first.
#[test]
fn a_file_has_groups_notes_and_other_scenes() {
    let m = model();
    let scene = scene();
    let part = |name: &str, group, model: Option<&'static str>, layer: Layer| Part {
        name: name.into(),
        model: model.map(|name| (name, &m)),
        transform: ModelTransform {
            translation: [0.0, f32::from(layer as u8), 4.0],
            ..ModelTransform::default()
        },
        group,
        layer,
        note: json!({"role": name}),
    };
    let road = Some("Road");
    let parts = vec![
        part("Road 001", "Blocks", road, Layer::Seen),
        part("Start", "Lines", None, Layer::Seen),
        part("Road 001 (distance)", "", road, Layer::Distance),
        part("Road 001 collision", "", road, Layer::Collision),
        part("Road 002", "Blocks", road, Layer::Seen),
        part("Sky", "", road, Layer::Seen),
    ];
    let e = Export {
        name: "Track",
        parts,
        light: Light::Game,
        scene: &scene,
        lit_as: "race",
        note: json!({"role": "track", "track": "sta/easy/0"}),
    };
    let w = write(&e).expect("saved");
    let d = read(&w.bytes, Reading::Others).expect("read");
    let of = |n: &crate::Node| (n.name.clone(), n.group.clone(), n.model, n.layer);
    let all: Vec<_> = d.nodes.iter().map(of).collect();
    let want = [
        ("Sky", "", Some(0), Layer::Seen),
        ("Road 001", "Blocks", Some(0), Layer::Seen),
        ("Road 002", "Blocks", Some(0), Layer::Seen),
        ("Start", "Lines", None, Layer::Seen),
        // One thing alone has the name of its scene.
        ("Track collision", "", Some(0), Layer::Collision),
        ("Track (distance)", "", Some(0), Layer::Distance),
    ];
    let want = want.map(|(n, g, m, l)| (n.to_owned(), g.to_owned(), m, l));
    assert_eq!(all, want);
    let note = json!({"role": "track", "track": "sta/easy/0", "version": 1});
    assert_eq!(d.note, note);
    assert_eq!(d.nodes[3].note, json!({"role": "Start", "version": 1}));
    // What is not shown does not count.
    assert_eq!(w.triangles, 3 * 2 * (m.meshes.len() - 1));
}

fn description(file: &[u8]) -> Value {
    let long = u32::from_le_bytes(file[12..16].try_into().expect("four bytes")) as usize;
    serde_json::from_slice(&file[20..20 + long]).expect("JSON")
}

/// The file with another description.
pub fn with_description(file: &[u8], change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let long = u32::from_le_bytes(file[12..16].try_into().expect("four bytes")) as usize;
    let mut d = description(file);
    change(&mut d);
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let rest = &file[20 + long..];
    let mut out = file[..8].to_vec();
    out.extend(((20 + text.len() + rest.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend(rest);
    out
}

/// A block alone in a file, turned by so many quarters.
fn alone(m: &RenderModel, light: Light, turn: f32) -> Value {
    let scene = scene();
    let transform = ModelTransform {
        rotation: rot_y3(turn * std::f32::consts::FRAC_PI_2),
        ..ModelTransform::default()
    };
    let e = Export {
        name: "Road",
        parts: vec![Part {
            name: "Road".into(),
            model: Some(("Road", m)),
            transform,
            group: "",
            layer: Layer::Seen,
            note: json!({"role": "block"}),
        }],
        light,
        scene: &scene,
        lit_as: "race",
        note: Value::Null,
    };
    description(&write(&e).expect("saved").bytes)
}

/// The same names and the same tree for the same thing, whatever is beside it or came before it.
#[test]
fn names_and_the_tree_say_what_it_is() {
    let m = model();
    for (turn, name) in [
        (0.0, "Road"),
        (1.0, "Road, turned 90"),
        (3.0, "Road, turned 270"),
    ] {
        let d = alone(&m, Light::Game, turn);
        assert_eq!(d["nodes"].as_array().map(Vec::len), Some(1), "{turn}");
        assert_eq!(d["nodes"][0]["name"], "Road");
        assert_eq!(d["nodes"][0]["extras"]["tmds"]["role"], "block");
        assert_eq!(d["nodes"][0].get("rotation").is_some(), turn != 0.0);
        assert_eq!(d["meshes"][0]["name"], name);
    }
    // Where nothing in the file depends on the turn, all turns share one shape.
    let mut plain = m.clone();
    plain.meshes.truncate(4);
    let d = alone(&plain, Light::Program, 1.0);
    assert_eq!(d["meshes"][0]["name"], "Road");
}

/// Blender keeps the notes at materials and none at shapes, so the material has to say whose colour the corners have. One that is used both ways is there
/// twice.
#[test]
fn a_material_says_whose_colour_it_is() {
    let mut m = model();
    m.meshes.truncate(2);
    m.meshes[1].material = 0;
    let d = alone(&m, Light::Game, 0.0);
    let all = d["materials"].as_array().expect("a list");
    let notes: Vec<&Value> = all.iter().map(|m| &m["extras"]["tmds"]).collect();
    let colours: Vec<&Value> = notes.iter().map(|n| &n["colour"]).collect();
    assert_eq!(colours, ["light", "own"]);
    assert!(all.iter().all(|m| m["name"] == "lit"));
    assert!(notes.iter().all(|n| n["version"] == 1));
}

#[test]
fn a_file_of_a_newer_version_is_refused_in_words() {
    let w = save(&model(), Light::Game, ModelTransform::default());
    let newer = with_description(&w.bytes, |d| {
        d["asset"]["extras"]["tmds"]["version"] = 2.into();
    });
    for with in [Reading::Ours, Reading::Others] {
        assert!(read(&w.bytes, with).is_ok());
        let e = read(&newer, with).expect_err("a newer one").to_string();
        assert!(e.contains("newer version"), "{e}");
    }
}

/// An object that is its own child would never end.
#[test]
fn an_object_inside_of_itself_is_refused() {
    let w = save(&model(), Light::Game, ModelTransform::default());
    let bad = with_description(&w.bytes, |d| {
        d["nodes"] = json!([{"name": "", "children": [0]}]);
    });
    let e = read(&bad, Reading::Ours).expect_err("no end").to_string();
    assert!(e.contains("objects in objects"), "{e}");
}

#[test]
fn a_damaged_file_is_an_error_and_never_a_panic() {
    let w = save(&model(), Light::Game, ModelTransform::default());
    assert!(read(b"", Reading::Ours).is_err());
    for n in (0..w.bytes.len()).step_by(7) {
        assert!(read(&w.bytes[..n], Reading::Ours).is_err(), "cut at {n}");
        for (bit, with) in [(0x01, Reading::Ours), (0x40, Reading::Others)] {
            let mut bad = w.bytes.clone();
            bad[n] ^= bit;
            // A changed colour or name is no error.
            let _ = read(&bad, with);
        }
    }
}

/// The original and both readings, drawn by the same renderer.
#[test]
fn the_file_looks_like_the_original() {
    let Some(gpu) = common::gpu("the_file_looks_like_the_original") else {
        return;
    };
    let m = model();
    let w = save(&m, Light::Game, ModelTransform::default());
    let mut r = tmds_render::Renderer::new(&gpu.device, &gpu.queue);
    let mut draw = |m: &RenderModel| {
        let up = r.upload(m).expect("uploaded");
        let target = r.create_target(480, 160).expect("a target");
        r.render(&target, &up, &scene()).expect("drawn");
        pollster::block_on(r.read_rgba(&target)).expect("read back")
    };
    let original = draw(&m);
    assert!(!original.is_uniform());
    for with in [Reading::Ours, Reading::Others] {
        let again = draw(&read(&w.bytes, with).expect("read").models[0]);
        let pairs = original
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(again.rgba.as_chunks::<4>().0);
        let other = pairs.filter(|(a, b)| a != b).count();
        println!("{with:?}: {other} pixels differ");
        assert!(other <= 480 * 160 / 1000, "{with:?}: {other} pixels differ");
    }
}
