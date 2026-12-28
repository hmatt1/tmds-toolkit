//! What is the same for every car on a track (`docs/formats/collision.md` 2, 9): the pieces, every collision mesh already moved to
//! its place, the grid, the checkpoint planes and the places a car is put back to. Nothing here changes after loading.

mod carry;

use std::collections::HashMap;

use tmds_core::ghosts::TrackLayout;
use tmds_core::hzc::Hzc;
use tmds_core::pieces::{Catalog, Environment, Role, collision_file};
use tmds_core::tracks::{
    Mtx43, Placement, ShapeSource, Track, TrackKind, TrackLibrary, TriggerKind, drop_start,
    start_matrix, start_point,
};
use tmds_core::vfs::Vfs;

use crate::SetupError;
use crate::math::{Frame, ONE, Vec3, cross, dot, length, mul, mul_wide, quotient, sub, unit};

/// Cells of the track's grid along each axis.
pub const GRID: i32 = 20;
/// An empty cell of the grid.
pub const NO_PIECE: u8 = 0xFF;
/// The most checkpoints and finish lines a track may have here. The most of a built-in track is far below.
pub const MAX_TRIGGERS: usize = 64;
/// The most triangles a mesh may have here (the largest of the game has a few hundred).
pub const MAX_TRIANGLES: usize = 2048;

/// A triangle of a mesh in its place in the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Triangle {
    pub corner: Vec3,
    /// To the second and to the third corner.
    pub edges: [Vec3; 2],
    /// The cross product of the edges, which the rays are tested against.
    pub cross: Vec3,
    /// The unit normal a hit reports, cut to 16 bits as the game stores it.
    pub normal: Vec3,
    /// The surface number, -1 when the mesh has no materials.
    pub surface: i32,
}

/// The grid of a mesh file: which triangles are near a place. Queries go through it, so it also decides the order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MeshGrid {
    cells: [i32; 3],
    origin: Vec3,
    /// Cells per unit, with 32 more fraction bits.
    per_unit: [i64; 3],
    /// Where each cell's triangles begin in `triangles`; one more entry than cells.
    first: Vec<u32>,
    triangles: Vec<u16>,
}

/// A mesh as in its file, for making a [`TrackMap`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mesh {
    vertices: Vec<Vec3>,
    triangles: Vec<[u16; 3]>,
    surfaces: Vec<i32>,
    /// `None`: every triangle is offered, in the file's order.
    grid: Option<MeshGrid>,
}

impl Mesh {
    /// A mesh without a grid. `surfaces`: one number per triangle.
    pub fn new(
        vertices: Vec<Vec3>,
        triangles: Vec<[u16; 3]>,
        surfaces: Vec<i32>,
    ) -> Result<Self, SetupError> {
        let mesh = Self {
            vertices,
            triangles,
            surfaces,
            grid: None,
        };
        mesh.check()?;
        Ok(mesh)
    }

    pub fn from_file(file: &Hzc) -> Result<Self, SetupError> {
        let grid = file.grid.as_ref().map(|g| {
            let mut first = Vec::with_capacity(g.cells.len() + 1);
            let mut triangles = Vec::new();
            for cell in 0..g.cells.len() {
                first.push(triangles.len() as u32);
                triangles.extend(g.cell_triangles(cell));
            }
            first.push(triangles.len() as u32);
            MeshGrid {
                cells: g.dims.map(|d| d as i32),
                origin: g.min,
                per_unit: std::array::from_fn(|i| {
                    let cells = g.dims[i].wrapping_shl(12) as i32;
                    quotient(i64::from(cells) << 32, g.size[i])
                }),
                first,
                triangles,
            }
        });
        let mesh = Self {
            vertices: file.vertices.clone(),
            triangles: file.triangles.clone(),
            surfaces: (0..file.triangles.len())
                .map(|t| {
                    if file.materials.is_empty() {
                        -1
                    } else {
                        file.surfaces.get(t).map_or(-1, |&s| i32::from(s))
                    }
                })
                .collect(),
            grid,
        };
        mesh.check()?;
        Ok(mesh)
    }

    fn check(&self) -> Result<(), SetupError> {
        let bad = |why: &str| Err(SetupError::Mesh(why.into()));
        let n = self.triangles.len();
        if n > MAX_TRIANGLES {
            return bad("too many triangles");
        }
        if self.surfaces.len() != n {
            return bad("one surface per triangle is needed");
        }
        let in_range = |&v: &u16| usize::from(v) < self.vertices.len();
        if !self.triangles.iter().flatten().all(in_range) {
            return bad("a triangle's corner does not exist");
        }
        if let Some(g) = &self.grid
            && !g.triangles.iter().all(|&t| usize::from(t) < n)
        {
            return bad("the grid names a triangle that does not exist");
        }
        Ok(())
    }

    /// `CollisionMesh::transformFromOriginal`: the triangles moved to `place`.
    fn moved_to(&self, place: &Frame) -> Vec<Triangle> {
        let vertices: Vec<Vec3> = self.vertices.iter().map(|&v| place.place(v)).collect();
        self.triangles
            .iter()
            .zip(&self.surfaces)
            .map(|(t, &surface)| {
                let [a, b, c] = t.map(|k| vertices[usize::from(k)]);
                let edges = [sub(b, a), sub(c, a)];
                let cross = cross(edges[0], edges[1]);
                Triangle {
                    corner: a,
                    edges,
                    cross,
                    normal: unit(cross).map(|c| i32::from(c as i16)),
                    surface,
                }
            })
            .collect()
    }
}

/// Something of a piece that can be hit: its own mesh, or one of its pillars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// Index into [`TrackMap::pieces`].
    pub piece: u8,
    /// `None` for the piece itself.
    pub pillar: Option<u8>,
    /// Bodies with the same number share one mesh in the game's memory (collision.md 2.1).
    pub mesh_name: u16,
    pub place: Frame,
    undo: Frame,
    mesh: u16,
    pub triangles: Vec<Triangle>,
}

/// A piece of the track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub id: u8,
    /// Its own cell of the grid: x, y, z.
    pub cell: [i32; 3],
    /// Its bodies: the piece, then its pillars.
    pub bodies: std::ops::Range<u16>,
    /// Where a car is put when it starts or respawns here. Only for start and checkpoint pieces.
    pub respawn: Option<Frame>,
    /// Stadium's rings (0x80, 0x81) count as a checkpoint, but do not move the respawn point.
    pub is_ring: bool,
    /// Its column in a ghost's table of times. The start piece of a track with laps has one too, the last.
    pub checkpoint_number: Option<u8>,
}

/// A checkpoint or finish line: a rectangle in space (`TriggerPlane`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trigger {
    pub kind: TriggerKind,
    pub piece: u8,
    pub centre: Vec3,
    pub normal: Vec3,
    distance: i32,
    radius: i32,
    undo: Frame,
}

impl Trigger {
    /// A checkpoint, not a finish line.
    pub fn is_checkpoint(&self) -> bool {
        matches!(self.kind, TriggerKind::Checkpoint { .. })
    }

    /// From the trigger's matrix: left and up as long as the rectangle is wide and high.
    pub fn new(kind: TriggerKind, piece: u8, place: &Frame) -> Self {
        let normal = unit(place.forward);
        let half = |v: Vec3| mul(length(v), ONE / 2);
        Self {
            kind,
            piece,
            centre: place.position,
            normal,
            distance: dot(normal, place.position).wrapping_neg(),
            radius: length([half(place.left), half(place.up), 0]),
            undo: undo_scaled(place),
        }
    }

    /// On which side of the plane a point is: -1, 0 or 1.
    #[inline]
    pub fn side(&self, point: Vec3) -> i8 {
        self.distance.wrapping_add(dot(self.normal, point)).signum() as i8
    }

    /// Whether a point is close to the centre and inside the rectangle, whatever its side.
    #[inline]
    pub fn contains(&self, point: Vec3) -> bool {
        // 0.55, a little more than half.
        const HALF: i32 = 2253;
        if length(sub(self.centre, point)) > self.radius {
            return false;
        }
        let q = self.undo.place(point);
        q[0] > -HALF && q[0] < HALF && q[1] > -HALF && q[1] < HALF
    }
}

/// The game's own matrix inverse for triggers (`mtxInvert43`), which first makes the longest row's length 1. `LEVEL` for a matrix
/// that is almost singular.
fn undo_scaled(m: &Frame) -> Frame {
    let rows = [m.left, m.up, m.forward];
    let longest = rows.iter().map(|&r| dot(r, r)).max().unwrap_or(0);
    // FX_Sqrt.
    let size = if longest < 0 {
        0
    } else {
        ((((longest as u64) << 32).isqrt() + 0x200) >> 10) as i32
    };
    if size < 4 {
        return Frame::LEVEL;
    }
    let inverse_size = crate::math::div(ONE, size);
    let [a, b, c] = rows.map(|r| crate::math::scale(r, inverse_size));
    let minor = |p: i32, q: i32, r: i32, s: i32| mul(p, q).wrapping_sub(mul(r, s));
    let first = [
        minor(b[1], c[2], c[1], b[2]),
        minor(b[2], c[0], b[0], c[2]),
        minor(b[0], c[1], c[0], b[1]),
    ];
    let determinant = mul(a[0], first[0])
        .wrapping_add(mul(a[1], first[1]))
        .wrapping_add(mul(a[2], first[2]));
    if determinant.wrapping_abs() < 4 {
        return Frame::LEVEL;
    }
    let k = crate::math::div(inverse_size, determinant);
    let row = |v: Vec3| crate::math::scale(v, k);
    let left = row([
        first[0],
        minor(c[1], a[2], a[1], c[2]),
        minor(a[1], b[2], b[1], a[2]),
    ]);
    let up = row([
        first[1],
        minor(a[0], c[2], c[0], a[2]),
        minor(b[0], a[2], a[0], b[2]),
    ]);
    let forward = row([
        first[2],
        minor(c[0], a[1], a[0], c[1]),
        minor(a[0], b[1], b[0], a[1]),
    ]);
    let t = m.position;
    let position = std::array::from_fn(|i| {
        mul(left[i], t[0])
            .wrapping_neg()
            .wrapping_sub(mul(up[i], t[1]))
            .wrapping_sub(mul(forward[i], t[2]))
    });
    Frame {
        left,
        up,
        forward,
        position,
    }
}

/// One piece for [`TrackMap::from_parts`].
#[derive(Debug, Clone, Default)]
pub struct PieceParts {
    pub id: u8,
    pub cell: [i32; 3],
    /// Every cell of the track's grid it fills, its pillars' included.
    pub cells: Vec<[i32; 3]>,
    /// The piece's mesh, then its pillars': the shared mesh's name, the index into the meshes, and the place.
    pub bodies: Vec<(String, usize, Frame)>,
    pub respawn: Option<Frame>,
    pub is_ring: bool,
    pub checkpoint_number: Option<u8>,
}

/// Which track a map was made of, for the ghosts driven on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackId {
    pub layout: TrackLayout,
    /// The name of a built-in track.
    pub name: Option<String>,
    /// A platform track: the respawns count, not the time.
    pub is_platform: bool,
    /// Which of the game's balloons a car can drive on, 0 to 2; 0 when it has none, or one with a shape of one's own.
    pub balloon: u8,
}

impl TrackId {
    pub fn of(track: &Track) -> Self {
        Self {
            layout: TrackLayout::of(track),
            name: track
                .source
                .as_custom()
                .is_none()
                .then(|| track.source.name()),
            is_platform: track.source.kind == TrackKind::Platform,
            balloon: track.placement.balloon_driven_on(),
        }
    }
}

/// A track made of parts, by hand or from the game's files.
#[derive(Debug, Clone)]
pub struct TrackParts {
    pub environment: Environment,
    /// With 0 on a track with laps they are counted down from 0, so it never ends (`RaceState::onFinishLine`).
    pub laps: u8,
    /// The start piece is a line that also ends each lap.
    pub multilap: bool,
    /// Checkpoints to pass, the multilap start included.
    pub checkpoint_count: u8,
    /// Later pieces win where two fill the same cell.
    pub pieces: Vec<PieceParts>,
    pub meshes: Vec<Mesh>,
    /// Finish lines first, then checkpoints, as the game tests them.
    pub triggers: Vec<Trigger>,
    /// Index of the start piece.
    pub start: usize,
    /// `None` for a track that no ghost can name.
    pub id: Option<TrackId>,
}

/// A track to drive on. See the module's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackMap {
    pub environment: Environment,
    pub laps: i32,
    pub multilap: bool,
    pub checkpoint_count: u32,
    /// Where the car starts, and where Y puts it.
    pub start: u8,
    /// The ground everywhere at height 0: grass, or sand in the Desert.
    pub ground_surface: i32,
    pub pieces: Vec<Piece>,
    pub bodies: Vec<Body>,
    pub triggers: Vec<Trigger>,
    /// Whoever changes something of a map by hand has to make this `None`.
    pub id: Option<TrackId>,
    meshes: Vec<Mesh>,
    /// Piece by cell, `[y][x][z]`.
    grid: Vec<u8>,
}

impl TrackMap {
    pub fn from_parts(parts: TrackParts) -> Result<Self, SetupError> {
        let bad = |why: String| SetupError::Track(why);
        if parts.pieces.len() >= usize::from(NO_PIECE) {
            return Err(bad(format!("{} pieces", parts.pieces.len())));
        }
        if parts.triggers.len() > MAX_TRIGGERS {
            return Err(bad(format!(
                "{} checkpoints and finish lines, at most {MAX_TRIGGERS} are supported",
                parts.triggers.len()
            )));
        }
        let mut names: HashMap<String, u16> = HashMap::new();
        let mut grid = vec![NO_PIECE; (GRID * GRID * GRID) as usize];
        let mut pieces = Vec::with_capacity(parts.pieces.len());
        let mut bodies: Vec<Body> = Vec::new();
        for (i, p) in parts.pieces.iter().enumerate() {
            let piece = i as u8;
            for &[x, y, z] in &p.cells {
                let at = cell_index(x, y, z)
                    .ok_or_else(|| bad(format!("piece {i} lies outside the grid")))?;
                grid[at] = piece;
            }
            if p.bodies.is_empty() || p.bodies.len() > 5 {
                return Err(bad(format!(
                    "piece {i} has {} meshes, not one and up to four pillars",
                    p.bodies.len()
                )));
            }
            let first = bodies.len() as u16;
            for (k, (name, mesh, place)) in p.bodies.iter().enumerate() {
                let next = names.len() as u16;
                let file = parts
                    .meshes
                    .get(*mesh)
                    .ok_or_else(|| bad(format!("piece {i}: no mesh {mesh}")))?;
                bodies.push(Body {
                    piece,
                    pillar: k.checked_sub(1).map(|k| k as u8),
                    mesh_name: *names.entry(name.to_ascii_lowercase()).or_insert(next),
                    place: *place,
                    undo: place.undone(),
                    mesh: *mesh as u16,
                    triangles: file.moved_to(place),
                });
            }
            pieces.push(Piece {
                id: p.id,
                cell: p.cell,
                bodies: first..bodies.len() as u16,
                respawn: p.respawn,
                is_ring: p.is_ring,
                checkpoint_number: p.checkpoint_number,
            });
        }
        for t in &parts.triggers {
            let piece = pieces
                .get(usize::from(t.piece))
                .ok_or_else(|| bad("a trigger without its piece".into()))?;
            if matches!(t.kind, TriggerKind::Checkpoint { .. })
                && piece.respawn.is_none()
                && !piece.is_ring
            {
                return Err(bad(format!(
                    "checkpoint piece {} has no respawn place",
                    t.piece
                )));
            }
        }
        match pieces.get(parts.start) {
            None => return Err(SetupError::NoStart),
            Some(p) if p.respawn.is_none() => return Err(SetupError::NoStart),
            Some(_) => {}
        }
        Ok(Self {
            environment: parts.environment,
            laps: i32::from(parts.laps),
            multilap: parts.multilap,
            checkpoint_count: u32::from(parts.checkpoint_count),
            start: parts.start as u8,
            ground_surface: if parts.environment == Environment::Desert {
                3
            } else {
                1
            },
            pieces,
            bodies,
            triggers: parts.triggers,
            id: parts.id,
            meshes: parts.meshes,
            grid,
        })
    }

    /// A placed track. `mesh` gives a collision file by its path in the game's file system. The shapes of one's own are in the track.
    pub fn new(
        track: &Track,
        catalog: &Catalog,
        mesh: &mut dyn FnMut(&str) -> Result<Hzc, SetupError>,
    ) -> Result<Self, SetupError> {
        let placement = &track.placement;
        let start = placement.start.ok_or(SetupError::NoStart)?;
        let mut by_path: HashMap<String, usize> = HashMap::new();
        let mut files: Vec<Hzc> = Vec::new();
        let mut meshes: Vec<Mesh> = Vec::new();
        let mut pieces = Vec::with_capacity(placement.pieces.len());
        // `start_point` answers for the placement's start piece; asked for each piece in turn.
        let mut asked: Placement = placement.clone();
        for (i, p) in placement.pieces.iter().enumerate() {
            let names = std::iter::once((&p.collision_name, p.matrix))
                .chain(p.pillars.iter().map(|l| (&l.collision_name, l.matrix)));
            let mut bodies = Vec::new();
            for (name, matrix) in names {
                let name = name.as_ref().ok_or_else(|| {
                    SetupError::Track(format!(
                        "piece {i}: more than nine neighbours of its kind, which the game cannot load"
                    ))
                })?;
                // Without the variant for neighbours. An own kind's shape has a name of its own, also where that is the game's.
                let key = collision_file(name).to_ascii_lowercase();
                let at = match by_path.get(&key) {
                    Some(&at) => at,
                    None => {
                        let file = match placement.shape_source(name) {
                            ShapeSource::Own(shape) => shape.mesh().clone(),
                            ShapeSource::Game(path) => mesh(&path)?,
                        };
                        meshes.push(Mesh::from_file(&file)?);
                        files.push(file);
                        by_path.insert(key, files.len() - 1);
                        files.len() - 1
                    }
                };
                bodies.push((name.clone(), at, Frame::from(matrix)));
            }
            let respawn = if i == start || p.has_role(Role::Checkpoint) {
                asked.start = Some(i);
                let point = start_point(&asked, catalog)
                    .map_err(|e| SetupError::Track(e.to_string()))?
                    .ok_or(SetupError::NoStart)?;
                // Only this piece can be hit. Of its bodies with one mesh, the last one enabled holds it.
                let shapes: Vec<(Mtx43, &Hzc)> = bodies
                    .iter()
                    .map(|(name, at, _)| {
                        let holder = bodies
                            .iter()
                            .rev()
                            .find(|(n, _, _)| n.eq_ignore_ascii_case(name))
                            .map_or(Frame::LEVEL, |b| b.2);
                        (Mtx43::from(holder), &files[*at])
                    })
                    .collect();
                let dropped = drop_start(point.point, &shapes)
                    .map_err(|e| SetupError::Track(format!("piece {i}: {e}")))?;
                Some(Frame::from(
                    start_matrix(dropped.point, point.direction).ok_or_else(|| {
                        SetupError::Track(format!("piece {i}: no direction to start in"))
                    })?,
                ))
            } else {
                None
            };
            pieces.push(PieceParts {
                id: p.id,
                cell: p.grid_pos.map(i32::from),
                // Filled below from the finished grid, where a later piece may have taken a cell.
                cells: Vec::new(),
                bodies,
                respawn,
                is_ring: placement.environment == Environment::Stadium
                    && matches!(p.id, 0x80 | 0x81),
                checkpoint_number: p.checkpoint_number,
            });
        }
        let n = GRID as usize;
        for (at, &piece) in placement.grid.cells.iter().enumerate() {
            if let Some(p) = pieces.get_mut(usize::from(piece)) {
                let (y, x, z) = (at / (n * n), at / n % n, at % n);
                p.cells.push([x as i32, y as i32, z as i32]);
            }
        }
        let triggers = placement
            .triggers
            .iter()
            .map(|t| Trigger::new(t.kind, t.piece as u8, &Frame::from(t.matrix)))
            .collect();
        Self::from_parts(TrackParts {
            environment: placement.environment,
            laps: track.table.lap_count,
            multilap: placement.pieces[start].has_role(Role::Multilap),
            checkpoint_count: placement.checkpoint_count,
            pieces,
            meshes,
            triggers,
            start,
            id: Some(TrackId::of(track)),
        })
    }

    /// A placed track of the game, with its collision files.
    pub fn load(vfs: &Vfs<'_>, library: &TrackLibrary, track: &Track) -> Result<Self, SetupError> {
        Self::new(track, &library.catalog, &mut |path| {
            let fail = |e: String| SetupError::File(path.to_owned(), e);
            let bytes = vfs.read_path(path).map_err(|e| fail(e.to_string()))?;
            Hzc::parse(&bytes).map_err(|e| fail(e.to_string()))
        })
    }

    /// The first 8 bytes of a SHA-1 over every collision mesh in use, and which body uses which (`docs/formats/studio-ghost.md` 2.6). The
    /// places are not in it: they follow from the layout.
    pub fn meshes_fingerprint(&self) -> u64 {
        let mut v: Vec<i32> = vec![self.bodies.len() as i32];
        v.extend(self.bodies.iter().map(|b| i32::from(b.mesh)));
        for m in &self.meshes {
            v.push(m.vertices.len() as i32);
            v.extend(m.vertices.iter().flatten());
            v.push(m.triangles.len() as i32);
            v.extend(m.triangles.iter().flatten().map(|&c| i32::from(c)));
            v.extend(&m.surfaces);
            let Some(g) = &m.grid else {
                v.push(0);
                continue;
            };
            v.push(1);
            v.extend(g.cells);
            v.extend(g.origin);
            v.extend(
                g.per_unit
                    .iter()
                    .flat_map(|&p| [p as i32, (p >> 32) as i32]),
            );
            v.extend(g.first.iter().map(|&n| n as i32));
            v.extend(g.triangles.iter().map(|&n| i32::from(n)));
        }
        crate::car::short_hash(b"tmds-meshes-1\0", v)
    }

    /// The piece in a cell of the grid, `None` for an empty cell or one outside.
    #[inline]
    pub fn piece_at(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        cell_index(x, y, z)
            .map(|i| self.grid[i])
            .filter(|&p| p != NO_PIECE)
    }

    /// `collisionMeshQueryBox` (collision.md 4.2): calls `each` for the triangles of a body near the box from `low` to `high`,
    /// each once, in the game's order.
    #[inline]
    pub(crate) fn triangles_near(
        &self,
        body: &Body,
        low: Vec3,
        high: Vec3,
        mut each: impl FnMut(u16),
    ) {
        let mesh = &self.meshes[usize::from(body.mesh)];
        let Some(grid) = &mesh.grid else {
            (0..mesh.triangles.len() as u16).for_each(each);
            return;
        };
        let (a, b) = (body.undo.place(low), body.undo.place(high));
        let mut from = [0; 3];
        let mut to = [0; 3];
        for i in 0..3 {
            let cell = |v: i32| {
                let c = mul_wide(v.wrapping_sub(grid.origin[i]), grid.per_unit[i]) >> 12;
                // A mesh far away still offers the triangles of its border cells.
                c.clamp(0, grid.cells[i] - 1)
            };
            from[i] = cell(a[i].min(b[i]));
            to[i] = cell(a[i].max(b[i]));
        }
        let mut seen = [0u64; MAX_TRIANGLES / 64];
        for y in from[1]..=to[1] {
            for x in from[0]..=to[0] {
                for z in from[2]..=to[2] {
                    let at = (x + (y + z * grid.cells[1]) * grid.cells[0]) as usize;
                    let (Some(&first), Some(&last)) = (grid.first.get(at), grid.first.get(at + 1))
                    else {
                        continue;
                    };
                    for &t in &grid.triangles[first as usize..last as usize] {
                        let (word, bit) = (usize::from(t / 64), 1u64 << (t % 64));
                        if seen[word] & bit == 0 {
                            seen[word] |= bit;
                            each(t);
                        }
                    }
                }
            }
        }
    }
}

#[inline]
fn cell_index(x: i32, y: i32, z: i32) -> Option<usize> {
    let inside = |v: i32| (0..GRID).contains(&v);
    (inside(x) && inside(y) && inside(z)).then(|| ((y * GRID + x) * GRID + z) as usize)
}
