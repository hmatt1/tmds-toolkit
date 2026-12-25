//! The tries of trainings in the library: stored, shown on their track, away and back, and out of one library into another.

use tmds_session::made_up;

use super::*;
use crate::library::index::{Edit, Index, Item, MAX_PACK, OTHER, PACK};
use crate::library::{bundle, rules};

const SIZE: [u32; 2] = [1280, 1400];
const STORED: &str = "It is stored on this device.";

fn some(tries: u32) -> Vec<u8> {
    made_up::pack_file(&made_up::ground(), tries)
}

impl App {
    /// The trainings on the list, in the bin or not.
    fn packs(&self) -> Vec<Item> {
        let index = self.app.desk.library.index();
        let all = index.into_iter().flat_map(|i| &i.items);
        all.filter(|i| i.own_kind() == PACK).cloned().collect()
    }

    fn opens_the_library(&mut self) {
        self.app.desk.notices.clear();
        self.app.desk.page = Page::Library;
        self.frames(2);
    }

    fn packs_there(&self) -> Vec<String> {
        let studio = self.app.host.studio();
        let s = studio.read();
        s.crowds().iter().map(|c| c.name.to_string()).collect()
    }
}

/// Opened, and there the next time: with its name, how many tries, and in the bin and back.
#[test]
fn a_training_is_stored() {
    let dir = Folder::new("pack-stored");
    let memory = Memory::default();
    let mut a = App::with(SIZE, Box::new(memory.clone()));
    let file = some(12);
    a.open(&dir.file("night.ghostpack", &file));
    a.says("This training has 12 tries. Add your game to watch them.");
    a.says(STORED);
    assert_eq!(a.app.desk.notices.len(), 1);
    assert_eq!(a.packs().len(), 1);
    // Once more is no other one.
    a.app.desk.notices.clear();
    a.open(&dir.file("again.ghostpack", &file));
    a.says(STORED);
    assert_eq!(a.packs().len(), 1);
    drop(a);

    let mut a = App::with(SIZE, Box::new(memory.clone()));
    a.load();
    a.opens_the_library();
    a.says("Trainings");
    a.says("Made up");
    a.says("Training, 12 tries");
    let item = a.packs().remove(0);
    let facts = item.pack.clone().expect("facts");
    assert_eq!((facts.tries, item.len), (12, file.len() as u64));
    // For somebody else, as it came: out of the library, and one that is open by now.
    for _ in 0..2 {
        a.press("Save as a file");
        a.load();
        let saved = a.app.desk.ghost_saver.saved.pop().expect("a file");
        assert!(saved == ("Made_up.ghostpack".to_owned(), file.clone()));
        a.says("Saved as Made_up.ghostpack.");
    }
    a.opens_the_library();
    a.press("Move to the bin");
    a.load();
    a.says("\"Made up\" is in the recycle bin.");
    assert!(a.packs()[0].is_in_bin());
    a.press("Undo");
    a.load();
    let back = a.packs().remove(0).unmarked();
    assert!(back == item, "it is as it was");
    // For good.
    a.opens_the_library();
    a.press("Move to the bin");
    a.load();
    a.press("Open the bin");
    a.frames(2);
    a.press("Delete for good…");
    a.frames(2);
    a.press("Delete it for good");
    a.load();
    assert!(a.packs().is_empty());
    let left = memory.0.lock().expect("the memory").files.len();
    assert_eq!(left, 0, "no bytes are left behind");
}

/// Without the box it is only open, until somebody wants it stored.
#[test]
fn without_the_box_a_training_is_only_open() {
    let dir = Folder::new("pack-box");
    let mut a = App::with(SIZE, Box::new(Memory::default()));
    a.load();
    a.app.desk.library.choose(false);
    a.load();
    a.open(&dir.file("night.ghostpack", &some(12)));
    a.says("It is open until you close this window.");
    assert!(a.packs().is_empty());
    a.press("Keep it");
    a.load();
    a.says(STORED);
    assert!(!a.w.text.contains("until you close this window"));
    assert_eq!(a.packs().len(), 1);

    // And another one is closed again, from the page.
    a.open(&dir.file("day.ghostpack", &some(9)));
    a.opens_the_library();
    a.says("Training, 9 tries");
    a.says("not stored");
    a.press("Close");
    a.frames(2);
    assert!(!a.w.text.contains("Training, 9 tries"));
    assert_eq!(a.packs().len(), 1);
}

/// It goes along with a library, and says in the next one what it is by its own bytes.
#[test]
fn a_training_goes_with_the_library() {
    let dir = Folder::new("pack-export");
    let mut a = App::with(SIZE, Box::new(Memory::default()));
    a.open(&dir.file("night.ghostpack", &some(12)));
    a.opens_the_library();
    a.press("Export my library…");
    a.frames(2);
    a.says("Older versions of the toolkit leave your trainings out. Keep this file.");
    a.press("Save the file…");
    a.load();
    let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
    let zip = dir.file("carried.zip", &zip);
    let mut b = App::with(SIZE, Box::new(Memory::default()));
    b.open(&zip);
    b.says("Your library is back: 1 training.");
    let [ours, theirs] = [&a, &b].map(|x| x.packs().remove(0));
    assert!(ours.file == theirs.file && ours.pack == theirs.pack && ours.name == theirs.name);

    // Where nothing is to be stored it is open.
    let mut c = App::with(SIZE, Box::new(Memory::default()));
    c.load();
    c.app.desk.library.choose(false);
    c.load();
    c.open(&zip);
    c.says("Out of the library: 1 training.");
    assert!(c.packs().is_empty());
    c.opens_the_library();
    c.says("Training, 12 tries");
}

/// What a newer version has made nobody here can look into, so it does not go along, and that is said. It stays where it is.
#[test]
fn a_training_of_a_newer_version_stays_here() {
    let dir = Folder::new("pack-newer");
    let memory = Memory::default();
    let mut a = App::with(SIZE, Box::new(memory.clone()));
    a.open(&dir.file("night.ghostpack", &some(12)));
    drop(a);
    // A newer version has stored one beside it.
    let mut newer = some(9);
    newer[8] += 1;
    let end = newer.len() - 20;
    let sum = sha1_smol::Sha1::from(&newer[..end]).digest().bytes();
    newer[end..].copy_from_slice(&sum);
    assert_eq!(
        tmds_session::read_pack(&newer).expect_err("newer").why(),
        Some("newer")
    );
    let hash = sha1_smol::Sha1::from(&newer).digest().to_string();
    {
        let mut m = memory.0.lock().expect("the memory");
        let mut index = m.index.take().expect("a list");
        let mut new = rules::recognise(&hash, &newer);
        new.kind = PACK;
        index
            .make(&Edit::Keep(new), 1)
            .unwrap_or_else(|e| panic!("{e:?}"));
        m.index = Some(index);
        m.files.insert(hash, newer);
    }
    let mut a = App::with(SIZE, Box::new(memory));
    a.load();
    assert_eq!(a.packs().len(), 2);
    a.opens_the_library();
    a.press("Export my library\u{2026}");
    a.frames(2);
    a.press("Save the file\u{2026}");
    a.load();
    a.says("1 training is not in it, because this version can't read what is in there");
    let (_, zip) = a.app.desk.saver.saved.pop().expect("a file");
    let Ok(carried) = bundle::Bundle::read(zip) else {
        panic!("it can't be read again");
    };
    assert_eq!((carried.things.len(), carried.left_out), (1, 0));
    assert_eq!(a.packs().len(), 2, "both are still here");
}

/// Nobody gets more than there is room for, also not by a list that says something else.
#[test]
fn there_is_room_for_so_many_trainings() {
    let dir = Folder::new("pack-room");
    let memory = Memory::default();
    let mut a = App::with(SIZE, Box::new(memory.clone()));
    a.load();
    drop(a);
    let file = some(12);
    // Eight large ones are there already.
    {
        let mut m = memory.0.lock().expect("the memory");
        let mut index = m.index.take().unwrap_or_default();
        for n in 0..8_u8 {
            let bytes = vec![n; 4];
            let hash = sha1_smol::Sha1::from(&bytes).digest().to_string();
            let mut new = rules::recognise(&hash, &bytes);
            (new.kind, new.len) = (PACK, MAX_PACK);
            index
                .make(&Edit::Keep(new), 1)
                .unwrap_or_else(|e| panic!("{e:?}"));
            m.files.insert(hash, bytes);
        }
        m.index = Some(index);
    }
    let mut a = App::with(SIZE, Box::new(memory.clone()));
    a.load();
    a.open(&dir.file("night.ghostpack", &file));
    a.says("There is no room to store this training: one can have 8 MB, and all together 64 MB, those in the recycle bin included.");
    assert_eq!(a.packs().len(), 8);
    // It is open all the same.
    a.opens_the_library();
    a.says("Training, 12 tries");

    let hash = sha1_smol::Sha1::from(&file).digest().to_string();
    let index = Index::of([rules::recognise(&hash, &file)], 1);
    let zip = bundle::write(&index, &[(hash, file)]).expect("it fits");
    let mut b = App::with(SIZE, Box::new(memory));
    b.load();
    b.open(&dir.file("library.zip", &zip));
    b.says("1 training was left out: one can have 8 MB, and all together 64 MB, those in the recycle bin included.");
}

/// An older version has lost the list and made it anew: it has called the training a file. That is put right, and a name that somebody has given stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_training_that_was_called_a_file() {
    for (was, is) in [("A file", "A training"), ("Night run", "Night run")] {
        let memory = Memory::default();
        let mut a = App::with(SIZE, Box::new(memory.clone()));
        a.load();
        drop(a);
        let file = some(12);
        let hash = sha1_smol::Sha1::from(&file).digest().to_string();
        {
            let mut m = memory.0.lock().expect("the memory");
            let mut new = rules::recognise(&hash, &file);
            assert_eq!(new.kind, PACK);
            (new.kind, new.name, new.pack) = (OTHER, was.into(), None);
            m.index = Some(Index::of([new], 1));
            m.files.insert(hash, file);
        }
        let mut a = App::with(SIZE, Box::new(memory));
        // What is only called a file is looked at as soon as the game is there.
        a.open(&rom_path());
        a.frames(3);
        a.load();
        let packs = a.packs();
        assert_eq!(packs.len(), 1, "{was}");
        assert_eq!(packs[0].name, is);
        assert_eq!(packs[0].pack.as_ref().map(|p| p.tries), Some(12));
    }
}

/// On its track: named as in the library, away with the bin and back with it, and one click from the page.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_stored_training_is_on_its_track() {
    let dir = Folder::new("pack-track");
    let memory = Memory::default();
    let mut a = App::with(SIZE, Box::new(memory.clone()));
    a.open(&rom_path());
    let settle = |a: &mut App| {
        for _ in 0..60 {
            a.app.host.turn_by(&a.w.ctx, 0.0);
            a.frames(1);
        }
        a.load();
    };
    settle(&mut a);
    let world = a.app.host.shell().world(0).expect("its ground");
    let pack = made_up::pack_file(&world, 12);
    a.open(&dir.file("Here.ghostpack", &pack));
    settle(&mut a);
    a.says("This training has 12 tries on the open track.");
    a.says(STORED);
    assert_eq!(a.packs_there(), ["Made up"]);
    // Where the ghosts are counted, too. One of them does not come out as it did, and is not shown.
    let words = crate::tracks::tries_in_words(&a.app.host.studio().read());
    assert_eq!(words.as_deref(), Some("11 tries"));
    let item = a.packs().remove(0);
    let on = item.on.clone().expect("a track of the game");
    let (id, file) = item.meant();
    let name = "Night run".into();
    a.app
        .desk
        .library
        .change(Edit::Rename { id, file, name }, None);
    settle(&mut a);
    assert_eq!(a.packs_there(), ["Night run"]);
    a.opens_the_library();
    a.app
        .act(&pages::Act::Remove(pages::Thing::Stored(item.id)), &a.w.ctx);
    settle(&mut a);
    assert!(a.packs_there().is_empty(), "it is not on its track either");
    a.press("Undo");
    settle(&mut a);
    assert_eq!(a.packs_there(), ["Night run"], "nor is anything lost");
    drop(a);

    // The next visit: it is in the library, and a click away.
    let mut a = App::with(SIZE, Box::new(memory));
    a.until_the_game();
    settle(&mut a);
    assert!(a.packs_there().is_empty());
    let other = tmds_core::tracks::TrackSource::parse("des/easy/1").expect("a track");
    for v in &mut a.app.source_views {
        v.open_track(other);
    }
    settle(&mut a);
    a.opens_the_library();
    a.says("Training, 12 tries on Stadium A1");
    a.app.act(
        &pages::Act::Show(pages::Thing::Stored(a.packs()[0].id.clone())),
        &a.w.ctx,
    );
    settle(&mut a);
    assert_eq!(a.packs_there(), ["Night run"]);
    let studio = a.app.host.studio();
    let race = studio.read().race.as_ref().map(|r| r.source.name());
    assert_eq!(race, Some(on));
}
