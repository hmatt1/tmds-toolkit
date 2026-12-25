//! L2 for M3 (b): tmds-core's `.hzc` decoder (`tmds_core::hzc`) against the game's own loader host-built from the
//! decompilation (`tmds_oracle::m3::hzc`): `CollisionMesh::load` + `loadMaterials` + `parseMaterialValues` (with the
//! game's `NameTable` for material and property names) on all 771 files of the ROM, and `parseMaterialValues` alone
//! on generated value strings (the ROM's strings never exercise its grammar, `docs/formats/hzc.md` 6.2).
//!
//! Compared: the path the loader opens, every read it makes (offset and size, against tmds-core's field layout),
//! vertices, triangles, grid (dims, origin, size, cells, links), per-triangle surfaces, material names (normalized by
//! the game) and parsed properties. Not run: `computeNormals` and `initCollisionGrid`'s derived scales (stand-ins,
//! see `cpp/hzc_harness.cpp`); `atof` is the host C library's (MSL's is not in the decompilation).
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;

use common::rom_bytes;
use tmds_core::hzc::{Grid, GridError, Hzc, atof_fx32, parse_material_values};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_oracle::m3::hzc::{
    FLOAT_OUT_OF_RANGE, GameMesh, GameProperties, check_file, check_values, check_values_with,
    game_load, game_parse_values,
};
use tmds_oracle::tracks::game_build_grid;
use tmds_oracle::{OracleError, game_code_built};

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

/// Every `.hzc` in the VFS: (index path, bytes).
fn hzc_files() -> Vec<(String, Vec<u8>)> {
    let data = rom_bytes();
    let rom = Rom::open(&data).unwrap_or_else(|e| panic!("ROM: {e}"));
    let vfs = Vfs::from_rom(&rom).unwrap_or_else(|e| panic!("VFS: {e}"));
    vfs.files()
        .filter_map(|node| {
            let p = vfs.index().path(node);
            p.to_ascii_lowercase().ends_with(".hzc").then(|| {
                let b = vfs
                    .read(node)
                    .unwrap_or_else(|e| panic!("{p}: {e}"))
                    .into_owned();
                (p, b)
            })
        })
        .collect()
}

/// The name `CollisionMeshTable` would be asked for: the path without `graphics/` and `.hzc`.
fn mesh_name(path: &str) -> &str {
    assert!(path.to_ascii_lowercase().starts_with("graphics/"), "{path}");
    &path["graphics/".len()..path.len() - ".hzc".len()]
}

/// Compares the game's parsed properties with tmds-core's.
fn same_properties(what: &str, g: &GameProperties, c: &tmds_core::hzc::MaterialProperties) {
    let floats: Vec<(Option<Vec<u8>>, i32)> = c
        .floats
        .iter()
        .map(|f| {
            let fx = f.fx.unwrap_or_else(|| {
                panic!("{what}: tmds-core leaves float {:?} unspecified", f.name)
            });
            (Some(f.name.clone()), fx)
        })
        .collect();
    assert_eq!(g.floats, floats, "{what}: floats");
    let bools: Vec<(Option<Vec<u8>>, bool)> = c
        .bools
        .iter()
        .map(|b| (Some(b.name.clone()), b.value))
        .collect();
    assert_eq!(g.bools, bools, "{what}: bools");
    let strings: Vec<(Option<Vec<u8>>, Vec<u8>)> = c
        .strings
        .iter()
        .map(|s| (Some(s.name.clone()), s.value.clone()))
        .collect();
    assert_eq!(g.strings, strings, "{what}: strings");
}

/// Geometry, grid and the reads up to (and excluding) the first field named `stop`.
fn same_geometry(path: &str, bytes: &[u8], g: &GameMesh, c: &Hzc, stop: Option<&str>) {
    assert!(g.loaded, "{path}: the game's load failed");
    assert_eq!(g.normals_calls, 1, "{path}: computeNormals once");
    let name = mesh_name(path);
    assert_eq!(
        g.opens,
        vec![(format!("graphics/{name}.hzc").into_bytes(), 0)],
        "{path}: the path load opens"
    );
    let v: Vec<[i32; 3]> = c.vertices.clone();
    assert_eq!(g.vertices, v, "{path}: vertices");
    assert_eq!(g.triangles, c.triangles, "{path}: triangles");
    match (&g.grid, &c.grid) {
        (None, None) => assert_eq!(g.grid_calls, 0),
        (Some(gg), Some(cg)) => {
            assert_eq!(g.grid_calls, 1, "{path}: initCollisionGrid once");
            assert_eq!(gg.dims, cg.dims, "{path}: dims");
            assert_eq!(gg.min, cg.min, "{path}: gridMin");
            assert_eq!(gg.size, cg.size, "{path}: gridSize");
            assert_eq!(gg.cells, cg.cells, "{path}: cells");
            let links: Vec<[u16; 2]> = cg.links.iter().map(|l| [l.triangle, l.next]).collect();
            assert_eq!(gg.links, links, "{path}: links");
        }
        (a, b) => panic!(
            "{path}: game grid {} vs tmds-core grid {}",
            a.is_some(),
            b.is_some()
        ),
    }
    // Every read the game made, in order, against tmds-core's fields (zero-length fields: the game skips the read).
    let fields: Vec<(i32, i32)> = c
        .layout()
        .iter()
        .take_while(|f| stop.is_none_or(|s| f.what != s))
        .filter(|f| f.len > 0)
        .map(|f| (f.offset as i32, f.len as i32))
        .collect();
    let reads: Vec<(i32, i32)> = g.reads.iter().map(|r| (r.offset, r.requested)).collect();
    assert_eq!(
        reads, fields,
        "{path}: the game's reads vs tmds-core's fields"
    );
    for r in &g.reads {
        assert_eq!(
            (r.file, r.returned),
            (0, r.requested),
            "{path}: short read {r:?}"
        );
    }
    if stop.is_none() {
        let end = g.reads.last().map_or(0, |r| r.offset + r.returned);
        assert_eq!(
            end as usize,
            bytes.len(),
            "{path}: the game read the whole file"
        );
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_hzc_loads_as_tmds_core_reads_it() {
    built();
    let files = hzc_files();
    assert_eq!(files.len(), 771);
    let (mut full, mut gated, mut triangles, mut materials, mut reads) = (0, 0, 0, 0, 0);
    for (path, bytes) in &files {
        let core = Hzc::parse(bytes).unwrap_or_else(|e| panic!("{path}: tmds-core: {e}"));
        let name = mesh_name(path);
        match check_file(bytes) {
            Ok(()) => {
                let g = game_load(name, &[(path, bytes)]).unwrap_or_else(|e| panic!("{path}: {e}"));
                same_geometry(path, bytes, &g, &core, None);
                assert_eq!(g.surfaces, core.surfaces, "{path}: triangle surfaces");
                assert_eq!(
                    g.materials.len(),
                    usize::from(core.n_mats),
                    "{path}: materials"
                );
                for (i, (gm, cm)) in g.materials.iter().zip(&core.materials).enumerate() {
                    assert_eq!(
                        gm.name.as_deref(),
                        Some(cm.game_name().as_slice()),
                        "{path}: material {i} name"
                    );
                    assert_eq!(cm.properties.malformed, None, "{path}: material {i}");
                    let gp = gm
                        .properties
                        .as_ref()
                        .unwrap_or_else(|| panic!("{path}: material {i} props"));
                    same_properties(&format!("{path} material {i}"), gp, &cm.properties);
                }
                full += 1;
                materials += g.materials.len();
                reads += g.reads.len();
            }
            Err(why) => {
                // The gate refuses only value strings the game's parser runs off; tmds-core must flag the same ones.
                assert!(why.contains("value string"), "{path}: refused: {why}");
                assert!(
                    core.materials
                        .iter()
                        .any(|m| m.properties.malformed.is_some()),
                    "{path}: the gate refused ({why}) but tmds-core parsed every value string"
                );
                // Run the game's loader on a copy without materials (nMats = 0): geometry and grid only.
                let mut copy = bytes.clone();
                copy[6..8].copy_from_slice(&0u16.to_le_bytes());
                let g = game_load(name, &[(path, &copy)])
                    .unwrap_or_else(|e| panic!("{path} (nMats 0): {e}"));
                same_geometry(path, bytes, &g, &core, Some("triangle surfaces"));
                assert!(g.surfaces.is_empty() && g.materials.is_empty());
                gated += 1;
            }
        }
        triangles += core.triangles.len();
    }
    eprintln!(
        "{full} files identical in full, {gated} with materials refused by the gate (geometry and grid identical); \
         {triangles} triangles, {materials} materials, {reads} reads"
    );
    assert_eq!(
        (full, gated),
        (762, 9),
        "762 files compared in full, 9 with the `:tarmac ` value strings (docs/formats/hzc.md 6.2)"
    );
    assert!(triangles > 0 && materials > 0 && reads > 0);
}

/// tmds-core's grid against the game's own `buildGrid` for the same mesh and cells. The number of links.
fn same_grid(what: &str, ours: &Grid, v: &[[i32; 3]], t: &[[u16; 3]]) -> usize {
    let game = game_build_grid(v, t, ours.dims, ours.links.len());
    let game = game.unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!((game.min, game.size), (ours.min, ours.size), "{what}");
    assert!(game.cells == ours.cells, "{what}: the cells");
    let links = ours.links.iter().map(|l| [l.triangle, l.next]);
    assert!(game.links.into_iter().eq(links), "{what}: the links");
    ours.links.len()
}

/// The grid of every file of the game, made anew from its vertices and triangles: by the game's code, by ours, and as it is in the file. And
/// each file is written again byte for byte.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_grid_of_the_rom_is_made_again() {
    built();
    let files = hzc_files();
    assert_eq!(files.len(), 771);
    let (mut links, mut same, mut others) = (0, 0, Vec::new());
    for (path, bytes) in &files {
        let mesh = Hzc::parse(bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            mesh.to_bytes().as_ref() == Some(bytes),
            "{path}: written again"
        );
        let stored = mesh.grid.as_ref().expect("a grid");
        let ours = Grid::build(&mesh.vertices, &mesh.triangles, stored.dims);
        let ours = ours.unwrap_or_else(|e| panic!("{path}: {e}"));
        links += same_grid(path, &ours, &mesh.vertices, &mesh.triangles);
        if ours == *stored {
            same += 1;
            continue;
        }
        let room = (ours.min, ours.size) == (stored.min, stored.size);
        let sets = |g: &Grid| -> Vec<std::collections::BTreeSet<u16>> {
            (0..g.cells.len())
                .map(|c| g.cell_triangles(c).collect())
                .collect()
        };
        let (a, b) = (sets(&ours), sets(stored));
        let differ = a.iter().zip(&b).filter(|(a, b)| a != b).count();
        let more: usize = a.iter().zip(&b).map(|(a, b)| a.difference(b).count()).sum();
        let fewer: usize = a.iter().zip(&b).map(|(a, b)| b.difference(a).count()).sum();
        others.push(format!(
            "{path}: room the same {room}, {differ} of {} cells hold others, {more} more, {fewer} fewer; {:?} {:?} stored {:?} {:?}",
            a.len(), ours.min, ours.size, stored.min, stored.size
        ));
    }
    eprintln!("{links} links the same as the game's own; {same} of 771 grids as stored");
    for o in others.iter().take(40) {
        eprintln!("  {o}");
    }
    assert_eq!((same, others.len(), links), (771, 0, 328_678));
}

/// Meshes the game never had: any number of cells, corners anywhere, flat ones, thin ones, triangles without a surface.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn grids_of_made_up_meshes_are_the_same() {
    built();
    let mut rng = Lcg(0x6121D);
    let (mut made, mut links, mut thin, mut flat) = (0, 0, 0, 0);
    while made < 4000 {
        let most = [3usize, 8, 40, 300][rng.next(4)];
        let count = 3 + rng.next(most);
        let reach: [usize; 3] =
            std::array::from_fn(|_| [0, 1, 30, 60, 4096, 40_000, 150_000, 3_000_000][rng.next(8)]);
        // Often on round places, where a triangle ends just at the border of a cell.
        let step = [1usize, 1, 256, 4096][rng.next(4)];
        let vertices: Vec<[i32; 3]> = (0..count)
            .map(|_| {
                std::array::from_fn(|k| {
                    let v = rng.next(2 * reach[k] + 1) / step * step;
                    v as i32 - reach[k] as i32
                })
            })
            .collect();
        let triangles: Vec<[u16; 3]> = (0..1 + rng.next(most))
            .map(|_| std::array::from_fn(|_| rng.next(count) as u16))
            .collect();
        let dims = std::array::from_fn(|_| {
            let most = [2, 7, 20][rng.next(3)];
            1 + rng.next(most) as u32
        });
        match Grid::build(&vertices, &triangles, dims) {
            Ok(ours) => {
                links += same_grid(&format!("mesh {made}"), &ours, &vertices, &triangles);
                flat += usize::from(ours.size.contains(&0));
                made += 1;
            }
            Err(GridError::TooThin) => thin += 1,
            Err(GridError::TooManyLinks) => {}
            Err(e) => panic!("mesh {made}: {e}"),
        }
    }
    eprintln!("{made} meshes, {links} links, {flat} of them flat; {thin} too thin");
    assert!(links > 500_000 && flat > 500 && thin > 100);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn dup_names_load_the_same_file() {
    built();
    let files = hzc_files();
    let (mut checked, mut loads) = (0usize, 0usize);
    for (path, bytes) in files.iter().filter(|(_, b)| check_file(b).is_ok()).take(40) {
        let name = mesh_name(path);
        let plain = game_load(name, &[(path, bytes)]).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(plain.loaded, "{path}: the plain name loads");
        for n in [0, 3, 8] {
            let dup = format!("{name}{n}_dup");
            let g = game_load(&dup, &[(path, bytes)]).unwrap_or_else(|e| panic!("{dup}: {e}"));
            assert_eq!(g, plain, "{dup} loads what {name} loads");
            loads += 1;
        }
        checked += 1;
    }
    assert_eq!((checked, loads), (40, 120), "40 files, 3 _dup names each");
    eprintln!("_dup: {checked} files, {loads} _dup loads identical to the plain name's");
}

/// C `atof` edge forms (review item O6): words that only start like `inf`/`nan`, real `inf`/`infinity`/`nan`, `0x`
/// without and with hex digits, white space, exponents, signs, out-of-range values, the empty string.
const ATOF_EDGE_FORMS: &[&str] = &[
    "none",
    "no",
    "invalid",
    "ice",
    "inf",
    "INFINITY",
    "-Inf",
    "nan",
    "NaN(123)",
    "nanx",
    "0x",
    "0X",
    "0x1p4",
    "0x.8",
    "0X1P-2",
    "0xg",
    "-0x10",
    "0x1p",
    " 1.5",
    "\t2",
    "1e3",
    "1e+3",
    "1e",
    "+.5",
    "-.5e1",
    "-0",
    ".",
    "+",
    "",
    "1e300",
    "-1e300",
    "524288",
    "524287.9",
    "-524288.0002",
    "-524288.001",
];

/// Whether tmds-core leaves some `float` item of `bytes` unspecified (`atof_fx32` gives `None`).
fn core_leaves_a_float_unspecified(bytes: &[u8]) -> bool {
    check_values_with(bytes, &|v| atof_fx32(v).map(|_| ()).ok_or_else(String::new)).is_err()
}

/// Runs the game's `parseMaterialValues` on `bytes` and compares it with tmds-core's. `Ok(properties)` when the
/// game ran; `Err(())` when the oracle's float gate refused the string (the game's conversion is undefined), in which
/// case tmds-core must leave a float unspecified too.
fn compare_values(bytes: &[u8]) -> Result<usize, ()> {
    let what = format!("{:?}", String::from_utf8_lossy(bytes));
    let core = parse_material_values(bytes);
    assert_eq!(
        core.malformed.is_some(),
        check_values(bytes).is_err(),
        "{what}: gate vs tmds-core"
    );
    assert!(
        core.malformed.is_none(),
        "{what}: the generator makes no malformed strings"
    );
    match game_parse_values(bytes) {
        Ok(g) => {
            same_properties(&what, &g, &core);
            Ok(g.floats.len() + g.bools.len() + g.strings.len())
        }
        Err(OracleError::HzcRejected(why)) if why.contains(FLOAT_OUT_OF_RANGE) => {
            assert!(
                core_leaves_a_float_unspecified(bytes),
                "{what}: the game's conversion is undefined ({why}) but tmds-core gives every float a value"
            );
            Err(())
        }
        Err(e) => panic!("{what}: {e}"),
    }
}

/// A small deterministic generator (ours) for value strings.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.next(items.len())]
    }
}

fn generated_values(count: usize) -> Vec<String> {
    let types = [
        "float", "bool", "string", "float", "bool", "string", "int", " float", "Float", "",
    ];
    let names = [
        "a",
        "A",
        "grip",
        "Grip",
        "GRIP",
        "x/y",
        "X\\Y",
        "speed_1",
        "",
        "b c",
        "\u{e9}t\u{e9}",
    ];
    let floats = [
        "1",
        "0.5",
        "-1",
        "2.5e1",
        "  3",
        "abc",
        "",
        "-0.25",
        "100.125",
        "1e-3",
        "7.",
        "+4",
        ".5",
        "-0.0001",
        "12xyz",
        "1E2",
        "-2.5",
        "0",
        "-0",
        "3.999755859375",
    ];
    let floats: Vec<&str> = floats.iter().chain(ATOF_EDGE_FORMS).copied().collect();
    let bools = ["true", "TRUE", "false", "", "1", "true ", "truex"];
    let strings = [
        "abc",
        "",
        "hello world",
        "x=y",
        "f(x)",
        "a)b",
        "(",
        "Tarmac",
    ];
    let seps = ["=", ":", " "];
    let mut rng = Lcg(0x5EED);
    let mut out: Vec<String> = [
        "",
        "bool(a)=",
        "float(a)=1,float(A)=2",
        " float(a)=1",
        "bool(a)=true,",
        "string(s)=x",
        "float(x/y)=1,float(X\\Y)=2,float(x\\y)=3",
        "bool(b)=true,bool(B)=false,bool(b)=true",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    while out.len() < count {
        let items = 1 + rng.next(5);
        let mut s = String::new();
        for i in 0..items {
            if i > 0 {
                s.push(',');
            }
            let ty = rng.pick(&types);
            let value = match ty {
                "float" | " float" | "Float" => rng.pick(&floats),
                "bool" => rng.pick(&bools),
                _ => rng.pick(&strings),
            };
            s.push_str(&format!(
                "{ty}({}){}{value}",
                rng.pick(&names),
                rng.pick(&seps)
            ));
        }
        if rng.next(8) == 0 {
            s.push(',');
        }
        out.push(s);
    }
    out
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn parse_material_values_agrees_on_generated_strings() {
    built();
    let (mut run, mut props, mut refused) = (0usize, 0usize, 0usize);
    let strings = generated_values(5000);
    for s in &strings {
        // Latin-1 bytes for the two non-ASCII letters (the game's strings are bytes).
        let bytes: Vec<u8> = s
            .chars()
            .map(|c| u8::try_from(u32::from(c)).unwrap())
            .collect();
        match compare_values(&bytes) {
            Ok(n) => {
                run += 1;
                props += n;
            }
            Err(()) => refused += 1,
        }
    }
    // A value string ends at its first NUL, for both.
    let with_nul = b"bool(a)=true\0float(b)=2";
    let g = game_parse_values(with_nul).unwrap();
    assert_eq!(g.bools.len(), 1);
    same_properties("with NUL", &g, &parse_material_values(with_nul));
    eprintln!(
        "parseMaterialValues: {run} generated strings identical ({props} properties), {refused} refused by the float \
         gate (tmds-core leaves a float unspecified in each)"
    );
    assert_eq!(run + refused, strings.len());
    assert!(
        run >= 4000 && props >= 5000,
        "the comparison ran: {run} strings, {props} properties"
    );
    assert!(refused > 0, "the generator reaches the float gate");
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn parse_material_values_agrees_on_atof_edge_forms() {
    built();
    let (mut run, mut refused) = (Vec::new(), Vec::new());
    for form in ATOF_EDGE_FORMS {
        let bytes = format!("float(e)={form}").into_bytes();
        match compare_values(&bytes) {
            Ok(n) => {
                assert_eq!(n, 1, "{form:?}: one float");
                let fx = game_parse_values(&bytes).unwrap().floats[0].1;
                run.push(format!("{form:?}={fx}"));
            }
            Err(()) => refused.push(format!("{form:?}")),
        }
    }
    eprintln!("atof edge forms: identical: {}", run.join(" "));
    eprintln!(
        "atof edge forms: refused by the float gate (undefined in C), tmds-core None: {}",
        refused.join(" ")
    );
    // inf/nan in all their spellings and the four out-of-range values are refused; everything else runs.
    assert_eq!(refused.len(), 10, "{refused:?}");
    assert_eq!(run.len() + refused.len(), ATOF_EDGE_FORMS.len());
}
