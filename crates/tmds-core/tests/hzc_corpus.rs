//! `.hzc` corpus tests against the user's own ROM: every collision mesh parses, every byte belongs to a field (L1),
//! and the census matches `docs/formats/hzc.md` §4-§7. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test hzc_corpus -- --include-ignored`. When included and `TMDS_ROM` is
//! missing they fail, never pass. The census is written to `$CARGO_TARGET_TMPDIR/hzc_census.txt`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::hzc::{Hzc, Malformed, NONE, SurfaceType};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;

fn env_path(var: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("{var} is not set: corpus tests need the ROM ({var}); see docs/development.md"),
    }
}

/// Every `.hzc` in the VFS: (index path, bytes, parsed), in entry order.
fn files() -> &'static [(String, Vec<u8>, Hzc)] {
    static FILES: OnceLock<Vec<(String, Vec<u8>, Hzc)>> = OnceLock::new();
    FILES.get_or_init(|| {
        let path = env_path("TMDS_ROM");
        let rom_bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let rom = Rom::open(&rom_bytes).expect("TMDS_ROM is the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        vfs.files()
            .filter_map(|node| {
                let p = vfs.index().path(node);
                p.ends_with(".hzc").then(|| {
                    let b = vfs.read(node).expect("read hzc").into_owned();
                    let h = Hzc::parse(&b).unwrap_or_else(|e| panic!("{p}: {e}"));
                    (p, b, h)
                })
            })
            .collect()
    })
}

fn count<K: Ord>(m: &mut BTreeMap<K, usize>, k: K) {
    *m.entry(k).or_default() += 1;
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_file_parses_and_is_fully_accounted() {
    let f = files();
    assert_eq!(f.len(), 771);
    let mut per_env: BTreeMap<String, usize> = BTreeMap::new();
    for (path, bytes, h) in f {
        // L1: the fields tile the file with no gap, no overlap and nothing after them.
        let mut at = 0;
        for field in h.layout() {
            assert_eq!(field.offset, at, "{path}: {} not contiguous", field.what);
            at += field.len;
        }
        assert_eq!(at, bytes.len(), "{path}: fields end at {at}");
        assert_eq!(h.size(), bytes.len());
        let env = path
            .strip_prefix("graphics/tracks/")
            .and_then(|r| r.split('/').next())
            .unwrap_or_else(|| panic!("{path}: not under graphics/tracks/<env>/"));
        count(&mut per_env, env.to_owned());
        assert!(!path.ends_with("_dup.hzc"), "{path}: a _dup file");
    }
    let want: BTreeMap<String, usize> = [("des", 251), ("ral", 268), ("sta", 252)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    assert_eq!(per_env, want);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn census_matches_spec() {
    let f = files();
    let mut c = String::new();
    let (mut size_min, mut size_max, mut size_sum) = (usize::MAX, 0, 0);
    let (mut v_min, mut v_max, mut v_sum) = (usize::MAX, 0, 0);
    let (mut t_min, mut t_max, mut t_sum) = (usize::MAX, 0, 0);
    let (mut raw_min, mut raw_max) = (i32::MAX, i32::MIN);
    let (mut cells, mut links, mut empty) = (0usize, 0usize, 0usize);
    let mut dims_count: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    let mut dims_max = [0u32; 3];
    let mut n_mats: BTreeMap<u16, usize> = BTreeMap::new();
    let mut no_mats_env: BTreeMap<String, usize> = BTreeMap::new();
    let mut surfaces: BTreeMap<i16, usize> = BTreeMap::new();
    let (mut values, mut ge_nmats, mut minus_one) = (0usize, 0usize, 0usize);
    let mut names: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    let (mut empty_values, mut tarmac_colon, mut typed) = (0usize, 0usize, 0usize);
    for (path, bytes, h) in f {
        size_min = size_min.min(bytes.len());
        size_max = size_max.max(bytes.len());
        size_sum += bytes.len();
        let nv = h.vertices.len();
        let nt = h.triangles.len();
        (v_min, v_max, v_sum) = (v_min.min(nv), v_max.max(nv), v_sum + nv);
        (t_min, t_max, t_sum) = (t_min.min(nt), t_max.max(nt), t_sum + nt);
        let mut used = vec![false; nv];
        for t in &h.triangles {
            assert!(
                t[0] != t[1] && t[1] != t[2] && t[0] != t[2],
                "{path}: degenerate index triple {t:?}"
            );
            for &v in t {
                used[usize::from(v)] = true;
            }
        }
        assert!(used.iter().all(|&u| u), "{path}: unused vertex");
        for v in &h.vertices {
            for &x in v {
                raw_min = raw_min.min(x);
                raw_max = raw_max.max(x);
            }
        }
        let g = h.grid.as_ref().unwrap_or_else(|| panic!("{path}: no grid"));
        cells += g.cells.len();
        links += g.links.len();
        empty += g.cells.iter().filter(|&&c| c == NONE).count();
        count(&mut dims_count, g.dims);
        dims_max = std::array::from_fn(|a| dims_max[a].max(g.dims[a]));
        // Every link is reached from exactly one cell (spec §4).
        let mut reached = vec![0u8; g.links.len()];
        for cell in 0..g.cells.len() {
            let mut at = g.cells[cell];
            let mut chain = 0;
            while at != NONE {
                reached[usize::from(at)] += 1;
                at = g.links[usize::from(at)].next;
                chain += 1;
            }
            assert_eq!(g.cell_triangles(cell).count(), chain, "{path}: cell {cell}");
        }
        assert!(reached.iter().all(|&r| r == 1), "{path}: link reach");

        count(&mut n_mats, h.n_mats);
        if h.n_mats == 0 {
            let env = path.split('/').nth(2).unwrap_or("?").to_owned();
            count(&mut no_mats_env, env);
            assert!(h.surfaces.is_empty());
            assert_eq!(h.surface(0), -1);
        } else {
            for &s in &h.surfaces {
                values += 1;
                count(&mut surfaces, s);
                if s == -1 {
                    minus_one += 1;
                } else if i32::from(s) >= i32::from(h.n_mats) {
                    ge_nmats += 1;
                }
                assert!(
                    s == -1 || SurfaceType::from_value(s).is_some(),
                    "{path}: surface {s}"
                );
            }
        }
        for m in &h.materials {
            count(&mut names, m.name.clone());
            let p = &m.properties;
            typed += p.floats.len() + p.bools.len() + p.strings.len();
            if m.values.is_empty() {
                empty_values += 1;
                assert!(p.is_empty());
            } else {
                assert_eq!(m.values, b":tarmac ", "{path}");
                assert_eq!(p.malformed, Some(Malformed::NoOpenParen { at: 0 }));
                tarmac_colon += 1;
            }
        }
    }
    let most_dims = dims_count
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(d, n)| (*d, *n));
    writeln!(
        c,
        "sizes {size_min}..{size_max} sum {size_sum}\nverts {v_min}..{v_max} sum {v_sum}\n\
         tris {t_min}..{t_max} sum {t_sum}\nraw {raw_min}..{raw_max}\ncells {cells} links {links} empty {empty}\n\
         dims max per axis {dims_max:?}, most often {most_dims:?}\nnMats {n_mats:?}, none per env {no_mats_env:?}\n\
         surfaces {surfaces:?}\nvalues {values}, >= nMats {ge_nmats}, -1 {minus_one}\n\
         names ({}) {:?}\nempty values {empty_values}, ':tarmac ' {tarmac_colon}, typed {typed}",
        names.len(),
        names
            .iter()
            .map(|(k, v)| (String::from_utf8_lossy(k).into_owned(), *v))
            .collect::<Vec<_>>()
    )
    .unwrap();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let _ = std::fs::write(dir.join("hzc_census.txt"), &c);
    println!("{c}");

    assert_eq!((size_min, size_max, size_sum), (478, 31_841, 2_735_777));
    assert_eq!((v_min, v_max, v_sum), (4, 224, 41_164));
    assert_eq!((t_min, t_max, t_sum), (2, 372, 59_944));
    assert_eq!((raw_min, raw_max), (-1_048_575, 692_531));
    assert_eq!((cells, links, empty), (208_008, 328_678, 132_282));
    assert_eq!(most_dims, Some(([6, 2, 6], 490)));
    // Per-axis maxima (no single file has all three); the largest grid has 10 080 cells.
    assert_eq!(dims_max, [42, 34, 36], "{dims_count:?}");
    let largest = dims_count
        .keys()
        .map(|d| d.iter().map(|&v| u64::from(v)).product::<u64>())
        .max();
    assert_eq!(largest, Some(24 * 14 * 30));
    let want_mats: BTreeMap<u16, usize> = [(0, 99), (1, 497), (2, 117), (3, 45), (4, 12), (5, 1)]
        .into_iter()
        .collect();
    assert_eq!(n_mats, want_mats);
    assert_eq!(no_mats_env.get("sta"), Some(&98));
    assert_eq!(no_mats_env.get("des"), Some(&1));
    let want_surfaces: BTreeMap<i16, usize> = [
        (-1, 636),
        (0, 32_083),
        (1, 1_527),
        (2, 292),
        (5, 1_307),
        (6, 2_070),
        (7, 54),
        (8, 26),
        (9, 1_662),
        (10, 72),
        (11, 10_279),
    ]
    .into_iter()
    .collect();
    assert_eq!(surfaces, want_surfaces);
    // Spec fix 5: 15 548 values ≥ nMats plus 636 equal to −1.
    assert_eq!((values, ge_nmats, minus_one), (50_008, 15_548, 636));
    assert_eq!(names.len(), 23);
    assert_eq!(names.get(&b"Stone_Col"[..]), Some(&228));
    assert_eq!(names.get(&b"tarmac"[..]), Some(&166));
    assert_eq!((empty_values, tarmac_colon, typed), (910, 9, 0));
    let set: BTreeSet<_> = names.keys().collect();
    assert!(set.contains(&b"textureBatch".to_vec()));
}
