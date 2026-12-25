//! Why a command did not work.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Mutex, PoisonError};

use serde::ser::{Serialize, SerializeStruct, Serializer};
use serde_json::Value as Json;

/// What a script goes by (`docs/studio/commands.md` §5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Wrong parameters.
    Invalid,
    /// No such command.
    NoSuchCommand,
    NotFound,
    /// Something is missing first.
    NotNow,
    /// A query for something that is still being worked out.
    NotReady,
    /// Somebody else has changed it since, or it is gone.
    Conflict,
    /// The file is there already, and nobody has said that it may be replaced.
    Exists,
    /// Something else is in that place, and nobody has said that it may be replaced.
    Occupied,
    /// There is no such thing here: no window, no files, no library.
    Unavailable,
    /// Too much is waiting already, or somebody drives.
    Busy,
    /// The ghost has no buttons, or none that can be used.
    NeedsButtons,
    /// This caller may not.
    NotAllowed,
    /// Somebody has called it off.
    Cancelled,
    /// A file that is not one of ours, or damaged.
    RefusedFile,
    /// More than a limit allows.
    TooLarge,
    /// The system or the file said no.
    Failed,
    /// Our own mistake.
    Internal,
    /// One of another version of the toolkit, by its name and its number for JSON-RPC.
    Unknown(&'static str, i32),
}

impl Kind {
    const ALL: [Self; 16] = [
        Self::Invalid,
        Self::NoSuchCommand,
        Self::NotFound,
        Self::NotNow,
        Self::NotReady,
        Self::Conflict,
        Self::Exists,
        Self::Unavailable,
        Self::Busy,
        Self::NeedsButtons,
        Self::NotAllowed,
        Self::Cancelled,
        Self::RefusedFile,
        Self::TooLarge,
        Self::Failed,
        Self::Internal,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::NoSuchCommand => "no_such_command",
            Self::NotFound => "not_found",
            Self::NotNow => "not_now",
            Self::NotReady => "not_ready",
            Self::Conflict => "conflict",
            Self::Exists => "exists",
            Self::Occupied => "occupied",
            Self::Unavailable => "unavailable",
            Self::Busy => "busy",
            Self::NeedsButtons => "needs_buttons",
            Self::NotAllowed => "not_allowed",
            Self::Cancelled => "cancelled",
            Self::RefusedFile => "refused_file",
            Self::TooLarge => "too_large",
            Self::Failed => "failed",
            Self::Internal => "internal",
            Self::Unknown(name, _) => name,
        }
    }

    /// The number for JSON-RPC: the standard's own where it has one, else ours.
    pub fn code(self) -> i32 {
        match self {
            Self::NoSuchCommand => -32601,
            Self::Invalid => -32602,
            Self::Internal => -32603,
            Self::NotFound => 1001,
            Self::NotNow => 1002,
            Self::NeedsButtons => 1003,
            Self::RefusedFile => 1005,
            Self::TooLarge => 1006,
            Self::Conflict => 1008,
            Self::Exists => 1010,
            Self::Unavailable => 1012,
            Self::NotAllowed => 1011,
            Self::Cancelled => 1013,
            Self::Busy => 1014,
            Self::Failed => 1015,
            Self::NotReady => 1016,
            Self::Occupied => 1017,
            Self::Unknown(_, code) => code,
        }
    }

    /// The exit code of the command line. 0 is success.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Failed | Self::Unknown(..) => 1,
            Self::Invalid | Self::NoSuchCommand => 2,
            Self::NotFound => 3,
            Self::NotNow | Self::NotReady => 4,
            Self::NeedsButtons => 5,
            Self::RefusedFile | Self::TooLarge => 6,
            Self::Conflict | Self::Exists | Self::Occupied => 7,
            Self::NotAllowed => 8,
            Self::Unavailable => 9,
            Self::Cancelled => 10,
            Self::Busy => 11,
            Self::Internal => 12,
        }
    }
}

/// A kind, one plain sentence, and data. No path and no text out of a file is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub message: String,
    pub data: Vec<(&'static str, Json)>,
}

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            data: Vec::new(),
        }
    }

    pub fn with(mut self, key: &'static str, value: impl Into<Json>) -> Self {
        self.data.retain(|(k, _)| *k != key);
        self.data.push((key, value.into()));
        self
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(Kind::Invalid, message)
    }

    /// The one answer to a number outside its limits. Nothing is cut to fit in silence.
    pub fn out_of_range(what: &str, min: f64, max: f64) -> Self {
        let e = Self::invalid(format!("{what} is from {min} to {max}"));
        e.with("min", min).with("max", max)
    }

    /// More than `limit` of something.
    pub fn too_large(what: &'static str, limit: usize) -> Self {
        let e = Self::new(
            Kind::TooLarge,
            format!("there can be {limit} {what} at most"),
        );
        e.with("what", what).with("limit", limit)
    }

    /// Not in this moment, and always why.
    pub fn not_now(why: &'static str, message: impl Into<String>) -> Self {
        Self::new(Kind::NotNow, message).with("why", why)
    }

    /// Something has to be there first: `game`, `track`, `ghost`.
    pub fn needs(what: &'static str, message: impl Into<String>) -> Self {
        let why = match what {
            "game" => "no_game",
            "track" => "no_track",
            "run" => "no_run",
            "drive" => "nobody_drives",
            "unlocked" => "locked",
            "block" => "no_block",
            _ => "no_ghost",
        };
        let e = Self::new(Kind::NotNow, message);
        e.with("needs", what).with("why", why)
    }

    /// This host cannot do it.
    pub fn unavailable(why: &'static str, message: impl Into<String>) -> Self {
        Self::new(Kind::Unavailable, message).with("why", why)
    }

    /// An error as [`Error::serialize`] has written it, in another program of ours.
    pub fn read(written: &Json) -> Self {
        let data = &written["data"];
        let kind = Kind::ALL.into_iter().find(|k| data["kind"] == k.name());
        let kind = kind.unwrap_or_else(|| {
            let code = written["code"].as_i64().and_then(|c| i32::try_from(c).ok());
            match (data["kind"].as_str(), code) {
                (Some(name), Some(code)) => Kind::Unknown(known(name), code),
                // One of the standard's own, for what is no call.
                _ => Kind::Internal,
            }
        });
        let mut e = Self::new(kind, written["message"].as_str().unwrap_or_default());
        for (key, value) in data.as_object().into_iter().flatten() {
            if key != "kind" {
                e.data.push((known(key), value.clone()));
            }
        }
        e
    }

    pub fn why(&self) -> Option<&str> {
        let found = self.data.iter().find(|(k, _)| *k == "why");
        found.and_then(|(_, v)| v.as_str())
    }
}

/// The names of data are few, and stay for as long as the program runs: each is held once.
fn known(key: &str) -> &'static str {
    static ALL: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    match all.get(key) {
        Some(k) => k,
        // Whoever sends more than there are is not one of ours.
        None if all.len() >= 200 => "more",
        None => {
            let key: &'static str = Box::leak(key.to_owned().into_boxed_str());
            all.insert(key);
            key
        }
    }
}

/// As JSON-RPC writes it, wherever an error is told: `{ "code": 1008, "message": "...", "data": { "kind": "conflict", "by": "c3" } }`.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut data: BTreeMap<&str, Json> = self.data.iter().cloned().collect();
        data.insert("kind", self.kind.name().into());
        let mut e = s.serialize_struct("Error", 3)?;
        e.serialize_field("code", &self.kind.code())?;
        e.serialize_field("message", &self.message)?;
        e.serialize_field("data", &data)?;
        e.end()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_the_same_on_the_other_side() {
        for kind in Kind::ALL {
            let e = Error::new(kind, "No.").with("why", "held").with("limit", 3);
            let there = Error::read(&serde_json::to_value(&e).expect("JSON"));
            assert_eq!((there.kind, there.why()), (kind, Some("held")));
            assert_eq!(serde_json::json!(there), serde_json::json!(e));
        }
        let none = Error::read(&serde_json::json!({ "code": -32700, "message": "x" }));
        assert_eq!(none.kind, Kind::Internal);
        // One that this version does not know is not taken for a mistake of ours, and goes on as it came.
        let later = serde_json::json!({ "code": 1099, "message": "Not today.", "data": { "kind": "too_late", "why": "x" } });
        let e = Error::read(&later);
        assert_eq!(
            (e.kind.name(), e.kind.code(), e.why()),
            ("too_late", 1099, Some("x"))
        );
        assert_eq!(serde_json::json!(e), later);
    }
}
