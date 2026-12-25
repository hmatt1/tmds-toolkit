//! The recycle bin in the folder: the program ends after each single write, the disk is full at each of them, two windows are at it, and the version of
//! the site without a bin (`live`) opens the same folder before and after. Whatever happens, no bytes are lost that anybody has not deleted.

use super::super::index::{GAME, GHOST, Item, Meant, SAVE, bin_name, by, how};
use super::super::live;
use super::super::store::Memory;
use super::tests::{Place, ok, thing};
use super::*;

const A: &[u8] = b"the first ghost";
const B: &[u8] = b"the second ghost";
const NEW: &[u8] = b"one that comes in";

fn ghost(name: &str, bytes: &[u8]) -> NewItem {
    NewItem {
        name: name.into(),
        look: Some(serde_json::json!({ "skin": 3, "tags": [name] })),
        on: Some("sta/easy/0".into()),
        from: Some(crate::library::index::DRIVE),
        ..thing(GHOST, bytes)
    }
}

fn keep(f: &mut dyn Store, name: &str, bytes: &[u8]) -> Answer<Index> {
    f.change(&Edit::Keep(ghost(name, bytes)), bytes)
}

fn to_bin(f: &mut dyn Store, items: Vec<Meant>) -> Answer<Index> {
    let (how, by) = (how::MOVED, by::PERSON);
    f.change(&Edit::Move { items, how, by }, &[])
}

fn put_back(f: &mut dyn Store, items: Vec<Meant>) -> Answer<Index> {
    f.change(&Edit::PutBack(items), &[])
}

fn delete(f: &mut dyn Store, items: Vec<Meant>) -> Answer<Index> {
    f.change(&Edit::Delete(items), &[])
}

/// A newer version in its place. Which kind of thing it is does not matter to the store.
fn replace(f: &mut dyn Store, (id, file): Meant, bytes: &[u8]) -> Answer<Index> {
    let (new, how) = (ghost("A", bytes), how::UPDATED);
    f.change(&Edit::Replace { id, file, new, how }, bytes)
}

fn meant(index: &Index, id: &str) -> Meant {
    index.entry(id).expect("on the list").meant()
}

/// Every entry has its bytes, whole and as they were; the folder has nothing else.
fn is_whole(place: &Place, what: &str) -> Vec<Item> {
    let mut f = place.open();
    let index = ok(f.load()).index;
    for i in &index.items {
        let bytes = f.read(&i.file, i.len);
        let bytes = bytes.unwrap_or_else(|e| panic!("{what}: \"{}\" is lost: {e:?}", i.name));
        assert_eq!(hash_of(&bytes), i.own_file(), "{what}");
    }
    let mut want: Vec<String> = index.items.iter().map(|i| i.file.clone()).collect();
    want.sort();
    want.dedup();
    assert_eq!(stored(place), want, "{what}");
    assert!(index.gone.is_empty(), "{what}");
    index.items
}

fn unmarked(items: &[Item]) -> Vec<Item> {
    items.iter().map(Item::unmarked).collect()
}

/// The names of the stored files.
fn stored(place: &Place) -> Vec<String> {
    let all = place.files().into_iter();
    all.filter_map(|n| Some(n.strip_prefix("files/")?.to_owned()))
        .collect()
}

/// What a person sees of it: each name, and whether it is in the bin.
fn seen(items: &[Item]) -> Vec<(String, bool)> {
    let one = |i: &Item| (i.name.clone(), i.is_in_bin());
    items.iter().map(one).collect()
}

/// `A` in the library and `B` in the bin; `shared`: `A` once more in the bin, as only an old tab can make it.
fn begin(place: &Place, shared: bool) -> Index {
    let mut f = place.open();
    ok(keep(&mut f, "A", A));
    if shared {
        let index = ok(f.load()).index;
        ok(to_bin(&mut f, vec![meant(&index, "gf1")]));
        let mut old = live::folder::Folder::new(place.0.clone());
        let new = live::index::NewItem {
            kind: GHOST,
            name: "A again".into(),
            file: hash_of(A),
            len: A.len() as u64,
            source: None,
            ghost: None,
            on: None,
            look: None,
        };
        let edit = live::index::Edit::Keep(new);
        live::store::Store::change(&mut old, &edit, A).unwrap_or_else(|e| panic!("{e:?}"));
    }
    ok(keep(&mut f, "B", B));
    let index = ok(f.load()).index;
    let b = index.items.iter().find(|i| i.name == "B").expect("kept");
    ok(to_bin(&mut f, vec![b.meant()]))
}

type Call = fn(&mut Folder, &Index) -> Answer<Index>;

/// What can be done, with how many entries there are afterwards, and whether both ghosts still have to be there.
const CALLS: [(&str, bool, Call, bool); 11] = [
    ("move", false, |f, i| to_bin(f, vec![meant(i, "gf1")]), true),
    (
        "put back",
        false,
        |f, i| put_back(f, vec![meant(i, "gf2")]),
        true,
    ),
    (
        "keep what is in the bin",
        false,
        |f, _| keep(f, "B anew", B),
        true,
    ),
    ("keep another one", false, |f, _| keep(f, "New", NEW), true),
    (
        "delete",
        false,
        |f, i| delete(f, vec![meant(i, "gf2")]),
        false,
    ),
    (
        "move the second of two",
        true,
        |f, i| to_bin(f, vec![meant(i, "gf2")]),
        true,
    ),
    (
        "put back beside the same one",
        true,
        |f, i| put_back(f, vec![meant(i, "gf1")]),
        true,
    ),
    (
        "delete one of two",
        true,
        |f, i| delete(f, vec![meant(i, "gf1")]),
        true,
    ),
    // What is replaced goes into the bin.
    (
        "replace",
        false,
        |f, i| replace(f, meant(i, "gf1"), NEW),
        true,
    ),
    (
        "several versions",
        false,
        |f, i| replace(f, meant(i, "gf1"), NEW).and_then(|i| replace(f, meant(&i, "gf1"), A)),
        true,
    ),
    (
        "several at once",
        true,
        |f, i| {
            to_bin(f, vec![meant(i, "gf2")])
                .and_then(|i| put_back(f, vec![meant(&i, "gf1"), meant(&i, "gf3")]))
        },
        true,
    ),
];

/// Whether the bytes of both are there under some entry.
fn has_both(items: &[Item]) -> bool {
    let has = |bytes: &[u8]| items.iter().any(|i| i.own_file() == hash_of(bytes));
    has(A) && has(B)
}

/// After each single step of each call, with hard links and without: the next start finds the old state or the new one, whole. And that start may be
/// interrupted as well.
#[test]
fn interrupted_anywhere_nothing_is_lost() {
    for no_links in [false, true] {
        for (label, shared, call, keeps_both) in CALLS {
            // What there is to be seen before and after.
            let place = Place::new(&format!("bin-whole-{no_links}"));
            let index = begin(&place, shared);
            let before = seen(&index.items);
            let mut f = place.open();
            f.has_no_links = no_links;
            ok(call(&mut f, &index));
            let after = seen(&is_whole(&place, label));
            let (mut old, mut new, mut steps) = (0, 0, 0);
            loop {
                let mut again = 0;
                let done = loop {
                    let place = Place::new(&format!("bin-cut-{no_links}"));
                    let index = begin(&place, shared);
                    let mut f = place.open();
                    f.has_no_links = no_links;
                    f.dies_after = Some(steps);
                    let done = call(&mut f, &index).is_ok() && !f.is_dead;
                    // Before anybody has looked: whatever the list says is there, is there.
                    let list = ok(place.open().read_list()).index;
                    for i in &list.items {
                        let there = place.open().read(&i.file, i.len);
                        assert!(there.is_ok(), "{label}, {steps}: \"{}\"", i.name);
                    }
                    // The next start ends early, too.
                    let mut f = place.open();
                    f.has_no_links = no_links;
                    f.dies_after = Some(again);
                    let whole_start = f.load().is_ok();
                    let what = format!(
                        "{label}, no links {no_links}, {steps} steps, {again} of the next start"
                    );
                    let items = is_whole(&place, &what);
                    let now = seen(&items);
                    assert!(
                        now == before || now == after || label.starts_with("several"),
                        "{what}: {now:?}"
                    );
                    assert!(!keeps_both || has_both(&items), "{what}");
                    if again == 0 {
                        old += usize::from(now == before);
                        new += usize::from(now == after);
                    }
                    if done {
                        assert_eq!(now, after, "{what}");
                    }
                    if whole_start {
                        break done;
                    }
                    again += 1;
                };
                if done {
                    break;
                }
                steps += 1;
            }
            // The one that changes nothing for the eye has only one state.
            assert!(
                steps >= 4 && old > 0 && new > 0,
                "{label}: {steps} {old} {new}"
            );
        }
    }
}

/// The disk is full, for each of the files that are to be written: it is done, or nothing has happened. Never is something half done.
#[test]
fn a_full_disk_loses_nothing() {
    for no_links in [false, true] {
        for (label, shared, call, keeps_both) in CALLS {
            // No call writes more files than that.
            for fits in 0..8 {
                let place = Place::new(&format!("bin-full-{no_links}"));
                let index = begin(&place, shared);
                let before = seen(&index.items);
                let mut f = place.open();
                f.has_no_links = no_links;
                f.room_for = Some(fits);
                let done = call(&mut f, &index);
                let what = format!("{label}, no links {no_links}, room for {fits}");
                let items = is_whole(&place, &what);
                assert!(!keeps_both || has_both(&items), "{what}");
                match done {
                    Ok(_) => {}
                    Err(why) => {
                        assert_eq!(why, Trouble::Full, "{what}");
                        assert!(
                            label.starts_with("several") || seen(&items) == before,
                            "{what}"
                        );
                    }
                }
            }
        }
    }
    // Moving needs room for a list, and never takes it from what is to be moved. Deleting makes its own.
    let place = Place::new("bin-no-room");
    let index = begin(&place, false);
    let mut f = place.open();
    f.room_for = Some(0);
    assert_eq!(
        to_bin(&mut f, vec![meant(&index, "gf1")]).map(drop),
        Err(Trouble::Full)
    );
    assert_eq!(ok(f.read(&hash_of(A), A.len() as u64)), A);
    // A copy that has got its place already does not go on taking it when the list has none.
    let before = stored(&place);
    (f.has_no_links, f.room_for) = (true, Some(1));
    assert_eq!(
        to_bin(&mut f, vec![meant(&index, "gf1")]).map(drop),
        Err(Trouble::Full)
    );
    assert_eq!(stored(&place), before);
    f.room_for = Some(0);
    ok(delete(&mut f, vec![meant(&index, "gf2")]));
    assert_eq!(seen(&is_whole(&place, "deleted")), [("A".into(), false)]);
}

/// The files on the disk that no list names.
fn strays(place: &Place) -> Vec<String> {
    let index = ok(place.open().read_list()).index;
    let is_known = |n: &String| index.with_file(n).is_some() || index.gone.contains(n);
    let mut all = stored(place);
    all.retain(|n| !is_known(n));
    all
}

/// Deletes everything on the list for good, and starts anew: then nothing is there, whatever has happened before.
fn all_can_be_deleted(place: &Place, what: &str) {
    // No start in between: that would tidy up.
    let mut f = place.open();
    let index = ok(f.read_list()).index;
    ok(delete(
        &mut f,
        index.items.iter().map(Item::meant).collect(),
    ));
    let items = ok(place.open().load()).index.items;
    assert!(items.is_empty(), "{what}: {:?} came back", seen(&items));
    assert_eq!(stored(place), [""; 0], "{what}");
}

/// The disk says no to one of the files, and not because it is full: it is done, or nothing has happened, and which of both is said. No second name is left
/// over that would bring a thing back that has been deleted since.
#[test]
fn a_disk_that_says_no_leaves_nothing_behind() {
    for no_links in [false, true] {
        for (label, shared, call, _) in CALLS {
            let mut went_wrong = 0;
            for fits in 0..8 {
                let place = Place::new(&format!("bin-no-{no_links}"));
                let index = begin(&place, shared);
                let before = seen(&index.items);
                let mut f = place.open();
                (f.has_no_links, f.room_for, f.says) = (no_links, Some(fits), Trouble::Refused);
                let done = call(&mut f, &index);
                let what = format!("{label}, no links {no_links}, room for {fits}");
                assert_eq!(strays(&place), [""; 0], "{what}");
                let now = seen(&ok(place.open().read_list()).index.items);
                match done {
                    Ok(index) => assert_eq!(now, seen(&index.items), "{what}"),
                    Err(why) => {
                        went_wrong += 1;
                        assert_eq!(why, Trouble::Refused, "{what}");
                        assert!(label.starts_with("several") || now == before, "{what}");
                    }
                }
                all_can_be_deleted(&place, &what);
            }
            assert!((1..8).contains(&went_wrong), "{label}: {went_wrong}");
        }
    }
}

/// A folder without real locks: another window may have written meanwhile that it has the very name that this one has given for nothing. So it stays, and
/// the next start with a lock sees to it.
#[test]
fn without_a_real_lock_nothing_is_taken_back() {
    let place = Place::new("bin-lockless");
    let index = begin(&place, false);
    let mut f = place.open();
    (f.has_no_locks, f.room_for, f.says) = (true, Some(0), Trouble::Refused);
    let done = to_bin(&mut f, vec![meant(&index, "gf1")]);
    assert_eq!(done.map(drop), Err(Trouble::Refused));
    assert_eq!(strays(&place), [bin_name(&hash_of(A))]);
    let items = is_whole(&place, "the next start");
    assert_eq!(seen(&items), seen(&index.items));
}

/// Something damaged, on no list, and another program has it open while everything is forgotten. That is said, and the next start removes it: by what is in it
/// nobody would know it again.
#[cfg(windows)]
#[test]
fn a_damaged_file_in_use_goes_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = Place::new("bin-damaged-in-use");
    begin(&place, false);
    let path = place.0.join(FILES).join("a".repeat(40));
    fs::write(&path, b"half of a save").expect("writes");
    let mut f = place.open();
    let scanner = File::options().read(true).share_mode(1).open(&path);
    let scanner = scanner.expect("opens");
    assert_eq!(f.clear(), Err(Trouble::Left));
    assert_eq!(stored(&place), ["a".repeat(40)]);
    drop(scanner);
    assert!(ok(f.load()).index.items.is_empty());
    assert!(!path.exists());
    // Not even that can be written down: everything is off the list all the same, and a copy is what is left.
    ok(keep(&mut f, "A", A));
    fs::write(&path, b"half of a save").expect("writes");
    let scanner = File::options().read(true).share_mode(1).open(&path);
    let scanner = scanner.expect("opens");
    (f.room_for, f.says) = (Some(2), Trouble::Refused);
    assert_eq!(f.clear(), Err(Trouble::Left));
    drop(scanner);
    assert!(ok(place.open().load()).index.items.is_empty());
}

/// The start finds something that is still to be removed, and the disk says no when that is to be written down: the library is there all the same.
#[test]
fn what_cannot_be_tidied_up_stops_nobody() {
    let place = Place::new("bin-untidy");
    begin(&place, false);
    let mut f = place.open();
    let mut index = ok(f.read_list()).index;
    index.gone = vec![hash_of(NEW)];
    fs::write(f.list(), index.to_json()).expect("writes");
    fs::write(place.0.join(FILES).join(hash_of(NEW)), NEW).expect("writes");
    (f.room_for, f.says) = (Some(1), Trouble::Refused);
    let found = ok(f.load()).index;
    assert!(found.items == index.items && !stored(&place).contains(&hash_of(NEW)));
    is_whole(&place, "the next time");
}

/// A window is gone in the middle of moving something, there or back. Another one, which has been open all the time, deletes it for good: it does not come
/// back with the next start.
#[test]
fn what_is_deleted_after_a_crash_stays_deleted() {
    for no_links in [false, true] {
        for (label, shared, call, _) in CALLS {
            for steps in 0.. {
                let place = Place::new(&format!("bin-crash-{no_links}"));
                let index = begin(&place, shared);
                let mut f = place.open();
                (f.has_no_links, f.dies_after) = (no_links, Some(steps));
                let _ = call(&mut f, &index);
                let is_dead = f.is_dead;
                // "Keep" has bytes on the disk that are on no list yet: those are named after themselves, and go with the next start.
                all_can_be_deleted(&place, &format!("{label}, no links {no_links}, {steps}"));
                if !is_dead {
                    break;
                }
            }
        }
    }
}

/// One damaged thing among several does not stop the others, in both directions. A version that nobody can read is not put into the bin.
#[test]
fn a_damaged_one_does_not_stop_the_others() {
    let place = Place::new("bin-some-damaged");
    let mut f = place.open();
    for (name, bytes) in [("A", A), ("B", B), ("C", b"c")] {
        ok(keep(&mut f, name, bytes));
    }
    let break_it = |file: &str| {
        fs::write(place.0.join(FILES).join(file), b"something else").expect("writes");
    };
    let index = ok(f.load()).index;
    let all: Vec<Meant> = index.items.iter().map(Item::meant).collect();
    break_it(&all[1].1);
    let index = ok(to_bin(&mut f, all.clone()));
    let is_binned = |i: &Index| i.items.iter().map(Item::is_in_bin).collect::<Vec<_>>();
    assert_eq!(is_binned(&index), [true, false, true]);
    ok(keep(&mut f, "B", B));
    let index = ok(to_bin(&mut f, vec![all[1].clone()]));
    break_it(&index.items[2].file);
    let index = ok(put_back(
        &mut f,
        index.items.iter().map(Item::meant).collect(),
    ));
    assert_eq!(is_binned(&index), [false, false, true]);
    // Replaced, there is nothing of it that could be put back.
    break_it(&all[0].1);
    let index = ok(replace(&mut f, all[0].clone(), NEW));
    assert_eq!(is_binned(&index), [false, false, true]);
    assert_eq!(ok(f.read(&hash_of(NEW), NEW.len() as u64)), NEW);
}

/// Everything that a thing had is there again: its name, its looks, its track, when it was added, and its place on the list.
#[test]
fn both_stores_have_the_same_bin() {
    let place = Place::new("bin-same");
    let memory = Memory::default();
    for store in [&mut place.open() as &mut dyn Store, &mut memory.clone()] {
        for (name, bytes) in [("A", A), ("B", B), ("C", b"c")] {
            ok(keep(store, name, bytes));
        }
        let before = ok(store.load()).index.items;
        let moved = ok(to_bin(store, vec![before[1].meant()]));
        let bin = bin_name(&hash_of(B));
        assert_eq!(moved.items[1].file, bin);
        assert_eq!(ok(store.read(&bin, B.len() as u64)), B);
        // By its own name nobody finds it any more.
        assert_eq!(
            store.read(&hash_of(B), B.len() as u64),
            Err(Trouble::Damaged)
        );
        let back = ok(put_back(store, vec![moved.items[1].meant()])).items;
        assert!(back[1].put_back.is_some() && unmarked(&back) == before);
        assert_eq!(ok(store.read(&hash_of(B), B.len() as u64)), B);
        // Several at once, and deleted for good: one after the other, in whichever order.
        let index = ok(to_bin(store, before.iter().map(Item::meant).collect()));
        assert_eq!(index.binned().count(), 3);
        let one = index.items[2].meant();
        let index = ok(delete(store, vec![one.clone()]));
        assert_eq!(store.read(&one.1, 1), Err(Trouble::Damaged));
        let index = ok(delete(store, index.items.iter().map(Item::meant).collect()));
        assert!(index.items.is_empty());
        assert_eq!(store.read(&bin, B.len() as u64), Err(Trouble::Damaged));
        assert_eq!(put_back(store, vec![one]).map(drop), Err(Trouble::Changed));
    }
    assert_eq!(stored(&place), [""; 0]);
    assert!(memory.0.lock().expect("the memory").files.is_empty());
}

/// A damaged file cannot be moved: it would be a row in the bin that never comes back. It stays where it is until somebody deletes it.
#[test]
fn a_damaged_file_stays_where_it_is() {
    for no_links in [false, true] {
        let place = Place::new("bin-damaged");
        let index = begin(&place, false);
        let mut f = place.open();
        f.has_no_links = no_links;
        for (file, back) in [(hash_of(A), false), (bin_name(&hash_of(B)), true)] {
            fs::write(place.0.join(FILES).join(&file), b"something else").expect("writes");
            let done = if back {
                put_back(&mut f, vec![meant(&index, "gf2")])
            } else {
                to_bin(&mut f, vec![meant(&index, "gf1")])
            };
            assert_eq!(done.map(drop), Err(Trouble::Damaged));
        }
        let now = ok(f.load()).index;
        assert!(now.items == index.items && stored(&place).len() == 2);
        // Kept again, both are whole; and the one in the bin is out of it.
        ok(keep(&mut f, "A", A));
        ok(keep(&mut f, "B", B));
        assert_eq!(
            seen(&is_whole(&place, "repaired")),
            [("A".into(), false), ("B".into(), false)]
        );
    }
}

/// Another program holds the old name open. The ghost is in the bin all the same, and the old name goes as soon as it can.
#[cfg(windows)]
#[test]
fn a_name_that_is_in_use_goes_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = Place::new("bin-in-use");
    let index = begin(&place, false);
    let mut f = place.open();
    // Whoever reads it like this lets nobody delete it.
    let hold = |name: &str| {
        let path = place.0.join(FILES).join(name);
        File::options()
            .read(true)
            .share_mode(1)
            .open(path)
            .expect("opens")
    };
    let scanner = hold(&hash_of(A));
    let now = ok(to_bin(&mut f, vec![meant(&index, "gf1")]));
    assert_eq!(now.gone, [hash_of(A)]);
    assert!(now.items[0].is_in_bin() && f.read(&now.items[0].file, A.len() as u64).is_ok());
    // Put back meanwhile: the old name is wanted again.
    let back = ok(put_back(&mut f, vec![now.items[0].meant()]));
    assert!(back.gone.is_empty());
    let now = ok(to_bin(&mut f, vec![back.items[0].meant()]));
    drop(scanner);
    assert_eq!(
        seen(&is_whole(&place, "later")),
        [("A".into(), true), ("B".into(), true)]
    );
    // Deleted for good is only said when it is true.
    let scanner = hold(&now.items[0].file);
    let done = delete(&mut f, vec![now.items[0].meant()]);
    assert_eq!(done.map(drop), Err(Trouble::Left));
    drop(scanner);
    assert_eq!(seen(&is_whole(&place, "deleted")), [("B".into(), true)]);
}

/// Two windows at once, for a while: one moves and puts back, one empties what it has seen, two keep new ones. Only what somebody has deleted is gone.
#[test]
fn windows_do_not_lose_what_is_in_the_bin() {
    let place = Place::new("bin-windows");
    let deleted: std::sync::Mutex<Vec<String>> = std::sync::Mutex::default();
    let kept: std::sync::Mutex<Vec<String>> = std::sync::Mutex::default();
    std::thread::scope(|s| {
        for w in 0..2 {
            let (mut f, kept) = (place.open(), &kept);
            s.spawn(move || {
                for n in 0..15 {
                    let bytes = format!("window {w}, ghost {n}");
                    ok(keep(&mut f, &bytes, bytes.as_bytes()));
                    kept.lock().expect("a list").push(bytes);
                }
            });
        }
        let mut f = place.open();
        s.spawn(move || {
            for n in 0..40 {
                let index = ok(f.load()).index;
                let Some(i) = index.items.get(n % index.items.len().max(1)) else {
                    continue;
                };
                // The other one may have been faster.
                let done = if i.is_in_bin() {
                    put_back(&mut f, vec![i.meant()])
                } else {
                    to_bin(&mut f, vec![i.meant()])
                };
                assert!(matches!(done, Ok(_) | Err(Trouble::Changed)));
            }
        });
        let (mut f, deleted) = (place.open(), &deleted);
        s.spawn(move || {
            for _ in 0..10 {
                let index = ok(f.load()).index;
                std::thread::sleep(Duration::from_millis(5));
                let asked: Vec<&Item> = index.binned().take(2).collect();
                let before: Vec<Meant> = asked.iter().map(|i| i.meant()).collect();
                let now = ok(delete(&mut f, before.clone()));
                let mut deleted = deleted.lock().expect("a list");
                for (i, m) in asked.iter().zip(&before) {
                    if now.entry(&m.0).is_none() {
                        deleted.push(i.name.clone());
                    }
                }
            }
        });
    });
    let items = is_whole(&place, "after all of it");
    let mut names: Vec<String> = items.into_iter().map(|i| i.name).collect();
    names.extend(deleted.into_inner().expect("a list"));
    names.sort();
    let mut kept = kept.into_inner().expect("a list");
    kept.sort();
    assert_eq!(names, kept);
}

// --- the version without a bin ------------------------------------------------------------------------------

fn old(place: &Place) -> live::folder::Folder {
    live::folder::Folder::new(place.0.clone())
}

fn old_item(name: &str, bytes: &[u8]) -> live::index::NewItem {
    live::index::NewItem {
        kind: GHOST,
        name: name.into(),
        file: hash_of(bytes),
        len: bytes.len() as u64,
        source: None,
        ghost: None,
        on: Some("sta/easy/0".into()),
        look: Some(serde_json::json!({ "skin": 1 })),
    }
}

/// What the live version has written opens here, byte for byte as it is: no file is touched, not even the list.
#[test]
fn a_library_of_the_live_version_opens_unchanged() {
    use live::store::Store as _;
    let place = Place::new("bin-live");
    let mut f = old(&place);
    let save = live::index::NewItem {
        kind: SAVE,
        source: Some("0123456789abcdef".into()),
        on: None,
        look: None,
        ..old_item("Summer", b"a save")
    };
    let game = live::index::NewItem {
        kind: GAME,
        source: None,
        ..save.clone()
    };
    let game = live::index::NewItem {
        file: hash_of(b"the game"),
        len: 8,
        ..game
    };
    let mut change = |new: live::index::NewItem, bytes: &[u8]| {
        let done = f.change(&live::index::Edit::Keep(new), bytes);
        done.map(drop).expect("keeps");
    };
    change(game, b"the game");
    change(save, b"a save");
    change(old_item("Drive 1", A), A);
    let keep = live::index::Setting::Keep(true);
    f.choose(&keep).expect("chooses");
    let read = |place: &Place| -> Vec<(String, Vec<u8>)> {
        let names = place.files().into_iter();
        let one = |n: String| (n.clone(), fs::read(place.0.join(&n)).expect("reads"));
        names.map(one).collect()
    };
    let before = read(&place);
    let found = ok(place.open().load());
    assert!(!found.remade && found.index.items.len() == 3 && found.index.binned().count() == 0);
    assert_eq!(found.index.items[2].name, "Drive 1");
    assert!(read(&place) == before, "looking has changed something");
    // And written again without a bin, it is still what that version writes.
    let json = String::from_utf8(found.index.to_json()).expect("text");
    let theirs = before.iter().find(|f| f.0 == LIST).expect("a list");
    assert_eq!(json.as_bytes(), theirs.1);
}

/// The live version opens a folder with a full bin and does everything there that it can. The bin has the same things after each of it, and
/// they look as they did.
#[test]
fn the_live_version_destroys_nothing_in_the_bin() {
    use live::index::Edit as Old;
    use live::store::Store as _;
    let bin = |place: &Place| -> Vec<(String, String)> {
        let items = is_whole(place, "the bin");
        let there = items.iter().filter(|i| i.is_in_bin());
        there
            .map(|i| (i.name.clone(), i.own_file().to_owned()))
            .collect()
    };
    let place = Place::new("bin-live-both");
    begin(&place, false);
    let before = bin(&place);
    assert_eq!(before, [("B".into(), hash_of(B))]);
    let mut f = old(&place);
    let found = f.load().map(|f| (f.index, f.remade)).expect("reads");
    assert!(
        !found.1 && found.0.items.len() == 2,
        "to them it is a list as any"
    );
    // It has the ghost on its track, and thinks that it is kept. It forgets it, as the button does; renames it, and gives it other looks.
    let (id, file) = ("gf2".to_owned(), hash_of(B));
    let forget = |id: &str, file: &str| Old::Forget {
        id: id.into(),
        file: file.into(),
    };
    let there = found.0.items.iter().find(|i| i.id == id).expect("there");
    assert_ne!(there.file, file);
    assert!(f.change(&forget(&id, &file), &[]).is_err());
    let rename = Old::Rename {
        id: id.clone(),
        file: file.clone(),
        name: "Other".into(),
    };
    assert!(f.change(&rename, &[]).is_err());
    assert!(
        f.read(&file, B.len() as u64).is_err(),
        "it does not find it"
    );
    f.load().map(drop).expect("reads");
    let looks = |place: &Place| -> Vec<Option<serde_json::Value>> {
        let items = ok(place.open().load()).index.items;
        // Where they are from is no matter of that version either, and stays.
        let ours = items.iter().filter(|i| i.name != "B there");
        assert!(ours.clone().all(|i| i.from.as_deref() == Some("drive")));
        items.into_iter().map(|i| i.look).collect()
    };
    let was = looks(&place);
    assert!(was.len() == 2 && was.iter().all(Option::is_some));
    let paint = |skin: u8| {
        Old::Look(vec![(
            file.clone(),
            Some(serde_json::json!({ "skin": skin })),
        )])
    };
    f.change(&paint(7), &[]).map(drop).expect("leaves it out");
    assert_eq!(looks(&place), was, "that of the bin has its own looks");
    assert_eq!(bin(&place), before);
    // It keeps the same file as something new, and forgets that for good. Ctrl+Z of keeping it is the same.
    let index = f
        .change(&Old::Keep(old_item("B there", B)), B)
        .expect("keeps");
    assert_eq!(index.items.len(), 3);
    assert_eq!(bin(&place), before);
    f.change(&paint(7), &[]).map(drop).expect("paints");
    let now = looks(&place);
    assert_eq!(now[..2], was, "only the one in the library is painted");
    assert_eq!(now[2], Some(serde_json::json!({ "skin": 7 })));
    let new = index.items.last().expect("the new one").clone();
    // Moved here, too: both rows stay, and deleting one leaves the other whole, in both orders.
    for first in [0, 1] {
        let copy = Place::new("bin-live-copy");
        fs::create_dir_all(copy.0.join(FILES)).expect("a folder");
        for name in place.files() {
            fs::copy(place.0.join(&name), copy.0.join(&name)).expect("copies");
        }
        let mut now = copy.open();
        let index = ok(to_bin(&mut now, vec![(new.id.clone(), new.file.clone())]));
        let twice: Vec<Meant> = index
            .binned()
            .filter(|i| i.own_file() == file)
            .map(Item::meant)
            .collect();
        assert_eq!(twice.len(), 2);
        ok(delete(&mut now, vec![twice[first].clone()]));
        assert_eq!(bin(&copy).len(), 1);
        let back = ok(put_back(&mut now, vec![twice[1 - first].clone()]));
        assert_eq!(
            back.with_file(&file).map(|i| &i.id),
            Some(&twice[1 - first].0)
        );
        assert_eq!(ok(now.read(&file, B.len() as u64)), B);
    }
    f.change(&forget(&new.id, &new.file), &[])
        .map(drop)
        .expect("forgets");
    assert_eq!(bin(&place), before);
    assert!(looks(&place).iter().all(Option::is_some), "still");
    // A list that it finds damaged, and makes again: the bin is not on it. Here it is there again, without the names.
    for damage in [&b"{"[..], b""] {
        fs::write(place.0.join(LIST), damage).expect("writes");
        let found = f.load().expect("makes it again");
        assert!(found.remade && found.index.items.len() == 1);
        let again = bin(&place);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].1, file);
        let index = ok(place.open().load()).index;
        assert_eq!(index.binned().next().map(Item::how), Some(how::FOUND));
    }
    // Everything forgotten there: nothing is left, neither a name nor a hash.
    let found = f.load().expect("reads");
    assert_eq!(found.index.items.len(), 2);
    f.clear().expect("forgets");
    assert_eq!(place.files(), [LOCK, MARK]);
}

/// The live version starts after each single step of ours, before we do.
#[test]
fn the_live_version_comes_in_between() {
    use live::store::Store as _;
    for no_links in [false, true] {
        for (label, shared, call, keeps_both) in CALLS {
            for steps in 0.. {
                let place = Place::new(&format!("bin-live-cut-{no_links}"));
                let index = begin(&place, shared);
                let mut f = place.open();
                f.has_no_links = no_links;
                f.dies_after = Some(steps);
                let done = call(&mut f, &index).is_ok() && !f.is_dead;
                old(&place).load().map(drop).expect("reads");
                let what = format!("{label}, no links {no_links}, {steps} steps");
                let items = is_whole(&place, &what);
                assert!(
                    !keeps_both || has_both(&items),
                    "{what}: {:?}",
                    seen(&items)
                );
                if done {
                    break;
                }
            }
        }
    }
}

/// Lists as long as they get, written and read by both.
#[test]
fn long_lists_go_there_and_back() {
    use live::store::Store as _;
    for (things, name) in [(1001, 5), (2900, 700)] {
        let place = Place::new("bin-long");
        let mut f = place.open();
        ok(keep(&mut f, "A", A));
        // Without a file for each: only the list counts here.
        let mut list: serde_json::Value =
            serde_json::from_slice(&fs::read(f.list()).expect("reads")).expect("JSON");
        let items = list["items"].as_array_mut().expect("things");
        for n in 0..things {
            let mut item = items[0].clone();
            item["id"] = format!("gf{}", n + 10).into();
            item["name"] = "x".repeat(name).into();
            item["kind"] = "deleted_ghost".into();
            let was = hash_of(format!("{n}").as_bytes());
            item["file"] = bin_name(&was).into();
            item["bin"] =
                serde_json::json!({ "since": 1, "how": "moved", "by": "person", "was": was });
            items.push(item);
        }
        fs::write(f.list(), serde_json::to_vec_pretty(&list).expect("JSON")).expect("writes");
        let mb = fs::metadata(f.list()).expect("there").len();
        let index = ok(f.load()).index;
        assert_eq!(index.items.len(), things + 1, "{mb} bytes");
        // The live version reads it, changes something, and nothing is lost by that.
        let mut then = old(&place);
        let found = then.load().expect("reads");
        assert!(
            !found.remade && found.index.items.len() == things + 1,
            "{mb} bytes"
        );
        let rename = live::index::Edit::Rename {
            id: "gf1".into(),
            file: hash_of(A),
            name: "There".into(),
        };
        then.change(&rename, &[]).map(drop).expect("renames");
        let now = ok(f.load());
        assert!(!now.remade && now.index.items[1..] == index.items[1..]);
        assert_eq!(now.index.items[0].name, "There");
        // Too long for one more, but not for the way into the bin.
        let more = keep(&mut f, "New", NEW).map(drop);
        assert_eq!(
            more,
            if mb > 3_500_000 {
                Err(Trouble::TooMany)
            } else {
                Ok(())
            },
            "{mb} bytes"
        );
        ok(to_bin(&mut f, vec![("gf1".into(), hash_of(A))]));
        assert!(!then.load().expect("reads").remade);
    }
}

/// "Forget everything" takes the bin along, also what is on no list. Without a real lock nothing that looks lost is touched, or taken in.
#[test]
fn everything_is_forgotten_with_the_bin() {
    let place = Place::new("bin-everything");
    begin(&place, true);
    let stray = bin_name(&hash_of(NEW));
    let put = || fs::write(place.0.join(FILES).join(&stray), NEW).expect("writes");
    put();
    let mut f = place.open();
    let index = ok(f.read_list()).index;
    let mut lock = ok(f.lock());
    lock.is_real = false;
    assert!(f.tidy(&index, &lock).is_empty() && stored(&place).contains(&stray));
    drop(lock);
    assert_eq!(ok(f.load()).index.binned().count(), 3, "found again");
    fs::write(f.list(), index.to_json()).expect("writes");
    put();
    ok(f.clear());
    assert_eq!(place.files(), [LOCK, MARK]);
}

/// The live version writes back only what it knows of a ghost: the retries of a platform drive are gone from the list then, but not from its file, and they
/// come back into the list, also for what is in the bin. This version keeps what it does not know.
#[test]
fn retries_come_back_after_the_live_version() {
    use super::super::ghost::Facts;
    use live::index::Edit as Old;
    use live::store::Store as _;
    let place = Place::new("bin-live-retries");
    let facts = |retries| {
        let more = serde_json::json!({ "stars": 5 });
        Facts {
            time: 4096 * 88,
            laps: 1,
            checkpoints: 4,
            start: [1, 2, 3],
            track: Some(super::super::ghost::Print([7; 20])),
            retries,
            kind: None,
            own: None,
            // Any number: it only has to come along.
            going: retries,
            more: more.as_object().expect("a map").clone(),
        }
    };
    let mut f = place.open();
    for (name, bytes, retries) in [("A", A, 2), ("B", B, 3)] {
        let new = NewItem {
            ghost: Some(facts(Some(retries))),
            ..ghost(name, bytes)
        };
        ok(f.change(&Edit::Keep(new), bytes));
    }
    let index = ok(f.load()).index;
    let b = meant(&index, &index.items[1].id);
    ok(to_bin(&mut f, vec![b]));
    let listed = |place: &Place| -> Vec<Facts> {
        let items = ok(place.open().load()).index.items;
        items.into_iter().map(|i| i.ghost.expect("facts")).collect()
    };
    assert_eq!(listed(&place), [facts(Some(2)), facts(Some(3))]);
    // Whatever this one changes, the rest stays.
    let (id, file) = meant(&index, &index.items[0].id);
    let name = "Other".to_owned();
    let rename = Edit::Rename {
        id: id.clone(),
        file: file.clone(),
        name,
    };
    ok(f.change(&rename, &[]));
    assert_eq!(listed(&place), [facts(Some(2)), facts(Some(3))]);
    // The other one only renames something, and writes the whole list for that.
    let mut site = old(&place);
    site.load().map(drop).expect("reads");
    let rename = Old::Rename {
        id,
        file: file.clone(),
        name: "Old".into(),
    };
    site.change(&rename, &[]).map(drop).expect("renames");
    let bare = Facts {
        more: serde_json::Map::new(),
        ..facts(None)
    };
    assert_eq!(listed(&place), [bare.clone(), bare.clone()]);
    is_whole(&place, "after the live version");
    // One that nobody has read stays as it is.
    let known = vec![(file, knows(2)), (hash_of(NEW), knows(9))];
    ok(f.change(&Edit::Know(known), &[]));
    let two = Facts {
        retries: Some(2),
        going: Some(2),
        ..bare.clone()
    };
    assert_eq!(listed(&place), [two, bare]);
    ok(f.change(&Edit::Know(vec![(hash_of(B), knows(3))]), &[]));
    let both: Vec<_> = listed(&place).into_iter().map(|f| f.known()).collect();
    assert_eq!(both, [knows(2), knows(3)], "in the bin, too");
    is_whole(&place, "with the retries again");
}

/// What a file of a platform drive says.
fn knows(retries: u32) -> crate::library::ghost::Learnt {
    crate::library::ghost::Learnt {
        retries: Some(retries),
        going: Some(retries),
        ..Default::default()
    }
}
