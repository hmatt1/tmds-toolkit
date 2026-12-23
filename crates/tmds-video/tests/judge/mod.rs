//! Looks at a finished film with `ffprobe` and `ffmpeg`, which know nothing of us: every picture's number and time, the colours, and where the beeps are.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use tmds_video::{Moment, Quality, Settings};

use super::made_up::{BITS, COLOURS, EVERY, beep, flashes};

fn output(program: &str, args: &[&str], film: &Path) -> Vec<u8> {
    let mut c = Command::new(program);
    c.args(["-v", "error"]);
    if program == "ffmpeg" {
        c.arg("-nostdin");
    }
    let film = film.to_str().expect("a plain name");
    let args = args.iter().map(|a| if *a == "FILM" { film } else { a });
    let out = c.args(args).stderr(Stdio::inherit()).output();
    let out = out.unwrap_or_else(|e| panic!("this test needs {program}: {e}"));
    assert!(out.status.success(), "{program} cannot read the film");
    out.stdout
}

fn probe(film: &Path, stream: &str, what: &str) -> String {
    let args = [
        "-select_streams",
        stream,
        "-show_entries",
        what,
        "-of",
        "csv=p=0",
        "FILM",
    ];
    String::from_utf8(output("ffprobe", &args, film))
        .expect("text")
        .replace('\r', "")
}

/// What picture `n` shows, worked out without the crate's clock.
fn moment(s: &Settings, n: u64) -> Moment {
    let of = u128::from(s.rate.num) * 512 * u128::from(s.speed.den);
    let all = u128::from(n) * u128::from(s.rate.den) * 30_631 * u128::from(s.speed.num);
    Moment {
        step: s.from_step + (all / of) as i64,
        part: (all % of) as u64,
        of: of as u64,
    }
}

/// Checks all of it.
pub fn judge(film: &Path, s: &Settings) {
    let all = s.clock().pictures();
    assert!(moment(s, all - 1).step < s.to_step, "too many pictures");
    assert!(moment(s, all).step >= s.to_step, "too few pictures");

    // What the file says. `ffprobe` has an order of its own for these.
    let (w, h) = s.size;
    let about = |what: &str| {
        probe(film, "v", &format!("stream={what}"))
            .trim()
            .to_owned()
    };
    assert_eq!(about("codec_name"), "h264");
    assert_eq!(about("width,height"), format!("{w},{h}"));
    assert_eq!(about("nb_frames"), all.to_string());
    let colours = |film: &Path| {
        ["range", "space", "transfer", "primaries"].map(|c| {
            let c = probe(film, "v", &format!("stream=color_{c}"));
            c.trim().to_owned()
        })
    };
    let ours = ["tv", "bt709", "iec61966-2-1", "bt709"];
    assert_eq!(colours(film), ours);
    // The stream says it as well, without the file around it.
    let raw = film.with_extension("h264");
    let name = raw.to_str().expect("a plain name");
    let args = ["-i", "FILM", "-an", "-c", "copy", "-y", name];
    output("ffmpeg", &args, film);
    assert_eq!(colours(&raw), ours, "in the stream");
    std::fs::remove_file(&raw).expect("the stream alone");

    // The index is in front.
    let mut head = [0; 40];
    let mut file = std::fs::File::open(film).expect("a film");
    file.read_exact(&mut head).expect("a film");
    assert_eq!(&head[36..40], b"moov");

    // Every picture's time, in the file's own unit.
    let unit = about("time_base");
    let unit = unit.strip_prefix("1/").and_then(|u| u.parse().ok());
    let unit: u128 = unit.expect("1/unit");
    let times = probe(film, "v", "packet=pts");
    let time = |l: &str| l.trim_matches(',').parse::<u128>().expect("a time");
    let mut times: Vec<u128> = times.lines().map(time).collect();
    times.sort_unstable();
    assert_eq!(times.len() as u64, all);
    for (n, t) in (0u128..).zip(times) {
        // t / unit == n * den / num, to the last bit.
        assert_eq!(
            t * u128::from(s.rate.num),
            n * u128::from(s.rate.den) * unit,
            "picture {n}"
        );
    }

    pictures(film, s, all);
    if s.sound {
        sound(film, s);
    } else {
        assert_eq!(probe(film, "a", "stream=codec_name").trim(), "");
    }
}

/// Every picture that is shown, in the order it is shown: its number, its colours, its strip.
fn pictures(film: &Path, s: &Settings, all: u64) {
    let w = s.size.0 as usize;
    // Two rows out of the middle of each part.
    let crop = "[0:v]split=3[a][b][c];[a]crop=iw:2:0:trunc(ih/16)*2[a];[b]crop=iw:2:0:trunc(ih*3/16)*2[b];\
        [c]crop=iw:2:0:trunc(ih*15/32)*2[c];[a][b][c]vstack=3,scale=in_color_matrix=bt709:in_range=tv,format=rgb24";
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(film)
        .args(["-filter_complex", crop, "-fps_mode", "passthrough"])
        .args(["-f", "rawvideo", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    let mut out = child.stdout.take().expect("its output");
    // What packing loses: more where a field is only a few pixels wide, or where noise beside it takes all the room (only such films are *Best*
    // here). With the factors of BT.601 it would be 23 and more.
    let lost = if w < 200 || s.quality == Quality::Best {
        16
    } else {
        6
    };
    let mut rows = vec![0_u8; 3 * w * 6];
    let mut n = 0;
    while out.read_exact(&mut rows).is_ok() {
        let at = |x: usize, row: usize| {
            let i = 3 * (row * w + x);
            [rows[i], rows[i + 1], rows[i + 2]]
        };
        let bit = |b: usize| u64::from(at((2 * b + 1) * w / (2 * BITS), 0)[1] > 128) << b;
        let number: u64 = (0..BITS).map(bit).sum();
        assert_eq!(number, n, "the number on the picture");
        for (i, want) in COLOURS.iter().enumerate() {
            let got = at((2 * i + 1) * w / 16, 2);
            let off = (0..3).map(|c| want[c].abs_diff(got[c])).max();
            assert!(off <= Some(lost), "picture {n}: {want:?} became {got:?}");
        }
        let white = at(w / 2, 4)[1] > 128;
        assert_eq!(white, flashes(moment(s, n)), "the strip of picture {n}");
        n += 1;
    }
    assert!(child.wait().expect("ffmpeg").success());
    assert_eq!(n, all);
}

/// Every beep is where it belongs, to the sample.
fn sound(film: &Path, s: &Settings) {
    let about = "stream=codec_name,profile,sample_rate,channels";
    assert_eq!(probe(film, "a", about).trim(), "aac,LC,48000,2");
    let args = ["-i", "FILM", "-map", "0:a", "-f", "f32le", "-"];
    let raw = output("ffmpeg", &args, film);
    let pairs = raw.as_chunks::<4>().0.as_chunks::<2>().0;
    let all: Vec<[f32; 2]> = pairs.iter().map(|p| p.map(f32::from_le_bytes)).collect();
    let want = s.clock().samples() as usize;
    assert!(
        (want..want + 1024).contains(&all.len()),
        "{} samples instead of {want}",
        all.len()
    );
    let tone: Vec<f32> = (0..2400).map(beep).collect();
    let mut beeps = 0;
    let first = s.from_step + (-s.from_step).rem_euclid(EVERY);
    for step in (first..s.to_step).step_by(EVERY as usize) {
        // The first sample at or after the step's beginning, without the crate's clock.
        let steps = u128::from(step.abs_diff(s.from_step));
        let begin = (steps * 48_000 * 512).div_ceil(30_631) as usize;
        // Near the end only the beginning of a beep is there. A hundredth of a second is enough to find its place.
        let tone = &tone[..tone.len().min(want.saturating_sub(begin))];
        if tone.len() < 480 {
            continue;
        }
        let full: f32 = tone.iter().map(|t| t * t).sum();
        let fits = |shift: isize, side: usize| -> f32 {
            let sum = tone.iter().enumerate().map(|(i, t)| {
                let k = (begin + i).checked_add_signed(shift);
                k.and_then(|k| all.get(k)).map_or(0.0, |v| v[side] * t)
            });
            sum.sum()
        };
        let best = (-40..=40).max_by(|a, b| fits(*a, 0).total_cmp(&fits(*b, 0)));
        assert_eq!(best, Some(0), "the beep of step {step}");
        // As loud as it was, on both sides.
        let (left, right) = (fits(0, 0) / full, fits(0, 1) / full);
        assert!((0.9..1.1).contains(&left), "step {step}: left {left}");
        assert!((0.45..0.55).contains(&right), "step {step}: right {right}");
        beeps += 1;
    }
    assert!(beeps > 0, "no beep was looked at");
}
