//! What the Tracks view reads of the race in the session, and the ghosts' options that are still the view's own. The clock, the
//! ghosts and the cameras behind them are in `tmds-session`.

use std::cell::{Cell, Ref, RefCell};
use std::sync::Arc;

use tmds_core::cars::CarRig;
use tmds_core::ghosts::{Interpolation, Medal, Split};
use tmds_core::pieces::Environment;
use tmds_session::{
    Behind, CameraSet, CarOptions, Chase, Driver, GhostKey, Placed, Race, Recording, SeenView,
    State, Studio, WhichCamera,
};

use crate::model_view::camera::Orbit;

/// The race as the view sees it. The choices outlive the track.
pub struct Playback {
    pub studio: Studio,
    /// The ghost the followed one is compared with; see [`Playback::versus`].
    pub versus: GhostKey,
    /// The game hides a car on top of another one.
    pub hide_overlaps: bool,
    /// The near model with its wheels, as in the game's replay of the last race; else the one it draws for other cars.
    pub detailed: bool,
    pub names: bool,
    /// Whether two ghosts that do not start together are compared as they are seen, and not each from its own start.
    pub on_the_timeline: bool,
    /// Who drives with fingers only steers and brakes (`docs/studio/touch.md`).
    pub gas_by_itself: Cell<bool>,
    /// A race that cannot keep up may have a picture with fewer pixels (`fewer.rs`).
    pub fewer_pixels: Cell<bool>,
    /// The camera behind the car of the race with this serial number.
    chase: RefCell<Option<(u64, Chase)>>,
}

impl Playback {
    pub fn new(studio: Studio) -> Self {
        Self {
            studio,
            versus: Medal::Silver.into(),
            hide_overlaps: true,
            detailed: true,
            names: true,
            on_the_timeline: false,
            gas_by_itself: Cell::new(false),
            fewer_pixels: Cell::new(true),
            chase: RefCell::new(None),
        }
    }

    /// Shows the race as another one does.
    pub fn like(&mut self, other: &Self) {
        // A new field does not compile until somebody has decided about it.
        let Self {
            studio: _,
            versus,
            hide_overlaps,
            detailed,
            names,
            on_the_timeline,
            gas_by_itself: _,
            fewer_pixels: _,
            chase: _,
        } = other;
        self.versus = *versus;
        self.hide_overlaps = *hide_overlaps;
        self.detailed = *detailed;
        self.names = *names;
        self.on_the_timeline = *on_the_timeline;
    }

    pub fn state(&self) -> Ref<'_, State> {
        self.studio.read()
    }

    pub fn race(&self) -> Option<Ref<'_, Race>> {
        Ref::filter_map(self.studio.read(), |s| s.race.as_ref()).ok()
    }

    pub fn has_race(&self) -> bool {
        self.studio.read().race.is_some()
    }

    pub fn env(&self) -> Option<Environment> {
        self.studio.read().race.as_ref().map(|r| r.env)
    }

    /// The ghosts of the open track, in their order: the medals first, the best one before the others.
    pub fn list(&self) -> Vec<GhostKey> {
        let s = self.studio.read();
        let ghosts = s.race.iter().flat_map(|r| &r.ghosts);
        ghosts.map(|e| e.key).collect()
    }

    /// Whether a ghost is switched on.
    pub fn is_on(&self, key: impl Into<GhostKey>) -> bool {
        Race::is_on(&self.studio.read().doc, key.into())
    }

    pub fn recording(&self, key: GhostKey) -> Option<Recording> {
        let s = self.studio.read();
        Some(s.race.as_ref()?.entry(key)?.recording.clone())
    }

    pub fn driver(&self, key: impl Into<GhostKey>) -> Option<Arc<Driver>> {
        let s = self.studio.read();
        s.race.as_ref()?.driver(key.into()).cloned()
    }

    pub fn skin(&self, key: GhostKey) -> u8 {
        let s = self.studio.read();
        let entry = s.race.as_ref().and_then(|r| r.entry(key));
        entry.map_or(0, |e| e.skin)
    }

    /// The skins of the ghosts that are on, each once.
    pub fn skins(&self) -> Vec<u8> {
        let s = self.studio.read();
        let mut skins = Vec::new();
        for e in s.race.iter().flat_map(|r| r.on(&s.doc)) {
            if !skins.contains(&e.skin) {
                skins.push(e.skin);
            }
        }
        // The last of the list first, as it has always been: a car that hides others should not come after them.
        skins.reverse();
        // Whoever drives waits for their own car.
        if let Some(own) = s.drive.skin() {
            skins.retain(|s| *s != own);
            skins.insert(0, own);
        }
        skins
    }

    /// The colour that tells a ghost from the others.
    pub fn color(&self, key: GhostKey) -> [u8; 3] {
        color_in(&self.studio.read(), key)
    }

    /// How far a ghost is behind another one at a place, as the race display writes it.
    pub fn gap(&self, at: &Split, key: GhostKey, other: GhostKey) -> Option<String> {
        let gap = self
            .studio
            .read()
            .gap(at, (key, other), self.on_the_timeline)?;
        Some(gap.to_string())
    }

    /// What a ghost is called, at the start of a line.
    pub fn name(&self, key: GhostKey) -> String {
        match key {
            GhostKey::Medal(Medal::Bronze) => "Bronze".into(),
            GhostKey::Medal(Medal::Silver) => "Silver".into(),
            GhostKey::Medal(Medal::Gold) => "Gold".into(),
            GhostKey::Number(_) => {
                let name = self.studio.read().doc.name(key).map(str::to_owned);
                name.unwrap_or_else(|| key.to_string())
            }
        }
    }

    /// The same within a sentence.
    pub fn name_inside(&self, key: GhostKey) -> String {
        key.medal()
            .map_or_else(|| self.name(key), |m| m.name().to_owned())
    }

    /// The ghosts that are on and can be shown, in the list's order.
    pub fn shown(&self) -> Vec<(GhostKey, Arc<Driver>)> {
        let s = self.studio.read();
        let all = s.race.iter().flat_map(|r| r.shown(&s.doc));
        all.map(|(k, d)| (k, Arc::clone(d))).collect()
    }

    /// The ghost that is followed: the chosen one, or the first one shown.
    pub fn focus(&self) -> Option<(GhostKey, Arc<Driver>)> {
        let s = self.studio.read();
        let (k, d) = s.focus()?;
        Some((k, Arc::clone(d)))
    }

    /// Whether there is anything to play: a ghost, or the tries of a training.
    pub fn anyone(&self) -> bool {
        self.focus().is_some() || self.studio.read().shows_crowds()
    }

    /// The ghost [`Playback::focus`] is compared with: the chosen one, or the first other one that could be read. It need not be shown.
    pub fn versus(&self) -> Option<(GhostKey, Arc<Driver>)> {
        let (focus, _) = self.focus()?;
        let usual = [self.versus, Medal::Silver.into(), Medal::Gold.into()];
        let mut others = usual.into_iter().chain(self.list()).filter(|k| *k != focus);
        others.find_map(|k| Some((k, self.driver(k)?)))
    }

    pub fn ticks(&self) -> f64 {
        self.studio.read().stage.transport.ticks()
    }

    /// The step a ghost is at itself.
    pub fn ticks_of(&self, key: GhostKey) -> f64 {
        self.studio.read().own_ticks(key)
    }

    /// Where the timeline begins and ends.
    pub fn ends(&self) -> (f64, f64) {
        let s = self.studio.read();
        (s.start(), s.end())
    }

    /// Where the followed car is, in u.
    pub fn focus_position(&self) -> Option<[f32; 3]> {
        self.studio.read().focus_position()
    }

    /// The cars to draw. `following`: the camera goes with [`Playback::focus`]. `painted`: whether a skin is there.
    pub fn cars(&self, rig: &CarRig, following: bool, painted: impl Fn(u8) -> bool) -> Vec<Placed> {
        let options = CarOptions {
            following,
            hide_overlaps: self.hide_overlaps,
            detailed: self.detailed,
        };
        tmds_session::cars(&self.studio.read(), rig, options, painted)
    }

    /// What the chosen camera of the game sees with the car that is driven, or else with [`Playback::focus`].
    pub fn chase(&self) -> Option<SeenView> {
        let s = self.studio.read();
        let (race, t) = (s.race.as_ref()?, &s.stage.transport);
        if s.drive.wheel().is_some() {
            return s.driver_sees();
        }
        let choice = s.cameras();
        let (key, _) = s.focus()?;
        let watched = s.watched(key)?;
        let mut chase = self.chase.borrow_mut();
        let is_its =
            |(serial, c): &(u64, Chase)| *serial == race.serial && *c.cameras() == race.cameras;
        if !chase.as_ref().is_some_and(is_its) {
            *chase = Some((race.serial, Chase::new(race.cameras)));
        }
        let (_, chase) = chase.as_mut()?;
        // The camera goes as the cars do, or they would tremble in front of it.
        let smooth = t.interpolation() == Interpolation::Linear;
        chase.view(&watched, &choice, s.own_ticks(key), smooth)
    }

    /// How the view behind the car has been turned by hand.
    pub fn behind(&self) -> Orbit {
        let b = self.studio.read().stage.behind;
        Orbit {
            yaw: b.yaw,
            pitch: b.pitch,
            distance: b.distance,
            ..super::camera::behind()
        }
    }
}

/// [`Playback::color`] for whoever reads the state already.
pub fn color_in(s: &State, key: GhostKey) -> [u8; 3] {
    let chosen = s.whose(key).and_then(|w| s.doc.colour(w));
    chosen.map_or_else(|| super::ghost_ui::usual_color(key), |c| c.0)
}

/// Tests set the scene with the same commands, applied at once.
#[cfg(all(test, not(target_arch = "wasm32")))]
#[allow(clippy::disallowed_methods)]
mod hands {
    use tmds_session::{
        Change, Command, GhostsFollow, GhostsSet, Moment, PlaybackPause, PlaybackSeek, PlaybackSet,
        PlaybackStep,
    };

    use super::*;

    impl Playback {
        pub fn run(&self, c: impl Into<Command>) {
            self.studio.send(c);
            self.studio.apply_before_the_picture();
        }

        pub fn open(&self, race: Option<Race>) {
            self.studio.bring_race(race, None);
        }

        pub fn on(&self) -> [bool; 3] {
            Medal::ALL.map(|m| self.is_on(m))
        }

        pub fn show(&self, on: [bool; 3]) {
            for m in Medal::ALL {
                self.run(GhostsSet {
                    shown: on[m.index()].into(),
                    ..GhostsSet::of(m)
                });
            }
        }

        pub fn playing(&self) -> bool {
            self.studio.read().stage.transport.playing
        }

        pub fn end(&self) -> f64 {
            self.studio.read().end()
        }

        /// Without going behind the car, which the button and the key do.
        pub fn play(&self) {
            self.run(tmds_session::PlaybackPlay {
                go_behind: false,
                ..crate::keys::play()
            });
        }

        pub fn toggle(&self) {
            if self.playing() {
                self.run(PlaybackPause {});
            } else {
                self.play();
            }
        }

        /// As far as the race goes, like the timeline.
        pub fn seek(&self, step: f64) {
            let is_known = self.studio.read().is_ready() && self.focus().is_some();
            let end = if is_known { self.end() } else { f64::MAX };
            let start = self.studio.read().start();
            self.run(PlaybackSeek::of(Moment::Step(step.clamp(start, end))));
        }

        pub fn step(&self, steps: i32) {
            self.run(PlaybackStep { steps });
        }

        pub fn restart(&self) {
            self.seek(0.0);
        }

        pub fn set_speed(&self, speed: f64) {
            self.run(PlaybackSet {
                speed: Some(speed),
                ..PlaybackSet::of()
            });
        }

        pub fn set_focus(&self, m: Medal) {
            self.run(GhostsFollow::of(m));
        }

        pub fn turn_behind(&self, f: impl Fn(&mut Orbit)) {
            let mut o = self.behind();
            f(&mut o);
            self.run(set_behind(o));
        }

        pub fn reset_behind(&self) {
            self.run(CameraSet {
                yaw_deg: Change::Reset,
                pitch_deg: Change::Reset,
                distance: Change::Reset,
                ..CameraSet::of(WhichCamera::Behind)
            });
        }

        /// The ghost that is read next.
        pub fn next_to_decode(&self) -> Option<Medal> {
            let s = self.studio.read();
            let next = s.race.as_ref()?.waiting(&s.doc);
            next.first()?.medal()
        }

        /// Ghosts that are not read yet.
        pub fn unread(&self) -> usize {
            let race = self.race();
            race.map_or(0, |r| {
                let unread =
                    |r: &Recording| matches!(r, Recording::Waiting | Recording::Reading(_));
                r.ghosts.iter().filter(|e| unread(&e.recording)).count()
            })
        }
    }
}

/// The command that makes the camera behind the car stand like this, no nearer or farther than it can.
pub fn set_behind(o: Orbit) -> CameraSet {
    let (near, far) = Behind::DISTANCES;
    CameraSet {
        yaw_deg: f64::from(o.yaw).to_degrees().into(),
        pitch_deg: f64::from(o.pitch).to_degrees().into(),
        distance: f64::from(o.distance.clamp(near, far)).into(),
        ..CameraSet::of(WhichCamera::Behind)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use tmds_session::Shell;
    use tmds_session::made_up::race;

    #[test]
    fn a_ghost_is_compared_with_another_one() {
        let shell = Shell::default();
        let mut p = Playback::new(shell.studio());
        p.open(Some(race()));
        let names = |p: &Playback| (p.focus().map(|f| f.0), p.versus().map(|f| f.0));
        let key = |m: Medal| Some(GhostKey::from(m));
        assert_eq!(names(&p), (key(Medal::Gold), key(Medal::Silver)));
        p.set_focus(Medal::Bronze);
        p.versus = Medal::Bronze.into();
        assert_eq!(p.versus().map(|f| f.0), key(Medal::Silver), "not itself");
        // One that cannot be read is no reason to compare with nobody.
        let fail = |m: Medal| {
            let mut s = shell.session();
            let race = s.race_mut().expect("a race");
            let e = race.ghosts.iter_mut().find(|e| e.key == m.into());
            e.expect("there").recording = Recording::Failed("broken".into());
        };
        p.set_focus(Medal::Gold);
        p.versus = Medal::Bronze.into();
        fail(Medal::Bronze);
        assert_eq!(p.versus().map(|f| f.0), key(Medal::Silver));
        p.set_focus(Medal::Silver);
        fail(Medal::Gold);
        assert_eq!(names(&p), (key(Medal::Silver), None), "nobody is left");
        p.show([false; 3]);
        assert_eq!(names(&p), (None, None));
    }

    /// Whenever the car glides between two records, so does the camera behind it, at every speed. Else the car trembles in the picture.
    #[test]
    fn the_camera_glides_with_the_car() {
        let shell = Shell::default();
        let p = Playback::new(shell.studio());
        p.open(Some(race()));
        for (speed, smooth, glides) in [(1.0, true, true), (0.5, false, true), (1.0, false, false)]
        {
            p.set_speed(speed);
            p.run(tmds_session::PlaybackSet {
                smooth: Some(smooth),
                ..tmds_session::PlaybackSet::of()
            });
            let at = |ticks: f64| {
                p.seek(ticks);
                let car = p.focus_position().expect("a car");
                (car, p.chase().expect("a view").view.eye)
            };
            let (from, half, to) = (at(200.0), at(200.5), at(201.0));
            let share = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| {
                let i = (0..3).max_by(|i, j| {
                    let far = |k: usize| (c[k] - a[k]).abs();
                    far(*i).total_cmp(&far(*j))
                });
                let i = i.expect("three");
                assert!((c[i] - a[i]).abs() > 1e-3, "it drives");
                (b[i] - a[i]) / (c[i] - a[i])
            };
            let car = share(from.0, half.0, to.0);
            let eye = share(from.1, half.1, to.1);
            let expected = if glides { 0.5 } else { 0.0 };
            assert!((car - expected).abs() < 0.05, "{speed} {smooth}: car {car}");
            assert!((eye - expected).abs() < 0.05, "{speed} {smooth}: eye {eye}");
        }
    }

    /// Degrees and back turn the camera by nothing.
    #[test]
    fn a_turned_camera_stays_as_it_was_turned() {
        let shell = Shell::default();
        let p = Playback::new(shell.studio());
        for i in 0..200 {
            let yaw = i as f32 * 0.06 - 6.0;
            p.turn_behind(|o| (o.yaw, o.pitch) = (yaw, yaw * 0.1));
            assert_eq!((p.behind().yaw, p.behind().pitch), (yaw, yaw * 0.1));
        }
        p.reset_behind();
        assert_eq!(p.behind(), super::super::camera::behind());
    }
}
