//! What is exported comes back, byte for byte; and a file from a stranger can do nothing but be refused.

use tmds_core::vfs::ZipArchive;
use tmds_session::made_up::{Drive, file};

use super::super::index::{Edit, GHOST, MODEL, SAVE};
use super::*;
use crate::model_view::synth;
use crate::test_saves::{Image, Packed};

const CENTRAL_LEN: usize = 46;
const END_LEN: usize = 22;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let four = b.get(at..at + 4)?;
    Some(u32::from_le_bytes(four.try_into().ok()?))
}

fn hash(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

fn save() -> Vec<u8> {
    let mut i = Image::default();
    i.save(5, &Packed::race().pack());
    i.build()
}

type Files = Vec<(String, Vec<u8>)>;

/// A list of these things with these names, and their files.
fn library(things: &[(&str, Vec<u8>)]) -> (Index, Files) {
    let new = things.iter().map(|(name, bytes)| NewItem {
        name: (*name).into(),
        source: Some("0123456789abcdef".into()),
        ..rules::recognise(&hash(bytes), bytes)
    });
    let files = things.iter().map(|(_, b)| (hash(b), b.clone()));
    (Index::of(new, 1000), files.collect())
}

/// Small enough for every byte of it to be tried.
fn small() -> Vec<u8> {
    let (index, files) = library(&[("One", synth::Spec::new(1).build())]);
    write(&index, &files).expect("it fits")
}

/// With a list and entries as they are given, right or wrong, in a zip file that is well made.
fn zip(list: &[u8], entries: &[(&str, &[u8])]) -> Vec<u8> {
    let all: Vec<(&str, &[u8])> = [(LIST, list)].iter().chain(entries).copied().collect();
    pack(&all).expect("it fits")
}

fn refused(zip: Vec<u8>) -> Bad {
    match Bundle::read(zip) {
        Ok(_) => panic!("it is read"),
        Err(why) => why,
    }
}

#[test]
fn what_goes_out_comes_back() {
    let things = [
        ("Summer", save()),
        ("car.nsbmd", synth::Spec::new(1).build()),
        ("Anna \u{1F3C1}", file(Drive::Circle, 300)),
    ];
    let (mut index, files) = library(&things);
    let rename = Edit::Rename {
        id: index.items[0].id.clone(),
        file: index.items[0].file.clone(),
        name: "Winter".into(),
    };
    index.apply(&rename, 2000).expect("renames");
    let list = index.only(|_| true);
    let zip = write(&list, &files).expect("it fits");
    assert!(is_one(&zip) && is_one(&zip[..HEAD]) && !is_one(&zip[..HEAD - 1]));
    let text = String::from_utf8_lossy(&zip[..2000]);
    assert!(text.contains("\"added\": 0") && !text.contains("updated"));

    let back = Bundle::read(zip.clone()).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!((back.things.len(), back.left_out), (3, 0));
    for ((thing, (_, bytes)), (name, kind)) in back.things.iter().zip(&things).zip([
        ("Winter", SAVE),
        ("car.nsbmd", MODEL),
        ("Anna \u{1F3C1}", GHOST),
    ]) {
        assert!(back.bytes(thing) == bytes);
        assert_eq!((thing.new.name.as_str(), thing.new.kind), (name, kind));
        assert_eq!(
            (&thing.new.file, thing.new.len),
            (&hash(bytes), bytes.len() as u64)
        );
        assert_eq!(thing.new.ghost.is_some(), kind == GHOST);
    }
    // Another reader of zip files finds the same in it.
    let other = ZipArchive::parse(&zip).expect("a zip file");
    let entries = other.central_records().expect("its directory");
    let read = |n: usize| other.read(&entries[n]).expect("reads");
    assert!(entries.len() == 4 && read(0) == list.to_json());
    for (n, (_, bytes)) in things.iter().enumerate() {
        assert!(read(n + 1) == *bytes);
    }

    let nothing = write(&Index::default(), &[]).expect("it fits");
    let nothing = Bundle::read(nothing).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(nothing.things.is_empty() && nothing.left_out == 0);
}

/// The checksum is of what was written before the zip files of the library and of blocks had one writer. Versions that are out there read nothing else. If the *list* has got a new
/// field on purpose it is another one; what stands around it may never change.
#[test]
fn not_a_byte_is_written_differently() {
    let things = [
        ("One", b"one".to_vec()),
        ("Two", b"two".to_vec()),
        ("None", vec![]),
    ];
    let (index, files) = library(&things);
    let zip = write(&index.only(|_| true), &files).expect("it fits");
    assert_eq!(hash(&zip), "772271962585787627139812819a5003fa7b9a44");
}

/// A block is a zip file itself, laid out in the same way. The library with it is read, everything else comes out of it, and the block's bytes are in it as they were.
#[test]
fn a_library_with_a_block_in_it() {
    use tmds_core::blocks::{BlockFile, BlockId, OwnBlock, Part, Shape};
    let corners = [
        [-60_000, 0, -60_000],
        [-60_000, 0, 60_000],
        [60_000, 5000, 0],
    ];
    let (shape, _) = Shape::build(&corners, &[([0, 1, 2], 0)], None).expect("a shape");
    let own = OwnBlock {
        environment: tmds_core::pieces::Environment::Stadium,
        stands_for: 2,
        ground: Part {
            shape: Some(shape),
            ..Part::default()
        },
        raised: Part::default(),
    };
    let block = BlockFile::new(own, BlockId([7; 8]), "Hill", [1; 3])
        .write()
        .expect("a file");
    assert!(!is_one(&block));
    let model = synth::Spec::new(1).build();
    let (index, files) = library(&[("Hill", block.clone()), ("car", model.clone())]);
    // As a version writes it that knows blocks.
    let list = String::from_utf8(index.to_json()).expect("text");
    let list = list.replacen("\"other\"", "\"block\"", 1);
    assert!(list.contains("\"block\""));
    let names = [&files[0].0, &files[1].0].map(|h| format!("{FILES}{h}"));
    let zip = zip(list.as_bytes(), &[(&names[0], &block), (&names[1], &model)]);

    let back = Bundle::read(zip.clone()).unwrap_or_else(|e| panic!("{e:?}"));
    let car = back.things.iter().find(|t| t.new.kind == MODEL);
    assert!(back.bytes(car.expect("the model")) == model);
    // The block comes along. A version that does not know blocks leaves it out, and counts it.
    assert_eq!((back.things.len(), back.left_out), (2, 0));
    let inside = entries(&zip, 3).expect("reads");
    let inside = &zip[inside[1].1.clone()];
    assert!(inside == block);
    assert_eq!(BlockFile::read(inside).expect("a block").name, "Hill");
}

/// Cut off anywhere, with something behind it, or with one byte that is not as it was.
#[test]
fn a_damaged_one_is_refused() {
    let good = small();
    assert!(Bundle::read(good.clone()).is_ok());
    for len in 0..good.len() {
        assert_eq!(refused(good[..len].to_vec()), Bad::Layout, "cut at {len}");
    }
    for behind in [&[0][..], b"PK\x05\x06", &good] {
        assert_eq!(refused([&good, behind].concat()), Bad::Layout);
    }
    assert_eq!(refused([&b"MZ"[..], &good].concat()), Bad::Layout);
    for at in 0..good.len() {
        for bits in [1, 0x80, 0xFF] {
            let mut bad = good.clone();
            bad[at] ^= bits;
            let why = refused(bad);
            // Only where it says how many there are.
            let count = good.len() - 14..good.len() - 10;
            assert!(
                why == Bad::Layout || count.contains(&at),
                "byte {at}: {why:?}"
            );
        }
    }
    let (index, files) = library(&[("Summer", save()), ("Anna", file(Drive::Circle, 300))]);
    let good = write(&index, &files).expect("it fits");
    for at in (0..good.len()).step_by(997) {
        let mut bad = good.clone();
        bad[at] ^= 0x10;
        refused(bad);
        refused(good[..at].to_vec());
    }
}

/// Lengths and places that are not true, with both headers saying the same.
#[test]
fn false_numbers_are_refused() {
    let good = small();
    let put = |changes: &[(usize, u32)]| {
        let mut bad = good.clone();
        for (at, word) in changes {
            bad[*at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        refused(bad)
    };
    let end = good.len() - END_LEN;
    let word = |at| u32_at(&good, at).expect("a word");
    let central = word(end + 16) as usize;
    let len = word(18);
    for wrong in [
        0,
        1,
        len - 1,
        len + 1,
        good.len() as u32,
        i32::MAX as u32,
        u32::MAX,
    ] {
        let sizes = [
            (18, wrong),
            (22, wrong),
            (central + 20, wrong),
            (central + 24, wrong),
        ];
        assert_eq!(put(&sizes), Bad::Layout, "all lengths {wrong:#x}");
        assert_eq!(put(&sizes[..2]), Bad::Layout, "one header {wrong:#x}");
        assert_eq!(put(&sizes[1..2]), Bad::Layout, "one length {wrong:#x}");
        assert_eq!(
            put(&[(central + 42, wrong.max(1))]),
            Bad::Layout,
            "the place"
        );
    }
    for wrong in [0, 1, end as u32 + 1, u32::MAX] {
        assert_eq!(
            put(&[(end + 16, wrong)]),
            Bad::Layout,
            "the directory's place"
        );
        assert_eq!(
            put(&[(end + 12, wrong)]),
            Bad::Layout,
            "the directory's length"
        );
        assert_eq!(put(&[(end + 12, wrong), (end + 16, wrong)]), Bad::Layout);
    }
    // Two entries of the directory for the same bytes: they would be read twice.
    let first = CENTRAL_LEN + LIST.len();
    let mut twice = good[..end].to_vec();
    twice.extend_from_slice(&good[central..central + first]);
    let mut tail = good[end..].to_vec();
    (tail[8], tail[10]) = (3, 3);
    tail[12..16].copy_from_slice(&((end - central + first) as u32).to_le_bytes());
    twice.extend(tail);
    assert_eq!(refused(twice), Bad::Layout);
}

/// Something between the entries and the directory, or behind the directory's last entry, with numbers that fit.
#[test]
fn nothing_can_be_hidden_in_it() {
    let good = small();
    let end = good.len() - END_LEN;
    let start = u32_at(&good, end + 16).expect("a word") as usize;
    for (at, moves) in [(start, 16), (end, 12)] {
        let mut bad = good[..at].to_vec();
        bad.extend(b"hidden");
        bad.extend(&good[at..]);
        let word = end + 6 + moves;
        let number = u32_at(&good, end + moves).expect("a word") + 6;
        bad[word..word + 4].copy_from_slice(&number.to_le_bytes());
        assert_eq!(refused(bad), Bad::Layout, "at {at}");
    }
}

#[test]
fn there_is_a_limit() {
    // The directory's end says it, before anything else is looked at.
    let mut many = small();
    let at = many.len() - END_LEN + 8;
    for count in [MAX_THINGS as u16 + 2, u16::MAX] {
        let count = count.to_le_bytes();
        many[at..at + 4].copy_from_slice(&[count, count].concat());
        assert_eq!(refused(many.clone()), Bad::TooMany);
    }
    many[at..at + 4].copy_from_slice(&[0xE8, 3, 0xE8, 3]);
    assert_eq!(refused(many), Bad::Layout);
    // As many as there may be, and one more.
    for (n, fits) in [(MAX_THINGS, true), (MAX_THINGS + 1, false)] {
        let names: Vec<String> = (0..n).map(|i| format!("{FILES}{i:040x}")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let zip = zip(&Index::default().to_json(), &entries);
        match Bundle::read(zip) {
            Ok(b) => assert!(fits && b.left_out == n && b.things.is_empty()),
            Err(why) => assert!(!fits && why == Bad::TooMany),
        }
    }
    // None is written that is not read again.
    let half = vec![0; (MAX_LEN / 2) as usize];
    let files = [("a".to_owned(), half.clone()), ("b".to_owned(), half)];
    assert!(write(&Index::default(), &files).is_none());
    let files: Files = (0..=MAX_THINGS)
        .map(|i| (i.to_string(), Vec::new()))
        .collect();
    assert!(write(&Index::default(), &files).is_none());
}

#[test]
fn no_name_is_a_path() {
    let (index, files) = library(&[("One", synth::Spec::new(1).build())]);
    let (list, (hash, bytes)) = (index.to_json(), &files[0]);
    let good = format!("files/{hash}");
    assert!(Bundle::read(zip(&list, &[(&good, bytes)])).is_ok());
    for name in [
        "",
        "/",
        "files/",
        "files/..",
        "../library.json",
        "/etc/passwd",
        "C:\\Windows\\a.dll",
        "\\\\server\\share",
        "library.json",
        &format!("files/../files/{hash}"),
        &format!("files//{hash}"),
        &format!("files\\{hash}"),
        &format!("/files/{hash}"),
        &format!("./files/{hash}"),
        &format!("files/{hash}/"),
        &format!("files/{hash}\0"),
        &format!("files/{}", hash.to_uppercase()),
        &format!("files/{}", &hash[1..]),
        &format!("FILES/{hash}"),
        hash,
    ] {
        let alone = zip(&list, &[(name, bytes)]);
        assert_eq!(refused(alone), Bad::Layout, "{name:?}");
        let beside = zip(&list, &[(&good, bytes), (name, b"x")]);
        assert_eq!(refused(beside), Bad::Layout, "{name:?}");
    }
    // Two with one name.
    let twice = zip(&list, &[(&good, bytes), (&good, b"another")]);
    assert_eq!(refused(twice), Bad::Layout);
    // The list has to come first.
    let all = [(good.as_str(), bytes.as_slice()), (LIST, &list)];
    assert_eq!(refused(pack(&all).expect("it fits")), Bad::Layout);
}

/// What the list says of a file counts for nothing but its name.
#[test]
fn a_thing_is_what_its_bytes_are() {
    let (model, ghost) = (synth::Spec::new(1).build(), file(Drive::Circle, 300));
    let (index, files) = library(&[("One", model.clone()), ("Two", ghost.clone())]);
    let text = String::from_utf8(index.to_json()).expect("text");
    let [a, b] = [&files[0].0, &files[1].0].map(|h| format!("{FILES}{h}"));
    let read = |list: &str, entries: &[(&str, &[u8])]| {
        Bundle::read(zip(list.as_bytes(), entries)).unwrap_or_else(|e| panic!("{e:?}"))
    };
    let both = [(a.as_str(), model.as_slice()), (b.as_str(), &ghost)];

    let lies = text
        .replace("\"model\"", "\"game\"")
        .replace("\"ghost\",", "\"save\",");
    let lies = lies.replace("\"laps\": 2", "\"laps\": 77");
    assert_ne!(lies, text);
    let got = read(&lies, &both);
    let kinds: Vec<&str> = got.things.iter().map(|t| t.new.kind).collect();
    assert_eq!(kinds, [MODEL, GHOST]);
    assert!(
        got.things[1]
            .new
            .ghost
            .as_ref()
            .is_some_and(|f| f.laps == 2)
    );
    // Other bytes than the ones that are named, or none.
    let got = read(&text, &[(&a, &ghost), (&b, &model)]);
    assert_eq!((got.things.len(), got.left_out), (0, 2));
    let got = read(&text, &both[..1]);
    assert_eq!((got.things.len(), got.left_out), (1, 1));
    // Two things with one file: it counts once.
    let one = text.replace(&files[1].0, &files[0].0);
    let got = read(&one, &both[..1]);
    assert_eq!((got.things.len(), got.left_out), (1, 1));
    // A file that nobody has listed, one that is nothing we know, and a library in the library.
    let inner = small();
    for strange in [&b"MZ a program"[..], &inner] {
        let (index, files) = library(&[("Strange", strange.to_vec())]);
        let name = format!("{FILES}{}", files[0].0);
        let listed = String::from_utf8(index.to_json()).expect("text");
        for list in [listed, text.clone()] {
            let got = read(&list, &[(&name, strange)]);
            assert!(got.things.is_empty() && got.left_out > 0);
        }
    }
    // Names that would do something, and a source that says something.
    for (name, comes) in [
        ("..\\\\..\\\\evil", "..\\..\\evil"),
        ("\\u202Egnp.exe", "gnp.exe"),
        ("a\\u0000b\\nc", "abc"),
        ("  ", "A model"),
        (&"x".repeat(5000), &"x".repeat(40)),
    ] {
        let list = text.replace("\"One\"", &format!("\"{name}\""));
        let list = list.replace("0123456789abcdef", "C:/Users/somebody");
        let got = read(&list, &both);
        assert_eq!(got.things[0].new.name, comes);
        assert!(got.things.iter().all(|t| t.new.source.is_none()));
    }
    // Which race a ghost is on: the name of a race, and only for a ghost.
    for (on, comes) in [
        ("sta/easy/0", Some("sta/easy/0")),
        ("pla/easy/0", Some("pla/easy/0")),
        ("puz/easy/0", Some("puz/easy/0")),
        ("tracks/prebuild0", None),
        (
            "own/race/desert/0123456789012345678901234567890123456789",
            Some("own/race/desert/0123456789012345678901234567890123456789"),
        ),
        ("own/race/desert/C:/Users/somebody", None),
        ("../sta/easy/0", None),
        ("C:/Users/somebody", None),
        ("", None),
    ] {
        let mut list = text.clone();
        for name in ["One", "Two"] {
            let named = format!("\"name\": \"{name}\"");
            assert!(list.contains(&named));
            list = list.replace(&named, &format!("{named}, \"on\": \"{on}\""));
        }
        let got = read(&list, &both);
        assert_eq!(got.things[0].new.on, None);
        assert_eq!(got.things[1].new.on.as_deref(), comes, "{on}");
    }
}

#[test]
fn a_list_that_is_none() {
    let good = String::from_utf8(Index::default().to_json()).expect("text");
    for (list, why) in [
        (good.replace("\"version\": 1", "\"version\": 2"), Bad::Newer),
        (good.replace("tmds-library", "other-library"), Bad::Layout),
        ("[".repeat(100_000), Bad::Layout),
        (String::new(), Bad::Layout),
        ("{}".into(), Bad::Layout),
        (" ".repeat(MAX_INDEX_LEN as usize) + &good, Bad::Layout),
    ] {
        assert_ne!(list, good);
        assert_eq!(refused(zip(list.as_bytes(), &[])), why);
    }
    // Squeezed by another program: a small file could become a huge one.
    let mut squeezed = small();
    squeezed[8] = 8;
    let central = u32_at(&squeezed, squeezed.len() - 6).expect("a word") as usize;
    squeezed[central + 10] = 8;
    assert_eq!(refused(squeezed), Bad::Layout);
}

/// Whatever comes, it ends, and without a panic.
#[test]
fn noise_does_no_harm() {
    let good = small();
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut dice = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as usize
    };
    for _ in 0..20_000 {
        let mut bad = good.clone();
        for _ in 0..1 + dice() % 6 {
            let at = dice() % bad.len();
            match dice() % 4 {
                0 => bad[at] = dice() as u8,
                1 => bad.truncate(at.max(1)),
                2 => drop(bad.drain(at..(at + dice() % 40).min(bad.len()))),
                _ => {
                    let part = bad[at..(at + 60).min(bad.len())].to_vec();
                    let to = dice() % bad.len();
                    bad.splice(to..to, part);
                }
            }
            if bad.is_empty() {
                bad.push(0);
            }
        }
        if bad != good {
            refused(bad);
        }
    }
}

#[test]
fn file_names_have_the_day() {
    for (now, name) in [
        (0, "1970-01-01"),
        (951_782_400, "2000-02-29"),
        (1_797_983_999, "2026-12-22"),
        (1_797_984_000, "2026-12-23"),
        (4_107_542_400, "2100-03-01"),
    ] {
        assert_eq!(file_name(now), format!("TMDS library {name}"));
    }
}

/// A training on the solution of a puzzle leaves without the blocks that the puzzle gives, like a single drive, and is known for what it is elsewhere.
#[test]
fn a_puzzles_pack_leaves_without_its_layout() {
    use tmds_sim::pack::{Pack, Writer};
    let ground = tmds_session::made_up::ground();
    let pack = tmds_session::made_up::pack(&ground, 5);
    let mut common = pack.common().clone();
    let id = ground.track.id.as_ref().expect("a track with a name");
    common.kind = tmds_sim::ghost::Kind::Puzzle;
    (common.track.name, common.about.with_track) = (None, true);
    common.track.layout = Some(id.layout.clone());
    let mut writer = Writer::new(common).expect("a pack");
    for (i, row) in pack.rows().iter().enumerate() {
        writer.push(*row, pack.presses(i)).expect("a try");
    }
    let whole = writer.to_file().expect("a file");
    let blocks = id.layout.bytes();
    let has = |f: &[u8]| f.windows(blocks.len()).any(|w| w == blocks);
    assert!(has(&whole));
    let (index, files) = library(&[("Night run", whole)]);
    let zip = write(&index, &files).expect("it fits");
    assert!(!has(&zip));
    let back = Bundle::read(zip).unwrap_or_else(|e| panic!("{e:?}"));
    let [thing] = &back.things[..] else {
        panic!("{} things", back.things.len());
    };
    assert_eq!(
        (thing.new.kind, thing.new.name.as_str()),
        ("pack", "Night run")
    );
    let read = Pack::read(back.bytes(thing)).expect("a pack");
    assert_eq!(read.common().track.fingerprint, id.layout.fingerprint());
    assert_eq!(read.rows().len(), 5);
    assert!(read.common().track.layout.is_none());
}
