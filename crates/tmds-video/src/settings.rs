//! What somebody chooses for a film, and what follows from it before anything is drawn: its length, about how big it gets, and whether it can be
//! made at all.

use crate::Error;
use crate::clock::{Clock, Ratio};

/// How much room a film may take, for how good it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// To send in a message.
    Small,
    #[default]
    Good,
    /// To keep, or to edit further.
    Best,
}

/// The sound's bits a second. Windows and Chrome take only 96, 128, 160 and 192 thousand.
pub const SOUND_BITS: u32 = 192_000;
/// The shortest side a film can have. Encoders refuse smaller ones, each at another size.
pub const MIN_SIDE: u32 = 64;
/// The longest film, in seconds.
pub const MAX_SECONDS: f64 = 4.0 * 3600.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Width and height in pixels, both even.
    pub size: (u32, u32),
    /// Pictures a second.
    pub rate: Ratio,
    pub quality: Quality,
    /// The first step that is shown. The countdown is before 0.
    pub from_step: i64,
    /// The step after the last one that is shown.
    pub to_step: i64,
    /// How fast the race goes by: 1/4 is slow motion. From 1/16 to 16, in whole numbers up to 1000.
    pub speed: Ratio,
    /// For now there is sound at speed 1 only.
    pub sound: bool,
}

/// What a level of H.264 allows: its number, blocks of 16 x 16 a second, blocks in a picture, and bits a second in the profile *High*
/// (tables A-1 and A-2 of the standard).
const LEVELS: [(u8, u32, u32, u32); 9] = [
    (30, 40_500, 1620, 12_500_000),
    (31, 108_000, 3600, 17_500_000),
    (32, 216_000, 5120, 25_000_000),
    (40, 245_760, 8192, 25_000_000),
    (41, 245_760, 8192, 62_500_000),
    (42, 522_240, 8704, 62_500_000),
    (50, 589_824, 22_080, 168_750_000),
    (51, 983_040, 36_864, 300_000_000),
    (52, 2_073_600, 36_864, 300_000_000),
];

/// For the visitor.
pub(crate) const NOT_AT_THIS_SPEED: &str =
    "Videos have sound only at normal speed for now, so this one will be silent.";

impl Settings {
    /// Whether a film of this speed can have sound.
    #[must_use]
    pub fn can_be_heard(&self) -> bool {
        self.speed.num == self.speed.den
    }

    /// These, without sound where there can be none.
    pub(crate) fn as_far_as_heard(&self) -> Self {
        Self {
            sound: self.sound && self.can_be_heard(),
            ..self.clone()
        }
    }

    #[must_use]
    pub fn clock(&self) -> Clock {
        Clock::new(self.from_step, self.to_step, self.rate, self.speed)
    }

    /// # Errors
    /// [`Error::Invalid`] with the field and why. Nothing is changed to make it fit.
    pub fn check(&self) -> Result<(), Error> {
        self.check_pictures()?;
        let (w, h) = self.size;
        let bad = |field, why: String| Err(Error::Invalid { field, why });
        if w % 2 != 0 || h % 2 != 0 {
            let (w, h) = (w & !1, h & !1);
            return bad(
                "size",
                format!("a video's width and height have to be even, such as {w} x {h}"),
            );
        }
        if self.level().is_none() {
            return bad(
                "size",
                format!(
                    "{w} x {h} is too much at this rate: a video may have 4096 x 2304 at 56 a second, or fewer pixels and more pictures"
                ),
            );
        }
        Ok(())
    }

    /// As [`Settings::check`], for numbered pictures: those may have odd sizes, and no level.
    ///
    /// # Errors
    /// As [`Settings::check`].
    pub fn check_pictures(&self) -> Result<(), Error> {
        let bad = |field, why: String| Err(Error::Invalid { field, why });
        let (w, h) = self.size;
        if w.min(h) < MIN_SIDE || w.max(h) > 8192 {
            return bad(
                "size",
                format!("{w} x {h} is not between {MIN_SIDE} and 8192 on each side"),
            );
        }
        let rate = self.rate;
        if rate.num == 0 || rate.den == 0 || !(1.0..=240.0).contains(&rate.as_f64()) {
            return bad("rate", "it is not between 1 and 240 a second".into());
        }
        if self.to_step <= self.from_step {
            return bad("to_step", "the end is not after the start".into());
        }
        let Ratio { num, den } = self.speed;
        let whole = (1..=1000).contains(&num) && (1..=1000).contains(&den);
        if !whole || num > 16 * den || den > 16 * num {
            return bad("speed", "it is not between 1/16 and 16".into());
        }
        if self.sound && !self.can_be_heard() {
            return bad("sound", NOT_AT_THIS_SPEED.into());
        }
        // Before the clock multiplies them.
        let steps = self.to_step.abs_diff(self.from_step);
        if steps > 16 * (MAX_SECONDS * 60.0) as u64 || self.clock().seconds() > MAX_SECONDS {
            return bad("to_step", "a video can be 4 hours long at most".into());
        }
        Ok(())
    }

    /// Bits a second for the pictures: 8 million for *Good* at 1920 x 1080 and 30 a second. Twice the pixels or the pictures need less than
    /// twice the bits, because they are more alike.
    #[must_use]
    pub fn video_bits(&self) -> u32 {
        let (w, h) = self.size;
        let pixels = f64::from(w) * f64::from(h) / (1920.0 * 1080.0);
        let base = match self.quality {
            Quality::Small => 4e6,
            Quality::Good => 8e6,
            Quality::Best => 20e6,
        };
        let bits = base * pixels.powf(0.75) * (self.rate.as_f64() / 30.0).powf(0.6);
        // To whole thousands, so that it is the same number on every system.
        ((bits / 1000.0).round() as u32).max(100) * 1000
    }

    /// The lowest level of H.264 that allows this, such as 42 for 4.2.
    #[must_use]
    pub fn level(&self) -> Option<u8> {
        let blocks = |side: u32| side.div_ceil(16);
        let (w, h) = (blocks(self.size.0), blocks(self.size.1));
        let picture = w.checked_mul(h)?;
        let second = f64::from(picture) * self.rate.as_f64();
        let bits = self.video_bits();
        let fits = |l: &&(u8, u32, u32, u32)| {
            // A side may have the square root of 8 pictures' blocks.
            let side = w.max(h);
            second <= f64::from(l.1)
                && picture <= l.2
                && bits <= l.3
                && side.saturating_mul(side) <= 8 * l.2
        };
        LEVELS.iter().find(fits).map(|l| l.0)
    }

    /// About how many bytes the film will have: mostly fewer, as encoders stay below their number of bits where little moves, and at times a little more, as they keep to it
    /// only more or less.
    #[must_use]
    pub fn about_bytes(&self) -> u64 {
        let clock = self.clock();
        let sound = if self.sound { SOUND_BITS } else { 0 };
        let bits = f64::from(self.video_bits()) + f64::from(sound);
        // In the index 8 bytes a picture, and some a block of sound.
        (bits / 8.0 * clock.seconds()) as u64 + 8 * clock.pictures() + 2000
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn some() -> Settings {
        Settings {
            size: (1920, 1080),
            rate: Ratio { num: 60, den: 1 },
            quality: Quality::Good,
            from_step: 0,
            to_step: 600,
            speed: Ratio::ONE,
            sound: true,
        }
    }

    #[test]
    fn levels_are_the_standards() {
        let level = |w, h, rate| {
            let rate = Ratio { num: rate, den: 1 };
            Settings {
                size: (w, h),
                rate,
                ..some()
            }
            .level()
        };
        assert_eq!(level(640, 360, 30), Some(30));
        assert_eq!(level(1280, 720, 30), Some(31));
        assert_eq!(level(1920, 1080, 30), Some(40));
        assert_eq!(level(1920, 1080, 60), Some(42));
        assert_eq!(level(1080, 1920, 60), Some(42));
        assert_eq!(level(3840, 2160, 30), Some(51));
        assert_eq!(level(3840, 2160, 60), Some(52));
        assert_eq!(level(3840, 2160, 120), None);
        // Few blocks, but one side is too long for a lower level.
        assert_eq!(level(4096, 64, 30), Some(40));
    }

    #[test]
    fn what_cannot_be_is_refused_with_the_field() {
        let refused = |s: Settings| match s.check() {
            Err(Error::Invalid { field, .. }) => field,
            other => panic!("{other:?}"),
        };
        some().check().expect("an ordinary film");
        let with = |size| Settings { size, ..some() };
        for size in [(0, 0), (1921, 1080), (1920, 1081), (62, 1080), (8192, 8192)] {
            assert_eq!(refused(with(size)), "size", "{size:?}");
        }
        with((1921, 1081))
            .check_pictures()
            .expect("numbered pictures may be odd");
        for (num, den) in [(0, 1), (1, 0), (241, 1), (1, 2)] {
            let rate = Ratio { num, den };
            assert_eq!(refused(Settings { rate, ..some() }), "rate");
        }
        for to_step in [0, -5, i64::MAX, 20_000_000] {
            assert_eq!(refused(Settings { to_step, ..some() }), "to_step");
        }
        for (num, den) in [
            (0, 1),
            (1, 0),
            (1, 17),
            (17, 1),
            (2000, 2000),
            (u32::MAX, u32::MAX),
        ] {
            let speed = Ratio { num, den };
            let sound = false;
            let s = Settings {
                speed,
                sound,
                ..some()
            };
            assert_eq!(refused(s), "speed", "{speed:?}");
        }
        let slow = Settings {
            speed: Ratio { num: 1, den: 4 },
            ..some()
        };
        assert_eq!(refused(slow.clone()), "sound");
        let silent = Settings {
            sound: false,
            ..slow
        };
        silent.check().expect("slow motion");
        assert_eq!(silent.clock().pictures(), 2407);
        let far = Settings {
            from_step: i64::MIN,
            to_step: i64::MAX,
            ..some()
        };
        assert_eq!(refused(far), "to_step");
    }

    #[test]
    fn the_size_follows_from_the_bits() {
        let s = some();
        assert_eq!(s.video_bits(), 12_126_000);
        let ten_seconds = s.about_bytes() as f64;
        assert!((15.2e6..15.8e6).contains(&ten_seconds), "{ten_seconds}");
        let silent = Settings {
            sound: false,
            ..s.clone()
        };
        let less = ten_seconds - silent.about_bytes() as f64;
        assert!((230e3..250e3).contains(&less), "{less}");
        let bits = |quality| {
            Settings {
                quality,
                ..s.clone()
            }
            .video_bits()
        };
        assert!(bits(Quality::Small) < bits(Quality::Good));
        assert!(bits(Quality::Good) < bits(Quality::Best));
    }
}
