//! What the block editor says that a DS draws is what a copy of the game gets. Ignored by default; without `TMDS_ROM` it fails.

use tmds_core::blocks::lift::{Ground, Kind, fields, forms};
use tmds_core::blocks::{BlockFile, BlockId, BlockName, GROUND_RULE, Look, OwnBlock, Recipe};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::{Environment, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_models::lifted::{drawn_on_the_ds, look_file};
use tmds_models::open::{Game, block_looks};
use tmds_models::race_colours;

/// Each so many blocks one is tried. For the plan of it all 262 forms were (`docs/studio/block-editor.md` 7.4).
const EACH: usize = 20;

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_short_count_is_the_right_one() {
    let path = std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set");
    let bytes = std::fs::read(path).expect("the ROM");
    let rom = Rom::open(&bytes).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
    let game = Game {
        catalog: &library.catalog,
        cars: &CarLibrary::from_vfs(&vfs).expect("its cars"),
        colours: &race_colours(&read).expect("its colours"),
        read: &read,
    };
    let mut count = 0;
    for environment in Environment::ALL {
        let cat = library.catalog.env(environment);
        let all = cat.pieces_in_walk_order().into_iter().filter(|p| {
            let shape = library.catalog.shape(p).expect("a footprint");
            p.list == PieceList::TopFolder
                && [shape.sx(), shape.sz()] == [1, 1]
                && cat.roles_of(p.id).is_empty()
        });
        for p in all.step_by(EACH) {
            let of = BlockName {
                environment,
                id: p.id,
            };
            let mut recipe = Recipe::new(of, [1, 1], Kind::Hill.usual(1).heights([1, 1]));
            let mut grounds = vec![None; fields([1, 1])];
            grounds[24..32].fill(Some(Ground::Grass));
            grounds[40..48].fill(Some(Ground::Boost));
            recipe.grounds = Some((GROUND_RULE, grounds));
            for (is_raised, form) in [false, true].into_iter().zip(forms(environment, p)) {
                if form.is_none() {
                    continue;
                }
                let glb = look_file(of, is_raised, &recipe, 1, &game).expect("a look");
                let (near, far) = drawn_on_the_ds(&glb, of, is_raised, &game).expect("counted");
                let mut block = OwnBlock {
                    environment,
                    stands_for: p.id,
                    ground: Default::default(),
                    raised: Default::default(),
                };
                let part = match is_raised {
                    true => &mut block.raised,
                    false => &mut block.ground,
                };
                part.look = Some(Look::new(&glb));
                let file = BlockFile::new(block, BlockId([1; 8]), "Hill", [1; 3]);
                let looks = block_looks(&file, &game).expect("for a copy");
                let of_it = |is_far: bool| {
                    let mut all = looks.iter().filter(|l| l.far == is_far);
                    all.next().map(|l| [l.polygons, l.corners])
                };
                assert_eq!((Some(near), far), (of_it(false), of_it(true)), "{of}");
                count += 1;
            }
        }
    }
    assert!(count > 8, "{count}");
}
