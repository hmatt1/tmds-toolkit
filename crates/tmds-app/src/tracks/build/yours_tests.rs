//! Blocks of one's own in the builder's window (`docs/studio/track-builder.md` 9): seen wherever one drives on them, found in the list, and changed from the track. What comes out of the library
//! and goes into it is in `library/own_on_built_tests.rs`.

use std::rc::Rc;
use std::sync::Arc;

use tmds_core::blocks::lift::Kind;
use tmds_core::blocks::{BlockFile, BlockId, BlockName, OwnBlock, Part, Recipe};
use tmds_core::build::{Block, Carried};
use tmds_core::tracks::TimeOfDay;

use super::super::super::film_tests::{draws, gpu, settle_whole};
use super::super::super::view_tests::{assert_no_gpu_errors, picture};
use super::super::hand::What;
use super::super::words;
use super::*;
use crate::viewers::YourBlock;

/// The game's straight.
const STRAIGHT: u8 = 0x02;

/// A block's file as the editor hands it over. `heights`: for each of its points.
fn lifted(
    s: &Site,
    base: &str,
    (id, revision): (u8, u32),
    name: &str,
    heights: Vec<i16>,
) -> BlockFile {
    let base = BlockName::parse(base).expect("a name");
    let kit = Arc::clone(&s.work().kit);
    let catalog = &kit.library().catalog;
    let piece = &catalog.env(base.environment).pieces[&base.id];
    let size = catalog.shape(piece).expect("its size").size;
    let recipe = Recipe::new(base, [size[0], size[2]], heights);
    made_of(s, recipe, (id, revision), name)
}

/// The same by a whole recipe.
fn made_of(s: &Site, mut recipe: Recipe, (id, revision): (u8, u32), name: &str) -> BlockFile {
    let tmds_core::blocks::Base::Game(base) = recipe.base else {
        panic!("of a block of the game");
    };
    let kit = Arc::clone(&s.work().kit);
    let catalog = &kit.library().catalog;
    let piece = &catalog.env(base.environment).pieces[&base.id];
    let size = catalog.shape(piece).expect("its size").size;
    let rom = s.v.rom.as_ref().expect("the game");
    let made = rom.with_views(|_, vfs| {
        let read = |p: &str| match vfs.read_path(p) {
            Ok(b) => Ok(b.into_owned()),
            Err(e) => Err(e.to_string()),
        };
        recipe.make(catalog, &read).expect("a block")
    });
    let made = made.expect("the game");
    recipe.note(&made);
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    let own = OwnBlock {
        environment: base.environment,
        stands_for: base.id,
        ground: part(made.ground),
        raised: part(made.raised),
    };
    let mut file = BlockFile::new(own, BlockId([id; 8]), name, size);
    file.revision = revision;
    file.set_recipe(&recipe);
    file
}

fn hill(s: &Site, id: (u8, u32), name: &str, cm: i16) -> BlockFile {
    let mut ready = Kind::Hill.usual(1);
    ready.height = cm;
    lifted(s, "sta/0x02", id, name, ready.heights([1, 1]))
}

fn own_json(file: &BlockFile) -> serde_json::Value {
    Carried::of(file).expect("a recipe").json().clone()
}

impl Site {
    /// With so many straights behind the start, and nothing in the hand.
    fn with_a_road(w: Window, straights: usize) -> Self {
        let mut s = Self::with(w);
        for _ in 0..straights {
            s.v.builder.now += 1.0;
            s.v.put_it_down();
            s.frames(2);
        }
        s.wait();
        s.v.act(super::super::Act::Nothing);
        s.frames(2);
        s
    }

    /// As if the library had these, the one that was changed last first.
    fn library_has(&mut self, files: &[BlockFile]) {
        let one = |(i, f): (usize, &BlockFile)| YourBlock {
            item: (format!("tb{i}"), format!("{i}")),
            name: f.name.clone(),
            of: f.stands_for(),
            block: Carried::of(f).map(Arc::new),
        };
        let all: Rc<[YourBlock]> = files.iter().enumerate().map(one).collect();
        self.v.your_blocks(&all);
        self.frames(2);
    }

    fn block_at(&self, z: u8) -> Block {
        let mut all = self.work().track.layout.blocks().map(|(_, b)| b);
        all.find(|b| b.cell == [8, 0, z]).expect("a block")
    }

    fn choose(&mut self, z: u8) {
        let b = self.block_at(z);
        self.work_mut().chosen = Some(b);
        self.frames(2);
    }

    /// Where blocks of one's own stand, and what they are called.
    fn hills(&self) -> Vec<(u8, String)> {
        let l = &self.work().track.layout;
        let one = |b: Block| Some((b.cell[2], l.carried(b.own?)?.about().name.clone()));
        l.blocks().filter_map(|(_, b)| one(b)).collect()
    }

    /// What the list shows, in its order.
    fn listed(&self) -> Vec<String> {
        let id = |t: &str| {
            let b = &self.v.builder;
            let mut all = b.yours.all.iter().chain(&b.yours.on_track).chain(&b.names);
            all.any(|n| n.name == t)
        };
        let all = self.w.places.iter().filter(|(t, _)| id(t));
        all.map(|(t, _)| t.clone()).collect()
    }

    /// Which pieces of the picture have a look of their own, by their cells.
    fn worn(&self) -> Vec<[u8; 3]> {
        let stage = self.v.screen.picture.stage().expect("a stage");
        let pieces = stage.worn.iter().flat_map(|w| w.pieces.iter());
        let mut layout: Vec<[u8; 3]> = {
            let w = self.work();
            w.track.layout.blocks().map(|(_, b)| b.cell).collect()
        };
        layout.extend(self.work().seen.as_ref().map(|s| s.block.cell));
        // No piece of a Stadium track is moved to the front.
        pieces.map(|i| layout[*i]).collect()
    }

    fn shoot(&mut self) -> Vec<u8> {
        let patience = crate::test_ui::Patience::new();
        self.frames(3);
        while self.v.screen.picture.loading.is_some() {
            self.frames(1);
            patience.check("the track");
        }
        self.v.screen.render_needed = true;
        self.frames(2);
        assert_no_gpu_errors(&self.v);
        picture(&self.v).rgba
    }
}

fn differ(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    pairs.filter(|(a, b)| a != b).count()
}

/// On the track, in the hand, in the list, in a test drive, in a race at each time of day, and in a film of it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_is_seen_wherever_it_is_driven_on() {
    const NAME: &str = "a_hill_is_seen_wherever_it_is_driven_on";
    let Some(shared) = gpu(NAME) else { return };
    let mut s = Site::with_a_road(Window::new(Some(&shared), DESKTOP), 4);
    let sees = draws(&shared, NAME);
    let flat = s.shoot();
    assert!(s.worn().is_empty());
    let file = hill(&s, (1, 1), "Small hill", 300);
    let blocks = json!([{ "block": "sta/0x02", "cell": [8, 0, 15] }]);
    s.call(
        "build.wear",
        json!({ "blocks": blocks, "own": own_json(&file) }),
    );
    let hilly = s.shoot();
    assert_eq!(s.worn(), [[8, 0, 15]], "there and nowhere else");
    assert!(!sees || differ(&flat, &hilly) > 500);
    s.call("edit.undo", json!({}));
    assert!(!sees || differ(&flat, &s.shoot()) == 0);
    assert!(s.worn().is_empty());
    s.call("edit.redo", json!({}));
    s.shoot();

    // In the hand, where the road goes on: it can be seen through, and it is no flat one.
    s.library_has(std::slice::from_ref(&file));
    let own = Carried::of(&file).expect("a recipe").key();
    let in_hand = |s: &mut Site, own| {
        s.v.act(super::super::Act::Nothing);
        s.wait();
        s.v.act(super::super::Act::Pick(What { id: STRAIGHT, own }));
        s.shoot()
    };
    let flat_hand = in_hand(&mut s, None);
    assert_eq!(s.worn(), [[8, 0, 15]]);
    let hilly_hand = in_hand(&mut s, Some(own));
    assert_eq!(s.worn(), [[8, 0, 15], [8, 0, 12]]);
    assert!(!sees || differ(&flat_hand, &hilly_hand) > 100);
    // The same picture, but for the hill, which nobody could see through any more.
    let stage = s.v.screen.picture.shown.as_mut().expect("a stage");
    let held = stage.held.take();
    assert!(held.is_some());
    s.v.screen.render_needed = true;
    s.frames(1);
    let solid = picture(&s.v).rgba;
    assert!(!sees || differ(&solid, &hilly_hand) > 100);
    s.wait();
    s.v.put_it_down();
    s.frames(3);
    s.v.act(super::super::Act::Nothing);
    s.shoot();
    assert_eq!(s.hills().len(), 2);
    assert_eq!(s.worn(), [[8, 0, 15], [8, 0, 12]]);

    // Its picture in the list is none of a flat block.
    s.v.builder.shows.look_for("");
    s.frames(20);
    let texture = s.v.builder.yours.picture(own);
    assert!(texture.is_some());

    // The test drive.
    let worn = |s: &Site| {
        let stage = s.v.screen.picture.stage().expect("a stage");
        assert_eq!(stage.unworn, None);
        let all = stage.worn.iter().map(|w| w.pieces.len());
        all.sum::<usize>()
    };
    s.press("Test drive");
    s.frames(20);
    assert!(s.v.is_testing());
    assert_eq!(worn(&s), 2);
    s.v.playback.studio.send(tmds_session::DriveStop::of());
    s.frames(3);

    // A race, and a film of it.
    s.v.builder.wants_race.set(true);
    s.frames(2);
    for time in TimeOfDay::ALL {
        s.v.set_time_of_day(time);
        settle_whole(&mut s.w, &mut s.v);
        assert_eq!(
            s.v.screen.picture.stage().map(|s| s.time_of_day),
            Some(time)
        );
        assert_eq!(worn(&s), 2, "{time:?}");
        let film = s.v.screen.picture.for_film().expect("all of it");
        assert_eq!(film.stage().map(|s| s.worn.len()), Some(1), "{time:?}");
    }
}

/// What can't be drawn is said, and not shown flat in silence.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_that_cannot_be_drawn_is_said() {
    let Some(shared) = gpu("a_hill_that_cannot_be_drawn_is_said") else {
        return;
    };
    let mut s = Site::with_a_road(Window::new(Some(&shared), DESKTOP), 2);
    let file = hill(&s, (1, 1), "Small hill", 300);
    s.call(
        "build.wear",
        json!({ "blocks": [{ "block": "sta/0x02", "cell": [8, 0, 15] }], "own": own_json(&file) }),
    );
    s.shoot();
    assert!(!s.says("can't be drawn here"));
    // As if the graphics card had not taken it.
    let stage = s.v.screen.picture.shown.as_mut().expect("a stage");
    stage.worn.clear();
    stage.unworn = Some(super::super::super::hills::FLAT.into());
    s.v.screen.render_needed = true;
    s.frames(2);
    assert!(s.says("can't be drawn here"), "{}", s.w.text);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn yours_come_first_and_behind_what_they_are_made_from() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 3);
    s.press("All blocks");
    s.frames(2);
    assert!(s.says(words::NONE_YET), "{}", s.w.text);
    let up = |cm: i16| vec![cm; tmds_core::blocks::lift::points([1, 1])];
    let small = hill(&s, (1, 1), "Small hill", 100);
    let open = lifted(&s, "sta/0x02", (3, 1), "Open end", up(100));
    let dune = lifted(&s, "des/0x02", (4, 1), "Dune", {
        let base = BlockName::parse("des/0x02").expect("a name");
        let kit = &s.work().kit;
        let level = kit.to_change(base, "".into()).expect("a block");
        let mut heights = vec![0; level.heights.len()];
        let middle = heights.len() / 2;
        heights[middle] = 100;
        heights
    });
    s.library_has(&[small.clone(), open, dune]);
    assert!(!s.says(words::NONE_YET));
    let listed = s.listed();
    assert_eq!(listed[..3], ["Small hill", "Open end", "Straight"]);
    assert!(!s.says("Dune"), "of another environment");

    // One with an open end says why it can't be put down, and doesn't get into the hand.
    s.press("Open end");
    s.frames(1);
    assert!(s.says(words::OPEN_END), "{}", s.w.text);
    assert_eq!(s.work().hand, None);

    // Among those that fit it is right behind its base, and the open one is not there.
    s.press("Fits here");
    s.frames(2);
    let listed = s.listed();
    let at = listed
        .iter()
        .position(|n| n == "Straight")
        .expect("it fits");
    assert_eq!(listed[at + 1], "Small hill");
    assert!(!listed.iter().any(|n| n == "Open end"));

    // Put down, and gone from the library: the track has it all the same.
    s.press("Small hill");
    s.wait();
    s.v.put_it_down();
    s.frames(3);
    assert_eq!(s.hills(), [(13, "Small hill".to_owned())]);
    s.v.act(super::super::Act::Nothing);
    s.library_has(&[]);
    s.press("All blocks");
    s.frames(2);
    assert!(s.says(words::NONE_YET));
    s.v.builder.shows.only_used = true;
    s.frames(2);
    let listed = s.listed();
    assert_eq!(listed[..2], ["Small hill", "Straight"]);
    assert!(!s.says(words::NONE_YET));
    s.press("Small hill");
    s.wait();
    s.v.put_it_down();
    s.frames(3);
    assert_eq!(s.hills().len(), 2);
}

/// All four turns, also where the game's block looks the same from both sides: a hill can be steeper on one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_hill_is_turned_as_somebody_wants_it() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 2);
    let file = hill(&s, (1, 1), "Small hill", 100);
    s.library_has(std::slice::from_ref(&file));
    let mut turns = |own: bool| {
        let own = own.then(|| Carried::of(&file).expect("a recipe").key());
        s.v.act(super::super::Act::Nothing);
        s.wait();
        s.v.act(super::super::Act::Pick(What { id: STRAIGHT, own }));
        s.frames(1);
        let mut all = Vec::new();
        for _ in 0..4 {
            let seen = s.work().seen.as_ref().expect("in the hand").block;
            assert_eq!(seen.own, own);
            all.push(seen.turn);
            s.v.act(super::super::Act::Turn { back: false });
            s.frames(1);
        }
        all.sort_unstable();
        all.dedup();
        all.len()
    };
    assert_eq!((turns(false), turns(true)), (2, 4));
}

/// From the track into the editor and back: there, and nowhere else. The whole way is one step.
#[test]
#[ignore = "needs TMDS_ROM"]
fn back_puts_it_where_somebody_came_from() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 4);
    s.choose(15);
    s.press("Change this block");
    s.frames(4);
    assert!(s.v.shaper.is_open());
    let number = {
        let studio = s.w.host.studio();
        let s = studio.read();
        s.building.blocks.open().expect("a block")
    };
    s.call("own.shape", json!({ "kind": "hill" }));
    s.frames(2);
    s.press("< Track");
    s.frames(2);
    assert!(s.hills().is_empty(), "it comes with its file");
    // What the app hands over once it is stored.
    let file = Rc::new(hill(&s, (1, 1), "My block", 100));
    assert!(s.v.wear_next(&file));
    s.frames(3);
    assert_eq!(s.hills(), [(15, "My block".to_owned())]);
    assert_eq!(
        s.work().chosen,
        Some(s.block_at(15)),
        "still the chosen one"
    );
    // It is in the list at once, wherever the library is.
    assert!(s.listed().iter().any(|n| n == "My block"));

    s.press("Everywhere on this track");
    s.frames(2);
    assert_eq!(s.hills().len(), 4);
    assert!(!s.says("Everywhere on this track"), "it is everywhere");
    let can_undo = |s: &Site| s.w.host.studio().read().building.can_undo();
    for left in [1, 0] {
        assert!(can_undo(&s));
        s.press("Undo");
        s.frames(2);
        assert_eq!(s.hills().len(), left);
    }
    // And on through what was built before.
    assert!(
        can_undo(&s),
        "the points that were pulled are no steps here"
    );
    s.press("Undo");
    s.frames(2);
    assert_eq!(s.blocks().len(), 4, "a straight less");
    let studio = s.w.host.studio();
    assert!(studio.read().doc.own_block(number).is_some());
}

/// Nothing was done there, or it was all taken back: then the game's block stands there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_that_is_flat_again_is_the_games() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 2);
    s.choose(15);
    s.press("Change this block");
    s.frames(4);
    s.press("< Track");
    s.frames(4);
    assert!(s.v.builder.yours.changing.is_none());
    assert!(s.hills().is_empty());
    // Whatever comes out of the editor later has nothing to do with this place.
    let file = Rc::new(hill(&s, (1, 1), "My block", 100));
    assert!(s.v.wear_next(&file));
    s.frames(2);
    assert!(s.hills().is_empty());

    s.call(
        "build.wear",
        json!({ "blocks": [{ "block": "sta/0x02", "cell": [8, 0, 15] }], "own": own_json(&file) }),
    );
    s.frames(2);
    s.choose(15);
    s.press("Change this block");
    s.frames(4);
    // The one that stands there, and no new one.
    let height = |s: &Site| {
        let studio = s.w.host.studio();
        let s = studio.read();
        let open = s.building.blocks.open().expect("a block");
        let block = s.doc.own_block(open).expect("a block");
        block.heights.iter().max().copied()
    };
    assert_eq!(height(&s), Some(100));
    // Made flat there, and it was never in the library: there is nothing to store.
    s.press("Flat");
    s.press("< Track");
    s.frames(3);
    assert!(s.hills().is_empty());
    assert_eq!(s.block_at(15).own, None);

    // One of the library comes with its next version.
    s.call("edit.undo", json!({}));
    s.frames(2);
    assert_eq!(s.hills().len(), 1);
    let level = {
        let kit = &s.work().kit;
        let base = BlockName::parse("sta/0x02").expect("a name");
        let level = kit.to_change(base, "My block".into()).expect("a block");
        let rom = s.v.rom.as_ref().expect("the game");
        let made = rom.with_views(|_, vfs| level.made_for_a_file(&kit.library().catalog, vfs));
        let made = made.expect("the game").expect("a block");
        let next = level.next_file(Some(&file), &made, file.size, (file.id, None));
        next.0
    };
    s.choose(15);
    s.v.act(super::super::Act::Change);
    s.v.wear_next(&Rc::new(level));
    s.frames(3);
    assert!(s.hills().is_empty());
    assert_eq!(s.block_at(15).own, None);
}

/// It asks once, changes all places in one step, and leaves the track alone if nobody wants it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn there_is_a_newer_one() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 4);
    let first = hill(&s, (1, 1), "Small hill", 100);
    let blocks: Vec<_> = [16, 15]
        .iter()
        .map(|z| json!({ "block": "sta/0x02", "cell": [8, 0, z] }))
        .collect();
    let wear = json!({ "blocks": blocks, "own": own_json(&first) });
    s.call("build.wear", wear);
    s.library_has(std::slice::from_ref(&first));
    assert!(!s.says("has changed since"));
    // Another name is no other block.
    let renamed = hill(&s, (1, 2), "Anna's hill", 100);
    s.library_has(std::slice::from_ref(&renamed));
    assert!(!s.says("has changed since"));
    let next = hill(&s, (1, 3), "Anna's hill", 200);
    s.library_has(std::slice::from_ref(&next));
    let asks = words::newer("Anna's hill", 2);
    assert!(s.says(&asks), "{}", s.w.text);
    s.press("Use it here");
    s.frames(2);
    assert!(!s.says("has changed since"));
    let is = |s: &Site, f: &BlockFile| {
        let own = Carried::of(f).expect("a recipe").key();
        [16, 15].iter().all(|z| s.block_at(*z).own == Some(own))
    };
    assert!(is(&s, &next));
    s.press("Undo");
    s.frames(2);
    assert!(is(&s, &first) && s.says(&asks));
    s.press("Leave it");
    s.frames(2);
    assert!(is(&s, &first) && !s.says("has changed since"));
    // The next one after that is another question.
    let last = hill(&s, (1, 4), "Anna's hill", 300);
    s.library_has(&[last]);
    assert!(s.says(&asks));
    // An older version that somebody has put back is none.
    s.library_has(&[first]);
    assert!(!s.says("has changed since"));
}

/// Whatever becomes of the hills on the track, the one in the hand can be put down: it goes along with them, and with undo and redo.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_hand_goes_along_with_the_track() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 4);
    let key = |f: &BlockFile| Some(Carried::of(f).expect("a recipe").key());
    let first = hill(&s, (1, 1), "Small hill", 100);
    let next = hill(&s, (1, 2), "Small hill", 200);
    let other = hill(&s, (2, 1), "Other hill", 300);
    let wear = |s: &mut Site, all: &[u8], f: &BlockFile| {
        let one = |z: &u8| json!({ "block": "sta/0x02", "cell": [8, 0, z] });
        let blocks: Vec<_> = all.iter().map(one).collect();
        s.call(
            "build.wear",
            json!({ "blocks": blocks, "own": own_json(f) }),
        );
        s.frames(2);
    };
    let pick = |s: &mut Site, own| {
        s.v.act(super::super::Act::Nothing);
        s.wait();
        s.v.act(super::super::Act::Pick(What { id: STRAIGHT, own }));
        s.frames(2);
    };
    let holds = |s: &Site, own, when: &str| {
        let w = s.work();
        assert_eq!(
            w.hand.expect(when).what(),
            What { id: STRAIGHT, own },
            "{when}"
        );
        let seen = w.seen.as_ref().expect(when);
        assert!(seen.result.is_ok(), "{when}: {:?}", seen.result);
        assert_eq!(seen.block.own, own, "{when}");
    };
    // Goes back and forth over the last step.
    let both_ways = |s: &mut Site, before, after, when: &str| {
        holds(s, after, when);
        for _ in 0..2 {
            s.call("edit.undo", json!({}));
            s.frames(2);
            holds(s, before, &format!("{when}, undone"));
            s.call("edit.redo", json!({}));
            s.frames(2);
            holds(s, after, &format!("{when}, done again"));
        }
    };

    // *Leave it*, and *Use it here*: picked while the track had it.
    wear(&mut s, &[16, 15], &first);
    s.library_has(std::slice::from_ref(&next));
    pick(&mut s, key(&first));
    s.press("Use it here");
    s.frames(2);
    both_ways(&mut s, key(&first), key(&next), "the newer one");
    s.wait();
    s.v.put_it_down();
    s.frames(3);
    assert_eq!(s.hills().len(), 3, "it can be put down");
    let there = s.work().track.layout.own().len();
    assert_eq!(there, 1, "and is the same as the others");
    for _ in 0..2 {
        s.call("edit.undo", json!({}));
        s.frames(2);
    }
    assert_eq!(s.hills().len(), 2);
    holds(&s, key(&first), "both undone");
    s.press("Leave it");
    s.frames(2);
    holds(&s, key(&first), "left");

    // *Everywhere*: another one is the chosen one.
    wear(&mut s, &[14], &other);
    let chosen = s.block_at(14);
    s.work_mut().chosen = Some(chosen);
    s.v.act(super::super::Act::Everywhere);
    s.frames(2);
    both_ways(&mut s, key(&first), key(&other), "everywhere");
    s.call("edit.undo", json!({}));
    s.frames(2);

    // One of two is changed: the other one is still there, and in the hand.
    let made_flat = |s: &mut Site, z: u8| {
        let block = s.block_at(z);
        s.v.wear_there(block, None);
        s.frames(2);
    };
    made_flat(&mut s, 16);
    assert_eq!(s.block_at(16).own, None);
    both_ways(&mut s, key(&first), key(&first), "one is flat");
    // The last one is made flat: so is the hand, until that is undone.
    made_flat(&mut s, 15);
    both_ways(&mut s, key(&first), None, "both are flat");
    s.call("edit.undo", json!({}));
    s.frames(2);
    holds(&s, key(&first), "a hill again");
    // Whoever has picked the game's keeps that.
    made_flat(&mut s, 15);
    pick(&mut s, None);
    s.call("edit.undo", json!({}));
    s.frames(2);
    holds(&s, None, "the game's was picked");

    // Deleted in the library, and then gone from the track.
    pick(&mut s, key(&first));
    s.library_has(&[]);
    holds(&s, key(&first), "deleted");
    s.call(
        "build.remove",
        json!({ "blocks": [{ "block": "sta/0x02", "cell": [8, 0, 15] }] }),
    );
    s.frames(2);
    assert!(
        s.work()
            .track
            .layout
            .carried(key(&first).expect("one"))
            .is_none()
    );
    holds(&s, key(&first), "nowhere else any more");
    s.wait();
    s.v.put_it_down();
    s.frames(3);
    assert!(s.hills().iter().any(|(_, name)| name == "Small hill"));
}

/// The one that is being moved stays in the hand when it becomes another one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_moved_hill_goes_along_with_the_track() {
    let mut s = Site::with_a_road(Window::new(None, DESKTOP), 3);
    let first = hill(&s, (1, 1), "Small hill", 100);
    let next = hill(&s, (1, 2), "Small hill", 200);
    let key = |f: &BlockFile| Some(Carried::of(f).expect("a recipe").key());
    s.call(
        "build.wear",
        json!({ "blocks": [{ "block": "sta/0x02", "cell": [8, 0, 14] }], "own": own_json(&first) }),
    );
    s.frames(2);
    s.library_has(std::slice::from_ref(&next));
    let block = s.block_at(14);
    s.work_mut().pick_up(block, None);
    s.frames(2);
    s.press("Use it here");
    s.frames(2);
    assert_eq!(s.block_at(14).own, key(&next));
    let hand = s.work().hand.expect("still in the hand");
    assert_eq!((hand.own, hand.from), (key(&next), Some(s.block_at(14))));
    s.call("edit.undo", json!({}));
    s.frames(2);
    let hand = s.work().hand.expect("still in the hand");
    assert_eq!((hand.own, hand.from), (key(&first), Some(s.block_at(14))));
}

/// Three steps of "back": out of the test drive in the editor, out of the editor to the track, and out of the builder.
#[test]
#[ignore = "needs TMDS_ROM"]
fn on_a_phone_all_of_it_can_be_reached() {
    for size in [[390, 844], [360, 640], [844, 390], [667, 320]] {
        let w = Window::new(None, size);
        crate::phone::has_no_mouse(&w.ctx);
        crate::touch::set_used(&w.ctx, true);
        let mut s = Site::with_a_road(w, 4);
        let file = hill(&s, (1, 1), "Small hill", 100);
        s.library_has(std::slice::from_ref(&file));
        let before = s.w.ctx.read_response(s.v.view_id.expect("a picture"));
        let before = before.expect("drawn").rect;
        s.call(
            "build.wear",
            json!({ "blocks": [{ "block": "sta/0x02", "cell": [8, 0, 15] }], "own": own_json(&file) }),
        );
        s.choose(15);
        s.w.is_large_enough("a hill is chosen");
        let buttons = [
            "Move",
            "Remove",
            "Change this block",
            "Drive from here",
            "Everywhere on this track",
        ];
        let id = s.v.view_id.expect("a picture");
        let picture = s.w.ctx.read_response(id).expect("drawn").rect;
        assert_eq!(picture, before, "{size:?}: nothing pushes it");
        for name in buttons {
            let at = s.w.find(name);
            let at = at.unwrap_or_else(|| panic!("{size:?}: no {name}\n{}", s.w.text));
            assert!(picture.contains_rect(at), "{size:?}: {name} at {at}");
        }
        // The question takes the place of the line below, and the picture stays where it begins.
        let next = hill(&s, (1, 2), "Small hill", 200);
        s.library_has(&[next]);
        s.w.is_large_enough("a newer one");
        assert!(s.w.find("Use it here").is_some() && s.w.find("Leave it").is_some());
        let picture = s.w.ctx.read_response(id).expect("drawn").rect;
        assert_eq!(picture.min, before.min, "{size:?}");
        assert!(picture.height() > 90.0, "{size:?}: {picture}");

        assert_eq!(s.v.back_deep(), 2, "{size:?}");
        s.press("Change this block");
        s.frames(4);
        assert_eq!(s.v.back_deep(), 3, "{size:?}");
        assert!(s.v.back(true));
        s.frames(3);
        assert!(!s.v.shaper.is_open() && s.v.builder.is_open(), "{size:?}");
        assert_eq!(s.v.back_deep(), 2, "{size:?}");
    }
}

/// A puzzle is solved with its own blocks: nothing of this is there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_puzzle_has_none() {
    let mut s = Site::new(DESKTOP);
    let file = hill(&s, (1, 1), "Small hill", 100);
    s.call(
        "build.solve",
        json!({ "puzzle": "puz/practice/0", "open": true }),
    );
    s.frames(4);
    assert!(s.work().solves.is_some());
    s.library_has(&[file]);
    let own = {
        let given = |b: &Block| s.work().is_given(*b);
        let mut all = s.work().track.layout.blocks().map(|(_, b)| b);
        all.find(|b| !given(b))
    };
    assert_eq!(own, None, "nobody has placed any yet");
    assert!(!s.says("Yours") && !s.says("Small hill"), "{}", s.w.text);
    s.v.put_it_down();
    s.frames(3);
    let mine = {
        let w = s.work();
        let mut all = w.track.layout.blocks().map(|(_, b)| b);
        all.find(|b| !w.is_given(*b)).expect("one of mine")
    };
    s.v.act(super::super::Act::Nothing);
    s.work_mut().chosen = Some(mine);
    s.frames(2);
    assert!(s.says("Remove") && !s.says("Change this block"));
}

/// Where the hills can't go along, the window says so before anybody finds out: into the real game, and into a 3D model.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_has_no_hills_says_so() {
    let mut s = Site::with_a_road(Window::new(None, [1280, 2400]), 3);
    let more = |s: &mut Site| {
        s.press("More");
        s.frames(2);
        let says = s.says(words::WITH_YOUR_BLOCKS);
        s.press("More");
        s.frames(2);
        says
    };
    assert!(!more(&mut s));
    let file = hill(&s, (1, 1), "Small hill", 100);
    s.call(
        "build.wear",
        json!({ "blocks": [{ "block": "sta/0x02", "cell": [8, 0, 15] }], "own": own_json(&file) }),
    );
    s.frames(2);
    assert!(more(&mut s));
    let model = |s: &mut Site| {
        s.v.builder.wants_race.set(true);
        s.frames(6);
        assert!(!s.v.builder.is_open());
        for text in ["More options", "Save as 3D model\u{2026}"] {
            if s.w.find("Save as 3D model\u{2026}").is_none() || text.starts_with("Save") {
                s.press(text);
                // It unfolds slowly.
                s.frames(30);
            }
        }
        assert!(
            s.says("ghosts and lines are not in the file"),
            "{}",
            s.w.text
        );
        s.says("the blocks of your own on this track")
    };
    assert!(model(&mut s));
}

/// A track with 32 different hills is never seen with flat blocks in their place while it opens. How long that takes is told, and not checked: `cargo test --release -p tmds-app thirty_two_different_hills -- --ignored --nocapture`.
#[test]
#[ignore = "needs TMDS_ROM"]
fn thirty_two_different_hills_are_there_at_once() {
    let Some(shared) = gpu("thirty_two_different_hills_are_there_at_once") else {
        return;
    };
    // The first frame, the longest, how many until all is there, and all of them together.
    let open = |painted: bool, hills: usize| {
        let mut s = Site::with(Window::new(Some(&shared), DESKTOP));
        let blocks: Vec<_> = (0..32)
            .map(|n: usize| {
                let mut b = json!({ "block": "sta/0x02", "cell": [n % 8 * 2, 0, n / 8 * 2] });
                if n < hills {
                    let mut j = own_json(&hill(&s, (n as u8 + 1, 1), "Hill", 100 + 5 * n as i16));
                    if painted {
                        let mut r = Carried::read(&j).expect("ours").recipe().clone();
                        let half = (0..64)
                            .map(|i| (i % 8 < 4).then_some(tmds_core::blocks::Ground::Grass));
                        r.grounds = Some((1, half.collect()));
                        j = own_json(&made_of(&s, r, (n as u8 + 1, 1), "Hill"));
                    }
                    b["own"] = j;
                }
                b
            })
            .collect();
        // What is driven on is made here, as when the track comes out of the library.
        let begun = std::time::Instant::now();
        s.call("build.place", json!({ "blocks": blocks }));
        let shapes = begun.elapsed();
        s.call("build.close", json!({}));
        s.frames(3);
        // As the next day: nothing of what is seen is made yet.
        s.v.looks = Default::default();
        s.call("build.open", json!({ "track": "t1" }));
        let begun = std::time::Instant::now();
        let mut all = Vec::new();
        loop {
            let one = std::time::Instant::now();
            s.frame(Vec::new());
            all.push(one.elapsed());
            let picture = &s.v.screen.picture;
            if let Some(stage) = picture.stage().filter(|_| picture.shown.is_some()) {
                assert_eq!(stage.worn.len(), hills, "frame {}", all.len());
            }
            if picture.loading.is_none() && picture.shown.is_some() {
                break;
            }
        }
        let worn = s.v.screen.picture.stage().map(|s| s.worn.len());
        assert_eq!(worn, Some(hills));
        let longest = all.iter().max().copied().expect("one");
        println!(
            "{hills} hills{}: made to drive on in {shapes:.1?}; first frame {:.1?}, longest {longest:.1?}, all there after {} frames and {:.1?}",
            if painted { ", half of each grass" } else { "" },
            all[0],
            all.len(),
            begun.elapsed()
        );
    };
    open(false, 0);
    open(false, 32);
    open(true, 32);
}
