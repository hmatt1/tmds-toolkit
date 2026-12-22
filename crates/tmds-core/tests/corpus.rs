//! Corpus tests against the user's own ROM and the decompilation's extraction. Ignored by default; run with
//! `TMDS_ROM=<rom> TMDS_DECOMP_DIR=<decomp> cargo test -p tmds-core -- --include-ignored`. When included and an
//! environment variable is missing they fail, never pass.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tmds_core::rom::{Rom, SUPPORTED_SHA1_HEX, sha1_hex};
use tmds_core::vfs::{DIR_WORD, Method, NodeKind, Vfs};

fn env_path(var: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("{var} is not set: corpus tests need the ROM ({var}); see docs/development.md"),
    }
}

fn rom_bytes() -> &'static [u8] {
    static ROM: OnceLock<Vec<u8>> = OnceLock::new();
    ROM.get_or_init(|| {
        let path = env_path("TMDS_ROM");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {}: {e}", path.display()))
    })
}

fn decomp_dir() -> PathBuf {
    let dir = env_path("TMDS_DECOMP_DIR");
    assert!(
        dir.join("extract").is_dir(),
        "{} has no extract/ directory",
        dir.display()
    );
    dir
}

fn rom() -> Rom<'static> {
    Rom::open(rom_bytes()).expect("TMDS_ROM is the supported ROM")
}

/// `key: value` scalars at the top level of a ds-decomp YAML file (no YAML dependency needed for these).
fn yaml_scalars(path: &Path) -> HashMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| !l.starts_with(' ') && !l.starts_with('-'))
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().trim_matches('"').to_owned()))
        .collect()
}

fn num(map: &HashMap<String, String>, key: &str) -> u64 {
    map.get(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .parse()
        .unwrap_or_else(|e| panic!("{key}: {e}"))
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn sha1_is_accepted() {
    let data = rom_bytes();
    assert_eq!(sha1_hex(data), SUPPORTED_SHA1_HEX);
    let rom = rom();
    assert_eq!(rom.header().game_code_str(), "CTRE");
    assert_eq!(rom.header().header_crc, rom.header().computed_header_crc);
    assert_eq!(rom.header().logo_crc, rom.header().computed_logo_crc);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn header_matches_decomp_yaml() {
    let rom = rom();
    let h = rom.header();
    let extract = decomp_dir().join("extract");
    let y = yaml_scalars(&extract.join("header.yaml"));
    assert_eq!(y["title"], h.title_str());
    assert_eq!(y["gamecode"], h.game_code_str());
    assert_eq!(y["makercode"], h.maker_code_str());
    assert_eq!(num(&y, "unitcode"), u64::from(h.unit_code));
    assert_eq!(num(&y, "seed_select"), u64::from(h.seed_select));
    assert_eq!(num(&y, "rom_version"), u64::from(h.rom_version));
    assert_eq!(num(&y, "autostart"), u64::from(h.autostart));
    assert_eq!(
        num(&y, "normal_cmd_setting"),
        u64::from(h.normal_cmd_setting)
    );
    assert_eq!(num(&y, "key1_cmd_setting"), u64::from(h.key1_cmd_setting));
    assert_eq!(num(&y, "secure_area_delay"), u64::from(h.secure_area_delay));

    let a9 = yaml_scalars(&extract.join("arm9/arm9.yaml"));
    assert_eq!(num(&a9, "base_address"), u64::from(h.arm9.ram_address));
    assert_eq!(num(&a9, "entry_function"), u64::from(h.arm9.entry_address));
    assert_eq!(
        num(&a9, "autoload_callback"),
        u64::from(h.arm9_autoload_hook)
    );
    let a7 = yaml_scalars(&extract.join("arm7/arm7.yaml"));
    assert_eq!(num(&a7, "base_address"), u64::from(h.arm7.ram_address));
    assert_eq!(num(&a7, "entry_function"), u64::from(h.arm7.entry_address));
    assert_eq!(
        num(&a7, "autoload_callback"),
        u64::from(h.arm7_autoload_hook)
    );
    let arm7_bin = std::fs::read(extract.join("arm7/arm7.bin")).unwrap();
    assert_eq!(
        rom.arm7(),
        Some(&arm7_bin[..]),
        "ARM7 binary equals extract/arm7/arm7.bin"
    );

    // overlays.yaml: a list of `- id: n` blocks with `key: value` lines.
    let text = std::fs::read_to_string(extract.join("arm9_overlays/overlays.yaml")).unwrap();
    let mut overlays: Vec<HashMap<String, String>> = Vec::new();
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("- ") {
            overlays.push(HashMap::new());
            if let (Some(o), Some((k, v))) = (overlays.last_mut(), rest.split_once(':')) {
                o.insert(k.trim().to_owned(), v.trim().to_owned());
            }
        } else if line.starts_with("    ")
            && let (Some(o), Some((k, v))) = (overlays.last_mut(), t.split_once(':'))
        {
            o.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    let ours = rom.arm9_overlays();
    assert_eq!(overlays.len(), ours.len());
    for (y, o) in overlays.iter().zip(ours) {
        assert_eq!(num(y, "id"), u64::from(o.id));
        assert_eq!(num(y, "base_address"), u64::from(o.ram_address));
        assert_eq!(num(y, "code_size"), u64::from(o.ram_size));
        assert_eq!(num(y, "bss_size"), u64::from(o.bss_size));
        assert_eq!(num(y, "ctor_start"), u64::from(o.sinit_start));
        assert_eq!(num(y, "ctor_end"), u64::from(o.sinit_end));
        assert_eq!(num(y, "file_id"), u64::from(o.file_id));
        assert_eq!(y["compressed"], o.is_compressed().to_string());
        assert_eq!(y["signed"], o.is_authenticated().to_string());
        let file = extract.join("arm9_overlays").join(&y["file_name"]);
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let id = u16::try_from(o.file_id).unwrap();
        assert_eq!(
            rom.file_by_id(id),
            Some(&bytes[..]),
            "overlay {} bytes",
            o.id
        );
    }
    assert!(rom.arm7_overlays().is_empty());
}

fn walk_files(dir: &Path, prefix: &str, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if entry.file_type().unwrap().is_dir() {
            walk_files(&entry.path(), &path, out);
        } else {
            out.insert(path);
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn nitrofs_matches_extract_files() {
    let rom = rom();
    let files_dir = decomp_dir().join("extract/files");
    let ours: BTreeSet<String> = rom.files().iter().map(|f| f.path.clone()).collect();
    let mut theirs = BTreeSet::new();
    walk_files(&files_dir, "", &mut theirs);
    assert_eq!(ours, theirs, "same set of NitroFS paths");
    for f in rom.files() {
        let disk = std::fs::read(files_dir.join(&f.path)).unwrap();
        assert_eq!(rom.file(&f.path), Some(&disk[..]), "{} bytes", f.path);
    }
    assert_eq!(rom.fs().fnt_unaccounted_bytes, 0, "FNT fully accounted");
    assert_eq!(rom.fs().fnt_overlapping_bytes, 0, "no FNT byte read twice");
    // Every FAT entry is either a named file or an overlay's file.
    let named: BTreeSet<u16> = rom.files().iter().map(|f| f.id).collect();
    let overlay: BTreeSet<u16> = rom
        .arm9_overlays()
        .iter()
        .map(|o| u16::try_from(o.file_id).unwrap())
        .collect();
    for id in 0..u16::try_from(rom.fs().fat.len()).unwrap() {
        assert!(
            named.contains(&id) ^ overlay.contains(&id),
            "FAT entry {id} is exactly one of file/overlay"
        );
    }
    eprintln!(
        "NitroFS: {} files, {} FAT entries",
        rom.files().len(),
        rom.fs().fat.len()
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn vfs_index_is_fully_accounted() {
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let idx = vfs.index();
    let dat = idx.dat();
    assert_eq!(
        (dat.entry_count, dat.word_count, dat.names_size),
        (3716, 3457, 64734)
    );
    assert_eq!(dat.trailing_whitespace, 2);
    assert_eq!(
        rom.file("vfs.bin").map(<[u8]>::len),
        Some(usize::try_from(dat.expected_bin_len()).unwrap())
    );
    assert_eq!(
        idx.accounting(),
        Default::default(),
        "every entry, word and name byte used once"
    );
    // Directories carry word 0x7FFF; files carry an in-range word with bit 15 clear.
    let (mut dirs, mut files) = (0, 0);
    for e in idx.entries() {
        if e.is_dir() {
            dirs += 1;
            assert_eq!(e.word_index, DIR_WORD);
        } else {
            files += 1;
            assert_eq!(e.word_index & 0x8000, 0);
        }
    }
    assert_eq!((dirs, files), (259, 3457));
    // Stored names are all lower case.
    for (i, _) in idx.entries().iter().enumerate() {
        let name = idx.name(tmds_core::vfs::NodeId(u16::try_from(i).unwrap()));
        assert_eq!(name, name.to_ascii_lowercase());
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn vfs_zip_is_fully_accounted() {
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let acc = vfs.zip().accounting().unwrap();
    assert_eq!(acc.records, 3457);
    assert_eq!((acc.unaccounted_bytes, acc.overlapping_bytes), (0, 0));
    let eocd = vfs.zip().eocd();
    assert_eq!(eocd.byte_before, 0);
    assert!(!eocd.sm_signature);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_central_record_is_referenced_once() {
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let records = vfs.zip().central_records().unwrap();
    let mut uses: BTreeMap<u32, usize> =
        records.iter().map(|r| (r.cd_relative_offset, 0)).collect();
    for id in vfs.files() {
        let word = vfs.index().file_word(id).unwrap();
        *uses
            .get_mut(&word)
            .unwrap_or_else(|| panic!("word {word:#x} is not a central record")) += 1;
    }
    let bad: Vec<_> = uses.iter().filter(|&(_, &n)| n != 1).collect();
    assert!(
        bad.is_empty(),
        "records not referenced exactly once: {bad:?}"
    );
    assert_eq!(uses.len(), 3457);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_zip_path_resolves_to_its_record() {
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let records = vfs.zip().central_records().unwrap();
    for rec in &records {
        let name = rec.name_str();
        let id = vfs
            .find(&name)
            .unwrap_or_else(|| panic!("{name} not found by lookup"));
        assert!(
            matches!(vfs.index().kind(id), Some(NodeKind::File { .. })),
            "{name} is a file"
        );
        assert_eq!(
            vfs.index().file_word(id),
            Some(rec.cd_relative_offset),
            "{name} → its own record"
        );
        assert_eq!(vfs.index().path(id), name.to_ascii_lowercase());
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn all_vfs_files_match_independent_zip_reader() {
    let rom = rom();
    let vfs = Vfs::from_rom(&rom).unwrap();
    let zip_bytes = rom.file("vfs.zip").unwrap();
    let mut other =
        zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).expect("zip crate opens vfs.zip");
    assert_eq!(other.len(), 3457);
    let (mut count, mut deflated, mut stored, mut bytes) = (0usize, 0usize, 0usize, 0u64);
    for id in vfs.files().collect::<Vec<_>>() {
        let info = vfs.file_info(id).unwrap();
        let ours = vfs
            .read(id)
            .unwrap_or_else(|e| panic!("{}: {e}", info.path));
        let mut entry = other
            .by_name(&info.zip_name())
            .unwrap_or_else(|e| panic!("{}: {e}", info.zip_name()));
        let mut theirs = Vec::new();
        entry.read_to_end(&mut theirs).unwrap();
        assert_eq!(&*ours, &theirs[..], "{}", info.path);
        assert_eq!(u64::from(info.uncompressed_size()), entry.size());
        assert_eq!(u64::from(info.compressed_size()), entry.compressed_size());
        assert_eq!(info.crc32(), entry.crc32());
        match info.method() {
            Method::Deflate => deflated += 1,
            Method::Stored => stored += 1,
            Method::Other(m) => panic!("{}: method {m}", info.path),
        }
        count += 1;
        bytes += ours.len() as u64;
    }
    assert_eq!((count, deflated, stored), (3457, 3450, 7));
    eprintln!("VFS: {count} files, {bytes} bytes decompressed, all equal to the zip crate's");
}
