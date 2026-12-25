//! A made-up game with a handful of blocks, for tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tmds_core::build::Fits;
use tmds_core::hzc::Hzc;
use tmds_core::pieces::{
    Catalog, CodeTables, EnvCatalog, Environment, Piece, PieceList, RoleSets, Shape, Trigger,
};
use tmds_core::tracks::{TrackCode, TrackLibrary};

use super::BlockKit;

/// A road 16 u wide, straight along z from one border of its cell to the other.
fn road() -> Hzc {
    let mut bytes = Vec::new();
    let numbers = |bytes: &mut Vec<u8>, all: &[u16]| {
        all.iter().for_each(|n| bytes.extend(n.to_le_bytes()));
    };
    // The mark of such a file, 4 corners, 2 triangles, no materials; at the end that there is no grid.
    numbers(&mut bytes, &[0x010C, 4, 2, 0]);
    for (x, z) in [(-8, -16), (8, -16), (-8, 16), (8, 16)] {
        for v in [x, 0, z] {
            bytes.extend((v * 4096i32).to_le_bytes());
        }
    }
    numbers(&mut bytes, &[0, 2, 1, 1, 2, 3, 0, 0]);
    Hzc::parse(&bytes).expect("a mesh")
}

/// Every block has one cell, and on it a road that goes straight through. By their ids: 1 and 2 stand on the ground and above it, 3 only on it; 4 is a start, 7 a finish, 0x17 a
/// multilap start and 0x18 a checkpoint. All three environments have them.
pub fn kit() -> BlockKit {
    let set = |id: u8| BTreeSet::from([id]);
    let roles = || RoleSets {
        start: set(4),
        finish: set(7),
        multilap: set(0x17),
        checkpoint: set(0x18),
    };
    let blocks = [1, 2, 3, 4, 7, 0x17, 0x18];
    let piece = |(walk_index, id): (usize, u8)| Piece {
        id,
        shape_id: 0,
        cost: 1,
        env_cost: 1,
        name1: Some("Ground".to_owned()),
        name2: (id < 3).then(|| "Raised".to_owned()),
        list: PieceList::TopFolder,
        walk_index,
        tp_name: None,
        combo_parts: None,
        ground_offset: [0; 3],
        raised_offset: [0; 3],
        direction: [0, 0, -0xFFF],
        trigger: Trigger::default(),
        marker_entries: 0,
    };
    let env = |env| EnvCatalog {
        env,
        pieces: blocks
            .into_iter()
            .enumerate()
            .map(piece)
            .map(|p| (p.id, p))
            .collect(),
        folders: Vec::new(),
        shape_names: BTreeMap::new(),
        unreached_tp: Vec::new(),
        shop: Vec::new(),
        roles: roles(),
    };
    let shape = Shape {
        id: 0,
        size: [1; 3],
        unk_0b: 0,
        grid_address: 0,
        grid: vec![1],
    };
    let catalog = Catalog {
        code: CodeTables {
            shapes: vec![shape],
            roles: std::array::from_fn(|_| roles()),
            model_offsets: Vec::new(),
        },
        envs: Environment::ALL.map(env).to_vec(),
    };
    let code = TrackCode {
        y_offset: [0; 3],
        rotation_angles: [0, 0x1922, 0x3244, 0x4B66],
        pillar_heights: [1, 2, 4, 8],
    };
    let library = Arc::new(TrackLibrary {
        catalog,
        code,
        presets: Default::default(),
        chase1: Default::default(),
        progression: Default::default(),
    });
    let kit = BlockKit::new(Arc::clone(&library));
    let road = Arc::new(road());
    for env in Environment::ALL {
        let mesh = |_: &str| Ok(Arc::clone(&road));
        let fits = Fits::new(&library.catalog, &library.code, env, &mesh);
        kit.set_fits(fits.expect("made-up blocks"));
    }
    kit
}
