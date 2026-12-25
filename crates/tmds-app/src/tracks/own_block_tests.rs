//! A whole `.tmdsblock` in the picture of a track (ignored by default; these fail, never pass, without `TMDS_ROM`): lifted by its recipe, or with looks for the ground and for raised. What
//! the library and the drives have to do with it is in `library/own_block_tests.rs`. With the `review-renders` feature pictures go to `TMDS_RENDER_DIR`.

use std::rc::Rc;
use std::sync::Arc;

use tmds_core::blocks::lift::Kind;
use tmds_core::blocks::{BlockFile, BlockId, BlockName, Look, OwnBlock, Part, Recipe};
use tmds_core::pieces::Environment;
use tmds_core::tracks::TimeOfDay;

use super::camera::Mode;
use super::film_tests::{gpu, settle_whole};
use super::ghost_tests::rom_view;
use super::my_block_tests::{lifted, saved};
use super::view_tests::{assert_no_gpu_errors, picture};
use super::{COLLISION, DataState, TracksView};
use crate::test_ui::Window;
use crate::viewers::SourceView as _;

/// A block of the game, lifted as the editor does it: shapes and a recipe, and no look.
fn block(
    v: &TracksView,
    id: u8,
    change: impl Fn(&mut Recipe),
    kind: Kind,
    centimetres: i16,
) -> BlockFile {
    let DataState::Ready(data) = &v.state else {
        panic!("the data is not read")
    };
    let catalog = &data.library.catalog;
    let environment = Environment::Stadium;
    let base = BlockName { environment, id };
    let piece = &catalog.env(environment).pieces[&id];
    let size = catalog.shape(piece).expect("its size").size;
    let cells = [size[0], size[2]];
    let mut ready = kind.usual(1);
    ready.height = centimetres;
    let mut recipe = Recipe::new(base, cells, ready.heights(cells));
    change(&mut recipe);
    let read = |p: &str| v.library.read(p).ok_or_else(|| format!("{p}: not there"));
    let made = recipe.make(catalog, &read).expect("a block");
    recipe.note(&made);
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    let own = OwnBlock {
        environment,
        stands_for: id,
        ground: part(made.ground),
        raised: part(made.raised),
    };
    let mut file = BlockFile::new(own, BlockId([id; 8]), "Small hill", size);
    file.set_recipe(&recipe);
    file
}

fn hill(v: &TracksView, centimetres: i16) -> BlockFile {
    block(v, 0x02, |_| (), Kind::Hill, centimetres)
}

/// As `tmds blocks lift` writes it: with the look that comes out of the recipe.
fn with_look(v: &TracksView, file: &BlockFile) -> BlockFile {
    let mut file = file.clone();
    let mut recipe = file.recipe().expect("a recipe").expect("a good one");
    let mut block = OwnBlock::clone(&file.block);
    let name = file.stands_for();
    for (raised, part) in [(false, &mut block.ground), (true, &mut block.raised)] {
        let made = v.with_game(|game| {
            tmds_models::lifted::look_file(name, raised, &recipe, 1, game).expect("a look")
        });
        part.look = Some(Look::new(&made.expect("the game")));
        recipe.note_look(raised, part.look.as_ref());
    }
    file.block = Arc::new(block);
    file.set_recipe(&recipe);
    file
}

fn use_it(w: &mut Window, v: &mut TracksView, file: BlockFile) {
    v.use_block(&Rc::new(file)).expect("it can be used");
    settle_whole(w, v);
}

fn select(w: &mut Window, v: &mut TracksView, track: &str) {
    v.select(track).unwrap_or_else(|e| panic!("{track}: {e}"));
    settle_whole(w, v);
}

fn shoot(w: &mut Window, v: &mut TracksView) -> Vec<u8> {
    v.screen.render_needed = true;
    settle_whole(w, v);
    assert_no_gpu_errors(v);
    picture(v).rgba
}

fn differ(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    pairs.filter(|(a, b)| a != b).count()
}

fn is_drawn(v: &TracksView) -> bool {
    v.screen
        .picture
        .my_block
        .as_ref()
        .expect("a block")
        .is_drawn()
}

/// A hill out of a file without a look is seen, on the ground and raised, at any time of day, and gone again when somebody takes it away.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_lifted_block_is_seen() {
    let Some(shared) = gpu("a_lifted_block_is_seen") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1000, 700]);
    let mut v = rom_view(&w);
    for track in ["sta/hard/2", "sta/practice/2"] {
        select(&mut w, &mut v, track);
        let file = hill(&v, 300);
        for time in TimeOfDay::ALL {
            v.set_time_of_day(time);
            use_it(&mut w, &mut v, file.clone());
            v.set_mode(Mode::Overview);
            settle_whole(&mut w, &mut v);
            let mine = shoot_as_it_is(&mut v);
            assert!(is_drawn(&v), "{track} {time:?}");
            let o = v.opened.as_ref().expect("a track");
            assert!(o.track.placement.has_own_ground());
            // The same picture with the game's block in its place.
            let seen = v.screen.picture.my_block.take();
            let games = shoot_as_it_is(&mut v);
            v.screen.picture.my_block = seen;
            let off = differ(&mine, &games);
            println!("SAY {track} {time:?}: {off} pixels are the hill's");
            assert!((60..40_000).contains(&off), "{track} {time:?}: {off}");
            assert_eq!(differ(&mine, &shoot_as_it_is(&mut v)), 0);
            // With the look that came out of its recipe in the file it is the same picture, in the light of this time of day.
            let written = with_look(&v, &file);
            use_it(&mut w, &mut v, written);
            v.set_mode(Mode::Overview);
            settle_whole(&mut w, &mut v);
            assert_eq!(
                differ(&mine, &shoot_as_it_is(&mut v)),
                0,
                "{track} {time:?}"
            );
        }
        w.click("Take it away", |ui| v.ui(ui));
        settle_whole(&mut w, &mut v);
        let o = v.opened.as_ref().expect("a track");
        assert_eq!(o.track.source.name(), track);
        assert!(!o.track.placement.has_own_ground());
    }
}

/// The picture anew, without a frame of the window: the line above it stays as it was, and with it the size.
fn shoot_as_it_is(v: &mut TracksView) -> Vec<u8> {
    let gpu = v.screen.gpu.as_ref().expect("a graphics card");
    let target = gpu.target.as_ref().expect("a picture");
    let camera = v.orbit.camera();
    let mut renderer = gpu.shared.renderer.borrow_mut();
    let frame = super::picture::Frame {
        camera,
        origin: camera.eye,
        ..Default::default()
    };
    v.screen.picture.render(&mut renderer, target, &frame);
    drop(renderer);
    picture(v).rgba
}

/// What is driven on is shown as lines, also where it is somebody's own; one sees the game's block where a shape has no look, and that is said.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_shape_can_be_looked_at() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = rom_view(&w);
    select(&mut w, &mut v, "sta/hard/2");
    let file = hill(&v, 150);
    let lines = |v: &TracksView| {
        let track = &v.opened.as_ref().expect("a track").track;
        let read = |p: &str| v.library.read(p);
        super::scene::collision_overlay(track, &read)
            .expect("lines")
            .lines
            .len()
    };
    let before = lines(&v);
    use_it(&mut w, &mut v, file.clone());
    assert!(lines(&v) > before, "{} {before}", lines(&v));
    assert!(w.text.contains("\"Small hill\" is here"), "{}", w.text);
    assert!(w.text.contains("You drive on it."), "{}", w.text);
    assert!(!w.text.contains("It has no look of its own"), "{}", w.text);
    // Whoever drives on it cannot hide it.
    assert!(!w.text.contains("Show the game's"), "{}", w.text);

    // The recipe is of other shapes than those in the file: then it says nothing about them.
    let mut other = file.clone();
    other.block = hill(&v, 200).block;
    use_it(&mut w, &mut v, other);
    assert!(
        w.text.contains(
            "It has no look of its own: you see the game's block, and drive on its shape."
        ),
        "{}",
        w.text
    );
    assert!(!v.show[COLLISION]);
    w.click("Collision shapes", |ui| v.ui(ui));
    assert!(v.show[COLLISION]);
}

/// A look for the ground and another one for raised, in one file: each is where it belongs, and nothing else changes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn two_looks_in_one_file() {
    let Some(shared) = gpu("two_looks_in_one_file") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1000, 700]);
    let mut v = rom_view(&w);
    let stadium = (Environment::Stadium, 0x02);
    select(&mut w, &mut v, "sta/practice/0");
    let look = |v: &TracksView, raised: Option<usize>, by: f64| {
        Some(Look::new(&lifted(&saved(v, stadium, raised, false), by)))
    };
    let file = |v: &TracksView, ground: f64, raised: f64| {
        let mut file = hill(v, 100);
        file.block = Arc::new(OwnBlock {
            ground: Part {
                look: look(v, None, ground),
                ..Part::default()
            },
            raised: Part {
                look: look(v, Some(0), raised),
                ..Part::default()
            },
            ..OwnBlock::clone(&file.block)
        });
        file
    };
    // A track with both forms.
    let names = ["practice", "easy", "medium", "hard"].into_iter();
    let mut names = names.flat_map(|d| (0..5).map(move |n| format!("sta/{d}/{n}")));
    let track = names.find(|name| {
        select(&mut w, &mut v, name);
        let all = &v.opened.as_ref().expect("a track").track.placement.pieces;
        let has = |raised| {
            let mut all = all.iter();
            all.any(|p| p.id == 0x02 && p.is_on_raised_shape == raised)
        };
        has(false) && has(true)
    });
    println!("SAY {track:?}");
    let mut shot = |ground: f64, raised: f64| {
        let f = file(&v, ground, raised);
        use_it(&mut w, &mut v, f);
        v.set_mode(Mode::Overview);
        v.reset_overview();
        let mine = shoot(&mut w, &mut v);
        assert!(is_drawn(&v));
        mine
    };
    let same = shot(0.0, 0.0);
    let ground = shot(4.0, 0.0);
    let raised = shot(0.0, 4.0);
    let both = shot(4.0, 4.0);
    for other in [&same, &ground, &raised] {
        assert!(differ(&both, other) > 100, "{}", differ(&both, other));
    }
    assert!(w.text.contains("Only its look is new."), "{}", w.text);
    // Hidden it is the game's, to the pixel: two that nobody has moved are the same.
    w.click("Take it away", |ui| v.ui(ui));
    let f = file(&v, 0.0, 0.0);
    use_it(&mut w, &mut v, f);
    v.reset_overview();
    let mine = shoot(&mut w, &mut v);
    v.screen.picture.my_block.as_mut().expect("it").is_shown = false;
    let games = shoot(&mut w, &mut v);
    assert_eq!(differ(&mine, &games), 0);
}

/// Pictures for the review: from the side, with what is driven on, with grounds and a jump, from the driver's place, and on a phone.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn pictures_of_own_blocks() {
    use super::camera::Fly;
    use super::ghost_lines::renders;
    use serde_json::json;
    use tmds_core::blocks::{GROUND_RULE, Ground};
    use tmds_render::Camera;
    let Some(shared) = gpu("pictures_of_own_blocks") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = rom_view(&w);
    let striped = |r: &mut Recipe| {
        let fields = (0..64).map(|n| match (n / 8, n % 8) {
            (2..=5, 3 | 4) => Some(Ground::Boost),
            (_, 0 | 1) => Some(Ground::Grass),
            _ => None,
        });
        r.grounds = Some((GROUND_RULE, fields.collect()));
    };
    let shot = |w: &Window, v: &mut TracksView, what: &str| {
        let file = renders::folder().join(format!("own_{what}.png"));
        renders::shoot(w, &shared, &file, |ui| v.ui(ui));
    };
    // From the side, so high that one sees over the road.
    let beside = |v: &mut TracksView, nth: usize| {
        let place = {
            let track = &v.opened.as_ref().expect("a track").track;
            let mut mine = track.placement.pieces.iter().filter(|p| p.wears.is_some());
            mine.nth(nth).expect("one of them").matrix.to_f64()
        };
        let m = place.map(|r| r.map(|v| v as f32));
        let at = |x: f32, y: f32, z: f32| -> [f32; 3] {
            std::array::from_fn(|k| m[3][k] + x * m[0][k] + y * m[1][k] + z * m[2][k])
        };
        let camera = Camera {
            eye: at(-34.0, 13.0, 34.0),
            target: at(1.0, 0.0, 0.0),
            fov_y: 0.9,
            ..Default::default()
        };
        v.set_mode(Mode::Fly);
        v.fly = Fly::from_camera(&camera, v.fly.speed);
    };
    select(&mut w, &mut v, "sta/hard/2");
    for (name, kind, cm, has_grounds) in [
        ("hill", Kind::Hill, 200, false),
        ("jump", Kind::Jump, 150, false),
        ("grounds", Kind::Hill, 150, true),
    ] {
        let file = match has_grounds {
            true => block(&v, 0x02, striped, kind, cm),
            false => block(&v, 0x02, |_| (), kind, cm),
        };
        use_it(&mut w, &mut v, file);
        for nth in 0..5 {
            beside(&mut v, nth);
            settle_whole(&mut w, &mut v);
            shot(&w, &mut v, &format!("{name}_{nth}"));
        }
    }
    let file = hill(&v, 200);
    use_it(&mut w, &mut v, file);
    // Over the hill: what somebody sees who drives there.
    let call = |w: &Window, name: &str, params| {
        let host = w.host.shell();
        let done = host
            .session()
            .call(tmds_session::Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    // Or the card with the keys is over it.
    v.now_knows_keys(true);
    call(&w, "drive.start", json!({ "skin": 0 }));
    // Only until the car is there: the clock runs from then on, and nothing is ever quiet again.
    let patience = crate::test_ui::Patience::new();
    while v.playback.state().drive.wheel().is_none() {
        w.frame(Vec::new(), |ui| v.ui(ui));
        patience.check("the wheel");
    }
    call(&w, "drive.hold", json!({ "accelerate": true }));
    for steps in [270, 24, 24, 24] {
        call(&w, "drive.step", json!({ "steps": steps }));
        let at = {
            let s = v.playback.state();
            s.drive.wheel().expect("the wheel").step_now()
        };
        shot(&w, &mut v, &format!("drive_{at}"));
    }
    call(&w, "drive.stop", json!({ "keep": false }));
    w.size = [390, 760];
    v.look_at_my_block(1);
    settle_whole(&mut w, &mut v);
    shot(&w, &mut v, "phone");
}
