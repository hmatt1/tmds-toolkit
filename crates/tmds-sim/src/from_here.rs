//! A test drive from any place of the track (`EditorTestDrive` without `fullRun`): no countdown, no checkpoints, no finish. The game begins its race as always, and
//! then puts the car down once more, where somebody has pointed.

use tmds_core::tracks::{DROP_LENGTH, DROP_LIFT, Mtx43, RESPAWN_ANGLES, fx, start_matrix};

use crate::map::TrackMap;
use crate::math::{Frame, Vec3, div};
use crate::near::NearPieces;
use crate::rays::{Ray, RayKind, cast_rays};
use crate::{Rules, Stop, World};

/// A cell of the grid, and in which direction the car looks: the turn of a start block that would stand there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Place {
    /// x, y, z, each below 20.
    pub cell: [u8; 3],
    /// Quarters, 0 to 3. 0 looks towards lower z.
    pub turn: u8,
}

impl World {
    /// The same track and car for a test drive that begins there. **What comes of it is no result:** it has no "go", no checkpoint, no lap and no finish, and no ghost can
    /// be made of it.
    pub fn from_here(self, place: Place) -> Self {
        Self {
            rules: Rules::TestDrive,
            from: Some(place),
            ..self
        }
    }
}

impl World {
    /// How many updates go by before step 0 ([`crate::driver::COUNTDOWN`]): none if there is no countdown.
    pub fn countdown(&self) -> usize {
        if self.from.is_some() {
            0
        } else {
            crate::driver::COUNTDOWN
        }
    }
}

impl Place {
    /// `TrackEditor::toggleTestDrive`: 2 u above the lower end of the cell.
    pub(crate) fn point(self) -> Vec3 {
        let [x, y, z] = self.cell.map(i32::from);
        [x * 0x20000, y * 0x8000 + 0x2000, z * 0x20000]
    }
}

/// Down from a point, as far as that. The first hit in the game's order.
fn down(track: &TrackMap, near: &NearPieces, start: Vec3, length: i32) -> Option<Vec3> {
    let ray = Ray {
        kind: RayKind::Loop,
        start,
        direction: [0, -0xFFF, 0],
        length,
    };
    let hits = cast_rays(track, near, &[ray], &mut ())?;
    hits[0].map(|h| h.point)
}

/// `raceTrackSetCurrentPieceAt`: the piece in this cell, or the next one below.
fn piece_below(track: &TrackMap, at: Vec3) -> Option<u8> {
    let cell = |v, size| fx::round(div(v, size));
    let (x, y, z) = (
        cell(at[0], 0x20000),
        cell(at[1], 0x8000),
        cell(at[2], 0x20000),
    );
    (0..=y).rev().find_map(|y| track.piece_at(x, y, z))
}

/// `EditorTestDrive::restart` (`src/overlay2/ov002_editor_test_drive.cpp:87-117`): where the car goes. `from` is the point it looks down from, and what it has found there
/// is the next restart's.
pub(crate) fn find(
    track: &TrackMap,
    near: &mut NearPieces,
    from: &mut Vec3,
    turn: u8,
) -> Result<Frame, Stop> {
    let mut at = *from;
    while at[1] >= 0 {
        if let Some(piece) = piece_below(track, at) {
            near.bring_in(track, piece, track.pieces[usize::from(piece)].cell)?;
            let above = [at[0], at[1].wrapping_add(0x4000), at[2]];
            if let Some(hit) = down(track, near, above, 0x12000) {
                *from = hit;
                break;
            }
        }
        at[1] -= 0x8000;
    }
    if at[1] < 0 {
        from[1] = 0;
    }
    // `setRespawnPoint` without a piece, then `trackSceneSetStartPoint` as for every other place.
    let (sin, cos) = fx::sin_cos(RESPAWN_ANGLES[usize::from(turn & 3)]).unwrap_or((0, 0x1000));
    let direction = Mtx43::rot_y(sin, cos).mul_vec33([0, 0, -0xFFF]);
    let mut point = *from;
    if let Some(hit) = down(track, near, point, DROP_LENGTH) {
        point = [hit[0], hit[1].wrapping_sub(DROP_LIFT), hit[2]];
    }
    // A direction along the ground always gives one.
    Ok(start_matrix(point, direction).map_or(Frame::LEVEL, Frame::from))
}
