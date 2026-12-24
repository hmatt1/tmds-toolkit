//! `video.get_plan` and `video.export`, for whoever answers the host's commands in the app. **Files are theirs to allow:** they take `to` and `overwrite`
//! out of the parameters, look at what the caller may do, and give the path. With `dry_run` they ask for the plan: a film is long work, and nothing of it
//! is worth writing twice.

use eframe::egui;
use serde_json::{Value as Json, json};
use tmds_session::{Effect, Error, Kind, VideoGetPlan, VideoKind, VideoOver, VideoQuality, read};
use tmds_video::{Offer, Quality, Ratio};

use super::{Ends, Films, Order, To};
use crate::host::Host;
use crate::tracks::film::Shown;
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
fn order(host: &Host, p: &VideoGetPlan) -> Result<Order, Error> {
    let studio = host.studio();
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

/// What a film comes to, for the caller.
fn plan(o: &Order, offer: &Offer) -> Json {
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
        "possible": offer.video,
        "sound": offer.sound && o.sound,
        "music": offer.sound && o.sound && o.music,
        "why": offer.why,
    })
}

impl Films {
    /// What this computer can do. The first time it takes some seconds, which the caller waits for in turns.
    fn offer_now(&self, ctx: &egui::Context, o: &Order) -> Result<Offer, Error> {
        self.offer(ctx, o).ok_or_else(|| {
            let text = "what this computer can do is being found out: try again in a moment";
            Error::new(Kind::NotReady, text).with("why", "trying_encoder")
        })
    }

    /// Answers `video.get_plan`. Nobody asks before other programs can join the app.
    ///
    /// # Errors
    /// The command's. `not_ready`: ask again.
    #[cfg_attr(not(test), expect(dead_code))]
    pub fn get_plan(&self, ctx: &egui::Context, host: &Host, params: Json) -> Result<Json, Error> {
        let o = order(host, &read(params)?)?;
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
        let o = order(host, &read(params)?)?;
        let offer = self.offer_now(ctx, &o)?;
        if !offer.video {
            let why = offer.why.unwrap_or_default();
            let e = Error::unavailable("no_encoder", why);
            return Err(e.with("instead", "kind: pictures"));
        }
        let mut answer = plan(&o, &offer);
        let job = host.shell().session().begin_film();
        let begun = self.begin(ctx, o, to, Some(job), |order| view.film(ctx, order));
        if let Err(e) = begun {
            host.shell().session().end_job(job, Err(e.clone()));
            return Err(e);
        }
        answer["job"] = job.to_string().into();
        answer["state"] = "running".into();
        Ok(answer)
    }
}
