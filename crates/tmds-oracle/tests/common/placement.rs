//! A track the game has placed against tmds-core's `Placement`, for the track and the custom track tests.
#![allow(dead_code)]

use tmds_core::tracks::{self, Placement, TriggerKind};
use tmds_oracle::tracks::{GamePiece, TrackGame};

/// A `NameId`'s text for a name: lower case, `\`.
pub fn name_id(s: &str) -> String {
    s.to_ascii_lowercase().replace('/', "\\")
}

pub fn v3(a: [u8; 3]) -> [i32; 3] {
    a.map(i32::from)
}

/// Counts of what a comparison covered, so that no test can pass with nothing compared.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Compared {
    pub tracks: usize,
    pub pieces: usize,
    pub raised: usize,
    pub low_models: usize,
    pub pillar_parts: usize,
    pub dup_nonzero: usize,
    pub phantom_reads: usize,
    pub checkpoints: usize,
    pub finish_lines: usize,
}

/// The game's placed track against tmds-core's `Placement`, after `restart`.
pub fn same_placement(what: &str, g: &TrackGame<'_>, p: &Placement, n: &mut Compared) {
    let state = g.state().unwrap_or_else(|e| panic!("{what}: state: {e}"));
    let pieces = g.pieces().unwrap_or_else(|e| panic!("{what}: pieces: {e}"));
    assert_eq!(pieces.len(), p.pieces.len(), "{what}: piece count");
    for (i, (a, b)) in pieces.iter().zip(&p.pieces).enumerate() {
        let at = format!("{what}: piece {i} (id {}, rotation {})", b.id, b.rotation);
        assert_eq!(
            (a.id, a.rotation, a.position),
            (i32::from(b.id), i32::from(b.rotation), b.position),
            "{at}: id, rotation, position (the order of 3.3)"
        );
        assert_eq!(a.grid_pos, v3(b.grid_pos), "{at}: gridPos");
        assert_eq!(a.shape_id, i32::from(b.shape_id), "{at}: shape");
        assert_eq!(a.raised, b.raised, "{at}: raised");
        assert_eq!(a.matrix, b.matrix.m, "{at}: matrix");
        assert_eq!(a.model, b.model, "{at}: model path");
        assert_eq!(
            a.low_model.as_ref().map(|(name, _)| name),
            b.low_model.as_ref(),
            "{at}: low model"
        );
        if let Some((_, m)) = &a.low_model {
            assert_eq!(*m, b.matrix.m, "{at}: low model matrix");
            n.low_models += 1;
        }
        assert_eq!(a.dup_index, i32::from(b.dup.index), "{at}: dup index");
        assert_eq!(
            a.collision_name,
            b.collision_name.as_deref().map(name_id),
            "{at}: collision name"
        );
        assert_eq!(
            a.checkpoint_number,
            i32::from(b.checkpoint_number.unwrap_or(0xFF)),
            "{at}: checkpoint number"
        );
        same_pillars(&at, a, b, n);
        n.pieces += 1;
        n.raised += usize::from(b.raised);
        n.dup_nonzero += usize::from(b.dup.index != 0);
    }
    assert_eq!(g.grid().unwrap(), p.grid.cells, "{what}: grid");
    let phantom: usize = p.pieces.iter().map(|x| x.dup.phantom.reads as usize).sum();
    assert_eq!(
        state.phantom_reads as usize, phantom,
        "{what}: pieces[255] reads"
    );
    assert_eq!(state.phantom_refused, 0, "{what}");
    n.phantom_reads += phantom;

    assert_eq!(
        usize::try_from(state.start_piece).ok(),
        p.start,
        "{what}: start piece"
    );
    assert_eq!(
        state.finishes as usize,
        p.finish.len(),
        "{what}: finish pieces"
    );
    assert_eq!(
        state.checkpoint_count,
        i32::from(p.checkpoint_count),
        "{what}: checkpointCount"
    );
    let triggers = g
        .triggers()
        .unwrap_or_else(|e| panic!("{what}: triggers: {e}"));
    assert_eq!(triggers.len(), p.triggers.len(), "{what}: trigger count");
    for (a, b) in triggers.iter().zip(&p.triggers) {
        assert_eq!(a.name, b.name, "{what}: trigger order and names");
        assert_eq!(a.matrix, b.matrix.m, "{what}: trigger {} matrix", b.name);
        match b.kind {
            TriggerKind::Checkpoint { number } => {
                assert_eq!(a.piece, Some(b.piece as i32), "{what}: {}'s piece", b.name);
                assert_eq!(a.name, format!("cp{number}"));
                n.checkpoints += 1;
            }
            TriggerKind::Finish => {
                assert!(!a.checkpoint);
                n.finish_lines += 1;
            }
        }
    }
    n.tracks += 1;
}

pub fn same_pillars(at: &str, a: &GamePiece, b: &tracks::PlacedPiece, n: &mut Compared) {
    assert_eq!(a.pillars.len(), b.pillars.len(), "{at}: pillar parts");
    for (k, (x, y)) in a.pillars.iter().zip(&b.pillars).enumerate() {
        let at = format!("{at}: pillar {k}");
        assert_eq!(
            (x.id, x.rotation, x.position),
            (i32::from(y.id), i32::from(b.rotation), y.position),
            "{at}: id, rotation, position"
        );
        assert_eq!(x.raised, y.raised, "{at}: raised");
        assert_eq!(x.matrix, y.matrix.m, "{at}: matrix");
        assert_eq!(x.model, y.model, "{at}: model path");
        assert_eq!(
            x.low_model.as_ref().map(|(name, _)| name),
            y.low_model.as_ref(),
            "{at}: low model"
        );
        assert_eq!(
            x.collision_name,
            y.collision_name.as_deref().map(name_id),
            "{at}: collision name"
        );
        n.pillar_parts += 1;
    }
}
