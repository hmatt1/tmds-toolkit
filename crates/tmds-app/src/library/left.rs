//! Finished drives that were not written yet when a browser's tab went, as a short text: `localStorage` takes that at once, where the library's database would
//! answer too late (`host/goes.rs`). Pure. The next visit stores them, and the text goes.

use tmds_core::tracks::TrackSource;
use tmds_session::{LastDrive, from_base64, to_base64};

/// `localStorage` has 5 MB for the whole address, counted in letters of two bytes in some browsers. Of more drives than fit, the newest are taken.
const MOST: usize = 2_000_000;

/// One line for each: its track, a space, and its file. `None`: there is none.
pub fn to_text(all: &[LastDrive]) -> Option<String> {
    let mut lines = Vec::new();
    let mut room = MOST;
    for d in all.iter().rev() {
        let line = format!("{} {}", d.track.name(), to_base64(d.file()));
        let Some(left) = room.checked_sub(line.len() + 1) else {
            break;
        };
        room = left;
        lines.push(line);
    }
    lines.reverse();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What is no such line is left out. Whether a file is a drive is for the session to say.
pub fn from_text(text: &str) -> Vec<(TrackSource, Vec<u8>)> {
    let line = |l: &str| {
        let (track, file) = l.split_once(' ')?;
        Some((TrackSource::parse(track)?, from_base64(file)?))
    };
    text.lines().filter_map(line).collect()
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
        let text = to_text(&all).expect("some");
        let back = from_text(&text);
        let want: Vec<_> = all.iter().map(|d| (d.track, d.file().to_vec())).collect();
        assert!(back == want && back.len() == 3);
        assert_eq!(to_text(&[]), None);
        // What somebody else has written there does no harm.
        let odd = format!("\n?\nsta/practice/0 !!\nnowhere/1 AAAA\n{text}\nmore");
        assert!(from_text(&odd) == want);
    }

    #[test]
    fn of_too_many_the_newest_are_taken() {
        let mut s = tmds_session::Session::default();
        s.store_finished(true);
        let three = made_up::finished(&mut s, 3);
        let one = to_text(&three[..1]).expect("one").len();
        let many: Vec<LastDrive> = three.iter().cycle().take(MOST / one + 9).cloned().collect();
        let text = to_text(&many).expect("some");
        let back = from_text(&text);
        assert!(text.len() <= MOST && back.len() < many.len());
        assert!(back.last().map(|d| &d.1[..]) == many.last().map(|d| &d.file()[..]));
    }
}
