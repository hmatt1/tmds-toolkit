//! Synthetic inputs (built in-test, no ROM data): correct decoding, then truncation and random corruption must
//! give errors, never panics.

mod common;

use common::{Rng, build_rom, build_vfs, fix_header_crc, sample_files};
use tmds_core::rom::{MAX_FS_PATH_LEN, Rom, RomError};
use tmds_core::vfs::{
    MAX_PATH_LEN, NodeId, NodeKind, Vfs, VfsDat, VfsError, VfsIndex, ZipArchive, ZipError,
};

/// Runs every public operation on a VFS built from these bytes. Errors are fine; panics fail the test.
fn exercise_vfs(dat: &[u8], bin: &[u8], zip: &[u8]) {
    let Ok(vfs) = Vfs::new(dat, bin, zip) else {
        return;
    };
    let _ = vfs.index().accounting();
    let _ = vfs.zip().accounting();
    let _ = vfs.zip().central_records();
    let _ = vfs.list("");
    for e in vfs.index().entries().iter().enumerate() {
        let id = tmds_core::vfs::NodeId(u16::try_from(e.0).unwrap_or(0));
        let _ = vfs.index().path(id);
        let _ = vfs.list(&vfs.index().path(id));
        let _ = vfs.file_info(id);
        let _ = vfs.read(id);
    }
    for f in sample_files() {
        let _ = vfs.read_path(f.name);
    }
    for p in ["", "/", "\\", "graphics", "graphics/", "a\\\\b", "\0"] {
        let _ = vfs.find(p);
    }
}

fn exercise_rom(data: &[u8]) {
    let Ok(rom) = Rom::parse_unverified(data) else {
        return;
    };
    for f in rom.files() {
        let _ = rom.file(&f.path);
    }
    for id in 0..=u16::try_from(rom.fs().fat.len()).unwrap_or(u16::MAX) {
        let _ = rom.file_by_id(id);
    }
    let _ = rom.arm9();
    let _ = rom.arm7();
    if let Ok(vfs) = Vfs::from_rom(&rom) {
        for id in vfs.files().collect::<Vec<_>>() {
            let _ = vfs.read(id);
        }
    }
}

#[test]
fn synthetic_vfs_reads_back() {
    let (dat, bin, zip) = build_vfs();
    let vfs = Vfs::new(&dat, &bin, &zip).expect("synthetic VFS parses");
    let acc = vfs.index().accounting();
    assert_eq!(acc, Default::default(), "index fully accounted");
    let zacc = vfs.zip().accounting().unwrap();
    assert_eq!((zacc.unaccounted_bytes, zacc.overlapping_bytes), (0, 0));
    let files = sample_files();
    assert_eq!(vfs.files().count(), files.len());
    for f in &files {
        let id = vfs
            .find(f.name)
            .unwrap_or_else(|| panic!("{} found", f.name));
        let info = vfs.file_info(id).unwrap();
        assert_eq!(info.zip_name(), f.name);
        assert_eq!(info.path, f.name.to_ascii_lowercase());
        assert_eq!(&*vfs.read(id).unwrap(), &f.data[..]);
    }
    // Stored files are borrowed from the zip, not copied.
    let stored = vfs.read_path("scripts/config/vehicles.luac").unwrap();
    assert!(matches!(stored, std::borrow::Cow::Borrowed(_)));
}

#[test]
fn zip_layout_reattaches_only_to_bytes_of_the_same_length() {
    let (dat, bin, zip) = build_vfs();
    let vfs = Vfs::new(&dat, &bin, &zip).expect("synthetic VFS parses");
    let layout = vfs.zip().layout();

    // Re-attached to the same bytes: the same archive, reading the same files.
    let again = ZipArchive::with_layout(&zip, &layout).expect("same bytes");
    assert_eq!(again.eocd(), vfs.zip().eocd());
    let reattached = Vfs::from_parts(vfs.index(), again);
    for f in &sample_files() {
        assert_eq!(&*reattached.read_path(f.name).unwrap(), &f.data[..]);
    }

    // Any other length is refused (a layout can't be pointed at a shorter or longer buffer).
    assert!(ZipArchive::with_layout(&zip[..zip.len() - 1], &layout).is_none());
    let mut longer = zip.clone();
    longer.push(0);
    assert!(ZipArchive::with_layout(&longer, &layout).is_none());
    assert!(ZipArchive::with_layout(&[], &layout).is_none());
}

#[test]
fn find_follows_the_game() {
    let (dat, bin, zip) = build_vfs();
    let vfs = Vfs::new(&dat, &bin, &zip).unwrap();
    let arch = vfs.find("graphics/tracks/sta/arch.nsbmd").unwrap();
    // Case and separators are normalized.
    assert_eq!(vfs.find("GRAPHICS\\Tracks/STA\\Arch.NSBMD"), Some(arch));
    // Text after a NUL is not seen (C string).
    assert_eq!(vfs.find("graphics/tracks/sta/arch.nsbmd\0junk"), Some(arch));
    // Empty components match nothing (no entry has an empty name).
    for p in [
        "",
        "/graphics/tracks/sta/arch.nsbmd",
        "graphics/tracks/sta/",
        "graphics//tracks/sta/arch.nsbmd",
    ] {
        assert_eq!(vfs.find(p), None, "{p:?}");
    }
    // Nothing below a file; no `.`/`..` handling.
    assert_eq!(vfs.find("graphics/tracks/sta/arch.nsbmd/x"), None);
    assert_eq!(vfs.find("graphics/tracks/../tracks/sta/arch.nsbmd"), None);
    // A path may end on a directory.
    let dir = vfs.find("graphics/tracks").unwrap();
    assert_eq!(vfs.index().kind(dir), Some(NodeKind::Dir));
    assert!(matches!(vfs.read(dir), Err(VfsError::IsDirectory { .. })));
    // Shared names resolve per directory.
    assert_ne!(vfs.find("graphics/tracks/des/arch.nsbmd"), Some(arch));
    assert_eq!(
        &*vfs.read_path("graphics/tracks/des/arch.nsbmd").unwrap(),
        b"desert arch"
    );
    // Listing.
    let root: Vec<_> = vfs.list("/").unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(root, ["graphics", "scripts", "empty.bin"]);
    let sta: Vec<_> = vfs
        .list("Graphics/Tracks/sta")
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(sta, ["arch.nsbmd", "road.nsbmd"]);
    assert!(matches!(
        vfs.list("empty.bin"),
        Err(VfsError::NotADirectory { .. })
    ));
    assert!(matches!(vfs.list("nope"), Err(VfsError::NotFound { .. })));
}

#[test]
fn crc_and_size_errors_are_reported() {
    let (dat, bin, mut zip) = build_vfs();
    // Corrupt one byte of the stored file's data (`vehicles.luac` is the third file, method 0).
    let vfs = Vfs::new(&dat, &bin, &zip).unwrap();
    let id = vfs.find("scripts/config/vehicles.luac").unwrap();
    let at = vfs.file_info(id).unwrap().local.data_offset;
    zip[at] ^= 0xFF;
    let vfs = Vfs::new(&dat, &bin, &zip).unwrap();
    let err = vfs.read(id).unwrap_err();
    assert!(
        matches!(
            err,
            VfsError::Zip {
                source: ZipError::CrcMismatch { .. },
                ..
            }
        ),
        "{err:?}"
    );
}

#[test]
fn vfs_truncation_never_panics() {
    let (dat, bin, zip) = build_vfs();
    for n in 0..=dat.len() {
        exercise_vfs(&dat[..n], &bin, &zip);
    }
    for n in 0..=bin.len() {
        exercise_vfs(&dat, &bin[..n], &zip);
        assert!(n == bin.len() || Vfs::new(&dat, &bin[..n], &zip).is_err());
    }
    for n in 0..=zip.len() {
        exercise_vfs(&dat, &bin, &zip[..n]);
    }
}

#[test]
fn vfs_mutation_never_panics() {
    let (dat, bin, zip) = build_vfs();
    let mut rng = Rng::new(0x7D5_0001);
    for round in 0..3000 {
        let (mut d, mut b, mut z) = (dat.clone(), bin.clone(), zip.clone());
        let target: &mut Vec<u8> = match round % 3 {
            0 => &mut d,
            1 => &mut b,
            _ => &mut z,
        };
        for _ in 0..=rng.below(4) {
            let i = rng.below(target.len());
            target[i] = match rng.below(4) {
                0 => 0x00,
                1 => 0xFF,
                _ => u8::try_from(rng.below(256)).unwrap(),
            };
        }
        exercise_vfs(&d, &b, &z);
    }
}

#[test]
fn synthetic_rom_parses() {
    let data = build_rom();
    let rom = Rom::parse_unverified(&data).expect("synthetic ROM parses");
    assert_eq!(rom.header().game_code_str(), "TEST");
    let paths: Vec<_> = rom
        .files()
        .iter()
        .map(|f| (f.id, f.path.as_str()))
        .collect();
    assert_eq!(
        paths,
        [
            (1, "a.bin"),
            (2, "vfs.dat"),
            (3, "vfs.bin"),
            (4, "vfs.zip"),
            (5, "dir/b.txt")
        ]
    );
    assert_eq!(rom.file("a.bin"), Some(&b"hello"[..]));
    assert_eq!(rom.file("dir/b.txt"), Some(&b"nested"[..]));
    assert_eq!(rom.fs().fnt_unaccounted_bytes, 0);
    assert_eq!(rom.fs().fnt_overlapping_bytes, 0);
    assert_eq!(rom.arm9_overlays().len(), 1);
    assert_eq!(rom.file_by_id(0).map(<[u8]>::len), Some(32));
    let vfs = Vfs::from_rom(&rom).unwrap();
    assert_eq!(vfs.files().count(), sample_files().len());
    // The SHA-1 gate refuses it.
    assert!(matches!(
        Rom::open(&data),
        Err(RomError::Unsupported { .. })
    ));
}

#[test]
fn rom_header_crc_is_checked() {
    let mut data = build_rom();
    data[0] ^= 1;
    assert!(matches!(
        Rom::parse_unverified(&data),
        Err(RomError::HeaderCrc { .. })
    ));
}

/// A `vfs.bin`/`vfs.dat` whose entries form one chain `depth` deep (each the only child of the previous), all
/// sharing one name; the last is a file with word 0.
fn chain_index(depth: usize, name: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut bin = Vec::new();
    let mut push = |v: u16| bin.extend_from_slice(&v.to_le_bytes());
    for v in [0, 0xFFFF, 0, 0xFFFF] {
        push(v);
    }
    for i in 0..depth {
        let last = i + 1 == depth;
        push(0);
        push(0xFFFF);
        push(if last {
            0xFFFF
        } else {
            u16::try_from(i + 1).unwrap()
        });
        push(if last { 0 } else { 0x7FFF });
    }
    bin.extend_from_slice(&0u32.to_le_bytes());
    bin.extend_from_slice(name);
    bin.push(0);
    let dat = format!("{depth}, 1, {}", name.len() + 1).into_bytes();
    (dat, bin)
}

fn parse_chain(depth: usize, name: &[u8]) -> Result<VfsIndex, VfsError> {
    let (dat, bin) = chain_index(depth, name);
    VfsIndex::parse(&bin, VfsDat::parse(&dat)?)
}

#[test]
fn vfs_deep_paths_are_bounded_at_parse_time() {
    // 65 535 entries deep, all sharing one 64 KiB name: without a limit every path() call would join ~4 GiB.
    let huge = vec![b'n'; 64 << 10];
    assert!(matches!(
        parse_chain(0xFFFF, &huge),
        Err(VfsError::NameTooLong { len, .. }) if len == 64 << 10
    ));
    // One-byte names: depth k gives a 2k - 1 byte path, so 256 levels is exactly MAX_PATH_LEN (511).
    let at_limit = parse_chain(256, b"a").unwrap();
    let deepest = NodeId(255);
    assert_eq!(at_limit.path(deepest).len(), MAX_PATH_LEN);
    assert_eq!(
        at_limit.find(&at_limit.path(deepest)),
        Some(deepest),
        "the deepest path still resolves"
    );
    assert!(matches!(
        parse_chain(257, b"a"),
        Err(VfsError::PathTooLong {
            entry: 256,
            len: 513
        })
    ));
    assert!(matches!(
        parse_chain(0xFFFF, b"a"),
        Err(VfsError::PathTooLong { .. })
    ));
    // A name at the limit alone is fine; one byte more is not.
    assert!(parse_chain(1, &vec![b'n'; MAX_PATH_LEN]).is_ok());
    assert!(matches!(
        parse_chain(1, &vec![b'n'; MAX_PATH_LEN + 1]),
        Err(VfsError::NameTooLong { .. })
    ));
}

/// A minimal image: header, then `fnt` as the FNT; no FAT, binaries or overlays.
fn rom_with_fnt(fnt: &[u8]) -> Vec<u8> {
    let mut rom = vec![0u8; 0x200];
    rom.extend_from_slice(fnt);
    rom[0x40..0x44].copy_from_slice(&0x200u32.to_le_bytes());
    rom[0x44..0x48].copy_from_slice(&u32::try_from(fnt.len()).unwrap().to_le_bytes());
    fix_header_crc(&mut rom);
    rom
}

/// An FNT of `depth` directories, each the only entry of its parent, all named `name`.
fn chain_fnt(depth: usize, name: &[u8]) -> Vec<u8> {
    let main_len = 8 * depth;
    let sub_len = 1 + name.len() + 2 + 1;
    let mut fnt = Vec::new();
    for i in 0..depth {
        let sub_at = u32::try_from(main_len + i * sub_len).unwrap();
        let third = if i == 0 {
            u16::try_from(depth).unwrap()
        } else {
            0xF000 + u16::try_from(i - 1).unwrap()
        };
        fnt.extend_from_slice(&sub_at.to_le_bytes());
        fnt.extend_from_slice(&0u16.to_le_bytes());
        fnt.extend_from_slice(&third.to_le_bytes());
    }
    for i in 0..depth {
        if i + 1 < depth {
            fnt.push(0x80 | u8::try_from(name.len()).unwrap());
            fnt.extend_from_slice(name);
            fnt.extend_from_slice(&(0xF001 + u16::try_from(i).unwrap()).to_le_bytes());
        } else {
            // Same length as the others, so the offsets above stay right: padding the last table is unread.
            fnt.extend(std::iter::repeat_n(0u8, sub_len - 1));
        }
        fnt.push(0);
    }
    fnt
}

#[test]
fn nitrofs_deep_paths_are_bounded_at_parse_time() {
    // 4096 directories deep with 127-byte names: without a limit, ~4096 paths of up to 512 KiB (2 GiB). Levels
    // 1 and 2 are 127 and 255 bytes; level 3 (383) is refused before it is built.
    let rom = rom_with_fnt(&chain_fnt(4096, &[b'n'; 127]));
    assert!(matches!(
        Rom::parse_unverified(&rom),
        Err(RomError::FntPathTooLong { len: 383, .. })
    ));
    // One-byte names: depth d gives a 2d - 1 byte path; 128 levels below the root fit MAX_FS_PATH_LEN.
    let fits = rom_with_fnt(&chain_fnt(129, b"d"));
    let parsed = Rom::parse_unverified(&fits).unwrap();
    assert_eq!(parsed.fs().dirs.len(), 129);
    assert!(
        parsed
            .fs()
            .dirs
            .iter()
            .all(|d| d.path.len() <= MAX_FS_PATH_LEN)
    );
    let too_deep = rom_with_fnt(&chain_fnt(4096, b"d"));
    assert!(matches!(
        Rom::parse_unverified(&too_deep),
        Err(RomError::FntPathTooLong { len: 257, .. })
    ));
}

#[test]
fn rom_truncation_never_panics() {
    let data = build_rom();
    for n in 0..=data.len() {
        exercise_rom(&data[..n]);
    }
}

#[test]
fn rom_mutation_never_panics() {
    let data = build_rom();
    // Mutations in the header + tables (first 0x400 bytes) and anywhere; half get a valid header CRC so the
    // deeper parsers are reached.
    let mut rng = Rng::new(0x7D5_0002);
    for round in 0..4000 {
        let mut d = data.clone();
        let span = if round % 2 == 0 {
            0x400.min(d.len())
        } else {
            d.len()
        };
        for _ in 0..=rng.below(4) {
            let i = rng.below(span);
            d[i] = match rng.below(4) {
                0 => 0x00,
                1 => 0xFF,
                _ => u8::try_from(rng.below(256)).unwrap(),
            };
        }
        if round % 4 < 2 {
            fix_header_crc(&mut d);
        }
        exercise_rom(&d);
    }
}
