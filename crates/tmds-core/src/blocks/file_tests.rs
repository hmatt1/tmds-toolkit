use super::*;

fn glb(json: &str) -> Vec<u8> {
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend((20 + json.len() as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json.as_bytes());
    out
}

fn shape(high: i32) -> Shape {
    let at = |x: i32, y: i32, z: i32| [x * 65_536, y, z * 65_536];
    let corners = [at(-1, 0, -1), at(-1, 0, 1), at(1, high, 0)];
    Shape::build(&corners, &[([0, 1, 2], 1)], None).unwrap().0
}

fn hill() -> BlockFile {
    let block = OwnBlock {
        environment: Environment::Stadium,
        stands_for: 2,
        ground: Part {
            shape: Some(shape(4096)),
            look: Look::read(&glb("{}")),
            far: Look::read(&glb("[]")),
        },
        raised: Part {
            shape: Some(shape(8192)),
            ..Part::default()
        },
    };
    let mut file = BlockFile::new(
        block,
        BlockId([0x5F, 0xC, 0x9A, 0x1B, 0xE2, 0xD3, 0x44, 0x77]),
        "Small hill",
        [1, 1, 1],
    );
    file.revision = 3;
    file.author = Some("Jö \"Speedy\"".into());
    file.licence = Some(Licence::CcBy);
    file.changed = Day::parse("2026-12-24");
    file
}

/// The file with another `block.json`, and entries besides.
fn with(json: &str, more: &[(&str, &[u8])]) -> Vec<u8> {
    let whole = hill().write().unwrap();
    let all = entries(&whole, MAX_ENTRIES).unwrap();
    let mut out: Vec<(&str, &[u8])> = vec![(JSON, json.as_bytes())];
    out.extend(all[1..].iter().map(|(n, at)| (*n, &whole[at.clone()])));
    out.extend(more);
    pack(&out).unwrap()
}

/// **What people have on their disks stays readable:** this is the file of the first version, byte for byte.
#[test]
fn the_file_is_written_like_this() {
    let file = hill();
    let bytes = file.write().unwrap();
    let json = r#"{
  "format": "tmds-block",
  "version": 1,
  "needs": 1,
  "id": "5f0c9a1be2d34477",
  "revision": 3,
  "name": "Small hill",
  "author": "Jö \"Speedy\"",
  "licence": "CC-BY-4.0",
  "changed": "2026-12-24",
  "stands_for": "sta/0x02",
  "size": [1,1,1],
  "made_from": null,
  "based_on": null
}
"#;
    assert_eq!(file.json(), json);
    let names: Vec<&str> = entries(&bytes, 9).unwrap().iter().map(|e| e.0).collect();
    assert_eq!(
        names,
        [
            "block.json",
            "ground.hzc",
            "raised.hzc",
            "ground.glb",
            "ground-far.glb"
        ]
    );
    let again = BlockFile::read(&bytes).unwrap();
    assert_eq!(again, file);
    assert_eq!(again.write().unwrap(), bytes);
    assert_eq!(
        again.block.ground.shape.as_ref().unwrap().bytes(),
        shape(4096).bytes()
    );
    // An ordinary zip file, for any other program.
    let sum: String = crate::rom::sha1(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(sum, "b198275e79bd96681767a6e5cc13095da044560b");
}

/// A ready look counts only for the look that it was made of (own-blocks.md 1). An older version changes the one and keeps the other.
#[test]
fn a_ready_look_belongs_to_its_look() {
    let mut file = hill();
    let bytes = |s: &str| Arc::<[u8]>::from(s.as_bytes());
    file.set_ready_look(false, false, 1, bytes("near"));
    file.set_ready_look(false, true, 7, bytes("far"));
    // The raised one has no look, so nothing can have been made of it.
    file.set_ready_look(true, false, 1, bytes("none"));
    let file = BlockFile::read(&file.write().unwrap()).unwrap();
    assert_eq!(file.ready_look(false, false), Some((1, &bytes("near"))));
    assert_eq!(file.ready_look(false, true), Some((7, &bytes("far"))));
    assert_eq!(file.ready_look(true, false), None);
    assert!(!file.has_unknown());
    let near = crate::rom::sha1_hex(&glb("{}"));
    let ds = format!(r#""ground":{{"from":"{near}","writer":1}}"#);
    assert!(file.json().contains(&ds), "{}", file.json());

    // Without a look for the distance the near one counts there.
    let mut near_only = file.clone();
    Arc::make_mut(&mut near_only.block).ground.far = None;
    assert_eq!(near_only.ready_look(false, true), None);
    near_only.set_ready_look(false, true, 1, bytes("near again"));
    let json = near_only.json();
    let from = format!(r#""ground-far":{{"from":"{near}","writer":1}}"#);
    assert!(json.contains(&from), "{json}");

    // Another look: the old one is kept as something that nobody knows, until somebody takes it out.
    let mut other = file.clone();
    Arc::make_mut(&mut other.block).ground.look = Look::read(&glb("[1]"));
    assert_eq!(other.ready_look(false, false), None);
    assert!(other.ready_look(false, true).is_some());
    let unknown: Vec<&str> = other.unknown_entries().collect();
    assert_eq!(unknown, ["ground.nsbmd"]);
    assert!(other.has_unknown());
    other.remove_old_ready_looks();
    assert!(!other.has_unknown() && other.ready_look(false, true).is_some());
    Arc::make_mut(&mut other.block).ground = Part::default();
    other.remove_old_ready_looks();
    assert!(!other.has_unknown() && !other.json().contains("\"ds\""));

    // What is not as it should be is not used, and a field more is of a newer version.
    for (from, to) in [
        (r#""writer":1"#, r#""writer":0"#),
        (r#""writer":1"#, r#""writer":4294967296"#),
        (r#""writer":1"#, r#""writer":"1""#),
        (&near[..], "00"),
    ] {
        let json = file.json().replace(from, to);
        let more = [("ground.nsbmd", &b"near"[..]), ("ground-far.nsbmd", b"far")];
        let bad = BlockFile::read(&with(&json, &more)).unwrap();
        assert_eq!(bad.ready_look(false, false), None, "{to}");
        assert!(bad.has_unknown());
    }
    let json = file.json().replace(r#""writer":1"#, r#""writer":1,"x":1"#);
    let more = [("ground.nsbmd", &b"near"[..]), ("ground-far.nsbmd", b"far")];
    let newer = BlockFile::read(&with(&json, &more)).unwrap();
    assert!(newer.ready_look(false, false).is_some() && newer.has_unknown());
}

#[test]
fn what_nobody_knows_is_kept() {
    let json = hill().json();
    let newer = json
        .replace("\"version\": 1", "\"version\": 7")
        .replace("\"made_from\": null", "\"made_from\": [{\"block\": \"des/0x1f\", \"shape\": true, \"by\": 0.1}, {\"car\": \"rally/3\"}, {\"track\": \"sta/easy/0\"}, 7]")
        .replace("\"based_on\": null", "\"based_on\": [{\"id\": \"00000000000000ff\", \"revision\": 2, \"x\": []}], \"ds\": {\"ground\": 1.7976931348623157e308}, \"n\": [18446744073709551615, -9223372036854775808]")
        .replace("CC-BY-4.0", "CC-BY-9.0");
    let bytes = with(
        &newer,
        &[("ground.nsbmd", b"BMD0"), ("later/one.bin", &[0; 9])],
    );
    let mut file = BlockFile::read(&bytes).unwrap();
    let unknown: Vec<&str> = file.unknown_entries().collect();
    assert_eq!(unknown, ["ground.nsbmd", "later/one.bin"]);
    assert_eq!(file.licence, Some(Licence::Other("CC-BY-9.0".into())));
    let thing = |s: &str| Thing::parse(s);
    let things: Vec<Option<Thing>> = file.made_from.things().collect();
    assert_eq!(things, [thing("des/0x1f"), thing("rally/3"), None, None]);
    file.revision += 1;
    // Nothing is taken away by noting more, and nothing is there twice.
    file.made_from.add(thing("des/0x1f").unwrap(), false, true);
    file.made_from.add(thing("sta/0x02").unwrap(), true, false);
    let again = BlockFile::read(&file.write().unwrap()).unwrap();
    assert_eq!(again, file);
    let json = again.json();
    for kept in [
        "\"version\": 7",
        r#"{"block":"des/0x1f","by":0.1,"look":true,"shape":true},{"car":"rally/3"},{"track":"sta/easy/0"},7,{"block":"sta/0x02","look":false,"shape":true}]"#,
        "\"x\":[]",
        "\"ds\": {\"ground\":1.7976931348623157e+308}",
        "\"n\": [18446744073709551615,-9223372036854775808]",
        "\"needs\": 1",
    ] {
        assert!(json.contains(kept), "{kept}: {json}");
    }
}

/// Something that nobody understands counts as something of the game, and stays as it stands. Never is the block damaged by it.
#[test]
fn whatever_it_is_made_from_counts() {
    let json = hill().json();
    for odd in [
        r#"{"block": "sta/0x02", "shape": true, "look": false}"#,
        "\"the game\"",
        "true",
        "[[]]",
        r#"[{"block": "sta/2"}]"#,
    ] {
        let bytes = with(
            &json.replace("\"made_from\": null", &format!("\"made_from\": {odd}")),
            &[],
        );
        let file = BlockFile::read(&bytes).unwrap();
        assert!(!file.made_from.is_empty(), "{odd}");
        assert_eq!(
            file.origin(None).answer(),
            super::super::FromTheGame::Yes,
            "{odd}"
        );
        let written: Value = serde_json::from_str(&file.json()).unwrap();
        assert_eq!(
            written["made_from"],
            serde_json::from_str::<Value>(odd).unwrap()
        );
        let mut more = file.clone();
        more.made_from.add_unknown();
        more.made_from
            .add(Thing::parse("rally/3").unwrap(), false, true);
        let more = BlockFile::read(&more.write().unwrap()).unwrap();
        assert_eq!(
            more.made_from.things().last(),
            Some(Thing::parse("rally/3"))
        );
        assert!(
            more.json().contains(
                serde_json::from_str::<Value>(odd)
                    .unwrap()
                    .to_string()
                    .trim_matches(['[', ']'])
            ),
            "{odd}"
        );
    }
    assert!(
        BlockFile::read(&with(
            &json.replace("\"made_from\": null", "\"made_from\": []"),
            &[]
        ))
        .unwrap()
        .made_from
        .is_empty()
    );
}

/// Yes, nothing found, or nobody can say: only what was compared as a whole gives the second.
#[test]
fn three_answers() {
    use super::super::FromTheGame::*;
    let answer = |change: &dyn Fn(&mut BlockFile)| {
        let mut f = hill();
        change(&mut f);
        f.origin(None).answer()
    };
    let only_look = |f: &mut BlockFile, note: &str| {
        let ground = Part {
            look: Look::read(&glb(note)),
            ..Part::default()
        };
        f.block = Arc::new(OwnBlock {
            ground,
            raised: Part::default(),
            ..OwnBlock::clone(&f.block)
        });
    };
    // A shape without the game, a look, something newer.
    assert_eq!(answer(&|_| {}), NobodyCanSay);
    assert_eq!(answer(&|f| only_look(f, "{}")), NobodyCanSay);
    let note = |n: &str| format!(r#"{{"nodes": [{{"extras": {{"tmds": {n}}}}}]}}"#);
    assert_eq!(
        answer(&|f| only_look(f, &note(r#"{"role": "block", "block": "sta/0x02"}"#))),
        Yes
    );
    assert_eq!(answer(&|f| only_look(f, &note(r#"{"role": "sky"}"#))), Yes);
    assert_eq!(answer(&|f| f.made_from.add_unknown()), Yes);
    // With nothing but a shape, and that compared with a game of no blocks at all.
    let mut plain = hill();
    let ground = Part {
        shape: Some(shape(4096)),
        ..Part::default()
    };
    plain.block = Arc::new(OwnBlock {
        ground,
        raised: Part::default(),
        ..OwnBlock::clone(&plain.block)
    });
    let games = super::super::GamesShapes::none();
    assert_eq!(plain.origin(Some(&games)).answer(), NothingFound);
    let bytes = plain.write().unwrap();
    let all = entries(&bytes, 9).unwrap();
    let hzc = &bytes[all[1].1.clone()];
    let newer = |json: &str, more: &[(&str, &[u8])]| {
        let parts = [&[(JSON, json.as_bytes()), ("ground.hzc", hzc)], more].concat();
        BlockFile::read(&pack(&parts).unwrap())
            .unwrap()
            .origin(Some(&games))
            .answer()
    };
    assert_eq!(newer(&plain.json(), &[]), NothingFound);
    assert_eq!(
        newer(&plain.json(), &[("recipe.json", b"{}")]),
        NobodyCanSay
    );
    assert_eq!(
        newer(
            &plain.json().replace("\"needs\"", "\"base\": 1, \"needs\""),
            &[]
        ),
        NobodyCanSay
    );
}

#[test]
fn a_change_of_somebody_elses_is_another_block() {
    let theirs = hill();
    let mine = theirs.as_ones_own(BlockId([1; 8]));
    assert_eq!(
        (mine.revision, &mine.author, &mine.licence),
        (1, &None, &None)
    );
    assert_eq!(mine.block, theirs.block);
    // And that of it another one: everybody who had a part in it is named, the last one first.
    let mut mine = mine;
    (mine.name, mine.author) = ("Large hill".into(), Some("Kim".into()));
    let third = mine.as_ones_own(BlockId([2; 8]));
    let third = BlockFile::read(&third.write().unwrap()).unwrap();
    let said: Vec<_> = third
        .based_on
        .iter()
        .map(|b| {
            (
                b.id,
                b.revision,
                b.name.as_deref(),
                b.author.as_deref(),
                b.licence.clone(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (BlockId([1; 8]), 1, Some("Large hill"), Some("Kim"), None),
            (
                theirs.id,
                3,
                Some("Small hill"),
                Some("Jö \"Speedy\""),
                Some(Licence::CcBy)
            ),
        ]
    );
    // Never cut short in silence.
    let mut often = theirs;
    for i in 0..=MAX_BEFORE {
        assert_eq!(often.write().is_ok(), i <= MAX_BEFORE, "{i}");
        often = often.as_ones_own(BlockId([3; 8]));
    }
    assert_eq!(often.write(), Err(FileError::Field("based_on")));
}

#[test]
fn what_a_licence_allows_after_another() {
    use Licence::*;
    let other = Other("CC-BY-9.0".into());
    let may = |before: Option<&Licence>| -> Vec<&'static str> {
        let all = [
            ("0", Cc0),
            ("by", CcBy),
            ("sa", CcBySa),
            ("nc", CcByNc),
            ("ask", Ask),
        ];
        all.iter()
            .filter(|l| l.1.may_follow(before))
            .map(|l| l.0)
            .collect()
    };
    assert_eq!(may(Some(&Cc0)), ["0", "by", "sa", "nc", "ask"]);
    assert_eq!(may(Some(&CcBy)), ["by", "sa", "nc", "ask"]);
    assert_eq!(may(Some(&CcBySa)), ["sa"]);
    assert_eq!(may(Some(&CcByNc)), ["nc", "ask"]);
    for before in [None, Some(&Ask), Some(&other)] {
        assert_eq!(may(before), ["ask"]);
    }
}

#[test]
fn what_is_wrong_is_refused() {
    let json = hill().json();
    let read = |json: &str| BlockFile::read(&with(json, &[]));
    assert!(read(&json).is_ok());
    for (from, to, key) in [
        (
            "\"id\": \"5f0c9a1be2d34477\"",
            "\"id\": \"5F0C9A1BE2D34477\"",
            "id",
        ),
        ("\"id\": \"5f0c9a1be2d34477\"", "\"id\": \"5f\"", "id"),
        ("\"revision\": 3", "\"revision\": 0", "revision"),
        ("\"revision\": 3", "\"revision\": 3.5", "revision"),
        ("\"version\": 1,", "", "version"),
        ("\"Small hill\"", "null", "name"),
        ("\"Small hill\"", "\"\\u202ehill\"", "name"),
        ("\"Small hill\"", "\" hill\"", "name"),
        ("\"2026-12-24\"", "\"2026-02-29\"", "changed"),
        ("\"2026-12-24\"", "\"2026-12-24 10:00\"", "changed"),
        ("sta/0x02", "sta/2", "stands_for"),
        ("sta/0x02", "Sta/0x02", "stands_for"),
        ("[1,1,1]", "[1,1]", "size"),
        ("[1,1,1]", "[1,0,1]", "size"),
        (
            "\"based_on\": null",
            "\"based_on\": {\"id\": \"00000000000000ff\", \"revision\": 1}",
            "based_on",
        ),
        (
            "\"based_on\": null",
            "\"based_on\": [{\"id\": \"00000000000000ff\"}]",
            "based_on",
        ),
        (
            "\"based_on\": null",
            "\"based_on\": [{\"id\": \"00000000000000ff\", \"revision\": 1, \"name\": \"a\\nb\"}]",
            "based_on",
        ),
        // Twice the same field means one thing here and another elsewhere, however it is written and however deep.
        (
            "\"revision\": 3",
            "\"revision\": 3, \"name\": \"Other\"",
            "a field that is there twice",
        ),
        (
            "\"revision\": 3",
            "\"revision\": 3, \"n\\u0061me\": \"Other\"",
            "a field that is there twice",
        ),
        (
            "\"revision\": 3",
            "\"revision\": 3, \"x\": [{\"a\": {}, \"b\": [\"a\", \"a\"], \"a\" : 1}]",
            "a field that is there twice",
        ),
        // It would come back as another number.
        (
            "\"revision\": 3",
            "\"revision\": 3, \"x\": 18446744073709551616",
            "a number that is too large, and has to be a text,",
        ),
    ] {
        assert!(json.contains(from), "{from}");
        assert_eq!(
            read(&json.replace(from, to)),
            Err(FileError::Field(key)),
            "{to}"
        );
    }
    assert_eq!(
        read(&json.replace("\"needs\": 1", "\"needs\": 2, \"id\": 5")),
        Err(FileError::Newer)
    );
    assert_eq!(
        read(&json.replace("tmds-block", "tmds-track")),
        Err(FileError::NotABlock)
    );
    assert_eq!(read("[]"), Err(FileError::NotABlock));
    // Entries: a name twice, also in other letters, one that is no name, a look that is none, a shape that is none.
    for more in [
        "ground.glb",
        "Ground.HZC",
        "BLOCK.json",
        "a b",
        "",
        "/a",
        "a/",
        "a//b",
        ".",
        "..",
        "../a",
        "a/./b",
        "a/..",
        "ground.hzc/a",
    ] {
        let r = BlockFile::read(&with(&json, &[(more, b"x")]));
        assert!(matches!(r, Err(FileError::Name(_))), "{more}: {r:?}");
    }
    assert_eq!(
        BlockFile::read(&with(&json, &[("raised.glb", b"PK")])),
        Err(FileError::Look("raised.glb"))
    );
    let whole = hill().write().unwrap();
    let mut no_shape = hill();
    no_shape.block = Arc::new(OwnBlock {
        ground: Part::default(),
        raised: Part::default(),
        ..OwnBlock::clone(&no_shape.block)
    });
    assert_eq!(no_shape.write(), Err(FileError::Nothing));
    let mut bad = hill();
    bad.name = "a\nb".into();
    assert_eq!(bad.write(), Err(FileError::Field("name")));
    // Nothing before, behind or between the entries.
    assert_eq!(BlockFile::read(&whole[1..]), Err(FileError::NotABlock));
    assert_eq!(
        BlockFile::read(&[&whole[..], b"\0"].concat()),
        Err(FileError::NotABlock)
    );
    assert_eq!(BlockFile::read(&[]), Err(FileError::NotABlock));
}

/// Any byte changed, and any length: refused. Every byte of an entry has its check value, and every other one is compared.
#[test]
fn no_byte_can_change_in_silence() {
    let good = hill().write().unwrap();
    for at in 0..good.len() {
        for bit in [0, 3, 7] {
            let mut b = good.clone();
            b[at] ^= 1 << bit;
            assert!(BlockFile::read(&b).is_err(), "{at}");
        }
        assert!(BlockFile::read(&good[..at]).is_err());
    }
}

/// What somebody can do on purpose: other contents, packed anew with good check values. It is refused, or it is a block that is written again as it was read.
#[test]
fn hostile_contents_never_panic() {
    let good = hill().write().unwrap();
    let all = entries(&good, 9).unwrap();
    let all: Vec<(&str, &[u8])> = all.iter().map(|(n, at)| (*n, &good[at.clone()])).collect();
    let mut seed = 11u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % n
    };
    let pieces: [&[u8]; 14] = [
        b"\"",
        b"{",
        b"}",
        b"[",
        b"]",
        b",",
        b":",
        b"null",
        b"-1",
        b"1e999",
        b"\\",
        b"\\ud800",
        b"\xff",
        b"\"name\": 1,",
    ];
    let mut read = [0; 2];
    for i in 0..30_000 {
        let which = if i % 2 == 0 {
            0
        } else {
            1 + next(all.len() - 1)
        };
        let mut bytes = all[which].1.to_vec();
        for _ in 0..1 + next(2) {
            let at = next(bytes.len());
            match next(3) {
                0 => bytes[at] = next(256) as u8,
                1 => bytes.truncate(at.max(1)),
                _ => {
                    let piece = pieces[next(pieces.len())];
                    bytes.splice(at..at, piece.iter().copied());
                }
            }
        }
        let mut changed = all.clone();
        changed[which].1 = &bytes;
        if let Ok(file) = BlockFile::read(&pack(&changed).unwrap()) {
            read[which.min(1)] += 1;
            let again = file.write().unwrap();
            assert_eq!(BlockFile::read(&again).as_ref(), Ok(&file));
        }
    }
    eprintln!("read all the same: {read:?}");
    assert!(read[0] > 100 && read[1] > 100, "{read:?}");
}

#[test]
fn there_is_room_for_later_entries() {
    let names: Vec<String> = (0..300).map(|i| format!("pictures/{i}.png")).collect();
    let of = |n: usize| {
        let more: Vec<(&str, &[u8])> = names[..n].iter().map(|n| (&n[..], &b"x"[..])).collect();
        BlockFile::read(&with(&hill().json(), &more)).map(|f| f.unknown_entries().count())
    };
    assert_eq!(of(MAX_ENTRIES - 6), Ok(MAX_ENTRIES - 6));
    assert_eq!(of(MAX_ENTRIES), Err(FileError::NotABlock));
}

#[test]
fn names_of_blocks_ids_and_days() {
    for name in ["sta/0x02", "des/0xff", "ral/0x4c"] {
        assert_eq!(BlockName::parse(name).unwrap().to_string(), name);
    }
    for name in [
        "sta/0x2",
        "sta/0X02",
        "stadium/0x02",
        "sta/0x002",
        "sta",
        "sta/0x+2",
        "",
    ] {
        assert_eq!(BlockName::parse(name), None, "{name}");
    }
    for name in ["sta/0x02", "stadium/1", "rally/16"] {
        assert_eq!(Thing::parse(name).unwrap().to_string(), name);
    }
    for name in [
        "rally/0",
        "rally/17",
        "rally/03",
        "Rally/3",
        "ral/3",
        "rally/+3",
        "rally/3\n",
        "x",
    ] {
        assert_eq!(Thing::parse(name), None, "{name}");
    }
    assert_eq!(BlockId::parse("+f0c9a1be2d34477"), None);
    assert!(Day::parse("2028-02-29").is_some());
    for day in [
        "2026-2-3",
        "2026-13-01",
        "2026-04-31",
        "1999-01-01",
        "2100-02-29",
        "2026-00-10",
        "2026-01-00",
    ] {
        assert_eq!(Day::parse(day), None, "{day}");
    }
}
