//! `tmds`: inspect and extract TrackMania DS (USA) data from your own ROM.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod lua_cmd;
mod model_check;
mod model_cmd;
mod model_export;
// W-data (M3).
mod hzc_cmd;
mod strings_cmd;
// W-pieces (M3).
mod pieces_cmd;
// W-core (M4).
mod tracks_cmd;
// C-core (M5).
mod cars_cmd;
// G-core (M6).
mod ghosts_cmd;
// M15.
mod drive_cmd;
// M23.
mod add_cmd;
mod block_looks;
// M24.
mod blocks_cmd;
mod gbx_cmd;
mod into_game_cmd;
// A-core (M7).
mod images_cmd;
mod lift_cmd;
mod sounds_cmd;
// S-core (M8).
mod saves_cmd;
// M18.
mod studio_cmd;
mod writing;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand};
use tmds_core::lua;
use tmds_core::rom::{Rom, SUPPORTED_SHA1_HEX};
use tmds_core::tracks::TimeOfDay;
use tmds_core::vfs::{NodeKind, Vfs};

use writing::Writer;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(
    name = "tmds",
    version = tmds_core::version(),
    about = "Inspect and extract TrackMania DS (USA) data from your own ROM"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The ROM image: header and NitroFS.
    Rom {
        #[command(subcommand)]
        command: RomCommand,
    },
    /// The game's file system inside the ROM (vfs.zip with its vfs.bin/vfs.dat index).
    Vfs {
        #[command(subcommand)]
        command: VfsCommand,
    },
    /// Compiled Lua chunks in the VFS (`Scenes/**/*.dcsc`, `Scripts/**/*.luac`).
    Lua {
        #[command(subcommand)]
        command: LuaCommand,
    },
    /// 3D models in the VFS (`graphics/**/*.nsbmd`), and models, blocks, cars and tracks as files for Blender.
    #[command(visible_alias = "models")]
    Model {
        #[command(subcommand)]
        command: ModelCommand,
    },
    /// Collision meshes in the VFS (`graphics/tracks/**/*.hzc`).
    Hzc {
        #[command(subcommand)]
        command: HzcCommand,
    },
    /// The game's texts (`strings/Main/tokens.dat` and the `.str` files).
    Strings {
        #[command(subcommand)]
        command: StringsCommand,
    },
    /// Track pieces (blocks): catalog, footprint shapes and roles (read from overlay 2's code), models, shop.
    Pieces {
        #[command(subcommand)]
        command: PiecesCommand,
    },
    /// Built-in tracks: the 135 scenes and 3 editor prebuilds, placed as the game places them.
    Tracks {
        #[command(subcommand)]
        command: TracksCommand,
    },
    /// Cars and skins: models, prices, vehicle parameters, assembly, figures.
    Cars {
        #[command(subcommand)]
        command: CarsCommand,
    },
    /// Ghosts: the recorded bronze, silver and gold drives of the 90 races, and new ones made of buttons.
    Ghosts {
        #[command(subcommand)]
        command: GhostsCommand,
    },
    /// Blocks of your own: files that stand for one of the game's blocks, with another shape to drive on, another look, or both.
    Blocks {
        #[command(subcommand)]
        command: BlocksCommand,
    },
    /// Tracks of TrackMania Nations Forever that you have (`.Challenge.Gbx`): how much of them there is on the DS, and a track for the builder out of one. They are only read.
    Gbx {
        #[command(subcommand)]
        command: GbxCommand,
    },
    /// 2D pictures: menu backgrounds, sprites, block icons, fonts, the Download Play icon.
    Images {
        #[command(subcommand)]
        command: ImagesCommand,
    },
    /// Sound effects: the recordings in `audio/sound_data.sdat`.
    Sounds {
        #[command(subcommand)]
        command: SoundsCommand,
    },
    /// One command of the studio: its name, and its parameters as `name=value`. `tmds commands` lists them.
    ///
    /// Each time it is a new, empty studio. For a question about a track: `tmds call ghosts.list --game GAME --track sta/easy/0`. What needs more than one step is a
    /// script for `tmds run`.
    ///
    /// Exit codes: 0 it worked, 1 the system said no, 2 wrong parameters, 3 not found, 4 not now, 5 the ghost has no buttons, 6 a refused or too large file,
    /// 7 conflict or the file exists, 8 not allowed, 9 not available here, 10 called off, 11 busy, 12 a mistake of the toolkit.
    Call(studio_cmd::CallArgs),
    /// Several commands of the studio, one after the other, out of a file. It stops at the first error.
    Run(studio_cmd::RunArgs),
    /// What commands the studio has, and all about one of them.
    Commands(studio_cmd::CommandsArgs),
    /// The studio for a program: JSON-RPC 2.0 on standard input and output, one message on each line, until the input ends.
    ///
    /// It has no access to any file but those in folders that are allowed here, and none to the network.
    Rpc(studio_cmd::StudioArgs),
    /// The studio for an AI assistant: a server of the Model Context Protocol on standard input and output, for a client that starts it.
    ///
    /// The assistant gets at no file but those in folders that are allowed here. It can read names of ghosts, which strangers may have written, if it asks for them.
    Mcp(studio_cmd::McpArgs),
    /// Custom tracks: what a save file holds, one of its tracks placed on the grid, and copies of a save with a track put in
    /// or taken out. No file that is there is ever changed, and nothing leaves this computer.
    Saves {
        #[command(subcommand)]
        command: SavesCommand,
    },
}

#[derive(Subcommand)]
enum GbxCommand {
    /// Count how many blocks of a track have a partner among the DS's Stadium blocks, which have none, whether it has room, and how far its road goes.
    /// Nothing is converted or written.
    ///
    /// Several files or a folder give a sum at the end. Blocks are compared by name only.
    ///
    /// The exit code is 0 if all files could be read, whatever is said about them, and 1 if one could not.
    Check(gbx_cmd::CheckArgs),
    /// Make a track for the builder out of one, with the blocks that the DS has too. FILE stays as it is.
    ///
    /// `tmds gbx open Hills.Challenge.Gbx --game GAME -o Hills.tmdstrack`. Add that file to the app: the track opens in the builder, with a mark at each place where a block is missing.
    /// Without -o it only says what would come. A track that is too large comes in parts; the first is what can be driven from the start.
    ///
    /// Nothing is put into the gaps by itself: --close names a kind of missing block, and the nearest one goes there. The track is its author's work: keep it for yourself.
    Open(gbx_cmd::OpenArgs),
}

#[derive(Subcommand)]
enum BlocksCommand {
    /// Say what is in a block and what may be wrong with it: whether something of the game is in it, how it is driven on, holes, ground that can only be hit from below,
    /// triangles outside of its cells, and which of the game's tracks have the block it stands for.
    ///
    /// The exit code is 0 for every file that is a block, whatever is said about it.
    Check(blocks_cmd::CheckArgs),
    /// Make a block of corners, triangles and surfaces, for programs that make shapes. The grid that the game needs is made for you.
    ///
    /// SHAPES is a file like `{"stands_for": "sta/0x02", "name": "Small hill", "unit": "m", "ground": {"corners": [[-16, 0, -16], [-16, 0, 16], [16, 1, 0]], "triangles": [[0, 1, 2, "grass"]]}}`,
    /// with `ground`, `raised` or both. x goes to the left, y up and z ahead. 0 is the middle of the block's first cell; if it has more, they lie to the right (less x) and ahead (more z). A triangle is hit from the side on which its corners run
    /// anticlockwise. Surfaces are tarmac, grass, gravel, sand, rumble, dirt, wood, speedboost, speedtrap, loopdeloop, halfloop, stone, or their numbers 0 to 11, or null for none.
    /// With `"unit": "raw"` corners are whole numbers of 1/4096 m. Also possible: `author`, and `licence`: CC0-1.0, CC-BY-4.0, CC-BY-SA-4.0, CC-BY-NC-4.0 or ask.
    ///
    /// Afterwards it says the same as `blocks check`.
    Make(Box<blocks_cmd::MakeArgs>),
    /// Lift one of the game's blocks: a hill, a ramp or a jump in the road. The trial car drives over it at three speeds and says what became of it.
    ///
    /// `tmds blocks lift --game GAME --block sta/0x02 --shape hill --name "Small hill" -o hill.tmdsblock`. What was done stands in the file as `recipe.json`: the height of a point every
    /// 4 m in centimetres, and the ground of each field. Change it as you like and give it back instead of --block and --shape.
    ///
    /// Its look is written into the file as well, near and in the distance, so it is seen in a copy of the game. The game's shapes and pictures are in that: the file is for your own
    /// computer, not for giving away.
    Lift(Box<lift_cmd::LiftArgs>),
    /// Make a copy of your game with blocks of your own in it, for an emulator. Your ROM stays as it is; the copy is a new file. It is read again and compared before this says that it worked.
    ///
    /// First it says which block takes the place of which, which of the game's tracks change, and whether there is room. Without --output and --patch that is all it does. What a block
    /// looks like comes along if its file has a look; else the game's block is seen there.
    IntoGame(into_game_cmd::IntoGameArgs),
    /// Make a copy of your game with blocks of your own beside the game's. Not offered yet (docs/studio/own-blocks.md 7.8): its words and its name may change.
    #[command(hide = true)]
    AddToGame(add_cmd::AddToGameArgs),
}

#[derive(Subcommand)]
enum SavesCommand {
    /// List the custom tracks of a save file: slot (0 to 59), names, type, environment, blocks, the author's result, and
    /// what is wrong with a slot. Reads raw saves (.sav) and DeSmuME's (.dsv). Needs no ROM.
    #[command(visible_alias = "list")]
    Show {
        save: PathBuf,
        /// Print JSON instead of a table, without the names of tracks and authors. Times are in the keys ending in
        /// `_raw`: fx32 raw seconds (an integer, value × 4096).
        #[arg(long)]
        json: bool,
        /// Put the names of tracks and authors into the JSON. They can be personal.
        #[arg(long, requires = "json")]
        names: bool,
    },
    /// Show the track of one slot: header, medal goals, what it lacks for a race to the end, and every piece with its world
    /// position and model.
    Track {
        rom: PathBuf,
        save: PathBuf,
        /// The slot's number in `saves show`.
        #[arg(value_parser = clap::value_parser!(u8).range(0..60))]
        slot: u8,
        #[command(flatten)]
        options: CustomOptions,
    },
    /// Show a track from a file that holds nothing but the packed track, as a tool may have cut it out of a save. Such
    /// files cannot be recognised: only use this when you know that it is one.
    Packed {
        rom: PathBuf,
        file: PathBuf,
        #[command(flatten)]
        options: CustomOptions,
    },
    /// Make a copy of a save with one more track in it, for the real game. SAVE stays as it is; the copy is a new file, all
    /// else in it the same. It is read again and compared before this says that it worked.
    ///
    /// CLOSE THE GAME FIRST, then make the copy: a running emulator can have a newer save than the file. Keep your old save.
    /// Tried with saves of the American version, in melonDS and DeSmuME; nobody has tried a European save yet.
    AddTrack(saves_cmd::AddTrack),
    /// Make a copy of a save without the track of one slot. SAVE stays as it is; the copy is a new file. As when the game
    /// deletes a track, its bytes stay in the file until another one is saved there.
    ///
    /// CLOSE THE GAME FIRST, then make the copy: a running emulator can have a newer save than the file. Keep your old save.
    RemoveTrack {
        save: PathBuf,
        /// The slot's number in `saves show`.
        #[arg(value_parser = clap::value_parser!(u8).range(0..60))]
        slot: u8,
        /// The new file. It must not be there yet.
        #[arg(long)]
        out: PathBuf,
    },
}

#[derive(clap::Args)]
struct CustomOptions {
    /// Print JSON instead of text, without the names of track and author. Keys ending in `_raw` are fx32 raw (integers,
    /// value × 4096): positions in world units, times in seconds.
    #[arg(long)]
    json: bool,
    /// Put the names of track and author into the JSON. They can be personal.
    #[arg(long, requires = "json")]
    names: bool,
    /// Another time of day than the track's own: rise, day or set.
    #[arg(long)]
    time_of_day: Option<String>,
}

#[derive(Subcommand)]
enum ImagesCommand {
    /// List the 161 pictures by group: name, title, size, how sure it is that tiles, arrangement and colours belong
    /// together, and whether the game uses it.
    List {
        rom: PathBuf,
        /// Print JSON instead of a table: also every file with the reason for each match, all palettes the game shows
        /// it in, and the menus with this background. Sizes are in pixels (`_px`).
        #[arg(long)]
        json: bool,
    },
    /// Write pictures to OUTDIR as PNG, with transparent pixels where the DS shows what is behind. A file of sprites
    /// becomes one sheet with all its cells.
    Export {
        rom: PathBuf,
        outdir: PathBuf,
        /// Names from `images list`, in any case (`FE/Cell/AB`). Default: all.
        names: Vec<String>,
        /// Use this palette instead of the best known one, e.g. `HUD/Cell/HUD_UI_palette`, or `grey`.
        #[arg(long)]
        palette: Option<String>,
        /// One file per cell instead of a sheet. Cells with nothing to see are left out.
        #[arg(long)]
        cells: bool,
        /// Write into OUTDIR even if it is not empty (existing files are overwritten).
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum SoundsCommand {
    /// List the 47 effects: id, title, length, rate, loop, and what the game does with each. Then the four pieces of music:
    /// how long each is, where it goes back to, and when the game plays it.
    List {
        rom: PathBuf,
        /// Print JSON instead of a table. Units are in the keys: `_s` seconds, `_hz` samples per second, `_samples`, `_bpm`.
        #[arg(long)]
        json: bool,
    },
    /// Write effects to OUTDIR as WAV, 16-bit, and music by its ids or with `--music`. An effect is the recording as stored,
    /// at its own rate (rounded to whole Hz); a loop is noted in the file, where samplers find it. Music is played from the
    /// game's notes: the whole piece, then it goes back once, as in the game, and fades out over 10 seconds (about 17 MB each).
    Export {
        rom: PathBuf,
        outdir: PathBuf,
        /// Ids from `sounds list`, in any case (`horn_00/horn`, `stadiummusic`). Default: all 47 effects, without the music.
        ids: Vec<String>,
        /// The four pieces of music. Without ids only those.
        #[arg(long)]
        music: bool,
        /// Write into OUTDIR even if it is not empty (existing files are overwritten).
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum GhostsCommand {
    /// List the 270 medal ghosts: time, laps, checkpoints, records (one per frame), top speed, and what is wrong with
    /// the few odd ones.
    List {
        rom: PathBuf,
        /// Print JSON instead of a table. Units are in the keys: `_raw` is fx32 raw (an integer, value x 4096; times in
        /// seconds), `_s`, `_u` and `_kmh` plain numbers, `_ticks` steps of the race clock (0x44 raw seconds).
        #[arg(long)]
        json: bool,
    },
    /// Show one ghost: header, where the recording ends and why, path, and its splits against the other two medals.
    /// TRACK is e.g. `sta/practice/0`, MEDAL is bronze, silver or gold.
    Show {
        rom: PathBuf,
        track: String,
        medal: String,
        /// Print JSON instead of text, with the units of `ghosts list --json`.
        #[arg(long)]
        json: bool,
        /// Print the driven path as CSV instead, one line per record: race time (s), position and distance (u, 1 u =
        /// 1 m), the speedometer's km/h, the car's axes, steering (-1..1, positive = left) and lean (radians).
        /// A warning on stderr says when the recording stops before the finish.
        #[arg(long, conflicts_with = "json")]
        path: bool,
    },
    /// Drive a list of buttons exactly as the game would, and write the ghost: a normal ghost of the game that also holds the buttons.
    ///
    /// BUTTONS is a text file such as `a:220 a+left:5 -:8 b+right:12`: buttons, a colon, and for how many updates they are held (59.83 a
    /// second). The buttons are a (accelerate), b (brake), left, right, up, down, r (horn), x (back to the checkpoint), y (back to the
    /// start), and - for none. The list begins with the countdown, 181 updates; --from-go leaves that out. `#` begins a remark. One remark
    /// has a meaning: `# begins at update 19` does the same as --from 19.
    ///
    /// TRACK is any track of `tracks list`, e.g. `sta/practice/0`, `pla/easy/1`, `puz/hard/2`. With --save it is the number of a slot in that
    /// save (0 to 59, see `saves show`), with --packed the path of a file that holds nothing but a packed track.
    Drive {
        rom: PathBuf,
        track: String,
        buttons: PathBuf,
        /// The ghost file to write.
        #[arg(short, long)]
        output: PathBuf,
        /// The list begins with the "go". The countdown is added in front, with nothing pressed.
        #[arg(long)]
        from_go: bool,
        /// The list begins at this update of the countdown (0 to 181). Nothing is pressed before.
        #[arg(long, conflicts_with = "from_go", value_name = "UPDATE")]
        from: Option<usize>,
        /// TRACK is a slot of this save file. It is only read.
        #[arg(long, conflicts_with = "packed")]
        save: Option<PathBuf>,
        /// TRACK is a file with a packed track.
        #[arg(long)]
        packed: bool,
        /// Put the layout of your own track into the file, so that others can watch and check the ghost. Everybody who gets the file gets the
        /// track then; its name and yours are not in it. And whoever gets several of your ghosts can see which of them belong to one track (that is so without this, too).
        #[arg(long)]
        include_track: bool,
        /// Write over an existing file. Never over a game, a save, or a file that this command reads.
        #[arg(long)]
        force: bool,
        /// A skin for the car (folder 0..15), kept in the file.
        #[arg(long, value_parser = clap::value_parser!(u8).range(0..16))]
        skin: Option<u8>,
        /// The driver's name, kept in the file. Everybody who gets the file can read it.
        #[arg(long)]
        driver: Option<String>,
        /// The day of the drive in UTC, like 2026-12-23. Without this the file has none.
        #[arg(long)]
        date: Option<String>,
        /// Which balloons a Rally or Stadium track has (0..2), as in `tracks show`. The game picks one at random.
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..3))]
        balloon: u8,
        /// Drive with this block of your own, a `.tmdsblock`, in place of the game's block it stands for, everywhere on the track. For several give this several times.
        #[arg(long, value_name = "FILE")]
        block: Vec<PathBuf>,
        /// Print JSON instead of text, with the units of `ghosts list --json`.
        #[arg(long)]
        json: bool,
    },
    /// Look into a ghost file, and drive its buttons again: do they give exactly the recorded drive, and if not, from where on? Medal ghosts and
    /// ghosts of other programs have no buttons.
    ///
    /// The exit code is 0 when the drive is the same, 1 when it differs or the file is damaged, and 3 when it could not be checked: no buttons, no
    /// track, or made by a newer toolkit.
    Check {
        rom: PathBuf,
        file: PathBuf,
        /// Print JSON instead of text. `check` is always there: same, differs, damaged or not_checked, with a `reason` and a `message`.
        #[arg(long)]
        json: bool,
        /// Show the driver's name, in the text or the JSON. It can be personal.
        #[arg(long)]
        names: bool,
        /// Look for the ghost's track in this save file, too. It is only read.
        #[arg(long)]
        save: Option<PathBuf>,
        /// Look at this packed track, too.
        #[arg(long)]
        packed: Option<PathBuf>,
        /// If it was driven on blocks of your own: look for them in this `.tmdsblock`. For several give this several times.
        #[arg(long, value_name = "FILE")]
        block: Vec<PathBuf>,
    },
}
#[derive(Subcommand)]
enum CarsCommand {
    /// List the three cars and their 16 skins: folder, the number the game shows, price, lock bit and the game's
    /// (placeholder) name in LANG. Top speeds are the game's own numbers; its HUD shows 0.7 % less.
    List {
        rom: PathBuf,
        /// Print JSON instead of a table. `top_speed_raw` is fx32 raw u/s (an integer, value × 4096; 1 u = 1 m),
        /// `top_speed_kmh` a decimal.
        #[arg(long)]
        json: bool,
        /// Language of the game's names (gb, us, fr, it, de, es).
        #[arg(long, default_value = "us")]
        lang: String,
    },
    /// Show one car: figures with their assumptions, the pose at rest with every part's matrix, the models of each
    /// look in draw order, the skin screens' cameras, and all 60 parameters with units and meanings. ENV is sta, des
    /// or ral.
    Show {
        rom: PathBuf,
        env: String,
        /// Skin folder, 0..15 (the game shows it as 1..16). Default: every skin, with the models of skin 0.
        #[arg(value_parser = clap::value_parser!(u8).range(0..16))]
        skin: Option<u8>,
        /// Print JSON instead of text. Keys ending in `_kmh`, `_s` and `_u_per_s2` are decimals. Every other physical
        /// number is fx32 raw (an integer, value × 4096), in the units the text output names; in the figures and gears
        /// such keys end in `_raw`. A speed that is not reached has the time `null`.
        #[arg(long)]
        json: bool,
        /// Language of the game's names (gb, us, fr, it, de, es).
        #[arg(long, default_value = "us")]
        lang: String,
    },
}

#[derive(Subcommand)]
enum TracksCommand {
    /// List every source: name, kind, environment, time of day, laps, pieces, checkpoints, author time and the
    /// display name in LANG.
    List {
        rom: PathBuf,
        /// Print JSON instead of a table.
        #[arg(long)]
        json: bool,
        /// Language of the display names (gb, us, fr, it, de, es).
        #[arg(long, default_value = "us")]
        lang: String,
    },
    /// Show one track: header, medals, start (point, direction, drop, camera), triggers, scene preset and every
    /// piece with its world position, model, dup index, roles and pillars. NAME is e.g. `sta/practice/0`,
    /// `pla/easy/1`, `puz/hard/2`, `tracks/prebuild0`.
    Show {
        rom: PathBuf,
        name: String,
        /// Print JSON (every number raw: fx32 as integers) instead of text.
        #[arg(long)]
        json: bool,
        /// Balloon/zeppelin variant (0..2) for raised balloon pieces.
        #[arg(long, default_value_t = 0)]
        balloon: u8,
        /// Language of the display name (gb, us, fr, it, de, es).
        #[arg(long, default_value = "us")]
        lang: String,
    },
}

#[derive(Subcommand)]
enum PiecesCommand {
    /// List the pieces of each environment in catalog order: id, shape, costs, roles, shop price and lock bit,
    /// TP_ name, model names.
    List {
        rom: PathBuf,
        /// Only this environment (sta, des or ral).
        #[arg(long)]
        env: Option<String>,
    },
    /// Show one piece: shape grid as ASCII, roles, folders, model and collision files, markers, trigger, shop.
    /// ENV is sta, des or ral; ID is decimal or 0x hex.
    Show {
        rom: PathBuf,
        env: String,
        id: String,
        /// Rotation (0..3) for the grid, model offset and trigger.
        #[arg(long, default_value_t = 0)]
        rotation: u8,
    },
}

#[derive(Subcommand)]
enum HzcCommand {
    /// Show a collision mesh: counts, bounds, grid, per-triangle surfaces (the car's SurfaceType), materials with
    /// their parsed properties, and the byte layout (every byte accounted for). PATH is a VFS path
    /// (`graphics/tracks/sta/startline.hzc`) or a collision name as the game asks for it (`Tracks/sta/startline`,
    /// `Tracks/sta/startline3_dup`).
    Info { rom: PathBuf, path: String },
}

#[derive(Subcommand)]
enum StringsCommand {
    /// Print the text of NAME in LANG (gb, us, fr, it, de, es), looked up as the game does (letters in any case).
    /// Texts are Latin-1 in the ROM and printed as UTF-8.
    Get {
        rom: PathBuf,
        lang: String,
        name: String,
    },
    /// List every text: number, part, name and text in LANG (control characters escaped).
    List {
        rom: PathBuf,
        lang: String,
        /// Only this part: common, frontend or backend.
        #[arg(long)]
        part: Option<String>,
    },
}

#[derive(Subcommand)]
enum ModelCommand {
    /// Show a model: blocks, nodes, SBC, materials with the textures the game binds, shapes, draw order,
    /// textures and palettes. PATH is a VFS path (`graphics/tracks/sta/startline.nsbmd`) or a model name
    /// (`Tracks/sta/startline`). Textures of models without TEX0 are resolved in the game's load context
    /// for that model (the environment's texture batch, the car's lod1 and wheels, ...).
    Info { rom: PathBuf, path: String },
    /// Write a model's textures to OUTDIR as PNG (RGBA8): its own TEX0 textures with their palettes, or, for a
    /// model without TEX0, the textures its materials resolve to.
    Textures {
        rom: PathBuf,
        path: String,
        outdir: PathBuf,
        /// Write into OUTDIR even if it is not empty (existing files are overwritten).
        #[arg(long)]
        force: bool,
    },
    /// Save a model, a block, a car or a whole track as a .glb file (glTF 2.0) for Blender and other 3D programs.
    ///
    /// WHAT is a block like `sta/0x07`, a car like `desert/3` or `desert/3/shop` (skins 1 to 16; race, others, shop, choose), a track like
    /// `sta/easy/0` or "Stadium B1", or a model like `graphics/tracks/sta/road.nsbmd`. One unit is a metre, up is Y.
    ///
    /// The models belong to the makers of the game.
    Export(model_export::ExportArgs),
    /// Say what a .glb file is, what of it is different here, and how much of a DS it would take. It can be one of ours, one that Blender has saved again, or
    /// anybody's. Nothing is kept, and no ROM is needed.
    Check {
        /// The .glb file.
        file: PathBuf,
    },
}

#[derive(Subcommand)]
enum LuaCommand {
    /// Disassemble a chunk: one instruction per line, constants inlined.
    Dis { rom: PathBuf, path: String },
    /// Evaluate a chunk and print the globals it sets, tables in the game's `lua_next` order.
    ///
    /// Text output: an indented tree; a table shared by several places is expanded at its first place and
    /// shown as `tN (shared)` elsewhere. Numbers are fx32 shown as decimal with the raw value.
    ///
    /// JSON output (`--json`), one object:
    /// `{"globals": [{"name": S, "value": V}, ...], "tables": [{"id": N, "array_size": N, "node_count": N,
    /// "entries": [{"key": V, "value": V}, ...]}, ...]}`. Globals are sorted by name bytes; tables are numbered
    /// 1, 2, ... in order of first reach (globals in order, depth first, key before value) and listed in that
    /// order, entries in `lua_next` order. A value V is `null` (nil), `true`/`false`, a number
    /// `{"raw": <i32>, "fx": "<exact decimal of raw/4096>"}`, a string (the bytes decoded as Latin-1, so each
    /// byte is the code point of the same value), or a table reference `{"table": N}`.
    Eval {
        rom: PathBuf,
        path: String,
        /// Print JSON instead of a tree.
        #[arg(long, conflicts_with = "canonical")]
        json: bool,
        /// Print the canonical dump (the text the oracle compares; see docs/oracle.md).
        #[arg(long)]
        canonical: bool,
    },
}

#[derive(Subcommand)]
enum RomCommand {
    /// Identify the ROM and show its header, file tables and overlays.
    Info { rom: PathBuf },
    /// List the NitroFS files and overlay files.
    Ls { rom: PathBuf },
}

#[derive(Subcommand)]
enum VfsCommand {
    /// List a VFS directory (default: the root).
    Ls { rom: PathBuf, dir: Option<String> },
    /// Write a VFS file to stdout. Paths are matched as the game does (case-insensitive, `/` or `\`).
    Cat { rom: PathBuf, path: String },
    /// Extract every VFS file into OUTDIR, using the zip's own (mixed-case) names.
    Extract {
        rom: PathBuf,
        outdir: PathBuf,
        /// Write into OUTDIR even if it is not empty (existing files are overwritten).
        #[arg(long)]
        force: bool,
    },
}

fn main() -> ExitCode {
    let args = studio_cmd::with_joined_number(std::env::args_os());
    let cli = Cli::try_parse_from(args).unwrap_or_else(|e| {
        // Help and version go their usual way.
        let mistake =
            e.use_stderr() && e.kind() != ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand;
        if mistake && std::env::args_os().nth(1).is_some_and(|a| a == "saves") {
            eprintln!("{}", saves_cmd::usage_error(&e));
            std::process::exit(e.exit_code());
        }
        // The same for the other commands that take a save: clap would repeat its path.
        if mistake && std::env::args_os().any(|a| a.to_string_lossy().starts_with("--save")) {
            eprintln!("error: the command line cannot be read. For its options, try 'tmds ghosts drive --help'");
            std::process::exit(e.exit_code());
        }
        e.exit()
    });
    let result = match cli.command {
        Command::Call(a) => return studio_cmd::call(&a),
        Command::Gbx {
            command: GbxCommand::Check(a),
        } => return gbx_cmd::check(&a),
        Command::Gbx {
            command: GbxCommand::Open(a),
        } => return gbx_cmd::open(&a),
        Command::Run(a) => return studio_cmd::run(&a),
        Command::Commands(a) => return studio_cmd::commands(&a),
        Command::Rpc(a) => return studio_cmd::rpc(&a),
        Command::Mcp(a) => return studio_cmd::mcp(&a),
        Command::Rom {
            command: RomCommand::Info { rom },
        } => rom_info(&rom),
        Command::Rom {
            command: RomCommand::Ls { rom },
        } => rom_ls(&rom),
        Command::Vfs {
            command: VfsCommand::Ls { rom, dir },
        } => vfs_ls(&rom, dir.as_deref().unwrap_or("")),
        Command::Vfs {
            command: VfsCommand::Cat { rom, path },
        } => vfs_cat(&rom, &path),
        Command::Vfs {
            command: VfsCommand::Extract { rom, outdir, force },
        } => vfs_extract(&rom, &outdir, force),
        Command::Lua {
            command: LuaCommand::Dis { rom, path },
        } => lua_dis(&rom, &path),
        Command::Lua {
            command:
                LuaCommand::Eval {
                    rom,
                    path,
                    json,
                    canonical,
                },
        } => lua_eval(&rom, &path, json, canonical),
        Command::Model {
            command: ModelCommand::Info { rom, path },
        } => model_info(&rom, &path),
        Command::Model {
            command:
                ModelCommand::Textures {
                    rom,
                    path,
                    outdir,
                    force,
                },
        } => model_textures(&rom, &path, &outdir, force),
        Command::Model {
            command: ModelCommand::Export(a),
        } => model_export::export(&a),
        Command::Model {
            command: ModelCommand::Check { file },
        } => model_check::check(&file),
        Command::Hzc {
            command: HzcCommand::Info { rom, path },
        } => hzc_info(&rom, &path),
        Command::Strings {
            command: StringsCommand::Get { rom, lang, name },
        } => strings_get(&rom, &lang, &name),
        Command::Strings {
            command: StringsCommand::List { rom, lang, part },
        } => strings_list(&rom, &lang, part.as_deref()),
        Command::Pieces {
            command: PiecesCommand::List { rom, env },
        } => pieces_list(&rom, env.as_deref()),
        Command::Pieces {
            command:
                PiecesCommand::Show {
                    rom,
                    env,
                    id,
                    rotation,
                },
        } => pieces_show(&rom, &env, &id, rotation),
        Command::Tracks {
            command: TracksCommand::List { rom, json, lang },
        } => tracks_list(&rom, json, &lang),
        Command::Tracks {
            command:
                TracksCommand::Show {
                    rom,
                    name,
                    json,
                    balloon,
                    lang,
                },
        } => tracks_show(&rom, &name, json, balloon, &lang),
        Command::Cars {
            command: CarsCommand::List { rom, json, lang },
        } => cars(&rom, None, json, &lang),
        Command::Cars {
            command:
                CarsCommand::Show {
                    rom,
                    env,
                    skin,
                    json,
                    lang,
                },
        } => cars(&rom, Some((&env, skin)), json, &lang),
        Command::Ghosts {
            command: GhostsCommand::List { rom, json },
        } => ghosts_list(&rom, json),
        Command::Ghosts {
            command:
                GhostsCommand::Show {
                    rom,
                    track,
                    medal,
                    json,
                    path,
                },
        } => ghosts_show(&rom, &track, &medal, json, path),
        Command::Ghosts {
            command:
                GhostsCommand::Drive {
                    rom,
                    track,
                    buttons,
                    output,
                    from_go,
                    from,
                    save,
                    packed,
                    include_track,
                    force,
                    skin,
                    driver,
                    date,
                    balloon,
                    block,
                    json,
                },
        } => date
            .map(|d| drive_cmd::parse_date(&d))
            .transpose()
            .and_then(|date_utc| {
                // Files that are read, so nothing is written over them.
                let read_too = block.clone();
                let options = drive_cmd::DriveOptions {
                    balloon,
                    about: tmds_sim::ghost::About {
                        skin,
                        driver,
                        date_utc,
                        with_track: include_track,
                    },
                    from: from.or(from_go.then_some(tmds_sim::driver::COUNTDOWN)),
                    blocks: block,
                };
                let mut inputs = vec![&*rom, &*buttons];
                inputs.extend(save.as_deref());
                inputs.extend(packed.then_some(Path::new(&track)));
                inputs.extend(read_too.iter().map(Path::new));
                let to = Writer::new(inputs);
                to.look_first(&output, force)?;
                let which = track_to_drive(&track, save.as_deref(), packed)?;
                ghosts_drive(&rom, &which, &buttons, (&to, &output), json, options)
            }),
        Command::Ghosts {
            command:
                GhostsCommand::Check {
                    rom,
                    file,
                    json,
                    names,
                    save,
                    packed,
                    block,
                },
        } => match ghosts_check(
            &rom,
            &file,
            (json, names),
            save.as_deref(),
            packed.as_deref(),
            &block,
        ) {
            Ok(outcome) => return ExitCode::from(outcome.exit_code()),
            Err(e) => Err(e),
        },
        Command::Blocks {
            command: BlocksCommand::Check(args),
        } => blocks_cmd::check(&args).and_then(|text| write_stdout(text.as_bytes())),
        Command::Blocks {
            command: BlocksCommand::Make(args),
        } => blocks_cmd::make(&args).and_then(|text| write_stdout(text.as_bytes())),
        Command::Blocks {
            command: BlocksCommand::Lift(args),
        } => lift_cmd::lift(&args).and_then(|text| write_stdout(text.as_bytes())),
        Command::Blocks {
            command: BlocksCommand::IntoGame(args),
        } => into_game_cmd::into_game(&args).and_then(|text| write_stdout(text.as_bytes())),
        Command::Blocks {
            command: BlocksCommand::AddToGame(args),
        } => add_cmd::add_to_game(&args).and_then(|text| write_stdout(text.as_bytes())),
        Command::Images {
            command: ImagesCommand::List { rom, json },
        } => images_list(&rom, json),
        Command::Images {
            command:
                ImagesCommand::Export {
                    rom,
                    outdir,
                    names,
                    palette,
                    cells,
                    force,
                },
        } => images_export(&rom, &outdir, &names, palette.as_deref(), cells, force),
        Command::Sounds {
            command: SoundsCommand::List { rom, json },
        } => sounds_list(&rom, json),
        Command::Sounds {
            command:
                SoundsCommand::Export {
                    rom,
                    outdir,
                    ids,
                    music,
                    force,
                },
        } => sounds_export(&rom, &outdir, (&ids, music), force),
        Command::Saves {
            command: SavesCommand::Show { save, json, names },
        } => saves_show(&save, json, names),
        Command::Saves {
            command:
                SavesCommand::Track {
                    rom,
                    save,
                    slot,
                    options,
                },
        } => custom_track(&options, |time| {
            saves_cmd::load_slot(&rom, &save, slot, time)
        }),
        Command::Saves {
            command: SavesCommand::Packed { rom, file, options },
        } => custom_track(&options, |time| saves_cmd::load_packed(&rom, &file, time)),
        Command::Saves {
            command: SavesCommand::AddTrack(args),
        } => saves_cmd::add_track(&args).and_then(|text| write_stdout(text.as_bytes())),
        Command::Saves {
            command: SavesCommand::RemoveTrack { save, slot, out },
        } => saves_cmd::remove_track(&save, slot, &out)
            .and_then(|text| write_stdout(text.as_bytes())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn pieces_list(rom_path: &Path, env: Option<&str>) -> Result<()> {
    let envs = match env {
        Some(e) => vec![pieces_cmd::environment(e)?],
        None => tmds_core::pieces::Environment::ALL.to_vec(),
    };
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let catalog = tmds_core::pieces::Catalog::from_rom(&rom, &vfs)?;
    write_stdout(pieces_cmd::list_text(&catalog, &envs).as_bytes())
}

fn pieces_show(rom_path: &Path, env: &str, id: &str, rotation: u8) -> Result<()> {
    let env = pieces_cmd::environment(env)?;
    let id = pieces_cmd::piece_id(id)?;
    if rotation > 3 {
        return Err(format!("rotation {rotation} is not 0..3").into());
    }
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let catalog = tmds_core::pieces::Catalog::from_rom(&rom, &vfs)?;
    write_stdout(pieces_cmd::show_text(&catalog, &vfs, env, id, rotation)?.as_bytes())
}

fn tracks_list(rom_path: &Path, json: bool, lang: &str) -> Result<()> {
    let language = strings_cmd::language(lang)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let lib = tmds_core::tracks::TrackLibrary::from_rom(&rom, &vfs)?;
    let texts = strings_cmd::load(&vfs, language)?;
    let all = tracks_cmd::load_all(&lib, &vfs, Some(&texts))?;
    let text = if json {
        tracks_cmd::list_json(&all)
    } else {
        tracks_cmd::list_text(&all)
    };
    write_stdout(text.as_bytes())
}

fn tracks_show(rom_path: &Path, name: &str, json: bool, balloon: u8, lang: &str) -> Result<()> {
    let source = tracks_cmd::table_source(name)?;
    if balloon > 2 {
        return Err(format!("balloon variant {balloon} is not 0..2").into());
    }
    let language = strings_cmd::language(lang)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let lib = tmds_core::tracks::TrackLibrary::from_rom(&rom, &vfs)?;
    let options = tmds_core::tracks::PlaceOptions {
        balloon_variant: balloon,
    };
    let track = lib.load(&vfs, &source, options)?;
    let is_puzzle = source.kind == tmds_core::tracks::TrackKind::Puzzle;
    let stock = is_puzzle
        .then(|| lib.puzzle_stock(&vfs, &source))
        .transpose()?;
    let texts = strings_cmd::load(&vfs, language)?;
    let display = match source.display_key() {
        Some(k) => source.display_name(texts.get(k.as_bytes())),
        None => source.display_name(b""),
    };
    let text = if json {
        tracks_cmd::show_json(&lib, &track, &display, stock.as_deref())?
    } else {
        tracks_cmd::show_text(&lib, &track, &display, stock.as_deref())?
    };
    write_stdout(text.as_bytes())
}

/// `tmds cars list`, or `show` for a car and maybe a skin.
fn cars(rom_path: &Path, show: Option<(&str, Option<u8>)>, json: bool, lang: &str) -> Result<()> {
    let show = show
        .map(|(env, skin)| pieces_cmd::environment(env).map(|e| (e, skin)))
        .transpose()?;
    let language = strings_cmd::language(lang)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let lib = tmds_core::cars::CarLibrary::from_vfs(&vfs)?;
    let texts = strings_cmd::load(&vfs, language)?;
    let text = |key: &[u8]| tmds_core::strings::latin1(texts.get(key));
    let out = match (show, json) {
        (None, false) => cars_cmd::list_text(&lib, &text),
        (None, true) => cars_cmd::list_json(&lib, &text),
        (Some((car, skin)), false) => cars_cmd::show_text(&lib, car, skin, &text)?,
        (Some((car, skin)), true) => cars_cmd::show_json(&lib, car, skin, &text)?,
    };
    write_stdout(out.as_bytes())
}

fn ghosts_list(rom_path: &Path, json: bool) -> Result<()> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let lib = tmds_core::tracks::TrackLibrary::from_rom(&rom, &vfs)?;
    let all = ghosts_cmd::load_all(&lib, &vfs)?;
    let text = if json {
        ghosts_cmd::list_json(&all)
    } else {
        ghosts_cmd::list_text(&all)
    };
    write_stdout(text.as_bytes())
}

fn ghosts_show(rom_path: &Path, track: &str, medal: &str, json: bool, path: bool) -> Result<()> {
    let source = ghosts_cmd::race(track)?;
    let medal = ghosts_cmd::medal(medal)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let lib = tmds_core::tracks::TrackLibrary::from_rom(&rom, &vfs)?;
    let medals = ghosts_cmd::load(&lib, &vfs, &source)?;
    let text = if path {
        if let Some(w) = ghosts_cmd::path_warning(&medals[medal.index()]) {
            eprintln!("warning: {w}");
        }
        ghosts_cmd::path_csv(&medals[medal.index()].ghost)
    } else if json {
        ghosts_cmd::show_json(&medals, medal)?
    } else {
        ghosts_cmd::show_text(&medals, medal)?
    };
    write_stdout(text.as_bytes())
}

/// Files a person names: a button list or a ghost. Both are far smaller.
const MAX_SMALL_FILE: u64 = 16 << 20;

fn read_small(path: &Path) -> Result<Vec<u8>> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let size = std::fs::metadata(path).map_err(fail)?.len();
    if size > MAX_SMALL_FILE {
        return Err(format!("{}: {size} bytes are too many for this", path.display()).into());
    }
    Ok(std::fs::read(path).map_err(fail)?)
}

/// Runs `f` with the game's files that driving needs.
fn with_game<T>(rom_path: &Path, f: impl FnOnce(&drive_cmd::Game<'_>) -> Result<T>) -> Result<T> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let tracks = tmds_core::tracks::TrackLibrary::from_rom(&rom, &vfs)?;
    let cars = tmds_core::cars::CarLibrary::from_vfs(&vfs)?;
    f(&drive_cmd::Game { vfs, tracks, cars })
}

/// What TRACK means. Messages do not repeat a path: a save's can hold the visitor's name.
fn track_to_drive(track: &str, save: Option<&Path>, packed: bool) -> Result<drive_cmd::Which> {
    use tmds_core::tracks::CustomSource;
    let own = |from, track| drive_cmd::Which::Own(Box::new(drive_cmd::OwnTrack { from, track }));
    if let Some(save) = save {
        let slot: u8 = track
            .parse()
            .map_err(|_| "with --save the track is the number of a slot, 0 to 59")?;
        let save = saves_cmd::open(save)?;
        let track = save.track(slot).map_err(|e| format!("slot {slot}: {e}"))?;
        return Ok(own(CustomSource::Slot(slot), track.clone()));
    }
    if packed {
        let track = saves_cmd::read_packed(Path::new(track))?;
        return Ok(own(CustomSource::PackedFile, track));
    }
    Ok(drive_cmd::Which::BuiltIn(tracks_cmd::table_source(track)?))
}

fn ghosts_drive(
    rom: &Path,
    which: &drive_cmd::Which,
    buttons: &Path,
    (to, output): (&Writer<'_>, &Path),
    json: bool,
    options: drive_cmd::DriveOptions,
) -> Result<()> {
    let list = String::from_utf8(read_small(buttons)?)
        .map_err(|_| format!("{}: this is not a text file", buttons.display()))?;
    let done = with_game(rom, |game| drive_cmd::drive(game, which, &list, options))?;
    let fail = |e: std::io::Error| format!("{}: {e}", output.display());
    to.write(output, &done.file)?;
    if std::fs::read(output).map_err(fail)? != done.file {
        return Err(format!(
            "{}: what is on the disk is not what was written",
            output.display()
        )
        .into());
    }
    if json {
        return write_stdout(done.json.as_bytes());
    }
    let text = format!(
        "{}Written:    {} ({} bytes)\n",
        done.text,
        output.display(),
        done.file.len()
    );
    write_stdout(text.as_bytes())
}

fn ghosts_check(
    rom: &Path,
    file: &Path,
    (json, names): (bool, bool),
    save: Option<&Path>,
    packed: Option<&Path>,
    blocks: &[PathBuf],
) -> Result<drive_cmd::Outcome> {
    use tmds_core::tracks::CustomSource;
    let bytes = read_small(file)?;
    let mut own = Vec::new();
    if let Some(save) = save {
        let save = saves_cmd::open(save)?;
        for slot in 0..tmds_core::save::SLOT_COUNT {
            // Empty and damaged slots have no track.
            if let Ok(track) = save.track(slot) {
                own.push(drive_cmd::OwnTrack {
                    from: CustomSource::Slot(slot),
                    track: track.clone(),
                });
            }
        }
    }
    if let Some(packed) = packed {
        own.push(drive_cmd::OwnTrack {
            from: CustomSource::PackedFile,
            track: saves_cmd::read_packed(packed)?,
        });
    }
    let done = with_game(rom, |game| {
        let blocks = blocks_cmd::open_all(blocks, &game.tracks.catalog)?;
        Ok(drive_cmd::check(game, &bytes, names, own, &blocks))
    })?;
    write_stdout(if json { &done.json } else { &done.text }.as_bytes())?;
    Ok(done.outcome)
}

fn images_list(rom_path: &Path, json: bool) -> Result<()> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let all = images_cmd::load_all(&rom, &vfs)?;
    let text = if json {
        images_cmd::list_json(&all)
    } else {
        images_cmd::list_text(&all)
    };
    write_stdout(text.as_bytes())
}

fn images_export(
    rom_path: &Path,
    outdir: &Path,
    names: &[String],
    palette: Option<&str>,
    cells: bool,
    force: bool,
) -> Result<()> {
    let entries = images_cmd::select(names)?;
    let options = images_cmd::ExportOptions {
        palette: palette.map(images_cmd::palette).transpose()?,
        cells,
    };
    check_outdir(outdir, force)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    std::fs::create_dir_all(outdir)?;
    let done = images_cmd::export(
        &rom,
        &vfs,
        &entries,
        &options,
        (&Writer::new([rom_path]), outdir),
    )?;
    print!("wrote {} images to {}", done.files, outdir.display());
    if done.blank_cells > 0 {
        print!(" ({} blank cells left out)", done.blank_cells);
    }
    println!();
    Ok(())
}

fn sounds_list(rom_path: &Path, json: bool) -> Result<()> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let (archive, library) = sounds_cmd::load(&rom)?;
    let songs = sounds_cmd::songs(archive, &library)?;
    let text = if json {
        sounds_cmd::list_json(&library, &songs)
    } else {
        sounds_cmd::list_text(&library, &songs)
    };
    write_stdout(text.as_bytes())
}

fn sounds_export(
    rom_path: &Path,
    outdir: &Path,
    (ids, music): (&[String], bool),
    force: bool,
) -> Result<()> {
    check_outdir(outdir, force)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let (archive, library) = sounds_cmd::load(&rom)?;
    let sounds = sounds_cmd::select(&library, ids, music)?;
    std::fs::create_dir_all(outdir)?;
    let count = sounds_cmd::export(archive, &sounds, (&Writer::new([rom_path]), outdir))?;
    println!("wrote {count} sounds to {}", outdir.display());
    Ok(())
}

fn saves_show(save: &Path, json: bool, names: bool) -> Result<()> {
    let save = saves_cmd::open(save)?;
    let text = if json {
        saves_cmd::show_json(&save, names)
    } else {
        saves_cmd::show_text(&save)
    };
    write_stdout(text.as_bytes())
}

/// `tmds saves track|packed`, which differ in how the track is loaded.
fn custom_track(
    options: &CustomOptions,
    load: impl FnOnce(Option<TimeOfDay>) -> Result<saves_cmd::Shown>,
) -> Result<()> {
    let time = options.time_of_day.as_deref();
    let track = load(time.map(saves_cmd::time_of_day).transpose()?)?;
    let text = if options.json {
        saves_cmd::track_json(&track, options.names)
    } else {
        saves_cmd::track_text(&track)
    };
    write_stdout(text.as_bytes())
}

fn write_stdout(bytes: &[u8]) -> Result<()> {
    let mut out = std::io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => Ok(other?),
    }
}

fn read_chunk(rom_path: &Path, file: &str) -> Result<Vec<u8>> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    Ok(vfs.read_path(file)?.into_owned())
}

fn lua_dis(rom_path: &Path, file: &str) -> Result<()> {
    let bytes = read_chunk(rom_path, file)?;
    let chunk = lua::Chunk::parse(&bytes)?;
    write_stdout(chunk.disassemble().as_bytes())
}

fn lua_eval(rom_path: &Path, file: &str, json: bool, canonical: bool) -> Result<()> {
    let bytes = read_chunk(rom_path, file)?;
    let chunk = lua::Chunk::parse(&bytes)?;
    let ev = lua::evaluate(&chunk)?;
    let text = if canonical {
        lua::canonical_dump_evaluated(&ev)
    } else if json {
        lua_cmd::json_text(&ev)
    } else {
        lua_cmd::tree_text(&ev)
    };
    write_stdout(text.as_bytes())
}

fn model_info(rom_path: &Path, file: &str) -> Result<()> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let loaded = model_cmd::load(&vfs, file)?;
    write_stdout(model_cmd::info_text(&loaded)?.as_bytes())
}

fn model_textures(rom_path: &Path, file: &str, outdir: &Path, force: bool) -> Result<()> {
    check_outdir(outdir, force)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let loaded = model_cmd::load(&vfs, file)?;
    std::fs::create_dir_all(outdir)?;
    let written = model_cmd::write_textures(&loaded, (&Writer::new([rom_path]), outdir))?;
    println!(
        "wrote {} textures of {} to {}",
        written.len(),
        loaded.path,
        outdir.display()
    );
    Ok(())
}

fn hzc_info(rom_path: &Path, file: &str) -> Result<()> {
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let path = hzc_cmd::find(&vfs, file)?;
    let mesh =
        tmds_core::hzc::Hzc::parse(&vfs.read_path(&path)?).map_err(|e| format!("{path}: {e}"))?;
    write_stdout(hzc_cmd::info_text(&path, &mesh)?.as_bytes())
}

fn strings_get(rom_path: &Path, lang: &str, name: &str) -> Result<()> {
    let language = strings_cmd::language(lang)?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let table = strings_cmd::load(&vfs, language)?;
    write_stdout(strings_cmd::get_text(&table, name)?.as_bytes())
}

fn strings_list(rom_path: &Path, lang: &str, part: Option<&str>) -> Result<()> {
    let language = strings_cmd::language(lang)?;
    let only = part.map(strings_cmd::part).transpose()?;
    let data = read_rom(rom_path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let table = strings_cmd::load(&vfs, language)?;
    write_stdout(strings_cmd::list_text(&table, only)?.as_bytes())
}

/// Refuses an existing non-directory, or a non-empty directory without `--force`.
fn check_outdir(outdir: &Path, force: bool) -> Result<()> {
    if outdir.exists() {
        if !outdir.is_dir() {
            return Err(format!("{} exists and is not a directory", outdir.display()).into());
        }
        let non_empty = std::fs::read_dir(outdir)?.next().is_some();
        if non_empty && !force {
            return Err(format!(
                "{} is not empty (use --force to write into it)",
                outdir.display()
            )
            .into());
        }
    }
    Ok(())
}

fn read_rom(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("reading {}: {e}", path.display()).into())
}

fn rom_info(path: &Path) -> Result<()> {
    let data = read_rom(path)?;
    let rom = Rom::open(&data)?;
    let h = rom.header();
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "File:          {} ({} bytes)",
        path.display(),
        data.len()
    )?;
    writeln!(
        out,
        "SHA-1:         {SUPPORTED_SHA1_HEX} (supported: TrackMania DS, USA)"
    )?;
    writeln!(out, "Title:         {}", h.title_str())?;
    writeln!(
        out,
        "Game code:     {}  maker {}  unit {}  version {}  autostart {:#04x}",
        h.game_code_str(),
        h.maker_code_str(),
        h.unit_code,
        h.rom_version,
        h.autostart
    )?;
    if let Some(cap) = h.capacity_bytes() {
        writeln!(
            out,
            "Capacity:      {} MiB (code {})",
            cap >> 20,
            h.device_capacity
        )?;
    }
    for (name, b) in [("ARM9", h.arm9), ("ARM7", h.arm7)] {
        writeln!(
            out,
            "{name}:          ROM {:#010x} size {:#010x}  RAM {:#010x}  entry {:#010x}",
            b.rom_offset, b.size, b.ram_address, b.entry_address
        )?;
    }
    writeln!(
        out,
        "FNT:           {:#010x} size {:#x}",
        h.fnt.offset, h.fnt.size
    )?;
    writeln!(
        out,
        "FAT:           {:#010x} size {:#x} ({} entries)",
        h.fat.offset,
        h.fat.size,
        rom.fs().fat.len()
    )?;
    writeln!(out, "Banner:        {:#010x}", h.banner_offset)?;
    writeln!(out, "Used ROM size: {:#x}", h.total_used_rom_size)?;
    writeln!(
        out,
        "Header CRC-16: {:#06x} ({})   logo CRC-16: {:#06x} ({})",
        h.header_crc,
        ok(h.header_crc == h.computed_header_crc),
        h.logo_crc,
        ok(h.logo_crc == h.computed_logo_crc)
    )?;
    writeln!(
        out,
        "NitroFS:       {} files in {} directories",
        rom.files().len(),
        rom.fs().dirs.len()
    )?;
    for (name, list) in [("ARM9", rom.arm9_overlays()), ("ARM7", rom.arm7_overlays())] {
        writeln!(out, "{name} overlays: {}", list.len())?;
        for o in list {
            writeln!(
                out,
                "  {:>3}  RAM {:#010x}  size {:>7}  bss {:>5}  sinit {:#010x}..{:#010x}  file {}  flags {:#010x}",
                o.id,
                o.ram_address,
                o.ram_size,
                o.bss_size,
                o.sinit_start,
                o.sinit_end,
                o.file_id,
                o.flags
            )?;
        }
    }
    Ok(())
}

fn ok(b: bool) -> &'static str {
    if b { "ok" } else { "MISMATCH" }
}

fn rom_ls(path: &Path) -> Result<()> {
    let data = read_rom(path)?;
    let rom = Rom::open(&data)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{:>4}  {:>10}  {:>10}  path", "id", "offset", "size")?;
    let fat = &rom.fs().fat;
    for f in rom.files() {
        if let Some(e) = fat.get(usize::from(f.id)) {
            writeln!(
                out,
                "{:>4}  {:#010x}  {:>10}  {}",
                f.id,
                e.start,
                e.len(),
                f.path
            )?;
        }
    }
    for o in rom.arm9_overlays() {
        if let Some(e) = usize::try_from(o.file_id).ok().and_then(|i| fat.get(i)) {
            writeln!(
                out,
                "{:>4}  {:#010x}  {:>10}  (ARM9 overlay {})",
                o.file_id,
                e.start,
                e.len(),
                o.id
            )?;
        }
    }
    for o in rom.arm7_overlays() {
        if let Some(e) = usize::try_from(o.file_id).ok().and_then(|i| fat.get(i)) {
            writeln!(
                out,
                "{:>4}  {:#010x}  {:>10}  (ARM7 overlay {})",
                o.file_id,
                e.start,
                e.len(),
                o.id
            )?;
        }
    }
    Ok(())
}

fn vfs_ls(path: &Path, dir: &str) -> Result<()> {
    let data = read_rom(path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let mut out = std::io::stdout().lock();
    for e in vfs.list(dir)? {
        match e.kind {
            NodeKind::Dir => writeln!(out, "{:>10}  {:>10}  {:<7}  {}/", "-", "-", "dir", e.name)?,
            NodeKind::File { .. } => match vfs.file_info(e.node) {
                Ok(info) => writeln!(
                    out,
                    "{:>10}  {:>10}  {:<7}  {}",
                    info.uncompressed_size(),
                    info.compressed_size(),
                    info.method().name(),
                    e.name
                )?,
                Err(err) => writeln!(
                    out,
                    "{:>10}  {:>10}  {:<7}  {}  ({err})",
                    "?", "?", "?", e.name
                )?,
            },
        }
    }
    Ok(())
}

fn vfs_cat(path: &Path, file: &str) -> Result<()> {
    let data = read_rom(path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let bytes = vfs.read_path(file)?;
    let mut out = std::io::stdout().lock();
    match out.write_all(&bytes).and_then(|()| out.flush()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => Ok(other?),
    }
}

/// A path component that is safe to create on any OS.
fn safe_component(c: &str) -> bool {
    !c.is_empty()
        && c != "."
        && c != ".."
        && !c.ends_with('.')
        && !c.ends_with(' ')
        && !windows_reserved(c)
        && c.chars().all(|ch| {
            !ch.is_control() && !matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

/// Windows device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`), in any case, alone or with
/// an extension (`nul.txt` and `con.tar.gz` open the device too), and with trailing spaces before the extension
/// (`CON .txt` opens the device as well: Windows strips them).
fn windows_reserved(c: &str) -> bool {
    let stem = c
        .split('.')
        .next()
        .unwrap_or(c)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    match stem.as_bytes() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" => true,
        [b'C', b'O', b'M', d] | [b'L', b'P', b'T', d] => (b'1'..=b'9').contains(d),
        _ => false,
    }
}

fn vfs_extract(path: &Path, outdir: &Path, force: bool) -> Result<()> {
    if outdir.exists() {
        if !outdir.is_dir() {
            return Err(format!("{} exists and is not a directory", outdir.display()).into());
        }
        let non_empty = std::fs::read_dir(outdir)?.next().is_some();
        if non_empty && !force {
            return Err(format!(
                "{} is not empty (use --force to write into it)",
                outdir.display()
            )
            .into());
        }
    }
    let data = read_rom(path)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let to = Writer::new([path]);
    let (mut files, mut bytes, mut failures) = (0usize, 0u64, 0usize);
    for node in vfs.files().collect::<Vec<_>>() {
        let result = (|| -> Result<u64> {
            let info = vfs.file_info(node)?;
            // The zip's mixed-case name when it agrees with the index path, else the index path.
            let zip_name = info.zip_name();
            let rel = if zip_name.to_ascii_lowercase() == info.path {
                zip_name.into_owned()
            } else {
                info.path.clone()
            };
            let parts: Vec<&str> = rel.split('/').collect();
            if !parts.iter().all(|c| safe_component(c)) {
                return Err(format!("{rel:?}: unsafe path, skipped").into());
            }
            let target = parts.iter().fold(outdir.to_path_buf(), |p, c| p.join(c));
            let contents = vfs.read(node)?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            to.write(&target, &contents)?;
            Ok(contents.len() as u64)
        })();
        match result {
            Ok(n) => {
                files += 1;
                bytes += n;
            }
            Err(e) => {
                failures += 1;
                eprintln!("error: {e}");
            }
        }
    }
    println!(
        "extracted {files} files ({bytes} bytes) to {}",
        outdir.display()
    );
    if failures > 0 {
        return Err(format!("{failures} files failed").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    /// Nothing is written into a folder with files unless `--force` says so, and never over a file.
    #[test]
    fn exports_do_not_overwrite_without_force() {
        let dir = std::env::temp_dir().join(format!("tmds-export-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = check_outdir(&dir, false).is_ok();
        let mine = dir.join("download.png");
        std::fs::write(&mine, b"mine").unwrap();
        let no_rom = dir.join("no.nds");
        let images = |out: &Path, force| {
            let names = ["download".to_owned()];
            let e = images_export(&no_rom, out, &names, None, false, force);
            e.unwrap_err().to_string()
        };
        let sounds = |out: &Path, force| {
            let e = sounds_export(&no_rom, out, (&[], false), force);
            e.unwrap_err().to_string()
        };
        let refused = [images(&dir, false), sounds(&dir, false)];
        // With --force it goes on, to the ROM that is not there.
        let forced = [images(&dir, true), sounds(&dir, true)];
        // A file in place of the folder: also with --force.
        let file = [images(&mine, true), sounds(&mine, true)];
        let new = check_outdir(&dir.join("new"), false).is_ok();
        let kept = std::fs::read(&mine).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(empty && new);
        for e in refused {
            assert!(e.contains("is not empty (use --force"), "{e}");
        }
        for e in forced {
            assert!(e.starts_with("reading "), "{e}");
        }
        for e in file {
            assert!(e.contains("is not a directory"), "{e}");
        }
        assert_eq!(kept, b"mine");
    }

    /// `--force` replaces the files of the export and leaves the others.
    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn force_overwrites_only_its_own_files() {
        let rom = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md");
        let dir = std::env::temp_dir().join(format!("tmds-force-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["download.png", "horn_00_horn.wav", "other.txt"] {
            std::fs::write(dir.join(f), b"mine").unwrap();
        }
        let rom = Path::new(&rom);
        let image = ["download".to_owned()];
        let sound = ["horn_00/horn".to_owned()];
        let done = images_export(rom, &dir, &image, None, false, true)
            .and_then(|()| sounds_export(rom, &dir, (&sound, false), true))
            .map_err(|e| e.to_string());
        let read = |f: &str| std::fs::read(dir.join(f)).unwrap();
        let (png, wav) = (read("download.png"), read("horn_00_horn.wav"));
        let other = read("other.txt");
        let count = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(done, Ok(()));
        assert!(png.starts_with(b"\x89PNG") && wav.starts_with(b"RIFF"));
        assert_eq!((other.as_slice(), count), (&b"mine"[..], 3));
    }

    #[test]
    fn unsafe_components_are_rejected() {
        for bad in ["", ".", "..", "a:b", "a\\b", "a/b", "x.", "nul\0"] {
            assert!(!safe_component(bad), "{bad:?}");
        }
        assert!(safe_component("ArchCheckpoint.nsbmd"));
    }

    #[test]
    fn windows_device_names_are_rejected() {
        for bad in [
            "CON",
            "con",
            "Prn",
            "aux",
            "NUL",
            "nul.txt",
            "Con.tar.gz",
            "COM1",
            "com9",
            "lpt1",
            "LPT9.bin",
            "CON .txt",
            "nul  .bin",
        ] {
            assert!(!safe_component(bad), "{bad:?}");
        }
        for good in [
            "COM0",
            "COM10",
            "LPT0",
            "console",
            "nul_",
            "auxiliary.bin",
            "connect",
            "COM",
            "a.con",
        ] {
            assert!(safe_component(good), "{good:?}");
        }
    }
}
