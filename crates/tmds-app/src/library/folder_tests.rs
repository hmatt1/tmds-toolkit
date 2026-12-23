//! The folder, alone and as the app's worker uses it: interrupted anywhere, by several windows at once, and beside files of others.

use super::super::index::GAME;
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

fn thing(kind: &'static str, bytes: &[u8]) -> NewItem {
    NewItem {
        kind,
        name: "a thing".into(),
        file: hash_of(bytes),
        len: bytes.len() as u64,
    }
}

fn names(index: &Index) -> Vec<&str> {
    index.items.iter().map(|i| i.file.as_str()).collect()
}

fn ok<T>(answer: Answer<T>) -> T {
    answer.unwrap_or_else(|e| panic!("{e:?}"))
}

/// The same for every store.
fn behaves(store: &mut dyn Store, again: &mut dyn FnMut() -> Box<dyn Store>) {
    assert!(ok(store.load()).index.items.is_empty());
    let (a, b) = (thing(GAME, b"the game"), thing("save", b"a save"));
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
    // Once more is no mistake, and another thing is not meant.
    assert_eq!(ok(store.forget(&game.id, &game.file)).items.len(), 1);
    assert_eq!(ok(store.forget("s2", &game.file)).items.len(), 1);

    ok(store.clear());
    assert!(ok(again().load()).index.items.is_empty());
    assert_eq!(store.read(&b.file, b.len), Err(Trouble::Damaged));
    ok(store.clear());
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

/// Looking leaves no trace, and "Forget everything" only the empty lock.
#[test]
fn nothing_is_made_before_something_is_kept() {
    let place = Place::new("trace");
    let mut f = place.open();
    ok(f.load());
    ok(f.clear());
    assert!(!place.0.exists());
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    ok(f.clear());
    assert_eq!(place.files(), [LOCK]);
    assert_eq!(fs::read(place.0.join(LOCK)).expect("the lock"), b"");
}

/// Ends the program after each single step of each call. The next start finds the old state or the new one, and tidies up.
#[test]
fn interrupted_anywhere_it_is_the_old_or_the_new_state() {
    type Call = fn(&mut Folder) -> Answer<()>;
    let calls: [(&str, Call, usize, usize); 4] = [
        (
            "first",
            |f| f.keep(&thing(GAME, b"new one"), b"new one").map(drop),
            0,
            1,
        ),
        (
            "another",
            |f| f.keep(&thing("save", b"new one"), b"new one").map(drop),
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
                ok(f.keep(&thing("save", b"beside it"), b"beside it"));
            }
            f.dies_after = Some(steps);
            let done = call(&mut f).is_ok();
            drop(f);

            let mut f = place.open();
            let found = ok(f.load());
            let items = found.index.items.len();
            let what = format!("{label} after {steps} steps: {:?}", place.files());
            assert!(items == before || items == after, "{items}, {what}");
            assert!(!found.remade, "{what}");
            old += usize::from(items == before);
            new += usize::from(items == after);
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
            assert!(
                !place.files().iter().any(|n| n.ends_with(".part")),
                "{what}"
            );
            // And it goes on as if nothing had happened.
            ok(f.keep(&thing("save", b"later"), b"later"));
            assert_eq!(ok(f.load()).index.items.len(), items + 1, "{what}");
            if done {
                assert_eq!(items, after, "{what}");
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
    // Steps: four to write the list, then the removal.
    f.dies_after = Some(4);
    assert!(f.forget(&game.id, &game.file).is_err());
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
        // A hash, but not of what is in it.
        format!("{FILES}/{}", "a".repeat(40)),
        format!("{FILES}/{}", hash_of(b"in capitals").to_uppercase()),
        format!("{FILES}/{}.bin", "b".repeat(40)),
        "more/library.json".into(),
    ];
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
    ok(f.keep(&thing(GAME, b"the game"), b"the game"));
    ok(f.clear());
    still("forgetting everything");
    let mut want = others.to_vec();
    want.push(LOCK.into());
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
                    let new = thing("save", bytes.as_bytes());
                    let index = ok(f.keep(&new, bytes.as_bytes()));
                    // Every third is forgotten again.
                    if n % 3 == 0 {
                        let mine = index.items.iter().find(|i| i.file == new.file);
                        let id = mine.expect("just kept").id.clone();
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

/// The same with another process: this test starts itself again.
#[test]
fn another_process_waits_for_its_turn() {
    const CHILD: &str = "TMDS_LIBRARY_TEST_CHILD";
    let work = |f: &mut Folder, who: &str| {
        for n in 0..20 {
            let bytes = format!("{who} {n}");
            ok(f.keep(&thing("save", bytes.as_bytes()), bytes.as_bytes()));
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
    let second = place.open().keep(&thing("save", b"y"), b"y").map(drop);
    assert_eq!(second, Err(Trouble::Busy));
    assert!(start.elapsed() < PATIENCE * 2);
    drop(held);
    ok(place.open().keep(&thing("save", b"y"), b"y"));
}

#[test]
fn a_newer_library_is_left_alone() {
    let place = Place::new("newer");
    let mut f = place.open();
    ok(f.keep(&thing(GAME, b"x"), b"x"));
    let newer = r#"{"format":"tmds-library","version":2,"things":[]}"#;
    fs::write(f.list(), newer).expect("writes");
    let before = place.files();
    assert_eq!(f.load().map(drop), Err(Trouble::Newer));
    assert_eq!(
        f.keep(&thing("save", b"y"), b"y").map(drop),
        Err(Trouble::Newer)
    );
    assert_eq!(
        f.forget("game1", &hash_of(b"x")).map(drop),
        Err(Trouble::Newer)
    );
    assert_eq!(f.clear(), Err(Trouble::Newer));
    assert_eq!(place.files(), before);
    assert_eq!(fs::read_to_string(f.list()).expect("the list"), newer);
}

#[test]
fn a_damaged_list_is_made_again() {
    let save = crate::test_saves::Image::default().build();
    for damage in [&b""[..], b"{", b"\0\0\0\0", b"[1]"] {
        let place = Place::new("list");
        let mut f = place.open();
        ok(f.keep(&thing("save", &save), &save));
        ok(f.keep(&thing("other", b"something"), b"something"));
        fs::write(f.list(), damage).expect("writes");
        let found = ok(f.load());
        assert!(found.remade);
        let mut kinds: Vec<&str> = found.index.items.iter().map(|i| i.kind.as_str()).collect();
        kinds.sort_unstable();
        assert_eq!(kinds, ["other", "save"]);
        let again = ok(f.load());
        assert!(
            !again.remade && again.index == found.index,
            "once is enough"
        );
    }
}

/// Another program's `library.json`, in a folder that somebody has chosen: it is not ours to make again, nor to remove.
#[test]
fn a_list_of_somebody_else_is_left_alone() {
    for theirs in [
        r#"{"books":["one","two"]}"#,
        "not even JSON",
        r#"{"format":"calibre","version":1}"#,
    ] {
        let place = Place::new("theirs");
        fs::create_dir_all(&place.0).expect("a folder");
        let mut f = place.open();
        fs::write(f.list(), theirs).expect("writes");
        assert_eq!(f.load().map(drop), Err(Trouble::Refused));
        assert_eq!(
            f.keep(&thing(GAME, b"x"), b"x").map(drop),
            Err(Trouble::Refused)
        );
        assert_eq!(f.clear(), Err(Trouble::Refused));
        assert_eq!(fs::read_to_string(f.list()).expect("theirs"), theirs);
        assert_eq!(place.files(), [LIST], "nor is anything of ours put there");
        assert!(!place.0.join(FILES).exists());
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
