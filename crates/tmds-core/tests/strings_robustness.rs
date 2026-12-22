//! Strings robustness and semantics on synthetic `tokens.dat` / `.str` files built in-test (no ROM data): each
//! decoder rule of `docs/formats/strings.md` §2/§4 broken → its typed error; the bounded lookup agrees with a
//! literal model of the game's unbounded walk wherever the game's walk stays inside the blob; truncations and
//! random mutations never panic.

mod common;

use common::Rng;
use tmds_core::strings::{
    Part, StringsError, TextTable, Tokens, name_hash, names_equal, parse_str,
};

/// Builds `tokens.dat` from (part, name) records: grouped by bucket (stable), sizes and counts filled in;
/// `part_sizes` from the texts each record gets (`text_of`).
fn build_tokens(records: &[(u8, &[u8])], extra_size: u32) -> Vec<u8> {
    let mut by_bucket: Vec<Vec<(u8, &[u8])>> = vec![Vec::new(); 256];
    for &(p, n) in records {
        by_bucket[usize::from(name_hash(n))].push((p, n));
    }
    let mut counts = [0u16; 3];
    let mut sizes = [extra_size; 3];
    let mut bucket_bytes = [0u16; 256];
    let mut blob = Vec::new();
    for (b, list) in by_bucket.iter().enumerate() {
        for &(p, n) in list {
            blob.push(p);
            blob.extend_from_slice(n);
            blob.push(0);
            bucket_bytes[b] += 2 + n.len() as u16;
            if let Some(c) = counts.get_mut(usize::from(p)) {
                *c += 1;
                sizes[usize::from(p)] += text_of(n).len() as u32 + 1;
            }
        }
    }
    let mut o = Vec::new();
    for p in 0..3 {
        o.extend_from_slice(&counts[p].to_le_bytes());
        o.extend_from_slice(&sizes[p].to_le_bytes());
    }
    for b in bucket_bytes {
        o.extend_from_slice(&b.to_le_bytes());
    }
    o.extend_from_slice(&blob);
    o
}

fn text_of(name: &[u8]) -> Vec<u8> {
    let mut t = b"Text of ".to_vec();
    t.extend_from_slice(name);
    t.push(0xE9);
    t
}

/// The `.str` for part p: the texts of p's records in blob order.
fn build_str(tokens: &Tokens, p: Part) -> Vec<u8> {
    let mut o = Vec::new();
    for &id in tokens.part_ids(p) {
        let t = text_of(&tokens.records[id].name);
        o.extend_from_slice(&(t.len() as u16).to_le_bytes());
        o.extend_from_slice(&t);
    }
    o
}

fn sample() -> Vec<(u8, &'static [u8])> {
    vec![
        (0, b"ok"),
        (0, b"cancel"),
        (1, b"sta_tp_straight"),
        (1, b"sta_tp_curve"),
        (1, b"menu_title"),
        (2, b"lap"),
        (2, b"checkpoint"),
        (2, b"ab"),
        (1, b"x"),
        (2, b"dup"),
        (2, b"DUP"),
    ]
}

/// The game's `textTableFindId` over the raw blob, walking without bounds; `None` also when it would read past the
/// blob (where the game's behaviour is undefined) — reported separately as `Err(())`.
fn game_find(data: &[u8], name: &[u8]) -> Result<Option<usize>, ()> {
    if name.is_empty() {
        return Ok(None);
    }
    let blob = &data[0x212..];
    let b = usize::from(name_hash(name));
    let bucket = |i: usize| u16::from_le_bytes([data[0x12 + 2 * i], data[0x13 + 2 * i]]) as usize;
    let off: usize = (0..b).map(bucket).sum();
    let mut idx = 0usize;
    let mut at = 0usize;
    while at < off {
        let nul = blob[at + 1..].iter().position(|&c| c == 0).ok_or(())?;
        at += nul + 2;
        idx += 1;
    }
    loop {
        if at >= blob.len() {
            return Err(());
        }
        let nul = blob[at + 1..].iter().position(|&c| c == 0).ok_or(())?;
        let cand = &blob[at + 1..at + 1 + nul];
        if names_equal(cand, name) {
            return Ok(Some(idx));
        }
        if usize::from(name_hash(cand)) != b {
            return Ok(None);
        }
        at += nul + 2;
        idx += 1;
    }
}

#[test]
fn lookup_and_texts() {
    let data = build_tokens(&sample(), 0);
    let tokens = Tokens::parse(&data).expect("valid");
    assert_eq!(tokens.records.len(), 11);
    assert_eq!(tokens.part_counts, [2, 4, 5]);
    let mut table = TextTable::new(tokens.clone());
    for p in Part::ALL {
        table.load_part(p, &build_str(&tokens, p)).expect("str");
    }
    for &(_, n) in &sample() {
        let id = tokens.find_id(n).expect("found");
        if n != b"DUP" {
            assert_eq!(tokens.records[id].name, n);
            assert_eq!(table.get(n), text_of(n).as_slice());
        } else {
            // Equal under the 0xDF fold: the first wins.
            assert_eq!(tokens.records[id].name, b"dup");
        }
    }
    assert_eq!(tokens.find_id(b"OK"), tokens.find_id(b"ok"));
    assert_eq!(tokens.find_id(b""), None);
    assert_eq!(tokens.find_id(b"missing"), None);
    assert_eq!(table.get(b"missing"), b"");
    // A part not loaded resolves to "".
    let mut partial = TextTable::new(tokens.clone());
    partial
        .load_part(Part::Common, &build_str(&tokens, Part::Common))
        .expect("str");
    assert_eq!(partial.get(b"lap"), b"");
    assert_eq!(partial.get(b"ok"), text_of(b"ok").as_slice());
}

#[test]
fn bounded_lookup_matches_the_games_walk() {
    let data = build_tokens(&sample(), 0);
    let tokens = Tokens::parse(&data).expect("valid");
    let mut queries: Vec<Vec<u8>> = Vec::new();
    for &(_, n) in &sample() {
        queries.push(n.to_vec());
        queries.push(n.to_ascii_uppercase());
        let mut sp = n.to_vec();
        sp.extend_from_slice(b" tail");
        queries.push(sp);
        let mut longer = n.to_vec();
        longer.push(b'z');
        queries.push(longer);
    }
    // Every bucket: a miss that hashes to it.
    for c1 in 0u8..=255 {
        for c2 in *b"aq" {
            let q = vec![c1.max(1), c2];
            queries.push(q);
        }
    }
    let mut compared = 0;
    let mut past_end = 0;
    for q in &queries {
        match game_find(&data, q) {
            Ok(want) => {
                assert_eq!(tokens.find_id(q), want, "query {q:?}");
                compared += 1;
            }
            Err(()) => {
                // The game reads past `names`; the bounded lookup gives None.
                assert_eq!(tokens.find_id(q), None, "query {q:?}");
                past_end += 1;
            }
        }
    }
    assert!(compared > 500 && past_end > 0, "{compared} {past_end}");
    // The space rule across buckets: "ab tail" finds "ab" if "ab" is the record right after its bucket, else not;
    // in every case it agrees with the game (checked above).
}

#[test]
fn each_rule_has_its_error() {
    let good = build_tokens(&sample(), 0);
    assert!(matches!(
        Tokens::parse(&good[..0x211]),
        Err(StringsError::OutOfBounds { .. })
    ));
    // Bucket sum ≠ blob.
    let mut b = good.clone();
    b.push(0);
    assert!(matches!(
        Tokens::parse(&b),
        Err(StringsError::BucketSum { .. })
    ));
    // Bad part byte.
    let b = build_tokens(&[(3, b"x")], 0);
    assert!(matches!(
        Tokens::parse(&b),
        Err(StringsError::BadPart { part: 3, .. })
    ));
    // Part counts.
    let mut b = good.clone();
    b[0] = 9;
    assert!(matches!(
        Tokens::parse(&b),
        Err(StringsError::PartCount { part: 0, .. })
    ));
    // Unterminated record.
    let mut b = good.clone();
    let last = b.len() - 1;
    b[last] = b'!';
    assert!(matches!(
        Tokens::parse(&b),
        Err(StringsError::Unterminated { .. })
    ));
    // Wrong bucket: move one record's bytes to bucket 0's count.
    let one = build_tokens(&[(0, b"ok")], 0);
    let h = usize::from(name_hash(b"ok"));
    let mut b = one.clone();
    let size = u16::from_le_bytes([b[0x12 + 2 * h], b[0x13 + 2 * h]]);
    b[0x12 + 2 * h..0x14 + 2 * h].copy_from_slice(&0u16.to_le_bytes());
    let other = if h == 0 { 1 } else { 0 };
    b[0x12 + 2 * other..0x14 + 2 * other].copy_from_slice(&size.to_le_bytes());
    assert!(matches!(
        Tokens::parse(&b),
        Err(StringsError::WrongBucket { .. })
    ));
    // Bucket boundary inside a record.
    let two = build_tokens(&[(0, b"ok"), (0, b"cancel")], 0);
    let (ha, hb) = (
        usize::from(name_hash(b"ok")),
        usize::from(name_hash(b"cancel")),
    );
    assert_ne!(ha, hb);
    let (first, second) = if ha < hb { (ha, hb) } else { (hb, ha) };
    let mut b = two.clone();
    let v = u16::from_le_bytes([b[0x12 + 2 * first], b[0x13 + 2 * first]]);
    b[0x12 + 2 * first..0x14 + 2 * first].copy_from_slice(&(v - 1).to_le_bytes());
    let w = u16::from_le_bytes([b[0x12 + 2 * second], b[0x13 + 2 * second]]);
    b[0x12 + 2 * second..0x14 + 2 * second].copy_from_slice(&(w + 1).to_le_bytes());
    assert!(matches!(
        Tokens::parse(&b),
        Err(StringsError::BucketBoundary { .. })
    ));

    // .str rules.
    let tokens = Tokens::parse(&good).expect("valid");
    let s = build_str(&tokens, Part::FrontEnd);
    assert!(parse_str(&s, &tokens, Part::FrontEnd).is_ok());
    let mut t = s.clone();
    t.push(0);
    assert!(matches!(
        parse_str(&t, &tokens, Part::FrontEnd),
        Err(StringsError::TrailingBytes { .. })
    ));
    assert!(matches!(
        parse_str(&s[..s.len() - 1], &tokens, Part::FrontEnd),
        Err(StringsError::OutOfBounds { .. })
    ));
    assert!(matches!(
        parse_str(&s[..0], &tokens, Part::FrontEnd),
        Err(StringsError::EntryCount { found: 0, .. })
    ));
    // Σ(len + 1) over partSizes.
    let mut small = good.clone();
    small[8..12].copy_from_slice(&1u32.to_le_bytes());
    let st = Tokens::parse(&small).expect("valid tokens");
    assert!(matches!(
        parse_str(&s, &st, Part::FrontEnd),
        Err(StringsError::BufferOverflow { part: 1, .. })
    ));
}

#[test]
fn truncation_and_mutation_never_panic() {
    let good = build_tokens(&sample(), 0);
    for len in 0..good.len() {
        assert!(Tokens::parse(&good[..len]).is_err(), "truncated to {len}");
    }
    let tokens = Tokens::parse(&good).expect("valid");
    let s = build_str(&tokens, Part::BackEnd);
    for len in 0..s.len() {
        assert!(parse_str(&s[..len], &tokens, Part::BackEnd).is_err());
    }
    let mut rng = Rng::new(0x5354_5253);
    for _ in 0..20_000 {
        let mut b = good.clone();
        for _ in 0..1 + rng.below(3) {
            let i = rng.below(b.len());
            b[i] = rng.next_u64() as u8;
        }
        if let Ok(t) = Tokens::parse(&b) {
            for r in &t.records {
                // Every name is found (itself or an earlier name equal under the fold).
                if !r.name.is_empty() {
                    let id = t.find_id(&r.name).expect("own name found");
                    assert!(names_equal(&t.records[id].name, &r.name));
                }
            }
            let _ = t.find_id(b"zzz");
        }
        let mut m = s.clone();
        let i = rng.below(m.len());
        m[i] = rng.next_u64() as u8;
        let _ = parse_str(&m, &tokens, Part::BackEnd);
    }
}
