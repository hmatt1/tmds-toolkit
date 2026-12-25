//! Copies of the real game (`docs/studio/own-blocks.md` 7): `TMDS_ROM=<rom> cargo test -p tmds-core --test game_copy_corpus -- --include-ignored`.
//! No copy is ever written to a disk here.

mod common;

use std::sync::{Arc, OnceLock};

use tmds_core::blocks::{BlockFile, BlockName, GamesShapes, OwnBlock, Part, Shape};
use tmds_core::game_copy::{
    Change, CopyError, DsLooks, ForTheGame, GameCopy, beside, bps, changes, size_with,
};
use tmds_core::graphics2d::BlockIcons;
use tmds_core::pieces::{Catalog, Environment, FolderEntry, PieceList, collision_file, model_file};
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
    let bare = |all: &[Arc<OwnBlock>]| -> Vec<ForTheGame> {
        all.iter().cloned().map(ForTheGame::without_looks).collect()
    };
    let changed = changes(&bare(&blocks), &vfs, &library.catalog).unwrap();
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
        changes(&bare(&twice), &vfs, &library.catalog),
        Err(CopyError::SameBlock(name))
    );
}

/// A look goes where the game has a model, and nowhere else: not every block has one for the distance. A block without one of its own keeps the game's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn looks_go_where_the_game_has_a_model() {
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let catalog = Catalog::from_rom(&rom, &vfs).unwrap();
    let (mut without_far, mut files) = (0, 0);
    for environment in Environment::ALL {
        for p in catalog.env(environment).pieces.values() {
            let block = Arc::new(OwnBlock {
                environment,
                stands_for: p.id,
                ground: Part::default(),
                raised: Part::default(),
            });
            let bytes = |s: &str| Some(s.as_bytes().into());
            let looks = DsLooks([
                [bytes("ground"), bytes("ground far")],
                [bytes("raised"), bytes("raised far")],
            ]);
            let all = changes(
                &[ForTheGame {
                    block: block.clone(),
                    looks,
                }],
                &vfs,
                &catalog,
            );
            let all = all.unwrap();
            assert!(all.iter().all(|c| vfs.find(&c.path).is_some()));
            for c in &all {
                let is_far = c.path.ends_with("_low.nsbmd");
                assert_eq!(c.bytes.ends_with(b"far"), is_far, "{}", c.path);
                let is_ground = c.bytes.starts_with(b"ground");
                let ground = p.ground_model(environment).unwrap_or_default();
                let of = |m: &str| c.path.eq_ignore_ascii_case(&model_file(m));
                let is_there = of(&ground) || of(&format!("{ground}_low"));
                assert!(is_ground == (is_there || p.has_one_shape()), "{}", c.path);
            }
            let near = all.iter().filter(|c| !c.path.ends_with("_low.nsbmd"));
            without_far += usize::from(2 * near.count() != all.len());
            files += all.len();
            let none = changes(&[ForTheGame::without_looks(block)], &vfs, &catalog);
            assert_eq!(none.unwrap(), []);
        }
    }
    eprintln!("{files} files, {without_far} blocks without a model for the distance somewhere");
    assert!(files > 700 && without_far > 0);
}

/// Files that the game does not have. The archive, its index and the table of files keep their places and lengths, and with them the seals over header, programs, overlays and that table.
#[test]
#[ignore = "needs TMDS_ROM"]
fn new_files_come_in_and_nothing_grows() {
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let mut dice = Dice(8);
    let new = |i: usize, bytes: Vec<u8>| Change {
        path: format!("Graphics/Tracks/sta/N{i}.hzc"),
        bytes,
    };
    let mut most = 0;
    for count in [1, 6, 60, 180] {
        let added: Vec<Change> = (0..count)
            .map(|i| new(i, dice.bytes(1 + 30 * i % 700)))
            .collect();
        let changes = [Change {
            path: "graphics/tracks/sta/straightground.hzc".into(),
            bytes: dice.bytes(3000),
        }];
        let copy = match GameCopy::with_new(&rom, &changes, &added) {
            Ok(copy) => copy,
            Err(e) => {
                eprintln!("{count} new files: {e}");
                continue;
            }
        };
        most = count;
        let bytes = copy.bytes();
        assert_eq!(bytes.len(), game().len());
        let there = Rom::parse_unverified(bytes).unwrap();
        // Header, programs, overlays, table of files: all but three files of the ROM.
        let outside = ["vfs.bin", "vfs.dat", "vfs.zip"].map(|n| {
            let id = usize::from(rom.fs().find(n).unwrap());
            assert_eq!(rom.fs().fat[id], there.fs().fat[id], "{n}");
            rom.fs().fat[id].start as usize..rom.fs().fat[id].end as usize
        });
        let mut masked = [bytes.to_vec(), game().to_vec()];
        for m in &mut masked {
            outside.iter().for_each(|r| m[r.clone()].fill(0));
        }
        assert!(masked[0] == masked[1]);
        let there = Vfs::from_rom(&there).unwrap();
        assert_eq!(there.files().count(), 3457 + count);
        for c in &added {
            assert!(
                there.read_path(&c.path).unwrap()[..] == c.bytes[..],
                "{}",
                c.path
            );
        }
        eprintln!(
            "{count} new files: {} bytes left, {} files moved, {} bytes of names unused",
            copy.room_left,
            copy.moved,
            there.index().accounting().unused_name_bytes
        );
        assert!(copy.patch_without_asking(game(), "").is_ok());
    }
    assert!(most >= 60);
    let twice = |a: &str, b: &str| {
        let of = |p: &str| Change {
            path: p.into(),
            bytes: vec![1],
        };
        GameCopy::with_new(&rom, &[], &[of(a), of(b)])
            .unwrap_err()
            .to_string()
    };
    assert!(
        twice("graphics/tracks/sta/a.hzc", "Graphics/Tracks/STA/A.hzc").contains("there is a file")
    );
    assert!(
        twice(
            "graphics/tracks/sta/a.hzc",
            "graphics/tracks/sta/straightair.hzc"
        )
        .contains("there is a file")
    );
    assert!(twice("graphics/tracks/sta/a.hzc", "graphics/none/a.hzc").contains("no folder"));
    // Nothing new: the index comes out with its old contents, and every old path is found.
    let (bin, dat) = vfs.index().with_files(&[]).unwrap();
    let again = tmds_core::vfs::VfsIndex::parse(&bin, tmds_core::vfs::VfsDat::parse(&dat).unwrap())
        .unwrap();
    assert!(
        vfs.files().all(|n| again.path(n) == vfs.index().path(n)
            && again.file_word(n) == vfs.index().file_word(n))
    );
}

/// Blocks beside the game's: the catalogue has them, the editor has them in the folder of the old one, their files and icons are there, and every block of the game is as before.
#[test]
#[ignore = "needs TMDS_ROM"]
fn blocks_can_stand_beside_the_games() {
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let old = Catalog::from_rom(&rom, &vfs).unwrap();
    let own = |environment: Environment, id: u8, raised: bool| {
        let part = |r| Part {
            shape: Some(roof(environment, id, r)),
            ..Part::default()
        };
        let raised = if raised { part(true) } else { Part::default() };
        Arc::new(OwnBlock {
            environment,
            stands_for: id,
            ground: part(false),
            raised,
        })
    };
    let s = Environment::Stadium;
    let blocks = [
        own(s, 2, true),
        own(s, 2, false),
        own(Environment::Desert, 2, false),
    ];
    let bare = blocks.clone().map(ForTheGame::without_looks);
    let all = beside(&rom, &vfs, &old, &bare).unwrap();
    let copy = GameCopy::with_new(&rom, &all.changes, &all.added).unwrap();
    eprintln!(
        "{:?}: {} files, {} bytes left",
        all.names,
        all.added.len(),
        copy.room_left
    );
    let there = Rom::parse_unverified(copy.bytes()).unwrap();
    let files = Vfs::from_rom(&there).unwrap();
    let new = Catalog::from_rom(&there, &files).unwrap();
    for (name, block) in all.names.iter().zip(&blocks) {
        let e = name.environment;
        let (a, b) = (
            &old.env(e).pieces[&block.stands_for],
            &new.env(e).pieces[&name.id],
        );
        assert_eq!(
            (a.shape_id, a.cost, a.env_cost, a.list),
            (b.shape_id, b.cost, b.env_cost, b.list)
        );
        assert!(
            !old.env(e).pieces.contains_key(&name.id) && b.has_one_shape() == a.has_one_shape()
        );
        let holds = |id: u8| {
            new.env(e)
                .folders
                .iter()
                .position(|f| f.entries.iter().any(|x| x.1 == FolderEntry::Piece { id }))
        };
        assert_eq!(holds(name.id), holds(block.stands_for));
        let read = |m: &str| files.read_path(&collision_file(m)).unwrap().into_owned();
        assert!(read(&b.ground_model(e).unwrap()) == *block.ground.shape.as_ref().unwrap().bytes());
        for (mine, theirs) in b.models(e).iter().zip(a.models(e)) {
            assert!(
                files.read_path(&model_file(mine)).unwrap()
                    == vfs.read_path(&model_file(&theirs)).unwrap()
            );
        }
        let icons = |r: &Rom<'_>, v: &Vfs<'_>, id: u8| {
            BlockIcons::load(r, v, e)
                .unwrap()
                .icon(id)
                .unwrap()
                .unwrap()
        };
        let (is, was) = (
            icons(&there, &files, name.id),
            icons(&rom, &vfs, block.stands_for),
        );
        let other = is
            .rgba()
            .iter()
            .zip(was.rgba())
            .filter(|(a, b)| a != b)
            .count();
        assert!(other > 0 && other <= 4 * 140, "{other}");
        assert_eq!(icons(&there, &files, block.stands_for), was);
    }
    for e in Environment::ALL {
        for (id, p) in &old.env(e).pieces {
            // Only the place in the walk is another one behind a new row.
            let walk_index = new.env(e).pieces[id].walk_index;
            assert_eq!(
                new.env(e).pieces[id],
                tmds_core::pieces::Piece {
                    walk_index,
                    ..p.clone()
                }
            );
        }
        let more = all.names.iter().filter(|n| n.environment == e).count();
        assert_eq!(new.env(e).pieces.len(), old.env(e).pieces.len() + more);
        for (a, b) in old.env(e).folders.iter().zip(&new.env(e).folders) {
            assert_eq!((&a.name, a.parent), (&b.name, b.parent));
            assert!(b.entries.starts_with(&a.entries));
        }
    }
    // No patch, whatever is asked: the game's own files would be in it.
    let files: Vec<(BlockFile, DsLooks)> = Vec::new();
    assert!(matches!(
        copy.patch(game(), &files, &old, &GamesShapes::read(&vfs, &old)),
        Err(CopyError::Wrong(_))
    ));
    // With pillars: a raised shape of its own, and not one that another has. Then its pillars are those of the old one.
    let r = Environment::Rally;
    let turbo = own(r, 0x4c, true);
    let two = [turbo.clone(), own(r, 0x4c, false)].map(ForTheGame::without_looks);
    let turbo = ForTheGame::without_looks(turbo);
    for some in [&two[1..], &[turbo.clone(), turbo.clone()], &two] {
        let error = beside(&rom, &vfs, &old, some).unwrap_err().to_string();
        assert!(error.contains("a raised shape of its own"), "{error}");
    }
    let all = beside(&rom, &vfs, &old, &two[..1]).unwrap();
    let copy = GameCopy::with_new(&rom, &all.changes, &all.added).unwrap();
    let there = Rom::parse_unverified(copy.bytes()).unwrap();
    let new = Catalog::from_rom(&there, &Vfs::from_rom(&there).unwrap()).unwrap();
    let parts = |c: &Catalog, id: u8| c.env(r).pieces[&id].combo_parts;
    assert!(parts(&old, 0x4c).is_some());
    assert_eq!(parts(&new, all.names[0].id), parts(&old, 0x4c));
    for (id, why) in [(4, "known to the program"), (0x2d, "by its number")] {
        let e = if id == 4 { s } else { Environment::Rally };
        let error = beside(
            &rom,
            &vfs,
            &old,
            &[ForTheGame::without_looks(own(e, id, false))],
        )
        .unwrap_err();
        assert!(
            matches!(error, CopyError::CannotAdd(..)) && error.to_string().contains(why),
            "{error}"
        );
    }
}

/// The archive of a copy as another tool would pack it: every file in turn with its name in front, nothing between them. The contents and the names are all that such a tool goes by.
fn repacked(
    vfs: &Vfs<'_>,
    without: Option<&str>,
    other: &dyn Fn(&str, &mut Vec<u8>),
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let (mut zip, mut list, mut words, mut names) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for r in vfs.zip().central_records().unwrap() {
        if without.is_some_and(|w| r.name.eq_ignore_ascii_case(w.as_bytes())) {
            continue;
        }
        let mut bytes = vfs.zip().read(&r).unwrap().into_owned();
        other(std::str::from_utf8(r.name).unwrap(), &mut bytes);
        let sums = [
            crc32fast::hash(&bytes),
            bytes.len() as u32,
            bytes.len() as u32,
        ]
        .map(u32::to_le_bytes)
        .concat();
        let len = (r.name.len() as u16).to_le_bytes();
        let at = (zip.len() as u32).to_le_bytes();
        words.push(list.len() as u32);
        names.push(String::from_utf8(r.name.to_vec()).unwrap());
        list.extend(
            [
                &b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0"[..],
                &sums,
                &len,
                &[0; 12],
                &at,
                r.name,
            ]
            .concat(),
        );
        zip.extend(
            [
                &b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0"[..],
                &sums,
                &len,
                &[0, 0],
                r.name,
                &bytes,
            ]
            .concat(),
        );
    }
    let (count, at) = (
        (names.len() as u16).to_le_bytes(),
        (zip.len() as u32).to_le_bytes(),
    );
    let size = (list.len() as u32).to_le_bytes();
    zip.extend(&list);
    zip.extend(
        [
            &b"PK\x05\x06\0\0\0\0"[..],
            &count,
            &count,
            &size,
            &at,
            &[0, 0],
        ]
        .concat(),
    );
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (dat, bin) = common::build_index(&names, &words);
    (dat, bin, zip)
}

/// A line of copies, each made like the one before: numbers stay, also those of blocks that are gone, and the list is found again, also after another tool has packed the archive.
#[test]
#[ignore = "needs TMDS_ROM"]
fn numbers_stay_from_copy_to_copy() {
    use tmds_core::blocks::BlockId;
    use tmds_core::game_copy::numbers::{LIST, Numbers, NumbersError, add_to_game, replaced_in};
    let rom = Rom::open(game()).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let catalog = Catalog::from_rom(&rom, &vfs).unwrap();
    let file = |n: u8, e: Environment, id: u8| {
        let part = |raised| Part {
            shape: Some(roof(e, id.wrapping_add(n), raised)),
            ..Part::default()
        };
        let piece = &catalog.env(e).pieces[&id];
        let raised = if piece.has_one_shape() || n.is_multiple_of(2) {
            Part::default()
        } else {
            part(true)
        };
        let own = OwnBlock {
            environment: e,
            stands_for: id,
            ground: part(false),
            raised,
        };
        BlockFile::new(
            own,
            BlockId([n; 8]),
            &format!("Block {n}"),
            catalog.shape(piece).unwrap().size,
        )
    };
    let (s, d, r) = (
        Environment::Stadium,
        Environment::Desert,
        Environment::Rally,
    );
    let [a, b, c, e] = [
        file(1, s, 2),
        file(2, s, 2),
        file(3, d, 2),
        file(5, r, 0x4c),
    ];
    let none = Numbers::default();
    let (one, given) =
        add_to_game(&rom, &catalog, &[a.clone(), b.clone(), e.clone()], &none).unwrap();
    eprintln!("numbers {:?}, {} bytes left", given.numbers, one.room_left);
    assert!(given.missing.is_empty() && given.changed.is_empty());
    let numbers = Numbers::of_copy(one.bytes(), &rom).unwrap();
    assert_eq!(numbers, given.next);

    // Without the first, with a new one, in another order.
    let (two, then) =
        add_to_game(&rom, &catalog, &[c.clone(), e.clone(), b.clone()], &numbers).unwrap();
    assert_eq!(then.numbers[1..], [given.numbers[2], given.numbers[1]]);
    assert_eq!(
        then.missing
            .iter()
            .map(|m| (m.number, m.id))
            .collect::<Vec<_>>(),
        [(given.numbers[0], a.id)]
    );
    let numbers = Numbers::of_copy(two.bytes(), &rom).unwrap();
    assert_eq!(
        (numbers.number_of(&a), numbers.number_of(&b)),
        (None, Some(given.numbers[1]))
    );
    // It comes back, and gets its own again.
    let (three, last) = add_to_game(&rom, &catalog, std::slice::from_ref(&a), &numbers).unwrap();
    assert_eq!((last.numbers[0], last.missing.len()), (given.numbers[0], 3));
    assert_eq!(
        Numbers::of_copy(three.bytes(), &rom).unwrap().list().len(),
        4
    );

    // Packed by another tool: the list is a file like any other. If a tool drops it, that is noticed and nothing is guessed.
    let there = Rom::parse_unverified(two.bytes()).unwrap();
    let copied = Vfs::from_rom(&there).unwrap();
    let read = |without: Option<&str>, other: &dyn Fn(&str, &mut Vec<u8>)| {
        let (dat, bin, zip) = repacked(&copied, without, other);
        let again = Vfs::new(&dat, &bin, &zip).unwrap();
        let new = Catalog::from_rom(&there, &again).unwrap();
        Numbers::read(&again, &new, &vfs, &catalog)
    };
    let as_it_is = |_: &str, _: &mut Vec<u8>| {};
    assert_eq!(read(None, &as_it_is).unwrap(), numbers);
    assert!(matches!(
        read(Some(LIST), &as_it_is),
        Err(NumbersError::NoList(_))
    ));

    // The right numbers, but another shape under one of them: in the copy, or by the list.
    let (this, that) = (
        given.numbers[1],
        format!("Own{:02X}.hzc", given.numbers[1].id),
    );
    let theirs = c.block.ground.shape.as_ref().unwrap().bytes();
    let other_shape = |name: &str, bytes: &mut Vec<u8>| {
        if name.ends_with(&that) {
            *bytes = theirs.to_vec();
        }
    };
    let sum: String = b
        .block
        .ground
        .shape
        .as_ref()
        .unwrap()
        .sum()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let other_sum = |name: &str, bytes: &mut Vec<u8>| {
        if name == LIST {
            let text = String::from_utf8(bytes.clone()).unwrap();
            assert!(text.contains(&sum));
            *bytes = text.replace(&sum, &"0".repeat(40)).into_bytes();
        }
    };
    for tampered in [&other_shape as &dyn Fn(&str, &mut Vec<u8>), &other_sum] {
        assert_eq!(read(None, tampered), Err(NumbersError::NotAsListed(this)));
    }

    // A copy whose blocks were added without a list; one whose list says something else; the game; no game.
    let bare = |b: &BlockFile| ForTheGame::without_looks(b.block.clone());
    let plain = beside(&rom, &vfs, &catalog, &[bare(&a)]).unwrap();
    let copy = GameCopy::with_new(&rom, &plain.changes, &plain.added).unwrap();
    assert!(matches!(
        Numbers::of_copy(copy.bytes(), &rom),
        Err(NumbersError::NoList(_))
    ));
    let mut added = plain.added.clone();
    added.push(Change {
        path: LIST.into(),
        bytes: given.next.to_bytes(),
    });
    let copy = GameCopy::with_new(&rom, &plain.changes, &added).unwrap();
    assert!(matches!(
        Numbers::of_copy(copy.bytes(), &rom),
        Err(NumbersError::NotAsListed(_))
    ));
    assert_eq!(Numbers::of_copy(game(), &rom), Err(NumbersError::TheGame));
    assert!(matches!(
        Numbers::of_copy(&game()[1..], &rom),
        Err(NumbersError::Rom(_))
    ));

    // Blocks that were replaced have no list: a copy with them has none, and can be a patch as before. Which ones they are can be seen.
    let copy = GameCopy::of(
        &rom,
        &changes(&[bare(&a), bare(&c)], &vfs, &catalog).unwrap(),
    )
    .unwrap();
    assert_eq!(Numbers::of_copy(copy.bytes(), &rom).unwrap(), none);
    let is = replaced_in(copy.bytes(), &rom, &catalog).unwrap();
    assert_eq!(is, [a.stands_for(), c.stands_for()]);
    assert_eq!(replaced_in(two.bytes(), &rom, &catalog).unwrap(), []);
}
