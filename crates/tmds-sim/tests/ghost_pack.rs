//! Ghost packs with tries on tracks made up here, so nothing of the game is needed. The format is `docs/formats/ghost-pack.md`.

mod made_up;

use std::sync::Arc;
use std::time::Instant;

use made_up::{CELL, ROAD, Rng, U, at, plate};
use tmds_core::ghosts::Ghost;
use tmds_core::pieces::Environment;
use tmds_core::rom::{sha1, sha1_hex};
use tmds_core::tracks::TriggerKind;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::ghost::{
    About, Extra, Misfit, Verdict, WriteError, read_extra, write_ghost_of_program,
};
use tmds_sim::pack::{
    self, Common, FINISHED, MAX_FILE, MAX_TRIES, Pack, PackError, ReadError, Row, Training, Writer,
};
use tmds_sim::{
    Buttons, Frame, MAX_UPDATES, PieceParts, TrackMap, TrackParts, Trigger, World, step,
};

/// Six squares along +z: start, checkpoint, road, finish, two of road.
fn straight() -> World {
    let road = |z: i32| PieceParts {
        id: 1,
        cell: [5, 0, z],
        cells: vec![[5, 0, z]],
        bodies: vec![("plate".into(), 0, at([5, 0, z], ROAD))],
        ..PieceParts::default()
    };
    let mut pieces: Vec<PieceParts> = (2..=7).map(road).collect();
    for i in [0, 1] {
        pieces[i].respawn = Some(at(pieces[i].cell, ROAD + U));
    }
    pieces[1].checkpoint_number = Some(0);
    let gate = |piece: usize| Frame {
        left: [CELL, 0, 0],
        up: [0, 16 * U, 0],
        ..at(pieces[piece].cell, ROAD)
    };
    let triggers = vec![
        Trigger::new(TriggerKind::Finish, 3, &gate(3)),
        Trigger::new(TriggerKind::Checkpoint { number: 0 }, 1, &gate(1)),
    ];
    let parts = TrackParts {
        id: Some(made_up::track_id(Environment::Stadium, 1, &pieces)),
        environment: Environment::Stadium,
        laps: 1,
        multilap: false,
        checkpoint_count: 1,
        pieces,
        meshes: vec![plate(0, 0)],
        triggers,
        start: 0,
    };
    let track = TrackMap::from_parts(parts).expect("a track");
    World::new(
        Arc::new(track),
        Arc::new(made_up::car(Environment::Stadium)),
    )
}

fn common(world: &World) -> Common {
    let about = About {
        skin: Some(3),
        driver: Some("PPO".into()),
        date_utc: Some(20_812),
        with_track: false,
    };
    let training = Training {
        number: 0x0123_4567_89AB_CDEF,
        name: Some("My first \u{1F697}".into()),
    };
    Common::of_training(world, vec![Buttons::NONE; COUNTDOWN], about, training).expect("a world")
}

/// A try as a training makes it: a decision every 4 updates, by chance, but for the first ones only gas. Every second one goes
/// back to the checkpoint twice.
fn a_try(world: &World, number: u32, decisions: usize, calm: usize) -> (Row, Vec<(Buttons, u32)>) {
    let mut rng = Rng(u64::from(number) * 0x9E37_79B9 + 1);
    let mut state = world.start(Buttons::NONE);
    for _ in 0..COUNTDOWN {
        step(world, &mut state, Buttons::NONE, &mut ()).expect("the countdown");
    }
    let (mut held, mut finish_time, mut end) = (Vec::new(), None, 4);
    'drive: for d in 0..decisions {
        let pedal = [Buttons::ACCELERATE, Buttons::NONE, Buttons::BRAKE][rng.below(3)];
        let way = [Buttons::NONE, Buttons::LEFT, Buttons::RIGHT][rng.below(3)];
        let now = if d < calm {
            Buttons::ACCELERATE
        } else {
            pedal | way
        };
        let race = &state.race;
        let is_back =
            number.is_multiple_of(2) && race.checkpoints_passed == 1 && race.respawn_count < 2;
        for k in 0..4 {
            // X counts when it is pressed, not while it is held.
            let now = if is_back && k == 1 {
                Buttons::RESPAWN
            } else {
                now
            };
            let mut next = state;
            let Ok(events) = step(world, &mut next, now, &mut ()) else {
                end = 2;
                break 'drive;
            };
            state = next;
            held.push((now, 1));
            if events.finish.is_some() {
                (finish_time, end) = (events.finish, FINISHED);
                break 'drive;
            }
        }
    }
    let row = Row {
        decisions: u64::from(number) * 1000 + (1 << 33),
        number,
        updates: held.len() as u32,
        finish_time,
        to_finish_m: match end {
            FINISHED => Some(0.0),
            _ => (!number.is_multiple_of(5)).then_some(12.5),
        },
        points: -0.25 * number as f32,
        end,
        respawns: Row::respawns_of(&state),
        check: world.check_v1(&state),
    };
    (row, held)
}

/// Twelve tries, of which every third finishes. Some numbers are missing.
fn some(world: &World) -> Writer {
    let mut writer = Writer::new(common(world)).expect("a pack");
    for n in 1..=12 {
        let (row, held) = a_try(world, 3 * n, 150, if n % 3 == 0 { 150 } else { 5 });
        writer.push(row, held).expect("a try");
    }
    writer
}

/// Length and check value made right after a change.
fn signed(mut file: Vec<u8>) -> Vec<u8> {
    let end = file.len() - 20;
    let length = (file.len() as u32).to_le_bytes();
    file[12..16].copy_from_slice(&length);
    let sum = sha1(&file[..end]);
    file[end..].copy_from_slice(&sum);
    file
}

fn changed(file: &[u8], change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut data = file[..file.len() - 20].to_vec();
    change(&mut data);
    data.extend([0; 20]);
    signed(data)
}

fn why(file: &[u8]) -> ReadError {
    Pack::read(file).expect_err("this is no good pack")
}

#[test]
fn tries_come_back_and_drive_the_same() {
    for world in [straight(), made_up::course(Environment::Rally)] {
        let writer = some(&world);
        let file = writer.to_file().expect("a file");
        let pack = Pack::read(&file).expect("reads it");
        assert!(pack::is_pack(&file));
        assert_eq!(pack.common(), writer.common());
        assert!(pack.common().driven_by_program());
        assert_eq!(pack.common().fits(&world), Ok(()));
        assert!(pack.rows().iter().eq(writer.rows()));
        for i in 0..pack.rows().len() {
            let mut drive = pack.drive(i, world.clone()).expect("a drive");
            assert!(!pack.is_same(i, &drive), "nothing is driven yet");
            drive.advance(usize::MAX);
            assert!(pack.is_same(i, &drive), "{i}");
            let row = pack.rows()[i];
            assert_eq!(pack.buttons(i).len(), COUNTDOWN + row.updates as usize);
            // One of them can be kept as an ordinary ghost.
            let ghost = write_ghost_of_program(&drive, &About::default()).expect("a ghost");
            let read = Ghost::decode(&ghost).expect("a ghost");
            assert_eq!(
                read.header().finish_time as i32,
                row.finish_time.unwrap_or(0)
            );
            let Extra::Good(block) = read_extra(&ghost, &read) else {
                panic!("no buttons");
            };
            let mut again = block.drive(world.clone()).expect("a drive");
            again.advance(usize::MAX);
            assert_eq!(block.compare(&again, &read, &ghost), Verdict::Same);
        }
        // To go on with it gives the same file, and then a longer one.
        let mut more = Writer::from_pack(&pack);
        assert_eq!(more.to_file().as_ref(), Ok(&file));
        let (row, held) = a_try(&world, 40, 20, 0);
        more.push(row, held).expect("a try");
        let longer = more.to_file().expect("a file");
        assert_eq!(Pack::read(&longer).expect("reads it").rows().len(), 13);
        more.retain(|r| r.number == 40 || r.end == FINISHED);
        assert!(more.rows().len() < 13 && more.to_file().is_ok());
    }
    let writer = some(&straight());
    let back: Vec<u16> = writer.rows().map(|r| r.respawns).collect();
    assert!(back.contains(&0) && back.contains(&2), "{back:?}");
    let finished = writer.rows().filter(|r| r.end == FINISHED).count();
    assert!(
        (4..12).contains(&finished),
        "{finished}: some finish, others don't"
    );
    // On another track it does not fit.
    let other = made_up::course(Environment::Stadium);
    assert_eq!(common(&straight()).fits(&other), Err(Misfit::Track));
}

/// Files that are out in the world have to stay readable: this one never changes.
#[test]
fn the_format_is_pinned() {
    let world = straight();
    let mut writer = Writer::new(common(&world)).expect("a pack");
    let row = |number, end, finish_time| Row {
        decisions: 256,
        number,
        updates: 0,
        finish_time,
        to_finish_m: finish_time.map(|_| 0.0),
        points: 1.5,
        end,
        respawns: 0x0201,
        check: 7,
    };
    let (gas, left) = (Buttons::ACCELERATE, Buttons::ACCELERATE | Buttons::LEFT);
    writer
        .push(row(1, 3, None), [(gas, 4), (left, 60)])
        .expect("a try");
    writer
        .push(row(9, 1, Some(4096)), [(gas, 1), (gas, 3)])
        .expect("a try");
    let file = writer.to_file().expect("a file");
    let names = 3 + "My first \u{1F697}".len();
    // Three sets of buttons: nothing, gas, gas and left.
    let at = 88 + names;
    assert_eq!(file[at..at + 6], [0, 0, 1, 0, 0x21, 0]);
    // The countdown is 181 x 3 + 0, which takes two bytes.
    assert_eq!(file[at + 6..at + 8], [0x9F, 0x04]);
    // Why it ended, nothing, and the respawns.
    assert_eq!(file[at + 8 + 32..at + 8 + 36], [3, 0, 1, 2]);
    // 4 x 3 + 1, 60 x 3 + 2, and 4 x 3 + 1 again.
    let held = at + 8 + 2 * 44;
    assert_eq!(file[held..held + 4], [13, 0xB6, 0x01, 13]);
    assert_eq!(file.len(), held + 4 + 7 + 20);
    assert_eq!(sha1_hex(&file), "a86a8d1978790879058d2496e972fd1ddb0a4ae4");
}

#[test]
fn a_try_takes_little_room() {
    let world = straight();
    let mut writer = Writer::new(common(&world)).expect("a pack");
    // As restless as can be: another choice in every decision, for 60 seconds.
    let sets = [
        Buttons::ACCELERATE,
        Buttons::NONE,
        Buttons::BRAKE,
        Buttons::LEFT,
    ];
    let (row, _) = a_try(&world, 1, 1, 0);
    for number in 1..=1000 {
        let held = (0..900).map(|i| (sets[i % 4], 4));
        writer.push(Row { number, ..row }, held).expect("a try");
    }
    let file = writer.to_file().expect("a file");
    assert!(file.len() < 1000 * 1000, "{}", file.len());
}

#[test]
fn what_does_not_fit_is_refused() {
    let world = straight();
    let (row, held) = a_try(&world, 5, 20, 0);
    let mut writer = Writer::new(common(&world)).expect("a pack");
    assert_eq!(writer.to_file(), Err(PackError::Empty));
    let gas = Buttons::ACCELERATE;
    let done = Row {
        end: FINISHED,
        finish_time: Some(9),
        to_finish_m: Some(0.0),
        ..row
    };
    let bad: [(Row, Vec<(Buttons, u32)>); 11] = [
        (
            Row {
                to_finish_m: None,
                ..done
            },
            held.clone(),
        ),
        (
            Row {
                to_finish_m: Some(3.0),
                ..done
            },
            held.clone(),
        ),
        (Row { number: 0, ..row }, held.clone()),
        (
            Row {
                end: FINISHED,
                ..row
            },
            held.clone(),
        ),
        (
            Row {
                finish_time: Some(1),
                end: 3,
                ..row
            },
            held.clone(),
        ),
        (
            Row {
                finish_time: Some(-1),
                end: FINISHED,
                ..row
            },
            held.clone(),
        ),
        (
            Row {
                points: f32::NAN,
                ..row
            },
            held.clone(),
        ),
        (
            Row {
                to_finish_m: Some(f32::INFINITY),
                ..row
            },
            held.clone(),
        ),
        (row, vec![(gas, 0)]),
        (row, vec![(Buttons::LEFT | Buttons::RIGHT, 1)]),
        (row, vec![(gas, MAX_UPDATES as u32), (gas, u32::MAX)]),
    ];
    for (i, (row, held)) in bad.into_iter().enumerate() {
        let refused = writer.push(row, held);
        assert!(
            matches!(refused, Err(PackError::Try(_))),
            "{i}: {refused:?}"
        );
    }
    writer.push(row, held.clone()).expect("a good one");
    assert!(
        matches!(writer.push(row, held), Err(PackError::Try(_))),
        "its number again"
    );
    assert_eq!(writer.rows().len(), 1);

    let named = |name: &str| {
        let mut c = common(&world);
        c.training.name = Some(name.into());
        Writer::new(c).map(|_| ())
    };
    assert_eq!(named(&"\u{e4}".repeat(40)), Ok(()));
    for name in [
        "",
        " x",
        "C:\\Users\\Kim",
        "runs/first",
        "a\nb",
        &"a".repeat(41),
    ] {
        let refused = named(name);
        assert!(
            matches!(refused, Err(PackError::Write(WriteError::About(_)))),
            "{name}: {refused:?}"
        );
    }
    // Without a name, driver, skin and day.
    let bare = Common {
        about: About::default(),
        training: Training {
            number: 1,
            name: None,
        },
        ..common(&world)
    };
    let mut writer = Writer::new(bare.clone()).expect("a pack");
    let (row, held) = a_try(&world, 1, 20, 0);
    writer.push(row, held).expect("a try");
    let file = writer.to_file().expect("a file");
    assert_eq!(Pack::read(&file).expect("reads it").common(), &bare);
}

#[test]
fn a_track_of_ones_own_goes_along_if_asked() {
    let world = straight();
    let mut c = common(&world);
    c.about.with_track = true;
    c.track.layout = world.track.id.as_ref().map(|id| id.layout.clone());
    let mut writer = Writer::new(c.clone()).expect("a pack");
    let (row, held) = a_try(&world, 1, 20, 0);
    writer.push(row, held).expect("a try");
    let pack = Pack::read(&writer.to_file().expect("a file")).expect("reads it");
    assert_eq!(pack.common(), &c);
}

/// Cut off anywhere, or with any byte changed: an answer each time and never a panic, also when length and check value are right.
/// The blocks that a puzzle gives are the game's: a pack for others does not have them, and is the same in everything else. Nobody else's track is touched.
#[test]
fn a_puzzles_layout_stays_here() {
    let world = straight();
    let file = |kind: tmds_sim::ghost::Kind, with_track: bool| {
        let mut c = common(&world);
        c.kind = kind;
        c.about.with_track = with_track;
        let layout = world.track.id.as_ref().map(|id| id.layout.clone());
        c.track.layout = layout.filter(|_| with_track);
        let mut w = Writer::new(c).expect("a pack");
        for n in [2, 3, 6] {
            let (row, held) = a_try(&world, n, 60, 20);
            w.push(row, held).expect("a try");
        }
        w.to_file().expect("a file")
    };
    use tmds_sim::ghost::Kind;
    let whole = file(Kind::Puzzle, true);
    let given = pack::to_give_away(&whole).expect("without its layout");
    let [before, after] = [&whole, &given].map(|f| Pack::read(f).expect("a pack"));
    let layout = before.common().track.layout.as_ref().expect("a layout");
    let has = |f: &[u8]| f.windows(layout.bytes().len()).any(|w| w == layout.bytes());
    assert!(has(&whole) && !has(&given));
    assert_eq!(after.common().track.layout, None);
    let print = |p: &Pack| p.common().track.fingerprint;
    assert_eq!(print(&after), print(&before));
    assert_eq!(after.rows(), before.rows());
    for i in 0..before.rows().len() {
        assert_eq!(after.buttons(i), before.buttons(i));
    }
    for other in [
        given,
        file(Kind::Puzzle, false),
        file(Kind::Race, true),
        whole[..whole.len() - 1].to_vec(),
        b"no pack".to_vec(),
    ] {
        assert_eq!(pack::to_give_away(&other), None);
    }
}

#[test]
fn damaged_and_hostile_files() {
    let world = straight();
    let file = some(&world).to_file().expect("a file");
    let pack = Pack::read(&file).expect("reads it");
    for n in 0..file.len() {
        let e = why(&file[..n]);
        assert_eq!(
            e == ReadError::NotAPack,
            n < 8 && !(6..8).contains(&n),
            "{n}: {e:?}"
        );
        if n >= 20 {
            // What is cut has a right length and check value of its own.
            assert!(Pack::read(&signed(file[..n].to_vec())).is_err(), "{n}");
        }
    }
    let mut rng = Rng(77);
    let (mut good, mut same) = (0, 0);
    for i in 0..60_000 {
        let mut f = file.clone();
        // The head and the rows more often than the buttons.
        let within = if i % 3 == 0 { f.len() - 20 } else { 700 };
        for _ in 0..=rng.below(3) {
            let at = 8 + rng.below(within - 8);
            f[at] = rng.next() as u8;
        }
        if i % 10 == 0 {
            assert!(Pack::read(&f).is_err() || f == file, "the check value");
        }
        let f = signed(f);
        let Ok(p) = Pack::read(&f) else { continue };
        good += 1;
        // Whatever is read is written like it, but for names that are none.
        let c = p.common();
        if c.about.driver.is_some() && c.training.name.is_some() && c.track.name.is_none() {
            let again = Writer::from_pack(&p).to_file().expect("a file");
            // A number of metres that is none can be written in many ways.
            assert!(again.len() == f.len(), "{} and {}", again.len(), f.len());
            same += 1;
        }
        let all: usize = (0..p.rows().len()).map(|i| p.presses(i).count()).sum();
        assert!(all <= f.len());
        if good % 100 == 0 {
            let mut d = p.drive(0, world.clone()).expect("a drive");
            d.advance(500);
            p.is_same(0, &d);
        }
    }
    assert!(good > 1000 && same > 1000, "{good}, {same}");

    // Numbers that promise more than there is.
    for (at, v) in [
        (44, u32::MAX),
        (44, 0),
        (44, MAX_TRIES as u32 + 1),
        (48, 0),
        (52, u32::MAX),
        (60, u32::MAX),
        (60, 1 << 20),
    ] {
        let f = changed(&file, |b| b[at..at + 4].copy_from_slice(&v.to_le_bytes()));
        assert!(matches!(why(&f), ReadError::Damaged(_)), "{at}: {v}");
    }
    // The last try's buttons are the last bytes before the one part. Longer than needed, an update of none, or no end.
    let end = file.len() - 20 - 7;
    for last in [[0x80, 0x00], [0x00, 0x00], [0xFF, 0xFF]] {
        let f = changed(&file, |b| b[end - 2..end].copy_from_slice(&last));
        assert!(matches!(why(&f), ReadError::Damaged(_)), "{last:?}");
    }
    // What a row can't say: metres left after a finish, or no number; no points; a byte that is empty; a finish without a reason or a time.
    let row = 88
        + file[41..44].iter().map(|n| usize::from(*n)).sum::<usize>()
        + 2 * usize::from(file[40])
        + 2;
    let finished = pack
        .rows()
        .iter()
        .position(|r| r.end == FINISHED)
        .expect("one");
    for (at, bytes) in [
        (24, f32::NAN.to_le_bytes()),
        (24, 1f32.to_le_bytes()),
        (24, f32::INFINITY.to_le_bytes()),
        (28, f32::NAN.to_le_bytes()),
        (28, f32::NEG_INFINITY.to_le_bytes()),
        (32, [FINISHED, 1, 0, 0]),
        (32, [3, 0, 0, 0]),
        (20, [0; 4]),
    ] {
        let from = row + 44 * finished + at;
        let f = changed(&file, |b| b[from..from + 4].copy_from_slice(&bytes));
        assert!(matches!(why(&f), ReadError::Damaged(_)), "{at}: {bytes:?}");
    }
    // A wrong time, check value or number of respawns is only found by driving.
    for at in [20, 34, 36] {
        let f = changed(&file, |b| b[row + 44 * finished + at] ^= 1);
        let p = Pack::read(&f).expect("reads it");
        let mut d = p.drive(finished, world.clone()).expect("a drive");
        d.advance(usize::MAX);
        assert!(!p.is_same(finished, &d), "{at}");
    }
}

#[test]
fn newer_ones_and_text_transfers_are_called_by_their_name() {
    let file = some(&straight()).to_file().expect("a file");
    let f = changed(&file, |b| b[8] = 2);
    assert_eq!(
        why(&f),
        ReadError::Newer {
            version: 2,
            part: None
        }
    );
    let part = |tag: u16| {
        changed(&file, |b| {
            let long = u32::from_le_bytes([b[60], b[61], b[62], b[63]]) + 9;
            b[60..64].copy_from_slice(&long.to_le_bytes());
            b.extend(tag.to_le_bytes());
            b.extend(3u32.to_le_bytes());
            b.extend(*b"new");
        })
    };
    assert_eq!(
        why(&part(0x8000 | 9)),
        ReadError::Newer {
            version: 1,
            part: Some(9)
        }
    );
    // One that need not be understood is kept.
    let f = part(9);
    let p = Pack::read(&f).expect("reads it");
    assert_eq!(p.common().other_parts.len(), 2);
    assert_eq!(Writer::from_pack(&p).to_file(), Ok(f));

    let unix = [&file[..6], b"\n", &file[8..]].concat();
    let utf8 = [b"\xEF\xBF\xBD", &file[1..]].concat();
    for f in [unix, utf8] {
        assert_eq!(why(&f), ReadError::Damaged(tmds_sim::ghost::TEXT_TRANSFER));
    }
    assert_eq!(why(b""), ReadError::NotAPack);
    assert_eq!(why(b"\x04\0\0\0 a ghost of the game"), ReadError::NotAPack);
}

/// The fullest pack there can be is read in no time, and one a little fuller is refused.
#[test]
fn as_full_as_it_can_be() {
    let world = straight();
    let mut writer = Writer::new(common(&world)).expect("a pack");
    let (row, _) = a_try(&world, 1, 1, 0);
    let (gas, none) = (Buttons::ACCELERATE, Buttons::NONE);
    // Each a few bytes long, and half an hour.
    let long = (MAX_UPDATES - COUNTDOWN) as u32;
    for number in 1..=MAX_TRIES as u32 {
        writer
            .push(Row { number, ..row }, [(gas, long - 1), (none, 1)])
            .expect("a try");
    }
    let last = Row {
        number: u32::MAX,
        ..row
    };
    assert_eq!(writer.push(last, [(gas, 1)]), Err(PackError::Full));
    let begun = Instant::now();
    let file = writer.to_file().expect("a file");
    let pack = Pack::read(&file).expect("reads it");
    assert_eq!(pack.buttons(MAX_TRIES - 1).len(), MAX_UPDATES);
    assert!(begun.elapsed().as_secs() < 10, "{:?}", begun.elapsed());

    let mut writer = Writer::new(common(&world)).expect("a pack");
    for number in 1..=3000 {
        writer
            .push(
                Row { number, ..row },
                (0..3000).map(|i| ([gas, none][i % 2], 4)),
            )
            .expect("a try");
    }
    assert_eq!(writer.to_file(), Err(PackError::Full));
    let mut large = file.clone();
    large.resize(MAX_FILE + 1, 0);
    assert!(matches!(why(&signed(large)), ReadError::Damaged(_)));
}
