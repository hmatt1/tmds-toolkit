//! L2 for M8: tmds-core's `save` against save chips written by the game's own code, host-built from the decompilation
//! (`tmds_oracle::saves`): what the game's loader accepts, repairs and drops against what tmds-core reports, slot by slot.
//!
//! The tracks on the chips are packed by the game too (`common/packed.rs`). What is compared, and what is not run, is listed in
//! `docs/oracle.md`, "M8".
//!
//! **Privacy:** saves hold personal data. These have invented names and random profiles; still no assertion here prints a byte or a
//! name, only places, numbers and verdicts.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR`, and where it needs the ROM without `TMDS_ROM`.

mod common;
#[path = "common/packed.rs"]
mod packed;

use std::collections::{BTreeMap, BTreeSet};

use packed::{Rng, built, differences, game_packed};
use tmds_core::custom::{MAX_PACKED_LEN, MIN_PACKED_LEN, PackedTrack, packed_len};
use tmds_core::save::{Check, SaveError, SaveFile, SaveNote, SlotState};
use tmds_oracle::OracleError;
use tmds_oracle::saves::{CHIP_SIZE, GameCopy, SaveGame, TRACK_BUFFER};

/// Where the two copies of slot 0 are, and how far slots are apart: only to damage them.
const COPIES: [usize; 2] = [0xD00, 0x8500];
const SLOT: usize = 0x1FC;

fn open() -> SaveGame {
    SaveGame::open().unwrap_or_else(|e| panic!("session: {e}"))
}

/// A chip as the game first finds it, with random profiles and invented names, saved once.
fn new_save(g: &mut SaveGame, r: &mut Rng) {
    g.chip(&[0xFF; CHIP_SIZE]).unwrap();
    let load = g.load().unwrap();
    assert!(load.reset, "an empty chip is reset");
    g.fill(&r.bytes(CHIP_SIZE)).unwrap();
    for profile in 0..3 {
        g.names(profile, "INVENTED", "MADEUP").unwrap();
    }
    assert_eq!(g.save(false).unwrap(), 0);
}

fn chip(g: &SaveGame) -> Vec<u8> {
    g.read_chip().0
}

fn flip(chip: &mut [u8], at: usize, bit: usize) {
    chip[at] ^= 1 << bit;
}

/// What a comparison met.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Seen {
    chips: usize,
    /// Chips the game resets, and those of them without one good table.
    reset: usize,
    not_a_save: usize,
    good_tables: usize,
    wrong_markers: usize,
    tracks: usize,
    /// Tracks read from their second copy; tracks the game drops, because neither copy is good.
    second: usize,
    dropped: usize,
    /// Slots with two good copies that differ.
    differ: usize,
    /// Repairs the game writes to another slot than the track's (save.md §3.3), and good tracks lost by that: the repair went over
    /// their first copy, and their second was bad.
    misplaced: usize,
    lost: usize,
}

/// The game with `for_game` on its chip against tmds-core with `for_core` (the same bytes, but in tests of the tests). First every
/// table and every copy on its own, then the game's start: what it resets, repairs, drops and lists, and the bytes of every track it
/// gives a race. The game is left running on the chip. An error names the first difference, without contents.
fn compare(g: &mut SaveGame, for_game: &[u8], for_core: &[u8]) -> Result<Seen, String> {
    macro_rules! same {
        ($core:expr, $game:expr, $($what:tt)+) => {
            let (core, game) = (&$core, &$game);
            if core != game {
                return Err(format!("{}: tmds-core {core:?}, the game {game:?}", format!($($what)+)));
            }
        };
    }
    let mut n = Seen {
        chips: 1,
        ..Seen::default()
    };
    g.chip(for_game).unwrap();
    let probe = g.probe().unwrap();
    let core = SaveFile::parse(for_core);
    let good = probe.tables.iter().filter(|t| t.good).count();
    n.good_tables = good;
    match &core {
        Err(SaveError::NotASave | SaveError::Empty) => {
            same!(0, good, "good tables");
            n.not_a_save = 1;
        }
        Err(e) => return Err(format!("tmds-core: {e}")),
        Ok(save) => {
            for (i, (a, b)) in save.tables().iter().zip(&probe.tables).enumerate() {
                same!((a.offset, a.len), (b.offset, b.size), "table {i}: place");
                same!(a.check == Check::Good, b.good, "table {i}: check value");
                let wrong = b.markers - b.good_markers;
                same!(a.wrong_markers, wrong, "table {i}: wrong markers");
                n.wrong_markers += wrong as usize;
            }
            same!(
                save.list_problem().is_none(),
                probe.slots.is_some(),
                "a list of tracks"
            );
            for (s, b) in save.slots().iter().zip(probe.slots.iter().flatten()) {
                let i = s.number;
                same!(s.is_free(), b.is_none(), "slot {i}: free");
                let Some(b) = b else { continue };
                if let SlotState::ImpossibleSize { size } = s.state {
                    same!(usize::from(size), b.size, "slot {i}: size");
                    continue;
                }
                let checks = s.copies.map(|c| c.map(|c| c == Check::Good));
                let copies = b.copies.map(|c| c == GameCopy::Good);
                same!(checks, Some(copies), "slot {i}: copies");
                let differ = copies == [true; 2] && !b.same;
                same!(s.copies_differ, differ, "slot {i}: copies that differ");
                n.differ += usize::from(differ);
                // Those of the copy that is read.
                if let Some(used) = copies.iter().position(|good| *good) {
                    same!(
                        s.wrong_markers,
                        b.wrong_markers[used],
                        "slot {i}: wrong markers"
                    );
                }
            }
        }
    }

    // The game's start.
    let load = g.load().unwrap();
    let resets = core.as_ref().map_or(true, SaveFile::is_damaged);
    same!(resets, load.reset, "the game resets the save");
    let list = g.list().unwrap();
    if load.reset {
        same!(0, list.count, "tracks after a reset");
        n.reset = 1;
        return Ok(n);
    }
    let save = core.map_err(|e| e.to_string())?;
    let slots = probe.slots.expect("the list is good");
    let mut kept = Vec::new();
    let mut overwritten = BTreeSet::new();
    for (s, b) in save.slots().iter().zip(&slots) {
        let i = usize::from(s.number);
        let Some(b) = b else { continue };
        if !b.copies.contains(&GameCopy::Good) {
            // "damaged. The game would drop it"
            let damaged = matches!(
                s.state,
                SlotState::Damaged | SlotState::ImpossibleSize { .. }
            );
            same!(damaged, true, "slot {i}: neither copy is good");
            n.dropped += 1;
            continue;
        }
        if b.copies[0] != GameCopy::Good {
            n.second += 1;
            same!(s.copy_used().unwrap_or(2), 2, "slot {i}: copy");
            // The repair goes to the place of the track's number.
            if kept.len() != i {
                overwritten.insert(kept.len());
                n.misplaced += 1;
            }
        }
        kept.push(i);
    }
    let used = (0..60).filter(|i| list.sizes[*i] != 0);
    same!(kept, used.collect::<Vec<_>>(), "the slots in use");
    let after = SaveFile::parse(&chip(g)).map_err(|e| format!("after the start: {e}"))?;
    for (k, slot) in kept.iter().enumerate() {
        // A lost track is freed when it is asked for, and the later numbers go down.
        let t = g.track(k - n.lost).unwrap();
        same!(*slot, t.slot, "track {k}: slot");
        let s = &save.slots()[*slot];
        if !t.good {
            // The repair of another track went over the only good copy of this one.
            same!(overwritten.contains(slot), true, "slot {slot}: lost");
            let only_the_first = Some([Check::Good, Check::Bad]);
            same!(s.copies, only_the_first, "slot {slot}: copies before");
            let damaged = after.slots()[*slot].state == SlotState::Damaged;
            same!(damaged, true, "slot {slot}: damaged after the start");
            n.lost += 1;
            continue;
        }
        let Ok(there) = PackedTrack::decode(&t.data) else {
            // A size no track has, or not this track's: the game does not look.
            same!(s.track().is_none(), true, "slot {slot}: a wrong size");
            continue;
        };
        // The header in the game's list was read before any later repair.
        let header = s.header().ok_or(format!("slot {slot}: no header"))?;
        same!(
            Vec::<&str>::new(),
            differences(header, &t.info, false),
            "slot {slot}: header"
        );
        if !overwritten.contains(slot) && s.track() != Some(&there) {
            return Err(format!("slot {slot}: another track"));
        }
        // What a race gets is what tmds-core reads now, whatever the game wrote where.
        if after.track(*slot as u8).ok() != Some(&there) {
            return Err(format!("slot {slot}: another track after the start"));
        }
        n.tracks += 1;
    }
    Ok(n)
}

impl Seen {
    fn add(&mut self, o: Seen) {
        self.chips += o.chips;
        self.reset += o.reset;
        self.not_a_save += o.not_a_save;
        self.good_tables += o.good_tables;
        self.wrong_markers += o.wrong_markers;
        self.tracks += o.tracks;
        self.second += o.second;
        self.dropped += o.dropped;
        self.differ += o.differ;
        self.misplaced += o.misplaced;
        self.lost += o.lost;
    }

    /// Compares and counts one chip.
    fn chip(&mut self, g: &mut SaveGame, what: &str, bytes: &[u8]) {
        let n = compare(g, bytes, bytes).unwrap_or_else(|e| panic!("{what}: {e}"));
        self.add(n);
    }
}

/// The bytes a record of this many payload bytes takes at an offset: its markers and check value too.
fn record(at: usize, payload: usize) -> std::ops::Range<usize> {
    let mut end = at;
    for _ in 0..payload + 4 {
        end += if end.is_multiple_of(0x100) { 3 } else { 1 };
    }
    at..end
}

/// Whole chips: 0 to 60 tracks, among them the ROM's 123 tables and every number of pieces. tmds-core finds the tables and tracks where
/// the game put them, and every byte the game wrote is one of theirs.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn chips_the_game_wrote_are_read_the_same() {
    built();
    let pool = game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0001);
    let mut seen = Seen::default();
    let mut next = 0;
    let mut sizes = BTreeSet::new();
    for count in [0, 1, 2, 7, 30, 59, 60, 60, 60] {
        new_save(&mut g, &mut r);
        let mut wanted = Vec::new();
        for k in 0..count {
            let track = &pool[next % pool.len()];
            next += 1;
            assert_eq!(g.store(k, track).unwrap(), k, "the first free slot");
            assert_eq!(g.save(true).unwrap(), 0);
            sizes.insert(track.len());
            wanted.push(track);
        }
        let (bytes, touched) = g.read_chip();
        seen.chip(&mut g, &format!("{count} tracks"), &bytes);

        let save = SaveFile::parse(&bytes).expect("a save");
        assert_eq!((save.good_tables(), save.warning()), (10, None));
        assert_eq!(save.notes(), []);
        assert_eq!(save.used_slots().count(), count);
        let mut theirs = vec![false; CHIP_SIZE];
        for t in save.tables() {
            theirs[t.offset..t.offset + t.len].fill(true);
        }
        for (k, track) in wanted.iter().enumerate() {
            let slot = &save.slots()[k];
            assert!(slot.notes().is_empty() && !slot.copies_differ);
            assert_eq!(slot.copies, Some([Check::Good; 2]), "slot {k}");
            let packed = PackedTrack::decode(track).expect("a track");
            assert!(slot.track() == Some(&packed), "slot {k}: another track");
            for copy in COPIES {
                theirs[record(copy + k * SLOT, track.len())].fill(true);
            }
        }
        let other = (0..CHIP_SIZE).filter(|i| theirs[*i] != touched[*i]).count();
        assert_eq!(other, 0, "{count} tracks: bytes of nobody, or not written");
        assert!((0..CHIP_SIZE).all(|i| touched[i] || bytes[i] == 0xFF));
    }
    assert!(next >= pool.len(), "every track of the pool: {next}");
    // Every number of pieces has a size of its own.
    assert_eq!(sizes.len(), 128);
    assert_eq!(
        seen,
        Seen {
            chips: 9,
            good_tables: 90,
            tracks: 279,
            ..Seen::default()
        }
    );
}

/// Tracks saved, overwritten by others of other sizes, and deleted, in any order: slot numbers, gaps, and what older tracks leave.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn deleted_and_overwritten_tracks() {
    built();
    let pool = game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0002);
    let mut seen = Seen::default();
    // New, overwritten with the same size and with another, deleted; the most slots in use, and chips with a free slot before a used one.
    let (mut new, mut same, mut other, mut deleted) = (0, 0, 0, 0);
    let (mut most, mut gaps) = (0, 0);
    for _ in 0..3 {
        new_save(&mut g, &mut r);
        // By slot: which track of the pool.
        let mut model: BTreeMap<usize, usize> = BTreeMap::new();
        for step in 0..300 {
            // First mostly new ones, then mostly fewer.
            let grow = if step < 150 { 6 } else { 2 };
            let track = r.below(pool.len());
            if model.len() < 60 && (model.is_empty() || r.below(8) < grow) {
                let free = (0..60).find(|s| !model.contains_key(s)).unwrap();
                assert_eq!(g.store(model.len(), &pool[track]).unwrap(), free);
                model.insert(free, track);
                assert_eq!(g.save(true).unwrap(), 0);
                new += 1;
            } else {
                let n = r.below(model.len());
                let slot = *model.keys().nth(n).unwrap();
                if r.below(2) == 0 {
                    g.delete(n).unwrap();
                    model.remove(&slot);
                    assert_eq!(g.save(false).unwrap(), 0);
                    deleted += 1;
                } else {
                    assert_eq!(g.store(n, &pool[track]).unwrap(), slot);
                    let old = model.insert(slot, track).unwrap();
                    assert_eq!(g.save(true).unwrap(), 0);
                    let kept = pool[old].len() == pool[track].len();
                    same += usize::from(kept);
                    other += usize::from(!kept);
                }
            }
            let bytes = chip(&g);
            seen.chip(&mut g, &format!("step {step}"), &bytes);
            let save = SaveFile::parse(&bytes).expect("a save");
            for s in save.slots() {
                let want = model
                    .get(&usize::from(s.number))
                    .map(|t| PackedTrack::decode(&pool[*t]).expect("a track"));
                assert!(
                    s.track() == want.as_ref(),
                    "slot {}: another track",
                    s.number
                );
            }
            most = most.max(model.len());
            gaps += usize::from(model.keys().enumerate().any(|(n, s)| n != *s));
        }
    }
    assert_eq!((new, same, other, deleted), (367, 3, 261, 269));
    assert_eq!((most, gaps), (60, 560));
    let expected = Seen {
        chips: 900,
        good_tables: 9000,
        tracks: 38_986,
        ..Seen::default()
    };
    assert_eq!(seen, expected);
}

/// What a slot holds after a saving that was interrupted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum After {
    /// The game resets the whole save.
    Reset,
    /// The track is gone.
    Dropped,
    Free,
    Old,
    New,
    /// The new track, though the size of the old one is still in the list: both have the same size.
    NewBeforeTheList,
}

/// The power fails after every single byte of a saving: a new track, others over it (larger, smaller, of the same size), a deletion, and
/// the first saving of all tables.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn savings_interrupted_after_every_byte() {
    built();
    let pool = game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0003);
    let of_size = |pieces: u8, not: Option<usize>| {
        (0..pool.len())
            .find(|i| pool[*i].len() == packed_len(pieces) && Some(*i) != not)
            .expect("a track of this size")
    };
    // Two of the same size: the ROM's tables have some, and every number of pieces is there once more.
    let (small, middle, large) = (of_size(5, None), of_size(60, None), of_size(120, None));
    let twin = of_size(60, Some(middle));
    new_save(&mut g, &mut r);
    for (n, t) in [small, middle, large, middle].iter().enumerate() {
        g.store(n, &pool[*t]).unwrap();
        g.save(true).unwrap();
    }
    // A free slot 1, so that track number 1 is in slot 2, and number 2 in slot 3.
    g.delete(1).unwrap();
    g.save(false).unwrap();
    let base = chip(&g);

    #[derive(Clone, Copy)]
    enum Act {
        Store(usize, usize),
        Delete(usize),
        /// Track number 2 again, with all other tables to be written as well.
        Everything(usize),
    }
    let cases = [
        // What, the slot it is about, and the act.
        ("a new track", 1, Act::Store(3, large)),
        ("a larger one", 3, Act::Store(2, large)),
        ("a smaller one", 3, Act::Store(2, small)),
        ("the same size", 3, Act::Store(2, twin)),
        ("deleted", 3, Act::Delete(2)),
        ("all tables", 3, Act::Everything(small)),
    ];
    let mut seen = Seen::default();
    let mut all = Vec::new();
    let profiles = r.bytes(CHIP_SIZE);
    for (what, slot, act) in cases {
        let run = |g: &mut SaveGame, left: Option<u32>| {
            g.chip(&base).unwrap();
            g.load().unwrap();
            let track = match act {
                Act::Store(n, t) => {
                    g.store(n, &pool[t]).unwrap();
                    true
                }
                Act::Delete(n) => {
                    g.delete(n).unwrap();
                    false
                }
                Act::Everything(t) => {
                    g.fill(&profiles).unwrap();
                    g.store(2, &pool[t]).unwrap();
                    true
                }
            };
            g.power(left);
            assert_eq!(g.save(track).unwrap(), 0);
            g.power(None)
        };
        let total = run(&mut g, None);
        let old = PackedTrack::decode(&pool[middle]).unwrap();
        let new = match act {
            Act::Store(_, t) | Act::Everything(t) => PackedTrack::decode(&pool[t]).ok(),
            Act::Delete(_) => None,
        };
        let new_size = |s: &SaveFile| s.slots()[slot].track() == new.as_ref();
        let mut outcomes: Vec<(After, usize)> = Vec::new();
        for left in 0..=total {
            run(&mut g, Some(left as u32));
            let bytes = chip(&g);
            seen.chip(&mut g, &format!("{what}, {left} of {total} bytes"), &bytes);
            let save = SaveFile::parse(&bytes).expect("some table is good");
            let after = if save.is_damaged() {
                After::Reset
            } else {
                match &save.slots()[slot].state {
                    SlotState::Free => After::Free,
                    SlotState::Damaged => After::Dropped,
                    SlotState::Track(t) if **t == old => After::Old,
                    SlotState::Track(_) if new_size(&save) => {
                        // The list is written last.
                        if left < total && new.as_ref().map(|t| t.pieces.len()) == Some(60) {
                            After::NewBeforeTheList
                        } else {
                            After::New
                        }
                    }
                    other => panic!("{what}: {}", state_name(other)),
                }
            };
            match outcomes.last_mut() {
                Some((o, n)) if *o == after => *n += 1,
                _ => outcomes.push((after, 1)),
            }
            // The other tracks are never touched.
            if after != After::Reset {
                for (s, t) in [(0, small), (2, large)] {
                    let t = PackedTrack::decode(&pool[t]).unwrap();
                    assert!(save.slots()[s].track() == Some(&t), "{what}: slot {s}");
                }
            }
        }
        all.push((what, outcomes));
    }
    use After::{Dropped, Free, New, NewBeforeTheList, Old, Reset};
    // While a table is written, its check value is wrong, and the game resets everything. Between two tables only the track is lost.
    let profile = [
        (Reset, 104),
        (Dropped, 1),
        (Reset, 40),
        (Dropped, 1),
        (Reset, 867),
    ];
    let other_profile = [
        (Dropped, 1),
        (Reset, 106),
        (Dropped, 1),
        (Reset, 40),
        (Dropped, 1),
        (Reset, 867),
    ];
    let everything = [
        &[(Old, 76), (Dropped, 77)][..],
        &profile,
        &other_profile,
        &other_profile,
        &[(Dropped, 4), (Reset, 77), (New, 1)],
    ];
    let expected = [
        ("a new track", vec![(Free, 962), (Reset, 79), (New, 1)]),
        (
            "a larger one",
            vec![(Old, 481), (Dropped, 483), (Reset, 77), (New, 1)],
        ),
        (
            "a smaller one",
            vec![(Old, 76), (Dropped, 78), (Reset, 77), (New, 1)],
        ),
        (
            "the same size",
            vec![(Old, 268), (NewBeforeTheList, 349), (New, 1)],
        ),
        ("deleted", vec![(Old, 4), (Reset, 77), (Free, 1)]),
        ("all tables", everything.concat()),
    ];
    assert_eq!(all, expected);
    let expected = Seen {
        chips: 6296,
        reset: 3424,
        good_tables: 59_536,
        tracks: 7966,
        second: 897,
        dropped: 650,
        differ: 1,
        misplaced: 897,
        ..Seen::default()
    };
    assert_eq!(seen, expected);
}

fn state_name(s: &SlotState) -> &'static str {
    match s {
        SlotState::Free => "free",
        SlotState::Track(_) => "another track",
        SlotState::WrongSize { .. } => "a wrong size",
        SlotState::ImpossibleSize { .. } => "an impossible size",
        SlotState::Damaged => "damaged",
        SlotState::CutOff { .. } => "cut off",
    }
}

/// A chip with 20 tracks, three of them deleted again, so that slots and numbers differ from slot 4 on.
fn with_gaps(g: &mut SaveGame, r: &mut Rng) -> Vec<u8> {
    let pool = game_packed();
    new_save(g, r);
    for n in 0..20 {
        g.store(n, &pool[r.below(pool.len())]).unwrap();
        g.save(true).unwrap();
    }
    for n in [4, 9, 12] {
        g.delete(n).unwrap();
        g.save(false).unwrap();
    }
    chip(g)
}

/// Any one bit wrong, several, whole stretches of 0xFF, and the markers.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn damaged_chips_get_the_same_verdict() {
    built();
    game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0004);
    let base = with_gaps(&mut g, &mut r);
    let mut single = Seen::default();
    // One bit each of every 16th byte of the tables, every 24th of the slots, and of a few places in the whole chip.
    let end = 20 * SLOT;
    let places = (0..0xC40)
        .step_by(16)
        .chain((0xD00..0xD00 + end).step_by(24));
    let places = places.chain((0x8500..0x8500 + end).step_by(24));
    for at in places.chain((0..CHIP_SIZE).step_by(0x181)) {
        let mut c = base.clone();
        flip(&mut c, at, r.below(8));
        single.chip(&mut g, &format!("a bit of byte {at:#x}"), &c);
    }
    assert_eq!(
        single,
        Seen {
            chips: 1215,
            reset: 191,
            good_tables: 11_959,
            wrong_markers: 14,
            tracks: 17_408,
            second: 222,
            misplaced: 147,
            ..Seen::default()
        }
    );

    let mut many = Seen::default();
    for k in 0..400 {
        let mut c = base.clone();
        for _ in 0..r.below(12) + 1 {
            // Mostly the tracks, so that not every chip is reset.
            let at = if k % 8 == 0 {
                r.below(0xD00)
            } else {
                COPIES[r.below(2)] + r.below(end)
            };
            let len = if r.below(3) == 0 { r.below(300) } else { 1 };
            for x in c.iter_mut().skip(at).take(len) {
                *x = if len > 1 { 0xFF } else { *x ^ 1 << r.below(8) };
            }
        }
        many.chip(&mut g, &format!("damage {k}"), &c);
    }
    assert_eq!(
        many,
        Seen {
            chips: 400,
            reset: 50,
            good_tables: 3806,
            wrong_markers: 59,
            tracks: 5840,
            second: 545,
            dropped: 81,
            misplaced: 392,
            lost: 29,
            ..Seen::default()
        }
    );

    // Chips without a save: one repeated byte, and random ones.
    let mut nothing = Seen::default();
    for byte in 0..=255 {
        nothing.chip(&mut g, "one byte", &[byte; CHIP_SIZE]);
    }
    for _ in 0..50 {
        nothing.chip(&mut g, "random bytes", &r.bytes(CHIP_SIZE));
    }
    assert_eq!((nothing.not_a_save, nothing.reset), (306, 306));

    // Markers do not matter as long as the check values are right.
    let mut c = base.clone();
    for at in (0..CHIP_SIZE).step_by(0x100) {
        c[at] ^= 0xFF;
    }
    let mut markers = Seen::default();
    markers.chip(&mut g, "no marker", &c);
    assert_eq!(
        (markers.reset, markers.wrong_markers, markers.tracks),
        (0, 13, 17)
    );
    let save = SaveFile::parse(&c).unwrap();
    assert_eq!(save.notes(), [SaveNote::WrongMarkers(13)]);
    // Without them, and with a wrong bit, the game takes the chip for a new one and says nothing.
    flip(&mut c, 0x20, 0);
    markers.chip(&mut g, "no marker, a wrong bit", &c);
    g.chip(&c).unwrap();
    assert_eq!(g.load().unwrap().result, 0);
    let mut c = base.clone();
    flip(&mut c, 0x20, 0);
    g.chip(&c).unwrap();
    assert_eq!(g.load().unwrap().result, 3);
}

/// The game's repair of a first copy goes to the place of the track's number, not of its slot (save.md §3.3): with that slot free, in use
/// with another size, and in use with the same size.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_misplaced_repair() {
    built();
    let pool = game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0005);
    let of_size = |pieces: u8, not: usize| {
        let mut all = (0..pool.len()).filter(|i| pool[*i].len() == packed_len(pieces) && *i != not);
        all.next().expect("a track of this size")
    };
    let a = of_size(60, usize::MAX);
    let (twin, small) = (of_size(60, a), of_size(5, a));
    let decode = |t: usize| PackedTrack::decode(&pool[t]).unwrap();
    // Slots 0 to 3; what is in slot 1 and which slot is freed.
    for (what, tracks, freed) in [
        ("free", [small, small, a], 1),
        ("another size", [twin, small, a], 0),
        ("the same size", [small, twin, a], 0),
    ] {
        new_save(&mut g, &mut r);
        for (n, t) in tracks.iter().enumerate() {
            g.store(n, &pool[*t]).unwrap();
            g.save(true).unwrap();
        }
        // Then `a`, in slot 2, is track number 1.
        g.delete(freed).unwrap();
        g.save(false).unwrap();
        let mut c = chip(&g);
        flip(&mut c, COPIES[0] + 2 * SLOT + 60, 3);
        let mut seen = Seen::default();
        seen.chip(&mut g, what, &c);
        assert_eq!((seen.second, seen.misplaced, seen.dropped), (1, 1, 0));
        // What a tool finds on the chip after the game's start.
        let after = chip(&g);
        let save = SaveFile::parse(&after).unwrap();
        let slot = |s: usize| &save.slots()[s];
        assert_eq!(slot(2).copies, Some([Check::Bad, Check::Good]), "{what}");
        assert!(slot(2).track() == Some(&decode(a)));
        match what {
            "free" => assert!(slot(1).is_free()),
            "another size" => {
                assert_eq!(slot(1).copies, Some([Check::Bad, Check::Good]));
                assert!(slot(1).track() == Some(&decode(small)));
            }
            _ => {
                // The wrong track passes; the right one is only in the second copy, which tmds-core says.
                assert!(slot(1).copies_differ && slot(1).track() == Some(&decode(a)));
            }
        }
        // And at the next start.
        seen.chip(&mut g, what, &after);
    }
}

/// The power fails after every byte of a repair, which the game makes at its start: in the right place, in a free slot's, over another
/// track, and over the only good copy of another track.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn repairs_interrupted_after_every_byte() {
    built();
    let pool = game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0009);
    let of_size = |pieces: u8| {
        (0..pool.len())
            .find(|i| pool[*i].len() == packed_len(pieces))
            .expect("a track of this size")
    };
    let (small, a) = (of_size(5), of_size(60));
    let decode = |t: usize| PackedTrack::decode(&pool[t]).unwrap();
    let mut all = Vec::new();
    let mut seen = Seen::default();
    // Which slot is freed, and whether the second copy of slot 1 is bad.
    for (what, freed, only_copy) in [
        ("the right place", None, false),
        ("a free slot", Some(1), false),
        ("over another track", Some(0), false),
        ("over an only copy", Some(0), true),
    ] {
        new_save(&mut g, &mut r);
        for (n, t) in [small, small, a].iter().enumerate() {
            g.store(n, &pool[*t]).unwrap();
            g.save(true).unwrap();
        }
        if let Some(n) = freed {
            g.delete(n).unwrap();
            g.save(false).unwrap();
        }
        let mut c = chip(&g);
        flip(&mut c, COPIES[0] + 2 * SLOT + 60, 3);
        if only_copy {
            flip(&mut c, COPIES[1] + SLOT + 60, 3);
        }
        let start = |g: &mut SaveGame, left: Option<u32>| {
            g.chip(&c).unwrap();
            g.power(left);
            assert!(!g.load().unwrap().reset);
            g.power(None)
        };
        let total = start(&mut g, None);
        // The copies of slot 1 and of slot 2, and whether slot 1 still has its track.
        let mut outcomes: Vec<(_, usize)> = Vec::new();
        for left in 0..=total {
            start(&mut g, Some(left as u32));
            let bytes = chip(&g);
            seen.chip(&mut g, &format!("{what}, {left} of {total} bytes"), &bytes);
            let save = SaveFile::parse(&bytes).unwrap();
            assert!(!save.is_damaged(), "a repair writes no table");
            let slot = |s: usize| &save.slots()[s];
            assert!(
                slot(2).track() == Some(&decode(a)),
                "{what}: the track to repair"
            );
            let good = |s: usize| slot(s).copies.map(|c| c.map(|c| c == Check::Good));
            let there = slot(1).track() == Some(&decode(small));
            let after = (good(1), good(2), there);
            match outcomes.last_mut() {
                Some((o, n)) if *o == after => *n += 1,
                _ => outcomes.push((after, 1)),
            }
        }
        all.push((what, outcomes));
    }
    // Good and bad copies of slot 1 and slot 2, and whether slot 1 has its track.
    let (both, second, first) = (Some([true; 2]), Some([false, true]), Some([true, false]));
    let neither = Some([false; 2]);
    let expected = [
        // Good as soon as the one bad byte, the 61st, is written.
        (
            "the right place",
            vec![((both, second, true), 61), ((both, both, true), 210)],
        ),
        ("a free slot", vec![((None, second, false), 271)]),
        // From the first byte on as after a whole repair: its second copy saves the other track, if that is good.
        (
            "over another track",
            vec![((both, second, true), 1), ((second, second, true), 270)],
        ),
        (
            "over an only copy",
            vec![((first, second, true), 1), ((neither, second, false), 270)],
        ),
    ];
    assert_eq!(all, expected);
    let expected = Seen {
        chips: 1084,
        good_tables: 10_840,
        tracks: 2168,
        second: 1144,
        dropped: 270,
        misplaced: 1083,
        lost: 1,
        ..Seen::default()
    };
    assert_eq!(seen, expected);
}

/// **A known difference:** the game reads a track of any size the list gives, up to its buffer; tmds-core only of the sizes a track can
/// have, and says so (save.md §3.2). The game never writes others.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn sizes_no_track_has() {
    built();
    let mut g = open();
    let mut r = Rng(0x5A5E_0006);
    let (mut impossible, mut wrong, mut right) = (0, 0, 0);
    // More than 500 bytes would run into the next slot.
    for size in 1..=500 {
        if size % 60 == 1 {
            new_save(&mut g, &mut r);
        }
        let n = (size - 1) % 60;
        // The count of pieces of a real track where there is one of this size.
        let mut track = r.bytes(size);
        let pieces = (0..=127).find(|c| packed_len(*c) == size);
        if let (Some(c), Some(last)) = (pieces, track.get_mut(50..52)) {
            // Bits 402 to 408.
            last[0] = last[0] & 0b11 | c << 2;
            last[1] = last[1] & !1 | c >> 6;
        }
        assert_eq!(g.store(n, &track).unwrap(), n);
        assert_eq!(g.save(true).unwrap(), 0);
        if n != 59 && size != 500 {
            continue;
        }
        let bytes = chip(&g);
        let mut seen = Seen::default();
        seen.chip(&mut g, &format!("sizes to {size}"), &bytes);
        assert_eq!((seen.reset, seen.dropped), (0, 0));
        assert_eq!(g.list().unwrap().count, n + 1, "the game keeps them all");
        for s in SaveFile::parse(&bytes).unwrap().used_slots() {
            let len = g.list().unwrap().sizes[usize::from(s.number)];
            match &s.state {
                SlotState::ImpossibleSize { .. } => {
                    assert!(!(MIN_PACKED_LEN..=MAX_PACKED_LEN).contains(&len));
                    impossible += 1;
                }
                SlotState::WrongSize { .. } => wrong += 1,
                SlotState::Track(t) => {
                    assert_eq!(packed_len(t.header.piece_count), len);
                    right += 1;
                }
                other => panic!("size {len}: {}", state_name(other)),
            }
        }
    }
    assert_eq!((impossible, wrong, right), (55, 317, 128));
}

/// The check value's register against the game's: the values tmds-core's own unit test works out by hand, and the rule as save.md §2.2
/// states it, written out here, on random records over markers.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn the_check_value() {
    built();
    let mut g = open();
    let zeros = vec![0; CHIP_SIZE];
    for (bits, want) in [
        (0, 1),
        (30, 0x4000_0000),
        (31, 0x84C1_1DB7),
        (32, 0x0982_3B6E),
    ] {
        assert_eq!(g.register(&zeros, 1, bits).unwrap(), want, "{bits} zeros");
    }
    assert_eq!(g.register(&vec![0xFF; CHIP_SIZE], 1, 3).unwrap(), 0xF);

    let mut r = Rng(0x5A5E_0007);
    let mut skipped = 0;
    for _ in 0..500 {
        let bytes = r.bytes(CHIP_SIZE);
        let (start, bits) = (r.below(0x7000), r.below(6000));
        let (mut register, mut at) = (1u32, start);
        for i in 0..bits {
            if i % 8 == 0 {
                at += usize::from(i > 0);
                if at.is_multiple_of(0x100) {
                    at += 2;
                    skipped += 1;
                }
            }
            register = register << 1 | u32::from(bytes[at] >> (i % 8) & 1);
            if register >> 31 == 1 {
                register ^= 0x04C1_1DB7;
            }
        }
        let game = g.register(&bytes, start, bits).unwrap();
        assert!(game == register, "{bits} bits at {start:#x}");
    }
    assert_eq!(skipped, 705);
}

/// The comparison notices a chip in which one bit is different: tmds-core gets another chip than the game.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn wrong_chips_are_noticed() {
    built();
    game_packed();
    let mut g = open();
    let mut r = Rng(0x5A5E_0008);
    let base = with_gaps(&mut g, &mut r);
    compare(&mut g, &base, &base).unwrap_or_else(|e| panic!("{e}"));
    let save = SaveFile::parse(&base).unwrap();
    let len = packed_len(save.slots()[7].header().unwrap().piece_count);
    let (mut noticed, mut kinds) = (0, BTreeSet::new());
    let mut unnoticed = Vec::new();
    // Every table, and both copies of one track.
    let tables = (0..0xC39).step_by(97);
    let copies = COPIES.map(|c| record(c + 7 * SLOT, len));
    let tried: Vec<usize> = tables.chain(copies.into_iter().flatten()).collect();
    for at in &tried {
        let mut c = base.clone();
        flip(&mut c, *at, r.below(8));
        if let Err(why) = compare(&mut g, &base, &c) {
            noticed += 1;
            let what = why.split(": ").nth(1).unwrap_or(&why).to_owned();
            kinds.insert(what);
        } else {
            unnoticed.push(*at);
        }
    }
    assert_eq!((tried.len(), noticed), (415, 413), "{kinds:?}");
    // The marker inside the second copy, when the first is good: neither side tells.
    assert_eq!(unnoticed, [0x9300, 0x9301]);
}

/// Inputs the game cannot take never reach it.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn what_the_game_cannot_take_is_refused() {
    built();
    fn refused<T>(r: Result<T, OracleError>, what: &str) {
        match r {
            Err(OracleError::SavesRejected(why)) => assert!(why.contains(what), "{what}: {why}"),
            Err(e) => panic!("{what}: {e}"),
            Ok(_) => panic!("{what}: not refused"),
        }
    }
    let mut g = open();
    refused(g.track(0), "no save is loaded");
    refused(g.chip(&[0; CHIP_SIZE - 1]), "a chip of 65535 bytes");
    refused(g.fill(&[0; CHIP_SIZE + 1]), "a chip of 65537 bytes");
    refused(tmds_oracle::saves::game_parse_info(&[0; 51]), "51 bytes");
    let mut r = Rng(0x5A5E_0009);
    new_save(&mut g, &mut r);
    refused(g.store(1, &[0; 52]), "no such track number");
    refused(
        g.store(0, &[0; TRACK_BUFFER + 1]),
        "larger than the game's buffer",
    );
    refused(g.names(3, "A", "B"), "no such profile");
    refused(g.names(0, "A\0", "B"), "a NUL");
    refused(g.register(&[0; CHIP_SIZE], 0x8001, 8), "past the end");
    // 60 tracks are the most there are.
    for n in 0..60 {
        g.store(n, &[0; 52]).unwrap();
        assert_eq!(g.save(true).unwrap(), 0);
    }
    refused(g.store(60, &[0; 52]), "no such track number");
    refused(g.track(60), "no such track number");
    refused(g.delete(60), "no such track number");
}
