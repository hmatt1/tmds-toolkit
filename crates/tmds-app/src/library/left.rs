//! Finished drives that were not written yet when a browser's tab went, as a short text: `localStorage` takes that at once, where the library's database would
//! answer too late (`host/goes.rs`). Pure. The next visit stores them, and the text goes.

use tmds_core::tracks::TrackSource;
use tmds_session::{LastDrive, from_base64, to_base64, track_named};

/// `localStorage` has 5 MB for the whole address, counted in letters of two bytes in some browsers. Where there is less room, fewer are taken: the newest.
pub const ROOMS: [usize; 6] = [2_000_000, 1_000_000, 500_000, 250_000, 120_000, 60_000];
/// How a text of this version begins. What begins in another way is a newer version's, and stays where it is.
const HEAD: &str = "finished 1 ";
/// The same with a drive on a track that somebody has built. **A version without the builder would read the others and throw that one away,** so it must take
/// this for a newer one's.
const WITH_BUILT: &str = "finished 2 ";

/// First how many there are, then one line for each that fits into `room`: its track, a space, and its file. `None`: there is none.
pub fn to_text(all: &[LastDrive], room: usize) -> Option<String> {
    let mut lines = Vec::new();
    let mut room = room;
    for d in all.iter().rev() {
        let line = format!("{} {}", d.track.name(), to_base64(d.file()));
        let Some(left) = room.checked_sub(line.len() + 1) else {
            break;
        };
        room = left;
        lines.push(line);
    }
    lines.reverse();
    // Also if that one has found no room: it is counted, and an older version would take the place for its own and empty it.
    let has_built = all.iter().any(|d| d.track.as_custom().is_some());
    let head = if has_built { WITH_BUILT } else { HEAD };
    let head = format!("{head}{}", all.len());
    (!all.is_empty()).then(|| [vec![head], lines].concat().join("\n"))
}

/// Drives with their tracks, and how many more there were.
pub type Left = (Vec<(TrackSource, Vec<u8>)>, usize);

/// The drives, and how many more there were. What is no such line is left out; whether a file is a drive is for the session to say. `None`: a text of another
/// version.
pub fn from_text(text: &str) -> Option<Left> {
    let mut lines = text.lines();
    let first = lines.next()?;
    let count = first
        .strip_prefix(HEAD)
        .or(first.strip_prefix(WITH_BUILT))?;
    let count: usize = count.parse().ok()?;
    let line = |l: &str| {
        let (track, file) = l.split_once(' ')?;
        Some((track_named(track)?, from_base64(file)?))
    };
    let all: Vec<_> = lines.filter_map(line).collect();
    let missing = count.saturating_sub(all.len());
    Some((all, missing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_session::made_up;

    #[test]
    fn they_come_back_in_their_order() {
        let mut s = tmds_session::Session::default();
        s.store_finished(true);
        let all = made_up::finished(&mut s, 3);
        let text = to_text(&all, ROOMS[0]).expect("some");
        let (back, missing) = from_text(&text).expect("ours");
        let want: Vec<_> = all.iter().map(|d| (d.track, d.file().to_vec())).collect();
        assert!(back == want && back.len() == 3 && missing == 0);
        assert_eq!(to_text(&[], ROOMS[0]), None);
        // What somebody else has written there does no harm, and what a newer version has written is not ours to take.
        let odd = format!("{text}\n?\nsta/practice/0 !!\nnowhere/1 AAAA\nmore");
        assert!(from_text(&odd) == Some((want, 0)));
        for other in [
            "",
            "finished 3 3\nsta/practice/0 AAAA",
            "finished 1",
            "finished 1 x",
            "{}",
        ] {
            assert!(from_text(other).is_none(), "{other}");
        }
    }

    /// As the version with hunting and without the builder reads it (`b457034`), word for word.
    fn read_by_the_version_before(text: &str) -> Option<Left> {
        const HEAD: &str = "finished 1 ";
        let mut lines = text.lines();
        let count: usize = lines.next()?.strip_prefix(HEAD)?.parse().ok()?;
        let line = |l: &str| {
            let (track, file) = l.split_once(' ')?;
            Some((TrackSource::parse(track)?, from_base64(file)?))
        };
        let all: Vec<_> = lines.filter_map(line).collect();
        let missing = count.saturating_sub(all.len());
        Some((all, missing))
    }

    /// That one would take a drive on a built track for a broken line, and empty the place. So it must not take the text for its own; without such a drive it
    /// still does.
    #[test]
    fn an_older_version_leaves_drives_on_built_tracks_alone() {
        let mut s = tmds_session::Session::default();
        s.store_finished(true);
        let games = made_up::finished(&mut s, 2);
        let own = track_named(&format!("own/race/stadium/{}", "7a".repeat(20))).expect("a layout");
        let on_built = games[0].clone().on(own);
        let plain = to_text(&games, ROOMS[0]).expect("some");
        assert!(read_by_the_version_before(&plain) == from_text(&plain));
        assert_eq!(from_text(&plain).expect("ours").0.len(), 2);
        // Wherever it is among them, and also if it has found no room.
        let mixed = [games[0].clone(), on_built.clone(), games[1].clone()];
        for (all, room) in [
            (&[on_built.clone()][..], ROOMS[0]),
            (&mixed[..], ROOMS[0]),
            (&[on_built, games[1].clone()][..], plain.len() * 2 / 3),
        ] {
            let text = to_text(all, room).expect("some");
            assert!(read_by_the_version_before(&text).is_none(), "{text:.20}");
            let (back, missing) = from_text(&text).expect("ours");
            let want: Vec<_> = all.iter().map(|d| (d.track, d.file().to_vec())).collect();
            assert!(back[..] == want[missing..] && back.len() + missing == all.len());
        }
    }

    #[test]
    fn of_too_many_the_newest_are_taken() {
        let mut s = tmds_session::Session::default();
        s.store_finished(true);
        let three = made_up::finished(&mut s, 3);
        let one = to_text(&three[..1], ROOMS[0]).expect("one").len();
        let many: Vec<LastDrive> = three.iter().cycle().take(20).cloned().collect();
        for room in [one * 5, one, 10] {
            let text = to_text(&many, room).expect("some");
            let (back, missing) = from_text(&text).expect("ours");
            assert!(text.len() <= room + 40 && back.len() + missing == 20 && back.len() < 20);
            if room > one {
                assert!(back.last().map(|d| &d.1[..]) == many.last().map(|d| &d.file()[..]));
            }
        }
    }
}
