//! The reader with made-up files, whole, damaged and hostile.

use std::time::Instant;

use super::made_up::{GROUND, Made, STRAIGHT, around, pack};

use super::*;

#[test]
fn a_track_is_read() {
    for (is_old, is_packed, has_nodes) in [
        (false, true, true),
        (true, true, true),
        (false, false, false),
    ] {
        let made = Made {
            is_old,
            is_packed,
            has_nodes,
            laps: Some(3),
            has_skins: true,
            ..Made::default()
        };
        let t = read(&made.file()).expect("a track");
        assert_eq!(
            (&t.name[..], t.author.as_deref()),
            ("Hills of $5", Some("Jo"))
        );
        assert_eq!(t.environment.as_deref(), Some("Stadium"));
        assert_eq!((t.size, t.laps), ([32; 3], Some(3)));
        let names: Vec<&str> = t.blocks.iter().map(|b| &*b.name).collect();
        let road = "StadiumRoadMain";
        assert_eq!(
            names,
            [
                "StadiumRoadMainStartLine",
                road,
                road,
                "StadiumRoadMainFinishLine"
            ]
        );
        let skins: Vec<bool> = t.blocks.iter().map(|b| b.has_skin).collect();
        assert_eq!(skins, [true, false, false, true]);
        assert_eq!(
            (t.blocks[1].cell, t.blocks[1].flags),
            ([10, 1, 6], GROUND | STRAIGHT)
        );
        assert_eq!(t.blocks[1].variant(), 3);
        assert!(!t.is_locked && !t.has_mod && !t.is_extended);
        // The name of the account is in the file twice, and nowhere here.
        assert!(!format!("{t:?}").contains("the.account"));
    }
}

#[test]
fn single_marks_are_found_behind_the_blocks() {
    let plain = Made::default();
    let of = |made: Made| {
        let t = read(&made.file()).expect("a track");
        (t.is_locked, t.has_mod, t.is_extended, t.laps)
    };
    assert_eq!(of(plain.clone()), (false, false, false, None));
    let locked = Made {
        is_locked: true,
        ..plain.clone()
    };
    assert_eq!(of(locked), (true, false, false, None));
    let painted = Made {
        has_mod: true,
        is_old: true,
        ..plain.clone()
    };
    assert_eq!(of(painted), (false, true, false, None));
    let extended = Made {
        is_extended: true,
        ..plain
    };
    assert_eq!(of(extended), (false, false, true, None));
}

/// The older list has flags of two bytes.
#[test]
fn an_older_list_is_read() {
    let mut body = Vec::new();
    let mut u32s = |all: &[u32]| all.iter().for_each(|v| body.extend(v.to_le_bytes()));
    // No words: numbers and nothing in their place.
    u32s(&[
        0x0304_3013,
        3,
        u32::MAX,
        6,
        u32::MAX,
        0,
        u32::MAX,
        6,
        u32::MAX,
        32,
        32,
        32,
        0,
        1,
    ]);
    u32s(&[0x4000_0000, 4]);
    body.extend(b"Road\x02\x01\x02\x03\x07\x10");
    let t = read(&around(&body, false, &Made::default())).expect("a track");
    assert_eq!(t.environment.as_deref(), Some("Stadium"), "by its number");
    let b = &t.blocks[0];
    assert_eq!(
        (&*b.name, b.turn, b.cell, b.flags),
        ("Road", 2, [1, 2, 3], 0x1007)
    );
}

#[test]
fn what_is_no_track_is_refused_in_words() {
    let good = Made::default().file();
    let with = |at: usize, bytes: &[u8]| {
        let mut f = good.clone();
        f[at..at + bytes.len()].copy_from_slice(bytes);
        read(&f).expect_err("refused")
    };
    assert_eq!(read(b"").expect_err("nothing"), GbxError::NotGbx);
    assert_eq!(with(0, b"PNG"), GbxError::NotGbx);
    assert_eq!(with(3, &[2, 0]), GbxError::Version(2));
    assert_eq!(with(3, &[7, 0]), GbxError::Version(7));
    assert_eq!(with(5, b"T"), GbxError::Text);
    assert_eq!(with(6, b"C"), GbxError::Refers);
    assert!(matches!(with(7, b"X"), GbxError::Damaged(_)));
    // A drive of that game.
    assert_eq!(
        with(9, &0x0309_2000u32.to_le_bytes()),
        GbxError::NotATrack(0x0309_2000)
    );
    let made = Made::default();
    let body = |bytes: &[u32]| {
        let bytes: Vec<u8> = bytes.iter().flat_map(|v| v.to_le_bytes()).collect();
        read(&around(&bytes, false, &made)).expect_err("refused")
    };
    assert_eq!(body(&[0xFACA_DE01]), GbxError::NoBlocks);
    assert_eq!(body(&[0x0304_3099, 0]), GbxError::Unknown(0x0304_3099));
    // Something inside it that nobody has described.
    assert_eq!(
        body(&[0x0304_3011, 1, 0x0309_2000, 0x0309_2000]),
        GbxError::Unknown(0x0309_2000)
    );
    assert_eq!(body(&[]), CUT);
    assert_eq!(
        body(&[0x0304_300D, 3, 0x4000_0005]),
        GbxError::Damaged("a name refers to none")
    );
    let turned = Made {
        blocks: vec![("StadiumRoadMain".into(), 4, [1; 3], 0)],
        ..Made::default()
    };
    assert_eq!(
        read(&turned.file()),
        Err(GbxError::Damaged("a block is turned too often"))
    );
}

/// A small file can't ask for much: every number in it that says how much there is, set to a huge one, is refused at once.
#[test]
fn nothing_is_made_on_the_word_of_a_file() {
    let begun = Instant::now();
    let made = Made::default();
    let list = |count: u32| {
        let words = [
            0x0304_301F,
            3,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            0,
            u32::MAX,
            u32::MAX,
            u32::MAX,
            32,
            32,
            32,
            0,
            1,
            count,
        ];
        let body: Vec<u8> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
        read(&around(&body, false, &made))
    };
    assert!(matches!(list(u32::MAX), Err(GbxError::TooLarge { .. })));
    assert!(matches!(
        list(MAX_BLOCKS + 1),
        Err(GbxError::TooLarge { .. })
    ));
    assert_eq!(list(MAX_BLOCKS), Err(CUT));
    // The packed part says how large it gets.
    let good = made.file();
    let body = made.body();
    let at = good.len() - pack(&body).len() - 8;
    assert_eq!(good[at..at + 4], (body.len() as u32).to_le_bytes());
    let says = |len: u32| {
        let mut f = good.clone();
        f[at..at + 4].copy_from_slice(&len.to_le_bytes());
        read(&f)
    };
    assert!(matches!(says(u32::MAX), Err(GbxError::TooLarge { .. })));
    for wrong in [
        0,
        body.len() as u32 - 1,
        body.len() as u32 + 1,
        MAX_BODY as u32,
    ] {
        assert_eq!(says(wrong), Err(GbxError::Unpack), "{wrong}");
    }
    let large = vec![b'G'; MAX_FILE + 1];
    assert!(matches!(read(&large), Err(GbxError::TooLarge { .. })));
    // One that unpacks to many times its size: four letters, and then the same again for 16 MB. It is within the limit, and no track.
    let zeros = (16 << 20) / 255;
    let mut bomb = vec![21, 1, 0, 0, 0, 0x20];
    bomb.extend(std::iter::repeat_n(0, zeros));
    bomb.extend([1, 12, 0, 0x11, 0, 0]);
    let len = 4 + zeros * 255 + 1 + 33;
    let mut f = good[..at].to_vec();
    f.extend((len as u32).to_le_bytes());
    f.extend((bomb.len() as u32).to_le_bytes());
    f.extend(bomb);
    let got = read(&f);
    assert!(matches!(got, Err(GbxError::Unknown(_))), "{got:?}");
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

/// Cut off anywhere, and with any byte changed: an answer each time, and never a panic.
#[test]
fn damaged_files_are_refused_or_read() {
    let made = Made {
        has_skins: true,
        has_mod: true,
        is_locked: true,
        is_packed: false,
        ..Made::default()
    };
    let good = made.file();
    let whole = read(&good).expect("a track");
    for len in 0..good.len() {
        // What is behind the blocks can be missing.
        if let Ok(t) = read(&good[..len]) {
            assert_eq!(t.blocks, whole.blocks, "{len}");
        }
    }
    for at in 0..good.len() {
        for change in [1, 0x80, 0xFF] {
            let mut f = good.clone();
            f[at] ^= change;
            let _ = read(&f);
        }
    }
    // The same where it is packed.
    let packed = Made {
        is_packed: true,
        ..made
    }
    .file();
    for at in 0..packed.len() {
        let mut f = packed.clone();
        f[at] ^= 0xFF;
        let _ = read(&f);
        let _ = read(&packed[..at]);
    }
    // And with noise in several places.
    let mut seed = 0x2026_1225u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..20_000 {
        let mut f = good.clone();
        for _ in 0..1 + next() % 6 {
            let at = next() as usize % f.len();
            f[at] = next() as u8;
        }
        let _ = read(&f);
    }
}

#[test]
fn names_lose_their_colours() {
    for (name, is) in [
        ("$f00Red", "Red"),
        ("$o$i$sBold$z", "Bold"),
        ("5 $$", "5 $"),
        ("$l[http://example.org/x]Here$l", "Here"),
        ("$fGood", "Good"),
        ("end$", "end"),
        ("$l[never closed", ""),
        ("  plain  ", "plain"),
    ] {
        assert_eq!(without_styles(name), is, "{name}");
    }
}
