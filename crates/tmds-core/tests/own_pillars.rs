//! What a block of one's own is called on a track, and its pillars (`docs/formats/studio-ghost.md` 2.5), with a made-up catalog, so that it is tried everywhere. **Permanent:** a stored drive
//! hangs on these names. Compared with the game in `tmds-oracle`.

#[path = "common/custom.rs"]
mod custom;

use std::sync::Arc;

use custom::{Packed, ROAD, START, library};
use tmds_core::blocks::{OwnBlock, Part, Shape};
use tmds_core::custom::PackedTrack;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::tracks::{PlaceOptions, Wears, place_wearing};

/// The road of the made-up catalog stands on pillars when it is raised, as some blocks of Rally do.
#[test]
fn pillars_keep_the_games_names_whatever_stands_on_them() {
    let env = Environment::Rally;
    let mut lib = library();
    let pieces = &mut lib.catalog.envs[env.index()].pieces;
    let mut road = pieces[&ROAD].clone();
    road.name2 = Some("RoadAir".into());
    road.combo_parts = Some([200, 201, 202, 203]);
    for (i, id) in (200..204).enumerate() {
        let mut part = pieces[&ROAD].clone();
        (part.id, part.list) = (id, PieceList::PillarList);
        part.name1 = Some(format!("Pillar{i}"));
        pieces.insert(id, part);
    }
    pieces.insert(ROAD, road);

    let corners = [
        [-60_000, 0, -60_000],
        [-60_000, 0, 60_000],
        [60_000, 900, 0],
    ];
    let shape = Shape::build(&corners, &[([0, 1, 2], 0)], None).unwrap().0;
    let own = |raised: Shape| {
        let raised = Part {
            shape: Some(raised),
            ..Part::default()
        };
        Arc::new(OwnBlock {
            environment: env,
            stands_for: ROAD,
            ground: Part::default(),
            raised,
        })
    };
    let other = Shape::build(&corners, &[([0, 1, 2], 1)], None).unwrap().0;
    let blocks = vec![own(shape), own(other)];

    // Id, rotation, x, y, z: a start, and three roads in a row, high up.
    let row = [
        [START, 0, 2, 0, 2],
        [ROAD, 0, 8, 5, 8],
        [ROAD, 0, 9, 5, 8],
        [ROAD, 0, 10, 5, 8],
    ];
    let packed = Packed {
        environment: env.index() as u8,
        pieces: row.to_vec(),
        ..Packed::race()
    };
    let table = PackedTrack::decode(&packed.pack())
        .unwrap()
        .table("made up", None)
        .unwrap();
    let names = |of: [Option<usize>; 3]| {
        let of = [&[None][..], &of].concat();
        let wears = Wears::new(blocks.clone(), of);
        let options = PlaceOptions::default();
        let p = place_wearing(
            "made up",
            &table,
            &lib.catalog,
            &lib.code,
            options,
            &|_| true,
            &wears,
        );
        let p = p.unwrap();
        let of = |p: &tmds_core::tracks::PlacedPiece| {
            let short =
                |n: &Option<String>| n.as_ref().unwrap().rsplit('/').next().unwrap().to_owned();
            let pillars: Vec<String> = p.pillars.iter().map(|l| short(&l.collision_name)).collect();
            (short(&p.collision_name), pillars.join(" "))
        };
        p.pieces[1..].iter().map(of).collect::<Vec<_>>()
    };
    let is = |a: Vec<(String, String)>, b: [(&str, &str); 3]| {
        let a: Vec<(&str, &str)> = a.iter().map(|(a, b)| (&a[..], &b[..])).collect();
        assert_eq!(a, b);
    };
    // The game's: the three count as neighbours, each with its variant, and so do their pillars.
    let game = [
        ("RoadAir1_dup", "Pillar01_dup Pillar21_dup"),
        ("RoadAir2_dup", "Pillar02_dup Pillar22_dup"),
        ("RoadAir0_dup", "Pillar00_dup Pillar20_dup"),
    ];
    is(names([None; 3]), game);
    // Replaced everywhere: other shapes, the same pillars.
    let all = [
        ("own-1-RoadAir1_dup", game[0].1),
        ("own-1-RoadAir2_dup", game[1].1),
        ("own-1-RoadAir0_dup", game[2].1),
    ];
    is(names([Some(0); 3]), all);
    // Mixed: each kind counts for itself, so all have the variant 0, and all three stand on the same pillars. In the real game it is so, too.
    let on = "Pillar00_dup Pillar20_dup";
    is(
        names([Some(0), None, Some(1)]),
        [
            ("own-1-RoadAir0_dup", on),
            ("RoadAir0_dup", on),
            ("own-2-RoadAir0_dup", on),
        ],
    );
}
