//! What lies over the picture. The game's own signs of the start are drawn into it (`docs/formats/race-display.md`). The track's labels and the
//! ghosts' names are still egui's text on top of it, so they are not in a picture without a window.

use eframe::egui;
use tmds_core::graphics2d::{CellBank, Characters, Palette, compose_cell};
use tmds_render::{Camera, RgbaTexture, math};
use tmds_session::{Placed, StartLamp, StartSign};

use super::TracksView;
use super::camera::Mode;
use super::held_over::{PictureDraw, PictureId};
use super::scene::{Label, Lamp};

/// The countdown's cells and their colours (`CountdownDisplay::create`).
const SIGNS: &str = "graphics/2dsprites/common/hud/cell/hud_small";
const SIGNS_PALETTE: &str = "graphics/2dsprites/common/hud/cell/hud_ui_palette.nclr";
/// Where the game puts them on its screen.
const SIGN_AT: [i32; 2] = [128, 75];
/// In a frame of another shape they stay in the middle, and as high above it as on the DS.
const SIGN_ROOM: [f32; 2] = [0.5, 75.0 / 192.0];

/// The game's signs for the countdown.
#[derive(Default)]
pub enum Signs {
    /// Nobody has needed them yet.
    #[default]
    NotRead,
    /// Where the upper left corner of each lies, by [`StartSign::ALL`].
    Ready([[i32; 2]; 4]),
    /// They cannot be shown: plain numbers do it as well.
    Failed,
}

/// The number of a sign's cell (`CountdownDisplay::update`).
fn cell(sign: StartSign) -> usize {
    match sign {
        StartSign::One => 10,
        StartSign::Two => 11,
        StartSign::Three => 12,
        StartSign::Go => 13,
    }
}

/// The four signs, each with the place of its upper left corner.
///
/// # Errors
/// A file is missing or damaged.
pub fn read_signs(
    read: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Vec<(RgbaTexture, [i32; 2])>, String> {
    let file = |path: &str| read(path).ok_or_else(|| format!("{path} is not there"));
    let say = |e: tmds_core::graphics2d::Graphics2dError| e.to_string();
    let chars = Characters::parse(&file(&format!("{SIGNS}.ncgr"))?).map_err(say)?;
    let bank = CellBank::parse(&file(&format!("{SIGNS}.ncer"))?).map_err(say)?;
    let palette = Palette::parse(&file(SIGNS_PALETTE)?).map_err(say)?;
    let one = |sign: StartSign| {
        let c = compose_cell(&bank, cell(sign), &chars, &palette, 0).map_err(say)?;
        let texture = RgbaTexture {
            name: sign.text().into(),
            width: c.image.width(),
            height: c.image.height(),
            rgba: c.image.into_rgba(),
        };
        Ok((texture, [SIGN_AT[0] + c.left, SIGN_AT[1] + c.top]))
    };
    StartSign::ALL.into_iter().map(one).collect()
}

/// How high above a car its name is (u).
const NAME_HEIGHT: f32 = 2.4;

/// Where a world point is in the view, `None` behind the camera or outside the view.
pub(super) fn project(rect: egui::Rect, c: &Camera, p: [f32; 3]) -> Option<egui::Pos2> {
    let view = math::look_at(c.eye, c.target, c.up);
    let aspect = rect.width() / rect.height().max(1.0);
    // Only x, y and w are used, so any clip planes do.
    let proj = math::perspective(c.fov_y, aspect, 1.0, 2.0);
    let q = math::transform_point(p, &math::mul4(&view, &proj));
    if q[3] <= 0.1 || !q.iter().all(|v| v.is_finite()) {
        return None;
    }
    let at = egui::pos2(
        rect.left() + (q[0] / q[3] + 1.0) * 0.5 * rect.width(),
        rect.top() + (1.0 - q[1] / q[3]) * 0.5 * rect.height(),
    );
    rect.contains(at).then_some(at)
}

/// Where a label that belongs at `want` covers none of `taken`: there, else just above what is in its way, else just below.
/// `None` when that is outside the view.
fn free_place(want: egui::Rect, taken: &[egui::Rect], view: egui::Rect) -> Option<egui::Rect> {
    const GAP: f32 = 2.0;
    let in_the_way = |r: egui::Rect| taken.iter().find(|t| t.shrink(0.01).intersects(r)).copied();
    if in_the_way(want).is_none() {
        return Some(want);
    }
    [true, false].into_iter().find_map(|up| {
        let mut r = want;
        // Every step passes one of them for good.
        while let Some(t) = in_the_way(r) {
            let by = if up {
                t.top() - GAP - r.bottom()
            } else {
                t.bottom() + GAP - r.top()
            };
            r = r.translate(egui::vec2(0.0, by));
        }
        view.contains_rect(r).then_some(r)
    })
}

/// A text on a dark ground at a place in the view, or beside it where `taken` leaves room. The place it takes; `None` when
/// there is no room for it.
pub(super) fn draw_label(
    ui: &egui::Ui,
    rect: egui::Rect,
    at: egui::Pos2,
    text: &str,
    [r, g, b]: [u8; 3],
    taken: &[egui::Rect],
) -> Option<egui::Rect> {
    let painter = ui.painter().with_clip_rect(rect);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = egui::Color32::from_rgb(r, g, b);
    let text = painter.layout_no_wrap(text.to_owned(), font, color);
    let bg = egui::Rect::from_center_size(at, text.size() + egui::vec2(10.0, 4.0));
    let bg = free_place(bg, taken, rect)?;
    painter.rect_filled(bg, 5.0, egui::Color32::from_black_alpha(190));
    let place = egui::Align2::CENTER_CENTER.anchor_size(bg.center(), text.size());
    painter.galley(place.min, text, color);
    Some(bg)
}

/// The track's own labels, each where it belongs. The places they take.
pub fn draw_labels(
    ui: &egui::Ui,
    rect: egui::Rect,
    camera: &Camera,
    labels: &[Label],
) -> Vec<egui::Rect> {
    let place = |l: &Label| {
        let at = project(rect, camera, l.at)?;
        let [r, g, b, _] = l.color;
        draw_label(ui, rect, at, &l.text, [r, g, b], &[])
    };
    labels.iter().filter_map(place).collect()
}

impl TracksView {
    /// The game's sign for this moment, for the frame.
    pub(super) fn start_over(&mut self) -> Vec<PictureDraw> {
        let sign = self.playback.state().start_sign();
        let Some(sign) = sign else { return Vec::new() };
        if matches!(self.signs, Signs::NotRead) {
            self.signs = self.load_signs().map_or(Signs::Failed, Signs::Ready);
        }
        if self.screen.picture.over.error.is_some() {
            self.signs = Signs::Failed;
        }
        let Signs::Ready(places) = &self.signs else {
            return Vec::new();
        };
        vec![PictureDraw {
            id: PictureId(sign as u32),
            at: places[sign as usize],
            room: SIGN_ROOM,
        }]
    }

    fn load_signs(&mut self) -> Option<[[i32; 2]; 4]> {
        let library = &self.library;
        let signs = read_signs(&|path| library.read(path)).ok()?;
        let mut places = [[0; 2]; 4];
        for ((i, (image, at)), place) in (0u32..).zip(signs).zip(&mut places) {
            if !self.screen.put_picture(PictureId(i), &image) {
                return None;
            }
            *place = at;
        }
        Some(places)
    }

    /// The same in plain numbers, if the game's own pictures cannot be shown: whoever drives has to know when to go.
    pub(super) fn plain_sign(&self) -> Option<StartSign> {
        let sign = self.playback.state().start_sign();
        sign.filter(|_| matches!(self.signs, Signs::Failed))
    }

    /// The lamp at the start, for the frame.
    pub(super) fn start_lamp(&self) -> Lamp {
        match self.playback.state().start_lamp() {
            StartLamp::Red => Lamp::Red,
            StartLamp::Amber => Lamp::Amber,
            StartLamp::Green => Lamp::Green,
        }
    }

    /// The names over the cars, but for the one the camera is behind. They make room for the labels at `taken` and for each
    /// other, the first of the list first; one that finds no room is left out.
    pub(super) fn ghost_names(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        camera: &Camera,
        cars: &[Placed],
        taken: &mut Vec<egui::Rect>,
    ) {
        if !self.playback.names {
            return;
        }
        // Whoever drives sees it from their own car.
        let followed = self.playback.focus().filter(|_| !self.is_driving());
        let followed = followed.map(|(m, _)| m);
        for c in cars {
            if !c.name_tag || self.mode == Mode::Follow && followed == Some(c.key) {
                continue;
            }
            let mut at = c.parts.body.m[3].map(|v| v as f32 / 4096.0);
            at[1] += NAME_HEIGHT;
            if let Some(p) = project(rect, camera, at) {
                let name = self.playback.name(c.key);
                taken.extend(draw_label(
                    ui,
                    rect,
                    p,
                    &name,
                    self.playback.color(c.key),
                    taken,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_project_where_the_camera_looks() {
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(400.0, 200.0));
        let c = Camera {
            eye: [0.0, 0.0, 10.0],
            target: [0.0; 3],
            ..Camera::default()
        };
        let mid = project(rect, &c, [0.0; 3]).expect("in view");
        assert!((mid - rect.center()).length() < 0.01, "{mid:?}");
        // Up in the world is up on the screen, +x is right.
        let p = project(rect, &c, [1.0, 1.0, 0.0]).expect("in view");
        assert!(p.x > mid.x && p.y < mid.y);
        assert_eq!(project(rect, &c, [0.0, 0.0, 20.0]), None, "behind");
        assert_eq!(project(rect, &c, [100.0, 0.0, 0.0]), None, "outside");
    }

    #[test]
    fn labels_make_room_for_each_other() {
        let view = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
        let label =
            |x: f32, y: f32| egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(60.0, 20.0));
        let want = label(100.0, 100.0);
        assert_eq!(free_place(want, &[], view), Some(want));
        assert_eq!(free_place(want, &[label(200.0, 100.0)], view), Some(want));
        // One in the way, then another one above that: over both, still in the same column.
        let mut taken = vec![label(110.0, 105.0)];
        let first = free_place(want, &taken, view).expect("room");
        assert_eq!((first.center().x, first.bottom()), (100.0, 93.0));
        taken.push(first);
        let second = free_place(want, &taken, view).expect("room");
        assert_eq!(second.bottom(), first.top() - 2.0);
        assert!(taken.iter().all(|t| !t.intersects(second)));
        // At the upper edge it goes below; with no room at all it is left out.
        let top = free_place(label(100.0, 12.0), &[label(100.0, 14.0)], view).expect("room");
        assert_eq!(top.top(), 26.0);
        assert_eq!(free_place(want, &[view], view), None);
    }
}
