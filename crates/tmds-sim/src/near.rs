//! Which pieces can be hit right now, and in which order (`docs/formats/collision.md` 1, 3). This is a car's own: it depends on the
//! way it has driven.

use tmds_core::tracks::fx;

use crate::Stop;
use crate::map::{GRID, NO_PIECE, TrackMap};
use crate::math::{Vec3, add, div, scale, unit};

/// Five pieces with four pillars each.
pub const MAX_SHAPES: usize = 25;

/// A mesh that can be hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shape {
    /// Index into [`TrackMap::bodies`].
    pub body: u16,
    /// The body whose place the mesh has. Another one than `body` when a piece enabled later shares the mesh.
    pub placed_as: u16,
}

const NO_SHAPE: Shape = Shape {
    body: u16::MAX,
    placed_as: u16::MAX,
};

/// The pieces near the car. The ground plane is not in the list: it is always there and always tested last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NearPieces {
    /// The five slots, [`NO_PIECE`] when empty. Their order decides the order of the shapes.
    pub slots: [u8; 5],
    /// The piece last found ahead of the car, or [`NO_PIECE`]. It survives a restart.
    pub current: u8,
    shape_count: u8,
    shapes: [Shape; MAX_SHAPES],
}

impl Default for NearPieces {
    fn default() -> Self {
        Self {
            slots: [NO_PIECE; 5],
            current: NO_PIECE,
            shape_count: 0,
            shapes: [NO_SHAPE; MAX_SHAPES],
        }
    }
}

impl NearPieces {
    /// The shapes in the game's order. Rays test them from the last to the first.
    #[inline]
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes[..usize::from(self.shape_count)]
    }

    /// A state made by hand, for tests and experiments. `None` for more than [`MAX_SHAPES`] shapes.
    pub fn from_parts(slots: [u8; 5], current: u8, shapes: &[Shape]) -> Option<Self> {
        let mut all = [NO_SHAPE; MAX_SHAPES];
        all.get_mut(..shapes.len())?.copy_from_slice(shapes);
        Some(Self {
            slots,
            current,
            shape_count: shapes.len() as u8,
            shapes: all,
        })
    }

    /// `trackPieceSetCollision(piece, 1)`: its meshes move to it and join the end of the list.
    fn enable(&mut self, map: &TrackMap, piece: u8) {
        for body in map.pieces[usize::from(piece)].bodies.clone() {
            let name = map.bodies[usize::from(body)].mesh_name;
            let n = usize::from(self.shape_count);
            for s in &mut self.shapes[..n] {
                if map.bodies[usize::from(s.body)].mesh_name == name {
                    s.placed_as = body;
                }
            }
            // Room for every body of five pieces, and a sixth is never enabled.
            if let Some(s) = self.shapes.get_mut(n) {
                *s = Shape {
                    body,
                    placed_as: body,
                };
                self.shape_count += 1;
            }
        }
    }

    /// `trackPieceSetCollision(piece, 0)`: for each of its meshes, the last shape of the list takes its place.
    fn disable(&mut self, map: &TrackMap, piece: u8) {
        for body in map.pieces[usize::from(piece)].bodies.clone() {
            let n = usize::from(self.shape_count);
            if let Some(i) = self.shapes[..n].iter().position(|s| s.body == body) {
                self.shapes[i] = self.shapes[n - 1];
                self.shapes[n - 1] = NO_SHAPE;
                self.shape_count -= 1;
            }
        }
    }

    /// `clearNearPieces`: before a restart or respawn. `current` stays.
    pub(crate) fn clear(&mut self, map: &TrackMap) {
        for i in 0..5 {
            let p = std::mem::replace(&mut self.slots[i], NO_PIECE);
            if p != NO_PIECE {
                self.disable(map, p);
            }
        }
    }

    /// `raceTrackSetCurrentPiece` (3.2): makes room for a piece and enables it. `cell` is the cell ahead of the car.
    pub(crate) fn bring_in(
        &mut self,
        map: &TrackMap,
        piece: u8,
        cell: [i32; 3],
    ) -> Result<(), Stop> {
        // `contains` searches bytes with `memchr`, which the compiler for graphics cards cannot translate (docs/studio/gpu-experiment.md).
        #[allow(clippy::manual_contains)]
        let is_in = self.slots.iter().any(|&p| p == piece);
        if is_in {
            return Ok(());
        }
        for i in 0..5 {
            let p = self.slots[i];
            if p != NO_PIECE && !is_near(map, cell, p) {
                self.disable(map, p);
                self.slots[i] = NO_PIECE;
            }
        }
        let Some(free) = self.slots.iter().position(|&p| p == NO_PIECE) else {
            return Err(Stop::SixthNearPiece { piece });
        };
        self.enable(map, piece);
        self.slots[free] = piece;
        Ok(())
    }

    /// `raceTrackUpdate` (3.1), after the car's step: the piece 6 u ahead of the car, along its movement, can be hit from the
    /// next step on. `velocity`: the movement as shown, not the physics' own.
    pub fn update(&mut self, map: &TrackMap, position: Vec3, velocity: Vec3) -> Result<(), Stop> {
        let [x, y, z] = cell_ahead(position, velocity);
        for row in [y, y.wrapping_add(1), y.wrapping_sub(1)] {
            if let Some(p) = map.piece_at(x, row, z) {
                if row == y && p == self.current {
                    return Ok(());
                }
                self.bring_in(map, p, [x, y, z])?;
                self.current = p;
                return Ok(());
            }
        }
        // The near pieces stay.
        self.current = NO_PIECE;
        Ok(())
    }
}

/// The cell of the track's grid 6 u ahead of a car that moves with `velocity`. A car that stands still looks towards +z.
#[inline]
pub fn cell_ahead(position: Vec3, velocity: Vec3) -> [i32; 3] {
    let q = add(position, scale(unit(velocity), 0x6000));
    [
        fx::round(div(q[0], 0x20000)),
        fx::round(div(q[1], 0x8000)),
        fx::round(div(q[2], 0x20000)),
    ]
}

/// `raceTrackIsPieceNear` (3.3), in the game's 8-bit numbers: a cell below the ground is near nothing.
fn is_near(map: &TrackMap, cell: [i32; 3], piece: u8) -> bool {
    let [x, y, z] = cell.map(|c| {
        let c = c as u8;
        let low = if c != 0 { c - 1 } else { c };
        let high = low.wrapping_add(2).min(GRID as u8 - 1);
        i32::from(low)..=i32::from(high)
    });
    y.into_iter().any(|y| {
        x.clone()
            .any(|x| z.clone().any(|z| map.piece_at(x, y, z) == Some(piece)))
    })
}
