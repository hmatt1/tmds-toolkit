//! Files that nobody of us has written, made up for each rule of `docs/studio/model-import.md`, and files that lie. Real ones out of Blender:
//! `tests/blender.rs`.

use serde_json::{Value, json};
use tmds_render::Rgb5;

use super::*;
use crate::png;

/// A file with this description and these bytes.
fn glb(mut d: Value, bin: &[u8]) -> Vec<u8> {
    if let Some(all) = d.as_object_mut() {
        let asset = all.entry("asset").or_insert_with(|| json!({}));
        if let Some(asset) = asset.as_object_mut() {
            asset.insert("version".into(), "2.0".into());
        }
        all.insert("buffers".into(), json!([{"byteLength": bin.len()}]));
    }
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut bin = bin.to_vec();
    bin.resize(bin.len().next_multiple_of(4), 0);
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
    for (kind, part) in [(b"JSON", &text), (b"BIN\0", &bin)] {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(kind);
        out.extend(part);
    }
    out
}

fn bytes(all: &[f32]) -> Vec<u8> {
    all.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// One triangle that stands and faces +Z, one unit wide and two high, with a picture, and a description that a test can change.
fn plain() -> (Value, Vec<u8>) {
    let mut bin = bytes(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0]);
    bin.extend(bytes(&[0.0, 1.0, 1.0, 1.0, 0.0, 0.0]));
    let rgba: Vec<u8> = (0..64).flat_map(|i| [i * 4, 10, 20, 255]).collect();
    let picture = png::write(8, 8, &rgba);
    let long = picture.len();
    bin.extend(picture);
    let d = json!({
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "sign", "mesh": 0}],
        "meshes": [{"name": "Sign", "primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "material": 0}]}],
        "materials": [{"name": "paint", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
        "textures": [{"source": 0, "sampler": 0}],
        "samplers": [{"magFilter": 9728}],
        "images": [{"name": "dots", "bufferView": 1}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
            {"bufferView": 0, "byteOffset": 36, "componentType": 5126, "count": 3, "type": "VEC2"},
        ],
        "bufferViews": [{"buffer": 0, "byteLength": 60}, {"buffer": 0, "byteOffset": 60, "byteLength": long}],
    });
    (d, bin)
}

fn opened(d: Value, bin: &[u8]) -> Opened {
    super::open(&glb(d, bin), &Opening::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn refused(d: Value, bin: &[u8]) -> String {
    let made = super::open(&glb(d, bin), &Opening::default());
    made.expect_err("refused").to_string()
}

fn corners(o: &Opened) -> Vec<tmds_render::Vertex> {
    let all = o.document.models.iter().flat_map(|m| &m.meshes);
    all.flat_map(|m| m.primitives[0].vertices.clone()).collect()
}

#[test]
fn a_strangers_triangle() {
    let (d, bin) = plain();
    let o = opened(d, &bin);
    assert_eq!((o.origin, &o.different[..]), (Origin::Elsewhere, &[][..]));
    let c = corners(&o);
    assert_eq!(c[2].position, [0.0, 2.0, 0.0]);
    // No directions: those of the triangle. The game's light falls on it.
    assert!(c.iter().all(|c| c.normal == Some([0.0, 0.0, 1.0]) && c.lit));
    assert_eq!(c[1].texcoord, Some([8.0, 8.0]));
    let size = o.size(Layer::Seen);
    assert_eq!((size.triangles, size.pictures, size.pixels), (1, 1, 64));
    assert_eq!(size.metres(), [1.0, 2.0, 0.0]);
    assert!(o.subject().is_none());
    assert_eq!(o.names().into_iter().collect::<Vec<_>>(), ["Sign", "sign"]);
}

#[test]
fn strips_fans_and_lists() {
    // Four corners of a square, as they lie in a strip, and as they lie in a fan.
    let strip = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0];
    let fan = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
    for (mode, places) in [(5, strip), (6, fan)] {
        let (mut d, _) = plain();
        d["materials"] = json!([{}]);
        d["meshes"][0]["primitives"] = json!([{"attributes": {"POSITION": 0}, "mode": mode}]);
        d["accessors"][0]["count"] = 4.into();
        let c = corners(&opened(d, &bytes(&[&places[..], &[0.0; 10]].concat())));
        assert_eq!(c.len(), 6);
        assert!(
            c.iter().all(|c| c.normal == Some([0.0, 0.0, 1.0])),
            "{mode}"
        );
    }
    // Points and lines are no surface.
    let (mut d, bin) = plain();
    let more = json!({"attributes": {"POSITION": 0}, "mode": 1});
    d["meshes"][0]["primitives"]
        .as_array_mut()
        .expect("a list")
        .push(more);
    assert_eq!(opened(d, &bin).different, ["Left out: points and lines."]);
}

/// Several kinds of numbers in one stretch, small whole ones, and a list with exceptions.
#[test]
fn numbers_as_others_write_them() {
    let (mut d, _) = plain();
    // For each corner: the place in three bytes, one that is nothing, and the colour in shares of 255.
    let corner = [[0, 0, 0], [10, 0, 0], [0, 20, 0]];
    let bin: Vec<u8> = corner
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 99, 255, 0, 0, 255])
        .collect();
    let more = [bin.clone(), vec![2, 0, 0, 0], vec![0, 40, 0]].concat();
    d["bufferViews"] = json!([
        {"buffer": 0, "byteLength": 24, "byteStride": 8},
        {"buffer": 0, "byteOffset": 24, "byteLength": 4}, {"buffer": 0, "byteOffset": 28, "byteLength": 3},
    ]);
    d["accessors"] = json!([
        {"bufferView": 0, "componentType": 5121, "count": 3, "type": "VEC3",
            "sparse": {"count": 1, "indices": {"bufferView": 1, "componentType": 5123}, "values": {"bufferView": 2}}},
        {"bufferView": 0, "byteOffset": 4, "componentType": 5121, "normalized": true, "count": 3, "type": "VEC4"},
    ]);
    d["materials"] = json!([{"extensions": {"KHR_materials_unlit": {}}}]);
    d["meshes"][0]["primitives"][0]["attributes"] = json!({"POSITION": 0, "COLOR_0": 1});
    d["nodes"][0]["scale"] = json!([0.1, 0.1, 0.1]);
    d["extensionsRequired"] = json!(["KHR_mesh_quantization", "KHR_materials_unlit"]);
    let o = opened(d, &more);
    assert_eq!(corners(&o)[2].position, [0.0, 40.0, 0.0]);
    assert_eq!(corners(&o)[0].color, Some(Rgb5::new(31, 0, 0)));
    let high = o.size(Layer::Seen).metres()[1];
    assert!((high - 4.0).abs() < 1e-5, "{high}");
}

#[test]
fn objects_in_objects_stretched_and_mirrored() {
    let (mut d, bin) = plain();
    d["scenes"] = json!([{"nodes": [1]}]);
    d["nodes"] = json!([
        {"name": "sign", "mesh": 0, "translation": [0, 1, 0]},
        {"name": "all", "children": [0, 2], "scale": [2, 2, 2], "rotation": [0, 1, 0, 1]},
        {"name": "other", "mesh": 0, "scale": [-1, 3, 1]},
    ]);
    let o = opened(d, &bin);
    let [plain, worked] = &o.document.nodes[..] else {
        panic!("{:?}", o.document.nodes);
    };
    // Turned and made larger alike: its shape stays as it is.
    assert_eq!(
        plain.transform.scale,
        [2.0; 3].map(|v: f32| plain.transform.scale[0] * v / 2.0)
    );
    assert!((plain.transform.scale[0] - 2.0).abs() < 1e-5);
    let top = apply(&plain.transform, [0.0, 2.0, 0.0]);
    assert!((top[1] - 6.0).abs() < 1e-5, "{top:?}");
    // Mirrored: worked in. Its front is where the corners go round, and the direction stands on it.
    assert_eq!(worked.transform, ModelTransform::default());
    let c = &o.document.models[worked.model.expect("a shape")].meshes[0].primitives[0].vertices;
    let at = |i: usize| c[i].position.map(f64::from);
    let to = |i: usize| std::array::from_fn(|k| at(i)[k] - at(0)[k]);
    let face = objects::cross(to(1), to(2));
    let normal = c[0].normal.expect("a direction").map(f64::from);
    assert!(objects::dot(face, normal) > 0.0);
    // It faced +Z, which is turned to +X.
    assert!((normal[0] - 1.0).abs() < 1e-5, "{normal:?}");
    let high = c.iter().map(|c| c.position[1]).fold(0.0, f32::max);
    assert!((high - 12.0).abs() < 1e-4, "{high}");
}

#[test]
fn materials_as_the_ds_has_them() {
    let (mut d, bin) = plain();
    d["materials"][0] = json!({
        "name": "glass", "doubleSided": true, "alphaMode": "BLEND", "normalTexture": {"index": 0},
        "pbrMetallicRoughness": {"baseColorFactor": [1, 0, 0, 0.5], "metallicFactor": 0.4,
            "baseColorTexture": {"index": 0, "extensions": {"KHR_texture_transform": {"offset": [0.5, 0], "scale": [2, 1]}}}},
    });
    d["samplers"] = json!([{"wrapS": 33648, "wrapT": 33071}]);
    let o = opened(d.clone(), &bin);
    let m = &o.document.models[0].materials[0];
    assert_eq!((m.alpha, m.render_back, m.diffuse.g), (16, true, 0));
    assert!(m.diffuse.r > 0 && m.light_mask != 0);
    let t = m.texture.as_ref().expect("a picture");
    assert!(t.repeat_s && t.flip_s && !t.repeat_t);
    assert_eq!(corners(&o)[1].texcoord, Some([20.0, 8.0]));
    let says = [
        "Pictures are drawn in whole pixels, as on the DS, without smoothing.",
        "Left out: bumps, shine.",
    ];
    assert_eq!(o.different, says);

    // Cut out: all or nothing, on a picture that is nowhere solid.
    let half: Vec<u8> = (0..64u8).flat_map(|i| [9, 9, 9, i * 4]).collect();
    let picture = png::write(8, 8, &half);
    let bin = [&bin[..60], &picture].concat();
    d["bufferViews"][1]["byteLength"] = picture.len().into();
    d["materials"][0]["alphaMode"] = "MASK".into();
    let o = opened(d.clone(), &bin);
    let alphas = o.document.models[0].textures[0]
        .rgba
        .iter()
        .skip(3)
        .step_by(4);
    assert_eq!(
        alphas.clone().filter(|a| **a == 255).count(),
        0,
        "half of 252 at most"
    );
    d["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([1, 1, 1, 1]);
    let o = opened(d, &bin);
    let alphas = o.document.models[0].textures[0]
        .rgba
        .iter()
        .skip(3)
        .step_by(4);
    assert_eq!(alphas.filter(|a| **a == 255).count(), 32);
}

#[test]
fn colours_at_the_corners_or_light() {
    let (mut d, _) = plain();
    d["materials"] = json!([{}]);
    d["meshes"][0]["primitives"][0]["attributes"] = json!({"POSITION": 0, "COLOR_0": 1});
    d["accessors"][1] = json!({"bufferView": 0, "byteOffset": 36, "componentType": 5126, "count": 3, "type": "VEC3"});
    d["bufferViews"][0]["byteLength"] = 72.into();
    let places = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0];
    // One colour for all is the material's.
    let o = opened(
        d.clone(),
        &bytes(&[places, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0]].concat()),
    );
    let m = &o.document.models[0].materials[0];
    assert!(corners(&o)[0].lit && m.diffuse.g == 0 && m.diffuse.r > 0);
    assert!(o.different.is_empty());
    // Several: they are shown, and there is no light.
    let o = opened(
        d,
        &bytes(&[places, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]].concat()),
    );
    let c = corners(&o);
    assert!(!c[0].lit && c[1].color == Some(Rgb5::new(0, 31, 0)));
    assert!(
        o.different[0].contains("one or the other"),
        "{:?}",
        o.different
    );
}

#[test]
fn whose_it_is_and_what_is_not_known() {
    let (mut d, bin) = plain();
    d["asset"] = json!({"copyright": "2026 Somebody", "extras": {"author": "Somebody", "license": "CC-BY-4.0"}});
    d["extensionsUsed"] = json!(["VENDOR_wind", "KHR_materials_clearcoat"]);
    d["animations"] = json!([{}]);
    let o = opened(d, &bin);
    assert_eq!(o.credits, ["Somebody", "CC-BY-4.0", "2026 Somebody"]);
    let says = [
        "It stands still here: movement is left out.",
        "It uses something that is not known here: VENDOR_wind.",
    ];
    assert_eq!(o.different, says);
}

#[test]
fn what_cannot_be_opened_is_said() {
    type Change = fn(&mut Value);
    let wrong: [(&str, Change); 13] = [
        ("packed (KHR_draco", |d| {
            d["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
        }),
        // Of its name only letters are repeated.
        ("needs VENDOR_31mb, which", |d| {
            d["extensionsRequired"] = json!(["VENDOR_\u{1b}[31mb"]);
        }),
        ("bones", |d| d["nodes"][0]["skin"] = 0.into()),
        ("inside of itself", |d| {
            d["nodes"] = json!([{"mesh": 0}, {"children": [2]}, {"children": [1]}]);
        }),
        ("in two others", |d| {
            d["nodes"] = json!([{"mesh": 0}, {"children": [0]}, {"children": [0]}]);
        }),
        ("nothing in it that can be seen", |d| {
            d["nodes"][0] = json!({"name": "a"});
        }),
        ("newer version", |d| {
            d["nodes"][0]["extras"] = json!({"tmds": {"role": "block", "version": 2}});
        }),
        ("cut off", |d| {
            d["accessors"][0]["count"] = 3000.into();
        }),
        ("4000000 triangles", |d| {
            d["accessors"][0]["count"] = 12_000_000.into();
        }),
        ("cut off", |d| {
            d["bufferViews"][0]["byteLength"] = u32::MAX.into();
        }),
        ("makes no sense", |d| {
            d["accessors"][0]["count"] = json!(-1);
        }),
        ("farther away", |d| {
            d["nodes"][0]["scale"] = json!([1e30, 1, 1]);
        }),
        ("other files", |d| {
            d["images"][0] = json!({"uri": "https://example.org/a.png"});
        }),
    ];
    for (says, change) in wrong {
        let (mut d, bin) = plain();
        change(&mut d);
        let said = refused(d, &bin);
        assert!(said.contains(says), "{says}: {said}");
        assert!(
            !said.contains('\u{1b}') && !said.contains("example"),
            "{said}"
        );
    }
    // The start of a PNG and nothing else.
    let (mut d, mut bin) = plain();
    bin.truncate(90);
    d["bufferViews"][1]["byteLength"] = 30.into();
    assert!(refused(d, &bin).contains("a picture in it is damaged"));
    let (d, bin) = plain();
    let whole = glb(d, &bin);
    for (bytes, says) in [
        (&b"{\"asset\": {}}"[..], "no .glb file"),
        (&whole[..whole.len() - 1], "cut off"),
        (
            &[&whole[..4], &1u32.to_le_bytes(), &whole[8..]].concat(),
            "version other",
        ),
    ] {
        let e = super::open(bytes, &Opening::default()).expect_err("refused");
        assert!(e.to_string().contains(says), "{e}");
    }
}

/// Little files that become large: each is refused before it does.
#[test]
fn small_files_do_not_become_large() {
    // A shape of 3000 corners that is there four thousand times.
    let (mut d, _) = plain();
    d["materials"] = json!([{}]);
    d["meshes"][0]["primitives"] = json!([{"attributes": {"POSITION": 0}}]);
    d["accessors"][0]["count"] = 3000.into();
    d["bufferViews"][0]["byteLength"] = 36000.into();
    let many: Vec<Value> = (0..4000).map(|_| json!({"mesh": 0})).collect();
    let all: Vec<usize> = (0..4000).collect();
    d["nodes"] = many.into();
    d["scenes"] = json!([{"nodes": all}]);
    let begun = std::time::Instant::now();
    let said = refused(d.clone(), &vec![0; 36000]);
    assert!(said.contains("4000000 triangles"), "{said}");
    d["nodes"] = (0..5000).map(|_| json!({"mesh": 0})).collect();
    d["scenes"] = json!([{"nodes": (0..5000).collect::<Vec<usize>>()}]);
    assert!(refused(d, &vec![0; 36000]).contains("more than 4096 objects"));

    // One large picture for four hundred shapes: it is unpacked once, and they have no room for all copies.
    let (mut d, bin) = plain();
    let picture = png::write(512, 512, &vec![200; 512 * 512 * 4]);
    let bin = [&bin[..60], &picture].concat();
    d["bufferViews"][1]["byteLength"] = picture.len().into();
    let shape = d["meshes"][0].clone();
    d["meshes"] = vec![shape; 400].into();
    d["nodes"] = (0..400).map(|i| json!({"mesh": i})).collect();
    d["scenes"] = json!([{"nodes": (0..400).collect::<Vec<usize>>()}]);
    assert!(refused(d, &bin).contains("too large together"));
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());

    let long = vec![b' '; MAX_FILE_AND_MORE];
    let e = super::open(&long, &Opening::default()).expect_err("too large");
    assert!(e.to_string().contains("64 MB"));
}

const MAX_FILE_AND_MORE: usize = file::MAX_FILE + 1;

/// Numbers that somebody has changed at random, in the description and in the bytes. Nothing may break, whatever comes out.
#[test]
fn changed_files_never_break_anything() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let (d, bin) = plain();
    let ours = crate::made_up_tests::a_file();
    let whole = [glb(d.clone(), &bin), ours.clone()];
    let mut good = 0;
    for w in &whole {
        for n in (0..w.len()).step_by(11) {
            assert!(super::open(&w[..n], &Opening::default()).is_err());
        }
        for _ in 0..3000 {
            let mut b = w.clone();
            for _ in 0..=next(3) {
                let at = next(b.len());
                b[at] = next(256) as u8;
            }
            good += usize::from(super::open(&b, &Opening::default()).is_ok());
        }
    }
    // The same with a description that can still be read: any value in it becomes another one.
    let odd = [
        json!(-1),
        json!(0),
        json!(1),
        json!(7),
        json!(1e300),
        json!(u64::MAX),
        json!("a"),
        json!([]),
        json!({}),
        Value::Null,
    ];
    for w in &whole {
        let long = u32::from_le_bytes(w[12..16].try_into().expect("four")) as usize;
        let d: Value = serde_json::from_slice(&w[20..20 + long]).expect("JSON");
        let mut paths = Vec::new();
        all_paths(&d, String::new(), &mut paths);
        for _ in 0..6000 {
            let mut d = d.clone();
            for _ in 0..=next(2) {
                let path = &paths[next(paths.len())];
                if let Some(v) = d.pointer_mut(path) {
                    *v = odd[next(odd.len())].clone();
                }
            }
            // Its bytes are behind the second header.
            let b = glb(d, &w[28 + long..]);
            good += usize::from(super::open(&b, &Opening::default()).is_ok());
        }
    }
    assert!(good > 1000, "most are only a little wrong: {good}");
}

fn all_paths(v: &Value, at: String, out: &mut Vec<String>) {
    match v {
        Value::Array(l) => l
            .iter()
            .enumerate()
            .for_each(|(i, v)| all_paths(v, format!("{at}/{i}"), out)),
        Value::Object(o) => o.iter().for_each(|(k, v)| {
            all_paths(
                v,
                format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")),
                out,
            )
        }),
        _ => {}
    }
    out.push(at);
}

/// Ours, as we have written it, comes back exactly; without the notes at its shapes, as Blender leaves it, by those at the materials.
#[test]
fn our_own_files_by_their_notes() {
    let ours = crate::made_up_tests::a_file();
    let o = super::open(&ours, &Opening::default()).expect("ours");
    assert_eq!((o.origin, o.has_light_in_it), (Origin::Ours, false));
    let strict = read(&ours, Reading::Ours).expect("ours");
    assert_eq!(o.document, strict);
    assert_eq!(o.credits.len(), 1);

    let blender = crate::made_up_tests::with_description(&ours, |d| {
        for m in d["meshes"].as_array_mut().into_iter().flatten() {
            for p in m["primitives"].as_array_mut().into_iter().flatten() {
                p.as_object_mut().expect("an object").remove("extras");
            }
        }
    });
    let o = super::open(&blender, &Opening::default()).expect("ours");
    assert_eq!((o.origin, o.has_light_in_it), (Origin::Changed, true));
    assert!(o.different[0].contains("worked out anew"));
    let pairs = o.document.models[0]
        .meshes
        .iter()
        .zip(&strict.models[0].meshes);
    for (i, (new, old)) in pairs.enumerate() {
        let (a, b) = (&new.primitives[0].vertices, &old.primitives[0].vertices);
        let m = &strict.models[0].materials[old.material];
        for (a, b) in a.iter().zip(b) {
            // What lay on another surface is still lifted off it, and what was seen from behind is turned round.
            if !m.depth_equal && m.render_front {
                assert_eq!((a.position, a.lit), (b.position, b.lit), "{i}");
                // Where the file has no direction, the triangle has one.
                assert!(b.normal.is_none() || a.normal == b.normal, "{i} {}", m.name);
                assert_eq!(a.color, b.color, "{i} {}", m.name);
            }
        }
        let n = &o.document.models[0].materials[new.material];
        assert_eq!(
            (n.diffuse, n.light_mask, n.alpha),
            (m.diffuse, m.light_mask, m.alpha)
        );
        assert!(n.render_front && !n.depth_equal);
    }
    let left = Opening {
        leaves_colours: true,
        ..Opening::default()
    };
    let o = super::open(&blender, &left).expect("ours");
    assert!(corners(&o).iter().all(|c| !c.lit && c.color.is_some()));
    assert!(o.has_light_in_it && o.different[0].contains("stays there"));
}
