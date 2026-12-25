//! What somebody has chosen for themselves: out of the library, and into it shortly after a change. A part of `flow.rs`.
//!
//! The session tells its choices ([`tmds_session::choices`]), each view its own ([`crate::stays`]), and the app which view is open and how large
//! the window is. All of it is one record with a name for each choice (`docs/studio/library.md` 7.6). With the box unticked nothing goes in.

use serde_json::Value as Json;
use tmds_session::Shell;
use tmds_session::choices::{self, Changes, Choices};

use super::*;
use crate::library::Stored;
use crate::library::index::{chosen, left_behind};
use crate::stays::Stays;
use crate::viewers::SourceView;

/// So long after the last change it is stored: whoever turns the wheel or clicks around writes once.
const WAIT: Duration = Duration::from_millis(400);
/// So long the system may take to put a new window where it belongs. What it looks like then is nobody's choice.
#[cfg(not(target_arch = "wasm32"))]
const SETTLES: Duration = Duration::from_secs(1);
/// A new size counts once it has been the same for so long: a window that is about to fill the screen is large before it says so.
#[cfg(not(target_arch = "wasm32"))]
const STEADY: Duration = Duration::from_millis(250);
/// So long a view of another time has to run until it is taken for a good one.
const RUNS: Duration = Duration::from_secs(10);
const VIEW: &str = "app.view";
const TRACK: &str = "tracks.track";
/// The track in the builder.
const BUILT: &str = "tracks.built";
/// What is printed on the driving keys, where that is another letter than on an American keyboard: `{ "Q": "A" }`. Nobody tells before one is pressed.
const PRINTED: &str = "keyboard.printed";
/// That somebody has been told once that the page can be installed. A nag would come again.
pub(super) const INSTALL_TOLD: &str = "app.install_told";

/// The version whose news somebody has seen, or with which they have begun.
const NEWS_SEEN: &str = "app.news_seen";
/// The last version that has a page of news: not each one is worth a line.
pub(in crate::app) const NEWS_OF: &str = "1.0.0";

/// Where programs that have joined may have their videos put. It is a permission and no taste: "Usual settings" leaves it, and it holds in the window it was given in.
const VIDEOS: &str = "programs.videos";

/// Where somebody was and what they have, not how they like it: "Usual settings" leaves it, and another window does not take it over.
fn is_place(name: &str) -> bool {
    [VIEW, TRACK, BUILT, PRINTED, INSTALL_TOLD, NEWS_SEEN, VIDEOS].contains(&name)
        || name.starts_with("window.")
}

/// Whether the session knows it.
fn is_sessions(name: &str) -> bool {
    let group = name.split('.').next().unwrap_or(name);
    choices::GROUPS.contains(&group)
}

type Views = [Box<dyn SourceView>];

/// What somebody has chosen, and what of it is stored.
pub struct Remembered {
    /// The stored settings when they were compared last: how often they had been read, and changed.
    read: u64,
    version: u64,
    /// What was stored then.
    was: Choices,
    /// What is stored, or on its way there, as the app tells it. What it does not understand is not in it, and so is left alone.
    stored: Choices,
    /// What is chosen in the views and about the window. As long as no game is open it waits here for its views.
    views: Choices,
    /// These were set by the command line, or by the system for a new window. They are not stored until somebody changes them.
    given: Changes,
    /// What was compared last: the session's state, and the views' choices.
    seen: Option<(u64, Choices)>,
    /// What is to be stored, and since when it is that.
    waits: Option<(Changes, Instant)>,
    /// What was given to the library last. If it could not be stored, it is tried again with the next change and the next look at the window, not in
    /// every frame.
    tried: Changes,
    /// What was stored before that.
    before: Choices,
    /// That did not work.
    failed: bool,
    /// Something is being opened as it was another time, since then ([`crate::library::store::Note`]).
    opening: Option<Instant>,
    /// [`RUNS`].
    pub runs: Duration,
    /// [`WAIT`].
    pub wait: Duration,
    /// Since when the window is where it belongs.
    #[cfg(not(target_arch = "wasm32"))]
    since: Option<Instant>,
    /// Its size and place, and since when they are that. `None` while it fills the screen.
    #[cfg(not(target_arch = "wasm32"))]
    normal: Option<(Json, Json, Instant)>,
    /// [`STEADY`].
    #[cfg(not(target_arch = "wasm32"))]
    pub steady: Duration,
    /// [`SETTLES`].
    #[cfg(not(target_arch = "wasm32"))]
    pub settles: Duration,
}

impl Default for Remembered {
    fn default() -> Self {
        Self {
            read: 0,
            version: 0,
            was: Choices::new(),
            stored: Choices::new(),
            views: Choices::new(),
            given: Changes::new(),
            seen: None,
            waits: None,
            tried: Changes::new(),
            before: Choices::new(),
            failed: false,
            opening: None,
            runs: RUNS,
            // A test does not wait, but for the one about waiting.
            wait: if cfg!(test) { Duration::ZERO } else { WAIT },
            #[cfg(not(target_arch = "wasm32"))]
            since: None,
            #[cfg(not(target_arch = "wasm32"))]
            settles: SETTLES,
            #[cfg(not(target_arch = "wasm32"))]
            normal: None,
            #[cfg(not(target_arch = "wasm32"))]
            steady: STEADY,
        }
    }
}

impl Remembered {
    /// Everything that is not as usual, as the person has chosen it. What a program has chosen is not remembered.
    fn all(&self, shell: &Shell) -> Choices {
        let mut all = shell.session().persons_choices();
        all.extend(self.views.clone());
        all
    }

    /// Whether this happens for the first time. From now on it does not.
    pub(super) fn is_first(&mut self, name: &str) -> bool {
        self.views.insert(name.into(), true.into()).is_none()
    }

    /// The same, but what was given counts as what is stored.
    fn what_to_store(&mut self, shell: &Shell) -> Choices {
        let mut all = self.all(shell);
        self.given.retain(|name, v| all.get(name) == v.as_ref());
        for name in self.given.keys() {
            match self.stored.get(name) {
                Some(v) => all.insert(name.clone(), v.clone()),
                None => all.remove(name),
            };
        }
        all
    }

    /// What came of storing these.
    pub fn has_stored(&mut self, changes: &Changes, worked: bool) {
        self.failed = !worked;
        if worked {
            return;
        }
        for name in changes.keys() {
            match self.before.get(name) {
                Some(v) => self.stored.insert(name.clone(), v.clone()),
                None => self.stored.remove(name),
            };
        }
    }

    /// What this view tells. The names it knows: of some it may not be able to say anything now, and they stay as they were.
    fn ask(&mut self, view: &mut dyn SourceView) -> Vec<String> {
        let mut s = Stays::default();
        view.choices(&mut s);
        for name in &s.names {
            if s.unknown.contains(name) {
                continue;
            }
            match s.told.remove(name) {
                Some(v) => self.views.insert(name.clone(), v),
                None => self.views.remove(name),
            };
        }
        s.names
    }

    /// All of them. What none of them knows is a newer version's, and no matter of ours.
    fn ask_all(&mut self, views: &mut Views) {
        let mut names = Vec::new();
        for view in views.iter_mut() {
            names.extend(self.ask(view.as_mut()));
        }
        if !views.is_empty() {
            self.views
                .retain(|name, _| is_place(name) || names.contains(name));
        }
    }

    /// These were chosen another time, or in another window, or are to be as usual again.
    fn take(&mut self, new: &Changes, shell: &Shell, views: &mut Views) {
        let (sessions, others): (Changes, Changes) = {
            let all = new.iter().map(|(k, v)| (k.clone(), v.clone()));
            all.partition(|(name, _)| is_sessions(name))
        };
        // Only for a moment: the views read the session, too.
        shell.session().set_choices(&sessions);
        for view in views.iter_mut() {
            view.choices(&mut Stays::take(&others));
        }
        // For the views that will be there, and for what one cannot say now.
        for (name, v) in others {
            match v {
                Some(v) => self.views.insert(name, v),
                None => self.views.remove(&name),
            };
        }
        self.ask_all(views);
    }

    /// The views are there: each gets its choices.
    fn give_to(&mut self, views: &mut Views) {
        let waiting = self.views.clone();
        let is_stored = |(name, v): &(&String, &Json)| self.stored.get(*name) == Some(*v);
        let known: Vec<String> = waiting
            .iter()
            .filter(is_stored)
            .map(|(n, _)| n.clone())
            .collect();
        let new: Changes = waiting
            .iter()
            .map(|(n, v)| (n.clone(), Some(v.clone())))
            .collect();
        for view in views.iter_mut() {
            view.choices(&mut Stays::take(&new));
        }
        self.ask_all(views);
        // What no view has taken is a newer version's, or cannot be: it stays where it is stored.
        for name in known {
            match self.views.get(&name) {
                Some(v) => self.stored.insert(name, v.clone()),
                None => self.stored.remove(&name),
            };
        }
        self.seen = None;
    }
}

impl TmdsApp {
    /// Whether Home says that there is something new: in the first visit with this version, to whoever was here before.
    pub(in crate::app) fn has_news(&mut self) -> bool {
        if let Some(known) = self.desk.news {
            return known;
        }
        // Until the settings are there nobody knows.
        if self.desk.remembered.read == 0 {
            return false;
        }
        let views = &mut self.desk.remembered.views;
        let seen = views.insert(NEWS_SEEN.into(), NEWS_OF.into());
        let is_seen = seen.is_some_and(|v| v == NEWS_OF);
        // Whoever brings their game just now is new here, and to them all of it is.
        let was_here = self.desk.from_library.is_some();
        *self.desk.news.insert(was_here && !is_seen)
    }

    /// The folder that the person has chosen for programs' videos. What is remembered without its real place is no choice: it could be any folder by now.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn videos_folder(&self) -> Option<tmds_rpc::VideosFolder> {
        let there = self.desk.remembered.views.get(VIDEOS)?;
        let path = |name: &str| {
            let path = std::path::PathBuf::from(there.get(name)?.as_str()?);
            path.is_absolute().then_some(path)
        };
        Some(tmds_rpc::VideosFolder {
            chosen: path("folder")?,
            real: path("real")?,
        })
    }

    /// `None`: programs save no videos any more.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn choose_videos_folder(&mut self, folder: Option<&tmds_rpc::VideosFolder>) {
        let views = &mut self.desk.remembered.views;
        match folder {
            Some(f) => {
                let both = serde_json::json!({ "folder": f.chosen, "real": f.real });
                views.insert(VIDEOS.into(), both)
            }
            None => views.remove(VIDEOS),
        };
    }

    /// The views of a game that has just been opened look as they did the last time. The one to begin with.
    pub(super) fn views_as_before(&mut self) -> Option<usize> {
        self.note_opening();
        let r = &mut self.desk.remembered;
        r.give_to(&mut self.source_views);
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        match r.views.get(VIEW).and_then(Json::as_str) {
            Some("files") => None,
            Some(view) if view_named(&titles, view).is_some() => view_named(&titles, view),
            Some(_) => {
                // One that this version does not have is left alone until somebody opens another than the first.
                r.views.remove(VIEW);
                r.stored.remove(VIEW);
                view_named(&titles, FIRST_VIEW)
            }
            None => view_named(&titles, FIRST_VIEW),
        }
    }

    /// If what somebody has looked at last has brought the app down, it is not opened again, or it would do so each time. The place is given up for
    /// good: also if it was not to blame, that happens once.
    fn note_opening(&mut self) {
        let library = &mut self.desk.library;
        let r = &mut self.desk.remembered;
        let is_left = r.opening.is_none() && library.note.was_left();
        let places = [VIEW, TRACK, BUILT];
        if is_left
            && places
                .map(|p| r.views.remove(p))
                .iter()
                .any(Option::is_some)
        {
            self.tell(HERE.stopped().into(), None);
            return;
        }
        if library.keeps() && places.iter().any(|p| r.views.contains_key(*p)) {
            library.note.begin();
            r.opening = Some(Instant::now());
        }
    }

    /// It has run for some time, or the graphics device is gone, which nobody sees who is asked to reload the page.
    fn follow_opening(&mut self, ctx: &egui::Context) {
        let Some(since) = self.desk.remembered.opening else {
            return;
        };
        let left = self.desk.remembered.runs.saturating_sub(since.elapsed());
        let keeps = self.desk.library.keeps();
        let note = &mut self.desk.library.note;
        if self
            .gpu_health
            .as_ref()
            .is_some_and(|h| h.device_lost().is_some())
        {
            note.failed();
        } else if left.is_zero() || !keeps {
            note.end();
        } else {
            return ctx.request_repaint_after(left);
        }
        self.desk.remembered.opening = None;
    }

    /// What is chosen now, in the view that is shown and about the window. Nothing else can have changed.
    fn look_at_choices(&mut self, ctx: &egui::Context) {
        let r = &mut self.desk.remembered;
        if r.read > 0 {
            let old = r.views.get(PRINTED).and_then(Json::as_object);
            let old = old.into_iter().flatten();
            let old = old.filter_map(|(place, letter)| Some((place.as_str(), letter.as_str()?)));
            crate::keys::remember_printed(ctx, old);
            let studio = self.host.studio();
            let now = crate::keys::printed(ctx, &studio.read().keys);
            if now.is_empty() {
                r.views.remove(PRINTED);
            } else {
                r.views.insert(PRINTED.into(), serde_json::json!(now));
            }
        }
        if self.desk.page == Page::Views && !self.source_views.is_empty() {
            let shown = self.mode.and_then(|i| self.source_views.get_mut(i));
            let title = shown
                .as_ref()
                .map_or("files".into(), |v| v.title().to_lowercase());
            if title == FIRST_VIEW.to_lowercase() {
                r.views.remove(VIEW);
            } else {
                r.views.insert(VIEW.into(), title.into());
            }
            if let Some(view) = shown {
                r.ask(view.as_mut());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        r.look_at_window(ctx);
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
    }

    /// In every frame.
    pub(super) fn follow_settings(&mut self, ctx: &egui::Context) {
        self.follow_opening(ctx);
        self.look_at_choices(ctx);
        let library = &mut self.desk.library;
        let r = &mut self.desk.remembered;
        let shell = self.host.shell();
        let lasts = library.trouble().is_none() && library.keeps();
        let Some(Stored { all, read, version }) = library.settings() else {
            shell.session().keys_last(false);
            return;
        };
        shell.session().keys_last(lasts && !r.failed);
        let revision = shell.session().state().revision;
        let seen = r.seen.as_ref();
        let is_seen = seen.is_some_and(|(n, v)| *n == revision && *v == r.views);
        let is_known = r.version == version && is_seen && r.waits.is_none();
        if is_known || library.is_storing_settings() {
            return;
        }
        r.version = version;
        let mut there = chosen(all, &choices::names());
        let mut left = Changes::new();
        if !library.keeps() {
            left = left_behind(all);
            let is_left = |name: &String| left.contains_key(name.split('.').next().unwrap_or(name));
            there.retain(|name, _| !is_left(name));
        }
        let is_new = choices::without_music(&mut there);
        // Once each time they are read.
        let cleans = r.read != read && !left.is_empty() && library.trouble().is_none();
        if r.read != read {
            r.tried = Changes::new();
            // Only what is another window's doing: what this one has not stored yet, or could not, stays as it is here. One that has unticked the
            // box has not switched anything off here.
            let first = r.read == 0;
            r.read = read;
            let now = r.what_to_store(shell);
            let mine = choices::changes(&r.stored, &now);
            let mut news = choices::changes(&r.was, &there);
            news.retain(|name, _| !mine.contains_key(name));
            if !first {
                // Where somebody is in the other one is no matter of this one.
                let here = r.all(shell);
                let places: Vec<String> = news.keys().filter(|n| is_place(n)).cloned().collect();
                for name in places {
                    news.remove(&name);
                    r.given.insert(name.clone(), here.get(&name).cloned());
                }
            }
            if first || lasts {
                r.take(&news, shell, &mut self.source_views);
            }
            let now = r.all(shell);
            for name in news.into_keys() {
                match now.get(&name).filter(|_| there.contains_key(&name)) {
                    Some(v) => r.stored.insert(name, v.clone()),
                    None => r.stored.remove(&name),
                };
            }
        }
        if is_new {
            // It is not there yet. Without it the music would come back with the first engine that is switched on.
            r.stored.remove("effects.music.on");
        }
        // Unticking the box and forgetting everything take them out as well.
        r.stored.retain(|name, _| there.contains_key(name));
        r.was = there;
        r.seen = Some((shell.session().state().revision, r.views.clone()));
        if !lasts {
            (r.waits, r.tried) = (None, Changes::new());
            if cleans {
                library.remember(left);
            }
            return;
        }
        let now = r.what_to_store(shell);
        let news = choices::changes(&r.stored, &now);
        if news.is_empty() {
            // All of it is stored. The same thing chosen another time is news again.
            (r.waits, r.tried) = (None, Changes::new());
            return;
        }
        if news == r.tried {
            r.waits = None;
            return;
        }
        if r.waits.as_ref().is_none_or(|(n, _)| *n != news) {
            r.waits = Some((news.clone(), Instant::now()));
        }
        let since = r.waits.as_ref().map(|(_, t)| t.elapsed());
        let left = r.wait.saturating_sub(since.unwrap_or_default());
        // Nor while somebody still moves a slider, or turns the camera.
        if !left.is_zero() || ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint_after(left.max(Duration::from_millis(50)));
            return;
        }
        r.waits = None;
        r.before = std::mem::replace(&mut r.stored, now);
        r.tried = news.clone();
        library.remember(news);
    }

    /// The window is about to go: what has just been chosen is not lost.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn store_the_last(&mut self) {
        self.store_tracks_now();
        self.store_the_last_blocks();
        let library = &mut self.desk.library;
        let r = &mut self.desk.remembered;
        if r.read == 0 || library.trouble().is_some() || !library.keeps() {
            return;
        }
        r.take_window();
        let now = r.what_to_store(self.host.shell());
        let news = choices::changes(&r.stored, &now);
        if !news.is_empty() {
            r.stored = now;
            library.remember(news);
        }
    }

    /// Whether anything is chosen that "Usual settings" would set back.
    pub(in crate::app) fn has_own_settings(&self) -> bool {
        let all = self.desk.remembered.all(self.host.shell());
        all.keys().any(|name| !is_place(name))
    }

    /// Everything looks as in the beginning. Where somebody is stays.
    pub(super) fn usual_settings(&mut self) {
        let before = self.set_settings(&Choices::new());
        let text = "Your settings are as in the beginning.".to_owned();
        self.tell(text, Some(Do::Settings(before)));
    }

    /// Exactly these are chosen now. What was before.
    pub(super) fn set_settings(&mut self, to: &Choices) -> Choices {
        let r = &mut self.desk.remembered;
        let shell = self.host.shell();
        let mut before = r.all(shell);
        before.retain(|name, _| !is_place(name));
        // Also what a program has changed is as the person wants it now.
        let mut now = shell.session().choices();
        now.extend(
            before
                .iter()
                .filter(|c| !is_sessions(c.0))
                .map(|(n, v)| (n.clone(), v.clone())),
        );
        let news = choices::changes(&now, to);
        r.take(&news, shell, &mut self.source_views);
        shell.session().choices_are_mine();
        before
    }

    /// Everything is forgotten. The window is as large as it is, and that is no choice of the next person's.
    pub(super) fn forget_settings(&mut self) {
        self.host.shell().session().forget_choices();
        let r = &mut self.desk.remembered;
        self.desk.library.note.end();
        r.opening = None;
        r.views.retain(|name, _| name.starts_with("window."));
        let window = r.views.iter().map(|(n, v)| (n.clone(), Some(v.clone())));
        r.given = window.collect();
    }

    /// Where a program has gone is not where the person was.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn a_program_opened_a_track(&mut self) {
        let r = &mut self.desk.remembered;
        r.ask_all(&mut self.source_views);
        let now = r.views.get(TRACK).cloned();
        r.given.insert(TRACK.into(), now);
    }

    /// What `start` does is not to be there the next time: it was asked for on the command line.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn only_this_time(&mut self, ctx: &egui::Context, start: impl FnOnce(&mut Self)) {
        let all = |app: &mut Self| {
            app.look_at_choices(ctx);
            app.desk.remembered.all(app.host.shell())
        };
        let before = all(self);
        start(self);
        // What it has sent to the session.
        self.host.shell().apply();
        let after = all(self);
        let given = choices::changes(&before, &after);
        self.desk.remembered.given.extend(given);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Remembered {
    fn look_at_window(&mut self, ctx: &egui::Context) {
        let window = ctx.input(|i| i.viewport().clone());
        let (Some(inner), Some(outer)) = (window.inner_rect, window.outer_rect) else {
            return;
        };
        if self.read == 0 {
            // Where it was is not known yet.
            return;
        }
        let is_new = self.since.is_none();
        let since = *self.since.get_or_insert_with(Instant::now);
        let is_large = window.maximized == Some(true) || window.fullscreen == Some(true);
        // One that fills the screen would not any more, moved.
        if is_new && !is_large {
            self.put_back(ctx, outer, window.monitor_size);
        }
        let left = self.settles.saturating_sub(since.elapsed());
        if !left.is_zero() {
            // Seen then for certain, or the first thing that somebody does with it would be taken for the system's doing.
            ctx.request_repaint_after(left);
            return;
        }
        if window.minimized == Some(true) {
            return;
        }
        let is_first = !self.given.contains_key("window.seen");
        if is_large {
            self.views.insert("window.maximized".into(), true.into());
            self.normal = None;
        } else {
            self.views.remove("window.maximized");
            let whole = |a: f32, b: f32| Json::from([a.round() as i64, b.round() as i64]);
            let size = whole(inner.width(), inner.height());
            let place = whole(outer.left(), outer.top());
            let is_same = |n: &(Json, Json, Instant)| n.0 == size && n.1 == place;
            if !self.normal.as_ref().is_some_and(is_same) {
                self.normal = Some((size, place, Instant::now()));
            }
            let since = self.normal.as_ref().map(|n| n.2.elapsed());
            let left = self.steady.saturating_sub(since.unwrap_or_default());
            if is_first || left.is_zero() {
                self.take_window();
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if is_first {
            // As the system has made it. "Seen" is never chosen, and so never stored.
            for name in ["maximized", "size", "place", "seen"] {
                let name = format!("window.{name}");
                let v = self.views.get(&name).cloned();
                self.given.insert(name, v);
            }
        }
    }

    /// Its size and place count.
    fn take_window(&mut self) {
        if let Some((size, place, _)) = &self.normal {
            self.views.insert("window.size".into(), size.clone());
            self.views.insert("window.place".into(), place.clone());
        }
    }

    /// Where the window was, if that is on the screen it is on now. Of another one nobody knows whether it is still there, and a window that
    /// nobody can see is worse than one in the usual place.
    fn put_back(&self, ctx: &egui::Context, outer: egui::Rect, screen: Option<egui::Vec2>) {
        let number = |v: &Json| v.as_f64().map(|v| v as f32);
        let was = self.views.get("window.place").and_then(Json::as_array);
        let Some([Some(x), Some(y)]) = was.map(|p| [0, 1].map(|i| p.get(i).and_then(number)))
        else {
            return;
        };
        let Some(screen) = screen else {
            return;
        };
        let to = egui::pos2(x, y);
        let there = egui::Rect::from_min_size(to, outer.size());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, screen);
        // Its bar, by which it can be moved, and most of the rest.
        if screen.contains(there.center()) && screen.contains(to + egui::vec2(40.0, 10.0)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(to));
        }
    }
}
