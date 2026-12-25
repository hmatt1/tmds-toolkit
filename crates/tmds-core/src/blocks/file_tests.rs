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

#[test]
fn what_nobody_knows_is_kept() {
    let json = hill().json();
    let newer = json
        .replace("\"version\": 1", "\"version\": 7")
        .replace("\"made_from\": null", "\"made_from\": {\"block\": \"des/0x1f\", \"shape\": true, \"look\": false, \"by\": 0.1}")
        .replace("\"based_on\": null", "\"based_on\": {\"id\": \"00000000000000ff\", \"revision\": 2, \"x\": []}, \"ds\": {\"ground\": 1.7976931348623157e308}")
        .replace("CC-BY-4.0", "CC-BY-9.0");
    let bytes = with(
        &newer,
        &[("ground.nsbmd", b"BMD0"), ("later/one.bin", &[0; 9])],
    );
    let file = BlockFile::read(&bytes).unwrap();
    assert_eq!(
        file.unknown_entries().collect::<Vec<_>>(),
        ["ground.nsbmd", "later/one.bin"]
    );
    assert_eq!(file.licence, Some(Licence::Other("CC-BY-9.0".into())));
    assert_eq!(
        file.made_from.as_ref().unwrap().block.to_string(),
        "des/0x1f"
    );
    let mut file = file;
    file.revision += 1;
    let again = BlockFile::read(&file.write().unwrap()).unwrap();
    assert_eq!(again, file);
    let json = again.json();
    for kept in [
        "\"version\": 7",
        "\"by\":0.1",
        "\"x\":[]",
        "\"ds\": {\"ground\":1.7976931348623157e+308}",
        "\"needs\": 1",
    ] {
        assert!(json.contains(kept), "{kept}: {json}");
    }
}

#[test]
fn a_change_of_somebody_elses_is_another_block() {
    let theirs = hill();
    let mine = theirs.as_ones_own(BlockId([1; 8]));
    assert_eq!(
        (mine.revision, &mine.author, &mine.licence),
        (1, &None, &None)
    );
    let from = mine.based_on.as_ref().unwrap();
    assert_eq!((from.id, from.revision), (theirs.id, 3));
    assert_eq!(mine.block, theirs.block);
    assert_eq!(BlockFile::read(&mine.write().unwrap()).unwrap(), mine);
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
            "\"made_from\": null",
            "\"made_from\": {\"block\": \"sta/0x02\"}",
            "made_from",
        ),
        (
            "\"based_on\": null",
            "\"based_on\": {\"id\": \"00000000000000ff\"}",
            "based_on",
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
    for more in ["ground.glb", "Ground.HZC", "BLOCK.json", "a b", ""] {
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

/// Any byte changed, and any length: refused, or read and written again as it is. Every byte of an entry has its check value.
#[test]
fn hostile_files_never_panic() {
    let good = hill().write().unwrap();
    let mut read = 0;
    for at in 0..good.len() {
        for bit in [0, 3, 7] {
            let mut b = good.clone();
            b[at] ^= 1 << bit;
            read += usize::from(BlockFile::read(&b).is_ok());
        }
        assert!(BlockFile::read(&good[..at]).is_err());
    }
    assert_eq!(read, 0);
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
