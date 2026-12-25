//! What a file that was picked, dropped or named on the command line is: the ROM, a save, a single file of the game, or
//! something the app does not open.
//!
//! Only what the app can show is opened. Everything else is refused with the reason, whatever else is open, and nothing of it is
//! shown: it can be a save in another wrapping, or any private file that was dropped by mistake (`docs/formats/save.md` §6).

use tmds_core::blocks::{BlockFile, FileError};
use tmds_core::lua::Chunk;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::save::{IMAGE_LEN, SaveError, SaveFile};
use tmds_session::build;

use crate::data_source::{DataSource, LoadedFile};
use crate::library::bundle::{self, Bad, Bundle};
use crate::library::ghost::{self, Facts, Look};
use crate::rom_source::RomSource;
use crate::viewers::{self, extension};

pub enum Intake {
    Rom(Box<RomSource>),
    Save(Box<Save>),
    /// A single file that has a viewer: one of the game's, a 3D model as a `.glb`, a block of one's own, or a track that somebody has given away.
    Single(LoadedFile),
    /// A recorded drive.
    Ghost(Box<WholeGhost>),
    /// The tries of a training.
    Pack(Box<OpenPack>),
    /// A library that was exported.
    Library(Box<Bundle>),
    /// Nothing is opened, and what was open stays. The reason holds neither the file's name nor anything from it.
    Refused(String),
    /// The same for a DS game that is not the supported one.
    WrongGame(String),
}

/// A save, and what its file is called, which is where its first name comes from.
pub struct Save {
    pub save: SaveFile,
    pub name: String,
    pub bytes: Vec<u8>,
    pub sha1: String,
}

/// A ghost as a file, with all of its bytes: behind the game's part there can be more. The session has its own ghosts, which are decoded and
/// belong to a track (`tmds_session::GhostFile`).
#[derive(Clone)]
pub struct WholeGhost {
    pub facts: Facts,
    pub name: String,
    pub bytes: Vec<u8>,
    pub sha1: String,
}

/// A pack with the tries of a training, as a file that has been read.
pub struct OpenPack {
    pub name: String,
    pub sha1: String,
    pub pack: std::sync::Arc<tmds_sim::pack::Pack>,
    /// The file as it is, to store it.
    pub bytes: Vec<u8>,
}

/// How packed files begin: zip (also an empty or a split one), 7z, RAR, gzip.
const PACKED: [&[u8]; 6] = [
    b"PK\x03\x04",
    b"PK\x05\x06",
    b"PK\x07\x08",
    b"7z\xBC\xAF\x27\x1C",
    b"Rar!\x1A\x07",
    b"\x1F\x8B",
];
/// What a ghost pack is called behind the dot.
const PACK_ENDING: &str = "ghostpack";
/// Where a DS ROM has the check value of its logo, which is the same in all of them.
const LOGO_CHECK: (usize, [u8; 2]) = (0x15C, [0x56, 0xCF]);

/// Endings that emulators, flash cartridges and save tools give to saves.
const SAVE_ENDINGS: [&str; 6] = ["sav", "dsv", "duc", "dss", "srm", "sa1"];
/// The size of the chip's image, and of a flash cartridge's save.
const SAVE_LENS: [usize; 2] = [IMAGE_LEN, 0x80000];

/// Endings of 3D models in other forms, all of which Blender opens. A `.gltf` has its parts in several files.
const OTHER_MODELS: [&str; 11] = [
    "gltf", "blend", "obj", "fbx", "stl", "dae", "ply", "usd", "usda", "usdc", "usdz",
];

fn is_a_rom(name: &str, bytes: &[u8]) -> bool {
    let (at, check) = LOGO_CHECK;
    extension(name) == "nds" || bytes.get(at..at + check.len()) == Some(&check)
}

/// Whether to say what is wrong with it as a save. That is only a matter of words: it is refused either way.
fn was_meant_as_a_save(name: &str, bytes: &[u8], why: &SaveError) -> bool {
    matches!(why, SaveError::NoCash | SaveError::ActionReplay)
        || SAVE_ENDINGS.contains(&extension(name).as_str())
        || SAVE_LENS.contains(&bytes.len())
}

fn no_library(why: Bad) -> &'static str {
    match why {
        Bad::Layout => {
            "This library can't be read. It is damaged, or another program has packed it anew: take the file as the toolkit made it."
        }
        Bad::Newer => {
            "This library was made by a newer version of the toolkit. Use that version to add it."
        }
        Bad::TooMany => "This library has more things in it than the toolkit takes.",
    }
}

/// Tells by the contents what a file is; its name decides at most what is said about a file that is refused.
pub fn sort(file: LoadedFile) -> Intake {
    // Why tmds-core did not take the file for the ROM is not repeated: that text has the header's title and the hash in it.
    let file = match RomSource::try_new(file) {
        Ok(rom) => return Intake::Rom(Box::new(rom)),
        Err((file, _)) => file,
    };
    if bundle::is_one(file.bytes()) {
        let (_, bytes, _) = file.into_parts();
        return match Bundle::read(bytes) {
            Ok(library) => Intake::Library(Box::new(library)),
            Err(why) => Intake::Refused(no_library(why).to_owned()),
        };
    }
    if tmds_sim::pack::is_pack(file.bytes()) || extension(file.label()) == PACK_ENDING {
        return match tmds_session::read_pack(file.bytes()) {
            Ok(pack) => {
                let (name, bytes, sha1) = file.into_parts();
                Intake::Pack(Box::new(OpenPack {
                    name,
                    sha1,
                    bytes,
                    pack: std::sync::Arc::new(pack),
                }))
            }
            Err(why) => Intake::Refused(why.message),
        };
    }
    // It is a zip file as well, and says what it is in its first entry. One that is a block and can't be used says why.
    match BlockFile::read(file.bytes()) {
        Ok(_) => return Intake::Single(file),
        Err(FileError::NotABlock | FileError::TooLong) => {}
        Err(why) => return Intake::Refused(format!("This block can't be opened: {why}.")),
    }
    if build::is_a_track(file.bytes()) || extension(file.label()) == viewers::track::ENDING {
        return match build::can_be_read(file.bytes()) {
            Ok(()) => Intake::Single(file),
            Err(why) => Intake::Refused(viewers::track::sentence(&why.message)),
        };
    }
    if build::is_gbx(file.bytes()) {
        return match viewers::nations::can_be_read(file.bytes()) {
            Ok(()) => Intake::Single(file),
            Err(why) => Intake::Refused(why),
        };
    }
    let no_save = match SaveFile::parse(file.bytes()) {
        Ok(save) => {
            let (name, bytes, sha1) = file.into_parts();
            return Intake::Save(Box::new(Save {
                save,
                name,
                bytes,
                sha1,
            }));
        }
        Err(e) => e,
    };
    let (name, bytes) = (file.label(), file.bytes());
    // Neither an ending nor the first few bytes prove anything: other programs' Lua scripts begin like the game's, and hold the
    // path of their source. The game's have a header of their own (numbers are 4-byte integers), which `Chunk` insists on.
    if Nsbmd::parse(bytes).is_ok() || Chunk::parse(bytes).is_ok() {
        return Intake::Single(file);
    }
    if let Some(opened) = file.open_model() {
        // A 3D model, from this toolkit or from anywhere. What is wrong with one is said, and it is not shown.
        return match opened.as_ref().map(|_| ()) {
            Ok(()) => Intake::Single(file),
            Err(why) => Intake::Refused(format!("This 3D model can't be opened: {why}.")),
        };
    }
    if OTHER_MODELS.contains(&extension(name).as_str()) {
        let why = "The toolkit takes 3D models as .glb files. Open this one in Blender, and save it there with File, Export, glTF 2.0.";
        return Intake::Refused(why.to_owned());
    }
    match ghost::look(bytes) {
        Look::Ghost(facts) => {
            let (name, bytes, sha1) = file.into_parts();
            return Intake::Ghost(Box::new(WholeGhost {
                facts,
                name,
                bytes,
                sha1,
            }));
        }
        Look::Damaged => {
            let why = "This ghost is damaged: its drive breaks off in the middle.";
            return Intake::Refused(why.to_owned());
        }
        Look::No => {}
    }
    if PACKED.iter().any(|p| bytes.starts_with(p)) {
        let why = match extension(name) == crate::viewers::block::ENDING {
            true => format!("This block can't be opened: {}.", FileError::NotABlock),
            false => "This file is packed, as a zip file is. Unpack it first, then add the file that is inside.".to_owned(),
        };
        Intake::Refused(why)
    } else if was_meant_as_a_save(name, bytes, &no_save) {
        Intake::Refused(format!("This save can't be opened: {no_save}."))
    } else if is_a_rom(name, bytes) {
        let why = "This isn't the right game file. The toolkit works with TrackMania DS (USA) only, not with other versions or \
                   changed copies.";
        Intake::WrongGame(why.to_owned())
    } else {
        let why = "The toolkit can't open this file. It takes your game, saves and ghosts of it, and single models and scripts from it. It also takes 3D models as .glb files, blocks as .tmdsblock files, trainings as .ghostpack files, and tracks as .tmdstrack files or, from TrackMania Nations Forever, as .Challenge.Gbx files.";
        Intake::Refused(why.to_owned())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::model_view::synth;
    use crate::test_saves::{Image, Packed, desmume_footer, marked};

    /// A script as the game has them, which does nothing.
    fn script() -> Vec<u8> {
        let main = tmds_core::lua::Proto {
            source: None,
            line_defined: 0,
            nups: 0,
            num_params: 0,
            is_vararg: 0,
            max_stack_size: 2,
            line_info: Vec::new(),
            loc_vars: Vec::new(),
            upvalue_names: Vec::new(),
            constants: Vec::new(),
            protos: Vec::new(),
            // RETURN 0 1
            code: vec![27 | 1 << 15],
        };
        Chunk { main }.to_bytes()
    }

    fn sorted(name: &str, bytes: &[u8]) -> Intake {
        sort(LoadedFile::new(name.into(), bytes.to_vec(), "00".into()))
    }

    fn refusal(name: &str, bytes: &[u8]) -> String {
        match sorted(name, bytes) {
            Intake::Refused(why) | Intake::WrongGame(why) => why,
            _ => panic!("{name}: not refused"),
        }
    }

    #[test]
    fn saves_are_told_by_their_contents() {
        let image = Image::default().build();
        let mut dsv = image.clone();
        dsv.extend(desmume_footer(0x10000, 0));
        for (name, bytes) in [
            ("a.sav", &image),
            ("a.dsv", &dsv),
            ("a.nds", &image),
            ("no ending", &image),
        ] {
            assert!(matches!(sorted(name, bytes), Intake::Save(_)), "{name}");
        }
    }

    #[test]
    fn single_files_are_told_by_their_contents() {
        let (model, script) = (synth::Spec::new(1).build(), script());
        for (name, bytes) in [
            ("x.nsbmd", &model),
            ("renamed.txt", &model),
            ("x.luac", &script),
            ("renamed.bin", &script),
        ] {
            assert!(matches!(sorted(name, bytes), Intake::Single(_)), "{name}");
            // Cut off, or with something behind it, it is none.
            refusal(name, &bytes[..bytes.len() - 1]);
            refusal(name, &[bytes, &b"Dear diary"[..]].concat());
        }
        for (name, bytes) in [
            ("x.nsbmd", b"BMD0 Dear diary".to_vec()),
            ("x.luac", b"\x1bLua\x50 Dear diary".to_vec()),
            ("x.luac", synth::foreign_script("diary")),
        ] {
            let why = refusal(name, &bytes);
            assert!(why.contains("The toolkit can't open this file") && !why.contains("diary"));
        }
        for name in [
            "x.nsbmd",
            "x.luac",
            "x.dcsc",
            "letter.txt",
            "photo",
            "x.bin",
        ] {
            let why = refusal(name, b"Dear diary");
            assert!(why.contains("It takes your game, saves and ghosts of it, and single models"));
            assert!(!why.contains("diary") && !why.contains(name), "{why}");
        }
    }

    /// The foreign script is whole: it is the header alone that tells it from the game's.
    #[test]
    fn foreign_scripts_are_told_by_their_header() {
        let foreign = synth::foreign_script("diary");
        let game = [&tmds_core::lua::HEADER[..], &foreign[22..]].concat();
        assert!(matches!(sorted("x", &game), Intake::Single(_)));
        assert!(matches!(sorted("x", &foreign), Intake::Refused(_)));
    }

    /// Going by the contents, too. What is wrong with one is said without anything out of it.
    #[test]
    fn a_3d_model_is_opened_or_refused_in_words() {
        let good = crate::model_view::made_up_glb();
        assert!(matches!(sorted("renamed.txt", &good), Intake::Single(_)));
        let why = refusal("diary.glb", &good[..good.len() - 1]);
        assert_eq!(why, "This 3D model can't be opened: it is cut off.");
        // Blender's own are packed, and are not to be called a zip.
        for (name, bytes) in [
            ("diary.gltf", &b"{\"asset\": {}}"[..]),
            ("diary.blend", b"\x1F\x8Babc"),
            ("diary.OBJ", b"v 1 2 3"),
        ] {
            let why = refusal(name, bytes);
            assert!(why.contains("File, Export, glTF 2.0"), "{why}");
            assert!(!why.contains("diary"));
        }
        assert!(refusal("diary.glb", b"Dear diary").contains("also takes 3D models"));
    }

    #[test]
    fn what_is_wrong_with_a_save_is_said() {
        // Each of the ten parts damaged: beyond use, but still full of names.
        let mut broken = marked(&Packed::race());
        for at in (0x10..0xC39).step_by(0x20) {
            broken[at] ^= 0x55;
        }
        for name in ["a.sav", "renamed.bin"] {
            let why = refusal(name, &broken);
            assert!(
                why.contains("not a save of TrackMania DS, or it is damaged"),
                "{why}"
            );
        }
        assert!(refusal("a.dsv", &broken[..0x5000]).contains("damaged beyond use"));
        assert!(refusal("a.sav", &[0xFF; 0x10000]).contains("this save is empty"));
        assert!(refusal("a.sav", b"").contains("no bytes"));
        assert!(refusal("a.sav", b"text").contains("not a save of"));
        let nocash = b"NocashGbaBackupMediaSavDataFile";
        assert!(refusal("renamed", nocash).contains("no$gba"));
    }

    #[test]
    fn packed_files_have_to_be_unpacked() {
        for (name, start) in ["a.zip", "a.sav", "a.nds", "a.7z", "a.rar", "a.gz"]
            .into_iter()
            .zip(PACKED)
        {
            let why = refusal(name, &[start, b"\0\0names/of/files"].concat());
            assert!(why.contains("Unpack it first"), "{name}: {why}");
        }
    }

    #[test]
    fn other_roms_are_refused_without_quoting_them() {
        let mut rom = b"QZXJVKWFGPZWQVXJ".to_vec();
        rom.resize(5000, 1);
        let why = refusal("other.nds", &rom);
        for said in [
            "isn't the right game file",
            "(USA) only",
            "other versions or changed copies",
        ] {
            assert!(why.contains(said), "{why}");
        }
        assert!(matches!(sorted("other.nds", &rom), Intake::WrongGame(_)));
        // The same without that title, and without the ending but with the logo's check value.
        assert_eq!(refusal("other.nds", &[1; 5000]), why);
        rom[0x15C..0x15E].copy_from_slice(&LOGO_CHECK.1);
        assert_eq!(refusal("renamed.bin", &rom), why);
    }

    /// Going by the contents alone loses none of the game's own models and scripts.
    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn every_model_and_script_of_the_rom_is_recognised() {
        let path = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set");
        let bytes = std::fs::read(path).expect("reading TMDS_ROM");
        let sha1 = tmds_core::rom::sha1_hex(&bytes);
        let rom = RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1));
        let rom = rom.map_err(|(_, why)| why).expect("the supported ROM");
        let mut seen = [0; 3];
        for e in rom.entries() {
            let ending = extension(&e.path);
            let Some(kind) = ["nsbmd", "luac", "dcsc"].iter().position(|k| *k == ending) else {
                continue;
            };
            let bytes = rom.read(&e.path).expect("reads");
            assert!(
                matches!(sorted("renamed", &bytes), Intake::Single(_)),
                "{}",
                e.path
            );
            seen[kind] += 1;
        }
        eprintln!("{seen:?} models, luac, dcsc");
        assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
    }
}
