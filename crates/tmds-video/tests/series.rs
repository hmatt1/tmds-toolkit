//! Numbered pictures and the sound, where there is no encoder.
#![cfg(not(target_arch = "wasm32"))]

#[path = "../examples/made_up/mod.rs"]
mod made_up;

use std::io::Read;

use made_up::{Beeper, Painter, paint};
use tmds_video::beside;
use tmds_video::series::{Folder, Series, Shelf, Wav, Zip};
use tmds_video::{Encoder, Error, Film, Quality, Ratio, Settings, SoundSource};

/// For threads that end in a moment.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// Odd sides are fine for pictures.
fn settings() -> Settings {
    Settings {
        size: (71, 65),
        rate: Ratio { num: 30, den: 1 },
        quality: Quality::Good,
        from_step: 0,
        to_step: 20,
        speed: Ratio::ONE,
        sound: true,
    }
}

/// The size and the red, green and blue of a PNG as we write them.
fn unpack(png: &[u8]) -> ((u32, u32), Vec<u8>) {
    let word = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("4 bytes"));
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let (mut at, mut size, mut out) = (8, (0, 0), Vec::new());
    while at < png.len() {
        let (n, name) = (word(at) as usize, &png[at + 4..at + 8]);
        let inside = &png[at + 8..at + 8 + n];
        assert_eq!(word(at + 8 + n), crc32fast::hash(&png[at + 4..at + 8 + n]));
        if name == b"IHDR" {
            size = (word(at + 8), word(at + 12));
            assert_eq!(inside[8..], [8, 2, 0, 0, 0]);
        }
        if name == b"IDAT" {
            let rows = miniz_oxide::inflate::decompress_to_vec_zlib(inside).expect("packed");
            let row = 3 * size.0 as usize;
            let mut above = vec![0_u8; row];
            for r in rows.chunks_exact(row + 1) {
                assert_eq!(r[0], 2, "each row is less the one above it");
                let add = |(a, b): (&u8, &u8)| a.wrapping_add(*b);
                above = r[1..].iter().zip(&above).map(add).collect();
                out.extend(&above);
            }
        }
        at += 12 + n;
    }
    (size, out)
}

#[test]
fn a_folder_with_every_picture_and_the_sound() {
    let s = settings();
    let clock = s.clock();
    let path = std::env::temp_dir().join(format!("tmds-video-series-{}", std::process::id()));
    let make = || {
        let shelf = Folder::new(&path).expect("a folder");
        let sound = Some(Beeper { clock });
        let encoder = Series::new(&s, shelf);
        Film::new(&s, Painter::new(s.size), sound, encoder, None).expect("a film")
    };
    let made = make().run().expect("pictures");
    let files = std::fs::read_dir(&made).expect("the folder");
    let name = |f: std::fs::DirEntry| f.file_name().to_string_lossy().into_owned();
    let mut names: Vec<String> = files.map(|f| name(f.expect("a file"))).collect();
    names.sort();
    assert_eq!(clock.pictures(), 11);
    assert_eq!(names.len(), 12);
    assert_eq!(names[0], "picture-000000.png");
    assert_eq!(names[10], "picture-000010.png");
    assert_eq!(names[11], "sound.wav");
    for (n, name) in (0..).zip(&names[..11]) {
        let png = std::fs::read(made.join(name)).expect("a picture");
        let want = paint(s.size, n, clock.picture(n));
        let want: Vec<u8> = want.chunks(4).flat_map(|p| p[..3].to_vec()).collect();
        assert!(unpack(&png) == (s.size, want), "{name}");
    }
    let mut turns = 0;
    let mut alone = Wav::new(&clock);
    let alone = loop {
        turns += 1;
        let done = alone.go(&mut Beeper { clock }, &mut || false);
        if let Some(file) = done.expect("the sound alone") {
            break file;
        }
    };
    assert!(turns > 1, "it gives way");
    let wav = std::fs::read(made.join("sound.wav")).expect("the sound");
    assert!(wav == alone, "the same as beside a silent film");
    let samples = clock.samples() as usize;
    assert_eq!(wav.len(), 44 + 4 * samples);
    assert_eq!((&wav[..4], &wav[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
    // Two channels, 48 000 a second, 192 000 bytes a second, 4 bytes for both, 16 bits.
    let format = [1, 0, 2, 0, 0x80, 0xbb, 0, 0, 0, 0xee, 2, 0, 4, 0, 16, 0];
    assert_eq!(wav[20..36], format);
    assert_eq!(&wav[36..40], b"data");
    let mut want = vec![[0.0; 2]; samples];
    Beeper { clock }.fill(0, &mut want).expect("sound");
    for (got, want) in wav[44..].chunks(2).zip(want.as_flattened()) {
        let got = f32::from(i16::from_le_bytes([got[0], got[1]])) / 32767.0;
        assert!((got - want).abs() < 2e-5);
    }

    // It is not written into a folder that is there.
    let refused = make().run();
    assert!(matches!(refused, Err(Error::File(_))), "{refused:?}");
    assert_eq!(std::fs::read_dir(&path).expect("the folder").count(), 12);
    std::fs::remove_dir_all(&path).expect("the folder");
    // A cancelled one takes its folder with it, but nothing of somebody else.
    for mine in [false, true] {
        let mut film = make();
        while film.progress().pictures < 3 {
            film.go(&mut || false).expect("it goes on");
        }
        // Until the first one is there: a thread writes them.
        while !path.join("picture-000000.png").exists() {
            std::thread::yield_now();
        }
        if mine {
            std::fs::write(path.join("mine.txt"), "mine").expect("a file");
        }
        film.cancel().cancel();
        assert!(film.go(&mut || true).is_err());
        assert!(beside::wait_for_all(PATIENCE));
        assert_eq!(path.exists(), mine);
    }
    assert_eq!(std::fs::read_dir(&path).expect("the folder").count(), 1);
    std::fs::remove_dir_all(&path).expect("the folder");
}

/// A picture cannot be written in the middle: those before it go as well, and what is somebody else's stays.
#[test]
fn an_error_in_the_middle_leaves_nothing_of_ours() {
    let path = std::env::temp_dir().join(format!("tmds-video-middle-{}", std::process::id()));
    let mut shelf = Folder::new(&path).expect("a thread");
    shelf.put("a.png", b"a").expect("room");
    let start = std::time::Instant::now();
    let is_late = || assert!(start.elapsed() < PATIENCE);
    while !path.join("a.png").exists() {
        is_late();
        std::thread::yield_now();
    }
    // Something of this name is there, and it is no file.
    std::fs::create_dir(path.join("b.png")).expect("a folder");
    shelf.put("b.png", b"b").expect("room");
    let e = loop {
        match shelf.check() {
            Err(e) => break e,
            Ok(()) => is_late(),
        }
        std::thread::yield_now();
    };
    assert!(matches!(e, Error::File(_)), "{e:?}");
    assert!(beside::wait_for_all(PATIENCE));
    let left = std::fs::read_dir(&path).expect("the folder");
    let left: Vec<_> = left.map(|f| f.expect("a file").file_name()).collect();
    assert_eq!(left, ["b.png"]);
    std::fs::remove_dir_all(&path).expect("the folder");
}

#[test]
fn a_zip_that_others_can_read() {
    let all = [
        ("a.png", vec![1_u8, 2, 3]),
        ("sound.wav", vec![7; 1000]),
        ("empty", vec![]),
    ];
    let mut zip = Zip::default();
    let mut file = Vec::new();
    for (name, bytes) in &all {
        file.extend(zip.file(name, bytes).expect("room"));
        file.extend(bytes);
    }
    file.extend(zip.end());
    let mut read = zip::ZipArchive::new(std::io::Cursor::new(file)).expect("a zip");
    assert_eq!(read.len(), 3);
    for (name, want) in all {
        let mut got = Vec::new();
        let mut f = read.by_name(name).expect("the file");
        // This also compares the check value.
        f.read_to_end(&mut got).expect("its bytes");
        assert_eq!(got, want);
    }
}

/// Holds so many bytes.
struct Small(u64);

impl Shelf for Small {
    type Made = ();

    fn put(&mut self, _: &str, _: &[u8]) -> Result<(), Error> {
        Ok(())
    }

    fn finish(&mut self) -> Result<Option<()>, Error> {
        Ok(Some(()))
    }

    fn remove(&mut self) {}

    fn most(&self) -> u64 {
        self.0
    }
}

/// How big a picture gets is only known when there are some. Then it is said if all of them will not fit.
#[test]
fn too_many_pictures_are_said_early() {
    let s = Settings {
        to_step: 6000,
        ..settings()
    };
    let rgba = paint(s.size, 0, s.clock().picture(0));
    let series = |most| {
        let mut series = Series::new(&s, Small(most));
        for n in 0..4 {
            series.picture(n, &rgba).expect("room");
            assert_eq!((series.about_bytes(), series.warning()), (None, None));
        }
        series.picture(4, &rgba).expect("room");
        series
    };
    let about = series(0).about_bytes().expect("a number");
    // 3009 pictures of about 800 bytes, and 100 seconds of sound.
    let sound = 4 * s.clock().samples();
    assert!(
        about > sound + 3009 * 100 && about < sound + 3009 * 5000,
        "{about}"
    );
    assert_eq!(series(about).warning(), None);
    let said = series(about - 1).warning().expect("a word");
    assert!(said.contains("shorter video"), "{said}");
}
