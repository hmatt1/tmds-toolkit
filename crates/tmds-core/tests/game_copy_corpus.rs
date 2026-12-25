//! Copies of the real game (`docs/studio/own-blocks.md` 7): `TMDS_ROM=<rom> cargo test -p tmds-core --test game_copy_corpus -- --include-ignored`.
//! No copy is ever written to a disk here.

use std::sync::{Arc, OnceLock};

use tmds_core::blocks::{BlockName, OwnBlock, Part, Shape};
use tmds_core::game_copy::{Change, CopyError, GameCopy, bps, changes, size_with};
use tmds_core::pieces::{Environment, PieceList, collision_file};
use tmds_core::rom::{Rom, RomError, SUPPORTED_HEADER_CRC, sha1_hex};
use tmds_core::tracks::{PlaceOptions, ShapeSource, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

fn game() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM").filter(|v| !v.is_empty());
        let path =
            path.expect("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md");
        std::fs::read(path).expect("reading TMDS_ROM")
    })
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % n
    }
    /// That cannot be packed.
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.below(256) as u8).collect()
    }
}

fn paths(vfs: &Vfs<'_>) -> Vec<String> {
    vfs.files().map(|n| vfs.index().path(n)).collect()
}

/// Where the archive is, by the table of files.
fn archive(rom: &[u8]) -> std::ops::Range<usize> {
    let word = |at: usize| u32::from_le_bytes(rom[at..at + 4].try_into().unwrap()) as usize;
    let table = word(0x48);
    word(table + 80)..word(table + 84)
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_changed_is_the_same_game() {
    let copy = GameCopy::make(game(), &[]).unwrap();
    assert!(copy.bytes() == game());
    assert_eq!(copy.moved, 0);
    let patch = copy.patch_without_asking(game(), "").unwrap();
    assert!(patch.len() < 40, "{}", patch.len());
    // One file by itself again: packed anew, at its place or a little behind it.
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let path = "graphics/tracks/sta/straightground.hzc".to_owned();
    let bytes = vfs.read_path(&path).unwrap().into_owned();
    let copy = GameCopy::make(game(), &[Change { path, bytes }]).unwrap();
    eprintln!(
        "one file as it was, packed by us: {} files moved, patch {} bytes",
        copy.moved,
        copy.patch_without_asking(game(), "").unwrap().len()
    );
}

/// Any files, smaller and larger ones, at both ends of the archive and all over it. Each copy is compared with the original by [`GameCopy`] itself; here once more, as simply as possible.
#[test]
#[ignore = "needs TMDS_ROM"]
fn any_files_can_be_replaced() {
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let all = paths(&vfs);
    assert_eq!(all.len(), 3457);
    let zip = archive(game());
    let mut dice = Dice(21);
    let (mut full, mut most_moved) = (0, 0);
    for i in 0..60 {
        let count = [1, 2, 6, 25, 70][i % 5];
        let mut changes: Vec<Change> = Vec::new();
        while changes.len() < count {
            let at = match dice.below(6) {
                0 => dice.below(3),
                1 => all.len() - 1 - dice.below(3),
                _ => dice.below(all.len()),
            };
            if changes.iter().any(|c| c.path == all[at]) {
                continue;
            }
            let size =
                [0, 1, 40, 900, 6000, 30_000, 90_000][dice.below(if count == 70 { 7 } else { 6 })];
            let bytes = if dice.below(3) == 0 {
                vec![7; size]
            } else {
                dice.bytes(size)
            };
            changes.push(Change {
                path: all[at].clone(),
                bytes,
            });
        }
        let new: usize = changes.iter().map(|c| c.bytes.len()).sum();
        let copy = match GameCopy::make(game(), &changes) {
            Ok(copy) => copy,
            Err(CopyError::NoRoom { missing }) => {
                assert!(
                    missing > 0 && new > 140_000,
                    "{new} bytes, {missing} missing"
                );
                full += 1;
                continue;
            }
            Err(e) => panic!("{e}"),
        };
        let bytes = copy.bytes();
        assert_eq!(bytes.len(), game().len());
        assert!(bytes[..zip.start] == game()[..zip.start] && bytes[zip.end..] == game()[zip.end..]);
        let there = Rom::parse_unverified(bytes).unwrap();
        let there = Vfs::from_rom(&there).unwrap();
        for path in &all {
            let is = there.read_path(path).unwrap();
            match changes.iter().find(|c| c.path == *path) {
                Some(c) => assert!(is[..] == c.bytes[..], "{path}"),
                // Reading takes a while: not all of them every time.
                None if dice.below(20) == 0 => {
                    assert!(is == vfs.read_path(path).unwrap(), "{path}")
                }
                None => {}
            }
        }
        most_moved = most_moved.max(copy.moved);
        let patch = copy.patch_without_asking(game(), "").unwrap();
        assert!(bps::apply(game(), &patch).unwrap() == bytes);
        // The new files, and a few numbers for each file that moved: nothing of the game.
        assert!(
            patch.len() < new + 200 + 200 * count + 40 * copy.moved,
            "{} for {new} and {} moved",
            patch.len(),
            copy.moved
        );
    }
    eprintln!("{full} of 60 did not fit; up to {most_moved} files moved");
    assert!(full > 0 && full < 20 && most_moved > 2000);
}

/// How much there is room for, to the byte: what [`GameCopy::room_left`] says, wherever the file stands.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_room_is_what_it_says() {
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let all = paths(&vfs);
    let mut dice = Dice(5);
    let of = |path: &str, bytes: Vec<u8>| {
        GameCopy::make(
            game(),
            &[Change {
                path: path.into(),
                bytes,
            }],
        )
    };
    let mut least = usize::MAX;
    for path in [
        &all[0][..],
        "graphics/tracks/sta/straightground.hzc",
        &all[all.len() - 1],
    ] {
        let one = of(path, dice.bytes(1000)).unwrap();
        least = least.min(one.room_left);
        let most = 1000 + one.room_left;
        let full = of(path, dice.bytes(most)).unwrap();
        assert_eq!(full.room_left, 0, "{path}");
        assert_eq!(
            of(path, dice.bytes(most + 1)),
            Err(CopyError::NoRoom { missing: 1 }),
            "{path}"
        );
    }
    eprintln!("room for {least} bytes and more");
    assert!(least > 147_000);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn what_cannot_be_is_refused() {
    let rom = Rom::open(game()).unwrap();
    let change = |path: &str| Change {
        path: path.into(),
        bytes: vec![1],
    };
    let make = |all: &[Change]| GameCopy::make(game(), all).unwrap_err();
    assert_eq!(
        make(&[change("graphics/none.hzc")]),
        CopyError::NoSuchFile("graphics/none.hzc".into())
    );
    let one = "graphics/tracks/sta/straightground.hzc";
    assert!(matches!(
        make(&[
            change(one),
            change("Graphics/Tracks/sta/StraightGround.hzc")
        ]),
        CopyError::Twice(_)
    ));
    let large = Change {
        path: one.into(),
        bytes: vec![0; (4 << 20) + 1],
    };
    assert_eq!(make(&[large]), CopyError::TooLarge);
    // A copy is no original: no copy of a copy.
    let copy = GameCopy::make(game(), &[change(one)]).unwrap();
    assert_eq!(rom.header().header_crc, SUPPORTED_HEADER_CRC);
    let error = Rom::open(copy.bytes()).unwrap_err();
    assert_eq!(
        error,
        RomError::ChangedCopy {
            sha1: sha1_hex(copy.bytes())
        }
    );
    assert!(
        error
            .to_string()
            .contains("a changed copy of the game, or a damaged one")
            && error.to_string().contains("Open the original")
    );
    assert!(matches!(
        GameCopy::make(copy.bytes(), &[change(one)]),
        Err(CopyError::Rom(_))
    ));
    assert_eq!(
        bps::apply(
            copy.bytes(),
            &copy.patch_without_asking(game(), "").unwrap()
        ),
        Err(bps::BpsError::OtherSource)
    );
}

/// A small roof that no other block has.
fn roof(e: Environment, id: u8, raised: bool) -> Shape {
    let high = 1000 + 10 * i32::from(id) + 3 * e.index() as i32 + i32::from(raised);
    let c = [
        [-60_000, 0, -60_000],
        [-60_000, 0, 60_000],
        [60_000, 0, 60_000],
        [60_000, 0, -60_000],
        [0, high, 0],
    ];
    let t = [0, 1, 2, 3].map(|i| ([i, (i + 1) % 4, 4], 0));
    Shape::build(&c, &t, None).unwrap().0
}

/// **A copy and [`Track::wearing`](tmds_core::tracks::Track::wearing) say the same:** every block of the editor replaced at once, and every piece of the 90 races and 15 platform tracks stands on the same shape,
/// to the last byte. The second one is what 40 drives in the real game have proven.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_copy_has_the_ground_that_the_toolkit_drives_on() {
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let library = TrackLibrary::from_rom(&rom, &vfs).unwrap();
    let mut blocks = Vec::new();
    for e in Environment::ALL {
        for p in library
            .catalog
            .env(e)
            .pieces
            .values()
            .filter(|p| p.list == PieceList::TopFolder)
        {
            let part = |raised| Part {
                shape: Some(roof(e, p.id, raised)),
                ..Part::default()
            };
            // Some only for one height.
            let raised = if p.has_one_shape() || p.id % 5 == 0 {
                Part::default()
            } else {
                part(true)
            };
            blocks.push(Arc::new(OwnBlock {
                environment: e,
                stands_for: p.id,
                ground: part(false),
                raised,
            }));
        }
    }
    assert_eq!(blocks.len(), 314);
    let changed = changes(&blocks, &library.catalog).unwrap();
    let copy = GameCopy::make(game(), &changed).unwrap();
    eprintln!(
        "314 blocks, {} files, {} bytes left, {} files moved",
        changed.len(),
        copy.room_left,
        copy.moved
    );
    let there = Rom::parse_unverified(copy.bytes()).unwrap();
    let there = Vfs::from_rom(&there).unwrap();
    let size = size_with(&vfs, &changed);
    let real = |path: &str| {
        there
            .file_info(there.find(path).unwrap())
            .unwrap()
            .uncompressed_size() as usize
    };
    let (mut own, mut games, mut compared) = (0, 0, 0);
    for source in TrackSource::with_track_table() {
        let track = library
            .load(&vfs, &source, PlaceOptions::default())
            .unwrap();
        // What the game has to load is reckoned right before there is a copy.
        assert_eq!(
            track.placement.bytes_to_load(&size),
            track.placement.bytes_to_load(&real)
        );
        // The toolkit does not drive on own blocks in puzzles and in the editor's three beginnings.
        if !matches!(source.kind, TrackKind::Race | TrackKind::Platform) {
            continue;
        }
        compared += 1;
        // A layout can have 32 blocks of one's own at once. What has none in this turn is looked at in another.
        let here: Vec<_> = blocks
            .iter()
            .filter(|b| {
                b.environment == track.placement.environment
                    && track.placement.pieces.iter().any(|p| p.id == b.stands_for)
            })
            .cloned()
            .collect();
        for some in here.chunks(32) {
            let wearing = track.wearing(&library, &vfs, some).unwrap();
            assert_eq!(track.placement.pieces.len(), wearing.placement.pieces.len());
            for (a, b) in track.placement.pieces.iter().zip(&wearing.placement.pieces) {
                assert_eq!((a.id, a.cell, a.position), (b.id, b.cell, b.position));
                if !some.iter().any(|s| s.stands_for == a.id) {
                    continue;
                }
                let names = a
                    .collision_name
                    .iter()
                    .chain(a.pillars.iter().flat_map(|p| &p.collision_name));
                let others = b
                    .collision_name
                    .iter()
                    .chain(b.pillars.iter().flat_map(|p| &p.collision_name));
                assert_eq!(names.clone().count(), others.clone().count());
                for (name, other) in names.zip(others) {
                    let in_copy = there.read_path(&collision_file(name)).unwrap();
                    match wearing.placement.shape_source(other) {
                        ShapeSource::Own(shape) => {
                            assert!(in_copy[..] == *shape.bytes(), "{} {name}", source.name());
                            own += 1;
                        }
                        ShapeSource::Game(path) => {
                            assert!(
                                in_copy == vfs.read_path(&path).unwrap(),
                                "{} {name}",
                                source.name()
                            );
                            games += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{own} pieces on own shapes, {games} pieces and pillars on the game's: the same in the copy"
    );
    assert_eq!(compared, 105);
    assert!(own > 3000 && games > 500);
    // The three balloons have one shape of one's own.
    let sums = |word: &str| -> Vec<String> {
        let of = changed
            .iter()
            .filter(|c| c.path.to_ascii_lowercase().contains(word));
        of.map(|c| sha1_hex(&c.bytes)).collect()
    };
    for word in ["/balloon", "/zeppelin"] {
        let all = sums(word);
        assert!(
            all.len() == 3 && all.iter().all(|s| *s == all[0]),
            "{word}: {all:?}"
        );
    }
    let twice = [blocks[3].clone(), blocks[3].clone()];
    let name = BlockName {
        environment: blocks[3].environment,
        id: blocks[3].stands_for,
    };
    assert_eq!(
        changes(&twice, &library.catalog),
        Err(CopyError::SameBlock(name))
    );
}
