//! Built tracks in the folder. They change all the time, so the program can end in the middle of storing one at any moment: the next start then has the
//! state before it or the one after it, whole. And versions that know no tracks leave them alone.

use super::super::index::{GHOST, TRACK};
use super::super::live;
use super::tests::{Place, ok, thing};
use super::*;

const FIRST: &[u8] = b"a track with a start";
const SECOND: &[u8] = b"a track with a start and a curve";
const THIRD: &[u8] = b"a track with a start, a curve and a finish";

fn track(bytes: &[u8]) -> NewItem {
    NewItem {
        name: format!("A Stadium track, {} blocks", bytes.len()),
        ..thing(TRACK, bytes)
    }
}

fn rewrite(f: &mut dyn Store, from: &[u8], to: &[u8]) -> Answer<Index> {
    let (id, file, new) = ("tf1".into(), hash_of(from), track(to));
    f.change(&Edit::Rewrite { id, file, new }, to)
}

/// The state that is there now, after tidying up. Nothing else is in the folder.
fn state(place: &Place, what: &str) -> Vec<u8> {
    let mut f = place.open();
    let index = ok(f.load()).index;
    assert_eq!(index.items.len(), 1, "{what}");
    let i = &index.items[0];
    assert_eq!((i.id.as_str(), i.kind.as_str()), ("tf1", TRACK), "{what}");
    let bytes = f.read(&i.file, i.len);
    let bytes = bytes.unwrap_or_else(|e| panic!("{what}: lost: {e:?}"));
    assert_eq!(i.name, track(&bytes).name, "{what}");
    let stored = place.files().into_iter();
    let stored: Vec<String> = stored.filter(|n| n.starts_with("files/")).collect();
    assert_eq!(stored, [format!("files/{}", i.file)], "{what}");
    assert!(index.gone.is_empty(), "{what}");
    bytes
}

#[test]
fn storing_a_track_can_end_anywhere() {
    let (mut old, mut new) = (0, 0);
    for steps in 0.. {
        let place = Place::new("track-ends");
        let mut f = place.open();
        ok(f.change(&Edit::Keep(track(FIRST)), FIRST));
        f.dies_after = Some(steps);
        let answer = rewrite(&mut f, FIRST, SECOND);
        drop(f);
        // That start may end as well, before it has tidied up.
        for again in 0..3 {
            let mut f = place.open();
            f.dies_after = Some(again);
            let _ = f.load();
        }
        match state(&place, &format!("after {steps} steps")) {
            now if now == FIRST => old += 1,
            now if now == SECOND => new += 1,
            _ => panic!("neither the old state nor the new one"),
        }
        if answer.is_ok() {
            assert_eq!(state(&place, "done"), SECOND);
            break;
        }
    }
    assert!(old >= 2 && new >= 2, "{old} {new}");
}

#[test]
fn a_track_stays_the_same_thing() {
    let place = Place::new("track-same");
    let mut f = place.open();
    ok(f.change(&Edit::Keep(track(FIRST)), FIRST));
    ok(rewrite(&mut f, FIRST, SECOND));
    ok(rewrite(&mut f, SECOND, THIRD));
    assert_eq!(state(&place, "twice"), THIRD);
    // Another window that has not noticed changes nothing, and is told.
    assert_eq!(rewrite(&mut f, FIRST, SECOND).err(), Some(Trouble::Changed));
    assert_eq!(state(&place, "too late"), THIRD);
    // Or it has just stored the very same.
    ok(rewrite(&mut f, FIRST, THIRD));
    assert_eq!(state(&place, "the same"), THIRD);
}

#[test]
fn versions_without_tracks_leave_them_alone() {
    use live::store::Store as _;
    let place = Place::new("track-live");
    ok(place.open().change(&Edit::Keep(track(FIRST)), FIRST));
    let mut old = live::folder::Folder::new(place.0.clone());
    let found = old.load().unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!found.remade && found.index.items.len() == 1);
    // It adds something, renames it and forgets it.
    let bytes = b"a ghost";
    let new = live::index::NewItem {
        kind: GHOST,
        name: "Lap".into(),
        file: hash_of(bytes),
        len: bytes.len() as u64,
        source: None,
        ghost: None,
        on: None,
        look: None,
    };
    let (id, file) = ("gf2".to_owned(), hash_of(bytes));
    for edit in [
        live::index::Edit::Keep(new),
        live::index::Edit::Rename {
            id: id.clone(),
            file: file.clone(),
            name: "Dash".into(),
        },
        live::index::Edit::Forget { id, file },
    ] {
        old.change(&edit, bytes).unwrap_or_else(|e| panic!("{e:?}"));
    }
    assert_eq!(state(&place, "the old version was here"), FIRST);
    ok(rewrite(&mut place.open(), FIRST, SECOND));
    assert_eq!(state(&place, "and we go on"), SECOND);
}
