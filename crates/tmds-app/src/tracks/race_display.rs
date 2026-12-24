//! The game's race display as pictures for the frame: its digits, their panels, and where each of them lies (`docs/formats/race-display.md` 5 and 6).
//! What it says comes from the session ([`RaceDisplay`]). Nothing here needs a window.

use std::collections::BTreeMap;

use tmds_core::graphics2d::{
    CellBank, Characters, FONTS_PATH, FontSet, Palette, TextBox, compose_cell, compose_text,
};
use tmds_core::hud::LapDigits;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::nsbmd::tex::DecodedTexture;
use tmds_render::RgbaTexture;
use tmds_session::{RaceDisplay, ShownSplit};

use super::foreground::Holder;
use super::held_over::{PictureDraw, PictureId};

const CELLS: &str = "graphics/2dsprites/common/hud/cell/";
const PANEL: &str = "graphics/hud/backing.nsbmd";
/// The font of the word over the retries (`RetriesPanel::create`), and where the game's sprites are.
const WORD_FONT: &str = "font20";
const SPRITES: &str = "graphics/2dsprites/common/";
const RETRIES: &[u8] = b"Retries";
/// After those of the start's signs.
const SHEET: PictureId = PictureId(4);
const SHEET_WIDTH: u32 = 512;

/// Where what is left over of a wide or high frame goes to.
const LOWER_LEFT: [f32; 2] = [0.0, 1.0];
const LOWER_RIGHT: [f32; 2] = [1.0, 1.0];
const TOP: [f32; 2] = [0.5, 0.0];

/// How high the lower digits stand.
const LOW: i32 = 179;
const STROKE: usize = 14;
/// Where the clock is when the laps are below it.
const LAPS_UP: i32 = -26;
/// Where the clock's digits end, and how high its panel is.
const DIGITS_END: i32 = 76;
const CLOCK_HIGH: i32 = 39;
/// Where the word before the retries begins, and how much room is behind it.
const WORD_AT: i32 = 4;
const WORD_GAP: i32 = 6;

/// The colours of a time: its first digit's cell, and those of its colon.
const CYAN: (usize, usize) = (0, 10);
const RED: (usize, usize) = (13, 23);
const WHITE: (usize, usize) = (26, 36);
const MINUS: usize = 12;
const PLUS: usize = 24;
/// The white one, for a clock that does not run yet.
const DASH: usize = 38;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Panel {
    Speed,
    /// Up to 9 laps, and more.
    Laps,
    ManyLaps,
    Split,
    SplitAlone,
    /// Ours: the clock's.
    Clock,
}

impl Panel {
    const ALL: [Self; 6] = [
        Self::Speed,
        Self::Laps,
        Self::ManyLaps,
        Self::Split,
        Self::SplitAlone,
        Self::Clock,
    ];

    /// Left, the lower edge counted from below, width, height; and whether it is mirrored (`HudBacking::draw`).
    fn quad(self) -> ([i32; 4], bool) {
        match self {
            Self::Speed => ([197, 6, 64, 32], false),
            Self::Laps => ([-21, 6, 79, 32], true),
            Self::ManyLaps => ([-6, 6, 79, 32], true),
            Self::Split => ([48, 132, 132, 60], false),
            Self::SplitAlone => ([48, 154, 132, 35], false),
            // The split's one, so that its right end lies as far from the last digit as the left one of the speed from the first.
            Self::Clock => ([-21, 4, 132, 35], true),
        }
    }

    /// The texture stretched over the pixels of the screen that it covers, and where they begin. As in the game a pixel takes the texel under its
    /// middle.
    fn stretch(self, t: &DecodedTexture) -> Part {
        let ([x, y, w, h], is_mirrored) = self.quad();
        // Heights are laid out with 43 units for a pixel, of which the screen's half has 4096 for 96.
        let up = |y: i32| 96.0 - f64::from(y - 96) * 43.0 * 96.0 / 4096.0;
        let (top, bottom) = (up(y + h), up(y));
        let (first, last) = (top.round() as i32, bottom.round() as i32);
        let mut rgba = Vec::with_capacity((w * (last - first) * 4) as usize);
        let texel = |v: f64, size: usize| ((v * size as f64) as usize).min(size - 1);
        for py in first..last {
            // It stands on its head.
            let v = 1.0 - (f64::from(py) + 0.5 - top) / (bottom - top);
            for px in 0..w {
                let u = (f64::from(px) + 0.5) / f64::from(w);
                let u = if is_mirrored { 1.0 - u } else { u };
                let texel = t.texels[texel(v, t.height) * t.width + texel(u, t.width)];
                // How the DS mixes: with 32nds, one more than the texel has.
                let a = f64::from(texel.alpha);
                let a = if a > 0.0 { (a + 1.0) / 32.0 } else { 0.0 };
                rgba.extend([0, 0, 0, (a * 255.0).round() as u8]);
            }
        }
        Part {
            size: [w as u32, (last - first) as u32],
            at: [x, first],
            rgba,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    /// `HUD_Small`: large digits and the stroke of the laps.
    Large(usize),
    /// `SplitTimeSprites`: the digits of times.
    Time(usize),
    /// "Retries", for a platform track.
    Retries,
    Panel(Panel),
}

/// A picture that is to go on the sheet. `at`: where it lies from its place on the screen.
struct Part {
    size: [u32; 2],
    at: [i32; 2],
    rgba: Vec<u8>,
}

/// Where a piece is on the sheet, and where it lies from its place on the screen.
type Place = ([u32; 4], [i32; 2]);

/// The word in the game's font, in the white of the other digits: the game has it in black on its other screen, on white, so how dark it is there is how
/// much of it there is here.
fn retries(read: &dyn Fn(&str) -> Option<Vec<u8>>, palette: &Palette) -> Option<Part> {
    let fonts = FontSet::from_chunk(&read(FONTS_PATH)?).ok()?;
    let font = fonts.get(WORD_FONT)?;
    let file = |ending: &str| read(&format!("{SPRITES}{}.{ending}", font.resource()));
    let bank = CellBank::parse(&file("ncer")?).ok()?;
    let chars = Characters::parse(&file("ncgr")?).ok()?;
    let layout = font.layout(RETRIES, &TextBox::default()).ok()?;
    let c = compose_text(&layout, &bank, &chars, palette, 0).ok()?;
    let mut part = Part {
        size: [c.image.width(), c.image.height()],
        at: [c.left, c.top],
        rgba: c.image.into_rgba(),
    };
    for p in part.rgba.as_chunks_mut::<4>().0 {
        *p = [255, 255, 255, p[3].min(255 - p[0])];
    }
    Some(part)
}

/// All pieces of the display in one picture.
pub struct Sheet {
    places: BTreeMap<Piece, Place>,
    /// How wide each digit of the laps is taken to be.
    laps: LapDigits,
}

impl Sheet {
    /// With the picture that has to be held for it.
    ///
    /// # Errors
    /// A file is missing or damaged.
    pub fn read(
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
        laps: &LapDigits,
    ) -> Result<(Self, RgbaTexture), String> {
        let file = |path: &str| read(path).ok_or_else(|| format!("{path} is not there"));
        let say = |e: tmds_core::graphics2d::Graphics2dError| e.to_string();
        let palette = file(&format!("{CELLS}hud_ui_palette.nclr"))?;
        let palette = Palette::parse(&palette).map_err(say)?;
        let mut all = Vec::new();
        let large: Vec<usize> = (0..10).chain([STROKE]).collect();
        let small: Vec<usize> = [CYAN, RED, WHITE]
            .into_iter()
            .flat_map(|(first, colon)| (first..first + 10).chain([colon]))
            .chain([MINUS, PLUS, DASH])
            .collect();
        for (name, cells, piece) in [
            ("hud_small", large, Piece::Large as fn(usize) -> Piece),
            ("splittimesprites", small, Piece::Time),
        ] {
            let chars = file(&format!("{CELLS}{name}.ncgr"))?;
            let chars = Characters::parse(&chars).map_err(say)?;
            let bank = CellBank::parse(&file(&format!("{CELLS}{name}.ncer"))?).map_err(say)?;
            for cell in cells {
                let c = compose_cell(&bank, cell, &chars, &palette, 0).map_err(say)?;
                let part = Part {
                    size: [c.image.width(), c.image.height()],
                    at: [c.left, c.top],
                    rgba: c.image.into_rgba(),
                };
                all.push((piece(cell), part));
            }
        }
        // Without it there is the number alone.
        all.extend(retries(read, &palette).map(|p| (Piece::Retries, p)));
        let model = Nsbmd::parse(&file(PANEL)?).map_err(|e| e.to_string())?;
        let textures = model.tex0.as_ref().ok_or("the panel has no texture")?;
        let texture = textures.decode(0, Some(0)).map_err(|e| e.to_string())?;
        for p in Panel::ALL {
            all.push((Piece::Panel(p), p.stretch(&texture)));
        }
        Ok(Self::pack(all, *laps))
    }

    fn pack(all: Vec<(Piece, Part)>, laps: LapDigits) -> (Self, RgbaTexture) {
        let mut places = BTreeMap::new();
        let (mut x, mut y, mut row) = (0, 0, 0);
        for (piece, p) in &all {
            let [w, h] = p.size;
            if x + w > SHEET_WIDTH {
                (x, y, row) = (0, y + row, 0);
            }
            places.insert(*piece, ([x, y, w, h], p.at));
            (x, row) = (x + w, row.max(h));
        }
        let height = (y + row).max(1);
        let mut rgba = vec![0; (SHEET_WIDTH * height * 4) as usize];
        for (piece, p) in &all {
            let [x, y, w, _] = places[piece].0;
            for (i, line) in p.rgba.chunks_exact((w * 4).max(1) as usize).enumerate() {
                let to = (((y + i as u32) * SHEET_WIDTH + x) * 4) as usize;
                rgba[to..to + line.len()].copy_from_slice(line);
            }
        }
        let texture = RgbaTexture {
            name: "race display".into(),
            width: SHEET_WIDTH,
            height,
            rgba,
        };
        (Self { places, laps }, texture)
    }

    /// The pictures of a display, for a frame of any shape. The last one is on top.
    pub fn draws(&self, d: &RaceDisplay) -> Vec<PictureDraw> {
        let mut out = Out {
            sheet: self,
            draws: Vec::with_capacity(48),
            room: LOWER_RIGHT,
        };
        out.speed(d.kmh);
        out.room = LOWER_LEFT;
        let has_laps = d.lap.1 > 1;
        if has_laps {
            out.laps(d.lap);
        }
        if d.is_clock_seen {
            let up = if has_laps { LAPS_UP } else { 0 };
            match d.retries {
                Some(n) => out.retries(n, up),
                None => out.clock(d.clock, up),
            }
        }
        if let Some(s) = &d.split {
            out.room = TOP;
            out.split(s);
        }
        out.draws
    }
}

/// What it takes of the lower edge of a picture of this size: how far the clock reaches from the left, the speed from the right, and both upwards.
/// The clock's panel fades out behind its digits, so they count.
pub fn lower_edge(size: eframe::egui::Vec2, has_laps: bool) -> [f32; 3] {
    let scale = (size.x / tmds_render::DS_SCREEN[0]).min(size.y / tmds_render::DS_SCREEN[1]);
    let ([speed, ..], _) = Panel::Speed.quad();
    let laps = if has_laps { -LAPS_UP } else { 0 };
    [DIGITS_END, 256 - speed, CLOCK_HIGH + laps].map(|v| v as f32 * scale)
}

/// The digits of a time, minutes first, as all clocks of the game have it.
pub(super) fn digits(raw: i32) -> [usize; 6] {
    // The game's most: 99:59 and 98 hundredths.
    let raw = raw.clamp(0, 0x0176_FFD7) as usize;
    let (seconds, hundredths) = (raw >> 12, ((raw & 0xFFF) * 100) >> 12);
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    [
        minutes / 10,
        minutes % 10,
        seconds / 10,
        seconds % 10,
        hundredths / 10,
        hundredths % 10,
    ]
}

struct Out<'a> {
    sheet: &'a Sheet,
    draws: Vec<PictureDraw>,
    room: [f32; 2],
}

impl Out<'_> {
    fn put(&mut self, piece: Piece, [x, y]: [i32; 2]) {
        let Some((part, at)) = self.sheet.places.get(&piece) else {
            return;
        };
        self.draws.push(PictureDraw {
            id: SHEET,
            part: Some(*part),
            at: [x + at[0], y + at[1]],
            room: self.room,
            fills: false,
        });
    }

    /// `Speedometer::update`.
    fn speed(&mut self, kmh: i32) {
        self.put(Piece::Panel(Panel::Speed), [0, 0]);
        let kmh = kmh.max(0) as usize;
        let all = [(kmh / 100).min(9), kmh / 10 % 10, kmh % 10];
        let first = all.iter().position(|d| *d != 0).unwrap_or(2);
        for (i, digit) in all.into_iter().enumerate().skip(first) {
            self.put(Piece::Large(digit), [252 - 11 * (3 - i as i32), LOW]);
        }
    }

    /// `LapCounter::setLapCount` and `update`, from right to left.
    fn laps(&mut self, (lap, laps): (i32, i32)) {
        let is_many = laps > 9;
        let (panel, right) = if is_many {
            (Panel::ManyLaps, 50)
        } else {
            (Panel::Laps, 33)
        };
        self.put(Piece::Panel(panel), [0, 0]);
        let number = |out: &mut Self, mut x: i32, n: i32| {
            // Two digits, as the game has room for.
            let n = n.clamp(0, 99) as usize;
            let tens = (n > 9).then_some(n / 10);
            for digit in std::iter::once(n % 10).chain(tens) {
                x -= out.sheet.laps.0[digit];
                out.put(Piece::Large(digit), [x, LOW]);
            }
            x
        };
        let x = number(self, right, laps) - 6;
        self.put(Piece::Large(STROKE), [x, LOW]);
        number(self, x, lap);
    }

    /// The game has it on its other screen, in black on white.
    fn clock(&mut self, raw: Option<i32>, up: i32) {
        self.put(Piece::Panel(Panel::Clock), [0, up]);
        // Without a sign: the first digit is as far from the side as the last one of the speed.
        self.time(raw, WHITE, None, [-6, 162 + up]);
    }

    /// In the clock's place on a platform track, as on the game's other screen (`RetriesPanel`).
    fn retries(&mut self, n: u32, up: i32) {
        self.put(Piece::Panel(Panel::Clock), [0, up]);
        let word = self.sheet.places.get(&Piece::Retries);
        let wide = word.map_or(0, |([_, _, w, _], at)| *w as i32 + at[0] + WORD_GAP);
        // On the line of the digits.
        self.put(Piece::Retries, [WORD_AT, LOW - 1 + up]);
        // As many digits as the panel has room for.
        for (i, digit) in n.min(999).to_string().bytes().enumerate() {
            let at = [WORD_AT + wide + 11 * i as i32, LOW + up];
            self.put(Piece::Large(usize::from(digit - b'0')), at);
        }
    }

    /// `raceHudShowSplitGhost`.
    fn split(&mut self, s: &ShownSplit) {
        let panel = if s.gap_raw.is_some() {
            Panel::Split
        } else {
            Panel::SplitAlone
        };
        self.put(Piece::Panel(panel), [0, 0]);
        self.time(Some(s.time_raw), WHITE, None, [88, 12]);
        if let Some(gap) = s.gap_raw {
            let (colour, sign) = if gap > 0 { (RED, PLUS) } else { (CYAN, MINUS) };
            self.time(Some(gap.saturating_abs()), colour, Some(sign), [88, 31]);
        }
    }

    /// `SplitTimeDisplay`: the first place is the sign's. `None`: dashes.
    fn time(
        &mut self,
        raw: Option<i32>,
        (zero, colon): (usize, usize),
        sign: Option<usize>,
        [mut x, y]: [i32; 2],
    ) {
        if let Some(sign) = sign {
            self.put(Piece::Time(sign), [x, y]);
        }
        x += 10;
        let all = raw.map(digits);
        for i in 0..6 {
            if i == 2 || i == 4 {
                self.put(Piece::Time(colon), [x, y]);
                x += 5;
            }
            let cell = all.map_or(DASH, |d| zero + d[i]);
            self.put(Piece::Time(cell), [x, y]);
            x += 10;
        }
    }
}

/// The game's race display in the view.
#[derive(Default)]
pub enum Shown {
    /// Nobody has needed it yet.
    #[default]
    NotRead,
    Ready(Sheet),
    /// It cannot be shown. Whoever drives has the app's own.
    Failed,
}

impl Shown {
    /// Its pictures. The sheet is made when the first one is needed.
    pub fn draws(
        &mut self,
        now: &RaceDisplay,
        laps: Option<&LapDigits>,
        held: &mut dyn Holder,
    ) -> Vec<PictureDraw> {
        if matches!(self, Self::NotRead) {
            let read = laps.and_then(|l| Sheet::read(&|path| held.read(path), l).ok());
            let read = read.filter(|(_, image)| held.hold(SHEET, image));
            *self = read.map_or(Self::Failed, |(sheet, _)| Self::Ready(sheet));
        }
        if held.has_failed() {
            *self = Self::Failed;
        }
        match self {
            Self::Ready(sheet) => sheet.draws(now),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not the game's.
    const LAPS: LapDigits = LapDigits([20, 5, 7, 9, 9, 9, 9, 9, 9, 13]);

    fn made_up() -> Sheet {
        let part = |at| Part {
            size: [4, 4],
            at,
            rgba: vec![255; 64],
        };
        let large = (0..15).map(Piece::Large);
        let all = large
            .chain((0..39).map(Piece::Time))
            .chain([Piece::Retries])
            .chain(Panel::ALL.map(Piece::Panel));
        Sheet::pack(all.map(|p| (p, part([0, 0]))).collect(), LAPS).0
    }

    /// Which pieces are drawn where.
    fn says(d: &RaceDisplay) -> Vec<(Piece, [i32; 2])> {
        let sheet = made_up();
        let which = |d: &PictureDraw| {
            let mut all = sheet.places.iter();
            let piece = all.find(|(_, (part, _))| Some(*part) == d.part);
            (*piece.expect("on the sheet").0, d.at)
        };
        sheet.draws(d).iter().map(which).collect()
    }

    const START: RaceDisplay = RaceDisplay {
        clock: None,
        is_clock_seen: true,
        retries: None,
        kmh: 0,
        lap: (1, 1),
        split: None,
    };

    fn larges(d: &RaceDisplay) -> Vec<(usize, i32)> {
        let all = says(d).into_iter();
        all.filter_map(|(p, at)| match p {
            Piece::Large(n) => Some((n, at[0])),
            _ => None,
        })
        .collect()
    }

    #[test]
    fn times_have_the_games_digits() {
        assert_eq!(digits(0), [0; 6]);
        assert_eq!(digits(-1), [0; 6]);
        // 1:02.50.
        assert_eq!(digits(62 * 4096 + 2048), [0, 1, 0, 2, 5, 0]);
        assert_eq!(digits(i32::MAX), [9, 9, 5, 9, 9, 8]);
    }

    #[test]
    fn speed_has_no_zeros_in_front() {
        let at = |kmh| larges(&RaceDisplay { kmh, ..START });
        assert_eq!(at(0), [(0, 241)]);
        assert_eq!(at(83), [(8, 230), (3, 241)]);
        assert_eq!(at(305), [(3, 219), (0, 230), (5, 241)]);
        assert_eq!(at(1234), [(9, 219), (3, 230), (4, 241)]);
    }

    #[test]
    fn laps_are_there_if_there_is_more_than_one() {
        let at = |lap| {
            let all = larges(&RaceDisplay { lap, ..START });
            all.into_iter().skip(1).collect::<Vec<_>>()
        };
        assert_eq!(at((1, 1)), []);
        // From the right: each digit as wide as it is, and 6 for the stroke.
        assert_eq!(at((1, 3)), [(3, 24), (STROKE, 18), (1, 13)]);
        assert_eq!(
            at((9, 12)),
            [(2, 43), (1, 38), (STROKE, 32), (9, 19)],
            "from 10 laps on it is further right"
        );
        // The clock makes room for them.
        let clock = |lap| {
            let all = says(&RaceDisplay { lap, ..START });
            let clock = all.iter().find(|(p, _)| *p == Piece::Panel(Panel::Clock));
            clock.expect("the clock").1[1]
        };
        assert_eq!((clock((1, 1)), clock((1, 3))), (0, -26));
    }

    #[test]
    fn retries_are_in_the_clocks_place() {
        let at = |retries, is_clock_seen| {
            let all = says(&RaceDisplay {
                retries,
                is_clock_seen,
                ..START
            });
            let is_there = |p| all.iter().any(|(q, _)| *q == p);
            // Behind the speed.
            let digits = all.iter().skip(2).filter_map(|(p, _)| match p {
                Piece::Large(n) => Some(*n),
                _ => None,
            });
            let time = all.iter().any(|(p, _)| matches!(p, Piece::Time(_)));
            (is_there(Piece::Retries), digits.collect::<Vec<_>>(), time)
        };
        assert_eq!(at(None, true), (false, vec![], true));
        assert_eq!(at(Some(0), true), (true, vec![0], false));
        assert_eq!(at(Some(12), true), (true, vec![1, 2], false));
        assert_eq!(at(Some(u32::MAX), true).1, [9, 9, 9]);
        // They blink as the final time does.
        assert_eq!(at(Some(3), false), (false, vec![], false));
    }

    #[test]
    fn a_split_is_cyan_or_red() {
        let cells = |gap_raw| {
            let split = ShownSplit {
                time_raw: 4096,
                gap_raw,
            };
            let d = RaceDisplay {
                split: Some(split),
                is_clock_seen: false,
                ..START
            };
            let all = says(&d);
            let times = all.iter().filter_map(|(p, at)| match p {
                Piece::Time(n) if at[1] == 31 => Some(*n),
                _ => None,
            });
            let short = all
                .iter()
                .any(|(p, _)| *p == Piece::Panel(Panel::SplitAlone));
            (times.collect::<Vec<_>>(), short)
        };
        assert_eq!(cells(Some(0)), (vec![12, 0, 0, 10, 0, 0, 10, 0, 0], false));
        assert_eq!(
            cells(Some(-4096)),
            (vec![12, 0, 0, 10, 0, 1, 10, 0, 0], false)
        );
        assert_eq!(
            cells(Some(4096)),
            (vec![24, 13, 13, 23, 13, 14, 23, 13, 13], false)
        );
        assert_eq!(cells(None), (vec![], true));
    }

    /// Where nothing is left over they are where the game has them; else each goes to its edge.
    #[test]
    fn panels_go_to_the_edges() {
        let split = Some(ShownSplit {
            time_raw: 0,
            gap_raw: None,
        });
        let all = made_up().draws(&RaceDisplay {
            lap: (1, 3),
            split,
            ..START
        });
        for d in all {
            let want = match d.at {
                [x, _] if x >= 197 => LOWER_RIGHT,
                _ if d.at[1] < 60 && d.at[0] >= 48 => TOP,
                _ => continue,
            };
            assert_eq!(d.room, want, "{d:?}");
        }
    }

    #[test]
    fn its_picture_has_a_name_of_its_own() {
        let signs = tmds_session::StartSign::ALL;
        assert!(signs.iter().all(|s| *s as u32 != SHEET.0));
    }
}
