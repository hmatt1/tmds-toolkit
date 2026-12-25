//! Copies of a small made-up game, so that they are tried everywhere. Those of the real one: `game_copy_corpus.rs`.

mod common;

use common::{build_rom, sample_files};
use tmds_core::game_copy::{Change, CopyError, GameCopy, compare};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;

fn change(path: &str, bytes: &[u8]) -> Change {
    Change {
        path: path.into(),
        bytes: bytes.into(),
    }
}

/// **Whatever is damaged is found:** each single byte of a copy, wherever it stands. That is all that keeps a mistake in making a copy from getting out.
#[test]
fn every_byte_of_a_copy_is_looked_at() {
    let game = build_rom();
    let rom = Rom::parse_unverified(&game).unwrap();
    let files = sample_files();
    // One file becomes larger, so that others move and lose their names; or one only smaller, so that there is room between two.
    let (first, last) = (files[0].name, files[files.len() - 1].name);
    let mut moved = 0;
    // As large as it can be, less a little.
    let full = |large: &str, small: &str| {
        let with = |n: usize| {
            let one: Vec<u8> = (0..n).map(|i| ((i * i * 151) >> 3) as u8).collect();
            vec![change(large, &one), change(small, b"")]
        };
        let most = 20 + GameCopy::of(&rom, &with(20)).unwrap().room_left;
        with(most - 5)
    };
    for changes in [
        full(first, last),
        full(last, first),
        vec![change(first, b"")],
    ] {
        let copy = GameCopy::of(&rom, &changes).unwrap();
        compare(&rom, copy.bytes(), &changes, &[]).unwrap();
        moved += copy.moved;
        let mut slipped = Vec::new();
        for at in 0..copy.bytes().len() {
            for bit in [1, 0x80] {
                let mut bad = copy.bytes().to_vec();
                bad[at] ^= bit;
                if compare(&rom, &bad, &changes, &[]).is_ok() {
                    slipped.push(at);
                }
            }
        }
        assert_eq!(slipped, [0usize; 0], "nobody looked at these");
        // Not all that was meant, or something more.
        assert!(compare(&rom, copy.bytes(), &changes[1..], &[]).is_err());
        assert!(compare(&rom, &game, &changes, &[]).is_err());
        assert!(compare(&rom, &copy.bytes()[..game.len() - 1], &changes, &[]).is_err());
    }
    assert!(moved > 0);
    compare(&rom, &game, &[], &[]).unwrap();
}

/// Two entries of the list that lead to one place, each with good contents.
#[test]
fn files_over_each_other_are_found() {
    let game = build_rom();
    let rom = Rom::parse_unverified(&game).unwrap();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let names: Vec<&str> = sample_files().iter().map(|f| f.name).collect();
    // Two files with the same contents, and then the second one's entry shows the first one's place.
    let same = b"the very same contents".to_vec();
    let changes = [change(names[0], &same), change(names[1], &same)];
    let copy = GameCopy::of(&rom, &changes).unwrap();
    let there = Rom::parse_unverified(copy.bytes()).unwrap();
    let there = Vfs::from_rom(&there).unwrap();
    let info = |i: usize| there.file_info(vfs.find(names[i]).unwrap()).unwrap();
    let begin = copy.bytes().len() - {
        let zip = there.zip().data();
        let at = copy
            .bytes()
            .windows(zip.len())
            .position(|w| w == zip)
            .unwrap();
        copy.bytes().len() - at
    };
    let mut bad = copy.bytes().to_vec();
    let entry = begin + info(1).record.offset + 42;
    bad[entry..entry + 4].copy_from_slice(&(info(0).local.header_offset as u32).to_le_bytes());
    let again = Rom::parse_unverified(&bad).unwrap();
    let again = Vfs::from_rom(&again).unwrap();
    assert_eq!(
        again.read_path(names[1]).unwrap()[..],
        same[..],
        "it can be read all the same"
    );
    assert_eq!(
        compare(&rom, &bad, &changes, &[]),
        Err(CopyError::Wrong("two files lie over each other"))
    );
}

/// The same with files that the game does not have: every byte of the archive, of its index and of all else.
#[test]
fn every_byte_is_looked_at_with_new_files_too() {
    let game = build_rom();
    let rom = Rom::parse_unverified(&game).unwrap();
    let old = sample_files()[0].name;
    let folder = old.rsplit_once('/').unwrap().0;
    // Its name is the end of one that is there, so that it needs no letters of its own.
    let name = &old.rsplit_once('/').unwrap().1[1..];
    let added = [change(&format!("{folder}/{name}"), b"new")];
    let changes = [change(old, b"")];
    let copy = match GameCopy::with_new(&rom, &changes, &added) {
        Ok(copy) => copy,
        Err(e) => panic!("{e}"),
    };
    compare(&rom, copy.bytes(), &changes, &added).unwrap();
    assert!(compare(&rom, copy.bytes(), &changes, &[]).is_err());
    let slipped: Vec<usize> = (0..copy.bytes().len())
        .filter(|&at| {
            let mut bad = copy.bytes().to_vec();
            bad[at] ^= 1;
            compare(&rom, &bad, &changes, &added).is_ok()
        })
        .collect();
    assert_eq!(slipped, [0usize; 0]);
}
