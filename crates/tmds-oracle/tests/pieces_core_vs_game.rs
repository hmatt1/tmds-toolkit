//! L2 for M3 (a): tmds-core's track-piece tables, read from the ROM's overlay 2 by its ARM interpreter
//! (`tmds_core::pieces::CodeTables`), against the game's own source code host-built from the decompilation
//! (`tmds_oracle::m3::pieces`): the 58 `TrackPieceShapeN` constructors and `getGrid`s with the `s_grid_*` data, in
//! the order `TrackPieceCatalog`'s constructor makes them; `getShape`; `rotateShapeGrid` for every shape and
//! rotation; the four `trackPieceIs*` predicates over every id 0..255, −1 and NULL in each environment; the 14
//! `s_off_*` tables and, through `trackPieceUpdateTransform`, which table every shape and rotation uses.
//!
//! The decompilation holds these values as source literals, so this checks the ROM route (overlay bytes →
//! interpreter → tables) against an independent route (source → host compiler). Not run: everything in these
//! functions' callers (the piece's models, markers, detail centre, inverse matrix: stand-ins, see
//! `cpp/pieces_harness.cpp`).
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;

use common::rom_bytes;
use tmds_core::pieces::{CodeTables, Environment, Role};
use tmds_core::rom::Rom;
use tmds_oracle::game_code_built;
use tmds_oracle::m3::pieces::{
    GamePredicate, MODEL_OFFSET_TABLES, game_get_shape, game_model_offset_table, game_predicate,
    game_rotate, game_shapes, game_update_transform,
};

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

fn core_tables() -> CodeTables {
    let bytes = rom_bytes();
    let rom = Rom::open(&bytes).unwrap_or_else(|e| panic!("ROM: {e}"));
    CodeTables::from_rom(&rom).unwrap_or_else(|e| panic!("tmds-core CodeTables: {e}"))
}

fn role(p: GamePredicate) -> Role {
    match p {
        GamePredicate::Start => Role::Start,
        GamePredicate::Finish => Role::Finish,
        GamePredicate::Multilap => Role::Multilap,
        GamePredicate::Checkpoint => Role::Checkpoint,
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn shapes_grids_and_rotations_agree() {
    built();
    let core = core_tables();
    let game = game_shapes().unwrap_or_else(|e| panic!("game shapes: {e}"));
    assert_eq!(
        game.len(),
        58,
        "TrackPieceCatalog's constructor makes 58 shapes"
    );
    assert_eq!(core.shapes.len(), 58);
    let mut cells = 0usize;
    let mut rotations = 0usize;
    for (i, (g, c)) in game.iter().zip(&core.shapes).enumerate() {
        assert_eq!(g.id, i as i32, "the catalog's vector is in id order");
        assert_eq!(i32::from(c.id), g.id, "shape {i}: id");
        assert_eq!(c.size, g.size, "shape {i}: (sx, sy, sz)");
        assert_eq!(c.unk_0b, g.unk_0b, "shape {i}: unk_0b");
        assert_eq!(c.grid, g.grid, "shape {i}: grid bytes");
        cells += g.grid.len();
        for rot in 0..4u8 {
            let game_rot =
                game_rotate(i, rot).unwrap_or_else(|e| panic!("shape {i} rot {rot}: {e}"));
            let core_rot = c
                .rotate(rot)
                .unwrap_or_else(|| panic!("tmds-core refuses rotation {rot}"));
            assert_eq!(
                core_rot.cells, game_rot,
                "shape {i}: rotateShapeGrid({rot})"
            );
            rotations += 1;
        }
    }
    eprintln!("58 shapes, {cells} grid bytes, {rotations} rotations: identical");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn get_shape_agrees() {
    built();
    let core = core_tables();
    let mut ids: Vec<i32> = (-3..=64).collect();
    ids.extend([i32::MIN, -1000, 255, 256, 1000, i32::MAX]);
    for id in &ids {
        let g = game_get_shape(*id).unwrap_or_else(|e| panic!("getShape({id}): {e}"));
        let c = core
            .shape(*id)
            .unwrap_or_else(|| panic!("tmds-core shape({id}) is None"));
        assert_eq!(i32::from(c.id), g, "getShape({id})");
    }
    eprintln!("getShape: {} ids identical", ids.len());
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn role_predicates_agree() {
    built();
    let core = core_tables();
    let mut calls = 0usize;
    let mut trues = 0usize;
    for env in Environment::ALL {
        let e = env.index() as i32;
        for p in GamePredicate::ALL {
            let set = core.roles(env).get(role(p));
            for k in 0..=255u8 {
                let g = game_predicate(p, e, Some(i32::from(k)))
                    .unwrap_or_else(|e| panic!("{p:?}: {e}"));
                assert!(g == 0 || g == 1, "{p:?} env {e} id {k}: BOOL {g}");
                assert_eq!(g == 1, set.contains(&k), "{p:?} environment {e} id {k}");
                calls += 1;
                trues += usize::from(g == 1);
            }
            // The editor's arrow and a NULL piece: tmds-core's extraction requires both false.
            assert_eq!(
                game_predicate(p, e, Some(-1)).unwrap(),
                0,
                "{p:?} env {e} id -1"
            );
            assert_eq!(game_predicate(p, e, None).unwrap(), 0, "{p:?} env {e} NULL");
            calls += 2;
        }
    }
    eprintln!("predicates: {calls} calls identical ({trues} true)");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn model_offsets_agree() {
    built();
    let core = core_tables();
    assert_eq!(core.model_offsets.len(), usize::from(MODEL_OFFSET_TABLES));
    let mut seen = [false; 14];
    for t in &core.model_offsets {
        let g = game_model_offset_table(t.index)
            .unwrap_or_else(|e| panic!("s_off_{:02}: {e}", t.index));
        assert_eq!(t.offsets, g, "s_off_{:02}", t.index);
        seen[usize::from(t.index)] = true;
    }
    assert!(
        seen.iter().all(|&s| s),
        "tmds-core names every s_off_NN once"
    );
    // Which table a shape uses: the game's trackPieceUpdateTransform on every shape id and rotation.
    let mut checked = 0usize;
    for s in &core.shapes {
        for rot in 0..4u8 {
            let t = game_update_transform(i32::from(s.id), rot)
                .unwrap_or_else(|e| panic!("shape {} rot {rot}: {e}", s.id));
            assert_eq!(t.marker_calls, 0, "id -1 skips the markers");
            assert_eq!(t.centre_calls, 1);
            assert_eq!(
                core.model_offset(s.sx(), s.sz(), rot),
                t.translation,
                "shape {} ({}x{}) rotation {rot}",
                s.id,
                s.sx(),
                s.sz()
            );
            checked += 1;
        }
    }
    eprintln!("14 s_off tables identical; {checked} shape/rotation offsets identical");
}
