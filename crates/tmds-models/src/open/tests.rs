//! Files that nobody of us has written, made up for each rule of `docs/studio/model-import.md`, and files that lie. Real ones out of Blender:
//! `tests/blender.rs`.

use serde_json::{Value, json};
use tmds_render::Rgb5;

use super::*;
use crate::{Thing, png};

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
    match super::open(&glb(d, bin), &Opening::default()) {
        Ok(o) => panic!("opened, with {} objects", o.document.nodes.len()),
        Err(e) => e.to_string(),
    }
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
    let wrong: [(&str, Change); 16] = [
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
        // Larger alike in all directions, so that it is not worked into the corners.
        ("farther away", |d| {
            d["nodes"][0]["scale"] = json!([1e30, 1e30, 1e30]);
        }),
        ("farther away", |d| {
            d["nodes"][0]["translation"] = json!([0, 1e300, 0]);
        }),
        ("farther away", |d| {
            d["nodes"][0]["translation"] = json!([0, 0, 1.1e6]);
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

    // Seventeen of them on one shape are more than the renderer takes.
    let (mut d, bin) = plain();
    let bin = [&bin[..60], &picture].concat();
    d["bufferViews"][1]["byteLength"] = picture.len().into();
    let piece = d["meshes"][0]["primitives"][0].clone();
    for key in ["materials", "textures", "images"] {
        d[key] = vec![d[key][0].clone(); 17].into();
    }
    for i in 0..17 {
        d["textures"][i]["source"] = i.into();
        d["materials"][i]["pbrMetallicRoughness"]["baseColorTexture"]["index"] = i.into();
    }
    let on = |n: usize| -> Value {
        let one = |i: usize| {
            let mut p = piece.clone();
            p["material"] = i.into();
            p
        };
        (0..n).map(one).collect()
    };
    d["meshes"][0]["primitives"] = on(17);
    assert!(refused(d.clone(), &bin).contains("too many pictures"));
    d["meshes"][0]["primitives"] = on(16);
    assert_eq!(opened(d, &bin).size(Layer::Seen).pictures, 1);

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
    // What can be opened can be compared, too, whatever is in it.
    let thing = a_thing();
    let in_light = |_: &str| Some(thing.clone());
    let is_good = |b: &[u8]| {
        let opened = super::open(b, &Opening::default());
        let told = opened.map(|o| (compare(&in_light, &o), o.size(Layer::Seen)));
        usize::from(told.is_ok())
    };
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
            good += is_good(&b);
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
            good += is_good(&b);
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

/// Our own file with forty thousand more objects that are hidden. Nobody counts those, so nothing may bring them back.
#[test]
fn hidden_objects_stay_away() {
    let ours = crate::made_up_tests::a_file();
    let begun = std::time::Instant::now();
    let forged = crate::made_up_tests::with_description(&ours, |d| {
        let mesh = d["nodes"].as_array().expect("nodes").iter();
        let mesh = mesh.filter_map(|n| n["mesh"].as_u64()).next();
        let hidden = json!({
            "name": "a", "mesh": mesh, "extensions": {"KHR_node_visibility": {"visible": false}},
        });
        let nodes = d["nodes"].as_array_mut().expect("nodes");
        let first = nodes.len();
        nodes.extend(vec![hidden; 40_000]);
        // Beside what was there, under one object, as we write it.
        let old = d["scenes"][0]["nodes"][0].clone();
        let mut all = vec![old];
        all.extend((first..first + 40_000).map(Value::from));
        let nodes = d["nodes"].as_array_mut().expect("nodes");
        nodes.push(json!({"name": "all", "children": all}));
        let root = nodes.len() - 1;
        d["scenes"][0]["nodes"] = json!([root]);
    });
    let o = super::open(&forged, &Opening::default()).expect("the rest of it");
    let strict = read(&ours, Reading::Ours).expect("ours");
    assert_eq!(o.document.nodes.len(), strict.nodes.len());
    assert!(o.different.iter().any(|d| d.contains("Hidden objects")));
    assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
}

/// Ninety thousand pieces without a surface, in a shape that four thousand stretched objects show: each is worked out by itself.
#[test]
fn empty_pieces_are_counted_too() {
    let (mut d, bin) = plain();
    let mut pieces = vec![d["meshes"][0]["primitives"][0].clone()];
    pieces.extend(vec![
        json!({"attributes": {"POSITION": 0}, "mode": 0});
        60_000
    ]);
    d["meshes"][0]["primitives"] = pieces.into();
    d["nodes"] = (0..4000)
        .map(|_| json!({"mesh": 0, "scale": [1, 2, 1]}))
        .collect();
    d["scenes"] = json!([{"nodes": (0..4000).collect::<Vec<usize>>()}]);
    let begun = std::time::Instant::now();
    let said = refused(d, &bin);
    assert!(said.contains("240004000 pieces"), "{said}");
    assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
}

fn a_thing() -> Thing {
    let race = tmds_render::presets::Preset::Race(RaceConfig::default());
    Thing::of_model("walls".into(), crate::made_up_tests::model(), race)
}

/// A thing of the game, made up, and its file as Blender leaves it, after a change to the description.
fn changed(change: impl FnOnce(&mut Value)) -> (Thing, Opened) {
    let file = changed_file(change);
    let o = super::open(&file, &Opening::default()).expect("a file");
    (a_thing(), o)
}

fn changed_file(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let thing = a_thing();
    let file = thing.write(crate::Light::Game, thing.first_look());
    crate::made_up_tests::with_description(&file.expect("saved").bytes, |d| {
        d["asset"]["generator"] = "another program".into();
        for m in d["meshes"].as_array_mut().into_iter().flatten() {
            for p in m["primitives"].as_array_mut().into_iter().flatten() {
                p.as_object_mut().expect("an object").remove("extras");
            }
        }
        change(d);
    })
}

fn told(thing: &Thing, o: &Opened) -> Vec<String> {
    let told = compare(&|_| Some(thing.clone()), o);
    assert!(!told.maybe_painted);
    told.different
}

/// The place of the first piece in the list of all with this material.
fn piece_of(d: &Value, material: &str) -> usize {
    let all = d["materials"].as_array().expect("materials");
    let i = all.iter().position(|m| m["name"] == material);
    let i = i.expect("the material");
    let pieces = d["meshes"][0]["primitives"].as_array().expect("pieces");
    let p = pieces.iter().position(|p| p["material"] == i);
    p.expect("a piece")
}

#[test]
fn whatever_is_different_is_said() {
    let (thing, o) = changed(|_| {});
    assert_eq!(
        told(&thing, &o),
        Vec::<String>::new(),
        "nobody has touched it"
    );

    // The corners of the lit wall have the colours of another one: somebody has painted them. That is dropped unless somebody says otherwise.
    let paint = |d: &mut Value| {
        let [lit, own] = ["lit", "own"].map(|m| piece_of(d, m));
        let of = d["meshes"][0]["primitives"][own]["attributes"]["COLOR_0"].clone();
        d["meshes"][0]["primitives"][lit]["attributes"]["COLOR_0"] = of;
    };
    let (thing, o) = changed(paint);
    assert_eq!(told(&thing, &o), ["Painted: lit."]);

    let (thing, o) = changed(|d| {
        let all = d["materials"].as_array_mut().expect("materials");
        let road = all.iter_mut().find(|m| m["name"] == "road");
        road.expect("the road")["pbrMetallicRoughness"]["baseColorFactor"] = json!([1, 0, 0, 1]);
    });
    let said = told(&thing, &o);
    assert_eq!(said, ["Another look: the material road."]);

    let (thing, o) = changed(|d| {
        let all = d["materials"].as_array_mut().expect("materials");
        let road = all.iter_mut().find(|m| m["name"] == "road");
        let picture = &mut road.expect("the road")["pbrMetallicRoughness"]["baseColorTexture"];
        picture["extensions"] = json!({"KHR_texture_transform": {"offset": [0.25, 0]}});
    });
    let said = told(&thing, &o);
    assert_eq!(said, ["The picture lies otherwise at 4 corners."]);
}

/// What somebody has painted is what they see, and all else is in the game's light.
#[test]
fn paint_is_seen_beside_fresh_light() {
    let thing = a_thing();
    let mut colours = None;
    let bytes = changed_file(|d| {
        let [lit, own] = ["lit", "own"].map(|m| piece_of(d, m));
        let of = d["meshes"][0]["primitives"][own]["attributes"]["COLOR_0"].clone();
        d["meshes"][0]["primitives"][lit]["attributes"]["COLOR_0"] = of.clone();
        colours = Some(of);
        // The road goes to a new material that is to be lit, as Blender makes them. It has the old light in its colours, and nobody has painted that.
        let road = piece_of(d, "road");
        let all = d["materials"].as_array_mut().expect("materials");
        all.push(json!({"name": "Lawn"}));
        let new = all.len() - 1;
        d["meshes"][0]["primitives"][road]["material"] = new.into();
    });
    let in_light = |_: &str| Some(thing.clone());
    let usual = Opening::default();
    let first = super::open(&bytes, &usual).expect("a file");
    let (o, told) = first.beside(&bytes, &usual, &in_light).expect("the same");
    assert_eq!(told.painted, ["lit"]);
    let said = "Painted: lit. It keeps your colours; the rest is in the game's light.";
    assert!(told.different.iter().any(|t| t == said), "{told:?}");
    let model = &o.document.models[0];
    for m in &model.meshes {
        let name = &model.materials[m.material].name;
        let corners = &m.primitives[0].vertices;
        match name.as_str() {
            "lit" => assert!(
                corners
                    .iter()
                    .all(|c| !c.lit && c.color == Some(Rgb5::new(31, 9, 2)))
            ),
            "road" | "fence" | "Lawn" => assert!(corners.iter().all(|c| c.lit), "{name}"),
            _ => {}
        }
    }
    // The whole model, for whoever wants that.
    let all = Opening {
        leaves_colours: true,
        ..Opening::default()
    };
    let (o, told) = first.beside(&bytes, &all, &in_light).expect("the same");
    assert!(corners(&o).iter().all(|c| !c.lit));
    assert!(
        told.different.iter().any(|t| t == "Painted: lit."),
        "{told:?}"
    );

    // A new material that is painted as well.
    let bytes = changed_file(|d| {
        let lit = piece_of(d, "lit");
        d["materials"]
            .as_array_mut()
            .expect("materials")
            .push(json!({"name": "Lawn"}));
        let new = d["materials"].as_array().expect("materials").len() - 1;
        let accessor = d["meshes"][0]["primitives"][lit]["attributes"]["COLOR_0"].clone();
        let i = accessor.as_u64().expect("a number") as usize;
        // No game's light is black here: the corners read nothing but zeros.
        let mut black = d["accessors"][i].clone();
        black
            .as_object_mut()
            .expect("an accessor")
            .remove("bufferView");
        d["accessors"]
            .as_array_mut()
            .expect("accessors")
            .push(black);
        let black = d["accessors"].as_array().expect("accessors").len() - 1;
        d["meshes"][0]["primitives"][lit]["attributes"]["COLOR_0"] = black.into();
        d["meshes"][0]["primitives"][lit]["material"] = new.into();
    });
    let first = super::open(&bytes, &usual).expect("a file");
    let (_, told) = first.beside(&bytes, &usual, &in_light).expect("the same");
    assert_eq!(told.painted, ["Lawn"], "{told:?}");
}

/// Blender begins with a cube, and whoever imports a block often leaves it there.
#[test]
fn a_new_object_is_named() {
    let add = |d: &mut Value, names: &[&str]| {
        let mut cube = d["meshes"][0].clone();
        cube["name"] = "Cube".into();
        let of = d["meshes"].as_array_mut().expect("meshes");
        of.push(cube);
        let mesh = of.len() - 1;
        let nodes = d["nodes"].as_array_mut().expect("nodes");
        let first = nodes.len();
        nodes.extend(names.iter().map(|n| json!({"name": n, "mesh": mesh})));
        let all: Vec<usize> = (first..nodes.len()).collect();
        let roots = d["scenes"][0]["nodes"].as_array_mut().expect("roots");
        roots.extend(all.into_iter().map(Value::from));
    };
    let (thing, o) = changed(|d| add(d, &["Cube"]));
    assert_eq!(told(&thing, &o)[0], "New object: Cube.");
    // Not a hundred names.
    let many = ["A", "B", "C", "D", "E", "F", "G"];
    let (thing, o) = changed(|d| add(d, &many));
    assert_eq!(told(&thing, &o)[0], "New object: A, B, C, D, E and 2 more.");
}

/// A second look at a file needs none of its pictures: here they are gone.
#[test]
fn pictures_are_unpacked_once() {
    let (d, mut bin) = plain();
    let o = opened(d.clone(), &bin);
    bin[60..].fill(0);
    assert!(refused(d.clone(), &bin).contains("a picture"));
    let slot = tmds_render::presets::SlotColors {
        diffuse: Rgb5::new(3, 2, 1),
        ..RaceConfig::default().track_slot
    };
    let how = Opening {
        slot,
        ..Opening::default()
    };
    let again = o.again(&glb(d, &bin), &how).expect("the same");
    let [a, b] = [&o, &again].map(|o| &o.document.models[0]);
    assert_eq!(a.textures, b.textures);
    assert_eq!(b.materials[0].diffuse, slot.diffuse);
}

/// A square is one polygon there, and nobody can see that in a file.
#[test]
fn how_much_of_a_ds_it_takes() {
    assert!(on_a_ds(260).starts_with("At most 13 % of the 2048 triangles or squares"));
    assert!(on_a_ds(2048).starts_with("At most 100 %"));
    assert!(on_a_ds(4096).starts_with("Perhaps more than"));
    let more = on_a_ds(4097);
    assert!(more.starts_with("More than") && more.contains("largest model has 2714"));
    assert!(!more.contains("too much"));
}

/// One material with a name of 3 MB on twelve thousand pieces: nobody may copy it for each.
#[test]
fn a_huge_name_is_cut_and_not_copied() {
    let begun = std::time::Instant::now();
    for has_notes in [true, false] {
        let ours = crate::made_up_tests::a_file();
        let forged = crate::made_up_tests::with_description(&ours, |d| {
            if !has_notes {
                d["asset"]["generator"] = "another program".into();
            }
            let pieces = d["meshes"][0]["primitives"].as_array_mut().expect("pieces");
            let one = pieces[0].clone();
            let material = one["material"].as_u64().expect("a number") as usize;
            pieces.extend(vec![one; 3000]);
            d["materials"][material]["name"] = "n".repeat(3 << 20).into();
        });
        let o = super::open(&forged, &Opening::default()).expect("a file");
        assert_eq!(o.origin, Origin::Changed, "it is not as we write it");
        let models = o.document.models.iter();
        let longest = models
            .flat_map(|m| &m.materials)
            .map(|m| m.name.len())
            .max();
        assert_eq!(longest, Some(100));
    }
    // Copied for each, they would be 18 GB.
    assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
}

/// Faces that get another material of the same thing: a very common change.
#[test]
fn faces_with_another_material_are_counted() {
    let (thing, o) = changed(|d| {
        let road = piece_of(d, "road");
        let all = d["materials"].as_array().expect("materials");
        let twice = all.iter().position(|m| m["name"] == "both");
        d["meshes"][0]["primitives"][road]["material"] = twice.expect("it").into();
    });
    let said = told(&thing, &o);
    assert!(
        said.contains(&"2 triangles have another material.".to_owned()),
        "{said:?}"
    );
    assert!(!said.iter().any(|t| t.contains("Painted")), "{said:?}");
}

/// Cut out or not, and smooth or flat.
#[test]
fn cut_out_and_shading_are_compared() {
    let (thing, o) = changed(|d| {
        let all = d["materials"].as_array_mut().expect("materials");
        let fence = all.iter_mut().find(|m| m["name"] == "fence").expect("it");
        assert_eq!(fence["alphaMode"], "MASK");
        fence["alphaMode"] = "OPAQUE".into();
    });
    assert_eq!(told(&thing, &o), ["Another look: the material fence."]);
    let (thing, o) = changed(|d| {
        // Its corners look along the wall now: the places are read as directions.
        let road = piece_of(d, "road");
        let a = &mut d["meshes"][0]["primitives"][road]["attributes"];
        a["NORMAL"] = a["POSITION"].clone();
    });
    let said = told(&thing, &o);
    assert!(
        said.iter()
            .any(|t| t.contains("Smoother or flatter at 4 corners")),
        "{said:?}"
    );
}

/// Blender keeps one of two triangles with the same corners. Nobody has changed anything then; but somebody has if one is gone from where nothing else is.
#[test]
fn triangles_that_lay_on_others_are_not_missed() {
    let mut model = crate::made_up_tests::model();
    let twice = model.meshes[0].clone();
    model.meshes.push(twice);
    let race = tmds_render::presets::Preset::Race(RaceConfig::default());
    let thing = Thing::of_model("walls".into(), model, race);
    let file = |gone: &[usize]| {
        let file = thing.write(crate::Light::Game, thing.first_look());
        let file = crate::made_up_tests::with_description(&file.expect("saved").bytes, |d| {
            d["asset"]["generator"] = "another program".into();
            let pieces = d["meshes"][0]["primitives"].as_array_mut().expect("pieces");
            gone.iter().for_each(|k| {
                pieces.remove(*k);
            });
        });
        super::open(&file, &Opening::default()).expect("a file")
    };
    let last = file(&[]).document.models[0].meshes.len() - 1;
    assert_eq!(told(&thing, &file(&[])), Vec::<String>::new());
    assert_eq!(told(&thing, &file(&[last])), Vec::<String>::new());
    let both = told(&thing, &file(&[last, 0]));
    assert!(both[0].starts_with("It has "), "{both:?}");
}

/// Beside the model stands what a block in the real game has room for.
#[test]
fn the_real_game_has_less_room() {
    let (thing, o) = changed(|_| {});
    let said = in_the_real_game(&o, Some(&thing));
    // Ten walls that can be seen. In the original nearly all are two triangles, which could be one square.
    assert!(
        said[2].starts_with("This one has about 10; the game's own has 19"),
        "{said:?}"
    );
    assert!(
        said[2].contains("no model of its own for the distance"),
        "{said:?}"
    );
    assert_eq!(
        said[3],
        "Its pictures are the game's, and cost nothing there."
    );
    assert_eq!(said.len(), 4, "{said:?}");
    // Without the game nobody can say whose its pictures are.
    assert_eq!(in_the_real_game(&o, None).len(), 3);
    let (d, bin) = plain();
    let said = in_the_real_game(&opened(d, &bin), None);
    assert!(
        said[3].starts_with("1 picture is new: 8 x 8 in 32 colours."),
        "{said:?}"
    );

    let (_, o) = changed(|d| {
        let road = piece_of(d, "road");
        let all = d["materials"].as_array_mut().expect("materials");
        all.push(
            json!({"name": "Lawn", "pbrMetallicRoughness": {"baseColorFactor": [0, 1, 0, 1]}}),
        );
        let new = all.len() - 1;
        d["meshes"][0]["primitives"][road]["material"] = new.into();
    });
    let said = in_the_real_game(&o, None);
    assert!(
        said.iter()
            .any(|t| t.contains("that of Lawn has to be in a picture")),
        "{said:?}"
    );
}

// --- for the DS -------------------------------------------------------------------------------------------------

/// Squares of 1 m side by side, each in two triangles, on a picture of 8 x 8 in 64 colours, in pieces of a list of corners that a test can change.
fn squares(corners: &[[f32; 3]], on: &[[f32; 2]], list: &[u32]) -> (Value, Vec<u8>) {
    let (mut d, old) = plain();
    let picture = &old[60..];
    let mut bin = bytes(corners.as_flattened());
    bin.extend(bytes(on.as_flattened()));
    let at = bin.len();
    bin.extend(list.iter().flat_map(|i| i.to_le_bytes()));
    let end = bin.len();
    bin.extend(picture);
    d["accessors"] = json!([
        {"bufferView": 0, "componentType": 5126, "count": corners.len(), "type": "VEC3"},
        {"bufferView": 0, "byteOffset": 12 * corners.len(), "componentType": 5126, "count": on.len(), "type": "VEC2"},
        {"bufferView": 2, "componentType": 5125, "count": list.len(), "type": "SCALAR"},
    ]);
    d["bufferViews"] = json!([{"buffer": 0, "byteLength": at}, {"buffer": 0, "byteOffset": end, "byteLength": picture.len()},
        {"buffer": 0, "byteOffset": at, "byteLength": end - at}]);
    d["meshes"][0]["primitives"][0]["indices"] = 2.into();
    (d, bin)
}

fn for_ds(o: &Opened, known: &ds::Known, own: OwnPictures) -> DsLook {
    ds::made(o, &ModelTransform::default(), known, own).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn two_triangles_are_one_square() {
    let corners = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let on = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let count = |corners: &[[f32; 3]; 4], on: &[[f32; 2]; 4], list: &[u32]| {
        let (d, bin) = squares(corners, on, list);
        let o = opened(d, &bin);
        let near = for_ds(&o, &ds::Known::default(), OwnPictures::default()).near;
        assert_eq!(near.polygons(), ds::polygons(&o, Layer::Seen));
        near
    };
    let whole = count(&corners, &on, &[0, 1, 2, 0, 2, 3]);
    let [square] = &whole.materials[0].polygons[..] else {
        panic!("{whole:?}");
    };
    // All four, the way they go round, and what belongs to them.
    let places: Vec<[i32; 3]> = square.iter().map(|c| c.at).collect();
    let first = places.iter().position(|p| *p == [0; 3]).expect("the first");
    let round: Vec<[i32; 3]> = (0..4).map(|k| places[(first + k) % 4]).collect();
    assert_eq!(
        round,
        [[0, 0, 0], [4096, 0, 0], [4096, 4096, 0], [0, 4096, 0]]
    );
    assert!(
        square
            .iter()
            .all(|c| c.light == DsLight::Normal([0, 0, 511]))
    );
    assert_eq!(square[first].on, [0, 8 * 16]);
    // Whichever way round a triangle begins.
    assert_eq!(count(&corners, &on, &[2, 0, 1, 3, 0, 2]).polygons(), 1);

    // Not where one is turned away, where a corner is folded in, where the picture is folded, or where one triangle lies over the other.
    let mut bent = corners;
    bent[3][2] = 0.1;
    assert_eq!(count(&bent, &on, &[0, 1, 2, 0, 2, 3]).polygons(), 2);
    let mut hollow = corners;
    hollow[1] = [0.4, 0.6, 0.0];
    assert_eq!(count(&hollow, &on, &[0, 1, 2, 0, 2, 3]).polygons(), 2);
    // Stretched is well.
    let mut stretched = on;
    stretched[3] = [0.0, 0.5];
    let one = count(&corners, &stretched, &[0, 1, 2, 0, 2, 3]);
    assert_eq!(one.polygons(), 1);
    let mut folded = on;
    folded[3] = on[1];
    assert_eq!(count(&corners, &folded, &[0, 1, 2, 0, 2, 3]).polygons(), 2);
    assert_eq!(count(&corners, &on, &[0, 1, 2, 0, 3, 2]).polygons(), 2);
}

/// Pictures and colours, as the DS can have them.
#[test]
fn pictures_for_the_ds() {
    let own = |o: &Opened, known: &ds::Known, own| -> (DsLook, DsPicture) {
        let l = for_ds(o, known, own);
        let p = l.near.pictures.first().cloned().expect("a picture");
        (l, p)
    };
    let few = |colours, longest_side| OwnPictures {
        longest_side,
        colours,
    };
    let (d, bin) = plain();
    let o = opened(d.clone(), &bin);
    // The picture has 32 colours to the DS.
    let (l, p) = own(&o, &ds::Known::default(), few(256, 64));
    let DsPicture::Own {
        name,
        size,
        colours,
        has_holes,
        texels,
    } = &p
    else {
        panic!("{p:?}");
    };
    assert_eq!(
        (*size, colours.len(), *has_holes, texels.len()),
        ([8, 8], 32, false, 64)
    );
    let shown: Vec<[u8; 3]> = texels
        .iter()
        .map(|t| colours[usize::from(*t)].to_array())
        .collect();
    let was = o.document.models[0].textures[0].rgba.as_chunks::<4>().0;
    let was: Vec<[u8; 3]> = was
        .iter()
        .map(|c| [c[0] >> 3, c[1] >> 3, c[2] >> 3])
        .collect();
    assert_eq!(shown, was, "enough colours: each is there");
    assert!(name.starts_with("own_") && name.len() <= 16, "{name}");
    assert_eq!(l.said, ["It has no simple model for the distance."]);
    assert_eq!(l.near.materials[0].name, "own_paint");
    let (l, p) = own(&o, &ds::Known::default(), few(16, 64));
    let DsPicture::Own {
        colours, texels, ..
    } = &p
    else {
        panic!("{p:?}");
    };
    assert!(colours.len() == 16 && texels.iter().all(|t| *t < 16));
    for (t, was) in texels.iter().zip(&was) {
        let c = colours[usize::from(*t)].to_array();
        assert!(
            (0..3).all(|k| c[k].abs_diff(was[k]) <= 1),
            "{c:?} for {was:?}"
        );
    }
    assert!(
        l.said[0].starts_with("These pictures have fewer colours there: dots"),
        "{:?}",
        l.said
    );

    // The same as one of the game's: that one, whatever it is called here.
    let mut theirs = o.document.models[0].textures[0].clone();
    theirs.name = "Lawn".into();
    let known = ds::Known {
        materials: ["paint".to_owned()].into(),
        pictures: vec![theirs],
        ..ds::Known::default()
    };
    let (l, p) = own(&o, &known, few(16, 64));
    let game = DsPicture::Game {
        name: "Lawn".into(),
        size: [8, 8],
    };
    assert_eq!(p, game);
    let m = &l.near.materials[0];
    assert!(m.is_the_games && m.name == "paint", "{m:?}");
    // With a colour over it, it is another one: the game would throw the colour away.
    let mut red = d.clone();
    red["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([1, 0, 0, 1]);
    let (l, p) = own(&opened(red, &bin), &known, few(256, 64));
    let DsPicture::Own { colours, .. } = &p else {
        panic!("{p:?}");
    };
    assert!(colours.iter().all(|c| (c.g, c.b) == (0, 0)), "{colours:?}");
    assert!(
        l.said[0].contains("are in pictures now: paint"),
        "{:?}",
        l.said
    );

    // A colour without a picture gets a small one, so that light can still fall on it.
    let mut green = d.clone();
    green["materials"] = json!([{"name": "Lawn, new and long", "pbrMetallicRoughness": {"baseColorFactor": [0, 1, 0, 1]}}]);
    let (l, p) = own(&opened(green, &bin), &known, few(16, 64));
    let DsPicture::Own { colours, size, .. } = &p else {
        panic!("{p:?}");
    };
    assert_eq!((&colours[..], *size), (&[Rgb5::new(0, 31, 0)][..], [8, 8]));
    let m = &l.near.materials[0];
    assert_eq!(m.name, "own_Lawnnewandlo");
    assert!(matches!(m.polygons[0][0].light, DsLight::Normal(_)));

    // Smaller, and the places on it with it. Holes are one of the colours.
    let mut large = Vec::new();
    for i in 0..256 * 128u32 {
        large.extend([(i % 256) as u8, 0, 0, if i % 256 < 128 { 0 } else { 255 }]);
    }
    let picture = png::write(256, 128, &large);
    let mut d = d;
    let mut bin = bin[..60].to_vec();
    bin.extend(&picture);
    d["bufferViews"][1]["byteLength"] = picture.len().into();
    d["materials"][0]["alphaMode"] = "MASK".into();
    let o = opened(d, &bin);
    let (l, p) = own(&o, &known, few(16, 64));
    let DsPicture::Own {
        colours,
        size,
        has_holes,
        texels,
        ..
    } = &p
    else {
        panic!("{p:?}");
    };
    assert_eq!((*size, *has_holes, colours.len()), ([64, 32], true, 16));
    assert!((0..32).all(|y| texels[y * 64..][..32].iter().all(|t| *t == 0)));
    assert!((0..32).all(|y| texels[y * 64 + 32..][..32].iter().all(|t| *t > 0)));
    let farthest = l.near.materials[0].polygons[0]
        .iter()
        .map(|c| c.on[0])
        .max();
    assert_eq!(farthest, Some(64 * 16));
    assert!(
        l.said[0].starts_with("These pictures are smaller there: dots"),
        "{:?}",
        l.said
    );
}

/// 170,000 triangles that all share one edge, every other one the other way round, and all on the same side of it, so no two are a square: each was compared with
/// all others.
#[test]
fn many_triangles_on_one_edge_are_counted_at_once() {
    let many = 85_000u32;
    let mut corners = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    let mut list = Vec::new();
    for i in 0..2 * many {
        let far = i as f32 / many as f32;
        corners.push([far, 1.0 + far, 0.0]);
        let on_edge = if i < many { [0, 1] } else { [1, 0] };
        list.extend([on_edge[0], on_edge[1], i + 2]);
    }
    let (mut d, bin) = squares(&corners, &vec![[0.0, 0.0]; corners.len()], &list);
    // Without light. Else the two sides of the edge have two directions, and are two edges.
    d["materials"][0]["extensions"]["KHR_materials_unlit"] = json!({});
    let o = opened(d, &bin);
    let begun = std::time::Instant::now();
    assert_eq!(ds::polygons(&o, Layer::Seen), 2 * many as usize);
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

/// What cannot be is refused, or done as well as can be, and said.
#[test]
fn what_the_ds_cannot_have() {
    let none = ds::Known::default();
    // A model has one byte for how many materials it has. Their names begin alike.
    for (many, is_ok) in [(255usize, true), (256, false), (3_000, false)] {
        let (mut d, bin) = plain();
        let material = |i: usize| {
            json!({"name": format!("the same beginning {i}"), "alphaMode": "BLEND",
            "pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1]}, "doubleSided": i.is_multiple_of(2)})
        };
        d["materials"] = (0..many).map(material).collect();
        let piece = d["meshes"][0]["primitives"][0].clone();
        let pieces = (0..many).map(|i| {
            let mut p = piece.clone();
            p["material"] = i.into();
            p
        });
        d["meshes"][0]["primitives"] = pieces.collect();
        let o = opened(d, &bin);
        let begun = std::time::Instant::now();
        let got = ds::made(
            &o,
            &ModelTransform::default(),
            &none,
            OwnPictures::default(),
        );
        assert!(
            begun.elapsed().as_secs() < 5,
            "{many}: {:?}",
            begun.elapsed()
        );
        match got {
            Ok(l) => {
                assert!(is_ok, "{many}");
                let names: BTreeSet<&str> =
                    l.near.materials.iter().map(|m| m.name.as_str()).collect();
                assert_eq!(names.len(), many);
                assert!(names.iter().all(|n| n.len() <= 16));
            }
            Err(e) => assert!(
                !is_ok && e.contains("more than 255 materials"),
                "{many}: {e}"
            ),
        }
    }

    // Half transparent, and too large: both are said. And nobody gets more colours than a picture can count.
    let mut large = Vec::new();
    for i in 0..256 * 128u32 {
        large.extend([(i % 256) as u8, (i / 256) as u8, (i % 7 * 36) as u8, 100]);
    }
    let picture = png::write(256, 128, &large);
    let (mut d, bin) = plain();
    let mut bin = bin[..60].to_vec();
    bin.extend(&picture);
    d["bufferViews"][1]["byteLength"] = picture.len().into();
    d["materials"][0]["alphaMode"] = "BLEND".into();
    let l = for_ds(&opened(d.clone(), &bin), &none, OwnPictures::default());
    for says in [
        "These pictures are smaller there: dots",
        "These pictures are half transparent in places",
    ] {
        assert!(
            l.said.iter().any(|t| t.starts_with(says)),
            "{says}: {:?}",
            l.said
        );
    }
    for i in 0..large.len() / 4 {
        large[4 * i + 3] = 255;
    }
    let picture = png::write(256, 128, &large);
    bin.truncate(60);
    bin.extend(&picture);
    d["bufferViews"][1]["byteLength"] = picture.len().into();
    let own = OwnPictures {
        longest_side: 256,
        colours: 5_000,
    };
    let l = for_ds(&opened(d, &bin), &none, own);
    let Some(DsPicture::Own {
        colours, texels, ..
    }) = l.near.pictures.first()
    else {
        panic!("{l:?}");
    };
    assert!(
        colours.len() <= 256 && colours.len() > 200,
        "{}",
        colours.len()
    );
    assert!(texels.iter().all(|t| usize::from(*t) < colours.len()));
}

/// Many objects become few models with one piece for each material, and stand where they were.
#[test]
fn a_blocks_objects_are_joined() {
    let (mut d, bin) = plain();
    for i in 0..500 {
        let node = json!({"name": format!("part {i}"), "mesh": 0, "translation": [i, 0, 0], "scale": [2, 1, 1]});
        d["nodes"].as_array_mut().expect("nodes").push(node);
    }
    d["scenes"][0]["nodes"] = (0..=500).collect();
    let o = opened(d, &bin);
    assert_eq!(o.document.nodes.len(), 501);
    let joined = in_place::joined(&o.document, &ModelTransform::default());
    let [model] = &joined[..] else {
        panic!("{} models", joined.len());
    };
    assert_eq!(
        (
            model.meshes.len(),
            model.materials.len(),
            model.textures.len()
        ),
        (1, 1, 1)
    );
    let corners = &model.meshes[0].primitives[0].vertices;
    assert_eq!(corners.len(), 3 * 501);
    // The last triangle is the last object's, twice as wide.
    assert_eq!(corners[3 * 500 + 1].position, [499.0 + 2.0, 0.0, 0.0]);
    assert_eq!(corners[3 * 500 + 1].texcoord, Some([8.0, 8.0]));
}

// --- as a file of the game ---------------------------------------------------------------------------------------

/// Squares in a row on two materials: one with one of the game's pictures, and one with a picture in so many colours.
fn two_materials(colours: usize, holes: bool) -> DsModel {
    let square = |x: i32| -> Vec<DsCorner> {
        let at = [[x, 0], [x + 4096, 0], [x + 4096, 4096], [x, 4096]];
        let corner = |[x, y]: [i32; 2]| DsCorner {
            at: [x, y, 0],
            light: DsLight::Normal([0, 0, 511]),
            mirror: None,
            on: [x / 32, y / 32],
        };
        at.into_iter().map(corner).collect()
    };
    let material = |name: &str, picture| DsMaterial {
        name: name.into(),
        is_the_games: name == "m0",
        polygon_attr: 0x001F_0081,
        picture: Some(picture),
        reflects: false,
        wrap: [Wrap::Again, Wrap::Mirrored],
        polygons: (0..5).map(|i| square(4096 * i)).collect(),
    };
    DsModel {
        materials: vec![material("own_first", 1), material("m0", 0)],
        pictures: vec![
            DsPicture::Game {
                name: "t0".into(),
                size: [8, 8],
            },
            DsPicture::Own {
                name: "own_12345678".into(),
                size: [16, 8],
                colours: (0..colours)
                    .map(|i| Rgb5::new(i as u8 % 32, i as u8 / 32, 7))
                    .collect(),
                has_holes: holes,
                texels: (0..128).map(|i| (i % colours) as u8).collect(),
            },
        ],
    }
}

/// What the game would make of our file: its own picture is the one that the environment has loaded, and the new one is ours to the pixel.
#[test]
fn a_file_of_the_game_with_a_picture_of_ones_own() {
    use tmds_core::nsbmd::Nsbmd;
    use tmds_core::nsbmd::bind::{FileId, LoadedModel, resolve_textures};

    let batch = crate::synth::Spec::new(1).with_tex0().build();
    let batch = Nsbmd::parse(&batch).expect("the environment's");
    let block = Nsbmd::parse(&crate::synth::Spec::new(1).build()).expect("the game's block");
    for (colours, holes, bits) in [
        (3, true, 2),
        (4, false, 2),
        (5, false, 4),
        (16, true, 4),
        (17, false, 8),
        (128, true, 8),
    ] {
        let model = two_materials(colours, holes);
        let l = write(&model, std::slice::from_ref(&block)).expect("written");
        assert!(l == write(&model, std::slice::from_ref(&block)).expect("written"));
        // Ten squares in two strips of twelve corners.
        assert_eq!(
            (l.polygons, l.corners, l.picture_bytes),
            (10, 24, 16 * 8 * bits / 8)
        );
        let f = Nsbmd::parse(&l.bytes).expect("a file");
        assert!(f.accounting().is_complete(), "{:?}", f.accounting().issues);
        let environment = [LoadedModel {
            name: "tracks/sta/texturebatch",
            file: &batch,
        }];
        let me = LoadedModel {
            name: "tracks/sta/mine",
            file: &f,
        };
        let r = resolve_textures(me, &environment).expect("bound");
        let of = |m: usize| r.material_texture(m).expect("a picture");
        assert_eq!(
            (of(0).file, of(0).name.to_text()),
            (FileId::Model, "own_12345678".into())
        );
        assert_eq!(
            (of(1).file, of(1).name.to_text()),
            (FileId::Loaded(0), "t0".into())
        );
        let shown = r
            .decode_material(&environment, &f, 0)
            .expect("read")
            .expect("a picture");
        assert_eq!(
            (shown.width, shown.height, shown.missing_palette_texels),
            (16, 8, 0)
        );
        let DsPicture::Own {
            colours, texels, ..
        } = &model.pictures[1]
        else {
            panic!("ours");
        };
        for (is, which) in shown.texels.iter().zip(texels) {
            if holes && *which == 0 {
                assert_eq!(is.alpha, 0);
            } else {
                assert_eq!(
                    (is.rgb, is.alpha),
                    (colours[usize::from(*which)].to_gx(), 31)
                );
            }
        }
        let m = f.model().expect("a model");
        let [new, old] = &m.materials.materials[..] else {
            panic!("two");
        };
        // Again across, and mirrored down.
        assert_eq!(new.tex_image_param, 0x000B_0000);
        assert_eq!((new.orig_width, new.orig_height), (16, 8));
        // The game's keeps what only the game knows.
        let theirs = &block.model().expect("a model").materials.materials[0];
        assert_eq!(
            (old.dif_amb, old.spe_emi, old.poly_attr),
            (theirs.dif_amb, theirs.spe_emi, theirs.poly_attr)
        );
        // 5 m wide: more than 16 bits hold in steps of 1/4096 m.
        assert_eq!(
            (m.info.pos_scale, m.info.num_vertex, m.info.num_quad),
            (0x1000, 24, 10)
        );
    }
}

/// The game goes by a picture's name, has places for so many, and says nothing if one does not fit.
#[test]
fn pictures_of_several_blocks_are_counted_together() {
    use together::{NotTogether, Pictures, beside};
    let look = |model: &DsModel, far| BlockLook {
        raised: false,
        far,
        bytes: write(model, &[]).expect("written").bytes.into(),
        writer: LOOK_WRITER,
        said: Vec::new(),
        has_the_games_lamps: false,
        polygons: 1,
        corners: 4,
    };
    let named = |name: &str, colours| {
        let mut model = two_materials(colours, false);
        let DsPicture::Own { name: own, .. } = &mut model.pictures[1] else {
            panic!("ours");
        };
        *own = name.into();
        model
    };
    let games = BTreeSet::from(["t0".to_owned()]);
    let count = |blocks: &[&[BlockLook]]| beside(Environment::Stadium, blocks, &games);
    // Near and in the distance, and in another block as well: once. 16 x 8 in 16 colours, and in 4.
    let one = two_materials(16, false);
    let one = [look(&one, false), look(&one, true)];
    let two = [look(&named("own_other", 4), false)];
    let sum = |count, bytes, colours| Pictures {
        count,
        bytes,
        colours,
    };
    assert_eq!(count(&[]), Ok(sum(0, 0, 0)));
    assert_eq!(count(&[&one, &one, &[]]), Ok(sum(1, 64, 32)));
    assert_eq!(count(&[&one, &two]), Ok(sum(2, 96, 48)));
    // One name for two pictures: other pixels, and also if only a colour is another one.
    let mut painted = two_materials(16, false);
    let DsPicture::Own { colours, .. } = &mut painted.pictures[1] else {
        panic!("ours");
    };
    colours[3] = Rgb5::new(1, 2, 3);
    for other in [named("own_12345678", 4), painted] {
        let no = NotTogether::OneName {
            picture: "own_12345678".into(),
            blocks: [0, 2],
        };
        assert_eq!(count(&[&one, &two, &[look(&other, false)]]), Err(no));
    }
    // As many as there are places, and one more.
    let many = |n: usize| -> Vec<Vec<BlockLook>> {
        let one = |i| vec![look(&named(&format!("own_{i}"), 4), false)];
        (0..n).map(one).collect()
    };
    let all = |looks: &[Vec<BlockLook>], e| {
        beside(
            e,
            &looks.iter().map(Vec::as_slice).collect::<Vec<_>>(),
            &games,
        )
    };
    for e in Environment::ALL {
        let left = Pictures::left(e).count;
        assert!(all(&many(left), e).is_ok(), "{e:?}");
        let no = Err(NotTogether::TooMany(sum(
            left + 1,
            32 * (left + 1),
            16 * (left + 1),
        )));
        assert_eq!(all(&many(left + 1), e), no);
    }
    // Large ones, 64 x 64 in 16 colours: 16 of them in the Stadium (real-ds.md 3.2).
    let large = |n: usize| -> Vec<Vec<BlockLook>> {
        let one = |i| {
            let mut model = named(&format!("own_{i}"), 16);
            let DsPicture::Own { size, texels, .. } = &mut model.pictures[1] else {
                panic!("ours");
            };
            *size = [64, 64];
            *texels = (0..64 * 64).map(|k| (k % 16) as u8).collect();
            vec![look(&model, false)]
        };
        (0..n).map(one).collect()
    };
    let e = Environment::Stadium;
    assert_eq!(all(&large(16), e), Ok(sum(16, 32_768, 512)));
    assert!(matches!(all(&large(17), e), Err(NotTogether::TooMany(_))));
}

/// **If this fails, the writer makes something else of the same input. Then [`LOOK_WRITER`] has to go up, and these numbers change with it.**
#[test]
fn the_same_bytes_for_ever() {
    let block =
        tmds_core::nsbmd::Nsbmd::parse(&crate::synth::Spec::new(1).build()).expect("a block");
    let own = write(&two_materials(16, true), std::slice::from_ref(&block)).expect("written");
    // All the way from a stranger's file: squares, colours, a picture made smaller.
    let mut large = Vec::new();
    for i in 0..128 * 128u32 {
        large.extend([
            (i * 7 % 256) as u8,
            (i / 128 * 2) as u8,
            (i % 128) as u8,
            if i % 5 == 0 { 0 } else { 255 },
        ]);
    }
    let corners: Vec<[f32; 3]> = (0..25)
        .map(|i| {
            [
                (i % 5) as f32 * 1.3,
                ((i * i) % 7) as f32 * 0.01,
                (i / 5) as f32 * -1.7,
            ]
        })
        .collect();
    let on: Vec<[f32; 2]> = corners.iter().map(|c| [c[0] / 3.0, c[2] / 2.0]).collect();
    let list: Vec<u32> = (0..4)
        .flat_map(|z| {
            (0..4).flat_map(move |x| {
                let i = z * 5 + x;
                [i, i + 1, i + 6, i, i + 6, i + 5]
            })
        })
        .collect();
    let (mut d, mut bin) = squares(&corners, &on, &list);
    let picture = png::write(128, 128, &large);
    let at = bin.len();
    bin.extend(&picture);
    d["bufferViews"][1] = json!({"buffer": 0, "byteOffset": at, "byteLength": picture.len()});
    d["materials"][0]["alphaMode"] = "MASK".into();
    d["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.9, 0.5, 0.3, 1]);
    let look = for_ds(
        &opened(d, &bin),
        &ds::Known::default(),
        OwnPictures::default(),
    );
    let all = write(&look.near, &[]).expect("written");
    let sums = [&own, &all].map(|l| (l.bytes.len(), crc32fast::hash(&l.bytes)));
    println!(
        "SAY {sums:?}, {} polygons, {} corners",
        all.polygons, all.corners
    );
    assert_eq!((LOOK_WRITER, sums), (2, SUMS));
}

const SUMS: [(usize, u32); 2] = [(1172, 1_194_468_741), (3932, 1_833_766_383)];

/// Pictures that are there more often than a command can count, and what is too large.
#[test]
fn numbers_that_do_not_fit() {
    let none: [tmds_core::nsbmd::Nsbmd; 0] = [];
    let far_on = |by: i32, wrap| {
        let mut m = two_materials(16, false);
        m.materials.truncate(1);
        m.materials[0].wrap = [wrap; 2];
        m.materials[0].polygons.truncate(1);
        m.materials[0].polygons[0]
            .iter_mut()
            .for_each(|c| c.on[0] += by);
        m
    };
    let on = |l: &GameLook| -> Vec<i16> {
        let f = tmds_core::nsbmd::Nsbmd::parse(&l.bytes).expect("a file");
        let p = f
            .model()
            .expect("a model")
            .shape_primitives(&f, 0)
            .expect("a shape");
        let mut all: Vec<i16> = p.primitives[0]
            .vertices
            .iter()
            .map(|v| v.texcoord.expect("a place")[0])
            .collect();
        all.sort_unstable();
        all
    };
    let as_it_was = on(&write(&far_on(0, Wrap::Again), &none).expect("written"));
    // 16 pixels wide, so the same again after 256.
    for (by, wrap) in [(256 * 400, Wrap::Again), (512 * 300, Wrap::Mirrored)] {
        let l = write(&far_on(by, wrap), &none).expect("written");
        let every = if wrap == Wrap::Again { 256 } else { 512 };
        let is: Vec<i32> = on(&l)
            .iter()
            .map(|v| i32::from(*v).rem_euclid(every))
            .collect();
        let was: Vec<i32> = as_it_was
            .iter()
            .map(|v| i32::from(*v).rem_euclid(every))
            .collect();
        assert_eq!((is, l.said.len()), (was, 0));
    }
    let mut stretched = far_on(0, Wrap::Again);
    stretched.materials[0].polygons[0][1].on[0] = 1 << 20;
    let l = write(&stretched, &none).expect("written");
    assert!(
        l.said[0].contains("too often on 1 triangles or squares"),
        "{:?}",
        l.said
    );

    // From a millimetre to kilometres.
    for (far, scale) in [
        (32_767, 0x1000),
        (32_768, 0x2000),
        (4096 * 100, 0x10_000),
        (4096 * 30_000, 0x1000 << 12),
    ] {
        let mut m = far_on(0, Wrap::Again);
        m.materials[0].polygons[0][1].at[0] = far;
        let l = write(&m, &none).expect("written");
        let f = tmds_core::nsbmd::Nsbmd::parse(&l.bytes).expect("a file");
        let i = &f.model().expect("a model").info;
        assert_eq!(i.pos_scale, scale, "{far}");
        assert_eq!(i64::from(i.pos_scale) * i64::from(i.inv_pos_scale), 1 << 24);
        let reach = i64::from(i.box_whd[0]) * i64::from(i.box_pos_scale) / 4096;
        assert!(
            reach >= i64::from(far) && reach <= i64::from(far) + 2 * i64::from(scale / 4096) + 2,
            "{reach} {far}"
        );
    }
    let mut m = far_on(0, Wrap::Again);
    m.materials[0].polygons[0][1].at[0] = i32::MAX;
    assert!(write(&m, &none).is_err_and(|e| e.contains("larger than the DS can count")));
}
