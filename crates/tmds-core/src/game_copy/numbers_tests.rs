//! Without the game. With it: `tests/game_copy_corpus.rs`.

use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::blocks::Part;

fn shape(high: i32) -> Shape {
    let corners = [
        [-60_000, 0, -60_000],
        [-60_000, 0, 60_000],
        [60_000, high, 0],
    ];
    Shape::build(&corners, &[([0, 1, 2], 0)], None).unwrap().0
}

/// A block after 0x02, the same for the same id.
fn block(id: u8, high: i32) -> BlockFile {
    let ground = Part {
        shape: Some(shape(high)),
        ..Part::default()
    };
    let own = OwnBlock {
        environment: Environment::Stadium,
        stands_for: 2,
        ground,
        raised: Part::default(),
    };
    let id8 = crate::rom::sha1(&[id]);
    let id8 = BlockId(std::array::from_fn(|i| id8[i]));
    BlockFile::new(own, id8, &format!("Block {id}"), [1; 3])
}

fn free(_: Environment) -> Vec<u8> {
    (100..160).collect()
}

/// **The promise:** over a long line of copies, each made like the one before with any of the blocks, in any order, a number never means two blocks and a block never has two numbers.
#[test]
fn a_number_is_one_block_for_ever() {
    let mut seed = 77u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % n
    };
    for _ in 0..40 {
        let mut copy = Numbers::default();
        let (mut block_of, mut number_of) = (HashMap::new(), HashMap::new());
        for _ in 0..60 {
            let mut files: Vec<BlockFile> = Vec::new();
            for _ in 0..next(6) {
                let new = block(next(40) as u8, 5000 + 100 * next(2) as i32);
                if files.iter().all(|f| f.id != new.id) {
                    files.push(new);
                }
            }
            let given = copy.give(&files, &free).unwrap();
            assert_eq!(given.numbers.len(), files.len());
            for (file, number) in files.iter().zip(&given.numbers) {
                assert_eq!(*block_of.entry(*number).or_insert(file.id), file.id);
                assert_eq!(*number_of.entry(file.id).or_insert(*number), *number);
                assert_eq!(given.next.number_of(file), Some(*number));
            }
            // What is said to be missing is what was there and is not.
            let was = copy.list().iter().filter(|n| n.is_there);
            let gone: Vec<BlockId> = was
                .map(|n| n.id)
                .filter(|id| files.iter().all(|f| f.id != *id))
                .collect();
            assert_eq!(given.missing.iter().map(|n| n.id).collect::<Vec<_>>(), gone);
            for c in &given.changed {
                let before = copy.list().iter().find(|n| n.number == c.number).unwrap();
                let now = given
                    .next
                    .list()
                    .iter()
                    .find(|n| n.number == c.number)
                    .unwrap();
                assert_ne!(before.shapes, now.shapes);
            }
            // As it is read from the next copy.
            copy = Numbers::parse(&given.next.to_bytes()).unwrap();
            assert_eq!(copy, given.next);
        }
        assert!(block_of.len() > 30);
    }
}

/// Without an old copy the turn does not matter, and another set of blocks changes little: a number that is missing can be seen, one that is another block's cannot.
#[test]
fn a_forgotten_old_copy_is_mostly_a_missing_number() {
    let of = |ids: &[u8]| -> HashMap<u8, u8> {
        let files: Vec<BlockFile> = ids.iter().map(|id| block(*id, 5000)).collect();
        let given = Numbers::default().give(&files, &free).unwrap();
        ids.iter()
            .copied()
            .zip(given.numbers.iter().map(|n| n.id))
            .collect()
    };
    assert_eq!(of(&[1, 2, 3])[&2], of(&[2])[&2]);
    let (mut same, mut missing, mut another) = (0, 0, 0);
    for i in 0..50 {
        // Two copies with five blocks each, two of them in both, given in another order.
        let (a, b) = (
            of(&[i, i + 50, i + 100, i + 150, i + 200]),
            of(&[i + 51, i + 50, i + 101, i, i + 151]),
        );
        for (block, number) in &a {
            match b.iter().find(|(_, n)| *n == number) {
                None => missing += 1,
                Some((other, _)) if other == block => same += 1,
                Some(_) => another += 1,
            }
        }
    }
    eprintln!(
        "of 250 numbers {same} are the same block in the other copy, {missing} are missing there, {another} are another block"
    );
    assert!(same >= 90 && another < 25, "{same} {missing} {another}");
}

#[test]
fn what_is_no_number_is_refused() {
    let (a, b) = (block(1, 5000), block(2, 5000));
    let first = Numbers::default()
        .give(&[a.clone(), b.clone()], &free)
        .unwrap()
        .next;
    assert_eq!(
        first.give(&[a.clone(), a.clone()], &free),
        Err(NumbersError::Twice(a.id))
    );
    // One id for two different blocks of the game.
    let mut other = a.clone();
    let own = OwnBlock {
        stands_for: 3,
        ..OwnBlock::clone(&a.block)
    };
    other.block = Arc::new(own);
    assert!(matches!(
        first.give(&[other], &free),
        Err(NumbersError::AnotherBlock { .. })
    ));
    // Also those of blocks that are gone are nobody else's.
    let two = |_| vec![100, 101];
    let full = Numbers::default()
        .give(&[a.clone(), b.clone()], &two)
        .unwrap()
        .next;
    let empty = full.give(&[], &two).unwrap();
    assert_eq!(empty.missing.len(), 2);
    assert_eq!(
        empty.next.give(&[block(3, 5000)], &two),
        Err(NumbersError::NoneLeft("Stadium"))
    );
    assert_eq!(
        empty
            .next
            .give(std::slice::from_ref(&b), &two)
            .unwrap()
            .numbers,
        [full.number_of(&b).unwrap()]
    );
    // Another shape under the same id keeps the number and is said; but it is not this very block.
    let higher = block(1, 7000);
    let given = first.give(std::slice::from_ref(&higher), &free).unwrap();
    assert_eq!(
        (given.numbers[0], given.changed.len()),
        (first.number_of(&a).unwrap(), 1)
    );
    assert_eq!(first.number_of(&higher), None);

    let good = String::from_utf8(first.to_bytes()).unwrap();
    // What a newer version writes besides comes back.
    let more = good
        .replacen("\"is_there\"", "\"colour\": [1, 2.5], \"is_there\"", 1)
        .replacen("\"format\"", "\"made\": {\"by\": 7}, \"format\"", 1);
    let more = Numbers::parse(more.as_bytes()).unwrap();
    let after =
        String::from_utf8(more.give(&[a.clone(), b], &free).unwrap().next.to_bytes()).unwrap();
    assert!(
        after.contains("\"colour\"") && after.contains("\"made\""),
        "{after}"
    );
    let number = first.list()[0].number.to_string();
    let second = first.list()[1].number.to_string();
    for (from, to) in [
        ("\"needs\": 1", "\"needs\": 2"),
        ("tmds-numbers", "tmds-block"),
        ("\"revision\": 1", "\"revision\": -1"),
        ("\"beside\": \"sta/0x02\"", "\"beside\": \"des/0x02\""),
        ("\"beside\": \"sta/0x02\"", "\"beside\": null"),
        ("Block 1", "Block\\u202e1"),
        (
            "\"name\": \"Block 1\"",
            "\"name\": \"Block 1\", \"name\": \"x\"",
        ),
        (&second, &number),
        ("\"is_there\": true", "\"is_there\": 1"),
    ] {
        let bad = good.replacen(from, to, 1);
        assert_ne!(bad, good, "{from}");
        assert!(Numbers::parse(bad.as_bytes()).is_err(), "{from} -> {to}");
    }
    // Whatever stands there: never a panic, and what is read comes back.
    let mut seed = 3u64;
    for _ in 0..20_000 {
        let mut b = good.clone().into_bytes();
        for _ in 0..2 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let at = (seed >> 33) as usize % b.len();
            b[at] = (seed >> 24) as u8;
        }
        if let Ok(n) = Numbers::parse(&b) {
            assert_eq!(Numbers::parse(&n.to_bytes()), Ok(n));
        }
    }
}
