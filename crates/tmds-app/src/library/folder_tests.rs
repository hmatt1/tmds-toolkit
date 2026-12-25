//! The folder, alone and as the app's worker uses it: interrupted anywhere, by several windows at once, and beside files of others.

use super::super::index::{GAME, OTHER, SAVE};
use super::super::index::{NewItem, Setting};
use super::super::store::Memory;
use super::*;

/// A folder of its own for one test, with something of somebody else in it.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new(label: &str) -> Self {
        let name = format!("tmds-library-test-{label}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    pub fn open(&self) -> Folder {
        Folder::new(self.0.clone())
    }

    /// All files under it, by their paths.
    pub fn files(&self) -> Vec<String> {
        fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = format!("{prefix}{}", e.file_name().to_string_lossy());
                if e.path().is_dir() {
                    walk(&e.path(), &format!("{name}/"), out);
                } else {
                    out.push(name);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.0, "", &mut out);
        out.sort();
        out
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn thing(kind: &'static str, bytes: &[u8]) -> NewItem {
    NewItem {
        kind,
        name: "a thing".into(),
        file: hash_of(bytes),
        len: bytes.len() as u64,
        source: None,
        ghost: None,
        block: None,
        pack: None,
        on: None,
        look: None,
        from: None,
        by_itself: false,
    }
}

/// The calls by the names that people have for them.
trait Calls: Store {
    fn keep(&mut self, new: &NewItem, bytes: &[u8]) -> Answer<Index> {
        self.change(&Edit::Keep(new.clone()), bytes)
    }
    fn forget(&mut self, id: &str, file: &str) -> Answer<Index> {
        let (id, file) = (id.into(), file.into());
        self.change(&Edit::Forget { id, file }, &[])
    }
    fn replace(&mut self, id: &str, file: &str, new: &NewItem, bytes: &[u8]) -> Answer<Index> {
        let (id, file, new) = (id.into(), file.into(), new.clone());
        let how = super::super::index::how::UPDATED;
        self.change(&Edit::Replace { id, file, new, how }, bytes)
    }
}
impl<S: Store + ?Sized> Calls for S {}

fn names(index: &Index) -> Vec<&str> {
    index.items.iter().map(|i| i.file.as_str()).collect()
}

pub fn ok<T>(answer: Answer<T>) -> T {
    answer.unwrap_or_else(|e| panic!("{e:?}"))
}

/// The same for every store.
fn behaves(store: &mut dyn Store, again: &mut dyn FnMut() -> Box<dyn Store>) {
    assert!(ok(store.load()).index.items.is_empty());
    let (a, b) = (thing(GAME, b"the game"), thing(SAVE, b"a save"));
    ok(store.keep(&a, b"the game"));
    let index = ok(store.keep(&b, b"a save"));
    assert_eq!(names(&index), [a.file.as_str(), &b.file]);
    // The same bytes again.
    assert_eq!(ok(store.keep(&a, b"the game")).items.len(), 2);

    // The next visit.
    let mut next = again();
    let found = ok(next.load());
    assert!(!found.remade && names(&found.index) == [a.file.as_str(), &b.file]);
    assert_eq!(ok(next.read(&a.file, a.len)), b"the game");
    assert_eq!(next.read(&a.file, 3), Err(Trouble::Damaged));
    assert_eq!(next.read(&"0".repeat(40), 3), Err(Trouble::Damaged));

    // Forgotten there, it is gone here.
    let game = found.index.game().expect("the game").clone();
    assert_eq!(names(&ok(next.forget(&game.id, &game.file))), [&b.file]);
    assert_eq!(store.read(&a.file, a.len), Err(Trouble::Damaged));
    // Once more is no mistake. Another thing with this id is not meant, and that is said.
    assert_eq!(ok(store.forget(&game.id, &game.file)).items.len(), 1);
    assert_eq!(
        store.forget("s2", &game.file).map(drop),
        Err(Trouble::Changed)
    );
    // Forgotten there and added again: it is another thing now, and it is not forgotten.
    ok(next.keep(&a, b"the game"));
    assert_eq!(
        store.forget(&game.id, &game.file).map(drop),
        Err(Trouble::Changed)
    );
    assert_eq!(ok(store.read(&a.file, a.len)), b"the game");

    // A newer version takes the old one's place, whose bytes are in the recycle bin.
    let c = thing(SAVE, b"a newer save");
    let index = ok(store.replace("s2", &b.file, &c, b"a newer save"));
    let binned = bin_name(&b.file);
    assert_eq!(names(&index), [&c.file, &binned, &a.file]);
    assert_eq!(ok(next.read(&binned, b.len)), b"a save");
    assert_eq!(index.items[0].id, "s2");
    assert_eq!(ok(next.read(&c.file, c.len)), b"a newer save");
    assert_eq!(next.read(&b.file, b.len), Err(Trouble::Damaged));
    // The other window does not know that yet.
    let d = thing(SAVE, b"another newer one");
    let late = next.replace("s2", &b.file, &d, b"another newer one");
    assert_eq!(late.map(drop), Err(Trouble::Changed));
    assert_eq!(next.read(&d.file, d.len), Err(Trouble::Damaged));
    let rename = Edit::Rename {
        id: "s2".into(),
        file: c.file.clone(),
        name: "Summer".into(),
    };
    assert_eq!(ok(store.change(&rename, &[])).items[0].name, "Summer");
    assert_eq!(ok(again().load()).index.items[0].name, "Summer");
    ok(store.replace("s2", &c.file, &b, b"a save"));

    // The choice is there for the others, and outlives what is forgotten.
    assert!(ok(next.load()).keep);
    ok(store.choose(&Setting::Keep(false)));
    assert!(!ok(next.load()).keep);
    ok(store.clear());
    assert!(!ok(again().load()).keep);
    ok(store.choose(&Setting::Keep(true)));
    assert!(ok(again().load()).keep);
    assert!(ok(again().load()).index.items.is_empty());
    assert_eq!(store.read(&b.file, b.len), Err(Trouble::Damaged));
    // What somebody has chosen for themselves does not outlive it, with the box and without.
    let louder = || Setting::Choices([("sound.volume".to_owned(), Some(1.into()))].into());
    ok(store.choose(&louder()));
    let settings = ok(next.load()).settings;
    assert_eq!(settings["sound"]["volume"], 1);
    ok(store.clear());
    let settings = ok(again().load()).settings;
    assert_eq!((settings.len(), &settings["keep"]), (3, &true.into()));
    // It can be used again.
    assert_eq!(ok(store.keep(&a, b"the game")).items.len(), 1);
}

#[test]
fn both_stores_behave_the_same() {
    let place = Place::new("same");
    behaves(&mut place.open(), &mut || Box::new(place.open()));
    let memory = Memory::default();
    behaves(&mut memory.clone(), &mut || Box::new(memory.clone()));
}

/// Looking leaves no trace, and "Forget everything" only the empty lock and the mark.
#[test]
fn nothing_is_made_before_something_is_kept() {
    let place = Place::new("trace");
    let mut f = place.open();
    ok(f.load());
    ok(f.clear());
    // As it is without a choice.
    ok(f.choose(&Setting::Keep(true)));
    assert!(!place.0.exists());
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    ok(f.clear());
    assert_eq!(place.files(), [LOCK, MARK]);
    assert_eq!(fs::read(place.0.join(LOCK)).expect("the lock"), b"");
    // Nor of settings, if nobody has touched the box. What is as usual makes no file.
    let volume =
        |v: Option<serde_json::Value>| Setting::Choices([("sound.volume".to_owned(), v)].into());
    ok(f.choose(&volume(Some(1.into()))));
    assert!(place.files().contains(&SETTINGS.to_owned()));
    ok(f.clear());
    assert_eq!(place.files(), [LOCK, MARK]);
    let other = Place::new("trace-usual");
    ok(other.open().choose(&volume(None)));
    assert!(!other.0.exists());
}

/// Ends the program after each single step of each call. The next start finds the old state or the new one, and tidies up.
#[test]
fn interrupted_anywhere_it_is_the_old_or_the_new_state() {
    type Call = fn(&mut Folder) -> Answer<()>;
    let calls: [(&str, Call, usize, usize); 5] = [
        (
            "first",
            |f| f.keep(&thing(GAME, b"new one"), b"new one").map(drop),
            0,
            1,
        ),
        (
            "another",
            |f| f.keep(&thing(SAVE, b"new one"), b"new one").map(drop),
            2,
            3,
        ),
        (
            "forget",
            |f| {
                let old = thing(GAME, b"old one");
                f.forget("game1", &old.file).map(drop)
            },
            2,
            1,
        ),
        (
            "replace",
            |f| {
                let old = thing(SAVE, b"beside it");
                f.replace("s2", &old.file, &thing(SAVE, b"new one"), b"new one")
                    .map(drop)
            },
            2,
            3,
        ),
        ("clear", |f| f.clear(), 2, 0),
    ];
    for (label, call, before, after) in calls {
        let mut steps = 0;
        let (mut old, mut new) = (0, 0);
        loop {
            let place = Place::new(&format!("cut-{label}"));
            let mut f = place.open();
            if before > 0 {
                ok(f.keep(&thing(GAME, b"old one"), b"old one"));
                ok(f.keep(&thing(SAVE, b"beside it"), b"beside it"));
            }
            f.dies_after = Some(steps);
            let done = call(&mut f).is_ok() && !f.is_dead;
            drop(f);

            let mut f = place.open();
            let found = ok(f.load());
            let items = found.index.items.len();
            let what = format!("{label} after {steps} steps: {:?}", place.files());
            assert!(items == before || items == after, "{items}, {what}");
            assert!(!found.remade, "{what}");
            // One that was replaced has its old bytes or its new ones.
            let has_new = names(&found.index).contains(&hash_of(b"new one").as_str());
            let is_new = if before == after {
                has_new
            } else {
                items == after
            };
            old += usize::from(!is_new);
            new += usize::from(is_new);
            // Every item is whole, and nothing else is there.
            for i in &found.index.items {
                assert!(f.read(&i.file, i.len).is_ok(), "{what}");
            }
            let mut want: Vec<String> = names(&found.index)
                .iter()
                .map(|n| format!("{FILES}/{n}"))
                .collect();
            want.sort();
            let left: Vec<String> = place
                .files()
                .into_iter()
                .filter(|n| n.contains('/'))
                .collect();
            assert_eq!(left, want, "{what}");
            // Of a mark that was never put there, the half is left until something is kept.
            let halves = |place: &Place| -> Vec<String> {
                let all = place.files().into_iter();
                all.filter(|n| n.ends_with(".part")).collect()
            };
            let is_free = !place.0.join(MARK).exists();
            assert!(halves(&place).is_empty() || is_free, "{what}");
            // And it goes on as if nothing had happened.
            ok(f.keep(&thing(SAVE, b"later"), b"later"));
            assert_eq!(ok(f.load()).index.items.len(), items + 1, "{what}");
            assert_eq!(halves(&place), [""; 0], "{what}");
            if done {
                assert!(is_new, "{what}");
                break;
            }
            steps += 1;
        }
        assert!(
            steps >= 7 && old > 0 && new > 0,
            "{label}: {steps} {old} {new}"
        );
    }
}

/// A damaged file, forgotten, and the program ends before it is removed: it is ours by the list, not by its contents.
#[test]
fn a_damaged_file_is_removed_the_next_time() {
    let place = Place::new("damaged");
    let mut f = place.open();
    let index = ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    let game = index.items[0].clone();
    let path = ok(f.file(&game.file));
    fs::write(&path, b"the gone").expect("writes");
    assert_eq!(f.read(&game.file, game.len), Err(Trouble::Damaged));
    assert_eq!(ok(f.load()).index.items.len(), 1, "it is still listed");
    // Steps: one when the lock is there, four to write the list, then the removal.
    f.dies_after = Some(5);
    let _ = f.forget(&game.id, &game.file);
    assert!(f.is_dead);
    fs::write(&path, b"the gone").expect("writes");
    let mut f = place.open();
    let index = ok(f.load()).index;
    assert!(index.items.is_empty() && index.gone.is_empty() && !path.exists());
    // Its hash is nowhere either.
    let list = fs::read_to_string(place.0.join(LIST)).expect("the list");
    assert!(!list.contains(&game.file), "{list}");
    // Kept again, a damaged one is repaired.
    ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    fs::write(&path, b"the").expect("writes");
    ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    assert_eq!(ok(f.read(&game.file, game.len)), b"the game");
}

/// A file that cannot be read this time is not damaged, whatever the reason: it is healthy the next time.
#[test]
fn what_cannot_be_read_is_not_called_damaged() {
    let place = Place::new("unreadable");
    let mut f = place.open();
    let item = ok(f.keep(&thing(SAVE, b"a save"), b"a save")).items[0].clone();
    let path = ok(f.file(&item.file));
    // Windows does not let others read what is locked. Elsewhere a lock is only a sign.
    if cfg!(windows) {
        let other = File::options().write(true).open(&path).expect("opens");
        other.lock().expect("locks");
        assert_eq!(f.read(&item.file, item.len), Err(Trouble::Refused));
        drop(other);
        assert_eq!(ok(f.read(&item.file, item.len)), b"a save");
    }
    // Something that cannot be read at all.
    fs::remove_file(&path).expect("removes");
    fs::create_dir(&path).expect("a folder");
    assert_eq!(f.read(&item.file, item.len), Err(Trouble::Refused));
}

/// The list is damaged or missing, and one of the files cannot be read just then: another program has it. Then no list is made without it, and
/// above all it is not tidied away as something that nobody knows.
/// Somebody else reads the settings just when they are to be written, as virus scanners do: they are written a moment later.
#[cfg(windows)]
#[test]
fn a_scanner_does_not_lose_a_choice() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = Place::new("scanner");
    let mut store = place.open();
    let choice =
        |name: &str, v: serde_json::Value| Setting::Choices([(name.to_owned(), Some(v))].into());
    ok(store.choose(&choice("smooth", true.into())));
    // For reading only: nobody may replace it in the meantime.
    let settings = place.0.join("settings.json");
    let scanner = File::options().read(true).share_mode(1).open(&settings);
    let scanner = scanner.expect("opens");
    let done = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(scanner);
    });
    ok(store.choose(&choice("sound.volume", 0.4.into())));
    done.join().expect("lets go");
    let now = fs::read_to_string(&settings).expect("reads");
    assert!(now.contains("0.4"), "{now}");
}

/// Whoever is there, whoever has gone in good order, and whoever has crashed.
#[test]
fn the_note_tells_a_crash_from_everything_else() {
    let place = Place::new("opening");
    let note = || Opening::new(place.0.clone());
    let file = place.0.join("opening");
    // Nothing is made where nothing is kept.
    let mut a = note();
    a.begin();
    assert!(!a.was_left() && !place.0.exists());
    ok(place.open().keep(&thing(OTHER, b"one"), b"one"));
    a.begin();
    assert!(file.exists() && !a.was_left(), "it is ours");
    // Another window, while this one is there.
    let mut b = note();
    assert!(!b.was_left());
    b.begin();
    drop(b);
    assert!(file.exists(), "it is not its own");
    drop(a);
    assert!(!file.exists() && !note().was_left(), "closed");
    let mut a = note();
    a.begin();
    a.end();
    assert!(!file.exists(), "all is well");
    // The window is still there, but shows nothing any more.
    a.begin();
    a.failed();
    drop(a);
    assert!(note().was_left() && !file.exists());
    assert!(!note().was_left(), "it is said once");
    // It crashes.
    let mut a = note();
    let crash = std::thread::spawn(move || {
        a.begin();
        panic!("a crash for the test");
    });
    assert!(crash.join().is_err());
    assert!(note().was_left() && !note().was_left());
}

#[cfg(windows)]
#[test]
fn a_file_that_is_in_use_is_not_left_out_of_a_new_list() {
    for damage in [Some(&b"{"[..]), None] {
        let place = Place::new("in-use");
        let mut f = place.open();
        let item = ok(f.keep(&thing(SAVE, b"a save"), b"a save")).items[0].clone();
        ok(f.keep(&thing(OTHER, b"something"), b"something"));
        match damage {
            Some(bytes) => fs::write(f.list(), bytes).expect("writes"),
            None => fs::remove_file(f.list()).expect("removes"),
        }
        let path = ok(f.file(&item.file));
        let other = File::options().write(true).open(&path).expect("opens");
        other.lock().expect("locks");
        let before = place.files();
        assert_eq!(f.load().map(drop), Err(Trouble::Busy));
        assert_eq!(place.files(), before, "nothing is removed or written");
        drop(other);
        assert_eq!(ok(f.load()).index.items.len(), 2);
        assert_eq!(ok(f.read(&item.file, item.len)), b"a save");
    }
}

/// Files of others stay, whatever is forgotten, also where they look a little like ours.
#[test]
fn files_of_others_stay() {
    let place = Place::new("others");
    let mut f = place.open();
    ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    let others = [
        "notes.txt".to_owned(),
        "library.json.bak".into(),
        ".library.json.part".into(),
        ".library.json.x1.part".into(),
        ".other.json.12-34.part".into(),
        format!("{FILES}/photo.jpg"),
        format!("{FILES}/{}", hash_of(b"in capitals").to_uppercase()),
        format!("{FILES}/{}.bin", "b".repeat(40)),
        "more/library.json".into(),
    ];
    // A hash, but not of what is in it: in our own folder that is most likely something of ours that is damaged. Nobody touches it but whoever forgets
    // everything, as it can hold names.
    let damaged = place.0.join(FILES).join("a".repeat(40));
    fs::write(&damaged, b"in capitals").expect("writes");
    fs::create_dir(place.0.join("more")).expect("a folder");
    for o in &others {
        fs::write(place.0.join(o), b"in capitals").expect("writes");
    }
    let still = |what: &str| {
        for o in &others {
            assert!(place.0.join(o).exists(), "{what}: {o}");
        }
    };
    ok(f.load());
    still("loading");
    let game = ok(f.load()).index.items[0].clone();
    ok(f.forget(&game.id, &game.file));
    still("forgetting one");
    assert!(damaged.exists());
    ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    ok(f.clear());
    still("forgetting everything");
    let mut want = others.to_vec();
    want.extend([LOCK.into(), MARK.into()]);
    want.sort();
    assert_eq!(place.files(), want, "nothing of ours is left");
}

/// Two windows, in threads, keep and forget at the same time. Nothing is lost, and the list is never seen half written.
#[test]
fn windows_do_not_lose_each_others_changes() {
    let place = Place::new("windows");
    let windows = 4;
    std::thread::scope(|s| {
        for w in 0..windows {
            let mut f = place.open();
            s.spawn(move || {
                for n in 0..12 {
                    let bytes = format!("window {w}, thing {n}");
                    let new = thing(SAVE, bytes.as_bytes());
                    let index = ok(f.keep(&new, bytes.as_bytes()));
                    // Every third is forgotten again.
                    if n % 3 == 0 {
                        let mine = index.items.iter().find(|i| i.file == new.file);
                        let id = mine.expect("just stored").id.clone();
                        ok(f.forget(&id, &new.file));
                    }
                    assert!(!ok(f.load()).remade);
                }
            });
        }
    });
    let mut f = place.open();
    let index = ok(f.load()).index;
    assert_eq!(index.items.len(), windows * 8);
    for i in &index.items {
        ok(f.read(&i.file, i.len));
    }
    let mut ids: Vec<&String> = index.items.iter().map(|i| &i.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), windows * 8);
}

/// Windows that keep their first thing at the same moment make the folder together.
#[test]
fn windows_make_the_folder_together() {
    for _ in 0..30 {
        let place = Place::new("together");
        std::thread::scope(|s| {
            for w in 0..4 {
                let mut f = place.open();
                s.spawn(move || {
                    let bytes = [w];
                    ok(f.keep(&thing(SAVE, &bytes), &bytes));
                    ok(f.load());
                });
            }
        });
        assert_eq!(ok(place.open().load()).index.items.len(), 4);
    }
}

/// The same with another process: this test starts itself again.
#[test]
fn another_process_waits_for_its_turn() {
    const CHILD: &str = "TMDS_LIBRARY_TEST_CHILD";
    let work = |f: &mut Folder, who: &str| {
        for n in 0..20 {
            let bytes = format!("{who} {n}");
            ok(f.keep(&thing(SAVE, bytes.as_bytes()), bytes.as_bytes()));
        }
    };
    if let Some(dir) = std::env::var_os(CHILD) {
        return work(&mut Folder::new(dir.into()), "child");
    }
    let place = Place::new("process");
    let me = std::env::current_exe().expect("this program");
    let mut child = std::process::Command::new(me)
        .args([
            "--exact",
            "library::folder::tests::another_process_waits_for_its_turn",
        ])
        .env(CHILD, &place.0)
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("starts");
    work(&mut place.open(), "parent");
    assert!(child.wait().expect("ends").success());
    assert_eq!(ok(place.open().load()).index.items.len(), 40);
}

#[test]
fn a_window_that_never_lets_go_is_not_waited_for_forever() {
    let place = Place::new("held");
    let mut f = place.open();
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    let held = ok(f.lock());
    let start = Instant::now();
    let second = place.open().keep(&thing(SAVE, b"y"), b"y").map(drop);
    assert_eq!(second, Err(Trouble::Busy));
    assert!(start.elapsed() < PATIENCE * 2);
    drop(held);
    ok(place.open().keep(&thing(SAVE, b"y"), b"y"));
}

#[test]
fn a_newer_library_is_left_alone() {
    let place = Place::new("newer");
    let mut f = place.open();
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    let newer = r#"{"format":"tmds-library","version":2,"things":[]}"#;
    fs::write(f.list(), newer).expect("writes");
    let before = place.files();
    // Nor does our mark come into a folder that has none.
    fs::remove_file(place.0.join(MARK)).expect("removes");
    let before = before.into_iter().filter(|n| n != MARK).collect::<Vec<_>>();
    assert_eq!(f.load().map(drop), Err(Trouble::Newer));
    assert_eq!(
        f.keep(&thing(SAVE, b"y"), b"y").map(drop),
        Err(Trouble::Newer)
    );
    assert_eq!(
        f.forget("game1", &hash_of(b"x")).map(drop),
        Err(Trouble::Newer)
    );
    assert_eq!(f.clear(), Err(Trouble::Newer));
    assert_eq!(f.choose(&Setting::Keep(false)), Err(Trouble::Newer));
    assert_eq!(place.files(), before);
    assert_eq!(fs::read_to_string(f.list()).expect("the list"), newer);
}

#[test]
fn a_damaged_list_is_made_again() {
    let save = crate::test_saves::Image::default().build();
    for damage in [&b""[..], b"{", b"\0\0\0\0", b"[1]"] {
        let place = Place::new("list");
        let mut f = place.open();
        ok(f.keep(&thing(SAVE, &save), &save));
        ok(f.keep(&thing(OTHER, b"something"), b"something"));
        fs::write(f.list(), damage).expect("writes");
        let found = ok(f.load());
        assert!(found.remade);
        let mut kinds: Vec<&str> = found.index.items.iter().map(|i| i.kind.as_str()).collect();
        kinds.sort_unstable();
        assert_eq!(kinds, [OTHER, SAVE]);
        let again = ok(f.load());
        assert!(
            !again.remade && again.index == found.index,
            "once is enough"
        );
    }
}

/// Another program's things, in a folder that happens to be called as ours: nothing is read as ours, made or removed, whatever is
/// asked for. The last one keeps its files as we do, named after their contents.
#[test]
fn the_folder_of_somebody_else_is_left_alone() {
    let stored = format!("{FILES}/{}", hash_of(b"theirs"));
    for (theirs, text) in [
        (LIST, r#"{"books":["one","two"]}"#),
        (LIST, "not even JSON"),
        (LIST, r#"{"format":"calibre","version":1}"#),
        (LIST, r#"{"about":"tmds-library","version":1}"#),
        ("notes.txt", "mine"),
        (MARK, "Shopping list"),
        (&stored, "theirs"),
    ] {
        let place = Place::new("theirs");
        fs::create_dir_all(place.0.join(FILES)).expect("folders");
        fs::write(place.0.join(theirs), text).expect("writes");
        let mut f = place.open();
        assert_eq!(f.load().map(drop), Err(Trouble::Refused), "{theirs}");
        let kept = f.keep(&thing(GAME, b"x"), b"x");
        assert_eq!(kept.map(drop), Err(Trouble::Refused));
        let hash = hash_of(b"theirs");
        assert_eq!(f.forget("s1", &hash).map(drop), Err(Trouble::Refused));
        assert_eq!(f.clear(), Err(Trouble::Refused));
        assert_eq!(f.choose(&Setting::Keep(false)), Err(Trouble::Refused));
        assert_eq!(place.files(), [theirs], "nor is anything of ours there");
        assert_eq!(
            fs::read_to_string(place.0.join(theirs)).expect("theirs"),
            text
        );
    }
}

/// `TMDS_LIBRARY_DIR` can name any folder. Ours is a folder of its own in it, so what is beside it is out of reach.
#[test]
fn a_chosen_folder_gets_one_of_our_own() {
    let place = Place::new("chosen");
    let root = chosen_place(&place.0).expect("a place");
    assert_eq!(root, place.0.join("tmds-toolkit-library"));
    // A store that names its files as we do, even with a list of ours in it.
    let theirs = [LIST.to_owned(), format!("{FILES}/{}", hash_of(b"theirs"))];
    fs::create_dir_all(place.0.join(FILES)).expect("folders");
    fs::write(place.0.join(&theirs[0]), Index::default().to_json()).expect("writes");
    fs::write(place.0.join(&theirs[1]), b"theirs").expect("writes");
    let mut f = Folder::new(root);
    assert!(ok(f.load()).index.items.is_empty());
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    ok(f.load());
    ok(f.clear());
    let left = place.files();
    assert!(theirs.iter().all(|t| left.contains(t)), "{left:?}");
    assert_eq!(left.len(), 4, "{left:?}");
    // A relative one does not move with the folder the app is in.
    let relative = chosen_place(Path::new("somewhere")).expect("a place");
    assert!(relative.is_absolute() && relative.ends_with("somewhere/tmds-toolkit-library"));
}

/// The mark says whose the folder is. Without it, a list of ours does; without both, nothing is made of the files.
#[test]
fn a_missing_list_is_made_again_only_where_our_mark_is() {
    let place = Place::new("mark");
    let mut f = place.open();
    ok(f.keep(&thing(SAVE, b"a save"), b"a save"));
    let mark = place.0.join(MARK);
    let says = fs::read_to_string(&mark).expect("the mark");
    assert!(says.starts_with(MARK_BEGINS) && says.contains("delete this folder"));
    fs::remove_file(f.list()).expect("removes");
    assert_eq!(ok(f.load()).index.items.len(), 1);
    assert!(f.list().exists());
    // Somebody has tidied up: it is there again.
    fs::remove_file(&mark).expect("removes");
    assert_eq!(ok(f.load()).index.items.len(), 1);
    assert!(mark.exists());
    fs::remove_file(&mark).expect("removes");
    fs::remove_file(f.list()).expect("removes");
    let before = place.files();
    assert_eq!(f.load().map(drop), Err(Trouble::Refused));
    assert_eq!(place.files(), before);
}

/// "Forgotten" is said only when it is true. Here something is in the way that cannot be removed like a file.
#[test]
fn what_cannot_be_removed_is_not_forgotten() {
    for everything in [false, true] {
        let place = Place::new("left");
        let mut f = place.open();
        let item = ok(f.keep(&thing(SAVE, b"a save"), b"a save")).items[0].clone();
        let path = ok(f.file(&item.file));
        fs::remove_file(&path).expect("removes");
        fs::create_dir(&path).expect("a folder");
        let done = if everything {
            f.clear()
        } else {
            f.forget(&item.id, &item.file).map(drop)
        };
        assert_eq!(done, Err(Trouble::Left));
        // It is off the list, which still knows that there is something to do.
        let index = ok(f.load()).index;
        assert!(index.items.is_empty() && index.gone == [item.file.clone()]);
        fs::remove_dir(&path).expect("removes");
        fs::write(&path, b"a save").expect("writes");
        assert!(ok(f.load()).index.gone.is_empty() && !path.exists());
    }
}

/// On a disk without any room the list cannot be written first. What is to be forgotten makes the room.
#[test]
fn a_full_disk_does_not_stop_forgetting() {
    let place = Place::new("full");
    let mut f = place.open();
    let index = ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    let game = index.items[0].clone();
    ok(f.keep(&thing(SAVE, b"a save"), b"a save"));
    f.room_for = Some(0);
    let index = ok(f.forget(&game.id, &game.file));
    assert!(index.items.len() == 1 && index.gone.is_empty());
    assert!(!ok(f.file(&game.file)).exists());
    let old = index.items[0].clone();
    // A newer version does not fit, or the list with it does not: the old one is still whole, and nothing of the new one is left.
    let new = thing(SAVE, b"a newer save");
    for fits in [0, 1] {
        f.room_for = Some(fits);
        let done = f.replace(&old.id, &old.file, &new, b"a newer save");
        assert_eq!(done.map(drop), Err(Trouble::Full));
        assert_eq!(ok(f.read(&old.file, old.len)), b"a save");
        assert!(!ok(f.file(&new.file)).exists());
        assert_eq!(names(&ok(f.read_list()).index), [&old.file]);
    }
    f.room_for = Some(0);
    ok(f.clear());
    assert_eq!(place.files(), [LOCK, MARK]);
    // Nothing can be removed, so there is no room: that is the reason, and it is still there.
    f.room_for = None;
    let item = ok(f.keep(&thing(SAVE, b"a save"), b"a save")).items[0].clone();
    let path = ok(f.file(&item.file));
    fs::remove_file(&path).expect("removes");
    fs::create_dir(&path).expect("a folder");
    f.room_for = Some(0);
    let done = f.forget(&item.id, &item.file).map(drop);
    assert_eq!(done, Err(Trouble::Full));
    f.room_for = None;
    assert_eq!(ok(f.load()).index.items.len(), 1);
}

/// Without a real lock another window may be in the middle of something, so nothing that looks left over is removed.
#[test]
fn without_a_real_lock_nothing_is_tidied() {
    let place = Place::new("lockless");
    let mut f = place.open();
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    let other = thing(SAVE, b"on its way");
    let files = place.0.join(FILES);
    let half = files.join(format!(".{}.1-2.part", other.file));
    fs::write(&half, b"on its").expect("writes");
    fs::write(files.join(&other.file), b"on its way").expect("writes");
    let index = ok(f.read_list()).index;
    let mut lock = ok(f.lock());
    lock.is_real = false;
    f.tidy(&index, &lock);
    assert!(half.exists() && files.join(&other.file).exists());
    lock.is_real = true;
    f.tidy(&index, &lock);
    assert!(!half.exists() && !files.join(&other.file).exists());
}

/// A saved game holds names: other users of the computer cannot read it.
#[cfg(unix)]
#[test]
fn only_this_user_can_read_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let place = Place::new("private");
    let mut f = place.open();
    ok(f.keep(&thing(SAVE, b"x"), b"x"));
    let mode = |p: PathBuf| fs::metadata(p).expect("there").permissions().mode() & 0o777;
    assert_eq!(mode(place.0.clone()), 0o700);
    for name in place.files() {
        assert_eq!(mode(place.0.join(&name)), 0o600, "{name}");
    }
}

/// Where nothing may be written: a file in the folder's place.
#[test]
fn no_place_is_refused() {
    let place = Place::new("refused");
    fs::write(&place.0, b"a file").expect("writes");
    let mut f = place.open();
    assert_eq!(f.load().map(drop), Err(Trouble::Refused));
    assert!(f.keep(&thing(GAME, b"x"), b"x").is_err());
    assert_eq!(fs::read(&place.0).expect("still there"), b"a file");
    fs::remove_file(&place.0).expect("removes");
}

#[test]
fn bytes_that_are_not_what_they_say_are_not_kept() {
    let place = Place::new("wrong");
    let mut f = place.open();
    let mut new = thing(GAME, b"right");
    assert_eq!(f.keep(&new, b"wrong").map(drop), Err(Trouble::Damaged));
    new.file = "../../outside".into();
    assert_eq!(f.keep(&new, b"right").map(drop), Err(Trouble::Damaged));
    assert_eq!(f.read("../../outside", 5), Err(Trouble::Damaged));
    assert!(!place.0.exists());
}

/// This computer's own library is out of reach for tests, whatever they forget to set.
#[test]
fn tests_cannot_reach_the_real_library() {
    let real = system_place().expect("this system has a place");
    assert!(real.is_absolute() && real.ends_with("tmds-toolkit/library"));
    for path in [
        real.clone(),
        real.join("files"),
        real.parent().expect("a folder").to_owned(),
    ] {
        let opened = std::panic::catch_unwind(|| Folder::new(path));
        assert!(opened.is_err(), "it was opened");
    }
}
