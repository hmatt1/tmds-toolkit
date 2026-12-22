//! The order a track's models are drawn in. It shows where see-through surfaces overlap: the game sorts translucent
//! polygons by hand (`GraphicsManager::drawFrame`, `src/graphics/graphics_manager.cpp:1048`), and of two with the same
//! polygon ID the first one drawn wins.
//!
//! **The game** draws layer 0 (ground, sky, surroundings) and then layer 1 (the pieces), each by its visuals'
//! `drawOrder` (`drawFrame`, `:889-1027`). At a race's start ties are in the order the visuals were created
//! (`Layer::sortVisuals`, `src/graphics/layer.cpp:70`): the pieces in file order, each before its pillar parts. A piece
//! near the car has the value 25; a far one shows its low model at 30 + its distance in whole cells, at most 15
//! (`raceTrackUpdateDetail`, `src/overlay2/ov002_race_track.cpp:847-964`; `trackPieceSetDetailLevel`,
//! `src/overlay2/ov002_track_piece.cpp:615-642`).
//!
//! **This view** draws every piece's full model, which the game never does, so it cannot have the game's order
//! throughout. It keeps what the game's order is for, the nearest layer on top: the pieces the game would have at 25,
//! then all others by 30 + distance, ties in creation order, and pillar parts with their piece. Free cameras look from
//! farther away than any car, where most of a track is past the 15 cells: for them ties past the near pieces go by the
//! distance itself. Left out are the values that only go with the game's saving of polygons: 30 without a distance for
//! far pieces that have no low model, 34 for some of those, 50 for the nine farthest (some of which it hides), and the
//! pillar parts' own, which never change (30 for the low model where there is one, else 25). While driving, the game's
//! order also lags behind and its ties get mixed up (`Layer::sortVisualsStep`, `layer.cpp:95-125`); this is the order
//! right after a start.

use tmds_core::pieces::code::{OVERLAY2_RAM, overlay2};
use tmds_core::pieces::{CodeTables, Environment};
use tmds_core::rom::Rom;
use tmds_core::tracks::{Difficulty, PlacedPiece, Track, TrackSource};

const NEAR: u8 = 25;
const FAR: u8 = 30;
/// `detailRangeSq` at the start of a race (squared cells) and the height difference allowed with it (cells of 8 units).
const NEAR_SQ: f32 = 2.0;
const NEAR_HEIGHT: f32 = 3.0;
/// The largest distance that counts, in cells.
const MAX_DISTANCE: f32 = 15.0;
/// World units of a cell along x, y and z.
const CELL: [f32; 3] = [32.0, 8.0, 32.0];

/// `s_unk_0212b674`: the ids of each environment's pieces that are drawn without culling, 0-padded.
const NO_CULL_ADDR: u32 = 0x0212_B674;
const NO_CULL_IDS: usize = 6;

/// The "no cull" pieces by environment, read from the user's ROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoCull(pub [[u8; NO_CULL_IDS]; 3]);

impl NoCull {
    /// # Errors
    /// Overlay 2 cannot be read or is not the supported ROM's.
    pub fn from_rom(rom: &Rom<'_>) -> Result<Self, String> {
        let image = overlay2(rom).map_err(|e| e.to_string())?;
        let at = (NO_CULL_ADDR - OVERLAY2_RAM) as usize;
        let mut ids = [[0; NO_CULL_IDS]; 3];
        let rows = image
            .get(at..at + 3 * NO_CULL_IDS)
            .ok_or("overlay 2 is too short")?;
        for (row, b) in ids.iter_mut().zip(rows.as_chunks().0) {
            *row = *b;
        }
        Ok(Self(ids))
    }

    fn contains(&self, env: Environment, id: u8) -> bool {
        self.0[env.index()].contains(&id)
    }
}

/// A piece's order value, and what decides between equal ones before their creation does.
type Value = (u8, u32);

/// When a draw comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Layer 0, with its order value.
    Backdrop(u8),
    /// Layer 1, a piece or one of its pillar parts: the piece's index in [`super::scene::Plan::pieces`].
    Piece(usize),
}

impl Order {
    /// Layer and order value; `values` are the pieces'.
    fn key(self, values: &[Value]) -> (u8, Value) {
        match self {
            Self::Backdrop(v) => (0, (v, 0)),
            Self::Piece(i) => (1, values.get(i).copied().unwrap_or((u8::MAX, 0))),
        }
    }
}

/// What a piece's order value depends on besides the distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rated {
    /// `TrackPiece::centre`, in cells.
    pub centre: [f32; 3],
    /// `TrackPiece::size`, in cells: taken off the squared distance.
    pub size: f32,
    pub no_cull: bool,
}

impl Rated {
    /// `trackPieceUpdateCentre` (`src/overlay2/ov002_track_piece.cpp:460-502`).
    pub fn new(track: &Track, p: &PlacedPiece, code: &CodeTables, no_cull: &NoCull) -> Self {
        let env = track.table.environment;
        let [sx, sz] = code
            .shape(i32::from(p.shape_id))
            .map_or([1, 1], |s| [s.sx(), s.sz()])
            .map(|v| v as f32);
        // Whole pairs of cells past the first, halved.
        let half = |s: f32| ((s - 1.0) * 0.5).floor();
        let (x, z) = (half(sx), half(sz));
        let [dx, dz] = match p.rotation {
            0 => [-x, z],
            1 => [z, x],
            2 => [x, -z],
            _ => [-z, -x],
        };
        let at = p.matrix.m[3].map(|v| v as f32 / 4096.0);
        Self {
            centre: [at[0] / CELL[0] + dx, at[1] / CELL[1], at[2] / CELL[2] + dz],
            size: if is_large(env, &track.source, p.id) {
                10.0
            } else {
                sx.max(sz)
            },
            no_cull: no_cull.contains(env, p.id),
        }
    }
}

/// The game's own exception for two pieces: it looks at the environment, the difficulty and the track's number, not at
/// the kind of track (`trackPieceUpdateCentre`, `:500`), so a platform track or a puzzle with the same numbers counts too.
fn is_large(env: Environment, s: &TrackSource, id: u8) -> bool {
    matches!(id, 101 | 106)
        && env == Environment::Desert
        && s.difficulty == Some(Difficulty::Practice)
        && s.number == 1
}

/// Every piece's order value seen from `from` (world units), into `values`. `game`: as in the game, where distances past
/// 15 cells are alike.
fn rate(pieces: &[Rated], from: [f32; 3], game: bool, values: &mut Vec<Value>) {
    let from: [f32; 3] = std::array::from_fn(|k| from[k] / CELL[k]);
    values.clear();
    values.extend(pieces.iter().map(|p| {
        let d: [f32; 3] = std::array::from_fn(|k| from[k] - p.centre[k]);
        let mut sq = d[0] * d[0] + d[2] * d[2] - p.size;
        if sq < 0.0 {
            sq = 1.0;
        }
        if sq <= NEAR_SQ && (d[1].abs() < NEAR_HEIGHT || p.no_cull) {
            (NEAR, 0)
        } else {
            // Squared 1/256 cells: exact enough, and the largest view distances fit.
            let tie = if game { 0 } else { (sq * 256.0) as u32 };
            (FAR + sq.sqrt().min(MAX_DISTANCE) as u8, tie)
        }
    }));
}

/// The draws of a plan in the game's order, kept until the place it is seen from changes.
#[derive(Clone, Debug, Default)]
pub struct DrawOrder {
    from: Option<([f32; 3], bool)>,
    values: Vec<Value>,
    draws: Vec<usize>,
}

impl DrawOrder {
    /// Orders `count` draws, listed in the order the game creates them and described by `order`, as seen from `from`,
    /// by the game's camera or a free one. Allocates only while the lists grow.
    pub fn update(
        &mut self,
        count: usize,
        order: impl Fn(usize) -> Order,
        pieces: &[Rated],
        from: [f32; 3],
        game: bool,
    ) {
        if self.from == Some((from, game)) && self.draws.len() == count {
            return;
        }
        self.from = Some((from, game));
        rate(pieces, from, game, &mut self.values);
        self.draws.clear();
        self.draws.extend(0..count);
        let values = &self.values;
        // The index keeps ties in creation order.
        self.draws
            .sort_unstable_by_key(|&i| (order(i).key(values), i));
    }

    /// Indices into the plan's draws.
    pub fn draws(&self) -> &[usize] {
        &self.draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-cell piece, `x` cells along x.
    fn piece(x: f32) -> Rated {
        Rated {
            centre: [x, 0.0, 0.0],
            size: 1.0,
            no_cull: false,
        }
    }

    #[test]
    fn values_follow_the_distance() {
        let values = |pieces: &[Rated], from| {
            let mut v = Vec::new();
            rate(pieces, from, true, &mut v);
            v.into_iter().map(|(v, _)| v).collect::<Vec<u8>>()
        };
        // √(5² − 1) = 4.9, √(9² − 1) = 8.9: whole cells.
        let list = [0.0, 1.0, 5.0, 9.0, 100.0].map(piece);
        assert_eq!(values(&list, [0.0; 3]), [25, 25, 34, 38, 45]);
        // Three cells of 8 units above: only a "no cull" piece is still near.
        let over = [
            piece(0.0),
            Rated {
                no_cull: true,
                ..piece(0.0)
            },
        ];
        assert_eq!(values(&over, [0.0, 23.0, 0.0]), [25, 25]);
        assert_eq!(values(&over, [0.0, 24.0, 0.0]), [31, 25]);
    }

    #[test]
    fn draws_go_by_layer_then_distance_then_creation() {
        let pieces = [piece(9.0), piece(0.0), piece(9.0)];
        let draws = [
            Order::Piece(0),
            // Its pillar part.
            Order::Piece(0),
            Order::Backdrop(21),
            Order::Piece(1),
            Order::Backdrop(4),
            Order::Piece(2),
        ];
        let mut o = DrawOrder::default();
        o.update(draws.len(), |i| draws[i], &pieces, [0.0; 3], true);
        assert_eq!(o.draws(), [4, 2, 3, 0, 1, 5]);
        // Seen from the far end the near piece is another one.
        o.update(
            draws.len(),
            |i| draws[i],
            &pieces,
            [9.0 * 32.0, 0.0, 0.0],
            true,
        );
        assert_eq!(o.draws(), [4, 2, 0, 1, 5, 3]);
    }

    #[test]
    fn free_cameras_tell_far_pieces_apart() {
        // From far outside, as the overview of a large track: all past 15 cells.
        let pieces = [piece(9.0), piece(0.0), piece(4.0), piece(4.2)];
        let from = [-40.0 * 32.0, 0.0, 0.0];
        let mut o = DrawOrder::default();
        o.update(4, Order::Piece, &pieces, from, false);
        assert_eq!(o.draws(), [1, 2, 3, 0], "the nearest first");
        // The game's camera: all alike, in creation order; asked for from the same place.
        o.update(4, Order::Piece, &pieces, from, true);
        assert_eq!(o.draws(), [0, 1, 2, 3]);
        // Near pieces stay in creation order for both.
        let near = [piece(1.0), piece(0.0)];
        for game in [false, true] {
            o.update(2, Order::Piece, &near, [0.0; 3], game);
            assert_eq!(o.draws(), [0, 1]);
        }
    }

    #[test]
    fn the_size_exception_ignores_the_kind_of_track() {
        let s = |n: &str| TrackSource::parse(n).expect("a source");
        let d = Environment::Desert;
        for n in ["des/practice/1", "pla/practice/1", "puz/practice/1"] {
            assert!(is_large(d, &s(n), 101) && is_large(d, &s(n), 106), "{n}");
            assert!(!is_large(d, &s(n), 100));
            assert!(!is_large(Environment::Rally, &s(n), 101));
        }
        for n in ["des/practice/2", "des/easy/1", "tracks/prebuild1"] {
            assert!(!is_large(d, &s(n), 101), "{n}");
        }
    }
}
