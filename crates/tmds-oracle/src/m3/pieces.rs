//! The game's track-piece code on the host (see [`crate::m3`]). Every value comes from running the game's own
//! functions; nothing here derives a value itself.

use crate::error::OracleError;

/// One shape as the game's `TrackPieceShapeN` constructor and `getGrid` give it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameShape {
    /// `TrackPieceShape::id`.
    pub id: i32,
    /// `[sx, sy, sz]`.
    pub size: [u8; 3],
    /// `unk_0b`.
    pub unk_0b: u8,
    /// `getGrid()`'s `sx·sy·sz` bytes.
    pub grid: Vec<u8>,
}

/// The four role predicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePredicate {
    /// `trackPieceIsStart`.
    Start,
    /// `trackPieceIsFinish`.
    Finish,
    /// `trackPieceIsMultilap`.
    Multilap,
    /// `trackPieceIsCheckpoint`.
    Checkpoint,
}

impl GamePredicate {
    pub const ALL: [Self; 4] = [Self::Start, Self::Finish, Self::Multilap, Self::Checkpoint];
}

/// What `trackPieceUpdateTransform` did on a piece at position 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transform {
    /// The model matrix's translation it wrote (fx32): the model offset for the shape and rotation.
    pub translation: [i32; 3],
    /// Calls of the marker stand-in (the piece id is −1, so the game skips them: 0 expected).
    pub marker_calls: i32,
    /// Calls of the detail-centre stand-in (1 expected).
    pub centre_calls: i32,
}

/// The number of `s_off_*` tables (`s_off_00..13`).
pub const MODEL_OFFSET_TABLES: u8 = 14;

/// The largest grid `rotateShapeGrid`'s buffer holds (`rotatedShapeGrid[0xFC]`).
pub const ROTATE_BUFFER: usize = 0xFC;

/// The shapes in the order `TrackPieceCatalog::TrackPieceCatalog` puts them in its vector.
pub fn game_shapes() -> Result<Vec<GameShape>, OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = super::lock();
        Ok((0..crate::ffi::pieces_shape_count())
            .map(|i| {
                let (id, [sx, sy, sz, unk_0b], grid) = crate::ffi::pieces_shape(i);
                GameShape {
                    id,
                    size: [sx, sy, sz],
                    unk_0b,
                    grid,
                }
            })
            .collect())
    }
    #[cfg(not(tmds_oracle_game))]
    Err(OracleError::NotBuilt)
}

/// `TrackPieceCatalog::getShape(shape_id)->id`.
pub fn game_get_shape(shape_id: i32) -> Result<i32, OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = super::lock();
        Ok(crate::ffi::pieces_get_shape(shape_id))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = shape_id;
        Err(OracleError::NotBuilt)
    }
}

/// `rotateShapeGrid(rotation, shapes[index])` (the vector index of [`game_shapes`]). Rotations above 3 are refused:
/// the game then returns its buffer's previous contents.
pub fn game_rotate(index: usize, rotation: u8) -> Result<Vec<u8>, OracleError> {
    if rotation > 3 {
        return Err(OracleError::M3Input(format!(
            "rotation {rotation}: rotateShapeGrid writes nothing for rotations above 3"
        )));
    }
    #[cfg(tmds_oracle_game)]
    {
        let _g = super::lock();
        if index >= crate::ffi::pieces_shape_count() {
            return Err(OracleError::M3Input(format!("no shape at index {index}")));
        }
        let (_, [sx, sy, sz, _], _) = crate::ffi::pieces_shape(index);
        let len = usize::from(sx) * usize::from(sy) * usize::from(sz);
        if len > ROTATE_BUFFER {
            return Err(OracleError::M3Input(format!(
                "shape at index {index} has {len} cells; rotateShapeGrid's buffer holds {ROTATE_BUFFER}"
            )));
        }
        Ok(crate::ffi::pieces_rotate(index, rotation, len))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = index;
        Err(OracleError::NotBuilt)
    }
}

/// The predicate's result (the game's `BOOL`, so any int) with `raceSetup->environment = environment`, on a piece
/// whose `id` is `piece`, or on NULL.
pub fn game_predicate(
    predicate: GamePredicate,
    environment: i32,
    piece: Option<i32>,
) -> Result<i32, OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let which = match predicate {
            GamePredicate::Start => 0,
            GamePredicate::Finish => 1,
            GamePredicate::Multilap => 2,
            GamePredicate::Checkpoint => 3,
        };
        let _g = super::lock();
        Ok(crate::ffi::pieces_predicate(which, environment, piece))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = (predicate, environment, piece);
        Err(OracleError::NotBuilt)
    }
}

/// `s_off_NN` as the game's static initialisation leaves it: four (x, y, z) fx32 vectors, by rotation.
pub fn game_model_offset_table(nn: u8) -> Result<[[i32; 3]; 4], OracleError> {
    if nn >= MODEL_OFFSET_TABLES {
        return Err(OracleError::M3Input(format!("no table s_off_{nn:02}")));
    }
    #[cfg(tmds_oracle_game)]
    {
        let _g = super::lock();
        let w = crate::ffi::pieces_offset_table(nn);
        Ok(std::array::from_fn(|r| {
            [w[r * 3], w[r * 3 + 1], w[r * 3 + 2]]
        }))
    }
    #[cfg(not(tmds_oracle_game))]
    Err(OracleError::NotBuilt)
}

/// `trackPieceUpdateTransform` on a piece at position 0 with this shape id and rotation.
pub fn game_update_transform(shape_id: i32, rotation: u8) -> Result<Transform, OracleError> {
    if rotation > 3 {
        return Err(OracleError::M3Input(format!(
            "rotation {rotation}: trackPieceUpdateTransform indexes four-entry tables with it"
        )));
    }
    #[cfg(tmds_oracle_game)]
    {
        let _g = super::lock();
        let (translation, [marker_calls, centre_calls]) =
            crate::ffi::pieces_update_transform(shape_id, rotation);
        Ok(Transform {
            translation,
            marker_calls,
            centre_calls,
        })
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = shape_id;
        Err(OracleError::NotBuilt)
    }
}
