//! `tmds hzc info`: a collision mesh's counts, bounds, grid, surfaces, materials and byte layout.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use tmds_core::hzc::{Hzc, NONE, SurfaceType};
use tmds_core::lua::fx32_decimal;
use tmds_core::strings::latin1;
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The VFS path of a collision mesh: the path as given (`graphics/tracks/sta/startline.hzc`), or a collision name
/// as the game builds it (`Tracks/sta/startline`, `Tracks/sta/startline3_dup`: `_dup` and the digit before it
/// stripped, then `graphics/<name>.hzc`, `CollisionMesh::load`).
pub fn find(vfs: &Vfs<'_>, path: &str) -> Result<String> {
    let mut name = path;
    if name.len() >= 5 && name.ends_with("_dup") {
        name = name.get(..name.len() - 5).unwrap_or(name);
    }
    let game = format!("graphics/{name}.hzc");
    for candidate in [path, game.as_str()] {
        if let Some(node) = vfs.find(candidate)
            && !vfs.index().is_dir(node)
        {
            return Ok(vfs.index().path(node));
        }
    }
    Err(format!("no collision mesh {path:?} (tried it and {game})").into())
}

fn v3(v: [i32; 3]) -> String {
    format!(
        "({}, {}, {})",
        fx32_decimal(v[0]),
        fx32_decimal(v[1]),
        fx32_decimal(v[2])
    )
}

fn surface_label(v: i16) -> String {
    match SurfaceType::from_value(v) {
        Some(s) => format!("{v} {}", s.name()),
        None if v == -1 => "-1 none".into(),
        None => format!("{v} (no SurfaceType: past surfaceParams)"),
    }
}

pub fn info_text(path: &str, mesh: &Hzc) -> Result<String> {
    let mut o = String::new();
    writeln!(o, "File:       {path} ({} bytes)", mesh.size())?;
    writeln!(
        o,
        "Counts:     {} vertices, {} triangles, {} materials",
        mesh.vertices.len(),
        mesh.triangles.len(),
        mesh.n_mats
    )?;
    let (lo, hi) = mesh.bounds();
    writeln!(o, "Bounds:     {} .. {}", v3(lo), v3(hi))?;
    match &mesh.grid {
        None => writeln!(o, "Grid:       none (nCells = 0)")?,
        Some(g) => {
            let empty = g.cells.iter().filter(|&&c| c == NONE).count();
            writeln!(
                o,
                "Grid:       {} x {} x {} = {} cells ({} empty), {} links",
                g.dims[0],
                g.dims[1],
                g.dims[2],
                g.cells.len(),
                empty,
                g.links.len()
            )?;
            writeln!(o, "  origin    {}", v3(g.min))?;
            writeln!(o, "  extent    {}", v3(g.size))?;
            let longest = (0..g.cells.len())
                .map(|c| g.cell_triangles(c).count())
                .max()
                .unwrap_or(0);
            writeln!(o, "  longest cell chain: {longest} triangles")?;
        }
    }
    let mut hist: BTreeMap<i16, usize> = BTreeMap::new();
    for t in 0..mesh.triangles.len() {
        *hist.entry(mesh.surface(t)).or_default() += 1;
    }
    writeln!(
        o,
        "Surfaces:   per triangle, the car's SurfaceType{}",
        if mesh.n_mats == 0 {
            " (no materials: every triangle reports -1)"
        } else {
            ""
        }
    )?;
    for (v, n) in &hist {
        writeln!(o, "  {:<34} {n} triangles", surface_label(*v))?;
    }
    if !mesh.materials.is_empty() {
        writeln!(o, "Materials:")?;
    }
    for (i, m) in mesh.materials.iter().enumerate() {
        writeln!(
            o,
            "  [{i}] {:?} (game name {:?}), values {:?}",
            latin1(&m.name),
            latin1(&m.game_name()),
            latin1(&m.values)
        )?;
        let p = &m.properties;
        for f in &p.floats {
            let v = f.fx.map_or_else(|| "unspecified".to_owned(), fx32_decimal);
            writeln!(
                o,
                "      float({}) = {:?} -> {v}",
                latin1(&f.name),
                latin1(&f.text)
            )?;
        }
        for b in &p.bools {
            writeln!(o, "      bool({}) = {}", latin1(&b.name), b.value)?;
        }
        for s in &p.strings {
            writeln!(
                o,
                "      string({}) = {:?}",
                latin1(&s.name),
                latin1(&s.value)
            )?;
        }
        for t in &p.ignored {
            writeln!(o, "      ignored item of type {:?}", latin1(t))?;
        }
        if let Some(e) = p.malformed {
            writeln!(o, "      malformed (the game misreads it): {e}")?;
        }
    }
    writeln!(
        o,
        "Layout:     {} fields, {} bytes, all accounted for",
        mesh.layout().len(),
        mesh.layout().iter().map(|f| f.len).sum::<usize>()
    )?;
    for f in mesh.layout() {
        writeln!(o, "  {:#07x} {:>6}  {}", f.offset, f.len, f.what)?;
    }
    Ok(o)
}
