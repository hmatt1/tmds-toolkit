//! What the game draws over the picture of a race: its race display, the signs of the start, and the white of a fade, in this order. What there is in
//! a moment is the session's to say ([`tmds_session::Over`]); here the pictures for it are read, held, and laid out. It needs no window, so a film
//! has the same as the screen.
//!
//! For each frame: [`Foreground::draws`] with what holds the pictures, then [`super::picture::Frame::over`]. A film asks for the moment with
//! `State::over(.., Audience::Film)`, and waits for `Session::prepare_looks` before it draws one.

use tmds_core::hud::LapDigits;
use tmds_render::RgbaTexture;
use tmds_session::{Over, StartSign};

use super::fade;
use super::held_over::{PictureDraw, PictureId};
use super::over::Signs;
use super::race_display::Shown;
use crate::rom_source::RomSource;

/// Where the pictures come from and where they are held.
pub trait Holder {
    /// A file of the game.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// Holds a picture under this name from now on ([`super::held_over::HeldOver::put`]). Whether it can.
    fn hold(&mut self, id: PictureId, image: &RgbaTexture) -> bool;
    /// Whether those that were held turned out not to fit.
    fn has_failed(&self) -> bool;
}

#[derive(Default)]
pub struct Foreground {
    /// Without a game there are none, and no race display.
    laps: Option<LapDigits>,
    signs: Signs,
    display: Shown,
    /// The picture for the fades is there.
    has_white: bool,
}

impl Foreground {
    pub fn new(rom: Option<&RomSource>) -> Self {
        let laps = rom.and_then(|r| r.with_views(|rom, _| LapDigits::from_rom(rom)).ok()?);
        Self {
            laps,
            ..Self::default()
        }
    }

    /// The pictures of a moment, the last one on top. What it needs for the first time is read and held now.
    pub fn draws(&mut self, now: &Over, held: &mut dyn Holder) -> Vec<PictureDraw> {
        let mut all = Vec::new();
        if let Some(d) = &now.display {
            all.extend(self.display.draws(d, self.laps.as_ref(), held));
        }
        if let Some(sign) = now.sign {
            all.extend(self.signs.draw(sign, held));
        }
        // Before it is needed: nothing is uploaded while a race goes on.
        self.has_white = self.has_white || held.hold(fade::WHITE, &fade::steps());
        all.extend(fade::draw(now.white).filter(|_| self.has_white));
        all
    }

    /// Whether the game's race display is there to be shown.
    pub fn has_display(&self) -> bool {
        matches!(self.display, Shown::Ready(_))
    }

    /// The sign that has to be shown in plain numbers, because the game's own pictures cannot be: whoever drives has to know when to go.
    pub fn plain(&self, sign: Option<StartSign>) -> Option<StartSign> {
        sign.filter(|_| matches!(self.signs, Signs::Failed))
    }
}

#[cfg(test)]
mod tests {
    use tmds_session::RaceDisplay;

    use super::*;

    /// Holds everything, or nothing, and has no files.
    struct Held(Vec<PictureId>, bool);

    impl Holder for Held {
        fn read(&self, _: &str) -> Option<Vec<u8>> {
            None
        }

        fn hold(&mut self, id: PictureId, _: &RgbaTexture) -> bool {
            self.0.push(id);
            self.1
        }

        fn has_failed(&self) -> bool {
            false
        }
    }

    /// Without the game's files there is still the white, and somebody is told to show the sign.
    #[test]
    fn what_cannot_be_read_is_left_out() {
        let mut held = Held(Vec::new(), true);
        let mut f = Foreground::default();
        let now = Over {
            display: Some(RaceDisplay {
                clock: None,
                is_clock_seen: true,
                retries: None,
                kmh: 0,
                lap: (1, 1),
                split: None,
            }),
            sign: Some(StartSign::Two),
            white: 16,
        };
        assert_eq!(f.plain(now.sign), None, "nobody has tried yet");
        let all = f.draws(&now, &mut held);
        assert_eq!(all.iter().map(|d| d.id).collect::<Vec<_>>(), [fade::WHITE]);
        assert!(!f.has_display());
        assert_eq!(f.plain(now.sign), now.sign);
        f.draws(&now, &mut held);
        assert_eq!(held.0, [fade::WHITE], "only once");
        // Where nothing can be held there is no white either.
        let mut f = Foreground::default();
        assert!(f.draws(&now, &mut Held(Vec::new(), false)).is_empty());
    }
}
