//! A made-up game with a handful of blocks, for tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tmds_core::blocks::lift::{Told, points};
use tmds_core::blocks::{BlockFile, BlockId, BlockName, OwnBlock, Part as BlockPart, Recipe};
use tmds_core::build::shared::GameTrack;
use tmds_core::build::{Block, Carried, Fits, Layout, Puzzle};
use tmds_core::hzc::Hzc;
use tmds_core::pieces::{
    Catalog, CodeTables, EnvCatalog, Environment, Piece, PieceList, RoleSets, Shape, Trigger,
};
use tmds_core::tracks::{Medals, Stock, TimeOfDay, TrackCode, TrackLibrary, TrackSource};

use super::BlockKit;
use crate::own_blocks::TriedOut;

/// Files of the other game, made up from nothing.
#[path = "../../../tmds-core/tests/common/gbx.rs"]
pub mod gbx;

/// A road 16 u wide, straight along z from one border of its cell to the other.
fn road() -> Vec<u8> {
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
    bytes
}

/// Block `id` of an environment with a hill in the middle, so many centimetres high.
pub fn hill(name: &str, env: Environment, id: u8, cm: i16) -> Arc<Carried> {
    let base = BlockName {
        environment: env,
        id,
    };
    let mut heights = vec![0; points([1, 1])];
    heights[40] = cm;
    let mut recipe = Recipe::new(base, [1, 1], heights);
    let kit = kit();
    let read = |_: &str| Ok(road());
    let made = recipe.make(&kit.library().catalog, &read);
    let made = made.expect("something to drive on");
    recipe.note(&made);
    let part = |shape| BlockPart {
        shape,
        ..BlockPart::default()
    };
    let own = OwnBlock {
        environment: env,
        stands_for: id,
        ground: part(made.ground),
        raised: part(made.raised),
    };
    let mut file = BlockFile::new(own, BlockId([id; 8]), name, [1; 3]);
    file.set_recipe(&recipe);
    Arc::new(Carried::of(&file).expect("all of it is in its recipe"))
}

/// `puz/easy/0`: a start and a finish eleven cells from each other, with a checkpoint beside the way. To build with: three times block 1, once block 2.
fn puzzle() -> Puzzle {
    let block = |id, x, z| Block {
        id,
        cell: [x, 0, z],
        turn: 0,
        own: None,
    };
    let stock = |(slot, (id, count))| Stock { id, count, slot };
    Puzzle {
        source: TrackSource::parse("puz/easy/0").expect("a puzzle"),
        environment: Environment::Stadium,
        time_of_day: TimeOfDay::Set,
        given: vec![block(4, 8, 17), block(0x18, 9, 12), block(7, 8, 5)],
        stock: (0..).zip([(1, 3), (2, 1)]).map(stock).collect(),
        medals: Medals::Puzzle {
            gold: 10 << 12,
            silver: 20 << 12,
            bronze: 30 << 12,
        },
    }
}

/// `sta/easy/0` as the made-up game has it: a start, a road of 18 blocks that is turned in the middle, and a finish.
pub fn games_track() -> GameTrack {
    let block = |id, x, z, turn| Block {
        id,
        cell: [x, 0, z],
        turn,
        own: None,
    };
    let along = (0..9).map(|n| block(1 + n % 2, 3, 15 - n, 0));
    let across = (0..9).map(|n| block(2 - n % 2, 3 + n, 6, 1));
    let start = std::iter::once(block(4, 3, 16, 0));
    let all = start.chain(along).chain(across).chain([block(7, 12, 6, 1)]);
    let all: Vec<Block> = all.collect();
    GameTrack {
        source: TrackSource::parse("sta/easy/0").expect("a track"),
        layout: Layout::from_blocks(Environment::Stadium, &all).expect("few"),
    }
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
    let kit = BlockKit::new(Arc::clone(&library)).with_puzzles(vec![puzzle()]);
    let given = puzzle();
    let layout = Layout::from_blocks(given.environment, &given.given).expect("few");
    let source = given.source;
    kit.set_games_tracks(vec![games_track(), GameTrack { source, layout }]);
    let kit = kit.with_files(Box::new(|_| Ok(road())));
    let road = Arc::new(Hzc::parse(&road()).expect("a mesh"));
    for env in Environment::ALL {
        let mesh = |_: &str| Ok(Arc::clone(&road));
        let fits = Fits::new(&library.catalog, &library.code, env, &mesh);
        kit.set_fits(fits.expect("made-up blocks"));
    }
    // There are no files that a car could drive on.
    kit.with_trials(Box::new(|_, _, _| {
        Ok(TriedOut {
            place: None,
            cars: Vec::new(),
            told: Told::default(),
            own: None,
        })
    }))
}
