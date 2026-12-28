//! A session for a film of the open race (`docs/studio/video.md`, part 2). It is a copy, so whoever watches or drives meanwhile changes nothing in the
//! film. Its clock never runs: whoever makes the film puts it where the next picture is.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::Deserialize;

use crate::drive::Check;
use crate::error::{Error, Kind};
use crate::history::Caller;
use crate::jobs::JobId;
use crate::names::GhostKey;
use crate::race::{Ground, Race, Recording};
use crate::session::{Session, Stage, State};
use crate::sounds::{Eyes, heard_at};

/// Width and height in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct VideoSize(pub [u32; 2]);

/// How much room a film may take, for how good it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoQuality {
    Small,
    #[default]
    Good,
    Best,
}

/// What comes out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoKind {
    #[default]
    Mp4,
    Pictures,
}

/// Where a program's video goes: into the folder that the person has chosen in the app. Only its name is said, and never a path.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InTheApp {
    pub app: String,
}

/// A file that was made. `size`: in bytes; `None` for a folder with pictures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilmFile {
    pub path: PathBuf,
    pub size: Option<u64>,
}

/// A film that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilmMade {
    /// Where it really is, which can be another name than the one that was asked for.
    pub film: FilmFile,
    /// Its sound, where that had to be a file of its own.
    pub sound: Option<FilmFile>,
    /// Whether it has its sound in it.
    pub is_heard: bool,
    /// What of it is not as it was wanted, for whoever has asked for it.
    pub warning: Option<String>,
}

/// Who does not want a film any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffBy {
    /// Whoever has asked for it, or they are gone.
    Caller,
    Person,
}

impl FilmMade {
    /// Where its sound is: `inside`, a `file` beside it, or `none`.
    pub fn sound_is(&self) -> &'static str {
        match (self.is_heard, &self.sound) {
            (true, _) => "inside",
            (false, Some(_)) => "file",
            (false, None) => "none",
        }
    }

    pub fn bytes(&self) -> u64 {
        let all = [Some(&self.film), self.sound.as_ref()];
        all.into_iter().flatten().filter_map(|f| f.size).sum()
    }
}

/// What lies over the picture of the race.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoOver {
    RaceDisplay,
    /// The names over the cars.
    Names,
    Lines,
    /// The lines and labels at the start, the checkpoints and the finish.
    Markers,
}

impl Session {
    /// A job for a film. It goes on whatever is opened meanwhile, and holds up nobody. It ends with [`Session::end_film`], or with [`Session::end_job`] if nothing comes of it.
    pub fn begin_film(&mut self, who: Caller) -> JobId {
        self.film_job(who)
    }

    /// A session with the open race as it is now, for a film. `countdown`: whether its timeline begins with that.
    ///
    /// # Errors
    /// There is nothing to film: no race, no ghost that is shown, somebody drives, or the ghosts are still being read.
    pub fn for_film(&self, countdown: bool) -> Result<Self, Error> {
        let s = self.state();
        let race = s.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        if s.drive.is_on() {
            let text = "somebody is driving: a video can be saved afterwards";
            return Err(Error::not_now("driving", text));
        }
        // Those that are not shown count, too: gaps are measured against them. A film must not depend on which was there first.
        let known = |r: &Recording| matches!(r, Recording::Ready(_) | Recording::Failed(_));
        if !race.ghosts.iter().all(|e| known(&e.recording)) || s.undriven().next().is_some() {
            let text = "the ghosts are still being read: try again in a moment";
            return Err(Error::new(Kind::NotReady, text).with("why", "loading"));
        }
        if !s.sight().anyone() {
            return Err(Error::needs("ghost", "no ghost is shown"));
        }
        let mut film = Self::copy_of(self, race.clone());
        film.state_mut().stage.transport.countdown = countdown;
        // Its list follows the document, and its timeline begins where it should.
        film.turned();
        let start = film.state().start();
        film.show_moment(start);
        Ok(film)
    }

    fn copy_of(&self, mut race: Race) -> Self {
        for g in &mut race.grounds {
            // Who has been asked for it works for the other session.
            if matches!(g, Ground::Wanted | Ground::Asked) {
                *g = Ground::Unknown;
            }
        }
        // Every field has its name here, so that a new one does not compile until somebody has decided whether a film has the same.
        let State {
            doc,
            race: _,
            stage,
            checks,
            runs,
            motions,
            crowds,
            // What is on its way, and what of the ghosts is nowhere else: that is for whoever keeps them.
            coming: _,
            can_redo: _,
            saved_runs: _,
            undone: _,
            drives: _,
            kept_last: _,
            unsaved: _,
            saved: _,
            stored: _,
            binned: _,
            still_kept: _,
            brought: _,
            copies: _,
            named: _,
            // What programs have done, and what is held for the person because of that.
            guests: _,
            older: _,
            // Nobody drives in a film, nor looks into a step.
            kept_drive: _,
            kept_near: _,
            drive: _,
            ended: _,
            keys: _,
            keys_last: _,
            last: _,
            earlier: _,
            held_so_far: _,
            // Whom somebody races, their best, their tries, whose the ghosts are, and the finished drives that are being stored: for whoever drives, and for the host.
            finished: _,
            rivals: _,
            tries: _,
            by_program: _,
            same_drive: _,
            compared: _,
            // Its own.
            today: _,
            revision: _,
            seen: _,
            // What is built is a project's, and in no film.
            building: _,
        } = self.state();
        let Stage {
            transport,
            followed,
            behind,
            cameras,
            sound,
            lab,
            horns,
            selected: _,
            timeline: _,
            // For the next one that is opened, and none is.
            crowds: _,
        } = stage;
        let mut stage = Stage {
            transport: transport.clone(),
            followed: *followed,
            behind: *behind,
            cameras: *cameras,
            sound: *sound,
            lab: *lab,
            horns: *horns,
            selected: BTreeSet::new(),
            timeline: None,
            crowds: crate::CrowdTaste::default(),
        };
        // Nobody can look into a step of a film.
        stage.lab.is_open = false;
        let t = &mut stage.transport;
        // Pictures lie between the steps.
        (t.playing, t.speed, t.smooth) = (false, 1.0, true);
        let mut film = Self::default();
        *film.state_mut() = State {
            doc: doc.clone(),
            race: Some(race),
            stage,
            checks: checks
                .iter()
                .filter(|(_, c)| !matches!(c, Check::Checking(_)))
                .map(|(n, c)| (*n, c.clone()))
                .collect(),
            runs: runs.clone(),
            motions: motions.finished(),
            crowds: crowds.iter().map(crate::Crowd::for_film).collect(),
            ..State::default()
        };
        film
    }

    /// Puts the clock at a moment, as far as there is one. Nothing plays.
    pub fn show_moment(&mut self, ticks: f64) {
        let s = self.state_mut();
        let ticks = ticks.clamp(s.start(), s.end().max(s.start()));
        s.stage.transport.place(ticks);
    }

    /// For the sound of a film: as [`Session::prepare_looks`], for what is heard in a step and in those before it.
    pub fn prepare_sounds(&mut self, step: i64, eyes: Option<&Eyes>) -> bool {
        let keys = heard_at(self.state(), step, eyes);
        self.are_worked_out(&keys)
    }

    /// Has worked out what these ghosts do, and tells whether all of it is there. What has failed is not waited for.
    pub(crate) fn are_worked_out(&mut self, keys: &[GhostKey]) -> bool {
        self.want_sounds(keys);
        let s = self.state();
        keys.iter().all(|key| {
            let driver = s.race.as_ref().and_then(|r| r.driver(*key));
            driver.is_some_and(|d| s.motions.has(*key, d)) && !self.is_at_sounds_of(*key)
        })
    }
}

#[cfg(test)]
mod tests {
    use tmds_core::ghosts::Medal;

    use crate::made_up::{crowd, finish_jobs, playback};
    use crate::*;

    #[test]
    fn a_film_has_the_race_and_nothing_of_what_comes_later() {
        let mut p = playback();
        p.seek(100.0);
        p.follow(Medal::Bronze);
        let mut film = p.0.for_film(false).expect("a film");
        assert_eq!(film.state().stage.transport.ticks(), 0.0, "at the start");
        let look = |s: &Session| {
            let s = s.state();
            let key = s.focus().expect("a ghost").0;
            (key, s.focus_position(), s.end())
        };
        film.show_moment(100.0);
        assert_eq!(look(&film), look(&p.0));
        let was = look(&film);
        // The visitor goes on.
        p.show([false, false, true]);
        p.seek(7.0);
        p.0.open_race(None);
        assert_eq!(look(&film), was);
        // There is nothing before the start and nothing after the end.
        for (at, is) in [(-500.0, 0.0), (1e9, was.2), (33.25, 33.25)] {
            film.show_moment(at);
            assert_eq!(film.state().stage.transport.ticks(), is);
        }
        // Every picture is at its own place, also between the steps.
        assert_eq!(film.state().stage.transport.moment(), 33.25);
    }

    #[test]
    fn a_film_can_begin_with_the_countdown() {
        let mut p = playback();
        p.speed(4.0);
        let film = p.0.for_film(true).expect("a film");
        let s = film.state();
        assert_eq!(s.start(), -(COUNTDOWN as f64));
        assert_eq!(s.stage.transport.ticks(), s.start());
        assert_eq!(s.start_sign(), Some(StartSign::Three));
        assert!(
            !s.stage.transport.playing && s.stage.transport.speed == 1.0,
            "whatever the visitor plays"
        );
        assert_eq!(p.state().start(), 0.0, "theirs is as it was");
        // It does not come from white: chats and folders show the first picture.
        assert_eq!(s.white(), 16);
        assert_eq!(s.over(None, Audience::Film).white, 0);
    }

    #[test]
    fn what_cannot_be_filmed_is_said() {
        let why = |s: &Session| {
            let e = s.for_film(false).err().expect("refused");
            (e.kind, e.why().map(str::to_owned))
        };
        let mut s = Session::default();
        assert_eq!(why(&s).0, Kind::NotNow);
        s.open_race(Some(made_up::unread_race()));
        assert_eq!(why(&s), (Kind::NotReady, Some("loading".into())));
        let mut p = playback();
        p.show([false; 3]);
        assert_eq!(why(&p.0).0, Kind::NotNow);
        p.show([true; 3]);
        p.0.call(Caller::Person, "drive.start", serde_json::json!({}))
            .expect("drives");
        assert_eq!(why(&p.0), (Kind::NotNow, Some("driving".into())));
    }

    /// A film goes on while another track is opened, and does not keep anybody from driving meanwhile.
    #[test]
    fn a_films_job_is_its_own() {
        let mut p = playback();
        let job = p.0.begin_film(Caller::Person);
        p.0.open_race(Some(made_up::race()));
        p.0.close_game();
        assert_eq!(p.0.job(job), Some(&JobState::Running));
        let file = std::path::Path::new("someone").join("race 2.mp4");
        let film = FilmFile {
            path: file.clone(),
            size: Some(7),
        };
        p.0.end_film(
            job,
            FilmMade {
                film,
                sound: None,
                is_heard: true,
                warning: None,
            },
        );
        assert_eq!(p.0.job(job), Some(&JobState::Done));
        assert_eq!(p.0.made_file(job), Some(file.as_path()));
        // Other programs are not told whose folder it is.
        let told =
            p.0.call(
                Caller::Person,
                "jobs.get",
                serde_json::json!({ "job": job.to_string() }),
            )
            .expect("known");
        assert_eq!(
            (&told["file"], &told["size"]),
            (&"race 2.mp4".into(), &7.into())
        );
        assert!(!p.0.is_busy());
    }

    /// Whoever wants it says that they do not any more, or is gone. Whoever makes it ends it, and until then it is still being made.
    #[test]
    fn a_film_is_called_off_by_whoever_wants_it() {
        let (one, other) = (Caller::Connection(1), Caller::Connection(2));
        let mut p = playback();
        let [mine, theirs, last] = [Caller::Person, one, one].map(|who| p.0.begin_film(who));
        for (who, job) in [(one, mine), (other, theirs)] {
            let e = p.0.cancel_job(who, job).expect_err("not theirs");
            assert_eq!((e.kind, e.why()), (Kind::NotAllowed, Some("not_yours")));
        }
        assert!(p.0.works_for(one) && !p.0.works_for(other));
        p.0.film_goes_on(theirs, 3, 90);
        let is = |s: &mut Session, job: JobId| {
            let params = serde_json::json!({ "job": job.to_string() });
            s.call(one, "jobs.get", params).expect("known")
        };
        // Nobody else is told of it, not even that there is one; the person is.
        let ask = |s: &mut Session, who| {
            let params = serde_json::json!({ "job": theirs.to_string() });
            s.call(who, "jobs.get", params).map(|j| j["state"].clone())
        };
        let e = ask(&mut p.0, other).expect_err("another one's");
        assert_eq!(e.kind, Kind::NotFound);
        assert_eq!(ask(&mut p.0, Caller::Person).expect("known"), "running");
        p.0.film_waits(theirs, Some("drive"));
        assert_eq!(is(&mut p.0, theirs)["waits_for"], "drive");
        p.0.film_waits(theirs, None);
        let now = is(&mut p.0, theirs);
        assert!(now["waits_for"].is_null());
        assert_eq!(
            [&now["state"], &now["done"], &now["of"]],
            ["running".into(), 3.into(), serde_json::Value::from(90)].each_ref()
        );
        // The encoder has stood still, and it is made again: the same job.
        assert_eq!(now["attempt"], 1);
        p.0.film_goes_on(theirs, 0, 90);
        p.0.film_is_made_again(theirs, 2);
        let now = is(&mut p.0, theirs);
        assert_eq!(
            [&now["state"], &now["done"], &now["attempt"]],
            ["running".into(), 0.into(), serde_json::Value::from(2)].each_ref()
        );
        p.0.cancel_job(one, theirs).expect("their own");
        let off = |s: &Session| [mine, theirs, last].map(|j| s.is_called_off(j));
        assert_eq!(off(&p.0), [false, true, false]);
        assert_eq!(is(&mut p.0, theirs)["state"], "running");
        assert_eq!(p.0.called_off_by(theirs), Some(OffBy::Caller));
        p.0.call_off_film(theirs, OffBy::Person);
        assert_eq!(p.0.called_off_by(theirs), Some(OffBy::Person));
        p.0.caller_left(one);
        assert_eq!(off(&p.0), [false, true, true]);
        // Of one that is over nothing is said any more.
        let film = FilmFile {
            path: "a.mp4".into(),
            size: Some(5),
        };
        let sound = FilmFile {
            path: "a.wav".into(),
            size: Some(2),
        };
        let made = FilmMade {
            film,
            sound: Some(sound),
            is_heard: false,
            warning: None,
        };
        p.0.end_film(theirs, made);
        assert_eq!(p.0.film_made(theirs).map(FilmMade::bytes), Some(7));
        let over = is(&mut p.0, theirs);
        assert_eq!(
            (&over["sound_file"], &over["sound"]),
            (&"a.wav".into(), &"file".into())
        );
        assert_eq!(off(&p.0), [false, false, true]);
    }

    /// What the ghosts show is worked out again for the film where the visitor's session is not done with it.
    #[test]
    fn a_film_waits_for_what_is_not_known() {
        let mut p = crowd(3);
        p.follow(Medal::Gold);
        // Somebody has begun with it, for the other session.
        p.0.want_sounds(&[Medal::Gold.into()]);
        let mut film = p.0.for_film(false).expect("a film");
        film.show_moment(50.0);
        assert!(!film.prepare_looks());
        finish_jobs(&mut film);
        assert!(film.prepare_looks());
        // Those that the visitor's session knows are there at once.
        finish_jobs(&mut p.0);
        let mut film = p.0.for_film(false).expect("a film");
        assert!(film.prepare_looks() && film.prepare_sounds(50, None));
    }
}
