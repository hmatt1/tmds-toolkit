//! The start (`docs/formats/tracks.md` §5.3-§5.5): the respawn point and direction of the start piece, the drop
//! onto collision, the start matrix, and the default `Chase1Camera` at rest.

use super::TrackError;
use super::fx::{self, Mtx43};
use super::place::Placement;
use super::source::env_short;
use crate::hzc::Hzc;
use crate::lua::{Evaluated, Value};
use crate::pieces::{Catalog, Environment};

/// `RotY` angles by rotation 0..3, fx32 raw radians: the four constants in the `switch` of
/// `RaceState::setRespawnPoint` (§5.3). They are not read from `s_unk_0212b654`
/// ([`super::TrackCode::rotation_angles`], which `trackPieceUpdateTransform` uses): the game has its own copy in
/// ARM9 code, so this one stays separate. A ROM test checks that both hold the same values.
pub const RESPAWN_ANGLES: [i32; 4] = [0, 0x1922, 0x3244, 0x4B66];
/// The drop segment of `trackSceneSetStartPoint`: direction (0, −0xFFF, 0), length 10.0.
pub const DROP_DIRECTION: [i32; 3] = [0, -0xFFF, 0];
pub const DROP_LENGTH: i32 = 0xA000;
/// Subtracted from the hit's y.
pub const DROP_LIFT: i32 = 0xB8;
/// `Chase1Camera` clamps: the look-at point's y at least 0x59A; the eye moved up the line when below 0xD9A.
pub const CAMERA_MIN_TARGET_Y: i32 = 0x59A;
pub const CAMERA_MIN_EYE_Y: i32 = 0xD9A;
/// VFS path of the camera config.
pub const CAMERAS_PATH: &str = "Scripts/config/cameras.luac";

/// The start piece's respawn point (`RaceState::setRespawnPoint`, §5.3), before the drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartPoint {
    /// Index of the start piece in [`Placement::pieces`].
    pub piece: usize,
    /// P: the piece's position without the model offset (fx32 raw, world units).
    pub piece_position: [i32; 3],
    /// o: the marker offset used (`raisedOffset` when raised, else `groundOffset`), unrotated (fx32 raw, world
    /// units).
    pub offset: [i32; 3],
    /// o·R (fx32 raw, world units).
    pub rotated_offset: [i32; 3],
    /// S = P + o·R: the point the drop starts from (fx32 raw, world units).
    pub point: [i32; 3],
    /// D = d·R (fx32 raw, a unit vector up to rounding).
    pub direction: [i32; 3],
}

/// §5.3: the respawn point of the placement's start piece; `None` without a start piece.
pub fn start_point(
    placement: &Placement,
    catalog: &Catalog,
) -> Result<Option<StartPoint>, TrackError> {
    let Some(i) = placement.start else {
        return Ok(None);
    };
    let p = placement.pieces.get(i).ok_or_else(|| {
        TrackError::Math(format!(
            "start piece index {i} is outside the {} pieces",
            placement.pieces.len()
        ))
    })?;
    let info = catalog
        .env(placement.environment)
        .pieces
        .get(&p.id)
        .ok_or_else(|| TrackError::Math(format!("start piece {} is not in the catalog", p.id)))?;
    let angle = RESPAWN_ANGLES[usize::from(p.rotation & 3)];
    let (s, c) = fx::sin_cos(angle).ok_or_else(|| TrackError::Math("respawn angle".into()))?;
    let r = Mtx43::rot_y(s, c);
    let offset = if p.raised {
        info.raised_offset
    } else {
        info.ground_offset
    };
    let rotated_offset = r.mul_vec33(offset);
    Ok(Some(StartPoint {
        piece: i,
        piece_position: p.position,
        offset,
        rotated_offset,
        point: fx::add3(p.position, rotated_offset),
        direction: r.mul_vec33(info.direction),
    }))
}

/// A collision shape of the start's collision world (§5.3): the start piece, then its pillars, as
/// `trackPieceSetCollision` adds them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionBody {
    /// `None` for the start piece, `Some(k)` for its pillar k.
    pub pillar: Option<usize>,
    /// The collision resource (`<model><dup>_dup`).
    pub collision_name: String,
    /// The `.hzc` it loads ([`crate::pieces::collision_file`]).
    pub hzc_path: String,
    /// The model matrix the mesh is transformed by.
    pub matrix: Mtx43,
}

/// The shapes `raceTrackSetCurrentPiece` switches on for the start piece, in `addShape` order. A piece whose
/// collision variants are exhausted has no collision name and adds nothing.
pub fn start_bodies(placement: &Placement, start: usize) -> Vec<CollisionBody> {
    let mut out = Vec::new();
    let Some(p) = placement.pieces.get(start) else {
        return out;
    };
    if let Some(name) = &p.collision_name {
        out.push(CollisionBody {
            pillar: None,
            collision_name: name.clone(),
            hzc_path: crate::pieces::collision_file(name),
            matrix: p.matrix,
        });
    }
    for (k, pl) in p.pillars.iter().enumerate() {
        if let Some(name) = &pl.collision_name {
            out.push(CollisionBody {
                pillar: Some(k),
                collision_name: name.clone(),
                hzc_path: crate::pieces::collision_file(name),
                matrix: pl.matrix,
            });
        }
    }
    out
}

/// What the drop hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropSurface {
    /// The y = 0 ground plane (`trackSceneLoad` step 4).
    Ground,
    /// Body `body` of [`start_bodies`], its triangle `triangle`.
    Mesh { body: usize, triangle: usize },
}

/// The drop's hit (`hits[0]` of `CollisionWorld::castSegment`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropHit {
    pub surface: DropSurface,
    /// The hit point before the lift (fx32 raw, world units).
    pub point: [i32; 3],
    /// The hit's signed distance down from the drop's start point (fx32 raw, world units), within ±10.0 for a
    /// mesh. Negative: the surface is above the start point, which the game accepts (§5.3). For the ground plane
    /// it is a length (never negative).
    pub distance: i32,
}

/// The dropped start (`trackSceneSetStartPoint`): the hit minus 0xB8 in y, or S unchanged without a hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drop {
    /// Where the car is put (fx32 raw, world units).
    pub point: [i32; 3],
    pub hit: Option<DropHit>,
}

/// `intersectSegmentTriangle` (`trimesh_primitive.cpp`): the distance of a hit, or `None`.
fn segment_triangle(
    dir: [i32; 3],
    length: i32,
    e1: [i32; 3],
    e2: [i32; 3],
    d: [i32; 3],
) -> Option<i32> {
    let n = fx::cross(e1, e2);
    let dot = |a: [i32; 3], b: [i32; 3]| -> i64 {
        (0..3).fold(0i64, |s, i| {
            s.wrapping_add(i64::from(a[i]).wrapping_mul(i64::from(b[i])))
        })
    };
    let det = dot(dir, n);
    if det >= -16 {
        return None;
    }
    let ndet = det.wrapping_neg();
    let q = ((1u64 << 56) / (ndet as u64)) as i64;
    let p = |a: i32, b: i32| i64::from(a).wrapping_mul(i64::from(b));
    let r12 = |v: i64| (v.wrapping_add(0x800) >> 12) as i32;
    let qz = r12(p(d[0], e2[1]).wrapping_sub(p(d[1], e2[0])));
    let qx = r12(p(d[1], e2[2]).wrapping_sub(p(d[2], e2[1])));
    let qy = r12(p(d[2], e2[0]).wrapping_sub(p(d[0], e2[2])));
    let u = dot(dir, [qx, qy, qz]).wrapping_neg();
    if u < 0 {
        return None;
    }
    let rz = r12(p(e1[0], d[1]).wrapping_sub(p(e1[1], d[0])));
    let rx = r12(p(e1[1], d[2]).wrapping_sub(p(e1[2], d[1])));
    let ry = r12(p(e1[2], d[0]).wrapping_sub(p(e1[0], d[2])));
    let v = p(dir[2], rz)
        .wrapping_add(p(dir[0], rx).wrapping_add(p(dir[1], ry)))
        .wrapping_neg();
    if v < 0 || u.wrapping_add(v) > ndet {
        return None;
    }
    let w = dot(d, n);
    let lim = i64::from(length).wrapping_mul(ndet) >> 12;
    if w < lim.wrapping_neg() || w > lim {
        return None;
    }
    Some((w.wrapping_mul(q) >> 44) as i32)
}

/// Cells [`drop_start`] visits per mesh at most (the game's loop has no such limit). The ROM's start drops visit
/// at most 17.
pub const MAX_WALK_CELLS: usize = 1 << 16;

/// The drop would go through more than [`MAX_WALK_CELLS`] cells of a mesh, so nobody can say here where the game's car lands. Straight down that cannot happen: with so many cells the game's
/// `VEC_Normalize` gives no direction any more, and it stays in the first one, as [`drop_start`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the grid of a shape under the car has cells far too small to drop the car through them")]
pub struct TooManyCells;

/// `walkGridSegment` (`collision_grid.cpp`): the cells of a unit grid along the segment from `a` to `b` (fx32 cell
/// units), `visit` called for each, `a`'s cell first, until `b`'s cell is reached or the segment's length is
/// passed. Returns whether it ended by itself, i.e. within [`MAX_WALK_CELLS`] cells.
fn walk_cells(a: [i32; 3], b: [i32; 3], mut visit: impl FnMut([i32; 3])) -> bool {
    let delta = fx::sub3(b, a);
    let mut cell = a.map(|v| v >> 12);
    let end = b.map(|v| v >> 12);
    let limit = fx::mag(delta).wrapping_add(4);
    visit(cell);
    // Never fails for i32 components (their squared length cannot wrap to 0).
    let Some(dir) = fx::normalize(delta) else {
        return true;
    };
    let step = dir.map(|d| if d > 0 { 1i32 } else { -1 });
    // Per axis: the distance to the next cell boundary, and between two boundaries.
    let mut t = [i32::MAX; 3];
    let mut dt = [0i64; 3];
    for i in 0..3 {
        if dir[i] != 0 {
            // FX_InvFx64c: 1.0 over the direction with 32 fraction bits.
            let inv = fx::hw_div64(i64::from(fx::ONE) << 32, dir[i]);
            let next = cell[i].wrapping_add(i32::from(dir[i] > 0));
            let gap = next.wrapping_shl(12).wrapping_sub(a[i]);
            t[i] = (inv.wrapping_mul(i64::from(gap)).wrapping_add(1 << 31) >> 32) as i32;
            dt[i] = inv.wrapping_mul(i64::from(step[i])).wrapping_add(0x80000) >> 20;
        }
    }
    let mut visited = 1usize;
    while cell != end && t.iter().any(|&v| v <= limit) {
        if visited >= MAX_WALK_CELLS {
            return false;
        }
        let [tx, ty, tz] = t;
        // The game's comparisons, ties included: x wins a tie with y, z a tie with x; y = z step together, and so
        // do all three.
        let axes = if tx <= ty && tx < tz {
            [true, false, false]
        } else if ty <= tx && ty < tz {
            [false, true, false]
        } else if tz <= tx && tz < ty {
            [false, false, true]
        } else if tx == ty {
            [true, true, tx == tz]
        } else if ty == tz {
            [false, true, true]
        } else {
            [tz == tx, false, tz == tx]
        };
        for i in 0..3 {
            if axes[i] {
                t[i] = i64::from(t[i]).wrapping_add(dt[i]) as i32;
                cell[i] = cell[i].wrapping_add(step[i]);
            }
        }
        visit(cell);
        visited += 1;
    }
    true
}

/// `CollisionMesh::queryTrianglesAlongSegment` for the drop segment from `start` (world space): the triangles of the
/// mesh's grid cells along it, each once, in the order the game collects them (cell by cell, each cell's link
/// chain in order), or every triangle in file order for a mesh without a grid.
fn segment_candidates(
    start: [i32; 3],
    mesh: &Hzc,
    matrix: &Mtx43,
) -> Result<Vec<usize>, TooManyCells> {
    let Some(grid) = &mesh.grid else {
        return Ok((0..mesh.triangles.len()).collect());
    };
    let end = fx::add3(start, DROP_DIRECTION.map(|c| fx::mul(c, DROP_LENGTH)));
    // `TrackPiece::inverseMatrix`: with a zero determinant MTX_Inverse43 writes nothing, leaving the matrix itself.
    let inverse = matrix.inverse().unwrap_or(*matrix);
    // initCollisionGrid: cellsPerUnit = FX_DivFx64c(cellCount, size).
    let per_unit: [i64; 3] = std::array::from_fn(|i| {
        let count = grid.dims[i].wrapping_shl(12) as i32;
        fx::hw_div64(i64::from(count) << 32, grid.size[i])
    });
    let to_cells = |p: [i32; 3]| -> [i32; 3] {
        let q = fx::sub3(inverse.mul_vec43(p), grid.min);
        std::array::from_fn(|i| {
            (per_unit[i]
                .wrapping_mul(i64::from(q[i]))
                .wrapping_add(1 << 31)
                >> 32) as i32
        })
    };
    let mut out = Vec::new();
    let mut have = vec![false; mesh.triangles.len()];
    // A link seen before had its whole chain collected then, so stopping there changes nothing and bounds the
    // work by the number of links (also for a chain with a cycle, which `Hzc::parse` rejects).
    let mut seen = vec![false; grid.links.len()];
    let is_whole = walk_cells(to_cells(start), to_cells(end), |c| {
        // collectCellTriangles compares as u32, so a negative index is outside.
        let Some(cell) = grid.cell_index(c[0] as u32, c[1] as u32, c[2] as u32) else {
            return;
        };
        let mut at = grid.cells.get(cell).copied().unwrap_or(crate::hzc::NONE);
        while at != crate::hzc::NONE {
            let k = usize::from(at);
            let (Some(link), Some(s)) = (grid.links.get(k), seen.get_mut(k)) else {
                break;
            };
            if std::mem::replace(s, true) {
                break;
            }
            let t = usize::from(link.triangle);
            if let Some(h) = have.get_mut(t)
                && !std::mem::replace(h, true)
            {
                out.push(t);
            }
            at = link.next;
        }
    });
    is_whole.then_some(out).ok_or(TooManyCells)
}

/// `TrimeshPrimitive::intersectSegment` for the drop segment: among [`segment_candidates`], the smallest **signed**
/// distance (the first candidate on a tie). Returns (triangle, distance).
fn segment_mesh(
    start: [i32; 3],
    mesh: &Hzc,
    matrix: &Mtx43,
) -> Result<Option<(usize, i32)>, TooManyCells> {
    let mut best: Option<(usize, i32)> = None;
    for t in segment_candidates(start, mesh, matrix)? {
        let vertex = |k: u16| {
            mesh.vertices
                .get(usize::from(k))
                .map(|&v| matrix.mul_vec43(v))
        };
        let Some(tri) = mesh.triangles.get(t) else {
            continue;
        };
        let (Some(a), Some(b), Some(c)) = (vertex(tri[0]), vertex(tri[1]), vertex(tri[2])) else {
            continue;
        };
        let d = fx::sub3(start, a);
        let e1 = fx::sub3(b, a);
        let e2 = fx::sub3(c, a);
        if let Some(dist) = segment_triangle(DROP_DIRECTION, DROP_LENGTH, e1, e2, d)
            && best.is_none_or(|(_, bd)| dist < bd)
        {
            best = Some((t, dist));
        }
    }
    Ok(best)
}

/// `PlaneShape::intersectSegment` for the ground plane (normal (0, 1, 0)).
fn segment_ground(start: [i32; 3]) -> Option<([i32; 3], i32)> {
    let n = [0, fx::ONE, 0];
    let end = fx::add3(start, DROP_DIRECTION.map(|c| fx::mul(c, DROP_LENGTH)));
    let side = |p: [i32; 3]| -> i32 {
        let s = (0..3).fold(0i64, |s, i| {
            s.wrapping_add(i64::from(n[i]).wrapping_mul(i64::from(p[i])))
        });
        (s >> 12) as i32
    };
    let sign = |v: i32| match v.signum() {
        -1 => -0xFFF,
        1 => fx::ONE,
        _ => 0,
    };
    let (d0, d1) = (side(start), side(end));
    if sign(d0) == sign(d1) {
        return None;
    }
    let t = if d1.wrapping_sub(d0) == 0 {
        0
    } else {
        fx::div(d0.wrapping_neg(), d1.wrapping_sub(d0))?
    };
    let v = fx::sub3(end, start).map(|c| fx::mul(c, t));
    Some((fx::add3(start, v), fx::mag(v)))
}

/// §5.3: casts the drop segment from `point` through the start's collision world, `meshes` in `addShape` order
/// (the start piece, then its pillars; see [`start_bodies`]). Shapes are tested last-added first and the first
/// one hit gives `hits[0]` (`CollisionWorld::castSegment`); the ground plane was added before them all.
///
/// Within a mesh the candidates are the triangles of the mesh's own grid cells along the segment
/// (`queryTrianglesAlongSegment`), or every triangle when the mesh has no grid.
///
/// # Errors
/// [`TooManyCells`]: only a hostile mesh, or a start point far outside it. **Never another place than the game's.**
pub fn drop_start(point: [i32; 3], meshes: &[(Mtx43, &Hzc)]) -> Result<Drop, TooManyCells> {
    for (k, (m, mesh)) in meshes.iter().enumerate().rev() {
        if let Some((triangle, distance)) = segment_mesh(point, mesh, m)? {
            let hit = fx::add3(point, DROP_DIRECTION.map(|c| fx::mul(c, distance)));
            return Ok(lifted(
                hit,
                DropHit {
                    surface: DropSurface::Mesh { body: k, triangle },
                    point: hit,
                    distance,
                },
            ));
        }
    }
    Ok(match segment_ground(point) {
        Some((hit, distance)) => lifted(
            hit,
            DropHit {
                surface: DropSurface::Ground,
                point: hit,
                distance,
            },
        ),
        None => Drop { point, hit: None },
    })
}

fn lifted(hit: [i32; 3], h: DropHit) -> Drop {
    let mut p = hit;
    p[1] = p[1].wrapping_sub(DROP_LIFT);
    Drop {
        point: p,
        hit: Some(h),
    }
}

/// The start matrix (`trackSceneSetStartPoint`): `mtxBasisFromDirection(point, D, (0, 1, 0))`, with D.y first
/// multiplied by −0xFFF as an integer when it is not 0. Every player's car gets it (`Player::reset`).
pub fn start_matrix(point: [i32; 3], direction: [i32; 3]) -> Option<Mtx43> {
    let mut d = direction;
    if d[1] != 0 {
        d[1] = d[1].wrapping_mul(-0xFFF);
    }
    fx::basis_from_direction(point, d, [0, fx::ONE, 0])
}

/// `Chase1Camera`'s parameters (`Chase1Camera::loadConfig`, §5.5), fx32 raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chase1Params {
    /// Eye height above the car (fx32 raw, world units).
    pub height: i32,
    /// Eye distance behind the car (fx32 raw, world units).
    pub distance: i32,
    /// Vertical field of view (fx32 raw, degrees).
    pub fov: i32,
    /// Divisor of the per-frame turn towards the car's forward (fx32 raw, no unit).
    pub direction_damp: i32,
    /// The same in the air (fx32 raw, no unit).
    pub direction_damp_in_air: i32,
    /// Divisor of the per-frame turn towards the car's up (fx32 raw, no unit).
    pub up_damp: i32,
    /// Factor that pulls the up vector to the vertical (fx32 raw, no unit).
    pub roll_damp: i32,
    /// Cap of the distance at speed, as a multiple of `distance` (fx32 raw, no unit).
    pub distance_multiplier: i32,
    /// How far ahead of the eye the target is (fx32 raw, world units).
    pub look_at_offset: i32,
}

impl Default for Chase1Params {
    /// The constructor's values (`Chase1Camera::Chase1Camera`), kept when `config/cameras` has no entry.
    fn default() -> Self {
        Self {
            height: 0x2A00,
            distance: 0x6333,
            fov: 0x32000,
            direction_damp: 0xA000,
            direction_damp_in_air: 0x9B000,
            up_damp: 0x2000,
            roll_damp: 0,
            distance_multiplier: 0x1266,
            look_at_offset: 0x4800,
        }
    }
}

/// Reads `Chase1Camera`'s keys for `env` from an evaluated `config/cameras`: the entry of table `cameras` whose
/// key equals the environment's short name ignoring case (the last one in `lua_next` order wins); a key missing
/// from a found entry reads 0, as `getNumber` does.
pub fn read_chase1_params(ev: &Evaluated, env: Environment) -> Result<Chase1Params, TrackError> {
    let schema = |at: &str, reason: String| TrackError::Schema {
        path: CAMERAS_PATH.into(),
        at: at.into(),
        reason,
    };
    let mut p = Chase1Params::default();
    let Some(Value::Table(t)) = ev.global(b"cameras") else {
        return Ok(p);
    };
    let want = env_short(env);
    for (k, v) in ev.entries(t) {
        let Value::String(key) = k else { continue };
        if !ev.str(key).eq_ignore_ascii_case(want.as_bytes()) {
            continue;
        }
        let Value::Table(entry) = v else {
            return Err(schema(
                &format!("cameras.{want}"),
                format!("is a {}, expected a table", v.type_name()),
            ));
        };
        let get = |name: &str| -> Result<i32, TrackError> {
            let mut out = 0;
            for (ek, ev_) in ev.entries(entry) {
                if let Value::String(s) = ek
                    && ev.str(s) == name.as_bytes()
                {
                    out = match ev_ {
                        Value::Number(n) => n,
                        Value::Nil => 0,
                        other => {
                            return Err(schema(
                                &format!("cameras.{want}.{name}"),
                                format!("is a {}, expected a number", other.type_name()),
                            ));
                        }
                    };
                }
            }
            Ok(out)
        };
        p = Chase1Params {
            height: get("Chase1Height")?,
            distance: get("Chase1Distance")?,
            fov: get("Chase1FOV")?,
            direction_damp: get("Chase1DirectionDamp")?,
            direction_damp_in_air: get("Chase1DirectionDampInAir")?,
            up_damp: get("Chase1UpDamp")?,
            roll_damp: get("Chase1RollDamp")?,
            distance_multiplier: get("Chase1DistanceMultiplier")?,
            look_at_offset: get("Chase1LookAtOffset")?,
        };
    }
    Ok(p)
}

/// A camera pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraPose {
    /// fx32 raw, world units.
    pub eye: [i32; 3],
    /// fx32 raw, world units.
    pub target: [i32; 3],
    /// The camera's up vector (fx32 raw, a unit vector up to rounding).
    pub up: [i32; 3],
    /// The camera's **world** matrix (`mtxLookAt(eye, target, up)`), not a view matrix: row 0 = up × forward, which
    /// points to the camera's **left**, row 1 up, row 2 forward, row 3 the eye.
    pub matrix: Mtx43,
    /// Vertical field of view (fx32 raw, degrees).
    pub fov: i32,
}

/// `vector / d` of `FxVec3` (`* FX_Inv(d)`): 0 for a zero vector whatever `d` is.
fn div3(v: [i32; 3], d: i32) -> Option<[i32; 3]> {
    if v == [0; 3] {
        return Some([0; 3]);
    }
    let inv = fx::div(fx::ONE, d)?;
    Some(fx::scale3(v, inv))
}

/// `Chase1Camera::reset` then its first `update` for a car at rest with world matrix `car` (row 1 up, row 2
/// forward, row 3 position), on the ground, not reversing (§5.5). `reset` clears `initialized`, so the update first
/// takes the camera's forward and up from the car, then damps up towards the car's up with x and z halved. `None` when a normalisation or division fails.
pub fn chase1_at_rest(p: &Chase1Params, car: &Mtx43) -> Option<CameraPose> {
    let fwd = car.m[2];
    let target_up = car.m[1];
    let pos = car.m[3];
    // !initialized: forwardDir = the car's forward, upDir = the car's up. The damped step of forwardDir is then 0.
    let forward = fx::normalize(fwd)?;
    // up: x and z halved, normalised (not upside down: up.y ≥ −0x132 or on the ground).
    let mut up = target_up;
    up[0] /= 2;
    up[2] /= 2;
    let up = fx::normalize(up)?;
    let mut up_dir = target_up;
    up_dir = fx::add3(up_dir, div3(fx::sub3(up, up_dir), p.up_damp)?);
    up_dir = fx::normalize(up_dir)?;
    if p.roll_damp != 0 {
        let [x, y, z] = up_dir;
        let dx = p.roll_damp.wrapping_mul(x.wrapping_neg());
        let dy = p.roll_damp.wrapping_mul(fx::ONE.wrapping_sub(y));
        let dz = p.roll_damp.wrapping_mul(z.wrapping_neg());
        up_dir = [
            x.wrapping_add(dx >> 12),
            y.wrapping_add(dy >> 12),
            z.wrapping_add(dz >> 12),
        ];
    }
    // Speed 0: wanted distance = distance, capped at distance × multiplier; current starts at distance.
    let mut wanted = p.distance;
    let max = fx::mul(p.distance, p.distance_multiplier);
    if wanted > max {
        wanted = max;
    }
    let current = p
        .distance
        .wrapping_add(fx::mul(wanted.wrapping_sub(p.distance), 0x100));
    // reverseSwing 0: the rotation about upDir is the table's (0, 4096) pair.
    let (s, c) = fx::sin_cos_folded(0)?;
    let rot = Mtx43::rot_axis(up_dir, s, c);
    let behind = rot.mul_vec33(fx::scale3(forward, current.wrapping_neg()));
    let off = fx::add3(behind, fx::scale3(up_dir, p.height));
    let mut eye = fx::add3(pos, off);
    let ahead = rot.mul_vec33(fx::scale3(forward, p.look_at_offset));
    let mut look = fx::add3(eye, ahead);
    if look[1] < CAMERA_MIN_TARGET_Y {
        look[1] = CAMERA_MIN_TARGET_Y;
    }
    if eye[1] < CAMERA_MIN_EYE_Y {
        let len = fx::mag(fx::sub3(look, eye));
        let n = fx::normalize([
            look[0].wrapping_sub(eye[0]),
            look[1].wrapping_sub(CAMERA_MIN_EYE_Y),
            look[2].wrapping_sub(eye[2]),
        ])?;
        eye = fx::sub3(look, fx::scale3(n, len));
    }
    let matrix = fx::look_at(eye, look, up_dir)?;
    Some(CameraPose {
        eye,
        target: look,
        up: up_dir,
        matrix,
        fov: p.fov,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_plane_drop() {
        let d = drop_start([0, 0x2000, 0], &[]).unwrap();
        let h = d.hit.unwrap();
        assert_eq!(h.surface, DropSurface::Ground);
        // The game's plane arithmetic (FX_Div of the sides, then FX_Mul) lands 4 raw units above y = 0.
        assert_eq!(h.point[1], 4);
        assert_eq!(d.point[1], 4 - DROP_LIFT);
        // Out of reach: start 20 units up.
        assert_eq!(drop_start([0, 20 << 12, 0], &[]).unwrap().hit, None);
    }

    /// Along one axis there is an end before the limit. Through more cells than that the walk is refused, never cut short in silence.
    #[test]
    fn a_walk_through_too_many_cells_is_told() {
        let walk = |to: [i32; 3]| {
            let mut n = 0;
            (walk_cells([0; 3], to.map(|c| c << 12), |_| n += 1), n)
        };
        assert_eq!(walk([0, -30, 0]), (true, 31));
        // Its direction is rounded, so a long one ends a little early, as in the game.
        let (is_whole, n) = walk([0, -65_000, 0]);
        assert!(is_whole && (60_000..65_002).contains(&n), "{n}");
        // Its length is more than `VEC_Normalize` can take: the first cell alone, as in the game.
        assert_eq!(walk([0, -245_760, 0]), (true, 1));
        assert_eq!(walk([0, -46_000, 45_000]), (false, MAX_WALK_CELLS));
    }

    #[test]
    fn triangle_below_is_hit() {
        // An upward-facing triangle at y = 1 under the start at y = 3.
        let e1 = [0, 0, 8 << 12];
        let e2 = [8 << 12, 0, 0];
        let d = [1 << 12, 2 << 12, 1 << 12];
        let dist = segment_triangle(DROP_DIRECTION, DROP_LENGTH, e1, e2, d).unwrap();
        assert!((dist - (2 << 12)).abs() <= 2, "{dist}");
        // Facing down: no hit.
        assert_eq!(
            segment_triangle(DROP_DIRECTION, DROP_LENGTH, e2, e1, d),
            None
        );
    }

    #[test]
    fn camera_behind_a_car_facing_minus_z() {
        let car = start_matrix([0, 0x1000, 0], [0, 0, -0xFFF]).unwrap();
        assert_eq!(car.m[2], [0, 0, -fx::ONE]);
        let pose = chase1_at_rest(&Chase1Params::default(), &car).unwrap();
        assert!(pose.eye[2] > 0, "{pose:?}");
        assert!(pose.target[2] < pose.eye[2]);
    }
}
