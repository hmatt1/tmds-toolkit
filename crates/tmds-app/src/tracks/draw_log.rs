//! Tests only: what the Tracks view hands to the renderer, written down as text. It says that a frame is drawn as before without looking
//! at a picture, so it also works on wgpu's backend that draws nothing (`docs/app.md`).

use std::cell::RefCell;
use std::fmt::Write as _;

use tmds_render::{DrawInstance, Many, OffscreenTarget, OverlayDraw, Scene};

use super::held_over::PictureDraw;

thread_local! {
    /// `None` until a test asks for it: writing all of it down takes longer than the frame itself, which tests that measure must not see.
    static LOG: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Writes down the frames that this thread draws from now on.
pub fn start() {
    LOG.with(|l| *l.borrow_mut() = Some(Vec::new()));
}

/// FNV-1a.
pub fn hash(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A frame is about to be drawn. Everything of it but the pictures on the models, which the GPU alone has: which texture is replaced
/// is there, but not by which one.
pub fn note(
    target: &OffscreenTarget,
    (instances, all_of): (&[DrawInstance<'_>], &Many<'_>),
    scene: &Scene,
    overlays: &[OverlayDraw<'_>],
    over: &[PictureDraw],
) {
    if LOG.with(|l| l.borrow().is_none()) {
        return;
    }
    let mut all = format!("{scene:?}\n");
    let mut shadows = 0;
    for i in instances {
        let names: Vec<&str> = i.model.materials().iter().map(|m| &*m.name).collect();
        let texture = i.texture.map(|(slot, _)| slot);
        let triangles = i.model.triangle_count();
        writeln!(
            all,
            "{triangles} {names:?} {:?} {:?} {texture:?} {}",
            i.transform, i.materials, i.shadow
        )
        .expect("writes");
        shadows += usize::from(i.shadow);
    }
    let crowds = all_of.crowds;
    let many: usize = crowds.iter().map(|c| c.places.len()).sum();
    for c in crowds {
        writeln!(all, "{:?} {:?}", c.places, c.materials).expect("writes");
    }
    // Only where there are any, so that all other frames are written as ever.
    let many = match many {
        0 => String::new(),
        n => format!(" {n} in crowds"),
    };
    let mut lines = String::new();
    for o in overlays {
        writeln!(
            all,
            "{} {:?} {}",
            o.overlay.line_count(),
            o.matrix,
            o.depth_test
        )
        .expect("writes");
        let depth = if o.depth_test { "behind" } else { "through" };
        write!(lines, " {}{}", o.overlay.line_count(), &depth[..1]).expect("writes");
    }
    let points = all_of.strands.iter().flat_map(|d| d.strands);
    let points: usize = points.map(tmds_render::GpuStrands::len).sum();
    if points > 0 {
        let looks: Vec<_> = all_of.strands.iter().map(|d| d.look).collect();
        writeln!(all, "{points} {looks:?}").expect("writes");
        write!(lines, ", {points} points of strands").expect("writes");
    }
    if !over.is_empty() {
        let names: Vec<u32> = over.iter().map(|o| o.id.0).collect();
        writeln!(all, "{over:?}").expect("writes");
        write!(lines, ", over {names:?}").expect("writes");
    }
    let line = format!(
        "{}x{} {} models {shadows} shadows{many}, lines{lines}, {:016x}",
        target.width(),
        target.height(),
        instances.len(),
        hash(all.bytes())
    );
    LOG.with(|l| l.borrow_mut().iter_mut().for_each(|l| l.push(line.clone())));
}

/// The frames drawn since the last call.
pub fn take() -> Vec<String> {
    LOG.with(|l| {
        l.borrow_mut()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    })
}
