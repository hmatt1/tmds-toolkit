//! `tmds pieces list|show`: the track-piece catalog of each environment.

use std::fmt::Write as _;

use tmds_core::lua::fx32_decimal;
use tmds_core::pieces::{
    Catalog, EnvCatalog, Environment, FolderEntry, Piece, PieceList, Shape, collision_file,
    low_model, model_file,
};
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn environment(s: &str) -> Result<Environment> {
    Environment::parse(s)
        .ok_or_else(|| format!("unknown environment {s:?} (sta, des or ral)").into())
}

/// A piece id as written on the command line: decimal or `0x` hex.
pub fn piece_id(s: &str) -> Result<u8> {
    let v = tmds_core::pieces::parse_id(s.as_bytes())?;
    u8::try_from(v).map_err(|_| format!("piece id {v} is outside 0..255").into())
}

fn roles_text(env: &EnvCatalog, id: u8) -> String {
    let r: Vec<&str> = env.roles_of(id).iter().map(|r| r.name()).collect();
    if r.is_empty() {
        "-".into()
    } else {
        r.join(",")
    }
}

fn shape_label(catalog: &Catalog, env: &EnvCatalog, p: &Piece) -> String {
    match catalog.shape(p) {
        Some(s) if i32::from(s.id) == p.shape_id => {
            let name = env
                .shape_names
                .get(&s.id)
                .and_then(|v| v.first())
                .map(|n| n.trim_start_matches("TPV_").to_owned())
                .unwrap_or_else(|| format!("{}x{}x{}", s.sx(), s.sy(), s.sz()));
            format!("{:>2} {name}", s.id)
        }
        Some(s) => format!("{} (no such shape: shape {} is used)", p.shape_id, s.id),
        None => format!("{} (no shapes)", p.shape_id),
    }
}

/// `tmds pieces list`: one line per piece, in catalog walk order.
pub fn list_text(catalog: &Catalog, envs: &[Environment]) -> String {
    let mut out = String::new();
    for &e in envs {
        let env = catalog.env(e);
        let _ = writeln!(
            out,
            "{} ({}): {} pieces, {} editor folders, {} shop entries",
            e.name(),
            e.short_name(),
            env.pieces.len(),
            env.folders.len(),
            env.shop.len()
        );
        let _ = writeln!(
            out,
            "  {:>4}  {:<14} {:>4} {:>3}  {:<22} {:<8} {:<34} {:<30} name2",
            "id", "shape", "cost", "env", "roles", "shop", "TP_ name", "name1"
        );
        for p in env.pieces_in_walk_order() {
            let shop = env
                .shop_entry(p.id)
                .map(|s| format!("{}c #{}", s.price, s.lock_index))
                .unwrap_or_else(|| "-".into());
            let tp = match (p.list, &p.tp_name) {
                (PieceList::PillarList, _) => "(PillarList)".to_owned(),
                (_, Some(n)) => n.trim_start_matches("TP_").to_owned(),
                (_, None) => "-".to_owned(),
            };
            let _ = writeln!(
                out,
                "  {:>4}  {:<14} {:>4} {:>3}  {:<22} {:<8} {:<34} {:<30} {}",
                format!("{:#04x}", p.id),
                shape_label(catalog, env, p),
                p.cost,
                p.env_cost,
                roles_text(env, p.id),
                shop,
                tp,
                p.name1.as_deref().unwrap_or("-"),
                p.name2.as_deref().unwrap_or("-"),
            );
        }
        let missing: Vec<String> = env
            .roles
            .start
            .iter()
            .chain(&env.roles.finish)
            .chain(&env.roles.multilap)
            .chain(&env.roles.checkpoint)
            .filter(|id| !env.pieces.contains_key(id))
            .map(|id| format!("{id:#04x}"))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !missing.is_empty() {
            let _ = writeln!(out, "  role ids not in the catalog: {}", missing.join(", "));
        }
        out.push('\n');
    }
    out
}

fn fx3(v: [i32; 3]) -> String {
    format!(
        "({}, {}, {})",
        fx32_decimal(v[0]),
        fx32_decimal(v[1]),
        fx32_decimal(v[2])
    )
}

/// The rotated grid as ASCII, one block per layer from the bottom: rows z = 0.., columns x from −(sx'−1) to 0
/// (the piece's own cell is the rightmost column of row z = 0). `#` occupied (byte 1), other nonzero bytes as
/// their digit, `.` empty.
pub fn grid_text(shape: &Shape, rotation: u8) -> String {
    let mut out = String::new();
    let Some(g) = shape.rotate(rotation) else {
        return "  (rotation must be 0..3)\n".into();
    };
    let [sx, sy, sz] = g.size.map(usize::from);
    let _ = writeln!(out, "  rotation {rotation}: {sx} x {sy} x {sz} (x, y, z)");
    for y in 0..sy {
        let _ = writeln!(out, "  y = {y}:");
        for z in 0..sz {
            let row: String = (0..sx)
                .map(|i| match g.cell(i, y, z).unwrap_or(0) {
                    0 => '.',
                    1 => '#',
                    b if b < 10 => char::from(b'0' + b),
                    _ => '*',
                })
                .collect();
            let _ = writeln!(out, "    z = {z:<2} {row}");
        }
    }
    out
}

fn exists(vfs: &Vfs<'_>, path: &str) -> &'static str {
    if vfs.find(path).is_some() {
        "ok"
    } else {
        "MISSING"
    }
}

/// `tmds pieces show`.
pub fn show_text(
    catalog: &Catalog,
    vfs: &Vfs<'_>,
    e: Environment,
    id: u8,
    rotation: u8,
) -> Result<String> {
    let env = catalog.env(e);
    let p = env
        .pieces
        .get(&id)
        .ok_or_else(|| format!("piece {id} ({id:#04x}) is not in the {} catalog", e.name()))?;
    let mut out = String::new();
    let w = &mut out;
    let _ = writeln!(w, "Piece {id} ({id:#04x}), {}", e.name());
    let _ = writeln!(
        w,
        "  list:      {}  (walk position {})",
        match p.list {
            PieceList::TopFolder => "TopFolder",
            PieceList::PillarList => "PillarList",
        },
        p.walk_index
    );
    let _ = writeln!(w, "  TP_ name:  {}", p.tp_name.as_deref().unwrap_or("-"));
    let _ = writeln!(w, "  cost:      {}  env cost: {}", p.cost, p.env_cost);
    let _ = writeln!(w, "  roles:     {}", roles_text(env, id));
    let folders: Vec<String> = env
        .folders
        .iter()
        .filter_map(|f| {
            f.entries.iter().find_map(|(slot, entry)| match entry {
                FolderEntry::Piece { id: x } if *x == id => Some(format!("{} slot {slot}", f.name)),
                _ => None,
            })
        })
        .collect();
    let _ = writeln!(
        w,
        "  folders:   {}",
        if folders.is_empty() {
            "-".into()
        } else {
            folders.join("; ")
        }
    );
    if let Some(parts) = p.combo_parts {
        let _ = writeln!(w, "  pillars:   parts {parts:?} (heights 1, 2, 4, 8 cells)");
    }

    let _ = writeln!(w, "Shape: {}", shape_label(catalog, env, p));
    if let Some(s) = catalog.shape(p) {
        let _ = writeln!(
            w,
            "  size {} x {} x {} cells (32 x 8 x 32 units each), unk_0b {}{}",
            s.sx(),
            s.sy(),
            s.sz(),
            s.unk_0b,
            if s.has_holes() { " (has holes)" } else { "" }
        );
        let _ = writeln!(
            w,
            "  model offset at rotation {rotation}: {}",
            fx3(catalog.model_offset(p, rotation))
        );
        out.push_str(&grid_text(s, rotation));
    }

    let w = &mut out;
    let _ = writeln!(w, "Models and collision (VFS):");
    let mut models: Vec<(String, String)> = Vec::new();
    if let Some(m) = p.ground_model(e) {
        models.push(("ground".into(), m));
    }
    for (i, m) in p.raised_models(e).into_iter().enumerate() {
        models.push((
            format!(
                "raised{}",
                if i == 0 {
                    String::new()
                } else {
                    format!(" variant {i}")
                }
            ),
            m,
        ));
    }
    for (what, m) in &models {
        let f = model_file(m);
        let low = model_file(&low_model(m));
        let hzc = collision_file(m);
        let _ = writeln!(w, "  {what:<17} {m}");
        let _ = writeln!(w, "    {:<40} {}", f, exists(vfs, &f));
        let _ = writeln!(
            w,
            "    {:<40} {}",
            low,
            if vfs.find(&low).is_some() {
                "ok"
            } else {
                "absent"
            }
        );
        let _ = writeln!(w, "    {:<40} {}", hzc, exists(vfs, &hzc));
    }
    let tb = model_file(&e.texture_batch_model());
    let _ = writeln!(w, "  textures from     {}  {}", tb, exists(vfs, &tb));

    if p.marker_entries > 0 {
        let _ = writeln!(
            w,
            "Markers (PieceData, {} entr{}):",
            p.marker_entries,
            if p.marker_entries == 1 { "y" } else { "ies" }
        );
        let _ = writeln!(w, "  ground offset  {}", fx3(p.ground_offset));
        let _ = writeln!(w, "  raised offset  {}", fx3(p.raised_offset));
        let _ = writeln!(w, "  direction      {}", fx3(p.direction));
    }
    let t = p.trigger;
    let _ = writeln!(
        w,
        "Trigger: offset z {}, offset y {}, scale x {}, scale y {}",
        fx32_decimal(t.offset_z),
        fx32_decimal(t.offset_y),
        fx32_decimal(t.scale_x),
        fx32_decimal(t.scale_y)
    );
    for b in catalog.trigger_boxes(e, p, rotation) {
        let len = |r: [f64; 3]| (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
        let _ = writeln!(
            w,
            "  {} trigger at rotation {rotation}: centre ({:.3}, {:.3}, {:.3}) from the piece position, {:.2} x {:.2} units",
            b.role.name(),
            b.translation[0],
            b.translation[1],
            b.translation[2],
            1.1 * len(b.rows[0]),
            1.1 * len(b.rows[1])
        );
    }

    match env.shop_entry(id) {
        Some(s) => {
            let _ = writeln!(
                w,
                "Shop: {}c, lock bit {} of {}, text key {:?}, preview scale {}/1000, offset ({}, {}, {})/1000",
                s.price,
                s.lock_index,
                e.short_name(),
                s.name,
                s.model_scale,
                s.offset_x,
                s.offset_y,
                s.offset_z
            );
            if let Some(m) = p.shop_model(e) {
                let _ = writeln!(w, "  preview model {m}");
            }
        }
        None => {
            let _ = writeln!(w, "Shop: not sold (always available)");
        }
    }
    Ok(out)
}
