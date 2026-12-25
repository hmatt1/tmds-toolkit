//! `video.get_plan` and `video.export` in the app: for programs that have joined ([`Films::look_at`], [`Films::begin_later`]), and for `--film` ([`Films::export`]), which gives a path of
//! its own. **A program names no path:** its film goes into the folder that the person has chosen, under a name that is free.

use std::path::{Path, PathBuf};

use eframe::egui;
use serde_json::{Value as Json, json};
use tmds_core::tracks::TrackSource;
use tmds_session::{
    Caller, Effect, Error, JobId, Kind, Shell, Studio, VideoExport, VideoGetPlan, VideoKind,
    VideoOver, VideoQuality, read,
};
use tmds_video::{IfThere, Offer, Quality, Ratio};

use super::{Ends, Films, Order, To, Whose, busy};
use crate::host::Host;
use crate::tracks::film::{FilmOrder, Shown};
use crate::viewers::SourceView;

/// The usual film: as large as most screens, and as smooth.
impl Order {
    pub fn usual(ends: Ends) -> Self {
        Self {
            from: ends.start,
            to: ends.finish,
            countdown: false,
            size: (1920, 1080),
            rate: Ratio { num: 60, den: 1 },
            quality: Quality::Good,
            speed: Ratio::ONE,
            sound: true,
            music: true,
            shown: Shown::default(),
            as_pictures: false,
        }
    }
}

/// What the parameters of either command come to.
fn order(studio: &Studio, p: &VideoGetPlan) -> Result<Order, Error> {
    let s = studio.read();
    if s.race.is_none() {
        return Err(Error::needs("track", "no track with ghosts is open"));
    }
    if !s.is_ready() {
        let text = "the ghosts are still being read: try again in a moment";
        return Err(Error::new(Kind::NotReady, text).with("why", "loading"));
    }
    if s.focus().is_none() {
        return Err(Error::needs("ghost", "no ghost is shown"));
    }
    let ends = Ends::of(&s);
    let mut o = Order::usual(ends);
    // Before the first ghost there is only the countdown. What the person has chosen for the screen does not count: a program cannot see that.
    let is_before = p.from_step.is_some_and(|f| i64::from(f) < ends.start);
    o.countdown = p.countdown.unwrap_or(is_before);
    let first = if o.countdown {
        ends.first()
    } else {
        ends.start
    };
    let within = |what: &'static str, v: i64, min: i64, max: i64| {
        if (min..=max).contains(&v) {
            return Ok(v);
        }
        Err(Error::out_of_range(what, min as f64, max as f64).with("field", what))
    };
    if let Some(from) = p.from_step {
        o.from = within("from_step", from.into(), first, ends.end - 1)?;
        o.to = o.to.max(o.from + 1);
    } else if p.countdown == Some(true) {
        o.from = first;
    }
    if let Some(to) = p.to_step {
        o.to = within("to_step", to.into(), o.from + 1, ends.end)?;
    }
    if let Some(size) = p.size_px {
        o.size = size.0.into();
    }
    if let Some(rate) = p.rate {
        o.rate = Ratio { num: rate, den: 1 };
    }
    o.quality = match p.quality.unwrap_or_default() {
        VideoQuality::Small => Quality::Small,
        VideoQuality::Good => Quality::Good,
        VideoQuality::Best => Quality::Best,
    };
    if let Some(speed) = p.speed {
        let out = || Error::out_of_range("speed", 1.0 / 16.0, 16.0).with("field", "speed");
        let is_one = (1.0 / 16.0..=16.0).contains(&speed);
        // In thousandths, or as one over a whole number: a third is one, too.
        let part = (1.0 / speed).round();
        let speed = if is_one && speed < 1.0 && (part * speed - 1.0).abs() < 1e-3 {
            Ratio::new(1, part as u32)
        } else {
            Ratio::new((speed.clamp(0.0, 16.0) * 1000.0).round() as u32, 1000)
        };
        // As far as a film's numbers go.
        let speed = speed.filter(|s| is_one && s.num <= 1000 && s.den <= 1000);
        o.speed = speed.ok_or_else(out)?;
    }
    let can_be_heard = o.settings().can_be_heard();
    if p.sound == Some(true) && !can_be_heard {
        let text = "a video has sound only at speed 1 for now";
        return Err(Error::invalid(text).with("field", "sound"));
    }
    o.sound = p.sound.unwrap_or(can_be_heard);
    o.music = p.music.unwrap_or(s.doc.effect(Effect::Music).on);
    for w in &p.without {
        match w {
            VideoOver::RaceDisplay => o.shown.race_display = false,
            VideoOver::Names => o.shown.names = false,
            VideoOver::Lines => o.shown.lines = false,
            VideoOver::Markers => o.shown.markers = false,
        }
    }
    o.as_pictures = p.kind == Some(VideoKind::Pictures);
    o.check()?;
    Ok(o)
}

/// What a film comes to, for the caller, as far as nobody has to be asked.
fn outline(o: &Order) -> Json {
    let settings = o.settings();
    let clock = settings.clock();
    json!({
        "from_step": o.from,
        "to_step": o.to,
        "countdown": o.countdown,
        "length_s": clock.seconds(),
        "pictures": clock.pictures(),
        "size_px": [o.size.0, o.size.1],
        // Of numbered pictures nobody knows before the first ones.
        "about_bytes": (!o.as_pictures).then(|| settings.about_bytes()),
    })
}

/// The same, with what this computer can do.
fn plan(o: &Order, offer: &Offer) -> Json {
    let mut plan = outline(o);
    plan["possible"] = offer.video.into();
    plan["sound"] = (offer.sound && o.sound).into();
    plan["music"] = (offer.sound && o.sound && o.music).into();
    plan["why"] = offer.why.clone().into();
    plan
}

/// No video can be made here.
fn no_encoder(offer: Offer) -> Error {
    let why = offer.why.unwrap_or_default();
    Error::unavailable("no_encoder", why)
}

/// A size for a sentence.
fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// A program's film that can begin as soon as its track is built.
pub struct Later {
    race: Option<TrackSource>,
    order: Order,
    path: PathBuf,
    program: String,
    /// How many bytes it may have.
    pub at_most: u64,
}

/// A program that wants a film, and what the person allows it.
pub struct ByProgram<'a> {
    /// As the person sees it.
    pub name: &'a str,
    pub folder: &'a Path,
    /// How much may still be written, and how much that is each time.
    pub left: u64,
    pub at_once: u64,
}

impl ByProgram<'_> {
    /// Whether there is room for a film of this size.
    fn has_room(&self, about: u64) -> Result<(), Error> {
        if about <= self.left {
            return Ok(());
        }
        let text = format!(
            "this video may need up to {}, and programs may write only {} more: they have {} each time the person lets them join. Make it shorter or smaller, or ask the \
             person to allow more, under Programs in the app",
            gb(about),
            gb(self.left),
            gb(self.at_once)
        );
        let e = Error::new(Kind::NotAllowed, text).with("why", "used_up");
        let e = e.with("right", "app.write");
        Err(e.with("needed", about).with("left", self.left))
    }
}

impl Films {
    /// What this computer can do. The first time it takes some seconds, which the caller waits for in turns.
    fn offer_now(&self, ctx: &egui::Context, o: &Order) -> Result<Offer, Error> {
        self.offer(ctx, o).ok_or_else(|| {
            let text = "what this computer can do is being found out: try again in a moment";
            Error::new(Kind::NotReady, text).with("why", "trying_encoder")
        })
    }

    /// Answers `video.get_plan`.
    ///
    /// # Errors
    /// The command's. `not_ready`: ask again.
    pub fn get_plan(
        &self,
        ctx: &egui::Context,
        studio: &Studio,
        params: Json,
    ) -> Result<Json, Error> {
        let o = order(studio, &read(params)?)?;
        Ok(plan(&o, &self.offer_now(ctx, &o)?))
    }

    /// Answers `video.export`: its job, and what [`Films::get_plan`] says. `params`: without `to` and `overwrite`, which are in the second `To`.
    ///
    /// # Errors
    /// The command's. `not_ready`: ask again.
    pub fn export(
        &self,
        ctx: &egui::Context,
        host: &Host,
        view: &dyn SourceView,
        params: Json,
        to: To,
    ) -> Result<Json, Error> {
        let o = order(&host.studio(), &read(params)?)?;
        let offer = self.offer_now(ctx, &o)?;
        if !offer.video {
            return Err(no_encoder(offer).with("instead", "kind: pictures"));
        }
        let mut answer = plan(&o, &offer);
        let job = host.shell().session().begin_film(Caller::Start);
        let whose = Whose {
            job: Some(job),
            program: None,
        };
        let begun = self.begin(ctx, o, to, whose, |order| view.film(ctx, order));
        if let Err(e) = begun {
            host.shell().session().end_job(job, Err(e.clone()));
            return Err(e);
        }
        answer["job"] = job.to_string().into();
        answer["state"] = "running".into();
        Ok(answer)
    }

    /// Answers `video.export` for a program that has joined, as far as it can be answered at once: what the film comes to, and all that it takes to begin with it.
    ///
    /// # Errors
    /// The command's.
    pub fn look_at(
        &self,
        ctx: &egui::Context,
        shell: &Shell,
        by: &ByProgram<'_>,
        mut params: Json,
    ) -> Result<(Json, Later), Error> {
        let VideoExport { to, .. } = read(params.clone())?;
        let name = tmds_rpc::video_name(&to.app)?;
        if let Some(p) = params.as_object_mut() {
            p.remove("to");
        }
        let studio = shell.studio();
        let order = order(&studio, &read(params)?)?;
        if order.as_pictures {
            let text = "programs can save .mp4 videos, and no numbered pictures";
            return Err(Error::invalid(text).with("field", "kind"));
        }
        let at_most = order.settings().about_bytes();
        by.has_room(at_most)?;
        // If that is not known yet, it is found out before the film begins.
        if let Some(offer) = self.offer(ctx, &order).filter(|o| !o.video) {
            return Err(no_encoder(offer));
        }
        if self.is_busy() {
            return Err(busy());
        }
        let race = studio.read().race.as_ref().map(|r| r.source);
        let later = Later {
            race,
            at_most,
            path: by.folder.join(name),
            program: by.name.to_owned(),
            order,
        };
        Ok((outline(&later.order), later))
    }

    /// Begins with it. The race is taken as it is now; if the encoder does not work here, or the folder is gone, the job says so.
    ///
    /// # Errors
    /// `not_ready` while its track is still being built, and `busy` while the person saves one: it is tried again. All else is for good.
    pub fn begin_later(
        &self,
        ctx: &egui::Context,
        shell: &Shell,
        views: &[Box<dyn SourceView>],
        later: &Later,
        job: JobId,
    ) -> Result<(), Error> {
        let now = shell.studio().read().race.as_ref().map(|r| r.source);
        if now != later.race {
            let text = "another track was opened before the video could begin";
            return Err(Error::new(Kind::Conflict, text).with("why", "track"));
        }
        #[cfg(all(test, windows))]
        if self.0.borrow().track_is_late {
            return Err(Error::new(Kind::NotReady, "a test says so"));
        }
        let to = To::Path {
            path: later.path.clone(),
            // Whatever is there stays, and whatever comes there meanwhile.
            if_there: IfThere::TakeNext,
        };
        let whose = Whose {
            job: Some(job),
            program: Some(later.program.clone()),
        };
        self.begin(ctx, later.order.clone(), to, whose, |order: &FilmOrder| {
            // One of the views has the race. The others say only that they have none.
            let mut said = None;
            for v in views {
                match v.film(ctx, order) {
                    Ok(race) => return Ok(race),
                    Err(e) if e.why() == Some("no_track") => {
                        said.get_or_insert(e);
                    }
                    Err(e) => said = Some(e),
                }
            }
            Err(said.unwrap_or_else(|| Error::needs("game", "no game is open in the app")))
        })
    }
}
