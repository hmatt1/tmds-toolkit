//! The page *Tracks* (`docs/studio/layout.md` 1): all races, platform tracks, puzzles and one's own tracks in one list, each with a picture from above, the
//! medal that somebody has there, and their best time. A click opens the track.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{CustomSource, Track, TrackKind, TrackSource};
use tmds_session::build::BuiltTrack;
use tmds_session::{Grade, PlaybackPlay, Score, goals_of, retries_text};
use web_time::{Duration, Instant};

use super::scene::{AUTHOR, BRONZE, GOLD, SILVER, time_text};
use super::{DataState, GO_ON_BUILDING, TracksView, from_above};
use crate::phone;

/// How large the pictures are, in pixels.
const PICTURE: [usize; 2] = [256, 154];
/// Making pictures may take so long in one turn; one is made in any case.
const BUDGET: Duration = Duration::from_millis(10);
/// So long Home waits for the track that was in the builder the last time, which comes out of the library: another one in its place would change under the finger.
const COMES: Duration = Duration::from_secs(4);
/// A card is at least so wide.
const CARD: f32 = 186.0;
/// So many races are in each group of the game: with more in a row there would always be a gap.
const IN_A_ROW: f32 = 5.0;
const GAP: f32 = 10.0;
/// What is below its picture.
const WORDS: f32 = 46.0;
/// The same on a phone, where each is a row with a small picture; on its side there are two in a row.
const ROW: f32 = 68.0;

/// Which tracks the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Which {
    #[default]
    All,
    Races,
    Platform,
    Puzzles,
    Yours,
}

const ALL: [(Which, &str); 5] = [
    (Which::All, "All"),
    (Which::Races, "Races"),
    (Which::Platform, "Platform"),
    (Which::Puzzles, "Puzzles"),
    (Which::Yours, "Yours"),
];

/// A track: of a save, by its number, as slots of two saves are called the same; 0 is none.
type Key = (u32, TrackSource);

struct Card {
    picture: Option<egui::TextureHandle>,
    /// From bronze up.
    goals: Vec<(Grade, u32)>,
}

#[derive(Default)]
pub struct Pick {
    typed: String,
    which: Which,
    env: Option<Environment>,
    /// As far as somebody has seen them.
    cards: HashMap<Key, Card>,
    best: Rc<HashMap<TrackSource, Score>>,
    /// Since when Home waits for the track in the builder.
    waits: Option<Instant>,
}

/// One of the list.
struct Listed {
    key: Key,
    is_built: bool,
    /// What it is listed under.
    group: String,
    env: Option<Environment>,
    name: String,
    /// What is said of it as long as nobody has driven there.
    small: String,
}

impl Listed {
    fn is(&self, which: Which) -> bool {
        let is_own = self.is_built || self.key.0 != 0;
        match which {
            Which::All => true,
            Which::Yours => is_own,
            _ if is_own => false,
            Which::Races => self.key.1.kind == TrackKind::Race,
            Which::Platform => self.key.1.kind == TrackKind::Platform,
            Which::Puzzles => self.key.1.kind == TrackKind::Puzzle,
        }
    }

    /// Every word that is typed is in its name or in that of its group.
    fn is_found(&self, typed: &str) -> bool {
        let all = format!("{} {}", self.name, self.group).to_lowercase();
        let mut words = typed.split_whitespace();
        words.all(|w| all.contains(&w.to_lowercase()))
    }
}

pub fn colour_of(g: Grade) -> egui::Color32 {
    let [r, g, b] = match g {
        Grade::Bronze => BRONZE,
        Grade::Silver => SILVER,
        Grade::Gold => GOLD,
        Grade::Author => AUTHOR,
    };
    egui::Color32::from_rgb(r, g, b)
}

/// "Gold 0:42.10", or on a platform track "Gold: no retries": what to beat.
fn to_beat(goals: &[(Grade, u32)], is_platform: bool) -> Option<String> {
    let (_, goal) = goals.iter().find(|(g, _)| *g == Grade::Gold)?;
    Some(match is_platform {
        true if *goal == 0 => "Gold: no retries".to_owned(),
        true => format!("Gold: {} or fewer", retries_text(*goal)),
        false => format!("Gold {}", time_text(i32::try_from(*goal).ok()?)),
    })
}

/// The frame of something large that can be clicked, as buttons have it.
pub fn plate(ui: &egui::Ui, r: &egui::Response) {
    let look = ui.style().interact(r);
    let fill = match r.hovered() || r.has_focus() {
        true => ui.visuals().widgets.hovered.weak_bg_fill,
        false => ui.visuals().faint_bg_color,
    };
    let stroke = match r.hovered() || r.has_focus() {
        true => look.fg_stroke,
        false => ui.visuals().widgets.noninteractive.bg_stroke,
    };
    let inside = egui::StrokeKind::Inside;
    ui.painter().rect(r.rect, 6.0, fill, stroke, inside);
}

/// One of several filters, as wide as a finger needs it.
pub fn one_of<T: PartialEq>(ui: &mut egui::Ui, now: &mut T, one: T, text: &str) {
    let least = egui::vec2(phone::at_least(ui, 0.0), 0.0);
    let button = egui::Button::selectable(*now == one, text).min_size(least);
    if ui.add(button).clicked() {
        *now = one;
    }
}

/// The size of what is said below a name.
const SMALL: f32 = 12.0;

/// What is said below a name: paler, and still to be read by everybody.
pub fn small(ui: &egui::Ui, text: impl Into<String>) -> egui::RichText {
    let v = ui.visuals();
    let pale = v.weak_text_color().lerp_to_gamma(v.text_color(), 0.5);
    egui::RichText::new(text).size(SMALL).color(pale)
}

/// One line that is cut off where it has no room.
pub fn line(ui: &egui::Ui, at: egui::Pos2, wide: f32, text: egui::RichText) -> f32 {
    let mut job = egui::text::LayoutJob::default();
    text.append_to(
        &mut job,
        ui.style(),
        egui::FontSelection::Default,
        egui::Align::LEFT,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(0.0));
    let galley = ui.painter().layout_job(job);
    let high = galley.size().y;
    ui.painter().galley(at, galley, ui.visuals().text_color());
    high
}

impl TracksView {
    /// Reads what is read once. Whether there are tracks now.
    pub(super) fn has_tracks(&mut self) -> bool {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        self.refresh_names();
        matches!(self.state, DataState::Ready(_))
    }

    pub(super) fn take_best_ones(&mut self, all: &Rc<HashMap<TrackSource, Score>>) {
        self.pick.best = Rc::clone(all);
    }

    /// The page. `medals`: only races, and their medal ghosts drive as soon as one is open. Whether a track was opened.
    pub(super) fn pick_page(&mut self, ui: &mut egui::Ui, medals: bool) -> bool {
        if !self.has_tracks() {
            if let DataState::Failed(e) = &self.state {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            return false;
        }
        self.filters(ui, medals);
        ui.add_space(4.0);
        let all = self.listed();
        let which = if medals {
            Which::Races
        } else {
            self.pick.which
        };
        let (typed, env) = (&self.pick.typed, self.pick.env);
        let has_own = all.iter().any(|l| l.is(Which::Yours));
        let fits = |l: &&Listed| {
            l.is(which) && env.is_none_or(|e| l.env.is_none_or(|of| of == e)) && l.is_found(typed)
        };
        let shown: Vec<&Listed> = all.iter().filter(fits).collect();
        let mut clicked = None;
        let mut wanted = None;
        egui::ScrollArea::vertical()
            .id_salt(("pick a track", which as u8, env.map(Environment::index)))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if shown.is_empty() {
                    ui.add_space(12.0);
                    ui.label(match which == Which::Yours && !has_own {
                        true => "Tracks that you build are here, and those in a save of the game, once you have added its file.",
                        false => "No track is called that.",
                    });
                }
                for group in shown.chunk_by(|a, b| a.group == b.group) {
                    ui.add_space(8.0);
                    ui.strong(&group[0].group);
                    ui.add_space(2.0);
                    self.cards(ui, group, &mut clicked, &mut wanted);
                }
                ui.add_space(12.0);
            });
        self.make_pictures(ui.ctx(), wanted);
        let clicked = clicked.map(|l| (l.key, l.is_built));
        clicked.is_some_and(|(key, is_built)| {
            let is_open = self.open_picked(key, is_built);
            if medals && is_open {
                let play = PlaybackPlay {
                    go_behind: true,
                    ..PlaybackPlay::of()
                };
                self.playback.studio.send(play);
            }
            is_open
        })
    }

    fn filters(&mut self, ui: &mut egui::Ui, medals: bool) {
        let is_phone = phone::held(ui.ctx()) == phone::Held::Upright;
        ui.horizontal_wrapped(|ui| {
            let wide = if is_phone {
                ui.available_width()
            } else {
                220.0
            };
            // On its side all of it fits into one row, or there would be none for a track.
            let is_low = phone::held(ui.ctx()) == phone::Held::Lying;
            if is_low {
                ui.spacing_mut().button_padding.x = 5.0;
                ui.spacing_mut().item_spacing.x = 2.0;
            }
            let field = egui::TextEdit::singleline(&mut self.pick.typed)
                .hint_text("Search")
                .min_size(egui::vec2(0.0, phone::at_least(ui, 0.0)))
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(if is_low { 120.0 } else { wide });
            let field = ui.add(field);
            field.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search tracks")
            });
            if is_phone {
                ui.end_row();
                ui.spacing_mut().button_padding.x = 8.0;
            }
            if !medals {
                for (which, text) in ALL {
                    one_of(ui, &mut self.pick.which, which, text);
                }
                if is_phone {
                    ui.end_row();
                } else {
                    ui.separator();
                }
            }
            one_of(ui, &mut self.pick.env, None, "Everywhere");
            for env in Environment::ALL {
                one_of(ui, &mut self.pick.env, Some(env), env.name());
            }
        });
    }

    /// All tracks: one's own first, as whoever has built one looks for it.
    fn listed(&mut self) -> Vec<Listed> {
        self.make_rows();
        let mut all = Vec::new();
        {
            let s = self.playback.state();
            let kit = s.building.kit();
            let built = s.doc.all_built();
            all.extend(built.filter_map(|(n, t): (u32, &Arc<BuiltTrack>)| {
                let record = s.building.record(n)?;
                // A solution is where its puzzle is.
                if record.solves().is_some() {
                    return None;
                }
                Some(Listed {
                    key: (0, kit?.source(t, record)),
                    is_built: true,
                    group: "Your tracks".into(),
                    env: Some(t.layout.environment()),
                    name: t.name.to_string(),
                    small: t.layout.environment().name().into(),
                })
            }));
        }
        for (save, source, name, small) in self.own.all_shown() {
            all.push(Listed {
                key: (save, source),
                is_built: false,
                group: "Your tracks from the game".into(),
                env: source.folder_environment,
                name,
                small,
            });
        }
        let DataState::Ready(data) = &self.state else {
            return all;
        };
        for (i, e) in data.entries.iter().enumerate() {
            let env = e.header.as_ref().ok().map(|h| h.environment);
            let env = env.or(e.source.folder_environment);
            let at = env.map_or("", Environment::name);
            let level = e.source.difficulty.map_or("", |d| self.words.difficulty(d));
            all.push(Listed {
                key: (0, e.source),
                is_built: false,
                group: match e.source.kind {
                    TrackKind::Race => format!("{at} \u{b7} Races: {level}"),
                    TrackKind::Platform => "Platform tracks".into(),
                    TrackKind::Puzzle => "Puzzles".into(),
                    _ => "What the track editor begins with".into(),
                },
                env,
                name: self.names.get(i).cloned().unwrap_or_default(),
                small: match &e.header {
                    Ok(_) => level.to_owned(),
                    Err(_) => "cannot be read".into(),
                },
            });
        }
        all
    }

    fn cards<'l>(
        &self,
        ui: &mut egui::Ui,
        group: &[&'l Listed],
        clicked: &mut Option<&'l Listed>,
        wanted: &mut Option<Vec<(Key, bool)>>,
    ) {
        let held = phone::held(ui.ctx());
        let is_rows = held != phone::Held::No;
        let room = ui.available_width() - 4.0;
        let (columns, high) = if is_rows {
            (if held == phone::Held::Lying { 2 } else { 1 }, ROW)
        } else {
            let columns = ((room + GAP) / (CARD + GAP)).floor().clamp(1.0, IN_A_ROW);
            let wide = (room - (columns - 1.0) * GAP) / columns;
            let share = PICTURE[1] as f32 / PICTURE[0] as f32;
            (columns as usize, wide * share + WORDS)
        };
        let wide = (room - (columns as f32 - 1.0) * GAP) / columns as f32;
        for row in group.chunks(columns) {
            let gap = if is_rows { 4.0 } else { GAP };
            let (all, _) = ui.allocate_exact_size(egui::vec2(room, high), egui::Sense::hover());
            ui.add_space(gap - ui.spacing().item_spacing.y);
            if !ui.is_rect_visible(all) {
                continue;
            }
            for (i, l) in row.iter().enumerate() {
                let left = all.left() + i as f32 * (wide + GAP);
                let at =
                    egui::Rect::from_min_size(egui::pos2(left, all.top()), egui::vec2(wide, high));
                let id = ui.scope_id().with(("track", l.key));
                let r = ui.interact(at, id, egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &l.name));
                if !self.pick.cards.contains_key(&l.key) {
                    wanted.get_or_insert_default().push((l.key, l.is_built));
                }
                self.card(ui, &r, l, is_rows);
                if r.clicked() {
                    *clicked = Some(l);
                }
            }
        }
    }

    fn card(&self, ui: &egui::Ui, r: &egui::Response, l: &Listed, is_row: bool) {
        plate(ui, r);
        let at = r.rect.shrink(1.0);
        let share = PICTURE[0] as f32 / PICTURE[1] as f32;
        let picture = match is_row {
            true => egui::vec2(at.height() * share, at.height()),
            false => egui::vec2(at.width(), at.width() / share),
        };
        let picture = egui::Rect::from_min_size(at.min, picture);
        let card = self.pick.cards.get(&l.key);
        if let Some(t) = card.and_then(|c| c.picture.as_ref()) {
            egui::Image::new(t).corner_radius(5.0).paint_at(ui, picture);
        }
        let words = match is_row {
            true => egui::pos2(picture.right() + 10.0, at.center().y - 20.0),
            false => egui::pos2(at.left() + 8.0, picture.bottom() + 5.0),
        };
        let wide = at.right() - 8.0 - words.x;
        let name = egui::RichText::new(&l.name).strong();
        let below = words + egui::vec2(0.0, line(ui, words, wide, name) + 2.0);
        let goals = card.map_or(&[][..], |c| &c.goals[..]);
        let is_platform = l.key.1.kind == TrackKind::Platform;
        let Some(best) = self.pick.best.get(&l.key.1).filter(|_| l.key.0 == 0) else {
            let text = to_beat(goals, is_platform).unwrap_or_else(|| l.small.clone());
            line(ui, below, wide, small(ui, text));
            return;
        };
        let mut left = below.x;
        if let Some(grade) = best.grade(goals) {
            let middle = egui::pos2(left + 6.0, below.y + 8.0);
            ui.painter().circle_filled(middle, 5.5, colour_of(grade));
            left += 17.0;
        }
        let text = egui::RichText::new(format!("Your best {}", best.text())).size(SMALL);
        line(ui, egui::pos2(left, below.y), wide - (left - below.x), text);
    }

    /// The next ones that somebody sees and that are not there yet.
    fn make_pictures(&mut self, ctx: &egui::Context, wanted: Option<Vec<(Key, bool)>>) {
        let Some(wanted) = wanted else { return };
        let since = Instant::now();
        for (key, is_built) in wanted {
            let card = self.make_card(ctx, key, is_built);
            self.pick.cards.insert(key, card);
            if since.elapsed() > BUDGET {
                break;
            }
        }
        ctx.request_repaint();
    }

    /// For other lists.
    pub(super) fn small_picture(&self, track: &TrackSource) -> Option<egui::TextureHandle> {
        self.pick.cards.get(&(0, *track))?.picture.clone()
    }

    pub(super) fn makes_a_picture(&mut self, ctx: &egui::Context, of: &[TrackSource]) -> bool {
        let mut all = of.iter().map(|t| (0, *t));
        let next = all.find(|key| !self.pick.cards.contains_key(key));
        let Some(key) = next.filter(|_| self.has_tracks()) else {
            return false;
        };
        let card = self.make_card(ctx, key, key.1.layout.is_some());
        self.pick.cards.insert(key, card);
        true
    }

    fn make_card(&mut self, ctx: &egui::Context, key: Key, is_built: bool) -> Card {
        let track = self.place_for_a_picture(key, is_built);
        let goals = track.as_ref().map_or_else(Vec::new, |t| goals_of(t.medals));
        let balloon = self.options.balloon_variant;
        let world = track.and_then(|t| self.ground_of(Arc::new(t), balloon));
        // One without a start has no ground to drive on, and no picture.
        let world = world.and_then(|read| read(balloon).ok()?().ok());
        let picture = world.map(|w| {
            let image = from_above::draw(&w.track, PICTURE);
            ctx.load_texture("a track from above", image, egui::TextureOptions::LINEAR)
        });
        Card { picture, goals }
    }

    fn place_for_a_picture(&mut self, (save, source): Key, is_built: bool) -> Option<Track> {
        let (DataState::Ready(data), Some(rom)) = (&self.state, &self.rom) else {
            return None;
        };
        if is_built {
            let placed = self.place_built(&data.library, rom, source, None);
            return placed.ok().map(|(track, _)| track);
        }
        if let Some(from @ CustomSource::Slot(_)) = source.as_custom() {
            let placed = self
                .own
                .place_in(save, &data.library, rom, from, None, self.options);
            return placed.ok().map(|(track, _)| track);
        }
        let track = rom.with_views(|_, vfs| data.library.load(vfs, &source, self.options).ok());
        track.ok().flatten()
    }

    /// Whether it is shown now.
    fn open_picked(&mut self, (save, source): Key, is_built: bool) -> bool {
        self.leave_the_builder_for_another();
        self.open_no_last_built();
        if is_built {
            return self.open_built(source);
        }
        self.own.leave();
        if save != 0 {
            self.own.go_to(save);
        }
        self.open(source);
        self.reveal = true;
        true
    }

    /// What somebody goes on with who opens this view: "Go on building" or "Go on", the name, and its picture.
    pub(super) fn goes_on_with(&mut self, ctx: &egui::Context) -> Option<super::GoesOn> {
        if matches!(self.state, DataState::NotRead) {
            // First the page is there, and in the next turn what takes time.
            self.state = DataState::Reading;
            ctx.request_repaint();
            return None;
        }
        if !self.has_tracks() {
            return None;
        }
        let built = {
            let s = self.playback.state();
            let number = s
                .building
                .open()
                .or_else(|| s.building.with_id(self.builder.last_one()?))
                .or(self.builder.just_built);
            number.and_then(|n| {
                let (t, record) = (s.doc.built(n)?, s.building.record(n)?);
                Some((t.name.to_string(), s.building.kit()?.source(t, record)))
            })
        };
        if built.is_none() && self.builder.last_one().is_some_and(|id| !id.is_empty()) {
            let left =
                COMES.saturating_sub(self.pick.waits.get_or_insert_with(Instant::now).elapsed());
            if !left.is_zero() {
                ctx.request_repaint_after(left);
                return None;
            }
        }
        let (what, name, key, is_built) = if let Some((name, source)) = built {
            (GO_ON_BUILDING, name, (0, source), true)
        } else if let Some(name) = self.open_name() {
            let source = self.selected?;
            let is_slot = matches!(source.as_custom(), Some(CustomSource::Slot(_)));
            let save = if is_slot { self.own.current() } else { 0 };
            (
                "Go on with",
                name,
                (save, source),
                self.shown_built().is_some(),
            )
        } else {
            let source = TrackSource::parse(&self.last_track)?;
            let DataState::Ready(data) = &self.state else {
                return None;
            };
            let at = data.entries.iter().position(|e| e.source == source)?;
            (
                "Go on with",
                self.names.get(at)?.clone(),
                (0, source),
                false,
            )
        };
        if !self.pick.cards.contains_key(&key) {
            let card = self.make_card(ctx, key, is_built);
            self.pick.cards.insert(key, card);
        }
        let picture = self.pick.cards.get(&key).and_then(|c| c.picture.clone());
        Some(super::GoesOn {
            what,
            name,
            picture,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(name: &str, group: &str, of: &str) -> Listed {
        Listed {
            key: (0, TrackSource::parse(of).expect("a track")),
            is_built: false,
            group: group.into(),
            env: None,
            name: name.into(),
            small: String::new(),
        }
    }

    #[test]
    fn a_track_is_found_by_its_name_and_its_group() {
        let l = listed(
            "Stadium A1",
            "Stadium \u{b7} Races: Practice",
            "sta/practice/0",
        );
        for typed in ["", "a1", "STADIUM", "practice a1", "  races "] {
            assert!(l.is_found(typed), "{typed}");
        }
        assert!(!l.is_found("a1 desert"));
        let is = |of| ALL.map(|(w, _)| listed("", "", of).is(w));
        assert_eq!(is("sta/easy/0"), [true, true, false, false, false]);
        assert_eq!(is("pla/easy/0"), [true, false, true, false, false]);
        assert_eq!(is("puz/easy/0"), [true, false, false, true, false]);
    }

    #[test]
    fn it_is_said_what_to_beat() {
        let goals = |gold| [(Grade::Bronze, 9), (Grade::Gold, gold)];
        assert_eq!(
            to_beat(&goals(42 * 4096), false).as_deref(),
            Some("Gold 0:42.00")
        );
        assert_eq!(
            to_beat(&goals(0), true).as_deref(),
            Some("Gold: no retries")
        );
        assert_eq!(
            to_beat(&goals(2), true).as_deref(),
            Some("Gold: 2 retries or fewer")
        );
        assert_eq!(to_beat(&[(Grade::Bronze, 9)], false), None);
    }
}
