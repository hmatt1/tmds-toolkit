//! The places of the app (`docs/studio/layout.md`): the bar that leads to them, the way back, and the pages that only lead on: *Home*, *Explore the game* and,
//! on a phone, *More*. What the other pages show is in `library/` and in the views.

use eframe::egui;
use tmds_core::tracks::TrackSource;

use super::flow::{FILES_VIEW, FIRST_VIEW, NEWS_OF, Page};
use super::{INTO_THE_GAME, TmdsApp, view_named};
use crate::library::index::{BLOCK, DRIVE, GHOST, Item, PROGRAM, TRACK};
use crate::library::pages::{self, Act, State, Thing};
use crate::library::store::Trouble;
use crate::phone::{self, Held};
use crate::save::Kind;
use crate::tracks::pick::{line, one_of, plate, small};
use crate::tracks::{GO_ON_BUILDING, part};
use crate::viewers::GoesOn;

/// The places in the bar, and what they are called there and on their pages.
const PLACES: [(Page, &str); 7] = [
    (Page::Home, "Home"),
    (Page::Tracks, "Tracks"),
    (Page::Replays, "Replays"),
    (Page::Build, "Build"),
    (Page::Ai, pages::PROGRAMS),
    (Page::Library, "Library"),
    (Page::Explore, "Explore the game"),
];
/// Those that a thumb reaches at once; *More* has the others.
const FOR_A_THUMB: [Page; 4] = [Page::Home, Page::Tracks, Page::Replays, Page::Build];

/// What there is to explore, and what is said of it.
const EXPLORE: [(&str, &str); 6] = [
    (
        "Blocks",
        "All pieces that tracks are built of, and a way to change one",
    ),
    ("Cars", "The three cars, and everything they can wear"),
    ("Pictures", "Menus, sprites and letters"),
    ("Sounds", "Engines, crashes, voices"),
    ("Texts", "Every line, in all languages"),
    (FILES_VIEW, "The game's files as they are"),
];

/// How wide a page is at most that only leads on.
const PAGE: f32 = 980.0;
/// The same of one that is read.
const TEXT: f32 = 640.0;
const GAP: f32 = 12.0;
/// So many new things are on Home.
const NEW_ONES: usize = 5;

/// Which ghosts the page *Replays* has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Whose {
    #[default]
    All,
    Mine,
    Others,
    /// The tries of a computer that has learnt to drive.
    Trainings,
    /// The game's own.
    Medals,
}

const WHOSE: [(Whose, &str); 5] = [
    (Whose::All, "All"),
    (Whose::Mine, "Yours"),
    (Whose::Others, "From others"),
    (Whose::Trainings, "Trainings"),
    (Whose::Medals, "Medal ghosts"),
];

/// What a tile shows beside its words.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Flag,
    Play,
    Blocks,
    None,
}

fn name_of(page: Page) -> &'static str {
    let all = PLACES.iter().find(|(p, _)| *p == page);
    match page {
        Page::More => "More",
        Page::Bin => "Recycle bin",
        Page::Share => "Share this track",
        Page::Settings => "Settings",
        Page::IntoGame => INTO_THE_GAME,
        _ => all.map_or("", |(_, name)| name),
    }
}

impl TmdsApp {
    // --- where somebody is ----------------------------------------------------------------------------------

    /// In every frame, before anything is drawn: notes from which place an open track, or a part of the game, was opened, whatever has led there.
    pub(super) fn follow_page(&mut self) {
        let desk = &mut self.desk;
        let is_place = PLACES.iter().any(|(p, _)| *p == desk.was_on);
        if desk.page == Page::Views && is_place {
            desk.from = desk.was_on;
        }
        // One that was opened there leads back there.
        if desk.page != desk.was_on && is_place | (desk.was_on == Page::More) {
            desk.by_more = desk.was_on == Page::More;
        }
        // What belongs to a track that is in the builder lies over that, and leads back into it.
        let is_there = |page| matches!(page, Page::Views | Page::Share | Page::IntoGame);
        desk.for_building &= is_there(desk.page) || !is_there(desk.was_on);
        desk.was_on = desk.page;
    }

    /// After the page was drawn: out of the builder it goes to the place from which somebody went there.
    pub(super) fn follow_the_way_out(&mut self, ctx: &egui::Context) {
        let (place, for_building) = (name_of(self.desk.from), self.desk.for_building);
        let mut views = self.source_views.iter_mut();
        if views.any(|v| v.is_behind_the_builder(place, for_building)) && self.is_at_tracks() {
            self.go_to(self.desk.from);
            ctx.request_repaint();
        }
    }

    pub(super) fn is_at_tracks(&self) -> bool {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        let tracks = view_named(&titles, FIRST_VIEW);
        tracks.is_some() && self.mode == tracks && self.desk.page == Page::Views
    }

    /// Which place is marked in the bar.
    pub(super) fn place_now(&self) -> Page {
        let of = |page| match page {
            Page::Bin => Page::Library,
            Page::Views if !self.is_at_tracks() => Page::Explore,
            // An open track is of the place where it was opened; Home only leads there.
            Page::Views | Page::Share if self.desk.from == Page::Home => Page::Tracks,
            Page::Views | Page::Share => self.desk.from,
            page => page,
        };
        let page = match self.desk.page {
            Page::IntoGame => match self.behind(Page::IntoGame) {
                Some(page @ (Page::Single | Page::Build)) => page,
                // Out of the builder, as this one is.
                _ => Page::Share,
            },
            page => page,
        };
        match page {
            Page::Single => of(self.desk.back),
            page => of(page),
        }
    }

    /// Where "back" leads. `None`: there is nothing behind it.
    pub(super) fn leads_back(&self) -> Option<Page> {
        self.behind(self.desk.page)
    }

    pub(super) fn behind(&self, page: Page) -> Option<Page> {
        match page {
            Page::Home => None,
            Page::Views if self.desk.game.is_none() => None,
            Page::Views => Some(self.desk.from),
            Page::Bin => Some(Page::Library),
            Page::Share => Some(Page::Views),
            // To the builder, or to the page of the block.
            Page::IntoGame => {
                let one = self.desk.into_game.as_ref();
                Some(one.map_or(Page::Views, |one| one.back()))
            }
            Page::Single => Some(self.desk.back),
            page if self.desk.by_more && !FOR_A_THUMB.contains(&page) && page != Page::More => {
                Some(Page::More)
            }
            _ => Some(Page::Home),
        }
    }

    fn go_to(&mut self, page: Page) {
        self.desk.page = page;
    }

    pub(super) fn explore(&mut self, title: &str) {
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, title);
        self.go_to(Page::Views);
    }

    /// The view of the tracks has the builder in it, or the block editor.
    fn is_building(&self) -> bool {
        let view = self.mode.and_then(|i| self.source_views.get(i));
        view.is_some_and(|v| v.title() == FIRST_VIEW && v.is_about().is_none())
    }

    /// The name of what is shown.
    fn page_name(&self) -> String {
        match self.desk.page {
            Page::Views => self.view_name(),
            page => name_of(page).to_owned(),
        }
    }

    fn view_name(&self) -> String {
        let view = self.mode.and_then(|i| self.source_views.get(i));
        let name = view.map(|v| v.is_about().unwrap_or_else(|| v.title().to_owned()));
        name.unwrap_or_else(|| FILES_VIEW.to_owned())
    }

    /// What the button says that leads back.
    pub(super) fn name_behind(&self) -> String {
        match self.leads_back() {
            // Without a game the first page has what there is.
            Some(Page::Home | Page::Views) if self.desk.game.is_none() => {
                let save = !self.desk.saves.is_empty();
                if save { "Your save" } else { "Home" }.into()
            }
            Some(Page::Views) if self.is_building() => "The builder".into(),
            Some(Page::Views) => self.view_name(),
            Some(Page::Single) => "The block".into(),
            Some(page) => name_of(page).into(),
            None => String::new(),
        }
    }

    // --- the bars -------------------------------------------------------------------------------------------

    /// Those that lead somewhere now: without a game there is nothing to drive on, but a library all the same.
    fn places_there(&self) -> impl Iterator<Item = (Page, &'static str)> + use<> {
        let has_game = self.desk.game.is_some();
        // Programs can join before there is one; in a browser that page only says that they can't.
        let needs_none = |page| match page {
            Page::Home | Page::Library => true,
            page => page == Page::Ai && pages::HERE == pages::Place::Computer,
        };
        let all = PLACES.into_iter();
        all.filter(move |(page, _)| has_game || needs_none(*page))
    }

    /// On a computer: all places in a row, and at its end what is no place.
    pub(super) fn places_bar(&mut self, ui: &mut egui::Ui) {
        let now = self.place_now();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(9.0, 5.0);
            for (page, name) in self.places_there() {
                if ui.selectable_label(now == page, name).clicked() {
                    self.go_to(page);
                }
            }
            ui.separator();
            self.add_button(ui);
            if ui
                .selectable_label(now == Page::Settings, "Settings")
                .clicked()
            {
                self.go_to(Page::Settings);
            }
        });
    }

    /// On a phone: a bar at the bottom for the thumb.
    pub(super) fn places_below(&mut self, ui: &mut egui::Ui) {
        let now = self.place_now();
        let all = self.for_a_thumb();
        let wide = ui.available_width() / all.len() as f32;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding.x = 2.0;
            let is_among = all.contains(&now);
            for page in all {
                let is_now = page == now || page == Page::More && !is_among;
                let button = egui::Button::selectable(is_now, name_of(page));
                let button = button.min_size(egui::vec2(wide, phone::FINGER + 4.0));
                if ui.add(button).clicked() {
                    self.go_to(page);
                }
            }
        });
    }

    /// The same on its side, below each other.
    pub(super) fn places_beside(&mut self, ui: &mut egui::Ui) {
        let now = self.place_now();
        let all = self.for_a_thumb();
        let is_among = all.contains(&now);
        for page in all {
            let is_now = page == now || page == Page::More && !is_among;
            if ui.selectable_label(is_now, name_of(page)).clicked() {
                self.go_to(page);
            }
        }
    }

    /// The places in the bar of a phone, *More* among them.
    fn for_a_thumb(&self) -> Vec<Page> {
        let mut all: Vec<Page> = self.places_there().map(|(page, _)| page).collect();
        if self.desk.game.is_some() {
            all.retain(|page| FOR_A_THUMB.contains(page));
        }
        all.push(Page::More);
        all
    }

    pub(super) fn back_beside(&mut self, ui: &mut egui::Ui) {
        if self.has_head()
            && let Some(to) = self.leads_back()
            && back_button(ui, &self.name_behind())
        {
            self.go_to(to);
        }
    }

    /// Where somebody picks a track.
    pub(super) fn tracks_page(&mut self, ui: &mut egui::Ui) {
        let mut views = self.source_views.iter_mut();
        if views.any(|v| v.pick_a_track(ui, false)) {
            self.explore(FIRST_VIEW);
            ui.ctx().request_repaint();
        }
    }

    /// Whether the bar at the bottom is there: not with a track open, whose own buttons are there.
    pub(super) fn has_places_below(&self, ctx: &egui::Context) -> bool {
        phone::held(ctx) == Held::Upright && !self.is_at_tracks()
    }

    /// The way back, and the name of the page. `None`: the page has a bar of its own for that, or there is no way back.
    pub(super) fn has_head(&self) -> bool {
        let is_building = self.is_at_tracks() && self.is_building();
        self.desk.page != Page::Single && !is_building && self.leads_back().is_some()
    }

    pub(super) fn head(&mut self, ui: &mut egui::Ui) {
        let Some(to) = self.leads_back() else { return };
        let behind = self.name_behind();
        let is_phone = phone::held(ui.ctx()) == Held::Upright;
        ui.horizontal(|ui| {
            // On a phone the ways to other tracks are in the same row, and the first of them has the name.
            let has_ways = is_phone && self.is_at_tracks();
            if has_ways {
                ui.spacing_mut().button_padding.x = 9.0;
            }
            if back_button(ui, &behind) {
                return self.go_to(to);
            }
            if has_ways {
                let view = self.mode.and_then(|i| self.source_views.get_mut(i));
                view.into_iter().for_each(|v| v.beside(ui));
                return;
            }
            let name = egui::RichText::new(self.page_name()).strong().size(16.0);
            ui.add(egui::Label::new(name).truncate());
        });
    }

    // --- replays, building, programs ------------------------------------------------------------------------

    /// Every ghost that can be watched.
    pub(super) fn replays_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let whose = &mut self.desk.replays;
        let mut adds = false;
        ui.horizontal_wrapped(|ui| {
            for (each, text) in WHOSE {
                one_of(ui, whose, each, text);
            }
            if *whose != Whose::Medals {
                ui.separator();
                let hover = "A friend's drive, one of yours from another device, or a training: a file that ends in .ghost or .ghostpack. Or drop it on the window.";
                adds = ui.button("Add a ghost\u{2026}").on_hover_text(hover).clicked();
            }
        });
        ui.add_space(4.0);
        if adds {
            return Some(Act::Add);
        }
        let whose = *whose;
        if whose == Whose::Medals {
            let mut views = self.source_views.iter_mut();
            if views.any(|v| v.pick_a_track(ui, true)) {
                self.explore(FIRST_VIEW);
                ui.ctx().request_repaint();
            }
            return None;
        }
        let mut renaming = self.desk.renaming.take();
        let mut to_medals = false;
        let mut all = match whose {
            Whose::Trainings => Vec::new(),
            whose => self.ghost_rows(|from| match whose {
                Whose::Mine => from == Some(DRIVE),
                Whose::Others => from.is_some_and(|f| f != DRIVE),
                _ => true,
            }),
        };
        if matches!(whose, Whose::All | Whose::Trainings) {
            all.extend(self.training_rows());
        }
        if all.is_empty() {
            ui.add_space(12.0);
            ui.label(match whose {
                Whose::Others => {
                    "Ghosts that you add from a file are here, and those that a program has made."
                }
                Whose::Trainings => {
                    "The tries of a computer that learns to drive are here, as soon as you add their file (.ghostpack). Programs and AI says how to teach one."
                }
                _ => "Your drives are stored here by themselves, as soon as you get to a finish.",
            });
        }
        let (ghosts, tracks): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        let mut page = pages::Replays {
            ghosts,
            pictures: self.pictures_of(&tracks),
            medals: (whose == Whose::All).then_some(&mut to_medals),
            can_keep: self.desk.library.trouble().is_none(),
            keep: self.desk.library.keeps(),
            changing: self.desk.library.is_changing(),
            renaming: &mut renaming,
        };
        let act = pages::replays(ui, &mut page);
        self.desk.renaming = renaming;
        self.make_pictures_of(ui.ctx(), &tracks);
        if to_medals {
            self.desk.replays = Whose::Medals;
        }
        act
    }

    /// The trainings, as rows with their tracks.
    fn training_rows(&self) -> impl Iterator<Item = (pages::Row<'_>, Option<TrackSource>)> {
        let all = self.pack_rows().into_iter();
        all.map(|r| {
            let track = self.track_of_row(&r.thing);
            (r, track)
        })
    }

    pub(super) fn pictures_of(
        &self,
        tracks: &[Option<TrackSource>],
    ) -> Vec<Option<egui::TextureHandle>> {
        let of = |t: &TrackSource| self.source_views.iter().find_map(|v| v.picture_of(t));
        tracks.iter().map(|t| of(t.as_ref()?)).collect()
    }

    /// One in each turn, so that the page does not stand still.
    fn make_pictures_of(&mut self, ctx: &egui::Context, tracks: &[Option<TrackSource>]) {
        let tracks: Vec<TrackSource> = tracks.iter().copied().flatten().collect();
        let mut views = self.source_views.iter_mut();
        if views.any(|v| v.make_a_picture(ctx, &tracks)) {
            ctx.request_repaint();
        }
    }

    /// Tracks and blocks of one's own: beside each other, or below each other on a phone.
    pub(super) fn build_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let mut act = None;
        let mut is_opened = None;
        let is_narrow = ui.available_width() < 700.0;
        column(ui, "build", |ui| {
            let mut tracks = |ui: &mut egui::Ui, app: &mut Self| {
                ui.heading("Your tracks");
                is_opened = app.source_views.iter_mut().find_map(|v| v.your_tracks(ui));
            };
            if is_narrow {
                tracks(ui, self);
                ui.add_space(18.0);
                act = self.blocks_part(ui);
            } else {
                ui.columns(2, |half| {
                    // As wide as their words, and not as the half.
                    let from_above = egui::Layout::top_down(egui::Align::LEFT);
                    half[0].with_layout(from_above, |ui| tracks(ui, self));
                    act = half[1]
                        .with_layout(from_above, |ui| self.blocks_part(ui))
                        .inner;
                });
            }
            ui.add_space(GAP);
        });
        if let Some(for_building) = is_opened {
            self.explore(FIRST_VIEW);
            self.desk.for_building = for_building;
            ui.ctx().request_repaint();
        }
        act
    }

    /// The blocks of the library, the one that was changed last first.
    fn blocks_part(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        ui.heading("Your blocks");
        ui.add_space(6.0);
        let mut act = None;
        let hover = "Choose one of the game's blocks. Change this block makes a new one of it: a hill, a ramp, a jump.";
        if ui.button("New block").on_hover_text(hover).clicked() {
            self.explore("Blocks");
        }
        ui.add_space(4.0);
        let index = self.desk.library.index()?;
        let mut all: Vec<&Item> = index.items.iter().collect();
        all.retain(|i| i.kind == BLOCK && !i.is_in_bin());
        all.sort_by_key(|i| std::cmp::Reverse(i.updated.unwrap_or(i.added)));
        if all.is_empty() {
            ui.weak("None yet. A block that you have changed is stored here by itself.");
        }
        let changing = self.desk.library.is_changing();
        for i in all {
            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(egui::RichText::new(&i.name).strong()).truncate());
                ui.horizontal_wrapped(|ui| {
                    let id = || i.id.clone();
                    let mut press = |text: &str, hover: &str, a: Act| {
                        if ui.button(text).on_hover_text(hover).clicked() {
                            act = Some(a);
                        }
                    };
                    press("Change", "On in the block editor", Act::Change(id()));
                    press(
                        "Use on a track",
                        "It stands there in place of the game's",
                        Act::UseBlock(id()),
                    );
                    press(
                        "Open",
                        "Look at it, and save it as a file",
                        Act::Show(Thing::Stored(id())),
                    );
                    let bin = ui.add_enabled(!changing, egui::Button::new("Move to the bin"));
                    if bin.clicked() {
                        act = Some(Act::Remove(Thing::Stored(id())));
                    }
                });
            });
        }
        act
    }

    /// Scripts and assistants, and the ghosts that they have made.
    pub(super) fn ai_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let mut act = None;
        let mut renaming = self.desk.renaming.take();
        column(ui, "programs and ai", |ui| {
            ui.set_max_width(ui.available_width().min(TEXT));
            #[cfg(not(target_arch = "wasm32"))]
            {
                ui.heading("Beside you, in this window");
                ui.add_space(4.0);
                self.card(ui);
            }
            #[cfg(target_arch = "wasm32")]
            {
                ui.label("Scripts and AI assistants can open tracks, drive and compare ghosts. They need the toolkit for computers: no program can join a page in a browser.");
                let page = crate::site::Page::ForPrograms;
                crate::widgets::link(ui, "The guide for scripts and AI assistants", page, "");
            }
            ui.add_space(18.0);
            ui.heading("Teach a computer to drive");
            ui.add_space(4.0);
            ui.label("With Python, on your own computer, an AI learns a race by itself. All that it has tried comes here as one file (.ghostpack): thousands of tries drive at once then, and you can race the best of them.");
            let hover = "The guide begins with three steps. It opens in your browser.";
            crate::widgets::link(ui, "How to teach one", crate::site::Page::Training, hover);
            if ui.button("Add a training\u{2026}").clicked() {
                act = Some(Act::Add);
            }
            ui.add_space(4.0);
            act =
                act.take()
                    .or(self.rows_without(ui, self.training_rows().collect(), &mut renaming));
            ui.add_space(18.0);
            ui.heading("Ghosts that programs have made");
            ui.add_space(4.0);
            let ghosts = self.ghost_rows(|from| from == Some(PROGRAM));
            act = act.take().or(self.rows_without(ui, ghosts, &mut renaming));
        });
        self.desk.renaming = renaming;
        act
    }

    /// Rows without pictures, or that there are none.
    fn rows_without(
        &self,
        ui: &mut egui::Ui,
        all: Vec<(pages::Row<'_>, Option<TrackSource>)>,
        renaming: &mut Option<(Thing, String)>,
    ) -> Option<Act> {
        if all.is_empty() {
            ui.weak("None yet.");
        }
        let mut all = pages::Replays {
            ghosts: all.into_iter().map(|(row, _)| row).collect(),
            pictures: Vec::new(),
            medals: None,
            can_keep: self.desk.library.trouble().is_none(),
            keep: self.desk.library.keeps(),
            changing: self.desk.library.is_changing(),
            renaming,
        };
        pages::ghosts(ui, &mut all)
    }

    /// The ghosts of the library and those that are only open: before all others the latter, then the newest. `fits`: by where one is from.
    /// Each with its track, if that is known.
    pub(super) fn ghost_rows(
        &self,
        fits: impl Fn(Option<&str>) -> bool,
    ) -> Vec<(pages::Row<'_>, Option<TrackSource>)> {
        let desk = &self.desk;
        let has_game = desk.game.is_some();
        let open = desk.ghosts.iter().map(|g| {
            let file = &g.held.file;
            let state = match desk.library.binned_with(&file.sha1) {
                Some(_) => State::Binned,
                None => State::Open,
            };
            let (on, len) = (g.held.on.as_deref(), file.bytes.len() as u64);
            let what = self.ghost_text(&file.sha1, Some(&file.facts), on, len);
            let track = match self.places(&file.sha1, on)[..] {
                [one] => Some(one),
                _ => None,
            };
            (
                track,
                Thing::Ghost(g.id),
                g.held.name.as_str(),
                file.sha1.as_str(),
                what,
                state,
            )
        });
        let items = desk.library.index().into_iter().flat_map(|i| &i.items);
        let kept = items.filter(|i| i.kind == GHOST).map(|i| {
            let state = match desk.unread.get(&i.id) {
                None => State::Kept,
                Some(Trouble::Damaged) => State::Damaged,
                Some(_) => State::Unread,
            };
            // Where and how fast; and if there is no such place, why.
            let places = self.places(&i.file, i.on.as_deref());
            let (track, what) = match places[..] {
                [one] => (Some(one), self.told_of_ghost(i)),
                _ => {
                    let on = i.on.as_deref();
                    (None, self.ghost_text(&i.file, i.ghost.as_ref(), on, i.len))
                }
            };
            (
                track,
                Thing::Stored(i.id.clone()),
                i.name.as_str(),
                i.file.as_str(),
                what,
                state,
            )
        });
        let all: Vec<_> = kept
            .chain(open)
            .filter(|g| fits(self.whence(g.3)))
            .collect();
        let row = |(track, thing, name, file, what, state): (_, _, _, &str, _, _)| {
            let row = pages::Row {
                thing,
                name,
                what,
                state,
                can_show: has_game && !self.places(file, None).is_empty(),
                can_rename: true,
                is_ghost: true,
            };
            (row, track)
        };
        all.into_iter().rev().map(row).collect()
    }

    /// As a file of one's own.
    pub(super) fn save_ghost(&mut self, thing: &Thing) {
        match thing {
            Thing::Ghost(id) => {
                let open = self.desk.ghosts.iter().find(|g| g.id == *id);
                let file =
                    open.map(|g| (g.held.name.clone(), Kind::Ghost, g.held.file.bytes.to_vec()));
                self.desk.leaves = file.or(self.desk.leaves.take());
            }
            Thing::Pack(file) => {
                let file = self.pack_as_file(file);
                let file = file.map(|(name, bytes)| (name, Kind::Pack, bytes));
                self.desk.leaves = file.or(self.desk.leaves.take());
            }
            Thing::Stored(id) => self.want(id.clone(), super::flow::Want::Save),
            _ => {}
        }
    }

    /// In every frame: a ghost that has come out of the library goes into its file, and what became of that is said.
    pub(super) fn follow_ghost_file(&mut self, ctx: &egui::Context) {
        let saver = &mut self.desk.ghost_saver;
        saver.poll();
        if !saver.is_busy()
            && let Some((name, kind, bytes)) = self.desk.leaves.take()
        {
            saver.start(ctx, &name, kind, bytes);
        }
        let done = self.desk.ghost_saver.take_message().into_iter();
        for done in done.chain(crate::save::take_told(ctx)) {
            self.tell_of_file(done);
        }
    }

    /// With the name in it: that is said, and not logged.
    fn tell_of_file(&mut self, done: Result<String, String>) {
        let is_there = done.is_ok();
        let (Ok(text) | Err(text)) = done;
        self.name_it(text, !is_there, Vec::new());
        // A browser only says that a download has begun.
        if !self.is_in_a_browser() {
            self.only_confirms();
        }
    }

    /// What holds everywhere, and what there is to know about the toolkit itself.
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let mut act = None;
        column(ui, "settings", |ui| {
            ui.set_max_width(ui.available_width().min(TEXT));
            for v in &mut self.source_views {
                v.settings(ui);
            }
            part(ui, "All settings");
            ui.horizontal_wrapped(|ui| {
                let has_own = self.has_own_settings();
                let usual = ui.add_enabled(has_own, egui::Button::new("Usual settings"));
                if usual.clicked() {
                    act = Some(Act::UsualSettings);
                }
                ui.weak("As in the beginning. Your files, drives and saves stay.");
            });
            if ui.button("What is stored, and for how long").clicked() {
                act = Some(Act::OpenLibrary);
            }
            part(ui, "About");
            pages::ways_out(ui);
            pages::about(ui, pages::HERE);
            pages::licences(ui, pages::HERE);
            for text in self.how_it_runs() {
                ui.weak(text);
            }
            ui.add_space(GAP);
        });
        act
    }

    // --- pages that lead on ---------------------------------------------------------------------------------

    pub(super) fn home_page(&mut self, ui: &mut egui::Ui) -> Option<Act> {
        let goes_on = self.goes_on(ui.ctx());
        let is_phone = phone::held(ui.ctx()) == Held::Upright;
        let mut to = None;
        let mut act = None;
        column(ui, "home", |ui| {
            match &goes_on {
                Some((g, title)) => {
                    if go_on_tile(ui, g, is_phone) {
                        to = Some((Page::Views, title.clone()));
                    }
                }
                // Its place is kept, so that nothing moves when it comes.
                None => {
                    ui.add_space(high_of_go_on(is_phone));
                }
            }
            ui.add_space(GAP);
            let large = [
                (
                    Page::Tracks,
                    "Drive",
                    "Races, platform tracks, puzzles and your own tracks",
                    Sign::Flag,
                ),
                (
                    Page::Replays,
                    "Watch ghosts",
                    "Your drives, those of friends, and the medal ghosts",
                    Sign::Play,
                ),
                (
                    Page::Build,
                    "Build",
                    "Tracks and blocks of your own",
                    Sign::Blocks,
                ),
            ];
            tiles(
                ui,
                &large,
                if is_phone { 1 } else { 3 },
                if is_phone { 76.0 } else { 128.0 },
                &mut to,
            );
            ui.add_space(GAP);
            let small = [
                (
                    Page::Ai,
                    pages::PROGRAMS,
                    "Scripts and assistants beside you",
                    Sign::None,
                ),
                (
                    Page::Library,
                    "Library",
                    "Everything that is stored",
                    Sign::None,
                ),
                (
                    Page::Explore,
                    "Explore the game",
                    "Blocks, cars, pictures, sounds, texts",
                    Sign::None,
                ),
            ];
            tiles(ui, &small, if is_phone { 1 } else { 3 }, 58.0, &mut to);
            act = self.new_ones(ui);
            if self.has_news() {
                ui.add_space(GAP + 6.0);
                let hover = "It opens in your browser. This line is gone the next time.";
                let text = format!("What is new in {NEWS_OF}");
                crate::widgets::link(ui, &text, crate::site::Page::Changes, hover);
            }
            ui.add_space(GAP);
        });
        match to {
            Some((Page::Views, title)) => {
                self.explore(&title);
                if goes_on.is_some() {
                    self.source_views.iter_mut().for_each(|v| v.goes_on_now());
                }
                let goes_on = goes_on.map(|(g, _)| g.what);
                self.desk.for_building = goes_on == Some(GO_ON_BUILDING);
            }
            Some((page, _)) => self.go_to(page),
            None => {}
        }
        act
    }

    /// What somebody was at the last time, and the view that shows it.
    fn goes_on(&mut self, ctx: &egui::Context) -> Option<(GoesOn, String)> {
        let view = self.mode.and_then(|i| self.source_views.get_mut(i));
        let Some(view) = view else {
            let files = self.files.is_some().then(|| FILES_VIEW.to_owned())?;
            return Some((elsewhere(&files), files));
        };
        let title = view.title().to_owned();
        if let Some(g) = view.goes_on(ctx) {
            return Some((g, title));
        }
        (title != FIRST_VIEW).then(|| (elsewhere(&title), title))
    }

    /// What has come into the library last.
    fn new_ones(&self, ui: &mut egui::Ui) -> Option<Act> {
        let index = self.desk.library.index()?;
        let mut all: Vec<&Item> = index.items.iter().filter(|i| !i.is_in_bin()).collect();
        all.retain(|i| [GHOST, TRACK, BLOCK].contains(&i.kind.as_str()));
        all.sort_by_key(|i| std::cmp::Reverse(i.updated.unwrap_or(i.added)));
        if all.is_empty() {
            return None;
        }
        ui.add_space(GAP + 6.0);
        ui.strong("New in your library");
        ui.add_space(4.0);
        let mut act = None;
        for i in all.into_iter().take(NEW_ONES) {
            let what = match i.kind.as_str() {
                GHOST => self.told_of_ghost(i),
                TRACK => "Your track".to_owned(),
                _ => "Your block".to_owned(),
            };
            let size = egui::vec2(ui.available_width(), 46.0);
            let (_, r) = ui.allocate_exact_size(size, egui::Sense::click());
            let name = self.name_of_item(i);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            plate(ui, &r);
            let at = r.rect.min + egui::vec2(12.0, 5.0);
            let wide = r.rect.width() - 24.0;
            let high = line(ui, at, wide, egui::RichText::new(&name).strong());
            let below = at + egui::vec2(0.0, high + 1.0);
            line(ui, below, wide, small(ui, what));
            if r.clicked() {
                act = Some(Act::Show(Thing::Stored(i.id.clone())));
            }
        }
        act
    }

    /// What somebody has called a thing of the library. That of a track is only known where it is open.
    fn name_of_item(&self, i: &Item) -> String {
        let session = self.host.shell().session();
        let number = self.desk.built.number_of(&i.id);
        let built = number.and_then(|n| session.state().doc.built(n));
        built.map_or_else(|| i.name.clone(), |t| t.name.to_string())
    }

    pub(super) fn explore_page(&mut self, ui: &mut egui::Ui) {
        let mut to = None;
        let is_phone = phone::held(ui.ctx()) == Held::Upright;
        column(ui, "explore", |ui| {
            ui.add_space(4.0);
            let all = EXPLORE.map(|(name, about)| (name, name, about, Sign::None));
            tiles(ui, &all, if is_phone { 1 } else { 3 }, 72.0, &mut to);
        });
        if let Some((title, _)) = to {
            self.explore(title);
        }
    }

    /// On a phone: what the bar has no room for.
    pub(super) fn more_page(&mut self, ui: &mut egui::Ui) {
        let mut to = None;
        let all = self.places_there().chain([(Page::Settings, "Settings")]);
        let all = all.filter(|(p, _)| !FOR_A_THUMB.contains(p));
        let all: Vec<_> = all.map(|(p, name)| (p, name, "", Sign::None)).collect();
        column(ui, "more", |ui| {
            ui.add_space(4.0);
            tiles(ui, &all, 1, 52.0, &mut to);
            ui.add_space(GAP);
            self.add_button(ui);
        });
        if let Some((page, _)) = to {
            self.go_to(page);
        }
    }
}

fn elsewhere(title: &str) -> GoesOn {
    GoesOn {
        what: "Go on with",
        name: title.to_owned(),
        picture: None,
    }
}

/// An arrow, and where it leads. The arrow is painted: egui's letters have none.
pub fn back_button(ui: &mut egui::Ui, to: &str) -> bool {
    let least = egui::vec2(0.0, phone::at_least(ui, 24.0));
    let button = egui::Button::new(format!("    {to}")).min_size(least);
    let r = ui.add(button);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Back to {to}")));
    let color = ui.style().interact(&r).text_color();
    let at = r.rect.left_center() + egui::vec2(ui.spacing().button_padding.x + 4.0, 0.0);
    let corner = |x: f32, y: f32| at + egui::vec2(x, y);
    let points = vec![corner(3.0, -5.0), corner(-2.5, 0.0), corner(3.0, 5.0)];
    let stroke = egui::Stroke::new(1.8, color);
    ui.painter().add(egui::Shape::line(points, stroke));
    r.clicked()
}

/// A column in the middle that scrolls.
fn column(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let area = egui::ScrollArea::vertical().id_salt(id);
    area.auto_shrink([false, false]).show(ui, |ui| {
        let wide = (ui.available_width() - 4.0).min(PAGE);
        let side = ((ui.available_width() - wide) / 2.0).max(0.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.reset_style();
                ui.set_width(wide);
                ui.add_space(8.0);
                add(ui);
            });
        });
    });
}

/// Large buttons with a line about each. The one that was clicked is in `to`.
fn tiles<P: Copy>(
    ui: &mut egui::Ui,
    all: &[(P, &str, &str, Sign)],
    columns: usize,
    high: f32,
    to: &mut Option<(P, String)>,
) {
    let room = ui.available_width();
    let wide = (room - (columns as f32 - 1.0) * GAP) / columns as f32;
    let gap = if columns == 1 { 6.0 } else { GAP };
    ui.spacing_mut().item_spacing.y = gap;
    for row in all.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (page, name, about, sign) in row {
                let size = egui::vec2(wide, high);
                let (_, r) = ui.allocate_exact_size(size, egui::Sense::click());
                let role = egui::Role::Button;
                r.widget_info(|| egui::WidgetInfo::labeled(role, true, *name));
                plate(ui, &r);
                tile_words(ui, r.rect, (name, about), *sign);
                if r.clicked() {
                    *to = Some((*page, (*name).to_owned()));
                }
            }
        });
    }
    ui.reset_style();
}

fn tile_words(ui: &egui::Ui, at: egui::Rect, (name, about): (&str, &str), sign: Sign) {
    let is_large = sign != Sign::None;
    let is_low = at.height() < 100.0;
    let size = if is_large { 20.0 } else { 15.0 };
    let mut from = at.min + egui::vec2(14.0, 0.0);
    if is_large && is_low {
        paint(ui, egui::pos2(at.left() + 34.0, at.center().y), sign);
        from.x += 52.0;
    } else if is_large {
        paint(ui, at.min + egui::vec2(34.0, 36.0), sign);
    }
    let words = if about.is_empty() {
        size + 4.0
    } else {
        size + 22.0
    };
    from.y = match is_large && !is_low {
        true => at.bottom() - words - 12.0,
        false => at.center().y - words / 2.0,
    };
    let wide = at.right() - 10.0 - from.x;
    let high = line(
        ui,
        from,
        wide,
        egui::RichText::new(name).strong().size(size),
    );
    let below = from + egui::vec2(0.0, high + 1.0);
    line(ui, below, wide, small(ui, about));
}

fn paint(ui: &egui::Ui, at: egui::Pos2, sign: Sign) {
    let ink = ui.visuals().strong_text_color();
    let p = ui.painter();
    let square = |x: f32, y: f32, side: f32| {
        egui::Rect::from_min_size(at + egui::vec2(x, y), egui::Vec2::splat(side))
    };
    match sign {
        // The chequered flag.
        Sign::Flag => {
            for (x, y) in (0..4).flat_map(|x| (0..3).map(move |y| (x, y))) {
                if (x + y) % 2 == 0 {
                    let at = square(-14.0 + x as f32 * 8.0, -14.0 + y as f32 * 8.0, 8.0);
                    p.rect_filled(at, 0.0, ink);
                }
            }
            let pole = [at + egui::vec2(-16.0, -15.0), at + egui::vec2(-16.0, 17.0)];
            p.line_segment(pole, egui::Stroke::new(2.5, ink));
        }
        Sign::Play => {
            p.circle_stroke(at, 16.0, egui::Stroke::new(2.5, ink));
            let corners = [(-5.0, -8.0), (9.0, 0.0), (-5.0, 8.0)];
            let corners = corners.map(|(x, y)| at + egui::vec2(x, y));
            let none = egui::Stroke::NONE;
            p.add(egui::Shape::convex_polygon(corners.into(), ink, none));
        }
        Sign::Blocks => {
            for (x, y) in [(-16.0, 1.0), (1.0, 1.0), (-7.5, -16.0)] {
                p.rect_filled(square(x, y, 15.0), 2.0, ink);
            }
        }
        Sign::None => {}
    }
}

fn high_of_go_on(is_phone: bool) -> f32 {
    if is_phone { 92.0 } else { 132.0 }
}

fn go_on_tile(ui: &mut egui::Ui, g: &GoesOn, is_phone: bool) -> bool {
    let size = egui::vec2(ui.available_width(), high_of_go_on(is_phone));
    let (_, r) = ui.allocate_exact_size(size, egui::Sense::click());
    let text = format!("{} {}", g.what, g.name);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
    // The one main button of the page.
    let fill = match r.hovered() || r.has_focus() {
        true => crate::tracks::DRIVE.gamma_multiply(1.25),
        false => crate::tracks::DRIVE,
    };
    ui.painter().rect_filled(r.rect, 6.0, fill);
    let at = r.rect.shrink(4.0);
    let mut from = at.left() + 14.0;
    if let Some(picture) = &g.picture {
        let shape = picture.resolution_vec2();
        let size = egui::vec2(at.height() * shape.x / shape.y, at.height());
        let place = egui::Rect::from_min_size(at.min, size);
        egui::Image::new(picture)
            .corner_radius(4.0)
            .paint_at(ui, place);
        from = place.right() + 16.0;
    }
    let wide = at.right() - 10.0 - from;
    let words = egui::pos2(from, at.center().y - 26.0);
    let white = egui::Color32::WHITE;
    let what = egui::RichText::new(g.what).color(white).size(14.0);
    let below = line(ui, words, wide, what);
    let name = egui::RichText::new(&g.name)
        .color(white)
        .strong()
        .size(24.0);
    line(ui, words + egui::vec2(0.0, below + 3.0), wide, name);
    r.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever looks into the game is on the page for it, and nothing else is.
    #[test]
    fn every_view_has_a_way_to_it() {
        let views = crate::viewers::SOURCE_VIEWS.iter();
        let views = views.map(|v| v.name.split(" (").next().unwrap_or_default());
        let others = views.filter(|v| *v != FIRST_VIEW).chain([FILES_VIEW]);
        assert_eq!(others.collect::<Vec<_>>(), EXPLORE.map(|(name, _)| name));
    }
}
