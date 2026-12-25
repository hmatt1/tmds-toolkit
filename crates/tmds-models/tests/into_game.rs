//! Blocks out of a recipe alone into a copy of the game: `TMDS_ROM=<rom> cargo test -p tmds-models --test into_game -- --include-ignored`.

use std::time::Instant;

use tmds_core::blocks::lift::{Ground, fields, points};
use tmds_core::blocks::{BlockFile, BlockId, BlockName, GROUND_RULE, OwnBlock, Part, Recipe};
use tmds_core::game_copy::GameCopy;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_models::into_game::{
    for_a_copy, looks_of, other_ground_of, unseen_paint, with_game, with_its_looks,
};

/// As a track carries it: what is driven on, and what it was made of. No look.
fn bare(
    id: u8,
    cm: i16,
    paint: Option<Ground>,
    library: &TrackLibrary,
    vfs: &Vfs<'_>,
) -> BlockFile {
    let environment = Environment::Stadium;
    let name = BlockName { environment, id };
    let mut heights = vec![0; points([1, 1])];
    heights[40] = cm;
    let mut recipe = Recipe::new(name, [1, 1], heights);
    recipe.grounds = paint.map(|g| (GROUND_RULE, vec![Some(g); fields([1, 1])]));
    let read = |p: &str| {
        vfs.read_path(p)
            .map(|b| b.into_owned())
            .map_err(|e| e.to_string())
    };
    let made = recipe.make(&library.catalog, &read).expect("a block");
    recipe.note(&made);
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    let own = OwnBlock {
        environment,
        stands_for: id,
        ground: part(made.ground),
        raised: part(made.raised),
    };
    let mut file = BlockFile::new(own, BlockId([id; 8]), "Hill", [1; 3]);
    file.set_recipe(&recipe);
    file
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_out_of_its_recipe_is_seen_in_the_copy() {
    let path = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
    let data = std::fs::read(path).expect("the ROM");
    let rom = Rom::open(&data).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("tracks");
    let catalog = &library.catalog;
    let all = [
        bare(0x02, 100, None, &library, &vfs),
        bare(0x01, 0, Some(Ground::Sand), &library, &vfs),
    ];
    // As it is, its paint would not be seen.
    let other = other_ground_of(&all[1], &vfs, catalog);
    assert!(unseen_paint(&all[1], &other).is_some());

    let clock = Instant::now();
    let files = all.each_ref().map(|f| {
        let made = with_game(&vfs, catalog, |game| with_its_looks(f, 1, game));
        made.expect("the game").expect("a look")
    });
    println!("looks out of recipes: {:?}", clock.elapsed());
    for f in &files {
        assert!(
            [false, true]
                .iter()
                .all(|r| f.block.part(*r).look.is_some())
        );
        assert_eq!(unseen_paint(f, &other_ground_of(f, &vfs, catalog)), None);
        let again = with_game(&vfs, catalog, |game| with_its_looks(f, 1, game));
        assert!(
            again.expect("the game").expect("as it is") == *f,
            "one that has a look keeps it"
        );
    }
    let clock = Instant::now();
    let looks = looks_of(&files.iter().collect::<Vec<_>>(), &vfs, catalog).expect("the game");
    let looks: Vec<_> = looks
        .into_iter()
        .map(|l| l.expect("the DS's form"))
        .collect();
    println!("the DS's form: {:?}", clock.elapsed());
    let clock = Instant::now();
    let both: Vec<_> = files.iter().zip(looks.iter().map(Vec::as_slice)).collect();
    let made = for_a_copy(&both, &library, &vfs).expect("they go together");
    println!("together, and on all tracks: {:?}", clock.elapsed());
    // What is driven on and both looks, on the ground and raised.
    assert_eq!(
        made.changes.len(),
        2 * 2 * 3,
        "{:?}",
        made.changes.iter().map(|c| &c.path).collect::<Vec<_>>()
    );
    assert!(made.tracks.iter().any(|t| t.is_other_ground));
    let clock = Instant::now();
    let copy = GameCopy::of(&rom, &made.changes).expect("a copy");
    println!("the copy: {:?}", clock.elapsed());
    assert_eq!(copy.bytes().len(), data.len());

    // Two for one block of the game.
    let twice = [both[0], both[0]];
    let why = for_a_copy(&twice, &library, &vfs).err().expect("refused");
    assert!(why.contains("two of these blocks stand for"), "{why}");
}
