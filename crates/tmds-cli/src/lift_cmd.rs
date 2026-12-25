//! `tmds blocks lift`: one of the game's blocks, lifted, and driven over by the trial car (`docs/studio/block-editor.md`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tmds_core::blocks::lift::{Border, FIELDS, Ground, Join, Kind, Lifted, Ready, can_dip, forms};
use tmds_core::blocks::{
    Base, BlockFile, BlockName, Day, Lift, Look, MAX_RECIPE, OwnBlock, Part, Recipe, Shape, Thing,
};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Role;
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_models::lifted::look_file;
use tmds_sim::trial::{Course, Game, RUN_UPS, kmh};

use crate::blocks_cmd::{look, new_id, read, today};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(clap::Args)]
pub struct LiftArgs {
    /// What to do to which block, as JSON: the `recipe.json` of a block that was lifted before, or one of your own.
    #[arg(required_unless_present = "shape", conflicts_with_all = ["block", "shape", "height", "length", "turn"])]
    recipe: Option<PathBuf>,
    /// Your ROM.
    #[arg(long, value_name = "ROM")]
    game: PathBuf,
    /// Which of the game's blocks, like sta/0x02. `tmds pieces list` has them all.
    #[arg(long, requires = "shape")]
    block: Option<String>,
    /// A ready shape: hill, ramp, jump, waves, table, bank or dip.
    #[arg(long, requires = "block")]
    shape: Option<String>,
    /// How high in metres, or how deep for a dip. Without it as high as drives well: 1 m, for jump and bank 1.5, for waves 0.5.
    #[arg(long, value_name = "METRES")]
    height: Option<f64>,
    /// How long in metres, in steps of 8; for waves each one. Without it 32, and 16 for waves.
    #[arg(long, value_name = "METRES")]
    length: Option<u8>,
    /// Which way it goes, 0 to 3, in quarters. Without it the way in which the road goes through the block.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..4))]
    turn: Option<u8>,
    /// What the block is called.
    #[arg(long)]
    name: String,
    /// The new file. It must not be there yet.
    #[arg(short, long)]
    output: PathBuf,
    /// The day that is written into the file, like 2026-12-24. Default: today, in UTC.
    #[arg(long)]
    date: Option<String>,
}

/// The game, and one block of it.
struct On<'a> {
    game: Game<'a>,
    block: BlockName,
}

impl On<'_> {
    fn course(&self, is_raised: bool) -> Option<tmds_sim::trial::Place> {
        Course::find(self.game, self.block.environment, self.block.id, is_raised)
    }

    /// The heights somebody has at first there, as the recipe has them.
    fn at(&self) -> [bool; 2] {
        let env = self.block.environment;
        let piece = &self.game.tracks.catalog.env(env).pieces[&self.block.id];
        // A block that is always raised has its one form in the first place.
        let [first, second] = forms(env, piece);
        let first = first.filter(|f| f.is_on_the_ground);
        [first.is_some(), second.is_some() || first.is_none()]
    }
}

pub fn lift(args: &LiftArgs) -> Result<String> {
    let bytes = read(&args.game, "the ROM", usize::MAX - 1)?;
    let rom = Rom::open(&bytes)?;
    let vfs = Vfs::from_rom(&rom)?;
    let tracks = TrackLibrary::from_rom(&rom, &vfs)?;
    let cars = CarLibrary::from_vfs(&vfs)?;
    let game = Game {
        vfs: &vfs,
        tracks: &tracks,
        cars: &cars,
    };
    let (block, mut recipe) = match (&args.recipe, &args.block) {
        (Some(path), _) => {
            let recipe = Recipe::read(&read(path, "the recipe", MAX_RECIPE)?)?;
            let Base::Game(block) = recipe.base else {
                return Err(
                    "its base is not a block of the game: this version can't lift that yet".into(),
                );
            };
            (block, recipe)
        }
        (None, block) => {
            let block = block.as_deref().unwrap_or_default();
            let name = BlockName::parse(block)
                .ok_or_else(|| format!("{block:?} is not a block like sta/0x02"))?;
            (name, ready(args, &On { game, block: name })?)
        }
    };
    let files = |path: &str| match vfs.read_path(path) {
        Ok(b) => Ok(b.into_owned()),
        Err(e) => Err(e.to_string()),
    };
    let lifted = recipe.make(&tracks.catalog, &files)?;
    recipe.note(&lifted);

    let catalog = &tracks.catalog;
    let on = On { game, block };
    let read_file = |path: &str| files(path).ok();
    let models = tmds_models::open::Game {
        catalog,
        cars: &cars,
        colours: &tmds_models::race_colours(&read_file)?,
        read: &read_file,
    };
    // What is seen of it: so it is there in a copy of the game, too, and in any program that knows no recipe.
    let part = |is_raised: bool, shape: &Option<Shape>, recipe: &Recipe| -> Result<Part> {
        let look = match shape {
            None => None,
            Some(_) => {
                let turn = on.course(is_raised).or_else(|| on.course(!is_raised));
                let turn = turn.map_or(1, |p| p.turn);
                let made = look_file(block, is_raised, recipe, turn, &models);
                let made = made.map_err(|e| format!("its look can't be made: {e}"))?;
                Some(Look::new(&made))
            }
        };
        Ok(Part {
            shape: shape.clone(),
            look,
            ..Part::default()
        })
    };
    let ground = part(false, &lifted.ground, &recipe)?;
    let raised = part(true, &lifted.raised, &recipe)?;
    recipe.note_look(false, ground.look.as_ref());
    recipe.note_look(true, raised.look.as_ref());
    let own = OwnBlock {
        environment: block.environment,
        stands_for: block.id,
        ground,
        raised,
    };
    let piece = &catalog.env(block.environment).pieces[&block.id];
    let size = catalog.shape(piece).ok_or("it has no footprint")?.size;
    let mut file = BlockFile::new(own, new_id(), &args.name, size);
    file.changed = Some(match &args.date {
        Some(d) => Day::parse(d).ok_or_else(|| format!("{d:?} is not a date like 2026-12-24"))?,
        None => today()?,
    });
    file.made_from.add(Thing::Block(block), true, true);
    file.set_recipe(&recipe);
    file.fits(catalog)?;
    let bytes = file.write()?;

    // Before anything is written: a trial that fails leaves nothing behind.
    let words = trials(&on, &file.block)? + &told(&on, &recipe, &lifted);
    let text = look(&file, Some(&args.game))?.text;
    write(&args.output, &bytes)?;
    Ok(format!(
        "{text}\n{words}\nWritten:    {} ({} bytes)\n",
        args.output.display(),
        bytes.len()
    ))
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let done = tmds_files::write_new(path, bytes, &|| Ok(()));
    done.map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

/// A ready shape on a block.
fn ready(args: &LiftArgs, on: &On<'_>) -> Result<Recipe> {
    let name = args.shape.as_deref().unwrap_or_default();
    let kind = Kind::parse(name).filter(|k| *k != Kind::Flat);
    let kind = kind.ok_or_else(|| {
        let all = Kind::ALL.into_iter().filter(|k| *k != Kind::Flat);
        let all: Vec<&str> = all.map(Kind::name).collect();
        format!("no shape {name:?} here. There are {}", all.join(", "))
    })?;
    let catalog = &on.game.tracks.catalog;
    let env = on.block.environment;
    let piece = catalog.env(env).pieces.get(&on.block.id);
    let found = piece.and_then(|p| Some((p, catalog.shape(p)?)));
    let (piece, footprint) = found.ok_or_else(|| format!("there is no block {}", on.block))?;
    if kind == Kind::Dip && !can_dip(env, piece) {
        return Err(format!(
            "{} is the same on the ground and raised, and on the ground nothing can be below the road's level: no dip there",
            on.block
        )
        .into());
    }
    let turn = args.turn.or_else(|| {
        let mut heights = [false, true].into_iter().zip(on.at()).filter(|h| h.1);
        heights.find_map(|(is_raised, _)| Some(on.course(is_raised)?.turn))
    });
    let mut ready = kind.usual(turn.unwrap_or(1));
    if let Some(m) = args.height {
        let most = f64::from(kind.most()) / 100.0;
        if !(0.01..=most).contains(&m) {
            return Err(format!("a {name} can be up to {most} m").into());
        }
        ready.height = (m * 100.0).round() as i16;
    }
    let cells = [footprint.sx(), footprint.sz()];
    if let Some(m) = args.length {
        let most = cells[usize::from(ready.turn.is_multiple_of(2))] * 32;
        if m == 0 || m > most || !m.is_multiple_of(tmds_core::blocks::lift::LENGTH_STEP) {
            return Err(format!("it can be 8, 16 and so on up to {most} m long there").into());
        }
        ready.length = m;
    }
    debug_assert!(Ready::find(cells, &ready.heights(cells), ready.turn).is_some());
    Ok(Recipe::new(on.block, cells, ready.heights(cells)))
}

/// What the trial car makes of it.
fn trials(on: &On<'_>, own: &Arc<OwnBlock>) -> Result<String> {
    let mut t = String::from("The trial car, straight on and full throttle:\n");
    for (is_raised, _) in [false, true].into_iter().zip(on.at()).filter(|h| h.1) {
        let height = if is_raised { "raised" } else { "on the ground" };
        let has_one = on.at() != [true, true];
        if !has_one && own.part(is_raised).shape.is_none() {
            let _ = writeln!(
                t,
                "  {height}: nothing changes there, it stays the game's block"
            );
            continue;
        }
        let Some(place) = on.course(is_raised) else {
            let _ = writeln!(
                t,
                "  {height}: not tried. It does not steer, and no road goes straight through this block"
            );
            continue;
        };
        for run_up in RUN_UPS {
            let trial = Course::new(on.game, place, Some(own), run_up)?.drive();
            let _ = writeln!(
                t,
                "  {height}, {} km/h: {}",
                kmh(trial.speed_before),
                trial.verdict().words()
            );
        }
    }
    Ok(t)
}

/// What the person has to know besides. Nothing of it is refused.
fn told(on: &On<'_>, recipe: &Recipe, lifted: &Lifted) -> String {
    let mut t = String::new();
    let mut say = |s: &str| t += &format!("  - {s}\n");
    let m = |cm: i32| f64::from(cm) / 100.0;
    if lifted.told.is_too_high {
        say(&format!(
            "It reaches {} m. The game looks for the road only up to 3.5 m above the block's highest layer: up there the car may sink into it.",
            m(lifted.told.highest)
        ));
    }
    if lifted.told.lowest <= -400 {
        say(
            "It goes 4 m down or more: a car that drives below it can be pulled up through the road.",
        );
    }
    if lifted.told.is_in_its_pillar {
        say(&format!(
            "It goes down to {} m, into its own pillar: raised, the car hits that.",
            m(lifted.told.lowest)
        ));
    }
    let fields = recipe.grounds.iter().flat_map(|(_, all)| all);
    // The two ends of the road that the trial car takes.
    let mut heights = [false, true].into_iter().zip(on.at()).filter(|h| h.1);
    let place = heights.find_map(|(is_raised, _)| on.course(is_raised));
    if let (Some(place), Ok(lift)) = (place, Lift::new(recipe.cells, &recipe.heights)) {
        for (which, border) in [
            ("where the trial car comes in", Border::behind(place.turn)),
            ("where it leaves", Border::ahead(place.turn)),
        ] {
            let join = lift
                .border(border, 0)
                .map(|h| Join::of(&h, &[0; FIELDS + 1]));
            if let Some(join) = join.filter(|j| !j.meets() || j.layers != 0) {
                say(&format!("Its end {which} {join}."));
            }
        }
    }
    if recipe.holes.iter().any(|(_, all)| all.contains(&true)) {
        say("On the ground there are no holes: there the game has a floor.");
        let env = on.game.tracks.catalog.env(on.block.environment);
        if env.pieces[&on.block.id].combo_parts.is_some() {
            say("Raised it stands on pillars, and one can be under the hole.");
        }
        let has_place = |r: &Role| *r != Role::Finish;
        if env.roles_of(on.block.id).iter().any(has_place) {
            say(
                "A car is put down on this block, at the start or behind a checkpoint. If the hole is there, nobody can drive the track.",
            );
        }
    }
    let has = |g: Ground| fields.clone().any(|f| *f == Some(g));
    if has(Ground::EngineOff) {
        say(
            "Engine off: one wheel is enough, and the engine stays off until the next boost, or the next checkpoint that was not passed yet.",
        );
        let env = on.game.tracks.catalog.env(on.block.environment);
        let roles = env.roles_of(on.block.id);
        if roles
            .iter()
            .any(|r| matches!(r, Role::Start | Role::Multilap))
        {
            say("There is a start on this block: a car may never get away from it.");
        }
    }
    if fields.clone().any(Option::is_some) {
        say(
            "A field is painted at every height: under a bridge as well as on it, and with the kerb.",
        );
    }
    t
}
