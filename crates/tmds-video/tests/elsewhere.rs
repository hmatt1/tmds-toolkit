//! Looks at a made-up film that was not made here, such as one from a browser (`tests/browser/run.py`).
#![cfg(not(target_arch = "wasm32"))]

#[path = "judge/mod.rs"]
mod judge;
#[path = "../examples/made_up/mod.rs"]
mod made_up;

use tmds_video::{Quality, Ratio, Settings};

#[test]
#[ignore = "needs TMDS_FILM, a film, and TMDS_FILM_SETTINGS: width height rate rate_den from to speed speed_den sound best"]
fn a_film_from_elsewhere() {
    let film = std::env::var("TMDS_FILM").expect("TMDS_FILM");
    let words = std::env::var("TMDS_FILM_SETTINGS").expect("TMDS_FILM_SETTINGS");
    let words = words.split(' ').map(|w| w.parse().expect("a number"));
    let words: Vec<i64> = words.collect();
    let [
        w,
        h,
        num,
        den,
        from_step,
        to_step,
        speed,
        speed_den,
        sound,
        best,
    ] = words[..]
    else {
        panic!("ten numbers, please");
    };
    let settings = Settings {
        size: (w as u32, h as u32),
        rate: Ratio::new(num as u32, den as u32).expect("a rate"),
        quality: if best == 1 {
            Quality::Best
        } else {
            Quality::Good
        },
        from_step,
        to_step,
        speed: Ratio::new(speed as u32, speed_den as u32).expect("a speed"),
        sound: sound == 1,
    };
    judge::judge(film.as_ref(), &settings);
}
