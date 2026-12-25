//! What may go along with a track, without a window and without the game.

use tmds_core::blocks::{BlockId, Day, OwnBlock, Part, Shape};
use tmds_core::pieces::Environment;

use super::*;

fn block(name: &str, id: u8, author: Option<&str>, licence: Option<Licence>) -> BlockFile {
    let at = |x: i32, y: i32, z: i32| [x * 65_536, y, z * 65_536];
    let corners = [at(-1, 0, -1), at(-1, 0, 1), at(1, 4096, 0)];
    let shape = Shape::build(&corners, &[([0, 1, 2], 1)], None);
    let own = OwnBlock {
        environment: Environment::Stadium,
        stands_for: 2,
        ground: Part {
            shape: Some(shape.expect("a shape").0),
            ..Part::default()
        },
        raised: Part::default(),
    };
    let mut file = BlockFile::new(own, BlockId([id; 8]), name, [1; 3]);
    (file.author, file.licence) = (author.map(str::to_owned), licence);
    file.changed = Day::parse("2026-12-24");
    // As it comes out of the library.
    BlockFile::read(&file.write().expect("a file")).expect("reads")
}

/// Without the game nobody can say more: the makers have nothing against it.
fn asks_nobody() -> Result<(), String> {
    Err("nobody can tell whether something of the game is in its look".into())
}

/// `tmds blocks make --based-on` and *Change it* empty author and licence: they were somebody else's to say. That is no way around what those have said.
#[test]
fn a_change_does_not_get_around_whoever_wants_to_be_asked() {
    // Without the game nobody can say whether something of it is in the shape: whoever gets so far may go along as far as the makers are concerned.
    let based_on = |all: &[Option<Licence>]| {
        let mut file = block("First", 1, Some("Jo"), all[0].clone());
        for (i, next) in (2..).zip(&all[1..]) {
            file = file.as_ones_own(BlockId([i; 8]));
            file.licence.clone_from(next);
        }
        let file = file.as_ones_own(BlockId([99; 8]));
        assert_eq!(file.licence, None);
        may_go(
            &BlockFile::read(&file.write().expect("a file")).expect("reads"),
            None,
        )
    };
    assert_eq!(may_go(&block("Mine", 1, None, None), None), asks_nobody());
    assert_eq!(
        may_go(&block("Mine", 1, None, Some(Licence::CcBy)), None),
        asks_nobody()
    );
    let ask = Some(Licence::Ask);
    let refused = may_go(&block("Mine", 1, None, ask.clone()), None);
    assert!(refused.is_err() && refused != asks_nobody());
    let free = Some(Licence::Cc0);
    assert_eq!(based_on(std::slice::from_ref(&free)), asks_nobody());
    assert_eq!(
        based_on(&[Some(Licence::CcBy), free.clone()]),
        asks_nobody()
    );
    for chain in [
        vec![ask.clone()],
        vec![None],
        vec![Some(Licence::Other("mine".into()))],
        // However many changes ago that was.
        vec![ask, free.clone(), free.clone()],
        vec![free.clone(), None, free],
    ] {
        let said = based_on(&chain);
        assert!(said.is_err_and(|why| why.contains("based on")), "{chain:?}");
    }
}

/// Whoever has said that changes stay under the same licence has said it for these as well.
#[test]
fn a_change_keeps_to_the_licence_before_it() {
    let changed = |before: Licence, own: Option<Licence>| {
        let mut file = block("Theirs", 1, Some("Jo"), Some(before)).as_ones_own(BlockId([2; 8]));
        file.licence = own;
        may_go(&file, None)
    };
    let (sa, nc) = (Licence::CcBySa, Licence::CcByNc);
    assert_eq!(changed(sa.clone(), Some(sa.clone())), asks_nobody());
    assert_eq!(changed(nc.clone(), Some(nc.clone())), asks_nobody());
    assert_eq!(changed(Licence::CcBy, Some(nc.clone())), asks_nobody());
    for (before, own) in [
        (sa.clone(), Licence::Cc0),
        (sa.clone(), Licence::CcBy),
        (sa.clone(), nc.clone()),
        (nc.clone(), sa.clone()),
        (Licence::CcBy, Licence::Cc0),
    ] {
        let said = changed(before.clone(), Some(own.clone()));
        assert!(
            said.is_err_and(|w| w.contains("allows more")),
            "{before:?} {own:?}"
        );
    }
    for before in [sa, nc] {
        let said = changed(before.clone(), None);
        assert!(
            said.is_err_and(|w| w.contains("no licence yet")),
            "{before:?}"
        );
    }
    assert_eq!(changed(Licence::CcBy, None), asks_nobody());
}

/// Nobody finds out afterwards what they have given away.
#[test]
fn it_is_said_what_goes_along_with_a_block() {
    assert_eq!(
        tells(&block("Hill", 1, Some("Jo"), Some(Licence::CcBy))),
        "It goes along whole, with its name, who made it (Jo), its licence (CC-BY-4.0) and the day it was changed (2026-12-24)."
    );
    let mine = block("Hill", 1, Some("Jo"), Some(Licence::Cc0)).as_ones_own(BlockId([2; 8]));
    let mut mine = mine;
    mine.licence = Some(Licence::CcBy);
    let mut mine = mine.as_ones_own(BlockId([3; 8]));
    mine.changed = None;
    assert_eq!(
        tells(&mine),
        "It goes along whole, with its name and the blocks it is based on (\"Hill\", CC-BY-4.0; \"Hill\" by Jo, CC0-1.0)."
    );
}
