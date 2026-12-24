//! `tmds models export`: something of the game as a 3D model for other programs (`docs/studio/models.md`).

use std::path::PathBuf;

use clap::ValueEnum;
use tmds_core::cars::CarLibrary;
use tmds_core::rom::Rom;
use tmds_core::tracks::TrackLibrary;
use tmds_core::vfs::Vfs;
use tmds_models::Light;
use tmds_models::wanted::{self, Wishes};

use crate::{Result, read_rom, saves_cmd};

#[derive(Clone, Copy, ValueEnum)]
pub enum Lit {
    /// The game's, in the colours: it looks as in the game everywhere.
    Game,
    /// That of the program that opens it, for a scene with lamps of its own.
    Program,
}

#[derive(clap::Args)]
pub struct ExportArgs {
    rom: PathBuf,
    what: String,
    /// The .glb file to write.
    output: PathBuf,
    /// Whose light it has.
    #[arg(long, value_enum, default_value = "game")]
    light: Lit,
    /// A block or a track: also what cars really drive on, in a scene of its own, which most programs don't show at first.
    #[arg(long)]
    collision: bool,
    /// Also the simpler models that the game shows from far away, in a scene of their own.
    #[arg(long)]
    distance: bool,
    /// A track: also its ground, its sky and what stands around it. They are far larger than the track.
    #[arg(long)]
    landscape: bool,
    /// A block as it is above the ground.
    #[arg(long)]
    raised: bool,
    /// Another time of day than the track's own: rise, day or set.
    #[arg(long)]
    time_of_day: Option<String>,
    /// Write over an existing file.
    #[arg(long)]
    force: bool,
}

pub fn export(a: &ExportArgs) -> Result<()> {
    let is_glb = a.output.extension();
    if !is_glb.is_some_and(|e| e.eq_ignore_ascii_case("glb")) {
        return Err("the file to write has to end in .glb".into());
    }
    if a.output.exists() && !a.force {
        let file = a.output.display();
        return Err(format!("{file} exists (use --force to write over it)").into());
    }
    let what = tmds_rpc::what(&a.what);
    let what = what.ok_or_else(|| format!("{}: name {}", a.what, wanted::EXAMPLES))?;
    let time = a.time_of_day.as_deref().map(saves_cmd::time_of_day);
    let wishes = Wishes {
        raised: a.raised,
        distance: a.distance,
        collision: a.collision,
        landscape: a.landscape,
        time_of_day: time.transpose()?,
    };
    let data = read_rom(&a.rom)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let library = TrackLibrary::from_rom(&rom, &vfs)?;
    let cars = CarLibrary::from_vfs(&vfs)?;
    let title = tmds_session::track_title;
    let made = wanted::make(&what, &wishes, &vfs, &library, &cars, title)?;
    // Never a file with something missing that nobody was told of.
    if let Some(problem) = made.problems.first() {
        return Err(problem.clone().into());
    }
    let light = match a.light {
        Lit::Game => Light::Game,
        Lit::Program => Light::Program,
    };
    let file = made.write(light, made.first_look())?;
    std::fs::write(&a.output, &file.bytes)
        .map_err(|e| format!("writing {}: {e}", a.output.display()))?;
    println!(
        "wrote {}: {} triangles, {} bytes, to {}",
        made.name,
        file.triangles,
        file.bytes.len(),
        a.output.display()
    );
    for l in &file.lost {
        println!("{l}");
    }
    Ok(())
}
