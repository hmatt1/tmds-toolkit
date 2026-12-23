//! Save files written in the test with invented names (no save data): recognition, the kinds of files, every state of a
//! slot, interrupted writes, cut files, byte accounting, hostile bytes, and the marker test for privacy. Spec:
//! `docs/formats/save.md`. Nothing here prints a byte or a name of a save.

mod common;
#[path = "common/custom.rs"]
mod custom;

use std::collections::BTreeSet;

use common::Rng;
use custom::{
    AFTERWARDS, HIDDEN, IMAGE, Image, Packed, TABLES, bits_of, desmume_footer, flip, floor,
    library, marked, search_all, slot_at, write_record,
};
use tmds_core::custom::{CustomError, CustomTrack, PackedTrack, packed_len};
use tmds_core::save::{
    Check, Container, MAX_FILE_LEN, SaveError, SaveFile, SaveNote, SlotProblem, SlotState,
    TableKind,
};
use tmds_core::tracks::{CustomSource, PlaceOptions};

fn parse(bytes: &[u8]) -> SaveFile {
    SaveFile::parse(bytes).unwrap_or_else(|e| panic!("{e}"))
}

fn error(bytes: &[u8]) -> SaveError {
    SaveFile::parse(bytes).expect_err("no save")
}

/// The numbers of the slots that give a track.
fn tracks(s: &SaveFile) -> Vec<u8> {
    s.slots()
        .iter()
        .filter(|s| s.track().is_some())
        .map(|s| s.number)
        .collect()
}

/// Three tracks with a gap before and between them.
fn three() -> Image {
    let mut i = Image::default();
    i.save(2, &Packed::race().pack());
    i.save(3, &Packed::roads(127).pack());
    i.save(59, &Packed::roads(30).pack());
    i
}

// ---- Recognition (5.2). ----

#[test]
fn a_good_save_is_read_at_once() {
    let s = parse(&three().build());
    assert_eq!(
        (s.good_tables(), s.is_damaged(), s.warning()),
        (10, false, None)
    );
    assert_eq!((s.container(), s.data_len()), (Container::Raw, IMAGE));
    assert!(s.notes().is_empty());
    for (i, t) in s.tables().iter().enumerate() {
        assert_eq!(t.kind, TableKind::ALL[i]);
        assert_eq!((t.offset, t.offset + t.len), (TABLES[i], TABLES[i + 1]));
    }
    assert_eq!(s.slots().len(), 60);
    assert_eq!(tracks(&s), [2, 3, 59]);
    assert_eq!(s.used_slots().count(), 3);
    let race = s.track(2).unwrap();
    assert!(race == &PackedTrack::decode(&Packed::race().pack()).unwrap());
    for slot in s.used_slots() {
        assert_eq!(slot.copies, Some([Check::Good; 2]));
        assert_eq!((slot.copy_used(), slot.copies_differ), (Some(1), false));
        assert!(slot.notes().is_empty() && slot.problem_text().is_none());
    }
    assert_eq!(s.track(0), Err(SlotProblem::Free));
    assert_eq!(s.track(60), Err(SlotProblem::NoSuchSlot));
    assert_eq!(s.track(255), Err(SlotProblem::NoSuchSlot));
    // A save without tracks is a good save.
    let s = parse(&Image::default().build());
    assert_eq!((s.good_tables(), s.used_slots().count()), (10, 0));
    assert_eq!(s.list_problem(), None);
}

#[test]
fn all_sixty_slots() {
    let mut i = Image::default();
    for n in 0..60u8 {
        i.save(n.into(), &Packed::roads(127 - n).pack());
    }
    let s = parse(&i.build());
    assert_eq!(tracks(&s).len(), 60);
    for n in 0..60u8 {
        assert_eq!(s.track(n).unwrap().pieces.len(), usize::from(127 - n));
    }
}

#[test]
fn the_verdicts() {
    let good = three().build();
    // One to nine good tables: a damaged save, whichever they are.
    for (bad, &at) in TABLES.iter().enumerate().take(10) {
        let mut b = good.clone();
        flip(&mut b, at + 5);
        let s = parse(&b);
        assert_eq!((s.good_tables(), s.is_damaged()), (9, true));
        assert!(s.warning().unwrap().contains("keep a copy"));
        assert_eq!(s.tables()[bad].check, Check::Bad);
        if bad == 9 {
            // Without a list there is no search for tracks.
            assert_eq!(s.list_problem(), Some(SlotProblem::ListDamaged));
            assert!(s.slots().is_empty());
            assert_eq!(s.track(2), Err(SlotProblem::ListDamaged));
        } else {
            assert_eq!((tracks(&s).len(), s.list_problem()), (3, None));
        }
    }
    let mut b = good.clone();
    for at in &TABLES[..9] {
        flip(&mut b, at + 5);
    }
    let s = parse(&b);
    assert_eq!((s.good_tables(), tracks(&s).len()), (1, 3));
    // None.
    flip(&mut b, TABLES[9] + 5);
    assert_eq!(error(&b), SaveError::NotASave);
    assert_eq!(error(&good[1..]), SaveError::NotASave);
    // One repeated byte, whatever it is.
    for v in 0..=255u8 {
        assert_eq!(error(&vec![v; IMAGE]), SaveError::Empty, "{v:#x}");
    }
    assert_eq!(error(&[0xFF; 8192]), SaveError::Empty);
    // Only the first 64 KiB decide.
    let mut b = vec![0xFF; IMAGE];
    b.extend([1, 2, 3]);
    assert_eq!(error(&b), SaveError::Empty);
    b[70] = 0;
    assert_eq!(error(&b), SaveError::NotASave);
    assert_eq!(error(&[]), SaveError::NoBytes);
}

// ---- Files (5.1). ----

#[test]
fn larger_files() {
    let good = three().build();
    let plain = parse(&good);
    for (fill, noted) in [(vec![0xFF; 0x70000], false), (vec![0; 0x70000], false), {
        let mut other = vec![0xFF; 0x70000];
        other[0x6FFFF] = 0;
        (other, true)
    }] {
        let mut b = good.clone();
        b.extend(fill);
        let s = parse(&b);
        assert_eq!(s.notes().contains(&SaveNote::MoreData), noted);
        assert_eq!(s.data_len(), 0x80000);
        assert!(s.slots() == plain.slots() && s.tables() == plain.tables());
    }
    // Many megabytes, and more than anybody's save.
    let mut b = good;
    b.resize(MAX_FILE_LEN, 0xFF);
    assert!(parse(&b).slots() == plain.slots());
    b.push(0xFF);
    assert_eq!(error(&b), SaveError::TooLarge { len: b.len() });
}

#[test]
fn desmume_files() {
    let with = |image: &[u8], padded: usize, version: u32| {
        let mut b = image.to_vec();
        b.extend(desmume_footer(padded as u32, version));
        b
    };
    let full = three().build();
    let plain = parse(&full);
    let s = parse(&with(&full, IMAGE, 0));
    assert_eq!((s.container(), s.data_len()), (Container::Desmume, IMAGE));
    assert!(s.notes().is_empty() && s.slots() == plain.slots());
    // 8 KiB: a good save without tracks.
    let small = &Image::default().build()[..0x2000];
    let s = parse(&with(small, 0x2000, 0));
    assert_eq!((s.container(), s.data_len()), (Container::Desmume, 0x2000));
    assert_eq!((s.good_tables(), s.used_slots().count()), (10, 0));
    // A footer that is not this file's: read as a raw file, and said.
    for b in [
        with(&full, IMAGE, 1),
        with(&full, 0x2000, 0),
        with(&full, IMAGE + 1, 0),
    ] {
        let s = parse(&b);
        assert_eq!(s.container(), Container::Raw);
        assert!(s.notes().contains(&SaveNote::OddFooter));
        assert!(s.slots() == plain.slots());
    }
    // Only a footer, or only its end.
    let footer = desmume_footer(0, 0);
    for from in 0..footer.len() {
        assert_eq!(error(&footer[from..]), {
            if from == footer.len() - 1 {
                SaveError::Empty
            } else {
                SaveError::NotASave
            }
        });
    }
    // An empty save stays one inside its footer.
    assert_eq!(error(&with(&[0xFF; 0x2000], 0x2000, 0)), SaveError::Empty);
}

#[test]
fn other_programs_files_are_named() {
    let mut b = b"NocashGbaBackupMediaSavDataFile\x1A".to_vec();
    b.resize(IMAGE, 0);
    assert_eq!(error(&b), SaveError::NoCash);
    assert!(error(&b).to_string().contains("no$gba"));
    let mut b = b"ARDS000000000001".to_vec();
    b.extend(three().build());
    assert_eq!(error(&b), SaveError::ActionReplay);
    assert!(error(&b).to_string().contains("Action Replay"));
    let mut zip = b"PK\x03\x04".to_vec();
    zip.extend(three().build());
    assert_eq!(error(&zip), SaveError::NotASave);
}

#[test]
fn cut_files() {
    let mut i = Image::default();
    for n in 0..60 {
        i.save(n, &Packed::roads(127 - n as u8).pack());
    }
    let full = i.build();
    // Inside the tables: those that are whole are good.
    for (k, &end) in TABLES.iter().enumerate().skip(1) {
        for len in [end - 1, end, end + 1] {
            let whole = if len >= end { k } else { k - 1 };
            if whole == 0 {
                assert_eq!(error(&full[..len]), SaveError::NotASave);
                continue;
            }
            let s = parse(&full[..len]);
            assert_eq!(s.good_tables(), whole, "{len} bytes");
            assert_eq!(s.is_damaged(), whole < 10);
            if whole < 10 {
                let cut = SlotProblem::ListCutOff { file_len: len };
                assert_eq!(s.list_problem(), Some(cut.clone()));
                assert_eq!(s.track(0), Err(cut));
            } else {
                assert!(tracks(&s).is_empty());
            }
        }
    }
    // Inside the slots: at the end of each record, a byte before it, and at the slot's beginning.
    let mut scratch = vec![0xFF; IMAGE];
    let mut cuts = 0;
    for copy in [1, 2] {
        for n in 0..60usize {
            let start = slot_at(n, copy);
            let bytes = Packed::roads(127 - n as u8).pack();
            let end = write_record(&mut scratch, start, bits_of(&bytes));
            assert!(end <= start + 0x1FC);
            // A missing byte reads as 0xFF: where that is the lost one, the record is still right.
            let less = n + usize::from(full[end - 1] == 0xFF);
            for (len, whole) in [(start, n), (end - 1, less), (end, n + 1)] {
                let s = parse(&full[..len]);
                assert!(!s.is_damaged());
                let first_copies = if copy == 1 { whole } else { 60 };
                assert_eq!(tracks(&s).len(), first_copies, "{len} bytes");
                for slot in s.slots() {
                    let k = usize::from(slot.number);
                    let [a, b] = slot.copies.unwrap();
                    assert_eq!(a == Check::Good, k < first_copies);
                    assert_eq!(b == Check::Good, copy == 2 && k < whole);
                    assert!(a != Check::Bad && b != Check::Bad);
                    if k >= first_copies {
                        assert_eq!(slot.state, SlotState::CutOff { file_len: len });
                        let text = slot.problem_text().unwrap();
                        assert!(text.contains(&len.to_string()) && text.contains("65536"));
                    }
                }
                cuts += 1;
            }
        }
    }
    assert_eq!(cuts, 360);
}

// ---- Slots (3). ----

#[test]
fn the_two_copies() {
    let good = three().build();
    let (first, second) = (slot_at(3, 1) + 40, slot_at(3, 2) + 40);
    let state = |flips: &[usize]| {
        let mut b = good.clone();
        for &f in flips {
            flip(&mut b, f);
        }
        let s = parse(&b);
        // The neighbours are not touched.
        assert!(s.track(2).is_ok() && s.track(59).is_ok());
        s.slots()[3].clone()
    };
    let s = state(&[second]);
    assert_eq!(
        (s.copy_used(), s.copies),
        (Some(1), Some([Check::Good, Check::Bad]))
    );
    assert!(s.track().is_some() && s.notes().is_empty());
    let s = state(&[first]);
    assert_eq!(
        (s.copy_used(), s.copies),
        (Some(2), Some([Check::Bad, Check::Good]))
    );
    assert!(s.track().is_some() && s.problem_text().is_none());
    assert_eq!(
        s.notes(),
        ["read from the second copy, the first is damaged"]
    );
    let s = state(&[first, second]);
    assert_eq!((s.copy_used(), &s.state), (None, &SlotState::Damaged));
    assert!(s.header().is_none() && s.notes().is_empty());
    assert_eq!(s.problem(), Some(SlotProblem::Damaged));
    assert_eq!(s.problem_text().unwrap(), "damaged. The game would drop it");
}

#[test]
fn every_bit_of_a_record_counts() {
    let good = three().build();
    let bytes = Packed::race().pack();
    let start = slot_at(2, 1);
    let end = write_record(&mut good.clone(), start, bits_of(&bytes));
    let track = PackedTrack::decode(&bytes).unwrap();
    let (mut wrong, mut markers) = (0, 0);
    for at in start..end {
        for bit in 0..8 {
            let mut b = good.clone();
            b[at] ^= 1 << bit;
            let s = parse(&b);
            let slot = &s.slots()[2];
            assert!(slot.track() == Some(&track));
            if at % 0x100 < 2 {
                assert_eq!((slot.copy_used(), slot.wrong_markers), (Some(1), 1));
                assert_eq!(slot.notes(), ["1 wrong marker(s), harmless"]);
                markers += 1;
            } else {
                assert_eq!(slot.copy_used(), Some(2), "offset {at:#x} bit {bit}");
                wrong += 1;
            }
        }
    }
    assert_eq!((wrong, markers), ((bytes.len() + 4) * 8, 16));
}

#[test]
fn every_size_in_the_list() {
    let (mut fits, mut wrong, mut impossible) = (0, 0, 0);
    for size in 0..1024usize {
        let mut i = Image::default();
        // A record of just this size with a good check value, whose header says 11 pieces, unless the size fits a
        // count.
        let count = (0..=127u8).find(|&n| packed_len(n) == size);
        let mut bytes = Packed::roads(count.unwrap_or(11)).pack();
        bytes.resize(size.min(500), 0);
        i.save(7, &bytes);
        i.sizes[7] = size as u16;
        let s = parse(&i.build());
        let slot = &s.slots()[7];
        match (&slot.state, size) {
            (SlotState::Free, 0) => {}
            (SlotState::ImpossibleSize { size: n }, 1..=51 | 497..) => {
                assert_eq!((usize::from(*n), slot.copies), (size, None));
                assert!(slot.header().is_none());
                assert!(slot.problem_text().unwrap().starts_with("damaged: "));
                impossible += 1;
            }
            (SlotState::Track(t), 52..=496) => {
                assert_eq!(Some(t.header.piece_count), count);
                fits += 1;
            }
            (SlotState::WrongSize { header, error }, 52..=496) => {
                // Its header is vouched for, and there is no track to draw.
                assert_eq!((count, header.piece_count), (None, 11));
                assert!(matches!(error, CustomError::Size { len, .. } if *len == size));
                assert!(slot.header().is_some() && s.track(7).is_err());
                wrong += 1;
            }
            _ => panic!("size {size}"),
        }
    }
    assert_eq!((fits, wrong, impossible), (128, 445 - 128, 51 + 527));
}

#[test]
fn interrupted_writes() {
    let old = Packed::roads(20).pack();
    let new = Packed::roads(33).pack();
    // Another size, stopped after copy 1: the old track is still there, in copy 2.
    let mut i = Image::default();
    i.save(4, &old);
    i.write_copy(4, 1, &new);
    let s = parse(&i.build());
    assert_eq!(s.slots()[4].copy_used(), Some(2));
    assert_eq!(s.track(4).unwrap().pieces.len(), 20);
    // Stopped after copy 2, before the size is saved: both fail, and the new one is not mentioned.
    i.write_copy(4, 2, &new);
    let s = parse(&i.build());
    assert_eq!(s.slots()[4].state, SlotState::Damaged);
    assert!(s.slots()[4].header().is_none());
    // Finished.
    i.sizes[4] = new.len() as u16;
    assert_eq!(parse(&i.build()).track(4).unwrap().pieces.len(), 33);
    // The same size, stopped after copy 1: both are good and differ. The game takes the first.
    let mut other = Packed::roads(20);
    other.pieces[3][4] = 9;
    let mut i = Image::default();
    i.save(4, &old);
    i.write_copy(4, 1, &other.pack());
    let s = parse(&i.build());
    let slot = &s.slots()[4];
    assert_eq!((slot.copies_differ, slot.copy_used()), (true, Some(1)));
    assert_eq!(slot.track().unwrap().pieces[3].cell[2], 9);
    assert_eq!(slot.notes(), ["the second copy holds something else"]);
}

/// The game repairs a bad copy 1 in the place of the track's number instead of its slot (3.3).
#[test]
fn the_games_misplaced_repair() {
    // Slot 0 free, tracks 0, 1, 2 in slots 1, 2, 3; the first copy of slot 1 is bad, so track 0's data goes to slot 0's
    // place, or track 1's (slot 2) to slot 1's.
    let tracks_ = [30, 31, 31].map(|n| Packed::roads(n).pack());
    let mut i = Image::default();
    for (k, t) in tracks_.iter().enumerate() {
        i.save(k + 1, t);
    }
    // Into a free slot: nothing changes, and the free slot stays free.
    let mut free = i.clone();
    flip(&mut free.bytes, slot_at(1, 1) + 30);
    let before = parse(&free.build());
    free.write_copy(0, 1, &tracks_[0]);
    let after = parse(&free.build());
    assert!(before == after && after.slots()[0].is_free());
    assert_eq!(after.slots()[1].copy_used(), Some(2));
    // Into a used slot with another size: that one is read from its second copy.
    let mut used = i.clone();
    used.write_copy(1, 1, &tracks_[1]);
    let s = parse(&used.build());
    assert_eq!(s.slots()[1].copy_used(), Some(2));
    assert_eq!(s.track(1).unwrap().pieces.len(), 30);
    // With the same size (slot 3's data in slot 2): the wrong track passes, and that is said.
    let mut third = Packed::roads(31);
    third.pieces[0][4] = 1;
    let mut same = i;
    same.save(3, &third.pack());
    same.write_copy(2, 1, &third.pack());
    let s = parse(&same.build());
    assert!(s.slots()[2].copies_differ && !s.slots()[3].copies_differ);
    assert!(s.track(2) == s.track(3));
}

// ---- Byte accounting (L1). ----

/// Every byte is a table, a marker, a track, or nothing the reader looks at (a slot's remainder, a deleted track, unused).
#[test]
fn every_byte_is_accounted_for() {
    let mut i = three();
    // What must not matter, filled with something.
    let mut rng = Rng::new(3);
    for b in &mut i.bytes {
        if *b == 0xFF {
            *b = rng.next_u64() as u8;
        }
    }
    for (slot, p) in [
        (2, Packed::race()),
        (3, Packed::roads(127)),
        (59, Packed::roads(30)),
    ] {
        i.save(slot, &p.pack());
    }
    let good = i.build();
    let base = parse(&good);
    let mut scratch = good.clone();
    let mut records = vec![(0, TABLES[10])];
    for copy in [1, 2] {
        for (slot, p) in [
            (2, Packed::race()),
            (3, Packed::roads(127)),
            (59, Packed::roads(30)),
        ] {
            let start = slot_at(slot, copy);
            let end = write_record(&mut scratch, start, bits_of(&p.pack()));
            records.push((start, end));
        }
    }
    assert!(scratch == good);
    let (mut read, mut markers, mut ignored) = (0, 0, 0);
    for at in 0..IMAGE {
        let used = records.iter().any(|&(a, b)| (a..b).contains(&at));
        // Every byte that is read, and every 47th of the others.
        if !used && !at.is_multiple_of(47) {
            continue;
        }
        let mut b = good.clone();
        b[at] ^= 0xFF;
        let s = parse(&b);
        if !used {
            assert!(s == base, "offset {at:#x} is not used, but matters");
            ignored += 1;
        } else if at % 0x100 < 2 {
            // Told for the tables and the copies that were used, and harmless.
            assert_eq!(s != base, at < slot_at(0, 2), "marker {at:#x}");
            assert_eq!((s.good_tables(), tracks(&s)), (10, tracks(&base)));
            markers += 1;
        } else {
            let checks = |s: &SaveFile| {
                let t: Vec<Check> = s.tables().iter().map(|t| t.check).collect();
                let c: Vec<_> = s.slots().iter().map(|s| s.copies).collect();
                (t, c)
            };
            assert!(checks(&s) != checks(&base), "offset {at:#x} is not read");
            read += 1;
        }
    }
    let used: usize = records.iter().map(|(a, b)| b - a).sum();
    assert_eq!(read + markers, used);
    // The tables' 13 markers, and those of the six records.
    assert!(markers > 26 && ignored > 1200, "{markers} {ignored}");
}

// ---- Hostile files. ----

#[test]
fn hostile_files_never_panic() {
    let mut rng = Rng::new(9);
    for _ in 0..400 {
        let len = rng.below(70_000);
        let b: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        if len > 1 {
            assert_eq!(error(&b), SaveError::NotASave);
        }
    }
    let lib = library();
    let mut full = Image::default();
    for n in 0..60 {
        full.save(n, &Packed::roads((n * 2) as u8).pack());
    }
    let mut seen = [0; 3];
    for round in 0..100usize {
        let mut i = full.clone();
        // Hostile contents behind good check values, and hostile sizes.
        for _ in 0..8 {
            let slot = rng.below(60);
            let mut p = Packed::roads(rng.below(128) as u8).pack();
            for _ in 0..rng.below(6) {
                let at = rng.below(p.len());
                p[at] = rng.next_u64() as u8;
            }
            i.save(slot, &p);
            if rng.below(3) == 0 {
                i.sizes[slot] = rng.below(1024) as u16;
            }
        }
        let mut b = i.build();
        for _ in 0..rng.below(20) {
            let at = rng.below(b.len());
            b[at] = rng.next_u64() as u8;
        }
        if round.is_multiple_of(4) {
            b.truncate(rng.below(IMAGE));
        }
        let Ok(s) = SaveFile::parse(&b) else {
            seen[2] += 1;
            continue;
        };
        for slot in s.slots() {
            let _ = (slot.problem_text(), slot.notes(), slot.copy_used());
            assert_eq!(slot.track().is_none(), slot.problem().is_some());
            let source = CustomSource::Slot(slot.number);
            if let Ok(t) = s.track(slot.number) {
                let loaded = CustomTrack::load_with(
                    &lib,
                    source,
                    t,
                    None,
                    PlaceOptions::default(),
                    &|_| false,
                    &|_| Ok(floor()),
                );
                seen[usize::from(loaded.is_err())] += 1;
            }
        }
    }
    assert!(seen[0] > 1000 && seen[1] > 100, "{seen:?}");
}

// ---- Privacy: the marker test (8). ----

/// Everything the crate says about a file, but for the names it gives out on request, which come second.
fn everything(file: &[u8]) -> (String, String) {
    let mut out = String::new();
    let mut names = String::new();
    let mut say = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    let save = match SaveFile::parse(file) {
        Ok(s) => s,
        Err(e) => {
            say(format!("{e} {e:?}"));
            return (out, names);
        }
    };
    say(format!("{save:?} {save:#?}"));
    say(format!("{:?} {:?}", save.warning(), save.list_problem()));
    for n in save.notes() {
        say(n.to_string());
    }
    let lib = library();
    for n in 0..=60 {
        let t = match save.track(n) {
            Ok(t) => t,
            Err(e) => {
                say(format!("{e} {e:?}"));
                continue;
            }
        };
        say(format!("{t:?} {:?} {:?}", t.problems(), t.notes()));
        let table = t.table("slot", None);
        say(format!("{table:?}"));
        let c = CustomTrack::load_with(
            &lib,
            CustomSource::Slot(n),
            t,
            None,
            PlaceOptions::default(),
            &|_| false,
            &|_| Ok(floor()),
        );
        match c {
            Ok(c) => {
                say(format!("{c:?} {c:#?} {} ", c.track.source.name()));
                for m in &c.missing {
                    say(m.to_string());
                }
            }
            Err(e) => say(format!("{e} {e:?}")),
        }
    }
    for s in save.slots() {
        say(format!("{s:?} {:?} {:?}", s.problem_text(), s.notes()));
        if let Some(h) = s.header() {
            say(format!("{h:?} {:?}", h.date.text()));
            for n in [&h.track_name, &h.author_name] {
                names.push_str(&format!("{} {}\n", n.text(), n.shown()));
            }
        }
    }
    (out, names)
}

/// The search itself: every form of a leak that it must find, for five letters of a word at every bit shift.
#[test]
fn the_search_finds_what_it_must() {
    // Also checks that no two words are alike.
    let search = search_all();
    let mut forms = 0;
    for (k, (place, word)) in HIDDEN.iter().enumerate() {
        for shift in 0..8 {
            for from in [0, 5] {
                // Five letters behind `shift` other bits, among other bytes.
                let mut bits = vec![false; 16 + shift];
                bits.extend(bits_of(&word.as_bytes()[from..from + 5]));
                bits.resize(80, true);
                let b: Vec<u8> = bits
                    .chunks(8)
                    .map(|c| (0..8).map(|i| u8::from(c[i]) << i).sum())
                    .collect();
                // With other bytes between, as an author's name beside a track's.
                let mixed: Vec<u8> = b.iter().flat_map(|&x| [x, 77]).collect();
                let text: String = b.iter().map(|&x| char::from(x)).collect();
                let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
                for leak in [
                    format!("{b:?}"),
                    format!("{b:#?}"),
                    format!("{b:02x?}"),
                    format!("{b:#04X?}"),
                    format!("{mixed:?}"),
                    format!("{mixed:X?}"),
                    hex(&b),
                    format!("0x{}", hex(&mixed)),
                    text.clone(),
                    format!("{text:?}"),
                    format!("\"{}\"", b.escape_ascii()),
                ] {
                    let found = search.find(&format!("some words, {leak} and 1, 2, 3"));
                    assert!(found.contains(&k), "{place}, shift {shift}, form {forms}");
                    forms += 1;
                }
            }
        }
        let lower = search.find(&word.to_lowercase());
        assert!(lower.contains(&k) && lower.len() == 1, "{place}");
        // Three letters are no leak yet, and other words are not this one.
        assert!(search.find(&word[..3]).is_empty());
    }
    assert_eq!(forms, 13 * 8 * 2 * 11);
    // The first profile's bytes read as UTF-8, with signs for what is none. Its name begins 4 bits into a byte. (The
    // hot-seat names cannot come out this way: they lie so that each of their letters becomes such a sign.)
    let image = marked(&Packed::race());
    let lossy = String::from_utf8_lossy(&image[..0x18]);
    for leak in [lossy.to_string(), format!("{lossy:?}")] {
        assert!(search.find(&leak).contains(&0), "the profile as UTF-8");
    }
}

#[test]
fn no_word_gets_out() {
    let good = marked(&Packed::race());
    let mut files = vec![good.clone()];
    // Each table damaged, and all but one.
    for at in &TABLES[..10] {
        let mut b = good.clone();
        flip(&mut b, at + 9);
        files.push(b);
    }
    for keep in 0..10 {
        let mut b = good.clone();
        for t in (0..10).filter(|&t| t != keep) {
            flip(&mut b, TABLES[t] + 9);
        }
        files.push(b);
    }
    // Slots damaged, first or both copies. Slot 6 is already. In slot 4 a bad first copy makes the second one the
    // track, as in the game, so its name may be shown then.
    for slot in [1, 2, 3, 4, 5, 7, 8] {
        let mut b = good.clone();
        flip(&mut b, slot_at(slot, 1) + 60);
        if slot != 4 {
            files.push(b.clone());
        }
        flip(&mut b, slot_at(slot, 2) + 60);
        files.push(b);
    }
    // Cut, longer, another program's.
    for len in [3, 0x50, 0x400, 0xC00, 0xC39, 0xE00, 0x1400, 0x8500, 0x8900] {
        files.push(good[..len].to_vec());
    }
    let mut long = good.clone();
    long.extend(AFTERWARDS.repeat(3).as_bytes());
    files.push(long);
    let mut dsv = good.clone();
    dsv.extend(desmume_footer(IMAGE as u32, 0));
    files.push(dsv);
    let mut odd = good.clone();
    odd.extend(desmume_footer(7, 0));
    files.push(odd);
    let mut other = b"NocashGbaBackupMediaSavDataFile\x1A".to_vec();
    other.extend(&good);
    files.push(other);
    files.push(good[1..].to_vec());

    let search = search_all();
    // The two allowed words come only as names.
    let names_only = BTreeSet::from([HIDDEN.len(), HIDDEN.len() + 1]);
    let place = |k: &usize| HIDDEN.get(*k).map_or("a name", |h| h.0);
    let mut with_names = 0;
    for (k, file) in files.iter().enumerate() {
        let (texts, names) = everything(file);
        assert!(!texts.is_empty());
        let found: Vec<&str> = search.find(&texts).iter().map(place).collect();
        assert!(found.is_empty(), "file {k}: {found:?} in a text");
        let named = search.find(&names);
        let hidden: Vec<&str> = named.difference(&names_only).map(place).collect();
        assert!(hidden.is_empty(), "file {k}: {hidden:?} as a name");
        with_names += usize::from(named == names_only);
    }
    assert_eq!(files.len(), 48);
    // Not in the 10 files with a damaged list, the 6 cut before slot 1, and the 2 that are no save.
    assert_eq!(with_names, 30);
}
