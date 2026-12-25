//! Giving tracks away and taking them, with made-up blocks. With the game's own: `tests/build_with_the_game.rs`.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::blocks::{BlockFile, BlockId, OwnBlock, Part as BlockPart, Shape};
use tmds_core::build::{Block, Layout};
use tmds_core::ghosts::{Ghost, TrackLayout};
use tmds_core::pieces::Environment;
use tmds_core::tracks::KindSums;
use tmds_sim::ghost::{About, Extra, read_extra, write_ghost_driven};
use tmds_sim::{Buttons, NO_PIECE, RunStart};

use super::super::made_up::games_track;
use super::*;

#[path = "share_own_tests.rs"]
mod own;

const STA: Environment = Environment::Stadium;
const PERSON: Caller = Caller::Person;
const PROGRAM: Caller = Caller::Connection(3);

fn session() -> Session {
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(super::super::made_up::kit())));
    s.set_now(1000);
    s.set_chance(7);
    s
}

fn ok(s: &mut Session, name: &str, params: Json) -> Json {
    s.call(PERSON, name, params)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn at(id: u8, x: u8, y: u8, z: u8) -> Block {
    let cell = [x, y, z];
    Block {
        id,
        cell,
        turn: 0,
        own: None,
    }
}

/// The game's track one cell further, without its finish, with a road of one's own of `own` blocks.
fn copy(own: u8) -> Layout {
    let all = games_track().layout;
    let mut blocks: Vec<Block> = all.blocks().map(|(_, b)| b).collect();
    blocks.pop();
    blocks.iter_mut().for_each(|b| b.cell[0] += 1);
    blocks.extend((0..own).map(|n| at(1, 15, n, 3)));
    Layout::from_blocks(STA, &blocks).expect("few")
}

/// With everything in its file that is nobody else's business.
fn bring(s: &mut Session, layout: &Layout) -> u32 {
    let rows = layout.blocks().map(|(_, b)| {
        let [x, y, z] = b.cell;
        json!([block_name(STA, b.id), x, y, z, b.turn])
    });
    let rows: Vec<Json> = rows.collect();
    let file = json!({ "format": "tmds-track", "version": 1, "needs": 1, "id": "5f0c9a1be2d34477", "name": "Annas Hof",
        "author": "Anna Muster", "changed": 1798120000, "environment": "stadium", "time_of_day": "sunset", "kind": "race", "laps": 4,
        "blocks": rows, "begun_from": { "track": "sta/easy/0", "layout": "secret" }, "source": "C:/Users/anna", "weather": "wet",
        "times": [{ "layout": "11".repeat(20), "kind": "race", "time_raw": 5, "driver": "Anna" }],
        "before": [{ "when": 77, "laps": 1, "blocks": [["sta/0x04", 8, 0, 17, 0]] }] });
    s.bring_track(file.to_string().as_bytes()).expect("a track")
}

fn json_of(bytes: &[u8]) -> Json {
    serde_json::from_slice(bytes).expect("JSON")
}

fn read_in(s: &Session, bytes: &[u8]) -> Result<TrackFromFile, Error> {
    s.state().building.kit().expect("a game").read_shared(bytes)
}

fn why(e: &Error) -> &str {
    let why = e.data.iter().find(|(k, _)| *k == "why");
    why.and_then(|(_, w)| w.as_str()).unwrap_or("")
}

/// A drive on this layout, with everything in its file that somebody may not want to give away.
fn ghost_on(layout: TrackLayout) -> Vec<u8> {
    let mut world = crate::made_up::ground();
    let id = Arc::make_mut(&mut world.track)
        .id
        .as_mut()
        .expect("a track");
    id.layout = layout;
    id.name = None;
    let start = RunStart {
        before: Buttons(0),
        piece_ahead: NO_PIECE,
    };
    let mut d = tmds_sim::Drive::new(world, start);
    d.extend(&[Buttons::ACCELERATE; 500]).expect("goes");
    d.advance(usize::MAX);
    let about = About {
        skin: Some(3),
        driver: Some("Anna Muster".into()),
        date_utc: Some(20_000),
        with_track: true,
    };
    write_ghost_driven(&d, &about, Some(0)).expect("a ghost")
}

fn plain_layout(l: &Layout) -> TrackLayout {
    TrackLayout::of_blocks(STA, 1, l.blocks().map(|(_, b)| b))
}

fn small_hill() -> BlockFile {
    let at = |x: i32, y: i32, z: i32| [x * 65_536, y, z * 65_536];
    let corners = [at(-1, 0, -1), at(-1, 0, 1), at(1, 4096, 0)];
    let shape = Shape::build(&corners, &[([0, 1, 2], 1)], None);
    let block = OwnBlock {
        environment: STA,
        stands_for: 1,
        ground: BlockPart {
            shape: Some(shape.expect("a shape").0),
            ..BlockPart::default()
        },
        raised: BlockPart::default(),
    };
    BlockFile::new(block, BlockId([7; 8]), "Small hill", [1; 3])
}

/// The same layout with this block in place of every block 1 (`docs/formats/studio-ghost.md` 2.5).
fn with_block(l: &Layout, block: &BlockFile) -> TrackLayout {
    let kind = KindSums {
        stands_for: 1,
        ground: block.block.ground.shape.as_ref().expect("a shape").sum(),
        raised: KindSums::NONE,
    };
    let mut bytes = b"tmds-layout-2\0".to_vec();
    bytes.extend(&plain_layout(l).bytes()[14..]);
    bytes.push(1);
    bytes.extend(kind.to_bytes());
    bytes.extend(l.blocks().map(|(_, b)| u8::from(b.id == 1)));
    TrackLayout::parse(&bytes).expect("a layout")
}

#[test]
fn a_file_has_neither_the_games_layout_nor_anything_private() {
    let mut s = session();
    let n = bring(&mut s, &copy(6));
    let shared = s.share_track(n, &GoesAlong::default()).expect("a file");
    assert_eq!(names(&shared.goes_on_from), ["sta/easy/0"]);
    let j = json_of(&shared.bytes);
    assert_eq!((&j["needs"], &j["laps"]), (&json!(3), &json!(4)));
    assert_eq!(
        j["from"],
        json!([{ "track": "sta/easy/0", "moved": [1, 0, 0], "rotation": 0 }])
    );
    let blocks = j["blocks"].as_array().expect("a list");
    assert_eq!(blocks[0], json!([0, 0, 19]));
    assert_eq!(blocks.len(), 7, "one's own, and one run");
    let mut fields: Vec<&str> = j
        .as_object()
        .expect("fields")
        .keys()
        .map(String::as_str)
        .collect();
    fields.sort_unstable();
    let known = [
        "blocks",
        "environment",
        "format",
        "from",
        "kind",
        "laps",
        "layout",
        "needs",
        "time_of_day",
        "version",
    ];
    assert_eq!(fields, known);
    let text = String::from_utf8(shared.bytes.clone()).expect("text");
    for private in ["Anna", "5f0c", "secret", "Users", "wet", "17981"] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    assert!(text.len() < 600, "{}", text.len());

    // Somebody else opens it: the same track to drive on, and theirs.
    let mut friend = session();
    let one = read_in(&friend, &shared.bytes).expect("reads");
    assert!(!one.has_name);
    let (m, is_new) = friend
        .bring_shared(&one, Some("Der Hof.x"), PERSON)
        .expect("comes");
    assert!(is_new);
    let (a, b) = (s.state().doc.built(n), friend.state().doc.built(m));
    let (a, b) = (a.expect("there"), b.expect("there"));
    assert!(a.layout.has_same_blocks(&b.layout));
    assert_eq!((a.laps, &*b.name), (b.laps, "Der Hof.x"));
    let record = friend.state().building.record(m).expect("a record");
    assert!(record.id.is_some() && record.times.is_empty() && record.before.is_empty());
    assert_eq!(file::time_word(record.time_of_day()), "sunset");
    // It is stored like any other, in the form that every version reads.
    assert_eq!(
        json_of(&friend.track_to_store(m).expect("a file"))["needs"],
        1
    );
    // Once more it is the one that is there, until somebody has changed that.
    assert_eq!(
        friend.bring_shared(&one, None, PERSON).expect("there"),
        (m, false)
    );
    ok(
        &mut friend,
        "build.place",
        json!({ "track": "t1", "blocks": [{ "block": "sta/0x01", "cell": [0, 0, 0] }] }),
    );
    assert_eq!(
        friend.bring_shared(&one, None, PERSON).expect("comes"),
        (2, true)
    );
    // A program does not get to know in that way that the person has it.
    assert_eq!(
        friend.bring_shared(&one, None, PROGRAM).expect("comes"),
        (3, true)
    );
}

#[test]
fn names_go_along_only_if_somebody_says_so() {
    let mut s = session();
    let n = bring(&mut s, &copy(6));
    let with = GoesAlong {
        name: true,
        author: Some(" Jo \u{202e}".into()),
        ..GoesAlong::default()
    };
    let bytes = s.share_track(n, &with).expect("a file").bytes;
    let one = read_in(&s, &bytes).expect("reads");
    assert_eq!((&*one.track.name, one.has_name), ("Annas Hof", true));
    assert_eq!(one.author.as_deref(), Some("Jo"));
}

/// A track with nothing of the game in it is in the plain form, which older versions read as well.
#[test]
fn ones_own_track_is_in_the_plain_form() {
    let mut s = session();
    let own: Vec<Block> = (0..5).map(|n| at(1, n * 3, 0, n)).collect();
    let n = bring(&mut s, &Layout::from_blocks(STA, &own).expect("few"));
    let bytes = s
        .share_track(n, &GoesAlong::default())
        .expect("a file")
        .bytes;
    let j = json_of(&bytes);
    assert_eq!(
        (&j["needs"], &j["name"], &j["changed"]),
        (&json!(1), &json!(""), &json!(0))
    );
    assert_eq!((&j["times"], &j["before"]), (&json!([]), &json!([])));
    let text = String::from_utf8(bytes.clone()).expect("text");
    for private in ["Anna", "5f0c", "secret", "Users", "wet", "17981"] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    let one = read_in(&s, &bytes).expect("reads");
    assert_eq!((&*one.track.name, one.has_name), (NO_NAME, false));
    // An older version opens it as a track of its own.
    session().bring_track(&bytes).expect("opens");
}

#[test]
fn what_is_still_the_games_is_refused_by_its_name() {
    let mut s = session();
    let game = games_track().layout;
    for (layout, said) in [
        (game.clone(), "this is Stadium B1 as the game has it."),
        (
            copy(3),
            "this is Stadium B1 as the game has it, but for 4 blocks.",
        ),
        (
            copy(0),
            "this is Stadium B1 as the game has it, but for 1 block.",
        ),
    ] {
        let n = bring(&mut s, &layout);
        let e = s
            .share_track(n, &GoesAlong::default())
            .err()
            .expect("refused");
        assert_eq!(why(&e), "the_games");
        assert!(e.message.starts_with(said), "{}", e.message);
    }
    let n = bring(&mut s, &copy(4));
    s.share_track(n, &GoesAlong::default())
        .expect("5 are one's own or gone");
    let n = bring(&mut s, &Layout::new(STA));
    let e = s
        .share_track(n, &GoesAlong::default())
        .err()
        .expect("refused");
    assert_eq!(why(&e), "empty");
}

/// Whether a puzzle is solved is for the friend's game to say as well.
#[test]
fn a_solution_stays_one() {
    let mut s = session();
    ok(&mut s, "build.solve", json!({ "puzzle": "puz/easy/0" }));
    let e = s
        .share_track(1, &GoesAlong::default())
        .err()
        .expect("refused");
    assert_eq!(why(&e), "nothing_placed");
    ok(
        &mut s,
        "build.place",
        json!({ "track": "t1", "blocks": [{ "block": "sta/0x01", "cell": [8, 0, 16] }] }),
    );
    let bytes = s
        .share_track(1, &GoesAlong::default())
        .expect("a file")
        .bytes;
    let mut friend = session();
    let one = read_in(&friend, &bytes).expect("reads");
    assert_eq!(one.solves(), TrackSource::parse("puz/easy/0"));
    // The blocks of the puzzle are the game's, though there are only 3: not one of them is in the file.
    let j = json_of(&bytes);
    assert_eq!(j["from"][0]["track"], "puz/easy/0");
    let own = json!(["sta/0x01", 8, 0, 16, 0]);
    assert_eq!(j["blocks"], json!([[0, 0, 3], own]));
    let (n, _) = friend.bring_shared(&one, None, PERSON).expect("comes");
    let record = friend.state().building.record(n).expect("a record");
    assert_eq!(
        (record.kind(), record.no_solution()),
        (TrackKind::Puzzle, None)
    );
}

#[test]
fn a_ghost_goes_along_without_its_name_its_day_and_its_track() {
    let mut s = session();
    let layout = copy(6);
    let n = bring(&mut s, &layout);
    let ghost = ghost_on(plain_layout(&layout));
    let with = |ghosts: Vec<Vec<u8>>| GoesAlong {
        ghosts,
        ..GoesAlong::default()
    };
    let shared = s
        .share_track(n, &with(vec![ghost.clone()]))
        .expect("a file");
    let one = read_in(&s, &shared.bytes).expect("reads");
    assert_eq!((one.ghosts.len(), one.left_out), (1, 0));
    let there = Ghost::decode(&one.ghosts[0]).expect("a ghost");
    assert_eq!(
        there.records(),
        Ghost::decode(&ghost).expect("a ghost").records()
    );
    let Extra::Good(b) = read_extra(&one.ghosts[0], &there) else {
        panic!("with its buttons");
    };
    let about = About {
        skin: Some(3),
        ..About::default()
    };
    assert_eq!(
        (&b.about, &b.track.layout, b.not_in_one_go()),
        (&about, &None, Some(0))
    );
    assert!(b.other_parts.iter().all(|p| p.data.len() == 4));
    // Of another state of the track it is none.
    let other = ghost_on(plain_layout(&copy(7)));
    for bad in [other, b"no ghost".to_vec()] {
        let e = s.share_track(n, &with(vec![bad])).err().expect("refused");
        assert_eq!(why(&e), "other_layout");
    }
    let e = s
        .share_track(n, &with(vec![ghost; 11]))
        .err()
        .expect("refused");
    assert_eq!(e.kind, Kind::TooLarge);
}

/// The file carries the block that a ghost was driven on, or it is said that it is missing.
#[test]
fn a_block_of_ones_own_goes_along_or_is_missed() {
    let mut s = session();
    let layout = copy(6);
    let n = bring(&mut s, &layout);
    let hill = small_hill();
    let ghost = ghost_on(with_block(&layout, &hill));
    let with = |blocks: Vec<Vec<u8>>| GoesAlong {
        ghosts: vec![ghost.clone()],
        blocks,
        ..GoesAlong::default()
    };
    let without = s.share_track(n, &with(Vec::new())).expect("a file");
    assert_eq!(without.missing_blocks, ["sta/0x01"]);
    let one = read_in(&s, &without.bytes).expect("reads");
    assert_eq!((one.ghosts.len(), one.blocks.len()), (1, 0));
    assert_eq!(missing_in_words(&one.missing_blocks), "Stadium 0x01");
    let bytes = hill.write().expect("a block");
    let whole = s
        .share_track(n, &with(vec![bytes.clone()]))
        .expect("a file");
    assert!(whole.missing_blocks.is_empty());
    let one = read_in(&s, &whole.bytes).expect("reads");
    assert_eq!(
        (one.blocks, one.missing_blocks.len(), one.left_out),
        (vec![bytes.clone()], 0, 0)
    );
    // One that no ghost has driven on has no business there.
    let alone = GoesAlong {
        blocks: vec![bytes],
        ..GoesAlong::default()
    };
    let file = s.share_track(n, &alone).expect("a file").bytes;
    assert_eq!(json_of(&file).get("own_blocks"), None);
}

/// Each of these is a file that somebody could have made to do harm.
#[test]
fn a_file_from_a_stranger_is_whole_or_refused() {
    let mut s = session();
    let layout = copy(6);
    let n = bring(&mut s, &layout);
    let with = GoesAlong {
        ghosts: vec![ghost_on(plain_layout(&layout))],
        ..GoesAlong::default()
    };
    let good = json_of(&s.share_track(n, &with).expect("a file").bytes);
    let read = |change: &dyn Fn(&mut Json)| {
        let mut j = good.clone();
        change(&mut j);
        read_in(&s, j.to_string().as_bytes())
    };
    let refused = |change: &dyn Fn(&mut Json)| {
        let e = read(change).err().expect("refused");
        assert_eq!(e.kind, Kind::RefusedFile, "{}", e.message);
        why(&e).to_owned()
    };
    assert_eq!(refused(&|j| j["needs"] = 5.into()), "newer");
    assert_eq!(refused(&|j| j["needs"] = (-1).into()), "not_recognised");
    assert_eq!(refused(&|j| j["format"] = "x".into()), "not_recognised");
    assert_eq!(
        refused(&|j| drop(j.as_object_mut().expect("fields").remove("layout"))),
        "damaged"
    );
    assert_eq!(
        refused(&|j| j["layout"] = "00".repeat(20).into()),
        "other_game"
    );
    assert_eq!(refused(&|j| j["laps"] = 0.into()), "damaged");
    assert_eq!(refused(&|j| j["laps"] = 51.into()), "damaged");
    assert_eq!(refused(&|j| j["kind"] = "swim".into()), "damaged");
    let of = |track: &str, moved: i32, rotation: i32| json!([{ "track": track, "moved": [moved, 0, 0], "rotation": rotation }]);
    for (from, said) in [
        (of("sta/easy/0", 2, 0), "other_game"),
        (of("sta/easy/0", 19, 0), "other_game"),
        (of("sta/easy/0", 1, 4), "damaged"),
        (of("sta/easy/0", 999, 0), "damaged"),
        (of("sta/easy/3", 1, 0), "other_game"),
        (of("own/race/stadium/x", 1, 0), "damaged"),
        (of("../../x", 1, 0), "damaged"),
        (json!([]), "damaged"),
        (
            json!(vec![of("sta/easy/0", 1, 0)[0].clone(); 17]),
            "damaged",
        ),
    ] {
        assert_eq!(refused(&|j| j["from"] = from.clone()), said, "{from}");
    }
    for (rows, said) in [
        (json!([[0, 0, 126]]), "other_game"),
        (
            json!([[0, 4_000_000_000_u32, 4_000_000_000_u32]]),
            "other_game",
        ),
        (json!([[0, 0, 0]]), "other_game"),
        (json!([[1, 0, 1]]), "damaged"),
        (json!(vec![json!([0, 0, 19]); 7]), "damaged"),
        (json!(vec![json!([0, 0, 1]); 127]), "damaged"),
        (json!([["sta/0x63", 1, 0, 1, 0]]), "other_game"),
        (json!([["ral/0x01", 1, 0, 1, 0]]), "block"),
        (json!([["sta/0x01", 1, 0, 20, 0]]), "block"),
        (json!([["sta/0x01", 1, 0, 1, 9]]), "block"),
        (json!([[0, 0]]), "damaged"),
    ] {
        assert_eq!(refused(&|j| j["blocks"] = rows.clone()), said, "{rows}");
    }
    // What is beside the blocks is no reason to refuse them.
    let odd = read(&|j| {
        j["name"] = "\u{202e}\u{7}".into();
        j["author"] = "x".repeat(5000).into();
        j["time_of_day"] = "z".repeat(5000).into();
        let ghost = j["ghosts"][0].clone();
        j["ghosts"] = json!([ghost, ghost, "", "!!", "AAAA"]);
        j["own_blocks"] = json!([
            "UEsDBA==",
            to_base64(&small_hill().write().expect("a block"))
        ]);
    });
    let odd = odd.expect("the track is whole");
    assert!(!odd.has_name);
    assert_eq!(odd.author.map(|a| a.len()), Some(64));
    assert_eq!(
        (odd.ghosts.len(), odd.blocks.len(), odd.left_out),
        (1, 0, 6)
    );
    assert_eq!(
        read(&|j| j["ghosts"] = json!(vec![""; 11]))
            .err()
            .map(|e| e.kind),
        Some(Kind::RefusedFile)
    );

    // Cut off anywhere, or with any byte changed, it is refused or read, and nothing falls over.
    let plain = s
        .share_track(n, &GoesAlong::default())
        .expect("a file")
        .bytes;
    for i in 0..plain.len() {
        assert!(read_in(&s, &plain[..i]).is_err());
        for other in [0, b'9', b'"', b'[', 0xff] {
            let mut bytes = plain.clone();
            bytes[i] = other;
            let _ = read_in(&s, &bytes);
        }
    }
    let deep = [
        &br#"{"format":"tmds-track","needs":3,"from":"#[..],
        &[b'['; 100_000],
    ]
    .concat();
    assert!(read_in(&s, &deep).is_err() && !is_a_track(&deep));
    let e = read_in(&s, &vec![b' '; MAX_SHARED_FILE + 1])
        .err()
        .expect("refused");
    assert_eq!(e.kind, Kind::TooLarge);
}

#[test]
fn a_program_gives_and_takes_tracks() {
    let mut s = session();
    let layout = copy(6);
    let n = bring(&mut s, &layout);
    let key = track_key(n);
    let out = ok(
        &mut s,
        "build.export",
        json!({ "track": key, "to": "return" }),
    );
    assert_eq!(out["goes_on_from"], json!(["sta/easy/0"]));
    assert_eq!(
        (&out["ghosts"], &out["missing_blocks"]),
        (&json!(0), &json!([]))
    );
    let from = json!({ "bytes": out["bytes"] });
    let mut other = session();
    let r = other.call(
        PROGRAM,
        "build.import",
        json!({ "from": from, "name": "Hof", "open": true }),
    );
    let r = r.expect("comes");
    assert_eq!((&r["track"], &r["is_new"]), (&json!("t1"), &json!(true)));
    assert_eq!(r.get("ghost_files"), None);
    assert_eq!(other.state().building.open(), Some(1));
    let place = json!({ "track": "t1", "blocks": [{ "block": "sta/0x01", "cell": [0, 0, 0] }] });
    other
        .call(PROGRAM, "build.place", place)
        .expect("it is the program's own");
    let bad = json!({ "track": key, "to": "return", "ghosts": ["g7"] });
    let e = s
        .call(PERSON, "build.export", bad)
        .expect_err("no such ghost");
    assert_eq!(e.kind, Kind::NotFound);
}

/// The blocks that the made-up puzzle gives: 3, fewer than are looked for anywhere else.
fn the_puzzle() -> Layout {
    let kit = super::super::made_up::kit();
    let of = TrackSource::parse("puz/easy/0").expect("a puzzle");
    kit.puzzle(of).expect("there").begin()
}

/// A small track of the game that is all there, wherever it was moved to: a free copy of a puzzle, which is a race.
#[test]
fn a_small_puzzle_is_the_games_as_well() {
    let mut s = session();
    let of = |more: u8, by: u8| {
        let mut blocks: Vec<Block> = the_puzzle().blocks().map(|(_, b)| b).collect();
        blocks.iter_mut().for_each(|b| b.cell[0] += by);
        blocks.extend((0..more).map(|n| at(1, 0, n, 0)));
        Layout::from_blocks(STA, &blocks).expect("few")
    };
    for (more, by) in [(0, 0), (4, 0), (4, 3)] {
        let n = bring(&mut s, &of(more, by));
        let e = s.share_track(n, &GoesAlong::default()).err();
        assert_eq!(why(&e.expect("refused")), "the_games", "{more}");
    }
    let n = bring(&mut s, &of(5, 3));
    let bytes = s
        .share_track(n, &GoesAlong::default())
        .expect("a file")
        .bytes;
    let j = json_of(&bytes);
    let from = json!([{ "track": "puz/easy/0", "moved": [3, 0, 0], "rotation": 0 }]);
    assert_eq!(j["from"], from);
    assert_eq!(j["blocks"][0], json!([0, 0, 3]));
    assert_eq!(j["blocks"].as_array().map(Vec::len), Some(6));
}

/// These fields have a handful of words. Somebody's own text there goes neither out nor in.
#[test]
fn only_known_words_go_along() {
    let mut s = session();
    let own: Vec<Block> = (0..5).map(|n| at(1, n * 3, 0, n)).collect();
    let own = Layout::from_blocks(STA, &own).expect("few");
    for layout in [own, copy(6)] {
        let n = bring(&mut s, &layout);
        let mut stored = json_of(&s.track_file(n).expect("a file"));
        stored["difficulty"] = "ask Anna".into();
        stored["time_of_day"] = "when Anna sleeps".into();
        let n = s.bring_track(stored.to_string().as_bytes());
        let with = GoesAlong::default();
        let bytes = s.share_track(n.expect("a track"), &with).expect("a file");
        let mut theirs = json_of(&bytes.bytes);
        assert!(!theirs.to_string().contains("Anna"), "{theirs}");
        // And from a stranger.
        theirs["difficulty"] = "ask Anna".into();
        theirs["time_of_day"] = "when Anna sleeps".into();
        let one = read_in(&s, theirs.to_string().as_bytes()).expect("reads");
        let rest = format!("{:?}", one.record.rest);
        assert!(!rest.contains("Anna"), "{rest}");
        theirs["time_of_day"] = "sunset".into();
        let one = read_in(&s, theirs.to_string().as_bytes()).expect("reads");
        assert_eq!(file::time_word(one.record.time_of_day()), "sunset");
    }
}

/// A ghost that came out of a file goes along only with a word more, and the answer says which ones those were.
#[test]
fn ghosts_of_others_need_a_word_more() {
    let mut s = session();
    s.open_race(Some(crate::made_up::race()));
    let layout = copy(6);
    let n = bring(&mut s, &layout);
    let from = json!({ "bytes": to_base64(&ghost_on(plain_layout(&layout))) });
    let ghost = ok(&mut s, "ghosts.import", json!({ "from": from }))["ghost"].clone();
    crate::made_up::finish_jobs(&mut s);
    let mut ask = json!({ "track": track_key(n), "to": "return", "ghosts": [ghost] });
    let e = s.call(PERSON, "build.export", ask.clone());
    let e = e.expect_err("somebody else's");
    assert_eq!(why(&e), "not_yours");
    assert!(e.data.contains(&("ghosts", json!([ghost]))));
    ask["ghosts_of_others"] = true.into();
    let out = ok(&mut s, "build.export", ask.clone());
    assert_eq!(
        (&out["ghosts"], &out["not_yours"]),
        (&json!(1), &json!([ghost]))
    );
    // As soon as the host knows that the person has driven it, nobody is asked.
    let number = ghost.as_str().and_then(|g| g[1..].parse().ok());
    s.tell_whence([(number.expect("a number"), Whence::Mine)].into(), 0);
    ask["ghosts_of_others"] = false.into();
    assert_eq!(ok(&mut s, "build.export", ask)["not_yours"], json!([]));
}

/// Copied into a run and kept without a change, a friend's drive is still the friend's, whoever has done that.
#[test]
fn a_copy_of_a_friends_drive_is_the_friends() {
    let mut s = session();
    s.open_race(Some(crate::made_up::race()));
    let layout = copy(6);
    let n = bring(&mut s, &layout);
    let bytes = ghost_on(plain_layout(&layout));
    let from = json!({ "bytes": to_base64(&bytes) });
    let mut import = || {
        let made = ok(&mut s, "ghosts.import", json!({ "from": from.clone() }));
        let ghost = made["ghost"].as_str().expect("a ghost").to_owned();
        ghost[1..].parse::<u32>().expect("a number")
    };
    let (friends, kept, kept_again) = (import(), import(), import());
    crate::made_up::finish_jobs(&mut s);
    // As `runs.keep` leaves them behind: the second is a copy of the first, and the third one of the second.
    let original = s.state().doc.file(friends).expect("a file").bytes.clone();
    for copy in [kept, kept_again] {
        s.state_mut().same_drive.insert(copy, original.clone());
        s.state_mut().drives.insert(copy);
        s.is_driven_by(copy, PROGRAM);
    }
    let asked = |s: &mut Session, g: u32| {
        let ask = json!({ "track": track_key(n), "to": "return", "ghosts": [format!("g{g}")] });
        let said = s.call(PERSON, "build.export", ask);
        said.map(drop).map_err(|e| why(&e).to_owned())
    };
    for g in [friends, kept, kept_again] {
        assert_eq!(asked(&mut s, g), Err("not_yours".to_owned()), "g{g}");
    }
    // It is the person's own after all, and so are the copies.
    s.tell_whence([(friends, Whence::Mine)].into(), 0);
    for g in [friends, kept, kept_again] {
        assert_eq!(asked(&mut s, g), Ok(()), "g{g}");
    }
    // The original is gone: nobody knows any more.
    s.tell_whence(Default::default(), 0);
    let gone = json!({ "ghosts": format!("g{friends}") });
    ok(&mut s, "ghosts.remove", gone);
    assert_eq!(asked(&mut s, kept), Err("not_yours".to_owned()));
}

/// A free copy of a small puzzle with a block taken away says what it was begun from, and that is enough for so few.
#[test]
fn a_small_puzzle_with_a_block_less_is_still_the_games() {
    let mut s = session();
    let puzzle = TrackSource::parse("puz/easy/0").expect("a puzzle");
    let less = |more: u8| {
        let mut blocks: Vec<Block> = the_puzzle().blocks().map(|(_, b)| b).collect();
        blocks.remove(1);
        blocks.extend((0..more).map(|n| at(1, 0, n, 0)));
        Layout::from_blocks(STA, &blocks).expect("few")
    };
    let share = |s: &mut Session, more: u8, from: Option<TrackSource>| {
        let n = bring(s, &less(more));
        let record = s.state_mut().building.records.get_mut(&n);
        let hint = json!({ "track": from.map(|t| t.name()) });
        let rest = &mut record.expect("a record").rest;
        rest.insert("begun_from".to_owned(), hint);
        s.share_track(n, &GoesAlong::default())
    };
    for more in [0, 3] {
        let e = share(&mut s, more, Some(puzzle)).err().expect("refused");
        assert_eq!(why(&e), "the_games", "{more}");
    }
    let j = json_of(&share(&mut s, 4, Some(puzzle)).expect("a file").bytes);
    assert_eq!(j["from"][0]["track"], "puz/easy/0");
    let own = j["blocks"].as_array().expect("a list").iter();
    assert_eq!(own.filter(|r| r[0].is_string()).count(), 4);
    assert!(!j.to_string().contains("begun_from"));
    // The hint makes nothing the game's that says something else, and a wrong one frees nothing.
    share(&mut s, 0, None).expect("two blocks of one's own");
    let e = {
        let n = bring(&mut s, &games_track().layout);
        s.share_track(n, &GoesAlong::default()).err()
    };
    assert_eq!(why(&e.expect("refused")), "the_games");
}
