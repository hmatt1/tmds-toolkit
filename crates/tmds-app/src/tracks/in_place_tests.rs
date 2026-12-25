//! Models of other makers in the place of the game's, on the game's own tracks through the view's real UI (ignored by default; these fail, never pass, without `TMDS_ROM`). What a
//! `.glb` does there is in `my_block_tests.rs`.

use std::rc::Rc;

use tmds_core::pieces::{Environment, model_file};
use tmds_core::tracks::TimeOfDay;
use tmds_models::{Spec, Use};
use tmds_render::RenderModel;

use super::TracksView;
use super::camera::Mode;
use super::film_tests::{gpu, settle_whole};
use super::ghost_tests::rom_view;
use super::in_place::{OwnModel, Worn};
use super::my_block_tests::{block, lifted, saved};
use super::scene::Converter;
use super::view_tests::{assert_no_gpu_errors, picture};
use crate::test_ui::Window;
use crate::viewers::SourceView as _;

fn open(w: &mut Window, v: &mut TracksView, track: &str) {
    v.select(track).unwrap_or_else(|e| panic!("{track}: {e}"));
    settle_whole(w, v);
    v.set_mode(Mode::Overview);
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

/// The pieces with this number, and the model that the first of them has.
fn pieces(v: &TracksView, id: u8) -> (Vec<usize>, String) {
    let track = &v.opened.as_ref().expect("a track").track;
    let all = track.placement.pieces.iter().enumerate();
    let all: Vec<_> = all.filter(|(_, p)| p.id == id).collect();
    let model = &all.first().expect("one of them").1.model;
    let same = all.iter().filter(|(_, p)| p.model == *model);
    let path = model_file(model).to_ascii_lowercase();
    (same.map(|(i, _)| *i).collect(), path)
}

/// The game's own model in the light of the track, as whoever changes it gets it.
fn games(v: &TracksView, path: &str) -> RenderModel {
    let picture = &v.screen.picture;
    let spec = Spec {
        path: path.to_owned(),
        usage: Use::Model,
    };
    let colours = picture.stage().expect("a stage").plan.colours();
    let read = |p: &str| picture.read(p);
    let made = Converter::default().convert(colours, &spec, &read);
    made.expect("converts").model
}

fn raised(mut model: RenderModel, by: f32) -> RenderModel {
    let corners = model.meshes.iter_mut().flat_map(|m| &mut m.primitives);
    for v in corners.flat_map(|p| &mut p.vertices) {
        v.position[1] += by;
    }
    model
}

/// Puts it onto the graphics card and into the picture.
fn wear(v: &mut TracksView, pieces: &[usize], path: &str, model: &RenderModel) -> Worn {
    let gpu = v.screen.gpu.as_ref().expect("a graphics card");
    let mut renderer = gpu.shared.renderer.borrow_mut();
    let own = OwnModel::new(model, &mut renderer).expect("it fits");
    Worn {
        pieces: pieces.into(),
        instead_of: path.to_owned(),
        model: Rc::new(own),
    }
}

/// The picture with these.
fn with(w: &mut Window, v: &mut TracksView, worn: Vec<Worn>) -> Vec<u8> {
    v.screen.picture.wear(worn);
    shoot(w, v)
}

/// The game's own model in its own place changes no pixel, at any time of day, near and from afar.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_same_model_changes_no_pixel() {
    let Some(shared) = gpu("the_same_model_changes_no_pixel") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = rom_view(&w);
    // On the ground, above it, and Rally with its pillars.
    for (track, id) in [
        ("sta/practice/0", 0x02),
        ("sta/easy/1", 0x73),
        ("ral/practice/4", 0x2d),
    ] {
        open(&mut w, &mut v, track);
        let (all, path) = pieces(&v, id);
        for time in TimeOfDay::ALL {
            v.set_time_of_day(time);
            settle_whole(&mut w, &mut v);
            for mode in [Mode::Overview, Mode::Start] {
                v.set_mode(mode);
                v.screen.picture.wear(Vec::new());
                let before = shoot(&mut w, &mut v);
                let model = games(&v, &path);
                let worn = wear(&mut v, &all, &path, &model);
                v.screen.picture.wear(vec![worn]);
                let after = shoot(&mut w, &mut v);
                let off = differ(&before, &after);
                assert_eq!(off, 0, "{track} {time:?} {mode:?}");
            }
        }
        v.screen.picture.wear(Vec::new());
    }
}

/// Some pieces and not the others; two of them at once, beside a `.glb`; another one in each picture; and gone again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn each_piece_wears_its_own() {
    let Some(shared) = gpu("each_piece_wears_its_own") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = rom_view(&w);
    open(&mut w, &mut v, "sta/practice/0");
    let before = shoot(&mut w, &mut v);
    let (all, path) = pieces(&v, 0x02);
    assert!(all.len() > 2, "{all:?}");
    let model = games(&v, &path);
    let first = wear(&mut v, &all[..1], &path, &raised(model.clone(), 6.0));
    let last = wear(
        &mut v,
        &all[all.len() - 1..],
        &path,
        &raised(model.clone(), 6.0),
    );
    let one = with(&mut w, &mut v, vec![first.clone()]);
    let other = with(&mut w, &mut v, vec![last.clone()]);
    let both = with(&mut w, &mut v, vec![first.clone(), last.clone()]);
    let off = |a: &[u8]| differ(a, &before);
    assert!(
        off(&one) > 100 && off(&other) > 100,
        "{} {}",
        off(&one),
        off(&other)
    );
    assert!(differ(&one, &other) > 100);
    // Each pixel is as with the one or as with the other, and both can be seen.
    let pixels = |a: &[u8]| a.as_chunks::<4>().0.to_vec();
    let all_three = pixels(&both)
        .into_iter()
        .zip(pixels(&one))
        .zip(pixels(&other));
    for ((both, one), other) in all_three {
        assert!(both == one || both == other);
    }
    assert!(differ(&both, &one) > 100 && differ(&both, &other) > 100);

    // Beside a file of somebody's own, for another block.
    let (finish, _) = pieces(&v, 0x07);
    assert!(!finish.is_empty());
    let file = lifted(&saved(&v, (Environment::Stadium, 0x07), None, false), 3.0);
    v.show_block(&block(file));
    v.set_mode(Mode::Overview);
    v.reset_overview();
    let glb = with(&mut w, &mut v, Vec::new());
    let glb_and_one = with(&mut w, &mut v, vec![first.clone()]);
    // (The line about it makes the picture smaller.)
    let is_drawn = |v: &TracksView| v.screen.picture.my_block.as_ref().expect("it").is_drawn();
    assert!(is_drawn(&v) && differ(&glb_and_one, &glb) > 100);
    v.screen.picture.my_block = None;

    // As while somebody pulls at a point: a new one for each picture, and the last one is seen.
    for n in 0..60 {
        let new = wear(
            &mut v,
            &all[..1],
            &path,
            &raised(model.clone(), n as f32 * 0.1),
        );
        v.screen.picture.wear(vec![new]);
        v.screen.render_needed = true;
        w.frame(Vec::new(), |ui| v.ui(ui));
    }
    let again = wear(&mut v, &all[..1], &path, &raised(model, 6.0));
    v.reset_overview();
    assert_eq!(differ(&with(&mut w, &mut v, vec![again]), &one), 0);
    assert_eq!(
        differ(&with(&mut w, &mut v, Vec::new()), &before),
        0,
        "the game's again"
    );
    assert_eq!(v.screen.picture.errors.worn, None);
}

/// One block with a look for the ground and another one for raised, both on the same track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_look_for_the_ground_and_one_for_raised() {
    let Some(shared) = gpu("a_look_for_the_ground_and_one_for_raised") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = rom_view(&w);
    // The first track that has the straight in both forms.
    let forms = |v: &TracksView| {
        let track = &v.opened.as_ref().expect("a track").track;
        let all = track.placement.pieces.iter().enumerate();
        let all: Vec<_> = all.filter(|(_, p)| p.id == 0x02).collect();
        let mut models: Vec<&String> = all.iter().map(|(_, p)| &p.model).collect();
        models.sort_unstable();
        models.dedup();
        let of = |m: &String| {
            let its = all.iter().filter(|(_, p)| p.model == *m).map(|(i, _)| *i);
            (its.collect::<Vec<_>>(), model_file(m).to_ascii_lowercase())
        };
        models.into_iter().map(of).collect::<Vec<_>>()
    };
    let names = ["practice", "easy", "medium", "hard"].into_iter();
    let mut names = names.flat_map(|d| (0..5).map(move |n| format!("sta/{d}/{n}")));
    let forms = names.find_map(|name| {
        open(&mut w, &mut v, &name);
        Some(forms(&v)).filter(|f| f.len() == 2)
    });
    let forms = forms.expect("a track with both");
    v.reset_overview();
    let before = shoot(&mut w, &mut v);
    let mut worn = Vec::new();
    for ((pieces, path), by) in forms.iter().zip([3.0, 6.0]) {
        let model = raised(games(&v, path), by);
        worn.push(wear(&mut v, pieces, path, &model));
    }
    let [ground, air] = [0, 1].map(|i| vec![worn[i].clone()]);
    let ground = with(&mut w, &mut v, ground);
    let air = with(&mut w, &mut v, air);
    let both = with(&mut w, &mut v, worn);
    for other in [&before, &ground, &air] {
        assert!(differ(&both, other) > 100);
    }
}

/// More than a picture can have: the track stays, with the game's block in it, and somebody is told.
#[test]
#[ignore = "needs TMDS_ROM"]
fn too_much_leaves_the_track_alone() {
    let Some(shared) = gpu("too_much_leaves_the_track_alone") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 600]);
    let mut v = rom_view(&w);
    // 38 of one block.
    open(&mut w, &mut v, "sta/easy/1");
    let before = shoot(&mut w, &mut v);
    let (all, path) = pieces(&v, 0x73);
    let mut model = games(&v, &path);
    let mesh = model.meshes[0].clone();
    model.meshes = vec![mesh; 1000];
    let worn = wear(&mut v, &all, &path, &model);
    v.screen.picture.wear(vec![worn]);
    let after = shoot(&mut w, &mut v);
    assert_eq!(differ(&after, &before), 0);
    let picture = &v.screen.picture;
    assert!(picture.errors.worn.is_some());
    // It is not tried again by itself; another one is.
    v.screen.picture.wear(Vec::new());
    assert_eq!(v.screen.picture.errors.worn, None);
}
