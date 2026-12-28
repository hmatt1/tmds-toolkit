//! What programs that have joined may write: videos, into the one folder that the person has chosen for them, and only so much each time they are let in
//! (`docs/studio/scripting.md` 8.7).

use serde_json::{Value as Json, json};
use tmds_rpc::VideosFolder;
use tmds_session::{FilmMade, JobId, JobState, OffBy, Session};

/// So much they may write each time joining is switched on, and so much more each time the person says so: 20 GB.
pub const AT_ONCE: u64 = 20_000_000_000;
/// With less room than that left the person is asked.
const LITTLE: u64 = 2_000_000_000;

#[derive(Debug)]
pub struct Videos {
    /// `None`: they may not write anything.
    folder: Option<VideosFolder>,
    allowed: u64,
    written: u64,
    /// Those that are being made, and what each may need at most.
    making: Vec<(JobId, u64)>,
    /// One was refused as there was no room for it.
    was_refused: bool,
    /// Something has changed that programs are told of.
    is_news: bool,
}

impl Default for Videos {
    fn default() -> Self {
        Self {
            folder: None,
            allowed: AT_ONCE,
            written: 0,
            making: Vec::new(),
            was_refused: false,
            is_news: false,
        }
    }
}

impl Videos {
    /// Programs are let in once more: what those before them have written does not count any more.
    pub fn begin_anew(&mut self) {
        let folder = self.folder.take();
        *self = Self {
            folder,
            ..Self::default()
        };
    }

    pub fn folder(&self) -> Option<&VideosFolder> {
        self.folder.as_ref()
    }

    /// The person has chosen this one, or none any more: then what is being written into it is called off.
    pub fn choose(&mut self, folder: Option<VideosFolder>, session: &mut Session) {
        if self.folder == folder {
            return;
        }
        if folder.is_none() {
            for (job, _) in &self.making {
                session.call_off_film(*job, OffBy::Person);
            }
            // There is nothing to be allowed any more.
            self.was_refused = false;
        }
        self.is_news |= self.folder.is_some() != folder.is_some();
        self.folder = folder;
    }

    /// How many bytes they may still write. What is being made counts with all that it may need.
    pub fn left(&self) -> u64 {
        let making: u64 = self.making.iter().map(|m| m.1).sum();
        self.allowed.saturating_sub(self.written + making)
    }

    /// How much is written, and of how much.
    pub fn used(&self) -> (u64, u64) {
        (self.written, self.allowed)
    }

    /// Whether the person has to say something, or programs can save nothing more, or not much.
    pub fn is_short(&self) -> bool {
        self.folder.is_some()
            && (self.was_refused || self.left() < LITTLE && self.making.is_empty())
    }

    pub fn was_refused(&self) -> bool {
        self.was_refused
    }

    pub fn refuse(&mut self) {
        self.was_refused = true;
    }

    pub fn allow_more(&mut self) {
        self.allowed += AT_ONCE;
        (self.was_refused, self.is_news) = (false, true);
    }

    /// The person has read that one was refused, and it stays at that.
    pub fn allow_no_more(&mut self) {
        self.was_refused = false;
    }

    pub fn has_begun(&mut self, job: JobId, at_most: u64) {
        self.making.push((job, at_most));
        // There is room, if not for the one before it.
        self.was_refused = false;
    }

    /// As if they had written so much already.
    #[cfg(all(test, windows))]
    pub fn has_written(&mut self, bytes: u64) {
        self.written = bytes;
    }

    /// Counts what is done now, by what it really has. Of one that has failed, or was called off, nothing is left.
    pub fn count(&mut self, session: &Session) {
        let written = &mut self.written;
        self.making.retain(|(job, _)| match session.job(*job) {
            Some(JobState::Running) => true,
            Some(JobState::Done) => {
                *written += session.film_made(*job).map_or(0, FilmMade::bytes);
                false
            }
            _ => false,
        });
    }

    /// For `rights.app` of `app.hello`.
    pub fn rights(&self) -> Json {
        match self.folder {
            Some(_) => json!({ "write": true, "left_bytes": self.left() }),
            None => json!({ "write": false }),
        }
    }

    pub fn take_news(&mut self) -> Option<Json> {
        std::mem::take(&mut self.is_news).then(|| self.rights())
    }
}

#[cfg(test)]
mod tests {
    use tmds_session::{Caller, Error, FilmFile, Kind};

    use super::*;

    fn folder(name: &str) -> Option<VideosFolder> {
        Some(VideosFolder {
            chosen: name.into(),
            real: name.into(),
        })
    }

    const PROGRAM: Caller = Caller::Connection(1);

    fn film(size: u64) -> FilmMade {
        let film = FilmFile {
            path: "a.mp4".into(),
            size: Some(size),
        };
        FilmMade {
            film,
            sound: None,
            is_heard: true,
            warning: None,
        }
    }

    /// What is written counts by its size, what is being made by what it may need, and what came to nothing not at all.
    #[test]
    fn only_so_much_is_written_at_once() {
        let mut s = Session::default();
        let mut v = Videos::default();
        assert_eq!(v.rights(), json!({ "write": false }));
        v.choose(folder("videos"), &mut s);
        assert_eq!(
            v.take_news(),
            Some(json!({ "write": true, "left_bytes": AT_ONCE }))
        );
        assert_eq!(v.take_news(), None);
        let [one, other] = [(); 2].map(|()| s.begin_film(PROGRAM));
        v.has_begun(one, 12_000_000_000);
        v.count(&s);
        assert_eq!(v.left(), 8_000_000_000);
        // Made again it is the same one: what the first try had written is gone.
        s.film_is_made_again(one, 2);
        v.count(&s);
        assert_eq!((v.left(), v.used().0), (8_000_000_000, 0));
        s.end_film(one, film(9_000_000_000));
        v.has_begun(other, 11_000_000_000);
        v.count(&s);
        assert_eq!((v.left(), v.used().0), (0, 9_000_000_000));
        assert!(!v.is_short(), "it is not known yet what that one takes");
        s.end_job(other, Err(Error::new(Kind::Cancelled, "off")));
        v.count(&s);
        assert_eq!(v.left(), 11_000_000_000);
        assert!(!v.is_short());
        v.refuse();
        assert!(v.is_short());
        v.allow_more();
        assert!(!v.is_short() && v.left() == 31_000_000_000);
        assert!(v.take_news().is_some());
        // The next time joining is switched on it begins from the start, in the same folder.
        v.begin_anew();
        assert_eq!((v.left(), v.folder().is_some()), (AT_ONCE, true));
    }

    #[test]
    fn whoever_takes_the_folder_away_stops_what_goes_there() {
        let mut s = Session::default();
        let mut v = Videos::default();
        v.choose(folder("videos"), &mut s);
        let job = s.begin_film(PROGRAM);
        v.has_begun(job, 5);
        // Another folder is for those that come after it.
        v.choose(folder("others"), &mut s);
        assert!(!s.is_called_off(job));
        v.choose(None, &mut s);
        assert_eq!(s.called_off_by(job), Some(OffBy::Person));
    }

    /// The person is told that one was refused for as long as that is of any use, and no longer.
    #[test]
    fn a_refusal_does_not_stay_for_good() {
        let mut s = Session::default();
        let mut v = Videos::default();
        for clears in [
            |v: &mut Videos, _: &mut Session| v.allow_more(),
            |v: &mut Videos, _: &mut Session| v.allow_no_more(),
            |v: &mut Videos, s: &mut Session| v.choose(None, s),
            |v: &mut Videos, s: &mut Session| v.has_begun(s.begin_film(PROGRAM), 5),
        ] {
            v.choose(folder("videos"), &mut s);
            v.refuse();
            assert!(v.was_refused() && v.is_short());
            clears(&mut v, &mut s);
            assert!(!v.was_refused());
        }
    }
}
